use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aiges_data::derived_bars::{
    derive_daily_bars_from_h1_versions, DayBoundaryUtc, DerivedDailyBarVersion, H1BarVersionInput,
    WeekendRule, DERIVED_DAILY_ALGORITHM_VERSION,
};
use aiges_data::providers::exness::{
    exness_listing_id, ExnessCredentials, ExnessGapSchedule, HistoricalGapCalendar,
};
use aiges_domain::{
    config_sha256, decimal_to_canonical_text, load_cost_model, load_ewmac_run_config,
    load_forecast_combination_config, load_gap_profile_config, load_gap_profile_v2,
    load_instrument_spec_config, load_venue_holidays_config,
    parse_preregistration_document_from_str, preregistration_sha256_lf, validate_non_empty_text,
    validate_safe_id, AuthorizationOrigin, BarPriceBasis, Clock, CostModel, DataOriginClass,
    Decimal, DrawdownLimits, EventDecision, EwmacDataPurpose, ExitEventSequenceState,
    ForecastCombinationConfig, GapProfileConfig, InstrumentSpecEntry, InvocationMode, JobId,
    JobPayload, JobScope, JobType, KillSwitchScope, KillSwitchTriggerSource, MarketClass, NewJob,
    OrderDirection, PositionState, PreregisteredForwardOriginProof, RealForwardAuditInput,
    ReconciliationFindingKind, ReconciliationStatus, TeamLifecycle, TeamPermission, TeamRecord,
    TeamRole, VenueHolidayConfig, DECISION_ROLE_FORWARD, DECISION_ROLE_PRE_ACTIVATION_REPLAY,
    EWMAC_STRATEGY_ID, EWMAC_STRATEGY_VERSION, PROPOSED_RECONCILE_INTERVAL_SECS,
    PROPOSED_RECONCILE_MAX_AGE_SECS, REASON_DRAWDOWN_LIMIT, REASON_MANUAL_ACTIVATION,
};
use aiges_execution::ExnessExecutionAdapter;
use aiges_research::ewmac::evaluate_ewmac_decision_with_proof;
use aiges_research::{
    build_eligible_mid_daily_bars, evaluate_ewmac_decision, is_trading_day, previous_trading_day,
    select_best_version_as_of, select_quote_from_h1, validate_ewmac_calendar_instrument,
    BestVersionAsOf, DerivedDailyBarInput, EwmacDecisionInput, H1BarInput, VersionedRowTiming,
    EWMAC_ENTRY_ATR_MULT, EWMAC_EXPIRY_HOURS, EWMAC_FORECAST_SCALAR, EWMAC_MAX_QUOTE_AGE_SECONDS,
    EWMAC_SL_ATR_MULT, EWMAC_TIMEOUT_TRADING_DAYS, EWMAC_WARMUP_BARS,
};
use aiges_saksi_stats::DEFAULT_HORIZON_BARS;
use aiges_storage::{
    add_api_device, hash_api_device_token, inspect_kill_switch_status_from_path, list_api_devices,
    revoke_api_device, IntradayH1RunCache, PositionAckKind, PositionAckRequest,
    ResearchJobSubmitOutcome, SqliteMarketStore, StoredDerivedDailyBar, StoredIntradayBarVersion,
    StoredStrategyRun,
};
use aiges_worker::account_safety::{record_failed_reconciliation_cycle, run_reconciliation_cycle};
use aiges_worker::clock::SystemClock;
use aiges_worker::instance_lock::{
    canonicalize_db_path, clear_stale_stop_file, InstanceLock, STOP_FILE_NAME,
};
use aiges_worker::runner::ewmac_job::EWMAC_ENGINE_VERSION;
use aiges_worker::runner::{
    self, BackfillProviderBarsParams, IngestBeiParams, RunEwmacStrategyParams,
    RunResearchBaselineParams, RunSaksiShadowParams, VerifyReproducibilityParams,
};
use chrono::{DateTime, NaiveDate, Utc};
use clap::{Args, Parser, Subcommand};
use rust_decimal_macros::dec;

#[derive(Debug, Parser)]
#[command(
    name = "aiges-worker",
    version,
    about = "AIGES engine host CLI (job runner, daemon, BEI ingestion, research/SAKSI baseline)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Ingest official BEI sample directory into SQLite and emit an auditable IntegrityReport.
    IngestBei {
        /// Directory containing official BEI sample files (e.g., research/p0-a/bei)
        #[arg(long)]
        dir: PathBuf,
        /// Destination SQLite database file
        #[arg(long)]
        db: PathBuf,
        /// Optional JSON output path for the full integrity + readback report
        #[arg(long)]
        report_out: Option<PathBuf>,
    },
    /// Runs BEI ingestion twice with distinct timestamps into two independent in-memory SQLite DBs
    /// and proves deterministic byte-level canonical digest reproducibility.
    VerifyReproducibility {
        /// Directory containing official BEI sample files
        #[arg(long)]
        dir: PathBuf,
    },
    /// Runs P0-B exploratory Research Baseline + 2-tier Risk Guard + IDX Event Gate on SQLite BEI data.
    RunResearchBaseline(Box<RunResearchBaselineArgs>),
    /// Runs P0-C end-to-end Research -> Tier-1 Risk/Event -> SAKSI Shadow Simulation + Tier-2 Portfolio
    /// -> Append-Only Evidence Ledger + Golden Replay verification on SQLite BEI data.
    RunSaksiShadow(Box<RunSaksiShadowArgs>),
    /// Backfills Binance Spot klines (A-07, P0A-03) into SQLite using verified
    /// data.binance.vision archives and REST fallback. Resumable checkpoint, idempotent.
    BackfillBinance(Box<BackfillBinanceArgs>),
    /// Runs the headless engine daemon: one instance per data directory (lock file),
    /// processes the priority-FIFO job queue until stopped cleanly (signal or stop file).
    Daemon {
        /// Engine data directory (holds the SQLite database, lock file, and stop file)
        #[arg(long)]
        data_dir: PathBuf,
        /// SQLite database file name inside the data directory
        #[arg(long, default_value = "aiges.sqlite")]
        db_file: String,
        /// Queue poll interval in milliseconds when idle
        #[arg(long, default_value_t = 100)]
        poll_ms: u64,
    },
    /// Requests a clean stop of the running daemon for a data directory (creates engine.stop).
    StopDaemon {
        /// Engine data directory used by the running daemon
        #[arg(long)]
        data_dir: PathBuf,
    },
    /// Enqueues a job into an engine database for the daemon/service to process
    /// (operator entry point until the Engine API exists).
    SubmitJob(Box<SubmitJobArgs>),
    /// Shows a job and its recorded reports from an engine database.
    JobStatus {
        /// SQLite database file used by the engine daemon/service
        #[arg(long)]
        db: PathBuf,
        /// Job identifier returned by submit-job
        #[arg(long)]
        job_id: String,
    },
    /// Prints canonical intraday bar summary and DB digest for an engine database.
    IntradaySummary(Box<IntradaySummaryArgs>),
    /// Derives daily bid/ask bars from stored H1 observations with explicit UTC day boundary and
    /// weekend rule (FR-DATA-03, K-26, P0A-21).
    DeriveDailyBars(Box<DeriveDailyBarsArgs>),
    /// Rebuilds a brand-new SQLite database from stored gzip raw payloads without network calls (P0A-11).
    RebuildFromRaw {
        /// Source SQLite database holding the append-only raw_payload_pages index
        #[arg(long)]
        source_db: PathBuf,
        /// Target SQLite database path (must not already exist)
        #[arg(long)]
        target_db: PathBuf,
        /// Optional directory holding `raw/<provider>/.../*.gz`; defaults to source_db's parent directory
        #[arg(long)]
        raw_dir: Option<PathBuf>,
    },
    /// Prints Market Clock availability for every venue registered in an engine database (A-10).
    MarketClockStatus {
        /// SQLite database file used by the engine daemon/service
        #[arg(long)]
        db: PathBuf,
        /// Optional UTC evaluation instant (RFC 3339); defaults to current UTC time
        #[arg(long)]
        at_utc: Option<String>,
    },
    /// Runs the headless Price Recorder (A-11): subscribes to Exness WS ticks and persists
    /// lossless `.atks` compressed segments + SQLite index (FR-DATA-10/11, FR-PLAT-01).
    RecordTicks(Box<RecordTicksArgs>),
    /// Runs the engine under the Windows Service Control Manager (Windows only).
    ServiceRun {
        /// Engine data directory fixed at install time (default C:\\ProgramData\\AIGES\\engine)
        #[arg(long)]
        data_dir: Option<PathBuf>,
        /// SQLite database file name inside the data directory
        #[arg(long, default_value = aiges_worker::service::DEFAULT_DB_FILE)]
        db_file: String,
        /// Queue poll interval in milliseconds when idle
        #[arg(long, default_value_t = aiges_worker::service::DEFAULT_POLL_MS)]
        poll_ms: u64,
    },
    /// Installs the engine as an auto-start Windows Service running as LocalService
    /// (Windows only; requires an elevated/Administrator shell).
    ServiceInstall {
        /// Engine data directory (default C:\\ProgramData\\AIGES\\engine)
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
    /// Runs EWMAC 16/64 daily v1 on derived daily mid-H1 bars (Option B append-only strategy
    /// tables, K-56, P0B-05 forward-only preregistration gate).
    RunEwmac(Box<RunEwmacArgs>),
    /// Read-only recomputation checker for stored EWMAC decisions (`P0B-07`, B-08).
    ValidateSignals(ValidateSignalsArgs),
    /// Stops and removes the engine Windows Service (Windows only; requires Administrator).
    ServiceUninstall,
    /// Registers a research team/worker in the engine database (FR-BOT-01, B-07).
    TeamRegister(Box<TeamRegisterArgs>),
    /// Lists all registered research teams as UTF-8 JSON (B-07).
    TeamList {
        #[arg(long)]
        db: PathBuf,
    },
    /// Activates a registered or paused team (lifecycle -> active; B-07).
    TeamStart(Box<TeamStartArgs>),
    /// Pauses or retires a team (lifecycle -> paused or retired; B-07).
    TeamStop(Box<TeamStopArgs>),
    /// Updates a team's maximum concurrent jobs limit (B-07).
    TeamLimit(Box<TeamLimitArgs>),
    /// Starts a read-only HTTP API server on loopback (127.0.0.1) for demo use (P14-07, ADR-029).
    /// Exposes GET /v1/status and GET /v1/signals. No auth, no TLS, loopback only.
    ServeApi {
        /// SQLite database file (opened read-only; engine.lock is never acquired)
        #[arg(long)]
        db: PathBuf,
        /// TCP port to listen on (default 8787); always binds to 127.0.0.1
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Optional directory to serve static files from (html/css/js/txt only)
        #[arg(long)]
        web_dir: Option<PathBuf>,
        /// Browser session idle limit in seconds (default 900 = 15 minutes)
        #[arg(long, default_value_t = aiges_worker::api::DEFAULT_SESSION_IDLE_SECONDS)]
        session_idle_seconds: u64,
        /// Browser session absolute limit in seconds (default 28800 = 8 hours)
        #[arg(long, default_value_t = aiges_worker::api::DEFAULT_SESSION_ABSOLUTE_SECONDS)]
        session_absolute_seconds: u64,
    },
    /// Runs the single-process trading Engine API (`serve-trading`, P21-04):
    /// Engine API + periodic `account-safety` + `/ws/ticks` quote feed + order dispatcher.
    ServeTrading(Box<aiges_worker::api::orders::ServeTradingArgs>),
    /// Manages API device tokens for the authenticated local Engine API (P14-10).
    ApiDevice(ApiDeviceArgs),
    /// Inspects or toggles the persistent kill switch (FR-RISK-11, FR-BOT-09, P15-01).
    KillSwitch(KillSwitchArgs),
    /// Startup fail-closed lock, periodic reconciliation, and K-11 drawdown guard (P15-02).
    AccountSafety(AccountSafetyArgs),
}

#[derive(Debug, Args)]
struct AccountSafetyArgs {
    #[command(subcommand)]
    action: AccountSafetyAction,
}

#[derive(Debug, Subcommand)]
enum AccountSafetyAction {
    /// Runs periodic reconciliation (or one cycle with `--once`). Holds single-instance lock.
    /// Credentials are read strictly from process environment variables and never printed.
    Run {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Internal AIGES account_id (never pass raw broker account numbers)
        #[arg(long)]
        account_id: String,
        /// Loop interval in seconds (proposed default pending owner decision)
        #[arg(long, default_value_t = PROPOSED_RECONCILE_INTERVAL_SECS)]
        interval: u64,
        /// Execute exactly one reconciliation cycle and exit non-zero unless CLEAN
        #[arg(long, default_value_t = false)]
        once: bool,
        /// Path to mandatory DrawdownLimits TOML config (no hidden default; missing fails closed)
        #[arg(long)]
        drawdown_config: Option<PathBuf>,
        /// Max reconciliation age in seconds reported in status (proposed default)
        #[arg(long, default_value_t = PROPOSED_RECONCILE_MAX_AGE_SECS)]
        max_age: i64,
        /// Worker actor label written to audit rows
        #[arg(long, default_value = "account-safety-worker")]
        actor: String,
    },
    /// Prints combined startup-lock, reconciliation, kill-switch, and entry-gate status JSON.
    Status {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Internal AIGES account_id
        #[arg(long)]
        account_id: String,
        /// Max reconciliation age in seconds (proposed default pending owner decision)
        #[arg(long, default_value_t = PROPOSED_RECONCILE_MAX_AGE_SECS)]
        max_age: i64,
    },
    /// Explicitly activates entry for the latest engine run (human MANUAL origin only).
    ActivateEntry {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Internal AIGES account_id
        #[arg(long)]
        account_id: String,
        /// Mandatory human actor identifier
        #[arg(long)]
        actor: String,
        /// Mandatory non-empty activation reason
        #[arg(long)]
        reason: String,
        /// Origin label (only MANUAL succeeds; non-human origins are rejected and logged)
        #[arg(long, default_value = "MANUAL")]
        origin: String,
    },
    /// Explicitly deactivates entry for an account (human MANUAL origin only).
    DeactivateEntry {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Internal AIGES account_id
        #[arg(long)]
        account_id: String,
        /// Mandatory human actor identifier
        #[arg(long)]
        actor: String,
        /// Mandatory non-empty deactivation reason
        #[arg(long)]
        reason: String,
        /// Origin label (only MANUAL succeeds; non-human origins are rejected and logged)
        #[arg(long, default_value = "MANUAL")]
        origin: String,
    },
    /// Acknowledges an external broker position or divergence (human MANUAL origin only).
    AcknowledgePosition {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Internal AIGES account_id
        #[arg(long)]
        account_id: String,
        /// Broker position identifier
        #[arg(long)]
        position_id: String,
        /// Acknowledgement kind: `external` or `divergence`
        #[arg(long)]
        kind: String,
        /// Position direction: `long` or `short`
        #[arg(long)]
        direction: String,
        /// Acknowledged volume (strictly positive decimal)
        #[arg(long)]
        volume: String,
        /// Stop loss price (required and strictly > 0 for `divergence`)
        #[arg(long)]
        stop_loss: Option<String>,
        /// Mandatory human actor identifier
        #[arg(long)]
        actor: String,
        /// Mandatory non-empty reason
        #[arg(long)]
        reason: String,
        /// Origin label (only MANUAL succeeds; non-human origins are rejected and logged)
        #[arg(long, default_value = "MANUAL")]
        origin: String,
    },
}

