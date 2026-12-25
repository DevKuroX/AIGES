//! Engine daemon mode (ARCHITECTURE Bab 5.1, ADR-028, FR-PLAT-01, T0-16, T0-18).
//!
//! The daemon:
//! - guarantees one process per data directory with an OS lock file (`instance_lock`);
//! - opens the data-directory SQLite database (single writer, ADR-037);
//! - reaps stale RUNNING jobs (heartbeat/deadline timeout -> TIMED_OUT);
//! - claims QUEUED jobs in priority-FIFO order and executes them through the same job
//!   runner as the CLI, running the synchronous core on `tokio::task::spawn_blocking`
//!   (ADR-030: Tokio only in the I/O layer);
//! - stops cleanly on Ctrl+C / SIGTERM (Unix), when the `engine.stop` file appears in the
//!   data directory, or when the caller sets its stop flag (Windows Service), then releases
//!   the lock. A stop also reaches the running job, which ends at its next checkpoint;
//! - ignores an `engine.stop` left behind by a previous process.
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
use std::time::{Duration, Instant};

use aiges_domain::{Clock, ErrorClass, JobContract};
use aiges_storage::SqliteMarketStore;

use crate::clock::SystemClock;
use crate::instance_lock::{
    acquire_engine_locks, canonicalize_db_path, clear_stale_stop_file, ReadyLock, STOP_FILE_NAME,
};
use crate::runner::{
    execute_job_until_stopped, finish_job_result, JobExecutionError, JobRunOutput,
};

/// How long a stop waits for the running job to reach a checkpoint. Shorter than the 30 s wait
/// hint the service reports to the SCM.
const STOP_GRACE: Duration = Duration::from_secs(20);
/// How often a running job is supervised for a stop request.
const STOP_POLL: Duration = Duration::from_millis(100);

/// Callback receiving human-readable daemon events (console mode discards them; service
/// mode appends them to `engine.log` with a UTC timestamp).
pub type DaemonLog<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Runs the daemon until a clean stop is requested. Returns an error when a second
/// instance tries to run for the same data directory or when a fatal storage/runtime
/// error occurs.
pub fn run_daemon(data_dir: &Path, db_file: &str, poll_ms: u64) -> Result<(), String> {
    run_daemon_with_log(
        data_dir,
        db_file,
        poll_ms,
        &|msg| eprintln!("{msg}"),
        Arc::new(AtomicBool::new(false)),
    )
}

