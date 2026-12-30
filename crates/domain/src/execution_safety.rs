use chrono::{DateTime, Datelike, Duration, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{DomainError, DomainResult};
use crate::numeric::decimal_to_canonical_text;
use crate::provenance::utc_to_text;

// Canonical reason codes for kill switch, authorization tokens, and order events (P15-01).
pub const REASON_FORBIDDEN_ORIGIN: &str = "forbidden_origin";
pub const REASON_TOKEN_NOT_FOUND: &str = "token_not_found";
pub const REASON_KILL_SWITCH_ACTIVE: &str = "kill_switch_active";
pub const REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT: &str = "unknown_order_blocks_account";
pub const REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT: &str = "submitted_order_blocks_account";
pub const REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN: &str =
    "startup_recovery_submitted_to_unknown";
pub const REASON_TOKEN_NOT_CONSUMED: &str = "token_not_consumed";
pub const REASON_TOKEN_ALREADY_BOUND_TO_ORDER: &str = "token_already_bound_to_order";
pub const REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH: &str = "token_issued_before_kill_switch";
pub const REASON_ORDER_MISMATCH: &str = "order_consumption_mismatch";
pub const REASON_UNPROTECTED_POSITION_MISSING_SL: &str = "unprotected_position_missing_sl";
pub const REASON_BROKER_REJECTED: &str = "broker_rejected";
pub const REASON_BROKER_OUTCOME_UNKNOWN: &str = "broker_outcome_unknown";
pub const REASON_OPERATION_POLL_TIMEOUT: &str = "operation_poll_timeout";
pub const REASON_REAL_ACCOUNT_REJECTED: &str = "real_account_rejected";
pub const REASON_AUTHORIZATION_MISMATCH: &str = "authorization_mismatch";
pub const REASON_RECONCILE_ZERO_MATCHES: &str = "reconcile_zero_matches_requires_user";
pub const REASON_RECONCILE_AMBIGUOUS_MATCHES: &str = "reconcile_ambiguous_matches_requires_user";
pub const REASON_RECONCILE_FILLED: &str = "reconcile_verified_filled";
pub const REASON_RECONCILE_REJECTED: &str = "reconcile_verified_rejected";
pub const REASON_CLOSE_SUBMITTED: &str = "close_submitted";
pub const REASON_CLOSE_CONFIRMED: &str = "close_confirmed";
pub const REASON_CLOSE_REJECTED: &str = "close_rejected";
pub const REASON_CLOSE_UNKNOWN: &str = "close_outcome_unknown";
pub const REASON_PRE_SEND_SNAPSHOT_FAILED: &str = "pre_send_snapshot_failed";
pub const REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT: &str = "unresolved_close_blocks_account";
pub const REASON_BLOCKING_CLOSE_FOR_POSITION: &str = "blocking_close_for_position";
pub const REASON_STALE_POSITION_SNAPSHOT: &str = "stale_position_snapshot";
pub const REASON_POSITION_NOT_FOUND_IN_SNAPSHOT: &str = "position_not_found_in_snapshot";
pub const REASON_CLOSE_VOLUME_EXCEEDS_POSITION: &str = "close_volume_exceeds_position";
pub const REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN: &str = "startup_recovery_close_to_unknown";
pub const REASON_RECONCILE_CLOSE_POSITION_GONE: &str = "reconcile_close_position_gone";
pub const REASON_RECONCILE_CLOSE_VOLUME_REDUCED: &str = "reconcile_close_volume_reduced";
pub const REASON_RECONCILE_CLOSE_AMBIGUOUS: &str = "reconcile_close_ambiguous_requires_user";
pub const REASON_RECONCILE_UNPROTECTED_NO_OP_ID: &str =
    "reconcile_unprotected_no_op_id_requires_user";
pub const REASON_USER_RESOLVED_FILLED: &str = "user_resolved_filled";
pub const REASON_USER_RESOLVED_NOT_FILLED: &str = "user_resolved_not_filled";
pub const REASON_USER_RESOLVED_CLOSED: &str = "user_resolved_closed";
pub const REASON_USER_RESOLVED_NOT_CLOSED: &str = "user_resolved_not_closed";
pub const REASON_STALE_SNAPSHOT: &str = "stale_snapshot";
pub const REASON_SNAPSHOT_CONTRADICTS_CHOICE: &str = "snapshot_contradicts_choice";
pub const REASON_MIN_ELAPSED_NOT_MET: &str = "min_elapsed_since_submit_not_met";
pub const MAX_USER_RESOLUTION_SNAPSHOT_AGE_SECS: i64 = 30;
/// Proposed default reconciliation loop interval (seconds). Pending owner decision (`P15-02`).
pub const PROPOSED_RECONCILE_INTERVAL_SECS: u64 = 15;
/// Proposed maximum age of a `CLEAN` reconciliation snapshot before entries block (`P15-02`).
/// Pending owner decision.
pub const PROPOSED_RECONCILE_MAX_AGE_SECS: i64 = 60;

// Real HTTP timeout bounds for dispatcher lease expiration (`P15-02-A1`/`A2`),
// derived from `crates/execution/src/mutation.rs` (10s mutation) and
// `crates/data/src/providers/exness/client.rs` (25s read).
pub const DISPATCH_MUTATION_HTTP_TIMEOUT_SECS: i64 = 10;
pub const DISPATCH_READ_HTTP_TIMEOUT_SECS: i64 = 25;
pub const DISPATCH_LOCAL_MARGIN_SECS: i64 = 10;
/// Conservative default upper bound for 1 mutation (10s) + 10 polls (25s + 1s sleep) +
/// 1 snapshot (25s) + 10s local margin.
pub const DEFAULT_DISPATCH_MAX_DURATION_SECS: i64 = 304;

// Canonical reason codes for startup lock, periodic reconciliation, and drawdown (`P15-02`).
pub const REASON_NO_ENGINE_RUN: &str = "no_engine_run";
pub const REASON_ENTRY_NOT_ACTIVE: &str = "entry_not_active";
pub const REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN: &str = "entry_not_active_for_current_run";
pub const REASON_NO_CLEAN_RECONCILIATION_FOR_RUN: &str = "no_clean_reconciliation_for_run";
pub const REASON_RECONCILIATION_MISMATCH: &str = "reconciliation_mismatch";
pub const REASON_RECONCILIATION_FAILED: &str = "reconciliation_failed";
pub const REASON_RECONCILIATION_STALE: &str = "reconciliation_stale";
pub const REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED: &str = "drawdown_limits_not_configured";
pub const REASON_PERIODIC_ABANDONED_TO_UNKNOWN: &str = "periodic_abandoned_to_unknown";
pub const REASON_PERIODIC_CLOSE_ABANDONED_TO_UNKNOWN: &str = "periodic_close_abandoned_to_unknown";
pub const REASON_DISPATCH_PREEMPTED: &str = "dispatch_preempted";
pub const REASON_ENTRY_ACTIVATED: &str = "entry_activated";
pub const REASON_ENTRY_DEACTIVATED: &str = "entry_deactivated";
pub const REASON_POSITION_ACK_EXTERNAL: &str = "position_ack_external";
pub const REASON_POSITION_ACK_DIVERGENCE: &str = "position_ack_divergence";
pub const REASON_POSITION_CLOSED_AT_BROKER: &str = "position_closed_at_broker";
pub const REASON_TOKEN_ALREADY_CONSUMED: &str = "token_already_consumed";
pub const REASON_TOKEN_REVOKED: &str = "token_revoked";
pub const REASON_CLOCK_ROLLBACK: &str = "clock_rollback";
pub const REASON_TOKEN_EXPIRED: &str = "token_expired";
pub const REASON_REQUEST_HASH_MISMATCH: &str = "request_hash_mismatch";
pub const REASON_ACCOUNT_MISMATCH: &str = "account_mismatch";
pub const REASON_SYMBOL_MISMATCH: &str = "symbol_mismatch";
pub const REASON_DIRECTION_MISMATCH: &str = "direction_mismatch";
pub const REASON_VOLUME_EXCEEDS_BOUND: &str = "volume_exceeds_bound";
pub const REASON_PRICE_WORSE_THAN_BOUND: &str = "price_worse_than_bound";
pub const REASON_STOP_LOSS_MISMATCH: &str = "stop_loss_mismatch";
pub const REASON_VERDICT_HASH_MISMATCH: &str = "verdict_hash_mismatch";
pub const REASON_WARNINGS_HASH_MISMATCH: &str = "warnings_hash_mismatch";
pub const REASON_DRAWDOWN_LIMIT: &str = "drawdown_limit";
pub const REASON_MANUAL_ACTIVATION: &str = "manual_activation";
pub const REASON_MANUAL_DEACTIVATION: &str = "manual_deactivation";
pub const REASON_TOKEN_ISSUED: &str = "token_issued";
pub const REASON_TOKEN_CONSUMED: &str = "token_consumed";
pub const REASON_KILL_SWITCH_REVOKED: &str = "kill_switch_revoked";

pub const GLOBAL_KILL_SWITCH_SCOPE_KEY: &str = "global";

fn is_valid_safe_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.trim() == raw
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn validate_non_empty_text(field: &'static str, raw: &str) -> DomainResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{field} must not be empty or whitespace"
        )));
    }
    Ok(trimmed.to_string())
}

