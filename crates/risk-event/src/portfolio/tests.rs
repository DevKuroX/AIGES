use super::*;
use crate::evaluate_tier1_risk;
use aiges_domain::config::{
    load_gap_profile_v2_from_str, load_tier1_master_rules_v2_from_str, GapProfileAccessMode,
    GapProfileConfigV2, GapProfileInstrumentV2, GapQuantiles, Tier1MasterRulesV2,
};
use aiges_domain::{
    load_cost_model_from_str, utc_from_text, Availability, CostModel, Direction, ExitKind,
    RiskDecision, VenueCalendarDay, VenueCalendarSession, VenueId,
};
use chrono::NaiveDate;
use rust_decimal_macros::dec;

const RULES_V2_TOML: &str =
    include_str!("../../../../config/master_rules.tier1_exploratory_v0_2.toml");
const FX_COST_TOML: &str = include_str!("../../../../config/cost_model.fx_exploratory_v0_1.toml");

fn rules() -> Tier1MasterRulesV2 {
    load_tier1_master_rules_v2_from_str(RULES_V2_TOML).expect("v0.2 rules must load")
}

fn cost_model() -> CostModel {
    load_cost_model_from_str(FX_COST_TOML).expect("fx cost model must load")
}

/// The FX model without swap, for tests that check price and commission numbers only.
fn no_swap_model() -> CostModel {
    CostModel {
        swap: SwapCostModel::NotApplicable,
        ..cost_model()
    }
}

fn decision_time() -> DateTime<Utc> {
    utc_from_text("2026-12-20T12:00:00Z").unwrap()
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
        version: aiges_domain::config::GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION.to_string(),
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
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![
            inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))),
            inst("GBPUSD", Some(dec!(0.0030)), Some(dec!(0.0030))),
            inst("AUDUSD", Some(dec!(0.0025)), Some(dec!(0.0025))),
        ],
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

fn long_proposal_at(inst_name: &str, at: DateTime<Utc>) -> Tier1Proposal {
    Tier1Proposal {
        canonical_instrument: inst_name.to_string(),
        direction: Direction::Long,
        entry_worst: dec!(1.1000),
        stop_loss: dec!(1.0970),
        take_profit: Some(dec!(1.1060)),
        exit_kind: ExitKind::TpSl,
        bid: Some(dec!(1.0999)),
        ask: Some(dec!(1.1001)),
        decision_time: at,
    }
}

fn eurusd_proposal() -> Tier1Proposal {
    long_proposal_at("EURUSD", decision_time())
}

fn usd_account(equity: Decimal) -> AccountPortfolioSnapshot {
    AccountPortfolioSnapshot {
        account_id: "demo-usd-01".to_string(),
        account_currency: "USD".to_string(),
        equity_now: equity,
        equity_day_start: equity,
        margin_used: Decimal::ZERO,
        open_positions: vec![],
        as_of_utc: decision_time(),
        max_age_seconds: 60,
    }
}

fn proposal_with(
    tier1: Tier1Proposal,
    spec: InstrumentRiskSpec,
    horizon_seconds: i64,
) -> PortfolioProposal {
    PortfolioProposal {
        tier1,
        spec,
        max_holding_horizon_seconds: horizon_seconds,
        venue_id: None,
    }
}

fn request_with(
    proposal: PortfolioProposal,
    mut account: AccountPortfolioSnapshot,
    trading_day: NaiveDate,
) -> PortfolioRiskRequest {
    // Snapshots are read at the decision instant unless a test changes them afterwards.
    account.as_of_utc = proposal.tier1.decision_time;
    for p in &mut account.open_positions {
        p.quote_as_of_utc = proposal.tier1.decision_time;
    }
    PortfolioRiskRequest {
        proposal,
        account,
        trading_day,
        daily_stop: DailyStopState::new(trading_day),
    }
}

#[allow(clippy::too_many_arguments)]
fn open_long(
    inst_name: &str,
    base: &str,
    quote: &str,
    lots: Decimal,
    entry: Decimal,
    bid: Decimal,
    ask: Decimal,
    sl: Option<Decimal>,
    horizon_seconds: i64,
) -> OpenPositionRisk {
    OpenPositionRisk {
        canonical_instrument: inst_name.to_string(),
        asset_class: MarketClass::Forex,
        base_currency: Some(base.to_string()),
        quote_currency: quote.to_string(),
        direction: Direction::Long,
        lot_size: lots,
        contract_size: dec!(100_000),
        entry_price: entry,
        current_bid: bid,
        current_ask: ask,
        quote_as_of_utc: decision_time(),
        quote_max_age_seconds: 60,
        stop_loss: sl,
        max_holding_horizon_seconds: horizon_seconds,
        venue_id: None,
    }
}

/// The same model for the proposal and every open position.
fn one_model(req: &PortfolioRiskRequest, cm: &CostModel) -> CostModels {
    std::iter::once(&req.proposal.tier1.canonical_instrument)
        .chain(
            req.account
                .open_positions
                .iter()
                .map(|p| &p.canonical_instrument),
        )
        .map(|i| (i.clone(), cm.clone()))
        .collect()
}

fn eval(
    req: &PortfolioRiskRequest,
    rules: &Tier1MasterRulesV2,
    cm: &CostModel,
    profiles: &[GapProfileConfigV2],
    calendars: &[VenueCalendar],
) -> PortfolioRiskAssessment {
    evaluate_portfolio_risk(
        req,
        rules,
        &one_model(req, cm),
        profiles,
        calendars,
        &[],
        GapProfileAccessMode::Production,
    )
    .expect("production evaluation must not error with calibrated profile")
}

fn fx_calendar() -> VenueCalendar {
    let venue = VenueId::new("EXNESS:EURUSD").unwrap();
    let day = |d: (i32, u32, u32), open: bool, sessions: Vec<(&str, &str)>| VenueCalendarDay {
        calendar_date: NaiveDate::from_ymd_opt(d.0, d.1, d.2).unwrap(),
        availability: if open {
            Availability::Open
        } else {
            Availability::Closed
        },
        note: Some("test_calendar".to_string()),
        sessions: sessions
            .into_iter()
            .enumerate()
            .map(|(i, (o, c))| VenueCalendarSession {
                sequence: i as u32 + 1,
                open_time_local: o.to_string(),
                close_time_local: c.to_string(),
                timezone: "UTC".to_string(),
            })
            .collect(),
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
        days: vec![
            day((2026, 12, 17), true, vec![("00:00:00", "23:59:59")]),
            day((2026, 12, 18), true, vec![("00:00:00", "21:58:59")]),
            day((2026, 12, 19), false, vec![]),
            day((2026, 12, 20), true, vec![("22:05:00", "23:59:59")]),
            day((2026, 12, 21), true, vec![("00:00:00", "23:59:59")]),
        ],
    }
}

/// B-04a regression: with no open positions, zero daily loss, a cost model without swap,
/// and the same effective G, the portfolio path must reproduce the B-04a single-proposal
/// result exactly (case 1 of the B-04a report).
#[test]
fn b04a_regression_without_portfolio_extras_is_identical() {
    let r = rules();
    let cm = no_swap_model();
    let profiles = vec![default_profile()];
    let acct = usd_account(dec!(10_000));
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct.clone(),
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);
    assert_eq!(out.decision, RiskDecision::Allow);
    assert_eq!(out.lot_size, dec!(0.29));
    assert_eq!(out.planned_risk_budget, dec!(100));
    assert_eq!(out.stressed_risk_budget, dec!(200));
    assert_eq!(out.planned_risk, dec!(98.01565));
    assert_eq!(out.stressed_risk, dec!(156.01275));
    assert_eq!(out.entry_cost_total, dec!(5.51));
    assert_eq!(out.exit_cost_at_sl_total, dec!(5.50565));
    assert_eq!(out.net_tp, dec!(162.9713));
    assert_eq!(out.net_rr.round_dp(4), dec!(1.6627));
    assert_eq!(out.breakeven_winrate.unwrap().round_dp(4), dec!(0.3756));
    assert_eq!(out.margin_required, dec!(319));
    assert_eq!(out.margin_utilization_after_pct, dec!(0.0319));
    assert_eq!(out.exposure.gross_exposure, dec!(31_900));
    assert_eq!(out.exposure.net_exposure, dec!(31_900));
    assert_eq!(out.exposure.effective_leverage, dec!(3.19));
    assert_eq!(out.swap_stress_proposal, Decimal::ZERO);
    assert_eq!(out.forward_exposure_open_total, Decimal::ZERO);
    assert_eq!(out.aggregate_risk_used, dec!(98.01565));
    assert_eq!(out.aggregate_stress_used, dec!(156.01275));

    // Direct B-04a call with the same rules/G must give identical numbers.
    let rules_v1 = r.to_v1();
    let gap_v1 = GapProfileConfig {
        version: "test".to_string(),
        sha256: "b".repeat(64),
        status: aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22.to_string(),
        valid_from: decision_time(),
        valid_to: decision_time() + Duration::seconds(1),
        recorded_at: decision_time(),
        instruments: vec![GapProfileEntry {
            canonical_instrument: "EURUSD".to_string(),
            gap_price: dec!(0.0020),
            methodology: "test".to_string(),
        }],
    };
    let direct = evaluate_tier1_risk(
        &eurusd_proposal(),
        &eurusd_spec(),
        &AccountRiskSnapshot {
            account_id: acct.account_id.clone(),
            account_currency: acct.account_currency.clone(),
            equity: acct.equity_now,
            margin_used: acct.margin_used,
            open_positions: vec![],
        },
        &rules_v1,
        &cm,
        Some(&gap_v1),
        &[],
    );
    assert_eq!(out.decision, direct.decision);
    assert_eq!(out.lot_size, direct.lot_size);
    assert_eq!(out.planned_risk, direct.planned_risk);
    assert_eq!(out.stressed_risk, direct.stressed_risk);
    assert_eq!(out.net_tp, direct.net_tp);
    assert_eq!(out.net_rr, direct.net_rr);
    assert_eq!(out.margin_required, direct.margin_required);
    assert_eq!(out.exposure, direct.exposure);
}

