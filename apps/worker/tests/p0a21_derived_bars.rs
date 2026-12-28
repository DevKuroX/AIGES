//! Integration tests for Batch P0A-21 (`derive-daily-bars` CLI, end-to-end derivation,
//! failure paths, `as_of` equivalence, two-DB digest determinism, and crash recovery).

use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration as StdDuration;

use aiges_data::derived_bars::{
    derive_daily_bars_from_h1_versions, DayBoundaryUtc, H1BarVersionInput, WeekendRule,
    DERIVED_DAILY_ALGORITHM_VERSION,
};
use aiges_data::providers::binance::binance_spot_listing_id;
use aiges_data::providers::exness::{exness_listing_id, ExnessGapSchedule, HistoricalGapCalendar};
use aiges_domain::{
    load_venue_holidays_config_from_str, BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis,
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass,
    DataQuality, Decimal, InstrumentRegistration, Listing, ListingId, MarketClass, Observation,
    ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol,
    TimestampSet, VenueId, VolumeKind,
};
use aiges_storage::SqliteMarketStore;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal_macros::dec;
use serde_json::Value;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn calendar_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/venue_calendar.exness_v0_3.toml")
}

fn repo_cal_sha() -> String {
    load_venue_holidays_config_from_str(include_str!(
        "../../../config/venue_calendar.exness_v0_3.toml"
    ))
    .unwrap()
    .sha256
}

fn repo_fx_schedule(symbol: &str) -> ExnessGapSchedule {
    let cfg = load_venue_holidays_config_from_str(include_str!(
        "../../../config/venue_calendar.exness_v0_3.toml"
    ))
    .unwrap();
    ExnessGapSchedule::Historical(HistoricalGapCalendar::from_venue_calendar_config(
        symbol, &cfg,
    ))
}

fn make_reg(
    provider: &str,
    venue: &str,
    market_class: MarketClass,
    symbol: &str,
    listing_id: ListingId,
) -> InstrumentRegistration {
    let cid = CanonicalInstrumentId::new(&format!("{}:{symbol}", market_class.as_str())).unwrap();
    InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id,
            canonical_instrument_id: cid,
            venue_id: VenueId::new(venue).unwrap(),
            provider_id: ProviderId::new(provider).unwrap(),
            symbol: Symbol::new(symbol).unwrap(),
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
    }
}

#[allow(clippy::too_many_arguments)]
fn make_h1_obs(
    listing_id: &ListingId,
    start: DateTime<Utc>,
    basis: BarPriceBasis,
    o: Decimal,
    h: Decimal,
    l: Decimal,
    c: Decimal,
    vol: Decimal,
    vk: VolumeKind,
    received_at: DateTime<Utc>,
    available_at: DateTime<Utc>,
) -> Observation {
    let end = start + Duration::hours(1);
    let mut timestamps = TimestampSet::received(received_at);
    timestamps.valid_from = Some(start);
    timestamps.valid_to = Some(end);
    timestamps.available_at = Some(available_at);
    timestamps.event_time = Some(start);
    Observation {
        listing_id: listing_id.clone(),
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(basis),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(o),
            high: ObservationValue::present(h),
            low: ObservationValue::present(l),
            close: ObservationValue::present(c),
            volume: ObservationValue::present(vol),
            volume_kind: ObservationValue::present(vk),
            turnover: ObservationValue::present(dec!(999)),
            trade_count: ObservationValue::present(10),
        }),
        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        timestamps,
        raw_reference: ObservationValue::missing("none"),
    }
}

fn persist_bars(
    store: &mut SqliteMarketStore,
    run_id: &str,
    reg: &InstrumentRegistration,
    bars: &[Observation],
    received_at: DateTime<Utc>,
) {
    let art = RawArtifact {
        artifact_id: format!("art-{run_id}"),
        provider: reg.listing.provider_id.as_str().into(),
        source_product: "bars_h1".into(),
        file_name: format!("{run_id}.json"),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: DataOriginClass::ReconstructedHistorical,
        schema_version: "1".into(),
        received_at,
        limitations: vec![],
    };
    store
        .persist_intraday_page(
            run_id,
            "p0a21-test",
            DataOriginClass::ReconstructedHistorical,
            received_at,
            &art,
            reg,
            "H1",
            bars,
            &[],
            None,
        )
        .unwrap();
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(bin_path()).args(args).output().unwrap()
}

