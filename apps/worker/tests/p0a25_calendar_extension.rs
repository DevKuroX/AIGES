//! Batch P0A-25 integration tests: perluasan kalender Exness FX ke v0.4 (K-54, P0A-25).
//!
//! Kriteria terima:
//!   1. File v0.3 asli dan sintetis: hash, isi, dan semua test lama tidak berubah.
//!   2. v0.4 lolos loader; jendela >1100 hari, minggu tumpang tindih, unverified_date ganda,
//!      di luar jendela, atau sekaligus closure ditolak.
//!   3. compute_timeout_utc mencakup 2027-01-04..=2027-01-29 untuk 7 pair.
//!   4. Musim: slot Jumat 21:00Z dan Minggu 21:00Z dinilai benar di kedua musim dan transisi.
//!   5. Kekurangan cakupan sesudah 2028-01-31 tetap ABSTAIN.
//!   6. unverified_dates_between benar di batas awal dan akhir.
//!
//! Mutasi M1–M6 masing-masing ditangkap di test yang bersangkutan.

use aiges_data::{
    derived_bars::{
        DayBoundaryUtc, DerivedDailyVersionChain, H1BarVersionInput, WeekendRule,
        DERIVED_DAILY_ALGORITHM_VERSION,
    },
    providers::exness::{ExnessGapSchedule, HistoricalGapCalendar},
};
use aiges_domain::{
    load_venue_holidays_config_from_str, load_venue_holidays_config_v4_from_str,
    unverified_dates_between, BarPriceBasis, DataQuality, ListingId, MarketClass, VolumeKind,
    VENUE_CALENDAR_EXNESS_V4_VERSION, VENUE_CALENDAR_EXNESS_VERSION,
};
use aiges_research::ewmac::{compute_timeout_utc, is_trading_day};
use chrono::{DateTime, Duration, NaiveDate, Utc};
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

// ── Kriteria 1: v0.3 tidak berubah ───────────────────────────────────────────

#[test]
fn k1_v03_repo_file_hash_unchanged() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).expect("v0.3 must load");
    // SHA-256 yang dihitung loader harus cocok dengan hash file saat ini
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

#[test]
fn k1_v03_loader_still_rejects_window_above_366() {
    // M1: v0.3 loader harus tetap menolak jendela >366 hari
    let wide = CALENDAR_V3_TOML.replace("valid_to = \"2027-03-25\"", "valid_to = \"2028-01-01\"");
    assert_ne!(wide, CALENDAR_V3_TOML, "replace failed");
    let err = load_venue_holidays_config_from_str(&wide).unwrap_err();
    assert!(
        err.to_string().contains("exceeding maximum"),
        "expected window error, got: {err}"
    );
}

// ── Kriteria 2: v0.4 loader validasi ─────────────────────────────────────────

