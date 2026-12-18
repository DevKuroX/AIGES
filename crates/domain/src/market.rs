use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::identity::{CanonicalInstrumentId, Isin, ListingId, Symbol, VenueId, VenueSegment};
use crate::provenance::TimestampSet;

/// Explicitly distinguishes raw exchange transaction prices from retroactively adjusted prices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceAdjustmentBasis {
    RawUnadjusted,
    RetroactivelyAdjusted,
    Unknown,
}

impl PriceAdjustmentBasis {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RawUnadjusted => "raw_unadjusted",
            Self::RetroactivelyAdjusted => "retroactively_adjusted",
            Self::Unknown => "unknown",
        }
    }
}

/// Conservative suspension classification reflecting empirical BEI schema limitations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuspensionStatus {
    Active,
    /// EoD row has zero volume/frequency and flat price (or special notation `L`),
    /// but source lacks an explicit boolean suspension field.
    UnverifiedZeroTradeOrNotation,
    /// Explicit intraday trading-state transition observed (e.g., ITCH Type H `V`).
    IntradayStateChange,
    /// Explicitly confirmed by authoritative suspension disclosure.
    ConfirmedSuspended,
    Unknown,
}

impl SuspensionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::UnverifiedZeroTradeOrNotation => "unverified_zero_trade_or_notation",
            Self::IntradayStateChange => "intraday_state_change",
            Self::ConfirmedSuspended => "confirmed_suspended",
            Self::Unknown => "unknown",
        }
    }
}

/// Daily bar of one listing. Current producer: BEI EoD / SO DBF adapter (legacy shape until T0-04).
/// Missing fields (such as `open` in EoD Basic/Professional or `high`/`low` in EoD Basic)
/// remain `None` — never fabricated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyBar {
    pub listing_id: ListingId,
    /// Provider symbol, kept for display and diagnostics; identity is `listing_id`.
    pub symbol: Symbol,
    /// ISIN as observed in the source row; canonical home is `CanonicalInstrument::external_ids`.
    pub isin: Option<Isin>,
    pub segment: VenueSegment,
    pub trade_date: NaiveDate,
    pub prev_close: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub close: f64,
    pub change: Option<f64>,
    pub volume: Option<i64>,
    pub value: Option<f64>,
    pub frequency: Option<i64>,
    pub offer: Option<f64>,
    pub offer_volume: Option<i64>,
    pub bid: Option<f64>,
    pub bid_volume: Option<i64>,
    pub remarks: Option<String>,
    pub adjustment_basis: PriceAdjustmentBasis,
    pub suspension_status: SuspensionStatus,
    pub source_product: String,
    pub source_file: String,
    pub timestamps: TimestampSet,
}

/// Canonical daily index bar (e.g., IHSG / Composite Index from BEI EoD Indices `IX`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexBar {
    pub listing_id: ListingId,
    pub index_name: String,
    pub trade_date: NaiveDate,
    pub prev_close: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub close: f64,
    pub change: Option<f64>,
    pub constituent_count: Option<i64>,
    pub volume: Option<i64>,
    pub value: Option<f64>,
    pub frequency: Option<i64>,
    pub market_cap: Option<f64>,
    pub source_product: String,
    pub source_file: String,
    pub timestamps: TimestampSet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorporateActionType {
    CashDividend,
    InterimCashDividend,
    StockDividend,
    BonusShares,
    RightsIssueHmetd,
    StockSplit,
    ReverseStock,
    MergerOrAcquisition,
    Other(String),
}

impl CorporateActionType {
    pub fn from_jenis_form(raw: &str) -> Self {
        let lower = raw.trim().to_lowercase();
        if lower.contains("saham bonus") {
            Self::BonusShares
        } else if lower.contains("dividen tunai interim") {
            Self::InterimCashDividend
        } else if lower.contains("dividen tunai") {
            Self::CashDividend
        } else if lower.contains("dividen saham") {
            Self::StockDividend
        } else if lower.contains("hmetd") || lower.contains("rights") {
            Self::RightsIssueHmetd
        } else if lower.contains("reverse") {
            Self::ReverseStock
        } else if lower.contains("split") {
            Self::StockSplit
        } else if lower.contains("penggabungan") || lower.contains("peleburan") {
            Self::MergerOrAcquisition
        } else {
            Self::Other(raw.trim().to_string())
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::CashDividend => "cash_dividend",
            Self::InterimCashDividend => "interim_cash_dividend",
            Self::StockDividend => "stock_dividend",
            Self::BonusShares => "bonus_shares",
            Self::RightsIssueHmetd => "rights_issue_hmetd",
            Self::StockSplit => "stock_split",
            Self::ReverseStock => "reverse_stock",
            Self::MergerOrAcquisition => "merger_or_acquisition",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Structured corporate action disclosure event (e.g., IDX Data Reference `E0X3` XML).
/// Preserves revision metadata (`data_version`, `submit_datetime`, `correction_from`)
/// so post-ex-date revisions cannot cause silent look-ahead bias.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorporateActionEvent {
    pub form_code: String,
    pub form_name: String,
    pub data_id: Option<String>,
    pub data_version: i64,
    pub correction_from: Option<String>,
    /// Corporate actions belong to the instrument, not to one listing.
    pub canonical_instrument_id: CanonicalInstrumentId,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub issuer_name: Option<String>,
    pub issuer_status: Option<String>,
    pub action_type: CorporateActionType,
    pub raw_jenis_form: String,
    pub letter_number: Option<String>,
    pub subject: Option<String>,
    pub submit_datetime: Option<String>,
    pub effective_date: Option<NaiveDate>,
    pub cum_date: Option<NaiveDate>,
    pub ex_date: Option<NaiveDate>,
    pub dps_datetime: Option<String>,
    pub payment_date: Option<NaiveDate>,
    pub ratio_numerator: Option<String>,
    pub ratio_denominator: Option<String>,
    /// True when `submit_datetime` occurs strictly after `ex_date` (or `cum_date`),
    /// proving a retroactive / post-ex-date revision.
    pub is_post_ex_revision: bool,
    pub source_product: String,
    pub source_file: String,
    pub timestamps: TimestampSet,
}

/// Intraday trading state event (e.g., IDX ITCH `Type H`).
/// Note: ITCH `Type H` records intraday transitions only and does NOT enumerate
/// instruments already suspended prior to session open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradingStateEvent {
    pub venue_id: VenueId,
    pub session_date: NaiveDate,
    pub orderbook_id: i64,
    pub symbol: Option<Symbol>,
    pub isin: Option<Isin>,
    pub segment: Option<VenueSegment>,
    pub timestamp_ns: i64,
    pub trading_state: String,
    pub reason: String,
    pub source_product: String,
    pub source_file: String,
}
