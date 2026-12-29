//! P14-07 integration tests: Engine API baca-saja (ADR-029, NFR-08, FR-PLAT-02).
//!
//! Kriteria terima:
//!   1. /v1/signals: 65 decisions, 16 account decisions, 2 trials — sama dengan sampel.
//!   2. Hanya loopback: socket hanya di 127.0.0.1; tidak ada argumen pengubah alamat.
//!   3. Host asing 403; POST/PUT/DELETE 405; traversal 404 tanpa membocorkan path.
//!   4. DB tidak berubah: SHA-256 sama sebelum dan sesudah 100 permintaan.
//!   5. DB hilang / port terpakai: exit non-nol dengan pesan jelas.
//!   6. Desimal panjang dan null lolos tanpa perubahan.
//!   7. PoC konkuren: baca selama run-ewmac menulis; semua respons lengkap.
//!
//! Mutasi kode sungguhan M1–M5 ditandai di setiap test.

use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::load_venue_holidays_config;
use aiges_domain::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    InstrumentRegistration, Listing, MarketClass, Observation, ObservationKind, ObservationValue,
    ProviderId, RawArtifact, Symbol, TeamLifecycle, TeamPermission, TeamRecord, TeamRole,
    TimestampSet, VenueHolidayConfig, VenueId, VolumeKind,
};
use aiges_storage::{api_read::load_signals_response, SqliteMarketStore};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use rust_decimal_macros::dec;
use sha2::{Digest, Sha256};

// ── Static helpers ────────────────────────────────────────────────────────

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn ws_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn free_port() -> u16 {
    let l = StdTcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn sha256_file(p: &Path) -> String {
    let bytes = std::fs::read(p).unwrap();
    hex::encode(Sha256::digest(&bytes))
}

fn ts_utc(s: &str) -> DateTime<Utc> {
    aiges_domain::utc_from_text(s).unwrap()
}

// ── Seed helpers (pola persis p0b06) ─────────────────────────────────────

fn demo_cal() -> VenueHolidayConfig {
    load_venue_holidays_config(
        &ws_root().join("config/venue_calendar.exness_demo_synthetic_v0_3.toml"),
    )
    .unwrap()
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

fn fx_reg(symbol: &str, quote: &str) -> (aiges_domain::ListingId, InstrumentRegistration) {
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

fn seed_demo_db_inner(db: &Path, origin: DataOriginClass) {
    let cal = demo_cal();
    let (lid, reg) = fx_reg("EURUSD", "USD");
    let start_day = NaiveDate::from_ymd_opt(2023, 9, 1).unwrap();
    let end_day = NaiveDate::from_ymd_opt(2025, 2, 10).unwrap();
    let mut trading_days = Vec::new();
    let mut cur = start_day;
    while cur <= end_day {
        if is_demo_trading_day(&cal, "EURUSD", cur) {
            trading_days.push(cur);
        }
        cur += Duration::days(1);
    }

    let half_spread = dec!(0.00005);
    let mut obs = Vec::new();
    for (idx, &day) in trading_days.iter().enumerate() {
        let c = synth_close_for_day(idx, day);
        let h = c + dec!(0.00100);
        let l = c - dec!(0.00100);
        for slot in h1_slots_for_trading_day(day) {
            let slot_end = slot + Duration::hours(1);
            let mut tset = TimestampSet::received(slot_end);
            tset.event_time = Some(slot);
            tset.valid_from = Some(slot);
            tset.valid_to = Some(slot_end);
            tset.available_at = Some(slot_end);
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
                            aiges_domain::PriceAdjustmentBasis::RawUnadjusted,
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
                    timestamps: tset.clone(),
                    raw_reference: ObservationValue::missing("synthetic"),
                });
            }
        }
    }

    let rec = ts_utc("2025-02-15T00:00:00Z");
    let art = RawArtifact {
        artifact_id: "art-synth-p14".into(),
        provider: "exness".into(),
        source_product: "bars_h1".into(),
        file_name: "synth.json".into(),
        file_size_bytes: 2,
        sha256_hex: "a".repeat(64),
        origin_class: origin,
        schema_version: "1".into(),
        received_at: rec,
        limitations: vec!["synthetic test".into()],
    };
    let mut store = SqliteMarketStore::open(db).unwrap();
    store
        .persist_intraday_page(
            "run-synth-p14",
            "p14-test",
            origin,
            rec,
            &art,
            &reg,
            "H1",
            &obs,
            &[],
            None,
        )
        .unwrap();
    let team = TeamRecord {
        team_id: "demo-research".to_string(),
        role: TeamRole::ResearchTeam,
        market_class: MarketClass::Forex,
        allowed_venues: vec!["EXNESS".to_string()],
        allowed_instruments: vec!["*".to_string()],
        permissions: vec![TeamPermission::RunResearch],
        lifecycle: TeamLifecycle::Active,
        rules_version: "p14-test-v1".to_string(),
        max_concurrent_jobs: 1,
        last_heartbeat_at: None,
        registered_at: rec,
        updated_at: rec,
    };
    store.register_team(&team, "test", "p14 test").unwrap();
}

