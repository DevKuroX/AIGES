use super::*;
use crate::portfolio::{
    evaluate_portfolio_risk, CostModels, DailyStopState, PortfolioProposal, PortfolioRiskRequest,
};
use aiges_domain::config::{
    load_tier1_master_rules_v2_from_str, GapProfileInstrumentV2, GapQuantiles,
    GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION, GAP_PROFILE_STATUS_CALIBRATED_OD22,
};
use aiges_domain::RiskDecision;
use aiges_domain::{
    load_cost_model_from_str, utc_from_text, Availability, CostModel, Direction, EventDecision,
    ExitKind, FxRateQuote, MarketClass, VenueCalendar, VenueCalendarDay, VenueCalendarSession,
    VenueId,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal_macros::dec;

const RULES_V2_TOML: &str =
    include_str!("../../../../config/master_rules.tier1_exploratory_v0_2.toml");
const FX_COST_TOML: &str = include_str!("../../../../config/cost_model.fx_exploratory_v0_1.toml");

fn rules() -> Tier1MasterRulesV2 {
    load_tier1_master_rules_v2_from_str(RULES_V2_TOML).expect("v0.2 rules must load")
}

fn relaxed_rules() -> Tier1MasterRulesV2 {
    let mut r = rules();
    r.max_trade_risk_pct = dec!(100);
    r.max_margin_utilization_pct = dec!(100);
    r.min_net_rr = dec!(0.01);
    r.max_effective_leverage = dec!(10000);
    r.stressed_budget_multiplier_m = dec!(1000);
    r.max_gross_exposure_pct = dec!(10000);
    r.max_instrument_exposure_pct = dec!(10000);
    r.max_currency_exposure_pct = dec!(10000);
    r.max_asset_class_exposure_pct = dec!(10000);
    r.soft_daily_loss_pct = dec!(0.99);
    r.hard_daily_loss_pct = dec!(0.99);
    r.portfolio_stress_budget_pct = dec!(10000);
    r.max_cluster_exposure_pct = dec!(10000);
    r
}

fn cost_model() -> CostModel {
    load_cost_model_from_str(FX_COST_TOML).expect("fx cost model must load")
}

fn decision_time() -> DateTime<Utc> {
    utc_from_text("2026-12-20T12:00:00Z").unwrap()
}

fn trading_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
}

fn q(p99: Decimal, point_digits: u32) -> GapQuantiles {
    GapQuantiles {
        observations: 500,
        p50_price: (p99 / dec!(4)).round_dp(point_digits),
        p95_price: (p99 * dec!(2) / dec!(3)).round_dp(point_digits),
        p99_price: p99,
        max_price: p99 * dec!(2),
    }
}

fn inst(name: &str, intra: Option<Decimal>, cross: Option<Decimal>) -> GapProfileInstrumentV2 {
    let point_digits = if name.ends_with("JPY") { 3 } else { 5 };
    GapProfileInstrumentV2 {
        canonical_instrument: name.to_string(),
        point_digits,
        bars_used: 1_000,
        data_period_start: utc_from_text("2019-03-25T09:00:00Z").unwrap(),
        data_period_end: utc_from_text("2026-11-30T21:00:00Z").unwrap(),
        intra_session: intra.map(|v| q(v, point_digits)),
        cross_close: cross.map(|v| q(v, point_digits)),
    }
}

fn profile_with(status: &str, instruments: Vec<GapProfileInstrumentV2>) -> GapProfileConfigV2 {
    GapProfileConfigV2 {
        version: GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION.to_string(),
        sha256: "b".repeat(64),
        status: status.to_string(),
        source: "test_fixture".to_string(),
        data_version: "test-h1-v1".to_string(),
        quantile: dec!(0.99),
        min_observations: 100,
        methodology: "synthetic_test_fixture".to_string(),
        data_cutoff: utc_from_text("2026-12-01T00:00:00Z").unwrap(),
        valid_from: utc_from_text("2026-12-01T00:00:00Z").unwrap(),
        valid_to: utc_from_text("2027-12-01T00:00:00Z").unwrap(),
        recorded_at: utc_from_text("2026-12-01T00:00:00Z").unwrap(),
        instruments,
    }
}

fn default_profile() -> GapProfileConfigV2 {
    profile_with(
        GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![
            inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))),
            inst("GBPUSD", Some(dec!(0.0030)), Some(dec!(0.0030))),
            inst("AUDUSD", Some(dec!(0.0025)), Some(dec!(0.0025))),
            inst("USDJPY", Some(dec!(0.20)), Some(dec!(0.20))),
            inst("USDCHF", Some(dec!(0.0020)), Some(dec!(0.0020))),
        ],
    )
}

fn profile_with_gaps(gaps: &[(&str, Decimal)]) -> GapProfileConfigV2 {
    profile_with(
        GAP_PROFILE_STATUS_CALIBRATED_OD22,
        gaps.iter()
            .map(|(name, gap)| inst(name, Some(*gap), Some(*gap)))
            .collect(),
    )
}

fn fx_spec(name: &str, base: &str, quote: &str) -> InstrumentRiskSpec {
    InstrumentRiskSpec {
        canonical_instrument: name.to_string(),
        asset_class: MarketClass::Forex,
        base_currency: Some(base.to_string()),
        quote_currency: quote.to_string(),
        contract_size: dec!(100_000),
        tick_size: if quote == "JPY" {
            dec!(0.001)
        } else {
            dec!(0.00001)
        },
        lot_min: dec!(0.01),
        lot_step: dec!(0.01),
        margin_requirement_rate: dec!(0.01),
    }
}

fn eurusd_spec() -> InstrumentRiskSpec {
    fx_spec("EURUSD", "EUR", "USD")
}

fn spec_for(instrument: &str) -> InstrumentRiskSpec {
    match instrument {
        "EURUSD" => fx_spec("EURUSD", "EUR", "USD"),
        "GBPUSD" => fx_spec("GBPUSD", "GBP", "USD"),
        "AUDUSD" => fx_spec("AUDUSD", "AUD", "USD"),
        "USDJPY" => fx_spec("USDJPY", "USD", "JPY"),
        "USDCHF" => fx_spec("USDCHF", "USD", "CHF"),
        other => panic!("unknown instrument {other}"),
    }
}

fn fx_rates() -> Vec<FxRateQuote> {
    vec![
        FxRateQuote {
            base_currency: "JPY".to_string(),
            quote_currency: "USD".to_string(),
            rate: dec!(0.0067),
            as_of_utc: decision_time(),
            max_age_seconds: 3_600,
            source: "test_fx".to_string(),
        },
        FxRateQuote {
            base_currency: "CHF".to_string(),
            quote_currency: "USD".to_string(),
            rate: dec!(1.10),
            as_of_utc: decision_time(),
            max_age_seconds: 3_600,
            source: "test_fx".to_string(),
        },
    ]
}

fn cost_models_for(instruments: &[&str]) -> CostModels {
    let cm = cost_model();
    instruments
        .iter()
        .map(|i| (i.to_string(), cm.clone()))
        .collect()
}

fn quote_for(instrument: &str, bid: Decimal, ask: Decimal) -> ManualQuote {
    ManualQuote {
        canonical_instrument: instrument.to_string(),
        bid,
        ask,
        as_of_utc: decision_time(),
        max_age_seconds: 60,
    }
}

fn usd_account(equity: Decimal) -> ManualAccountState {
    ManualAccountState {
        account_id: "demo-usd-01".to_string(),
        account_currency: "USD".to_string(),
        equity_now: equity,
        equity_day_start: equity,
        margin_used: Decimal::ZERO,
        open_positions: Vec::new(),
        as_of_utc: decision_time(),
        max_age_seconds: 60,
        trading_day: trading_day(),
        daily_stop: DailyStopState::new(trading_day()),
    }
}

#[allow(clippy::too_many_arguments)]
fn position(
    id: &str,
    instrument: &str,
    direction: Direction,
    lots: Decimal,
    entry: Decimal,
    bid: Decimal,
    ask: Decimal,
    sl: Option<Decimal>,
) -> ManualPosition {
    let spec = spec_for(instrument);
    ManualPosition {
        position_id: id.to_string(),
        risk: OpenPositionRisk {
            canonical_instrument: instrument.to_string(),
            asset_class: MarketClass::Forex,
            base_currency: spec.base_currency.clone(),
            quote_currency: spec.quote_currency.clone(),
            direction,
            lot_size: lots,
            contract_size: dec!(100_000),
            entry_price: entry,
            current_bid: bid,
            current_ask: ask,
            quote_as_of_utc: decision_time(),
            quote_max_age_seconds: 60,
            stop_loss: sl,
            max_holding_horizon_seconds: 0,
            venue_id: None,
        },
    }
}

fn market_context(
    spec: InstrumentRiskSpec,
    quote: Option<ManualQuote>,
    rules: Tier1MasterRulesV2,
    profiles: Vec<GapProfileConfigV2>,
    fx: Vec<FxRateQuote>,
    instruments: &[&str],
) -> ManualMarketContext {
    ManualMarketContext {
        instrument_spec: spec,
        quote,
        rules,
        cost_models: cost_models_for(instruments),
        gap_profiles: profiles,
        calendars: Vec::new(),
        fx_rates: fx,
        conditions: OrderConditions::all_healthy(),
        event: EventContext {
            decision: EventDecision::Clear,
            nearest_event: None,
        },
        mode: GapProfileAccessMode::Production,
        max_holding_horizon_seconds: 0,
        venue_id: None,
    }
}