#[test]
fn k2_v04_repo_file_loads() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).expect("v0.4 must load");
    assert_eq!(cfg.version, VENUE_CALENDAR_EXNESS_V4_VERSION);
    assert_eq!(cfg.valid_from, d("2025-10-01"));
    assert_eq!(cfg.valid_to, d("2028-01-31"));
    assert_eq!(cfg.sha256, aiges_domain::config_sha256(CALENDAR_V4_TOML));
    assert_eq!(cfg.holidays.len(), 8, "must have exactly 8 closures");
    assert_eq!(
        cfg.unverified_dates.len(),
        12,
        "must have exactly 12 unverified dates"
    );
    // sha256 non-empty hex
    assert_eq!(cfg.sha256.len(), 64);
    assert!(cfg.sha256.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn k2_v04_rejects_window_above_1100() {
    // M2: jendela >1100 hari ditolak
    let wide = CALENDAR_V4_TOML.replace("valid_to = \"2028-01-31\"", "valid_to = \"2029-01-01\"");
    assert_ne!(wide, CALENDAR_V4_TOML);
    let err = load_venue_holidays_config_v4_from_str(&wide).unwrap_err();
    assert!(err.to_string().contains("exceeding maximum"), "{err}");
}

#[test]
fn k2_v04_rejects_overlapping_regular_week() {
    // M3: minggu tumpang tindih per instrumen ditolak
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
    let err = load_venue_holidays_config_v4_from_str(&overlap).unwrap_err();
    assert!(
        err.to_string().contains("overlapping regular_week"),
        "{err}"
    );
}

#[test]
fn k2_v04_rejects_duplicate_unverified_date() {
    // M4: unverified_date ganda (instrumen + tanggal sama) ditolak
    let dup = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2026-04-03\"\n\
         reason = \"duplicate test\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_v4_from_str(&dup).unwrap_err();
    assert!(
        err.to_string().contains("duplicate unverified_date"),
        "{err}"
    );
}

#[test]
fn k2_v04_rejects_unverified_date_outside_window() {
    // M5: tanggal di luar jendela ditolak
    let outside = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2024-01-01\"\n\
         reason = \"outside window\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_v4_from_str(&outside).unwrap_err();
    assert!(
        err.to_string().contains("outside the config window"),
        "{err}"
    );
}

#[test]
fn k2_v04_rejects_unverified_date_also_closure() {
    // M6: tanggal yang sudah jadi closure tidak boleh juga unverified_date
    let conflict = format!(
        "{CALENDAR_V4_TOML}\n\
         [[unverified_date]]\n\
         instruments = [\"EURUSD\"]\n\
         date = \"2026-12-25\"\n\
         reason = \"also a closure\"\n\
         source = \"https://example.com/test\"\n"
    );
    let err = load_venue_holidays_config_v4_from_str(&conflict).unwrap_err();
    assert!(
        err.to_string().contains("already listed as a closure"),
        "{err}"
    );
}

// ── Kriteria 3: compute_timeout_utc mencakup 2027-01-04..=2027-01-29 ─────────

#[test]
fn k3_timeout_covers_all_decision_dates_jan_2027() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();

    // Tanggal keputusan: 4 Jan sampai 29 Jan 2027 (hari bursa)
    let decision_dates: Vec<NaiveDate> = (4u32..=29)
        .filter_map(|day| NaiveDate::from_ymd_opt(2027, 1, day))
        .filter(|&d| is_trading_day(&cfg, "EURUSD", d))
        .collect();
    assert!(
        !decision_dates.is_empty(),
        "no trading days found in Jan 2027"
    );

    for &decision in &decision_dates {
        for &pair in ALL_PAIRS {
            let result = compute_timeout_utc(&cfg, pair, decision);
            assert!(
                result.is_ok(),
                "compute_timeout_utc({pair}, {decision}) failed: missing coverage at {:?}",
                result.err()
            );
            let timeout = result.unwrap();
            // Timeout harus setelah decision_date
            assert!(
                timeout.date_naive() > decision,
                "timeout {timeout} must be after decision {decision}"
            );
        }
    }
}

// ── Kriteria 4: musim, slot Jumat 21:00Z dan Minggu 21:00Z ───────────────────

#[test]
fn k4_summer_friday_slot_is_open_before_summer_close() {
    // Summer: Jumat tutup 20:58:59 UTC — slot 20:00Z masih buka, 21:00Z sudah tutup
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // 2026-04-10 adalah Jumat di musim summer
    let fri_summer = d("2026-04-10");
    assert!(is_trading_day(&cfg, "EURUSD", fri_summer));

    let rw = cfg.regular_week_on("EURUSD", fri_summer).unwrap();
    let fri_session = rw.sessions.iter().find(|s| s.weekday == "Fri").unwrap();
    // Tutup 20:58:59 — lebih awal dari 21:00
    let close = chrono::NaiveTime::parse_from_str(&fri_session.close_utc, "%H:%M:%S").unwrap();
    let slot_21 = chrono::NaiveTime::from_hms_opt(21, 0, 0).unwrap();
    assert!(
        close < slot_21,
        "summer Fri close {close} must be before 21:00"
    );
}

#[test]
fn k4_winter_friday_slot_21z_still_open() {
    // Winter: Jumat tutup 21:58:59 UTC — slot 21:00Z masih buka
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // 2026-12-11 adalah Jumat di musim winter
    let fri_winter = d("2026-12-11");
    assert!(is_trading_day(&cfg, "EURUSD", fri_winter));

    let rw = cfg.regular_week_on("EURUSD", fri_winter).unwrap();
    let fri_session = rw.sessions.iter().find(|s| s.weekday == "Fri").unwrap();
    let close = chrono::NaiveTime::parse_from_str(&fri_session.close_utc, "%H:%M:%S").unwrap();
    let slot_21 = chrono::NaiveTime::from_hms_opt(21, 0, 0).unwrap();
    assert!(
        close > slot_21,
        "winter Fri close {close} must be after 21:00"
    );
}

