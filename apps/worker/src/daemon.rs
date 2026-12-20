//! Engine daemon mode (ARCHITECTURE Bab 5.1, ADR-028, FR-PLAT-01, T0-16, T0-18).
//!
//! The daemon:
//! - guarantees one process per data directory with an OS lock file (`instance_lock`);
//! - opens the data-directory SQLite database (single writer, ADR-037);
//! - reaps stale RUNNING jobs (heartbeat/deadline timeout -> TIMED_OUT);
//! - claims QUEUED jobs in priority-FIFO order and executes them through the same job
//!   runner as the CLI, running the synchronous core on `tokio::task::spawn_blocking`
//!   (ADR-030: Tokio only in the I/O layer);
//! - stops cleanly on Ctrl+C / SIGTERM (Unix) or when the `engine.stop` file appears in
//!   the data directory, then releases the lock.
//!
//! The same loop runs in console mode (`daemon`) and under the Windows Service
//! (`service-run`, T0-18); the service passes a log callback so lifecycle and job events
//! reach `engine.log` in the data directory instead of a non-existent console.
//!
//! Not included: Engine API (HTTP/IPC), Tauri, resource-policy scheduler (OD-19). The
//! scheduler is a simple priority-FIFO queue and does not use Market Clock availability or
//! resource limits yet.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aiges_domain::{Clock, ErrorClass, JobContract};
use aiges_storage::SqliteMarketStore;

use crate::clock::SystemClock;
use crate::instance_lock::{InstanceLock, STOP_FILE_NAME};
use crate::runner::{execute_job, finish_job_result, JobExecutionError, JobRunOutput};

/// Callback receiving human-readable daemon events (console mode discards them; service
/// mode appends them to `engine.log` with a UTC timestamp).
pub type DaemonLog<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Runs the daemon until a clean stop is requested. Returns an error when a second
/// instance tries to run for the same data directory or when a fatal storage/runtime
/// error occurs.
pub fn run_daemon(data_dir: &Path, db_file: &str, poll_ms: u64) -> Result<(), String> {
    run_daemon_with_log(data_dir, db_file, poll_ms, &|_| {})
}

/// Same as [`run_daemon`], forwarding daemon events to `log` (used by the Windows Service
/// to write its log file; console mode uses the no-op wrapper above).
pub fn run_daemon_with_log(
    data_dir: &Path,
    db_file: &str,
    poll_ms: u64,
    log: DaemonLog<'_>,
) -> Result<(), String> {
    log(&format!(
        "engine daemon starting (data_dir='{}', db_file='{}', poll_ms={})",
        data_dir.display(),
        db_file,
        poll_ms
    ));
    let lock = InstanceLock::acquire(data_dir)?;
    log(&format!(
        "instance lock acquired: '{}'",
        lock.path().display()
    ));
    let db_path = data_dir.join(db_file);
    let store = SqliteMarketStore::open(&db_path).map_err(|e| e.to_string())?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;
    let result = runtime.block_on(daemon_loop(
        store,
        clock,
        data_dir.to_path_buf(),
        poll_ms,
        log,
    ));
    drop(lock);
    match &result {
        Ok(()) => log("engine daemon stopped; instance lock released"),
        Err(err) => log(&format!("engine daemon error: {err}")),
    }
    result
}

fn spawn_signal_listeners(stop_flag: Arc<AtomicBool>) {
    let flag = stop_flag.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            flag.store(true, Ordering::SeqCst);
        }
    });
    #[cfg(unix)]
    {
        let flag = stop_flag;
        tokio::spawn(async move {
            if let Ok(mut stream) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                stream.recv().await;
                flag.store(true, Ordering::SeqCst);
            }
        });
    }
    #[cfg(not(unix))]
    {
        let _ = stop_flag;
    }
}

fn extract_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        format!("job execution panicked: {s}")
    } else if let Some(s) = payload.downcast_ref::<String>() {
        format!("job execution panicked: {s}")
    } else {
        "job execution panicked with non-string payload".to_string()
    }
}

