//! Windows Service support shared logic (T0-18 / PoC-02, FR-PLAT-01, FR-PLAT-03,
//! ARCHITECTURE Bab 5.1).
//!
//! SCM-independent logic lives here so it compiles and is unit-tested on every platform:
//! - fixed service data directory resolution;
//! - service control -> clean-stop mapping and lifecycle state machine;
//! - append-only UTC-timestamped service log file.
//!
//! Windows-specific SCM code (service dispatcher, control handler, install/uninstall)
//! lives in `service_windows.rs` behind `cfg(windows)`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use aiges_domain::Clock;
use chrono::{DateTime, SecondsFormat, Utc};

/// Windows service name registered with the Service Control Manager.
pub const SERVICE_NAME: &str = "AIGESEngine";
pub const SERVICE_DISPLAY_NAME: &str = "AIGES Engine";
pub const SERVICE_DESCRIPTION: &str =
    "AIGES headless engine host: runs the job queue daemon as a Windows Service.";
/// Dedicated least-privilege service account. LocalSystem is never used as a fallback.
pub const LOCAL_SERVICE_ACCOUNT: &str = r"NT AUTHORITY\LocalService";
/// Well-known SID for `NT AUTHORITY\LocalService` (`*S-1-5-19`), locale-independent for icacls.
pub const LOCAL_SERVICE_SID: &str = "*S-1-5-19";
pub const SERVICE_LOG_FILE: &str = "engine.log";
pub const DEFAULT_DB_FILE: &str = "aiges.sqlite";
pub const DEFAULT_POLL_MS: u64 = 100;

#[cfg(windows)]
pub const DEFAULT_SERVICE_DATA_DIR: &str = r"C:\ProgramData\AIGES\engine";
#[cfg(not(windows))]
pub const DEFAULT_SERVICE_DATA_DIR: &str = "/var/lib/aiges/engine";

/// Fixed default data directory used when the service is installed without an override.
pub fn default_data_dir() -> PathBuf {
    PathBuf::from(DEFAULT_SERVICE_DATA_DIR)
}

/// Resolves the service data directory: explicit override when provided, otherwise the
/// fixed default (`C:\ProgramData\AIGES\engine` on Windows).
pub fn resolve_data_dir(override_dir: Option<PathBuf>) -> PathBuf {
    override_dir.unwrap_or_else(default_data_dir)
}

/// Default `%ProgramFiles%` when the environment variable is unavailable.
pub const DEFAULT_PROGRAM_FILES: &str = r"C:\Program Files";
/// Required final path component of the application directory that contains the data
/// directory. Install hardens this directory's ACL, so it must be AIGES-owned and never a
/// shared system directory such as `C:\ProgramData` itself.
pub const SERVICE_APP_DIR_NAME: &str = "AIGES";

/// Directory holding the installed service binary: `<ProgramFiles>\AIGES\bin`.
/// `Program Files` is writable only by administrators by default, so a standard user cannot
/// plant a DLL next to the service executable (DLL search order starts at the exe folder).
pub fn service_bin_dir(program_files: Option<&Path>) -> PathBuf {
    program_files
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_PROGRAM_FILES))
        .join(SERVICE_APP_DIR_NAME)
        .join("bin")
}

/// Returns the application directory (parent of `data_dir`) whose ACL `service-install`
/// replaces. Refuses any layout where that parent is not a dedicated `AIGES` directory, so
/// hardening can never strip permissions from `C:\ProgramData`, a drive root, or a profile.
pub fn validate_service_app_dir(data_dir: &Path) -> Result<PathBuf, String> {
    let app_dir = data_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| {
            format!(
                "service data directory '{}' has no parent application directory",
                data_dir.display()
            )
        })?;
    let named_aiges = app_dir
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .eq_ignore_ascii_case(SERVICE_APP_DIR_NAME)
        })
        .unwrap_or(false);
    let has_grandparent = app_dir
        .parent()
        .map(|p| !p.as_os_str().is_empty())
        .unwrap_or(false);
    if !named_aiges || !has_grandparent {
        return Err(format!(
            "service data directory must be '<somewhere>\\{SERVICE_APP_DIR_NAME}\\<data>' \
             (default C:\\ProgramData\\AIGES\\engine); refusing '{}' because install replaces \
             the ACL of its parent directory",
            data_dir.display()
        ));
    }
    Ok(app_dir.to_path_buf())
}

