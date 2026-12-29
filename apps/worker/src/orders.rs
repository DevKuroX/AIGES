//! Engine-host order sender, crash recovery, reconciliation, and position closing (`P21-02` / `P2-E1`).
//!
//! Mandatory execution order for [`submit_manual_order`]:
//! 1. Atomically consume the single-use token and transition `PROPOSED -> AUTHORIZED`.
//! 2. Re-check pre-send gates (`P15-01-A5`, `P15-01-A6`), derive idempotency key from
//!    `order_id`, write `order_submissions`, and commit `AUTHORIZED -> SUBMITTED` **before**
//!    calling the broker adapter.
//! 3. Invoke `ExecutionAdapter::open_position` **exactly once** (no automatic retries).
//! 4. Record the broker outcome truthfully:
//!    - `Accepted` -> record `operation_id`, poll `operation_status` until terminal or timeout.
//!    - `Confirmed` -> verify snapshot (position present, volume & SL match). Missing SL marks
//!      protection `UNPROTECTED`, logs a `PROTECTION_ALARM`, and activates the account kill
//!      switch automatically (`FR-RISK-21`).
//!    - `Rejected` -> `REJECTED`.
//!    - `Unknown`, timeout, or unexpected transport error -> `UNKNOWN` (blocks the account).
//!
//! No DB write failure after step 3 ever triggers a resend.
//! Pending entry order cancellation (`FR-RISK-11`) is not applicable in this batch because
//! only market orders are supported.

use std::collections::BTreeSet;
use std::thread;
use std::time::Duration;

use aiges_domain::{
    Clock, ConsumeAuthorizationTokenRequest, DomainError, DomainResult, KillSwitchScope,
    KillSwitchTriggerSource, NewOrderRequest, OrderBrokerUpdateKind, OrderDirection,
    OrderEventKind, OrderLifecycleState, PositionCloseRequest, PositionCloseState,
    ProtectionStatus, REASON_AUTHORIZATION_MISMATCH, REASON_BROKER_OUTCOME_UNKNOWN,
    REASON_BROKER_REJECTED, REASON_CLOSE_CONFIRMED, REASON_CLOSE_REJECTED, REASON_CLOSE_UNKNOWN,
    REASON_OPERATION_POLL_TIMEOUT, REASON_REAL_ACCOUNT_REJECTED,
    REASON_RECONCILE_AMBIGUOUS_MATCHES, REASON_RECONCILE_FILLED, REASON_RECONCILE_REJECTED,
    REASON_RECONCILE_ZERO_MATCHES, REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
    REASON_UNPROTECTED_POSITION_MISSING_SL,
};
use aiges_execution::{
    ExecutionAdapter, ExecutionError, MutationOutcome, OpenPositionRequest, OperationState,
    OrderState, OrderType, PositionSnapshot, PositionState, Side, TradingSnapshot,
};
use aiges_storage::{PositionCloseGateOutcome, SqliteMarketStore, SubmissionGateOutcome};
use chrono::{DateTime, Duration as ChronoDuration, Utc};

/// Polling and snapshot matching configuration for order submission and reconciliation.
#[derive(Debug, Clone, Copy)]
pub struct SubmitOrderConfig {
    pub poll_interval: Duration,
    pub max_polls: usize,
    pub reconcile_time_tolerance_secs: i64,
}

impl SubmitOrderConfig {
    pub fn new(
        poll_interval: Duration,
        max_polls: usize,
        reconcile_time_tolerance_secs: i64,
    ) -> Self {
        Self {
            poll_interval,
            max_polls,
            reconcile_time_tolerance_secs,
        }
    }
}

/// Truthful result returned by [`submit_manual_order`] or [`submit_authorized_order`].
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

/// Result for one order processed by [`recover_and_reconcile_orders`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationEntry {
    pub order_id: String,
    pub final_state: OrderLifecycleState,
    pub protection: Option<ProtectionStatus>,
    pub reason_code: String,
    pub detail: String,
}

/// Result returned by [`close_manual_position`].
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

/// Deterministic crash/interruption hook points for the `P21-02` SIGKILL PoC (`test-support` only).
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashHookPoint {
    AfterAuthorized,
    AfterSubmittedBeforeSend,
    AfterSendBeforeRecordOutcome,
    AfterOperationAccepted,
    AfterOperationConfirmedBeforeSnapshot,
}