fn eurusd_market(
    rules: Tier1MasterRulesV2,
    profiles: Vec<GapProfileConfigV2>,
) -> ManualMarketContext {
    market_context(
        eurusd_spec(),
        Some(quote_for("EURUSD", dec!(1.0999), dec!(1.1001))),
        rules,
        profiles,
        fx_rates(),
        &["EURUSD"],
    )
}

fn default_eurusd_market() -> ManualMarketContext {
    eurusd_market(rules(), vec![default_profile()])
}

fn open_ticket(
    instrument: &str,
    direction: Direction,
    lots: Decimal,
    entry: Decimal,
    sl: Decimal,
    tp: Option<Decimal>,
) -> ManualOrderTicket {
    ManualOrderTicket {
        kind: ManualOrderKind::Open {
            canonical_instrument: instrument.to_string(),
            direction,
            volume_lots: lots,
            entry_worst: entry,
            stop_loss: sl,
            take_profit: tp,
        },
        decision_time: decision_time(),
    }
}

fn add_ticket(
    position_id: &str,
    instrument: &str,
    direction: Direction,
    lots: Decimal,
    entry: Decimal,
    sl: Decimal,
    tp: Option<Decimal>,
) -> ManualOrderTicket {
    ManualOrderTicket {
        kind: ManualOrderKind::Add {
            position_id: position_id.to_string(),
            canonical_instrument: instrument.to_string(),
            direction,
            volume_lots: lots,
            entry_worst: entry,
            stop_loss: sl,
            take_profit: tp,
        },
        decision_time: decision_time(),
    }
}

fn eurusd_long_ticket(lots: Decimal, sl: Decimal, tp: Option<Decimal>) -> ManualOrderTicket {
    open_ticket("EURUSD", Direction::Long, lots, dec!(1.1001), sl, tp)
}

fn assert_only_warning(
    assessment: &ManualOrderAssessment,
    expected: LimitCode,
    expected_limit: Option<Decimal>,
) -> &ManualOrderWarning {
    assert!(
        assessment.is_allowed(),
        "expected allowed, got rejections {:?}",
        assessment.rejections
    );
    assert_eq!(
        assessment.warnings.len(),
        1,
        "expected only {:?}, got {:?}",
        expected,
        assessment.warnings
    );
    let warning = &assessment.warnings[0];
    assert_eq!(warning.limit, expected);
    assert_eq!(warning.kind, WarningKind::Breached);
    if let Some(limit) = expected_limit {
        assert_eq!(warning.limit_value, Some(limit));
    }
    if expected != LimitCode::EventLockout {
        assert!(
            warning.current_value.is_some(),
            "breach warning must carry current value"
        );
    }
    warning
}

// ---------------------------------------------------------------------------
// PoC: existing formula on the user's lot does not diverge.
// ---------------------------------------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        let span = (hi - lo + 1) as u64;
        lo + ((self.next_u64() >> 11) % span) as i64
    }
}

fn poc_instruments() -> [&'static str; 5] {
    ["EURUSD", "GBPUSD", "AUDUSD", "USDJPY", "USDCHF"]
}

fn poc_price_scale(instrument: &str) -> u32 {
    if instrument == "USDJPY" {
        3
    } else {
        5
    }
}

fn poc_base_price_units(instrument: &str) -> i64 {
    match instrument {
        "EURUSD" => 110_000,
        "GBPUSD" => 127_000,
        "AUDUSD" => 66_000,
        "USDJPY" => 150_000,
        "USDCHF" => 90_000,
        other => panic!("unknown instrument {other}"),
    }
}

fn portfolio_account(account: &ManualAccountState) -> AccountPortfolioSnapshot {
    AccountPortfolioSnapshot {
        account_id: account.account_id.clone(),
        account_currency: account.account_currency.clone(),
        equity_now: account.equity_now,
        equity_day_start: account.equity_day_start,
        margin_used: account.margin_used,
        open_positions: account
            .open_positions
            .iter()
            .map(|p| p.risk.clone())
            .collect(),
        as_of_utc: account.as_of_utc,
        max_age_seconds: account.max_age_seconds,
    }
}

fn binding_limits(out: &crate::portfolio::PortfolioRiskAssessment) -> Vec<LimitCode> {
    let mut binding = Vec::new();
    if out.lot_by_tier1 == out.lot_size {
        if let Some(b) = &out.tier1_baseline {
            if b.lot_by_planned_risk == out.lot_size {
                binding.push(LimitCode::PositionRisk);
            }
            if b.lot_by_stressed_risk == out.lot_size {
                binding.push(LimitCode::StressedRisk);
            }
            if b.lot_by_margin_cap == out.lot_size {
                binding.push(LimitCode::Margin);
            }
            if b.lot_by_effective_leverage == out.lot_size {
                binding.push(LimitCode::Leverage);
            }
            if b.lot_by_exposure_cap == out.lot_size {
                binding.extend([
                    LimitCode::GrossExposure,
                    LimitCode::InstrumentExposure,
                    LimitCode::CurrencyExposure,
                    LimitCode::AssetClassExposure,
                ]);
            }
        }
    }
    if out.lot_by_stressed_per_trade == out.lot_size {
        binding.push(LimitCode::StressedRisk);
    }
    if out.lot_by_aggregate_risk == out.lot_size {
        binding.push(LimitCode::AggregateRisk);
    }
    if out.lot_by_stressed_aggregate == out.lot_size {
        binding.push(LimitCode::AggregateStress);
    }
    if out.lot_by_cluster == out.lot_size {
        binding.push(LimitCode::ClusterExposure);
    }
    binding
}

#[test]
fn poc_existing_formula_on_user_lot_matches_and_lot_plus_step_warns_on_binding_limit() {
    let rules = rules();
    let fx = fx_rates();
    let mut rng = Lcg::new(0x5EED_2105);
    let mut passed = 0usize;
    let mut attempts = 0usize;
    while passed < 200 && attempts < 5_000 {
        attempts += 1;
        let instrument = poc_instruments()[rng.range(0, 4) as usize];
        let scale = poc_price_scale(instrument);
        let spec = spec_for(instrument);
        let direction = if rng.range(0, 1) == 0 {
            Direction::Long
        } else {
            Direction::Short
        };
        let equity = Decimal::from(5_000 + rng.range(0, 450) * 100);
        let mut account = usd_account(equity);
        account.margin_used = Decimal::from(rng.range(0, 10) * 100);

        let base_units = poc_base_price_units(instrument);
        let entry_mid_units = base_units + rng.range(-200, 200);
        let half_spread_units = rng.range(1, 5);
        let bid_units = entry_mid_units - half_spread_units;
        let ask_units = entry_mid_units + half_spread_units;
        let bid = Decimal::new(bid_units, scale);
        let ask = Decimal::new(ask_units, scale);
        let entry_worst = match direction {
            Direction::Long => ask,
            Direction::Short => bid,
        };
        let sl_units = rng.range(200, 800);
        let sl = match direction {
            Direction::Long => entry_worst - Decimal::new(sl_units, scale),
            Direction::Short => entry_worst + Decimal::new(sl_units, scale),
        };
        let tp_mult = rng.range(150, 300);
        let tp_units = sl_units * tp_mult / 100;
        let tp = match direction {
            Direction::Long => entry_worst + Decimal::new(tp_units, scale),
            Direction::Short => entry_worst - Decimal::new(tp_units, scale),
        };
        let position_count = rng.range(0, 2);
        for i in 0..position_count {
            let p_inst = poc_instruments()[rng.range(0, 4) as usize];
            let p_scale = poc_price_scale(p_inst);
            let p_dir = if rng.range(0, 1) == 0 {
                Direction::Long
            } else {
                Direction::Short
            };
            let p_base = poc_base_price_units(p_inst);
            let p_mid = p_base + rng.range(-100, 100);
            let p_half = rng.range(1, 3);
            let p_bid = Decimal::new(p_mid - p_half, p_scale);
            let p_ask = Decimal::new(p_mid + p_half, p_scale);
            let p_sl_dist = Decimal::new(rng.range(200, 800), p_scale);
            let p_sl = match p_dir {
                Direction::Long => p_bid - p_sl_dist,
                Direction::Short => p_ask + p_sl_dist,
            };
            let p_lots = Decimal::new(rng.range(1, 10), 2);
            let p_entry = Decimal::new(p_mid, p_scale);
            account.open_positions.push(position(
                &format!("p{i}"),
                p_inst,
                p_dir,
                p_lots,
                p_entry,
                p_bid,
                p_ask,
                Some(p_sl),
            ));
        }

        let gaps: Vec<GapProfileInstrumentV2> = poc_instruments()
            .iter()
            .map(|name| {
                let s = poc_price_scale(name);
                let gap_units = if *name == "USDJPY" {
                    rng.range(50, 300)
                } else {
                    rng.range(5, 30)
                };
                inst(
                    name,
                    Some(Decimal::new(gap_units, s)),
                    Some(Decimal::new(gap_units, s)),
                )
            })
            .collect();
        let profile = profile_with(GAP_PROFILE_STATUS_CALIBRATED_OD22, gaps);

        let proposal = Tier1Proposal {
            canonical_instrument: instrument.to_string(),
            direction,
            entry_worst,
            stop_loss: sl,
            take_profit: Some(tp),
            exit_kind: ExitKind::TpSl,
            bid: Some(bid),
            ask: Some(ask),
            decision_time: decision_time(),
        };
        let request = PortfolioRiskRequest {
            proposal: PortfolioProposal {
                tier1: proposal.clone(),
                spec: spec.clone(),
                max_holding_horizon_seconds: 0,
                venue_id: None,
            },
            account: portfolio_account(&account),
            trading_day: trading_day(),
            daily_stop: DailyStopState::new(trading_day()),
        };
        let out = match evaluate_portfolio_risk(
            &request,
            &rules,
            &cost_models_for(&poc_instruments()),
            std::slice::from_ref(&profile),
            &[],
            &fx,
            GapProfileAccessMode::Production,
        ) {
            Ok(out) => out,
            Err(_) => continue,
        };
        if !matches!(out.decision, RiskDecision::Allow | RiskDecision::Reduce) {
            continue;
        }

        let market = market_context(
            spec.clone(),
            Some(quote_for(instrument, bid, ask)),
            rules.clone(),
            vec![profile.clone()],
            fx.clone(),
            &poc_instruments(),
        );
        let ticket = open_ticket(
            instrument,
            direction,
            out.lot_size,
            entry_worst,
            sl,
            Some(tp),
        );
        let assessed = assess_manual_order(&ticket, &account, &market);
        assert!(
            assessed.is_allowed(),
            "case {attempts}: manual order rejected {:?}",
            assessed.rejections
        );
        assert!(
            assessed.warnings.is_empty(),
            "case {attempts}: expected empty warnings at lot {}, got {:?}",
            out.lot_size,
            assessed.warnings
        );
        assert_eq!(
            assessed.planned_risk,
            Some(out.planned_risk),
            "case {attempts}"
        );
        assert_eq!(
            assessed.stressed_risk,
            Some(out.stressed_risk),
            "case {attempts}"
        );
        assert_eq!(
            assessed.margin_required,
            Some(out.margin_required),
            "case {attempts}"
        );
        assert_eq!(
            assessed.exposure.as_ref(),
            Some(&out.exposure),
            "case {attempts}"
        );

        let binding = binding_limits(&out);
        assert!(!binding.is_empty(), "case {attempts}: no binding limit");
        let plus_ticket = open_ticket(
            instrument,
            direction,
            out.lot_size + spec.lot_step,
            entry_worst,
            sl,
            Some(tp),
        );
        let plus = assess_manual_order(&plus_ticket, &account, &market);
        assert!(
            !plus.warnings.is_empty(),
            "case {attempts}: lot + one step produced no warning"
        );
        assert!(
            plus.warnings
                .iter()
                .any(|w| w.kind == WarningKind::Breached && binding.contains(&w.limit)),
            "case {attempts}: no warning on binding limits {binding:?}, warnings {:?}",
            plus.warnings
        );
        passed += 1;
    }
    assert!(
        passed >= 200,
        "PoC needs >= 200 passing cases, got {passed} after {attempts} attempts"
    );
    println!("poc_cases_passed={passed} attempts={attempts}");
}

