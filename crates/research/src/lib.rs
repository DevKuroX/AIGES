use aiges_domain::{
    DailyBar, DataWindow, Decimal, DerivedMarketMetrics, DerivedMetric, Direction, DomainResult,
    EntryMode, EvidenceItem, IndexBar, Isin, ListingId, MarketContextSnapshot, MarketProfile,
    MarketProfileDerivation, MarketProfileSpec, MarketRegimeState, PointInTime, ResearchCandidate,
    ResearchDecision, ResearchOutput, Symbol, TimestampSet, TopMoverSnapshotItem, VenueSegment,
    ATR_PCT_FORMULA_VERSION, AVG_DAILY_VALUE_IDR_FORMULA_VERSION,
    ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION, ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal_macros::dec;
use sha2::{Digest, Sha256};

pub mod ewmac;
pub mod forecast;
pub mod strategy;
pub mod validator;

pub use ewmac::{
    build_eligible_mid_daily_bars, compute_ewmac_indicators, compute_reversal_id,
    compute_signal_id, compute_timeout_utc, emit_reversal_exit_event, evaluate_ewmac_decision,
    is_trading_day, previous_trading_day, select_quote_from_h1, validate_ewmac_calendar_instrument,
    DerivedDailyBarInput, EligibleMidDailyBar, EwmacDecisionInput, EwmacDecisionStepOutcome,
    EwmacIndicatorSnapshot, ExitEventEmissionOutcome, H1BarInput, EWMAC_ENTRY_ATR_MULT,
    EWMAC_EXPIRY_HOURS, EWMAC_FORECAST_SCALAR, EWMAC_MAX_QUOTE_AGE_SECONDS,
    EWMAC_MIN_EXIT_EVENT_VALIDITY_SECONDS, EWMAC_SIGNAL_FAMILY, EWMAC_SL_ATR_MULT, EWMAC_SOURCE_ID,
    EWMAC_TIMEOUT_TRADING_DAYS, EWMAC_WARMUP_BARS,
};
pub use forecast::{combine_forecasts_and_gates, validate_source_declarations};
pub use strategy::{
    evaluate_strategy, find_strategy, registry, require_strategy, DataRequirement,
    Ewmac1664DailyV1, ExitKind, IdxPullbackLimitV1, ResearchContext, SignalFamily, Strategy,
    StrategySpec,
};
pub use validator::{
    select_best_version_as_of, validate_signal, AcceptedSignalRecord, BestVersionAsOf,
    SignalDataKind, SignalDataUse, SignalValidationDecision, SignalValidationInput,
    SignalValidationOutcome, VersionedRowTiming, VALIDATOR_RULE_MISSING_REASON,
};

pub const ENGINE_VERSION: &str = "aiges-research-v0.2.0";
pub const BASELINE_PATTERN_ID: &str = strategy::IDX_PULLBACK_LIMIT_V1_ID;
pub const BASELINE_PATTERN_VERSION: &str = strategy::IDX_PULLBACK_LIMIT_V1_VERSION;

const MIN_LOOKBACK_BARS: usize = 10;
const MIN_AVG_DAILY_VALUE_IDR: Decimal = dec!(5_000_000_000); // 5B IDR/day liquid filter

/// The one point-in-time rule for every bar reader in this crate (ARCHITECTURE Bab 7.5):
/// records known to be unavailable or invalid at `decision_time` are never used. Records whose
/// availability is unknown stay usable; the caller must label them as unverified.
fn usable_at(timestamps: &TimestampSet, decision_time: DateTime<Utc>) -> bool {
    match timestamps.point_in_time(decision_time) {
        PointInTime::Available | PointInTime::AvailabilityUnverified => true,
        PointInTime::NotYetAvailable | PointInTime::OutsideValidity => false,
    }
}

/// Builds the shared P0 market context strictly from bars with `trade_date <= decision_date`
/// that are usable at `decision_time` (zero look-ahead): IHSG regime + derived Top Mover snapshot (`context_only = true`).
pub fn build_market_context(
    decision_date: NaiveDate,
    decision_time: DateTime<Utc>,
    ihsg_bars: &[IndexBar],
    day_equity_bars: &[DailyBar],
) -> MarketContextSnapshot {
    let mut hist: Vec<&IndexBar> = ihsg_bars
        .iter()
        .filter(|b| b.trade_date <= decision_date && usable_at(&b.timestamps, decision_time))
        .collect();
    hist.sort_by_key(|b| b.trade_date);
    let unverified_index_bars = hist
        .iter()
        .filter(|b| b.timestamps.available_at.is_none())
        .count();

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
                && usable_at(&b.timestamps, decision_time)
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
        context_note: format!(
            "IHSG from BEI IX; Top Mover derived from owned bars (context_only=true, never triggers entry). availability_unverified_index_bars={unverified_index_bars}"
        ),
    }
}