/// Well-known broad principals that must not be able to write AIGES service directories:
/// Users, Everyone, Authenticated Users, Interactive. (`CREATOR OWNER` is not listed: it only
/// applies to objects created by a principal that already has create rights, and the
/// default `Program Files` ACL carries it for administrators' subfolders.)
pub const BROAD_PRINCIPAL_SIDS: [&str; 4] = ["S-1-5-32-545", "S-1-1-0", "S-1-5-11", "S-1-5-4"];

/// Whether a .NET `FileSystemRights` rendering (names or a raw integer for generic rights)
/// grants any write-type access.
pub fn rights_allow_write(rights: &str) -> bool {
    let trimmed = rights.trim();
    if let Ok(raw) = trimmed.parse::<i64>() {
        let mask = raw as u32;
        const GENERIC_ALL: u32 = 0x1000_0000;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        // FILE_WRITE_DATA|FILE_APPEND_DATA|FILE_WRITE_EA|FILE_DELETE_CHILD|FILE_WRITE_ATTRIBUTES
        // |DELETE|WRITE_DAC|WRITE_OWNER
        const SPECIFIC_WRITE: u32 =
            0x0002 | 0x0004 | 0x0010 | 0x0040 | 0x0100 | 0x0001_0000 | 0x0004_0000 | 0x0008_0000;
        return mask & (GENERIC_ALL | GENERIC_WRITE | SPECIFIC_WRITE) != 0;
    }
    const WRITE_NAMES: [&str; 9] = [
        "FullControl",
        "Modify",
        "Write",
        "AppendData",
        "CreateFiles",
        "CreateDirectories",
        "Delete",
        "ChangePermissions",
        "TakeOwnership",
    ];
    trimmed
        .split(',')
        .map(str::trim)
        .any(|part| WRITE_NAMES.iter().any(|name| part.starts_with(name)))
}

/// Checks ACL entries given as `(sid, rights)` pairs. With `deny_any_broad_ace` every ACE
/// for a broad principal is refused (AIGES-owned data/app directories); otherwise only
/// write-type ACEs are refused (binary directory, where read/execute for Users is normal).
pub fn find_broad_write_access(
    entries: &[(String, String)],
    deny_any_broad_ace: bool,
) -> Vec<String> {
    entries
        .iter()
        .filter(|(sid, rights)| {
            BROAD_PRINCIPAL_SIDS.contains(&sid.trim())
                && (deny_any_broad_ace || rights_allow_write(rights))
        })
        .map(|(sid, rights)| format!("{}:{}", sid.trim(), rights.trim()))
        .collect()
}

/// SCM control events that matter to the engine, independent of the Windows crate types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceControlSignal {
    Stop,
    Shutdown,
    Interrogate,
    Other,
}

/// What the engine does for a service control event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceControlAction {
    /// Ask the running daemon to stop cleanly through the existing stop mechanism.
    RequestCleanStop,
    /// Report the current service status without changing state.
    Interrogate,
    /// Reject the control as not implemented.
    NotImplemented,
}

/// Maps an SCM control event to the engine's clean-stop behaviour. `Stop` and `Shutdown`
/// both request the existing clean stop (in-memory flag observed by the daemon loop); other
/// controls are not implemented.
pub fn map_service_control(signal: ServiceControlSignal) -> ServiceControlAction {
    match signal {
        ServiceControlSignal::Stop | ServiceControlSignal::Shutdown => {
            ServiceControlAction::RequestCleanStop
        }
        ServiceControlSignal::Interrogate => ServiceControlAction::Interrogate,
        ServiceControlSignal::Other => ServiceControlAction::NotImplemented,
    }
}

/// Service lifecycle phase reported to the SCM: StartPending -> Running -> StopPending ->
/// Stopped (Running/StartPending -> Stopped directly when the daemon exits on its own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServicePhase {
    StartPending,
    Running,
    StopPending,
    Stopped,
}

impl ServicePhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::StartPending => "START_PENDING",
            Self::Running => "RUNNING",
            Self::StopPending => "STOP_PENDING",
            Self::Stopped => "STOPPED",
        }
    }
}

/// SCM-independent lifecycle state machine. The Windows layer maps each phase to the
/// matching `ServiceState` and reports it; this type enforces the legal order.
#[derive(Debug, Clone)]
pub struct ServiceLifecycle {
    phase: ServicePhase,
}

impl ServiceLifecycle {
    pub fn new() -> Self {
        Self {
            phase: ServicePhase::StartPending,
        }
    }

    pub fn phase(&self) -> ServicePhase {
        self.phase
    }

