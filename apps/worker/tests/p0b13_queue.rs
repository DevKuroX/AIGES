//! Batch P0B-13 (T0-16) integration tests: stale attempts, unreadable job rows,
//! CLI `cli-` prefix protection (`P0B-11-A4`), CLI recovery with corrupt rows,
//! `engine.ready` startup/stop ordering (`WORKER-29`), and canonical DB lock paths.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aiges_data::recorder::RecorderConfig;
use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED,
};
use aiges_domain::{utc_from_text, DataOriginClass, FixedClock, JobId, JobStatus};
use aiges_storage::SqliteMarketStore;
use aiges_worker::daemon::{request_stop, run_daemon_with_log};
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::instance_lock::{is_held, is_ready_held, InstanceLock, STOP_FILE_NAME};
use aiges_worker::recorder_runner::{run_price_recorder_with, RecorderRunParams, RecorderTiming};
use aiges_worker::runner::RunResearchBaselineParams;
use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn sqlite_exec(db: &Path, sql: &str) {
    let py_code = r#"
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
conn.executescript(sys.argv[2])
conn.commit()
conn.close()
"#;
    let mut last_err = String::new();
    for exe in ["python3", "python"] {
        match Command::new(exe)
            .args(["-c", py_code])
            .arg(db)
            .arg(sql)
            .output()
        {
            Ok(out) if out.status.success() => return,
            Ok(out) => {
                last_err = format!(
                    "{exe} failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(e) => {
                last_err = format!("{exe} spawn error: {e}");
            }
        }
    }
    panic!("sqlite_exec failed: {last_err}");
}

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

fn build_synthetic_store(db_path: &Path) {
    let adapter = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED);
    let mut batch = fetch_for_research_saksi(
        &adapter,
        &HistoricalRequest {
            source: "synthetic_fixture".to_string(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        },
    )
    .unwrap();
    for bar in &mut batch.daily_bars {
        bar.source_product = "idx_equity_eod_professional".to_string();
    }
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
}

fn register_and_start_team(db: &Path, team_id: &str, max_concurrent: u32) {
    let out = Command::new(bin())
        .args(["team-register", "--db"])
        .arg(db)
        .args([
            "--team-id",
            team_id,
            "--market-class",
            "equity",
            "--venue",
            "IDX",
            "--instrument",
            "*",
            "--permission",
            "run_research",
            "--permission",
            "evaluate_saksi",
            "--max-concurrent-jobs",
            &max_concurrent.to_string(),
        ])
        .output()
        .expect("team-register must run");
    assert!(
        out.status.success(),
        "team-register failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let start = Command::new(bin())
        .args(["team-start", "--db"])
        .arg(db)
        .args(["--team-id", team_id])
        .output()
        .expect("team-start must run");
    assert!(
        start.status.success(),
        "team-start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
}

/// WORKER-29 scenario 1: stop requested between `InstanceLock::acquire` and
/// `clear_stale_stop_file` must NOT report success (otherwise the stop file is deleted).
#[test]
fn worker29_stop_during_startup_before_clear_stale_stop_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_for_cb = stop_flag.clone();
    let observed_stop_exit: Arc<Mutex<Option<(bool, bool, String)>>> = Arc::new(Mutex::new(None));
    let observed_for_cb = observed_stop_exit.clone();

    let log = move |msg: &str| {
        if msg.contains("instance lock acquired") {
            // Right between InstanceLock::acquire and clear_stale_stop_file!
            let out = Command::new(bin())
                .args(["stop-daemon", "--data-dir"])
                .arg(&dir_path)
                .output()
                .expect("stop-daemon must run");
            let stop_file_exists = dir_path.join(STOP_FILE_NAME).exists();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            *observed_for_cb.lock().unwrap() =
                Some((out.status.success(), stop_file_exists, stderr));
            // End the daemon cleanly so the test finishes.
            stop_for_cb.store(true, Ordering::SeqCst);
        }
    };

    run_daemon_with_log(dir.path(), "aiges.sqlite", 10, &log, stop_flag).unwrap();
    let (succeeded, stop_file_created, stderr) = observed_stop_exit
        .lock()
        .unwrap()
        .clone()
        .expect("instance lock acquired log must have fired");
    assert!(
        !succeeded,
        "stop-daemon must fail while daemon is still starting before ready lock"
    );
    assert!(
        !stop_file_created,
        "stop-daemon must not write engine.stop before daemon is ready"
    );
    assert!(
        stderr.contains("starting") || stderr.contains("daemon") || stderr.contains("ready"),
        "expected explanatory error, got: {stderr}"
    );
}

/// WORKER-29 scenario 2: when a one-shot CLI job (holding only `engine.lock`) holds the lock,
/// `stop-daemon` must fail with a clear error and leave no `engine.stop` file.
#[test]
fn worker29_stop_daemon_refuses_when_only_instance_lock_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let _cli_lock = InstanceLock::acquire(dir.path()).unwrap();
    let out = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .expect("stop-daemon must execute");
    assert!(
        !out.status.success(),
        "stop-daemon must fail when only engine.lock is held, stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        !dir.path().join(STOP_FILE_NAME).exists(),
        "stop-daemon must not leave engine.stop behind"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("not a daemon") || stderr.contains("starting") || stderr.contains("ready"),
        "unexpected stderr: {stderr}"
    );
}

/// WORKER-29 scenario 3: a CLI job pointing at a symlink to a DB in another folder must lock
/// the canonical DB folder (not the symlink's folder).
#[cfg(unix)]
#[test]
fn worker29_symlink_db_locks_canonical_directory() {
    let real_dir = tempfile::tempdir().unwrap();
    let alias_dir = tempfile::tempdir().unwrap();
    let real_db = real_dir.path().join("aiges.sqlite");
    let _store = SqliteMarketStore::open(&real_db).unwrap();
    drop(_store);

    let symlink_db = alias_dir.path().join("linked.sqlite");
    std::os::unix::fs::symlink(&real_db, &symlink_db).unwrap();

    // Hold the lock in real_dir; accessing via symlink_db must be refused!
    let _lock = InstanceLock::acquire(real_dir.path()).unwrap();
    let out = Command::new(bin())
        .args(["ingest-bei", "--dir", "/nonexistent", "--db"])
        .arg(&symlink_db)
        .output()
        .expect("ingest-bei must run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains("already running") && stderr.contains("submit-job"),
        "symlink must be refused by canonical dir lock, got: {stderr}"
    );
}

/// P0B-11-A4 (Criterion 5): `submit-job` with a key prefixed `cli-` must fail before touching DB.
#[test]
fn p0b11_a4_submit_job_rejects_cli_prefix_before_touching_db() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("must-not-exist.sqlite");
    let out = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "verify_reproducibility",
            "--params-json",
            r#"{"dir":"x"}"#,
            "--idempotency-key",
            "cli-operator-key",
        ])
        .output()
        .expect("submit-job must execute");
    assert!(
        !out.status.success(),
        "submit-job must reject cli- prefix, stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        !db.exists(),
        "DB file must not be created when cli- prefix is rejected"
    );
}