#[derive(Debug, Args)]
struct ApiDeviceArgs {
    #[command(subcommand)]
    action: ApiDeviceAction,
}

#[derive(Debug, Subcommand)]
enum ApiDeviceAction {
    /// Adds a device and prints its random token once (only the hash is stored).
    Add {
        /// SQLite database file path (must already exist)
        #[arg(long)]
        db: PathBuf,
        /// Human-readable device label
        #[arg(long)]
        label: String,
    },
    /// Lists API devices as UTF-8 JSON (never prints tokens or token hashes).
    List {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
    },
    /// Revokes an API device; its sessions are rejected on the next request.
    Revoke {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Device identifier returned by `api-device add`
        #[arg(long)]
        device_id: String,
    },
}

#[derive(Debug, Args)]
struct KillSwitchArgs {
    #[command(subcommand)]
    action: KillSwitchAction,
}

#[derive(Debug, Subcommand)]
enum KillSwitchAction {
    /// Reads kill switch status fail-closed (unreadable/locked/missing table = active).
    Status {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Scope: `global` or internal `account_id` (never pass raw broker account numbers)
        #[arg(long)]
        scope: String,
    },
    /// Activates the persistent kill switch and atomically revokes unused tokens in scope.
    On {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Scope: `global` or internal `account_id` (never pass raw broker account numbers)
        #[arg(long)]
        scope: String,
        /// Mandatory human-readable reason for activation
        #[arg(long)]
        reason: Option<String>,
        /// Mandatory actor identifier
        #[arg(long)]
        actor: Option<String>,
        /// Trigger kind: `manual` (default) or `drawdown_limit`
        #[arg(long, default_value = "manual")]
        trigger: String,
    },
    /// Explicitly deactivates the persistent kill switch (requires non-empty --reason and --actor).
    Off {
        /// SQLite database file path
        #[arg(long)]
        db: PathBuf,
        /// Scope: `global` or internal `account_id` (never pass raw broker account numbers)
        #[arg(long)]
        scope: String,
        /// Mandatory non-empty reason for deactivation
        #[arg(long)]
        reason: Option<String>,
        /// Mandatory actor identifier
        #[arg(long)]
        actor: Option<String>,
    },
}

#[derive(Debug, Args)]
struct ValidateSignalsArgs {
    /// Existing SQLite database to inspect read-only (never modified)
    #[arg(long)]
    db: PathBuf,
}

#[derive(Debug, Args)]
struct RunEwmacArgs {
    /// Existing SQLite database with synthetic H1 and derived daily bars
    #[arg(long)]
    db: PathBuf,
    /// Versioned EWMAC run config TOML path
    #[arg(long)]
    config: PathBuf,
    /// Instrument symbol (e.g. EURUSD)
    #[arg(long)]
    instrument: String,
    /// Inclusive UTC upper bound timestamp (RFC 3339)
    #[arg(long)]
    end_utc: String,
    /// Optional UTC lower bound timestamp (RFC 3339)
    #[arg(long)]
    start_utc: Option<String>,
    /// Data purpose: synthetic (default), forward (locked preregistration), or
    /// historical_evaluation (always rejected: historical_evaluation_locked).
    #[arg(long, default_value = "synthetic")]
    data_purpose: String,
    /// Registered active research team id (required, FR-BOT-04)
    #[arg(long)]
    team: Option<String>,
    /// Optional warm_up flag input (K-51 A9 test/simulation)
    #[arg(long, default_value_t = false)]
    warm_up: bool,
    /// Optional event_lockout flag input (test/simulation)
    #[arg(long, default_value_t = false)]
    event_lockout: bool,
}

#[derive(Debug, Args)]
struct RunResearchBaselineArgs {
    /// Existing SQLite database populated by `ingest-bei`
    #[arg(long)]
    db: PathBuf,
    /// Close decision date (YYYY-MM-DD, e.g. 2021-02-05)
    #[arg(long)]
    date: String,
    /// Explicit historical decision timestamp in UTC RFC 3339 (derived from venue calendar session close if omitted; fail-closed if unavailable)
    #[arg(long)]
    decision_time: Option<String>,
    /// Hypothetical portfolio equity in IDR (exploratory screening parameter)
    #[arg(long, default_value_t = dec!(100_000_000))]
    equity_idr: Decimal,
    /// Versioned master rules TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
    rules_config: PathBuf,
    /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
    cost_model_config: PathBuf,
    /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
    market_profile_config: PathBuf,
    /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
    event_gate_config: PathBuf,
    /// Registered active research team id (required, FR-BOT-04)
    #[arg(long)]
    team: Option<String>,
}

#[derive(Debug, Args)]
struct RunSaksiShadowArgs {
    /// Existing SQLite database populated by `ingest-bei`
    #[arg(long)]
    db: PathBuf,
    /// First signal evaluation date (YYYY-MM-DD, e.g. 2021-01-18)
    #[arg(long)]
    start_date: String,
    /// Last signal evaluation date (YYYY-MM-DD, e.g. 2021-02-05)
    #[arg(long)]
    end_date: String,
    /// Explicit decision timestamp of `end-date` in UTC RFC 3339; earlier dates keep the same day offset and time of day (derived per date from venue calendar session close if omitted; fail-closed if unavailable or before the bar is complete)
    #[arg(long)]
    decision_time: Option<String>,
    /// Hypothetical portfolio equity in IDR
    #[arg(long, default_value_t = dec!(100_000_000))]
    equity_idr: Decimal,
    /// Maximum active holding bars before timeout close
    #[arg(long, default_value_t = DEFAULT_HORIZON_BARS)]
    horizon_bars: u32,
    /// Versioned master rules TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
    rules_config: PathBuf,
    /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
    cost_model_config: PathBuf,
    /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
    market_profile_config: PathBuf,
    /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
    #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
    event_gate_config: PathBuf,
    /// Registered active research team id (required, FR-BOT-04)
    #[arg(long)]
    team: Option<String>,
}

#[derive(Debug, Args)]
struct BackfillBinanceArgs {
    /// Comma-separated Binance Spot symbols (e.g. BTCUSDT,ETHUSDT)
    #[arg(long)]
    symbols: String,
    /// Kline interval: 1h | 4h | 1d
    #[arg(long, default_value = "1h")]
    interval: String,
    /// Inclusive UTC start date (YYYY-MM-DD) or RFC 3339 timestamp
    #[arg(long)]
    from: String,
    /// Inclusive UTC end date/timestamp (default: now UTC)
    #[arg(long)]
    to: Option<String>,
    /// SQLite database file
    #[arg(long)]
    db: PathBuf,
    /// Optional JSON output path for the combined per-symbol results
    #[arg(long)]
    report_out: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct SubmitJobArgs {
    /// SQLite database file used by the engine daemon/service
    #[arg(long)]
    db: PathBuf,
    /// Job type: ingest_bei | verify_reproducibility | run_research_baseline | run_saksi_shadow | backfill_provider_bars
    #[arg(long)]
    job_type: String,
    /// Job parameters as JSON matching the job type's params contract (mutually exclusive with --params-file)
    #[arg(long, conflicts_with = "params_file")]
    params_json: Option<String>,
    /// Path to a UTF-8 JSON file containing job parameters (mutually exclusive with --params-json)
    #[arg(long, conflicts_with = "params_json")]
    params_file: Option<PathBuf>,
    /// Input reference (repeatable)
    #[arg(long = "input-ref")]
    input_refs: Vec<String>,
    /// Idempotency key: same key + same payload returns the existing job
    #[arg(long)]
    idempotency_key: String,
    /// Queue priority (higher is claimed first)
    #[arg(long, default_value_t = 0)]
    priority: u32,
    /// Reason for the priority (recorded on the job contract)
    #[arg(long, default_value = "operator submitted job")]
    priority_reason: String,
    /// Requester identity (recorded on the job contract)
    #[arg(long, default_value = "cli:operator")]
    requester: String,
    /// Job timeout in seconds
    #[arg(long, default_value_t = runner::DEFAULT_JOB_TIMEOUT_SECONDS)]
    timeout_seconds: u32,
    /// Maximum attempts for transient failures (bounded 1..=5)
    #[arg(long, default_value_t = 1)]
    max_attempts: u32,
    /// Registered active research team id (required for research job types; rejected for non-research jobs)
    #[arg(long)]
    team: Option<String>,
}

#[derive(Debug, Args)]
struct IntradaySummaryArgs {
    /// SQLite database file used by the engine daemon/service
    #[arg(long)]
    db: PathBuf,
    /// Optional forex instrument symbol (e.g. EURUSD) for per-instrument summary
    #[arg(long)]
    instrument: Option<String>,
    /// Timeframe (default H1)
    #[arg(long, default_value = "H1")]
    timeframe: String,
    /// Provider namespace: exness | binance (default exness)
    #[arg(long, default_value = "exness")]
    provider: String,
    /// Exness provider category (e.g. Majors, Crypto, Stocks); optional
    #[arg(long)]
    category: Option<String>,
}

#[derive(Debug, Args)]
struct DeriveDailyBarsArgs {
    /// Existing SQLite database file containing H1 intraday bars
    #[arg(long)]
    db: PathBuf,
    /// Provider namespace: exness | binance
    #[arg(long)]
    provider: String,
    /// Instrument symbol (e.g. EURUSD, BTCUSD)
    #[arg(long)]
    instrument: String,
    /// Mandatory UTC day boundary in HH:MM format (no default, e.g. 00:00)
    #[arg(long)]
    day_boundary_utc: String,
    /// Mandatory weekend rule: merge_sunday_into_monday | calendar_day (no default)
    #[arg(long)]
    weekend_rule: String,
    /// Optional versioned venue calendar TOML config (required for forex; defaults to config/venue_calendar.exness_v0_3.toml if present)
    #[arg(long)]
    calendar_config: Option<PathBuf>,
    /// Optional UTC evaluation instant (RFC 3339); defaults to current UTC time
    #[arg(long)]
    now_utc: Option<String>,
    /// Optional algorithm version label (defaults to derived_daily_h1_v2)
    #[arg(long, default_value = aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION)]
    algorithm_version: String,
}

#[derive(Debug, Args)]
struct RecordTicksArgs {
    /// Engine data directory (holds SQLite index, `ticks/*.atks`, and `engine.lock`)
    #[arg(long)]
    data_dir: PathBuf,
    /// SQLite database file name inside the data directory
    #[arg(long, default_value = "aiges.sqlite")]
    db_file: String,
    /// Active-tier instruments (repeatable, e.g. --active EURUSD --active GBPUSD)
    #[arg(long = "active")]
    active_instruments: Vec<String>,
    /// Discovery/Calibration-tier instruments (repeatable, e.g. --discovery BTCUSD)
    #[arg(long = "discovery")]
    discovery_instruments: Vec<String>,
    /// Maximum active-tier watchlist capacity
    #[arg(long, default_value_t = 7)]
    max_active: usize,
    /// Maximum discovery/calibration-tier watchlist capacity
    #[arg(long, default_value_t = 3)]
    max_discovery: usize,
    /// Pre-signal ring buffer duration in seconds (SAKSI-C13)
    #[arg(long, default_value_t = 300)]
    buffer_seconds: i64,
    /// Recording duration in seconds (stops cleanly afterward or on Ctrl+C / engine.stop)
    #[arg(long, default_value_t = 60)]
    duration_sec: u64,
    /// Optional number of simulated WS disconnects to test gap recording + reconnect
    #[arg(long, default_value_t = 0)]
    simulate_disconnects: u32,
    /// Optional versioned venue calendar TOML config (K-25, F-34; defaults to config/venue_calendar.exness_v0_3.toml if present)
    #[arg(long)]
    holidays_config: Option<PathBuf>,
    /// Optional output path to write UTF-8 summary JSON directly (avoids shell encoding issues)
    #[arg(long)]
    summary_out: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct TeamRegisterArgs {
    #[arg(long)]
    db: PathBuf,
    #[arg(long)]
    team_id: String,
    #[arg(long, default_value = "research_team")]
    role: String,
    #[arg(long)]
    market_class: String,
    #[arg(long = "venue", required = true)]
    venues: Vec<String>,
    #[arg(long = "instrument", required = true)]
    instruments: Vec<String>,
    #[arg(long = "permission", required = true)]
    permissions: Vec<String>,
    #[arg(long, default_value = "rules-v0.1")]
    rules_version: String,
    #[arg(long, default_value_t = 1)]
    max_concurrent_jobs: u32,
    #[arg(long, default_value = "cli:operator")]
    actor: String,
    #[arg(long, default_value = "operator team registration")]
    reason: String,
}

#[derive(Debug, Args)]
struct TeamStartArgs {
    #[arg(long)]
    db: PathBuf,
    #[arg(long)]
    team_id: String,
    #[arg(long, default_value = "cli:operator")]
    actor: String,
    #[arg(long, default_value = "operator started team")]
    reason: String,
}

#[derive(Debug, Args)]
struct TeamStopArgs {
    #[arg(long)]
    db: PathBuf,
    #[arg(long)]
    team_id: String,
    #[arg(long, default_value_t = false)]
    retire: bool,
    #[arg(long, default_value = "cli:operator")]
    actor: String,
    #[arg(long, default_value = "operator stopped team")]
    reason: String,
}

#[derive(Debug, Args)]
struct TeamLimitArgs {
    #[arg(long)]
    db: PathBuf,
    #[arg(long)]
    team_id: String,
    #[arg(long)]
    max_concurrent_jobs: u32,
    #[arg(long, default_value = "cli:operator")]
    actor: String,
    #[arg(long, default_value = "operator updated concurrency limit")]
    reason: String,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERROR: {err}");
            ExitCode::FAILURE
        }
    }
}

fn path_string(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| format!("path '{}' is not valid UTF-8", path.display()))
}

/// One-shot jobs write the same database as the engine, so they take the same lock on the
/// canonical database directory and open the database via its canonical path so `raw/` follows
/// the real database (`ADR-037`, `AUD-P0-WORKER-11`, `AUD-P0-WORKER-29`). While an engine is
/// running, use `submit-job` instead.
fn lock_for_db(db: &Path) -> Result<(InstanceLock, PathBuf), Box<dyn std::error::Error>> {
    let (canon_db, canon_dir) = aiges_worker::instance_lock::canonicalize_db_path(db)
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    let lock = InstanceLock::acquire(&canon_dir)
        .map_err(|e| format!("{e}; while an engine is running, use `submit-job`"))?;
    Ok((lock, canon_db))
}

