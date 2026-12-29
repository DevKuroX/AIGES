//! Cleanup helper for the Exness demo order probe (`P21-01-A3`).
//!
//! The probe calls [`cleanup_opened_positions`] in a `finally`-style phase after its steps. A
//! cleanup is reported successful only after **two consecutive snapshots** (at least 5 seconds
//! apart, total budget 60 seconds) show no open position outside the baseline snapshot. This
//! handles a position that appears late after an `Unknown` opening outcome. Remaining positions,
//! snapshot failures, or an unconfirmed budget make cleanup fail closed; the probe then prints a
//! clear `POSISI MASIH TERBUKA` line and exits with code [`CLEANUP_FAILURE_EXIT_CODE`] (3).
//!
//! The cleanup uses only [`ExecutionAdapter::snapshot`], [`ExecutionAdapter::close_position`],
//! and [`ExecutionAdapter::operation_status`]; it cannot open a position.

use std::collections::HashSet;
use std::fmt;
use std::time::{Duration, Instant};

use crate::{ExecutionAdapter, MutationOutcome, OperationState};

/// Exit code used by the probe when cleanup cannot prove that no new position remains open.
pub const CLEANUP_FAILURE_EXIT_CODE: i32 = 3;
/// Minimum distance between the two consecutive clean snapshots required by cleanup.
pub const CLEANUP_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// Total cleanup budget before failing closed.
pub const CLEANUP_MAX_TOTAL: Duration = Duration::from_secs(60);
/// Number of consecutive clean snapshots required to declare cleanup complete.
pub const CLEANUP_STABLE_READINGS: usize = 2;

#[derive(Debug, Clone)]
struct CleanupOptions {
    poll_interval: Duration,
    max_total: Duration,
    stable_readings: usize,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        Self {
            poll_interval: CLEANUP_POLL_INTERVAL,
            max_total: CLEANUP_MAX_TOTAL,
            stable_readings: CLEANUP_STABLE_READINGS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupError {
    PositionsRemaining { positions: Vec<String> },
    SnapshotFailed { last_error: String },
    Unconfirmed { reason: String },
}

impl fmt::Display for CleanupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PositionsRemaining { positions } => write!(
                f,
                "posisi baru masih terbuka setelah batas waktu pembersihan: {}",
                positions.join(", ")
            ),
            Self::SnapshotFailed { last_error } => {
                write!(f, "snapshot gagal saat pembersihan: {last_error}")
            }
            Self::Unconfirmed { reason } => {
                write!(f, "pembersihan tidak terkonfirmasi: {reason}")
            }
        }
    }
}

impl std::error::Error for CleanupError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupReport {
    pub closed_positions: Vec<String>,
    pub notes: Vec<String>,
    pub readings: usize,
}

/// Maps a cleanup result to the probe exit code and optional `POSISI MASIH TERBUKA` line.
pub fn cleanup_exit_status(result: &Result<CleanupReport, CleanupError>) -> (i32, Option<String>) {
    match result {
        Ok(_) => (0, None),
        Err(err) => (
            CLEANUP_FAILURE_EXIT_CODE,
            Some(format!("POSISI MASIH TERBUKA: {err}")),
        ),
    }
}

/// Closes every open position not present in `baseline_ids`, using the production cleanup
/// timing (5 s between snapshots, two consecutive clean snapshots, 60 s total budget).
pub fn cleanup_opened_positions<A: ExecutionAdapter + ?Sized>(
    adapter: &A,
    baseline_ids: &HashSet<String>,
    run_id: &str,
) -> Result<CleanupReport, CleanupError> {
    cleanup_with_options(adapter, baseline_ids, run_id, &CleanupOptions::default())
}

