//! Fill model SAKSI (`SAKSI-C01`..`C09`, `C11`, `C15`; batch P0C-01 bagian B).
//!
//! Pure functions only: no SQLite, network, system clock, or `f64`. Prices are integer
//! points on the instrument grid, money and lots are `Decimal`, time is UTC milliseconds.
//! The legacy IDX path (`simulate_single_candidate`) is untouched (K-13).

mod engine;
mod money;
mod report;

pub use engine::{simulate_fill, simulate_run};
pub use report::{proportion_report, Proportion, ProportionConclusion, ProportionReport};

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::fmt;

/// Version of this fill model; carried by every [`FillOutcome`].
pub const FILL_SIMULATOR_VERSION: &str = "aiges-saksi-fill-v0.2.0";

/// UTC milliseconds since the Unix epoch.
pub type TimeMs = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillDirection {
    Long,
    Short,
}

/// A price as given by the caller: already in points, or a decimal price that must sit on the grid.
#[derive(Clone, Debug, PartialEq)]
pub enum PriceInput {
    Points(i64),
    Decimal(Decimal),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FillInstrument {
    pub symbol: String,
    pub digits: u32,
    pub contract_size: Decimal,
    pub lot_step: Decimal,
    pub lot_min: Decimal,
    pub base_ccy: String,
    pub quote_ccy: String,
    /// Minimum price increment in points (1 when the tick equals the last digit).
    pub tick_points: i64,
}

impl FillInstrument {
    /// Converts a price to integer points; off-grid prices are a typed error (`SAKSI-C05`).
    pub fn to_points(&self, price: &PriceInput) -> Result<i64, FillError> {
        let off_grid = |raw: String| FillError::PriceOffGrid {
            raw,
            digits: self.digits,
        };
        if self.tick_points <= 0 {
            return Err(FillError::InvalidInstrument("tick_points must be > 0"));
        }
        if self.digits > 12 {
            return Err(FillError::InvalidInstrument("digits must be <= 12"));
        }
        let points = match price {
            PriceInput::Points(p) => *p,
            PriceInput::Decimal(d) => {
                let scaled = d
                    .checked_mul(Decimal::from(10_i64.pow(self.digits)))
                    .ok_or_else(|| off_grid(d.to_string()))?;
                if !scaled.fract().is_zero() {
                    return Err(off_grid(d.to_string()));
                }
                scaled.to_i64().ok_or_else(|| off_grid(d.to_string()))?
            }
        };
        if points % self.tick_points != 0 {
            return Err(off_grid(points.to_string()));
        }
        Ok(points)
    }