fn run_cli_job_command(
    job_type: JobType,
    payload: serde_json::Value,
    input_refs: Vec<String>,
    team: Option<&str>,
    db: Option<&Path>,
    report_out: Option<&Path>,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    let required_team = if job_type.required_permission().is_some() {
        let tid = team
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!(
                    "job_type '{}' requires --team <team_id> (FR-BOT-04)",
                    job_type.as_str()
                )
            })?;
        Some(tid.to_string())
    } else {
        if team.is_some() {
            return Err(format!(
                "--team is not allowed for non-research job_type '{}'",
                job_type.as_str()
            )
            .into());
        }
        None
    };
    let (_lock, mut store) = match db {
        Some(path) => {
            let (lock, canon_db) = lock_for_db(path)?;
            (Some(lock), SqliteMarketStore::open(&canon_db)?)
        }
        None => (None, SqliteMarketStore::open_in_memory()?),
    };
    let outcome = match required_team {
        Some(team_id) => {
            runner::recover_interrupted_cli_research_jobs(&mut store, clock.now())
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            runner::run_cli_research_job(job_type, payload, input_refs, &team_id, &mut store, clock)
        }
        None => runner::run_cli_job(job_type, payload, input_refs, &mut store, clock),
    }
    .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    if let Some(out_path) = report_out {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(out_path, &outcome.output_json)?;
    }
    println!("{}", outcome.output_json);
    Ok(())
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let clock = SystemClock;
    match cli.command {
        Commands::IngestBei {
            dir,
            db,
            report_out,
        } => {
            let params = IngestBeiParams {
                dir: path_string(&dir)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![format!("dir:{}", params.dir)];
            run_cli_job_command(
                JobType::IngestBei,
                payload,
                input_refs,
                None,
                Some(&db),
                report_out.as_deref(),
                &clock,
            )
        }
        Commands::VerifyReproducibility { dir } => {
            let params = VerifyReproducibilityParams {
                dir: path_string(&dir)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![format!("dir:{}", params.dir)];
            run_cli_job_command(
                JobType::VerifyReproducibility,
                payload,
                input_refs,
                None,
                None,
                None,
                &clock,
            )
        }
        Commands::RunEwmac(args) => {
            let RunEwmacArgs {
                db,
                config,
                instrument,
                end_utc,
                start_utc,
                data_purpose,
                team,
                warm_up,
                event_lockout,
            } = *args;
            let parsed_purpose = aiges_domain::EwmacDataPurpose::parse(&data_purpose).ok_or_else(
                || -> Box<dyn std::error::Error> {
                    format!(
                        "unsupported --data-purpose '{data_purpose}' (expected synthetic|forward|historical_evaluation)"
                    )
                    .into()
                },
            )?;
            let params = runner::build_ewmac_job_params_with_purpose(
                &config,
                &instrument,
                &end_utc,
                start_utc,
                Some(warm_up),
                Some(event_lockout),
                Some(parsed_purpose),
            )
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            let input_refs = vec![
                format!("config:{}", params.run_config_path),
                format!("trial:{}", params.trial_hash_sha256),
            ];
            let payload = serde_json::to_value(&params)?;
            run_cli_job_command(
                JobType::RunEwmacStrategy,
                payload,
                input_refs,
                team.as_deref(),
                Some(&db),
                None,
                &clock,
            )
        }
        Commands::ValidateSignals(args) => run_validate_signals(&args.db),
        Commands::RunResearchBaseline(args) => {
            let RunResearchBaselineArgs {
                db,
                date,
                decision_time,
                equity_idr,
                rules_config,
                cost_model_config,
                market_profile_config,
                event_gate_config,
                team,
            } = *args;
            let params = RunResearchBaselineParams {
                date,
                decision_time,
                equity_idr: decimal_to_canonical_text(&equity_idr),
                rules_config: path_string(&rules_config)?,
                cost_model_config: path_string(&cost_model_config)?,
                market_profile_config: path_string(&market_profile_config)?,
                event_gate_config: path_string(&event_gate_config)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![
                format!("db:{}", db.display()),
                format!("config:{}", params.rules_config),
                format!("config:{}", params.cost_model_config),
                format!("config:{}", params.market_profile_config),
                format!("config:{}", params.event_gate_config),
            ];
            run_cli_job_command(
                JobType::RunResearchBaseline,
                payload,
                input_refs,
                team.as_deref(),
                Some(&db),
                None,
                &clock,
            )
        }
        Commands::RunSaksiShadow(args) => {
            let RunSaksiShadowArgs {
                db,
                start_date,
                end_date,
                decision_time,
                equity_idr,
                horizon_bars,
                rules_config,
                cost_model_config,
                market_profile_config,
                event_gate_config,
                team,
            } = *args;
            let params = RunSaksiShadowParams {
                start_date,
                end_date,
                decision_time,
                equity_idr: decimal_to_canonical_text(&equity_idr),
                horizon_bars,
                rules_config: path_string(&rules_config)?,
                cost_model_config: path_string(&cost_model_config)?,
                market_profile_config: path_string(&market_profile_config)?,
                event_gate_config: path_string(&event_gate_config)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![
                format!("db:{}", db.display()),
                format!("config:{}", params.rules_config),
                format!("config:{}", params.cost_model_config),
                format!("config:{}", params.market_profile_config),
                format!("config:{}", params.event_gate_config),
            ];
            run_cli_job_command(
                JobType::RunSaksiShadow,
                payload,
                input_refs,
                team.as_deref(),
                Some(&db),
                None,
                &clock,
            )
        }
        Commands::Daemon {
            data_dir,
            db_file,
            poll_ms,
        } => aiges_worker::daemon::run_daemon(&data_dir, &db_file, poll_ms)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() }),
        Commands::StopDaemon { data_dir } => {
            // Only write a stop file when a daemon/recorder holds `engine.ready` (meaning it has
            // cleared any stale stop file and is listening for `engine.stop`, AUD-P0-WORKER-29).
            if !aiges_worker::instance_lock::is_ready_held(&data_dir) {
                if aiges_worker::instance_lock::is_held(&data_dir) {
                    return Err(format!(
                        "engine lock is held for data directory '{}', but no engine is ready to \
                         accept stop requests (holder is either not a daemon/recorder or is still \
                         starting); refusing to write stop file",
                        data_dir.display()
                    )
                    .into());
                }
                return Err(format!(
                    "no engine is running for data directory '{}'; nothing to stop",
                    data_dir.display()
                )
                .into());
            }
            let stop_file = aiges_worker::daemon::request_stop(&data_dir)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "stop_requested": true,
                    "stop_file": stop_file.display().to_string(),
                    "lock_present": true,
                }))?
            );
            Ok(())
        }
        Commands::SubmitJob(args) => {
            let SubmitJobArgs {
                db,
                job_type,
                params_json,
                params_file,
                input_refs,
                idempotency_key,
                priority,
                priority_reason,
                requester,
                timeout_seconds,
                max_attempts,
                team,
            } = *args;
            run_submit_job(
                db,
                job_type,
                params_json,
                params_file,
                input_refs,
                idempotency_key,
                priority,
                priority_reason,
                requester,
                timeout_seconds,
                max_attempts,
                team,
            )
        }
        Commands::JobStatus { db, job_id } => run_job_status(db, job_id),
        Commands::BackfillBinance(args) => {
            let BackfillBinanceArgs {
                symbols,
                interval,
                from,
                to,
                db,
                report_out,
            } = *args;
            run_backfill_binance(db, symbols, interval, from, to, report_out, &clock)
        }
        Commands::IntradaySummary(args) => {
            let IntradaySummaryArgs {
                db,
                instrument,
                timeframe,
                provider,
                category,
            } = *args;
            run_intraday_summary(db, instrument, timeframe, provider, category)
        }
        Commands::DeriveDailyBars(args) => {
            let DeriveDailyBarsArgs {
                db,
                provider,
                instrument,
                day_boundary_utc,
                weekend_rule,
                calendar_config,
                now_utc,
                algorithm_version,
            } = *args;
            run_derive_daily_bars(
                db,
                provider,
                instrument,
                day_boundary_utc,
                weekend_rule,
                calendar_config,
                now_utc,
                algorithm_version,
                &clock,
            )
        }
        Commands::RebuildFromRaw {
            source_db,
            target_db,
            raw_dir,
        } => {
            let summary =
                runner::rebuild_db_from_raw_payloads(&source_db, &target_db, raw_dir.as_deref())
                    .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        Commands::MarketClockStatus { db, at_utc } => {
            let store = aiges_storage::SqliteMarketStore::open(&db)?;
            let eval_at = match at_utc {
                Some(raw) => aiges_domain::utc_from_text(&raw)?,
                None => chrono::Utc::now(),
            };
            let venues = store.load_registered_venue_ids()?;
            let calendars = store.load_venue_calendars()?;
            let entries =
                aiges_domain::evaluate_all_registered_venues(&venues, eval_at, &calendars);
            println!("{}", serde_json::to_string_pretty(&entries)?);
            Ok(())
        }
        Commands::RecordTicks(args) => {
            let RecordTicksArgs {
                data_dir,
                db_file,
                active_instruments,
                discovery_instruments,
                max_active,
                max_discovery,
                buffer_seconds,
                duration_sec,
                simulate_disconnects,
                holidays_config,
                summary_out,
            } = *args;
            let cfg = aiges_data::recorder::RecorderConfig {
                max_active_instruments: max_active,
                max_discovery_instruments: max_discovery,
                pre_signal_buffer_seconds: buffer_seconds,
                ..Default::default()
            };
            let params = aiges_worker::recorder_runner::RecorderRunParams {
                data_dir,
                db_file,
                active_instruments,
                discovery_instruments,
                config: cfg,
                duration_sec,
                simulate_disconnects,
                holidays_config,
                summary_out,
            };
            let summary = aiges_worker::recorder_runner::run_price_recorder(params)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        Commands::ServiceRun {
            data_dir,
            db_file,
            poll_ms,
        } => run_service_run(data_dir, db_file, poll_ms),
        Commands::ServiceInstall { data_dir } => run_service_install(data_dir),
        Commands::ServiceUninstall => run_service_uninstall(),
        Commands::TeamRegister(args) => {
            let TeamRegisterArgs {
                db,
                team_id,
                role,
                market_class,
                venues,
                instruments,
                permissions,
                rules_version,
                max_concurrent_jobs,
                actor,
                reason,
            } = *args;
            let role = TeamRole::parse(&role)?;
            let market_class = MarketClass::parse(&market_class)?;
            let mut parsed_perms = Vec::with_capacity(permissions.len());
            for p in &permissions {
                parsed_perms.push(TeamPermission::parse(p)?);
            }
            let now = clock.now();
            let record = TeamRecord {
                team_id,
                role,
                market_class,
                allowed_venues: venues,
                allowed_instruments: instruments,
                permissions: parsed_perms,
                lifecycle: TeamLifecycle::Registered,
                rules_version,
                max_concurrent_jobs,
                last_heartbeat_at: None,
                registered_at: now,
                updated_at: now,
            };
            let mut store = SqliteMarketStore::open(&db)?;
            store.register_team(&record, &actor, &reason)?;
            println!("{}", serde_json::to_string_pretty(&record)?);
            Ok(())
        }
        Commands::TeamList { db } => {
            let store = SqliteMarketStore::open(&db)?;
            let teams = store.list_teams()?;
            println!("{}", serde_json::to_string_pretty(&teams)?);
            Ok(())
        }
        Commands::TeamStart(args) => {
            let TeamStartArgs {
                db,
                team_id,
                actor,
                reason,
            } = *args;
            let mut store = SqliteMarketStore::open(&db)?;
            let updated = store.transition_team_lifecycle(
                &team_id,
                TeamLifecycle::Active,
                &actor,
                &reason,
                clock.now(),
            )?;
            println!("{}", serde_json::to_string_pretty(&updated)?);
            Ok(())
        }
        Commands::TeamStop(args) => {
            let TeamStopArgs {
                db,
                team_id,
                retire,
                actor,
                reason,
            } = *args;
            let target = if retire {
                TeamLifecycle::Retired
            } else {
                TeamLifecycle::Paused
            };
            let mut store = SqliteMarketStore::open(&db)?;
            let updated =
                store.transition_team_lifecycle(&team_id, target, &actor, &reason, clock.now())?;
            println!("{}", serde_json::to_string_pretty(&updated)?);
            Ok(())
        }
        Commands::TeamLimit(args) => {
            let TeamLimitArgs {
                db,
                team_id,
                max_concurrent_jobs,
                actor,
                reason,
            } = *args;
            let mut store = SqliteMarketStore::open(&db)?;
            let updated = store.update_team_limit(
                &team_id,
                max_concurrent_jobs,
                &actor,
                &reason,
                clock.now(),
            )?;
            println!("{}", serde_json::to_string_pretty(&updated)?);
            Ok(())
        }
        Commands::ServeTrading(args) => aiges_worker::api::orders::run_serve_trading_cli(*args)
            .map_err(|e| -> Box<dyn std::error::Error> { e }),
        Commands::ServeApi {
            db,
            port,
            web_dir,
            session_idle_seconds,
            session_absolute_seconds,
        } => {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            rt.block_on(aiges_worker::api::serve_with_session_limits(
                db,
                port,
                web_dir,
                session_idle_seconds,
                session_absolute_seconds,
            ))
            .map_err(|e| -> Box<dyn std::error::Error> {
                Box::new(std::io::Error::other(e.to_string()))
            })
        }
        Commands::ApiDevice(args) => run_api_device(args, &clock),
        Commands::KillSwitch(args) => run_kill_switch(args, &clock),
        Commands::AccountSafety(args) => run_account_safety(args, &clock),
    }
}

fn parse_cli_origin(raw: &str) -> Result<AuthorizationOrigin, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "manual" => Ok(AuthorizationOrigin::Manual),
        "bot" => Ok(AuthorizationOrigin::Bot),
        "worker" => Ok(AuthorizationOrigin::Worker),
        "ai" => Ok(AuthorizationOrigin::Ai),
        "mcp" => Ok(AuthorizationOrigin::Mcp),
        "l2_approval" => Ok(AuthorizationOrigin::L2Approval),
        _ => Err(format!(
            "invalid --origin '{raw}'; expected MANUAL, bot, worker, ai, mcp, or l2_approval"
        )
        .into()),
    }
}

