//! Universal observation and price semantics (ARCHITECTURE Bab 7.2, ADR-026).
//!
//! Every observation carries its listing identity, observation kind, price semantics,
//! unit, timestamps, data quality, availability, and raw reference. Values that the
//! source does not provide are explicit [`ObservationValue::Missing`] or
//! [`ObservationValue::NotApplicable`] — never `0`, an empty string, or a guessed default.
//!
//! `OrderBook`, `Funding`, and `OpenInterest` are deliberately not added yet; they arrive
//! with the first adapter that actually provides them (ROADMAP T0-04 handoff).

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, DomainResult};
use crate::identity::{CurrencyCode, ListingId};
use crate::market::{DailyBar, PriceAdjustmentBasis};
use crate::provenance::TimestampSet;
use crate::quality::{Availability, DataQuality};

/// Explicit value state: present, absent from the source, or not applicable to this
/// observation. A missing value is never silently replaced by a zero or default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationValue<T> {
    Present(T),
    Missing { reason: String },
    NotApplicable { reason: String },
}

impl<T> ObservationValue<T> {
    pub fn present(value: T) -> Self {
        Self::Present(value)
    }

    pub fn missing(reason: impl Into<String>) -> Self {
        Self::Missing {
            reason: reason.into(),
        }
    }

    pub fn not_applicable(reason: impl Into<String>) -> Self {
        Self::NotApplicable {
            reason: reason.into(),
        }
    }

    pub fn as_present(&self) -> Option<&T> {
        match self {
            Self::Present(value) => Some(value),
            Self::Missing { .. } | Self::NotApplicable { .. } => None,
        }
    }

    pub fn is_present(&self) -> bool {
        matches!(self, Self::Present(_))
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> ObservationValue<U> {
        match self {
            Self::Present(value) => ObservationValue::Present(f(value)),
            Self::Missing { reason } => ObservationValue::Missing { reason },
            Self::NotApplicable { reason } => ObservationValue::NotApplicable { reason },
        }
    }
}

/// Semantic meaning of a price value (PRD Bab 8.2). Prices of different semantics are
/// not interchangeable without a written, versioned transformation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceSemantic {
    Bid,
    Ask,
    Mid,
    Last,
    Trade,
    Open,
    High,
    Low,
    Close,
    AdjustedClose,
    ReferencePrice,
}

impl PriceSemantic {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bid => "bid",
            Self::Ask => "ask",
            Self::Mid => "mid",
            Self::Last => "last",
            Self::Trade => "trade",
            Self::Open => "open",
            Self::High => "high",
            Self::Low => "low",
            Self::Close => "close",
            Self::AdjustedClose => "adjusted_close",
            Self::ReferencePrice => "reference_price",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "bid" => Some(Self::Bid),
            "ask" => Some(Self::Ask),
            "mid" => Some(Self::Mid),
            "last" => Some(Self::Last),
            "trade" => Some(Self::Trade),
            "open" => Some(Self::Open),
            "high" => Some(Self::High),
            "low" => Some(Self::Low),
            "close" => Some(Self::Close),
            "adjusted_close" => Some(Self::AdjustedClose),
            "reference_price" => Some(Self::ReferencePrice),
            _ => None,
        }
    }
}

/// Price basis of an OHLC bar (ARCHITECTURE Bab 7.2). A bar built on one basis is never
/// relabeled as another basis without a versioned transformation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarPriceBasis {
    Bid,
    Ask,
    Mid,
    Last,
    Trade,
}

impl BarPriceBasis {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bid => "bid",
            Self::Ask => "ask",
            Self::Mid => "mid",
            Self::Last => "last",
            Self::Trade => "trade",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "bid" => Some(Self::Bid),
            "ask" => Some(Self::Ask),
            "mid" => Some(Self::Mid),
            "last" => Some(Self::Last),
            "trade" => Some(Self::Trade),
            _ => None,
        }
    }

    pub fn price_semantic(&self) -> PriceSemantic {
        match self {
            Self::Bid => PriceSemantic::Bid,
            Self::Ask => PriceSemantic::Ask,
            Self::Mid => PriceSemantic::Mid,
            Self::Last => PriceSemantic::Last,
            Self::Trade => PriceSemantic::Trade,
        }
    }
}

