//! Periodic reconciliation engine and startup fail-closed account safety (`P15-02`, `P1-E5`,
//! `FR-BOT-09`, `FR-BOT-13`, `FR-BOT-29`, `FR-RISK-14`, `FR-RISK-18`).
//!
//! One cycle reads one broker snapshot via [`ExecutionAdapter::snapshot`], reconciles any
//! `UNKNOWN` orders/closes via [`crate::orders::recover_and_reconcile_orders`] (never resending),
//! records account equity and enforces K-11 daily/weekly/peak drawdown limits (`>=` triggers
//! persistent account kill switch), compares broker open positions against locally tracked AIGES
//! positions (including SL `<= 0` treated as missing), and commits the entire cycle record
//! atomically (`CLEAN`, `MISMATCH`, or `FAILED`).
//!
//! Pending owner decisions:
//! - `PROPOSED_RECONCILE_INTERVAL_SECS` (`15s`) and `PROPOSED_RECONCILE_MAX_AGE_SECS` (`60s`)
//! - `OD-03` drawdown limits (`DrawdownLimits` has no `Default`; missing config fails closed).
//!
//! Known limitation: deposits and withdrawals affect `equity_observations` peak equity and are
//! not separated from trading PnL in this batch.

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    validate_non_empty_text, validate_safe_id, Clock, Decimal, DomainError, DomainResult,
    DrawdownHorizon, DrawdownLimits, FindingSeverity, OrderDirection, PositionCloseState,
    ReconciliationFindingKind, ReconciliationFindingRecord, ReconciliationRunRecord,
    ReconciliationStatus, REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED,
    REASON_UNPROTECTED_POSITION_MISSING_SL,
};
use aiges_execution::{
    ExecutionAdapter, OrderState, OrderType, PositionState, Side, TradingSnapshot,
};
use aiges_storage::{NewReconciliationFinding, SqliteMarketStore, StopLossChangeState};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::manual_ticket::PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS;
use crate::orders::reconcile_account_orders_periodically;

/// Deterministic crash/interruption hook points for the `P15-02` two-process SIGKILL PoC
/// (`test-support` only).
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSafetyCrashHookPoint {
    AfterEngineRunRegistered,
    AfterUnknownOrdersReconciled,
    AfterSnapshotRead,
    AfterEquityRecordedBeforeReconcileCommit,
    AfterProtectionAlarmBeforeReconcileCommit,
    AfterReconciliationCommitted,
}

/// Test-only hook invoked inside [`run_reconciliation_cycle_with_hook`].
#[cfg(any(test, feature = "test-support"))]
pub trait AccountSafetyCrashHook {
    fn on_point(&self, point: AccountSafetyCrashHookPoint, store: &mut SqliteMarketStore);
}

#[cfg(any(test, feature = "test-support"))]
struct NoopAccountSafetyCrashHook;

#[cfg(any(test, feature = "test-support"))]
impl AccountSafetyCrashHook for NoopAccountSafetyCrashHook {
    fn on_point(&self, _point: AccountSafetyCrashHookPoint, _store: &mut SqliteMarketStore) {}
}

/// Result returned by one periodic reconciliation cycle (`P15-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationCycleReport {
    pub run: ReconciliationRunRecord,
    pub findings: Vec<ReconciliationFindingRecord>,
    pub closed_at_broker_positions: Vec<String>,
    pub triggered_drawdown_horizons: Vec<DrawdownHorizon>,
    pub kill_switch_event_seq: Option<i64>,
    pub protection_alarms_raised: usize,
}

fn side_to_direction(side: Side) -> OrderDirection {
    match side {
        Side::Buy => OrderDirection::Long,
        Side::Sell => OrderDirection::Short,
    }
}

