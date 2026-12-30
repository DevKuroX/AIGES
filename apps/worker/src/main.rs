use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    decimal_to_canonical_text, validate_non_empty_text, validate_safe_id, AuthorizationOrigin,
    Clock, Decimal, DrawdownLimits, InvocationMode, JobId, JobScope, JobType, KillSwitchScope,
    KillSwitchTriggerSource, MarketClass, NewJob, OrderDirection, ReconciliationFindingKind,
    ReconciliationStatus, TeamLifecycle, TeamPermission, TeamRecord, TeamRole,
    PROPOSED_RECONCILE_INTERVAL_SECS, PROPOSED_RECONCILE_MAX_AGE_SECS, REASON_DRAWDOWN_LIMIT,
    REASON_MANUAL_ACTIVATION,
};
use aiges_execution::ExnessExecutionAdapter;
use aiges_saksi_stats::DEFAULT_HORIZON_BARS;
use aiges_storage::{
    add_api_device, hash_api_device_token, inspect_kill_switch_status_from_path, list_api_devices,
    revoke_api_device, PositionAckKind, PositionAckRequest, ResearchJobSubmitOutcome,
    SqliteMarketStore,
};
use aiges_worker::account_safety::{record_failed_reconciliation_cycle, run_reconciliation_cycle};
use aiges_worker::clock::SystemClock;
use aiges_worker::instance_lock::{
    canonicalize_db_path, clear_stale_stop_file, InstanceLock, STOP_FILE_NAME,
};
use aiges_worker::runner::{
    self, BackfillProviderBarsParams, IngestBeiParams, RunResearchBaselineParams,
    RunSaksiShadowParams, VerifyReproducibilityParams,
};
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