fn run_account_safety(
    args: AccountSafetyArgs,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    match args.action {
        AccountSafetyAction::Status {
            db,
            account_id,
            max_age,
        } => {
            let account_id = validate_safe_id("account_id", &account_id)?;
            let store = SqliteMarketStore::open(&db)?;
            let report = store.query_account_safety_status(&account_id, clock.now(), max_age)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        AccountSafetyAction::ActivateEntry {
            db,
            account_id,
            actor,
            reason,
            origin,
        } => {
            let parsed_origin = parse_cli_origin(&origin)?;
            let mut store = SqliteMarketStore::open(&db)?;
            let ev = store.activate_entry(&account_id, parsed_origin, &actor, &reason, clock)?;
            println!("{}", serde_json::to_string_pretty(&ev)?);
            Ok(())
        }
        AccountSafetyAction::DeactivateEntry {
            db,
            account_id,
            actor,
            reason,
            origin,
        } => {
            let parsed_origin = parse_cli_origin(&origin)?;
            let mut store = SqliteMarketStore::open(&db)?;
            let ev = store.deactivate_entry(&account_id, parsed_origin, &actor, &reason, clock)?;
            println!("{}", serde_json::to_string_pretty(&ev)?);
            Ok(())
        }
        AccountSafetyAction::AcknowledgePosition {
            db,
            account_id,
            position_id,
            kind,
            direction,
            volume,
            stop_loss,
            actor,
            reason,
            origin,
        } => {
            let parsed_origin = parse_cli_origin(&origin)?;
            let parsed_kind = match kind.trim().to_ascii_lowercase().as_str() {
                "external" => PositionAckKind::External,
                "divergence" => PositionAckKind::Divergence,
                other => {
                    return Err(format!(
                        "invalid --kind '{other}'; expected 'external' or 'divergence'"
                    )
                    .into());
                }
            };
            let parsed_dir = OrderDirection::parse(&direction.trim().to_ascii_lowercase())
                .ok_or_else(|| {
                    format!("invalid --direction '{direction}'; expected 'long' or 'short'")
                })?;
            let parsed_vol: Decimal = volume
                .trim()
                .parse()
                .map_err(|e| format!("invalid --volume '{volume}': {e}"))?;
            let parsed_sl: Option<Decimal> = match stop_loss {
                Some(raw) => Some(
                    raw.trim()
                        .parse()
                        .map_err(|e| format!("invalid --stop-loss '{raw}': {e}"))?,
                ),
                None => None,
            };
            let mut store = SqliteMarketStore::open(&db)?;
            let ev = store.acknowledge_broker_position(
                &PositionAckRequest {
                    account_id,
                    broker_position_id: position_id,
                    kind: parsed_kind,
                    direction: parsed_dir,
                    volume: parsed_vol,
                    stop_loss: parsed_sl,
                    origin: parsed_origin,
                    actor,
                    reason_detail: reason,
                },
                clock,
            )?;
            println!("{}", serde_json::to_string_pretty(&ev)?);
            Ok(())
        }
        AccountSafetyAction::Run {
            db,
            account_id,
            interval,
            once,
            drawdown_config,
            max_age,
            actor,
        } => {
            let account_id = validate_safe_id("account_id", &account_id)?;
            let actor = validate_non_empty_text("actor", &actor)?;
            if interval == 0 {
                return Err("--interval must be >= 1 second".into());
            }
            if max_age <= 0 {
                return Err("--max-age must be >= 1 second".into());
            }

            // One live instance per canonical DB directory.
            let (canon_db, canon_dir) = canonicalize_db_path(&db)?;
            let _lock = InstanceLock::acquire(&canon_dir)?;
            let _ = clear_stale_stop_file(&canon_dir)?;

            let mut store = SqliteMarketStore::open(&canon_db)?;
            let pid = std::process::id();
            let run_id = format!("asrun-{}-{pid}", clock.now().timestamp_micros());
            store.register_engine_run(&run_id, pid, &actor, clock)?;

            // Load mandatory drawdown limits TOML (no hidden default).
            let drawdown_limits: Option<DrawdownLimits> = match drawdown_config {
                Some(path) => {
                    let raw = fs::read_to_string(&path).map_err(|e| {
                        format!("failed to read --drawdown-config '{}': {e}", path.display())
                    })?;
                    Some(DrawdownLimits::from_toml_str(&raw)?)
                }
                None => None,
            };

            if drawdown_limits.is_none() {
                let rec_id = format!("rec-{}-{}", account_id, clock.now().timestamp_micros());
                let report = record_failed_reconciliation_cycle(
                    &mut store,
                    &rec_id,
                    &account_id,
                    &run_id,
                    false,
                    aiges_domain::ReconciliationFindingKind::DrawdownLimitsNotConfigured,
                    "drawdown_limits_not_configured: --drawdown-config is required before entries may open",
                    &actor,
                    clock,
                )?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if once {
                    return Err("drawdown_limits_not_configured".into());
                }
            }

            // Build broker adapter from environment variables ONLY (never print secrets).
            let env_map: std::collections::HashMap<String, String> = std::env::vars().collect();
            let adapter_res = ExnessCredentials::from_map(&env_map)
                .map_err(|e| format!("exness credentials unavailable from env: {e}"))
                .and_then(|creds| {
                    ExnessExecutionAdapter::new(&account_id, creds)
                        .map_err(|e| format!("broker adapter initialization failed: {e}"))
                });
            let adapter = match adapter_res {
                Ok(a) => a,
                Err(err_detail) => {
                    if drawdown_limits.is_some() {
                        let rec_id =
                            format!("rec-{}-{}", account_id, clock.now().timestamp_micros());
                        let report = record_failed_reconciliation_cycle(
                            &mut store,
                            &rec_id,
                            &account_id,
                            &run_id,
                            true,
                            ReconciliationFindingKind::BrokerReadFailed,
                            &err_detail,
                            &actor,
                            clock,
                        )?;
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    }
                    return Err(err_detail.into());
                }
            };

            let stop_path = canon_dir.join(STOP_FILE_NAME);
            let mut cycle_seq: u64 = 1;
            loop {
                let rec_id = format!(
                    "rec-{}-{}-{cycle_seq}",
                    account_id,
                    clock.now().timestamp_micros()
                );
                cycle_seq = cycle_seq.saturating_add(1);
                let report = run_reconciliation_cycle(
                    &mut store,
                    &adapter,
                    &rec_id,
                    &account_id,
                    &run_id,
                    drawdown_limits.as_ref(),
                    &actor,
                    clock,
                )?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if once {
                    if report.run.status != ReconciliationStatus::Clean {
                        return Err(format!(
                            "reconciliation cycle finished with status {}",
                            report.run.status.as_str()
                        )
                        .into());
                    }
                    return Ok(());
                }
                if stop_path.exists() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_secs(interval));
                if stop_path.exists() {
                    return Ok(());
                }
            }
        }
    }
}

fn run_api_device(
    args: ApiDeviceArgs,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    match args.action {
        ApiDeviceAction::Add { db, label } => {
            if !db.is_file() {
                return Err(format!("database '{}' does not exist", db.display()).into());
            }
            let device_id = format!("dev-{}", aiges_worker::api::auth::generate_secret_hex(8));
            let token = aiges_worker::api::auth::generate_secret_hex(32);
            let token_hash = hash_api_device_token(&token);
            let mut store = SqliteMarketStore::open(&db)?;
            let summary = add_api_device(
                &mut store,
                &device_id,
                &label,
                &token_hash,
                "cli:owner",
                clock.now(),
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "device_id": summary.device_id,
                    "label": summary.label,
                    "created_at": summary.created_at,
                    "token": token,
                    "note": "token ditampilkan sekali; simpan sekarang, DB hanya menyimpan hash",
                }))?
            );
            Ok(())
        }
        ApiDeviceAction::List { db } => {
            let store = SqliteMarketStore::open_existing_read_only(&db)?;
            let devices = list_api_devices(&store)?;
            println!("{}", serde_json::to_string_pretty(&devices)?);
            Ok(())
        }
        ApiDeviceAction::Revoke { db, device_id } => {
            if !db.is_file() {
                return Err(format!("database '{}' does not exist", db.display()).into());
            }
            let mut store = SqliteMarketStore::open(&db)?;
            let summary = revoke_api_device(&mut store, &device_id, "cli:owner", clock.now())?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
    }
}

fn run_kill_switch(
    args: KillSwitchArgs,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    match args.action {
        KillSwitchAction::Status { db, scope } => {
            let parsed_scope = KillSwitchScope::parse_cli_scope(&scope)?;
            let report = inspect_kill_switch_status_from_path(&db, &parsed_scope, 1_000);
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        KillSwitchAction::On {
            db,
            scope,
            reason,
            actor,
            trigger,
        } => {
            let parsed_scope = KillSwitchScope::parse_cli_scope(&scope)?;
            let reason_detail = validate_non_empty_text("reason", reason.as_deref().unwrap_or(""))?;
            let actor = validate_non_empty_text("actor", actor.as_deref().unwrap_or(""))?;
            let (trigger_source, reason_code) = match trigger.trim() {
                "manual" => (KillSwitchTriggerSource::Manual, REASON_MANUAL_ACTIVATION),
                "drawdown_limit" => (KillSwitchTriggerSource::Automatic, REASON_DRAWDOWN_LIMIT),
                other => {
                    return Err(format!(
                        "invalid --trigger '{other}'; expected 'manual' or 'drawdown_limit'"
                    )
                    .into());
                }
            };
            let mut store = SqliteMarketStore::open(&db)?;
            let report = store.activate_kill_switch(
                &parsed_scope,
                trigger_source,
                reason_code,
                &reason_detail,
                &actor,
                clock,
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        KillSwitchAction::Off {
            db,
            scope,
            reason,
            actor,
        } => {
            let parsed_scope = KillSwitchScope::parse_cli_scope(&scope)?;
            let reason_detail = validate_non_empty_text("reason", reason.as_deref().unwrap_or(""))?;
            let actor = validate_non_empty_text("actor", actor.as_deref().unwrap_or(""))?;
            let mut store = SqliteMarketStore::open(&db)?;
            let report =
                store.deactivate_kill_switch(&parsed_scope, &reason_detail, &actor, clock)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if let Some(ref notice) = report.drawdown_notice {
                eprintln!("NOTICE: {notice}");
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_submit_job(
    db: PathBuf,
    job_type: String,
    params_json: Option<String>,
    params_file: Option<PathBuf>,
    input_refs: Vec<String>,
    idempotency_key: String,
    priority: u32,
    priority_reason: String,
    requester: String,
    timeout_seconds: u32,
    max_attempts: u32,
    team: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if idempotency_key.starts_with(runner::CLI_IDEMPOTENCY_KEY_PREFIX) {
        return Err(format!(
            "idempotency_key '{}' uses reserved prefix '{}' (reserved for internal one-shot CLI jobs)",
            idempotency_key,
            runner::CLI_IDEMPOTENCY_KEY_PREFIX
        )
        .into());
    }
    let job_type = JobType::parse(&job_type)?;
    let raw_json_text = match (params_json, params_file) {
        (Some(json), None) => json,
        (None, Some(path)) => {
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("failed to read --params-file '{}': {e}", path.display()))?;
            // PowerShell 5.1 `Set-Content -Encoding utf8` prepends a UTF-8 BOM (`\u{feff}`).
            content
                .strip_prefix('\u{feff}')
                .unwrap_or(&content)
                .to_string()
        }
        (None, None) => {
            return Err(
                "either --params-json or --params-file must be provided (mutually exclusive)"
                    .into(),
            )
        }
        (Some(_), Some(_)) => {
            return Err("--params-json and --params-file are mutually exclusive".into())
        }
    };
    let raw_payload: serde_json::Value = serde_json::from_str(&raw_json_text)?;
    // Fail closed on a payload that does not match the job type's contract, and normalize
    // it so the recorded payload hash matches what the runner will deserialize.
    let payload = match job_type {
        JobType::IngestBei => {
            serde_json::to_value(serde_json::from_value::<IngestBeiParams>(raw_payload)?)?
        }
        JobType::VerifyReproducibility => serde_json::to_value(serde_json::from_value::<
            VerifyReproducibilityParams,
        >(raw_payload)?)?,
        JobType::RunResearchBaseline => serde_json::to_value(serde_json::from_value::<
            RunResearchBaselineParams,
        >(raw_payload)?)?,
        JobType::RunEwmacStrategy => serde_json::to_value(serde_json::from_value::<
            runner::RunEwmacStrategyParams,
        >(raw_payload)?)?,
        JobType::RunSaksiShadow => {
            serde_json::to_value(serde_json::from_value::<RunSaksiShadowParams>(raw_payload)?)?
        }
        JobType::BackfillProviderBars => serde_json::to_value(serde_json::from_value::<
            BackfillProviderBarsParams,
        >(raw_payload)?)?,
    };
    let (market, instruments) = runner::derive_job_scope_market_and_instruments(job_type, &payload)
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    let clock = SystemClock;
    let submitted = if job_type.required_permission().is_some() {
        let team_id = team
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!(
                    "job_type '{}' requires --team <team_id> (FR-BOT-04)",
                    job_type.as_str()
                )
            })?
            .to_string();
        let market_class = runner::resolve_research_market_class(job_type, &payload)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        let new_job = NewJob {
            job_type,
            scope: JobScope {
                market,
                instruments,
                team: team_id.clone(),
                role: "operator-submitted".to_string(),
                priority,
                priority_reason,
                requester,
            },
            input_refs,
            idempotency_key,
            payload,
            scheduled_at: None,
            deadline: None,
            timeout_seconds,
            max_attempts,
        };
        let mut store = SqliteMarketStore::open(&db)?;
        match store.submit_research_job(
            &new_job,
            &team_id,
            market_class,
            runner::resolve_research_venue(job_type),
            InvocationMode::DirectUser,
            clock.now(),
        )? {
            ResearchJobSubmitOutcome::Admitted(sub) => *sub,
            ResearchJobSubmitOutcome::Rejected {
                reason_code,
                detail,
            } => {
                return Err(format!("job admission rejected ({reason_code}): {detail}").into());
            }
        }
    } else {
        if team.is_some() {
            return Err(format!(
                "--team is not allowed for non-research job_type '{}'",
                job_type.as_str()
            )
            .into());
        }
        let new_job = NewJob {
            job_type,
            scope: JobScope {
                market,
                instruments,
                team: "research".to_string(),
                role: "operator-submitted".to_string(),
                priority,
                priority_reason,
                requester,
            },
            input_refs,
            idempotency_key,
            payload,
            scheduled_at: None,
            deadline: None,
            timeout_seconds,
            max_attempts,
        };
        let mut store = SqliteMarketStore::open(&db)?;
        store.submit_job(&new_job, clock.now())?
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "job_id": submitted.job.job_id,
            "created": submitted.created,
            "status": submitted.job.status,
            "job_type": submitted.job.job_type,
            "team_id": submitted.job.team_id,
            "payload_hash_sha256": submitted.job.payload_hash_sha256,
        }))?
    );
    Ok(())
}

fn run_job_status(db: PathBuf, job_id: String) -> Result<(), Box<dyn std::error::Error>> {
    let job_id = JobId::new(&job_id)?;
    let store = SqliteMarketStore::open(&db)?;
    let job = store
        .get_job(&job_id)?
        .ok_or_else(|| format!("job '{job_id}' not found in '{}'", db.display()))?;
    let reports = store.load_reports_for_job(&job_id)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "job": job,
            "report_count": reports.len(),
            "reports": reports,
        }))?
    );
    Ok(())
}

