//! Integration tests for Batch P0B-14 (`aiges-gapcal` point-in-time cutoff, `FRESH`/`GAP`
//! handling, failure paths, determinism, digit verification, and independent p99 check).

use std::path::Path;
use std::process::{Command, Output};

use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::{
    load_gap_profile_v2, GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION, GAP_PROFILE_STATUS_CALIBRATED_OD22,
};
use aiges_domain::{
    utc_to_text, BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    InstrumentRegistration, Listing, ListingId, MarketClass, Observation, ObservationKind,
    ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol, TimestampSet, VenueId,
    VolumeKind,
};
use aiges_storage::{sha256_hex_bytes, SqliteMarketStore};
use chrono::{DateTime, Duration, Utc};
use rust_decimal_macros::dec;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-gapcal")
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn make_reg(symbol: &str, market_class: MarketClass) -> (InstrumentRegistration, ListingId) {
    let (_, listing_id) = exness_listing_id(symbol).unwrap();
    let cid = CanonicalInstrumentId::new(&format!("{}:{symbol}", market_class.as_str())).unwrap();
    let quote = if symbol.ends_with("JPY") {
        "JPY"
    } else {
        "USD"
    };
    let reg = InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: listing_id.clone(),
            canonical_instrument_id: cid,
            venue_id: VenueId::new("EXNESS_OTC").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new(symbol).unwrap(),
            segment: None,
            price_currency: CurrencyCode::new(quote).unwrap(),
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
    (reg, listing_id)
}

#[allow(clippy::too_many_arguments)]
fn make_h1_obs(
    listing_id: &ListingId,
    start: DateTime<Utc>,
    basis: BarPriceBasis,
    open: Decimal,
    high: Decimal,
    low: Decimal,
    close: Decimal,
    quality: DataQuality,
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
            open: ObservationValue::present(open),
            high: ObservationValue::present(high),
            low: ObservationValue::present(low),
            close: ObservationValue::present(close),
            volume: ObservationValue::present(dec!(10)),
            volume_kind: ObservationValue::present(VolumeKind::Tick),
            turnover: ObservationValue::missing("none"),
            trade_count: ObservationValue::missing("none"),
        }),
        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
        availability: None,
        availability_note: None,
        data_quality: quality,
        timestamps,
        raw_reference: ObservationValue::missing("none"),
    }
}