/// FR-RISK-16: two open positions with floating loss plus a new proposal must not count
/// floating loss twice. Forward exposure is measured from the CURRENT exit price to SL
/// (not from entry), and current loss is already reflected in equity_now.
/// Mutation M1 (forward exposure from entry) changes the per-position values asserted here.
#[test]
fn two_open_positions_floating_loss_and_new_proposal_no_double_count() {
    let r = rules();
    let cm = no_swap_model();
    let profiles = vec![default_profile()];
    let mut acct = usd_account(dec!(10_000));
    acct.equity_day_start = dec!(10_000);
    acct.equity_now = dec!(9_750); // current loss 250 (2.5% < soft 3%)
    acct.open_positions = vec![
        open_long(
            "GBPUSD",
            "GBP",
            "USD",
            dec!(0.03),
            dec!(1.27000),
            dec!(1.26800),
            dec!(1.26820),
            Some(dec!(1.26500)),
            0,
        ),
        open_long(
            "AUDUSD",
            "AUD",
            "USD",
            dec!(0.03),
            dec!(0.66000),
            dec!(0.65800),
            dec!(0.65820),
            Some(dec!(0.65500)),
            0,
        ),
    ];
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);

    assert_eq!(out.decision, RiskDecision::Allow, "{:?}", out.reason_codes);
    // Budget = 1% of equity_now 9,750 = 97.50 -> 97.50 / 337.985 = 0.2884 -> 0.28 lot.
    assert_eq!(out.lot_size, dec!(0.28));
    assert_eq!(out.planned_risk, dec!(94.6358)); // 337.985 * 0.28
    assert_eq!(out.stressed_risk, dec!(150.633)); // 537.975 * 0.28
                                                  // Daily loss: equity_day_start 10,000 - equity_now 9,750 = 250 (floating loss is
                                                  // already inside equity_now; it is NOT added again to forward exposure).
    assert_eq!(out.daily_loss.current_loss, dec!(250));
    assert_eq!(out.daily_loss.status, DailyLossStatus::Normal);
    assert_eq!(out.remaining_hard_capacity, dec!(250));

    // GBPUSD: current exit bid 1.26800 -> SL 1.26500 = 0.00300 * 100,000 * 0.03 = 9.00;
    // exit cost at SL = (6.325 + 3.50 + 10.00) * 0.03 = 19.825 * 0.03 = 0.59475.
    let gbp = &out.open_positions[0];
    assert_eq!(gbp.forward_exposure, dec!(9.59475));
    // AUDUSD: 0.00300 * 100,000 * 0.03 = 9.00; exit cost (3.275 + 3.50 + 10.00) * 0.03
    // = 16.775 * 0.03 = 0.50325.
    let aud = &out.open_positions[1];
    assert_eq!(aud.forward_exposure, dec!(9.50325));
    assert_eq!(out.forward_exposure_open_total, dec!(19.098));

    // Aggregate risk: 19.098 + 94.6358 = 113.7338 <= hard 500 - current loss 250 = 250.
    assert_eq!(out.aggregate_risk_used, dec!(113.7338));
    // Aggregate stress: GBP 18.5943 + AUD 17.002875 + proposal 150.633 = 186.230175.
    assert_eq!(out.stressed_exposure_open_total, dec!(35.597175));
    assert_eq!(out.aggregate_stress_used, dec!(186.230175));
    assert!(out.aggregate_risk_used <= dec!(250));
}

/// FR-RISK-16: capacity exhausted -> REJECT. Mutation M2 (current loss not subtracted from
/// the hard limit) would leave 285.8441 of capacity and reduce to 0.11 lot instead.
#[test]
fn aggregate_risk_capacity_exhausted_rejects() {
    let r = rules();
    let cm = cost_model();
    let profiles = vec![default_profile()];
    let mut acct = usd_account(dec!(10_000));
    acct.equity_now = dec!(9_710); // current loss 290 (2.9% < soft 3%)
    acct.open_positions = vec![open_long(
        "GBPUSD",
        "GBP",
        "USD",
        dec!(0.21),
        dec!(1.27000),
        dec!(1.26800),
        dec!(1.26820),
        Some(dec!(1.25800)),
        0,
    )];
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);

    // Forward exposure open: 0.01000 * 100,000 * 0.21 = 210.00 + exit cost 19.79 * 0.21
    // = 4.1559 -> 214.1559. Hard capacity 500 - current loss 290 = 210 < 214.1559.
    assert_eq!(out.forward_exposure_open_total, dec!(214.1559));
    assert_eq!(out.remaining_hard_capacity, dec!(210));
    assert_eq!(out.daily_loss.status, DailyLossStatus::Normal);
    assert_eq!(out.decision, RiskDecision::Reject, "{:?}", out.reason_codes);
    assert_eq!(out.lot_size, Decimal::ZERO);
    assert_eq!(out.lot_by_aggregate_risk, Decimal::ZERO);
    assert!(out
        .reason_codes
        .contains(&REASON_AGGREGATE_RISK_CAPACITY_EXHAUSTED.to_string()));
}

/// FR-RISK-19 acceptance: two instruments with the same SL distance and different G get
/// different lots (G=0.0020 -> 0.29; G=0.0050 -> 0.23).
#[test]
fn same_sl_different_gap_gives_different_lots() {
    let r = rules();
    let cm = no_swap_model();
    let profiles = vec![profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![
            inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))),
            inst("GBPUSD", Some(dec!(0.0050)), Some(dec!(0.0050))),
        ],
    )];
    let trading_day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();

    let req_a = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        usd_account(dec!(10_000)),
        trading_day,
    );
    let out_a = eval(&req_a, &r, &cm, &profiles, &[]);
    assert_eq!(out_a.decision, RiskDecision::Allow);
    assert_eq!(out_a.lot_size, dec!(0.29));

    // Same price geometry and SL distance (30 pips) on GBPUSD with G = 0.0050:
    // stressed per lot = (300 + 500) + 19.00 + exit cost at 1.0920 (18.96) = 837.96;
    // lot_stressed = floor(200 / 837.96, 0.01) = 0.23 < planned lot 0.29.
    let req_b = request_with(
        proposal_with(
            long_proposal_at("GBPUSD", decision_time()),
            fx_spec("GBPUSD", "GBP", "USD"),
            0,
        ),
        usd_account(dec!(10_000)),
        trading_day,
    );
    let out_b = eval(&req_b, &r, &cm, &profiles, &[]);
    assert_eq!(out_b.decision, RiskDecision::Reduce);
    assert_eq!(out_b.lot_size, dec!(0.23));
    assert_eq!(out_b.stressed_risk, dec!(192.7308)); // 837.96 * 0.23
    assert!(out_b
        .reason_codes
        .contains(&REASON_REDUCED_BY_STRESSED_RISK.to_string()));
    assert_ne!(out_a.lot_size, out_b.lot_size);
}

/// OD-22d conditional G: a position that can cross the weekend closure before its horizon
/// uses cross-close G (0.0050 -> 0.23 lot); a position that stays inside the session uses
/// intra-session G (0.0020 -> 0.29 lot). Mutation M4 (always or never cross-close) fails.
#[test]
fn weekend_crossing_uses_cross_close_gap_and_intra_session_does_not() {
    let r = rules();
    let cm = cost_model();
    let profiles = vec![profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0050)))],
    )];
    let cal = fx_calendar();
    let friday_2000 = utc_from_text("2026-12-18T20:00:00Z").unwrap();
    let trading_day = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();

    // Horizon 1h (20:00 -> 21:00 UTC) stays inside Friday session (closes 21:58:59+1s).
    let req_intra = request_with(
        proposal_with(
            long_proposal_at("EURUSD", friday_2000),
            eurusd_spec(),
            3_600,
        ),
        usd_account(dec!(10_000)),
        trading_day,
    );
    let out_intra = eval(&req_intra, &r, &cm, &profiles, std::slice::from_ref(&cal));
    assert_eq!(
        out_intra.proposal_gap_condition,
        Some(GapCondition::IntraSession)
    );
    assert_eq!(out_intra.proposal_gap_price, Some(dec!(0.0020)));
    assert_eq!(out_intra.decision, RiskDecision::Allow);
    assert_eq!(out_intra.lot_size, dec!(0.29));

    // Horizon 4h (20:00 -> Sat 00:00 UTC) crosses Friday close + weekend closure.
    let req_cross = request_with(
        proposal_with(
            long_proposal_at("EURUSD", friday_2000),
            eurusd_spec(),
            4 * 3_600,
        ),
        usd_account(dec!(10_000)),
        trading_day,
    );
    let out_cross = eval(&req_cross, &r, &cm, &profiles, std::slice::from_ref(&cal));
    assert_eq!(
        out_cross.proposal_gap_condition,
        Some(GapCondition::CrossClose)
    );
    assert_eq!(out_cross.proposal_gap_price, Some(dec!(0.0050)));
    assert_eq!(out_cross.decision, RiskDecision::Reduce);
    assert_eq!(out_cross.lot_size, dec!(0.23));
    assert!(out_cross
        .reason_codes
        .contains(&REASON_REDUCED_BY_STRESSED_RISK.to_string()));
    assert_ne!(out_intra.lot_size, out_cross.lot_size);

    // Without a calendar the market open state cannot be proven -> conservative cross-close.
    let out_nocal = eval(&req_intra, &r, &cm, &profiles, &[]);
    assert_eq!(
        out_nocal.proposal_gap_condition,
        Some(GapCondition::CrossClose)
    );
    assert_eq!(out_nocal.lot_size, dec!(0.23));
}

