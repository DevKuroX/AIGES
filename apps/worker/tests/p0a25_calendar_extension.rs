//! Batch P0A-25 + FIX integration tests (K-54, P0A-25-FIX).
//!
//! Kriteria terima:
//!   1. load_venue_holidays_config_from_str menerima v0.4 (satu pintu masuk); v0.3 tidak berubah.
//!   2. v0.4 loader: validasi jendela, tumpang tindih, unverified_date ganda/luar jendela/closure.
//!   3. compute_timeout_utc mencakup 2027-01-04..=2027-01-29 untuk 7 pair.
//!   4. Musim: Jumat summer close 20:58:59, winter close 21:58:59; transisi DST benar.
//!   5. Kekurangan cakupan sesudah 2028-01-31 tetap ABSTAIN.
//!   6. unverified_dates_between benar di batas.
//!
//! Mutasi kode sungguhan M1–M6 ditandai di setiap test yang menangkapnya.

use std::process::Command;

use aiges_data::{
    derived_bars::{
        DayBoundaryUtc, DerivedDailyVersionChain, H1BarVersionInput, WeekendRule,
        DERIVED_DAILY_ALGORITHM_VERSION,
    },
    providers::exness::{ExnessGapSchedule, HistoricalGapCalendar},
};
use aiges_domain::{
    load_venue_holidays_config_from_str, unverified_dates_between, BarPriceBasis, DataQuality,
    ListingId, MarketClass, VolumeKind, VENUE_CALENDAR_EXNESS_V4_VERSION,
    VENUE_CALENDAR_EXNESS_VERSION,
};
use aiges_research::ewmac::{compute_timeout_utc, is_trading_day};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;

// ── helpers ──────────────────────────────────────────────────────────────────

static CALENDAR_V3_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_3.toml");
static CALENDAR_V3_SYNTHETIC_TOML: &str =
    include_str!("../../../config/venue_calendar.exness_demo_synthetic_v0_3.toml");
static CALENDAR_V4_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_4.toml");

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

const ALL_PAIRS: &[&str] = &[
    "EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD",
];

// ── Kriteria 1 + FIX-A1: satu pintu load_venue_holidays_config_from_str ─────

/// Mutasi M1: pemilihan versi dihapus (misalnya dispatch v0.4 dihilangkan) → test ini gagal.
#[test]
fn k1_single_entry_point_accepts_v04() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML)
        .expect("load_venue_holidays_config_from_str must accept v0.4");
    assert_eq!(cfg.version, VENUE_CALENDAR_EXNESS_V4_VERSION);
    assert_eq!(cfg.valid_from, d("2025-10-01"));
    assert_eq!(cfg.valid_to, d("2028-01-31"));
    assert_eq!(cfg.sha256, aiges_domain::config_sha256(CALENDAR_V4_TOML));
    assert_eq!(cfg.holidays.len(), 8, "must have exactly 8 closures");
    assert_eq!(
        cfg.unverified_dates.len(),
        13,
        "must have 13 unverified dates (incl. 2025-11-27)"
    );
    assert!(
        cfg.disable_dst_shift,
        "v0.4 must set disable_dst_shift = true"
    );
}

/// Mutasi M1: pemilihan versi dihapus → test ini juga gagal.
#[test]
fn k1_v03_still_loads_via_single_entry_point() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML)
        .expect("v0.3 must still load via single entry point");
    assert_eq!(cfg.version, VENUE_CALENDAR_EXNESS_VERSION);
    assert!(
        !cfg.disable_dst_shift,
        "v0.3 must have disable_dst_shift = false"
    );
    // unverified_dates harus kosong di v0.3
    assert!(cfg.unverified_dates.is_empty());
}

#[test]
fn k1_v03_repo_file_hash_unchanged() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).expect("v0.3 must load");
    let expected = aiges_domain::config_sha256(CALENDAR_V3_TOML);
    assert_eq!(
        cfg.sha256, expected,
        "v0.3 config SHA-256 changed — file disentuh!"
    );
    assert_eq!(cfg.version, VENUE_CALENDAR_EXNESS_VERSION);
}

