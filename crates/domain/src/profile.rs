use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, DomainResult};
use crate::identity::{Isin, ListingId, MarketClass, Symbol};
use crate::numeric::{round_down_to_increment, round_up_to_increment};

/// Official IDX price tick-size tier (verified empirically from BEI ITCH Type L/M).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickSizeTier {
    pub min_price_inclusive: Decimal,
    pub max_price_exclusive: Option<Decimal>,
    pub tick_size: Decimal,
}

/// Versioned Market Profile **specification** loaded from TOML configuration
/// (ARCHITECTURE Bab 7.4, ADR-026, ADR-032).
///
/// The specification contains only contract/venue facts: tick tiers, lot size,
/// currency, session timezone, and (when verified) daily price limit. Observed
/// values such as liquidity, volatility, and spread are derived series
/// ([`DerivedMarketMetrics`]) and are never part of the specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfileSpec {
    /// Config document version.
    pub version: String,
    /// SHA-256 of the canonical config document content.
    pub sha256: String,
    pub market_class: MarketClass,
    pub currency: String,
    pub lot_size: Decimal,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<Decimal>,
    pub tick_tiers: Vec<TickSizeTier>,
    /// Config document source identifier.
    pub source: String,
}

/// Shared, versioned, effective-dated Market Profile specification for one listing,
/// consumed across Research Engine, Risk Guard, SAKSI, and portfolio accounting.
/// Historical simulations must check `is_effective_on(date)` rather than
/// retroactively applying current specifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfile {
    pub profile_version: String,
    /// SHA-256 of the canonical Market Profile specification config document.
    pub profile_sha256: String,
    pub listing_id: ListingId,
    pub market_class: MarketClass,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    /// Instant this profile record was recorded (UTC).
    pub recorded_at: DateTime<Utc>,
    /// Source of the specification document.
    pub source: String,
    pub lot_size: Decimal,
    pub currency: String,
    pub tick_tiers: Vec<TickSizeTier>,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<Decimal>,
    pub has_unverified_corporate_action: bool,
}

impl MarketProfile {
    /// Builds a listing-specific effective-dated profile from a versioned spec.
    #[allow(clippy::too_many_arguments)]
    pub fn from_spec(
        spec: &MarketProfileSpec,
        listing_id: ListingId,
        symbol: Symbol,
        isin: Option<Isin>,
        effective_from: NaiveDate,
        effective_to: Option<NaiveDate>,
        recorded_at: DateTime<Utc>,
        has_unverified_corporate_action: bool,
    ) -> Self {
        Self {
            profile_version: spec.version.clone(),
            profile_sha256: spec.sha256.clone(),
            listing_id,
            market_class: spec.market_class,
            symbol,
            isin,
            effective_from,
            effective_to,
            recorded_at,
            source: spec.source.clone(),
            lot_size: spec.lot_size,
            currency: spec.currency.clone(),
            tick_tiers: spec.tick_tiers.clone(),
            session_timezone: spec.session_timezone.clone(),
            daily_price_limit_pct: spec.daily_price_limit_pct,
            has_unverified_corporate_action,
        }
    }

    pub fn is_effective_on(&self, date: NaiveDate) -> bool {
        if date < self.effective_from {
            return false;
        }
        if let Some(end) = self.effective_to {
            if date > end {
                return false;
            }
        }
        true
    }

    pub fn tick_size_for(&self, price: Decimal) -> Decimal {
        for tier in &self.tick_tiers {
            let above_min = price >= tier.min_price_inclusive;
            let below_max = tier
                .max_price_exclusive
                .map(|max| price < max)
                .unwrap_or(true);
            if above_min && below_max {
                return tier.tick_size;
            }
        }
        // Validated specs cover all prices >= 0 contiguously; this is only a
        // defensive fallback for negative prices.
        Decimal::ONE
    }

    pub fn round_down_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_down_to_increment(price, self.tick_size_for(price))
    }

    pub fn round_up_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_up_to_increment(price, self.tick_size_for(price))
    }
}

