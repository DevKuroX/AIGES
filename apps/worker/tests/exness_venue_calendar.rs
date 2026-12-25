//! Integration test: Bagian B P0A-12 — kalender venue untuk listing Exness.
//!
//! Membuktikan kriteria terima #6 lewat `evaluate_event_gate`:
//!   - 25 Des EURUSD → `LOCKOUT` via kalender listing (`EXNESS:EURUSD`).
//!   - Kontrol dengan venue `EXNESS_OTC` (tanpa kalender) → bukan `LOCKOUT`; membuktikan
//!     pemetaan venue listing yang berpengaruh.
//!   - 25 Des BTCUSD (24/7 crypto) → bukan `LOCKOUT` (tidak ikut libur forex).
//!   - EURUSD hari kerja (Rabu 23 Des 2026 10:00 UTC, dalam sesi) → bukan `LOCKOUT`.
//!
//! Semua fungsi murni: Market Clock (`evaluate_market_clock_at`) → `evaluate_event_gate`.
//! Tanpa DB, tanpa jaringan.

use aiges_data::recorder::{
    exness_venue_calendar_id_for_listing, parse_exness_trade_sessions_to_calendar,
};
use aiges_domain::{
    evaluate_market_clock_at, load_event_gate_config_from_str, load_market_profile_spec_from_str,
    load_venue_holidays_config, utc_from_text, DailyBar, DataQuality, Decimal, EventDecision,
    ListingId, MarketProfile, PriceAdjustmentBasis, Symbol, TimestampSet, VenueCalendar,
    VenueHolidayConfig, VenueId, VenueSegment,
};
use aiges_risk_event::evaluate_event_gate;
use chrono::NaiveDate;
use rust_decimal_macros::dec;
use serde_json::json;

/// Exness trade_sessions fixture for EURUSD / EURGBP: Sun 22:05–Fri 21:57 (UTC), 5 days.
fn forex_sessions() -> serde_json::Value {
    json!([
        { "trade_mode": "trading_disabled", "week_start_time": "Sun, 00:00:00", "week_end_time": "Sun, 22:04:59" },
        { "trade_mode": "enabled",          "week_start_time": "Sun, 22:05:00", "week_end_time": "Sun, 23:59:59" },
        { "trade_mode": "enabled",          "week_start_time": "Mon, 00:00:00", "week_end_time": "Mon, 23:59:59" },
        { "trade_mode": "enabled",          "week_start_time": "Tue, 00:00:00", "week_end_time": "Tue, 23:59:59" },
        { "trade_mode": "enabled",          "week_start_time": "Wed, 00:00:00", "week_end_time": "Wed, 23:59:59" },
        { "trade_mode": "enabled",          "week_start_time": "Thu, 00:00:00", "week_end_time": "Thu, 23:59:59" },
        { "trade_mode": "enabled",          "week_start_time": "Fri, 00:00:00", "week_end_time": "Fri, 21:57:59" },
        { "trade_mode": "trading_disabled", "week_start_time": "Fri, 21:58:00", "week_end_time": "Fri, 23:59:59" },
        { "trade_mode": "trading_disabled", "week_start_time": "Sat, 00:00:00", "week_end_time": "Sat, 23:59:59" }
    ])
}

/// 24/7 trade_sessions fixture for BTCUSD (crypto).
fn crypto_sessions() -> serde_json::Value {
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let sessions: Vec<_> = days
        .iter()
        .map(|d| {
            json!({ "trade_mode": "enabled",
                    "week_start_time": format!("{d}, 00:00:00"),
                    "week_end_time": format!("{d}, 23:59:59") })
        })
        .collect();
    serde_json::Value::Array(sessions)
}

