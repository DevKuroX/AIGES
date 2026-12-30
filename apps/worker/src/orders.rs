//! Engine-host order sender, crash recovery, reconciliation, position closing, and
//! human resolution of `UNKNOWN` states (`P21-02`, `P21-02-FIX` / `P2-E1`).
//!
//! Mandatory execution order for [`submit_manual_order`]:
//! 1. Atomically consume the single-use token and transition `PROPOSED -> AUTHORIZED`.
//! 2. Read broker snapshot to capture pre-existing `position_id` baseline (`P21-02-A3`).
//!    Snapshot failure rejects the order (`REJECTED`) before any broker mutation.
//! 3. Re-check pre-send gates (`P15-01-A5`, `P15-01-A6`, `P21-02-A2`), derive idempotency key
//!    from `order_id`, write `order_submissions` (including `baseline_position_ids`), and commit
//!    `AUTHORIZED -> SUBMITTED` **before** calling the broker adapter.
//! 4. Invoke `ExecutionAdapter::open_position` **exactly once** (no automatic retries).
//! 5. Record every coupled broker outcome inside **one** `BEGIN IMMEDIATE` transaction (`P21-02-A1`):
//!    - `Accepted` -> `OPERATION_ACCEPTED` + `SUBMITTED -> ACKNOWLEDGED`.
//!    - `Confirmed` -> verify snapshot (excluding baseline & OTHER orders' claims; never
//!      filtered on broker `create_time` vs VPS `submitted_at`, `P21-02-A5`). Matching SL ->
//!      `SNAPSHOT_VERIFIED` + `FILLED` (`Protected`). Missing SL -> kill switch ON +
//!      `PROTECTION_ALARM` (linked `kill_switch_event_seq`) + `FILLED` (`Unprotected`) all in
//!      one transaction (`FR-RISK-21`).
//!    - `Rejected` -> `REJECTED`.
//!    - `Unknown`, timeout, or unexpected transport error -> `UNKNOWN` (blocks the account).
//!
//! No DB write failure after step 4 ever triggers a resend.
//! Pending entry order cancellation (`FR-RISK-11`) is not applicable in this batch because
//! only market orders are supported.
//!
//! Known Exness API limitation: `GET /operations/{id}` does not include `position_id`, so
//! snapshot reconciliation matches on position attributes (new `position_id` absent from
//! pre-send baseline and other orders' claims, symbol, side, volume, and stop loss). Clock skew
//! between broker `create_time` and VPS `submitted_at` is logged only as a diagnostic note and
//! never prevents matching (`P21-02-A5`).

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use aiges_domain::{
    derive_close_idempotency_key, derive_order_idempotency_key, validate_human_resolution_actor,
    validate_non_empty_text, Clock, Decimal, DispatchKind, DomainError, DomainResult,
    KillSwitchScope, NewOrderRequest, OrderBrokerUpdateKind, OrderDirection, OrderEventKind,
    OrderLifecycleState, PositionCloseRequest, PositionCloseState, ProtectionStatus,
    ResolveUnknownCloseByUserRequest, ResolveUnknownOrderByUserRequest, UserUnknownCloseChoice,
    UserUnknownOrderChoice, DEFAULT_DISPATCH_MAX_DURATION_SECS, DISPATCH_LOCAL_MARGIN_SECS,
    DISPATCH_MUTATION_HTTP_TIMEOUT_SECS, DISPATCH_READ_HTTP_TIMEOUT_SECS,
    MAX_USER_RESOLUTION_SNAPSHOT_AGE_SECS, REASON_AUTHORIZATION_MISMATCH,
    REASON_BROKER_OUTCOME_UNKNOWN, REASON_BROKER_REJECTED, REASON_CLOSE_CONFIRMED,
    REASON_CLOSE_REJECTED, REASON_CLOSE_UNKNOWN, REASON_CLOSE_VOLUME_EXCEEDS_POSITION,
    REASON_DISPATCH_PREEMPTED, REASON_KILL_SWITCH_ACTIVE, REASON_MIN_ELAPSED_NOT_MET,
    REASON_OPERATION_POLL_TIMEOUT, REASON_PERIODIC_ABANDONED_TO_UNKNOWN,
    REASON_PERIODIC_CLOSE_ABANDONED_TO_UNKNOWN, REASON_POSITION_NOT_FOUND_IN_SNAPSHOT,
    REASON_PRE_SEND_SNAPSHOT_FAILED, REASON_REAL_ACCOUNT_REJECTED,
    REASON_RECONCILE_AMBIGUOUS_MATCHES, REASON_RECONCILE_CLOSE_AMBIGUOUS,
    REASON_RECONCILE_CLOSE_POSITION_GONE, REASON_RECONCILE_CLOSE_VOLUME_REDUCED,
    REASON_RECONCILE_FILLED, REASON_RECONCILE_REJECTED, REASON_RECONCILE_UNPROTECTED_NO_OP_ID,
    REASON_RECONCILE_ZERO_MATCHES, REASON_SNAPSHOT_CONTRADICTS_CHOICE, REASON_STALE_SNAPSHOT,
    REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN, REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
    REASON_UNPROTECTED_POSITION_MISSING_SL, REASON_USER_RESOLVED_CLOSED,
    REASON_USER_RESOLVED_FILLED, REASON_USER_RESOLVED_NOT_CLOSED, REASON_USER_RESOLVED_NOT_FILLED,
};
use aiges_execution::{
    ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest, OperationState,
    OrderState, OrderType, PositionSnapshot, PositionState, Side, TradingSnapshot,
};
use aiges_storage::{
    IssuedAuthorizationToken, PositionCloseGateOutcome, SqliteMarketStore, SubmissionGateOutcome,
};
use chrono::{DateTime, Utc};

/// Polling configuration for order/close submission and reconciliation.
#[derive(Debug, Clone, Copy)]
pub struct SubmitOrderConfig {
    pub poll_interval: Duration,
    pub max_polls: usize,
}

impl SubmitOrderConfig {
    pub fn new(poll_interval: Duration, max_polls: usize) -> Self {
        Self {
            poll_interval,
            max_polls,
        }
    }
}

/// Truthful result returned by [`submit_manual_order`] or [`submit_manual_order_with_hook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderSubmissionOutcome {
    RejectedBeforeSend {
        order_id: String,
        reason_code: String,
        reason_detail: String,
    },
    Rejected {
        order_id: String,
        reason_code: String,
        reason_detail: String,
    },
    Filled {
        order_id: String,
        broker_position_id: String,
        protection: ProtectionStatus,
    },
    Unknown {
        order_id: String,
        reason_code: String,
        reason_detail: String,
    },
}

/// Result for one order or close request processed by [`recover_and_reconcile_orders`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationEntry {
    pub order_id: String,
    pub final_state: OrderLifecycleState,
    pub close_state: Option<PositionCloseState>,
    pub protection: Option<ProtectionStatus>,
    pub reason_code: String,
    pub detail: String,
}

/// Result returned by [`close_manual_position`] or [`close_manual_position_with_hook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PositionCloseOutcome {
    RejectedBeforeSend {
        close_id: String,
        reason_code: String,
        reason_detail: String,
    },
    Closed {
        close_id: String,
        operation_id: Option<String>,
    },
    Rejected {
        close_id: String,
        reason_code: String,
        reason_detail: String,
    },
    Unknown {
        close_id: String,
        reason_code: String,
        reason_detail: String,
    },
}

/// Unified human resolution request for either an `UNKNOWN` open order or `UNKNOWN` close (`P21-02-A4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveUnknownByUserRequest {
    Order(ResolveUnknownOrderByUserRequest),
    Close(ResolveUnknownCloseByUserRequest),
}

/// Unified outcome of [`resolve_unknown_by_user`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserResolutionOutcome {
    OrderFilled {
        order_id: String,
        broker_position_id: String,
        protection: ProtectionStatus,
    },
    OrderRejected {
        order_id: String,
    },
    CloseClosed {
        close_id: String,
    },
    CloseRejected {
        close_id: String,
    },
}

/// Result returned by [`reconcile_account_orders_periodically`] (`P15-02-A1`/`A2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodicOrderReconciliation {
    pub entries: Vec<ReconciliationEntry>,
    pub in_flight_order_ids: Vec<String>,
    pub in_flight_close_ids: Vec<String>,
}

/// Computes the real local-clock upper bound duration of one dispatcher call from actual HTTP
/// mutation/read timeouts, poll configuration, and local processing margin (`P15-02-A1`/`A2`).
pub fn dispatcher_max_duration_secs(poll_cfg: SubmitOrderConfig) -> i64 {
    let attempts = i64::try_from(poll_cfg.max_polls.max(1)).unwrap_or(1);
    let poll_sleep_ms = poll_cfg
        .poll_interval
        .as_millis()
        .saturating_mul(u128::try_from(attempts.saturating_sub(1)).unwrap_or(0));
    let poll_sleep_secs = i64::try_from(poll_sleep_ms.div_ceil(1000)).unwrap_or(i64::MAX / 4);
    DISPATCH_MUTATION_HTTP_TIMEOUT_SECS
        .saturating_add(attempts.saturating_mul(DISPATCH_READ_HTTP_TIMEOUT_SECS))
        .saturating_add(poll_sleep_secs)
        .saturating_add(DISPATCH_READ_HTTP_TIMEOUT_SECS)
        .saturating_add(DISPATCH_LOCAL_MARGIN_SECS)
}

fn dispatch_lock_path(db_path: &Path, kind: DispatchKind, dispatch_id: &str) -> PathBuf {
    let dir = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(".aiges-dispatch-locks");
    let stem = match kind {
        DispatchKind::Order => derive_order_idempotency_key(dispatch_id),
        DispatchKind::Close => derive_close_idempotency_key(dispatch_id),
    };
    dir.join(format!("{stem}.lock"))
}

struct DispatchLeaseGuard {
    file: Option<File>,
    path: Option<PathBuf>,
}