/// Resolves `REQUESTED`/`UNCERTAIN` stop-loss changes using the broker snapshot (`P21-04-FIX` A2,
/// `P21-04-FIX2` A9).
/// - broker SL == requested -> append `CONFIRMED` immediately
/// - broker SL == previous  -> hold as unresolved (`MISMATCH`, blocks entry) until
///   `PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS` (30s) have elapsed since request, then append `REJECTED`
/// - anything else          -> leave unresolved so reconciliation reports `MISMATCH`
fn resolve_unresolved_stop_loss_changes(
    store: &mut SqliteMarketStore,
    account_id: &str,
    snapshot: &TradingSnapshot,
    observed_at: DateTime<Utc>,
    findings: &mut Vec<NewReconciliationFinding>,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<()> {
    for change in store.list_unresolved_stop_loss_changes(account_id)? {
        let Some(broker_sl) = effective_broker_stop_loss(snapshot, &change.broker_position_id)
        else {
            continue;
        };
        let (state, reason_code, reason_detail) = if broker_sl == change.requested_stop_loss {
            (
                StopLossChangeState::Confirmed,
                "tighten_confirmed_from_broker",
                format!(
                    "broker SL {} equals requested {}",
                    broker_sl, change.requested_stop_loss
                ),
            )
        } else if broker_sl == change.previous_stop_loss {
            let requested_at = store
                .list_position_stop_loss_changes_for_key(account_id, &change.client_request_key)?
                .first()
                .map(|r| r.recorded_at)
                .unwrap_or(change.recorded_at);
            let elapsed = observed_at - requested_at;
            if elapsed < chrono::Duration::seconds(PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS) {
                findings.push(NewReconciliationFinding {
                    finding_kind: ReconciliationFindingKind::VolumeOrSlMismatch,
                    broker_position_id: Some(change.broker_position_id.clone()),
                    order_id: None,
                    severity: FindingSeverity::Mismatch,
                    detail: format!(
                        "stop-loss change '{}' still unresolved after {}s (< {}s); broker SL {} still equals previous {}",
                        change.client_request_key,
                        elapsed.num_seconds().max(0),
                        PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS,
                        broker_sl,
                        change.previous_stop_loss
                    ),
                });
                continue;
            }
            (
                StopLossChangeState::Rejected,
                "tighten_not_applied",
                format!(
                    "broker SL {} still equals previous {} after {}s",
                    broker_sl,
                    change.previous_stop_loss,
                    elapsed.num_seconds()
                ),
            )
        } else {
            continue;
        };
        store.append_position_stop_loss_change(
            account_id,
            &change.broker_position_id,
            &change.client_request_key,
            &change.sl_order_id,
            change.requested_stop_loss,
            change.previous_stop_loss,
            state,
            change.operation_id.as_deref(),
            reason_code,
            &reason_detail,
            actor,
            clock,
        )?;
    }
    Ok(())
}

/// Returns the effective active stop loss for `position_id`, treating missing, `0`, or
/// negative values strictly as `None` (Exness reports removed SL as `0`).
pub fn effective_broker_stop_loss(
    snapshot: &TradingSnapshot,
    position_id: &str,
) -> Option<Decimal> {
    snapshot.orders.iter().find_map(|ord| {
        if ord.order_type == OrderType::Sltp
            && ord.position_id.as_deref() == Some(position_id)
            && !matches!(ord.state, OrderState::Cancelled | OrderState::Rejected)
        {
            match ord.stop_loss_price {
                Some(sl) if sl > Decimal::ZERO => Some(sl),
                _ => None,
            }
        } else {
            None
        }
    })
}

/// Validates mandatory drawdown limits without any hidden default (`OD-03`, `FR-RISK-18`).
pub fn resolve_drawdown_limits(
    limits: Option<&DrawdownLimits>,
) -> Result<&DrawdownLimits, &'static str> {
    match limits {
        Some(l) => Ok(l),
        None => Err(REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED),
    }
}

