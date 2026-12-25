//! Single-instance lock per engine data directory (ARCHITECTURE Bab 5.1,
//! FR-PLAT-01).
//!
//! The lock is an OS-level exclusive lock on `engine.lock` (`File::try_lock`: `flock` on
//! Unix, `LockFileEx` on Windows). The operating system releases it when the holding
//! process exits for any reason, including a crash, power loss or forced OS restart, so a
//! leftover `engine.lock` file never blocks a restart (required for unattended service
//! restart, PoC-02 / T0-18). While a live instance holds the lock, a second instance for
//! the same data directory is refused.
//!
//! The file itself is intentionally left in place on shutdown: deleting it would race with
//! a new instance that has just opened and locked it. Whether an instance is running is
//! determined by [`is_held`], never by the file's existence.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const LOCK_FILE_NAME: &str = "engine.lock";
pub const READY_LOCK_FILE_NAME: &str = "engine.ready";
pub const STOP_FILE_NAME: &str = "engine.stop";

/// Short retry budget when acquiring locks so a transient `is_held` / `is_ready_held` probe
/// never causes a starting engine to fail (`AUD-P0-WORKER-29`).
const ACQUIRE_RETRY_BUDGET: Duration = Duration::from_millis(200);
const ACQUIRE_RETRY_SLEEP: Duration = Duration::from_millis(5);

#[derive(Debug)]
pub struct InstanceLock {
    path: PathBuf,
    // Holding the handle keeps the OS lock; dropping it (or process death) releases it.
    file: File,
}

/// Secondary OS-level exclusive lock on `engine.ready`, acquired ONLY AFTER `InstanceLock`
/// and `clear_stale_stop_file` succeed, and released when the stop-listening loop exits
/// (`AUD-P0-WORKER-29`).
///
/// Only long-running processes that read `engine.stop` (daemon and price recorder) acquire
/// `ReadyLock`; one-shot CLI jobs hold `InstanceLock` only.
#[derive(Debug)]
pub struct ReadyLock {
    path: PathBuf,
    file: File,
}

fn open_lock_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn try_lock_with_retry(file: &File) -> Result<(), TryLockError> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {
                if start.elapsed() >= ACQUIRE_RETRY_BUDGET {
                    return Err(TryLockError::WouldBlock);
                }
                std::thread::sleep(ACQUIRE_RETRY_SLEEP);
            }
            Err(err) => return Err(err),
        }
    }
}

fn write_lock_pid(file: &mut File) {
    // Informational only; liveness is decided by the OS lock, not by this content.
    let _ = file.set_len(0);
    let _ = writeln!(file, "pid={}", std::process::id());
    let _ = file.flush();
}

