//! Batch P0A-24 integration tests (`P0A-21-A5`, `P0A-21-A7`, `P0A-21-A9`, `K-46`, `K-53`).
//!
//! All tests use strictly synthetic data and invoke the real `aiges-worker` binary where CLI
//! behavior is under test.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration as StdDuration;

use aiges_data::derived_bars::{
    DERIVED_CALENDAR_NOT_APPLICABLE, DERIVED_DAILY_ALGORITHM_VERSION,
    DERIVED_DAILY_ALGORITHM_VERSION_V1, DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED,
};
use aiges_data::providers::exness::{exness_listing_id, HistoricalGapCalendar};
use aiges_domain::{
    load_venue_holidays_config_from_str, BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis,
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass,
    DataQuality, Decimal, InstrumentRegistration, Listing, ListingId, MarketClass, Observation,
    ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol,
    TimestampSet, VenueHolidayConfig, VenueId, VolumeKind,
};
use aiges_storage::{
    SqliteMarketStore, StoredDerivedDailyBar, DERIVED_DAILY_FULL_DIGEST_VERSION,
    DERIVED_DAILY_MARKET_DATA_DIGEST_VERSION,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc};
use rust_decimal_macros::dec;
use serde_json::Value;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn repo_cal_str() -> &'static str {
    include_str!("../../../config/venue_calendar.exness_v0_3.toml")
}

fn cal_with_dec22_early_close() -> String {
    format!(
        "{}\n[[closure]]\ninstruments = [\"EURUSD\"]\ndate = \"2026-12-22\"\nkind = \"early_close\"\nclose_utc = \"19:58:59\"\nname = \"Synthetic Early Close\"\nsource = \"owner_config_unverified\"\nobserved_utc = \"2026-12-22T00:00:00Z\"\nstatus = \"unverified\"\nreason = \"synthetic_early_close\"\n",
        repo_cal_str()
    )
}

fn cal_with_benign_comment_change() -> String {
    format!("{}\n# benign metadata-only change\n", repo_cal_str())
}

fn cal_2024_str() -> String {
    // `load_venue_holidays_config_from_str` enforces a max 366-day validity window.
    repo_cal_str()
        .replace("valid_from = \"2026-12-20\"", "valid_from = \"2024-01-01\"")
        .replace("valid_to = \"2027-03-25\"", "valid_to = \"2024-12-31\"")
        .replace("date = \"2026-12-24\"", "date = \"2024-12-24\"")
        .replace("date = \"2026-12-25\"", "date = \"2024-12-25\"")
        .replace("date = \"2027-01-01\"", "date = \"2024-01-01\"")
}

fn write_file(dir: &Path, name: &str, content: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, content).unwrap();
    p
}

fn fx_reg(symbol: &str, quote: &str) -> (ListingId, InstrumentRegistration) {
    let (sym, lid) = exness_listing_id(symbol).unwrap();
    let cid = CanonicalInstrumentId::new(&format!("forex:{sym}")).unwrap();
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
            price_currency: CurrencyCode::new(quote).unwrap(),
            settlement_currency: CurrencyCode::new(quote).unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    };
    (lid, reg)
}

fn crypto_reg(symbol: &str) -> (ListingId, InstrumentRegistration) {
    let (sym, lid) = exness_listing_id(symbol).unwrap();
    let cid = CanonicalInstrumentId::new(&format!("crypto:{sym}")).unwrap();
    let reg = InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class: MarketClass::Crypto,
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
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    };
    (lid, reg)
}

fn h1_obs_full(
    lid: &ListingId,
    start: DateTime<Utc>,
    basis: BarPriceBasis,
    quote: &str,
    high: Decimal,
    received: DateTime<Utc>,
) -> Observation {
    let end = start + Duration::hours(1);
    let mut timestamps = TimestampSet::received(received);
    timestamps.valid_from = Some(start);
    timestamps.valid_to = Some(end);
    timestamps.available_at = Some(end);
    timestamps.event_time = Some(start);
    Observation {
        listing_id: lid.clone(),
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(basis),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(dec!(1.1)),
            high: ObservationValue::present(high),
            low: ObservationValue::present(dec!(1.0)),
            close: ObservationValue::present(dec!(1.1)),
            volume: ObservationValue::present(dec!(1)),
            volume_kind: ObservationValue::present(VolumeKind::Tick),
            turnover: ObservationValue::not_applicable("fx"),
            trade_count: ObservationValue::not_applicable("fx"),
        }),
        unit: ObservationValue::present(CurrencyCode::new(quote).unwrap()),
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        timestamps,
        raw_reference: ObservationValue::missing("none"),
    }
}

fn h1_obs(lid: &ListingId, date: &str, hour: u32, high: Decimal, received: &str) -> Observation {
    let start = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(hour, 0, 0)
        .unwrap()
        .and_utc();
    h1_obs_full(lid, start, BarPriceBasis::Bid, "USD", high, ts(received))
}

fn persist(
    db: &Path,
    run_id: &str,
    reg: &InstrumentRegistration,
    bars: &[Observation],
    rec: DateTime<Utc>,
) {
    let art = RawArtifact {
        artifact_id: format!("art-{run_id}"),
        provider: reg.listing.provider_id.as_str().into(),
        source_product: "bars_h1".into(),
        file_name: format!("{run_id}.json"),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec![],
    };
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            run_id,
            "p0a24-synthetic",
            DataOriginClass::SyntheticFixture,
            rec,
            &art,
            reg,
            "H1",
            bars,
            &[],
            None,
        )
        .unwrap();
}

