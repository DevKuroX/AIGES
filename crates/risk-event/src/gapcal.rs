//! Pure gap-profile calibration from H1 bid/ask bars (OD-22e, B-04b / P0B-03).
//!
//! - No I/O and no system clock reads: bars, quantile, and minimum observation count are
//!   explicit inputs.
//! - Gap definition (owner decision 22e): `|open of first bar after a break - close of last
//!   bar before the break|`, measured as `max(bid gap, ask gap)` in price units (point-exact
//!   Decimal; never `f64`). Conservative across both exit sides.
//! - Two separate groups: **intra-session** (consecutive bars, or a data hole shorter than
//!   12 hours) and **cross-close** (weekend/holiday break of at least 12 hours).
//! - `G` is the 99% quantile by nearest-rank (`ceil(q * n)`, 1-based) over the ascending
//!   sample; a group with fewer than `min_observations` (100) is omitted -> the profile is
//!   unavailable for that condition (fail-closed).

use aiges_domain::config::{GapProfileConfigV2, GapProfileInstrumentV2, GapQuantiles};
use aiges_domain::{decimal_to_canonical_text, utc_to_text, Decimal};
use chrono::{DateTime, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal_macros::dec;

/// Quantile required by OD-22e.
pub fn gap_calibration_quantile() -> Decimal {
    dec!(0.99)
}
/// Minimum observations per group per instrument required by OD-22e.
pub const GAP_CALIBRATION_MIN_OBSERVATIONS: u64 = 100;
/// Breaks of at least 12 hours are classified as cross-close (weekend/holiday); shorter
/// interruptions (missing bars inside a session) stay in the intra-session group.
pub const CROSS_CLOSE_MIN_GAP_SECONDS: i64 = 12 * 3600;

/// One H1 bar pair (bid + ask) used for calibration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationBar {
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub open_bid: Decimal,
    pub close_bid: Decimal,
    pub open_ask: Decimal,
    pub close_ask: Decimal,
}

/// All paired H1 bars of one instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationInput {
    pub canonical_instrument: String,
    pub point_digits: u32,
    pub bars: Vec<CalibrationBar>,
}

/// Calibration result for one instrument plus diagnostics for the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationOutcome {
    pub instrument: GapProfileInstrumentV2,
    pub intra_session_observations: u64,
    pub cross_close_observations: u64,
    /// Number of intra-session observations whose preceding break was a data hole
    /// (`0 < delta_seconds < 12h`), recorded conservatively inside `intra_session` (P0B-14).
    pub intra_session_data_holes: u64,
    pub intra_session_note: Option<String>,
    pub cross_close_note: Option<String>,
}

/// Nearest-rank quantile over an ascending-sorted slice: 1-based rank `ceil(q * n)`.
pub fn nearest_rank_quantile(sorted_asc: &[Decimal], quantile: Decimal) -> Option<Decimal> {
    if sorted_asc.is_empty() {
        return None;
    }
    if quantile <= Decimal::ZERO {
        return sorted_asc.first().copied();
    }
    if quantile >= Decimal::ONE {
        return sorted_asc.last().copied();
    }
    let n = Decimal::from(sorted_asc.len() as u64);
    let rank = (n * quantile).ceil();
    let mut idx = rank.to_usize().unwrap_or(sorted_asc.len());
    if idx == 0 {
        idx = 1;
    }
    if idx > sorted_asc.len() {
        idx = sorted_asc.len();
    }
    Some(sorted_asc[idx - 1])
}

fn build_group(
    mut values: Vec<Decimal>,
    quantile: Decimal,
    min_observations: u64,
) -> (u64, Option<GapQuantiles>, Option<String>) {
    let n = values.len() as u64;
    if n < min_observations {
        return (
            n,
            None,
            Some(format!(
                "insufficient_observations ({n} < {min_observations}); profile unavailable for this condition (OD-22e fail-closed)"
            )),
        );
    }
    values.sort();
    let p50 = nearest_rank_quantile(&values, dec!(0.50)).expect("non-empty group");
    let p95 = nearest_rank_quantile(&values, dec!(0.95)).expect("non-empty group");
    let p99 = nearest_rank_quantile(&values, quantile).expect("non-empty group");
    let max = *values.last().expect("non-empty group");
    (
        n,
        Some(GapQuantiles {
            observations: n,
            p50_price: p50,
            p95_price: p95,
            p99_price: p99,
            max_price: max,
        }),
        None,
    )
}

