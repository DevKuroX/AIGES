//! Manual order ticket runtime for `serve-trading` (`P21-04`, `P2-E1`).
//!
//! Wires together existing audited components without modifying their contracts:
//! - Live quote feed reusing [`crate::exness_ws`] (never `latest_bid_ask`)
//! - Session-bound, single-use, in-memory `PreviewStore` (30s temporary TTL)
//! - Honest wrapper around [`aiges_risk_event::manual_order::assess_manual_order`]
//! - Per-account serialized broker execution with non-blocking kill switch
//! - Durable client-request-key idempotency across concurrent calls and restarts
//! - Singleflight deduplication for concurrent identical request keys
//!
//! Pending owner decisions (explicitly labeled, no hidden defaults):
//! - `PROPOSED_PREVIEW_TTL_SECS` (`30s`)
//! - `PROPOSED_MAX_QUOTE_AGE_SECS` (`5s`)
//! - `PROPOSED_MANUAL_TOKEN_TTL_SECS` (`60s`, `K-57`)
//! - `PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS` (`30s`, `K-57`)
//! - `SpreadLimitsConfig` (explicit config required; missing instrument fails closed)

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_data::recorder::LiveTick;
use aiges_domain::config::{GapProfileAccessMode, GapProfileConfigV2, Tier1MasterRulesV2};
use aiges_domain::{
    decimal_to_canonical_text, validate_non_empty_text, validate_safe_id, AuthorizationOrigin,
    Clock, CostModel, Decimal, Direction, DrawdownLimits, EventDecision, FxRateQuote,
    IssueAuthorizationTokenRequest, KillSwitchScope, MarketClass, NewOrderRequest, OrderDirection,
    OrderEventKind, OrderLifecycleState, PositionCloseRequest, PositionCloseState,
    ProtectionStatus, ReconciliationFindingKind, ReconciliationStatus,
    ResolveUnknownCloseByUserRequest, ResolveUnknownOrderByUserRequest, UserUnknownCloseChoice,
    UserUnknownOrderChoice, VenueCalendar, PROPOSED_RECONCILE_INTERVAL_SECS,
    PROPOSED_RECONCILE_MAX_AGE_SECS, REASON_FORBIDDEN_ORIGIN,
};
use aiges_execution::{
    ExecutionAdapter, InstrumentConstraints, MutationOutcome, OpenPositionRequest, OperationState,
    OrderState, OrderType, PositionSnapshot, PositionState, Side, TradingSnapshot,
};
use aiges_risk_event::manual_order::{
    assess_manual_order, ConditionState, EventContext, LimitCode, ManualAccountState,
    ManualMarketContext, ManualOrderAssessment, ManualOrderDecision, ManualOrderKind,
    ManualOrderRejection, ManualOrderTicket, ManualOrderWarning, ManualPosition, ManualQuote,
    OrderConditions, RejectionCode, WarningKind,
};
use aiges_risk_event::portfolio::{CostModels, DailyStopState, OpenPositionRisk};
use aiges_risk_event::tier1::InstrumentRiskSpec;
use aiges_storage::{
    append_api_command_event, open_api_write_store, sha256_hex_bytes, PositionAckKind,
    PositionAckRequest, SqliteMarketStore, StopLossChangeState,
};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

use crate::account_safety::{
    effective_broker_stop_loss, record_failed_reconciliation_cycle, run_reconciliation_cycle,
};
use crate::api::auth::{constant_time_eq, generate_secret_hex};
use crate::exness_ws::{connect_and_subscribe_ticks, parse_exness_ws_tick, WsTickParseOutcome};
#[cfg(any(test, feature = "test-support"))]
use crate::orders::{close_manual_position_with_hook, CrashHookPoint, SubmissionCrashHook};
use crate::orders::{
    resolve_unknown_by_user, submit_manual_order, tighten_manual_stop_loss, OrderSubmissionOutcome,
    PositionCloseOutcome, ResolveUnknownByUserRequest, SubmitOrderConfig, UserResolutionOutcome,
};

// ── Temporary labeled constants (pending owner decision) ───────────────────

/// Proposed preview validity window in seconds (in-memory only; lost on restart).
pub const PROPOSED_PREVIEW_TTL_SECS: u64 = 30;
/// Proposed maximum live tick quote age in seconds (`FR-RISK-08`).
pub const PROPOSED_MAX_QUOTE_AGE_SECS: i64 = 5;
/// Proposed manual authorization token TTL in seconds (`K-57` demo).
pub const PROPOSED_MANUAL_TOKEN_TTL_SECS: i64 = 60;
/// Proposed minimum elapsed time before manual `UNKNOWN` resolution (`K-57` demo).
pub const PROPOSED_MIN_UNKNOWN_RESOLUTION_SECS: i64 = 30;
/// Proposed maximum account snapshot age for `assess_manual_order`.
pub const PROPOSED_MAX_ACCOUNT_SNAPSHOT_AGE_SECS: i64 = 15;
/// Proposed temporary max broker account-read latency in milliseconds before a new order
/// (`FR-RISK-08`, demo threshold; measured with a monotonic clock).
pub const PROPOSED_MAX_BROKER_LATENCY_MS: u64 = 3_000;
/// Proposed default holding horizon passed to risk assessment (24h).
pub const PROPOSED_MANUAL_HOLDING_HORIZON_SECS: i64 = 86_400;

const TRADING_DB_BUSY_MS: u64 = 500;

// ── Config types (no hidden defaults) ──────────────────────────────────────

/// Explicit per-instrument maximum allowed spread in price units (`FR-RISK-08`).
/// Intentionally has NO `Default`; missing instruments fail closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpreadLimitsConfig {
    pub max_spread_by_instrument: BTreeMap<String, Decimal>,
}

impl SpreadLimitsConfig {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: Self =
            serde_json::from_str(raw).map_err(|e| format!("invalid spread limits JSON: {e}"))?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn from_toml_str(raw: &str) -> Result<Self, String> {
        let mut map = BTreeMap::new();
        let mut in_table = false;
        for (idx, raw_line) in raw.lines().enumerate() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = line[1..line.len() - 1].trim();
                if name != "max_spread_by_instrument" {
                    return Err(format!("line {}: unknown TOML table '[{name}]'", idx + 1));
                }
                in_table = true;
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(format!("line {}: expected key = value", idx + 1));
            };
            let key = k.trim().trim_matches('"').trim_ascii().to_ascii_uppercase();
            let val_str = v.trim().trim_matches('"');
            if !in_table && !raw.contains("[max_spread_by_instrument]") {
                // Allow flat `EURUSD = "0.0005"` files as well.
            } else if !in_table {
                return Err(format!(
                    "line {}: unexpected top-level key '{key}'",
                    idx + 1
                ));
            }
            let val = val_str
                .parse::<Decimal>()
                .map_err(|e| format!("line {}: invalid decimal for '{key}': {e}", idx + 1))?;
            map.insert(key, val);
        }
        let cfg = Self {
            max_spread_by_instrument: map,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), String> {
        for (sym, val) in &self.max_spread_by_instrument {
            if sym.trim().is_empty() {
                return Err("spread limits contains empty instrument key".to_string());
            }
            if *val <= Decimal::ZERO {
                return Err(format!("max_spread for '{sym}' must be strictly positive"));
            }
        }
        Ok(())
    }

    pub fn max_spread_for(&self, instrument: &str) -> Option<Decimal> {
        let key = instrument.trim().to_ascii_uppercase();
        self.max_spread_by_instrument
            .iter()
            .find(|(k, _)| k.trim().to_ascii_uppercase() == key)
            .map(|(_, v)| *v)
    }
}

/// Complete trading runtime config supplied to [`ManualTradingEngine`].
#[derive(Clone)]
pub struct ManualTradingConfig {
    pub account_id: String,
    pub account_currency: String,
    pub rules: Tier1MasterRulesV2,
    pub instrument_specs: BTreeMap<String, InstrumentRiskSpec>,
    /// Maximum order volume in lots per instrument, read from the instrument specification.
    /// A missing entry means no maximum is declared and manual orders are rejected.
    pub volume_max_by_instrument: BTreeMap<String, Decimal>,
    pub cost_models: CostModels,
    pub gap_profiles: Vec<GapProfileConfigV2>,
    pub calendars: Vec<VenueCalendar>,
    pub fx_rates: Vec<FxRateQuote>,
    pub spread_limits: SpreadLimitsConfig,
    pub drawdown_limits: Option<DrawdownLimits>,
    pub gap_mode: GapProfileAccessMode,
    pub preview_ttl: Duration,
    pub max_quote_age_secs: i64,
    pub max_broker_latency_ms: u64,
    pub token_ttl_secs: i64,
    pub min_unknown_resolution_secs: i64,
    pub max_account_snapshot_age_secs: i64,
    pub max_holding_horizon_secs: i64,
    pub reconcile_interval_secs: u64,
    pub reconcile_interval_override: Option<Duration>,
    pub max_reconcile_age_secs: i64,
    pub poll_cfg: SubmitOrderConfig,
    pub economic_calendar_available: bool,
    pub event_context: EventContext,
}

impl ManualTradingConfig {
    pub fn spec_for(&self, instrument: &str) -> Option<&InstrumentRiskSpec> {
        let norm = instrument.trim().to_ascii_uppercase();
        self.instrument_specs
            .iter()
            .find(|(k, _)| k.trim().to_ascii_uppercase() == norm)
            .map(|(_, v)| v)
    }

    pub fn point_digits_for(&self, instrument: &str) -> Option<u8> {
        let spec = self.spec_for(instrument)?;
        let scale = spec.tick_size.normalize().scale();
        u8::try_from(scale).ok()
    }

    pub fn volume_max_for(&self, instrument: &str) -> Option<Decimal> {
        let norm = instrument.trim().to_ascii_uppercase();
        self.volume_max_by_instrument
            .iter()
            .find(|(k, _)| k.trim().to_ascii_uppercase() == norm)
            .map(|(_, v)| *v)
    }

    pub fn constraints_for(&self, instrument: &str) -> Option<InstrumentConstraints> {
        let spec = self.spec_for(instrument)?;
        let digits = spec.tick_size.normalize().scale();
        // Maximum volume comes from the instrument specification; missing = no order.
        let volume_max = self.volume_max_for(instrument)?;
        Some(InstrumentConstraints::new(
            spec.lot_min,
            volume_max,
            spec.lot_step,
            digits,
        ))
    }

    pub fn effective_reconcile_interval(&self) -> Duration {
        self.reconcile_interval_override
            .unwrap_or_else(|| Duration::from_secs(self.reconcile_interval_secs.max(1)))
    }

    pub fn temporary_limits_json(&self) -> serde_json::Value {
        serde_json::json!({
            "preview_ttl_seconds": self.preview_ttl.as_secs(),
            "max_quote_age_seconds": self.max_quote_age_secs,
            "max_broker_latency_ms": self.max_broker_latency_ms,
            "manual_token_ttl_seconds": self.token_ttl_secs,
            "min_unknown_resolution_seconds": self.min_unknown_resolution_secs,
            "reconcile_interval_seconds": self.reconcile_interval_secs,
            "max_reconcile_age_seconds": self.max_reconcile_age_secs,
        })
    }
}

// ── Live quote store (reusing exness_ws.rs) ────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveQuote {
    pub instrument: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub point_digits: u8,
    pub received_at_utc: DateTime<Utc>,
    pub event_ts_us: Option<i64>,
}

impl LiveQuote {
    pub fn spread(&self) -> Decimal {
        self.ask - self.bid
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteValidationError {
    Missing(String),
    Stale {
        instrument: String,
        age_secs: i64,
        max_age_secs: i64,
    },
    InvalidBidAsk {
        instrument: String,
        bid: Decimal,
        ask: Decimal,
    },
    SpreadLimitNotConfigured(String),
    SpreadTooWide {
        instrument: String,
        spread: Decimal,
        max_spread: Decimal,
    },
}

impl QuoteValidationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing(_) => "quote_missing",
            Self::Stale { .. } => "quote_stale",
            Self::InvalidBidAsk { .. } => "quote_invalid_bid_ask",
            Self::SpreadLimitNotConfigured(_) => "spread_limit_not_configured",
            Self::SpreadTooWide { .. } => "spread_too_wide",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Missing(sym) => format!("kuotasi {sym} tidak tersedia dari aliran tick"),
            Self::Stale {
                instrument,
                age_secs,
                max_age_secs,
            } => {
                format!("kuotasi {instrument} basi (umur {age_secs} dtk > maks {max_age_secs} dtk)")
            }
            Self::InvalidBidAsk {
                instrument,
                bid,
                ask,
            } => format!("kuotasi {instrument} tidak valid (bid {bid} >= ask {ask} atau <= 0)"),
            Self::SpreadLimitNotConfigured(sym) => {
                format!("batas spread maksimum untuk {sym} belum dikonfigurasi")
            }
            Self::SpreadTooWide {
                instrument,
                spread,
                max_spread,
            } => {
                format!("spread {instrument} {spread} melewati batas maksimum {max_spread}")
            }
        }
    }
}

#[derive(Debug, Default)]
struct QuoteFeedInner {
    quotes: BTreeMap<String, LiveQuote>,
    connected: bool,
    last_error: Option<String>,
}

/// Thread-safe cache of live quotes fed exclusively from `/ws/ticks` (`exness_ws.rs`).
#[derive(Clone, Default)]
pub struct QuoteFeedStore {
    inner: Arc<Mutex<QuoteFeedInner>>,
}

#[derive(Debug, Clone)]
pub struct QuoteFeedSnapshot {
    connected: bool,
    quotes: BTreeMap<String, LiveQuote>,
}

impl QuoteFeedSnapshot {
    pub fn status_connected(&self) -> bool {
        self.connected
    }

    pub fn latest(&self, instrument: &str) -> Option<&LiveQuote> {
        let key = instrument.trim().to_ascii_uppercase();
        self.quotes.get(&key)
    }

    pub fn validate_live_quote(
        &self,
        instrument: &str,
        now: DateTime<Utc>,
        max_age_secs: i64,
        max_spread: Option<Decimal>,
    ) -> Result<LiveQuote, QuoteValidationError> {
        let norm = instrument.trim().to_ascii_uppercase();
        validate_live_quote_value(&norm, self.quotes.get(&norm), now, max_age_secs, max_spread)
    }
}