fn persist_page(
    store: &mut SqliteMarketStore,
    run_id: &str,
    reg: &InstrumentRegistration,
    bars: &[Observation],
    received_at: DateTime<Utc>,
) {
    let art = RawArtifact {
        artifact_id: format!("art-{run_id}"),
        provider: "exness".into(),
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
            "p0b14-test",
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

fn run_gapcal(args: &[&str]) -> Output {
    Command::new(bin_path()).args(args).output().unwrap()
}

fn db_sha256(path: &Path) -> (u64, String) {
    let bytes = std::fs::read(path).unwrap();
    (bytes.len() as u64, sha256_hex_bytes(&bytes))
}

fn independent_nearest_rank(mut vals: Vec<Decimal>, q_num: usize, q_den: usize) -> Decimal {
    vals.sort();
    let n = vals.len();
    let idx = (n * q_num).div_ceil(q_den).clamp(1, n);
    vals[idx - 1]
}

/// Builds `blocks` blocks of 2 consecutive H1 bars separated by weekend/holiday breaks:
/// - Block k (1..=blocks):
///   - bar A: open = 1.10000 (except k=51 weekday holiday reopening bar: GAP, open=1.11200 -> 0.01500 jump),
///     close = 1.10000
///   - bar B: open = 1.10000 + k*0.00001 (intra gap),
///     close = 1.10000 - cross_gap_k (where cross_gap_50 = 0.00300, else (200+k)*0.00001)
///
/// Returns the exact `period_end` of the last bar.
fn push_block_bars(
    obs: &mut Vec<Observation>,
    lid: &ListingId,
    base: DateTime<Utc>,
    blocks: usize,
) -> DateTime<Utc> {
    let mut last_end = base;
    for k in 1..=blocks {
        let block_start = base + Duration::days(7 * (k as i64 - 1));
        let is_post_holiday = k == 51;
        let q_a = if is_post_holiday {
            DataQuality::Gap
        } else {
            DataQuality::Fresh
        };
        let open_a = if is_post_holiday {
            dec!(1.11200)
        } else {
            dec!(1.10000)
        };
        let close_a = dec!(1.10000);
        let intra_gap = Decimal::from(k as u64) * dec!(0.00001);
        let cross_gap = if k == 50 {
            dec!(0.00300)
        } else {
            Decimal::from((200 + k) as u64) * dec!(0.00001)
        };
        let open_b = dec!(1.10000) + intra_gap;
        let close_b = dec!(1.10000) - cross_gap;

        for (start, o, c, q) in [
            (block_start, open_a, close_a, q_a),
            (
                block_start + Duration::hours(1),
                open_b,
                close_b,
                DataQuality::Fresh,
            ),
        ] {
            let end = start + Duration::hours(1);
            last_end = end;
            let hi = o.max(c) + dec!(0.00010);
            let lo = o.min(c) - dec!(0.00010);
            obs.push(make_h1_obs(
                lid,
                start,
                BarPriceBasis::Bid,
                o,
                hi,
                lo,
                c,
                q,
                end,
                end,
            ));
            obs.push(make_h1_obs(
                lid,
                start,
                BarPriceBasis::Ask,
                o + dec!(0.00010),
                hi + dec!(0.00010),
                lo + dec!(0.00010),
                c + dec!(0.00010),
                q,
                end,
                end,
            ));
        }
    }
    last_end
}

fn push_pair(
    obs: &mut Vec<Observation>,
    lid: &ListingId,
    start: DateTime<Utc>,
    o: Decimal,
    c: Decimal,
    q: DataQuality,
    received_at: DateTime<Utc>,
) {
    let end = start + Duration::hours(1);
    let hi = o.max(c) + dec!(0.00010);
    let lo = o.min(c) - dec!(0.00010);
    obs.push(make_h1_obs(
        lid,
        start,
        BarPriceBasis::Bid,
        o,
        hi,
        lo,
        c,
        q,
        received_at,
        end,
    ));
    obs.push(make_h1_obs(
        lid,
        start,
        BarPriceBasis::Ask,
        o + dec!(0.00010),
        hi + dec!(0.00010),
        lo + dec!(0.00010),
        c + dec!(0.00010),
        q,
        received_at,
        end,
    ));
}

/// Real binary end-to-end test covering:
/// - Kriteria 1 (M1, M3): cutoff boundary bar included (`period_end == data_end`); adding,
///   modifying, and deleting bars after `data_end` produces byte-for-byte identical TOML.
/// - Kriteria 2 (M4): weekday holiday reopening bar labeled `GAP` produces the `0.01500` jump
///   in `cross_close`.
/// - M5: `INVALID` and `STALE` outlier bars inside `<= data_end` are excluded.
/// - Independent p50/p95/p99/max calculation matches output exactly.
/// - Source DB size and SHA-256 remain unchanged.
#[test]
fn real_binary_cutoff_holiday_gap_quality_filter_and_exact_p99() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");

    let mut obs = Vec::new();
    let data_end = push_block_bars(&mut obs, &lid, base, 101);
    // Insert INVALID and STALE outlier bars INSIDE <= data_end (must be ignored by M5).
    let invalid_start = base + Duration::days(3);
    push_pair(
        &mut obs,
        &lid,
        invalid_start,
        dec!(1.90000),
        dec!(1.90000),
        DataQuality::Invalid,
        invalid_start + Duration::hours(1),
    );
    let stale_start = base + Duration::days(4);
    push_pair(
        &mut obs,
        &lid,
        stale_start,
        dec!(1.80000),
        dec!(1.80000),
        DataQuality::Stale,
        stale_start + Duration::hours(1),
    );
    // Insert a post-cutoff bar AFTER data_end (must be ignored by M1).
    let post_start = data_end + Duration::hours(1);
    push_pair(
        &mut obs,
        &lid,
        post_start,
        dec!(1.50000),
        dec!(1.50000),
        DataQuality::Fresh,
        post_start + Duration::hours(1),
    );

    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        persist_page(
            &mut store,
            "p0b14-base",
            &reg,
            &obs,
            post_start + Duration::hours(1),
        );
    }

    let (size_before, sha_before) = db_sha256(&db_path);
    let end_s = utc_to_text(&data_end);
    let rec_s = utc_to_text(&(data_end + Duration::days(1)));
    let out1 = dir.path().join("p1.toml");
    let res1 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out1.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(
        res1.status.success(),
        "aiges-gapcal failed: {}",
        String::from_utf8_lossy(&res1.stderr)
    );
    assert_eq!(db_sha256(&db_path), (size_before, sha_before));

    let bytes1 = std::fs::read(&out1).unwrap();
    let cfg = load_gap_profile_v2(&out1).unwrap();
    assert_eq!(cfg.version, GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION);
    assert_eq!(cfg.status, GAP_PROFILE_STATUS_CALIBRATED_OD22);
    assert_eq!(cfg.data_cutoff, data_end);
    assert_eq!(cfg.valid_from, data_end);
    assert_eq!(cfg.valid_to, data_end + Duration::days(365));
    assert_eq!(cfg.recorded_at, data_end + Duration::days(1));

    let eur = &cfg.instruments[0];
    // Exact boundary bar (period_end == data_end) MUST be included -> 202 bars, 101 intra, 100 cross.
    assert_eq!(eur.bars_used, 202);
    assert_eq!(eur.data_period_end, data_end);

    // Independently compute expected intra & cross quantiles.
    let expected_intra: Vec<Decimal> = (1..=101u64)
        .map(|k| Decimal::from(k) * dec!(0.00001))
        .collect();
    let expected_cross: Vec<Decimal> = (1..=100u64)
        .map(|k| {
            if k == 50 {
                dec!(0.01500) // weekday holiday GAP reopening bar jump!
            } else {
                Decimal::from(200 + k) * dec!(0.00001)
            }
        })
        .collect();
    let intra = eur.intra_session.as_ref().unwrap();
    assert_eq!(intra.observations, 101);
    assert_eq!(
        intra.p50_price,
        independent_nearest_rank(expected_intra.clone(), 50, 100)
    );
    assert_eq!(
        intra.p95_price,
        independent_nearest_rank(expected_intra.clone(), 95, 100)
    );
    assert_eq!(
        intra.p99_price,
        independent_nearest_rank(expected_intra.clone(), 99, 100)
    );
    assert_eq!(intra.max_price, *expected_intra.iter().max().unwrap());

    let cross = eur.cross_close.as_ref().unwrap();
    assert_eq!(cross.observations, 100);
    assert_eq!(
        cross.p50_price,
        independent_nearest_rank(expected_cross.clone(), 50, 100)
    );
    assert_eq!(
        cross.p95_price,
        independent_nearest_rank(expected_cross.clone(), 95, 100)
    );
    assert_eq!(
        cross.p99_price,
        independent_nearest_rank(expected_cross.clone(), 99, 100)
    );
    assert_eq!(cross.max_price, dec!(0.01500));

    // Check stdout reports 0 intra-session data holes for this clean block fixture.
    let stdout1 = String::from_utf8_lossy(&res1.stdout);
    assert!(stdout1.contains("intra_holes=0"), "{stdout1}");

    // Kriteria 1: ADD more bars after data_end -> byte-for-byte identical TOML.
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let mut extra = Vec::new();
        let t2 = data_end + Duration::hours(24);
        push_pair(
            &mut extra,
            &lid,
            t2,
            dec!(1.70000),
            dec!(1.70000),
            DataQuality::Fresh,
            t2 + Duration::hours(1),
        );
        persist_page(
            &mut store,
            "p0b14-after-add",
            &reg,
            &extra,
            t2 + Duration::hours(1),
        );
    }
    let out2 = dir.path().join("p2.toml");
    let res2 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out2.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res2.status.success());
    assert_eq!(std::fs::read(&out2).unwrap(), bytes1);

    // Kriteria 1: MODIFY bar after data_end (via post-cutoff correction) and DELETE (DB without
    // post-cutoff bars) -> byte-for-byte identical TOML.
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let mut mod_obs = Vec::new();
        push_pair(
            &mut mod_obs,
            &lid,
            post_start,
            dec!(1.65000),
            dec!(1.65000),
            DataQuality::Fresh,
            post_start + Duration::hours(2),
        );
        persist_page(
            &mut store,
            "p0b14-after-modify",
            &reg,
            &mod_obs,
            post_start + Duration::hours(2),
        );
        let post_corrs = store
            .load_intraday_bar_versions(&lid, "H1")
            .unwrap()
            .into_iter()
            .filter(|r| r.corrects.is_some() && r.period_start == post_start)
            .count();
        assert!(post_corrs >= 1, "expected post-cutoff modification row");
    }
    let out_mod = dir.path().join("p_mod.toml");
    let res_mod = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out_mod.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res_mod.status.success());
    assert_eq!(std::fs::read(&out_mod).unwrap(), bytes1);
    // Build a fresh DB with NO post-cutoff bars at all (equivalent to deleted post-cutoff bars).
    let dir_del = tempfile::tempdir().unwrap();
    let db_del = dir_del.path().join("aiges.sqlite");
    {
        let mut store = SqliteMarketStore::open(&db_del).unwrap();
        let mut pre_only = Vec::new();
        push_block_bars(&mut pre_only, &lid, base, 101);
        persist_page(&mut store, "p0b14-pre-only", &reg, &pre_only, data_end);
    }
    let out3 = dir_del.path().join("p3.toml");
    let res3 = run_gapcal(&[
        "--data-dir",
        dir_del.path().to_str().unwrap(),
        "--out",
        out3.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res3.status.success());
    assert_eq!(std::fs::read(&out3).unwrap(), bytes1);
}

