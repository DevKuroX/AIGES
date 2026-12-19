use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::identity::{CanonicalInstrumentId, Isin, ListingId, Symbol, VenueId, VenueSegment};
use crate::provenance::TimestampSet;
use crate::quality::{Availability, DataQuality};

/// Availability note for a BEI EoD row that shows zero activity or special notation `L`
/// without authoritative suspension evidence. Availability stays `None`; this note records why.
pub const AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE: &str = "unverified_zero_trade_or_notation";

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
    pub prev_close: Option<Decimal>,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub change: Option<Decimal>,
    pub volume: Option<i64>,
    pub value: Option<Decimal>,
    pub frequency: Option<i64>,
    pub offer: Option<Decimal>,
    pub offer_volume: Option<i64>,
    pub bid: Option<Decimal>,
    pub bid_volume: Option<i64>,
    pub remarks: Option<String>,
    pub adjustment_basis: PriceAdjustmentBasis,
    /// Market/venue availability. `None` until Market Clock computes it; never default `OPEN`.
    pub availability: Option<Availability>,
    /// Reason availability is still unknown (e.g. unverified zero-trade row).
    pub availability_note: Option<String>,
    /// Quality assigned by the `data` validator (`FRESH` means valid for its period).
    pub data_quality: DataQuality,
    pub source_product: String,
    pub source_file: String,
    pub timestamps: TimestampSet,
}

impl DailyBar {
    /// Observation-level availability block: true when availability is known non-open
    /// or carries an unverified-state note. `None` availability on the bar is not
    /// treated as `OPEN`; venue calendar availability is computed separately by Market
    /// Clock at `decision_time` (T0-14).
    pub fn has_known_availability_block(&self) -> bool {
        matches!(
            self.availability,
            Some(
                Availability::Closed
                    | Availability::Holiday
                    | Availability::HaltSuspended
                    | Availability::Maintenance
                    | Availability::Reopening
            )
        ) || self.availability_note.is_some()
    }

    pub fn is_unverified_zero_trade(&self) -> bool {
        self.availability_note.as_deref() == Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE)
    }

    /// Fail-closed data-quality gate for Research, Risk, and SAKSI.
    ///
    /// Only `FRESH` is valid for a decision or simulation input. `DELAYED`, `STALE`,
    /// `GAP`, `INVALID`, `QUARANTINED`, and `PROVIDER_UNAVAILABLE` must never pass as
    /// if the bar were a trustworthy observation.
    pub fn has_data_quality_block(&self) -> bool {
        self.data_quality != DataQuality::Fresh
    }

    /// Diagnostic label for legacy payloads; does not claim a computed availability.
    pub fn availability_label(&self) -> &str {
        self.availability
            .map(|a| a.as_str())
            .or(self.availability_note.as_deref())
            .unwrap_or("UNKNOWN")
    }
}

/// Canonical daily index bar (e.g., IHSG / Composite Index from BEI EoD Indices `IX`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexBar {
    pub listing_id: ListingId,
    pub index_name: String,
    pub trade_date: NaiveDate,
    pub prev_close: Option<Decimal>,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub change: Option<Decimal>,
    pub constituent_count: Option<i64>,
    pub volume: Option<i64>,
    pub value: Option<Decimal>,
    pub frequency: Option<i64>,
    pub market_cap: Option<Decimal>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{ListingId, Symbol, VenueSegment};
    use chrono::NaiveDate;

    fn bar(availability: Option<Availability>, availability_note: Option<&str>) -> DailyBar {
        DailyBar {
            listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            segment: VenueSegment::new("MB").unwrap(),
            trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            prev_close: None,
            open: None,
            high: None,
            low: None,
            close: rust_decimal_macros::dec!(1),
            change: None,
            volume: None,
            value: None,
            frequency: None,
            offer: None,
            offer_volume: None,
            bid: None,
            bid_volume: None,
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability,
            availability_note: availability_note.map(str::to_string),
            data_quality: DataQuality::Fresh,
            source_product: "test".to_string(),
            source_file: "test.txt".to_string(),
            timestamps: TimestampSet::received(
                crate::provenance::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
            ),
        }
    }

    #[test]
    fn availability_block_is_independent_from_data_quality() {
        let unknown = bar(None, None);
        assert!(!unknown.has_known_availability_block());
        assert_eq!(unknown.availability_label(), "UNKNOWN");
        assert_eq!(unknown.data_quality, DataQuality::Fresh);

        let suspended = bar(Some(Availability::HaltSuspended), None);
        assert!(suspended.has_known_availability_block());
        assert_eq!(suspended.availability_label(), "HALT_SUSPENDED");
        assert_eq!(suspended.data_quality, DataQuality::Fresh);

        let zero_trade = bar(None, Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE));
        assert!(zero_trade.has_known_availability_block());
        assert!(zero_trade.is_unverified_zero_trade());
        assert_eq!(
            zero_trade.availability_label(),
            AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE
        );
    }

    #[test]
    fn data_quality_block_blocks_every_non_fresh_state() {
        let mut fresh = bar(None, None);
        assert!(!fresh.has_data_quality_block());
        for quality in [
            DataQuality::Delayed,
            DataQuality::Stale,
            DataQuality::Gap,
            DataQuality::Invalid,
            DataQuality::Quarantined,
            DataQuality::ProviderUnavailable,
        ] {
            fresh.data_quality = quality;
            assert!(
                fresh.has_data_quality_block(),
                "{} must be blocked",
                quality.as_str()
            );
        }
        // Availability and data quality remain independent.
        let suspended_fresh = bar(Some(Availability::HaltSuspended), None);
        assert!(suspended_fresh.has_known_availability_block());
        assert!(!suspended_fresh.has_data_quality_block());
    }
}
