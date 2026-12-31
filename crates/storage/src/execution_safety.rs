//! Persistent kill switch, single-use authorization tokens, and minimal order log
//! (`P15-01`, `P1-E5` partial, `FR-RISK-10`, `FR-RISK-11`, `FR-BOT-09`, `FR-BOT-29`,
//! `ARCHITECTURE` Bab 12.4).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aiges_domain::{
    decimal_from_canonical_text, decimal_to_canonical_text, derive_close_idempotency_key,
    derive_order_idempotency_key, is_drawdown_breached, trading_day_utc, trading_week_utc,
    utc_from_text, utc_to_text, validate_human_resolution_actor, validate_non_empty_text,
    validate_order_transition, validate_origin_for_p1501, validate_safe_id,
    verify_order_matches_consumption, verify_token_consumption_bounds, AccountSafetyStatusReport,
    AuthorizationOrigin, AuthorizationTokenConsumptionRecord, AuthorizationTokenEventKind,
    AuthorizationTokenEventRecord, Clock, ConsumeAuthorizationTokenRequest, Decimal, DispatchKind,
    DispatchLeaseRecord, DomainError, DomainResult, DrawdownEvaluation, DrawdownHorizon,
    DrawdownLimits, DrawdownPeakResetRecord, EngineRunRecord, EntryActivationAction,
    EntryActivationEventRecord, EquityObservationRecord, FindingSeverity,
    IssueAuthorizationTokenRequest, IssuedAuthorizationToken as DomainIssuedAuthorizationToken,
    KillSwitchEventRecord, KillSwitchReadSource, KillSwitchScope, KillSwitchState,
    KillSwitchStatusReport, KillSwitchTriggerSource, NewOrderRequest, OrderAuthorizationProof,
    OrderBrokerUpdateKind, OrderBrokerUpdateRecord, OrderDirection, OrderEventKind,
    OrderEventRecord, OrderLifecycleState, OrderSubmissionRecord, PositionCloseEventRecord,
    PositionCloseRecord, PositionCloseRequest, PositionCloseState, PositionReconciliationEventKind,
    PositionReconciliationEventRecord, ProtectionStatus, ReconciliationFindingKind,
    ReconciliationFindingRecord, ReconciliationRunRecord, ReconciliationStatus, TokenRejection,
    DEFAULT_DISPATCH_MAX_DURATION_SECS, GLOBAL_KILL_SWITCH_SCOPE_KEY,
    PROPOSED_RECONCILE_MAX_AGE_SECS, REASON_BLOCKING_CLOSE_FOR_POSITION, REASON_CLOCK_ROLLBACK,
    REASON_CLOSE_SUBMITTED, REASON_DRAWDOWN_LIMIT, REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED,
    REASON_ENTRY_ACTIVATED, REASON_ENTRY_DEACTIVATED, REASON_ENTRY_NOT_ACTIVE,
    REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN, REASON_FORBIDDEN_ORIGIN, REASON_KILL_SWITCH_ACTIVE,
    REASON_KILL_SWITCH_REVOKED, REASON_MANUAL_DEACTIVATION, REASON_NO_CLEAN_RECONCILIATION_FOR_RUN,
    REASON_NO_ENGINE_RUN, REASON_POSITION_ACK_DIVERGENCE, REASON_POSITION_ACK_EXTERNAL,
    REASON_POSITION_CLOSED_AT_BROKER, REASON_RECONCILIATION_FAILED, REASON_RECONCILIATION_MISMATCH,
    REASON_RECONCILIATION_STALE, REASON_STALE_POSITION_SNAPSHOT,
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

fn parse_ts(v: &str) -> DomainResult<DateTime<Utc>> {
    utc_from_text(v).map_err(|e| DomainError::StorageError(e.to_string()))
}

/// Opaque proof that a single-use authorization token was issued by
/// [`SqliteMarketStore::issue_authorization_token`] in this process (`P15-03`).
///
/// Deliberately has private fields, no `Clone`/`Copy`/`Default`/`Serialize`/`Deserialize`,
/// and no public constructor. It can only be obtained from
/// [`SqliteMarketStore::issue_authorization_token`] and is consumed by value by the
/// order dispatcher, so SQL-forged token rows cannot be handed to `submit_manual_order`.
///
/// Direct construction outside `aiges-storage` must fail to compile:
/// ```compile_fail
/// use aiges_storage::IssuedAuthorizationToken;
///
/// let _forged = IssuedAuthorizationToken { inner: todo!() };
/// ```
///
/// Cloning must fail to compile:
/// ```compile_fail
/// use aiges_storage::IssuedAuthorizationToken;
///
/// fn duplicate(t: IssuedAuthorizationToken) -> (IssuedAuthorizationToken, IssuedAuthorizationToken) {
///     (t.clone(), t)
/// }
/// ```
///
/// Reusing the value after it was moved must fail to compile:
/// ```compile_fail
/// use aiges_storage::IssuedAuthorizationToken;
///
/// fn take(_t: IssuedAuthorizationToken) {}
///
/// fn reuse(t: IssuedAuthorizationToken) -> IssuedAuthorizationToken {
///     take(t);
///     t
/// }
/// ```
pub struct IssuedAuthorizationToken {
    inner: DomainIssuedAuthorizationToken,
}

/// Prints only the token id; `Debug` gives no way to copy or rebuild the value.
impl std::fmt::Debug for IssuedAuthorizationToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedAuthorizationToken")
            .field("token_id", &self.inner.token_id)
            .finish_non_exhaustive()
    }
}

impl IssuedAuthorizationToken {
    /// Token identifier of the issued token (read-only).
    pub fn token_id(&self) -> &str {
        &self.inner.token_id
    }

