//! Exness Trader API execution adapter (`P21-01` / `P2-E1`).
//!
//! - Mutations are single-attempt signed requests through [`ExnessMutationClient`].
//! - The adapter is created only for a demo account and re-verifies `is_demo=true` right before
//!   every position opening (`FR-BOT-29` e).
//! - A stop loss is mandatory in the open-position request (`FR-RISK-21`).
//! - Opening requires [`OrderAuthorizationProof`]; closing a position and
//!   tightening a stop loss do not (`FR-BOT-29` c).

use std::fmt;
use std::str::FromStr;
#[cfg(any(test, feature = "test-support"))]
use std::time::Duration;

#[cfg(any(test, feature = "test-support"))]
use aiges_data::providers::exness::ExnessCandleSource;
use aiges_data::providers::exness::{
    AccountSummary, ExnessBlockingClient, ExnessClientError, ExnessCredentials,
};
#[cfg(any(test, feature = "test-support"))]
use aiges_data::recorder::parse_price_json_to_points;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::ser::Serializer;
use serde::Serialize;
use serde_json::Value;

use crate::mutation::{validate_idempotency_key, ExnessMutationClient, MutationOutcome};
use crate::{
    verify_open_request_against_proof, ExecutionAdapter, ExecutionError, OrderAuthorizationProof,
};

#[cfg(any(test, feature = "test-support"))]
const MIN_MUTATION_TIMEOUT: Duration = Duration::from_millis(50);

fn format_decimal(value: Decimal) -> String {
    value.normalize().to_string()
}

fn redact_server_text(text: &str, creds: &ExnessCredentials) -> String {
    let mut redacted = text.replace(creds.account_id(), &creds.masked_account_id());
    if !creds.api_key().is_empty() {
        redacted = redacted.replace(creds.api_key(), "[REDACTED]");
    }
    redacted.chars().take(300).collect()
}

fn is_uint64_string(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 20 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    raw.parse::<u64>().is_ok()
}

fn validate_uint64_id(raw: &str, field: &'static str) -> Result<(), ExecutionError> {
    if is_uint64_string(raw) {
        Ok(())
    } else {
        Err(ExecutionError::InvalidIdentifier { field })
    }
}

fn validate_instrument(raw: &str) -> Result<(), ExecutionError> {
    if raw.is_empty()
        || raw.len() > 11
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(ExecutionError::InvalidRequest(
            "instrument must be 1..=11 characters from A-Z a-z 0-9 . _ -".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "buy" => Some(Self::Buy),
            "sell" => Some(Self::Sell),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderType {
    Market,
    Stop,
    Limit,
    Sltp,
}

impl OrderType {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "market" => Some(Self::Market),
            "stop" => Some(Self::Stop),
            "limit" => Some(Self::Limit),
            "sltp" => Some(Self::Sltp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderState {
    PendingNew,
    Placed,
    Filled,
    Cancelled,
    Rejected,
}

impl OrderState {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending_new" => Some(Self::PendingNew),
            "placed" => Some(Self::Placed),
            "filled" => Some(Self::Filled),
            "cancelled" => Some(Self::Cancelled),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderReason {
    Undefined,
    Sl,
    Tp,
    So,
    MarginCheckFailed,
    Dealer,
    CloseBy,
    StockSplit,
    TradingServer,
}

impl OrderReason {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "undefined" => Some(Self::Undefined),
            "sl" => Some(Self::Sl),
            "tp" => Some(Self::Tp),
            "so" => Some(Self::So),
            "margin_check_failed" => Some(Self::MarginCheckFailed),
            "dealer" => Some(Self::Dealer),
            "close_by" => Some(Self::CloseBy),
            "stock_split" => Some(Self::StockSplit),
            "trading_server" => Some(Self::TradingServer),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionState {
    Open,
    Closed,
}

impl PositionState {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationState {
    Pending,
    Confirmed,
    Rejected,
    Failed,
}

impl OperationState {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "confirmed" => Some(Self::Confirmed),
            "rejected" => Some(Self::Rejected),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradingRequestType {
    OpenPosition,
    ClosePosition,
    CreateOrder,
    ModifyOrder,
    CancelOrder,
}

impl TradingRequestType {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "open_position" => Some(Self::OpenPosition),
            "close_position" => Some(Self::ClosePosition),
            "create_order" => Some(Self::CreateOrder),
            "modify_order" => Some(Self::ModifyOrder),
            "cancel_order" => Some(Self::CancelOrder),
            _ => None,
        }
    }
}

/// Per-instrument validation inputs from `GET .../instruments/{instrument}/conditions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentConstraints {
    pub volume_min: Decimal,
    pub volume_max: Decimal,
    pub volume_step: Decimal,
    pub point_digits: u32,
}

impl InstrumentConstraints {
    pub fn new(
        volume_min: Decimal,
        volume_max: Decimal,
        volume_step: Decimal,
        point_digits: u32,
    ) -> Self {
        Self {
            volume_min,
            volume_max,
            volume_step,
            point_digits,
        }
    }

    fn validate(&self) -> Result<(), ExecutionError> {
        if self.volume_min <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "volume_min must be > 0".to_string(),
            ));
        }
        if self.volume_step <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "volume_step must be > 0".to_string(),
            ));
        }
        if self.volume_max < self.volume_min {
            return Err(ExecutionError::InvalidRequest(
                "volume_max must be >= volume_min".to_string(),
            ));
        }
        Ok(())
    }

    fn validate_volume(&self, volume: Decimal) -> Result<(), ExecutionError> {
        self.validate()?;
        if volume <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "volume must be > 0".to_string(),
            ));
        }
        if volume < self.volume_min {
            return Err(ExecutionError::InvalidRequest(
                "volume is below volume_min".to_string(),
            ));
        }
        if volume > self.volume_max {
            return Err(ExecutionError::InvalidRequest(
                "volume is above volume_max".to_string(),
            ));
        }
        if (volume - self.volume_min) % self.volume_step != Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "volume is not aligned to volume_step".to_string(),
            ));
        }
        Ok(())
    }
}

/// Market open request with a mandatory stop loss (`FR-RISK-21`).
///
/// The stop loss type is `Decimal`, never `Option`; omitting it or passing `None` does not
/// compile:
///
/// ```compile_fail
/// use aiges_execution::{InstrumentConstraints, OpenPositionRequest, Side};
/// use rust_decimal::Decimal;
/// let constraints = InstrumentConstraints::new(
///     Decimal::new(1, 2),
///     Decimal::new(200, 0),
///     Decimal::new(1, 2),
///     5,
/// );
/// let _ = OpenPositionRequest::new(
///     "EURUSD",
///     Side::Buy,
///     Decimal::new(1, 2),
///     None,
///     Decimal::new(108000, 5),
///     constraints,
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPositionRequest {
    instrument: String,
    side: Side,
    volume: Decimal,
    stop_loss_price: Decimal,
    reference_price: Decimal,
    constraints: InstrumentConstraints,
    take_profit_price: Option<Decimal>,
}

impl OpenPositionRequest {
    pub fn new(
        instrument: impl Into<String>,
        side: Side,
        volume: Decimal,
        stop_loss_price: Decimal,
        reference_price: Decimal,
        constraints: InstrumentConstraints,
    ) -> Self {
        Self {
            instrument: instrument.into(),
            side,
            volume,
            stop_loss_price,
            reference_price,
            constraints,
            take_profit_price: None,
        }
    }

    pub fn with_take_profit(mut self, take_profit_price: Decimal) -> Self {
        self.take_profit_price = Some(take_profit_price);
        self
    }