/// What a bar's volume number counts (ARCHITECTURE Bab 7.2): exchange-traded size,
/// tick count, or turnover. A provider's volume is never silently converted to another kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeKind {
    Exchange,
    Tick,
    Turnover,
}

impl VolumeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Exchange => "exchange",
            Self::Tick => "tick",
            Self::Turnover => "turnover",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "exchange" => Some(Self::Exchange),
            "tick" => Some(Self::Tick),
            "turnover" => Some(Self::Turnover),
            _ => None,
        }
    }
}

/// Calendar unit of a bar period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarPeriodUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
}

impl BarPeriodUnit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "minute" => Some(Self::Minute),
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            _ => None,
        }
    }
}

/// Explicit bar period (for example `Day × 1` or `Minute × 15`). A zero count is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawBarPeriod")]
pub struct BarPeriod {
    pub unit: BarPeriodUnit,
    pub count: u32,
}

#[derive(Deserialize)]
struct RawBarPeriod {
    unit: BarPeriodUnit,
    count: u32,
}

impl TryFrom<RawBarPeriod> for BarPeriod {
    type Error = DomainError;

    fn try_from(raw: RawBarPeriod) -> DomainResult<Self> {
        Self::new(raw.unit, raw.count)
    }
}

impl BarPeriod {
    pub fn new(unit: BarPeriodUnit, count: u32) -> DomainResult<Self> {
        if count == 0 {
            return Err(DomainError::ValidationError(
                "bar period count must be at least 1".to_string(),
            ));
        }
        Ok(Self { unit, count })
    }

    pub fn one_day() -> Self {
        Self {
            unit: BarPeriodUnit::Day,
            count: 1,
        }
    }
}

/// Quote observation. Bid and ask are separate values; a missing side is explicit and never
/// replaced by a synthetic quote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuoteObservation {
    pub bid: ObservationValue<Decimal>,
    pub ask: ObservationValue<Decimal>,
    pub bid_size: ObservationValue<Decimal>,
    pub ask_size: ObservationValue<Decimal>,
}

/// Trade observation with its price semantic stated explicitly (for example `Trade` or `Last`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeObservation {
    pub price_semantic: PriceSemantic,
    pub price: ObservationValue<Decimal>,
    pub size: ObservationValue<Decimal>,
}

/// OHLC bar observation with explicit period, price basis, adjustment basis, and volume kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarObservation {
    pub period: BarPeriod,
    /// `Missing` when the source does not establish the bar's price basis.
    pub price_basis: ObservationValue<BarPriceBasis>,
    pub adjustment_basis: ObservationValue<PriceAdjustmentBasis>,
    pub open: ObservationValue<Decimal>,
    pub high: ObservationValue<Decimal>,
    pub low: ObservationValue<Decimal>,
    pub close: ObservationValue<Decimal>,
    pub volume: ObservationValue<Decimal>,
    pub volume_kind: ObservationValue<VolumeKind>,
    pub turnover: ObservationValue<Decimal>,
    pub trade_count: ObservationValue<u64>,
}

/// Kind of instrument event observation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentEventType {
    CorporateAction,
    Suspension,
    ContractChange,
    Other(String),
}

impl InstrumentEventType {
    pub fn as_str(&self) -> &str {
        match self {
            Self::CorporateAction => "corporate_action",
            Self::Suspension => "suspension",
            Self::ContractChange => "contract_change",
            Self::Other(raw) => raw.as_str(),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "corporate_action" => Some(Self::CorporateAction),
            "suspension" => Some(Self::Suspension),
            "contract_change" => Some(Self::ContractChange),
            _ => None,
        }
    }
}

/// Instrument event observation (corporate action, suspension, contract change).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentEventObservation {
    pub event_type: InstrumentEventType,
    /// Source event identifier or notice reference when the provider supplies one.
    pub reference: ObservationValue<String>,
}

/// Payload of one observation. Only kinds required by the current contract are present;
/// `OrderBook`, `Funding`, and `OpenInterest` are deferred until an adapter needs them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "payload")]
pub enum ObservationKind {
    Quote(QuoteObservation),
    Trade(TradeObservation),
    Bar(BarObservation),
    InstrumentEvent(InstrumentEventObservation),
}