pub fn validate_safe_id(field: &'static str, raw: &str) -> DomainResult<String> {
    if !is_valid_safe_id(raw) {
        return Err(DomainError::InvalidIdentifier {
            kind: field,
            value: raw.to_string(),
        });
    }
    Ok(raw.to_string())
}

pub fn validate_sha256_hex(field: &'static str, raw: &str) -> DomainResult<String> {
    if raw.len() != 64
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(DomainError::ValidationError(format!(
            "{field} must be a 64-character lowercase SHA-256 hex digest"
        )));
    }
    Ok(raw.to_string())
}

/// Scope of a persistent kill switch (`FR-RISK-11`, `FR-BOT-09`).
/// Uses internal `account_id` only; never pass raw broker account numbers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "account_id", rename_all = "snake_case")]
pub enum KillSwitchScope {
    Global,
    Account(String),
}

impl KillSwitchScope {
    pub fn parse_cli_scope(raw: &str) -> DomainResult<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case(GLOBAL_KILL_SWITCH_SCOPE_KEY) {
            return Ok(Self::Global);
        }
        let account_id = validate_safe_id("account_id", trimmed)?;
        Ok(Self::Account(account_id))
    }

    pub fn from_db_columns(scope_type: &str, scope_key: &str) -> Option<Self> {
        match scope_type {
            "global" if scope_key == GLOBAL_KILL_SWITCH_SCOPE_KEY => Some(Self::Global),
            "account"
                if scope_key != GLOBAL_KILL_SWITCH_SCOPE_KEY && is_valid_safe_id(scope_key) =>
            {
                Some(Self::Account(scope_key.to_string()))
            }
            _ => None,
        }
    }

    pub fn scope_type(&self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Account(_) => "account",
        }
    }

    pub fn scope_key(&self) -> &str {
        match self {
            Self::Global => GLOBAL_KILL_SWITCH_SCOPE_KEY,
            Self::Account(account_id) => account_id.as_str(),
        }
    }

    pub fn account_id(&self) -> Option<&str> {
        match self {
            Self::Global => None,
            Self::Account(account_id) => Some(account_id.as_str()),
        }
    }
}

/// Persistent kill switch state values stored in `kill_switch_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillSwitchState {
    Active,
    Inactive,
}

impl KillSwitchState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
        }
    }

    /// Strict parser: any unrecognized text returns `None` so callers fail closed.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "active" => Some(Self::Active),
            "inactive" => Some(Self::Inactive),
            _ => None,
        }
    }
}

/// Whether a kill switch event was triggered manually or automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillSwitchTriggerSource {
    Manual,
    Automatic,
}

impl KillSwitchTriggerSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Automatic => "automatic",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "manual" => Some(Self::Manual),
            "automatic" => Some(Self::Automatic),
            _ => None,
        }
    }
}

/// Explicit source classification for kill switch status reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillSwitchReadSource {
    EventLog,
    DefaultEmptyDatabase,
    FailClosedUnreadable,
}

/// Append-only row representation from `kill_switch_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillSwitchEventRecord {
    pub event_seq: i64,
    pub scope: KillSwitchScope,
    pub state: KillSwitchState,
    pub trigger_source: KillSwitchTriggerSource,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Result of reading or mutating kill switch state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillSwitchStatusReport {
    pub scope: KillSwitchScope,
    pub active: bool,
    pub effective_active: bool,
    pub global_active: bool,
    pub account_active: Option<bool>,
    pub state_source: KillSwitchReadSource,
    pub fail_closed_reason: Option<String>,
    pub last_event: Option<KillSwitchEventRecord>,
    pub revoked_tokens_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawdown_notice: Option<String>,
}

impl KillSwitchStatusReport {
    pub fn fail_closed(scope: KillSwitchScope, reason: impl Into<String>) -> Self {
        let account_active = scope.account_id().map(|_| true);
        Self {
            scope,
            active: true,
            effective_active: true,
            global_active: true,
            account_active,
            state_source: KillSwitchReadSource::FailClosedUnreadable,
            fail_closed_reason: Some(reason.into()),
            last_event: None,
            revoked_tokens_count: None,
            drawdown_notice: None,
        }
    }
}

/// Trade direction bound into authorization tokens and order requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderDirection {
    Long,
    Short,
}

impl OrderDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Long => "long",
            Self::Short => "short",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "long" => Some(Self::Long),
            "short" => Some(Self::Short),
            _ => None,
        }
    }
}

/// Caller origin attempting to issue or consume an order authorization token.
/// Only `Manual` is allowed in P15-01; every other actor is rejected and logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AuthorizationOrigin {
    #[serde(rename = "MANUAL")]
    Manual,
    #[serde(rename = "bot")]
    Bot,
    #[serde(rename = "worker")]
    Worker,
    #[serde(rename = "ai")]
    Ai,
    #[serde(rename = "mcp")]
    Mcp,
    #[serde(rename = "l2_approval")]
    L2Approval,
}

impl AuthorizationOrigin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Manual => "MANUAL",
            Self::Bot => "bot",
            Self::Worker => "worker",
            Self::Ai => "ai",
            Self::Mcp => "mcp",
            Self::L2Approval => "l2_approval",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "MANUAL" => Some(Self::Manual),
            "bot" => Some(Self::Bot),
            "worker" => Some(Self::Worker),
            "ai" => Some(Self::Ai),
            "mcp" => Some(Self::Mcp),
            "l2_approval" => Some(Self::L2Approval),
            _ => None,
        }
    }
}

/// Structured rejection returned by pure token validation checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRejection {
    pub reason_code: &'static str,
    pub detail: String,
}

impl TokenRejection {
    pub fn new(reason_code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            reason_code,
            detail: detail.into(),
        }
    }

    pub fn to_domain_error(&self) -> DomainError {
        DomainError::ValidationError(format!("{}: {}", self.reason_code, self.detail))
    }
}

/// P15-01 origin gate: only explicit `MANUAL` user actions may mint or consume tokens.
pub fn validate_origin_for_p1501(origin: AuthorizationOrigin) -> Result<(), TokenRejection> {
    if origin == AuthorizationOrigin::Manual {
        Ok(())
    } else {
        Err(TokenRejection::new(
            REASON_FORBIDDEN_ORIGIN,
            format!(
                "origin '{}' is not permitted to issue or consume authorization tokens in P15-01",
                origin.as_str()
            ),
        ))
    }
}

/// Input to issue a single-use authorization token (`FR-RISK-10`, `FR-BOT-29` d).
/// Intentionally has NO `Default` implementation and requires an explicit positive `ttl_seconds`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueAuthorizationTokenRequest {
    pub token_id: String,
    pub request_hash_sha256: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub max_volume: Decimal,
    pub worst_price: Decimal,
    pub stop_loss: Decimal,
    pub origin: AuthorizationOrigin,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub actor: String,
    pub ttl_seconds: i64,
}

impl IssueAuthorizationTokenRequest {
    pub fn validate_non_origin_fields(&self) -> DomainResult<()> {
        validate_safe_id("token_id", &self.token_id)?;
        validate_sha256_hex("request_hash_sha256", &self.request_hash_sha256)?;
        validate_safe_id("account_id", &self.account_id)?;
        validate_non_empty_text("symbol", &self.symbol)?;
        if self.max_volume <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "max_volume must be strictly positive".to_string(),
            ));
        }
        if self.worst_price <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "worst_price must be strictly positive".to_string(),
            ));
        }
        if self.stop_loss <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "stop_loss must be strictly positive".to_string(),
            ));
        }
        validate_sha256_hex("verdict_hash_sha256", &self.verdict_hash_sha256)?;
        validate_sha256_hex("warnings_hash_sha256", &self.warnings_hash_sha256)?;
        validate_non_empty_text("actor", &self.actor)?;
        if self.ttl_seconds <= 0 {
            return Err(DomainError::ValidationError(
                "ttl_seconds must be strictly positive (no hidden default)".to_string(),
            ));
        }
        let _ = Duration::try_seconds(self.ttl_seconds).ok_or_else(|| {
            DomainError::ValidationError("ttl_seconds overflows timestamp duration".to_string())
        })?;
        Ok(())
    }
}

/// Persisted authorization token row loaded from `authorization_tokens`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedAuthorizationToken {
    pub token_id: String,
    pub request_hash_sha256: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub max_volume: Decimal,
    pub worst_price: Decimal,
    pub stop_loss: Decimal,
    pub origin: AuthorizationOrigin,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub actor: String,
    pub issued_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Highest `kill_switch_events.event_seq` present when this token was issued (`0` if empty).
    /// Used as defense-in-depth at consume time to reject pre-activation tokens even if a
    /// `REVOKED` row is absent (`P15-01-A2`).
    pub issued_after_ks_event_seq: i64,
}

/// Request to atomically consume a single-use authorization token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumeAuthorizationTokenRequest {
    pub token_id: String,
    pub consumption_id: String,
    pub request_hash_sha256: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub requested_volume: Decimal,
    pub requested_price: Decimal,
    pub requested_stop_loss: Decimal,
    pub origin: AuthorizationOrigin,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub actor: String,
}

/// Audit event kind stored in `authorization_token_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthorizationTokenEventKind {
    Issued,
    Consumed,
    Revoked,
    IssueRejected,
    ConsumeRejected,
}