    pub fn instrument(&self) -> &str {
        &self.instrument
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn volume(&self) -> Decimal {
        self.volume
    }

    pub fn stop_loss_price(&self) -> Decimal {
        self.stop_loss_price
    }

    pub fn reference_price(&self) -> Decimal {
        self.reference_price
    }

    pub fn take_profit_price(&self) -> Option<Decimal> {
        self.take_profit_price
    }

    pub fn constraints(&self) -> InstrumentConstraints {
        self.constraints
    }

    fn validate_price_scale(
        price: Decimal,
        point_digits: u32,
        field: &'static str,
    ) -> Result<(), ExecutionError> {
        if price.normalize().scale() > point_digits {
            return Err(ExecutionError::InvalidRequest(format!(
                "{field} has more fractional digits than point_digits"
            )));
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ExecutionError> {
        validate_instrument(&self.instrument)?;
        self.constraints.validate_volume(self.volume)?;
        if self.reference_price <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "reference_price must be > 0".to_string(),
            ));
        }
        if self.stop_loss_price <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "stop_loss_price must be > 0".to_string(),
            ));
        }
        Self::validate_price_scale(
            self.stop_loss_price,
            self.constraints.point_digits,
            "stop_loss_price",
        )?;
        match self.side {
            Side::Buy => {
                if self.stop_loss_price >= self.reference_price {
                    return Err(ExecutionError::InvalidRequest(
                        "buy stop_loss_price must be below reference_price".to_string(),
                    ));
                }
            }
            Side::Sell => {
                if self.stop_loss_price <= self.reference_price {
                    return Err(ExecutionError::InvalidRequest(
                        "sell stop_loss_price must be above reference_price".to_string(),
                    ));
                }
            }
        }
        if let Some(take_profit_price) = self.take_profit_price {
            if take_profit_price <= Decimal::ZERO {
                return Err(ExecutionError::InvalidRequest(
                    "take_profit_price must be > 0".to_string(),
                ));
            }
            Self::validate_price_scale(
                take_profit_price,
                self.constraints.point_digits,
                "take_profit_price",
            )?;
            match self.side {
                Side::Buy if take_profit_price <= self.reference_price => {
                    return Err(ExecutionError::InvalidRequest(
                        "buy take_profit_price must be above reference_price".to_string(),
                    ));
                }
                Side::Sell if take_profit_price >= self.reference_price => {
                    return Err(ExecutionError::InvalidRequest(
                        "sell take_profit_price must be below reference_price".to_string(),
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn encode_body(&self) -> Result<Vec<u8>, ExecutionError> {
        self.validate()?;
        let body = OpenPositionBody {
            instrument: &self.instrument,
            side: self.side.as_str(),
            volume: format_decimal(self.volume),
            stop_loss_price: format_decimal(self.stop_loss_price),
            take_profit_price: self.take_profit_price.map(format_decimal),
        };
        serde_json::to_vec(&body).map_err(|_| {
            ExecutionError::InvalidRequest("failed to encode open position body".to_string())
        })
    }
}

#[derive(Serialize)]
struct OpenPositionBody<'a> {
    instrument: &'a str,
    side: &'a str,
    volume: String,
    stop_loss_price: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    take_profit_price: Option<String>,
}

/// One field change for [`OrderAmendment`]. `Remove` serializes as JSON `null`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriceChange {
    Set(Decimal),
    Remove,
}

impl Serialize for PriceChange {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(value) => serializer.serialize_str(&format_decimal(*value)),
            Self::Remove => serializer.serialize_none(),
        }
    }
}

/// Modification of an active order's stop loss and/or take profit. At least one field is
/// required; omitted fields are not changed; `Remove` sends `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderAmendment {
    stop_loss_price: Option<PriceChange>,
    take_profit_price: Option<PriceChange>,
}

impl OrderAmendment {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_stop_loss(stop_loss_price: Decimal) -> Self {
        Self {
            stop_loss_price: Some(PriceChange::Set(stop_loss_price)),
            take_profit_price: None,
        }
    }

    pub fn remove_stop_loss() -> Self {
        Self {
            stop_loss_price: Some(PriceChange::Remove),
            take_profit_price: None,
        }
    }

    pub fn set_take_profit(take_profit_price: Decimal) -> Self {
        Self {
            stop_loss_price: None,
            take_profit_price: Some(PriceChange::Set(take_profit_price)),
        }
    }

    pub fn remove_take_profit() -> Self {
        Self {
            stop_loss_price: None,
            take_profit_price: Some(PriceChange::Remove),
        }
    }

    pub fn with_stop_loss(mut self, change: PriceChange) -> Self {
        self.stop_loss_price = Some(change);
        self
    }

    pub fn with_take_profit(mut self, change: PriceChange) -> Self {
        self.take_profit_price = Some(change);
        self
    }

    pub fn stop_loss_price(&self) -> Option<&PriceChange> {
        self.stop_loss_price.as_ref()
    }

    pub fn take_profit_price(&self) -> Option<&PriceChange> {
        self.take_profit_price.as_ref()
    }

    fn validate(&self) -> Result<(), ExecutionError> {
        if self.stop_loss_price.is_none() && self.take_profit_price.is_none() {
            return Err(ExecutionError::InvalidRequest(
                "at least one of stop_loss_price or take_profit_price is required".to_string(),
            ));
        }
        for change in [&self.stop_loss_price, &self.take_profit_price]
            .into_iter()
            .flatten()
        {
            if let PriceChange::Set(value) = change {
                if *value <= Decimal::ZERO {
                    return Err(ExecutionError::InvalidRequest(
                        "price change value must be > 0".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn encode_body(&self) -> Result<Vec<u8>, ExecutionError> {
        self.validate()?;
        let body = ModifyOrderBody {
            stop_loss_price: self.stop_loss_price.clone(),
            take_profit_price: self.take_profit_price.clone(),
        };
        serde_json::to_vec(&body).map_err(|_| {
            ExecutionError::InvalidRequest("failed to encode modify order body".to_string())
        })
    }
}

#[derive(Serialize)]
struct ModifyOrderBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_loss_price: Option<PriceChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    take_profit_price: Option<PriceChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStateSnapshot {
    pub balance: Decimal,
    pub equity: Decimal,
    pub used_margin: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSnapshot {
    pub order_id: String,
    pub position_id: Option<String>,
    pub order_type: OrderType,
    pub state: OrderState,
    pub direction: Option<Side>,
    pub instrument: Option<String>,
    pub price: Option<Decimal>,
    pub stop_loss_price: Option<Decimal>,
    pub take_profit_price: Option<Decimal>,
    pub create_time: DateTime<Utc>,
    pub update_time: Option<DateTime<Utc>>,
    pub volume: Option<Decimal>,
    pub reason: Option<OrderReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionSnapshot {
    pub position_id: String,
    pub direction: Side,
    pub instrument: String,
    pub initial_volume: Option<Decimal>,
    pub volume: Decimal,
    pub open_price: Option<Decimal>,
    pub state: PositionState,
    pub margin_rate: Option<Decimal>,
    pub create_time: DateTime<Utc>,
    pub commission: Option<Decimal>,
    pub swap: Option<Decimal>,
    pub rollover_time: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradingSnapshot {
    pub orders: Vec<OrderSnapshot>,
    pub positions: Vec<PositionSnapshot>,
    pub account_state: AccountStateSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationStatus {
    pub operation_id: String,
    pub status: OperationState,
    pub request_type: Option<TradingRequestType>,
    pub client_request_id: Option<String>,
    pub error_code: Option<i32>,
    pub error_message: Option<String>,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn as_object<'a>(
    value: &'a Value,
    context: &str,
) -> Result<&'a serde_json::Map<String, Value>, ExecutionError> {
    value
        .as_object()
        .ok_or_else(|| ExecutionError::InvalidResponse(format!("{context} must be a JSON object")))
}

fn required_field<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<&'a Value, ExecutionError> {
    obj.get(key).ok_or_else(|| {
        ExecutionError::InvalidResponse(format!("missing required field '{key}' in {context}"))
    })
}

fn req_string(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<String, ExecutionError> {
    let value = required_field(obj, key, context)?;
    value.as_str().map(str::to_string).ok_or_else(|| {
        ExecutionError::InvalidResponse(format!("field '{key}' in {context} must be a string"))
    })
}

fn opt_string(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>, ExecutionError> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must be a string"
        ))),
    }
}

fn parse_decimal_value(value: &Value, key: &str, context: &str) -> Result<Decimal, ExecutionError> {
    let raw = value.as_str().ok_or_else(|| {
        ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must be a decimal string"
        ))
    })?;
    Decimal::from_str(raw).map_err(|_| {
        ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} is not a valid decimal string"
        ))
    })
}

fn req_decimal(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Decimal, ExecutionError> {
    let value = required_field(obj, key, context)?;
    parse_decimal_value(value, key, context)
}

fn opt_decimal(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<Decimal>, ExecutionError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => parse_decimal_value(value, key, context).map(Some),
    }
}

fn opt_nullable_decimal(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<Decimal>, ExecutionError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => parse_decimal_value(value, key, context).map(Some),
    }
}

fn parse_datetime_value(
    value: &Value,
    key: &str,
    context: &str,
) -> Result<DateTime<Utc>, ExecutionError> {
    let raw = value.as_str().ok_or_else(|| {
        ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must be a date-time string"
        ))
    })?;
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| {
            ExecutionError::InvalidResponse(format!(
                "field '{key}' in {context} is not a valid date-time string"
            ))
        })
}

fn req_datetime(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<DateTime<Utc>, ExecutionError> {
    let value = required_field(obj, key, context)?;
    parse_datetime_value(value, key, context)
}

fn opt_datetime(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<DateTime<Utc>>, ExecutionError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => parse_datetime_value(value, key, context).map(Some),
    }
}

fn req_u64_string(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<String, ExecutionError> {
    let raw = req_string(obj, key, context)?;
    if !is_uint64_string(&raw) {
        return Err(ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must be a UInt64String"
        )));
    }
    Ok(raw)
}

fn opt_u64_string(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>, ExecutionError> {
    match opt_string(obj, key, context)? {
        None => Ok(None),
        Some(raw) if is_uint64_string(&raw) => Ok(Some(raw)),
        Some(_) => Err(ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must be a UInt64String"
        ))),
    }
}

