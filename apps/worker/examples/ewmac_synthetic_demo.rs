//! Runnable end-to-end synthetic demo for EWMAC 16/64 daily v1 (`B-02` / `P0B-16`, `K-56` Option B).
//!
//! Creates a brand-new SQLite database (refusing any existing DB file — Boundary 1), seeds
//! deterministic synthetic H1 bid/ask bars (fixed math formula, `DataOriginClass::SyntheticFixture`,
//! zero real market history), and executes the REAL `aiges-worker` binary for:
//!   1. `derive-daily-bars` (`derived_daily_h1_v2`, 366-day synthetic demo calendar)
//!   2. `run-ewmac` (`config/ewmac_demo_swap_zero.toml`)
//!   3. `run-ewmac` (`config/ewmac_demo_swap_full.toml`)
//!
//! Reads back trials, runs, outcomes, decisions, exit events, and account decisions strictly
//! from the Option B append-only strategy tables (`strategy_*`), verifies deterministic
//! `decisions_digest_sha256` for both trials, and NEVER prints PnL or winrate. NOT evidence of edge.

use std::path::{Path, PathBuf};
use std::process::Command;

use aiges_data::derived_bars::DERIVED_DAILY_ALGORITHM_VERSION;
use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::{
    calendar::VenueClosureKind, compute_ewmac_decisions_digest, load_venue_holidays_config,
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    EwmacAccountDecisionRecord, EwmacDecisionKind, EwmacDecisionRecord, EwmacReportCounts,
    InstrumentRegistration, JobId, Listing, MarketClass, Observation, ObservationKind,
    ObservationValue, PriceAdjustmentBasis, ProviderId, RawArtifact, Symbol, TeamPermission,
    TimestampSet, VenueHolidayConfig, VenueId, VolumeKind, EWMAC_STRATEGY_ID,
    STRATEGY_STORAGE_PROFILE_V1,
};
use aiges_storage::{SqliteMarketStore, StoredStrategyRun};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;

fn is_demo_trading_day(cal: &VenueHolidayConfig, symbol: &str, d: NaiveDate) -> bool {
    if cal
        .holiday_on(symbol, d)
        .is_some_and(|h| matches!(h.kind, VenueClosureKind::FullDay))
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

fn worker_binary_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin_name = if cfg!(windows) {
        "aiges-worker.exe"
    } else {
        "aiges-worker"
    };
    let parent = exe.parent().ok_or("missing exe parent")?;
    let sibling = parent
        .parent()
        .map(|p| p.join(bin_name))
        .unwrap_or_else(|| parent.join(bin_name));
    if sibling.exists() {
        return Ok(sibling);
    }
    let direct = parent.join(bin_name);
    if direct.exists() {
        return Ok(direct);
    }
    Err(format!(
        "aiges-worker binary not found near '{}' (build with `cargo build -p aiges-worker --bins`)",
        exe.display()
    ))
}

