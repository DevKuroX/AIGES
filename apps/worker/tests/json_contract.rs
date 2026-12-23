use aiges_domain::{
    CandidateLifecycle, CohortSummary, Direction, EntryMode, ListingId, MarketContextSnapshot,
    MarketRegimeState, PreSignalSnapshot, ResearchCandidate, RiskAssessment, RiskDecision,
    SaksiCohort, SaksiOutcome, SaksiTradeResult, Symbol, Tier2Breakdown, Tier2PortfolioSnapshot,
    VenueSegment,
};
use chrono::NaiveDate;
use rust_decimal_macros::dec;
use serde_json::Value;

fn assert_decimal_string(value: &Value, field: &str, expected: &str) {
    let actual = value
        .get(field)
        .unwrap_or_else(|| panic!("missing JSON field {field}"));
    assert_eq!(
        actual,
        &Value::String(expected.to_string()),
        "{field} must serialize as a JSON string, got {actual}"
    );
}

fn assert_number(value: &Value, field: &str) {
    let actual = value
        .get(field)
        .unwrap_or_else(|| panic!("missing JSON field {field}"));
    assert!(
        actual.is_number(),
        "{field} must stay a JSON number, got {actual}"
    );
}

#[test]
fn worker_json_contract_keeps_decimal_money_as_strings_and_statistics_as_numbers() {
    // ingest-bei output: spot-check bar samples.
    let bar = aiges_storage::StoredBarSample {
        source_product: "idx_equity_eod_professional".to_string(),
        trade_date: "2021-01-04".to_string(),
        board: "MB".to_string(),
        ticker: "BBCA".to_string(),
        isin: None,
        open: Some(dec!(34100.5)),
        high: Some(dec!(34300.25)),
        low: Some(dec!(34000)),
        close: dec!(34200.125),
        volume: Some(1000),
        availability: None,
        availability_note: None,
        data_quality: "FRESH".to_string(),
    };
    let bar_json = serde_json::to_value(&bar).unwrap();
    assert_decimal_string(&bar_json, "open", "34100.5");
    assert_decimal_string(&bar_json, "high", "34300.25");
    assert_decimal_string(&bar_json, "low", "34000");
    assert_decimal_string(&bar_json, "close", "34200.125");
    assert_number(&bar_json, "volume");

    // run-research-baseline output: candidate prices and market context decimals.
    let candidate = ResearchCandidate {
        direction: Direction::Long,
        entry_mode: EntryMode::WaitLimitLevel,
        entry_price: dec!(34200.5),
        entry_zone_low: dec!(34175),
        entry_zone_high: dec!(34200.5),
        stop_loss: dec!(33500),
        take_profit_gross: dec!(35500),
        invalidation_condition: "close < SL".to_string(),
        expiry_bars: 5,
        valid_until: NaiveDate::from_ymd_opt(2021, 1, 11).unwrap(),
    };
    let candidate_json = serde_json::to_value(&candidate).unwrap();
    for (field, expected) in [
        ("entry_price", "34200.5"),
        ("entry_zone_low", "34175"),
        ("entry_zone_high", "34200.5"),
        ("stop_loss", "33500"),
        ("take_profit_gross", "35500"),
    ] {
        assert_decimal_string(&candidate_json, field, expected);
    }

    let context = MarketContextSnapshot {
        trade_date: NaiveDate::from_ymd_opt(2021, 2, 5).unwrap(),
        decision_time: aiges_domain::utc_from_text("2021-02-05T09:00:00Z").unwrap(),
        ihsg_close: Some(dec!(6150.25)),
        ihsg_sma: Some(dec!(6050.5)),
        ihsg_regime: MarketRegimeState::Uptrend,
        top_movers_derived: vec![],
        context_note: "contract".to_string(),
    };
    let context_json = serde_json::to_value(&context).unwrap();
    assert_decimal_string(&context_json, "ihsg_close", "6150.25");
    assert_decimal_string(&context_json, "ihsg_sma", "6050.5");

    let risk = RiskAssessment {
        risk_decision: RiskDecision::Allow,
        rules_version: "rules".to_string(),
        rules_sha256: "rules-sha".to_string(),
        cost_model_version: "cost".to_string(),
        cost_model_sha256: "cost-sha".to_string(),
        equity_idr: dec!(100_000_000),
        account_margin_cap_idr: dec!(30_000_000),
        allocated_capital_idr: dec!(27_200_000),
        margin_utilization_pct: dec!(0.272),
        max_trade_risk_budget_idr: dec!(1_000_000),
        planned_risk_idr: dec!(880_680),
        stressed_risk_idr: dec!(1_210_680),
        estimated_roundtrip_cost_idr: dec!(170_200),
        net_tp_idr: dec!(1_829_800),
        net_rr: dec!(2.07772),
        lot_size_calculated: dec!(8),
        shares_calculated: dec!(800),
        reasons: vec![],
    };
    let risk_json = serde_json::to_value(&risk).unwrap();
    for (field, expected) in [
        ("equity_idr", "100000000"),
        ("account_margin_cap_idr", "30000000"),
        ("allocated_capital_idr", "27200000"),
        ("margin_utilization_pct", "0.272"),
        ("max_trade_risk_budget_idr", "1000000"),
        ("planned_risk_idr", "880680"),
        ("stressed_risk_idr", "1210680"),
        ("estimated_roundtrip_cost_idr", "170200"),
        ("net_tp_idr", "1829800"),
        ("net_rr", "2.07772"),
        ("lot_size_calculated", "8"),
        ("shares_calculated", "800"),
    ] {
        assert_decimal_string(&risk_json, field, expected);
    }

    // run-saksi-shadow output: trade rows keep money as strings while R statistics stay numbers.
    let trade = SaksiTradeResult {
        signal_id: "sig-1".to_string(),
        cohort: SaksiCohort::PrimarySignalQuality,
        lifecycle_final: CandidateLifecycle::Closed,
        listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
        symbol: Symbol::new("BBCA").unwrap(),
        isin: None,
        segment: VenueSegment::new("MB").unwrap(),
        decision_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        evaluation_sequence: 1,
        pre_signal_snapshot: PreSignalSnapshot {
            recorder_pre_signal_available: false,
            evidence_limitation: None,
            bid: Some(dec!(34175)),
            ask: Some(dec!(34200)),
            spread_bps: Some(dec!(7.31)),
            last_price: Some(dec!(34175)),
            available_bars_count: 10,
            source_published_at: None,
            received_at: aiges_domain::utc_from_text("2021-01-04T10:00:00Z").unwrap(),
            instrument_state: "ACTIVE".to_string(),
            session_timezone: Some("Asia/Jakarta".to_string()),
            data_freshness: "FRESH".to_string(),
            engine_version: "engine".to_string(),
            pattern_id: "pattern".to_string(),
            pattern_version: "1".to_string(),
        },
        tier2_audit: None,
        entry_zone_low: dec!(34175),
        entry_zone_high: dec!(34200),
        stop_loss: dec!(33500),
        take_profit_gross: dec!(35500),
        fill_date: Some(NaiveDate::from_ymd_opt(2021, 1, 5).unwrap()),
        fill_price: Some(dec!(34200)),
        exit_date: Some(NaiveDate::from_ymd_opt(2021, 1, 8).unwrap()),
        exit_price: Some(dec!(35500)),
        outcome: SaksiOutcome::TakeProfitHit,
        is_ambiguous: false,
        stale_mark_price: None,
        exposure_retained_while_suspended: false,
        lots: dec!(8),
        shares: dec!(800),
        gross_pnl_idr: dec!(1_040_000),
        total_cost_idr: dec!(170_200),
        net_pnl_idr: dec!(869_800),
        planned_risk_idr: dec!(880_680),
        actual_simulated_risk_idr: dec!(880_680),
        r_multiple_net: Some(0.9876),
        mfe_r: Some(1.1),
        mae_r: Some(-0.2),
        bars_held: 3,
        audit_note: "contract".to_string(),
    };
    let trade_json = serde_json::to_value(&trade).unwrap();
    for (field, expected) in [
        ("entry_zone_low", "34175"),
        ("entry_zone_high", "34200"),
        ("stop_loss", "33500"),
        ("take_profit_gross", "35500"),
        ("fill_price", "34200"),
        ("exit_price", "35500"),
        ("lots", "8"),
        ("shares", "800"),
        ("gross_pnl_idr", "1040000"),
        ("total_cost_idr", "170200"),
        ("net_pnl_idr", "869800"),
        ("planned_risk_idr", "880680"),
        ("actual_simulated_risk_idr", "880680"),
    ] {
        assert_decimal_string(&trade_json, field, expected);
    }
    assert_decimal_string(&trade_json["pre_signal_snapshot"], "bid", "34175");
    assert_decimal_string(&trade_json["pre_signal_snapshot"], "spread_bps", "7.31");
    assert_number(&trade_json, "r_multiple_net");
    assert_number(&trade_json, "mfe_r");
    assert_number(&trade_json, "mae_r");

    let snapshot = Tier2PortfolioSnapshot {
        evaluation_sequence: 1,
        decision_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        decision_timestamp: None,
        equity_idr: dec!(100_000_000),
        open_positions_count: 0,
        max_concurrent_positions: 3,
        open_tickers: vec![],
        conflicting_ticker: None,
        allocated_capital_used_idr: dec!(0),
        allocated_capital_requested_idr: dec!(27_200_000),
        margin_cap_idr: dec!(30_000_000),
        realized_pnl_today_idr: dec!(0),
        floating_pnl_idr: dec!(0),
        daily_loss_pct: dec!(0),
        soft_daily_loss_pct: dec!(0.03),
        hard_daily_loss_pct: dec!(0.05),
    };
    let snapshot_json = serde_json::to_value(&snapshot).unwrap();
    for (field, expected) in [
        ("equity_idr", "100000000"),
        ("allocated_capital_used_idr", "0"),
        ("allocated_capital_requested_idr", "27200000"),
        ("margin_cap_idr", "30000000"),
        ("realized_pnl_today_idr", "0"),
        ("floating_pnl_idr", "0"),
        ("daily_loss_pct", "0"),
        ("soft_daily_loss_pct", "0.03"),
        ("hard_daily_loss_pct", "0.05"),
    ] {
        assert_decimal_string(&snapshot_json, field, expected);
    }

    let cohort = CohortSummary {
        cohort: SaksiCohort::PrimarySignalQuality,
        candidates_total: 10,
        filled_trades: 8,
        unfilled_expired: 1,
        skipped_portfolio_tier2: 1,
        tier2_breakdown: Tier2Breakdown::default(),
        tp_hits: 5,
        sl_hits: 3,
        ambiguous_conservative_sl_first: 0,
        gap_through_sl: 0,
        timeout_closes: 0,
        frozen_suspended_stale_mark: 0,
        pending_at_data_end: 0,
        open_at_data_end: 0,
        win_rate_closed_filled: Some(0.625),
        net_expectancy_r: Some(0.42),
        total_net_pnl_idr: dec!(1_234_567.89),
        total_cost_idr: dec!(12_345.67),
        max_drawdown_r: 1.5,
        avg_mfe_r: Some(1.1),
        avg_mae_r: Some(-0.4),
    };
    let cohort_json = serde_json::to_value(&cohort).unwrap();
    assert_decimal_string(&cohort_json, "total_net_pnl_idr", "1234567.89");
    assert_decimal_string(&cohort_json, "total_cost_idr", "12345.67");
    for field in [
        "win_rate_closed_filled",
        "net_expectancy_r",
        "max_drawdown_r",
        "avg_mfe_r",
        "avg_mae_r",
    ] {
        assert_number(&cohort_json, field);
    }
}