// ---------------------------------------------------------------------------
// Criterion 1: every (a) limit has a case that raises only that warning.
// ---------------------------------------------------------------------------

#[test]
fn criterion1_position_risk_only() {
    let mut r = relaxed_rules();
    r.max_trade_risk_pct = rules().max_trade_risk_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::PositionRisk, Some(dec!(100)));
    assert_eq!(w.current_value, a.planned_risk);
    assert!(w.current_value.unwrap() > dec!(100));
}

#[test]
fn criterion1_aggregate_risk_only() {
    let mut r = relaxed_rules();
    r.max_trade_risk_pct = rules().max_trade_risk_pct;
    r.soft_daily_loss_pct = rules().soft_daily_loss_pct;
    r.hard_daily_loss_pct = rules().hard_daily_loss_pct;
    let market = market_context(
        eurusd_spec(),
        Some(quote_for("EURUSD", dec!(1.0999), dec!(1.1001))),
        r,
        vec![default_profile()],
        fx_rates(),
        &["EURUSD", "GBPUSD"],
    );
    let mut account = usd_account(dec!(10_000));
    account.open_positions.push(position(
        "p1",
        "GBPUSD",
        Direction::Long,
        dec!(3.00),
        dec!(1.2700),
        dec!(1.2680),
        dec!(1.2682),
        Some(dec!(1.2660)),
    ));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::AggregateRisk, Some(dec!(500)));
    assert!(w.current_value.unwrap() > dec!(500));
}

#[test]
fn criterion1_stressed_risk_only() {
    let mut r = relaxed_rules();
    r.max_trade_risk_pct = rules().max_trade_risk_pct;
    r.stressed_budget_multiplier_m = rules().stressed_budget_multiplier_m;
    let market = eurusd_market(r, vec![profile_with_gaps(&[("EURUSD", dec!(0.0100))])]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.16), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::StressedRisk, Some(dec!(200)));
    assert_eq!(w.current_value, a.stressed_risk);
    assert!(w.current_value.unwrap() > dec!(200));
}

#[test]
fn criterion1_aggregate_stress_only() {
    let mut r = relaxed_rules();
    r.max_trade_risk_pct = rules().max_trade_risk_pct;
    r.stressed_budget_multiplier_m = rules().stressed_budget_multiplier_m;
    r.portfolio_stress_budget_pct = rules().portfolio_stress_budget_pct;
    let market = market_context(
        eurusd_spec(),
        Some(quote_for("EURUSD", dec!(1.0999), dec!(1.1001))),
        r,
        vec![default_profile()],
        fx_rates(),
        &["EURUSD", "GBPUSD"],
    );
    let mut account = usd_account(dec!(10_000));
    account.open_positions.push(position(
        "p1",
        "GBPUSD",
        Direction::Long,
        dec!(2.00),
        dec!(1.2700),
        dec!(1.2680),
        dec!(1.2682),
        Some(dec!(1.2660)),
    ));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::AggregateStress, Some(dec!(600)));
    assert!(w.current_value.unwrap() > dec!(600));
}

#[test]
fn criterion1_cluster_exposure_only() {
    let mut r = relaxed_rules();
    r.max_cluster_exposure_pct = rules().max_cluster_exposure_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::ClusterExposure, Some(dec!(40_000)));
    assert_eq!(w.current_value, Some(dec!(55_005)));
}

#[test]
fn criterion1_margin_only() {
    let mut r = relaxed_rules();
    r.max_margin_utilization_pct = rules().max_margin_utilization_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(3.00), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::Margin, Some(dec!(3_000)));
    assert_eq!(w.current_value, Some(dec!(3_300.3)));
}

#[test]
fn criterion1_leverage_only() {
    let mut r = relaxed_rules();
    r.max_effective_leverage = rules().max_effective_leverage;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(1.00), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::Leverage, Some(dec!(10)));
    assert_eq!(w.current_value, Some(dec!(11.001)));
}

#[test]
fn criterion1_gross_exposure_only() {
    let mut r = relaxed_rules();
    r.max_gross_exposure_pct = rules().max_gross_exposure_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(1.00), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::GrossExposure, Some(dec!(100_000)));
    assert_eq!(w.current_value, Some(dec!(110_010)));
}

#[test]
fn criterion1_instrument_exposure_only() {
    let mut r = relaxed_rules();
    r.max_instrument_exposure_pct = rules().max_instrument_exposure_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::InstrumentExposure, Some(dec!(50_000)));
    assert_eq!(w.current_value, Some(dec!(55_005)));
}

#[test]
fn criterion1_currency_exposure_only() {
    let mut r = relaxed_rules();
    r.max_currency_exposure_pct = rules().max_currency_exposure_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.60), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::CurrencyExposure, Some(dec!(60_000)));
    assert_eq!(w.current_value, Some(dec!(66_006)));
}

#[test]
fn criterion1_asset_class_exposure_only() {
    let mut r = relaxed_rules();
    r.max_asset_class_exposure_pct = rules().max_asset_class_exposure_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(1.00), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::AssetClassExposure, Some(dec!(100_000)));
    assert_eq!(w.current_value, Some(dec!(110_010)));
}

#[test]
fn criterion1_net_rr_only() {
    let mut r = relaxed_rules();
    r.min_net_rr = rules().min_net_rr;
    let market = eurusd_market(r, vec![default_profile()]);
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1030))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::NetRr, Some(dec!(1.50)));
    assert_eq!(w.current_value, a.net_rr);
    assert!(w.current_value.unwrap() < dec!(1.50));
}

#[test]
fn criterion1_daily_soft_stop_only() {
    let mut r = relaxed_rules();
    r.soft_daily_loss_pct = rules().soft_daily_loss_pct;
    r.hard_daily_loss_pct = rules().hard_daily_loss_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let mut account = usd_account(dec!(9_690));
    account.equity_day_start = dec!(10_000);
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::DailySoftStop, Some(dec!(300)));
    assert_eq!(w.current_value, Some(dec!(310)));
}

#[test]
fn criterion1_daily_hard_stop_only() {
    let mut r = relaxed_rules();
    r.soft_daily_loss_pct = rules().soft_daily_loss_pct;
    r.hard_daily_loss_pct = rules().hard_daily_loss_pct;
    let market = eurusd_market(r, vec![default_profile()]);
    let mut account = usd_account(dec!(9_900));
    account.equity_day_start = dec!(10_000);
    account.daily_stop.hard_stop_hit = true;
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::DailyHardStop, Some(dec!(500)));
    assert_eq!(w.current_value, Some(dec!(100)));
}

#[test]
fn criterion1_event_lockout_only() {
    let mut market = eurusd_market(relaxed_rules(), vec![default_profile()]);
    market.event.decision = EventDecision::Lockout;
    market.event.nearest_event = Some(NearestEvent {
        label: "FOMC".to_string(),
        at_utc: decision_time() + chrono::Duration::hours(2),
    });
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    let w = assert_only_warning(&a, LimitCode::EventLockout, None);
    assert_eq!(w.current_value, None);
    assert!(a.nearest_event.is_some());
}

// ---------------------------------------------------------------------------
// Criterion 2: limits that cannot be computed are reported as such.
// ---------------------------------------------------------------------------

