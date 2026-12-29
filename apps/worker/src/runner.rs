//! Job runner: executes job contracts (ARCHITECTURE Bab 5.2-5.4, ADR-024, ADR-030).
//!
//! The runner is synchronous and takes an injectable [`Clock`]; it never reads the system
//! clock itself. The worker CLI and the daemon both execute jobs through this module:
//! - CLI one-shot subcommands submit a job, claim it, run it, and record a report;
//! - the daemon claims queued jobs in priority-FIFO order and runs the same function.
//!
//! Checkpoints inside long loops provide cooperative cancellation, timeout detection,
//! and heartbeats. Research/Risk/SAKSI core logic stays synchronous; the daemon calls
//! this module from `tokio::task::spawn_blocking`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use aiges_data::providers::binance::{
    archive_timestamp_unit_for_date, binance_spot_listing_id, binance_spot_registration,
    normalize_and_validate_binance_page, parse_archive_kline_csv_line, parse_rest_kline_array,
    BINANCE_LEGACY_PIPELINE_VERSIONS,
};
use aiges_data::providers::exness::{
    exness_listing_id, exness_registration_from_condition,
    has_unexplained_missing_bars_with_schedule, normalize_and_validate_exness_page,
    ExnessBarConditions, ExnessBlockingClient, ExnessCandleSource, HistoricalGapCalendar,
    EXNESS_LEGACY_PIPELINE_VERSIONS, EXNESS_PIPELINE_VERSION,
};
use aiges_data::recorder::{
    classify_instrument, parse_exness_trade_sessions_to_calendar, InstrumentAssetClass,
};
use aiges_data::{BeiMarketDataAdapter, HistoricalRequest, BEI_VENUE};
use aiges_domain::config::VENUE_CALENDAR_EXNESS_DEFAULT_PATH;
use aiges_domain::{
    decimal_from_canonical_text, load_market_profile_spec, load_venue_holidays_config,
    utc_from_text, utc_to_text, Clock, DailyBar, DataOriginClass, Decimal, ErrorClass,
    EvaluatedResearchRecord, InvocationMode, JobContract, JobType, MarketClass, MarketProfile,
    MarketProfileDerivation, NewJob, ReportContract, VenueCalendar, VenueHolidayConfig, VenueId,
    REPORT_SCHEMA_VERSION,
};
use aiges_research::{
    build_market_context, derive_market_profile, evaluate_strategy, ResearchContext,
    BASELINE_PATTERN_ID, ENGINE_VERSION,
};
use aiges_risk_event::{
    combine_decisions, evaluate_event_gate, evaluate_market_clock, evaluate_risk, PortfolioState,
};
use aiges_saksi_stats::{run_saksi_simulation_with_decision_bars, DEFAULT_HORIZON_BARS};
use aiges_storage::{
    hash_daily_bar_versions, mask_locator_account_ids, read_and_verify_raw_payload,
    read_single_zip_entry_utf8, write_raw_payload_file, BackfillCheckpoint, DailyBarVersionTable,
    DecisionBarsHasher, FinishOutcome, RawPayloadPageRecord, ResearchJobSubmitOutcome,
    SaksiDecisionPriceSnapshot, SaksiRunPriceVersionRecord, SqliteMarketStore,
    SAKSI_PRICE_VERSION_RULE_V1,
};
use chrono::{
    DateTime, Datelike, Days, Duration, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone,
    Utc,
};
use serde::{Deserialize, Serialize};

use crate::fetch_for_research_saksi;

#[path = "binance_job.rs"]
pub mod binance_job;
#[path = "ewmac_job.rs"]
pub mod ewmac_job;

pub use ewmac_job::{
    build_ewmac_job_params, build_ewmac_job_params_with_purpose, RunEwmacStrategyParams,
};
pub const EXNESS_VENUE: &str = "EXNESS";

pub fn resolve_research_venue(job_type: JobType) -> &'static str {
    match job_type {
        JobType::RunEwmacStrategy => EXNESS_VENUE,
        _ => BEI_VENUE,
    }
}