/// Formula versions of derived (observed) market metrics. Bumping a formula
/// requires a new version string so stored derived series stay reproducible.
pub const AVG_DAILY_VALUE_IDR_FORMULA_VERSION: &str = "idx-avg-daily-value-idr-v0.1";
pub const ATR_PCT_FORMULA_VERSION: &str = "idx-atr-pct-v0.1";
pub const ESTIMATED_SPREAD_BPS_FORMULA_VERSION: &str = "idx-estimated-spread-bps-v0.1";
/// Label of the assumed 25 bps used when no bid/ask quote exists in the window. The value is
/// an assumption, never an observation, so it must not carry the observed formula version.
pub const ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION: &str =
    "idx-estimated-spread-bps-assumed-25-v0.1";

/// Data window over which a derived metric was computed (trade dates, inclusive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataWindow {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub bars_considered: usize,
}

/// One observed/derived market value. Observed values are derived series, not
/// Market Profile fields (ARCHITECTURE Bab 7.4, G-15). Every derived value
/// carries its data window, UTC `recorded_at`, and formula version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMetric {
    /// `None` when no valid observation was available for the window.
    pub value: Option<Decimal>,
    pub window: DataWindow,
    /// Instant the derived record was recorded (UTC). Required, never defaulted.
    pub recorded_at: DateTime<Utc>,
    pub formula_version: String,
}

impl DerivedMetric {
    /// Fail-closed validation of derived metric metadata.
    pub fn validate(&self) -> DomainResult<()> {
        if self.formula_version.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "derived metric requires a non-empty formula_version".to_string(),
            ));
        }
        if self.window.start_date > self.window.end_date {
            return Err(DomainError::ValidationError(format!(
                "derived metric data window start {} is after end {}",
                self.window.start_date, self.window.end_date
            )));
        }
        Ok(())
    }
}

/// Derived (observed) market metrics for one listing under a profile version:
/// liquidity (`avg_daily_value_idr`), volatility (`atr_pct`), and estimated
/// spread (`estimated_spread_bps`). Stored as derived series, never inside the
/// Market Profile specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMarketMetrics {
    pub listing_id: ListingId,
    pub symbol: Symbol,
    /// Market Profile spec version under which these values were derived.
    pub profile_version: String,
    pub avg_daily_value_idr: DerivedMetric,
    pub atr_pct: DerivedMetric,
    pub estimated_spread_bps: DerivedMetric,
}

impl DerivedMarketMetrics {
    /// Fail-closed validation of all derived metrics (metadata + formula versions).
    pub fn validate(&self) -> DomainResult<()> {
        self.avg_daily_value_idr.validate()?;
        self.atr_pct.validate()?;
        self.estimated_spread_bps.validate()?;
        let expected = [
            (
                &self.avg_daily_value_idr,
                AVG_DAILY_VALUE_IDR_FORMULA_VERSION,
                "avg_daily_value_idr",
            ),
            (&self.atr_pct, ATR_PCT_FORMULA_VERSION, "atr_pct"),
            (
                &self.estimated_spread_bps,
                ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
                "estimated_spread_bps",
            ),
        ];
        for (metric, expected_version, name) in expected {
            let assumed_spread = name == "estimated_spread_bps"
                && metric.formula_version == ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION;
            if metric.formula_version != expected_version && !assumed_spread {
                return Err(DomainError::ValidationError(format!(
                    "derived metric '{name}' has formula_version '{}', expected '{expected_version}'",
                    metric.formula_version
                )));
            }
        }
        Ok(())
    }
}