fn seed_hours(
    listing_id: &ListingId,
    date: &str,
    hours: std::ops::Range<u32>,
    basis: BarPriceBasis,
    shift: Decimal,
    vk: VolumeKind,
    rec: DateTime<Utc>,
) -> Vec<Observation> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
    hours
        .enumerate()
        .map(|(i, hr)| {
            let start = d.and_hms_opt(hr, 0, 0).unwrap().and_utc();
            let o = dec!(1.1000) + shift + Decimal::new(i as i64, 4);
            make_h1_obs(
                listing_id,
                start,
                basis,
                o,
                o + dec!(0.0050),
                o - dec!(0.0020),
                o + dec!(0.0010),
                dec!(10),
                vk,
                rec,
                start + Duration::hours(1),
            )
        })
        .collect()
}

#[test]
fn cli_derives_forex_and_crypto_matching_manual_ohlc_links_and_rerun_idempotency() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("fx_crypto.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();

    let (fx_sym, fx_lid) = exness_listing_id("EURUSD").unwrap();
    let fx_reg = make_reg(
        "exness",
        "EXNESS",
        MarketClass::Forex,
        &fx_sym,
        fx_lid.clone(),
    );
    let rec = ts("2024-11-12T00:00:00Z");

    // Winter Monday 2024-11-04: Sun 22..24 + Mon 0..24 (26h, FRESH), Bid & Ask.
    // Tuesday 2024-11-05: 0..23 (missing hour 23 -> GAP), Bid only.
    // Wednesday 2024-11-06: 0..12 (open day when now_utc = 2024-11-06T12:30:00Z).
    // Saturday 2024-11-02 12:00: anomaly (must NOT form a bar).
    let mut fx_bars = seed_hours(
        &fx_lid,
        "2024-11-03",
        22..24,
        BarPriceBasis::Bid,
        dec!(0),
        VolumeKind::Tick,
        rec,
    );
    fx_bars.extend(seed_hours(
        &fx_lid,
        "2024-11-04",
        0..24,
        BarPriceBasis::Bid,
        dec!(0.0100),
        VolumeKind::Tick,
        rec,
    ));
    fx_bars.extend(seed_hours(
        &fx_lid,
        "2024-11-03",
        22..24,
        BarPriceBasis::Ask,
        dec!(0.1000),
        VolumeKind::Tick,
        rec,
    ));
    fx_bars.extend(seed_hours(
        &fx_lid,
        "2024-11-04",
        0..24,
        BarPriceBasis::Ask,
        dec!(0.1100),
        VolumeKind::Tick,
        rec,
    ));
    fx_bars.extend(seed_hours(
        &fx_lid,
        "2024-11-05",
        0..23,
        BarPriceBasis::Bid,
        dec!(0.0200),
        VolumeKind::Tick,
        rec,
    ));
    fx_bars.extend(seed_hours(
        &fx_lid,
        "2024-11-06",
        0..12,
        BarPriceBasis::Bid,
        dec!(0.0300),
        VolumeKind::Tick,
        rec,
    ));
    fx_bars.push(make_h1_obs(
        &fx_lid,
        ts("2024-11-02T12:00:00Z"),
        BarPriceBasis::Bid,
        dec!(1.5),
        dec!(1.6),
        dec!(1.4),
        dec!(1.55),
        dec!(1),
        VolumeKind::Tick,
        rec,
        ts("2024-11-02T13:00:00Z"),
    ));
    persist_bars(&mut store, "fx-r1", &fx_reg, &fx_bars, rec);

    // Crypto: 7 full calendar days Mon..Sun (2024-11-04..=2024-11-10) -> 7 FRESH bars.
    let (c_sym, c_lid) = binance_spot_listing_id("BTCUSD").unwrap();
    let c_reg = make_reg(
        "binance",
        "BINANCE",
        MarketClass::Crypto,
        &c_sym,
        c_lid.clone(),
    );
    let mut c_bars = Vec::new();
    for day in 4..=10 {
        c_bars.extend(seed_hours(
            &c_lid,
            &format!("2024-11-{day:02}"),
            0..24,
            BarPriceBasis::Last,
            dec!(50000),
            VolumeKind::Exchange,
            rec,
        ));
    }
    persist_bars(&mut store, "c-r1", &c_reg, &c_bars, rec);
    drop(store);

    let cal = calendar_path();
    let out1 = run_cli(&[
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        "2024-11-06T12:30:00Z",
    ]);
    assert!(
        out1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let j1: Value = serde_json::from_slice(&out1.stdout).unwrap();
    assert_eq!(j1["bars_by_quality"]["FRESH"], 2);
    assert_eq!(j1["bars_by_quality"]["GAP"], 1);
    assert_eq!(j1["saturday_anomalies_count"], 1);
    assert_eq!(j1["open_days_skipped"], 1);
    assert_eq!(j1["versions_inserted"], 3);
    assert_eq!(j1["missing_hours_total"], 1);
    let d1 = j1["canonical_digest_sha256"].as_str().unwrap().to_string();

    // Rerun without new inputs -> 0 inserted, 0 corrected, digest identical.
    let out2 = run_cli(&[
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        "2024-11-06T12:30:00Z",
    ]);
    assert!(
        out2.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let j2: Value = serde_json::from_slice(&out2.stdout).unwrap();
    assert_eq!(j2["versions_inserted"], 0);
    assert_eq!(j2["versions_corrected"], 0);
    assert_eq!(j2["versions_unchanged"], 3);
    assert_eq!(j2["canonical_digest_sha256"].as_str().unwrap(), d1);

    // Check stored rows and input links.
    let store = SqliteMarketStore::open(&db).unwrap();
    let stored_fx = store
        .load_derived_daily_bars(
            &fx_lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &repo_cal_sha(),
        )
        .unwrap();
    assert_eq!(stored_fx.len(), 3);
    let mon_bid = stored_fx
        .iter()
        .find(|b| {
            b.trade_date == NaiveDate::from_ymd_opt(2024, 11, 4).unwrap()
                && b.price_basis == BarPriceBasis::Bid
        })
        .unwrap();
    assert_eq!(mon_bid.input_bar_count, 26);
    assert_eq!(mon_bid.input_observation_ids.len(), 26);
    assert_eq!(mon_bid.open, Some(dec!(1.1000)));
    assert_eq!(mon_bid.close, Some(dec!(1.1133)));
    assert_eq!(mon_bid.volume, Some(dec!(260)));
    assert_eq!(mon_bid.data_quality, DataQuality::Fresh);
    drop(store);

    // Crypto CLI derivation: 7 FRESH bars.
    let out_c = run_cli(&[
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "binance",
        "--instrument",
        "BTCUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "calendar_day",
        "--now-utc",
        "2024-11-12T00:00:00Z",
    ]);
    assert!(
        out_c.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_c.stderr)
    );
    let jc: Value = serde_json::from_slice(&out_c.stdout).unwrap();
    assert_eq!(jc["bars_by_quality"]["FRESH"], 7);
    assert_eq!(jc["saturday_anomalies_count"], 0);
    assert_eq!(jc["versions_inserted"], 7);
    assert_eq!(jc["h1_inputs_used_per_basis"]["last"], 168);
}

#[test]
fn cli_failure_paths_exit_nonzero_and_store_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let missing_db = tmp.path().join("does-not-exist.sqlite");
    let out = run_cli(&[
        "derive-daily-bars",
        "--db",
        missing_db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
    ]);
    assert!(!out.status.success());
    assert!(!missing_db.exists(), "missing DB must not be created");

    let db = tmp.path().join("fail.sqlite");
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let (fx_sym, fx_lid) = exness_listing_id("EURUSD").unwrap();
    let fx_reg = make_reg(
        "exness",
        "EXNESS",
        MarketClass::Forex,
        &fx_sym,
        fx_lid.clone(),
    );
    let rec = ts("2024-11-10T00:00:00Z");
    let fx_bars = seed_hours(
        &fx_lid,
        "2024-11-05",
        0..24,
        BarPriceBasis::Bid,
        dec!(0),
        VolumeKind::Tick,
        rec,
    );
    persist_bars(&mut store, "fx-f", &fx_reg, &fx_bars, rec);

    let (c_sym, c_lid) = binance_spot_listing_id("ETHUSD").unwrap();
    let c_reg = make_reg(
        "binance",
        "BINANCE",
        MarketClass::Crypto,
        &c_sym,
        c_lid.clone(),
    );
    let c_bars = seed_hours(
        &c_lid,
        "2024-11-05",
        0..24,
        BarPriceBasis::Last,
        dec!(3000),
        VolumeKind::Exchange,
        rec,
    );
    persist_bars(&mut store, "c-f", &c_reg, &c_bars, rec);

    // Registered instrument with 0 H1 bars (seed via empty page).
    let (e_sym, e_lid) = exness_listing_id("GBPUSD").unwrap();
    let e_reg = make_reg(
        "exness",
        "EXNESS",
        MarketClass::Forex,
        &e_sym,
        e_lid.clone(),
    );
    persist_bars(&mut store, "empty-f", &e_reg, &[], rec);
    drop(store);

    let cal = calendar_path();
    let bad_cases: Vec<Vec<&str>> = vec![
        // Unregistered instrument
        vec![
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "exness",
            "--instrument",
            "AUDUSD",
            "--day-boundary-utc",
            "00:00",
            "--weekend-rule",
            "merge_sunday_into_monday",
            "--calendar-config",
            cal.to_str().unwrap(),
        ],
        // Registered with 0 H1 bars
        vec![
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "exness",
            "--instrument",
            "GBPUSD",
            "--day-boundary-utc",
            "00:00",
            "--weekend-rule",
            "merge_sunday_into_monday",
            "--calendar-config",
            cal.to_str().unwrap(),
        ],
        // Forex with calendar_day
        vec![
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "exness",
            "--instrument",
            "EURUSD",
            "--day-boundary-utc",
            "00:00",
            "--weekend-rule",
            "calendar_day",
            "--calendar-config",
            cal.to_str().unwrap(),
        ],
        // Crypto with merge_sunday_into_monday
        vec![
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "binance",
            "--instrument",
            "ETHUSD",
            "--day-boundary-utc",
            "00:00",
            "--weekend-rule",
            "merge_sunday_into_monday",
        ],
        // Invalid boundary
        vec![
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "binance",
            "--instrument",
            "ETHUSD",
            "--day-boundary-utc",
            "25:00",
            "--weekend-rule",
            "calendar_day",
        ],
    ];
    for args in bad_cases {
        let res = run_cli(&args);
        assert!(!res.status.success(), "expected nonzero exit for {args:?}");
    }
    let store = SqliteMarketStore::open(&db).unwrap();
    assert!(store
        .load_derived_daily_bars(
            &fx_lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &repo_cal_sha(),
        )
        .unwrap()
        .is_empty());
    assert!(store
        .load_derived_daily_bars(
            &c_lid,
            "00:00",
            "calendar_day",
            DERIVED_DAILY_ALGORITHM_VERSION,
            aiges_storage::DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap()
        .is_empty());
}

#[test]
fn as_of_equivalence_with_intraday_as_of_and_two_dbs_match_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let db1 = tmp.path().join("db1.sqlite");
    let db2 = tmp.path().join("db2.sqlite");

    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
    let reg = make_reg("exness", "EXNESS", MarketClass::Forex, &sym, lid.clone());
    let rec1 = ts("2024-06-05T00:00:00Z");
    let rec_corr = ts("2024-06-06T12:00:00Z");

    let mut bars = seed_hours(
        &lid,
        "2024-06-04",
        0..24,
        BarPriceBasis::Bid,
        dec!(0),
        VolumeKind::Tick,
        rec1,
    );
    // Make bar 23 available 2h AFTER midnight (tests M7).
    bars[23].timestamps.available_at = Some(ts("2024-06-05T02:00:00Z"));
    // Add correction to bar 10 received at rec_corr (tests M8).
    let mut corr = bars[10].clone();
    corr.timestamps.received_at = rec_corr;
    if let ObservationKind::Bar(ref mut b) = corr.kind {
        b.high = ObservationValue::present(dec!(1.9999));
        b.close = ObservationValue::present(dec!(1.5555));
    }

    // DB1: only EURUSD. DB2: dummy bar first so observation_ids shift.
    let mut s1 = SqliteMarketStore::open(&db1).unwrap();
    persist_bars(&mut s1, "r1", &reg, &bars, rec1);
    persist_bars(&mut s1, "r2", &reg, std::slice::from_ref(&corr), rec_corr);
    drop(s1);

    let mut s2 = SqliteMarketStore::open(&db2).unwrap();
    let (dummy_sym, dummy_lid) = exness_listing_id("GBPUSD").unwrap();
    let dummy_reg = make_reg(
        "exness",
        "EXNESS",
        MarketClass::Forex,
        &dummy_sym,
        dummy_lid.clone(),
    );
    let dummy_bars = seed_hours(
        &dummy_lid,
        "2024-06-04",
        0..3,
        BarPriceBasis::Bid,
        dec!(0.5),
        VolumeKind::Tick,
        rec1,
    );
    persist_bars(&mut s2, "d0", &dummy_reg, &dummy_bars, rec1);
    persist_bars(&mut s2, "r1", &reg, &bars, rec1);
    persist_bars(&mut s2, "r2", &reg, std::slice::from_ref(&corr), rec_corr);
    drop(s2);

    let cal = calendar_path();
    let o1 = run_cli(&[
        "derive-daily-bars",
        "--db",
        db1.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        "2024-06-10T00:00:00Z",
    ]);
    let o2 = run_cli(&[
        "derive-daily-bars",
        "--db",
        db2.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        "2024-06-10T00:00:00Z",
    ]);
    assert!(
        o1.status.success(),
        "{}",
        String::from_utf8_lossy(&o1.stderr)
    );
    assert!(
        o2.status.success(),
        "{}",
        String::from_utf8_lossy(&o2.stderr)
    );
    let j1: Value = serde_json::from_slice(&o1.stdout).unwrap();
    let j2: Value = serde_json::from_slice(&o2.stdout).unwrap();
    assert_eq!(
        j1["canonical_digest_sha256"], j2["canonical_digest_sha256"],
        "two DBs must match digest (M10)"
    );
    assert_eq!(j1["versions_inserted"], 1);
    assert_eq!(j1["versions_corrected"], 1);

    // Check as_of(t) equivalence against fresh derivation of load_intraday_bars_as_of(t).
    let s1 = SqliteMarketStore::open(&db1).unwrap();
    let sched = repo_fx_schedule("EURUSD");
    let boundary = DayBoundaryUtc::parse("00:00").unwrap();
    let instants_equiv = [
        "2024-06-04T23:59:59Z", // before close -> both empty
        "2024-06-05T02:00:00Z", // at max(available_at) -> v1
        "2024-06-06T11:59:59Z", // 1s before correction -> still v1
        "2024-06-06T12:00:00Z", // at correction -> v2
    ];
    // At midnight 00:00 (after period_end, BEFORE bar 23's available_at = 02:00),
    // the stored derived bar must NOT be visible yet (Criterion 4, M7).
    let cal_sha = repo_cal_sha();
    assert!(s1
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal_sha,
            ts("2024-06-05T00:00:00Z"),
        )
        .unwrap()
        .is_empty());

    for at_str in instants_equiv {
        let at = ts(at_str);
        let stored_as_of = s1
            .load_derived_daily_bars_as_of(
                &lid,
                "00:00",
                "merge_sunday_into_monday",
                DERIVED_DAILY_ALGORITHM_VERSION,
                &cal_sha,
                at,
            )
            .unwrap();
        let h1_as_of: Vec<H1BarVersionInput> = s1
            .load_intraday_bars_as_of(&lid, "H1", at)
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(idx, r)| H1BarVersionInput {
                observation_id: idx as i64 + 1,
                corrects: None,
                period_start: ts(&r.period_start),
                period_end: ts(&r.period_end),
                price_basis: r.price_basis,
                open: r.open,
                high: r.high,
                low: r.low,
                close: Some(r.close),
                volume: r.volume,
                volume_kind: r.volume_kind,
                data_quality: r.data_quality,
                received_at: r.received_at,
                available_at: r.available_at,
            })
            .collect();
        let fresh = derive_daily_bars_from_h1_versions(
            &lid,
            MarketClass::Forex,
            boundary,
            WeekendRule::MergeSundayIntoMonday,
            DERIVED_DAILY_ALGORITHM_VERSION,
            Some(&sched),
            at,
            &h1_as_of,
        )
        .unwrap();
        assert_eq!(
            stored_as_of.len(),
            fresh.series.len(),
            "count mismatch at {at_str}"
        );
        if let (Some(sb), Some(fc)) = (stored_as_of.first(), fresh.series.first()) {
            let fv = fc.versions.last().unwrap();
            assert_eq!(sb.trade_date, fv.trade_date, "{at_str}");
            assert_eq!(sb.price_basis, fv.price_basis, "{at_str}");
            assert_eq!(sb.open, fv.open, "{at_str}");
            assert_eq!(sb.high, fv.high, "{at_str}");
            assert_eq!(sb.low, fv.low, "{at_str}");
            assert_eq!(sb.close, fv.close, "{at_str}");
            assert_eq!(sb.volume, fv.volume, "{at_str}");
            assert_eq!(sb.volume_kind, fv.volume_kind, "{at_str}");
            assert_eq!(sb.data_quality, fv.data_quality, "{at_str}");
            assert_eq!(sb.input_bar_count, fv.input_bar_count, "{at_str}");
            assert_eq!(sb.missing_hours_utc, fv.missing_hours_utc, "{at_str}");
            assert_eq!(sb.input_hash_sha256, fv.input_hash_sha256, "{at_str}");
            assert_eq!(sb.available_at, fv.available_at, "{at_str}");
        }
    }
    // Verify high jumped only at 2024-06-06T12:00:00Z.
    let v1_at_avail = s1
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal_sha,
            ts("2024-06-05T02:00:00Z"),
        )
        .unwrap();
    assert_eq!(v1_at_avail[0].high, Some(dec!(1.1073)));
    let v2_at_corr = s1
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal_sha,
            ts("2024-06-06T12:00:00Z"),
        )
        .unwrap();
    assert_eq!(v2_at_corr[0].high, Some(dec!(1.9999)));
}