impl DispatchLeaseGuard {
    fn acquire(
        db_path: Option<&Path>,
        kind: DispatchKind,
        dispatch_id: &str,
    ) -> DomainResult<Self> {
        let Some(db_path) = db_path else {
            return Ok(Self {
                file: None,
                path: None,
            });
        };
        let lock_path = dispatch_lock_path(db_path, kind, dispatch_id);
        if let Some(parent) = lock_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                DomainError::StorageError(format!(
                    "create dispatch lock dir '{}': {e}",
                    parent.display()
                ))
            })?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| {
                DomainError::StorageError(format!(
                    "open dispatch lock '{}': {e}",
                    lock_path.display()
                ))
            })?;
        file.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => DomainError::ValidationError(format!(
                "dispatch lock already held for {} '{dispatch_id}'",
                kind.as_str()
            )),
            fs::TryLockError::Error(io) => DomainError::StorageError(format!(
                "acquire dispatch lock '{}': {io}",
                lock_path.display()
            )),
        })?;
        Ok(Self {
            file: Some(file),
            path: Some(lock_path),
        })
    }

    fn has_os_lock(&self) -> bool {
        self.file.is_some()
    }
}

impl Drop for DispatchLeaseGuard {
    fn drop(&mut self) {
        self.file.take();
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn is_dispatch_lease_lock_held(db_path: &Path, kind: DispatchKind, dispatch_id: &str) -> bool {
    let lock_path = dispatch_lock_path(db_path, kind, dispatch_id);
    let file = match OpenOptions::new().read(true).write(true).open(&lock_path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        // Fail conservative: unreadable lock does not prove abandonment.
        Err(_) => return true,
    };
    matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
}

fn is_pid_alive_fallback(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        let stat_path = format!("/proc/{pid}/stat");
        match fs::read_to_string(stat_path) {
            Ok(content) => {
                if let Some(after_paren) = content.rfind(')') {
                    let state = content[after_paren + 1..].trim_start().chars().next();
                    !matches!(state, Some('Z' | 'X' | 'x'))
                } else {
                    true
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => true,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        true
    }
}

#[allow(clippy::too_many_arguments)]
fn is_dispatch_abandoned(
    store: &SqliteMarketStore,
    db_path: Option<&Path>,
    account_id: &str,
    kind: DispatchKind,
    dispatch_id: &str,
    current_engine_run_id: &str,
    fallback_started_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> DomainResult<bool> {
    if let Some(lease) = store.latest_dispatch_lease(account_id, kind, dispatch_id)? {
        if now >= lease.expires_at {
            return Ok(true);
        }
        if lease.has_os_lock {
            if let Some(path) = db_path {
                return Ok(!is_dispatch_lease_lock_held(path, kind, dispatch_id));
            }
        }
        if !is_pid_alive_fallback(lease.owner_pid) {
            return Ok(true);
        }
        if let Some(ref run_id) = lease.engine_run_id {
            if run_id != current_engine_run_id {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    // Pre-v20/legacy row without dispatch_leases record: only treat as abandoned once
    // local clock passes conservative upper bound.
    Ok(match fallback_started_at {
        Some(ts) => now >= ts + chrono::Duration::seconds(DEFAULT_DISPATCH_MAX_DURATION_SECS),
        None => true,
    })
}

fn read_truthful_order_outcome(
    store: &SqliteMarketStore,
    order_id: &str,
    fallback_reason_code: &str,
    fallback_detail: &str,
) -> OrderSubmissionOutcome {
    match store.current_order_state(order_id) {
        Ok(Some(OrderLifecycleState::Filled)) => {
            if let Ok(Some((broker_position_id, protection))) =
                store.latest_order_fill_info(order_id)
            {
                OrderSubmissionOutcome::Filled {
                    order_id: order_id.to_string(),
                    broker_position_id,
                    protection,
                }
            } else {
                OrderSubmissionOutcome::Unknown {
                    order_id: order_id.to_string(),
                    reason_code: REASON_DISPATCH_PREEMPTED.to_string(),
                    reason_detail: format!(
                        "order FILLED by concurrent reconciler; position_id lookup pending ({fallback_detail})"
                    ),
                }
            }
        }
        Ok(Some(OrderLifecycleState::Rejected)) => {
            let (rc, rd) = store
                .latest_order_event(order_id)
                .ok()
                .flatten()
                .map(|ev| (ev.reason_code, ev.reason_detail))
                .unwrap_or_else(|| {
                    (
                        fallback_reason_code.to_string(),
                        fallback_detail.to_string(),
                    )
                });
            OrderSubmissionOutcome::Rejected {
                order_id: order_id.to_string(),
                reason_code: rc,
                reason_detail: rd,
            }
        }
        _ => OrderSubmissionOutcome::Unknown {
            order_id: order_id.to_string(),
            reason_code: fallback_reason_code.to_string(),
            reason_detail: fallback_detail.to_string(),
        },
    }
}

fn read_truthful_close_outcome(
    store: &SqliteMarketStore,
    close_id: &str,
    fallback_op_id: Option<String>,
    fallback_reason_code: &str,
    fallback_detail: &str,
) -> PositionCloseOutcome {
    match store.latest_position_close_event(close_id) {
        Ok(Some((PositionCloseState::Closed, op, _, _))) => PositionCloseOutcome::Closed {
            close_id: close_id.to_string(),
            operation_id: op.or(fallback_op_id),
        },
        Ok(Some((PositionCloseState::Rejected, _, rc, rd))) => PositionCloseOutcome::Rejected {
            close_id: close_id.to_string(),
            reason_code: rc,
            reason_detail: rd,
        },
        _ => PositionCloseOutcome::Unknown {
            close_id: close_id.to_string(),
            reason_code: fallback_reason_code.to_string(),
            reason_detail: fallback_detail.to_string(),
        },
    }
}

/// Deterministic crash/interruption hook points for the `P21-02` SIGKILL PoC (`test-support` only).
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashHookPoint {
    AfterAuthorized,
    AfterSubmittedBeforeSend,
    AfterSendBeforeRecordOutcome,
    AfterOperationAccepted,
    AfterOperationConfirmedBeforeSnapshot,
    AfterCloseSubmittedBeforeSend,
    AfterCloseSendBeforeRecordOutcome,
    AfterCloseAcceptedBeforePoll,
}

/// Test-only hook invoked at each boundary inside `*_with_hook` functions.
#[cfg(any(test, feature = "test-support"))]
pub trait SubmissionCrashHook {
    fn on_point(&self, point: CrashHookPoint, store: &mut SqliteMarketStore);
}

#[cfg(any(test, feature = "test-support"))]
struct NoopCrashHook;

#[cfg(any(test, feature = "test-support"))]
impl SubmissionCrashHook for NoopCrashHook {
    fn on_point(&self, _point: CrashHookPoint, _store: &mut SqliteMarketStore) {}
}

fn direction_to_side(dir: OrderDirection) -> Side {
    match dir {
        OrderDirection::Long => Side::Buy,
        OrderDirection::Short => Side::Sell,
    }
}

fn pre_send_error_reason(err: &ExecutionError) -> Option<(&'static str, String)> {
    match err {
        ExecutionError::RealAccountRejected => {
            Some((REASON_REAL_ACCOUNT_REJECTED, err.to_string()))
        }
        ExecutionError::DemoFlagUnreadable | ExecutionError::DemoCheckFailed(_) => {
            Some((REASON_REAL_ACCOUNT_REJECTED, err.to_string()))
        }
        ExecutionError::AuthorizationMismatch { .. } => {
            Some((REASON_AUTHORIZATION_MISMATCH, err.to_string()))
        }
        ExecutionError::InvalidRequest(_)
        | ExecutionError::InvalidIdempotencyKey
        | ExecutionError::InvalidIdentifier { .. }
        | ExecutionError::MutationRequest(_) => Some((REASON_BROKER_REJECTED, err.to_string())),
        ExecutionError::ReadRequest(_) | ExecutionError::InvalidResponse(_) => None,
    }
}

/// Matches only genuinely NEW open positions (`P21-02-A3`, `P21-02-A5`):
/// - excludes every `position_id` present in pre-send `baseline_position_ids`
/// - excludes every `position_id` claimed by OTHER orders (`claimed_other_orders`)
/// - NEVER compares broker `create_time` against VPS `submitted_at`
fn match_new_open_positions<'a>(
    snapshot: &'a TradingSnapshot,
    order_req: &NewOrderRequest,
    baseline_position_ids: &BTreeSet<String>,
    claimed_other_orders: &BTreeSet<String>,
) -> Vec<&'a PositionSnapshot> {
    let expected_side = direction_to_side(order_req.direction);
    snapshot
        .positions
        .iter()
        .filter(|pos| {
            pos.state == PositionState::Open
                && !baseline_position_ids.contains(&pos.position_id)
                && !claimed_other_orders.contains(&pos.position_id)
                && pos.instrument == order_req.symbol
                && pos.direction == expected_side
                && pos.volume == order_req.requested_volume
        })
        .collect()
}

/// Informational note when broker `create_time` diverges from local `submitted_at` by > 60s.
/// Never alters matching decisions (`P21-02-A5`).
fn format_clock_skew_note(pos_create_time: DateTime<Utc>, submitted_at: DateTime<Utc>) -> String {
    let diff_secs = (pos_create_time - submitted_at).num_seconds();
    if diff_secs.abs() > 60 {
        format!(" (clock_skew_note: broker_minus_vps_secs={diff_secs})")
    } else {
        String::new()
    }
}

fn has_valid_stop_loss(
    snapshot: &TradingSnapshot,
    position_id: &str,
    expected_sl: Decimal,
) -> (bool, Option<String>) {
    if expected_sl <= Decimal::ZERO {
        return (false, None);
    }
    for ord in &snapshot.orders {
        if ord.order_type == OrderType::Sltp
            && ord.position_id.as_deref() == Some(position_id)
            && !matches!(ord.state, OrderState::Cancelled | OrderState::Rejected)
            && ord.stop_loss_price == Some(expected_sl)
        {
            return (true, Some(ord.order_id.clone()));
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
fn finalize_confirmed_against_snapshot(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_req: &NewOrderRequest,
    operation_id: Option<&str>,
    submitted_at: DateTime<Utc>,
    baseline_position_ids: &BTreeSet<String>,
    event_kind: OrderEventKind,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<OrderSubmissionOutcome> {
    let claimed_other = store.claimed_broker_position_ids_excluding_order(&order_req.order_id)?;
    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => {
            let detail = format!("snapshot read failed after confirmed operation: {err}");
            let maybe_ev = if event_kind == OrderEventKind::Transition {
                Some((
                    OrderLifecycleState::Unknown,
                    OrderEventKind::Transition,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    detail.as_str(),
                ))
            } else {
                None
            };
            store.record_order_update_and_event_atomically(
                &order_req.order_id,
                OrderBrokerUpdateKind::ReconcileNote,
                operation_id,
                None,
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                &detail,
                maybe_ev,
                actor,
                clock,
            )?;
            return Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_req.order_id.clone(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            });
        }
    };

    let matches =
        match_new_open_positions(&snapshot, order_req, baseline_position_ids, &claimed_other);
    if matches.len() != 1 {
        let (reason_code, detail) = if matches.is_empty() {
            (
                REASON_RECONCILE_ZERO_MATCHES,
                "confirmed operation matched 0 new open positions in snapshot; keeping UNKNOWN"
                    .to_string(),
            )
        } else {
            (
                REASON_RECONCILE_AMBIGUOUS_MATCHES,
                format!(
                    "confirmed operation matched {} new open positions in snapshot; keeping UNKNOWN",
                    matches.len()
                ),
            )
        };
        let maybe_ev = if event_kind == OrderEventKind::Transition {
            Some((
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                reason_code,
                detail.as_str(),
            ))
        } else {
            None
        };
        store.record_order_update_and_event_atomically(
            &order_req.order_id,
            OrderBrokerUpdateKind::ReconcileNote,
            operation_id,
            None,
            None,
            None,
            ProtectionStatus::Unknown,
            None,
            &detail,
            maybe_ev,
            actor,
            clock,
        )?;
        return Ok(OrderSubmissionOutcome::Unknown {
            order_id: order_req.order_id.clone(),
            reason_code: reason_code.to_string(),
            reason_detail: detail,
        });
    }

    let pos = matches[0];
    let skew_note = format_clock_skew_note(pos.create_time, submitted_at);
    let (sl_ok, sl_order_id) =
        has_valid_stop_loss(&snapshot, &pos.position_id, order_req.stop_loss);
    if sl_ok {
        let detail = format!(
            "filled position_id={} protected with SL{skew_note}",
            pos.position_id
        );
        store.finalize_order_filled_protected_atomically(
            &order_req.order_id,
            operation_id,
            &pos.position_id,
            sl_order_id.as_deref(),
            event_kind,
            REASON_RECONCILE_FILLED,
            &detail,
            actor,
            clock,
        )?;
        Ok(OrderSubmissionOutcome::Filled {
            order_id: order_req.order_id.clone(),
            broker_position_id: pos.position_id.clone(),
            protection: ProtectionStatus::Protected,
        })
    } else {
        // FR-RISK-21 + P21-02-A1: kill switch ON + PROTECTION_ALARM + FILLED in ONE tx.
        let detail = format!(
            "position_id={} filled WITHOUT matching stop loss (expected {}){skew_note}",
            pos.position_id, order_req.stop_loss
        );
        store.finalize_order_filled_unprotected_atomically(
            &order_req.order_id,
            &order_req.account_id,
            operation_id,
            &pos.position_id,
            sl_order_id.as_deref(),
            event_kind,
            REASON_UNPROTECTED_POSITION_MISSING_SL,
            &detail,
            actor,
            clock,
        )?;
        Ok(OrderSubmissionOutcome::Filled {
            order_id: order_req.order_id.clone(),
            broker_position_id: pos.position_id.clone(),
            protection: ProtectionStatus::Unprotected,
        })
    }
}

fn poll_operation_until_final(
    adapter: &dyn ExecutionAdapter,
    operation_id: &str,
    poll_cfg: SubmitOrderConfig,
) -> Result<OperationState, String> {
    let attempts = poll_cfg.max_polls.max(1);
    for idx in 0..attempts {
        match adapter.operation_status(operation_id) {
            Ok(status) => match status.status {
                OperationState::Pending => {
                    if idx + 1 < attempts && !poll_cfg.poll_interval.is_zero() {
                        thread::sleep(poll_cfg.poll_interval);
                    }
                }
                final_state => return Ok(final_state),
            },
            Err(err) => return Err(format!("operation_status read failed: {err}")),
        }
    }
    Ok(OperationState::Pending)
}

/// Production entrypoint: consumes a single-use token, captures pre-send baseline `position_id`s,
/// persists `SUBMITTED` + idempotency key + baseline before calling `adapter.open_position`
/// exactly once, polls operation status, verifies stop loss protection via snapshot, and records
/// every coupled update atomically.
#[allow(clippy::too_many_arguments)]
pub fn submit_manual_order(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    issued_token: IssuedAuthorizationToken,
    consumption_id: &str,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<OrderSubmissionOutcome> {
    #[cfg(any(test, feature = "test-support"))]
    {
        submit_manual_order_with_hook(
            store,
            adapter,
            order_id,
            issued_token,
            consumption_id,
            open_req,
            poll_cfg,
            actor,
            clock,
            &NoopCrashHook,
        )
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        submit_manual_order_inner(
            store,
            adapter,
            order_id,
            issued_token,
            consumption_id,
            open_req,
            poll_cfg,
            actor,
            clock,
        )
    }
}

/// Test-support entrypoint with deterministic crash/interruption hooks at every step boundary.
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::too_many_arguments)]
pub fn submit_manual_order_with_hook(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    issued_token: IssuedAuthorizationToken,
    consumption_id: &str,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
    hook: &dyn SubmissionCrashHook,
) -> DomainResult<OrderSubmissionOutcome> {
    let consume_req = issued_token.into_consume_request(
        consumption_id,
        open_req.volume(),
        open_req.reference_price(),
        open_req.stop_loss_price(),
        actor,
    );
    let (proof, _auth_ev) = store.consume_authorization_token_and_authorize_order(
        &consume_req,
        order_id,
        "authorize_for_submit",
        "single-use token consumed atomically with order authorization",
        clock,
    )?;
    hook.on_point(CrashHookPoint::AfterAuthorized, store);
    send_authorized_order_inner(
        store, adapter, order_id, proof, open_req, poll_cfg, actor, clock, hook,
    )
}

#[cfg(not(any(test, feature = "test-support")))]
#[allow(clippy::too_many_arguments)]
fn submit_manual_order_inner(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    issued_token: IssuedAuthorizationToken,
    consumption_id: &str,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<OrderSubmissionOutcome> {
    let consume_req = issued_token.into_consume_request(
        consumption_id,
        open_req.volume(),
        open_req.reference_price(),
        open_req.stop_loss_price(),
        actor,
    );
    let (proof, _auth_ev) = store.consume_authorization_token_and_authorize_order(
        &consume_req,
        order_id,
        "authorize_for_submit",
        "single-use token consumed atomically with order authorization",
        clock,
    )?;
    send_authorized_order_inner(
        store, adapter, order_id, proof, open_req, poll_cfg, actor, clock,
    )
}

#[allow(clippy::too_many_arguments)]
fn send_authorized_order_inner(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    proof: aiges_domain::OrderAuthorizationProof,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
    #[cfg(any(test, feature = "test-support"))] hook: &dyn SubmissionCrashHook,
) -> DomainResult<OrderSubmissionOutcome> {
    let order_req = store
        .get_order_request(order_id)?
        .ok_or_else(|| DomainError::ValidationError(format!("order_id '{order_id}' not found")))?;

    // P21-02-A3: read pre-send snapshot BEFORE committing SUBMITTED or sending.
    // Failure rejects the order with 0 network mutations.
    let baseline_position_ids: Vec<String> = match adapter.snapshot() {
        Ok(snap) => snap.positions.into_iter().map(|p| p.position_id).collect(),
        Err(err) => {
            let detail = format!("pre-send snapshot failed: {err}");
            store.record_order_event(
                order_id,
                OrderLifecycleState::Rejected,
                OrderEventKind::Transition,
                None,
                REASON_PRE_SEND_SNAPSHOT_FAILED,
                &detail,
                actor,
                clock,
            )?;
            return Ok(OrderSubmissionOutcome::RejectedBeforeSend {
                order_id: order_id.to_string(),
                reason_code: REASON_PRE_SEND_SNAPSHOT_FAILED.to_string(),
                reason_detail: detail,
            });
        }
    };
    let baseline_set: BTreeSet<String> = baseline_position_ids.iter().cloned().collect();

    // Step 1: acquire OS dispatch lease lock and commit SUBMITTED + idempotency key +
    // baseline + dispatch_leases row BEFORE any broker network request (`P15-02-A1`).
    let db_path = store.database_file_path()?;
    let dispatch_guard =
        DispatchLeaseGuard::acquire(db_path.as_deref(), DispatchKind::Order, order_id)?;
    let max_duration_secs = dispatcher_max_duration_secs(poll_cfg);
    let (idempotency_key, submission) = match store.begin_order_submission_with_baseline_and_lease(
        order_id,
        &baseline_position_ids,
        max_duration_secs,
        dispatch_guard.has_os_lock(),
        actor,
        clock,
    )? {
        SubmissionGateOutcome::RejectedBeforeSend {
            reason_code,
            reason_detail,
            ..
        } => {
            return Ok(OrderSubmissionOutcome::RejectedBeforeSend {
                order_id: order_id.to_string(),
                reason_code,
                reason_detail,
            });
        }
        SubmissionGateOutcome::ReadyToSend {
            idempotency_key,
            submission,
            ..
        } => (idempotency_key, submission),
    };

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(CrashHookPoint::AfterSubmittedBeforeSend, store);

    // P15-03: re-check kill switch immediately before the network send, after the
    // SUBMITTED/lease commit and hook boundary. If activated in between, reject before send.
    let ks = store.query_kill_switch_status_fail_closed(&KillSwitchScope::Account(
        order_req.account_id.clone(),
    ));
    if ks.effective_active {
        let detail = match ks.fail_closed_reason {
            Some(reason) => format!("kill switch fail-closed active before send: {reason}"),
            None => format!(
                "kill switch active before send (global_active={}, account_active={:?})",
                ks.global_active, ks.account_active
            ),
        };
        store.record_order_event(
            order_id,
            OrderLifecycleState::Rejected,
            OrderEventKind::Transition,
            None,
            REASON_KILL_SWITCH_ACTIVE,
            &detail,
            actor,
            clock,
        )?;
        return Ok(OrderSubmissionOutcome::RejectedBeforeSend {
            order_id: order_id.to_string(),
            reason_code: REASON_KILL_SWITCH_ACTIVE.to_string(),
            reason_detail: detail,
        });
    }

    // Step 2: send to broker adapter EXACTLY ONCE (never retried on error/timeout/5xx).
    let send_result = adapter.open_position(open_req, proof, &idempotency_key);

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(CrashHookPoint::AfterSendBeforeRecordOutcome, store);

    // Step 3: record broker outcome atomically. From here on, NEVER return a generic Err on
    // preemption (`P15-02-A1`) — re-read truthful DB outcome or continue as Reconciliation.
    let mut poll_event_kind = OrderEventKind::Transition;
    let (operation_id, _client_request_id) = match send_result {
        Ok(MutationOutcome::Accepted {
            operation_id,
            client_request_id,
        }) => {
            if let Err(err) = store.record_order_accepted_atomically(
                order_id,
                &operation_id,
                &client_request_id,
                actor,
                clock,
            ) {
                // Preserve operation_id even if another process transitioned SUBMITTED -> UNKNOWN.
                let _ = store.record_order_broker_update(
                    order_id,
                    OrderBrokerUpdateKind::OperationAccepted,
                    Some(&operation_id),
                    Some(&client_request_id),
                    None,
                    None,
                    ProtectionStatus::Unknown,
                    None,
                    &format!("operation accepted while preempted: {err}"),
                    clock,
                );
                match store.current_order_state(order_id) {
                    Ok(Some(OrderLifecycleState::Unknown)) => {
                        poll_event_kind = OrderEventKind::Reconciliation;
                    }
                    _ => {
                        return Ok(read_truthful_order_outcome(
                            store,
                            order_id,
                            REASON_DISPATCH_PREEMPTED,
                            &format!("order preempted after Accepted: {err}"),
                        ));
                    }
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(CrashHookPoint::AfterOperationAccepted, store);
            (operation_id, client_request_id)
        }
        Ok(MutationOutcome::Rejected { code, message }) => {
            let detail = format!("broker rejected code={code}: {message}");
            if let Err(err) = store.record_order_event(
                order_id,
                OrderLifecycleState::Rejected,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_REJECTED,
                &detail,
                actor,
                clock,
            ) {
                if store.current_order_state(order_id).ok().flatten()
                    == Some(OrderLifecycleState::Unknown)
                {
                    let _ = store.record_order_event(
                        order_id,
                        OrderLifecycleState::Rejected,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_BROKER_REJECTED,
                        &detail,
                        actor,
                        clock,
                    );
                }
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_BROKER_REJECTED,
                    &format!("{detail} (preempted: {err})"),
                ));
            }
            return Ok(OrderSubmissionOutcome::Rejected {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_REJECTED.to_string(),
                reason_detail: detail,
            });
        }
        Ok(MutationOutcome::Unknown { reason }) => {
            let detail = format!("broker outcome unknown: {reason}");
            if store
                .record_order_event(
                    order_id,
                    OrderLifecycleState::Unknown,
                    OrderEventKind::Transition,
                    None,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                    actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                ));
            }
            return Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            });
        }
        Err(err) => {
            if let Some((reason_code, detail)) = pre_send_error_reason(&err) {
                if store
                    .record_order_event(
                        order_id,
                        OrderLifecycleState::Rejected,
                        OrderEventKind::Transition,
                        None,
                        reason_code,
                        &detail,
                        actor,
                        clock,
                    )
                    .is_err()
                {
                    if store.current_order_state(order_id).ok().flatten()
                        == Some(OrderLifecycleState::Unknown)
                    {
                        let _ = store.record_order_event(
                            order_id,
                            OrderLifecycleState::Rejected,
                            OrderEventKind::Reconciliation,
                            None,
                            reason_code,
                            &detail,
                            actor,
                            clock,
                        );
                    }
                    return Ok(read_truthful_order_outcome(
                        store,
                        order_id,
                        reason_code,
                        &detail,
                    ));
                }
                return Ok(OrderSubmissionOutcome::Rejected {
                    order_id: order_id.to_string(),
                    reason_code: reason_code.to_string(),
                    reason_detail: detail,
                });
            }
            let detail = format!("open_position error: {err}");
            if store
                .record_order_event(
                    order_id,
                    OrderLifecycleState::Unknown,
                    OrderEventKind::Transition,
                    None,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                    actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                ));
            }
            return Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            });
        }
    };