/// Records a `FAILED` reconciliation run when the broker adapter cannot be constructed or read
/// before entering the snapshot comparison loop (fail-closed, keeps entries blocked).
#[allow(clippy::too_many_arguments)]
pub fn record_failed_reconciliation_cycle(
    store: &mut SqliteMarketStore,
    reconcile_id: &str,
    account_id: &str,
    engine_run_id: &str,
    drawdown_limits_configured: bool,
    finding_kind: ReconciliationFindingKind,
    detail: &str,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<ReconciliationCycleReport> {
    let detail = validate_non_empty_text("detail", detail)?;
    let findings = vec![NewReconciliationFinding {
        finding_kind,
        broker_position_id: None,
        order_id: None,
        severity: FindingSeverity::Critical,
        detail: detail.clone(),
    }];
    let (run, stored_findings) = store.record_reconciliation_cycle_atomically(
        reconcile_id,
        account_id,
        engine_run_id,
        ReconciliationStatus::Failed,
        drawdown_limits_configured,
        0,
        &detail,
        clock.now(),
        &findings,
        &[],
        actor,
        clock,
    )?;
    Ok(ReconciliationCycleReport {
        run,
        findings: stored_findings,
        closed_at_broker_positions: Vec::new(),
        triggered_drawdown_horizons: Vec::new(),
        kill_switch_event_seq: None,
        protection_alarms_raised: 0,
    })
}

/// Production entrypoint for one periodic reconciliation cycle (`FR-RISK-14`, `FR-RISK-18`,
/// `FR-BOT-13`, `P15-02`).
#[allow(clippy::too_many_arguments)]
pub fn run_reconciliation_cycle(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    reconcile_id: &str,
    account_id: &str,
    engine_run_id: &str,
    drawdown_limits: Option<&DrawdownLimits>,
    actor: &str,
    clock: &dyn Clock,
) -> DomainResult<ReconciliationCycleReport> {
    #[cfg(any(test, feature = "test-support"))]
    {
        run_reconciliation_cycle_with_hook(
            store,
            adapter,
            reconcile_id,
            account_id,
            engine_run_id,
            drawdown_limits,
            actor,
            clock,
            &NoopAccountSafetyCrashHook,
        )
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        run_reconciliation_cycle_inner(
            store,
            adapter,
            reconcile_id,
            account_id,
            engine_run_id,
            drawdown_limits,
            actor,
            clock,
        )
    }
}

/// Test-support entrypoint with deterministic crash hooks for the `P15-02` SIGKILL PoC.
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::too_many_arguments)]
pub fn run_reconciliation_cycle_with_hook(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    reconcile_id: &str,
    account_id: &str,
    engine_run_id: &str,
    drawdown_limits: Option<&DrawdownLimits>,
    actor: &str,
    clock: &dyn Clock,
    hook: &dyn AccountSafetyCrashHook,
) -> DomainResult<ReconciliationCycleReport> {
    run_reconciliation_cycle_inner(
        store,
        adapter,
        reconcile_id,
        account_id,
        engine_run_id,
        drawdown_limits,
        actor,
        clock,
        hook,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_reconciliation_cycle_inner(
    store: &mut SqliteMarketStore,
    adapter: &dyn ExecutionAdapter,
    reconcile_id: &str,
    account_id: &str,
    engine_run_id: &str,
    drawdown_limits: Option<&DrawdownLimits>,
    actor: &str,
    clock: &dyn Clock,
    #[cfg(any(test, feature = "test-support"))] hook: &dyn AccountSafetyCrashHook,
) -> DomainResult<ReconciliationCycleReport> {
    let reconcile_id = validate_safe_id("reconcile_id", reconcile_id)?;
    let account_id = validate_safe_id("account_id", account_id)?;
    let engine_run_id = validate_safe_id("engine_run_id", engine_run_id)?;
    let actor = validate_non_empty_text("actor", actor)?;

    // 1. Refuse stale engine_run_id so only the active engine process can commit cycles.
    match store.latest_engine_run()? {
        Some(ref latest) if latest.run_id == engine_run_id => {}
        Some(latest) => {
            return Err(DomainError::ValidationError(format!(
                "engine_run_id '{engine_run_id}' does not match latest run '{}'",
                latest.run_id
            )));
        }
        None => {
            return Err(DomainError::ValidationError(
                "no engine_runs row recorded; call register_engine_run first".to_string(),
            ));
        }
    }

    // 2. Fail closed if drawdown limits config is missing (`OD-03`, no defaults).
    let limits = match resolve_drawdown_limits(drawdown_limits) {
        Ok(l) => {
            l.validate()?;
            l
        }
        Err(reason_code) => {
            return record_failed_reconciliation_cycle(
                store,
                &reconcile_id,
                &account_id,
                &engine_run_id,
                false,
                ReconciliationFindingKind::DrawdownLimitsNotConfigured,
                &format!(
                    "{reason_code}: drawdown limits config is required before entries may open"
                ),
                &actor,
                clock,
            );
        }
    };

    // 3. Reconcile UNKNOWN orders/closes and abandoned dispatches ONLY for this account
    // (`P15-02-A1`/`A2`, Kriteria 3). Live in-flight orders/closes are left untouched and reported
    // so new entries stay blocked without disturbing the active dispatcher.
    let periodic = reconcile_account_orders_periodically(
        store,
        adapter,
        &account_id,
        &engine_run_id,
        &actor,
        clock,
    )?;
    let mut findings: Vec<NewReconciliationFinding> = Vec::new();
    for oid in periodic.in_flight_order_ids {
        findings.push(NewReconciliationFinding {
            finding_kind: ReconciliationFindingKind::OrderInFlight,
            broker_position_id: None,
            order_id: Some(oid.clone()),
            severity: FindingSeverity::Mismatch,
            detail: format!(
                "order_id={oid} is actively in flight; left untouched, entries blocked"
            ),
        });
    }
    for cid in periodic.in_flight_close_ids {
        findings.push(NewReconciliationFinding {
            finding_kind: ReconciliationFindingKind::CloseInFlight,
            broker_position_id: None,
            order_id: Some(cid.clone()),
            severity: FindingSeverity::Mismatch,
            detail: format!(
                "close_id={cid} is actively in flight; left untouched, entries blocked"
            ),
        });
    }
    for entry in periodic.entries {
        if entry.final_state == aiges_domain::OrderLifecycleState::Unknown
            || entry.close_state == Some(PositionCloseState::Unknown)
        {
            findings.push(NewReconciliationFinding {
                finding_kind: ReconciliationFindingKind::UnknownOrderUnresolved,
                broker_position_id: None,
                order_id: Some(entry.order_id),
                severity: FindingSeverity::Mismatch,
                detail: format!(
                    "unresolved UNKNOWN order/close: {} ({})",
                    entry.reason_code, entry.detail
                ),
            });
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(
        AccountSafetyCrashHookPoint::AfterUnknownOrdersReconciled,
        store,
    );

    // 4. Read one broker snapshot; unreadable broker => FAILED (keeps entries blocked).
    let observed_at = clock.now();
    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => {
            return record_failed_reconciliation_cycle(
                store,
                &reconcile_id,
                &account_id,
                &engine_run_id,
                true,
                ReconciliationFindingKind::BrokerReadFailed,
                &format!("broker snapshot read failed: {err}"),
                &actor,
                clock,
            );
        }
    };

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(AccountSafetyCrashHookPoint::AfterSnapshotRead, store);

    // 5. Record equity observation and evaluate K-11 daily/weekly/peak drawdown BEFORE
    // committing reconciliation_runs so a breached kill switch is durable even on crash.
    let eq_outcome = store.record_equity_and_check_drawdown(
        &account_id,
        None,
        snapshot.account_state.equity,
        snapshot.account_state.balance,
        snapshot.account_state.used_margin,
        observed_at,
        limits,
        &actor,
        clock,
    )?;

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(
        AccountSafetyCrashHookPoint::AfterEquityRecordedBeforeReconcileCommit,
        store,
    );

    // 6. P21-04-FIX A2 / P21-04-FIX2 A9: resolve unresolved (REQUESTED/UNCERTAIN) stop-loss
    //    changes from the broker snapshot BEFORE comparing local expectations against the broker.
    resolve_unresolved_stop_loss_changes(
        store,
        &account_id,
        &snapshot,
        observed_at,
        &mut findings,
        &actor,
        clock,
    )?;
    let local_positions = store.list_locally_open_aiges_positions(&account_id)?;
    let open_broker_positions: BTreeMap<&str, _> = snapshot
        .positions
        .iter()
        .filter(|p| p.state == PositionState::Open)
        .map(|p| (p.position_id.as_str(), p))
        .collect();
    let local_ids: BTreeSet<&str> = local_positions
        .iter()
        .map(|p| p.broker_position_id.as_str())
        .collect();

    let mut closed_at_broker_positions: Vec<String> = Vec::new();
    let mut protection_alarms_raised: usize = 0;

    for tracked in &local_positions {
        let Some(broker_pos) = open_broker_positions.get(tracked.broker_position_id.as_str())
        else {
            // Two-consecutive-snapshot rule: first absence = MISMATCH; second = CLOSED_AT_BROKER.
            let missing_before = store.was_position_missing_once_in_prev_snapshot(
                &account_id,
                &tracked.broker_position_id,
            )?;
            if missing_before {
                closed_at_broker_positions.push(tracked.broker_position_id.clone());
                findings.push(NewReconciliationFinding {
                    finding_kind: ReconciliationFindingKind::LocalPositionClosedAtBroker,
                    broker_position_id: Some(tracked.broker_position_id.clone()),
                    order_id: Some(tracked.order_id.clone()),
                    severity: FindingSeverity::Info,
                    detail: format!(
                        "position_id={} absent in two consecutive snapshots; recorded CLOSED_AT_BROKER without fabricating cause or PnL",
                        tracked.broker_position_id
                    ),
                });
            } else {
                findings.push(NewReconciliationFinding {
                    finding_kind: ReconciliationFindingKind::LocalPositionMissingOnce,
                    broker_position_id: Some(tracked.broker_position_id.clone()),
                    order_id: Some(tracked.order_id.clone()),
                    severity: FindingSeverity::Mismatch,
                    detail: format!(
                        "locally open position_id={} missing from broker snapshot (1st consecutive observation)",
                        tracked.broker_position_id
                    ),
                });
            }
            continue;
        };

        let broker_dir = side_to_direction(broker_pos.direction);
        let actual_sl = effective_broker_stop_loss(&snapshot, &broker_pos.position_id);
        let Some(sl_price) = actual_sl else {
            // Missing or <= 0 SL triggers atomic PROTECTION_ALARM + account kill switch once per
            // active kill switch cycle (`P15-02-A5`). Re-triggers after user deactivation if SL
            // remains missing.
            let detail = format!(
                "AIGES position_id={} (order_id={}) has missing or non-positive SL at broker (expected {}); activating account kill switch",
                broker_pos.position_id, tracked.order_id, tracked.expected_stop_loss
            );
            if store
                .record_unprotected_alarm_if_needed_atomically(
                    &tracked.order_id,
                    &account_id,
                    None,
                    &broker_pos.position_id,
                    None,
                    REASON_UNPROTECTED_POSITION_MISSING_SL,
                    &detail,
                    &actor,
                    clock,
                )?
                .is_some()
            {
                protection_alarms_raised += 1;
            }
            findings.push(NewReconciliationFinding {
                finding_kind: ReconciliationFindingKind::UnprotectedAigesPosition,
                broker_position_id: Some(broker_pos.position_id.clone()),
                order_id: Some(tracked.order_id.clone()),
                severity: FindingSeverity::Critical,
                detail,
            });
            #[cfg(any(test, feature = "test-support"))]
            hook.on_point(
                AccountSafetyCrashHookPoint::AfterProtectionAlarmBeforeReconcileCommit,
                store,
            );
            continue;
        };

        let mut diffs = Vec::new();
        if broker_dir != tracked.expected_direction {
            diffs.push(format!(
                "direction local={} broker={}",
                tracked.expected_direction.as_str(),
                broker_dir.as_str()
            ));
        }
        if broker_pos.volume != tracked.expected_volume {
            diffs.push(format!(
                "volume local={} broker={}",
                tracked.expected_volume, broker_pos.volume
            ));
        }
        if sl_price != tracked.expected_stop_loss {
            diffs.push(format!(
                "stop_loss local={} broker={}",
                tracked.expected_stop_loss, sl_price
            ));
        }
        if !diffs.is_empty() {
            findings.push(NewReconciliationFinding {
                finding_kind: ReconciliationFindingKind::VolumeOrSlMismatch,
                broker_position_id: Some(broker_pos.position_id.clone()),
                order_id: Some(tracked.order_id.clone()),
                severity: FindingSeverity::Mismatch,
                detail: format!(
                    "position_id={} diverges from local record: {}",
                    broker_pos.position_id,
                    diffs.join(", ")
                ),
            });
        }
    }

    // Check broker positions not in active local_positions.
    for (pos_id, broker_pos) in &open_broker_positions {
        if local_ids.contains(pos_id) {
            continue;
        }
        // P15-02-A4: an AIGES position still open at the broker MUST always keep its SL guard
        // even if local net volume reached <= 0, and must never be treated as an external position.
        if let Some((aiges_order_id, expected_sl)) =
            store.find_filled_aiges_order_for_position(&account_id, pos_id)?
        {
            if effective_broker_stop_loss(&snapshot, pos_id).is_none() {
                let detail = format!(
                    "AIGES position_id={pos_id} (order_id={aiges_order_id}) still open at broker with missing or non-positive SL (expected {expected_sl}); activating account kill switch"
                );
                if store
                    .record_unprotected_alarm_if_needed_atomically(
                        &aiges_order_id,
                        &account_id,
                        None,
                        pos_id,
                        None,
                        REASON_UNPROTECTED_POSITION_MISSING_SL,
                        &detail,
                        &actor,
                        clock,
                    )?
                    .is_some()
                {
                    protection_alarms_raised += 1;
                }
                findings.push(NewReconciliationFinding {
                    finding_kind: ReconciliationFindingKind::UnprotectedAigesPosition,
                    broker_position_id: Some((*pos_id).to_string()),
                    order_id: Some(aiges_order_id),
                    severity: FindingSeverity::Critical,
                    detail,
                });
            } else {
                findings.push(NewReconciliationFinding {
                    finding_kind: ReconciliationFindingKind::VolumeOrSlMismatch,
                    broker_position_id: Some((*pos_id).to_string()),
                    order_id: Some(aiges_order_id),
                    severity: FindingSeverity::Mismatch,
                    detail: format!(
                        "AIGES position_id={pos_id} diverges from local record: volume local=0 broker={}",
                        broker_pos.volume
                    ),
                });
            }
            continue;
        }
        let broker_dir = side_to_direction(broker_pos.direction);
        let ack_matches = match store.latest_external_ack_for_position(&account_id, pos_id)? {
            Some(ack) => ack.direction == Some(broker_dir) && ack.volume == Some(broker_pos.volume),
            None => false,
        };
        if !ack_matches {
            findings.push(NewReconciliationFinding {
                finding_kind: ReconciliationFindingKind::UnknownBrokerPosition,
                broker_position_id: Some((*pos_id).to_string()),
                order_id: None,
                severity: FindingSeverity::Mismatch,
                detail: format!(
                    "unknown broker position_id={pos_id} ({} {} {}) not acknowledged by user",
                    broker_pos.instrument,
                    broker_dir.as_str(),
                    broker_pos.volume
                ),
            });
        }
    }

    // 7. Determine cycle status and commit atomically.
    let has_blocking_finding = findings.iter().any(|f| f.severity.blocks_entry());
    let status = if has_blocking_finding {
        ReconciliationStatus::Mismatch
    } else {
        ReconciliationStatus::Clean
    };
    let summary = match status {
        ReconciliationStatus::Clean => format!(
            "CLEAN: {} broker open position(s), {} local tracked, {} finding(s) info",
            open_broker_positions.len(),
            local_positions.len(),
            findings.len()
        ),
        ReconciliationStatus::Mismatch => format!(
            "MISMATCH: {} finding(s) across {} broker open position(s)",
            findings.len(),
            open_broker_positions.len()
        ),
        ReconciliationStatus::Failed => "FAILED".to_string(),
    };

    let (run, stored_findings) = store.record_reconciliation_cycle_atomically(
        &reconcile_id,
        &account_id,
        &engine_run_id,
        status,
        true,
        open_broker_positions.len(),
        &summary,
        observed_at,
        &findings,
        &closed_at_broker_positions,
        &actor,
        clock,
    )?;

    #[cfg(any(test, feature = "test-support"))]
    hook.on_point(
        AccountSafetyCrashHookPoint::AfterReconciliationCommitted,
        store,
    );

    Ok(ReconciliationCycleReport {
        run,
        findings: stored_findings,
        closed_at_broker_positions,
        triggered_drawdown_horizons: eq_outcome.triggered_horizons,
        kill_switch_event_seq: eq_outcome.kill_switch_event_seq,
        protection_alarms_raised,
    })
}
