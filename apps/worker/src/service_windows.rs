//! Windows Service runtime and installation (T0-18 / PoC-02, FR-PLAT-01, FR-PLAT-03,
//! ARCHITECTURE Bab 5.1).
//!
//! Only compiled on Windows (`cfg(windows)`). All SCM-independent logic (control mapping,
//! lifecycle order, data directory, log format) lives in `service.rs` and is unit-tested on
//! every platform; this module only wires it to the Service Control Manager through the
//! `windows-service` crate.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, Error as WindowsServiceError};

use crate::clock::SystemClock;
use crate::daemon::{request_stop, run_daemon_with_log};
use crate::service::{
    find_broad_write_access, map_service_control, service_bin_dir, validate_service_app_dir,
    ServiceControlAction, ServiceControlSignal, ServiceLifecycle, ServiceLogger, ServicePhase,
    ServiceRunConfig, LOCAL_SERVICE_ACCOUNT, LOCAL_SERVICE_SID, SERVICE_DESCRIPTION,
    SERVICE_DISPLAY_NAME, SERVICE_NAME,
};

/// Service exit code reported when the engine daemon fails or the single-instance lock is
/// held. With failure actions enabled on non-crash failures the SCM restarts the service.
const SERVICE_SPECIFIC_FAILURE: u32 = 1;

/// Service data directory is fixed at install time (`service-run --data-dir ...`).
static SERVICE_CONFIG: OnceLock<ServiceRunConfig> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

/// Blocks on the Windows service dispatcher. Must be called from `main` when the SCM
/// starts the process with `service-run`; running it from a console fails closed.
pub fn run_service_dispatcher(config: ServiceRunConfig) -> Result<(), String> {
    SERVICE_CONFIG
        .set(config)
        .map_err(|_| "service configuration already initialized".to_string())?;
    service_dispatcher::start(SERVICE_NAME, ffi_service_main).map_err(|e| {
        if win_error_code(&e) == Some(1063) {
            format!(
                "service-run must be started by the Windows Service Control Manager \
                 (Start-Service / sc start '{SERVICE_NAME}'), not from a console: {e}"
            )
        } else {
            format!("failed to start Windows service dispatcher: {e}")
        }
    })
}

fn service_main(_arguments: Vec<OsString>) {
    let config = SERVICE_CONFIG
        .get()
        .cloned()
        .unwrap_or_else(ServiceRunConfig::default);
    let logger = ServiceLogger::new(&config.data_dir);
    if let Err(err) = run_service(&config, &logger) {
        logger.log(
            &SystemClock,
            "ERROR",
            &format!("service terminated with error: {err}"),
        );
    }
}

fn control_signal(control: &ServiceControl) -> ServiceControlSignal {
    match control {
        ServiceControl::Stop => ServiceControlSignal::Stop,
        ServiceControl::Shutdown => ServiceControlSignal::Shutdown,
        ServiceControl::Interrogate => ServiceControlSignal::Interrogate,
        _ => ServiceControlSignal::Other,
    }
}

fn service_status(phase: ServicePhase, exit_code: ServiceExitCode) -> ServiceStatus {
    let (current_state, controls_accepted, checkpoint, wait_hint) = match phase {
        ServicePhase::StartPending => (
            ServiceState::StartPending,
            ServiceControlAccept::empty(),
            1,
            Duration::from_secs(30),
        ),
        ServicePhase::Running => (
            ServiceState::Running,
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            0,
            Duration::ZERO,
        ),
        ServicePhase::StopPending => (
            ServiceState::StopPending,
            ServiceControlAccept::empty(),
            1,
            Duration::from_secs(30),
        ),
        ServicePhase::Stopped => (
            ServiceState::Stopped,
            ServiceControlAccept::empty(),
            0,
            Duration::ZERO,
        ),
    };
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state,
        controls_accepted,
        exit_code,
        checkpoint,
        wait_hint,
        process_id: None,
    }
}