impl AuthorizationTokenEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Issued => "ISSUED",
            Self::Consumed => "CONSUMED",
            Self::Revoked => "REVOKED",
            Self::IssueRejected => "ISSUE_REJECTED",
            Self::ConsumeRejected => "CONSUME_REJECTED",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ISSUED" => Some(Self::Issued),
            "CONSUMED" => Some(Self::Consumed),
            "REVOKED" => Some(Self::Revoked),
            "ISSUE_REJECTED" => Some(Self::IssueRejected),
            "CONSUME_REJECTED" => Some(Self::ConsumeRejected),
            _ => None,
        }
    }
}

/// Append-only audit record from `authorization_token_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationTokenEventRecord {
    pub event_seq: i64,
    pub token_id: Option<String>,
    pub account_id: Option<String>,
    pub event_kind: AuthorizationTokenEventKind,
    pub origin_attempted: String,
    pub reason_code: String,
    pub reason_detail: String,
    pub kill_switch_event_seq: Option<i64>,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Committed consumption row from `authorization_token_consumptions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationTokenConsumptionRecord {
    pub token_id: String,
    pub consumption_id: String,
    pub request_hash_sha256: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub requested_volume: Decimal,
    pub requested_price: Decimal,
    pub requested_stop_loss: Decimal,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub actor: String,
    pub consumed_at: DateTime<Utc>,
}

/// Verifies every bound parameter, expiry boundary (`consumed_at < expires_at`),
/// clock rollback (`consumed_at >= issued_at`), and allowed origin.
pub fn verify_token_consumption_bounds(
    token: &IssuedAuthorizationToken,
    req: &ConsumeAuthorizationTokenRequest,
    consumed_at: DateTime<Utc>,
) -> Result<(), TokenRejection> {
    validate_origin_for_p1501(req.origin)?;
    validate_origin_for_p1501(token.origin)?;

    if consumed_at < token.issued_at {
        return Err(TokenRejection::new(
            REASON_CLOCK_ROLLBACK,
            format!(
                "consumption time {} precedes token issued_at {}",
                utc_to_text(&consumed_at),
                utc_to_text(&token.issued_at)
            ),
        ));
    }

    if consumed_at >= token.expires_at {
        return Err(TokenRejection::new(
            REASON_TOKEN_EXPIRED,
            format!(
                "consumption time {} is at or after token expires_at {}",
                utc_to_text(&consumed_at),
                utc_to_text(&token.expires_at)
            ),
        ));
    }

    if req.request_hash_sha256 != token.request_hash_sha256 {
        return Err(TokenRejection::new(
            REASON_REQUEST_HASH_MISMATCH,
            "request_hash_sha256 does not match authorized token",
        ));
    }

    if req.account_id != token.account_id {
        return Err(TokenRejection::new(
            REASON_ACCOUNT_MISMATCH,
            format!(
                "account_id '{}' does not match token account_id '{}'",
                req.account_id, token.account_id
            ),
        ));
    }

    if req.symbol != token.symbol {
        return Err(TokenRejection::new(
            REASON_SYMBOL_MISMATCH,
            format!(
                "symbol '{}' does not match token symbol '{}'",
                req.symbol, token.symbol
            ),
        ));
    }

    if req.direction != token.direction {
        return Err(TokenRejection::new(
            REASON_DIRECTION_MISMATCH,
            format!(
                "direction '{}' does not match token direction '{}'",
                req.direction.as_str(),
                token.direction.as_str()
            ),
        ));
    }

    if req.requested_volume <= Decimal::ZERO || req.requested_volume > token.max_volume {
        return Err(TokenRejection::new(
            REASON_VOLUME_EXCEEDS_BOUND,
            format!(
                "requested_volume {} outside (0, {}]",
                decimal_to_canonical_text(&req.requested_volume),
                decimal_to_canonical_text(&token.max_volume)
            ),
        ));
    }

    let price_ok = req.requested_price > Decimal::ZERO
        && match token.direction {
            OrderDirection::Long => req.requested_price <= token.worst_price,
            OrderDirection::Short => req.requested_price >= token.worst_price,
        };
    if !price_ok {
        return Err(TokenRejection::new(
            REASON_PRICE_WORSE_THAN_BOUND,
            format!(
                "requested_price {} violates {} worst_price {}",
                decimal_to_canonical_text(&req.requested_price),
                token.direction.as_str(),
                decimal_to_canonical_text(&token.worst_price)
            ),
        ));
    }

    if req.requested_stop_loss <= Decimal::ZERO || req.requested_stop_loss != token.stop_loss {
        return Err(TokenRejection::new(
            REASON_STOP_LOSS_MISMATCH,
            format!(
                "requested_stop_loss {} does not match token stop_loss {}",
                decimal_to_canonical_text(&req.requested_stop_loss),
                decimal_to_canonical_text(&token.stop_loss)
            ),
        ));
    }

    if req.verdict_hash_sha256 != token.verdict_hash_sha256 {
        return Err(TokenRejection::new(
            REASON_VERDICT_HASH_MISMATCH,
            "verdict_hash_sha256 does not match authorized token",
        ));
    }

    if req.warnings_hash_sha256 != token.warnings_hash_sha256 {
        return Err(TokenRejection::new(
            REASON_WARNINGS_HASH_MISMATCH,
            "warnings_hash_sha256 does not match authorized token",
        ));
    }

    Ok(())
}

/// Move-only proof that a single-use authorization token was verified
/// and atomically consumed in SQLite storage (`FR-RISK-10`, `FR-BOT-29` d).
///
/// All fields are private and `Clone`/`Copy`/`Default`/`Deserialize` are deliberately
/// NOT implemented.
///
/// **Important Cargo feature-unification limitation (`P15-01-A1`):**
/// The `seal_after_storage_commit` constructor is gated behind the internal feature
/// `storage-mint`, enabled only by `aiges-storage`. Because Cargo unifies features across
/// all crates linked into a single binary, any crate in a workspace binary that also links
/// `aiges-storage` (such as `aiges-worker`) can call `seal_after_storage_commit` in memory
/// without touching SQLite. Therefore, `OrderAuthorizationProof` is **NOT** the primary
/// security boundary by itself; primary enforcement lives in SQLite (`P15-01-A4`):
/// 1. `PROPOSED -> AUTHORIZED` requires a committed `authorization_token_consumptions` row
///    whose bound fields match `order_requests`, enforced inside the same transaction.
/// 2. Partial unique index + trigger restrict each consumed token to at most one order.
/// 3. The test-only source-code boundary guard in `apps/worker/tests/` forbids calling
///    `seal_after_storage_commit` or enabling `storage-mint` outside `aiges-storage`
///    (moved out of production `crates/domain` per `P15-01-A7`).
///
/// Direct construction must fail to compile:
/// ```compile_fail
/// use aiges_domain::OrderAuthorizationProof;
/// use aiges_domain::{AuthorizationOrigin, OrderDirection};
/// use chrono::Utc;
/// use rust_decimal_macros::dec;
///
/// let now = Utc::now();
/// let _forged = OrderAuthorizationProof {
///     token_id: "tok-1".into(),
///     consumption_id: "c-1".into(),
///     request_hash_sha256: "0".repeat(64),
///     account_id: "acc-1".into(),
///     symbol: "EURUSD".into(),
///     direction: OrderDirection::Long,
///     requested_volume: dec!(0.1),
///     max_volume: dec!(0.1),
///     requested_price: dec!(1.1),
///     worst_price: dec!(1.1),
///     requested_stop_loss: dec!(1.0),
///     stop_loss: dec!(1.0),
///     origin: AuthorizationOrigin::Manual,
///     verdict_hash_sha256: "0".repeat(64),
///     warnings_hash_sha256: "0".repeat(64),
///     issued_at: now,
///     expires_at: now,
///     consumed_at: now,
///     proof_digest_sha256: [0u8; 32],
/// };
/// ```
///
/// Duplicating a proof with `.clone()` must fail to compile:
/// ```compile_fail
/// use aiges_domain::OrderAuthorizationProof;
///
/// fn duplicate(p: &OrderAuthorizationProof) -> OrderAuthorizationProof {
///     p.clone()
/// }
/// ```
#[cfg_attr(
    not(feature = "storage-mint"),
    doc = r#"