fn run_worker(bin: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(bin)
        .args(args)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    if !out.status.success() {
        return Err(format!(
            "command failed ({args:?}):\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn summarize_run(
    label: &str,
    run: &StoredStrategyRun,
    decisions: &[EwmacDecisionRecord],
    account_decisions: &[EwmacAccountDecisionRecord],
) -> Result<String, Box<dyn std::error::Error>> {
    let outcome = run
        .outcome
        .as_ref()
        .ok_or("expected succeeded outcome on demo run")?;
    let stored_digest = outcome
        .decisions_digest_sha256
        .as_deref()
        .ok_or("missing decisions_digest_sha256")?;
    let recomputed = compute_ewmac_decisions_digest(decisions, account_decisions)?;
    assert_eq!(
        stored_digest, recomputed,
        "stored outcome digest must match recomputed Option B table digest"
    );
    let counts: EwmacReportCounts = serde_json::from_str(&outcome.counts_json)?;

    println!("\n=== TRIAL: {label} ===");
    println!("run_id: {}", run.run_id);
    println!("data_origin: {}", run.data_origin.as_str());
    println!("storage_profile: {STRATEGY_STORAGE_PROFILE_V1}");
    println!("trial_hash_sha256: {}", run.trial_hash_sha256);
    println!("decisions_digest_sha256: {stored_digest}");
    println!("counts_by_decision: {:?}", counts.by_decision);
    println!("counts_by_abstain_reason: {:?}", counts.by_abstain_reason);
    println!(
        "counts_by_account_decision: {:?}",
        counts.by_account_decision
    );
    println!("exit_events_created: {}", counts.exit_events_created);
    for dec in decisions {
        if dec.decision == EwmacDecisionKind::SignalCandidate
            || dec.reason.as_deref() == Some("timeout_calendar_not_covered")
            || dec.reason.as_deref() == Some("initial_direction")
        {
            let dir = dec
                .candidate
                .as_ref()
                .map(|c| c.direction.as_str())
                .unwrap_or("-");
            let exit_ev = dec
                .exit_event
                .as_ref()
                .map(|e| format!("{}->{}", e.event_id, e.signal_id))
                .unwrap_or_else(|| "-".to_string());
            println!(
                "  decision {} | {} | reason={:?} | dir={} | exit_event={} | origin={}",
                dec.decision_time.date_naive(),
                dec.decision.as_str(),
                dec.reason,
                dir,
                exit_ev,
                dec.data_origin.as_str()
            );
        }
    }
    for acct in account_decisions {
        println!(
            "  account {} | {} | {} | codes={:?} | requires_closed={:?} | origin={}",
            acct.signal_id,
            acct.account_id,
            acct.decision.as_str(),
            acct.reason_codes,
            acct.requires_closed_signal_id,
            acct.data_origin.as_str()
        );
    }
    Ok(stored_digest.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("================================================================");
    println!("PERINGATAN: DATA SINTETIS SAJA — BUKAN BUKTI EDGE ATAU PROFIT.");
    println!(
        "Penyimpanan: Option B append-only strategy tables ({STRATEGY_STORAGE_PROFILE_V1}, K-56)."
    );
    println!("================================================================");

    let args: Vec<String> = std::env::args().collect();
    let mut output_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--output-dir" && i + 1 < args.len() {
            output_dir = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else {
            return Err("usage: ewmac_synthetic_demo --output-dir <new-dir>".into());
        }
    }
    let out_dir = output_dir
        .ok_or("missing required --output-dir <dir> (demo refuses to overwrite existing DB)")?;
    std::fs::create_dir_all(&out_dir)?;
    let db_path = out_dir.join("ewmac_demo.sqlite");

    // Boundary 1: demo creator ONLY creates a brand-new DB file and refuses existing DBs.
    if db_path.exists() {
        return Err(format!(
            "refusing to run demo on existing database '{}' (Boundary 1, K-56)",
            db_path.display()
        )
        .into());
    }

    let ws_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cal_path = ws_root.join("config/venue_calendar.exness_demo_synthetic_v0_3.toml");
    let cfg_zero = ws_root.join("config/ewmac_demo_swap_zero.toml");
    let cfg_full = ws_root.join("config/ewmac_demo_swap_full.toml");
    let cal = load_venue_holidays_config(&cal_path)?;

    let (sym, lid) = exness_listing_id("EURUSD")?;
    let cid = CanonicalInstrumentId::new(&format!("forex:{sym}"))?;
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
            venue_id: VenueId::new("EXNESS")?,
            provider_id: ProviderId::new("exness")?,
            symbol: Symbol::new(&sym)?,
            segment: None,
            price_currency: CurrencyCode::new("USD")?,
            settlement_currency: CurrencyCode::new("USD")?,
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
                        period: BarPeriod::new(BarPeriodUnit::Hour, 1)?,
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
                    unit: ObservationValue::present(CurrencyCode::new("USD")?),
                    availability: None,
                    availability_note: None,
                    data_quality: DataQuality::Fresh,
                    timestamps: ts.clone(),
                    raw_reference: ObservationValue::missing("synthetic_demo"),
                });
            }
        }
    }

    let rec = DateTime::parse_from_rfc3339("2025-02-15T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let art = RawArtifact {
        artifact_id: "art-ewmac-demo".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "ewmac_demo_synthetic.json".into(),
        file_size_bytes: 2,
        sha256_hex: "0".repeat(64),
        origin_class: DataOriginClass::SyntheticFixture,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["deterministic synthetic demo series; NOT real market data".into()],
    };
    {
        let mut store = SqliteMarketStore::open(&db_path)?;
        store.persist_intraday_page(
            "run-ewmac-demo",
            "ewmac-demo-v1",
            DataOriginClass::SyntheticFixture,
            rec,
            &art,
            &reg,
            "H1",
            &obs,
            &[],
            None,
        )?;
        let team = aiges_domain::TeamRecord {
            team_id: "demo-research".to_string(),
            role: aiges_domain::TeamRole::ResearchTeam,
            market_class: MarketClass::Forex,
            allowed_venues: vec!["EXNESS".to_string()],
            allowed_instruments: vec!["*".to_string()],
            permissions: vec![TeamPermission::RunResearch],
            lifecycle: aiges_domain::TeamLifecycle::Active,
            rules_version: "p0b06-demo-v1".to_string(),
            max_concurrent_jobs: 1,
            last_heartbeat_at: None,
            registered_at: rec,
            updated_at: rec,
        };
        store.register_team(&team, "demo", "synthetic demo P0B-16")?;
        let _ = JobId::new("demo-init");
    }

    let bin = worker_binary_path()?;
    run_worker(
        &bin,
        &[
            "derive-daily-bars",
            "--db",
            db_path.to_str().unwrap(),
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
            cal_path.to_str().unwrap(),
            "--now-utc",
            "2026-02-01T00:00:00Z",
        ],
    )?;

    run_worker(
        &bin,
        &[
            "run-ewmac",
            "--db",
            db_path.to_str().unwrap(),
            "--config",
            cfg_zero.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-24T00:00:00Z",
            "--team",
            "demo-research",
        ],
    )?;

    run_worker(
        &bin,
        &[
            "run-ewmac",
            "--db",
            db_path.to_str().unwrap(),
            "--config",
            cfg_full.to_str().unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-24T00:00:00Z",
            "--team",
            "demo-research",
        ],
    )?;

    let store = SqliteMarketStore::open(&db_path)?;
    let trials = store.load_strategy_trials(Some(EWMAC_STRATEGY_ID))?;
    let runs = store.load_strategy_runs(EWMAC_STRATEGY_ID, "EURUSD")?;
    let sp03_trials = store.count_sp03_unique_trials(Some(EWMAC_STRATEGY_ID))?;
    assert_eq!(trials.len(), 2, "expected 2 unique demo trials");
    assert_eq!(runs.len(), 2, "expected 2 demo strategy runs");
    assert_eq!(
        sp03_trials, 0,
        "synthetic demo trials must NOT be counted in SP-03 unique trial count"
    );

    let decs_zero = store.load_strategy_decisions_for_run(&runs[0].run_id)?;
    let accts_zero = store.load_strategy_account_decisions_for_run(&runs[0].run_id)?;
    let decs_full = store.load_strategy_decisions_for_run(&runs[1].run_id)?;
    let accts_full = store.load_strategy_account_decisions_for_run(&runs[1].run_id)?;

    let d_zero = summarize_run("swap_zero", &runs[0], &decs_zero, &accts_zero)?;
    let d_full = summarize_run("swap_full", &runs[1], &decs_full, &accts_full)?;
    println!("\nCOMBINED_DEMO_DIGEST_ZERO={d_zero}");
    println!("COMBINED_DEMO_DIGEST_FULL={d_full}");
    println!("SP03_UNIQUE_TRIALS={sp03_trials}");
    println!("DEMO_DB={}", db_path.display());
    Ok(())
}