impl InstanceLock {
    /// Acquires the single-instance lock for `data_dir`. Returns a descriptive error when
    /// another live instance already holds the lock.
    pub fn acquire(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| {
            format!(
                "failed to create engine data directory '{}': {e}",
                data_dir.display()
            )
        })?;
        let path = data_dir.join(LOCK_FILE_NAME);
        let mut file = open_lock_file(&path)
            .map_err(|e| format!("failed to open engine lock file '{}': {e}", path.display()))?;
        match try_lock_with_retry(&file) {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(format!(
                    "another engine instance is already running for data directory '{}' \
                     (lock '{}' is held); refusing to start a second instance",
                    data_dir.display(),
                    path.display()
                ));
            }
            Err(TryLockError::Error(e)) => {
                return Err(format!(
                    "failed to lock engine lock file '{}': {e}",
                    path.display()
                ));
            }
        }
        write_lock_pid(&mut file);
        Ok(Self { path, file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ReadyLock {
    /// Acquires the `engine.ready` lock for `data_dir`. Call ONLY AFTER `InstanceLock::acquire`
    /// and `clear_stale_stop_file` have completed.
    pub fn acquire(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| {
            format!(
                "failed to create engine data directory '{}': {e}",
                data_dir.display()
            )
        })?;
        let path = data_dir.join(READY_LOCK_FILE_NAME);
        let mut file = open_lock_file(&path).map_err(|e| {
            format!(
                "failed to open engine ready lock file '{}': {e}",
                path.display()
            )
        })?;
        match try_lock_with_retry(&file) {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(format!(
                    "another engine instance already holds ready lock '{}' for data directory '{}'",
                    path.display(),
                    data_dir.display()
                ));
            }
            Err(TryLockError::Error(e)) => {
                return Err(format!(
                    "failed to lock engine ready lock file '{}': {e}",
                    path.display()
                ));
            }
        }
        write_lock_pid(&mut file);
        Ok(Self { path, file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

// Closing the file is not enough on Unix: a child process that another thread is starting holds a
// copy of the descriptor until it runs its own program, and the lock lives as long as any copy.
// An explicit unlock releases it for every copy.
impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl Drop for ReadyLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// Removes an `engine.stop` left behind by a previous process. Call it right after acquiring the
/// lock: a stop request is addressed to the instance running at that moment, so a file that is
/// older than this instance must not end it (AUD-P0-WORKER-10). A file that cannot be removed is
/// an error, because the engine would otherwise exit immediately while looking healthy.
pub fn clear_stale_stop_file(data_dir: &Path) -> Result<bool, String> {
    let path = data_dir.join(STOP_FILE_NAME);
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "failed to remove stale stop file '{}': {e}",
            path.display()
        )),
    }
}

fn is_lock_file_held(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    match open_lock_file(path) {
        Ok(file) => match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock();
                false
            }
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Error(_)) => true,
        },
        // Cannot open: be conservative and report it as held.
        Err(_) => true,
    }
}

/// Reports whether a live engine instance (daemon, recorder, or one-shot CLI job) currently
/// holds `engine.lock` for `data_dir`. Never reads the lock file contents (Windows locks
/// prevent reading locked files from another process).
pub fn is_held(data_dir: &Path) -> bool {
    is_lock_file_held(&data_dir.join(LOCK_FILE_NAME))
}

/// Reports whether a live daemon or recorder has finished startup stale-stop cleanup and
/// currently holds `engine.ready` for `data_dir` (`AUD-P0-WORKER-29`).
pub fn is_ready_held(data_dir: &Path) -> bool {
    is_lock_file_held(&data_dir.join(READY_LOCK_FILE_NAME))
}

fn canonicalize_dir_allowing_missing_leaf(dir: &Path) -> Result<PathBuf, String> {
    let mut tail = Vec::new();
    let mut cur = dir;
    loop {
        match fs::symlink_metadata(cur) {
            Ok(_) => {
                let mut canon = fs::canonicalize(cur).map_err(|e| {
                    format!(
                        "failed to canonicalize directory '{}' for '{}' \
                         (broken symlink or inaccessible target): {e}",
                        cur.display(),
                        dir.display()
                    )
                })?;
                if !canon.is_dir() {
                    return Err(format!(
                        "database parent path '{}' is not a directory",
                        canon.display()
                    ));
                }
                for comp in tail.into_iter().rev() {
                    canon.push(comp);
                }
                return Ok(canon);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = cur.file_name() else {
                    let mut canon = fs::canonicalize(Path::new("."))
                        .map_err(|e| format!("failed to canonicalize current directory: {e}"))?;
                    for comp in tail.into_iter().rev() {
                        canon.push(comp);
                    }
                    return Ok(canon);
                };
                tail.push(name.to_os_string());
                cur = match cur.parent() {
                    Some(p) if !p.as_os_str().is_empty() => p,
                    _ => Path::new("."),
                };
            }
            Err(err) => {
                return Err(format!(
                    "failed to inspect directory '{}': {err}",
                    cur.display()
                ));
            }
        }
    }
}

