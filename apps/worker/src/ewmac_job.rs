//! Worker job runner for EWMAC 16/64 daily v1 (`JobType::RunEwmacStrategy`, `B-02` / `P0B-06`,
//! `K-56` Option A synthetic-only storage in `job_reports`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::GapProfileAccessMode;
use aiges_domain::{
    compute_ewmac_decisions_digest, load_cost_model, load_ewmac_run_config,
    load_forecast_combination_config, load_gap_profile_config, load_instrument_spec_config,
    load_venue_holidays_config, utc_from_text, utc_to_text, AuditedValue, DataOriginClass, Decimal,
    Direction, EventAssessment, EventDecision, EwmacAccountDecisionRecord, EwmacDecisionKind,
    EwmacDecisionRecord, EwmacJobReportPayload, EwmacReportCounts, EwmacSignalCandidate,
    EwmacTrialIdentity, ExitEventSequenceState, ExitKind, InstrumentSpecEntry, MarketClass,
    PositionState, PriorExitEventStatus, ReportContract, ResearchDecision, RiskDecision,
    SwapCostInput, SwapMode, SyntheticOriginProof, EWMAC_STORAGE_PROFILE, EWMAC_STRATEGY_ID,
    EWMAC_STRATEGY_VERSION, EWMAC_TRIAL_MUTABILITY_DISCLAIMER, REASON_NON_SYNTHETIC_INPUT,
    REPORT_SCHEMA_VERSION,
};
use aiges_research::{
    build_eligible_mid_daily_bars, compute_signal_id, evaluate_ewmac_decision, is_trading_day,
    previous_trading_day, select_quote_from_h1, validate_ewmac_calendar_instrument,
    DerivedDailyBarInput, EwmacDecisionInput, H1BarInput, EWMAC_ENTRY_ATR_MULT, EWMAC_EXPIRY_HOURS,
    EWMAC_FORECAST_SCALAR, EWMAC_MAX_QUOTE_AGE_SECONDS, EWMAC_SL_ATR_MULT,
    EWMAC_TIMEOUT_TRADING_DAYS, EWMAC_WARMUP_BARS,
};
use aiges_risk_event::{
    build_trade_proposals, evaluate_tier1_signal_reversal_ewmac, AccountCostBreakdown,
    AccountRiskInput, AccountRiskSnapshot, AutomationLevel, CardField, CommissionFxOrientation,
    InstrumentOrigin, InstrumentRiskSpec, SignalCardSignal, StrategyPromotionStatus, Tier1Proposal,
    REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED,
};
use aiges_storage::{
    sha256_hex_bytes, validate_single_calendar_sha, SqliteMarketStore, StoredIntradayBarWithOrigin,
};
use chrono::{Duration, NaiveDate};
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use crate::runner::{ExecError, JobRunOutput, JobRuntime, EXNESS_VENUE};

pub const EWMAC_ENGINE_VERSION: &str = "aiges-worker-ewmac-v0.1.0";

/// Parameters stored in `jobs.payload_json` for `JobType::RunEwmacStrategy`.
/// `trial_identity` and `trial_hash_sha256` are embedded at submission time BEFORE execution
/// (`Bab 4.8`, `M21`, `M22`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunEwmacStrategyParams {
    pub run_config_path: String,
    pub instrument: String,
    pub end_time_utc: String,
    #[serde(default)]
    pub start_time_utc: Option<String>,
    #[serde(default)]
    pub warm_up: Option<bool>,
    #[serde(default)]
    pub event_lockout: Option<bool>,
    pub trial_identity: EwmacTrialIdentity,
    pub trial_hash_sha256: String,
}

/// Resolves a config path relative to CWD, or relative to workspace root (`CARGO_MANIFEST_DIR/../..`).
pub fn resolve_config_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if p.exists() {
        return Ok(p);
    }
    if p.is_relative() {
        if let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
            let ws_path = PathBuf::from(manifest_dir).join("../..").join(&p);
            if ws_path.exists() {
                return Ok(ws_path);
            }
        }
    }
    Err(format!("config file '{raw}' not found"))
}

fn ewmac_parameters_map() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("ema_fast".to_string(), "16".to_string());
    m.insert("ema_slow".to_string(), "64".to_string());
    m.insert("vol_ewma_span".to_string(), "32".to_string());
    m.insert("atr_period".to_string(), "20".to_string());
    m.insert(
        "forecast_scalar".to_string(),
        EWMAC_FORECAST_SCALAR.to_string(),
    );
    m.insert(
        "entry_atr_mult".to_string(),
        EWMAC_ENTRY_ATR_MULT.to_string(),
    );
    m.insert("sl_atr_mult".to_string(), EWMAC_SL_ATR_MULT.to_string());
    m.insert("warmup_bars".to_string(), EWMAC_WARMUP_BARS.to_string());
    m.insert(
        "timeout_trading_days".to_string(),
        EWMAC_TIMEOUT_TRADING_DAYS.to_string(),
    );
    m.insert("expiry_hours".to_string(), EWMAC_EXPIRY_HOURS.to_string());
    m.insert(
        "max_quote_age_seconds".to_string(),
        EWMAC_MAX_QUOTE_AGE_SECONDS.to_string(),
    );
    m.insert("cost_atr_max_ratio".to_string(), "0.2".to_string());
    m.insert("swap_expected_nights".to_string(), "70".to_string());
    m
}

