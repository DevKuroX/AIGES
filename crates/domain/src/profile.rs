use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use crate::error::DomainResult;
use crate::identity::{Isin, ListingId, MarketClass, Symbol};
use crate::numeric::{round_down_to_increment, round_up_to_increment};

/// Official IDX price tick-size tier (verified empirically from BEI ITCH Type L/M).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickSizeTier {
    pub min_price_inclusive: Decimal,
    pub max_price_exclusive: Option<Decimal>,
    pub tick_size: Decimal,
}

/// Shared, versioned, effective-dated Market Profile consumed across
/// Research Engine, Risk Guard, SAKSI, and portfolio accounting.
/// Historical simulations must check `is_effective_on(date)` rather than
/// retroactively applying current specifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfile {
    pub profile_version: String,
    pub listing_id: ListingId,
    pub market_class: MarketClass,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub lot_size: Decimal,
    pub tick_tiers: Vec<TickSizeTier>,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<Decimal>,
    pub avg_daily_value_idr: Option<Decimal>,
    pub atr_pct: Option<Decimal>,
    pub estimated_spread_bps: Decimal,
    pub has_unverified_corporate_action: bool,
}

impl MarketProfile {
    /// Standard IDX equity tick-size tiers (verified from BEI ITCH `Type L/M` tick table).
    pub fn standard_idx_tick_tiers() -> Vec<TickSizeTier> {
        vec![
            TickSizeTier {
                min_price_inclusive: dec!(0),
                max_price_exclusive: Some(dec!(200)),
                tick_size: dec!(1),
            },
            TickSizeTier {
                min_price_inclusive: dec!(200),
                max_price_exclusive: Some(dec!(500)),
                tick_size: dec!(2),
            },
            TickSizeTier {
                min_price_inclusive: dec!(500),
                max_price_exclusive: Some(dec!(2000)),
                tick_size: dec!(5),
            },
            TickSizeTier {
                min_price_inclusive: dec!(2000),
                max_price_exclusive: Some(dec!(5000)),
                tick_size: dec!(10),
            },
            TickSizeTier {
                min_price_inclusive: dec!(5000),
                max_price_exclusive: None,
                tick_size: dec!(25),
            },
        ]
    }

    /// Legacy IDX profile values; moves to versioned configuration in T0-09/T0-10.
    #[allow(clippy::too_many_arguments)]
    pub fn idx_equity_default(
        listing_id: ListingId,
        symbol: Symbol,
        isin: Option<Isin>,
        effective_from: NaiveDate,
        avg_daily_value_idr: Option<Decimal>,
        atr_pct: Option<Decimal>,
        estimated_spread_bps: Decimal,
        has_unverified_corporate_action: bool,
    ) -> Self {
        Self {
            profile_version: "idx-profile-v0.1".to_string(),
            listing_id,
            market_class: MarketClass::Equity,
            symbol,
            isin,
            effective_from,
            effective_to: None,
            lot_size: dec!(100),
            tick_tiers: Self::standard_idx_tick_tiers(),
            session_timezone: "Asia/Jakarta".to_string(),
            daily_price_limit_pct: None, // Must be verified from official IDX circular per period.
            avg_daily_value_idr,
            atr_pct,
            estimated_spread_bps,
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
        dec!(1)
    }

    pub fn round_down_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_down_to_increment(price, self.tick_size_for(price))
    }

    pub fn round_up_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_up_to_increment(price, self.tick_size_for(price))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idx_tick_size_and_effective_dates_work_accurately() {
        let p = MarketProfile::idx_equity_default(
            ListingId::new("bei:IDX:BBCA:RG").unwrap(),
            Symbol::new("BBCA").unwrap(),
            Some(Isin::new("ID1000109507").unwrap()),
            NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            Some(dec!(500_000_000_000)),
            Some(dec!(0.025)),
            dec!(10),
            false,
        );
        assert_eq!(p.tick_size_for(dec!(150)), dec!(1));
        assert_eq!(p.tick_size_for(dec!(350)), dec!(2));
        assert_eq!(p.tick_size_for(dec!(1500)), dec!(5));
        assert_eq!(p.tick_size_for(dec!(3500)), dec!(10));
        assert_eq!(p.tick_size_for(dec!(34500)), dec!(25));
        assert_eq!(p.round_down_to_tick(dec!(34518)).unwrap(), dec!(34500));
        assert_eq!(p.round_up_to_tick(dec!(34501)).unwrap(), dec!(34525));
        assert!(!p.is_effective_on(NaiveDate::from_ymd_opt(2020, 12, 31).unwrap()));
        assert!(p.is_effective_on(NaiveDate::from_ymd_opt(2021, 1, 4).unwrap()));
    }
}