fn validate_live_quote_value(
    norm: &str,
    quote: Option<&LiveQuote>,
    now: DateTime<Utc>,
    max_age_secs: i64,
    max_spread: Option<Decimal>,
) -> Result<LiveQuote, QuoteValidationError> {
    let Some(quote) = quote else {
        return Err(QuoteValidationError::Missing(norm.to_string()));
    };
    if quote.received_at_utc > now {
        let age_secs = (now - quote.received_at_utc).num_seconds();
        return Err(QuoteValidationError::Stale {
            instrument: norm.to_string(),
            age_secs,
            max_age_secs,
        });
    }
    let age = now - quote.received_at_utc;
    if age > chrono::Duration::seconds(max_age_secs) {
        return Err(QuoteValidationError::Stale {
            instrument: norm.to_string(),
            age_secs: age.num_seconds(),
            max_age_secs,
        });
    }
    if quote.bid <= Decimal::ZERO || quote.ask <= Decimal::ZERO || quote.bid >= quote.ask {
        return Err(QuoteValidationError::InvalidBidAsk {
            instrument: norm.to_string(),
            bid: quote.bid,
            ask: quote.ask,
        });
    }
    let Some(limit) = max_spread else {
        return Err(QuoteValidationError::SpreadLimitNotConfigured(
            norm.to_string(),
        ));
    };
    let spread = quote.ask - quote.bid;
    if spread > limit {
        return Err(QuoteValidationError::SpreadTooWide {
            instrument: norm.to_string(),
            spread,
            max_spread: limit,
        });
    }
    Ok(quote.clone())
}

impl QuoteFeedStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> QuoteFeedSnapshot {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        QuoteFeedSnapshot {
            connected: inner.connected,
            quotes: inner.quotes.clone(),
        }
    }

    pub fn record_quote(&self, quote: LiveQuote) {
        let key = quote.instrument.trim().to_ascii_uppercase();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.quotes.insert(key, quote);
    }

    pub fn record_live_tick(&self, instrument: &str, tick: LiveTick, point_digits: u8) {
        let norm = instrument.trim().to_ascii_uppercase();
        let Some(received_at_utc) = DateTime::<Utc>::from_timestamp_micros(tick.receive_ts_us)
        else {
            return;
        };
        let scale = u32::from(point_digits);
        let quote = LiveQuote {
            instrument: norm,
            bid: Decimal::new(tick.bid_pts, scale),
            ask: Decimal::new(tick.ask_pts, scale),
            point_digits,
            received_at_utc,
            event_ts_us: tick.event_ts_us,
        };
        self.record_quote(quote);
    }

    pub fn set_connected(&self, connected: bool, error: Option<String>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.connected = connected;
        if connected {
            inner.last_error = None;
        } else if error.is_some() {
            inner.last_error = error;
        }
    }

    pub fn status(&self) -> (bool, Option<String>) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.connected, inner.last_error.clone())
    }

    pub fn latest(&self, instrument: &str) -> Option<LiveQuote> {
        let key = instrument.trim().to_ascii_uppercase();
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.quotes.get(&key).cloned()
    }

    /// Validates quote presence, freshness, `0 < bid < ask`, configured spread limit, and spread bound.
    pub fn validate_live_quote(
        &self,
        instrument: &str,
        now: DateTime<Utc>,
        max_age_secs: i64,
        max_spread: Option<Decimal>,
    ) -> Result<LiveQuote, QuoteValidationError> {
        let norm = instrument.trim().to_ascii_uppercase();
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        validate_live_quote_value(
            &norm,
            inner.quotes.get(&norm),
            now,
            max_age_secs,
            max_spread,
        )
    }
}

/// Spawns the background `/ws/ticks` quote feed task reusing [`connect_and_subscribe_ticks`]
/// and [`parse_exness_ws_tick`] from [`crate::exness_ws`]. Never uses `latest_bid_ask`.
pub fn spawn_quote_feed_task(
    access_point: String,
    creds: ExnessCredentials,
    instruments: Vec<String>,
    digits_map: BTreeMap<String, u8>,
    store: QuoteFeedStore,
    clock: Arc<dyn Clock + Send + Sync>,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut backoff_ms = 200u64;
        loop {
            if *shutdown.borrow() {
                break;
            }
            let connect_fut = connect_and_subscribe_ticks(&access_point, &creds, &instruments);
            let connect_res = tokio::select! {
                res = connect_fut => res,
                _ = shutdown.changed() => {
                    if *shutdown.borrow() { break; }
                    continue;
                }
            };
            let (mut stream, _proto) = match connect_res {
                Ok(ok) => {
                    backoff_ms = 200;
                    store.set_connected(true, None);
                    ok
                }
                Err(err) => {
                    store.set_connected(false, Some(err.to_string()));
                    let sleep = tokio::time::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(5_000);
                    tokio::select! {
                        () = sleep => continue,
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() { break; }
                            continue;
                        }
                    }
                }
            };

            loop {
                let next_msg = tokio::select! {
                    msg = stream.next() => msg,
                    _ = shutdown.changed() => {
                        if *shutdown.borrow() {
                            let _ = stream.close(None).await;
                            store.set_connected(false, None);
                            return;
                        }
                        continue;
                    }
                };
                match next_msg {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                            let rx_us = clock.now().timestamp_micros();
                            let outcome = parse_exness_ws_tick(&val, rx_us, |sym| {
                                digits_map.get(&sym.trim().to_ascii_uppercase()).copied()
                            });
                            if let WsTickParseOutcome::Accepted { instrument, tick } = outcome {
                                if let Some(&digits) = digits_map.get(&instrument) {
                                    store.record_live_tick(&instrument, tick, digits);
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = stream.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        store.set_connected(false, Some("ws stream closed".to_string()));
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        store.set_connected(false, Some(format!("ws error: {err}")));
                        break;
                    }
                }
            }

            let sleep = tokio::time::sleep(Duration::from_millis(backoff_ms));
            backoff_ms = (backoff_ms * 2).min(5_000);
            tokio::select! {
                () = sleep => {},
                _ = shutdown.changed() => {
                    if *shutdown.borrow() { break; }
                }
            }
        }
        store.set_connected(false, None);
    })
}

// ── Operational health (FR-BOT-29 b) ───────────────────────────────────────

/// Live operational flags backing `OrderConditions`. Optional overrides are used in tests
/// to deterministically exercise every single `FR-BOT-29` (b) condition.
#[derive(Debug, Clone)]
pub struct OperationalHealth {
    pub last_heartbeat_at: Option<DateTime<Utc>>,
    pub max_heartbeat_age_secs: i64,
    pub license_allows_entry: ConditionState,
    pub provider_healthy_override: Option<ConditionState>,
    pub provider_connected_override: Option<ConditionState>,
    pub bridge_heartbeat_override: Option<ConditionState>,
    pub equity_valid_override: Option<ConditionState>,
    pub exposure_valid_override: Option<ConditionState>,
}

impl OperationalHealth {
    pub fn new(max_heartbeat_age_secs: i64) -> Self {
        Self {
            last_heartbeat_at: None,
            max_heartbeat_age_secs,
            license_allows_entry: ConditionState::Healthy,
            provider_healthy_override: None,
            provider_connected_override: None,
            bridge_heartbeat_override: None,
            equity_valid_override: None,
            exposure_valid_override: None,
        }
    }

    pub fn beat(&mut self, at: DateTime<Utc>) {
        self.last_heartbeat_at = Some(at);
    }

    pub fn heartbeat_state(&self, now: DateTime<Utc>) -> ConditionState {
        if let Some(ov) = self.bridge_heartbeat_override {
            return ov;
        }
        match self.last_heartbeat_at {
            Some(at) if at <= now && (now - at).num_seconds() <= self.max_heartbeat_age_secs => {
                ConditionState::Healthy
            }
            Some(_) => ConditionState::Unhealthy,
            None => ConditionState::Unknown,
        }
    }
}

// ── In-memory session-bound single-use preview store ───────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewOrderParams {
    pub symbol: String,
    pub direction: OrderDirection,
    pub volume_lots: Decimal,
    pub entry_worst: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct StoredPreview {
    pub preview_id: String,
    pub session_id: String,
    pub device_id: String,
    pub account_id: String,
    pub created_at_utc: DateTime<Utc>,
    pub created_instant: Instant,
    pub expires_at_utc: DateTime<Utc>,
    pub ttl: Duration,
    pub consumed: bool,
    pub params: PreviewOrderParams,
    pub quote: Option<LiveQuote>,
    pub assessment: ManualOrderAssessment,
    pub warnings: Vec<ManualOrderWarning>,
    pub rejections: Vec<ManualOrderRejection>,
    pub effective_verdict_hash_sha256: String,
    pub effective_warnings_hash_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTakeError {
    NotFound,
    SessionMismatch,
    AlreadyUsed,
    Expired,
}

impl PreviewTakeError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "preview_not_found",
            Self::SessionMismatch => "preview_session_mismatch",
            Self::AlreadyUsed => "preview_already_used",
            Self::Expired => "preview_expired",
        }
    }

    pub fn status(self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::SessionMismatch => StatusCode::FORBIDDEN,
            Self::AlreadyUsed | Self::Expired => StatusCode::CONFLICT,
        }
    }
}

/// Strictly in-memory preview storage. A server restart loses all previews.
#[derive(Clone, Default)]
pub struct PreviewStore {
    inner: Arc<Mutex<HashMap<String, StoredPreview>>>,
}

impl PreviewStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, preview: StoredPreview, now_instant: Instant, now_utc: DateTime<Utc>) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        // P21-04-FIX A5: discard expired previews whenever a new one is inserted.
        map.retain(|_, entry| {
            !(now_instant.saturating_duration_since(entry.created_instant) >= entry.ttl
                || now_utc >= entry.expires_at_utc)
        });
        map.insert(preview.preview_id.clone(), preview);
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Validates ownership, single-use, and expiry atomically, marking `consumed = true`
    /// only when the owning session confirms a live, unused preview.
    pub fn take_for_confirm(
        &self,
        preview_id: &str,
        session_id: &str,
        now_instant: Instant,
        now_utc: DateTime<Utc>,
    ) -> Result<StoredPreview, PreviewTakeError> {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = map.get_mut(preview_id) else {
            return Err(PreviewTakeError::NotFound);
        };
        if !constant_time_eq(entry.session_id.as_bytes(), session_id.as_bytes()) {
            // Never consume another session's preview!
            return Err(PreviewTakeError::SessionMismatch);
        }
        if entry.consumed {
            return Err(PreviewTakeError::AlreadyUsed);
        }
        if now_instant.saturating_duration_since(entry.created_instant) >= entry.ttl
            || now_utc >= entry.expires_at_utc
        {
            map.remove(preview_id);
            return Err(PreviewTakeError::Expired);
        }
        entry.consumed = true;
        Ok(entry.clone())
    }
}

// ── Public request/outcome types for API handlers ──────────────────────────

#[derive(Debug, Clone)]
pub struct EffectiveAssessment {
    pub assessment: ManualOrderAssessment,
    pub quote: Option<LiveQuote>,
    pub decision: ManualOrderDecision,
    pub warnings: Vec<ManualOrderWarning>,
    pub rejections: Vec<ManualOrderRejection>,
    pub effective_verdict_hash_sha256: String,
    pub effective_warnings_hash_sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmOrderParams {
    pub client_request_key: String,
    pub preview_id: String,
    pub verdict_hash_sha256: String,
    pub warnings_hash_sha256: String,
    pub acknowledge_warnings: bool,
    pub symbol: Option<String>,
    pub direction: Option<OrderDirection>,
    pub volume_lots: Option<Decimal>,
    pub entry_worst: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct EngineResponse {
    pub status: StatusCode,
    pub body: serde_json::Value,
    pub audit_result: &'static str,
    pub audit_reason: String,
    /// True when the detached leader task already wrote the `api_command_events` row.
    pub command_audited: bool,
}

impl EngineResponse {
    pub fn ok(body: serde_json::Value, reason: impl Into<String>) -> Self {
        Self {
            status: StatusCode::OK,
            body,
            audit_result: "accepted",
            audit_reason: reason.into(),
            command_audited: false,
        }
    }

    pub fn err(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        let msg = message.into();
        Self {
            status,
            body: serde_json::json!({
                "error": code,
                "message": msg,
            }),
            audit_result: "rejected",
            audit_reason: code.to_string(),
            command_audited: false,
        }
    }
}

// ── Singleflight map for concurrent identical client request keys ──────────

struct InFlightEntry {
    entry_id: u64,
    payload_hash: String,
    rx: watch::Receiver<Option<(StatusCode, serde_json::Value)>>,
}

/// Removes the `inflight` entry on completion, cancellation, or panic (`P21-04-FIX` A1).
struct SingleFlightGuard {
    inflight: Arc<Mutex<HashMap<String, InFlightEntry>>>,
    key: String,
    entry_id: u64,
    tx: Option<watch::Sender<Option<(StatusCode, serde_json::Value)>>>,
}

impl SingleFlightGuard {
    fn finish(&mut self, status: StatusCode, body: serde_json::Value) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Some((status, body)));
        }
        self.remove_entry();
    }

    fn remove_entry(&self) {
        let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
        if map
            .get(&self.key)
            .is_some_and(|entry| entry.entry_id == self.entry_id)
        {
            map.remove(&self.key);
        }
    }
}

impl Drop for SingleFlightGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Some((
                StatusCode::INTERNAL_SERVER_ERROR,
                serde_json::json!({
                    "error": "internal_error",
                    "message": "permintaan paralel terhenti sebelum selesai",
                }),
            )));
        }
        self.remove_entry();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualStage {
    BeforeRecord,
    AfterRecord,
    AfterToken,
    AfterAccepted,
    BeforeResponse,
}

pub trait ManualStageHook: Send + Sync {
    fn on_stage(&self, stage: ManualStage);
}

#[cfg(any(test, feature = "test-support"))]
struct StageBridge {
    hook: Option<Arc<dyn ManualStageHook>>,
}

#[cfg(any(test, feature = "test-support"))]
impl SubmissionCrashHook for StageBridge {
    fn on_point(&self, point: CrashHookPoint, _store: &mut SqliteMarketStore) {
        let Some(hook) = &self.hook else {
            return;
        };
        match point {
            CrashHookPoint::AfterCloseSubmittedBeforeSend => {
                hook.on_stage(ManualStage::AfterRecord);
                hook.on_stage(ManualStage::AfterToken);
            }
            CrashHookPoint::AfterOperationAccepted => hook.on_stage(ManualStage::AfterAccepted),
            _ => {}
        }
    }
}

// ── Core engine ────────────────────────────────────────────────────────────

type SnapshotCache = Arc<Mutex<Option<(DateTime<Utc>, TradingSnapshot)>>>;