/// M2: a correction received AFTER `data_end` for a bar closing BEFORE `data_end` must NOT
/// be read when calibrating at `data_end`, and MUST be read when `data_end` advances past
/// the correction's `received_at`.
#[test]
fn correction_after_data_end_is_ignored_until_cutoff_advances() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");

    let mut obs = Vec::new();
    let data_end = push_block_bars(&mut obs, &lid, base, 101);
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        persist_page(&mut store, "p0b14-corr-v1", &reg, &obs, data_end);
    }

    let end_s = utc_to_text(&data_end);
    let rec_s = utc_to_text(&(data_end + Duration::days(2)));
    let out_before = dir.path().join("before.toml");
    let res_before = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out_before.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res_before.status.success());
    let before_bytes = std::fs::read(&out_before).unwrap();

    // Persist a correction to block 2's bar B (inside <= data_end) received 1 day AFTER data_end.
    let corr_received = data_end + Duration::days(1);
    let target_start = base + Duration::days(7) + Duration::hours(1);
    let mut corr_obs = Vec::new();
    push_pair(
        &mut corr_obs,
        &lid,
        target_start,
        dec!(1.19999), // huge jump to alter max/p99 unmistakably
        dec!(1.10000),
        DataQuality::Fresh,
        corr_received,
    );
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        persist_page(&mut store, "p0b14-corr-v2", &reg, &corr_obs, corr_received);
        // Verify a correction row actually exists (`corrects IS NOT NULL`).
        let n = store
            .load_intraday_bar_versions(&lid, "H1")
            .unwrap()
            .into_iter()
            .filter(|r| r.corrects.is_some())
            .count();
        assert!(n >= 1, "expected at least one correction row in SQLite");
    }

    let out_same_cutoff = dir.path().join("same_cutoff.toml");
    let res_same = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out_same_cutoff.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res_same.status.success());
    assert_eq!(
        std::fs::read(&out_same_cutoff).unwrap(),
        before_bytes,
        "correction received after data_end must not change profile"
    );

    // Advancing data_end to corr_received MUST pick up the correction.
    let corr_end_s = utc_to_text(&corr_received);
    let out_after = dir.path().join("after.toml");
    let res_after = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out_after.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &corr_end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(res_after.status.success());
    let after_cfg = load_gap_profile_v2(&out_after).unwrap();
    assert_eq!(
        after_cfg.instruments[0]
            .intra_session
            .as_ref()
            .unwrap()
            .max_price,
        dec!(0.09999)
    );
}