Minting without the internal `storage-mint` feature must fail to compile:
```compile_fail
use aiges_domain::{
    AuthorizationOrigin, ConsumeAuthorizationTokenRequest, IssuedAuthorizationToken,
    OrderAuthorizationProof, OrderDirection,
};
use chrono::{Duration, Utc};
use rust_decimal_macros::dec;

let now = Utc::now();
let h = "0".repeat(64);
let token = IssuedAuthorizationToken {
    token_id: "tok-1".into(),
    request_hash_sha256: h.clone(),
    account_id: "acc-1".into(),
    symbol: "EURUSD".into(),
    direction: OrderDirection::Long,
    max_volume: dec!(0.1),
    worst_price: dec!(1.1),
    stop_loss: dec!(1.0),
    origin: AuthorizationOrigin::Manual,
    verdict_hash_sha256: h.clone(),
    warnings_hash_sha256: h.clone(),
    actor: "owner".into(),
    issued_at: now,
    expires_at: now + Duration::seconds(60),
    issued_after_ks_event_seq: 0,
};
let req = ConsumeAuthorizationTokenRequest {
    token_id: "tok-1".into(),
    consumption_id: "c-1".into(),
    request_hash_sha256: h.clone(),
    account_id: "acc-1".into(),
    symbol: "EURUSD".into(),
    direction: OrderDirection::Long,
    requested_volume: dec!(0.1),
    requested_price: dec!(1.1),
    requested_stop_loss: dec!(1.0),
    origin: AuthorizationOrigin::Manual,
    verdict_hash_sha256: h.clone(),
    warnings_hash_sha256: h,
    actor: "owner".into(),
};
let _ = OrderAuthorizationProof::seal_after_storage_commit(&token, &req, now);
```
"#
)]
#[derive(Debug, PartialEq, Eq)]
pub struct OrderAuthorizationProof {
    token_id: String,
    consumption_id: String,
    request_hash_sha256: String,
    account_id: String,
    symbol: String,
    direction: OrderDirection,
    requested_volume: Decimal,
    max_volume: Decimal,
    requested_price: Decimal,
    worst_price: Decimal,
    requested_stop_loss: Decimal,
    stop_loss: Decimal,
    origin: AuthorizationOrigin,
    verdict_hash_sha256: String,
    warnings_hash_sha256: String,
    issued_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    consumed_at: DateTime<Utc>,
    proof_digest_sha256: [u8; 32],
}

impl OrderAuthorizationProof {
    #[cfg(any(feature = "storage-mint", feature = "test-support"))]
    fn build_sealed(
        token: &IssuedAuthorizationToken,
        req: &ConsumeAuthorizationTokenRequest,
        consumed_at: DateTime<Utc>,
    ) -> DomainResult<Self> {
        verify_token_consumption_bounds(token, req, consumed_at)
            .map_err(|r| r.to_domain_error())?;

        let mut hasher = Sha256::new();
        hasher.update(b"aiges-order-authorization-proof-v1\0");
        for part in [
            token.token_id.as_str(),
            req.consumption_id.as_str(),
            token.request_hash_sha256.as_str(),
            token.account_id.as_str(),
            token.symbol.as_str(),
            token.direction.as_str(),
            token.origin.as_str(),
            token.verdict_hash_sha256.as_str(),
            token.warnings_hash_sha256.as_str(),
        ] {
            hasher.update(part.as_bytes());
            hasher.update(b"|");
        }
        for dec_val in [
            req.requested_volume,
            token.max_volume,
            req.requested_price,
            token.worst_price,
            req.requested_stop_loss,
            token.stop_loss,
        ] {
            hasher.update(decimal_to_canonical_text(&dec_val).as_bytes());
            hasher.update(b"|");
        }
        for ts in [token.issued_at, token.expires_at, consumed_at] {
            hasher.update(utc_to_text(&ts).as_bytes());
            hasher.update(b"|");
        }
        let digest = hasher.finalize();
        let mut proof_digest_sha256 = [0u8; 32];
        proof_digest_sha256.copy_from_slice(&digest);

        Ok(Self {
            token_id: token.token_id.clone(),
            consumption_id: req.consumption_id.clone(),
            request_hash_sha256: token.request_hash_sha256.clone(),
            account_id: token.account_id.clone(),
            symbol: token.symbol.clone(),
            direction: token.direction,
            requested_volume: req.requested_volume,
            max_volume: token.max_volume,
            requested_price: req.requested_price,
            worst_price: token.worst_price,
            requested_stop_loss: req.requested_stop_loss,
            stop_loss: token.stop_loss,
            origin: token.origin,
            verdict_hash_sha256: token.verdict_hash_sha256.clone(),
            warnings_hash_sha256: token.warnings_hash_sha256.clone(),
            issued_at: token.issued_at,
            expires_at: token.expires_at,
            consumed_at,
            proof_digest_sha256,
        })
    }

    /// Internal constructor enabled ONLY by `aiges-storage` (`storage-mint` feature)
    /// and called exclusively after the `authorization_token_consumptions` row has
    /// been durably committed in SQLite.
    #[cfg(feature = "storage-mint")]
    pub fn seal_after_storage_commit(
        token: &IssuedAuthorizationToken,
        req: &ConsumeAuthorizationTokenRequest,
        consumed_at: DateTime<Utc>,
    ) -> DomainResult<Self> {
        Self::build_sealed(token, req, consumed_at)
    }

    /// Test-only constructor enabled solely under the non-default `test-support` feature
    /// (used in `crates/execution` unit tests and `exness_demo_order_probe` example).
    #[cfg(feature = "test-support")]
    pub fn mint_for_test(
        token: &IssuedAuthorizationToken,
        req: &ConsumeAuthorizationTokenRequest,
        consumed_at: DateTime<Utc>,
    ) -> DomainResult<Self> {
        Self::build_sealed(token, req, consumed_at)
    }

    pub fn token_id(&self) -> &str {
        &self.token_id
    }

    pub fn consumption_id(&self) -> &str {
        &self.consumption_id
    }

    pub fn request_hash_sha256(&self) -> &str {
        &self.request_hash_sha256
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    pub fn direction(&self) -> OrderDirection {
        self.direction
    }

    pub fn requested_volume(&self) -> Decimal {
        self.requested_volume
    }

    pub fn max_volume(&self) -> Decimal {
        self.max_volume
    }

    pub fn requested_price(&self) -> Decimal {
        self.requested_price
    }

    pub fn worst_price(&self) -> Decimal {
        self.worst_price
    }

    pub fn requested_stop_loss(&self) -> Decimal {
        self.requested_stop_loss
    }

    pub fn stop_loss(&self) -> Decimal {
        self.stop_loss
    }

    pub fn origin(&self) -> AuthorizationOrigin {
        self.origin
    }

    pub fn verdict_hash_sha256(&self) -> &str {
        &self.verdict_hash_sha256
    }

    pub fn warnings_hash_sha256(&self) -> &str {
        &self.warnings_hash_sha256
    }

    pub fn issued_at(&self) -> DateTime<Utc> {
        self.issued_at
    }

    pub fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }

    pub fn consumed_at(&self) -> DateTime<Utc> {
        self.consumed_at
    }

    pub fn proof_digest_hex(&self) -> String {
        hex::encode(self.proof_digest_sha256)
    }
}

/// Order lifecycle states per ARCHITECTURE Bab 12.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderLifecycleState {
    Proposed,
    Authorized,
    Submitted,
    Acknowledged,
    PartiallyFilled,
    Filled,
    Rejected,
    Unknown,
    CancelRequested,
    Cancelled,
}

impl OrderLifecycleState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proposed => "PROPOSED",
            Self::Authorized => "AUTHORIZED",
            Self::Submitted => "SUBMITTED",
            Self::Acknowledged => "ACKNOWLEDGED",
            Self::PartiallyFilled => "PARTIALLY_FILLED",
            Self::Filled => "FILLED",
            Self::Rejected => "REJECTED",
            Self::Unknown => "UNKNOWN",
            Self::CancelRequested => "CANCEL_REQUESTED",
            Self::Cancelled => "CANCELLED",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "PROPOSED" => Some(Self::Proposed),
            "AUTHORIZED" => Some(Self::Authorized),
            "SUBMITTED" => Some(Self::Submitted),
            "ACKNOWLEDGED" => Some(Self::Acknowledged),
            "PARTIALLY_FILLED" => Some(Self::PartiallyFilled),
            "FILLED" => Some(Self::Filled),
            "REJECTED" => Some(Self::Rejected),
            "UNKNOWN" => Some(Self::Unknown),
            "CANCEL_REQUESTED" => Some(Self::CancelRequested),
            "CANCELLED" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Filled | Self::Rejected | Self::Cancelled)
    }
}

/// Event kind recorded in append-only `order_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderEventKind {
    Created,
    Transition,
    Reconciliation,
}

impl OrderEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Transition => "TRANSITION",
            Self::Reconciliation => "RECONCILIATION",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "CREATED" => Some(Self::Created),
            "TRANSITION" => Some(Self::Transition),
            "RECONCILIATION" => Some(Self::Reconciliation),
            _ => None,
        }
    }
}

/// Request to create an immutable `order_requests` record and initial `PROPOSED` event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOrderRequest {
    pub order_id: String,
    pub request_hash_sha256: String,
    pub account_id: String,
    pub symbol: String,
    pub direction: OrderDirection,
    pub requested_volume: Decimal,
    pub worst_price: Decimal,
    pub stop_loss: Decimal,
    pub origin: AuthorizationOrigin,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub actor: String,
}

impl NewOrderRequest {
    pub fn validate(&self) -> DomainResult<()> {
        validate_origin_for_p1501(self.origin).map_err(|r| r.to_domain_error())?;
        validate_safe_id("order_id", &self.order_id)?;
        validate_sha256_hex("request_hash_sha256", &self.request_hash_sha256)?;
        validate_safe_id("account_id", &self.account_id)?;
        validate_non_empty_text("symbol", &self.symbol)?;
        if self.requested_volume <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "requested_volume must be strictly positive".to_string(),
            ));
        }
        if self.worst_price <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "worst_price must be strictly positive".to_string(),
            ));
        }
        if self.stop_loss <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "stop_loss must be strictly positive".to_string(),
            ));
        }
        validate_sha256_hex("verdict_hash_sha256", &self.verdict_hash_sha256)?;
        validate_sha256_hex("warnings_hash_sha256", &self.warnings_hash_sha256)?;
        validate_non_empty_text("actor", &self.actor)?;
        Ok(())
    }
}