    pub fn on_start_complete(&mut self) -> Result<ServicePhase, String> {
        if self.phase != ServicePhase::StartPending {
            return Err(format!(
                "cannot transition to RUNNING from {}",
                self.phase.as_str()
            ));
        }
        self.phase = ServicePhase::Running;
        Ok(self.phase)
    }

    /// Handles Stop/Shutdown. Idempotent while already StopPending; refused once stopped.
    pub fn on_stop_request(&mut self) -> Result<ServicePhase, String> {
        match self.phase {
            ServicePhase::StartPending | ServicePhase::Running => {
                self.phase = ServicePhase::StopPending;
                Ok(self.phase)
            }
            ServicePhase::StopPending => Ok(self.phase),
            ServicePhase::Stopped => Err("service is already stopped".to_string()),
        }
    }

    /// Marks the service stopped (from any non-terminal phase); Stopped is final.
    pub fn on_stopped(&mut self) -> ServicePhase {
        self.phase = ServicePhase::Stopped;
        self.phase
    }
}

impl Default for ServiceLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

/// Formats one service log line: `<UTC RFC3339 millis> [LEVEL] message` with embedded
/// newlines flattened so one event stays on one line.
pub fn format_log_line(now: DateTime<Utc>, level: &str, message: &str) -> String {
    let timestamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let flattened = message.replace('\r', " ").replace('\n', " | ");
    format!("{timestamp} [{}] {flattened}", level.to_ascii_uppercase())
}

/// Append-only service log file in the data directory (`engine.log`). A Windows Service
/// has no console, so lifecycle and daemon events are written here with UTC timestamps.
#[derive(Debug, Clone)]
pub struct ServiceLogger {
    log_path: PathBuf,
}

impl ServiceLogger {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            log_path: data_dir.join(SERVICE_LOG_FILE),
        }
    }

    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    /// Appends one line. Logging failures are intentionally non-fatal: a missing log file
    /// must never take the engine down, and there is no console to report to.
    pub fn log(&self, clock: &dyn Clock, level: &str, message: &str) {
        let line = format_log_line(clock.now(), level, message);
        if let Some(parent) = self.log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }
}

/// Configuration fixed at service install time and parsed from the `service-run` CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRunConfig {
    pub data_dir: PathBuf,
    pub db_file: String,
    pub poll_ms: u64,
}

impl Default for ServiceRunConfig {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            db_file: DEFAULT_DB_FILE.to_string(),
            poll_ms: DEFAULT_POLL_MS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{utc_from_text, FixedClock};

    #[test]
    fn data_dir_defaults_to_programdata_on_windows_and_honours_override() {
        let default = default_data_dir();
        assert_eq!(resolve_data_dir(None), default);
        #[cfg(windows)]
        assert_eq!(default, PathBuf::from(r"C:\ProgramData\AIGES\engine"));
        #[cfg(not(windows))]
        assert_eq!(default, PathBuf::from("/var/lib/aiges/engine"));

        let custom = PathBuf::from("custom/engine");
        assert_eq!(resolve_data_dir(Some(custom.clone())), custom);
    }

    #[test]
    fn service_bin_dir_is_under_program_files_not_the_data_tree() {
        let pf = Path::new("PF");
        assert_eq!(
            service_bin_dir(Some(pf)),
            Path::new("PF").join("AIGES").join("bin")
        );
        assert_eq!(
            service_bin_dir(None),
            PathBuf::from(DEFAULT_PROGRAM_FILES)
                .join("AIGES")
                .join("bin")
        );
        assert_eq!(
            service_bin_dir(Some(Path::new(""))),
            PathBuf::from(DEFAULT_PROGRAM_FILES)
                .join("AIGES")
                .join("bin")
        );
    }

    #[test]
    fn app_dir_must_be_a_dedicated_aiges_directory() {
        let ok = Path::new("root").join("AIGES").join("engine");
        assert_eq!(
            validate_service_app_dir(&ok).unwrap(),
            Path::new("root").join("AIGES")
        );
        let lower = Path::new("root").join("aiges").join("engine");
        assert!(validate_service_app_dir(&lower).is_ok());
        // Parent would be a shared system directory: refused.
        assert!(validate_service_app_dir(&Path::new("ProgramData").join("engine")).is_err());
        assert!(validate_service_app_dir(Path::new("engine")).is_err());
        // `AIGES` directly at the top level (no grandparent) is refused too.
        assert!(validate_service_app_dir(&Path::new("AIGES").join("engine")).is_err());
    }