/// Kriteria 6: flipping bar labels from `FRESH` to `GAP` must not alter any profile number.
#[test]
fn flipping_fresh_to_gap_does_not_change_profile_numbers() {
    let dir_fresh = tempfile::tempdir().unwrap();
    let dir_gap = tempfile::tempdir().unwrap();
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");

    let mut obs_fresh = Vec::new();
    let data_end = push_block_bars(&mut obs_fresh, &lid, base, 101);
    let mut obs_all_gap = obs_fresh.clone();
    for o in &mut obs_all_gap {
        o.data_quality = DataQuality::Gap;
    }

    {
        let mut s1 = SqliteMarketStore::open(&dir_fresh.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut s1, "p0b14-f", &reg, &obs_fresh, data_end);
        let mut s2 = SqliteMarketStore::open(&dir_gap.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut s2, "p0b14-g", &reg, &obs_all_gap, data_end);
    }

    let end_s = utc_to_text(&data_end);
    let rec_s = utc_to_text(&(data_end + Duration::days(1)));
    let out_f = dir_fresh.path().join("f.toml");
    let out_g = dir_gap.path().join("g.toml");
    let rf = run_gapcal(&[
        "--data-dir",
        dir_fresh.path().to_str().unwrap(),
        "--out",
        out_f.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    let rg = run_gapcal(&[
        "--data-dir",
        dir_gap.path().to_str().unwrap(),
        "--out",
        out_g.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--recorded-at",
        &rec_s,
    ]);
    assert!(rf.status.success());
    assert!(rg.status.success());
    assert_eq!(
        std::fs::read(&out_f).unwrap(),
        std::fs::read(&out_g).unwrap()
    );
}

/// M11: `valid_to` is computed from `valid_from` (defaulting to `data_cutoff`), never from
/// `recorded_at`.
#[test]
fn valid_to_is_independent_of_recorded_at() {
    let dir = tempfile::tempdir().unwrap();
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");
    let mut obs = Vec::new();
    let data_end = push_block_bars(&mut obs, &lid, base, 101);
    {
        let mut store = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut store, "p0b14-m11", &reg, &obs, data_end);
    }

    let end_s = utc_to_text(&data_end);
    let rec1 = data_end + Duration::days(1);
    let rec2 = data_end + Duration::days(90);
    let out1 = dir.path().join("r1.toml");
    let out2 = dir.path().join("r2.toml");
    assert!(run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out1.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--valid-days",
        "180",
        "--recorded-at",
        &utc_to_text(&rec1),
    ])
    .status
    .success());
    assert!(run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out2.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--valid-days",
        "180",
        "--recorded-at",
        &utc_to_text(&rec2),
    ])
    .status
    .success());

    let c1 = load_gap_profile_v2(&out1).unwrap();
    let c2 = load_gap_profile_v2(&out2).unwrap();
    assert_eq!(c1.data_cutoff, data_end);
    assert_eq!(c2.data_cutoff, data_end);
    assert_eq!(c1.valid_from, data_end);
    assert_eq!(c2.valid_from, data_end);
    assert_eq!(c1.valid_to, data_end + Duration::days(180));
    assert_eq!(c2.valid_to, data_end + Duration::days(180));
    assert_eq!(c1.recorded_at, rec1);
    assert_eq!(c2.recorded_at, rec2);
}