    // Step 4: poll operation status until final or timeout.
    match poll_operation_until_final(adapter, &operation_id, poll_cfg) {
        Ok(OperationState::Confirmed) => {
            let _ = store.record_order_broker_update(
                order_id,
                OrderBrokerUpdateKind::OperationStatus,
                Some(&operation_id),
                None,
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                "operation confirmed by broker",
                clock,
            );
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(CrashHookPoint::AfterOperationConfirmedBeforeSnapshot, store);
            match finalize_confirmed_against_snapshot(
                store,
                adapter,
                &order_req,
                Some(&operation_id),
                submission.submitted_at,
                &baseline_set,
                poll_event_kind,
                actor,
                clock,
            ) {
                Ok(out) => Ok(out),
                Err(err) => Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_DISPATCH_PREEMPTED,
                    &format!("order preempted during finalize: {err}"),
                )),
            }
        }
        Ok(OperationState::Rejected | OperationState::Failed) => {
            let detail = format!("operation_id={operation_id} ended rejected/failed");
            if store
                .record_order_update_and_event_atomically(
                    order_id,
                    OrderBrokerUpdateKind::OperationStatus,
                    Some(&operation_id),
                    None,
                    None,
                    None,
                    ProtectionStatus::NotApplicable,
                    None,
                    &detail,
                    Some((
                        OrderLifecycleState::Rejected,
                        poll_event_kind,
                        REASON_BROKER_REJECTED,
                        &detail,
                    )),
                    actor,
                    clock,
                )
                .is_err()
            {
                if store.current_order_state(order_id).ok().flatten()
                    == Some(OrderLifecycleState::Unknown)
                {
                    let _ = store.record_order_event(
                        order_id,
                        OrderLifecycleState::Rejected,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_BROKER_REJECTED,
                        &detail,
                        actor,
                        clock,
                    );
                }
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_BROKER_REJECTED,
                    &detail,
                ));
            }
            Ok(OrderSubmissionOutcome::Rejected {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_REJECTED.to_string(),
                reason_detail: detail,
            })
        }
        Ok(OperationState::Pending) => {
            let detail = format!("operation_id={operation_id} still pending after poll timeout");
            if store
                .record_order_update_and_event_atomically(
                    order_id,
                    OrderBrokerUpdateKind::OperationStatus,
                    Some(&operation_id),
                    None,
                    None,
                    None,
                    ProtectionStatus::Unknown,
                    None,
                    &detail,
                    Some((
                        OrderLifecycleState::Unknown,
                        poll_event_kind,
                        REASON_OPERATION_POLL_TIMEOUT,
                        &detail,
                    )),
                    actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_OPERATION_POLL_TIMEOUT,
                    &detail,
                ));
            }
            Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_OPERATION_POLL_TIMEOUT.to_string(),
                reason_detail: detail,
            })
        }
        Err(detail) => {
            if store
                .record_order_update_and_event_atomically(
                    order_id,
                    OrderBrokerUpdateKind::OperationStatus,
                    Some(&operation_id),
                    None,
                    None,
                    None,
                    ProtectionStatus::Unknown,
                    None,
                    &detail,
                    Some((
                        OrderLifecycleState::Unknown,
                        poll_event_kind,
                        REASON_BROKER_OUTCOME_UNKNOWN,
                        &detail,
                    )),
                    actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_order_outcome(
                    store,
                    order_id,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                ));
            }
            Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
    }
}