fn cleanup_with_options<A: ExecutionAdapter + ?Sized>(
    adapter: &A,
    baseline_ids: &HashSet<String>,
    run_id: &str,
    options: &CleanupOptions,
) -> Result<CleanupReport, CleanupError> {
    let deadline = Instant::now() + options.max_total;
    let mut closed_positions = Vec::new();
    let mut notes = Vec::new();
    let mut close_counter = 0usize;
    let mut stable_clean = 0usize;
    let mut readings = 0usize;
    let mut last_snapshot_error: Option<String> = None;
    let mut last_new_positions: Vec<String> = Vec::new();

    loop {
        readings += 1;
        match adapter.snapshot() {
            Ok(snapshot) => {
                last_snapshot_error.take();
                let new_positions: Vec<String> = snapshot
                    .positions
                    .iter()
                    .filter(|p| {
                        p.state == crate::PositionState::Open
                            && !baseline_ids.contains(&p.position_id)
                    })
                    .map(|p| p.position_id.clone())
                    .collect();
                last_new_positions = new_positions.clone();
                if new_positions.is_empty() {
                    stable_clean += 1;
                    notes.push(format!(
                        "pembacaan {readings}: tidak ada posisi baru (bersih {stable_clean}/{})",
                        options.stable_readings
                    ));
                    if stable_clean >= options.stable_readings {
                        return Ok(CleanupReport {
                            closed_positions,
                            notes,
                            readings,
                        });
                    }
                } else {
                    stable_clean = 0;
                    for position_id in new_positions {
                        let key = format!("{run_id}-cleanup-{close_counter}");
                        close_counter += 1;
                        match adapter.close_position(&position_id, None, &key) {
                            Ok(MutationOutcome::Accepted { operation_id, .. }) => {
                                let status = await_close(adapter, &operation_id, deadline);
                                notes.push(format!(
                                    "posisi {position_id} close Accepted operation_id={operation_id} status={status}"
                                ));
                                if !closed_positions.contains(&position_id) {
                                    closed_positions.push(position_id);
                                }
                            }
                            Ok(other) => notes.push(format!(
                                "posisi {position_id} close outcome {}",
                                describe_outcome(&other)
                            )),
                            Err(err) => {
                                notes.push(format!("posisi {position_id} close error: {err}"))
                            }
                        }
                    }
                }
            }
            Err(err) => {
                let message = err.to_string();
                last_snapshot_error = Some(message.clone());
                last_new_positions.clear();
                stable_clean = 0;
                notes.push(format!("pembacaan {readings}: snapshot gagal: {message}"));
            }
        }

        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let sleep_for = options
            .poll_interval
            .min(deadline.saturating_duration_since(now));
        if !sleep_for.is_zero() {
            std::thread::sleep(sleep_for);
        }
        if Instant::now() >= deadline {
            break;
        }
    }

    if let Some(last_error) = last_snapshot_error {
        return Err(CleanupError::SnapshotFailed { last_error });
    }
    if !last_new_positions.is_empty() {
        return Err(CleanupError::PositionsRemaining {
            positions: last_new_positions,
        });
    }
    Err(CleanupError::Unconfirmed {
        reason: format!("hanya {stable_clean} pembacaan bersih berturut-turut sebelum batas waktu"),
    })
}

fn await_close<A: ExecutionAdapter + ?Sized>(
    adapter: &A,
    operation_id: &str,
    deadline: Instant,
) -> String {
    loop {
        match adapter.operation_status(operation_id) {
            Ok(status) => {
                if status.status != OperationState::Pending {
                    return format!("{:?}", status.status);
                }
            }
            Err(err) => return format!("status_error({err})"),
        }
        let now = Instant::now();
        if now >= deadline {
            return "pending_at_deadline".to_string();
        }
        let sleep_for = Duration::from_millis(100).min(deadline.saturating_duration_since(now));
        if !sleep_for.is_zero() {
            std::thread::sleep(sleep_for);
        }
        if Instant::now() >= deadline {
            return "pending_at_deadline".to_string();
        }
    }
}