pub struct ManualTradingEngine {
    pub db_path: PathBuf,
    pub config: ManualTradingConfig,
    pub adapter: Arc<dyn ExecutionAdapter + Send + Sync>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub quote_feed: QuoteFeedStore,
    pub previews: PreviewStore,
    pub engine_run_id: String,
    broker_serial_lock: Arc<tokio::sync::Mutex<()>>,
    inflight: Arc<Mutex<HashMap<String, InFlightEntry>>>,
    next_inflight_id: Arc<AtomicU64>,
    latest_snapshot: SnapshotCache,
    health: Arc<Mutex<OperationalHealth>>,
    stage_hook: Arc<Mutex<Option<Arc<dyn ManualStageHook>>>>,
}

impl ManualTradingEngine {
    pub fn new(
        db_path: PathBuf,
        config: ManualTradingConfig,
        adapter: Arc<dyn ExecutionAdapter + Send + Sync>,
        clock: Arc<dyn Clock + Send + Sync>,
        quote_feed: QuoteFeedStore,
        engine_run_id: String,
    ) -> Self {
        let max_hb = config.max_reconcile_age_secs.max(1);
        Self {
            db_path,
            config,
            adapter,
            clock,
            quote_feed,
            previews: PreviewStore::new(),
            engine_run_id,
            broker_serial_lock: Arc::new(tokio::sync::Mutex::new(())),
            inflight: Arc::new(Mutex::new(HashMap::new())),
            next_inflight_id: Arc::new(AtomicU64::new(1)),
            latest_snapshot: Arc::new(Mutex::new(None)),
            health: Arc::new(Mutex::new(OperationalHealth::new(max_hb))),
            stage_hook: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_stage_hook(&self, hook: Option<Arc<dyn ManualStageHook>>) {
        *self.stage_hook.lock().unwrap_or_else(|e| e.into_inner()) = hook;
    }

    fn stage_hook_handle(&self) -> Option<Arc<dyn ManualStageHook>> {
        self.stage_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn fire_stage(&self, stage: ManualStage) {
        if let Some(hook) = self.stage_hook_handle() {
            hook.on_stage(stage);
        }
    }

    pub fn health_handle(&self) -> Arc<Mutex<OperationalHealth>> {
        Arc::clone(&self.health)
    }

    pub fn set_latest_snapshot(&self, observed_at: DateTime<Utc>, snapshot: TradingSnapshot) {
        let mut slot = self
            .latest_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some((observed_at, snapshot));
    }

    pub fn cached_snapshot(&self) -> Option<(DateTime<Utc>, TradingSnapshot)> {
        let slot = self
            .latest_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        slot.clone()
    }

    pub fn refresh_snapshot_blocking(&self) -> Result<(DateTime<Utc>, TradingSnapshot), String> {
        let obs = self.clock.now();
        let snap = self.adapter.snapshot().map_err(|e| e.to_string())?;
        self.set_latest_snapshot(obs, snap.clone());
        Ok((obs, snap))
    }

    /// Serialized periodic reconciliation cycle (`P15-02`). Never blocks kill switch or reads.
    pub async fn run_reconciliation_cycle_serialized(&self, reconcile_id: String, actor: String) {
        let _guard = self.broker_serial_lock.lock().await;
        let db_path = self.db_path.clone();
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let account_id = self.config.account_id.clone();
        let run_id = self.engine_run_id.clone();
        let drawdown_limits = self.config.drawdown_limits.clone();
        let health = Arc::clone(&self.health);
        let latest_snapshot = Arc::clone(&self.latest_snapshot);

        let _ = tokio::task::spawn_blocking(move || {
            let mut store = match open_api_write_store(&db_path, TRADING_DB_BUSY_MS) {
                Ok(store) => store,
                Err(e) => {
                    eprintln!(
                        "reconciliation {reconcile_id}: database unavailable, cycle not run: {}",
                        cycle_error_text(&e)
                    );
                    return;
                }
            };
            let res = run_reconciliation_cycle(
                &mut store,
                adapter.as_ref(),
                &reconcile_id,
                &account_id,
                &run_id,
                drawdown_limits.as_ref(),
                &actor,
                clock.as_ref(),
            );
            let now = clock.now();
            match res {
                Ok(_) => {
                    if let Ok(mut h) = health.lock() {
                        h.beat(now);
                    }
                }
                Err(e) => {
                    // P15-03-A6: keep the cause in the FAILED run and on stderr.
                    let detail = format!("reconciliation cycle error: {}", cycle_error_text(&e));
                    eprintln!("reconciliation {reconcile_id}: {detail}");
                    if let Err(rec_err) = record_failed_reconciliation_cycle(
                        &mut store,
                        &reconcile_id,
                        &account_id,
                        &run_id,
                        drawdown_limits.is_some(),
                        ReconciliationFindingKind::BrokerReadFailed,
                        &detail,
                        &actor,
                        clock.as_ref(),
                    ) {
                        eprintln!(
                            "reconciliation {reconcile_id}: FAILED run not recorded: {}",
                            cycle_error_text(&rec_err)
                        );
                    }
                }
            }
            let obs = clock.now();
            if let Ok(snap) = adapter.snapshot() {
                if let Ok(mut slot) = latest_snapshot.lock() {
                    *slot = Some((obs, snap));
                }
            }
        })
        .await;
    }

    // ── Preview ────────────────────────────────────────────────────────────

    pub async fn preview_order(
        &self,
        session_id: &str,
        device_id: &str,
        params: PreviewOrderParams,
    ) -> EngineResponse {
        // A7/A8: read snapshot & quotes first, then take clock.now() so assessment never sees
        // an observation timestamp ahead of now_utc. P15-03-A3: now_utc is taken after the
        // database snapshot is fixed, so a reconciliation committing meanwhile is not seen.
        let snap_res = self.read_snapshot_for_assessment().await;
        let quote_snap = self.quote_feed.snapshot();
        let now_instant = Instant::now();
        let db_path = self.db_path.clone();
        let config = self.config.clone();
        let clock = Arc::clone(&self.clock);
        let health = self
            .health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let params_clone = params.clone();

        let (eff, now_utc) = match tokio::task::spawn_blocking(move || {
            let store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS)
                .map_err(|e| format!("database unavailable: {e}"))?;
            store
                .read_at_snapshot_then_now(clock.as_ref(), |store, now_utc| {
                    assess_ticket_honestly_with_quotes(
                        store,
                        &config,
                        &quote_snap,
                        &health,
                        snap_res.as_ref().ok().map(|(t, s)| (*t, s)),
                        &params_clone,
                        now_utc,
                    )
                })
                .map_err(|e| format!("database unavailable: {e}"))
        })
        .await
        {
            Ok(Ok(e)) => e,
            Ok(Err(_)) | Err(_) => {
                return EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    "database tidak tersedia untuk penilaian risiko",
                );
            }
        };

        let preview_id = if eff.decision == ManualOrderDecision::Allowed {
            let id = format!("prev-{}", generate_secret_hex(16));
            let expires_at_utc = now_utc
                + chrono::Duration::from_std(self.config.preview_ttl).unwrap_or_else(|_| {
                    chrono::Duration::seconds(PROPOSED_PREVIEW_TTL_SECS as i64)
                });
            let stored = StoredPreview {
                preview_id: id.clone(),
                session_id: session_id.to_string(),
                device_id: device_id.to_string(),
                account_id: self.config.account_id.clone(),
                created_at_utc: now_utc,
                created_instant: now_instant,
                expires_at_utc,
                ttl: self.config.preview_ttl,
                consumed: false,
                params: params.clone(),
                quote: eff.quote.clone(),
                assessment: eff.assessment.clone(),
                warnings: eff.warnings.clone(),
                rejections: eff.rejections.clone(),
                effective_verdict_hash_sha256: eff.effective_verdict_hash_sha256.clone(),
                effective_warnings_hash_sha256: eff.effective_warnings_hash_sha256.clone(),
            };
            self.previews.insert(stored, now_instant, now_utc);
            Some((id, expires_at_utc))
        } else {
            None
        };

        let quote_json = eff.quote.as_ref().map(|q| {
            serde_json::json!({
                "bid": dec_text(q.bid),
                "ask": dec_text(q.ask),
                "spread": dec_text(q.spread()),
                "received_at": q.received_at_utc.to_rfc3339(),
                "max_age_seconds": self.config.max_quote_age_secs,
            })
        });
        let requires_warning_ack = !eff.warnings.is_empty();

        let body = serde_json::json!({
            "api_version": "v1",
            "preview_id": preview_id.as_ref().map(|(id, _)| id),
            "expires_at": preview_id.as_ref().map(|(_, exp)| exp.to_rfc3339()),
            "ttl_seconds": self.config.preview_ttl.as_secs(),
            "account_id": self.config.account_id,
            "symbol": params.symbol.trim().to_ascii_uppercase(),
            "direction": params.direction.as_str(),
            "volume_lots": dec_text(params.volume_lots),
            "entry_worst": dec_text(params.entry_worst),
            "stop_loss": dec_text(params.stop_loss),
            "take_profit": params.take_profit.map(dec_text),
            "quote": quote_json,
            "decision": eff.decision.as_str(),
            "rejections": eff.rejections,
            "warnings": warnings_display_json(&eff.warnings),
            "planned_risk": eff.assessment.planned_risk.map(display_2dp),
            "stressed_risk": eff.assessment.stressed_risk.map(display_2dp),
            "margin_required": eff.assessment.margin_required.map(display_2dp),
            "margin_utilization_after_pct": eff
                .assessment
                .margin_utilization_after_pct
                .map(display_2dp),
            "net_rr": eff.assessment.net_rr.map(display_2dp),
            "sl_loss_money": eff.assessment.sl_loss_money.map(display_2dp),
            "sl_loss_pct_equity": eff.assessment.sl_loss_pct_equity.map(display_2dp),
            "nearest_event": eff.assessment.nearest_event,
            "rules_version": eff.assessment.rules_version,
            "rules_status": eff.assessment.rules_status,
            "cost_model_version": eff.assessment.cost_model_version,
            "cost_model_status": eff.assessment.cost_model_status,
            "verdict_hash_sha256": eff.effective_verdict_hash_sha256,
            "warnings_hash_sha256": eff.effective_warnings_hash_sha256,
            "requires_warning_ack": requires_warning_ack,
        });

        EngineResponse::ok(
            body,
            if eff.decision == ManualOrderDecision::Allowed {
                "preview_allowed"
            } else {
                "preview_rejected"
            },
        )
    }

    async fn read_snapshot_for_assessment(
        &self,
    ) -> Result<(DateTime<Utc>, TradingSnapshot), String> {
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let cache = Arc::clone(&self.latest_snapshot);
        tokio::task::spawn_blocking(move || {
            let obs = clock.now();
            let snap = adapter.snapshot().map_err(|e| e.to_string())?;
            if let Ok(mut slot) = cache.lock() {
                *slot = Some((obs, snap.clone()));
            }
            Ok((obs, snap))
        })
        .await
        .map_err(|e| format!("snapshot join error: {e}"))?
    }

    // ── Confirm (with origin guard, re-assessment, token, durable idempotency) ─

    pub async fn confirm_order(
        self: &Arc<Self>,
        session_id: &str,
        device_id: &str,
        origin: AuthorizationOrigin,
        req: ConfirmOrderParams,
    ) -> EngineResponse {
        if origin != AuthorizationOrigin::Manual {
            return EngineResponse::err(
                StatusCode::FORBIDDEN,
                REASON_FORBIDDEN_ORIGIN,
                format!(
                    "asal '{}' tidak diizinkan mengirim order manual",
                    origin.as_str()
                ),
            );
        }
        if !is_valid_client_request_key(&req.client_request_key) {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "invalid_client_request_key",
                "client_request_key harus 5..=128 karakter [A-Za-z0-9._-~]",
            );
        }

        let order_id = derive_order_id_from_key(&self.config.account_id, &req.client_request_key);
        let confirm_fingerprint =
            compute_confirm_fingerprint(&self.config.account_id, device_id, &req);
        let sf_key = format!(
            "confirm|{}|{}",
            self.config.account_id, req.client_request_key
        );

        let guard = match self
            .acquire_singleflight(&sf_key, &confirm_fingerprint)
            .await
        {
            SingleFlight::Leader(guard) => guard,
            SingleFlight::Conflict => {
                return EngineResponse::err(
                    StatusCode::CONFLICT,
                    "idempotency_key_conflict",
                    "client_request_key sama sedang diproses dengan isi berbeda",
                );
            }
            SingleFlight::Follower(status, body) => {
                let reason = if status == StatusCode::OK {
                    "confirm_replayed_concurrent".to_string()
                } else {
                    body.get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("confirm_rejected")
                        .to_string()
                };
                return EngineResponse {
                    status,
                    body,
                    audit_result: if status == StatusCode::OK {
                        "accepted"
                    } else {
                        "rejected"
                    },
                    audit_reason: reason,
                    command_audited: false,
                };
            }
        };

        // P21-04-FIX A1: the leader runs in a detached task so client disconnect/cancellation
        // never drops the broker lock or leaves the singleflight entry behind.
        let this = Arc::clone(self);
        let device_id_owned = device_id.to_string();
        let session_id_owned = session_id.to_string();
        let handle = tokio::spawn(async move {
            let mut guard = guard;
            let mut resp = this
                .confirm_order_leader(
                    &session_id_owned,
                    &device_id_owned,
                    req,
                    order_id,
                    confirm_fingerprint,
                )
                .await;
            this.audit_leader_response(&device_id_owned, "POST /v1/orders/confirm", &mut resp);
            guard.finish(resp.status, resp.body.clone());
            resp
        });
        match handle.await {
            Ok(resp) => resp,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task pemrosesan order terhenti",
            ),
        }
    }

    async fn confirm_order_leader(
        &self,
        session_id: &str,
        device_id: &str,
        req: ConfirmOrderParams,
        order_id: String,
        confirm_fingerprint: String,
    ) -> EngineResponse {
        // 1. Durable idempotency check FIRST (survives restart even when PreviewStore is empty!).
        {
            let db_path = self.db_path.clone();
            let oid = order_id.clone();
            let fp = confirm_fingerprint.clone();
            let ck = req.client_request_key.clone();
            let replay = tokio::task::spawn_blocking(move || {
                let store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS)
                    .map_err(|_| "database_unavailable")?;
                if let Some(existing) = store
                    .get_order_request(&oid)
                    .map_err(|_| "database_unavailable")?
                {
                    if existing.request_hash_sha256 != fp {
                        return Ok(Some(EngineResponse::err(
                            StatusCode::CONFLICT,
                            "idempotency_key_conflict",
                            "client_request_key sama sudah dipakai dengan isi permintaan berbeda",
                        )));
                    }
                    let summary = read_order_outcome_json(&store, &oid, &ck, true)
                        .map_err(|_| "database_unavailable")?;
                    return Ok(Some(EngineResponse::ok(
                        summary,
                        "confirm_replayed_durable",
                    )));
                }
                Ok::<_, &'static str>(None)
            })
            .await;
            match replay {
                Ok(Ok(Some(r))) => return r,
                Ok(Ok(None)) => {}
                _ => {
                    return EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        "database tidak tersedia",
                    );
                }
            }
        }

        // 2. Consume session-bound single-use preview.
        let preview = match self.previews.take_for_confirm(
            &req.preview_id,
            session_id,
            Instant::now(),
            self.clock.now(),
        ) {
            Ok(p) => p,
            Err(err) => {
                return EngineResponse::err(
                    err.status(),
                    err.code(),
                    format!("preview ditolak: {}", err.code()),
                );
            }
        };

        if preview.assessment.decision != ManualOrderDecision::Allowed
            || !preview.rejections.is_empty()
        {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "preview_rejected",
                "preview berstatus ditolak dan tidak dapat dikonfirmasi",
            );
        }

        // Verify bound hashes and any optional echoed parameters.
        if !constant_time_eq(
            req.verdict_hash_sha256.as_bytes(),
            preview.effective_verdict_hash_sha256.as_bytes(),
        ) || !constant_time_eq(
            req.warnings_hash_sha256.as_bytes(),
            preview.effective_warnings_hash_sha256.as_bytes(),
        ) {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "preview_tampered",
                "hash verdict atau peringatan tidak cocok dengan preview",
            );
        }
        if req
            .symbol
            .as_deref()
            .is_some_and(|s| !s.trim().eq_ignore_ascii_case(&preview.params.symbol))
            || req.direction.is_some_and(|d| d != preview.params.direction)
            || req
                .volume_lots
                .is_some_and(|v| v != preview.params.volume_lots)
            || req
                .entry_worst
                .is_some_and(|p| p != preview.params.entry_worst)
            || req.stop_loss.is_some_and(|s| s != preview.params.stop_loss)
            || (req.take_profit.is_some() && req.take_profit != preview.params.take_profit)
        {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "preview_tampered",
                "parameter order tidak cocok dengan preview yang dikonfirmasi",
            );
        }
        if !preview.warnings.is_empty() && !req.acknowledge_warnings {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "warnings_not_acknowledged",
                "order memiliki peringatan risiko; konfirmasi pembacaan peringatan wajib bernilai true",
            );
        }

        // 3. Serialize broker mutation per account (kill switch never touches this lock!).
        let _broker_guard = self.broker_serial_lock.lock().await;

        let db_path = self.db_path.clone();
        let config = self.config.clone();
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let quote_feed = self.quote_feed.clone();
        let health = self
            .health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let latest_snapshot = Arc::clone(&self.latest_snapshot);
        let actor = format!("user:{device_id}");
        let client_request_key = req.client_request_key.clone();
        let stage_hook = self.stage_hook_handle();

        let outcome = tokio::task::spawn_blocking(move || {
            let mut store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS)
                .map_err(|e| EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    format!("database tidak tersedia: {e}"),
                ))?;

            // Re-read fresh broker snapshot & live quote & DB state immediately before minting token.
            // A7/A8: capture snapshot observation time before broker call, snapshot quotes once,
            // then read now_utc.
            let snap_obs = clock.now();
            let latency_start = Instant::now();
            let snap_res = adapter.snapshot().map(|s| (snap_obs, s));
            let broker_latency = latency_start.elapsed();
            if broker_latency_exceeded(broker_latency, config.max_broker_latency_ms) {
                return Err(EngineResponse::err(
                    StatusCode::CONFLICT,
                    "broker_latency_exceeded",
                    format!(
                        "pembacaan akun broker {} ms melewati ambang {} ms; order baru ditahan",
                        broker_latency.as_millis(),
                        config.max_broker_latency_ms
                    ),
                ));
            }
            if let Ok((obs, ref s)) = snap_res {
                if let Ok(mut slot) = latest_snapshot.lock() {
                    *slot = Some((obs, s.clone()));
                }
            }
            let quote_snap = quote_feed.snapshot();
            let now_utc = clock.now();
            let reassessed = assess_ticket_honestly_with_quotes(
                &store,
                &config,
                &quote_snap,
                &health,
                snap_res.as_ref().ok().map(|(t, s)| (*t, s)),
                &preview.params,
                now_utc,
            );

            // Reject with 0 broker mutations if anything changed since preview!
            if reassessed.decision != ManualOrderDecision::Allowed
                || reassessed.effective_verdict_hash_sha256 != preview.effective_verdict_hash_sha256
                || reassessed.effective_warnings_hash_sha256 != preview.effective_warnings_hash_sha256
            {
                let mut body = serde_json::json!({
                    "error": "preview_changed_repreview_required",
                    "message": "verdict, peringatan, atau kondisi akun berubah sejak preview; lihat preview baru",
                    "decision": reassessed.decision.as_str(),
                    "rejections": reassessed.rejections,
                    "warnings": warnings_display_json(&reassessed.warnings),
                    "verdict_hash_sha256": reassessed.effective_verdict_hash_sha256,
                    "warnings_hash_sha256": reassessed.effective_warnings_hash_sha256,
                });
                if let Some(q) = &reassessed.quote {
                    body["live_bid"] = serde_json::json!(dec_text(q.bid));
                    body["live_ask"] = serde_json::json!(dec_text(q.ask));
                }
                return Err(EngineResponse {
                    status: StatusCode::CONFLICT,
                    body,
                    audit_result: "rejected",
                    audit_reason: "preview_changed_repreview_required".to_string(),
                    command_audited: false,
                });
            }

            let live_quote = reassessed.quote.ok_or_else(|| {
                EngineResponse::err(
                    StatusCode::CONFLICT,
                    "preview_changed_repreview_required",
                    "kuotasi tidak tersedia saat penilaian ulang",
                )
            })?;
            let live_entry_price = match preview.params.direction {
                OrderDirection::Long => live_quote.ask,
                OrderDirection::Short => live_quote.bid,
            };
            let price_ok = match preview.params.direction {
                OrderDirection::Long => live_entry_price <= preview.params.entry_worst,
                OrderDirection::Short => live_entry_price >= preview.params.entry_worst,
            };
            if !price_ok {
                return Err(EngineResponse::err(
                    StatusCode::CONFLICT,
                    "preview_changed_repreview_required",
                    format!(
                        "harga pasar ({}) melewati harga terburuk yang dikonfirmasi ({})",
                        dec_text(live_entry_price),
                        dec_text(preview.params.entry_worst)
                    ),
                ));
            }

            let norm_symbol = preview.params.symbol.trim().to_ascii_uppercase();
            let constraints = config.constraints_for(&norm_symbol).ok_or_else(|| {
                EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    format!("spesifikasi instrumen '{norm_symbol}' tidak ditemukan"),
                )
            })?;

            // Create durable order_requests row + single-use MANUAL token + submit once!
            fire_hook(&stage_hook, ManualStage::BeforeRecord);
            let new_order = NewOrderRequest {
                order_id: order_id.clone(),
                request_hash_sha256: confirm_fingerprint.clone(),
                account_id: config.account_id.clone(),
                symbol: norm_symbol.clone(),
                direction: preview.params.direction,
                requested_volume: preview.params.volume_lots,
                worst_price: preview.params.entry_worst,
                stop_loss: preview.params.stop_loss,
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: preview.effective_verdict_hash_sha256.clone(),
                warnings_hash_sha256: preview.effective_warnings_hash_sha256.clone(),
                actor: actor.clone(),
            };
            store.create_order_request(&new_order, clock.as_ref()).map_err(|e| {
                EngineResponse::err(
                    StatusCode::CONFLICT,
                    "account_blocked_for_entry",
                    format!("order gagal dicatat: {e}"),
                )
            })?;
            store
                .record_order_assessment_evidence(
                    &order_id,
                    &preview.assessment.verdict_hash_sha256,
                    &preview.assessment.warnings_hash_sha256,
                    &preview.effective_verdict_hash_sha256,
                    &preview.effective_warnings_hash_sha256,
                    clock.as_ref(),
                )
                .map_err(|e| {
                    EngineResponse::err(
                        StatusCode::CONFLICT,
                        "account_blocked_for_entry",
                        format!("bukti penilaian order gagal dicatat: {e}"),
                    )
                })?;
            fire_hook(&stage_hook, ManualStage::AfterRecord);

            let token_id = format!("tok-{}", generate_secret_hex(16));
            let issue_req = IssueAuthorizationTokenRequest {
                token_id: token_id.clone(),
                request_hash_sha256: confirm_fingerprint.clone(),
                account_id: config.account_id.clone(),
                symbol: norm_symbol.clone(),
                direction: preview.params.direction,
                max_volume: preview.params.volume_lots,
                worst_price: preview.params.entry_worst,
                stop_loss: preview.params.stop_loss,
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: preview.effective_verdict_hash_sha256.clone(),
                warnings_hash_sha256: preview.effective_warnings_hash_sha256.clone(),
                actor: actor.clone(),
                ttl_seconds: config.token_ttl_secs,
            };
            let issued_token = match store.issue_authorization_token(&issue_req, clock.as_ref()) {
                Ok(t) => t,
                Err(e) => {
                    let detail = format!("token otorisasi ditolak: {e}");
                    let _ = store.record_order_event(
                        &order_id,
                        OrderLifecycleState::Rejected,
                        OrderEventKind::Transition,
                        None,
                        "token_issue_rejected",
                        &detail,
                        &actor,
                        clock.as_ref(),
                    );
                    return Err(EngineResponse::err(
                        StatusCode::CONFLICT,
                        "account_blocked_for_entry",
                        detail,
                    ));
                }
            };
            fire_hook(&stage_hook, ManualStage::AfterToken);
            let consumption_id = format!("cons-{}", generate_secret_hex(16));
            let side = match preview.params.direction {
                OrderDirection::Long => Side::Buy,
                OrderDirection::Short => Side::Sell,
            };
            let mut open_req = OpenPositionRequest::new(
                norm_symbol,
                side,
                preview.params.volume_lots,
                preview.params.stop_loss,
                live_entry_price,
                constraints,
            );
            if let Some(tp) = preview.params.take_profit {
                open_req = open_req.with_take_profit(tp);
            }

            let submit_res = submit_manual_order(
                &mut store,
                adapter.as_ref(),
                &order_id,
                issued_token,
                &consumption_id,
                open_req,
                config.poll_cfg,
                &actor,
                clock.as_ref(),
            );

            let obs = clock.now();
            if let Ok(snap) = adapter.snapshot() {
                if let Ok(mut slot) = latest_snapshot.lock() {
                    *slot = Some((obs, snap));
                }
            }
            fire_hook(&stage_hook, ManualStage::AfterAccepted);

            match submit_res {
                Ok(OrderSubmissionOutcome::Filled {
                    order_id,
                    broker_position_id,
                    protection,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "order_id": order_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "FILLED",
                        "broker_position_id": broker_position_id,
                        "protection_status": protection.as_str(),
                        "reason_code": "reconcile_verified_filled",
                        "reason_detail": format!("filled position_id={broker_position_id}"),
                    }),
                    "order_filled",
                )),
                Ok(OrderSubmissionOutcome::RejectedBeforeSend {
                    order_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse {
                    status: StatusCode::CONFLICT,
                    body: serde_json::json!({
                        "api_version": "v1",
                        "order_id": order_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "REJECTED",
                        "broker_position_id": serde_json::Value::Null,
                        "protection_status": "NOT_APPLICABLE",
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    audit_result: "rejected",
                    audit_reason: reason_code,
                    command_audited: false,
                }),
                Ok(OrderSubmissionOutcome::Rejected {
                    order_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "order_id": order_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "REJECTED",
                        "broker_position_id": serde_json::Value::Null,
                        "protection_status": "NOT_APPLICABLE",
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    reason_code,
                )),
                Ok(OrderSubmissionOutcome::Unknown {
                    order_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "order_id": order_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "UNKNOWN",
                        "broker_position_id": serde_json::Value::Null,
                        "protection_status": "UNKNOWN",
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    reason_code,
                )),
                Err(e) => {
                    let detail = format!("pengiriman order ditolak: {e}");
                    if let Ok(Some(st)) = store.current_order_state(&order_id) {
                        if matches!(
                            st,
                            OrderLifecycleState::Proposed | OrderLifecycleState::Authorized
                        ) {
                            let _ = store.record_order_event(
                                &order_id,
                                OrderLifecycleState::Rejected,
                                OrderEventKind::Transition,
                                None,
                                "submission_rejected",
                                &detail,
                                &actor,
                                clock.as_ref(),
                            );
                        }
                    }
                    Err(EngineResponse::err(
                        StatusCode::CONFLICT,
                        "account_blocked_for_entry",
                        detail,
                    ))
                }
            }
        })
        .await;

        let resp = match outcome {
            Ok(Ok(r)) | Ok(Err(r)) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task pengiriman order terhenti",
            ),
        };
        self.fire_stage(ManualStage::BeforeResponse);
        resp
    }

    // ── Close position (FR-BOT-29 c: never blocked by kill switch/risk/entry lock) ─

    pub async fn request_close_position(
        self: &Arc<Self>,
        device_id: &str,
        position_id: &str,
        client_request_key: &str,
        volume_lots: Option<Decimal>,
    ) -> EngineResponse {
        if !is_valid_client_request_key(client_request_key) {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "invalid_client_request_key",
                "client_request_key harus 5..=128 karakter [A-Za-z0-9._-~]",
            );
        }
        if let Some(v) = volume_lots {
            if v <= Decimal::ZERO {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "volume_lots harus lebih besar dari 0",
                );
            }
        }
        let close_id = derive_close_id_from_key(&self.config.account_id, client_request_key);
        let payload_hash = sha256_hex(
            format!(
                "aiges.manual_close.v1|{}|{}|{}",
                self.config.account_id,
                position_id,
                volume_lots
                    .map(dec_text)
                    .unwrap_or_else(|| "FULL".to_string())
            )
            .as_bytes(),
        );
        let sf_key = format!("close|{}|{}", self.config.account_id, client_request_key);

        let guard = match self.acquire_singleflight(&sf_key, &payload_hash).await {
            SingleFlight::Leader(guard) => guard,
            SingleFlight::Conflict => {
                return EngineResponse::err(
                    StatusCode::CONFLICT,
                    "idempotency_key_conflict",
                    "client_request_key sama sedang diproses dengan isi berbeda",
                );
            }
            SingleFlight::Follower(status, body) => {
                return EngineResponse {
                    status,
                    body,
                    audit_result: if status == StatusCode::OK {
                        "accepted"
                    } else {
                        "rejected"
                    },
                    audit_reason: "close_replayed_concurrent".to_string(),
                    command_audited: false,
                };
            }
        };

        let this = Arc::clone(self);
        let device_id_owned = device_id.to_string();
        let position_id_owned = position_id.to_string();
        let client_request_key_owned = client_request_key.to_string();
        let handle = tokio::spawn(async move {
            let mut guard = guard;
            let mut resp = this
                .close_position_leader(
                    &device_id_owned,
                    position_id_owned.clone(),
                    client_request_key_owned,
                    volume_lots,
                    close_id,
                )
                .await;
            this.audit_leader_response(
                &device_id_owned,
                "POST /v1/positions/{id}/close",
                &mut resp,
            );
            guard.finish(resp.status, resp.body.clone());
            resp
        });
        match handle.await {
            Ok(resp) => resp,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task close terhenti",
            ),
        }
    }

    async fn close_position_leader(
        &self,
        device_id: &str,
        position_id: String,
        client_request_key: String,
        volume_lots: Option<Decimal>,
        close_id: String,
    ) -> EngineResponse {
        // Durable idempotency check first.
        {
            let db_path = self.db_path.clone();
            let cid = close_id.clone();
            let acc = self.config.account_id.clone();
            let pid = position_id.clone();
            let ck = client_request_key.clone();
            let replay = tokio::task::spawn_blocking(move || {
                let store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS)
                    .map_err(|_| "database_unavailable")?;
                if let Some(existing) = store
                    .get_position_close_request(&cid)
                    .map_err(|_| "database_unavailable")?
                {
                    if existing.account_id != acc
                        || existing.broker_position_id != pid
                        || existing.requested_volume != volume_lots
                    {
                        return Ok(Some(EngineResponse::err(
                            StatusCode::CONFLICT,
                            "idempotency_key_conflict",
                            "client_request_key close sudah dipakai dengan isi berbeda",
                        )));
                    }
                    let (state, op_id, rc, rd) = store
                        .latest_position_close_event(&cid)
                        .map_err(|_| "database_unavailable")?
                        .unwrap_or((
                            PositionCloseState::Submitted,
                            None,
                            "submitted".to_string(),
                            String::new(),
                        ));
                    return Ok(Some(EngineResponse::ok(
                        serde_json::json!({
                            "api_version": "v1",
                            "close_id": cid,
                            "position_id": pid,
                            "client_request_key": ck,
                            "replayed": true,
                            "state": state.as_str(),
                            "operation_id": op_id,
                            "reason_code": rc,
                            "reason_detail": rd,
                        }),
                        "close_replayed_durable",
                    )));
                }
                Ok::<_, &'static str>(None)
            })
            .await;
            match replay {
                Ok(Ok(Some(r))) => return r,
                Ok(Ok(None)) => {}
                _ => {
                    return EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        "database tidak tersedia",
                    );
                }
            }
        }

        let _broker_guard = self.broker_serial_lock.lock().await;
        let db_path = self.db_path.clone();
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let latest_snapshot = Arc::clone(&self.latest_snapshot);
        let account_id = self.config.account_id.clone();
        let poll_cfg = self.config.poll_cfg;
        let actor = format!("user:{device_id}");
        let stage_hook = self.stage_hook_handle();

        let res = tokio::task::spawn_blocking(move || {
            let mut store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS).map_err(|e| {
                EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    format!("database tidak tersedia: {e}"),
                )
            })?;
            fire_hook(&stage_hook, ManualStage::BeforeRecord);
            let req = PositionCloseRequest {
                close_id: close_id.clone(),
                account_id,
                broker_position_id: position_id.clone(),
                requested_volume: volume_lots,
                actor,
            };
            #[cfg(any(test, feature = "test-support"))]
            let out = {
                let bridge = StageBridge {
                    hook: stage_hook.clone(),
                };
                close_manual_position_with_hook(
                    &mut store,
                    adapter.as_ref(),
                    &req,
                    poll_cfg,
                    clock.as_ref(),
                    &bridge,
                )
            };
            #[cfg(not(any(test, feature = "test-support")))]
            let out = crate::orders::close_manual_position(
                &mut store,
                adapter.as_ref(),
                &req,
                poll_cfg,
                clock.as_ref(),
            );
            let obs = clock.now();
            if let Ok(snap) = adapter.snapshot() {
                if let Ok(mut slot) = latest_snapshot.lock() {
                    *slot = Some((obs, snap));
                }
            }
            fire_hook(&stage_hook, ManualStage::AfterAccepted);
            match out {
                Ok(PositionCloseOutcome::Closed {
                    close_id,
                    operation_id,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "close_id": close_id,
                        "position_id": position_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "CLOSED",
                        "operation_id": operation_id,
                        "reason_code": "close_confirmed",
                        "reason_detail": format!("position_id={position_id} closed"),
                    }),
                    "close_confirmed",
                )),
                Ok(PositionCloseOutcome::RejectedBeforeSend {
                    close_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse {
                    status: StatusCode::BAD_REQUEST,
                    body: serde_json::json!({
                        "api_version": "v1",
                        "close_id": close_id,
                        "position_id": position_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "REJECTED",
                        "operation_id": serde_json::Value::Null,
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    audit_result: "rejected",
                    audit_reason: reason_code,
                    command_audited: false,
                }),
                Ok(PositionCloseOutcome::Rejected {
                    close_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "close_id": close_id,
                        "position_id": position_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "REJECTED",
                        "operation_id": serde_json::Value::Null,
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    reason_code,
                )),
                Ok(PositionCloseOutcome::Unknown {
                    close_id,
                    reason_code,
                    reason_detail,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "close_id": close_id,
                        "position_id": position_id,
                        "client_request_key": client_request_key,
                        "replayed": false,
                        "state": "UNKNOWN",
                        "operation_id": serde_json::Value::Null,
                        "reason_code": reason_code,
                        "reason_detail": reason_detail,
                    }),
                    reason_code,
                )),
                Err(e) => Err(EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    format!("close gagal: {e}"),
                )),
            }
        })
        .await;

        let resp = match res {
            Ok(Ok(r)) | Ok(Err(r)) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task close terhenti",
            ),
        };
        self.fire_stage(ManualStage::BeforeResponse);
        resp
    }

    // ── Tighten stop loss (FR-BOT-29 c: never widen/remove, never blocked by KS/risk) ─

    pub async fn request_tighten_stop_loss(
        self: &Arc<Self>,
        device_id: &str,
        position_id: &str,
        client_request_key: &str,
        new_stop_loss: Decimal,
    ) -> EngineResponse {
        if !is_valid_client_request_key(client_request_key) {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "invalid_client_request_key",
                "client_request_key harus 5..=128 karakter [A-Za-z0-9._-~]",
            );
        }
        if new_stop_loss <= Decimal::ZERO {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "stop_loss_not_tighter",
                "new_stop_loss harus lebih besar dari 0 (menghapus SL tidak diizinkan)",
            );
        }
        let key_tag = derive_tighten_key_tag(&self.config.account_id, client_request_key);
        let idem_key = format!("tsl-idem-{}", &key_tag[4..]);
        let canon_sl = dec_text(new_stop_loss);
        let payload_hash = sha256_hex(
            format!(
                "aiges.manual_tighten.v1|{}|{position_id}|{canon_sl}",
                self.config.account_id
            )
            .as_bytes(),
        );
        let sf_key = format!("tighten|{}|{client_request_key}", self.config.account_id);

        let guard = match self.acquire_singleflight(&sf_key, &payload_hash).await {
            SingleFlight::Leader(guard) => guard,
            SingleFlight::Conflict => {
                return EngineResponse::err(
                    StatusCode::CONFLICT,
                    "idempotency_key_conflict",
                    "client_request_key sama sedang diproses dengan isi berbeda",
                );
            }
            SingleFlight::Follower(status, body) => {
                return EngineResponse {
                    status,
                    body,
                    audit_result: if status == StatusCode::OK {
                        "accepted"
                    } else {
                        "rejected"
                    },
                    audit_reason: "tighten_replayed_concurrent".to_string(),
                    command_audited: false,
                };
            }
        };

        let this = Arc::clone(self);
        let device_id_owned = device_id.to_string();
        let position_id_owned = position_id.to_string();
        let client_request_key_owned = client_request_key.to_string();
        let handle = tokio::spawn(async move {
            let mut guard = guard;
            let mut resp = this
                .tighten_stop_loss_leader(
                    &device_id_owned,
                    position_id_owned,
                    client_request_key_owned,
                    new_stop_loss,
                    canon_sl,
                    idem_key,
                )
                .await;
            this.audit_leader_response(
                &device_id_owned,
                "POST /v1/positions/{id}/tighten-stop",
                &mut resp,
            );
            guard.finish(resp.status, resp.body.clone());
            resp
        });
        match handle.await {
            Ok(resp) => resp,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task tighten-stop terhenti",
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn tighten_stop_loss_leader(
        &self,
        device_id: &str,
        position_id: String,
        client_request_key: String,
        new_stop_loss: Decimal,
        canon_sl: String,
        idem_key: String,
    ) -> EngineResponse {
        // Durable idempotency check via append-only position_stop_loss_changes (P21-04-FIX A2).
        {
            let db_path = self.db_path.clone();
            let account_id = self.config.account_id.clone();
            let pid = position_id.clone();
            let ck = client_request_key.clone();
            let csl = canon_sl.clone();
            let replay = tokio::task::spawn_blocking(move || {
                let store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS)
                    .map_err(|_| "database_unavailable")?;
                let rows = store
                    .list_position_stop_loss_changes_for_key(&account_id, &ck)
                    .map_err(|_| "database_unavailable")?;
                let Some(first) = rows.first() else {
                    return Ok::<_, &'static str>(None);
                };
                if first.broker_position_id != pid || dec_text(first.requested_stop_loss) != csl {
                    return Ok(Some(EngineResponse::err(
                        StatusCode::CONFLICT,
                        "idempotency_key_conflict",
                        "client_request_key tighten-stop sudah dipakai dengan isi berbeda",
                    )));
                }
                let latest = rows.last().expect("non-empty rows");
                let (status_str, reason_code) = match latest.state {
                    StopLossChangeState::Confirmed => ("confirmed", latest.reason_code.clone()),
                    StopLossChangeState::Rejected => ("rejected", latest.reason_code.clone()),
                    StopLossChangeState::Requested | StopLossChangeState::Uncertain => {
                        ("unknown", "tighten_outcome_unknown".to_string())
                    }
                };
                Ok(Some(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "position_id": pid,
                        "client_request_key": ck,
                        "replayed": true,
                        "status": status_str,
                        "operation_id": latest.operation_id,
                        "new_stop_loss": csl,
                        "reason_code": reason_code,
                        "reason_detail": "replayed durable tighten-stop outcome",
                    }),
                    "tighten_replayed_durable",
                )))
            })
            .await;
            match replay {
                Ok(Ok(Some(r))) => return r,
                Ok(Ok(None)) => {}
                _ => {
                    return EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        "database tidak tersedia",
                    );
                }
            }
        }

        let _broker_guard = self.broker_serial_lock.lock().await;
        let db_path = self.db_path.clone();
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let latest_snapshot = Arc::clone(&self.latest_snapshot);
        let poll_cfg = self.config.poll_cfg;
        let account_id = self.config.account_id.clone();
        let actor = format!("user:{device_id}");
        let stage_hook = self.stage_hook_handle();

        let res = tokio::task::spawn_blocking(move || {
            let mut store = match open_api_write_store(&db_path, TRADING_DB_BUSY_MS) {
                Ok(s) => s,
                Err(e) => {
                    return EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        format!("database tidak tersedia: {e}"),
                    );
                }
            };
            fire_hook(&stage_hook, ManualStage::BeforeRecord);
            let snap_obs = clock.now();
            let snap = match adapter.snapshot() {
                Ok(s) => s,
                Err(e) => {
                    return EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "broker_unavailable",
                        format!("gagal membaca snapshot broker: {e}"),
                    );
                }
            };
            if let Ok(mut slot) = latest_snapshot.lock() {
                *slot = Some((snap_obs, snap.clone()));
            }
            let Some(pos) = snap
                .positions
                .iter()
                .find(|p| p.position_id == position_id && p.state == PositionState::Open)
            else {
                return EngineResponse::err(
                    StatusCode::NOT_FOUND,
                    "position_not_found",
                    format!("posisi '{position_id}' tidak ditemukan atau sudah tertutup"),
                );
            };
            let Some((sl_order_id, current_sl)) = find_active_sltp_order(&snap, &position_id)
            else {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "stop_loss_not_tighter",
                    format!(
                        "posisi '{position_id}' tidak memiliki order SL aktif untuk diperketat"
                    ),
                );
            };
            let strictly_tighter = match pos.direction {
                Side::Buy => new_stop_loss > current_sl,
                Side::Sell => new_stop_loss < current_sl,
            };
            if !strictly_tighter {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "stop_loss_not_tighter",
                    format!(
                        "SL baru ({canon_sl}) tidak memperketat SL sekarang ({}) untuk arah {:?}",
                        dec_text(current_sl),
                        pos.direction
                    ),
                );
            }

            // Persist REQUESTED before invoking the broker mutation.
            if let Err(e) = store.append_position_stop_loss_change(
                &account_id,
                &position_id,
                &client_request_key,
                &sl_order_id,
                new_stop_loss,
                current_sl,
                StopLossChangeState::Requested,
                None,
                "tighten_requested",
                &format!(
                    "request tighten from {} to {canon_sl}",
                    dec_text(current_sl)
                ),
                &actor,
                clock.as_ref(),
            ) {
                return EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    format!("gagal mencatat niat tighten-stop: {e}"),
                );
            }
            fire_hook(&stage_hook, ManualStage::AfterRecord);
            fire_hook(&stage_hook, ManualStage::AfterToken);

            let out = tighten_manual_stop_loss(
                adapter.as_ref(),
                &sl_order_id,
                new_stop_loss,
                pos.direction,
                current_sl,
                &idem_key,
            );
            let (status_str, op_id, reason_code, reason_detail, change_state) = match out {
                Ok(MutationOutcome::Accepted { operation_id, .. }) => {
                    let final_state = poll_op_once(adapter.as_ref(), &operation_id, poll_cfg);
                    match final_state {
                        Ok(OperationState::Confirmed) => (
                            "confirmed",
                            Some(operation_id),
                            "stop_loss_tightened",
                            format!(
                                "SL diperketat dari {} menjadi {canon_sl}",
                                dec_text(current_sl)
                            ),
                            StopLossChangeState::Confirmed,
                        ),
                        Ok(OperationState::Rejected | OperationState::Failed) => (
                            "rejected",
                            Some(operation_id),
                            "broker_rejected",
                            "broker menolak perketat SL".to_string(),
                            StopLossChangeState::Rejected,
                        ),
                        Ok(OperationState::Pending) | Err(_) => (
                            "unknown",
                            Some(operation_id),
                            "tighten_outcome_unknown",
                            "status perketat SL belum pasti; periksa snapshot".to_string(),
                            StopLossChangeState::Uncertain,
                        ),
                    }
                }
                Ok(MutationOutcome::Rejected { code, message }) => (
                    "rejected",
                    None,
                    "broker_rejected",
                    format!("broker menolak ({code}): {message}"),
                    StopLossChangeState::Rejected,
                ),
                Ok(MutationOutcome::Unknown { reason }) => (
                    "unknown",
                    None,
                    "tighten_outcome_unknown",
                    format!("status perketat SL tidak pasti: {reason}"),
                    StopLossChangeState::Uncertain,
                ),
                Err(e) => (
                    "rejected",
                    None,
                    "broker_rejected",
                    format!("adapter menolak perketat SL: {e}"),
                    StopLossChangeState::Rejected,
                ),
            };

            if let Err(e) = store.append_position_stop_loss_change(
                &account_id,
                &position_id,
                &client_request_key,
                &sl_order_id,
                new_stop_loss,
                current_sl,
                change_state,
                op_id.as_deref(),
                reason_code,
                &reason_detail,
                &actor,
                clock.as_ref(),
            ) {
                return EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    format!("gagal mencatat hasil tighten-stop: {e}"),
                );
            }
            let snap2_obs = clock.now();
            if let Ok(snap2) = adapter.snapshot() {
                if let Ok(mut slot) = latest_snapshot.lock() {
                    *slot = Some((snap2_obs, snap2));
                }
            }
            fire_hook(&stage_hook, ManualStage::AfterAccepted);

            EngineResponse::ok(
                serde_json::json!({
                    "api_version": "v1",
                    "position_id": position_id,
                    "client_request_key": client_request_key,
                    "replayed": false,
                    "status": status_str,
                    "operation_id": op_id,
                    "new_stop_loss": canon_sl,
                    "reason_code": reason_code,
                    "reason_detail": reason_detail,
                }),
                reason_code,
            )
        })
        .await;

        let resp = match res {
            Ok(r) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task tighten-stop terhenti",
            ),
        };
        self.fire_stage(ManualStage::BeforeResponse);
        resp
    }

    // ── Entry activate/deactivate, resolve UNKNOWN, acknowledge position ───

    pub async fn set_entry_active(
        &self,
        device_id: &str,
        activate: bool,
        reason: &str,
    ) -> EngineResponse {
        let reason = match validate_non_empty_text("reason", reason) {
            Ok(r) => r,
            Err(_) => {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "reason tidak boleh kosong",
                );
            }
        };
        let db_path = self.db_path.clone();
        let account_id = self.config.account_id.clone();
        let max_age = self.config.max_reconcile_age_secs;
        let run_id = self.engine_run_id.clone();
        let clock = Arc::clone(&self.clock);
        let actor = format!("user:{device_id}");

        let res = tokio::task::spawn_blocking(move || {
            let mut store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS).map_err(|_| {
                EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    "database tidak tersedia",
                )
            })?;
            let action_res = if activate {
                store.activate_entry(
                    &account_id,
                    AuthorizationOrigin::Manual,
                    &actor,
                    &reason,
                    clock.as_ref(),
                )
            } else {
                store.deactivate_entry(
                    &account_id,
                    AuthorizationOrigin::Manual,
                    &actor,
                    &reason,
                    clock.as_ref(),
                )
            };
            action_res.map_err(|e| {
                EngineResponse::err(StatusCode::CONFLICT, "entry_action_failed", e.to_string())
            })?;
            // P15-03-A3: now is taken after the read snapshot is fixed.
            let status = store
                .read_at_snapshot_then_now(clock.as_ref(), |store, now| {
                    store.query_account_safety_status(&account_id, now, max_age)
                })
                .and_then(|(status, _)| status)
                .map_err(|e| {
                    EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        e.to_string(),
                    )
                })?;
            Ok(EngineResponse::ok(
                serde_json::json!({
                    "api_version": "v1",
                    "action": if activate { "ACTIVATE" } else { "DEACTIVATE" },
                    "account_id": account_id,
                    "engine_run_id": run_id,
                    "actor": actor,
                    "entry_allowed": status.entry_allowed,
                    "entry_block_reason": status.entry_block_reason,
                    "status": status,
                }),
                if activate {
                    "entry_activated"
                } else {
                    "entry_deactivated"
                },
            ))
        })
        .await;

        match res {
            Ok(Ok(r)) | Ok(Err(r)) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task entry terhenti",
            ),
        }
    }

    pub async fn resolve_unknown(
        &self,
        device_id: &str,
        id: &str,
        target: &str,
        choice: &str,
        broker_position_id: Option<String>,
        reason: &str,
    ) -> EngineResponse {
        let reason = match validate_non_empty_text("reason", reason) {
            Ok(r) => r,
            Err(_) => {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "reason tidak boleh kosong",
                );
            }
        };
        if validate_safe_id("id", id).is_err() {
            return EngineResponse::err(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "id tidak valid",
            );
        }

        let _broker_guard = self.broker_serial_lock.lock().await;
        let db_path = self.db_path.clone();
        let adapter = Arc::clone(&self.adapter);
        let clock = Arc::clone(&self.clock);
        let latest_snapshot = Arc::clone(&self.latest_snapshot);
        let min_elapsed = self.config.min_unknown_resolution_secs;
        let actor = format!("user:{device_id}");
        let id = id.to_string();
        let target = target.to_string();
        let choice = choice.to_string();

        let res = tokio::task::spawn_blocking(move || {
            let mut store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS).map_err(|_| {
                EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    "database tidak tersedia",
                )
            })?;
            let observed_at = clock.now();
            let snapshot = adapter.snapshot().map_err(|e| {
                EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "broker_unavailable",
                    format!("gagal membaca snapshot broker: {e}"),
                )
            })?;
            if let Ok(mut slot) = latest_snapshot.lock() {
                *slot = Some((observed_at, snapshot.clone()));
            }
            let req = match target.as_str() {
                "order" => {
                    let parsed_choice = match choice.as_str() {
                        "filled" => {
                            let Some(pid) = broker_position_id else {
                                return Err(EngineResponse::err(
                                    StatusCode::BAD_REQUEST,
                                    "invalid_request",
                                    "broker_position_id wajib untuk choice=filled",
                                ));
                            };
                            UserUnknownOrderChoice::Filled {
                                broker_position_id: pid,
                            }
                        }
                        "not_filled" => UserUnknownOrderChoice::NotFilled,
                        _ => {
                            return Err(EngineResponse::err(
                                StatusCode::BAD_REQUEST,
                                "invalid_request",
                                "choice harus 'filled' atau 'not_filled'",
                            ));
                        }
                    };
                    ResolveUnknownByUserRequest::Order(ResolveUnknownOrderByUserRequest {
                        order_id: id.clone(),
                        choice: parsed_choice,
                        actor_origin: AuthorizationOrigin::Manual,
                        actor: actor.clone(),
                        reason_detail: reason,
                        snapshot_observed_at: observed_at,
                        min_elapsed_since_submit_secs: min_elapsed,
                    })
                }
                "close" => {
                    let parsed_choice = match choice.as_str() {
                        "closed" => UserUnknownCloseChoice::Closed,
                        "not_closed" => UserUnknownCloseChoice::NotClosed,
                        _ => {
                            return Err(EngineResponse::err(
                                StatusCode::BAD_REQUEST,
                                "invalid_request",
                                "choice harus 'closed' atau 'not_closed'",
                            ));
                        }
                    };
                    ResolveUnknownByUserRequest::Close(ResolveUnknownCloseByUserRequest {
                        close_id: id.clone(),
                        choice: parsed_choice,
                        actor_origin: AuthorizationOrigin::Manual,
                        actor: actor.clone(),
                        reason_detail: reason,
                        snapshot_observed_at: observed_at,
                        min_elapsed_since_submit_secs: min_elapsed,
                    })
                }
                _ => {
                    return Err(EngineResponse::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_request",
                        "target harus 'order' atau 'close'",
                    ));
                }
            };

            match resolve_unknown_by_user(&mut store, &req, &snapshot, clock.as_ref()) {
                Ok(UserResolutionOutcome::OrderFilled {
                    order_id,
                    broker_position_id,
                    protection,
                }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "target": "order",
                        "id": order_id,
                        "outcome": "filled",
                        "broker_position_id": broker_position_id,
                        "protection_status": protection.as_str(),
                        "actor": actor,
                    }),
                    "user_resolved_filled",
                )),
                Ok(UserResolutionOutcome::OrderRejected { order_id }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "target": "order",
                        "id": order_id,
                        "outcome": "not_filled",
                        "broker_position_id": serde_json::Value::Null,
                        "protection_status": "NOT_APPLICABLE",
                        "actor": actor,
                    }),
                    "user_resolved_not_filled",
                )),
                Ok(UserResolutionOutcome::CloseClosed { close_id }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "target": "close",
                        "id": close_id,
                        "outcome": "closed",
                        "actor": actor,
                    }),
                    "user_resolved_closed",
                )),
                Ok(UserResolutionOutcome::CloseRejected { close_id }) => Ok(EngineResponse::ok(
                    serde_json::json!({
                        "api_version": "v1",
                        "target": "close",
                        "id": close_id,
                        "outcome": "not_closed",
                        "actor": actor,
                    }),
                    "user_resolved_not_closed",
                )),
                Err(e) => {
                    let msg = e.to_string();
                    let code = if msg.contains("min_elapsed_since_submit_not_met") {
                        "min_elapsed_since_submit_not_met"
                    } else if msg.contains("snapshot_contradicts_choice") {
                        "snapshot_contradicts_choice"
                    } else if msg.contains("not found") {
                        "order_not_found"
                    } else {
                        "resolve_rejected"
                    };
                    let status = if code == "order_not_found" {
                        StatusCode::NOT_FOUND
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    Err(EngineResponse::err(status, code, msg))
                }
            }
        })
        .await;

        match res {
            Ok(Ok(r)) | Ok(Err(r)) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task resolve terhenti",
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn acknowledge_position(
        &self,
        device_id: &str,
        position_id: &str,
        kind: &str,
        direction: OrderDirection,
        volume_lots: Decimal,
        stop_loss: Option<Decimal>,
        reason: &str,
    ) -> EngineResponse {
        let ack_kind = match kind {
            "external" => PositionAckKind::External,
            "divergence" => PositionAckKind::Divergence,
            _ => {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "kind harus 'external' atau 'divergence'",
                );
            }
        };
        let reason = match validate_non_empty_text("reason", reason) {
            Ok(r) => r,
            Err(_) => {
                return EngineResponse::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "reason tidak boleh kosong",
                );
            }
        };
        let db_path = self.db_path.clone();
        let account_id = self.config.account_id.clone();
        let max_age = self.config.max_reconcile_age_secs;
        let clock = Arc::clone(&self.clock);
        let pid = position_id.to_string();
        let actor = format!("user:{device_id}");
        let kind_str = kind.to_string();

        let res = tokio::task::spawn_blocking(move || {
            let mut store = open_api_write_store(&db_path, TRADING_DB_BUSY_MS).map_err(|_| {
                EngineResponse::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    "database tidak tersedia",
                )
            })?;
            let req = PositionAckRequest {
                account_id: account_id.clone(),
                broker_position_id: pid.clone(),
                kind: ack_kind,
                direction,
                volume: volume_lots,
                stop_loss,
                origin: AuthorizationOrigin::Manual,
                actor: actor.clone(),
                reason_detail: reason,
            };
            store
                .acknowledge_broker_position(&req, clock.as_ref())
                .map_err(|e| {
                    EngineResponse::err(
                        StatusCode::BAD_REQUEST,
                        "acknowledge_rejected",
                        e.to_string(),
                    )
                })?;
            // P15-03-A3: now is taken after the read snapshot is fixed.
            let status = store
                .read_at_snapshot_then_now(clock.as_ref(), |store, now| {
                    store.query_account_safety_status(&account_id, now, max_age)
                })
                .and_then(|(status, _)| status)
                .map_err(|e| {
                    EngineResponse::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "database_unavailable",
                        e.to_string(),
                    )
                })?;
            Ok(EngineResponse::ok(
                serde_json::json!({
                    "api_version": "v1",
                    "position_id": pid,
                    "kind": kind_str,
                    "account_id": account_id,
                    "actor": actor,
                    "status": status,
                }),
                "position_acknowledged",
            ))
        })
        .await;

        match res {
            Ok(Ok(r)) | Ok(Err(r)) => r,
            Err(_) => EngineResponse::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "task acknowledge terhenti",
            ),
        }
    }

    // ── Singleflight helpers ───────────────────────────────────────────────

    async fn acquire_singleflight(&self, key: &str, payload_hash: &str) -> SingleFlight {
        let mut rx = {
            let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(key) {
                if existing.payload_hash != payload_hash {
                    return SingleFlight::Conflict;
                }
                existing.rx.clone()
            } else {
                let (tx, rx) = watch::channel(None);
                let entry_id = self.next_inflight_id.fetch_add(1, Ordering::SeqCst);
                map.insert(
                    key.to_string(),
                    InFlightEntry {
                        entry_id,
                        payload_hash: payload_hash.to_string(),
                        rx,
                    },
                );
                return SingleFlight::Leader(SingleFlightGuard {
                    inflight: Arc::clone(&self.inflight),
                    key: key.to_string(),
                    entry_id,
                    tx: Some(tx),
                });
            }
        };
        loop {
            if let Some((status, body)) = rx.borrow().clone() {
                return SingleFlight::Follower(status, body);
            }
            if rx.changed().await.is_err() {
                return SingleFlight::Follower(
                    StatusCode::SERVICE_UNAVAILABLE,
                    serde_json::json!({
                        "error": "internal_error",
                        "message": "permintaan paralel terhenti sebelum selesai",
                    }),
                );
            }
        }
    }

    fn audit_leader_response(&self, device_id: &str, label: &str, resp: &mut EngineResponse) {
        let _ = append_api_command_event(
            &self.db_path,
            self.clock.now(),
            device_id,
            label,
            resp.audit_result,
            &resp.audit_reason,
        );
        resp.command_audited = true;
    }
}