/// Kriteria 3 (M6): 99 cross-close observations omit `cross_close`; 99 blocks total
/// (99 intra, 98 cross) fail with non-zero exit and leave no output file.
#[test]
fn fewer_than_100_observations_are_rejected_fail_closed() {
    let dir100 = tempfile::tempdir().unwrap();
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");
    let mut obs100 = Vec::new();
    let end100 = push_block_bars(&mut obs100, &lid, base, 100);
    {
        let mut s = SqliteMarketStore::open(&dir100.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut s, "p0b14-100", &reg, &obs100, end100);
    }
    let out100 = dir100.path().join("p100.toml");
    let r100 = run_gapcal(&[
        "--data-dir",
        dir100.path().to_str().unwrap(),
        "--out",
        out100.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &utc_to_text(&end100),
    ]);
    assert!(r100.status.success());
    let cfg100 = load_gap_profile_v2(&out100).unwrap();
    assert!(cfg100.instruments[0].intra_session.is_some());
    assert!(cfg100.instruments[0].cross_close.is_none());

    let dir99 = tempfile::tempdir().unwrap();
    let mut obs99 = Vec::new();
    let end99 = push_block_bars(&mut obs99, &lid, base, 99);
    {
        let mut s = SqliteMarketStore::open(&dir99.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut s, "p0b14-99", &reg, &obs99, end99);
    }
    let out99 = dir99.path().join("p99.toml");
    let r99 = run_gapcal(&[
        "--data-dir",
        dir99.path().to_str().unwrap(),
        "--out",
        out99.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &utc_to_text(&end99),
    ]);
    assert!(!r99.status.success());
    assert!(!out99.exists());
}