/// Test-only hook invoked at each boundary inside [`submit_manual_order_with_hook`].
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

fn match_open_positions<'a>(
    snapshot: &'a TradingSnapshot,
    order_req: &NewOrderRequest,
    submitted_at: DateTime<Utc>,
    tolerance_secs: i64,
    claimed_positions: &BTreeSet<String>,
) -> Vec<&'a PositionSnapshot> {
    let expected_side = direction_to_side(order_req.direction);
    let earliest = submitted_at - ChronoDuration::seconds(tolerance_secs.max(0));
    snapshot
        .positions
        .iter()
        .filter(|pos| {
            pos.state == PositionState::Open
                && !claimed_positions.contains(&pos.position_id)
                && pos.instrument == order_req.symbol
                && pos.direction == expected_side
                && pos.volume == order_req.requested_volume
                && pos.create_time >= earliest
        })
        .collect()
}

fn has_valid_stop_loss(
    snapshot: &TradingSnapshot,
    position_id: &str,
    expected_sl: aiges_domain::Decimal,
) -> (bool, Option<String>) {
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
    event_kind: OrderEventKind,
    actor: &str,
    tolerance_secs: i64,
    clock: &dyn Clock,
) -> DomainResult<OrderSubmissionOutcome> {
    let claimed = store.claimed_broker_position_ids()?;
    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => {
            let detail = format!("snapshot read failed after confirmed operation: {err}");
            store.record_order_broker_update(
                &order_req.order_id,
                OrderBrokerUpdateKind::ReconcileNote,
                operation_id,
                None,
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                &detail,
                clock,
            )?;
            if event_kind == OrderEventKind::Transition {
                store.record_order_event(
                    &order_req.order_id,
                    OrderLifecycleState::Unknown,
                    OrderEventKind::Transition,
                    None,
                    REASON_BROKER_OUTCOME_UNKNOWN,
                    &detail,
                    actor,
                    clock,
                )?;
            }
            return Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_req.order_id.clone(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            });
        }
    };

    let matches =
        match_open_positions(&snapshot, order_req, submitted_at, tolerance_secs, &claimed);
    if matches.len() != 1 {
        let (reason_code, detail) = if matches.is_empty() {
            (
                REASON_RECONCILE_ZERO_MATCHES,
                "confirmed operation matched 0 open positions in snapshot; keeping UNKNOWN"
                    .to_string(),
            )
        } else {
            (
                REASON_RECONCILE_AMBIGUOUS_MATCHES,
                format!(
                    "confirmed operation matched {} open positions in snapshot; keeping UNKNOWN",
                    matches.len()
                ),
            )
        };
        store.record_order_broker_update(
            &order_req.order_id,
            OrderBrokerUpdateKind::ReconcileNote,
            operation_id,
            None,
            None,
            None,
            ProtectionStatus::Unknown,
            None,
            &detail,
            clock,
        )?;
        if event_kind == OrderEventKind::Transition {
            store.record_order_event(
                &order_req.order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                reason_code,
                &detail,
                actor,
                clock,
            )?;
        }
        return Ok(OrderSubmissionOutcome::Unknown {
            order_id: order_req.order_id.clone(),
            reason_code: reason_code.to_string(),
            reason_detail: detail,
        });
    }

    let pos = matches[0];
    let (sl_ok, sl_order_id) =
        has_valid_stop_loss(&snapshot, &pos.position_id, order_req.stop_loss);
    if sl_ok {
        store.record_order_broker_update(
            &order_req.order_id,
            OrderBrokerUpdateKind::SnapshotVerified,
            operation_id,
            None,
            Some(&pos.position_id),
            sl_order_id.as_deref(),
            ProtectionStatus::Protected,
            None,
            "snapshot confirmed position, volume, and matching stop loss",
            clock,
        )?;
        store.record_order_event(
            &order_req.order_id,
            OrderLifecycleState::Filled,
            event_kind,
            None,
            REASON_RECONCILE_FILLED,
            &format!("filled position_id={} protected with SL", pos.position_id),
            actor,
            clock,
        )?;
        Ok(OrderSubmissionOutcome::Filled {
            order_id: order_req.order_id.clone(),
            broker_position_id: pos.position_id.clone(),
            protection: ProtectionStatus::Protected,
        })
    } else {
        // FR-RISK-21: filled without matching SL -> UNPROTECTED + alarm + account kill switch ON.
        let detail = format!(
            "position_id={} filled WITHOUT matching stop loss (expected {})",
            pos.position_id, order_req.stop_loss
        );
        store.record_order_broker_update(
            &order_req.order_id,
            OrderBrokerUpdateKind::ProtectionAlarm,
            operation_id,
            None,
            Some(&pos.position_id),
            sl_order_id.as_deref(),
            ProtectionStatus::Unprotected,
            Some(REASON_UNPROTECTED_POSITION_MISSING_SL),
            &detail,
            clock,
        )?;
        store.activate_kill_switch(
            &KillSwitchScope::Account(order_req.account_id.clone()),
            KillSwitchTriggerSource::Automatic,
            REASON_UNPROTECTED_POSITION_MISSING_SL,
            &detail,
            actor,
            clock,
        )?;
        store.record_order_event(
            &order_req.order_id,
            OrderLifecycleState::Filled,
            event_kind,
            None,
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

/// Production entrypoint: consumes a single-use token, persists `SUBMITTED` + idempotency key
/// before calling `adapter.open_position` exactly once, polls operation status, verifies
/// stop loss protection via snapshot, and records truthful final state.
#[allow(clippy::too_many_arguments)]
pub fn submit_manual_order(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    order_id: &str,
    consume_req: &ConsumeAuthorizationTokenRequest,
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
            consume_req,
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
            consume_req,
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
    consume_req: &ConsumeAuthorizationTokenRequest,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
    hook: &dyn SubmissionCrashHook,
) -> DomainResult<OrderSubmissionOutcome> {
    let (proof, _auth_ev) = store.consume_authorization_token_and_authorize_order(
        consume_req,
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
    consume_req: &ConsumeAuthorizationTokenRequest,
    open_req: OpenPositionRequest,
    poll_cfg: SubmitOrderConfig,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<OrderSubmissionOutcome> {
    let (proof, _auth_ev) = store.consume_authorization_token_and_authorize_order(
        consume_req,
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

    // Step 1: commit SUBMITTED + idempotency key BEFORE any broker network request.
    let (idempotency_key, submission) =
        match store.begin_order_submission(order_id, actor, clock)? {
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

    // Step 2: send to broker adapter EXACTLY ONCE (never retried on error/timeout/5xx).
    let send_result = adapter.open_position(open_req, proof, &idempotency_key);

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(CrashHookPoint::AfterSendBeforeRecordOutcome, store);

    // Step 3: record broker outcome truthfully.
    let (operation_id, _client_request_id) = match send_result {
        Ok(MutationOutcome::Accepted {
            operation_id,
            client_request_id,
        }) => {
            store.record_order_broker_update(
                order_id,
                OrderBrokerUpdateKind::OperationAccepted,
                Some(&operation_id),
                Some(&client_request_id),
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                "broker accepted open_position request",
                clock,
            )?;
            store.record_order_event(
                order_id,
                OrderLifecycleState::Acknowledged,
                OrderEventKind::Transition,
                None,
                "broker_accepted",
                &format!("operation_id={operation_id}"),
                actor,
                clock,
            )?;
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(CrashHookPoint::AfterOperationAccepted, store);
            (operation_id, client_request_id)
        }
        Ok(MutationOutcome::Rejected { code, message }) => {
            let detail = format!("broker rejected code={code}: {message}");
            store.record_order_event(
                order_id,
                OrderLifecycleState::Rejected,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_REJECTED,
                &detail,
                actor,
                clock,
            )?;
            return Ok(OrderSubmissionOutcome::Rejected {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_REJECTED.to_string(),
                reason_detail: detail,
            });
        }
        Ok(MutationOutcome::Unknown { reason }) => {
            let detail = format!("broker outcome unknown: {reason}");
            store.record_order_event(
                order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_OUTCOME_UNKNOWN,
                &detail,
                actor,
                clock,
            )?;
            return Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            });
        }
        Err(err) => {
            if let Some((reason_code, detail)) = pre_send_error_reason(&err) {
                store.record_order_event(
                    order_id,
                    OrderLifecycleState::Rejected,
                    OrderEventKind::Transition,
                    None,
                    reason_code,
                    &detail,
                    actor,
                    clock,
                )?;
                return Ok(OrderSubmissionOutcome::Rejected {
                    order_id: order_id.to_string(),
                    reason_code: reason_code.to_string(),
                    reason_detail: detail,
                });
            }
            let detail = format!("open_position error: {err}");
            store.record_order_event(
                order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_OUTCOME_UNKNOWN,
                &detail,
                actor,
                clock,
            )?;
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
            store.record_order_broker_update(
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
            )?;
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(CrashHookPoint::AfterOperationConfirmedBeforeSnapshot, store);
            finalize_confirmed_against_snapshot(
                store,
                adapter,
                &order_req,
                Some(&operation_id),
                submission.submitted_at,
                OrderEventKind::Transition,
                actor,
                poll_cfg.reconcile_time_tolerance_secs,
                clock,
            )
        }
        Ok(OperationState::Rejected | OperationState::Failed) => {
            let detail = format!("operation_id={operation_id} ended rejected/failed");
            store.record_order_broker_update(
                order_id,
                OrderBrokerUpdateKind::OperationStatus,
                Some(&operation_id),
                None,
                None,
                None,
                ProtectionStatus::NotApplicable,
                None,
                &detail,
                clock,
            )?;
            store.record_order_event(
                order_id,
                OrderLifecycleState::Rejected,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_REJECTED,
                &detail,
                actor,
                clock,
            )?;
            Ok(OrderSubmissionOutcome::Rejected {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_REJECTED.to_string(),
                reason_detail: detail,
            })
        }
        Ok(OperationState::Pending) => {
            let detail = format!("operation_id={operation_id} still pending after poll timeout");
            store.record_order_broker_update(
                order_id,
                OrderBrokerUpdateKind::OperationStatus,
                Some(&operation_id),
                None,
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                &detail,
                clock,
            )?;
            store.record_order_event(
                order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_OPERATION_POLL_TIMEOUT,
                &detail,
                actor,
                clock,
            )?;
            Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_OPERATION_POLL_TIMEOUT.to_string(),
                reason_detail: detail,
            })
        }
        Err(detail) => {
            store.record_order_broker_update(
                order_id,
                OrderBrokerUpdateKind::OperationStatus,
                Some(&operation_id),
                None,
                None,
                None,
                ProtectionStatus::Unknown,
                None,
                &detail,
                clock,
            )?;
            store.record_order_event(
                order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_BROKER_OUTCOME_UNKNOWN,
                &detail,
                actor,
                clock,
            )?;
            Ok(OrderSubmissionOutcome::Unknown {
                order_id: order_id.to_string(),
                reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
    }
}

/// Runs idempotent startup recovery (`SUBMITTED -> UNKNOWN`) and attempts non-destructive
/// reconciliation for every `UNKNOWN` order belonging to `adapter.internal_account_id()`.
///
/// Rules (`FR-BOT-13`, `FR-RISK-14`):
/// - Never resends any order.
/// - Never concludes "not sent" from an empty snapshot alone (0 matches stay `UNKNOWN`).
/// - Ambiguous matches (>= 2) stay `UNKNOWN` and require explicit user decision.
pub fn recover_and_reconcile_orders(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    actor: &str,
    tolerance_secs: i64,
    clock: &dyn Clock,
) -> DomainResult<Vec<ReconciliationEntry>> {
    let _recovered = store.recover_submitted_orders_on_startup(
        REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
        actor,
        clock,
    )?;

    let ack_ids = store.list_orders_in_state(OrderLifecycleState::Acknowledged)?;
    for order_id in ack_ids {
        let Some(order_req) = store.get_order_request(&order_id)? else {
            continue;
        };
        if order_req.account_id != adapter.internal_account_id() {
            continue;
        }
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

    let unknown_ids = store.list_orders_in_state(OrderLifecycleState::Unknown)?;
    let mut results = Vec::new();
    for order_id in unknown_ids {
        let Some(order_req) = store.get_order_request(&order_id)? else {
            continue;
        };
        if order_req.account_id != adapter.internal_account_id() {
            continue;
        }
        let submitted_at = store
            .get_order_submission(&order_id)?
            .map(|s| s.submitted_at)
            .unwrap_or_else(|| clock.now());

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
                            OrderEventKind::Reconciliation,
                            actor,
                            tolerance_secs,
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
                                protection: Some(ProtectionStatus::Unknown),
                                reason_code,
                                detail: reason_detail,
                            },
                            other => ReconciliationEntry {
                                order_id: order_id.clone(),
                                final_state: OrderLifecycleState::Unknown,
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
                        protection: Some(ProtectionStatus::Unknown),
                        reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                        detail,
                    });
                }
            }
            continue;
        }

        // No operation_id stored: inspect broker snapshot carefully.
        let claimed = store.claimed_broker_position_ids()?;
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
                    protection: Some(ProtectionStatus::Unknown),
                    reason_code: REASON_BROKER_OUTCOME_UNKNOWN.to_string(),
                    detail,
                });
                continue;
            }
        };

        let matches = match_open_positions(
            &snapshot,
            &order_req,
            submitted_at,
            tolerance_secs,
            &claimed,
        );
        match matches.len() {
            1 => {
                let pos = matches[0];
                let (sl_ok, sl_order_id) =
                    has_valid_stop_loss(&snapshot, &pos.position_id, order_req.stop_loss);
                if sl_ok {
                    let detail = format!(
                        "reconciled unique matching position_id={} protected with SL",
                        pos.position_id
                    );
                    store.record_order_broker_update(
                        &order_id,
                        OrderBrokerUpdateKind::SnapshotVerified,
                        None,
                        None,
                        Some(&pos.position_id),
                        sl_order_id.as_deref(),
                        ProtectionStatus::Protected,
                        None,
                        &detail,
                        clock,
                    )?;
                    store.record_order_event(
                        &order_id,
                        OrderLifecycleState::Filled,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_RECONCILE_FILLED,
                        &detail,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Filled,
                        protection: Some(ProtectionStatus::Protected),
                        reason_code: REASON_RECONCILE_FILLED.to_string(),
                        detail,
                    });
                } else {
                    let detail = format!(
                        "reconciled unique position_id={} WITHOUT matching SL (expected {})",
                        pos.position_id, order_req.stop_loss
                    );
                    store.record_order_broker_update(
                        &order_id,
                        OrderBrokerUpdateKind::ProtectionAlarm,
                        None,
                        None,
                        Some(&pos.position_id),
                        sl_order_id.as_deref(),
                        ProtectionStatus::Unprotected,
                        Some(REASON_UNPROTECTED_POSITION_MISSING_SL),
                        &detail,
                        clock,
                    )?;
                    store.activate_kill_switch(
                        &KillSwitchScope::Account(order_req.account_id.clone()),
                        KillSwitchTriggerSource::Automatic,
                        REASON_UNPROTECTED_POSITION_MISSING_SL,
                        &detail,
                        actor,
                        clock,
                    )?;
                    store.record_order_event(
                        &order_id,
                        OrderLifecycleState::Filled,
                        OrderEventKind::Reconciliation,
                        None,
                        REASON_UNPROTECTED_POSITION_MISSING_SL,
                        &detail,
                        actor,
                        clock,
                    )?;
                    results.push(ReconciliationEntry {
                        order_id,
                        final_state: OrderLifecycleState::Filled,
                        protection: Some(ProtectionStatus::Unprotected),
                        reason_code: REASON_UNPROTECTED_POSITION_MISSING_SL.to_string(),
                        detail,
                    });
                }
            }
            0 => {
                // Never infer "not sent" from an empty snapshot alone!
                let detail = "0 matching positions in snapshot; keeping UNKNOWN for user decision"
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
                    protection: Some(ProtectionStatus::Unknown),
                    reason_code: REASON_RECONCILE_ZERO_MATCHES.to_string(),
                    detail,
                });
            }
            n => {
                let detail = format!(
                    "{n} ambiguous matching positions in snapshot; keeping UNKNOWN for user decision"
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
                    protection: Some(ProtectionStatus::Unknown),
                    reason_code: REASON_RECONCILE_AMBIGUOUS_MATCHES.to_string(),
                    detail,
                });
            }
        }
    }
    Ok(results)
}