fn describe_outcome(outcome: &MutationOutcome) -> String {
    match outcome {
        MutationOutcome::Accepted {
            operation_id,
            client_request_id,
        } => {
            format!("Accepted(operation_id={operation_id}, client_request_id={client_request_id})")
        }
        MutationOutcome::Rejected { code, message } => {
            format!("Rejected(code={code}, message={message})")
        }
        MutationOutcome::Unknown { reason } => format!("Unknown(reason={reason})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exness::ExnessExecutionAdapter;
    use crate::test_support::{
        access_point_json, account_json, test_credentials, MockAction, MockServer, RecordedRequest,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn position_json(position_id: &str) -> String {
        format!(
            r#"{{"orders":[],"positions":[{{"position_id":"{position_id}","direction":"buy","instrument":"EURUSD","state":"open","create_time":"2026-05-11T10:00:00Z","volume":"0.01"}}],"account_state":{{"balance":"1000","equity":"1000","used_margin":"0"}}}}"#
        )
    }

    fn empty_snapshot_json() -> String {
        r#"{"orders":[],"positions":[],"account_state":{"balance":"1000","equity":"1000","used_margin":"0"}}"#.to_string()
    }

    fn route_common(req: &RecordedRequest, base_url: &str) -> Option<MockAction> {
        if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
            return Some(MockAction::json(200, access_point_json(base_url)));
        }
        if req.method == "GET" && req.target.ends_with("/account") {
            return Some(MockAction::json(200, account_json(Some(true))));
        }
        None
    }

    fn ack_for(req: &RecordedRequest, operation_id: &str) -> MockAction {
        let key = req
            .header("exn-idempotency-key")
            .unwrap_or("cleanup-key")
            .to_string();
        MockAction::json(
            202,
            format!(
                r#"{{"status":"accepted","operation_id":"{operation_id}","client_request_id":"{key}"}}"#
            ),
        )
    }

    fn adapter_for(server: &MockServer) -> ExnessExecutionAdapter {
        ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
            "acc-demo",
            test_credentials(&server.base_url),
            &server.cert_pem,
            Duration::from_secs(2),
        )
        .expect("adapter")
    }

    fn test_options() -> CleanupOptions {
        CleanupOptions {
            poll_interval: Duration::from_millis(20),
            max_total: Duration::from_secs(3),
            stable_readings: 2,
        }
    }

    #[test]
    fn production_cleanup_defaults_meet_policy() {
        let options = CleanupOptions::default();
        assert_eq!(CLEANUP_POLL_INTERVAL, Duration::from_secs(5));
        assert_eq!(CLEANUP_MAX_TOTAL, Duration::from_secs(60));
        assert_eq!(CLEANUP_STABLE_READINGS, 2);
        assert_eq!(options.poll_interval, Duration::from_secs(5));
        assert_eq!(options.max_total, Duration::from_secs(60));
        assert_eq!(options.stable_readings, 2);
        assert_eq!(CLEANUP_FAILURE_EXIT_CODE, 3);
    }

    #[test]
    fn delayed_position_appearing_after_unknown_is_closed_before_success() {
        let snapshot_count = Arc::new(AtomicUsize::new(0));
        let delete_count = Arc::new(AtomicUsize::new(0));
        let snapshot_counter = snapshot_count.clone();
        let delete_counter = delete_count.clone();
        let server = MockServer::start(move |req, base| {
            if let Some(action) = route_common(req, base) {
                return action;
            }
            if req.method == "GET" && req.target.ends_with("/snapshot") {
                let n = snapshot_counter.fetch_add(1, Ordering::SeqCst);
                // First cleanup reading looks empty (position filled late); second shows it.
                if n == 1 {
                    return MockAction::json(200, position_json("555"));
                }
                return MockAction::json(200, empty_snapshot_json());
            }
            if req.method == "DELETE" && req.target.ends_with("/positions/555") {
                delete_counter.fetch_add(1, Ordering::SeqCst);
                return ack_for(req, "900");
            }
            if req.method == "GET" && req.target.ends_with("/operations/900") {
                return MockAction::json(
                    200,
                    r#"{"operation_id":"900","status":"confirmed","created_at":"2026-05-11T10:00:00Z","updated_at":"2026-05-11T10:00:01Z"}"#,
                );
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"NOT_FOUND"}"#)
        });
        let adapter = adapter_for(&server);
        let baseline = HashSet::new();
        let report = cleanup_with_options(&adapter, &baseline, "testrun", &test_options())
            .expect("cleanup should close delayed position and confirm two clean readings");
        assert_eq!(report.closed_positions, vec!["555".to_string()]);
        assert_eq!(delete_count.load(Ordering::SeqCst), 1);
        assert!(snapshot_count.load(Ordering::SeqCst) >= 4);
        assert_eq!(cleanup_exit_status(&Ok(report.clone())), (0, None));
    }

    #[test]
    fn remaining_position_fails_cleanup_with_exit_3_and_clear_line() {
        let server = MockServer::start(move |req, base| {
            if let Some(action) = route_common(req, base) {
                return action;
            }
            if req.method == "GET" && req.target.ends_with("/snapshot") {
                return MockAction::json(200, position_json("555"));
            }
            if req.method == "DELETE" && req.target.ends_with("/positions/555") {
                return ack_for(req, "900");
            }
            if req.method == "GET" && req.target.ends_with("/operations/900") {
                return MockAction::json(
                    200,
                    r#"{"operation_id":"900","status":"confirmed","created_at":"2026-05-11T10:00:00Z","updated_at":"2026-05-11T10:00:01Z"}"#,
                );
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"NOT_FOUND"}"#)
        });
        let adapter = adapter_for(&server);
        let mut options = test_options();
        options.max_total = Duration::from_millis(120);
        let result = cleanup_with_options(&adapter, &HashSet::new(), "testrun", &options);
        let err = result.expect_err("position never closes must fail cleanup");
        assert!(matches!(
            &err,
            CleanupError::PositionsRemaining { positions } if positions == &vec!["555".to_string()]
        ));
        let (code, line) = cleanup_exit_status(&Err(err));
        assert_eq!(code, 3);
        let line = line.expect("failure line");
        assert!(line.starts_with("POSISI MASIH TERBUKA:"));
        assert!(line.contains("555"));
    }

    #[test]
    fn snapshot_failure_fails_cleanup_with_exit_3() {
        let server = MockServer::start(move |req, base| {
            if let Some(action) = route_common(req, base) {
                return action;
            }
            if req.method == "GET" && req.target.ends_with("/snapshot") {
                return MockAction::json(400, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#);
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"NOT_FOUND"}"#)
        });
        let adapter = adapter_for(&server);
        let mut options = test_options();
        options.max_total = Duration::from_millis(80);
        let result = cleanup_with_options(&adapter, &HashSet::new(), "testrun", &options);
        let err = result.expect_err("snapshot failure must fail cleanup");
        assert!(matches!(err, CleanupError::SnapshotFailed { .. }));
        let (code, line) = cleanup_exit_status(&Err(err));
        assert_eq!(code, 3);
        assert!(line
            .expect("failure line")
            .starts_with("POSISI MASIH TERBUKA:"));
    }

    #[test]
    fn no_new_positions_needs_two_clean_readings() {
        let snapshot_count = Arc::new(AtomicUsize::new(0));
        let counter = snapshot_count.clone();
        let server = MockServer::start(move |req, base| {
            if let Some(action) = route_common(req, base) {
                return action;
            }
            if req.method == "GET" && req.target.ends_with("/snapshot") {
                counter.fetch_add(1, Ordering::SeqCst);
                return MockAction::json(200, empty_snapshot_json());
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"NOT_FOUND"}"#)
        });
        let adapter = adapter_for(&server);
        let report = cleanup_with_options(&adapter, &HashSet::new(), "testrun", &test_options())
            .expect("two clean readings");
        assert!(report.closed_positions.is_empty());
        assert_eq!(report.readings, 2);
        assert_eq!(snapshot_count.load(Ordering::SeqCst), 2);
    }
}