fn handle_stop_request(
    lifecycle: &Mutex<ServiceLifecycle>,
    status_handle: Option<&ServiceStatusHandle>,
    data_dir: &Path,
    logger: &ServiceLogger,
) {
    let phase = match lifecycle.lock() {
        Ok(mut guard) => match guard.on_stop_request() {
            Ok(phase) => phase,
            Err(err) => {
                logger.log(
                    &SystemClock,
                    "WARN",
                    &format!("stop request ignored: {err}"),
                );
                return;
            }
        },
        Err(_) => return,
    };
    match request_stop(data_dir) {
        Ok(path) => logger.log(
            &SystemClock,
            "INFO",
            &format!(
                "SCM stop/shutdown received; requested clean daemon stop via '{}'",
                path.display()
            ),
        ),
        Err(err) => logger.log(
            &SystemClock,
            "ERROR",
            &format!("failed to request clean daemon stop: {err}"),
        ),
    }
    if let Some(handle) = status_handle {
        if let Err(err) =
            handle.set_service_status(service_status(phase, ServiceExitCode::NO_ERROR))
        {
            logger.log(
                &SystemClock,
                "ERROR",
                &format!("failed to report {} to SCM: {err}", phase.as_str()),
            );
        }
    }
}

fn run_service(config: &ServiceRunConfig, logger: &ServiceLogger) -> Result<(), String> {
    let _ = std::fs::create_dir_all(&config.data_dir);

    let lifecycle = Arc::new(Mutex::new(ServiceLifecycle::new()));
    // The control handler closure is registered before the status handle exists, so the
    // handle is shared through a cell populated right after registration. A control that
    // arrives in that tiny window still requests the clean stop and is acknowledged; the
    // outer flow reports the status transitions.
    let status_cell: Arc<OnceLock<ServiceStatusHandle>> = Arc::new(OnceLock::new());
    let handler_lifecycle = lifecycle.clone();
    let handler_data_dir = config.data_dir.clone();
    let handler_logger = logger.clone();
    let handler_status_cell = status_cell.clone();
    let status_handle = service_control_handler::register(
        SERVICE_NAME,
        move |control_event: ServiceControl| -> ServiceControlHandlerResult {
            match map_service_control(control_signal(&control_event)) {
                ServiceControlAction::RequestCleanStop => {
                    let handle = handler_status_cell.get().copied();
                    handle_stop_request(
                        &handler_lifecycle,
                        handle.as_ref(),
                        &handler_data_dir,
                        &handler_logger,
                    );
                    ServiceControlHandlerResult::NoError
                }
                ServiceControlAction::Interrogate => {
                    if let Some(handle) = handler_status_cell.get() {
                        let phase = handler_lifecycle
                            .lock()
                            .map(|guard| guard.phase())
                            .unwrap_or(ServicePhase::Running);
                        let _ = handle
                            .set_service_status(service_status(phase, ServiceExitCode::NO_ERROR));
                    }
                    ServiceControlHandlerResult::NoError
                }
                ServiceControlAction::NotImplemented => ServiceControlHandlerResult::NotImplemented,
            }
        },
    )
    .map_err(|e| format!("failed to register service control handler: {e}"))?;
    let _ = status_cell.set(status_handle);

    logger.log(
        &SystemClock,
        "INFO",
        &format!(
            "service {} starting (data_dir='{}', db_file='{}', poll_ms={})",
            SERVICE_NAME,
            config.data_dir.display(),
            config.db_file,
            config.poll_ms
        ),
    );
    status_handle
        .set_service_status(service_status(
            ServicePhase::StartPending,
            ServiceExitCode::NO_ERROR,
        ))
        .map_err(|e| format!("failed to report StartPending: {e}"))?;

    {
        let mut guard = lifecycle
            .lock()
            .map_err(|_| "service lifecycle lock poisoned".to_string())?;
        if guard.phase() == ServicePhase::StartPending {
            guard
                .on_start_complete()
                .map_err(|e| format!("invalid service start transition: {e}"))?;
            status_handle
                .set_service_status(service_status(
                    ServicePhase::Running,
                    ServiceExitCode::NO_ERROR,
                ))
                .map_err(|e| format!("failed to report Running: {e}"))?;
            logger.log(
                &SystemClock,
                "INFO",
                "service running; engine daemon loop starting",
            );
        } else {
            // Stop arrived before Running was reported: skip Running and let the daemon
            // consume the already-written stop request immediately.
            status_handle
                .set_service_status(service_status(guard.phase(), ServiceExitCode::NO_ERROR))
                .map_err(|e| format!("failed to report {}: {e}", guard.phase().as_str()))?;
            logger.log(
                &SystemClock,
                "INFO",
                "stop requested before Running; starting daemon loop to consume the stop request",
            );
        }
    }

    let log_sink = |message: &str| logger.log(&SystemClock, "INFO", message);
    let daemon_result =
        run_daemon_with_log(&config.data_dir, &config.db_file, config.poll_ms, &log_sink);

    let exit_code = match &daemon_result {
        Ok(()) => {
            logger.log(&SystemClock, "INFO", "engine daemon stopped cleanly");
            ServiceExitCode::NO_ERROR
        }
        Err(err) => {
            logger.log(
                &SystemClock,
                "ERROR",
                &format!("engine daemon failed: {err}"),
            );
            ServiceExitCode::ServiceSpecific(SERVICE_SPECIFIC_FAILURE)
        }
    };
    let phase = lifecycle
        .lock()
        .map(|mut guard| guard.on_stopped())
        .unwrap_or(ServicePhase::Stopped);
    status_handle
        .set_service_status(service_status(phase, exit_code))
        .map_err(|e| format!("failed to report Stopped: {e}"))?;
    logger.log(&SystemClock, "INFO", "service stopped");
    Ok(())
}