fn derive_cli(
    db: &Path,
    instrument: &str,
    weekend_rule: &str,
    cal: Option<&Path>,
    now_utc: &str,
    alg_override: Option<&str>,
) -> Value {
    let mut cmd = Command::new(bin_path());
    cmd.args([
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        instrument,
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        weekend_rule,
        "--now-utc",
        now_utc,
    ]);
    if let Some(p) = cal {
        cmd.args(["--calendar-config", p.to_str().unwrap()]);
    }
    if let Some(alg) = alg_override {
        cmd.args(["--algorithm-version", alg]);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "derive failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn daily_as_of(db: &Path, lid: &ListingId, cal_sha: &str, at: &str) -> StoredDerivedDailyBar {
    let s = SqliteMarketStore::open_existing_read_only(db).unwrap();
    let rows = s
        .load_derived_daily_bars_as_of(
            lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            cal_sha,
            ts(at),
        )
        .unwrap();
    assert_eq!(rows.len(), 1, "expected 1 daily bar at {at}");
    rows.into_iter().next().unwrap()
}

fn daily_as_of_for(
    db: &Path,
    lid: &ListingId,
    cal_sha: &str,
    date: &str,
    basis: BarPriceBasis,
    at: &str,
) -> StoredDerivedDailyBar {
    let td = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
    let s = SqliteMarketStore::open_existing_read_only(db).unwrap();
    let rows = s
        .load_derived_daily_bars_as_of(
            lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            cal_sha,
            ts(at),
        )
        .unwrap();
    rows.into_iter()
        .find(|b| b.trade_date == td && b.price_basis == basis)
        .unwrap_or_else(|| panic!("expected daily bar {date} {} at {at}", basis.as_str()))
}

fn h1_aggregate_as_of(db: &Path, lid: &ListingId, at: &str) -> (Option<Decimal>, usize) {
    let s = SqliteMarketStore::open_existing_read_only(db).unwrap();
    let rows = s.load_intraday_bars_as_of(lid, "H1", ts(at)).unwrap();
    let high = rows.iter().filter_map(|r| r.high).max();
    let count = rows.len();
    (high, count)
}

#[test]
fn bab1_all_eight_scenarios_and_report_fields_match_diminta() {
    let tmp = tempfile::tempdir().unwrap();
    let cal_old_str = repo_cal_str();
    let cal_new_str = cal_with_dec22_early_close();
    let cal_old = write_file(tmp.path(), "cal_old.toml", cal_old_str);
    let cal_new = write_file(tmp.path(), "cal_new.toml", &cal_new_str);
    let c_old = load_venue_holidays_config_from_str(cal_old_str).unwrap();
    let c_new = load_venue_holidays_config_from_str(&cal_new_str).unwrap();
    assert_eq!(c_old.version, c_new.version);
    assert_ne!(c_old.sha256, c_new.sha256);

    let cal24_str = cal_2024_str();
    let cal24 = write_file(tmp.path(), "cal_2024.toml", &cal24_str);
    let c24 = load_venue_holidays_config_from_str(&cal24_str).unwrap();

    let (lid, reg) = fx_reg("EURUSD", "USD");

    // --- A7 ---
    let db = tmp.path().join("a7.sqlite");
    let base23: Vec<_> = (0..24)
        .filter(|&h| h != 15)
        .map(|h| h1_obs(&lid, "2024-06-04", h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    persist(&db, "r1", &reg, &base23, ts("2024-06-05T12:00:00Z"));
    let j0 = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j0["calendar_version"], c24.version);
    assert_eq!(j0["calendar_sha256"], c24.sha256);
    assert_eq!(j0["invalid_bars_count"], 0);
    assert_eq!(j0["full_digest_version"], DERIVED_DAILY_FULL_DIGEST_VERSION);
    assert_eq!(
        j0["market_data_digest_version"],
        DERIVED_DAILY_MARKET_DATA_DIGEST_VERSION
    );

    persist(
        &db,
        "r2",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            10,
            dec!(1.5),
            "2024-06-06T12:00:00Z",
        )],
        ts("2024-06-06T12:00:00Z"),
    );
    persist(
        &db,
        "r3",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            15,
            dec!(1.9),
            "2024-06-08T12:00:00Z",
        )],
        ts("2024-06-08T12:00:00Z"),
    );
    let j1 = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j1["versions_corrected"], 2);
    let a7_5 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-05T12:00:00Z");
    let a7_7 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-07T00:00:00Z");
    let a7_9 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-09T00:00:00Z");
    assert_eq!(
        (a7_5.high, a7_5.input_bar_count, a7_5.data_quality),
        (Some(dec!(1.2)), 23, DataQuality::Gap)
    );
    assert_eq!(
        (
            a7_7.high,
            a7_7.input_bar_count,
            a7_7.data_quality,
            a7_7.received_at
        ),
        (
            Some(dec!(1.5)),
            23,
            DataQuality::Gap,
            ts("2024-06-06T12:00:00Z")
        )
    );
    assert_eq!(
        (a7_9.high, a7_9.input_bar_count, a7_9.data_quality),
        (Some(dec!(1.9)), 24, DataQuality::Fresh)
    );
    assert_eq!(a7_7.calendar_version, c24.version);
    assert_eq!(a7_7.calendar_sha256, c24.sha256);

    // Criterion 7 (M12): rerun adds 0 rows and keeps all three digests identical.
    let j_rerun = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j_rerun["versions_inserted"], 0);
    assert_eq!(j_rerun["versions_corrected"], 0);
    assert_eq!(j_rerun["versions_unchanged"], 1);
    assert_eq!(
        j_rerun["canonical_digest_sha256"],
        j1["canonical_digest_sha256"]
    );
    assert_eq!(j_rerun["full_digest_sha256"], j1["full_digest_sha256"]);
    assert_eq!(
        j_rerun["market_data_digest_sha256"],
        j1["market_data_digest_sha256"]
    );

    // --- A9a (job runs once) ---
    let db = tmp.path().join("a9a.sqlite");
    let base24: Vec<_> = (0..24)
        .map(|h| h1_obs(&lid, "2024-06-04", h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    persist(&db, "r1", &reg, &base24, ts("2024-06-05T12:00:00Z"));
    persist(
        &db,
        "r2",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            10,
            dec!(1.5),
            "2024-06-10T12:00:00Z",
        )],
        ts("2024-06-10T12:00:00Z"),
    );
    persist(
        &db,
        "r3",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            10,
            dec!(1.7),
            "2024-06-08T12:00:00Z",
        )],
        ts("2024-06-08T12:00:00Z"),
    );
    let ja9a = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(ja9a["invalid_bars_count"], 1);
    for at in ["2024-06-09T00:00:00Z", "2024-06-11T00:00:00Z"] {
        let d = daily_as_of(&db, &lid, &c24.sha256, at);
        let (h_hi, h_cnt) = h1_aggregate_as_of(&db, &lid, at);
        assert_eq!(d.high, Some(dec!(1.7)), "A9a at {at}");
        assert_eq!(d.high, h_hi, "A9a daily==H1 high at {at}");
        assert_eq!(d.input_bar_count, h_cnt, "A9a count at {at}");
        assert_eq!(d.data_quality, DataQuality::Invalid, "A9a label at {at}");
        assert_eq!(
            d.quality_reason.as_deref(),
            Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
        );
        assert!(d.has_data_quality_block());
    }

    // --- A9b (job runs between corrections) ---
    let db = tmp.path().join("a9b.sqlite");
    persist(&db, "r1", &reg, &base24, ts("2024-06-05T12:00:00Z"));
    let _ = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    persist(
        &db,
        "r2",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            10,
            dec!(1.5),
            "2024-06-10T12:00:00Z",
        )],
        ts("2024-06-10T12:00:00Z"),
    );
    let _ = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    persist(
        &db,
        "r3",
        &reg,
        &[h1_obs(
            &lid,
            "2024-06-04",
            10,
            dec!(1.7),
            "2024-06-08T12:00:00Z",
        )],
        ts("2024-06-08T12:00:00Z"),
    );
    let ja9b = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert!(ja9b["versions_corrected"].as_u64().unwrap() >= 1);
    assert_eq!(ja9b["invalid_bars_count"], 1);
    for at in ["2024-06-09T00:00:00Z", "2024-06-11T00:00:00Z"] {
        let d = daily_as_of(&db, &lid, &c24.sha256, at);
        let (h_hi, h_cnt) = h1_aggregate_as_of(&db, &lid, at);
        assert_eq!(d.high, Some(dec!(1.7)), "A9b at {at}");
        assert_eq!(d.high, h_hi, "A9b daily==H1 high at {at}");
        assert_eq!(d.input_bar_count, h_cnt, "A9b count at {at}");
        assert_eq!(d.data_quality, DataQuality::Invalid, "A9b label at {at}");
        assert_eq!(
            d.quality_reason.as_deref(),
            Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
        );
        assert!(d.has_data_quality_block());
    }

    // --- G1 (once and step-by-step) ---
    for step in [false, true] {
        let db = tmp.path().join(format!("g1_{step}.sqlite"));
        persist(&db, "r1", &reg, &base23, ts("2024-06-05T12:00:00Z"));
        let _ = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );
        persist(
            &db,
            "r2",
            &reg,
            &[h1_obs(
                &lid,
                "2024-06-04",
                10,
                dec!(1.5),
                "2024-06-10T12:00:00Z",
            )],
            ts("2024-06-10T12:00:00Z"),
        );
        if step {
            let _ = derive_cli(
                &db,
                "EURUSD",
                "merge_sunday_into_monday",
                Some(&cal24),
                "2024-07-01T00:00:00Z",
                None,
            );
        }
        persist(
            &db,
            "r3",
            &reg,
            &[h1_obs(
                &lid,
                "2024-06-04",
                15,
                dec!(1.3),
                "2024-06-08T12:00:00Z",
            )],
            ts("2024-06-08T12:00:00Z"),
        );
        let jg1 = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );
        assert_eq!(jg1["invalid_bars_count"], 1, "G1 step={step}");
        let d9 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-09T00:00:00Z");
        let d11 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-11T00:00:00Z");
        assert_eq!(
            (
                d9.high,
                d9.input_bar_count,
                d9.data_quality,
                d9.quality_reason.as_deref()
            ),
            (
                Some(dec!(1.3)),
                24,
                DataQuality::Invalid,
                Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
            ),
            "G1 step={step} Jun 9"
        );
        assert_eq!(
            (
                d11.high,
                d11.input_bar_count,
                d11.data_quality,
                d11.quality_reason.as_deref()
            ),
            (
                Some(dec!(1.5)),
                24,
                DataQuality::Invalid,
                Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
            ),
            "G1 step={step} Jun 11"
        );
    }

    // --- G2 and G3 (once and step-by-step) ---
    for step in [false, true] {
        let db = tmp.path().join(format!("g23_{step}.sqlite"));
        persist(&db, "r1", &reg, &base23, ts("2024-06-05T12:00:00Z"));
        let _ = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );
        persist(
            &db,
            "r2",
            &reg,
            &[h1_obs(
                &lid,
                "2024-06-04",
                15,
                dec!(1.3),
                "2024-06-10T12:00:00Z",
            )],
            ts("2024-06-10T12:00:00Z"),
        );
        if step {
            let _ = derive_cli(
                &db,
                "EURUSD",
                "merge_sunday_into_monday",
                Some(&cal24),
                "2024-07-01T00:00:00Z",
                None,
            );
        }
        persist(
            &db,
            "r3",
            &reg,
            &[h1_obs(
                &lid,
                "2024-06-04",
                15,
                dec!(1.7),
                "2024-06-08T12:00:00Z",
            )],
            ts("2024-06-08T12:00:00Z"),
        );
        let jg2 = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );
        assert_eq!(jg2["invalid_bars_count"], 1, "G2 step={step}");
        let d9 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-09T00:00:00Z");
        let d11 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-11T00:00:00Z");
        assert_eq!(
            (d9.high, d9.input_bar_count, d9.data_quality),
            (Some(dec!(1.2)), 23, DataQuality::Gap),
            "G2 step={step} Jun 9"
        );
        assert_eq!(
            (
                d11.high,
                d11.input_bar_count,
                d11.data_quality,
                d11.quality_reason.as_deref()
            ),
            (
                Some(dec!(1.7)),
                24,
                DataQuality::Invalid,
                Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
            ),
            "G2 step={step} Jun 11"
        );

        // G3 continuation: normal correction replaces untrusted row, label recovers to FRESH.
        persist(
            &db,
            "r4",
            &reg,
            &[h1_obs(
                &lid,
                "2024-06-04",
                15,
                dec!(1.4),
                "2024-06-12T12:00:00Z",
            )],
            ts("2024-06-12T12:00:00Z"),
        );
        let jg3 = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );
        assert_eq!(jg3["invalid_bars_count"], 0, "G3 step={step}");
        let d13 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-13T00:00:00Z");
        assert_eq!(
            (
                d13.high,
                d13.input_bar_count,
                d13.data_quality,
                d13.quality_reason
            ),
            (Some(dec!(1.4)), 24, DataQuality::Fresh, None),
            "G3 step={step} Jun 13"
        );
        // Earlier G2 snapshot on Jun 11 remains INVALID.
        let d11_after = daily_as_of(&db, &lid, &c24.sha256, "2024-06-11T00:00:00Z");
        assert_eq!(d11_after.data_quality, DataQuality::Invalid);
    }

    // --- A5a & A5b (same version string, different SHA-256) ---
    let dec22_20: Vec<_> = (0..20)
        .map(|h| h1_obs(&lid, "2026-12-22", h, dec!(1.2), "2026-12-23T01:00:00Z"))
        .collect();
    for (name, first_cal, first_cfg, first_q, second_cal, second_cfg, second_q) in [
        (
            "a5a",
            &cal_old,
            &c_old,
            DataQuality::Gap,
            &cal_new,
            &c_new,
            DataQuality::Fresh,
        ),
        (
            "a5b",
            &cal_new,
            &c_new,
            DataQuality::Fresh,
            &cal_old,
            &c_old,
            DataQuality::Gap,
        ),
    ] {
        let db = tmp.path().join(format!("{name}.sqlite"));
        persist(&db, "r1", &reg, &dec22_20, ts("2026-12-23T01:00:00Z"));
        let j1 = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(first_cal),
            "2026-12-23T12:00:00Z",
            None,
        );
        let j2 = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(second_cal),
            "2026-12-23T12:00:00Z",
            None,
        );
        assert_eq!(j1["versions_inserted"], 1, "{name}");
        assert_eq!(j2["versions_inserted"], 1, "{name}");
        assert_eq!(j2["versions_corrected"], 0, "{name}");
        assert_eq!(j1["calendar_sha256"], first_cfg.sha256, "{name}");
        assert_eq!(j2["calendar_sha256"], second_cfg.sha256, "{name}");

        let b1 = daily_as_of(&db, &lid, &first_cfg.sha256, "2026-12-23T12:00:00Z");
        let b2 = daily_as_of(&db, &lid, &second_cfg.sha256, "2026-12-23T12:00:00Z");
        assert_eq!(b1.data_quality, first_q, "{name} old series unchanged");
        assert_eq!(b2.data_quality, second_q, "{name} new series created");
        assert_eq!(b1.calendar_sha256, first_cfg.sha256);
        assert_eq!(b2.calendar_sha256, second_cfg.sha256);

        // Criterion 13 (M18): same OHLCV under two calendars -> same market_data_digest, different full_digest.
        assert_eq!(
            j1["market_data_digest_sha256"], j2["market_data_digest_sha256"],
            "{name} market data digest must ignore label and calendar"
        );
        assert_ne!(
            j1["full_digest_sha256"], j2["full_digest_sha256"],
            "{name} full digest must include label and calendar"
        );

        // Criterion 3 (M4): unknown calendar SHA returns empty, never another series.
        let s = SqliteMarketStore::open_existing_read_only(&db).unwrap();
        assert!(s
            .load_derived_daily_bars(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                "never-used-sha",
            )
            .unwrap()
            .is_empty());
        assert!(s
            .load_derived_daily_bars_as_of(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                "never-used-sha",
                ts("2026-12-23T12:00:00Z"),
            )
            .unwrap()
            .is_empty());
    }

    // Criterion 13 (M18) also for FRESH vs FRESH (identical OHLCV and label, different calendar SHA).
    let cal_meta_str = cal_with_benign_comment_change();
    let cal_meta = write_file(tmp.path(), "cal_meta.toml", &cal_meta_str);
    let c_meta = load_venue_holidays_config_from_str(&cal_meta_str).unwrap();
    assert_ne!(c_old.sha256, c_meta.sha256);
    let db_ff = tmp.path().join("fresh_vs_fresh.sqlite");
    let full24: Vec<_> = (0..24)
        .map(|h| h1_obs(&lid, "2026-12-22", h, dec!(1.2), "2026-12-23T01:00:00Z"))
        .collect();
    persist(&db_ff, "r1", &reg, &full24, ts("2026-12-23T01:00:00Z"));
    let jf1 = derive_cli(
        &db_ff,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal_old),
        "2026-12-23T12:00:00Z",
        None,
    );
    let jf2 = derive_cli(
        &db_ff,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal_meta),
        "2026-12-23T12:00:00Z",
        None,
    );
    assert_eq!(jf1["bars_by_quality"]["FRESH"], 1);
    assert_eq!(jf2["bars_by_quality"]["FRESH"], 1);
    assert_eq!(
        jf1["market_data_digest_sha256"], jf2["market_data_digest_sha256"],
        "FRESH vs FRESH must share market_data_digest"
    );
    assert_ne!(
        jf1["full_digest_sha256"], jf2["full_digest_sha256"],
        "FRESH vs FRESH with different calendar SHA must differ in full_digest"
    );
}