fn req_enum<T>(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<T, ExecutionError> {
    let raw = req_string(obj, key, context)?;
    parse(&raw).ok_or_else(|| {
        ExecutionError::InvalidResponse(format!(
            "unknown enum value for field '{key}' in {context}"
        ))
    })
}

fn opt_enum<T>(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Option<T>, ExecutionError> {
    match opt_string(obj, key, context)? {
        None => Ok(None),
        Some(raw) => parse(&raw).map(Some).ok_or_else(|| {
            ExecutionError::InvalidResponse(format!(
                "unknown enum value for field '{key}' in {context}"
            ))
        }),
    }
}

pub(crate) fn parse_operation_status(value: &Value) -> Result<OperationStatus, ExecutionError> {
    let context = "operation status";
    let obj = as_object(value, context)?;
    let operation_id = req_u64_string(obj, "operation_id", context)?;
    let status = req_enum(obj, "status", context, OperationState::parse)?;
    let request_type = opt_enum(obj, "request_type", context, TradingRequestType::parse)?;
    let client_request_id = opt_string(obj, "client_request_id", context)?;
    let error_code = match obj.get("error_code") {
        None => None,
        Some(value) => {
            let code = value.as_i64().ok_or_else(|| {
                ExecutionError::InvalidResponse(
                    "field 'error_code' in operation status must be an integer".to_string(),
                )
            })?;
            let code = i32::try_from(code).map_err(|_| {
                ExecutionError::InvalidResponse(
                    "field 'error_code' in operation status is out of range".to_string(),
                )
            })?;
            Some(code)
        }
    };
    let error_message = opt_string(obj, "error_message", context)?;
    let description = opt_string(obj, "description", context)?;
    let created_at = req_datetime(obj, "created_at", context)?;
    let updated_at = req_datetime(obj, "updated_at", context)?;
    Ok(OperationStatus {
        operation_id,
        status,
        request_type,
        client_request_id,
        error_code,
        error_message,
        description,
        created_at,
        updated_at,
    })
}

/// Live Exness orders report a removed SL/TP as `0`, not `null` (`P21-01-A8`). Zero is therefore
/// "no protection", so a position without a stop loss never looks protected. A negative price is
/// a malformed response (`P21-01-A13`).
fn opt_protection_price(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<Decimal>, ExecutionError> {
    match opt_nullable_decimal(obj, key, context)? {
        Some(price) if price < Decimal::ZERO => Err(ExecutionError::InvalidResponse(format!(
            "field '{key}' in {context} must not be negative"
        ))),
        price => Ok(price.filter(|price| !price.is_zero())),
    }
}

fn parse_order_snapshot(value: &Value) -> Result<OrderSnapshot, ExecutionError> {
    let context = "order";
    let obj = as_object(value, context)?;
    let order_id = req_u64_string(obj, "order_id", context)?;
    let position_id = opt_u64_string(obj, "position_id", context)?;
    let order_type = req_enum(obj, "order_type", context, OrderType::parse)?;
    let state = req_enum(obj, "state", context, OrderState::parse)?;
    let direction = opt_enum(obj, "direction", context, Side::parse)?;
    let instrument = opt_string(obj, "instrument", context)?;
    let price = opt_decimal(obj, "price", context)?;
    let stop_loss_price = opt_protection_price(obj, "stop_loss_price", context)?;
    let take_profit_price = opt_protection_price(obj, "take_profit_price", context)?;
    let create_time = req_datetime(obj, "create_time", context)?;
    let update_time = opt_datetime(obj, "update_time", context)?;
    let volume = opt_decimal(obj, "volume", context)?;
    let reason = opt_enum(obj, "reason", context, OrderReason::parse)?;
    Ok(OrderSnapshot {
        order_id,
        position_id,
        order_type,
        state,
        direction,
        instrument,
        price,
        stop_loss_price,
        take_profit_price,
        create_time,
        update_time,
        volume,
        reason,
    })
}

fn parse_position_snapshot(value: &Value) -> Result<PositionSnapshot, ExecutionError> {
    let context = "position";
    let obj = as_object(value, context)?;
    let position_id = req_u64_string(obj, "position_id", context)?;
    let direction = req_enum(obj, "direction", context, Side::parse)?;
    let instrument = req_string(obj, "instrument", context)?;
    validate_instrument(&instrument).map_err(|_| {
        ExecutionError::InvalidResponse(
            "field 'instrument' in position is not a valid InstrumentName".to_string(),
        )
    })?;
    let initial_volume = opt_decimal(obj, "initial_volume", context)?;
    let volume = req_decimal(obj, "volume", context)?;
    let open_price = opt_decimal(obj, "open_price", context)?;
    let state = req_enum(obj, "state", context, PositionState::parse)?;
    let margin_rate = opt_decimal(obj, "margin_rate", context)?;
    let create_time = req_datetime(obj, "create_time", context)?;
    let commission = opt_decimal(obj, "commission", context)?;
    let swap = opt_decimal(obj, "swap", context)?;
    let rollover_time = opt_datetime(obj, "rollover_time", context)?;
    Ok(PositionSnapshot {
        position_id,
        direction,
        instrument,
        initial_volume,
        volume,
        open_price,
        state,
        margin_rate,
        create_time,
        commission,
        swap,
        rollover_time,
    })
}

fn parse_account_state(value: &Value) -> Result<AccountStateSnapshot, ExecutionError> {
    let context = "account_state";
    let obj = as_object(value, context)?;
    Ok(AccountStateSnapshot {
        balance: req_decimal(obj, "balance", context)?,
        equity: req_decimal(obj, "equity", context)?,
        used_margin: req_decimal(obj, "used_margin", context)?,
    })
}

pub(crate) fn parse_trading_snapshot(value: &Value) -> Result<TradingSnapshot, ExecutionError> {
    let context = "trading snapshot";
    let obj = as_object(value, context)?;
    let orders_value = required_field(obj, "orders", context)?;
    let orders_array = orders_value.as_array().ok_or_else(|| {
        ExecutionError::InvalidResponse(
            "field 'orders' in trading snapshot must be an array".to_string(),
        )
    })?;
    let mut orders = Vec::with_capacity(orders_array.len());
    for order in orders_array {
        orders.push(parse_order_snapshot(order)?);
    }
    let positions_value = required_field(obj, "positions", context)?;
    let positions_array = positions_value.as_array().ok_or_else(|| {
        ExecutionError::InvalidResponse(
            "field 'positions' in trading snapshot must be an array".to_string(),
        )
    })?;
    let mut positions = Vec::with_capacity(positions_array.len());
    for position in positions_array {
        positions.push(parse_position_snapshot(position)?);
    }
    let account_state = parse_account_state(required_field(obj, "account_state", context)?)?;
    Ok(TradingSnapshot {
        orders,
        positions,
        account_state,
    })
}

/// Exness sends some quotes as JSON numbers carrying binary-float noise, for example
/// `1.0627900000000001` (`P0A-01-F1`). Recovers the `point_digits` grid value the same way the
/// recorder does; real extra precision is rejected, never rounded.
#[cfg(any(test, feature = "test-support"))]
fn parse_quote_price(
    value: &Value,
    point_digits: u32,
    field: &str,
    context: &str,
) -> Result<Decimal, ExecutionError> {
    let invalid = || {
        ExecutionError::InvalidResponse(format!(
            "field '{field}' in {context} is not a price on the {point_digits}-digit grid"
        ))
    };
    if !value.is_number() {
        return Err(invalid());
    }
    let digits = u8::try_from(point_digits).map_err(|_| invalid())?;
    parse_price_json_to_points(value, digits)
        .map(|points| Decimal::new(points, point_digits))
        .ok_or_else(invalid)
}

fn map_read_error(err: ExnessClientError) -> ExecutionError {
    ExecutionError::ReadRequest(err.to_string())
}

fn verify_demo_account(client: &ExnessBlockingClient) -> Result<AccountSummary, ExecutionError> {
    match client.verify_demo_account() {
        Ok(summary) if summary.is_demo => Ok(summary),
        Ok(_) => Err(ExecutionError::RealAccountRejected),
        Err(ExnessClientError::RealAccountRejected) => Err(ExecutionError::RealAccountRejected),
        Err(ExnessClientError::MissingField("is_demo")) => Err(ExecutionError::DemoFlagUnreadable),
        Err(_) => Err(ExecutionError::DemoCheckFailed("account read failed")),
    }
}

/// Exness Trader API execution adapter restricted to demo accounts.
pub struct ExnessExecutionAdapter {
    internal_account_id: String,
    read: ExnessBlockingClient,
    mutation: ExnessMutationClient,
    account_masked: String,
}

impl fmt::Debug for ExnessExecutionAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExnessExecutionAdapter")
            .field("internal_account_id", &self.internal_account_id)
            .field("account_id_masked", &self.account_masked)
            .field("is_demo", &true)
            .finish()
    }
}

impl ExnessExecutionAdapter {
    /// Creates an adapter from demo credentials bound to an internal AIGES `account_id`.
    /// Discovery and `is_demo=true` verification happen before the adapter exists;
    /// a non-demo, missing, or unreadable flag is rejected.
    pub fn new(
        internal_account_id: impl Into<String>,
        credentials: ExnessCredentials,
    ) -> Result<Self, ExecutionError> {
        let internal_account_id = internal_account_id.into();
        if internal_account_id.trim().is_empty() {
            return Err(ExecutionError::InvalidRequest(
                "internal_account_id must not be empty".to_string(),
            ));
        }
        let read_credentials = credentials.clone();
        let read = ExnessBlockingClient::new(read_credentials).map_err(map_read_error)?;
        let mutation =
            ExnessMutationClient::new(credentials).map_err(ExecutionError::MutationRequest)?;
        Self::finish_new(internal_account_id, read, mutation)
    }

    /// Test-only constructor trusting one extra root certificate and using a short timeout.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_with_extra_root_cert_pem_and_timeout(
        internal_account_id: impl Into<String>,
        credentials: ExnessCredentials,
        root_cert_pem: &[u8],
        timeout: Duration,
    ) -> Result<Self, ExecutionError> {
        let internal_account_id = internal_account_id.into();
        if internal_account_id.trim().is_empty() {
            return Err(ExecutionError::InvalidRequest(
                "internal_account_id must not be empty".to_string(),
            ));
        }
        let timeout = timeout.max(MIN_MUTATION_TIMEOUT);
        let read_credentials = credentials.clone();
        let read =
            ExnessBlockingClient::new_with_extra_root_cert_pem(read_credentials, root_cert_pem)
                .map_err(map_read_error)?;
        let mutation = ExnessMutationClient::new_with_extra_root_cert_pem_and_timeout(
            credentials,
            root_cert_pem,
            timeout,
        )
        .map_err(ExecutionError::MutationRequest)?;
        Self::finish_new(internal_account_id, read, mutation)
    }

    fn finish_new(
        internal_account_id: String,
        mut read: ExnessBlockingClient,
        mutation: ExnessMutationClient,
    ) -> Result<Self, ExecutionError> {
        read.discover_access_point().map_err(map_read_error)?;
        let summary = verify_demo_account(&read)?;
        Ok(Self {
            internal_account_id,
            read,
            mutation,
            account_masked: summary.account_id_masked,
        })
    }

    fn account_id(&self) -> &str {
        self.read.credentials().account_id()
    }

    fn access_point(&self) -> Result<&str, ExecutionError> {
        self.read
            .access_point()
            .ok_or_else(|| ExecutionError::ReadRequest("access point not discovered".to_string()))
    }

    fn verify_demo_before_order(&self) -> Result<(), ExecutionError> {
        let summary = verify_demo_account(&self.read)?;
        if !summary.is_demo {
            return Err(ExecutionError::RealAccountRejected);
        }
        Ok(())
    }

    pub fn masked_account_id(&self) -> &str {
        &self.account_masked
    }

    /// Reads per-instrument validation inputs from `GET .../conditions`.
    pub fn instrument_constraints(
        &self,
        instrument: &str,
    ) -> Result<InstrumentConstraints, ExecutionError> {
        validate_instrument(instrument)?;
        let value = self
            .read
            .get_instrument_condition(instrument)
            .map_err(map_read_error)?;
        let context = "instrument condition";
        let obj = as_object(&value, context)?;
        let returned_instrument = req_string(obj, "instrument", context)?;
        if returned_instrument != instrument {
            return Err(ExecutionError::InvalidResponse(
                "instrument condition returned a different instrument".to_string(),
            ));
        }
        let volume_min = req_decimal(obj, "volume_min", context)?;
        let volume_max = req_decimal(obj, "volume_max", context)?;
        let volume_step = req_decimal(obj, "volume_step", context)?;
        let point_digits_raw = required_field(obj, "point_digits", context)?
            .as_u64()
            .ok_or_else(|| {
                ExecutionError::InvalidResponse(
                    "field 'point_digits' in instrument condition must be an integer".to_string(),
                )
            })?;
        let point_digits = u32::try_from(point_digits_raw).map_err(|_| {
            ExecutionError::InvalidResponse(
                "field 'point_digits' in instrument condition is out of range".to_string(),
            )
        })?;
        let constraints =
            InstrumentConstraints::new(volume_min, volume_max, volume_step, point_digits);
        constraints.validate()?;
        Ok(constraints)
    }

    /// Reads the latest M1 bid/ask close for a reference price. Demo probes only: the close can be
    /// up to ten minutes old and carries no freshness or spread check, so production order paths
    /// must use a gated quote (`FR-RISK-08`, `P21-01-A12`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn latest_bid_ask(&self, instrument: &str) -> Result<(Decimal, Decimal), ExecutionError> {
        let point_digits = self.instrument_constraints(instrument)?.point_digits;
        let from = (Utc::now() - chrono::Duration::minutes(10))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let page = self
            .read
            .fetch_candles_page(instrument, "M1", &from, 2)
            .map_err(map_read_error)?;
        let context = "candle history";
        let obj = as_object(&page.json, context)?;
        let candles = required_field(obj, "candles", context)?
            .as_array()
            .ok_or_else(|| {
                ExecutionError::InvalidResponse(
                    "field 'candles' in candle history must be an array".to_string(),
                )
            })?;
        let last = candles.last().ok_or_else(|| {
            ExecutionError::InvalidResponse("candle history is empty".to_string())
        })?;
        let last_obj = as_object(last, "candle")?;
        let bid = as_object(required_field(last_obj, "bid", "candle")?, "candle bid")?;
        let ask = as_object(required_field(last_obj, "ask", "candle")?, "candle ask")?;
        let bid_close = parse_quote_price(
            required_field(bid, "close", "candle bid")?,
            point_digits,
            "close",
            "candle bid",
        )?;
        let ask_close = parse_quote_price(
            required_field(ask, "close", "candle ask")?,
            point_digits,
            "close",
            "candle ask",
        )?;
        if bid_close <= Decimal::ZERO || ask_close <= Decimal::ZERO || ask_close < bid_close {
            return Err(ExecutionError::InvalidResponse(
                "latest bid/ask quote is not valid".to_string(),
            ));
        }
        Ok((bid_close, ask_close))
    }

    /// Reads effective account limits (read-only GET helper for the demo probe).
    pub fn limits(&self) -> Result<Value, ExecutionError> {
        self.read.get_and_apply_limits().map_err(map_read_error)
    }
    /// Test-only SL/TP amendment helper; widening/removing SL is removed from production
    /// `ExecutionAdapter` (`P21-02`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn amend_for_test(
        &self,
        order_id: &str,
        amendment: OrderAmendment,
        _authorization: OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        validate_idempotency_key(idempotency_key)
            .map_err(|_| ExecutionError::InvalidIdempotencyKey)?;
        validate_uint64_id(order_id, "order_id")?;
        let body = amendment.encode_body()?;
        let path = format!(
            "/v1/trading/accounts/{}/orders/{}",
            self.account_id(),
            order_id
        );
        let base_url = self.access_point()?;
        let outcome = self.mutation.send_signed_mutation_once(
            base_url,
            "PATCH",
            &path,
            &body,
            idempotency_key,
        )?;
        Ok(outcome)
    }
}