/// OD-22b/22e fail-closed: an expired profile rejects a proposal and halts the account when
/// an open position depends on it. Mutation M5 (expired treated as valid) fails here.
#[test]
fn expired_gap_profile_rejects_proposal_and_halts_open_position_account() {
    let r = rules();
    let cm = cost_model();
    let trading_day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();

    // Proposal instrument profile expired (valid_to 2026-12-19 < decision 2026-12-20).
    let mut expired = default_profile();
    expired.valid_to = utc_from_text("2026-12-19T00:00:00Z").unwrap();
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        usd_account(dec!(10_000)),
        trading_day,
    );
    let out = eval(&req, &r, &cm, std::slice::from_ref(&expired), &[]);
    assert_eq!(out.decision, RiskDecision::Reject);
    assert_eq!(
        out.reason_codes,
        vec![REASON_GAP_PROFILE_UNAVAILABLE.to_string()]
    );

    // Open position on GBPUSD whose profile is expired -> HALT new entries (not closing).
    let mut expired_gbp = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("GBPUSD", Some(dec!(0.0030)), Some(dec!(0.0030)))],
    );
    expired_gbp.valid_to = utc_from_text("2026-12-19T00:00:00Z").unwrap();
    let valid_eur = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020)))],
    );
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![open_long(
        "GBPUSD",
        "GBP",
        "USD",
        dec!(0.04),
        dec!(1.27000),
        dec!(1.26800),
        dec!(1.26820),
        Some(dec!(1.26500)),
        0,
    )];
    let req2 = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct,
        trading_day,
    );
    let out2 = eval(&req2, &r, &cm, &[expired_gbp, valid_eur], &[]);
    assert_eq!(out2.decision, RiskDecision::Halt);
    assert!(out2
        .reason_codes
        .contains(&REASON_GAP_PROFILE_UNAVAILABLE_OPEN_POSITION.to_string()));
    assert_eq!(out2.lot_size, Decimal::ZERO);
}

/// F-75: `synthetic_test_only` gap profile is rejected on the production path (error).
/// Mutation M6 (skip the mode check) returns Ok and fails here.
#[test]
fn synthetic_profile_is_rejected_on_production_path() {
    let r = rules();
    let cm = cost_model();
    let synthetic = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_SYNTHETIC_TEST,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020)))],
    );
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        usd_account(dec!(10_000)),
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let err = evaluate_portfolio_risk(
        &req,
        &r,
        &one_model(&req, &cm),
        std::slice::from_ref(&synthetic),
        &[],
        &[],
        GapProfileAccessMode::Production,
    )
    .expect_err("synthetic profile must error on production path");
    assert!(
        err.contains("synthetic_test_only") && err.contains("F-75"),
        "unexpected error: {err}"
    );
}

/// FR-RISK-04: soft/hard stop across the 00:00 UTC boundary; hard stop cannot be reopened;
/// soft stop resets at 00:00 UTC and can be reopened by the owner.
/// Mutation M7 (local-time boundary, e.g. +7h) fails the 20:00 UTC assertion.
#[test]
fn daily_loss_soft_and_hard_stop_reset_at_utc_midnight() {
    let r = rules();
    let cm = cost_model();
    let profiles = vec![default_profile()];
    let day21 = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    let t_noon = utc_from_text("2026-12-21T12:00:00Z").unwrap();
    let t_2000 = utc_from_text("2026-12-21T20:00:00Z").unwrap(); // 03:00 WIB Dec 22, still Dec 21 UTC
    let t_after_midnight = utc_from_text("2026-12-22T00:00:01Z").unwrap();

    let mk_req = |equity_now: Decimal, at: DateTime<Utc>, reopen: bool| {
        // The caller rolls (and persists) the anchor; the evaluator never does it silently.
        let (day, start) = roll_daily_anchor(day21, dec!(10_000), at, equity_now);
        let mut acct = usd_account(dec!(10_000));
        acct.equity_day_start = start;
        acct.equity_now = equity_now;
        let mut req = request_with(
            proposal_with(long_proposal_at("EURUSD", at), eurusd_spec(), 0),
            acct,
            day,
        );
        req.daily_stop.soft_stop_reopened_by_owner = reopen;
        req
    };

    // Soft stop: loss 300 = 3.0% >= soft 3%, < hard 5%.
    let soft = eval(&mk_req(dec!(9_700), t_noon, false), &r, &cm, &profiles, &[]);
    assert_eq!(soft.daily_loss.status, DailyLossStatus::SoftStop);
    assert_eq!(soft.decision, RiskDecision::Halt);
    assert_eq!(soft.lot_size, Decimal::ZERO);
    assert!(soft
        .reason_codes
        .contains(&REASON_DAILY_LOSS_SOFT_STOP.to_string()));

    // Still 21 Dec UTC at 20:00 UTC (local WIB date is already 22 Dec): must still be SoftStop.
    let soft_late_utc = eval(&mk_req(dec!(9_700), t_2000, false), &r, &cm, &profiles, &[]);
    assert_eq!(soft_late_utc.daily_loss.status, DailyLossStatus::SoftStop);
    assert_eq!(soft_late_utc.decision, RiskDecision::Halt);

    // After 00:00 UTC the anchor resets to equity_now 9,700 -> loss 0 -> Normal -> entry allowed.
    let reset = eval(
        &mk_req(dec!(9_700), t_after_midnight, false),
        &r,
        &cm,
        &profiles,
        &[],
    );
    assert_eq!(reset.daily_loss.status, DailyLossStatus::Normal);
    assert_eq!(
        reset.daily_loss.trading_day,
        NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()
    );
    assert_eq!(reset.daily_loss.equity_day_start, dec!(9_700));
    assert_eq!(reset.daily_loss.current_loss, Decimal::ZERO);
    assert_eq!(reset.decision, RiskDecision::Allow);
    assert_eq!(reset.lot_size, dec!(0.28)); // budget 1% of 9,700 = 97 -> 97/337.985 = 0.28

    // Soft stop reopened by owner -> Normal (with audit reason) -> entry allowed.
    let reopened = eval(&mk_req(dec!(9_700), t_noon, true), &r, &cm, &profiles, &[]);
    assert_eq!(reopened.daily_loss.status, DailyLossStatus::Normal);
    assert!(reopened
        .reason_codes
        .contains(&REASON_SOFT_STOP_REOPENED_BY_OWNER.to_string()));
    assert_eq!(reopened.decision, RiskDecision::Allow);
    assert_eq!(reopened.lot_size, dec!(0.28));

    // Hard stop: loss 500 = 5% >= hard 5%; owner reopen does NOT override hard stop.
    let hard = eval(&mk_req(dec!(9_500), t_noon, false), &r, &cm, &profiles, &[]);
    assert_eq!(hard.daily_loss.status, DailyLossStatus::HardStop);
    assert_eq!(hard.decision, RiskDecision::Halt);
    assert!(hard
        .reason_codes
        .contains(&REASON_DAILY_LOSS_HARD_STOP.to_string()));
    let hard_reopen = eval(&mk_req(dec!(9_500), t_noon, true), &r, &cm, &profiles, &[]);
    assert_eq!(hard_reopen.daily_loss.status, DailyLossStatus::HardStop);
    assert_eq!(hard_reopen.decision, RiskDecision::Halt);

    // Hard stop also resets at the next 00:00 UTC boundary.
    let hard_reset = eval(
        &mk_req(dec!(9_500), t_after_midnight, false),
        &r,
        &cm,
        &profiles,
        &[],
    );
    assert_eq!(hard_reset.daily_loss.status, DailyLossStatus::Normal);
    assert_eq!(hard_reset.decision, RiskDecision::Allow);
    assert_eq!(hard_reset.lot_size, dec!(0.28));
}

/// OD-23c: missing SL -> forward exposure = full notional * stress factor and the account
/// refuses new entries (HALT). Mutation M8 (missing SL treated as exposure 0) fails here.
#[test]
fn missing_sl_uses_full_notional_and_blocks_new_entries() {
    let r = rules();
    let cm = no_swap_model();
    let profiles = vec![default_profile()];
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![open_long(
        "GBPUSD",
        "GBP",
        "USD",
        dec!(0.10),
        dec!(1.27000),
        dec!(1.26800),
        dec!(1.26820),
        None,
        0,
    )];
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);

    // Full notional = 0.10 * 100,000 * 1.26800 = 12,680.00; factor 1.0 -> 12,680.
    let pos = &out.open_positions[0];
    assert!(pos.sl_missing);
    assert_eq!(pos.notional_now, dec!(12_680));
    assert_eq!(pos.forward_exposure, dec!(12_680));
    assert_eq!(out.forward_exposure_open_total, dec!(12_680));
    assert_eq!(out.stressed_exposure_open_total, dec!(12_680));
    assert_eq!(out.decision, RiskDecision::Halt);
    assert_eq!(out.lot_size, Decimal::ZERO);
    assert!(out
        .reason_codes
        .contains(&REASON_OPEN_POSITION_SL_MISSING.to_string()));
}