#[test]
fn real_binary_kill_mid_derivation_leaves_db_clean_and_retry_matches_uninterrupted() {
    let tmp = tempfile::tempdir().unwrap();
    let db_base = tmp.path().join("base.sqlite");
    let db_crash = tmp.path().join("crash.sqlite");
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
    let reg = make_reg("exness", "EXNESS", MarketClass::Forex, &sym, lid.clone());
    let rec = ts("2025-01-10T00:00:00Z");

    let mut bars = Vec::with_capacity(365 * 48);
    let start_day = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    for offset in 0..365i64 {
        let d = start_day + Duration::days(offset);
        if matches!(d.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
            continue;
        }
        let ds = d.to_string();
        bars.extend(seed_hours(
            &lid,
            &ds,
            0..24,
            BarPriceBasis::Bid,
            dec!(0),
            VolumeKind::Tick,
            rec,
        ));
        bars.extend(seed_hours(
            &lid,
            &ds,
            0..24,
            BarPriceBasis::Ask,
            dec!(0.0002),
            VolumeKind::Tick,
            rec,
        ));
    }

    for path in [&db_base, &db_crash] {
        let mut s = SqliteMarketStore::open(path).unwrap();
        persist_bars(&mut s, "seed", &reg, &bars, rec);
    }

    let cal = calendar_path();
    let base_out = run_cli(&[
        "derive-daily-bars",
        "--db",
        db_base.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        "2025-01-10T00:00:00Z",
    ]);
    assert!(
        base_out.status.success(),
        "{}",
        String::from_utf8_lossy(&base_out.stderr)
    );
    let base_json: Value = serde_json::from_slice(&base_out.stdout).unwrap();
    let expected_digest = base_json["canonical_digest_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let expected_rows = base_json["versions_inserted"].as_u64().unwrap() as usize;
    assert!(expected_rows > 400);

    // Spawn real binary, kill mid-flight across short delays, verify no half-written transaction.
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
                cal.to_str().unwrap(),
                "--now-utc",
                "2025-01-10T00:00:00Z",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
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
                &repo_cal_sha(),
            )
            .unwrap();
        assert!(
            rows.is_empty() || rows.len() == expected_rows,
            "atomic transaction must leave either 0 or {expected_rows} rows, found {}",
            rows.len()
        );
    }

    // Retry to completion -> must match uninterrupted baseline exactly.
    let retry_out = run_cli(&[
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
        cal.to_str().unwrap(),
        "--now-utc",
        "2025-01-10T00:00:00Z",
    ]);
    assert!(
        retry_out.status.success(),
        "{}",
        String::from_utf8_lossy(&retry_out.stderr)
    );
    let retry_json: Value = serde_json::from_slice(&retry_out.stdout).unwrap();
    assert_eq!(
        retry_json["canonical_digest_sha256"].as_str().unwrap(),
        expected_digest
    );
    let s = SqliteMarketStore::open(&db_crash).unwrap();
    assert_eq!(
        s.load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &repo_cal_sha(),
        )
        .unwrap()
        .len(),
        expected_rows
    );
}

