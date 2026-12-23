use std::path::{Path, PathBuf};

use aiges_data::bei_e0x3_xml::parse_e0x3_xml;
use aiges_data::ingest_bei_directory;
use aiges_data::validator::{validate_and_merge_identities, validate_daily_bars};
use aiges_domain::{
    DailyBar, DataOriginClass, DataQuality, Decimal, EquityReference, InstrumentRegistration, Isin,
    ListingId, PriceAdjustmentBasis, QuarantineReason, QuarantineSeverity, Symbol, TimestampSet,
    VenueSegment,
};
use aiges_storage::SqliteMarketStore;
use chrono::NaiveDate;
use rust_decimal_macros::dec;

fn sample_bar(ticker: &str, close: Decimal) -> DailyBar {
    DailyBar {
        listing_id: ListingId::new(&format!("bei:IDX:{}:MB", ticker)).unwrap(),
        symbol: Symbol::new(ticker).unwrap(),
        isin: None,
        segment: VenueSegment::new("MB").unwrap(),
        trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        prev_close: Some(close),
        open: None,
        high: Some(close + dec!(100)),
        low: Some(close - dec!(100)),
        close,
        change: Some(Decimal::ZERO),
        volume: Some(1_000),
        value: Some(close * dec!(1_000)),
        frequency: Some(10),
        offer: Some(close + dec!(25)),
        offer_volume: Some(500),
        bid: Some(close),
        bid_volume: Some(500),
        remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        source_product: "unit_test".to_string(),
        source_file: "unit.txt".to_string(),
        timestamps: TimestampSet::received(
            aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        ),
    }
}

#[test]
fn validator_rejects_anomalies_duplicates_and_crossed_quotes_fail_closed() {
    let valid_bar = sample_bar("BBCA", dec!(34_000));
    let dup_bar = sample_bar("BBCA", dec!(34_000));

    let mut bad_ohlc = sample_bar("TLKM", dec!(3_500));
    bad_ohlc.high = Some(dec!(3_400));
    bad_ohlc.low = Some(dec!(3_600));

    let mut zero_close = sample_bar("BBRI", Decimal::ZERO);
    zero_close.high = Some(Decimal::ZERO);
    zero_close.low = Some(Decimal::ZERO);

    let mut crossed_quote = sample_bar("BMRI", dec!(6_500));
    crossed_quote.bid = Some(dec!(6_525));
    crossed_quote.offer = Some(dec!(6_500));

    let mut missing_src = sample_bar("ASII", dec!(6_000));
    missing_src.source_product.clear();

    let res = validate_daily_bars(vec![
        valid_bar,
        dup_bar,
        bad_ohlc,
        zero_close,
        crossed_quote,
        missing_src,
    ]);

    assert_eq!(res.valid.len(), 1, "only the 1 clean bar must pass");
    assert_eq!(res.invalid.len(), 5, "all 5 defective bars must be INVALID");
    assert!(
        res.invalid
            .iter()
            .all(|b| b.data_quality == DataQuality::Invalid),
        "rejected bars must be marked INVALID before quarantine"
    );
    assert_eq!(
        res.quarantine.len(),
        5,
        "all 5 defective bars must be quarantined"
    );
    assert!(res
        .quarantine
        .iter()
        .all(|q| q.severity == QuarantineSeverity::Rejected));
    assert!(
        res.valid
            .iter()
            .all(|b| b.data_quality == DataQuality::Fresh),
        "validated bars must be FRESH (valid for their period)"
    );
    assert!(
        res.quarantine
            .iter()
            .all(|q| q.data_quality == DataQuality::Quarantined),
        "quarantined records must carry QUARANTINED quality"
    );

    let reasons: Vec<QuarantineReason> = res.quarantine.iter().map(|q| q.reason).collect();
    assert!(reasons.contains(&QuarantineReason::DuplicateRecord));
    assert!(reasons.contains(&QuarantineReason::OhlcInvariantViolation));
    assert!(reasons.contains(&QuarantineReason::NegativeOrZeroPrice));
    assert!(reasons.contains(&QuarantineReason::CrossedBidOffer));
    assert!(reasons.contains(&QuarantineReason::MissingSourceIdentity));
}