    #[test]
    fn write_rights_detection_covers_names_and_generic_masks() {
        assert!(rights_allow_write("FullControl"));
        assert!(rights_allow_write("Modify, Synchronize"));
        assert!(rights_allow_write("CreateFiles, AppendData"));
        assert!(rights_allow_write("268435456")); // GENERIC_ALL
        assert!(rights_allow_write("1073741824")); // GENERIC_WRITE
        assert!(!rights_allow_write("ReadAndExecute, Synchronize"));
        assert!(!rights_allow_write("-1610612736")); // GENERIC_READ | GENERIC_EXECUTE
    }

    #[test]
    fn broad_principals_are_refused_on_data_dirs_and_write_refused_on_bin_dir() {
        let users_read = ("S-1-5-32-545".to_string(), "ReadAndExecute".to_string());
        let users_add = (
            "S-1-5-32-545".to_string(),
            "CreateFiles, AppendData".to_string(),
        );
        let admins = ("S-1-5-32-544".to_string(), "FullControl".to_string());
        let local_service = ("S-1-5-19".to_string(), "Modify, Synchronize".to_string());
        // Default C:\ProgramData inheritance (Users add-file) is exactly what must be caught.
        assert_eq!(
            find_broad_write_access(&[admins.clone(), users_add.clone()], false).len(),
            1
        );
        // Data/app dirs: any broad ACE refused, even read.
        assert_eq!(
            find_broad_write_access(&[users_read.clone(), local_service.clone()], true).len(),
            1
        );
        // Bin dir: Users read/execute is fine.
        assert!(find_broad_write_access(&[users_read, admins, local_service], false).is_empty());
    }

    #[test]
    fn stop_and_shutdown_map_to_clean_stop_and_other_controls_are_not_implemented() {
        assert_eq!(
            map_service_control(ServiceControlSignal::Stop),
            ServiceControlAction::RequestCleanStop
        );
        assert_eq!(
            map_service_control(ServiceControlSignal::Shutdown),
            ServiceControlAction::RequestCleanStop
        );
        assert_eq!(
            map_service_control(ServiceControlSignal::Interrogate),
            ServiceControlAction::Interrogate
        );
        assert_eq!(
            map_service_control(ServiceControlSignal::Other),
            ServiceControlAction::NotImplemented
        );
    }

    #[test]
    fn lifecycle_reports_start_pending_running_stop_pending_stopped_in_order() {
        let mut lifecycle = ServiceLifecycle::new();
        assert_eq!(lifecycle.phase(), ServicePhase::StartPending);
        assert!(lifecycle.on_stop_request().is_ok());
        assert_eq!(lifecycle.phase(), ServicePhase::StopPending);
        // Start completion is refused once a stop was requested.
        assert!(lifecycle.on_start_complete().is_err());
        assert_eq!(lifecycle.on_stopped(), ServicePhase::Stopped);
        assert_eq!(lifecycle.phase(), ServicePhase::Stopped);
        // Stopped is final: no stop or restart transition is accepted.
        assert!(lifecycle.on_stop_request().is_err());
        assert!(lifecycle.on_start_complete().is_err());
        assert_eq!(lifecycle.on_stopped(), ServicePhase::Stopped);

        let mut normal = ServiceLifecycle::new();
        assert_eq!(normal.on_start_complete().unwrap(), ServicePhase::Running);
        assert_eq!(normal.on_stop_request().unwrap(), ServicePhase::StopPending);
        // A repeated stop request while StopPending is idempotent.
        assert_eq!(normal.on_stop_request().unwrap(), ServicePhase::StopPending);
        assert_eq!(normal.on_stopped(), ServicePhase::Stopped);
    }

    #[test]
    fn log_lines_are_utc_timestamped_and_appended_in_order() {
        let t0 = utc_from_text("2026-12-20T01:02:03Z").unwrap();
        assert_eq!(
            format_log_line(t0, "info", "service running"),
            "2026-12-20T01:02:03.000Z [INFO] service running"
        );
        assert_eq!(
            format_log_line(t0, "error", "line one\nline two"),
            "2026-12-20T01:02:03.000Z [ERROR] line one | line two"
        );

        let dir = tempfile::tempdir().unwrap();
        let logger = ServiceLogger::new(dir.path());
        logger.log(&FixedClock::new(t0), "info", "first line");
        logger.log(
            &FixedClock::new(t0 + chrono::Duration::seconds(5)),
            "warn",
            "second line",
        );
        let content = std::fs::read_to_string(logger.log_path()).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(
            lines,
            vec![
                "2026-12-20T01:02:03.000Z [INFO] first line",
                "2026-12-20T01:02:08.000Z [WARN] second line",
            ]
        );
    }
}