/// Criterion 6: `run-research-baseline` must still run when the DB contains corrupt rows in
/// terminal statuses (not only QUEUED/RUNNING).
#[test]
fn criterion6_cli_research_survives_corrupt_terminal_job_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_store(&db);
    register_and_start_team(&db, "team-crit6", 1);

    // Insert a corrupt SUCCEEDED row directly via SQLite.
    sqlite_exec(
        &db,
        "INSERT INTO jobs
         (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
          idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
          max_attempts, attempt_count, cancel_requested, status)
         VALUES ('job-corrupt-done', 'future_job_type', 'job-contract-v2', '{broken', 0,
                 '[]', 'corrupt-done-key', '00', '{}', 'not-a-timestamp', 60, 1, 1, 0,
                 'SUCCEEDED');",
    );

    let date = synthetic_decision_date().to_string();
    let decision_time = format!("{date}T09:00:00Z");
    let out = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            &decision_time,
            "--equity-idr",
            "100000000",
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "team-crit6",
        ])
        .output()
        .expect("run-research-baseline must execute");
    assert!(
        out.status.success(),
        "run-research-baseline failed with corrupt terminal row: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["instruments_evaluated"], 5);
    assert_eq!(parsed["eligible_for_saksi_primary"], 3);
}

/// Criterion 6 + Criterion 7 + M10: BOTH `run-research-baseline` and `run-saksi-shadow` succeed
/// and produce exact expected numbers when the DB contains corrupt rows across ALL 6 statuses
/// (including a corrupt `RUNNING` row owned by the same cap-1 team!).
#[test]
fn criterion6_and_7_both_cli_research_commands_survive_all_corrupt_statuses_and_match_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_store(&db);
    register_and_start_team(&db, "team-all-corrupt", 1);

    // Insert corrupt rows in all 6 statuses, including a corrupt RUNNING row owned by team-all-corrupt
    // with an open attempt in job_attempts.
    sqlite_exec(
        &db,
        "INSERT INTO jobs
         (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
          idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
          max_attempts, attempt_count, cancel_requested, status, team_id)
         VALUES
         ('job-c-queued', 'future_type', 'job-contract-v2', '{}', 0, '[]', 'c-q', '00', '{}',
          '2026-12-20T00:00:00Z', 60, 1, 0, 0, 'QUEUED', NULL),
         ('job-c-running', 'run_research_baseline', 'job-contract-v2', '{broken', 0, '[]', 'c-r',
          '00', '{}', '2026-12-20T00:00:00Z', 60, 1, 1, 0, 'RUNNING', 'team-all-corrupt'),
         ('job-c-succ', 'future_type', 'job-contract-v2', '{broken', 0, '[]', 'c-s', '00', '{}',
          'bad-ts', 60, 1, 1, 0, 'SUCCEEDED', NULL),
         ('job-c-fail', 'future_type', 'job-contract-v2', '{broken', 0, '[]', 'c-f', '00', '{}',
          'bad-ts', 60, 1, 1, 0, 'FAILED', NULL),
         ('job-c-canc', 'future_type', 'job-contract-v2', '{broken', 0, '[]', 'c-c', '00', '{}',
          'bad-ts', 60, 1, 0, 0, 'CANCELLED', NULL),
         ('job-c-tout', 'future_type', 'job-contract-v2', '{broken', 0, '[]', 'c-t', '00', '{}',
          'bad-ts', 60, 1, 1, 0, 'TIMED_OUT', NULL);
         INSERT INTO job_attempts (job_id, attempt_number, started_at)
         VALUES ('job-c-running', 1, '2026-12-20T00:00:01Z');",
    );

    let date = synthetic_decision_date().to_string();
    let decision_time = format!("{date}T09:00:00Z");

    // 1. run-research-baseline must succeed (quarantining the team's corrupt RUNNING row so
    //    cap 1 is freed!) and match exact numbers.
    let rb = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            &decision_time,
            "--equity-idr",
            "100000000",
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "team-all-corrupt",
        ])
        .output()
        .expect("run-research-baseline must run");
    assert!(
        rb.status.success(),
        "run-research-baseline failed: {}",
        String::from_utf8_lossy(&rb.stderr)
    );
    let rb_json: Value = serde_json::from_slice(&rb.stdout).unwrap();
    assert_eq!(rb_json["instruments_evaluated"], 5);
    assert_eq!(
        rb_json["counts_by_research_decision"]["SIGNAL_CANDIDATE"],
        3
    );
    assert_eq!(rb_json["eligible_for_saksi_primary"], 3);

    // 2. run-saksi-shadow must also succeed and match exact numbers.
    let saksi = Command::new(bin())
        .args(["run-saksi-shadow", "--db"])
        .arg(&db)
        .args([
            "--start-date",
            &date,
            "--end-date",
            &date,
            "--decision-time",
            &decision_time,
            "--equity-idr",
            "100000000",
            "--horizon-bars",
            "5",
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "team-all-corrupt",
        ])
        .output()
        .expect("run-saksi-shadow must run");
    assert!(
        saksi.status.success(),
        "run-saksi-shadow failed: {}",
        String::from_utf8_lossy(&saksi.stderr)
    );
    let saksi_json: Value = serde_json::from_slice(&saksi.stdout).unwrap();
    assert_eq!(
        saksi_json["saksi_report"]["primary_signal_quality_cohort"]["candidates_total"],
        3
    );
    assert_eq!(
        saksi_json["saksi_report"]["primary_signal_quality_cohort"]["filled_trades"],
        2
    );
    assert_eq!(saksi_json["evidence_ledger_rows_persisted"], 6);
    assert_eq!(saksi_json["golden_replay_exact_match"], true);

    // list_jobs must still fail because corrupt rows remain in the DB.
    let store = SqliteMarketStore::open(&db).unwrap();
    assert!(store.list_jobs().is_err());
    // And the corrupt RUNNING row's attempt must have been closed FAILED_PERMANENT.
    let attempts = store
        .load_job_attempts(&JobId::new("job-c-running").unwrap())
        .unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        attempts[0].outcome,
        Some(aiges_domain::AttemptOutcome::FailedPermanent)
    );
}

