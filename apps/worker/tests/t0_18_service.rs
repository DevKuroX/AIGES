//! T0-18 / PoC-02 tests: operator `submit-job` / `job-status` CLI against a running daemon
//! queue, and Windows-only `service-run` fail-closed behaviour outside the SCM.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED,
};
use aiges_domain::{utc_from_text, DataOriginClass, JobStatus};
use aiges_storage::SqliteMarketStore;
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::instance_lock::is_held;
use aiges_worker::runner::RunResearchBaselineParams;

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

fn wait_until_locked(data_dir: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if is_held(data_dir) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn submit_job_cli_enqueues_into_running_daemon_and_job_status_shows_report() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    drop(build_synthetic_store(&db_path));

    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    // Register and activate a research team for B-07 admission (FR-BOT-04).
    let reg = Command::new(bin)
        .args(["team-register", "--db"])
        .arg(&db_path)
        .args([
            "--team-id",
            "idx-research-t018",
            "--market-class",
            "equity",
            "--venue",
            "IDX",
            "--instrument",
            "*",
            "--permission",
            "run_research",
            "--max-concurrent-jobs",
            "4",
        ])
        .output()
        .expect("team-register must run");
    assert!(
        reg.status.success(),
        "team-register failed: {}",
        String::from_utf8_lossy(&reg.stderr)
    );
    let start = Command::new(bin)
        .args(["team-start", "--db"])
        .arg(&db_path)
        .args(["--team-id", "idx-research-t018"])
        .output()
        .expect("team-start must run");
    assert!(
        start.status.success(),
        "team-start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    let mut daemon = Command::new(bin)
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("daemon must spawn");
    assert!(
        wait_until_locked(dir.path(), Duration::from_secs(30)),
        "daemon did not take the instance lock within 30s"
    );

    // Submit a job into the live service database through the operator CLI. The daemon's
    // writer connection and this short CLI write are serialized by SQLite WAL + busy timeout.
    let params_json = serde_json::to_string(&research_params()).unwrap();
    let submit = Command::new(bin)
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-research-t018",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:synthetic",
            "--idempotency-key",
            "poc02-cli-submit",
            "--timeout-seconds",
            "300",
        ])
        .output()
        .expect("submit-job must run");
    assert!(
        submit.status.success(),
        "submit-job failed: {}",
        String::from_utf8_lossy(&submit.stderr)
    );
    let submitted: serde_json::Value = serde_json::from_slice(&submit.stdout).unwrap();
    assert_eq!(submitted["created"], true);

    // Also verify `--params-file` (F-05) accepts UTF-8 JSON file (including UTF-8 BOM from
    // PowerShell 5.1 `Set-Content -Encoding utf8`) and rejects simultaneous `--params-json`.
    let params_file_path = dir.path().join("params.json");
    std::fs::write(&params_file_path, format!("\u{feff}{params_json}")).unwrap();
    let submit_file = Command::new(bin)
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-research-t018",
            "--params-file",
        ])
        .arg(&params_file_path)
        .args([
            "--input-ref",
            "db:synthetic",
            "--idempotency-key",
            "poc02-cli-submit-file",
            "--timeout-seconds",
            "300",
        ])
        .output()
        .expect("submit-job --params-file must run");
    assert!(
        submit_file.status.success(),
        "submit-job --params-file failed: {}",
        String::from_utf8_lossy(&submit_file.stderr)
    );
    let conflict = Command::new(bin)
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-research-t018",
            "--params-json",
            &params_json,
            "--params-file",
        ])
        .arg(&params_file_path)
        .args(["--idempotency-key", "poc02-cli-conflict"])
        .output()
        .expect("submit-job conflict check must run");
    assert!(
        !conflict.status.success(),
        "--params-json and --params-file must be mutually exclusive"
    );
    assert_eq!(submitted["created"], true);
    assert_eq!(submitted["status"], "QUEUED");
    let job_id_text = submitted["job_id"].as_str().unwrap().to_string();
    let job_id = aiges_domain::JobId::new(&job_id_text).unwrap();

    // Re-submitting the same key + payload returns the existing job.
    let again = Command::new(bin)
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-research-t018",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:synthetic",
            "--idempotency-key",
            "poc02-cli-submit",
            "--timeout-seconds",
            "300",
        ])
        .output()
        .expect("second submit-job must run");
    assert!(again.status.success());
    let again_json: serde_json::Value = serde_json::from_slice(&again.stdout).unwrap();
    assert_eq!(again_json["created"], false);
    assert_eq!(again_json["job_id"], job_id_text);

    // The running daemon must claim and process the submitted job.
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut finished = None;
    while Instant::now() < deadline {
        if let Ok(store) = SqliteMarketStore::open(&db_path) {
            if let Some(job) = store.get_job(&job_id).unwrap() {
                if job.status.is_terminal() {
                    finished = Some(job);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let finished = finished.expect("daemon must finish the submitted job within 90s");
    assert_eq!(finished.status, JobStatus::Succeeded);
    assert_eq!(finished.attempt_count, 1);

    let status = Command::new(bin)
        .args(["job-status", "--db"])
        .arg(&db_path)
        .args(["--job-id", &job_id_text])
        .output()
        .expect("job-status must run");
    assert!(
        status.status.success(),
        "job-status failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    let status_json: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status_json["job"]["status"], "SUCCEEDED");
    assert_eq!(status_json["report_count"], 1);
    let report = &status_json["reports"][0];
    assert_eq!(report["job_id"], job_id_text);
    assert_eq!(report["payload_hash_sha256"].as_str().unwrap().len(), 64);
    assert!(!report["reason"].as_str().unwrap().trim().is_empty());
    assert!(!report["source_refs"].as_array().unwrap().is_empty());

    aiges_worker::daemon::request_stop(dir.path()).unwrap();
    let stop_deadline = Instant::now() + Duration::from_secs(15);
    let exit = loop {
        if let Some(status) = daemon.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > stop_deadline {
            let _ = daemon.kill();
            panic!("daemon did not stop cleanly within 15s");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(exit.success());
    assert!(!is_held(dir.path()));
}

#[test]
fn submit_job_rejects_payload_that_does_not_match_job_contract() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let out = Command::new(bin)
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "verify_reproducibility",
            "--params-json",
            "{\"dir\":\"x\",\"unexpected\":1}",
            "--idempotency-key",
            "bad-payload",
        ])
        .output()
        .expect("submit-job must run");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("unknown field"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(windows)]
#[test]
fn service_run_outside_scm_fails_closed_without_starting_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("engine");
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let out = Command::new(bin)
        .args(["service-run", "--data-dir"])
        .arg(&data_dir)
        .output()
        .expect("service-run must run");
    assert!(
        !out.status.success(),
        "service-run must refuse to run when not started by the SCM"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Service Control Manager"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !data_dir.join("engine.lock").exists(),
        "service-run must not start the daemon loop outside the SCM"
    );
    assert!(
        !data_dir.join("engine.log").exists(),
        "service-run must not write a service log outside the SCM"
    );
}