/// Audit P0A-24: a new calendar generation takes its first version from every H1 stored so far. The
/// first-version inputs of another calendar must not turn those H1 bars into late arrivals.
#[test]
fn new_calendar_generation_ignores_first_version_inputs_of_other_calendars() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("gen.sqlite");
    let cal_a_str = cal_2024_str();
    let cal_b_str = format!("{cal_a_str}\n# second calendar generation\n");
    let cal_a = write_file(tmp.path(), "a.toml", &cal_a_str);
    let cal_b = write_file(tmp.path(), "b.toml", &cal_b_str);
    let sha_a = load_venue_holidays_config_from_str(&cal_a_str)
        .unwrap()
        .sha256;
    let sha_b = load_venue_holidays_config_from_str(&cal_b_str)
        .unwrap()
        .sha256;
    assert_ne!(sha_a, sha_b);
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let derive = |cal: &Path| {
        derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(cal),
            "2024-07-01T00:00:00Z",
            None,
        )
    };

    let base23: Vec<_> = (0..24)
        .filter(|&h| h != 15)
        .map(|h| h1_obs(&lid, "2024-06-04", h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    persist(&db, "r1", &reg, &base23, ts("2024-06-05T12:00:00Z"));
    derive(&cal_a);
    let late = ts("2024-06-08T12:00:00Z");
    let late_h1 = h1_obs(&lid, "2024-06-04", 15, dec!(1.9), "2024-06-08T12:00:00Z");
    persist(&db, "r2", &reg, &[late_h1], late);
    derive(&cal_a);
    let j = derive(&cal_b);
    assert_eq!(j["versions_inserted"], 1);
    assert_eq!(j["versions_corrected"], 0);

    let a = daily_as_of(&db, &lid, &sha_a, "2024-06-07T00:00:00Z");
    assert_eq!(
        (a.high, a.input_bar_count, a.data_quality),
        (Some(dec!(1.2)), 23, DataQuality::Gap)
    );
    let b = daily_as_of(&db, &lid, &sha_b, "2024-06-07T00:00:00Z");
    assert_eq!(b.corrects, None);
    assert_eq!(
        (b.high, b.input_bar_count, b.data_quality),
        (Some(dec!(1.9)), 24, DataQuality::Fresh)
    );
}

#[test]
fn criterion4_crypto_uses_not_applicable_sentinel_and_rejects_duplicate_first() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("crypto.sqlite");
    let (lid, reg) = crypto_reg("BTCUSD");
    let bars: Vec<_> = (0..24)
        .map(|h| h1_obs(&lid, "2026-12-22", h, dec!(90000), "2026-12-23T01:00:00Z"))
        .collect();
    persist(&db, "c1", &reg, &bars, ts("2026-12-23T01:00:00Z"));

    let j = derive_cli(
        &db,
        "BTCUSD",
        "calendar_day",
        None,
        "2026-12-23T12:00:00Z",
        None,
    );
    assert_eq!(j["calendar_version"], DERIVED_CALENDAR_NOT_APPLICABLE);
    assert_eq!(j["calendar_sha256"], DERIVED_CALENDAR_NOT_APPLICABLE);
    assert_eq!(j["invalid_bars_count"], 0);
    assert_eq!(j["versions_inserted"], 1);

    let s = SqliteMarketStore::open(&db).unwrap();
    let stored = s
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "calendar_day",
            DERIVED_DAILY_ALGORITHM_VERSION,
            DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].calendar_version, DERIVED_CALENDAR_NOT_APPLICABLE);
    assert_eq!(stored[0].calendar_sha256, DERIVED_CALENDAR_NOT_APPLICABLE);
}