#[test]
fn criterion2_missing_gap_profile_is_cannot_compute() {
    let market = eurusd_market(relaxed_rules(), Vec::new());
    let account = usd_account(dec!(10_000));
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    assert!(a.is_allowed(), "{:?}", a.rejections);
    let w = a
        .warning(LimitCode::StressedRisk, WarningKind::CannotCompute)
        .expect("stressed risk must be cannot_compute");
    assert!(w.message.contains("tidak bisa dihitung"), "{}", w.message);
    assert_eq!(a.stressed_risk, None);
    assert!(a.planned_risk.is_some());
}

#[test]
fn criterion2_missing_fx_rate_is_margin_unknown_and_cannot_compute() {
    let spec = spec_for("USDJPY");
    let market = market_context(
        spec,
        Some(quote_for("USDJPY", dec!(149.999), dec!(150.001))),
        relaxed_rules(),
        vec![default_profile()],
        Vec::new(),
        &["USDJPY"],
    );
    let account = usd_account(dec!(10_000));
    let ticket = open_ticket(
        "USDJPY",
        Direction::Long,
        dec!(0.10),
        dec!(150.001),
        dec!(149.701),
        Some(dec!(150.901)),
    );
    let a = assess_manual_order(&ticket, &account, &market);
    assert!(!a.is_allowed());
    assert!(
        a.has_rejection(RejectionCode::MarginUnknown),
        "{:?}",
        a.rejections
    );
    let rejection = a
        .rejections
        .iter()
        .find(|r| r.code == RejectionCode::MarginUnknown)
        .unwrap();
    assert!(
        rejection.message.contains("margin tidak diketahui"),
        "{}",
        rejection.message
    );
    for limit in [
        LimitCode::PositionRisk,
        LimitCode::StressedRisk,
        LimitCode::Margin,
        LimitCode::GrossExposure,
        LimitCode::NetRr,
    ] {
        let w = a
            .warning(limit, WarningKind::CannotCompute)
            .unwrap_or_else(|| panic!("missing cannot_compute for {limit:?}"));
        assert!(w.message.contains("tidak bisa dihitung"), "{}", w.message);
    }
    assert_eq!(a.planned_risk, None);
    assert_eq!(a.exposure, None);
}

#[test]
fn criterion2_missing_daily_anchor_is_cannot_compute() {
    let market = eurusd_market(relaxed_rules(), vec![default_profile()]);
    let mut account = usd_account(dec!(10_000));
    account.trading_day = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
    account.daily_stop = DailyStopState::new(account.trading_day);
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &account,
        &market,
    );
    assert!(a.is_allowed(), "{:?}", a.rejections);
    for limit in [LimitCode::DailySoftStop, LimitCode::DailyHardStop] {
        let w = a
            .warning(limit, WarningKind::CannotCompute)
            .unwrap_or_else(|| panic!("missing cannot_compute for {limit:?}"));
        assert!(w.message.contains("tidak bisa dihitung"), "{}", w.message);
    }
}

// ---------------------------------------------------------------------------
// Criterion 3: every (b) condition rejects open and add; unknown also rejects.
// ---------------------------------------------------------------------------

const CONDITION_COUNT: usize = 10;

fn set_condition(conditions: &mut OrderConditions, index: usize, state: ConditionState) {
    match index {
        0 => conditions.kill_switch = state,
        1 => conditions.equity_valid = state,
        2 => conditions.exposure_valid = state,
        3 => conditions.price_fresh = state,
        4 => conditions.provider_healthy = state,
        5 => conditions.provider_connected = state,
        6 => conditions.reconciliation_ok = state,
        7 => conditions.bridge_heartbeat = state,
        8 => conditions.license_allows_entry = state,
        9 => conditions.order_status_known = state,
        other => panic!("unknown condition index {other}"),
    }
}

fn condition_code(index: usize) -> RejectionCode {
    match index {
        0 => RejectionCode::KillSwitch,
        1 => RejectionCode::EquityInvalid,
        2 => RejectionCode::ExposureInvalid,
        3 => RejectionCode::PriceStale,
        4 => RejectionCode::ProviderUnhealthy,
        5 => RejectionCode::ProviderDisconnected,
        6 => RejectionCode::ReconciliationMismatch,
        7 => RejectionCode::BridgeHeartbeatMissing,
        8 => RejectionCode::LicenseStopsEntry,
        9 => RejectionCode::OrderStatusUnknown,
        other => panic!("unknown condition index {other}"),
    }
}

fn account_with_long_position() -> ManualAccountState {
    let mut account = usd_account(dec!(10_000));
    account.open_positions.push(position(
        "p1",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0999),
        dec!(1.1001),
        Some(dec!(1.0950)),
    ));
    account
}

#[test]
fn criterion3_every_condition_rejects_open_and_add_unhealthy_or_unknown() {
    let base_market = default_eurusd_market();
    let account = account_with_long_position();
    for index in 0..CONDITION_COUNT {
        let expected = condition_code(index);
        for state in [ConditionState::Unhealthy, ConditionState::Unknown] {
            let mut market = base_market.clone();
            set_condition(&mut market.conditions, index, state);

            let open = assess_manual_order(
                &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
                &account,
                &market,
            );
            assert!(
                open.has_rejection(expected),
                "open condition {index} {state:?}: expected {:?}, got {:?}",
                expected,
                open.rejections
            );
            assert!(!open.is_allowed());

            let add = assess_manual_order(
                &add_ticket(
                    "p1",
                    "EURUSD",
                    Direction::Long,
                    dec!(0.01),
                    dec!(1.1001),
                    dec!(1.0971),
                    Some(dec!(1.1060)),
                ),
                &account,
                &market,
            );
            assert!(
                add.has_rejection(expected),
                "add condition {index} {state:?}: expected {:?}, got {:?}",
                expected,
                add.rejections
            );
            assert!(!add.is_allowed());
        }
    }
}