enum SingleFlight {
    Leader(SingleFlightGuard),
    Follower(StatusCode, serde_json::Value),
    Conflict,
}

// ── Honest assessment wrapper (assess_manual_order called verbatim) ────────

/// Builds honest `OrderConditions`, calls `assess_manual_order` untouched, appends explicit
/// `CannotCompute` warnings for missing economic calendar and explicit rejections for entry
/// lock / quote / spread failures, and computes effective verdict/warnings SHA-256 hashes.
pub fn assess_ticket_honestly(
    store: &SqliteMarketStore,
    config: &ManualTradingConfig,
    quote_feed: &QuoteFeedStore,
    health: &OperationalHealth,
    snapshot: Option<(DateTime<Utc>, &TradingSnapshot)>,
    params: &PreviewOrderParams,
    now_utc: DateTime<Utc>,
) -> EffectiveAssessment {
    let quote_snap = quote_feed.snapshot();
    assess_ticket_honestly_with_quotes(
        store,
        config,
        &quote_snap,
        health,
        snapshot,
        params,
        now_utc,
    )
}

pub fn assess_ticket_honestly_with_quotes(
    store: &SqliteMarketStore,
    config: &ManualTradingConfig,
    quote_snap: &QuoteFeedSnapshot,
    health: &OperationalHealth,
    snapshot: Option<(DateTime<Utc>, &TradingSnapshot)>,
    params: &PreviewOrderParams,
    now_utc: DateTime<Utc>,
) -> EffectiveAssessment {
    let norm_symbol = params.symbol.trim().to_ascii_uppercase();
    let max_spread = config.spread_limits.max_spread_for(&norm_symbol);
    let quote_res = quote_snap.validate_live_quote(
        &norm_symbol,
        now_utc,
        config.max_quote_age_secs,
        max_spread,
    );

    let ws_connected = quote_snap.status_connected();
    let ks_report = store
        .query_kill_switch_status_fail_closed(&KillSwitchScope::Account(config.account_id.clone()));
    let safety = store.query_account_safety_status(
        &config.account_id,
        now_utc,
        config.max_reconcile_age_secs,
    );
    let blocking_orders = store
        .count_blocking_orders_for_account(&config.account_id)
        .unwrap_or((1, 1));
    let blocking_closes = [
        PositionCloseState::Unknown,
        PositionCloseState::Submitted,
        PositionCloseState::Acknowledged,
    ]
    .iter()
    .any(|st| {
        !store
            .list_closes_in_state_for_account(&config.account_id, *st)
            .unwrap_or_else(|_| vec!["error".to_string()])
            .is_empty()
    });

    let kill_switch_state = if ks_report.effective_active {
        ConditionState::Unhealthy
    } else {
        ConditionState::Healthy
    };

    let (
        equity_valid,
        exposure_valid,
        account_equity,
        account_margin,
        open_positions_vec,
        snap_time,
    ) = match snapshot {
        Some((obs_at, snap)) => {
            let eq = snap.account_state.equity;
            let mu = snap.account_state.used_margin;
            let fresh = obs_at <= now_utc
                && (now_utc - obs_at).num_seconds() <= config.max_account_snapshot_age_secs;
            let eq_ok = if eq > Decimal::ZERO && mu >= Decimal::ZERO && fresh {
                ConditionState::Healthy
            } else {
                ConditionState::Unhealthy
            };
            let mut exp_ok = ConditionState::Healthy;
            let mut positions = Vec::new();
            for pos in snap
                .positions
                .iter()
                .filter(|p| p.state == PositionState::Open)
            {
                let Some(spec) = config.spec_for(&pos.instrument) else {
                    exp_ok = ConditionState::Unhealthy;
                    continue;
                };
                let sl = effective_broker_stop_loss(snap, &pos.position_id);
                let (bid, ask, q_ts) = quote_snap
                    .latest(&pos.instrument)
                    .map(|q| (q.bid, q.ask, q.received_at_utc))
                    .unwrap_or_else(|| {
                        let op = pos.open_price.unwrap_or(Decimal::ZERO);
                        (op, op, obs_at)
                    });
                positions.push(ManualPosition {
                    position_id: pos.position_id.clone(),
                    risk: OpenPositionRisk {
                        canonical_instrument: spec.canonical_instrument.clone(),
                        asset_class: spec.asset_class,
                        base_currency: spec.base_currency.clone(),
                        quote_currency: spec.quote_currency.clone(),
                        direction: side_to_risk_direction(pos.direction),
                        lot_size: pos.volume,
                        contract_size: spec.contract_size,
                        entry_price: pos.open_price.unwrap_or(Decimal::ZERO),
                        current_bid: bid,
                        current_ask: ask,
                        quote_as_of_utc: q_ts,
                        quote_max_age_seconds: config.max_quote_age_secs,
                        stop_loss: sl,
                        max_holding_horizon_seconds: config.max_holding_horizon_secs,
                        venue_id: None,
                    },
                });
            }
            (eq_ok, exp_ok, eq, mu, positions, obs_at)
        }
        None => (
            ConditionState::Unknown,
            ConditionState::Unknown,
            Decimal::ZERO,
            Decimal::ZERO,
            Vec::new(),
            now_utc - chrono::Duration::seconds(config.max_account_snapshot_age_secs + 1),
        ),
    };

    let equity_valid = health.equity_valid_override.unwrap_or(equity_valid);
    let exposure_valid = health.exposure_valid_override.unwrap_or(exposure_valid);
    let price_fresh = if quote_res.is_ok() {
        ConditionState::Healthy
    } else {
        ConditionState::Unhealthy
    };
    let provider_healthy = health.provider_healthy_override.unwrap_or(match snapshot {
        Some(_) => ConditionState::Healthy,
        None => ConditionState::Unknown,
    });
    let provider_connected = health
        .provider_connected_override
        .unwrap_or(if ws_connected {
            ConditionState::Healthy
        } else {
            ConditionState::Unhealthy
        });
    let reconciliation_ok = match &safety {
        Ok(st) => {
            let rec_fresh = st.latest_reconciliation_observed_at.is_some_and(|obs| {
                obs <= now_utc && (now_utc - obs).num_seconds() <= config.max_reconcile_age_secs
            });
            if st.drawdown_limits_configured
                && st.latest_reconciliation_status == Some(ReconciliationStatus::Clean)
                && st.latest_reconciliation_run_id.is_some()
                && st.latest_reconciliation_run_id == st.latest_engine_run_id
                && rec_fresh
            {
                ConditionState::Healthy
            } else {
                ConditionState::Unhealthy
            }
        }
        Err(_) => ConditionState::Unknown,
    };
    let bridge_heartbeat = health.heartbeat_state(now_utc);
    let order_status_known = if blocking_orders.0 == 0 && blocking_orders.1 == 0 && !blocking_closes
    {
        ConditionState::Healthy
    } else {
        ConditionState::Unhealthy
    };

    let conditions = OrderConditions {
        kill_switch: kill_switch_state,
        equity_valid,
        exposure_valid,
        price_fresh,
        provider_healthy,
        provider_connected,
        reconciliation_ok,
        bridge_heartbeat,
        license_allows_entry: health.license_allows_entry,
        order_status_known,
    };

    let trading_day = now_utc.date_naive();
    let trading_day_str = trading_day.format("%Y-%m-%d").to_string();
    let equity_day_start = store
        .latest_daily_equity_baseline(&config.account_id, &trading_day_str)
        .ok()
        .flatten()
        .unwrap_or(account_equity);

    let account_state = ManualAccountState {
        account_id: config.account_id.clone(),
        account_currency: config.account_currency.clone(),
        equity_now: account_equity,
        equity_day_start,
        margin_used: account_margin,
        open_positions: open_positions_vec,
        as_of_utc: snap_time,
        max_age_seconds: config.max_account_snapshot_age_secs,
        trading_day,
        daily_stop: DailyStopState::new(trading_day),
    };

    let instrument_spec = config.spec_for(&norm_symbol).cloned().unwrap_or_else(|| {
        // Explicit invalid placeholder so assess_manual_order rejects with InvalidParameter.
        InstrumentRiskSpec {
            canonical_instrument: "INVALID_MISSING_SPEC".to_string(),
            asset_class: MarketClass::Forex,
            base_currency: None,
            quote_currency: config.account_currency.clone(),
            contract_size: Decimal::ZERO,
            tick_size: Decimal::ZERO,
            lot_min: Decimal::ZERO,
            lot_step: Decimal::ZERO,
            margin_requirement_rate: Decimal::ZERO,
        }
    });
    let max_volume = config.volume_max_for(&norm_symbol);

    let manual_quote = quote_res.as_ref().ok().map(|q| ManualQuote {
        canonical_instrument: norm_symbol.clone(),
        bid: q.bid,
        ask: q.ask,
        as_of_utc: q.received_at_utc,
        max_age_seconds: config.max_quote_age_secs,
    });

    let market_ctx = ManualMarketContext {
        instrument_spec,
        quote: manual_quote,
        rules: config.rules.clone(),
        cost_models: config.cost_models.clone(),
        gap_profiles: config.gap_profiles.clone(),
        calendars: config.calendars.clone(),
        fx_rates: config.fx_rates.clone(),
        conditions,
        event: config.event_context.clone(),
        mode: config.gap_mode,
        max_holding_horizon_seconds: config.max_holding_horizon_secs,
        venue_id: None,
    };

    let ticket = ManualOrderTicket {
        kind: ManualOrderKind::Open {
            canonical_instrument: norm_symbol.clone(),
            direction: order_to_risk_direction(params.direction),
            volume_lots: params.volume_lots,
            entry_worst: params.entry_worst,
            stop_loss: params.stop_loss,
            take_profit: params.take_profit,
        },
        decision_time: now_utc,
    };

    // Call the audited pure risk assessment function verbatim!
    let assessment = assess_manual_order(&ticket, &account_state, &market_ctx);

    let mut warnings = assessment.warnings.clone();
    let mut rejections = assessment.rejections.clone();

    // Missing data honesty: economic calendar absent => explicit CannotCompute warning.
    if !config.economic_calendar_available {
        warnings.push(ManualOrderWarning {
            limit: LimitCode::EventLockout,
            kind: WarningKind::CannotCompute,
            current_value: None,
            limit_value: None,
            message: "kalender ekonomi tidak tersedia: tidak bisa dihitung (tidak dianggap aman)"
                .to_string(),
        });
    }

    // Specific quote/spread rejection reason (FR-RISK-08).
    if let Err(qerr) = &quote_res {
        let msg = qerr.message();
        if !rejections.iter().any(|r| r.message == msg) {
            rejections.push(ManualOrderRejection {
                code: RejectionCode::PriceStale,
                message: msg,
            });
        }
    }

    // Startup/restart entry lock (FR-BOT-09, Kriteria 7).
    match &safety {
        Ok(st) if !st.entry_active_for_current_run || !st.entry_allowed => {
            let reason = st
                .entry_block_reason
                .as_deref()
                .unwrap_or("entry_not_active_for_current_run");
            let detail = st
                .entry_block_detail
                .as_deref()
                .unwrap_or("entry terkunci sampai diaktifkan pengguna");
            rejections.push(ManualOrderRejection {
                code: RejectionCode::ReconciliationMismatch,
                message: format!("entry terkunci ({reason}): {detail}"),
            });
        }
        Err(e) => {
            rejections.push(ManualOrderRejection {
                code: RejectionCode::ReconciliationMismatch,
                message: format!("status keamanan akun tidak terbaca (fail-closed): {e}"),
            });
        }
        Ok(_) => {}
    }

    // P21-04-FIX A5: maximum volume must come from the instrument specification.
    match max_volume {
        Some(max) if params.volume_lots > max => {
            rejections.push(ManualOrderRejection {
                code: RejectionCode::InvalidParameter,
                message: format!(
                    "volume_lots {} melebihi volume maksimum spesifikasi {}",
                    dec_text(params.volume_lots),
                    dec_text(max)
                ),
            });
        }
        None => {
            rejections.push(ManualOrderRejection {
                code: RejectionCode::InvalidParameter,
                message: format!(
                    "volume maksimum untuk '{norm_symbol}' tidak tersedia di spesifikasi"
                ),
            });
        }
        Some(_) => {}
    }

    let decision = if rejections.is_empty() && assessment.is_allowed() {
        ManualOrderDecision::Allowed
    } else {
        ManualOrderDecision::Rejected
    };

    let (eff_verdict_hash, eff_warnings_hash) = compute_effective_hashes(
        &config.account_id,
        &norm_symbol,
        params,
        &assessment,
        decision,
        &warnings,
        &rejections,
    );

    EffectiveAssessment {
        assessment,
        quote: quote_res.ok(),
        decision,
        warnings,
        rejections,
        effective_verdict_hash_sha256: eff_verdict_hash,
        effective_warnings_hash_sha256: eff_warnings_hash,
    }
}