/// Builds validated [`RunEwmacStrategyParams`] and computes `trial_hash_sha256` BEFORE inserting
/// the job row into SQLite (`M21`, `M22`, `K-47`).
pub fn build_ewmac_job_params(
    run_config_path: &Path,
    instrument: &str,
    end_time_utc: &str,
    start_time_utc: Option<String>,
    warm_up: Option<bool>,
    event_lockout: Option<bool>,
) -> Result<RunEwmacStrategyParams, String> {
    let run_cfg = load_ewmac_run_config(run_config_path).map_err(|e| e.to_string())?;
    let cal_path = resolve_config_path(&run_cfg.calendar_path)?;
    let cal_cfg = load_venue_holidays_config(&cal_path).map_err(|e| e.to_string())?;
    let (norm_symbol, _) = exness_listing_id(instrument).map_err(|e| e.to_string())?;
    validate_ewmac_calendar_instrument(&cal_cfg, &norm_symbol).map_err(|e| e.to_string())?;

    let fc_path = resolve_config_path(&run_cfg.forecast_config_path)?;
    let fc_cfg = load_forecast_combination_config(&fc_path).map_err(|e| e.to_string())?;
    let cm_path = resolve_config_path(&run_cfg.cost_model_path)?;
    let cm_cfg = load_cost_model(&cm_path).map_err(|e| e.to_string())?;
    let inst_path = resolve_config_path(&run_cfg.instrument_config_path)?;
    let inst_cfg = load_instrument_spec_config(&inst_path).map_err(|e| e.to_string())?;
    if inst_cfg.find(&norm_symbol).is_none() {
        return Err(format!(
            "instrument '{norm_symbol}' missing from instrument specs config '{}'",
            inst_path.display()
        ));
    }

    // Validate timestamps fail-closed before job submission.
    let end_ts = utc_from_text(end_time_utc).map_err(|e| e.to_string())?;
    if let Some(ref s) = start_time_utc {
        let start_ts = utc_from_text(s).map_err(|e| e.to_string())?;
        if start_ts > end_ts {
            return Err(format!(
                "start_time_utc ({}) must not be after end_time_utc ({})",
                utc_to_text(&start_ts),
                utc_to_text(&end_ts)
            ));
        }
    }

    let trial_identity = EwmacTrialIdentity {
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        parameters: ewmac_parameters_map(),
        forecast_config_version: fc_cfg.version,
        forecast_config_sha256: fc_cfg.sha256,
        cost_model_version: cm_cfg.version,
        cost_model_sha256: cm_cfg.sha256,
        swap_mode: run_cfg.swap_mode,
        instrument_config_version: inst_cfg.version,
        instrument_config_sha256: inst_cfg.sha256,
    };
    let trial_hash_sha256 = trial_identity
        .trial_hash_sha256()
        .map_err(|e| e.to_string())?;

    Ok(RunEwmacStrategyParams {
        run_config_path: run_config_path.to_string_lossy().to_string(),
        instrument: norm_symbol,
        end_time_utc: utc_to_text(&end_ts),
        start_time_utc,
        warm_up,
        event_lockout,
        trial_identity,
        trial_hash_sha256,
    })
}

fn to_h1_input(b: &StoredIntradayBarWithOrigin) -> H1BarInput {
    H1BarInput {
        observation_id: b.observation_id,
        period_start: b.period_start,
        period_end: b.period_end,
        price_basis: b.price_basis,
        open: b.open,
        high: b.high,
        low: b.low,
        close: b.close,
        data_quality: b.data_quality,
        received_at: b.received_at,
    }
}

fn build_instrument_risk_spec(entry: &InstrumentSpecEntry) -> InstrumentRiskSpec {
    InstrumentRiskSpec {
        canonical_instrument: entry.canonical_instrument.clone(),
        asset_class: MarketClass::Forex,
        base_currency: Some(entry.base_currency.clone()),
        quote_currency: entry.quote_currency.clone(),
        contract_size: entry.contract_size,
        tick_size: entry.tick_size,
        lot_min: entry.lot_min,
        lot_step: entry.lot_step,
        margin_requirement_rate: entry.margin_requirement_rate,
    }
}