/// OD-23d cluster: a GBPUSD position and a new EURUSD proposal share the USD cluster; the
/// cluster limit reduces the proposal to 0.13 lot. Mutation M9 (only base cluster) allows
/// 0.29 lot and fails here.
#[test]
fn two_usd_pairs_share_cluster_and_cluster_limit_reduces_lot() {
    let r = rules();
    let cm = no_swap_model();
    let profiles = vec![default_profile()];
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![open_long(
        "GBPUSD",
        "GBP",
        "USD",
        dec!(0.20),
        dec!(1.27000),
        dec!(1.26800),
        dec!(1.26820),
        Some(dec!(1.25800)),
        0,
    )];
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);

    // GBPUSD notional 25,360.00; cluster limit 4 * 10,000 = 40,000 -> USD room 14,640 ->
    // 14,640 / 110,000 per lot = 0.13309 -> 0.13 lot.
    assert_eq!(out.cluster_limit_amount, dec!(40_000));
    assert_eq!(out.forward_exposure_open_total, dec!(203.958));
    assert_eq!(out.stressed_exposure_open_total, dec!(263.955));
    assert_eq!(out.lot_by_cluster, dec!(0.13));
    assert_eq!(out.decision, RiskDecision::Reduce, "{:?}", out.reason_codes);
    assert_eq!(out.lot_size, dec!(0.13));
    assert!(out
        .reason_codes
        .contains(&REASON_REDUCED_BY_CLUSTER_LIMIT.to_string()));
    // Cluster exposures after the proposal: USD 25,360 + 14,300 = 39,660; EUR 14,300.
    assert_eq!(out.cluster_exposures.get("USD"), Some(&dec!(39_660)));
    assert_eq!(out.cluster_exposures.get("EUR"), Some(&dec!(14_300)));
    assert_eq!(out.aggregate_risk_used, dec!(203.958) + dec!(43.93805));
}

/// OD-22a swap band: an overnight long position (36h -> 2 nights, worst case
/// Wednesday triple + one = 4 charges, swap -7/lot, band 0.5) adds 7 * 4 * 1.5 = 42.00 per lot to stressed risk. Mutation M10 (swap not in
/// stressed risk) changes both asserted values.
#[test]
fn swap_uncertainty_band_adds_to_stressed_risk_for_overnight_positions() {
    let r = rules();
    let cm = cost_model();
    let profiles = vec![default_profile()];
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![open_long(
        "GBPUSD",
        "GBP",
        "USD",
        dec!(0.04),
        dec!(1.27000),
        dec!(1.26800),
        dec!(1.26820),
        Some(dec!(1.26500)),
        36 * 3_600,
    )];
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 36 * 3_600),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    let out = eval(&req, &r, &cm, &profiles, &[]);

    // Open GBPUSD 0.04 lot: forward 12.793 (no swap in forward exposure);
    // stressed price+exit = 24 + 0.7924 = 24.7924; swap stress = 42 * 0.04 = 1.68;
    // stressed exposure = 26.4724.
    assert_eq!(out.open_positions[0].forward_exposure, dec!(12.793));
    assert_eq!(out.open_positions[0].swap_stress, dec!(1.68));
    assert_eq!(out.open_positions[0].stressed_exposure, dec!(26.4724));
    assert_eq!(out.swap_stress_open_total, dec!(1.68));
    assert_eq!(out.stressed_exposure_open_total, dec!(26.4724));

    // Proposal 0.29 lot: swap stress per lot = 42.00 -> total 12.18;
    // stressed risk = 156.01275 + 12.18 = 168.19275.
    assert_eq!(out.swap_stress_proposal, dec!(12.18));
    assert_eq!(out.stressed_risk, dec!(168.19275));
    assert_eq!(out.decision, RiskDecision::Allow, "{:?}", out.reason_codes);
    assert_eq!(out.lot_size, dec!(0.29));
    assert_eq!(out.aggregate_stress_used, dec!(194.66515));
}

#[test]
fn swap_nights_clusters_and_horizon_helpers() {
    assert_eq!(nights_over_horizon(0), 1);
    assert_eq!(nights_over_horizon(-1), 1);
    assert_eq!(nights_over_horizon(1), 1);
    assert_eq!(nights_over_horizon(86_400), 1);
    assert_eq!(nights_over_horizon(86_401), 2);
    assert_eq!(nights_over_horizon(36 * 3_600), 2);

    // FX pair belongs to both base and quote clusters; crypto is one cluster.
    assert_eq!(
        cluster_keys_for(MarketClass::Forex, Some("EUR"), "USD"),
        vec!["EUR".to_string(), "USD".to_string()]
    );
    assert_eq!(
        cluster_keys_for(MarketClass::Crypto, Some("BTC"), "USDT"),
        vec!["CRYPTO".to_string()]
    );

    // Debit swap only: long -7 -> 7/lot/night debit; short +2 credit -> 0 debit.
    let cm = cost_model();
    assert_eq!(swap_debit_per_lot_per_night(&cm, Direction::Long), dec!(7));
    assert_eq!(swap_debit_per_lot_per_night(&cm, Direction::Short), dec!(0));
    assert_eq!(
        swap_stress_per_lot(&cm, Direction::Long, 36 * 3_600, dec!(0.5), dec!(1)),
        dec!(42)
    );
    // Config multipliers: Wed = 3, Sat = Sun = 0, other days 1 -> 7 charges per week.
    assert_eq!(worst_case_swap_charges(&cm, 0), dec!(0));
    assert_eq!(worst_case_swap_charges(&cm, 1), dec!(3));
    assert_eq!(worst_case_swap_charges(&cm, 2), dec!(4));
    assert_eq!(worst_case_swap_charges(&cm, 7), dec!(7));
    assert_eq!(worst_case_swap_charges(&cm, 8), dec!(10));
}

/// Gap profile loader / mode validation (F-75, OD-22e) at the config boundary.
#[test]
fn gap_profile_v2_loader_round_trip_and_validation() {
    let base = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0030)))],
    );
    let toml_text = crate::gapcal::render_gap_profile_v2_toml(&base);
    let loaded = load_gap_profile_v2_from_str(&toml_text).expect("rendered profile must load");
    assert_eq!(loaded.version, base.version);
    assert_eq!(loaded.sha256.len(), 64);
    assert_eq!(
        loaded.instruments[0]
            .intra_session
            .as_ref()
            .unwrap()
            .p99_price,
        dec!(0.0020)
    );
    assert_eq!(
        loaded.instruments[0]
            .cross_close
            .as_ref()
            .unwrap()
            .p99_price,
        dec!(0.0030)
    );
}

/// OD-22c: two valid profiles both applicable to the instrument -> use the LARGEST G, never
/// the sum and never the smallest. Mutation M3 (sum / smallest) fails here.
#[test]
fn two_applicable_profiles_use_largest_gap_not_sum_or_smallest() {
    let r = rules();
    let cm = cost_model();
    let low = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020)))],
    );
    let high = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0050)), Some(dec!(0.0050)))],
    );
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        usd_account(dec!(10_000)),
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    );
    // Order independence: low-first and high-first must both select 0.0050.
    for profiles in [vec![low.clone(), high.clone()], vec![high, low]] {
        let out = eval(&req, &r, &cm, &profiles, &[]);
        assert_eq!(out.proposal_gap_price, Some(dec!(0.0050)));
        assert_eq!(out.decision, RiskDecision::Reduce);
        assert_eq!(out.lot_size, dec!(0.23));
    }
}

