//! Persistent kill switch, single-use authorization tokens, and minimal order log
//! (`P15-01`, `P1-E5` partial, `FR-RISK-10`, `FR-RISK-11`, `FR-BOT-09`, `FR-BOT-29`,
//! `ARCHITECTURE` Bab 12.4).

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use aiges_domain::{
    decimal_from_canonical_text, decimal_to_canonical_text, derive_close_idempotency_key,
    derive_order_idempotency_key, utc_from_text, utc_to_text, validate_non_empty_text,
    validate_order_transition, validate_origin_for_p1501, validate_safe_id,
    verify_order_matches_consumption, verify_token_consumption_bounds, AuthorizationOrigin,
    AuthorizationTokenConsumptionRecord, AuthorizationTokenEventKind,
    AuthorizationTokenEventRecord, Clock, ConsumeAuthorizationTokenRequest, Decimal, DomainError,
    DomainResult, IssueAuthorizationTokenRequest, IssuedAuthorizationToken, KillSwitchEventRecord,
    KillSwitchReadSource, KillSwitchScope, KillSwitchState, KillSwitchStatusReport,
    KillSwitchTriggerSource, NewOrderRequest, OrderAuthorizationProof, OrderBrokerUpdateKind,
    OrderBrokerUpdateRecord, OrderDirection, OrderEventKind, OrderEventRecord, OrderLifecycleState,
    OrderSubmissionRecord, PositionCloseEventRecord, PositionCloseRecord, PositionCloseRequest,
    PositionCloseState, ProtectionStatus, TokenRejection, GLOBAL_KILL_SWITCH_SCOPE_KEY,
    REASON_BLOCKING_CLOSE_FOR_POSITION, REASON_CLOCK_ROLLBACK, REASON_CLOSE_SUBMITTED,
    REASON_DRAWDOWN_LIMIT, REASON_KILL_SWITCH_ACTIVE, REASON_KILL_SWITCH_REVOKED,
    REASON_MANUAL_DEACTIVATION, REASON_STALE_POSITION_SNAPSHOT,
    REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN, REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
    REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT, REASON_TOKEN_ALREADY_BOUND_TO_ORDER,
    REASON_TOKEN_ALREADY_CONSUMED, REASON_TOKEN_CONSUMED, REASON_TOKEN_EXPIRED,
    REASON_TOKEN_ISSUED, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH, REASON_TOKEN_NOT_CONSUMED,
    REASON_TOKEN_NOT_FOUND, REASON_TOKEN_REVOKED, REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT,
    REASON_UNPROTECTED_POSITION_MISSING_SL, REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};

use crate::SqliteMarketStore;

/// Outcome of the atomic pre-send gate (`AUTHORIZED -> SUBMITTED`, `P15-01-A5`, `P15-01-A6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionGateOutcome {
    ReadyToSend {
        idempotency_key: String,
        token_id: String,
        submission: OrderSubmissionRecord,
        event: OrderEventRecord,
    },
    RejectedBeforeSend {
        reason_code: String,
        reason_detail: String,
        event: OrderEventRecord,
    },
}

/// Outcome of `begin_position_close` (`FR-BOT-29` c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PositionCloseGateOutcome {
    ReadyToSend {
        idempotency_key: String,
        event: PositionCloseEventRecord,
    },
    RejectedBeforeSend {
        reason_code: String,
        reason_detail: String,
        event: PositionCloseEventRecord,
    },
}

/// Verifies all pre-send gates inside the SAME `BEGIN IMMEDIATE` transaction before
/// transitioning `AUTHORIZED -> SUBMITTED` (`P15-01-A5`, `P15-01-A6`).
fn verify_submit_gate_in_tx(
    tx: &Transaction<'_>,
    order_id: &str,
    now: DateTime<Utc>,
) -> DomainResult<Result<(NewOrderRequest, IssuedAuthorizationToken), TokenRejection>> {
    let Some(order_req) = load_order_request_in_tx(tx, order_id)? else {
        return Ok(Err(TokenRejection::new(
            REASON_TOKEN_NOT_CONSUMED,
            format!("order_id '{order_id}' does not exist"),
        )));
    };
    let auth_token_id: Option<String> = tx
        .query_row(
            "SELECT token_id FROM order_events
             WHERE order_id = ?1 AND to_state = 'AUTHORIZED'
             ORDER BY event_seq DESC
             LIMIT 1",
            params![order_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(map_storage_err)?;
    let Some(token_id) = auth_token_id else {
        return Ok(Err(TokenRejection::new(
            REASON_TOKEN_NOT_CONSUMED,
            format!("order_id '{order_id}' has no AUTHORIZED event with token_id"),
        )));
    };
    let Some(token) = load_token_in_tx(tx, &token_id)? else {
        return Ok(Err(TokenRejection::new(
            REASON_TOKEN_NOT_FOUND,
            format!("authorization token '{token_id}' does not exist"),
        )));
    };

    // P15-01-A5: re-check effective kill switch (global + account, fail-closed) right before send.
    let ks_status = read_kill_switch_status_in_conn(
        tx,
        &KillSwitchScope::Account(order_req.account_id.clone()),
    );
    if ks_status.effective_active {
        let detail = match ks_status.fail_closed_reason {
            Some(reason) => format!("kill switch fail-closed active before submit: {reason}"),
            None => format!(
                "kill switch active before submit (global_active={}, account_active={:?})",
                ks_status.global_active, ks_status.account_active
            ),
        };
        return Ok(Err(TokenRejection::new(REASON_KILL_SWITCH_ACTIVE, detail)));
    }
    match latest_kill_switch_activation_for_account_in_tx(tx, &order_req.account_id) {
        Ok(Some((act_seq, act_at)))
            if token.issued_after_ks_event_seq < act_seq || token.issued_at < act_at =>
        {
            return Ok(Err(TokenRejection::new(
                REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
                format!(
                    "kill switch activated (event_seq={act_seq}) after token was issued (issued_after_ks_event_seq={})",
                    token.issued_after_ks_event_seq
                ),
            )));
        }
        Ok(_) => {}
        Err(err) => {
            return Ok(Err(TokenRejection::new(REASON_KILL_SWITCH_ACTIVE, err)));
        }
    }

    // P15-01-A5: re-check token clock rollback & expiry right before send.
    if now < token.issued_at {
        return Ok(Err(TokenRejection::new(
            REASON_CLOCK_ROLLBACK,
            format!(
                "submit time {} precedes token issued_at {}",
                utc_to_text(&now),
                utc_to_text(&token.issued_at)
            ),
        )));
    }
    if now >= token.expires_at {
        return Ok(Err(TokenRejection::new(
            REASON_TOKEN_EXPIRED,
            format!(
                "submit time {} is at or after token expires_at {}",
                utc_to_text(&now),
                utc_to_text(&token.expires_at)
            ),
        )));
    }

    // P15-01-A6: no other order on this account may be SUBMITTED or UNKNOWN.
    if let Err(rejection) = check_blocking_orders_for_account_in_tx(tx, &order_req.account_id) {
        return Ok(Err(rejection));
    }

    Ok(Ok((order_req, token)))
}

fn map_storage_err(err: impl std::fmt::Display) -> DomainError {
    DomainError::StorageError(err.to_string())
}

fn table_exists_in_conn(conn: &Connection, table: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |r| r.get(0),
        )
        .map_err(|e| format!("failed to inspect sqlite_master for '{table}': {e}"))?;
    Ok(count == 1)
}

fn read_latest_kill_switch_event(
    conn: &Connection,
    scope: &KillSwitchScope,
) -> Result<Option<KillSwitchEventRecord>, String> {
    let row_opt = conn
        .query_row(
            "SELECT event_seq, scope_type, scope_key, state, trigger_source,
                    reason_code, reason_detail, actor, recorded_at
             FROM kill_switch_events
             WHERE scope_type = ?1 AND scope_key = ?2
             ORDER BY event_seq DESC
             LIMIT 1",
            params![scope.scope_type(), scope.scope_key()],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("failed to query kill_switch_events: {e}"))?;

    let Some((
        event_seq,
        scope_type,
        scope_key,
        state_raw,
        trigger_raw,
        reason_code,
        reason_detail,
        actor,
        recorded_at_raw,
    )) = row_opt
    else {
        return Ok(None);
    };

    let parsed_scope = KillSwitchScope::from_db_columns(&scope_type, &scope_key)
        .ok_or_else(|| format!("unrecognized kill switch scope ({scope_type}, {scope_key})"))?;
    let state = KillSwitchState::parse(&state_raw)
        .ok_or_else(|| format!("unrecognized kill switch state '{state_raw}'"))?;
    let trigger_source = KillSwitchTriggerSource::parse(&trigger_raw)
        .ok_or_else(|| format!("unrecognized kill switch trigger_source '{trigger_raw}'"))?;
    let recorded_at = utc_from_text(&recorded_at_raw)
        .map_err(|e| format!("invalid kill switch recorded_at '{recorded_at_raw}': {e}"))?;

    Ok(Some(KillSwitchEventRecord {
        event_seq,
        scope: parsed_scope,
        state,
        trigger_source,
        reason_code,
        reason_detail,
        actor,
        recorded_at,
    }))
}

fn read_kill_switch_status_in_conn(
    conn: &Connection,
    scope: &KillSwitchScope,
) -> KillSwitchStatusReport {
    match try_read_kill_switch_status_in_conn(conn, scope) {
        Ok(report) => report,
        Err(reason) => KillSwitchStatusReport::fail_closed(scope.clone(), reason),
    }
}

fn try_read_kill_switch_status_in_conn(
    conn: &Connection,
    scope: &KillSwitchScope,
) -> Result<KillSwitchStatusReport, String> {
    if !table_exists_in_conn(conn, "kill_switch_events")? {
        return Err("kill_switch_events table is missing".to_string());
    }

    let global_event = read_latest_kill_switch_event(conn, &KillSwitchScope::Global)?;
    let global_active = global_event
        .as_ref()
        .is_some_and(|e| e.state == KillSwitchState::Active);

    match scope {
        KillSwitchScope::Global => {
            let state_source = if global_event.is_some() {
                KillSwitchReadSource::EventLog
            } else {
                KillSwitchReadSource::DefaultEmptyDatabase
            };
            Ok(KillSwitchStatusReport {
                scope: scope.clone(),
                active: global_active,
                effective_active: global_active,
                global_active,
                account_active: None,
                state_source,
                fail_closed_reason: None,
                last_event: global_event,
                revoked_tokens_count: None,
            })
        }
        KillSwitchScope::Account(_) => {
            let account_event = read_latest_kill_switch_event(conn, scope)?;
            let account_active = account_event
                .as_ref()
                .is_some_and(|e| e.state == KillSwitchState::Active);
            let effective_active = global_active || account_active;
            let state_source = if account_event.is_some() || global_event.is_some() {
                KillSwitchReadSource::EventLog
            } else {
                KillSwitchReadSource::DefaultEmptyDatabase
            };
            Ok(KillSwitchStatusReport {
                scope: scope.clone(),
                active: account_active,
                effective_active,
                global_active,
                account_active: Some(account_active),
                state_source,
                fail_closed_reason: None,
                last_event: account_event.or(global_event),
                revoked_tokens_count: None,
            })
        }
    }
}

/// Inspects kill switch state directly from a SQLite file path in read-only mode
/// with a caller-specified `busy_timeout_ms`.
///
/// NEVER fails open: missing file, corrupt file, locked database, missing table,
/// or unrecognized state strings all return `effective_active = true` with
/// `state_source = KillSwitchReadSource::FailClosedUnreadable`.
pub fn inspect_kill_switch_status_from_path(
    db_path: &Path,
    scope: &KillSwitchScope,
    busy_timeout_ms: u64,
) -> KillSwitchStatusReport {
    let conn = match Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => {
            return KillSwitchStatusReport::fail_closed(
                scope.clone(),
                format!("unable to open database read-only: {e}"),
            );
        }
    };
    if let Err(e) = conn.busy_timeout(Duration::from_millis(busy_timeout_ms)) {
        return KillSwitchStatusReport::fail_closed(
            scope.clone(),
            format!("unable to configure busy_timeout: {e}"),
        );
    }
    read_kill_switch_status_in_conn(&conn, scope)
}