/// Butir 7 (M12): symbols whose observed max decimal digits do not match `point_digits_for`
/// fail closed without creating an output file.
#[test]
fn point_digits_mismatch_against_observed_prices_fails_closed() {
    for (sym, base_price) in [
        ("EURUSD", dec!(1.1023)),
        ("XAUUSD", dec!(2000.12)),
        ("USDJPY", dec!(150.1234)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (reg, lid) = make_reg(sym, MarketClass::Forex);
        let base = ts("2020-01-06T00:00:00Z");
        let mut obs = Vec::new();
        let mut last_end = base;
        for k in 1..=101usize {
            let t = base + Duration::hours(k as i64);
            let step = if sym == "XAUUSD" {
                Decimal::from(k as u64 % 5) * dec!(0.01)
            } else {
                Decimal::from(k as u64 % 5) * dec!(0.0001)
            };
            let o = base_price + step;
            let c = base_price;
            last_end = t + Duration::hours(1);
            obs.push(make_h1_obs(
                &lid,
                t,
                BarPriceBasis::Bid,
                o,
                o.max(c),
                o.min(c),
                c,
                DataQuality::Fresh,
                last_end,
                last_end,
            ));
            obs.push(make_h1_obs(
                &lid,
                t,
                BarPriceBasis::Ask,
                o + dec!(0.01),
                o.max(c) + dec!(0.01),
                o.min(c) + dec!(0.01),
                c + dec!(0.01),
                DataQuality::Fresh,
                last_end,
                last_end,
            ));
        }
        {
            let mut s = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
            persist_page(&mut s, &format!("p0b14-dig-{sym}"), &reg, &obs, last_end);
        }
        let out = dir.path().join("bad_digits.toml");
        let res = run_gapcal(&[
            "--data-dir",
            dir.path().to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--symbols",
            sym,
            "--data-end",
            &utc_to_text(&last_end),
        ]);
        assert!(!res.status.success(), "{sym} must fail digit check");
        assert!(
            String::from_utf8_lossy(&res.stderr).contains("point_digits mismatch"),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        assert!(!out.exists());
    }
}

/// Failure paths: missing `--data-end`, future `--data-end`, `--valid-from < --data-end`,
/// empty DB, and registered symbol with zero bars all exit non-zero and leave no output file.
#[test]
fn failure_paths_exit_nonzero_and_leave_no_output_file() {
    let dir = tempfile::tempdir().unwrap();
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let base = ts("2020-01-06T00:00:00Z");
    let mut obs = Vec::new();
    let data_end = push_block_bars(&mut obs, &lid, base, 101);
    {
        let mut s = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
        persist_page(&mut s, "p0b14-fail", &reg, &obs, data_end);
    }
    let end_s = utc_to_text(&data_end);
    let out = dir.path().join("never_written.toml");

    // 1. Missing --data-end
    let r1 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--symbols",
        "EURUSD",
    ]);
    assert!(!r1.status.success() && !out.exists());

    // 2. Future --data-end
    let r2 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        "2099-01-01T00:00:00Z",
    ]);
    assert!(!r2.status.success() && !out.exists());

    // 3. --valid-from earlier than --data-end
    let r3 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
        "--valid-from",
        "2019-01-01T00:00:00Z",
    ]);
    assert!(!r3.status.success() && !out.exists());

    // 4. Empty DB (no listings)
    let empty_dir = tempfile::tempdir().unwrap();
    drop(SqliteMarketStore::open(&empty_dir.path().join("aiges.sqlite")).unwrap());
    let out_empty = empty_dir.path().join("empty.toml");
    let r4 = run_gapcal(&[
        "--data-dir",
        empty_dir.path().to_str().unwrap(),
        "--out",
        out_empty.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
    ]);
    assert!(!r4.status.success() && !out_empty.exists());

    // 5. Registered symbol with zero bars before cutoff
    let early_out = dir.path().join("no_bars.toml");
    let r5 = run_gapcal(&[
        "--data-dir",
        dir.path().to_str().unwrap(),
        "--out",
        early_out.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        "2019-01-01T00:00:00Z",
    ]);
    assert!(!r5.status.success() && !early_out.exists());
}

fn seeded_eurusd_dir() -> (tempfile::TempDir, DateTime<Utc>) {
    let dir = tempfile::tempdir().unwrap();
    let (reg, lid) = make_reg("EURUSD", MarketClass::Forex);
    let mut obs = Vec::new();
    let data_end = push_block_bars(&mut obs, &lid, ts("2020-01-06T00:00:00Z"), 101);
    let mut store = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    persist_page(&mut store, "p0b14-seed", &reg, &obs, data_end);
    drop(store);
    (dir, data_end)
}

fn run_eurusd(dir: &Path, out: &Path, data_end: DateTime<Utc>, extra: &[&str]) -> Output {
    let end_s = utc_to_text(&data_end);
    let mut args = vec![
        "--data-dir",
        dir.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--symbols",
        "EURUSD",
        "--data-end",
        &end_s,
    ];
    args.extend_from_slice(extra);
    run_gapcal(&args)
}