/// Runs idempotent startup recovery (`SUBMITTED`/`ACKNOWLEDGED` -> `UNKNOWN`) for BOTH open
/// orders and position closes, ensures any unhandled `PROTECTION_ALARM` activates the account
/// kill switch (`P21-02-A1` c), and performs non-destructive reconciliation (`FR-BOT-13`,
/// `FR-RISK-14`, `P21-02-A2`, `P21-02-A3`).
pub fn recover_and_reconcile_orders(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<Vec<ReconciliationEntry>> {
    let account_id = adapter.internal_account_id();

    // P21-02-A1 (c): ensure any unhandled PROTECTION_ALARM activates the account kill switch.
    let _alarms_recovered =
        store.ensure_kill_switch_for_unhandled_protection_alarms(account_id, actor, clock)?;

    let _recovered = store.recover_submitted_orders_on_startup_for_account(
        account_id,
        REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
        actor,
        clock,
    )?;

    let ack_ids =
        store.list_orders_in_state_for_account(account_id, OrderLifecycleState::Acknowledged)?;
    for order_id in ack_ids {
        store.record_order_event(
            &order_id,
            OrderLifecycleState::Unknown,
            OrderEventKind::Transition,
            None,
            REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
            "startup recovery: ACKNOWLEDGED -> UNKNOWN for reconciliation",
            actor,
            clock,
        )?;
    }

    let mut results =
        reconcile_unknown_orders_for_account(store, adapter, account_id, actor, clock)?;
    let _recovered_closes = store.recover_in_flight_closes_on_startup(
        account_id,
        REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN,
        actor,
        clock,
    )?;
    reconcile_unknown_closes_for_account(store, adapter, account_id, actor, clock, &mut results)?;
    Ok(results)
}

/// Periodic reconciliation entrypoint (`P15-02-A1`/`A2`, Kriteria 3):
/// strictly scoped to `account_id`. Leaves live in-flight `SUBMITTED`/`ACKNOWLEDGED` orders
/// and closes untouched (returning them so the caller blocks new entries). Only transitions
/// orders/closes whose owner is proven abandoned (dead OS lock, dead PID, different engine run
/// without OS lock, or local deadline exceeded) to `UNKNOWN`, then reconciles `UNKNOWN` rows.
pub fn reconcile_account_orders_periodically(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    account_id: &str,
    current_engine_run_id: &str,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<PeriodicOrderReconciliation> {
    if adapter.internal_account_id() != account_id {
        return Err(DomainError::ValidationError(format!(
            "adapter account '{}' does not match reconciliation account '{account_id}'",
            adapter.internal_account_id()
        )));
    }
    let db_path = store.database_file_path()?;
    let now = clock.now();

    let _alarms_recovered =
        store.ensure_kill_switch_for_unhandled_protection_alarms(account_id, actor, clock)?;

    let mut in_flight_order_ids = Vec::new();
    for state in [
        OrderLifecycleState::Submitted,
        OrderLifecycleState::Acknowledged,
    ] {
        for order_id in store.list_orders_in_state_for_account(account_id, state)? {
            let fallback_ts = store
                .get_order_submission(&order_id)?
                .map(|s| s.submitted_at);
            if is_dispatch_abandoned(
                store,
                db_path.as_deref(),
                account_id,
                DispatchKind::Order,
                &order_id,
                current_engine_run_id,
                fallback_ts,
                now,
            )? {
                let _ = store.transition_abandoned_order_to_unknown(
                    account_id,
                    &order_id,
                    REASON_PERIODIC_ABANDONED_TO_UNKNOWN,
                    &format!(
                        "periodic reconciliation: abandoned {} order transitioned to UNKNOWN",
                        state.as_str()
                    ),
                    actor,
                    clock,
                )?;
            } else {
                in_flight_order_ids.push(order_id);
            }
        }
    }

    let mut in_flight_close_ids = Vec::new();
    for state in [
        PositionCloseState::Submitted,
        PositionCloseState::Acknowledged,
    ] {
        for close_id in store.list_closes_in_state_for_account(account_id, state)? {
            let fallback_ts = store
                .get_position_close_request(&close_id)?
                .map(|c| c.created_at);
            if is_dispatch_abandoned(
                store,
                db_path.as_deref(),
                account_id,
                DispatchKind::Close,
                &close_id,
                current_engine_run_id,
                fallback_ts,
                now,
            )? {
                let _ = store.transition_abandoned_close_to_unknown(
                    account_id,
                    &close_id,
                    REASON_PERIODIC_CLOSE_ABANDONED_TO_UNKNOWN,
                    &format!(
                        "periodic reconciliation: abandoned {} close transitioned to UNKNOWN",
                        state.as_str()
                    ),
                    actor,
                    clock,
                )?;
            } else {
                in_flight_close_ids.push(close_id);
            }
        }
    }

    let mut entries =
        reconcile_unknown_orders_for_account(store, adapter, account_id, actor, clock)?;
    reconcile_unknown_closes_for_account(store, adapter, account_id, actor, clock, &mut entries)?;

    Ok(PeriodicOrderReconciliation {
        entries,
        in_flight_order_ids,
        in_flight_close_ids,
    })
}

fn reconcile_unknown_orders_for_account(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    account_id: &str,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<Vec<ReconciliationEntry>> {
    let mut results = Vec::new();
    let unknown_ids =
        store.list_orders_in_state_for_account(account_id, OrderLifecycleState::Unknown)?;
    for order_id in unknown_ids {
        let Some(order_req) = store.get_order_request(&order_id)? else {
            continue;
        };
        if order_req.account_id != account_id {
            continue;
        }
        let submission = store.get_order_submission(&order_id)?;
        let submitted_at = submission
            .as_ref()
            .map(|s| s.submitted_at)
            .unwrap_or_else(|| clock.now());
        let baseline_set: BTreeSet<String> = submission
            .as_ref()
            .map(|s| s.baseline_position_ids.iter().cloned().collect())
            .unwrap_or_default();

        if let Some(op_id) = store.latest_operation_id_for_order(&order_id)? {
            match adapter.operation_status(&op_id) {
                Ok(status) => match status.status {
                    OperationState::Confirmed => {
                        let out = finalize_confirmed_against_snapshot(
                            store,
                            adapter,
                            &order_req,
                            Some(&op_id),
                            submitted_at,
                            &baseline_set,
                            OrderEventKind::Reconciliation,
                            actor,
                            clock,
                        )?;
                        results.push(match out {
                            OrderSubmissionOutcome::Filled {
                                order_id,
                                broker_position_id,
                                protection,
                            } => ReconciliationEntry {
                                order_id,
                                final_state: OrderLifecycleState::Filled,
                                close_state: None,
                                protection: Some(protection),
                                reason_code: if protection == ProtectionStatus::Unprotected {
                                    REASON_UNPROTECTED_POSITION_MISSING_SL.to_string()
                                } else {
                                    REASON_RECONCILE_FILLED.to_string()
                                },
                                detail: format!("reconciled position_id={broker_position_id}"),
                            },
                            OrderSubmissionOutcome::Unknown {
                                order_id,
                                reason_code,
                                reason_detail,
                            } => ReconciliationEntry {
                                order_id,
                                final_state: OrderLifecycleState::Unknown,
                                close_state: None,
                                protection: Some(ProtectionStatus::Unknown),
                                reason_code,
                                detail: reason_detail,
                            },
                            other => ReconciliationEntry {
                                order_id: order_id.clone(),
                                final_state: OrderLifecycleState::Unknown,
                                close_state: None,
                                protection: Some(ProtectionStatus::Unknown),
                                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                                detail: format!("{other:?}"),
                            },
                        });
                    }
                    OperationState::Rejected | OperationState::Failed => {
                        let detail =
                            format!("reconciled operation_id={op_id} ended rejected/failed");
                        store.record_order_event(
                            &order_id,
                            OrderLifecycleState::Rejected,
                            OrderEventKind::Reconciliation,
                            None,
                            REASON_RECONCILE_REJECTED,
                            &detail,
                            actor,
                            clock,
                        )?;
                        results.push(ReconciliationEntry {
                            order_id,
                            final_state: OrderLifecycleState::Rejected,
                            close_state: None,
                            protection: Some(ProtectionStatus::NotApplicable),
                            reason_code: REASON_RECONCILE_REJECTED.to_string(),
                            detail,
                        });
                    }
                    OperationState::Pending => {
                        let detail = format!("operation_id={op_id} still pending; keeping UNKNOWN");
                        store.record_order_broker_update(
                            &order_id,
                            OrderBrokerUpdateKind::ReconcileNote,
                            Some(&op_id),
                            None,
                            None,
                            None,
                            ProtectionStatus::Unknown,
                            None,
                            &detail,
                            clock,
                        )?;
                        results.push(ReconciliationEntry {
                            order_id,
                            final_state: OrderLifecycleState::Unknown,
                            close_state: None,
                            protection: Some(ProtectionStatus::Unknown),
                            reason_code: REASON_OPERATION_POLL_TIMEOUT.to_string(),
                            detail,
                        });
                    }
                },
                Err(err) => {
                    let detail = format!("operation_id={op_id} read error: {err}; keeping UNKNOWN");
                    store.record_order_broker_update(
                        &order_id,
                        OrderBrokerUpdateKind::ReconcileNote,
                        Some(&op_id),
                        None,
                        None,
                        None,
                        ProtectionStatus::Unknown,
                        None,
                        &detail,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: None,
                        protection: Some(ProtectionStatus::Unknown),
                        reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                        detail,
                    });
                }
            }
            continue;
        }

        // No operation_id stored (`P21-02-A3`, `P21-02-A5`): exclude baseline & OTHER orders'
        // claims (never broker clock vs VPS clock), AND require matching SL before marking FILLED.
        let claimed_other = store.claimed_broker_position_ids_excluding_order(&order_id)?;
        let snapshot = match adapter.snapshot() {
            Ok(s) => s,
            Err(err) => {
                let detail = format!("snapshot read failed during reconcile: {err}");
                store.record_order_broker_update(
                    &order_id,
                    OrderBrokerUpdateKind::ReconcileNote,
                    None,
                    None,
                    None,
                    None,
                    ProtectionStatus::Unknown,
                    None,
                    &detail,
                    clock,
                )?;
                results.push(ReconciliationEntry {
                    order_id,
                    final_state: OrderLifecycleState::Unknown,
                    close_state: None,
                    protection: Some(ProtectionStatus::Unknown),
                    reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                    detail,
                });
                continue;
            }
        };

        let matches =
            match_new_open_positions(&snapshot, &order_req, &baseline_set, &claimed_other);
        match matches.len() {
            1 => {
                let pos = matches[0];
                let skew_note = format_clock_skew_note(pos.create_time, submitted_at);
                let (sl_ok, sl_order_id) =
                    has_valid_stop_loss(&snapshot, &pos.position_id, order_req.stop_loss);
                if sl_ok {
                    let detail = format!(
                        "reconciled unique new position_id={} protected with matching SL{skew_note}",
                        pos.position_id
                    );
                    store.finalize_order_filled_protected_atomically(
                        &order_id,
                        None,
                        &pos.position_id,
                        sl_order_id.as_deref(),
                        OrderEventKind::Reconciliation,
                        REASON_RECONCILE_FILLED,
                        &detail,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Filled,
                        close_state: None,
                        protection: Some(ProtectionStatus::Protected),
                        reason_code: REASON_RECONCILE_FILLED.to_string(),
                        detail,
                    });
                } else {
                    // P21-02-A3: without operation_id, missing SL stays UNKNOWN while
                    // atomically triggering PROTECTION_ALARM + account kill switch!
                    let detail = format!(
                        "new position_id={} has NO matching SL (expected {}) without operation_id; keeping UNKNOWN and activating account kill switch{skew_note}",
                        pos.position_id, order_req.stop_loss
                    );
                    store.record_unprotected_alarm_keeping_unknown_atomically(
                        &order_id,
                        &order_req.account_id,
                        None,
                        Some(&pos.position_id),
                        sl_order_id.as_deref(),
                        REASON_UNPROTECTED_POSITION_MISSING_SL,
                        &detail,
                        false,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: None,
                        protection: Some(ProtectionStatus::Unprotected),
                        reason_code: REASON_RECONCILE_UNPROTECTED_NO_OP_ID.to_string(),
                        detail,
                    });
                }
            }
            0 => {
                // Never infer "not sent" from an empty snapshot alone!
                let detail =
                    "0 matching new positions in snapshot; keeping UNKNOWN for user decision"
                        .to_string();
                store.record_order_broker_update(
                    &order_id,
                    OrderBrokerUpdateKind::ReconcileNote,
                    None,
                    None,
                    None,
                    None,
                    ProtectionStatus::Unknown,
                    None,
                    &detail,
                    clock,
                )?;
                results.push(ReconciliationEntry {
                    order_id,
                    final_state: OrderLifecycleState::Unknown,
                    close_state: None,
                    protection: Some(ProtectionStatus::Unknown),
                    reason_code: REASON_RECONCILE_ZERO_MATCHES.to_string(),
                    detail,
                });
            }
            n => {
                let unprotected_pos = matches.iter().find(|p| {
                    !has_valid_stop_loss(&snapshot, &p.position_id, order_req.stop_loss).0
                });
                if let Some(pos) = unprotected_pos {
                    let detail = format!(
                        "{n} ambiguous new positions in snapshot including unprotected position_id={}; keeping UNKNOWN and activating account kill switch",
                        pos.position_id
                    );
                    store.record_unprotected_alarm_keeping_unknown_atomically(
                        &order_id,
                        &order_req.account_id,
                        None,
                        Some(&pos.position_id),
                        None,
                        REASON_UNPROTECTED_POSITION_MISSING_SL,
                        &detail,
                        false,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: None,
                        protection: Some(ProtectionStatus::Unprotected),
                        reason_code: REASON_RECONCILE_AMBIGUOUS_MATCHES.to_string(),
                        detail,
                    });
                } else {
                    let detail = format!(
                        "{n} ambiguous matching new positions in snapshot; keeping UNKNOWN for user decision"
                    );
                    store.record_order_broker_update(
                        &order_id,
                        OrderBrokerUpdateKind::ReconcileNote,
                        None,
                        None,
                        None,
                        None,
                        ProtectionStatus::Unknown,
                        None,
                        &detail,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: None,
                        protection: Some(ProtectionStatus::Unknown),
                        reason_code: REASON_RECONCILE_AMBIGUOUS_MATCHES.to_string(),
                        detail,
                    });
                }
            }
        }
    }

    Ok(results)
}

