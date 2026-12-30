//! Regression tests for the storage audit (AUD-P0-STORAGE-*).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aiges_domain::*;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use rusqlite::{params, Connection};
use rust_decimal_macros::dec;
use serde_json::json;

use crate::tests::{decision_ids, report, result, store_with_signal};
use crate::*;

fn t(s: &str) -> DateTime<Utc> {
    utc_from_text(s).unwrap()
}

fn sec(s: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + s, 0).unwrap()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "aiges-integrity-{label}-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> PathBuf {
        self.0.join("aiges.sqlite")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn provenance(run: &str) -> ProvenanceRecord {
    ProvenanceRecord {
        run_id: run.into(),
        pipeline_version: "test".into(),
        origin_class: DataOriginClass::ReconstructedHistorical,
        started_at: t("2026-12-15T10:00:00Z"),
        artifact_count: 0,
        canonical_digest_sha256: "x".into(),
        explicit_limitations: vec![],
    }
}

fn daily(close: Decimal, received_at: &str, available_at: Option<&str>) -> DailyBar {
    let mut timestamps = TimestampSet::received(t(received_at));
    timestamps.available_at = available_at.map(t);
    DailyBar {
        listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
        symbol: Symbol::new("BBCA").unwrap(),
        isin: None,
        segment: VenueSegment::new("MB").unwrap(),
        trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        prev_close: None,
        open: None,
        high: None,
        low: None,
        close,
        change: None,
        volume: None,
        value: None,
        frequency: None,
        offer: None,
        offer_volume: None,
        bid: None,
        bid_volume: None,
        remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        source_product: "src".into(),
        source_file: "f".into(),
        timestamps,
    }
}

fn index(close: Decimal, received_at: &str) -> IndexBar {
    IndexBar {
        listing_id: ListingId::new("bei:IDX:COMPOSITE").unwrap(),
        index_name: "Composite Index".into(),
        trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        prev_close: None,
        open: None,
        high: None,
        low: None,
        close,
        change: None,
        constituent_count: None,
        volume: None,
        value: None,
        frequency: None,
        market_cap: None,
        source_product: "src".into(),
        source_file: "f".into(),
        timestamps: TimestampSet::received(t(received_at)),
    }
}

fn ingest(
    s: &mut SqliteMarketStore,
    run: &str,
    bars: &[DailyBar],
    indices: &[IndexBar],
) -> DomainResult<()> {
    s.persist_ingestion(&provenance(run), &[], &[], bars, indices, &[], &[], &[])
}

fn artifact(id: &str) -> RawArtifact {
    RawArtifact {
        artifact_id: id.into(),
        provider: "p".into(),
        source_product: "bars_h1".into(),
        file_name: "f".into(),
        file_size_bytes: 1,
        sha256_hex: id.into(),
        origin_class: DataOriginClass::ReconstructedHistorical,
        schema_version: "v1".into(),
        received_at: t("2026-12-20T00:00:00Z"),
        limitations: vec![],
    }
}

fn eurusd() -> ListingId {
    ListingId::new("exness:EXNESS:EURUSD").unwrap()
}

fn registration() -> InstrumentRegistration {
    let id = CanonicalInstrumentId::new("FX:EURUSD").unwrap();
    InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: id.clone(),
            market_class: MarketClass::Forex,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: eurusd(),
            canonical_instrument_id: id,
            venue_id: VenueId::new("EXNESS").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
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

/// H1 bar 2026-12-14 00:00-01:00, bid, available at its close.
fn intraday(close: Decimal, quality: DataQuality, received_at: &str) -> Observation {
    let mut timestamps = TimestampSet::received(t(received_at));
    timestamps.valid_from = Some(t("2026-12-14T00:00:00Z"));
    timestamps.valid_to = Some(t("2026-12-14T01:00:00Z"));
    timestamps.available_at = timestamps.valid_to;
    timestamps.event_time = Some(t("2026-12-14T00:59:59.999Z"));
    timestamps.source_published_at = Some(t("2026-12-14T01:00:01Z"));
    timestamps.source_time_raw = Some("1765674000000".into());
    Observation {
        listing_id: eurusd(),
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(BarPriceBasis::Bid),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(dec!(1.05)),
            high: ObservationValue::present(dec!(1.10)),
            low: ObservationValue::present(dec!(1.01)),
            close: ObservationValue::present(close),
            volume: ObservationValue::missing("none"),
            volume_kind: ObservationValue::missing("none"),
            turnover: ObservationValue::present(dec!(123)),
            trade_count: ObservationValue::present(7),
        }),
        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
        timestamps,
        data_quality: quality,
        availability: None,
        availability_note: None,
        raw_reference: ObservationValue::missing("none"),
    }
}

fn page(
    s: &mut SqliteMarketStore,
    run: &str,
    bar: Observation,
) -> DomainResult<IntradayPagePersistOutcome> {
    s.persist_intraday_page(
        run,
        "pv",
        DataOriginClass::ReconstructedHistorical,
        t("2026-12-20T00:00:00Z"),
        &artifact(run),
        &registration(),
        "H1",
        &[bar],
        &[],
        None,
    )
}

fn decision(risk_decision: &str, rules: &str) -> EvaluatedResearchRecord {
    serde_json::from_value(json!({
        "research": {
            "signal_id": "signal-1", "decision_time": "2021-01-18T09:00:00Z",
            "listing_id": "bei:IDX:BBCA:MB", "symbol": "BBCA", "isin": null, "segment": "MB",
            "decision_date": "2021-01-18", "engine_version": "e", "pattern_id": "p",
            "pattern_version": "1", "profile_version": "pr",
            "research_decision": ResearchDecision::SignalCandidate,
            "abstain_reason": null, "candidate": null,
            "supporting_evidence": [], "opposing_evidence": [],
            "market_context": {"trade_date": "2021-01-18", "decision_time": "2021-01-18T09:00:00Z",
                "ihsg_close": null, "ihsg_sma": null, "ihsg_regime": "insufficient_data",
                "top_movers_derived": [], "context_note": ""}
        },
        "risk": {"risk_decision": risk_decision, "rules_version": rules, "rules_sha256": rules,
            "cost_model_version": "c", "cost_model_sha256": "c", "equity_idr": "1",
            "account_margin_cap_idr": "1", "allocated_capital_idr": "1",
            "margin_utilization_pct": "1", "max_trade_risk_budget_idr": "1",
            "planned_risk_idr": "1", "stressed_risk_idr": "1", "estimated_roundtrip_cost_idr": "1",
            "net_tp_idr": "1", "net_rr": "1", "lot_size_calculated": "1", "shares_calculated": "1",
            "reasons": []},
        "event": {"event_decision": EventDecision::Clear, "trading_calendar_status": "x",
            "macro_calendar_status": "x", "news_metadata_status": "x", "reasons": []},
        "eligible_for_saksi_primary": risk_decision == "ALLOW",
        "counterfactual_eligible": risk_decision != "ALLOW"
    }))
    .unwrap()
}

fn tick(ts: i64) -> StoredTick {
    StoredTick {
        receive_ts_us: ts,
        event_ts_us: Some(ts - 1),
        bid_pts: 108_000,
        ask_pts: 108_010,
    }
}

fn append(s: &mut SqliteMarketStore, dir: &Path, seg: &str, ts: &[i64]) -> DomainResult<u64> {
    let ticks: Vec<_> = ts.iter().map(|x| tick(*x)).collect();
    s.append_tick_frame(dir, seg, "EURUSD", "active", "live", 5, &ticks)
}

fn job(key: &str, max_attempts: u32) -> NewJob {
    NewJob {
        job_type: JobType::VerifyReproducibility,
        scope: JobScope {
            market: "m".into(),
            instruments: vec!["EURUSD".into()],
            team: "a".into(),
            role: "r".into(),
            priority: 0,
            priority_reason: "p".into(),
            requester: "u".into(),
        },
        input_refs: vec!["data:v1".into()],
        idempotency_key: key.into(),
        payload: json!({}),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 60,
        max_attempts,
    }
}

/// Runs `action` while another connection holds the write lock, runs `sql`, and commits
/// 300 ms later.
fn while_other_writer_commits<T>(db: &Path, sql: &str, action: impl FnOnce() -> T) -> T {
    let (db, sql) = (db.to_path_buf(), sql.to_string());
    let (locked, wait_for_lock) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let other = Connection::open(db).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        other.execute_batch(&sql).unwrap();
        locked.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        other.execute_batch("COMMIT").unwrap();
    });
    wait_for_lock.recv().unwrap();
    let out = action();
    writer.join().unwrap();
    out
}

// --- STORAGE-01 decision records -----------------------------------------------------------

#[test]
fn ledger_rows_keep_the_exact_decision_they_used() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let cohort = SaksiCohort::PrimarySignalQuality;
    let mut persist = |run: &str, d: &EvaluatedResearchRecord| {
        let ids = s
            .persist_research_evaluation(&[], std::slice::from_ref(d))
            .unwrap();
        let mut r = report();
        r.manifest.run_id = run.to_string();
        let results = [result(cohort, "2026-12-16T00:00:00Z")];
        s.persist_saksi_run(&r, &results, &ids).unwrap();
        ids["signal-1"].clone()
    };
    let allow = decision("ALLOW", "rules-A");
    let reject = decision("REJECT", "rules-B");
    let first = persist("run-1", &allow);
    let second = persist("run-2", &reject);
    let same_as_first = persist("run-3", &allow);

    assert_ne!(first, second);
    assert_eq!(first, same_as_first, "same content is the same record");
    assert_eq!(count(&s.conn, "research_decision_records"), 2);
    let used = |run: &str| {
        s.load_ledger_decision(run, "signal-1", cohort.as_str())
            .unwrap()
            .unwrap()
    };
    assert_eq!(used("run-1"), allow);
    assert_eq!(used("run-2"), reject);
    assert_eq!(used("run-3"), allow);
}

#[test]
fn ledger_refuses_a_result_without_its_stored_decision() {
    let mut s = store_with_signal();
    let results = [result(
        SaksiCohort::PrimarySignalQuality,
        "2026-12-16T00:00:00Z",
    )];
    let missing = s.persist_saksi_run(&report(), &results, &BTreeMap::new());
    assert!(missing.is_err());
    let unknown = BTreeMap::from([("signal-1".to_string(), "decision-x".to_string())]);
    assert!(s.persist_saksi_run(&report(), &results, &unknown).is_err());
    let mut of_other_signal = decision("ALLOW", "rules-A");
    of_other_signal.research.signal_id = "signal-2".into();
    let other = s
        .persist_research_evaluation(&[], &[of_other_signal])
        .unwrap();
    let swapped = BTreeMap::from([("signal-1".to_string(), other["signal-2"].clone())]);
    assert!(s.persist_saksi_run(&report(), &results, &swapped).is_err());
    assert_eq!(count(&s.conn, "saksi_runs"), 0);

    // A retry that names another decision for the same run is not the same evidence.
    s.persist_saksi_run(&report(), &results, &decision_ids())
        .unwrap();
    let other = s
        .persist_research_evaluation(&[], &[decision("REJECT", "rules-B")])
        .unwrap();
    assert!(s.persist_saksi_run(&report(), &results, &other).is_err());
}

#[test]
fn same_run_id_with_a_different_report_is_refused() {
    let mut s = store_with_signal();
    s.persist_saksi_run(&report(), &[], &decision_ids())
        .unwrap();
    let mut changed = report();
    changed.golden_replay_digest_sha256 = "other".into();
    let err = s
        .persist_saksi_run(&changed, &[], &decision_ids())
        .unwrap_err();
    assert!(err.to_string().contains("different payload"), "{err}");
}

#[test]
fn ledger_audit_counts_rows_without_signal_or_decision_record() {
    let mut s = store_with_signal();
    let results = [
        result(SaksiCohort::PrimarySignalQuality, "2026-12-16T00:00:00Z"),
        result(
            SaksiCohort::PrimaryPortfolioConstrained,
            "2026-12-16T00:00:00Z",
        ),
    ];
    s.persist_saksi_run(&report(), &results, &decision_ids())
        .unwrap();
    let audit = |s: &SqliteMarketStore| s.audit_saksi_ledger_integrity("saksi-test").unwrap();
    assert_eq!(audit(&s), (2, 0));
    s.conn
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             DROP TRIGGER trg_research_decision_records_no_delete;
             DELETE FROM research_decision_records;",
        )
        .unwrap();
    assert_eq!(audit(&s), (2, 2), "decision record missing");
    s.conn
        .execute_batch(
            "DROP TRIGGER trg_saksi_evidence_no_update;
             UPDATE saksi_evidence_ledger SET decision_record_id = NULL;
             DROP TRIGGER trg_evaluated_research_no_delete;
             DELETE FROM evaluated_research_records;",
        )
        .unwrap();
    assert_eq!(audit(&s), (2, 2), "signal missing");
}

// --- STORAGE-03/04/05/06/10/18 observations ------------------------------------------------

#[test]
fn daily_and_index_corrections_are_new_records_and_reads_are_point_in_time() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let (jan, feb) = ("2021-01-04T10:00:00Z", "2021-02-01T10:00:00Z");
    let old = daily(dec!(100), jan, Some(jan));
    let new = daily(dec!(90), feb, Some(feb));
    ingest(
        &mut s,
        "r1",
        std::slice::from_ref(&old),
        &[index(dec!(6000), jan)],
    )
    .unwrap();
    ingest(
        &mut s,
        "r2",
        std::slice::from_ref(&new),
        &[index(dec!(5900), feb)],
    )
    .unwrap();

    let closes = |rows: Vec<DailyBar>| rows.iter().map(|b| b.close).collect::<Vec<_>>();
    let as_of = |s: &SqliteMarketStore, at: &str| {
        let bars = closes(s.load_daily_bars_as_of("src", t(at)).unwrap());
        let ix = s.load_index_bars_as_of("Composite Index", t(at)).unwrap();
        (bars, ix.iter().map(|b| b.close).collect::<Vec<_>>())
    };
    let current = |s: &SqliteMarketStore| closes(s.load_daily_bars_by_source("src").unwrap());
    assert_eq!(current(&s), vec![dec!(90)]);
    assert_eq!(
        as_of(&s, "2021-01-05T00:00:00Z"),
        (vec![dec!(100)], vec![dec!(6000)])
    );
    // The boundary itself is included.
    assert_eq!(as_of(&s, feb), (vec![dec!(90)], vec![dec!(5900)]));
    // Not available yet: not returned. The index bar has no available_at: returned as such.
    assert_eq!(
        as_of(&s, "2021-01-04T09:59:59Z"),
        (vec![], vec![dec!(6000)])
    );

    let corrects: Vec<Option<i64>> = s
        .conn
        .prepare("SELECT corrects FROM daily_bars ORDER BY observation_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(corrects, vec![None, Some(1)]);

    // Ingesting either delivery again adds nothing and does not bring the old value back.
    let summary = s.readback_summary().unwrap();
    assert_eq!((summary.daily_bars_total, summary.index_bars_total), (1, 1));
    ingest(&mut s, "r1", &[old], &[index(dec!(6000), jan)]).unwrap();
    ingest(&mut s, "r2", &[new], &[index(dec!(5900), feb)]).unwrap();
    assert_eq!(count(&s.conn, "daily_bars"), 2);
    assert_eq!(count(&s.conn, "index_bars"), 2);
    assert_eq!(current(&s), vec![dec!(90)]);
    assert_eq!(
        s.query_daily_bars_by_ticker("BBCA", 10).unwrap()[0].close,
        dec!(90)
    );

    // A provider that returns to its first value is a further correction, not a duplicate.
    let mar = "2021-03-01T10:00:00Z";
    ingest(&mut s, "r3", &[daily(dec!(100), mar, Some(mar))], &[]).unwrap();
    assert_eq!(count(&s.conn, "daily_bars"), 3);
    assert_eq!(current(&s), vec![dec!(100)]);
    // AUD-P0-STORAGE-25: a changed value received after the PC clock moved backwards
    // (`jan < mar`) is recorded as a new revision ordered by `observation_id`, not rejected.
    let late = ingest(&mut s, "r4", &[daily(dec!(77), jan, Some(jan))], &[]);
    assert!(
        late.is_ok(),
        "clock-backwards revision must succeed: {late:?}"
    );
    assert_eq!(count(&s.conn, "daily_bars"), 4);
    assert_eq!(current(&s), vec![dec!(77)]);
}

#[test]
fn same_symbol_of_two_listings_stays_separate() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let a = daily(dec!(100), "2021-01-04T10:00:00Z", None);
    let mut b = a.clone();
    b.listing_id = ListingId::new("bei:OTHER:BBCA:MB").unwrap();
    b.close = dec!(55);
    ingest(&mut s, "r1", &[a, b], &[]).unwrap();
    assert_eq!(s.load_daily_bars_by_source("src").unwrap().len(), 2);
}

#[test]
fn market_data_digest_excludes_quality_and_availability_while_full_digest_includes_them() {
    let d20 = "2026-12-20T00:00:00Z";

    let mut fresh = SqliteMarketStore::open_in_memory().unwrap();
    page(
        &mut fresh,
        "r-fresh",
        intraday(dec!(1.05), DataQuality::Fresh, d20),
    )
    .unwrap();

    let mut labelled = SqliteMarketStore::open_in_memory().unwrap();
    let mut labelled_bar = intraday(dec!(1.05), DataQuality::Gap, d20);
    labelled_bar.availability = Some(Availability::Holiday);
    page(&mut labelled, "r-labelled", labelled_bar).unwrap();

    let fresh_summary = fresh
        .intraday_bars_summary(&eurusd(), "EURUSD", "H1")
        .unwrap();
    let labelled_summary = labelled
        .intraday_bars_summary(&eurusd(), "EURUSD", "H1")
        .unwrap();

    // Full digests cover labels/availability and therefore differ for the same market data.
    assert_ne!(
        fresh.intraday_db_canonical_digest().unwrap(),
        labelled.intraday_db_canonical_digest().unwrap()
    );
    assert_ne!(
        fresh_summary.canonical_digest_sha256,
        labelled_summary.canonical_digest_sha256
    );

    // Market Data Digests exclude labels/availability and therefore match.
    assert_eq!(
        fresh.intraday_db_market_data_digest().unwrap(),
        labelled.intraday_db_market_data_digest().unwrap()
    );
    assert_eq!(
        fresh_summary.market_data_digest_sha256,
        labelled_summary.market_data_digest_sha256
    );

    // Changing a market-data field changes both digests.
    let mut changed = SqliteMarketStore::open_in_memory().unwrap();
    page(
        &mut changed,
        "r-changed",
        intraday(dec!(1.06), DataQuality::Fresh, d20),
    )
    .unwrap();
    let changed_summary = changed
        .intraday_bars_summary(&eurusd(), "EURUSD", "H1")
        .unwrap();
    assert_ne!(
        fresh.intraday_db_market_data_digest().unwrap(),
        changed.intraday_db_market_data_digest().unwrap()
    );
    assert_ne!(
        fresh_summary.market_data_digest_sha256,
        changed_summary.market_data_digest_sha256
    );
    assert_ne!(
        fresh.intraday_db_canonical_digest().unwrap(),
        changed.intraday_db_canonical_digest().unwrap()
    );

    assert_eq!(
        fresh_summary.canonical_digest_version,
        INTRADAY_INSTRUMENT_CANONICAL_DIGEST_VERSION
    );
    assert_eq!(
        fresh_summary.market_data_digest_version,
        INTRADAY_INSTRUMENT_MARKET_DATA_DIGEST_VERSION
    );
    assert_eq!(
        INTRADAY_DB_CANONICAL_DIGEST_VERSION,
        "aiges-intraday-db-canonical-v1"
    );
    assert_eq!(
        INTRADAY_DB_MARKET_DATA_DIGEST_VERSION,
        "aiges-intraday-db-market-data-v1"
    );
}

/// The digests are a versioned contract (ADR-040): the expected values are built here from literal
/// lines, so dropping, reordering or reformatting any field fails without a version bump.
#[test]
fn digest_lines_match_the_documented_fields_and_order() {
    use sha2::{Digest, Sha256};

    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let mut bar = intraday(dec!(1.0600), DataQuality::Gap, "2026-12-20T00:00:00Z");
    let ObservationKind::Bar(b) = &mut bar.kind else {
        unreachable!()
    };
    b.volume = ObservationValue::present(dec!(120));
    b.volume_kind = ObservationValue::present(VolumeKind::Tick);
    bar.availability = Some(Availability::Holiday);
    page(&mut s, "r", bar).unwrap();

    let market = format!(
        "{}|H1|2026-12-14T00:00:00.000000Z|2026-12-14T01:00:00.000000Z|bid|1.05|1.1|1.01|1.06|120|tick",
        eurusd().as_str()
    );
    let full = format!("{market}|HOLIDAY|GAP");
    let expected = |version: &str, line: &str| {
        hex::encode(Sha256::digest(format!("{version}\0{line}\n").as_bytes()))
    };

    let summary = s.intraday_bars_summary(&eurusd(), "EURUSD", "H1").unwrap();
    assert_eq!(
        s.intraday_db_canonical_digest().unwrap(),
        expected("aiges-intraday-db-canonical-v1", &full)
    );
    assert_eq!(
        s.intraday_db_market_data_digest().unwrap(),
        expected("aiges-intraday-db-market-data-v1", &market)
    );
    assert_eq!(
        summary.canonical_digest_sha256,
        expected("aiges-intraday-canonical-v1", &full)
    );
    assert_eq!(
        summary.market_data_digest_sha256,
        expected("aiges-intraday-market-data-v1", &market)
    );
}

#[test]
fn intraday_revision_is_recorded_and_read_from_the_time_it_was_received() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let (d20, d22) = ("2026-12-20T00:00:00Z", "2026-12-22T00:00:00Z");
    let bar = |close, at| intraday(close, DataQuality::Fresh, at);
    page(&mut s, "r1", bar(dec!(1.05), d20)).unwrap();
    let digest = s.intraday_db_canonical_digest().unwrap();
    let same = page(&mut s, "r2", bar(dec!(1.05), d22)).unwrap();
    assert_eq!(
        (
            same.observations_inserted,
            same.observations_corrected,
            same.observations_duplicate_ignored
        ),
        (0, 0, 1)
    );
    assert_eq!(s.intraday_db_canonical_digest().unwrap(), digest);
    let revised = page(&mut s, "r3", bar(dec!(1.09), d22)).unwrap();
    assert_eq!(
        (
            revised.observations_inserted,
            revised.observations_corrected,
            revised.observations_duplicate_ignored
        ),
        (0, 1, 0)
    );
    assert_ne!(s.intraday_db_canonical_digest().unwrap(), digest);

    let closes = |at: Option<&str>| -> Vec<Decimal> {
        match at {
            None => s.load_intraday_bars(&eurusd(), "H1"),
            Some(at) => s.load_intraday_bars_as_of(&eurusd(), "H1", t(at)),
        }
        .unwrap()
        .iter()
        .map(|r| r.close)
        .collect()
    };
    assert_eq!(closes(None), vec![dec!(1.09)]);
    // `available_at` of the revision is still the bar close, but nobody had it before d22.
    assert_eq!(closes(Some("2026-12-21T00:00:00Z")), vec![dec!(1.05)]);
    assert_eq!(closes(Some(d22)), vec![dec!(1.09)]);
    assert_eq!(closes(Some("2026-12-14T01:00:00Z")), vec![dec!(1.05)]);
    assert!(closes(Some("2026-12-14T00:59:59Z")).is_empty());
}

/// A changed value in any provider field is a revision; a changed gap label is not.
#[test]
fn every_intraday_provider_field_can_show_a_revision() {
    type Edit = fn(&mut BarObservation);
    let edits: [(&str, Edit); 7] = [
        ("open", |b| b.open = ObservationValue::present(dec!(1.06))),
        ("high", |b| b.high = ObservationValue::present(dec!(1.2))),
        ("low", |b| b.low = ObservationValue::missing("none")),
        ("volume", |b| b.volume = ObservationValue::present(dec!(5))),
        ("volume_kind", |b| {
            b.volume_kind = ObservationValue::present(VolumeKind::Tick)
        }),
        ("turnover", |b| {
            b.turnover = ObservationValue::present(dec!(124))
        }),
        ("trade_count", |b| {
            b.trade_count = ObservationValue::present(8)
        }),
    ];
    for (field, edit) in edits {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let bar = |q| intraday(dec!(1.05), q, "2026-12-20T00:00:00Z");
        page(&mut s, "r1", bar(DataQuality::Fresh)).unwrap();
        let label = page(&mut s, "r2", bar(DataQuality::Gap)).unwrap();
        assert_eq!(label.observations_duplicate_ignored, 1);
        let mut changed = bar(DataQuality::Fresh);
        let ObservationKind::Bar(b) = &mut changed.kind else {
            unreachable!()
        };
        edit(b);
        let out = page(&mut s, "r3", changed).unwrap();
        assert_eq!(out.observations_corrected, 1, "{field} change was dropped");
    }
}

#[test]
fn intraday_round_trip_keeps_every_timestamp_and_field() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let bar = intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T00:00:00Z");
    page(&mut s, "r1", bar.clone()).unwrap();
    let row = s.load_intraday_bars(&eurusd(), "H1").unwrap().remove(0);
    assert_eq!(row.event_time, bar.timestamps.event_time);
    assert_eq!(row.source_published_at, bar.timestamps.source_published_at);
    assert_eq!(row.source_time_raw, bar.timestamps.source_time_raw);
    assert_eq!(row.received_at, bar.timestamps.received_at);
    assert_eq!(row.available_at, bar.timestamps.available_at);
    assert!(row.recorded_at.is_some());
    assert_eq!(row.turnover, Some(dec!(123)));
    assert_eq!(row.trade_count, Some(7));
    // One text per origin class in every ingest path (STORAGE-21).
    s.persist_ingestion(
        &provenance("eod"),
        &[artifact("a")],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    )
    .unwrap();
    for table in ["raw_artifacts", "ingestion_runs"] {
        let kinds: i64 = s
            .conn
            .query_row(
                &format!("SELECT COUNT(DISTINCT origin_class) FROM {table}"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kinds, 1, "{table}");
    }
}

#[test]
fn every_domain_data_quality_is_storable_intraday() {
    for quality in [
        DataQuality::Fresh,
        DataQuality::Delayed,
        DataQuality::Stale,
        DataQuality::Gap,
        DataQuality::Invalid,
        DataQuality::Quarantined,
        DataQuality::ProviderUnavailable,
    ] {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let bar = intraday(dec!(1.05), quality, "2026-12-20T00:00:00Z");
        page(&mut s, "r1", bar).unwrap();
        let rows = s.load_intraday_bars(&eurusd(), "H1").unwrap();
        assert_eq!(rows.len(), 1, "{}", quality.as_str());
        assert_eq!(rows[0].data_quality, quality);
    }
}

#[test]
fn corporate_action_published_after_the_decision_is_not_returned() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let action = |id: &str, available_at: Option<&str>| {
        let mut timestamps = TimestampSet::received(t("2026-12-15T10:00:00Z"));
        timestamps.available_at = available_at.map(t);
        CorporateActionEvent {
            form_code: "E0X3".into(),
            form_name: "D".into(),
            data_id: Some(id.into()),
            data_version: 1,
            correction_from: None,
            canonical_instrument_id: CanonicalInstrumentId::new("IDX:BBCA").unwrap(),
            symbol: Symbol::new("BBCA").unwrap(),
            isin: None,
            issuer_name: None,
            issuer_status: None,
            action_type: CorporateActionType::CashDividend,
            raw_jenis_form: "Dividen Tunai".into(),
            letter_number: None,
            subject: None,
            submit_datetime: None,
            effective_date: None,
            cum_date: None,
            ex_date: None,
            dps_datetime: None,
            payment_date: None,
            ratio_numerator: None,
            ratio_denominator: None,
            is_post_ex_revision: false,
            source_product: "x".into(),
            source_file: "x".into(),
            timestamps,
        }
    };
    let actions = [
        action("known", Some("2021-01-04T00:00:00Z")),
        action("later", Some("2021-01-04T00:00:01Z")),
        action("unverified", None),
    ];
    s.persist_ingestion(&provenance("r"), &[], &[], &[], &[], &actions, &[], &[])
        .unwrap();
    let ids: Vec<_> = s
        .load_corporate_actions_as_of(t("2021-01-04T00:00:00Z"))
        .unwrap()
        .into_iter()
        .map(|a| (a.data_id.unwrap(), a.timestamps.available_at.is_some()))
        .collect();
    assert_eq!(
        ids,
        vec![
            ("known".to_string(), true),
            ("unverified".to_string(), false)
        ]
    );
}

// --- STORAGE-02/08/09/22 tick segments -----------------------------------------------------

fn status(s: &SqliteMarketStore, seg: &str) -> String {
    s.conn
        .query_row(
            "SELECT status FROM tick_segments WHERE segment_id = ?1",
            params![seg],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn scan_detects_frames_lost_at_a_frame_boundary_empty_and_missing_files() {
    let d = TempDir::new("scan");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    let mut boundary = 0;
    for seg in ["boundary", "empty", "missing", "whole"] {
        append(&mut s, &d.0, seg, &[1, 2]).unwrap();
        let first = std::fs::metadata(d.0.join(format!("{seg}.atks"))).unwrap();
        boundary = first.len();
        append(&mut s, &d.0, seg, &[3, 4]).unwrap();
    }
    let cut = |seg: &str, len: u64| {
        let path = d.0.join(format!("{seg}.atks"));
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(len).unwrap();
    };
    cut("boundary", boundary);
    cut("empty", 0);
    std::fs::remove_file(d.0.join("missing.atks")).unwrap();
    let scan = s.scan_and_verify_tick_segments_on_startup(&d.0).unwrap();
    assert_eq!(scan.segments_scanned, 4);
    assert_eq!(scan.intact_segments, 1);
    assert_eq!(
        scan.truncated_or_corrupt_segments,
        vec!["boundary", "empty", "missing"]
    );
    for seg in ["boundary", "empty", "missing"] {
        assert_eq!(status(&s, seg), "TRUNCATED_RECOVERED");
        assert!(append(&mut s, &d.0, seg, &[9]).is_err());
    }
    assert_eq!(status(&s, "whole"), "ACTIVE");
    let records: i64 = s
        .conn
        .query_row(
            "SELECT record_count FROM tick_segments WHERE segment_id = 'whole'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(records, 4);
}

/// Bytes the checksum does not cover (header time range) or that repeat valid frames.
#[test]
fn scan_detects_a_changed_header_time_range_and_a_repeated_frame() {
    let d = TempDir::new("header");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    append(&mut s, &d.0, "header", &[1, 2]).unwrap();
    append(&mut s, &d.0, "repeated", &[1, 2]).unwrap();
    let path = d.0.join("header.atks");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[20] ^= 0xFF;
    std::fs::write(&path, bytes).unwrap();
    let path = d.0.join("repeated.atks");
    let frame = std::fs::read(&path).unwrap();
    let twice = [frame.clone(), frame].concat();
    let (ticks, frames, corrupt) = verify_atks_bytes(&twice);
    assert_eq!((ticks.len(), frames, corrupt), (2, 1, true));
    std::fs::write(&path, twice).unwrap();
    let scan = s.scan_and_verify_tick_segments_on_startup(&d.0).unwrap();
    assert_eq!(scan.intact_segments, 0, "{scan:?}");
}

#[test]
fn failed_index_write_leaves_no_bytes_and_the_retry_stays_readable() {
    let d = TempDir::new("retry");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    let path = d.0.join("A.atks");
    append(&mut s, &d.0, "A", &[1, 2]).unwrap();
    let before = std::fs::metadata(&path).unwrap().len();
    // The index refuses the frame after the file was already written.
    s.conn
        .execute_batch(
            "CREATE TRIGGER fail_index BEFORE INSERT ON tick_frames
             BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        )
        .unwrap();
    let err = append(&mut s, &d.0, "A", &[3, 4]).unwrap_err();
    assert!(err.to_string().contains("disk full"), "{err}");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), before);
    s.conn.execute_batch("DROP TRIGGER fail_index").unwrap();
    append(&mut s, &d.0, "A", &[3, 4]).unwrap();
    append(&mut s, &d.0, "A", &[5, 6]).unwrap();
    let (ticks, frames, corrupt) = read_atks_segment_file(&path).unwrap();
    let times: Vec<_> = ticks.iter().map(|x| x.receive_ts_us).collect();
    assert_eq!((times, frames, corrupt), (vec![1, 2, 3, 4, 5, 6], 3, false));
    let scan = s.scan_and_verify_tick_segments_on_startup(&d.0).unwrap();
    assert_eq!(scan.intact_segments, 1);
}

#[test]
fn file_that_does_not_match_its_index_is_reported_and_never_appended_to() {
    let d = TempDir::new("orphan");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    std::fs::write(d.0.join("torn.atks"), b"ATK2torn").unwrap();
    append(&mut s, &d.0, "longer", &[1]).unwrap();
    append(&mut s, &d.0, "donor", &[2]).unwrap();
    // A complete, valid frame that the index never acknowledged.
    let mut bytes = std::fs::read(d.0.join("longer.atks")).unwrap();
    bytes.extend(std::fs::read(d.0.join("donor.atks")).unwrap());
    assert!(!verify_atks_bytes(&bytes).2);
    std::fs::write(d.0.join("longer.atks"), &bytes).unwrap();

    for seg in ["torn", "longer"] {
        let err = append(&mut s, &d.0, seg, &[3]).unwrap_err();
        assert!(err.to_string().contains("refusing to append"), "{err}");
    }
    assert_eq!(std::fs::read(d.0.join("longer.atks")).unwrap(), bytes);
    let scan = s.scan_and_verify_tick_segments_on_startup(&d.0).unwrap();
    assert_eq!(scan.unindexed_files, vec!["torn.atks"]);
    assert_eq!(scan.truncated_or_corrupt_segments, vec!["longer"]);
    assert_eq!(scan.intact_segments, 1);
}

#[test]
fn one_ledger_entry_protects_every_segment_it_references() {
    let d = TempDir::new("refs");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    for seg in ["A", "B", "free"] {
        append(&mut s, &d.0, seg, &[1]).unwrap();
    }
    for seg in ["A", "B", "B"] {
        s.add_tick_ledger_ref("sig-1", seg, sec(0)).unwrap();
    }
    assert_eq!(count(&s.conn, "ledger_segment_refs"), 2);
    for seg in ["A", "B"] {
        let err = s.delete_tick_segment(&d.0, seg).unwrap_err();
        assert!(matches!(err, DomainError::ValidationError(_)), "{err}");
        assert!(d.0.join(format!("{seg}.atks")).exists());
        // The database refuses it as well, without the check in code.
        for table in ["tick_segments", "tick_frames"] {
            let sql = format!("DELETE FROM {table} WHERE segment_id = '{seg}'");
            let err = s.conn.execute(&sql, []).unwrap_err();
            assert!(err.to_string().contains("referenced by evidence"), "{err}");
        }
    }
    assert!(s
        .conn
        .execute("DELETE FROM ledger_segment_refs", [])
        .is_err());
    s.delete_tick_segment(&d.0, "free").unwrap();
    assert!(!d.0.join("free.atks").exists());
}

// --- STORAGE-11/13/17 jobs and concurrency -------------------------------------------------

#[test]
fn accepted_cancellation_survives_crash_recovery() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let id = s.submit_job(&job("k", 3), sec(0)).unwrap().job.job_id;
    s.claim_next_job(sec(1)).unwrap().unwrap();
    assert_eq!(
        s.request_cancel(&id, sec(2)).unwrap(),
        CancelOutcome::CancelRequestedRunning
    );
    assert_eq!(s.recover_interrupted_running_jobs(sec(3)).unwrap(), 1);
    let stored = s.get_job(&id).unwrap().unwrap();
    assert_eq!(stored.status, JobStatus::Cancelled);
    assert_eq!(stored.finished_at, Some(sec(3)));
    let attempts = s.load_job_attempts(&id).unwrap();
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Cancelled));
    assert!(s.claim_next_job(sec(4)).unwrap().is_none());
}

#[test]
fn recovery_requeues_only_while_attempts_remain() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let id = s.submit_job(&job("k", 2), sec(0)).unwrap().job.job_id;
    for (attempt, expected) in [(1, JobStatus::Queued), (2, JobStatus::TimedOut)] {
        s.claim_next_job(sec(attempt)).unwrap().unwrap();
        s.recover_interrupted_running_jobs(sec(attempt)).unwrap();
        assert_eq!(s.get_job(&id).unwrap().unwrap().status, expected);
    }
}

#[test]
fn read_then_write_waits_for_another_writer_instead_of_failing() {
    let d = TempDir::new("busy");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    let ids = s
        .persist_research_evaluation(&[], &[decision("ALLOW", "rules-A")])
        .unwrap();
    let results = [result(
        SaksiCohort::PrimarySignalQuality,
        "2026-12-16T00:00:00Z",
    )];
    let sql = |v: &str| format!("INSERT INTO venues VALUES ('{v}')");
    while_other_writer_commits(&d.db(), &sql("V1"), || {
        s.persist_saksi_run(&report(), &results, &ids).unwrap()
    });
    while_other_writer_commits(&d.db(), &sql("V2"), || {
        append(&mut s, &d.0, "A", &[1]).unwrap()
    });
    let bar = intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T00:00:00Z");
    while_other_writer_commits(&d.db(), &sql("V3"), || page(&mut s, "r1", bar).unwrap());
}

#[test]
fn team_changes_decide_on_the_state_inside_their_own_transaction() {
    let d = TempDir::new("team");
    let mut s = SqliteMarketStore::open(&d.db()).unwrap();
    let team = TeamRecord {
        team_id: "t".into(),
        role: TeamRole::ResearchTeam,
        market_class: MarketClass::Forex,
        allowed_venues: vec!["EXNESS".into()],
        allowed_instruments: vec!["EURUSD".into()],
        permissions: vec![TeamPermission::RunResearch],
        lifecycle: TeamLifecycle::Active,
        rules_version: "r".into(),
        max_concurrent_jobs: 1,
        last_heartbeat_at: None,
        registered_at: sec(0),
        updated_at: sec(0),
    };
    s.register_team(&team, "a", "r").unwrap();
    let sql = "UPDATE research_teams SET max_concurrent_jobs = 5";
    while_other_writer_commits(&d.db(), sql, || {
        s.update_team_limit("t", 2, "a", "r", sec(1)).unwrap()
    });
    let history = s.load_team_lifecycle_history("t").unwrap();
    assert!(history.last().unwrap().reason.contains("5->2"));

    let sql = "UPDATE research_teams SET lifecycle = 'retired'";
    let revived = while_other_writer_commits(&d.db(), sql, || {
        s.transition_team_lifecycle("t", TeamLifecycle::Active, "a", "r", sec(1))
    });
    let err = revived.expect_err("a retired team must stay retired");
    assert!(err.to_string().contains("cannot transition back"), "{err}");
    let stored = s.get_team("t").unwrap().unwrap();
    assert_eq!(stored.lifecycle, TeamLifecycle::Retired);
}

// --- Migration 0009 on a populated 0008 database, and STORAGE-07 ---------------------------

/// Rows in every table that 0009 rebuilds or protects, written with the 0008 schema.
const ROWS_0008: &str = r#"
INSERT INTO ingestion_runs VALUES ('run','v','ReconstructedHistorical','2026-12-20T00:00:00.000000Z',1,'','[]');
INSERT INTO raw_artifacts VALUES ('art','run','p','bars_h1','f',1,'sha','ReconstructedHistorical','v','2026-12-20T00:00:00.000000Z','[]');
INSERT INTO venues VALUES ('EXNESS');
INSERT INTO providers VALUES ('exness');
INSERT OR IGNORE INTO canonical_instruments VALUES ('FX:EURUSD','forex',NULL,NULL,'[]');
INSERT INTO listings (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment,
    price_currency, settlement_currency, contract_type, source_product)
VALUES ('exness:EXNESS:EURUSD','FX:EURUSD','EXNESS','exness','EURUSD','','USD','USD','cfd','bars_h1');
INSERT INTO daily_bars (listing_id, symbol, venue_segment, trade_date, close, adjustment_basis, data_quality,
    source_product, source_file, received_at, recorded_at)
VALUES ('bei:IDX:BBCA:MB','BBCA','MB','2021-01-04','100','raw_unadjusted','FRESH','src','f',
    '2021-01-04T10:00:00.000000Z','2021-01-04T10:00:00.000000Z');
INSERT INTO index_bars (listing_id, index_name, trade_date, close, source_product, source_file, received_at, recorded_at)
VALUES ('bei:IDX:COMPOSITE','Composite Index','2021-01-04','6000','src','f',
    '2021-01-04T10:00:00.000000Z','2021-01-04T10:00:00.000000Z');
INSERT INTO intraday_bars (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
    period_start, period_end, price_basis, open, high, low, close, data_quality, raw_run_id, raw_artifact_id,
    received_at, source_product)
VALUES ('exness:EXNESS:EURUSD','FX:EURUSD','exness','EXNESS','EURUSD','H1','2026-12-14T00:00:00.000000Z',
    '2026-12-14T01:00:00.000000Z','bid','1.05','1.1','1.01','1.05','FRESH','run','art',
    '2026-12-20T00:00:00.000000Z','bars_h1');
INSERT INTO saksi_runs (run_id, simulator_version, engine_version, rules_version, cost_model_version,
    data_origin_class, golden_replay_digest_sha256, manifest_json, report_json)
VALUES ('old-run','sim','e','r','c','synthetic_fixture','d','{}','{}');
INSERT INTO saksi_evidence_ledger (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol, venue_segment,
    decision_date, outcome, is_ambiguous, exposure_retained_while_suspended, lots, shares, gross_pnl_idr,
    total_cost_idr, net_pnl_idr, planned_risk_idr, actual_simulated_risk_idr, bars_held, pre_signal_json, payload_json)
VALUES ('old-run','signal-1','primary_signal_quality','x','bei:IDX:BBCA:MB','BBCA','MB','2021-01-18',
    'stop_loss_hit',0,0,'1','100','-50','1','-51','50','50',5,'{}','{}');
INSERT INTO tick_segments (segment_id, instrument, tier, data_label, point_digits, file_name, min_ts_us, max_ts_us,
    record_count, frame_count)
VALUES ('seg','EURUSD','active','live',5,'seg.atks',1,2,2,1);
INSERT INTO tick_frames VALUES (1,'seg',0,100,1,2,2,'sha');
INSERT INTO ledger_segment_refs VALUES ('sig-1','seg','2026-12-20T00:00:00.000000Z');
INSERT INTO exit_events VALUES ('signal-1',1,'ev-1','exit-event-v1','i','v','r','{}','h','t');
INSERT INTO exit_event_journal VALUES (7,'signal-1','ev-1',1,'exit-event-v1','{}','h','applied',NULL,NULL,NULL,'d',
    '2026-12-20T00:00:00.000000Z');
INSERT INTO exit_event_journal VALUES (8,'signal-1','ev-3',3,'exit-event-v1','{}','h','rejected','out_of_sequence',2,3,'d',
    '2026-12-20T00:00:00.000000Z');
INSERT INTO jobs (job_id, job_type, contract_version, scope_json, priority, input_refs_json, idempotency_key,
    payload_hash_sha256, payload_json, created_at, timeout_seconds, max_attempts, status)
VALUES ('job','run_research_baseline','v','{}',0,'[]','k','h','{}','t',1,1,'FAILED');
INSERT INTO job_reports VALUES ('rep','job','p','v','{}','t','t','[]','[]','[]','[]','[]','r','h',NULL,'{}');
INSERT INTO research_teams VALUES ('team','research_team','forex','[]','[]','[]','active','r',1,NULL,'t','t');
INSERT INTO team_lifecycle_events VALUES (1,'team',NULL,'active','r','a','t');
INSERT INTO job_admission_audit VALUES (1,'team','forex','EXNESS','[]','run_research','controller','u','admitted',NULL,'d','t');
INSERT INTO shared_team_reports VALUES ('srep','v','team','forex','controller','t','t','h','{}');
"#;

/// A populated database at schema version 8, as an older binary left it.
fn create_0008(dir: &TempDir) -> Connection {
    let mut conn = Connection::open(dir.db()).unwrap();
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
        .unwrap();
    migrations::migrate(&mut conn, &migrations::MIGRATIONS[..8]).unwrap();
    let payload = serde_json::to_string(&decision("ALLOW", "rules-A")).unwrap();
    conn.execute(
        "INSERT INTO evaluated_research_records VALUES
         ('signal-1','2021-01-18','bei:IDX:BBCA:MB','BBCA',NULL,'MB','e','p','1','pr',
          'SIGNAL_CANDIDATE','ALLOW','CLEAR',1,0,'1','1','1','1','1',?1)",
        params![payload],
    )
    .unwrap();
    conn.execute_batch(ROWS_0008).unwrap();
    conn
}

fn migrated_store(dir: &TempDir) -> SqliteMarketStore {
    drop(create_0008(dir));
    SqliteMarketStore::open(&dir.db()).unwrap()
}

/// Every table row as text, for the columns that schema version 8 had.
fn dump(conn: &Connection, table: &str, columns: &[String]) -> Vec<String> {
    let list = columns
        .iter()
        .map(|c| format!("quote({c})"))
        .collect::<Vec<_>>()
        .join("||'|'||");
    conn.prepare(&format!("SELECT {list} FROM {table} ORDER BY 1"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn migration_0009_keeps_every_row_of_a_populated_0008_database() {
    let dir = TempDir::new("migrate");
    let tables_of = |conn: &Connection| -> Vec<String> {
        conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name <> 'schema_migrations' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    };
    let old = create_0008(&dir);
    // Every column of the rebuilt bar tables holds a value, so a dropped column cannot hide
    // behind a NULL. Columns with a CHECK take the first value the schema accepts.
    for table in ["daily_bars", "index_bars", "intraday_bars"] {
        let columns: Vec<String> = old
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for c in columns {
            let sql = format!("UPDATE {table} SET {c} = ?1 WHERE {c} IS NULL");
            let filled = [format!("old {c}"), "OPEN".into(), "tick".into()]
                .iter()
                .any(|v| old.execute(&sql, params![v]).is_ok());
            assert!(filled, "no accepted value for {table}.{c}");
        }
    }
    let mut before = Vec::new();
    for table in tables_of(&old) {
        let columns: Vec<String> = old
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let rows = dump(&old, &table, &columns);
        before.push((table, columns, rows));
    }
    drop(old);
    let store = SqliteMarketStore::open(&dir.db()).unwrap();
    let mut compared = 0;
    for (table, columns, rows) in before {
        assert_eq!(rows, dump(&store.conn, &table, &columns), "{table}");
        compared += rows.len();
    }
    assert!(compared >= 20, "only {compared} rows compared");
    let problems = |pragma: &str| -> i64 {
        store
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {pragma}"), [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(problems("pragma_foreign_key_check"), 0);
    assert_eq!(
        problems("pragma_integrity_check WHERE integrity_check <> 'ok'"),
        0
    );
    let stale: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE sql LIKE '%\\_v2%' ESCAPE '\\'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stale, 0, "no reference to a temporary table name remains");
    drop(store);
    SqliteMarketStore::open(&dir.db()).unwrap();
}

#[test]
fn migrated_rows_stay_unverified_and_can_be_corrected() {
    let dir = TempDir::new("migrated-use");
    let mut s = migrated_store(&dir);
    let row = s.load_intraday_bars(&eurusd(), "H1").unwrap().remove(0);
    assert_eq!(row.available_at, None, "availability is never guessed");
    assert_eq!(
        (row.event_time, row.turnover, row.recorded_at),
        (None, None, None)
    );
    // An unverified bar is returned as unverified, but never before it closed.
    let as_of = |s: &SqliteMarketStore, at: &str| {
        s.load_intraday_bars_as_of(&eurusd(), "H1", t(at)).unwrap()
    };
    assert_eq!(as_of(&s, "2026-12-14T01:00:00Z").len(), 1);
    assert!(as_of(&s, "2026-12-14T00:59:59Z").is_empty());
    // Equal prices are a duplicate even though 0008 had no column for turnover.
    let fresh = |close| intraday(close, DataQuality::Fresh, "2026-12-22T00:00:00Z");
    let same = page(&mut s, "r2", fresh(dec!(1.05))).unwrap();
    assert_eq!(same.observations_duplicate_ignored, 1);
    let revised = page(&mut s, "r3", fresh(dec!(1.09))).unwrap();
    assert_eq!(revised.observations_corrected, 1);
    let feb = "2021-02-01T10:00:00Z";
    ingest(
        &mut s,
        "r4",
        &[daily(dec!(90), feb, None)],
        &[index(dec!(5900), feb)],
    )
    .unwrap();
    assert_eq!(count(&s.conn, "daily_bars"), 2);
    assert_eq!(count(&s.conn, "index_bars"), 2);

    // The old ledger row does not claim a decision record; equal content reuses the copy.
    let old = s.load_ledger_decision("old-run", "signal-1", "primary_signal_quality");
    assert_eq!(old.unwrap(), None);
    let ids = s
        .persist_research_evaluation(&[], &[decision("ALLOW", "rules-A")])
        .unwrap();
    assert_eq!(ids["signal-1"], "legacy:signal-1");
    let ids = s
        .persist_research_evaluation(&[], &[decision("REJECT", "rules-B")])
        .unwrap();
    assert_ne!(ids["signal-1"], "legacy:signal-1");
    assert_eq!(count(&s.conn, "research_decision_records"), 2);
    let journal = s
        .conn
        .query_row("SELECT MAX(journal_seq) FROM exit_event_journal", [], |r| {
            r.get::<_, i64>(0)
        });
    assert_eq!(journal.unwrap(), 8);
}

/// STORAGE-07: UPDATE, DELETE and REPLACE are refused on every append-only table.
#[test]
fn append_only_tables_refuse_update_delete_and_replace() {
    let dir = TempDir::new("append-only");
    let mut s = migrated_store(&dir);
    // Seed 1 row in each of the four migration 0023 tables (P0C-03).
    p0c03::write_run(&mut s, "ao-run", &["E-05".to_string()], true);
    // Seed 1 row in the migration 0011 append-only tables so UPDATE/DELETE/REPLACE triggers fire.
    let sha = crate::sha256_hex_bytes(b"{}");
    s.conn
        .execute(
            "INSERT INTO raw_payloads
             (provider, payload_sha256, uncompressed_bytes, compressed_bytes, relative_path, created_at)
             VALUES ('exness', ?1, 2, 22, ?2, '2026-12-25T00:00:00Z')",
            params![sha, crate::raw_payload_relative_path("exness", &sha).unwrap()],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO raw_payload_pages
             (job_id, page_seq, provider, source_kind, instrument, timeframe, origin_class,
              payload_sha256, locator_masked, received_at, pipeline_version, request_context_json)
             VALUES ('job-ao', 1, 'exness', 'rest_candles', 'EURUSD', 'H1', 'synthetic_fixture',
                     ?1, '/v1/market-data/accounts/***0001/candles', '2026-12-25T00:00:00Z', 'v1', '{}')",
            params![sha],
        )
        .unwrap();
    // Seed 1 row in the migration 0012 append-only tables so UPDATE/DELETE/REPLACE triggers fire.
    let first_obs_id: i64 = s
        .conn
        .query_row("SELECT MIN(observation_id) FROM daily_bars", [], |r| {
            r.get(0)
        })
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_run_price_versions
             (run_id, price_version_rule, decision_bars_sha256, simulation_bars_sha256, recorded_at)
             VALUES ('old-run', 'known_at_use_v1', ?1, ?1, '2026-12-25T00:00:00Z')",
            params![sha],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_decision_price_snapshots
             (run_id, signal_id, listing_id, symbol, trade_date, open, high, low, close,
              bid, offer, available_at, received_at, source_product, source_file, observation_id)
             VALUES ('old-run', 'signal-1', 'bei:IDX:BBCA:MB', 'BBCA', '2021-01-04',
                     NULL, NULL, NULL, '100', NULL, NULL, NULL, '2026-12-25T00:00:00Z',
                     'src', 'f', ?1)",
            params![first_obs_id],
        )
        .unwrap();
    // Seed 1 row in the 3 event tables added to the append-only set by migration 0013.
    s.conn
        .execute_batch(
            "INSERT INTO corporate_action_events
             (form_code, form_name, data_id, data_version, canonical_instrument_id, symbol,
              action_type, raw_jenis_form, is_post_ex_revision, source_product, source_file,
              received_at, recorded_at)
             VALUES ('E0X3', 'D', 'd-ao', 1, 'IDX:BBCA', 'BBCA', 'cash_dividend', 'Div',
                     0, 'src', 'f', '2026-12-25T00:00:00Z', '2026-12-25T00:00:00Z');
             INSERT INTO trading_state_events
             (venue_id, session_date, orderbook_id, timestamp_ns, trading_state, reason,
              source_product, source_file)
             VALUES ('IDX', '2021-01-04', 1, 100, 'TRADING', 'open', 'itch', 'f');
             INSERT INTO quarantine_records
             (run_id, source_product, source_file, record_locator, symbol, severity, reason,
              detail, raw_excerpt)
             VALUES ('run', 'src', 'f', 'loc:1', 'BBCA', 'warning', 'invalid_timestamp', 'd', 'r');",
        )
        .unwrap();
    // Seed 1 row in each of the 2 derived daily bar tables added by migration 0014.
    let first_in_id: i64 = s
        .conn
        .query_row("SELECT MIN(observation_id) FROM intraday_bars", [], |r| {
            r.get(0)
        })
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO derived_daily_bars
             (listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              calendar_version, calendar_sha256,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES ('exness:EXNESS:EURUSD', '2026-12-14',
                     '2026-12-14T00:00:00.000000Z', '2026-12-15T00:00:00.000000Z', 'bid',
                     '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     'exness_calendar_v0.3', 'cal-sha-1',
                     '1.05', '1.1', '1.01', '1.08', '10', 'tick', '[]',
                     'FRESH', NULL, 1, 24, '[]', NULL, ?1,
                     '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z')",
            params![sha],
        )
        .unwrap();
    let first_derived_id: i64 = s
        .conn
        .query_row(
            "SELECT MIN(derived_bar_id) FROM derived_daily_bars",
            [],
            |r| r.get(0),
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO derived_daily_bar_inputs (derived_bar_id, input_observation_id)
             VALUES (?1, ?2)",
            params![first_derived_id, first_in_id],
        )
        .unwrap();
    // Seed one valid row in each of the 8 migration-0016 strategy tables, 6 migration-0017
    // execution-safety tables, 4 migration-0018 order-execution tables, and 2 migration-0019
    // API auth tables so UPDATE / DELETE / INSERT OR REPLACE are exercised against real rows
    // on all 44 append-only tables.
    let h64 = "1".repeat(64);
    let h64_b = "2".repeat(64);
    let h64_c = "3".repeat(64);
    s.conn
        .execute_batch(&format!(
            "INSERT INTO strategy_trials
             (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
             VALUES ('{h64}', 'ewmac-16-64', 'v1', '{{}}', '2026-12-29T00:00:00.000000Z');
             INSERT INTO jobs
             (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
              idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
              max_attempts, attempt_count, status)
             VALUES ('job-strat-ao', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]',
                     'idem-strat-ao', '{h64}', '{{}}', '2026-12-29T00:00:00.000000Z', 60, 1, 1, 'RUNNING');
             INSERT INTO job_attempts (job_id, attempt_number, started_at)
             VALUES ('job-strat-ao', 1, '2026-12-29T00:00:00.000000Z');
             INSERT INTO strategy_runs
             (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
              engine_version, instrument, data_origin, calendar_version, calendar_sha256,
              config_versions_json, range_start_utc, range_end_utc, warm_up_status,
              provenance_digest_sha256, started_at)
             VALUES ('srun-ao-1', '{h64}', 'job-strat-ao', 1, 'ewmac-16-64', 'v1', 'eng-1',
                     'EURUSD', 'synthetic_fixture', 'cal-v1', '{h64}', '{{}}', NULL,
                     '2025-01-24T00:00:00.000000Z', 'not_configured', '{h64}',
                     '2026-12-29T00:00:00.000000Z');
             INSERT INTO strategy_run_outcomes
             (run_id, status, reason, decisions_digest_sha256, new_decisions_count,
              new_account_decisions_count, counts_json, final_provenance_digest_sha256, recorded_at)
             VALUES ('srun-ao-1', 'succeeded', 'ok', '{h64}', 2, 1, '{{}}', '{h64}',
                     '2026-12-29T00:00:01.000000Z');
             INSERT INTO strategy_decisions
             (signal_id, first_run_id, decision_time, strategy_id, strategy_version, engine_version,
              instrument, calendar_version, calendar_sha256, config_versions_json, decision, reason,
              eligible_bar_count, forecast_value, forecast_status, forecast_reason,
              volatility_value, volatility_status, volatility_reason,
              atr_value, atr_status, atr_reason,
              take_profit_value, take_profit_status, take_profit_reason,
              direction_before, direction_after, direction, reversal_id, exit_kind,
              mid_signal, entry_limit_price, entry_zone_low, entry_zone_high, stop_loss,
              expiry_utc, timeout_utc, prior_signal_exit_status, data_origin, event_status,
              warm_up_status, signal_quote_json, candidate_json, payload_json,
              payload_hash_sha256, recorded_at)
             VALUES
             ('sig-ao-1', 'srun-ao-1', '2025-01-02T00:00:00.000000Z', 'ewmac-16-64', 'v1', 'eng-1',
              'EURUSD', 'cal-v1', '{h64}', '{{}}', 'SIGNAL_CANDIDATE', NULL, 300,
              '1.5', 'known', NULL, '0.01', 'known', NULL, '0.02', 'known', NULL,
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              'SHORT', 'LONG', 'LONG', 'rev-1', 'signal_reversal',
              '1.1', '1.105', '1.095', '1.105', '1.06',
              '2025-01-03T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'not_applicable',
              'synthetic_fixture', 'WARNING', 'not_configured', NULL, '{{}}', '{{}}',
              '{h64}', '2026-12-29T00:00:01.000000Z'),
             ('sig-ao-2', 'srun-ao-1', '2025-01-06T00:00:00.000000Z', 'ewmac-16-64', 'v1', 'eng-1',
              'EURUSD', 'cal-v1', '{h64}', '{{}}', 'SIGNAL_CANDIDATE', NULL, 302,
              '-1.5', 'known', NULL, '0.01', 'known', NULL, '0.02', 'known', NULL,
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              'LONG', 'SHORT', 'SHORT', 'rev-2', 'signal_reversal',
              '1.08', '1.075', '1.075', '1.085', '1.12',
              '2025-01-07T00:00:00.000000Z', '2025-12-23T00:00:00.000000Z', 'created',
              'synthetic_fixture', 'WARNING', 'not_configured', NULL, '{{}}', '{{}}',
              '{h64_b}', '2026-12-29T00:00:01.000000Z');
             INSERT INTO strategy_account_decisions
             (signal_id, account_id, trial_hash_sha256, first_run_id, reversal_id,
              account_currency, account_eval_time, requires_closed_signal_id, data_origin,
              event_decision, risk_decision, cost_accepted,
              spread_cost, spread_cost_status, spread_cost_reason,
              slippage_cost, slippage_cost_status, slippage_cost_reason,
              commission_cost, commission_cost_status, commission_cost_reason,
              swap_cost, swap_cost_status, swap_cost_reason,
              total_cost, total_cost_status, total_cost_reason,
              cost_atr_ratio, cost_atr_ratio_status, cost_atr_ratio_reason,
              lot_size, lot_size_status, lot_size_reason,
              margin_required, margin_required_status, margin_required_reason,
              planned_risk, planned_risk_status, planned_risk_reason,
              stressed_risk, stressed_risk_status, stressed_risk_reason,
              portfolio_risk, portfolio_risk_status, portfolio_risk_reason,
              net_tp, net_tp_status, net_tp_reason,
              net_rr, net_rr_status, net_rr_reason,
              reason_codes_json, reasons_json, payload_json, payload_hash_sha256, recorded_at)
             VALUES
             ('sig-ao-1', 'acct-1', '{h64}', 'srun-ao-1', 'rev-1', 'USD',
              '2025-01-02T00:00:00.000000Z', NULL, 'synthetic_fixture', 'WARNING', 'ALLOW', 1,
              '0.0001', 'known', NULL, '0.0001', 'known', NULL, '0', 'known', NULL,
              '0', 'known', NULL, '0.0002', 'known', NULL, '0.01', 'known', NULL,
              '0.5', 'known', NULL, '500', 'known', NULL, '100', 'known', NULL,
              '120', 'known', NULL, NULL, 'not_applicable', 'no_portfolio',
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              '[]', '[]', '{{}}', '{h64}', '2026-12-29T00:00:01.000000Z');
             INSERT INTO strategy_exit_events
             (signal_id, event_seq, event_id, first_run_id, contract_version, issued_at,
              valid_until, reason, event_json, payload_hash_sha256, received_at)
             VALUES
             ('sig-ao-1', 1, 'evt-ao-1', 'srun-ao-1', 'exit-event-v1',
              '2025-01-06T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'reversal',
              '{{}}', '{h64}', '2025-01-06T00:00:00.000000Z');
             INSERT INTO strategy_exit_event_journal
             (run_id, signal_id, event_id, event_seq, contract_version, event_json,
              payload_hash_sha256, disposition, rejection_reason, rejection_expected,
              rejection_actual, detail, received_at)
             VALUES
             ('srun-ao-1', 'sig-ao-1', 'evt-ao-1', 1, 'exit-event-v1', '{{}}', '{h64}',
              'applied', NULL, NULL, NULL, 'exit event applied', '2025-01-06T00:00:00.000000Z');
             INSERT INTO strategy_exit_event_failures
             (prior_signal_id, new_signal_id, first_run_id, reason, prior_timeout_utc,
              remaining_seconds_at_issue, issued_at, payload_json, payload_hash_sha256, recorded_at)
             VALUES
             ('sig-ao-1', 'sig-ao-2', 'srun-ao-1', 'failed_timeout_within_24h',
              '2025-01-06T12:00:00.000000Z', 43200, '2025-01-06T00:00:00.000000Z',
              '{{}}', '{h64_c}', '2026-12-29T00:00:01.000000Z');
             INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('global', 'global', 'inactive', 'manual', 'seed', 'seed row', 'test',
                     '2026-12-29T00:00:01.000000Z');
             INSERT INTO authorization_tokens
             (token_id, request_hash_sha256, account_id, symbol, direction, max_volume,
              worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256,
              actor, issued_at, expires_at, issued_after_ks_event_seq)
             VALUES ('tok-ao-1', '{h64}', 'acc-ao', 'EURUSD', 'long', '0.1', '1.1', '1.0',
                     'MANUAL', '{h64_b}', '{h64_c}', 'test',
                     '2026-12-29T00:00:00.000000Z', '2026-12-29T00:01:00.000000Z', 0);
             INSERT INTO authorization_token_consumptions
             (token_id, consumption_id, request_hash_sha256, account_id, symbol, direction,
              requested_volume, requested_price, requested_stop_loss,
              verdict_hash_sha256, warnings_hash_sha256, actor, consumed_at)
             VALUES ('tok-ao-1', 'cons-ao-1', '{h64}', 'acc-ao', 'EURUSD', 'long', '0.1',
                     '1.1', '1.0', '{h64_b}', '{h64_c}', 'test', '2026-12-29T00:00:10.000000Z');
             INSERT INTO authorization_token_events
             (token_id, account_id, event_kind, origin_attempted, reason_code, reason_detail,
              kill_switch_event_seq, actor, recorded_at)
             VALUES ('tok-ao-1', 'acc-ao', 'ISSUED', 'MANUAL', 'token_issued', 'seed row',
                     NULL, 'test', '2026-12-29T00:00:00.000000Z');
             INSERT INTO order_requests
             (order_id, request_hash_sha256, account_id, symbol, direction, requested_volume,
              worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256,
              actor, created_at)
             VALUES ('ord-ao-1', '{h64}', 'acc-ao', 'EURUSD', 'long', '0.1', '1.1', '1.0',
                     'MANUAL', '{h64_b}', '{h64_c}', 'test', '2026-12-29T00:00:00.000000Z');
             INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id, reason_code, reason_detail,
              actor, recorded_at)
             VALUES ('ord-ao-1', NULL, 'PROPOSED', 'CREATED', NULL, 'order_created', 'seed row',
                     'test', '2026-12-29T00:00:00.000000Z');
             INSERT INTO order_submissions
             (order_id, account_id, token_id, idempotency_key, submitted_at)
             VALUES ('ord-ao-1', 'acc-ao', 'tok-ao-1', 'aiges-ord-seed-0001',
                     '2026-12-29T00:00:11.000000Z');
             INSERT INTO order_broker_updates
             (order_id, update_kind, operation_id, client_request_id, broker_position_id,
              broker_order_id, protection_status, alarm_code, detail, recorded_at)
             VALUES ('ord-ao-1', 'OPERATION_ACCEPTED', 'op-ao-1', 'req-ao-1', 'pos-ao-1',
                     'bro-ao-1', 'PROTECTED', NULL, 'seed row', '2026-12-29T00:00:12.000000Z');
             INSERT INTO position_close_requests
             (close_id, account_id, broker_position_id, requested_volume, baseline_position_volume,
              idempotency_key, actor, created_at)
             VALUES ('cls-ao-1', 'acc-ao', 'pos-ao-1', NULL, '1.00', 'aiges-cls-seed-0001',
                     'test', '2026-12-29T00:00:13.000000Z');
             INSERT INTO position_close_events
             (close_id, from_state, to_state, event_kind, operation_id, reason_code,
              reason_detail, actor, recorded_at)
             VALUES ('cls-ao-1', NULL, 'SUBMITTED', 'CREATED', NULL, 'close_submitted',
                     'seed row', 'test', '2026-12-29T00:00:13.000000Z');
             INSERT INTO api_device_events
             (device_id, event_kind, label, token_hash_sha256, actor, recorded_at)
             VALUES ('dev-ao-1', 'ADDED', 'seed device', '{h64}', 'test',
                     '2026-12-29T00:00:00.000000Z');
             INSERT INTO api_command_events
             (recorded_at, device_id, command, result, reason)
             VALUES ('2026-12-29T00:00:00.000000Z', 'dev-ao-1', 'POST /v1/session',
                     'rejected', 'seed row');
             INSERT INTO engine_runs
             (run_id, pid, actor, started_at)
             VALUES ('run-ao-1', 100, 'test', '2026-12-29T00:00:14.000000Z');
             INSERT INTO entry_activation_events
             (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
             VALUES ('acc-ao', 'run-ao-1', 'ACTIVATED', 'MANUAL', 'entry_activated', 'seed', 'test',
                     '2026-12-29T00:00:15.000000Z');
             INSERT INTO reconciliation_runs
             (reconcile_id, account_id, engine_run_id, status, drawdown_limits_configured,
              findings_count, broker_positions_count, summary, observed_at, recorded_at)
             VALUES ('rec-ao-1', 'acc-ao', 'run-ao-1', 'CLEAN', 1, 0, 0, 'seed',
                     '2026-12-29T00:00:16.000000Z', '2026-12-29T00:00:16.000000Z');
             INSERT INTO reconciliation_findings
             (reconcile_id, account_id, finding_kind, broker_position_id, order_id, severity,
              detail, recorded_at)
             VALUES ('rec-ao-1', 'acc-ao', 'UNKNOWN_BROKER_POSITION', 'pos-ao-x', NULL, 'MISMATCH',
                     'seed', '2026-12-29T00:00:17.000000Z');
             INSERT INTO position_reconciliation_events
             (account_id, broker_position_id, event_kind, direction, volume, stop_loss,
              reconcile_id, origin, reason_code, reason_detail, actor, recorded_at)
             VALUES ('acc-ao', 'pos-ao-x', 'ACK_EXTERNAL', 'long', '0.1', NULL, 'rec-ao-1',
                     'MANUAL', 'position_ack_external', 'seed', 'test', '2026-12-29T00:00:18.000000Z');
             INSERT INTO equity_observations
             (account_id, reconcile_id, equity, balance, used_margin, observed_at,
              trading_day, trading_week, recorded_at)
             VALUES ('acc-ao', 'rec-ao-1', '10000', '10000', '0', '2026-12-29T00:00:19.000000Z',
                     '2026-12-29', '2026-12-28', '2026-12-29T00:00:19.000000Z');
             INSERT INTO dispatch_leases
             (dispatch_kind, dispatch_id, account_id, owner_pid, engine_run_id, has_os_lock,
              max_duration_secs, started_at, expires_at)
             VALUES ('ORDER', 'ord-ao-1', 'acc-ao', 100, 'run-ao-1', 0, 300,
                     '2026-12-29T00:00:20.000000Z', '2026-12-29T00:05:20.000000Z');
             INSERT INTO drawdown_peak_resets
             (account_id, kill_switch_event_seq, baseline_obs_seq, baseline_equity,
              reason_detail, actor, recorded_at)
             VALUES ('acc-ao', (SELECT MAX(event_seq) FROM kill_switch_events),
                     (SELECT MAX(obs_seq) FROM equity_observations), '10000', 'seed', 'test',
                     '2026-12-29T00:00:21.000000Z');
             INSERT INTO position_stop_loss_changes
             (account_id, broker_position_id, client_request_key, sl_order_id,
              requested_stop_loss, previous_stop_loss, state, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES ('acc-ao', 'pos-ao-1', 'key-ao-1', 'sl-ao-1', '1.0980', '1.0970',
                     'REQUESTED', NULL, 'tighten_requested', 'seed row', 'test',
                     '2026-12-29T00:00:22.000000Z');
             INSERT INTO order_assessment_evidence
             (order_id, assessment_verdict_hash_sha256, assessment_warnings_hash_sha256,
              display_verdict_hash_sha256, display_warnings_hash_sha256, recorded_at)
             VALUES ('ord-ao-1', '{h64}', '{h64_b}', '{h64_c}', '{h64}', 
                     '2026-12-29T00:00:23.000000Z');"
        ))
        .unwrap();
    // Seed one row in each migration-0021 registry/profile table (with its listing FK parent)
    // so UPDATE / DELETE / INSERT OR REPLACE are exercised against real rows.
    s.conn
        .execute_batch(
            "INSERT OR IGNORE INTO venues (venue_id) VALUES ('EXNESS_OTC');
             INSERT OR IGNORE INTO providers (provider_id) VALUES ('exness');
             INSERT INTO canonical_instruments
             (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES ('EURUSD', 'forex', NULL, NULL, '[]');
             INSERT OR IGNORE INTO listings
             (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment,
              price_currency, settlement_currency, contract_type, valid_from, valid_to, name,
              isin, source_product)
             VALUES ('exness:EXNESS_OTC:EURUSD:SPOT', 'EURUSD', 'EXNESS_OTC', 'exness', 'EURUSD',
                     'SPOT', 'USD', 'USD', 'cfd', '2019-01-01', NULL, NULL, NULL, 'test');
             INSERT INTO listing_registry_versions
             (listing_id, canonical_instrument_id, market_class, venue_id, provider_id, symbol,
              contract_type, base_currency, quote_currency, price_currency, settlement_currency,
              profile_version, spec_sha256, source, origin_mode, observed_at, recorded_at,
              valid_from, valid_to, payload_json)
             VALUES ('exness:EXNESS_OTC:EURUSD:SPOT', 'EURUSD', 'forex', 'EXNESS_OTC', 'exness',
                     'EURUSD', 'cfd', 'EUR', 'USD', 'USD', 'USD',
                     'market-profile-exness-fx-v0.1', 'ab', 'test',
                     'retrospective_static_assumption', '2026-12-30T02:05:20Z',
                     '2026-12-30T02:06:00Z', '2019-01-01T00:00:00Z', NULL, '{}');
             INSERT INTO market_profile_versions
             (listing_id, profile_version, contract_size, lot_min, lot_step, lot_max,
              min_notional, point_digits, tick_tiers_json, session_timezone, calendar_venue_id,
              daily_price_limit_pct, origin_mode, observed_at, recorded_at, valid_from,
              valid_to, spec_sha256, payload_json)
             VALUES ('exness:EXNESS_OTC:EURUSD:SPOT', 'market-profile-exness-fx-v0.1',
                     '100000', '0.01', '0.01', '200', NULL, 5,
                     '[]',
                     'UTC', 'EXNESS_FX', NULL, 'retrospective_static_assumption',
                     '2026-12-30T02:05:20Z', '2026-12-30T02:06:00Z',
                     '2019-01-01T00:00:00Z', NULL, 'ab', '{}');",
        )
        .unwrap();
    let pragma = |s: &SqliteMarketStore| -> i64 {
        s.conn
            .query_row("PRAGMA recursive_triggers", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(pragma(&s), 1);
    assert_eq!(pragma(&SqliteMarketStore::open_in_memory().unwrap()), 1);
    let tables: Vec<String> = s
        .conn
        .prepare(
            "SELECT DISTINCT tbl_name FROM sqlite_master
             WHERE type = 'trigger' AND sql LIKE '%is append-only%' AND sql LIKE '%BEFORE DELETE%'
             ORDER BY 1",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        tables,
        vec![
            "api_command_events",
            "api_device_events",
            "authorization_token_consumptions",
            "authorization_token_events",
            "authorization_tokens",
            "corporate_action_events",
            "daily_bars",
            "derived_daily_bar_inputs",
            "derived_daily_bars",
            "dispatch_leases",
            "drawdown_peak_resets",
            "engine_runs",
            "entry_activation_events",
            "equity_observations",
            "evaluated_research_records",
            "exit_event_journal",
            "exit_events",
            "index_bars",
            "intraday_bars",
            "job_admission_audit",
            "job_reports",
            "kill_switch_events",
            "ledger_segment_refs",
            "listing_registry_versions",
            "market_profile_versions",
            "order_assessment_evidence",
            "order_broker_updates",
            "order_events",
            "order_requests",
            "order_submissions",
            "position_close_events",
            "position_close_requests",
            "position_reconciliation_events",
            "position_stop_loss_changes",
            "quarantine_records",
            "raw_artifacts",
            "raw_payload_pages",
            "raw_payloads",
            "reconciliation_findings",
            "reconciliation_runs",
            "research_decision_records",
            "saksi_decision_price_snapshots",
            "saksi_evidence_ledger",
            "saksi_fill_results",
            "saksi_fill_run_closures",
            "saksi_fill_run_signals",
            "saksi_fill_runs",
            "saksi_run_price_versions",
            "saksi_runs",
            "shared_team_reports",
            "strategy_account_decisions",
            "strategy_decisions",
            "strategy_exit_event_failures",
            "strategy_exit_event_journal",
            "strategy_exit_events",
            "strategy_run_outcomes",
            "strategy_runs",
            "strategy_trials",
            "team_lifecycle_events",
            "trading_state_events",
        ]
    );
    for table in tables {
        let column: String = s
            .conn
            .query_row(
                &format!("SELECT name FROM pragma_table_info('{table}') LIMIT 1"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        for sql in [
            format!("UPDATE {table} SET {column} = {column}"),
            format!("DELETE FROM {table}"),
            format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
        ] {
            let err = s.conn.execute(&sql, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{sql}: {err}");
        }
    }
}

// --- P0B-11 (B-07): migration 0010, transactional admission/idempotency, rollback ----------

fn active_research_team(id: &str, max_concurrent_jobs: u32) -> TeamRecord {
    TeamRecord {
        team_id: id.into(),
        role: TeamRole::ResearchTeam,
        market_class: MarketClass::Equity,
        allowed_venues: vec!["IDX".into()],
        allowed_instruments: vec!["*".into()],
        permissions: vec![TeamPermission::RunResearch, TeamPermission::EvaluateSaksi],
        lifecycle: TeamLifecycle::Active,
        rules_version: "r".into(),
        max_concurrent_jobs,
        last_heartbeat_at: None,
        registered_at: sec(0),
        updated_at: sec(0),
    }
}

fn research_job_for(key: &str, team: &str, payload: serde_json::Value) -> NewJob {
    NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope {
            market: "idx_equity".into(),
            instruments: vec!["*".into()],
            team: team.into(),
            role: "research-baseline".into(),
            priority: 0,
            priority_reason: "test".into(),
            requester: "u".into(),
        },
        input_refs: vec!["data:v1".into()],
        idempotency_key: key.into(),
        payload,
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 60,
        max_attempts: 1,
    }
}

#[test]
fn migration_0010_preserves_0009_jobs_with_null_team_id() {
    let dir = TempDir::new("mig-0010");
    {
        let mut conn = Connection::open(dir.db()).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();
        migrations::migrate(&mut conn, &migrations::MIGRATIONS[..9]).unwrap();
        conn.execute_batch(
            "INSERT INTO jobs (job_id, job_type, contract_version, scope_json, priority,
                input_refs_json, idempotency_key, payload_hash_sha256, payload_json, created_at,
                timeout_seconds, max_attempts, status)
             VALUES
                ('job-old-1','run_research_baseline','job-contract-v1',
                 '{\"market\":\"idx_equity\",\"instruments\":[],\"team\":\"research\",\"role\":\"r\",\"priority\":0,\"priority_reason\":\"p\",\"requester\":\"u\"}',
                 0,'[\"in:1\"]','old-k1','h1','{}','2026-12-20T00:00:00.000000Z',60,1,'QUEUED'),
                ('job-old-2','ingest_bei','job-contract-v1',
                 '{\"market\":\"idx_equity\",\"instruments\":[],\"team\":\"research\",\"role\":\"r\",\"priority\":0,\"priority_reason\":\"p\",\"requester\":\"u\"}',
                 0,'[]','old-k2','h2','{}','2026-12-20T00:00:01.000000Z',60,1,'SUCCEEDED');",
        )
        .unwrap();
    }
    let store = SqliteMarketStore::open(&dir.db()).unwrap();
    let jobs = store.list_jobs().unwrap();
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().all(|j| j.team_id.is_none()));
    let fk_errors: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk_errors, 0);
    let integrity_errors: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_integrity_check WHERE integrity_check <> 'ok'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(integrity_errors, 0);
    let has_idx: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_jobs_team_status'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(has_idx, 1);
}

/// Catches M2: active job count must be read inside the IMMEDIATE transaction.
#[test]
fn admission_counts_active_jobs_inside_immediate_transaction() {
    let dir = TempDir::new("m2-active-count");
    let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
    store
        .register_team(&active_research_team("t-cap", 1), "op", "init")
        .unwrap();
    let other_job = research_job_for("other-k", "t-cap", json!({"date": "2021-02-05"}));
    let other_id = job_id_for_idempotency_key(&other_job.idempotency_key).unwrap();
    let other_hash = other_job.payload_hash_v2().unwrap();
    let other_scope = serde_json::to_string(&other_job.scope).unwrap();
    let other_payload = other_job.payload().canonical_json().unwrap();
    let insert_sql = format!(
        "INSERT INTO jobs (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
            idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
            max_attempts, status, team_id)
         VALUES ('{}','run_research_baseline','job-contract-v2','{}',0,'[\"data:v1\"]',
            'other-k','{}','{}','2026-12-20T00:00:00.000000Z',60,1,'QUEUED','t-cap');",
        other_id.as_str(),
        other_scope.replace('\'', "''"),
        other_hash,
        other_payload.replace('\'', "''"),
    );

    let incoming = research_job_for("my-k", "t-cap", json!({"date": "2021-02-05"}));
    let outcome = while_other_writer_commits(&dir.db(), &insert_sql, || {
        store
            .submit_research_job(
                &incoming,
                "t-cap",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                sec(1),
            )
            .unwrap()
    });
    assert!(
        matches!(
            outcome,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ),
        "expected concurrency rejection when another writer committed a queued job, got {outcome:?}"
    );
    assert_eq!(store.list_jobs().unwrap().len(), 1);
}

/// Catches M10: idempotency key check must happen inside the IMMEDIATE transaction for both
/// `submit_job` and `submit_research_job` (same content -> return existing; diff content -> conflict).
#[test]
fn idempotency_check_runs_inside_immediate_transaction_for_both_submit_paths() {
    let dir = TempDir::new("m10-idempotency");
    let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
    store
        .register_team(&active_research_team("t-m10", 4), "op", "init")
        .unwrap();

    let make_insert = |j: &NewJob, team_id: Option<&str>| {
        let id = job_id_for_idempotency_key(&j.idempotency_key).unwrap();
        let hash = j.payload_hash_v2().unwrap();
        let scope = serde_json::to_string(&j.scope).unwrap();
        let refs = serde_json::to_string(&j.input_refs).unwrap();
        let payload = j.payload().canonical_json().unwrap();
        let tid = match team_id {
            Some(t) => format!("'{t}'"),
            None => "NULL".to_string(),
        };
        format!(
            "INSERT INTO jobs (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                max_attempts, status, team_id)
             VALUES ('{}','{}','job-contract-v2','{}',0,'{}','{}','{}','{}',
                '2026-12-20T00:00:00.000000Z',60,1,'QUEUED',{tid});",
            id.as_str(),
            j.job_type.as_str(),
            scope.replace('\'', "''"),
            refs.replace('\'', "''"),
            j.idempotency_key,
            hash,
            payload.replace('\'', "''"),
        )
    };

    // 1. submit_job: same key + same content committed concurrently -> returns existing (`created=false`).
    let non_res_same = job("m10-nonres-same", 1);
    let sql = make_insert(&non_res_same, None);
    let res = while_other_writer_commits(&dir.db(), &sql, || {
        store.submit_job(&non_res_same, sec(1)).unwrap()
    });
    assert!(!res.created);

    // 2. submit_job: same key + different content committed concurrently -> IdempotencyConflict.
    let non_res_a = job("m10-nonres-diff", 1);
    let mut non_res_b = non_res_a.clone();
    non_res_b.input_refs = vec!["data:v2".into()];
    let sql = make_insert(&non_res_a, None);
    let err = while_other_writer_commits(&dir.db(), &sql, || {
        store.submit_job(&non_res_b, sec(2)).unwrap_err()
    });
    assert!(
        matches!(err, DomainError::IdempotencyConflict { .. }),
        "expected IdempotencyConflict, got {err:?}"
    );

    // 3. submit_research_job: same key + same content -> returns existing without extra audit row.
    let res_same = research_job_for("m10-res-same", "t-m10", json!({"date": "2021-02-05"}));
    let sql = make_insert(&res_same, Some("t-m10"));
    let out = while_other_writer_commits(&dir.db(), &sql, || {
        store
            .submit_research_job(
                &res_same,
                "t-m10",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                sec(3),
            )
            .unwrap()
    });
    assert!(matches!(
        out,
        ResearchJobSubmitOutcome::Admitted(sub) if !sub.created
    ));
    assert_eq!(store.load_job_admission_audit("t-m10").unwrap().len(), 0);

    // 4. submit_research_job: same key + different content -> IdempotencyConflict + 1 audit row.
    let res_a = research_job_for("m10-res-diff", "t-m10", json!({"date": "2021-02-05"}));
    let res_b = research_job_for("m10-res-diff", "t-m10", json!({"date": "2021-02-08"}));
    let sql = make_insert(&res_a, Some("t-m10"));
    let err = while_other_writer_commits(&dir.db(), &sql, || {
        store
            .submit_research_job(
                &res_b,
                "t-m10",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                sec(4),
            )
            .unwrap_err()
    });
    assert!(
        matches!(err, DomainError::IdempotencyConflict { .. }),
        "expected IdempotencyConflict, got {err:?}"
    );
    let audits = store.load_job_admission_audit("t-m10").unwrap();
    assert_eq!(audits.len(), 1);
    assert!(matches!(
        &audits[0].decision,
        JobAdmissionDecision::Rejected { reason_code, .. }
            if reason_code == ADMISSION_REJECT_IDEMPOTENCY_CONFLICT
    ));
}

/// Catches M11 & M14: mid-transaction audit/job insert failures leave no partial job or orphan
/// `admitted` audit row; unknown `contract_version` fails with non-conflict error.
#[test]
fn mid_transaction_failures_roll_back_cleanly_and_unknown_version_is_rejected() {
    let mut store = SqliteMarketStore::open_in_memory().unwrap();
    store
        .register_team(&active_research_team("t-atom", 3), "op", "init")
        .unwrap();

    // 1. Insert into job_admission_audit fails -> error, 0 jobs, 0 audit rows.
    store
        .conn
        .execute_batch(
            "CREATE TRIGGER fail_audit BEFORE INSERT ON job_admission_audit
             BEGIN SELECT RAISE(ABORT, 'audit write failed'); END;",
        )
        .unwrap();
    let j1 = research_job_for("atom-audit-fail", "t-atom", json!({"date": "2021-02-05"}));
    let err = store
        .submit_research_job(
            &j1,
            "t-atom",
            MarketClass::Equity,
            "IDX",
            InvocationMode::DirectUser,
            sec(1),
        )
        .unwrap_err();
    assert!(err.to_string().contains("audit write failed"), "{err}");
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    assert_eq!(store.load_job_admission_audit("t-atom").unwrap().len(), 0);
    store.conn.execute_batch("DROP TRIGGER fail_audit").unwrap();

    // 2. Insert into jobs fails after audit insert -> rollback leaves 0 jobs AND 0 `admitted` audit rows (catches M11).
    store
        .conn
        .execute_batch(
            "CREATE TRIGGER fail_jobs BEFORE INSERT ON jobs
             BEGIN SELECT RAISE(ABORT, 'jobs write failed'); END;",
        )
        .unwrap();
    let j2 = research_job_for("atom-job-fail", "t-atom", json!({"date": "2021-02-05"}));
    let err = store
        .submit_research_job(
            &j2,
            "t-atom",
            MarketClass::Equity,
            "IDX",
            InvocationMode::DirectUser,
            sec(2),
        )
        .unwrap_err();
    assert!(err.to_string().contains("jobs write failed"), "{err}");
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    assert_eq!(
        store.load_job_admission_audit("t-atom").unwrap().len(),
        0,
        "admitted audit row must roll back when job insert fails"
    );
    store.conn.execute_batch("DROP TRIGGER fail_jobs").unwrap();

    // 3. Unknown contract_version with matching v2 hash -> error OTHER than IdempotencyConflict,
    // existing row unchanged, no extra audit row (catches M14).
    let j3 = research_job_for("atom-unknown-ver", "t-atom", json!({"date": "2021-02-05"}));
    let created = match store
        .submit_research_job(
            &j3,
            "t-atom",
            MarketClass::Equity,
            "IDX",
            InvocationMode::DirectUser,
            sec(3),
        )
        .unwrap()
    {
        ResearchJobSubmitOutcome::Admitted(sub) => sub.job,
        other => panic!("expected admitted, got {other:?}"),
    };
    store
        .conn
        .execute(
            "UPDATE jobs SET contract_version = 'job-contract-v99' WHERE job_id = ?1",
            params![created.job_id.as_str()],
        )
        .unwrap();
    let err = store
        .submit_research_job(
            &j3,
            "t-atom",
            MarketClass::Equity,
            "IDX",
            InvocationMode::DirectUser,
            sec(4),
        )
        .unwrap_err();
    assert!(
        !matches!(err, DomainError::IdempotencyConflict { .. }),
        "unknown contract_version must not be IdempotencyConflict, got {err:?}"
    );
    assert!(err.to_string().contains("job-contract-v99"), "{err}");
    assert_eq!(store.list_jobs().unwrap().len(), 1);
    assert_eq!(store.load_job_admission_audit("t-atom").unwrap().len(), 1);
}

/// P0A-11-A3(c): when the raw payload page cannot be recorded, nothing of the page stays.
#[test]
fn raw_page_failure_rolls_back_bars_and_checkpoint() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let now = t("2026-12-20T00:00:00Z");
    let sha = crate::sha256_hex_bytes(b"{}");
    let payload = crate::RawPayloadRecord {
        provider: "exness".into(),
        payload_sha256: sha.clone(),
        uncompressed_bytes: 2,
        compressed_bytes: 22,
        relative_path: format!("raw/exness/{}/{sha}.gz", &sha[..2]),
        created_at: now,
    };
    let raw_page = crate::RawPayloadPageRecord {
        job_id: JobId::new("job-1").unwrap(),
        page_seq: 1,
        provider: "exness".into(),
        source_kind: "rest_candles".into(),
        instrument: "EURUSD".into(),
        timeframe: "H1".into(),
        origin_class: DataOriginClass::ReconstructedHistorical,
        // Does not match the payload, so recording it is refused.
        payload_sha256: crate::sha256_hex_bytes(b"other"),
        locator_masked: "x".into(),
        received_at: now,
        pipeline_version: "pv".into(),
        request_context_json: "{}".into(),
    };
    let checkpoint = BackfillCheckpoint {
        job_id: JobId::new("job-1").unwrap(),
        provider: "exness".into(),
        instrument: "EURUSD".into(),
        timeframe: "H1".into(),
        next_cursor_utc: now,
        last_bar_utc: None,
        pages_fetched: 1,
        requests_made: 1,
        rate_limit_429_count: 0,
        bars_inserted: 1,
        quarantine_count: 0,
        weekday_gap_count: 0,
        weekend_gap_count: 0,
        updated_at: now,
    };
    let bar = intraday(dec!(1.06), DataQuality::Fresh, "2026-12-20T00:00:00Z");
    let mut persist = |raw: &crate::RawPayloadPageRecord| {
        s.persist_intraday_page_with_raw(
            "run",
            "pv",
            DataOriginClass::ReconstructedHistorical,
            now,
            &artifact("run"),
            &registration(),
            "H1",
            std::slice::from_ref(&bar),
            &[],
            Some(&checkpoint),
            Some((&payload, raw)),
        )
    };
    let err = persist(&raw_page).unwrap_err().to_string();
    assert!(err.contains("raw payload metadata mismatch"), "{err}");
    for table in [
        "ingestion_runs",
        "raw_artifacts",
        "intraday_bars",
        "backfill_checkpoints",
        "raw_payloads",
    ] {
        let rows: i64 = s
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "{table} must be rolled back");
    }
}

// --- P0B-12: STORAGE-14 (concurrent first open), STORAGE-23 (version gaps),
// --- STORAGE-25 (clock moved backwards & sub-microsecond ordering), STORAGE-29 (daily bar as-of)

/// AUD-P0-STORAGE-14 (p17): two threads opening a brand-new SQLite database at the same
/// instant must both succeed across 15 rounds, never seeing "table already exists",
/// "database is locked", or a false "versionless legacy schema" error.
/// Also proves deterministically that:
/// - version/legacy checks run inside `BEGIN IMMEDIATE` (catches M1), and
/// - each migration step re-reads the current version inside its own `BEGIN IMMEDIATE` (catches M2).
#[test]
fn p17_concurrent_first_open_must_succeed() {
    let expected = crate::migrations::MIGRATIONS.len() as i64;
    let mut errs = Vec::new();

    // 1. 15 rounds: 2 threads racing on a brand-new DB (covers WAL switch + init + migrations).
    for i in 0..15 {
        let dir = TempDir::new(&format!("p17-thr-{i}"));
        let db = dir.db();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (db, barrier) = (db.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    SqliteMarketStore::open(&db)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
            })
            .collect();
        for h in handles {
            if let Err(e) = h.join().unwrap() {
                errs.push(format!("round {i}: {e}"));
            }
        }
        let store = SqliteMarketStore::open(&db).unwrap();
        let n: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, expected, "round {i} migration count mismatch");
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert!(mode.eq_ignore_ascii_case("wal"), "round {i} mode={mode}");
    }
    assert!(
        errs.is_empty(),
        "concurrent thread first-open failed ({} errors): {errs:#?}",
        errs.len()
    );

    // 2. 15 rounds: 4 threads racing to upgrade a WAL database from version 1 to latest.
    // Because WAL mode is already set, threads enter `migrate()` simultaneously and interleave
    // across migration transactions; skipping the per-migration version re-read (M2) fails here.
    let mut upgrade_errs = Vec::new();
    for i in 0..15 {
        let dir = TempDir::new(&format!("p17-upg-{i}"));
        let db = dir.db();
        {
            let mut conn = Connection::open(&db).unwrap();
            let _: String = conn
                .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
                .unwrap();
            conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
            crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..1]).unwrap();
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (db, barrier) = (db.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    SqliteMarketStore::open(&db)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
            })
            .collect();
        for h in handles {
            if let Err(e) = h.join().unwrap() {
                upgrade_errs.push(format!("upgrade round {i}: {e}"));
            }
        }
        let store = SqliteMarketStore::open(&db).unwrap();
        let n: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, expected, "upgrade round {i} migration count mismatch");
    }
    assert!(
        upgrade_errs.is_empty(),
        "concurrent WAL upgrade failed ({} errors): {upgrade_errs:#?}",
        upgrade_errs.len()
    );

    // 3. Deterministic M1 check (migrations.rs): while another writer holds BEGIN IMMEDIATE on a
    // WAL DB at the latest version and inserts version 99, `migrations::migrate` must wait on
    // IMMEDIATE before reading versions and therefore reject version 99 (an unlocked SELECT in WAL
    // mode would read the pre-commit snapshot and return Ok).
    {
        let dir = TempDir::new("p17-m1-newer");
        let db = dir.db();
        drop(SqliteMarketStore::open(&db).unwrap());
        let mut conn = Connection::open(&db).unwrap();
        conn.busy_timeout(Duration::from_millis(5_000)).unwrap();
        let res = while_other_writer_commits(
            &db,
            "INSERT INTO schema_migrations (version, name, checksum)
             VALUES (99, 'future_concurrent', 'deadbeef');",
            || crate::migrations::migrate(&mut conn, crate::migrations::MIGRATIONS),
        );
        assert_eq!(
            res.unwrap_err(),
            crate::migrations::MigrationError::NewerSchemaVersion {
                db_version: 99,
                binary_max: crate::migrations::MIGRATIONS.len() as u32,
            },
            "migrate() must wait for IMMEDIATE lock and see concurrent version 99"
        );
    }

    // 4. Deterministic M1 check (lib.rs): while another writer holds BEGIN IMMEDIATE on a fresh
    // database and creates a versionless legacy table, `open` must wait on IMMEDIATE before
    // checking legacy status and reject it with the pre-WAL legacy error WITHOUT switching the
    // database to WAL.
    {
        let dir = TempDir::new("p17-m1-legacy");
        let db = dir.db();
        drop(Connection::open(&db).unwrap());
        let res = while_other_writer_commits(
            &db,
            "CREATE TABLE legacy_concurrent (id INTEGER PRIMARY KEY);",
            || SqliteMarketStore::open(&db),
        );
        let err = res
            .err()
            .expect("open must wait for IMMEDIATE lock and reject concurrent legacy table")
            .to_string();
        assert!(
            err.contains("legacy REAL decimal schema"),
            "expected pre-WAL legacy rejection after lock wait, got: {err}"
        );
        assert!(
            !dir.0.join("aiges.sqlite-wal").exists(),
            "refused legacy DB must not have been switched to WAL"
        );
        let check_conn = Connection::open(&db).unwrap();
        let mode: String = check_conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete", "legacy DB journal_mode must stay delete");
    }

    // 5. Deterministic M2 check (per-migration version re-read): 4 threads with yield-based
    // busy handlers (avoiding SQLite's 100 ms default backoff) race to apply a multi-step
    // migration list from version 1 to 8 on a WAL DB. Threads interleave across migration
    // transactions; without per-migration version re-read (M2), a loser re-runs an already
    // committed step and fails with "table tN already exists".
    {
        let list = [
            crate::migrations::Migration {
                version: 1,
                name: "m1",
                sql: "CREATE TABLE t1 (id INTEGER PRIMARY KEY);",
            },
            crate::migrations::Migration {
                version: 2,
                name: "m2",
                sql: "CREATE TABLE t2 (id INTEGER PRIMARY KEY); INSERT INTO t2 VALUES (2);",
            },
            crate::migrations::Migration {
                version: 3,
                name: "m3",
                sql: "CREATE TABLE t3 (id INTEGER PRIMARY KEY); INSERT INTO t3 VALUES (3);",
            },
            crate::migrations::Migration {
                version: 4,
                name: "m4",
                sql: "CREATE TABLE t4 (id INTEGER PRIMARY KEY); INSERT INTO t4 VALUES (4);",
            },
            crate::migrations::Migration {
                version: 5,
                name: "m5",
                sql: "CREATE TABLE t5 (id INTEGER PRIMARY KEY); INSERT INTO t5 VALUES (5);",
            },
            crate::migrations::Migration {
                version: 6,
                name: "m6",
                sql: "CREATE TABLE t6 (id INTEGER PRIMARY KEY); INSERT INTO t6 VALUES (6);",
            },
            crate::migrations::Migration {
                version: 7,
                name: "m7",
                sql: "CREATE TABLE t7 (id INTEGER PRIMARY KEY); INSERT INTO t7 VALUES (7);",
            },
            crate::migrations::Migration {
                version: 8,
                name: "m8",
                sql: "CREATE TABLE t8 (id INTEGER PRIMARY KEY); INSERT INTO t8 VALUES (8);",
            },
        ];

        for round in 0..10 {
            let dir = TempDir::new(&format!("p17-m2-{round}"));
            let db = dir.db();
            {
                let mut conn = Connection::open(&db).unwrap();
                let _: String = conn
                    .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
                    .unwrap();
                crate::migrations::migrate(&mut conn, &list[..1]).unwrap();
            }
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
            let handles: Vec<_> = (0..4)
                .map(|_| {
                    let (db, barrier) = (db.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        let mut conn = Connection::open(&db).unwrap();
                        // Give up by time, not by number of tries: on a slow disk 50,000 yields can
                        // pass before another thread commits.
                        conn.busy_handler(Some(|tries| {
                            thread_local! {
                                static SINCE: std::cell::Cell<Option<std::time::Instant>> =
                                    const { std::cell::Cell::new(None) };
                            }
                            if tries == 0 {
                                SINCE.set(Some(std::time::Instant::now()));
                            }
                            std::thread::yield_now();
                            SINCE
                                .get()
                                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
                        }))
                        .unwrap();
                        barrier.wait();
                        crate::migrations::migrate(&mut conn, &list).map_err(|e| e.to_string())
                    })
                })
                .collect();
            let mut round_errs = Vec::new();
            for h in handles {
                if let Err(e) = h.join().unwrap() {
                    round_errs.push(e);
                }
            }
            assert!(
                round_errs.is_empty(),
                "round {round} concurrent multi-step migrate failed: {round_errs:?}"
            );
            let check = Connection::open(&db).unwrap();
            let count: i64 = check
                .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 8);
        }
    }
}

/// AUD-P0-STORAGE-14 (two-process PoC): two separate OS processes opening a brand-new SQLite
/// database at the exact same instant must both succeed across 15 rounds.
#[test]
fn p17_concurrent_two_process_first_open_succeeds_15_of_15() {
    if let Ok(db_str) = std::env::var("AIGES_P17_CHILD_DB") {
        let ready = std::env::var("AIGES_P17_CHILD_READY").unwrap();
        let go = std::env::var("AIGES_P17_CHILD_GO").unwrap();
        std::fs::write(&ready, b"ready").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !Path::new(&go).exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for parent go barrier"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let store = SqliteMarketStore::open(Path::new(&db_str))
            .unwrap_or_else(|e| panic!("child process open failed: {e}"));
        let n: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, crate::migrations::MIGRATIONS.len() as i64);
        return;
    }

    let exe = std::env::current_exe().unwrap();
    let expected = crate::migrations::MIGRATIONS.len() as i64;
    let mut errs = Vec::new();
    for i in 0..15 {
        let dir = TempDir::new(&format!("p17-proc-{i}"));
        let db = dir.db();
        let ready0 = dir.0.join("ready0");
        let ready1 = dir.0.join("ready1");
        let go = dir.0.join("go");

        let spawn = |ready: &Path| {
            std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "integrity_tests::p17_concurrent_two_process_first_open_succeeds_15_of_15",
                    "--nocapture",
                ])
                .env("AIGES_P17_CHILD_DB", &db)
                .env("AIGES_P17_CHILD_READY", ready)
                .env("AIGES_P17_CHILD_GO", &go)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        };
        let c0 = spawn(&ready0);
        let c1 = spawn(&ready1);

        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !(ready0.exists() && ready1.exists()) {
            assert!(
                std::time::Instant::now() < deadline,
                "round {i}: child processes did not reach ready barrier"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        std::fs::write(&go, b"go").unwrap();

        for (idx, child) in [c0, c1].into_iter().enumerate() {
            let out = child.wait_with_output().unwrap();
            if !out.status.success() {
                errs.push(format!(
                    "round {i} child {idx} exit={:?}: stdout={} stderr={}",
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr),
                ));
            }
        }

        let store = SqliteMarketStore::open(&db).unwrap();
        let n: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, expected, "round {i} migration count mismatch");
        let check: String = store
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(check, "ok", "round {i} integrity_check={check}");
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert!(mode.eq_ignore_ascii_case("wal"), "round {i} mode={mode}");
    }
    assert!(
        errs.is_empty(),
        "concurrent two-process first-open failed ({} failures):\n{}",
        errs.len(),
        errs.join("\n---\n")
    );
}

/// AUD-P0-STORAGE-32 (criterion 2): a new database whose schema is not complete yet may be
/// locked by the process preparing it. Another connection holding `BEGIN IMMEDIATE` for 7s
/// must not make `open` fail after 5s; it waits and then finishes the migrations.
#[test]
fn storage_32_open_waits_for_incomplete_new_database_held_by_other_connection() {
    let dir = TempDir::new("storage-32-wait");
    let db = dir.db();
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..1]).unwrap();
    }
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let holder_db = db.clone();
    let holder = std::thread::spawn(move || {
        let other = Connection::open(&holder_db).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        locked_tx.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(7));
        other.execute_batch("COMMIT").unwrap();
    });
    locked_rx.recv().unwrap();
    let started = std::time::Instant::now();
    let store = SqliteMarketStore::open(&db)
        .expect("open must wait for the other connection to finish preparing the database");
    let waited = started.elapsed();
    holder.join().unwrap();
    assert!(
        waited >= Duration::from_secs(6),
        "open did not wait for the 7s lock holder: {waited:?}"
    );
    let n: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, crate::migrations::MIGRATIONS.len() as i64);
}

/// AUD-P0-STORAGE-32 (criterion 3 + no-write probe): on an already-current database whose
/// writer holds the lock continuously, `open` still fails in about 5s (not 60s), and the
/// read-only schema probe does not switch an existing database to WAL.
#[test]
fn storage_32_current_database_locked_fails_in_five_seconds_without_touching_journal_mode() {
    let dir = TempDir::new("storage-32-current-locked");
    let db = dir.db();
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        crate::migrations::migrate(&mut conn, crate::migrations::MIGRATIONS).unwrap();
    }
    let holder = Connection::open(&db).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let started = std::time::Instant::now();
    let err = SqliteMarketStore::open(&db)
        .err()
        .expect("open on a continuously locked current database must fail")
        .to_string();
    let elapsed = started.elapsed();
    holder.execute_batch("ROLLBACK").unwrap();
    assert!(
        err.contains("locked") || err.contains("busy"),
        "expected lock error, got: {err}"
    );
    assert!(
        elapsed >= Duration::from_secs(4) && elapsed <= Duration::from_secs(8),
        "current-schema locked open must fail in 4..8s, took {elapsed:?}"
    );
    let check = Connection::open(&db).unwrap();
    let mode: String = check
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        mode, "delete",
        "schema probe must not change journal_mode of an existing database"
    );
}

/// AUD-P0-STORAGE-32 (criterion 4): after an open that took the 60s-wait path, the opened
/// connection's busy_timeout is restored to the normal 5s.
#[test]
fn storage_32_busy_timeout_restored_after_slow_open() {
    let dir = TempDir::new("storage-32-busy-timeout");
    let db = dir.db();
    drop(Connection::open(&db).unwrap());
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let holder_db = db.clone();
    let holder = std::thread::spawn(move || {
        let other = Connection::open(&holder_db).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        locked_tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        other.execute_batch("COMMIT").unwrap();
    });
    locked_rx.recv().unwrap();
    let store = SqliteMarketStore::open(&db).unwrap();
    holder.join().unwrap();
    let timeout: i64 = store
        .conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        timeout, 5000,
        "busy_timeout must return to 5000 ms after open"
    );
}

/// AUD-P0-STORAGE-32 (criterion 5): a versionless legacy database is still rejected and its
/// file remains byte-for-byte unchanged.
#[test]
fn storage_32_versionless_legacy_db_is_rejected_byte_for_byte_unchanged() {
    let dir = TempDir::new("storage-32-legacy-bytes");
    let db = dir.db();
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE legacy_prices (id INTEGER PRIMARY KEY, close REAL NOT NULL);
             INSERT INTO legacy_prices VALUES (1, 123.45);",
        )
        .unwrap();
    }
    let before = std::fs::read(&db).unwrap();
    let err = SqliteMarketStore::open(&db)
        .err()
        .expect("legacy database must be rejected")
        .to_string();
    assert!(err.contains("versionless legacy schema"), "{err}");
    let after = std::fs::read(&db).unwrap();
    assert_eq!(before, after, "legacy database file must not change");
    assert!(!dir.0.join("aiges.sqlite-wal").exists());
    assert!(!dir.0.join("aiges.sqlite-shm").exists());
}

/// AUD-P0-STORAGE-23 (p18): a database whose `schema_migrations` has missing version numbers
/// must be rejected on both `open` and `open_existing_read_only`, naming the missing version(s).
#[test]
fn p18_gap_in_applied_versions_must_be_refused() {
    // 1. Single missing middle version (version 3).
    {
        let dir = TempDir::new("p18-gap3");
        let db = dir.db();
        {
            let s = SqliteMarketStore::open(&db).unwrap();
            s.conn
                .execute("DELETE FROM schema_migrations WHERE version = 3", [])
                .unwrap();
        }
        let err = SqliteMarketStore::open(&db)
            .err()
            .expect("open must reject missing migration version 3")
            .to_string();
        assert!(
            err.contains("missing version(s) [3]"),
            "error must name missing version 3: {err}"
        );
        let ro_err = SqliteMarketStore::open_existing_read_only(&db)
            .err()
            .expect("read-only open must reject missing migration version 3")
            .to_string();
        assert!(
            ro_err.contains("missing version(s) [3]"),
            "read-only error must name missing version 3: {ro_err}"
        );
    }

    // 2. Multiple missing versions including version 1 (versions 1 and 4).
    {
        let dir = TempDir::new("p18-gap14");
        let db = dir.db();
        {
            let s = SqliteMarketStore::open(&db).unwrap();
            s.conn
                .execute("DELETE FROM schema_migrations WHERE version IN (1, 4)", [])
                .unwrap();
        }
        let err = SqliteMarketStore::open(&db)
            .err()
            .expect("open must reject missing migration versions 1 and 4")
            .to_string();
        assert!(
            // The full list: a bare '1' would also match "max version 11".
            err.contains("missing version(s) [1, 4]"),
            "error must name missing versions 1 and 4: {err}"
        );
    }

    // 3. Invalid non-positive version (version 0) is rejected cleanly.
    {
        let dir = TempDir::new("p18-ver0");
        let db = dir.db();
        {
            let s = SqliteMarketStore::open(&db).unwrap();
            s.conn
                .execute(
                    "INSERT INTO schema_migrations (version, name, checksum)
                     VALUES (0, 'bogus', '00')",
                    [],
                )
                .unwrap();
        }
        let err = SqliteMarketStore::open(&db)
            .err()
            .expect("open must reject non-positive migration version 0")
            .to_string();
        assert!(
            err.contains("non-positive") && err.contains('0'),
            "error must name invalid version 0: {err}"
        );
    }
}

/// Criterion #2 & #3:
/// - Opening a versionless legacy DB rejects it without creating `schema_migrations` or
///   changing its journal mode to WAL.
/// - A failing migration on a populated v8 database rolls back cleanly without losing rows,
///   and a subsequent open upgrades cleanly to the latest version.
#[test]
fn legacy_db_keeps_journal_mode_and_failed_migration_rolls_back_cleanly() {
    // 1. Versionless legacy DB keeps journal_mode != WAL and exact row intact.
    {
        let dir = TempDir::new("legacy-untouched");
        let db = dir.db();
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE legacy_prices (id INTEGER PRIMARY KEY, close REAL NOT NULL);
                 INSERT INTO legacy_prices VALUES (1, 123.45);",
            )
            .unwrap();
        }
        let err = SqliteMarketStore::open(&db)
            .err()
            .expect("legacy DB must be rejected")
            .to_string();
        assert!(err.contains("versionless legacy schema"), "{err}");
        assert!(
            !dir.0.join("aiges.sqlite-wal").exists(),
            "refused legacy DB must not create a WAL file"
        );
        let conn = Connection::open(&db).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete", "legacy DB journal_mode must stay untouched");
        let row_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM legacy_prices", [], |r| r.get(0))
            .unwrap();
        assert_eq!(row_count, 1);
    }

    // 2. Failing migration mid-upgrade rolls back completely; subsequent open upgrades cleanly.
    {
        let dir = TempDir::new("mig-fail-rollback");
        let db = dir.db();
        {
            let mut conn = Connection::open(&db).unwrap();
            conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
            crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..8]).unwrap();
            conn.execute_batch(
                "INSERT INTO venues (venue_id) VALUES ('IDX');
                 INSERT INTO providers (provider_id) VALUES ('bei');",
            )
            .unwrap();
            let mut bad_list = crate::migrations::MIGRATIONS[..8].to_vec();
            bad_list.push(crate::migrations::Migration {
                version: 9,
                name: "broken_step",
                sql: "CREATE TABLE half_applied (id INTEGER PRIMARY KEY);
                      INSERT INTO venues (venue_id) VALUES ('SHOULD_ROLL_BACK');
                      INSERT INTO non_existent_table VALUES (1);",
            });
            let err = crate::migrations::migrate(&mut conn, &bad_list).unwrap_err();
            assert!(
                matches!(
                    err,
                    crate::migrations::MigrationError::Sql { version: 9, .. }
                ),
                "expected SQL rollback error on version 9, got {err:?}"
            );
            assert!(!crate::migrations::table_exists(&conn, "half_applied").unwrap());
            let v: i64 = conn
                .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(v, 8);
            let rolled_back: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM venues WHERE venue_id = 'SHOULD_ROLL_BACK'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(rolled_back, 0);
        }
        // Subsequent normal open upgrades cleanly from 8 to latest and preserves pre-existing data.
        let store = SqliteMarketStore::open(&db).unwrap();
        let max_v: i64 = store
            .conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, crate::migrations::MIGRATIONS.len() as i64);
        let kept: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM venues WHERE venue_id = 'IDX'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
    }
}

/// AUD-P0-STORAGE-25 (verifikasi/STORAGE.md N2, N3, N4):
/// - N2: PC clock moving backwards during a backfill revision must NOT fail the job; the newest
///   revision is recorded and read back by `observation_id` order.
/// - N3: Replaying an older delivery with sub-microsecond nanoseconds must be recognized as a
///   duplicate, not a false correction.
/// - N4: A -> B -> A within the exact same microsecond must keep A as the latest revision.
#[test]
fn storage_25_clock_moved_backwards_and_submicrosecond_ordering() {
    // N2: Clock moved backwards on intraday backfill (12:00 -> 11:30).
    {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let first = page(
            &mut s,
            "r1",
            intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T12:00:00Z"),
        )
        .unwrap();
        assert_eq!(first.observations_inserted, 1);

        // Simulated PC clock stepped backwards 30 minutes; provider revised close to 1.09,
        // persisting both the revision and the backfill checkpoint in the same transaction.
        let submitted = s
            .submit_job(&job("clock-back", 1), t("2026-12-20T11:30:00Z"))
            .unwrap()
            .job;
        let cp = BackfillCheckpoint {
            job_id: submitted.job_id.clone(),
            provider: "exness".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            next_cursor_utc: t("2026-12-14T01:00:00Z"),
            last_bar_utc: Some(t("2026-12-14T00:00:00Z")),
            pages_fetched: 2,
            requests_made: 2,
            rate_limit_429_count: 0,
            bars_inserted: 1,
            quarantine_count: 0,
            weekday_gap_count: 0,
            weekend_gap_count: 0,
            updated_at: t("2026-12-20T11:30:00Z"),
        };
        let revised = s
            .persist_intraday_page(
                "r2",
                "pv",
                DataOriginClass::ReconstructedHistorical,
                t("2026-12-20T11:30:00Z"),
                &artifact("r2"),
                &registration(),
                "H1",
                &[intraday(
                    dec!(1.09),
                    DataQuality::Fresh,
                    "2026-12-20T11:30:00Z",
                )],
                &[],
                Some(&cp),
            )
            .expect("clock moving backwards must not fail backfill revision");
        assert_eq!(
            (
                revised.observations_inserted,
                revised.observations_corrected,
                revised.observations_duplicate_ignored
            ),
            (0, 1, 0)
        );
        assert_eq!(
            s.load_backfill_checkpoint(&submitted.job_id)
                .unwrap()
                .expect("checkpoint saved")
                .pages_fetched,
            2
        );
        let latest = s.load_intraday_bars(&eurusd(), "H1").unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].close, dec!(1.09));
        // Canonical digest must match a fresh database that only observed the revised bar.
        let mut fresh = SqliteMarketStore::open_in_memory().unwrap();
        page(
            &mut fresh,
            "r2",
            intraday(dec!(1.09), DataQuality::Fresh, "2026-12-20T11:30:00Z"),
        )
        .unwrap();
        assert_eq!(
            s.intraday_db_canonical_digest().unwrap(),
            fresh.intraday_db_canonical_digest().unwrap()
        );

        // Index bars also handle backwards clock without failing.
        ingest(
            &mut s,
            "ix1",
            &[],
            &[index(dec!(6000), "2026-12-20T12:00:00Z")],
        )
        .unwrap();
        ingest(
            &mut s,
            "ix2",
            &[],
            &[index(dec!(5900), "2026-12-20T11:30:00Z")],
        )
        .unwrap();
        assert_eq!(
            s.load_index_bars_by_name("Composite Index").unwrap()[0].close,
            dec!(5900)
        );

        // Replaying the first delivery (1.05 at 12:00:00Z) must be a duplicate, not a revert.
        let replay = page(
            &mut s,
            "r1",
            intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T12:00:00Z"),
        )
        .unwrap();
        assert_eq!(
            (
                replay.observations_corrected,
                replay.observations_duplicate_ignored
            ),
            (0, 1)
        );
        assert_eq!(
            s.load_intraday_bars(&eurusd(), "H1").unwrap()[0].close,
            dec!(1.09)
        );

        // Genuine provider revert back to 1.05 at 11:31:00Z (still < 12:00:00Z) becomes latest.
        let revert = page(
            &mut s,
            "r3",
            intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T11:31:00Z"),
        )
        .unwrap();
        assert_eq!(revert.observations_corrected, 1);
        assert_eq!(
            s.load_intraday_bars(&eurusd(), "H1").unwrap()[0].close,
            dec!(1.05)
        );
    }

    // N3: Sub-microsecond nanoseconds in replayed older delivery must be a duplicate.
    {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let mut bar_a = intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T10:00:00Z");
        bar_a.timestamps.received_at = t("2026-12-20T10:00:00.123456789Z");
        let bar_b = intraday(dec!(1.09), DataQuality::Fresh, "2026-12-20T11:00:00Z");
        page(&mut s, "r1", bar_a.clone()).unwrap();
        page(&mut s, "r2", bar_b).unwrap();
        let replay_a = page(&mut s, "r1", bar_a).unwrap();
        assert_eq!(
            (
                replay_a.observations_inserted,
                replay_a.observations_corrected,
                replay_a.observations_duplicate_ignored
            ),
            (0, 0, 1),
            "sub-microsecond replay must not create a false correction"
        );
        assert_eq!(
            s.load_intraday_bars(&eurusd(), "H1").unwrap()[0].close,
            dec!(1.09)
        );
    }

    // N4: A -> B -> A within the exact same microsecond keeps A as the latest revision.
    {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let same_ts = "2026-12-20T10:00:00.123456Z";
        page(
            &mut s,
            "r1",
            intraday(dec!(1.05), DataQuality::Fresh, same_ts),
        )
        .unwrap();
        page(
            &mut s,
            "r2",
            intraday(dec!(1.09), DataQuality::Fresh, same_ts),
        )
        .unwrap();
        let third = page(
            &mut s,
            "r3",
            intraday(dec!(1.05), DataQuality::Fresh, same_ts),
        )
        .unwrap();
        assert_eq!(
            third.observations_corrected, 1,
            "third delivery A in same microsecond must become a new revision"
        );
        assert_eq!(
            s.load_intraday_bars(&eurusd(), "H1").unwrap()[0].close,
            dec!(1.05)
        );
    }
}

/// AUD-P0-STORAGE-29: daily bar corrections must take effect from `received_at` even when
/// `available_at` is absent (`None`) or unchanged from the original trade date.
#[test]
fn storage_29_daily_bar_correction_counts_from_received_at_without_available_at() {
    let (jan, feb) = ("2021-01-04T10:00:00Z", "2021-02-01T10:00:00Z");
    let before_feb = "2021-02-01T09:59:59.999999Z";
    let closes = |s: &SqliteMarketStore, at: &str| -> Vec<Decimal> {
        s.load_daily_bars_as_of("src", t(at))
            .unwrap()
            .into_iter()
            .map(|b| b.close)
            .collect()
    };

    // Case A: available_at = None on both original and correction.
    {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        ingest(&mut s, "r1", &[daily(dec!(100), jan, None)], &[]).unwrap();
        ingest(&mut s, "r2", &[daily(dec!(90), feb, None)], &[]).unwrap();
        assert_eq!(closes(&s, "2021-01-05T00:00:00Z"), vec![dec!(100)]);
        assert_eq!(closes(&s, before_feb), vec![dec!(100)]);
        assert_eq!(closes(&s, feb), vec![dec!(90)]);
    }

    // Case B: available_at = Some(jan) on both original and correction (only received_at differs).
    {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        ingest(&mut s, "r1", &[daily(dec!(100), jan, Some(jan))], &[]).unwrap();
        ingest(&mut s, "r2", &[daily(dec!(90), feb, Some(jan))], &[]).unwrap();
        assert_eq!(closes(&s, "2021-01-05T00:00:00Z"), vec![dec!(100)]);
        assert_eq!(closes(&s, before_feb), vec![dec!(100)]);
        assert_eq!(closes(&s, feb), vec![dec!(90)]);
    }
}

// --- P0C-09 (C-01, K-27): migration 0012, atomic price versions, evidence gate, pure as-of ---

fn p0c09_dummy_snapshot(
    signal_id: &str,
    obs_id: i64,
    close: Decimal,
) -> SaksiDecisionPriceSnapshot {
    SaksiDecisionPriceSnapshot {
        signal_id: signal_id.to_string(),
        listing_id: "bei:IDX:BBCA:MB".to_string(),
        symbol: "BBCA".to_string(),
        trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        open: Some(close),
        high: Some(close + dec!(10)),
        low: Some(close - dec!(10)),
        close,
        bid: Some(close),
        offer: Some(close + dec!(5)),
        available_at: Some(t("2021-01-04T09:00:00Z")),
        received_at: t("2021-01-04T10:00:00Z"),
        source_product: "src".to_string(),
        source_file: "f".to_string(),
        observation_id: obs_id,
    }
}

fn p0c09_dummy_pv(run_id: &str, dec_hash: &str, sim_hash: &str) -> SaksiRunPriceVersionRecord {
    SaksiRunPriceVersionRecord {
        run_id: run_id.to_string(),
        price_version_rule: SAKSI_PRICE_VERSION_RULE_V1.to_string(),
        decision_bars_sha256: dec_hash.to_string(),
        simulation_bars_sha256: sim_hash.to_string(),
    }
}

/// Kriteria 5 & 8 (M7): a v11 DB populated with a SAKSI run rolls back to v11 on a mid-migration
/// failure, upgrades cleanly to v12 keeping every row, refuses the legacy run in the evidence
/// reader, and attaches price versions on identical rerun returning `DuplicateIdentical`.
#[test]
fn p0c09_migration_0012_failure_midway_rolls_back_to_v11_and_upgrade_keeps_legacy_runs() {
    let dir = TempDir::new("p0c09-v11-upgrade");
    let db = dir.db();

    // 1. Build a genuine schema v11 database with real storage writes (daily bar, decision, run, ledger).
    let (obs_id, expected_run_id, v11_dec_ids) = {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        migrations::migrate(&mut conn, &migrations::MIGRATIONS[..11]).unwrap();
        let mut v11 = SqliteMarketStore {
            conn,
            data_dir: None,
            h1_read_queries: std::cell::Cell::new(0),
            pending_strategy_commits: BTreeMap::new(),
        };
        ingest(
            &mut v11,
            "v11-bar",
            &[daily(
                dec!(100),
                "2021-01-04T10:00:00Z",
                Some("2021-01-04T09:00:00Z"),
            )],
            &[],
        )
        .unwrap();
        let obs_id: i64 = v11
            .conn
            .query_row("SELECT MAX(observation_id) FROM daily_bars", [], |r| {
                r.get(0)
            })
            .unwrap();
        let dec_ids = v11
            .persist_research_evaluation(&[], &[decision("ALLOW", "rules-A")])
            .unwrap();
        let rep = report();
        let res = vec![result(
            SaksiCohort::PrimarySignalQuality,
            "2026-12-20T00:00:00Z",
        )];
        v11.persist_saksi_run(&rep, &res, &dec_ids).unwrap();
        (obs_id, rep.manifest.run_id, dec_ids)
    };

    // 2. Inject a failing migration 12 mid-way (after creating table 1) -> must roll back to v11.
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        let mut bad_migrations = migrations::MIGRATIONS[..11].to_vec();
        bad_migrations.push(migrations::Migration {
            version: 12,
            name: "saksi_price_versions",
            sql: "CREATE TABLE saksi_run_price_versions (run_id TEXT PRIMARY KEY);
                  SELECT * FROM intentionally_missing_table_to_force_rollback;",
        });
        assert!(migrations::migrate(&mut conn, &bad_migrations).is_err());
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 11, "failed migration 12 must leave DB at version 11");
        assert!(!migrations::table_exists(&conn, "saksi_run_price_versions").unwrap());
        assert_eq!(count(&conn, "saksi_runs"), 1);
        assert_eq!(count(&conn, "saksi_evidence_ledger"), 1);
    }

    // 3. Upgrade cleanly to v12 -> all legacy rows preserved; evidence reader refuses legacy run (M7).
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let max_v: i64 = store
        .conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(max_v, 23);
    assert_eq!(count(&store.conn, "saksi_runs"), 1);
    assert_eq!(count(&store.conn, "saksi_evidence_ledger"), 1);

    let err = store
        .load_saksi_run_for_evidence(&expected_run_id)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("missing price version record"),
        "evidence reader must reject legacy run without price version record (M7): {err}"
    );
    assert!(store
        .load_saksi_run_for_evidence("nonexistent-run")
        .is_err());

    // 4. Re-running the identical legacy run attaches price versions and stays DuplicateIdentical.
    let pv = p0c09_dummy_pv(&expected_run_id, "dec-sha-v1", "sim-sha-v1");
    let snap = p0c09_dummy_snapshot("signal-1", obs_id, dec!(100));
    let outcome = store
        .persist_saksi_run_with_price_versions(
            &report(),
            &[result(
                SaksiCohort::PrimarySignalQuality,
                "2026-12-20T00:00:00Z",
            )],
            &v11_dec_ids,
            &pv,
            std::slice::from_ref(&snap),
        )
        .unwrap();
    assert_eq!(outcome, SaksiPersistOutcome::DuplicateIdentical);

    let evidence = store.load_saksi_run_for_evidence(&expected_run_id).unwrap();
    assert_eq!(evidence.price_version, pv);
    assert_eq!(evidence.decision_snapshots, vec![snap]);
}

/// M9: if inserting the price-version or snapshot rows fails, the enclosing transaction rolls back
/// so neither `saksi_runs` nor `saksi_evidence_ledger` retains any partial row.
#[test]
fn p0c09_price_version_insert_failure_rolls_back_run_and_ledger_atomically() {
    let mut s = store_with_signal();
    let rep = report();
    let res = vec![result(
        SaksiCohort::PrimarySignalQuality,
        "2026-12-20T00:00:00Z",
    )];
    let pv = p0c09_dummy_pv(&rep.manifest.run_id, "dec-sha", "sim-sha");
    // observation_id 999_999_999 violates FOREIGN KEY (observation_id) REFERENCES daily_bars.
    let bad_snap = p0c09_dummy_snapshot("signal-1", 999_999_999, dec!(100));

    let err = s
        .persist_saksi_run_with_price_versions(&rep, &res, &decision_ids(), &pv, &[bad_snap])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("FOREIGN KEY") || err.contains("constraint"),
        "{err}"
    );
    assert_eq!(
        count(&s.conn, "saksi_runs"),
        0,
        "failed snapshot insert must roll back saksi_runs (M9)"
    );
    assert_eq!(
        count(&s.conn, "saksi_evidence_ledger"),
        0,
        "failed snapshot insert must roll back saksi_evidence_ledger (M9)"
    );
    assert_eq!(count(&s.conn, "saksi_run_price_versions"), 0);
    assert_eq!(count(&s.conn, "saksi_decision_price_snapshots"), 0);
}

/// M10 & M7: conflicting price-version metadata or snapshots for the same run_id are rejected,
/// and the evidence reader rejects runs with an unsupported `price_version_rule`.
#[test]
fn p0c09_conflicting_price_version_or_snapshot_on_same_run_is_rejected() {
    let mut s = store_with_signal();
    ingest(
        &mut s,
        "bar-1",
        &[daily(
            dec!(100),
            "2021-01-04T10:00:00Z",
            Some("2021-01-04T09:00:00Z"),
        )],
        &[],
    )
    .unwrap();
    let obs_id: i64 = s
        .conn
        .query_row("SELECT MAX(observation_id) FROM daily_bars", [], |r| {
            r.get(0)
        })
        .unwrap();

    let rep = report();
    let res = vec![result(
        SaksiCohort::PrimarySignalQuality,
        "2026-12-20T00:00:00Z",
    )];
    let pv = p0c09_dummy_pv(&rep.manifest.run_id, "dec-sha-A", "sim-sha-A");
    let snap = p0c09_dummy_snapshot("signal-1", obs_id, dec!(100));
    assert_eq!(
        s.persist_saksi_run_with_price_versions(
            &rep,
            &res,
            &decision_ids(),
            &pv,
            std::slice::from_ref(&snap)
        )
        .unwrap(),
        SaksiPersistOutcome::Inserted
    );

    // Identical rerun -> DuplicateIdentical.
    assert_eq!(
        s.persist_saksi_run_with_price_versions(
            &rep,
            &res,
            &decision_ids(),
            &pv,
            std::slice::from_ref(&snap)
        )
        .unwrap(),
        SaksiPersistOutcome::DuplicateIdentical
    );

    // Different decision_bars_sha256 -> error (M10).
    let pv_diff_dec = p0c09_dummy_pv(&rep.manifest.run_id, "dec-sha-B", "sim-sha-A");
    assert!(s
        .persist_saksi_run_with_price_versions(
            &rep,
            &res,
            &decision_ids(),
            &pv_diff_dec,
            std::slice::from_ref(&snap)
        )
        .is_err());

    // Different simulation_bars_sha256 -> error (M10).
    let pv_diff_sim = p0c09_dummy_pv(&rep.manifest.run_id, "dec-sha-A", "sim-sha-B");
    assert!(s
        .persist_saksi_run_with_price_versions(
            &rep,
            &res,
            &decision_ids(),
            &pv_diff_sim,
            std::slice::from_ref(&snap)
        )
        .is_err());

    // Different snapshot close -> error (M10).
    let snap_diff = p0c09_dummy_snapshot("signal-1", obs_id, dec!(105));
    assert!(s
        .persist_saksi_run_with_price_versions(&rep, &res, &decision_ids(), &pv, &[snap_diff])
        .is_err());

    // Unsupported price_version_rule in DB -> rejected by evidence reader.
    let mut rep2 = report();
    rep2.manifest.run_id = "saksi-other-rule".to_string();
    s.persist_saksi_run(&rep2, &res, &decision_ids()).unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_run_price_versions
             (run_id, price_version_rule, decision_bars_sha256, simulation_bars_sha256, recorded_at)
             VALUES ('saksi-other-rule', 'unknown_rule_v99', 'a', 'b', '2026-12-25T00:00:00Z')",
            [],
        )
        .unwrap();
    let err = s
        .load_saksi_run_for_evidence("saksi-other-rule")
        .unwrap_err()
        .to_string();
    assert!(err.contains("unsupported price_version_rule"), "{err}");
}

/// Kriteria 7 (M3, M4, M11): pure version selector matches `load_daily_bars_as_of` on random
/// correction chains at every boundary timestamp `t - 1us`, `t`, `t + 1us`, including order.
#[test]
fn p0c09_random_correction_chains_match_sql_as_of_at_every_1us_boundary() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let mut state: u64 = 0x5EED_0C09_2026_0001;
    let mut next_u64 = || -> u64 {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };

    let base_epoch_us: i64 = t("2025-06-01T00:00:00Z").timestamp_micros();
    let symbols = ["BBCA", "BBRI", "TLKM", "ASII", "BMRI"];
    let segments = ["MB", "NG"];
    let mut boundaries: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    let mut run_seq = 0usize;

    for &sym in &symbols {
        for day_offset in 0..4i64 {
            for &seg in &segments {
                let trade_date = NaiveDate::from_ymd_opt(2025, 6, 2).unwrap()
                    + chrono::Duration::days(day_offset);
                let num_versions = 1 + (next_u64() % 4) as usize;
                let mut cur_recv_us = base_epoch_us + (next_u64() % 500_000) as i64;
                for v_idx in 0..num_versions {
                    run_seq += 1;
                    // Mix available_at = Some(...) and None, including available_at after received_at
                    let avail_us = if (next_u64() % 4) == 0 {
                        None
                    } else {
                        let delta = ((next_u64() % 400_000) as i64) - 100_000;
                        let a = base_epoch_us + delta + (day_offset * 100_000);
                        boundaries.insert(a);
                        Some(a)
                    };
                    if v_idx > 0 {
                        // Occasionally move received_at backwards to test out-of-order corrections too
                        let step = ((next_u64() % 200_000) as i64) - 40_000;
                        cur_recv_us += step;
                    }
                    boundaries.insert(cur_recv_us);
                    let recv_dt = DateTime::from_timestamp_micros(cur_recv_us).unwrap();
                    let avail_dt = avail_us.map(|u| DateTime::from_timestamp_micros(u).unwrap());
                    let mut bar = daily(
                        Decimal::from(1000 + (run_seq as i64) * 5),
                        &utc_to_text(&recv_dt),
                        avail_dt.as_ref().map(utc_to_text).as_deref(),
                    );
                    bar.symbol = Symbol::new(sym).unwrap();
                    bar.segment = VenueSegment::new(seg).unwrap();
                    bar.listing_id = ListingId::new(&format!("bei:IDX:{sym}:{seg}")).unwrap();
                    bar.trade_date = trade_date;
                    ingest(&mut s, &format!("rnd-{run_seq}"), &[bar], &[]).unwrap();
                }
            }
        }
    }

    let all_versions = s.load_daily_bar_versions_by_source("src").unwrap();
    let table = DailyBarVersionTable::from_versions(all_versions.clone());
    assert!(boundaries.len() >= 50, "must have many boundary timestamps");

    let mut checked = 0usize;
    for b_us in boundaries {
        for delta in [-1i64, 0, 1] {
            let at = DateTime::from_timestamp_micros(b_us + delta).unwrap();
            let sql_bars = s.load_daily_bars_as_of("src", at).unwrap();
            let pure_bars = select_daily_bars_as_of(&all_versions, at);
            assert_eq!(
                pure_bars, sql_bars,
                "pure select_daily_bars_as_of diverged from SQL load_daily_bars_as_of at {at} (M3/M4)"
            );
            // Also verify DailyBarVersionTable::pick_index_known_at matches SQL on every bar.
            let mut from_table: Vec<DailyBar> = Vec::new();
            for listing in table.by_listing().values() {
                for chain in &listing.chains {
                    if let Some(idx) = DailyBarVersionTable::pick_index_known_at(chain, at) {
                        from_table.push(chain.versions[idx].bar.clone());
                    }
                }
            }
            from_table.sort_by(|a, b| {
                (
                    a.symbol.as_str(),
                    a.trade_date,
                    a.segment.as_str(),
                    a.listing_id.as_str(),
                )
                    .cmp(&(
                        b.symbol.as_str(),
                        b.trade_date,
                        b.segment.as_str(),
                        b.listing_id.as_str(),
                    ))
            });
            assert_eq!(from_table, sql_bars, "table diverged at {at}");
            checked += 1;
        }
    }
    assert!(checked >= 150);
}

/// K-27 rule 1: the simulation reads a bar as known when it closed (first `available_at`), so a
/// correction received up to and including that instant is simulated and is not "corrected later".
#[test]
fn p0c09_correction_received_before_the_bar_closed_is_the_simulated_version() {
    for (received_at, close, corrected_after) in [
        ("2021-01-04T08:59:59.999999Z", dec!(90), 0),
        ("2021-01-04T09:00:00Z", dec!(90), 0),
        ("2021-01-04T09:00:00.000001Z", dec!(100), 1),
    ] {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let avail = Some("2021-01-04T09:00:00Z");
        ingest(
            &mut s,
            "first",
            &[daily(dec!(100), "2021-01-04T08:00:00Z", avail)],
            &[],
        )
        .unwrap();
        ingest(&mut s, "fix", &[daily(dec!(90), received_at, avail)], &[]).unwrap();
        let versions = s.load_daily_bar_versions_by_source("src").unwrap();
        let table = DailyBarVersionTable::from_versions(versions.clone());
        for sel in [
            table.select_for_simulation(),
            select_daily_bars_for_simulation(&versions),
        ] {
            assert_eq!(sel.bars.len(), 1);
            assert_eq!(sel.bars[0].bar.close, close, "{received_at}");
            assert_eq!(sel.bars_corrected_after_simulation, corrected_after);
        }
    }
}

/// Kriteria 3 and 5: a simulated signal without its decision snapshot is neither stored nor
/// accepted as evidence.
#[test]
fn p0c09_simulated_signal_without_decision_snapshot_is_refused() {
    let mut s = store_with_signal();
    let rep = report();
    let res = [result(
        SaksiCohort::PrimarySignalQuality,
        "2026-12-20T00:00:00Z",
    )];
    let pv = p0c09_dummy_pv(&rep.manifest.run_id, "dec-sha", "sim-sha");
    let err = s
        .persist_saksi_run_with_price_versions(&rep, &res, &decision_ids(), &pv, &[])
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing decision price snapshot"), "{err}");
    assert_eq!(count(&s.conn, "saksi_runs"), 0);

    s.persist_saksi_run(&rep, &res, &decision_ids()).unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_run_price_versions VALUES (?1, ?2, 'a', 'b', '2026-12-25T00:00:00Z')",
            params![rep.manifest.run_id, SAKSI_PRICE_VERSION_RULE_V1],
        )
        .unwrap();
    let err = s
        .load_saksi_run_for_evidence(&rep.manifest.run_id)
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing decision price snapshot"), "{err}");
}

/// The stored price-version hashes identify the prices themselves, not only the row ids.
#[test]
fn p0c09_bar_version_hash_covers_every_price() {
    let bar = daily(
        dec!(100),
        "2021-01-04T10:00:00Z",
        Some("2021-01-04T09:00:00Z"),
    );
    let version = |edit: &dyn Fn(&mut DailyBar)| {
        let mut bar = bar.clone();
        edit(&mut bar);
        hash_daily_bar_version(&DailyBarVersion {
            observation_id: 1,
            corrects: None,
            bar,
        })
    };
    let edits: [&dyn Fn(&mut DailyBar); 7] = [
        &|_| {},
        &|b| b.open = Some(dec!(77)),
        &|b| b.high = Some(dec!(77)),
        &|b| b.low = Some(dec!(77)),
        &|b| b.close = dec!(77),
        &|b| b.bid = Some(dec!(77)),
        &|b| b.offer = Some(dec!(77)),
    ];
    let hashes: std::collections::BTreeSet<[u8; 32]> = edits.iter().map(|e| version(e)).collect();
    assert_eq!(hashes.len(), edits.len());
}

// --- P0A-18 (T0-15, AUD-P0-STORAGE-15, AUD-P0-STORAGE-30) ----------------------------------

fn p0a18_ca(received_at: &str) -> CorporateActionEvent {
    CorporateActionEvent {
        form_code: "E0X3".into(),
        form_name: "D".into(),
        data_id: Some("d1".into()),
        data_version: 1,
        correction_from: None,
        canonical_instrument_id: CanonicalInstrumentId::new("IDX:BBCA").unwrap(),
        symbol: Symbol::new("BBCA").unwrap(),
        isin: None,
        issuer_name: None,
        issuer_status: None,
        action_type: CorporateActionType::CashDividend,
        raw_jenis_form: "Dividen Tunai".into(),
        letter_number: None,
        subject: None,
        submit_datetime: None,
        effective_date: None,
        cum_date: None,
        ex_date: None,
        dps_datetime: None,
        payment_date: None,
        ratio_numerator: None,
        ratio_denominator: None,
        is_post_ex_revision: false,
        source_product: "x".into(),
        source_file: "x".into(),
        timestamps: TimestampSet::received(t(received_at)),
    }
}

fn p0a18_ts(symbol: Option<&str>) -> TradingStateEvent {
    TradingStateEvent {
        venue_id: VenueId::new("IDX").unwrap(),
        session_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        orderbook_id: 42,
        symbol: symbol.map(|s| Symbol::new(s).unwrap()),
        isin: None,
        segment: None,
        timestamp_ns: 1_000_000,
        trading_state: "TRADING".into(),
        reason: "open".into(),
        source_product: "itch".into(),
        source_file: "itch.zip".into(),
    }
}

fn p0a18_q(symbol: Option<&str>) -> QuarantineRecord {
    QuarantineRecord {
        source_product: "itch".into(),
        source_file: "itch.zip".into(),
        record_locator: "entry:1".into(),
        symbol: symbol.map(str::to_string),
        severity: QuarantineSeverity::Warning,
        data_quality: DataQuality::Quarantined,
        reason: QuarantineReason::InvalidTimestamp,
        detail: "missing date".into(),
        raw_excerpt: "raw".into(),
    }
}

/// AUD-P0-STORAGE-15 (p08): re-ingesting the same batch (even with a different `received_at`
/// and `started_at`) must stay idempotent for all three event tables and must keep the first
/// `ingestion_runs.started_at`.
#[test]
fn p08_reingest_same_batch_is_idempotent() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let mut p1 = provenance("run-p08");
    p1.started_at = t("2026-12-15T10:00:00Z");
    let mut p2 = provenance("run-p08");
    p2.started_at = t("2026-12-16T12:00:00Z");

    let ca1 = p0a18_ca("2026-12-15T10:00:00Z");
    let ca2 = p0a18_ca("2026-12-16T12:00:00Z");
    // Include both NULL and empty string "" on nullable columns to catch missing COALESCE (M5).
    let ts_null = p0a18_ts(None);
    let q_null = p0a18_q(None);
    let q_empty = p0a18_q(Some(""));

    s.persist_ingestion(
        &p1,
        &[],
        &[],
        &[],
        &[],
        std::slice::from_ref(&ca1),
        std::slice::from_ref(&ts_null),
        &[q_null.clone(), q_empty.clone()],
    )
    .unwrap();
    let r1 = s.readback_summary().unwrap();

    s.persist_ingestion(
        &p2,
        &[],
        &[],
        &[],
        &[],
        std::slice::from_ref(&ca2),
        std::slice::from_ref(&ts_null),
        &[q_null, q_empty],
    )
    .unwrap();
    let r2 = s.readback_summary().unwrap();

    assert_eq!(count(&s.conn, "corporate_action_events"), 1);
    assert_eq!(count(&s.conn, "trading_state_events"), 1);
    assert_eq!(count(&s.conn, "quarantine_records"), 2);
    assert_eq!(r1.db_canonical_digest_sha256, r2.db_canonical_digest_sha256);
    assert_eq!(r2.corporate_actions_repeated_rows, 0);
    assert_eq!(r2.trading_state_events_repeated_rows, 0);
    assert_eq!(r2.quarantine_repeated_rows, 0);

    // Check full stored row contents (not only digest, which omits trading_state & quarantine).
    let stored_ca = s.load_corporate_actions().unwrap();
    assert_eq!(stored_ca.len(), 1);
    assert_eq!(stored_ca[0].symbol.as_str(), "BBCA");
    assert_eq!(stored_ca[0].data_id.as_deref(), Some("d1"));
    assert_eq!(stored_ca[0].data_version, 1);
    assert_eq!(
        stored_ca[0].timestamps.received_at,
        ca1.timestamps.received_at
    );

    let stored_ts: Vec<(i64, Option<String>, i64, i64)> = s
        .conn
        .prepare("SELECT orderbook_id, symbol, timestamp_ns, occurrence FROM trading_state_events ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(stored_ts, vec![(42, None, 1_000_000, 1)]);

    let stored_q: Vec<(Option<String>, String, i64)> = s
        .conn
        .prepare("SELECT symbol, detail, occurrence FROM quarantine_records ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        stored_q,
        vec![
            (None, "missing date".into(), 1),
            (Some("".into()), "missing date".into(), 1),
        ]
    );

    // M9: ingestion_runs keeps the original started_at; a different digest for same run_id fails.
    let started: String = s
        .conn
        .query_row(
            "SELECT started_at FROM ingestion_runs WHERE run_id = 'run-p08'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(started, utc_to_text(&p1.started_at));

    let mut p_conflict = provenance("run-p08");
    p_conflict.canonical_digest_sha256 = "different-digest".into();
    let err = s
        .persist_ingestion(&p_conflict, &[], &[], &[], &[], &[], &[], &[])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("digest") || err.contains("conflict") || err.contains("run-p08"),
        "expected digest conflict error: {err}"
    );

    // M5: direct SQL INSERT duplicating a row with NULL nullable column(s) must be rejected
    // by the COALESCE(..., x'00') unique index / BEFORE INSERT trigger on all 3 event tables.
    let dup_ca = s.conn.execute(
        "INSERT INTO corporate_action_events (
            form_code, form_name, data_id, data_version, correction_from,
            canonical_instrument_id, symbol, isin, issuer_name, issuer_status,
            action_type, raw_jenis_form, letter_number, subject,
            submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
            ratio_numerator, ratio_denominator, is_post_ex_revision,
            source_product, source_file,
            event_time, source_published_at, received_at, available_at, valid_from, valid_to, source_time_raw,
            occurrence
        )
        SELECT
            form_code, form_name, data_id, data_version, correction_from,
            canonical_instrument_id, symbol, isin, issuer_name, issuer_status,
            action_type, raw_jenis_form, letter_number, subject,
            submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
            ratio_numerator, ratio_denominator, is_post_ex_revision,
            source_product, source_file,
            event_time, source_published_at, '2026-12-20T00:00:00Z', available_at, valid_from, valid_to, source_time_raw,
            occurrence
        FROM corporate_action_events LIMIT 1",
        [],
    );
    assert!(
        dup_ca.is_err(),
        "direct SQL duplicate corporate_action_events with NULL columns must fail"
    );

    let dup_ts = s.conn.execute(
        "INSERT INTO trading_state_events (
            venue_id, session_date, orderbook_id, symbol, isin, venue_segment,
            timestamp_ns, trading_state, reason, source_product, source_file, occurrence
        )
        SELECT
            venue_id, session_date, orderbook_id, symbol, isin, venue_segment,
            timestamp_ns, trading_state, reason, source_product, source_file, occurrence
        FROM trading_state_events WHERE symbol IS NULL LIMIT 1",
        [],
    );
    assert!(
        dup_ts.is_err(),
        "direct SQL duplicate trading_state_events with NULL symbol must fail"
    );

    let dup_q = s.conn.execute(
        "INSERT INTO quarantine_records (
            run_id, source_product, source_file, record_locator, symbol,
            severity, reason, detail, raw_excerpt, occurrence
        )
        SELECT
            run_id, source_product, source_file, record_locator, symbol,
            severity, reason, detail, raw_excerpt, occurrence
        FROM quarantine_records WHERE symbol IS NULL LIMIT 1",
        [],
    );
    assert!(
        dup_q.is_err(),
        "direct SQL duplicate quarantine_records with NULL symbol must fail"
    );
}

/// Step 2 PoC for P0A-18 on bundled rusqlite SQLite: verifies UPDATE..FROM with ROW_NUMBER(),
/// COALESCE(col, x'00') distinguishing NULL vs '', UNIQUE INDEX creation over legacy duplicates,
/// EXPLAIN QUERY PLAN index usage, and BEFORE INSERT rejecting INSERT OR REPLACE when
/// PRAGMA recursive_triggers = OFF.
#[test]
fn poc_rusqlite_occurrence_coalesce_index_and_triggers() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA recursive_triggers = OFF;")
        .unwrap();
    let rt: i64 = conn
        .query_row("PRAGMA recursive_triggers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rt, 0);
    let sqlite_ver: String = conn
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .unwrap();
    println!("BUNDLED_SQLITE_VERSION={sqlite_ver}");

    conn.execute_batch(
        "CREATE TABLE ev (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            k TEXT NOT NULL,
            opt TEXT,
            val TEXT NOT NULL
        );
        INSERT INTO ev (k, opt, val) VALUES ('a', NULL, 'v1');
        INSERT INTO ev (k, opt, val) VALUES ('a', NULL, 'v1');
        INSERT INTO ev (k, opt, val) VALUES ('a', '', 'v1');
        ALTER TABLE ev ADD COLUMN occurrence INTEGER NOT NULL DEFAULT 1 CHECK (occurrence >= 1);
        UPDATE ev
        SET occurrence = ranked.rn
        FROM (
            SELECT id,
                   ROW_NUMBER() OVER (
                       PARTITION BY k, COALESCE(opt, x'00'), val
                       ORDER BY id
                   ) AS rn
            FROM ev
        ) AS ranked
        WHERE ev.id = ranked.id;
        CREATE UNIQUE INDEX idx_ev_nat ON ev (k, COALESCE(opt, x'00'), val, occurrence);
        CREATE TRIGGER trg_ev_no_replace BEFORE INSERT ON ev
        WHEN (NEW.id IS NOT NULL AND EXISTS (SELECT 1 FROM ev WHERE id = NEW.id))
          OR EXISTS (
              SELECT 1 FROM ev
              WHERE k = NEW.k
                AND COALESCE(opt, x'00') = COALESCE(NEW.opt, x'00')
                AND val = NEW.val
                AND occurrence = NEW.occurrence
          )
        BEGIN
            SELECT RAISE(ABORT, 'ev is append-only');
        END;",
    )
    .unwrap();

    let rows: Vec<(i64, Option<String>, i64)> = conn
        .prepare("SELECT id, opt, occurrence FROM ev ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![(1, None, 1), (2, None, 2), (3, Some("".into()), 1)],
        "NULL rows must number 1,2 while '' stays distinct at 1"
    );

    let plan: Vec<String> = conn
        .prepare(
            "EXPLAIN QUERY PLAN
             INSERT INTO ev (k, opt, val, occurrence)
             SELECT ?1, ?2, ?3, ?4
             WHERE NOT EXISTS (
                 SELECT 1 FROM ev
                 WHERE k = ?1
                   AND COALESCE(opt, x'00') = COALESCE(?2, x'00')
                   AND val = ?3
                   AND occurrence = ?4
             )",
        )
        .unwrap()
        .query_map(params!["a", Option::<String>::None, "v1", 1i64], |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    println!("POC_EQP={plan:?}");
    assert!(
        plan.iter().any(|p| p.contains("idx_ev_nat")),
        "EXPLAIN QUERY PLAN must use idx_ev_nat: {plan:?}"
    );

    let err_pk = conn
        .execute(
            "INSERT OR REPLACE INTO ev (id, k, opt, val, occurrence) VALUES (1, 'z', 'z', 'z', 1)",
            [],
        )
        .unwrap_err()
        .to_string();
    assert!(err_pk.contains("append-only"), "{err_pk}");

    let err_nat = conn
        .execute(
            "INSERT OR REPLACE INTO ev (k, opt, val, occurrence) VALUES ('a', NULL, 'v1', 1)",
            [],
        )
        .unwrap_err()
        .to_string();
    assert!(err_nat.contains("append-only"), "{err_nat}");

    assert_eq!(count(&conn, "ev"), 3);
    let k1: String = conn
        .query_row("SELECT k FROM ev WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(k1, "a");
}

/// P0A-18 criteria 2 & 4 (M3, M4): valid corrections (higher data_version or different content on
/// the same data_version) are stored, and two identical rows inside one batch remain two rows
/// (`occurrence = 1, 2`) even after re-ingesting that exact batch.
#[test]
fn p08_corrections_and_intra_batch_duplicates_preserved() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let p = provenance("run-p08-dup");
    let ca_v1 = p0a18_ca("2026-12-15T10:00:00Z");
    let mut ca_v2 = p0a18_ca("2026-12-15T11:00:00Z");
    ca_v2.data_version = 2;
    let mut ca_v1_diff = p0a18_ca("2026-12-15T12:00:00Z");
    ca_v1_diff.subject = Some("Revised subject on v1".into());

    let ts = p0a18_ts(Some("BBCA"));
    let q = p0a18_q(Some("BBCA"));

    // Batch contains: 2 identical ca_v1, 1 ca_v2, 1 ca_v1_diff; 2 identical ts; 2 identical q.
    let cas = vec![ca_v1.clone(), ca_v1.clone(), ca_v2, ca_v1_diff];
    let tss = vec![ts.clone(), ts];
    let qs = vec![q.clone(), q];
    s.persist_ingestion(&p, &[], &[], &[], &[], &cas, &tss, &qs)
        .unwrap();

    assert_eq!(count(&s.conn, "corporate_action_events"), 4);
    assert_eq!(count(&s.conn, "trading_state_events"), 2);
    assert_eq!(count(&s.conn, "quarantine_records"), 2);

    let r1 = s.readback_summary().unwrap();
    assert_eq!(r1.corporate_actions_repeated_rows, 1);
    assert_eq!(r1.trading_state_events_repeated_rows, 1);
    assert_eq!(r1.quarantine_repeated_rows, 1);

    // Re-ingest the exact same batch with a new received_at -> counts and contents stay unchanged.
    let mut cas_rerun = cas;
    for ca in &mut cas_rerun {
        ca.timestamps.received_at = t("2026-12-17T00:00:00Z");
    }
    s.persist_ingestion(&p, &[], &[], &[], &[], &cas_rerun, &tss, &qs)
        .unwrap();
    assert_eq!(count(&s.conn, "corporate_action_events"), 4);
    assert_eq!(count(&s.conn, "trading_state_events"), 2);
    assert_eq!(count(&s.conn, "quarantine_records"), 2);
    let r2 = s.readback_summary().unwrap();
    assert_eq!(r1.db_canonical_digest_sha256, r2.db_canonical_digest_sha256);

    let ca_occs: Vec<i64> = s
        .conn
        .prepare(
            "SELECT occurrence FROM corporate_action_events
             WHERE data_version = 1 AND subject IS NULL ORDER BY id",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(ca_occs, vec![1, 2]);
}

/// P0A-18 Bab 4 #5: `persist_intraday_page` counts only quarantine rows actually inserted.
#[test]
fn p08_intraday_quarantine_reingest_counts_only_inserted() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let q = p0a18_q(Some("EURUSD"));
    let qs = vec![q.clone(), q];
    let bar = intraday(dec!(1.05), DataQuality::Fresh, "2026-12-20T00:00:00Z");
    let first = s
        .persist_intraday_page(
            "run-iq",
            "pv",
            DataOriginClass::ReconstructedHistorical,
            t("2026-12-20T00:00:00Z"),
            &artifact("run-iq"),
            &registration(),
            "H1",
            std::slice::from_ref(&bar),
            &qs,
            None,
        )
        .unwrap();
    assert_eq!(first.quarantine_inserted, 2);
    assert_eq!(count(&s.conn, "quarantine_records"), 2);

    let second = s
        .persist_intraday_page(
            "run-iq",
            "pv",
            DataOriginClass::ReconstructedHistorical,
            t("2026-12-21T00:00:00Z"),
            &artifact("run-iq"),
            &registration(),
            "H1",
            &[bar],
            &qs,
            None,
        )
        .unwrap();
    assert_eq!(second.quarantine_inserted, 0);
    assert_eq!(count(&s.conn, "quarantine_records"), 2);
}

/// P0A-18 Bab 4 #5: proves via EXPLAIN QUERY PLAN that all 3 `WHERE NOT EXISTS` statements
/// use their respective natural UNIQUE INDEXes.
#[test]
fn p08_where_not_exists_uses_natural_indexes() {
    let s = SqliteMarketStore::open_in_memory().unwrap();
    let checks: [(&str, &str); 3] = [
        (
            "idx_corporate_action_events_natural",
            "EXPLAIN QUERY PLAN
             SELECT 1 FROM corporate_action_events
             WHERE form_code = ?1
               AND form_name = ?2
               AND COALESCE(data_id, x'00') = COALESCE(?3, x'00')
               AND data_version = ?4
               AND COALESCE(correction_from, x'00') = COALESCE(?5, x'00')
               AND canonical_instrument_id = ?31
               AND symbol = ?6
               AND COALESCE(isin, x'00') = COALESCE(?7, x'00')
               AND COALESCE(issuer_name, x'00') = COALESCE(?8, x'00')
               AND COALESCE(issuer_status, x'00') = COALESCE(?9, x'00')
               AND action_type = ?10
               AND raw_jenis_form = ?11
               AND COALESCE(letter_number, x'00') = COALESCE(?12, x'00')
               AND COALESCE(subject, x'00') = COALESCE(?13, x'00')
               AND COALESCE(submit_datetime, x'00') = COALESCE(?14, x'00')
               AND COALESCE(effective_date, x'00') = COALESCE(?15, x'00')
               AND COALESCE(cum_date, x'00') = COALESCE(?16, x'00')
               AND COALESCE(ex_date, x'00') = COALESCE(?17, x'00')
               AND COALESCE(dps_datetime, x'00') = COALESCE(?18, x'00')
               AND COALESCE(payment_date, x'00') = COALESCE(?19, x'00')
               AND COALESCE(ratio_numerator, x'00') = COALESCE(?20, x'00')
               AND COALESCE(ratio_denominator, x'00') = COALESCE(?21, x'00')
               AND is_post_ex_revision = ?22
               AND source_product = ?23
               AND source_file = ?24
               AND COALESCE(event_time, x'00') = COALESCE(?25, x'00')
               AND COALESCE(source_published_at, x'00') = COALESCE(?26, x'00')
               AND COALESCE(available_at, x'00') = COALESCE(?28, x'00')
               AND COALESCE(valid_from, x'00') = COALESCE(?29, x'00')
               AND COALESCE(valid_to, x'00') = COALESCE(?30, x'00')
               AND COALESCE(source_time_raw, x'00') = COALESCE(?32, x'00')
               AND occurrence = ?34",
        ),
        (
            "idx_trading_state_events_natural",
            "EXPLAIN QUERY PLAN
             SELECT 1 FROM trading_state_events
             WHERE venue_id = ?1
               AND session_date = ?2
               AND orderbook_id = ?3
               AND COALESCE(symbol, x'00') = COALESCE(?4, x'00')
               AND COALESCE(isin, x'00') = COALESCE(?5, x'00')
               AND COALESCE(venue_segment, x'00') = COALESCE(?6, x'00')
               AND timestamp_ns = ?7
               AND trading_state = ?8
               AND reason = ?9
               AND source_product = ?10
               AND source_file = ?11
               AND occurrence = ?12",
        ),
        (
            "idx_quarantine_records_natural",
            "EXPLAIN QUERY PLAN
             SELECT 1 FROM quarantine_records
             WHERE run_id = ?1
               AND source_product = ?2
               AND source_file = ?3
               AND record_locator = ?4
               AND COALESCE(symbol, x'00') = COALESCE(?5, x'00')
               AND severity = ?6
               AND reason = ?7
               AND detail = ?8
               AND raw_excerpt = ?9
               AND occurrence = ?10",
        ),
    ];
    for (idx_name, sql) in checks {
        let mut stmt = s.conn.prepare(sql).unwrap();
        let n = stmt.parameter_count();
        let plan: Vec<String> = stmt
            .query_map(
                rusqlite::params_from_iter(std::iter::repeat_n("x", n)),
                |r| r.get::<_, String>(3),
            )
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            plan.iter().any(|p| p.contains(idx_name)),
            "expected {idx_name} in EXPLAIN QUERY PLAN, got {plan:?}"
        );
    }
}

/// P0A-18 criterion 5 (AUD-P0-STORAGE-30, M7, M8): from a raw connection with
/// `PRAGMA recursive_triggers = OFF`, `INSERT OR REPLACE` is refused on ALL 22 append-only
/// tables across BOTH primary keys AND every secondary / partial / natural unique key.
#[test]
fn append_only_tables_refuse_replace_without_recursive_triggers_all_unique_keys() {
    let dir = TempDir::new("no-recursive-triggers");
    let s = migrated_store(&dir);
    let sha = crate::sha256_hex_bytes(b"{}");
    s.conn
        .execute(
            "INSERT INTO raw_payloads
             (provider, payload_sha256, uncompressed_bytes, compressed_bytes, relative_path, created_at)
             VALUES ('exness', ?1, 2, 22, ?2, '2026-12-25T00:00:00Z')",
            params![sha, crate::raw_payload_relative_path("exness", &sha).unwrap()],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO raw_payload_pages
             (job_id, page_seq, provider, source_kind, instrument, timeframe, origin_class,
              payload_sha256, locator_masked, received_at, pipeline_version, request_context_json)
             VALUES ('job-ao', 1, 'exness', 'rest_candles', 'EURUSD', 'H1', 'synthetic_fixture',
                     ?1, '/v1/market-data/accounts/***0001/candles', '2026-12-25T00:00:00Z', 'v1', '{}')",
            params![sha],
        )
        .unwrap();
    let first_obs_id: i64 = s
        .conn
        .query_row("SELECT MIN(observation_id) FROM daily_bars", [], |r| {
            r.get(0)
        })
        .unwrap();
    let first_ix_id: i64 = s
        .conn
        .query_row("SELECT MIN(observation_id) FROM index_bars", [], |r| {
            r.get(0)
        })
        .unwrap();
    let first_in_id: i64 = s
        .conn
        .query_row("SELECT MIN(observation_id) FROM intraday_bars", [], |r| {
            r.get(0)
        })
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_run_price_versions
             (run_id, price_version_rule, decision_bars_sha256, simulation_bars_sha256, recorded_at)
             VALUES ('old-run', 'known_at_use_v1', ?1, ?1, '2026-12-25T00:00:00Z')",
            params![sha],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO saksi_decision_price_snapshots
             (run_id, signal_id, listing_id, symbol, trade_date, open, high, low, close,
              bid, offer, available_at, received_at, source_product, source_file, observation_id)
             VALUES ('old-run', 'signal-1', 'bei:IDX:BBCA:MB', 'BBCA', '2021-01-04',
                     NULL, NULL, NULL, '100', NULL, NULL, NULL, '2026-12-25T00:00:00Z',
                     'src', 'f', ?1)",
            params![first_obs_id],
        )
        .unwrap();
    // Seed 1 row in each of the 3 event tables AND 1 correction row in daily/index/intraday bars
    // so the `corrects UNIQUE` key branch (M8) is exercised too.
    s.conn
        .execute_batch(&format!(
            "INSERT INTO daily_bars
             (corrects, listing_id, symbol, venue_segment, trade_date, close, adjustment_basis,
              data_quality, source_product, source_file, received_at, recorded_at)
             VALUES ({first_obs_id}, 'bei:IDX:BBCA:MB', 'BBCA', 'MB', '2021-01-04', '101',
                     'raw_unadjusted', 'FRESH', 'src', 'f', '2021-01-05T10:00:00Z', '2021-01-05T10:00:00Z');
             INSERT INTO index_bars
             (corrects, listing_id, index_name, trade_date, close, source_product, source_file,
              received_at, recorded_at)
             VALUES ({first_ix_id}, 'bei:IDX:COMPOSITE', 'Composite Index', '2021-01-04', '6001',
                     'src', 'f', '2021-01-05T10:00:00Z', '2021-01-05T10:00:00Z');
             INSERT INTO intraday_bars
             (corrects, listing_id, canonical_instrument_id, provider_id, venue_id, symbol,
              timeframe, period_start, period_end, price_basis, open, high, low, close,
              data_quality, raw_run_id, raw_artifact_id, received_at, source_product)
             VALUES ({first_in_id}, 'exness:EXNESS:EURUSD', 'FX:EURUSD', 'exness', 'EXNESS', 'EURUSD',
                     'H1', '2026-12-14T00:00:00.000000Z', '2026-12-14T01:00:00.000000Z', 'bid',
                     '1.05', '1.1', '1.01', '1.06', 'FRESH', 'run', 'art',
                     '2026-12-21T00:00:00.000000Z', 'bars_h1');
             INSERT INTO corporate_action_events
             (form_code, form_name, data_id, data_version, canonical_instrument_id, symbol,
              action_type, raw_jenis_form, is_post_ex_revision, source_product, source_file,
              received_at, recorded_at)
             VALUES ('E0X3', 'D', 'd-nrt', 1, 'IDX:BBCA', 'BBCA', 'cash_dividend', 'Div',
                     0, 'src', 'f', '2026-12-25T00:00:00Z', '2026-12-25T00:00:00Z');
             INSERT INTO trading_state_events
             (venue_id, session_date, orderbook_id, timestamp_ns, trading_state, reason,
              source_product, source_file)
             VALUES ('IDX', '2021-01-04', 7, 100, 'TRADING', 'open', 'itch', 'f');
             INSERT INTO quarantine_records
             (run_id, source_product, source_file, record_locator, symbol, severity, reason,
              detail, raw_excerpt)
             VALUES ('run', 'src', 'f', 'loc:nrt', NULL, 'warning', 'invalid_timestamp', 'd', 'r');
             INSERT INTO derived_daily_bars
             (listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              calendar_version, calendar_sha256,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES ('exness:EXNESS:EURUSD', '2026-12-14',
                     '2026-12-14T00:00:00.000000Z', '2026-12-15T00:00:00.000000Z', 'bid',
                     '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     'exness_calendar_v0.3', 'cal-sha-1',
                     '1.05', '1.1', '1.01', '1.08', '10', 'tick', '[]',
                     'FRESH', NULL, 1, 24, '[]', NULL, '{sha}',
                     '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z');"
        ))
        .unwrap();
    let first_derived_id: i64 = s
        .conn
        .query_row(
            "SELECT MIN(derived_bar_id) FROM derived_daily_bars",
            [],
            |r| r.get(0),
        )
        .unwrap();
    s.conn
        .execute_batch(&format!(
            "INSERT INTO derived_daily_bars
             (corrects, listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              calendar_version, calendar_sha256,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES ({first_derived_id}, 'exness:EXNESS:EURUSD', '2026-12-14',
                     '2026-12-14T00:00:00.000000Z', '2026-12-15T00:00:00.000000Z', 'bid',
                     '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     'exness_calendar_v0.3', 'cal-sha-1',
                     '1.05', '1.1', '1.02', '1.09', '10', 'tick', '[]',
                     'FRESH', NULL, 1, 24, '[]', NULL, '{sha}-v2',
                     '2026-12-16T00:00:00Z', '2026-12-16T00:00:00Z', '2026-12-16T00:00:00Z');
             INSERT INTO derived_daily_bar_inputs (derived_bar_id, input_observation_id)
             VALUES ({first_derived_id}, {first_in_id});"
        ))
        .unwrap();
    drop(s);

    // Open with a raw external rusqlite connection: recursive_triggers defaults to 0.
    let ext = Connection::open(dir.db()).unwrap();
    let rt: i64 = ext
        .query_row("PRAGMA recursive_triggers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        rt, 0,
        "external connection must have recursive_triggers = OFF"
    );

    // 1. Primary-key INSERT OR REPLACE across all 24 tables (M7/M14).
    let tables = [
        "corporate_action_events",
        "daily_bars",
        "derived_daily_bar_inputs",
        "derived_daily_bars",
        "evaluated_research_records",
        "exit_event_journal",
        "exit_events",
        "index_bars",
        "intraday_bars",
        "job_admission_audit",
        "job_reports",
        "ledger_segment_refs",
        "quarantine_records",
        "raw_artifacts",
        "raw_payload_pages",
        "raw_payloads",
        "research_decision_records",
        "saksi_decision_price_snapshots",
        "saksi_evidence_ledger",
        "saksi_run_price_versions",
        "saksi_runs",
        "shared_team_reports",
        "team_lifecycle_events",
        "trading_state_events",
    ];
    for table in tables {
        let before = count(&ext, table);
        assert!(before >= 1, "expected seeded row in {table}");
        let err = ext
            .execute(
                &format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
                [],
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("append-only"), "{table} PK replace: {err}");
        assert_eq!(count(&ext, table), before);
    }

    // 2. Secondary / partial / natural unique key INSERT OR REPLACE with NULL PK (M8).
    let secondary_cases: Vec<(&str, String)> = vec![
        (
            "daily_bars_partial_first",
            "INSERT OR REPLACE INTO daily_bars
             (listing_id, symbol, venue_segment, trade_date, close, adjustment_basis,
              data_quality, source_product, source_file, received_at, recorded_at)
             VALUES ('bei:IDX:BBCA:MB', 'BBCA', 'MB', '2021-01-04', '999', 'raw_unadjusted',
                     'FRESH', 'src', 'f', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
                .into(),
        ),
        (
            "daily_bars_corrects",
            format!(
                "INSERT OR REPLACE INTO daily_bars
                 (corrects, listing_id, symbol, venue_segment, trade_date, close, adjustment_basis,
                  data_quality, source_product, source_file, received_at, recorded_at)
                 VALUES ({first_obs_id}, 'bei:IDX:BBCA:MB', 'BBCA', 'MB', '2021-01-04', '999',
                         'raw_unadjusted', 'FRESH', 'src', 'f', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
            ),
        ),
        (
            "index_bars_partial_first",
            "INSERT OR REPLACE INTO index_bars
             (listing_id, index_name, trade_date, close, source_product, source_file,
              received_at, recorded_at)
             VALUES ('bei:IDX:COMPOSITE', 'Composite Index', '2021-01-04', '999',
                     'src', 'f', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
                .into(),
        ),
        (
            "index_bars_corrects",
            format!(
                "INSERT OR REPLACE INTO index_bars
                 (corrects, listing_id, index_name, trade_date, close, source_product, source_file,
                  received_at, recorded_at)
                 VALUES ({first_ix_id}, 'bei:IDX:COMPOSITE', 'Composite Index', '2021-01-04', '999',
                         'src', 'f', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
            ),
        ),
        (
            "intraday_bars_partial_first",
            "INSERT OR REPLACE INTO intraday_bars
             (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
              period_start, period_end, price_basis, open, high, low, close, data_quality,
              raw_run_id, raw_artifact_id, received_at, source_product)
             VALUES ('exness:EXNESS:EURUSD', 'FX:EURUSD', 'exness', 'EXNESS', 'EURUSD', 'H1',
                     '2026-12-14T00:00:00.000000Z', '2026-12-14T01:00:00.000000Z', 'bid',
                     '9', '9', '9', '9', 'FRESH', 'run', 'art', '2026-12-26T00:00:00Z', 'bars_h1')"
                .into(),
        ),
        (
            "intraday_bars_corrects",
            format!(
                "INSERT OR REPLACE INTO intraday_bars
                 (corrects, listing_id, canonical_instrument_id, provider_id, venue_id, symbol,
                  timeframe, period_start, period_end, price_basis, open, high, low, close,
                  data_quality, raw_run_id, raw_artifact_id, received_at, source_product)
                 VALUES ({first_in_id}, 'exness:EXNESS:EURUSD', 'FX:EURUSD', 'exness', 'EXNESS', 'EURUSD',
                         'H1', '2026-12-14T00:00:00.000000Z', '2026-12-14T01:00:00.000000Z', 'bid',
                         '9', '9', '9', '9', 'FRESH', 'run', 'art', '2026-12-26T00:00:00Z', 'bars_h1')"
            ),
        ),
        (
            "exit_events_event_id",
            "INSERT OR REPLACE INTO exit_events
             (signal_id, event_seq, event_id, contract_version, issued_at, valid_until,
              reason, event_json, payload_hash_sha256, received_at)
             VALUES ('signal-1', 99, 'ev-1', 'v1', 't', 't', 'r', '{}', 'h', 't')"
                .into(),
        ),
        (
            // The primary key alone: `event_id` is new.
            "exit_events_primary_key",
            "INSERT OR REPLACE INTO exit_events
             (signal_id, event_seq, event_id, contract_version, issued_at, valid_until,
              reason, event_json, payload_hash_sha256, received_at)
             SELECT signal_id, event_seq, 'ev-new', contract_version, issued_at, valid_until,
                    reason, event_json, payload_hash_sha256, received_at
             FROM exit_events LIMIT 1"
                .into(),
        ),
        (
            "research_decision_records_record_id",
            format!(
                "INSERT OR REPLACE INTO research_decision_records
                 (record_id, signal_id, research_decision, risk_decision, event_decision, payload_json)
                 VALUES ('{}', 'signal-1', 'X', 'X', 'X', '{{}}')",
                ext.query_row("SELECT record_id FROM research_decision_records LIMIT 1", [], |r| r.get::<_, String>(0)).unwrap()
            ),
        ),
        (
            "raw_payload_pages_job_seq",
            format!(
                "INSERT OR REPLACE INTO raw_payload_pages
                 (job_id, page_seq, provider, source_kind, instrument, timeframe, origin_class,
                  payload_sha256, locator_masked, received_at, pipeline_version, request_context_json)
                 VALUES ('job-ao', 1, 'exness', 'rest_candles', 'EURUSD', 'H1', 'synthetic_fixture',
                         '{sha}', 'm', '2026-12-26T00:00:00Z', 'v1', '{{}}')"
            ),
        ),
        (
            "corporate_action_events_natural",
            "INSERT OR REPLACE INTO corporate_action_events
             (form_code, form_name, data_id, data_version, canonical_instrument_id, symbol,
              action_type, raw_jenis_form, is_post_ex_revision, source_product, source_file,
              received_at, recorded_at, occurrence)
             VALUES ('E0X3', 'D', 'd-nrt', 1, 'IDX:BBCA', 'BBCA', 'cash_dividend', 'Div',
                     0, 'src', 'f', '2026-12-27T00:00:00Z', '2026-12-27T00:00:00Z', 1)"
                .into(),
        ),
        (
            "trading_state_events_natural",
            "INSERT OR REPLACE INTO trading_state_events
             (venue_id, session_date, orderbook_id, timestamp_ns, trading_state, reason,
              source_product, source_file, occurrence)
             VALUES ('IDX', '2021-01-04', 7, 100, 'TRADING', 'open', 'itch', 'f', 1)"
                .into(),
        ),
        (
            "quarantine_records_natural",
            "INSERT OR REPLACE INTO quarantine_records
             (run_id, source_product, source_file, record_locator, symbol, severity, reason,
              detail, raw_excerpt, occurrence)
             VALUES ('run', 'src', 'f', 'loc:nrt', NULL, 'warning', 'invalid_timestamp', 'd', 'r', 1)"
                .into(),
        ),
        (
            "derived_daily_bars_partial_first",
            format!(
                "INSERT OR REPLACE INTO derived_daily_bars
                 (listing_id, trade_date, period_start, period_end, price_basis,
                  day_boundary_utc, weekend_rule, algorithm_version,
                  calendar_version, calendar_sha256,
                  open, high, low, close, volume, volume_kind, null_reasons_json,
                  data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
                  gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
                 VALUES ('exness:EXNESS:EURUSD', '2026-12-14',
                         '2026-12-14T00:00:00.000000Z', '2026-12-15T00:00:00.000000Z', 'bid',
                         '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                         'exness_calendar_v0.3', 'cal-sha-1',
                         '9', '9', '9', '9', '9', 'tick', '[]',
                         'FRESH', NULL, 1, 24, '[]', NULL, '{sha}-dup',
                         '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
            ),
        ),
        (
            "derived_daily_bars_corrects",
            format!(
                "INSERT OR REPLACE INTO derived_daily_bars
                 (corrects, listing_id, trade_date, period_start, period_end, price_basis,
                  day_boundary_utc, weekend_rule, algorithm_version,
                  calendar_version, calendar_sha256,
                  open, high, low, close, volume, volume_kind, null_reasons_json,
                  data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
                  gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
                 VALUES ({first_derived_id}, 'exness:EXNESS:EURUSD', '2026-12-14',
                         '2026-12-14T00:00:00.000000Z', '2026-12-15T00:00:00.000000Z', 'bid',
                         '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                         'exness_calendar_v0.3', 'cal-sha-1',
                         '9', '9', '9', '9', '9', 'tick', '[]',
                         'FRESH', NULL, 1, 24, '[]', NULL, '{sha}-dup2',
                         '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z', '2026-12-26T00:00:00Z')"
            ),
        ),
    ];
    for (label, sql) in secondary_cases {
        let err = match ext.execute(&sql, []) {
            Ok(n) => panic!("{label}: INSERT OR REPLACE unexpectedly succeeded ({n} rows)"),
            Err(err) => err.to_string(),
        };
        assert!(err.contains("append-only"), "{label}: {err}");
    }

    // Confirm original daily_bars close value was NOT overwritten.
    let close: String = ext
        .query_row(
            "SELECT close FROM daily_bars WHERE observation_id = ?1",
            params![first_obs_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(close, "100");
}

/// P0A-18 criterion 3 (M6, Section 9B): a v12 DB containing legacy duplicate rows (including NULLs
/// and '') in all three event tables rolls back cleanly when migration 13 fails mid-way, then
/// upgrades cleanly to v13 preserving every row and reporting exact `*_repeated_rows`, and
/// stays unchanged when reopened three times.
#[test]
fn migration_0013_preserves_legacy_duplicates_rolls_back_and_reopens_thrice() {
    let dir = TempDir::new("mig-0013");
    let db = dir.db();
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();
        migrations::migrate(&mut conn, &migrations::MIGRATIONS[..12]).unwrap();
        conn.execute_batch(
            "INSERT INTO ingestion_runs VALUES ('r12','v','ReconstructedHistorical','2026-12-20T00:00:00Z',0,'','[]');
             INSERT INTO corporate_action_events
             (form_code, form_name, data_id, data_version, canonical_instrument_id, symbol,
              action_type, raw_jenis_form, is_post_ex_revision, source_product, source_file,
              received_at, recorded_at)
             VALUES
              ('E0X3','D',NULL,1,'IDX:BBCA','BBCA','cash_dividend','Div',0,'src','f','2026-12-20T00:00:00Z','2026-12-20T00:00:00Z'),
              ('E0X3','D',NULL,1,'IDX:BBCA','BBCA','cash_dividend','Div',0,'src','f','2026-12-21T00:00:00Z','2026-12-21T00:00:00Z'),
              ('E0X3','D','',1,'IDX:BBCA','BBCA','cash_dividend','Div',0,'src','f','2026-12-21T00:00:00Z','2026-12-21T00:00:00Z');
             INSERT INTO trading_state_events
             (venue_id, session_date, orderbook_id, symbol, isin, venue_segment, timestamp_ns,
              trading_state, reason, source_product, source_file)
             VALUES
              ('IDX','2021-01-04',10,NULL,NULL,NULL,500,'TRADING','open','itch','f'),
              ('IDX','2021-01-04',10,NULL,NULL,NULL,500,'TRADING','open','itch','f');
             INSERT INTO quarantine_records
             (run_id, source_product, source_file, record_locator, symbol, severity, reason,
              detail, raw_excerpt)
             VALUES
              ('r12','src','f','loc:1',NULL,'warning','invalid_timestamp','d','r'),
              ('r12','src','f','loc:1',NULL,'warning','invalid_timestamp','d','r');",
        )
        .unwrap();

        // Simulate migration 13 failing mid-way -> rollback keeps v12 and all legacy rows.
        let mut bad = migrations::MIGRATIONS[..12].to_vec();
        bad.push(migrations::Migration {
            version: 13,
            name: "event_natural_keys",
            sql: "ALTER TABLE corporate_action_events ADD COLUMN occurrence INTEGER NOT NULL DEFAULT 1;
                  SELECT * FROM intentionally_missing_table_to_force_rollback;",
        });
        assert!(migrations::migrate(&mut conn, &bad).is_err());
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 12, "failed migration 13 must leave DB at v12");
        assert_eq!(count(&conn, "corporate_action_events"), 3);
        assert_eq!(count(&conn, "trading_state_events"), 2);
        assert_eq!(count(&conn, "quarantine_records"), 2);
    }

    // Upgrade cleanly to v13: zero rows lost, exact occurrences backfilled, NULL != ''.
    let store = SqliteMarketStore::open(&db).unwrap();
    let max_v: i64 = store
        .conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(max_v, 23);
    let summary = store.readback_summary().unwrap();
    assert_eq!(summary.corporate_actions_total, 3);
    assert_eq!(summary.corporate_actions_repeated_rows, 1);
    assert_eq!(summary.trading_state_events_total, 2);
    assert_eq!(summary.trading_state_events_repeated_rows, 1);
    assert_eq!(summary.quarantine_total, 2);
    assert_eq!(summary.quarantine_repeated_rows, 1);

    let ca_rows: Vec<(Option<String>, i64)> = store
        .conn
        .prepare("SELECT data_id, occurrence FROM corporate_action_events ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        ca_rows,
        vec![(None, 1), (None, 2), (Some("".into()), 1)],
        "legacy NULL duplicates must become 1,2 while '' stays 1"
    );
    let mig_count = count(&store.conn, "schema_migrations");
    drop(store);

    // Reopen three times: zero changes.
    for _ in 0..3 {
        let reopened = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(count(&reopened.conn, "schema_migrations"), mig_count);
        assert_eq!(reopened.readback_summary().unwrap(), summary);
    }
}

/// One edit of a row, for the test below.
type Edit<T> = Box<dyn Fn(&mut T)>;

/// P0A-18-A2: a row that differs from a stored one in any single content column is a new row,
/// never a skipped one, and rows of one batch are counted per full content.
#[test]
fn p0a18_every_content_column_separates_rows() {
    let day = NaiveDate::from_ymd_opt(2021, 3, 1);
    let at = Some(t("2021-03-01T00:00:00Z"));
    let text = || Some("x".to_string());
    let isin = || Some(Isin::new("ID1000109507").unwrap());

    let ca_edits: Vec<Edit<CorporateActionEvent>> = vec![
        Box::new(|_| {}),
        Box::new(|c| c.form_code = "E0X4".into()),
        Box::new(|c| c.form_name = "E".into()),
        Box::new(|c| c.data_id = Some("d2".into())),
        Box::new(|c| c.data_id = None),
        Box::new(|c| c.data_id = Some(String::new())),
        Box::new(|c| c.data_version = 2),
        Box::new(move |c| c.correction_from = text()),
        Box::new(|c| {
            c.canonical_instrument_id = CanonicalInstrumentId::new("IDX:BBRI").unwrap();
        }),
        Box::new(|c| c.symbol = Symbol::new("BBRI").unwrap()),
        Box::new(move |c| c.isin = isin()),
        Box::new(move |c| c.issuer_name = text()),
        Box::new(move |c| c.issuer_status = text()),
        Box::new(|c| c.action_type = CorporateActionType::StockSplit),
        Box::new(|c| c.raw_jenis_form = "Lain".into()),
        Box::new(move |c| c.letter_number = text()),
        Box::new(move |c| c.subject = text()),
        Box::new(move |c| c.submit_datetime = text()),
        Box::new(move |c| c.effective_date = day),
        Box::new(move |c| c.cum_date = day),
        Box::new(move |c| c.ex_date = day),
        Box::new(move |c| c.dps_datetime = text()),
        Box::new(move |c| c.payment_date = day),
        Box::new(move |c| c.ratio_numerator = text()),
        Box::new(move |c| c.ratio_denominator = text()),
        Box::new(|c| c.is_post_ex_revision = true),
        Box::new(|c| c.source_product = "y".into()),
        Box::new(|c| c.source_file = "y".into()),
        Box::new(move |c| c.timestamps.event_time = at),
        Box::new(move |c| c.timestamps.source_published_at = at),
        Box::new(move |c| c.timestamps.available_at = at),
        Box::new(move |c| c.timestamps.valid_from = at),
        Box::new(move |c| c.timestamps.valid_to = at),
        Box::new(move |c| c.timestamps.source_time_raw = text()),
    ];
    let ts_edits: Vec<Edit<TradingStateEvent>> = vec![
        Box::new(|_| {}),
        Box::new(|e| e.venue_id = VenueId::new("XIDX").unwrap()),
        Box::new(move |e| e.session_date = day.unwrap()),
        Box::new(|e| e.orderbook_id = 43),
        Box::new(|e| e.symbol = Some(Symbol::new("BBRI").unwrap())),
        Box::new(move |e| e.isin = isin()),
        Box::new(|e| e.segment = Some(VenueSegment::new("RG").unwrap())),
        Box::new(|e| e.timestamp_ns = 2),
        Box::new(|e| e.trading_state = "HALTED".into()),
        Box::new(|e| e.reason = "close".into()),
        Box::new(|e| e.source_product = "y".into()),
        Box::new(|e| e.source_file = "y".into()),
    ];
    let q_edits: Vec<Edit<QuarantineRecord>> = vec![
        Box::new(|_| {}),
        Box::new(|q| q.source_product = "y".into()),
        Box::new(|q| q.source_file = "y".into()),
        Box::new(|q| q.record_locator = "entry:2".into()),
        Box::new(|q| q.symbol = Some("BBRI".into())),
        Box::new(|q| q.symbol = Some(String::new())),
        Box::new(|q| q.severity = QuarantineSeverity::Rejected),
        Box::new(|q| q.reason = QuarantineReason::InvalidIsin),
        Box::new(|q| q.detail = "y".into()),
        Box::new(|q| q.raw_excerpt = "y".into()),
    ];
    fn variants<T: Clone>(base: &T, edits: &[Edit<T>]) -> Vec<T> {
        edits
            .iter()
            .map(|edit| {
                let mut row = base.clone();
                edit(&mut row);
                row
            })
            .collect()
    }
    let cas = variants(&p0a18_ca("2026-12-15T10:00:00Z"), &ca_edits);
    let tss = variants(&p0a18_ts(None), &ts_edits);
    let qs = variants(&p0a18_q(None), &q_edits);

    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    // Every content column has a variant above (content = all but id, times, run_id, occurrence).
    for (table, edited, not_content) in [
        ("corporate_action_events", 31, 4),
        ("trading_state_events", 11, 2),
        ("quarantine_records", 8, 3),
    ] {
        let columns: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info(?1)",
                params![table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(columns, edited + not_content, "{table} has a new column");
    }

    let run = provenance("run-a");
    let mut persist = |run: &ProvenanceRecord,
                       cas: &[CorporateActionEvent],
                       tss: &[TradingStateEvent],
                       qs: &[QuarantineRecord]| {
        s.persist_ingestion(run, &[], &[], &[], &[], cas, tss, qs)
            .unwrap();
        (
            count(&s.conn, "corporate_action_events") as usize,
            count(&s.conn, "trading_state_events") as usize,
            count(&s.conn, "quarantine_records") as usize,
        )
    };
    // One call per row, so nothing but the content separates them.
    for (i, ca) in cas.iter().enumerate() {
        let n = persist(&run, std::slice::from_ref(ca), &[], &[]);
        assert_eq!(n.0, i + 1, "corporate action edit {i} was dropped");
    }
    for (i, ts) in tss.iter().enumerate() {
        let n = persist(&run, &[], std::slice::from_ref(ts), &[]);
        assert_eq!(n.1, i + 1, "trading state edit {i} was dropped");
    }
    for (i, q) in qs.iter().enumerate() {
        let n = persist(&run, &[], &[], std::slice::from_ref(q));
        assert_eq!(n.2, i + 1, "quarantine edit {i} was dropped");
    }
    // The same rows as one batch, in both orders, are all known already.
    let all = (cas.len(), tss.len(), qs.len());
    assert_eq!(persist(&run, &cas, &tss, &qs), all);
    let rev = |n: usize| (0..n).rev();
    let cas_rev: Vec<_> = rev(cas.len()).map(|i| cas[i].clone()).collect();
    let tss_rev: Vec<_> = rev(tss.len()).map(|i| tss[i].clone()).collect();
    let qs_rev: Vec<_> = rev(qs.len()).map(|i| qs[i].clone()).collect();
    assert_eq!(persist(&run, &cas_rev, &tss_rev, &qs_rev), all);
    // Quarantine belongs to a run: another run keeps its own rows.
    let other = persist(&provenance("run-b"), &cas, &tss, &qs);
    assert_eq!(other, (all.0, all.1, 2 * all.2));
}

/// P0A-18-A2: the backfill of `occurrence` numbers only fully identical rows. A legacy row that
/// differs in one column must get 1, or re-ingesting it would store it again.
#[test]
fn p0a18_backfill_numbers_only_identical_rows() {
    let mut conn = Connection::open_in_memory().unwrap();
    migrations::migrate(&mut conn, &migrations::MIGRATIONS[..12]).unwrap();
    conn.execute_batch(
        "INSERT INTO ingestion_runs VALUES ('r1','v','o','t',0,'','[]'), ('r2','v','o','t',0,'','[]');",
    )
    .unwrap();
    for table in [
        "corporate_action_events",
        "trading_state_events",
        "quarantine_records",
    ] {
        let columns: Vec<(String, String)> = conn
            .prepare("SELECT name, type FROM pragma_table_info(?1) WHERE name <> 'id'")
            .unwrap()
            .query_map(params![table], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let names: Vec<&str> = columns.iter().map(|(n, _)| n.as_str()).collect();
        let insert = |changed: &str| {
            let values: Vec<&str> = columns
                .iter()
                .map(|(name, kind)| match (name.as_str(), kind.as_str()) {
                    ("run_id", _) if changed == "run_id" => "'r2'",
                    ("run_id", _) => "'r1'",
                    (n, "INTEGER") if n == changed => "2",
                    (_, "INTEGER") => "1",
                    (n, _) if n == changed => "'b'",
                    _ => "'a'",
                })
                .collect();
            conn.execute(
                &format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    names.join(", "),
                    values.join(", ")
                ),
                [],
            )
            .unwrap();
        };
        insert("");
        for name in &names {
            insert(name);
        }
    }
    migrations::migrate(&mut conn, migrations::MIGRATIONS).unwrap();
    // Only the ingest times are not content, so those two rows repeat the first one.
    for (table, expected) in [
        ("corporate_action_events", vec![2, 3]),
        ("trading_state_events", vec![]),
        ("quarantine_records", vec![]),
    ] {
        let repeated: Vec<i64> = conn
            .prepare(&format!(
                "SELECT occurrence FROM {table} WHERE occurrence > 1 ORDER BY id"
            ))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(repeated, expected, "{table}");
    }
}

/// P0A-18-A1: the implicit `rowid` is one more unique key. `INSERT OR REPLACE` that names an
/// existing `rowid`, with every other key new, must be refused on all append-only tables, on a
/// new and on an upgraded database, whatever `recursive_triggers` is. Ordinary inserts still work.
#[test]
fn p0a18_append_only_rows_cannot_be_replaced_through_rowid() {
    let dir = TempDir::new("rowid-replace");
    let upgraded = dir.db();
    drop(migrated_store(&dir));
    let fresh = dir.0.join("fresh.sqlite");
    drop(SqliteMarketStore::open(&fresh).unwrap());

    for db in [&fresh, &upgraded] {
        let conn = Connection::open(db).unwrap();
        // Rows below only need distinct keys, not valid references or values.
        conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
            .unwrap();
        let tables: Vec<String> = conn
            .prepare(
                "SELECT tbl_name FROM sqlite_master
                 WHERE type = 'trigger' AND name LIKE '%_no_delete' ORDER BY 1",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(tables.len(), 60);
        for table in &tables {
            // (name, type) without an `INTEGER PRIMARY KEY`, which is the rowid itself.
            let columns: Vec<(String, String)> = conn
                .prepare(
                    "SELECT name, type FROM pragma_table_info(?1) AS c
                     WHERE NOT (c.pk = 1 AND c.type = 'INTEGER'
                                AND 1 = (SELECT COUNT(*) FROM pragma_table_info(?1) WHERE pk > 0))",
                )
                .unwrap()
                .query_map(params![table], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let names = columns
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let new_row = |n: i64| {
                columns
                    .iter()
                    .map(|(name, kind)| match (name.as_str(), kind.as_str()) {
                        ("corrects", _) => "NULL".to_string(),
                        (_, "INTEGER") => n.to_string(),
                        _ => format!("'new-{n}'"),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let rows = || -> Vec<String> {
                let all = columns
                    .iter()
                    .map(|(n, _)| format!("quote({n})"))
                    .collect::<Vec<_>>()
                    .join("||'|'||");
                conn.prepare(&format!(
                    "SELECT rowid||'|'||{all} FROM {table} ORDER BY rowid"
                ))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
            };
            // Ordinary inserts, with and without an explicit unused rowid, are accepted.
            let before = rows();
            for sql in [
                format!("INSERT INTO {table} ({names}) VALUES ({})", new_row(9001)),
                format!("INSERT INTO {table} ({names}) VALUES ({})", new_row(9002)),
                format!(
                    "INSERT INTO {table} (rowid, {names}) VALUES (7000, {})",
                    new_row(9003)
                ),
                format!(
                    "INSERT INTO {table} (rowid, {names}) VALUES (0, {})",
                    new_row(9004)
                ),
                format!(
                    "INSERT INTO {table} (rowid, {names}) VALUES (-5, {})",
                    new_row(9005)
                ),
                format!("INSERT INTO {table} ({names}) VALUES ({})", new_row(9006)),
            ] {
                conn.execute(&sql, [])
                    .unwrap_or_else(|e| panic!("{table}: ordinary insert refused: {e}"));
            }
            let stored = rows();
            assert_eq!(stored.len(), before.len() + 6, "{table}");
            assert!(before.iter().all(|row| stored.contains(row)), "{table}");

            for recursive in ["OFF", "ON"] {
                conn.execute_batch(&format!("PRAGMA recursive_triggers = {recursive};"))
                    .unwrap();
                let mut attempts = vec![
                    // Same keys, no rowid: the declared primary key (or natural key) conflicts.
                    format!("INSERT OR REPLACE INTO {table} ({names}) SELECT {names} FROM {table} WHERE rowid = 7000"),
                    format!("INSERT INTO {table} ({names}) SELECT {names} FROM {table} WHERE rowid = 7000"),
                ];
                if [
                    "api_command_events",
                    "api_device_events",
                    "authorization_token_events",
                    "dispatch_leases",
                    "drawdown_peak_resets",
                    "entry_activation_events",
                    "equity_observations",
                    "exit_event_journal",
                    "job_admission_audit",
                    "kill_switch_events",
                    "order_broker_updates",
                    "order_events",
                    "position_close_events",
                    "position_reconciliation_events",
                    "position_stop_loss_changes",
                    "reconciliation_findings",
                    "strategy_exit_event_journal",
                    "team_lifecycle_events",
                ]
                .contains(&table.as_str())
                {
                    // The rowid is their only unique key, so an equal row is a new event.
                    attempts.clear();
                }
                for (alias, rowid) in [
                    ("rowid", 7000),
                    ("_rowid_", 7000),
                    ("oid", 7000),
                    ("rowid", 0),
                    ("rowid", -5),
                ] {
                    attempts.push(format!(
                        "INSERT OR REPLACE INTO {table} ({alias}, {names}) VALUES ({rowid}, {})",
                        new_row(9007)
                    ));
                }
                for sql in attempts {
                    let err = match conn.execute(&sql, []) {
                        Ok(_) => {
                            panic!("{table}: accepted with recursive_triggers {recursive}: {sql}")
                        }
                        Err(e) => e.to_string(),
                    };
                    assert_eq!(err, format!("{table} is append-only"), "{sql}");
                    assert_eq!(rows(), stored, "{table} changed: {sql}");
                }
            }
        }
    }
}

/// P0A-18-A3: `OR REPLACE` turns a NULL in a `NOT NULL DEFAULT` column into the default only after
/// the `BEFORE INSERT` trigger ran. `occurrence` is the only such key column, so a NULL there must
/// be compared as 1. Valid rows, also with a NULL or missing `occurrence`, are still stored.
#[test]
fn p0a18_null_occurrence_cannot_replace_a_stored_event() {
    let dir = TempDir::new("null-occurrence");
    let upgraded = dir.db();
    drop(migrated_store(&dir));
    let fresh = dir.0.join("fresh.sqlite");
    drop(SqliteMarketStore::open(&fresh).unwrap());

    for db in [&fresh, &upgraded] {
        let mut s = SqliteMarketStore::open(db).unwrap();
        let ca = p0a18_ca("2026-12-15T10:00:00Z");
        let (ts, q) = (p0a18_ts(None), p0a18_q(None));
        s.persist_ingestion(
            &provenance("run-null-occ"),
            &[],
            &[],
            &[],
            &[],
            &[ca.clone(), ca],
            &[ts.clone(), ts],
            &[q.clone(), q],
        )
        .unwrap();
        drop(s);

        let ext = Connection::open(db).unwrap();
        let defaults: Vec<(String, String, i64, String)> = ext
            .prepare(
                "SELECT DISTINCT t.tbl_name, c.name, c.\"notnull\", c.dflt_value
                 FROM sqlite_master t, pragma_index_list(t.tbl_name) i,
                      pragma_index_info(i.name) k, pragma_table_info(t.tbl_name) c
                 WHERE t.type = 'trigger' AND t.name LIKE '%_no_delete' AND i.\"unique\" = 1
                   AND c.name = k.name AND c.dflt_value IS NOT NULL
                 ORDER BY 1",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let expected = |table: &str| (table.to_string(), "occurrence".into(), 1, "1".to_string());
        assert_eq!(
            defaults,
            [
                expected("corporate_action_events"),
                expected("quarantine_records"),
                expected("trading_state_events"),
            ],
            "another key column has a default its trigger must know"
        );

        // One content column per table that gets a new value for the valid inserts.
        for (table, column) in [
            ("corporate_action_events", "subject"),
            ("trading_state_events", "isin"),
            ("quarantine_records", "detail"),
        ] {
            let names: Vec<String> = ext
                .prepare(
                    "SELECT name FROM pragma_table_info(?1) WHERE name NOT IN ('id', 'occurrence')",
                )
                .unwrap()
                .query_map(params![table], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let list = names.join(", ");
            let id: i64 = ext
                .query_row(
                    &format!("SELECT MAX(id) FROM {table} WHERE occurrence = 1"),
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let rows = || -> Vec<String> {
                let all = names
                    .iter()
                    .map(|n| format!("quote({n})"))
                    .collect::<Vec<_>>()
                    .join("||'|'||");
                ext.prepare(&format!(
                    "SELECT id||'|'||occurrence||'|'||{all} FROM {table} ORDER BY id"
                ))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
            };
            let stored = rows();
            for recursive in ["OFF", "ON"] {
                ext.execute_batch(&format!("PRAGMA recursive_triggers = {recursive};"))
                    .unwrap();
                for sql in [
                    format!("INSERT OR REPLACE INTO {table} ({list}, occurrence) SELECT {list}, NULL FROM {table} WHERE id = {id}"),
                    format!("INSERT OR REPLACE INTO {table} ({list}, occurrence) SELECT {list}, 1 FROM {table} WHERE id = {id}"),
                    format!("INSERT OR REPLACE INTO {table} ({list}, occurrence) SELECT {list}, 2 FROM {table} WHERE id = {id}"),
                    format!("INSERT OR REPLACE INTO {table} ({list}) SELECT {list} FROM {table} WHERE id = {id}"),
                    // The primary key alone: the content is new.
                    format!("INSERT OR REPLACE INTO {table} (id, {list}, occurrence) SELECT id, {list}, 77 FROM {table} WHERE id = {id}"),
                ] {
                    let err = match ext.execute(&sql, []) {
                        Ok(_) => panic!("accepted with recursive_triggers {recursive}: {sql}"),
                        Err(e) => e.to_string(),
                    };
                    assert_eq!(err, format!("{table} is append-only"), "{sql}");
                    assert_eq!(rows(), stored, "{table} changed: {sql}");
                }
            }
            // Valid rows: a third occurrence, and new content with NULL or no `occurrence`.
            let with = |value: &str| {
                names
                    .iter()
                    .map(|n| if n == column { value } else { n.as_str() })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            for sql in [
                format!("INSERT INTO {table} ({list}, occurrence) SELECT {list}, 3 FROM {table} WHERE id = {id}"),
                format!("INSERT OR REPLACE INTO {table} ({list}, occurrence) SELECT {}, NULL FROM {table} WHERE id = {id}", with("'new-1'")),
                format!("INSERT INTO {table} ({list}) SELECT {} FROM {table} WHERE id = {id}", with("'new-2'")),
            ] {
                assert_eq!(ext.execute(&sql, []).unwrap(), 1, "{sql}");
            }
            let after = rows();
            assert_eq!(after[..stored.len()], stored[..], "{table}");
            let occurrences: Vec<i64> = ext
                .prepare(&format!(
                    "SELECT occurrence FROM {table} ORDER BY id DESC LIMIT 3"
                ))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(occurrences, [1, 1, 3], "{table}");
        }
    }
}

/// P0A-18-A3: with only `occurrence` 1 stored, a NULL can conflict with nothing but that row, so
/// it must be compared as exactly 1. NULL and '' stay different contents for every key column.
#[test]
fn p0a18_event_triggers_compare_nulls_exactly() {
    let dir = TempDir::new("null-exact");
    drop(SqliteMarketStore::open(&dir.db()).unwrap());
    let ext = Connection::open(dir.db()).unwrap();
    ext.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA recursive_triggers = OFF;")
        .unwrap();
    for table in [
        "corporate_action_events",
        "trading_state_events",
        "quarantine_records",
    ] {
        let columns: Vec<(String, String, bool)> = ext
            .prepare(
                "SELECT name, type, \"notnull\" FROM pragma_table_info(?1)
                 WHERE name NOT IN ('id', 'occurrence')",
            )
            .unwrap()
            .query_map(params![table], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let names = columns
            .iter()
            .map(|(n, _, _)| n.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        // Every nullable column is NULL, except `empty`, which is ''.
        let insert = |verb: &str, empty: &str, occurrence: &str| {
            let values = columns
                .iter()
                .map(|(name, kind, required)| match (*required, kind.as_str()) {
                    _ if name == empty => "''",
                    (true, "INTEGER") => "1",
                    (true, _) => "'a'",
                    (false, _) => "NULL",
                })
                .collect::<Vec<_>>()
                .join(", ");
            ext.execute(
                &format!(
                    "{verb} INTO {table} ({names}, occurrence) VALUES ({values}, {occurrence})"
                ),
                [],
            )
            .map_err(|e| e.to_string())
        };
        let ids = || -> Vec<i64> {
            ext.prepare(&format!("SELECT id FROM {table} ORDER BY id"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let nullable = columns.iter().filter(|(_, _, required)| !required);
        for empty in std::iter::once("").chain(nullable.map(|(n, _, _)| n.as_str())) {
            assert_eq!(insert("INSERT", empty, "1"), Ok(1), "{table} '{empty}'");
            let stored = ids();
            assert_eq!(
                insert("INSERT OR REPLACE", empty, "NULL"),
                Err(format!("{table} is append-only")),
                "{table} '{empty}'"
            );
            assert_eq!(ids(), stored, "{table} '{empty}'");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn p0a21_new_bar(
    td: &str,
    basis: BarPriceBasis,
    boundary: &str,
    rule: &str,
    alg: &str,
    close: Decimal,
    hash: &str,
    obs_ids: Vec<i64>,
    received_at: &str,
    available_at: &str,
) -> crate::NewDerivedDailyBar {
    let d = NaiveDate::parse_from_str(td, "%Y-%m-%d").unwrap();
    crate::NewDerivedDailyBar {
        trade_date: d,
        period_start: d.and_hms_opt(0, 0, 0).unwrap().and_utc(),
        period_end: (d + chrono::Duration::days(1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc(),
        price_basis: basis,
        day_boundary_utc: boundary.to_string(),
        weekend_rule: rule.to_string(),
        algorithm_version: alg.to_string(),
        calendar_version: "exness_calendar_v0.3".to_string(),
        calendar_sha256: "cal-sha-1".to_string(),
        open: Some(close),
        high: Some(close),
        low: Some(close),
        close: Some(close),
        volume: Some(dec!(10)),
        volume_kind: Some(VolumeKind::Tick),
        null_reasons: vec![],
        data_quality: DataQuality::Fresh,
        quality_reason: None,
        input_bar_count: obs_ids.len(),
        expected_slot_count: 24,
        missing_hours_utc: vec![],
        gap_basis: None,
        input_hash_sha256: hash.to_string(),
        input_observation_ids: obs_ids,
        received_at: t(received_at),
        available_at: t(available_at),
    }
}

fn p0a21_seed_h1(
    store: &mut SqliteMarketStore,
    listing: &ListingId,
    hour: u32,
    close: Decimal,
    rec: &str,
) -> i64 {
    let d = NaiveDate::from_ymd_opt(2024, 6, 4).unwrap();
    let ps = d.and_hms_opt(hour, 0, 0).unwrap().and_utc();
    let pe = ps + chrono::Duration::hours(1);
    let mut b = intraday(close, DataQuality::Fresh, rec);
    b.listing_id = listing.clone();
    b.timestamps.valid_from = Some(ps);
    b.timestamps.valid_to = Some(pe);
    b.timestamps.available_at = Some(pe);
    let run_id = format!("r-{hour}-{close}-{rec}");
    page(store, &run_id, b).unwrap();
    store
        .conn
        .query_row("SELECT MAX(observation_id) FROM intraday_bars", [], |r| {
            r.get(0)
        })
        .unwrap()
}

/// P0A-21 criteria 2, 4, 6, 7 & M11: rerun without new inputs inserts 0 rows; late H1 or
/// correction appends a new version without overwriting v1; `as_of` hides the bar before close
/// and hides corrections before their `received_at`.
#[test]
fn p0a21_rerun_idempotent_late_h1_correction_and_as_of() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let lid = eurusd();
    let o1 = p0a21_seed_h1(&mut s, &lid, 0, dec!(1.10), "2024-06-05T00:00:00Z");
    let o2 = p0a21_seed_h1(&mut s, &lid, 1, dec!(1.11), "2024-06-05T00:00:00Z");

    let v1 = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.11),
        "hash-v1",
        vec![o1, o2],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    let out1 = s
        .persist_derived_daily_bars(&lid, &[vec![v1.clone()]], t("2024-06-05T01:00:00Z"))
        .unwrap();
    assert_eq!(out1.versions_inserted, 1);
    assert_eq!(out1.versions_corrected, 0);
    let d1 = s
        .derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
        )
        .unwrap();

    // Rerun identical input -> 0 new rows, digest unchanged (M11).
    let out_dup = s
        .persist_derived_daily_bars(&lid, &[vec![v1.clone()]], t("2024-06-06T00:00:00Z"))
        .unwrap();
    assert_eq!(out_dup.versions_inserted, 0);
    assert_eq!(out_dup.versions_corrected, 0);
    assert_eq!(out_dup.versions_unchanged, 1);
    assert_eq!(count(&s.conn, "derived_daily_bars"), 1);
    assert_eq!(
        s.derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
        )
        .unwrap(),
        d1
    );

    // Late H1 correction -> appended as v2 with corrects = v1.
    let o3 = p0a21_seed_h1(&mut s, &lid, 1, dec!(1.25), "2024-06-06T12:00:00Z");
    let v2 = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.25),
        "hash-v2",
        vec![o1, o3],
        "2024-06-06T12:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    let out2 = s
        .persist_derived_daily_bars(&lid, &[vec![v2.clone()]], t("2024-06-06T13:00:00Z"))
        .unwrap();
    assert_eq!(out2.versions_inserted, 0);
    assert_eq!(out2.versions_corrected, 1);
    assert_eq!(count(&s.conn, "derived_daily_bars"), 2);

    // Re-run with same late head -> 0 new rows.
    let out3 = s
        .persist_derived_daily_bars(&lid, &[vec![v2]], t("2024-06-07T00:00:00Z"))
        .unwrap();
    assert_eq!(out3.versions_inserted, 0);
    assert_eq!(out3.versions_corrected, 0);
    assert_eq!(out3.versions_unchanged, 1);

    // as_of before close -> empty; at close -> v1; before correction -> v1; at correction -> v2.
    let before = s
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
            t("2024-06-04T23:59:59Z"),
        )
        .unwrap();
    assert!(before.is_empty());
    let at_close = s
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
            t("2024-06-05T00:00:00Z"),
        )
        .unwrap();
    assert_eq!(at_close.len(), 1);
    assert_eq!(at_close[0].close, Some(dec!(1.11)));
    assert_eq!(at_close[0].input_observation_ids, vec![o1, o2]);

    let after_corr = s
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
            t("2024-06-06T12:00:00Z"),
        )
        .unwrap();
    assert_eq!(after_corr.len(), 1);
    assert_eq!(after_corr[0].close, Some(dec!(1.25)));
    assert_eq!(after_corr[0].input_observation_ids, vec![o1, o3]);
}

/// P0A-21 M10: two independent DBs with different `observation_id`s produce identical canonical digests.
#[test]
fn p0a21_two_independent_dbs_with_different_observation_ids_match_digest() {
    let mut s1 = SqliteMarketStore::open_in_memory().unwrap();
    let mut s2 = SqliteMarketStore::open_in_memory().unwrap();
    let lid = eurusd();
    // Advance observation_id in s2 by inserting a dummy unrelated bar first.
    let _dummy = p0a21_seed_h1(&mut s2, &lid, 5, dec!(9.99), "2024-06-05T00:00:00Z");
    let o1 = p0a21_seed_h1(&mut s1, &lid, 0, dec!(1.10), "2024-06-05T00:00:00Z");
    let o2 = p0a21_seed_h1(&mut s2, &lid, 0, dec!(1.10), "2024-06-05T00:00:00Z");
    assert_ne!(o1, o2);

    let b1 = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.10),
        "same-content-hash",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    let b2 = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.10),
        "same-content-hash",
        vec![o2],
        "2024-06-06T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    s1.persist_derived_daily_bars(&lid, &[vec![b1]], t("2024-06-05T01:00:00Z"))
        .unwrap();
    s2.persist_derived_daily_bars(&lid, &[vec![b2]], t("2024-06-07T01:00:00Z"))
        .unwrap();
    assert_eq!(
        s1.derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
        )
        .unwrap(),
        s2.derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "cal-sha-1",
        )
        .unwrap()
    );
}

/// P0A-21 M15: each of the 6 columns of `idx_derived_daily_bars_first` must keep rows distinct,
/// and attempting to insert a duplicate first version matching all 6 columns must fail.
#[test]
fn p0a21_every_first_key_column_separates_rows() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let lid1 = eurusd();
    let o1 = p0a21_seed_h1(&mut s, &lid1, 0, dec!(1.10), "2024-06-05T00:00:00Z");
    let lid2 = ListingId::new("exness:EXNESS:GBPUSD").unwrap();
    let mut reg2 = registration();
    reg2.instrument.canonical_instrument_id = CanonicalInstrumentId::new("FX:GBPUSD").unwrap();
    reg2.listing.listing_id = lid2.clone();
    reg2.listing.canonical_instrument_id = reg2.instrument.canonical_instrument_id.clone();
    reg2.listing.symbol = Symbol::new("GBPUSD").unwrap();
    let d = NaiveDate::from_ymd_opt(2024, 6, 4).unwrap();
    let ps = d.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let pe = ps + chrono::Duration::hours(1);
    let mut b2 = intraday(dec!(1.20), DataQuality::Fresh, "2024-06-05T00:00:00Z");
    b2.listing_id = lid2.clone();
    b2.timestamps.valid_from = Some(ps);
    b2.timestamps.valid_to = Some(pe);
    b2.timestamps.available_at = Some(pe);
    s.persist_intraday_page(
        "r-gbpusd",
        "pv",
        DataOriginClass::ReconstructedHistorical,
        t("2026-12-20T00:00:00Z"),
        &artifact("r-gbpusd"),
        &reg2,
        "H1",
        &[b2],
        &[],
        None,
    )
    .unwrap();
    let o2: i64 = s
        .conn
        .query_row("SELECT MAX(observation_id) FROM intraday_bars", [], |r| {
            r.get(0)
        })
        .unwrap();

    let base = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.10),
        "h-base",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    s.persist_derived_daily_bars(&lid1, &[vec![base.clone()]], t("2024-06-05T01:00:00Z"))
        .unwrap();

    // Differ each of the 6 key columns one at a time -> each must insert a distinct v1 row.
    let variants = [
        (lid2, base.clone(), o2),
        (
            lid1.clone(),
            p0a21_new_bar(
                "2024-06-05",
                BarPriceBasis::Bid,
                "00:00",
                "merge_sunday_into_monday",
                "derived_daily_h1_v1",
                dec!(1.10),
                "h-td",
                vec![o1],
                "2024-06-06T00:00:00Z",
                "2024-06-06T00:00:00Z",
            ),
            o1,
        ),
        (
            lid1.clone(),
            p0a21_new_bar(
                "2024-06-04",
                BarPriceBasis::Ask,
                "00:00",
                "merge_sunday_into_monday",
                "derived_daily_h1_v1",
                dec!(1.10),
                "h-basis",
                vec![o1],
                "2024-06-05T00:00:00Z",
                "2024-06-05T00:00:00Z",
            ),
            o1,
        ),
        (
            lid1.clone(),
            p0a21_new_bar(
                "2024-06-04",
                BarPriceBasis::Bid,
                "01:00",
                "merge_sunday_into_monday",
                "derived_daily_h1_v1",
                dec!(1.10),
                "h-boundary",
                vec![o1],
                "2024-06-05T01:00:00Z",
                "2024-06-05T01:00:00Z",
            ),
            o1,
        ),
        (
            lid1.clone(),
            p0a21_new_bar(
                "2024-06-04",
                BarPriceBasis::Bid,
                "00:00",
                "calendar_day",
                "derived_daily_h1_v1",
                dec!(1.10),
                "h-rule",
                vec![o1],
                "2024-06-05T00:00:00Z",
                "2024-06-05T00:00:00Z",
            ),
            o1,
        ),
        (
            lid1.clone(),
            p0a21_new_bar(
                "2024-06-04",
                BarPriceBasis::Bid,
                "00:00",
                "merge_sunday_into_monday",
                "derived_daily_h1_v2",
                dec!(1.10),
                "h-alg",
                vec![o1],
                "2024-06-05T00:00:00Z",
                "2024-06-05T00:00:00Z",
            ),
            o1,
        ),
        (
            lid1.clone(),
            {
                let mut b = p0a21_new_bar(
                    "2024-06-04",
                    BarPriceBasis::Bid,
                    "00:00",
                    "merge_sunday_into_monday",
                    "derived_daily_h1_v1",
                    dec!(1.10),
                    "h-cal-sha",
                    vec![o1],
                    "2024-06-05T00:00:00Z",
                    "2024-06-05T00:00:00Z",
                );
                b.calendar_sha256 = "cal-sha-2".to_string();
                b
            },
            o1,
        ),
    ];
    for (lid, bar, _) in variants {
        let out = s
            .persist_derived_daily_bars(&lid, &[vec![bar]], t("2024-06-06T01:00:00Z"))
            .unwrap();
        assert_eq!(out.versions_inserted, 1);
    }
    assert_eq!(count(&s.conn, "derived_daily_bars"), 8);

    // Direct SQL duplicate of `base` v1 (exact same 7 key columns, corrects = NULL) must fail.
    let err = s
        .conn
        .execute(
            "INSERT INTO derived_daily_bars
             (listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              calendar_version, calendar_sha256,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES (?1, '2024-06-04', '2024-06-04T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z',
                     'bid', '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     'exness_calendar_v0.3', 'cal-sha-1',
                     '1', '1', '1', '1', '1', 'tick', '[]', 'FRESH', NULL, 1, 24, '[]', NULL, 'h-dup',
                     '2024-06-05T00:00:00Z', '2024-06-05T00:00:00Z', '2024-06-05T00:00:00Z')",
            params![lid1.as_str()],
        )
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("append-only"),
        "expected append-only rejection: {err}"
    );
}

/// P0A-21 Section 9C: upgrading a populated v13 DB preserves every row; failing migration 14
/// mid-way rolls back cleanly to v13.
#[test]
fn p0a21_migration_0014_upgrades_v13_without_loss_and_rolls_back_on_failure() {
    let dir = TempDir::new("mig-0014");
    let db = dir.db();
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();
        migrations::migrate(&mut conn, &migrations::MIGRATIONS[..13]).unwrap();
        conn.execute_batch(
            "INSERT INTO ingestion_runs VALUES ('r13','v','ReconstructedHistorical','2026-12-20T00:00:00Z',0,'','[]');
             INSERT INTO providers (provider_id) VALUES ('exness');
             INSERT INTO venues (venue_id) VALUES ('EXNESS');
             INSERT INTO canonical_instruments (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES ('FX:EURUSD', 'forex', NULL, NULL, '[]');
             INSERT INTO listings (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment, price_currency, settlement_currency, contract_type, source_product)
             VALUES ('exness:EXNESS:EURUSD', 'FX:EURUSD', 'EXNESS', 'exness', 'EURUSD', '', 'USD', 'USD', 'cfd', 'bars_h1');
             INSERT INTO raw_artifacts VALUES ('art13', 'r13', 'exness', 'bars_h1', 'f', 1, '00', 'ReconstructedHistorical', '1', '2026-12-20T00:00:00Z', '[]');
             INSERT INTO intraday_bars
             (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
              period_start, period_end, price_basis, open, high, low, close, data_quality,
              raw_run_id, raw_artifact_id, received_at, source_product)
             VALUES ('exness:EXNESS:EURUSD', 'FX:EURUSD', 'exness', 'EXNESS', 'EURUSD', 'H1',
                     '2024-06-04T00:00:00.000000Z', '2024-06-04T01:00:00.000000Z', 'bid',
                     '1.1', '1.2', '1.0', '1.15', 'FRESH', 'r13', 'art13',
                     '2024-06-04T01:00:00.000000Z', 'bars_h1');",
        )
        .unwrap();

        let mut bad = migrations::MIGRATIONS[..13].to_vec();
        bad.push(migrations::Migration {
            version: 14,
            name: "derived_daily_bars",
            sql: "CREATE TABLE derived_daily_bars (id INTEGER PRIMARY KEY);
                  SELECT * FROM intentionally_missing_table_to_force_rollback;",
        });
        assert!(migrations::migrate(&mut conn, &bad).is_err());
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 13, "failed migration 14 must leave DB at v13");
        assert!(!migrations::table_exists(&conn, "derived_daily_bars").unwrap());
        assert_eq!(count(&conn, "intraday_bars"), 1);
    }

    let store = SqliteMarketStore::open(&db).unwrap();
    let max_v: i64 = store
        .conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(max_v, 23);
    assert_eq!(count(&store.conn, "intraday_bars"), 1);
    assert_eq!(count(&store.conn, "derived_daily_bars"), 0);
    assert_eq!(count(&store.conn, "derived_daily_bar_inputs"), 0);
}

/// P0A-24 Criterion 8 (M5): upgrading a populated schema-14 DB preserves every row and `corrects`
/// link, stamps `unknown` calendar sentinels and `NULL` `quality_reason`, never returns those rows
/// for any known calendar SHA or `not_applicable`, keeps FK/integrity clean, and rolls back cleanly
/// if migration 15 fails mid-way.
#[test]
fn p0a24_migration_0015_upgrades_populated_v14_with_corrections_and_rolls_back_on_failure() {
    let dir = TempDir::new("mig-0015");
    let db = dir.db();
    let v1_id: i64;
    let v2_id: i64;
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();
        migrations::migrate(&mut conn, &migrations::MIGRATIONS[..14]).unwrap();
        conn.execute_batch(
            "INSERT INTO ingestion_runs VALUES ('r14','v','ReconstructedHistorical','2026-12-20T00:00:00Z',0,'','[]');
             INSERT INTO providers (provider_id) VALUES ('exness');
             INSERT INTO venues (venue_id) VALUES ('EXNESS');
             INSERT INTO canonical_instruments (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES ('FX:EURUSD', 'forex', NULL, NULL, '[]');
             INSERT INTO listings (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment, price_currency, settlement_currency, contract_type, source_product)
             VALUES ('exness:EXNESS:EURUSD', 'FX:EURUSD', 'EXNESS', 'exness', 'EURUSD', '', 'USD', 'USD', 'cfd', 'bars_h1');
             INSERT INTO raw_artifacts VALUES ('art14', 'r14', 'exness', 'bars_h1', 'f', 1, '00', 'ReconstructedHistorical', '1', '2026-12-20T00:00:00Z', '[]');
             INSERT INTO intraday_bars
             (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
              period_start, period_end, price_basis, open, high, low, close, data_quality,
              raw_run_id, raw_artifact_id, received_at, source_product)
             VALUES ('exness:EXNESS:EURUSD', 'FX:EURUSD', 'exness', 'EXNESS', 'EURUSD', 'H1',
                     '2024-06-04T00:00:00.000000Z', '2024-06-04T01:00:00.000000Z', 'bid',
                     '1.1', '1.2', '1.0', '1.15', 'FRESH', 'r14', 'art14',
                     '2024-06-04T01:00:00.000000Z', 'bars_h1');
             INSERT INTO derived_daily_bars
             (listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES ('exness:EXNESS:EURUSD', '2024-06-04',
                     '2024-06-04T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z', 'bid',
                     '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     '1.1', '1.2', '1.0', '1.15', '10', 'tick', '[]',
                     'GAP', 1, 24, '[\"2024-06-04T01:00:00.000000Z\"]', NULL, 'h14-v1',
                     '2024-06-05T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z');",
        )
        .unwrap();
        let obs_id: i64 = conn
            .query_row("SELECT MIN(observation_id) FROM intraday_bars", [], |r| {
                r.get(0)
            })
            .unwrap();
        v1_id = conn
            .query_row(
                "SELECT MIN(derived_bar_id) FROM derived_daily_bars",
                [],
                |r| r.get(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO derived_daily_bars
             (corrects, listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES (?1, 'exness:EXNESS:EURUSD', '2024-06-04',
                     '2024-06-04T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z', 'bid',
                     '00:00', 'merge_sunday_into_monday', 'derived_daily_h1_v1',
                     '1.1', '1.35', '1.0', '1.25', '12', 'tick', '[]',
                     'FRESH', 2, 24, '[]', NULL, 'h14-v2',
                     '2024-06-06T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z', '2024-06-06T00:00:00.000000Z')",
            params![v1_id],
        )
        .unwrap();
        v2_id = conn
            .query_row(
                "SELECT MAX(derived_bar_id) FROM derived_daily_bars",
                [],
                |r| r.get(0),
            )
            .unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO derived_daily_bar_inputs (derived_bar_id, input_observation_id) VALUES ({v1_id}, {obs_id});
             INSERT INTO derived_daily_bar_inputs (derived_bar_id, input_observation_id) VALUES ({v2_id}, {obs_id});"
        ))
        .unwrap();

        let mut bad = migrations::MIGRATIONS[..14].to_vec();
        bad.push(migrations::Migration {
            version: 15,
            name: "derived_daily_bar_versions",
            sql: "CREATE TABLE derived_daily_bars_new (id INTEGER PRIMARY KEY);
                  SELECT * FROM intentionally_missing_table_to_force_rollback;",
        });
        assert!(migrations::migrate(&mut conn, &bad).is_err());
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 14, "failed migration 15 must leave DB at v14");
        assert!(!migrations::table_exists(&conn, "derived_daily_bars_new").unwrap());
        assert_eq!(count(&conn, "derived_daily_bars"), 2);
        assert_eq!(count(&conn, "derived_daily_bar_inputs"), 2);
    }

    let mut store = SqliteMarketStore::open(&db).unwrap();
    let max_v: i64 = store
        .conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(max_v, 23);
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());
    assert_eq!(count(&store.conn, "derived_daily_bars"), 2);
    assert_eq!(count(&store.conn, "derived_daily_bar_inputs"), 2);

    let migrated: Vec<_> = store
        .conn
        .prepare(
            "SELECT derived_bar_id, corrects, calendar_version, calendar_sha256, quality_reason, close, data_quality
             FROM derived_daily_bars ORDER BY derived_bar_id ASC",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                (
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ),
                (
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ),
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        migrated,
        vec![
            (
                (v1_id, None, "unknown".to_string(), "unknown".to_string()),
                (None, "1.15".to_string(), "GAP".to_string()),
            ),
            (
                (
                    v2_id,
                    Some(v1_id),
                    "unknown".to_string(),
                    "unknown".to_string(),
                ),
                (None, "1.25".to_string(), "FRESH".to_string()),
            ),
        ]
    );

    let lid = eurusd();
    // Never returned for known calendar SHA or not_applicable.
    assert!(store
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "known-cal-sha",
        )
        .unwrap()
        .is_empty());
    assert!(store
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            crate::DERIVED_CALENDAR_NOT_APPLICABLE,
        )
        .unwrap()
        .is_empty());
    assert!(store
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            "known-cal-sha",
            t("2026-12-20T00:00:00Z"),
        )
        .unwrap()
        .is_empty());
    // Explicit query with `unknown` still sees the migrated chain.
    let unk = store
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v1",
            crate::DERIVED_CALENDAR_UNKNOWN,
        )
        .unwrap();
    assert_eq!(unk.len(), 1);
    assert_eq!(unk[0].close, Some(dec!(1.25)));
    assert_eq!(unk[0].input_bar_count, 2);

    // Post-migration autoincrement insert with a known calendar works cleanly.
    let obs_id = p0a21_seed_h1(&mut store, &lid, 2, dec!(1.40), "2024-06-05T00:00:00Z");
    let new_bar = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v1",
        dec!(1.40),
        "h15-known",
        vec![obs_id],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    let out = store
        .persist_derived_daily_bars(&lid, &[vec![new_bar]], t("2024-06-05T01:00:00Z"))
        .unwrap();
    assert_eq!(out.versions_inserted, 1);
    assert_eq!(count(&store.conn, "derived_daily_bars"), 3);
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());
}

/// P0A-24 Criteria 3, 4, 12 (M4, M6): empty `calendar_sha256` rejected, crypto `not_applicable`
/// duplicate rejected, and `INVALID` ↔ `quality_reason` / calendar sentinel CHECK constraints hold.
#[test]
fn p0a24_calendar_and_quality_constraints() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let lid = eurusd();
    let o1 = p0a21_seed_h1(&mut s, &lid, 0, dec!(1.10), "2024-06-05T00:00:00Z");

    // Empty calendar_sha256 fails on every reader.
    assert!(s
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            ""
        )
        .is_err());
    assert!(s
        .load_derived_daily_bars_as_of(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            "   ",
            t("2024-06-06T00:00:00Z"),
        )
        .is_err());
    assert!(s
        .derived_daily_bars_canonical_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            ""
        )
        .is_err());
    assert!(s
        .derived_daily_bars_full_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            ""
        )
        .is_err());
    assert!(s
        .derived_daily_bars_market_data_digest(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            ""
        )
        .is_err());

    // INVALID without reason rejected; FRESH with reason rejected; sentinel mismatch rejected.
    let mut bad_invalid = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v2",
        dec!(1.10),
        "h-bad-inv",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    bad_invalid.data_quality = DataQuality::Invalid;
    bad_invalid.quality_reason = None;
    assert!(s
        .persist_derived_daily_bars(&lid, &[vec![bad_invalid]], t("2024-06-05T01:00:00Z"))
        .is_err());

    let mut bad_fresh = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v2",
        dec!(1.10),
        "h-bad-fresh",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    bad_fresh.quality_reason = Some("received_order_untrusted".to_string());
    assert!(s
        .persist_derived_daily_bars(&lid, &[vec![bad_fresh]], t("2024-06-05T01:00:00Z"))
        .is_err());

    let mut bad_sentinel = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v2",
        dec!(1.10),
        "h-bad-sent",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    bad_sentinel.calendar_version = crate::DERIVED_CALENDAR_NOT_APPLICABLE.to_string();
    assert!(s
        .persist_derived_daily_bars(&lid, &[vec![bad_sentinel]], t("2024-06-05T01:00:00Z"))
        .is_err());

    // Crypto not_applicable duplicate rejected directly at SQL level (M6).
    let mut crypto = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "calendar_day",
        "derived_daily_h1_v2",
        dec!(1.10),
        "h-crypto",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    crypto.calendar_version = crate::DERIVED_CALENDAR_NOT_APPLICABLE.to_string();
    crypto.calendar_sha256 = crate::DERIVED_CALENDAR_NOT_APPLICABLE.to_string();
    let out = s
        .persist_derived_daily_bars(&lid, &[vec![crypto]], t("2024-06-05T01:00:00Z"))
        .unwrap();
    assert_eq!(out.versions_inserted, 1);

    let dup_err = s
        .conn
        .execute(
            "INSERT INTO derived_daily_bars
             (listing_id, trade_date, period_start, period_end, price_basis,
              day_boundary_utc, weekend_rule, algorithm_version,
              calendar_version, calendar_sha256,
              open, high, low, close, volume, volume_kind, null_reasons_json,
              data_quality, quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
              gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
             VALUES (?1, '2024-06-04', '2024-06-04T00:00:00.000000Z', '2024-06-05T00:00:00.000000Z',
                     'bid', '00:00', 'calendar_day', 'derived_daily_h1_v2',
                     'not_applicable', 'not_applicable',
                     '1', '1', '1', '1', '1', 'tick', '[]', 'FRESH', NULL, 1, 24, '[]', NULL, 'h-crypto-dup',
                     '2024-06-05T00:00:00Z', '2024-06-05T00:00:00Z', '2024-06-05T00:00:00Z')",
            params![lid.as_str()],
        )
        .unwrap_err()
        .to_string();
    assert!(
        dup_err.contains("append-only"),
        "expected append-only rejection: {dup_err}"
    );

    // The table itself enforces the label and calendar rules, not only the Rust writer. Copies of
    // the stored row differ from it in one field each; the first copy proves the INSERT is valid.
    let copy = |date: &str, cal: &str, quality: &str, reason: &str| {
        s.conn.execute(
            &format!(
                "INSERT INTO derived_daily_bars
                 (listing_id, trade_date, period_start, period_end, price_basis,
                  day_boundary_utc, weekend_rule, algorithm_version,
                  calendar_version, calendar_sha256, null_reasons_json, data_quality,
                  quality_reason, input_bar_count, expected_slot_count, missing_hours_json,
                  input_hash_sha256, received_at, available_at, recorded_at)
                 SELECT listing_id, '{date}', period_start, period_end, price_basis,
                        day_boundary_utc, weekend_rule, algorithm_version,
                        {cal}, calendar_sha256, null_reasons_json, {quality},
                        {reason}, input_bar_count, expected_slot_count, missing_hours_json,
                        input_hash_sha256, received_at, available_at, recorded_at
                 FROM derived_daily_bars WHERE trade_date = '2024-06-04'"
            ),
            [],
        )
    };
    let reason = "'received_order_untrusted'";
    assert_eq!(
        copy("2024-07-01", "calendar_version", "'INVALID'", reason).unwrap(),
        1
    );
    for (cal, quality, reason) in [
        ("calendar_version", "'INVALID'", "NULL"),
        ("calendar_version", "'INVALID'", "' '"),
        ("calendar_version", "'FRESH'", reason),
        ("calendar_version", "'GAP'", reason),
        ("calendar_version", "'STALE'", "NULL"),
        ("'exness_calendar_v0.3'", "'FRESH'", "NULL"),
        ("'unknown'", "'FRESH'", "NULL"),
        ("''", "'FRESH'", "NULL"),
    ] {
        let err = copy("2024-07-02", cal, quality, reason)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("CHECK constraint failed"),
            "{cal} {quality} {reason}: {err}"
        );
    }

    // Label-only version change (same input_hash_sha256) is persisted as a new version (M17).
    let mut v1 = p0a21_new_bar(
        "2024-06-04",
        BarPriceBasis::Bid,
        "00:00",
        "merge_sunday_into_monday",
        "derived_daily_h1_v2",
        dec!(1.10),
        "same-hash",
        vec![o1],
        "2024-06-05T00:00:00Z",
        "2024-06-05T00:00:00Z",
    );
    v1.data_quality = DataQuality::Fresh;
    let mut v2 = v1.clone();
    v2.data_quality = DataQuality::Invalid;
    v2.quality_reason = Some("received_order_untrusted".to_string());
    v2.received_at = t("2024-06-06T00:00:00Z");
    let out = s
        .persist_derived_daily_bars(&lid, &[vec![v1, v2]], t("2024-06-06T01:00:00Z"))
        .unwrap();
    assert_eq!(out.versions_inserted, 1);
    assert_eq!(out.versions_corrected, 1);
    let latest = s
        .load_derived_daily_bars(
            &lid,
            "00:00",
            "merge_sunday_into_monday",
            "derived_daily_h1_v2",
            "cal-sha-1",
        )
        .unwrap();
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].data_quality, DataQuality::Invalid);
    assert_eq!(
        latest[0].quality_reason.as_deref(),
        Some("received_order_untrusted")
    );
    assert!(latest[0].has_data_quality_block());
}

/// Helper: computes a deterministic per-table snapshot (row count + SHA-256 of every row) for all
/// existing user tables in `conn` (excluding `schema_migrations` and `sqlite_%`).
fn snapshot_all_user_tables(conn: &Connection) -> BTreeMap<String, (i64, String)> {
    let tables: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> 'schema_migrations'
                 ORDER BY name ASC",
            )
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let mut out = BTreeMap::new();
    for tbl in tables {
        let sql = format!("SELECT * FROM \"{tbl}\" ORDER BY rowid ASC");
        let mut stmt = conn.prepare(&sql).unwrap();
        let col_count = stmt.column_count();
        let mut hasher = Sha256::new();
        let mut row_count = 0i64;
        let mut rows = stmt.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            row_count += 1;
            for i in 0..col_count {
                let v = row.get_ref(i).unwrap();
                match v {
                    rusqlite::types::ValueRef::Null => hasher.update(b"N|"),
                    rusqlite::types::ValueRef::Integer(n) => {
                        hasher.update(format!("I:{n}|").as_bytes())
                    }
                    rusqlite::types::ValueRef::Real(f) => {
                        hasher.update(format!("R:{f:?}|").as_bytes())
                    }
                    rusqlite::types::ValueRef::Text(b) => {
                        hasher.update(format!("T:{}:", b.len()).as_bytes());
                        hasher.update(b);
                        hasher.update(b"|");
                    }
                    rusqlite::types::ValueRef::Blob(b) => {
                        hasher.update(format!("B:{}:", b.len()).as_bytes());
                        hasher.update(b);
                        hasher.update(b"|");
                    }
                }
            }
            hasher.update(b"\n");
        }
        out.insert(tbl, (row_count, hex::encode(hasher.finalize())));
    }
    out
}

/// P0B-16 PoC (Bab 8 & Criterion 1): upgrading a populated schema-15 database containing BEI,
/// SAKSI, and legacy Option A EWMAC synthetic data preserves every single legacy table bit-for-bit,
/// and an injected failure mid-migration rolls back completely leaving the DB intact at v15.
#[test]
fn poc_p0b16_upgrade_v15_to_v16_and_rollback_on_failure() {
    let dir = TempDir::new("poc-mig-0016");
    let db = dir.db();
    let before_snap: BTreeMap<String, (i64, String)>;
    let new_tables = [
        "strategy_trials",
        "strategy_runs",
        "strategy_run_outcomes",
        "strategy_decisions",
        "strategy_account_decisions",
        "strategy_exit_events",
        "strategy_exit_event_journal",
        "strategy_exit_event_failures",
    ];

    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA recursive_triggers = ON;",
        )
        .unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..15]).unwrap();
        assert_eq!(applied, (1..=15).collect::<Vec<_>>());

        // 1. Seed BEI + SAKSI + legacy exit_events + EWMAC Option A job_reports data at schema v15.
        conn.execute_batch(
            "INSERT INTO ingestion_runs
                (run_id, pipeline_version, origin_class, started_at, artifact_count,
                 canonical_digest_sha256, limitations_json)
             VALUES
                ('run-bei-1', 'v1', 'official_schema_sample', '2026-12-20T00:00:00.000000Z', 1, 'd-bei', '[]'),
                ('run-fx-synth-1', 'v1', 'synthetic_fixture', '2026-12-20T00:00:00.000000Z', 1, 'd-fx', '[]');

             INSERT INTO raw_artifacts
                (run_id, artifact_id, provider, source_product, file_name, file_size_bytes,
                 sha256_hex, origin_class, schema_version, received_at, limitations_json)
             VALUES
                ('run-bei-1', 'art-bei-1', 'bei', 'daily', 'bei.csv', 100, 'a1', 'official_schema_sample', '1', '2026-12-20T00:00:00.000000Z', '[]'),
                ('run-fx-synth-1', 'art-fx-1', 'exness', 'bars_h1', 'fx.json', 100, 'a2', 'synthetic_fixture', '1', '2026-12-20T00:00:00.000000Z', '[]');

             INSERT INTO venues (venue_id) VALUES ('IDX'), ('EXNESS');
             INSERT INTO providers (provider_id) VALUES ('bei'), ('exness');

             INSERT INTO canonical_instruments (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES
                ('equity:ID:BBCA', 'equity', NULL, NULL, '[]'),
                ('forex:EURUSD', 'forex', NULL, NULL, '[]');

             INSERT INTO listings
                (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment,
                 price_currency, settlement_currency, contract_type, source_product)
             VALUES
                ('bei:IDX:BBCA:MB', 'equity:ID:BBCA', 'IDX', 'bei', 'BBCA', 'main_board', 'IDR', 'IDR', 'spot', 'daily'),
                ('exness:EXNESS:EURUSD', 'forex:EURUSD', 'EXNESS', 'exness', 'EURUSD', '', 'USD', 'USD', 'cfd', 'bars_h1');

             INSERT INTO daily_bars
                (listing_id, symbol, venue_segment, trade_date, close, adjustment_basis,
                 data_quality, source_product, source_file, received_at, recorded_at)
             VALUES
                ('bei:IDX:BBCA:MB', 'BBCA', 'main_board', '2021-01-18', '34000', 'raw_unadjusted',
                 'FRESH', 'daily', 'bei.csv', '2026-12-20T00:00:00.000000Z', '2026-12-20T00:00:00.000000Z');

             INSERT INTO evaluated_research_records
                (signal_id, decision_date, listing_id, symbol, venue_segment, engine_version,
                 pattern_id, pattern_version, profile_version, research_decision, risk_decision,
                 event_decision, eligible_for_saksi_primary, counterfactual_eligible,
                 planned_risk_idr, stressed_risk_idr, allocated_capital_idr, net_tp_idr, net_rr, payload_json)
             VALUES
                ('idx-sig-1', '2021-01-18', 'bei:IDX:BBCA:MB', 'BBCA', 'main_board', 'eng-1',
                 'pat-1', 'v1', 'prof-1', 'SIGNAL_CANDIDATE', 'ALLOW', 'CLEAR', 1, 0,
                 '1000000', '1200000', '3400000', '2000000', '2', '{\"signal_id\":\"idx-sig-1\"}');

             INSERT INTO research_decision_records
                (record_id, signal_id, research_decision, risk_decision, event_decision,
                 payload_json, payload_hash_sha256, recorded_at)
             VALUES
                ('rec-idx-1', 'idx-sig-1', 'SIGNAL_CANDIDATE', 'ALLOW', 'CLEAR',
                 '{\"signal_id\":\"idx-sig-1\"}', 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', '2026-12-20T00:00:00.000000Z');

             INSERT INTO saksi_runs
                (run_id, simulator_version, engine_version, rules_version, cost_model_version,
                 data_origin_class, golden_replay_digest_sha256, manifest_json, report_json)
             VALUES
                ('saksi-run-1', 'sim-1', 'eng-1', 'rules-1', 'cost-1', 'official_schema_sample',
                 'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc', '{}', '{}');

             INSERT INTO saksi_evidence_ledger
                (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol, venue_segment,
                 decision_date, outcome, is_ambiguous, exposure_retained_while_suspended, lots, shares,
                 gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr,
                 actual_simulated_risk_idr, bars_held, pre_signal_json, payload_json, decision_record_id)
             VALUES
                ('saksi-run-1', 'idx-sig-1', 'primary_portfolio_constrained', 'closed_tp',
                 'bei:IDX:BBCA:MB', 'BBCA', 'main_board', '2021-01-18', 'tp_hit', 0, 0, 1, 100,
                 '200000', '10000', '190000', '1000000', '1000000', 5, '{}', '{}', 'rec-idx-1');

             INSERT INTO exit_events
                (signal_id, event_seq, event_id, contract_version, issued_at, valid_until,
                 reason, event_json, payload_hash_sha256, received_at)
             VALUES
                ('idx-sig-1', 1, 'evt-idx-1', 'exit-event-v1', '2021-01-19T00:00:00.000000Z',
                 '2021-01-25T00:00:00.000000Z', 'legacy exit', '{}',
                 'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd', '2021-01-19T00:00:00.000000Z');

             INSERT INTO intraday_bars
                (listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe,
                 period_start, period_end, price_basis, open, high, low, close, volume, volume_kind,
                 data_quality, raw_run_id, raw_artifact_id, received_at, available_at, recorded_at, source_product)
             VALUES
                ('exness:EXNESS:EURUSD', 'forex:EURUSD', 'exness', 'EXNESS', 'EURUSD', 'H1',
                 '2025-01-02T00:00:00.000000Z', '2025-01-02T01:00:00.000000Z', 'bid',
                 '1.1', '1.11', '1.09', '1.105', '10', 'tick',
                 'FRESH', 'run-fx-synth-1', 'art-fx-1', '2025-01-02T01:00:00.000000Z',
                 '2025-01-02T01:00:00.000000Z', '2025-01-02T01:00:00.000000Z', 'bars_h1');

             INSERT INTO jobs
                (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                 idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                 max_attempts, attempt_count, status, result_ref)
             VALUES
                ('job-ewmac-opt-a', 'run_ewmac_strategy', 'job-contract-v2', '{}', 0, '[]',
                 'idem-opt-a', 'eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee',
                 '{}', '2026-12-28T00:00:00.000000Z', 60, 1, 1, 'SUCCEEDED', 'rep-opt-a');

             INSERT INTO job_attempts
                (job_id, attempt_number, started_at, finished_at, outcome, result_ref)
             VALUES
                ('job-ewmac-opt-a', 1, '2026-12-28T00:00:00.000000Z', '2026-12-28T00:00:05.000000Z',
                 'SUCCEEDED', 'rep-opt-a');

             INSERT INTO job_reports
                (report_id, job_id, producer, schema_version, scope_json, generated_at,
                 decision_time, findings_json, supporting_evidence_json, opposing_evidence_json,
                 limitations_json, source_refs_json, reason, payload_hash_sha256, report_json)
             VALUES
                ('rep-opt-a', 'job-ewmac-opt-a', 'aiges-worker-ewmac-v0.1.0', 'report-v1', '{}',
                 '2026-12-28T00:00:05.000000Z', '2025-01-24T00:00:00.000000Z',
                 '[\"EWMAC_REPORT_PAYLOAD_V1:{\\\"storage_profile\\\":\\\"demo_synthetic_v1\\\"}\"]',
                 '[]', '[]', '[]', '[]', 'legacy option A synthetic report',
                 'ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff',
                 '{\"report_id\":\"rep-opt-a\",\"storage_profile\":\"demo_synthetic_v1\"}');",
        )
        .unwrap();

        before_snap = snapshot_all_user_tables(&conn);

        // 2. Inject a failure in the middle of migration 16 after creating part of the new schema.
        let mut bad = migrations::MIGRATIONS[..15].to_vec();
        bad.push(migrations::Migration {
            version: 16,
            name: "strategy_storage",
            sql: "CREATE TABLE strategy_trials (trial_hash_sha256 TEXT PRIMARY KEY);
                  CREATE TABLE strategy_runs (run_id TEXT PRIMARY KEY);
                  INSERT INTO strategy_trials VALUES ('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa');
                  SELECT * FROM intentionally_missing_table_to_force_v16_rollback;",
        });
        let err = migrations::migrate(&mut conn, &bad).unwrap_err();
        assert!(
            matches!(err, migrations::MigrationError::Sql { version: 16, .. }),
            "expected SQL failure on migration 16, got {err:?}"
        );

        // DB must remain cleanly at v15 with zero partial tables and identical legacy contents.
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 15, "failed migration 16 must leave DB at v15");
        for tbl in new_tables {
            assert!(
                !migrations::table_exists(&conn, tbl).unwrap(),
                "table {tbl} must not survive rolled-back migration 16"
            );
        }
        assert_eq!(snapshot_all_user_tables(&conn), before_snap);
    }

    // 3. Real upgrade 15 -> 16 via migrations::MIGRATIONS[..16], then 16 -> latest (19) via open().
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..16]).unwrap();
        assert_eq!(applied, vec![16]);
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 16);
        let after_v16 = snapshot_all_user_tables(&conn);
        for (tbl, before_val) in &before_snap {
            assert_eq!(
                after_v16.get(tbl),
                Some(before_val),
                "legacy table '{tbl}' changed during v15 -> v16 upgrade"
            );
        }
        for tbl in new_tables {
            assert_eq!(
                after_v16.get(tbl).map(|(c, _)| *c),
                Some(0),
                "new table '{tbl}' must exist with 0 rows after upgrade (Option A not migrated)"
            );
        }
    }
    let store = SqliteMarketStore::open(&db).unwrap();
    let max_v: i64 = store
        .conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(max_v >= 16);
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());

    let after_snap = snapshot_all_user_tables(&store.conn);
    for (tbl, before_val) in &before_snap {
        assert_eq!(
            after_snap.get(tbl),
            Some(before_val),
            "legacy table '{tbl}' changed during v15 -> v16+ upgrade"
        );
    }
    for tbl in new_tables {
        assert_eq!(
            after_snap.get(tbl).map(|(c, _)| *c),
            Some(0),
            "new table '{tbl}' must exist with 0 rows after upgrade (Option A not migrated)"
        );
    }

    // Re-opening is a no-op and keeps current schema version + identical snapshots.
    drop(store);
    let reopened = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(reopened.current_schema_version().unwrap(), max_v);
    assert_eq!(snapshot_all_user_tables(&reopened.conn), after_snap);
}

/// P0B-16 Criterion 4: UPDATE, DELETE, and INSERT OR REPLACE (including `recursive_triggers = OFF`,
/// unique constraints `(job_id, attempt_number)` and `event_id`, and implicit `rowid`) are refused
/// on EVERY ONE of the 8 new strategy tables.
#[test]
fn p0b16_c4_all_strategy_tables_reject_update_delete_replace_triggers_off() {
    let dir = TempDir::new("p0b16-c4");
    let db = dir.db();
    let h1 = "1".repeat(64);
    let h2 = "2".repeat(64);
    let h3 = "3".repeat(64);

    {
        let store = SqliteMarketStore::open(&db).unwrap();
        store
            .conn
            .execute_batch(&format!(
                "INSERT INTO strategy_trials
                 (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
                 VALUES ('{h1}', 'ewmac-16-64', 'v1', '{{}}', '2026-12-29T00:00:00.000000Z');
                 INSERT INTO jobs
                 (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                  idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                  max_attempts, attempt_count, status)
                 VALUES ('job-c4', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]',
                         'idem-c4', '{h1}', '{{}}', '2026-12-29T00:00:00.000000Z', 60, 1, 1, 'RUNNING');
                 INSERT INTO job_attempts (job_id, attempt_number, started_at)
                 VALUES ('job-c4', 1, '2026-12-29T00:00:00.000000Z');
                 INSERT INTO strategy_runs
                 (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
                  engine_version, instrument, data_origin, calendar_version, calendar_sha256,
                  config_versions_json, range_start_utc, range_end_utc, warm_up_status,
                  provenance_digest_sha256, started_at)
                 VALUES ('srun-c4-1', '{h1}', 'job-c4', 1, 'ewmac-16-64', 'v1', 'eng-1', 'EURUSD',
                         'synthetic_fixture', 'cal-v1', '{h1}', '{{}}', NULL,
                         '2025-01-24T00:00:00.000000Z', 'not_configured', '{h1}',
                         '2026-12-29T00:00:00.000000Z');
                 INSERT INTO strategy_run_outcomes
                 (run_id, status, reason, decisions_digest_sha256, new_decisions_count,
                  new_account_decisions_count, counts_json, final_provenance_digest_sha256, recorded_at)
                 VALUES ('srun-c4-1', 'succeeded', 'ok', '{h1}', 2, 1, '{{}}', '{h1}',
                         '2026-12-29T00:00:01.000000Z');
                 INSERT INTO strategy_decisions
                 (signal_id, first_run_id, decision_time, strategy_id, strategy_version, engine_version,
                  instrument, calendar_version, calendar_sha256, config_versions_json, decision, reason,
                  eligible_bar_count, forecast_value, forecast_status, forecast_reason,
                  volatility_value, volatility_status, volatility_reason,
                  atr_value, atr_status, atr_reason,
                  take_profit_value, take_profit_status, take_profit_reason,
                  direction_before, direction_after, direction, reversal_id, exit_kind,
                  mid_signal, entry_limit_price, entry_zone_low, entry_zone_high, stop_loss,
                  expiry_utc, timeout_utc, prior_signal_exit_status, data_origin, event_status,
                  warm_up_status, signal_quote_json, candidate_json, payload_json,
                  payload_hash_sha256, recorded_at)
                 VALUES
                 ('sig-c4-1', 'srun-c4-1', '2025-01-02T00:00:00.000000Z', 'ewmac-16-64', 'v1', 'eng-1',
                  'EURUSD', 'cal-v1', '{h1}', '{{}}', 'SIGNAL_CANDIDATE', NULL, 300,
                  '1.5', 'known', NULL, '0.01', 'known', NULL, '0.02', 'known', NULL,
                  NULL, 'not_applicable', 'signal_reversal_no_tp',
                  'SHORT', 'LONG', 'LONG', 'rev-1', 'signal_reversal',
                  '1.1', '1.105', '1.095', '1.105', '1.06',
                  '2025-01-03T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'not_applicable',
                  'synthetic_fixture', 'WARNING', 'not_configured', NULL, '{{}}', '{{}}',
                  '{h1}', '2026-12-29T00:00:01.000000Z'),
                 ('sig-c4-2', 'srun-c4-1', '2025-01-06T00:00:00.000000Z', 'ewmac-16-64', 'v1', 'eng-1',
                  'EURUSD', 'cal-v1', '{h1}', '{{}}', 'SIGNAL_CANDIDATE', NULL, 302,
                  '-1.5', 'known', NULL, '0.01', 'known', NULL, '0.02', 'known', NULL,
                  NULL, 'not_applicable', 'signal_reversal_no_tp',
                  'LONG', 'SHORT', 'SHORT', 'rev-2', 'signal_reversal',
                  '1.08', '1.075', '1.075', '1.085', '1.12',
                  '2025-01-07T00:00:00.000000Z', '2025-12-23T00:00:00.000000Z', 'created',
                  'synthetic_fixture', 'WARNING', 'not_configured', NULL, '{{}}', '{{}}',
                  '{h2}', '2026-12-29T00:00:01.000000Z');
                 INSERT INTO strategy_account_decisions
                 (signal_id, account_id, trial_hash_sha256, first_run_id, reversal_id,
                  account_currency, account_eval_time, requires_closed_signal_id, data_origin,
                  event_decision, risk_decision, cost_accepted,
                  spread_cost, spread_cost_status, spread_cost_reason,
                  slippage_cost, slippage_cost_status, slippage_cost_reason,
                  commission_cost, commission_cost_status, commission_cost_reason,
                  swap_cost, swap_cost_status, swap_cost_reason,
                  total_cost, total_cost_status, total_cost_reason,
                  cost_atr_ratio, cost_atr_ratio_status, cost_atr_ratio_reason,
                  lot_size, lot_size_status, lot_size_reason,
                  margin_required, margin_required_status, margin_required_reason,
                  planned_risk, planned_risk_status, planned_risk_reason,
                  stressed_risk, stressed_risk_status, stressed_risk_reason,
                  portfolio_risk, portfolio_risk_status, portfolio_risk_reason,
                  net_tp, net_tp_status, net_tp_reason,
                  net_rr, net_rr_status, net_rr_reason,
                  reason_codes_json, reasons_json, payload_json, payload_hash_sha256, recorded_at)
                 VALUES
                 ('sig-c4-1', 'acct-1', '{h1}', 'srun-c4-1', 'rev-1', 'USD',
                  '2025-01-02T00:00:00.000000Z', NULL, 'synthetic_fixture', 'WARNING', 'ALLOW', 1,
                  '0.0001', 'known', NULL, '0.0001', 'known', NULL, '0', 'known', NULL,
                  '0', 'known', NULL, '0.0002', 'known', NULL, '0.01', 'known', NULL,
                  '0.5', 'known', NULL, '500', 'known', NULL, '100', 'known', NULL,
                  '120', 'known', NULL, NULL, 'not_applicable', 'no_portfolio',
                  NULL, 'not_applicable', 'signal_reversal_no_tp',
                  NULL, 'not_applicable', 'signal_reversal_no_tp',
                  '[]', '[]', '{{}}', '{h1}', '2026-12-29T00:00:01.000000Z');
                 INSERT INTO strategy_exit_events
                 (signal_id, event_seq, event_id, first_run_id, contract_version, issued_at,
                  valid_until, reason, event_json, payload_hash_sha256, received_at)
                 VALUES
                 ('sig-c4-1', 1, 'evt-c4-1', 'srun-c4-1', 'exit-event-v1',
                  '2025-01-06T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'reversal',
                  '{{}}', '{h1}', '2025-01-06T00:00:00.000000Z');
                 INSERT INTO strategy_exit_event_journal
                 (run_id, signal_id, event_id, event_seq, contract_version, event_json,
                  payload_hash_sha256, disposition, rejection_reason, rejection_expected,
                  rejection_actual, detail, received_at)
                 VALUES
                 ('srun-c4-1', 'sig-c4-1', 'evt-c4-1', 1, 'exit-event-v1', '{{}}', '{h1}',
                  'applied', NULL, NULL, NULL, 'applied', '2025-01-06T00:00:00.000000Z');
                 INSERT INTO strategy_exit_event_failures
                 (prior_signal_id, new_signal_id, first_run_id, reason, prior_timeout_utc,
                  remaining_seconds_at_issue, issued_at, payload_json, payload_hash_sha256, recorded_at)
                 VALUES
                 ('sig-c4-1', 'sig-c4-2', 'srun-c4-1', 'failed_timeout_within_24h',
                  '2025-01-06T12:00:00.000000Z', 43200, '2025-01-06T00:00:00.000000Z',
                  '{{}}', '{h3}', '2026-12-29T00:00:01.000000Z');"
            ))
            .unwrap();
    }

    // Open a raw connection with recursive_triggers = OFF (worst-case external client).
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = OFF;")
        .unwrap();
    let before = snapshot_all_user_tables(&conn);

    let tables = [
        "strategy_trials",
        "strategy_runs",
        "strategy_run_outcomes",
        "strategy_decisions",
        "strategy_account_decisions",
        "strategy_exit_events",
        "strategy_exit_event_journal",
        "strategy_exit_event_failures",
    ];
    for table in tables {
        let col: String = conn
            .query_row(
                &format!("SELECT name FROM pragma_table_info('{table}') LIMIT 1"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        for sql in [
            format!("UPDATE {table} SET {col} = {col}"),
            format!("DELETE FROM {table}"),
            format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
        ] {
            let err = conn.execute(&sql, []).unwrap_err().to_string();
            assert!(
                err.contains("append-only"),
                "expected append-only error on {sql}, got: {err}"
            );
        }
    }

    // Unique secondary keys: strategy_runs(job_id, attempt_number) and strategy_exit_events(event_id).
    let err_run_uniq = conn
        .execute(
            &format!(
                "INSERT OR REPLACE INTO strategy_runs
                 (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
                  engine_version, instrument, data_origin, calendar_version, calendar_sha256,
                  config_versions_json, range_start_utc, range_end_utc, warm_up_status,
                  provenance_digest_sha256, started_at)
                 VALUES ('srun-c4-DIFFERENT', '{h1}', 'job-c4', 1, 'ewmac-16-64', 'v1', 'eng-1', 'EURUSD',
                         'synthetic_fixture', 'cal-v1', '{h1}', '{{}}', NULL,
                         '2025-01-24T00:00:00.000000Z', 'not_configured', '{h1}',
                         '2026-12-29T00:00:00.000000Z')"
            ),
            [],
        )
        .unwrap_err()
        .to_string();
    assert!(err_run_uniq.contains("append-only"), "{err_run_uniq}");

    let err_exit_uniq = conn
        .execute(
            &format!(
                "INSERT OR REPLACE INTO strategy_exit_events
                 (signal_id, event_seq, event_id, first_run_id, contract_version, issued_at,
                  valid_until, reason, event_json, payload_hash_sha256, received_at)
                 VALUES ('sig-c4-2', 1, 'evt-c4-1', 'srun-c4-1', 'exit-event-v1',
                         '2025-01-06T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'tamper',
                         '{{}}', '{h2}', '2025-01-06T00:00:00.000000Z')"
            ),
            [],
        )
        .unwrap_err()
        .to_string();
    assert!(err_exit_uniq.contains("append-only"), "{err_exit_uniq}");

    assert_eq!(snapshot_all_user_tables(&conn), before);
}

/// P0B-16 Criterion 5: DB CHECK constraints on ALL 17 nullable value+status+reason triples across
/// `strategy_decisions` and `strategy_account_decisions`, plus `strategy_run_outcomes` CHECKs,
/// reject every invalid combination and accept valid canonical combinations (including `known` `'0'`).
#[test]
fn p0b16_c5_check_constraints_reject_all_bad_value_status_reason_pairs() {
    let store = SqliteMarketStore::open_in_memory().unwrap();
    let h1 = "1".repeat(64);
    store
        .conn
        .execute_batch(&format!(
            "INSERT INTO strategy_trials
             (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
             VALUES ('{h1}', 'ewmac-16-64', 'v1', '{{}}', '2026-12-29T00:00:00.000000Z');
             INSERT INTO jobs
             (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
              idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
              max_attempts, attempt_count, status)
             VALUES ('job-c5', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]',
                     'idem-c5', '{h1}', '{{}}', '2026-12-29T00:00:00.000000Z', 60, 1, 1, 'RUNNING');
             INSERT INTO job_attempts (job_id, attempt_number, started_at)
             VALUES ('job-c5', 1, '2026-12-29T00:00:00.000000Z');
             INSERT INTO strategy_runs
             (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
              engine_version, instrument, data_origin, calendar_version, calendar_sha256,
              config_versions_json, range_start_utc, range_end_utc, warm_up_status,
              provenance_digest_sha256, started_at)
             VALUES ('srun-c5-1', '{h1}', 'job-c5', 1, 'ewmac-16-64', 'v1', 'eng-1', 'EURUSD',
                     'synthetic_fixture', 'cal-v1', '{h1}', '{{}}', NULL,
                     '2025-01-24T00:00:00.000000Z', 'not_configured', '{h1}',
                     '2026-12-29T00:00:00.000000Z');
             INSERT INTO strategy_decisions
             (signal_id, first_run_id, decision_time, strategy_id, strategy_version, engine_version,
              instrument, calendar_version, calendar_sha256, config_versions_json, decision, reason,
              eligible_bar_count, forecast_value, forecast_status, forecast_reason,
              volatility_value, volatility_status, volatility_reason,
              atr_value, atr_status, atr_reason,
              take_profit_value, take_profit_status, take_profit_reason,
              direction_before, direction_after, direction, reversal_id, exit_kind,
              mid_signal, entry_limit_price, entry_zone_low, entry_zone_high, stop_loss,
              expiry_utc, timeout_utc, prior_signal_exit_status, data_origin, event_status,
              warm_up_status, signal_quote_json, candidate_json, payload_json,
              payload_hash_sha256, recorded_at)
             VALUES
             ('sig-c5-base', 'srun-c5-1', '2025-01-02T00:00:00.000000Z', 'ewmac-16-64', 'v1', 'eng-1',
              'EURUSD', 'cal-v1', '{h1}', '{{}}', 'SIGNAL_CANDIDATE', NULL, 300,
              '0', 'known', NULL, '0.01', 'known', NULL, '0.02', 'known', NULL,
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              'SHORT', 'LONG', 'LONG', 'rev-1', 'signal_reversal',
              '1.1', '1.105', '1.095', '1.105', '1.06',
              '2025-01-03T00:00:00.000000Z', '2025-12-19T00:00:00.000000Z', 'not_applicable',
              'synthetic_fixture', 'WARNING', 'not_configured', NULL, '{{}}', '{{}}',
              '{h1}', '2026-12-29T00:00:01.000000Z');
             INSERT INTO strategy_account_decisions
             (signal_id, account_id, trial_hash_sha256, first_run_id, reversal_id,
              account_currency, account_eval_time, requires_closed_signal_id, data_origin,
              event_decision, risk_decision, cost_accepted,
              spread_cost, spread_cost_status, spread_cost_reason,
              slippage_cost, slippage_cost_status, slippage_cost_reason,
              commission_cost, commission_cost_status, commission_cost_reason,
              swap_cost, swap_cost_status, swap_cost_reason,
              total_cost, total_cost_status, total_cost_reason,
              cost_atr_ratio, cost_atr_ratio_status, cost_atr_ratio_reason,
              lot_size, lot_size_status, lot_size_reason,
              margin_required, margin_required_status, margin_required_reason,
              planned_risk, planned_risk_status, planned_risk_reason,
              stressed_risk, stressed_risk_status, stressed_risk_reason,
              portfolio_risk, portfolio_risk_status, portfolio_risk_reason,
              net_tp, net_tp_status, net_tp_reason,
              net_rr, net_rr_status, net_rr_reason,
              reason_codes_json, reasons_json, payload_json, payload_hash_sha256, recorded_at)
             VALUES
             ('sig-c5-base', 'acct-base', '{h1}', 'srun-c5-1', 'rev-1', 'USD',
              '2025-01-02T00:00:00.000000Z', NULL, 'synthetic_fixture', 'WARNING', 'ALLOW', 1,
              '0', 'known', NULL, '0', 'known', NULL, '0', 'known', NULL,
              '0', 'known', NULL, '0', 'known', NULL, '0', 'known', NULL,
              '0.5', 'known', NULL, '500', 'known', NULL, '100', 'known', NULL,
              '120', 'known', NULL, NULL, 'not_applicable', 'no_portfolio',
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              NULL, 'not_applicable', 'signal_reversal_no_tp',
              '[]', '[]', '{{}}', '{h1}', '2026-12-29T00:00:01.000000Z');"
        ))
        .unwrap();

    // Every bad (value, status, reason) triple must fail CHECK on EVERY audited column triple!
    let bad_triples = [
        ("NULL", "'known'", "NULL"),
        ("''", "'known'", "NULL"),
        ("'not_applicable'", "'known'", "NULL"),
        ("'abc'", "'known'", "NULL"),
        ("'1e-5'", "'known'", "NULL"),
        ("'1.5'", "'known'", "'unexpected_reason'"),
        ("'0'", "'not_applicable'", "'valid_reason'"),
        ("'0'", "'unknown'", "'valid_reason'"),
        ("NULL", "'not_applicable'", "NULL"),
        ("NULL", "'not_applicable'", "'   '"),
        ("NULL", "'unknown'", "NULL"),
        ("NULL", "'unknown'", "''"),
        ("NULL", "'bogus_status'", "'r'"),
    ];

    // 1. All 4 triples in strategy_decisions
    let dec_triples = [
        ("forecast_value", "forecast_status", "forecast_reason"),
        ("volatility_value", "volatility_status", "volatility_reason"),
        ("atr_value", "atr_status", "atr_reason"),
        (
            "take_profit_value",
            "take_profit_status",
            "take_profit_reason",
        ),
    ];
    let dec_cols: Vec<String> = store
        .conn
        .prepare("SELECT name FROM pragma_table_info('strategy_decisions') ORDER BY cid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let dec_col_list = dec_cols.join(", ");
    let mut seq = 0usize;
    for (vc, sc, rc) in dec_triples {
        for (v_expr, s_expr, r_expr) in bad_triples {
            seq += 1;
            let select_exprs: Vec<String> = dec_cols
                .iter()
                .map(|c| {
                    if c == "signal_id" {
                        format!("'sig-c5-bad-{seq}'")
                    } else if c == vc {
                        v_expr.to_string()
                    } else if c == sc {
                        s_expr.to_string()
                    } else if c == rc {
                        r_expr.to_string()
                    } else {
                        c.clone()
                    }
                })
                .collect();
            let sql = format!(
                "INSERT INTO strategy_decisions ({dec_col_list})
                 SELECT {} FROM strategy_decisions WHERE signal_id = 'sig-c5-base'",
                select_exprs.join(", ")
            );
            let err = store.conn.execute(&sql, []).unwrap_err().to_string();
            assert!(
                err.contains("CHECK constraint failed"),
                "strategy_decisions ({vc},{sc},{rc}) with ({v_expr},{s_expr},{r_expr}) must fail CHECK, got: {err}"
            );
        }
    }

    // 2. All 13 triples in strategy_account_decisions
    let acct_triples = [
        ("spread_cost", "spread_cost_status", "spread_cost_reason"),
        (
            "slippage_cost",
            "slippage_cost_status",
            "slippage_cost_reason",
        ),
        (
            "commission_cost",
            "commission_cost_status",
            "commission_cost_reason",
        ),
        ("swap_cost", "swap_cost_status", "swap_cost_reason"),
        ("total_cost", "total_cost_status", "total_cost_reason"),
        (
            "cost_atr_ratio",
            "cost_atr_ratio_status",
            "cost_atr_ratio_reason",
        ),
        ("lot_size", "lot_size_status", "lot_size_reason"),
        (
            "margin_required",
            "margin_required_status",
            "margin_required_reason",
        ),
        ("planned_risk", "planned_risk_status", "planned_risk_reason"),
        (
            "stressed_risk",
            "stressed_risk_status",
            "stressed_risk_reason",
        ),
        (
            "portfolio_risk",
            "portfolio_risk_status",
            "portfolio_risk_reason",
        ),
        ("net_tp", "net_tp_status", "net_tp_reason"),
        ("net_rr", "net_rr_status", "net_rr_reason"),
    ];
    let acct_cols: Vec<String> = store
        .conn
        .prepare("SELECT name FROM pragma_table_info('strategy_account_decisions') ORDER BY cid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let acct_col_list = acct_cols.join(", ");
    for (vc, sc, rc) in acct_triples {
        for (v_expr, s_expr, r_expr) in bad_triples {
            seq += 1;
            let select_exprs: Vec<String> = acct_cols
                .iter()
                .map(|c| {
                    if c == "account_id" {
                        format!("'acct-bad-{seq}'")
                    } else if c == vc {
                        v_expr.to_string()
                    } else if c == sc {
                        s_expr.to_string()
                    } else if c == rc {
                        r_expr.to_string()
                    } else {
                        c.clone()
                    }
                })
                .collect();
            let sql = format!(
                "INSERT INTO strategy_account_decisions ({acct_col_list})
                 SELECT {} FROM strategy_account_decisions WHERE account_id = 'acct-base'",
                select_exprs.join(", ")
            );
            let err = store.conn.execute(&sql, []).unwrap_err().to_string();
            assert!(
                err.contains("CHECK constraint failed"),
                "strategy_account_decisions ({vc},{sc},{rc}) with ({v_expr},{s_expr},{r_expr}) must fail CHECK, got: {err}"
            );
        }
    }

    // 3. strategy_run_outcomes CHECKs
    for bad_outcome in [
        format!("INSERT INTO strategy_run_outcomes VALUES ('srun-c5-1', 'succeeded', 'ok', NULL, 0, 0, '{{}}', '{h1}', '2026-12-29T00:00:01Z')"),
        format!("INSERT INTO strategy_run_outcomes VALUES ('srun-c5-1', 'failed', 'err', '{h1}', 0, 0, '{{}}', NULL, '2026-12-29T00:00:01Z')"),
        "INSERT INTO strategy_run_outcomes VALUES ('srun-c5-1', 'failed', 'err', NULL, 1, 0, '{}', NULL, '2026-12-29T00:00:01Z')".to_string(),
    ] {
        let err = store.conn.execute(&bad_outcome, []).unwrap_err().to_string();
        assert!(err.contains("CHECK constraint failed"), "{bad_outcome}: {err}");
    }
}

/// P0B-16 Bab 5 #6 (SP-03): `count_sp03_unique_trials` counts ONLY unique trial configurations
/// that have at least one non-synthetic run (`data_origin <> 'synthetic_fixture'`). Synthetic
/// trials stay persisted in `strategy_trials` but do NOT increment the SP-03 count.
#[test]
fn p0b16_c3_sp03_unique_trials_counts_only_non_synthetic_runs() {
    let store = SqliteMarketStore::open_in_memory().unwrap();
    let t_synth = "1".repeat(64);
    let t_real_a = "2".repeat(64);
    let t_real_b = "3".repeat(64);
    let h64 = "9".repeat(64);

    store
        .conn
        .execute_batch(&format!(
            "INSERT INTO strategy_trials VALUES
             ('{t_synth}', 'ewmac-16-64', 'v1', '{{\"swap\":\"zero\"}}', '2026-12-29T00:00:00Z'),
             ('{t_real_a}', 'ewmac-16-64', 'v1', '{{\"swap\":\"full\"}}', '2026-12-29T00:00:01Z'),
             ('{t_real_b}', 'other-strat', 'v1', '{{\"k\":1}}', '2026-12-29T00:00:02Z');
             INSERT INTO jobs
             (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
              idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
              max_attempts, attempt_count, status)
             VALUES
             ('j1', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]', 'k1', '{h64}', '{{}}', '2026-12-29T00:00:00Z', 60, 1, 1, 'SUCCEEDED'),
             ('j2', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]', 'k2', '{h64}', '{{}}', '2026-12-29T00:00:01Z', 60, 1, 1, 'SUCCEEDED'),
             ('j3', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]', 'k3', '{h64}', '{{}}', '2026-12-29T00:00:02Z', 60, 1, 1, 'SUCCEEDED'),
             ('j4', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]', 'k4', '{h64}', '{{}}', '2026-12-29T00:00:03Z', 60, 1, 1, 'SUCCEEDED'),
             ('j5', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]', 'k5', '{h64}', '{{}}', '2026-12-29T00:00:04Z', 60, 1, 1, 'SUCCEEDED');
             INSERT INTO job_attempts (job_id, attempt_number, started_at) VALUES
             ('j1', 1, '2026-12-29T00:00:00Z'),
             ('j2', 1, '2026-12-29T00:00:01Z'),
             ('j3', 1, '2026-12-29T00:00:02Z'),
             ('j4', 1, '2026-12-29T00:00:03Z'),
             ('j5', 1, '2026-12-29T00:00:04Z');
             INSERT INTO strategy_runs
             (run_id, trial_hash_sha256, job_id, attempt_number, strategy_id, strategy_version,
              engine_version, instrument, data_origin, calendar_version, calendar_sha256,
              config_versions_json, range_start_utc, range_end_utc, warm_up_status,
              provenance_digest_sha256, started_at)
             VALUES
             ('r-s1', '{t_synth}', 'j1', 1, 'ewmac-16-64', 'v1', 'eng', 'EURUSD', 'synthetic_fixture', 'c', '{h64}', '{{}}', NULL, '2025-01-24T00:00:00Z', 'nc', '{h64}', '2026-12-29T00:00:00Z'),
             ('r-s2', '{t_synth}', 'j2', 1, 'ewmac-16-64', 'v1', 'eng', 'EURUSD', 'synthetic_fixture', 'c', '{h64}', '{{}}', NULL, '2025-01-24T00:00:00Z', 'nc', '{h64}', '2026-12-29T00:00:01Z'),
             ('r-r1', '{t_real_a}', 'j3', 1, 'ewmac-16-64', 'v1', 'eng', 'EURUSD', 'reconstructed_historical', 'c', '{h64}', '{{}}', NULL, '2025-01-24T00:00:00Z', 'nc', '{h64}', '2026-12-29T00:00:02Z'),
             ('r-r2', '{t_real_a}', 'j4', 1, 'ewmac-16-64', 'v1', 'eng', 'EURUSD', 'forward_recorded', 'c', '{h64}', '{{}}', NULL, '2025-01-24T00:00:00Z', 'nc', '{h64}', '2026-12-29T00:00:03Z'),
             ('r-r3', '{t_real_b}', 'j5', 1, 'other-strat', 'v1', 'eng', 'USDJPY', 'official_schema_sample', 'c', '{h64}', '{{}}', NULL, '2025-01-24T00:00:00Z', 'nc', '{h64}', '2026-12-29T00:00:04Z');"
        ))
        .unwrap();

    assert_eq!(store.load_strategy_trials(None).unwrap().len(), 3);
    assert_eq!(store.count_sp03_unique_trials(None).unwrap(), 2);
    assert_eq!(
        store.count_sp03_unique_trials(Some("ewmac-16-64")).unwrap(),
        1
    );
    assert_eq!(
        store.count_sp03_unique_trials(Some("other-strat")).unwrap(),
        1
    );
}

/// P15-01 Criterion 9: migration 0017 upgrades a populated synthetic v16 database cleanly
/// without altering any existing table, re-opening is a no-op, and a mid-migration failure
/// rolls back completely to v16.
#[test]
fn p1501_c9_migration_0017_upgrades_populated_v16_and_rolls_back_on_failure() {
    let dir = TempDir::new("p1501-c9-mig-0017");
    let db = dir.db();
    let new_tables = [
        "kill_switch_events",
        "authorization_tokens",
        "authorization_token_consumptions",
        "authorization_token_events",
        "order_requests",
        "order_events",
    ];
    let h64 = "a".repeat(64);
    let before_snap;

    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA recursive_triggers = ON;",
        )
        .unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..16]).unwrap();
        assert_eq!(applied.last(), Some(&16));

        conn.execute_batch(&format!(
            "INSERT INTO strategy_trials
             (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
             VALUES ('{h64}', 'ewmac-16-64', 'v1', '{{}}', '2026-12-29T00:00:00Z');
             INSERT INTO jobs
             (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
              idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
              max_attempts, attempt_count, status)
             VALUES ('job-v16-1', 'run_ewmac_strategy', 'job-contract-v2', '{{}}', 0, '[]',
                     'idem-v16-1', '{h64}', '{{}}', '2026-12-29T00:00:00Z', 60, 1, 0, 'QUEUED');"
        ))
        .unwrap();

        before_snap = snapshot_all_user_tables(&conn);

        // Inject a mid-migration failure in v17 after creating partial tables + row.
        let mut bad = migrations::MIGRATIONS[..16].to_vec();
        bad.push(migrations::Migration {
            version: 17,
            name: "execution_safety",
            sql: "CREATE TABLE kill_switch_events (event_seq INTEGER PRIMARY KEY AUTOINCREMENT);
                  CREATE TABLE authorization_tokens (token_id TEXT PRIMARY KEY);
                  INSERT INTO authorization_tokens (token_id) VALUES ('half-baked');
                  SELECT * FROM intentionally_missing_table_to_force_v17_rollback;",
        });
        let err = migrations::migrate(&mut conn, &bad).unwrap_err();
        assert!(
            matches!(err, migrations::MigrationError::Sql { version: 17, .. }),
            "expected SQL failure on migration 17, got {err:?}"
        );
        let max_v: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(max_v, 16, "failed migration 17 must leave DB at v16");
        for tbl in new_tables {
            assert!(
                !migrations::table_exists(&conn, tbl).unwrap(),
                "table {tbl} must not survive rolled-back migration 17"
            );
        }
        assert_eq!(snapshot_all_user_tables(&conn), before_snap);
    }

    // Real upgrade 16 -> 17 via MIGRATIONS[..17], then 17 -> 19 via SqliteMarketStore::open.
    {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..17]).unwrap();
        assert_eq!(applied, vec![17]);
        let after_v17 = snapshot_all_user_tables(&conn);
        for (tbl, before_val) in &before_snap {
            assert_eq!(
                after_v17.get(tbl),
                Some(before_val),
                "existing table '{tbl}' changed during v16 -> v17 upgrade"
            );
        }
        for tbl in new_tables {
            assert_eq!(
                after_v17.get(tbl).map(|(c, _)| *c),
                Some(0),
                "new table '{tbl}' must exist with 0 rows after v16 -> v17 upgrade"
            );
        }
    }
    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(
        store.current_schema_version().unwrap(),
        migrations::MIGRATIONS.len() as i64
    );
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());

    let after_snap = snapshot_all_user_tables(&store.conn);
    for (tbl, before_val) in &before_snap {
        assert_eq!(
            after_snap.get(tbl),
            Some(before_val),
            "existing table '{tbl}' changed during v16 -> v21 upgrade"
        );
    }
    for tbl in new_tables {
        assert_eq!(
            after_snap.get(tbl).map(|(c, _)| *c),
            Some(0),
            "new table '{tbl}' must exist with 0 rows after v16 -> v21 upgrade"
        );
    }

    // Re-opening is a no-op and preserves exact snapshots.
    drop(store);
    let reopened = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(
        reopened.current_schema_version().unwrap(),
        migrations::MIGRATIONS.len() as i64
    );
    assert_eq!(snapshot_all_user_tables(&reopened.conn), after_snap);
}

/// P14-10-REBASE criterion 1: populated schema v17 and v18 databases upgrade to
/// v19 (0018 then 0019) without changing any old table row, and integrity checks
/// stay clean.
#[test]
fn p1410_rebase_v17_and_v18_upgrade_to_v19_preserving_old_tables() {
    for (base_version, slice_end) in [(17usize, 17usize), (18usize, 18usize)] {
        let dir = TempDir::new(&format!("p1410-upgrade-v{base_version}"));
        let db = dir.db();
        let h64 = "a".repeat(64);
        let before_snap;
        {
            let mut conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA foreign_keys = ON;
                 PRAGMA recursive_triggers = ON;",
            )
            .unwrap();
            let applied =
                migrations::migrate(&mut conn, &migrations::MIGRATIONS[..slice_end]).unwrap();
            assert_eq!(applied.last(), Some(&(base_version as u32)));
            let max_v: i64 = conn
                .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(max_v, base_version as i64);

            conn.execute_batch(&format!(
                "INSERT INTO strategy_trials
                 (trial_hash_sha256, strategy_id, strategy_version, identity_json, recorded_at)
                 VALUES ('{h64}', 'ewmac-16-64', 'v1', '{{}}', '2026-12-29T00:00:00Z');
                 INSERT INTO jobs
                 (job_id, job_type, contract_version, scope_json, priority, input_refs_json,
                  idempotency_key, payload_hash_sha256, payload_json, created_at, timeout_seconds,
                  max_attempts, attempt_count, status)
                 VALUES ('job-v{base_version}-1', 'run_ewmac_strategy', 'job-contract-v2',
                         '{{}}', 0, '[]', 'idem-v{base_version}-1', '{h64}', '{{}}',
                         '2026-12-29T00:00:00Z', 60, 1, 0, 'QUEUED');
                 INSERT INTO kill_switch_events
                 (scope_type, scope_key, state, trigger_source, reason_code, reason_detail,
                  actor, recorded_at)
                 VALUES ('global', 'global', 'active', 'manual', 'manual_activation',
                         'seed row', 'tester', '2026-12-29T00:00:00Z');
                 INSERT INTO order_requests
                 (order_id, request_hash_sha256, account_id, symbol, direction, requested_volume,
                  worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256,
                  actor, created_at)
                 VALUES ('ord-1', '{h64}', 'akun-1', 'EURUSD', 'long', '0.10', '1.1000',
                         '1.0900', 'MANUAL', '{h64}', '{h64}', 'tester',
                         '2026-12-29T00:00:00Z');
                 INSERT INTO authorization_tokens
                 (token_id, request_hash_sha256, account_id, symbol, direction, max_volume,
                  worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256,
                  actor, issued_at, expires_at, issued_after_ks_event_seq)
                 VALUES ('tok-1', '{h64}', 'akun-1', 'EURUSD', 'long', '0.10', '1.1000',
                         '1.0900', 'MANUAL', '{h64}', '{h64}', 'tester',
                         '2026-12-29T00:00:00Z', '2026-12-30T00:00:00Z', 1);"
            ))
            .unwrap();

            if base_version == 18 {
                conn.execute_batch(
                    "INSERT INTO order_submissions
                     (order_id, account_id, token_id, idempotency_key,
                      baseline_position_ids_json, submitted_at)
                     VALUES ('ord-1', 'akun-1', 'tok-1', 'idem-1', '[]',
                             '2026-12-29T00:00:01Z');
                     INSERT INTO order_broker_updates
                     (order_id, update_kind, operation_id, client_request_id, broker_position_id,
                      broker_order_id, protection_status, alarm_code, kill_switch_event_seq,
                      detail, recorded_at)
                     VALUES ('ord-1', 'OPERATION_ACCEPTED', 'op-1', NULL, NULL, NULL,
                             'UNKNOWN', NULL, NULL, 'seed row', '2026-12-29T00:00:02Z');
                     INSERT INTO position_close_requests
                     (close_id, account_id, broker_position_id, requested_volume,
                      baseline_position_volume, idempotency_key, actor, created_at)
                     VALUES ('cls-1', 'akun-1', 'pos-1', '0.10', '0.10', 'idem-close-1',
                             'tester', '2026-12-29T00:00:03Z');
                     INSERT INTO position_close_events
                     (close_id, from_state, to_state, event_kind, operation_id, reason_code,
                      reason_detail, actor, recorded_at)
                     VALUES ('cls-1', NULL, 'SUBMITTED', 'CREATED', NULL, 'close_submitted',
                             'seed row', 'tester', '2026-12-29T00:00:04Z');",
                )
                .unwrap();
            }

            before_snap = snapshot_all_user_tables(&conn);
        }

        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            store.current_schema_version().unwrap(),
            migrations::MIGRATIONS.len() as i64
        );
        let versions: Vec<(i64, String)> = store
            .conn
            .prepare("SELECT version, name FROM schema_migrations ORDER BY version")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(versions.contains(&(18, "order_execution".to_string())));
        assert!(versions.contains(&(19, "api_auth".to_string())));
        assert!(versions.contains(&(20, "account_safety".to_string())));
        assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
        assert!(store.foreign_key_check().unwrap().is_empty());

        let after_snap = snapshot_all_user_tables(&store.conn);
        for (tbl, before_val) in &before_snap {
            assert_eq!(
                after_snap.get(tbl),
                Some(before_val),
                "old table '{tbl}' changed during v{base_version} -> v21 upgrade"
            );
        }
        let new_tables: &[&str] = if base_version == 17 {
            &[
                "api_command_events",
                "api_device_events",
                "order_broker_updates",
                "order_submissions",
                "position_close_events",
                "position_close_requests",
            ]
        } else {
            &["api_command_events", "api_device_events"]
        };
        for tbl in new_tables {
            assert_eq!(
                after_snap.get(*tbl).map(|(c, _)| *c),
                Some(0),
                "new table '{tbl}' must exist with 0 rows after v{base_version} -> v21 upgrade"
            );
        }

        drop(store);
        let reopened = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(
            reopened.current_schema_version().unwrap(),
            migrations::MIGRATIONS.len() as i64
        );
        assert_eq!(snapshot_all_user_tables(&reopened.conn), after_snap);
    }
}

/// P15-01-A4: aborting `INSERT INTO order_events` inside the atomic
/// `consume_authorization_token_and_authorize_order` transaction must roll back
/// `authorization_token_consumptions` leaving zero orphan consumption rows.
#[test]
fn p1501_fix_a4_atomic_mid_tx_abort_leaves_no_orphan_consumption() {
    use aiges_domain::{
        AuthorizationOrigin, ConsumeAuthorizationTokenRequest, FixedClock,
        IssueAuthorizationTokenRequest, NewOrderRequest, OrderDirection, OrderLifecycleState,
    };
    use rust_decimal_macros::dec;

    let dir = TempDir::new("p1501-fix-a4-abort");
    let db = dir.db();
    let mut store = SqliteMarketStore::open(&db).unwrap();
    let t0 = chrono::DateTime::parse_from_rfc3339("2027-01-12T03:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let clock = FixedClock::new(t0);
    let h_a = "a".repeat(64);
    let h_b = "b".repeat(64);
    let h_c = "c".repeat(64);

    store
        .seed_ready_entry_safety_for_test("acc-abort", &clock)
        .unwrap();
    store
        .issue_authorization_token(
            &IssueAuthorizationTokenRequest {
                token_id: "tok-abort".into(),
                request_hash_sha256: h_a.clone(),
                account_id: "acc-abort".into(),
                symbol: "EURUSD".into(),
                direction: OrderDirection::Long,
                max_volume: dec!(0.10),
                worst_price: dec!(1.1000),
                stop_loss: dec!(1.0900),
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: h_b.clone(),
                warnings_hash_sha256: h_c.clone(),
                actor: "owner".into(),
                ttl_seconds: 60,
            },
            &clock,
        )
        .unwrap();
    store
        .create_order_request(
            &NewOrderRequest {
                order_id: "ord-abort".into(),
                request_hash_sha256: h_a.clone(),
                account_id: "acc-abort".into(),
                symbol: "EURUSD".into(),
                direction: OrderDirection::Long,
                requested_volume: dec!(0.10),
                worst_price: dec!(1.1000),
                stop_loss: dec!(1.0900),
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: h_b.clone(),
                warnings_hash_sha256: h_c.clone(),
                actor: "owner".into(),
            },
            &clock,
        )
        .unwrap();

    // Abort mid-transaction when inserting AUTHORIZED into order_events.
    store
        .conn
        .execute_batch(
            "CREATE TEMP TRIGGER tmp_abort_order_auth
             BEFORE INSERT ON order_events
             WHEN NEW.to_state = 'AUTHORIZED'
             BEGIN
                 SELECT RAISE(ABORT, 'simulated mid-transaction crash');
             END;",
        )
        .unwrap();

    let err = store
        .consume_authorization_token_and_authorize_order(
            &ConsumeAuthorizationTokenRequest {
                token_id: "tok-abort".into(),
                consumption_id: "cons-abort".into(),
                request_hash_sha256: h_a,
                account_id: "acc-abort".into(),
                symbol: "EURUSD".into(),
                direction: OrderDirection::Long,
                requested_volume: dec!(0.10),
                requested_price: dec!(1.1000),
                requested_stop_loss: dec!(1.0900),
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: h_b,
                warnings_hash_sha256: h_c,
                actor: "owner".into(),
            },
            "ord-abort",
            "authorize",
            "test atomic rollback",
            &clock,
        )
        .expect_err("simulated crash must fail atomic consume+authorize");
    assert!(err.to_string().contains("simulated mid-transaction crash"));
    assert_eq!(store.count_token_consumptions("tok-abort").unwrap(), 0);
    assert_eq!(
        store.current_order_state("ord-abort").unwrap(),
        Some(OrderLifecycleState::Proposed)
    );
}

/// P15-02 Criterion 8: upgrading a schema-v18 DB containing populated execution tables
/// (`order_requests`, `order_events`, `kill_switch_events`, `position_close_requests`) to v20
/// (`0019_api_auth.sql` + `0020_account_safety.sql`) preserves every existing row byte-for-byte,
/// and all 6 new account safety tables enforce append-only (no UPDATE, DELETE, or INSERT OR REPLACE).
#[test]
fn p1502_c8_upgrade_v18_to_v20_preserves_rows_and_enforces_append_only() {
    let dir = TempDir::new("p1502-c8-upgrade");
    let db = dir.db();
    let t0 = "2027-01-12T03:00:00Z";
    let h_a = "a".repeat(64);
    let h_b = "b".repeat(64);
    let h_c = "c".repeat(64);

    let before_snap = {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..18]).unwrap();
        assert_eq!(applied.last().copied(), Some(18));

        conn.execute(
            "INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('account', 'acc-up', 'inactive', 'manual', 'manual_deactivation', 'init', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO order_requests
             (order_id, request_hash_sha256, account_id, symbol, direction, requested_volume,
              worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256, actor, created_at)
             VALUES ('ord-up', ?1, 'acc-up', 'EURUSD', 'long', '0.10',
                     '1.1000', '1.0900', 'MANUAL', ?2, ?3, 'owner', ?4)",
            rusqlite::params![h_a, h_b, h_c, t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id, reason_code, reason_detail, actor, recorded_at)
             VALUES ('ord-up', NULL, 'PROPOSED', 'CREATED', NULL, 'order_proposed', 'seed', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO position_close_requests
             (close_id, account_id, broker_position_id, requested_volume, baseline_position_volume,
              idempotency_key, actor, created_at)
             VALUES ('cls-up', 'acc-up', 'pos-1', '0.50', '1.00', 'close_key_0001', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        snapshot_all_user_tables(&conn)
    };

    let new_tables = [
        "engine_runs",
        "entry_activation_events",
        "reconciliation_runs",
        "reconciliation_findings",
        "position_reconciliation_events",
        "equity_observations",
        "dispatch_leases",
        "drawdown_peak_resets",
    ];
    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.current_schema_version().unwrap(), 23);
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());

    let after_snap = snapshot_all_user_tables(&store.conn);
    for (tbl, before_val) in &before_snap {
        assert_eq!(
            after_snap.get(tbl),
            Some(before_val),
            "existing table '{tbl}' changed during v18 -> v20 upgrade"
        );
    }
    for tbl in new_tables {
        assert_eq!(
            after_snap.get(tbl).map(|(c, _)| *c),
            Some(0),
            "new table '{tbl}' must exist with 0 rows after upgrade"
        );
    }

    // Seed one row in each new table and verify UPDATE, DELETE, and INSERT OR REPLACE fail.
    store.conn.execute(
        "INSERT INTO engine_runs (run_id, pid, actor, started_at) VALUES ('run-1', 123, 'engine', ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO entry_activation_events (account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at)
         VALUES ('acc-up', 'run-1', 'ACTIVATED', 'MANUAL', 'entry_activated', 'ok', 'owner', ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO reconciliation_runs (reconcile_id, account_id, engine_run_id, status, drawdown_limits_configured, findings_count, broker_positions_count, summary, observed_at, recorded_at)
         VALUES ('rec-1', 'acc-up', 'run-1', 'CLEAN', 1, 0, 0, 'clean', ?1, ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO reconciliation_findings (reconcile_id, account_id, finding_kind, broker_position_id, order_id, severity, detail, recorded_at)
         VALUES ('rec-1', 'acc-up', 'UNKNOWN_BROKER_POSITION', 'p9', NULL, 'MISMATCH', 'd', ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO position_reconciliation_events (account_id, broker_position_id, event_kind, direction, volume, stop_loss, reconcile_id, origin, reason_code, reason_detail, actor, recorded_at)
         VALUES ('acc-up', 'p9', 'ACK_EXTERNAL', 'long', '0.10', NULL, 'rec-1', 'MANUAL', 'position_ack_external', 'ok', 'owner', ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO equity_observations (account_id, reconcile_id, equity, balance, used_margin, observed_at, trading_day, trading_week, recorded_at)
         VALUES ('acc-up', 'rec-1', '10000', '10000', '0', ?1, '2027-01-12', '2027-01-11', ?1)",
        rusqlite::params![t0],
    ).unwrap();
    store.conn.execute(
        "INSERT INTO dispatch_leases (dispatch_kind, dispatch_id, account_id, owner_pid, engine_run_id, has_os_lock, max_duration_secs, started_at, expires_at)
         VALUES ('ORDER', 'o1', 'acc-up', 123, 'run-1', 0, 300, ?1, ?1)",
        rusqlite::params![t0],
    ).unwrap();
    let ks_seq: i64 = match store
        .conn
        .query_row("SELECT MAX(event_seq) FROM kill_switch_events", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap()
    {
        Some(seq) => seq,
        None => {
            store.conn.execute(
                "INSERT INTO kill_switch_events (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
                 VALUES ('account', 'acc-up', 'inactive', 'manual', 'manual_deactivation', 'seed', 'owner', ?1)",
                rusqlite::params![t0],
            ).unwrap();
            store.conn.last_insert_rowid()
        }
    };
    store.conn.execute(
        "INSERT INTO drawdown_peak_resets (account_id, kill_switch_event_seq, baseline_obs_seq, baseline_equity, reason_detail, actor, recorded_at)
         VALUES ('acc-up', ?1, 1, '10000', 'seed', 'owner', ?2)",
        rusqlite::params![ks_seq, t0],
    ).unwrap();
    let drawdown_rep = format!(
        "INSERT OR REPLACE INTO drawdown_peak_resets (reset_seq, account_id, kill_switch_event_seq, baseline_obs_seq, baseline_equity, reason_detail, actor, recorded_at) VALUES (1, 'acc-up', {ks_seq}, 1, '0', 'r', 'owner', '2027-01-12T03:00:00Z')"
    );

    for (tbl, upd_sql, del_sql, rep_sql) in [
        (
            "engine_runs",
            "UPDATE engine_runs SET actor = 'x'",
            "DELETE FROM engine_runs",
            "INSERT OR REPLACE INTO engine_runs (run_seq, run_id, pid, actor, started_at) VALUES (1, 'run-1', 123, 'x', '2027-01-12T03:00:00Z')",
        ),
        (
            "entry_activation_events",
            "UPDATE entry_activation_events SET actor = 'x'",
            "DELETE FROM entry_activation_events",
            "INSERT OR REPLACE INTO entry_activation_events (event_seq, account_id, engine_run_id, action, origin, reason_code, reason_detail, actor, recorded_at) VALUES (1, 'acc-up', 'run-1', 'ACTIVATED', 'MANUAL', 'r', 'd', 'x', '2027-01-12T03:00:00Z')",
        ),
        (
            "reconciliation_runs",
            "UPDATE reconciliation_runs SET summary = 'x'",
            "DELETE FROM reconciliation_runs",
            "INSERT OR REPLACE INTO reconciliation_runs (reconcile_seq, reconcile_id, account_id, engine_run_id, status, drawdown_limits_configured, findings_count, broker_positions_count, summary, observed_at, recorded_at) VALUES (1, 'rec-1', 'acc-up', 'run-1', 'CLEAN', 1, 0, 0, 'x', '2027-01-12T03:00:00Z', '2027-01-12T03:00:00Z')",
        ),
        (
            "reconciliation_findings",
            "UPDATE reconciliation_findings SET detail = 'x'",
            "DELETE FROM reconciliation_findings",
            "INSERT OR REPLACE INTO reconciliation_findings (finding_seq, reconcile_id, account_id, finding_kind, broker_position_id, order_id, severity, detail, recorded_at) VALUES (1, 'rec-1', 'acc-up', 'UNKNOWN_BROKER_POSITION', 'p9', NULL, 'MISMATCH', 'x', '2027-01-12T03:00:00Z')",
        ),
        (
            "position_reconciliation_events",
            "UPDATE position_reconciliation_events SET actor = 'x'",
            "DELETE FROM position_reconciliation_events",
            "INSERT OR REPLACE INTO position_reconciliation_events (event_seq, account_id, broker_position_id, event_kind, direction, volume, stop_loss, reconcile_id, origin, reason_code, reason_detail, actor, recorded_at) VALUES (1, 'acc-up', 'p9', 'ACK_EXTERNAL', 'long', '0.10', NULL, 'rec-1', 'MANUAL', 'r', 'd', 'x', '2027-01-12T03:00:00Z')",
        ),
        (
            "equity_observations",
            "UPDATE equity_observations SET equity = '0'",
            "DELETE FROM equity_observations",
            "INSERT OR REPLACE INTO equity_observations (obs_seq, account_id, reconcile_id, equity, balance, used_margin, observed_at, trading_day, trading_week, recorded_at) VALUES (1, 'acc-up', 'rec-1', '0', '0', '0', '2027-01-12T03:00:00Z', '2027-01-12', '2027-01-11', '2027-01-12T03:00:00Z')",
        ),
        (
            "dispatch_leases",
            "UPDATE dispatch_leases SET owner_pid = 999",
            "DELETE FROM dispatch_leases",
            "INSERT OR REPLACE INTO dispatch_leases (lease_seq, dispatch_kind, dispatch_id, account_id, owner_pid, engine_run_id, has_os_lock, max_duration_secs, started_at, expires_at) VALUES (1, 'ORDER', 'o1', 'acc-up', 1, 'run-1', 0, 300, '2027-01-12T03:00:00Z', '2027-01-12T03:05:00Z')",
        ),
        (
            "drawdown_peak_resets",
            "UPDATE drawdown_peak_resets SET baseline_equity = '0'",
            "DELETE FROM drawdown_peak_resets",
            drawdown_rep.as_str(),
        ),
    ] {
        assert!(store.conn.execute(upd_sql, []).is_err(), "{tbl} must reject UPDATE");
        assert!(store.conn.execute(del_sql, []).is_err(), "{tbl} must reject DELETE");
        assert!(store.conn.execute(rep_sql, []).is_err(), "{tbl} must reject INSERT OR REPLACE");
    }
}

/// P21-04-FIX Criterion 6: upgrading a schema-v20 DB containing populated execution and
/// account-safety tables to v22 (`0021` registry/profile + `0022_position_stop_loss_changes.sql`)
/// preserves every existing row byte-for-byte, creates the two new append-only tables empty,
/// and enforces append-only (no UPDATE, DELETE, or INSERT OR REPLACE) plus the single
/// REQUESTED-per-key partial unique index.
#[test]
fn p2104_fix_c6_upgrade_v20_to_v22_preserves_rows_and_enforces_append_only() {
    let dir = TempDir::new("p2104-fix-c6-upgrade");
    let db = dir.db();
    let t0 = "2027-02-01T03:00:00Z";
    let h_a = "a".repeat(64);
    let h_b = "b".repeat(64);
    let h_c = "c".repeat(64);

    let before_snap = {
        let mut conn = Connection::open(&db).unwrap();
        conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
        let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..20]).unwrap();
        assert_eq!(applied.last().copied(), Some(20));

        conn.execute(
            "INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('account', 'acc-up', 'inactive', 'manual', 'manual_deactivation', 'init', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO order_requests
             (order_id, request_hash_sha256, account_id, symbol, direction, requested_volume,
              worst_price, stop_loss, origin, verdict_hash_sha256, warnings_hash_sha256, actor, created_at)
             VALUES ('ord-up', ?1, 'acc-up', 'EURUSD', 'long', '0.10',
                     '1.1000', '1.0900', 'MANUAL', ?2, ?3, 'owner', ?4)",
            rusqlite::params![h_a, h_b, h_c, t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO order_events
             (order_id, from_state, to_state, event_kind, token_id, reason_code, reason_detail, actor, recorded_at)
             VALUES ('ord-up', NULL, 'PROPOSED', 'CREATED', NULL, 'order_proposed', 'seed', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO position_close_requests
             (close_id, account_id, broker_position_id, requested_volume, baseline_position_volume,
              idempotency_key, actor, created_at)
             VALUES ('cls-up', 'acc-up', 'pos-1', '0.50', '1.00', 'close_key_0001', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO api_command_events
             (recorded_at, device_id, command, result, reason)
             VALUES (?1, 'laptop-1', 'POST /v1/orders/confirm', 'accepted', 'ok')",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO engine_runs (run_id, pid, actor, started_at)
             VALUES ('run-up', 4242, 'engine', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO reconciliation_runs
             (reconcile_id, account_id, engine_run_id, status, drawdown_limits_configured,
              findings_count, broker_positions_count, summary, observed_at, recorded_at)
             VALUES ('rec-up', 'acc-up', 'run-up', 'CLEAN', 1, 0, 0, 'clean', ?1, ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
        snapshot_all_user_tables(&conn)
    };

    let new_tables = ["position_stop_loss_changes", "order_assessment_evidence"];
    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.current_schema_version().unwrap(), 23);
    assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store.foreign_key_check().unwrap().is_empty());

    let after_snap = snapshot_all_user_tables(&store.conn);
    for (tbl, before_val) in &before_snap {
        assert_eq!(
            after_snap.get(tbl),
            Some(before_val),
            "existing table '{tbl}' changed during v20 -> v22 upgrade"
        );
    }
    for tbl in new_tables {
        assert_eq!(
            after_snap.get(tbl).map(|(c, _)| *c),
            Some(0),
            "new table '{tbl}' must exist with 0 rows after upgrade"
        );
    }

    // Seed one row in each new table.
    store
        .conn
        .execute(
            "INSERT INTO position_stop_loss_changes
             (account_id, broker_position_id, client_request_key, sl_order_id,
              requested_stop_loss, previous_stop_loss, state, operation_id,
              reason_code, reason_detail, actor, recorded_at)
             VALUES ('acc-up', 'pos-1', 'key-1', 'sl-1', '1.0980', '1.0970', 'REQUESTED', NULL,
                     'tighten_requested', 'd', 'owner', ?1)",
            rusqlite::params![t0],
        )
        .unwrap();
    store
        .conn
        .execute(
            "INSERT INTO order_assessment_evidence
             (order_id, assessment_verdict_hash_sha256, assessment_warnings_hash_sha256,
              display_verdict_hash_sha256, display_warnings_hash_sha256, recorded_at)
             VALUES ('ord-up', ?1, ?2, ?3, ?1, ?4)",
            rusqlite::params![h_a, h_b, h_c, t0],
        )
        .unwrap();

    // UPDATE / DELETE / INSERT OR REPLACE must be rejected on both tables.
    for (table, pk_col, pk_val) in [
        ("position_stop_loss_changes", "change_seq", "1"),
        ("order_assessment_evidence", "order_id", "'ord-up'"),
    ] {
        let update_sql = if table == "position_stop_loss_changes" {
            "UPDATE position_stop_loss_changes SET reason_detail = 'x' WHERE change_seq = 1"
                .to_string()
        } else {
            "UPDATE order_assessment_evidence SET recorded_at = 'x' WHERE order_id = 'ord-up'"
                .to_string()
        };
        assert!(
            store.conn.execute_batch(&update_sql).is_err(),
            "UPDATE must fail on {table}"
        );
        let delete_sql = format!("DELETE FROM {table} WHERE {pk_col} = {pk_val}");
        assert!(
            store.conn.execute_batch(&delete_sql).is_err(),
            "DELETE must fail on {table}"
        );
    }
    assert!(
        store
            .conn
            .execute(
                "INSERT OR REPLACE INTO order_assessment_evidence
                 (order_id, assessment_verdict_hash_sha256, assessment_warnings_hash_sha256,
                  display_verdict_hash_sha256, display_warnings_hash_sha256, recorded_at)
                 VALUES ('ord-up', ?1, ?2, ?3, ?1, ?4)",
                rusqlite::params![h_a, h_b, h_c, t0],
            )
            .is_err(),
        "INSERT OR REPLACE must fail on order_assessment_evidence"
    );
    // Only one REQUESTED row per (account, client_request_key).
    assert!(
        store
            .conn
            .execute(
                "INSERT INTO position_stop_loss_changes
                 (account_id, broker_position_id, client_request_key, sl_order_id,
                  requested_stop_loss, previous_stop_loss, state, operation_id,
                  reason_code, reason_detail, actor, recorded_at)
                 VALUES ('acc-up', 'pos-1', 'key-1', 'sl-1', '1.0980', '1.0970', 'REQUESTED', NULL,
                         'tighten_requested', 'd', 'owner', ?1)",
                rusqlite::params![t0],
            )
            .is_err(),
        "duplicate REQUESTED row must violate the partial unique index"
    );

    let after_insert_snap = snapshot_all_user_tables(&store.conn);
    drop(store);
    let reopened = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(reopened.current_schema_version().unwrap(), 23);
    assert_eq!(snapshot_all_user_tables(&reopened.conn), after_insert_snap);
}

// ---------------------------------------------------------------------------------------------
// P0C-03: SAKSI fill ledger (migration 0023), integrity in both directions, reconstruction.

mod p0c03 {
    use std::collections::BTreeSet;

    use super::*;
    use aiges_saksi_stats::fill::FILL_SIMULATOR_VERSION;
    use aiges_saksi_stats::reconstruct::{
        canonical_text, reconstruct, sha256_hex, simulate_record, LedgerInput, LedgerRecord,
        ReconstructError, StoredResult, LEDGER_FORMAT_VERSION,
    };

    pub(crate) const ACCOUNT: &str = "acc-p0c03";
    pub(crate) const COHORT: SaksiFillCohort = SaksiFillCohort::PrimarySignalQuality;

    fn reference_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/saksi_reference")
    }

    pub(crate) fn all_fixture_ids() -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(reference_dir().join("fixtures"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter_map(|n| n.strip_suffix(".json").map(str::to_string))
            .collect();
        ids.sort();
        ids
    }

    pub(crate) fn record_of(id: &str) -> LedgerRecord {
        let text =
            std::fs::read_to_string(reference_dir().join(format!("fixtures/{id}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let input = LedgerInput::from_fixture(&v).unwrap();
        simulate_record(&input).unwrap()
    }

    /// The fixture id is the signal id inside the ledger: fixtures reuse signal ids.
    pub(crate) fn result_row(id: &str, rec: &LedgerRecord) -> SaksiFillResult {
        SaksiFillResult {
            signal_id: id.to_string(),
            cohort: COHORT,
            account_id: ACCOUNT.to_string(),
            input_json: rec.input_json.clone(),
            input_sha256: rec.input_sha256.clone(),
            price_record_sha256: rec.price_record_sha256.clone(),
            output_json: rec.output_json.clone(),
            output_sha256: rec.output_sha256.clone(),
            status: rec.summary.status.clone(),
            account_ccy: rec.summary.account_ccy.clone(),
            total_pnl: rec.summary.total_pnl.clone(),
            r_multiple: rec.summary.r_multiple.clone(),
        }
    }

    pub(crate) fn run_header(run_id: &str, ids: &[String]) -> SaksiFillRun {
        let manifest = json!({ "fixtures": ids, "source": "tests/saksi_reference/fixtures" });
        let params = json!({ "fill_simulator": FILL_SIMULATOR_VERSION });
        SaksiFillRun {
            run_id: run_id.to_string(),
            simulator_version: FILL_SIMULATOR_VERSION.to_string(),
            ledger_format: LEDGER_FORMAT_VERSION.to_string(),
            params_json: canonical_text(&params),
            manifest_json: canonical_text(&manifest),
            dataset_sha256: sha256_hex(canonical_text(&json!(ids)).as_bytes()),
            data_origin: SaksiDataOrigin::Synthetic,
            recorded_at: sec(0),
        }
    }

    pub(crate) fn signals(ids: &[String]) -> Vec<SaksiFillSignal> {
        ids.iter()
            .map(|id| SaksiFillSignal {
                signal_id: id.clone(),
                cohort: COHORT,
                account_id: ACCOUNT.to_string(),
                decision: SaksiSignalDecision::Trade,
            })
            .collect()
    }

    /// Writes `ids` as one run (results in the given order), stores the price records, and
    /// closes it when `close`.
    pub(crate) fn write_run(
        store: &mut SqliteMarketStore,
        run_id: &str,
        ids: &[String],
        close: bool,
    ) -> Vec<SaksiFillResult> {
        store
            .begin_saksi_fill_run(&run_header(run_id, ids), &signals(ids))
            .unwrap();
        let mut rows = Vec::new();
        for id in ids {
            let rec = record_of(id);
            let sha = store
                .put_saksi_price_record(rec.price_record_json.as_bytes())
                .unwrap();
            assert_eq!(sha, rec.price_record_sha256);
            rows.push(result_row(id, &rec));
        }
        store
            .append_saksi_fill_results(run_id, &rows, sec(1))
            .unwrap();
        if close {
            store.close_saksi_fill_run(run_id, sec(2)).unwrap();
        }
        rows
    }

    /// Rust reconstruction from the database file and price record files only.
    fn rust_reconstruct(db: &Path, run_id: &str) -> (usize, usize) {
        let store = SqliteMarketStore::open_existing_read_only(db).unwrap();
        let (version, rows) = store.closed_saksi_fill_results(run_id).unwrap();
        let mut same = 0;
        for r in &rows {
            let record = store
                .read_saksi_price_record(&r.price_record_sha256)
                .unwrap();
            let stored = StoredResult {
                simulator_version: &version,
                input_json: &r.input_json,
                input_sha256: &r.input_sha256,
                price_record_sha256: &r.price_record_sha256,
                output_json: &r.output_json,
                output_sha256: &r.output_sha256,
            };
            match reconstruct(&stored, record.as_deref()) {
                Ok(()) => same += 1,
                Err(e) => eprintln!("{}: {e:?}", r.signal_id),
            }
        }
        (same, rows.len())
    }

    /// Runs `reconstruct.py` on the ledger and returns its JSON report.
    fn python_reconstruct(db: &Path) -> serde_json::Value {
        let script = reference_dir().join("reconstruct.py");
        for exe in ["python3", "python"] {
            let out = match std::process::Command::new(exe)
                .arg(&script)
                .arg(db)
                .arg("--json")
                .output()
            {
                Ok(o) => o,
                Err(_) => continue,
            };
            let text = String::from_utf8_lossy(&out.stdout);
            let Some(line) = text.lines().last() else {
                panic!(
                    "{exe} reconstruct.py printed nothing: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            };
            return serde_json::from_str(line).unwrap_or_else(|e| {
                panic!(
                    "reconstruct.py output is not JSON ({e}): {text}\n{}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
        }
        panic!("neither python3 nor python is available to run reconstruct.py");
    }

    fn python_counts(rep: &serde_json::Value) -> (i64, i64, i64, usize, usize) {
        let unexplained = rep["differ"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["known"].is_null())
            .count();
        (
            rep["same"].as_i64().unwrap(),
            rep["total"].as_i64().unwrap(),
            rep["P0C-01-A-F3"].as_i64().unwrap(),
            unexplained,
            rep["errors"].as_array().unwrap().len(),
        )
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// Criterion 1 (PoC Bab 5): E-05, E-21 and K-13b from the files only, Rust and Python.
    #[test]
    fn p0c03_poc_e05_e21_k13b_from_files_rust_and_python_agree() {
        let dir = TempDir::new("p0c03-poc");
        let ids = ids(&["E-05", "E-21", "K-13b"]);
        {
            let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
            write_run(&mut store, "poc", &ids, true);
        } // every in-memory object is dropped here
        let (same, total) = rust_reconstruct(&dir.db(), "poc");
        println!("P0C-03 PoC Rust: {same}/{total} output hash sama");
        assert_eq!((same, total), (3, 3));
        let rep = python_reconstruct(&dir.db());
        let (psame, ptotal, known, unexplained, errors) = python_counts(&rep);
        println!("P0C-03 PoC Python: {psame}/{ptotal} field sama, P0C-01-A-F3 {known}, lain {unexplained}, galat {errors}");
        assert_eq!(
            (psame, ptotal, known, unexplained, errors),
            (3, 3, 0, 0, 0),
            "{rep}"
        );
    }

    /// Criterion 2: all reference scenarios written, closed and reconstructed.
    #[test]
    fn p0c03_all_scenarios_reconstruct_with_rust_and_python() {
        let dir = TempDir::new("p0c03-all");
        let ids = all_fixture_ids();
        assert_eq!(ids.len(), 67, "reference scenario count changed");
        {
            let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
            write_run(&mut store, "all", &ids, true);
            assert!(store.check_saksi_fill_ledger().unwrap().is_clean());
        }
        let (same, total) = rust_reconstruct(&dir.db(), "all");
        println!("P0C-03 Rust: {same}/{total} output hash sama");
        assert_eq!((same, total), (67, 67));
        let rep = python_reconstruct(&dir.db());
        let (psame, ptotal, known, unexplained, errors) = python_counts(&rep);
        println!("P0C-03 Python: {psame}/{ptotal} field sama, P0C-01-A-F3 {known}, lain {unexplained}, galat {errors}");
        assert_eq!(
            (psame, ptotal, known, unexplained, errors),
            (67, 67, 0, 0, 0),
            "{rep}"
        );
    }

    /// M1: every input field survives the ledger (the re-read input is identical).
    #[test]
    fn p0c03_every_input_field_round_trips_through_the_ledger_form() {
        for id in all_fixture_ids() {
            let text = std::fs::read_to_string(reference_dir().join(format!("fixtures/{id}.json")))
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let original = LedgerInput::from_fixture(&v).unwrap();
            let rec = simulate_record(&original).unwrap();
            let again = LedgerInput::from_ledger(
                &serde_json::from_str(&rec.input_json).unwrap(),
                &serde_json::from_str(&rec.price_record_json).unwrap(),
            )
            .unwrap();
            assert_eq!(format!("{original:?}"), format!("{again:?}"), "{id}");
        }
    }

    fn stored<'a>(r: &'a SaksiFillResult, version: &'a str) -> StoredResult<'a> {
        StoredResult {
            simulator_version: version,
            input_json: &r.input_json,
            input_sha256: &r.input_sha256,
            price_record_sha256: &r.price_record_sha256,
            output_json: &r.output_json,
            output_sha256: &r.output_sha256,
        }
    }

    /// M7 and the price-record rule: another simulator version is `VersionMismatch`; a missing
    /// or one-byte-changed record is `PriceRecordMismatch`, never "a different result".
    #[test]
    fn p0c03_version_and_price_record_mismatch_are_named_not_different_results() {
        let rec = record_of("E-05");
        let row = result_row("E-05", &rec);
        let bytes = rec.price_record_json.as_bytes();
        assert_eq!(
            reconstruct(&stored(&row, FILL_SIMULATOR_VERSION), Some(bytes)),
            Ok(())
        );
        assert!(matches!(
            reconstruct(&stored(&row, "aiges-saksi-fill-v0.1.0"), Some(bytes)),
            Err(ReconstructError::VersionMismatch { .. })
        ));
        assert!(matches!(
            reconstruct(&stored(&row, FILL_SIMULATOR_VERSION), None),
            Err(ReconstructError::PriceRecordMismatch {
                found_sha256: None,
                ..
            })
        ));
        let mut changed = bytes.to_vec();
        let pos = changed.iter().position(|b| b.is_ascii_digit()).unwrap();
        changed[pos] = if changed[pos] == b'9' {
            b'8'
        } else {
            changed[pos] + 1
        };
        assert!(matches!(
            reconstruct(&stored(&row, FILL_SIMULATOR_VERSION), Some(&changed)),
            Err(ReconstructError::PriceRecordMismatch {
                found_sha256: Some(_),
                ..
            })
        ));
        // A stored output that the simulator does not produce is a different result.
        let mut other = row.clone();
        other.output_json = other.output_json.replace("\"SL\"", "\"TP\"");
        other.output_sha256 = sha256_hex(other.output_json.as_bytes());
        match reconstruct(&stored(&other, FILL_SIMULATOR_VERSION), Some(bytes)) {
            Err(ReconstructError::OutputDiffers { fields, .. }) => {
                assert_eq!(fields, vec!["exit_reason".to_string()])
            }
            other => panic!("expected OutputDiffers, got {other:?}"),
        }
    }

    /// Copies the database (and its price records) and opens a raw connection on the copy with
    /// the triggers of the four ledger tables removed.
    fn tampered_copy(src: &TempDir, label: &str) -> (TempDir, Connection) {
        let dst = TempDir::new(label);
        for suffix in ["", "-wal", "-shm"] {
            let from = PathBuf::from(format!("{}{suffix}", src.db().display()));
            if from.exists() {
                std::fs::copy(&from, format!("{}{suffix}", dst.db().display())).unwrap();
            }
        }
        let rec_dir = src.0.join(SAKSI_PRICE_RECORD_DIR);
        std::fs::create_dir_all(dst.0.join(SAKSI_PRICE_RECORD_DIR)).unwrap();
        for e in std::fs::read_dir(&rec_dir).unwrap() {
            let e = e.unwrap();
            std::fs::copy(
                e.path(),
                dst.0.join(SAKSI_PRICE_RECORD_DIR).join(e.file_name()),
            )
            .unwrap();
        }
        let conn = Connection::open(dst.db()).unwrap();
        let triggers: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'trigger'
                 AND tbl_name LIKE 'saksi_fill_%'",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(triggers.len(), 13);
        for t in triggers {
            conn.execute_batch(&format!("DROP TRIGGER {t}")).unwrap();
        }
        (dst, conn)
    }

    fn closed_ledger(label: &str) -> TempDir {
        let dir = TempDir::new(label);
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        write_run(&mut store, "r1", &ids(&["E-05", "E-21", "K-13b"]), true);
        assert!(store.check_saksi_fill_ledger().unwrap().is_clean());
        dir
    }

    fn key(signal: &str) -> SaksiResultKey {
        SaksiResultKey {
            run_id: "r1".into(),
            signal_id: signal.into(),
            cohort: COHORT.as_str().into(),
            account_id: ACCOUNT.into(),
        }
    }

    fn check(dst: &TempDir, conn: Connection) -> SaksiLedgerIntegrityReport {
        drop(conn);
        let store = SqliteMarketStore::open(&dst.db()).unwrap();
        let rep = store.check_saksi_fill_ledger().unwrap();
        assert!(!rep.is_clean());
        rep
    }

    /// Criterion 3, M2: a result without an expected signal is listed by name.
    #[test]
    fn p0c03_integrity_lists_result_without_signal() {
        let src = closed_ledger("p0c03-orphan-src");
        let (dst, conn) = tampered_copy(&src, "p0c03-orphan");
        conn.execute(
            "INSERT INTO saksi_fill_results
             (run_id, signal_id, cohort, account_id, input_json, input_sha256,
              price_record_sha256, output_json, output_sha256, status, account_ccy,
              total_pnl, r_multiple, recorded_at)
             SELECT run_id, 'GHOST-1', cohort, account_id, input_json, input_sha256,
                    price_record_sha256, output_json, output_sha256, status, account_ccy,
                    total_pnl, r_multiple, recorded_at
             FROM saksi_fill_results WHERE signal_id = 'E-05'",
            [],
        )
        .unwrap();
        let rep = check(&dst, conn);
        assert_eq!(rep.results_without_signal, vec![key("GHOST-1")]);
        assert_eq!(rep.results_after_close, vec![key("GHOST-1")]);
    }

    /// Criterion 3, M3: a TRADE signal without a result in a closed run is listed by name.
    #[test]
    fn p0c03_integrity_lists_signal_without_result() {
        let src = closed_ledger("p0c03-missing-src");
        let (dst, conn) = tampered_copy(&src, "p0c03-missing");
        conn.execute(
            "INSERT INTO saksi_fill_run_signals
             (run_id, signal_id, cohort, account_id, decision, recorded_at)
             VALUES ('r1', 'LOST-7', ?1, ?2, 'TRADE', '2027-01-01T00:00:00Z')",
            params![COHORT.as_str(), ACCOUNT],
        )
        .unwrap();
        let rep = check(&dst, conn);
        assert_eq!(rep.signals_without_result, vec![key("LOST-7")]);
        assert!(rep.results_without_signal.is_empty());
    }

    /// Criterion 3: a stored text that no longer matches its hash is listed by name and kind.
    #[test]
    fn p0c03_integrity_lists_hash_mismatch() {
        let src = closed_ledger("p0c03-hash-src");
        let (dst, conn) = tampered_copy(&src, "p0c03-hash");
        conn.execute(
            "UPDATE saksi_fill_results SET output_json = replace(output_json, '\"SL\"', '\"TP\"')
             WHERE signal_id = 'E-05'",
            [],
        )
        .unwrap();
        let sha: String = conn
            .query_row(
                "SELECT price_record_sha256 FROM saksi_fill_results WHERE signal_id = 'E-21'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let path = dst
            .0
            .join(SAKSI_PRICE_RECORD_DIR)
            .join(format!("{sha}.json"));
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.push(b' ');
        std::fs::write(&path, bytes).unwrap();
        let rep = check(&dst, conn);
        assert!(rep
            .hash_mismatches
            .contains(&(key("E-05"), "output".to_string())));
        assert!(rep
            .hash_mismatches
            .contains(&(key("E-21"), "price_record".to_string())));
        // The untouched result is not listed.
        assert!(!rep
            .hash_mismatches
            .iter()
            .any(|(k, _)| k.signal_id == "K-13b"));
    }

    /// Criterion 3, M6: a summary column that disagrees with the JSON is listed by column.
    #[test]
    fn p0c03_integrity_lists_summary_column_mismatch() {
        let src = closed_ledger("p0c03-summary-src");
        let (dst, conn) = tampered_copy(&src, "p0c03-summary");
        conn.execute(
            "UPDATE saksi_fill_results SET total_pnl = '999.99' WHERE signal_id = 'E-05'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE saksi_fill_results SET status = 'EXPIRED_UNFILLED' WHERE signal_id = 'K-13b'",
            [],
        )
        .unwrap();
        let rep = check(&dst, conn);
        assert_eq!(
            rep.summary_mismatches,
            vec![
                (key("E-05"), "total_pnl".to_string()),
                (key("K-13b"), "status".to_string())
            ]
        );
        assert!(rep.hash_mismatches.is_empty());
    }

    /// Criterion 3: a closure digest (or count) that does not match the rows is listed by run.
    #[test]
    fn p0c03_integrity_lists_digest_mismatch() {
        let src = closed_ledger("p0c03-digest-src");
        let (dst, conn) = tampered_copy(&src, "p0c03-digest");
        conn.execute(
            "UPDATE saksi_fill_run_closures SET results_digest_sha256 = ?1 WHERE run_id = 'r1'",
            params!["0".repeat(64)],
        )
        .unwrap();
        let rep = check(&dst, conn);
        assert_eq!(
            rep.digest_mismatches,
            vec![("r1".to_string(), "results_digest".to_string())]
        );
    }

    /// M8: the closure digest does not depend on the order the results were written in.
    #[test]
    fn p0c03_digest_does_not_depend_on_result_order() {
        let forward = ids(&["E-05", "E-21", "K-13b", "E-01"]);
        let mut backward = forward.clone();
        backward.reverse();
        let digest = |order: &[String]| {
            let dir = TempDir::new("p0c03-order");
            let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
            write_run(&mut store, "same-run", order, true);
            store.saksi_fill_run_closure("same-run").unwrap().unwrap()
        };
        let (a, b) = (digest(&forward), digest(&backward));
        assert_eq!(a.results_digest_sha256, b.results_digest_sha256);
        assert_eq!(a.counts_json, b.counts_json);
        // ...but it does depend on the content.
        let rows = |o: &'static str| ["s", "c", "a", "i", "p", o];
        assert_ne!(
            saksi_fill_results_digest("x", &[rows("1"), rows("2")]),
            saksi_fill_results_digest("x", &[rows("1"), rows("3")])
        );
        assert_eq!(
            saksi_fill_results_digest(
                "x",
                &[
                    ["b", "c", "a", "i", "p", "o"],
                    ["a", "c", "a", "i", "p", "o"]
                ]
            ),
            saksi_fill_results_digest(
                "x",
                &[
                    ["a", "c", "a", "i", "p", "o"],
                    ["b", "c", "a", "i", "p", "o"]
                ]
            )
        );
    }

    /// The digest rule is the same in `reconstruct.py` (`test_digest_is_order_independent_and_matches_rust`).
    #[test]
    fn p0c03_digest_matches_python_constant() {
        assert_eq!(
            saksi_fill_results_digest(
                "x",
                &[
                    ["b", "c", "a", "i", "p", "o"],
                    ["a", "c", "a", "i", "p", "o"]
                ]
            ),
            "9444e4fbcdeaf67934ca9a83a967da061adc7169a40fe8d7291c2ba7e2675c31"
        );
    }

    /// Criterion 4, M4: a closed run refuses new results, through the store and through SQL.
    #[test]
    fn p0c03_closed_run_refuses_new_results() {
        let dir = TempDir::new("p0c03-closed");
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        let all = ids(&["E-05", "E-21"]);
        store
            .begin_saksi_fill_run(&run_header("c1", &all), &signals(&all))
            .unwrap();
        let rec = record_of("E-05");
        store
            .put_saksi_price_record(rec.price_record_json.as_bytes())
            .unwrap();
        store
            .append_saksi_fill_results("c1", &[result_row("E-05", &rec)], sec(1))
            .unwrap();
        // Closing with a missing result is refused and names the signal.
        let closing = store.close_saksi_fill_run("c1", sec(2));
        assert!(
            closing.is_err(),
            "closing with a missing result must be refused: {closing:?}"
        );
        let err = closing.unwrap_err().to_string();
        assert!(
            err.contains("c1/E-21/primary_signal_quality/acc-p0c03"),
            "{err}"
        );
        let rec21 = record_of("E-21");
        store
            .put_saksi_price_record(rec21.price_record_json.as_bytes())
            .unwrap();
        store
            .append_saksi_fill_results("c1", &[result_row("E-21", &rec21)], sec(1))
            .unwrap();
        store.close_saksi_fill_run("c1", sec(2)).unwrap();
        assert_eq!(
            store.saksi_fill_run_state("c1").unwrap(),
            Some(SaksiFillRunState::Closed)
        );
        let again = store
            .append_saksi_fill_results("c1", &[result_row("E-05", &rec)], sec(3))
            .unwrap_err()
            .to_string();
        assert!(again.contains("accepts no new results"), "{again}");
        let sql = store.conn.execute(
            "INSERT INTO saksi_fill_results
             (run_id, signal_id, cohort, account_id, input_json, input_sha256,
              price_record_sha256, output_json, output_sha256, status, account_ccy,
              total_pnl, r_multiple, recorded_at)
             SELECT run_id, 'NEW', cohort, account_id, input_json, input_sha256,
                    price_record_sha256, output_json, output_sha256, status, account_ccy,
                    total_pnl, r_multiple, recorded_at
             FROM saksi_fill_results WHERE signal_id = 'E-05'",
            [],
        );
        assert!(sql.unwrap_err().to_string().contains("run is closed"));
        assert!(store.close_saksi_fill_run("c1", sec(4)).is_err());
        assert_eq!(count(&store.conn, "saksi_fill_results"), 2);
    }

    /// `FR-SAKSI-05`: ABSTAIN is no trade result; its count is in the closure.
    #[test]
    fn p0c03_abstain_is_counted_at_close_and_has_no_result() {
        let dir = TempDir::new("p0c03-abstain");
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        let mut sigs = signals(&ids(&["E-05"]));
        sigs.push(SaksiFillSignal {
            signal_id: "ABST-1".into(),
            cohort: COHORT,
            account_id: ACCOUNT.into(),
            decision: SaksiSignalDecision::Abstain,
        });
        store
            .begin_saksi_fill_run(&run_header("a1", &ids(&["E-05"])), &sigs)
            .unwrap();
        let rec = record_of("E-05");
        store
            .put_saksi_price_record(rec.price_record_json.as_bytes())
            .unwrap();
        let err = store
            .append_saksi_fill_results("a1", &[result_row("ABST-1", &rec)], sec(1))
            .unwrap_err()
            .to_string();
        assert!(err.contains("ABSTAIN"), "{err}");
        let err = store
            .append_saksi_fill_results("a1", &[result_row("UNLISTED", &rec)], sec(1))
            .unwrap_err()
            .to_string();
        assert!(err.contains("not in the run"), "{err}");
        store
            .append_saksi_fill_results("a1", &[result_row("E-05", &rec)], sec(1))
            .unwrap();
        let c = store.close_saksi_fill_run("a1", sec(2)).unwrap();
        assert_eq!(
            (c.expected_count, c.abstain_count, c.result_count),
            (1, 1, 1)
        );
        assert!(c.counts_json.contains("\"abstain\":1"), "{}", c.counts_json);
    }

    /// One signal can have a different result per account: the unique key includes the account.
    #[test]
    fn p0c03_same_signal_has_one_result_per_account() {
        let dir = TempDir::new("p0c03-accounts");
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        let mut sigs = signals(&ids(&["E-05"]));
        sigs.push(SaksiFillSignal {
            account_id: "acc-two".into(),
            ..sigs[0].clone()
        });
        store
            .begin_saksi_fill_run(&run_header("m1", &ids(&["E-05"])), &sigs)
            .unwrap();
        let rec = record_of("E-05");
        store
            .put_saksi_price_record(rec.price_record_json.as_bytes())
            .unwrap();
        let mut second = result_row("E-05", &rec);
        second.account_id = "acc-two".into();
        store
            .append_saksi_fill_results("m1", &[result_row("E-05", &rec), second], sec(1))
            .unwrap();
        store.close_saksi_fill_run("m1", sec(2)).unwrap();
        assert_eq!(count(&store.conn, "saksi_fill_results"), 2);
    }

    /// Criterion 4: two writers appending the same results at the same time leave one copy.
    #[test]
    fn p0c03_two_concurrent_writers_do_not_duplicate_results() {
        let dir = TempDir::new("p0c03-writers");
        let all = all_fixture_ids();
        {
            let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
            store
                .begin_saksi_fill_run(&run_header("w1", &all), &signals(&all))
                .unwrap();
        }
        let rows: Vec<SaksiFillResult> = {
            let store = SqliteMarketStore::open(&dir.db()).unwrap();
            all.iter()
                .map(|id| {
                    let rec = record_of(id);
                    store
                        .put_saksi_price_record(rec.price_record_json.as_bytes())
                        .unwrap();
                    result_row(id, &rec)
                })
                .collect()
        };
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (db, rows, barrier) = (dir.db(), rows.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let mut store = SqliteMarketStore::open(&db).unwrap();
                    barrier.wait();
                    rows.iter()
                        .map(|r| {
                            store
                                .append_saksi_fill_results("w1", std::slice::from_ref(r), sec(1))
                                .is_ok()
                        })
                        .filter(|ok| *ok)
                        .count()
                })
            })
            .collect();
        let written: Vec<usize> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(written.iter().sum::<usize>(), all.len(), "{written:?}");
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        let distinct: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(DISTINCT signal_id || '|' || cohort || '|' || account_id)
                 FROM saksi_fill_results",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count(&store.conn, "saksi_fill_results"), all.len() as i64);
        assert_eq!(distinct, all.len() as i64);
        store.close_saksi_fill_run("w1", sec(2)).unwrap();
        assert!(store.check_saksi_fill_ledger().unwrap().is_clean());
    }

    const CHILD_ENV: &str = "AIGES_P0C03_CHILD_DB";

    /// Child half of the SIGKILL test: writes results one by one and never finishes.
    #[test]
    #[ignore = "run only as the child process of p0c03_sigkill_mid_run_*"]
    fn p0c03_sigkill_child_writer() {
        let Ok(db) = std::env::var(CHILD_ENV) else {
            return;
        };
        let db = PathBuf::from(db);
        let all = all_fixture_ids();
        let mut store = SqliteMarketStore::open(&db).unwrap();
        store
            .begin_saksi_fill_run(&run_header("killed", &all), &signals(&all))
            .unwrap();
        for (n, id) in all.iter().enumerate() {
            let rec = record_of(id);
            store
                .put_saksi_price_record(rec.price_record_json.as_bytes())
                .unwrap();
            store
                .append_saksi_fill_results("killed", &[result_row(id, &rec)], sec(1))
                .unwrap();
            if n == 9 {
                std::fs::write(db.with_extension("ten"), b"10").unwrap();
            }
            if n >= 9 {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        // Never reached in the test: the parent kills this process first.
        std::thread::sleep(Duration::from_secs(600));
    }

    /// Criterion 5: SIGKILL in the middle of a run leaves a readable database, a visibly
    /// unfinished run, and a run that can be resumed or abandoned without deleting rows.
    #[test]
    fn p0c03_sigkill_mid_run_leaves_open_run_that_can_resume_or_be_abandoned() {
        let dir = TempDir::new("p0c03-kill");
        drop(SqliteMarketStore::open(&dir.db()).unwrap());
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "integrity_tests::p0c03::p0c03_sigkill_child_writer",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, dir.db())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let marker = dir.db().with_extension("ten");
        let start = std::time::Instant::now();
        while !marker.exists() {
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "child never wrote 10 results"
            );
            if let Ok(Some(status)) = child.try_wait() {
                panic!("child exited early: {status}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        child.kill().unwrap(); // SIGKILL on Unix, TerminateProcess on Windows
        child.wait().unwrap();

        let copy = TempDir::new("p0c03-kill-copy");
        for suffix in ["", "-wal", "-shm"] {
            let from = PathBuf::from(format!("{}{suffix}", dir.db().display()));
            if from.exists() {
                std::fs::copy(&from, format!("{}{suffix}", copy.db().display())).unwrap();
            }
        }
        std::fs::create_dir_all(copy.0.join(SAKSI_PRICE_RECORD_DIR)).unwrap();
        for e in std::fs::read_dir(dir.0.join(SAKSI_PRICE_RECORD_DIR)).unwrap() {
            let e = e.unwrap();
            std::fs::copy(
                e.path(),
                copy.0.join(SAKSI_PRICE_RECORD_DIR).join(e.file_name()),
            )
            .unwrap();
        }

        let all = all_fixture_ids();
        // Resume on the original.
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
        assert_eq!(
            store.open_saksi_fill_runs().unwrap(),
            vec!["killed".to_string()]
        );
        assert_eq!(
            store.saksi_fill_run_state("killed").unwrap(),
            Some(SaksiFillRunState::Open)
        );
        assert!(store.closed_saksi_fill_results("killed").is_err());
        let written = count(&store.conn, "saksi_fill_results");
        assert!(written >= 10 && (written as usize) < all.len(), "{written}");
        let have: BTreeSet<String> = store
            .conn
            .prepare("SELECT signal_id FROM saksi_fill_results")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let rest: Vec<SaksiFillResult> = all
            .iter()
            .filter(|id| !have.contains(*id))
            .map(|id| {
                let rec = record_of(id);
                store
                    .put_saksi_price_record(rec.price_record_json.as_bytes())
                    .unwrap();
                result_row(id, &rec)
            })
            .collect();
        store
            .append_saksi_fill_results("killed", &rest, sec(5))
            .unwrap();
        let c = store.close_saksi_fill_run("killed", sec(6)).unwrap();
        assert_eq!(c.result_count, all.len() as i64);
        assert!(store.check_saksi_fill_ledger().unwrap().is_clean());
        drop(store);
        assert_eq!(rust_reconstruct(&dir.db(), "killed"), (67, 67));

        // Abandon on the copy: nothing is deleted and the run is never reported.
        let mut store = SqliteMarketStore::open(&copy.db()).unwrap();
        let before = count(&store.conn, "saksi_fill_results");
        assert_eq!(before, written);
        let c = store
            .abandon_saksi_fill_run("killed", "writer killed", sec(7))
            .unwrap();
        assert_eq!(c.missing_count, all.len() as i64 - written);
        assert_eq!(count(&store.conn, "saksi_fill_results"), before);
        assert_eq!(
            store.saksi_fill_run_state("killed").unwrap(),
            Some(SaksiFillRunState::Abandoned)
        );
        assert!(store.closed_saksi_fill_results("killed").is_err());
        assert!(store.check_saksi_fill_ledger().unwrap().is_clean());
        assert!(store.open_saksi_fill_runs().unwrap().is_empty());
    }

    /// Criterion 6, M5: a populated v22 database upgrades to v23 without changing old rows, and
    /// each of the four new tables refuses UPDATE, DELETE and INSERT OR REPLACE.
    #[test]
    fn p0c03_upgrade_v22_to_v23_keeps_rows_and_new_tables_are_append_only() {
        let dir = TempDir::new("p0c03-upgrade");
        let before = {
            let mut conn = Connection::open(dir.db()).unwrap();
            conn.execute_batch(CONNECTION_PRAGMAS).unwrap();
            let applied = migrations::migrate(&mut conn, &migrations::MIGRATIONS[..22]).unwrap();
            assert_eq!(applied.last().copied(), Some(22));
            conn.execute(
                "INSERT INTO kill_switch_events
                 (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
                 VALUES ('account', 'acc-up', 'inactive', 'manual', 'manual_deactivation', 'init', 'owner', '2027-02-01T03:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO position_stop_loss_changes
                 (account_id, broker_position_id, client_request_key, sl_order_id,
                  requested_stop_loss, previous_stop_loss, state, operation_id, reason_code,
                  reason_detail, actor, recorded_at)
                 VALUES ('acc-up', 'pos-1', 'key-1', 'sl-1', '1.0900', '1.0800', 'REQUESTED',
                         NULL, 'owner_change', 'seed', 'owner', '2027-02-01T03:00:00Z')",
                [],
            )
            .unwrap();
            snapshot_all_user_tables(&conn)
        };
        let mut store = SqliteMarketStore::open(&dir.db()).unwrap();
        assert_eq!(store.current_schema_version().unwrap(), 23);
        let after = snapshot_all_user_tables(&store.conn);
        for (tbl, v) in &before {
            assert_eq!(
                after.get(tbl),
                Some(v),
                "table '{tbl}' changed during v22 -> v23"
            );
        }
        let new_tables = [
            ("saksi_fill_runs", "run_id"),
            ("saksi_fill_run_signals", "signal_id"),
            ("saksi_fill_results", "status"),
            ("saksi_fill_run_closures", "reason"),
        ];
        for (tbl, _) in new_tables {
            assert_eq!(after.get(tbl).map(|(c, _)| *c), Some(0), "{tbl}");
        }
        write_run(&mut store, "u1", &ids(&["E-05"]), true);
        for (tbl, col) in new_tables {
            assert_eq!(count(&store.conn, tbl), 1, "{tbl}");
            let upd = store
                .conn
                .execute(&format!("UPDATE {tbl} SET {col} = {col} || 'x'"), []);
            assert!(
                matches!(&upd, Err(e) if e.to_string().contains("append-only")),
                "{tbl} UPDATE: {upd:?}"
            );
            let del = store.conn.execute(&format!("DELETE FROM {tbl}"), []);
            assert!(
                matches!(&del, Err(e) if e.to_string().contains("append-only")),
                "{tbl} DELETE: {del:?}"
            );
            let rep = store.conn.execute(
                &format!("INSERT OR REPLACE INTO {tbl} SELECT * FROM {tbl}"),
                [],
            );
            assert!(rep.is_err(), "{tbl} INSERT OR REPLACE");
            assert_eq!(count(&store.conn, tbl), 1, "{tbl}");
        }
    }
}