fn warnings_display_json(warnings: &[ManualOrderWarning]) -> Vec<serde_json::Value> {
    warnings
        .iter()
        .map(|w| {
            serde_json::json!({
                "limit": w.limit.as_str(),
                "kind": w.kind.as_str(),
                "current_value": w.current_value.map(display_2dp),
                "limit_value": w.limit_value.map(display_2dp),
                "message": w.message,
            })
        })
        .collect()
}

fn compute_effective_hashes(
    account_id: &str,
    norm_symbol: &str,
    params: &PreviewOrderParams,
    assessment: &ManualOrderAssessment,
    decision: ManualOrderDecision,
    warnings: &[ManualOrderWarning],
    rejections: &[ManualOrderRejection],
) -> (String, String) {
    // P21-04-FIX A3: hash exactly what the user sees: order parameters, decision,
    // warning (limit, kind, displayed values), nearest event, rules/cost versions,
    // and money/percent numbers rounded to 2 decimals as displayed by the API.
    // Message text is deliberately excluded.
    let mut w_text = format!(
        "aiges.manual_ticket.warnings.v2\ncount={}\n",
        warnings.len()
    );
    for w in warnings {
        w_text.push_str(&format!(
            "{}|{}|{}|{}\n",
            w.limit.as_str(),
            w.kind.as_str(),
            display_opt_2dp(w.current_value),
            display_opt_2dp(w.limit_value),
        ));
    }
    let eff_warnings_hash = sha256_hex(w_text.as_bytes());

    let nearest_event = assessment
        .nearest_event
        .as_ref()
        .map(|e| format!("{}@{}", e.label, e.at_utc.to_rfc3339()))
        .unwrap_or_else(|| "-".to_string());
    let mut v_text = format!(
        "aiges.manual_ticket.verdict.v2\naccount={account_id}\nsymbol={norm_symbol}\ndir={}\nvol={}\nworst={}\nsl={}\ntp={}\ndecision={}\nplanned_risk={}\nstressed_risk={}\nmargin_required={}\nmargin_utilization_after_pct={}\nnet_rr={}\nsl_loss_money={}\nsl_loss_pct_equity={}\nnearest_event={nearest_event}\nrules_version={}\nrules_status={}\ncost_model_version={}\ncost_model_status={}\nrej_count={}\n",
        params.direction.as_str(),
        dec_text(params.volume_lots),
        dec_text(params.entry_worst),
        dec_text(params.stop_loss),
        params
            .take_profit
            .map(dec_text)
            .unwrap_or_else(|| "-".to_string()),
        decision.as_str(),
        display_opt_2dp(assessment.planned_risk),
        display_opt_2dp(assessment.stressed_risk),
        display_opt_2dp(assessment.margin_required),
        display_opt_2dp(assessment.margin_utilization_after_pct),
        display_opt_2dp(assessment.net_rr),
        display_opt_2dp(assessment.sl_loss_money),
        display_opt_2dp(assessment.sl_loss_pct_equity),
        assessment.rules_version,
        assessment.rules_status,
        assessment
            .cost_model_version
            .as_deref()
            .unwrap_or("-"),
        assessment.cost_model_status,
        rejections.len()
    );
    for r in rejections {
        v_text.push_str(&format!("{}\n", r.code.as_str()));
    }
    let eff_verdict_hash = sha256_hex(v_text.as_bytes());
    (eff_verdict_hash, eff_warnings_hash)
}