fn reconcile_unknown_closes_for_account(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    account_id: &str,
    actor: &str,
    clock: &dyn Clock,
    results: &mut Vec<ReconciliationEntry>,
) -> DomainResult<()> {
    let unknown_closes =
        store.list_closes_in_state_for_account(account_id, PositionCloseState::Unknown)?;
    for close_id in unknown_closes {
        let Some(close_req) = store.get_position_close_request(&close_id)? else {
            continue;
        };

        if let Some(op_id) = store.latest_operation_id_for_close(&close_id)? {
            match adapter.operation_status(&op_id) {
                Ok(status) => match status.status {
                    OperationState::Confirmed => {
                        let detail = format!(
                            "reconciled close operation_id={op_id} confirmed for position_id={}",
                            close_req.broker_position_id
                        );
                        store.record_position_close_event(
                            &close_id,
                            PositionCloseState::Closed,
                            OrderEventKind::Reconciliation,
                            Some(&op_id),
                            REASON_CLOSE_CONFIRMED,
                            &detail,
                            actor,
                            clock,
                        )?;
                        results.push(ReconciliationEntry {
                            order_id: close_id,
                            final_state: OrderLifecycleState::Filled,
                            close_state: Some(PositionCloseState::Closed),
                            protection: None,
                            reason_code: REASON_CLOSE_CONFIRMED.to_string(),
                            detail,
                        });
                    }
                    OperationState::Rejected | OperationState::Failed => {
                        let detail =
                            format!("reconciled close operation_id={op_id} rejected/failed");
                        store.record_position_close_event(
                            &close_id,
                            PositionCloseState::Rejected,
                            OrderEventKind::Reconciliation,
                            Some(&op_id),
                            REASON_CLOSE_REJECTED,
                            &detail,
                            actor,
                            clock,
                        )?;
                        results.push(ReconciliationEntry {
                            order_id: close_id,
                            final_state: OrderLifecycleState::Rejected,
                            close_state: Some(PositionCloseState::Rejected),
                            protection: None,
                            reason_code: REASON_CLOSE_REJECTED.to_string(),
                            detail,
                        });
                    }
                    OperationState::Pending => {
                        let detail =
                            format!("close operation_id={op_id} still pending; keeping UNKNOWN");
                        results.push(ReconciliationEntry {
                            order_id: close_id,
                            final_state: OrderLifecycleState::Unknown,
                            close_state: Some(PositionCloseState::Unknown),
                            protection: None,
                            reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                            detail,
                        });
                    }
                },
                Err(err) => {
                    let detail = format!("close operation_id={op_id} read error: {err}");
                    results.push(ReconciliationEntry {
                        order_id: close_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: Some(PositionCloseState::Unknown),
                        protection: None,
                        reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                        detail,
                    });
                }
            }
            continue;
        }

        // No operation_id: compare snapshot against pre-send baseline_position_volume.
        // Unchanged volume is NEVER proof that the close request was not sent!
        let snapshot = match adapter.snapshot() {
            Ok(s) => s,
            Err(err) => {
                results.push(ReconciliationEntry {
                    order_id: close_id,
                    final_state: OrderLifecycleState::Unknown,
                    close_state: Some(PositionCloseState::Unknown),
                    protection: None,
                    reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                    detail: format!("snapshot read failed during close reconcile: {err}"),
                });
                continue;
            }
        };

        let open_pos = snapshot.positions.iter().find(|p| {
            p.position_id == close_req.broker_position_id && p.state == PositionState::Open
        });
        let is_full_close = close_req.requested_volume.is_none()
            || close_req.requested_volume == Some(close_req.baseline_position_volume);

        if is_full_close {
            if open_pos.is_none() {
                let detail = format!(
                    "full close reconciled: position_id={} absent/closed in snapshot",
                    close_req.broker_position_id
                );
                store.record_position_close_event(
                    &close_id,
                    PositionCloseState::Closed,
                    OrderEventKind::Reconciliation,
                    None,
                    REASON_RECONCILE_CLOSE_POSITION_GONE,
                    &detail,
                    actor,
                    clock,
                )?;
                results.push(ReconciliationEntry {
                    order_id: close_id,
                    final_state: OrderLifecycleState::Filled,
                    close_state: Some(PositionCloseState::Closed),
                    protection: None,
                    reason_code: REASON_RECONCILE_CLOSE_POSITION_GONE.to_string(),
                    detail,
                });
            } else {
                let detail = format!(
                    "full close still UNKNOWN: position_id={} remains open (volume unchanged is not proof of not sent)",
                    close_req.broker_position_id
                );
                results.push(ReconciliationEntry {
                    order_id: close_id,
                    final_state: OrderLifecycleState::Unknown,
                    close_state: Some(PositionCloseState::Unknown),
                    protection: None,
                    reason_code: REASON_RECONCILE_CLOSE_AMBIGUOUS.to_string(),
                    detail,
                });
            }
        } else {
            let req_vol = close_req.requested_volume.expect("checked non-None");
            match open_pos {
                Some(pos) if close_req.baseline_position_volume - pos.volume == req_vol => {
                    let detail = format!(
                        "partial close reconciled: position_id={} volume {} -> {} (delta={req_vol})",
                        close_req.broker_position_id, close_req.baseline_position_volume, pos.volume
                    );
                    store.record_position_close_event(
                        &close_id,
                        PositionCloseState::Closed,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_RECONCILE_CLOSE_VOLUME_REDUCED,
                        &detail,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id: close_id,
                        final_state: OrderLifecycleState::Filled,
                        close_state: Some(PositionCloseState::Closed),
                        protection: None,
                        reason_code: REASON_RECONCILE_CLOSE_VOLUME_REDUCED.to_string(),
                        detail,
                    });
                }
                _ => {
                    let detail = format!(
                        "partial close still UNKNOWN: position_id={} baseline={} requested={} (volume unchanged is not proof of not sent)",
                        close_req.broker_position_id, close_req.baseline_position_volume, req_vol
                    );
                    results.push(ReconciliationEntry {
                        order_id: close_id,
                        final_state: OrderLifecycleState::Unknown,
                        close_state: Some(PositionCloseState::Unknown),
                        protection: None,
                        reason_code: REASON_RECONCILE_CLOSE_AMBIGUOUS.to_string(),
                        detail,
                    });
                }
            }
        }
    }
    Ok(())
}