/// P0B-14-A2: a source database that changes during calibration fails the run and leaves no
/// profile behind; an earlier profile at the same path is kept.
#[test]
fn a2_source_changed_during_run_leaves_no_new_profile() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (dir, data_end) = seeded_eurusd_dir();
    let db = dir.path().join("aiges.sqlite");
    let out = dir.path().join("a2.toml");
    let kept = dir.path().join("a2_kept.toml");
    std::fs::write(&kept, "earlier profile").unwrap();

    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut n = 0u64;
            while !stop.load(Ordering::Relaxed) {
                n += 1;
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&db) {
                    let t =
                        std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000 + n);
                    let _ = f.set_modified(t);
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        let fresh = run_eurusd(dir.path(), &out, data_end, &[]);
        let over = run_eurusd(dir.path(), &kept, data_end, &[]);
        stop.store(true, Ordering::Relaxed);
        assert!(!fresh.status.success() && !over.status.success());
    });
    assert!(!out.exists(), "failed run left a profile behind");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "earlier profile");
}

/// P0B-14-A3: the profile declares Exness as its source, so bars of the same symbol from
/// another provider must never be used, whatever the listing order.
#[test]
fn a3_same_symbol_from_another_provider_is_not_used() {
    let (dir, data_end) = seeded_eurusd_dir();
    let rec = utc_to_text(&(data_end + Duration::days(1)));
    let clean = dir.path().join("clean.toml");
    let ok = run_eurusd(dir.path(), &clean, data_end, &["--recorded-at", &rec]);
    assert!(ok.status.success());

    // Same symbol, listing that sorts before `exness:`, much larger jumps.
    let (mut reg, _) = make_reg("EURUSD", MarketClass::Forex);
    let other = ListingId::new("binance:OTHER:EURUSD:SPOT").unwrap();
    reg.listing.listing_id = other.clone();
    reg.listing.provider_id = ProviderId::new("binance").unwrap();
    reg.listing.venue_id = VenueId::new("OTHER").unwrap();
    let foreign_only = tempfile::tempdir().unwrap();
    for target in [dir.path(), foreign_only.path()] {
        let mut obs = Vec::new();
        for k in 0..210i64 {
            let open = if k % 2 == 0 {
                dec!(1.20000)
            } else {
                dec!(1.40000)
            };
            let start = ts("2020-01-06T00:00:00Z") + Duration::hours(k);
            push_pair(
                &mut obs,
                &other,
                start,
                open,
                dec!(1.30001),
                DataQuality::Fresh,
                start + Duration::hours(1),
            );
        }
        let mut store = SqliteMarketStore::open(&target.join("aiges.sqlite")).unwrap();
        persist_page(&mut store, "p0b14-other", &reg, &obs, data_end);
    }

    let mixed = dir.path().join("mixed.toml");
    let res = run_eurusd(dir.path(), &mixed, data_end, &["--recorded-at", &rec]);
    assert!(res.status.success());
    assert_eq!(
        std::fs::read(&mixed).unwrap(),
        std::fs::read(&clean).unwrap()
    );

    let none = foreign_only.path().join("none.toml");
    let res = run_eurusd(foreign_only.path(), &none, data_end, &[]);
    assert!(!res.status.success() && !none.exists());
}

/// P0B-14-A4: `--recorded-at` in the future and an impossible `--valid-days` are clean errors.
#[test]
fn a4_future_recorded_at_and_overflowing_valid_days_are_rejected() {
    let (dir, data_end) = seeded_eurusd_dir();
    let out = dir.path().join("a4.toml");
    for (extra, expected) in [
        (["--recorded-at", "2099-01-01T00:00:00Z"], "--recorded-at"),
        (["--valid-days", "999999999999999"], "--valid-days"),
        (["--valid-days", "99999999"], "--valid-days"),
        // Representable by chrono, but past year 9999, which RFC 3339 cannot write.
        (["--valid-days", "10000000"], "--valid-days"),
    ] {
        let res = run_eurusd(dir.path(), &out, data_end, &extra);
        let err = String::from_utf8_lossy(&res.stderr).into_owned();
        assert_eq!(res.status.code(), Some(1), "{extra:?}: {err}");
        assert!(err.contains(expected), "{extra:?}: {err}");
        assert!(!out.exists());
    }
}