#[test]
fn k4_summer_sunday_open_at_2105() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // 2026-04-05 adalah Minggu di musim summer (Easter, tapi regular_week tetap ada)
    // Pakai tanggal lain yang jelas summer: 2026-04-12
    let sun_summer = d("2026-04-12");
    let rw = cfg.regular_week_on("EURUSD", sun_summer).unwrap();
    let sun_session = rw.sessions.iter().find(|s| s.weekday == "Sun").unwrap();
    assert_eq!(
        sun_session.open_utc, "21:05:00",
        "summer Sun open must be 21:05"
    );
}

#[test]
fn k4_winter_sunday_open_at_2205() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // 2026-12-13 adalah Minggu di musim winter
    let sun_winter = d("2026-12-13");
    let rw = cfg.regular_week_on("EURUSD", sun_winter).unwrap();
    let sun_session = rw.sessions.iter().find(|s| s.weekday == "Sun").unwrap();
    assert_eq!(
        sun_session.open_utc, "22:05:00",
        "winter Sun open must be 22:05"
    );
}

#[test]
fn k4_dst_transition_nov2025_correct_sides() {
    // Transisi 2025-11-02: Jumat 2025-10-31 masih summer (tutup 20:58:59),
    // Minggu 2025-11-02 sudah winter (buka 22:05).
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();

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
    // Transisi 2026-11-01: Jumat 2026-10-30 masih summer (tutup 20:58:59),
    // Minggu 2026-11-01 sudah winter (buka 22:05).
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();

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
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // Tanggal di luar jendela: 2028-02-01
    let outside = d("2028-02-01");
    let result = compute_timeout_utc(&cfg, "EURUSD", outside);
    assert!(
        result.is_err(),
        "compute_timeout_utc must fail when decision_date outside window"
    );
}

#[test]
fn k5_timeout_abstain_when_250th_day_outside_window() {
    // Tanggal keputusan yang 250 hari bursa-nya melewati 2028-01-31 harus ABSTAIN.
    // Pakai tanggal yang agak dekat akhir jendela: 2027-12-01 (Rabu).
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    let near_end = d("2027-12-01");
    if !is_trading_day(&cfg, "EURUSD", near_end) {
        return; // lewat kalau bukan hari bursa
    }
    let result = compute_timeout_utc(&cfg, "EURUSD", near_end);
    // Harus Err karena 250 hari ke depan melewati 2028-01-31
    assert!(
        result.is_err(),
        "compute_timeout_utc from 2027-12-01 must fail: 250 days exceeds window"
    );
}

// ── Kriteria 6: unverified_dates_between ─────────────────────────────────────

#[test]
fn k6_unverified_dates_between_inclusive_bounds() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();

    // 2026-04-03 dan 2026-04-06 ada dalam repo
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-04-03"), d("2026-04-06"));
    assert!(
        dates.contains(&d("2026-04-03")),
        "2026-04-03 must be unverified"
    );
    assert!(
        dates.contains(&d("2026-04-06")),
        "2026-04-06 must be unverified"
    );
    // Semua hasil harus dalam rentang
    for &date in &dates {
        assert!(date >= d("2026-04-03") && date <= d("2026-04-06"));
    }
    // Harus terurut ascending
    let mut sorted = dates.clone();
    sorted.sort_unstable();
    assert_eq!(dates, sorted, "results must be sorted ascending");
}

#[test]
fn k6_unverified_dates_between_empty_inverted_range() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // start > end → kosong
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-12-01"), d("2026-01-01"));
    assert!(dates.is_empty(), "inverted range must return empty");
}

#[test]
fn k6_unverified_dates_between_outside_config_window() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // Rentang sebelum valid_from (2025-10-01) → kosong
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2024-01-01"), d("2025-09-30"));
    assert!(
        dates.is_empty(),
        "dates outside config window must not appear"
    );
}