fn count_blocking_orders_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<(i64, i64), String> {
    tx.query_row(
        "SELECT
             COALESCE(SUM(CASE WHEN e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED') THEN 1 ELSE 0 END), 0),
             COALESCE(SUM(CASE WHEN e.to_state = 'UNKNOWN' THEN 1 ELSE 0 END), 0)
         FROM order_requests r
         JOIN order_events e ON e.order_id = r.order_id
         WHERE r.account_id = ?1
           AND e.event_seq = (
               SELECT MAX(e2.event_seq)
               FROM order_events e2
               WHERE e2.order_id = r.order_id
           )
           AND e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'UNKNOWN')",
        params![account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(|e| format!("failed to count blocking orders for account '{account_id}': {e}"))
}

fn check_blocking_orders_only_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<(), TokenRejection> {
    match count_blocking_orders_for_account_in_tx(tx, account_id) {
        Ok((0, 0)) => Ok(()),
        Ok((_, unknown)) if unknown > 0 => Err(TokenRejection::new(
            REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT,
            format!(
                "account '{account_id}' has {unknown} unresolved UNKNOWN order(s); reconciliation required"
            ),
        )),
        Ok((submitted, _)) => Err(TokenRejection::new(
            REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT,
            format!(
                "account '{account_id}' has {submitted} in-flight SUBMITTED/ACKNOWLEDGED order(s) without broker answer"
            ),
        )),
        Err(err) => Err(TokenRejection::new(REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT, err)),
    }
}

fn count_blocking_closes_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<i64, String> {
    tx.query_row(
        "SELECT COUNT(*)
         FROM position_close_requests r
         JOIN position_close_events e ON e.close_id = r.close_id
         WHERE r.account_id = ?1
           AND e.event_seq = (
               SELECT MAX(e2.event_seq)
               FROM position_close_events e2
               WHERE e2.close_id = r.close_id
           )
           AND e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'UNKNOWN')",
        params![account_id],
        |r| r.get(0),
    )
    .map_err(|e| format!("failed to count blocking closes for account '{account_id}': {e}"))
}

fn count_blocking_closes_for_position_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    broker_position_id: &str,
) -> Result<i64, String> {
    tx.query_row(
        "SELECT COUNT(*)
         FROM position_close_requests r
         JOIN position_close_events e ON e.close_id = r.close_id
         WHERE r.account_id = ?1
           AND r.broker_position_id = ?2
           AND e.event_seq = (
               SELECT MAX(e2.event_seq)
               FROM position_close_events e2
               WHERE e2.close_id = r.close_id
           )
           AND e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'UNKNOWN')",
        params![account_id, broker_position_id],
        |r| r.get(0),
    )
    .map_err(|e| {
        format!(
            "failed to count blocking closes for account '{account_id}' position '{broker_position_id}': {e}"
        )
    })
}

fn check_blocking_close_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<(), TokenRejection> {
    match count_blocking_closes_for_account_in_tx(tx, account_id) {
        Ok(0) => Ok(()),
        Ok(n) => Err(TokenRejection::new(
            REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT,
            format!(
                "account '{account_id}' has {n} unresolved position close request(s); reconciliation required"
            ),
        )),
        Err(err) => Err(TokenRejection::new(
            REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT,
            err,
        )),
    }
}

fn latest_close_event_seq_for_position_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    broker_position_id: &str,
) -> DomainResult<i64> {
    tx.query_row(
        "SELECT COALESCE(MAX(e.event_seq), 0)
         FROM position_close_events e
         JOIN position_close_requests r ON r.close_id = e.close_id
         WHERE r.account_id = ?1
           AND r.broker_position_id = ?2",
        params![account_id, broker_position_id],
        |r| r.get::<_, i64>(0),
    )
    .map_err(map_storage_err)
}

fn check_blocking_close_for_position_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    broker_position_id: &str,
) -> Result<(), TokenRejection> {
    match count_blocking_closes_for_position_in_tx(tx, account_id, broker_position_id) {
        Ok(0) => Ok(()),
        Ok(n) => Err(TokenRejection::new(
            REASON_BLOCKING_CLOSE_FOR_POSITION,
            format!(
                "position '{broker_position_id}' on account '{account_id}' has {n} unresolved close request(s)"
            ),
        )),
        Err(err) => Err(TokenRejection::new(REASON_BLOCKING_CLOSE_FOR_POSITION, err)),
    }
}

fn check_blocking_orders_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<(), TokenRejection> {
    check_blocking_orders_only_for_account_in_tx(tx, account_id)?;
    check_blocking_close_for_account_in_tx(tx, account_id)
}

fn latest_kill_switch_activation_for_account_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<Option<(i64, DateTime<Utc>)>, String> {
    let row_opt = tx
        .query_row(
            "SELECT event_seq, recorded_at
             FROM kill_switch_events
             WHERE state = 'active'
               AND ((scope_type = 'global' AND scope_key = 'global')
                 OR (scope_type = 'account' AND scope_key = ?1))
             ORDER BY event_seq DESC
             LIMIT 1",
            params![account_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| format!("failed to query latest kill switch activation: {e}"))?;
    let Some((event_seq, recorded_at_raw)) = row_opt else {
        return Ok(None);
    };
    let recorded_at = utc_from_text(&recorded_at_raw).map_err(|e| {
        format!("invalid kill switch activation recorded_at '{recorded_at_raw}': {e}")
    })?;
    Ok(Some((event_seq, recorded_at)))
}

fn load_order_request_in_tx(
    tx: &Transaction<'_>,
    order_id: &str,
) -> DomainResult<Option<NewOrderRequest>> {
    let row_opt = tx
        .query_row(
            "SELECT order_id, request_hash_sha256, account_id, symbol, direction,
                    requested_volume, worst_price, stop_loss, origin,
                    verdict_hash_sha256, warnings_hash_sha256, actor
             FROM order_requests
             WHERE order_id = ?1",
            params![order_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                ))
            },
        )
        .optional()
        .map_err(map_storage_err)?;
    let Some((
        order_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction_raw,
        requested_volume_raw,
        worst_price_raw,
        stop_loss_raw,
        origin_raw,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
    )) = row_opt
    else {
        return Ok(None);
    };
    Ok(Some(NewOrderRequest {
        order_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction: OrderDirection::parse(&direction_raw).ok_or_else(|| {
            DomainError::StorageError(format!(
                "corrupt order_requests.direction '{direction_raw}'"
            ))
        })?,
        requested_volume: decimal_from_canonical_text(&requested_volume_raw)?,
        worst_price: decimal_from_canonical_text(&worst_price_raw)?,
        stop_loss: decimal_from_canonical_text(&stop_loss_raw)?,
        origin: AuthorizationOrigin::parse(&origin_raw).ok_or_else(|| {
            DomainError::StorageError(format!("corrupt order_requests.origin '{origin_raw}'"))
        })?,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
    }))
}

fn load_token_consumption_in_tx(
    tx: &Transaction<'_>,
    token_id: &str,
) -> DomainResult<Option<AuthorizationTokenConsumptionRecord>> {
    let row_opt = tx
        .query_row(
            "SELECT token_id, consumption_id, request_hash_sha256, account_id, symbol,
                    direction, requested_volume, requested_price, requested_stop_loss,
                    verdict_hash_sha256, warnings_hash_sha256, actor, consumed_at
             FROM authorization_token_consumptions
             WHERE token_id = ?1",
            params![token_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                ))
            },
        )
        .optional()
        .map_err(map_storage_err)?;
    let Some((
        token_id,
        consumption_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction_raw,
        requested_volume_raw,
        requested_price_raw,
        requested_stop_loss_raw,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
        consumed_at_raw,
    )) = row_opt
    else {
        return Ok(None);
    };
    Ok(Some(AuthorizationTokenConsumptionRecord {
        token_id,
        consumption_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction: OrderDirection::parse(&direction_raw).ok_or_else(|| {
            DomainError::StorageError(format!("corrupt direction '{direction_raw}'"))
        })?,
        requested_volume: decimal_from_canonical_text(&requested_volume_raw)?,
        requested_price: decimal_from_canonical_text(&requested_price_raw)?,
        requested_stop_loss: decimal_from_canonical_text(&requested_stop_loss_raw)?,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
        consumed_at: utc_from_text(&consumed_at_raw)?,
    }))
}

type ConsumePrecheckResult =
    Result<IssuedAuthorizationToken, (Option<String>, Option<String>, TokenRejection)>;

fn verify_consume_preconditions_in_tx(
    tx: &Transaction<'_>,
    req: &ConsumeAuthorizationTokenRequest,
    consumed_at: DateTime<Utc>,
) -> DomainResult<ConsumePrecheckResult> {
    if let Err(rejection) = validate_origin_for_p1501(req.origin) {
        return Ok(Err((
            Some(req.token_id.clone()),
            Some(req.account_id.clone()),
            rejection,
        )));
    }

    let Some(token) = load_token_in_tx(tx, &req.token_id)? else {
        return Ok(Err((
            Some(req.token_id.clone()),
            Some(req.account_id.clone()),
            TokenRejection::new(
                REASON_TOKEN_NOT_FOUND,
                format!("authorization token '{}' does not exist", req.token_id),
            ),
        )));
    };

    let ks_status =
        read_kill_switch_status_in_conn(tx, &KillSwitchScope::Account(token.account_id.clone()));
    if ks_status.effective_active {
        let detail = match ks_status.fail_closed_reason {
            Some(reason) => format!("kill switch fail-closed active: {reason}"),
            None => format!(
                "kill switch active (global_active={}, account_active={:?})",
                ks_status.global_active, ks_status.account_active
            ),
        };
        return Ok(Err((
            Some(token.token_id),
            Some(token.account_id),
            TokenRejection::new(REASON_KILL_SWITCH_ACTIVE, detail),
        )));
    }

    let prior_consumption_count: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM authorization_token_consumptions WHERE token_id = ?1",
            params![token.token_id],
            |r| r.get(0),
        )
        .map_err(map_storage_err)?;
    if prior_consumption_count > 0 {
        return Ok(Err((
            Some(token.token_id.clone()),
            Some(token.account_id),
            TokenRejection::new(
                REASON_TOKEN_ALREADY_CONSUMED,
                format!(
                    "authorization token '{}' was already consumed",
                    token.token_id
                ),
            ),
        )));
    }

    let revoked_count: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM authorization_token_events
             WHERE token_id = ?1 AND event_kind = 'REVOKED'",
            params![token.token_id],
            |r| r.get(0),
        )
        .map_err(map_storage_err)?;
    if revoked_count > 0 {
        return Ok(Err((
            Some(token.token_id.clone()),
            Some(token.account_id),
            TokenRejection::new(
                REASON_TOKEN_REVOKED,
                format!("authorization token '{}' has been revoked", token.token_id),
            ),
        )));
    }

    match latest_kill_switch_activation_for_account_in_tx(tx, &token.account_id) {
        Ok(Some((act_seq, act_at)))
            if token.issued_after_ks_event_seq < act_seq || token.issued_at < act_at =>
        {
            return Ok(Err((
                Some(token.token_id),
                Some(token.account_id),
                TokenRejection::new(
                    REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
                    format!(
                        "token issued_after_ks_event_seq={} issued_at={} predates kill switch activation event_seq={act_seq} recorded_at={}",
                        token.issued_after_ks_event_seq,
                        utc_to_text(&token.issued_at),
                        utc_to_text(&act_at),
                    ),
                ),
            )));
        }
        Ok(_) => {}
        Err(err) => {
            return Ok(Err((
                Some(token.token_id),
                Some(token.account_id),
                TokenRejection::new(REASON_KILL_SWITCH_ACTIVE, err),
            )));
        }
    }

    if let Err(rejection) = check_blocking_orders_for_account_in_tx(tx, &token.account_id) {
        return Ok(Err((
            Some(token.token_id),
            Some(token.account_id),
            rejection,
        )));
    }

    if let Err(rejection) = verify_token_consumption_bounds(&token, req, consumed_at) {
        return Ok(Err((
            Some(token.token_id),
            Some(token.account_id),
            rejection,
        )));
    }

    Ok(Ok(token))
}

