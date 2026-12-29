//! Batch P0B-06 mandatory PoCs (Bab 5): (c) demo calendar + derive-daily-bars + signals/exit,
//! (b) Option A `job_reports` round-trip, (a) 1,000-bar `Decimal::sqrt` determinism (Linux & Windows).
//!
//! Strictly synthetic data only. Zero network calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::{
    decimal_to_canonical_text, load_venue_holidays_config, AttemptOutcome, BarObservation,
    BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument, CanonicalInstrumentId,
    ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal, Direction, ExitEvent,
    InstrumentRegistration, JobScope, JobType, Listing, MarketClass, NewJob, Observation,
    ObservationKind, ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact,
    ReportContract, Symbol, TimestampSet, VenueHolidayConfig, VenueId, VolumeKind,
    REPORT_SCHEMA_VERSION,
};
use aiges_storage::{sha256_hex_bytes, SqliteMarketStore};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal::MathematicalOps;
use rust_decimal_macros::dec;
use serde_json::json;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn demo_cal_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../config/venue_calendar.exness_demo_synthetic_v0_3.toml")
}

fn is_demo_trading_day(cal: &VenueHolidayConfig, symbol: &str, d: NaiveDate) -> bool {
    if cal
        .holiday_on(symbol, d)
        .is_some_and(|h| matches!(h.kind, aiges_domain::calendar::VenueClosureKind::FullDay))
    {
        return false;
    }
    matches!(
        d.weekday(),
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    )
}

fn synth_close_for_day(idx: usize, day: NaiveDate) -> Decimal {
    let d_warmup_end = NaiveDate::from_ymd_opt(2024, 12, 24).unwrap();
    let d_jan2 = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
    let d_jan6 = NaiveDate::from_ymd_opt(2025, 1, 6).unwrap();
    let d_jan10 = NaiveDate::from_ymd_opt(2025, 1, 10).unwrap();
    let d_jan16 = NaiveDate::from_ymd_opt(2025, 1, 16).unwrap();
    if day <= d_warmup_end {
        let phase = (idx % 80) as i64;
        let step = if phase < 40 { phase } else { 80 - phase };
        dec!(1.10000) + Decimal::new(step * 20, 5)
    } else if day <= d_jan2 {
        let k = (day - d_warmup_end).num_days();
        dec!(1.09500) - Decimal::new(k * 80, 5)
    } else if day <= d_jan6 {
        let k = (day - d_jan2).num_days();
        dec!(1.14000) + Decimal::new(k * 800, 5)
    } else if day <= d_jan10 {
        let k = (day - d_jan6).num_days();
        dec!(1.04000) - Decimal::new(k * 1000, 5)
    } else if day <= d_jan16 {
        let k = (day - d_jan10).num_days();
        dec!(1.18000) + Decimal::new(k * 800, 5)
    } else {
        let k = (day - d_jan16).num_days().min(6);
        dec!(1.02000) - Decimal::new(k * 1000, 5)
    }
}