#[test]
fn identity_keeps_ticker_and_isin_separate_and_quarantines_conflicts() {
    assert!(
        Isin::new("BBCA").is_err(),
        "ticker must never validate as ISIN"
    );
    assert!(Isin::new("ID1000109507").is_ok());

    let symbol = aiges_data::bei_identity::bei_symbol("BBCA").unwrap();
    let rg = aiges_data::bei_identity::bei_segment("RG").unwrap();
    let id1 = InstrumentRegistration {
        instrument: aiges_data::bei_identity::equity_instrument(
            &symbol,
            Some(&Isin::new("ID1000109507").unwrap()),
        )
        .unwrap(),
        listing: aiges_data::bei_identity::equity_listing(&symbol, &rg).unwrap(),
        name: None,
        equity: Some(EquityReference {
            issuer_id: Some(100),
            ipo_price: Some(1400),
            listed_shares: Some(24_408_459_900),
            tradeable_shares: Some(24_408_459_900),
        }),
        delisting_or_maturity_date: None,
        source_product: "idx_itch_basic".to_string(),
    };
    let mut conflicting = id1.clone();
    conflicting.instrument = aiges_data::bei_identity::equity_instrument(
        &symbol,
        Some(&Isin::new("ID9999999999").unwrap()),
    )
    .unwrap();

    let (merged, quarantine) = validate_and_merge_identities(vec![id1, conflicting]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].isin().unwrap().as_str(), "ID1000109507");
    assert_eq!(quarantine.len(), 1);
    assert_eq!(quarantine[0].reason, QuarantineReason::TickerIsinConflict);
}

#[test]
fn e0x3_xml_detects_post_ex_date_revision_and_leaves_isin_none() {
    let xml = r#"
    <mwData>
      <req>
        <raw>
          <formData>
            <header>
              <formCode>E0X3</formCode>
              <formName>Keterbukaan Informasi terkait Aksi Korporasi</formName>
              <dataVersion>2</dataVersion>
              <submitDateTime>2024-09-30T10:15:30</submitDateTime>
              <kodeEmiten>BEEF</kodeEmiten>
              <namaEmiten>PT Estika Tata Tiara Tbk.</namaEmiten>
              <statusEmiten>tercatat</statusEmiten>
            </header>
            <body>
              <jenisForm>Saham Bonus</jenisForm>
            </body>
          </formData>
        </raw>
        <evenList>
          <even>
            <korpDividen>
              <tglCum>2024-09-25</tglCum>
              <tglExRegulerDanNegosiasi>2024-09-26</tglExRegulerDanNegosiasi>
              <tglDPS>2024-09-27 15:00:00</tglDPS>
            </korpDividen>
          </even>
        </evenList>
      </req>
    </mwData>"#;

    let (events, quarantine) = parse_e0x3_xml(
        xml,
        "idx_data_reference_e0x3",
        "sample_e0x3.txt",
        aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
    )
    .unwrap();

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].symbol.as_str(), "BEEF");
    assert!(
        events[0].isin.is_none(),
        "E0X3 XML must never fabricate ISIN"
    );
    assert_eq!(events[0].data_version, 2);
    assert!(events[0].is_post_ex_revision);
    // `submitDateTime` carries no offset: kept verbatim, never turned into an availability instant.
    assert_eq!(events[0].timestamps.available_at, None);
    assert_eq!(events[0].timestamps.source_published_at, None);
    assert_eq!(
        events[0].timestamps.source_time_raw.as_deref(),
        Some("2024-09-30T10:15:30")
    );
    assert_eq!(quarantine.len(), 1);
    assert_eq!(
        quarantine[0].reason,
        QuarantineReason::PostExDateCorporateActionRevision
    );
}