#[test]
fn k1_v03_synthetic_repo_file_hash_unchanged() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_SYNTHETIC_TOML)
        .expect("v0.3 synthetic must load");
    let expected = aiges_domain::config_sha256(CALENDAR_V3_SYNTHETIC_TOML);
    assert_eq!(
        cfg.sha256, expected,
        "v0.3 synthetic config SHA-256 changed — file disentuh!"
    );
}

/// Mutasi M2: v0.3 batas 366 hari dihilangkan → test ini gagal.
#[test]
fn k1_v03_loader_still_rejects_window_above_366() {
    let wide = CALENDAR_V3_TOML.replace("valid_to = \"2027-03-25\"", "valid_to = \"2028-01-01\"");
    assert_ne!(wide, CALENDAR_V3_TOML, "replace failed");
    let err = load_venue_holidays_config_from_str(&wide).unwrap_err();
    assert!(
        err.to_string().contains("exceeding maximum"),
        "expected window error, got: {err}"
    );
}

/// Verifikasi: v0.4 menerima window 853 hari (< 1100).
#[test]
fn k1_v04_loads_with_853_day_window() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let days = (cfg.valid_to - cfg.valid_from).num_days() + 1;
    assert_eq!(days, 853, "v0.4 window must be 853 days");
}

/// FIX-A6: tidak ada evidence_from di masa depan.
#[test]
fn k1_v04_no_future_evidence_from() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let accessed = d("2026-12-29");
    for rw in &cfg.regular_weeks {
        assert!(
            rw.evidence_from <= accessed,
            "regular_week evidence_from {} must not be in the future (> {})",
            rw.evidence_from,
            accessed
        );
    }
}

/// FIX-A6: source file-level = owner_config_unverified.
#[test]
fn k1_v04_source_is_owner_config_unverified() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    assert_eq!(
        cfg.source, "owner_config_unverified",
        "file-level source must be owner_config_unverified"
    );
}

/// FIX-A5: closure 2025-12-24 dan 2025-12-31 memakai 21:58:59, bukan 21:00:00.
#[test]
fn k1_v04_christmas_eve_2025_close_is_215859() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let xmas_eve = cfg
        .holidays
        .iter()
        .find(|h| h.date == d("2025-12-24") && h.instruments.iter().any(|s| s == "EURUSD"))
        .expect("2025-12-24 closure must exist");
    assert_eq!(
        xmas_eve.close_utc.as_deref(),
        Some("21:58:59"),
        "2025-12-24 close_utc must be 21:58:59"
    );
}

#[test]
fn k1_v04_new_years_eve_2025_close_is_215859() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let nye = cfg
        .holidays
        .iter()
        .find(|h| h.date == d("2025-12-31") && h.instruments.iter().any(|s| s == "EURUSD"))
        .expect("2025-12-31 closure must exist");
    assert_eq!(
        nye.close_utc.as_deref(),
        Some("21:58:59"),
        "2025-12-31 close_utc must be 21:58:59"
    );
}

/// FIX-A6: 2025-11-27 Thanksgiving ada di unverified_dates.
#[test]
fn k1_v04_thanksgiving_2025_in_unverified() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2025-11-27"), d("2025-11-27"));
    assert_eq!(
        dates,
        vec![d("2025-11-27")],
        "2025-11-27 must be in unverified_dates"
    );
}

// ── Kriteria 2: validasi loader v0.4 ─────────────────────────────────────────

/// Mutasi M3: batas 1100 hari dihilangkan → test ini gagal.
#[test]
fn k2_v04_rejects_window_above_1100() {
    let wide = CALENDAR_V4_TOML.replace("valid_to = \"2028-01-31\"", "valid_to = \"2032-01-01\"");
    assert_ne!(wide, CALENDAR_V4_TOML);
    let err = load_venue_holidays_config_from_str(&wide).unwrap_err();
    assert!(err.to_string().contains("exceeding maximum"), "{err}");
}