#[test]
fn criterion3_invalid_lot_and_insufficient_margin_reject_open_and_add() {
    let market = default_eurusd_market();
    let account = account_with_long_position();
    let bad_lot = dec!(0.015);
    for ticket in [
        open_ticket(
            "EURUSD",
            Direction::Long,
            bad_lot,
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
        add_ticket(
            "p1",
            "EURUSD",
            Direction::Long,
            bad_lot,
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
    ] {
        let a = assess_manual_order(&ticket, &account, &market);
        assert!(
            a.has_rejection(RejectionCode::InvalidParameter),
            "{:?}",
            a.rejections
        );
        assert_eq!(a.planned_risk, None);
    }

    let mut tight = usd_account(dec!(1_000));
    tight.margin_used = dec!(990);
    tight.open_positions.push(position(
        "p1",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0999),
        dec!(1.1001),
        Some(dec!(1.0950)),
    ));
    for ticket in [
        open_ticket(
            "EURUSD",
            Direction::Long,
            dec!(0.50),
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
        add_ticket(
            "p1",
            "EURUSD",
            Direction::Long,
            dec!(0.50),
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
    ] {
        let a = assess_manual_order(&ticket, &tight, &market);
        assert!(
            a.has_rejection(RejectionCode::MarginInsufficient),
            "{:?}",
            a.rejections
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 4: close and tighten remain allowed on all (b) conditions except
// the two technical blockers.
// ---------------------------------------------------------------------------

fn close_full_ticket() -> ManualOrderTicket {
    ManualOrderTicket {
        kind: ManualOrderKind::CloseFull {
            position_id: "p1".to_string(),
        },
        decision_time: decision_time(),
    }
}

fn tighten_ticket() -> ManualOrderTicket {
    ManualOrderTicket {
        kind: ManualOrderKind::ChangeStopLoss {
            position_id: "p1".to_string(),
            new_stop_loss: Some(dec!(1.0990)),
        },
        decision_time: decision_time(),
    }
}

#[test]
fn criterion4_close_and_tighten_allowed_except_technical_blockers() {
    let base_market = default_eurusd_market();
    let account = account_with_long_position();
    for index in 0..CONDITION_COUNT {
        let technical = matches!(index, 5 | 9);
        for state in [ConditionState::Unhealthy, ConditionState::Unknown] {
            let mut market = base_market.clone();
            set_condition(&mut market.conditions, index, state);
            for ticket in [close_full_ticket(), tighten_ticket()] {
                let a = assess_manual_order(&ticket, &account, &market);
                if technical {
                    assert!(
                        !a.is_allowed(),
                        "technical condition {index} {state:?} must block close/tighten"
                    );
                } else {
                    assert!(
                        a.is_allowed(),
                        "condition {index} {state:?} must not block close/tighten: {:?}",
                        a.rejections
                    );
                    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
                }
            }
        }
    }
}

#[test]
fn criterion4_partial_close_validates_volume_and_is_allowed() {
    let market = default_eurusd_market();
    let account = account_with_long_position();
    let ok = ManualOrderTicket {
        kind: ManualOrderKind::ClosePartial {
            position_id: "p1".to_string(),
            volume_lots: dec!(0.05),
        },
        decision_time: decision_time(),
    };
    assert!(assess_manual_order(&ok, &account, &market).is_allowed());
    let too_big = ManualOrderTicket {
        kind: ManualOrderKind::ClosePartial {
            position_id: "p1".to_string(),
            volume_lots: dec!(0.20),
        },
        decision_time: decision_time(),
    };
    assert!(assess_manual_order(&too_big, &account, &market)
        .has_rejection(RejectionCode::InvalidParameter));
    let bad_step = ManualOrderTicket {
        kind: ManualOrderKind::ClosePartial {
            position_id: "p1".to_string(),
            volume_lots: dec!(0.055),
        },
        decision_time: decision_time(),
    };
    assert!(assess_manual_order(&bad_step, &account, &market)
        .has_rejection(RejectionCode::InvalidParameter));
}

// ---------------------------------------------------------------------------
// Criterion 5: widen/remove SL warnings and kill switch rejection, long/short.
// ---------------------------------------------------------------------------

fn sl_change_ticket(position_id: &str, new_sl: Option<Decimal>) -> ManualOrderTicket {
    ManualOrderTicket {
        kind: ManualOrderKind::ChangeStopLoss {
            position_id: position_id.to_string(),
            new_stop_loss: new_sl,
        },
        decision_time: decision_time(),
    }
}

#[test]
fn criterion5_widen_and_remove_sl_warn_and_kill_switch_rejects_long_and_short() {
    let market = default_eurusd_market();
    let mut account = usd_account(dec!(10_000));
    account.open_positions.push(position(
        "long",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.1050),
        dec!(1.1052),
        Some(dec!(1.0950)),
    ));
    account.open_positions.push(position(
        "short",
        "EURUSD",
        Direction::Short,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0998),
        dec!(1.1000),
        Some(dec!(1.1050)),
    ));

    // Long: old SL 1.0950, current bid 1.1050 (distance 0.0100); new 1.0900 widens.
    let long_widen = assess_manual_order(
        &sl_change_ticket("long", Some(dec!(1.0900))),
        &account,
        &market,
    );
    assert!(long_widen.is_allowed());
    let widened = long_widen
        .warning(LimitCode::SlWidened, WarningKind::Breached)
        .expect("widen must carry SlWidened warning");
    assert_eq!(widened.current_value, Some(dec!(1.0900)));
    assert_eq!(widened.limit_value, Some(dec!(1.0950)));

    // Long remove.
    let long_remove = assess_manual_order(&sl_change_ticket("long", None), &account, &market);
    assert!(long_remove.is_allowed());
    let removed = long_remove
        .warning(LimitCode::SlRemoved, WarningKind::Breached)
        .expect("remove must carry SlRemoved warning");
    assert!(
        removed.message.contains("tidak terbatas oleh SL"),
        "{}",
        removed.message
    );

    // Short: old SL 1.1050, current ask 1.1000 (distance 0.0050); new 1.1100 widens.
    let short_widen = assess_manual_order(
        &sl_change_ticket("short", Some(dec!(1.1100))),
        &account,
        &market,
    );
    assert!(short_widen.is_allowed());
    let widened = short_widen
        .warning(LimitCode::SlWidened, WarningKind::Breached)
        .expect("short widen must carry SlWidened warning");
    assert_eq!(widened.current_value, Some(dec!(1.1100)));
    assert_eq!(widened.limit_value, Some(dec!(1.1050)));

    // Short tightening: new 1.1020 (distance 0.0020 < 0.0050) -> allowed, no warning.
    let short_tighten = assess_manual_order(
        &sl_change_ticket("short", Some(dec!(1.1020))),
        &account,
        &market,
    );
    assert!(short_tighten.is_allowed());
    assert!(short_tighten.warnings.is_empty());

    // Setting SL when none exists is tightening (not widening), even under kill switch.
    let mut no_sl = usd_account(dec!(10_000));
    no_sl.open_positions.push(position(
        "none",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.1050),
        dec!(1.1052),
        None,
    ));
    let mut kill_market = market.clone();
    kill_market.conditions.kill_switch = ConditionState::Unhealthy;
    let set_sl = assess_manual_order(
        &sl_change_ticket("none", Some(dec!(1.1000))),
        &no_sl,
        &kill_market,
    );
    assert!(set_sl.is_allowed(), "{:?}", set_sl.rejections);
    assert!(set_sl.warnings.is_empty());

    // Kill switch blocks widening/removing for long and short; unknown also blocks.
    for state in [ConditionState::Unhealthy, ConditionState::Unknown] {
        let mut kill_market = market.clone();
        kill_market.conditions.kill_switch = state;
        for (id, new_sl) in [
            ("long", Some(dec!(1.0900))),
            ("long", None),
            ("short", Some(dec!(1.1100))),
            ("short", None),
        ] {
            let a = assess_manual_order(&sl_change_ticket(id, new_sl), &account, &kill_market);
            assert!(!a.is_allowed(), "{id} {new_sl:?} must be rejected");
            assert!(
                a.has_rejection(RejectionCode::KillSwitch),
                "{:?}",
                a.rejections
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Criterion 6: SL loss money and percent include costs; hand-calculated.
// ---------------------------------------------------------------------------

fn assess_entry_with_numbers(
    instrument: &str,
    bid: Decimal,
    ask: Decimal,
    entry: Decimal,
    sl: Decimal,
    tp: Decimal,
) -> ManualOrderAssessment {
    let market = market_context(
        spec_for(instrument),
        Some(quote_for(instrument, bid, ask)),
        relaxed_rules(),
        vec![default_profile()],
        fx_rates(),
        &[instrument],
    );
    let account = usd_account(dec!(10_000));
    let ticket = open_ticket(instrument, Direction::Long, dec!(0.10), entry, sl, Some(tp));
    assess_manual_order(&ticket, &account, &market)
}

#[test]
fn criterion6_sl_loss_matches_hand_calculation_eurusd_usdjpy_usdchf() {
    // EURUSD: entry 1.1001, SL 1.0971, 0.10 lot, USD account.
    // half-spread 10.00; entry slip 5.5005; exit slip 5.4855; commission 3.50 each side;
    // price loss 300.00 -> per lot 337.986 -> 0.10 lot = 33.7986 USD (0.00337986 of 10,000).
    let eur = assess_entry_with_numbers(
        "EURUSD",
        dec!(1.0999),
        dec!(1.1001),
        dec!(1.1001),
        dec!(1.0971),
        dec!(1.1060),
    );
    assert_eq!(eur.planned_risk, Some(dec!(33.7986)));
    assert_eq!(eur.sl_loss_money, Some(dec!(33.7986)));
    assert_eq!(eur.sl_loss_pct_equity, Some(dec!(0.00337986)));

    // USDJPY: entry 150.001, SL 149.701, fx JPY->USD 0.0067, 0.10 lot.
    // half-spread 0.67 USD; entry slip 5.0250335; exit slip 5.0149835; commission 3.50 each;
    // price loss 201.00 USD -> per lot 219.380017 -> 0.10 lot = 21.9380017 USD
    // (0.00219380017 of 10,000).
    let jpy = assess_entry_with_numbers(
        "USDJPY",
        dec!(149.999),
        dec!(150.001),
        dec!(150.001),
        dec!(149.701),
        dec!(150.901),
    );
    assert_eq!(jpy.planned_risk, Some(dec!(21.9380017)));
    assert_eq!(jpy.sl_loss_money, Some(dec!(21.9380017)));
    assert_eq!(jpy.sl_loss_pct_equity, Some(dec!(0.00219380017)));

    // USDCHF: entry 0.9002, SL 0.8972, fx CHF->USD 1.10, 0.10 lot.
    // half-spread 11.00 USD; entry slip 4.9511; exit slip 4.9346; commission 3.50 each;
    // price loss 330.00 USD -> per lot 368.8857 -> 0.10 lot = 36.88857 USD
    // (0.003688857 of 10,000).
    let chf = assess_entry_with_numbers(
        "USDCHF",
        dec!(0.9000),
        dec!(0.9002),
        dec!(0.9002),
        dec!(0.8972),
        dec!(0.9050),
    );
    assert_eq!(chf.planned_risk, Some(dec!(36.88857)));
    assert_eq!(chf.sl_loss_money, Some(dec!(36.88857)));
    assert_eq!(chf.sl_loss_pct_equity, Some(dec!(0.003688857)));
}

// ---------------------------------------------------------------------------
// Criterion 7: hashes stable and sensitive.
// ---------------------------------------------------------------------------

fn hash_test_market() -> ManualMarketContext {
    let mut r = relaxed_rules();
    r.max_trade_risk_pct = rules().max_trade_risk_pct;
    let mut market = eurusd_market(r, vec![default_profile()]);
    market
        .cost_models
        .insert("GBPUSD".to_string(), cost_model());
    market.calendars.push(test_calendar());
    market
}

fn test_calendar() -> VenueCalendar {
    let venue = VenueId::new("EXNESS:EURUSD").unwrap();
    let day = |d: (i32, u32, u32), open: bool| VenueCalendarDay {
        calendar_date: NaiveDate::from_ymd_opt(d.0, d.1, d.2).unwrap(),
        availability: if open {
            Availability::Open
        } else {
            Availability::Closed
        },
        note: Some("test_calendar".to_string()),
        sessions: if open {
            vec![VenueCalendarSession {
                sequence: 1,
                open_time_local: "00:00:00".to_string(),
                close_time_local: "23:59:59".to_string(),
                timezone: "UTC".to_string(),
            }]
        } else {
            vec![]
        },
    };
    VenueCalendar {
        calendar_id: "test-exness-eurusd-v1".to_string(),
        venue_id: venue,
        calendar_version: "v1".to_string(),
        source: "test_calendar".to_string(),
        source_status: "test".to_string(),
        valid_from: NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
        valid_to: NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
        recorded_at: utc_from_text("2026-12-17T00:00:00Z").unwrap(),
        days: vec![day((2026, 12, 20), true)],
    }
}

fn hash_account_with_positions() -> ManualAccountState {
    let mut account = usd_account(dec!(10_000));
    account.open_positions.push(position(
        "p1",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0999),
        dec!(1.1001),
        Some(dec!(1.0950)),
    ));
    account.open_positions.push(position(
        "p2",
        "GBPUSD",
        Direction::Short,
        dec!(0.05),
        dec!(1.2700),
        dec!(1.2698),
        dec!(1.2700),
        Some(dec!(1.2750)),
    ));
    account
}

#[test]
fn criterion7_hash_position_order_independent_and_one_number_sensitive() {
    let market = hash_test_market();
    let account = hash_account_with_positions();
    let ticket = eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060)));
    let base = assess_manual_order(&ticket, &account, &market);
    assert!(base
        .warning(LimitCode::PositionRisk, WarningKind::Breached)
        .is_some());

    let mut reversed = account.clone();
    reversed.open_positions.reverse();
    let permuted = assess_manual_order(&ticket, &reversed, &market);
    assert_eq!(base.warnings, permuted.warnings);
    assert_eq!(base.verdict_hash_sha256, permuted.verdict_hash_sha256);
    assert_eq!(base.warnings_hash_sha256, permuted.warnings_hash_sha256);

    let changed_ticket = eurusd_long_ticket(dec!(0.51), dec!(1.0971), Some(dec!(1.1060)));
    let changed = assess_manual_order(&changed_ticket, &account, &market);
    assert_ne!(base.warnings_hash_sha256, changed.warnings_hash_sha256);
    assert_ne!(base.verdict_hash_sha256, changed.verdict_hash_sha256);
}

#[test]
fn criterion7_hash_includes_rules_cost_gap_and_calendar_versions() {
    let market = hash_test_market();
    let account = hash_account_with_positions();
    let ticket = eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060)));
    let base = assess_manual_order(&ticket, &account, &market);

    let mut changed_rules = market.clone();
    changed_rules.rules.version = "other-rules-version".to_string();
    let a = assess_manual_order(&ticket, &account, &changed_rules);
    assert_ne!(base.verdict_hash_sha256, a.verdict_hash_sha256);
    assert_ne!(base.warnings_hash_sha256, a.warnings_hash_sha256);

    let mut changed_cost = market.clone();
    for cm in changed_cost.cost_models.values_mut() {
        cm.version = "other-cost-version".to_string();
    }
    let a = assess_manual_order(&ticket, &account, &changed_cost);
    assert_ne!(base.verdict_hash_sha256, a.verdict_hash_sha256);
    assert_ne!(base.warnings_hash_sha256, a.warnings_hash_sha256);

    let mut changed_gap = market.clone();
    changed_gap.gap_profiles[0].version = "other-gap-version".to_string();
    let a = assess_manual_order(&ticket, &account, &changed_gap);
    assert_ne!(base.verdict_hash_sha256, a.verdict_hash_sha256);
    assert_ne!(base.warnings_hash_sha256, a.warnings_hash_sha256);

    let mut changed_calendar = market.clone();
    changed_calendar.calendars[0].calendar_version = "v2".to_string();
    let a = assess_manual_order(&ticket, &account, &changed_calendar);
    assert_ne!(base.verdict_hash_sha256, a.verdict_hash_sha256);
    assert_ne!(base.warnings_hash_sha256, a.warnings_hash_sha256);
}