/// Resolves a database path to `(canonical_db_path, canonical_db_dir)` (`AUD-P0-WORKER-29`):
/// - Existing DB file (or symlink to existing DB file): canonicalizes the file itself.
/// - Dangling symlink pointing to a missing target: returns an error (never creates anything).
/// - Missing DB file (not a symlink): canonicalizes its parent directory (or deepest existing
///   ancestor if nested directories do not exist yet) and joins the file name.
pub fn canonicalize_db_path(db: &Path) -> Result<(PathBuf, PathBuf), String> {
    if db.as_os_str().is_empty() {
        return Err("database path must not be empty".to_string());
    }
    match fs::symlink_metadata(db) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let canon_db = fs::canonicalize(db).map_err(|e| {
                format!(
                    "database path '{}' is a symlink whose target does not exist: {e}",
                    db.display()
                )
            })?;
            if canon_db.is_dir() {
                return Err(format!(
                    "database path '{}' resolves to a directory '{}'",
                    db.display(),
                    canon_db.display()
                ));
            }
            let canon_dir = canon_db
                .parent()
                .ok_or_else(|| {
                    format!(
                        "canonical database path '{}' has no parent directory",
                        canon_db.display()
                    )
                })?
                .to_path_buf();
            Ok((canon_db, canon_dir))
        }
        Ok(meta) => {
            if meta.is_dir() {
                return Err(format!(
                    "database path '{}' is a directory, not a file",
                    db.display()
                ));
            }
            let canon_db = fs::canonicalize(db).map_err(|e| {
                format!(
                    "failed to canonicalize database path '{}': {e}",
                    db.display()
                )
            })?;
            let canon_dir = canon_db
                .parent()
                .ok_or_else(|| {
                    format!(
                        "canonical database path '{}' has no parent directory",
                        canon_db.display()
                    )
                })?
                .to_path_buf();
            Ok((canon_db, canon_dir))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let file_name = db
                .file_name()
                .ok_or_else(|| format!("database path '{}' has no file name", db.display()))?;
            let parent = match db.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => Path::new("."),
            };
            let canon_dir = canonicalize_dir_allowing_missing_leaf(parent)?;
            let canon_db = canon_dir.join(file_name);
            Ok((canon_db, canon_dir))
        }
        Err(err) => Err(format!(
            "failed to inspect database path '{}': {err}",
            db.display()
        )),
    }
}