#[test]
fn k2_v04_rejects_overlapping_regular_week() {
    let overlap = format!(
        "{CALENDAR_V4_TOML}\n\
         [[regular_week]]\n\
         instruments = [\"EURUSD\"]\n\
         valid_from = \"2026-01-01\"\n\
         valid_to = \"2026-06-01\"\n\
         evidence_from = \"2026-01-01\"\n\
         source = \"test\"\n\
         observed_utc = \"2026-01-01\"\n\
         sessions = [{{ weekday = \"Mon\", open_utc = \"00:00:00\", close_utc = \"23:59:59\" }}]\n"
    );
    let err = load_venue_holidays_config_from_str(&overlap).unwrap_err();
    assert!(
        err.to_string().contains("overlapping regular_week"),
        "{err}"
    );
}

/// Mutasi M4: validasi duplikat unverified_date dihilangkan → test ini gagal.
#[test]
fn k2_v04_rejects_duplicate_unverified_date() {
    let dup = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2026-04-03\"\n\
         reason = \"duplicate test\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_from_str(&dup).unwrap_err();
    assert!(
        err.to_string().contains("duplicate unverified_date"),
        "{err}"
    );
}

/// Mutasi M5: batas rentang unverified_date dihilangkan → test ini gagal.
#[test]
fn k2_v04_rejects_unverified_date_outside_window() {
    let outside = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2024-01-01\"\n\
         reason = \"outside window\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_from_str(&outside).unwrap_err();
    assert!(
        err.to_string().contains("outside the config window"),
        "{err}"
    );
}

/// Mutasi M6: cek unverified sekaligus closure dihilangkan → test ini gagal.
#[test]
fn k2_v04_rejects_unverified_date_also_closure() {
    let conflict = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2026-12-25\"\n\
         reason = \"also a closure\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_from_str(&conflict).unwrap_err();
    assert!(
        err.to_string().contains("already listed as a closure"),
        "{err}"
    );
}

// ── Kriteria 3: compute_timeout_utc mencakup Jan 2027 ────────────────────────

#[test]
fn k3_timeout_covers_all_decision_dates_jan_2027() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let decision_dates: Vec<NaiveDate> = (4u32..=29)
        .filter_map(|day| NaiveDate::from_ymd_opt(2027, 1, day))
        .filter(|&d| is_trading_day(&cfg, "EURUSD", d))
        .collect();
    assert!(!decision_dates.is_empty());
    for &decision in &decision_dates {
        for &pair in ALL_PAIRS {
            let result = compute_timeout_utc(&cfg, pair, decision);
            assert!(
                result.is_ok(),
                "compute_timeout_utc({pair}, {decision}) failed: {:?}",
                result.err()
            );
        }
    }
}

// ── Kriteria 4: musim, transisi DST ──────────────────────────────────────────

#[test]
fn k4_summer_friday_close_is_205859() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let fri_summer = d("2026-04-10"); // Jumat musim summer
    let rw = cfg.regular_week_on("EURUSD", fri_summer).unwrap();
    let close = &rw
        .sessions
        .iter()
        .find(|s| s.weekday == "Fri")
        .unwrap()
        .close_utc;
    assert_eq!(close, "20:58:59");
}

#[test]
fn k4_winter_friday_close_is_215859() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let fri_winter = d("2026-12-11"); // Jumat musim winter
    let rw = cfg.regular_week_on("EURUSD", fri_winter).unwrap();
    let close = &rw
        .sessions
        .iter()
        .find(|s| s.weekday == "Fri")
        .unwrap()
        .close_utc;
    assert_eq!(close, "21:58:59");
}

#[test]
fn k4_summer_sunday_open_at_2105() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let sun_summer = d("2026-04-12");
    let rw = cfg.regular_week_on("EURUSD", sun_summer).unwrap();
    let open = &rw
        .sessions
        .iter()
        .find(|s| s.weekday == "Sun")
        .unwrap()
        .open_utc;
    assert_eq!(open, "21:05:00");
}

#[test]
fn k4_winter_sunday_open_at_2205() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let sun_winter = d("2026-12-13");
    let rw = cfg.regular_week_on("EURUSD", sun_winter).unwrap();
    let open = &rw
        .sessions
        .iter()
        .find(|s| s.weekday == "Sun")
        .unwrap()
        .open_utc;
    assert_eq!(open, "22:05:00");
}