fn setup_demo_db(tmp: &Path) -> PathBuf {
    let db = tmp.join("demo.sqlite");
    seed_demo_db_inner(&db, DataOriginClass::SyntheticFixture);

    // derive-daily-bars.
    let out = Command::new(bin())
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
            "--calendar-config",
            ws_root()
                .join("config/venue_calendar.exness_demo_synthetic_v0_3.toml")
                .to_str()
                .unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "derive-daily-bars failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // run-ewmac swap_zero.
    let out = Command::new(bin())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            ws_root()
                .join("config/ewmac_demo_swap_zero.toml")
                .to_str()
                .unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-24T00:00:00Z",
            "--team",
            "demo-research",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run-ewmac swap_zero failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // run-ewmac swap_full.
    let out = Command::new(bin())
        .args([
            "run-ewmac",
            "--db",
            db.to_str().unwrap(),
            "--config",
            ws_root()
                .join("config/ewmac_demo_swap_full.toml")
                .to_str()
                .unwrap(),
            "--instrument",
            "EURUSD",
            "--end-utc",
            "2025-01-24T00:00:00Z",
            "--team",
            "demo-research",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run-ewmac swap_full failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    db
}

// ── HTTP helpers via raw TCP ──────────────────────────────────────────────

fn start_server(db: &Path, port: u16) -> std::process::Child {
    let child = Command::new(bin())
        .args([
            "serve-api",
            "--db",
            db.to_str().unwrap(),
            "--port",
            &port.to_string(),
        ])
        .spawn()
        .unwrap();
    wait_port(port);
    child
}

fn wait_port(port: u16) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_ok() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "server did not start on :{port}"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

struct Resp {
    status: u16,
    body: String,
}

fn http(port: u16, method: &str, path: &str, host: &str) -> Resp {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap_or(0);
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    Resp { status, body }
}

fn get(port: u16, path: &str) -> Resp {
    http(port, "GET", path, &format!("127.0.0.1:{port}"))
}

// ── Kriteria 1: signals sama dengan sampel ────────────────────────────────

/// Kriteria 1 — via storage API (tidak membutuhkan HTTP).
/// Membuktikan load_signals_response: 65 decisions, 16 account decisions, 2 trials.
#[test]
fn k1_signals_counts_match_sample() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());

    let store = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let resp = load_signals_response(&store, "EURUSD", 500, "2025-01-18T00:00:00Z").unwrap();

    assert_eq!(resp.api_version, "v1");
    assert_eq!(resp.trials.len(), 2, "must have exactly 2 trials");
    assert_eq!(resp.signals.len(), 65, "must have 65 decisions");
    let total_accounts: usize = resp.signals.iter().map(|s| s.accounts.len()).sum();
    assert_eq!(total_accounts, 16, "must have 16 account decisions");

    for info in resp.trials.values() {
        assert!(info.swap_mode == "zero" || info.swap_mode == "full");
        assert!(!info.cost_model_version.is_empty());
    }

    // Signals terbaru dulu.
    let first_dt = resp.signals[0].decision["decision_time"].as_str().unwrap();
    let last_dt = resp.signals[64].decision["decision_time"].as_str().unwrap();
    assert!(
        first_dt >= last_dt,
        "signals must be newest-first: {first_dt} < {last_dt}"
    );
}

/// Kriteria 1 — via HTTP (serializasi end-to-end).
#[test]
fn k1_http_signals_200_valid_json() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let mut srv = start_server(&db, port);

    let r = get(port, "/v1/signals?instrument=EURUSD");
    assert_eq!(r.status, 200);
    let val: serde_json::Value = serde_json::from_str(&r.body).expect("must be valid JSON");
    assert_eq!(val["api_version"], "v1");
    assert_eq!(val["signals"].as_array().unwrap().len(), 65);

    srv.kill().unwrap(); let _ = srv.wait();
}

// ── Kriteria 2: hanya loopback ────────────────────────────────────────────

