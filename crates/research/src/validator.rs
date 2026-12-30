//! Pure signal validator (`P0B-07`, `B-08`, `FR-RESEARCH-04`, `FR-RESEARCH-10`, `K-27`).
//!
//! Two pure helpers live here:
//!
//! 1. [`validate_signal`] — validates one research signal from explicit data availability
//!    timestamps and an explicit check time. It never reads the system clock or a database.
//!    Violations are checked in a fixed order: look-ahead first, then missing written rules,
//!    stale (`expiry_utc`), duplicate, and cooldown (`P-06` one chance per `reversal_id`).
//!    Empty availability/receipt times are rejected (unknown time is not proof of
//!    point-in-time availability).
//! 2. [`select_best_version_as_of`] — the independent "best version available at time T"
//!    selection rule for one versioned slot (`K-27`). It is written from `K-27` directly and
//!    deliberately does not call the production `bars_as_of` /
//!    `load_derived_daily_bars_as_of` loaders, so a bug in those loaders remains visible to
//!    the recomputation checker.

use std::collections::BTreeSet;

use aiges_domain::{EWMAC_STRATEGY_ID, EWMAC_STRATEGY_VERSION};
use chrono::{DateTime, Utc};

/// Reason code emitted when a strategy has no written age/cooldown rule in the specification.
pub const VALIDATOR_RULE_MISSING_REASON: &str = "validator_rule_missing";

/// Kind of input consumed by a research decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalDataKind {
    Bar,
    Quote,
    Event,
    GateDecision,
    Forecast,
}

impl SignalDataKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Quote => "quote",
            Self::Event => "event",
            Self::GateDecision => "gate_decision",
            Self::Forecast => "forecast",
        }
    }
}

/// One piece of data used by a research decision, with its explicit timing metadata.
///
/// `available_at` is the time the data became known (`known_at`), not the bar time. `None`
/// means the availability time is unknown and the validator rejects it. `received_at` is
/// required for corrected rows (`correction_seq > 0`): a correction is only known after it
/// was received (`K-27`). `period_end` is the close/evaluation time of the bar/quote/event/
/// gate decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalDataUse {
    pub kind: SignalDataKind,
    pub data_id: String,
    pub period_end: Option<DateTime<Utc>>,
    pub available_at: Option<DateTime<Utc>>,
    pub received_at: Option<DateTime<Utc>>,
    /// `0` = original row; `> 0` = correction sequence number.
    pub correction_seq: u32,
    /// True for the bar that triggered the decision; it must be closed at `decision_time`.
    pub trigger_bar: bool,
}

impl SignalDataUse {
    pub fn bar(
        data_id: impl Into<String>,
        period_end: Option<DateTime<Utc>>,
        available_at: Option<DateTime<Utc>>,
        received_at: Option<DateTime<Utc>>,
        correction_seq: u32,
        trigger_bar: bool,
    ) -> Self {
        Self {
            kind: SignalDataKind::Bar,
            data_id: data_id.into(),
            period_end,
            available_at,
            received_at,
            correction_seq,
            trigger_bar,
        }
    }
}

/// Previously accepted signal, used for duplicate and cooldown checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedSignalRecord {
    pub signal_id: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub instrument: String,
    pub decision_time: DateTime<Utc>,
    pub reversal_id: Option<String>,
}

/// Input for one signal validation. `check_time` is explicit (no system clock).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalValidationInput {
    pub signal_id: String,
    pub strategy_id: String,
    pub strategy_version: String,
    pub instrument: String,
    pub decision_time: DateTime<Utc>,
    pub reversal_id: Option<String>,
    pub expiry_utc: Option<DateTime<Utc>>,
    pub check_time: DateTime<Utc>,
    pub data_used: Vec<SignalDataUse>,
    pub history: Vec<AcceptedSignalRecord>,
}

/// Result class per signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalValidationDecision {
    Accepted,
    RejectedLookahead,
    RejectedRuleMissing,
    RejectedStale,
    RejectedDuplicate,
    RejectedCooldown,
}