#[test]
fn criterion9_v1_algorithm_flag_reproduces_all_eight_p0a23_digests() {
    let tmp = tempfile::tempdir().unwrap();
    let cal_path = write_file(tmp.path(), "cal.toml", repo_cal_str());
    let cal_cfg: VenueHolidayConfig = load_venue_holidays_config_from_str(repo_cal_str()).unwrap();

    // Exact pre-P0A-24 canonical digests recorded in `p0a23_calendar_mapping_guard.rs`.
    let fx_cases: &[(&str, &str, i64, u8, &str)] = &[
        (
            "EURUSD",
            "USD",
            105_000,
            5,
            "3c4803bf0b494c86faede8e32bb30684ac93e442fac580287d6d78d4c0865b2e",
        ),
        (
            "GBPUSD",
            "USD",
            125_000,
            5,
            "9352f3195d0460233d8ceed42d0fda6c41409a84ccd79e375b164cad0d9e424d",
        ),
        (
            "USDJPY",
            "JPY",
            150_000,
            3,
            "28d31c29f344933197a66c6386537780fe7bf3fc565ab8b589eeca38dd56fcbc",
        ),
        (
            "AUDUSD",
            "USD",
            65_000,
            5,
            "e2039b7ca9a5cffb7434d55b899ada47d9ffde959bb91170ee233394992406f2",
        ),
        (
            "USDCAD",
            "CAD",
            140_000,
            5,
            "6cde99127d820fca31d53f65fea00d62b6b91f38f30323c9917e37e0f4c35db9",
        ),
        (
            "USDCHF",
            "CHF",
            88_000,
            5,
            "5b98d292de9756862e74f62f9677e6ffcdfc6c052de46a20d28fe36cf3029bf3",
        ),
        (
            "NZDUSD",
            "USD",
            58_000,
            5,
            "75f93c10fa302bef640f4088eb86eaa4ecdf8fb99d1cd0bbb84205287cfd0929",
        ),
    ];

    use aiges_data::providers::exness::{
        exness_registration_from_condition, normalize_and_validate_exness_page,
        ExnessBarConditions, EXNESS_PIPELINE_VERSION,
    };
    use serde_json::json;
    use std::collections::HashSet;

    let fmt_price = |units: i64, digits: u8| {
        let scale = 10_i64.pow(u32::from(digits));
        let whole = units / scale;
        let frac = (units % scale).abs();
        format!("{whole}.{frac:0width$}", width = usize::from(digits))
    };
    let candle_at = |time: &str, base_units: i64, digits: u8| {
        let step = 10_i64.pow(u32::from(digits.saturating_sub(3)));
        json!({
            "time": time,
            "bid": {
                "open": fmt_price(base_units, digits),
                "high": fmt_price(base_units + 5 * step, digits),
                "low": fmt_price(base_units - 2 * step, digits),
                "close": fmt_price(base_units + 3 * step, digits)
            },
            "ask": {
                "open": fmt_price(base_units + step, digits),
                "high": fmt_price(base_units + 6 * step, digits),
                "low": fmt_price(base_units - step, digits),
                "close": fmt_price(base_units + 4 * step, digits)
            },
            "volume": 100
        })
    };
    let rec = ts("2026-12-20T01:00:00Z");

    for &(sym, quote, base_units, digits, expected_v1_digest) in fx_cases {
        let db = tmp.path().join(format!("v1_{sym}.sqlite"));
        let mut candles = vec![
            candle_at("2026-12-11T21:00:00Z", base_units, digits),
            candle_at("2026-12-13T22:00:00Z", base_units, digits),
            candle_at("2026-12-13T23:00:00Z", base_units, digits),
        ];
        for hr in 0..24 {
            candles.push(candle_at(
                &format!("2026-12-14T{hr:02}:00:00Z"),
                base_units + i64::from(hr),
                digits,
            ));
        }
        let cond = json!({
            "category": "Majors",
            "base_currency": &sym[..3],
            "quote_currency": quote,
            "point_digits": digits
        });
        let reg = exness_registration_from_condition(sym, &cond).unwrap();
        let cal = HistoricalGapCalendar::from_venue_calendar_config(sym, &cal_cfg);
        let bar_cond =
            ExnessBarConditions::from_provider_condition_with_calendar(&reg, &cond, Some(&cal))
                .unwrap();
        let page_json = json!({ "candles": candles });
        let raw_bytes = serde_json::to_vec(&page_json).unwrap();
        let mut seen = HashSet::new();
        let mut last_ts = None;
        let norm = normalize_and_validate_exness_page(
            &reg,
            &bar_cond,
            "H1",
            "/synthetic",
            &raw_bytes,
            &page_json,
            DataOriginClass::SyntheticFixture,
            rec,
            &mut seen,
            &mut last_ts,
        )
        .unwrap();
        let bars: Vec<_> = norm
            .bars
            .into_iter()
            .map(|mut b| {
                b.timestamps.valid_to = b.timestamps.available_at;
                b
            })
            .collect();
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store
            .persist_intraday_page(
                &format!("v1-{sym}"),
                EXNESS_PIPELINE_VERSION,
                DataOriginClass::SyntheticFixture,
                rec,
                &norm.artifact,
                &reg,
                "H1",
                &bars,
                &norm.quarantine,
                None,
            )
            .unwrap();
        drop(store);

        let j = derive_cli(
            &db,
            sym,
            "merge_sunday_into_monday",
            Some(&cal_path),
            "2026-12-15T01:00:00Z",
            Some(DERIVED_DAILY_ALGORITHM_VERSION_V1),
        );
        assert_eq!(
            j["canonical_digest_sha256"].as_str().unwrap(),
            expected_v1_digest,
            "v1 parity failed for {sym}"
        );
        let ro_v1 = SqliteMarketStore::open_existing_read_only(&db).unwrap();
        let v1_rows = ro_v1
            .load_derived_daily_bars(
                &reg.listing.listing_id,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION_V1,
                &cal_cfg.sha256,
            )
            .unwrap();
        assert_eq!(v1_rows.len(), 4, "v1 row count for {sym}");
        assert!(
            v1_rows.iter().all(|b| b.received_at == rec),
            "v1 received_at parity failed for {sym}"
        );
        drop(ro_v1);

        let j_v2 = derive_cli(
            &db,
            sym,
            "merge_sunday_into_monday",
            Some(&cal_path),
            "2026-12-15T01:00:00Z",
            None,
        );
        println!(
            "V2_DIGEST|{sym}|{}",
            j_v2["canonical_digest_sha256"].as_str().unwrap()
        );
    }

    // Crypto BTCUSD v1 parity.
    let db_btc = tmp.path().join("v1_BTCUSD.sqlite");
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let sessions: Value = Value::Array(
        days.iter()
            .map(|d| {
                json!({
                    "trade_mode": "enabled",
                    "week_start_time": format!("{d}, 00:00:00"),
                    "week_end_time": format!("{d}, 23:59:59")
                })
            })
            .collect(),
    );
    let cond_btc = json!({
        "category": "Crypto",
        "base_currency": "BTC",
        "quote_currency": "USD",
        "point_digits": 2,
        "trade_sessions": sessions
    });
    let mut btc_candles = Vec::new();
    for day in [13_u32, 14_u32] {
        for hr in 0..24 {
            btc_candles.push(candle_at(
                &format!("2026-12-{day:02}T{hr:02}:00:00Z"),
                8_600_000 + i64::from(day * 100 + hr),
                2,
            ));
        }
    }
    let reg_btc = exness_registration_from_condition("BTCUSD", &cond_btc).unwrap();
    let bc_btc =
        ExnessBarConditions::from_provider_condition_with_calendar(&reg_btc, &cond_btc, None)
            .unwrap();
    let page_btc = json!({ "candles": btc_candles });
    let raw_btc = serde_json::to_vec(&page_btc).unwrap();
    let mut seen = HashSet::new();
    let mut last_ts = None;
    let norm_btc = normalize_and_validate_exness_page(
        &reg_btc,
        &bc_btc,
        "H1",
        "/synthetic",
        &raw_btc,
        &page_btc,
        DataOriginClass::SyntheticFixture,
        rec,
        &mut seen,
        &mut last_ts,
    )
    .unwrap();
    let bars_btc: Vec<_> = norm_btc
        .bars
        .into_iter()
        .map(|mut b| {
            b.timestamps.valid_to = b.timestamps.available_at;
            b
        })
        .collect();
    let mut store_btc = SqliteMarketStore::open(&db_btc).unwrap();
    store_btc
        .persist_intraday_page(
            "v1-BTCUSD",
            EXNESS_PIPELINE_VERSION,
            DataOriginClass::SyntheticFixture,
            rec,
            &norm_btc.artifact,
            &reg_btc,
            "H1",
            &bars_btc,
            &norm_btc.quarantine,
            None,
        )
        .unwrap();
    drop(store_btc);

    let j_btc = derive_cli(
        &db_btc,
        "BTCUSD",
        "calendar_day",
        None,
        "2026-12-15T01:00:00Z",
        Some(DERIVED_DAILY_ALGORITHM_VERSION_V1),
    );
    assert_eq!(
        j_btc["canonical_digest_sha256"].as_str().unwrap(),
        "9b1b8ef33c2bb314cb6b65fae2a4694376e9055e638a61f613ccdbaccf62b454",
        "v1 parity failed for BTCUSD"
    );
    let ro_btc = SqliteMarketStore::open_existing_read_only(&db_btc).unwrap();
    let btc_v1_rows = ro_btc
        .load_derived_daily_bars(
            &reg_btc.listing.listing_id,
            "00:00",
            "calendar_day",
            DERIVED_DAILY_ALGORITHM_VERSION_V1,
            DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap();
    assert_eq!(btc_v1_rows.len(), 4);
    assert!(btc_v1_rows.iter().all(|b| b.received_at == rec));
    drop(ro_btc);

    let j_btc_v2 = derive_cli(
        &db_btc,
        "BTCUSD",
        "calendar_day",
        None,
        "2026-12-15T01:00:00Z",
        None,
    );
    println!(
        "V2_DIGEST|BTCUSD|{}",
        j_btc_v2["canonical_digest_sha256"].as_str().unwrap()
    );
}

#[test]
fn criterion12_cross_day_ask_backward_clock_before_period_end_and_equal_received_at() {
    let tmp = tempfile::tempdir().unwrap();
    let cal24_str = cal_2024_str();
    let cal24 = write_file(tmp.path(), "cal_2024.toml", &cal24_str);
    let c24 = load_venue_holidays_config_from_str(&cal24_str).unwrap();
    let (lid, reg) = fx_reg("EURUSD", "USD");

    // 1. M14 via CLI: Ask row on 2024-06-03 has later received_at than Bid correction on 2024-06-04.
    let db_m14 = tmp.path().join("m14.sqlite");
    let jun4_bid: Vec<_> = (0..24)
        .map(|h| h1_obs(&lid, "2024-06-04", h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    persist(&db_m14, "r1", &reg, &jun4_bid, ts("2024-06-05T12:00:00Z"));
    let jun3_ask = h1_obs_full(
        &lid,
        ts("2024-06-03T10:00:00Z"),
        BarPriceBasis::Ask,
        "USD",
        dec!(1.2),
        ts("2024-06-10T00:00:00Z"),
    );
    persist(&db_m14, "r2", &reg, &[jun3_ask], ts("2024-06-10T00:00:00Z"));
    let jun4_corr = h1_obs(&lid, "2024-06-04", 10, dec!(1.6), "2024-06-08T00:00:00Z");
    persist(
        &db_m14,
        "r3",
        &reg,
        &[jun4_corr],
        ts("2024-06-08T00:00:00Z"),
    );
    let jm14 = derive_cli(
        &db_m14,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(jm14["invalid_bars_count"], 1);
    let b = daily_as_of_for(
        &db_m14,
        &lid,
        &c24.sha256,
        "2024-06-04",
        BarPriceBasis::Bid,
        "2024-06-09T00:00:00Z",
    );
    assert_eq!(b.data_quality, DataQuality::Invalid);
    assert_eq!(
        b.quality_reason.as_deref(),
        Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
    );
    assert!(b.has_data_quality_block());

    // 2. M19 via CLI: correction received 1s before its own period_end (monotonic prior received_at).
    let db_m19 = tmp.path().join("m19.sqlite");
    let mut init_bars = Vec::new();
    for h in 0..24 {
        let start = ts("2024-06-04T00:00:00Z") + Duration::hours(i64::from(h));
        let end = start + Duration::hours(1);
        init_bars.push(h1_obs_full(
            &lid,
            start,
            BarPriceBasis::Bid,
            "USD",
            dec!(1.2),
            end,
        ));
    }
    persist(&db_m19, "r1", &reg, &init_bars, ts("2024-06-05T00:00:00Z"));
    let bad_corr = h1_obs_full(
        &lid,
        ts("2024-06-04T23:00:00Z"),
        BarPriceBasis::Bid,
        "USD",
        dec!(1.8),
        ts("2024-06-04T23:59:59Z"),
    );
    // Keep observation monotonic vs an earlier hour? Actually prior max received_at is 2024-06-05T00:00:00Z,
    // so test M19 specifically on a single-bar partial day where max_received_before <= bad_corr.received_at!
    persist(&db_m19, "r2", &reg, &[bad_corr], ts("2024-06-04T23:59:59Z"));
    let jm19 = derive_cli(
        &db_m19,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(jm19["invalid_bars_count"], 1);

    let db_m19_iso = tmp.path().join("m19_iso.sqlite");
    let h23_init = h1_obs_full(
        &lid,
        ts("2024-06-04T23:00:00Z"),
        BarPriceBasis::Bid,
        "USD",
        dec!(1.2),
        ts("2024-06-04T23:30:00Z"),
    );
    persist(
        &db_m19_iso,
        "r1",
        &reg,
        &[h23_init],
        ts("2024-06-04T23:30:00Z"),
    );
    let _ = derive_cli(
        &db_m19_iso,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    // Monotonic received_at (23:59:59 > 23:30:00), yet STILL < period_end (2024-06-05T00:00:00Z)!
    let h23_early = h1_obs_full(
        &lid,
        ts("2024-06-04T23:00:00Z"),
        BarPriceBasis::Bid,
        "USD",
        dec!(1.8),
        ts("2024-06-04T23:59:59Z"),
    );
    persist(
        &db_m19_iso,
        "r2",
        &reg,
        &[h23_early],
        ts("2024-06-04T23:59:59Z"),
    );
    let jm19_iso = derive_cli(
        &db_m19_iso,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(jm19_iso["invalid_bars_count"], 1);
    let b_iso = daily_as_of(&db_m19_iso, &lid, &c24.sha256, "2024-06-05T00:00:00Z");
    assert_eq!(b_iso.data_quality, DataQuality::Invalid);
    assert_eq!(
        b_iso.quality_reason.as_deref(),
        Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
    );

    // 3. Exact equal received_at (equal to prior row and equal to period_end) -> NOT untrusted.
    let db_eq = tmp.path().join("eq.sqlite");
    persist(&db_eq, "r1", &reg, &jun4_bid, ts("2024-06-05T12:00:00Z"));
    let eq_corr = h1_obs(&lid, "2024-06-04", 10, dec!(1.4), "2024-06-05T12:00:00Z");
    persist(&db_eq, "r2", &reg, &[eq_corr], ts("2024-06-05T12:00:00Z"));
    let jeq = derive_cli(
        &db_eq,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(jeq["invalid_bars_count"], 0);
    let b_eq = daily_as_of(&db_eq, &lid, &c24.sha256, "2024-06-05T12:00:00Z");
    assert_eq!(b_eq.data_quality, DataQuality::Fresh);
    assert_eq!(b_eq.quality_reason, None);
    assert!(!b_eq.has_data_quality_block());
}

#[test]
fn criterion12_label_only_change_via_cli_persists_new_version_and_recovers() {
    let tmp = tempfile::tempdir().unwrap();
    let cal24_str = cal_2024_str();
    let cal24 = write_file(tmp.path(), "cal_2024.toml", &cal24_str);
    let c24 = load_venue_holidays_config_from_str(&cal24_str).unwrap();
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let db = tmp.path().join("m17_cli.sqlite");

    let with_trade_count = |hour: u32, rec: &str, tc: u64| {
        let mut obs = h1_obs(&lid, "2024-06-04", hour, dec!(1.2), rec);
        if let ObservationKind::Bar(ref mut bar) = obs.kind {
            bar.trade_count = ObservationValue::present(tc);
        }
        obs
    };

    let init: Vec<_> = (0..24)
        .map(|h| with_trade_count(h, "2024-06-05T12:00:00Z", 10))
        .collect();
    persist(&db, "r1", &reg, &init, ts("2024-06-05T12:00:00Z"));
    let j1 = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j1["versions_inserted"], 1);
    assert_eq!(j1["invalid_bars_count"], 0);
    let v1 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-05T12:00:00Z");
    assert_eq!(v1.data_quality, DataQuality::Fresh);
    assert!(!v1.has_data_quality_block());

    // Backward-clock correction changing ONLY trade_count (excluded from input_hash_sha256).
    let bad = with_trade_count(10, "2024-06-05T06:00:00Z", 11);
    persist(&db, "r2", &reg, &[bad], ts("2024-06-05T06:00:00Z"));
    let j2 = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j2["versions_corrected"], 1);
    assert_eq!(j2["invalid_bars_count"], 1);
    let v2 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-05T06:00:00Z");
    assert_eq!(v2.input_hash_sha256, v1.input_hash_sha256);
    assert_eq!(v2.data_quality, DataQuality::Invalid);
    assert_eq!(
        v2.quality_reason.as_deref(),
        Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED)
    );
    assert!(v2.has_data_quality_block());

    // Normal correction recovers to FRESH with the exact same input_hash_sha256.
    let fix = with_trade_count(10, "2024-06-12T12:00:00Z", 12);
    persist(&db, "r3", &reg, &[fix], ts("2024-06-12T12:00:00Z"));
    let j3 = derive_cli(
        &db,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2024-07-01T00:00:00Z",
        None,
    );
    assert_eq!(j3["versions_corrected"], 1);
    assert_eq!(j3["invalid_bars_count"], 0);
    let v3 = daily_as_of(&db, &lid, &c24.sha256, "2024-06-12T12:00:00Z");
    assert_eq!(v3.input_hash_sha256, v1.input_hash_sha256);
    assert_eq!(v3.data_quality, DataQuality::Fresh);
    assert_eq!(v3.quality_reason, None);
    assert!(!v3.has_data_quality_block());
    // Historical snapshot at Jun 5T06:00:00Z stays INVALID.
    assert_eq!(
        daily_as_of(&db, &lid, &c24.sha256, "2024-06-05T06:00:00Z").data_quality,
        DataQuality::Invalid
    );
}

#[test]
fn real_binary_kill_mid_derivation_leaves_clean_db_and_retry_matches() {
    let tmp = tempfile::tempdir().unwrap();
    let db_base = tmp.path().join("base.sqlite");
    let db_crash = tmp.path().join("crash.sqlite");
    let cal24_str = cal_2024_str();
    let cal24 = write_file(tmp.path(), "cal_2024.toml", &cal24_str);
    let c24 = load_venue_holidays_config_from_str(&cal24_str).unwrap();
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let rec = ts("2025-01-10T00:00:00Z");

    let mut bars = Vec::new();
    let start_day = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    for offset in 0..365i64 {
        let d = start_day + Duration::days(offset);
        if matches!(d.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
            continue;
        }
        for hr in 0..24 {
            let start = d.and_hms_opt(hr, 0, 0).unwrap().and_utc();
            bars.push(h1_obs_full(
                &lid,
                start,
                BarPriceBasis::Bid,
                "USD",
                dec!(1.2),
                rec,
            ));
            bars.push(h1_obs_full(
                &lid,
                start,
                BarPriceBasis::Ask,
                "USD",
                dec!(1.25),
                rec,
            ));
        }
    }
    persist(&db_base, "seed", &reg, &bars, rec);
    persist(&db_crash, "seed", &reg, &bars, rec);

    let base_j = derive_cli(
        &db_base,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2025-01-01T00:00:00Z",
        None,
    );
    let expected_rows = base_j["versions_inserted"].as_u64().unwrap() as usize;
    assert!(expected_rows > 400);

    for delay_ms in [10u64, 25, 50] {
        let mut child = Command::new(bin_path())
            .args([
                "derive-daily-bars",
                "--db",
                db_crash.to_str().unwrap(),
                "--provider",
                "exness",
                "--instrument",
                "EURUSD",
                "--day-boundary-utc",
                "00:00",
                "--weekend-rule",
                "merge_sunday_into_monday",
                "--calendar-config",
                cal24.to_str().unwrap(),
                "--now-utc",
                "2025-01-01T00:00:00Z",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(StdDuration::from_millis(delay_ms));
        let _ = child.kill();
        let _ = child.wait();

        let s = SqliteMarketStore::open(&db_crash).unwrap();
        assert_eq!(s.integrity_check().unwrap(), vec!["ok".to_string()]);
        assert!(s.foreign_key_check().unwrap().is_empty());
        let rows = s
            .load_derived_daily_bars(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &c24.sha256,
            )
            .unwrap();
        assert!(
            rows.is_empty() || rows.len() == expected_rows,
            "atomic tx must leave 0 or {expected_rows} rows, got {}",
            rows.len()
        );
    }

    let retry_j = derive_cli(
        &db_crash,
        "EURUSD",
        "merge_sunday_into_monday",
        Some(&cal24),
        "2025-01-01T00:00:00Z",
        None,
    );
    assert_eq!(retry_j["full_digest_sha256"], base_j["full_digest_sha256"]);
    assert_eq!(
        retry_j["market_data_digest_sha256"],
        base_j["market_data_digest_sha256"]
    );
}

/// Deterministic xorshift64* PRNG (zero extra dependencies).
struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }
}

#[derive(Clone)]
struct OracleRow {
    obs_id: i64,
    corrects: Option<i64>,
    hour: u32,
    basis: BarPriceBasis,
    day: NaiveDate,
    period_end: DateTime<Utc>,
    high: Decimal,
    received_at: DateTime<Utc>,
}

/// Independent reference oracle implementing Batch P0A-24 Bab 4.3 directly over stored H1 rows.
fn bab43_oracle(
    all_rows: &[OracleRow],
    v1_ids: &BTreeMap<(NaiveDate, BarPriceBasis), BTreeSet<i64>>,
    target_day: NaiveDate,
    target_basis: BarPriceBasis,
    at: DateTime<Utc>,
) -> Option<(Decimal, usize, DataQuality, Option<&'static str>)> {
    let mut sorted = all_rows.to_vec();
    sorted.sort_by_key(|r| r.obs_id);
    let mut suspicious: BTreeSet<i64> = BTreeSet::new();
    let mut max_prev: Option<DateTime<Utc>> = None;
    for r in &sorted {
        if max_prev.is_some_and(|m| r.received_at < m) || r.received_at < r.period_end {
            suspicious.insert(r.obs_id);
        }
        max_prev = Some(max_prev.map_or(r.received_at, |m| m.max(r.received_at)));
    }
    let day_end = (target_day + Duration::days(1))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    if at < day_end {
        return None;
    }

    let first_set = v1_ids.get(&(target_day, target_basis));
    let day_rows: Vec<&OracleRow> = sorted
        .iter()
        .filter(|r| r.day == target_day && r.basis == target_basis)
        .collect();
    let mut late_ids: BTreeSet<i64> = BTreeSet::new();
    let mut late_rec_by_hour: BTreeMap<u32, DateTime<Utc>> = BTreeMap::new();
    for r in &day_rows {
        if r.corrects.is_none() && first_set.is_some_and(|s| !s.contains(&r.obs_id)) {
            late_ids.insert(r.obs_id);
            late_rec_by_hour
                .entry(r.hour)
                .and_modify(|p| *p = (*p).min(r.received_at))
                .or_insert(r.received_at);
        }
    }

    let mut chosen: BTreeMap<u32, &OracleRow> = BTreeMap::new();
    for r in &day_rows {
        let is_v1 = r.corrects.is_none() && !late_ids.contains(&r.obs_id);
        let visible = if is_v1 {
            true
        } else {
            let vis_from = late_rec_by_hour
                .get(&r.hour)
                .map_or(r.received_at, |&lr| r.received_at.max(lr));
            vis_from <= at
        };
        if visible {
            chosen
                .entry(r.hour)
                .and_modify(|cur| {
                    if r.obs_id > cur.obs_id {
                        *cur = *r;
                    }
                })
                .or_insert(*r);
        }
    }
    if chosen.is_empty() {
        return None;
    }
    let high = chosen.values().map(|r| r.high).max().unwrap();
    let count = chosen.len();
    let has_untrusted = chosen.values().any(|r| {
        (r.corrects.is_some() || late_ids.contains(&r.obs_id)) && suspicious.contains(&r.obs_id)
    });
    let (dq, reason) = if has_untrusted {
        (
            DataQuality::Invalid,
            Some(DERIVED_QUALITY_REASON_RECEIVED_ORDER_UNTRUSTED),
        )
    } else if count < 24 {
        (DataQuality::Gap, None)
    } else {
        (DataQuality::Fresh, None)
    };
    Some((high, count, dq, reason))
}

#[test]
fn fixed_seed_randomized_oracle_matches_bab43_across_random_job_runs() {
    const SEED: u64 = 0x5030_4132_3400_2026;
    let mut rng = Rng(SEED);
    let tmp = tempfile::tempdir().unwrap();
    let cal24_str = cal_2024_str();
    let cal24 = write_file(tmp.path(), "cal_2024.toml", &cal24_str);
    let c24 = load_venue_holidays_config_from_str(&cal24_str).unwrap();
    let (lid, reg) = fx_reg("EURUSD", "USD");

    let days = [
        NaiveDate::from_ymd_opt(2024, 6, 4).unwrap(),
        NaiveDate::from_ymd_opt(2024, 6, 5).unwrap(),
    ];

    for trial in 0..8usize {
        let db = tmp.path().join(format!("rand_{trial}.sqlite"));
        let base_rec = ts("2024-06-06T00:00:00Z");

        // Build initial batches: some hours missing on day 0 Bid so late H1 arrivals occur,
        // while day 1 Bid starts complete (for Criterion 6 check against intraday as_of).
        let mut init_obs = Vec::new();
        for h in 0..24u32 {
            if h != 5 && h != 15 {
                let s = days[0].and_hms_opt(h, 0, 0).unwrap().and_utc();
                init_obs.push(h1_obs_full(
                    &lid,
                    s,
                    BarPriceBasis::Bid,
                    "USD",
                    dec!(1.20),
                    base_rec,
                ));
            }
            if h % 4 == 0 {
                let s = days[0].and_hms_opt(h, 0, 0).unwrap().and_utc();
                init_obs.push(h1_obs_full(
                    &lid,
                    s,
                    BarPriceBasis::Ask,
                    "USD",
                    dec!(1.22),
                    base_rec,
                ));
            }
            let s1 = days[1].and_hms_opt(h, 0, 0).unwrap().and_utc();
            init_obs.push(h1_obs_full(
                &lid,
                s1,
                BarPriceBasis::Bid,
                "USD",
                dec!(1.30),
                base_rec,
            ));
        }
        persist(&db, "r0", &reg, &init_obs, base_rec);
        let _ = derive_cli(
            &db,
            "EURUSD",
            "merge_sunday_into_monday",
            Some(&cal24),
            "2024-07-01T00:00:00Z",
            None,
        );

        // Record actual first-version H1 input IDs from the DB.
        let v1_ids = SqliteMarketStore::open_existing_read_only(&db)
            .unwrap()
            .load_derived_daily_first_version_inputs(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &c24.sha256,
            )
            .unwrap();

        let mut check_times: BTreeSet<DateTime<Utc>> = BTreeSet::new();
        check_times.insert(base_rec);
        let mut cur_day_offset = 1i64;
        let mut late_inserted = [false, false];

        // Generate 10 random events: late H1s, corrections, reverts, equal received_at,
        // backward clocks (same & cross-day/side), and occasional received_at < period_end.
        for step in 1..=10usize {
            let roll = rng.range(100);
            let day = days[rng.range(days.len())];
            let basis = if day == days[0] && rng.range(4) == 0 {
                BarPriceBasis::Ask
            } else {
                BarPriceBasis::Bid
            };
            let hour = if day == days[0]
                && basis == BarPriceBasis::Bid
                && !late_inserted[0]
                && roll < 25
            {
                late_inserted[0] = true;
                5
            } else if day == days[0]
                && basis == BarPriceBasis::Bid
                && !late_inserted[1]
                && roll < 45
            {
                late_inserted[1] = true;
                15
            } else if day == days[0] && basis == BarPriceBasis::Ask {
                (rng.range(6) * 4) as u32
            } else {
                rng.range(24) as u32
            };

            let rec_ts = if roll < 15 {
                // Backward clock (1 to 3 days behind).
                base_rec + Duration::hours(cur_day_offset * 12 - (rng.range(3) as i64 + 1) * 18)
            } else if roll < 25 {
                // Equal to previous timestamp.
                base_rec + Duration::hours(cur_day_offset * 12)
            } else if roll < 32 && day == days[1] && hour == 23 {
                // Received before its own period_end.
                days[1].and_hms_opt(23, 55, 0).unwrap().and_utc()
            } else {
                cur_day_offset += 1;
                base_rec + Duration::hours(cur_day_offset * 12)
            };

            // Occasionally revert high back to 1.20 / 1.30.
            let high = if rng.range(5) == 0 {
                dec!(1.20)
            } else {
                Decimal::new(125 + rng.range(90) as i64, 2)
            };
            let start = day.and_hms_opt(hour, 0, 0).unwrap().and_utc();
            let obs = h1_obs_full(&lid, start, basis, "USD", high, rec_ts);
            persist(&db, &format!("ev-{step}"), &reg, &[obs], rec_ts);
            check_times.insert(rec_ts);
            check_times.insert(rec_ts - Duration::seconds(1));
            check_times.insert(rec_ts + Duration::seconds(1));

            // Randomly run the job mid-stream (or always on final step).
            if step == 10 || rng.range(2) == 0 {
                let _ = derive_cli(
                    &db,
                    "EURUSD",
                    "merge_sunday_into_monday",
                    Some(&cal24),
                    "2024-07-01T00:00:00Z",
                    None,
                );
            }
        }

        // Load all stored H1 rows in observation_id order for the independent oracle.
        let ro = SqliteMarketStore::open_existing_read_only(&db).unwrap();
        let all_stored: Vec<OracleRow> = ro
            .load_intraday_bar_versions(&lid, "H1")
            .unwrap()
            .into_iter()
            .map(|r| OracleRow {
                obs_id: r.observation_id,
                corrects: r.corrects,
                hour: r.period_start.hour(),
                basis: r.price_basis,
                day: r.period_start.date_naive(),
                period_end: r.period_end,
                high: r.high.unwrap(),
                received_at: r.received_at,
            })
            .collect();

        for &at in &check_times {
            let stored_at = ro
                .load_derived_daily_bars_as_of(
                    &lid,
                    "00:00",
                    "merge_sunday_into_monday",
                    DERIVED_DAILY_ALGORITHM_VERSION,
                    &c24.sha256,
                    at,
                )
                .unwrap();

            for target_day in days {
                for target_basis in [BarPriceBasis::Bid, BarPriceBasis::Ask] {
                    let expected = bab43_oracle(&all_stored, &v1_ids, target_day, target_basis, at);
                    let actual = stored_at
                        .iter()
                        .find(|b| b.trade_date == target_day && b.price_basis == target_basis);
                    match (expected, actual) {
                        (None, None) => {}
                        (Some((exp_h, exp_cnt, exp_dq, exp_reason)), Some(act)) => {
                            assert_eq!(
                                (
                                    act.high,
                                    act.input_bar_count,
                                    act.data_quality,
                                    act.quality_reason.as_deref()
                                ),
                                (Some(exp_h), exp_cnt, exp_dq, exp_reason),
                                "trial={trial} day={target_day} basis={} at={at}",
                                target_basis.as_str()
                            );
                        }
                        (exp, act) => panic!(
                            "trial={trial} day={target_day} basis={} at={at}: oracle={exp:?}, actual={:?}",
                            target_basis.as_str(),
                            act.map(|b| (b.high, b.input_bar_count, b.data_quality))
                        ),
                    }
                }
            }

            // Criterion 6: for day 1 Bid (all first-version H1s present from run 1), daily values
            // must equal aggregation of load_intraday_bars_as_of(at).
            if at >= ts("2024-06-06T00:00:00Z") {
                let h1_rows: Vec<_> = ro
                    .load_intraday_bars_as_of(&lid, "H1", at)
                    .unwrap()
                    .into_iter()
                    .filter(|r| {
                        r.price_basis == BarPriceBasis::Bid
                            && r.period_start.starts_with("2024-06-05")
                    })
                    .collect();
                let exp_high = h1_rows.iter().filter_map(|r| r.high).max();
                let exp_vol: Decimal = h1_rows.iter().filter_map(|r| r.volume).sum();
                let act = stored_at
                    .iter()
                    .find(|b| b.trade_date == days[1] && b.price_basis == BarPriceBasis::Bid)
                    .unwrap();
                assert_eq!(
                    (act.high, act.volume, act.input_bar_count),
                    (exp_high, Some(exp_vol), h1_rows.len()),
                    "Criterion 6 intraday parity failed trial={trial} at={at}"
                );
            }
        }
    }
}