/// P0B-14-A5 (verifier V1): `--out` must never point at the source database or its sidecar
/// files, directly, by another spelling of the path, or through a symlink.
#[test]
fn a5_output_path_on_the_source_database_is_refused() {
    let (dir, data_end) = seeded_eurusd_dir();
    let db = dir.path().join("aiges.sqlite");
    let before = db_sha256(&db);
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let mut targets = vec![
        db.clone(),
        dir.path().join("sub").join("..").join("aiges.sqlite"),
        dir.path().join("aiges.sqlite-wal"),
        dir.path().join("aiges.sqlite-shm"),
    ];
    #[cfg(unix)]
    {
        let link = dir.path().join("sub").join("profile.toml");
        std::os::unix::fs::symlink(&db, &link).unwrap();
        targets.push(link);
    }
    targets.push(dir.path().join("AIGES.SQLITE-journal"));
    for out in targets {
        let existed = out.exists();
        let res = run_eurusd(dir.path(), &out, data_end, &[]);
        let err = String::from_utf8_lossy(&res.stderr).into_owned();
        assert_eq!(
            db_sha256(&db),
            before,
            "{} overwrote the source",
            out.display()
        );
        assert_eq!(res.status.code(), Some(1), "{}: {err}", out.display());
        assert!(err.contains("--out"), "{}: {err}", out.display());
        assert_eq!(out.exists(), existed);
    }
    let ok = dir.path().join("profile.toml");
    assert!(run_eurusd(dir.path(), &ok, data_end, &[]).status.success());
}

/// P0B-14-A5 (verifier W1): a parent that does not exist yet must not hide the source directory.
#[test]
fn a5_output_through_a_missing_parent_is_refused() {
    let (dir, data_end) = seeded_eurusd_dir();
    let db = dir.path().join("aiges.sqlite");
    let before = db_sha256(&db);
    let out = dir.path().join("nope").join("..").join("aiges.sqlite");
    let res = run_eurusd(dir.path(), &out, data_end, &[]);
    assert_eq!(db_sha256(&db), before, "source database was overwritten");
    assert_eq!(res.status.code(), Some(1));
    // A new nested directory is still a valid target.
    let nested = dir.path().join("a").join("b").join("profile.toml");
    assert!(run_eurusd(dir.path(), &nested, data_end, &[])
        .status
        .success());
    assert!(load_gap_profile_v2(&nested).is_ok());
}

/// P0B-14-A5 (verifier W2): the output replaces its directory entry and never writes into an
/// existing file, so a hard link to the source database cannot damage it.
#[test]
fn a5_output_on_a_hard_link_never_writes_into_the_source() {
    let (dir, data_end) = seeded_eurusd_dir();
    let db = dir.path().join("aiges.sqlite");
    let before = db_sha256(&db);
    let out_dir = tempfile::tempdir_in(dir.path()).unwrap();
    let out = out_dir.path().join("linked.toml");
    std::fs::hard_link(&db, &out).unwrap();
    let res = run_eurusd(dir.path(), &out, data_end, &[]);
    assert_eq!(db_sha256(&db), before, "source database was overwritten");
    assert!(res.status.success());
    assert!(load_gap_profile_v2(&out).is_ok());
    assert_eq!(std::fs::read_dir(out_dir.path()).unwrap().count(), 1);

    // A target that cannot be replaced fails without leaving a temporary file.
    let blocked = out_dir.path().join("blocked.toml");
    std::fs::create_dir(&blocked).unwrap();
    let res = run_eurusd(dir.path(), &blocked, data_end, &[]);
    assert_eq!(res.status.code(), Some(1));
    assert_eq!(std::fs::read_dir(out_dir.path()).unwrap().count(), 2);
}

/// P0B-14-A5 (verifier W3): when `aiges.sqlite` is itself a symlink, both the link and the real
/// database directory are protected.
#[cfg(unix)]
#[test]
fn a5_output_on_a_symlinked_source_is_refused_on_both_sides() {
    let (real, data_end) = seeded_eurusd_dir();
    let real_db = real.path().join("store.db");
    std::fs::rename(real.path().join("aiges.sqlite"), &real_db).unwrap();
    let before = db_sha256(&real_db);
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("aiges.sqlite");
    std::os::unix::fs::symlink(&real_db, &link).unwrap();
    for out in [
        link.clone(),
        dir.path().join("aiges.sqlite-wal"),
        real_db.clone(),
        real.path().join("store.db-wal"),
    ] {
        let res = run_eurusd(dir.path(), &out, data_end, &[]);
        assert_eq!(res.status.code(), Some(1), "{}", out.display());
        assert_eq!(db_sha256(&real_db), before);
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    }
    assert!(!dir.path().join("aiges.sqlite-wal").exists());
    assert!(!real.path().join("store.db-wal").exists());
}