/// Gate C sanity on the committed calibrated v0.2 profile (OD-22e, K-41, P0B-14):
/// 7 majors, both groups >= 100 observations, all prices on the point_digits grid,
/// cross-close G > intra-session G for every instrument, production mode accepts it,
/// retrospective use before `recorded_at` carries K-41 disclosure, and contemporaneous
/// use after `recorded_at` does not.
#[test]
fn committed_calibrated_gap_profile_is_production_ready_and_cross_close_exceeds_intra() {
    let toml_text = include_str!("../../../../config/gap_profile.exness_fx_h1_v0_2.toml");
    let profile = load_gap_profile_v2_from_str(toml_text)
        .expect("committed calibrated gap profile must load");
    assert_eq!(
        profile.version,
        aiges_domain::config::GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION
    );
    assert_eq!(
        profile.status,
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22
    );
    assert_eq!(profile.quantile, dec!(0.99));
    assert_eq!(profile.min_observations, 100);
    assert_eq!(profile.instruments.len(), 7);
    assert_eq!(profile.sha256.len(), 64);
    assert_eq!(
        profile.data_cutoff,
        utc_from_text("2026-12-18T22:00:00Z").unwrap()
    );
    for inst in &profile.instruments {
        let intra = inst
            .intra_session
            .as_ref()
            .unwrap_or_else(|| panic!("{} intra missing", inst.canonical_instrument));
        let cross = inst
            .cross_close
            .as_ref()
            .unwrap_or_else(|| panic!("{} cross missing", inst.canonical_instrument));
        assert!(intra.observations >= 100, "{}", inst.canonical_instrument);
        assert!(cross.observations >= 100, "{}", inst.canonical_instrument);
        for price in [
            intra.p50_price,
            intra.p95_price,
            intra.p99_price,
            intra.max_price,
            cross.p50_price,
            cross.p95_price,
            cross.p99_price,
            cross.max_price,
        ] {
            assert!(
                price.normalize().scale() <= inst.point_digits,
                "{} price {price} exceeds {} digits",
                inst.canonical_instrument,
                inst.point_digits
            );
        }
        assert!(
            cross.gap() > intra.gap(),
            "{} cross-close G {} must exceed intra-session G {}",
            inst.canonical_instrument,
            cross.gap(),
            intra.gap()
        );
    }

    let r = rules();
    let cm = cost_model();
    // Retrospective call inside [valid_from, valid_to) and fx_calendar() (before recorded_at).
    let at_retro = utc_from_text("2026-12-21T12:00:00Z").unwrap();
    assert!(profile.recorded_at > at_retro);
    let req = request_with(
        proposal_with(long_proposal_at("EURUSD", at_retro), eurusd_spec(), 900),
        usd_account(dec!(10_000)),
        at_retro.date_naive(),
    );
    let out = evaluate_portfolio_risk(
        &req,
        &r,
        &one_model(&req, &cm),
        std::slice::from_ref(&profile),
        &[fx_calendar()],
        &[],
        GapProfileAccessMode::Production,
    )
    .expect("calibrated profile must be accepted retrospectively on production path (K-41)");
    assert_eq!(out.proposal_gap_condition, Some(GapCondition::IntraSession));
    assert_eq!(out.proposal_gap_price, Some(dec!(0.00023)));
    assert_eq!(out.decision, RiskDecision::Allow, "{:?}", out.reason_codes);
    assert_eq!(out.lot_size, dec!(0.29));
    assert!(out.retrospective_gap_profile_used);
    assert_eq!(
        out.retrospective_gap_profile_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    assert_eq!(out.gap_profile_refs.len(), 1);
    assert!(out.gap_profile_refs[0].retrospective);
    assert_eq!(out.gap_profile_refs[0].recorded_at, profile.recorded_at);
    assert_eq!(out.gap_profile_refs[0].data_cutoff, profile.data_cutoff);

    // Contemporaneous call after recorded_at carries NO retrospective label.
    let at_contemp = profile.recorded_at + Duration::hours(1);
    let req_contemp = request_with(
        proposal_with(long_proposal_at("EURUSD", at_contemp), eurusd_spec(), 900),
        usd_account(dec!(10_000)),
        at_contemp.date_naive(),
    );
    let out_contemp = evaluate_portfolio_risk(
        &req_contemp,
        &r,
        &one_model(&req_contemp, &cm),
        std::slice::from_ref(&profile),
        &[],
        &[],
        GapProfileAccessMode::Production,
    )
    .expect("calibrated profile must be accepted contemporaneously on production path");
    assert_eq!(
        out_contemp.proposal_gap_condition,
        Some(GapCondition::CrossClose)
    );
    assert_eq!(out_contemp.proposal_gap_price, Some(dec!(0.00635)));
    assert!(!out_contemp.retrospective_gap_profile_used);
    assert_eq!(out_contemp.retrospective_gap_profile_label, None);
    assert_eq!(out_contemp.gap_profile_refs.len(), 1);
    assert!(!out_contemp.gap_profile_refs[0].retrospective);
    assert_eq!(out_contemp.gap_profile_refs[0].retrospective_label, None);
}

// ---------------------------------------------------------------------------
// Auditor PR #70: fail-open paths on open positions and the daily anchor.
// ---------------------------------------------------------------------------

fn audit_request(pos: OpenPositionRisk) -> PortfolioRiskRequest {
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![pos];
    request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
        acct,
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
    )
}

fn audit_position(sl: Option<Decimal>, horizon: i64) -> OpenPositionRisk {
    open_long(
        "AUDUSD",
        "AUD",
        "USD",
        dec!(0.10),
        dec!(0.6600),
        dec!(0.6599),
        dec!(0.6601),
        sl,
        horizon,
    )
}

/// An SL that is zero (MT5 "no SL") or already on the winning side of the current price
/// cannot protect the position: it is unconfirmed (OD-23c), never "zero exposure".
#[test]
fn audit_invalid_or_breached_sl_is_treated_as_unconfirmed() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let mut short_zero_sl = audit_position(Some(Decimal::ZERO), 3_600);
    short_zero_sl.direction = Direction::Short;
    let mut short_breached = audit_position(Some(dec!(0.6500)), 3_600);
    short_breached.direction = Direction::Short;
    let cases = [
        ("long sl=0", audit_position(Some(Decimal::ZERO), 3_600)),
        ("short sl=0", short_zero_sl),
        ("long breached", audit_position(Some(dec!(0.6700)), 3_600)),
        ("short breached", short_breached),
    ];
    for (label, pos) in cases {
        let out = eval(&audit_request(pos), &r, &cm, &profiles, &[]);
        assert_eq!(out.decision, RiskDecision::Halt, "{label}");
        assert_eq!(
            out.reason_codes,
            vec![REASON_OPEN_POSITION_SL_MISSING.to_string()],
            "{label}"
        );
        assert!(out.open_positions[0].sl_missing, "{label}");
        assert_eq!(
            out.open_positions[0].forward_exposure,
            out.open_positions[0].notional_now * r.missing_sl_exposure_stress_factor,
            "{label}"
        );
    }
    // Control: a valid SL on the losing side still lets the account trade.
    let ok = eval(
        &audit_request(audit_position(Some(dec!(0.6590)), 3_600)),
        &r,
        &cm,
        &profiles,
        &[],
    );
    assert_ne!(ok.decision, RiskDecision::Halt);
}

/// Invalid lot/contract/price on an open position must block the account, not count as 0.
#[test]
fn audit_invalid_open_position_inputs_halt_the_account() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let valid = audit_position(Some(dec!(0.6590)), 3_600);
    let mut zero_lot = valid.clone();
    zero_lot.lot_size = Decimal::ZERO;
    let mut negative_lot = valid.clone();
    negative_lot.lot_size = dec!(-0.10);
    let mut zero_contract = valid.clone();
    zero_contract.contract_size = Decimal::ZERO;
    let mut no_price = valid;
    no_price.current_bid = Decimal::ZERO;
    for (label, pos) in [
        ("zero lot", zero_lot),
        ("negative lot", negative_lot),
        ("zero contract", zero_contract),
        ("no price", no_price),
    ] {
        let out = eval(&audit_request(pos), &r, &cm, &profiles, &[]);
        assert_eq!(out.decision, RiskDecision::Halt, "{label}");
        assert_eq!(out.lot_size, Decimal::ZERO, "{label}");
    }
}

/// A non-positive horizon is unknown/overdue: use the conservative cross-close G.
#[test]
fn audit_non_positive_horizon_uses_cross_close_gap() {
    let t = utc_from_text("2026-12-17T10:00:00Z").unwrap();
    let cals = [fx_calendar()];
    assert!(!horizon_crosses_market_closure(t, 3_600, &cals));
    assert!(horizon_crosses_market_closure(t, 0, &cals));
    assert!(horizon_crosses_market_closure(t, -60, &cals));
}

/// A stale (or future) day-start anchor must not silently forgive today's loss.
#[test]
fn audit_stale_daily_anchor_halts_until_the_caller_rolls_it() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for day in [19, 21] {
        let mut acct = usd_account(dec!(9_000));
        acct.equity_day_start = dec!(10_000);
        let req = request_with(
            proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
            acct,
            NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
        );
        let out = eval(&req, &r, &cm, &profiles, &[]);
        assert_eq!(out.decision, RiskDecision::Halt, "anchor day {day}");
        assert_eq!(
            out.reason_codes,
            vec![REASON_DAILY_ANCHOR_STALE.to_string()],
            "anchor day {day}"
        );
    }
}

/// Short side by hand. Open short AUDUSD 0.10 lot, ask 0.6601, SL 0.6620, G 0.0025:
/// forward 0.0019 * 10,000 = 19 + exit cost (3.31 + 3.50 + 10.00) * 0.1 = 20.681;
/// stressed exit 0.6645: 0.0044 * 10,000 = 44 + (3.3225 + 3.50 + 10.00) * 0.1 = 45.68225.
/// Short proposal: SL 1.1030, G 0.0020 -> 500 + 19 + 19.025 = 538.025 per lot * 0.29.
/// Short swap is a credit (+2), so it never reduces or adds stressed risk.
#[test]
fn audit_short_side_open_position_and_proposal_match_hand_calculation() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let mut pos = audit_position(Some(dec!(0.6620)), 3_600);
    pos.direction = Direction::Short;
    let mut req = audit_request(pos);
    let p = &mut req.proposal.tier1;
    p.direction = Direction::Short;
    p.stop_loss = dec!(1.1030);
    p.take_profit = Some(dec!(1.0940));
    let out = eval(&req, &r, &cm, &profiles, &[]);
    assert_eq!(out.decision, RiskDecision::Allow, "{:?}", out.reasons);
    assert_eq!(out.open_positions[0].forward_exposure, dec!(20.681));
    assert_eq!(out.open_positions[0].stressed_exposure, dec!(45.68225));
    assert_eq!(out.lot_size, dec!(0.29));
    assert_eq!(out.stressed_risk, dec!(156.02725));
}