// ── Helper functions ───────────────────────────────────────────────────────

fn dec_text(value: Decimal) -> String {
    decimal_to_canonical_text(&value)
}

fn fire_hook(hook: &Option<Arc<dyn ManualStageHook>>, stage: ManualStage) {
    if let Some(h) = hook {
        h.on_stage(stage);
    }
}

fn display_2dp(value: Decimal) -> String {
    format!("{:.2}", value)
}

fn display_opt_2dp(value: Option<Decimal>) -> String {
    value.map(display_2dp).unwrap_or_else(|| "-".to_string())
}

/// Strict `>` threshold check for the monotonic broker account-read latency (`FR-RISK-08`).
/// Exactly the threshold is allowed; only values strictly above it hold new orders.
/// Cause of a failed reconciliation cycle for the `FAILED` run and stderr (`P15-03-A6`).
/// Storage and validation text is kept (SQLite and identifier messages, no broker payload);
/// any other error kind is named without its text, and the text is capped at 300 characters.
pub fn cycle_error_text(err: &aiges_domain::DomainError) -> String {
    use aiges_domain::DomainError as E;
    let text = match err {
        E::StorageError(_) | E::ValidationError(_) => err.to_string(),
        other => {
            let dbg = format!("{other:?}");
            let kind = dbg.split(['(', ' ', '{']).next().unwrap_or("unknown");
            format!("{kind} (detail withheld)")
        }
    };
    text.chars().take(300).collect()
}