/// Closes an open position through the same sender (`FR-BOT-29` c, `P21-02-A2`):
/// - Succeeds even while global and/or account kill switch is ACTIVE.
/// - Captures `baseline_position_volume` from a pre-send snapshot before committing `SUBMITTED`.
/// - Blocks duplicate close requests for the SAME `broker_position_id` (and blocks new orders
///   while unresolved), while still allowing closing DIFFERENT positions.
pub fn close_manual_position(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    req: &PositionCloseRequest,
    poll_cfg: SubmitOrderConfig,
    clock: &dyn Clock,
) -> DomainResult<PositionCloseOutcome> {
    #[cfg(any(test, feature = "test-support"))]
    {
        close_manual_position_with_hook(store, adapter, req, poll_cfg, clock, &NoopCrashHook)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        close_manual_position_inner(store, adapter, req, poll_cfg, clock)
    }
}

/// Test-support close entrypoint with deterministic crash hooks for the PoC.
#[cfg(any(test, feature = "test-support"))]
pub fn close_manual_position_with_hook(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    req: &PositionCloseRequest,
    poll_cfg: SubmitOrderConfig,
    clock: &dyn Clock,
    hook: &dyn SubmissionCrashHook,
) -> DomainResult<PositionCloseOutcome> {
    close_manual_position_inner(store, adapter, req, poll_cfg, clock, hook)
}