impl SignalValidationDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::RejectedLookahead => "REJECTED_LOOKAHEAD",
            Self::RejectedRuleMissing => "REJECTED_RULE_MISSING",
            Self::RejectedStale => "REJECTED_STALE",
            Self::RejectedDuplicate => "REJECTED_DUPLICATE",
            Self::RejectedCooldown => "REJECTED_COOLDOWN",
        }
    }
}

/// Validation outcome with stable reason codes and human-readable details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalValidationOutcome {
    pub signal_id: String,
    pub decision: SignalValidationDecision,
    pub reasons: Vec<String>,
    pub details: Vec<String>,
}

impl SignalValidationOutcome {
    pub fn is_accepted(&self) -> bool {
        self.decision == SignalValidationDecision::Accepted
    }
}

/// Validates one signal against explicit data timing, the written EWMAC 16/64 v1 rules, and
/// previously accepted signals. Pure: no clock, no I/O.
pub fn validate_signal(input: &SignalValidationInput) -> SignalValidationOutcome {
    // 1. Look-ahead always first: every used input must be known at decision_time, trigger
    //    bars must be closed, and corrections must have been received at decision_time.
    let mut lookahead_reasons = Vec::new();
    let mut lookahead_details = Vec::new();
    for data in &input.data_used {
        let tag = format!("{}:{}", data.kind.as_str(), data.data_id);
        if data.period_end.is_none() {
            lookahead_reasons.push("unknown_period_end".to_string());
            lookahead_details.push(format!("{tag} has no period_end (time unknown)"));
        }
        if data.available_at.is_none() {
            lookahead_reasons.push("unknown_availability_time".to_string());
            lookahead_details.push(format!("{tag} has no available_at (time unknown)"));
        }
        if data.correction_seq > 0 && data.received_at.is_none() {
            lookahead_reasons.push("unknown_correction_received_at".to_string());
            lookahead_details.push(format!(
                "{tag} is correction #{} without received_at (time unknown)",
                data.correction_seq
            ));
        }
        if let Some(period_end) = data.period_end {
            if data.trigger_bar && period_end > input.decision_time {
                lookahead_reasons.push("trigger_bar_not_closed".to_string());
                lookahead_details.push(format!(
                    "{tag} trigger bar closes at {period_end} after decision_time {}",
                    input.decision_time
                ));
            } else if !data.trigger_bar
                && matches!(data.kind, SignalDataKind::Bar | SignalDataKind::Quote)
                && period_end > input.decision_time
            {
                lookahead_reasons.push("bar_not_closed".to_string());
                lookahead_details.push(format!(
                    "{tag} closes at {period_end} after decision_time {}",
                    input.decision_time
                ));
            }
            if data.kind == SignalDataKind::GateDecision && period_end > input.decision_time {
                lookahead_reasons.push("gate_decision_after_decision".to_string());
                lookahead_details.push(format!(
                    "{tag} gate evaluation at {period_end} is after decision_time {}",
                    input.decision_time
                ));
            }
        }
        if let Some(available_at) = data.available_at {
            if available_at > input.decision_time {
                lookahead_reasons.push("data_available_after_decision".to_string());
                lookahead_details.push(format!(
                    "{tag} available_at {available_at} is after decision_time {}",
                    input.decision_time
                ));
            }
        }
        if data.correction_seq > 0 {
            if let Some(received_at) = data.received_at {
                if received_at > input.decision_time {
                    lookahead_reasons.push("correction_received_after_decision".to_string());
                    lookahead_details.push(format!(
                        "{tag} correction received_at {received_at} is after decision_time {}",
                        input.decision_time
                    ));
                }
            }
        }
    }
    if !lookahead_reasons.is_empty() {
        return SignalValidationOutcome {
            signal_id: input.signal_id.clone(),
            decision: SignalValidationDecision::RejectedLookahead,
            reasons: dedup_preserving_order(lookahead_reasons),
            details: lookahead_details,
        };
    }

    // 2. Written rules must exist. Only EWMAC 16/64 v1 has written age/cooldown rules in the
    //    specification: validity = candidate expiry_utc (L-16), cooldown = one chance per
    //    reversal_id (P-06). Unknown strategies or absent rule fields are rejected.
    let is_ewmac_v1 = input.strategy_id.eq_ignore_ascii_case(EWMAC_STRATEGY_ID)
        && input.strategy_version == EWMAC_STRATEGY_VERSION;
    if !is_ewmac_v1 {
        return SignalValidationOutcome {
            signal_id: input.signal_id.clone(),
            decision: SignalValidationDecision::RejectedRuleMissing,
            reasons: vec![VALIDATOR_RULE_MISSING_REASON.to_string()],
            details: vec![format!(
                "no written age/cooldown rule for strategy '{}' version '{}'",
                input.strategy_id, input.strategy_version
            )],
        };
    }
    let mut missing_rule_fields = Vec::new();
    if input.expiry_utc.is_none() {
        missing_rule_fields.push("expiry_utc is required for EWMAC stale check (L-16)");
    }
    if input
        .reversal_id
        .as_deref()
        .is_none_or(|r| r.trim().is_empty())
    {
        missing_rule_fields.push("reversal_id is required for EWMAC P-06 cooldown check");
    }
    if !missing_rule_fields.is_empty() {
        return SignalValidationOutcome {
            signal_id: input.signal_id.clone(),
            decision: SignalValidationDecision::RejectedRuleMissing,
            reasons: vec![VALIDATOR_RULE_MISSING_REASON.to_string()],
            details: missing_rule_fields
                .into_iter()
                .map(str::to_string)
                .collect(),
        };
    }

    // 3. Stale: gate decisions older than decision_time, and EWMAC expiry (inclusive at
    //    expiry_utc; L-16 says "24 jam inklusif", so only check_time > expiry_utc is stale).
    let mut stale_reasons = Vec::new();
    let mut stale_details = Vec::new();
    for data in &input.data_used {
        if data.kind == SignalDataKind::GateDecision {
            if let Some(period_end) = data.period_end {
                if period_end < input.decision_time {
                    stale_reasons.push("gate_decision_stale".to_string());
                    stale_details.push(format!(
                        "gate_decision:{} evaluated at {period_end}, before decision_time {}",
                        data.data_id, input.decision_time
                    ));
                }
            }
        }
    }
    if let Some(expiry_utc) = input.expiry_utc {
        if input.check_time > expiry_utc {
            stale_reasons.push("signal_expired".to_string());
            stale_details.push(format!(
                "check_time {} is after expiry_utc {expiry_utc}",
                input.check_time
            ));
        }
    }
    if !stale_reasons.is_empty() {
        return SignalValidationOutcome {
            signal_id: input.signal_id.clone(),
            decision: SignalValidationDecision::RejectedStale,
            reasons: dedup_preserving_order(stale_reasons),
            details: stale_details,
        };
    }

    // 4. Duplicate: same signal_id, or same strategy/version/instrument/decision_time
    //    (the instrument is part of the key; order of history does not matter).
    let duplicate = input.history.iter().any(|h| {
        h.signal_id == input.signal_id
            || (h.strategy_id.eq_ignore_ascii_case(&input.strategy_id)
                && h.strategy_version == input.strategy_version
                && h.instrument.eq_ignore_ascii_case(&input.instrument)
                && h.decision_time == input.decision_time)
    });
    if duplicate {
        return SignalValidationOutcome {
            signal_id: input.signal_id.clone(),
            decision: SignalValidationDecision::RejectedDuplicate,
            reasons: vec!["duplicate_signal".to_string()],
            details: vec![format!(
                "signal '{}' duplicates an already accepted signal for {} at {}",
                input.signal_id, input.instrument, input.decision_time
            )],
        };
    }

    // 5. Cooldown (P-06): one chance per reversal_id per strategy/instrument.
    if let Some(reversal_id) = input.reversal_id.as_deref() {
        let used = input.history.iter().any(|h| {
            h.strategy_id.eq_ignore_ascii_case(&input.strategy_id)
                && h.strategy_version == input.strategy_version
                && h.instrument.eq_ignore_ascii_case(&input.instrument)
                && h.reversal_id.as_deref() == Some(reversal_id)
        });
        if used {
            return SignalValidationOutcome {
                signal_id: input.signal_id.clone(),
                decision: SignalValidationDecision::RejectedCooldown,
                reasons: vec!["p06_reversal_already_used".to_string()],
                details: vec![format!(
                    "reversal_id '{reversal_id}' already used for {} (P-06 one chance per reversal)",
                    input.instrument
                )],
            };
        }
    }

    SignalValidationOutcome {
        signal_id: input.signal_id.clone(),
        decision: SignalValidationDecision::Accepted,
        reasons: Vec::new(),
        details: Vec::new(),
    }
}