/// Runs `derive-daily-bars` for EURUSD and returns `(inserted, corrected, unchanged)`.
fn derive_eurusd(db: &Path, now_utc: &str) -> (u64, u64, u64) {
    let cal = calendar_path();
    let out = run_cli(&[
        "derive-daily-bars",
        "--db",
        db.to_str().unwrap(),
        "--provider",
        "exness",
        "--instrument",
        "EURUSD",
        "--day-boundary-utc",
        "00:00",
        "--weekend-rule",
        "merge_sunday_into_monday",
        "--calendar-config",
        cal.to_str().unwrap(),
        "--now-utc",
        now_utc,
    ]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let j: Value = serde_json::from_slice(&out.stdout).unwrap();
    let n = |k: &str| j[k].as_u64().unwrap();
    (
        n("versions_inserted"),
        n("versions_corrected"),
        n("versions_unchanged"),
    )
}

/// `(high, input_bar_count)` of the single daily bar visible at `at`.
fn high_and_inputs_as_of(db: &Path, lid: &ListingId, at: &str) -> (Decimal, usize) {
    let bars = SqliteMarketStore::open(db)
        .unwrap()
        .load_derived_daily_bars_as_of(
            lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &repo_cal_sha(),
            ts(at),
        )
        .unwrap();
    assert_eq!(bars.len(), 1, "one daily bar visible at {at}");
    (bars[0].high.unwrap(), bars[0].input_bar_count)
}

/// EURUSD 2024-06-04 bid bar for `hour` with an explicit `high`, received at `received`.
fn h1_with_high(lid: &ListingId, hour: u32, high: Decimal, received: &str) -> Observation {
    let start = ts("2024-06-04T00:00:00Z") + Duration::hours(i64::from(hour));
    make_h1_obs(
        lid,
        start,
        BarPriceBasis::Bid,
        dec!(1.1),
        high,
        dec!(1.0),
        dec!(1.1),
        dec!(1),
        VolumeKind::Tick,
        ts(received),
        start + Duration::hours(1),
    )
}

/// P0A-21-A1: a late first-version H1 bar on a day that already has a correction must stay
/// invisible to decisions made before it was received, and each change adds exactly one version.
#[test]
fn a1_late_h1_after_a_correction_never_changes_an_earlier_decision() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("late.sqlite");
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
    let reg = make_reg("exness", "EXNESS", MarketClass::Forex, &sym, lid.clone());
    let put = |run: &str, bars: &[Observation], received: &str| {
        let mut store = SqliteMarketStore::open(&db).unwrap();
        persist_bars(&mut store, run, &reg, bars, ts(received));
    };

    // Hour 15 is missing on the first run.
    let first: Vec<Observation> = (0..24)
        .filter(|h| *h != 15)
        .map(|h| h1_with_high(&lid, h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    put("r1", &first, "2024-06-05T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (1, 0, 0));

    // Hour 10 is corrected on 6 June.
    let fix_10 = h1_with_high(&lid, 10, dec!(1.5), "2024-06-06T12:00:00Z");
    put("r2", &[fix_10], "2024-06-06T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 1, 0));

    // Hour 15 arrives on 8 June, long after decisions on 7 June.
    let late_15 = h1_with_high(&lid, 15, dec!(1.9), "2024-06-08T12:00:00Z");
    put("r3", &[late_15], "2024-06-08T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 1, 0));
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 0, 1));

    let check_history = || {
        for (at, expected) in [
            ("2024-06-06T11:59:59Z", (dec!(1.2), 23)),
            ("2024-06-06T12:00:00Z", (dec!(1.5), 23)),
            ("2024-06-08T11:59:59Z", (dec!(1.5), 23)),
            ("2024-06-08T12:00:00Z", (dec!(1.9), 24)),
        ] {
            assert_eq!(high_and_inputs_as_of(&db, &lid, at), expected, "as_of {at}");
        }
    };
    check_history();

    // A later correction adds one version and leaves the history alone.
    let fix_11 = h1_with_high(&lid, 11, dec!(2.0), "2024-06-10T12:00:00Z");
    put("r4", &[fix_11], "2024-06-10T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 1, 0));
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 0, 1));
    check_history();
    assert_eq!(
        high_and_inputs_as_of(&db, &lid, "2024-06-10T12:00:00Z"),
        (dec!(2.0), 24)
    );

    // A correction reverted between runs is also kept when the history holds a late bar.
    let wrong_12 = h1_with_high(&lid, 12, dec!(2.5), "2024-06-12T12:00:00Z");
    put("r5", &[wrong_12], "2024-06-12T12:00:00Z");
    let reverted_12 = h1_with_high(&lid, 12, dec!(1.2), "2024-06-14T12:00:00Z");
    put("r6", &[reverted_12], "2024-06-14T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 2, 0));
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 0, 1));
    check_history();
    for (at, high) in [
        ("2024-06-12T11:59:59Z", dec!(2.0)),
        ("2024-06-13T00:00:00Z", dec!(2.5)),
        ("2024-06-14T12:00:00Z", dec!(2.0)),
    ] {
        assert_eq!(high_and_inputs_as_of(&db, &lid, at).0, high, "as_of {at}");
    }
}

/// P0A-21-A2: a correction that was reverted before the next run was still in force in between,
/// so both versions are stored even though the newest content equals the stored one.
#[test]
fn a2_correction_reverted_between_runs_keeps_the_intermediate_version() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("revert.sqlite");
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
    let reg = make_reg("exness", "EXNESS", MarketClass::Forex, &sym, lid.clone());
    let put = |run: &str, bars: &[Observation], received: &str| {
        let mut store = SqliteMarketStore::open(&db).unwrap();
        persist_bars(&mut store, run, &reg, bars, ts(received));
    };
    let first: Vec<Observation> = (0..24)
        .map(|h| h1_with_high(&lid, h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    put("r1", &first, "2024-06-05T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (1, 0, 0));

    let wrong = h1_with_high(&lid, 10, dec!(1.5), "2024-06-06T12:00:00Z");
    put("r2", &[wrong], "2024-06-06T12:00:00Z");
    let reverted = h1_with_high(&lid, 10, dec!(1.2), "2024-06-08T12:00:00Z");
    put("r3", &[reverted], "2024-06-08T12:00:00Z");
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 2, 0));
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (0, 0, 1));

    for (at, high) in [
        ("2024-06-06T11:59:59Z", dec!(1.2)),
        ("2024-06-07T00:00:00Z", dec!(1.5)),
        ("2024-06-08T12:00:00Z", dec!(1.2)),
    ] {
        assert_eq!(high_and_inputs_as_of(&db, &lid, at).0, high, "as_of {at}");
    }
}