fn normalize_utc_bound(raw: &str, is_end: bool) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty UTC bound".to_string());
    }
    if trimmed.contains('T') {
        // Validate RFC 3339 and normalize to UTC Z form.
        let dt = aiges_domain::utc_from_text(trimmed).map_err(|e| e.to_string())?;
        Ok(aiges_domain::utc_to_text(&dt))
    } else {
        let date = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
            .map_err(|e| format!("invalid date '{trimmed}': {e}"))?;
        let suffix = if is_end { "T23:59:59Z" } else { "T00:00:00Z" };
        Ok(format!("{date}{suffix}"))
    }
}

fn run_backfill_binance(
    db: PathBuf,
    symbols: String,
    interval: String,
    from: String,
    to: Option<String>,
    report_out: Option<PathBuf>,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    let syms: Vec<String> = symbols
        .split(',')
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    if syms.is_empty() {
        return Err("--symbols must contain at least one symbol".into());
    }
    let from_norm = normalize_utc_bound(&from, false)?;
    let to_norm = match to {
        Some(raw) => normalize_utc_bound(&raw, true)?,
        None => aiges_domain::utc_to_text(&clock.now()),
    };
    let (_lock, canon_db) = lock_for_db(&db)?;
    let mut store = SqliteMarketStore::open(&canon_db)?;
    let mut results: Vec<serde_json::Value> = Vec::new();
    for sym in &syms {
        let params = BackfillProviderBarsParams {
            provider: "binance".to_string(),
            instrument: sym.clone(),
            timeframe: interval.clone(),
            from: from_norm.clone(),
            to: to_norm.clone(),
            count_per_page: 1000,
            calendar_config_path: None,
        };
        let payload = serde_json::to_value(&params)?;
        let input_refs = vec![
            "provider:binance:venue:BINANCE".to_string(),
            format!("symbol:{sym}"),
        ];
        let outcome = runner::run_cli_job(
            JobType::BackfillProviderBars,
            payload,
            input_refs,
            &mut store,
            clock,
        )
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        let val: serde_json::Value = serde_json::from_str(&outcome.output_json)?;
        results.push(val);
    }
    let combined = serde_json::json!({
        "provider": "binance",
        "venue": "BINANCE",
        "interval": interval,
        "from_utc": from_norm,
        "to_utc": to_norm,
        "symbols": syms,
        "results": results,
    });
    let text = serde_json::to_string_pretty(&combined)?;
    if let Some(out_path) = report_out {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&out_path, format!("{text}\n"))?;
    }
    println!("{text}");
    Ok(())
}

fn run_intraday_summary(
    db: PathBuf,
    instrument: Option<String>,
    timeframe: String,
    provider: String,
    _category: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let store = SqliteMarketStore::open(&db)?;
    let db_digest = store.intraday_db_canonical_digest()?;
    let db_market_data_digest = store.intraday_db_market_data_digest()?;
    let instrument_summary = if let Some(sym) = instrument {
        let (norm_symbol, listing_id) = match provider.trim().to_ascii_lowercase().as_str() {
            "binance" => aiges_data::providers::binance::binance_spot_listing_id(&sym)?,
            "exness" => aiges_data::providers::exness::exness_listing_id(&sym)?,
            other => {
                return Err(
                    format!("unsupported provider '{other}' (expected exness|binance)").into(),
                )
            }
        };
        Some(store.intraday_bars_summary(&listing_id, &norm_symbol, &timeframe)?)
    } else {
        None
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "db_canonical_digest_version": aiges_storage::INTRADAY_DB_CANONICAL_DIGEST_VERSION,
            "db_canonical_digest_sha256": db_digest,
            "db_market_data_digest_version": aiges_storage::INTRADAY_DB_MARKET_DATA_DIGEST_VERSION,
            "db_market_data_digest_sha256": db_market_data_digest,
            "instrument_summary": instrument_summary,
        }))?
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_derive_daily_bars(
    db: PathBuf,
    provider: String,
    instrument: String,
    day_boundary_utc: String,
    weekend_rule: String,
    calendar_config: Option<PathBuf>,
    now_utc: Option<String>,
    algorithm_version: String,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    use aiges_data::derived_bars::{
        derive_daily_bars_with_stored_v1, DayBoundaryUtc, H1BarVersionInput, WeekendRule,
        DERIVED_CALENDAR_NOT_APPLICABLE,
    };
    use aiges_data::providers::exness::{ExnessGapSchedule, HistoricalGapCalendar};
    use aiges_domain::config::VENUE_CALENDAR_EXNESS_DEFAULT_PATH;
    use aiges_domain::load_venue_holidays_config;
    use aiges_storage::{
        NewDerivedDailyBar, DERIVED_DAILY_FULL_DIGEST_VERSION,
        DERIVED_DAILY_MARKET_DATA_DIGEST_VERSION,
    };
    use std::collections::BTreeMap;

    let boundary = DayBoundaryUtc::parse(&day_boundary_utc)?;
    let rule = WeekendRule::parse(&weekend_rule)?;
    let alg = algorithm_version.trim();
    if alg.is_empty() {
        return Err("algorithm_version must not be empty".into());
    }
    let wall_now = clock.now();
    let eval_now = match now_utc {
        Some(raw) => aiges_domain::utc_from_text(&raw)?,
        None => wall_now,
    };
    if eval_now > wall_now {
        return Err(format!(
            "--now-utc {} is in the future; a day that has not ended must not produce a bar",
            aiges_domain::utc_to_text(&eval_now)
        )
        .into());
    }
    if !db.exists() {
        return Err(format!("database file '{}' does not exist", db.display()).into());
    }
    let (norm_symbol, listing_id) = match provider.trim().to_ascii_lowercase().as_str() {
        "binance" => aiges_data::providers::binance::binance_spot_listing_id(&instrument)?,
        "exness" => aiges_data::providers::exness::exness_listing_id(&instrument)?,
        other => {
            return Err(format!("unsupported provider '{other}' (expected exness|binance)").into())
        }
    };

    let (_lock, canon_db) = lock_for_db(&db)?;
    let mut store = SqliteMarketStore::open(&canon_db)?;
    let registration = store
        .load_stored_instrument_registration(&listing_id)?
        .ok_or_else(|| {
            format!(
                "instrument '{}' (listing_id '{}') is not registered in '{}'",
                norm_symbol,
                listing_id.as_str(),
                canon_db.display()
            )
        })?;
    let market_class = registration.instrument.market_class;
    rule.validate_for_market_class(market_class)?;

    let stored_h1 = store.load_intraday_bar_versions(&listing_id, "H1")?;
    if stored_h1.is_empty() {
        return Err(format!(
            "no H1 intraday_bars found for instrument '{}' (listing_id '{}')",
            norm_symbol,
            listing_id.as_str()
        )
        .into());
    }

    let (calendar_version, calendar_sha256, gap_schedule) = match market_class {
        MarketClass::Crypto => (
            DERIVED_CALENDAR_NOT_APPLICABLE.to_string(),
            DERIVED_CALENDAR_NOT_APPLICABLE.to_string(),
            None,
        ),
        MarketClass::Forex => {
            let cal_path = if let Some(p) = calendar_config {
                p
            } else {
                let default_path = PathBuf::from(VENUE_CALENDAR_EXNESS_DEFAULT_PATH);
                if default_path.exists() {
                    default_path
                } else if let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
                    let ws_path = PathBuf::from(manifest_dir)
                        .join("../..")
                        .join(VENUE_CALENDAR_EXNESS_DEFAULT_PATH);
                    if ws_path.exists() {
                        ws_path
                    } else {
                        return Err(format!(
                            "missing required venue calendar config for forex (pass --calendar-config; default '{VENUE_CALENDAR_EXNESS_DEFAULT_PATH}' not found)"
                        )
                        .into());
                    }
                } else {
                    return Err(format!(
                        "missing required venue calendar config for forex (pass --calendar-config; default '{VENUE_CALENDAR_EXNESS_DEFAULT_PATH}' not found)"
                    )
                    .into());
                }
            };
            let cfg = load_venue_holidays_config(&cal_path)?;
            let cal = HistoricalGapCalendar::from_venue_calendar_config(&norm_symbol, &cfg);
            let min_date = stored_h1
                .iter()
                .map(|r| r.period_start.date_naive())
                .min()
                .expect("stored_h1 checked non-empty");
            let max_date = stored_h1
                .iter()
                .map(|r| r.period_start.date_naive())
                .max()
                .expect("stored_h1 checked non-empty");
            cal.validate_date_range(min_date, max_date)?;
            (
                cfg.version,
                cfg.sha256,
                Some(ExnessGapSchedule::Historical(cal)),
            )
        }
        other => {
            return Err(format!(
                "unsupported market_class '{}' for derive-daily-bars",
                other.as_str()
            )
            .into());
        }
    };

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
    let stored_v1_inputs = store.load_derived_daily_first_version_inputs(
        &listing_id,
        &boundary_txt,
        &rule_txt,
        alg,
        &calendar_sha256,
    )?;

    let report = derive_daily_bars_with_stored_v1(
        &listing_id,
        market_class,
        boundary,
        rule,
        alg,
        gap_schedule.as_ref(),
        eval_now,
        &inputs,
        &stored_v1_inputs,
    )?;

    let mut missing_hours_total = 0usize;
    let mut missing_hours_by_basis: BTreeMap<String, usize> = BTreeMap::new();
    let chains: Vec<Vec<NewDerivedDailyBar>> = report
        .series
        .iter()
        .map(|chain| {
            if let Some(latest) = chain.versions.last() {
                missing_hours_total += latest.missing_hours_utc.len();
                *missing_hours_by_basis
                    .entry(chain.price_basis.as_str().to_string())
                    .or_insert(0) += latest.missing_hours_utc.len();
            }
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
                    calendar_version: calendar_version.clone(),
                    calendar_sha256: calendar_sha256.clone(),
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

    let persist = store.persist_derived_daily_bars(&listing_id, &chains, wall_now)?;
    let (bars_by_quality, bars_by_basis_and_quality) = store
        .derived_daily_bar_counts_by_basis_and_quality(
            &listing_id,
            &boundary_txt,
            &rule_txt,
            alg,
            &calendar_sha256,
        )?;
    let invalid_bars_count = bars_by_quality.get("INVALID").copied().unwrap_or(0);
    let digest = store.derived_daily_bars_canonical_digest(
        &listing_id,
        &boundary_txt,
        &rule_txt,
        alg,
        &calendar_sha256,
    )?;
    let full_digest = store.derived_daily_bars_full_digest(
        &listing_id,
        &boundary_txt,
        &rule_txt,
        alg,
        &calendar_sha256,
    )?;
    let market_data_digest = store.derived_daily_bars_market_data_digest(
        &listing_id,
        &boundary_txt,
        &rule_txt,
        alg,
        &calendar_sha256,
    )?;

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "listing_id": listing_id.as_str(),
            "symbol": norm_symbol,
            "provider": provider.trim().to_ascii_lowercase(),
            "market_class": market_class.as_str(),
            "day_boundary_utc": boundary_txt,
            "weekend_rule": rule_txt,
            "algorithm_version": alg,
            "calendar_version": calendar_version,
            "calendar_sha256": calendar_sha256,
            "bars_by_quality": bars_by_quality,
            "bars_by_basis_and_quality": bars_by_basis_and_quality,
            "invalid_bars_count": invalid_bars_count,
            "h1_inputs_used_per_basis": report.h1_inputs_used_per_basis,
            "missing_hours_total": missing_hours_total,
            "missing_hours_by_basis": missing_hours_by_basis,
            "days_without_bar_explained": report.days_without_bar_explained,
            "days_without_bar_unexplained": report.days_without_bar_unexplained,
            "saturday_anomalies_count": report.saturday_anomalies.len(),
            "saturday_anomalies": report.saturday_anomalies,
            "open_days_skipped": report.open_days_skipped,
            "rejected_unclosed_h1_inputs": report.rejected_unclosed_h1_inputs,
            "versions_inserted": persist.versions_inserted,
            "versions_corrected": persist.versions_corrected,
            "versions_unchanged": persist.versions_unchanged,
            "canonical_digest_sha256": digest,
            "full_digest_version": DERIVED_DAILY_FULL_DIGEST_VERSION,
            "full_digest_sha256": full_digest,
            "market_data_digest_version": DERIVED_DAILY_MARKET_DATA_DIGEST_VERSION,
            "market_data_digest_sha256": market_data_digest,
        }))?
    );
    Ok(())
}

#[cfg(windows)]
fn run_service_run(
    data_dir: Option<PathBuf>,
    db_file: String,
    poll_ms: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = aiges_worker::service::ServiceRunConfig {
        data_dir: aiges_worker::service::resolve_data_dir(data_dir),
        db_file,
        poll_ms,
    };
    aiges_worker::service_windows::run_service_dispatcher(config)
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })
}

#[cfg(not(windows))]
fn run_service_run(
    _data_dir: Option<PathBuf>,
    _db_file: String,
    _poll_ms: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    Err("service-run is only available on Windows (Windows Service Control Manager)".into())
}

#[cfg(windows)]
fn run_service_install(data_dir: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = aiges_worker::service::resolve_data_dir(data_dir);
    let outcome = aiges_worker::service_windows::install_service(&data_dir)
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "service_name": outcome.service_name,
            "installed": true,
            "data_dir": outcome.data_dir.display().to_string(),
            "installed_executable": outcome.installed_executable.display().to_string(),
            "account": outcome.account,
            "start_type": outcome.start_type,
            "recovery_actions": outcome.recovery_actions,
        }))?
    );
    Ok(())
}

#[cfg(not(windows))]
fn run_service_install(_data_dir: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    Err("service-install is only available on Windows".into())
}

#[cfg(windows)]
fn run_service_uninstall() -> Result<(), Box<dyn std::error::Error>> {
    let outcome = aiges_worker::service_windows::uninstall_service()
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "service_name": outcome.service_name,
            "uninstalled": outcome.uninstalled,
            "stopped_first": outcome.stopped_first,
            "note": outcome.note,
        }))?
    );
    Ok(())
}

#[cfg(not(windows))]
fn run_service_uninstall() -> Result<(), Box<dyn std::error::Error>> {
    Err("service-uninstall is only available on Windows".into())
}

// ---------------------------------------------------------------------------
// P0B-07 B-08: read-only `validate-signals` recomputation checker
// ---------------------------------------------------------------------------

const EWMAC_DERIVED_BOUNDARY: &str = "00:00";
const EWMAC_DERIVED_WEEKEND_RULE: &str = "merge_sunday_into_monday";

type H1SlotKey = (DateTime<Utc>, BarPriceBasis);
type DerivedSlotKey = (String, NaiveDate, BarPriceBasis);
type SlotVersions = Vec<VersionedRowTiming>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecomputeStatus {
    Reproduced,
    Mismatch,
    Unverifiable,
}

impl RecomputeStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Reproduced => "REPRODUCED",
            Self::Mismatch => "MISMATCH",
            Self::Unverifiable => "UNVERIFIABLE",
        }
    }
}