pub const DEFAULT_JOB_TIMEOUT_SECONDS: u32 = 3600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngestBeiParams {
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyReproducibilityParams {
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunResearchBaselineParams {
    pub date: String,
    #[serde(default)]
    pub decision_time: Option<String>,
    pub equity_idr: String,
    pub rules_config: String,
    pub cost_model_config: String,
    pub market_profile_config: String,
    pub event_gate_config: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunSaksiShadowParams {
    pub start_date: String,
    pub end_date: String,
    #[serde(default)]
    pub decision_time: Option<String>,
    pub equity_idr: String,
    pub horizon_bars: u32,
    pub rules_config: String,
    pub cost_model_config: String,
    pub market_profile_config: String,
    pub event_gate_config: String,
}

fn default_backfill_count_per_page() -> u32 {
    1000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackfillProviderBarsParams {
    pub provider: String,
    pub instrument: String,
    pub timeframe: String,
    /// Inclusive UTC RFC 3339 start timestamp (e.g. `2019-03-25T00:00:00Z`).
    pub from: String,
    /// Inclusive UTC RFC 3339 end timestamp (e.g. `2026-12-18T22:00:00Z`).
    pub to: String,
    #[serde(default = "default_backfill_count_per_page")]
    pub count_per_page: u32,
    /// Optional explicit venue calendar config path for provider `exness`. Relative paths
    /// resolve against the working directory; `..` components are rejected; omitted when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_config_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobInterrupt {
    Cancelled,
    TimedOut,
    /// The engine is stopping; the job is requeued while it has attempts left.
    EngineStopping,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobExecutionError {
    Interrupted(JobInterrupt),
    Failed { class: ErrorClass, message: String },
}

#[derive(Debug, Clone)]
pub struct JobRunOutput {
    pub output_json: String,
    pub report: ReportContract,
    pub result_ref: String,
}

#[derive(Debug, Clone)]
enum ExecError {
    Interrupted(JobInterrupt),
    Failed(String),
}

impl From<aiges_domain::DomainError> for ExecError {
    fn from(e: aiges_domain::DomainError) -> Self {
        ExecError::Failed(e.to_string())
    }
}

impl From<serde_json::Error> for ExecError {
    fn from(e: serde_json::Error) -> Self {
        ExecError::Failed(e.to_string())
    }
}

impl From<std::io::Error> for ExecError {
    fn from(e: std::io::Error) -> Self {
        ExecError::Failed(e.to_string())
    }
}

impl From<chrono::ParseError> for ExecError {
    fn from(e: chrono::ParseError) -> Self {
        ExecError::Failed(e.to_string())
    }
}

impl From<String> for ExecError {
    fn from(e: String) -> Self {
        ExecError::Failed(e)
    }
}

fn classify_failure(message: String) -> JobExecutionError {
    let lower = message.to_lowercase();
    let class = if lower.contains("database is locked") || lower.contains("sqlite_busy") {
        ErrorClass::Transient
    } else {
        ErrorClass::Permanent
    };
    JobExecutionError::Failed { class, message }
}

#[derive(Debug, Serialize)]
struct FullExecutionOutput {
    integrity_report: aiges_domain::IntegrityReport,
    sqlite_readback: aiges_storage::StorageReadbackSummary,
    spot_checks: SpotChecks,
}

#[derive(Debug, Serialize)]
struct SpotChecks {
    bbca_isin_lookup: Vec<(String, String, String)>,
    bbca_sample_bars: Vec<aiges_storage::StoredBarSample>,
    cowl_sample_bars: Vec<aiges_storage::StoredBarSample>,
}

/// Runs a claimed job. The caller must have already transitioned the job to RUNNING.
pub fn execute_job(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
) -> Result<JobRunOutput, JobExecutionError> {
    execute_job_until_stopped(job, store, clock, None)
}

/// [`execute_job`] that also ends at the next checkpoint once `stop` is set.
pub fn execute_job_until_stopped(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
    stop: Option<&AtomicBool>,
) -> Result<JobRunOutput, JobExecutionError> {
    match execute_job_inner(job, store, clock, stop) {
        Ok(output) => Ok(output),
        Err(ExecError::Interrupted(interrupt)) => Err(JobExecutionError::Interrupted(interrupt)),
        Err(ExecError::Failed(message)) => Err(classify_failure(message)),
    }
}

fn execute_job_inner(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
    stop: Option<&AtomicBool>,
) -> Result<JobRunOutput, ExecError> {
    let payload: aiges_domain::JobPayload = serde_json::from_str(&job.payload_json)?;
    if payload.job_type != job.job_type {
        return Err(ExecError::Failed(format!(
            "job payload type '{}' does not match job_type '{}'",
            payload.job_type.as_str(),
            job.job_type.as_str()
        )));
    }
    let mut rt = JobRuntime {
        job,
        store,
        clock,
        last_heartbeat_written: job.last_heartbeat_at.unwrap_or_else(|| clock.now()),
        stop,
    };
    rt.checkpoint()?;
    match job.job_type {
        JobType::IngestBei => {
            let params: IngestBeiParams = serde_json::from_value(payload.parameters)?;
            run_ingest_bei(&mut rt, params)
        }
        JobType::VerifyReproducibility => {
            let params: VerifyReproducibilityParams = serde_json::from_value(payload.parameters)?;
            run_verify_reproducibility(&mut rt, params)
        }
        JobType::RunResearchBaseline => {
            let params: RunResearchBaselineParams = serde_json::from_value(payload.parameters)?;
            run_research_baseline(&mut rt, params)
        }
        JobType::RunEwmacStrategy => {
            let params: RunEwmacStrategyParams = serde_json::from_value(payload.parameters)?;
            ewmac_job::run_ewmac_strategy(&mut rt, params)
        }
        JobType::RunSaksiShadow => {
            let params: RunSaksiShadowParams = serde_json::from_value(payload.parameters)?;
            run_saksi_shadow(&mut rt, params)
        }
        JobType::BackfillProviderBars => {
            let params: BackfillProviderBarsParams = serde_json::from_value(payload.parameters)?;
            run_backfill_provider_bars(&mut rt, params)
        }
    }
}

struct JobRuntime<'a> {
    job: &'a JobContract,
    store: &'a mut SqliteMarketStore,
    clock: &'a dyn Clock,
    last_heartbeat_written: DateTime<Utc>,
    stop: Option<&'a AtomicBool>,
}

impl JobRuntime<'_> {
    /// Cooperative checkpoint: observes cancellation, enforces deadline/timeout, observes an
    /// engine stop, and refreshes the heartbeat at most once per second.
    ///
    /// `timeout_seconds` bounds the total run time of the attempt, not the pause between two
    /// checkpoints. The claim sets the heartbeat of `self.job` to the start of this attempt,
    /// while `started_at` keeps the first attempt; a retry must not inherit its lost time.
    fn checkpoint(&mut self) -> Result<(), ExecError> {
        let cancelled = self
            .store
            .is_cancel_requested(&self.job.job_id)
            .map_err(|e| ExecError::Failed(e.to_string()))?;
        if cancelled {
            return Err(ExecError::Interrupted(JobInterrupt::Cancelled));
        }
        let now = self.clock.now();
        if let Some(deadline) = self.job.deadline {
            if now > deadline {
                return Err(ExecError::Interrupted(JobInterrupt::TimedOut));
            }
        }
        let timeout = Duration::seconds(i64::from(self.job.timeout_seconds));
        let attempt_started = self
            .job
            .last_heartbeat_at
            .or(self.job.started_at)
            .unwrap_or(self.job.created_at);
        if now - attempt_started > timeout {
            return Err(ExecError::Interrupted(JobInterrupt::TimedOut));
        }
        if self.stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
            return Err(ExecError::Interrupted(JobInterrupt::EngineStopping));
        }
        if now - self.last_heartbeat_written >= Duration::seconds(1) {
            let updated = self
                .store
                .heartbeat_job(&self.job.job_id, self.job.attempt_count, now)
                .map_err(|e| ExecError::Failed(e.to_string()))?;
            if updated {
                self.last_heartbeat_written = now;
            }
        }
        Ok(())
    }
}

fn report_id_for(job: &JobContract) -> String {
    format!(
        "report-{}-a{}",
        job.job_id.as_str(),
        job.attempt_count.max(1)
    )
}

#[allow(clippy::too_many_arguments)]
fn build_report(
    job: &JobContract,
    clock: &dyn Clock,
    decision_time: DateTime<Utc>,
    findings: Vec<String>,
    supporting_evidence: Vec<String>,
    opposing_evidence: Vec<String>,
    limitations: Vec<String>,
    source_refs: Vec<String>,
) -> Result<ReportContract, ExecError> {
    let report = ReportContract {
        report_id: report_id_for(job),
        job_id: job.job_id.clone(),
        producer: format!("aiges-worker:{}:{}", job.scope.team, job.scope.role),
        schema_version: REPORT_SCHEMA_VERSION.to_string(),
        scope: job.scope.clone(),
        generated_at: clock.now(),
        decision_time,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
        reason: format!("{}: {}", job.job_type.as_str(), job.scope.priority_reason),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()?;
    Ok(report)
}

fn output_for(report: ReportContract, output_json: String) -> JobRunOutput {
    let result_ref = report.report_id.clone();
    JobRunOutput {
        output_json,
        report,
        result_ref,
    }
}

fn run_ingest_bei(
    rt: &mut JobRuntime<'_>,
    params: IngestBeiParams,
) -> Result<JobRunOutput, ExecError> {
    let received_at = rt.clock.now();
    let dir = PathBuf::from(&params.dir);
    let batch = fetch_for_research_saksi(
        &BeiMarketDataAdapter::new(),
        &HistoricalRequest::local_directory(
            &dir,
            DataOriginClass::OfficialSchemaSample,
            received_at,
        ),
    )?;
    rt.checkpoint()?;
    rt.store.persist_ingestion(
        &batch.provenance,
        &batch.artifacts,
        &batch.instruments,
        &batch.daily_bars,
        &batch.index_bars,
        &batch.corporate_actions,
        &batch.trading_states,
        &batch.quarantine,
    )?;
    let readback = rt.store.readback_summary()?;
    let spot_checks = SpotChecks {
        bbca_isin_lookup: rt.store.query_tickers_by_isin("ID1000109507")?,
        bbca_sample_bars: rt.store.query_daily_bars_by_ticker("BBCA", 3)?,
        cowl_sample_bars: rt.store.query_daily_bars_by_ticker("COWL", 3)?,
    };
    let payload = FullExecutionOutput {
        integrity_report: batch.report.clone(),
        sqlite_readback: readback.clone(),
        spot_checks,
    };
    let output_json = serde_json::to_string_pretty(&payload)?;

    let findings = vec![
        format!(
            "pipeline_canonical_digest_sha256={}",
            batch.report.canonical_digest_sha256
        ),
        format!(
            "sqlite_canonical_digest_sha256={}",
            readback.db_canonical_digest_sha256
        ),
        format!("raw_artifacts={}", readback.raw_artifacts),
        format!("instruments_total={}", readback.instruments_total),
        format!("daily_bars_total={}", readback.daily_bars_total),
        format!("index_bars_total={}", readback.index_bars_total),
        format!(
            "trading_state_events_total={}",
            readback.trading_state_events_total
        ),
        format!("quarantine_total={}", readback.quarantine_total),
    ];
    let mut supporting_evidence = vec![
        format!(
            "pipeline_digest:sha256:{}",
            batch.report.canonical_digest_sha256
        ),
        format!(
            "sqlite_digest:sha256:{}",
            readback.db_canonical_digest_sha256
        ),
    ];
    for artifact in &batch.artifacts {
        supporting_evidence.push(format!(
            "artifact:{}:sha256:{}",
            artifact.file_name, artifact.sha256_hex
        ));
    }
    let mut source_refs: Vec<String> = batch
        .artifacts
        .iter()
        .map(|a| format!("artifact:{}:sha256:{}", a.file_name, a.sha256_hex))
        .collect();
    if source_refs.is_empty() {
        source_refs.push(format!("dir:{}", params.dir));
    }
    let limitations = batch.report.explicit_limitations.clone();
    let opposing_evidence = vec![
        "official schema sample used as exploratory technical proof only; not statistical evidence"
            .to_string(),
    ];
    let report = build_report(
        rt.job,
        rt.clock,
        received_at,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

fn run_verify_reproducibility(
    rt: &mut JobRuntime<'_>,
    params: VerifyReproducibilityParams,
) -> Result<JobRunOutput, ExecError> {
    let decision_time = aiges_domain::utc_from_text("2026-12-15T10:00:00Z")?;
    let dir = PathBuf::from(&params.dir);
    let b1 = fetch_for_research_saksi(
        &BeiMarketDataAdapter::new(),
        &HistoricalRequest::local_directory(
            &dir,
            DataOriginClass::OfficialSchemaSample,
            aiges_domain::utc_from_text("2026-12-15T10:00:00Z")?,
        ),
    )?;
    rt.checkpoint()?;
    let b2 = fetch_for_research_saksi(
        &BeiMarketDataAdapter::new(),
        &HistoricalRequest::local_directory(
            &dir,
            DataOriginClass::OfficialSchemaSample,
            aiges_domain::utc_from_text("2026-12-15T11:30:45Z")?,
        ),
    )?;
    rt.checkpoint()?;

    if b1.provenance.canonical_digest_sha256 != b2.provenance.canonical_digest_sha256 {
        return Err(ExecError::Failed(format!(
            "pipeline canonical digest mismatch: {} != {}",
            b1.provenance.canonical_digest_sha256, b2.provenance.canonical_digest_sha256
        )));
    }

    let mut s1 = SqliteMarketStore::open_in_memory()?;
    s1.persist_ingestion(
        &b1.provenance,
        &b1.artifacts,
        &b1.instruments,
        &b1.daily_bars,
        &b1.index_bars,
        &b1.corporate_actions,
        &b1.trading_states,
        &b1.quarantine,
    )?;
    let mut s2 = SqliteMarketStore::open_in_memory()?;
    s2.persist_ingestion(
        &b2.provenance,
        &b2.artifacts,
        &b2.instruments,
        &b2.daily_bars,
        &b2.index_bars,
        &b2.corporate_actions,
        &b2.trading_states,
        &b2.quarantine,
    )?;

    let r1 = s1.readback_summary()?;
    let r2 = s2.readback_summary()?;
    if r1 != r2 {
        return Err(ExecError::Failed(
            "SQLite readback summary mismatch across runs".to_string(),
        ));
    }
    let output_json = serde_json::to_string_pretty(&serde_json::json!({
        "reproducible": true,
        "pipeline_canonical_digest_sha256": b1.provenance.canonical_digest_sha256,
        "sqlite_canonical_digest_sha256": r1.db_canonical_digest_sha256,
        "artifacts_ingested": r1.raw_artifacts,
        "instruments_total": r1.instruments_total,
        "daily_bars_total": r1.daily_bars_total,
        "index_bars_total": r1.index_bars_total,
        "corporate_actions_total": r1.corporate_actions_total,
        "trading_state_events_total": r1.trading_state_events_total,
        "quarantine_total": r1.quarantine_total,
    }))?;

    let findings = vec![
        "reproducible=true".to_string(),
        format!(
            "pipeline_canonical_digest_sha256={}",
            b1.provenance.canonical_digest_sha256
        ),
        format!(
            "sqlite_canonical_digest_sha256={}",
            r1.db_canonical_digest_sha256
        ),
        format!("raw_artifacts={}", r1.raw_artifacts),
        format!("daily_bars_total={}", r1.daily_bars_total),
    ];
    let supporting_evidence = vec![
        format!(
            "pipeline_digest:sha256:{}",
            b1.provenance.canonical_digest_sha256
        ),
        format!("sqlite_digest:sha256:{}", r1.db_canonical_digest_sha256),
    ];
    let opposing_evidence = vec![
        "two in-memory SQLite databases at distinct timestamps only; live BEI sample directory required"
            .to_string(),
    ];
    let limitations = vec![
        "reproducibility verified on the supplied sample directory; no provider data is committed"
            .to_string(),
    ];
    let source_refs = vec![format!("dir:{}", params.dir)];
    let report = build_report(
        rt.job,
        rt.clock,
        decision_time,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

fn parse_equity(raw: &str) -> Result<Decimal, ExecError> {
    decimal_from_canonical_text(raw)
        .map_err(|e| ExecError::Failed(format!("invalid equity_idr '{raw}': {e}")))
}

fn parse_fixed_timezone_offset(tz: &str) -> Result<Option<FixedOffset>, String> {
    match tz.trim() {
        "UTC" | "Etc/UTC" | "Z" => {
            Ok(Some(FixedOffset::east_opt(0).ok_or_else(|| {
                "internal error constructing UTC offset".to_string()
            })?))
        }
        "WIB" => Ok(Some(FixedOffset::east_opt(7 * 3600).ok_or_else(|| {
            "internal error constructing WIB offset".to_string()
        })?)),
        "WITA" => Ok(Some(FixedOffset::east_opt(8 * 3600).ok_or_else(|| {
            "internal error constructing WITA offset".to_string()
        })?)),
        "WIT" => Ok(Some(FixedOffset::east_opt(9 * 3600).ok_or_else(|| {
            "internal error constructing WIT offset".to_string()
        })?)),
        other => {
            // Support fixed offsets like "+07:00" or "-05:00"
            let bytes = other.as_bytes();
            if bytes.len() == 6 && (bytes[0] == b'+' || bytes[0] == b'-') && bytes[3] == b':' {
                let sign = if bytes[0] == b'+' { 1i32 } else { -1i32 };
                let hours: i32 = other[1..3]
                    .parse()
                    .map_err(|_| format!("unsupported venue calendar timezone '{other}'"))?;
                let mins: i32 = other[4..6]
                    .parse()
                    .map_err(|_| format!("unsupported venue calendar timezone '{other}'"))?;
                if hours <= 23 && mins <= 59 {
                    let total_secs = sign * (hours * 3600 + mins * 60);
                    return Ok(Some(
                        FixedOffset::east_opt(total_secs)
                            .ok_or_else(|| format!("invalid timezone offset '{other}'"))?,
                    ));
                }
            }
            Ok(None)
        }
    }
}

/// Converts a local calendar datetime to UTC using fixed aliases (`WIB`, `WITA`, `WIT`,
/// `±HH:MM`, `UTC`) or DST-aware IANA timezone rules (`chrono-tz`, `F-27`, P0A-17 B4).
/// Ambiguous (fall-back) and non-existent (spring-forward) local times fail closed.
fn resolve_local_datetime_to_utc(
    tz: &str,
    local_naive: NaiveDateTime,
    decision_date: NaiveDate,
) -> Result<DateTime<Utc>, String> {
    if let Some(offset) = parse_fixed_timezone_offset(tz)? {
        let local_dt = offset
            .from_local_datetime(&local_naive)
            .single()
            .ok_or_else(|| {
                format!(
                    "ambiguous local session close '{local_naive}' in timezone '{tz}' for {decision_date}"
                )
            })?;
        return Ok(local_dt.with_timezone(&Utc));
    }
    let iana: chrono_tz::Tz = tz.trim().parse().map_err(|_| {
        format!(
            "unsupported venue calendar timezone '{tz}'; pass explicit --decision-time in UTC RFC 3339"
        )
    })?;
    match iana.from_local_datetime(&local_naive) {
        chrono::LocalResult::Single(dt) => Ok(dt.with_timezone(&Utc)),
        chrono::LocalResult::Ambiguous(_, _) => Err(format!(
            "ambiguous local session close '{local_naive}' in DST timezone '{tz}' for {decision_date}"
        )),
        chrono::LocalResult::None => Err(format!(
            "non-existent local session close '{local_naive}' in DST timezone '{tz}' for {decision_date}"
        )),
    }
}

/// Resolves the historical `decision_time` (UTC) without ever reading the system wall clock (F-02).
///
/// 1. If `explicit` is provided, parses it strictly as UTC RFC 3339. An instant before the
///    decision bar existed (before `decision_date`, or before its session close when the venue
///    calendar has one) is look-ahead and is rejected.
/// 2. Otherwise, derives the session close of `decision_date` from the matching venue calendar's
///    last recorded session for that date.
/// 3. Fails closed with a clear message if no explicit value is provided and no session close can
///    be derived from the venue calendar.
pub fn resolve_historical_decision_time(
    explicit: Option<&str>,
    decision_date: NaiveDate,
    calendars: &[VenueCalendar],
    venue_id: Option<&VenueId>,
) -> Result<DateTime<Utc>, String> {
    let session_close = derive_session_close(decision_date, calendars, venue_id);
    let Some(raw) = explicit else {
        return session_close;
    };
    let decision_time = aiges_domain::utc_from_text(raw).map_err(|e| {
        format!("invalid explicit --decision-time '{raw}' (expected UTC RFC 3339): {e}")
    })?;
    let too_early = match &session_close {
        Ok(close) => decision_time < *close,
        Err(_) => decision_time.date_naive() < decision_date,
    };
    if too_early {
        return Err(format!(
            "explicit --decision-time '{raw}' is before the {decision_date} bar was complete (look-ahead)"
        ));
    }
    Ok(decision_time)
}

/// Decision time for one date of a multi-day run ending on `end_date`. An explicit value is the
/// decision time of `end_date`; earlier dates keep the same day offset and UTC time of day, so a
/// run never reuses one instant for every date.
fn resolve_decision_time_in_range(
    explicit: Option<&str>,
    decision_date: NaiveDate,
    end_date: NaiveDate,
    calendars: &[VenueCalendar],
    venue_id: Option<&VenueId>,
) -> Result<DateTime<Utc>, String> {
    let shifted = explicit
        .map(|raw| {
            aiges_domain::utc_from_text(raw)
                .map(|t| utc_to_text(&(t - (end_date - decision_date))))
                .map_err(|e| {
                    format!("invalid explicit --decision-time '{raw}' (expected UTC RFC 3339): {e}")
                })
        })
        .transpose()?;
    resolve_historical_decision_time(shifted.as_deref(), decision_date, calendars, venue_id)
}

fn derive_session_close(
    decision_date: NaiveDate,
    calendars: &[VenueCalendar],
    venue_id: Option<&VenueId>,
) -> Result<DateTime<Utc>, String> {
    let matching_sessions = calendars
        .iter()
        .filter(|cal| venue_id.map(|v| &cal.venue_id == v).unwrap_or(true))
        .filter(|cal| cal.covers_date(decision_date))
        .filter_map(|cal| cal.day_on(decision_date))
        .find(|day| !day.sessions.is_empty());

    let Some(day) = matching_sessions else {
        return Err(format!(
            "cannot derive historical decision_time for {decision_date}: no venue calendar session close found (fail-closed; pass explicit --decision-time in UTC RFC 3339 or populate venue_calendar_sessions)"
        ));
    };

    let last_session = day
        .sessions
        .iter()
        .max_by_key(|s| s.sequence)
        .ok_or_else(|| {
            format!("cannot derive historical decision_time for {decision_date}: empty sessions")
        })?;

    let close_time = NaiveTime::parse_from_str(&last_session.close_time_local, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(&last_session.close_time_local, "%H:%M"))
        .map_err(|e| {
            format!(
                "invalid close_time_local '{}' in venue calendar for {decision_date}: {e}",
                last_session.close_time_local
            )
        })?;
    let local_naive = NaiveDateTime::new(decision_date, close_time);
    resolve_local_datetime_to_utc(&last_session.timezone, local_naive, decision_date)
}

fn run_research_baseline(
    rt: &mut JobRuntime<'_>,
    params: RunResearchBaselineParams,
) -> Result<JobRunOutput, ExecError> {
    let decision_date = NaiveDate::parse_from_str(&params.date, "%Y-%m-%d")?;
    let equity_idr = parse_equity(&params.equity_idr)?;
    let calendars = rt.store.load_venue_calendars()?;
    let listing_venues = rt.store.load_listing_venues()?;
    let primary_venue = listing_venues.values().next();
    let decision_time = resolve_historical_decision_time(
        params.decision_time.as_deref(),
        decision_date,
        &calendars,
        primary_venue,
    )
    .map_err(ExecError::Failed)?;
    let bars = rt
        .store
        .load_daily_bars_as_of("idx_equity_eod_professional", decision_time)?;
    let ihsg_bars = rt
        .store
        .load_index_bars_as_of("Composite Index", decision_time)?;
    let corporate_actions = rt.store.load_corporate_actions_as_of(decision_time)?;

    let context = build_market_context(decision_date, decision_time, &ihsg_bars, &bars);
    let rules = aiges_domain::load_master_rules(PathBuf::from(&params.rules_config).as_path())?;
    let cost_model =
        aiges_domain::load_cost_model(PathBuf::from(&params.cost_model_config).as_path())?;
    let profile_spec = aiges_domain::load_market_profile_spec(
        PathBuf::from(&params.market_profile_config).as_path(),
    )?;
    let event_config =
        aiges_domain::load_event_gate_config(PathBuf::from(&params.event_gate_config).as_path())?;
    let portfolio = PortfolioState::empty(equity_idr);

    let mut by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
    for b in bars {
        by_listing
            .entry(b.listing_id.as_str().to_string())
            .or_default()
            .push(b);
    }

    let mut derivations: Vec<MarketProfileDerivation> = Vec::new();
    let mut records: Vec<EvaluatedResearchRecord> = Vec::new();

    for (_t, t_bars) in by_listing {
        rt.checkpoint()?;
        let Some(last_bar) = t_bars.last() else {
            continue;
        };
        let ticker = last_bar.symbol.clone();
        let isin = t_bars.iter().find_map(|b| b.isin.clone());
        let board = last_bar.segment.clone();
        let derivation = derive_market_profile(
            &profile_spec,
            last_bar.listing_id.clone(),
            ticker.clone(),
            isin.clone(),
            &t_bars,
            decision_date,
            decision_time,
            false,
            decision_time,
        );
        let profile = &derivation.profile;
        let derived = &derivation.derived;
        let research = evaluate_strategy(
            BASELINE_PATTERN_ID,
            &ResearchContext {
                ticker: &ticker,
                isin: isin.as_ref(),
                board: &board,
                bars_all: &t_bars,
                decision_date,
                profile,
                derived,
                market_context: &context,
            },
        )?;
        let decision_bar = t_bars.iter().find(|b| b.trade_date == decision_date);
        let risk = evaluate_risk(&research, profile, &rules, &cost_model, &portfolio);
        let clock = evaluate_market_clock(
            &last_bar.listing_id,
            listing_venues.get(&last_bar.listing_id),
            decision_date,
            decision_time,
            &calendars,
        );
        let event = evaluate_event_gate(
            decision_date,
            decision_time,
            decision_bar,
            profile,
            &corporate_actions,
            &clock,
            &event_config,
        );
        let combined = combine_decisions(research, risk, event);
        derivations.push(derivation);
        records.push(combined);
    }

    rt.store
        .persist_research_evaluation(&derivations, &records)?;
    let persisted_count = rt.store.count_evaluated_research_records()?;

    let mut by_research: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_risk: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_event: BTreeMap<String, usize> = BTreeMap::new();
    let mut primary_eligible = 0usize;
    let mut counterfactual_eligible = 0usize;
    for rec in &records {
        *by_research
            .entry(rec.research.research_decision.as_str().to_string())
            .or_insert(0) += 1;
        *by_risk
            .entry(rec.risk.risk_decision.as_str().to_string())
            .or_insert(0) += 1;
        *by_event
            .entry(rec.event.event_decision.as_str().to_string())
            .or_insert(0) += 1;
        if rec.eligible_for_saksi_primary {
            primary_eligible += 1;
        }
        if rec.counterfactual_eligible {
            counterfactual_eligible += 1;
        }
    }

    let sample_candidates: Vec<_> = records
        .iter()
        .filter(|r| r.research.research_decision == aiges_domain::ResearchDecision::SignalCandidate)
        .take(5)
        .map(|r| {
            serde_json::json!({
                "signal_id": r.research.signal_id,
                "listing_id": r.research.listing_id.as_str(),
                "symbol": r.research.symbol.as_str(),
                "isin": r.research.isin.as_ref().map(|i| i.as_str()),
                "research_decision": r.research.research_decision,
                "risk_decision": r.risk.risk_decision,
                "event_decision": r.event.event_decision,
                "eligible_for_saksi_primary": r.eligible_for_saksi_primary,
                "counterfactual_eligible": r.counterfactual_eligible,
                "entry_mode": r.research.candidate.as_ref().map(|c| c.entry_mode),
                "entry_price": r.research.candidate.as_ref().map(|c| c.entry_price),
                "stop_loss": r.research.candidate.as_ref().map(|c| c.stop_loss),
                "take_profit_gross": r.research.candidate.as_ref().map(|c| c.take_profit_gross),
                "lots": r.risk.lot_size_calculated,
                "allocated_capital_idr": r.risk.allocated_capital_idr,
                "planned_risk_idr": r.risk.planned_risk_idr,
                "stressed_risk_idr": r.risk.stressed_risk_idr,
                "net_tp_idr": r.risk.net_tp_idr,
                "net_rr": r.risk.net_rr,
                "risk_reasons": r.risk.reasons,
                "event_reasons": r.event.reasons,
            })
        })
        .collect();

    let output_json = serde_json::to_string_pretty(&serde_json::json!({
        "engine_version": ENGINE_VERSION,
        "pattern_id": BASELINE_PATTERN_ID,
        "decision_date": decision_date.to_string(),
        "equity_idr": equity_idr,
        "rules_version": rules.rules_version,
        "rules_sha256": rules.rules_sha256,
        "cost_model_version": cost_model.version,
        "cost_model_sha256": cost_model.sha256,
        "event_gate_config_version": event_config.version,
        "event_gate_config_sha256": event_config.sha256,
        "market_context": context,
        "instruments_evaluated": records.len(),
        "persisted_in_sqlite": persisted_count,
        "counts_by_research_decision": by_research,
        "counts_by_risk_decision": by_risk,
        "counts_by_event_decision": by_event,
        "eligible_for_saksi_primary": primary_eligible,
        "counterfactual_eligible": counterfactual_eligible,
        "sample_candidates": sample_candidates,
        "evidence_caveat": "EXPLORATORY TECHNICAL PROOF ONLY on 26-day BEI schema sample (NOT Statistical PASS; macro calendar deferred_no_provider; news metadata optional_not_loaded)."
    }))?;

    let findings = vec![
        format!("decision_date={decision_date}"),
        format!("instruments_evaluated={}", records.len()),
        format!("persisted_in_sqlite={persisted_count}"),
        format!(
            "counts_by_research_decision={}",
            serde_json::to_string(&by_research)?
        ),
        format!(
            "counts_by_risk_decision={}",
            serde_json::to_string(&by_risk)?
        ),
        format!(
            "counts_by_event_decision={}",
            serde_json::to_string(&by_event)?
        ),
        format!("eligible_for_saksi_primary={primary_eligible}"),
        format!("counterfactual_eligible={counterfactual_eligible}"),
    ];
    let supporting_evidence = vec![
        format!("rules:sha256:{}", rules.rules_sha256),
        format!("cost_model:sha256:{}", cost_model.sha256),
        format!("event_gate_config:sha256:{}", event_config.sha256),
        format!("market_profile_spec:sha256:{}", profile_spec.sha256),
    ];
    let opposing_evidence = vec![
        "exploratory technical proof only on a 26-day BEI schema sample; NOT Statistical PASS"
            .to_string(),
        "macro calendar remains deferred_no_provider; news metadata is optional_not_loaded"
            .to_string(),
    ];
    let limitations = vec![
        "EXPLORATORY TECHNICAL PROOF ONLY on 26-day BEI schema sample (NOT Statistical PASS; macro calendar deferred_no_provider; news metadata optional_not_loaded)."
            .to_string(),
    ];
    let source_refs = vec![
        format!("config:{}", params.rules_config),
        format!("config:{}", params.cost_model_config),
        format!("config:{}", params.market_profile_config),
        format!("config:{}", params.event_gate_config),
    ];
    let report = build_report(
        rt.job,
        rt.clock,
        decision_time,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

/// `TP-07`: a replay that does not reproduce the digest fails the job.
fn require_replay_match(digest: &str, replay_digest: &str) -> Result<bool, ExecError> {
    if digest != replay_digest {
        return Err(ExecError::Failed(format!(
            "SAKSI golden replay mismatch: {digest} != {replay_digest}"
        )));
    }
    Ok(true)
}

/// `FR-SAKSI-07`: every result is in the ledger and every ledger row has its decision.
fn require_complete_ledger(
    ledger_rows: usize,
    orphan_rows: usize,
    expected_rows: usize,
) -> Result<(), ExecError> {
    if orphan_rows != 0 || ledger_rows != expected_rows {
        return Err(ExecError::Failed(format!(
            "SAKSI ledger integrity failure: {ledger_rows} rows for {expected_rows} results, {orphan_rows} orphans"
        )));
    }
    Ok(())
}

fn run_saksi_shadow(
    rt: &mut JobRuntime<'_>,
    params: RunSaksiShadowParams,
) -> Result<JobRunOutput, ExecError> {
    let start = NaiveDate::parse_from_str(&params.start_date, "%Y-%m-%d")?;
    let end = NaiveDate::parse_from_str(&params.end_date, "%Y-%m-%d")?;
    let equity_idr = parse_equity(&params.equity_idr)?;
    let horizon_bars = if params.horizon_bars == 0 {
        DEFAULT_HORIZON_BARS
    } else {
        params.horizon_bars
    };
    // K-27 / AUD-P0-STORAGE-27: load all daily bar versions ONCE per run.
    // Simulation uses each bar in the version known at its own `available_at` (or its first
    // stored version when `available_at` is absent); decisions read each bar as known at
    // `decision_time`. Neither path uses `load_daily_bars_by_source`.
    let all_bar_versions = rt
        .store
        .load_daily_bar_versions_by_source("idx_equity_eod_professional")?;
    let version_table = DailyBarVersionTable::from_versions(all_bar_versions);
    let sim_selection = version_table.select_for_simulation();
    let simulation_bars_sha256 = hash_daily_bar_versions(sim_selection.bars.iter());
    let bars_corrected_after_simulation = sim_selection.bars_corrected_after_simulation;
    let bars_without_available_at = sim_selection.bars_without_available_at;

    let calendars = rt.store.load_venue_calendars()?;
    let listing_venues = rt.store.load_listing_venues()?;

    let mut by_listing: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
    let mut all_dates: std::collections::BTreeSet<NaiveDate> = std::collections::BTreeSet::new();
    for v in sim_selection.bars {
        if v.bar.trade_date >= start && v.bar.trade_date <= end {
            all_dates.insert(v.bar.trade_date);
        }
        by_listing
            .entry(v.bar.listing_id.as_str().to_string())
            .or_default()
            .push(v.bar);
    }

    let rules = aiges_domain::load_master_rules(PathBuf::from(&params.rules_config).as_path())?;
    let cost_model =
        aiges_domain::load_cost_model(PathBuf::from(&params.cost_model_config).as_path())?;
    let profile_spec = aiges_domain::load_market_profile_spec(
        PathBuf::from(&params.market_profile_config).as_path(),
    )?;
    let event_config =
        aiges_domain::load_event_gate_config(PathBuf::from(&params.event_gate_config).as_path())?;
    let screening_portfolio = PortfolioState::empty(equity_idr);

    let mut all_derivations: Vec<MarketProfileDerivation> = Vec::new();
    let mut latest_profiles_map: BTreeMap<String, MarketProfile> = BTreeMap::new();
    let mut all_records: Vec<EvaluatedResearchRecord> = Vec::new();
    let mut decision_bars_by_signal: BTreeMap<String, Vec<DailyBar>> = BTreeMap::new();
    let mut decision_snapshots_by_signal: BTreeMap<String, SaksiDecisionPriceSnapshot> =
        BTreeMap::new();
    let mut decision_bars_hasher = DecisionBarsHasher::new();

    let primary_venue = listing_venues.values().next();
    let mut last_decision_time = resolve_historical_decision_time(
        params.decision_time.as_deref(),
        end,
        &calendars,
        primary_venue,
    )
    .map_err(ExecError::Failed)?;
    let mut day_bars_buf: Vec<DailyBar> = Vec::new();
    let mut t_bars_buf: Vec<DailyBar> = Vec::new();
    for decision_date in all_dates {
        rt.checkpoint()?;
        let decision_time = resolve_decision_time_in_range(
            params.decision_time.as_deref(),
            decision_date,
            end,
            &calendars,
            primary_venue,
        )
        .map_err(ExecError::Failed)?;
        last_decision_time = decision_time;
        decision_bars_hasher.record_date(decision_date);

        let ihsg_bars = rt
            .store
            .load_index_bars_as_of("Composite Index", decision_time)?;
        let corporate_actions = rt.store.load_corporate_actions_as_of(decision_time)?;

        day_bars_buf.clear();
        for listing in version_table.by_listing().values() {
            let pos = listing
                .chains
                .partition_point(|c| c.trade_date < decision_date);
            for chain in &listing.chains[pos..] {
                if chain.trade_date != decision_date {
                    break;
                }
                if let Some(idx) = DailyBarVersionTable::pick_index_known_at(chain, decision_time) {
                    day_bars_buf.push(chain.versions[idx].bar.clone());
                }
            }
        }
        let context = build_market_context(decision_date, decision_time, &ihsg_bars, &day_bars_buf);

        for (t_key, listing) in version_table.by_listing() {
            let pos = listing
                .chains
                .partition_point(|c| c.trade_date < decision_date);
            let mut d_bar_version = None;
            for chain in &listing.chains[pos..] {
                if chain.trade_date != decision_date {
                    break;
                }
                if let Some(idx) = DailyBarVersionTable::pick_index_known_at(chain, decision_time) {
                    d_bar_version = Some(&chain.versions[idx]);
                    break;
                }
            }
            let Some(d_bar_version) = d_bar_version else {
                continue;
            };
            let d_bar = &d_bar_version.bar;

            decision_bars_hasher.record_listing(t_key);
            let mut all_first_version = true;
            for chain in &listing.chains {
                match DailyBarVersionTable::pick_index_known_at(chain, decision_time) {
                    Some(0) => {
                        decision_bars_hasher
                            .record_bar(chain.versions[0].observation_id, &chain.version_hashes[0]);
                    }
                    Some(idx) => {
                        all_first_version = false;
                        decision_bars_hasher.record_bar(
                            chain.versions[idx].observation_id,
                            &chain.version_hashes[idx],
                        );
                    }
                    None => {
                        all_first_version = false;
                    }
                }
            }
            let t_bars: &[DailyBar] = if all_first_version {
                &listing.first_bars
            } else {
                t_bars_buf.clear();
                for chain in &listing.chains {
                    if let Some(idx) =
                        DailyBarVersionTable::pick_index_known_at(chain, decision_time)
                    {
                        t_bars_buf.push(chain.versions[idx].bar.clone());
                    }
                }
                &t_bars_buf
            };

            let ticker = d_bar.symbol.clone();
            let isin = t_bars.iter().find_map(|b| b.isin.clone());
            let derivation = derive_market_profile(
                &profile_spec,
                d_bar.listing_id.clone(),
                ticker.clone(),
                isin.clone(),
                t_bars,
                decision_date,
                decision_time,
                false,
                decision_time,
            );
            let profile = &derivation.profile;
            let derived = &derivation.derived;
            let research = evaluate_strategy(
                BASELINE_PATTERN_ID,
                &ResearchContext {
                    ticker: &ticker,
                    isin: isin.as_ref(),
                    board: &d_bar.segment,
                    bars_all: t_bars,
                    decision_date,
                    profile,
                    derived,
                    market_context: &context,
                },
            )?;
            let risk = evaluate_risk(
                &research,
                profile,
                &rules,
                &cost_model,
                &screening_portfolio,
            );
            let event = evaluate_event_gate(
                decision_date,
                decision_time,
                Some(d_bar),
                profile,
                &corporate_actions,
                &evaluate_market_clock(
                    &d_bar.listing_id,
                    listing_venues.get(&d_bar.listing_id),
                    decision_date,
                    decision_time,
                    &calendars,
                ),
                &event_config,
            );
            let combined = combine_decisions(research, risk, event);
            if combined.research.research_decision
                == aiges_domain::ResearchDecision::SignalCandidate
            {
                let sig_id = combined.research.signal_id.clone();
                decision_bars_by_signal.insert(
                    sig_id.clone(),
                    t_bars
                        .iter()
                        .filter(|b| b.trade_date <= decision_date)
                        .cloned()
                        .collect(),
                );
                decision_snapshots_by_signal.insert(
                    sig_id.clone(),
                    SaksiDecisionPriceSnapshot::from_bar_version(sig_id, d_bar_version),
                );
            }
            latest_profiles_map.insert(t_key.clone(), profile.clone());
            all_derivations.push(derivation);
            all_records.push(combined);
        }
    }
    let decision_bars_sha256 = decision_bars_hasher.finalize();

    rt.checkpoint()?;
    // `received_at` is the real run time (excluded from the SAKSI digest); only
    // `decision_time` must avoid the wall clock for historical runs (F-02, F-25).
    let received_at = rt.clock.now();
    let sim = run_saksi_simulation_with_decision_bars(
        &all_records,
        &by_listing,
        Some(&decision_bars_by_signal),
        &latest_profiles_map,
        &rules,
        &cost_model,
        equity_idr,
        DataOriginClass::OfficialSchemaSample,
        horizon_bars,
        received_at,
    )?;
    rt.checkpoint()?;

    let replay = run_saksi_simulation_with_decision_bars(
        &all_records,
        &by_listing,
        Some(&decision_bars_by_signal),
        &latest_profiles_map,
        &rules,
        &cost_model,
        equity_idr,
        DataOriginClass::OfficialSchemaSample,
        horizon_bars,
        aiges_domain::utc_from_text("2099-01-01T00:00:00Z")?,
    )?;
    let golden_replay_exact_match = require_replay_match(
        &sim.report.golden_replay_digest_sha256,
        &replay.report.golden_replay_digest_sha256,
    )?;

    let mut simulated_signal_ids: std::collections::BTreeSet<&str> =
        std::collections::BTreeSet::new();
    for res in &sim.results {
        simulated_signal_ids.insert(res.signal_id.as_str());
    }
    let mut decision_snapshots: Vec<SaksiDecisionPriceSnapshot> =
        Vec::with_capacity(simulated_signal_ids.len());
    for sig_id in simulated_signal_ids {
        let snap = decision_snapshots_by_signal.get(sig_id).ok_or_else(|| {
            ExecError::Failed(format!(
                "missing decision price snapshot for simulated signal '{sig_id}'"
            ))
        })?;
        decision_snapshots.push(snap.clone());
    }
    let price_version = SaksiRunPriceVersionRecord {
        run_id: sim.report.manifest.run_id.clone(),
        price_version_rule: SAKSI_PRICE_VERSION_RULE_V1.to_string(),
        decision_bars_sha256: decision_bars_sha256.clone(),
        simulation_bars_sha256: simulation_bars_sha256.clone(),
    };

    // Nothing is written before the simulation succeeded and the replay matched.
    let decision_record_ids = rt
        .store
        .persist_research_evaluation(&all_derivations, &all_records)?;
    let persist_outcome = rt.store.persist_saksi_run_with_price_versions(
        &sim.report,
        &sim.results,
        &decision_record_ids,
        &price_version,
        &decision_snapshots,
    )?;
    let (ledger_rows, orphan_rows) = rt
        .store
        .audit_saksi_ledger_integrity(&sim.report.manifest.run_id)?;
    require_complete_ledger(ledger_rows, orphan_rows, sim.results.len())?;
    let evidence_eligible = rt
        .store
        .load_saksi_run_for_evidence(&sim.report.manifest.run_id)
        .is_ok();

    let sample_results: Vec<_> = sim
        .results
        .iter()
        .filter(|r| r.outcome.is_filled_trade())
        .take(5)
        .collect();

    let output_json = serde_json::to_string_pretty(&serde_json::json!({
        "event_gate_config_version": event_config.version,
        "event_gate_config_sha256": event_config.sha256,
        "tier2_breakdown": sim.report.primary_portfolio_constrained_cohort.as_ref().map(|c| c.tier2_breakdown),
        "saksi_report": sim.report,
        "golden_replay_exact_match": golden_replay_exact_match,
        "evidence_ledger_persist_outcome": persist_outcome,
        "evidence_ledger_rows_persisted": ledger_rows,
        "evidence_ledger_orphan_rows": orphan_rows,
        "price_version_rule": price_version.price_version_rule,
        "decision_bars_sha256": price_version.decision_bars_sha256,
        "simulation_bars_sha256": price_version.simulation_bars_sha256,
        "bars_corrected_after_simulation": bars_corrected_after_simulation,
        "bars_without_available_at": bars_without_available_at,
        "evidence_eligible": evidence_eligible,
        "sample_filled_trades": sample_results,
    }))?;

    let findings = vec![
        format!("golden_replay_exact_match={golden_replay_exact_match}"),
        format!(
            "golden_replay_digest_sha256={}",
            sim.report.golden_replay_digest_sha256
        ),
        format!("manifest_run_id={}", sim.report.manifest.run_id),
        format!("evidence_ledger_rows_persisted={ledger_rows}"),
        format!("evidence_ledger_orphan_rows={orphan_rows}"),
        format!("saksi_results={}", sim.results.len()),
        format!("price_version_rule={}", price_version.price_version_rule),
        format!("bars_corrected_after_simulation={bars_corrected_after_simulation}"),
        format!("bars_without_available_at={bars_without_available_at}"),
        format!("evidence_eligible={evidence_eligible}"),
    ];
    let supporting_evidence = vec![
        format!(
            "golden_replay_digest:sha256:{}",
            sim.report.golden_replay_digest_sha256
        ),
        format!("rules:sha256:{}", rules.rules_sha256),
        format!("cost_model:sha256:{}", cost_model.sha256),
        format!("event_gate_config:sha256:{}", event_config.sha256),
    ];
    let opposing_evidence = vec![
        "exploratory SAKSI shadow simulation on a 26-day BEI schema sample; not statistical evidence"
            .to_string(),
    ];
    let mut limitations = vec![
        "EXPLORATORY TECHNICAL PROOF ONLY on 26-day BEI schema sample; golden replay verifies determinism, not strategy edge."
            .to_string(),
    ];
    if bars_corrected_after_simulation > 0 {
        limitations.push(format!(
            "{bars_corrected_after_simulation} daily bar(s) have newer provider correction(s) received after their simulated version; run kept versions known at use (K-27)."
        ));
    }
    let source_refs = vec![
        format!("config:{}", params.rules_config),
        format!("config:{}", params.cost_model_config),
        format!("config:{}", params.market_profile_config),
        format!("config:{}", params.event_gate_config),
    ];
    let report = build_report(
        rt.job,
        rt.clock,
        last_decision_time,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

fn step_duration_for_timeframe(tf: &str) -> Result<Duration, ExecError> {
    match tf {
        "M1" => Ok(Duration::minutes(1)),
        "M5" => Ok(Duration::minutes(5)),
        "M15" => Ok(Duration::minutes(15)),
        "M30" => Ok(Duration::minutes(30)),
        "H1" => Ok(Duration::hours(1)),
        "H4" => Ok(Duration::hours(4)),
        other => Err(ExecError::Failed(format!(
            "unsupported backfill timeframe '{other}' (expected H1)"
        ))),
    }
}

/// Storage derives `period_end` from `valid_to`, while a closed bar's validity is open-ended
/// (ARCHITECTURE 7.5). `available_at` of a closed bar is its period end, so hand that over.
fn bars_for_storage(bars: &[aiges_domain::Observation]) -> Vec<aiges_domain::Observation> {
    bars.iter()
        .cloned()
        .map(|mut bar| {
            bar.timestamps.valid_to = bar.timestamps.available_at;
            bar
        })
        .collect()
}

/// A backfill with unexplained missing bars finishes, but never as a clean success.
fn coverage_status(unexplained_gaps: u64) -> &'static str {
    if unexplained_gaps == 0 {
        "COMPLETE"
    } else {
        "INCOMPLETE"
    }
}

/// Latest bar start inside `[from, to]` whose period had ended at `now`, on the UTC `grid`.
fn last_expected_bar_start(
    to_utc: DateTime<Utc>,
    now: DateTime<Utc>,
    step: Duration,
    grid: Duration,
) -> DateTime<Utc> {
    let limit = to_utc.min(now - step);
    limit
        - Duration::nanoseconds(limit.timestamp_subsec_nanos().into())
        - Duration::seconds(limit.timestamp().rem_euclid(grid.num_seconds()))
}

/// First bar start at or after `from` on the UTC `grid`.
fn first_expected_bar_start(from_utc: DateTime<Utc>, grid: Duration) -> DateTime<Utc> {
    let floor = last_expected_bar_start(from_utc, from_utc + grid, grid, grid);
    if floor < from_utc {
        floor + grid
    } else {
        floor
    }
}

#[derive(Debug, Clone)]
struct MissingExnessCalendar {
    attempted: Vec<PathBuf>,
    cwd: PathBuf,
}

impl MissingExnessCalendar {
    fn error_message(&self, symbol: &str) -> String {
        let tried = self
            .attempted
            .iter()
            .map(|p| format!("'{}'", p.display()))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "missing required venue calendar config for forex instrument '{symbol}'; tried paths: [{tried}]; working directory: '{}'",
            self.cwd.display()
        )
    }
}

enum DefaultExnessCalendar {
    Found(VenueHolidayConfig),
    NotFound(MissingExnessCalendar),
}

/// Locates the default Exness venue calendar config, distinguishing "found" from "not found"
/// so non-crypto backfill can fail closed with every path it tried (`P0A-22`, `P0A-16-F2`).
fn load_default_exness_calendar_config() -> Result<DefaultExnessCalendar, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let default_path = PathBuf::from(VENUE_CALENDAR_EXNESS_DEFAULT_PATH);
    let default_candidate = if default_path.is_absolute() {
        default_path.clone()
    } else {
        cwd.join(&default_path)
    };
    let mut attempted = vec![default_candidate.clone()];
    if default_path.exists() {
        return load_venue_holidays_config(&default_path)
            .map(DefaultExnessCalendar::Found)
            .map_err(|e| format!("failed to load '{}': {e}", default_candidate.display()));
    }
    if let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        let workspace_path = PathBuf::from(manifest_dir)
            .join("../..")
            .join(VENUE_CALENDAR_EXNESS_DEFAULT_PATH);
        attempted.push(workspace_path.clone());
        if workspace_path.exists() {
            return load_venue_holidays_config(&workspace_path)
                .map(DefaultExnessCalendar::Found)
                .map_err(|e| format!("failed to load '{}': {e}", workspace_path.display()));
        }
    }
    Ok(DefaultExnessCalendar::NotFound(MissingExnessCalendar {
        attempted,
        cwd,
    }))
}

/// Loads an explicit Exness venue calendar config named by a backfill job parameter.
/// Relative paths resolve against the working directory, `..` components are rejected, and
/// there is no fallback to the default calendar (`P0A-26`).
fn load_explicit_exness_calendar_config(raw_path: &str) -> Result<VenueHolidayConfig, String> {
    if raw_path.trim().is_empty() {
        return Err("explicit calendar_config_path must not be empty".to_string());
    }
    let path = Path::new(raw_path);
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "explicit calendar_config_path '{}' must not contain '..' components",
            raw_path
        ));
    }
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| {
                format!(
                    "failed to resolve explicit calendar_config_path '{}': {e}",
                    raw_path
                )
            })?
            .join(path)
    };
    load_venue_holidays_config(&resolved).map_err(|e| {
        format!(
            "failed to load explicit venue calendar config '{}' (path '{}'): {e}",
            raw_path,
            resolved.display()
        )
    })
}

/// Loads and validates an explicit calendar for the requested instrument and date range.
/// Used before any credentials/network call so bad paths fail permanently with zero requests.
fn load_and_validate_explicit_exness_calendar(
    params: &BackfillProviderBarsParams,
) -> Result<VenueHolidayConfig, String> {
    let raw_path = params
        .calendar_config_path
        .as_deref()
        .ok_or_else(|| "missing explicit calendar_config_path".to_string())?;
    let cfg = load_explicit_exness_calendar_config(raw_path)?;
    let symbol = params.instrument.trim().to_ascii_uppercase();
    let Ok(from_utc) = utc_from_text(&params.from) else {
        return Ok(cfg);
    };
    let Ok(to_utc) = utc_from_text(&params.to) else {
        return Ok(cfg);
    };
    if to_utc < from_utc {
        return Ok(cfg);
    }
    let cal = HistoricalGapCalendar::from_venue_calendar_config(&symbol, &cfg);
    cal.validate_date_range(from_utc.date_naive(), to_utc.date_naive())
        .map_err(|e| {
            format!(
                "explicit venue calendar config '{}' does not cover instrument '{}' and range {}..={}: {e}",
                raw_path,
                symbol,
                from_utc.date_naive(),
                to_utc.date_naive()
            )
        })?;
    Ok(cfg)
}

/// Executes a paginated Exness H1 backfill against any [`ExnessCandleSource`] (live HTTP
/// client or offline synthetic test fixture) with per-page atomic SQLite persistence and
/// crash-resume checkpointing. `provider_condition` is the instrument's `getInstrumentCondition`
/// payload; `point_digits`, `category`, `base_currency`, and `quote_currency` are mandatory.
#[allow(clippy::too_many_arguments)]
pub fn run_backfill_with_source(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
    params: &BackfillProviderBarsParams,
    source: &dyn ExnessCandleSource,
    origin_class: DataOriginClass,
    account_id_masked: &str,
    provider_condition: &serde_json::Value,
) -> Result<JobRunOutput, JobExecutionError> {
    if params.calendar_config_path.is_some() {
        let cfg = match load_and_validate_explicit_exness_calendar(params) {
            Ok(cfg) => cfg,
            Err(msg) => return Err(classify_failure(msg)),
        };
        return run_backfill_with_source_impl(
            job,
            store,
            clock,
            params,
            source,
            origin_class,
            account_id_masked,
            provider_condition,
            Some(&cfg),
            None,
        );
    }
    let lookup = match load_default_exness_calendar_config() {
        Ok(lookup) => lookup,
        Err(msg) => return Err(classify_failure(msg)),
    };
    match lookup {
        DefaultExnessCalendar::Found(cfg) => run_backfill_with_source_impl(
            job,
            store,
            clock,
            params,
            source,
            origin_class,
            account_id_masked,
            provider_condition,
            Some(&cfg),
            None,
        ),
        DefaultExnessCalendar::NotFound(missing) => run_backfill_with_source_impl(
            job,
            store,
            clock,
            params,
            source,
            origin_class,
            account_id_masked,
            provider_condition,
            None,
            Some(&missing),
        ),
    }
}

/// Same as [`run_backfill_with_source`], with an explicit per-instrument venue calendar config
/// (`K-25`, P0A-17 B9).
#[allow(clippy::too_many_arguments)]
pub fn run_backfill_with_source_and_calendar(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
    params: &BackfillProviderBarsParams,
    source: &dyn ExnessCandleSource,
    origin_class: DataOriginClass,
    account_id_masked: &str,
    provider_condition: &serde_json::Value,
    calendar_cfg: Option<&VenueHolidayConfig>,
) -> Result<JobRunOutput, JobExecutionError> {
    if params.calendar_config_path.is_some() {
        let cfg = match load_and_validate_explicit_exness_calendar(params) {
            Ok(cfg) => cfg,
            Err(msg) => return Err(classify_failure(msg)),
        };
        return run_backfill_with_source_impl(
            job,
            store,
            clock,
            params,
            source,
            origin_class,
            account_id_masked,
            provider_condition,
            Some(&cfg),
            None,
        );
    }
    run_backfill_with_source_impl(
        job,
        store,
        clock,
        params,
        source,
        origin_class,
        account_id_masked,
        provider_condition,
        calendar_cfg,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_backfill_with_source_impl(
    job: &JobContract,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
    params: &BackfillProviderBarsParams,
    source: &dyn ExnessCandleSource,
    origin_class: DataOriginClass,
    account_id_masked: &str,
    provider_condition: &serde_json::Value,
    calendar_cfg: Option<&VenueHolidayConfig>,
    calendar_missing: Option<&MissingExnessCalendar>,
) -> Result<JobRunOutput, JobExecutionError> {
    let mut rt = JobRuntime {
        job,
        store,
        clock,
        last_heartbeat_written: job.last_heartbeat_at.unwrap_or_else(|| clock.now()),
        stop: None,
    };
    match run_backfill_with_source_inner(
        &mut rt,
        params,
        source,
        origin_class,
        account_id_masked,
        provider_condition,
        calendar_cfg,
        calendar_missing,
    ) {
        Ok(out) => Ok(out),
        Err(ExecError::Interrupted(interrupt)) => Err(JobExecutionError::Interrupted(interrupt)),
        Err(ExecError::Failed(msg)) => Err(classify_failure(msg)),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_backfill_with_source_inner(
    rt: &mut JobRuntime<'_>,
    params: &BackfillProviderBarsParams,
    source: &dyn ExnessCandleSource,
    origin_class: DataOriginClass,
    account_id_masked: &str,
    provider_condition: &serde_json::Value,
    calendar_cfg: Option<&VenueHolidayConfig>,
    calendar_missing: Option<&MissingExnessCalendar>,
) -> Result<JobRunOutput, ExecError> {
    if !params.provider.trim().eq_ignore_ascii_case("exness") {
        return Err(ExecError::Failed(format!(
            "unsupported backfill provider '{}' for exness source; supported: exness, binance",
            params.provider
        )));
    }
    let timeframe = params.timeframe.trim().to_ascii_uppercase();
    let step_dur = step_duration_for_timeframe(&timeframe)?;
    let from_utc = utc_from_text(&params.from)?;
    let to_utc = utc_from_text(&params.to)?;
    if to_utc < from_utc {
        return Err(ExecError::Failed(format!(
            "invalid backfill range: to ({to_utc}) < from ({from_utc})"
        )));
    }
    let count_per_page = params.count_per_page.clamp(1, 1000);
    let registration = exness_registration_from_condition(&params.instrument, provider_condition)?;
    let symbol = registration.listing.symbol.as_str().to_string();
    // P0A-22 (P0A-16-F2): non-crypto backfill must never proceed without a venue calendar.
    // Checked after market class is known and before any candle request or persistence.
    let venue_calendar_cfg: Option<&VenueHolidayConfig> = match registration.instrument.market_class
    {
        MarketClass::Crypto => None,
        _ => match calendar_cfg {
            Some(cfg) => Some(cfg),
            None => {
                let msg = match calendar_missing {
                        Some(missing) => missing.error_message(&symbol),
                        None => format!(
                            "missing required venue calendar config for forex instrument '{symbol}' (no calendar config provided)"
                        ),
                    };
                return Err(ExecError::Failed(msg));
            }
        },
    };
    let historical_calendar: Option<HistoricalGapCalendar> = venue_calendar_cfg
        .map(|cfg| HistoricalGapCalendar::from_venue_calendar_config(&symbol, cfg));
    // K-47 (P0A-23): reject unregistered pairs or dates outside calendar validity before
    // conditions setup, checkpointing, or any candle request.
    if let Some(ref cal) = historical_calendar {
        cal.validate_date_range(from_utc.date_naive(), to_utc.date_naive())?;
    }
    let conditions = ExnessBarConditions::from_provider_condition_with_calendar(
        &registration,
        provider_condition,
        historical_calendar.as_ref(),
    )?;
    let data_dir = rt.store.require_data_dir()?.to_path_buf();
    let run_id = format!("backfill-{}", rt.job.job_id.as_str());
    let started_at = rt.clock.now();
    let wall_start = Instant::now();

    // P0A-17 B7 (P0A-03-F4): Exness crypto backfill persists the instrument's provider
    // venue calendar (without forex holiday overlay) BEFORE fetching page 1.
    let mut crypto_calendar_id: Option<String> = None;
    if registration.instrument.market_class == MarketClass::Crypto {
        let ts_val = provider_condition.get("trade_sessions").ok_or_else(|| {
            ExecError::Failed(format!(
                "Exness crypto backfill for '{symbol}' requires 'trade_sessions' in provider_condition (fail-closed)"
            ))
        })?;
        let cal = parse_exness_trade_sessions_to_calendar(
            &symbol,
            ts_val,
            started_at,
            crate::recorder_runner::CALENDAR_PROJECTION_HORIZON_DAYS,
            None,
        )
        .map_err(|e| {
            ExecError::Failed(format!(
                "Exness crypto backfill for '{symbol}' failed to parse trade_sessions calendar: {e}"
            ))
        })?;
        let existing_cals = rt.store.load_venue_calendars()?;
        if let Some(existing) = existing_cals
            .iter()
            .find(|c| c.calendar_id == cal.calendar_id)
        {
            if existing != &cal {
                return Err(ExecError::Failed(format!(
                    "conflicting venue calendar already stored with id '{}' for '{symbol}'",
                    cal.calendar_id
                )));
            }
        } else {
            rt.store.persist_venue_calendar(&cal)?;
        }
        crypto_calendar_id = Some(cal.calendar_id);
    }

    // Load prior checkpoint if resuming after crash / retry on the same job_id.
    let existing_cp = rt.store.load_backfill_checkpoint(&rt.job.job_id)?;
    let resumed_from_checkpoint = existing_cp.is_some();
    let mut cursor_utc = existing_cp
        .as_ref()
        .map(|c| c.next_cursor_utc)
        .unwrap_or(from_utc);
    let mut last_valid_ts = existing_cp.as_ref().and_then(|c| c.last_bar_utc);
    let mut pages_fetched = existing_cp.as_ref().map(|c| c.pages_fetched).unwrap_or(0);
    let mut requests_made = existing_cp.as_ref().map(|c| c.requests_made).unwrap_or(0);
    let mut rate_limit_429_count = existing_cp
        .as_ref()
        .map(|c| c.rate_limit_429_count)
        .unwrap_or(0);
    let mut bars_inserted_total = existing_cp.as_ref().map(|c| c.bars_inserted).unwrap_or(0);
    let mut quarantine_total = existing_cp
        .as_ref()
        .map(|c| c.quarantine_count)
        .unwrap_or(0);
    let mut weekday_gap_total = existing_cp
        .as_ref()
        .map(|c| c.weekday_gap_count)
        .unwrap_or(0);
    let mut weekend_gap_total = existing_cp
        .as_ref()
        .map(|c| c.weekend_gap_count)
        .unwrap_or(0);

    let mut seen_timestamps: HashSet<DateTime<Utc>> = HashSet::new();
    if let Some(prev) = last_valid_ts {
        seen_timestamps.insert(prev);
    }
    let mut quarantine_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    let mut duplicate_ignored_total = 0usize;
    let mut incomplete_skipped_total = 0u64;
    let grid = step_dur.min(Duration::hours(1));
    let first_expected = first_expected_bar_start(from_utc, grid);

    let mut last_response_at = started_at;
    let mut corrected_total = 0usize;

    while cursor_utc <= to_utc {
        rt.checkpoint()?;
        let cursor_iso = cursor_utc.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let page = source
            .fetch_candles_page(&symbol, &timeframe, &cursor_iso, count_per_page)
            .map_err(|e| ExecError::Failed(e.to_string()))?;
        requests_made += page.requests_made;
        rate_limit_429_count += page.rate_limit_429_count;
        pages_fetched += 1;

        // Filter raw candles strictly to `<= to_utc` while keeping original payload hash
        // in `RawArtifact`.
        let mut filtered_json = page.json.clone();
        let mut hit_upper_bound = false;
        if let Some(arr) = filtered_json
            .get_mut("candles")
            .and_then(|v| v.as_array_mut())
        {
            let before = arr.len();
            arr.retain(|item| {
                item.get("time")
                    .and_then(|v| v.as_str())
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.with_timezone(&Utc) <= to_utc)
                    .unwrap_or(true)
            });
            if arr.len() < before {
                hit_upper_bound = true;
            }
        }

        let prev_last = last_valid_ts;
        let received_at = rt.clock.now();
        last_response_at = received_at;
        let locator_masked = mask_locator_account_ids(&page.path_and_query);
        // Mandatory order (P0A-11 Bab 4 #3): persist & fsync raw payload file BEFORE normalizing
        // or committing to SQLite. A file write failure aborts before normalization/commit.
        let raw_payload =
            write_raw_payload_file(&data_dir, "exness", &page.raw_bytes, received_at)?;

        let norm = normalize_and_validate_exness_page(
            &registration,
            &conditions,
            &timeframe,
            &locator_masked,
            &page.raw_bytes,
            &filtered_json,
            origin_class,
            received_at,
            &mut seen_timestamps,
            &mut last_valid_ts,
        )?;

        for q in &norm.quarantine {
            *quarantine_by_reason
                .entry(q.reason.as_str().to_string())
                .or_insert(0) += 1;
        }

        // Advance past every closed candle received, valid or quarantined. Without progress the
        // cursor stays put, so a retry asks for the same range again.
        let next_cursor = norm
            .last_closed_timestamp
            .map_or(cursor_utc, |ts| cursor_utc.max(ts + step_dur));
        incomplete_skipped_total += norm.incomplete_bars_skipped as u64;
        if prev_last.is_none() {
            if let Some(first_valid) = norm.bars.first().and_then(|b| b.timestamps.valid_from) {
                weekday_gap_total += u64::from(has_unexplained_missing_bars_with_schedule(
                    first_expected,
                    first_valid,
                    step_dur,
                    conditions.gap_schedule.as_ref(),
                ));
            }
        }

        quarantine_total += norm.quarantine.len() as u64;
        weekday_gap_total += norm.weekday_gap_count as u64;
        weekend_gap_total += norm.weekend_or_holiday_gap_count as u64;

        let cp = BackfillCheckpoint {
            job_id: rt.job.job_id.clone(),
            provider: "exness".to_string(),
            instrument: symbol.clone(),
            timeframe: timeframe.clone(),
            next_cursor_utc: next_cursor,
            last_bar_utc: last_valid_ts,
            pages_fetched,
            requests_made,
            rate_limit_429_count,
            bars_inserted: bars_inserted_total + norm.bars.len() as u64,
            quarantine_count: quarantine_total,
            weekday_gap_count: weekday_gap_total,
            weekend_gap_count: weekend_gap_total,
            updated_at: received_at,
        };

        let request_context_json = serde_json::to_string(&serde_json::json!({
            "from_utc": utc_to_text(&from_utc),
            "to_utc": utc_to_text(&to_utc),
            "cursor_utc": utc_to_text(&cursor_utc),
            "count_per_page": count_per_page,
            "provider_condition": provider_condition,
            "historical_calendar": historical_calendar,
        }))?;
        let raw_page = RawPayloadPageRecord {
            job_id: rt.job.job_id.clone(),
            page_seq: pages_fetched,
            provider: "exness".to_string(),
            source_kind: "rest_candles".to_string(),
            instrument: symbol.clone(),
            timeframe: timeframe.clone(),
            origin_class,
            payload_sha256: raw_payload.payload_sha256.clone(),
            locator_masked,
            received_at,
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            request_context_json,
        };

        let persist = rt.store.persist_intraday_page_with_raw(
            &run_id,
            EXNESS_PIPELINE_VERSION,
            origin_class,
            started_at,
            &norm.artifact,
            &registration,
            &timeframe,
            &bars_for_storage(&norm.bars),
            &norm.quarantine,
            Some(&cp),
            Some((&raw_payload, &raw_page)),
        )?;
        bars_inserted_total += persist.observations_inserted as u64;
        duplicate_ignored_total += persist.observations_duplicate_ignored;
        corrected_total += persist.observations_corrected;

        if hit_upper_bound || norm.incomplete_bars_skipped > 0 || next_cursor <= cursor_utc {
            break;
        }
        cursor_utc = next_cursor;
    }

    // Bars that should exist between the last valid bar and the end of the requested range.
    let tail_start = last_valid_ts.map_or(first_expected, |ts| ts + step_dur);
    let tail_end = last_expected_bar_start(to_utc, last_response_at, step_dur, grid) + grid;
    let trailing_gap = has_unexplained_missing_bars_with_schedule(
        tail_start,
        tail_end,
        step_dur,
        conditions.gap_schedule.as_ref(),
    );
    weekday_gap_total += u64::from(trailing_gap);
    if last_valid_ts.is_none() && trailing_gap {
        return Err(ExecError::Failed(format!(
            "exness backfill stored no valid bar for {symbol} {timeframe} {}..{} (quarantined={quarantine_total}, pages={pages_fetched})",
            params.from, params.to
        )));
    }
    let coverage_status = coverage_status(weekday_gap_total);

    let summary =
        rt.store
            .intraday_bars_summary(&registration.listing.listing_id, &symbol, &timeframe)?;
    let duration_secs = wall_start.elapsed().as_secs_f64();
    let cond_category = provider_condition.get("category").and_then(|v| v.as_str());
    let cond_calc_mode = provider_condition.get("calc_mode").and_then(|v| v.as_str());
    let cond_trade_mode = provider_condition
        .get("trade_mode")
        .and_then(|v| v.as_str());
    let cond_trade_sessions = provider_condition
        .get("trade_sessions")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let cond_sessions_entries = cond_trade_sessions.as_array().map(|a| a.len()).unwrap_or(0);
    let cond_sessions_enabled = cond_trade_sessions
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    s.get("trade_mode")
                        .and_then(|v| v.as_str())
                        .map(|m| m.eq_ignore_ascii_case("enabled"))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0);

    let (venue_calendar_version, venue_calendar_sha256) = venue_calendar_cfg
        .map(|cfg| (cfg.version.clone(), cfg.sha256.clone()))
        .unwrap_or_else(|| ("not_applicable".to_string(), "not_applicable".to_string()));
    let output_json = serde_json::to_string_pretty(&serde_json::json!({
        "provider": "exness",
        "account_id_masked": account_id_masked,
        "instrument": symbol,
        "listing_id": registration.listing.listing_id.as_str(),
        "timeframe": timeframe,
        "from_utc": utc_to_text(&from_utc),
        "to_utc": utc_to_text(&to_utc),
        "resumed_from_checkpoint": resumed_from_checkpoint,
        "pages_fetched": pages_fetched,
        "requests_made": requests_made,
        "rate_limit_429_count": rate_limit_429_count,
        "duration_seconds": (duration_secs * 100.0).round() / 100.0,
        "observations_inserted_this_job": bars_inserted_total,
        "observations_duplicate_ignored": duplicate_ignored_total,
        "observations_corrected": corrected_total,
        "quarantine_total": quarantine_total,
        "quarantine_by_reason": quarantine_by_reason,
        "coverage_status": coverage_status,
        "trailing_gap": trailing_gap,
        "incomplete_bars_skipped_total": incomplete_skipped_total,
        "weekday_gap_count": weekday_gap_total,
        "weekend_or_holiday_gap_count": weekend_gap_total,
        "provider_category": cond_category,
        "provider_calc_mode": cond_calc_mode,
        "provider_trade_mode": cond_trade_mode,
        "trade_sessions_entries": cond_sessions_entries,
        "trade_sessions_enabled_entries": cond_sessions_enabled,
        "provider_trade_sessions": cond_trade_sessions,
        "venue_calendar_version": venue_calendar_version,
        "venue_calendar_sha256": venue_calendar_sha256,
        "venue_calendar_persisted": crypto_calendar_id,
        "storage_summary": summary,
    }))?;

    let retry_stats = source.retry_stats();
    let findings = vec![
        format!("provider=exness instrument={symbol} timeframe={timeframe}"),
        format!(
            "provider_category={} calc_mode={} trade_mode={} trade_sessions_entries={} trade_sessions_enabled_entries={}",
            cond_category.unwrap_or("none"),
            cond_calc_mode.unwrap_or("none"),
            cond_trade_mode.unwrap_or("none"),
            cond_sessions_entries,
            cond_sessions_enabled
        ),
        format!("paired_h1_bars_total={}", summary.paired_timestamps_total),
        format!("observation_rows_total={}", summary.observation_rows_total),
        format!(
            "first_bar_utc={}",
            summary.first_bar_utc.as_deref().unwrap_or("none")
        ),
        format!(
            "last_bar_utc={}",
            summary.last_bar_utc.as_deref().unwrap_or("none")
        ),
        format!("quarantine_total={quarantine_total}"),
        format!("coverage_status={coverage_status} trailing_gap={trailing_gap}"),
        format!("incomplete_bars_skipped_total={incomplete_skipped_total}"),
        format!("weekday_gap_count={weekday_gap_total}"),
        format!("weekend_or_holiday_gap_count={weekend_gap_total}"),
        format!(
            "spread_close_{}_median={:?} p90={:?} p99={:?} max={:?}",
            summary.spread_close.unit,
            summary.spread_close.median,
            summary.spread_close.p90,
            summary.spread_close.p99,
            summary.spread_close.max
        ),
        format!(
            "requests_made={requests_made} rate_limit_429_count={rate_limit_429_count} body_read_retries={} http_5xx_retries={} auth_1001_retries={} transport_retries={}",
            retry_stats.body_read_retries,
            retry_stats.http_5xx_retries,
            retry_stats.auth_1001_retries,
            retry_stats.transport_retries
        ),
        format!("venue_calendar_version={venue_calendar_version}"),
        format!("venue_calendar_sha256={venue_calendar_sha256}"),
        format!(
            "canonical_digest_sha256={}",
            summary.canonical_digest_sha256
        ),
    ];
    let supporting_evidence = vec![
        format!(
            "canonical_digest:sha256:{}",
            summary.canonical_digest_sha256
        ),
        format!("listing_id:{}", registration.listing.listing_id),
        format!("pages_fetched:{pages_fetched}"),
    ];
    let opposing_evidence = vec![
        "demo_feed_unverified_vs_real: Exness demo H1 feed parity with live account is unverified"
            .to_string(),
        "historical_swap_absent_from_candles: swap costs are estimated via OD-22 stress band"
            .to_string(),
    ];
    let limitations = vec![
        "license=research_personal_no_redistribution (owner decision 2026-12-20; Exness ToS confirmation required before P2 distribution)".to_string(),
        "Sunday session H1 bars preserved as-is; D1 aggregation owned by B-11".to_string(),
        "historical gaps are classified per instrument on each missing bar's date via the versioned venue calendar (K-25); unlisted instruments and unverified past holidays remain GAP".to_string(),
    ];
    let source_refs = vec![format!(
        "provider:exness:account:{account_id_masked}:instrument:{symbol}:tf:{timeframe}"
    )];
    let report = build_report(
        rt.job,
        rt.clock,
        to_utc,
        findings,
        supporting_evidence,
        opposing_evidence,
        limitations,
        source_refs,
    )?;
    Ok(output_for(report, output_json))
}

fn run_backfill_provider_bars(
    rt: &mut JobRuntime<'_>,
    params: BackfillProviderBarsParams,
) -> Result<JobRunOutput, ExecError> {
    let provider = params.provider.trim().to_ascii_lowercase();
    if provider == "binance" {
        if params.calendar_config_path.is_some() {
            return Err(ExecError::Failed(
                "calendar_config_path is only supported for provider 'exness'; provider 'binance' does not use a venue calendar".to_string(),
            ));
        }
        return binance_job::run_binance_backfill_live(rt, &params);
    }
    if provider != "exness" {
        return Err(ExecError::Failed(format!(
            "unsupported backfill provider '{}'; supported: exness, binance",
            params.provider
        )));
    }
    // P0A-26: an explicit calendar path must fail permanently before any credentials or
    // network request (no fallback to the default calendar).
    let explicit_calendar = match params.calendar_config_path.as_deref() {
        Some(_) => {
            Some(load_and_validate_explicit_exness_calendar(&params).map_err(ExecError::Failed)?)
        }
        None => None,
    };
    let creds =
        crate::exness_credentials::load_exness_demo_credentials().map_err(ExecError::Failed)?;
    let account_masked = creds.masked_account_id();
    let mut client =
        ExnessBlockingClient::new(creds).map_err(|e| ExecError::Failed(e.to_string()))?;
    client
        .discover_access_point()
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    // Fail-closed demo guard before any market data request.
    client
        .verify_demo_account()
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    client
        .get_and_apply_limits()
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    let condition = client
        .get_instrument_condition(&params.instrument.trim().to_ascii_uppercase())
        .map_err(|e| ExecError::Failed(e.to_string()))?;
    if condition.get("category").is_none() {
        return Err(ExecError::Failed(format!(
            "provider condition for '{}' has no category (fail-closed)",
            params.instrument
        )));
    }

    if let Some(cfg) = explicit_calendar.as_ref() {
        return run_backfill_with_source_inner(
            rt,
            &params,
            &client,
            DataOriginClass::ReconstructedHistorical,
            &account_masked,
            &condition,
            Some(cfg),
            None,
        );
    }

    let calendar_lookup = load_default_exness_calendar_config().map_err(ExecError::Failed)?;
    match calendar_lookup {
        DefaultExnessCalendar::Found(cfg) => run_backfill_with_source_inner(
            rt,
            &params,
            &client,
            DataOriginClass::ReconstructedHistorical,
            &account_masked,
            &condition,
            Some(&cfg),
            None,
        ),
        DefaultExnessCalendar::NotFound(missing) => run_backfill_with_source_inner(
            rt,
            &params,
            &client,
            DataOriginClass::ReconstructedHistorical,
            &account_masked,
            &condition,
            None,
            Some(&missing),
        ),
    }
}

/// Records the result of a job execution in storage. Used by both the CLI and the daemon.
pub fn finish_job_result(
    store: &mut SqliteMarketStore,
    job: &JobContract,
    result: Result<JobRunOutput, JobExecutionError>,
    clock: &dyn Clock,
) -> Result<FinishOutcome, String> {
    let now = clock.now();
    let attempt_number = job.attempt_count;
    if result.is_err() && job.job_type == JobType::RunEwmacStrategy {
        store.clear_staged_strategy_commit(&job.job_id, attempt_number);
    }
    let outcome = match result {
        Ok(output) if job.job_type == JobType::RunEwmacStrategy => {
            ewmac_job::commit_ewmac_job_output(store, job, attempt_number, &output, now)
        }
        Ok(output) => store.finish_attempt(
            &job.job_id,
            attempt_number,
            aiges_domain::AttemptOutcome::Succeeded,
            None,
            None,
            Some(output.result_ref),
            Some(&output.report),
            now,
        ),
        Err(JobExecutionError::Interrupted(JobInterrupt::Cancelled)) => store.finish_attempt(
            &job.job_id,
            attempt_number,
            aiges_domain::AttemptOutcome::Cancelled,
            None,
            Some("cancelled cooperatively".to_string()),
            None,
            None,
            now,
        ),
        Err(JobExecutionError::Interrupted(JobInterrupt::TimedOut)) => store.finish_attempt(
            &job.job_id,
            attempt_number,
            aiges_domain::AttemptOutcome::TimedOut,
            None,
            Some("job timed out at checkpoint".to_string()),
            None,
            None,
            now,
        ),
        Err(JobExecutionError::Interrupted(JobInterrupt::EngineStopping)) => store.finish_attempt(
            &job.job_id,
            attempt_number,
            aiges_domain::AttemptOutcome::FailedTransient,
            Some(ErrorClass::Transient),
            Some("interrupted at checkpoint because the engine is stopping".to_string()),
            None,
            None,
            now,
        ),
        Err(JobExecutionError::Failed { class, message }) => match class {
            ErrorClass::Transient => store.finish_attempt(
                &job.job_id,
                attempt_number,
                aiges_domain::AttemptOutcome::FailedTransient,
                Some(ErrorClass::Transient),
                Some(message),
                None,
                None,
                now,
            ),
            ErrorClass::Permanent => store.finish_attempt(
                &job.job_id,
                attempt_number,
                aiges_domain::AttemptOutcome::FailedPermanent,
                Some(ErrorClass::Permanent),
                Some(message),
                None,
                None,
                now,
            ),
            ErrorClass::Panic => {
                let panic_report = build_report(
                    job,
                    clock,
                    now,
                    vec![
                        "outcome=FAILED_PERMANENT".to_string(),
                        "error_class=PANIC".to_string(),
                        format!("panic_message={message}"),
                    ],
                    vec![format!("job_id={}", job.job_id)],
                    vec![
                        "job panicked inside isolated worker boundary; daemon remained alive"
                            .to_string(),
                    ],
                    vec![
                        "attempt aborted by panic; no partial results committed as success"
                            .to_string(),
                    ],
                    vec![format!("job:{}", job.job_id)],
                )
                .map_err(|e| format!("failed to build panic report: {e:?}"))?;
                store.finish_attempt(
                    &job.job_id,
                    attempt_number,
                    aiges_domain::AttemptOutcome::FailedPermanent,
                    Some(ErrorClass::Panic),
                    Some(message),
                    Some(panic_report.report_id.clone()),
                    Some(&panic_report),
                    now,
                )
            }
        },
    };
    outcome.map_err(|e| e.to_string())
}

/// Reserved prefix for one-shot CLI job idempotency keys (`P0B-11-A4`, batch `P0B-13`).
/// Shared by `cli_idempotency_key`, `recover_interrupted_cli_research_jobs`, and `submit-job`
/// rejection.
pub const CLI_IDEMPOTENCY_KEY_PREFIX: &str = "cli-";

static NEXT_CLI_JOB: AtomicU64 = AtomicU64::new(0);

fn cli_idempotency_key(job_type: JobType, clock: &dyn Clock) -> String {
    let seq = NEXT_CLI_JOB.fetch_add(1, Ordering::SeqCst);
    format!(
        "{CLI_IDEMPOTENCY_KEY_PREFIX}{}-{}-{}-{}",
        job_type.as_str(),
        clock.now().timestamp_micros(),
        std::process::id(),
        seq
    )
}

/// Derives `scope.market` and `scope.instruments` from job type and payload without network
/// calls (`AUD-P0-WORKER-21`, batch `P0B-11`).
///
/// Frozen legacy `scope.market` forex classifier for `job-contract-v2` (K-24, P0A-17 A6).
///
/// Kept byte-for-byte compatible with the pre-P0A-17 `exness_forex_registration` check so
/// `scope.market` and `payload_hash_sha256` never shift for any existing job symbol.
/// Actual instrument registration still enforces strict ISO 4217 validation in `aiges-data`.
const LEGACY_SCOPE_METAL_CODES: &[&str] = &["XAU", "XAG", "XPT", "XPD"];
const LEGACY_SCOPE_NON_FIAT_CODES: &[&str] = &[
    "BTC", "ETH", "XRP", "SOL", "ADA", "DOGE", "LTC", "BCH", "DOT", "AVAX", "LINK", "MATIC",
    "SHIB", "TRX", "XLM", "ATOM", "UNI", "AAVE", "FIL", "NEAR", "APT", "ARB", "OP", "SUI", "PEPE",
    "WIF", "BNB", "TON", "ETC", "XMR", "ALGO", "ICP", "INJ", "SEI", "TIA", "ORDI", "EOS", "NEO",
    "DASH", "ZEC", "USDT", "USDC",
];

fn is_legacy_exness_forex_scope(symbol: &str) -> bool {
    let norm = symbol.trim().to_ascii_uppercase();
    if norm.len() != 6 || !norm.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let base = &norm[0..3];
    let quote = &norm[3..6];
    ![base, quote]
        .iter()
        .any(|c| LEGACY_SCOPE_NON_FIAT_CODES.contains(c) || LEGACY_SCOPE_METAL_CODES.contains(c))
}

/// Rules:
/// - BEI jobs (`IngestBei`, `VerifyReproducibility`): `market = "idx_equity"`, `instruments = []`.
/// - Research jobs (`RunResearchBaseline`, `RunSaksiShadow`): `market = "idx_equity"`, `instruments = ["*"]`.
/// - `BackfillProviderBars`: `instruments = [params.instrument]`, and `market`:
///   - provider `"binance"` -> `"crypto"`;
///   - provider `"exness"`: frozen legacy forex scope check succeeds -> `"forex"`,
///     else `classify_instrument(instrument, None) == CryptoCfd` -> `"crypto"`,
///     else `"unclassified"`;
///   - any other provider -> `"unclassified"`.
pub fn derive_job_scope_market_and_instruments(
    job_type: JobType,
    payload: &serde_json::Value,
) -> Result<(String, Vec<String>), String> {
    match job_type {
        JobType::IngestBei | JobType::VerifyReproducibility => {
            Ok(("idx_equity".to_string(), vec![]))
        }
        JobType::RunResearchBaseline | JobType::RunSaksiShadow => {
            Ok(("idx_equity".to_string(), vec!["*".to_string()]))
        }
        JobType::RunEwmacStrategy => {
            let _params: RunEwmacStrategyParams = serde_json::from_value(payload.clone())
                .map_err(|e| format!("invalid run_ewmac_strategy payload: {e}"))?;
            Ok(("forex".to_string(), vec!["*".to_string()]))
        }
        JobType::BackfillProviderBars => {
            let params: BackfillProviderBarsParams = serde_json::from_value(payload.clone())
                .map_err(|e| format!("invalid backfill_provider_bars payload: {e}"))?;
            let provider = params.provider.trim();
            let market = if provider.eq_ignore_ascii_case("binance") {
                "crypto"
            } else if provider.eq_ignore_ascii_case("exness") {
                if is_legacy_exness_forex_scope(&params.instrument) {
                    "forex"
                } else if classify_instrument(&params.instrument, None)
                    == InstrumentAssetClass::CryptoCfd
                {
                    "crypto"
                } else {
                    "unclassified"
                }
            } else {
                "unclassified"
            };
            Ok((market.to_string(), vec![params.instrument]))
        }
    }
}

/// Reads `market_class` from the job's Market Profile TOML config for research job admission
/// (`FR-BOT-04`, batch `P0B-11`). Fails closed on missing or invalid config.
pub fn resolve_research_market_class(
    job_type: JobType,
    payload: &serde_json::Value,
) -> Result<MarketClass, String> {
    if job_type == JobType::RunEwmacStrategy {
        return Ok(MarketClass::Forex);
    }
    let config_path = match job_type {
        JobType::RunResearchBaseline => {
            let params: RunResearchBaselineParams = serde_json::from_value(payload.clone())
                .map_err(|e| format!("invalid run_research_baseline payload: {e}"))?;
            params.market_profile_config
        }
        JobType::RunSaksiShadow => {
            let params: RunSaksiShadowParams = serde_json::from_value(payload.clone())
                .map_err(|e| format!("invalid run_saksi_shadow payload: {e}"))?;
            params.market_profile_config
        }
        other => {
            return Err(format!(
                "job_type '{}' is not a research job",
                other.as_str()
            ));
        }
    };
    let spec = load_market_profile_spec(std::path::Path::new(&config_path))
        .map_err(|e| format!("failed to load market profile config '{config_path}': {e}"))?;
    Ok(spec.market_class)
}

fn cli_scope(
    job_type: JobType,
    market: String,
    instruments: Vec<String>,
    team: String,
) -> aiges_domain::JobScope {
    let role = match job_type {
        JobType::IngestBei => "ingest-bei",
        JobType::VerifyReproducibility => "verify-reproducibility",
        JobType::RunResearchBaseline => "research-baseline",
        JobType::RunEwmacStrategy => "run-ewmac",
        JobType::RunSaksiShadow => "saksi-shadow",
        JobType::BackfillProviderBars => "backfill-provider-bars",
    };
    aiges_domain::JobScope {
        market,
        instruments,
        team,
        role: role.to_string(),
        priority: 0,
        priority_reason: "one-shot CLI invocation requested by owner".to_string(),
        requester: "cli:owner".to_string(),
    }
}

#[derive(Debug, Clone)]
pub struct CliJobOutcome {
    pub output_json: String,
    pub job: JobContract,
    pub report: ReportContract,
}

fn claim_and_execute_cli_job(
    job_id: &aiges_domain::JobId,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
) -> Result<CliJobOutcome, String> {
    let Some(claimed) = store
        .claim_job(job_id, clock.now())
        .map_err(|e| e.to_string())?
    else {
        return Err(format!("job '{job_id}' could not be claimed"));
    };
    let result = execute_job(&claimed, store, clock);
    let finish = finish_job_result(store, &claimed, result.clone(), clock)?;
    if finish != FinishOutcome::Recorded {
        return Err(format!(
            "job '{job_id}' result was ignored because the job was already terminal"
        ));
    }
    let job = store
        .get_job(job_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("job '{job_id}' disappeared after execution"))?;
    match result {
        Ok(output) => {
            if job.status != aiges_domain::JobStatus::Succeeded {
                return Err(job.error_message.unwrap_or_else(|| {
                    format!(
                        "job '{}' did not succeed (status {})",
                        job.job_id,
                        job.status.as_str()
                    )
                }));
            }
            Ok(CliJobOutcome {
                output_json: output.output_json,
                report: output.report,
                job,
            })
        }
        Err(JobExecutionError::Interrupted(JobInterrupt::Cancelled)) => {
            Err("job cancelled cooperatively".to_string())
        }
        Err(JobExecutionError::Interrupted(JobInterrupt::TimedOut)) => {
            Err("job timed out at checkpoint".to_string())
        }
        Err(JobExecutionError::Interrupted(JobInterrupt::EngineStopping)) => {
            Err("job interrupted because the engine is stopping".to_string())
        }
        Err(JobExecutionError::Failed { message, .. }) => Err(message),
    }
}

/// Runs one one-shot non-research CLI job through the same job runner used by the daemon.
/// Research job types are rejected by `store.submit_job` and must go through
/// [`run_cli_research_job`].
pub fn run_cli_job(
    job_type: JobType,
    payload: serde_json::Value,
    input_refs: Vec<String>,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
) -> Result<CliJobOutcome, String> {
    let (market, instruments) = derive_job_scope_market_and_instruments(job_type, &payload)?;
    let new_job = NewJob {
        job_type,
        scope: cli_scope(job_type, market, instruments, "research".to_string()),
        input_refs,
        idempotency_key: cli_idempotency_key(job_type, clock),
        payload,
        scheduled_at: None,
        deadline: None,
        timeout_seconds: DEFAULT_JOB_TIMEOUT_SECONDS,
        max_attempts: 1,
    };
    let submitted = store
        .submit_job(&new_job, clock.now())
        .map_err(|e| e.to_string())?;
    claim_and_execute_cli_job(&submitted.job.job_id, store, clock)
}

/// Recovers interrupted jobs before a one-shot CLI research command submits a new job
/// (`P0B-11-A1`). Must ONLY be called after the caller holds
/// [`crate::instance_lock::InstanceLock`] for the database's data directory:
/// 1. Recovers any leftover `RUNNING` jobs from an earlier crashed process.
/// 2. Cancels leftover `QUEUED` jobs whose `idempotency_key` starts with `"cli-"` (never touching
///    operator `submit-job` queued jobs).
pub fn recover_interrupted_cli_research_jobs(
    store: &mut SqliteMarketStore,
    now: DateTime<Utc>,
) -> Result<(), String> {
    store
        .recover_interrupted_running_jobs(now)
        .map_err(|e| e.to_string())?;
    store
        .cancel_queued_jobs_with_key_prefix(CLI_IDEMPOTENCY_KEY_PREFIX, now)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Runs one one-shot research CLI job (`RunResearchBaseline`, `RunSaksiShadow`) through the
/// team admission gate (`FR-BOT-04`, `InvocationMode::DirectUser`) and the standard job runner.
pub fn run_cli_research_job(
    job_type: JobType,
    payload: serde_json::Value,
    input_refs: Vec<String>,
    team_id: &str,
    store: &mut SqliteMarketStore,
    clock: &dyn Clock,
) -> Result<CliJobOutcome, String> {
    if job_type.required_permission().is_none() {
        return Err(format!(
            "job_type '{}' is not a research job; use run_cli_job instead",
            job_type.as_str()
        ));
    }
    let market_class = resolve_research_market_class(job_type, &payload)?;
    let (market, instruments) = derive_job_scope_market_and_instruments(job_type, &payload)?;
    let new_job = NewJob {
        job_type,
        scope: cli_scope(job_type, market, instruments, team_id.to_string()),
        input_refs,
        idempotency_key: cli_idempotency_key(job_type, clock),
        payload,
        scheduled_at: None,
        deadline: None,
        timeout_seconds: DEFAULT_JOB_TIMEOUT_SECONDS,
        max_attempts: 1,
    };
    let submitted = match store
        .submit_research_job(
            &new_job,
            team_id,
            market_class,
            resolve_research_venue(job_type),
            InvocationMode::DirectUser,
            clock.now(),
        )
        .map_err(|e| e.to_string())?
    {
        ResearchJobSubmitOutcome::Admitted(sub) => sub,
        ResearchJobSubmitOutcome::Rejected {
            reason_code,
            detail,
        } => {
            return Err(format!("job admission rejected ({reason_code}): {detail}"));
        }
    };
    claim_and_execute_cli_job(&submitted.job.job_id, store, clock)
}

/// Summary returned by [`rebuild_db_from_raw_payloads`] (`P0A-11`, ARCHITECTURE Bab 7.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildFromRawSummary {
    pub source_db: String,
    pub target_db: String,
    pub raw_dir: String,
    pub pages_replayed: usize,
    pub pages_using_copied_currency: usize,
    pub observations_inserted: usize,
    pub observations_corrected: usize,
    pub observations_duplicate_ignored: usize,
    pub quarantine_total: usize,
    pub source_db_digest_sha256: String,
    pub target_db_digest_sha256: String,
    pub digest_exact_match: bool,
}

/// The database file and the two files SQLite keeps beside it.
fn sqlite_files(db: &Path) -> [PathBuf; 3] {
    ["", "-wal", "-shm"].map(|suffix| {
        let mut path = db.as_os_str().to_os_string();
        path.push(suffix);
        PathBuf::from(path)
    })
}

/// Removes the target after `error` and returns the error, extended when removal fails.
fn cleanup_failed_target_db(target_db: &Path, error: String) -> String {
    let mut message = error;
    for file in sqlite_files(target_db) {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                message.push_str(&format!(
                    "; incomplete file '{}' could not be removed: {e}",
                    file.display()
                ));
            }
            _ => {}
        }
    }
    message
}

fn binance_archive_period_dates(
    source_kind: &str,
    cursor_utc: DateTime<Utc>,
) -> Result<(NaiveDate, NaiveDate), String> {
    match source_kind {
        "archive_monthly" => {
            let start = NaiveDate::from_ymd_opt(cursor_utc.year(), cursor_utc.month(), 1)
                .ok_or_else(|| "invalid archive_monthly cursor date".to_string())?;
            let (ny, nm) = if cursor_utc.month() == 12 {
                (cursor_utc.year() + 1, 1)
            } else {
                (cursor_utc.year(), cursor_utc.month() + 1)
            };
            let end = NaiveDate::from_ymd_opt(ny, nm, 1)
                .ok_or_else(|| "invalid archive_monthly next month date".to_string())?;
            Ok((start, end))
        }
        "archive_daily" => {
            let start = cursor_utc.date_naive();
            let end = start + Days::new(1);
            Ok((start, end))
        }
        other => Err(format!("unsupported binance archive source_kind '{other}'")),
    }
}

/// Rebuilds a brand-new SQLite database strictly from stored gzip raw payloads and the
/// append-only `raw_payload_pages` index in `source_db` with zero network calls (`P0A-11`).
///
/// - Refuses to overwrite an existing `target_db` (fail-closed).
/// - Verifies SHA-256 over the decompressed bytes of every page; any missing or corrupted file
///   aborts and names the failing `job_id`, `page_seq`, and `relative_path`.
/// - Uses each page's original `received_at` (never wall-clock time) so running-bar guards and
///   correction ordering reproduce the exact canonical digest of `source_db`.
/// - Reads `source_db` read-only: it is never created, migrated, or changed.
/// - Fails and removes `target_db` when the rebuilt bars differ from the source (digest of the
///   current bars, and the number of stored versions), e.g. when the source holds bars stored
///   before raw payloads were kept. Raw files already copied beside the target stay.
/// - Covers provider intraday bars only; other tables of the source are not rebuilt.
pub fn rebuild_db_from_raw_payloads(
    source_db: &Path,
    target_db: &Path,
    raw_dir_override: Option<&Path>,
) -> Result<RebuildFromRawSummary, String> {
    for file in sqlite_files(target_db) {
        if std::fs::symlink_metadata(&file).is_ok() {
            return Err(format!(
                "target database '{}' already exists; refusing to overwrite during rebuild",
                file.display()
            ));
        }
    }
    let source_store =
        SqliteMarketStore::open_existing_read_only(source_db).map_err(|e| e.to_string())?;
    let raw_dir = match raw_dir_override {
        Some(dir) => dir.to_path_buf(),
        None => source_store
            .require_data_dir()
            .map_err(|e| e.to_string())?
            .to_path_buf(),
    };
    let pages = source_store
        .list_raw_payload_pages()
        .map_err(|e| e.to_string())?;
    if pages.is_empty() {
        return Err(format!(
            "source database '{}' has no raw_payload_pages to rebuild from",
            source_db.display()
        ));
    }
    let source_digest = source_store
        .intraday_db_canonical_digest()
        .map_err(|e| e.to_string())?;

    let source_counts = source_store
        .intraday_db_bar_counts()
        .map_err(|e| e.to_string())?;

    // Read existing listings/canonical_instruments from source_store BEFORE closing it so
    // legacy pipeline pages without currency metadata in request_context_json can copy
    // market_class, underlying, price_currency, and settlement_currency verbatim (P0A-17 A4).
    let mut source_registrations: HashMap<(String, String), aiges_domain::InstrumentRegistration> =
        HashMap::new();
    for page in &pages {
        let listing_lookup = match page.provider.as_str() {
            "exness" => exness_listing_id(&page.instrument).ok(),
            "binance" => binance_spot_listing_id(&page.instrument).ok(),
            _ => None,
        };
        if let Some((norm_sym, listing_id)) = listing_lookup {
            let key = (page.provider.clone(), norm_sym);
            if let std::collections::hash_map::Entry::Vacant(entry) =
                source_registrations.entry(key)
            {
                if let Some(reg) = source_store
                    .load_stored_instrument_registration(&listing_id)
                    .map_err(|e| e.to_string())?
                {
                    entry.insert(reg);
                }
            }
        }
    }
    drop(source_store);

    // Claim the path: the cleanup below may only ever delete a file this run created.
    let claim_error = |e: std::io::Error| {
        format!(
            "cannot create target database '{}': {e}",
            target_db.display()
        )
    };
    if let Some(parent) = target_db.parent() {
        std::fs::create_dir_all(parent).map_err(claim_error)?;
    }
    std::fs::File::create_new(target_db).map_err(claim_error)?;
    let mut target_store = SqliteMarketStore::open(target_db)
        .map_err(|e| cleanup_failed_target_db(target_db, e.to_string()))?;
    let target_data_dir = target_store
        .require_data_dir()
        .map_err(|e| e.to_string())?
        .to_path_buf();

    let replay_res: Result<(usize, usize, usize, usize, usize), String> = (|| {
        type ReplayJobState = (HashSet<DateTime<Utc>>, Option<DateTime<Utc>>);
        let mut job_state: HashMap<String, ReplayJobState> = HashMap::new();
        let mut total_inserted = 0usize;
        let mut total_corrected = 0usize;
        let mut total_dup = 0usize;
        let mut total_quarantine = 0usize;
        let mut pages_using_copied_currency = 0usize;

        for page in &pages {
            let page_label = format!(
                "job_id='{}' page_seq={} provider='{}' path='{}'",
                page.job_id, page.page_seq, page.provider, page.relative_path
            );
            let raw_bytes =
                read_and_verify_raw_payload(&raw_dir, &page.relative_path, &page.payload_sha256)
                    .map_err(|e| format!("rebuild failed at {page_label}: {e}"))?;

            // Keep the rebuilt database directory self-contained with its own verified raw files.
            let target_raw = write_raw_payload_file(
                &target_data_dir,
                &page.provider,
                &raw_bytes,
                page.received_at,
            )
            .map_err(|e| format!("rebuild failed storing raw file at {page_label}: {e}"))?;
            let target_page_rec = RawPayloadPageRecord {
                job_id: page.job_id.clone(),
                page_seq: page.page_seq,
                provider: page.provider.clone(),
                source_kind: page.source_kind.clone(),
                instrument: page.instrument.clone(),
                timeframe: page.timeframe.clone(),
                origin_class: page.origin_class,
                payload_sha256: target_raw.payload_sha256.clone(),
                locator_masked: page.locator_masked.clone(),
                received_at: page.received_at,
                pipeline_version: page.pipeline_version.clone(),
                request_context_json: page.request_context_json.clone(),
            };

            let ctx: serde_json::Value = serde_json::from_str(&page.request_context_json)
                .map_err(|e| format!("invalid request_context_json at {page_label}: {e}"))?;
            let to_utc_str = ctx
                .get("to_utc")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("missing to_utc in context at {page_label}"))?;
            let to_utc = utc_from_text(to_utc_str)
                .map_err(|e| format!("invalid to_utc at {page_label}: {e}"))?;

            let run_id = format!("rebuild-{}", page.job_id.as_str());
            let (seen_timestamps, last_valid_ts) = job_state
                .entry(page.job_id.as_str().to_string())
                .or_insert_with(|| (HashSet::new(), None));
            let received_at = page.received_at;

            let persist = match page.provider.as_str() {
                "exness" => {
                    let provider_condition = ctx.get("provider_condition").ok_or_else(|| {
                        format!("missing provider_condition in context at {page_label}")
                    })?;
                    let is_legacy =
                        EXNESS_LEGACY_PIPELINE_VERSIONS.contains(&page.pipeline_version.as_str());
                    let registration = match exness_registration_from_condition(
                        &page.instrument,
                        provider_condition,
                    ) {
                        Ok(reg) => reg,
                        Err(err) if is_legacy => {
                            let (norm_sym, _) = exness_listing_id(&page.instrument)
                                .map_err(|e| format!("invalid symbol at {page_label}: {e}"))?;
                            let copied = source_registrations
                                .get(&("exness".to_string(), norm_sym))
                                .cloned()
                                .ok_or_else(|| {
                                    format!(
                                        "legacy Exness page at {page_label} lacks currency metadata ({err}) and no matching listing row exists in source DB"
                                    )
                                })?;
                            pages_using_copied_currency += 1;
                            copied
                        }
                        Err(err) => {
                            return Err(format!("registration failed at {page_label}: {err}"));
                        }
                    };
                    let conditions = if is_legacy {
                        ExnessBarConditions::from_legacy_provider_condition(
                            &registration,
                            provider_condition,
                        )
                    } else {
                        let historical_cal: Option<HistoricalGapCalendar> =
                            match ctx.get("historical_calendar") {
                                None | Some(serde_json::Value::Null) => None,
                                Some(val) => Some(serde_json::from_value(val.clone()).map_err(
                                    |e| {
                                        format!(
                                            "invalid historical_calendar in context at {page_label}: {e}"
                                        )
                                    },
                                )?),
                            };
                        ExnessBarConditions::from_provider_condition_with_calendar(
                            &registration,
                            provider_condition,
                            historical_cal.as_ref(),
                        )
                    }
                    .map_err(|e| format!("conditions failed at {page_label}: {e}"))?;
                    let mut filtered_json: serde_json::Value =
                        serde_json::from_slice(&raw_bytes)
                            .map_err(|e| format!("invalid Exness JSON at {page_label}: {e}"))?;
                    if let Some(arr) = filtered_json
                        .get_mut("candles")
                        .and_then(|v| v.as_array_mut())
                    {
                        arr.retain(|item| {
                            item.get("time")
                                .and_then(|v| v.as_str())
                                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                                .map(|dt| dt.with_timezone(&Utc) <= to_utc)
                                .unwrap_or(true)
                        });
                    }
                    let norm = normalize_and_validate_exness_page(
                        &registration,
                        &conditions,
                        &page.timeframe,
                        &page.locator_masked,
                        &raw_bytes,
                        &filtered_json,
                        page.origin_class,
                        received_at,
                        seen_timestamps,
                        last_valid_ts,
                    )
                    .map_err(|e| format!("Exness normalization failed at {page_label}: {e}"))?;
                    target_store
                        .persist_intraday_page_with_raw(
                            &run_id,
                            &page.pipeline_version,
                            page.origin_class,
                            received_at,
                            &norm.artifact,
                            &registration,
                            &page.timeframe,
                            &bars_for_storage(&norm.bars),
                            &norm.quarantine,
                            None,
                            Some((&target_raw, &target_page_rec)),
                        )
                        .map_err(|e| format!("persist failed at {page_label}: {e}"))?
                }
                "binance" => {
                    let binance_interval = ctx
                        .get("binance_interval")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            format!("missing binance_interval in context at {page_label}")
                        })?;
                    let cursor_utc_str = ctx
                        .get("cursor_utc")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| format!("missing cursor_utc in context at {page_label}"))?;
                    let cursor_utc = utc_from_text(cursor_utc_str)
                        .map_err(|e| format!("invalid cursor_utc at {page_label}: {e}"))?;
                    let count_per_page = ctx
                        .get("count_per_page")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(1000)
                        .clamp(1, 1000) as usize;
                    let is_legacy =
                        BINANCE_LEGACY_PIPELINE_VERSIONS.contains(&page.pipeline_version.as_str());
                    let registration = match ctx.get("symbol_info") {
                        Some(info) => {
                            binance_spot_registration(&page.instrument, info).map_err(|e| {
                                format!("binance registration failed at {page_label}: {e}")
                            })?
                        }
                        None if is_legacy => {
                            let (norm_sym, _) = binance_spot_listing_id(&page.instrument)
                                .map_err(|e| format!("invalid symbol at {page_label}: {e}"))?;
                            let copied = source_registrations
                                .get(&("binance".to_string(), norm_sym))
                                .cloned()
                                .ok_or_else(|| {
                                    format!(
                                        "legacy Binance page at {page_label} lacks symbol_info and no matching listing row exists in source DB"
                                    )
                                })?;
                            pages_using_copied_currency += 1;
                            copied
                        }
                        None => {
                            return Err(format!(
                                "missing symbol_info in context for pipeline '{}' at {page_label}",
                                page.pipeline_version
                            ));
                        }
                    };

                    let mut parsed_bars = match page.source_kind.as_str() {
                        "rest_klines" => {
                            let val: serde_json::Value = serde_json::from_slice(&raw_bytes)
                                .map_err(|e| {
                                    format!("invalid Binance REST JSON at {page_label}: {e}")
                                })?;
                            let arr = val.as_array().ok_or_else(|| {
                                format!("Binance REST payload is not JSON array at {page_label}")
                            })?;
                            let mut bars = Vec::with_capacity(arr.len());
                            for item in arr {
                                let bar = parse_rest_kline_array(item).map_err(|e| {
                                    format!("Binance REST kline parse failed at {page_label}: {e}")
                                })?;
                                bars.push(bar);
                            }
                            bars
                        }
                        "archive_monthly" | "archive_daily" => {
                            let (period_start, period_end_exclusive) =
                                binance_archive_period_dates(&page.source_kind, cursor_utc)
                                    .map_err(|e| format!("{e} at {page_label}"))?;
                            let unit = archive_timestamp_unit_for_date(period_start);
                            let midnight_ms = |d: NaiveDate| {
                                d.and_time(NaiveTime::MIN).and_utc().timestamp_millis()
                            };
                            let period_ms =
                                midnight_ms(period_start)..midnight_ms(period_end_exclusive);
                            let csv_text = read_single_zip_entry_utf8(&raw_bytes).map_err(|e| {
                                format!("Binance ZIP read failed at {page_label}: {e}")
                            })?;
                            let start_ms = cursor_utc.timestamp_millis();
                            let mut bars = Vec::new();
                            for line in csv_text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                let bar =
                                    parse_archive_kline_csv_line(line, unit).map_err(|e| {
                                        format!("Binance CSV parse failed at {page_label}: {e}")
                                    })?;
                                if !period_ms.contains(&bar.open_time_ms) {
                                    return Err(format!(
                                        "Binance archive row open_time_ms {} outside period {period_start}..{period_end_exclusive} at {page_label}",
                                        bar.open_time_ms
                                    ));
                                }
                                if bar.open_time_ms >= start_ms {
                                    bars.push(bar);
                                }
                            }
                            bars.sort_by_key(|b| b.open_time_ms);
                            bars.truncate(count_per_page);
                            bars
                        }
                        other => {
                            return Err(format!(
                                "unsupported binance source_kind '{other}' at {page_label}"
                            ));
                        }
                    };
                    let to_ms = to_utc.timestamp_millis();
                    parsed_bars.retain(|b| b.open_time_ms <= to_ms);
                    let norm = normalize_and_validate_binance_page(
                        &registration,
                        binance_interval,
                        &page.locator_masked,
                        &page.source_kind,
                        &raw_bytes,
                        &parsed_bars,
                        page.origin_class,
                        received_at,
                        received_at,
                        seen_timestamps,
                        last_valid_ts,
                    )
                    .map_err(|e| format!("Binance normalization failed at {page_label}: {e}"))?;
                    target_store
                        .persist_intraday_page_with_raw(
                            &run_id,
                            &page.pipeline_version,
                            page.origin_class,
                            received_at,
                            &norm.artifact,
                            &registration,
                            &page.timeframe,
                            &bars_for_storage(&norm.bars),
                            &norm.quarantine,
                            None,
                            Some((&target_raw, &target_page_rec)),
                        )
                        .map_err(|e| format!("persist failed at {page_label}: {e}"))?
                }
                other => {
                    return Err(format!(
                        "unsupported provider '{other}' during rebuild at {page_label}"
                    ));
                }
            };

            total_inserted += persist.observations_inserted;
            total_corrected += persist.observations_corrected;
            total_dup += persist.observations_duplicate_ignored;
            total_quarantine += persist.quarantine_inserted;
        }
        Ok((
            total_inserted,
            total_corrected,
            total_dup,
            total_quarantine,
            pages_using_copied_currency,
        ))
    })();

    let (
        observations_inserted,
        observations_corrected,
        observations_duplicate_ignored,
        quarantine_total,
        pages_using_copied_currency,
    ) = match replay_res {
        Ok(totals) => totals,
        Err(err) => {
            drop(target_store);
            return Err(cleanup_failed_target_db(target_db, err));
        }
    };

    let verified = (|| {
        let target_digest = target_store
            .intraday_db_canonical_digest()
            .map_err(|e| e.to_string())?;
        let counts = target_store
            .intraday_db_bar_counts()
            .map_err(|e| e.to_string())?;
        if target_digest != source_digest || counts != source_counts {
            return Err(format!(
                "rebuilt data does not match the source database: source={} bars ({} versions), rebuilt={} bars ({} versions); bars stored without a raw payload cannot be rebuilt, and equal counts mean the bar content differs",
                source_counts.0, source_counts.1, counts.0, counts.1
            ));
        }
        Ok(target_digest)
    })();
    let target_digest = match verified {
        Ok(digest) => digest,
        Err(err) => {
            drop(target_store);
            return Err(cleanup_failed_target_db(target_db, err));
        }
    };
    Ok(RebuildFromRawSummary {
        source_db: source_db.display().to_string(),
        target_db: target_db.display().to_string(),
        raw_dir: raw_dir.display().to_string(),
        pages_replayed: pages.len(),
        pages_using_copied_currency,
        observations_inserted,
        observations_corrected,
        observations_duplicate_ignored,
        quarantine_total,
        digest_exact_match: source_digest == target_digest,
        source_db_digest_sha256: source_digest,
        target_db_digest_sha256: target_digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{utc_from_text, Availability, VenueCalendarDay, VenueCalendarSession};

    fn sample_calendar_with_sessions() -> VenueCalendar {
        VenueCalendar {
            calendar_id: "cal-idx-sessions".to_string(),
            venue_id: VenueId::new("XIDX").unwrap(),
            calendar_version: "test-v1".to_string(),
            source: "test".to_string(),
            source_status: "verified_test".to_string(),
            valid_from: NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            valid_to: NaiveDate::from_ymd_opt(2021, 12, 31).unwrap(),
            recorded_at: utc_from_text("2021-01-01T00:00:00Z").unwrap(),
            days: vec![VenueCalendarDay {
                calendar_date: NaiveDate::from_ymd_opt(2021, 2, 5).unwrap(),
                availability: Availability::Open,
                note: None,
                sessions: vec![
                    VenueCalendarSession {
                        sequence: 1,
                        open_time_local: "09:00".to_string(),
                        close_time_local: "11:30".to_string(),
                        timezone: "Asia/Jakarta".to_string(),
                    },
                    VenueCalendarSession {
                        sequence: 2,
                        open_time_local: "13:30".to_string(),
                        close_time_local: "15:00".to_string(),
                        timezone: "Asia/Jakarta".to_string(),
                    },
                ],
            }],
        }
    }

    #[test]
    fn historical_decision_time_accepts_explicit_utc_rfc3339() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let resolved =
            resolve_historical_decision_time(Some("2021-02-05T09:00:00Z"), d, &[], None).unwrap();
        assert_eq!(resolved, utc_from_text("2021-02-05T09:00:00Z").unwrap());
    }

    #[test]
    fn historical_decision_time_derives_from_last_venue_session_close() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let cal = sample_calendar_with_sessions();
        let venue = VenueId::new("XIDX").unwrap();
        let resolved = resolve_historical_decision_time(None, d, &[cal], Some(&venue)).unwrap();
        // 15:00 Asia/Jakarta (+07:00) == 08:00 UTC
        assert_eq!(resolved, utc_from_text("2021-02-05T08:00:00Z").unwrap());
    }

    #[test]
    fn historical_decision_time_fails_closed_when_calendar_has_no_sessions() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let mut cal = sample_calendar_with_sessions();
        cal.days[0].sessions.clear();
        let err = resolve_historical_decision_time(None, d, &[cal], None)
            .expect_err("must fail closed when no session close can be derived");
        assert!(err.contains("fail-closed"));
        assert!(err.contains("--decision-time"));
    }

    #[test]
    fn historical_decision_time_rejects_explicit_instant_before_the_bar_is_complete() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let resolve = |raw: &str, cals: &[VenueCalendar]| {
            resolve_historical_decision_time(Some(raw), d, cals, None)
        };
        assert!(resolve("2021-02-04T23:59:59Z", &[])
            .unwrap_err()
            .contains("look-ahead"));
        // With a recorded session the bound is the 08:00 UTC close, inclusive.
        let cal = [sample_calendar_with_sessions()];
        assert!(resolve("2021-02-05T07:59:59Z", &cal)
            .unwrap_err()
            .contains("look-ahead"));
        assert!(resolve("2021-02-05T08:00:00Z", &cal).is_ok());
        assert!(resolve("2021-02-08T00:00:00Z", &cal).is_ok());
    }

    #[test]
    fn explicit_decision_time_keeps_its_day_offset_over_a_range() {
        let end = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let at = |day: u32, raw: &str| {
            let d = NaiveDate::from_ymd_opt(2021, 2, day).unwrap();
            resolve_decision_time_in_range(Some(raw), d, end, &[], None)
        };
        assert_eq!(
            at(5, "2021-02-05T09:00:00Z").unwrap(),
            utc_from_text("2021-02-05T09:00:00Z").unwrap()
        );
        assert_eq!(
            at(2, "2021-02-05T09:00:00Z").unwrap(),
            utc_from_text("2021-02-02T09:00:00Z").unwrap()
        );
        assert!(at(2, "2021-02-04T09:00:00Z").is_err());
    }

    #[test]
    fn saksi_job_gates_fail_on_replay_mismatch_and_incomplete_ledger() {
        assert!(require_replay_match("a", "a").is_ok());
        assert!(require_replay_match("a", "b").is_err());
        assert!(require_complete_ledger(3, 0, 3).is_ok());
        assert!(require_complete_ledger(3, 1, 3).is_err());
        assert!(require_complete_ledger(2, 0, 3).is_err());
    }

    #[test]
    fn derive_job_scope_classifies_bei_binance_and_exness_markets_and_instruments() {
        let backfill = |provider: &str, instrument: &str| {
            serde_json::to_value(BackfillProviderBarsParams {
                provider: provider.to_string(),
                instrument: instrument.to_string(),
                timeframe: "H1".to_string(),
                from: "2026-12-01T00:00:00Z".to_string(),
                to: "2026-12-02T00:00:00Z".to_string(),
                count_per_page: 100,
                calendar_config_path: None,
            })
            .unwrap()
        };

        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("exness", "EURUSD")
            )
            .unwrap(),
            ("forex".to_string(), vec!["EURUSD".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("exness", "EURGBP")
            )
            .unwrap(),
            ("forex".to_string(), vec!["EURGBP".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("exness", "BTCUSD")
            )
            .unwrap(),
            ("crypto".to_string(), vec!["BTCUSD".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("binance", "SOLUSDT")
            )
            .unwrap(),
            ("crypto".to_string(), vec!["SOLUSDT".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("exness", "XAUUSD")
            )
            .unwrap(),
            ("unclassified".to_string(), vec!["XAUUSD".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::BackfillProviderBars,
                &backfill("exness", "SOLUSD")
            )
            .unwrap(),
            ("unclassified".to_string(), vec!["SOLUSD".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(JobType::IngestBei, &serde_json::json!({}))
                .unwrap(),
            ("idx_equity".to_string(), vec![])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::VerifyReproducibility,
                &serde_json::json!({})
            )
            .unwrap(),
            ("idx_equity".to_string(), vec![])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::RunResearchBaseline,
                &serde_json::json!({})
            )
            .unwrap(),
            ("idx_equity".to_string(), vec!["*".to_string()])
        );
        assert_eq!(
            derive_job_scope_market_and_instruments(
                JobType::RunSaksiShadow,
                &serde_json::json!({})
            )
            .unwrap(),
            ("idx_equity".to_string(), vec!["*".to_string()])
        );
    }
}
