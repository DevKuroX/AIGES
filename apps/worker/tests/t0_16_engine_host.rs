//! T0-16 engine host integration tests: job runner end-to-end on the synthetic fixture,
//! cooperative cancel/timeout checkpoints, and daemon single-instance lock + clean stop.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED,
};
use aiges_domain::{
    utc_from_text, AttemptOutcome, Clock, DataOriginClass, FixedClock, JobContract, JobScope,
    JobStatus, JobType, NewJob,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::instance_lock::{is_held, InstanceLock, LOCK_FILE_NAME, STOP_FILE_NAME};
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

fn research_job(idempotency_key: &str) -> NewJob {
    NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope {
            market: "idx_equity".to_string(),
            instruments: vec![],
            team: "research".to_string(),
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

    let submitted = store
        .submit_job(&research_job("runner-e2e"), clock.now())
        .unwrap();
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
    let sub_no_dt = store.submit_job(&no_dt_job, clock.now()).unwrap();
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
    let cancel_job = store
        .submit_job(&research_job("runner-cancel"), t0)
        .unwrap()
        .job;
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
    let timeout_job = store.submit_job(&timeout_new, t0).unwrap().job;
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
        let submitted = store
            .submit_job(&research_job("daemon-queue"), clock.now())
            .unwrap();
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