impl ObservationKind {
    /// Primary price semantic carried by this observation. Quotes carry separate bid/ask
    /// semantics, and instrument events carry no price, so those are `NotApplicable` rather
    /// than silently labeled as one price.
    pub fn price_semantic(&self) -> ObservationValue<PriceSemantic> {
        match self {
            Self::Quote(_) => ObservationValue::not_applicable(
                "quote carries separate bid and ask price semantics",
            ),
            Self::Trade(trade) => ObservationValue::present(trade.price_semantic),
            Self::Bar(bar) => match &bar.price_basis {
                ObservationValue::Present(basis) => {
                    ObservationValue::present(basis.price_semantic())
                }
                ObservationValue::Missing { reason } => ObservationValue::Missing {
                    reason: reason.clone(),
                },
                ObservationValue::NotApplicable { reason } => ObservationValue::NotApplicable {
                    reason: reason.clone(),
                },
            },
            Self::InstrumentEvent(_) => {
                ObservationValue::not_applicable("instrument event carries no price")
            }
        }
    }
}

/// Universal observation envelope (ARCHITECTURE Bab 7.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub listing_id: ListingId,
    pub kind: ObservationKind,
    /// Price unit (currency). `Missing` when the source row does not carry it; never guessed
    /// from the venue or ticker.
    pub unit: ObservationValue<CurrencyCode>,
    pub timestamps: TimestampSet,
    pub data_quality: DataQuality,
    /// Market/venue availability, separate from data quality. `None` until Market Clock
    /// computes it; never defaulted to `OPEN`.
    pub availability: Option<Availability>,
    /// Reason availability is still unknown (T0-05), carried over from the source
    /// observation. `None` when availability is known or no reason was recorded.
    pub availability_note: Option<String>,
    /// Reference to the raw artifact/source record. `Missing` when not linked yet.
    pub raw_reference: ObservationValue<String>,
}

impl Observation {
    pub fn price_semantic(&self) -> ObservationValue<PriceSemantic> {
        self.kind.price_semantic()
    }
}

/// Maps the legacy BEI-shaped `DailyBar` into the universal `Bar` observation.
///
/// BEI EoD `Close` is the last traded price on rows with confirmed trade activity, so the
/// bar basis is `Last`. Rows with zero activity or unverified notation may carry a previous
/// or reference price; their basis stays `Missing` with a reason instead of being guessed.
/// Fields absent from the source (`open`, currency, and others) stay explicit `Missing`.
impl From<&DailyBar> for Observation {
    fn from(bar: &DailyBar) -> Self {
        let price_basis = daily_bar_price_basis(bar);
        let volume_kind = if bar.volume.is_some() {
            ObservationValue::present(VolumeKind::Exchange)
        } else {
            ObservationValue::missing("volume absent; volume kind not asserted")
        };
        let adjustment_basis = match bar.adjustment_basis {
            PriceAdjustmentBasis::RawUnadjusted => {
                ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted)
            }
            PriceAdjustmentBasis::RetroactivelyAdjusted => {
                ObservationValue::present(PriceAdjustmentBasis::RetroactivelyAdjusted)
            }
            PriceAdjustmentBasis::Unknown => {
                ObservationValue::missing("source does not state price adjustment basis")
            }
        };
        let trade_count = match bar.frequency {
            Some(value) if value >= 0 => ObservationValue::present(value as u64),
            Some(_) => ObservationValue::missing("negative trade count in source row"),
            None => ObservationValue::missing("trade count not present in source row"),
        };
        let raw_reference =
            if bar.source_product.trim().is_empty() && bar.source_file.trim().is_empty() {
                ObservationValue::missing("source_product and source_file are empty")
            } else {
                ObservationValue::present(format!("{}::{}", bar.source_product, bar.source_file))
            };

        let bar_observation = BarObservation {
            period: BarPeriod::one_day(),
            price_basis,
            adjustment_basis,
            open: option_to_present(bar.open, "open not present in source row"),
            high: option_to_present(bar.high, "high not present in source row"),
            low: option_to_present(bar.low, "low not present in source row"),
            close: ObservationValue::present(bar.close),
            volume: option_to_present(
                bar.volume.map(Decimal::from),
                "volume not present in source row",
            ),
            volume_kind,
            turnover: option_to_present(bar.value, "turnover not present in source row"),
            trade_count,
        };