#[allow(clippy::too_many_arguments)]
fn insert_token_event_in_tx(
    tx: &Transaction<'_>,
    token_id: Option<&str>,
    account_id: Option<&str>,
    event_kind: AuthorizationTokenEventKind,
    origin_attempted: &str,
    reason_code: &str,
    reason_detail: &str,
    kill_switch_event_seq: Option<i64>,
    actor: &str,
    recorded_at: &str,
) -> DomainResult<i64> {
    tx.execute(
        "INSERT INTO authorization_token_events
         (token_id, account_id, event_kind, origin_attempted, reason_code, reason_detail,
          kill_switch_event_seq, actor, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            token_id,
            account_id,
            event_kind.as_str(),
            origin_attempted,
            reason_code,
            reason_detail,
            kill_switch_event_seq,
            actor,
            recorded_at,
        ],
    )
    .map_err(map_storage_err)?;
    Ok(tx.last_insert_rowid())
}

fn load_token_in_tx(
    tx: &Transaction<'_>,
    token_id: &str,
) -> DomainResult<Option<IssuedAuthorizationToken>> {
    let row_opt = tx
        .query_row(
            "SELECT token_id, request_hash_sha256, account_id, symbol, direction,
                    max_volume, worst_price, stop_loss, origin,
                    verdict_hash_sha256, warnings_hash_sha256, actor, issued_at, expires_at,
                    issued_after_ks_event_seq
             FROM authorization_tokens
             WHERE token_id = ?1",
            params![token_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, i64>(14)?,
                ))
            },
        )
        .optional()
        .map_err(map_storage_err)?;

    let Some((
        token_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction_raw,
        max_volume_raw,
        worst_price_raw,
        stop_loss_raw,
        origin_raw,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
        issued_at_raw,
        expires_at_raw,
        issued_after_ks_event_seq,
    )) = row_opt
    else {
        return Ok(None);
    };

    let direction = OrderDirection::parse(&direction_raw).ok_or_else(|| {
        DomainError::StorageError(format!(
            "corrupt authorization_tokens.direction '{direction_raw}'"
        ))
    })?;
    let origin = AuthorizationOrigin::parse(&origin_raw).ok_or_else(|| {
        DomainError::StorageError(format!(
            "corrupt authorization_tokens.origin '{origin_raw}'"
        ))
    })?;
    let max_volume = decimal_from_canonical_text(&max_volume_raw)?;
    let worst_price = decimal_from_canonical_text(&worst_price_raw)?;
    let stop_loss = decimal_from_canonical_text(&stop_loss_raw)?;
    let issued_at = utc_from_text(&issued_at_raw)?;
    let expires_at = utc_from_text(&expires_at_raw)?;

    Ok(Some(IssuedAuthorizationToken {
        token_id,
        request_hash_sha256,
        account_id,
        symbol,
        direction,
        max_volume,
        worst_price,
        stop_loss,
        origin,
        verdict_hash_sha256,
        warnings_hash_sha256,
        actor,
        issued_at,
        expires_at,
        issued_after_ks_event_seq,
    }))
}

fn commit_consume_rejection(
    tx: Transaction<'_>,
    req: &ConsumeAuthorizationTokenRequest,
    token_id: Option<&str>,
    account_id: Option<&str>,
    rejection: TokenRejection,
    recorded_at: &str,
) -> DomainResult<OrderAuthorizationProof> {
    let actor = if req.actor.trim().is_empty() {
        "unknown"
    } else {
        req.actor.trim()
    };
    insert_token_event_in_tx(
        &tx,
        token_id,
        account_id,
        AuthorizationTokenEventKind::ConsumeRejected,
        req.origin.as_str(),
        rejection.reason_code,
        &rejection.detail,
        None,
        actor,
        recorded_at,
    )?;
    tx.commit().map_err(map_storage_err)?;
    Err(rejection.to_domain_error())
}