#[test]
fn criterion7_warning_numbers_change_warnings_hash() {
    let market = hash_test_market();
    let mut account = usd_account(dec!(10_000));
    let ticket = eurusd_long_ticket(dec!(0.50), dec!(1.0971), Some(dec!(1.1060)));
    let base = assess_manual_order(&ticket, &account, &market);
    assert!(base
        .warning(LimitCode::PositionRisk, WarningKind::Breached)
        .is_some());
    account.equity_now = dec!(9_990);
    account.equity_day_start = dec!(9_990);
    let changed = assess_manual_order(&ticket, &account, &market);
    assert_ne!(base.warnings_hash_sha256, changed.warnings_hash_sha256);
    assert_ne!(base.verdict_hash_sha256, changed.verdict_hash_sha256);
}

// ---------------------------------------------------------------------------
// Criterion 8: evaluate_portfolio_risk is unchanged (existing suite) and the
// result carries exploratory status.
// ---------------------------------------------------------------------------

#[test]
fn criterion8_result_carries_exploratory_status_and_add_is_assessed() {
    let market = default_eurusd_market();
    let account = account_with_long_position();
    let add = assess_manual_order(
        &add_ticket(
            "p1",
            "EURUSD",
            Direction::Long,
            dec!(0.01),
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
        &account,
        &market,
    );
    assert!(add.is_allowed(), "{:?}", add.rejections);
    assert_eq!(add.rules_status, "exploratory_assumption_od03_open");
    assert_eq!(add.cost_model_status, "exploratory_assumption_od03_open");
    assert!(add.planned_risk.is_some());
    assert!(add.sl_loss_money.is_some());
}

// ---------------------------------------------------------------------------
// P21-05-FIX: audit findings A1-A4 become explicit assertions.
// ---------------------------------------------------------------------------

#[test]
fn fix_audit_proof_lines_become_assertions() {
    let m = default_eurusd_market();
    let a = usd_account(dec!(10_000));
    let (bid, ask) = (m.quote.as_ref().unwrap().bid, m.quote.as_ref().unwrap().ask);
    let t = |entry: Decimal, sl: Decimal| ManualOrderTicket {
        kind: ManualOrderKind::Open {
            canonical_instrument: "EURUSD".to_string(),
            direction: Direction::Long,
            volume_lots: dec!(0.10),
            entry_worst: entry,
            stop_loss: sl,
            take_profit: None,
        },
        decision_time: decision_time(),
    };
    let sl = ask - dec!(0.0100);

    // 1b: entry 90 pips below ask is invalid, not a smaller loss.
    let one_b = assess_manual_order(&t(ask - dec!(0.0090), sl), &a, &m);
    assert!(!one_b.is_allowed());
    assert!(one_b.has_rejection(RejectionCode::InvalidParameter));
    assert_eq!(one_b.sl_loss_money, None);

    // 1c: SL already crossed by current exit price is rejected.
    let one_c = assess_manual_order(&t(ask + dec!(0.0020), ask + dec!(0.0010)), &a, &m);
    assert!(!one_c.is_allowed());
    assert!(one_c.has_rejection(RejectionCode::InvalidParameter));
    assert_eq!(one_c.sl_loss_money, None);

    // 2: six-hour-old account state is rejected as equity/exposure invalid.
    let mut old = a.clone();
    old.as_of_utc = decision_time() - chrono::Duration::hours(6);
    let two = assess_manual_order(&t(ask, sl), &old, &m);
    assert!(!two.is_allowed());
    assert!(
        two.has_rejection(RejectionCode::EquityInvalid),
        "{:?}",
        two.rejections
    );
    assert!(
        two.has_rejection(RejectionCode::ExposureInvalid),
        "{:?}",
        two.rejections
    );

    // 3b: 200 lots with cost model missing still fails margin sufficiency.
    let mut nc = m.clone();
    nc.cost_models = CostModels::new();
    let mut big = t(ask, sl);
    if let ManualOrderKind::Open { volume_lots, .. } = &mut big.kind {
        *volume_lots = dec!(200);
    }
    let three_b = assess_manual_order(&big, &a, &nc);
    assert!(!three_b.is_allowed());
    assert!(
        three_b.has_rejection(RejectionCode::MarginInsufficient),
        "{:?}",
        three_b.rejections
    );
    assert!(three_b
        .warning(LimitCode::Margin, WarningKind::CannotCompute)
        .is_some());

    // 4a: widening a 5-lot position's SL from 20 pips to 500 pips shows the loss.
    let mut p = a.clone();
    p.open_positions.push(ManualPosition {
        position_id: "p1".to_string(),
        risk: position(
            "p1",
            "EURUSD",
            Direction::Long,
            dec!(5),
            ask,
            bid,
            ask,
            Some(ask - dec!(0.0020)),
        )
        .risk,
    });
    let four_a = assess_manual_order(
        &ManualOrderTicket {
            kind: ManualOrderKind::ChangeStopLoss {
                position_id: "p1".to_string(),
                new_stop_loss: Some(ask - dec!(0.0500)),
            },
            decision_time: decision_time(),
        },
        &p,
        &m,
    );
    assert!(four_a.is_allowed(), "{:?}", four_a.rejections);
    assert_eq!(four_a.sl_loss_money, Some(dec!(24993.7525)));
    assert_eq!(four_a.sl_loss_pct_equity, Some(dec!(2.49937525)));
    assert_eq!(
        four_a
            .warning(LimitCode::PositionRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(24993.7525))
    );
    assert_eq!(
        four_a
            .warning(LimitCode::StressedRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(26151.2025))
    );
    assert_eq!(
        four_a
            .warning(LimitCode::AggregateRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(24993.7525))
    );
    assert_eq!(
        four_a
            .warning(LimitCode::AggregateStress, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(26151.2025))
    );

    // 4b: removing SL states unlimited loss and uses the missing-SL exposure rule.
    let four_b = assess_manual_order(
        &ManualOrderTicket {
            kind: ManualOrderKind::ChangeStopLoss {
                position_id: "p1".to_string(),
                new_stop_loss: None,
            },
            decision_time: decision_time(),
        },
        &p,
        &m,
    );
    assert!(four_b.is_allowed(), "{:?}", four_b.rejections);
    assert_eq!(four_b.sl_loss_money, None);
    let removed = four_b
        .warning(LimitCode::SlRemoved, WarningKind::Breached)
        .expect("remove must warn");
    assert!(
        removed.message.contains("tidak terbatas oleh SL"),
        "{}",
        removed.message
    );
    assert!(four_b
        .warning(LimitCode::OpenPositionSlMissing, WarningKind::Breached)
        .is_some());
    assert_eq!(
        four_b
            .warning(LimitCode::PositionRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(549950))
    );
    assert_eq!(
        four_b
            .warning(LimitCode::AggregateRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(549950))
    );
    assert_eq!(
        four_b
            .warning(LimitCode::StressedRisk, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(550107.5))
    );
    assert_eq!(
        four_b
            .warning(LimitCode::AggregateStress, WarningKind::Breached)
            .and_then(|w| w.current_value),
        Some(dec!(550107.5))
    );
}

#[test]
fn fix_a1_entry_and_sl_boundary_long_and_short() {
    let market = default_eurusd_market();
    let account = usd_account(dec!(10_000));
    let tick = market.instrument_spec.tick_size;
    let bid = dec!(1.0999);
    let ask = dec!(1.1001);
    let lots = dec!(0.01);

    // Long: entry exactly at ask is valid; one tick below ask is rejected.
    let long_ok = open_ticket(
        "EURUSD",
        Direction::Long,
        lots,
        ask,
        ask - dec!(0.0100),
        None,
    );
    assert!(assess_manual_order(&long_ok, &account, &market).is_allowed());
    let long_entry_bad = open_ticket(
        "EURUSD",
        Direction::Long,
        lots,
        ask - tick,
        ask - dec!(0.0100),
        None,
    );
    let a = assess_manual_order(&long_entry_bad, &account, &market);
    assert!(!a.is_allowed());
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    // Long SL exactly at bid (already crossed) is rejected; one tick below bid is valid.
    let long_sl_crossed = open_ticket("EURUSD", Direction::Long, lots, ask, bid, None);
    let a = assess_manual_order(&long_sl_crossed, &account, &market);
    assert!(!a.is_allowed());
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );
    let long_sl_ok = open_ticket("EURUSD", Direction::Long, lots, ask, bid - tick, None);
    assert!(assess_manual_order(&long_sl_ok, &account, &market).is_allowed());

    // Short: entry exactly at bid is valid; one tick above bid is rejected.
    let short_ok = open_ticket(
        "EURUSD",
        Direction::Short,
        lots,
        bid,
        ask + dec!(0.0100),
        None,
    );
    assert!(assess_manual_order(&short_ok, &account, &market).is_allowed());
    let short_entry_bad = open_ticket(
        "EURUSD",
        Direction::Short,
        lots,
        bid + tick,
        ask + dec!(0.0100),
        None,
    );
    let a = assess_manual_order(&short_entry_bad, &account, &market);
    assert!(!a.is_allowed());
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    // Short SL exactly at ask (already crossed) is rejected; one tick above ask is valid.
    let short_sl_crossed = open_ticket("EURUSD", Direction::Short, lots, bid, ask, None);
    let a = assess_manual_order(&short_sl_crossed, &account, &market);
    assert!(!a.is_allowed());
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );
    let short_sl_ok = open_ticket("EURUSD", Direction::Short, lots, bid, ask + tick, None);
    assert!(assess_manual_order(&short_sl_ok, &account, &market).is_allowed());
}