#[test]
fn k4_dst_transition_nov2025_correct_sides() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let fri_before = d("2025-10-31");
    let sun_after = d("2025-11-02");
    let rw_fri = cfg.regular_week_on("EURUSD", fri_before).unwrap();
    let fri_close = &rw_fri
        .sessions
        .iter()
        .find(|s| s.weekday == "Fri")
        .unwrap()
        .close_utc;
    assert_eq!(fri_close, "20:58:59", "Fri 2025-10-31 must be summer close");
    let rw_sun = cfg.regular_week_on("EURUSD", sun_after).unwrap();
    let sun_open = &rw_sun
        .sessions
        .iter()
        .find(|s| s.weekday == "Sun")
        .unwrap()
        .open_utc;
    assert_eq!(sun_open, "22:05:00", "Sun 2025-11-02 must be winter open");
}

#[test]
fn k4_dst_transition_nov2026_correct_sides() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let fri_before = d("2026-10-30");
    let sun_after = d("2026-11-01");
    let rw_fri = cfg.regular_week_on("EURUSD", fri_before).unwrap();
    let fri_close = &rw_fri
        .sessions
        .iter()
        .find(|s| s.weekday == "Fri")
        .unwrap()
        .close_utc;
    assert_eq!(fri_close, "20:58:59", "Fri 2026-10-30 must be summer close");
    let rw_sun = cfg.regular_week_on("EURUSD", sun_after).unwrap();
    let sun_open = &rw_sun
        .sessions
        .iter()
        .find(|s| s.weekday == "Sun")
        .unwrap()
        .open_utc;
    assert_eq!(sun_open, "22:05:00", "Sun 2026-11-01 must be winter open");
}

// ── Kriteria 5: ABSTAIN sesudah 2028-01-31 ───────────────────────────────────

#[test]
fn k5_timeout_abstain_when_decision_outside_window() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    assert!(compute_timeout_utc(&cfg, "EURUSD", d("2028-02-01")).is_err());
}

#[test]
fn k5_timeout_abstain_when_250th_day_outside_window() {
    // 2027-12-01: 250 hari ke depan melewati 2028-01-31
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let near_end = d("2027-12-01");
    if !is_trading_day(&cfg, "EURUSD", near_end) {
        return;
    }
    assert!(
        compute_timeout_utc(&cfg, "EURUSD", near_end).is_err(),
        "must ABSTAIN when 250 days exceeds window"
    );
}

// ── Kriteria 6: unverified_dates_between ─────────────────────────────────────

#[test]
fn k6_unverified_dates_between_inclusive_bounds() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-04-03"), d("2026-04-06"));
    assert!(dates.contains(&d("2026-04-03")));
    assert!(dates.contains(&d("2026-04-06")));
    let mut sorted = dates.clone();
    sorted.sort_unstable();
    assert_eq!(dates, sorted);
}

#[test]
fn k6_unverified_dates_between_empty_inverted_range() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-12-01"), d("2026-01-01"));
    assert!(dates.is_empty());
}

#[test]
fn k6_unverified_dates_between_outside_config_window() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2024-01-01"), d("2025-09-30"));
    assert!(dates.is_empty());
}

#[test]
fn k6_unverified_exact_start_boundary() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-04-03"), d("2026-04-03"));
    assert_eq!(dates, vec![d("2026-04-03")]);
}

#[test]
fn k6_unverified_exact_end_boundary() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2027-12-31"), d("2027-12-31"));
    assert_eq!(dates, vec![d("2027-12-31")]);
}

#[test]
fn k6_unverified_v03_has_empty_list() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-01-01"), d("2027-12-31"));
    assert!(dates.is_empty());
}

#[test]
fn k6_unverified_instrument_filter_works() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "FAKEPAIR", d("2026-01-01"), d("2028-01-31"));
    assert!(dates.is_empty());
}

// ── FIX-A2: perilaku 2025-12-25 (bar harian full_day) ───────────────────────
// Klaim laporan lama: "H1 22:00-23:59 jatuh ke hari berikutnya" — SALAH.
// Kenyataan: 2025-12-25 Kamis, full_day, bar 22:00Z tetap bertanggal 2025-12-25.
// Ini bukan bug algoritma; penyaringan hari non-bursa ada di EWMAC (P0B-05).
// Test ini mendokumentasikan perilaku sebenarnya lewat data sintetis.

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn eurusd_listing() -> ListingId {
    ListingId::new("EXNESS_FX:EURUSD").unwrap()
}