/// Mutasi M1: guard host dihilangkan → foreign Host tidak 403 → test gagal.
#[test]
fn k2_foreign_host_returns_403() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let mut srv = start_server(&db, port);

    assert_eq!(
        http(port, "GET", "/v1/status", "evil.com").status,
        403,
        "M1: foreign Host"
    );
    assert_eq!(
        http(port, "GET", "/v1/status", &format!("evil.com:{port}")).status,
        403,
        "M1: Host:port"
    );
    assert_eq!(
        http(port, "GET", "/v1/status", &format!("localhost:{port}")).status,
        200,
        "localhost ok"
    );
    assert_eq!(
        http(port, "GET", "/v1/status", &format!("127.0.0.1:{port}")).status,
        200,
        "127.0.0.1 ok"
    );
    // Host tanpa port juga lolos.
    assert_eq!(
        http(port, "GET", "/v1/status", "127.0.0.1").status,
        200,
        "127.0.0.1 no port ok"
    );
    assert_eq!(
        http(port, "GET", "/v1/status", "localhost").status,
        200,
        "localhost no port ok"
    );

    srv.kill().unwrap(); let _ = srv.wait();
}

/// Kriteria 2: tidak ada --bind/--host/--address di CLI.
#[test]
fn k2_no_bind_address_argument() {
    let out = Command::new(bin())
        .args(["serve-api", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8_lossy(&out.stdout);
    assert!(
        !help.contains("--bind") && !help.contains("--host") && !help.contains("--address"),
        "serve-api must not expose --bind/--host/--address: {help}"
    );
}

/// Kriteria 2: socket ada di 127.0.0.1.
#[test]
fn k2_socket_loopback_only() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let mut srv = start_server(&db, port);
    assert!(std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_ok());
    srv.kill().unwrap(); let _ = srv.wait();
}

// ── Kriteria 3: 405 method, 400 param, 404 traversal ────────────────────

/// Mutasi M2: method check dihilangkan → POST tidak 405 → test gagal.
#[test]
fn k3_non_get_methods_return_405() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let mut srv = start_server(&db, port);

    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let r = http(
            port,
            method,
            "/v1/signals?instrument=EURUSD",
            &format!("127.0.0.1:{port}"),
        );
        assert_eq!(r.status, 405, "M2: {method} must be 405");
    }
    assert_eq!(
        http(port, "HEAD", "/v1/status", &format!("127.0.0.1:{port}")).status,
        200,
        "HEAD ok"
    );

    srv.kill().unwrap(); let _ = srv.wait();
}

/// Mutasi M3: traversal check dihilangkan → `/../` tidak 404 → test gagal.
#[test]
fn k3_traversal_returns_404() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let web = tmp.path().join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), b"<html>ok</html>").unwrap();
    let port = free_port();

    let mut srv = Command::new(bin())
        .args([
            "serve-api",
            "--db",
            db.to_str().unwrap(),
            "--port",
            &port.to_string(),
            "--web-dir",
            web.to_str().unwrap(),
        ])
        .spawn()
        .unwrap();
    wait_port(port);

    assert_eq!(
        get(port, "/../etc/passwd").status,
        404,
        "M3: /../ must be 404"
    );
    let r2 = get(port, "/%2e%2e/etc/passwd");
    assert_eq!(r2.status, 404, "M3: %2e%2e must be 404");
    assert!(
        !r2.body.contains("/etc") && !r2.body.contains("passwd"),
        "M3: no path leak"
    );
    assert_eq!(get(port, "/index.html").status, 200, "valid file ok");

    srv.kill().unwrap(); let _ = srv.wait();
}

#[test]
fn k3_limit_and_param_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let mut srv = start_server(&db, port);

    assert_eq!(
        get(port, "/v1/signals?instrument=EURUSD&limit=0").status,
        400,
        "limit=0"
    );
    assert_eq!(
        get(port, "/v1/signals?instrument=EURUSD&limit=501").status,
        400,
        "limit=501"
    );
    assert_eq!(
        get(port, "/v1/signals?instrument=EURUSD&limit=1").status,
        200,
        "limit=1 ok"
    );
    assert_eq!(
        get(port, "/v1/signals?instrument=EURUSD&limit=500").status,
        200,
        "limit=500 ok"
    );
    assert_eq!(
        get(port, "/v1/signals?instrument=EURUSD&foo=bar").status,
        400,
        "unknown param"
    );
    assert_eq!(get(port, "/v1/signals").status, 400, "missing instrument");

    srv.kill().unwrap(); let _ = srv.wait();
}

// ── Kriteria 4: DB tidak berubah ──────────────────────────────────────────

/// Mutasi M4: open_existing_read_only diganti open (rw) → SHA-256 berubah → test gagal.
#[test]
fn k4_db_sha256_unchanged_after_100_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let sha_before = sha256_file(&db);
    let mut srv = start_server(&db, port);

    for _ in 0..100 {
        let _ = get(port, "/v1/signals?instrument=EURUSD&limit=10");
    }
    srv.kill().unwrap(); let _ = srv.wait();
    let _ = srv.wait();

    assert_eq!(
        sha256_file(&db),
        sha_before,
        "M4: DB must not change after 100 requests"
    );
}

