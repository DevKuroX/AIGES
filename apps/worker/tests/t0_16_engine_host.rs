//! T0-16 engine host integration tests: job runner end-to-end on the synthetic fixture,
//! cooperative cancel/timeout checkpoints, and daemon single-instance lock + clean stop.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, BEI_VENUE,
    DEFAULT_SYNTHETIC_SEED,
};
use aiges_domain::{
    utc_from_text, AttemptOutcome, Clock, DataOriginClass, FixedClock, InvocationMode, JobContract,
    JobScope, JobStatus, JobType, MarketClass, NewJob, TeamLifecycle, TeamPermission, TeamRecord,
    TeamRole,
};
use aiges_storage::{ResearchJobSubmitOutcome, SqliteMarketStore, SubmitJobResult};
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::instance_lock::{
    is_held, is_ready_held, InstanceLock, LOCK_FILE_NAME, STOP_FILE_NAME,
};
use aiges_worker::runner::{
    execute_job, finish_job_result, JobExecutionError, JobInterrupt, RunResearchBaselineParams,
};

fn config_path(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("config")
        .join(name);
    std::fs::canonicalize(&path)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn research_params() -> RunResearchBaselineParams {
    RunResearchBaselineParams {
        date: synthetic_decision_date().to_string(),
        decision_time: Some(format!("{}T09:00:00Z", synthetic_decision_date())),
        equity_idr: "100000000".to_string(),
        rules_config: config_path("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config_path("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config_path("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config_path("event_gate.idx_exploratory_v0_1.toml"),
    }
}

fn build_synthetic_store(db_path: &Path) -> SqliteMarketStore {
    let adapter = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED);
    let request = HistoricalRequest {
        source: "synthetic_fixture".to_string(),
        origin_class: DataOriginClass::SyntheticFixture,
        received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap(),
    };
    let batch = fetch_for_research_saksi(&adapter, &request).unwrap();
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    store
        .persist_ingestion(
            &batch.provenance,
            &batch.artifacts,
            &batch.instruments,
            &batch.daily_bars,
            &batch.index_bars,
            &batch.corporate_actions,
            &batch.trading_states,
            &batch.quarantine,
        )
        .unwrap();
    store
}

const TEST_RESEARCH_TEAM: &str = "idx-research-t016";

fn register_active_idx_team(store: &mut SqliteMarketStore) {
    if store.team_exists(TEST_RESEARCH_TEAM).unwrap() {
        return;
    }
    let now = utc_from_text("2026-12-15T00:00:00Z").unwrap();
    let team = TeamRecord {
        team_id: TEST_RESEARCH_TEAM.to_string(),
        role: TeamRole::ResearchTeam,
        market_class: MarketClass::Equity,
        allowed_venues: vec![BEI_VENUE.to_string()],
        allowed_instruments: vec!["*".to_string()],
        permissions: vec![TeamPermission::RunResearch, TeamPermission::EvaluateSaksi],
        lifecycle: TeamLifecycle::Active,
        rules_version: "rules-v0.1".to_string(),
        max_concurrent_jobs: 4,
        last_heartbeat_at: None,
        registered_at: now,
        updated_at: now,
    };
    store
        .register_team(&team, "test:t0_16", "register active team for T0-16")
        .unwrap();
}

fn submit_test_research_job(
    store: &mut SqliteMarketStore,
    new_job: &NewJob,
    now: chrono::DateTime<chrono::Utc>,
) -> SubmitJobResult {
    register_active_idx_team(store);
    match store
        .submit_research_job(
            new_job,
            TEST_RESEARCH_TEAM,
            MarketClass::Equity,
            BEI_VENUE,
            InvocationMode::DirectUser,
            now,
        )
        .unwrap()
    {
        ResearchJobSubmitOutcome::Admitted(sub) => *sub,
        ResearchJobSubmitOutcome::Rejected {
            reason_code,
            detail,
        } => panic!("expected admitted research job, got {reason_code}: {detail}"),
    }
}

fn research_job(idempotency_key: &str) -> NewJob {
    NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope {
            market: "idx_equity".to_string(),
            instruments: vec!["*".to_string()],
            team: TEST_RESEARCH_TEAM.to_string(),
            role: "research-baseline".to_string(),
            priority: 0,
            priority_reason: "T0-16 integration test".to_string(),
            requester: "integration-test".to_string(),
        },
        input_refs: vec!["db:synthetic".to_string()],
        idempotency_key: idempotency_key.to_string(),
        payload: serde_json::to_value(research_params()).unwrap(),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 300,
        max_attempts: 1,
    }
}

fn job_finished(store: &SqliteMarketStore, job_id: &aiges_domain::JobId) -> Option<JobContract> {
    store
        .get_job(job_id)
        .ok()
        .flatten()
        .filter(|job| job.status.is_terminal())
}

#[test]
fn runner_executes_research_baseline_job_and_records_append_only_report() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("synthetic.sqlite");
    let mut store = build_synthetic_store(&db_path);
    let clock = FixedClock::new(utc_from_text("2030-01-01T00:00:00Z").unwrap());

    let submitted = submit_test_research_job(&mut store, &research_job("runner-e2e"), clock.now());
    assert!(submitted.created);
    let job_id = submitted.job.job_id.clone();
    let claimed = store.claim_job(&job_id, clock.now()).unwrap().unwrap();
    assert_eq!(claimed.status, JobStatus::Running);
    assert_eq!(claimed.attempt_count, 1);

    let result = execute_job(&claimed, &mut store, &clock).expect("research job must succeed");
    let output_json: serde_json::Value = serde_json::from_str(&result.output_json).unwrap();
    // F-02: historical decision_time must not read the wall clock (2030-01-01); it must match
    // the explicit historical decision_time.
    assert_eq!(
        result.report.decision_time,
        utc_from_text(&format!("{}T09:00:00Z", synthetic_decision_date())).unwrap()
    );
    // And omitting decision_time without calendar sessions must fail closed.
    let mut no_dt_params = research_params();
    no_dt_params.decision_time = None;
    let mut no_dt_job = research_job("runner-e2e-no-dt");
    no_dt_job.payload = serde_json::to_value(no_dt_params).unwrap();
    let sub_no_dt = submit_test_research_job(&mut store, &no_dt_job, clock.now());
    let claimed_no_dt = store
        .claim_job(&sub_no_dt.job.job_id, clock.now())
        .unwrap()
        .unwrap();
    let err_no_dt = execute_job(&claimed_no_dt, &mut store, &clock)
        .expect_err("omitting decision_time without calendar sessions must fail closed");
    assert!(matches!(err_no_dt, JobExecutionError::Failed { .. }));
    // Synthetic fixture bars carry the synthetic source product, not the BEI
    // `idx_equity_eod_professional` source, so the BEI research baseline evaluates 0
    // instruments on this database while still exercising the full job/report contract.
    assert_eq!(output_json["instruments_evaluated"], 0);
    assert_eq!(output_json["persisted_in_sqlite"], 0);
    assert!(output_json["counts_by_event_decision"].is_object());
    assert!(output_json["rules_sha256"].as_str().unwrap().len() == 64);

    let finish = finish_job_result(&mut store, &claimed, Ok(result.clone()), &clock).unwrap();
    assert_eq!(finish, aiges_storage::FinishOutcome::Recorded);

    let job = store.get_job(&job_id).unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.attempt_count, 1);
    assert_eq!(
        job.result_ref.as_deref(),
        Some(result.report.report_id.as_str())
    );
    assert!(job.finished_at.is_some());
    assert!(job.error_class.is_none());

    let attempts = store.load_job_attempts(&job_id).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Succeeded));

    let stored_reports = store.load_reports_for_job(&job_id).unwrap();
    assert_eq!(stored_reports.len(), 1);
    assert_eq!(stored_reports[0], result.report);
    assert!(!result.report.reason.trim().is_empty());
    assert!(!result.report.source_refs.is_empty());
    assert_eq!(result.report.payload_hash_sha256.len(), 64);
    result.report.validate().unwrap();
    let raw_json = store
        .load_report_json(&result.report.report_id)
        .unwrap()
        .unwrap();
    assert_eq!(raw_json, serde_json::to_string(&result.report).unwrap());
}