fn make_h1(id: i64, start: &str, basis: BarPriceBasis) -> H1BarVersionInput {
    let ps = ts(start);
    let pe = ps + Duration::hours(1);
    H1BarVersionInput {
        observation_id: id,
        corrects: None,
        period_start: ps,
        period_end: pe,
        price_basis: basis,
        open: Some(dec!(1.1000)),
        high: Some(dec!(1.1050)),
        low: Some(dec!(1.0980)),
        close: Some(dec!(1.1010)),
        volume: Some(dec!(10)),
        volume_kind: Some(VolumeKind::Tick),
        data_quality: DataQuality::Fresh,
        received_at: pe,
        available_at: Some(pe),
    }
}

fn friday_h1_inputs(date_str: &str, hours: &[u32]) -> Vec<H1BarVersionInput> {
    let d = NaiveDate::parse_from_str(date_str, "%Y-%m-%d").unwrap();
    let mut out = Vec::new();
    for (i, &h) in hours.iter().enumerate() {
        let start = d.and_hms_opt(h, 0, 0).unwrap().and_utc();
        let start_str = start.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        out.push(make_h1(i as i64 + 1, &start_str, BarPriceBasis::Bid));
        out.push(make_h1(i as i64 + 1000, &start_str, BarPriceBasis::Ask));
    }
    out
}

fn first_version_quality(chain: &DerivedDailyVersionChain) -> DataQuality {
    chain
        .versions
        .first()
        .map(|v| v.data_quality)
        .unwrap_or(DataQuality::Gap)
}

/// FIX-A2: slot 22:00–23:59 pada hari full_day 2025-12-25 membentuk bar bertanggal 2025-12-25.
/// Bar tersebut diharapkan FRESH (hanya 2 slot, tetapi slot 22:00 dan 23:00 ada).
/// Ini BUKAN bug algoritma — slot 00:00–21:00 dijelaskan oleh full_day closure.
/// Penyaringan hari non-bursa dari EWMAC adalah tanggung jawab P0B-05.
#[test]
fn a2_full_day_closure_bar_date_is_still_2025_12_25() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2025-12-25 Kamis: full_day closure. Bar 22:00Z dan 23:00Z tetap ada di DB.
    // Hanya dua slot yang tersedia (pasar buka kembali 22:05 menurut winter schedule).
    let inputs = friday_h1_inputs("2025-12-25", &[22, 23]);
    let now = ts("2025-12-26T12:00:00Z");

    let rep = aiges_data::derived_bars::derive_daily_bars_from_h1_versions(
        &eurusd_listing(),
        MarketClass::Forex,
        DayBoundaryUtc::parse("00:00").unwrap(),
        WeekendRule::MergeSundayIntoMonday,
        DERIVED_DAILY_ALGORITHM_VERSION,
        Some(&schedule),
        now,
        &inputs,
    )
    .expect("derive must succeed");

    let trade_date = NaiveDate::from_ymd_opt(2025, 12, 25).unwrap();
    // Bar HARUS bertanggal 2025-12-25 (DayBoundary 00:00, bukan hari berikutnya)
    let chain = rep
        .series
        .iter()
        .find(|c| c.trade_date == trade_date && c.price_basis == BarPriceBasis::Bid)
        .expect("bar 2025-12-25 must exist");
    let dq = first_version_quality(chain);
    // Hanya slot 22:00 dan 23:00 yang terisi; slot 00:00–21:00 dijelaskan full_day closure.
    // Hasilnya FRESH karena semua slot yang ada (22:00–23:59) berada di dalam sesi buka winter.
    assert_eq!(
        dq,
        DataQuality::Fresh,
        "A2: slot 22:00-23:59 on full_day 2025-12-25 must be FRESH (closure explains missing slots)"
    );
}

// ── PoC bar harian musiman (TAMBAHAN.md + FIX-A3) ────────────────────────────