/// Acquires `InstanceLock` for `data_dir`, and also for `db_dir` when the canonical database
/// directory differs from `data_dir` (for example when `data_dir/aiges.sqlite` is a symlink to
/// another directory). Locks are acquired in sorted path order to avoid AB/BA contention.
pub fn acquire_engine_locks(data_dir: &Path, db_dir: &Path) -> Result<Vec<InstanceLock>, String> {
    if data_dir == db_dir {
        return Ok(vec![InstanceLock::acquire(data_dir)?]);
    }
    let mut dirs = [data_dir, db_dir];
    dirs.sort();
    let mut locks = Vec::with_capacity(2);
    for dir in dirs {
        locks.push(InstanceLock::acquire(dir)?);
    }
    Ok(locks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_for_same_data_dir_is_refused_and_lock_is_released_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        assert!(lock.path().exists());
        assert!(is_held(dir.path()));
        let err = InstanceLock::acquire(dir.path()).unwrap_err();
        assert!(
            err.contains("already running") && err.contains("refusing"),
            "unexpected error: {err}"
        );
        drop(lock);
        assert!(!is_held(dir.path()), "lock must be released on drop");
        // After release a new instance can acquire the lock.
        let again = InstanceLock::acquire(dir.path()).unwrap();
        drop(again);
    }

    /// AUD-P0-WORKER-38: a child process being started by another thread must not keep a released
    /// lock alive.
    #[cfg(unix)]
    #[test]
    fn released_locks_are_free_while_other_threads_start_processes() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let stop = AtomicBool::new(false);
        let still_held = std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while !stop.load(Ordering::SeqCst) {
                        std::process::Command::new("true").status().unwrap();
                    }
                });
            }
            let held = (0..2_000)
                .filter(|_| {
                    drop(InstanceLock::acquire(dir.path()));
                    drop(ReadyLock::acquire(dir.path()));
                    is_held(dir.path()) || is_ready_held(dir.path())
                })
                .count();
            stop.store(true, Ordering::SeqCst);
            held
        });
        assert_eq!(still_held, 0, "of 2000 releases");
    }

    #[test]
    fn stale_lock_file_left_by_a_crashed_instance_does_not_block_restart() {
        // Simulates a crash: the file exists (with a dead pid) but no process holds the
        // OS lock. The engine must start without manual cleanup (PoC-02 / T0-18).
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(LOCK_FILE_NAME), "pid=999999\n").unwrap();
        assert!(!is_held(dir.path()));
        let lock = InstanceLock::acquire(dir.path()).expect("stale lock file must not block");
        assert!(is_held(dir.path()));
        drop(lock);
    }

    #[test]
    fn missing_lock_file_is_not_held() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_held(dir.path()));
        assert!(!is_ready_held(dir.path()));
    }

    #[test]
    fn ready_lock_lifecycle_and_retry_past_brief_probe() {
        let dir = tempfile::tempdir().unwrap();
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        assert!(is_held(dir.path()));
        assert!(!is_ready_held(dir.path()));

        let ready = ReadyLock::acquire(dir.path()).unwrap();
        assert!(is_ready_held(dir.path()));
        drop(ready);
        assert!(!is_ready_held(dir.path()));
        assert!(is_held(dir.path()));
        drop(lock);
        assert!(!is_held(dir.path()));

        // A transient hold shorter than ACQUIRE_RETRY_BUDGET (200ms) must not fail acquire.
        let holder = InstanceLock::acquire(dir.path()).unwrap();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(holder);
        });
        let acquired = InstanceLock::acquire(dir.path())
            .expect("acquire must retry briefly past transient lock hold");
        handle.join().unwrap();
        drop(acquired);
    }

    #[cfg(unix)]
    #[test]
    fn canonicalize_db_path_resolves_symlinks_and_rejects_dangling_symlink() {
        let real_dir = tempfile::tempdir().unwrap();
        let alias_dir = tempfile::tempdir().unwrap();
        let real_db = real_dir.path().join("real.sqlite");
        fs::write(&real_db, b"").unwrap();

        // Symlink to existing DB.
        let link_db = alias_dir.path().join("link.sqlite");
        std::os::unix::fs::symlink(&real_db, &link_db).unwrap();
        let (canon_db, canon_dir) = canonicalize_db_path(&link_db).unwrap();
        assert_eq!(canon_db, fs::canonicalize(&real_db).unwrap());
        assert_eq!(canon_dir, fs::canonicalize(real_dir.path()).unwrap());

        // Dangling symlink -> error.
        let dangling = alias_dir.path().join("dangling.sqlite");
        std::os::unix::fs::symlink(real_dir.path().join("missing.sqlite"), &dangling).unwrap();
        let err = canonicalize_db_path(&dangling).unwrap_err();
        assert!(err.contains("symlink"), "unexpected error: {err}");

        // Non-existent DB inside symlinked directory -> canonicalizes parent dir.
        let dir_link = alias_dir.path().join("dir_link");
        std::os::unix::fs::symlink(real_dir.path(), &dir_link).unwrap();
        let (canon_new, canon_new_dir) =
            canonicalize_db_path(&dir_link.join("brand_new.sqlite")).unwrap();
        assert_eq!(canon_new_dir, fs::canonicalize(real_dir.path()).unwrap());
        assert_eq!(canon_new, canon_new_dir.join("brand_new.sqlite"));
    }
}