#[test]
fn runner_checkpoints_observe_cooperative_cancel_and_timeout() {
    let mut store = SqliteMarketStore::open_in_memory().unwrap();
    let t0 = utc_from_text("2030-01-01T00:00:00Z").unwrap();
    let clock = FixedClock::new(t0);

    // Cooperative cancellation: cancel requested while RUNNING, observed at the first
    // checkpoint before any data work happens.
    let cancel_job = submit_test_research_job(&mut store, &research_job("runner-cancel"), t0).job;
    let claimed = store.claim_job(&cancel_job.job_id, t0).unwrap().unwrap();
    assert_eq!(
        store.request_cancel(&cancel_job.job_id, t0).unwrap(),
        aiges_storage::CancelOutcome::CancelRequestedRunning
    );
    let result = execute_job(&claimed, &mut store, &clock);
    assert!(matches!(
        result,
        Err(JobExecutionError::Interrupted(JobInterrupt::Cancelled))
    ));
    finish_job_result(&mut store, &claimed, result, &clock).unwrap();
    let cancelled = store.get_job(&cancel_job.job_id).unwrap().unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(store
        .load_reports_for_job(&cancel_job.job_id)
        .unwrap()
        .is_empty());

    // Timeout: heartbeat is at t0, timeout 1s, clock advanced 2s -> checkpoint times out.
    let mut timeout_new = research_job("runner-timeout");
    timeout_new.timeout_seconds = 1;
    let timeout_job = submit_test_research_job(&mut store, &timeout_new, t0).job;
    let claimed = store.claim_job(&timeout_job.job_id, t0).unwrap().unwrap();
    let late_clock = FixedClock::new(t0 + chrono::Duration::seconds(2));
    let result = execute_job(&claimed, &mut store, &late_clock);
    assert!(matches!(
        result,
        Err(JobExecutionError::Interrupted(JobInterrupt::TimedOut))
    ));
    finish_job_result(&mut store, &claimed, result, &late_clock).unwrap();
    let timed_out = store.get_job(&timeout_job.job_id).unwrap().unwrap();
    assert_eq!(timed_out.status, JobStatus::TimedOut);
    assert!(store
        .load_reports_for_job(&timeout_job.job_id)
        .unwrap()
        .is_empty());
}