    /// Builds the consume request bound to this issued token. All token-bound fields
    /// (identity, account, symbol, direction, hashes, bounds) come from the issued token;
    /// the caller supplies only the consumption id, requested order parameters, and actor.
    pub fn into_consume_request(
        self,
        consumption_id: &str,
        requested_volume: Decimal,
        requested_price: Decimal,
        requested_stop_loss: Decimal,
        actor: &str,
    ) -> ConsumeAuthorizationTokenRequest {
        ConsumeAuthorizationTokenRequest {
            token_id: self.inner.token_id,
            consumption_id: consumption_id.to_string(),
            request_hash_sha256: self.inner.request_hash_sha256,
            account_id: self.inner.account_id,
            symbol: self.inner.symbol,
            direction: self.inner.direction,
            requested_volume,
            requested_price,
            requested_stop_loss,
            origin: self.inner.origin,
            verdict_hash_sha256: self.inner.verdict_hash_sha256,
            warnings_hash_sha256: self.inner.warnings_hash_sha256,
            actor: actor.to_string(),
        }
    }
}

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
) -> DomainResult<Result<(NewOrderRequest, DomainIssuedAuthorizationToken), TokenRejection>> {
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

    // P15-02: re-check startup entry activation + fresh CLEAN reconciliation bound to latest run.
    if let Err(rejection) = check_entry_safety_gate_in_tx(
        tx,
        &order_req.account_id,
        now,
        PROPOSED_RECONCILE_MAX_AGE_SECS,
    ) {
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
                drawdown_notice: None,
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
                drawdown_notice: None,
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
    Result<DomainIssuedAuthorizationToken, (Option<String>, Option<String>, TokenRejection)>;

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

    // P15-02: re-check startup entry activation + fresh CLEAN reconciliation bound to latest run.
    if let Err(rejection) = check_entry_safety_gate_in_tx(
        tx,
        &token.account_id,
        consumed_at,
        PROPOSED_RECONCILE_MAX_AGE_SECS,
    ) {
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
) -> DomainResult<Option<DomainIssuedAuthorizationToken>> {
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

    Ok(Some(DomainIssuedAuthorizationToken {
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
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let cur_day = trading_day_utc(now);
        let cur_week = trading_week_utc(now);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let prev_account_active = if let KillSwitchScope::Account(ref account_id) = scope {
            let st: Option<String> = tx
                .query_row(
                    "SELECT state FROM kill_switch_events
                     WHERE scope_type = 'account' AND scope_key = ?1
                     ORDER BY event_seq DESC
                     LIMIT 1",
                    params![account_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_storage_err)?;
            st.as_deref() == Some("active")
        } else {
            false
        };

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
        let ks_event_seq = tx.last_insert_rowid();

        // P15-02-A3 (proposal pending owner):
        // - Daily & weekly drawdown horizons keep holding until UTC day/week rollover.
        // - Peak drawdown baseline resets to current equity ONLY on explicit user deactivation
        //   after a peak breach, durably recorded in `drawdown_peak_resets`.
        let mut drawdown_notice: Option<String> = None;
        if let KillSwitchScope::Account(ref account_id) = scope {
            let last_reset_obs_seq: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(baseline_obs_seq), 0)
                     FROM drawdown_peak_resets
                     WHERE account_id = ?1",
                    params![account_id],
                    |r| r.get(0),
                )
                .map_err(map_storage_err)?;
            let peak_breached_since_reset: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM equity_observations
                     WHERE account_id = ?1 AND obs_seq > ?2 AND breached_peak = 1",
                    params![account_id, last_reset_obs_seq],
                    |r| r.get(0),
                )
                .map_err(map_storage_err)?;
            let latest_obs: Option<(i64, String, String, String, i64, i64, i64)> = tx
                .query_row(
                    "SELECT obs_seq, equity, trading_day, trading_week,
                            breached_daily, breached_weekly, breached_peak
                     FROM equity_observations
                     WHERE account_id = ?1
                     ORDER BY obs_seq DESC
                     LIMIT 1",
                    params![account_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                        ))
                    },
                )
                .optional()
                .map_err(map_storage_err)?;
            if let Some((obs_seq, eq_raw, obs_day, obs_week, b_daily, b_weekly, _b_peak)) =
                latest_obs
            {
                let mut notice_parts = Vec::new();
                if prev_account_active && peak_breached_since_reset > 0 {
                    tx.execute(
                        "INSERT INTO drawdown_peak_resets
                         (account_id, kill_switch_event_seq, baseline_obs_seq, baseline_equity,
                          reason_detail, actor, recorded_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            account_id,
                            ks_event_seq,
                            obs_seq,
                            eq_raw,
                            reason_detail,
                            actor,
                            now_text,
                        ],
                    )
                    .map_err(map_storage_err)?;
                    notice_parts.push(format!(
                        "peak baseline reset to {eq_raw} (pending owner decision)"
                    ));
                }
                let mut still_holding = Vec::new();
                if b_daily == 1 && obs_day == cur_day {
                    still_holding.push("daily (until next UTC day 00:00)");
                }
                if b_weekly == 1 && obs_week == cur_week {
                    still_holding.push("weekly (until next UTC Monday 00:00)");
                }
                if !still_holding.is_empty() {
                    notice_parts.push(format!(
                        "horizon(s) still holding: {}",
                        still_holding.join(", ")
                    ));
                }
                if !notice_parts.is_empty() {
                    drawdown_notice = Some(notice_parts.join("; "));
                }
            }
        }

        let mut report = read_kill_switch_status_in_conn(&tx, scope);
        report.drawdown_notice = drawdown_notice;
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

        // P15-02: refuse token issuance unless entry is active for the latest engine run and
        // the latest reconciliation for this account is CLEAN, drawdown-configured, and fresh.
        if let Err(rejection) = check_entry_safety_gate_in_tx(
            &tx,
            &req.account_id,
            now,
            PROPOSED_RECONCILE_MAX_AGE_SECS,
        ) {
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
            inner: DomainIssuedAuthorizationToken {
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
            },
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

    /// Returns the filesystem path of the `main` SQLite database (`None` for `:memory:`).
    pub fn database_file_path(&self) -> DomainResult<Option<PathBuf>> {
        let path_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name = 'main'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        Ok(match path_opt {
            Some(s) if !s.trim().is_empty() => Some(PathBuf::from(s)),
            _ => None,
        })
    }

    pub fn begin_order_submission_with_baseline(
        &mut self,
        order_id: &str,
        baseline_position_ids: &[String],
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<SubmissionGateOutcome> {
        self.begin_order_submission_with_baseline_and_lease(
            order_id,
            baseline_position_ids,
            DEFAULT_DISPATCH_MAX_DURATION_SECS,
            false,
            actor,
            clock,
        )
    }

    /// Commits `order_submissions`, `SUBMITTED`, and a `dispatch_leases` ownership record
    /// atomically in ONE `BEGIN IMMEDIATE` transaction (`P21-02-A3`, `P15-02-A1`).
    pub fn begin_order_submission_with_baseline_and_lease(
        &mut self,
        order_id: &str,
        baseline_position_ids: &[String],
        max_duration_secs: i64,
        has_os_lock: bool,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<SubmissionGateOutcome> {
        let actor = validate_non_empty_text("actor", actor)?;
        if max_duration_secs <= 0 {
            return Err(DomainError::ValidationError(
                "dispatch lease max_duration_secs must be > 0".to_string(),
            ));
        }
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let expires_text = utc_to_text(&(now + ChronoDuration::seconds(max_duration_secs)));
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
                let latest_run_id: Option<String> = tx
                    .query_row(
                        "SELECT run_id FROM engine_runs ORDER BY run_seq DESC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(map_storage_err)?;
                tx.execute(
                    "INSERT INTO dispatch_leases
                     (dispatch_kind, dispatch_id, account_id, owner_pid, engine_run_id,
                      has_os_lock, max_duration_secs, started_at, expires_at)
                     VALUES ('ORDER', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        order_id,
                        order_req.account_id,
                        i64::from(std::process::id()),
                        latest_run_id,
                        if has_os_lock { 1 } else { 0 },
                        max_duration_secs,
                        now_text,
                        expires_text,
                    ],
                )
                .map_err(map_storage_err)?;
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

    /// Deduplicated per-state unprotected SL alarm (`P15-02-A5`):
    /// writes `PROTECTION_ALARM` + account kill switch activation atomically ONCE per
    /// active kill switch cycle for `(order_id, broker_position_id)`. If the user explicitly
    /// deactivates the kill switch while SL remains missing, the next cycle treats it as a
    /// NEW state and fires again.
    #[allow(clippy::too_many_arguments)]
    pub fn record_unprotected_alarm_if_needed_atomically(
        &mut self,
        order_id: &str,
        account_id: &str,
        operation_id: Option<&str>,
        broker_position_id: &str,
        broker_order_id: Option<&str>,
        alarm_code: &str,
        detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<Option<(OrderBrokerUpdateRecord, i64)>> {
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let ks_state: Option<String> = tx
            .query_row(
                "SELECT state FROM kill_switch_events
                 WHERE scope_type = 'account' AND scope_key = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        if ks_state.as_deref() == Some("active") {
            let last_inactive_seq: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(event_seq), 0)
                     FROM kill_switch_events
                     WHERE scope_type = 'account' AND scope_key = ?1 AND state = 'inactive'",
                    params![account_id],
                    |r| r.get(0),
                )
                .map_err(map_storage_err)?;
            let already_alarmed: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM order_broker_updates
                     WHERE order_id = ?1
                       AND broker_position_id = ?2
                       AND update_kind = 'PROTECTION_ALARM'
                       AND kill_switch_event_seq IS NOT NULL
                       AND kill_switch_event_seq > ?3",
                    params![order_id, broker_position_id, last_inactive_seq],
                    |r| r.get(0),
                )
                .map_err(map_storage_err)?;
            if already_alarmed > 0 {
                tx.commit().map_err(map_storage_err)?;
                return Ok(None);
            }
        }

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
        tx.commit().map_err(map_storage_err)?;
        Ok(Some((upd, ks_seq)))
    }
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

    /// Account-scoped startup recovery (`P15-02` Kriteria 3): transitions `SUBMITTED` orders
    /// belonging strictly to `account_id` to `UNKNOWN`.
    pub fn recover_submitted_orders_on_startup_for_account(
        &mut self,
        account_id: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<Vec<OrderEventRecord>> {
        let account_id = validate_safe_id("account_id", account_id)?;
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
                     WHERE r.account_id = ?1
                       AND e.event_seq = (
                           SELECT MAX(e2.event_seq)
                           FROM order_events e2
                           WHERE e2.order_id = r.order_id
                       )
                       AND e.to_state = 'SUBMITTED'
                     ORDER BY r.order_id ASC",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map(params![account_id], |r| r.get::<_, String>(0))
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

    pub fn list_orders_in_state_for_account(
        &self,
        account_id: &str,
        state: OrderLifecycleState,
    ) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.order_id
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 WHERE r.account_id = ?1
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq)
                       FROM order_events e2
                       WHERE e2.order_id = r.order_id
                   )
                   AND e.to_state = ?2
                 ORDER BY r.order_id ASC",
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

    pub fn latest_dispatch_lease(
        &self,
        account_id: &str,
        kind: DispatchKind,
        dispatch_id: &str,
    ) -> DomainResult<Option<DispatchLeaseRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT lease_seq, dispatch_kind, dispatch_id, account_id, owner_pid,
                        engine_run_id, has_os_lock, max_duration_secs, started_at, expires_at
                 FROM dispatch_leases
                 WHERE account_id = ?1 AND dispatch_kind = ?2 AND dispatch_id = ?3
                 ORDER BY lease_seq DESC
                 LIMIT 1",
                params![account_id, kind.as_str(), dispatch_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((
            lease_seq,
            kind_raw,
            dispatch_id,
            account_id,
            owner_pid,
            engine_run_id,
            has_os_lock,
            max_duration_secs,
            started_raw,
            expires_raw,
        )) = row_opt
        else {
            return Ok(None);
        };
        let dispatch_kind = DispatchKind::parse(&kind_raw).ok_or_else(|| {
            DomainError::StorageError(format!("corrupt dispatch_kind '{kind_raw}'"))
        })?;
        Ok(Some(DispatchLeaseRecord {
            lease_seq,
            dispatch_kind,
            dispatch_id,
            account_id,
            owner_pid: u32::try_from(owner_pid).unwrap_or(0),
            engine_run_id,
            has_os_lock: has_os_lock != 0,
            max_duration_secs,
            started_at: utc_from_text(&started_raw)?,
            expires_at: utc_from_text(&expires_raw)?,
        }))
    }

    /// Transitions an abandoned `SUBMITTED` or `ACKNOWLEDGED` order belonging to `account_id`
    /// to `UNKNOWN`. Returns `Ok(false)` cleanly if the order already moved out of those states.
    #[allow(clippy::too_many_arguments)]
    pub fn transition_abandoned_order_to_unknown(
        &mut self,
        account_id: &str,
        order_id: &str,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<bool> {
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now_text = utc_to_text(&clock.now());
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let row_opt: Option<(String, String)> = tx
            .query_row(
                "SELECT r.account_id, e.to_state
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 WHERE r.order_id = ?1
                 ORDER BY e.event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((row_acc, state_raw)) = row_opt else {
            tx.commit().map_err(map_storage_err)?;
            return Ok(false);
        };
        if row_acc != account_id || !matches!(state_raw.as_str(), "SUBMITTED" | "ACKNOWLEDGED") {
            tx.commit().map_err(map_storage_err)?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'UNKNOWN', 'TRANSITION', NULL, ?3, ?4, ?5, ?6)",
            params![
                order_id,
                state_raw,
                reason_code,
                reason_detail,
                actor,
                now_text
            ],
        )
        .map_err(map_storage_err)?;
        tx.commit().map_err(map_storage_err)?;
        Ok(true)
    }

    /// Transitions an abandoned `SUBMITTED` or `ACKNOWLEDGED` close belonging to `account_id`
    /// to `UNKNOWN`. Returns `Ok(false)` cleanly if the close already moved out of those states.
    #[allow(clippy::too_many_arguments)]
    pub fn transition_abandoned_close_to_unknown(
        &mut self,
        account_id: &str,
        close_id: &str,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<bool> {
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now_text = utc_to_text(&clock.now());
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let row_opt: Option<(String, String)> = tx
            .query_row(
                "SELECT c.account_id, e.to_state
                 FROM position_close_requests c
                 JOIN position_close_events e ON e.close_id = c.close_id
                 WHERE c.close_id = ?1
                 ORDER BY e.event_seq DESC
                 LIMIT 1",
                params![close_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((row_acc, state_raw)) = row_opt else {
            tx.commit().map_err(map_storage_err)?;
            return Ok(false);
        };
        if row_acc != account_id || !matches!(state_raw.as_str(), "SUBMITTED" | "ACKNOWLEDGED") {
            tx.commit().map_err(map_storage_err)?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO position_close_events
             (close_id, from_state, to_state, event_kind, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'UNKNOWN', 'TRANSITION', NULL, ?3, ?4, ?5, ?6)",
            params![
                close_id,
                state_raw,
                reason_code,
                reason_detail,
                actor,
                now_text
            ],
        )
        .map_err(map_storage_err)?;
        tx.commit().map_err(map_storage_err)?;
        Ok(true)
    }

    pub fn latest_order_fill_info(
        &self,
        order_id: &str,
    ) -> DomainResult<Option<(String, ProtectionStatus)>> {
        let row_opt: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT broker_position_id, protection_status
                 FROM order_broker_updates
                 WHERE order_id = ?1 AND broker_position_id IS NOT NULL
                 ORDER BY update_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((pos_id, prot_raw)) = row_opt else {
            return Ok(None);
        };
        let prot = ProtectionStatus::parse(&prot_raw).unwrap_or(ProtectionStatus::Unknown);
        Ok(Some((pos_id, prot)))
    }

    pub fn latest_order_event(&self, order_id: &str) -> DomainResult<Option<OrderEventRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT event_seq, order_id, from_state, to_state, event_kind, token_id,
                        reason_code, reason_detail, actor, recorded_at
                 FROM order_events
                 WHERE order_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![order_id],
                |r| {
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
                },
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((
            event_seq,
            order_id,
            from_raw,
            to_raw,
            kind_raw,
            token_id,
            reason_code,
            reason_detail,
            actor,
            recorded_raw,
        )) = row_opt
        else {
            return Ok(None);
        };
        Ok(Some(OrderEventRecord {
            event_seq,
            order_id,
            from_state: from_raw.and_then(|s| OrderLifecycleState::parse(&s)),
            to_state: OrderLifecycleState::parse(&to_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.to_state '{to_raw}'"))
            })?,
            event_kind: OrderEventKind::parse(&kind_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_events.event_kind '{kind_raw}'"))
            })?,
            token_id,
            reason_code,
            reason_detail,
            actor,
            recorded_at: utc_from_text(&recorded_raw)?,
        }))
    }

    #[allow(clippy::type_complexity)]
    pub fn latest_position_close_event(
        &self,
        close_id: &str,
    ) -> DomainResult<Option<(PositionCloseState, Option<String>, String, String)>> {
        let row_opt: Option<(String, Option<String>, String, String)> = self
            .conn
            .query_row(
                "SELECT to_state, operation_id, reason_code, reason_detail
                 FROM position_close_events
                 WHERE close_id = ?1
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![close_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((state_raw, op_id, reason_code, reason_detail)) = row_opt else {
            return Ok(None);
        };
        let state = PositionCloseState::parse(&state_raw).ok_or_else(|| {
            DomainError::StorageError(format!(
                "corrupt position_close_events.to_state '{state_raw}'"
            ))
        })?;
        Ok(Some((state, op_id, reason_code, reason_detail)))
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
        self.begin_position_close_with_lease(
            req,
            baseline_position_volume,
            expected_close_event_seq,
            DEFAULT_DISPATCH_MAX_DURATION_SECS,
            false,
            clock,
        )
    }

    /// Commits `position_close_requests`, `SUBMITTED`, and a `dispatch_leases` record
    /// atomically in ONE `BEGIN IMMEDIATE` transaction (`P21-02-A2`/`A7`, `P15-02-A2`).
    pub fn begin_position_close_with_lease(
        &mut self,
        req: &PositionCloseRequest,
        baseline_position_volume: Decimal,
        expected_close_event_seq: i64,
        max_duration_secs: i64,
        has_os_lock: bool,
        clock: &dyn Clock,
    ) -> DomainResult<PositionCloseGateOutcome> {
        req.validate()?;
        if max_duration_secs <= 0 {
            return Err(DomainError::ValidationError(
                "dispatch lease max_duration_secs must be > 0".to_string(),
            ));
        }
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let expires_text = utc_to_text(&(now + ChronoDuration::seconds(max_duration_secs)));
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
        let latest_run_id: Option<String> = tx
            .query_row(
                "SELECT run_id FROM engine_runs ORDER BY run_seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        tx.execute(
            "INSERT INTO dispatch_leases
             (dispatch_kind, dispatch_id, account_id, owner_pid, engine_run_id,
              has_os_lock, max_duration_secs, started_at, expires_at)
             VALUES ('CLOSE', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                req.close_id,
                req.account_id,
                i64::from(std::process::id()),
                latest_run_id,
                if has_os_lock { 1 } else { 0 },
                max_duration_secs,
                now_text,
                expires_text,
            ],
        )
        .map_err(map_storage_err)?;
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

// ---------------------------------------------------------------------------
// P15-02: startup fail-closed lock, periodic reconciliation, and drawdown
// ---------------------------------------------------------------------------

/// Finding to append inside a reconciliation cycle transaction (`P15-02`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReconciliationFinding {
    pub finding_kind: ReconciliationFindingKind,
    pub broker_position_id: Option<String>,
    pub order_id: Option<String>,
    pub severity: FindingSeverity,
    pub detail: String,
}

/// Locally tracked open AIGES position derived from `order_events`, `order_broker_updates`,
/// `position_close_events`, and `position_reconciliation_events` (`P15-02`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedAigesPosition {
    pub order_id: String,
    pub broker_position_id: String,
    pub symbol: String,
    pub expected_direction: OrderDirection,
    pub expected_volume: Decimal,
    pub expected_stop_loss: Decimal,
}

/// Kind of explicit user acknowledgement on a broker position (`P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionAckKind {
    External,
    Divergence,
}

/// Request to acknowledge an external broker position or divergence (`FR-RISK-14`, `FR-BOT-29` d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionAckRequest {
    pub account_id: String,
    pub broker_position_id: String,
    pub kind: PositionAckKind,
    pub direction: OrderDirection,
    pub volume: Decimal,
    pub stop_loss: Option<Decimal>,
    pub origin: AuthorizationOrigin,
    pub actor: String,
    pub reason_detail: String,
}

/// Outcome of recording an equity observation and checking K-11 drawdown horizons (`FR-RISK-18`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordEquityOutcome {
    pub observation: EquityObservationRecord,
    pub evaluations: Vec<DrawdownEvaluation>,
    pub triggered_horizons: Vec<DrawdownHorizon>,
    pub kill_switch_event_seq: Option<i64>,
}

fn latest_engine_run_in_conn(conn: &Connection) -> Result<Option<EngineRunRecord>, String> {
    let row_opt = conn
        .query_row(
            "SELECT run_seq, run_id, pid, actor, started_at
             FROM engine_runs
             ORDER BY run_seq DESC
             LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("failed to read latest engine run: {e}"))?;
    let Some((run_seq, run_id, pid_i64, actor, started_raw)) = row_opt else {
        return Ok(None);
    };
    let pid = u32::try_from(pid_i64).map_err(|_| format!("invalid engine_runs.pid '{pid_i64}'"))?;
    let started_at = utc_from_text(&started_raw)
        .map_err(|e| format!("invalid started_at '{started_raw}': {e}"))?;
    Ok(Some(EngineRunRecord {
        run_seq,
        run_id,
        pid,
        actor,
        started_at,
    }))
}

fn latest_effective_activation_in_conn(
    conn: &Connection,
    account_id: &str,
) -> Result<Option<(EntryActivationAction, Option<String>)>, String> {
    let row_opt = conn
        .query_row(
            "SELECT action, engine_run_id
             FROM entry_activation_events
             WHERE account_id = ?1
               AND action IN ('ACTIVATED', 'DEACTIVATED')
             ORDER BY event_seq DESC
             LIMIT 1",
            params![account_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()
        .map_err(|e| format!("failed to read entry_activation_events: {e}"))?;
    let Some((action_raw, run_id)) = row_opt else {
        return Ok(None);
    };
    let action = EntryActivationAction::parse(&action_raw)
        .ok_or_else(|| format!("corrupt entry_activation_events.action '{action_raw}'"))?;
    Ok(Some((action, run_id)))
}

fn latest_reconciliation_run_in_conn(
    conn: &Connection,
    account_id: &str,
) -> Result<Option<ReconciliationRunRecord>, String> {
    let row_opt = conn
        .query_row(
            "SELECT reconcile_seq, reconcile_id, account_id, engine_run_id, status,
                    drawdown_limits_configured, findings_count, broker_positions_count,
                    summary, observed_at, recorded_at
             FROM reconciliation_runs
             WHERE account_id = ?1
             ORDER BY reconcile_seq DESC
             LIMIT 1",
            params![account_id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("failed to read reconciliation_runs: {e}"))?;
    let Some((
        reconcile_seq,
        reconcile_id,
        account_id,
        engine_run_id,
        status_raw,
        dd_flag,
        findings_count_i64,
        broker_pos_i64,
        summary,
        observed_raw,
        recorded_raw,
    )) = row_opt
    else {
        return Ok(None);
    };
    let status = ReconciliationStatus::parse(&status_raw)
        .ok_or_else(|| format!("corrupt reconciliation_runs.status '{status_raw}'"))?;
    let observed_at = utc_from_text(&observed_raw)
        .map_err(|e| format!("invalid observed_at '{observed_raw}': {e}"))?;
    let recorded_at = utc_from_text(&recorded_raw)
        .map_err(|e| format!("invalid recorded_at '{recorded_raw}': {e}"))?;
    Ok(Some(ReconciliationRunRecord {
        reconcile_seq,
        reconcile_id,
        account_id,
        engine_run_id,
        status,
        drawdown_limits_configured: dd_flag == 1,
        findings_count: usize::try_from(findings_count_i64).unwrap_or(0),
        broker_positions_count: usize::try_from(broker_pos_i64).unwrap_or(0),
        summary,
        observed_at,
        recorded_at,
    }))
}

/// Fail-closed entry safety gate enforced inside `BEGIN IMMEDIATE` across ALL three entry
/// checkpoints (`issue_authorization_token`, `verify_consume_preconditions_in_tx`, and
/// `verify_submit_gate_in_tx`). NEVER called for position closes (`FR-BOT-29` c).
fn check_entry_safety_gate_in_tx(
    conn: &Connection,
    account_id: &str,
    now: DateTime<Utc>,
    max_reconcile_age_secs: i64,
) -> Result<(), TokenRejection> {
    let latest_run = match latest_engine_run_in_conn(conn) {
        Ok(Some(run)) => run,
        Ok(None) => {
            return Err(TokenRejection::new(
                REASON_NO_ENGINE_RUN,
                "no engine_runs row recorded; entry remains locked until engine starts and user activates entry",
            ));
        }
        Err(err) => return Err(TokenRejection::new(REASON_NO_ENGINE_RUN, err)),
    };

    match latest_effective_activation_in_conn(conn, account_id) {
        Ok(Some((EntryActivationAction::Activated, Some(ref run_id))))
            if run_id == &latest_run.run_id => {}
        Ok(Some((EntryActivationAction::Activated, Some(ref run_id)))) => {
            return Err(TokenRejection::new(
                REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN,
                format!(
                    "account '{account_id}' entry activation is bound to prior engine run '{run_id}', current run is '{}'",
                    latest_run.run_id
                ),
            ));
        }
        Ok(Some((EntryActivationAction::Activated, None))) => {
            return Err(TokenRejection::new(
                REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN,
                format!("account '{account_id}' entry activation is missing engine_run_id"),
            ));
        }
        Ok(Some((EntryActivationAction::Deactivated, _))) | Ok(None) => {
            return Err(TokenRejection::new(
                REASON_ENTRY_NOT_ACTIVE,
                format!("entry is not activated for account '{account_id}'"),
            ));
        }
        Ok(Some((other, _))) => {
            return Err(TokenRejection::new(
                REASON_ENTRY_NOT_ACTIVE,
                format!(
                    "unexpected latest activation action '{}' for account '{account_id}'",
                    other.as_str()
                ),
            ));
        }
        Err(err) => return Err(TokenRejection::new(REASON_ENTRY_NOT_ACTIVE, err)),
    }

    let latest_rec = match latest_reconciliation_run_in_conn(conn, account_id) {
        Ok(Some(rec)) => rec,
        Ok(None) => {
            return Err(TokenRejection::new(
                REASON_NO_CLEAN_RECONCILIATION_FOR_RUN,
                format!(
                    "account '{account_id}' has no reconciliation run yet for engine run '{}'",
                    latest_run.run_id
                ),
            ));
        }
        Err(err) => return Err(TokenRejection::new(REASON_RECONCILIATION_FAILED, err)),
    };

    if !latest_rec.drawdown_limits_configured {
        return Err(TokenRejection::new(
            REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED,
            format!(
                "latest reconciliation '{}' recorded missing drawdown limits config",
                latest_rec.reconcile_id
            ),
        ));
    }

    match latest_rec.status {
        ReconciliationStatus::Clean => {}
        ReconciliationStatus::Mismatch => {
            return Err(TokenRejection::new(
                REASON_RECONCILIATION_MISMATCH,
                format!(
                    "latest reconciliation '{}' for account '{account_id}' has status MISMATCH ({} finding(s))",
                    latest_rec.reconcile_id, latest_rec.findings_count
                ),
            ));
        }
        ReconciliationStatus::Failed => {
            return Err(TokenRejection::new(
                REASON_RECONCILIATION_FAILED,
                format!(
                    "latest reconciliation '{}' for account '{account_id}' has status FAILED: {}",
                    latest_rec.reconcile_id, latest_rec.summary
                ),
            ));
        }
    }

    if latest_rec.engine_run_id != latest_run.run_id {
        return Err(TokenRejection::new(
            REASON_NO_CLEAN_RECONCILIATION_FOR_RUN,
            format!(
                "latest CLEAN reconciliation '{}' belongs to prior engine run '{}', current run is '{}'",
                latest_rec.reconcile_id, latest_rec.engine_run_id, latest_run.run_id
            ),
        ));
    }

    if max_reconcile_age_secs <= 0 {
        return Err(TokenRejection::new(
            REASON_RECONCILIATION_STALE,
            format!("invalid max_reconcile_age_secs={max_reconcile_age_secs}; must be > 0"),
        ));
    }
    if now < latest_rec.observed_at {
        return Err(TokenRejection::new(
            REASON_RECONCILIATION_STALE,
            format!(
                "clock rollback detected: now {} precedes reconciliation observed_at {}",
                utc_to_text(&now),
                utc_to_text(&latest_rec.observed_at)
            ),
        ));
    }
    let age = now - latest_rec.observed_at;
    if age > ChronoDuration::seconds(max_reconcile_age_secs) {
        return Err(TokenRejection::new(
            REASON_RECONCILIATION_STALE,
            format!(
                "reconciliation '{}' age {}s exceeds max {}s",
                latest_rec.reconcile_id,
                age.num_seconds(),
                max_reconcile_age_secs
            ),
        ));
    }

    Ok(())
}

impl SqliteMarketStore {
    /// Registers a new engine process run (`FR-BOT-09`, `P15-02`). Creating a new run
    /// automatically locks entries for all accounts until the user re-activates on this run.
    pub fn register_engine_run(
        &mut self,
        run_id: &str,
        pid: u32,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<EngineRunRecord> {
        let run_id = validate_safe_id("run_id", run_id)?;
        let actor = validate_non_empty_text("actor", actor)?;
        if pid == 0 {
            return Err(DomainError::ValidationError("pid must be > 0".to_string()));
        }
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        tx.execute(
            "INSERT INTO engine_runs (run_id, pid, actor, started_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![run_id, i64::from(pid), actor, now_text],
        )
        .map_err(map_storage_err)?;
        let run_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(EngineRunRecord {
            run_seq,
            run_id,
            pid,
            actor,
            started_at: now,
        })
    }

    pub fn latest_engine_run(&self) -> DomainResult<Option<EngineRunRecord>> {
        latest_engine_run_in_conn(&self.conn).map_err(DomainError::StorageError)
    }

    /// Explicitly activates entry for `account_id` bound to the latest `engine_runs` row
    /// (`FR-BOT-09`, `FR-BOT-29` d). Rejects non-human origins/actors and logs the rejection.
    pub fn activate_entry(
        &mut self,
        account_id: &str,
        origin: AuthorizationOrigin,
        actor: &str,
        reason_detail: &str,
        clock: &dyn Clock,
    ) -> DomainResult<EntryActivationEventRecord> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let latest_run_id = latest_engine_run_in_conn(&tx)
            .map_err(DomainError::StorageError)?
            .map(|r| r.run_id);

        let actor_ok = match validate_human_resolution_actor(origin, actor) {
            Ok(a) => a,
            Err(err) => {
                let actor_logged = if actor.trim().is_empty() {
                    "unknown"
                } else {
                    actor.trim()
                };
                let detail_logged = if reason_detail.trim().is_empty() {
                    err.to_string()
                } else {
                    format!("{}; reason={}", err, reason_detail.trim())
                };
                tx.execute(
                    "INSERT INTO entry_activation_events
                     (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
                     VALUES (?1, ?2, 'ACTIVATE_REJECTED', ?3, ?4, ?5, ?6, ?7)",
                    params![
                        account_id,
                        latest_run_id,
                        origin.as_str(),
                        REASON_FORBIDDEN_ORIGIN,
                        detail_logged,
                        actor_logged,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                tx.commit().map_err(map_storage_err)?;
                return Err(err);
            }
        };
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        let Some(run_id) = latest_run_id else {
            let detail = "cannot activate entry without a recorded engine_runs row";
            tx.execute(
                "INSERT INTO entry_activation_events
                 (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, NULL, 'ACTIVATE_REJECTED', ?2, ?3, ?4, ?5, ?6)",
                params![
                    account_id,
                    origin.as_str(),
                    REASON_NO_ENGINE_RUN,
                    detail,
                    actor_ok,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
            tx.commit().map_err(map_storage_err)?;
            return Err(DomainError::ValidationError(format!(
                "{REASON_NO_ENGINE_RUN}: {detail}"
            )));
        };

        tx.execute(
            "INSERT INTO entry_activation_events
             (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'ACTIVATED', ?3, ?4, ?5, ?6, ?7)",
            params![
                account_id,
                run_id,
                origin.as_str(),
                REASON_ENTRY_ACTIVATED,
                reason_detail,
                actor_ok,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(EntryActivationEventRecord {
            event_seq,
            account_id,
            engine_run_id: Some(run_id),
            action: EntryActivationAction::Activated,
            origin: origin.as_str().to_string(),
            reason_code: REASON_ENTRY_ACTIVATED.to_string(),
            reason_detail,
            actor: actor_ok,
            recorded_at: now,
        })
    }

    /// Explicitly deactivates entry for `account_id` (`FR-BOT-09`, `FR-BOT-29` d).
    /// Rejects non-human origins/actors and logs the rejection.
    pub fn deactivate_entry(
        &mut self,
        account_id: &str,
        origin: AuthorizationOrigin,
        actor: &str,
        reason_detail: &str,
        clock: &dyn Clock,
    ) -> DomainResult<EntryActivationEventRecord> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        let latest_run_id = latest_engine_run_in_conn(&tx)
            .map_err(DomainError::StorageError)?
            .map(|r| r.run_id);

        let actor_ok = match validate_human_resolution_actor(origin, actor) {
            Ok(a) => a,
            Err(err) => {
                let actor_logged = if actor.trim().is_empty() {
                    "unknown"
                } else {
                    actor.trim()
                };
                let detail_logged = if reason_detail.trim().is_empty() {
                    err.to_string()
                } else {
                    format!("{}; reason={}", err, reason_detail.trim())
                };
                tx.execute(
                    "INSERT INTO entry_activation_events
                     (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
                     VALUES (?1, ?2, 'DEACTIVATE_REJECTED', ?3, ?4, ?5, ?6, ?7)",
                    params![
                        account_id,
                        latest_run_id,
                        origin.as_str(),
                        REASON_FORBIDDEN_ORIGIN,
                        detail_logged,
                        actor_logged,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                tx.commit().map_err(map_storage_err)?;
                return Err(err);
            }
        };
        let reason_detail = validate_non_empty_text("reason_detail", reason_detail)?;
        tx.execute(
            "INSERT INTO entry_activation_events
             (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
             VALUES (?1, ?2, 'DEACTIVATED', ?3, ?4, ?5, ?6, ?7)",
            params![
                account_id,
                latest_run_id,
                origin.as_str(),
                REASON_ENTRY_DEACTIVATED,
                reason_detail,
                actor_ok,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(EntryActivationEventRecord {
            event_seq,
            account_id,
            engine_run_id: latest_run_id,
            action: EntryActivationAction::Deactivated,
            origin: origin.as_str().to_string(),
            reason_code: REASON_ENTRY_DEACTIVATED.to_string(),
            reason_detail,
            actor: actor_ok,
            recorded_at: now,
        })
    }

    /// Explicitly acknowledges an external broker position or divergence (`FR-RISK-14`, `FR-BOT-29` d).
    /// Non-human origins/actors are rejected and durably logged as `ACK_REJECTED`.
    pub fn acknowledge_broker_position(
        &mut self,
        req: &PositionAckRequest,
        clock: &dyn Clock,
    ) -> DomainResult<PositionReconciliationEventRecord> {
        let account_id = validate_safe_id("account_id", &req.account_id)?;
        let broker_position_id = validate_safe_id("broker_position_id", &req.broker_position_id)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let actor_ok = match validate_human_resolution_actor(req.origin, &req.actor) {
            Ok(a) => a,
            Err(err) => {
                let actor_logged = if req.actor.trim().is_empty() {
                    "unknown"
                } else {
                    req.actor.trim()
                };
                let detail_logged = if req.reason_detail.trim().is_empty() {
                    err.to_string()
                } else {
                    format!("{}; reason={}", err, req.reason_detail.trim())
                };
                tx.execute(
                    "INSERT INTO position_reconciliation_events
                     (account_id, broker_position_id, event_kind, direction, volume, stop_loss,
                      reconcile_id, origin, reason_code, reason_detail, actor, recorded_at)
                     VALUES (?1, ?2, 'ACK_REJECTED', ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        account_id,
                        broker_position_id,
                        req.direction.as_str(),
                        decimal_to_canonical_text(&req.volume),
                        req.stop_loss.as_ref().map(decimal_to_canonical_text),
                        req.origin.as_str(),
                        REASON_FORBIDDEN_ORIGIN,
                        detail_logged,
                        actor_logged,
                        now_text,
                    ],
                )
                .map_err(map_storage_err)?;
                tx.commit().map_err(map_storage_err)?;
                return Err(err);
            }
        };
        let reason_detail = validate_non_empty_text("reason_detail", &req.reason_detail)?;
        if req.volume <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "acknowledge volume must be > 0".to_string(),
            ));
        }
        let (event_kind, reason_code, stop_loss_val) = match req.kind {
            PositionAckKind::External => {
                let sl = match req.stop_loss {
                    Some(v) if v <= Decimal::ZERO => None,
                    other => other,
                };
                (
                    PositionReconciliationEventKind::AckExternal,
                    REASON_POSITION_ACK_EXTERNAL,
                    sl,
                )
            }
            PositionAckKind::Divergence => {
                let Some(sl) = req.stop_loss else {
                    return Err(DomainError::ValidationError(
                        "divergence acknowledgement requires positive stop_loss".to_string(),
                    ));
                };
                if sl <= Decimal::ZERO {
                    return Err(DomainError::ValidationError(
                        "divergence acknowledgement stop_loss must be strictly > 0".to_string(),
                    ));
                }
                (
                    PositionReconciliationEventKind::AckDivergence,
                    REASON_POSITION_ACK_DIVERGENCE,
                    Some(sl),
                )
            }
        };
        let close_event_seq_watermark: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(ce.event_seq), 0)
                 FROM position_close_events ce
                 JOIN position_close_requests c ON c.close_id = ce.close_id
                 WHERE c.account_id = ?1
                   AND c.broker_position_id = ?2
                   AND ce.to_state = 'CLOSED'",
                params![account_id, broker_position_id],
                |r| r.get(0),
            )
            .map_err(map_storage_err)?;
        tx.execute(
            "INSERT INTO position_reconciliation_events
             (account_id, broker_position_id, event_kind, direction, volume, stop_loss,
              close_event_seq_watermark, reconcile_id, origin, reason_code, reason_detail,
              actor, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10, ?11, ?12)",
            params![
                account_id,
                broker_position_id,
                event_kind.as_str(),
                req.direction.as_str(),
                decimal_to_canonical_text(&req.volume),
                stop_loss_val.as_ref().map(decimal_to_canonical_text),
                close_event_seq_watermark,
                req.origin.as_str(),
                reason_code,
                reason_detail,
                actor_ok,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let event_seq = tx.last_insert_rowid();
        tx.commit().map_err(map_storage_err)?;
        Ok(PositionReconciliationEventRecord {
            event_seq,
            account_id,
            broker_position_id,
            event_kind,
            direction: Some(req.direction),
            volume: Some(req.volume),
            stop_loss: stop_loss_val,
            reconcile_id: None,
            origin: req.origin.as_str().to_string(),
            reason_code: reason_code.to_string(),
            reason_detail,
            actor: actor_ok,
            recorded_at: now,
        })
    }

    /// Appends one equity observation and evaluates K-11 daily, weekly, and peak-to-trough
    /// drawdown horizons inside ONE `BEGIN IMMEDIATE` transaction (`FR-RISK-18`).
    /// Reaching or exceeding any limit (`>=`) atomically activates the persistent account kill switch.
    #[allow(clippy::too_many_arguments)]
    pub fn record_equity_and_check_drawdown(
        &mut self,
        account_id: &str,
        reconcile_id: Option<&str>,
        equity: Decimal,
        balance: Decimal,
        used_margin: Decimal,
        observed_at: DateTime<Utc>,
        limits: &DrawdownLimits,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<RecordEquityOutcome> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let actor = validate_non_empty_text("actor", actor)?;
        limits.validate()?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let observed_text = utc_to_text(&observed_at);
        let trading_day = trading_day_utc(observed_at);
        let trading_week = trading_week_utc(observed_at);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;

        let last_reset_opt: Option<(i64, String)> = tx
            .query_row(
                "SELECT baseline_obs_seq, baseline_equity
                 FROM drawdown_peak_resets
                 WHERE account_id = ?1
                 ORDER BY reset_seq DESC
                 LIMIT 1",
                params![account_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_storage_err)?;

        let (reset_obs_seq, mut peak) = match last_reset_opt {
            Some((seq, eq_raw)) => {
                let base_eq = decimal_from_canonical_text(&eq_raw)?;
                (seq, base_eq.max(equity))
            }
            None => (0, equity),
        };

        let day_start_raw: Option<String> = tx
            .query_row(
                "SELECT equity FROM equity_observations
                 WHERE account_id = ?1 AND trading_day = ?2
                 ORDER BY obs_seq ASC
                 LIMIT 1",
                params![account_id, trading_day],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let week_start_raw: Option<String> = tx
            .query_row(
                "SELECT equity FROM equity_observations
                 WHERE account_id = ?1 AND trading_week = ?2
                 ORDER BY obs_seq ASC
                 LIMIT 1",
                params![account_id, trading_week],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let peak_equities: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT equity FROM equity_observations
                     WHERE account_id = ?1 AND obs_seq > ?2",
                )
                .map_err(map_storage_err)?;
            let rows = stmt
                .query_map(params![account_id, reset_obs_seq], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            rows
        };

        let day_start = match day_start_raw {
            Some(ref s) => decimal_from_canonical_text(s)?,
            None => equity,
        };
        let week_start = match week_start_raw {
            Some(ref s) => decimal_from_canonical_text(s)?,
            None => equity,
        };
        for raw in peak_equities {
            let val = decimal_from_canonical_text(&raw)?;
            if val > peak {
                peak = val;
            }
        }

        let mut evaluations = Vec::with_capacity(3);
        let mut triggered_horizons = Vec::new();
        let mut breached_daily = false;
        let mut breached_weekly = false;
        let mut breached_peak = false;
        for (horizon, ref_eq, limit_pct) in [
            (
                DrawdownHorizon::Daily,
                day_start,
                limits.max_daily_drawdown_pct,
            ),
            (
                DrawdownHorizon::Weekly,
                week_start,
                limits.max_weekly_drawdown_pct,
            ),
            (DrawdownHorizon::Peak, peak, limits.max_peak_drawdown_pct),
        ] {
            let drawdown_amount = (ref_eq - equity).max(Decimal::ZERO);
            let limit_amount = ref_eq * limit_pct;
            let breached = is_drawdown_breached(ref_eq, equity, limit_pct);
            if breached {
                triggered_horizons.push(horizon);
                match horizon {
                    DrawdownHorizon::Daily => breached_daily = true,
                    DrawdownHorizon::Weekly => breached_weekly = true,
                    DrawdownHorizon::Peak => breached_peak = true,
                }
            }
            evaluations.push(DrawdownEvaluation {
                horizon,
                reference_equity: ref_eq,
                current_equity: equity,
                drawdown_amount,
                limit_pct,
                limit_amount,
                breached,
            });
        }

        tx.execute(
            "INSERT INTO equity_observations
             (account_id, reconcile_id, equity, balance, used_margin,
              observed_at, trading_day, trading_week,
              breached_daily, breached_weekly, breached_peak, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                account_id,
                reconcile_id,
                decimal_to_canonical_text(&equity),
                decimal_to_canonical_text(&balance),
                decimal_to_canonical_text(&used_margin),
                observed_text,
                trading_day,
                trading_week,
                if breached_daily { 1 } else { 0 },
                if breached_weekly { 1 } else { 0 },
                if breached_peak { 1 } else { 0 },
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let obs_seq = tx.last_insert_rowid();

        let kill_switch_event_seq = if !triggered_horizons.is_empty() {
            let names: Vec<&str> = triggered_horizons.iter().map(|h| h.as_str()).collect();
            let detail = format!(
                "drawdown limit breached on horizon(s) [{}] for account '{account_id}': equity={equity}, day_start={day_start}, week_start={week_start}, peak={peak}",
                names.join(",")
            );
            let (ks_seq, _report) = activate_kill_switch_in_tx(
                &tx,
                &KillSwitchScope::Account(account_id.clone()),
                KillSwitchTriggerSource::Automatic,
                REASON_DRAWDOWN_LIMIT,
                &detail,
                &actor,
                &now_text,
            )?;
            Some(ks_seq)
        } else {
            None
        };

        tx.commit().map_err(map_storage_err)?;
        Ok(RecordEquityOutcome {
            observation: EquityObservationRecord {
                obs_seq,
                account_id,
                reconcile_id: reconcile_id.map(str::to_string),
                equity,
                balance,
                used_margin,
                observed_at,
                trading_day,
                trading_week,
                recorded_at: now,
            },
            evaluations,
            triggered_horizons,
            kill_switch_event_seq,
        })
    }

    pub fn list_drawdown_peak_resets(
        &self,
        account_id: &str,
    ) -> DomainResult<Vec<DrawdownPeakResetRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT reset_seq, account_id, kill_switch_event_seq, baseline_obs_seq,
                        baseline_equity, reason_detail, actor, recorded_at
                 FROM drawdown_peak_resets
                 WHERE account_id = ?1
                 ORDER BY reset_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for (reset_seq, account_id, ks_seq, obs_seq, eq_raw, reason_detail, actor, rec_raw) in rows
        {
            out.push(DrawdownPeakResetRecord {
                reset_seq,
                account_id,
                kill_switch_event_seq: ks_seq,
                baseline_obs_seq: obs_seq,
                baseline_equity: decimal_from_canonical_text(&eq_raw)?,
                reason_detail,
                actor,
                recorded_at: utc_from_text(&rec_raw)?,
            });
        }
        Ok(out)
    }

    /// Commits one reconciliation run, all its findings, and any confirmed 2-snapshot
    /// `CLOSED_AT_BROKER` position events atomically in ONE `BEGIN IMMEDIATE` transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn record_reconciliation_cycle_atomically(
        &mut self,
        reconcile_id: &str,
        account_id: &str,
        engine_run_id: &str,
        status: ReconciliationStatus,
        drawdown_limits_configured: bool,
        broker_positions_count: usize,
        summary: &str,
        observed_at: DateTime<Utc>,
        findings: &[NewReconciliationFinding],
        closed_at_broker_positions: &[String],
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<(ReconciliationRunRecord, Vec<ReconciliationFindingRecord>)> {
        let reconcile_id = validate_safe_id("reconcile_id", reconcile_id)?;
        let account_id = validate_safe_id("account_id", account_id)?;
        let engine_run_id = validate_safe_id("engine_run_id", engine_run_id)?;
        let summary = validate_non_empty_text("summary", summary)?;
        let actor = validate_non_empty_text("actor", actor)?;
        let now = clock.now();
        let now_text = utc_to_text(&now);
        let observed_text = utc_to_text(&observed_at);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_storage_err)?;
        tx.execute(
            "INSERT INTO reconciliation_runs
             (reconcile_id, account_id, engine_run_id, status, drawdown_limits_configured,
              findings_count, broker_positions_count, summary, observed_at, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                reconcile_id,
                account_id,
                engine_run_id,
                status.as_str(),
                if drawdown_limits_configured { 1 } else { 0 },
                i64::try_from(findings.len()).unwrap_or(i64::MAX),
                i64::try_from(broker_positions_count).unwrap_or(i64::MAX),
                summary,
                observed_text,
                now_text,
            ],
        )
        .map_err(map_storage_err)?;
        let reconcile_seq = tx.last_insert_rowid();

        let mut stored_findings = Vec::with_capacity(findings.len());
        for f in findings {
            let detail = validate_non_empty_text("finding.detail", &f.detail)?;
            tx.execute(
                "INSERT INTO reconciliation_findings
                 (reconcile_id, account_id, finding_kind, broker_position_id, order_id,
                  severity, detail, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    reconcile_id,
                    account_id,
                    f.finding_kind.as_str(),
                    f.broker_position_id,
                    f.order_id,
                    f.severity.as_str(),
                    detail,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
            let finding_seq = tx.last_insert_rowid();
            stored_findings.push(ReconciliationFindingRecord {
                finding_seq,
                reconcile_id: reconcile_id.clone(),
                account_id: account_id.clone(),
                finding_kind: f.finding_kind,
                broker_position_id: f.broker_position_id.clone(),
                order_id: f.order_id.clone(),
                severity: f.severity,
                detail,
                recorded_at: now,
            });
        }

        for pos_id in closed_at_broker_positions {
            let pos_id = validate_safe_id("broker_position_id", pos_id)?;
            tx.execute(
                "INSERT INTO position_reconciliation_events
                 (account_id, broker_position_id, event_kind, direction, volume, stop_loss,
                  reconcile_id, origin, reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, ?2, 'CLOSED_AT_BROKER', NULL, NULL, NULL, ?3, 'WORKER', ?4, ?5, ?6, ?7)",
                params![
                    account_id,
                    pos_id,
                    reconcile_id,
                    REASON_POSITION_CLOSED_AT_BROKER,
                    format!(
                        "position_id={pos_id} absent in two consecutive broker snapshots; cause and PnL not fabricated"
                    ),
                    actor,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
        }

        tx.commit().map_err(map_storage_err)?;
        Ok((
            ReconciliationRunRecord {
                reconcile_seq,
                reconcile_id,
                account_id,
                engine_run_id,
                status,
                drawdown_limits_configured,
                findings_count: findings.len(),
                broker_positions_count,
                summary,
                observed_at,
                recorded_at: now,
            },
            stored_findings,
        ))
    }

    /// Lists locally open AIGES positions (from `FILLED` orders) factoring in confirmed
    /// partial closes, `CLOSED_AT_BROKER` events, and user `ACK_DIVERGENCE` events.
    pub fn list_locally_open_aiges_positions(
        &self,
        account_id: &str,
    ) -> DomainResult<Vec<TrackedAigesPosition>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.order_id, r.symbol, r.direction, r.requested_volume, r.stop_loss,
                        u.broker_position_id, u.recorded_at
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 JOIN order_broker_updates u ON u.order_id = r.order_id
                 WHERE r.account_id = ?1
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq) FROM order_events e2 WHERE e2.order_id = r.order_id
                   )
                   AND e.to_state = 'FILLED'
                   AND u.broker_position_id IS NOT NULL
                   AND u.update_seq = (
                       SELECT MAX(u2.update_seq) FROM order_broker_updates u2
                       WHERE u2.order_id = r.order_id AND u2.broker_position_id IS NOT NULL
                   )
                 ORDER BY u.broker_position_id ASC, r.order_id ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;

        let mut out = Vec::new();
        for (order_id, symbol, dir_raw, vol_raw, sl_raw, broker_position_id, filled_at_raw) in rows
        {
            let closed_at_broker: Option<String> = self
                .conn
                .query_row(
                    "SELECT recorded_at FROM position_reconciliation_events
                     WHERE account_id = ?1
                       AND broker_position_id = ?2
                       AND event_kind = 'CLOSED_AT_BROKER'
                     ORDER BY event_seq DESC
                     LIMIT 1",
                    params![account_id, broker_position_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_storage_err)?;
            if let Some(cab_at) = closed_at_broker {
                if cab_at >= filled_at_raw {
                    continue;
                }
            }

            let mut expected_direction = OrderDirection::parse(&dir_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt order_requests.direction '{dir_raw}'"))
            })?;
            let mut expected_volume = decimal_from_canonical_text(&vol_raw)?;
            let mut expected_stop_loss = decimal_from_canonical_text(&sl_raw)?;

            // P15-02-A4: apply latest user ACK_DIVERGENCE FIRST, then subtract ONLY confirmed
            // closes whose `position_close_events.event_seq` is strictly AFTER that ack's
            // `close_event_seq_watermark` (ordered by sequence, never wall clock).
            let div_opt = self
                .conn
                .query_row(
                    "SELECT direction, volume, stop_loss, close_event_seq_watermark, recorded_at
                     FROM position_reconciliation_events
                     WHERE account_id = ?1
                       AND broker_position_id = ?2
                       AND event_kind = 'ACK_DIVERGENCE'
                     ORDER BY event_seq DESC
                     LIMIT 1",
                    params![account_id, broker_position_id],
                    |r| {
                        Ok((
                            r.get::<_, Option<String>>(0)?,
                            r.get::<_, Option<String>>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()
                .map_err(map_storage_err)?;
            let mut min_close_seq: i64 = 0;
            let mut ack_recorded_at: Option<DateTime<Utc>> = None;
            if let Some((d_opt, v_opt, sl_opt, watermark, ack_at_raw)) = div_opt {
                if let Some(d_str) = d_opt {
                    if let Some(d) = OrderDirection::parse(&d_str) {
                        expected_direction = d;
                    }
                }
                if let Some(v_str) = v_opt {
                    expected_volume = decimal_from_canonical_text(&v_str)?;
                }
                if let Some(sl_str) = sl_opt {
                    expected_stop_loss = decimal_from_canonical_text(&sl_str)?;
                }
                min_close_seq = watermark;
                ack_recorded_at = Some(parse_ts(&ack_at_raw)?);
            }

            // P21-04-FIX A2: the latest CONFIRMED stop-loss change recorded by AIGES
            // overrides the order's initial SL (and a divergence ack older than it).
            if let Some(confirmed) =
                self.latest_confirmed_stop_loss_change(account_id, &broker_position_id)?
            {
                let newer_than_ack = match ack_recorded_at {
                    Some(ack_at) => confirmed.recorded_at > ack_at,
                    None => true,
                };
                if newer_than_ack {
                    expected_stop_loss = confirmed.requested_stop_loss;
                }
            }

            // Subtract confirmed closes strictly after min_close_seq.
            let mut close_stmt = self
                .conn
                .prepare(
                    "SELECT c.requested_volume
                     FROM position_close_requests c
                     JOIN position_close_events ce ON ce.close_id = c.close_id
                     WHERE c.account_id = ?1
                       AND c.broker_position_id = ?2
                       AND ce.event_seq = (
                           SELECT MAX(ce2.event_seq) FROM position_close_events ce2
                           WHERE ce2.close_id = c.close_id
                       )
                       AND ce.to_state = 'CLOSED'
                       AND ce.event_seq > ?3
                     ORDER BY ce.event_seq ASC",
                )
                .map_err(map_storage_err)?;
            let closed_vols = close_stmt
                .query_map(
                    params![account_id, broker_position_id, min_close_seq],
                    |r| r.get::<_, Option<String>>(0),
                )
                .map_err(map_storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_storage_err)?;
            let mut fully_closed = false;
            for cv in closed_vols {
                match cv {
                    None => {
                        fully_closed = true;
                        break;
                    }
                    Some(s) => {
                        expected_volume -= decimal_from_canonical_text(&s)?;
                    }
                }
            }
            if fully_closed || expected_volume <= Decimal::ZERO {
                continue;
            }

            out.push(TrackedAigesPosition {
                order_id,
                broker_position_id,
                symbol,
                expected_direction,
                expected_volume,
                expected_stop_loss,
            });
        }
        Ok(out)
    }

    /// Finds any `FILLED` AIGES order that owns `broker_position_id` on `account_id`, even if
    /// local net volume reached `<= 0` (`P15-02-A4`: an AIGES position still open at the broker
    /// MUST always remain under SL protection monitoring and never be treated as external).
    pub fn find_filled_aiges_order_for_position(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<Option<(String, Decimal)>> {
        let row_opt: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT r.order_id, r.stop_loss
                 FROM order_requests r
                 JOIN order_events e ON e.order_id = r.order_id
                 JOIN order_broker_updates u ON u.order_id = r.order_id
                 WHERE r.account_id = ?1
                   AND u.broker_position_id = ?2
                   AND e.event_seq = (
                       SELECT MAX(e2.event_seq) FROM order_events e2 WHERE e2.order_id = r.order_id
                   )
                   AND e.to_state = 'FILLED'
                 ORDER BY u.update_seq DESC
                 LIMIT 1",
                params![account_id, broker_position_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((order_id, sl_raw)) = row_opt else {
            return Ok(None);
        };
        Ok(Some((order_id, decimal_from_canonical_text(&sl_raw)?)))
    }

    pub fn latest_external_ack_for_position(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<Option<PositionReconciliationEventRecord>> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT event_seq, account_id, broker_position_id, event_kind, direction, volume,
                        stop_loss, reconcile_id, origin, reason_code, reason_detail, actor, recorded_at
                 FROM position_reconciliation_events
                 WHERE account_id = ?1
                   AND broker_position_id = ?2
                   AND event_kind = 'ACK_EXTERNAL'
                 ORDER BY event_seq DESC
                 LIMIT 1",
                params![account_id, broker_position_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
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
            event_seq,
            account_id,
            broker_position_id,
            kind_raw,
            dir_raw,
            vol_raw,
            sl_raw,
            reconcile_id,
            origin,
            reason_code,
            reason_detail,
            actor,
            recorded_raw,
        )) = row_opt
        else {
            return Ok(None);
        };
        let event_kind = PositionReconciliationEventKind::parse(&kind_raw)
            .ok_or_else(|| DomainError::StorageError(format!("corrupt event_kind '{kind_raw}'")))?;
        let direction = match dir_raw {
            Some(ref s) => OrderDirection::parse(s),
            None => None,
        };
        let volume = match vol_raw {
            Some(ref s) => Some(decimal_from_canonical_text(s)?),
            None => None,
        };
        let stop_loss = match sl_raw {
            Some(ref s) => Some(decimal_from_canonical_text(s)?),
            None => None,
        };
        Ok(Some(PositionReconciliationEventRecord {
            event_seq,
            account_id,
            broker_position_id,
            event_kind,
            direction,
            volume,
            stop_loss,
            reconcile_id,
            origin,
            reason_code,
            reason_detail,
            actor,
            recorded_at: utc_from_text(&recorded_raw)?,
        }))
    }

    /// Returns `true` if the most recent non-`FAILED` reconciliation snapshot for `account_id`
    /// recorded `LOCAL_POSITION_MISSING_ONCE` for `broker_position_id` (two-snapshot close rule).
    pub fn was_position_missing_once_in_prev_snapshot(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<bool> {
        let prev_reconcile_id: Option<String> = self
            .conn
            .query_row(
                "SELECT reconcile_id FROM reconciliation_runs
                 WHERE account_id = ?1 AND status != 'FAILED'
                 ORDER BY reconcile_seq DESC
                 LIMIT 1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some(prev_id) = prev_reconcile_id else {
            return Ok(false);
        };
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM reconciliation_findings
                 WHERE reconcile_id = ?1
                   AND broker_position_id = ?2
                   AND finding_kind = 'LOCAL_POSITION_MISSING_ONCE'",
                params![prev_id, broker_position_id],
                |r| r.get(0),
            )
            .map_err(map_storage_err)?;
        Ok(count > 0)
    }

    pub fn list_reconciliation_findings(
        &self,
        reconcile_id: &str,
    ) -> DomainResult<Vec<ReconciliationFindingRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT finding_seq, reconcile_id, account_id, finding_kind,
                        broker_position_id, order_id, severity, detail, recorded_at
                 FROM reconciliation_findings
                 WHERE reconcile_id = ?1
                 ORDER BY finding_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![reconcile_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for (
            finding_seq,
            reconcile_id,
            account_id,
            kind_raw,
            broker_position_id,
            order_id,
            sev_raw,
            detail,
            recorded_raw,
        ) in rows
        {
            let finding_kind = ReconciliationFindingKind::parse(&kind_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt finding_kind '{kind_raw}'"))
            })?;
            let severity = FindingSeverity::parse(&sev_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt severity '{sev_raw}'"))
            })?;
            out.push(ReconciliationFindingRecord {
                finding_seq,
                reconcile_id,
                account_id,
                finding_kind,
                broker_position_id,
                order_id,
                severity,
                detail,
                recorded_at: utc_from_text(&recorded_raw)?,
            });
        }
        Ok(out)
    }

    pub fn list_entry_activation_events(
        &self,
        account_id: &str,
    ) -> DomainResult<Vec<EntryActivationEventRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_seq, account_id, engine_run_id, action, origin,
                        reason_code, reason_detail, actor, recorded_at
                 FROM entry_activation_events
                 WHERE account_id = ?1
                 ORDER BY event_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for (
            event_seq,
            account_id,
            engine_run_id,
            action_raw,
            origin,
            reason_code,
            reason_detail,
            actor,
            recorded_raw,
        ) in rows
        {
            let action = EntryActivationAction::parse(&action_raw).ok_or_else(|| {
                DomainError::StorageError(format!("corrupt action '{action_raw}'"))
            })?;
            out.push(EntryActivationEventRecord {
                event_seq,
                account_id,
                engine_run_id,
                action,
                origin,
                reason_code,
                reason_detail,
                actor,
                recorded_at: utc_from_text(&recorded_raw)?,
            });
        }
        Ok(out)
    }

    pub fn list_position_reconciliation_events(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<Vec<PositionReconciliationEventRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_seq, account_id, broker_position_id, event_kind, direction, volume,
                        stop_loss, reconcile_id, origin, reason_code, reason_detail, actor, recorded_at
                 FROM position_reconciliation_events
                 WHERE account_id = ?1 AND broker_position_id = ?2
                 ORDER BY event_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id, broker_position_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                ))
            })
            .map_err(map_storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_storage_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for (
            event_seq,
            account_id,
            broker_position_id,
            kind_raw,
            dir_raw,
            vol_raw,
            sl_raw,
            reconcile_id,
            origin,
            reason_code,
            reason_detail,
            actor,
            recorded_raw,
        ) in rows
        {
            let event_kind =
                PositionReconciliationEventKind::parse(&kind_raw).ok_or_else(|| {
                    DomainError::StorageError(format!("corrupt event_kind '{kind_raw}'"))
                })?;
            let direction = match dir_raw {
                Some(ref s) => OrderDirection::parse(s),
                None => None,
            };
            let volume = match vol_raw {
                Some(ref s) => Some(decimal_from_canonical_text(s)?),
                None => None,
            };
            let stop_loss = match sl_raw {
                Some(ref s) => Some(decimal_from_canonical_text(s)?),
                None => None,
            };
            out.push(PositionReconciliationEventRecord {
                event_seq,
                account_id,
                broker_position_id,
                event_kind,
                direction,
                volume,
                stop_loss,
                reconcile_id,
                origin,
                reason_code,
                reason_detail,
                actor,
                recorded_at: utc_from_text(&recorded_raw)?,
            });
        }
        Ok(out)
    }

    /// Runs `read` inside one SQLite read snapshot and takes `now` only after the snapshot is
    /// fixed (`P15-03-A3`): every reconciliation run `read` can see was committed before `now`,
    /// so a cycle committing concurrently cannot look like a clock rollback. A real rollback
    /// (`now < observed_at` of a run already in the snapshot) is still refused by the gate.
    pub fn read_at_snapshot_then_now<T>(
        &self,
        clock: &dyn Clock,
        read: impl FnOnce(&Self, DateTime<Utc>) -> T,
    ) -> DomainResult<(T, DateTime<Utc>)> {
        let tx = self.conn.unchecked_transaction().map_err(map_storage_err)?;
        // The first read of a deferred transaction fixes its snapshot.
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM reconciliation_runs)",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(map_storage_err)?;
        let now = clock.now();
        let out = read(self, now);
        tx.rollback().map_err(map_storage_err)?;
        Ok((out, now))
    }

    pub fn query_account_safety_status(
        &self,
        account_id: &str,
        now: DateTime<Utc>,
        max_reconcile_age_secs: i64,
    ) -> DomainResult<AccountSafetyStatusReport> {
        let latest_run =
            latest_engine_run_in_conn(&self.conn).map_err(DomainError::StorageError)?;
        let latest_act = latest_effective_activation_in_conn(&self.conn, account_id)
            .map_err(DomainError::StorageError)?;
        let latest_rec = latest_reconciliation_run_in_conn(&self.conn, account_id)
            .map_err(DomainError::StorageError)?;
        let kill_switch = read_kill_switch_status_in_conn(
            &self.conn,
            &KillSwitchScope::Account(account_id.to_string()),
        );

        let latest_engine_run_id = latest_run.as_ref().map(|r| r.run_id.clone());
        let (latest_activation_action, latest_activation_run_id) = match latest_act {
            Some((action, run_id)) => (Some(action), run_id),
            None => (None, None),
        };
        let entry_active_for_current_run = matches!(
            (latest_activation_action, latest_activation_run_id.as_deref(), latest_engine_run_id.as_deref()),
            (Some(EntryActivationAction::Activated), Some(a), Some(b)) if a == b
        );

        let gate_res = if kill_switch.effective_active {
            Err(TokenRejection::new(
                REASON_KILL_SWITCH_ACTIVE,
                kill_switch
                    .fail_closed_reason
                    .clone()
                    .unwrap_or_else(|| "kill switch is active".to_string()),
            ))
        } else {
            check_entry_safety_gate_in_tx(&self.conn, account_id, now, max_reconcile_age_secs)
        };
        let (entry_allowed, entry_block_reason, entry_block_detail) = match gate_res {
            Ok(()) => (true, None, None),
            Err(rej) => (false, Some(rej.reason_code.to_string()), Some(rej.detail)),
        };

        Ok(AccountSafetyStatusReport {
            account_id: account_id.to_string(),
            latest_engine_run_id,
            entry_active_for_current_run,
            latest_activation_action,
            latest_activation_run_id,
            latest_reconciliation_id: latest_rec.as_ref().map(|r| r.reconcile_id.clone()),
            latest_reconciliation_run_id: latest_rec.as_ref().map(|r| r.engine_run_id.clone()),
            latest_reconciliation_status: latest_rec.as_ref().map(|r| r.status),
            latest_reconciliation_observed_at: latest_rec.as_ref().map(|r| r.observed_at),
            drawdown_limits_configured: latest_rec
                .as_ref()
                .is_some_and(|r| r.drawdown_limits_configured),
            kill_switch,
            entry_allowed,
            entry_block_reason,
            entry_block_detail,
            max_reconcile_age_secs,
            evaluated_at: now,
        })
    }

    /// Test-only setup helper for prior-batch tests (`P15-01`, `P21-02`) that explicitly
    /// registers an engine run (if absent), activates entry as `MANUAL`/`owner`, and records
    /// a fresh `CLEAN` drawdown-configured reconciliation run on `clock.now()`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_ready_entry_safety_for_test(
        &mut self,
        account_id: &str,
        clock: &dyn Clock,
    ) -> DomainResult<String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEST_SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let now = clock.now();
        let run_id = match self.latest_engine_run()? {
            Some(r) => r.run_id,
            None => {
                let id = format!(
                    "test-run-{}-{}-{seq}",
                    std::process::id(),
                    now.timestamp_micros()
                );
                self.register_engine_run(&id, std::process::id(), "test-engine", clock)?
                    .run_id
            }
        };
        self.activate_entry(
            account_id,
            AuthorizationOrigin::Manual,
            "owner",
            "test setup explicit entry activation",
            clock,
        )?;
        // P15-01-A8: the process id keeps ids unique when several test processes share one
        // database under the same (fixed) test clock.
        let rec_id = format!(
            "test-rec-{account_id}-{}-{}-{seq}",
            std::process::id(),
            now.timestamp_micros()
        );
        let (rec, _) = self.record_reconciliation_cycle_atomically(
            &rec_id,
            account_id,
            &run_id,
            ReconciliationStatus::Clean,
            true,
            0,
            "test setup CLEAN reconciliation",
            now,
            &[],
            &[],
            "test-engine",
            clock,
        )?;
        Ok(rec.reconcile_id)
    }

    // -----------------------------------------------------------------------
    // Read-only summary queries for Engine API (P21-04)
    // -----------------------------------------------------------------------

    /// Reads recent manual orders for `account_id`, joined with each order's latest
    /// lifecycle event and latest broker update (newest first). Pure read-only.
    pub fn list_recent_orders_for_account(
        &self,
        account_id: &str,
        state_filter: Option<OrderLifecycleState>,
        limit: usize,
    ) -> DomainResult<Vec<OrderSummaryRecord>> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let cap = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.order_id, r.account_id, r.symbol, r.direction,
                        r.requested_volume, r.worst_price, r.stop_loss,
                        r.actor, r.created_at,
                        e.to_state, e.reason_code, e.reason_detail, e.recorded_at,
                        (SELECT u.operation_id FROM order_broker_updates u
                         WHERE u.order_id = r.order_id AND u.operation_id IS NOT NULL
                         ORDER BY u.update_seq DESC LIMIT 1),
                        (SELECT u.broker_position_id FROM order_broker_updates u
                         WHERE u.order_id = r.order_id AND u.broker_position_id IS NOT NULL
                         ORDER BY u.update_seq DESC LIMIT 1),
                        (SELECT u.protection_status FROM order_broker_updates u
                         WHERE u.order_id = r.order_id
                         ORDER BY u.update_seq DESC LIMIT 1),
                        (SELECT u.alarm_code FROM order_broker_updates u
                         WHERE u.order_id = r.order_id AND u.alarm_code IS NOT NULL
                         ORDER BY u.update_seq DESC LIMIT 1),
                        (SELECT u.kill_switch_event_seq FROM order_broker_updates u
                         WHERE u.order_id = r.order_id AND u.kill_switch_event_seq IS NOT NULL
                         ORDER BY u.update_seq DESC LIMIT 1)
                 FROM order_requests r
                 LEFT JOIN order_events e
                   ON e.event_seq = (
                       SELECT e2.event_seq FROM order_events e2
                       WHERE e2.order_id = r.order_id
                       ORDER BY e2.event_seq DESC LIMIT 1
                   )
                 WHERE r.account_id = ?1
                   AND (?2 IS NULL OR e.to_state = ?2)
                 ORDER BY r.created_at DESC, r.rowid DESC
                 LIMIT ?3",
            )
            .map_err(map_storage_err)?;
        let filter_str = state_filter.map(|s| s.as_str().to_string());
        let rows = stmt
            .query_map(params![account_id, filter_str, cap], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, Option<String>>(12)?,
                    row.get::<_, Option<String>>(13)?,
                    row.get::<_, Option<String>>(14)?,
                    row.get::<_, Option<String>>(15)?,
                    row.get::<_, Option<String>>(16)?,
                    row.get::<_, Option<i64>>(17)?,
                ))
            })
            .map_err(map_storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let (
                order_id,
                acc,
                symbol,
                dir_raw,
                vol_raw,
                wp_raw,
                sl_raw,
                actor,
                created_raw,
                state_raw,
                reason_code,
                reason_detail,
                updated_raw,
                operation_id,
                broker_position_id,
                prot_raw,
                alarm_code,
                kill_switch_event_seq,
            ) = item.map_err(map_storage_err)?;
            let direction = OrderDirection::parse(&dir_raw).ok_or_else(|| {
                DomainError::StorageError(format!(
                    "invalid direction '{dir_raw}' in order_requests '{order_id}'"
                ))
            })?;
            let state = match state_raw.as_deref() {
                Some(raw) => OrderLifecycleState::parse(raw).ok_or_else(|| {
                    DomainError::StorageError(format!(
                        "invalid state '{raw}' in order_events for '{order_id}'"
                    ))
                })?,
                None => OrderLifecycleState::Proposed,
            };
            let protection_status = match prot_raw.as_deref() {
                Some(raw) => ProtectionStatus::parse(raw).unwrap_or(ProtectionStatus::Unknown),
                None => match state {
                    OrderLifecycleState::Rejected | OrderLifecycleState::Cancelled => {
                        ProtectionStatus::NotApplicable
                    }
                    _ => ProtectionStatus::Unknown,
                },
            };
            let created_at = crate::parse_ts(&created_raw)?;
            let updated_at = match updated_raw.as_deref() {
                Some(raw) => crate::parse_ts(raw)?,
                None => created_at,
            };
            out.push(OrderSummaryRecord {
                order_id,
                account_id: acc,
                symbol,
                direction,
                requested_volume: decimal_from_canonical_text(&vol_raw).map_err(map_storage_err)?,
                worst_price: decimal_from_canonical_text(&wp_raw).map_err(map_storage_err)?,
                stop_loss: decimal_from_canonical_text(&sl_raw).map_err(map_storage_err)?,
                state,
                protection_status,
                broker_position_id,
                operation_id,
                reason_code: reason_code.unwrap_or_else(|| "proposed".to_string()),
                reason_detail: reason_detail.unwrap_or_default(),
                alarm_code,
                kill_switch_event_seq,
                actor,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    }

    /// Reads recent position close requests for `account_id`, joined with each close's
    /// latest lifecycle event (newest first). Pure read-only.
    pub fn list_recent_closes_for_account(
        &self,
        account_id: &str,
        limit: usize,
    ) -> DomainResult<Vec<PositionCloseSummaryRecord>> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let cap = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.close_id, r.account_id, r.broker_position_id,
                        r.requested_volume, r.baseline_position_volume,
                        r.actor, r.created_at,
                        e.to_state, e.operation_id, e.reason_code, e.reason_detail, e.recorded_at
                 FROM position_close_requests r
                 LEFT JOIN position_close_events e
                   ON e.event_seq = (
                       SELECT e2.event_seq FROM position_close_events e2
                       WHERE e2.close_id = r.close_id
                       ORDER BY e2.event_seq DESC LIMIT 1
                   )
                 WHERE r.account_id = ?1
                 ORDER BY r.created_at DESC, r.rowid DESC
                 LIMIT ?2",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id, cap], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                ))
            })
            .map_err(map_storage_err)?;
        let mut out = Vec::new();
        for item in rows {
            let (
                close_id,
                acc,
                broker_position_id,
                req_vol_raw,
                base_vol_raw,
                actor,
                created_raw,
                state_raw,
                operation_id,
                reason_code,
                reason_detail,
                updated_raw,
            ) = item.map_err(map_storage_err)?;
            let state = match state_raw.as_deref() {
                Some(raw) => PositionCloseState::parse(raw).ok_or_else(|| {
                    DomainError::StorageError(format!(
                        "invalid state '{raw}' in position_close_events for '{close_id}'"
                    ))
                })?,
                None => PositionCloseState::Submitted,
            };
            let requested_volume = req_vol_raw
                .as_deref()
                .map(|raw| decimal_from_canonical_text(raw).map_err(map_storage_err))
                .transpose()?;
            let created_at = crate::parse_ts(&created_raw)?;
            let updated_at = match updated_raw.as_deref() {
                Some(raw) => crate::parse_ts(raw)?,
                None => created_at,
            };
            out.push(PositionCloseSummaryRecord {
                close_id,
                account_id: acc,
                broker_position_id,
                requested_volume,
                baseline_position_volume: decimal_from_canonical_text(&base_vol_raw)
                    .map_err(map_storage_err)?,
                state,
                operation_id,
                reason_code: reason_code.unwrap_or_else(|| "submitted".to_string()),
                reason_detail: reason_detail.unwrap_or_default(),
                actor,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    }

    /// Reads the earliest recorded `equity_observations.equity` for `(account_id, trading_day)`.
    /// Returns `None` if no observation exists yet for that UTC trading day. Pure read-only.
    pub fn latest_daily_equity_baseline(
        &self,
        account_id: &str,
        trading_day: &str,
    ) -> DomainResult<Option<Decimal>> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT equity FROM equity_observations
                 WHERE account_id = ?1 AND trading_day = ?2
                 ORDER BY obs_seq ASC
                 LIMIT 1",
                params![account_id, trading_day],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_storage_err)?;
        raw.as_deref()
            .map(|s| decimal_from_canonical_text(s).map_err(map_storage_err))
            .transpose()
    }

    /// Appends one immutable stop-loss change event (`P21-04-FIX` A2).
    #[allow(clippy::too_many_arguments)]
    pub fn append_position_stop_loss_change(
        &mut self,
        account_id: &str,
        broker_position_id: &str,
        client_request_key: &str,
        sl_order_id: &str,
        requested_stop_loss: Decimal,
        previous_stop_loss: Decimal,
        state: StopLossChangeState,
        operation_id: Option<&str>,
        reason_code: &str,
        reason_detail: &str,
        actor: &str,
        clock: &dyn Clock,
    ) -> DomainResult<i64> {
        let account_id = validate_safe_id("account_id", account_id)?;
        let broker_position_id = validate_safe_id("broker_position_id", broker_position_id)?;
        let client_request_key = validate_non_empty_text("client_request_key", client_request_key)?;
        let sl_order_id = validate_safe_id("sl_order_id", sl_order_id)?;
        let reason_code = validate_non_empty_text("reason_code", reason_code)?;
        let actor = validate_non_empty_text("actor", actor)?;
        if requested_stop_loss <= Decimal::ZERO || previous_stop_loss <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "stop-loss prices must be strictly positive".to_string(),
            ));
        }
        let now_text = utc_to_text(&clock.now());
        self.conn
            .execute(
                "INSERT INTO position_stop_loss_changes
                 (account_id, broker_position_id, client_request_key, sl_order_id,
                  requested_stop_loss, previous_stop_loss, state, operation_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    account_id,
                    broker_position_id,
                    client_request_key,
                    sl_order_id,
                    decimal_to_canonical_text(&requested_stop_loss),
                    decimal_to_canonical_text(&previous_stop_loss),
                    state.as_str(),
                    operation_id,
                    reason_code,
                    reason_detail,
                    actor,
                    now_text,
                ],
            )
            .map_err(map_storage_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Returns every stop-loss change event for one `(account_id, client_request_key)`
    /// ordered by `change_seq ASC`.
    pub fn list_position_stop_loss_changes_for_key(
        &self,
        account_id: &str,
        client_request_key: &str,
    ) -> DomainResult<Vec<PositionStopLossChangeRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT change_seq, account_id, broker_position_id, client_request_key,
                        sl_order_id, requested_stop_loss, previous_stop_loss, state,
                        operation_id, reason_code, reason_detail, actor, recorded_at
                 FROM position_stop_loss_changes
                 WHERE account_id = ?1 AND client_request_key = ?2
                 ORDER BY change_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id, client_request_key], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, String>(11)?,
                    row.get::<_, String>(12)?,
                ))
            })
            .map_err(map_storage_err)?;
        let mut out = Vec::new();
        for row in rows {
            let (
                change_seq,
                account_id,
                broker_position_id,
                client_request_key,
                sl_order_id,
                req_sl,
                prev_sl,
                state,
                operation_id,
                reason_code,
                reason_detail,
                actor,
                recorded_at,
            ) = row.map_err(map_storage_err)?;
            out.push(PositionStopLossChangeRecord {
                change_seq,
                account_id,
                broker_position_id,
                client_request_key,
                sl_order_id,
                requested_stop_loss: decimal_from_canonical_text(&req_sl)
                    .map_err(map_storage_err)?,
                previous_stop_loss: decimal_from_canonical_text(&prev_sl)
                    .map_err(map_storage_err)?,
                state: StopLossChangeState::parse(&state).ok_or_else(|| {
                    DomainError::StorageError(format!(
                        "corrupt position_stop_loss_changes.state '{state}'"
                    ))
                })?,
                operation_id,
                reason_code,
                reason_detail,
                actor,
                recorded_at: parse_ts(&recorded_at)?,
            });
        }
        Ok(out)
    }

    /// Latest `CONFIRMED` stop-loss change for a broker position, if any.
    pub fn latest_confirmed_stop_loss_change(
        &self,
        account_id: &str,
        broker_position_id: &str,
    ) -> DomainResult<Option<PositionStopLossChangeRecord>> {
        let row = self
            .conn
            .query_row(
                "SELECT change_seq, account_id, broker_position_id, client_request_key,
                        sl_order_id, requested_stop_loss, previous_stop_loss, state,
                        operation_id, reason_code, reason_detail, actor, recorded_at
                 FROM position_stop_loss_changes
                 WHERE account_id = ?1 AND broker_position_id = ?2 AND state = 'CONFIRMED'
                 ORDER BY change_seq DESC
                 LIMIT 1",
                params![account_id, broker_position_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, Option<String>>(8)?,
                        row.get::<_, String>(9)?,
                        row.get::<_, String>(10)?,
                        row.get::<_, String>(11)?,
                        row.get::<_, String>(12)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)?;
        let Some((
            change_seq,
            account_id,
            broker_position_id,
            client_request_key,
            sl_order_id,
            req_sl,
            prev_sl,
            state,
            operation_id,
            reason_code,
            reason_detail,
            actor,
            recorded_at,
        )) = row
        else {
            return Ok(None);
        };
        Ok(Some(PositionStopLossChangeRecord {
            change_seq,
            account_id,
            broker_position_id,
            client_request_key,
            sl_order_id,
            requested_stop_loss: decimal_from_canonical_text(&req_sl).map_err(map_storage_err)?,
            previous_stop_loss: decimal_from_canonical_text(&prev_sl).map_err(map_storage_err)?,
            state: StopLossChangeState::parse(&state).ok_or_else(|| {
                DomainError::StorageError(format!(
                    "corrupt position_stop_loss_changes.state '{state}'"
                ))
            })?,
            operation_id,
            reason_code,
            reason_detail,
            actor,
            recorded_at: parse_ts(&recorded_at)?,
        }))
    }

    /// Latest stop-loss change row per broker position whose latest state is still
    /// `REQUESTED` or `UNCERTAIN` (needs broker-snapshot resolution).
    pub fn list_unresolved_stop_loss_changes(
        &self,
        account_id: &str,
    ) -> DomainResult<Vec<PositionStopLossChangeRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT c.change_seq, c.account_id, c.broker_position_id, c.client_request_key,
                        c.sl_order_id, c.requested_stop_loss, c.previous_stop_loss, c.state,
                        c.operation_id, c.reason_code, c.reason_detail, c.actor, c.recorded_at
                 FROM position_stop_loss_changes c
                 WHERE c.account_id = ?1
                   AND c.change_seq = (
                       SELECT MAX(c2.change_seq) FROM position_stop_loss_changes c2
                       WHERE c2.account_id = c.account_id
                         AND c2.broker_position_id = c.broker_position_id
                   )
                   AND c.state IN ('REQUESTED', 'UNCERTAIN')
                 ORDER BY c.change_seq ASC",
            )
            .map_err(map_storage_err)?;
        let rows = stmt
            .query_map(params![account_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, String>(11)?,
                    row.get::<_, String>(12)?,
                ))
            })
            .map_err(map_storage_err)?;
        let mut out = Vec::new();
        for row in rows {
            let (
                change_seq,
                account_id,
                broker_position_id,
                client_request_key,
                sl_order_id,
                req_sl,
                prev_sl,
                state,
                operation_id,
                reason_code,
                reason_detail,
                actor,
                recorded_at,
            ) = row.map_err(map_storage_err)?;
            out.push(PositionStopLossChangeRecord {
                change_seq,
                account_id,
                broker_position_id,
                client_request_key,
                sl_order_id,
                requested_stop_loss: decimal_from_canonical_text(&req_sl)
                    .map_err(map_storage_err)?,
                previous_stop_loss: decimal_from_canonical_text(&prev_sl)
                    .map_err(map_storage_err)?,
                state: StopLossChangeState::parse(&state).ok_or_else(|| {
                    DomainError::StorageError(format!(
                        "corrupt position_stop_loss_changes.state '{state}'"
                    ))
                })?,
                operation_id,
                reason_code,
                reason_detail,
                actor,
                recorded_at: parse_ts(&recorded_at)?,
            });
        }
        Ok(out)
    }

    /// Appends the original raw assessment hashes alongside the display-based hashes
    /// stored on the order (`P21-04-FIX` A3).
    #[allow(clippy::too_many_arguments)]
    pub fn record_order_assessment_evidence(
        &mut self,
        order_id: &str,
        assessment_verdict_hash_sha256: &str,
        assessment_warnings_hash_sha256: &str,
        display_verdict_hash_sha256: &str,
        display_warnings_hash_sha256: &str,
        clock: &dyn Clock,
    ) -> DomainResult<()> {
        let order_id = validate_safe_id("order_id", order_id)?;
        self.conn
            .execute(
                "INSERT INTO order_assessment_evidence
                 (order_id, assessment_verdict_hash_sha256, assessment_warnings_hash_sha256,
                  display_verdict_hash_sha256, display_warnings_hash_sha256, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    order_id,
                    assessment_verdict_hash_sha256,
                    assessment_warnings_hash_sha256,
                    display_verdict_hash_sha256,
                    display_warnings_hash_sha256,
                    utc_to_text(&clock.now()),
                ],
            )
            .map_err(map_storage_err)?;
        Ok(())
    }

    /// Reads back the assessment evidence row for an order (test/diagnostic helper).
    pub fn get_order_assessment_evidence(
        &self,
        order_id: &str,
    ) -> DomainResult<Option<(String, String, String, String)>> {
        self.conn
            .query_row(
                "SELECT assessment_verdict_hash_sha256, assessment_warnings_hash_sha256,
                        display_verdict_hash_sha256, display_warnings_hash_sha256
                 FROM order_assessment_evidence
                 WHERE order_id = ?1",
                params![order_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(map_storage_err)
    }
}

/// State of one stop-loss change event (`P21-04-FIX` A2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopLossChangeState {
    Requested,
    Confirmed,
    Rejected,
    Uncertain,
}

impl StopLossChangeState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "REQUESTED",
            Self::Confirmed => "CONFIRMED",
            Self::Rejected => "REJECTED",
            Self::Uncertain => "UNCERTAIN",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "REQUESTED" => Some(Self::Requested),
            "CONFIRMED" => Some(Self::Confirmed),
            "REJECTED" => Some(Self::Rejected),
            "UNCERTAIN" => Some(Self::Uncertain),
            _ => None,
        }
    }
}

/// Immutable stop-loss change event row (`P21-04-FIX` A2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionStopLossChangeRecord {
    pub change_seq: i64,
    pub account_id: String,
    pub broker_position_id: String,
    pub client_request_key: String,
    pub sl_order_id: String,
    pub requested_stop_loss: Decimal,
    pub previous_stop_loss: Decimal,
    pub state: StopLossChangeState,
    pub operation_id: Option<String>,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Summary projection of one manual order for `GET /v1/orders` (`P21-04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSummaryRecord {
    pub order_id: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub requested_volume: Decimal,
    pub worst_price: Decimal,
    pub stop_loss: Decimal,
    pub state: OrderLifecycleState,
    pub protection_status: ProtectionStatus,
    pub broker_position_id: Option<String>,
    pub operation_id: Option<String>,
    pub reason_code: String,
    pub reason_detail: String,
    pub alarm_code: Option<String>,
    pub kill_switch_event_seq: Option<i64>,
    pub actor: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Summary projection of one position close request for `GET /v1/orders` (`P21-04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionCloseSummaryRecord {
    pub close_id: String,
    pub account_id: String,
    pub broker_position_id: String,
    pub requested_volume: Option<Decimal>,
    pub baseline_position_volume: Decimal,
    pub state: PositionCloseState,
    pub operation_id: Option<String>,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