fn build_calendar(
    instrument: &str,
    sessions: &serde_json::Value,
    recorded_at: chrono::DateTime<chrono::Utc>,
    holiday_cfg: Option<&VenueHolidayConfig>,
) -> VenueCalendar {
    parse_exness_trade_sessions_to_calendar(
        instrument,
        sessions,
        recorded_at,
        30, // horizon_days
        holiday_cfg,
    )
    .expect("calendar must parse from valid fixture")
}

/// Load the committed FX holiday config (contains 25 Dec as a holiday).
fn fx_holiday_cfg() -> VenueHolidayConfig {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/venue_calendar.exness_v0_3.toml"
    ));
    load_venue_holidays_config(path).expect("committed venue calendar config must load")
}

/// Minimal fresh decision bar whose intraday range is small enough not to trigger the
/// shock thresholds from the event-gate config.
fn decision_bar(listing: &str, symbol: &str, trade_date: NaiveDate) -> DailyBar {
    DailyBar {
        listing_id: ListingId::new(listing).unwrap(),
        symbol: Symbol::new(symbol).unwrap(),
        isin: None,
        segment: VenueSegment::new("SPOT").unwrap(),
        trade_date,
        prev_close: Some(dec!(1.1000)),
        open: None,
        high: Some(dec!(1.1050)),
        low: Some(dec!(1.0950)),
        close: dec!(1.1000),
        change: Some(Decimal::ZERO),
        volume: Some(1_000),
        value: Some(dec!(1_100)),
        frequency: Some(10),
        offer: Some(dec!(1.1001)),
        offer_volume: Some(100),
        bid: Some(dec!(1.0999)),
        bid_volume: Some(100),
        remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        source_product: "unit_test".to_string(),
        source_file: "unit.txt".to_string(),
        timestamps: TimestampSet::received(utc_from_text("2026-12-20T10:00:00Z").unwrap()),
    }
}

fn profile_for(listing: &str, symbol: &str) -> MarketProfile {
    let spec = load_market_profile_spec_from_str(include_str!(
        "../../../config/market_profile.idx_equity_v0_1.toml"
    ))
    .expect("repo market profile config must load");
    MarketProfile::from_spec(
        &spec,
        ListingId::new(listing).unwrap(),
        Symbol::new(symbol).unwrap(),
        None,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        None,
        utc_from_text("2026-12-20T00:00:00Z").unwrap(),
        false,
    )
}