#[derive(Debug, Clone)]
struct SignalResult {
    signal_id: String,
    instrument: String,
    decision_time: DateTime<Utc>,
    status: RecomputeStatus,
    mismatches: Vec<String>,
    unverifiable: Vec<String>,
}

#[derive(Debug, Default)]
struct ValidationSummary {
    total: usize,
    reproduced: usize,
    mismatch: usize,
    unverifiable: usize,
    role_pre_activation_replay: usize,
    role_forward: usize,
    role_unclassified: usize,
    quotes_total: usize,
    quotes_received_after_reference_time: usize,
    quotes_pre_activation_replay: usize,
    quotes_forward: usize,
}

fn workspace_root_for_configs() -> PathBuf {
    let manifest_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if manifest_root.join("config").is_dir() {
        manifest_root
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
}

struct ConfigFileIndex {
    by_canonical_sha: BTreeMap<String, PathBuf>,
    by_prereg_sha: BTreeMap<String, PathBuf>,
}

impl ConfigFileIndex {
    fn build(root: &Path) -> Self {
        let mut files = Vec::new();
        for dir in [
            root.join("config"),
            root.join("docs").join("research").join("preregistration"),
        ] {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                    files.push(path);
                }
            }
        }
        files.sort();
        let mut by_canonical_sha = BTreeMap::new();
        let mut by_prereg_sha = BTreeMap::new();
        for path in files {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            by_canonical_sha
                .entry(config_sha256(&text))
                .or_insert_with(|| path.clone());
            by_prereg_sha
                .entry(preregistration_sha256_lf(&text))
                .or_insert(path);
        }
        Self {
            by_canonical_sha,
            by_prereg_sha,
        }
    }
}

fn split_version_sha(raw: &str, key: &str) -> Result<(String, String), String> {
    let Some((version, sha)) = raw.rsplit_once(':') else {
        return Err(format!("invalid_config_map_entry:{key}:{raw}"));
    };
    if version.is_empty() || sha.is_empty() {
        return Err(format!("invalid_config_map_entry:{key}:{raw}"));
    }
    Ok((version.to_string(), sha.to_string()))
}

struct LoadedEwmacConfig {
    run_cfg: aiges_domain::EwmacRunConfig,
    cal_cfg: VenueHolidayConfig,
    fc_cfg: ForecastCombinationConfig,
    cm_cfg: CostModel,
    rules_v2: aiges_domain::config::Tier1MasterRulesV2,
    gp_cfg: GapProfileConfig,
    gp_v2_status: String,
    gp_v2_data_cutoff: Option<DateTime<Utc>>,
    spec_entry: InstrumentSpecEntry,
    purpose: EwmacDataPurpose,
    config_map: BTreeMap<String, String>,
    prereg_toml: Option<String>,
    norm_symbol: String,
    gap_schedule: ExnessGapSchedule,
}

fn ewmac_parameters_map_local() -> BTreeMap<String, String> {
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

fn load_config_bundle(
    recorded: &BTreeMap<String, String>,
    index: &ConfigFileIndex,
    instrument: &str,
) -> Result<LoadedEwmacConfig, String> {
    let get = |key: &str| -> Result<(String, String), String> {
        let raw = recorded
            .get(key)
            .ok_or_else(|| format!("config_map_missing:{key}"))?;
        split_version_sha(raw, key)
    };
    let path_for = |key: &str, sha: &str| -> Result<PathBuf, String> {
        index
            .by_canonical_sha
            .get(sha)
            .cloned()
            .ok_or_else(|| format!("config_not_found:{key}:{sha}"))
    };

    let (rv, rs) = get("run_config")?;
    let run_path = path_for("run_config", &rs)?;
    let run_cfg = load_ewmac_run_config(&run_path).map_err(|e| format!("load_run_config:{e}"))?;
    if run_cfg.version != rv || run_cfg.sha256 != rs {
        return Err("config_hash_mismatch:run_config".to_string());
    }
    let purpose = run_cfg.data_purpose;

    let (cv, cs) = get("calendar")?;
    let cal_path = path_for("calendar", &cs)?;
    let cal_cfg =
        load_venue_holidays_config(&cal_path).map_err(|e| format!("load_calendar:{e}"))?;
    if cal_cfg.version != cv || cal_cfg.sha256 != cs {
        return Err("config_hash_mismatch:calendar".to_string());
    }

    let (fv, fs) = get("forecast")?;
    let fc_path = path_for("forecast", &fs)?;
    let fc_cfg =
        load_forecast_combination_config(&fc_path).map_err(|e| format!("load_forecast:{e}"))?;
    if fc_cfg.version != fv || fc_cfg.sha256 != fs {
        return Err("config_hash_mismatch:forecast".to_string());
    }

    let (cmv, cms) = get("cost_model")?;
    let cm_path = path_for("cost_model", &cms)?;
    let cm_cfg = load_cost_model(&cm_path).map_err(|e| format!("load_cost_model:{e}"))?;
    if cm_cfg.version != cmv || cm_cfg.sha256 != cms {
        return Err("config_hash_mismatch:cost_model".to_string());
    }

    let (mr_v, mr_s) = get("master_rules")?;
    let mr_path = path_for("master_rules", &mr_s)?;
    let rules_v2 = aiges_domain::config::load_tier1_master_rules_v2(&mr_path)
        .map_err(|e| format!("load_master_rules:{e}"))?;
    if rules_v2.version != mr_v || rules_v2.sha256 != mr_s {
        return Err("config_hash_mismatch:master_rules".to_string());
    }

    let (gp_v, gp_s) = get("gap_profile")?;
    let gp_path = path_for("gap_profile", &gp_s)?;
    let (gp_cfg, gp_v2_status, gp_v2_data_cutoff) = if purpose == EwmacDataPurpose::Forward {
        let v2 = load_gap_profile_v2(&gp_path).map_err(|e| format!("load_gap_profile_v2:{e}"))?;
        let status = v2.status.clone();
        let cutoff = v2.data_cutoff;
        let flat = v2
            .to_conservative_tier1_gap_profile()
            .map_err(|e| format!("gap_profile_v2_flat:{e}"))?;
        (flat, status, Some(cutoff))
    } else {
        let flat =
            load_gap_profile_config(&gp_path).map_err(|e| format!("load_gap_profile:{e}"))?;
        let status = flat.status.clone();
        (flat, status, None)
    };
    if gp_cfg.version != gp_v || gp_cfg.sha256 != gp_s {
        return Err("config_hash_mismatch:gap_profile".to_string());
    }

    let (iv, is) = get("instrument_specs")?;
    let inst_path = path_for("instrument_specs", &is)?;
    let inst_cfg = load_instrument_spec_config(&inst_path)
        .map_err(|e| format!("load_instrument_specs:{e}"))?;
    if inst_cfg.version != iv || inst_cfg.sha256 != is {
        return Err("config_hash_mismatch:instrument_specs".to_string());
    }

    let (prereg_toml, prereg_id, prereg_sha) = if purpose == EwmacDataPurpose::Forward {
        let (pv, ps) = get("preregistration")?;
        let pp = index
            .by_prereg_sha
            .get(&ps)
            .cloned()
            .ok_or_else(|| format!("config_not_found:preregistration:{ps}"))?;
        let toml = fs::read_to_string(&pp)
            .map_err(|e| format!("read_preregistration:{}:{e}", pp.display()))?;
        let actual = preregistration_sha256_lf(&toml);
        if actual != ps {
            return Err("config_hash_mismatch:preregistration".to_string());
        }
        let doc = parse_preregistration_document_from_str(&toml)
            .map_err(|e| format!("parse_preregistration:{e}"))?;
        if doc.preregistration_id != pv {
            return Err("config_hash_mismatch:preregistration_id".to_string());
        }
        (Some(toml), Some(doc.preregistration_id), Some(actual))
    } else {
        (None, None, None)
    };

    let (norm_symbol, _listing_id) =
        exness_listing_id(instrument).map_err(|e| format!("instrument:{e}"))?;
    validate_ewmac_calendar_instrument(&cal_cfg, &norm_symbol)
        .map_err(|e| format!("calendar_instrument:{e}"))?;
    let spec_entry = inst_cfg
        .find(&norm_symbol)
        .ok_or_else(|| format!("instrument_spec_missing:{norm_symbol}"))?
        .clone();

    let mut config_map = BTreeMap::new();
    config_map.insert(
        "run_config".to_string(),
        format!("{}:{}", run_cfg.version, run_cfg.sha256),
    );
    config_map.insert(
        "calendar".to_string(),
        format!("{}:{}", cal_cfg.version, cal_cfg.sha256),
    );
    config_map.insert(
        "forecast".to_string(),
        format!("{}:{}", fc_cfg.version, fc_cfg.sha256),
    );
    config_map.insert(
        "cost_model".to_string(),
        format!("{}:{}", cm_cfg.version, cm_cfg.sha256),
    );
    config_map.insert(
        "master_rules".to_string(),
        format!("{}:{}", rules_v2.version, rules_v2.sha256),
    );
    config_map.insert(
        "gap_profile".to_string(),
        format!("{}:{}", gp_cfg.version, gp_cfg.sha256),
    );
    config_map.insert(
        "instrument_specs".to_string(),
        format!("{}:{}", inst_cfg.version, inst_cfg.sha256),
    );
    if purpose == EwmacDataPurpose::Forward {
        config_map.insert("data_purpose".to_string(), "forward".to_string());
        config_map.insert(
            "preregistration".to_string(),
            format!(
                "{}:{}",
                prereg_id.expect("forward preregistration id"),
                prereg_sha.expect("forward preregistration sha")
            ),
        );
    }

    let gap_calendar = HistoricalGapCalendar::from_venue_calendar_config(&norm_symbol, &cal_cfg);
    let gap_schedule = ExnessGapSchedule::Historical(gap_calendar);

    Ok(LoadedEwmacConfig {
        run_cfg,
        cal_cfg,
        fc_cfg,
        cm_cfg,
        rules_v2,
        gp_cfg,
        gp_v2_status,
        gp_v2_data_cutoff,
        spec_entry,
        purpose,
        config_map,
        prereg_toml,
        norm_symbol,
        gap_schedule,
    })
}

#[derive(Debug, Clone)]
struct RunFlags {
    warm_up_active: bool,
    warm_up_status: String,
    event_status: EventDecision,
}

fn load_run_flags(store: &SqliteMarketStore, run: &StoredStrategyRun) -> Result<RunFlags, String> {
    let job = store
        .get_job(&run.job_id)
        .map_err(|e| format!("job_lookup_failed:{}:{e}", run.job_id.as_str()))?
        .ok_or_else(|| format!("job_missing:{}", run.job_id.as_str()))?;
    let payload: JobPayload =
        serde_json::from_str(&job.payload_json).map_err(|e| format!("job_payload:{e}"))?;
    let params: RunEwmacStrategyParams =
        serde_json::from_value(payload.parameters).map_err(|e| format!("run_ewmac_params:{e}"))?;
    let warm_up_active = params.warm_up.unwrap_or(false);
    let warm_up_status = if warm_up_active {
        "warm_up_active_input".to_string()
    } else {
        "not_configured".to_string()
    };
    let event_status = if params.event_lockout.unwrap_or(false) {
        EventDecision::Lockout
    } else {
        EventDecision::Warning
    };
    Ok(RunFlags {
        warm_up_active,
        warm_up_status,
        event_status,
    })
}

fn default_run_flags() -> RunFlags {
    RunFlags {
        warm_up_active: false,
        warm_up_status: "not_configured".to_string(),
        event_status: EventDecision::Warning,
    }
}

fn build_forward_proof(
    store: &SqliteMarketStore,
    cfg: &LoadedEwmacConfig,
    h1_cache: &IntradayH1RunCache,
    h1_ids: &[i64],
    run_end_utc: DateTime<Utc>,
) -> Result<PreregisteredForwardOriginProof, String> {
    let toml = cfg
        .prereg_toml
        .as_deref()
        .ok_or_else(|| "missing_preregistration_toml".to_string())?;
    let cutoff = cfg
        .gp_v2_data_cutoff
        .ok_or_else(|| "missing_gap_profile_cutoff".to_string())?;
    let norm = cfg.norm_symbol.clone();
    let swap_mode = cfg.run_cfg.swap_mode;
    let build_input = |provenance| RealForwardAuditInput {
        purpose: EwmacDataPurpose::Forward,
        strategy_id: EWMAC_STRATEGY_ID.to_string(),
        strategy_version: EWMAC_STRATEGY_VERSION.to_string(),
        parameters: ewmac_parameters_map_local(),
        instrument: norm.clone(),
        swap_mode,
        day_boundary_utc: EWMAC_DERIVED_BOUNDARY.to_string(),
        weekend_rule: EWMAC_DERIVED_WEEKEND_RULE.to_string(),
        derived_daily_algorithm: DERIVED_DAILY_ALGORITHM_VERSION.to_string(),
        calendar_version: cfg.cal_cfg.version.clone(),
        calendar_sha256: cfg.cal_cfg.sha256.clone(),
        calendar_valid_from: cfg.cal_cfg.valid_from,
        calendar_valid_to: cfg.cal_cfg.valid_to,
        run_end_utc,
        forecast_version: cfg.fc_cfg.version.clone(),
        forecast_sha256: cfg.fc_cfg.sha256.clone(),
        cost_model_version: cfg.cm_cfg.version.clone(),
        cost_model_sha256: cfg.cm_cfg.sha256.clone(),
        master_rules_version: cfg.rules_v2.version.clone(),
        master_rules_sha256: cfg.rules_v2.sha256.clone(),
        gap_profile_version: cfg.gp_cfg.version.clone(),
        gap_profile_status: cfg.gp_v2_status.clone(),
        gap_profile_sha256: cfg.gp_cfg.sha256.clone(),
        gap_profile_data_cutoff: cutoff,
        instrument_spec: cfg.spec_entry.clone(),
        provenance,
    };
    store
        .verify_preregistered_real_forward_with_h1_cache(toml, h1_cache, h1_ids, build_input)
        .map_err(|e| format!("forward_proof_failed:{e}"))
}

fn json_compact(v: &serde_json::Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "<unserializable>".to_string())
}

fn collect_json_mismatches(
    path: &str,
    stored: &serde_json::Value,
    computed: &serde_json::Value,
    out: &mut Vec<String>,
) {
    match (stored, computed) {
        (serde_json::Value::Object(s_map), serde_json::Value::Object(c_map)) => {
            let mut keys: BTreeSet<&String> = BTreeSet::new();
            keys.extend(s_map.keys());
            keys.extend(c_map.keys());
            for key in keys {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                match (s_map.get(key), c_map.get(key)) {
                    (Some(sv), Some(cv)) => collect_json_mismatches(&child_path, sv, cv, out),
                    (Some(sv), None) => out.push(format!(
                        "{child_path} stored={} computed=<missing>",
                        json_compact(sv)
                    )),
                    (None, Some(cv)) => out.push(format!(
                        "{child_path} stored=<missing> computed={}",
                        json_compact(cv)
                    )),
                    (None, None) => {}
                }
            }
        }
        _ => {
            if stored != computed {
                out.push(format!(
                    "{path} stored={} computed={}",
                    json_compact(stored),
                    json_compact(computed)
                ));
            }
        }
    }
}