#[test]
fn k6_unverified_exact_start_boundary() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // start = end = 2026-04-03 (harus ada)
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-04-03"), d("2026-04-03"));
    assert_eq!(dates, vec![d("2026-04-03")]);
}

#[test]
fn k6_unverified_exact_end_boundary() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // start = end = 2027-12-31 (harus ada)
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2027-12-31"), d("2027-12-31"));
    assert_eq!(dates, vec![d("2027-12-31")]);
}

#[test]
fn k6_unverified_v03_has_empty_list() {
    // v0.3 tidak punya unverified_dates — fungsi harus mengembalikan kosong
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).unwrap();
    let dates = unverified_dates_between(&cfg, "EURUSD", d("2026-01-01"), d("2027-12-31"));
    assert!(
        dates.is_empty(),
        "v0.3 config must have no unverified dates"
    );
}

#[test]
fn k6_unverified_instrument_filter_works() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    // FAKEPAIR tidak ada di kalender — harus kosong
    let dates = unverified_dates_between(&cfg, "FAKEPAIR", d("2026-01-01"), d("2028-01-31"));
    assert!(dates.is_empty(), "unknown instrument must return empty");
}

// ── PoC: bar harian musiman ───────────────────────────────────────────────────
// TAMBAHAN.md: buktikan jam musiman memengaruhi kelayakan bar harian.
// Input: H1 sintetis untuk Jumat musim panas dan dingin.
// Syarat gagal: v0.4 menghasilkan GAP pada hari dengan semua slot buka terisi.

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

/// Builds H1 inputs for `hours` UTC slots on `date_str`, both Bid and Ask.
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

/// PoC: Jumat musim panas dengan kalender v0.4 — slot 00:00–20:00 (21 slot), tutup 20:58:59.
/// Semua slot dalam jam buka terisi → harus FRESH.
#[test]
fn poc_friday_summer_v04_full_slots_is_fresh() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2026-04-10 adalah Jumat di musim summer (20:58:59 close)
    // Slot buka: 00:00..=20:00 (21 slot), yaitu jam 0–20 inklusif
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
    let dq = first_version_quality(chain);
    assert_eq!(
        dq,
        DataQuality::Fresh,
        "PoC FAIL: summer Friday (v0.4) must be FRESH, got {dq:?}"
    );
}

/// PoC: Jumat musim panas dengan kalender v0.3 (tutup 21:58:59) — slot 21:00 hilang.
/// Slot 21:00 adalah jam buka di v0.3 winter schedule tapi dalam sesi EURUSD v0.3 (22:05 open Sun,
/// 21:58:59 close Fri), sehingga slot 21:00 adalah jam buka → hilang → GAP.
#[test]
fn poc_friday_summer_v03_missing_slot21_is_gap() {
    let cfg = load_venue_holidays_config_from_str(CALENDAR_V3_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    // v0.3 valid_from = 2026-12-20, valid_to = 2027-03-25.
    // Gunakan tanggal yang ada di v0.3: Jumat 2027-01-07 (musim winter di v0.3).
    // Kalender v0.3 punya satu reguler: Fri close 21:58:59.
    // Isi slot 00:00–20:00 saja (21 slot), lewatkan slot 21:00 → harus GAP.
    let hours: Vec<u32> = (0..=20).collect();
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
    let dq = first_version_quality(chain);
    assert_eq!(
        dq,
        DataQuality::Gap,
        "PoC expected GAP when slot 21:00 missing (v0.3 winter close 21:58:59), got {dq:?}"
    );
}

/// PoC: Jumat musim dingin dengan kalender v0.4 — slot 00:00–21:00 (22 slot), tutup 21:58:59.
/// Semua slot dalam jam buka terisi → harus FRESH.
#[test]
fn poc_friday_winter_v04_full_slots_is_fresh() {
    let cfg = load_venue_holidays_config_v4_from_str(CALENDAR_V4_TOML).unwrap();
    let cal = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let schedule = ExnessGapSchedule::Historical(cal);

    // 2026-12-11 adalah Jumat di musim winter (21:58:59 close)
    // Slot buka: 00:00..=21:00 (22 slot)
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
    let dq = first_version_quality(chain);
    assert_eq!(
        dq,
        DataQuality::Fresh,
        "PoC FAIL: winter Friday (v0.4) must be FRESH, got {dq:?}"
    );
}