fn win_error_code(err: &WindowsServiceError) -> Option<i32> {
    match err {
        WindowsServiceError::Winapi(io_err) => io_err.raw_os_error(),
        _ => None,
    }
}

fn map_service_error(context: &str, err: WindowsServiceError) -> String {
    if win_error_code(&err) == Some(5) {
        format!(
            "{context}: access denied — service-install/service-uninstall require an elevated \
             (Administrator) PowerShell: {err}"
        )
    } else {
        format!("{context}: {err}")
    }
}

fn grant_local_service_access(dir: &Path, rights: &str) -> Result<(), String> {
    let grant = format!("{LOCAL_SERVICE_SID}:(OI)(CI){rights}");
    let output = std::process::Command::new("icacls")
        .arg(dir)
        .arg("/grant")
        .arg(&grant)
        .arg("/T")
        .arg("/C")
        .arg("/Q")
        .output()
        .map_err(|e| format!("failed to run icacls for '{}': {e}", dir.display()))?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "failed to grant LocalService ({LOCAL_SERVICE_SID}) rights '{rights}' on '{}' \
             (icacls exit {:?}); service-install requires an elevated (Administrator) PowerShell \
             and never falls back to LocalSystem: {}{}",
            dir.display(),
            output.status.code(),
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(())
}

fn run_icacls(target: &Path, args: &[&str]) -> Result<(), String> {
    let output = std::process::Command::new("icacls")
        .arg(target)
        .args(args)
        .output()
        .map_err(|e| format!("failed to run icacls for '{}': {e}", target.display()))?;
    if !output.status.success() {
        return Err(format!(
            "icacls {:?} on '{}' failed (exit {:?}); service-install requires an elevated \
             (Administrator) PowerShell: {}{}",
            args,
            target.display(),
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Replaces the inherited `C:\ProgramData` ACL on the AIGES application directory. Default
/// `C:\ProgramData` inheritance lets BUILTIN\Users add files and folders in every subfolder;
/// the hardened ACL keeps only SYSTEM and Administrators (full control) and LocalService
/// (read/traverse; Modify only on the data directory). SIDs keep it locale-independent.
fn harden_service_dirs(app_dir: &Path, data_dir: &Path) -> Result<(), String> {
    run_icacls(
        app_dir,
        &[
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-19:(OI)(CI)RX",
            "/C",
            "/Q",
        ],
    )?;
    // Drop any explicit ACEs left on the data tree so it inherits only the hardened ACL.
    run_icacls(data_dir, &["/reset", "/T", "/C", "/Q"])?;
    grant_local_service_access(data_dir, "M")
}

/// Reads a directory's allow ACEs as `(sid, rights)` through PowerShell `Get-Acl`, with
/// identities translated to SIDs so the check does not depend on the Windows display language.
fn read_allow_aces(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let literal = dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; (Get-Acl -LiteralPath '{literal}').Access | \
         Where-Object {{ $_.AccessControlType -eq 'Allow' }} | ForEach-Object {{ $r = $_; \
         $sid = try {{ $r.IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value }} \
         catch {{ $r.IdentityReference.Value }}; $sid + '|' + [string]$r.FileSystemRights }}"
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("failed to read ACL of '{}': {e}", dir.display()))?;
    if !output.status.success() {
        return Err(format!(
            "failed to read ACL of '{}' (exit {:?}): {}",
            dir.display(),
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let (sid, rights) = line.trim().split_once('|')?;
            Some((sid.to_string(), rights.to_string()))
        })
        .collect())
}

fn verify_no_broad_write(dir: &Path, deny_any_broad_ace: bool) -> Result<(), String> {
    let entries = read_allow_aces(dir)?;
    if entries.is_empty() {
        return Err(format!(
            "ACL of '{}' returned no allow entries; refusing to continue unverified",
            dir.display()
        ));
    }
    let offending = find_broad_write_access(&entries, deny_any_broad_ace);
    if !offending.is_empty() {
        return Err(format!(
            "'{}' still grants broad principals access ({}); refusing to install",
            dir.display(),
            offending.join(", ")
        ));
    }
    Ok(())
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

/// Recovery actions: restart automatically after a crash (or non-zero exit when
/// `set_failure_actions_on_non_crash_failures` is enabled), with bounded backoff.
fn failure_actions() -> ServiceFailureActions {
    ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86_400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(5),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(30),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(60),
            },
        ]),
    }
}

