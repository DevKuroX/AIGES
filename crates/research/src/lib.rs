use aiges_domain::{
    DailyBar, DataWindow, Decimal, DerivedMarketMetrics, DerivedMetric, Direction, DomainResult,
    EntryMode, EvidenceItem, IndexBar, Isin, ListingId, MarketContextSnapshot, MarketProfile,
    MarketProfileDerivation, MarketProfileSpec, MarketRegimeState, PointInTime, ResearchCandidate,
    ResearchDecision, ResearchOutput, Symbol, TopMoverSnapshotItem, VenueSegment,
    ATR_PCT_FORMULA_VERSION, AVG_DAILY_VALUE_IDR_FORMULA_VERSION,
    ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal_macros::dec;
use sha2::{Digest, Sha256};

pub const ENGINE_VERSION: &str = "aiges-research-v0.1.0";
pub const BASELINE_PATTERN_ID: &str = "IDX_PULLBACK_LIMIT_V1";
pub const BASELINE_PATTERN_VERSION: &str = "1.0.0";

const MIN_LOOKBACK_BARS: usize = 10;
const MIN_AVG_DAILY_VALUE_IDR: Decimal = dec!(5_000_000_000); // 5B IDR/day liquid filter

/// Builds the shared P0 market context strictly from bars with `trade_date <= decision_date`
/// (zero look-ahead): IHSG regime + derived Top Mover snapshot (`context_only = true`).
pub fn build_market_context(
    decision_date: NaiveDate,
    decision_time: DateTime<Utc>,
    ihsg_bars: &[IndexBar],
    day_equity_bars: &[DailyBar],
) -> MarketContextSnapshot {
    let mut hist: Vec<&IndexBar> = ihsg_bars
        .iter()
        .filter(|b| b.trade_date <= decision_date)
        .collect();
    hist.sort_by_key(|b| b.trade_date);

    let ihsg_close = hist.last().map(|b| b.close);
    let ihsg_sma = if hist.len() >= MIN_LOOKBACK_BARS {
        let sum: Decimal = hist[hist.len() - MIN_LOOKBACK_BARS..]
            .iter()
            .map(|b| b.close)
            .sum();
        Some(sum / Decimal::from(MIN_LOOKBACK_BARS as u32))
    } else {
        None
    };

    let ihsg_regime = match (ihsg_close, ihsg_sma) {
        (Some(c), Some(sma)) if c > sma * dec!(1.005) => MarketRegimeState::Uptrend,
        (Some(c), Some(sma)) if c < sma * dec!(0.995) => MarketRegimeState::Downtrend,
        (Some(_), Some(_)) => MarketRegimeState::Ranging,
        _ => MarketRegimeState::InsufficientData,
    };

    // Derive Top Mover strictly from owned bars on `decision_date` (context only — NEVER entry trigger).
    let mut movers: Vec<(Symbol, Decimal, Decimal, ListingId)> = day_equity_bars
        .iter()
        .filter(|b| {
            b.trade_date == decision_date
                && !b.has_known_availability_block()
                && !b.has_data_quality_block()
                && b.value.unwrap_or(Decimal::ZERO) >= MIN_AVG_DAILY_VALUE_IDR
        })
        .filter_map(|b| {
            let prev = b.prev_close.filter(|&p| p > Decimal::ZERO)?;
            let pct = (b.close - prev) / prev * dec!(100);
            Some((
                b.symbol.clone(),
                pct,
                b.value.unwrap_or(Decimal::ZERO),
                b.listing_id.clone(),
            ))
        })
        .collect();
    movers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let top_movers_derived: Vec<TopMoverSnapshotItem> = movers
        .into_iter()
        .take(5)
        .enumerate()
        .map(
            |(i, (ticker, pct_change, value_idr, listing_id))| TopMoverSnapshotItem {
                rank: i + 1,
                listing_id,
                symbol: ticker,
                pct_change,
                value_idr,
                context_only: true,
            },
        )
        .collect();

    MarketContextSnapshot {
        trade_date: decision_date,
        decision_time,
        ihsg_close,
        ihsg_sma,
        ihsg_regime,
        top_movers_derived,
        context_note: "IHSG from BEI IX; Top Mover derived from owned bars (context_only=true, never triggers entry).".to_string(),
    }
}

/// Derives an effective-dated Market Profile **specification** (from versioned
/// config) plus observed/derived metrics strictly from historical bars `<= decision_date`.
///
/// Observed values (`avg_daily_value_idr`, `atr_pct`, `estimated_spread_bps`) are
/// derived series carrying their data window, UTC `recorded_at`, and formula version;
/// they are never stored inside the profile specification (G-15, ARCHITECTURE Bab 7.4).
/// The arithmetic is unchanged from the legacy derivation so research/risk/SAKSI
/// results stay identical.
#[allow(clippy::too_many_arguments)]
pub fn derive_market_profile(
    spec: &MarketProfileSpec,
    listing_id: ListingId,
    ticker: Symbol,
    isin: Option<Isin>,
    bars: &[DailyBar],
    decision_date: NaiveDate,
    has_unverified_corporate_action: bool,
    recorded_at: DateTime<Utc>,
) -> MarketProfileDerivation {
    let mut hist: Vec<&DailyBar> = bars
        .iter()
        .filter(|b| {
            b.trade_date <= decision_date
                && !b.has_known_availability_block()
                && !b.has_data_quality_block()
        })
        .collect();
    hist.sort_by_key(|b| b.trade_date);

    let effective_from = hist.first().map(|b| b.trade_date).unwrap_or(decision_date);
    let window = if hist.len() > MIN_LOOKBACK_BARS {
        &hist[hist.len() - MIN_LOOKBACK_BARS..]
    } else {
        &hist[..]
    };

    let data_window = match (window.first(), window.last()) {
        (Some(first), Some(last)) => DataWindow {
            start_date: first.trade_date,
            end_date: last.trade_date,
            bars_considered: window.len(),
        },
        _ => DataWindow {
            start_date: decision_date,
            end_date: decision_date,
            bars_considered: 0,
        },
    };

    let vals: Vec<Decimal> = window.iter().filter_map(|b| b.value).collect();
    let avg_daily_value_idr = if vals.is_empty() {
        None
    } else {
        Some(vals.iter().sum::<Decimal>() / Decimal::from(vals.len() as u32))
    };

    let ranges: Vec<Decimal> = window
        .iter()
        .filter_map(|b| match (b.high, b.low) {
            (Some(h), Some(l))
                if h > Decimal::ZERO && l > Decimal::ZERO && b.close > Decimal::ZERO =>
            {
                Some((h - l) / b.close)
            }
            _ => None,
        })
        .collect();
    let atr_pct = if ranges.is_empty() {
        None
    } else {
        Some(ranges.iter().sum::<Decimal>() / Decimal::from(ranges.len() as u32))
    };

    let spreads: Vec<Decimal> = window
        .iter()
        .filter_map(|b| match (b.bid, b.offer) {
            (Some(bid), Some(ask)) if bid > Decimal::ZERO && ask > bid => {
                Some((ask - bid) / ((ask + bid) / dec!(2)) * dec!(10_000))
            }
            _ => None,
        })
        .collect();
    let estimated_spread_bps = if spreads.is_empty() {
        dec!(25) // conservative fallback bps when quote spread unavailable
    } else {
        spreads.iter().sum::<Decimal>() / Decimal::from(spreads.len() as u32)
    };

    let profile = MarketProfile::from_spec(
        spec,
        listing_id,
        ticker.clone(),
        isin,
        effective_from,
        None,
        recorded_at,
        has_unverified_corporate_action,
    );
    let derived = DerivedMarketMetrics {
        listing_id: profile.listing_id.clone(),
        symbol: ticker,
        profile_version: profile.profile_version.clone(),
        avg_daily_value_idr: DerivedMetric {
            value: avg_daily_value_idr,
            window: data_window.clone(),
            recorded_at,
            formula_version: AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string(),
        },
        atr_pct: DerivedMetric {
            value: atr_pct,
            window: data_window.clone(),
            recorded_at,
            formula_version: ATR_PCT_FORMULA_VERSION.to_string(),
        },
        estimated_spread_bps: DerivedMetric {
            value: Some(estimated_spread_bps),
            window: data_window,
            recorded_at,
            formula_version: ESTIMATED_SPREAD_BPS_FORMULA_VERSION.to_string(),
        },
    };
    MarketProfileDerivation { profile, derived }
}

/// Evaluates the 5-layer Research Engine for `IDX_PULLBACK_LIMIT_V1` strictly on `decision_date` close.
/// - Anti-lookahead: ignores any bar with `trade_date > decision_date`.
/// - Emits `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, or `ABSTAIN_INSUFFICIENT_DATA`.
/// - Never mixes Risk/Event rejection into `ResearchDecision` and never fabricates synthetic candidate params.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_pullback_baseline(
    ticker: &Symbol,
    isin: Option<Isin>,
    board: VenueSegment,
    bars_all: &[DailyBar],
    decision_date: NaiveDate,
    profile: &MarketProfile,
    derived: &DerivedMarketMetrics,
    context: &MarketContextSnapshot,
) -> DomainResult<ResearchOutput> {
    let signal_id = deterministic_signal_id(&profile.listing_id, decision_date);

    // Anti-lookahead: trade date <= decision date, and point-in-time at `decision_time`
    // (ARCHITECTURE Bab 7.5). Records known to be unavailable are dropped; records whose
    // availability is unknown are kept but reported as opposing evidence, never as verified.
    let decision_time = context.decision_time;
    let mut unverified = 0usize;
    let mut hist: Vec<&DailyBar> = bars_all
        .iter()
        .filter(|b| b.trade_date <= decision_date)
        .filter(|b| match b.timestamps.point_in_time(decision_time) {
            PointInTime::Available => true,
            PointInTime::AvailabilityUnverified => {
                unverified += 1;
                true
            }
            PointInTime::NotYetAvailable | PointInTime::OutsideValidity => false,
        })
        .collect();
    hist.sort_by_key(|b| b.trade_date);

    let mut supporting = Vec::new();
    let mut opposing = Vec::new();
    if unverified > 0 {
        opposing.push(EvidenceItem {
            layer: "data_availability".to_string(),
            summary: "input bars without verified available_at; point-in-time not proven"
                .to_string(),
            observed_value: format!("availability_unverified_bars={unverified}"),
        });
    }

    // Fail-closed: every bar must belong to the listing the profile describes.
    if bars_all.iter().any(|b| b.listing_id != profile.listing_id) {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "bars belong to a different listing than the MarketProfile",
            supporting,
            opposing,
        ));
    }

    // Check MarketProfile effective date validity
    if !profile.is_effective_on(decision_date) {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "MarketProfile is not effective on decision_date",
            supporting,
            opposing,
        ));
    }

    // Require candle-close bar exactly on `decision_date`
    let Some(&today) = hist.last().filter(|b| b.trade_date == decision_date) else {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "no candle-close bar on decision_date",
            supporting,
            opposing,
        ));
    };

    if today.has_known_availability_block() {
        opposing.push(EvidenceItem {
            layer: "context_event".to_string(),
            summary: "zero-trade or unverified suspension bar on decision_date".to_string(),
            observed_value: today.availability_label().to_string(),
        });
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "instrument inactive or unverified suspension on decision_date",
            supporting,
            opposing,
        ));
    }

    if today.has_data_quality_block() {
        opposing.push(EvidenceItem {
            layer: "data_quality".to_string(),
            summary: "decision_date bar is not FRESH; research fails closed".to_string(),
            observed_value: today.data_quality.as_str().to_string(),
        });
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            &format!(
                "decision_date bar data_quality is {} (not FRESH)",
                today.data_quality.as_str()
            ),
            supporting,
            opposing,
        ));
    }

    // Require >= 10 active bars with High/Low for structure + ATR calculation
    let active_hl: Vec<&DailyBar> = hist
        .iter()
        .copied()
        .filter(|b| {
            !b.has_known_availability_block()
                && !b.has_data_quality_block()
                && b.high.unwrap_or(Decimal::ZERO) > Decimal::ZERO
                && b.low.unwrap_or(Decimal::ZERO) > Decimal::ZERO
        })
        .collect();

    if active_hl.len() < MIN_LOOKBACK_BARS {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            &format!(
                "insufficient active OHLC history ({} < {} required bars)",
                active_hl.len(),
                MIN_LOOKBACK_BARS
            ),
            supporting,
            opposing,
        ));
    }

    let window = &active_hl[active_hl.len() - MIN_LOOKBACK_BARS..];

    // --- LAYER 1: MARKET REGIME ---
    match context.ihsg_regime {
        MarketRegimeState::Uptrend => supporting.push(EvidenceItem {
            layer: "market_regime".to_string(),
            summary: "IHSG above 10-day SMA (constructive regime)".to_string(),
            observed_value: format!(
                "close={:.2}, sma10={:.2}",
                context.ihsg_close.unwrap_or(Decimal::ZERO).round_dp(2),
                context.ihsg_sma.unwrap_or(Decimal::ZERO).round_dp(2)
            ),
        }),
        MarketRegimeState::Ranging => supporting.push(EvidenceItem {
            layer: "market_regime".to_string(),
            summary: "IHSG ranging near 10-day SMA".to_string(),
            observed_value: format!(
                "close={:.2}",
                context.ihsg_close.unwrap_or(Decimal::ZERO).round_dp(2)
            ),
        }),
        MarketRegimeState::Downtrend => opposing.push(EvidenceItem {
            layer: "market_regime".to_string(),
            summary: "IHSG below 10-day SMA (headwind regime)".to_string(),
            observed_value: format!(
                "close={:.2}, sma10={:.2}",
                context.ihsg_close.unwrap_or(Decimal::ZERO).round_dp(2),
                context.ihsg_sma.unwrap_or(Decimal::ZERO).round_dp(2)
            ),
        }),
        MarketRegimeState::InsufficientData => opposing.push(EvidenceItem {
            layer: "market_regime".to_string(),
            summary: "IHSG regime history insufficient".to_string(),
            observed_value: "insufficient_data".to_string(),
        }),
    }

    // --- LAYER 2: MARKET STRUCTURE ---
    let sma10: Decimal =
        window.iter().map(|b| b.close).sum::<Decimal>() / Decimal::from(window.len() as u32);
    let swing_high_10 = window
        .iter()
        .filter_map(|b| b.high)
        .fold(Decimal::MIN, Decimal::max);
    let swing_low_5 = window[window.len() - 5..]
        .iter()
        .filter_map(|b| b.low)
        .fold(Decimal::MAX, Decimal::min);
    let pullback_pct = if swing_high_10 > Decimal::ZERO {
        (swing_high_10 - today.close) / swing_high_10 * dec!(100)
    } else {
        Decimal::ZERO
    };

    if today.close > sma10 {
        supporting.push(EvidenceItem {
            layer: "market_structure".to_string(),
            summary: "close holds above 10-bar SMA uptrend structure".to_string(),
            observed_value: format!(
                "close={:.0} > sma10={:.1}",
                today.close.round_dp(0),
                sma10.round_dp(1)
            ),
        });
    } else {
        opposing.push(EvidenceItem {
            layer: "market_structure".to_string(),
            summary: "close below 10-bar SMA (no uptrend structure)".to_string(),
            observed_value: format!(
                "close={:.0} <= sma10={:.1}",
                today.close.round_dp(0),
                sma10.round_dp(1)
            ),
        });
    }

    // --- LAYER 3: TECHNICAL & MOMENTUM (single coherent hypothesis, no indicator voting) ---
    let atr_abs: Decimal = window
        .iter()
        .map(|b| b.high.unwrap_or(b.close) - b.low.unwrap_or(b.close))
        .sum::<Decimal>()
        / Decimal::from(window.len() as u32);
    let avg_val = derived.avg_daily_value_idr.value.unwrap_or(Decimal::ZERO);

    if avg_val >= MIN_AVG_DAILY_VALUE_IDR {
        supporting.push(EvidenceItem {
            layer: "technical_momentum".to_string(),
            summary: "meets minimum 10-day liquidity floor".to_string(),
            observed_value: format!("avg_value_idr={:.0}", avg_val.round_dp(0)),
        });
    } else {
        opposing.push(EvidenceItem {
            layer: "technical_momentum".to_string(),
            summary: "below minimum 5B IDR/day liquidity floor".to_string(),
            observed_value: format!("avg_value_idr={:.0}", avg_val.round_dp(0)),
        });
    }

    // --- LAYER 4: CONTEXT & EVENT (Top Mover strictly context, NEVER trigger) ---
    if let Some(tm) = context
        .top_movers_derived
        .iter()
        .find(|m| &m.symbol == ticker)
    {
        opposing.push(EvidenceItem {
            layer: "context_event".to_string(),
            summary: "present in derived Top Mover list (context warning against chasing)"
                .to_string(),
            observed_value: format!("rank={} pct={:.2}%", tm.rank, tm.pct_change.round_dp(2)),
        });
    }
    if today.open.is_none() {
        opposing.push(EvidenceItem {
            layer: "context_event".to_string(),
            summary: "source EoD bar lacks Open price (OHLC partially observed)".to_string(),
            observed_value: "open=null".to_string(),
        });
    }

    // --- LAYER 5: SETUP & DECISION ---
    let regime_severe_headwind = match (context.ihsg_close, context.ihsg_sma) {
        (Some(c), Some(sma)) => c < sma * dec!(0.97),
        _ => false,
    };

    let setup_valid = !regime_severe_headwind
        && today.close > sma10
        && avg_val >= MIN_AVG_DAILY_VALUE_IDR
        && (dec!(1.5)..=dec!(8.0)).contains(&pullback_pct)
        && atr_abs > Decimal::ZERO;

    if !setup_valid {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainNoSetup,
            &format!(
                "pattern {} conditions not met (pullback={:.2}%, close={:.0}, sma10={:.1}, avg_val={:.0})",
                BASELINE_PATTERN_ID,
                pullback_pct.round_dp(2),
                today.close.round_dp(0),
                sma10.round_dp(1),
                avg_val.round_dp(0)
            ),
            supporting,
            opposing,
        ));
    }

    // Decide immediate-at-close vs wait-limit-level within P0 limit-order contract
    let (entry_mode, raw_entry) = if pullback_pct >= dec!(3.5) {
        (EntryMode::ImmediateAtClose, today.close)
    } else {
        (EntryMode::WaitLimitLevel, today.close * dec!(0.995))
    };

    let entry_price = profile.round_down_to_tick(raw_entry)?;
    let tick = profile.tick_size_for(entry_price);
    let entry_zone_low = profile.round_down_to_tick((entry_price - tick).max(tick))?;
    let entry_zone_high = entry_price;

    // Structural stop loss: lower of 5-bar swing low and entry - 1.2 * ATR, tick-rounded down
    let raw_sl = swing_low_5.min(entry_price - dec!(1.2) * atr_abs);
    let stop_loss = profile.round_down_to_tick(raw_sl)?;

    if stop_loss <= Decimal::ZERO || stop_loss >= entry_price {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainNoSetup,
            "invalid structural stop distance (SL >= entry)",
            supporting,
            opposing,
        ));
    }

    let risk_distance = entry_price - stop_loss;
    let take_profit_gross = profile.round_up_to_tick(entry_price + dec!(2.0) * risk_distance)?;
    let expiry_bars = 5u32;
    let valid_until = decision_date + Duration::days(7);

    supporting.push(EvidenceItem {
        layer: "setup_decision".to_string(),
        summary: format!(
            "valid {} pullback inside [1.5%, 8.0%] band",
            BASELINE_PATTERN_ID
        ),
        observed_value: format!(
            "pullback={:.2}%, entry={:.0}, sl={:.0}, tp_gross={:.0}",
            pullback_pct.round_dp(2),
            entry_price.round_dp(0),
            stop_loss.round_dp(0),
            take_profit_gross.round_dp(0)
        ),
    });

    Ok(ResearchOutput {
        signal_id,
        decision_time: context.decision_time,
        listing_id: profile.listing_id.clone(),
        symbol: ticker.clone(),
        isin,
        segment: board,
        decision_date,
        engine_version: ENGINE_VERSION.to_string(),
        pattern_id: BASELINE_PATTERN_ID.to_string(),
        pattern_version: BASELINE_PATTERN_VERSION.to_string(),
        profile_version: profile.profile_version.clone(),
        research_decision: ResearchDecision::SignalCandidate,
        abstain_reason: None,
        candidate: Some(ResearchCandidate {
            direction: Direction::Long,
            entry_mode,
            entry_price,
            entry_zone_low,
            entry_zone_high,
            stop_loss,
            take_profit_gross,
            invalidation_condition: format!(
                "daily close strictly below structural SL {:.0} IDR",
                stop_loss.round_dp(0)
            ),
            expiry_bars,
            valid_until,
        }),
        supporting_evidence: supporting,
        opposing_evidence: opposing,
        market_context: context.clone(),
    })
}