fn close_manual_position_inner(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    req: &PositionCloseRequest,
    poll_cfg: SubmitOrderConfig,
    clock: &dyn Clock,
    #[cfg(any(test, feature = "test-support"))] hook: &dyn SubmissionCrashHook,
) -> DomainResult<PositionCloseOutcome> {
    req.validate()?;

    // P21-02-A7: read latest close event_seq for (account, position) BEFORE checking
    // blockers and BEFORE snapshot(), never using wall-clock comparison.
    let expected_close_event_seq =
        store.latest_close_event_seq_for_position(&req.account_id, &req.broker_position_id)?;

    // P21-02-A8: atomic check-and-reject in ONE IMMEDIATE tx; never writes SUBMITTED.
    if let Some(PositionCloseGateOutcome::RejectedBeforeSend {
        reason_code,
        reason_detail,
        ..
    }) = store.record_position_close_rejection_if_blocked(req, clock)?
    {
        return Ok(PositionCloseOutcome::RejectedBeforeSend {
            close_id: req.close_id.clone(),
            reason_code,
            reason_detail,
        });
    }

    // P21-02-A2: capture baseline_position_volume from snapshot BEFORE committing/sending.
    let baseline_volume = match adapter.snapshot() {
        Ok(snap) => {
            let Some(pos) = snap.positions.iter().find(|p| {
                p.position_id == req.broker_position_id && p.state == PositionState::Open
            }) else {
                return Ok(PositionCloseOutcome::RejectedBeforeSend {
                    close_id: req.close_id.clone(),
                    reason_code: REASON_POSITION_NOT_FOUND_IN_SNAPSHOT.to_string(),
                    reason_detail: format!(
                        "open position_id={} not found in pre-close snapshot",
                        req.broker_position_id
                    ),
                });
            };
            if let Some(req_vol) = req.requested_volume {
                if req_vol > pos.volume {
                    return Ok(PositionCloseOutcome::RejectedBeforeSend {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_VOLUME_EXCEEDS_POSITION.to_string(),
                        reason_detail: format!(
                            "requested close volume {req_vol} exceeds open position volume {}",
                            pos.volume
                        ),
                    });
                }
            }
            pos.volume
        }
        Err(err) => {
            return Ok(PositionCloseOutcome::RejectedBeforeSend {
                close_id: req.close_id.clone(),
                reason_code: REASON_PRE_SEND_SNAPSHOT_FAILED.to_string(),
                reason_detail: format!("pre-close snapshot failed: {err}"),
            });
        }
    };

    let db_path = store.database_file_path()?;
    let dispatch_guard =
        DispatchLeaseGuard::acquire(db_path.as_deref(), DispatchKind::Close, &req.close_id)?;
    let max_duration_secs = dispatcher_max_duration_secs(poll_cfg);
    let idempotency_key = match store.begin_position_close_with_lease(
        req,
        baseline_volume,
        expected_close_event_seq,
        max_duration_secs,
        dispatch_guard.has_os_lock(),
        clock,
    )? {
        PositionCloseGateOutcome::RejectedBeforeSend {
            reason_code,
            reason_detail,
            ..
        } => {
            return Ok(PositionCloseOutcome::RejectedBeforeSend {
                close_id: req.close_id.clone(),
                reason_code,
                reason_detail,
            });
        }
        PositionCloseGateOutcome::ReadyToSend {
            idempotency_key, ..
        } => idempotency_key,
    };

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(CrashHookPoint::AfterCloseSubmittedBeforeSend, store);

    let outcome = adapter.close_position(
        &req.broker_position_id,
        req.requested_volume,
        &idempotency_key,
    );

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(CrashHookPoint::AfterCloseSendBeforeRecordOutcome, store);

    // From here on, NEVER return a generic Err on preemption (`P15-02-A2`).
    let mut poll_event_kind = OrderEventKind::Transition;
    match outcome {
        Ok(MutationOutcome::Accepted { operation_id, .. }) => {
            // Persist operation_id via SUBMITTED -> ACKNOWLEDGED BEFORE polling!
            if let Err(err) = store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Acknowledged,
                OrderEventKind::Transition,
                Some(&operation_id),
                "close_accepted",
                &format!("operation_id={operation_id}"),
                &req.actor,
                clock,
            ) {
                match store.current_position_close_state(&req.close_id) {
                    Ok(Some(PositionCloseState::Unknown)) => {
                        poll_event_kind = OrderEventKind::Reconciliation;
                    }
                    _ => {
                        return Ok(read_truthful_close_outcome(
                            store,
                            &req.close_id,
                            Some(operation_id),
                            REASON_DISPATCH_PREEMPTED,
                            &format!("close preempted after Accepted: {err}"),
                        ));
                    }
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(CrashHookPoint::AfterCloseAcceptedBeforePoll, store);

            match poll_operation_until_final(adapter, &operation_id, poll_cfg) {
                Ok(OperationState::Confirmed) => {
                    if store
                        .record_position_close_event(
                            &req.close_id,
                            PositionCloseState::Closed,
                            poll_event_kind,
                            Some(&operation_id),
                            REASON_CLOSE_CONFIRMED,
                            &format!("position_id={} closed", req.broker_position_id),
                            &req.actor,
                            clock,
                        )
                        .is_err()
                    {
                        if store
                            .current_position_close_state(&req.close_id)
                            .ok()
                            .flatten()
                            == Some(PositionCloseState::Unknown)
                        {
                            let _ = store.record_position_close_event(
                                &req.close_id,
                                PositionCloseState::Closed,
                                OrderEventKind::Reconciliation,
                                Some(&operation_id),
                                REASON_CLOSE_CONFIRMED,
                                &format!("position_id={} closed", req.broker_position_id),
                                &req.actor,
                                clock,
                            );
                        }
                        return Ok(read_truthful_close_outcome(
                            store,
                            &req.close_id,
                            Some(operation_id),
                            REASON_CLOSE_CONFIRMED,
                            &format!("position_id={} closed", req.broker_position_id),
                        ));
                    }
                    Ok(PositionCloseOutcome::Closed {
                        close_id: req.close_id.clone(),
                        operation_id: Some(operation_id),
                    })
                }
                Ok(OperationState::Rejected | OperationState::Failed) => {
                    let detail = format!("close operation_id={operation_id} rejected/failed");
                    if store
                        .record_position_close_event(
                            &req.close_id,
                            PositionCloseState::Rejected,
                            poll_event_kind,
                            Some(&operation_id),
                            REASON_CLOSE_REJECTED,
                            &detail,
                            &req.actor,
                            clock,
                        )
                        .is_err()
                    {
                        if store
                            .current_position_close_state(&req.close_id)
                            .ok()
                            .flatten()
                            == Some(PositionCloseState::Unknown)
                        {
                            let _ = store.record_position_close_event(
                                &req.close_id,
                                PositionCloseState::Rejected,
                                OrderEventKind::Reconciliation,
                                Some(&operation_id),
                                REASON_CLOSE_REJECTED,
                                &detail,
                                &req.actor,
                                clock,
                            );
                        }
                        return Ok(read_truthful_close_outcome(
                            store,
                            &req.close_id,
                            Some(operation_id),
                            REASON_CLOSE_REJECTED,
                            &detail,
                        ));
                    }
                    Ok(PositionCloseOutcome::Rejected {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_REJECTED.to_string(),
                        reason_detail: detail,
                    })
                }
                Ok(OperationState::Pending) => {
                    let detail =
                        format!("close operation_id={operation_id} still pending after timeout");
                    if store
                        .record_position_close_event(
                            &req.close_id,
                            PositionCloseState::Unknown,
                            poll_event_kind,
                            Some(&operation_id),
                            REASON_CLOSE_UNKNOWN,
                            &detail,
                            &req.actor,
                            clock,
                        )
                        .is_err()
                    {
                        return Ok(read_truthful_close_outcome(
                            store,
                            &req.close_id,
                            Some(operation_id),
                            REASON_CLOSE_UNKNOWN,
                            &detail,
                        ));
                    }
                    Ok(PositionCloseOutcome::Unknown {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                        reason_detail: detail,
                    })
                }
                Err(detail) => {
                    if store
                        .record_position_close_event(
                            &req.close_id,
                            PositionCloseState::Unknown,
                            poll_event_kind,
                            Some(&operation_id),
                            REASON_CLOSE_UNKNOWN,
                            &detail,
                            &req.actor,
                            clock,
                        )
                        .is_err()
                    {
                        return Ok(read_truthful_close_outcome(
                            store,
                            &req.close_id,
                            Some(operation_id),
                            REASON_CLOSE_UNKNOWN,
                            &detail,
                        ));
                    }
                    Ok(PositionCloseOutcome::Unknown {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                        reason_detail: detail,
                    })
                }
            }
        }
        Ok(MutationOutcome::Rejected { code, message }) => {
            let detail = format!("close rejected code={code}: {message}");
            if store
                .record_position_close_event(
                    &req.close_id,
                    PositionCloseState::Rejected,
                    OrderEventKind::Transition,
                    None,
                    REASON_CLOSE_REJECTED,
                    &detail,
                    &req.actor,
                    clock,
                )
                .is_err()
            {
                if store
                    .current_position_close_state(&req.close_id)
                    .ok()
                    .flatten()
                    == Some(PositionCloseState::Unknown)
                {
                    let _ = store.record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Rejected,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_CLOSE_REJECTED,
                        &detail,
                        &req.actor,
                        clock,
                    );
                }
                return Ok(read_truthful_close_outcome(
                    store,
                    &req.close_id,
                    None,
                    REASON_CLOSE_REJECTED,
                    &detail,
                ));
            }
            Ok(PositionCloseOutcome::Rejected {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_REJECTED.to_string(),
                reason_detail: detail,
            })
        }
        Ok(MutationOutcome::Unknown { reason }) => {
            let detail = format!("close outcome unknown: {reason}");
            if store
                .record_position_close_event(
                    &req.close_id,
                    PositionCloseState::Unknown,
                    OrderEventKind::Transition,
                    None,
                    REASON_CLOSE_UNKNOWN,
                    &detail,
                    &req.actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_close_outcome(
                    store,
                    &req.close_id,
                    None,
                    REASON_CLOSE_UNKNOWN,
                    &detail,
                ));
            }
            Ok(PositionCloseOutcome::Unknown {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
        Err(err) => {
            if let Some((reason_code, detail)) = pre_send_error_reason(&err) {
                if store
                    .record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Rejected,
                        OrderEventKind::Transition,
                        None,
                        reason_code,
                        &detail,
                        &req.actor,
                        clock,
                    )
                    .is_err()
                {
                    if store
                        .current_position_close_state(&req.close_id)
                        .ok()
                        .flatten()
                        == Some(PositionCloseState::Unknown)
                    {
                        let _ = store.record_position_close_event(
                            &req.close_id,
                            PositionCloseState::Rejected,
                            OrderEventKind::Reconciliation,
                            None,
                            reason_code,
                            &detail,
                            &req.actor,
                            clock,
                        );
                    }
                    return Ok(read_truthful_close_outcome(
                        store,
                        &req.close_id,
                        None,
                        reason_code,
                        &detail,
                    ));
                }
                return Ok(PositionCloseOutcome::Rejected {
                    close_id: req.close_id.clone(),
                    reason_code: reason_code.to_string(),
                    reason_detail: detail,
                });
            }
            let detail = format!("close_position error: {err}");
            if store
                .record_position_close_event(
                    &req.close_id,
                    PositionCloseState::Unknown,
                    OrderEventKind::Transition,
                    None,
                    REASON_CLOSE_UNKNOWN,
                    &detail,
                    &req.actor,
                    clock,
                )
                .is_err()
            {
                return Ok(read_truthful_close_outcome(
                    store,
                    &req.close_id,
                    None,
                    REASON_CLOSE_UNKNOWN,
                    &detail,
                ));
            }
            Ok(PositionCloseOutcome::Unknown {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
    }
}

/// Compares strictly local engine clock timestamps (`Clock::now()`, `submitted_at`, and
/// `snapshot_observed_at` recorded by the engine when reading the snapshot) — never broker clock.
fn validate_fresh_snapshot_and_elapsed(
    submitted_at: DateTime<Utc>,
    snapshot_observed_at: DateTime<Utc>,
    min_elapsed_since_submit_secs: i64,
    clock: &dyn Clock,
) -> DomainResult<()> {
    if min_elapsed_since_submit_secs <= 0 {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIN_ELAPSED_NOT_MET}: min_elapsed_since_submit_secs must be > 0"
        )));
    }
    let now = clock.now();
    let age_secs = (now - snapshot_observed_at).num_seconds();
    if snapshot_observed_at > now || age_secs > MAX_USER_RESOLUTION_SNAPSHOT_AGE_SECS {
        return Err(DomainError::ValidationError(format!(
            "{REASON_STALE_SNAPSHOT}: snapshot age {age_secs}s outside 0..={MAX_USER_RESOLUTION_SNAPSHOT_AGE_SECS}s"
        )));
    }
    let elapsed_secs = (now - submitted_at).num_seconds();
    if elapsed_secs < min_elapsed_since_submit_secs {
        return Err(DomainError::ValidationError(format!(
            "{REASON_MIN_ELAPSED_NOT_MET}: elapsed {elapsed_secs}s < required {min_elapsed_since_submit_secs}s"
        )));
    }
    Ok(())
}

