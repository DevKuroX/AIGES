//! Worker job runner for EWMAC 16/64 daily v1 (`JobType::RunEwmacStrategy`, `B-02` / `P0B-16`,
//! `K-56` Option B general append-only strategy storage, `P0B-06-A8`/`A9`/`A10`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::GapProfileAccessMode;
use aiges_domain::{
    canonical_json_string, compute_ewmac_decisions_digest, load_cost_model, load_ewmac_run_config,
    load_forecast_combination_config, load_gap_profile_config, load_gap_profile_v2,
    load_instrument_spec_config, load_venue_holidays_config, utc_from_text, utc_to_text,
    AuditedValue, DataOriginClass, Decimal, Direction, DomainError, EventAssessment, EventDecision,
    EvidenceItem, EwmacAccountDecisionRecord, EwmacDataPurpose, EwmacDecisionKind,
    EwmacDecisionRecord, EwmacReportCounts, EwmacSignalCandidate, EwmacTrialIdentity,
    ExitEventSequenceState, ExitKind, InstrumentSpecEntry, MarketClass, PositionState,
    PriorExitEventStatus, RealForwardAuditInput, ReportContract, ResearchDecision, RiskDecision,
    StrategyOriginProof, SwapCostInput, SwapMode, DECISION_ROLE_FORWARD,
    DECISION_ROLE_PRE_ACTIVATION_REPLAY, EWMAC_STRATEGY_ID, EWMAC_STRATEGY_VERSION,
    PREREGISTRATION_EWMAC_V1_PATH, REASON_HISTORICAL_EVALUATION_LOCKED,
    REASON_MIXED_OR_INVALID_REAL_ORIGIN, REASON_NON_SYNTHETIC_INPUT, REPORT_SCHEMA_VERSION,
    STRATEGY_STORAGE_PROFILE_V1, SWAP_ZERO_EXPLORATORY_LABEL,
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
    sha256_hex_bytes, validate_single_calendar_sha, IntradayH1RunCache, NewStrategyRun,
    NewStrategyTrial, RealForwardStrategyRunCommit, SqliteMarketStore, StagedStrategyCommit,
    StoredIntradayBarWithOrigin, StrategyRunCommit,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_purpose: Option<EwmacDataPurpose>,
    pub trial_identity: EwmacTrialIdentity,
    pub trial_hash_sha256: String,
}

enum PreregistrationGate<'a> {
    ProductionLocked,
    #[cfg(test)]
    TestPinned {
        toml: &'a str,
        expected_sha256: &'a str,
    },
    #[cfg(not(test))]
    #[allow(dead_code)]
    _Phantom(std::marker::PhantomData<&'a ()>),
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
    build_ewmac_job_params_with_purpose(
        run_config_path,
        instrument,
        end_time_utc,
        start_time_utc,
        warm_up,
        event_lockout,
        None,
    )
}

/// Builds validated [`RunEwmacStrategyParams`] with an explicit [`EwmacDataPurpose`] gate
/// (`P0B-05`). Always rejects `historical_evaluation` immediately before submitting any job.
pub fn build_ewmac_job_params_with_purpose(
    run_config_path: &Path,
    instrument: &str,
    end_time_utc: &str,
    start_time_utc: Option<String>,
    warm_up: Option<bool>,
    event_lockout: Option<bool>,
    requested_purpose: Option<EwmacDataPurpose>,
) -> Result<RunEwmacStrategyParams, String> {
    if requested_purpose == Some(EwmacDataPurpose::HistoricalEvaluation) {
        return Err(format!(
            "{REASON_HISTORICAL_EVALUATION_LOCKED}: historical backtesting is closed until OD-08 thresholds and SAKSI forex simulator exist (P0B-05)"
        ));
    }
    let run_cfg = load_ewmac_run_config(run_config_path).map_err(|e| e.to_string())?;
    let effective_purpose = requested_purpose.unwrap_or(run_cfg.data_purpose);
    if effective_purpose != run_cfg.data_purpose {
        return Err(format!(
            "requested data_purpose '{}' does not match run config data_purpose '{}'",
            effective_purpose.as_str(),
            run_cfg.data_purpose.as_str()
        ));
    }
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
        data_purpose: if effective_purpose == EwmacDataPurpose::Synthetic {
            None
        } else {
            Some(effective_purpose)
        },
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
    h1_cache: &IntradayH1RunCache,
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
    origin_proof: &StrategyOriginProof,
    data_origin: DataOriginClass,
    exploratory_label: Option<&str>,
    supporting_evidence: &[EvidenceItem],
    opposing_evidence: &[EvidenceItem],
) -> Result<Vec<EwmacAccountDecisionRecord>, ExecError> {
    let risk_spec = build_instrument_risk_spec(spec_entry);
    let swap_input = swap_cost_input_for_mode(run_cfg.swap_mode);
    let access_mode = match origin_proof {
        StrategyOriginProof::Synthetic(p) => GapProfileAccessMode::SyntheticFixtureVerified(*p),
        StrategyOriginProof::RealForward(p) => GapProfileAccessMode::PreregisteredRealForward(*p),
    };
    let market_condition = match exploratory_label {
        Some(lbl) => format!("data_origin={}; {lbl}", data_origin.as_str()),
        None => format!("data_origin={}", data_origin.as_str()),
    };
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
    // P0B-06-A9: K-27 as_of filter runs in memory over the single H1 load for this run.
    let eval_time = candidate.decision_time;
    let quote_inputs: Vec<H1BarInput> = h1_cache
        .bars_as_of(eval_time)
        .into_iter()
        .map(to_h1_input)
        .collect();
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
        supporting_evidence: supporting_evidence.to_vec(),
        opposing_evidence: opposing_evidence.to_vec(),
        market_condition: Some(market_condition.clone()),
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
            access_mode,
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
            data_origin,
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
            exploratory_label: exploratory_label.map(str::to_string),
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
    run_ewmac_strategy_inner(rt, params, PreregistrationGate::ProductionLocked)
}

/// Test-only forward entrypoint using the EXACT same job runner logic with a caller-pinned test
/// preregistration TOML/SHA-256 (while `P0A-25` `exness_calendar_v0.4` hash is pending merge).
/// Strictly `#[cfg(test)]`: absent from production lib/bin artifacts.
#[cfg(test)]
fn run_ewmac_forward_with_test_preregistration_for_test(
    store: &mut SqliteMarketStore,
    job: &aiges_domain::JobContract,
    clock: &dyn aiges_domain::Clock,
    params: RunEwmacStrategyParams,
    preregistration_toml: &str,
    expected_sha256: &str,
) -> Result<aiges_storage::FinishOutcome, String> {
    let mut rt = JobRuntime {
        store,
        job,
        clock,
        last_heartbeat_written: job.last_heartbeat_at.unwrap_or_else(|| clock.now()),
        stop: None,
    };
    let out = match run_ewmac_strategy_inner(
        &mut rt,
        params,
        PreregistrationGate::TestPinned {
            toml: preregistration_toml,
            expected_sha256,
        },
    ) {
        Ok(o) => o,
        Err(e) => {
            store.clear_staged_strategy_commit(&job.job_id, job.attempt_count);
            return Err(match e {
                ExecError::Failed(msg) => msg,
                ExecError::Interrupted(intr) => format!("interrupted: {intr:?}"),
            });
        }
    };
    commit_ewmac_job_output(store, job, job.attempt_count, &out, clock.now())
        .map_err(|e| e.to_string())
}