/// Criterion 5 (extra): `submit-job` rejects `cli-` prefix even for research jobs without creating
/// a DB, while allowing uppercase `CLI-` (prefix check is case-sensitive).
#[test]
fn p0b11_a4_submit_job_rejects_cli_prefix_for_research_and_allows_uppercase_cli() {
    let dir = tempfile::tempdir().unwrap();
    let db_nope = dir.path().join("nope.sqlite");
    let date = synthetic_decision_date().to_string();
    let params = RunResearchBaselineParams {
        date: date.clone(),
        decision_time: Some(format!("{date}T09:00:00Z")),
        equity_idr: "100000000".to_string(),
        rules_config: config_path("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config_path("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config_path("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config_path("event_gate.idx_exploratory_v0_1.toml"),
    };
    let params_json = serde_json::to_string(&params).unwrap();

    let rejected = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db_nope)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "some-team",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "cli-research-attempt",
        ])
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(
        !db_nope.exists(),
        "DB must not be created on rejected cli- key"
    );

    // Uppercase `CLI-` is allowed by `submit-job` and is not touched by case-sensitive `cli-` recovery.
    let db_ok = dir.path().join("ok.sqlite");
    let accepted = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db_ok)
        .args([
            "--job-type",
            "verify_reproducibility",
            "--params-json",
            r#"{"dir":"x"}"#,
            "--idempotency-key",
            "CLI-uppercase-ok",
        ])
        .output()
        .unwrap();
    assert!(
        accepted.status.success(),
        "uppercase CLI- must be accepted: {}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}

/// M13 & Bab 5: recorder acquires `engine.ready` AFTER clearing stale `engine.stop`, responds to
/// `stop-daemon` cleanly while running, releases both locks on exit, and locks the canonical DB
/// directory when the DB is symlinked from another directory.
#[test]
fn recorder_acquires_ready_lock_clears_stale_stop_and_releases_on_exit() {
    let dir = tempfile::tempdir().unwrap();
    // Stale stop file must be cleared before connect_provider runs.
    request_stop(dir.path()).unwrap();
    assert!(dir.path().join(STOP_FILE_NAME).exists());

    let data_dir = dir.path().to_path_buf();
    let params = RecorderRunParams {
        data_dir: data_dir.clone(),
        db_file: "aiges.sqlite".to_string(),
        active_instruments: vec!["EURUSD".to_string()],
        discovery_instruments: vec![],
        config: RecorderConfig::default(),
        duration_sec: 10,
        simulate_disconnects: 0,
        holidays_config: None,
        summary_out: None,
    };
    let clock = FixedClock::new(utc_from_text("2026-12-20T09:00:00Z").unwrap());
    let probe_ran = Arc::new(AtomicBool::new(false));
    let probe_flag = probe_ran.clone();

    let res = run_price_recorder_with(params, RecorderTiming::default(), &clock, move || {
        assert!(
            !data_dir.join(STOP_FILE_NAME).exists(),
            "recorder must clear stale stop file before connect_provider"
        );
        assert!(is_held(&data_dir), "recorder must hold engine.lock");
        assert!(
            is_ready_held(&data_dir),
            "recorder must hold engine.ready (catches M13)"
        );
        let stop = Command::new(bin())
            .args(["stop-daemon", "--data-dir"])
            .arg(&data_dir)
            .output()
            .expect("stop-daemon must execute");
        assert!(
            stop.status.success(),
            "stop-daemon must succeed while recorder holds engine.ready: {}",
            String::from_utf8_lossy(&stop.stderr)
        );
        assert!(data_dir.join(STOP_FILE_NAME).exists());
        probe_flag.store(true, Ordering::SeqCst);
        Err("probe_provider_exit".to_string())
    });

    assert!(probe_ran.load(Ordering::SeqCst));
    assert!(
        matches!(res, Err(ref e) if e.contains("probe_provider_exit")),
        "expected probe error, got {res:?}"
    );
    assert!(
        !is_ready_held(dir.path()),
        "recorder must release engine.ready on exit"
    );
    assert!(
        !is_held(dir.path()),
        "recorder must release engine.lock on exit"
    );
}

/// WORKER-29 + M5 (`#[cfg(unix)]`):
/// 1. Dangling symlink DB path fails with an error and creates no files/locks.
/// 2. Daemon whose DB is a symlink to another folder locks BOTH `data_dir` and the canonical DB folder.
/// 3. Recorder whose DB is a symlink to another folder locks BOTH `data_dir` and the canonical DB folder.
/// 4. CLI job opening a symlinked DB puts `engine.lock` in the canonical DB folder, not the symlink folder.
#[cfg(unix)]
#[test]
fn worker29_dangling_symlink_and_dual_dir_locks_for_daemon_recorder_and_cli() {
    use aiges_worker::instance_lock::LOCK_FILE_NAME;
    // 1. Dangling symlink -> error, no lock/file created.
    let broken_dir = tempfile::tempdir().unwrap();
    let target_missing = broken_dir.path().join("does_not_exist.sqlite");
    let dangling = broken_dir.path().join("dangling.sqlite");
    std::os::unix::fs::symlink(&target_missing, &dangling).unwrap();
    let out = Command::new(bin())
        .args(["ingest-bei", "--dir", "/nonexistent", "--db"])
        .arg(&dangling)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("symlink"),
        "expected broken symlink error, got: {stderr}"
    );
    assert!(!target_missing.exists());
    assert!(!broken_dir.path().join(LOCK_FILE_NAME).exists());

    // 2. Daemon with symlinked DB locks both data_dir and canonical DB dir.
    let real_dir = tempfile::tempdir().unwrap();
    let daemon_dir = tempfile::tempdir().unwrap();
    let real_db = real_dir.path().join("real.sqlite");
    drop(SqliteMarketStore::open(&real_db).unwrap());
    let link_db = daemon_dir.path().join("aiges.sqlite");
    std::os::unix::fs::symlink(&real_db, &link_db).unwrap();

    let mut daemon = Command::new(bin())
        .args(["daemon", "--data-dir"])
        .arg(daemon_dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_ready_held(daemon_dir.path()) {
        assert!(Instant::now() < deadline, "daemon did not become ready");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(is_held(daemon_dir.path()), "daemon must lock data_dir");
    assert!(
        is_held(real_dir.path()),
        "daemon must also lock canonical DB dir when symlinked"
    );

    // Direct CLI access against real_db must be refused while daemon runs.
    let blocked = Command::new(bin())
        .args(["ingest-bei", "--dir", "/nonexistent", "--db"])
        .arg(&real_db)
        .output()
        .unwrap();
    assert!(!blocked.status.success());
    assert!(
        String::from_utf8_lossy(&blocked.stderr).contains("already running"),
        "expected lock refusal against real_db, got: {}",
        String::from_utf8_lossy(&blocked.stderr)
    );

    let stop = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(daemon_dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    assert!(daemon.wait().unwrap().success());
    assert!(!is_held(daemon_dir.path()));
    assert!(!is_held(real_dir.path()));

    // 3. Recorder with symlinked DB locks both data_dir and canonical DB dir.
    let rec_data = daemon_dir.path().to_path_buf();
    let real_path_for_probe = real_dir.path().to_path_buf();
    let params = RecorderRunParams {
        data_dir: rec_data.clone(),
        db_file: "aiges.sqlite".to_string(),
        active_instruments: vec!["EURUSD".to_string()],
        discovery_instruments: vec![],
        config: RecorderConfig::default(),
        duration_sec: 10,
        simulate_disconnects: 0,
        holidays_config: None,
        summary_out: None,
    };
    let clock = FixedClock::new(utc_from_text("2026-12-20T09:00:00Z").unwrap());
    let rec_res = run_price_recorder_with(params, RecorderTiming::default(), &clock, move || {
        assert!(is_held(&rec_data));
        assert!(is_ready_held(&rec_data));
        assert!(
            is_held(&real_path_for_probe),
            "recorder must also lock canonical DB dir when symlinked"
        );
        Err("recorder_dual_lock_ok".to_string())
    });
    assert!(matches!(rec_res, Err(ref e) if e.contains("recorder_dual_lock_ok")));
    assert!(!is_held(daemon_dir.path()));
    assert!(!is_held(real_dir.path()));

    // 4. CLI job via symlink creates lock in real_dir, NOT in alias_dir.
    let alias_dir = tempfile::tempdir().unwrap();
    let alias_link = alias_dir.path().join("alias.sqlite");
    std::os::unix::fs::symlink(&real_db, &alias_link).unwrap();
    let _ = Command::new(bin())
        .args(["ingest-bei", "--dir", "/nonexistent", "--db"])
        .arg(&alias_link)
        .output()
        .unwrap();
    assert!(
        real_dir.path().join(LOCK_FILE_NAME).exists(),
        "canonical dir must receive engine.lock"
    );
    assert!(
        !alias_dir.path().join(LOCK_FILE_NAME).exists(),
        "symlink dir must NOT receive engine.lock"
    );
}

/// Criterion 2 & 7 end-to-end: real daemon binary survives corrupt QUEUED and RUNNING rows,
/// logs both without payload, frees the team's cap-1 slot, executes a healthy research job with
/// exact expected numbers, and stops cleanly on `stop-daemon`.
#[test]
fn real_daemon_survives_corrupt_rows_and_executes_healthy_research_job() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_store(&db);
    register_and_start_team(&db, "team-daemon-p15", 1);

    // Inject corrupt QUEUED row (unknown job_type) and corrupt RUNNING row (invalid scope_json,
    // owned by team-daemon-p15 with open attempt).
    sqlite_exec(
        &db,
        "INSERT INTO jobs
         (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
          idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
          max_attempts, attempt_count, cancel_requested, status, team_id)
         VALUES
         ('job-bad-queued-e2e', 'future_job_type', 'job-contract-v2', '{}', 10, '[]', 'bad-q-e2e',
          '00', '{\"secret\":\"DO_NOT_LOG_Q_777\"}', '2026-12-20T00:00:00Z', 60, 1, 0, 0,
          'QUEUED', NULL),
         ('job-bad-running-e2e', 'run_research_baseline', 'job-contract-v2', '{broken', 10, '[]',
          'bad-r-e2e', '00', '{\"secret\":\"DO_NOT_LOG_R_888\"}', '2026-12-20T00:00:01Z', 60, 1, 1,
          0, 'RUNNING', 'team-daemon-p15');
         INSERT INTO job_attempts (job_id, attempt_number, started_at)
         VALUES ('job-bad-running-e2e', 1, '2026-12-20T00:00:02Z');",
    );

    // Spawn real daemon.
    let mut daemon = Command::new(bin())
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Wait for daemon to become ready and quarantine both corrupt rows.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !is_ready_held(dir.path()) {
        assert!(Instant::now() < deadline, "daemon did not become ready");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Now submit a healthy research job for team-daemon-p15 (cap=1!). This only succeeds once
    // daemon has quarantined the corrupt RUNNING row!
    let date = synthetic_decision_date().to_string();
    let params = RunResearchBaselineParams {
        date: date.clone(),
        decision_time: Some(format!("{date}T09:00:00Z")),
        equity_idr: "100000000".to_string(),
        rules_config: config_path("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config_path("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config_path("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config_path("event_gate.idx_exploratory_v0_1.toml"),
    };
    let params_json = serde_json::to_string(&params).unwrap();

    let submit_deadline = Instant::now() + Duration::from_secs(20);
    let submitted_job_id = loop {
        let out = Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                "run_research_baseline",
                "--team",
                "team-daemon-p15",
                "--params-json",
                &params_json,
                "--idempotency-key",
                "healthy-after-corrupt-e2e",
            ])
            .output()
            .unwrap();
        if out.status.success() {
            let v: Value = serde_json::from_slice(&out.stdout).unwrap();
            break JobId::new(v["job_id"].as_str().unwrap()).unwrap();
        }
        assert!(
            Instant::now() < submit_deadline,
            "submit-job never succeeded after corrupt RUNNING row quarantine: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::thread::sleep(Duration::from_millis(50));
    };

    // Wait for healthy job to finish SUCCEEDED.
    let finish_deadline = Instant::now() + Duration::from_secs(60);
    let finished = loop {
        assert!(
            daemon.try_wait().unwrap().is_none(),
            "daemon exited unexpectedly!"
        );
        if let Ok(store) = SqliteMarketStore::open(&db) {
            if let Ok(Some(j)) = store.get_job(&submitted_job_id) {
                if j.status.is_terminal() {
                    break j;
                }
            }
        }
        assert!(
            Instant::now() < finish_deadline,
            "healthy job did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(finished.status, JobStatus::Succeeded);

    // Check exact numbers in the stored report.
    let store = SqliteMarketStore::open(&db).unwrap();
    let reports = store.load_reports_for_job(&submitted_job_id).unwrap();
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0]
            .findings
            .iter()
            .any(|f| f == "instruments_evaluated=5"),
        "findings={:?}",
        reports[0].findings
    );
    assert!(
        reports[0]
            .findings
            .iter()
            .any(|f| f == "eligible_for_saksi_primary=3"),
        "findings={:?}",
        reports[0].findings
    );

    // Clean stop via stop-daemon and inspect daemon stderr log.
    let stop = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    let output = daemon.wait_with_output().unwrap();
    assert!(output.status.success());
    let daemon_log = String::from_utf8_lossy(&output.stderr);
    assert!(
        daemon_log.contains("job-bad-queued-e2e") && daemon_log.contains("QUEUED"),
        "daemon log must record corrupt QUEUED row: {daemon_log}"
    );
    assert!(
        daemon_log.contains("job-bad-running-e2e") && daemon_log.contains("RUNNING"),
        "daemon log must record corrupt RUNNING row: {daemon_log}"
    );
    assert!(!daemon_log.contains("DO_NOT_LOG_Q_777"));
    assert!(!daemon_log.contains("DO_NOT_LOG_R_888"));
}