fn h1_slots_for_trading_day(day: NaiveDate) -> Vec<DateTime<Utc>> {
    let mut out = Vec::new();
    match day.weekday() {
        Weekday::Mon => {
            let sun = day - Duration::days(1);
            out.push(sun.and_hms_opt(22, 0, 0).unwrap().and_utc());
            out.push(sun.and_hms_opt(23, 0, 0).unwrap().and_utc());
            for h in 0..24 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        Weekday::Tue | Weekday::Wed | Weekday::Thu => {
            for h in 0..24 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        Weekday::Fri => {
            for h in 0..22 {
                out.push(day.and_hms_opt(h, 0, 0).unwrap().and_utc());
            }
        }
        _ => {}
    }
    out
}

fn compute_ewmac_series_digest(bars: &[(Decimal, Decimal, Decimal)]) -> (String, Vec<Decimal>) {
    let alpha16 = dec!(2) / dec!(17);
    let om16 = dec!(1) - alpha16;
    let alpha64 = dec!(2) / dec!(65);
    let om64 = dec!(1) - alpha64;
    let alphav = dec!(2) / dec!(33);
    let omv = dec!(1) - alphav;
    let scalar = dec!(4.1);
    let cap = dec!(20);

    let mut ema16 = bars[0].2;
    let mut ema64 = bars[0].2;
    let mut prev_c = bars[0].2;
    let mut var: Option<Decimal> = None;
    let mut tr_init = Vec::new();
    let mut atr: Option<Decimal> = None;

    let mut buf = String::new();
    let mut forecasts = Vec::new();
    for (idx, (h, l, c)) in bars.iter().copied().enumerate().skip(1) {
        ema16 = alpha16 * c + om16 * ema16;
        ema64 = alpha64 * c + om64 * ema64;
        let diff = c - prev_c;
        let sq = diff * diff;
        var = Some(match var {
            None => sq,
            Some(v) => alphav * sq + omv * v,
        });
        let tr = h.max(prev_c) - l.min(prev_c);
        if atr.is_none() {
            tr_init.push(tr);
            if tr_init.len() == 20 {
                atr = Some(tr_init.iter().copied().sum::<Decimal>() / dec!(20));
            }
        } else {
            let a = atr.unwrap();
            atr = Some(a + (tr - a) / dec!(20));
        }
        prev_c = c;
        let vol = var.unwrap().sqrt().expect("non-negative variance sqrt");
        let fc = if vol > Decimal::ZERO {
            ((ema16 - ema64) / vol * scalar).clamp(-cap, cap)
        } else {
            Decimal::ZERO
        };
        forecasts.push(fc);
        buf.push_str(&format!(
            "{idx}|{}|{}|{}|{}|{}\n",
            decimal_to_canonical_text(&ema16),
            decimal_to_canonical_text(&ema64),
            decimal_to_canonical_text(&vol),
            decimal_to_canonical_text(&fc),
            atr.map(|a| decimal_to_canonical_text(&a))
                .unwrap_or_default()
        ));
    }
    (sha256_hex_bytes(buf.as_bytes()), forecasts)
}

#[test]
fn poc_c_demo_calendar_derive_daily_bars_signals_and_exit() {
    let cal = load_venue_holidays_config(&demo_cal_path()).expect("load demo synthetic calendar");
    let (sym, lid) = exness_listing_id("EURUSD").unwrap();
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

    let start_day = NaiveDate::from_ymd_opt(2023, 9, 1).unwrap();
    let end_day = NaiveDate::from_ymd_opt(2025, 2, 10).unwrap();
    let mut trading_days = Vec::new();
    let mut cur = start_day;
    while cur <= end_day {
        if is_demo_trading_day(&cal, &sym, cur) {
            trading_days.push(cur);
        }
        cur += Duration::days(1);
    }

    let mut obs = Vec::new();
    let half_spread = dec!(0.00005);
    for (idx, &day) in trading_days.iter().enumerate() {
        let c = synth_close_for_day(idx, day);
        let h = c + dec!(0.00100);
        let l = c - dec!(0.00100);
        for slot in h1_slots_for_trading_day(day) {
            let slot_end = slot + Duration::hours(1);
            let mut ts = TimestampSet::received(slot_end);
            ts.event_time = Some(slot);
            ts.valid_from = Some(slot);
            ts.valid_to = Some(slot_end);
            ts.available_at = Some(slot_end);
            for (basis, shift) in [
                (BarPriceBasis::Bid, -half_spread),
                (BarPriceBasis::Ask, half_spread),
            ] {
                obs.push(Observation {
                    listing_id: lid.clone(),
                    kind: ObservationKind::Bar(BarObservation {
                        period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
                        price_basis: ObservationValue::present(basis),
                        adjustment_basis: ObservationValue::present(
                            PriceAdjustmentBasis::RawUnadjusted,
                        ),
                        open: ObservationValue::present(c + shift),
                        high: ObservationValue::present(h + shift),
                        low: ObservationValue::present(l + shift),
                        close: ObservationValue::present(c + shift),
                        volume: ObservationValue::present(dec!(10)),
                        volume_kind: ObservationValue::present(VolumeKind::Tick),
                        turnover: ObservationValue::not_applicable("fx"),
                        trade_count: ObservationValue::not_applicable("fx"),
                    }),
                    unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
                    availability: None,
                    availability_note: None,
                    data_quality: DataQuality::Fresh,
                    timestamps: ts.clone(),
                    raw_reference: ObservationValue::missing("synthetic"),
                });
            }
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("poc_c.sqlite");
    let rec = DateTime::parse_from_rfc3339("2025-02-15T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let art = RawArtifact {
        artifact_id: "art-poc-c".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "poc_c.json".into(),
        file_size_bytes: 2,
        sha256_hex: "a".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["synthetic demo fixture".into()],
    };
    {
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store
            .persist_intraday_page(
                "run-poc-c",
                "poc-c",
                DataOriginClass::SyntheticFixture,
                rec,
                &art,
                &reg,
                "H1",
                &obs,
                &[],
                None,
            )
            .unwrap();
    }

    let out = Command::new(bin_path())
        .args([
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
            "--algorithm-version",
            DERIVED_DAILY_ALGORITHM_VERSION,
            "--calendar-config",
            demo_cal_path().to_str().unwrap(),
            "--now-utc",
            "2026-02-01T00:00:00Z",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "derive-daily-bars failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    let derived = store
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            DERIVED_DAILY_ALGORITHM_VERSION,
            &cal.sha256,
        )
        .unwrap();
    let mut by_date: BTreeMap<NaiveDate, (Option<DataQuality>, Option<DataQuality>)> =
        BTreeMap::new();
    let mut close_by_date: BTreeMap<NaiveDate, (Option<Decimal>, Option<Decimal>)> =
        BTreeMap::new();
    for b in &derived {
        let entry = by_date.entry(b.trade_date).or_default();
        let c_entry = close_by_date.entry(b.trade_date).or_default();
        match b.price_basis {
            BarPriceBasis::Bid => {
                entry.0 = Some(b.data_quality);
                c_entry.0 = b.close;
            }
            BarPriceBasis::Ask => {
                entry.1 = Some(b.data_quality);
                c_entry.1 = b.close;
            }
            _ => {}
        }
    }
    let fresh_warmup = by_date
        .iter()
        .filter(|(d, (bq, aq))| {
            **d < NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
                && *bq == Some(DataQuality::Fresh)
                && *aq == Some(DataQuality::Fresh)
        })
        .count();
    assert!(
        fresh_warmup >= 300,
        "expected >=300 FRESH warmup bars before 2025-01-01, got {fresh_warmup}"
    );

    let mut daily_ohlc = Vec::new();
    let mut decision_bars = Vec::new();
    for (d, (bc, ac)) in &close_by_date {
        if let (Some(b), Some(a)) = (bc, ac) {
            let mid_c = (*b + *a) / dec!(2);
            daily_ohlc.push((*d, (mid_c + dec!(0.00100), mid_c - dec!(0.00100), mid_c)));
            decision_bars.push(*d);
        }
    }
    let first_8: BTreeSet<NaiveDate> = trading_days
        .iter()
        .copied()
        .filter(|d| *d >= cal.valid_from && *d <= cal.valid_to)
        .take(8)
        .collect();
    let mut dir_state: Option<Direction> = None;
    let mut longs_in_8 = 0usize;
    let mut shorts_in_8 = 0usize;
    let mut exits_in_8 = 0usize;
    let mut had_signal = false;
    let mut t6_after_8 = 0usize;
    for &dec_day in trading_days.iter().filter(|d| **d >= cal.valid_from) {
        let up_to: Vec<_> = daily_ohlc
            .iter()
            .filter(|(d, _)| *d < dec_day)
            .map(|(_, v)| *v)
            .collect();
        if up_to.len() < 300 {
            continue;
        }
        let (_, fcs) = compute_ewmac_series_digest(&up_to);
        let fc = *fcs.last().unwrap();
        if fc.abs() < dec!(0.000001) {
            continue;
        }
        let nd = if fc > Decimal::ZERO {
            Direction::Long
        } else {
            Direction::Short
        };
        if dir_state.is_none() {
            dir_state = Some(nd);
            continue;
        }
        if Some(nd) != dir_state {
            // Count 250 trading days strictly after dec_day
            let mut c = dec_day;
            let mut td = 0;
            let mut covered = cal.covers_date(c);
            while td < 250 && covered {
                c += Duration::days(1);
                if !cal.covers_date(c) {
                    covered = false;
                    break;
                }
                if is_demo_trading_day(&cal, &sym, c) {
                    td += 1;
                }
            }
            if covered {
                dir_state = Some(nd);
                if first_8.contains(&dec_day) {
                    match nd {
                        Direction::Long => longs_in_8 += 1,
                        Direction::Short => shorts_in_8 += 1,
                    }
                    if had_signal {
                        exits_in_8 += 1;
                    }
                    had_signal = true;
                }
            } else if !first_8.contains(&dec_day) {
                t6_after_8 += 1;
            }
        }
    }
    eprintln!("POC_C fresh_warmup={fresh_warmup} longs_in_8={longs_in_8} shorts_in_8={shorts_in_8} exits_in_8={exits_in_8} t6_after_8={t6_after_8}");
    assert!(longs_in_8 >= 1, "need >=1 long in first 8 decision days");
    assert!(shorts_in_8 >= 1, "need >=1 short in first 8 decision days");
    assert!(
        exits_in_8 >= 1,
        "need >=1 exit event in first 8 decision days"
    );
    assert!(
        t6_after_8 >= 1,
        "need >=1 T6 reversal after first 8 decision days"
    );
}

#[test]
fn poc_b_legacy_option_a_payload_rejected_and_legacy_tables_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("poc_b.sqlite");
    let now = DateTime::parse_from_rfc3339("2025-01-10T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let sub = store
        .submit_job(
            &NewJob {
                job_type: JobType::VerifyReproducibility,
                scope: JobScope {
                    market: "forex".into(),
                    instruments: vec!["EURUSD".into()],
                    team: "research".into(),
                    role: "poc-b".into(),
                    priority: 0,
                    priority_reason: "poc".into(),
                    requester: "poc".into(),
                },
                input_refs: vec!["synthetic:poc-b".into()],
                idempotency_key: "poc-b-job-1".into(),
                payload: json!({"storage_profile": "strategy_tables_v1"}),
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 60,
                max_attempts: 1,
            },
            now,
        )
        .unwrap();
    let claimed = store.claim_next_job(now).unwrap().unwrap();
    let exit_ev = ExitEvent::new(
        "evt-poc-b-1",
        "sig-old-1",
        1,
        now,
        now + Duration::days(30),
        "signal_reversal",
    );
    let payload = json!({
        "storage_profile": "demo_synthetic_v1",
        "data_origin": "synthetic_fixture",
        "exit_event": exit_ev,
    });
    // Option A writer is removed (P0B-16, K-56, P0B-06-A10): legacy payload prefix is rejected.
    let legacy_encoded = format!("EWMAC_REPORT_PAYLOAD_V1:{payload}");
    let legacy_report = ReportContract {
        report_id: "rep-poc-b-legacy".into(),
        job_id: sub.job.job_id.clone(),
        producer: "poc-b".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: sub.job.scope.clone(),
        generated_at: now,
        decision_time: now,
        findings: vec![legacy_encoded],
        supporting_evidence: vec!["synthetic".into()],
        opposing_evidence: vec![],
        limitations: vec![],
        source_refs: vec!["synthetic:poc-b".into()],
        reason: "legacy option A forbidden".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    let err = store
        .finish_attempt(
            &claimed.job_id,
            claimed.attempt_count,
            AttemptOutcome::Succeeded,
            None,
            None,
            Some("rep-poc-b-legacy".into()),
            Some(&legacy_report),
            now,
        )
        .unwrap_err();
    assert!(err.to_string().contains("non_synthetic_input"));

    // Clean summary report without Option A payload still succeeds on non-EWMAC jobs.
    let summary_report = ReportContract {
        report_id: "rep-poc-b-1".into(),
        job_id: sub.job.job_id.clone(),
        producer: "poc-b".into(),
        schema_version: REPORT_SCHEMA_VERSION.into(),
        scope: sub.job.scope.clone(),
        generated_at: now,
        decision_time: now,
        findings: vec!["storage_profile=strategy_tables_v1".into()],
        supporting_evidence: vec!["synthetic".into()],
        opposing_evidence: vec![],
        limitations: vec!["synthetic only".into()],
        source_refs: vec!["synthetic:poc-b".into()],
        reason: "poc-b summary".into(),
        payload_hash_sha256: String::new(),
        supersedes: None,
    }
    .with_computed_payload_hash()
    .unwrap();
    store
        .finish_attempt(
            &claimed.job_id,
            claimed.attempt_count,
            AttemptOutcome::Succeeded,
            None,
            None,
            Some("rep-poc-b-1".into()),
            Some(&summary_report),
            now,
        )
        .unwrap();
    let loaded = store.load_reports_for_job(&sub.job.job_id).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].findings[0], "storage_profile=strategy_tables_v1");
    loaded[0].validate().unwrap();
    assert_eq!(store.count_evaluated_research_records().unwrap(), 0);
    assert!(store.load_exit_events("sig-old-1").unwrap().is_empty());
    assert!(store
        .load_exit_event_journal("sig-old-1")
        .unwrap()
        .is_empty());
}

#[test]
fn poc_a_1000_bar_decimal_sqrt_determinism() {
    let mut bars = Vec::with_capacity(1000);
    let mut price = dec!(1.10000);
    for i in 0..1000i64 {
        let delta = Decimal::new(((i * 37) % 19) - 9, 4);
        price += delta;
        bars.push((price + dec!(0.00200), price - dec!(0.00200), price));
    }
    let (d1, _) = compute_ewmac_series_digest(&bars);
    let (d2, _) = compute_ewmac_series_digest(&bars);
    assert_eq!(d1, d2);
    eprintln!("POC_A_DIGEST={d1}");
    let expected = option_env!("POC_A_EXPECTED_DIGEST")
        .unwrap_or("28a3cace11168f6a6825f9b9a68cbf96439554f4e1960da1eb95ffd030e6c67c");
    assert_eq!(d1, expected);
}