/// Pair of Market Profile specification and the derived metrics computed for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfileDerivation {
    pub profile: MarketProfile,
    pub derived: DerivedMarketMetrics,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    const PROFILE_TOML: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

    fn test_spec() -> MarketProfileSpec {
        crate::config::load_market_profile_spec_from_str(PROFILE_TOML)
            .expect("repo market profile config must load")
    }

    fn test_recorded_at() -> DateTime<Utc> {
        crate::utc_from_text("2026-12-18T00:00:00Z").unwrap()
    }

    fn test_profile() -> MarketProfile {
        let spec = test_spec();
        MarketProfile::from_spec(
            &spec,
            ListingId::new("bei:IDX:BBCA:RG").unwrap(),
            Symbol::new("BBCA").unwrap(),
            Some(Isin::new("ID1000109507").unwrap()),
            NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            None,
            test_recorded_at(),
            false,
        )
    }

    #[test]
    fn idx_tick_size_and_effective_dates_work_accurately() {
        let p = test_profile();
        assert_eq!(p.profile_version, "idx-profile-v0.1");
        assert_eq!(p.profile_sha256, crate::config::config_sha256(PROFILE_TOML));
        assert_eq!(p.lot_size, dec!(100));
        assert_eq!(p.currency, "IDR");
        assert_eq!(p.session_timezone, "Asia/Jakarta");
        assert_eq!(p.recorded_at, test_recorded_at());
        assert_eq!(p.tick_size_for(dec!(150)), dec!(1));
        assert_eq!(p.tick_size_for(dec!(199)), dec!(1));
        assert_eq!(p.tick_size_for(dec!(200)), dec!(2));
        assert_eq!(p.tick_size_for(dec!(350)), dec!(2));
        assert_eq!(p.tick_size_for(dec!(500)), dec!(5));
        assert_eq!(p.tick_size_for(dec!(1500)), dec!(5));
        assert_eq!(p.tick_size_for(dec!(2000)), dec!(10));
        assert_eq!(p.tick_size_for(dec!(3500)), dec!(10));
        assert_eq!(p.tick_size_for(dec!(5000)), dec!(25));
        assert_eq!(p.tick_size_for(dec!(34500)), dec!(25));
        assert_eq!(p.round_down_to_tick(dec!(34518)).unwrap(), dec!(34500));
        assert_eq!(p.round_up_to_tick(dec!(34501)).unwrap(), dec!(34525));
        assert!(!p.is_effective_on(NaiveDate::from_ymd_opt(2020, 12, 31).unwrap()));
        assert!(p.is_effective_on(NaiveDate::from_ymd_opt(2021, 1, 4).unwrap()));
    }

    #[test]
    fn derived_metric_without_recorded_at_is_rejected() {
        // A derived value missing its UTC recorded_at must never deserialize.
        let json = r#"{
            "value": "200000000000",
            "window": {"start_date": "2021-01-04", "end_date": "2021-01-15", "bars_considered": 10},
            "formula_version": "idx-avg-daily-value-idr-v0.1"
        }"#;
        let err = serde_json::from_str::<DerivedMetric>(json)
            .expect_err("derived metric without recorded_at must be rejected");
        assert!(
            err.to_string().contains("recorded_at"),
            "error must mention recorded_at: {err}"
        );
        // A complete payload round-trips.
        let ok = r#"{
            "value": "200000000000",
            "window": {"start_date": "2021-01-04", "end_date": "2021-01-15", "bars_considered": 10},
            "recorded_at": "2026-12-18T00:00:00Z",
            "formula_version": "idx-avg-daily-value-idr-v0.1"
        }"#;
        let metric: DerivedMetric = serde_json::from_str(ok).unwrap();
        assert_eq!(metric.recorded_at, test_recorded_at());
        metric.validate().unwrap();
    }

    #[test]
    fn derived_metric_validation_rejects_empty_formula_and_inverted_window() {
        let mut metric = DerivedMetric {
            value: Some(dec!(1)),
            window: DataWindow {
                start_date: NaiveDate::from_ymd_opt(2021, 1, 15).unwrap(),
                end_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
                bars_considered: 10,
            },
            recorded_at: test_recorded_at(),
            formula_version: AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string(),
        };
        assert!(metric.validate().is_err());
        metric.window.start_date = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        metric.formula_version = String::new();
        assert!(metric.validate().is_err());
        metric.formula_version = AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string();
        metric.validate().unwrap();
    }
}
