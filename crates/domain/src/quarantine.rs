use serde::{Deserialize, Serialize};

use crate::quality::DataQuality;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineSeverity {
    /// Record rejected from canonical dataset (fail-closed).
    Rejected,
    /// Record preserved in canonical dataset with explicit caveat, also logged for audit.
    Warning,
}

impl QuarantineSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rejected => "rejected",
            Self::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineReason {
    MissingSourceIdentity,
    InvalidSymbol,
    InvalidIsin,
    TickerIsinConflict,
    InvalidTimestamp,
    DuplicateRecord,
    NegativeOrZeroPrice,
    OhlcInvariantViolation,
    CrossedBidOffer,
    MissingOpenPrice,
    UnparseableRow,
    PostExDateCorporateActionRevision,
    UnverifiedZeroTradeRow,
    NonMonotonicTimestamp,
}

impl QuarantineReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MissingSourceIdentity => "missing_source_identity",
            Self::InvalidSymbol => "invalid_symbol",
            Self::InvalidIsin => "invalid_isin",
            Self::TickerIsinConflict => "ticker_isin_conflict",
            Self::InvalidTimestamp => "invalid_timestamp",
            Self::DuplicateRecord => "duplicate_record",
            Self::NegativeOrZeroPrice => "negative_or_zero_price",
            Self::OhlcInvariantViolation => "ohlc_invariant_violation",
            Self::CrossedBidOffer => "crossed_bid_offer",
            Self::MissingOpenPrice => "missing_open_price",
            Self::UnparseableRow => "unparseable_row",
            Self::PostExDateCorporateActionRevision => "post_ex_date_corporate_action_revision",
            Self::UnverifiedZeroTradeRow => "unverified_zero_trade_row",
            Self::NonMonotonicTimestamp => "non_monotonic_timestamp",
        }
    }
}

/// Fail-closed quarantine / audit record linked back to its source file and line/entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuarantineRecord {
    pub source_product: String,
    pub source_file: String,
    pub record_locator: String,
    pub symbol: Option<String>,
    pub severity: QuarantineSeverity,
    /// A quarantined record carries `QUARANTINED` data quality.
    pub data_quality: DataQuality,
    pub reason: QuarantineReason,
    pub detail: String,
    pub raw_excerpt: String,
}