/// PoC: Jumat musim panas dengan kalender v0.4 — slot 00:00–20:00 (21 slot), tutup 20:58:59.
/// Semua slot dalam jam buka → FRESH. Gagal bila disable_dst_shift tidak aktif (A4 false positive).
#[test]
fn poc_friday_summer_v04_full_slots_is_fresh() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    assert!(
        cal.disable_dst_shift,
        "v0.4 calendar must disable DST shift in explain_gap"
    );
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2026-04-10 adalah Jumat di musim summer (tutup 20:58:59).
    let hours: Vec<u32> = (0..=20).collect();
    let inputs = friday_h1_inputs("2026-04-10", &hours);
    let now = ts("2026-04-11T12:00:00Z");

    let rep = aiges_data::derived_bars::derive_daily_bars_from_h1_versions(
        &eurusd_listing(),
        MarketClass::Forex,
        DayBoundaryUtc::parse("00:00").unwrap(),
        WeekendRule::MergeSundayIntoMonday,
        DERIVED_DAILY_ALGORITHM_VERSION,
        Some(&schedule),
        now,
        &inputs,
    )
    .expect("derive must succeed");

    let trade_date = NaiveDate::from_ymd_opt(2026, 4, 10).unwrap();
    let chain = rep
        .series
        .iter()
        .find(|c| c.trade_date == trade_date && c.price_basis == BarPriceBasis::Bid)
        .expect("must produce a daily version for 2026-04-10 Bid");
    assert_eq!(
        first_version_quality(chain),
        DataQuality::Fresh,
        "summer Friday full slots must be FRESH"
    );
}

/// PoC FIX-A4: Jumat musim panas dengan slot 20:00 hilang → GAP (disable_dst_shift=true).
/// Membuktikan A4: tanpa shift, slot yang genuinely hilang terklasifikasi GAP, bukan
/// disembunyikan oleh toleransi ±1 jam.
#[test]
fn poc_friday_summer_v04_missing_slot20_is_gap() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2026-04-10 Jumat summer. Lewatkan slot 20:00 → slot yang seharusnya buka (09:00–20:58:59).
    // Slot 20:00–20:58:59 ada di sesi buka, jadi hilangnya = GAP.
    let hours: Vec<u32> = (0..=20).filter(|&h| h != 20).collect(); // 0–19 saja (20 slot)
    let inputs = friday_h1_inputs("2026-04-10", &hours);
    let now = ts("2026-04-11T12:00:00Z");

    let rep = aiges_data::derived_bars::derive_daily_bars_from_h1_versions(
        &eurusd_listing(),
        MarketClass::Forex,
        DayBoundaryUtc::parse("00:00").unwrap(),
        WeekendRule::MergeSundayIntoMonday,
        DERIVED_DAILY_ALGORITHM_VERSION,
        Some(&schedule),
        now,
        &inputs,
    )
    .expect("derive must succeed");

    let trade_date = NaiveDate::from_ymd_opt(2026, 4, 10).unwrap();
    let chain = rep
        .series
        .iter()
        .find(|c| c.trade_date == trade_date && c.price_basis == BarPriceBasis::Bid)
        .expect("must produce a daily version for 2026-04-10 Bid");
    assert_eq!(
        first_version_quality(chain),
        DataQuality::Gap,
        "FIX-A4: summer Friday missing slot 20:00 must be GAP (no DST shift tolerance)"
    );
}