fn swap_cost_input_for_mode(swap_mode: SwapMode) -> SwapCostInput {
    match swap_mode {
        SwapMode::Zero => SwapCostInput::ZeroMode,
        // `cost_model.fx_exploratory_v0_1.toml` declares `account_currency_per_lot_per_night`,
        // which is unverified on Exness -> must REJECT fail-closed (P-10, Bab 4.7, M14).
        SwapMode::Full => SwapCostInput::UnverifiedUnit {
            declared_unit: "account_currency_per_lot_per_night".to_string(),
            reason: "Exness swap unit is unverified in P0B-06 (P-10); cannot price full swap"
                .to_string(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_accounts_for_candidate(
    store: &SqliteMarketStore,
    listing_id: &aiges_domain::ListingId,
    candidate: &EwmacSignalCandidate,
    atr_unrounded: Decimal,
    requires_closed_signal_id: Option<String>,
    run_cfg: &aiges_domain::EwmacRunConfig,
    spec_entry: &InstrumentSpecEntry,
    rules: &aiges_domain::Tier1MasterRules,
    cost_model: &aiges_domain::CostModel,
    gap_profile: &aiges_domain::GapProfileConfig,
    trial_hash_sha256: &str,
    event_lockout: bool,
    provenance: SyntheticOriginProof,
) -> Result<Vec<EwmacAccountDecisionRecord>, ExecError> {
    let risk_spec = build_instrument_risk_spec(spec_entry);
    let swap_input = swap_cost_input_for_mode(run_cfg.swap_mode);
    let event_assessment = if event_lockout {
        EventAssessment {
            event_decision: EventDecision::Lockout,
            trading_calendar_status: "venue_calendar_open".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec!["synthetic_test_lockout".to_string()],
        }
    } else {
        EventAssessment {
            event_decision: EventDecision::Warning,
            trading_calendar_status: "venue_calendar_open".to_string(),
            macro_calendar_status: "deferred_no_provider".to_string(),
            news_metadata_status: "optional_not_loaded".to_string(),
            reasons: vec!["macro_calendar_deferred_no_provider (FR-EVENT-08)".to_string()],
        }
    };

    // Primary Signal Quality cohort (L-20): account_eval_time == signal decision_time.
    let eval_time = candidate.decision_time;
    let quote_bars = store.load_intraday_bars_as_of_with_origin(listing_id, "H1", eval_time)?;
    let quote_inputs: Vec<H1BarInput> = quote_bars.iter().map(to_h1_input).collect();
    let acct_quote = select_quote_from_h1(&quote_inputs, eval_time);

    // If commission currency A != quote currency B and this pair is A/B, reuse the pair's quote.
    let (fx_comm_quote, fx_orient) = if cost_model
        .account_currency
        .eq_ignore_ascii_case(&spec_entry.base_currency)
        && !cost_model
            .account_currency
            .eq_ignore_ascii_case(&spec_entry.quote_currency)
    {
        (
            acct_quote.clone(),
            CommissionFxOrientation::BaseIsCommission,
        )
    } else {
        (None, CommissionFxOrientation::BaseIsCommission)
    };

    let card_signal = SignalCardSignal {
        signal_id: candidate.signal_id.clone(),
        signal_time: candidate.decision_time,
        strategy_id: candidate.strategy_id.clone(),
        strategy_version: candidate.strategy_version.clone(),
        engine_version: candidate.engine_version.clone(),
        promotion_status: StrategyPromotionStatus::Research,
        instrument_origin: InstrumentOrigin::UserSelected,
        valid_until: Some(candidate.expiry_utc),
        research_decision: ResearchDecision::SignalCandidate,
        abstain_reason: None,
        direction: Some(candidate.direction),
        entry_mode: Some(aiges_domain::EntryMode::WaitLimitLevel),
        entry_zone_low: Some(candidate.entry_zone_low),
        entry_zone_high: Some(candidate.entry_zone_high),
        entry_worst: Some(candidate.entry_limit_price),
        stop_loss: Some(candidate.stop_loss),
        take_profit: None,
        exit_kind: Some(ExitKind::SignalReversal),
        timeout_seconds: Some((candidate.timeout_utc - candidate.decision_time).num_seconds()),
        trailing_or_partial: None,
        supporting_evidence: vec![],
        opposing_evidence: vec![],
        market_condition: Some("data_origin=synthetic_fixture".to_string()),
        nearest_event: Some(event_assessment.macro_calendar_status.clone()),
        signal_reversal_substitute: Some(format!(
            "OD-21 cost gate <= 0.2*ATR (swap_mode={})",
            run_cfg.swap_mode.as_str()
        )),
    };

    let mut out = Vec::with_capacity(run_cfg.accounts.len());
    for acct_cfg in &run_cfg.accounts {
        let proposal = Tier1Proposal {
            canonical_instrument: candidate.instrument.clone(),
            direction: candidate.direction,
            entry_worst: candidate.entry_limit_price,
            stop_loss: candidate.stop_loss,
            take_profit: None,
            exit_kind: ExitKind::SignalReversal,
            bid: acct_quote.as_ref().map(|q| q.bid),
            ask: acct_quote.as_ref().map(|q| q.ask),
            decision_time: eval_time,
        };
        let acct_snapshot = AccountRiskSnapshot {
            account_id: acct_cfg.account_id.clone(),
            account_currency: acct_cfg.account_currency.clone(),
            equity: acct_cfg.equity,
            margin_used: acct_cfg.margin_used,
            open_positions: vec![],
        };
        let tier1_out = evaluate_tier1_signal_reversal_ewmac(
            &proposal,
            candidate.mid_signal,
            atr_unrounded,
            acct_quote.as_ref(),
            fx_comm_quote.as_ref(),
            fx_orient,
            &swap_input,
            event_assessment.event_decision,
            requires_closed_signal_id.clone(),
            &risk_spec,
            &acct_snapshot,
            rules,
            cost_model,
            Some(gap_profile),
            &[],
            GapProfileAccessMode::SyntheticFixtureVerified(provenance),
        );

        let cg = tier1_out.cost_gate.as_ref();
        let spread_av = match cg.and_then(|c| c.spread_cost) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("spread_unavailable"),
        };
        let slip_av = match cg.and_then(|c| c.slippage_cost) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("slippage_unavailable"),
        };
        let comm_av = match cg.and_then(|c| c.commission_cost) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("commission_unavailable"),
        };
        let swap_av = match cg.and_then(|c| c.swap_cost) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("swap_unit_unverified_or_unavailable"),
        };
        let total_av = match cg.and_then(|c| c.total_cost) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("total_cost_unavailable"),
        };
        let ratio_av = match cg.and_then(|c| c.cost_atr_ratio) {
            Some(v) => AuditedValue::known(v),
            None => AuditedValue::unknown("cost_atr_ratio_unavailable"),
        };

        let sized = matches!(
            tier1_out.assessment.decision,
            RiskDecision::Allow | RiskDecision::Reduce
        );
        let lot_av = if sized {
            AuditedValue::known(tier1_out.assessment.lot_size)
        } else {
            AuditedValue::not_applicable("account_rejected_or_not_sized")
        };
        let margin_av = if sized {
            AuditedValue::known(tier1_out.assessment.margin_required)
        } else {
            AuditedValue::not_applicable("account_rejected_or_not_sized")
        };
        let prisk_av = if sized {
            AuditedValue::known(tier1_out.assessment.planned_risk)
        } else {
            AuditedValue::not_applicable("account_rejected_or_not_sized")
        };
        let srisk_av = if sized {
            AuditedValue::known(tier1_out.assessment.stressed_risk)
        } else {
            AuditedValue::not_applicable("account_rejected_or_not_sized")
        };

        let acct_input = AccountRiskInput {
            provider: "synthetic_demo".to_string(),
            account_id: acct_cfg.account_id.clone(),
            automation_level: AutomationLevel::L1,
            equity: acct_cfg.equity,
            max_margin_utilization_pct: rules.max_margin_utilization_pct,
            tier1: tier1_out.assessment.clone(),
            portfolio: None,
            cost_breakdown: AccountCostBreakdown {
                spread: match cg.and_then(|c| c.spread_cost) {
                    Some(v) => CardField::available(v),
                    None => CardField::unavailable("spread_unavailable"),
                },
                commission: match cg.and_then(|c| c.commission_cost) {
                    Some(v) => CardField::available(v),
                    None => CardField::unavailable("commission_unavailable"),
                },
                swap: match cg.and_then(|c| c.swap_cost) {
                    Some(v) => CardField::available(v),
                    None => CardField::unavailable("swap_unit_unverified_or_unavailable"),
                },
            },
            event: event_assessment.clone(),
        };
        let proposals =
            build_trade_proposals(&card_signal, &risk_spec, EXNESS_VENUE, &[acct_input])
                .map_err(|e| ExecError::Failed(format!("signal card build failed: {e}")))?;
        let proposal_json = serde_json::to_string(&proposals[0])?;
        let signal_card_json = serde_json::to_string(&proposals[0].card)?;

        let rec = EwmacAccountDecisionRecord {
            signal_id: candidate.signal_id.clone(),
            reversal_id: candidate.reversal_id.clone(),
            account_id: acct_cfg.account_id.clone(),
            account_currency: acct_cfg.account_currency.clone(),
            trial_hash_sha256: trial_hash_sha256.to_string(),
            account_eval_time: eval_time,
            requires_closed_signal_id: tier1_out.requires_closed_signal_id,
            data_origin: DataOriginClass::SyntheticFixture,
            event_decision: event_assessment.event_decision,
            decision: tier1_out.assessment.decision,
            reason_codes: tier1_out.assessment.reason_codes,
            reasons: tier1_out.assessment.reasons,
            account_quote: acct_quote.clone(),
            fx_conversion_quote: fx_comm_quote.clone(),
            spread_cost: spread_av,
            slippage_cost: slip_av,
            commission_cost: comm_av,
            swap_cost: swap_av,
            total_cost: total_av,
            cost_atr_ratio: ratio_av,
            cost_accepted: cg.map(|c| c.accepted),
            lot_size: lot_av,
            margin_required: margin_av,
            planned_risk: prisk_av,
            stressed_risk: srisk_av,
            portfolio_risk: AuditedValue::not_applicable(REASON_PORTFOLIO_ASSESSMENT_NOT_PROVIDED),
            signal_card_json: Some(signal_card_json),
            proposal_json: Some(proposal_json),
        };
        rec.validate()?;
        out.push(rec);
    }
    Ok(out)
}