#[derive(Debug)]
pub struct ServiceInstallOutcome {
    pub service_name: String,
    pub data_dir: PathBuf,
    pub installed_executable: PathBuf,
    pub account: String,
    pub start_type: String,
    pub recovery_actions: Vec<String>,
}

fn verify_installed_service(service: &Service) -> Result<Vec<String>, String> {
    let config = service
        .query_config()
        .map_err(|e| map_service_error("failed to query installed service config", e))?;
    if config.start_type != ServiceStartType::AutoStart {
        return Err(format!(
            "installed start type is {:?}, expected AutoStart",
            config.start_type
        ));
    }
    let account = config
        .account_name
        .as_ref()
        .map(|a| a.to_string_lossy().to_string())
        .unwrap_or_default();
    if !account.eq_ignore_ascii_case(LOCAL_SERVICE_ACCOUNT) {
        return Err(format!(
            "installed account is '{account}', expected '{LOCAL_SERVICE_ACCOUNT}'; \
             LocalSystem or any other account is refused"
        ));
    }
    let command_line = config.executable_path.to_string_lossy().to_string();
    if !command_line.contains("service-run") || !command_line.contains("--data-dir") {
        return Err(format!(
            "installed binary path '{command_line}' does not launch 'service-run --data-dir ...'"
        ));
    }
    let actions = service
        .get_failure_actions()
        .map_err(|e| map_service_error("failed to read recovery actions", e))?;
    let actions = actions.actions.unwrap_or_default();
    if actions.is_empty()
        || actions
            .iter()
            .any(|action| action.action_type != ServiceActionType::Restart)
    {
        return Err("recovery actions are not configured as automatic restart".to_string());
    }
    let on_non_crash = service
        .get_failure_actions_on_non_crash_failures()
        .map_err(|e| map_service_error("failed to read recovery-on-non-crash flag", e))?;
    if !on_non_crash {
        return Err("recovery actions on non-crash failures are not enabled".to_string());
    }
    Ok(actions
        .iter()
        .map(|action| format!("restart after {}s", action.delay.as_secs()))
        .collect())
}