/// Append-only event record from `order_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderEventRecord {
    pub event_seq: i64,
    pub order_id: String,
    pub from_state: Option<OrderLifecycleState>,
    pub to_state: OrderLifecycleState,
    pub event_kind: OrderEventKind,
    pub token_id: Option<String>,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Enforces the ARCHITECTURE Bab 12.4 order state machine.
/// `UNKNOWN` may only exit via `OrderEventKind::Reconciliation`.
pub fn validate_order_transition(
    from: Option<OrderLifecycleState>,
    to: OrderLifecycleState,
    kind: OrderEventKind,
    has_token_id: bool,
) -> DomainResult<()> {
    use OrderLifecycleState as S;

    match kind {
        OrderEventKind::Created => {
            if from.is_none() && to == S::Proposed {
                Ok(())
            } else {
                Err(DomainError::ValidationError(format!(
                    "invalid CREATED event: from={from:?}, to={}",
                    to.as_str()
                )))
            }
        }
        OrderEventKind::Transition => {
            let current = from.ok_or_else(|| {
                DomainError::ValidationError(
                    "TRANSITION event requires an existing order state".to_string(),
                )
            })?;
            if current.is_terminal() {
                return Err(DomainError::ValidationError(format!(
                    "illegal transition from terminal state {} to {}",
                    current.as_str(),
                    to.as_str()
                )));
            }
            if current == S::Unknown {
                return Err(DomainError::ValidationError(format!(
                    "illegal transition out of UNKNOWN to {} via TRANSITION; RECONCILIATION required",
                    to.as_str()
                )));
            }
            let allowed = match (current, to) {
                (S::Proposed, S::Authorized) => {
                    if !has_token_id {
                        return Err(DomainError::ValidationError(
                            "PROPOSED -> AUTHORIZED transition requires token_id".to_string(),
                        ));
                    }
                    true
                }
                (S::Proposed, S::Rejected | S::CancelRequested | S::Unknown) => true,
                (S::Authorized, S::Submitted | S::Rejected | S::CancelRequested | S::Unknown) => {
                    true
                }
                (
                    S::Submitted,
                    S::Acknowledged
                    | S::PartiallyFilled
                    | S::Filled
                    | S::Rejected
                    | S::CancelRequested
                    | S::Unknown,
                ) => true,
                (
                    S::Acknowledged,
                    S::PartiallyFilled | S::Filled | S::Rejected | S::CancelRequested | S::Unknown,
                ) => true,
                (
                    S::PartiallyFilled,
                    S::PartiallyFilled | S::Filled | S::CancelRequested | S::Unknown,
                ) => true,
                (
                    S::CancelRequested,
                    S::Cancelled | S::PartiallyFilled | S::Filled | S::Unknown,
                ) => true,
                _ => false,
            };
            if allowed {
                Ok(())
            } else {
                Err(DomainError::ValidationError(format!(
                    "illegal order transition {} -> {}",
                    current.as_str(),
                    to.as_str()
                )))
            }
        }
        OrderEventKind::Reconciliation => {
            if from != Some(S::Unknown) {
                return Err(DomainError::ValidationError(format!(
                    "RECONCILIATION event is only allowed from UNKNOWN, got {from:?}"
                )));
            }
            let allowed = matches!(
                to,
                S::Acknowledged
                    | S::PartiallyFilled
                    | S::Filled
                    | S::Rejected
                    | S::CancelRequested
                    | S::Cancelled
            );
            if allowed {
                Ok(())
            } else {
                Err(DomainError::ValidationError(format!(
                    "illegal RECONCILIATION target state from UNKNOWN: {}",
                    to.as_str()
                )))
            }
        }
    }
}

/// Verifies that an `order_requests` record matches both the issued token and its
/// committed `authorization_token_consumptions` row across all 9 bound fields (`P15-01-A4`).
pub fn verify_order_matches_consumption(
    order: &NewOrderRequest,
    token: &IssuedAuthorizationToken,
    consumption: &AuthorizationTokenConsumptionRecord,
) -> Result<(), TokenRejection> {
    if order.request_hash_sha256 != consumption.request_hash_sha256
        || order.request_hash_sha256 != token.request_hash_sha256
    {
        return Err(TokenRejection::new(
            REASON_REQUEST_HASH_MISMATCH,
            "order request_hash_sha256 does not match consumed token",
        ));
    }
    if order.account_id != consumption.account_id || order.account_id != token.account_id {
        return Err(TokenRejection::new(
            REASON_ACCOUNT_MISMATCH,
            format!(
                "order account_id '{}' does not match consumed token account_id '{}'",
                order.account_id, consumption.account_id
            ),
        ));
    }
    if order.symbol != consumption.symbol || order.symbol != token.symbol {
        return Err(TokenRejection::new(
            REASON_SYMBOL_MISMATCH,
            format!(
                "order symbol '{}' does not match consumed token symbol '{}'",
                order.symbol, consumption.symbol
            ),
        ));
    }
    if order.direction != consumption.direction || order.direction != token.direction {
        return Err(TokenRejection::new(
            REASON_DIRECTION_MISMATCH,
            format!(
                "order direction '{}' does not match consumed token direction '{}'",
                order.direction.as_str(),
                consumption.direction.as_str()
            ),
        ));
    }
    if order.requested_volume <= Decimal::ZERO
        || order.requested_volume != consumption.requested_volume
        || order.requested_volume > token.max_volume
    {
        return Err(TokenRejection::new(
            REASON_VOLUME_EXCEEDS_BOUND,
            format!(
                "order requested_volume {} does not match consumed volume {} (max {})",
                decimal_to_canonical_text(&order.requested_volume),
                decimal_to_canonical_text(&consumption.requested_volume),
                decimal_to_canonical_text(&token.max_volume)
            ),
        ));
    }
    let price_ok = order.worst_price > Decimal::ZERO
        && order.worst_price == token.worst_price
        && match order.direction {
            OrderDirection::Long => consumption.requested_price <= order.worst_price,
            OrderDirection::Short => consumption.requested_price >= order.worst_price,
        };
    if !price_ok {
        return Err(TokenRejection::new(
            REASON_PRICE_WORSE_THAN_BOUND,
            format!(
                "order worst_price {} does not match consumed price {} / token worst_price {}",
                decimal_to_canonical_text(&order.worst_price),
                decimal_to_canonical_text(&consumption.requested_price),
                decimal_to_canonical_text(&token.worst_price)
            ),
        ));
    }
    if order.stop_loss <= Decimal::ZERO
        || order.stop_loss != consumption.requested_stop_loss
        || order.stop_loss != token.stop_loss
    {
        return Err(TokenRejection::new(
            REASON_STOP_LOSS_MISMATCH,
            format!(
                "order stop_loss {} does not match consumed stop_loss {}",
                decimal_to_canonical_text(&order.stop_loss),
                decimal_to_canonical_text(&consumption.requested_stop_loss)
            ),
        ));
    }
    if order.verdict_hash_sha256 != consumption.verdict_hash_sha256
        || order.verdict_hash_sha256 != token.verdict_hash_sha256
    {
        return Err(TokenRejection::new(
            REASON_VERDICT_HASH_MISMATCH,
            "order verdict_hash_sha256 does not match consumed token",
        ));
    }
    if order.warnings_hash_sha256 != consumption.warnings_hash_sha256
        || order.warnings_hash_sha256 != token.warnings_hash_sha256
    {
        return Err(TokenRejection::new(
            REASON_WARNINGS_HASH_MISMATCH,
            "order warnings_hash_sha256 does not match consumed token",
        ));
    }
    Ok(())
}

/// Derives a deterministic, provider-safe idempotency key from an `order_id`
/// (`5..=128` chars from `[A-Za-z0-9._-~]`, `P21-02`).
pub fn derive_order_idempotency_key(order_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"aiges-order-idem-v1\0");
    hasher.update(order_id.as_bytes());
    let hex_digest = hex::encode(hasher.finalize());
    format!("aiges-ord-{}", &hex_digest[..32])
}

/// Derives a deterministic, provider-safe idempotency key from a `close_id` (`P21-02`).
pub fn derive_close_idempotency_key(close_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"aiges-close-idem-v1\0");
    hasher.update(close_id.as_bytes());
    let hex_digest = hex::encode(hasher.finalize());
    format!("aiges-cls-{}", &hex_digest[..32])
}

/// Protection status recorded after verifying a filled position against a broker snapshot (`FR-RISK-21`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProtectionStatus {
    Protected,
    Unprotected,
    Unknown,
    NotApplicable,
}

impl ProtectionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Protected => "PROTECTED",
            Self::Unprotected => "UNPROTECTED",
            Self::Unknown => "UNKNOWN",
            Self::NotApplicable => "NOT_APPLICABLE",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "PROTECTED" => Some(Self::Protected),
            "UNPROTECTED" => Some(Self::Unprotected),
            "UNKNOWN" => Some(Self::Unknown),
            "NOT_APPLICABLE" => Some(Self::NotApplicable),
            _ => None,
        }
    }
}