/// Closes an open position through the same sender (`FR-BOT-29` c):
/// - Succeeds even while global and/or account kill switch is ACTIVE.
/// - Single request, recorded persistently, uncertain result = `UNKNOWN`.
/// - Rejected before send only when account has blocking `SUBMITTED`/`UNKNOWN` orders.
pub fn close_manual_position(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    req: &PositionCloseRequest,
    poll_cfg: SubmitOrderConfig,
    clock: &dyn Clock,
) -> DomainResult<PositionCloseOutcome> {
    let idempotency_key = match store.begin_position_close(req, clock)? {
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

    let outcome = adapter.close_position(
        &req.broker_position_id,
        req.requested_volume,
        &idempotency_key,
    );
    match outcome {
        Ok(MutationOutcome::Accepted { operation_id, .. }) => {
            match poll_operation_until_final(adapter, &operation_id, poll_cfg) {
                Ok(OperationState::Confirmed) => {
                    store.record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Closed,
                        OrderEventKind::Transition,
                        Some(&operation_id),
                        REASON_CLOSE_CONFIRMED,
                        &format!("position_id={} closed", req.broker_position_id),
                        &req.actor,
                        clock,
                    )?;
                    Ok(PositionCloseOutcome::Closed {
                        close_id: req.close_id.clone(),
                        operation_id: Some(operation_id),
                    })
                }
                Ok(OperationState::Rejected | OperationState::Failed) => {
                    let detail = format!("close operation_id={operation_id} rejected/failed");
                    store.record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Rejected,
                        OrderEventKind::Transition,
                        Some(&operation_id),
                        REASON_CLOSE_REJECTED,
                        &detail,
                        &req.actor,
                        clock,
                    )?;
                    Ok(PositionCloseOutcome::Rejected {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_REJECTED.to_string(),
                        reason_detail: detail,
                    })
                }
                Ok(OperationState::Pending) => {
                    let detail =
                        format!("close operation_id={operation_id} still pending after timeout");
                    store.record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Unknown,
                        OrderEventKind::Transition,
                        Some(&operation_id),
                        REASON_CLOSE_UNKNOWN,
                        &detail,
                        &req.actor,
                        clock,
                    )?;
                    Ok(PositionCloseOutcome::Unknown {
                        close_id: req.close_id.clone(),
                        reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                        reason_detail: detail,
                    })
                }
                Err(detail) => {
                    store.record_position_close_event(
                        &req.close_id,
                        PositionCloseState::Unknown,
                        OrderEventKind::Transition,
                        Some(&operation_id),
                        REASON_CLOSE_UNKNOWN,
                        &detail,
                        &req.actor,
                        clock,
                    )?;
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
            store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Rejected,
                OrderEventKind::Transition,
                None,
                REASON_CLOSE_REJECTED,
                &detail,
                &req.actor,
                clock,
            )?;
            Ok(PositionCloseOutcome::Rejected {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_REJECTED.to_string(),
                reason_detail: detail,
            })
        }
        Ok(MutationOutcome::Unknown { reason }) => {
            let detail = format!("close outcome unknown: {reason}");
            store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_CLOSE_UNKNOWN,
                &detail,
                &req.actor,
                clock,
            )?;
            Ok(PositionCloseOutcome::Unknown {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
        Err(err) => {
            if let Some((reason_code, detail)) = pre_send_error_reason(&err) {
                store.record_position_close_event(
                    &req.close_id,
                    PositionCloseState::Rejected,
                    OrderEventKind::Transition,
                    None,
                    reason_code,
                    &detail,
                    &req.actor,
                    clock,
                )?;
                return Ok(PositionCloseOutcome::Rejected {
                    close_id: req.close_id.clone(),
                    reason_code: reason_code.to_string(),
                    reason_detail: detail,
                });
            }
            let detail = format!("close_position error: {err}");
            store.record_position_close_event(
                &req.close_id,
                PositionCloseState::Unknown,
                OrderEventKind::Transition,
                None,
                REASON_CLOSE_UNKNOWN,
                &detail,
                &req.actor,
                clock,
            )?;
            Ok(PositionCloseOutcome::Unknown {
                close_id: req.close_id.clone(),
                reason_code: REASON_CLOSE_UNKNOWN.to_string(),
                reason_detail: detail,
            })
        }
    }
}