pub fn broker_latency_exceeded(elapsed: Duration, max_broker_latency_ms: u64) -> bool {
    elapsed > Duration::from_millis(max_broker_latency_ms)
}

pub fn is_valid_client_request_key(raw: &str) -> bool {
    (5..=128).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'~'))
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha256_hex_bytes(bytes)
}

pub fn derive_order_id_from_key(account_id: &str, client_request_key: &str) -> String {
    let h = sha256_hex(format!("order_confirm|{account_id}|{client_request_key}").as_bytes());
    format!("ord-k-{}", &h[..32])
}

pub fn derive_close_id_from_key(account_id: &str, client_request_key: &str) -> String {
    let h = sha256_hex(format!("position_close|{account_id}|{client_request_key}").as_bytes());
    format!("cls-k-{}", &h[..32])
}

pub fn derive_tighten_key_tag(account_id: &str, client_request_key: &str) -> String {
    let h = sha256_hex(format!("tighten_stop|{account_id}|{client_request_key}").as_bytes());
    format!("tsl-{}", &h[..32])
}

fn compute_confirm_fingerprint(
    account_id: &str,
    device_id: &str,
    req: &ConfirmOrderParams,
) -> String {
    sha256_hex(
        format!(
            "aiges.manual_confirm.v1|{account_id}|{device_id}|{}|{}|{}|{}",
            req.preview_id,
            req.acknowledge_warnings,
            req.verdict_hash_sha256,
            req.warnings_hash_sha256
        )
        .as_bytes(),
    )
}