/// PoC FIX-A3: Jumat winter dengan v0.3, slot 21:00 hilang → GAP.
/// v0.3 pakai shift ±1h, tapi slot 21:00 ada dalam sesi (00:00–21:58:59), sehingga
/// shift=0 sudah menentukan "slot buka → hilang → GAP". Shift tidak membantu di sini.
/// Perbedaan v0.3 vs v0.4 yang relevan: v0.4 memakai jendela musiman eksplisit sehingga
/// slot 20:00 Jumat summer (di luar sesi 20:58:59) tidak dianggap buka (lihat test poc_friday_summer_v04_missing_slot20_is_gap).
/// Dengan v0.3, slot 20:00 Jumat summer (di luar sesi musim tunggal) juga GAP.
#[test]
fn poc_friday_v03_missing_slot_is_gap() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).unwrap();
    assert!(!cfg.disable_dst_shift, "v0.3 must not disable DST shift");
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    assert!(
        !cal.disable_dst_shift,
        "v0.3 HistoricalGapCalendar must not disable shift"
    );
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2027-01-07 Jumat dalam v0.3 jendela, musim winter (tutup 21:58:59).
    // Slot 21:00 ada dalam sesi (00:00–21:58:59) → hilang → GAP.
    // shift=0 sudah menentukan; shift tidak menyembunyikan slot yang masuk sesi.
    let hours: Vec<u32> = (0..=21).filter(|&h| h != 21).collect();
    let inputs = friday_h1_inputs("2027-01-07", &hours);
    let now = ts("2027-01-08T12:00:00Z");

    let rep = aiges_data::derived_bars::derive_daily_bars_from_h1_versions(
        &eurusd_listing(),
        MarketClass::Forex,
        DayBoundaryUtc::parse("00:00").unwrap(),
        WeekendRule::MergeSundayIntoMonday,
        DERIVED_DAILY_ALGORITHM_VERSION,
        Some(&schedule),
        now,
        &inputs,
    )
    .expect("derive must succeed");

    let trade_date = NaiveDate::from_ymd_opt(2027, 1, 7).unwrap();
    let chain = rep
        .series
        .iter()
        .find(|c| c.trade_date == trade_date && c.price_basis == BarPriceBasis::Bid)
        .expect("must produce a daily version for 2027-01-07 Bid");
    // Slot 21:00 ada dalam sesi Jumat winter → hilang → GAP (documented actual behavior)
    assert_eq!(
        first_version_quality(chain),
        DataQuality::Gap,
        "FIX-A3 (documented): v0.3 winter Fri missing slot 21:00 (in session) is GAP"
    );
}

/// PoC: Jumat musim dingin dengan kalender v0.4 — slot 00:00–21:00 (22 slot), tutup 21:58:59.
#[test]
fn poc_friday_winter_v04_full_slots_is_fresh() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    let hours: Vec<u32> = (0..=21).collect();
    let inputs = friday_h1_inputs("2026-12-11", &hours);
    let now = ts("2026-12-12T12:00:00Z");

    let rep = aiges_data::derived_bars::derive_daily_bars_from_h1_versions(
        &eurusd_listing(),
        MarketClass::Forex,
        DayBoundaryUtc::parse("00:00").unwrap(),
        WeekendRule::MergeSundayIntoMonday,
        DERIVED_DAILY_ALGORITHM_VERSION,
        Some(&schedule),
        now,
        &inputs,
    )
    .expect("derive must succeed");

    let trade_date = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let chain = rep
        .series
        .iter()
        .find(|c| c.trade_date == trade_date && c.price_basis == BarPriceBasis::Bid)
        .expect("must produce a daily version for 2026-12-11 Bid");
    assert_eq!(
        first_version_quality(chain),
        DataQuality::Fresh,
        "winter Friday full slots must be FRESH"
    );
}

// ── A1: biner asli memakai v0.4 (data dibuat test ini sendiri, tidak pernah dilewati) ────────