/// An open position that cannot be converted to the account currency blocks the account.
#[test]
fn audit_open_position_without_fx_rate_halts() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let mut pos = audit_position(Some(dec!(0.6590)), 3_600);
    pos.quote_currency = "CAD".to_string();
    let out = eval(&audit_request(pos), &r, &cm, &profiles, &[]);
    assert_eq!(out.decision, RiskDecision::Halt);
    assert_eq!(
        out.reason_codes,
        vec![REASON_FX_CONVERSION_UNAVAILABLE.to_string()]
    );
}

/// Open stressed exposure consumes the 6% portfolio budget (600): AUDUSD with G 0.045 uses
/// 459 + 1.67 + 3.15 swap ~ 463.8, leaving ~136.2 / 569.475 per lot -> 0.23 lot.
#[test]
fn audit_open_stress_reduces_the_new_proposal() {
    let (r, cm) = (rules(), cost_model());
    let profiles = vec![profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![
            inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))),
            inst("AUDUSD", Some(dec!(0.045)), Some(dec!(0.045))),
        ],
    )];
    let req = audit_request(audit_position(Some(dec!(0.6590)), 3_600));
    let out = eval(&req, &r, &cm, &profiles, &[]);
    assert_eq!(out.decision, RiskDecision::Reduce, "{:?}", out.reasons);
    assert_eq!(out.lot_size, dec!(0.23));
    assert_eq!(
        out.reason_codes,
        vec![REASON_REDUCED_BY_STRESSED_AGGREGATE.to_string()]
    );
    assert!(out.aggregate_stress_used <= dec!(600));
}

// ---------------------------------------------------------------------------
// Phase audit P0 (23 Dec 2026), findings AUD-P0-RISK-01..14.
// ---------------------------------------------------------------------------

fn dec20() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
}

fn fx_quote(base: &str, quote: &str, rate: Decimal) -> FxRateQuote {
    FxRateQuote {
        base_currency: base.to_string(),
        quote_currency: quote.to_string(),
        rate,
        as_of_utc: decision_time() - Duration::seconds(30),
        max_age_seconds: 60,
        source: "test".to_string(),
    }
}

fn calibrated(instruments: Vec<GapProfileInstrumentV2>) -> Vec<GapProfileConfigV2> {
    vec![profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        instruments,
    )]
}

fn eval_full(
    req: &PortfolioRiskRequest,
    models: &CostModels,
    profiles: &[GapProfileConfigV2],
    fx: &[FxRateQuote],
) -> PortfolioRiskAssessment {
    evaluate_portfolio_risk(
        req,
        &rules(),
        models,
        profiles,
        &[],
        fx,
        GapProfileAccessMode::Production,
    )
    .unwrap()
}

fn halts_with(out: &PortfolioRiskAssessment, code: &str) {
    assert_eq!(out.decision, RiskDecision::Halt, "{:?}", out.reasons);
    assert_eq!(out.reason_codes, vec![code.to_string()]);
    assert_eq!(out.lot_size, Decimal::ZERO);
}

/// RISK-01: a stop that was hit stays hit for the day after equity recovers, for both
/// levels, and is cleared only by a new trading day.
#[test]
fn aud_daily_stops_latch_until_the_next_trading_day() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let run = |equity: Decimal, stop: DailyStopState| {
        let mut acct = usd_account(equity);
        acct.equity_day_start = dec!(10_000);
        let mut req = request_with(
            proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
            acct,
            dec20(),
        );
        req.daily_stop = stop;
        eval(&req, &r, &cm, &profiles, &[])
    };
    let hard = run(dec!(9_490), DailyStopState::new(dec20()));
    halts_with(&hard, REASON_DAILY_LOSS_HARD_STOP);
    let mut after_hard = hard.daily_loss.stop_state;
    after_hard.soft_stop_reopened_by_owner = true;
    let recovered = run(dec!(9_990), after_hard);
    halts_with(&recovered, REASON_DAILY_LOSS_HARD_STOP);
    assert!(recovered.daily_loss.stop_state.hard_stop_hit);

    let soft = run(dec!(9_700), DailyStopState::new(dec20()));
    halts_with(&soft, REASON_DAILY_LOSS_SOFT_STOP);
    let mut after_soft = soft.daily_loss.stop_state;
    assert!(!after_soft.hard_stop_hit);
    halts_with(&run(dec!(9_990), after_soft), REASON_DAILY_LOSS_SOFT_STOP);
    after_soft.soft_stop_reopened_by_owner = true;
    let reopened = run(dec!(9_990), after_soft);
    assert_eq!(reopened.decision, RiskDecision::Allow);
    // Reopening the soft stop does not disarm the hard stop.
    halts_with(
        &run(dec!(9_500), reopened.daily_loss.stop_state),
        REASON_DAILY_LOSS_HARD_STOP,
    );
    // No loss: nothing is latched.
    let calm = run(dec!(10_000), DailyStopState::new(dec20()));
    assert_eq!(calm.daily_loss.stop_state, DailyStopState::new(dec20()));
    assert_eq!(calm.decision, RiskDecision::Allow);
}

/// RISK-14: with an anchor from another day the loss is recorded as unknown, not zero.
#[test]
fn aud_stale_anchor_is_recorded_as_unknown() {
    let day = dec20().pred_opt().unwrap();
    let d = evaluate_daily_loss(
        day,
        dec!(10_000),
        decision_time(),
        dec!(9_000),
        &rules(),
        DailyStopState::new(day),
    );
    assert_eq!(d.status, DailyLossStatus::Unknown);
    assert_eq!((d.trading_day, d.equity_day_start), (day, dec!(10_000)));
    assert_eq!(d.remaining_hard_capacity, Decimal::ZERO);
    assert_eq!(d.reason_codes, vec![REASON_DAILY_ANCHOR_STALE.to_string()]);
    // The anchor alone is enough: a state already reset for today does not hide it.
    let d = evaluate_daily_loss(
        day,
        dec!(10_000),
        decision_time(),
        dec!(9_000),
        &rules(),
        DailyStopState::new(dec20()),
    );
    assert_eq!(d.status, DailyLossStatus::Unknown);
}

/// RISK-01 (verifier B1): yesterday's state, above all its reopen permission, never applies
/// today even when the caller rolled the equity anchor.
#[test]
fn aud_stop_state_of_another_day_halts() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for (hard, soft, reopened) in [
        (false, true, true),
        (false, true, false),
        (true, true, false),
        (false, false, false),
    ] {
        let mut acct = usd_account(dec!(9_650));
        acct.equity_day_start = dec!(10_000);
        let mut req = request_with(
            proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
            acct,
            dec20(),
        );
        req.daily_stop = DailyStopState {
            trading_day: dec20().pred_opt().unwrap(),
            hard_stop_hit: hard,
            soft_stop_hit: soft,
            soft_stop_reopened_by_owner: reopened,
        };
        let out = eval(&req, &r, &cm, &profiles, &[]);
        halts_with(&out, REASON_DAILY_ANCHOR_STALE);
        assert_eq!(out.daily_loss.status, DailyLossStatus::Unknown);
    }
}

/// Zero or negative day-start equity cannot be validated.
#[test]
fn aud_non_positive_day_start_equity_halts() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for start in [Decimal::ZERO, dec!(-1)] {
        let mut acct = usd_account(dec!(10_000));
        acct.equity_day_start = start;
        let req = request_with(
            proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
            acct,
            dec20(),
        );
        halts_with(
            &eval(&req, &r, &cm, &profiles, &[]),
            REASON_DAILY_LOSS_HARD_STOP,
        );
    }
}

/// RISK-02: an unknown/overdue horizon is charged like the shortest possible holding,
/// never less. AUDUSD long 0.10 lot: 7 * 3 (triple day) * 1.5 * 0.1 = 3.15.
#[test]
fn aud_non_positive_horizon_still_pays_swap() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for h in [-60, 0, 1] {
        let mut req = audit_request(audit_position(Some(dec!(0.6590)), h));
        req.proposal.max_holding_horizon_seconds = h;
        let out = eval(&req, &r, &cm, &profiles, &[]);
        assert_eq!(out.swap_stress_open_total, dec!(3.15), "h={h}");
        assert_eq!(out.swap_stress_proposal, dec!(31.5) * out.lot_size, "h={h}");
    }
}