/// Event kind stored in append-only `order_broker_updates` (`P21-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderBrokerUpdateKind {
    OperationAccepted,
    OperationStatus,
    SnapshotVerified,
    ProtectionAlarm,
    ReconcileNote,
}

impl OrderBrokerUpdateKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OperationAccepted => "OPERATION_ACCEPTED",
            Self::OperationStatus => "OPERATION_STATUS",
            Self::SnapshotVerified => "SNAPSHOT_VERIFIED",
            Self::ProtectionAlarm => "PROTECTION_ALARM",
            Self::ReconcileNote => "RECONCILE_NOTE",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "OPERATION_ACCEPTED" => Some(Self::OperationAccepted),
            "OPERATION_STATUS" => Some(Self::OperationStatus),
            "SNAPSHOT_VERIFIED" => Some(Self::SnapshotVerified),
            "PROTECTION_ALARM" => Some(Self::ProtectionAlarm),
            "RECONCILE_NOTE" => Some(Self::ReconcileNote),
            _ => None,
        }
    }
}

/// Durable pre-send submission record stored in `order_submissions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderSubmissionRecord {
    pub order_id: String,
    pub account_id: String,
    pub token_id: String,
    pub idempotency_key: String,
    pub baseline_position_ids: Vec<String>,
    pub submitted_at: DateTime<Utc>,
}

/// Durable broker update / protection alarm record stored in `order_broker_updates`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderBrokerUpdateRecord {
    pub update_seq: i64,
    pub order_id: String,
    pub update_kind: OrderBrokerUpdateKind,
    pub operation_id: Option<String>,
    pub client_request_id: Option<String>,
    pub broker_position_id: Option<String>,
    pub broker_order_id: Option<String>,
    pub protection_status: ProtectionStatus,
    pub alarm_code: Option<String>,
    pub kill_switch_event_seq: Option<i64>,
    pub detail: String,
    pub recorded_at: DateTime<Utc>,
}

/// Lifecycle state for explicit position closing requests (`FR-BOT-29` c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PositionCloseState {
    Submitted,
    Acknowledged,
    Closed,
    Rejected,
    Unknown,
}

impl PositionCloseState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Submitted => "SUBMITTED",
            Self::Acknowledged => "ACKNOWLEDGED",
            Self::Closed => "CLOSED",
            Self::Rejected => "REJECTED",
            Self::Unknown => "UNKNOWN",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "SUBMITTED" => Some(Self::Submitted),
            "ACKNOWLEDGED" => Some(Self::Acknowledged),
            "CLOSED" => Some(Self::Closed),
            "REJECTED" => Some(Self::Rejected),
            "UNKNOWN" => Some(Self::Unknown),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Closed | Self::Rejected)
    }
}

/// Immutable request to close an open broker position (`FR-BOT-29` c).
/// Intentionally does not require an authorization token or inactive kill switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionCloseRequest {
    pub close_id: String,
    pub account_id: String,
    pub broker_position_id: String,
    pub requested_volume: Option<Decimal>,
    pub actor: String,
}

impl PositionCloseRequest {
    pub fn validate(&self) -> DomainResult<()> {
        validate_safe_id("close_id", &self.close_id)?;
        validate_safe_id("account_id", &self.account_id)?;
        validate_non_empty_text("broker_position_id", &self.broker_position_id)?;
        if let Some(vol) = self.requested_volume {
            if vol <= Decimal::ZERO {
                return Err(DomainError::ValidationError(
                    "requested_volume must be strictly positive when specified".to_string(),
                ));
            }
        }
        validate_non_empty_text("actor", &self.actor)?;
        Ok(())
    }
}

/// Append-only event row from `position_close_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionCloseEventRecord {
    pub event_seq: i64,
    pub close_id: String,
    pub from_state: Option<PositionCloseState>,
    pub to_state: PositionCloseState,
    pub event_kind: OrderEventKind,
    pub operation_id: Option<String>,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Persisted row from `position_close_requests` including pre-send baseline volume (`P21-02-A2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionCloseRecord {
    pub close_id: String,
    pub account_id: String,
    pub broker_position_id: String,
    pub requested_volume: Option<Decimal>,
    pub baseline_position_volume: Decimal,
    pub idempotency_key: String,
    pub actor: String,
    pub created_at: DateTime<Utc>,
}

/// Explicit human resolution choice for an `UNKNOWN` open order (`P21-02-A4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserUnknownOrderChoice {
    Filled { broker_position_id: String },
    NotFilled,
}

/// Explicit human resolution choice for an `UNKNOWN` position close (`P21-02-A4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserUnknownCloseChoice {
    Closed,
    NotClosed,
}

/// Validated request for a human operator to resolve an `UNKNOWN` open order (`P21-02-A4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveUnknownOrderByUserRequest {
    pub order_id: String,
    pub choice: UserUnknownOrderChoice,
    pub reason_detail: String,
    pub actor: String,
    pub actor_origin: AuthorizationOrigin,
    pub snapshot_observed_at: DateTime<Utc>,
    pub min_elapsed_since_submit_secs: i64,
}

/// Validated request for a human operator to resolve an `UNKNOWN` close request (`P21-02-A4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveUnknownCloseByUserRequest {
    pub close_id: String,
    pub choice: UserUnknownCloseChoice,
    pub reason_detail: String,
    pub actor: String,
    pub actor_origin: AuthorizationOrigin,
    pub snapshot_observed_at: DateTime<Utc>,
    pub min_elapsed_since_submit_secs: i64,
}

/// Ensures only a human operator (`MANUAL` origin and non-automated actor label) may resolve
/// an `UNKNOWN` order or position close (`P21-02-A4`).
pub fn validate_human_resolution_actor(
    origin: AuthorizationOrigin,
    actor: &str,
) -> DomainResult<String> {
    if origin != AuthorizationOrigin::Manual {
        return Err(DomainError::ValidationError(format!(
            "{REASON_FORBIDDEN_ORIGIN}: origin '{}' cannot resolve UNKNOWN orders or closes",
            origin.as_str()
        )));
    }
    let trimmed = validate_non_empty_text("actor", actor)?;
    let lower = trimmed.to_ascii_lowercase();
    for banned in ["bot", "worker", "ai", "mcp"] {
        if lower == banned
            || lower.starts_with(&format!("{banned}:"))
            || lower.starts_with(&format!("{banned}-"))
            || lower.starts_with(&format!("{banned}_"))
            || lower.starts_with(&format!("{banned}/"))
        {
            return Err(DomainError::ValidationError(format!(
                "{REASON_FORBIDDEN_ORIGIN}: automated actor '{trimmed}' cannot resolve UNKNOWN orders or closes"
            )));
        }
    }
    Ok(trimmed)
}

// ---------------------------------------------------------------------------
// P15-02: startup fail-closed lock, periodic reconciliation, and drawdown
// ---------------------------------------------------------------------------

/// Recorded engine process run (`FR-BOT-09`, `P15-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineRunRecord {
    pub run_seq: i64,
    pub run_id: String,
    pub pid: u32,
    pub actor: String,
    pub started_at: DateTime<Utc>,
}

/// Action recorded in append-only `entry_activation_events` (`FR-BOT-09`, `P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryActivationAction {
    Activated,
    Deactivated,
    ActivateRejected,
    DeactivateRejected,
}

impl EntryActivationAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Activated => "ACTIVATED",
            Self::Deactivated => "DEACTIVATED",
            Self::ActivateRejected => "ACTIVATE_REJECTED",
            Self::DeactivateRejected => "DEACTIVATE_REJECTED",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ACTIVATED" => Some(Self::Activated),
            "DEACTIVATED" => Some(Self::Deactivated),
            "ACTIVATE_REJECTED" => Some(Self::ActivateRejected),
            "DEACTIVATE_REJECTED" => Some(Self::DeactivateRejected),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryActivationEventRecord {
    pub event_seq: i64,
    pub account_id: String,
    pub engine_run_id: Option<String>,
    pub action: EntryActivationAction,
    pub origin: String,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Outcome status of one periodic reconciliation cycle (`FR-RISK-14`, `P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReconciliationStatus {
    Clean,
    Mismatch,
    Failed,
}

impl ReconciliationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clean => "CLEAN",
            Self::Mismatch => "MISMATCH",
            Self::Failed => "FAILED",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "CLEAN" => Some(Self::Clean),
            "MISMATCH" => Some(Self::Mismatch),
            "FAILED" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// Severity of a finding within a reconciliation run (`P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FindingSeverity {
    Info,
    Mismatch,
    Critical,
}

impl FindingSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Mismatch => "MISMATCH",
            Self::Critical => "CRITICAL",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "INFO" => Some(Self::Info),
            "MISMATCH" => Some(Self::Mismatch),
            "CRITICAL" => Some(Self::Critical),
            _ => None,
        }
    }

    pub fn blocks_entry(&self) -> bool {
        matches!(self, Self::Mismatch | Self::Critical)
    }
}

/// Category of reconciliation finding (`FR-RISK-14`, `P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReconciliationFindingKind {
    UnknownBrokerPosition,
    LocalPositionMissingOnce,
    LocalPositionClosedAtBroker,
    VolumeOrSlMismatch,
    UnprotectedAigesPosition,
    UnknownOrderUnresolved,
    OrderInFlight,
    CloseInFlight,
    BrokerReadFailed,
    DrawdownLimitsNotConfigured,
}

