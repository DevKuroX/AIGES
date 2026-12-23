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

pub const LOCK_FILE_NAME: &str = "engine.lock";
pub const STOP_FILE_NAME: &str = "engine.stop";

#[derive(Debug)]
pub struct InstanceLock {
    path: PathBuf,
    // Holding the handle keeps the OS lock; dropping it (or process death) releases it.
    _file: File,
}

fn open_lock_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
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
        match file.try_lock() {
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
        // Informational only; liveness is decided by the OS lock, not by this content.
        let _ = file.set_len(0);
        let _ = writeln!(file, "pid={}", std::process::id());
        let _ = file.flush();
        Ok(Self { path, _file: file })
    }

    pub fn path(&self) -> &Path {
        &self.path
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

/// Reports whether a live engine instance currently holds the lock for `data_dir`.
/// A missing or stale (unlocked) `engine.lock` file reports `false`.
pub fn is_held(data_dir: &Path) -> bool {
    let path = data_dir.join(LOCK_FILE_NAME);
    if !path.exists() {
        return false;
    }
    match open_lock_file(&path) {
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
    }
}