    fn point_value(&self) -> Decimal {
        Decimal::new(1, self.digits)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    pub t: TimeMs,
    pub seq: u64,
    pub bid: i64,
    pub ask: i64,
    /// Receive time, when recorded (clock-skew check).
    pub received_t: Option<TimeMs>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub open_t: TimeMs,
    pub close_t: TimeMs,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
}

/// Half-open interval `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub start: TimeMs,
    pub end: TimeMs,
}

impl Interval {
    pub fn contains(&self, t: TimeMs) -> bool {
        self.start <= t && t < self.end
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitEvent {
    pub event_id: String,
    pub signal_id: String,
    pub seq: u64,
    pub t: TimeMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapSource {
    Observed,
    Estimated,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwapProfile {
    pub long_points_per_lot: Decimal,
    pub short_points_per_lot: Decimal,
    /// Rollover time of day, minutes after 00:00 UTC.
    pub rollover_minute_utc: u32,
    /// Multiplier per rollover weekday, Monday first.
    pub multipliers: [u32; 7],
    pub source: SwapSource,
    pub swap_free: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QualityParams {
    pub max_feed_gap_ms: Option<i64>,
    pub reference_spread_points: Option<i64>,
    pub spread_spike_multiple: Option<i64>,
    pub max_clock_skew_ms: Option<i64>,
}

/// Versioned simulation assumptions (`SAKSI-C01`, `C08`).
#[derive(Clone, Debug, PartialEq)]
pub struct FillParams {
    pub version: String,
    pub latency_ms: i64,
    pub slippage_points: i64,
    /// Commission per lot per side, in account currency.
    pub commission_per_lot_side: Decimal,
    pub lots: Decimal,
    pub swap: Option<SwapProfile>,
    pub quality: QualityParams,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FillSignal {
    pub signal_id: String,
    pub direction: FillDirection,
    pub t0: TimeMs,
    /// Account evaluation time (K-51); `None` means `t0`.
    pub account_eval_t: Option<TimeMs>,
    pub entry_zone: (PriceInput, PriceInput),
    pub sl: PriceInput,
    pub tp: Option<PriceInput>,
    pub expiry: TimeMs,
    pub timeout: TimeMs,
}

/// Where the quote-to-account conversion rate comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionSource {
    /// The instrument's own quotes (account currency is the base currency).
    OwnPair,
}

#[derive(Clone, Copy, Debug)]
pub struct FillInput<'a> {
    pub instrument: &'a FillInstrument,
    pub account_ccy: &'a str,
    pub params: &'a FillParams,
    pub signal: &'a FillSignal,
    pub quotes: &'a [Quote],
    /// Bars without ticks during the entry window (wick evidence only).
    pub entry_bars: &'a [Bar],
    /// Bars without ticks after the fill (bar-only exits, `SAKSI-C03`).
    pub bars_after_fill: &'a [Bar],
    pub non_tradable: &'a [Interval],
    pub exit_events: &'a [ExitEvent],
    /// `LOCKOUT` intervals, sorted by start.
    pub lockouts: &'a [Interval],
    pub cancel_confirmed: bool,
    pub conversion: Option<ConversionSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillStatus {
    OpenAtEnd,
    FilledClosed,
    ExpiredUnfilled,
    UnfilledNoQuoteEvidence,
    NotExecutable,
    Blocked,
    Incomplete,
    NotCreatedLockout,
    NotCreatedExpired,
    Cancelled,
    CancelUnconfirmed,
}

impl FillStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAtEnd => "OPEN_AT_END",
            Self::FilledClosed => "FILLED_CLOSED",
            Self::ExpiredUnfilled => "EXPIRED_UNFILLED",
            Self::UnfilledNoQuoteEvidence => "UNFILLED_NO_QUOTE_EVIDENCE",
            Self::NotExecutable => "NOT_EXECUTABLE",
            Self::Blocked => "BLOCKED",
            Self::Incomplete => "INCOMPLETE",
            Self::NotCreatedLockout => "NOT_CREATED_LOCKOUT",
            Self::NotCreatedExpired => "NOT_CREATED_EXPIRED",
            Self::Cancelled => "CANCELLED",
            Self::CancelUnconfirmed => "CANCEL_UNCONFIRMED",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    MarketableAtActivation,
    RestingCrossed,
}

impl FillKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MarketableAtActivation => "marketable_at_activation",
            Self::RestingCrossed => "resting_crossed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneFlag {
    BelowZone,
    AboveZone,
}

impl ZoneFlag {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BelowZone => "below_zone",
            Self::AboveZone => "above_zone",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    Sl,
    Tp,
    ExitEvent,
    Timeout,
}

impl ExitReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sl => "SL",
            Self::Tp => "TP",
            Self::ExitEvent => "EXIT_EVENT",
            Self::Timeout => "TIMEOUT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillRecord {
    pub t: TimeMs,
    pub seq: u64,
    pub price: i64,
    pub kind: FillKind,
    pub zone_flag: Option<ZoneFlag>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitRecord {
    pub t: TimeMs,
    /// Sequence number of the exit quote; `None` for a bar-only exit.
    pub seq: Option<u64>,
    pub price: i64,
    pub reason: ExitReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitEventResult {
    Executed,
    NotApplicableDuplicate,
    RejectedOutOfOrder,
    IgnoredOtherSignal,
    NotApplicableClosed,
    NotApplicableNoPosition,
    Pending,
}

impl ExitEventResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Executed => "executed",
            Self::NotApplicableDuplicate => "not_applicable_duplicate",
            Self::RejectedOutOfOrder => "rejected_out_of_order",
            Self::IgnoredOtherSignal => "ignored_other_signal",
            Self::NotApplicableClosed => "not_applicable_closed",
            Self::NotApplicableNoPosition => "not_applicable_no_position",
            Self::Pending => "pending",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitEventLogEntry {
    pub event_id: String,
    pub result: ExitEventResult,
}

/// Explanations attached to an outcome. `Display` gives the report text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FillNote {
    PriceOffGrid { raw: String, digits: u32 },
    BlockedNonTradable,
    BarTouchNoQuoteEvidence,
    FrozenNonTradable,
    BarSlAndTpAmbiguous,
    BarSlAndExitEventAmbiguous,
    BarStartsBeforeFillAmbiguous,
    BarTpUnresolved,
    BarOnlyMarketExitNoQuote,
    FeedGapSpansLevel { from: TimeMs, to: TimeMs },
    ConversionUnavailable,
}

pub(crate) fn iso_ms(t: TimeMs) -> String {
    match chrono::DateTime::<chrono::Utc>::from_timestamp_millis(t) {
        Some(dt) => dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        None => format!("{t}ms"),
    }
}

impl fmt::Display for FillNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PriceOffGrid { raw, digits } => {
                write!(f, "price {raw} is not on the {digits}-digit grid")
            }
            Self::BlockedNonTradable => {
                f.write_str("signal issued while instrument not tradable (SAKSI-C06)")
            }
            Self::BarTouchNoQuoteEvidence => f.write_str(
                "bar touched the zone but no executable quote proves a fill (SAKSI-C02)",
            ),
            Self::FrozenNonTradable => f.write_str(
                "position frozen during non-tradable interval; exposure kept (SAKSI-C06)",
            ),
            Self::BarSlAndTpAmbiguous => {
                f.write_str("SL and TP inside one bar without ticks: SL first (SAKSI-C03)")
            }
            Self::BarSlAndExitEventAmbiguous => {
                f.write_str("SL and exit event inside one bar without ticks: SL first (SAKSI-C03)")
            }
            Self::BarStartsBeforeFillAmbiguous => f.write_str(
                "SL inside a bar that opened before the fill: SL first, ambiguous (SAKSI-C03)",
            ),
            Self::BarTpUnresolved => f.write_str(
                "TP inside a bar that opened before the fill or with a due market exit: unresolved",
            ),
            Self::BarOnlyMarketExitNoQuote => {
                f.write_str("market exit due inside a bar without ticks; no executable quote")
            }
            Self::FeedGapSpansLevel { from, to } => write!(
                f,
                "feed gap {} -> {} spans a protective level; order of events unknown",
                iso_ms(*from),
                iso_ms(*to)
            ),
            Self::ConversionUnavailable => {
                f.write_str("no valid conversion quote; valuation incomplete (SAKSI-C08)")
            }
        }
    }
}

/// Quote indices (positions in the input slice) flagged by the quality scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QualityReport {
    pub feed_gaps: Vec<(TimeMs, TimeMs)>,
    pub out_of_order: Vec<usize>,
    pub duplicates: Vec<usize>,
    pub invalid: Vec<usize>,
    pub spread_spikes: Vec<usize>,
    pub clock_skew: Vec<usize>,
}