async fn daemon_loop(
    store: SqliteMarketStore,
    clock: Arc<dyn Clock>,
    data_dir: PathBuf,
    poll_ms: u64,
    log: DaemonLog<'_>,
) -> Result<(), String> {
    daemon_loop_with_executor(
        store,
        clock,
        data_dir,
        poll_ms,
        log,
        Arc::new(|job, store, clock| execute_job(job, store, clock)),
    )
    .await
}

type JobExecutor = Arc<
    dyn Fn(
            &JobContract,
            &mut SqliteMarketStore,
            &dyn Clock,
        ) -> Result<JobRunOutput, JobExecutionError>
        + Send
        + Sync,
>;

async fn daemon_loop_with_executor(
    store: SqliteMarketStore,
    clock: Arc<dyn Clock>,
    data_dir: PathBuf,
    poll_ms: u64,
    log: DaemonLog<'_>,
    executor: JobExecutor,
) -> Result<(), String> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    spawn_signal_listeners(stop_flag.clone());
    let stop_file = data_dir.join(STOP_FILE_NAME);
    let mut store = store;
    match store.recover_interrupted_running_jobs(clock.now()) {
        Ok(0) => {}
        Ok(n) => log(&format!(
            "recovered {n} interrupted RUNNING job(s) from prior daemon crash"
        )),
        Err(e) => return Err(format!("failed to recover interrupted running jobs: {e}")),
    }
    let mut store_slot = Some(store);
    let sleep_duration = Duration::from_millis(poll_ms.max(10));

    loop {
        if stop_flag.load(Ordering::SeqCst) || stop_file.exists() {
            log("clean stop requested; daemon loop exiting");
            break;
        }
        let mut store = store_slot
            .take()
            .ok_or_else(|| "internal error: store slot empty".to_string())?;
        let now = clock.now();
        if let Err(e) = store.reap_stale_jobs(now) {
            return Err(format!("failed to reap stale jobs: {e}"));
        }
        let claimed = match store.claim_next_job(now) {
            Ok(claimed) => claimed,
            Err(e) => return Err(format!("failed to claim next job: {e}")),
        };
        match claimed {
            Some(job) => {
                log(&format!(
                    "job {} claimed (type={}, attempt={}/{})",
                    job.job_id,
                    job.job_type.as_str(),
                    job.attempt_count,
                    job.max_attempts
                ));
                let job_for_exec = job.clone();
                let clock_for_exec = clock.clone();
                let executor_for_exec = executor.clone();
                let joined = tokio::task::spawn_blocking(move || {
                    let result = match catch_unwind(AssertUnwindSafe(|| {
                        executor_for_exec(&job_for_exec, &mut store, clock_for_exec.as_ref())
                    })) {
                        Ok(res) => res,
                        Err(panic_payload) => Err(JobExecutionError::Failed {
                            class: ErrorClass::Panic,
                            message: extract_panic_message(panic_payload),
                        }),
                    };
                    (store, result)
                })
                .await;
                let (mut returned_store, result) = match joined {
                    Ok(pair) => pair,
                    Err(join_err) => {
                        return Err(format!("job execution task failed: {join_err}"));
                    }
                };
                let finish = finish_job_result(&mut returned_store, &job, result, clock.as_ref());
                match &finish {
                    Ok(outcome) => log(&format!("job {} finished: {outcome:?}", job.job_id)),
                    Err(e) => log(&format!("job {} result recording failed: {e}", job.job_id)),
                }
                if let Err(e) = finish {
                    return Err(format!("failed to record job result: {e}"));
                }
                store_slot = Some(returned_store);
            }
            None => {
                store_slot = Some(store);
                tokio::time::sleep(sleep_duration).await;
            }
        }
    }
    let _ = std::fs::remove_file(&stop_file);
    Ok(())
}