impl ReconciliationFindingKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UnknownBrokerPosition => "UNKNOWN_BROKER_POSITION",
            Self::LocalPositionMissingOnce => "LOCAL_POSITION_MISSING_ONCE",
            Self::LocalPositionClosedAtBroker => "LOCAL_POSITION_CLOSED_AT_BROKER",
            Self::VolumeOrSlMismatch => "VOLUME_OR_SL_MISMATCH",
            Self::UnprotectedAigesPosition => "UNPROTECTED_AIGES_POSITION",
            Self::UnknownOrderUnresolved => "UNKNOWN_ORDER_UNRESOLVED",
            Self::OrderInFlight => "ORDER_IN_FLIGHT",
            Self::CloseInFlight => "CLOSE_IN_FLIGHT",
            Self::BrokerReadFailed => "BROKER_READ_FAILED",
            Self::DrawdownLimitsNotConfigured => "DRAWDOWN_LIMITS_NOT_CONFIGURED",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "UNKNOWN_BROKER_POSITION" => Some(Self::UnknownBrokerPosition),
            "LOCAL_POSITION_MISSING_ONCE" => Some(Self::LocalPositionMissingOnce),
            "LOCAL_POSITION_CLOSED_AT_BROKER" => Some(Self::LocalPositionClosedAtBroker),
            "VOLUME_OR_SL_MISMATCH" => Some(Self::VolumeOrSlMismatch),
            "UNPROTECTED_AIGES_POSITION" => Some(Self::UnprotectedAigesPosition),
            "UNKNOWN_ORDER_UNRESOLVED" => Some(Self::UnknownOrderUnresolved),
            "ORDER_IN_FLIGHT" => Some(Self::OrderInFlight),
            "CLOSE_IN_FLIGHT" => Some(Self::CloseInFlight),
            "BROKER_READ_FAILED" => Some(Self::BrokerReadFailed),
            "DRAWDOWN_LIMITS_NOT_CONFIGURED" => Some(Self::DrawdownLimitsNotConfigured),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationRunRecord {
    pub reconcile_seq: i64,
    pub reconcile_id: String,
    pub account_id: String,
    pub engine_run_id: String,
    pub status: ReconciliationStatus,
    pub drawdown_limits_configured: bool,
    pub findings_count: usize,
    pub broker_positions_count: usize,
    pub summary: String,
    pub observed_at: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationFindingRecord {
    pub finding_seq: i64,
    pub reconcile_id: String,
    pub account_id: String,
    pub finding_kind: ReconciliationFindingKind,
    pub broker_position_id: Option<String>,
    pub order_id: Option<String>,
    pub severity: FindingSeverity,
    pub detail: String,
    pub recorded_at: DateTime<Utc>,
}

/// Kind of event in `position_reconciliation_events` (`P15-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PositionReconciliationEventKind {
    AckExternal,
    AckDivergence,
    AckRejected,
    ClosedAtBroker,
}

impl PositionReconciliationEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AckExternal => "ACK_EXTERNAL",
            Self::AckDivergence => "ACK_DIVERGENCE",
            Self::AckRejected => "ACK_REJECTED",
            Self::ClosedAtBroker => "CLOSED_AT_BROKER",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ACK_EXTERNAL" => Some(Self::AckExternal),
            "ACK_DIVERGENCE" => Some(Self::AckDivergence),
            "ACK_REJECTED" => Some(Self::AckRejected),
            "CLOSED_AT_BROKER" => Some(Self::ClosedAtBroker),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionReconciliationEventRecord {
    pub event_seq: i64,
    pub account_id: String,
    pub broker_position_id: String,
    pub event_kind: PositionReconciliationEventKind,
    pub direction: Option<OrderDirection>,
    pub volume: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub reconcile_id: Option<String>,
    pub origin: String,
    pub reason_code: String,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Mandatory runtime drawdown limits (`FR-RISK-18`, `OD-03`, `P15-02`).
///
/// Intentionally does **not** implement `Default`: production callers must supply explicit
/// owner-approved limits via config. Missing limits block entries fail-closed with
/// `REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED`.
///
/// Each value is a fraction in `(0, 1]` (for example `0.03` = 3% drawdown).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawdownLimits {
    pub max_daily_drawdown_pct: Decimal,
    pub max_weekly_drawdown_pct: Decimal,
    pub max_peak_drawdown_pct: Decimal,
}

impl DrawdownLimits {
    pub fn validate(&self) -> DomainResult<()> {
        for (name, val) in [
            ("max_daily_drawdown_pct", self.max_daily_drawdown_pct),
            ("max_weekly_drawdown_pct", self.max_weekly_drawdown_pct),
            ("max_peak_drawdown_pct", self.max_peak_drawdown_pct),
        ] {
            if val <= Decimal::ZERO || val > Decimal::ONE {
                return Err(DomainError::ValidationError(format!(
                    "{name} must be strictly > 0 and <= 1 (got {val})"
                )));
            }
        }
        Ok(())
    }

    pub fn from_toml_str(raw: &str) -> DomainResult<Self> {
        let parsed: Self = toml::from_str(raw).map_err(|e| {
            DomainError::ValidationError(format!("invalid drawdown config TOML: {e}"))
        })?;
        parsed.validate()?;
        Ok(parsed)
    }
}

/// Three mandatory drawdown horizons (`FR-RISK-18`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawdownHorizon {
    Daily,
    Weekly,
    Peak,
}

impl DrawdownHorizon {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Peak => "peak",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawdownEvaluation {
    pub horizon: DrawdownHorizon,
    pub reference_equity: Decimal,
    pub current_equity: Decimal,
    pub drawdown_amount: Decimal,
    pub limit_pct: Decimal,
    pub limit_amount: Decimal,
    pub breached: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquityObservationRecord {
    pub obs_seq: i64,
    pub account_id: String,
    pub reconcile_id: Option<String>,
    pub equity: Decimal,
    pub balance: Decimal,
    pub used_margin: Decimal,
    pub observed_at: DateTime<Utc>,
    pub trading_day: String,
    pub trading_week: String,
    pub recorded_at: DateTime<Utc>,
}

/// Dispatch ownership kind stored in `dispatch_leases` (`P15-02-A1`/`A2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DispatchKind {
    Order,
    Close,
}

impl DispatchKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Order => "ORDER",
            Self::Close => "CLOSE",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ORDER" => Some(Self::Order),
            "CLOSE" => Some(Self::Close),
            _ => None,
        }
    }
}

/// Append-only lease record binding an active order/close dispatch to its owner PID,
/// optional engine run, OS lock flag, and local-clock upper-bound deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchLeaseRecord {
    pub lease_seq: i64,
    pub dispatch_kind: DispatchKind,
    pub dispatch_id: String,
    pub account_id: String,
    pub owner_pid: u32,
    pub engine_run_id: Option<String>,
    pub has_os_lock: bool,
    pub max_duration_secs: i64,
    pub started_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Append-only record created when a user explicitly deactivates an account kill switch
/// after a peak drawdown breach (`P15-02-A3`; pending owner decision).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawdownPeakResetRecord {
    pub reset_seq: i64,
    pub account_id: String,
    pub kill_switch_event_seq: i64,
    pub baseline_obs_seq: i64,
    pub baseline_equity: Decimal,
    pub reason_detail: String,
    pub actor: String,
    pub recorded_at: DateTime<Utc>,
}

/// Combined status snapshot for `aiges-worker account-safety status` (`P15-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSafetyStatusReport {
    pub account_id: String,
    pub latest_engine_run_id: Option<String>,
    pub entry_active_for_current_run: bool,
    pub latest_activation_action: Option<EntryActivationAction>,
    pub latest_activation_run_id: Option<String>,
    pub latest_reconciliation_id: Option<String>,
    pub latest_reconciliation_run_id: Option<String>,
    pub latest_reconciliation_status: Option<ReconciliationStatus>,
    pub latest_reconciliation_observed_at: Option<DateTime<Utc>>,
    pub drawdown_limits_configured: bool,
    pub kill_switch: KillSwitchStatusReport,
    pub entry_allowed: bool,
    pub entry_block_reason: Option<String>,
    pub entry_block_detail: Option<String>,
    pub max_reconcile_age_secs: i64,
    pub evaluated_at: DateTime<Utc>,
}

/// K-11 trading day key in UTC (`00:00 UTC` boundary, formatted `YYYY-MM-DD`).
pub fn trading_day_utc(ts: DateTime<Utc>) -> String {
    ts.date_naive().format("%Y-%m-%d").to_string()
}

/// K-11 trading week key in UTC (Monday `00:00 UTC` boundary, formatted `YYYY-MM-DD`).
pub fn trading_week_utc(ts: DateTime<Utc>) -> String {
    let date = ts.date_naive();
    let days_from_monday = i64::from(date.weekday().num_days_from_monday());
    let monday = date - Duration::days(days_from_monday);
    monday.format("%Y-%m-%d").to_string()
}