pub(super) fn run_ewmac_strategy(
    rt: &mut JobRuntime<'_>,
    params: RunEwmacStrategyParams,
) -> Result<JobRunOutput, ExecError> {
    let run_cfg_path = resolve_config_path(&params.run_config_path).map_err(ExecError::Failed)?;
    let run_cfg = load_ewmac_run_config(&run_cfg_path)?;
    let cal_path = resolve_config_path(&run_cfg.calendar_path).map_err(ExecError::Failed)?;
    let cal_cfg = load_venue_holidays_config(&cal_path)?;
    let fc_path = resolve_config_path(&run_cfg.forecast_config_path).map_err(ExecError::Failed)?;
    let fc_cfg = load_forecast_combination_config(&fc_path)?;
    let cm_path = resolve_config_path(&run_cfg.cost_model_path).map_err(ExecError::Failed)?;
    let cm_cfg = load_cost_model(&cm_path)?;
    let rules_path = resolve_config_path(&run_cfg.master_rules_path).map_err(ExecError::Failed)?;
    let rules_v2 = aiges_domain::config::load_tier1_master_rules_v2(&rules_path)?;
    let rules_v1 = rules_v2.to_v1();
    let gp_path = resolve_config_path(&run_cfg.gap_profile_path).map_err(ExecError::Failed)?;
    let gp_cfg = load_gap_profile_config(&gp_path)?;
    let inst_path =
        resolve_config_path(&run_cfg.instrument_config_path).map_err(ExecError::Failed)?;
    let inst_cfg = load_instrument_spec_config(&inst_path)?;

    let (norm_symbol, listing_id) = exness_listing_id(&params.instrument)?;
    validate_ewmac_calendar_instrument(&cal_cfg, &norm_symbol)?;
    let spec_entry = inst_cfg.find(&norm_symbol).ok_or_else(|| {
        ExecError::Failed(format!(
            "instrument '{norm_symbol}' missing from instrument specs config '{}'",
            inst_path.display()
        ))
    })?;

    // Verify trial hash integrity against loaded configs BEFORE touching decisions (M21, M22).
    let expected_trial_hash = params.trial_identity.trial_hash_sha256()?;
    if params.trial_hash_sha256 != expected_trial_hash {
        return Err(ExecError::Failed(format!(
            "trial_hash_sha256 mismatch in job payload: declared {} != computed {}",
            params.trial_hash_sha256, expected_trial_hash
        )));
    }
    if params.trial_identity.strategy_id != EWMAC_STRATEGY_ID
        || params.trial_identity.strategy_version != EWMAC_STRATEGY_VERSION
        || params.trial_identity.parameters != ewmac_parameters_map()
    {
        return Err(ExecError::Failed(
            "trial_identity strategy, version, or parameters differ from the running code"
                .to_string(),
        ));
    }
    if params.trial_identity.forecast_config_sha256 != fc_cfg.sha256
        || params.trial_identity.cost_model_sha256 != cm_cfg.sha256
        || params.trial_identity.instrument_config_sha256 != inst_cfg.sha256
        || params.trial_identity.forecast_config_version != fc_cfg.version
        || params.trial_identity.cost_model_version != cm_cfg.version
        || params.trial_identity.instrument_config_version != inst_cfg.version
        || params.trial_identity.swap_mode != run_cfg.swap_mode
    {
        return Err(ExecError::Failed(
            "loaded config SHA, version, or swap_mode does not match job trial_identity"
                .to_string(),
        ));
    }

    let end_ts = utc_from_text(&params.end_time_utc)?;
    let end_date = end_ts.date_naive();
    let start_date_override = params
        .start_time_utc
        .as_deref()
        .map(utc_from_text)
        .transpose()?
        .map(|t| t.date_naive());

    // Check derived daily bars exist for this exact calendar SHA (Bab 4.9).
    let all_derived_latest = rt.store.load_derived_daily_bars(
        &listing_id,
        "00:00",
        "merge_sunday_into_monday",
        DERIVED_DAILY_ALGORITHM_VERSION,
        &cal_cfg.sha256,
    )?;
    if all_derived_latest.is_empty() {
        return Err(ExecError::Failed(format!(
            "derived daily bars ({DERIVED_DAILY_ALGORITHM_VERSION}, calendar_sha256={}) not found for '{norm_symbol}'; run: aiges-worker derive-daily-bars --db <DB> --provider exness --instrument {norm_symbol} --day-boundary-utc 00:00 --weekend-rule merge_sunday_into_monday --calendar-config {}",
            cal_cfg.sha256,
            run_cfg.calendar_path
        )));
    }

    // Load prior EWMAC reports from `job_reports` (enforces single calendar SHA per DB, M23).
    let prior_reports = rt
        .store
        .load_ewmac_reports(EWMAC_STRATEGY_ID, &norm_symbol)?;
    if let Some(first_prior) = prior_reports.first() {
        validate_single_calendar_sha(
            EWMAC_STRATEGY_ID,
            &norm_symbol,
            &first_prior.calendar_sha256,
            &cal_cfg.sha256,
        )
        .map_err(|e| ExecError::Failed(e.to_string()))?;
        // New trial may reuse stored signals ONLY when signal-affecting configs match (Bab 4.7).
        if first_prior.trial_identity.parameters != params.trial_identity.parameters
            || first_prior.trial_identity.forecast_config_sha256
                != params.trial_identity.forecast_config_sha256
            || first_prior.trial_identity.instrument_config_sha256
                != params.trial_identity.instrument_config_sha256
        {
            return Err(ExecError::Failed(
                "signal-affecting configuration differs from stored EWMAC decisions in this DB (Bab 4.7)"
                    .to_string(),
            ));
        }
    }

    let mut prior_decisions_by_date: BTreeMap<NaiveDate, EwmacDecisionRecord> = BTreeMap::new();
    let mut prior_account_keys_for_trial: BTreeSet<(String, String)> = BTreeSet::new();
    let mut last_direction: Option<Direction> = None;
    let mut last_signal: Option<EwmacSignalCandidate> = None;
    let mut last_decision_date: Option<NaiveDate> = None;
    // Exit event numbers are per signal and only a new signal issues one, for the signal before it,
    // so no event has been applied to the last stored signal yet.
    let mut exit_seq_state = ExitEventSequenceState {
        last_applied_seq: None,
        position: PositionState::Open,
    };
    let mut prior_signal_for_sig: BTreeMap<String, Option<String>> = BTreeMap::new();

    for rep in &prior_reports {
        for dec in &rep.decisions {
            prior_decisions_by_date
                .entry(dec.decision_time.date_naive())
                .or_insert_with(|| dec.clone());
        }
        for acct in &rep.account_decisions {
            if acct.trial_hash_sha256 == params.trial_hash_sha256 {
                prior_account_keys_for_trial
                    .insert((acct.signal_id.clone(), acct.account_id.clone()));
            }
        }
    }
    // State follows decision dates; report order depends on the wall clock.
    for (date, dec) in &prior_decisions_by_date {
        if dec.decision == EwmacDecisionKind::SignalCandidate {
            let prev_id = last_signal.as_ref().map(|s| s.signal_id.clone());
            prior_signal_for_sig.insert(dec.signal_id.clone(), prev_id);
            last_signal = dec.candidate.clone();
        }
        last_direction = dec.direction_after;
        last_decision_date = Some(*date);
    }

    // Collect every H1 observation_id that will be read BEFORE the first decision (`Bab 4.8`).
    let mut precheck_h1_ids: BTreeSet<i64> = BTreeSet::new();
    for db in &all_derived_latest {
        precheck_h1_ids.extend(db.input_observation_ids.iter().copied());
    }
    let end_quote_bars =
        rt.store
            .load_intraday_bars_as_of_with_origin(&listing_id, "H1", end_ts)?;
    precheck_h1_ids.extend(end_quote_bars.iter().map(|b| b.observation_id));
    let precheck_ids_vec: Vec<i64> = precheck_h1_ids.into_iter().collect();
    let provenance = rt
        .store
        .verify_synthetic_only_db_and_h1_bars(&precheck_ids_vec)
        .map_err(|e| ExecError::Failed(format!("{REASON_NON_SYNTHETIC_INPUT}: {e}")))?;

    let mut config_versions_sha256 = BTreeMap::new();
    config_versions_sha256.insert(
        "run_config".to_string(),
        format!("{}:{}", run_cfg.version, run_cfg.sha256),
    );
    config_versions_sha256.insert(
        "calendar".to_string(),
        format!("{}:{}", cal_cfg.version, cal_cfg.sha256),
    );
    config_versions_sha256.insert(
        "forecast".to_string(),
        format!("{}:{}", fc_cfg.version, fc_cfg.sha256),
    );
    config_versions_sha256.insert(
        "cost_model".to_string(),
        format!("{}:{}", cm_cfg.version, cm_cfg.sha256),
    );
    config_versions_sha256.insert(
        "master_rules".to_string(),
        format!("{}:{}", rules_v2.version, rules_v2.sha256),
    );
    config_versions_sha256.insert(
        "gap_profile".to_string(),
        format!("{}:{}", gp_cfg.version, gp_cfg.sha256),
    );
    config_versions_sha256.insert(
        "instrument_specs".to_string(),
        format!("{}:{}", inst_cfg.version, inst_cfg.sha256),
    );

    let warm_up_active = params.warm_up.unwrap_or(false);
    let warm_up_status = if warm_up_active {
        "warm_up_active_input"
    } else {
        "not_configured"
    };
    let event_lockout = params.event_lockout.unwrap_or(false);
    let event_status = if event_lockout {
        EventDecision::Lockout
    } else {
        EventDecision::Warning
    };

    let mut new_decisions: Vec<EwmacDecisionRecord> = Vec::new();
    let mut new_account_decisions: Vec<EwmacAccountDecisionRecord> = Vec::new();
    let mut read_h1_ids_runtime: BTreeSet<i64> = precheck_ids_vec.iter().copied().collect();

    // 1. Evaluate accounts for any already-stored SIGNAL_CANDIDATEs missing in THIS trial (`Bab 4.7`).
    for (sig_date, existing_dec) in &prior_decisions_by_date {
        if let Some(start_d) = start_date_override {
            if *sig_date < start_d {
                continue;
            }
        }
        if *sig_date > end_date {
            continue;
        }
        if existing_dec.decision != EwmacDecisionKind::SignalCandidate {
            continue;
        }
        let Some(cand) = existing_dec.candidate.as_ref() else {
            continue;
        };
        let missing_any = run_cfg.accounts.iter().any(|a| {
            !prior_account_keys_for_trial.contains(&(cand.signal_id.clone(), a.account_id.clone()))
        });
        if !missing_any {
            continue;
        }
        let atr_val = existing_dec.atr20.value.ok_or_else(|| {
            ExecError::Failed(format!(
                "stored SIGNAL_CANDIDATE '{}' missing atr20 value",
                cand.signal_id
            ))
        })?;
        let req_closed = prior_signal_for_sig.get(&cand.signal_id).cloned().flatten();
        let acct_rows = evaluate_accounts_for_candidate(
            rt.store,
            &listing_id,
            cand,
            atr_val,
            req_closed,
            &run_cfg,
            spec_entry,
            &rules_v1,
            &cm_cfg,
            &gp_cfg,
            &params.trial_hash_sha256,
            event_lockout,
            provenance,
        )?;
        for row in acct_rows {
            if !prior_account_keys_for_trial
                .contains(&(row.signal_id.clone(), row.account_id.clone()))
            {
                prior_account_keys_for_trial
                    .insert((row.signal_id.clone(), row.account_id.clone()));
                new_account_decisions.push(row);
            }
        }
    }

    // 2. Process every trading day strictly after `last_decision_date` up to `end_date` (Bab 4.4).
    let first_candidate_date = if let Some(prev_d) = last_decision_date {
        prev_d + Duration::days(1)
    } else {
        // P-05: the direction starts on the 300th eligible bar, also before the calendar window.
        // The 300th bar of any quality is the earliest day that can be; days before it are T2.
        let trade_dates: BTreeSet<NaiveDate> =
            all_derived_latest.iter().map(|b| b.trade_date).collect();
        let first = trade_dates
            .iter()
            .nth(EWMAC_WARMUP_BARS - 1)
            .map_or(cal_cfg.valid_from, |d| {
                cal_cfg.valid_from.min(*d + Duration::days(1))
            });
        if start_date_override.is_some_and(|start_d| start_d > first) {
            return Err(ExecError::Failed(format!(
                "start_time_utc would skip decision days from {first}; the stored direction would be wrong (P-05)"
            )));
        }
        first
    };

    let mut cur_date = first_candidate_date;
    while cur_date <= end_date {
        rt.checkpoint()?;
        if !is_trading_day(&cal_cfg, &norm_symbol, cur_date) {
            cur_date += Duration::days(1);
            continue;
        }
        let decision_time = cur_date.and_hms_opt(0, 0, 0).unwrap().and_utc();
        if decision_time > end_ts {
            break;
        }
        let daily_as_of = rt.store.load_derived_daily_bars_as_of(
            &listing_id,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal_cfg.sha256,
            decision_time,
        )?;
        let obs_ids: Vec<i64> = daily_as_of
            .iter()
            .flat_map(|b| b.input_observation_ids.iter().copied())
            .collect();
        read_h1_ids_runtime.extend(obs_ids.iter().copied());
        let h1_map_raw = rt.store.load_intraday_bars_by_observation_ids(&obs_ids)?;
        let h1_map: BTreeMap<i64, H1BarInput> = h1_map_raw
            .iter()
            .map(|(k, v)| (*k, to_h1_input(v)))
            .collect();
        let daily_inputs: Vec<DerivedDailyBarInput> = daily_as_of
            .iter()
            .map(|b| DerivedDailyBarInput {
                trade_date: b.trade_date,
                price_basis: b.price_basis,
                data_quality: b.data_quality,
                input_observation_ids: b.input_observation_ids.clone(),
            })
            .collect();
        let eligible_all = build_eligible_mid_daily_bars(&daily_inputs, &h1_map);
        let prev_day = previous_trading_day(&cal_cfg, &norm_symbol, cur_date);
        let eligible_up_to_prev: Vec<_> = eligible_all
            .into_iter()
            .filter(|b| b.trade_date <= prev_day)
            .collect();
        let prev_day_eligible = eligible_up_to_prev.iter().any(|b| b.trade_date == prev_day);

        let quote_bars =
            rt.store
                .load_intraday_bars_as_of_with_origin(&listing_id, "H1", decision_time)?;
        read_h1_ids_runtime.extend(quote_bars.iter().map(|b| b.observation_id));
        let quote_inputs: Vec<H1BarInput> = quote_bars.iter().map(to_h1_input).collect();
        let signal_quote = select_quote_from_h1(&quote_inputs, decision_time);

        let step = evaluate_ewmac_decision(&EwmacDecisionInput {
            instrument: &norm_symbol,
            decision_time,
            calendar: &cal_cfg,
            forecast_config: &fc_cfg,
            config_versions_sha256: config_versions_sha256.clone(),
            engine_version: EWMAC_ENGINE_VERSION,
            tick_size: spec_entry.tick_size,
            warm_up_active,
            warm_up_status,
            event_status,
            eligible_bars_up_to_prev: &eligible_up_to_prev,
            previous_trading_day_eligible: prev_day_eligible,
            signal_quote,
            prior_direction: last_direction,
            prior_signal: last_signal.as_ref(),
            prior_exit_seq_state: exit_seq_state,
            data_origin: DataOriginClass::SyntheticFixture,
        })?;

        let prev_sig_id = last_signal.as_ref().map(|s| s.signal_id.clone());
        if let Some(cand) = step.record.candidate.as_ref() {
            let atr_val =
                step.record.atr20.value.ok_or_else(|| {
                    ExecError::Failed("SIGNAL_CANDIDATE missing atr20".to_string())
                })?;
            let acct_rows = evaluate_accounts_for_candidate(
                rt.store,
                &listing_id,
                cand,
                atr_val,
                prev_sig_id,
                &run_cfg,
                spec_entry,
                &rules_v1,
                &cm_cfg,
                &gp_cfg,
                &params.trial_hash_sha256,
                event_lockout,
                provenance,
            )?;
            new_account_decisions.extend(acct_rows);
        }

        last_direction = step.next_direction;
        last_signal = step.next_last_signal;
        exit_seq_state = step.next_exit_seq_state;
        new_decisions.push(step.record);
        cur_date += Duration::days(1);
    }

    // Re-verify provenance across the exact union of ALL H1 observations read during execution.
    let final_ids: Vec<i64> = read_h1_ids_runtime.into_iter().collect();
    let final_provenance = rt
        .store
        .verify_synthetic_only_db_and_h1_bars(&final_ids)
        .map_err(|e| ExecError::Failed(format!("{REASON_NON_SYNTHETIC_INPUT}: {e}")))?;

    let mut counts = EwmacReportCounts::default();
    for dec in &new_decisions {
        *counts
            .by_decision
            .entry(dec.decision.as_str().to_string())
            .or_insert(0) += 1;
        if let Some(r) = &dec.reason {
            *counts.by_abstain_reason.entry(r.clone()).or_insert(0) += 1;
        }
        match dec.prior_signal_exit_status {
            PriorExitEventStatus::Created => counts.exit_events_created += 1,
            PriorExitEventStatus::FailedTimeoutWithin24h => {
                counts.exit_events_failed_timeout_within_24h += 1
            }
            PriorExitEventStatus::FailedTimeoutPassed => {
                counts.exit_events_failed_timeout_passed += 1
            }
            PriorExitEventStatus::NotApplicable => {}
        }
    }
    for acct in &new_account_decisions {
        *counts
            .by_account_decision
            .entry(acct.decision.as_str().to_string())
            .or_insert(0) += 1;
    }

    let decisions_digest_sha256 =
        compute_ewmac_decisions_digest(&new_decisions, &new_account_decisions)?;
    let run_note = format!(
        "SYNTHETIC ONLY (NOT evidence of edge). instrument={norm_symbol} swap_mode={} new_decisions={} new_account_decisions={}",
        run_cfg.swap_mode.as_str(),
        new_decisions.len(),
        new_account_decisions.len()
    );
    let payload = EwmacJobReportPayload {
        storage_profile: EWMAC_STORAGE_PROFILE.to_string(),
        trial_mutability_disclaimer: EWMAC_TRIAL_MUTABILITY_DISCLAIMER.to_string(),
        data_origin: DataOriginClass::SyntheticFixture,
        warm_up_status: warm_up_status.to_string(),
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        engine_version: EWMAC_ENGINE_VERSION.to_string(),
        instrument: norm_symbol.clone(),
        calendar_version: cal_cfg.version.clone(),
        calendar_sha256: cal_cfg.sha256.clone(),
        config_versions_sha256,
        trial_identity: params.trial_identity.clone(),
        trial_hash_sha256: params.trial_hash_sha256.clone(),
        provenance_digest_sha256: final_provenance.digest_hex(),
        decisions: new_decisions,
        account_decisions: new_account_decisions,
        counts: counts.clone(),
        decisions_digest_sha256: decisions_digest_sha256.clone(),
        run_note: run_note.clone(),
    };
    payload.validate()?;
    let encoded_finding = payload.encode_finding()?;

    let now = rt.clock.now();
    let report_id = format!(
        "rep-ewmac-{}",
        &sha256_hex_bytes(
            format!("{}|{}", rt.job.job_id.as_str(), decisions_digest_sha256).as_bytes()
        )[..16]
    );
    let report = ReportContract {
        report_id: report_id.clone(),
        job_id: rt.job.job_id.clone(),
        producer: EWMAC_ENGINE_VERSION.to_string(),
        schema_version: REPORT_SCHEMA_VERSION.to_string(),
        scope: rt.job.scope.clone(),
        generated_at: now,
        decision_time: end_ts,
        findings: vec![encoded_finding],
        supporting_evidence: vec![format!(
            "data_origin=synthetic_fixture; provenance={}",
            final_provenance.digest_hex()
        )],
        opposing_evidence: vec![],
        limitations: vec![
            EWMAC_TRIAL_MUTABILITY_DISCLAIMER.to_string(),
            format!("storage_profile={EWMAC_STORAGE_PROFILE}"),
            format!("warm_up_status={warm_up_status}"),
        ],
        source_refs: vec![
            format!("config:{}", params.run_config_path),
            format!("calendar:{}:{}", cal_cfg.version, cal_cfg.sha256),
            format!("trial:{}", params.trial_hash_sha256),
        ],
        reason: run_note,
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()?;

    let summary_json = serde_json::to_string_pretty(&serde_json::json!({
        "notice": EWMAC_TRIAL_MUTABILITY_DISCLAIMER,
        "storage_profile": EWMAC_STORAGE_PROFILE,
        "data_origin": "synthetic_fixture",
        "strategy_id": EWMAC_STRATEGY_ID,
        "strategy_version": EWMAC_STRATEGY_VERSION,
        "instrument": norm_symbol,
        "swap_mode": run_cfg.swap_mode.as_str(),
        "trial_hash_sha256": params.trial_hash_sha256,
        "calendar_version": cal_cfg.version,
        "calendar_sha256": cal_cfg.sha256,
        "warm_up_status": warm_up_status,
        "decisions_digest_sha256": decisions_digest_sha256,
        "counts": counts,
        "report_id": report_id,
    }))?;

    // Unused variable check guard for compute_signal_id export reference
    let _ = compute_signal_id;
    let _ = dec!(0);

    Ok(JobRunOutput {
        output_json: summary_json,
        report,
        result_ref: report_id,
    })
}

/// Independently re-verifies synthetic provenance over the exact DB + read H1 set and commits
/// the Option A EWMAC report via `finish_ewmac_job_attempt` (keeps `JobRunOutput` unchanged so
/// `daemon.rs` stays untouched outside `Touches`).
pub(super) fn commit_ewmac_job_output(
    store: &mut SqliteMarketStore,
    job: &aiges_domain::JobContract,
    attempt_number: u32,
    output: &JobRunOutput,
    now: chrono::DateTime<chrono::Utc>,
) -> aiges_domain::DomainResult<aiges_storage::FinishOutcome> {
    let Some(payload) = EwmacJobReportPayload::decode_from_findings(&output.report.findings)?
    else {
        return Err(aiges_domain::DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: EWMAC job report missing structured payload"
        )));
    };
    let (_, listing_id) = exness_listing_id(&payload.instrument)?;
    let all_derived = store.load_derived_daily_bars(
        &listing_id,
        "00:00",
        "merge_sunday_into_monday",
        DERIVED_DAILY_ALGORITHM_VERSION,
        &payload.calendar_sha256,
    )?;
    let mut read_ids: BTreeSet<i64> = BTreeSet::new();
    for db in &all_derived {
        read_ids.extend(db.input_observation_ids.iter().copied());
    }
    let end_quotes = store.load_intraday_bars_as_of_with_origin(
        &listing_id,
        "H1",
        output.report.decision_time,
    )?;
    read_ids.extend(end_quotes.iter().map(|b| b.observation_id));
    for dec in &payload.decisions {
        let daily_as_of = store.load_derived_daily_bars_as_of(
            &listing_id,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &payload.calendar_sha256,
            dec.decision_time,
        )?;
        for db in &daily_as_of {
            read_ids.extend(db.input_observation_ids.iter().copied());
        }
        let q_bars =
            store.load_intraday_bars_as_of_with_origin(&listing_id, "H1", dec.decision_time)?;
        read_ids.extend(q_bars.iter().map(|b| b.observation_id));
    }
    let ids_vec: Vec<i64> = read_ids.into_iter().collect();
    let proof = store.verify_synthetic_only_db_and_h1_bars(&ids_vec)?;
    if proof.digest_hex() != payload.provenance_digest_sha256 {
        return Err(aiges_domain::DomainError::ValidationError(format!(
            "{REASON_NON_SYNTHETIC_INPUT}: provenance digest changed between evaluation ({}) and commit ({})",
            payload.provenance_digest_sha256,
            proof.digest_hex()
        )));
    }
    store.finish_ewmac_job_attempt(
        &job.job_id,
        attempt_number,
        Some(output.result_ref.clone()),
        &payload,
        &output.report,
        Some(&proof),
        now,
    )
}