impl ExecutionAdapter for ExnessExecutionAdapter {
    fn internal_account_id(&self) -> &str {
        &self.internal_account_id
    }

    fn open_position(
        &self,
        request: OpenPositionRequest,
        authorization: OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        validate_idempotency_key(idempotency_key)
            .map_err(|_| ExecutionError::InvalidIdempotencyKey)?;
        let body = request.encode_body()?;
        verify_open_request_against_proof(&self.internal_account_id, &request, &authorization)?;
        self.verify_demo_before_order()?;
        let path = format!("/v1/trading/accounts/{}/positions", self.account_id());
        let base_url = self.access_point()?;
        let outcome = self.mutation.send_signed_mutation_once(
            base_url,
            "POST",
            &path,
            &body,
            idempotency_key,
        )?;
        Ok(outcome)
    }

    fn tighten_stop_loss(
        &self,
        order_id: &str,
        new_stop_loss: Decimal,
        side: Side,
        current_stop_loss: Decimal,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        validate_idempotency_key(idempotency_key)
            .map_err(|_| ExecutionError::InvalidIdempotencyKey)?;
        validate_uint64_id(order_id, "order_id")?;
        if new_stop_loss <= Decimal::ZERO || current_stop_loss <= Decimal::ZERO {
            return Err(ExecutionError::InvalidRequest(
                "stop loss price must be > 0".to_string(),
            ));
        }
        let tighter = match side {
            Side::Buy => new_stop_loss > current_stop_loss,
            Side::Sell => new_stop_loss < current_stop_loss,
        };
        if !tighter {
            return Err(ExecutionError::InvalidRequest(
                "new stop loss is not tighter than current stop loss".to_string(),
            ));
        }
        let body = OrderAmendment::set_stop_loss(new_stop_loss).encode_body()?;
        let path = format!(
            "/v1/trading/accounts/{}/orders/{}",
            self.account_id(),
            order_id
        );
        let base_url = self.access_point()?;
        let outcome = self.mutation.send_signed_mutation_once(
            base_url,
            "PATCH",
            &path,
            &body,
            idempotency_key,
        )?;
        Ok(outcome)
    }