fn dedup_preserving_order(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Independent K-27 version selection (pure)
// ---------------------------------------------------------------------------

/// Timing metadata of one versioned row for a single slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionedRowTiming {
    pub row_id: i64,
    pub period_end: DateTime<Utc>,
    pub available_at: Option<DateTime<Utc>>,
    pub received_at: DateTime<Utc>,
    /// `Some(original_row_id)` for a correction row; `None` for an original version.
    pub correction_of: Option<i64>,
}

/// Result of selecting the best version available at `as_of` for one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BestVersionAsOf {
    /// No row is eligible at `as_of`.
    None,
    /// The row with this id is the best known version available at `as_of`.
    Selected(i64),
    /// A row with unknown `available_at` would be selected by a loader that accepts `NULL`
    /// availability; K-27 cannot prove when it became known, so the selection is rejected.
    UnknownAvailability(i64),
}

/// Selects the best version available at `as_of` for one slot from raw rows, following `K-27`
/// directly (not the production loaders):
///
/// - bar must be closed: `period_end <= as_of`;
/// - corrections are only known once received: `correction_of.is_none() || received_at <= as_of`;
/// - availability must be known and no later than `as_of`: `available_at` must be `Some` and
///   `<= as_of`; an otherwise-best row with `available_at = None` yields
///   [`BestVersionAsOf::UnknownAvailability`] instead of being silently accepted or ignored.
pub fn select_best_version_as_of(
    rows: &[VersionedRowTiming],
    as_of: DateTime<Utc>,
) -> BestVersionAsOf {
    let eligible_at_close = |r: &&VersionedRowTiming| {
        r.period_end <= as_of && (r.correction_of.is_none() || r.received_at <= as_of)
    };
    let mut best: Option<&VersionedRowTiming> = None;
    for r in rows.iter().filter(eligible_at_close) {
        if best.is_none_or(|b| r.row_id > b.row_id) {
            best = Some(r);
        }
    }
    let Some(best) = best else {
        return BestVersionAsOf::None;
    };
    match best.available_at {
        None => BestVersionAsOf::UnknownAvailability(best.row_id),
        Some(available_at) if available_at <= as_of => BestVersionAsOf::Selected(best.row_id),
        Some(_) => {
            // The highest row_id closed by `as_of` is not known yet; choose the highest
            // eligible row whose availability is known and not in the future.
            let mut alt: Option<&VersionedRowTiming> = None;
            for r in rows
                .iter()
                .filter(eligible_at_close)
                .filter(|r| r.available_at.is_some_and(|a| a <= as_of))
            {
                if alt.is_none_or(|b| r.row_id > b.row_id) {
                    alt = Some(r);
                }
            }
            alt.map_or(BestVersionAsOf::None, |r| {
                BestVersionAsOf::Selected(r.row_id)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;

    fn ts(s: &str) -> DateTime<Utc> {
        utc_from_text(s).unwrap()
    }

    fn base_input() -> SignalValidationInput {
        SignalValidationInput {
            signal_id: "sig-1".into(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            strategy_version: EWMAC_STRATEGY_VERSION.into(),
            instrument: "EURUSD".into(),
            decision_time: ts("2025-01-03T00:00:00Z"),
            reversal_id: Some("rev-1".into()),
            expiry_utc: Some(ts("2025-01-04T00:00:00Z")),
            check_time: ts("2025-01-03T01:00:00Z"),
            data_used: vec![SignalDataUse::bar(
                "bar-1",
                Some(ts("2025-01-03T00:00:00Z")),
                Some(ts("2025-01-03T00:00:00Z")),
                Some(ts("2025-01-03T00:00:00Z")),
                0,
                true,
            )],
            history: vec![],
        }
    }

    #[test]
    fn accepts_valid_signal_and_exact_availability_boundary() {
        let out = validate_signal(&base_input());
        assert!(out.is_accepted(), "{out:?}");
    }

    #[test]
    fn rejects_availability_one_second_after_decision_even_when_bar_time_is_closed() {
        let mut input = base_input();
        input.data_used[0].available_at = Some(ts("2025-01-03T00:00:01Z"));
        let out = validate_signal(&input);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"data_available_after_decision".to_string()));
    }

    #[test]
    fn rejects_unknown_availability_time() {
        let mut input = base_input();
        input.data_used[0].available_at = None;
        let out = validate_signal(&input);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"unknown_availability_time".to_string()));
    }

    #[test]
    fn select_best_version_rejects_null_availability_but_picks_known_best() {
        let as_of = ts("2025-01-03T00:00:00Z");
        let known = VersionedRowTiming {
            row_id: 1,
            period_end: as_of,
            available_at: Some(as_of),
            received_at: as_of,
            correction_of: None,
        };
        assert_eq!(
            select_best_version_as_of(std::slice::from_ref(&known), as_of),
            BestVersionAsOf::Selected(1)
        );
        let mut unknown = known.clone();
        unknown.row_id = 2;
        unknown.available_at = None;
        assert_eq!(
            select_best_version_as_of(&[known, unknown], as_of),
            BestVersionAsOf::UnknownAvailability(2)
        );
    }
    #[test]
    fn c1_availability_boundary_exact_and_both_sides() {
        let mut exact = base_input();
        exact.data_used[0].available_at = Some(exact.decision_time);
        assert!(validate_signal(&exact).is_accepted());

        let mut one_sec_after = exact.clone();
        one_sec_after.data_used[0].available_at =
            Some(exact.decision_time + chrono::Duration::seconds(1));
        let out = validate_signal(&one_sec_after);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"data_available_after_decision".to_string()));

        let mut one_sec_before = exact.clone();
        one_sec_before.data_used[0].available_at =
            Some(exact.decision_time - chrono::Duration::seconds(1));
        assert!(validate_signal(&one_sec_before).is_accepted());
    }

    #[test]
    fn c1_trigger_bar_must_close_at_decision_time() {
        let mut exact = base_input();
        exact.data_used[0].period_end = Some(exact.decision_time);
        assert!(validate_signal(&exact).is_accepted());

        let mut open_trigger = exact.clone();
        open_trigger.data_used[0].period_end =
            Some(exact.decision_time + chrono::Duration::seconds(1));
        let out = validate_signal(&open_trigger);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out.reasons.contains(&"trigger_bar_not_closed".to_string()));

        let mut non_trigger = exact.clone();
        non_trigger.data_used[0].trigger_bar = false;
        non_trigger.data_used[0].period_end =
            Some(exact.decision_time + chrono::Duration::seconds(1));
        let out = validate_signal(&non_trigger);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out.reasons.contains(&"bar_not_closed".to_string()));
    }

    #[test]
    fn c1_unknown_times_rejected_for_bar_and_correction() {
        let mut no_period = base_input();
        no_period.data_used[0].period_end = None;
        let out = validate_signal(&no_period);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out.reasons.contains(&"unknown_period_end".to_string()));

        let mut no_avail = base_input();
        no_avail.data_used[0].available_at = None;
        let out = validate_signal(&no_avail);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"unknown_availability_time".to_string()));

        let mut corr_no_received = base_input();
        corr_no_received.data_used[0].correction_seq = 1;
        corr_no_received.data_used[0].received_at = None;
        let out = validate_signal(&corr_no_received);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"unknown_correction_received_at".to_string()));
    }

    #[test]
    fn c1_correction_received_boundary_and_lookahead() {
        let mut exact = base_input();
        exact.data_used[0].correction_seq = 1;
        exact.data_used[0].received_at = Some(exact.decision_time);
        assert!(validate_signal(&exact).is_accepted());

        let mut after = exact.clone();
        after.data_used[0].received_at = Some(exact.decision_time + chrono::Duration::seconds(1));
        let out = validate_signal(&after);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"correction_received_after_decision".to_string()));
    }

    #[test]
    fn c1_gate_decision_lookahead_and_stale_boundaries() {
        let mut exact = base_input();
        exact.data_used.push(SignalDataUse {
            kind: SignalDataKind::GateDecision,
            data_id: "gate-1".into(),
            period_end: Some(exact.decision_time),
            available_at: Some(exact.decision_time),
            received_at: Some(exact.decision_time),
            correction_seq: 0,
            trigger_bar: false,
        });
        assert!(validate_signal(&exact).is_accepted());

        let mut after = exact.clone();
        after.data_used.last_mut().unwrap().period_end =
            Some(exact.decision_time + chrono::Duration::seconds(1));
        let out = validate_signal(&after);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"gate_decision_after_decision".to_string()));

        let mut stale = exact.clone();
        stale.data_used.last_mut().unwrap().period_end =
            Some(exact.decision_time - chrono::Duration::seconds(1));
        let out = validate_signal(&stale);
        assert_eq!(out.decision, SignalValidationDecision::RejectedStale);
        assert!(out.reasons.contains(&"gate_decision_stale".to_string()));
    }

    #[test]
    fn c1_quote_availability_checked() {
        let mut input = base_input();
        input.data_used = vec![SignalDataUse {
            kind: SignalDataKind::Quote,
            data_id: "quote-1".into(),
            period_end: Some(input.decision_time),
            available_at: Some(input.decision_time + chrono::Duration::seconds(1)),
            received_at: Some(input.decision_time),
            correction_seq: 0,
            trigger_bar: false,
        }];
        let out = validate_signal(&input);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"data_available_after_decision".to_string()));
    }

    #[test]
    fn c1_rule_missing_for_unknown_strategy_or_absent_fields() {
        let mut unknown_strategy = base_input();
        unknown_strategy.strategy_id = "other-strategy".into();
        let out = validate_signal(&unknown_strategy);
        assert_eq!(out.decision, SignalValidationDecision::RejectedRuleMissing);
        assert!(out
            .reasons
            .contains(&VALIDATOR_RULE_MISSING_REASON.to_string()));

        let mut no_expiry = base_input();
        no_expiry.expiry_utc = None;
        let out = validate_signal(&no_expiry);
        assert_eq!(out.decision, SignalValidationDecision::RejectedRuleMissing);
        assert!(out
            .reasons
            .contains(&VALIDATOR_RULE_MISSING_REASON.to_string()));

        let mut no_reversal = base_input();
        no_reversal.reversal_id = None;
        let out = validate_signal(&no_reversal);
        assert_eq!(out.decision, SignalValidationDecision::RejectedRuleMissing);
        assert!(out
            .reasons
            .contains(&VALIDATOR_RULE_MISSING_REASON.to_string()));

        let mut blank_reversal = base_input();
        blank_reversal.reversal_id = Some("   ".into());
        let out = validate_signal(&blank_reversal);
        assert_eq!(out.decision, SignalValidationDecision::RejectedRuleMissing);
    }

    #[test]
    fn c1_expiry_is_inclusive_at_expiry_utc() {
        let mut exact = base_input();
        exact.expiry_utc = Some(ts("2025-01-04T00:00:00Z"));
        exact.check_time = ts("2025-01-04T00:00:00Z");
        assert!(validate_signal(&exact).is_accepted());

        let mut after = exact.clone();
        after.check_time = ts("2025-01-04T00:00:01Z");
        let out = validate_signal(&after);
        assert_eq!(out.decision, SignalValidationDecision::RejectedStale);
        assert!(out.reasons.contains(&"signal_expired".to_string()));

        let mut before = exact;
        before.check_time = ts("2025-01-03T23:59:59Z");
        assert!(validate_signal(&before).is_accepted());
    }

    #[test]
    fn c1_duplicate_detects_id_and_key_independent_of_history_order() {
        let base = base_input();
        let prior = AcceptedSignalRecord {
            signal_id: "sig-prior".into(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            strategy_version: EWMAC_STRATEGY_VERSION.into(),
            instrument: "EURUSD".into(),
            decision_time: base.decision_time,
            reversal_id: Some("rev-prior".into()),
        };
        let mut same_key = base.clone();
        same_key.signal_id = "sig-new".into();
        same_key.history = vec![prior.clone()];
        let out = validate_signal(&same_key);
        assert_eq!(out.decision, SignalValidationDecision::RejectedDuplicate);
        assert!(out.reasons.contains(&"duplicate_signal".to_string()));

        let mut same_id = base.clone();
        same_id.signal_id = prior.signal_id.clone();
        same_id.history = vec![prior.clone()];
        let out = validate_signal(&same_id);
        assert_eq!(out.decision, SignalValidationDecision::RejectedDuplicate);

        let mut other_instrument = base.clone();
        other_instrument.signal_id = "sig-other".into();
        other_instrument.instrument = "USDJPY".into();
        other_instrument.history = vec![prior.clone()];
        assert!(validate_signal(&other_instrument).is_accepted());

        let mut other_time = base.clone();
        other_time.signal_id = "sig-other-time".into();
        other_time.decision_time = base.decision_time + chrono::Duration::days(1);
        other_time.check_time = other_time.decision_time;
        other_time.expiry_utc = Some(other_time.decision_time + chrono::Duration::hours(24));
        other_time.data_used[0].period_end = Some(other_time.decision_time);
        other_time.data_used[0].available_at = Some(other_time.decision_time);
        other_time.data_used[0].received_at = Some(other_time.decision_time);
        other_time.history = vec![prior];
        assert!(validate_signal(&other_time).is_accepted());
    }

    #[test]
    fn c1_cooldown_p06_same_instrument_only() {
        let base = base_input();
        let prior = AcceptedSignalRecord {
            signal_id: "sig-prior".into(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            strategy_version: EWMAC_STRATEGY_VERSION.into(),
            instrument: "EURUSD".into(),
            decision_time: base.decision_time - chrono::Duration::days(1),
            reversal_id: Some("rev-1".into()),
        };
        let mut same_instrument = base.clone();
        same_instrument.signal_id = "sig-2".into();
        same_instrument.reversal_id = Some("rev-1".into());
        same_instrument.history = vec![prior.clone()];
        let out = validate_signal(&same_instrument);
        assert_eq!(out.decision, SignalValidationDecision::RejectedCooldown);
        assert!(out
            .reasons
            .contains(&"p06_reversal_already_used".to_string()));

        let mut other_instrument = same_instrument.clone();
        other_instrument.signal_id = "sig-3".into();
        other_instrument.instrument = "USDJPY".into();
        assert!(validate_signal(&other_instrument).is_accepted());

        let mut other_reversal = same_instrument;
        other_reversal.signal_id = "sig-4".into();
        other_reversal.reversal_id = Some("rev-2".into());
        assert!(validate_signal(&other_reversal).is_accepted());

        let mut other_history_order = base.clone();
        other_history_order.signal_id = "sig-5".into();
        other_history_order.reversal_id = Some("rev-9".into());
        other_history_order.history = vec![prior];
        assert!(validate_signal(&other_history_order).is_accepted());
    }

    #[test]
    fn c1_lookahead_takes_precedence_over_stale_duplicate_and_cooldown() {
        let mut input = base_input();
        input.check_time = ts("2025-01-05T00:00:00Z");
        input.data_used[0].available_at = Some(input.decision_time + chrono::Duration::seconds(1));
        input.history = vec![AcceptedSignalRecord {
            signal_id: "sig-prior".into(),
            strategy_id: EWMAC_STRATEGY_ID.into(),
            strategy_version: EWMAC_STRATEGY_VERSION.into(),
            instrument: "EURUSD".into(),
            decision_time: input.decision_time,
            reversal_id: Some("rev-1".into()),
        }];
        let out = validate_signal(&input);
        assert_eq!(out.decision, SignalValidationDecision::RejectedLookahead);
        assert!(out
            .reasons
            .contains(&"data_available_after_decision".to_string()));
    }

    #[test]
    fn c1_select_best_version_boundaries_exact_and_both_sides() {
        let as_of = ts("2025-01-03T00:00:00Z");
        let base = VersionedRowTiming {
            row_id: 1,
            period_end: as_of,
            available_at: Some(as_of),
            received_at: as_of,
            correction_of: Some(0),
        };
        assert_eq!(
            select_best_version_as_of(std::slice::from_ref(&base), as_of),
            BestVersionAsOf::Selected(1)
        );

        let mut late_close = base.clone();
        late_close.period_end = as_of + chrono::Duration::seconds(1);
        assert_eq!(
            select_best_version_as_of(&[late_close], as_of),
            BestVersionAsOf::None
        );

        let mut late_available = base.clone();
        late_available.available_at = Some(as_of + chrono::Duration::seconds(1));
        assert_eq!(
            select_best_version_as_of(&[late_available], as_of),
            BestVersionAsOf::None
        );

        let mut late_received = base.clone();
        late_received.received_at = as_of + chrono::Duration::seconds(1);
        assert_eq!(
            select_best_version_as_of(&[late_received], as_of),
            BestVersionAsOf::None
        );

        let mut early_available = base.clone();
        early_available.available_at = Some(as_of - chrono::Duration::seconds(1));
        assert_eq!(
            select_best_version_as_of(&[early_available], as_of),
            BestVersionAsOf::Selected(1)
        );
    }

    #[test]
    fn c2_property_shifting_any_used_availability_after_decision_always_rejected() {
        let mut seed: u64 = 0x5eed_1234;
        for _ in 0..200 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let secs = (seed % 86_400) as i64;
            let decision_time = ts("2025-01-03T00:00:00Z") + chrono::Duration::seconds(secs);
            let input = SignalValidationInput {
                signal_id: format!("sig-{secs}"),
                strategy_id: EWMAC_STRATEGY_ID.into(),
                strategy_version: EWMAC_STRATEGY_VERSION.into(),
                instrument: "EURUSD".into(),
                decision_time,
                reversal_id: Some(format!("rev-{secs}")),
                expiry_utc: Some(decision_time + chrono::Duration::hours(24)),
                check_time: decision_time,
                data_used: vec![
                    SignalDataUse::bar(
                        "bar-a",
                        Some(decision_time),
                        Some(decision_time),
                        Some(decision_time),
                        0,
                        true,
                    ),
                    SignalDataUse {
                        kind: SignalDataKind::Quote,
                        data_id: "quote-a".into(),
                        period_end: Some(decision_time),
                        available_at: Some(decision_time),
                        received_at: Some(decision_time),
                        correction_seq: 0,
                        trigger_bar: false,
                    },
                    SignalDataUse {
                        kind: SignalDataKind::GateDecision,
                        data_id: "gate-a".into(),
                        period_end: Some(decision_time),
                        available_at: Some(decision_time),
                        received_at: Some(decision_time),
                        correction_seq: 0,
                        trigger_bar: false,
                    },
                ],
                history: vec![],
            };
            assert!(validate_signal(&input).is_accepted());
            for idx in 0..input.data_used.len() {
                let mut shifted = input.clone();
                let delta = chrono::Duration::seconds(1 + (seed % 3600) as i64);
                shifted.data_used[idx].available_at = Some(decision_time + delta);
                let out = validate_signal(&shifted);
                assert_eq!(
                    out.decision,
                    SignalValidationDecision::RejectedLookahead,
                    "shifting item {idx} must be rejected"
                );
                assert!(out
                    .reasons
                    .contains(&"data_available_after_decision".to_string()));
            }
        }
    }

    #[test]
    fn c2_property_future_unused_rows_do_not_change_selection() {
        let as_of = ts("2025-01-03T00:00:00Z");
        let base_rows = vec![
            VersionedRowTiming {
                row_id: 1,
                period_end: as_of - chrono::Duration::hours(1),
                available_at: Some(as_of - chrono::Duration::hours(1)),
                received_at: as_of - chrono::Duration::hours(1),
                correction_of: None,
            },
            VersionedRowTiming {
                row_id: 2,
                period_end: as_of,
                available_at: Some(as_of),
                received_at: as_of,
                correction_of: None,
            },
        ];
        let baseline = select_best_version_as_of(&base_rows, as_of);
        assert_eq!(baseline, BestVersionAsOf::Selected(2));

        let future_available = VersionedRowTiming {
            row_id: 3,
            period_end: as_of,
            available_at: Some(as_of + chrono::Duration::seconds(1)),
            received_at: as_of,
            correction_of: None,
        };
        let future_closed = VersionedRowTiming {
            row_id: 4,
            period_end: as_of + chrono::Duration::hours(1),
            available_at: Some(as_of + chrono::Duration::hours(1)),
            received_at: as_of + chrono::Duration::hours(1),
            correction_of: None,
        };
        let mut extended = base_rows.clone();
        extended.push(future_available);
        extended.push(future_closed);
        assert_eq!(select_best_version_as_of(&extended, as_of), baseline);
    }
}