fn run_ewmac_strategy_inner(
    rt: &mut JobRuntime<'_>,
    params: RunEwmacStrategyParams,
    prereg_gate: PreregistrationGate<'_>,
) -> Result<JobRunOutput, ExecError> {
    if params.data_purpose == Some(EwmacDataPurpose::HistoricalEvaluation) {
        return Err(ExecError::Failed(format!(
            "{REASON_HISTORICAL_EVALUATION_LOCKED}: historical backtesting is closed until OD-08 thresholds and SAKSI forex simulator exist (P0B-05)"
        )));
    }
    let run_cfg_path = resolve_config_path(&params.run_config_path).map_err(ExecError::Failed)?;
    let run_cfg = load_ewmac_run_config(&run_cfg_path)?;
    let purpose = params.data_purpose.unwrap_or(run_cfg.data_purpose);
    if purpose == EwmacDataPurpose::HistoricalEvaluation {
        return Err(ExecError::Failed(format!(
            "{REASON_HISTORICAL_EVALUATION_LOCKED}: historical backtesting is closed until OD-08 thresholds and SAKSI forex simulator exist (P0B-05)"
        )));
    }
    if purpose != run_cfg.data_purpose {
        return Err(ExecError::Failed(format!(
            "job data_purpose '{}' does not match run config data_purpose '{}'",
            purpose.as_str(),
            run_cfg.data_purpose.as_str()
        )));
    }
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
    let (gp_cfg, gp_v2_status, gp_v2_data_cutoff) = match purpose {
        EwmacDataPurpose::Synthetic => {
            let gp = load_gap_profile_config(&gp_path)?;
            let status = gp.status.clone();
            (gp, status, None)
        }
        EwmacDataPurpose::Forward => {
            let gp_v2 = load_gap_profile_v2(&gp_path)?;
            let status = gp_v2.status.clone();
            let cutoff = gp_v2.data_cutoff;
            let flat = gp_v2.to_conservative_tier1_gap_profile()?;
            (flat, status, Some(cutoff))
        }
        EwmacDataPurpose::HistoricalEvaluation => unreachable!("rejected above"),
    };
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
    let start_ts_override = params
        .start_time_utc
        .as_deref()
        .map(utc_from_text)
        .transpose()?;
    let start_date_override = start_ts_override.map(|t| t.date_naive());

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

    // P0B-06-A9: load ALL H1 bar versions for this listing ONCE per run and verify provenance
    // in memory before committing trial/run or computing any decision.
    let h1_cache = rt.store.load_intraday_h1_run_cache(&listing_id)?;
    let mut precheck_h1_ids: BTreeSet<i64> = h1_cache.all_observation_ids().into_iter().collect();
    for db in &all_derived_latest {
        for &obs_id in &db.input_observation_ids {
            if h1_cache.get_by_observation_id(obs_id).is_none() {
                let prefix = if purpose == EwmacDataPurpose::Forward {
                    REASON_MIXED_OR_INVALID_REAL_ORIGIN
                } else {
                    REASON_NON_SYNTHETIC_INPUT
                };
                return Err(ExecError::Failed(format!(
                    "{prefix}: derived daily bar references H1 observation_id={obs_id} missing from listing H1 cache"
                )));
            }
            precheck_h1_ids.insert(obs_id);
        }
    }
    let precheck_ids_vec: Vec<i64> = precheck_h1_ids.into_iter().collect();
    let (origin_proof, effective_data_origin, provenance_digest_hex) = match purpose {
        EwmacDataPurpose::Synthetic => {
            let p = rt
                .store
                .verify_synthetic_only_db_with_h1_cache(&h1_cache, &precheck_ids_vec)
                .map_err(|e| ExecError::Failed(format!("{REASON_NON_SYNTHETIC_INPUT}: {e}")))?;
            let hex = p.digest_hex();
            (
                StrategyOriginProof::Synthetic(p),
                DataOriginClass::SyntheticFixture,
                hex,
            )
        }
        EwmacDataPurpose::Forward => {
            let cutoff = gp_v2_data_cutoff.ok_or_else(|| {
                ExecError::Failed("forward run missing gap_profile_v2 data_cutoff".to_string())
            })?;
            let build_input = |provenance| RealForwardAuditInput {
                purpose: EwmacDataPurpose::Forward,
                strategy_id: EWMAC_STRATEGY_ID.to_string(),
                strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
                parameters: ewmac_parameters_map(),
                instrument: norm_symbol.clone(),
                swap_mode: run_cfg.swap_mode,
                day_boundary_utc: "00:00".to_string(),
                weekend_rule: "merge_sunday_into_monday".to_string(),
                derived_daily_algorithm: DERIVED_DAILY_ALGORITHM_VERSION.to_string(),
                calendar_version: cal_cfg.version.clone(),
                calendar_sha256: cal_cfg.sha256.clone(),
                calendar_valid_from: cal_cfg.valid_from,
                calendar_valid_to: cal_cfg.valid_to,
                run_end_utc: end_ts,
                forecast_version: fc_cfg.version.clone(),
                forecast_sha256: fc_cfg.sha256.clone(),
                cost_model_version: cm_cfg.version.clone(),
                cost_model_sha256: cm_cfg.sha256.clone(),
                master_rules_version: rules_v2.version.clone(),
                master_rules_sha256: rules_v2.sha256.clone(),
                gap_profile_version: gp_cfg.version.clone(),
                gap_profile_status: gp_v2_status.clone(),
                gap_profile_sha256: gp_cfg.sha256.clone(),
                gap_profile_data_cutoff: cutoff,
                instrument_spec: spec_entry.clone(),
                provenance,
            };
            let p = match prereg_gate {
                PreregistrationGate::ProductionLocked => {
                    let prereg_path = resolve_config_path(PREREGISTRATION_EWMAC_V1_PATH)
                        .map_err(ExecError::Failed)?;
                    let prereg_toml = std::fs::read_to_string(&prereg_path).map_err(|e| {
                        ExecError::Failed(format!(
                            "failed to read locked preregistration '{}': {e}",
                            prereg_path.display()
                        ))
                    })?;
                    rt.store
                        .verify_preregistered_real_forward_with_h1_cache(
                            &prereg_toml,
                            &h1_cache,
                            &precheck_ids_vec,
                            build_input,
                        )
                        .map_err(|e| ExecError::Failed(e.to_string()))?
                }
                #[cfg(test)]
                PreregistrationGate::TestPinned {
                    toml,
                    expected_sha256,
                } => rt
                    .store
                    .verify_preregistered_real_forward_with_h1_cache_for_test(
                        toml,
                        expected_sha256,
                        &h1_cache,
                        &precheck_ids_vec,
                        build_input,
                    )
                    .map_err(|e| ExecError::Failed(e.to_string()))?,
                #[cfg(not(test))]
                PreregistrationGate::_Phantom(_) => unreachable!(),
            };
            let orig = p.effective_data_origin();
            let hex = p.provenance_digest_hex();
            (StrategyOriginProof::RealForward(p), orig, hex)
        }
        EwmacDataPurpose::HistoricalEvaluation => unreachable!("rejected above"),
    };

    // Load prior state strictly from Option B strategy tables (NEVER from job_reports, K-56).
    let prior_runs = rt
        .store
        .load_strategy_runs(EWMAC_STRATEGY_ID, &norm_symbol)?;
    let prior_trials = rt.store.load_strategy_trials(Some(EWMAC_STRATEGY_ID))?;
    let prior_decisions = rt
        .store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, &norm_symbol)?;
    let prior_activation_roles = rt
        .store
        .load_strategy_decision_activation_roles(EWMAC_STRATEGY_ID, &norm_symbol)?;
    let prior_accounts_for_trial = rt.store.load_strategy_account_decisions(
        EWMAC_STRATEGY_ID,
        &norm_symbol,
        Some(&params.trial_hash_sha256),
    )?;

    if let Some(first_run) = prior_runs.first() {
        validate_single_calendar_sha(
            EWMAC_STRATEGY_ID,
            &norm_symbol,
            &first_run.calendar_sha256,
            &cal_cfg.sha256,
        )
        .map_err(|e| ExecError::Failed(e.to_string()))?;
        if let Some(first_trial) = prior_trials
            .iter()
            .find(|t| t.trial_hash_sha256 == first_run.trial_hash_sha256)
        {
            let stored_id: EwmacTrialIdentity = serde_json::from_str(&first_trial.identity_json)
                .map_err(|e| {
                    ExecError::Failed(format!("invalid stored trial identity JSON: {e}"))
                })?;
            if stored_id.parameters != params.trial_identity.parameters
                || stored_id.forecast_config_sha256 != params.trial_identity.forecast_config_sha256
                || stored_id.instrument_config_sha256
                    != params.trial_identity.instrument_config_sha256
            {
                return Err(ExecError::Failed(
                    "signal-affecting configuration differs from stored strategy decisions in this DB (Bab 4.7)"
                        .to_string(),
                ));
            }
        }
    }
    if let Some(first_dec) = prior_decisions.first() {
        validate_single_calendar_sha(
            EWMAC_STRATEGY_ID,
            &norm_symbol,
            &first_dec.calendar_sha256,
            &cal_cfg.sha256,
        )
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    }

    let mut prior_decisions_by_date: BTreeMap<NaiveDate, EwmacDecisionRecord> = BTreeMap::new();
    let mut prior_account_keys_for_trial: BTreeSet<(String, String)> = BTreeSet::new();
    let mut last_direction: Option<Direction> = None;
    let mut last_signal: Option<EwmacSignalCandidate> = None;
    let mut last_decision_date: Option<NaiveDate> = None;
    let mut prior_signal_for_sig: BTreeMap<String, Option<String>> = BTreeMap::new();

    for dec in &prior_decisions {
        prior_decisions_by_date
            .entry(dec.decision_time.date_naive())
            .or_insert_with(|| dec.clone());
    }
    for acct in &prior_accounts_for_trial {
        prior_account_keys_for_trial.insert((acct.signal_id.clone(), acct.account_id.clone()));
    }
    for (date, dec) in &prior_decisions_by_date {
        if dec.decision == EwmacDecisionKind::SignalCandidate {
            let prev_id = last_signal.as_ref().map(|s| s.signal_id.clone());
            prior_signal_for_sig.insert(dec.signal_id.clone(), prev_id);
            last_signal = dec.candidate.clone();
        }
        last_direction = dec.direction_after;
        last_decision_date = Some(*date);
    }

    let mut exit_seq_state = if let Some(ref sig) = last_signal {
        rt.store
            .strategy_exit_event_sequence_state(&sig.signal_id)?
            .unwrap_or(ExitEventSequenceState {
                last_applied_seq: None,
                position: PositionState::Open,
            })
    } else {
        ExitEventSequenceState {
            last_applied_seq: None,
            position: PositionState::Open,
        }
    };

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
    if let StrategyOriginProof::RealForward(ref p) = origin_proof {
        config_versions_sha256.insert("data_purpose".to_string(), "forward".to_string());
        config_versions_sha256.insert(
            "preregistration".to_string(),
            format!(
                "{}:{}",
                p.preregistration_id(),
                p.preregistration_sha256_hex()
            ),
        );
    }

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

    // Validate start_time_utc skip guard BEFORE committing run / computing decisions (P-05).
    let first_candidate_date = if let Some(prev_d) = last_decision_date {
        prev_d + Duration::days(1)
    } else {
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

    // Commit trial + run to SQLite BEFORE computing the very first decision (FR-RESEARCH-23, P0B-16).
    let run_id = format!("srun-{}-a{}", rt.job.job_id.as_str(), rt.job.attempt_count);
    let identity_val = serde_json::to_value(&params.trial_identity)?;
    let identity_json = canonical_json_string(&identity_val)?;
    let config_versions_json = serde_json::to_string(&config_versions_sha256)?;
    let new_trial = NewStrategyTrial {
        trial_hash_sha256: params.trial_hash_sha256.clone(),
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        identity_json,
    };
    let new_run = NewStrategyRun {
        run_id: run_id.clone(),
        trial_hash_sha256: params.trial_hash_sha256.clone(),
        job_id: rt.job.job_id.clone(),
        attempt_number: rt.job.attempt_count,
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        engine_version: EWMAC_ENGINE_VERSION.to_string(),
        instrument: norm_symbol.clone(),
        data_origin: effective_data_origin,
        calendar_version: cal_cfg.version.clone(),
        calendar_sha256: cal_cfg.sha256.clone(),
        config_versions_json,
        range_start_utc: start_ts_override,
        range_end_utc: end_ts,
        warm_up_status: warm_up_status.to_string(),
        provenance_digest_sha256: provenance_digest_hex.clone(),
    };
    rt.store.begin_strategy_run_with_proof(
        &new_trial,
        &new_run,
        Some(&origin_proof),
        rt.clock.now(),
    )?;

    let forward_start_opt = match &origin_proof {
        StrategyOriginProof::Synthetic(_) => None,
        StrategyOriginProof::RealForward(p) => Some(p.forward_start()),
    };
    let exploratory_label = match (&origin_proof, run_cfg.swap_mode) {
        (StrategyOriginProof::RealForward(_), SwapMode::Zero) => Some(SWAP_ZERO_EXPLORATORY_LABEL),
        _ => None,
    };

    let mut new_decisions: Vec<EwmacDecisionRecord> = Vec::new();
    let mut new_activation_roles: BTreeMap<String, String> = BTreeMap::new();
    let mut new_account_decisions: Vec<EwmacAccountDecisionRecord> = Vec::new();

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
        if let Some(fs) = forward_start_opt {
            if existing_dec.decision_time < fs
                || prior_activation_roles
                    .get(&existing_dec.signal_id)
                    .map(String::as_str)
                    == Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY)
            {
                continue;
            }
        }
        let acct_rows = evaluate_accounts_for_candidate(
            &h1_cache,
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
            &origin_proof,
            effective_data_origin,
            exploratory_label,
            &existing_dec.supporting_evidence,
            &existing_dec.opposing_evidence,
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
        let mut h1_map: BTreeMap<i64, H1BarInput> = BTreeMap::new();
        for db in &daily_as_of {
            for &obs_id in &db.input_observation_ids {
                if let std::collections::btree_map::Entry::Vacant(e) = h1_map.entry(obs_id) {
                    let bar = h1_cache.get_by_observation_id(obs_id).ok_or_else(|| {
                        ExecError::Failed(format!(
                            "{REASON_NON_SYNTHETIC_INPUT}: derived daily bar references uncached H1 observation_id={obs_id}"
                        ))
                    })?;
                    e.insert(to_h1_input(bar));
                }
            }
        }
        let daily_inputs: Vec<DerivedDailyBarInput> = daily_as_of
            .iter()
            // P0A-25-A2 (L-09, P-07): full-day holiday bars formed from late reopen H1 (22:00/23:00 UTC)
            // are not trading days and must never enter EWMAC eligible bars, indicators, or 300-bar count.
            .filter(|b| is_trading_day(&cal_cfg, &norm_symbol, b.trade_date))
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

        let quote_inputs: Vec<H1BarInput> = h1_cache
            .bars_as_of(decision_time)
            .into_iter()
            .map(to_h1_input)
            .collect();
        let signal_quote = select_quote_from_h1(&quote_inputs, decision_time);

        let dec_input = EwmacDecisionInput {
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
            data_origin: effective_data_origin,
        };
        let mut step = match &origin_proof {
            StrategyOriginProof::Synthetic(_) => evaluate_ewmac_decision(&dec_input)?,
            StrategyOriginProof::RealForward(proof) => {
                aiges_research::ewmac::evaluate_ewmac_decision_with_proof(&dec_input, proof)?
            }
        };
        if matches!(origin_proof, StrategyOriginProof::RealForward(_)) {
            if let Some(cand) = step.record.candidate.as_ref() {
                let unverified = aiges_domain::calendar::unverified_dates_between(
                    &cal_cfg,
                    &norm_symbol,
                    decision_time.date_naive(),
                    cand.timeout_utc.date_naive(),
                );
                if !unverified.is_empty() {
                    let joined = unverified
                        .iter()
                        .map(|d| d.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    step.record
                        .opposing_evidence
                        .push(aiges_domain::EvidenceItem {
                            layer: "venue_calendar_unverified".to_string(),
                            summary: format!(
                                "timeout window includes {} unverified calendar date(s) in {}",
                                unverified.len(),
                                cal_cfg.version
                            ),
                            observed_value: joined,
                        });
                }
            }
        }

        let is_pre_activation_replay = match forward_start_opt {
            Some(fs) if decision_time < fs => {
                new_activation_roles.insert(
                    step.record.signal_id.clone(),
                    DECISION_ROLE_PRE_ACTIVATION_REPLAY.to_string(),
                );
                true
            }
            Some(_) => {
                new_activation_roles.insert(
                    step.record.signal_id.clone(),
                    DECISION_ROLE_FORWARD.to_string(),
                );
                false
            }
            None => false,
        };

        let prev_sig_id = last_signal.as_ref().map(|s| s.signal_id.clone());
        if !is_pre_activation_replay {
            if let Some(cand) = step.record.candidate.as_ref() {
                let atr_val = step.record.atr20.value.ok_or_else(|| {
                    ExecError::Failed("SIGNAL_CANDIDATE missing atr20".to_string())
                })?;
                let acct_rows = evaluate_accounts_for_candidate(
                    &h1_cache,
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
                    &origin_proof,
                    effective_data_origin,
                    exploratory_label,
                    &step.record.supporting_evidence,
                    &step.record.opposing_evidence,
                )?;
                new_account_decisions.extend(acct_rows);
            }
        }

        last_direction = step.next_direction;
        last_signal = step.next_last_signal;
        exit_seq_state = step.next_exit_seq_state;
        new_decisions.push(step.record);
        cur_date += Duration::days(1);
    }

    let mut counts = EwmacReportCounts::default();
    for dec in &new_decisions {
        if new_activation_roles.get(&dec.signal_id).map(String::as_str)
            == Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY)
        {
            counts.pre_activation_replay_decisions += 1;
            continue;
        }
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
    let run_note = match &origin_proof {
        StrategyOriginProof::Synthetic(_) => format!(
            "SYNTHETIC ONLY (NOT evidence of edge). instrument={norm_symbol} swap_mode={} new_decisions={} new_account_decisions={}",
            run_cfg.swap_mode.as_str(),
            new_decisions.len(),
            new_account_decisions.len()
        ),
        StrategyOriginProof::RealForward(p) => {
            let exp_note = exploratory_label.unwrap_or("primary_unknown_swap_reject");
            format!(
                "PREREGISTERED FORWARD ({}; {}). instrument={norm_symbol} swap_mode={} ({exp_note}) new_decisions={} pre_activation_replay={} new_account_decisions={}",
                p.preregistration_id(),
                p.effective_data_origin().as_str(),
                run_cfg.swap_mode.as_str(),
                new_decisions.len(),
                counts.pre_activation_replay_decisions,
                new_account_decisions.len()
            )
        }
    };

    let mut report_limitations = vec![
        format!("storage_profile={STRATEGY_STORAGE_PROFILE_V1}"),
        format!("warm_up_status={warm_up_status}"),
    ];
    match &origin_proof {
        StrategyOriginProof::Synthetic(_) => {
            report_limitations.insert(
                0,
                "Synthetic data only (K-56); NOT statistical evidence and NOT evidence of edge."
                    .to_string(),
            );
        }
        StrategyOriginProof::RealForward(_) => {
            report_limitations.push("historical_evaluation_locked (P0B-05)".to_string());
            if let Some(lbl) = exploratory_label {
                report_limitations.push(lbl.to_string());
            }
        }
    }

    match origin_proof {
        StrategyOriginProof::Synthetic(proof) => {
            rt.store.stage_strategy_commit(
                rt.job.job_id.clone(),
                rt.job.attempt_count,
                StrategyRunCommit {
                    run_id: run_id.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.to_string(),
                    instrument: norm_symbol.clone(),
                    calendar_sha256: cal_cfg.sha256.clone(),
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    data_origin: effective_data_origin,
                    provenance_digest_sha256: provenance_digest_hex.clone(),
                    decisions: new_decisions,
                    account_decisions: new_account_decisions,
                    counts: counts.clone(),
                    decisions_digest_sha256: decisions_digest_sha256.clone(),
                    summary_reason: run_note.clone(),
                    proof,
                },
            );
        }
        StrategyOriginProof::RealForward(proof) => {
            rt.store.stage_real_forward_strategy_commit(
                rt.job.job_id.clone(),
                rt.job.attempt_count,
                RealForwardStrategyRunCommit {
                    run_id: run_id.clone(),
                    strategy_id: EWMAC_STRATEGY_ID.to_string(),
                    instrument: norm_symbol.clone(),
                    calendar_sha256: cal_cfg.sha256.clone(),
                    trial_hash_sha256: params.trial_hash_sha256.clone(),
                    data_origin: effective_data_origin,
                    provenance_digest_sha256: provenance_digest_hex.clone(),
                    decisions: new_decisions,
                    account_decisions: new_account_decisions,
                    counts: counts.clone(),
                    decisions_digest_sha256: decisions_digest_sha256.clone(),
                    summary_reason: run_note.clone(),
                    proof,
                    activation_roles: new_activation_roles,
                },
            );
        }
    }

    let now = rt.clock.now();
    let report_id = format!(
        "rep-ewmac-{}",
        &sha256_hex_bytes(
            format!("{}|{}", rt.job.job_id.as_str(), decisions_digest_sha256).as_bytes()
        )[..16]
    );
    let notice = if effective_data_origin == DataOriginClass::SyntheticFixture {
        "SYNTHETIC DATA ONLY — NOT evidence of edge (K-56)."
    } else {
        "PREREGISTERED FORWARD ONLY — historical_evaluation_locked (P0B-05)."
    };
    // Summary-only ReportContract: state and decisions live exclusively in Option B tables (K-56).
    let report = ReportContract {
        report_id: report_id.clone(),
        job_id: rt.job.job_id.clone(),
        producer: EWMAC_ENGINE_VERSION.to_string(),
        schema_version: REPORT_SCHEMA_VERSION.to_string(),
        scope: rt.job.scope.clone(),
        generated_at: now,
        decision_time: end_ts,
        findings: vec![
            format!("storage_profile={STRATEGY_STORAGE_PROFILE_V1}"),
            format!("run_id={run_id}"),
            format!("trial_hash_sha256={}", params.trial_hash_sha256),
            format!("decisions_digest_sha256={decisions_digest_sha256}"),
        ],
        supporting_evidence: vec![format!(
            "data_origin={}; provenance={provenance_digest_hex}",
            effective_data_origin.as_str()
        )],
        opposing_evidence: vec![],
        limitations: report_limitations,
        source_refs: vec![
            format!("config:{}", params.run_config_path),
            format!("calendar:{}:{}", cal_cfg.version, cal_cfg.sha256),
            format!("trial:{}", params.trial_hash_sha256),
            format!("strategy_run:{run_id}"),
        ],
        reason: run_note,
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()?;

    let summary_json = serde_json::to_string_pretty(&serde_json::json!({
        "notice": notice,
        "storage_profile": STRATEGY_STORAGE_PROFILE_V1,
        "data_origin": effective_data_origin.as_str(),
        "data_purpose": purpose.as_str(),
        "run_id": run_id,
        "strategy_id": EWMAC_STRATEGY_ID,
        "strategy_version": EWMAC_STRATEGY_VERSION,
        "instrument": norm_symbol,
        "swap_mode": run_cfg.swap_mode.as_str(),
        "exploratory_label": exploratory_label,
        "trial_hash_sha256": params.trial_hash_sha256,
        "calendar_version": cal_cfg.version,
        "calendar_sha256": cal_cfg.sha256,
        "warm_up_status": warm_up_status,
        "decisions_digest_sha256": decisions_digest_sha256,
        "counts": counts,
        "report_id": report_id,
    }))?;

    let _ = compute_signal_id;
    let _ = dec!(0);

    Ok(JobRunOutput {
        output_json: summary_json,
        report,
        result_ref: report_id,
    })
}

/// Atomically commits staged Option B strategy outputs with `jobs.status = 'SUCCEEDED'`.
///
/// Any validation/conflict failure (conflicting content for same key, provenance drift,
/// calendar conflict, or missing staged commit) rolls back with 0 partial rows and records
/// `FAILED_PERMANENT` + failed `strategy_run_outcomes` so the job is NEVER left `RUNNING`
/// (`P0B-06-A8`).
pub(super) fn commit_ewmac_job_output(
    store: &mut SqliteMarketStore,
    job: &aiges_domain::JobContract,
    attempt_number: u32,
    output: &JobRunOutput,
    now: chrono::DateTime<chrono::Utc>,
) -> aiges_domain::DomainResult<aiges_storage::FinishOutcome> {
    let Some(staged) = store.take_staged_strategy_commit_any(&job.job_id, attempt_number) else {
        let msg = format!(
            "{REASON_NON_SYNTHETIC_INPUT}: missing staged Option B strategy commit with origin proof for job '{}' attempt {} (P0B-06-A10, P0B-05)",
            job.job_id, attempt_number
        );
        return store.fail_strategy_run_permanently(&job.job_id, attempt_number, msg, now);
    };
    let result = match staged {
        StagedStrategyCommit::Synthetic(commit) => store.commit_strategy_run_and_succeed_job(
            &job.job_id,
            attempt_number,
            &commit,
            Some(&commit.proof),
            Some(output.result_ref.clone()),
            &output.report,
            now,
        ),
        StagedStrategyCommit::RealForward(commit) => store
            .commit_real_forward_strategy_run_and_succeed_job(
                &job.job_id,
                attempt_number,
                &commit,
                Some(&commit.proof),
                Some(output.result_ref.clone()),
                &output.report,
                now,
            ),
    };
    match result {
        Ok(outcome) => Ok(outcome),
        Err(DomainError::ValidationError(msg)) => {
            store.fail_strategy_run_permanently(&job.job_id, attempt_number, msg, now)
        }
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod p0b05_forward_e2e_tests {
    use super::*;
    use aiges_domain::config::load_tier1_master_rules_v2;
    use aiges_domain::{
        preregistration_sha256_lf, BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis,
        CanonicalInstrument, CanonicalInstrumentId, Clock, ContractType, CurrencyCode, DataQuality,
        InstrumentRegistration, InvocationMode, JobScope, JobType, Listing, NewJob, Observation,
        ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol,
        TeamLifecycle, TeamPermission, TeamRecord, TeamRole, TimestampSet, VenueHolidayConfig,
        VenueId, VolumeKind, REASON_MIXED_OR_INVALID_REAL_ORIGIN, REASON_NON_SYNTHETIC_INPUT,
        REASON_PREREGISTRATION_HASH_MISMATCH,
    };
    use aiges_storage::ResearchJobSubmitOutcome;
    use chrono::{DateTime, Datelike, Utc, Weekday};

    fn ws_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn bin_path() -> PathBuf {
        let exe_name = if cfg!(windows) {
            "aiges-worker.exe"
        } else {
            "aiges-worker"
        };
        if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
            let p = PathBuf::from(target_dir).join("debug").join(exe_name);
            if p.is_file() {
                return p;
            }
        }
        let current = std::env::current_exe().unwrap();
        for anc in current.ancestors() {
            let candidate = anc.join(exe_name);
            if candidate.is_file() && candidate != current {
                return candidate;
            }
        }
        ws_root().join("target").join("debug").join(exe_name)
    }

    fn ts(s: &str) -> DateTime<Utc> {
        utc_from_text(s).unwrap()
    }

    struct TestClock(DateTime<Utc>);
    impl Clock for TestClock {
        fn now(&self) -> DateTime<Utc> {
            self.0
        }
    }

    fn toml_path(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    fn write_test_calendar(dir: &Path) -> (PathBuf, VenueHolidayConfig) {
        let cal_path = dir.join("test_cal_v0_3_2027.toml");
        let content = r#"version = "exness_calendar_v0.3"
venue_id = "EXNESS_FX"
source = "synthetic_test_calendar_p0b05"
source_url = "https://example.invalid/synthetic-test-calendar-p0b05"
accessed_utc = "2026-12-29"
valid_from = "2026-12-28"
valid_to = "2027-12-28"

[[regular_week]]
instruments = ["EURUSD"]
valid_from = "2025-01-01"
evidence_from = "2026-12-28"
source = "synthetic_test_schedule_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
sessions = [
  { weekday = "Sun", open_utc = "22:00:00", close_utc = "23:59:59" },
  { weekday = "Mon", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Tue", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Wed", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Thu", open_utc = "00:00:00", close_utc = "23:59:59" },
  { weekday = "Fri", open_utc = "00:00:00", close_utc = "21:59:59" },
]

[[closure]]
instruments = ["EURUSD"]
date = "2027-01-01"
kind = "full_day"
name = "Synthetic New Year 2027"
source = "synthetic_test_calendar_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
status = "synthetic_test_only"
reason = "synthetic_test_holiday"

[[closure]]
instruments = ["EURUSD"]
date = "2027-12-25"
kind = "full_day"
name = "Synthetic Christmas 2027"
source = "synthetic_test_calendar_p0b05"
observed_utc = "2026-12-28T00:00:00Z"
status = "synthetic_test_only"
reason = "synthetic_test_holiday"
"#;
        std::fs::write(&cal_path, content).unwrap();
        let cfg = load_venue_holidays_config(&cal_path).unwrap();
        (cal_path, cfg)
    }

    fn write_test_instrument_specs(dir: &Path) -> PathBuf {
        let p = dir.join("instrument_specs_exness_major_test.toml");
        let content = r#"version = "instrument-specs-exness-fx-major-v0.1"
status = "preregistered_forward_v1"

[[instruments]]
canonical_instrument = "EURUSD"
base_currency = "EUR"
quote_currency = "USD"
contract_size = "100000"
tick_size = "0.00001"
lot_min = "0.01"
lot_step = "0.01"
margin_requirement_rate = "0.01"
"#;
        std::fs::write(&p, content).unwrap();
        p
    }

    fn write_forward_run_config(
        dir: &Path,
        name: &str,
        swap_mode: &str,
        cal_path: &Path,
        inst_path: &Path,
        gap_profile_path: &Path,
    ) -> PathBuf {
        let p = dir.join(name);
        let content = format!(
            r#"version = "ewmac-run-config-v1"
status = "preregistered_forward_v1"
data_purpose = "forward"
swap_mode = "{swap_mode}"
calendar_path = "{}"
forecast_config_path = "{}"
cost_model_path = "{}"
master_rules_path = "{}"
gap_profile_path = "{}"
instrument_config_path = "{}"

[[accounts]]
account_id = "fwd-usd-01"
account_currency = "USD"
equity = "100000"
margin_used = "0"
"#,
            toml_path(cal_path),
            toml_path(&ws_root().join("config/forecast_combination.ewmac_v1.toml")),
            toml_path(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")),
            toml_path(&ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml")),
            toml_path(gap_profile_path),
            toml_path(inst_path),
        );
        std::fs::write(&p, content).unwrap();
        p
    }

    fn build_test_preregistration_toml(cal_cfg: &VenueHolidayConfig) -> (String, String) {
        let locked_path = ws_root().join(PREREGISTRATION_EWMAC_V1_PATH);
        let raw = std::fs::read_to_string(&locked_path).unwrap();
        let locked_v04_sha = "f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf";
        let patched = raw
            .replace(
                r#"version = "exness_calendar_v0.4""#,
                &format!(r#"version = "{}""#, cal_cfg.version),
            )
            .replace(locked_v04_sha, &cal_cfg.sha256);
        let sha = preregistration_sha256_lf(&patched);
        (patched, sha)
    }

    fn is_trading_day_local(cal: &VenueHolidayConfig, symbol: &str, d: NaiveDate) -> bool {
        if cal
            .holiday_on(symbol, d)
            .is_some_and(|h| matches!(h.kind, aiges_domain::calendar::VenueClosureKind::FullDay))
        {
            return false;
        }
        matches!(
            d.weekday(),
            Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
        )
    }

    fn h1_slots_for_trading_day(day: NaiveDate) -> Vec<DateTime<Utc>> {
        let mut out = Vec::new();
        match day.weekday() {
            Weekday::Mon => {
                let sun = day - Duration::days(1);
                out.push(sun.and_hms_opt(22, 0, 0).unwrap().and_utc());
                out.push(sun.and_hms_opt(23, 0, 0).unwrap().and_utc());
                for h in 0..24 {
                    out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
                }
            }
            Weekday::Tue | Weekday::Wed | Weekday::Thu => {
                for h in 0..24 {
                    out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
                }
            }
            Weekday::Fri => {
                for h in 0..22 {
                    out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
                }
            }
            _ => {}
        }
        out
    }

    fn synth_close_2027(idx: usize, day: NaiveDate) -> Decimal {
        let d_warmup = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let d_dec29 = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let d_dec31 = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let d_jan5 = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
        let d_jan8 = NaiveDate::from_ymd_opt(2027, 1, 8).unwrap();
        if day <= d_warmup {
            let phase = (idx % 80) as i64;
            let step = if phase < 40 { phase } else { 80 - phase };
            dec!(1.10000) + Decimal::new(step * 20, 5)
        } else if day <= d_dec29 {
            let k = (day - d_warmup).num_days();
            dec!(1.09500) - Decimal::new(k * 1200, 5)
        } else if day <= d_dec31 {
            let k = (day - d_dec29).num_days();
            dec!(1.16000) + Decimal::new(k * 1200, 5)
        } else if day <= d_jan5 {
            let k = (day - d_dec31).num_days();
            dec!(1.03000) - Decimal::new(k * 1200, 5)
        } else if day <= d_jan8 {
            let k = (day - d_jan5).num_days();
            dec!(1.19000) + Decimal::new(k * 1200, 5)
        } else {
            let k = (day - d_jan8).num_days().min(6);
            dec!(1.01000) - Decimal::new(k * 1000, 5)
        }
    }

    fn seed_2027_db(
        db: &Path,
        cal: &VenueHolidayConfig,
        origin: DataOriginClass,
        split_origin_at_forward: bool,
        inject_mixed_bar_origin: Option<DataOriginClass>,
    ) -> aiges_domain::ListingId {
        let (sym, lid) = exness_listing_id("EURUSD").unwrap();
        let cid = CanonicalInstrumentId::new(&format!("forex:{sym}")).unwrap();
        let reg = InstrumentRegistration {
            instrument: CanonicalInstrument {
                canonical_instrument_id: cid.clone(),
                market_class: MarketClass::Forex,
                underlying: None,
                external_ids: vec![],
            },
            listing: Listing {
                listing_id: lid.clone(),
                canonical_instrument_id: cid,
                venue_id: VenueId::new("EXNESS").unwrap(),
                provider_id: ProviderId::new("exness").unwrap(),
                symbol: Symbol::new(&sym).unwrap(),
                segment: None,
                price_currency: CurrencyCode::new("USD").unwrap(),
                settlement_currency: CurrencyCode::new("USD").unwrap(),
                contract_type: ContractType::Cfd,
                valid_from: None,
                valid_to: None,
            },
            name: None,
            equity: None,
            delisting_or_maturity_date: None,
            source_product: "bars_h1".into(),
        };

        let forward_date = NaiveDate::from_ymd_opt(2027, 1, 4).unwrap();
        let mut trading_days = Vec::new();
        let mut cur = NaiveDate::from_ymd_opt(2025, 9, 1).unwrap();
        let end_day = NaiveDate::from_ymd_opt(2027, 1, 14).unwrap();
        while cur <= end_day {
            if is_trading_day_local(cal, &sym, cur) {
                trading_days.push(cur);
            }
            cur += Duration::days(1);
        }

        let mut obs_hist = Vec::new();
        let mut obs_fwd = Vec::new();
        let mut obs_mix = Vec::new();
        let half_spread = dec!(0.00005);
        for (idx, &day) in trading_days.iter().enumerate() {
            let c = synth_close_2027(idx, day);
            let h = c + dec!(0.00100);
            let l = c - dec!(0.00100);
            let slots = h1_slots_for_trading_day(day);
            for (s_idx, slot) in slots.iter().enumerate() {
                let slot_end = *slot + Duration::hours(1);
                let mut tset = TimestampSet::received(slot_end);
                tset.event_time = Some(*slot);
                tset.valid_from = Some(*slot);
                tset.valid_to = Some(slot_end);
                tset.available_at = Some(slot_end);
                let is_mixed_slot = inject_mixed_bar_origin.is_some()
                    && day == NaiveDate::from_ymd_opt(2027, 1, 6).unwrap()
                    && s_idx == 10;
                for (basis, shift) in [
                    (BarPriceBasis::Bid, -half_spread),
                    (BarPriceBasis::Ask, half_spread),
                ] {
                    let row = Observation {
                        listing_id: lid.clone(),
                        kind: ObservationKind::Bar(BarObservation {
                            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                            price_basis: ObservationValue::present(basis),
                            adjustment_basis: ObservationValue::present(
                                PriceAdjustmentBasis::RawUnadjusted,
                            ),
                            open: ObservationValue::present(c + shift),
                            high: ObservationValue::present(h + shift),
                            low: ObservationValue::present(l + shift),
                            close: ObservationValue::present(c + shift),
                            volume: ObservationValue::present(dec!(10)),
                            volume_kind: ObservationValue::present(VolumeKind::Tick),
                            turnover: ObservationValue::not_applicable("fx"),
                            trade_count: ObservationValue::not_applicable("fx"),
                        }),
                        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
                        availability: None,
                        availability_note: None,
                        data_quality: DataQuality::Fresh,
                        timestamps: tset.clone(),
                        raw_reference: ObservationValue::missing("p0b05_test"),
                    };
                    if is_mixed_slot {
                        obs_mix.push(row);
                    } else if split_origin_at_forward && day >= forward_date {
                        obs_fwd.push(row);
                    } else {
                        obs_hist.push(row);
                    }
                }
            }
        }

        let rec = ts("2027-01-15T00:00:00Z");
        let mut store = SqliteMarketStore::open(db).unwrap();
        let art_hist = RawArtifact {
            artifact_id: "art-p0b05-hist".into(),
            provider: "exness".into(),
            source_product: "bars_h1".into(),
            file_name: "p0b05_hist.json".into(),
            file_size_bytes: 2,
            sha256_hex: "0".repeat(64),
            origin_class: origin,
            schema_version: "1".into(),
            received_at: rec,
            limitations: vec!["mechanism test only — NOT real historical data".into()],
        };
        store
            .persist_intraday_page(
                "run-p0b05-hist",
                "p0b05-hist",
                origin,
                rec,
                &art_hist,
                &reg,
                "H1",
                &obs_hist,
                &[],
                None,
            )
            .unwrap();

        if !obs_fwd.is_empty() {
            let art_fwd = RawArtifact {
                artifact_id: "art-p0b05-fwd".into(),
                provider: "exness".into(),
                source_product: "bars_h1".into(),
                file_name: "p0b05_fwd.json".into(),
                file_size_bytes: 2,
                sha256_hex: "1".repeat(64),
                origin_class: DataOriginClass::ForwardRecorded,
                schema_version: "1".into(),
                received_at: rec,
                limitations: vec!["mechanism test only — NOT real forward data".into()],
            };
            store
                .persist_intraday_page(
                    "run-p0b05-fwd",
                    "p0b05-fwd",
                    DataOriginClass::ForwardRecorded,
                    rec,
                    &art_fwd,
                    &reg,
                    "H1",
                    &obs_fwd,
                    &[],
                    None,
                )
                .unwrap();
        }

        if let Some(mixed_origin) = inject_mixed_bar_origin {
            let art_mix = RawArtifact {
                artifact_id: "art-p0b05-mix".into(),
                provider: "exness".into(),
                source_product: "bars_h1".into(),
                file_name: "p0b05_mix.json".into(),
                file_size_bytes: 2,
                sha256_hex: "2".repeat(64),
                origin_class: mixed_origin,
                schema_version: "1".into(),
                received_at: rec,
                limitations: vec!["mixed origin test row".into()],
            };
            store
                .persist_intraday_page(
                    "run-p0b05-mix",
                    "p0b05-mix",
                    mixed_origin,
                    rec,
                    &art_mix,
                    &reg,
                    "H1",
                    &obs_mix,
                    &[],
                    None,
                )
                .unwrap();
        }

        store
            .register_team(
                &TeamRecord {
                    team_id: "fwd-research".into(),
                    role: TeamRole::ResearchTeam,
                    market_class: MarketClass::Forex,
                    allowed_venues: vec!["EXNESS".into()],
                    allowed_instruments: vec!["*".into()],
                    permissions: vec![TeamPermission::RunResearch],
                    lifecycle: TeamLifecycle::Active,
                    rules_version: "p0b05-test-v1".into(),
                    max_concurrent_jobs: 2,
                    last_heartbeat_at: None,
                    registered_at: rec,
                    updated_at: rec,
                },
                "test",
                "p0b05",
            )
            .unwrap();
        lid
    }

    fn derive_daily_2027(db: &Path, cal_path: &Path) {
        use aiges_data::derived_bars::{
            derive_daily_bars_with_stored_v1, DayBoundaryUtc, H1BarVersionInput, WeekendRule,
        };
        use aiges_data::providers::exness::{ExnessGapSchedule, HistoricalGapCalendar};
        use aiges_storage::NewDerivedDailyBar;

        let (norm_symbol, listing_id) = exness_listing_id("EURUSD").unwrap();
        let cfg = load_venue_holidays_config(cal_path).unwrap();
        let cal = HistoricalGapCalendar::from_venue_calendar_config(&norm_symbol, &cfg);
        let gap_schedule = ExnessGapSchedule::Historical(cal);
        let boundary = DayBoundaryUtc::parse("00:00").unwrap();
        let rule = WeekendRule::parse("merge_sunday_into_monday").unwrap();
        let eval_now = ts("2027-01-20T00:00:00Z");

        let mut store = SqliteMarketStore::open(db).unwrap();
        let stored_h1 = store.load_intraday_bar_versions(&listing_id, "H1").unwrap();
        let inputs: Vec<H1BarVersionInput> = stored_h1
            .into_iter()
            .map(|r| H1BarVersionInput {
                observation_id: r.observation_id,
                corrects: r.corrects,
                period_start: r.period_start,
                period_end: r.period_end,
                price_basis: r.price_basis,
                open: r.open,
                high: r.high,
                low: r.low,
                close: r.close,
                volume: r.volume,
                volume_kind: r.volume_kind,
                data_quality: r.data_quality,
                received_at: r.received_at,
                available_at: r.available_at,
            })
            .collect();
        let boundary_txt = boundary.as_str();
        let rule_txt = rule.as_str().to_string();
        let stored_v1_inputs = store
            .load_derived_daily_first_version_inputs(
                &listing_id,
                &boundary_txt,
                &rule_txt,
                DERIVED_DAILY_ALGORITHM_VERSION,
                &cfg.sha256,
            )
            .unwrap();
        let report = derive_daily_bars_with_stored_v1(
            &listing_id,
            MarketClass::Forex,
            boundary,
            rule,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&gap_schedule),
            eval_now,
            &inputs,
            &stored_v1_inputs,
        )
        .unwrap();
        let chains: Vec<Vec<NewDerivedDailyBar>> = report
            .series
            .iter()
            .map(|chain| {
                chain
                    .versions
                    .iter()
                    .map(|v| NewDerivedDailyBar {
                        trade_date: v.trade_date,
                        period_start: v.period_start,
                        period_end: v.period_end,
                        price_basis: v.price_basis,
                        day_boundary_utc: boundary_txt.clone(),
                        weekend_rule: rule_txt.clone(),
                        algorithm_version: v.algorithm_version.clone(),
                        calendar_version: cfg.version.clone(),
                        calendar_sha256: cfg.sha256.clone(),
                        open: v.open,
                        high: v.high,
                        low: v.low,
                        close: v.close,
                        volume: v.volume,
                        volume_kind: v.volume_kind,
                        null_reasons: v.null_reasons.clone(),
                        data_quality: v.data_quality,
                        quality_reason: v.quality_reason.clone(),
                        input_bar_count: v.input_bar_count,
                        expected_slot_count: v.expected_slot_count,
                        missing_hours_utc: v.missing_hours_utc.clone(),
                        gap_basis: v.gap_basis.clone(),
                        input_hash_sha256: v.input_hash_sha256.clone(),
                        input_observation_ids: v.input_observation_ids.clone(),
                        received_at: v.received_at,
                        available_at: v.available_at,
                    })
                    .collect()
            })
            .collect();
        store
            .persist_derived_daily_bars(&listing_id, &chains, eval_now)
            .unwrap();
    }

    fn run_ewmac_fwd_test(
        db: &Path,
        run_cfg_path: &Path,
        end_utc: &str,
        idem_key: &str,
        prereg_toml: &str,
        expected_sha: &str,
    ) -> Result<(), String> {
        let clock_ts = ts("2027-01-20T00:00:00Z");
        let clock = TestClock(clock_ts);
        let mut store = SqliteMarketStore::open(db).unwrap();
        let params = build_ewmac_job_params_with_purpose(
            run_cfg_path,
            "EURUSD",
            end_utc,
            None,
            Some(false),
            Some(false),
            Some(EwmacDataPurpose::Forward),
        )
        .unwrap();
        let payload = serde_json::to_value(&params).unwrap();
        let sub = store
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "fwd-research".into(),
                        role: "run-ewmac".into(),
                        priority: 1,
                        priority_reason: "p0b05".into(),
                        requester: "test".into(),
                    },
                    input_refs: vec![format!("trial:{}", params.trial_hash_sha256)],
                    idempotency_key: idem_key.into(),
                    payload,
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 120,
                    max_attempts: 1,
                },
                "fwd-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                clock_ts,
            )
            .unwrap();
        let job = match sub {
            ResearchJobSubmitOutcome::Admitted(s) => s.job,
            other => panic!("expected job admitted, got {other:?}"),
        };
        let claimed = store.claim_job(&job.job_id, clock_ts).unwrap().unwrap();
        run_ewmac_forward_with_test_preregistration_for_test(
            &mut store,
            &claimed,
            &clock,
            params,
            prereg_toml,
            expected_sha,
        )
        .map(|_| ())
    }

    fn make_real_audit_input(
        cal_cfg: &VenueHolidayConfig,
        origin: DataOriginClass,
    ) -> aiges_domain::RealForwardAuditInput {
        let fc = load_forecast_combination_config(
            &ws_root().join("config/forecast_combination.ewmac_v1.toml"),
        )
        .unwrap();
        let cm =
            load_cost_model(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")).unwrap();
        let mr = load_tier1_master_rules_v2(
            &ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml"),
        )
        .unwrap();
        let gp = load_gap_profile_v2(&ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml"))
            .unwrap();
        RealForwardAuditInput {
            purpose: EwmacDataPurpose::Forward,
            strategy_id: "ewmac-16-64".into(),
            strategy_version: "v1".into(),
            parameters: ewmac_parameters_map(),
            instrument: "EURUSD".into(),
            swap_mode: SwapMode::Zero,
            day_boundary_utc: "00:00".into(),
            weekend_rule: "merge_sunday_into_monday".into(),
            derived_daily_algorithm: "derived_daily_h1_v2".into(),
            calendar_version: cal_cfg.version.clone(),
            calendar_sha256: cal_cfg.sha256.clone(),
            calendar_valid_from: cal_cfg.valid_from,
            calendar_valid_to: cal_cfg.valid_to,
            run_end_utc: ts("2027-01-12T00:00:00Z"),
            forecast_version: fc.version,
            forecast_sha256: fc.sha256,
            cost_model_version: cm.version,
            cost_model_sha256: cm.sha256,
            master_rules_version: mr.version,
            master_rules_sha256: mr.sha256,
            gap_profile_version: gp.version,
            gap_profile_status: gp.status,
            gap_profile_sha256: gp.sha256,
            gap_profile_data_cutoff: gp.data_cutoff,
            instrument_spec: InstrumentSpecEntry {
                canonical_instrument: "EURUSD".into(),
                base_currency: "EUR".into(),
                quote_currency: "USD".into(),
                contract_size: dec!(100000),
                tick_size: dec!(0.00001),
                lot_min: dec!(0.01),
                lot_step: dec!(0.01),
                margin_requirement_rate: dec!(0.01),
            },
            provenance: aiges_domain::RealProvenanceAuditInput {
                raw_artifacts: vec![("run-1".into(), "art-1".into(), Some(origin))],
                raw_payload_pages: vec![(1, Some(origin))],
                read_h1_bars: vec![(1, "run-1".into(), "art-1".into(), Some(origin))],
            },
        }
    }

    // PoC FIRST (TAMBAHAN.md): mechanism proof on synthetic H1 labeled
    // `reconstructed_historical` — NOT evidence of real historical data.
    #[test]
    fn poc_p0b05_real_labeled_forward_mechanism_e2e() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("poc.sqlite");
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let run_cfg = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        seed_2027_db(
            &db,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            false,
            None,
        );
        derive_daily_2027(&db, &cal_path);

        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        // (a) Without valid locked proof (production locked gate rejects PENDING_P0A_25_MERGE).
        let out_no_proof = std::process::Command::new(bin_path())
            .args([
                "run-ewmac",
                "--db",
                db.to_str().unwrap(),
                "--config",
                run_cfg.to_str().unwrap(),
                "--instrument",
                "EURUSD",
                "--end-utc",
                "2027-01-12T00:00:00Z",
                "--data-purpose",
                "forward",
                "--team",
                "fwd-research",
            ])
            .output()
            .unwrap();
        assert!(!out_no_proof.status.success());
        let store = SqliteMarketStore::open(&db).unwrap();
        assert!(store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .is_empty());
        drop(store);

        // (b) Single-byte change to preregistration TOML -> rejected.
        let tampered = format!("{prereg_toml} ");
        let err = run_ewmac_fwd_test(
            &db,
            &run_cfg,
            "2027-01-12T00:00:00Z",
            "poc-tampered",
            &tampered,
            &prereg_sha,
        )
        .unwrap_err();
        assert!(
            err.contains(REASON_PREREGISTRATION_HASH_MISMATCH),
            "got: {err}"
        );
        let store = SqliteMarketStore::open(&db).unwrap();
        assert!(store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .is_empty());
        drop(store);

        // (c) Valid pinned proof -> >= 1 replay decision before forward_start + >= 1 forward decision at/after.
        run_ewmac_fwd_test(
            &db,
            &run_cfg,
            "2027-01-12T00:00:00Z",
            "poc-valid",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        let decs = store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let roles = store
            .load_strategy_decision_activation_roles(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let accts = store
            .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
            .unwrap();
        let fs = ts("2027-01-04T00:00:00Z");
        assert!(decs.iter().any(|d| d.decision_time < fs
            && roles.get(&d.signal_id).map(String::as_str)
                == Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY)));
        assert!(decs.iter().any(|d| d.decision_time >= fs
            && roles.get(&d.signal_id).map(String::as_str) == Some(DECISION_ROLE_FORWARD)));
        assert!(!accts.is_empty());
        assert!(decs
            .iter()
            .filter(|d| d.decision_time < fs)
            .all(|rd| accts.iter().all(|a| a.signal_id != rd.signal_id)));
    }

    // Criterion 4 (Lead #1, P-05, Decision #8 unverified_date evidence)
    #[test]
    fn c4_forward_pre_activation_replay_and_exact_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c4.sqlite");
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let run_cfg = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        seed_2027_db(
            &db,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            None,
        );
        derive_daily_2027(&db, &cal_path);
        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        run_ewmac_fwd_test(
            &db,
            &run_cfg,
            "2027-01-12T00:00:00Z",
            "c4-fwd",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();

        let store = SqliteMarketStore::open(&db).unwrap();
        let decs = store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let roles = store
            .load_strategy_decision_activation_roles(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let accts = store
            .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
            .unwrap();
        let runs = store
            .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let fs = ts("2027-01-04T00:00:00Z");

        let replay_decs: Vec<_> = decs.iter().filter(|d| d.decision_time < fs).collect();
        let exact_boundary_dec = decs
            .iter()
            .find(|d| d.decision_time == fs)
            .expect("must have decision exactly at 2027-01-04T00:00:00Z");
        let fwd_decs: Vec<_> = decs.iter().filter(|d| d.decision_time >= fs).collect();

        assert!(!replay_decs.is_empty());
        assert!(replay_decs
            .iter()
            .all(|d| roles.get(&d.signal_id).map(String::as_str)
                == Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY)));
        for rd in &replay_decs {
            assert!(
                accts.iter().all(|a| a.signal_id != rd.signal_id),
                "replay decision {} must not have account evaluation",
                rd.signal_id
            );
        }
        assert_eq!(
            roles.get(&exact_boundary_dec.signal_id).map(String::as_str),
            Some(DECISION_ROLE_FORWARD)
        );
        assert!(fwd_decs
            .iter()
            .all(|d| roles.get(&d.signal_id).map(String::as_str) == Some(DECISION_ROLE_FORWARD)));
        assert!(fwd_decs
            .iter()
            .any(|d| d.decision == EwmacDecisionKind::SignalCandidate));
        assert!(!accts.is_empty());
        assert!(accts.iter().all(|a| a.signal_card_json.is_some()));

        let counts: EwmacReportCounts =
            serde_json::from_str(&runs[0].outcome.as_ref().unwrap().counts_json).unwrap();
        assert_eq!(counts.pre_activation_replay_decisions, replay_decs.len());
        let counted_total: usize = counts.by_decision.values().sum();
        assert_eq!(counted_total, fwd_decs.len());
    }

    // Criterion 5 (K-55, K-56)
    #[test]
    fn c5_mixed_synthetic_and_real_h1_rejected_both_directions() {
        let dir = tempfile::tempdir().unwrap();
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let fwd_cfg = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        // Direction A: 1 synthetic_fixture H1 bar inside reconstructed_historical DB -> REJECTED.
        let db_real_mix = dir.path().join("real_with_synth.sqlite");
        seed_2027_db(
            &db_real_mix,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            Some(DataOriginClass::SyntheticFixture),
        );
        derive_daily_2027(&db_real_mix, &cal_path);
        let err = run_ewmac_fwd_test(
            &db_real_mix,
            &fwd_cfg,
            "2027-01-12T00:00:00Z",
            "c5-real-mix",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap_err();
        assert!(
            err.contains(REASON_MIXED_OR_INVALID_REAL_ORIGIN),
            "got: {err}"
        );
        assert!(SqliteMarketStore::open(&db_real_mix)
            .unwrap()
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .is_empty());

        // Direction B: 1 reconstructed_historical H1 bar inside synthetic_fixture DB -> REJECTED.
        let db_synth_mix = dir.path().join("synth_with_real.sqlite");
        seed_2027_db(
            &db_synth_mix,
            &cal_cfg,
            DataOriginClass::SyntheticFixture,
            false,
            Some(DataOriginClass::ReconstructedHistorical),
        );
        derive_daily_2027(&db_synth_mix, &cal_path);
        let synth_cfg = dir.path().join("synth_run.toml");
        std::fs::write(
            &synth_cfg,
            format!(
                r#"version = "ewmac-run-config-v1"
status = "synthetic_test_only"
swap_mode = "zero"
calendar_path = "{}"
forecast_config_path = "{}"
cost_model_path = "{}"
master_rules_path = "{}"
gap_profile_path = "{}"
instrument_config_path = "{}"

[[accounts]]
account_id = "synth-usd-01"
account_currency = "USD"
equity = "100000"
margin_used = "0"
"#,
                toml_path(&cal_path),
                toml_path(&ws_root().join("config/forecast_combination.ewmac_v1.toml")),
                toml_path(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")),
                toml_path(&ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml")),
                toml_path(&ws_root().join("config/gap_profile.ewmac_demo_synthetic_v0_1.toml")),
                toml_path(&ws_root().join("config/instrument_specs.demo_synthetic_v0_1.toml")),
            ),
        )
        .unwrap();
        let out = std::process::Command::new(bin_path())
            .args([
                "run-ewmac",
                "--db",
                db_synth_mix.to_str().unwrap(),
                "--config",
                synth_cfg.to_str().unwrap(),
                "--instrument",
                "EURUSD",
                "--end-utc",
                "2027-01-12T00:00:00Z",
                "--team",
                "fwd-research",
            ])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(REASON_NON_SYNTHETIC_INPUT), "got: {stderr}");
        assert!(SqliteMarketStore::open(&db_synth_mix)
            .unwrap()
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap()
            .is_empty());
    }

    // Criterion 6 (K-48 S4/S5, K-49 P-10, F-75)
    #[test]
    fn c6_swap_full_rejected_and_swap_zero_exploratory_labeled() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c6.sqlite");
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let cfg_full = write_forward_run_config(
            dir.path(),
            "fwd_full.toml",
            "full",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        let cfg_zero = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        seed_2027_db(
            &db,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            None,
        );
        derive_daily_2027(&db, &cal_path);
        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        run_ewmac_fwd_test(
            &db,
            &cfg_full,
            "2027-01-12T00:00:00Z",
            "c6-full",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        let runs_full = store
            .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let accts_full = store
            .load_strategy_account_decisions_for_run(&runs_full[0].run_id)
            .unwrap();
        assert!(!accts_full.is_empty());
        assert!(accts_full.iter().all(|a| a.decision == RiskDecision::Reject
            && a.reason_codes.iter().any(|c| c == "swap_unit_unverified")));
        drop(store);

        run_ewmac_fwd_test(
            &db,
            &cfg_zero,
            "2027-01-12T00:00:00Z",
            "c6-zero",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        let runs = store
            .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let accts_zero = store
            .load_strategy_account_decisions_for_run(&runs[1].run_id)
            .unwrap();
        assert!(!accts_zero.is_empty());
        assert!(accts_zero
            .iter()
            .any(|a| matches!(a.decision, RiskDecision::Allow | RiskDecision::Reduce)));
        assert!(accts_zero.iter().all(|a| a.exploratory_label.as_deref()
            == Some(SWAP_ZERO_EXPLORATORY_LABEL)
            && a.signal_card_json
                .as_deref()
                .is_some_and(|j| j.contains(SWAP_ZERO_EXPLORATORY_LABEL))));

        // F-75: RealForward proof MUST reject `synthetic_test_only` gap profile in Tier 1.
        let audit_input = make_real_audit_input(&cal_cfg, DataOriginClass::ForwardRecorded);
        let proof = aiges_domain::PreregisteredForwardOriginProof::verify_with_pinned_preregistration_for_test(
            &prereg_toml,
            &prereg_sha,
            &audit_input,
        )
        .unwrap();
        // F-75: direct domain guard rejects `synthetic_test_only` under PreregisteredRealForward.
        assert!(aiges_domain::config::validate_gap_profile_mode(
            "synthetic_test_only",
            GapProfileAccessMode::PreregisteredRealForward(proof),
        )
        .is_err());

        let synth_gp = load_gap_profile_config(
            &ws_root().join("config/gap_profile.ewmac_demo_synthetic_v0_1.toml"),
        )
        .unwrap();
        let rules = aiges_domain::config::load_tier1_master_rules_v2(
            &ws_root().join("config/master_rules.tier1_exploratory_v0_2.toml"),
        )
        .unwrap()
        .to_v1();
        let cm =
            load_cost_model(&ws_root().join("config/cost_model.fx_exploratory_v0_1.toml")).unwrap();
        let quote = aiges_domain::RecordedQuote {
            bid: dec!(1.10000),
            ask: dec!(1.10010),
            mid: dec!(1.10005),
            quote_time: ts("2027-01-05T00:00:00Z"),
            received_at: ts("2027-01-05T00:00:00Z"),
            age_seconds: 0,
            quote_fallback: false,
            bid_quality: DataQuality::Fresh,
            ask_quality: DataQuality::Fresh,
            received_after_reference_time: false,
        };
        let res = evaluate_tier1_signal_reversal_ewmac(
            &Tier1Proposal {
                canonical_instrument: "EURUSD".into(),
                direction: Direction::Long,
                entry_worst: dec!(1.10100),
                stop_loss: dec!(1.08000),
                take_profit: None,
                exit_kind: ExitKind::SignalReversal,
                bid: Some(quote.bid),
                ask: Some(quote.ask),
                decision_time: ts("2027-01-05T00:00:00Z"),
            },
            dec!(1.10005),
            dec!(0.00500),
            Some(&quote),
            None,
            CommissionFxOrientation::BaseIsCommission,
            &SwapCostInput::ZeroMode,
            EventDecision::Warning,
            None,
            &InstrumentRiskSpec {
                canonical_instrument: "EURUSD".into(),
                asset_class: MarketClass::Forex,
                base_currency: Some("EUR".into()),
                quote_currency: "USD".into(),
                contract_size: dec!(100000),
                tick_size: dec!(0.00001),
                lot_min: dec!(0.01),
                lot_step: dec!(0.01),
                margin_requirement_rate: dec!(0.01),
            },
            &AccountRiskSnapshot {
                account_id: "a1".into(),
                account_currency: "USD".into(),
                equity: dec!(100000),
                margin_used: Decimal::ZERO,
                open_positions: vec![],
            },
            &rules,
            &cm,
            Some(&synth_gp),
            &[],
            GapProfileAccessMode::PreregisteredRealForward(proof),
        );
        assert_eq!(res.assessment.decision, RiskDecision::Reject);
        assert!(res
            .assessment
            .reason_codes
            .iter()
            .any(|c| c == aiges_risk_event::REASON_SYNTHETIC_GAP_PROFILE_REJECTED));
    }

    // Criterion 7 (FR-RESEARCH-23, SP-03)
    #[test]
    fn c7_sp03_counts_unique_real_trials_and_excludes_synthetic() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c7.sqlite");
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let cfg_zero = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        let cfg_full = write_forward_run_config(
            dir.path(),
            "fwd_full.toml",
            "full",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        seed_2027_db(
            &db,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            None,
        );
        derive_daily_2027(&db, &cal_path);
        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        run_ewmac_fwd_test(
            &db,
            &cfg_zero,
            "2027-01-12T00:00:00Z",
            "c7-zero-1",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        run_ewmac_fwd_test(
            &db,
            &cfg_zero,
            "2027-01-12T00:00:00Z",
            "c7-zero-2",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            store
                .count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")
                .unwrap()
                .len(),
            2
        );
        drop(store);

        run_ewmac_fwd_test(
            &db,
            &cfg_full,
            "2027-01-12T00:00:00Z",
            "c7-full-1",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            store
                .count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))
                .unwrap(),
            2
        );
    }

    // TAMBAHAN2.md (`P0A-25-A2`): weekday `full_day` closure with late reopen H1 bars at 22:00 & 23:00 UTC
    // must NOT contribute a daily bar to EWMAC eligible bars, EMA, volatility, forecast, ATR, or 300-bar count.
    #[test]
    fn p0a25_a2_full_day_holiday_22_23_h1_excluded_from_eligible_bars_and_indicators() {
        let dir = tempfile::tempdir().unwrap();
        let db_base = dir.path().join("base.sqlite");
        let db_holiday_h1 = dir.path().join("holiday_22_23.sqlite");
        let (cal_path, cal_cfg) = write_test_calendar(dir.path());
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let run_cfg = write_forward_run_config(
            dir.path(),
            "fwd_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        let (prereg_toml, prereg_sha) = build_test_preregistration_toml(&cal_cfg);

        let lid = seed_2027_db(
            &db_base,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            None,
        );
        std::fs::copy(&db_base, &db_holiday_h1).unwrap();
        {
            let (sym, lid2) = exness_listing_id("EURUSD").unwrap();
            let cid = CanonicalInstrumentId::new(&format!("forex:{sym}")).unwrap();
            let reg = InstrumentRegistration {
                instrument: CanonicalInstrument {
                    canonical_instrument_id: cid.clone(),
                    market_class: MarketClass::Forex,
                    underlying: None,
                    external_ids: vec![],
                },
                listing: Listing {
                    listing_id: lid2.clone(),
                    canonical_instrument_id: cid,
                    venue_id: VenueId::new("EXNESS").unwrap(),
                    provider_id: ProviderId::new("exness").unwrap(),
                    symbol: Symbol::new(&sym).unwrap(),
                    segment: None,
                    price_currency: CurrencyCode::new("USD").unwrap(),
                    settlement_currency: CurrencyCode::new("USD").unwrap(),
                    contract_type: ContractType::Cfd,
                    valid_from: None,
                    valid_to: None,
                },
                name: None,
                equity: None,
                delisting_or_maturity_date: None,
                source_product: "bars_h1".into(),
            };
            let mut obs = Vec::new();
            for hour in [22u32, 23u32] {
                let slot = NaiveDate::from_ymd_opt(2027, 1, 1)
                    .unwrap()
                    .and_hms_opt(hour, 0, 0)
                    .unwrap()
                    .and_utc();
                let slot_end = slot + Duration::hours(1);
                let mut tset = TimestampSet::received(slot_end);
                tset.event_time = Some(slot);
                tset.valid_from = Some(slot);
                tset.valid_to = Some(slot_end);
                tset.available_at = Some(slot_end);
                for (basis, shift) in [
                    (BarPriceBasis::Bid, dec!(-0.00005)),
                    (BarPriceBasis::Ask, dec!(0.00005)),
                ] {
                    obs.push(Observation {
                        listing_id: lid2.clone(),
                        kind: ObservationKind::Bar(BarObservation {
                            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                            price_basis: ObservationValue::present(basis),
                            adjustment_basis: ObservationValue::present(
                                PriceAdjustmentBasis::RawUnadjusted,
                            ),
                            open: ObservationValue::present(dec!(1.80000) + shift),
                            high: ObservationValue::present(dec!(1.85000) + shift),
                            low: ObservationValue::present(dec!(1.75000) + shift),
                            close: ObservationValue::present(dec!(1.80000) + shift),
                            volume: ObservationValue::present(dec!(10)),
                            volume_kind: ObservationValue::present(VolumeKind::Tick),
                            turnover: ObservationValue::not_applicable("fx"),
                            trade_count: ObservationValue::not_applicable("fx"),
                        }),
                        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
                        availability: None,
                        availability_note: None,
                        data_quality: DataQuality::Fresh,
                        timestamps: tset.clone(),
                        raw_reference: ObservationValue::missing("p0a25_a2_holiday"),
                    });
                }
            }
            let rec = ts("2027-01-15T00:00:00Z");
            let art = RawArtifact {
                artifact_id: "art-p0a25-a2-hol".into(),
                provider: "exness".into(),
                source_product: "bars_h1".into(),
                file_name: "p0a25_a2_hol.json".into(),
                file_size_bytes: 2,
                sha256_hex: "9".repeat(64),
                origin_class: DataOriginClass::ReconstructedHistorical,
                schema_version: "1".into(),
                received_at: rec,
                limitations: vec!["full_day holiday late reopen test".into()],
            };
            let mut store = SqliteMarketStore::open(&db_holiday_h1).unwrap();
            store
                .persist_intraday_page(
                    "run-p0a25-a2-hol",
                    "p0a25-a2-hol",
                    DataOriginClass::ReconstructedHistorical,
                    rec,
                    &art,
                    &reg,
                    "H1",
                    &obs,
                    &[],
                    None,
                )
                .unwrap();
        }

        derive_daily_2027(&db_base, &cal_path);
        derive_daily_2027(&db_holiday_h1, &cal_path);

        let hol_date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let derived_b = SqliteMarketStore::open(&db_holiday_h1)
            .unwrap()
            .load_derived_daily_bars(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &cal_cfg.sha256,
            )
            .unwrap();
        let hol_bars: Vec<_> = derived_b
            .iter()
            .filter(|b| b.trade_date == hol_date)
            .collect();
        assert_eq!(
            hol_bars.len(),
            2,
            "expected bid+ask derived daily bars on holiday 2027-01-01"
        );
        assert!(
            hol_bars.iter().all(|b| b.data_quality == DataQuality::Fresh),
            "expected holiday 2027-01-01 reopen bars to be FRESH (reproducing P0A-25-A2 precondition): {hol_bars:?}"
        );

        run_ewmac_fwd_test(
            &db_base,
            &run_cfg,
            "2027-01-12T00:00:00Z",
            "p0a25-a2-base",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();
        run_ewmac_fwd_test(
            &db_holiday_h1,
            &run_cfg,
            "2027-01-12T00:00:00Z",
            "p0a25-a2-hol",
            &prereg_toml,
            &prereg_sha,
        )
        .unwrap();

        let decs_base = SqliteMarketStore::open(&db_base)
            .unwrap()
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let decs_hol = SqliteMarketStore::open(&db_holiday_h1)
            .unwrap()
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        assert_eq!(decs_hol.len(), decs_base.len());
        for (b, h) in decs_base.iter().zip(decs_hol.iter()) {
            assert_eq!(h.decision_time, b.decision_time);
            assert_eq!(h.eligible_bar_count, b.eligible_bar_count);
            assert_eq!(h.ema16, b.ema16);
            assert_eq!(h.ema64, b.ema64);
            assert_eq!(h.volatility, b.volatility);
            assert_eq!(h.forecast, b.forecast);
            assert_eq!(h.atr20, b.atr20);
            assert_eq!(h.decision, b.decision);
            assert_eq!(h.direction_after, b.direction_after);
        }
    }

    // Decision #8 (PROMPT-P0B-05.md) + ProductionLocked E2E with real finalized `exness_calendar_v0.4`
    // from PR #137 (301bdec): zero test-pinned preregistration bypass!
    #[test]
    fn d8_real_v04_production_locked_surfaces_unverified_dates_in_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("d8_v04.sqlite");
        let cal_path = ws_root().join("config/venue_calendar.exness_v0_4.toml");
        let cal_cfg = load_venue_holidays_config(&cal_path).unwrap();
        let inst_path = write_test_instrument_specs(dir.path());
        let gp_path = ws_root().join("config/gap_profile.exness_fx_h1_v0_2.toml");
        let run_cfg = write_forward_run_config(
            dir.path(),
            "fwd_v04_zero.toml",
            "zero",
            &cal_path,
            &inst_path,
            &gp_path,
        );
        seed_2027_db(
            &db,
            &cal_cfg,
            DataOriginClass::ReconstructedHistorical,
            true,
            None,
        );
        derive_daily_2027(&db, &cal_path);

        let clock_ts = ts("2027-01-20T00:00:00Z");
        let clock = TestClock(clock_ts);
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let params = build_ewmac_job_params_with_purpose(
            &run_cfg,
            "EURUSD",
            "2027-01-12T00:00:00Z",
            None,
            Some(false),
            Some(false),
            Some(EwmacDataPurpose::Forward),
        )
        .unwrap();
        let payload = serde_json::to_value(&params).unwrap();
        let sub = store
            .submit_research_job(
                &NewJob {
                    job_type: JobType::RunEwmacStrategy,
                    scope: JobScope {
                        market: "forex".into(),
                        instruments: vec!["*".into()],
                        team: "fwd-research".into(),
                        role: "run-ewmac".into(),
                        priority: 1,
                        priority_reason: "p0b05-d8".into(),
                        requester: "test".into(),
                    },
                    input_refs: vec![format!("trial:{}", params.trial_hash_sha256)],
                    idempotency_key: "d8-v04-prod-locked".into(),
                    payload,
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 120,
                    max_attempts: 1,
                },
                "fwd-research",
                MarketClass::Forex,
                "EXNESS",
                InvocationMode::DirectUser,
                clock_ts,
            )
            .unwrap();
        let job = match sub {
            ResearchJobSubmitOutcome::Admitted(s) => s.job,
            other => panic!("expected job admitted, got {other:?}"),
        };
        let claimed = store.claim_job(&job.job_id, clock_ts).unwrap().unwrap();
        let mut rt = JobRuntime {
            store: &mut store,
            job: &claimed,
            clock: &clock,
            last_heartbeat_written: claimed.last_heartbeat_at.unwrap_or_else(|| clock.now()),
            stop: None,
        };
        let out = run_ewmac_strategy_inner(&mut rt, params, PreregistrationGate::ProductionLocked)
            .expect("ProductionLocked must succeed against real finalized exness_calendar_v0.4");
        commit_ewmac_job_output(&mut store, &claimed, claimed.attempt_count, &out, clock_ts)
            .unwrap();

        let decs = store
            .load_strategy_decisions(EWMAC_STRATEGY_ID, "EURUSD")
            .unwrap();
        let fs = ts("2027-01-04T00:00:00Z");
        let fwd_cands: Vec<_> = decs
            .iter()
            .filter(|d| d.decision_time >= fs && d.decision == EwmacDecisionKind::SignalCandidate)
            .collect();
        assert!(!fwd_cands.is_empty());
        for cand_dec in &fwd_cands {
            let unv = cand_dec
                .opposing_evidence
                .iter()
                .find(|e| e.layer == "venue_calendar_unverified")
                .expect("expected venue_calendar_unverified evidence on real v0.4 timeout window");
            assert!(
                unv.observed_value.contains("2027-03-26"),
                "expected 2027-03-26 in unverified dates, got: {}",
                unv.observed_value
            );
        }
        // P0B-20: cards for forward candidates must carry the same non-empty opposing
        // evidence (including venue_calendar_unverified) as the stored decision.
        let acct_decs = store
            .load_strategy_account_decisions(EWMAC_STRATEGY_ID, "EURUSD", None)
            .unwrap();
        let mut checked = 0;
        for acct in &acct_decs {
            let Some(cand_dec) = fwd_cands.iter().find(|d| d.signal_id == acct.signal_id) else {
                continue;
            };
            let card: serde_json::Value = serde_json::from_str(
                acct.signal_card_json
                    .as_deref()
                    .expect("account decision must carry signal_card_json"),
            )
            .unwrap();
            let rationale = &card["rationale"];
            assert_eq!(rationale["supporting_evidence"]["status"], "available");
            assert_eq!(
                rationale["supporting_evidence"]["value"],
                serde_json::to_value(&cand_dec.supporting_evidence).unwrap()
            );
            assert_eq!(rationale["opposing_evidence"]["status"], "available");
            assert_eq!(
                rationale["opposing_evidence"]["value"],
                serde_json::to_value(&cand_dec.opposing_evidence).unwrap()
            );
            let opp_layers: Vec<&str> = rationale["opposing_evidence"]["value"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|e| e["layer"].as_str())
                .collect();
            assert!(
                opp_layers.contains(&"venue_calendar_unverified"),
                "card opposing evidence must include venue_calendar_unverified, got: {opp_layers:?}"
            );
            checked += 1;
        }
        assert!(
            checked > 0,
            "expected at least one forward candidate account decision to check"
        );
    }
}