/// Same as [`run_daemon`], forwarding daemon events to `log` (used by the Windows Service
/// to write its log file; console mode logs to stderr via the wrapper above). Setting `stop_flag`
/// requests a clean stop from inside this process, even before the loop has started.
pub fn run_daemon_with_log(
    data_dir: &Path,
    db_file: &str,
    poll_ms: u64,
    log: DaemonLog<'_>,
    stop_flag: Arc<AtomicBool>,
) -> Result<(), String> {
    run_daemon_with_executor(
        data_dir,
        db_file,
        poll_ms,
        log,
        stop_flag,
        Arc::new(|job, store, clock, stop| {
            execute_job_until_stopped(job, store, clock, Some(stop))
        }),
        STOP_GRACE,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_daemon_with_executor(
    data_dir: &Path,
    db_file: &str,
    poll_ms: u64,
    log: DaemonLog<'_>,
    stop_flag: Arc<AtomicBool>,
    executor: JobExecutor,
    stop_grace: Duration,
) -> Result<(), String> {
    log(&format!(
        "engine daemon starting (data_dir='{}', db_file='{}', poll_ms={})",
        data_dir.display(),
        db_file,
        poll_ms
    ));
    std::fs::create_dir_all(data_dir).map_err(|e| {
        format!(
            "failed to create engine data directory '{}': {e}",
            data_dir.display()
        )
    })?;
    let canon_data_dir = std::fs::canonicalize(data_dir).map_err(|e| {
        format!(
            "failed to canonicalize engine data directory '{}': {e}",
            data_dir.display()
        )
    })?;
    let raw_db_path = canon_data_dir.join(db_file);
    let (canon_db_path, canon_db_dir) = canonicalize_db_path(&raw_db_path)?;
    let locks = acquire_engine_locks(&canon_data_dir, &canon_db_dir)?;
    for lock in &locks {
        log(&format!(
            "instance lock acquired: '{}'",
            lock.path().display()
        ));
    }
    if clear_stale_stop_file(&canon_data_dir)? {
        log("removed a stale stop file left by a previous engine process");
    }
    let ready_lock = ReadyLock::acquire(&canon_data_dir)?;
    log(&format!(
        "engine ready lock acquired: '{}'",
        ready_lock.path().display()
    ));
    let store = SqliteMarketStore::open(&canon_db_path).map_err(|e| e.to_string())?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build Tokio runtime: {e}"))?;
    let result = runtime.block_on(daemon_loop_with_executor(
        store,
        clock,
        canon_data_dir,
        poll_ms,
        log,
        executor,
        stop_flag,
        stop_grace,
    ));
    // Never wait here for a job thread that missed its checkpoint.
    runtime.shutdown_background();
    drop(ready_lock);
    match &result {
        Ok(LoopEnd::Clean) => {
            drop(locks);
            log("engine daemon stopped; instance lock released");
        }
        Ok(LoopEnd::JobAbandoned) => {
            // The job thread may still write to the database, so the lock must live exactly as
            // long as this process.
            std::mem::forget(locks);
            log("engine daemon stopped; instance lock is held until the process exits");
        }
        Err(err) => log(&format!("engine daemon error: {err}")),
    }
    result.map(|_| ())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoopEnd {
    Clean,
    /// Stopped while a job was still running between two checkpoints.
    JobAbandoned,
}

type JobExecutor = Arc<
    dyn Fn(
            &JobContract,
            &mut SqliteMarketStore,
            &dyn Clock,
            &AtomicBool,
        ) -> Result<JobRunOutput, JobExecutionError>
        + Send
        + Sync,
>;

fn quarantine_and_log_unreadable_rows(
    store: &mut SqliteMarketStore,
    now: chrono::DateTime<chrono::Utc>,
    log: DaemonLog<'_>,
) -> Result<(), String> {
    let marked = store
        .quarantine_unreadable_active_jobs(now)
        .map_err(|e| format!("failed to inspect active job rows: {e}"))?;
    for (job_id, old_status, reason) in marked {
        log(&format!(
            "quarantined unreadable job row: job_id={job_id} old_status={old_status} reason={reason}"
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn daemon_loop_with_executor(
    store: SqliteMarketStore,
    clock: Arc<dyn Clock>,
    data_dir: PathBuf,
    poll_ms: u64,
    log: DaemonLog<'_>,
    executor: JobExecutor,
    stop_flag: Arc<AtomicBool>,
    stop_grace: Duration,
) -> Result<LoopEnd, String> {
    spawn_signal_listeners(stop_flag.clone());
    let stop_file = data_dir.join(STOP_FILE_NAME);
    let mut store = store;
    quarantine_and_log_unreadable_rows(&mut store, clock.now(), log)?;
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
        quarantine_and_log_unreadable_rows(&mut store, now, log)?;
        if let Err(e) = store.reap_stale_jobs(now) {
            return Err(format!("failed to reap stale jobs: {e}"));
        }
        let claimed = match store.claim_next_job(now) {
            Ok(claimed) => claimed,
            Err(e) => return Err(format!("failed to claim next job: {e}")),
        };
        match claimed {
            Some(job) => {
                if job.job_type.required_permission().is_some() && job.team_id.is_none() {
                    let reason =
                        "job_not_admitted: queued research job has no admitted team_id (FR-BOT-04)"
                            .to_string();
                    log(&format!(
                        "job {} rejected before execution: {reason}",
                        job.job_id
                    ));
                    let finish = finish_job_result(
                        &mut store,
                        &job,
                        Err(JobExecutionError::Failed {
                            class: ErrorClass::Permanent,
                            message: reason,
                        }),
                        clock.as_ref(),
                    );
                    match &finish {
                        Ok(outcome) => log(&format!("job {} finished: {outcome:?}", job.job_id)),
                        Err(e) => log(&format!("job {} result recording failed: {e}", job.job_id)),
                    }
                    if let Err(e) = finish {
                        return Err(format!("failed to record unadmitted job result: {e}"));
                    }
                    store_slot = Some(store);
                    continue;
                }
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
                let stop_for_exec = stop_flag.clone();
                let mut running = tokio::task::spawn_blocking(move || {
                    let result = match catch_unwind(AssertUnwindSafe(|| {
                        executor_for_exec(
                            &job_for_exec,
                            &mut store,
                            clock_for_exec.as_ref(),
                            &stop_for_exec,
                        )
                    })) {
                        Ok(res) => res,
                        Err(panic_payload) => Err(JobExecutionError::Failed {
                            class: ErrorClass::Panic,
                            message: extract_panic_message(panic_payload),
                        }),
                    };
                    (store, result)
                });
                let mut stop_seen: Option<Instant> = None;
                let joined = loop {
                    tokio::select! {
                        joined = &mut running => break joined,
                        () = tokio::time::sleep(STOP_POLL) => {}
                    }
                    if !stop_flag.load(Ordering::SeqCst) && !stop_file.exists() {
                        continue;
                    }
                    stop_flag.store(true, Ordering::SeqCst);
                    let since = *stop_seen.get_or_insert_with(|| {
                        log(&format!(
                            "clean stop requested; waiting for job {} to reach a checkpoint",
                            job.job_id
                        ));
                        Instant::now()
                    });
                    if since.elapsed() >= stop_grace {
                        log(&format!(
                            "job {} reached no checkpoint within {stop_grace:?}; stopping without \
                             it, the next start recovers it like a crashed job",
                            job.job_id
                        ));
                        let _ = std::fs::remove_file(&stop_file);
                        return Ok(LoopEnd::JobAbandoned);
                    }
                };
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
    Ok(LoopEnd::Clean)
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
        let executor: JobExecutor = Arc::new(move |job, _store, clock, _stop| {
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
            Arc::new(AtomicBool::new(false)),
            STOP_GRACE,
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

    fn plain_job(key: &str, timeout_seconds: u32, max_attempts: u32) -> NewJob {
        NewJob {
            job_type: JobType::VerifyReproducibility,
            scope: JobScope {
                market: "test".to_string(),
                instruments: vec![],
                team: "test".to_string(),
                role: "supervision".to_string(),
                priority: 0,
                priority_reason: "test".to_string(),
                requester: "test".to_string(),
            },
            input_refs: vec![],
            idempotency_key: key.to_string(),
            payload: serde_json::json!({ "dir": key }),
            scheduled_at: None,
            deadline: None,
            timeout_seconds,
            max_attempts,
        }
    }

    fn run_loop(
        dir: &Path,
        store: SqliteMarketStore,
        executor: JobExecutor,
        stop: Arc<AtomicBool>,
        grace: Duration,
    ) -> Result<LoopEnd, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let end = runtime.block_on(async {
            let run = daemon_loop_with_executor(
                store,
                Arc::new(SystemClock),
                dir.to_path_buf(),
                10,
                &|_| {},
                executor,
                stop,
                grace,
            );
            tokio::time::timeout(Duration::from_secs(60), run).await
        });
        runtime.shutdown_background();
        end.expect("daemon loop did not end")
    }

    /// AUD-P0-WORKER-19: the stop file must reach the job that is running right now, and the
    /// interrupted job must be able to resume.
    #[test]
    fn stop_reaches_the_running_job_and_requeues_it() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("aiges.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let now = chrono::Utc::now();
        let retry = store.submit_job(&plain_job("retry", 60, 2), now).unwrap();
        let data_dir = dir.path().to_path_buf();
        let executor: JobExecutor = Arc::new(move |job, store, clock, stop| {
            request_stop(&data_dir).unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            while !stop.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "stop never reached the job");
                std::thread::sleep(Duration::from_millis(5));
            }
            // The real runner must end at its first checkpoint.
            execute_job_until_stopped(job, store, clock, Some(stop))
        });
        let stop = Arc::new(AtomicBool::new(false));
        let end = run_loop(dir.path(), store, executor, stop, Duration::from_secs(60));
        assert_eq!(end, Ok(LoopEnd::Clean));
        let store = SqliteMarketStore::open(&db).unwrap();
        let job = store.get_job(&retry.job.job_id).unwrap().unwrap();
        assert_eq!(job.status, JobStatus::Queued, "{job:?}");
        assert!(job.error_message.unwrap().contains("engine is stopping"));
        assert!(!dir.path().join(STOP_FILE_NAME).exists());
    }

    /// AUD-P0-WORKER-19: a job that never reaches a checkpoint cannot hold the engine.
    #[test]
    fn stop_does_not_wait_forever_for_a_job_without_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("aiges.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let job = store
            .submit_job(&plain_job("stuck", 60, 2), chrono::Utc::now())
            .unwrap()
            .job;
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let blocked = std::sync::Mutex::new(blocked);
        let executor: JobExecutor = Arc::new(move |_, _, _, stop| {
            stop.store(true, Ordering::SeqCst);
            let _ = blocked.lock().unwrap().recv();
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "released".to_string(),
            })
        });
        let stop = Arc::new(AtomicBool::new(false));
        let end = run_loop(
            dir.path(),
            store,
            executor,
            stop,
            Duration::from_millis(200),
        );
        assert_eq!(end, Ok(LoopEnd::JobAbandoned));
        drop(release);

        // The next start recovers the abandoned job (requeue) and runs it.
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            store.get_job(&job.job_id).unwrap().unwrap().status,
            JobStatus::Running
        );
        let attempts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = attempts.clone();
        let executor: JobExecutor = Arc::new(move |job, _, _, stop| {
            seen.lock().unwrap().push(job.attempt_count);
            stop.store(true, Ordering::SeqCst);
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "second attempt".to_string(),
            })
        });
        let stop = Arc::new(AtomicBool::new(false));
        let end = run_loop(dir.path(), store, executor, stop, STOP_GRACE);
        assert_eq!(end, Ok(LoopEnd::Clean));
        assert_eq!(*attempts.lock().unwrap(), vec![2]);
    }

    /// Queued jobs whose deadline has passed are closed by the loop, not executed.
    #[test]
    fn loop_reaps_expired_jobs_before_claiming() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("aiges.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let now = chrono::Utc::now();
        let mut expired = plain_job("expired", 60, 1);
        expired.deadline = Some(now - chrono::Duration::seconds(5));
        let created = now - chrono::Duration::seconds(60);
        let expired = store.submit_job(&expired, created).unwrap().job;
        let live = store.submit_job(&plain_job("live", 60, 1), now).unwrap();
        let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = ran.clone();
        let executor: JobExecutor = Arc::new(move |job, _, _, stop| {
            seen.lock().unwrap().push(job.job_id.clone());
            stop.store(true, Ordering::SeqCst);
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "done".to_string(),
            })
        });
        let stop = Arc::new(AtomicBool::new(false));
        run_loop(dir.path(), store, executor, stop, STOP_GRACE).unwrap();
        assert_eq!(*ran.lock().unwrap(), vec![live.job.job_id]);
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            store.get_job(&expired.job_id).unwrap().unwrap().status,
            JobStatus::TimedOut
        );
    }

    /// AUD-P0-WORKER-10: the Windows Service can be told to stop before the loop starts. That
    /// request lives in memory, so clearing a stale stop file must not lose it.
    #[test]
    fn stop_flag_set_before_start_ends_the_daemon_and_stale_file_is_cleared() {
        let dir = tempfile::tempdir().unwrap();
        request_stop(dir.path()).unwrap();
        let messages = std::sync::Mutex::new(Vec::new());
        let log = |m: &str| messages.lock().unwrap().push(m.to_string());
        let stop = Arc::new(AtomicBool::new(true));
        run_daemon_with_log(dir.path(), "aiges.sqlite", 10, &log, stop).unwrap();
        assert!(!dir.path().join(STOP_FILE_NAME).exists());
        let messages = messages.into_inner().unwrap();
        assert!(messages.iter().any(|m| m.contains("stale stop file")));
        assert!(!crate::instance_lock::is_held(dir.path()));
    }

    /// P0B-11 (Criterion 13, catches M6): legacy queued research jobs with `team_id IS NULL`
    /// are failed permanently (`job_not_admitted`) without invoking the executor.
    #[test]
    fn daemon_fails_legacy_unadmitted_research_job_without_executing() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("aiges.sqlite");
        let now = chrono::Utc::now();
        let legacy_new = NewJob {
            job_type: JobType::RunResearchBaseline,
            scope: JobScope {
                market: "idx_equity".to_string(),
                instruments: vec![],
                team: "research".to_string(),
                role: "legacy".to_string(),
                priority: 10,
                priority_reason: "legacy pre-0010 queued job".to_string(),
                requester: "legacy-cli".to_string(),
            },
            input_refs: vec![],
            idempotency_key: "legacy-null-team".to_string(),
            payload: serde_json::json!({}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 3,
        };
        let legacy_id =
            SqliteMarketStore::seed_pre_0010_database_with_legacy_job(&db, &legacy_new, now)
                .unwrap();
        let mut store = SqliteMarketStore::open(&db).unwrap();
        assert!(
            store
                .get_job(&legacy_id)
                .unwrap()
                .unwrap()
                .team_id
                .is_none(),
            "migrated pre-0010 job must keep team_id NULL"
        );
        let follow_up = store
            .submit_job(&plain_job("after-legacy", 60, 1), now)
            .unwrap()
            .job;

        let executed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = executed.clone();
        let executor: JobExecutor = Arc::new(move |job, _, _, stop| {
            seen.lock().unwrap().push(job.job_id.clone());
            stop.store(true, Ordering::SeqCst);
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "sentinel stop".to_string(),
            })
        });
        let stop = Arc::new(AtomicBool::new(false));
        let end = run_loop(dir.path(), store, executor, stop, STOP_GRACE);
        assert_eq!(end, Ok(LoopEnd::Clean));

        // Legacy job must NOT have been passed to the executor.
        assert_eq!(*executed.lock().unwrap(), vec![follow_up.job_id]);

        let verify = SqliteMarketStore::open(&db).unwrap();
        let stored = verify.get_job(&legacy_id).unwrap().unwrap();
        assert_eq!(stored.status, JobStatus::Failed);
        assert_eq!(stored.error_class, Some(ErrorClass::Permanent));
        assert!(stored
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("job_not_admitted"));
        let attempts = verify.load_job_attempts(&legacy_id).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(
            attempts[0].outcome,
            Some(aiges_domain::AttemptOutcome::FailedPermanent)
        );
        assert!(attempts[0]
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("job_not_admitted"));
    }

    /// P0B-13 (M11): `engine.ready` MUST be acquired strictly AFTER `clear_stale_stop_file`,
    /// so a stop file written once `engine.ready` is held is never deleted as stale.
    #[test]
    fn ready_lock_is_acquired_after_clearing_stale_stop_file() {
        let dir = tempfile::tempdir().unwrap();
        // Place a stale stop file before startup.
        request_stop(dir.path()).unwrap();

        let dir_path = dir.path().to_path_buf();
        let saw_stale_cleared = Arc::new(AtomicBool::new(false));
        let saw_ready_acquired = Arc::new(AtomicBool::new(false));
        let stale_flag = saw_stale_cleared.clone();
        let ready_flag = saw_ready_acquired.clone();

        let handle = std::thread::spawn(move || {
            let log = |msg: &str| {
                if msg.contains("removed a stale stop file") {
                    // Ready lock must NOT be held yet when clearing stale stop file (catches M11).
                    assert!(
                        !crate::instance_lock::is_ready_held(&dir_path),
                        "engine.ready must not be held before/during clear_stale_stop_file"
                    );
                    stale_flag.store(true, Ordering::SeqCst);
                }
                if msg.contains("engine ready lock acquired") {
                    assert!(
                        crate::instance_lock::is_ready_held(&dir_path),
                        "engine.ready must be held once announced"
                    );
                    assert!(
                        !dir_path.join(STOP_FILE_NAME).exists(),
                        "stale stop file must already be gone before ready lock"
                    );
                    // Simulate `stop-daemon` arriving the instant engine.ready is held.
                    request_stop(&dir_path).unwrap();
                    ready_flag.store(true, Ordering::SeqCst);
                }
            };
            run_daemon_with_log(
                &dir_path,
                "aiges.sqlite",
                10,
                &log,
                Arc::new(AtomicBool::new(false)),
            )
        });

        let deadline = Instant::now() + Duration::from_secs(15);
        while !handle.is_finished() {
            if Instant::now() > deadline {
                // Unstick thread so test reports failure cleanly.
                let _ = request_stop(dir.path());
                let _ = handle.join();
                panic!("daemon did not stop after stop file was written post-ready (M11!)");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        handle.join().unwrap().unwrap();
        assert!(saw_stale_cleared.load(Ordering::SeqCst));
        assert!(saw_ready_acquired.load(Ordering::SeqCst));
        assert!(!crate::instance_lock::is_ready_held(dir.path()));
        assert!(!crate::instance_lock::is_held(dir.path()));
    }

    /// P0B-13: daemon logs one line per quarantined corrupt row (`job_id`, old status, reason)
    /// without logging payload contents, and keeps executing healthy jobs.
    #[test]
    fn daemon_logs_quarantined_rows_without_payload_and_runs_healthy_job() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("aiges.sqlite");
        let now = chrono::Utc::now();
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let bad_q = store
            .submit_job(&plain_job("bad-q-log", 60, 1), now)
            .unwrap()
            .job;
        let healthy = store
            .submit_job(&plain_job("healthy-after-bad", 60, 1), now)
            .unwrap()
            .job;
        drop(store);

        // Inject a corrupt job_type and a payload sentinel via SQLite (outside storage).
        let py_code = r#"
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
conn.execute(
    "UPDATE jobs SET job_type = 'future_unknown_type', payload_json = ? WHERE job_id = ?",
    ('{"secret_sentinel":"PAYLOAD_NEVER_LOG_ME_991"}', sys.argv[2]),
)
conn.commit()
conn.close()
"#;
        let ok = ["python3", "python"].iter().any(|exe| {
            std::process::Command::new(exe)
                .args(["-c", py_code])
                .arg(&db)
                .arg(bad_q.job_id.as_str())
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        });
        assert!(ok, "python sqlite helper failed");

        let store = SqliteMarketStore::open(&db).unwrap();
        let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = ran.clone();
        let executor: JobExecutor = Arc::new(move |job, _, _, stop| {
            seen.lock().unwrap().push(job.job_id.clone());
            stop.store(true, Ordering::SeqCst);
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "done".to_string(),
            })
        });
        let logs = std::sync::Mutex::new(Vec::new());
        let log = |m: &str| logs.lock().unwrap().push(m.to_string());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let end = runtime.block_on(daemon_loop_with_executor(
            store,
            Arc::new(SystemClock),
            dir.path().to_path_buf(),
            10,
            &log,
            executor,
            Arc::new(AtomicBool::new(false)),
            STOP_GRACE,
        ));
        runtime.shutdown_background();
        assert_eq!(end, Ok(LoopEnd::Clean));
        assert_eq!(*ran.lock().unwrap(), vec![healthy.job_id]);

        let logs = logs.into_inner().unwrap();
        let q_lines: Vec<&String> = logs
            .iter()
            .filter(|l| l.contains("quarantined unreadable job row"))
            .collect();
        assert_eq!(q_lines.len(), 1, "expected 1 quarantine log line: {logs:?}");
        assert!(q_lines[0].contains(bad_q.job_id.as_str()));
        assert!(q_lines[0].contains("QUEUED"));
        assert!(q_lines[0].contains("future_unknown_type"));
        assert!(
            logs.iter().all(|l| !l.contains("PAYLOAD_NEVER_LOG_ME_991")),
            "payload must never be written to daemon logs: {logs:?}"
        );
    }

    /// P0A-19 (Kriteria 4, M6): when the daemon exits via `JobAbandoned` because a running job
    /// misses its stop checkpoint, both `engine.lock` files (data_dir and separate db_dir) MUST
    /// stay held while `engine.ready` is released.
    #[test]
    fn daemon_holds_engine_locks_and_releases_ready_lock_when_job_abandoned() {
        use crate::instance_lock::{is_held, is_ready_held};
        use std::sync::mpsc;

        let data_dir = tempfile::tempdir().unwrap();
        let db_dir = tempfile::tempdir().unwrap();
        let db_path = db_dir.path().join("aiges.sqlite");
        let now = utc_from_text("2026-12-25T10:00:00Z").unwrap();

        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        store
            .submit_job(
                &NewJob {
                    job_type: JobType::VerifyReproducibility,
                    scope: JobScope {
                        market: "test".to_string(),
                        instruments: vec![],
                        team: "test".to_string(),
                        role: "lock-abandoned".to_string(),
                        priority: 1,
                        priority_reason: "test".to_string(),
                        requester: "test".to_string(),
                    },
                    input_refs: vec![],
                    idempotency_key: "p0a19-abandoned-job".to_string(),
                    payload: serde_json::json!({ "dir": "stuck" }),
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 60,
                    max_attempts: 1,
                },
                now,
            )
            .unwrap();
        drop(store);

        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_for_watcher = stop_flag.clone();

        let watcher = std::thread::spawn(move || {
            started_rx.recv().unwrap();
            stop_for_watcher.store(true, Ordering::SeqCst);
        });

        let executor: JobExecutor = Arc::new(move |_job, _store, _clock, _stop| {
            let _ = started_tx.send(());
            let _ = release_rx.lock().unwrap().recv();
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "released after test check".to_string(),
            })
        });

        let db_file = db_path.to_string_lossy().to_string();
        let res = run_daemon_with_executor(
            data_dir.path(),
            &db_file,
            20,
            &|_| {},
            stop_flag,
            executor,
            Duration::from_millis(200),
        );
        assert_eq!(res, Ok(()));
        watcher.join().unwrap();

        // Both engine.lock files MUST remain held (M6), while engine.ready MUST be released.
        assert!(
            is_held(data_dir.path()),
            "data_dir engine.lock must remain held after JobAbandoned (M6)"
        );
        assert!(
            is_held(db_dir.path()),
            "db_dir engine.lock must remain held after JobAbandoned (M6)"
        );
        assert!(
            !is_ready_held(data_dir.path()),
            "engine.ready must be released after JobAbandoned"
        );

        // Unblock the abandoned worker thread cleanly before tempdir cleanup.
        let _ = release_tx.send(());
    }

    /// P0A-19 (Kriteria 4, M7): when the daemon stops cleanly, all three locks
    /// (`data_dir/engine.lock`, `db_dir/engine.lock`, `data_dir/engine.ready`) are released.
    #[test]
    fn daemon_releases_all_three_locks_on_clean_stop() {
        use crate::instance_lock::{is_held, is_ready_held};

        let data_dir = tempfile::tempdir().unwrap();
        let db_dir = tempfile::tempdir().unwrap();
        let db_path = db_dir.path().join("aiges.sqlite");
        drop(SqliteMarketStore::open(&db_path).unwrap());

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_for_watcher = stop_flag.clone();
        let data_dir_for_watcher = data_dir.path().to_path_buf();
        let watcher = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !is_ready_held(&data_dir_for_watcher) {
                assert!(Instant::now() < deadline, "daemon never became ready");
                std::thread::sleep(Duration::from_millis(10));
            }
            stop_for_watcher.store(true, Ordering::SeqCst);
        });

        let executor: JobExecutor = Arc::new(|_job, _store, _clock, _stop| {
            Err(JobExecutionError::Failed {
                class: ErrorClass::Permanent,
                message: "unused".to_string(),
            })
        });
        let db_file = db_path.to_string_lossy().to_string();
        let res = run_daemon_with_executor(
            data_dir.path(),
            &db_file,
            20,
            &|_| {},
            stop_flag,
            executor,
            Duration::from_millis(200),
        );
        assert_eq!(res, Ok(()));
        watcher.join().unwrap();

        assert!(
            !is_held(data_dir.path()),
            "data_dir engine.lock must be released on clean stop (M7)"
        );
        assert!(
            !is_held(db_dir.path()),
            "db_dir engine.lock must be released on clean stop (M7)"
        );
        assert!(
            !is_ready_held(data_dir.path()),
            "engine.ready must be released on clean stop (M7)"
        );
    }
}