fn activate_kill_switch_in_tx(
    tx: &Transaction<'_>,
    scope: &KillSwitchScope,
    trigger_source: KillSwitchTriggerSource,
    reason_code: &str,
    reason_detail: &str,
    actor: &str,
    now_text: &str,
) -> DomainResult<(i64, KillSwitchStatusReport)> {
    tx.execute(
        "INSERT INTO kill_switch_events
         (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
         VALUES (?1, ?2, 'active', ?3, ?4, ?5, ?6, ?7)",
        params![
            scope.scope_type(),
            scope.scope_key(),
            trigger_source.as_str(),
            reason_code,
            reason_detail,
            actor,
            now_text,
        ],
    )
    .map_err(map_storage_err)?;
    let event_seq = tx.last_insert_rowid();

    let tokens_to_revoke: Vec<(String, String)> = match scope {
        KillSwitchScope::Global => {
            let mut stmt = tx
                .prepare(
                    "SELECT t.token_id, t.account_id
                     FROM authorization_tokens t
                     WHERE NOT EXISTS (
                         SELECT 1 FROM authorization_token_consumptions c
                         WHERE c.token_id = t.token_id
                     )
                     AND NOT EXISTS (
                         SELECT 1 FROM authorization_token_events e
                         WHERE e.token_id = t.token_id AND e.event_kind = 'REVOKED'
                     )
                     ORDER BY t.token_id ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        }
        KillSwitchScope::Account(account_id) => {
            let mut stmt = tx
                .prepare(
                    "SELECT t.token_id, t.account_id
                     FROM authorization_tokens t
                     WHERE t.account_id = ?1
                     AND NOT EXISTS (
                         SELECT 1 FROM authorization_token_consumptions c
                         WHERE c.token_id = t.token_id
                     )
                     AND NOT EXISTS (
                         SELECT 1 FROM authorization_token_events e
                         WHERE e.token_id = t.token_id AND e.event_kind = 'REVOKED'
                     )
                     ORDER BY t.token_id ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map(params![account_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        }
    };

    let revoke_detail = format!(
        "revoked by kill switch activation ({}:{}) event_seq={event_seq}: {reason_detail}",
        scope.scope_type(),
        scope.scope_key()
    );
    for (token_id, account_id) in &tokens_to_revoke {
        insert_token_event_in_tx(
            tx,
            Some(token_id.as_str()),
            Some(account_id.as_str()),
            AuthorizationTokenEventKind::Revoked,
            "MANUAL",
            REASON_KILL_SWITCH_REVOKED,
            &revoke_detail,
            Some(event_seq),
            actor,
            now_text,
        )?;
    }

    let mut report = read_kill_switch_status_in_conn(tx, scope);
    report.revoked_tokens_count = Some(tokens_to_revoke.len());
    Ok((event_seq, report))
}

#[allow(clippy::too_many_arguments)]
fn insert_order_broker_update_in_tx(
    tx: &Transaction<'_>,
    order_id: &str,
    update_kind: OrderBrokerUpdateKind,
    operation_id: Option<&str>,
    client_request_id: Option<&str>,
    broker_position_id: Option<&str>,
    broker_order_id: Option<&str>,
    protection_status: ProtectionStatus,
    alarm_code: Option<&str>,
    kill_switch_event_seq: Option<i64>,
    detail: &str,
    now: DateTime<Utc>,
    now_text: &str,
) -> DomainResult<OrderBrokerUpdateRecord> {
    tx.execute(
        "INSERT INTO order_broker_updates
         (order_id, update_kind, operation_id, client_request_id, broker_position_id,
          broker_order_id, protection_status, alarm_code, kill_switch_event_seq, detail, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            order_id,
            update_kind.as_str(),
            operation_id,
            client_request_id,
            broker_position_id,
            broker_order_id,
            protection_status.as_str(),
            alarm_code,
            kill_switch_event_seq,
            detail,
            now_text,
        ],
    )
    .map_err(map_storage_err)?;
    let update_seq = tx.last_insert_rowid();
    Ok(OrderBrokerUpdateRecord {
        update_seq,
        order_id: order_id.to_string(),
        update_kind,
        operation_id: operation_id.map(str::to_string),
        client_request_id: client_request_id.map(str::to_string),
        broker_position_id: broker_position_id.map(str::to_string),
        broker_order_id: broker_order_id.map(str::to_string),
        protection_status,
        alarm_code: alarm_code.map(str::to_string),
        kill_switch_event_seq,
        detail: detail.to_string(),
        recorded_at: now,
    })
}

#[allow(clippy::too_many_arguments)]
fn insert_order_event_validated_in_tx(
    tx: &Transaction<'_>,
    order_id: &str,
    to_state: OrderLifecycleState,
    event_kind: OrderEventKind,
    token_id: Option<&str>,
    reason_code: &str,
    reason_detail: &str,
    actor: &str,
    now: DateTime<Utc>,
    now_text: &str,
) -> DomainResult<OrderEventRecord> {
    let current_raw: Option<String> = tx
        .query_row(
            "SELECT to_state FROM order_events
             WHERE order_id = ?1
             ORDER BY event_seq DESC
             LIMIT 1",
            params![order_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(map_storage_err)?;
    let current = match current_raw {
        Some(ref raw) => Some(OrderLifecycleState::parse(raw).ok_or_else(|| {
            DomainError::StorageError(format!("corrupt order_events.to_state '{raw}'"))
        })?),
        None => None,
    };
    validate_order_transition(current, to_state, event_kind, token_id.is_some())?;
    tx.execute(
        "INSERT INTO order_events
         (order_id, from_state, to_state, event_kind, token_id,
          reason_code, reason_detail, actor, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            order_id,
            current.map(|s| s.as_str()),
            to_state.as_str(),
            event_kind.as_str(),
            token_id,
            reason_code,
            reason_detail,
            actor,
            now_text,
        ],
    )
    .map_err(map_storage_err)?;
    let event_seq = tx.last_insert_rowid();
    Ok(OrderEventRecord {
        event_seq,
        order_id: order_id.to_string(),
        from_state: current,
        to_state,
        event_kind,
        token_id: token_id.map(str::to_string),
        reason_code: reason_code.to_string(),
        reason_detail: reason_detail.to_string(),
        actor: actor.to_string(),
        recorded_at: now,
    })
}

impl SqliteMarketStore {
    /// Activates the persistent kill switch for `scope` and atomically revokes every
    /// unused, unrevoked authorization token in that scope within the same `BEGIN IMMEDIATE`
    /// transaction (`FR-RISK-11`, `FR-BOT-09`).
    pub fn activate_kill_switch(
        &mut self,
        scope: &KillSwitchScope,
        trigger_source: KillSwitchTriggerSource,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<KillSwitchStatusReport> {
        if let KillSwitchScope::Account(account_id) = scope {
            validate_safe_id("account_id", account_id)?;
            if account_id == GLOBAL_KILL_SWITCH_SCOPE_KEY {
                return Err(DomainError::ValidationError(
                    "account_id cannot be 'global'".to_string(),
                ));
            }
        }
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let (_seq, report) = activate_kill_switch_in_tx(
            &tx,
            scope,
            trigger_source,
            &reason_code,
            &reason_detail,
            &actor,
            &now_text,
        )?;
        tx.commit().map_err(map_storage_err)?;
        Ok(report)
    }

    /// Automatic `drawdown_limit` trigger entrypoint for kill switch activation.
    /// Does not compute drawdown at runtime (out of scope for P15-01).
    pub fn activate_kill_switch_drawdown_limit(
        &mut self,
        scope: &KillSwitchScope,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<KillSwitchStatusReport> {
        self.activate_kill_switch(
            scope,
            KillSwitchTriggerSource::Automatic,
            REASON_DRAWDOWN_LIMIT,
            reason_detail,
            actor,
            clock,
        )
    }

    /// Explicitly deactivates the kill switch for `scope`.
    /// Requires a non-empty `reason_detail` and `actor` (`FR-RISK-11`).
    pub fn deactivate_kill_switch(
        &mut self,
        scope: &KillSwitchScope,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<KillSwitchStatusReport> {
        if let KillSwitchScope::Account(account_id) = scope {
            validate_safe_id("account_id", account_id)?;
            if account_id == GLOBAL_KILL_SWITCH_SCOPE_KEY {
                return Err(DomainError::ValidationError(
                    "account_id cannot be 'global'".to_string(),
                ));
            }
        }
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now_text = utc_to_text(&clock.now());

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        tx.execute(
            "INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'inactive', 'manual', ?3, ?4, ?5, ?6)",
            params![
                scope.scope_type(),
                scope.scope_key(),
                REASON_MANUAL_DEACTIVATION,
                reason_detail,
                actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;

        let report = read_kill_switch_status_in_conn(&tx, scope);
        tx.commit().map_err(map_storage_err)?;
        Ok(report)
    }

    /// Fail-closed kill switch query on this store connection. Never returns `Err`.
    pub fn query_kill_switch_status_fail_closed(
        &self,
        scope: &KillSwitchScope,
    ) -> KillSwitchStatusReport {
        read_kill_switch_status_in_conn(&self.conn, scope)
    }

    /// Issues a single-use `MANUAL` authorization token (`FR-RISK-10`, `FR-BOT-29` d).
    /// Non-`MANUAL` origins are rejected and durably logged in `authorization_token_events`.
    pub fn issue_authorization_token(
        &mut self,
        req: &IssueAuthorizationTokenRequest,
        clock: &dyn Clock,
    ) -> DomainResult<IssuedAuthorizationToken> {
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        if let Err(rejection) = validate_origin_for_p1501(req.origin) {
            let actor = if req.actor.trim().is_empty() {
                "unknown"
            } else {
                req.actor.trim()
            };
            let token_id_opt = if req.token_id.trim().is_empty() {
                None
            } else {
                Some(req.token_id.trim())
            };
            let account_id_opt = if req.account_id.trim().is_empty() {
                None
            } else {
                Some(req.account_id.trim())
            };
            insert_token_event_in_tx(
                &tx,
                token_id_opt,
                account_id_opt,
                AuthorizationTokenEventKind::IssueRejected,
                req.origin.as_str(),
                rejection.reason_code,
                &rejection.detail,
                None,
                actor,
                &now_text,
            )?;
            tx.commit().map_err(map_storage_err)?;
            return Err(rejection.to_domain_error());
        }

        req.validate_non_origin_fields()?;

        // P15-01-A2: refuse token issuance whenever kill switch (global or account) is active
        // or unreadable (fail-closed) inside the same BEGIN IMMEDIATE transaction.
        let ks_status =
            read_kill_switch_status_in_conn(&tx, &KillSwitchScope::Account(req.account_id.clone()));
        if ks_status.effective_active {
            let detail = match ks_status.fail_closed_reason {
                Some(reason) => format!("kill switch fail-closed active: {reason}"),
                None => format!(
                    "kill switch active (global_active={}, account_active={:?})",
                    ks_status.global_active, ks_status.account_active
                ),
            };
            let rejection = TokenRejection::new(REASON_KILL_SWITCH_ACTIVE, detail);
            insert_token_event_in_tx(
                &tx,
                Some(&req.token_id),
                Some(&req.account_id),
                AuthorizationTokenEventKind::IssueRejected,
                req.origin.as_str(),
                rejection.reason_code,
                &rejection.detail,
                None,
                &req.actor,
                &now_text,
            )?;
            tx.commit().map_err(map_storage_err)?;
            return Err(rejection.to_domain_error());
        }

        // P15-01-A3: refuse token issuance while account has any SUBMITTED or UNKNOWN order.
        if let Err(rejection) = check_blocking_orders_for_account_in_tx(&tx, &req.account_id) {
            insert_token_event_in_tx(
                &tx,
                Some(&req.token_id),
                Some(&req.account_id),
                AuthorizationTokenEventKind::IssueRejected,
                req.origin.as_str(),
                rejection.reason_code,
                &rejection.detail,
                None,
                &req.actor,
                &now_text,
            )?;
            tx.commit().map_err(map_storage_err)?;
            return Err(rejection.to_domain_error());
        }

        let issued_after_ks_event_seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(event_seq), 0) FROM kill_switch_events",
                [],
                |r| r.get(0),
            )
            .map_err(map_storage_err)?;

        let expires_at = now + ChronoDuration::seconds(req.ttl_seconds);
        let expires_at_text = utc_to_text(&expires_at);

        tx.execute(
            "INSERT INTO authorization_tokens
             (token_id, request_hash_sha256, account_id, symbol, direction,
              max_volume, worst_price, stop_loss, origin,
              verdict_hash_sha256, warnings_hash_sha256, actor, issued_at, expires_at,
              issued_after_ks_event_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                req.token_id,
                req.request_hash_sha256,
                req.account_id,
                req.symbol,
                req.direction.as_str(),
                decimal_to_canonical_text(&req.max_volume),
                decimal_to_canonical_text(&req.worst_price),
                decimal_to_canonical_text(&req.stop_loss),
                req.origin.as_str(),
                req.verdict_hash_sha256,
                req.warnings_hash_sha256,
                req.actor,
                now_text,
                expires_at_text,
                issued_after_ks_event_seq,
            ],
        )
        .map_err(map_storage_err)?;

        insert_token_event_in_tx(
            &tx,
            Some(&req.token_id),
            Some(&req.account_id),
            AuthorizationTokenEventKind::Issued,
            req.origin.as_str(),
            REASON_TOKEN_ISSUED,
            "single-use MANUAL authorization token issued",
            None,
            &req.actor,
            &now_text,
        )?;

        tx.commit().map_err(map_storage_err)?;

        Ok(IssuedAuthorizationToken {
            token_id: req.token_id.clone(),
            request_hash_sha256: req.request_hash_sha256.clone(),
            account_id: req.account_id.clone(),
            symbol: req.symbol.clone(),
            direction: req.direction,
            max_volume: req.max_volume,
            worst_price: req.worst_price,
            stop_loss: req.stop_loss,
            origin: req.origin,
            verdict_hash_sha256: req.verdict_hash_sha256.clone(),
            warnings_hash_sha256: req.warnings_hash_sha256.clone(),
            actor: req.actor.clone(),
            issued_at: now,
            expires_at,
            issued_after_ks_event_seq,
        })
    }

    /// Atomically verifies and consumes a single-use authorization token inside
    /// a `BEGIN IMMEDIATE` transaction. Every rejection is logged in
    /// `authorization_token_events` before returning `Err`.
    pub fn consume_authorization_token(
        &mut self,
        req: &ConsumeAuthorizationTokenRequest,
        clock: &dyn Clock,
    ) -> DomainResult<OrderAuthorizationProof> {
        let consumed_at = clock.now();
        let consumed_at_text = utc_to_text(&consumed_at);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let token = match verify_consume_preconditions_in_tx(&tx, req, consumed_at)? {
            Ok(t) => t,
            Err((tid, aid, rejection)) => {
                return commit_consume_rejection(
                    tx,
                    req,
                    tid.as_deref(),
                    aid.as_deref(),
                    rejection,
                    &consumed_at_text,
                );
            }
        };

        let actor = validate_non_empty_text("actor", &req.actor)?;
        validate_safe_id("consumption_id", &req.consumption_id)?;

        tx.execute(
            "INSERT INTO authorization_token_consumptions
             (token_id, consumption_id, request_hash_sha256, account_id, symbol, direction,
              requested_volume, requested_price, requested_stop_loss,
              verdict_hash_sha256, warnings_hash_sha256, actor, consumed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                token.token_id,
                req.consumption_id,
                req.request_hash_sha256,
                req.account_id,
                req.symbol,
                req.direction.as_str(),
                decimal_to_canonical_text(&req.requested_volume),
                decimal_to_canonical_text(&req.requested_price),
                decimal_to_canonical_text(&req.requested_stop_loss),
                req.verdict_hash_sha256,
                req.warnings_hash_sha256,
                actor,
                consumed_at_text,
            ],
        )
        .map_err(map_storage_err)?;

        insert_token_event_in_tx(
            &tx,
            Some(token.token_id.as_str()),
            Some(token.account_id.as_str()),
            AuthorizationTokenEventKind::Consumed,
            req.origin.as_str(),
            REASON_TOKEN_CONSUMED,
            &format!("consumed by consumption_id='{}'", req.consumption_id),
            None,
            &actor,
            &consumed_at_text,
        )?;

        tx.commit().map_err(map_storage_err)?;

        OrderAuthorizationProof::seal_after_storage_commit(&token, req, consumed_at)
    }

    /// Atomically consumes a single-use token AND transitions `order_id` from `PROPOSED`
    /// to `AUTHORIZED` inside a single `BEGIN IMMEDIATE` transaction (`P15-01-A4`).
    /// Prevents orphan token consumptions when authorization fails or crashes mid-way.
    #[allow(clippy::too_many_arguments)]
    pub fn consume_authorization_token_and_authorize_order(
        &mut self,
        req: &ConsumeAuthorizationTokenRequest,
        order_id: &str,
        reason_code: &str,
        reason_detail: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderAuthorizationProof, OrderEventRecord)> {
        let consumed_at = clock.now();
        let consumed_at_text = utc_to_text(&consumed_at);
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let token = match verify_consume_preconditions_in_tx(&tx, req, consumed_at)? {
            Ok(t) => t,
            Err((tid, aid, rejection)) => {
                let err = commit_consume_rejection(
                    tx,
                    req,
                    tid.as_deref(),
                    aid.as_deref(),
                    rejection,
                    &consumed_at_text,
                )
                .unwrap_err();
                return Err(err);
            }
        };

        let actor = validate_non_empty_text("actor", &req.actor)?;
        validate_safe_id("consumption_id", &req.consumption_id)?;

        let Some(order_req) = load_order_request_in_tx(&tx, order_id)? else {
            let rejection = TokenRejection::new(
                REASON_TOKEN_NOT_CONSUMED,
                format!("order_id '{order_id}' does not exist"),
            );
            let err = commit_consume_rejection(
                tx,
                req,
                Some(token.token_id.as_str()),
                Some(token.account_id.as_str()),
                rejection,
                &consumed_at_text,
            )
            .unwrap_err();
            return Err(err);
        };

        let current_raw: Option<String> = tx
            .query_row(
                "SELECT to_state FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let current = match current_raw {
            Some(ref raw) => Some(OrderLifecycleState::parse(raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{raw}'"))
            })?),
            None => None,
        };
        if let Err(err) = validate_order_transition(
            current,
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            true,
        ) {
            let rej = TokenRejection::new(REASON_TOKEN_NOT_CONSUMED, err.to_string());
            let out_err = commit_consume_rejection(
                tx,
                req,
                Some(token.token_id.as_str()),
                Some(token.account_id.as_str()),
                rej,
                &consumed_at_text,
            )
            .unwrap_err();
            return Err(out_err);
        }

        let already_bound_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM order_events
                 WHERE to_state = 'AUTHORIZED' AND token_id = ?1",
                params![token.token_id],
                |r| r.get(0),
            )
            .map_err(map_storage_err)?;
        if already_bound_count > 0 {
            let rej = TokenRejection::new(
                REASON_TOKEN_ALREADY_BOUND_TO_ORDER,
                format!(
                    "token '{}' already authorized another order",
                    token.token_id
                ),
            );
            let out_err = commit_consume_rejection(
                tx,
                req,
                Some(token.token_id.as_str()),
                Some(token.account_id.as_str()),
                rej,
                &consumed_at_text,
            )
            .unwrap_err();
            return Err(out_err);
        }

        let pending_consumption = AuthorizationTokenConsumptionRecord {
            token_id: token.token_id.clone(),
            consumption_id: req.consumption_id.clone(),
            request_hash_sha256: req.request_hash_sha256.clone(),
            account_id: req.account_id.clone(),
            symbol: req.symbol.clone(),
            direction: req.direction,
            requested_volume: req.requested_volume,
            requested_price: req.requested_price,
            requested_stop_loss: req.requested_stop_loss,
            verdict_hash_sha256: req.verdict_hash_sha256.clone(),
            warnings_hash_sha256: req.warnings_hash_sha256.clone(),
            actor: actor.clone(),
            consumed_at,
        };
        if let Err(rej) = verify_order_matches_consumption(&order_req, &token, &pending_consumption)
        {
            let out_err = commit_consume_rejection(
                tx,
                req,
                Some(token.token_id.as_str()),
                Some(token.account_id.as_str()),
                rej,
                &consumed_at_text,
            )
            .unwrap_err();
            return Err(out_err);
        }

        tx.execute(
            "INSERT INTO authorization_token_consumptions
             (token_id, consumption_id, request_hash_sha256, account_id, symbol, direction,
              requested_volume, requested_price, requested_stop_loss,
              verdict_hash_sha256, warnings_hash_sha256, actor, consumed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                token.token_id,
                req.consumption_id,
                req.request_hash_sha256,
                req.account_id,
                req.symbol,
                req.direction.as_str(),
                decimal_to_canonical_text(&req.requested_volume),
                decimal_to_canonical_text(&req.requested_price),
                decimal_to_canonical_text(&req.requested_stop_loss),
                req.verdict_hash_sha256,
                req.warnings_hash_sha256,
                actor,
                consumed_at_text,
            ],
        )
        .map_err(map_storage_err)?;

        insert_token_event_in_tx(
            &tx,
            Some(token.token_id.as_str()),
            Some(token.account_id.as_str()),
            AuthorizationTokenEventKind::Consumed,
            req.origin.as_str(),
            REASON_TOKEN_CONSUMED,
            &format!(
                "consumed atomically with order_id='{order_id}' consumption_id='{}'",
                req.consumption_id
            ),
            None,
            &actor,
            &consumed_at_text,
        )?;

        tx.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'AUTHORIZED', 'TRANSITION', ?3, ?4, ?5, ?6, ?7)",
            params![
                order_id,
                current.map(|s| s.as_str()),
                token.token_id,
                reason_code,
                reason_detail,
                actor,
                consumed_at_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();

        tx.commit().map_err(map_storage_err)?;

        let proof = OrderAuthorizationProof::seal_after_storage_commit(&token, req, consumed_at)?;
        let event = OrderEventRecord {
            event_seq,
            order_id: order_id.to_string(),
            from_state: current,
            to_state: OrderLifecycleState::Authorized,
            event_kind: OrderEventKind::Transition,
            token_id: Some(token.token_id),
            reason_code,
            reason_detail,
            actor,
            recorded_at: consumed_at,
        };
        Ok((proof, event))
    }

    pub fn count_token_consumptions(&self, token_id: &str) -> DomainResult<i64> {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM authorization_token_consumptions WHERE token_id = ?1",
                params![token_id],
                |r| r.get(0),
            )
            .map_err(map_storage_err)
    }

    pub fn get_token_consumption(
        &self,
        token_id: &str,
    ) -> DomainResult<Option<AuthorizationTokenConsumptionRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT token_id, consumption_id, request_hash_sha256, account_id, symbol,
                        direction, requested_volume, requested_price, requested_stop_loss,
                        verdict_hash_sha256, warnings_hash_sha256, actor, consumed_at
                 FROM authorization_token_consumptions
                 WHERE token_id = ?1",
                params![token_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, String>(11)?,
                        r.get::<_, String>(12)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)?;

        let Some((
            token_id,
            consumption_id,
            request_hash_sha256,
            account_id,
            symbol,
            direction_raw,
            requested_volume_raw,
            requested_price_raw,
            requested_stop_loss_raw,
            verdict_hash_sha256,
            warnings_hash_sha256,
            actor,
            consumed_at_raw,
        )) = row_opt
        else {
            return Ok(None);
        };

        Ok(Some(AuthorizationTokenConsumptionRecord {
            token_id,
            consumption_id,
            request_hash_sha256,
            account_id,
            symbol,
            direction: OrderDirection::parse(&direction_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt direction '{direction_raw}'"))
            })?,
            requested_volume: decimal_from_canonical_text(&requested_volume_raw)?,
            requested_price: decimal_from_canonical_text(&requested_price_raw)?,
            requested_stop_loss: decimal_from_canonical_text(&requested_stop_loss_raw)?,
            verdict_hash_sha256,
            warnings_hash_sha256,
            actor,
            consumed_at: utc_from_text(&consumed_at_raw)?,
        }))
    }

    pub fn list_token_events(
        &self,
        token_id: Option<&str>,
    ) -> DomainResult<Vec<AuthorizationTokenEventRecord>> {
        let mut out = Vec::new();
        let mut map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<_> {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        };

        let raw_rows: Vec<_> = match token_id {
            Some(tid) => {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT event_seq, token_id, account_id, event_kind, origin_attempted,
                                reason_code, reason_detail, kill_switch_event_seq, actor, recorded_at
                         FROM authorization_token_events
                         WHERE token_id = ?1
                         ORDER BY event_seq ASC",
                    )
                    .map_err(map_storage_err)?;
                let rows = stmt
                    .query_map(params![tid], &mut map_row)
                    .map_err(map_storage_err)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(map_storage_err)?;
                rows
            }
            None => {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT event_seq, token_id, account_id, event_kind, origin_attempted,
                                reason_code, reason_detail, kill_switch_event_seq, actor, recorded_at
                         FROM authorization_token_events
                         ORDER BY event_seq ASC",
                    )
                    .map_err(map_storage_err)?;
                let rows = stmt
                    .query_map([], &mut map_row)
                    .map_err(map_storage_err)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(map_storage_err)?;
                rows
            }
        };

        for (
            event_seq,
            token_id,
            account_id,
            event_kind_raw,
            origin_attempted,
            reason_code,
            reason_detail,
            kill_switch_event_seq,
            actor,
            recorded_at_raw,
        ) in raw_rows
        {
            let event_kind =
                AuthorizationTokenEventKind::parse(&event_kind_raw).ok_or_else(|| {
                    DomainError::StorageError(format!("corrupt event_kind '{event_kind_raw}'"))
                })?;
            out.push(AuthorizationTokenEventRecord {
                event_seq,
                token_id,
                account_id,
                event_kind,
                origin_attempted,
                reason_code,
                reason_detail,
                kill_switch_event_seq,
                actor,
                recorded_at: utc_from_text(&recorded_at_raw)?,
            });
        }
        Ok(out)
    }

    /// Creates an immutable order request row plus its initial `CREATED` (`PROPOSED`) event
    /// (`ARCHITECTURE` Bab 12.4, `FR-BOT-29` b).
    pub fn create_order_request(
        &mut self,
        req: &NewOrderRequest,
        clock: &dyn Clock,
    ) -> DomainResult<OrderEventRecord> {
        req.validate()?;
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        tx.execute(
            "INSERT INTO order_requests
             (order_id, request_hash_sha256, account_id, symbol, direction,
              requested_volume, worst_price, stop_loss, origin,
              verdict_hash_sha256, warnings_hash_sha256, actor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                req.order_id,
                req.request_hash_sha256,
                req.account_id,
                req.symbol,
                req.direction.as_str(),
                decimal_to_canonical_text(&req.requested_volume),
                decimal_to_canonical_text(&req.worst_price),
                decimal_to_canonical_text(&req.stop_loss),
                req.origin.as_str(),
                req.verdict_hash_sha256,
                req.warnings_hash_sha256,
                req.actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;

        tx.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, NULL, 'PROPOSED', 'CREATED', NULL, 'order_created',
                     'order request created in PROPOSED state', ?2, ?3)",
            params![req.order_id, req.actor, now_text],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;

        Ok(OrderEventRecord {
            event_seq,
            order_id: req.order_id.clone(),
            from_state: None,
            to_state: OrderLifecycleState::Proposed,
            event_kind: OrderEventKind::Created,
            token_id: None,
            reason_code: "order_created".to_string(),
            reason_detail: "order request created in PROPOSED state".to_string(),
            actor: req.actor.clone(),
            recorded_at: now,
        })
    }

    /// Appends an order lifecycle event after strictly validating the ARCHITECTURE Bab 12.4
    /// transition rules. `UNKNOWN` may exit only via `OrderEventKind::Reconciliation`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_order_event(
        &mut self,
        order_id: &str,
        to_state: OrderLifecycleState,
        event_kind: OrderEventKind,
        token_id: Option<&str>,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<OrderEventRecord> {
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let current_raw: Option<String> = tx
            .query_row(
                "SELECT to_state FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;

        let current = match current_raw {
            Some(ref raw) => Some(OrderLifecycleState::parse(raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{raw}'"))
            })?),
            None => None,
        };

        validate_order_transition(current, to_state, event_kind, token_id.is_some())?;

        // P15-01-A4: primary DB enforcement for PROPOSED -> AUTHORIZED.
        // Requires a committed consumption matching all 9 bound fields, and at most one order
        // authorized per token.
        if to_state == OrderLifecycleState::Authorized {
            let tid = token_id.ok_or_else(|| {
                DomainError::ValidationError(
                    "PROPOSED -> AUTHORIZED transition requires token_id".to_string(),
                )
            })?;
            let order_req = load_order_request_in_tx(&tx, order_id)?.ok_or_else(|| {
                DomainError::ValidationError(format!(
                    "{REASON_TOKEN_NOT_CONSUMED}: order_id '{order_id}' does not exist"
                ))
            })?;
            let token = load_token_in_tx(&tx, tid)?.ok_or_else(|| {
                DomainError::ValidationError(format!(
                    "{REASON_TOKEN_NOT_CONSUMED}: token '{tid}' does not exist"
                ))
            })?;
            let consumption = load_token_consumption_in_tx(&tx, tid)?.ok_or_else(|| {
                DomainError::ValidationError(format!(
                    "{REASON_TOKEN_NOT_CONSUMED}: token '{tid}' has no committed consumption row"
                ))
            })?;
            let already_bound_count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM order_events
                     WHERE to_state = 'AUTHORIZED' AND token_id = ?1",
                    params![tid],
                    |r| r.get(0),
                )
                .map_err(map_storage_err)?;
            if already_bound_count > 0 {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_TOKEN_ALREADY_BOUND_TO_ORDER}: token '{tid}' already authorized another order"
                )));
            }
            verify_order_matches_consumption(&order_req, &token, &consumption)
                .map_err(|r| r.to_domain_error())?;
        }

        // P15-01-A5 & P15-01-A6: enforce kill switch, expiry, and no-concurrent-SUBMITTED/UNKNOWN
        // inside the SAME BEGIN IMMEDIATE transaction for AUTHORIZED -> SUBMITTED.
        if to_state == OrderLifecycleState::Submitted {
            if let Err(rej) = verify_submit_gate_in_tx(&tx, order_id, now)? {
                return Err(rej.to_domain_error());
            }
        }

        tx.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                order_id,
                current.map(|s| s.as_str()),
                to_state.as_str(),
                event_kind.as_str(),
                token_id,
                reason_code,
                reason_detail,
                actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;

        Ok(OrderEventRecord {
            event_seq,
            order_id: order_id.to_string(),
            from_state: current,
            to_state,
            event_kind,
            token_id: token_id.map(str::to_string),
            reason_code,
            reason_detail,
            actor,
            recorded_at: now,
        })
    }

    pub fn current_order_state(&self, order_id: &str) -> DomainResult<Option<OrderLifecycleState>> {
        let raw_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT to_state FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        match raw_opt {
            Some(raw) => Ok(Some(OrderLifecycleState::parse(&raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{raw}'"))
            })?)),
            None => Ok(None),
        }
    }

    pub fn count_blocking_orders_for_account(&self, account_id: &str) -> DomainResult<(i64, i64)> {
        self.conn
            .query_row(
                "SELECT
                     COALESCE(SUM(CASE WHEN e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED') THEN 1 ELSE 0 END), 0),
                     COALESCE(SUM(CASE WHEN e.to_state = 'UNKNOWN' THEN 1 ELSE 0 END), 0)
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 WHERE r.account_id = ?1
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq)
                       FROM order_events e2
                       WHERE e2.order_id = r.order_id
                   )
                   AND e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED', 'UNKNOWN')",
                params![account_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(map_storage_err)
    }

    /// Idempotent startup recovery (`P15-01-A3`): transitions every order whose latest state
    /// is `SUBMITTED` to `UNKNOWN` with an explicit audit reason. Safe to call repeatedly.
    pub fn recover_submitted_orders_on_startup(
        &mut self,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<Vec<OrderEventRecord>> {
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let submitted_orders: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT r.order_id
                     FROM order_requests r
                     JOIN order_events e ON e.order_id = r.order_id
                     WHERE e.event_seq = (
                         SELECT MAX(e2.event_seq)
                         FROM order_events e2
                         WHERE e2.order_id = r.order_id
                     )
                     AND e.to_state = 'SUBMITTED'
                     ORDER BY r.order_id ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        };

        let mut events = Vec::with_capacity(submitted_orders.len());
        for order_id in submitted_orders {
            tx.execute(
                "INSERT INTO order_events
                 (order_id, from_state, to_state, event_kind, token_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, 'SUBMITTED', 'UNKNOWN', 'TRANSITION', NULL, ?2, ?3, ?4, ?5)",
                params![
                    order_id,
                    REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
                    reason_detail,
                    actor,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
            let event_seq = tx.last_insert_rowid();
            events.push(OrderEventRecord {
                event_seq,
                order_id,
                from_state: Some(OrderLifecycleState::Submitted),
                to_state: OrderLifecycleState::Unknown,
                event_kind: OrderEventKind::Transition,
                token_id: None,
                reason_code: REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN.to_string(),
                reason_detail: reason_detail.clone(),
                actor: actor.clone(),
                recorded_at: now,
            });
        }

        tx.commit().map_err(map_storage_err)?;
        Ok(events)
    }

    pub fn count_unknown_orders_for_account(&self, account_id: &str) -> DomainResult<i64> {
        self.conn
            .query_row(
                "SELECT COUNT(*)
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 WHERE r.account_id = ?1
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq)
                       FROM order_events e2
                       WHERE e2.order_id = r.order_id
                   )
                   AND e.to_state = 'UNKNOWN'",
                params![account_id],
                |r| r.get(0),
            )
            .map_err(map_storage_err)
    }

    pub fn list_order_events(&self, order_id: &str) -> DomainResult<Vec<OrderEventRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_seq, order_id, from_state, to_state, event_kind,
                        token_id, reason_code, reason_detail, actor, recorded_at
                 FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![order_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;

        let mut out = Vec::with_capacity(rows.len());
        for (
            event_seq,
            order_id,
            from_raw,
            to_raw,
            kind_raw,
            token_id,
            reason_code,
            reason_detail,
            actor,
            recorded_at_raw,
        ) in rows
        {
            let from_state = match from_raw {
                Some(ref s) => Some(OrderLifecycleState::parse(s).ok_or_else(|| {
                    DomainError::StorageError(format!("corrupt order_events.from_state '{s}'"))
                })?),
                None => None,
            };
            let to_state = OrderLifecycleState::parse(&to_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{to_raw}'"))
            })?;
            let event_kind = OrderEventKind::parse(&kind_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.event_kind '{kind_raw}'"))
            })?;
            out.push(OrderEventRecord {
                event_seq,
                order_id,
                from_state,
                to_state,
                event_kind,
                token_id,
                reason_code,
                reason_detail,
                actor,
                recorded_at: utc_from_text(&recorded_at_raw)?,
            });
        }
        Ok(out)
    }

    /// Test-support convenience wrapper without a pre-send baseline snapshot (`P21-02-A6`).
    /// Production callers MUST use [`Self::begin_order_submission_with_baseline`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn begin_order_submission(
        &mut self,
        order_id: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<SubmissionGateOutcome> {
        self.begin_order_submission_with_baseline(order_id, &[], actor, clock)
    }

    pub fn begin_order_submission_with_baseline(
        &mut self,
        order_id: &str,
        baseline_position_ids: &[String],
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<SubmissionGateOutcome> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let mut sorted_baseline: Vec<String> = baseline_position_ids
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        sorted_baseline.sort();
        sorted_baseline.dedup();
        let baseline_json = serde_json::to_string(&sorted_baseline)
            .map_err(|e| DomainError::StorageError(format!("serialize baseline positions: {e}")))?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let current_raw: Option<String> = tx
            .query_row(
                "SELECT to_state FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let current = match current_raw {
            Some(ref raw) => OrderLifecycleState::parse(raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{raw}'"))
            })?,
            None => {
                return Err(DomainError::ValidationError(format!(
                    "order_id '{order_id}' does not exist"
                )));
            }
        };
        if current != OrderLifecycleState::Authorized {
            return Err(DomainError::ValidationError(format!(
                "begin_order_submission requires AUTHORIZED state, got {}",
                current.as_str()
            )));
        }

        match verify_submit_gate_in_tx(&tx, order_id, now)? {
            Err(rejection) => {
                tx.execute(
                    "INSERT INTO order_events
                     (order_id, from_state, to_state, event_kind, token_id,
                      reason_code, reason_detail, actor, recorded_at)
                     VALUES (?1, 'AUTHORIZED', 'REJECTED', 'TRANSITION', NULL, ?2, ?3, ?4, ?5)",
                    params![
                        order_id,
                        rejection.reason_code,
                        rejection.detail,
                        actor,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                let event_seq = tx.last_insert_rowid();
                tx.commit().map_err(map_storage_err)?;
                Ok(SubmissionGateOutcome::RejectedBeforeSend {
                    reason_code: rejection.reason_code.to_string(),
                    reason_detail: rejection.detail.clone(),
                    event: OrderEventRecord {
                        event_seq,
                        order_id: order_id.to_string(),
                        from_state: Some(OrderLifecycleState::Authorized),
                        to_state: OrderLifecycleState::Rejected,
                        event_kind: OrderEventKind::Transition,
                        token_id: None,
                        reason_code: rejection.reason_code.to_string(),
                        reason_detail: rejection.detail,
                        actor,
                        recorded_at: now,
                    },
                })
            }
            Ok((order_req, token)) => {
                let idempotency_key = derive_order_idempotency_key(order_id);
                tx.execute(
                    "INSERT INTO order_submissions
                     (order_id, account_id, token_id, idempotency_key,
                      baseline_position_ids_json, submitted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        order_id,
                        order_req.account_id,
                        token.token_id,
                        idempotency_key,
                        baseline_json,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                tx.execute(
                    "INSERT INTO order_events
                     (order_id, from_state, to_state, event_kind, token_id,
                      reason_code, reason_detail, actor, recorded_at)
                     VALUES (?1, 'AUTHORIZED', 'SUBMITTED', 'TRANSITION', ?2,
                             'submit_gate_passed', ?3, ?4, ?5)",
                    params![
                        order_id,
                        token.token_id,
                        format!("idempotency_key={idempotency_key}"),
                        actor,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                let event_seq = tx.last_insert_rowid();
                tx.commit().map_err(map_storage_err)?;
                let token_id = token.token_id;
                Ok(SubmissionGateOutcome::ReadyToSend {
                    idempotency_key: idempotency_key.clone(),
                    token_id: token_id.clone(),
                    submission: OrderSubmissionRecord {
                        order_id: order_id.to_string(),
                        account_id: order_req.account_id,
                        token_id: token_id.clone(),
                        idempotency_key: idempotency_key.clone(),
                        baseline_position_ids: sorted_baseline,
                        submitted_at: now,
                    },
                    event: OrderEventRecord {
                        event_seq,
                        order_id: order_id.to_string(),
                        from_state: Some(OrderLifecycleState::Authorized),
                        to_state: OrderLifecycleState::Submitted,
                        event_kind: OrderEventKind::Transition,
                        token_id: Some(token_id),
                        reason_code: "submit_gate_passed".to_string(),
                        reason_detail: format!("idempotency_key={idempotency_key}"),
                        actor,
                        recorded_at: now,
                    },
                })
            }
        }
    }

    /// Atomically records `OPERATION_ACCEPTED` and transitions `SUBMITTED -> ACKNOWLEDGED` (`P21-02-A1`).
    pub fn record_order_accepted_atomically(
        &mut self,
        order_id: &str,
        operation_id: &str,
        client_request_id: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderBrokerUpdateRecord, OrderEventRecord)> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let upd = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            OrderBrokerUpdateKind::OperationAccepted,
            Some(operation_id),
            Some(client_request_id),
            None,
            None,
            ProtectionStatus::Unknown,
            None,
            None,
            "broker accepted open_position request",
            now,
            &now_text,
        )?;
        let ev = insert_order_event_validated_in_tx(
            &tx,
            order_id,
            OrderLifecycleState::Acknowledged,
            OrderEventKind::Transition,
            None,
            "broker_accepted",
            &format!("operation_id={operation_id}"),
            &actor,
            now,
            &now_text,
        )?;
        tx.commit().map_err(map_storage_err)?;
        Ok((upd, ev))
    }

    /// Atomically records `SNAPSHOT_VERIFIED (PROTECTED)` and transitions order to `FILLED` (`P21-02-A1`).
    #[allow(clippy::too_many_arguments)]
    pub fn finalize_order_filled_protected_atomically(
        &mut self,
        order_id: &str,
        operation_id: Option<&str>,
        broker_position_id: &str,
        broker_order_id: Option<&str>,
        event_kind: OrderEventKind,
        reason_code: &str,
        detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderBrokerUpdateRecord, OrderEventRecord)> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let upd = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            OrderBrokerUpdateKind::SnapshotVerified,
            operation_id,
            None,
            Some(broker_position_id),
            broker_order_id,
            ProtectionStatus::Protected,
            None,
            None,
            detail,
            now,
            &now_text,
        )?;
        let ev = insert_order_event_validated_in_tx(
            &tx,
            order_id,
            OrderLifecycleState::Filled,
            event_kind,
            None,
            reason_code,
            detail,
            &actor,
            now,
            &now_text,
        )?;
        tx.commit().map_err(map_storage_err)?;
        Ok((upd, ev))
    }

    /// Atomically activates the account kill switch, records `PROTECTION_ALARM (UNPROTECTED)`
    /// linked to `kill_switch_event_seq`, and transitions the order to `FILLED` (`P21-02-A1`).
    #[allow(clippy::too_many_arguments)]
    pub fn finalize_order_filled_unprotected_atomically(
        &mut self,
        order_id: &str,
        account_id: &str,
        operation_id: Option<&str>,
        broker_position_id: &str,
        broker_order_id: Option<&str>,
        event_kind: OrderEventKind,
        alarm_code: &str,
        detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderBrokerUpdateRecord, OrderEventRecord, i64)> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let (ks_seq, _report) = activate_kill_switch_in_tx(
            &tx,
            &KillSwitchScope::Account(account_id.to_string()),
            KillSwitchTriggerSource::Automatic,
            alarm_code,
            detail,
            &actor,
            &now_text,
        )?;
        let upd = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            OrderBrokerUpdateKind::ProtectionAlarm,
            operation_id,
            None,
            Some(broker_position_id),
            broker_order_id,
            ProtectionStatus::Unprotected,
            Some(alarm_code),
            Some(ks_seq),
            detail,
            now,
            &now_text,
        )?;
        let ev = insert_order_event_validated_in_tx(
            &tx,
            order_id,
            OrderLifecycleState::Filled,
            event_kind,
            None,
            alarm_code,
            detail,
            &actor,
            now,
            &now_text,
        )?;
        tx.commit().map_err(map_storage_err)?;
        Ok((upd, ev, ks_seq))
    }

    /// Atomically activates the account kill switch and records `PROTECTION_ALARM (UNPROTECTED)`
    /// while keeping the order `UNKNOWN` (`P21-02-A3` missing SL without `operation_id`).
    #[allow(clippy::too_many_arguments)]
    pub fn record_unprotected_alarm_keeping_unknown_atomically(
        &mut self,
        order_id: &str,
        account_id: &str,
        operation_id: Option<&str>,
        broker_position_id: Option<&str>,
        broker_order_id: Option<&str>,
        alarm_code: &str,
        detail: &str,
        transition_to_unknown: bool,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderBrokerUpdateRecord, Option<OrderEventRecord>, i64)> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let (ks_seq, _report) = activate_kill_switch_in_tx(
            &tx,
            &KillSwitchScope::Account(account_id.to_string()),
            KillSwitchTriggerSource::Automatic,
            alarm_code,
            detail,
            &actor,
            &now_text,
        )?;
        let upd = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            OrderBrokerUpdateKind::ProtectionAlarm,
            operation_id,
            None,
            broker_position_id,
            broker_order_id,
            ProtectionStatus::Unprotected,
            Some(alarm_code),
            Some(ks_seq),
            detail,
            now,
            &now_text,
        )?;
        let ev = if transition_to_unknown {
            Some(insert_order_event_validated_in_tx(
                &tx,
                order_id,
                OrderLifecycleState::Unknown,
                OrderEventKind::Transition,
                None,
                alarm_code,
                detail,
                &actor,
                now,
                &now_text,
            )?)
        } else {
            None
        };
        tx.commit().map_err(map_storage_err)?;
        Ok((upd, ev, ks_seq))
    }

    /// Atomically appends an `order_broker_updates` row and an optional `order_events` transition.
    #[allow(clippy::too_many_arguments)]
    pub fn record_order_update_and_event_atomically(
        &mut self,
        order_id: &str,
        update_kind: OrderBrokerUpdateKind,
        operation_id: Option<&str>,
        client_request_id: Option<&str>,
        broker_position_id: Option<&str>,
        broker_order_id: Option<&str>,
        protection_status: ProtectionStatus,
        alarm_code: Option<&str>,
        detail: &str,
        maybe_event: Option<(OrderLifecycleState, OrderEventKind, &str, &str)>,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(OrderBrokerUpdateRecord, Option<OrderEventRecord>)> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let upd = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            update_kind,
            operation_id,
            client_request_id,
            broker_position_id,
            broker_order_id,
            protection_status,
            alarm_code,
            None,
            detail,
            now,
            &now_text,
        )?;
        let ev = match maybe_event {
            Some((to_state, event_kind, reason_code, reason_detail)) => {
                Some(insert_order_event_validated_in_tx(
                    &tx,
                    order_id,
                    to_state,
                    event_kind,
                    None,
                    reason_code,
                    reason_detail,
                    &actor,
                    now,
                    &now_text,
                )?)
            }
            None => None,
        };
        tx.commit().map_err(map_storage_err)?;
        Ok((upd, ev))
    }

    /// Startup defense for legacy/interrupted rows (`P21-02-A1` c): if any `PROTECTION_ALARM`
    /// row for `account_id` lacks a linked `kill_switch_event_seq` and has no active kill switch
    /// activation at or after it, activate the account kill switch immediately.
    pub fn ensure_kill_switch_for_unhandled_protection_alarms(
        &mut self,
        account_id: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<usize> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let unhandled: Vec<(i64, String, Option<String>)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT u.update_seq, u.order_id, u.broker_position_id
                     FROM order_broker_updates u
                     JOIN order_requests r ON r.order_id = u.order_id
                     WHERE r.account_id = ?1
                       AND u.update_kind = 'PROTECTION_ALARM'
                       AND u.kill_switch_event_seq IS NULL
                       AND NOT EXISTS (
                           SELECT 1 FROM kill_switch_events k
                           WHERE k.state = 'active'
                             AND ((k.scope_type = 'global' AND k.scope_key = 'global')
                               OR (k.scope_type = 'account' AND k.scope_key = r.account_id))
                             AND k.recorded_at >= u.recorded_at
                       )
                     ORDER BY u.update_seq ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map(params![account_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        };
        if !unhandled.is_empty() {
            let detail = format!(
                "recovery activated account kill switch for {} unhandled PROTECTION_ALARM row(s)",
                unhandled.len()
            );
            activate_kill_switch_in_tx(
                &tx,
                &KillSwitchScope::Account(account_id.to_string()),
                KillSwitchTriggerSource::Automatic,
                REASON_UNPROTECTED_POSITION_MISSING_SL,
                &detail,
                &actor,
                &now_text,
            )?;
        }
        tx.commit().map_err(map_storage_err)?;
        Ok(unhandled.len())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_order_broker_update(
        &mut self,
        order_id: &str,
        update_kind: OrderBrokerUpdateKind,
        operation_id: Option<&str>,
        client_request_id: Option<&str>,
        broker_position_id: Option<&str>,
        broker_order_id: Option<&str>,
        protection_status: ProtectionStatus,
        alarm_code: Option<&str>,
        detail: &str,
        clock: &dyn Clock,
    ) -> DomainResult<OrderBrokerUpdateRecord> {
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let rec = insert_order_broker_update_in_tx(
            &tx,
            order_id,
            update_kind,
            operation_id,
            client_request_id,
            broker_position_id,
            broker_order_id,
            protection_status,
            alarm_code,
            None,
            detail,
            now,
            &now_text,
        )?;
        tx.commit().map_err(map_storage_err)?;
        Ok(rec)
    }

    pub fn list_order_broker_updates(
        &self,
        order_id: &str,
    ) -> DomainResult<Vec<OrderBrokerUpdateRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT update_seq, order_id, update_kind, operation_id, client_request_id,
                        broker_position_id, broker_order_id, protection_status, alarm_code,
                        kill_switch_event_seq, detail, recorded_at
                 FROM order_broker_updates
                 WHERE order_id = ?1
                 ORDER BY update_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![order_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;

        let mut out = Vec::with_capacity(rows.len());
        for (
            update_seq,
            order_id,
            kind_raw,
            operation_id,
            client_request_id,
            broker_position_id,
            broker_order_id,
            prot_raw,
            alarm_code,
            kill_switch_event_seq,
            detail,
            recorded_at_raw,
        ) in rows
        {
            let update_kind = OrderBrokerUpdateKind::parse(&kind_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt update_kind '{kind_raw}'"))
            })?;
            let protection_status = ProtectionStatus::parse(&prot_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt protection_status '{prot_raw}'"))
            })?;
            out.push(OrderBrokerUpdateRecord {
                update_seq,
                order_id,
                update_kind,
                operation_id,
                client_request_id,
                broker_position_id,
                broker_order_id,
                protection_status,
                alarm_code,
                kill_switch_event_seq,
                detail,
                recorded_at: utc_from_text(&recorded_at_raw)?,
            });
        }
        Ok(out)
    }

    pub fn latest_operation_id_for_order(&self, order_id: &str) -> DomainResult<Option<String>> {
        self.conn
            .query_row(
                "SELECT operation_id FROM order_broker_updates
                 WHERE order_id = ?1 AND operation_id IS NOT NULL
                 ORDER BY update_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)
    }

    pub fn get_order_request(&self, order_id: &str) -> DomainResult<Option<NewOrderRequest>> {
        let tx = self.conn.unchecked_transaction().map_err(map_storage_err)?;
        load_order_request_in_tx(&tx, order_id)
    }

    pub fn get_order_submission(
        &self,
        order_id: &str,
    ) -> DomainResult<Option<OrderSubmissionRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT order_id, account_id, token_id, idempotency_key,
                        baseline_position_ids_json, submitted_at
                 FROM order_submissions
                 WHERE order_id = ?1",
                params![order_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((
            order_id,
            account_id,
            token_id,
            idempotency_key,
            baseline_json,
            submitted_at_raw,
        )) = row_opt
        else {
            return Ok(None);
        };
        let baseline_position_ids: Vec<String> = serde_json::from_str(&baseline_json)
            .map_err(|e| DomainError::StorageError(format!("corrupt baseline JSON: {e}")))?;
        Ok(Some(OrderSubmissionRecord {
            order_id,
            account_id,
            token_id,
            idempotency_key,
            baseline_position_ids,
            submitted_at: utc_from_text(&submitted_at_raw)?,
        }))
    }

    pub fn latest_submitted_at_for_order(
        &self,
        order_id: &str,
    ) -> DomainResult<Option<DateTime<Utc>>> {
        if let Some(sub) = self.get_order_submission(order_id)? {
            return Ok(Some(sub.submitted_at));
        }
        let raw_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT recorded_at FROM order_events
                 WHERE order_id = ?1 AND to_state = 'SUBMITTED'
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        match raw_opt {
            Some(raw) => Ok(Some(utc_from_text(&raw)?)),
            None => Ok(None),
        }
    }

    pub fn list_orders_in_state(&self, state: OrderLifecycleState) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.order_id
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 WHERE e.event_seq = (
                     SELECT MAX(e2.event_seq)
                     FROM order_events e2
                     WHERE e2.order_id = r.order_id
                 )
                 AND e.to_state = ?1
                 ORDER BY r.order_id ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![state.as_str()], |r| r.get::<_, String>(0))
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        Ok(rows)
    }

    /// Returns broker position IDs claimed by OTHER orders (`order_id != exclude_order_id`)
    /// so reconciliation never treats an order's own prior row as claimed by someone else (`P21-02-A1` b).
    pub fn claimed_broker_position_ids_excluding_order(
        &self,
        exclude_order_id: &str,
    ) -> DomainResult<BTreeSet<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT broker_position_id FROM order_broker_updates
                 WHERE broker_position_id IS NOT NULL AND order_id != ?1",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![exclude_order_id], |r| r.get::<_, String>(0))
            .map_err(map_storage_err)?
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(map_storage_err)?;
        Ok(rows)
    }

    /// Checks whether a position close is currently blocked by an unresolved order on
    /// `account_id` or an unresolved close on the exact same `broker_position_id` (`P21-02-A2`).
    /// Does NOT block on kill switch (`FR-BOT-29` c) or on closes for other positions.
    pub fn has_blocking_state_for_close(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<Option<(&'static str, String)>> {
        let tx = self.conn.unchecked_transaction().map_err(map_storage_err)?;
        if let Err(rej) = check_blocking_orders_only_for_account_in_tx(&tx, account_id) {
            return Ok(Some((rej.reason_code, rej.detail)));
        }
        if let Err(rej) =
            check_blocking_close_for_position_in_tx(&tx, account_id, broker_position_id)
        {
            return Ok(Some((rej.reason_code, rej.detail)));
        }
        Ok(None)
    }

    /// Reads the latest `position_close_events.event_seq` for `(account_id, broker_position_id)`
    /// (`P21-02-A7`). Returns `0` when no close events exist for that position.
    pub fn latest_close_event_seq_for_position(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<i64> {
        let tx = self.conn.unchecked_transaction().map_err(map_storage_err)?;
        latest_close_event_seq_for_position_in_tx(&tx, account_id, broker_position_id)
    }

    /// Atomically checks whether a close is blocked inside ONE `BEGIN IMMEDIATE` transaction
    /// (`P21-02-A8`). If unblocked (for example, the blocker finished before acquiring the write
    /// lock), writes NOTHING and returns `Ok(None)` so this fast path can never leave `SUBMITTED`.
    pub fn record_position_close_rejection_if_blocked(
        &mut self,
        req: &PositionCloseRequest,
        clock: &dyn Clock,
    ) -> DomainResult<Option<PositionCloseGateOutcome>> {
        req.validate()?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let idempotency_key = derive_close_idempotency_key(&req.close_id);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let block_res = check_blocking_orders_only_for_account_in_tx(&tx, &req.account_id)
            .and_then(|()| {
                check_blocking_close_for_position_in_tx(
                    &tx,
                    &req.account_id,
                    &req.broker_position_id,
                )
            });
        let Err(rejection) = block_res else {
            return Ok(None);
        };

        tx.execute(
            "INSERT INTO position_close_requests
             (close_id, account_id, broker_position_id, requested_volume,
              baseline_position_volume, idempotency_key, actor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                req.close_id,
                req.account_id,
                req.broker_position_id,
                req.requested_volume.as_ref().map(decimal_to_canonical_text),
                decimal_to_canonical_text(&Decimal::ZERO),
                idempotency_key,
                req.actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;

        tx.execute(
            "INSERT INTO position_close_events
             (close_id, from_state, to_state, event_kind, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, NULL, 'REJECTED', 'CREATED', NULL, ?2, ?3, ?4, ?5)",
            params![
                req.close_id,
                rejection.reason_code,
                rejection.detail,
                req.actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(Some(PositionCloseGateOutcome::RejectedBeforeSend {
            reason_code: rejection.reason_code.to_string(),
            reason_detail: rejection.detail.clone(),
            event: PositionCloseEventRecord {
                event_seq,
                close_id: req.close_id.clone(),
                from_state: None,
                to_state: PositionCloseState::Rejected,
                event_kind: OrderEventKind::Created,
                operation_id: None,
                reason_code: rejection.reason_code.to_string(),
                reason_detail: rejection.detail,
                actor: req.actor.clone(),
                recorded_at: now,
            },
        }))
    }

    /// Starts an explicit position close request (`FR-BOT-29` c, `P21-02-A2`, `P21-02-A7`).
    /// Intentionally does **NOT** check the kill switch: closing risk must succeed while
    /// kill switch is active. Rejects when:
    /// 1. the account has blocking `SUBMITTED`/`ACKNOWLEDGED`/`UNKNOWN` orders, OR
    /// 2. the exact same `broker_position_id` has an unresolved close, OR
    /// 3. `latest_close_event_seq_for_position` changed from `expected_close_event_seq`
    ///    between the pre-snapshot check and this `BEGIN IMMEDIATE` gate (`stale_position_snapshot`).
    pub fn begin_position_close(
        &mut self,
        req: &PositionCloseRequest,
        baseline_position_volume: Decimal,
        expected_close_event_seq: i64,
        clock: &dyn Clock,
    ) -> DomainResult<PositionCloseGateOutcome> {
        req.validate()?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let idempotency_key = derive_close_idempotency_key(&req.close_id);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let current_close_seq = latest_close_event_seq_for_position_in_tx(
            &tx,
            &req.account_id,
            &req.broker_position_id,
        )?;

        tx.execute(
            "INSERT INTO position_close_requests
             (close_id, account_id, broker_position_id, requested_volume,
              baseline_position_volume, idempotency_key, actor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                req.close_id,
                req.account_id,
                req.broker_position_id,
                req.requested_volume.as_ref().map(decimal_to_canonical_text),
                decimal_to_canonical_text(&baseline_position_volume),
                idempotency_key,
                req.actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;

        let block_res = check_blocking_orders_only_for_account_in_tx(&tx, &req.account_id)
            .and_then(|()| {
                check_blocking_close_for_position_in_tx(
                    &tx,
                    &req.account_id,
                    &req.broker_position_id,
                )
            })
            .and_then(|()| {
                if current_close_seq != expected_close_event_seq {
                    Err(TokenRejection::new(
                        REASON_STALE_POSITION_SNAPSHOT,
                        format!(
                            "position '{}' on account '{}' close event_seq changed from {expected_close_event_seq} to {current_close_seq} between snapshot and gate",
                            req.broker_position_id, req.account_id
                        ),
                    ))
                } else {
                    Ok(())
                }
            });
        if let Err(rejection) = block_res {
            tx.execute(
                "INSERT INTO position_close_events
                 (close_id, from_state, to_state, event_kind, operation_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, NULL, 'REJECTED', 'CREATED', NULL, ?2, ?3, ?4, ?5)",
                params![
                    req.close_id,
                    rejection.reason_code,
                    rejection.detail,
                    req.actor,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
            let event_seq = tx.last_insert_rowid();
            tx.commit().map_err(map_storage_err)?;
            return Ok(PositionCloseGateOutcome::RejectedBeforeSend {
                reason_code: rejection.reason_code.to_string(),
                reason_detail: rejection.detail.clone(),
                event: PositionCloseEventRecord {
                    event_seq,
                    close_id: req.close_id.clone(),
                    from_state: None,
                    to_state: PositionCloseState::Rejected,
                    event_kind: OrderEventKind::Created,
                    operation_id: None,
                    reason_code: rejection.reason_code.to_string(),
                    reason_detail: rejection.detail,
                    actor: req.actor.clone(),
                    recorded_at: now,
                },
            });
        }

        tx.execute(
            "INSERT INTO position_close_events
             (close_id, from_state, to_state, event_kind, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, NULL, 'SUBMITTED', 'CREATED', NULL, ?2, ?3, ?4, ?5)",
            params![
                req.close_id,
                REASON_CLOSE_SUBMITTED,
                format!("idempotency_key={idempotency_key}"),
                req.actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(PositionCloseGateOutcome::ReadyToSend {
            idempotency_key: idempotency_key.clone(),
            event: PositionCloseEventRecord {
                event_seq,
                close_id: req.close_id.clone(),
                from_state: None,
                to_state: PositionCloseState::Submitted,
                event_kind: OrderEventKind::Created,
                operation_id: None,
                reason_code: REASON_CLOSE_SUBMITTED.to_string(),
                reason_detail: format!("idempotency_key={idempotency_key}"),
                actor: req.actor.clone(),
                recorded_at: now,
            },
        })
    }

    /// Idempotent startup recovery for close requests (`P21-02-A2`): transitions `SUBMITTED`
    /// and `ACKNOWLEDGED` close requests for `account_id` to `UNKNOWN`.
    pub fn recover_in_flight_closes_on_startup(
        &mut self,
        account_id: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<Vec<PositionCloseEventRecord>> {
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let in_flight: Vec<(String, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT r.close_id, e.to_state
                     FROM position_close_requests r
                     JOIN position_close_events e ON e.close_id = r.close_id
                     WHERE r.account_id = ?1
                       AND e.event_seq = (
                           SELECT MAX(e2.event_seq)
                           FROM position_close_events e2
                           WHERE e2.close_id = r.close_id
                       )
                       AND e.to_state IN ('SUBMITTED', 'ACKNOWLEDGED')
                     ORDER BY r.close_id ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map(params![account_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        };
        let mut events = Vec::with_capacity(in_flight.len());
        for (close_id, from_raw) in in_flight {
            let from_state = PositionCloseState::parse(&from_raw).ok_or_else(|| {
                DomainError::StorageError(format!(
                    "corrupt position_close_events.to_state '{from_raw}'"
                ))
            })?;
            tx.execute(
                "INSERT INTO position_close_events
                 (close_id, from_state, to_state, event_kind, operation_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, ?2, 'UNKNOWN', 'TRANSITION', NULL, ?3, ?4, ?5, ?6)",
                params![
                    close_id,
                    from_raw,
                    REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN,
                    reason_detail,
                    actor,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
            let event_seq = tx.last_insert_rowid();
            events.push(PositionCloseEventRecord {
                event_seq,
                close_id,
                from_state: Some(from_state),
                to_state: PositionCloseState::Unknown,
                event_kind: OrderEventKind::Transition,
                operation_id: None,
                reason_code: REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN.to_string(),
                reason_detail: reason_detail.clone(),
                actor: actor.clone(),
                recorded_at: now,
            });
        }
        tx.commit().map_err(map_storage_err)?;
        Ok(events)
    }

    pub fn list_closes_in_state_for_account(
        &self,
        account_id: &str,
        state: PositionCloseState,
    ) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.close_id
                 FROM position_close_requests r
                 JOIN position_close_events e ON e.close_id = r.close_id
                 WHERE r.account_id = ?1
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq)
                       FROM position_close_events e2
                       WHERE e2.close_id = r.close_id
                   )
                   AND e.to_state = ?2
                 ORDER BY r.close_id ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id, state.as_str()], |r| {
                r.get::<_, String>(0)
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        Ok(rows)
    }

    pub fn get_position_close_request(
        &self,
        close_id: &str,
    ) -> DomainResult<Option<PositionCloseRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT close_id, account_id, broker_position_id, requested_volume,
                        baseline_position_volume, idempotency_key, actor, created_at
                 FROM position_close_requests
                 WHERE close_id = ?1",
                params![close_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((
            close_id,
            account_id,
            broker_position_id,
            req_vol_raw,
            base_vol_raw,
            idempotency_key,
            actor,
            created_at_raw,
        )) = row_opt
        else {
            return Ok(None);
        };
        let requested_volume = match req_vol_raw {
            Some(ref s) => Some(decimal_from_canonical_text(s)?),
            None => None,
        };
        Ok(Some(PositionCloseRecord {
            close_id,
            account_id,
            broker_position_id,
            requested_volume,
            baseline_position_volume: decimal_from_canonical_text(&base_vol_raw)?,
            idempotency_key,
            actor,
            created_at: utc_from_text(&created_at_raw)?,
        }))
    }

    pub fn latest_operation_id_for_close(&self, close_id: &str) -> DomainResult<Option<String>> {
        self.conn
            .query_row(
                "SELECT operation_id FROM position_close_events
                 WHERE close_id = ?1 AND operation_id IS NOT NULL
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![close_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_position_close_event(
        &mut self,
        close_id: &str,
        to_state: PositionCloseState,
        event_kind: OrderEventKind,
        operation_id: Option<&str>,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<PositionCloseEventRecord> {
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let current_raw: Option<String> = tx
            .query_row(
                "SELECT to_state FROM position_close_events
                 WHERE close_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![close_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let current = match current_raw {
            Some(ref raw) => Some(PositionCloseState::parse(raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt position_close_events.to_state '{raw}'"))
            })?),
            None => None,
        };
        if let Some(prev) = current {
            if prev.is_terminal() {
                return Err(DomainError::ValidationError(format!(
                    "cannot transition close request '{close_id}' from terminal state {}",
                    prev.as_str()
                )));
            }
            if prev == PositionCloseState::Unknown && event_kind != OrderEventKind::Reconciliation {
                return Err(DomainError::ValidationError(format!(
                    "cannot exit UNKNOWN close state for '{close_id}' via {:?}; RECONCILIATION required",
                    event_kind
                )));
            }
        }
        tx.execute(
            "INSERT INTO position_close_events
             (close_id, from_state, to_state, event_kind, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                close_id,
                current.map(|s| s.as_str()),
                to_state.as_str(),
                event_kind.as_str(),
                operation_id,
                reason_code,
                reason_detail,
                actor,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(PositionCloseEventRecord {
            event_seq,
            close_id: close_id.to_string(),
            from_state: current,
            to_state,
            event_kind,
            operation_id: operation_id.map(str::to_string),
            reason_code,
            reason_detail,
            actor,
            recorded_at: now,
        })
    }

    pub fn current_position_close_state(
        &self,
        close_id: &str,
    ) -> DomainResult<Option<PositionCloseState>> {
        let raw_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT to_state FROM position_close_events
                 WHERE close_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![close_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        match raw_opt {
            Some(raw) => Ok(Some(PositionCloseState::parse(&raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt position_close_events.to_state '{raw}'"))
            })?)),
            None => Ok(None),
        }
    }
}