fn event_gate_config() -> aiges_domain::EventGateConfig {
    load_event_gate_config_from_str(include_str!(
        "../../../config/event_gate.idx_exploratory_v0_1.toml"
    ))
    .expect("repo event gate config must load")
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

/// Kriteria #6a: 25 Des EURUSD → LOCKOUT via kalender listing.
/// Kriteria #6a-kontrol: venue `EXNESS_OTC` (tanpa kalender) → bukan LOCKOUT, sehingga
/// terbukti pemetaan venue listing yang membuat perbedaan.
#[test]
fn christmas_eurusd_locks_out_and_exness_otc_venue_does_not() {
    let recorded_at = utc_from_text("2026-12-24T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();
    let eurusd_cal = build_calendar("EURUSD", &forex_sessions(), recorded_at, Some(&holiday));
    let calendars = vec![eurusd_cal];

    let christmas = utc_from_text("2026-12-25T10:00:00Z").unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
    let bar = decision_bar("exness:EXNESS_OTC:EURUSD:SPOT", "EURUSD", date);
    let profile = profile_for("exness:EXNESS_OTC:EURUSD:SPOT", "EURUSD");
    let cfg = event_gate_config();

    // Mapped venue: EXNESS:EURUSD has a calendar and 25 Dec is a holiday → LOCKOUT.
    let eurusd_venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:EURUSD:SPOT")
        .expect("EURUSD listing must resolve to a calendar venue");
    assert_eq!(eurusd_venue.as_str(), "EXNESS:EURUSD");
    let clock = evaluate_market_clock_at(&eurusd_venue, christmas, &calendars);
    let event = evaluate_event_gate(date, christmas, Some(&bar), &profile, &[], &clock, &cfg);
    assert_eq!(
        event.event_decision,
        EventDecision::Lockout,
        "EURUSD 25 Dec must be LOCKOUT: {:?}",
        event.reasons
    );

    // Control: the raw trading-venue ID EXNESS_OTC has no calendar → deferred_no_provider →
    // WARNING, not LOCKOUT. Proves the mapping (not the bar) drives the verdict.
    let raw_venue = VenueId::new("EXNESS_OTC").unwrap();
    let clock_control = evaluate_market_clock_at(&raw_venue, christmas, &calendars);
    let event_control = evaluate_event_gate(
        date,
        christmas,
        Some(&bar),
        &profile,
        &[],
        &clock_control,
        &cfg,
    );
    assert_ne!(
        event_control.event_decision,
        EventDecision::Lockout,
        "control venue EXNESS_OTC must NOT be LOCKOUT: {:?}",
        event_control.reasons
    );
    assert_eq!(
        event_control.trading_calendar_status, "deferred_no_provider",
        "control venue must report deferred_no_provider"
    );
}

/// Kriteria #6b: BTCUSD 25 Des tidak ikut libur forex → bukan LOCKOUT.
#[test]
fn christmas_btcusd_not_locked_out_by_forex_holiday() {
    let recorded_at = utc_from_text("2026-12-24T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();
    let calendars = vec![
        build_calendar("EURUSD", &forex_sessions(), recorded_at, Some(&holiday)),
        build_calendar("BTCUSD", &crypto_sessions(), recorded_at, None),
    ];

    let christmas = utc_from_text("2026-12-25T10:00:00Z").unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
    let bar = decision_bar("exness:EXNESS_OTC:BTCUSD:SPOT", "BTCUSD", date);
    let profile = profile_for("exness:EXNESS_OTC:BTCUSD:SPOT", "BTCUSD");
    let cfg = event_gate_config();

    let btcusd_venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:BTCUSD:SPOT")
        .expect("BTCUSD listing must resolve to a calendar venue");
    assert_eq!(btcusd_venue.as_str(), "EXNESS:BTCUSD");

    let clock = evaluate_market_clock_at(&btcusd_venue, christmas, &calendars);
    let event = evaluate_event_gate(date, christmas, Some(&bar), &profile, &[], &clock, &cfg);
    assert_ne!(
        event.event_decision,
        EventDecision::Lockout,
        "BTCUSD 25 Dec must not be LOCKOUT: {:?}",
        event.reasons
    );
}

/// Kriteria #6c: EURUSD hari kerja (Rabu 23 Des 2026 10:00 UTC, dalam sesi) → bukan LOCKOUT.
#[test]
fn weekday_eurusd_not_locked_out() {
    let recorded_at = utc_from_text("2026-12-22T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();
    let calendars = vec![build_calendar(
        "EURUSD",
        &forex_sessions(),
        recorded_at,
        Some(&holiday),
    )];

    // 23 Dec 2026 is a Wednesday; 10:00 UTC is inside the Wednesday session.
    let wednesday = utc_from_text("2026-12-23T10:00:00Z").unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
    let bar = decision_bar("exness:EXNESS_OTC:EURUSD:SPOT", "EURUSD", date);
    let profile = profile_for("exness:EXNESS_OTC:EURUSD:SPOT", "EURUSD");
    let cfg = event_gate_config();

    let eurusd_venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:EURUSD:SPOT")
        .expect("EURUSD listing must resolve to a calendar venue");
    let clock = evaluate_market_clock_at(&eurusd_venue, wednesday, &calendars);
    let event = evaluate_event_gate(date, wednesday, Some(&bar), &profile, &[], &clock, &cfg);
    assert_ne!(
        event.event_decision,
        EventDecision::Lockout,
        "EURUSD Wed 23 Dec 10:00 UTC must not be LOCKOUT: {:?}",
        event.reasons
    );
}