/// RISK-03: each open position is charged with its own model; a missing model or a model for
/// another contract size blocks the account (or rejects the proposal).
#[test]
fn aud_open_positions_use_their_own_cost_model() {
    let profiles = calibrated(vec![
        inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))),
        inst("USDJPY", Some(dec!(0.30)), Some(dec!(0.30))),
    ]);
    let fx = [fx_quote("USD", "JPY", dec!(155))];
    let mut pos = open_long(
        "USDJPY",
        "USD",
        "JPY",
        dec!(0.10),
        dec!(155.00),
        dec!(155.000),
        dec!(155.010),
        Some(dec!(155.310)),
        3_600,
    );
    pos.direction = Direction::Short;
    let req = audit_request(pos);
    let mut jpy = cost_model();
    let SwapCostModel::PerNight {
        short_per_lot_per_night,
        ..
    } = &mut jpy.swap
    else {
        panic!("fx model has swap");
    };
    *short_per_lot_per_night = dec!(-9);
    let mut models = CostModels::from([
        ("EURUSD".to_string(), cost_model()),
        ("usdjpy".to_string(), jpy.clone()),
    ]);
    let out = eval_full(&req, &models, &profiles, &fx);
    // 9 * 3 * 1.5 * 0.1; the EURUSD model would give a credit and therefore 0.
    assert_eq!(out.swap_stress_open_total, dec!(4.05));
    // Values are converted from JPY: 0.30 * 10,000 / 155, not 3,000.
    let p = &out.open_positions[0];
    assert_eq!(p.notional_now.round_dp(2), dec!(10_000.65));
    let expected = (dec!(0.30) * dec!(10_000)
        + dec!(155.31) * dec!(10_000) * dec!(0.00005)
        + dec!(0.005) * dec!(10_000))
        / dec!(155)
        + dec!(0.35);
    assert_eq!(p.forward_exposure.round_dp(6), expected.round_dp(6));
    let expected_stress = (dec!(0.60) * dec!(10_000)
        + dec!(155.61) * dec!(10_000) * dec!(0.00005)
        + dec!(0.005) * dec!(10_000))
        / dec!(155)
        + dec!(0.35)
        + dec!(4.05);
    assert_eq!(p.stressed_exposure.round_dp(6), expected_stress.round_dp(6));

    jpy.contract_size = dec!(1);
    models.insert("usdjpy".to_string(), jpy);
    halts_with(
        &eval_full(&req, &models, &profiles, &fx),
        REASON_COST_MODEL_UNAVAILABLE,
    );
    // Two models for one instrument: neither is chosen silently.
    models.insert("usdjpy".to_string(), cost_model());
    models.insert("USDJPY".to_string(), cost_model());
    halts_with(
        &eval_full(&req, &models, &profiles, &fx),
        REASON_COST_MODEL_UNAVAILABLE,
    );
    models.remove("USDJPY");
    models.remove("usdjpy");
    halts_with(
        &eval_full(&req, &models, &profiles, &fx),
        REASON_COST_MODEL_UNAVAILABLE,
    );
    let mut alone = req;
    alone.account.open_positions.clear();
    let out = eval_full(&alone, &CostModels::new(), &profiles, &fx);
    assert_eq!(out.decision, RiskDecision::Reject);
    assert_eq!(
        out.reason_codes,
        vec![REASON_COST_MODEL_UNAVAILABLE.to_string()]
    );
}

/// RISK-04: a forex pair without its base currency cannot be put in both clusters.
#[test]
fn aud_forex_without_base_currency_fails_closed() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for base in [None, Some("  ".to_string())] {
        let mut pos = audit_position(Some(dec!(0.6590)), 3_600);
        pos.base_currency = base.clone();
        halts_with(
            &eval(&audit_request(pos), &r, &cm, &profiles, &[]),
            REASON_INVALID_OPEN_POSITION_INPUTS,
        );
        let mut pos = audit_position(Some(dec!(0.6590)), 3_600);
        pos.quote_currency = " ".to_string();
        halts_with(
            &eval(&audit_request(pos), &r, &cm, &profiles, &[]),
            REASON_INVALID_OPEN_POSITION_INPUTS,
        );
        let mut req = audit_request(audit_position(Some(dec!(0.6590)), 3_600));
        req.proposal.spec.base_currency = base;
        assert_eq!(
            eval(&req, &r, &cm, &profiles, &[]).decision,
            RiskDecision::Reject
        );
    }
}

/// RISK-05: old or future-dated account and quote data block the account; the exact maximum
/// age is still accepted.
#[test]
fn aud_stale_snapshots_and_quotes_halt() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    for (age, ok) in [(0, true), (60, true), (61, false), (-1, false)] {
        let at = decision_time() - Duration::seconds(age);
        let mut req = audit_request(audit_position(Some(dec!(0.6590)), 3_600));
        req.account.as_of_utc = at;
        let out = eval(&req, &r, &cm, &profiles, &[]);
        if ok {
            assert_eq!(out.decision, RiskDecision::Allow, "age {age}");
        } else {
            halts_with(&out, REASON_ACCOUNT_SNAPSHOT_STALE);
        }
        let mut req = audit_request(audit_position(Some(dec!(0.6590)), 3_600));
        req.account.open_positions[0].quote_as_of_utc = at;
        let out = eval(&req, &r, &cm, &profiles, &[]);
        if ok {
            assert_eq!(out.decision, RiskDecision::Allow, "quote age {age}");
        } else {
            halts_with(&out, REASON_INVALID_OPEN_POSITION_INPUTS);
        }
    }
}

/// Age limits at the extremes: no overflow, a negative limit is never fresh, and old equity
/// does not latch today's stop.
#[test]
fn aud_snapshot_age_limits_and_no_latch_from_old_equity() {
    let t = decision_time();
    assert!(is_fresh(t, i64::MAX, t));
    assert!(is_fresh(t, 0, t));
    assert!(!is_fresh(t, -1, t));
    assert!(!is_fresh(t - Duration::milliseconds(60_001), 60, t));
    let mut acct = usd_account(dec!(9_000));
    acct.equity_day_start = dec!(10_000);
    let mut req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
        acct,
        dec20(),
    );
    req.account.as_of_utc = t - Duration::seconds(3_600);
    let out = eval(&req, &rules(), &cost_model(), &[default_profile()], &[]);
    halts_with(&out, REASON_ACCOUNT_SNAPSHOT_STALE);
    assert_eq!(out.daily_loss.stop_state, req.daily_stop);
}

/// RISK-08: a zero spread is a valid quote; crossed or missing quotes give a structured HALT.
#[test]
fn aud_zero_spread_is_valid_and_bad_quotes_halt() {
    let (r, cm, profiles) = (rules(), cost_model(), vec![default_profile()]);
    let run = |bid: Decimal, ask: Decimal, dir: Direction| {
        let mut pos = audit_position(Some(dec!(0.6590)), 3_600);
        if dir == Direction::Short {
            pos.stop_loss = Some(dec!(0.6620));
        }
        pos.direction = dir;
        pos.current_bid = bid;
        pos.current_ask = ask;
        eval(&audit_request(pos), &r, &cm, &profiles, &[])
    };
    for dir in [Direction::Long, Direction::Short] {
        let ok = run(dec!(0.6600), dec!(0.6600), dir);
        assert_eq!(ok.decision, RiskDecision::Allow, "{:?}", ok.reasons);
        for (bid, ask) in [
            (dec!(0.6601), dec!(0.6600)),
            (dec!(0.6600), Decimal::ZERO),
            (Decimal::ZERO, dec!(0.6600)),
        ] {
            halts_with(&run(bid, ask, dir), REASON_INVALID_OPEN_POSITION_INPUTS);
        }
    }
}

/// RISK-09: a proposal and a spec of different instruments never pass.
#[test]
fn aud_proposal_and_spec_instrument_must_match() {
    let req = request_with(
        proposal_with(eurusd_proposal(), fx_spec("GBPUSD", "GBP", "USD"), 3_600),
        usd_account(dec!(10_000)),
        dec20(),
    );
    let out = eval(&req, &rules(), &cost_model(), &[default_profile()], &[]);
    assert_eq!(out.decision, RiskDecision::Reject);
}