/// Seeds synthetic H1 bid/ask for whole UTC days `from..=to` (weekdays, every hour the v0.4
/// calendar keeps open), then runs the real `derive-daily-bars` binary with the v0.4 file.
fn derive_with_v04(db: &std::path::Path, from: &str, to: &str) -> std::process::Output {
    use aiges_domain::{
        BarObservation, BarPeriod, BarPeriodUnit, CanonicalInstrument, CanonicalInstrumentId,
        ContractType, CurrencyCode, DataOriginClass, InstrumentRegistration, Listing, Observation,
        ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol,
        TimestampSet, VenueId,
    };
    let (sym, lid) = aiges_data::providers::exness::exness_listing_id("EURUSD").unwrap();
    let cid = CanonicalInstrumentId::new(&format!("forex:{sym}")).unwrap();
    let usd = || CurrencyCode::new("USD").unwrap();
    let reg = InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class: MarketClass::Forex,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: lid.clone(),
            canonical_instrument_id: cid,
            venue_id: VenueId::new("EXNESS").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new(&sym).unwrap(),
            segment: None,
            price_currency: usd(),
            settlement_currency: usd(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    };
    let mut bars = Vec::new();
    let mut day = d(from);
    while day <= d(to) {
        let hours = match day.weekday() {
            Weekday::Sat | Weekday::Sun => 0..0,
            Weekday::Fri => 0..21, // summer close 20:58:59
            _ => 0..24,
        };
        for h in hours {
            let start = day.and_hms_opt(h, 0, 0).unwrap().and_utc();
            let end = start + Duration::hours(1);
            let mut t = TimestampSet::received(end);
            t.event_time = Some(start);
            t.valid_from = Some(start);
            t.valid_to = Some(end);
            t.available_at = Some(end);
            for (basis, px) in [
                (BarPriceBasis::Bid, dec!(1.10000)),
                (BarPriceBasis::Ask, dec!(1.10010)),
            ] {
                bars.push(Observation {
                    listing_id: lid.clone(),
                    kind: ObservationKind::Bar(BarObservation {
                        period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                        price_basis: ObservationValue::present(basis),
                        adjustment_basis: ObservationValue::present(
                            PriceAdjustmentBasis::RawUnadjusted,
                        ),
                        open: ObservationValue::present(px),
                        high: ObservationValue::present(px),
                        low: ObservationValue::present(px),
                        close: ObservationValue::present(px),
                        volume: ObservationValue::present(dec!(1)),
                        volume_kind: ObservationValue::present(VolumeKind::Tick),
                        turnover: ObservationValue::not_applicable("fx"),
                        trade_count: ObservationValue::not_applicable("fx"),
                    }),
                    unit: ObservationValue::present(usd()),
                    availability: None,
                    availability_note: None,
                    data_quality: DataQuality::Fresh,
                    timestamps: t.clone(),
                    raw_reference: ObservationValue::missing("synthetic_p0a25"),
                });
            }
        }
        day += Duration::days(1);
    }
    let received = ts("2025-12-01T00:00:00Z");
    let mut store = aiges_storage::SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            "run-p0a25",
            "p0a25",
            DataOriginClass::SyntheticFixture,
            received,
            &RawArtifact {
                artifact_id: "art-p0a25".into(),
                provider: "exness".into(),
                source_product: "bars_h1".into(),
                file_name: "p0a25.json".into(),
                file_size_bytes: 2,
                sha256_hex: "0".repeat(64),
                origin_class: DataOriginClass::SyntheticFixture,
                schema_version: "1".into(),
                received_at: received,
                limitations: vec![],
            },
            &reg,
            "H1",
            &bars,
            &[],
            None,
        )
        .unwrap();
    drop(store);
    Command::new(env!("CARGO_BIN_EXE_aiges-worker"))
        .args(["derive-daily-bars", "--provider", "exness"])
        .args(["--instrument", "EURUSD", "--day-boundary-utc", "00:00"])
        .args(["--weekend-rule", "merge_sunday_into_monday"])
        .args(["--now-utc", "2025-12-02T00:00:00Z", "--calendar-config"])
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../config/venue_calendar.exness_v0_4.toml"),
        )
        .arg("--db")
        .arg(db)
        .output()
        .expect("binary must run")
}

/// The real CLI derives a v0.4 series: exit 0, v0.4 hash stored, complete summer Friday FRESH.
#[test]
fn a1_cli_derives_daily_bars_with_v04_calendar() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("a1.sqlite");
    let out = derive_with_v04(&db, "2025-10-06", "2025-10-17");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cal = load_venue_holidays_config_from_str(CALENDAR_V4_TOML).unwrap();
    let (_, lid) = aiges_data::providers::exness::exness_listing_id("EURUSD").unwrap();
    let bars = aiges_storage::SqliteMarketStore::open(&db)
        .unwrap()
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal.sha256,
        )
        .unwrap();
    let friday: Vec<_> = bars
        .iter()
        .filter(|b| b.trade_date == d("2025-10-10"))
        .collect();
    assert_eq!(friday.len(), 2, "bid and ask bars under the v0.4 hash");
    assert!(friday.iter().all(|b| b.data_quality == DataQuality::Fresh));
}

/// Data before the v0.4 window is refused with a non-zero exit instead of being guessed (K-47).
#[test]
fn a1_cli_refuses_data_outside_v04_window() {
    let dir = tempfile::tempdir().unwrap();
    let out = derive_with_v04(&dir.path().join("a1b.sqlite"), "2025-09-29", "2025-10-03");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("does not cover"), "stderr: {err}");
}