/// P0A-21-A3: `--now-utc` may only look back, `recorded_at` is the real write time, and a day
/// boundary that would cut through an H1 bar is refused.
#[test]
fn a3_future_now_and_split_hour_boundary_are_refused_and_recorded_at_is_real() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("now.sqlite");
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
    let reg = make_reg("exness", "EXNESS", MarketClass::Forex, &sym, lid.clone());
    let bars: Vec<Observation> = (0..24)
        .map(|h| h1_with_high(&lid, h, dec!(1.2), "2024-06-05T12:00:00Z"))
        .collect();
    let mut store = SqliteMarketStore::open(&db).unwrap();
    persist_bars(&mut store, "r1", &reg, &bars, ts("2024-06-05T12:00:00Z"));
    drop(store);

    let cal = calendar_path();
    let future = (Utc::now() + Duration::days(2)).to_rfc3339();
    for (boundary, now_utc, reason) in [
        ("00:00", future.as_str(), "in the future"),
        ("00:30", "2024-07-01T00:00:00Z", "whole hour"),
    ] {
        let out = run_cli(&[
            "derive-daily-bars",
            "--db",
            db.to_str().unwrap(),
            "--provider",
            "exness",
            "--instrument",
            "EURUSD",
            "--day-boundary-utc",
            boundary,
            "--weekend-rule",
            "merge_sunday_into_monday",
            "--calendar-config",
            cal.to_str().unwrap(),
            "--now-utc",
            now_utc,
        ]);
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!out.status.success(), "{boundary} {now_utc} must fail");
        assert!(err.contains(reason), "expected '{reason}' in: {err}");
    }

    let before = Utc::now();
    assert_eq!(derive_eurusd(&db, "2024-07-01T00:00:00Z"), (1, 0, 0));
    let stored = SqliteMarketStore::open(&db)
        .unwrap()
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &repo_cal_sha(),
        )
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert!(stored[0].recorded_at >= before - Duration::seconds(1));
}