impl QualityReport {
    pub fn is_empty(&self) -> bool {
        self.feed_gaps.is_empty()
            && self.out_of_order.is_empty()
            && self.duplicates.is_empty()
            && self.invalid.is_empty()
            && self.spread_spikes.is_empty()
            && self.clock_skew.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteSide {
    Bid,
    Ask,
}

impl QuoteSide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bid => "bid",
            Self::Ask => "ask",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversionUsed {
    None,
    OwnPair {
        quote_t: TimeMs,
        side: QuoteSide,
        rate: Decimal,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapDetail {
    pub nights: u32,
    pub source: SwapSource,
}

/// Money in account currency, rounded for the report (2 dp, `R` 4 dp).
#[derive(Clone, Debug, PartialEq)]
pub struct MoneyBreakdown {
    pub price_pnl: Decimal,
    pub commission: Decimal,
    pub swap: Decimal,
    pub total_pnl: Decimal,
    pub planned_risk_budget: Decimal,
    pub planned_risk_at_fill: Decimal,
    /// `SAKSI-C15`: total PnL after costs ÷ `planned_risk` (worst entry).
    pub r: Decimal,
    pub r_budget: Decimal,
    /// Diagnostic only, never mixed with `r`; `None` when `planned_risk_at_fill <= 0`.
    pub r_at_fill: Option<Decimal>,
    pub actual_simulated_risk: Decimal,
    pub spread_cost_entry: Decimal,
    pub slippage_points_entry: i64,
    pub slippage_points_exit: i64,
    pub conversion: ConversionUsed,
    pub swap_detail: Option<SwapDetail>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FillOutcome {
    pub simulator_version: &'static str,
    pub params_version: String,
    pub status: FillStatus,
    pub fill: Option<FillRecord>,
    pub exit: Option<ExitRecord>,
    pub ambiguous: bool,
    pub stale_mark: Option<i64>,
    pub cancel_t: Option<TimeMs>,
    pub notes: Vec<FillNote>,
    pub exit_event_log: Vec<ExitEventLogEntry>,
    pub quality: QualityReport,
    pub money: Option<MoneyBreakdown>,
}

/// Malformed input. Never a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FillError {
    PriceOffGrid {
        raw: String,
        digits: u32,
    },
    /// Run configuration with `latency_ms <= 0` (`P0B-04-A15`).
    NonPositiveLatency(i64),
    /// The pure function accepts 0 (`SAKSI-C01` inclusive), never a negative latency.
    NegativeLatency(i64),
    NegativeSlippage(i64),
    ExpiryBeforeT0,
    TimeoutBeforeT0,
    AccountEvalBeforeT0,
    NonPositiveLots,
    LotsBelowMinimum,
    LotsOffStep,
    InvalidInstrument(&'static str),
    InvalidEntryZone,
    InvalidProtectiveLevels,
    InvalidInterval {
        start: TimeMs,
        end: TimeMs,
    },
    LockoutsNotSorted,
    InvalidBar {
        open_t: TimeMs,
    },
    InvalidSwapProfile,
    TimeOverflow,
}

impl fmt::Display for FillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PriceOffGrid { raw, digits } => {
                write!(f, "price {raw} is not on the {digits}-digit grid")
            }
            Self::NonPositiveLatency(v) => write!(f, "run latency_ms must be > 0, got {v}"),
            Self::NegativeLatency(v) => write!(f, "latency_ms must be >= 0, got {v}"),
            Self::NegativeSlippage(v) => write!(f, "slippage_points must be >= 0, got {v}"),
            Self::ExpiryBeforeT0 => f.write_str("expiry is before t0"),
            Self::TimeoutBeforeT0 => f.write_str("timeout is before t0"),
            Self::AccountEvalBeforeT0 => f.write_str("account_eval_t is before t0"),
            Self::NonPositiveLots => f.write_str("lots must be > 0"),
            Self::LotsBelowMinimum => f.write_str("lots below lot_min"),
            Self::LotsOffStep => f.write_str("lots not a multiple of lot_step"),
            Self::InvalidInstrument(what) => write!(f, "invalid instrument: {what}"),
            Self::InvalidEntryZone => f.write_str("entry zone lower bound above upper bound"),
            Self::InvalidProtectiveLevels => f.write_str("SL/TP on the wrong side of the zone"),
            Self::InvalidInterval { start, end } => {
                write!(f, "interval [{start}, {end}) is empty or reversed")
            }
            Self::LockoutsNotSorted => f.write_str("lockouts are not sorted by start"),
            Self::InvalidBar { open_t } => write!(f, "bar at {open_t} is malformed"),
            Self::InvalidSwapProfile => f.write_str("invalid swap profile"),
            Self::TimeOverflow => f.write_str("time arithmetic overflow"),
        }
    }
}

impl std::error::Error for FillError {}