/// Installs the engine as an auto-start Windows Service running as LocalService with
/// recovery actions, after preparing the data directory and copying the binary to a
/// LocalService-readable location. Requires an elevated (Administrator) shell; any failure
/// rolls back and reports instead of falling back to LocalSystem.
pub fn install_service(data_dir: &Path) -> Result<ServiceInstallOutcome, String> {
    let data_dir = std::path::absolute(data_dir).map_err(|e| {
        format!(
            "failed to resolve service data directory '{}': {e}",
            data_dir.display()
        )
    })?;
    let app_dir = validate_service_app_dir(&data_dir)?;
    std::fs::create_dir_all(&data_dir).map_err(|e| {
        format!(
            "failed to create service data directory '{}': {e}",
            data_dir.display()
        )
    })?;
    harden_service_dirs(&app_dir, &data_dir)?;
    verify_no_broad_write(&app_dir, true)?;
    verify_no_broad_write(&data_dir, true)?;

    // Binary goes under Program Files (admin-writable only) so no standard user can plant a
    // DLL beside the service executable.
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let bin_dir = service_bin_dir(program_files.as_deref());
    std::fs::create_dir_all(&bin_dir).map_err(|e| {
        format!(
            "failed to create service bin directory '{}': {e}",
            bin_dir.display()
        )
    })?;
    let source_exe = std::env::current_exe()
        .map_err(|e| format!("failed to resolve current executable: {e}"))?;
    let source_exe = source_exe
        .strip_prefix(r"\\?\")
        .map(Path::to_path_buf)
        .unwrap_or(source_exe);
    let installed_exe = bin_dir.join("aiges-worker.exe");
    if !paths_equal(&source_exe, &installed_exe) {
        std::fs::copy(&source_exe, &installed_exe).map_err(|e| {
            format!(
                "failed to copy service binary '{}' to '{}': {e} (if the service is already \
                 installed, run service-uninstall first)",
                source_exe.display(),
                installed_exe.display()
            )
        })?;
    }
    grant_local_service_access(&bin_dir, "RX")?;
    verify_no_broad_write(&bin_dir, false)?;

    let service_info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(SERVICE_DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: installed_exe.clone(),
        launch_arguments: vec![
            OsString::from("service-run"),
            OsString::from("--data-dir"),
            data_dir.as_os_str().to_os_string(),
        ],
        dependencies: vec![],
        account_name: Some(OsString::from(LOCAL_SERVICE_ACCOUNT)),
        account_password: None,
    };

    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| map_service_error("failed to open Service Control Manager", e))?;
    let service = match manager.create_service(
        &service_info,
        ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_CONFIG | ServiceAccess::START,
    ) {
        Ok(service) => service,
        Err(err) if win_error_code(&err) == Some(1073) => {
            return Err(format!(
                "service '{SERVICE_NAME}' already exists; run service-uninstall first: {err}"
            ));
        }
        Err(err) => {
            return Err(map_service_error(
                "failed to create service (LocalService account is required; no LocalSystem \
                 fallback)",
                err,
            ));
        }
    };

    let configure = (|| -> Result<Vec<String>, String> {
        service
            .set_description(SERVICE_DESCRIPTION)
            .map_err(|e| map_service_error("failed to set service description", e))?;
        service
            .update_failure_actions(failure_actions())
            .map_err(|e| map_service_error("failed to configure recovery actions", e))?;
        service
            .set_failure_actions_on_non_crash_failures(true)
            .map_err(|e| map_service_error("failed to enable recovery on non-crash failures", e))?;
        verify_installed_service(&service)
    })();
    let recovery_actions = match configure {
        Ok(actions) => actions,
        Err(err) => {
            let _ = service.delete();
            return Err(format!(
                "service installation failed and was rolled back: {err}"
            ));
        }
    };

    Ok(ServiceInstallOutcome {
        service_name: SERVICE_NAME.to_string(),
        data_dir,
        installed_executable: installed_exe,
        account: LOCAL_SERVICE_ACCOUNT.to_string(),
        start_type: "AUTO_START".to_string(),
        recovery_actions,
    })
}

#[derive(Debug)]
pub struct ServiceUninstallOutcome {
    pub service_name: String,
    pub uninstalled: bool,
    pub stopped_first: bool,
    pub note: String,
}