/// Exact `Decimal` drawdown check (`FR-RISK-18`, `>=` triggers at exact boundary).
/// Zero or negative equity fails closed as breached.
pub fn is_drawdown_breached(
    ref_equity: Decimal,
    current_equity: Decimal,
    limit_pct: Decimal,
) -> bool {
    if ref_equity <= Decimal::ZERO || current_equity <= Decimal::ZERO {
        return true;
    }
    if current_equity >= ref_equity {
        return false;
    }
    (ref_equity - current_equity) >= ref_equity * limit_pct
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn sample_hex(ch: char) -> String {
        ch.to_string().repeat(64)
    }

    fn sample_token(issued_at: DateTime<Utc>, ttl_seconds: i64) -> IssuedAuthorizationToken {
        IssuedAuthorizationToken {
            token_id: "tok-1".to_string(),
            request_hash_sha256: sample_hex('a'),
            account_id: "acc-demo".to_string(),
            symbol: "EURUSD".to_string(),
            direction: OrderDirection::Long,
            max_volume: dec!(0.5),
            worst_price: dec!(1.1050),
            stop_loss: dec!(1.0950),
            origin: AuthorizationOrigin::Manual,
            verdict_hash_sha256: sample_hex('b'),
            warnings_hash_sha256: sample_hex('c'),
            actor: "owner".to_string(),
            issued_at,
            expires_at: issued_at + Duration::seconds(ttl_seconds),
            issued_after_ks_event_seq: 0,
        }
    }

    fn sample_consume() -> ConsumeAuthorizationTokenRequest {
        ConsumeAuthorizationTokenRequest {
            token_id: "tok-1".to_string(),
            consumption_id: "cons-1".to_string(),
            request_hash_sha256: sample_hex('a'),
            account_id: "acc-demo".to_string(),
            symbol: "EURUSD".to_string(),
            direction: OrderDirection::Long,
            requested_volume: dec!(0.5),
            requested_price: dec!(1.1040),
            requested_stop_loss: dec!(1.0950),
            origin: AuthorizationOrigin::Manual,
            verdict_hash_sha256: sample_hex('b'),
            warnings_hash_sha256: sample_hex('c'),
            actor: "owner".to_string(),
        }
    }

    #[test]
    fn expiry_is_strictly_less_than_and_clock_rollback_rejected() {
        let t0 = DateTime::parse_from_rfc3339("2026-12-29T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let tok = sample_token(t0, 60);
        let req = sample_consume();

        assert!(verify_token_consumption_bounds(
            &tok,
            &req,
            tok.expires_at - Duration::milliseconds(1)
        )
        .is_ok());
        assert_eq!(
            verify_token_consumption_bounds(&tok, &req, tok.expires_at)
                .unwrap_err()
                .reason_code,
            REASON_TOKEN_EXPIRED
        );
        assert_eq!(
            verify_token_consumption_bounds(&tok, &req, tok.expires_at + Duration::seconds(1))
                .unwrap_err()
                .reason_code,
            REASON_TOKEN_EXPIRED
        );
        assert_eq!(
            verify_token_consumption_bounds(&tok, &req, t0 - Duration::milliseconds(1))
                .unwrap_err()
                .reason_code,
            REASON_CLOCK_ROLLBACK
        );
    }

    #[test]
    fn all_forbidden_origins_rejected() {
        assert!(validate_origin_for_p1501(AuthorizationOrigin::Manual).is_ok());
        for origin in [
            AuthorizationOrigin::Bot,
            AuthorizationOrigin::Worker,
            AuthorizationOrigin::Ai,
            AuthorizationOrigin::Mcp,
            AuthorizationOrigin::L2Approval,
        ] {
            let err = validate_origin_for_p1501(origin).unwrap_err();
            assert_eq!(err.reason_code, REASON_FORBIDDEN_ORIGIN);
        }
    }

    #[test]
    fn bound_fields_reject_mismatches() {
        let t0 = DateTime::parse_from_rfc3339("2026-12-29T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let tok = sample_token(t0, 60);
        let at = t0 + Duration::seconds(10);

        let mut r = sample_consume();
        r.requested_volume = dec!(0.51);
        assert_eq!(
            verify_token_consumption_bounds(&tok, &r, at)
                .unwrap_err()
                .reason_code,
            REASON_VOLUME_EXCEEDS_BOUND
        );

        let mut r = sample_consume();
        r.requested_price = dec!(1.1051);
        assert_eq!(
            verify_token_consumption_bounds(&tok, &r, at)
                .unwrap_err()
                .reason_code,
            REASON_PRICE_WORSE_THAN_BOUND
        );

        let mut r = sample_consume();
        r.requested_stop_loss = dec!(1.0949);
        assert_eq!(
            verify_token_consumption_bounds(&tok, &r, at)
                .unwrap_err()
                .reason_code,
            REASON_STOP_LOSS_MISMATCH
        );

        // Short side price bound is reversed: lower price is worse than worst_price.
        let mut short_tok = tok;
        short_tok.direction = OrderDirection::Short;
        short_tok.worst_price = dec!(1.1000);
        let mut r = sample_consume();
        r.direction = OrderDirection::Short;
        r.requested_price = dec!(1.1000);
        assert!(verify_token_consumption_bounds(&short_tok, &r, at).is_ok());
        r.requested_price = dec!(1.0999);
        assert_eq!(
            verify_token_consumption_bounds(&short_tok, &r, at)
                .unwrap_err()
                .reason_code,
            REASON_PRICE_WORSE_THAN_BOUND
        );
    }

    #[test]
    fn order_state_machine_enforces_unknown_and_terminal_rules() {
        use OrderEventKind as K;
        use OrderLifecycleState as S;

        assert!(validate_order_transition(None, S::Proposed, K::Created, false).is_ok());
        assert!(
            validate_order_transition(Some(S::Proposed), S::Authorized, K::Transition, true)
                .is_ok()
        );
        assert!(
            validate_order_transition(Some(S::Proposed), S::Authorized, K::Transition, false)
                .is_err()
        );
        assert!(
            validate_order_transition(Some(S::Proposed), S::Filled, K::Transition, true).is_err()
        );
        assert!(
            validate_order_transition(Some(S::Submitted), S::Unknown, K::Transition, false).is_ok()
        );
        assert!(
            validate_order_transition(Some(S::Unknown), S::Filled, K::Transition, false).is_err()
        );
        assert!(
            validate_order_transition(Some(S::Unknown), S::Filled, K::Reconciliation, false)
                .is_ok()
        );
        assert!(
            validate_order_transition(Some(S::Filled), S::Cancelled, K::Transition, false).is_err()
        );
        assert!(validate_order_transition(
            Some(S::Acknowledged),
            S::Filled,
            K::Reconciliation,
            false
        )
        .is_err());
    }

    #[test]
    fn strict_kill_switch_state_parser_rejects_foreign_values() {
        assert_eq!(
            KillSwitchState::parse("active"),
            Some(KillSwitchState::Active)
        );
        assert_eq!(
            KillSwitchState::parse("inactive"),
            Some(KillSwitchState::Inactive)
        );
        assert_eq!(KillSwitchState::parse("ACTIVE"), None);
        assert_eq!(KillSwitchState::parse("off"), None);
        assert_eq!(KillSwitchState::parse("mystery"), None);
    }

    #[test]
    fn drawdown_limits_validation_and_exact_boundary() {
        let parsed = DrawdownLimits::from_toml_str(
            "max_daily_drawdown_pct = \"0.03\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\n",
        )
        .unwrap();
        assert_eq!(parsed.max_daily_drawdown_pct, dec!(0.03));

        // Zero, negative, > 1, or unknown fields must be rejected.
        for bad in [
            "max_daily_drawdown_pct = \"0\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\n",
            "max_daily_drawdown_pct = \"-0.01\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\n",
            "max_daily_drawdown_pct = \"1.01\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\n",
            "max_daily_drawdown_pct = \"0.03\"\nmax_weekly_drawdown_pct = \"0.06\"\n",
            "max_daily_drawdown_pct = \"0.03\"\nmax_weekly_drawdown_pct = \"0.06\"\nmax_peak_drawdown_pct = \"0.10\"\nextra = 1\n",
        ] {
            assert!(DrawdownLimits::from_toml_str(bad).is_err(), "expected err for:\n{bad}");
        }

        // Exact boundary triggers (`>=`); 0.01 below boundary does not.
        assert!(is_drawdown_breached(dec!(10000), dec!(9700), dec!(0.03)));
        assert!(is_drawdown_breached(dec!(10000), dec!(9699.99), dec!(0.03)));
        assert!(!is_drawdown_breached(
            dec!(10000),
            dec!(9700.01),
            dec!(0.03)
        ));
        assert!(!is_drawdown_breached(dec!(10000), dec!(10500), dec!(0.03)));
        // Zero/negative equity fails closed.
        assert!(is_drawdown_breached(dec!(10000), dec!(0), dec!(0.03)));
        assert!(is_drawdown_breached(dec!(0), dec!(100), dec!(0.03)));
    }

    #[test]
    fn k11_utc_day_and_week_boundaries() {
        let sun_end = DateTime::parse_from_rfc3339("2027-01-10T23:59:59Z")
            .unwrap()
            .with_timezone(&Utc);
        let mon_start = DateTime::parse_from_rfc3339("2027-01-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(trading_day_utc(sun_end), "2027-01-10");
        assert_eq!(trading_week_utc(sun_end), "2027-01-04");
        assert_eq!(trading_day_utc(mon_start), "2027-01-11");
        assert_eq!(trading_week_utc(mon_start), "2027-01-11");
    }
}