    fn close_position(
        &self,
        position_id: &str,
        volume: Option<Decimal>,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError> {
        validate_idempotency_key(idempotency_key)
            .map_err(|_| ExecutionError::InvalidIdempotencyKey)?;
        validate_uint64_id(position_id, "position_id")?;
        let path = match volume {
            Some(volume) => {
                if volume <= Decimal::ZERO {
                    return Err(ExecutionError::InvalidRequest(
                        "close volume must be > 0".to_string(),
                    ));
                }
                format!(
                    "/v1/trading/accounts/{}/positions/{}?volume={}",
                    self.account_id(),
                    position_id,
                    format_decimal(volume)
                )
            }
            None => format!(
                "/v1/trading/accounts/{}/positions/{}",
                self.account_id(),
                position_id
            ),
        };
        let base_url = self.access_point()?;
        let outcome = self.mutation.send_signed_mutation_once(
            base_url,
            "DELETE",
            &path,
            b"",
            idempotency_key,
        )?;
        Ok(outcome)
    }

    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError> {
        let value = self.read.get_trading_snapshot().map_err(map_read_error)?;
        parse_trading_snapshot(&value)
    }

    fn operation_status(&self, operation_id: &str) -> Result<OperationStatus, ExecutionError> {
        validate_uint64_id(operation_id, "operation_id")?;
        let value = self
            .read
            .get_operation_status(operation_id)
            .map_err(map_read_error)?;
        let mut status = parse_operation_status(&value)?;
        let creds = self.read.credentials();
        status.error_message = status
            .error_message
            .map(|text| redact_server_text(&text, creds));
        status.description = status
            .description
            .map(|text| redact_server_text(&text, creds));
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        access_point_json, account_json, test_credentials, verify_signed_request, MockAction,
        MockServer, RecordedRequest, TEST_ACCOUNT_ID, TEST_API_KEY,
    };
    use std::str::FromStr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str(raw).expect("valid test decimal")
    }

    fn constraints() -> InstrumentConstraints {
        InstrumentConstraints::new(dec("0.01"), dec("200"), dec("0.01"), 5)
    }

    fn valid_request() -> OpenPositionRequest {
        OpenPositionRequest::new(
            "EURUSD",
            Side::Buy,
            dec("0.01"),
            dec("1.08000"),
            dec("1.08500"),
            constraints(),
        )
    }

    fn auth() -> OrderAuthorizationProof {
        let now = Utc::now();
        let h = "1".repeat(64);
        let token = aiges_domain::IssuedAuthorizationToken {
            token_id: "tok-unit".to_string(),
            request_hash_sha256: h.clone(),
            account_id: "acc-demo".to_string(),
            symbol: "EURUSD".to_string(),
            direction: aiges_domain::OrderDirection::Long,
            max_volume: dec("0.01"),
            worst_price: dec("1.08500"),
            stop_loss: dec("1.08000"),
            origin: aiges_domain::AuthorizationOrigin::Manual,
            verdict_hash_sha256: h.clone(),
            warnings_hash_sha256: h.clone(),
            actor: "test".to_string(),
            issued_at: now,
            expires_at: now + chrono::Duration::seconds(60),
            issued_after_ks_event_seq: 0,
        };
        let req = aiges_domain::ConsumeAuthorizationTokenRequest {
            token_id: "tok-unit".to_string(),
            consumption_id: "cons-unit".to_string(),
            request_hash_sha256: h.clone(),
            account_id: "acc-demo".to_string(),
            symbol: "EURUSD".to_string(),
            direction: aiges_domain::OrderDirection::Long,
            requested_volume: dec("0.01"),
            requested_price: dec("1.08500"),
            requested_stop_loss: dec("1.08000"),
            origin: aiges_domain::AuthorizationOrigin::Manual,
            verdict_hash_sha256: h.clone(),
            warnings_hash_sha256: h,
            actor: "test".to_string(),
        };
        OrderAuthorizationProof::mint_for_test(&token, &req, now).expect("test proof")
    }

    fn accepted_json(operation_id: &str, key: &str) -> String {
        format!(
            r#"{{"status":"accepted","operation_id":"{operation_id}","client_request_id":"{key}"}}"#
        )
    }

    fn route_gets(req: &RecordedRequest, base_url: &str) -> Option<MockAction> {
        if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
            return Some(MockAction::json(200, access_point_json(base_url)));
        }
        if req.method == "GET" && req.target.ends_with("/account") {
            return Some(MockAction::json(200, account_json(Some(true))));
        }
        None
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

