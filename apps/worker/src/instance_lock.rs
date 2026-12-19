//! Single-instance lock file per engine data directory (ARCHITECTURE Bab 5.1,
//! FR-PLAT-01).
//!
//! The lock file is created exclusively (`create_new`). If it already exists, another
//! engine instance owns the data directory and the second instance refuses to run.
//! The lock file is removed on clean shutdown.
//!
//! Limitation (documented for T0-16): a crashed process can leave a stale lock file;
//! an operator must remove it before restarting. Windows Service lifecycle management is
//! T0-18.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const LOCK_FILE_NAME: &str = "engine.lock";
pub const STOP_FILE_NAME: &str = "engine.stop";

#[derive(Debug)]
pub struct InstanceLock {
    path: PathBuf,
    _file: File,
}

impl InstanceLock {
    /// Acquires the single-instance lock for `data_dir`. Returns a descriptive error when
    /// another instance already holds the lock.
    pub fn acquire(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| {
            format!(
                "failed to create engine data directory '{}': {e}",
                data_dir.display()
            )
        })?;
        let path = data_dir.join(LOCK_FILE_NAME);
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(format!(
                    "another engine instance is already running for data directory '{}' \
                     (lock file '{}' exists); refusing to start a second instance",
                    data_dir.display(),
                    path.display()
                ));
            }
            Err(e) => {
                return Err(format!(
                    "failed to create engine lock file '{}': {e}",
                    path.display()
                ));
            }
        };
        let _ = writeln!(file, "pid={}", std::process::id());
        let _ = file.flush();
        Ok(Self { path, _file: file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_for_same_data_dir_is_refused_and_lock_is_removed_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        assert!(lock.path().exists());
        let err = InstanceLock::acquire(dir.path()).unwrap_err();
        assert!(
            err.contains("already running") && err.contains("refusing"),
            "unexpected error: {err}"
        );
        drop(lock);
        assert!(!dir.path().join(LOCK_FILE_NAME).exists());
        // After a clean release a new instance can acquire the lock.
        let again = InstanceLock::acquire(dir.path()).unwrap();
        drop(again);
    }
}
