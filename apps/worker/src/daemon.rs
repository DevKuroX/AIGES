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

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aiges_domain::Clock;
use aiges_storage::SqliteMarketStore;

use crate::clock::SystemClock;
use crate::instance_lock::{InstanceLock, STOP_FILE_NAME};
use crate::runner::{execute_job, finish_job_result};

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

async fn daemon_loop(
    store: SqliteMarketStore,
    clock: Arc<dyn Clock>,
    data_dir: PathBuf,
    poll_ms: u64,
    log: DaemonLog<'_>,
) -> Result<(), String> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    spawn_signal_listeners(stop_flag.clone());
    let stop_file = data_dir.join(STOP_FILE_NAME);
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
                let joined = tokio::task::spawn_blocking(move || {
                    let result = execute_job(&job_for_exec, &mut store, clock_for_exec.as_ref());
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