fn read_order_outcome_json(
    store: &SqliteMarketStore,
    order_id: &str,
    client_request_key: &str,
    replayed: bool,
) -> Result<serde_json::Value, aiges_domain::DomainError> {
    let state = store
        .current_order_state(order_id)?
        .unwrap_or(OrderLifecycleState::Proposed);
    let ev = store.latest_order_event(order_id)?;
    let fill = store.latest_order_fill_info(order_id)?;
    let (broker_position_id, protection_status) = match fill {
        Some((pid, prot)) => (Some(pid), prot),
        None => match state {
            OrderLifecycleState::Rejected | OrderLifecycleState::Cancelled => {
                (None, ProtectionStatus::NotApplicable)
            }
            _ => (None, ProtectionStatus::Unknown),
        },
    };
    Ok(serde_json::json!({
        "api_version": "v1",
        "order_id": order_id,
        "client_request_key": client_request_key,
        "replayed": replayed,
        "state": state.as_str(),
        "broker_position_id": broker_position_id,
        "protection_status": protection_status.as_str(),
        "reason_code": ev.as_ref().map(|e| e.reason_code.as_str()).unwrap_or("proposed"),
        "reason_detail": ev.as_ref().map(|e| e.reason_detail.as_str()).unwrap_or(""),
    }))
}

pub fn find_active_sltp_order(
    snapshot: &TradingSnapshot,
    position_id: &str,
) -> Option<(String, Decimal)> {
    snapshot.orders.iter().find_map(|ord| {
        if ord.order_type == OrderType::Sltp
            && ord.position_id.as_deref() == Some(position_id)
            && !matches!(ord.state, OrderState::Cancelled | OrderState::Rejected)
        {
            ord.stop_loss_price
                .filter(|&sl| sl > Decimal::ZERO)
                .map(|sl| (ord.order_id.clone(), sl))
        } else {
            None
        }
    })
}

fn poll_op_once(
    adapter: &dyn ExecutionAdapter,
    operation_id: &str,
    poll_cfg: SubmitOrderConfig,
) -> Result<OperationState, String> {
    let attempts = poll_cfg.max_polls.max(1);
    for idx in 0..attempts {
        match adapter.operation_status(operation_id) {
            Ok(st) => match st.status {
                OperationState::Pending => {
                    if idx + 1 < attempts && !poll_cfg.poll_interval.is_zero() {
                        std::thread::sleep(poll_cfg.poll_interval);
                    }
                }
                final_state => return Ok(final_state),
            },
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(OperationState::Pending)
}

fn order_to_risk_direction(dir: OrderDirection) -> Direction {
    match dir {
        OrderDirection::Long => Direction::Long,
        OrderDirection::Short => Direction::Short,
    }
}

fn side_to_risk_direction(side: Side) -> Direction {
    match side {
        Side::Buy => Direction::Long,
        Side::Sell => Direction::Short,
    }
}

/// Loads `[[instruments]]` TOML file (e.g. `config/instrument_specs.exness_fx_major_v0_1.toml`)
/// into `InstrumentRiskSpec` map without hiding missing fields or adding a `toml` dependency.
pub fn load_instrument_specs_toml(
    path: &Path,
) -> Result<BTreeMap<String, InstrumentRiskSpec>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read instrument specs '{}': {e}", path.display()))?;
    let mut blocks: Vec<BTreeMap<String, String>> = Vec::new();
    let mut current: Option<BTreeMap<String, String>> = None;
    for (idx, raw_line) in raw.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[instruments]]" {
            if let Some(b) = current.take() {
                blocks.push(b);
            }
            current = Some(BTreeMap::new());
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(format!("line {}: expected key = value", idx + 1));
        };
        let key = k.trim().to_string();
        let val = v.trim().trim_matches('"').to_string();
        if let Some(b) = current.as_mut() {
            b.insert(key, val);
        }
    }
    if let Some(b) = current.take() {
        blocks.push(b);
    }

    let req = |b: &BTreeMap<String, String>, key: &str| -> Result<String, String> {
        b.get(key)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .ok_or_else(|| format!("instrument block missing required field '{key}'"))
    };
    let req_dec = |b: &BTreeMap<String, String>, key: &str| -> Result<Decimal, String> {
        let raw = req(b, key)?;
        raw.parse::<Decimal>()
            .map_err(|e| format!("invalid decimal for '{key}': {e}"))
    };

    let mut map = BTreeMap::new();
    for b in blocks {
        let sym = req(&b, "canonical_instrument")?.to_ascii_uppercase();
        map.insert(
            sym.clone(),
            InstrumentRiskSpec {
                canonical_instrument: sym,
                asset_class: MarketClass::Forex,
                base_currency: b.get("base_currency").cloned(),
                quote_currency: req(&b, "quote_currency")?,
                contract_size: req_dec(&b, "contract_size")?,
                tick_size: req_dec(&b, "tick_size")?,
                lot_min: req_dec(&b, "lot_min")?,
                lot_step: req_dec(&b, "lot_step")?,
                margin_requirement_rate: req_dec(&b, "margin_requirement_rate")?,
            },
        );
    }
    if map.is_empty() {
        return Err("instrument specs config contains zero instruments".to_string());
    }
    Ok(map)
}

/// Loads per-instrument maximum order volume (lots) from the instrument specification file.
///
/// Reads an optional inline `max_volume` field inside each `[[instruments]]` block and, when
/// the spec path is named `instrument_specs.<rest>.toml`, a sibling
/// `instrument_volume_limits.<rest>.toml` file containing `SYMBOL = "lots"` entries.
/// A missing entry stays absent: manual order assessment rejects with a readable reason.
pub fn load_instrument_volume_limits_toml(
    path: &Path,
) -> Result<BTreeMap<String, Decimal>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read instrument specs '{}': {e}", path.display()))?;
    let mut limits: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut current_sym: Option<String> = None;
    for (idx, raw_line) in raw.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[instruments]]" {
            current_sym = None;
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"');
        if key == "canonical_instrument" {
            current_sym = Some(val.to_ascii_uppercase());
        } else if key == "max_volume" {
            let sym = current_sym.clone().ok_or_else(|| {
                format!(
                    "line {}: max_volume appears before canonical_instrument",
                    idx + 1
                )
            })?;
            let parsed = val
                .parse::<Decimal>()
                .map_err(|e| format!("line {}: invalid decimal for 'max_volume': {e}", idx + 1))?;
            if parsed <= Decimal::ZERO {
                return Err(format!("max_volume for '{sym}' must be strictly positive"));
            }
            limits.insert(sym, parsed);
        }
    }

    if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
        if let Some(rest) = file_name.strip_prefix("instrument_specs.") {
            let sibling = path.with_file_name(format!("instrument_volume_limits.{rest}"));
            if sibling.exists() {
                let raw = std::fs::read_to_string(&sibling).map_err(|e| {
                    format!("failed to read volume limits '{}': {e}", sibling.display())
                })?;
                for (idx, raw_line) in raw.lines().enumerate() {
                    let line = raw_line.split('#').next().unwrap_or("").trim();
                    if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
                        continue;
                    }
                    let Some((k, v)) = line.split_once('=') else {
                        return Err(format!(
                            "volume limits line {}: expected key = value",
                            idx + 1
                        ));
                    };
                    let sym = k.trim().trim_matches('"').trim().to_ascii_uppercase();
                    let val = v.trim().trim_matches('"').parse::<Decimal>().map_err(|e| {
                        format!(
                            "volume limits line {}: invalid decimal for '{sym}': {e}",
                            idx + 1
                        )
                    })?;
                    if val <= Decimal::ZERO {
                        return Err(format!(
                            "volume limits line {}: max volume for '{sym}' must be > 0",
                            idx + 1
                        ));
                    }
                    limits.insert(sym, val);
                }
            }
        }
    }

    Ok(limits)
}

/// Loads a single cost model TOML into a `CostModels` map keyed by instrument list.
pub fn load_cost_models_for_instruments(
    cost_model: CostModel,
    instruments: &[String],
) -> CostModels {
    let mut map = BTreeMap::new();
    for sym in instruments {
        map.insert(sym.trim().to_ascii_uppercase(), cost_model.clone());
    }
    map
}

/// Helper to build default production timing values while keeping every constant explicit.
pub fn default_reconcile_timing() -> (u64, i64) {
    (
        PROPOSED_RECONCILE_INTERVAL_SECS,
        PROPOSED_RECONCILE_MAX_AGE_SECS,
    )
}

/// Formats a `PositionSnapshot` with effective SL status for `GET /v1/positions`.
pub fn format_position_json(snap: &TradingSnapshot, pos: &PositionSnapshot) -> serde_json::Value {
    let sl_info = find_active_sltp_order(snap, &pos.position_id);
    let (sl_order_id, stop_loss, protection_status) = match sl_info {
        Some((oid, sl)) => (Some(oid), Some(dec_text(sl)), "PROTECTED"),
        None => (None, None, "UNPROTECTED"),
    };
    serde_json::json!({
        "position_id": pos.position_id,
        "instrument": pos.instrument,
        "side": match pos.direction {
            Side::Buy => "buy",
            Side::Sell => "sell",
        },
        "volume": dec_text(pos.volume),
        "open_price": pos.open_price.map(dec_text),
        "stop_loss": stop_loss,
        "sl_order_id": sl_order_id,
        "protection_status": protection_status,
        "create_time": pos.create_time.to_rfc3339(),
    })
}

/// Validates and maps `EventDecision::Clear` / `Warning` / `Lockout` for callers.
pub fn default_unknown_event_context() -> EventContext {
    EventContext {
        decision: EventDecision::Clear,
        nearest_event: None,
    }
}
