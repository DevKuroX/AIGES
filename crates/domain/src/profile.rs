use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::identity::{Isin, ListingId, MarketClass, Symbol};

/// Official IDX price tick-size tier (verified empirically from BEI ITCH Type L/M).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickSizeTier {
    pub min_price_inclusive: f64,
    pub max_price_exclusive: Option<f64>,
    pub tick_size: f64,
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
    pub lot_size: i64,
    pub tick_tiers: Vec<TickSizeTier>,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<f64>,
    pub avg_daily_value_idr: Option<f64>,
    pub atr_pct: Option<f64>,
    pub estimated_spread_bps: f64,
    pub has_unverified_corporate_action: bool,
}

impl MarketProfile {
    /// Standard IDX equity tick-size tiers (verified from BEI ITCH `Type L/M` tick table).
    pub fn standard_idx_tick_tiers() -> Vec<TickSizeTier> {
        vec![
            TickSizeTier {
                min_price_inclusive: 0.0,
                max_price_exclusive: Some(200.0),
                tick_size: 1.0,
            },
            TickSizeTier {
                min_price_inclusive: 200.0,
                max_price_exclusive: Some(500.0),
                tick_size: 2.0,
            },
            TickSizeTier {
                min_price_inclusive: 500.0,
                max_price_exclusive: Some(2_000.0),
                tick_size: 5.0,
            },
            TickSizeTier {
                min_price_inclusive: 2_000.0,
                max_price_exclusive: Some(5_000.0),
                tick_size: 10.0,
            },
            TickSizeTier {
                min_price_inclusive: 5_000.0,
                max_price_exclusive: None,
                tick_size: 25.0,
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
        avg_daily_value_idr: Option<f64>,
        atr_pct: Option<f64>,
        estimated_spread_bps: f64,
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
            lot_size: 100,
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

    pub fn tick_size_for(&self, price: f64) -> f64 {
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
        1.0
    }

    pub fn round_down_to_tick(&self, price: f64) -> f64 {
        let tick = self.tick_size_for(price);
        if tick <= 0.0 {
            return price;
        }
        (price / tick).floor() * tick
    }

    pub fn round_up_to_tick(&self, price: f64) -> f64 {
        let tick = self.tick_size_for(price);
        if tick <= 0.0 {
            return price;
        }
        (price / tick).ceil() * tick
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
            Some(500_000_000_000.0),
            Some(0.025),
            10.0,
            false,
        );
        assert_eq!(p.tick_size_for(150.0), 1.0);
        assert_eq!(p.tick_size_for(350.0), 2.0);
        assert_eq!(p.tick_size_for(1_500.0), 5.0);
        assert_eq!(p.tick_size_for(3_500.0), 10.0);
        assert_eq!(p.tick_size_for(34_500.0), 25.0);
        assert_eq!(p.round_down_to_tick(34_518.0), 34_500.0);
        assert_eq!(p.round_up_to_tick(34_501.0), 34_525.0);
        assert!(!p.is_effective_on(NaiveDate::from_ymd_opt(2020, 12, 31).unwrap()));
        assert!(p.is_effective_on(NaiveDate::from_ymd_opt(2021, 1, 4).unwrap()));
    }
}