#[allow(clippy::too_many_arguments)]
fn abstain_output(
    signal_id: String,
    ticker: Symbol,
    isin: Option<Isin>,
    board: VenueSegment,
    decision_date: NaiveDate,
    profile: &MarketProfile,
    context: &MarketContextSnapshot,
    decision: ResearchDecision,
    reason: &str,
    supporting: Vec<EvidenceItem>,
    opposing: Vec<EvidenceItem>,
) -> ResearchOutput {
    ResearchOutput {
        signal_id,
        decision_time: context.decision_time,
        listing_id: profile.listing_id.clone(),
        symbol: ticker,
        isin,
        segment: board,
        decision_date,
        engine_version: ENGINE_VERSION.to_string(),
        pattern_id: BASELINE_PATTERN_ID.to_string(),
        pattern_version: BASELINE_PATTERN_VERSION.to_string(),
        profile_version: profile.profile_version.clone(),
        research_decision: decision,
        abstain_reason: Some(reason.to_string()),
        candidate: None, // Strictly None on ABSTAIN — synthetic params prohibited.
        supporting_evidence: supporting,
        opposing_evidence: opposing,
        market_context: context.clone(),
    }
}

fn deterministic_signal_id(listing_id: &ListingId, decision_date: NaiveDate) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{}|{}|{}|{}|{}",
            ENGINE_VERSION,
            BASELINE_PATTERN_ID,
            BASELINE_PATTERN_VERSION,
            listing_id,
            decision_date
        )
        .as_bytes(),
    );
    let digest = hex::encode(hasher.finalize());
    format!("sig-{}", &digest[..16])
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{DataQuality, PriceAdjustmentBasis, TimestampSet};
    use rust_decimal_macros::dec;

    fn lid() -> ListingId {
        ListingId::new("bei:IDX:BBCA:MB").unwrap()
    }

    fn mb() -> VenueSegment {
        VenueSegment::new("MB").unwrap()
    }

    const PROFILE_TOML: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

    fn test_spec() -> MarketProfileSpec {
        aiges_domain::load_market_profile_spec_from_str(PROFILE_TOML)
            .expect("repo market profile config must load")
    }

    fn test_recorded_at() -> DateTime<Utc> {
        aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap()
    }

    fn mk_bar(
        date: NaiveDate,
        close: Decimal,
        high: Decimal,
        low: Decimal,
        val: Decimal,
    ) -> DailyBar {
        DailyBar {
            listing_id: lid(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: Some(Isin::new("ID1000109507").unwrap()),
            segment: mb(),
            trade_date: date,
            prev_close: Some(close - dec!(50)),
            open: None,
            high: Some(high),
            low: Some(low),
            close,
            change: Some(dec!(50)),
            volume: Some(10_000_000),
            value: Some(val),
            frequency: Some(5_000),
            offer: Some(close + dec!(25)),
            offer_volume: Some(100_000),
            bid: Some(close),
            bid_volume: Some(100_000),
            remarks: None,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability: None,
            availability_note: None,
            data_quality: DataQuality::Fresh,
            source_product: "test".to_string(),
            source_file: "test.txt".to_string(),
            timestamps: TimestampSet::received(
                aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
            ),
        }
    }

    #[test]
    fn emits_candidate_on_valid_pullback_and_ignores_future_bars() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let closes = [
            dec!(33_000),
            dec!(33_200),
            dec!(33_500),
            dec!(34_000),
            dec!(34_500),
            dec!(35_000),
            dec!(35_500),
            dec!(36_000),
            dec!(35_600),
            dec!(35_000), // pullback ~2.78% from 36,000, still > SMA10 (34,530)
        ];
        let mut bars: Vec<DailyBar> = closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let d = base + Duration::days(i as i64);
                mk_bar(d, c, c + dec!(300), c - dec!(300), dec!(200_000_000_000))
            })
            .collect();

        let decision_date = base + Duration::days(9);
        // Append a future crash bar that must NEVER be seen on decision_date (anti-lookahead)
        bars.push(mk_bar(
            decision_date + Duration::days(1),
            dec!(10_000),
            dec!(10_500),
            dec!(9_500),
            dec!(200_000_000_000),
        ));

        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            Some(Isin::new("ID1000109507").unwrap()),
            &bars,
            decision_date,
            false,
            test_recorded_at(),
        );
        let profile = derivation.profile;
        let derived = derivation.derived;
        let ctx = MarketContextSnapshot {
            trade_date: decision_date,
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            ihsg_close: Some(dec!(6150)),
            ihsg_sma: Some(dec!(6050)),
            ihsg_regime: MarketRegimeState::Uptrend,
            top_movers_derived: vec![],
            context_note: "test".to_string(),
        };

        let out = evaluate_pullback_baseline(
            &ticker,
            profile.isin.clone(),
            mb(),
            &bars,
            decision_date,
            &profile,
            &derived,
            &ctx,
        )
        .unwrap();
        assert_eq!(out.research_decision, ResearchDecision::SignalCandidate);
        let cand = out.candidate.expect("candidate must be populated");
        assert!(cand.stop_loss < cand.entry_price);
        assert!(cand.take_profit_gross > cand.entry_price);
        assert!(!out.supporting_evidence.is_empty());
        assert!(!out.opposing_evidence.is_empty());
    }

    #[test]
    fn abstain_has_strictly_none_candidate_never_synthetic() {
        let d = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let bars = vec![mk_bar(
            d,
            dec!(34_000),
            dec!(34_500),
            dec!(33_500),
            dec!(200_000_000_000),
        )];
        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &bars,
            d,
            false,
            test_recorded_at(),
        );
        let profile = derivation.profile;
        let derived = derivation.derived;
        let ctx = MarketContextSnapshot {
            trade_date: d,
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            ihsg_close: None,
            ihsg_sma: None,
            ihsg_regime: MarketRegimeState::InsufficientData,
            top_movers_derived: vec![],
            context_note: "test".to_string(),
        };
        let out =
            evaluate_pullback_baseline(&ticker, None, mb(), &bars, d, &profile, &derived, &ctx)
                .unwrap();
        assert_eq!(
            out.research_decision,
            ResearchDecision::AbstainInsufficientData
        );
        assert!(out.candidate.is_none());
    }
    #[test]
    fn point_in_time_drops_unavailable_bars_and_flags_unverified_ones() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let decision_date = base + Duration::days(9);
        let decision_time = aiges_domain::utc_from_text("2021-01-13T10:00:00Z").unwrap();
        let mut bars: Vec<DailyBar> = (0..10)
            .map(|i| {
                mk_bar(
                    base + Duration::days(i),
                    dec!(34_000),
                    dec!(34_300),
                    dec!(33_700),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        // The decision-day bar only becomes available after the decision instant.
        bars[9].timestamps.available_at =
            Some(aiges_domain::utc_from_text("2021-01-13T10:00:01Z").unwrap());
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            Symbol::new("BBCA").unwrap(),
            None,
            &bars,
            decision_date,
            false,
            test_recorded_at(),
        );
        let profile = derivation.profile;
        let derived = derivation.derived;
        let ctx = MarketContextSnapshot {
            trade_date: decision_date,
            decision_time,
            ihsg_close: None,
            ihsg_sma: None,
            ihsg_regime: MarketRegimeState::InsufficientData,
            top_movers_derived: vec![],
            context_note: "test".to_string(),
        };
        let out = evaluate_pullback_baseline(
            &Symbol::new("BBCA").unwrap(),
            None,
            mb(),
            &bars,
            decision_date,
            &profile,
            &derived,
            &ctx,
        )
        .unwrap();
        assert_eq!(out.decision_time, decision_time);
        assert_eq!(
            out.research_decision,
            ResearchDecision::AbstainInsufficientData
        );
        assert_eq!(
            out.abstain_reason.as_deref(),
            Some("no candle-close bar on decision_date")
        );
        let flag = out
            .opposing_evidence
            .iter()
            .find(|e| e.layer == "data_availability")
            .expect("flag");
        assert_eq!(flag.observed_value, "availability_unverified_bars=9");
    }

    #[test]
    fn bars_from_another_listing_abstain_fail_closed() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let mut bars: Vec<DailyBar> = (0..10)
            .map(|i| {
                mk_bar(
                    base + Duration::days(i),
                    dec!(34_000),
                    dec!(34_300),
                    dec!(33_700),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        let decision_date = base + Duration::days(9);
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            Symbol::new("BBCA").unwrap(),
            None,
            &bars,
            decision_date,
            false,
            test_recorded_at(),
        );
        let profile = derivation.profile;
        let derived = derivation.derived;
        bars[3].listing_id = ListingId::new("bei:IDX:BBCA:NG").unwrap();
        let ctx = MarketContextSnapshot {
            trade_date: decision_date,
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            ihsg_close: None,
            ihsg_sma: None,
            ihsg_regime: MarketRegimeState::InsufficientData,
            top_movers_derived: vec![],
            context_note: "test".to_string(),
        };
        let out = evaluate_pullback_baseline(
            &Symbol::new("BBCA").unwrap(),
            None,
            mb(),
            &bars,
            decision_date,
            &profile,
            &derived,
            &ctx,
        )
        .unwrap();
        assert_eq!(
            out.research_decision,
            ResearchDecision::AbstainInsufficientData
        );
        assert_eq!(
            out.abstain_reason.as_deref(),
            Some("bars belong to a different listing than the MarketProfile")
        );
        assert_eq!(out.listing_id, lid());
        assert!(out.candidate.is_none());
    }

    fn sample_ctx(decision_date: NaiveDate) -> MarketContextSnapshot {
        MarketContextSnapshot {
            trade_date: decision_date,
            decision_time: aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
            ihsg_close: Some(dec!(6150)),
            ihsg_sma: Some(dec!(6050)),
            ihsg_regime: MarketRegimeState::Uptrend,
            top_movers_derived: vec![],
            context_note: "test".to_string(),
        }
    }

    #[test]
    fn stale_and_gap_decision_bar_abstain_fail_closed() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let decision_date = base + Duration::days(9);
        let ticker = Symbol::new("BBCA").unwrap();
        for quality in [DataQuality::Stale, DataQuality::Gap] {
            let mut bars: Vec<DailyBar> = (0..10)
                .map(|i| {
                    mk_bar(
                        base + Duration::days(i),
                        dec!(34_000),
                        dec!(34_300),
                        dec!(33_700),
                        dec!(200_000_000_000),
                    )
                })
                .collect();
            bars[9].data_quality = quality;
            let derivation = derive_market_profile(
                &test_spec(),
                lid(),
                ticker.clone(),
                None,
                &bars,
                decision_date,
                false,
                test_recorded_at(),
            );
            let profile = derivation.profile;
            let derived = derivation.derived;
            let ctx = build_market_context(
                decision_date,
                aiges_domain::utc_from_text("2026-12-18T00:00:00Z").unwrap(),
                &[],
                &bars,
            );
            assert!(
                ctx.top_movers_derived.is_empty(),
                "{} decision bar must not enter derived Top Mover context",
                quality.as_str()
            );
            let out = evaluate_pullback_baseline(
                &ticker,
                None,
                mb(),
                &bars,
                decision_date,
                &profile,
                &derived,
                &sample_ctx(decision_date),
            )
            .unwrap();
            assert_eq!(
                out.research_decision,
                ResearchDecision::AbstainInsufficientData,
                "{} decision bar must abstain",
                quality.as_str()
            );
            assert!(out.candidate.is_none());
            assert_eq!(
                out.abstain_reason.as_deref(),
                Some(
                    format!(
                        "decision_date bar data_quality is {} (not FRESH)",
                        quality.as_str()
                    )
                    .as_str()
                )
            );
            assert!(out
                .opposing_evidence
                .iter()
                .any(|e| e.layer == "data_quality" && e.observed_value == quality.as_str()));
        }
    }

    #[test]
    fn stale_or_gap_history_bars_do_not_count_or_enter_profile() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let decision_date = base + Duration::days(9);
        let ticker = Symbol::new("BBCA").unwrap();
        for quality in [DataQuality::Stale, DataQuality::Gap] {
            let mut bars: Vec<DailyBar> = (0..10)
                .map(|i| {
                    mk_bar(
                        base + Duration::days(i),
                        dec!(34_000),
                        dec!(34_300),
                        dec!(33_700),
                        dec!(200_000_000_000),
                    )
                })
                .collect();
            // Poison one historical bar with an extreme price/value; it must be ignored.
            bars[3].data_quality = quality;
            bars[3].high = Some(dec!(999_000));
            bars[3].low = Some(dec!(1));
            bars[3].close = dec!(500_000);
            bars[3].value = Some(dec!(999_000_000_000));

            let derivation = derive_market_profile(
                &test_spec(),
                lid(),
                ticker.clone(),
                None,
                &bars,
                decision_date,
                false,
                test_recorded_at(),
            );
            let profile = derivation.profile;
            let derived = derivation.derived;
            assert!(
                derived.avg_daily_value_idr.value.unwrap() < dec!(300_000_000_000),
                "{} bar value must not enter derived profile",
                quality.as_str()
            );

            let out = evaluate_pullback_baseline(
                &ticker,
                None,
                mb(),
                &bars,
                decision_date,
                &profile,
                &derived,
                &sample_ctx(decision_date),
            )
            .unwrap();
            assert_eq!(
                out.research_decision,
                ResearchDecision::AbstainInsufficientData,
                "only 9 fresh history bars remain for {}",
                quality.as_str()
            );
            assert!(out
                .abstain_reason
                .as_deref()
                .unwrap_or("")
                .contains("insufficient active OHLC history (9 < 10"));
        }
    }

    #[test]
    fn stale_or_gap_bar_does_not_change_profile_avg_value_or_atr() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let decision_date = base + Duration::days(9);
        let ticker = Symbol::new("BBCA").unwrap();

        // Reference history: 9 fresh bars with day 3 absent.
        let clean: Vec<DailyBar> = (0..10)
            .filter(|i| *i != 3)
            .map(|i| {
                mk_bar(
                    base + Duration::days(i),
                    dec!(34_000),
                    dec!(34_300),
                    dec!(33_700),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        let clean_derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &clean,
            decision_date,
            false,
            test_recorded_at(),
        );
        let clean_profile = clean_derivation.profile;
        let clean_derived = clean_derivation.derived;
        assert_eq!(
            clean_derived.avg_daily_value_idr.value,
            Some(dec!(200_000_000_000))
        );
        let clean_atr = clean_derived
            .atr_pct
            .value
            .expect("fresh bars must yield ATR");
        assert!(clean_atr < dec!(0.02));

        for quality in [DataQuality::Stale, DataQuality::Gap] {
            // Same history plus one poisoned non-FRESH bar at day 3 carrying an
            // extreme range and transaction value. The derivation filter must drop
            // it entirely so the profile is byte-for-byte the clean history.
            let mut poisoned = clean.clone();
            let mut bad = mk_bar(
                base + Duration::days(3),
                dec!(500_000),
                dec!(999_000),
                dec!(1),
                dec!(999_000_000_000),
            );
            bad.data_quality = quality;
            poisoned.push(bad);
            poisoned.sort_by_key(|b| b.trade_date);

            let derivation = derive_market_profile(
                &test_spec(),
                lid(),
                ticker.clone(),
                None,
                &poisoned,
                decision_date,
                false,
                test_recorded_at(),
            );
            let profile = derivation.profile;
            let derived = derivation.derived;
            assert_eq!(
                derived.avg_daily_value_idr.value,
                clean_derived.avg_daily_value_idr.value,
                "{} bar value must not change derived avg_daily_value_idr",
                quality.as_str()
            );
            assert_eq!(
                derived.atr_pct.value,
                clean_derived.atr_pct.value,
                "{} bar range must not change derived ATR",
                quality.as_str()
            );
            assert_eq!(
                profile.effective_from,
                clean_profile.effective_from,
                "{} bar must not enter the derived profile history",
                quality.as_str()
            );
        }
    }
    #[test]
    fn derived_metrics_carry_window_recorded_at_formula_version_and_legacy_values() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let ticker = Symbol::new("BBCA").unwrap();
        // 12 bars: the derivation window is the last 10 fresh bars (days 2..=11).
        let bars: Vec<DailyBar> = (0..12)
            .map(|i| {
                let val = dec!(100_000_000_000) + Decimal::from(i as u64) * dec!(10_000_000_000);
                mk_bar(
                    base + Duration::days(i),
                    dec!(34_000),
                    dec!(34_300),
                    dec!(33_700),
                    val,
                )
            })
            .collect();
        let decision_date = base + Duration::days(11);
        let recorded_at = test_recorded_at();
        let d = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &bars,
            decision_date,
            false,
            recorded_at,
        );
        let p = &d.profile;
        let m = &d.derived;
        m.validate().unwrap();

        // Spec comes from versioned config (tick tiers + hash), not code constants.
        assert_eq!(p.profile_version, "idx-profile-v0.1");
        assert_eq!(p.profile_sha256, aiges_domain::config_sha256(PROFILE_TOML));
        assert_eq!(p.lot_size, dec!(100));
        assert_eq!(p.currency, "IDR");
        assert_eq!(p.tick_size_for(dec!(34_500)), dec!(25));
        assert_eq!(p.source, aiges_domain::MARKET_PROFILE_IDX_EQUITY_SOURCE);

        // Derived values equal the legacy formulas exactly on the same window.
        let expected_avg = (120_000_000_000u64..=210_000_000_000u64)
            .step_by(10_000_000_000)
            .map(Decimal::from)
            .sum::<Decimal>()
            / dec!(10);
        assert_eq!(expected_avg, dec!(165_000_000_000));
        assert_eq!(m.avg_daily_value_idr.value, Some(expected_avg));
        assert_eq!(
            m.atr_pct.value,
            Some(dec!(600) / dec!(34_000)),
            "ATR pct formula must stay identical"
        );
        assert_eq!(
            m.estimated_spread_bps.value,
            Some(dec!(25) / ((dec!(34_025) + dec!(34_000)) / dec!(2)) * dec!(10_000)),
            "spread formula must stay identical"
        );

        // Every derived value carries data window, UTC recorded_at, and formula version.
        let window = DataWindow {
            start_date: base + Duration::days(2),
            end_date: base + Duration::days(11),
            bars_considered: 10,
        };
        for (metric, formula) in [
            (&m.avg_daily_value_idr, AVG_DAILY_VALUE_IDR_FORMULA_VERSION),
            (&m.atr_pct, ATR_PCT_FORMULA_VERSION),
            (
                &m.estimated_spread_bps,
                ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
            ),
        ] {
            assert_eq!(metric.window, window);
            assert_eq!(metric.recorded_at, recorded_at);
            assert_eq!(metric.formula_version, formula);
        }
        assert_eq!(m.listing_id, lid());
        assert_eq!(m.profile_version, p.profile_version);

        // No quotes -> conservative 25 bps fallback, still carrying window + metadata.
        let mut no_quotes = bars.clone();
        for b in &mut no_quotes {
            b.bid = None;
            b.offer = None;
        }
        let fallback = derive_market_profile(
            &test_spec(),
            lid(),
            ticker,
            None,
            &no_quotes,
            decision_date,
            false,
            recorded_at,
        );
        assert_eq!(fallback.derived.estimated_spread_bps.value, Some(dec!(25)));
        assert_eq!(fallback.derived.estimated_spread_bps.window, window);
        assert_eq!(
            fallback.derived.estimated_spread_bps.recorded_at,
            recorded_at
        );
        assert_eq!(
            fallback.derived.estimated_spread_bps.formula_version,
            ESTIMATED_SPREAD_BPS_FORMULA_VERSION
        );
    }
}