    fn adapter_with_timeout(server: &MockServer, timeout: Duration) -> ExnessExecutionAdapter {
        ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
            "acc-demo",
            test_credentials(&server.base_url),
            &server.cert_pem,
            timeout,
        )
        .expect("adapter")
    }

    fn run_open_with_action<F>(
        action: F,
        timeout: Duration,
    ) -> (Result<MutationOutcome, ExecutionError>, usize, usize)
    where
        F: Fn() -> MockAction + Send + Sync + 'static,
    {
        let server = MockServer::start(move |req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "POST" && req.target.ends_with("/positions") {
                return action();
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_with_timeout(&server, timeout);
        let outcome = adapter.open_position(valid_request(), auth(), "key-00001");
        let mutations = server.mutation_count();
        let total = server.requests().len();
        (outcome, mutations, total)
    }

    /// `P21-01-A8`: a removed SL/TP arrives as zero and must read as absent.
    #[test]
    fn zero_protection_price_reads_as_absent() {
        let parse = |raw: &str| {
            let value: Value = serde_json::from_str(raw).unwrap();
            opt_protection_price(value.as_object().unwrap(), "stop_loss_price", "order")
        };
        assert!(parse(r#"{"stop_loss_price":"-1.0623"}"#).is_err());
        let read = |raw: &str| parse(raw).unwrap();
        for raw in [
            r#"{"stop_loss_price":"0"}"#,
            r#"{"stop_loss_price":"0.00000"}"#,
            r#"{"stop_loss_price":null}"#,
            "{}",
        ] {
            assert_eq!(read(raw), None, "{raw}");
        }
        assert_eq!(
            read(r#"{"stop_loss_price":"1.0623"}"#),
            Some("1.0623".parse().unwrap())
        );
    }

    /// `P21-01-A7`: noisy provider quotes land on the grid; real extra precision is refused.
    #[test]
    fn quote_price_recovers_float_noise_and_rejects_extra_precision() {
        let parse = |raw: &str| {
            parse_quote_price(
                &serde_json::from_str(raw).unwrap(),
                5,
                "close",
                "candle ask",
            )
        };
        for (raw, want) in [
            ("1.0627900000000001", "1.06279"),
            ("1.0850899999999999", "1.08509"),
            ("1.0628", "1.0628"),
        ] {
            assert_eq!(
                parse(raw).unwrap(),
                want.parse::<Decimal>().unwrap(),
                "{raw}"
            );
        }
        for raw in ["1.062795", "\"1.06279\"", "null"] {
            assert!(parse(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn criterion2_uncertain_results_always_unknown_and_one_request() {
        type ActionFactory = Box<dyn Fn() -> MockAction + Send + Sync>;
        let cases: Vec<(&str, ActionFactory, Duration)> = vec![
            (
                "disconnect after full body",
                Box::new(MockAction::drop_after_body),
                Duration::from_secs(2),
            ),
            (
                "http 503",
                Box::new(|| {
                    MockAction::json(
                        503,
                        r#"{"code":2,"error_message":"SYSTEM_TEMPORARY_UNAVAILABLE"}"#,
                    )
                }),
                Duration::from_secs(2),
            ),
            (
                "http 500",
                Box::new(|| {
                    MockAction::json(500, r#"{"code":3,"error_message":"SYSTEM_INTERNAL_ERROR"}"#)
                }),
                Duration::from_secs(2),
            ),
            (
                "429 without clear body",
                Box::new(|| MockAction::empty(429)),
                Duration::from_secs(2),
            ),
            (
                "202 broken body",
                Box::new(|| MockAction::json(202, "not-json")),
                Duration::from_secs(2),
            ),
            (
                "202 missing operation_id",
                Box::new(|| {
                    MockAction::json(
                        202,
                        r#"{"status":"accepted","client_request_id":"key-00001"}"#,
                    )
                }),
                Duration::from_secs(2),
            ),
            (
                "202 mismatched client_request_id",
                Box::new(|| MockAction::json(202, accepted_json("789", "other-key"))),
                Duration::from_secs(2),
            ),
            (
                "202 unexpected status",
                Box::new(|| {
                    MockAction::json(
                        202,
                        r#"{"status":"pending","operation_id":"789","client_request_id":"key-00001"}"#,
                    )
                }),
                Duration::from_secs(2),
            ),
            (
                "unexpected 200",
                Box::new(|| MockAction::empty(200)),
                Duration::from_secs(2),
            ),
            (
                "302 redirect not followed",
                Box::new(|| MockAction::redirect("/elsewhere")),
                Duration::from_secs(2),
            ),
            (
                "truncated response body",
                Box::new(|| MockAction::truncated_body(202, 200, r#"{"status":"accepted""#)),
                Duration::from_secs(2),
            ),
            (
                "timeout",
                Box::new(|| {
                    MockAction::delayed_json(
                        202,
                        accepted_json("789", "key-00001"),
                        Duration::from_millis(400),
                    )
                }),
                Duration::from_millis(80),
            ),
        ];
        for (name, action, timeout) in cases {
            let (outcome, mutations, total) = run_open_with_action(action, timeout);
            let outcome = outcome.unwrap_or_else(|err| panic!("{name}: unexpected error {err:?}"));
            assert!(
                matches!(outcome, MutationOutcome::Unknown { .. }),
                "{name}: expected Unknown, got {outcome:?}"
            );
            assert_eq!(mutations, 1, "{name}: one mutation request");
            assert_eq!(
                total, 4,
                "{name}: construction 2 GETs + demo re-check GET + exactly 1 mutation request"
            );
        }
    }

    #[test]
    fn criterion2_clear_4xx_is_rejected_and_sent_once() {
        let (outcome, mutations, total) = run_open_with_action(
            || {
                MockAction::json(
                    400,
                    r#"{"code":3002,"error_message":"REQUEST_INVALID_PRICE"}"#,
                )
            },
            Duration::from_secs(2),
        );
        assert_eq!(
            outcome.unwrap(),
            MutationOutcome::Rejected {
                code: 3002,
                message: "REQUEST_INVALID_PRICE".to_string()
            }
        );
        assert_eq!(mutations, 1);
        assert_eq!(total, 4);

        let (outcome, mutations, total) = run_open_with_action(
            || MockAction::json(429, r#"{"code":3015,"error_message":"REQUEST_RATE_LIMIT"}"#),
            Duration::from_secs(2),
        );
        assert_eq!(
            outcome.unwrap(),
            MutationOutcome::Rejected {
                code: 3015,
                message: "REQUEST_RATE_LIMIT".to_string()
            }
        );
        assert_eq!(mutations, 1);
        assert_eq!(total, 4);
    }

    #[test]
    fn criterion3_adapter_creation_rejects_non_demo_missing_or_unreadable_flag() {
        for (name, account_action, expected_real, expected_missing) in [
            (
                "is_demo=false",
                MockAction::json(200, account_json(Some(false))),
                true,
                false,
            ),
            (
                "is_demo missing",
                MockAction::json(200, account_json(None)),
                false,
                true,
            ),
            (
                "account unreadable",
                MockAction::json(400, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#),
                false,
                false,
            ),
        ] {
            let server = MockServer::start(move |req, base| {
                if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
                    return MockAction::json(200, access_point_json(base));
                }
                if req.method == "GET" && req.target.ends_with("/account") {
                    return match (&account_action, name) {
                        (
                            MockAction::Respond {
                                status,
                                reason,
                                body,
                                delay,
                                extra_headers,
                                close,
                            },
                            _,
                        ) => MockAction::Respond {
                            status: *status,
                            reason,
                            body: body.clone(),
                            delay: *delay,
                            extra_headers: extra_headers.clone(),
                            close: *close,
                        },
                        _ => unreachable!(),
                    };
                }
                MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
            });
            let result = ExnessExecutionAdapter::new_with_extra_root_cert_pem_and_timeout(
                "acc-demo",
                test_credentials(&server.base_url),
                &server.cert_pem,
                Duration::from_secs(2),
            );
            let err = match result {
                Ok(_) => panic!("{name}: adapter creation must fail"),
                Err(err) => err,
            };
            if expected_real {
                assert!(
                    matches!(err, ExecutionError::RealAccountRejected),
                    "{name}: {err:?}"
                );
            } else if expected_missing {
                assert!(
                    matches!(err, ExecutionError::DemoFlagUnreadable),
                    "{name}: {err:?}"
                );
            } else {
                assert!(
                    matches!(err, ExecutionError::DemoCheckFailed(_)),
                    "{name}: {err:?}"
                );
            }
            assert_eq!(server.mutation_count(), 0, "{name}: zero mutations");
        }
    }

    #[test]
    fn criterion3_account_becoming_live_before_open_is_rejected_with_zero_mutations() {
        let account_calls = Arc::new(AtomicUsize::new(0));
        let calls_bg = Arc::clone(&account_calls);
        let server = MockServer::start(move |req, base| {
            if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
                return MockAction::json(200, access_point_json(base));
            }
            if req.method == "GET" && req.target.ends_with("/account") {
                let call = calls_bg.fetch_add(1, Ordering::SeqCst);
                return MockAction::json(200, account_json(Some(call == 0)));
            }
            if req.method == "POST" && req.target.ends_with("/positions") {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("789", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        assert_eq!(account_calls.load(Ordering::SeqCst), 1);
        server.clear_requests();
        let err = adapter
            .open_position(valid_request(), auth(), "key-00001")
            .expect_err("account changed to live must be rejected");
        assert!(
            matches!(err, ExecutionError::RealAccountRejected),
            "{err:?}"
        );
        assert_eq!(server.mutation_count(), 0);
        assert_eq!(server.requests().len(), 1, "only the demo re-check GET ran");
    }

    #[test]
    fn criterion3_account_becoming_live_between_two_orders_rejects_second() {
        let account_calls = Arc::new(AtomicUsize::new(0));
        let calls_bg = Arc::clone(&account_calls);
        let server = MockServer::start(move |req, base| {
            if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
                return MockAction::json(200, access_point_json(base));
            }
            if req.method == "GET" && req.target.ends_with("/account") {
                let call = calls_bg.fetch_add(1, Ordering::SeqCst);
                return MockAction::json(200, account_json(Some(call < 2)));
            }
            if req.method == "POST" && req.target.ends_with("/positions") {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("789", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let first = adapter
            .open_position(valid_request(), auth(), "key-00001")
            .expect("first order");
        assert!(matches!(first, MutationOutcome::Accepted { .. }));
        assert_eq!(server.mutation_count(), 1);
        let err = adapter
            .open_position(valid_request(), auth(), "key-00002")
            .expect_err("second order after live switch must be rejected");
        assert!(
            matches!(err, ExecutionError::RealAccountRejected),
            "{err:?}"
        );
        assert_eq!(server.mutation_count(), 1, "no second mutation sent");
    }

    #[test]
    fn criterion3_missing_or_unreadable_flag_before_open_is_rejected() {
        for (name, second_account) in [
            ("missing", account_json(None)),
            (
                "unreadable",
                r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#.to_string(),
            ),
        ] {
            let account_calls = Arc::new(AtomicUsize::new(0));
            let calls_bg = Arc::clone(&account_calls);
            let second_account_bg = second_account.clone();
            let server = MockServer::start(move |req, base| {
                if req.method == "GET" && req.target.starts_with("/v1/trading/access-point") {
                    return MockAction::json(200, access_point_json(base));
                }
                if req.method == "GET" && req.target.ends_with("/account") {
                    let call = calls_bg.fetch_add(1, Ordering::SeqCst);
                    if call == 0 {
                        return MockAction::json(200, account_json(Some(true)));
                    }
                    if name == "missing" {
                        return MockAction::json(200, second_account_bg.clone());
                    }
                    return MockAction::json(400, second_account_bg.clone());
                }
                if req.method == "POST" && req.target.ends_with("/positions") {
                    let key = req.header("exn-idempotency-key").unwrap_or("");
                    return MockAction::json(202, accepted_json("789", key));
                }
                MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
            });
            let adapter = adapter_for(&server);
            server.clear_requests();
            let err = adapter
                .open_position(valid_request(), auth(), "key-00001")
                .expect_err("unreadable or missing is_demo before open must be rejected");
            if name == "missing" {
                assert!(
                    matches!(err, ExecutionError::DemoFlagUnreadable),
                    "{name}: {err:?}"
                );
            } else {
                assert!(
                    matches!(err, ExecutionError::DemoCheckFailed(_)),
                    "{name}: {err:?}"
                );
            }
            assert_eq!(server.mutation_count(), 0, "{name}: zero mutations");
        }
    }

    #[test]
    fn criterion4_open_position_body_headers_and_signature_match_spec() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "POST" && req.target == "/v1/trading/accounts/123456/positions" {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("789", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let request = valid_request().with_take_profit(dec("1.09500"));
        let outcome = adapter
            .open_position(request, auth(), "order-key-0001")
            .expect("open position");
        assert_eq!(
            outcome,
            MutationOutcome::Accepted {
                operation_id: "789".to_string(),
                client_request_id: "order-key-0001".to_string()
            }
        );
        let mutations = server.mutation_requests();
        assert_eq!(mutations.len(), 1, "SL must be in the same single request");
        let req = &mutations[0];
        assert_eq!(req.method, "POST");
        assert_eq!(req.target, "/v1/trading/accounts/123456/positions");
        assert_eq!(req.header("content-type"), Some("application/json"));
        assert!(
            req.header("user-agent")
                .is_some_and(|ua| ua.starts_with("AIGES-Execution/")),
            "user-agent identifies the integration"
        );
        assert_eq!(req.header("exn-idempotency-key"), Some("order-key-0001"));
        let body: Value = serde_json::from_slice(&req.body).expect("JSON body");
        assert_eq!(body["instrument"], "EURUSD");
        assert_eq!(body["side"], "buy");
        assert_eq!(body["volume"], "0.01");
        assert_eq!(body["stop_loss_price"], "1.08");
        assert_eq!(body["take_profit_price"], "1.095");
        let payload = verify_signed_request(req);
        assert_eq!(payload["method"], "POST");
        assert_eq!(payload["path"], "/v1/trading/accounts/123456/positions");
        assert_eq!(payload["idempotency_key"], "order-key-0001");
    }

    #[test]
    fn criterion4_amend_and_tighten_sl_sign_exact_path_and_body() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "PATCH" && req.target == "/v1/trading/accounts/123456/orders/2001" {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("900", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let amendment =
            OrderAmendment::set_stop_loss(dec("1.08100")).with_take_profit(PriceChange::Remove);
        let outcome = adapter
            .amend_for_test("2001", amendment, auth(), "amend-key-001")
            .expect("amend");
        assert!(matches!(outcome, MutationOutcome::Accepted { .. }));
        let mutations = server.mutation_requests();
        assert_eq!(mutations.len(), 1);
        let req = &mutations[0];
        assert_eq!(req.method, "PATCH");
        assert_eq!(req.target, "/v1/trading/accounts/123456/orders/2001");
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["stop_loss_price"], "1.081");
        assert!(body["take_profit_price"].is_null());
        assert!(body.get("price").is_none());
        verify_signed_request(req);

        let outcome = adapter
            .tighten_stop_loss(
                "2001",
                dec("1.08200"),
                Side::Buy,
                dec("1.08100"),
                "tight-key-001",
            )
            .expect("tighten stop loss without OrderAuthorization");
        assert!(matches!(outcome, MutationOutcome::Accepted { .. }));
        let mutations = server.mutation_requests();
        assert_eq!(mutations.len(), 2);
        let req = &mutations[1];
        assert_eq!(req.method, "PATCH");
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["stop_loss_price"], "1.082");
        verify_signed_request(req);

        server.clear_requests();
        let err = adapter
            .tighten_stop_loss(
                "2001",
                dec("1.08000"),
                Side::Buy,
                dec("1.08100"),
                "tight-key-002",
            )
            .expect_err("loosening stop loss is not a tightening");
        assert!(matches!(err, ExecutionError::InvalidRequest(_)), "{err:?}");
        assert!(
            server.requests().is_empty(),
            "invalid tighten must not use network"
        );

        let outcome = adapter
            .tighten_stop_loss(
                "2001",
                dec("1.07900"),
                Side::Sell,
                dec("1.08000"),
                "tight-key-003",
            )
            .expect("sell tightening lowers stop loss");
        assert!(matches!(outcome, MutationOutcome::Accepted { .. }));
        let req = &server.mutation_requests()[0];
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["stop_loss_price"], "1.079");
    }

    #[test]
    fn criterion4_close_position_full_and_partial_sign_path_with_query() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "DELETE"
                && req
                    .target
                    .starts_with("/v1/trading/accounts/123456/positions/3001")
            {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("901", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let outcome = adapter
            .close_position("3001", None, "close-key-001")
            .expect("full close");
        assert!(matches!(outcome, MutationOutcome::Accepted { .. }));
        let outcome = adapter
            .close_position("3001", Some(dec("0.01")), "close-key-002")
            .expect("partial close");
        assert!(matches!(outcome, MutationOutcome::Accepted { .. }));
        let mutations = server.mutation_requests();
        assert_eq!(mutations.len(), 2);
        assert_eq!(mutations[0].method, "DELETE");
        assert_eq!(
            mutations[0].target,
            "/v1/trading/accounts/123456/positions/3001"
        );
        assert!(mutations[0].body.is_empty());
        let payload = verify_signed_request(&mutations[0]);
        assert_eq!(
            payload["path"],
            "/v1/trading/accounts/123456/positions/3001"
        );
        assert_eq!(
            payload["body_hash"],
            aiges_data::providers::exness::EMPTY_BODY_HASH
        );

        assert_eq!(
            mutations[1].target,
            "/v1/trading/accounts/123456/positions/3001?volume=0.01"
        );
        let payload = verify_signed_request(&mutations[1]);
        assert_eq!(
            payload["path"], "/v1/trading/accounts/123456/positions/3001?volume=0.01",
            "signed path must include the query exactly as sent"
        );

        server.clear_requests();
        assert!(matches!(
            adapter.close_position("3001", Some(dec("0.00")), "close-key-003"),
            Err(ExecutionError::InvalidRequest(_))
        ));
        assert!(matches!(
            adapter.close_position("abc", None, "close-key-004"),
            Err(ExecutionError::InvalidIdentifier { .. })
        ));
        assert!(server.requests().is_empty());
    }

    #[test]
    fn criterion5_validation_rejects_bad_values_before_any_network() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "POST" && req.target.ends_with("/positions") {
                let key = req.header("exn-idempotency-key").unwrap_or("");
                return MockAction::json(202, accepted_json("789", key));
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let cases: Vec<(&str, OpenPositionRequest)> = vec![
            (
                "volume zero",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.00"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "volume below min",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.005"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "volume not aligned to step",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.015"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "volume above max",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("201"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "buy stop loss above reference",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.01"),
                    dec("1.09000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "sell stop loss below reference",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Sell,
                    dec("0.01"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "stop loss zero",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.01"),
                    dec("0.00"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "buy take profit below reference",
                valid_request().with_take_profit(dec("1.08000")),
            ),
            (
                "take profit zero",
                valid_request().with_take_profit(dec("0.00")),
            ),
            (
                "price scale above point_digits",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.01"),
                    dec("1.080001"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "invalid instrument",
                OpenPositionRequest::new(
                    "EUR/USD",
                    Side::Buy,
                    dec("0.01"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
            ),
            (
                "invalid constraints",
                OpenPositionRequest::new(
                    "EURUSD",
                    Side::Buy,
                    dec("0.01"),
                    dec("1.08000"),
                    dec("1.08500"),
                    InstrumentConstraints::new(dec("0.01"), dec("200"), dec("0.00"), 5),
                ),
            ),
        ];
        for (name, request) in cases {
            server.clear_requests();
            let err = adapter
                .open_position(request, auth(), "key-00001")
                .expect_err("invalid request must be rejected");
            assert!(
                matches!(err, ExecutionError::InvalidRequest(_)),
                "{name}: {err:?}"
            );
            assert!(
                server.requests().is_empty(),
                "{name}: no network call before validation, saw {}",
                server.requests().len()
            );
        }
        server.clear_requests();
        let err = adapter
            .open_position(valid_request(), auth(), "bad key")
            .expect_err("invalid idempotency key must be rejected");
        assert!(
            matches!(err, ExecutionError::InvalidIdempotencyKey),
            "{err:?}"
        );
        assert!(server.requests().is_empty());
    }

    #[test]
    fn criterion4_snapshot_and_operation_status_parse_through_real_get_paths() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "GET" && req.target == "/v1/trading/accounts/123456/snapshot" {
                return MockAction::json(
                    200,
                    r#"{
                        "orders": [{
                            "order_id": "1001",
                            "position_id": "2001",
                            "order_type": "sltp",
                            "state": "placed",
                            "direction": "buy",
                            "instrument": "EURUSD",
                            "price": "1.0800",
                            "stop_loss_price": "1.0750",
                            "take_profit_price": null,
                            "create_time": "2026-12-14T11:46:30+00:00",
                            "volume": "1.0"
                        }],
                        "positions": [{
                            "position_id": "2001",
                            "direction": "buy",
                            "instrument": "EURUSD",
                            "initial_volume": "1.0",
                            "volume": "1.0",
                            "open_price": "1.0800",
                            "state": "open",
                            "margin_rate": "1.0",
                            "create_time": "2026-12-14T11:46:30+00:00",
                            "commission": "0",
                            "swap": "0"
                        }],
                        "account_state": {
                            "balance": "10000.00",
                            "equity": "10000.00",
                            "used_margin": "100.00"
                        }
                    }"#,
                );
            }
            if req.method == "GET" && req.target == "/v1/trading/accounts/123456/operations/789" {
                return MockAction::json(
                    200,
                    r#"{
                        "operation_id": "789",
                        "status": "rejected",
                        "request_type": "modify_order",
                        "client_request_id": "amend-key-001",
                        "error_code": 5005,
                        "error_message": "TRADING_RULE_INVALID_PRICE_LEVELS",
                        "created_at": "2026-05-11T10:00:00.000000Z",
                        "updated_at": "2026-05-11T10:00:00.050000Z"
                    }"#,
                );
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let snapshot = adapter.snapshot().expect("snapshot");
        assert_eq!(snapshot.orders.len(), 1);
        assert_eq!(snapshot.orders[0].order_id, "1001");
        assert_eq!(snapshot.orders[0].order_type, OrderType::Sltp);
        assert_eq!(snapshot.orders[0].state, OrderState::Placed);
        assert_eq!(snapshot.orders[0].stop_loss_price, Some(dec("1.0750")));
        assert_eq!(snapshot.orders[0].take_profit_price, None);
        assert_eq!(snapshot.positions.len(), 1);
        assert_eq!(snapshot.positions[0].position_id, "2001");
        assert_eq!(snapshot.positions[0].direction, Side::Buy);
        assert_eq!(snapshot.positions[0].state, PositionState::Open);
        assert_eq!(snapshot.positions[0].volume, dec("1.0"));
        assert_eq!(snapshot.account_state.balance, dec("10000.00"));
        assert_eq!(snapshot.account_state.equity, dec("10000.00"));
        assert_eq!(snapshot.account_state.used_margin, dec("100.00"));

        let status = adapter.operation_status("789").expect("operation status");
        assert_eq!(status.operation_id, "789");
        assert_eq!(status.status, OperationState::Rejected);
        assert_eq!(status.request_type, Some(TradingRequestType::ModifyOrder));
        assert_eq!(status.client_request_id.as_deref(), Some("amend-key-001"));
        assert_eq!(status.error_code, Some(5005));
        assert_eq!(
            status.error_message.as_deref(),
            Some("TRADING_RULE_INVALID_PRICE_LEVELS")
        );

        let gets = server.requests();
        let snapshot_req = gets
            .iter()
            .find(|r| r.target.ends_with("/snapshot"))
            .expect("snapshot GET");
        let payload = verify_signed_request(snapshot_req);
        assert_eq!(payload["method"], "GET");
        assert_eq!(payload["path"], "/v1/trading/accounts/123456/snapshot");
        let status_req = gets
            .iter()
            .find(|r| r.target.ends_with("/operations/789"))
            .expect("operation GET");
        let payload = verify_signed_request(status_req);
        assert_eq!(
            payload["path"],
            "/v1/trading/accounts/123456/operations/789"
        );

        assert!(matches!(
            adapter.operation_status("abc"),
            Err(ExecutionError::InvalidIdentifier { .. })
        ));
    }

    #[test]
    fn criterion7_secrets_never_appear_in_debug_or_errors() {
        let server = MockServer::start(|req, base| {
            if let Some(action) = route_gets(req, base) {
                return action;
            }
            if req.method == "POST" && req.target.ends_with("/positions") {
                return MockAction::json(
                    400,
                    r#"{"code":3000,"error_message":"REQUEST_INVALID account 123456 api exnsk-test-local"}"#,
                );
            }
            if req.method == "GET" && req.target.ends_with("/operations/789") {
                return MockAction::json(
                    400,
                    r#"{"code":3000,"error_message":"REQUEST_INVALID","description":"account 123456"}"#,
                );
            }
            if req.method == "GET" && req.target.ends_with("/operations/790") {
                return MockAction::json(
                    200,
                    r#"{"operation_id":"790","status":"rejected","created_at":"2026-05-11T10:00:00Z","updated_at":"2026-05-11T10:00:01Z","error_code":3000,"error_message":"REJECTED account 123456 api exnsk-test-local","description":"account 123456 exnsk-test-local"}"#,
                );
            }
            MockAction::json(404, r#"{"code":3000,"error_message":"REQUEST_INVALID"}"#)
        });
        let adapter = adapter_for(&server);
        let debug = format!("{adapter:?}");
        assert!(
            debug.contains("***3456"),
            "masked account expected: {debug}"
        );
        for secret in [TEST_API_KEY, TEST_ACCOUNT_ID, &"07".repeat(32)] {
            assert!(!debug.contains(secret), "Debug leaked secret: {debug}");
        }

        let outcome = adapter
            .open_position(valid_request(), auth(), "key-00001")
            .expect("rejected response is an outcome");
        match &outcome {
            MutationOutcome::Rejected { message, .. } => {
                assert!(
                    !message.contains(TEST_ACCOUNT_ID),
                    "message leaked account: {message}"
                );
                assert!(
                    !message.contains(TEST_API_KEY),
                    "message leaked api key: {message}"
                );
                assert!(message.contains("***3456"));
            }
            other => panic!("expected Rejected, got {other:?}"),
        }
        let outcome_debug = format!("{outcome:?}");
        assert!(!outcome_debug.contains(TEST_ACCOUNT_ID));
        assert!(!outcome_debug.contains(TEST_API_KEY));

        let read_err = adapter
            .operation_status("789")
            .expect_err("GET 400 must error");
        let text = format!("{read_err} {read_err:?}");
        assert!(
            !text.contains(TEST_ACCOUNT_ID),
            "error leaked account: {text}"
        );
        assert!(!text.contains(TEST_API_KEY), "error leaked api key: {text}");

        let op_status = adapter
            .operation_status("790")
            .expect("parsed operation status");
        let op_text = format!("{op_status:?}");
        assert!(
            !op_text.contains(TEST_ACCOUNT_ID),
            "operation status leaked account: {op_text}"
        );
        assert!(
            !op_text.contains(TEST_API_KEY),
            "operation status leaked api key: {op_text}"
        );
        assert!(op_text.contains("***3456"));
        assert!(op_text.contains("[REDACTED]"));

        let validation_err = adapter
            .open_position(
                OpenPositionRequest::new(
                    "EUR/USD",
                    Side::Buy,
                    dec("0.01"),
                    dec("1.08000"),
                    dec("1.08500"),
                    constraints(),
                ),
                auth(),
                "key-00001",
            )
            .expect_err("invalid instrument");
        let text = format!("{validation_err} {validation_err:?}");
        assert!(!text.contains(TEST_ACCOUNT_ID));
        assert!(!text.contains(TEST_API_KEY));
        assert!(!text.contains(&"07".repeat(32)));
    }

    #[test]
    fn parsing_operation_status_rejects_missing_or_unknown_values() {
        let valid = serde_json::json!({
            "operation_id": "789",
            "status": "confirmed",
            "request_type": "open_position",
            "client_request_id": "order-key-0001",
            "created_at": "2026-05-11T10:00:00.000000Z",
            "updated_at": "2026-05-11T10:00:00.123000Z"
        });
        let parsed = parse_operation_status(&valid).unwrap();
        assert_eq!(parsed.status, OperationState::Confirmed);
        assert_eq!(parsed.request_type, Some(TradingRequestType::OpenPosition));

        for status in ["pending", "confirmed", "rejected", "failed"] {
            let mut value = valid.clone();
            value["status"] = Value::String(status.to_string());
            assert!(parse_operation_status(&value).is_ok(), "status {status}");
        }
        for field in ["operation_id", "status", "created_at", "updated_at"] {
            let mut value = valid.clone();
            value.as_object_mut().unwrap().remove(field);
            assert!(
                matches!(
                    parse_operation_status(&value),
                    Err(ExecutionError::InvalidResponse(_))
                ),
                "missing {field} must error"
            );
        }
        let mut unknown_status = valid.clone();
        unknown_status["status"] = Value::String("weird".to_string());
        assert!(matches!(
            parse_operation_status(&unknown_status),
            Err(ExecutionError::InvalidResponse(_))
        ));
        let mut unknown_type = valid.clone();
        unknown_type["request_type"] = Value::String("weird".to_string());
        assert!(matches!(
            parse_operation_status(&unknown_type),
            Err(ExecutionError::InvalidResponse(_))
        ));
        let mut bad_id = valid.clone();
        bad_id["operation_id"] = Value::String("abc".to_string());
        assert!(matches!(
            parse_operation_status(&bad_id),
            Err(ExecutionError::InvalidResponse(_))
        ));
        let mut bad_time = valid.clone();
        bad_time["created_at"] = Value::String("not-a-time".to_string());
        assert!(matches!(
            parse_operation_status(&bad_time),
            Err(ExecutionError::InvalidResponse(_))
        ));
    }

    #[test]
    fn parsing_snapshot_rejects_missing_or_unknown_values() {
        let valid = serde_json::json!({
            "orders": [{
                "order_id": "1001",
                "order_type": "limit",
                "state": "placed",
                "direction": "sell",
                "instrument": "EURUSD",
                "stop_loss_price": "1.0900",
                "take_profit_price": null,
                "create_time": "2026-12-14T11:46:30+00:00",
                "reason": "dealer"
            }],
            "positions": [{
                "position_id": "2001",
                "direction": "buy",
                "instrument": "EURUSD",
                "volume": "0.01",
                "state": "open",
                "create_time": "2026-12-14T11:46:30+00:00"
            }],
            "account_state": {
                "balance": "10000.00",
                "equity": "10000.00",
                "used_margin": "100.00"
            }
        });
        let snapshot = parse_trading_snapshot(&valid).unwrap();
        assert_eq!(snapshot.orders[0].direction, Some(Side::Sell));
        assert_eq!(snapshot.orders[0].reason, Some(OrderReason::Dealer));
        assert_eq!(snapshot.positions[0].volume, dec("0.01"));

        for field in ["orders", "positions", "account_state"] {
            let mut value = valid.clone();
            value.as_object_mut().unwrap().remove(field);
            assert!(
                matches!(
                    parse_trading_snapshot(&value),
                    Err(ExecutionError::InvalidResponse(_))
                ),
                "missing {field} must error"
            );
        }
        let mut missing_volume = valid.clone();
        missing_volume["positions"][0]
            .as_object_mut()
            .unwrap()
            .remove("volume");
        assert!(matches!(
            parse_trading_snapshot(&missing_volume),
            Err(ExecutionError::InvalidResponse(_))
        ));
        let mut missing_balance = valid.clone();
        missing_balance["account_state"]
            .as_object_mut()
            .unwrap()
            .remove("balance");
        assert!(matches!(
            parse_trading_snapshot(&missing_balance),
            Err(ExecutionError::InvalidResponse(_))
        ));
        for (pointer, bad_value, name) in [
            (
                "/positions/0/state",
                Value::String("weird".to_string()),
                "position state",
            ),
            (
                "/orders/0/state",
                Value::String("weird".to_string()),
                "order state",
            ),
            (
                "/orders/0/order_type",
                Value::String("weird".to_string()),
                "order type",
            ),
            (
                "/positions/0/direction",
                Value::String("sideways".to_string()),
                "direction",
            ),
            (
                "/orders/0/reason",
                Value::String("weird".to_string()),
                "order reason",
            ),
            (
                "/positions/0/volume",
                Value::String("not-a-number".to_string()),
                "decimal",
            ),
        ] {
            let mut value = valid.clone();
            *value.pointer_mut(pointer).unwrap() = bad_value;
            assert!(
                matches!(
                    parse_trading_snapshot(&value),
                    Err(ExecutionError::InvalidResponse(_))
                ),
                "{name} must error"
            );
        }
    }
}