/// Pure calibration of one instrument (OD-22e). Deterministic; sorts bars by `period_start`.
pub fn calibrate_instrument(
    input: &CalibrationInput,
    quantile: Decimal,
    min_observations: u64,
) -> CalibrationOutcome {
    let mut bars: Vec<&CalibrationBar> = input.bars.iter().collect();
    bars.sort_by_key(|b| b.period_start);

    let mut intra_values: Vec<Decimal> = Vec::new();
    let mut cross_values: Vec<Decimal> = Vec::new();
    let mut intra_session_data_holes = 0u64;
    for pair in bars.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        if next.period_start <= prev.period_start {
            continue;
        }
        let delta_seconds = (next.period_start - prev.period_end).num_seconds();
        let gap_bid = (next.open_bid - prev.close_bid).abs();
        let gap_ask = (next.open_ask - prev.close_ask).abs();
        let gap = gap_bid.max(gap_ask);
        if delta_seconds < CROSS_CLOSE_MIN_GAP_SECONDS {
            if delta_seconds > 0 {
                intra_session_data_holes += 1;
            }
            intra_values.push(gap);
        } else {
            cross_values.push(gap);
        }
    }

    let (intra_obs, intra_session, intra_note) =
        build_group(intra_values, quantile, min_observations);
    let (cross_obs, cross_close, cross_note) =
        build_group(cross_values, quantile, min_observations);

    let data_period_start = bars
        .first()
        .map(|b| b.period_start)
        .unwrap_or_else(|| DateTime::<Utc>::UNIX_EPOCH);
    let data_period_end = bars
        .last()
        .map(|b| b.period_end)
        .unwrap_or_else(|| DateTime::<Utc>::UNIX_EPOCH);

    CalibrationOutcome {
        instrument: GapProfileInstrumentV2 {
            canonical_instrument: input.canonical_instrument.clone(),
            point_digits: input.point_digits,
            bars_used: bars.len() as u64,
            data_period_start,
            data_period_end,
            intra_session,
            cross_close,
        },
        intra_session_observations: intra_obs,
        cross_close_observations: cross_obs,
        intra_session_data_holes,
        intra_session_note: intra_note,
        cross_close_note: cross_note,
    }
}

fn toml_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

fn render_group(out: &mut String, name: &str, group: &GapQuantiles) {
    out.push_str(&format!("\n[instruments.{name}]\n"));
    out.push_str(&format!("observations = {}\n", group.observations));
    out.push_str(&format!(
        "p50_price = \"{}\"\n",
        decimal_to_canonical_text(&group.p50_price)
    ));
    out.push_str(&format!(
        "p95_price = \"{}\"\n",
        decimal_to_canonical_text(&group.p95_price)
    ));
    out.push_str(&format!(
        "p99_price = \"{}\"\n",
        decimal_to_canonical_text(&group.p99_price)
    ));
    out.push_str(&format!(
        "max_price = \"{}\"\n",
        decimal_to_canonical_text(&group.max_price)
    ));
}