/// Derives an effective-dated Market Profile **specification** (from versioned
/// config) plus observed/derived metrics strictly from historical bars `<= decision_date`
/// that are usable at `decision_time` (`recorded_at` is only a label, never a filter).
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
    decision_time: DateTime<Utc>,
    has_unverified_corporate_action: bool,
    recorded_at: DateTime<Utc>,
) -> MarketProfileDerivation {
    let mut hist: Vec<&DailyBar> = bars
        .iter()
        .filter(|b| {
            b.trade_date <= decision_date
                && usable_at(&b.timestamps, decision_time)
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

    // Missing turnover is unknown liquidity: one gap in the window makes the average unknown.
    let avg_daily_value_idr = window
        .iter()
        .map(|b| b.value)
        .collect::<Option<Vec<Decimal>>>()
        .filter(|vals| !vals.is_empty())
        .map(|vals| vals.iter().sum::<Decimal>() / Decimal::from(vals.len() as u32));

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
    // Without any quote the 25 bps is an assumption and is labelled as one, not as observed.
    let (estimated_spread_bps, spread_formula) = if spreads.is_empty() {
        (dec!(25), ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION)
    } else {
        (
            spreads.iter().sum::<Decimal>() / Decimal::from(spreads.len() as u32),
            ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
        )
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
            formula_version: spread_formula.to_string(),
        },
    };
    MarketProfileDerivation { profile, derived }
}

/// Evaluates the 5-layer Research Engine for the registered `IDX_PULLBACK_LIMIT_V1`
/// strategy strictly on `decision_date` close. Callers reach this through the
/// compile-time [`strategy`] registry, not directly.
/// - Anti-lookahead: ignores any bar with `trade_date > decision_date`.
/// - Emits `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, or `ABSTAIN_INSUFFICIENT_DATA`.
/// - Never mixes Risk/Event rejection into `ResearchDecision` and never fabricates synthetic candidate params.
///
/// G-11 structural take-profit definition (deliberate behaviour change, `FR-RISK-15`):
/// TP = the highest high of the **prior** bars in the 10-bar active structure window
/// (the 9 active bars strictly before `decision_date`, i.e., the most recent
/// established swing high before today), rounded down to the instrument tick. It
/// must be strictly above `entry_price`; if there is no valid structural TP the
/// setup returns `ABSTAIN_NO_SETUP` (never a silent fallback to a fixed R multiple).
pub(crate) fn evaluate_idx_pullback(ctx: &ResearchContext<'_>) -> DomainResult<ResearchOutput> {
    let ticker = ctx.ticker;
    let isin = ctx.isin.cloned();
    let board = ctx.board.clone();
    let bars_all = ctx.bars_all;
    let decision_date = ctx.decision_date;
    let profile = ctx.profile;
    let derived = ctx.derived;
    let context = ctx.market_context;
    let signal_id = deterministic_signal_id(&profile.listing_id, decision_date);

    // Anti-lookahead: trade date <= decision date, and point-in-time at `decision_time`
    // (ARCHITECTURE Bab 7.5). Records known to be unavailable are dropped; records whose
    // availability is unknown are kept but reported as opposing evidence, never as verified.
    let decision_time = context.decision_time;
    let mut hist: Vec<&DailyBar> = bars_all
        .iter()
        .filter(|b| b.trade_date <= decision_date && usable_at(&b.timestamps, decision_time))
        .collect();
    hist.sort_by_key(|b| b.trade_date);
    let unverified = hist
        .iter()
        .filter(|b| b.timestamps.available_at.is_none())
        .count();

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

    // Two bars for one trade date: which revision is right is unknown, so neither is chosen.
    if hist.windows(2).any(|w| w[0].trade_date == w[1].trade_date) {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "more than one bar for the same trade_date",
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

    let Some(avg_val) = derived.avg_daily_value_idr.value else {
        return Ok(abstain_output(
            signal_id,
            ticker.clone(),
            isin,
            board,
            decision_date,
            profile,
            context,
            ResearchDecision::AbstainInsufficientData,
            "traded value missing in the liquidity window",
            supporting,
            opposing,
        ));
    };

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

    // G-11 structural take-profit: prior swing high in the 10-bar structure window.
    // The decision bar itself is excluded so today's unconfirmed high cannot be the
    // target. If no prior swing high above entry exists, abstain (no fixed-R fallback).
    let prior_structure = &window[..window.len().saturating_sub(1)];
    let structural_swing_high = prior_structure
        .iter()
        .filter_map(|b| b.high)
        .fold(Decimal::MIN, Decimal::max);
    if structural_swing_high <= entry_price || structural_swing_high <= Decimal::ZERO {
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
                "no valid structural take-profit: prior 9-bar swing high ({}) is not above entry {}",
                structural_swing_high.round_dp(0),
                entry_price.round_dp(0)
            ),
            supporting,
            opposing,
        ));
    }
    let take_profit_gross = profile.round_down_to_tick(structural_swing_high)?;
    if take_profit_gross <= entry_price {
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
                "no valid structural take-profit: tick-rounded prior swing high ({}) is not above entry {}",
                take_profit_gross.round_dp(0),
                entry_price.round_dp(0)
            ),
            supporting,
            opposing,
        ));
    }
    supporting.push(EvidenceItem {
        layer: "market_structure".to_string(),
        summary: "structural take-profit from prior 9-bar swing high (G-11)".to_string(),
        observed_value: format!(
            "prior_swing_high={}, tp_gross={}",
            structural_swing_high.round_dp(0),
            take_profit_gross.round_dp(0)
        ),
    });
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

    #[allow(clippy::too_many_arguments)]
    fn eval_registered(
        ticker: &Symbol,
        isin: Option<&Isin>,
        board: &VenueSegment,
        bars: &[DailyBar],
        decision_date: NaiveDate,
        profile: &MarketProfile,
        derived: &DerivedMarketMetrics,
        market_context: &MarketContextSnapshot,
    ) -> DomainResult<ResearchOutput> {
        evaluate_strategy(
            BASELINE_PATTERN_ID,
            &ResearchContext {
                ticker,
                isin,
                board,
                bars_all: bars,
                decision_date,
                profile,
                derived,
                market_context,
            },
        )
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
            test_recorded_at(),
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

        let out = eval_registered(
            &ticker,
            profile.isin.as_ref(),
            &mb(),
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
            test_recorded_at(),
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
            eval_registered(&ticker, None, &mb(), &bars, d, &profile, &derived, &ctx).unwrap();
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
            decision_time,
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
        let out = eval_registered(
            &Symbol::new("BBCA").unwrap(),
            None,
            &mb(),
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
            test_recorded_at(),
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
        let out = eval_registered(
            &Symbol::new("BBCA").unwrap(),
            None,
            &mb(),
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
                test_recorded_at(),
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
            let out = eval_registered(
                &ticker,
                None,
                &mb(),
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
                test_recorded_at(),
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

            let out = eval_registered(
                &ticker,
                None,
                &mb(),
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
            test_recorded_at(),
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
                test_recorded_at(),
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
            recorded_at,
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
            recorded_at,
            false,
            recorded_at,
        );
        assert_eq!(fallback.derived.estimated_spread_bps.value, Some(dec!(25)));
        assert_eq!(fallback.derived.estimated_spread_bps.window, window);
        fallback.derived.validate().unwrap();
        assert_eq!(
            fallback.derived.estimated_spread_bps.recorded_at,
            recorded_at
        );
        assert_eq!(
            fallback.derived.estimated_spread_bps.formula_version,
            aiges_domain::ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION
        );
    }

    #[test]
    fn registry_exposes_pullback_strategy_spec_and_rejects_unknown_ids() {
        assert_eq!(registry().len(), 2);
        let ewmac = require_strategy("ewmac-16-64").unwrap();
        assert_eq!(ewmac.spec().version, "v1");
        assert_eq!(ewmac.spec().exit_kind, ExitKind::SignalReversal);
        assert_eq!(ewmac.spec().signal_family, SignalFamily::TrendFollowing);
        let strategy = require_strategy(BASELINE_PATTERN_ID).unwrap();
        let spec = strategy.spec();
        assert_eq!(spec.id, "IDX_PULLBACK_LIMIT_V1");
        assert_eq!(spec.version, "1.1.0");
        assert_eq!(spec.exit_kind, ExitKind::TpSl);
        assert_eq!(spec.exit_kind.as_str(), "tp_sl");
        assert_eq!(spec.signal_family, SignalFamily::PricePullback);
        assert_eq!(spec.signal_family.as_str(), "price_pullback");
        assert_eq!(spec.data_requirement, DataRequirement::Bar);
        assert_eq!(spec.data_requirement.as_str(), "bar");
        assert!(find_strategy("IDX_PULLBACK_LIMIT_V1").is_some());
        assert!(find_strategy("DOES_NOT_EXIST").is_none());
        let err = match require_strategy("DOES_NOT_EXIST") {
            Ok(_) => panic!("unknown strategy id must fail closed"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("unknown strategy id"));

        // Evaluation through the registry records the registry spec's id/version.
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
            dec!(35_000),
        ];
        let bars: Vec<DailyBar> = closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                mk_bar(
                    base + Duration::days(i as i64),
                    c,
                    c + dec!(300),
                    c - dec!(300),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        let decision_date = base + Duration::days(9);
        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &bars,
            decision_date,
            test_recorded_at(),
            false,
            test_recorded_at(),
        );
        let out = eval_registered(
            &ticker,
            None,
            &mb(),
            &bars,
            decision_date,
            &derivation.profile,
            &derivation.derived,
            &sample_ctx(decision_date),
        )
        .unwrap();
        assert_eq!(out.pattern_id, spec.id);
        assert_eq!(out.pattern_version, spec.version);
    }

    #[test]
    fn g11_take_profit_is_prior_swing_high_not_fixed_2r() {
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
            dec!(35_000),
        ];
        let bars: Vec<DailyBar> = closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                mk_bar(
                    base + Duration::days(i as i64),
                    c,
                    c + dec!(300),
                    c - dec!(300),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        let decision_date = base + Duration::days(9);
        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &bars,
            decision_date,
            test_recorded_at(),
            false,
            test_recorded_at(),
        );
        let out = eval_registered(
            &ticker,
            None,
            &mb(),
            &bars,
            decision_date,
            &derivation.profile,
            &derivation.derived,
            &sample_ctx(decision_date),
        )
        .unwrap();
        assert_eq!(out.research_decision, ResearchDecision::SignalCandidate);
        let cand = out.candidate.expect("candidate must be populated");
        // Entry = 35,000 (pullback 3.58% >= 3.5% => immediate at close).
        // SL = min(5-bar swing low 34,700, entry - 1.2*ATR 34,280) tick-rounded
        // down to 25 => 34,275.
        assert_eq!(cand.entry_price, dec!(35_000));
        assert_eq!(cand.stop_loss, dec!(34_275));
        // Prior 9-bar swing high = 36,000 + 300 = 36,300 (tick 25).
        // Old fixed-2R target would be 35,000 + 2*(725) = 36,450.
        assert_eq!(cand.take_profit_gross, dec!(36_300));
        let fixed_2r = cand.entry_price + dec!(2) * (cand.entry_price - cand.stop_loss);
        assert_eq!(fixed_2r, dec!(36_450));
        assert_ne!(cand.take_profit_gross, fixed_2r);
        assert!(
            out.supporting_evidence
                .iter()
                .any(|e| e.layer == "market_structure"
                    && e.summary.contains("structural take-profit"))
        );
    }

    #[test]
    fn g11_missing_structural_tp_abstains_no_setup_without_2r_fallback() {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let mut bars: Vec<DailyBar> = (0..9)
            .map(|i| {
                mk_bar(
                    base + Duration::days(i),
                    dec!(33_800),
                    dec!(33_900),
                    dec!(33_700),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        let decision_date = base + Duration::days(9);
        // Today's high sets the 10-bar swing high (pullback 1.71% is a valid setup),
        // but every prior bar high (33,900) is below the 34,220 entry => no valid
        // structural TP, so the strategy must abstain instead of falling back to 2R.
        bars.push(mk_bar(
            decision_date,
            dec!(34_400),
            dec!(35_000),
            dec!(34_300),
            dec!(200_000_000_000),
        ));
        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            &bars,
            decision_date,
            test_recorded_at(),
            false,
            test_recorded_at(),
        );
        let out = eval_registered(
            &ticker,
            None,
            &mb(),
            &bars,
            decision_date,
            &derivation.profile,
            &derivation.derived,
            &sample_ctx(decision_date),
        )
        .unwrap();
        assert_eq!(
            out.research_decision,
            ResearchDecision::AbstainNoSetup,
            "{:?}",
            out.abstain_reason
        );
        assert!(out.candidate.is_none());
        assert!(out
            .abstain_reason
            .as_deref()
            .unwrap_or("")
            .contains("no valid structural take-profit"));
    }

    fn eval_bars(bars: &[DailyBar], decision_date: NaiveDate) -> ResearchOutput {
        let ticker = Symbol::new("BBCA").unwrap();
        let derivation = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            bars,
            decision_date,
            test_recorded_at(),
            false,
            test_recorded_at(),
        );
        eval_registered(
            &ticker,
            None,
            &mb(),
            bars,
            decision_date,
            &derivation.profile,
            &derivation.derived,
            &sample_ctx(decision_date),
        )
        .unwrap()
    }

    #[test]
    fn g11_structural_tp_is_rounded_down_to_tick_never_up() {
        // Same series as g11_take_profit_is_prior_swing_high_not_fixed_2r, but the prior
        // swing high is 36,310 (not on the 25 tick grid). TP must be 36,300 (down),
        // never 36,325 (up): rounding up would promise a target the market never printed.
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
            dec!(35_000),
        ];
        let mut bars: Vec<DailyBar> = closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                mk_bar(
                    base + Duration::days(i as i64),
                    c,
                    c + dec!(300),
                    c - dec!(300),
                    dec!(200_000_000_000),
                )
            })
            .collect();
        bars[7].high = Some(dec!(36_310));
        let out = eval_bars(&bars, base + Duration::days(9));
        assert_eq!(
            out.research_decision,
            ResearchDecision::SignalCandidate,
            "{:?}",
            out.abstain_reason
        );
        let cand = out.candidate.expect("candidate must be populated");
        assert_eq!(cand.take_profit_gross, dec!(36_300));
    }

    #[test]
    fn g11_tick_rounded_tp_not_above_entry_abstains() {
        // Prior swing high sits strictly above entry but inside the same tick step, so
        // after rounding down to the tick it is no longer above entry => abstain.
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        let decision_date = base + Duration::days(9);
        let mk = |prior_high: Decimal| {
            let mut bars: Vec<DailyBar> = (0..9)
                .map(|i| {
                    mk_bar(
                        base + Duration::days(i),
                        dec!(33_800),
                        dec!(33_900),
                        dec!(33_700),
                        dec!(200_000_000_000),
                    )
                })
                .collect();
            bars[4].high = Some(prior_high);
            bars.push(mk_bar(
                decision_date,
                dec!(34_400),
                dec!(35_000),
                dec!(34_300),
                dec!(200_000_000_000),
            ));
            bars
        };
        // Entry is 34,225 (tick 25). Prior high 34,240 > entry, but rounds down to 34,225.
        let inside = eval_bars(&mk(dec!(34_240)), decision_date);
        assert_eq!(inside.research_decision, ResearchDecision::AbstainNoSetup);
        assert!(inside.candidate.is_none());
        assert!(inside
            .abstain_reason
            .as_deref()
            .unwrap_or("")
            .contains("tick-rounded prior swing high (34225) is not above entry 34225"));
        // Control: one full tick above entry is a valid structural TP.
        let above = eval_bars(&mk(dec!(34_250)), decision_date);
        assert_eq!(above.research_decision, ResearchDecision::SignalCandidate);
        assert_eq!(above.candidate.unwrap().take_profit_gross, dec!(34_250));
    }

    /// 11 daily bars ending on 2021-01-14 that form a valid 2.78%..3.6% pullback setup.
    fn pullback_series(value: Option<Decimal>) -> Vec<DailyBar> {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        [
            33_000, 33_000, 33_200, 33_500, 34_000, 34_500, 35_000, 35_500, 36_000, 35_600, 35_000,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let c = Decimal::from(c);
            let mut b = mk_bar(
                base + Duration::days(i as i64),
                c,
                c + dec!(300),
                c - dec!(300),
                dec!(0),
            );
            b.value = value;
            b
        })
        .collect()
    }

    fn eval_at(
        bars: &[DailyBar],
        ihsg: &[IndexBar],
        decision_time: DateTime<Utc>,
    ) -> (ResearchOutput, DerivedMarketMetrics) {
        let decision_date = NaiveDate::from_ymd_opt(2021, 1, 14).unwrap();
        let ticker = Symbol::new("BBCA").unwrap();
        let d = derive_market_profile(
            &test_spec(),
            lid(),
            ticker.clone(),
            None,
            bars,
            decision_date,
            decision_time,
            false,
            decision_time,
        );
        let ctx = build_market_context(decision_date, decision_time, ihsg, bars);
        let out = eval_registered(
            &ticker,
            None,
            &mb(),
            bars,
            decision_date,
            &d.profile,
            &d.derived,
            &ctx,
        )
        .unwrap();
        (out, d.derived)
    }

    fn decision_instant() -> DateTime<Utc> {
        aiges_domain::utc_from_text("2021-01-14T10:00:00Z").unwrap()
    }

    fn index_bars(closes: &[Decimal]) -> Vec<IndexBar> {
        let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        closes
            .iter()
            .enumerate()
            .map(|(i, close)| IndexBar {
                listing_id: ListingId::new("bei:IDX:COMPOSITE").unwrap(),
                index_name: "Composite Index".to_string(),
                trade_date: base + Duration::days(i as i64),
                prev_close: None,
                open: None,
                high: None,
                low: None,
                close: *close,
                change: None,
                constituent_count: None,
                volume: None,
                value: None,
                frequency: None,
                market_cap: None,
                source_product: "test".to_string(),
                source_file: "test.txt".to_string(),
                timestamps: TimestampSet::received(decision_instant()),
            })
            .collect()
    }

    /// AUD-P0-RESEARCH-01: a bar published after `decision_time` must not feed the liquidity
    /// metric that decides the setup.
    #[test]
    fn derived_metrics_ignore_bars_not_yet_available_at_decision_time() {
        let t = decision_instant();
        let mut bars = pullback_series(Some(dec!(1_000_000_000)));
        for b in &mut bars {
            b.timestamps.available_at = Some(t);
        }
        // Bar of day 1 carries a huge value but is only published one second later.
        bars[1].value = Some(dec!(900_000_000_000));
        bars[1].timestamps.available_at = Some(t + Duration::seconds(1));
        let (out, derived) = eval_at(&bars, &[], t);
        assert_eq!(
            derived.avg_daily_value_idr.value,
            Some(dec!(1_000_000_000)),
            "look-ahead bar entered avg_daily_value_idr"
        );
        assert_eq!(out.research_decision, ResearchDecision::AbstainNoSetup);
        // One second later the same bar is available and counts again.
        let (_, later) = eval_at(&bars, &[], t + Duration::seconds(1));
        assert_eq!(later.avg_daily_value_idr.value, Some(dec!(90_900_000_000)));
        // Outside its validity window a bar is not usable either.
        bars[1].timestamps.available_at = Some(t);
        bars[1].timestamps.valid_to = Some(t - Duration::seconds(1));
        assert_eq!(
            eval_at(&bars, &[], t).1.avg_daily_value_idr.value,
            Some(dec!(1_000_000_000))
        );
    }

    /// AUD-P0-RESEARCH-01: bars whose availability is unverified stay usable and labelled.
    #[test]
    fn unverified_availability_bars_stay_usable_and_labelled() {
        let bars = pullback_series(Some(dec!(50_000_000_000)));
        let (out, derived) = eval_at(&bars, &[], decision_instant());
        assert_eq!(derived.avg_daily_value_idr.window.bars_considered, 10);
        assert_eq!(out.research_decision, ResearchDecision::SignalCandidate);
        assert!(out
            .opposing_evidence
            .iter()
            .any(|e| e.observed_value == "availability_unverified_bars=11"));
    }

    /// AUD-P0-RESEARCH-01: index regime and Top Mover snapshot are point-in-time too, and an
    /// index bar dated after `decision_date` is never used.
    #[test]
    fn market_context_ignores_future_or_not_yet_available_bars() {
        let t = decision_instant();
        let decision_date = NaiveDate::from_ymd_opt(2021, 1, 14).unwrap();
        let mut closes = vec![dec!(6000); 10];
        closes.push(dec!(9000)); // decision-day index bar
        let mut ihsg = index_bars(&closes);
        ihsg[10].timestamps.available_at = Some(t + Duration::seconds(1));
        let mut movers = pullback_series(Some(dec!(50_000_000_000)));
        movers[10].timestamps.available_at = Some(t + Duration::seconds(1));

        let ctx = build_market_context(decision_date, t, &ihsg, &movers);
        assert_eq!(ctx.ihsg_close, Some(dec!(6000)));
        assert_eq!(ctx.ihsg_regime, MarketRegimeState::Ranging);
        assert!(ctx.top_movers_derived.is_empty());

        let ctx = build_market_context(decision_date, t + Duration::seconds(1), &ihsg, &movers);
        assert_eq!(ctx.ihsg_close, Some(dec!(9000)));
        assert_eq!(ctx.top_movers_derived.len(), 1);
        // Index bars without a verified `available_at` are used but counted in the note.
        assert!(ctx
            .context_note
            .ends_with("availability_unverified_index_bars=10"));

        // Unverified availability, but dated tomorrow: still look-ahead.
        let yesterday = decision_date - Duration::days(1);
        let ctx = build_market_context(yesterday, t, &index_bars(&closes), &[]);
        assert_eq!(ctx.ihsg_close, Some(dec!(6000)));
        assert_eq!(ctx.ihsg_regime, MarketRegimeState::Ranging);
    }

    /// AUD-P0-RESEARCH-08: missing turnover is unknown liquidity, never averaged away.
    #[test]
    fn missing_turnover_is_insufficient_data_not_liquidity() {
        let mut bars = pullback_series(Some(dec!(50_000_000_000)));
        bars[5].value = None;
        let (out, derived) = eval_at(&bars, &[], decision_instant());
        assert_eq!(derived.avg_daily_value_idr.value, None);
        assert_eq!(
            out.research_decision,
            ResearchDecision::AbstainInsufficientData
        );
        assert!(out.candidate.is_none());
    }

    /// AUD-P0-RESEARCH-22: two bars for one trade date are ambiguous; the result must not
    /// depend on which one happens to come last.
    #[test]
    fn duplicate_trade_date_abstains_regardless_of_input_order() {
        let mut bars = pullback_series(Some(dec!(50_000_000_000)));
        let mut revision = bars[10].clone();
        revision.close = dec!(35_500);
        bars.push(revision);
        let mut reversed = bars.clone();
        reversed.reverse();
        for input in [bars, reversed] {
            let (out, _) = eval_at(&input, &[], decision_instant());
            assert_eq!(
                out.research_decision,
                ResearchDecision::AbstainInsufficientData
            );
            assert_eq!(
                out.abstain_reason.as_deref(),
                Some("more than one bar for the same trade_date")
            );
        }
    }

    /// Setup conditions of IDX_PULLBACK_LIMIT_V1 that no test covered (mutations M14-M16).
    #[test]
    fn setup_requires_liquidity_pullback_band_and_no_severe_headwind() {
        let t = decision_instant();
        let ok = pullback_series(Some(dec!(5_000_000_000)));
        assert_eq!(
            eval_at(&ok, &[], t).0.research_decision,
            ResearchDecision::SignalCandidate
        );
        let thin = pullback_series(Some(dec!(4_999_999_999)));
        assert_eq!(
            eval_at(&thin, &[], t).0.research_decision,
            ResearchDecision::AbstainNoSetup
        );
        // Prior swing high far above the close: pullback above 8%.
        let mut deep = ok.clone();
        deep[8].high = Some(dec!(38_100));
        assert_eq!(
            eval_at(&deep, &[], t).0.research_decision,
            ResearchDecision::AbstainNoSetup
        );
        // Index 5% below its earlier level is more than 3% below the 10-day SMA.
        let mut closes = vec![dec!(6000); 10];
        closes.push(dec!(5700));
        assert_eq!(
            eval_at(&ok, &index_bars(&closes), t).0.research_decision,
            ResearchDecision::AbstainNoSetup
        );
    }
}