fn bei_samples_dir() -> PathBuf {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    match std::env::var_os("AIGES_BEI_SAMPLES_DIR").filter(|value| !value.is_empty()) {
        Some(raw) => {
            let configured = PathBuf::from(raw);
            if configured.is_absolute() {
                configured
            } else {
                workspace_root.join(configured)
            }
        }
        None => workspace_root.join("research/p0-a/bei"),
    }
}

#[test]
fn end_to_end_live_bei_samples_sqlite_roundtrip_and_reproducibility() {
    let bei_dir = bei_samples_dir();
    if !bei_dir.join("idx-equity-eod-professional.zip").exists() {
        // Guard for environments where proprietary BEI sample ZIPs are not downloaded locally.
        eprintln!(
            "SKIPPED: live BEI E2E test — sample ZIPs not present at {} (set AIGES_BEI_SAMPLES_DIR to override)",
            bei_dir.display()
        );
        return;
    }

    let b1 = ingest_bei_directory(
        &bei_dir,
        DataOriginClass::OfficialSchemaSample,
        aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
    )
    .unwrap();
    let b2 = ingest_bei_directory(
        &bei_dir,
        DataOriginClass::OfficialSchemaSample,
        aiges_domain::utc_from_text("2026-12-15T12:00:00Z").unwrap(),
    )
    .unwrap();

    // 1. Provenance: all 8 BEI official samples registered
    assert_eq!(b1.artifacts.len(), 8);
    assert_eq!(
        b1.observations.len(),
        b1.daily_bars.len(),
        "BEI adapter must emit one normalized universal observation per daily bar"
    );
    assert!(b1
        .observations
        .iter()
        .all(|o| matches!(o.kind, aiges_domain::ObservationKind::Bar(_))));

    // 2. Reproducibility: identical canonical digest across different wall-clock timestamps
    assert_eq!(
        b1.provenance.canonical_digest_sha256,
        b2.provenance.canonical_digest_sha256
    );

    // 3. Empirical invariants verified from actual BEI files
    assert!(b1.report.instruments_with_verified_isin >= 2_500);
    assert!(
        b1.report.daily_bars_with_open > 500,
        "SO*.DBF must supply Open prices"
    );
    assert!(
        b1.report.daily_bars_missing_open > 30_000,
        "EoD Basic/Prof lack Open"
    );
    assert!(
        b1.report.index_bars_valid > 900,
        "IX indices including IHSG must parse"
    );
    assert_eq!(b1.report.corporate_actions_valid, 1);
    assert_eq!(b1.report.corporate_actions_post_ex_revisions, 1);
    assert_eq!(b1.report.trading_state_events_valid, 2_424);

    // 4. SQLite persistence + readback + cross-run DB digest reproducibility
    let dir = tempfile::tempdir().unwrap();
    let db1_path = dir.path().join("run1.sqlite");
    let db2_path = dir.path().join("run2.sqlite");

    let mut s1 = SqliteMarketStore::open(&db1_path).unwrap();
    s1.persist_ingestion(
        &b1.provenance,
        &b1.artifacts,
        &b1.instruments,
        &b1.daily_bars,
        &b1.index_bars,
        &b1.corporate_actions,
        &b1.trading_states,
        &b1.quarantine,
    )
    .unwrap();

    let mut s2 = SqliteMarketStore::open(&db2_path).unwrap();
    s2.persist_ingestion(
        &b2.provenance,
        &b2.artifacts,
        &b2.instruments,
        &b2.daily_bars,
        &b2.index_bars,
        &b2.corporate_actions,
        &b2.trading_states,
        &b2.quarantine,
    )
    .unwrap();

    let r1 = s1.readback_summary().unwrap();
    let r2 = s2.readback_summary().unwrap();
    assert_eq!(
        r1, r2,
        "SQLite readback summary and DB canonical digest must match identically"
    );

    // 5. Identity separation readback: BBCA lookup by verified ISIN
    let bbca_ids = s1.query_tickers_by_isin("ID1000109507").unwrap();
    assert!(!bbca_ids.is_empty());
    assert!(bbca_ids.iter().all(|(t, _, _)| t == "BBCA"));

    let bbca_bars = s1.query_daily_bars_by_ticker("BBCA", 5).unwrap();
    assert!(!bbca_bars.is_empty());
    assert!(bbca_bars
        .iter()
        .all(|b| b.isin.as_deref() == Some("ID1000109507")));

    // 6. Vertical Slice #2: Data -> Shared MarketProfile -> Research -> 2-Tier Risk -> Event -> SQLite
    let decision_date = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
    // Recorded after the seeded legacy calendar's recorded_at so point-in-time
    // Market Clock selection can see the database calendar.
    let decision_time = aiges_domain::utc_from_text("2030-01-01T00:00:00Z").unwrap();
    let prof_bars = s1
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap();
    let ihsg = s1.load_index_bars_by_name("Composite Index").unwrap();
    let cas = s1.load_corporate_actions().unwrap();
    let calendars = s1.load_venue_calendars().unwrap();
    let listing_venues = s1.load_listing_venues().unwrap();
    assert!(calendars
        .iter()
        .any(|c| c.calendar_id == "legacy-idx-calendar-v0"
            && c.source == "legacy_hardcoded_unverified"));
    assert!(!prof_bars.is_empty());
    assert!(!ihsg.is_empty());

    let ctx = aiges_research::build_market_context(decision_date, decision_time, &ihsg, &prof_bars);
    assert!(ctx.ihsg_close.is_some());
    assert!(ctx.top_movers_derived.iter().all(|m| m.context_only));

    let rules = aiges_domain::load_master_rules_from_str(include_str!(
        "../../../config/master_rules.idx_exploratory_p0.toml"
    ))
    .expect("repo rules config must load");
    let cost = aiges_domain::load_cost_model_from_str(include_str!(
        "../../../config/cost_model.idx_exploratory_v0_2.toml"
    ))
    .expect("repo cost config must load");
    let profile_spec = aiges_domain::load_market_profile_spec_from_str(include_str!(
        "../../../config/market_profile.idx_equity_v0_1.toml"
    ))
    .expect("repo market profile config must load");
    let event_config = aiges_domain::load_event_gate_config_from_str(include_str!(
        "../../../config/event_gate.idx_exploratory_v0_1.toml"
    ))
    .expect("repo event gate config must load");
    let port = aiges_risk_event::PortfolioState::empty(dec!(100_000_000));

    let mut by_listing: std::collections::BTreeMap<String, Vec<DailyBar>> =
        std::collections::BTreeMap::new();
    for b in prof_bars {
        by_listing
            .entry(b.listing_id.as_str().to_string())
            .or_default()
            .push(b);
    }

    let mut derivations = Vec::new();
    let mut evaluated = Vec::new();
    for (_t, t_bars) in by_listing {
        let last = t_bars.last().unwrap();
        let isin = t_bars.iter().find_map(|b| b.isin.clone());
        let derivation = aiges_research::derive_market_profile(
            &profile_spec,
            last.listing_id.clone(),
            last.symbol.clone(),
            isin.clone(),
            &t_bars,
            decision_date,
            decision_time,
            false,
            decision_time,
        );
        let profile = &derivation.profile;
        let derived = &derivation.derived;
        let research = aiges_research::evaluate_strategy(
            aiges_research::BASELINE_PATTERN_ID,
            &aiges_research::ResearchContext {
                ticker: &last.symbol,
                isin: isin.as_ref(),
                board: &last.segment,
                bars_all: &t_bars,
                decision_date,
                profile,
                derived,
                market_context: &ctx,
            },
        )
        .unwrap();
        let d_bar = t_bars.iter().find(|b| b.trade_date == decision_date);
        let risk = aiges_risk_event::evaluate_risk(&research, profile, &rules, &cost, &port);
        let clock = aiges_risk_event::evaluate_market_clock(
            &last.listing_id,
            listing_venues.get(&last.listing_id),
            decision_date,
            decision_time,
            &calendars,
        );
        let event = aiges_risk_event::evaluate_event_gate(
            decision_date,
            decision_time,
            d_bar,
            profile,
            &cas,
            &clock,
            &event_config,
        );
        let rec = aiges_risk_event::combine_decisions(research, risk, event);

        // Enforce strict invariant: ABSTAIN never carries synthetic candidate parameters
        if rec.research.research_decision != aiges_domain::ResearchDecision::SignalCandidate {
            assert!(rec.research.candidate.is_none());
            assert!(!rec.eligible_for_saksi_primary);
            assert!(!rec.counterfactual_eligible);
        } else {
            assert!(rec.research.candidate.is_some());
            assert!(rec.eligible_for_saksi_primary ^ rec.counterfactual_eligible);
        }
        assert_eq!(rec.event.macro_calendar_status, "deferred_no_provider");

        derivations.push(derivation);
        evaluated.push(rec);
    }

    let decision_ids = s1
        .persist_research_evaluation(&derivations, &evaluated)
        .unwrap();
    assert_eq!(
        s1.count_evaluated_research_records().unwrap(),
        evaluated.len()
    );
    assert!(evaluated.len() > 700);

    // 7. Vertical Slice #3: SAKSI Shadow Simulation + Tier-2 Portfolio + Append-Only Evidence Ledger + Golden Replay
    let prof_bars_saksi = s1
        .load_daily_bars_by_source("idx_equity_eod_professional")
        .unwrap();
    let mut saksi_bars_map: std::collections::BTreeMap<String, Vec<DailyBar>> =
        std::collections::BTreeMap::new();
    for b in &prof_bars_saksi {
        saksi_bars_map
            .entry(b.listing_id.as_str().to_string())
            .or_default()
            .push(b.clone());
    }
    let mut saksi_profiles_map: std::collections::BTreeMap<String, aiges_domain::MarketProfile> =
        std::collections::BTreeMap::new();
    for d in &derivations {
        saksi_profiles_map.insert(d.profile.listing_id.as_str().to_string(), d.profile.clone());
    }

    let sim1 = aiges_saksi_stats::run_saksi_simulation(
        &evaluated,
        &saksi_bars_map,
        &saksi_profiles_map,
        &rules,
        &cost,
        dec!(100_000_000),
        DataOriginClass::OfficialSchemaSample,
        10,
        aiges_domain::utc_from_text("2026-12-16T00:00:00Z").unwrap(),
    )
    .unwrap();
    let sim2 = aiges_saksi_stats::run_saksi_simulation(
        &evaluated,
        &saksi_bars_map,
        &saksi_profiles_map,
        &rules,
        &cost,
        dec!(100_000_000),
        DataOriginClass::OfficialSchemaSample,
        10,
        aiges_domain::utc_from_text("2026-12-16T08:00:00Z").unwrap(),
    )
    .unwrap();
    assert_eq!(
        sim1.report.golden_replay_digest_sha256, sim2.report.golden_replay_digest_sha256,
        "SAKSI golden replay digest must be 100% deterministic across timestamps"
    );
    assert!(
        sim1.results
            .iter()
            .all(|r| !r.pre_signal_snapshot.recorder_pre_signal_available
                && r.pre_signal_snapshot.evidence_limitation.is_some()),
        "Historical EoD sample must explicitly declare pre-signal recorder limitation"
    );
    assert!(
        sim1.results
            .iter()
            .all(|r| r.pre_signal_snapshot.instrument_state != "missing_decision_bar"),
        "every candidate must be simulated on its own listing's bars"
    );

    assert_eq!(
        s1.persist_saksi_run(&sim1.report, &sim1.results, &decision_ids)
            .unwrap(),
        aiges_storage::SaksiPersistOutcome::Inserted
    );
    assert_eq!(
        s1.persist_saksi_run(&sim2.report, &sim2.results, &decision_ids)
            .unwrap(),
        aiges_storage::SaksiPersistOutcome::DuplicateIdentical
    );
    let (ledger_rows, orphans) = s1
        .audit_saksi_ledger_integrity(&sim1.report.manifest.run_id)
        .unwrap();
    assert_eq!(ledger_rows, sim1.results.len());
    assert_eq!(orphans, 0, "Evidence Ledger must have zero orphan records");
}