        Self {
            listing_id: bar.listing_id.clone(),
            kind: ObservationKind::Bar(bar_observation),
            unit: ObservationValue::missing(
                "currency not stored on DailyBar; resolve from listing registry",
            ),
            timestamps: bar.timestamps.clone(),
            data_quality: bar.data_quality,
            availability: bar.availability,
            availability_note: bar.availability_note.clone(),
            raw_reference,
        }
    }
}

fn option_to_present<T>(value: Option<T>, missing_reason: &str) -> ObservationValue<T> {
    match value {
        Some(value) => ObservationValue::present(value),
        None => ObservationValue::missing(missing_reason),
    }
}

fn daily_bar_price_basis(bar: &DailyBar) -> ObservationValue<BarPriceBasis> {
    if bar.is_unverified_zero_trade() {
        return ObservationValue::missing(
            "zero-activity or unverified notation row; close may carry previous or reference price, not a confirmed trade price",
        );
    }
    let confirmed_trade_activity = bar.volume.unwrap_or(0) > 0 || bar.frequency.unwrap_or(0) > 0;
    if !confirmed_trade_activity {
        return ObservationValue::missing(
            "source row does not confirm trade activity; bar price basis cannot be verified",
        );
    }
    ObservationValue::present(BarPriceBasis::Last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{Symbol, VenueSegment};
    use crate::market::AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE;
    use crate::provenance::utc_from_text;
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;

    fn sample_daily_bar(volume: Option<i64>, frequency: Option<i64>) -> DailyBar {
        DailyBar {
            listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: Some(dec!(1000)),
            open: None,
            high: Some(dec!(1050)),
            low: Some(dec!(990)),
            close: dec!(1025),
            change: Some(dec!(25)),
            volume,
            value: Some(dec!(12345)),
            frequency,
            offer: None,
            offer_volume: None,
            bid: None,
            bid_volume: None,
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            source_product: "idx_equity_eod_professional".to_string(),
            source_file: "MB210104.txt".to_string(),
            timestamps: TimestampSet::received(utc_from_text("2026-12-15T10:00:00Z").unwrap()),
        }
    }

    #[test]
    fn observation_value_keeps_missing_and_not_applicable_explicit() {
        let present: ObservationValue<i64> = ObservationValue::present(7);
        assert_eq!(present.as_present(), Some(&7));
        assert!(present.is_present());
        assert_eq!(present.map(|v| v * 2), ObservationValue::present(14));

        let missing: ObservationValue<i64> = ObservationValue::missing("not published");
        assert_eq!(missing.as_present(), None);
        assert!(!missing.is_present());
        assert!(matches!(
            missing.map(|v| v * 2),
            ObservationValue::Missing { .. }
        ));

        let not_applicable: ObservationValue<i64> =
            ObservationValue::not_applicable("index level is not a traded volume");
        assert_eq!(not_applicable.as_present(), None);
        assert!(!not_applicable.is_present());
        assert!(matches!(
            not_applicable.map(|v| v * 2),
            ObservationValue::NotApplicable { .. }
        ));
    }

    #[test]
    fn price_semantic_basis_and_volume_kind_round_trip_contract_values() {
        let semantics = [
            (PriceSemantic::Bid, "bid"),
            (PriceSemantic::Ask, "ask"),
            (PriceSemantic::Mid, "mid"),
            (PriceSemantic::Last, "last"),
            (PriceSemantic::Trade, "trade"),
            (PriceSemantic::Open, "open"),
            (PriceSemantic::High, "high"),
            (PriceSemantic::Low, "low"),
            (PriceSemantic::Close, "close"),
            (PriceSemantic::AdjustedClose, "adjusted_close"),
            (PriceSemantic::ReferencePrice, "reference_price"),
        ];
        for (value, text) in semantics {
            assert_eq!(value.as_str(), text);
            assert_eq!(PriceSemantic::parse(text), Some(value));
        }
        assert_eq!(PriceSemantic::parse("settlement"), None);

        let bases = [
            (BarPriceBasis::Bid, "bid", PriceSemantic::Bid),
            (BarPriceBasis::Ask, "ask", PriceSemantic::Ask),
            (BarPriceBasis::Mid, "mid", PriceSemantic::Mid),
            (BarPriceBasis::Last, "last", PriceSemantic::Last),
            (BarPriceBasis::Trade, "trade", PriceSemantic::Trade),
        ];
        for (basis, text, semantic) in bases {
            assert_eq!(basis.as_str(), text);
            assert_eq!(BarPriceBasis::parse(text), Some(basis));
            assert_eq!(basis.price_semantic(), semantic);
        }
        assert_eq!(BarPriceBasis::parse("close"), None);

        let kinds = [
            (VolumeKind::Exchange, "exchange"),
            (VolumeKind::Tick, "tick"),
            (VolumeKind::Turnover, "turnover"),
        ];
        for (kind, text) in kinds {
            assert_eq!(kind.as_str(), text);
            assert_eq!(VolumeKind::parse(text), Some(kind));
        }
        assert_eq!(VolumeKind::parse("shares"), None);
    }

    #[test]
    fn bar_period_requires_positive_count() {
        assert!(BarPeriod::new(BarPeriodUnit::Minute, 0).is_err());
        let period = BarPeriod::new(BarPeriodUnit::Minute, 15).unwrap();
        assert_eq!(period.unit, BarPeriodUnit::Minute);
        assert_eq!(period.count, 15);
        assert_eq!(BarPeriod::one_day().unit, BarPeriodUnit::Day);
        assert_eq!(BarPeriod::one_day().count, 1);
    }

    #[test]
    fn daily_bar_maps_to_bar_observation_without_fabricating_missing_fields() {
        let bar = sample_daily_bar(Some(1_000), Some(10));
        let observation = Observation::from(&bar);
        assert_eq!(observation.listing_id, bar.listing_id);
        assert_eq!(observation.data_quality, DataQuality::Fresh);
        assert_eq!(observation.availability, None);
        assert_eq!(observation.timestamps, bar.timestamps);
        assert!(matches!(observation.unit, ObservationValue::Missing { .. }));
        assert_eq!(
            observation.raw_reference,
            ObservationValue::present("idx_equity_eod_professional::MB210104.txt".to_string())
        );
        assert_eq!(
            observation.price_semantic(),
            ObservationValue::present(PriceSemantic::Last)
        );

        let ObservationKind::Bar(bar_obs) = observation.kind else {
            panic!("expected a Bar observation");
        };
        assert_eq!(bar_obs.period, BarPeriod::one_day());
        assert_eq!(
            bar_obs.price_basis,
            ObservationValue::present(BarPriceBasis::Last)
        );
        assert_eq!(
            bar_obs.adjustment_basis,
            ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted)
        );
        assert!(matches!(bar_obs.open, ObservationValue::Missing { .. }));
        assert_eq!(bar_obs.high, ObservationValue::present(dec!(1050)));
        assert_eq!(bar_obs.low, ObservationValue::present(dec!(990)));
        assert_eq!(bar_obs.close, ObservationValue::present(dec!(1025)));
        assert_eq!(bar_obs.volume, ObservationValue::present(dec!(1000)));
        assert_eq!(
            bar_obs.volume_kind,
            ObservationValue::present(VolumeKind::Exchange)
        );
        assert_eq!(bar_obs.turnover, ObservationValue::present(dec!(12345)));
        assert_eq!(bar_obs.trade_count, ObservationValue::present(10));
    }

    #[test]
    fn zero_trade_daily_bar_leaves_price_basis_missing_not_guessed() {
        let mut bar = sample_daily_bar(Some(0), Some(0));
        bar.availability_note = Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE.to_string());
        let observation = Observation::from(&bar);
        assert!(matches!(
            observation.price_semantic(),
            ObservationValue::Missing { .. }
        ));
        let ObservationKind::Bar(bar_obs) = observation.kind else {
            panic!("expected a Bar observation");
        };
        assert!(matches!(
            bar_obs.price_basis,
            ObservationValue::Missing { .. }
        ));
        assert_eq!(bar_obs.volume, ObservationValue::present(dec!(0)));
        assert_eq!(
            bar_obs.volume_kind,
            ObservationValue::present(VolumeKind::Exchange)
        );
    }

    #[test]
    fn daily_bar_without_activity_evidence_does_not_guess_price_basis() {
        let bar = sample_daily_bar(None, None);
        let ObservationKind::Bar(bar_obs) = Observation::from(&bar).kind else {
            panic!("expected a Bar observation");
        };
        assert!(matches!(
            bar_obs.price_basis,
            ObservationValue::Missing { .. }
        ));
        assert!(matches!(bar_obs.volume, ObservationValue::Missing { .. }));
        assert!(matches!(
            bar_obs.volume_kind,
            ObservationValue::Missing { .. }
        ));
        assert!(matches!(
            bar_obs.trade_count,
            ObservationValue::Missing { .. }
        ));
    }

    #[test]
    fn quote_and_instrument_event_do_not_claim_a_single_price_semantic() {
        let quote = Observation {
            listing_id: ListingId::new("fx:EXNESS:EURUSD:spot").unwrap(),
            kind: ObservationKind::Quote(QuoteObservation {
                bid: ObservationValue::present(dec!(1.1000)),
                ask: ObservationValue::present(dec!(1.1002)),
                bid_size: ObservationValue::missing("size not provided"),
                ask_size: ObservationValue::missing("size not provided"),
            }),
            unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
            timestamps: TimestampSet::received(utc_from_text("2026-12-15T10:00:00Z").unwrap()),
            data_quality: DataQuality::Fresh,
            availability: None,
            availability_note: None,
            raw_reference: ObservationValue::missing("no raw reference in test"),
        };
        assert!(matches!(
            quote.price_semantic(),
            ObservationValue::NotApplicable { .. }
        ));

        let trade = ObservationKind::Trade(TradeObservation {
            price_semantic: PriceSemantic::Trade,
            price: ObservationValue::present(dec!(1.1001)),
            size: ObservationValue::missing("size not provided"),
        });
        assert_eq!(
            trade.price_semantic(),
            ObservationValue::present(PriceSemantic::Trade)
        );

        let event = ObservationKind::InstrumentEvent(InstrumentEventObservation {
            event_type: InstrumentEventType::Suspension,
            reference: ObservationValue::missing("notice id not provided"),
        });
        assert!(matches!(
            event.price_semantic(),
            ObservationValue::NotApplicable { .. }
        ));
    }

    #[test]
    fn unknown_adjustment_basis_is_missing_not_raw() {
        let mut bar = sample_daily_bar(Some(1_000), Some(10));
        bar.adjustment_basis = PriceAdjustmentBasis::Unknown;
        let ObservationKind::Bar(obs) = Observation::from(&bar).kind else {
            panic!("expected Bar observation");
        };
        assert!(matches!(
            obs.adjustment_basis,
            ObservationValue::Missing { .. }
        ));

        bar.adjustment_basis = PriceAdjustmentBasis::RetroactivelyAdjusted;
        let ObservationKind::Bar(obs) = Observation::from(&bar).kind else {
            panic!("expected Bar observation");
        };
        assert_eq!(
            obs.adjustment_basis,
            ObservationValue::present(PriceAdjustmentBasis::RetroactivelyAdjusted)
        );
    }

    #[test]
    fn raw_reference_is_missing_when_source_is_empty() {
        let mut bar = sample_daily_bar(Some(1_000), Some(10));
        assert_eq!(
            Observation::from(&bar).raw_reference,
            ObservationValue::present("idx_equity_eod_professional::MB210104.txt".to_string())
        );
        bar.source_product = " ".to_string();
        bar.source_file = String::new();
        assert!(matches!(
            Observation::from(&bar).raw_reference,
            ObservationValue::Missing { .. }
        ));
    }

    #[test]
    fn availability_note_is_carried_into_observation() {
        let mut bar = sample_daily_bar(Some(0), Some(0));
        bar.availability_note = Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE.to_string());
        let obs = Observation::from(&bar);
        assert_eq!(obs.availability, None);
        assert_eq!(
            obs.availability_note.as_deref(),
            Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE)
        );
        assert_eq!(
            Observation::from(&sample_daily_bar(Some(1), Some(1))).availability_note,
            None
        );
    }

    /// AUD-P0-RESEARCH-19: a zero-length period cannot enter through JSON either.
    #[test]
    fn bar_period_deserialization_rejects_zero_count() {
        assert!(serde_json::from_str::<BarPeriod>(r#"{"unit":"minute","count":0}"#).is_err());
        let p = BarPeriod::new(BarPeriodUnit::Minute, 15).unwrap();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(json, r#"{"unit":"minute","count":15}"#);
        assert_eq!(serde_json::from_str::<BarPeriod>(&json).unwrap(), p);
    }
}
