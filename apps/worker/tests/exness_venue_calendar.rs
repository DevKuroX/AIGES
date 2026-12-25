//! Integration test: Bagian B P0A-12 — kalender venue untuk listing Exness.
//!
//! Membuktikan kriteria terima #6:
//!   - 25 Des EURUSD → `CLOSED`/`HOLIDAY` via kalender listing (`EXNESS:EURUSD`), bukan
//!     `deferred_no_provider`.
//!   - Hari kerja biasa (Senin 23 Des 10:00 UTC, jam sesi buka) → `OPEN`.
//!   - BTCUSD tidak terpengaruh libur forex (kalender EXNESS:BTCUSD terpisah, tidak ada
//!     holiday, tetap `OPEN` pada 25 Des).
//!
//! Fungsi yang diuji: `exness_venue_calendar_id_for_listing` di `aiges_data::recorder`.
//! Market Clock dipanggil sebagai fungsi murni (`evaluate_market_clock_at`) tanpa jaringan.

use aiges_data::recorder::{
    exness_venue_calendar_id_for_listing, parse_exness_trade_sessions_to_calendar,
};
use aiges_domain::{
    evaluate_market_clock_at, load_venue_holidays_config, Availability, VenueCalendar,
    VenueHolidayConfig,
};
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

/// Build a `VenueCalendar` from Exness trade_sessions + optional holiday config for `instrument`
/// recorded as of `recorded_at` (use a date before the query date so it's always visible).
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
        30, // horizon_days: cover 30 days from recorded_at
        holiday_cfg,
    )
    .expect("calendar must parse from valid fixture")
}

/// Load the committed FX holiday config (contains 25 Dec as a holiday).
fn fx_holiday_cfg() -> VenueHolidayConfig {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/venue_holidays.exness_fx_v0_2.toml"
    ));
    load_venue_holidays_config(path).expect("committed holiday config must load")
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

/// Kriteria #6a: 25 Des EURUSD → CLOSED/HOLIDAY from kalender listing, NOT deferred_no_provider.
/// Kriteria #6c: BTCUSD (24/7 crypto) tetap OPEN pada 25 Des.
#[test]
fn christmas_eurusd_closed_btcusd_open_via_listing_calendar() {
    let recorded_at = aiges_domain::utc_from_text("2026-12-24T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();

    // Build calendars for EURUSD and BTCUSD.
    let eurusd_cal = build_calendar("EURUSD", &forex_sessions(), recorded_at, Some(&holiday));
    let btcusd_cal = build_calendar("BTCUSD", &crypto_sessions(), recorded_at, None);

    let calendars: Vec<VenueCalendar> = vec![eurusd_cal, btcusd_cal];

    // 25 Dec 2026 10:00 UTC (Christmas, in the EURUSD trading window on a normal day).
    let christmas = aiges_domain::utc_from_text("2026-12-25T10:00:00Z").unwrap();

    // ── EURUSD listing calendar lookup ──
    let eurusd_venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:EURUSD:SPOT")
        .expect("EURUSD listing must resolve to a calendar venue");
    assert_eq!(
        eurusd_venue.as_str(),
        "EXNESS:EURUSD",
        "EURUSD calendar venue must be EXNESS:EURUSD, not EXNESS_OTC"
    );

    let eurusd_clock = evaluate_market_clock_at(&eurusd_venue, christmas, &calendars);
    let avail = eurusd_clock
        .availability
        .expect("must have availability, not deferred_no_provider");
    assert!(
        matches!(avail, Availability::Closed | Availability::Holiday),
        "EURUSD on 25 Dec must be CLOSED or HOLIDAY, got {:?} — calendar_status={}",
        avail,
        eurusd_clock.calendar_status
    );
    assert_ne!(
        eurusd_clock.calendar_status, "deferred_no_provider",
        "must NOT be deferred_no_provider: calendar should have been found"
    );

    // ── BTCUSD listing calendar lookup (M9: not affected by forex holidays) ──
    let btcusd_venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:BTCUSD:SPOT")
        .expect("BTCUSD listing must resolve to a calendar venue");
    assert_eq!(btcusd_venue.as_str(), "EXNESS:BTCUSD");

    let btcusd_clock = evaluate_market_clock_at(&btcusd_venue, christmas, &calendars);
    let btc_avail = btcusd_clock
        .availability
        .expect("BTCUSD must have calendar, not deferred_no_provider");
    assert_eq!(
        btc_avail,
        Availability::Open,
        "BTCUSD (24/7 crypto, no forex holiday) must be OPEN on 25 Dec, got {:?}",
        btc_avail
    );
}

/// Kriteria #6b: Hari kerja biasa (Mon 23 Dec 10:00 UTC, in-session) → OPEN.
#[test]
fn normal_weekday_eurusd_open() {
    let recorded_at = aiges_domain::utc_from_text("2026-12-22T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();
    let eurusd_cal = build_calendar("EURUSD", &forex_sessions(), recorded_at, Some(&holiday));
    let calendars = vec![eurusd_cal];

    // Mon 23 Dec 2026 10:00 UTC (well within Mon trading hours).
    let monday = aiges_domain::utc_from_text("2026-12-23T10:00:00Z").unwrap();
    let eurusd_venue =
        exness_venue_calendar_id_for_listing("EURUSD").expect("bare symbol must work");

    let clock = evaluate_market_clock_at(&eurusd_venue, monday, &calendars);
    let avail = clock
        .availability
        .expect("must have availability on a normal weekday");
    assert_eq!(
        avail,
        Availability::Open,
        "EURUSD on Mon 23 Dec 10:00 UTC must be OPEN, got {:?}",
        avail
    );
}

/// Kriteria #6 — `evaluate_event_gate` smoke test: wires calendar lookup to gate verdict.
/// Uses Market Clock as pure function; no DB, no network.
#[test]
fn event_gate_uses_exness_listing_calendar_on_holiday() {
    // Build a minimal listing for EURUSD to call evaluate_market_clock.
    // We simulate what P0B-09 would do: look up the venue calendar via
    // exness_venue_calendar_id_for_listing and pass it to evaluate_market_clock_at.
    let recorded_at = aiges_domain::utc_from_text("2026-12-24T00:00:00Z").unwrap();
    let holiday = fx_holiday_cfg();
    let eurusd_cal = build_calendar("EURUSD", &forex_sessions(), recorded_at, Some(&holiday));
    let calendars = vec![eurusd_cal];

    let venue = exness_venue_calendar_id_for_listing("exness:EXNESS_OTC:EURUSD:SPOT").unwrap();
    let christmas = aiges_domain::utc_from_text("2026-12-25T10:00:00Z").unwrap();
    let clock = evaluate_market_clock_at(&venue, christmas, &calendars);

    // The gate should block (non-open availability) — verdict: LOCKOUT / closed.
    let avail = clock
        .availability
        .expect("must have availability, not deferred_no_provider");
    assert!(
        !matches!(avail, Availability::Open),
        "event gate must block on Christmas (availability={avail:?})"
    );

    // Verify via calendar_status field (gate consumers use this for LOCKOUT vs WARNING).
    assert!(
        clock.calendar_status.contains("closed") || clock.calendar_status.contains("holiday"),
        "calendar_status must indicate closed/holiday, got '{}'",
        clock.calendar_status
    );
}