fn compare_derived_bar(
    stored: &StoredDerivedDailyBar,
    recomputed: &DerivedDailyBarVersion,
) -> Vec<String> {
    let mut out = Vec::new();
    let label = format!(
        "derived_daily:{}:{}",
        stored.trade_date,
        stored.price_basis.as_str()
    );
    let mut push = |field: &str, s: String, c: String| {
        if s != c {
            out.push(format!("{label}:{field} stored={s} computed={c}"));
        }
    };
    push(
        "period_start",
        format!("{}", stored.period_start),
        format!("{}", recomputed.period_start),
    );
    push(
        "period_end",
        format!("{}", stored.period_end),
        format!("{}", recomputed.period_end),
    );
    push(
        "open",
        format!("{:?}", stored.open),
        format!("{:?}", recomputed.open),
    );
    push(
        "high",
        format!("{:?}", stored.high),
        format!("{:?}", recomputed.high),
    );
    push(
        "low",
        format!("{:?}", stored.low),
        format!("{:?}", recomputed.low),
    );
    push(
        "close",
        format!("{:?}", stored.close),
        format!("{:?}", recomputed.close),
    );
    push(
        "volume",
        format!("{:?}", stored.volume),
        format!("{:?}", recomputed.volume),
    );
    push(
        "volume_kind",
        format!("{:?}", stored.volume_kind),
        format!("{:?}", recomputed.volume_kind),
    );
    push(
        "null_reasons",
        format!("{:?}", stored.null_reasons),
        format!("{:?}", recomputed.null_reasons),
    );
    push(
        "data_quality",
        stored.data_quality.as_str().to_string(),
        recomputed.data_quality.as_str().to_string(),
    );
    push(
        "quality_reason",
        format!("{:?}", stored.quality_reason),
        format!("{:?}", recomputed.quality_reason),
    );
    push(
        "input_bar_count",
        stored.input_bar_count.to_string(),
        recomputed.input_bar_count.to_string(),
    );
    push(
        "expected_slot_count",
        stored.expected_slot_count.to_string(),
        recomputed.expected_slot_count.to_string(),
    );
    push(
        "missing_hours_utc",
        format!("{:?}", stored.missing_hours_utc),
        format!("{:?}", recomputed.missing_hours_utc),
    );
    push(
        "gap_basis",
        format!("{:?}", stored.gap_basis),
        format!("{:?}", recomputed.gap_basis),
    );
    push(
        "input_hash_sha256",
        stored.input_hash_sha256.clone(),
        recomputed.input_hash_sha256.clone(),
    );
    push(
        "input_observation_ids",
        format!("{:?}", stored.input_observation_ids),
        format!("{:?}", recomputed.input_observation_ids),
    );
    push(
        "received_at",
        format!("{}", stored.received_at),
        format!("{}", recomputed.received_at),
    );
    push(
        "available_at",
        format!("{}", stored.available_at),
        format!("{}", recomputed.available_at),
    );
    out
}

fn ewmac_h1_trade_date(period_start: &DateTime<Utc>) -> Option<NaiveDate> {
    use chrono::{Datelike, Weekday};
    let raw_date = period_start.date_naive();
    match raw_date.weekday() {
        Weekday::Sat => None,
        Weekday::Sun => Some(raw_date + chrono::Duration::days(1)),
        _ => Some(raw_date),
    }
}

struct InstrumentValidation {
    results: Vec<SignalResult>,
    roles: Vec<Option<String>>,
    quotes: Vec<(Option<String>, bool, bool)>,
}

#[allow(clippy::too_many_arguments)]
fn validate_instrument_decisions(
    store: &SqliteMarketStore,
    instrument: &str,
    config_index: &ConfigFileIndex,
) -> Result<InstrumentValidation, String> {
    let (norm_symbol, listing_id) =
        exness_listing_id(instrument).map_err(|e| format!("instrument:{e}"))?;
    let decisions = store
        .load_strategy_decisions(EWMAC_STRATEGY_ID, &norm_symbol)
        .map_err(|e| format!("load_decisions:{e}"))?;
    if decisions.is_empty() {
        return Ok(InstrumentValidation {
            results: Vec::new(),
            roles: Vec::new(),
            quotes: Vec::new(),
        });
    }
    let roles_map = store
        .load_strategy_decision_activation_roles(EWMAC_STRATEGY_ID, &norm_symbol)
        .map_err(|e| format!("load_roles:{e}"))?;
    let first_run_map = store
        .load_strategy_decision_first_run_ids(EWMAC_STRATEGY_ID, &norm_symbol)
        .map_err(|e| format!("load_first_runs:{e}"))?;
    let runs = store
        .load_strategy_runs(EWMAC_STRATEGY_ID, &norm_symbol)
        .map_err(|e| format!("load_runs:{e}"))?;
    let mut run_flags: BTreeMap<String, Result<RunFlags, String>> = BTreeMap::new();
    for run in &runs {
        run_flags.insert(run.run_id.clone(), load_run_flags(store, run));
    }
    let max_run_end = runs
        .iter()
        .map(|r| r.range_end_utc)
        .max()
        .unwrap_or_else(|| decisions.last().unwrap().decision_time);

    let h1_raw = store
        .load_intraday_bar_versions(&listing_id, "H1")
        .map_err(|e| format!("load_h1_versions:{e}"))?;
    let derived_raw = store
        .load_derived_daily_bar_versions_for_validation(
            &listing_id,
            EWMAC_DERIVED_BOUNDARY,
            EWMAC_DERIVED_WEEKEND_RULE,
            DERIVED_DAILY_ALGORITHM_VERSION,
        )
        .map_err(|e| format!("load_derived_versions:{e}"))?;

    let mut h1_by_id: BTreeMap<i64, usize> = BTreeMap::new();
    let mut h1_slot_map: BTreeMap<H1SlotKey, SlotVersions> = BTreeMap::new();
    for (i, row) in h1_raw.iter().enumerate() {
        h1_by_id.insert(row.observation_id, i);
        h1_slot_map
            .entry((row.period_start, row.price_basis))
            .or_default()
            .push(VersionedRowTiming {
                row_id: row.observation_id,
                period_end: row.period_end,
                available_at: row.available_at,
                received_at: row.received_at,
                correction_of: row.corrects,
            });
    }
    let h1_slots: Vec<(H1SlotKey, SlotVersions)> = h1_slot_map.into_iter().collect();
    let mut h1_input_by_id: BTreeMap<i64, H1BarInput> = BTreeMap::new();
    for row in &h1_raw {
        if let Some(close) = row.close {
            h1_input_by_id.insert(
                row.observation_id,
                H1BarInput {
                    observation_id: row.observation_id,
                    period_start: row.period_start,
                    period_end: row.period_end,
                    price_basis: row.price_basis,
                    open: row.open,
                    high: row.high,
                    low: row.low,
                    close,
                    data_quality: row.data_quality,
                    received_at: row.received_at,
                },
            );
        }
    }

    let mut derived_by_id: BTreeMap<i64, usize> = BTreeMap::new();
    let mut derived_slot_map: BTreeMap<DerivedSlotKey, SlotVersions> = BTreeMap::new();
    for (i, row) in derived_raw.iter().enumerate() {
        derived_by_id.insert(row.derived_bar_id, i);
        derived_slot_map
            .entry((row.calendar_sha256.clone(), row.trade_date, row.price_basis))
            .or_default()
            .push(VersionedRowTiming {
                row_id: row.derived_bar_id,
                period_end: row.period_end,
                available_at: Some(row.available_at),
                received_at: row.received_at,
                correction_of: row.corrects,
            });
    }
    let derived_slots: Vec<(String, NaiveDate, BarPriceBasis, Vec<VersionedRowTiming>)> =
        derived_slot_map
            .into_iter()
            .map(|((cal_sha, td, basis), timings)| (cal_sha, td, basis, timings))
            .collect();

    let mut bundles: BTreeMap<String, Result<LoadedEwmacConfig, String>> = BTreeMap::new();
    let mut bundle_keys: Vec<String> = Vec::new();
    for dec in &decisions {
        let key = serde_json::to_string(&dec.config_versions_sha256)
            .map_err(|e| format!("config_map_serialize:{e}"))?;
        if !bundles.contains_key(&key) {
            let loaded = load_config_bundle(&dec.config_versions_sha256, config_index, instrument);
            bundles.insert(key.clone(), loaded);
        }
        bundle_keys.push(key);
    }

    let h1_cache = store
        .load_intraday_h1_run_cache(&listing_id)
        .map_err(|e| format!("load_h1_cache:{e}"))?;
    let mut precheck_ids: BTreeSet<i64> = h1_cache.all_observation_ids().into_iter().collect();
    for row in &derived_raw {
        for &id in &row.input_observation_ids {
            precheck_ids.insert(id);
        }
    }
    let precheck_ids: Vec<i64> = precheck_ids.into_iter().collect();

    let mut proofs: BTreeMap<String, Result<PreregisteredForwardOriginProof, String>> =
        BTreeMap::new();
    for (key, bundle_res) in &bundles {
        if let Ok(bundle) = bundle_res {
            if bundle.purpose == EwmacDataPurpose::Forward {
                let proof =
                    build_forward_proof(store, bundle, &h1_cache, &precheck_ids, max_run_end);
                proofs.insert(key.clone(), proof);
            }
        }
    }

    let boundary =
        DayBoundaryUtc::parse(EWMAC_DERIVED_BOUNDARY).map_err(|e| format!("day_boundary:{e}"))?;
    let weekend_rule = WeekendRule::MergeSundayIntoMonday;

    let mut last_direction: Option<aiges_domain::Direction> = None;
    let mut last_signal: Option<aiges_domain::EwmacSignalCandidate> = None;
    let mut exit_seq_state = ExitEventSequenceState {
        last_applied_seq: None,
        position: PositionState::Open,
    };
    let mut prev_date: Option<NaiveDate> = None;
    let mut prev_selected_h1: BTreeMap<(DateTime<Utc>, BarPriceBasis), i64> = BTreeMap::new();
    let mut recomputed_derived_cache: BTreeMap<(NaiveDate, BarPriceBasis), DerivedDailyBarVersion> =
        BTreeMap::new();
    let mut results: Vec<SignalResult> = Vec::new();
    let mut idx = 0usize;

    while idx < decisions.len() {
        let dec = &decisions[idx];
        let decision_date = dec.decision_time.date_naive();
        let mut mismatches: Vec<String> = Vec::new();
        let mut unverifiable: Vec<String> = Vec::new();
        let map_key = &bundle_keys[idx];
        let bundle = match bundles.get(map_key) {
            Some(Ok(b)) => b,
            Some(Err(e)) => {
                for rest in &decisions[idx..] {
                    results.push(SignalResult {
                        signal_id: rest.signal_id.clone(),
                        instrument: rest.instrument.clone(),
                        decision_time: rest.decision_time,
                        status: RecomputeStatus::Unverifiable,
                        mismatches: Vec::new(),
                        unverifiable: vec![format!("config_error:{e}")],
                    });
                }
                break;
            }
            None => unreachable!("bundle loaded for every decision"),
        };

        if !is_trading_day(&bundle.cal_cfg, &norm_symbol, decision_date) {
            mismatches.push(format!(
                "decision_sequence stored=decision_present computed=non_trading_day:{decision_date}"
            ));
        }
        if let Some(pd) = prev_date {
            let mut d = pd + chrono::Duration::days(1);
            while d < decision_date {
                if is_trading_day(&bundle.cal_cfg, &norm_symbol, d) {
                    mismatches.push(format!(
                        "decision_sequence stored=missing_decision_for_trading_day:{d} computed=present"
                    ));
                }
                d += chrono::Duration::days(1);
            }
        }

        let mut selected_h1: Vec<&StoredIntradayBarVersion> = Vec::new();
        let mut dirty_dates: BTreeSet<NaiveDate> = BTreeSet::new();
        for (slot_key, slot) in &h1_slots {
            let selected_id = match select_best_version_as_of(slot, dec.decision_time) {
                BestVersionAsOf::None => None,
                BestVersionAsOf::Selected(id) => {
                    if let Some(&i) = h1_by_id.get(&id) {
                        selected_h1.push(&h1_raw[i]);
                        Some(id)
                    } else {
                        unverifiable.push(format!("h1_id_missing:{id}"));
                        None
                    }
                }
                BestVersionAsOf::UnknownAvailability(id) => {
                    unverifiable.push(format!("unknown_availability_time:h1:{id}"));
                    None
                }
            };
            let previous_id = prev_selected_h1.get(slot_key).copied();
            if previous_id != selected_id {
                if let Some(old_id) = previous_id {
                    if let Some(&i) = h1_by_id.get(&old_id) {
                        if let Some(d) = ewmac_h1_trade_date(&h1_raw[i].period_start) {
                            dirty_dates.insert(d);
                        }
                    }
                }
                if let Some(new_id) = selected_id {
                    if let Some(&i) = h1_by_id.get(&new_id) {
                        if let Some(d) = ewmac_h1_trade_date(&h1_raw[i].period_start) {
                            dirty_dates.insert(d);
                        }
                    }
                }
                match selected_id {
                    Some(id) => {
                        prev_selected_h1.insert(*slot_key, id);
                    }
                    None => {
                        prev_selected_h1.remove(slot_key);
                    }
                }
            }
        }

        let mut selected_derived: BTreeMap<(NaiveDate, BarPriceBasis), &StoredDerivedDailyBar> =
            BTreeMap::new();
        for (cal_sha, td, basis, timings) in &derived_slots {
            if cal_sha != &bundle.cal_cfg.sha256 {
                continue;
            }
            match select_best_version_as_of(timings, dec.decision_time) {
                BestVersionAsOf::None => {}
                BestVersionAsOf::Selected(id) => {
                    if let Some(&i) = derived_by_id.get(&id) {
                        selected_derived.insert((*td, *basis), &derived_raw[i]);
                    } else {
                        unverifiable.push(format!("derived_id_missing:{id}"));
                    }
                }
                BestVersionAsOf::UnknownAvailability(id) => {
                    unverifiable.push(format!("unknown_availability_time:derived:{id}"));
                }
            }
        }

        for row in &selected_h1 {
            if row.close.is_none() {
                unverifiable.push(format!("h1_close_missing:{}", row.observation_id));
            }
        }

        if !dirty_dates.is_empty() {
            let mut inputs_by_date: BTreeMap<NaiveDate, Vec<H1BarVersionInput>> = BTreeMap::new();
            for row in &selected_h1 {
                if let Some(d) = ewmac_h1_trade_date(&row.period_start) {
                    if dirty_dates.contains(&d) {
                        inputs_by_date
                            .entry(d)
                            .or_default()
                            .push(H1BarVersionInput {
                                observation_id: row.observation_id,
                                // The selected snapshot is fed as the active input set for
                                // aggregation; the derivation helper only aggregates
                                // `corrects IS NULL` rows as initial inputs.
                                corrects: None,
                                period_start: row.period_start,
                                period_end: row.period_end,
                                price_basis: row.price_basis,
                                open: row.open,
                                high: row.high,
                                low: row.low,
                                close: row.close,
                                volume: row.volume,
                                volume_kind: row.volume_kind,
                                data_quality: row.data_quality,
                                received_at: row.received_at,
                                available_at: row.available_at,
                            });
                    }
                }
            }
            for d in &dirty_dates {
                recomputed_derived_cache.retain(|(td, _), _| td != d);
                let day_now = (*d + chrono::Duration::days(1))
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc();
                if day_now > dec.decision_time {
                    // The daily bar for `d` has not closed yet at decision_time.
                    continue;
                }
                let Some(inputs) = inputs_by_date.get(d) else {
                    continue;
                };
                match derive_daily_bars_from_h1_versions(
                    &listing_id,
                    MarketClass::Forex,
                    boundary,
                    weekend_rule,
                    DERIVED_DAILY_ALGORITHM_VERSION,
                    Some(&bundle.gap_schedule),
                    day_now,
                    inputs,
                ) {
                    Ok(report) => {
                        for chain in report.series {
                            if let Some(last) = chain.versions.last() {
                                recomputed_derived_cache
                                    .insert((last.trade_date, last.price_basis), last.clone());
                            }
                        }
                    }
                    Err(e) => unverifiable.push(format!("derive_failed:{e}")),
                }
            }
        }
        let recomputed_derived = &recomputed_derived_cache;

        for (key, stored) in &selected_derived {
            match recomputed_derived.get(key) {
                Some(recomp) => mismatches.extend(compare_derived_bar(stored, recomp)),
                None => mismatches.push(format!(
                    "derived_daily:{}:{}:presence stored=present computed=missing",
                    key.0,
                    key.1.as_str()
                )),
            }
        }
        for key in recomputed_derived.keys() {
            if !selected_derived.contains_key(key) {
                mismatches.push(format!(
                    "derived_daily:{}:{}:presence stored=missing computed=present",
                    key.0,
                    key.1.as_str()
                ));
            }
        }

        let quote_inputs: Vec<H1BarInput> = selected_h1
            .iter()
            .filter_map(|row| h1_input_by_id.get(&row.observation_id).cloned())
            .filter(|b| {
                b.period_end <= dec.decision_time
                    && (dec.decision_time - b.period_end).num_seconds()
                        <= EWMAC_MAX_QUOTE_AGE_SECONDS
            })
            .collect();
        let signal_quote = select_quote_from_h1(&quote_inputs, dec.decision_time);

        let daily_inputs: Vec<DerivedDailyBarInput> = recomputed_derived
            .values()
            .filter(|b| is_trading_day(&bundle.cal_cfg, &norm_symbol, b.trade_date))
            .map(|b| DerivedDailyBarInput {
                trade_date: b.trade_date,
                price_basis: b.price_basis,
                data_quality: b.data_quality,
                input_observation_ids: b.input_observation_ids.clone(),
            })
            .collect();
        let eligible_all = build_eligible_mid_daily_bars(&daily_inputs, &h1_input_by_id);
        let prev_day = previous_trading_day(&bundle.cal_cfg, &norm_symbol, decision_date);
        let eligible_up_to_prev: Vec<_> = eligible_all
            .into_iter()
            .filter(|b| b.trade_date <= prev_day)
            .collect();
        let prev_day_eligible = eligible_up_to_prev.iter().any(|b| b.trade_date == prev_day);

        let flags = match first_run_map.get(&dec.signal_id) {
            Some(run_id) => match run_flags.get(run_id) {
                Some(Ok(f)) => f.clone(),
                Some(Err(e)) => {
                    unverifiable.push(format!("run_flags:{e}"));
                    default_run_flags()
                }
                None => {
                    unverifiable.push(format!("run_flags_missing:{run_id}"));
                    default_run_flags()
                }
            },
            None => {
                unverifiable.push("run_link_missing".to_string());
                default_run_flags()
            }
        };

        let evaluation = match bundle.purpose {
            EwmacDataPurpose::Synthetic => {
                let input = EwmacDecisionInput {
                    instrument: &norm_symbol,
                    decision_time: dec.decision_time,
                    calendar: &bundle.cal_cfg,
                    forecast_config: &bundle.fc_cfg,
                    config_versions_sha256: bundle.config_map.clone(),
                    engine_version: EWMAC_ENGINE_VERSION,
                    tick_size: bundle.spec_entry.tick_size,
                    warm_up_active: flags.warm_up_active,
                    warm_up_status: &flags.warm_up_status,
                    event_status: flags.event_status,
                    eligible_bars_up_to_prev: &eligible_up_to_prev,
                    previous_trading_day_eligible: prev_day_eligible,
                    signal_quote: signal_quote.clone(),
                    prior_direction: last_direction,
                    prior_signal: last_signal.as_ref(),
                    prior_exit_seq_state: exit_seq_state,
                    data_origin: DataOriginClass::SyntheticFixture,
                };
                evaluate_ewmac_decision(&input)
                    .map(|step| {
                        (
                            step.record,
                            step.next_direction,
                            step.next_last_signal,
                            step.next_exit_seq_state,
                            None,
                        )
                    })
                    .map_err(|e| format!("evaluate_failed:{e}"))
            }
            EwmacDataPurpose::Forward => match proofs.get(map_key) {
                Some(Ok(proof)) => {
                    let input = EwmacDecisionInput {
                        instrument: &norm_symbol,
                        decision_time: dec.decision_time,
                        calendar: &bundle.cal_cfg,
                        forecast_config: &bundle.fc_cfg,
                        config_versions_sha256: bundle.config_map.clone(),
                        engine_version: EWMAC_ENGINE_VERSION,
                        tick_size: bundle.spec_entry.tick_size,
                        warm_up_active: flags.warm_up_active,
                        warm_up_status: &flags.warm_up_status,
                        event_status: flags.event_status,
                        eligible_bars_up_to_prev: &eligible_up_to_prev,
                        previous_trading_day_eligible: prev_day_eligible,
                        signal_quote: signal_quote.clone(),
                        prior_direction: last_direction,
                        prior_signal: last_signal.as_ref(),
                        prior_exit_seq_state: exit_seq_state,
                        data_origin: proof.effective_data_origin(),
                    };
                    evaluate_ewmac_decision_with_proof(&input, proof)
                        .map(|mut step| {
                            if let Some(cand) = step.record.candidate.as_ref() {
                                let unverified = aiges_domain::calendar::unverified_dates_between(
                                    &bundle.cal_cfg,
                                    &norm_symbol,
                                    dec.decision_time.date_naive(),
                                    cand.timeout_utc.date_naive(),
                                );
                                if !unverified.is_empty() {
                                    let joined = unverified
                                        .iter()
                                        .map(|d| d.to_string())
                                        .collect::<Vec<_>>()
                                        .join(",");
                                    step.record.opposing_evidence.push(
                                        aiges_domain::EvidenceItem {
                                            layer: "venue_calendar_unverified".to_string(),
                                            summary: format!(
                                                "timeout window includes {} unverified calendar date(s) in {}",
                                                unverified.len(),
                                                bundle.cal_cfg.version
                                            ),
                                            observed_value: joined,
                                        },
                                    );
                                }
                            }
                            let forward_start = proof.forward_start();
                            (
                                step.record,
                                step.next_direction,
                                step.next_last_signal,
                                step.next_exit_seq_state,
                                Some(forward_start),
                            )
                        })
                        .map_err(|e| format!("evaluate_failed:{e}"))
                }
                Some(Err(e)) => Err(e.clone()),
                None => Err("proof_missing".to_string()),
            },
            EwmacDataPurpose::HistoricalEvaluation => {
                Err("historical_evaluation_not_supported".to_string())
            }
        };

        let (record, next_direction, next_signal, next_exit, forward_start) = match evaluation {
            Ok(v) => v,
            Err(e) => {
                unverifiable.push(e);
                for rest in &decisions[idx..] {
                    results.push(SignalResult {
                        signal_id: rest.signal_id.clone(),
                        instrument: rest.instrument.clone(),
                        decision_time: rest.decision_time,
                        status: RecomputeStatus::Unverifiable,
                        mismatches: Vec::new(),
                        unverifiable: unverifiable.clone(),
                    });
                }
                break;
            }
        };

        if let Some(fs) = forward_start {
            let expected = if dec.decision_time < fs {
                DECISION_ROLE_PRE_ACTIVATION_REPLAY
            } else {
                DECISION_ROLE_FORWARD
            };
            match roles_map.get(&dec.signal_id) {
                Some(actual) if actual == expected => {}
                Some(actual) => mismatches.push(format!(
                    "payload.activation_role stored={actual} computed={expected}"
                )),
                None => mismatches.push(format!(
                    "payload.activation_role stored=<missing> computed={expected}"
                )),
            }
        }

        let stored_val =
            serde_json::to_value(dec).map_err(|e| format!("serialize_stored_decision:{e}"))?;
        let computed_val = serde_json::to_value(&record)
            .map_err(|e| format!("serialize_computed_decision:{e}"))?;
        collect_json_mismatches("", &stored_val, &computed_val, &mut mismatches);

        let status = if !mismatches.is_empty() {
            RecomputeStatus::Mismatch
        } else if !unverifiable.is_empty() {
            RecomputeStatus::Unverifiable
        } else {
            RecomputeStatus::Reproduced
        };
        results.push(SignalResult {
            signal_id: dec.signal_id.clone(),
            instrument: dec.instrument.clone(),
            decision_time: dec.decision_time,
            status,
            mismatches,
            unverifiable,
        });

        last_direction = next_direction;
        last_signal = next_signal;
        exit_seq_state = next_exit;
        prev_date = Some(decision_date);
        idx += 1;
    }

    let roles = decisions
        .iter()
        .map(|d| roles_map.get(&d.signal_id).cloned())
        .collect();
    let quotes = decisions
        .iter()
        .map(|d| {
            let role = roles_map.get(&d.signal_id).cloned();
            let has_quote = d.signal_quote.is_some();
            let received_after = d
                .signal_quote
                .as_ref()
                .is_some_and(|q| q.received_after_reference_time);
            (role, received_after, has_quote)
        })
        .collect();
    Ok(InstrumentValidation {
        results,
        roles,
        quotes,
    })
}