/// Resolves an `UNKNOWN` open order or `UNKNOWN` close request based on explicit human judgment
/// validated against a fresh (`<= 30s`) non-contradicting snapshot (`P21-02-A4`).
/// Never sends any broker request.
pub fn resolve_unknown_by_user(
    store: &mut SqliteMarketStore,
    request: &ResolveUnknownByUserRequest,
    snapshot: &TradingSnapshot,
    clock: &dyn Clock,
) -> DomainResult<UserResolutionOutcome> {
    match request {
        ResolveUnknownByUserRequest::Order(req) => {
            resolve_unknown_order_by_user(store, req, snapshot, clock)
        }
        ResolveUnknownByUserRequest::Close(req) => {
            resolve_unknown_close_by_user(store, req, snapshot, clock)
        }
    }
}

pub fn resolve_unknown_order_by_user(
    store: &mut SqliteMarketStore,
    req: &ResolveUnknownOrderByUserRequest,
    snapshot: &TradingSnapshot,
    clock: &dyn Clock,
) -> DomainResult<UserResolutionOutcome> {
    let actor = validate_human_resolution_actor(req.actor_origin, &req.actor)?;
    let reason_detail = validate_non_empty_text("reason_detail", &req.reason_detail)?;

    let current = store.current_order_state(&req.order_id)?;
    if current != Some(OrderLifecycleState::Unknown) {
        return Err(DomainError::ValidationError(format!(
            "order '{}' must be in UNKNOWN state for user resolution, got {:?}",
            req.order_id, current
        )));
    }
    let order_req = store.get_order_request(&req.order_id)?.ok_or_else(|| {
        DomainError::ValidationError(format!("order '{}' not found", req.order_id))
    })?;
    let submission = store.get_order_submission(&req.order_id)?;
    let submitted_at = store
        .latest_submitted_at_for_order(&req.order_id)?
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "order '{}' has no submitted timestamp for elapsed check",
                req.order_id
            ))
        })?;
    let baseline_set: BTreeSet<String> = submission
        .as_ref()
        .map(|s| s.baseline_position_ids.iter().cloned().collect())
        .unwrap_or_default();

    validate_fresh_snapshot_and_elapsed(
        submitted_at,
        req.snapshot_observed_at,
        req.min_elapsed_since_submit_secs,
        clock,
    )?;

    let claimed_other = store.claimed_broker_position_ids_excluding_order(&req.order_id)?;

    match &req.choice {
        UserUnknownOrderChoice::Filled { broker_position_id } => {
            let pid = validate_non_empty_text("broker_position_id", broker_position_id)?;
            let expected_side = direction_to_side(order_req.direction);
            let Some(pos) = snapshot
                .positions
                .iter()
                .find(|p| p.position_id == pid && p.state == PositionState::Open)
            else {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_SNAPSHOT_CONTRADICTS_CHOICE}: position_id='{pid}' is not open in current snapshot"
                )));
            };
            if baseline_set.contains(&pid)
                || claimed_other.contains(&pid)
                || pos.instrument != order_req.symbol
                || pos.direction != expected_side
                || pos.volume != order_req.requested_volume
            {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_SNAPSHOT_CONTRADICTS_CHOICE}: position_id='{pid}' does not match order attributes or is already claimed/baseline"
                )));
            }
            let (sl_ok, sl_order_id) =
                has_valid_stop_loss(snapshot, &pos.position_id, order_req.stop_loss);
            if sl_ok {
                let detail = format!("user resolved FILLED position_id={pid}: {reason_detail}");
                store.finalize_order_filled_protected_atomically(
                    &req.order_id,
                    None,
                    &pid,
                    sl_order_id.as_deref(),
                    OrderEventKind::Reconciliation,
                    REASON_USER_RESOLVED_FILLED,
                    &detail,
                    &actor,
                    clock,
                )?;
                Ok(UserResolutionOutcome::OrderFilled {
                    order_id: req.order_id.clone(),
                    broker_position_id: pid,
                    protection: ProtectionStatus::Protected,
                })
            } else {
                // FR-RISK-21: user confirming FILLED without SL triggers alarm + kill switch atomically!
                let detail = format!(
                    "user resolved FILLED position_id={pid} WITHOUT matching SL (expected {}): {reason_detail}",
                    order_req.stop_loss
                );
                store.finalize_order_filled_unprotected_atomically(
                    &req.order_id,
                    &order_req.account_id,
                    None,
                    &pid,
                    sl_order_id.as_deref(),
                    OrderEventKind::Reconciliation,
                    REASON_UNPROTECTED_POSITION_MISSING_SL,
                    &detail,
                    &actor,
                    clock,
                )?;
                Ok(UserResolutionOutcome::OrderFilled {
                    order_id: req.order_id.clone(),
                    broker_position_id: pid,
                    protection: ProtectionStatus::Unprotected,
                })
            }
        }
        UserUnknownOrderChoice::NotFilled => {
            let matching_new =
                match_new_open_positions(snapshot, &order_req, &baseline_set, &claimed_other);
            if !matching_new.is_empty() {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_SNAPSHOT_CONTRADICTS_CHOICE}: snapshot contains {} matching new open position(s)",
                    matching_new.len()
                )));
            }
            let detail = format!("user resolved NOT_FILLED: {reason_detail}");
            store.record_order_event(
                &req.order_id,
                OrderLifecycleState::Rejected,
                OrderEventKind::Reconciliation,
                None,
                REASON_USER_RESOLVED_NOT_FILLED,
                &detail,
                &actor,
                clock,
            )?;
            Ok(UserResolutionOutcome::OrderRejected {
                order_id: req.order_id.clone(),
            })
        }
    }
}

pub fn resolve_unknown_close_by_user(
    store: &mut SqliteMarketStore,
    req: &ResolveUnknownCloseByUserRequest,
    snapshot: &TradingSnapshot,
    clock: &dyn Clock,
) -> DomainResult<UserResolutionOutcome> {
    let actor = validate_human_resolution_actor(req.actor_origin, &req.actor)?;
    let reason_detail = validate_non_empty_text("reason_detail", &req.reason_detail)?;

    let current = store.current_position_close_state(&req.close_id)?;
    if current != Some(PositionCloseState::Unknown) {
        return Err(DomainError::ValidationError(format!(
            "close '{}' must be in UNKNOWN state for user resolution, got {:?}",
            req.close_id, current
        )));
    }
    let close_req = store
        .get_position_close_request(&req.close_id)?
        .ok_or_else(|| {
            DomainError::ValidationError(format!("close '{}' not found", req.close_id))
        })?;

    validate_fresh_snapshot_and_elapsed(
        close_req.created_at,
        req.snapshot_observed_at,
        req.min_elapsed_since_submit_secs,
        clock,
    )?;

    let open_pos = snapshot
        .positions
        .iter()
        .find(|p| p.position_id == close_req.broker_position_id && p.state == PositionState::Open);
    let is_full_close = close_req.requested_volume.is_none()
        || close_req.requested_volume == Some(close_req.baseline_position_volume);

    match req.choice {
        UserUnknownCloseChoice::Closed => {
            let consistent = if is_full_close {
                open_pos.is_none()
            } else {
                let req_vol = close_req.requested_volume.expect("checked non-None");
                open_pos.is_some_and(|p| p.volume <= close_req.baseline_position_volume - req_vol)
            };
            if !consistent {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_SNAPSHOT_CONTRADICTS_CHOICE}: snapshot contradicts CLOSED for close '{}' (position_id={})",
                    req.close_id, close_req.broker_position_id
                )));
            }
            let detail = format!("user resolved close CLOSED: {reason_detail}");
            store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Closed,
                OrderEventKind::Reconciliation,
                None,
                REASON_USER_RESOLVED_CLOSED,
                &detail,
                &actor,
                clock,
            )?;
            Ok(UserResolutionOutcome::CloseClosed {
                close_id: req.close_id.clone(),
            })
        }
        UserUnknownCloseChoice::NotClosed => {
            let consistent = match open_pos {
                Some(p) => p.volume >= close_req.baseline_position_volume,
                None => false,
            };
            if !consistent {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_SNAPSHOT_CONTRADICTS_CHOICE}: snapshot shows position_id={} missing or reduced; contradicts NOT_CLOSED",
                    close_req.broker_position_id
                )));
            }
            let detail = format!("user resolved close NOT_CLOSED: {reason_detail}");
            store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Rejected,
                OrderEventKind::Reconciliation,
                None,
                REASON_USER_RESOLVED_NOT_CLOSED,
                &detail,
                &actor,
                clock,
            )?;
            Ok(UserResolutionOutcome::CloseRejected {
                close_id: req.close_id.clone(),
            })
        }
    }
}

/// Thin production boundary forwarding stop-loss tightening to [`ExecutionAdapter::tighten_stop_loss`]
/// so `apps/worker/src/orders.rs` remains the sole module invoking broker mutation methods (`P21-02` c10).
pub fn tighten_manual_stop_loss(
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    new_stop_loss: Decimal,
    side: Side,
    current_stop_loss: Decimal,
    idempotency_key: &str,
) -> Result<MutationOutcome, ExecutionError> {
    adapter.tighten_stop_loss(
        order_id,
        new_stop_loss,
        side,
        current_stop_loss,
        idempotency_key,
    )
}