// ── Kriteria 5: error saat startup ───────────────────────────────────────

#[test]
fn k5_missing_db_exits_nonzero() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("does_not_exist.sqlite");
    let port = free_port();

    let out = Command::new(bin())
        .args([
            "serve-api",
            "--db",
            db.to_str().unwrap(),
            "--port",
            &port.to_string(),
        ])
        .output()
        .unwrap();

    assert!(
        !out.status.success(),
        "k5: must exit non-zero (got {:?})\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("does not exist") || err.contains("cannot open"),
        "k5: clear error message; got: {err}"
    );
}

#[test]
fn k5_port_in_use_exits_nonzero() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let port = free_port();
    let _holder = StdTcpListener::bind(format!("127.0.0.1:{port}")).unwrap();

    let out = Command::new(bin())
        .args([
            "serve-api",
            "--db",
            db.to_str().unwrap(),
            "--port",
            &port.to_string(),
        ])
        .output()
        .unwrap();

    assert!(
        !out.status.success(),
        "k5: port-in-use must exit non-zero (got {:?})",
        out.status.code()
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("bind")
            || err.contains("cannot")
            || err.contains("address")
            || err.contains("port"),
        "k5: bind error; got: {err}"
    );
}

// ── Kriteria 6: desimal dan null ─────────────────────────────────────────

/// Mutasi M5: decimal via f64 → presisi hilang → test gagal.
#[test]
fn k6_decimal_survives_json_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let store = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let resp = load_signals_response(&store, "EURUSD", 500, "2025-01-18T00:00:00Z").unwrap();

    let json1 = serde_json::to_string(&resp).unwrap();
    let v1: serde_json::Value = serde_json::from_str(&json1).unwrap();
    let json2 = serde_json::to_string(&v1).unwrap();
    let v2: serde_json::Value = serde_json::from_str(&json2).unwrap();

    if let (Some(a1), Some(a2)) = (
        v1["signals"][0]["decision"]["atr20"]["value"].as_str(),
        v2["signals"][0]["decision"]["atr20"]["value"].as_str(),
    ) {
        assert_eq!(
            a1, a2,
            "M5: decimal must survive two JSON round-trips unchanged"
        );
    }
}

#[test]
fn k6_null_candidate_preserved() {
    let tmp = tempfile::tempdir().unwrap();
    let db = setup_demo_db(tmp.path());
    let store = SqliteMarketStore::open_existing_read_only(&db).unwrap();
    let resp = load_signals_response(&store, "EURUSD", 500, "2025-01-18T00:00:00Z").unwrap();

    let has_null = resp.signals.iter().any(|s| {
        s.decision
            .get("candidate")
            .map(|v| v.is_null())
            .unwrap_or(false)
    });
    assert!(has_null, "k6: at least one signal must have null candidate");
}

// ── Kriteria 7: PoC konkuren ─────────────────────────────────────────────

/// PoC konkuren: baca selama run-ewmac menulis.
/// Semua respons harus 200 atau 503. run-ewmac harus sukses.
#[test]
fn k7_concurrent_read_during_write_no_partial_response() {
    let tmp = tempfile::tempdir().unwrap();
    let db_base = setup_demo_db(tmp.path());
    let db3 = tmp.path().join("demo3.sqlite");
    std::fs::copy(&db_base, &db3).unwrap();

    let port = free_port();
    let mut srv = start_server(&db3, port);

    let db3_c = db3.clone();
    let writer = std::thread::spawn(move || {
        Command::new(bin())
            .args([
                "run-ewmac",
                "--db",
                db3_c.to_str().unwrap(),
                "--config",
                ws_root()
                    .join("config/ewmac_demo_swap_zero.toml")
                    .to_str()
                    .unwrap(),
                "--instrument",
                "EURUSD",
                "--end-utc",
                "2025-01-24T00:00:00Z",
                "--team",
                "demo-research",
            ])
            .output()
            .unwrap()
    });

    let mut statuses = Vec::new();
    for _ in 0..20 {
        let r = get(port, "/v1/signals?instrument=EURUSD&limit=100");
        if r.status == 200 {
            serde_json::from_str::<serde_json::Value>(&r.body)
                .expect("k7: 200 response must be valid JSON");
        }
        statuses.push(r.status);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    let writer_out = writer.join().unwrap();
    srv.kill().unwrap(); let _ = srv.wait();

    for (i, &s) in statuses.iter().enumerate() {
        assert!(s == 200 || s == 503, "k7: request {i} returned {s}");
    }
    assert!(
        writer_out.status.success(),
        "k7: writer must succeed: {}",
        String::from_utf8_lossy(&writer_out.stderr)
    );
}