#[test]
fn daemon_processes_queue_stops_cleanly_and_refuses_second_instance() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let clock = aiges_worker::clock::SystemClock;
    let job_id = {
        let mut store = build_synthetic_store(&db_path);
        let submitted =
            submit_test_research_job(&mut store, &research_job("daemon-queue"), clock.now());
        assert!(submitted.created);
        submitted.job.job_id
    };

    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let mut daemon = Command::new(bin)
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("daemon must spawn");

    // Wait for the daemon to process the queued job.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut finished: Option<JobContract> = None;
    while Instant::now() < deadline {
        if let Ok(store) = SqliteMarketStore::open(&db_path) {
            if let Some(job) = job_finished(&store, &job_id) {
                finished = Some(job);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let finished = finished.expect("daemon must finish the queued job within 60s");
    assert_eq!(finished.status, JobStatus::Succeeded);
    assert_eq!(finished.attempt_count, 1);
    {
        let store = SqliteMarketStore::open(&db_path).unwrap();
        let reports = store.load_reports_for_job(&job_id).unwrap();
        assert_eq!(reports.len(), 1);
        assert!(reports[0].payload_hash_sha256.len() == 64);
    }
    assert!(is_held(dir.path()), "lock must be held while daemon runs");
    assert!(
        is_ready_held(dir.path()),
        "ready lock must be held while daemon runs"
    );

    // Second instance for the same data directory must refuse to run.
    let second = Command::new(bin)
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("second daemon must run and exit");
    assert!(
        !second.status.success(),
        "second instance must fail while first holds lock"
    );
    let second_err = String::from_utf8_lossy(&second.stderr);
    assert!(
        second_err.contains("already running") && second_err.contains("refusing"),
        "unexpected second-instance error: {second_err}"
    );
    // First daemon must still be alive after the refused second instance.
    assert!(
        daemon.try_wait().unwrap().is_none(),
        "first daemon must keep running"
    );

    // Clean stop through the stop-file mechanism (same as `stop-daemon`).
    aiges_worker::daemon::request_stop(dir.path()).unwrap();
    let stop_deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = daemon.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > stop_deadline {
            let _ = daemon.kill();
            panic!("daemon did not stop cleanly within 15s");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "daemon must exit cleanly on stop request");
    assert!(!is_held(dir.path()), "lock must be released on clean stop");
    assert!(
        !is_ready_held(dir.path()),
        "ready lock must be released on clean stop"
    );
    assert!(
        !dir.path().join(STOP_FILE_NAME).exists(),
        "stop file must be consumed on clean stop"
    );
    // Lock can be acquired again after clean stop.
    let lock = InstanceLock::acquire(dir.path()).unwrap();
    drop(lock);
}

#[test]
fn crashed_daemon_leaves_no_blocking_lock_and_engine_restarts_without_cleanup() {
    // PoC-02 / T0-18: after a crash (killed process, no clean shutdown) the engine must
    // restart unattended. The OS lock dies with the process; the leftover file is inert.
    let dir = tempfile::tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let mut daemon = Command::new(bin)
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("daemon must spawn");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !is_held(dir.path()) {
        if Instant::now() > deadline {
            let _ = daemon.kill();
            panic!("daemon did not take the instance lock within 30s");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Hard kill: SIGKILL on Unix, TerminateProcess on Windows. No Drop runs.
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    assert!(
        dir.path().join(LOCK_FILE_NAME).exists(),
        "crash leaves the lock file behind"
    );
    assert!(
        !is_held(dir.path()),
        "OS must release the lock of a dead process"
    );
    let lock = InstanceLock::acquire(dir.path()).expect("restart after crash must not be blocked");
    drop(lock);
}

/// Clock that moves forward on every reading, like a long job.
struct SteppingClock {
    start: chrono::DateTime<chrono::Utc>,
    step: chrono::Duration,
    readings: std::sync::atomic::AtomicI32,
}

impl Clock for SteppingClock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        let n = self
            .readings
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.start + self.step * n
    }
}

/// AUD-P0-SAKSI-07 / AUD-P0-WORKER-19: `timeout_seconds` bounds the whole attempt. Regular
/// checkpoints keep the heartbeat fresh but must not extend the job.
#[test]
fn timeout_bounds_total_run_time_of_each_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let t0 = utc_from_text("2030-01-01T00:00:00Z").unwrap();
    let backfill = |store: &mut SqliteMarketStore, key: &str, timeout: u32, start| {
        let p = binance_params();
        let new_job = NewJob {
            job_type: JobType::BackfillProviderBars,
            scope: JobScope {
                market: "crypto".to_string(),
                instruments: vec![p.instrument.clone()],
                team: "research".to_string(),
                role: "backfill".to_string(),
                priority: 0,
                priority_reason: "T0-16 timeout test".to_string(),
                requester: "integration-test".to_string(),
            },
            input_refs: vec!["provider:binance".to_string()],
            idempotency_key: key.to_string(),
            payload: serde_json::to_value(&p).unwrap(),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: timeout,
            max_attempts: 2,
        };
        let id = store.submit_job(&new_job, t0).unwrap().job.job_id;
        let claimed = store.claim_job(&id, start).unwrap().unwrap();
        (id, claimed)
    };
    let stepping = |start| SteppingClock {
        start,
        step: chrono::Duration::seconds(2),
        readings: Default::default(),
    };

    // Page source that would go on for a long time; every page passes a checkpoint.
    let run = |store: &mut SqliteMarketStore, job: &JobContract, start| {
        let clock = stepping(start);
        let source = EndlessPages::default();
        let params = binance_params();
        let symbol_info = serde_json::json!({
            "symbol": "BTCUSDT",
            "status": "TRADING",
            "baseAsset": "BTC",
            "quoteAsset": "USDT"
        });
        let result = aiges_worker::runner::binance_job::run_binance_backfill_with_source(
            job,
            store,
            &clock,
            &params,
            &source,
            aiges_domain::DataOriginClass::SyntheticFixture,
            &symbol_info,
        );
        (result, source.0.load(std::sync::atomic::Ordering::SeqCst))
    };

    let (_, claimed) = backfill(&mut store, "total-timeout", 20, t0);
    let (result, pages) = run(&mut store, &claimed, t0);
    assert!(
        matches!(
            result,
            Err(JobExecutionError::Interrupted(JobInterrupt::TimedOut))
        ),
        "{result:?}"
    );
    assert!(
        (1..=10).contains(&pages),
        "20 s at 2 s per clock reading allows at most 10 pages, got {pages}"
    );

    // A retry long after the first attempt starts with a full budget of its own.
    let (id, first) = backfill(&mut store, "retry-budget", 20, t0);
    finish_job_result(
        &mut store,
        &first,
        Err(JobExecutionError::Failed {
            class: aiges_domain::ErrorClass::Transient,
            message: "database is locked".to_string(),
        }),
        &FixedClock::new(t0),
    )
    .unwrap();
    let later = t0 + chrono::Duration::hours(2);
    let second = store.claim_job(&id, later).unwrap().unwrap();
    assert_eq!(second.started_at, Some(t0), "started_at keeps attempt 1");
    let (_, pages) = run(&mut store, &second, later);
    assert!(pages >= 1, "attempt 2 timed out before doing any work");
}

/// Endless synthetic hourly bars.
#[derive(Default)]
struct EndlessPages(std::sync::atomic::AtomicU32);

impl aiges_data::providers::binance::BinanceKlineSource for EndlessPages {
    fn fetch_klines_page(
        &self,
        _symbol: &str,
        _interval: &str,
        start_ms: i64,
        limit: u32,
    ) -> Result<
        aiges_data::providers::binance::BinanceKlinePage,
        aiges_data::providers::binance::BinanceClientError,
    > {
        use aiges_data::providers::binance::{BinanceKlinePage, BinanceSourceKind, KlineBar};
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        const HOUR_MS: i64 = 3_600_000;
        let price = aiges_domain::Decimal::from(100);
        let bars = (0..i64::from(limit))
            .map(|i| {
                let open_time_ms = start_ms + i * HOUR_MS;
                KlineBar {
                    open_time_ms,
                    open: price,
                    high: price,
                    low: price,
                    close: price,
                    volume: price,
                    close_time_ms: open_time_ms + HOUR_MS - 1,
                    quote_volume: price,
                    trade_count: 1,
                }
            })
            .collect();
        Ok(BinanceKlinePage {
            source_locator: format!("fixture://{start_ms}"),
            source_kind: BinanceSourceKind::RestKlines,
            raw_bytes: start_ms.to_string().into_bytes(),
            bars,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn binance_params() -> aiges_worker::runner::BackfillProviderBarsParams {
    aiges_worker::runner::BackfillProviderBarsParams {
        provider: "binance".into(),
        instrument: "BTCUSDT".into(),
        timeframe: "1h".into(),
        from: "2026-01-01T00:00:00Z".into(),
        to: "2026-12-01T00:00:00Z".into(),
        count_per_page: 2,
        calendar_config_path: None,
    }
}

/// AUD-P0-WORKER-10: a stop request that outlived a killed engine must not end the next start.
#[test]
fn stale_stop_file_does_not_end_a_restarted_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let job_id = {
        let mut store = build_synthetic_store(&db_path);
        submit_test_research_job(
            &mut store,
            &research_job("after-crash"),
            aiges_worker::clock::SystemClock.now(),
        )
        .job
        .job_id
    };
    aiges_worker::daemon::request_stop(dir.path()).unwrap();
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let mut daemon = Command::new(bin)
        .args(["daemon", "--poll-ms", "50", "--data-dir"])
        .arg(dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let store = SqliteMarketStore::open(&db_path).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while job_finished(&store, &job_id).is_none() {
        if let Some(status) = daemon.try_wait().unwrap() {
            panic!("daemon ended on a stale stop file: {status}");
        }
        assert!(Instant::now() < deadline, "job was not processed");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A stop addressed to the running engine still works, through the CLI.
    let stop = Command::new(bin)
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    assert!(daemon.wait().unwrap().success());
}

#[test]
fn stop_daemon_without_a_running_engine_is_refused_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aiges-worker"))
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!dir.path().join(STOP_FILE_NAME).exists());
}

/// AUD-P0-WORKER-11: one-shot CLI jobs and the engine never write one database together.
#[test]
fn one_shot_cli_jobs_take_the_engine_lock() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    let lock = InstanceLock::acquire(dir.path()).unwrap();
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let ingest = Command::new(bin)
        .args(["ingest-bei", "--dir", "/nonexistent", "--db"])
        .arg(&db)
        .output()
        .unwrap();
    let backfill = Command::new(bin)
        .args(["backfill-binance", "--symbols", "BTCUSDT"])
        .args(["--interval", "1h", "--from", "2026-12-01", "--db"])
        .arg(&db)
        .output()
        .unwrap();
    for out in [ingest, backfill] {
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(
            stderr.contains("already running") && stderr.contains("submit-job"),
            "{stderr}"
        );
    }
    assert!(!db.exists(), "refused before touching the database");
    drop(lock);
}