/// Requests a clean daemon stop by creating the stop file in the data directory.
pub fn request_stop(data_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| {
        format!(
            "failed to create engine data directory '{}': {e}",
            data_dir.display()
        )
    })?;
    let stop_file = data_dir.join(STOP_FILE_NAME);
    std::fs::write(&stop_file, b"stop\n")
        .map_err(|e| format!("failed to write stop file '{}': {e}", stop_file.display()))?;
    Ok(stop_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{
        utc_from_text, FixedClock, JobScope, JobStatus, JobType, NewJob, ReportContract,
        REPORT_SCHEMA_VERSION,
    };

    #[test]
    fn daemon_isolates_job_panic_and_continues_to_next_job() {
        let dir = std::env::temp_dir().join(format!(
            "aiges-daemon-panic-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("aiges.sqlite");
        let now = utc_from_text("2026-12-20T04:00:00Z").unwrap();
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(now));

        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let mk_job = |key: &str, prio: u32| NewJob {
            job_type: JobType::VerifyReproducibility,
            scope: JobScope {
                market: "test".to_string(),
                instruments: vec![],
                team: "test".to_string(),
                role: "panic-isolation".to_string(),
                priority: prio,
                priority_reason: "test".to_string(),
                requester: "test".to_string(),
            },
            input_refs: vec![],
            idempotency_key: key.to_string(),
            payload: serde_json::json!({ "dir": key }),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 2,
        };
        let panic_job = store.submit_job(&mk_job("panic-job", 10), now).unwrap().job;
        let ok_job = store.submit_job(&mk_job("ok-job", 1), now).unwrap().job;

        let dir_for_stop = dir.clone();
        let executor: JobExecutor = Arc::new(move |job, _store, clock| {
            if job.idempotency_key == "panic-job" {
                panic!("simulated worker panic F-01");
            }
            let report = ReportContract {
                report_id: format!("report-{}-a1", job.job_id.as_str()),
                job_id: job.job_id.clone(),
                producer: "test".to_string(),
                schema_version: REPORT_SCHEMA_VERSION.to_string(),
                scope: job.scope.clone(),
                generated_at: clock.now(),
                decision_time: clock.now(),
                findings: vec!["ok=true".to_string()],
                supporting_evidence: vec!["test".to_string()],
                opposing_evidence: vec![],
                limitations: vec![],
                source_refs: vec!["test".to_string()],
                reason: "ok".to_string(),
                payload_hash_sha256: String::new(),
                supersedes: None,
            }
            .with_computed_payload_hash()
            .unwrap();
            let _ = request_stop(&dir_for_stop);
            Ok(JobRunOutput {
                output_json: "{\"ok\":true}".to_string(),
                result_ref: report.report_id.clone(),
                report,
            })
        });

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let res = runtime.block_on(daemon_loop_with_executor(
            store,
            clock,
            dir.clone(),
            10,
            &|_| {},
            executor,
        ));
        assert!(
            res.is_ok(),
            "daemon must stay alive and exit cleanly: {res:?}"
        );

        let verify_store = SqliteMarketStore::open(&db_path).unwrap();
        let j1 = verify_store.get_job(&panic_job.job_id).unwrap().unwrap();
        assert_eq!(j1.status, JobStatus::Failed);
        assert_eq!(j1.error_class, Some(ErrorClass::Panic));
        assert!(j1
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("simulated worker panic F-01"));
        let r1 = verify_store
            .load_reports_for_job(&panic_job.job_id)
            .unwrap();
        assert_eq!(r1.len(), 1, "panic message must be recorded in report");
        assert!(r1[0]
            .findings
            .iter()
            .any(|f| f.contains("simulated worker panic F-01")));

        let j2 = verify_store.get_job(&ok_job.job_id).unwrap().unwrap();
        assert_eq!(j2.status, JobStatus::Succeeded);
        assert_eq!(
            verify_store
                .load_reports_for_job(&ok_job.job_id)
                .unwrap()
                .len(),
            1
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