#[test]
fn fix_a2_stale_account_and_position_quote_reject_entries_but_not_close_or_tighten() {
    let market = default_eurusd_market();
    let fresh_account = account_with_long_position();

    for (label, as_of, max_age) in [
        ("stale", decision_time() - chrono::Duration::hours(6), 60),
        ("future", decision_time() + chrono::Duration::seconds(1), 60),
        ("negative_max_age", decision_time(), -1),
    ] {
        let mut account = fresh_account.clone();
        account.as_of_utc = as_of;
        account.max_age_seconds = max_age;
        for ticket in [
            eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
            add_ticket(
                "p1",
                "EURUSD",
                Direction::Long,
                dec!(0.01),
                dec!(1.1001),
                dec!(1.0971),
                Some(dec!(1.1060)),
            ),
        ] {
            let a = assess_manual_order(&ticket, &account, &market);
            assert!(!a.is_allowed(), "{label}");
            assert!(
                a.has_rejection(RejectionCode::EquityInvalid),
                "{label}: {:?}",
                a.rejections
            );
            assert!(
                a.has_rejection(RejectionCode::ExposureInvalid),
                "{label}: {:?}",
                a.rejections
            );
        }
        for ticket in [close_full_ticket(), tighten_ticket()] {
            let a = assess_manual_order(&ticket, &account, &market);
            assert!(
                a.is_allowed(),
                "{label}: close/tighten must stay allowed: {:?}",
                a.rejections
            );
        }
    }

    let mut stale_position = fresh_account.clone();
    stale_position.open_positions[0].risk.quote_as_of_utc =
        decision_time() - chrono::Duration::hours(1);
    for ticket in [
        eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        add_ticket(
            "p1",
            "EURUSD",
            Direction::Long,
            dec!(0.01),
            dec!(1.1001),
            dec!(1.0971),
            Some(dec!(1.1060)),
        ),
    ] {
        let a = assess_manual_order(&ticket, &stale_position, &market);
        assert!(!a.is_allowed());
        assert!(
            a.has_rejection(RejectionCode::ExposureInvalid),
            "{:?}",
            a.rejections
        );
    }
    for ticket in [close_full_ticket(), tighten_ticket()] {
        let a = assess_manual_order(&ticket, &stale_position, &market);
        assert!(a.is_allowed(), "{:?}", a.rejections);
    }
}

#[test]
fn fix_a3_margin_sufficiency_without_cost_model_and_missing_fx() {
    let market = default_eurusd_market();
    let account = usd_account(dec!(10_000));
    let mut no_cost = market.clone();
    no_cost.cost_models = CostModels::new();

    // Cost model missing + margin sufficient: allowed, margin reported as cannot compute.
    let small = open_ticket(
        "EURUSD",
        Direction::Long,
        dec!(0.01),
        dec!(1.1001),
        dec!(1.0971),
        None,
    );
    let ok = assess_manual_order(&small, &account, &no_cost);
    assert!(ok.is_allowed(), "{:?}", ok.rejections);
    let w = ok
        .warning(LimitCode::Margin, WarningKind::CannotCompute)
        .expect("margin limit stays cannot_compute when cost model is missing");
    assert!(w.message.contains("tidak bisa dihitung"), "{}", w.message);

    // Cost model missing + margin insufficient: rejected.
    let big = open_ticket(
        "EURUSD",
        Direction::Long,
        dec!(200),
        dec!(1.1001),
        dec!(1.0971),
        None,
    );
    let rejected = assess_manual_order(&big, &account, &no_cost);
    assert!(!rejected.is_allowed());
    assert!(
        rejected.has_rejection(RejectionCode::MarginInsufficient),
        "{:?}",
        rejected.rejections
    );

    // FX missing: margin cannot be computed -> rejected as margin unknown.
    let jpy_market = market_context(
        spec_for("USDJPY"),
        Some(quote_for("USDJPY", dec!(149.999), dec!(150.001))),
        rules(),
        vec![default_profile()],
        Vec::new(),
        &["USDJPY"],
    );
    let jpy_ticket = open_ticket(
        "USDJPY",
        Direction::Long,
        dec!(0.10),
        dec!(150.001),
        dec!(149.701),
        Some(dec!(150.901)),
    );
    let unknown = assess_manual_order(&jpy_ticket, &account, &jpy_market);
    assert!(!unknown.is_allowed());
    assert!(
        unknown.has_rejection(RejectionCode::MarginUnknown),
        "{:?}",
        unknown.rejections
    );
    assert!(unknown
        .warning(LimitCode::Margin, WarningKind::CannotCompute)
        .is_some());
}

#[test]
fn fix_a4_widen_sl_matches_hand_calculation_eurusd_long_and_usdjpy_short() {
    // EURUSD long, USD account, 0.10 lot, current bid 1.0999 / ask 1.1001.
    // Old SL 1.0979 (20 pips) -> new SL 1.0949 (50 pips).
    // Price loss = 0.0050 * 100000 * 0.10 = 50.00.
    // Exit cost per lot = slip (1.0949*100000*0.5/10000 = 5.4745) + commission 3.50
    //   + half-spread ((1.1001-1.0999)/2*100000 = 10.00) = 18.9745; x 0.10 = 1.89745.
    // Total SL loss = 51.89745 USD = 0.005189745 of 10,000.
    let eur_market = default_eurusd_market();
    let eur_account = usd_account(dec!(10_000));
    let mut eur = eur_account.clone();
    eur.open_positions.push(position(
        "eur",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0999),
        dec!(1.1001),
        Some(dec!(1.0979)),
    ));
    let eur_widen = assess_manual_order(
        &sl_change_ticket("eur", Some(dec!(1.0949))),
        &eur,
        &eur_market,
    );
    assert!(eur_widen.is_allowed(), "{:?}", eur_widen.rejections);
    assert_eq!(eur_widen.sl_loss_money, Some(dec!(51.89745)));
    assert_eq!(eur_widen.sl_loss_pct_equity, Some(dec!(0.005189745)));
    assert!(eur_widen
        .warning(LimitCode::SlWidened, WarningKind::Breached)
        .is_some());

    // USDJPY short, USD account, 0.10 lot, current bid 149.999 / ask 150.001,
    // JPY->USD 0.0067. Old SL 150.201 (20 pips) -> new SL 150.501 (50 pips).
    // Price loss = 0.500 * 100000 * 0.10 * 0.0067 = 33.50 USD.
    // Exit cost per lot = slip (150.501*100000*0.5/10000*0.0067 = 5.0417835)
    //   + commission 3.50 + half-spread ((150.001-149.999)/2*100000*0.0067 = 0.67)
    //   = 9.2117835; x 0.10 = 0.92117835.
    // Total SL loss = 34.42117835 USD = 0.003442117835 of 10,000.
    let jpy_market = market_context(
        spec_for("USDJPY"),
        Some(quote_for("USDJPY", dec!(149.999), dec!(150.001))),
        rules(),
        vec![default_profile()],
        fx_rates(),
        &["USDJPY"],
    );
    let mut jpy = eur_account.clone();
    jpy.open_positions.push(position(
        "jpy",
        "USDJPY",
        Direction::Short,
        dec!(0.10),
        dec!(150.000),
        dec!(149.999),
        dec!(150.001),
        Some(dec!(150.201)),
    ));
    let jpy_widen = assess_manual_order(
        &sl_change_ticket("jpy", Some(dec!(150.501))),
        &jpy,
        &jpy_market,
    );
    assert!(jpy_widen.is_allowed(), "{:?}", jpy_widen.rejections);
    assert_eq!(jpy_widen.sl_loss_money, Some(dec!(34.42117835)));
    assert_eq!(jpy_widen.sl_loss_pct_equity, Some(dec!(0.003442117835)));
    assert!(jpy_widen
        .warning(LimitCode::SlWidened, WarningKind::Breached)
        .is_some());
}