fn run_validate_signals(db: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let store = SqliteMarketStore::open_existing_read_only_for_validation(db)
        .map_err(|e| -> Box<dyn std::error::Error> { e.to_string().into() })?;
    let null_counts = store
        .count_null_available_at_rows()
        .map_err(|e| -> Box<dyn std::error::Error> { e.to_string().into() })?;
    let root = workspace_root_for_configs();
    let config_index = ConfigFileIndex::build(&root);
    let instruments = store
        .list_strategy_decision_instruments(EWMAC_STRATEGY_ID)
        .map_err(|e| -> Box<dyn std::error::Error> { e.to_string().into() })?;

    let mut summary = ValidationSummary::default();
    let mut all_results: Vec<SignalResult> = Vec::new();
    let mut all_roles: Vec<Option<String>> = Vec::new();
    let mut all_quotes: Vec<(Option<String>, bool, bool)> = Vec::new();

    for instrument in &instruments {
        let outcome = validate_instrument_decisions(&store, instrument, &config_index)
            .map_err(|e| -> Box<dyn std::error::Error> { e.to_string().into() })?;
        all_results.extend(outcome.results);
        all_roles.extend(outcome.roles);
        all_quotes.extend(outcome.quotes);
    }

    for result in &all_results {
        println!(
            "SIGNAL {} instrument={} decision_time={} status={}",
            result.signal_id,
            result.instrument,
            result.decision_time,
            result.status.as_str()
        );
        for m in &result.mismatches {
            println!("  MISMATCH {m}");
        }
        for u in &result.unverifiable {
            println!("  UNVERIFIABLE {u}");
        }
        summary.total += 1;
        match result.status {
            RecomputeStatus::Reproduced => summary.reproduced += 1,
            RecomputeStatus::Mismatch => summary.mismatch += 1,
            RecomputeStatus::Unverifiable => summary.unverifiable += 1,
        }
    }

    for role in &all_roles {
        match role.as_deref() {
            Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY) => summary.role_pre_activation_replay += 1,
            Some(DECISION_ROLE_FORWARD) => summary.role_forward += 1,
            _ => summary.role_unclassified += 1,
        }
    }
    for (role, received_after, has_quote) in &all_quotes {
        if !*has_quote {
            continue;
        }
        summary.quotes_total += 1;
        if *received_after {
            summary.quotes_received_after_reference_time += 1;
        }
        match role.as_deref() {
            Some(DECISION_ROLE_PRE_ACTIVATION_REPLAY) => summary.quotes_pre_activation_replay += 1,
            Some(DECISION_ROLE_FORWARD) => summary.quotes_forward += 1,
            _ => {}
        }
    }

    println!(
        "SUMMARY total={} reproduced={} mismatch={} unverifiable={}",
        summary.total, summary.reproduced, summary.mismatch, summary.unverifiable
    );
    println!(
        "NULL_AVAILABLE_AT intraday_all={} intraday_h1={} derived_daily={}",
        null_counts.0, null_counts.1, null_counts.2
    );
    println!(
        "ROLE pre_activation_replay={} forward={} unclassified={}",
        summary.role_pre_activation_replay, summary.role_forward, summary.role_unclassified
    );
    println!(
        "QUOTES total={} received_after_reference_time={} pre_activation_replay={} forward={}",
        summary.quotes_total,
        summary.quotes_received_after_reference_time,
        summary.quotes_pre_activation_replay,
        summary.quotes_forward
    );
    println!("GATE event_gate_time=NOT PROVEN");

    if summary.mismatch > 0 || summary.unverifiable > 0 {
        return Err(format!(
            "signal validation failed: mismatch={} unverifiable={} (total={})",
            summary.mismatch, summary.unverifiable, summary.total
        )
        .into());
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// P0B-13 Bab 4 item 7: a one-shot job must open the canonical path that `lock_for_db`
    /// returns, because `raw/` is created next to the path the store was opened with.
    #[test]
    fn lock_for_db_returns_the_canonical_database_path() {
        let real = tempfile::tempdir().unwrap();
        let alias = tempfile::tempdir().unwrap();
        let real_db = real.path().join("real.sqlite");
        drop(SqliteMarketStore::open(&real_db).unwrap());
        let link = alias.path().join("link.sqlite");
        std::os::unix::fs::symlink(&real_db, &link).unwrap();

        let (lock, db) = lock_for_db(&link).unwrap();
        assert_eq!(db, std::fs::canonicalize(&real_db).unwrap());
        assert_eq!(lock.path().parent(), db.parent());
    }
}