/// Renders a conditional gap profile as deterministic UTF-8 TOML (LF, one trailing newline).
/// The `sha256` field of `profile` is not written into the document; it is derived from the
/// canonical text when the loader reads the file back (ADR-032).
pub fn render_gap_profile_v2_toml(profile: &GapProfileConfigV2) -> String {
    let mut out = String::new();
    out.push_str("# AIGES conditional gap profile — calibrated from provider H1 bid/ask bars (OD-22e, K-41, P0B-14).\n");
    out.push_str("#\n");
    out.push_str(
        "# Generated by `aiges-gapcal` (read-only over the H1 database). Do not edit by hand.\n",
    );
    out.push_str("# G = 99% nearest-rank quantile of |open after break - close before break| in price units\n");
    out.push_str("# (max of bid and ask gap). Cross-close = break >= 12h (weekend/holiday); intra-session = consecutive bars or break < 12h.\n");
    out.push_str("# Status `calibrated_exploratory_od22` is production-eligible; `synthetic_test_only` is rejected on the production path (F-75).\n");
    out.push_str("# Point-in-time data cutoff prevents data leakage; selection leakage is governed separately (K-41).\n");
    out.push_str("# G is not a guarantee of maximum loss (FR-RISK-19).\n");
    out.push('\n');
    out.push_str(&format!(
        "version = \"{}\"\n",
        toml_escape(&profile.version)
    ));
    out.push_str(&format!("status = \"{}\"\n", toml_escape(&profile.status)));
    out.push_str(&format!("source = \"{}\"\n", toml_escape(&profile.source)));
    out.push_str(&format!(
        "data_version = \"{}\"\n",
        toml_escape(&profile.data_version)
    ));
    out.push_str(&format!(
        "quantile = \"{}\"\n",
        decimal_to_canonical_text(&profile.quantile)
    ));
    out.push_str(&format!(
        "min_observations = {}\n",
        profile.min_observations
    ));
    out.push_str(&format!(
        "methodology = \"{}\"\n",
        toml_escape(&profile.methodology)
    ));
    out.push_str(&format!(
        "data_cutoff = \"{}\"\n",
        utc_to_text(&profile.data_cutoff)
    ));
    out.push_str(&format!(
        "valid_from = \"{}\"\n",
        utc_to_text(&profile.valid_from)
    ));
    out.push_str(&format!(
        "valid_to = \"{}\"\n",
        utc_to_text(&profile.valid_to)
    ));
    out.push_str(&format!(
        "recorded_at = \"{}\"\n",
        utc_to_text(&profile.recorded_at)
    ));

    for inst in &profile.instruments {
        out.push_str("\n[[instruments]]\n");
        out.push_str(&format!(
            "canonical_instrument = \"{}\"\n",
            toml_escape(&inst.canonical_instrument)
        ));
        out.push_str(&format!("point_digits = {}\n", inst.point_digits));
        out.push_str(&format!("bars_used = {}\n", inst.bars_used));
        out.push_str(&format!(
            "data_period_start = \"{}\"\n",
            utc_to_text(&inst.data_period_start)
        ));
        out.push_str(&format!(
            "data_period_end = \"{}\"\n",
            utc_to_text(&inst.data_period_end)
        ));
        if let Some(group) = &inst.intra_session {
            render_group(&mut out, "intra_session", group);
        }
        if let Some(group) = &inst.cross_close {
            render_group(&mut out, "cross_close", group);
        }
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::config::load_gap_profile_v2_from_str;
    use chrono::Duration;
    use rust_decimal_macros::dec;

    fn base_time() -> DateTime<Utc> {
        aiges_domain::utc_from_text("2026-01-05T00:00:00Z").unwrap()
    }

    fn bar(start: DateTime<Utc>, open: Decimal, close: Decimal) -> CalibrationBar {
        // Ask = bid + 0.00010 constant, so bid and ask gaps are identical.
        CalibrationBar {
            period_start: start,
            period_end: start + Duration::hours(1),
            open_bid: open,
            close_bid: close,
            open_ask: open + dec!(0.00010),
            close_ask: close + dec!(0.00010),
        }
    }

    /// 101 blocks of 2 consecutive hourly bars separated by 5-day breaks:
    /// - intra-session gap of block k (k=1..=101) = k * 0.00001
    /// - cross-close gap after block k (k=1..=100) = (200 + k) * 0.00001
    fn synthetic_bars(blocks: usize) -> Vec<CalibrationBar> {
        let mut bars = Vec::new();
        for k in 1..=blocks {
            let block_start = base_time() + Duration::days(7 * (k as i64 - 1));
            let intra_gap = Decimal::from(k as u64) * dec!(0.00001);
            // Block bar A: open=1.00000, close=1.00000.
            bars.push(bar(block_start, dec!(1.00000), dec!(1.00000)));
            // Block bar B: open = 1.00000 + intra_gap; close = 1.00000 - cross_gap_k so that
            // the next block's bar A open (1.00000) minus this close equals cross_gap_k.
            let cross_gap = Decimal::from((200 + k) as u64) * dec!(0.00001);
            let close_b = dec!(1.00000) - cross_gap;
            bars.push(bar(
                block_start + Duration::hours(1),
                dec!(1.00000) + intra_gap,
                close_b,
            ));
        }
        bars
    }

    /// The gap is the larger of the bid and ask gap (spread widening at the open counts).
    #[test]
    fn gap_uses_the_larger_of_bid_and_ask() {
        let first = bar(base_time(), dec!(1.00000), dec!(1.00000));
        let mut wide_ask = bar(
            base_time() + Duration::hours(1),
            dec!(1.00001),
            dec!(1.00001),
        );
        wide_ask.open_ask += dec!(0.00050);
        let out = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars: vec![first, wide_ask],
            },
            gap_calibration_quantile(),
            1,
        );
        assert_eq!(
            out.instrument.intra_session.unwrap().max_price,
            dec!(0.00051)
        );
    }

    #[test]
    fn calibration_on_synthetic_data_matches_known_nearest_rank_quantiles() {
        let bars = synthetic_bars(101);
        let outcome = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars,
            },
            gap_calibration_quantile(),
            GAP_CALIBRATION_MIN_OBSERVATIONS,
        );
        assert_eq!(outcome.instrument.bars_used, 202);
        assert_eq!(outcome.intra_session_observations, 101);
        assert_eq!(outcome.cross_close_observations, 100);
        let intra = outcome.instrument.intra_session.as_ref().unwrap();
        // n=101: p50 rank ceil(50.5)=51 -> 0.00051; p95 ceil(95.95)=96 -> 0.00096;
        // p99 ceil(99.99)=100 -> 0.00100; max = 0.00101.
        assert_eq!(intra.observations, 101);
        assert_eq!(intra.p50_price, dec!(0.00051));
        assert_eq!(intra.p95_price, dec!(0.00096));
        assert_eq!(intra.p99_price, dec!(0.00100));
        assert_eq!(intra.max_price, dec!(0.00101));
        assert_eq!(intra.gap(), dec!(0.00100));

        let cross = outcome.instrument.cross_close.as_ref().unwrap();
        // n=100 values 201..=300 * 0.00001: p50 rank 50 -> 0.00250; p95 -> 0.00295;
        // p99 -> 0.00299; max -> 0.00300.
        assert_eq!(cross.observations, 100);
        assert_eq!(cross.p50_price, dec!(0.00250));
        assert_eq!(cross.p95_price, dec!(0.00295));
        assert_eq!(cross.p99_price, dec!(0.00299));
        assert_eq!(cross.max_price, dec!(0.00300));
    }

    #[test]
    fn calibration_omits_groups_below_min_observations_fail_closed() {
        // 100 blocks -> 100 intra gaps, only 99 cross-close gaps.
        let outcome = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars: synthetic_bars(100),
            },
            gap_calibration_quantile(),
            GAP_CALIBRATION_MIN_OBSERVATIONS,
        );
        assert_eq!(outcome.cross_close_observations, 99);
        assert!(outcome.instrument.cross_close.is_none());
        assert!(outcome
            .cross_close_note
            .as_deref()
            .unwrap()
            .contains("99 < 100"));
        assert!(outcome.instrument.intra_session.is_some());

        // 99 blocks -> 99 intra gaps -> intra also unavailable.
        let small = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars: synthetic_bars(99),
            },
            gap_calibration_quantile(),
            GAP_CALIBRATION_MIN_OBSERVATIONS,
        );
        assert_eq!(small.intra_session_observations, 99);
        assert!(small.instrument.intra_session.is_none());
        assert!(small.instrument.cross_close.is_none());
    }

    #[test]
    fn short_data_holes_stay_intra_session_and_long_breaks_are_cross_close() {
        // 2 bars with a 1-hour missing bar (delta 3600s) -> intra-session.
        let t = base_time();
        let bars = vec![
            bar(t, dec!(1.00000), dec!(1.00000)),
            bar(t + Duration::hours(2), dec!(1.00050), dec!(1.00050)),
        ];
        let outcome = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars,
            },
            gap_calibration_quantile(),
            1,
        );
        assert_eq!(outcome.intra_session_observations, 1);
        assert_eq!(outcome.cross_close_observations, 0);
        assert_eq!(
            outcome.instrument.intra_session.as_ref().unwrap().p99_price,
            dec!(0.00050)
        );

        // 13-hour break -> cross-close.
        let bars = vec![
            bar(t, dec!(1.00000), dec!(1.00000)),
            bar(t + Duration::hours(14), dec!(1.00200), dec!(1.00200)),
        ];
        let outcome = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars,
            },
            gap_calibration_quantile(),
            1,
        );
        assert_eq!(outcome.intra_session_observations, 0);
        assert_eq!(outcome.cross_close_observations, 1);
        assert_eq!(
            outcome.instrument.cross_close.as_ref().unwrap().p99_price,
            dec!(0.00200)
        );
    }

    #[test]
    fn rendered_profile_round_trips_through_fail_closed_loader() {
        let outcome = calibrate_instrument(
            &CalibrationInput {
                canonical_instrument: "TESTUSD".to_string(),
                point_digits: 5,
                bars: synthetic_bars(101),
            },
            gap_calibration_quantile(),
            GAP_CALIBRATION_MIN_OBSERVATIONS,
        );
        let recorded_at = outcome.instrument.data_period_end;
        let profile = GapProfileConfigV2 {
            version: aiges_domain::config::GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION.to_string(),
            sha256: String::new(),
            status: aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22.to_string(),
            source: "synthetic_test".to_string(),
            data_version: "synthetic-h1-v1".to_string(),
            quantile: gap_calibration_quantile(),
            min_observations: GAP_CALIBRATION_MIN_OBSERVATIONS,
            methodology: "synthetic test".to_string(),
            data_cutoff: recorded_at,
            valid_from: recorded_at,
            valid_to: recorded_at + Duration::days(365),
            recorded_at,
            instruments: vec![outcome.instrument.clone()],
        };
        let toml_text = render_gap_profile_v2_toml(&profile);
        let loaded = load_gap_profile_v2_from_str(&toml_text).expect("rendered TOML must load");
        assert_eq!(loaded.status, profile.status);
        assert_eq!(loaded.instruments.len(), 1);
        assert_eq!(loaded.instruments[0], outcome.instrument);
        assert_eq!(loaded.sha256.len(), 64);
        assert_ne!(loaded.sha256, profile.sha256);
    }
}