#[test]
fn fix_monotonic_random_1000_cases() {
    let mut rng = Lcg::new(0x0210_5F17);
    let mut checked = 0usize;

    for case in 0..1_000 {
        let instrument = poc_instruments()[rng.range(0, 4) as usize];
        let scale = poc_price_scale(instrument);
        let spec = spec_for(instrument);
        let direction = if rng.range(0, 1) == 0 {
            Direction::Long
        } else {
            Direction::Short
        };
        let base_units = poc_base_price_units(instrument);
        let mid_units = base_units + rng.range(-100, 100);
        let half_spread = rng.range(1, 5);
        let bid = Decimal::new(mid_units - half_spread, scale);
        let ask = Decimal::new(mid_units + half_spread, scale);
        let entry_worst = match direction {
            Direction::Long => ask,
            Direction::Short => bid,
        };
        let dist_units = rng.range(50, 1_000);
        let sl = match direction {
            Direction::Long => entry_worst - Decimal::new(dist_units, scale),
            Direction::Short => entry_worst + Decimal::new(dist_units, scale),
        };
        let tp = if rng.range(0, 1) == 0 {
            let mult = rng.range(100, 300);
            let tp_units = dist_units * mult / 100;
            Some(match direction {
                Direction::Long => entry_worst + Decimal::new(tp_units, scale),
                Direction::Short => entry_worst - Decimal::new(tp_units, scale),
            })
        } else {
            None
        };
        let lot = Decimal::new(rng.range(1, 300), 2);
        let equity = Decimal::from(5_000 + rng.range(0, 450) * 100);
        let mut account = usd_account(equity);
        account.margin_used = Decimal::from(rng.range(0, 10) * 100);
        let market = market_context(
            spec.clone(),
            Some(quote_for(instrument, bid, ask)),
            rules(),
            vec![default_profile()],
            fx_rates(),
            &poc_instruments(),
        );
        let ticket = open_ticket(instrument, direction, lot, entry_worst, sl, tp);
        let base = assess_manual_order(&ticket, &account, &market);
        assert!(
            base.sl_loss_money.is_some(),
            "case {case}: base order must have a computable SL loss"
        );

        let check = |label: &str,
                     base: &ManualOrderAssessment,
                     worsened: &ManualOrderAssessment| {
            if base.decision == ManualOrderDecision::Rejected {
                assert_eq!(
                    worsened.decision,
                    ManualOrderDecision::Rejected,
                    "case {case} {label}: Rejected became Allowed"
                );
            }
            match (base.sl_loss_money, worsened.sl_loss_money) {
                (Some(b), Some(w)) => assert!(
                    w >= b,
                    "case {case} {label}: SL loss decreased from {b} to {w}"
                ),
                (Some(_), None) => assert_eq!(
                    worsened.decision,
                    ManualOrderDecision::Rejected,
                    "case {case} {label}: SL loss disappeared without rejection"
                ),
                _ => {}
            }
            if worsened.decision == ManualOrderDecision::Allowed {
                for bw in base
                    .warnings
                    .iter()
                    .filter(|w| w.kind == WarningKind::Breached)
                {
                    assert!(
                        worsened
                            .warnings
                            .iter()
                            .any(|w| w.kind == WarningKind::Breached && w.limit == bw.limit),
                        "case {case} {label}: breached warning {:?} disappeared without rejection (base {:?}, worsened {:?})",
                        bw.limit,
                        base.warnings,
                        worsened.warnings
                    );
                }
            }
        };

        // 1. Worse entry price.
        let entry_delta = Decimal::new(rng.range(1, 10), scale);
        let worse_entry = match direction {
            Direction::Long => entry_worst + entry_delta,
            Direction::Short => entry_worst - entry_delta,
        };
        let worse_entry_ticket = open_ticket(instrument, direction, lot, worse_entry, sl, tp);
        let worsened = assess_manual_order(&worse_entry_ticket, &account, &market);
        check("entry", &base, &worsened);
        checked += 1;

        // 2. Wider SL distance.
        let sl_delta = Decimal::new(rng.range(1, 50), scale);
        let worse_sl = match direction {
            Direction::Long => sl - sl_delta,
            Direction::Short => sl + sl_delta,
        };
        let worse_sl_ticket = open_ticket(instrument, direction, lot, entry_worst, worse_sl, tp);
        let worsened = assess_manual_order(&worse_sl_ticket, &account, &market);
        check("sl_distance", &base, &worsened);
        checked += 1;

        // 3. Larger lot.
        let worse_lot_ticket = open_ticket(
            instrument,
            direction,
            lot + spec.lot_step,
            entry_worst,
            sl,
            tp,
        );
        let worsened = assess_manual_order(&worse_lot_ticket, &account, &market);
        check("lot", &base, &worsened);
        checked += 1;

        // 4. Smaller equity (day-start anchor unchanged, so daily loss also worsens).
        let mut smaller_account = account.clone();
        smaller_account.equity_now = equity * dec!(9) / dec!(10);
        let worsened = assess_manual_order(&ticket, &smaller_account, &market);
        check("equity", &base, &worsened);
        checked += 1;

        // 5. Older quote/account data.
        let age = rng.range(1, 120);
        let mut older_account = account.clone();
        older_account.as_of_utc = decision_time() - chrono::Duration::seconds(age);
        let mut older_market = market.clone();
        if let Some(q) = older_market.quote.as_mut() {
            q.as_of_utc = decision_time() - chrono::Duration::seconds(age);
        }
        let worsened = assess_manual_order(&ticket, &older_account, &older_market);
        check("older_data", &base, &worsened);
        checked += 1;
    }

    assert_eq!(checked, 5_000);
    println!("monotonic_cases=1000 comparisons={checked}");
}

#[test]
fn fix_own_input_checks_off_tick_future_fx_and_day_anchor() {
    let market = default_eurusd_market();
    let account = usd_account(dec!(10_000));

    // Off-tick entry, SL, TP and new SL are invalid parameters.
    let off_entry = open_ticket(
        "EURUSD",
        Direction::Long,
        dec!(0.01),
        dec!(1.100105),
        dec!(1.0971),
        None,
    );
    let a = assess_manual_order(&off_entry, &account, &market);
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    let off_sl = open_ticket(
        "EURUSD",
        Direction::Long,
        dec!(0.01),
        dec!(1.1001),
        dec!(1.097105),
        None,
    );
    let a = assess_manual_order(&off_sl, &account, &market);
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    let off_tp = open_ticket(
        "EURUSD",
        Direction::Long,
        dec!(0.01),
        dec!(1.1001),
        dec!(1.0971),
        Some(dec!(1.106105)),
    );
    let a = assess_manual_order(&off_tp, &account, &market);
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    let mut sl_account = account.clone();
    sl_account.open_positions.push(position(
        "p1",
        "EURUSD",
        Direction::Long,
        dec!(0.10),
        dec!(1.1000),
        dec!(1.0999),
        dec!(1.1001),
        Some(dec!(1.0979)),
    ));
    let a = assess_manual_order(
        &sl_change_ticket("p1", Some(dec!(1.094955))),
        &sl_account,
        &market,
    );
    assert!(
        a.has_rejection(RejectionCode::InvalidParameter),
        "{:?}",
        a.rejections
    );

    // A future FX quote is ignored, so margin is unknown and the order is rejected.
    let mut future_fx = fx_rates();
    for q in &mut future_fx {
        q.as_of_utc = decision_time() + chrono::Duration::hours(1);
    }
    let jpy_market = market_context(
        spec_for("USDJPY"),
        Some(quote_for("USDJPY", dec!(149.999), dec!(150.001))),
        rules(),
        vec![default_profile()],
        future_fx,
        &["USDJPY"],
    );
    let jpy_ticket = open_ticket(
        "USDJPY",
        Direction::Long,
        dec!(0.10),
        dec!(150.001),
        dec!(149.701),
        Some(dec!(150.901)),
    );
    let a = assess_manual_order(&jpy_ticket, &account, &jpy_market);
    assert!(
        a.has_rejection(RejectionCode::MarginUnknown),
        "{:?}",
        a.rejections
    );

    // Non-positive day-start equity is already a visible daily hard-stop warning.
    let mut bad_anchor = usd_account(dec!(10_000));
    bad_anchor.equity_day_start = Decimal::ZERO;
    let a = assess_manual_order(
        &eurusd_long_ticket(dec!(0.01), dec!(1.0971), Some(dec!(1.1060))),
        &bad_anchor,
        &market,
    );
    assert!(a
        .warning(LimitCode::DailyHardStop, WarningKind::Breached)
        .is_some());
}