/// Stops (if running) and removes the service from the SCM. Data directory and database are
/// left untouched. Requires an elevated (Administrator) shell.
pub fn uninstall_service() -> Result<ServiceUninstallOutcome, String> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| map_service_error("failed to open Service Control Manager", e))?;
    let service = match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE,
    ) {
        Ok(service) => service,
        Err(err) if win_error_code(&err) == Some(1060) => {
            return Ok(ServiceUninstallOutcome {
                service_name: SERVICE_NAME.to_string(),
                uninstalled: false,
                stopped_first: false,
                note: "service is not installed; nothing to remove".to_string(),
            });
        }
        Err(err) => return Err(map_service_error("failed to open service", err)),
    };

    let mut stopped_first = false;
    let mut stop_sent = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = service
            .query_status()
            .map_err(|e| map_service_error("failed to query service status", e))?;
        match status.current_state {
            ServiceState::Stopped => break,
            ServiceState::StartPending
            | ServiceState::StopPending
            | ServiceState::ContinuePending
            | ServiceState::PausePending => {}
            _ => {
                if !stop_sent {
                    match service.stop() {
                        Ok(_) => {
                            stop_sent = true;
                            stopped_first = true;
                        }
                        // Start/stop still in progress; retry on the next poll.
                        Err(err) if win_error_code(&err) == Some(1061) => {}
                        Err(err) => return Err(map_service_error("failed to stop service", err)),
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "service did not stop within 30 seconds (state {:?}); not deleting",
                status.current_state
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    service
        .delete()
        .map_err(|e| map_service_error("failed to delete service", e))?;
    drop(service);

    let delete_deadline = Instant::now() + Duration::from_secs(10);
    let note = loop {
        match manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
            Err(err) if win_error_code(&err) == Some(1060) => {
                break "service removed from the Service Control Manager".to_string();
            }
            _ => {
                if Instant::now() >= delete_deadline {
                    break "service is marked for deletion; it will disappear once all open \
                            handles are closed or the system restarts"
                        .to_string();
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    };

    Ok(ServiceUninstallOutcome {
        service_name: SERVICE_NAME.to_string(),
        uninstalled: true,
        stopped_first,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scm_controls_map_to_shared_signals() {
        assert_eq!(
            control_signal(&ServiceControl::Stop),
            ServiceControlSignal::Stop
        );
        assert_eq!(
            control_signal(&ServiceControl::Shutdown),
            ServiceControlSignal::Shutdown
        );
        assert_eq!(
            control_signal(&ServiceControl::Interrogate),
            ServiceControlSignal::Interrogate
        );
        assert_eq!(
            control_signal(&ServiceControl::Pause),
            ServiceControlSignal::Other
        );
    }

    #[test]
    fn service_status_reports_expected_state_and_accepted_controls() {
        let running = service_status(ServicePhase::Running, ServiceExitCode::NO_ERROR);
        assert_eq!(running.current_state, ServiceState::Running);
        assert!(running
            .controls_accepted
            .contains(ServiceControlAccept::STOP));
        assert!(running
            .controls_accepted
            .contains(ServiceControlAccept::SHUTDOWN));

        let pending = service_status(ServicePhase::StartPending, ServiceExitCode::NO_ERROR);
        assert_eq!(pending.current_state, ServiceState::StartPending);
        assert!(pending.controls_accepted.is_empty());

        let stopping = service_status(ServicePhase::StopPending, ServiceExitCode::NO_ERROR);
        assert_eq!(stopping.current_state, ServiceState::StopPending);
        assert!(stopping.controls_accepted.is_empty());

        let stopped = service_status(
            ServicePhase::Stopped,
            ServiceExitCode::ServiceSpecific(SERVICE_SPECIFIC_FAILURE),
        );
        assert_eq!(stopped.current_state, ServiceState::Stopped);
        assert_eq!(
            stopped.exit_code,
            ServiceExitCode::ServiceSpecific(SERVICE_SPECIFIC_FAILURE)
        );
    }

    #[test]
    fn failure_actions_restart_automatically_with_bounded_backoff() {
        let actions = failure_actions();
        assert_eq!(
            actions.reset_period,
            ServiceFailureResetPeriod::After(Duration::from_secs(86_400))
        );
        let list = actions.actions.expect("actions configured");
        assert_eq!(list.len(), 3);
        assert!(list
            .iter()
            .all(|action| action.action_type == ServiceActionType::Restart));
        let delays: Vec<u64> = list.iter().map(|action| action.delay.as_secs()).collect();
        assert_eq!(delays, vec![5, 30, 60]);
    }

    #[test]
    fn service_account_is_local_service_not_local_system() {
        assert_eq!(LOCAL_SERVICE_ACCOUNT, r"NT AUTHORITY\LocalService");
        assert!(!LOCAL_SERVICE_ACCOUNT.to_lowercase().contains("system"));
        assert_eq!(LOCAL_SERVICE_SID, "*S-1-5-19");
    }
}