/// RISK-10 + K-41: a v0.2 profile is valid iff `data_cutoff <= valid_from <= t < valid_to`;
/// a profile recorded after `t` is accepted with the mandatory K-41 retrospective label.
#[test]
fn aud_gap_profile_validity_window_is_half_open() {
    let t = decision_time();
    let run_out = |edit: &dyn Fn(&mut GapProfileConfigV2)| {
        let mut p = default_profile();
        edit(&mut p);
        let req = request_with(
            proposal_with(eurusd_proposal(), eurusd_spec(), 3_600),
            usd_account(dec!(10_000)),
            dec20(),
        );
        eval(&req, &rules(), &cost_model(), &[p], &[])
    };
    let run = |edit: &dyn Fn(&mut GapProfileConfigV2)| run_out(edit).decision;
    assert_eq!(run(&|p| p.valid_to = t), RiskDecision::Reject);
    assert_eq!(
        run(&|p| p.valid_to = t + Duration::seconds(1)),
        RiskDecision::Allow
    );
    let v1 = GapProfileConfig {
        version: "v1".to_string(),
        sha256: "b".repeat(64),
        status: "test".to_string(),
        valid_from: t,
        valid_to: t + Duration::seconds(1),
        recorded_at: t,
        instruments: vec![GapProfileEntry {
            canonical_instrument: "EURUSD".to_string(),
            gap_price: dec!(0.0020),
            methodology: "test".to_string(),
        }],
    };
    assert!(v1.gap_for("EURUSD", t).is_some());
    assert!(v1.gap_for("EURUSD", v1.valid_to).is_none());
    assert_eq!(run(&|p| p.valid_from = t), RiskDecision::Allow);
    assert_eq!(
        run(&|p| p.valid_from = t + Duration::seconds(1)),
        RiskDecision::Reject
    );
    assert_eq!(
        run(&|p| p.data_cutoff = p.valid_from + Duration::seconds(1)),
        RiskDecision::Reject
    );
    // K-41: recorded_at > decision_time is permitted inside [valid_from, valid_to)
    // and MUST carry the exact retrospective disclosure label and timestamps.
    let later = t + Duration::seconds(1);
    let retro_out = run_out(&|p| p.recorded_at = later);
    assert_eq!(retro_out.decision, RiskDecision::Allow);
    assert!(retro_out.retrospective_gap_profile_used);
    assert_eq!(
        retro_out.retrospective_gap_profile_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    assert_eq!(retro_out.gap_profile_refs[0].recorded_at, later);
    assert_eq!(
        retro_out.gap_profile_refs[0].data_cutoff,
        utc_from_text("2026-12-01T00:00:00Z").unwrap()
    );
}

/// RISK-11: the calibrated status needs quantile 0.99 and at least 100 observations.
#[test]
fn aud_loader_rejects_weak_calibrated_profiles() {
    let good = include_str!("../../../../config/gap_profile.exness_fx_h1_v0_2.toml");
    assert!(load_gap_profile_v2_from_str(good).is_ok());
    for (from, to) in [
        ("quantile = \"0.99\"", "quantile = \"0.95\""),
        ("min_observations = 100", "min_observations = 99"),
    ] {
        assert!(good.contains(from));
        assert!(load_gap_profile_v2_from_str(&good.replace(from, to)).is_err());
    }
}

/// RISK-12: two quotes with one timestamp give the same (larger) rate in either order.
#[test]
fn aud_fx_tie_does_not_depend_on_order() {
    let (a, b) = (
        fx_quote("USD", "IDR", dec!(16_000)),
        fx_quote("USD", "IDR", dec!(17_000)),
    );
    for quotes in [[a.clone(), b.clone()], [b, a]] {
        let (rate, _) = resolve_fx_rate("USD", "IDR", decision_time(), &quotes).unwrap();
        assert_eq!(rate, dec!(17_000));
    }
}

/// RISK-13: a missing rate for the cost model currency leaves the position unpriced: HALT.
#[test]
fn aud_missing_cost_model_fx_on_open_position_halts() {
    let mut pos = audit_position(Some(dec!(0.6590)), 3_600);
    pos.quote_currency = "EUR".to_string();
    let mut req = audit_request(pos);
    req.account.account_currency = "EUR".to_string();
    let models = one_model(&req, &cost_model());
    halts_with(
        &eval_full(&req, &models, &[default_profile()], &[]),
        REASON_FX_CONVERSION_UNAVAILABLE,
    );
}

/// Calendars recorded after the decision are not usable, and non-UTC sessions are not read as
/// UTC: both fall back to the conservative cross-close result.
#[test]
fn aud_calendar_from_the_future_or_in_local_time_is_conservative() {
    let t = utc_from_text("2026-12-17T10:00:00Z").unwrap();
    assert!(!horizon_crosses_market_closure(t, 3_600, &[fx_calendar()]));
    let mut future = fx_calendar();
    future.recorded_at = t + Duration::seconds(1);
    assert!(horizon_crosses_market_closure(t, 3_600, &[future]));
    let mut local = fx_calendar();
    for d in &mut local.days {
        for s in &mut d.sessions {
            s.timezone = "America/New_York".to_string();
        }
    }
    assert!(horizon_crosses_market_closure(t, 3_600, &[local]));
}

/// P0B-14 (Kriteria 7, M13, M14, K-41): retrospective flag and exact label are computed from
/// timestamps on EffectiveGap, GapProfileRef, PositionRiskBreakdown, and PortfolioRiskAssessment
/// (including open-position-only retrospective use and Halt/Reject paths).
#[test]
fn p0b14_retrospective_label_follows_recorded_at_on_every_risk_output() {
    let t = decision_time();
    let cutoff = utc_from_text("2026-12-01T00:00:00Z").unwrap();
    let retro_recorded = t + Duration::days(6);

    // 1. Profile created AFTER decision_time -> retrospective = true + exact label + timestamps.
    let mut retro_eur = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020)))],
    );
    retro_eur.recorded_at = retro_recorded;

    let mut contemp_gbp = profile_with(
        aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("GBPUSD", Some(dec!(0.0030)), Some(dec!(0.0030)))],
    );
    contemp_gbp.recorded_at = t; // recorded_at == decision_time -> NOT retrospective

    let eff_retro = select_effective_gap(
        "EURUSD",
        t,
        0,
        None,
        &[],
        std::slice::from_ref(&retro_eur),
        GapProfileAccessMode::Production,
    )
    .unwrap()
    .unwrap();
    assert!(eff_retro.retrospective);
    assert_eq!(
        eff_retro.retrospective_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    assert_eq!(eff_retro.profile_recorded_at, retro_recorded);
    assert_eq!(eff_retro.profile_data_cutoff, cutoff);

    let eff_contemp = select_effective_gap(
        "GBPUSD",
        t,
        0,
        None,
        &[],
        std::slice::from_ref(&contemp_gbp),
        GapProfileAccessMode::Production,
    )
    .unwrap()
    .unwrap();
    assert!(!eff_contemp.retrospective);
    assert_eq!(eff_contemp.retrospective_label, None);
    assert_eq!(eff_contemp.profile_recorded_at, t);
    assert_eq!(eff_contemp.profile_data_cutoff, cutoff);

    // Open position uses retrospective profile while proposal uses contemporaneous profile:
    // PositionRiskBreakdown and top-level PortfolioRiskAssessment must both carry the label,
    // while the GBPUSD ref remains non-retrospective.
    let mut acct = usd_account(dec!(10_000));
    acct.open_positions = vec![open_long(
        "EURUSD",
        "EUR",
        "USD",
        dec!(0.02),
        dec!(1.10000),
        dec!(1.09900),
        dec!(1.09920),
        Some(dec!(1.09500)),
        0,
    )];
    let req = request_with(
        proposal_with(
            long_proposal_at("GBPUSD", t),
            fx_spec("GBPUSD", "GBP", "USD"),
            0,
        ),
        acct,
        dec20(),
    );
    let mut models = CostModels::new();
    models.insert("EURUSD".to_string(), cost_model());
    models.insert("GBPUSD".to_string(), cost_model());
    let out = evaluate_portfolio_risk(
        &req,
        &rules(),
        &models,
        &[retro_eur.clone(), contemp_gbp.clone()],
        &[],
        &[],
        GapProfileAccessMode::Production,
    )
    .unwrap();
    assert_eq!(out.open_positions.len(), 1);
    let pos_bd = &out.open_positions[0];
    assert!(pos_bd.gap_profile_retrospective);
    assert_eq!(
        pos_bd.gap_profile_retrospective_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    assert_eq!(pos_bd.gap_profile_recorded_at, Some(retro_recorded));
    assert_eq!(pos_bd.gap_profile_data_cutoff, Some(cutoff));
    assert!(out.retrospective_gap_profile_used);
    assert_eq!(
        out.retrospective_gap_profile_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    let eur_ref = out
        .gap_profile_refs
        .iter()
        .find(|r| r.recorded_at == retro_recorded)
        .expect("retrospective EURUSD ref must be present");
    assert!(eur_ref.retrospective);
    assert_eq!(
        eur_ref.retrospective_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
    let gbp_ref = out
        .gap_profile_refs
        .iter()
        .find(|r| r.recorded_at == t)
        .expect("contemporaneous GBPUSD ref must be present");
    assert!(!gbp_ref.retrospective);
    assert_eq!(gbp_ref.retrospective_label, None);

    // 2. All profiles contemporaneous (recorded_at < decision_time and == decision_time) -> NO label.
    let mut earlier_eur = retro_eur.clone();
    earlier_eur.recorded_at = t - Duration::seconds(1);
    let out_clean = evaluate_portfolio_risk(
        &req,
        &rules(),
        &models,
        &[earlier_eur, contemp_gbp],
        &[],
        &[],
        GapProfileAccessMode::Production,
    )
    .unwrap();
    assert!(!out_clean.open_positions[0].gap_profile_retrospective);
    assert_eq!(
        out_clean.open_positions[0].gap_profile_retrospective_label,
        None
    );
    assert!(!out_clean.retrospective_gap_profile_used);
    assert_eq!(out_clean.retrospective_gap_profile_label, None);
    assert!(out_clean.gap_profile_refs.iter().all(|r| !r.retrospective));

    // 3. Even on a Halt decision (missing SL on open position), retrospective disclosure is preserved.
    let mut halt_req = req.clone();
    halt_req.account.open_positions[0].stop_loss = None;
    let out_halt = evaluate_portfolio_risk(
        &halt_req,
        &rules(),
        &models,
        &[retro_eur],
        &[],
        &[],
        GapProfileAccessMode::Production,
    )
    .unwrap();
    assert_eq!(out_halt.decision, RiskDecision::Halt);
    assert!(out_halt.retrospective_gap_profile_used);
    assert_eq!(
        out_halt.retrospective_gap_profile_label.as_deref(),
        Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
    );
}

/// P0B-14-A1 (K-41, OD-22c): two profiles with the same G, one recorded after the decision.
/// The result and its retrospective label must not depend on the order of `gap_profiles`.
#[test]
fn a1_equal_gap_retrospective_label_does_not_depend_on_profile_order() {
    let t = decision_time();
    let contemp = default_profile();
    let mut retro = default_profile();
    retro.sha256 = "c".repeat(64);
    retro.recorded_at = t + Duration::days(6);
    let req = request_with(
        proposal_with(eurusd_proposal(), eurusd_spec(), 0),
        usd_account(dec!(10_000)),
        dec20(),
    );
    let run = |profiles: &[GapProfileConfigV2]| eval(&req, &rules(), &cost_model(), profiles, &[]);
    let a = run(&[contemp.clone(), retro.clone()]);
    let b = run(&[retro, contemp]);
    assert_eq!(a, b, "profile order changed the assessment");
    assert!(a.retrospective_gap_profile_used);

    // Same G and same recorded_at: only the content hash differs, order still must not matter.
    let first = default_profile();
    let mut second = default_profile();
    second.sha256 = "c".repeat(64);
    assert_eq!(
        run(&[first.clone(), second.clone()]),
        run(&[second, first]),
        "profile order changed the recorded provenance"
    );
}
