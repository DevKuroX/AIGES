//! Batch P0A-17 integration & regression test suite:
//! - Criteria 1-12, pre-change baseline expectations (Prompt Section 6),
//! - Failure paths (missing/empty/non-string currency, corrupt raw pages, crash-resume),
//! - Full coverage for mutations M1-M21.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aiges_data::providers::binance::{
    binance_spot_listing_id, binance_spot_registration, extract_binance_symbol_info,
    BinanceClientError, BinanceKlinePage, BinanceKlineSource, BinanceMarketDataAdapter,
    BinanceSourceKind, KlineBar, BINANCE_PIPELINE_VERSION,
};
use aiges_data::providers::exness::{
    exness_listing_id, exness_registration_from_condition, normalize_and_validate_exness_page,
    ExnessBarConditions, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
    ExnessMarketDataAdapter, HistoricalGapCalendar, EXNESS_PIPELINE_VERSION,
};
use aiges_data::recorder::{
    exness_instrument_venue_id, parse_exness_trade_sessions_to_calendar,
    parse_exness_trade_sessions_to_calendar_with_warnings, InstrumentAssetClass, RecorderConfig,
    RecordingTier, WatchlistEntry,
};
use aiges_data::{HistoricalRequest, MarketDataAdapter};
use aiges_domain::{
    evaluate_market_clock_at, load_venue_holidays_config_from_str, utc_from_text, Availability,
    Clock, DataOriginClass, DataQuality, FixedClock, JobScope, JobType, MarketClass, NewJob,
    VenueCalendar, VenueCalendarDay, VenueCalendarSession, VenueHolidayConfig, VenueId,
    DEFERRED_NO_PROVIDER,
};
use aiges_storage::{write_raw_payload_file, RawPayloadPageRecord, SqliteMarketStore};
use aiges_worker::recorder_runner::{
    calendar_window_expiry_warning, run_price_recorder_with, RecorderProvider, RecorderRunParams,
    RecorderTiming,
};
use aiges_worker::runner::binance_job::run_binance_backfill_with_source;
use aiges_worker::runner::{
    derive_job_scope_market_and_instruments, finish_job_result, rebuild_db_from_raw_payloads,
    resolve_historical_decision_time, run_backfill_with_source,
    run_backfill_with_source_and_calendar, BackfillProviderBarsParams,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal_macros::dec;
use serde_json::{json, Value};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn sqlite_exec(db: &Path, sql: &str) {
    let py_code = r#"
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
conn.executescript(sys.argv[2])
conn.commit()
conn.close()
"#;
    let mut last_err = String::new();
    for exe in ["python3", "python"] {
        match Command::new(exe)
            .args(["-c", py_code])
            .arg(db)
            .arg(sql)
            .output()
        {
            Ok(out) if out.status.success() => return,
            Ok(out) => {
                last_err = format!(
                    "{exe} failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(e) => {
                last_err = format!("{exe} spawn error: {e}");
            }
        }
    }
    panic!("sqlite_exec failed on {}: {last_err}", db.display());
}

fn repo_calendar_toml() -> &'static str {
    include_str!("../../../config/venue_calendar.exness_v0_3.toml")
}

fn repo_calendar_cfg() -> VenueHolidayConfig {
    load_venue_holidays_config_from_str(repo_calendar_toml()).expect("v0.3 config must load")
}

fn regular_fx_sessions() -> Value {
    json!([
        {"trade_mode":"trading_disabled","week_start_time":"Sun, 00:00:00","week_end_time":"Sun, 22:04:59"},
        {"trade_mode":"enabled","week_start_time":"Sun, 22:05:00","week_end_time":"Sun, 23:59:59"},
        {"trade_mode":"enabled","week_start_time":"Mon, 00:00:00","week_end_time":"Thu, 23:59:59"},
        {"trade_mode":"enabled","week_start_time":"Fri, 00:00:00","week_end_time":"Fri, 21:58:59"},
        {"trade_mode":"trading_disabled","week_start_time":"Fri, 21:59:00","week_end_time":"Sat, 23:59:59"}
    ])
}

fn christmas_week_fx_sessions() -> Value {
    json!([
        {"trade_mode":"trading_disabled","week_start_time":"Sun, 00:00:00","week_end_time":"Sun, 22:04:59"},
        {"trade_mode":"enabled","week_start_time":"Sun, 22:05:00","week_end_time":"Sun, 23:59:59"},
        {"trade_mode":"enabled","week_start_time":"Mon, 00:00:00","week_end_time":"Wed, 23:59:59"},
        {"trade_mode":"enabled","week_start_time":"Thu, 00:00:00","week_end_time":"Thu, 21:58:59"},
        {"trade_mode":"trading_disabled","week_start_time":"Thu, 21:59:00","week_end_time":"Sat, 23:59:59"}
    ])
}

fn crypto_24_7_sessions() -> Value {
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    Value::Array(
        days.iter()
            .map(|d| {
                json!({
                    "trade_mode": "enabled",
                    "week_start_time": format!("{d}, 00:00:00"),
                    "week_end_time": format!("{d}, 23:59:59")
                })
            })
            .collect(),
    )
}

fn candle(time: &str, bid: &str, ask: &str) -> Value {
    json!({
        "time": time,
        "bid": {"open": bid, "high": bid, "low": bid, "close": bid},
        "ask": {"open": ask, "high": ask, "low": ask, "close": ask},
        "volume": 100
    })
}

struct ScriptedExness {
    pages: Vec<Value>,
    fail_on_call: Option<usize>,
    calls: AtomicUsize,
}

impl ScriptedExness {
    fn single(candles: Vec<Value>) -> Self {
        Self {
            pages: vec![json!({"candles": candles})],
            fail_on_call: None,
            calls: AtomicUsize::new(0),
        }
    }

    fn fail_first_then_single(candles: Vec<Value>) -> Self {
        Self {
            pages: vec![json!({"candles": candles})],
            fail_on_call: Some(0),
            calls: AtomicUsize::new(0),
        }
    }
}

impl ExnessCandleSource for ScriptedExness {
    fn fetch_candles_page(
        &self,
        _instrument: &str,
        _timeframe: &str,
        _from_iso: &str,
        _count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_on_call == Some(idx) {
            return Err(ExnessClientError::Api {
                status: 503,
                endpoint: "getCandleHistory".to_string(),
                message: "simulated crash before page 1".to_string(),
            });
        }
        let body = self
            .pages
            .get(idx)
            .cloned()
            .unwrap_or_else(|| json!({"candles": []}));
        let raw_bytes = serde_json::to_vec(&body).unwrap();
        Ok(ExnessCandlePage {
            path_and_query: format!("/v1/market-data/accounts/12345678/candles?page={idx}"),
            raw_bytes,
            json: body,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

struct ScriptedBinance {
    bars: Vec<KlineBar>,
    raw_json: Value,
    calls: AtomicUsize,
}

impl BinanceKlineSource for ScriptedBinance {
    fn fetch_klines_page(
        &self,
        _symbol: &str,
        _interval: &str,
        _start_time_ms: i64,
        _limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        let (bars, raw_bytes) = if idx == 0 {
            (
                self.bars.clone(),
                serde_json::to_vec(&self.raw_json).unwrap(),
            )
        } else {
            (vec![], b"[]".to_vec())
        };
        Ok(BinanceKlinePage {
            source_locator: format!("https://api.binance.com/api/v3/klines?page={idx}"),
            source_kind: BinanceSourceKind::RestKlines,
            raw_bytes,
            bars,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn submit_and_claim(
    store: &mut SqliteMarketStore,
    key: &str,
    p: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> aiges_domain::JobContract {
    let payload = serde_json::to_value(p).unwrap();
    let (market, instruments) =
        derive_job_scope_market_and_instruments(JobType::BackfillProviderBars, &payload).unwrap();
    let sub = store
        .submit_job(
            &NewJob {
                job_type: JobType::BackfillProviderBars,
                scope: JobScope {
                    market,
                    instruments,
                    team: "data".to_string(),
                    role: "backfill".to_string(),
                    priority: 0,
                    priority_reason: "p0a-17 test".to_string(),
                    requester: "test".to_string(),
                },
                input_refs: vec![format!("provider:{}:{}", p.provider, p.instrument)],
                idempotency_key: key.to_string(),
                payload,
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 300,
                max_attempts: 3,
            },
            clock.now(),
        )
        .unwrap();
    store
        .claim_job(&sub.job.job_id, clock.now())
        .unwrap()
        .unwrap()
}

/// Criterion 9 & Mutation M8: exact pre-change baseline values recorded on a19c04a.
#[test]
fn c9_frozen_scope_market_and_job_contract_v2_hashes_match_pre_change_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("scope_baseline.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());

    // Recorded on unmodified a19c04a BEFORE any P0A-17 code change.
    let expected = [
        (
            "EURUSD",
            "forex",
            "c85ea46665cc00e6caa2e8ec90047ce9ee6f9327cc058405815ccbd9c8c3d507",
        ),
        (
            "BTCUSD",
            "crypto",
            "85481b59f2fb7810040f6697a4c6123853a92bb8760e0b686535ed43c60a0b61",
        ),
        (
            "XAUUSD",
            "unclassified",
            "67368902368fd3d3504bfa3a194c938dc72adf06f8e6517bc59ba771177a0749",
        ),
        (
            "SOLUSD",
            "unclassified",
            "538d7296c349b145d59f61816bc01ce0b2191e0e71004e8cd37096ce436ab5ef",
        ),
        (
            "XNGUSD",
            "forex",
            "0aae3be8ae8051bcf40aec5d20a087c2aa0e93c0d6e02a56266fbc230f0852f3",
        ),
    ];

    for (sym, expected_market, expected_hash) in expected {
        let payload = json!({
            "provider": "exness",
            "instrument": sym,
            "timeframe": "H1",
            "from": "2026-12-14T00:00:00Z",
            "to": "2026-12-14T02:00:00Z",
            "count_per_page": 100
        });
        let (market, instruments) =
            derive_job_scope_market_and_instruments(JobType::BackfillProviderBars, &payload)
                .unwrap();
        assert_eq!(market, expected_market, "scope.market drifted for {sym}");
        assert_eq!(instruments, vec![sym.to_string()]);
        let sub = store
            .submit_job(
                &NewJob {
                    job_type: JobType::BackfillProviderBars,
                    scope: JobScope {
                        market,
                        instruments,
                        team: "data".to_string(),
                        role: "backfill".to_string(),
                        priority: 0,
                        priority_reason: "p0a-17 baseline probe".to_string(),
                        requester: "test".to_string(),
                    },
                    input_refs: vec![format!("provider:exness:{sym}")],
                    idempotency_key: format!("p0a17-baseline-{sym}"),
                    payload,
                    scheduled_at: None,
                    deadline: None,
                    timeout_seconds: 300,
                    max_attempts: 3,
                },
                clock.now(),
            )
            .unwrap();
        assert_eq!(
            sub.job.payload_hash_sha256, expected_hash,
            "job-contract-v2 hash drifted for {sym} (M8)"
        );
    }
}

/// Criteria 1 & 2, Mutations M1, M2, M3, M4: provider currencies, no suffix slicing,
/// non-ISO forex rejected with zero listings persisted, and fetch_historical enforces currencies.
#[test]
fn c1_c2_provider_currencies_and_iso_forex_guard_leave_no_bad_listings() {
    // Misleading suffixes use provider quote_currency, never last 3 chars (M1).
    let btcusdt = exness_registration_from_condition(
        "BTCUSDT",
        &json!({"category": "Crypto", "base_currency": "BTC", "quote_currency": "USDT"}),
    )
    .unwrap();
    assert_eq!(btcusdt.listing.price_currency.as_str(), "USDT");
    assert_eq!(btcusdt.listing.settlement_currency.as_str(), "USDT");
    assert_eq!(
        btcusdt.instrument.underlying.as_ref().map(|u| u.as_str()),
        Some("BTC/USDT")
    );

    let oneinch = exness_registration_from_condition(
        "1INCHEUR",
        &json!({"category": "Crypto", "base_currency": "1INCH", "quote_currency": "EUR"}),
    )
    .unwrap();
    assert_eq!(oneinch.listing.price_currency.as_str(), "EUR");
    assert_eq!(
        oneinch.instrument.underlying.as_ref().map(|u| u.as_str()),
        Some("1INCH/EUR")
    );

    // Exness missing / empty / non-string currency fields fail naming symbol + field (M2).
    for field in ["category", "base_currency", "quote_currency"] {
        for bad_val in [None, Some(json!("")), Some(json!(999))] {
            let mut cond = json!({
                "category": "Crypto",
                "base_currency": "BTC",
                "quote_currency": "USD"
            });
            match bad_val {
                None => {
                    cond.as_object_mut().unwrap().remove(field);
                }
                Some(v) => {
                    cond[field] = v;
                }
            }
            let err = exness_registration_from_condition("BTCUSD", &cond)
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("BTCUSD") && err.contains(field),
                "error must name symbol and field '{field}', got: {err}"
            );
        }
    }

    // Binance empty / missing / non-string symbol_info fails without suffix guessing (M3).
    assert!(binance_spot_registration("BTCUSDT", &json!({})).is_err());
    for field in ["baseAsset", "quoteAsset"] {
        for bad_val in [None, Some(json!("  ")), Some(json!(123))] {
            let mut info = json!({"symbol": "BTCUSDT", "baseAsset": "BTC", "quoteAsset": "USDT"});
            match bad_val {
                None => {
                    info.as_object_mut().unwrap().remove(field);
                }
                Some(v) => {
                    info[field] = v;
                }
            }
            let err = binance_spot_registration("BTCUSDT", &info)
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("BTCUSDT") && err.contains(field),
                "binance error must name symbol and field '{field}', got: {err}"
            );
        }
    }
    // Symbol absent from exchangeInfo.symbols fails before downloading bars (A3).
    let exchange_info = json!({
        "symbols": [{"symbol": "ETHUSDT", "status": "TRADING", "baseAsset": "ETH", "quoteAsset": "USDT"}]
    });
    let err = extract_binance_symbol_info(&exchange_info, "BTCUSDT")
        .unwrap_err()
        .to_string();
    assert!(err.contains("BTCUSDT"), "{err}");

    // Criterion 2 & M4: XNGUSD, XAUUSD, USDCNH under forex category fail and leave 0 listings rows.
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("non_iso.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());
    for (sym, base, quote) in [
        ("XNGUSD", "XNG", "USD"),
        ("XAUUSD", "XAU", "USD"),
        ("USDCNH", "USD", "CNH"),
    ] {
        let p = BackfillProviderBarsParams {
            provider: "exness".to_string(),
            instrument: sym.to_string(),
            timeframe: "H1".to_string(),
            from: "2026-12-14T00:00:00Z".to_string(),
            to: "2026-12-14T00:00:00Z".to_string(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let job = submit_and_claim(&mut store, &format!("noniso-{sym}"), &p, &clock);
        let src = ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "1.05", "1.06")]);
        let cond = json!({
            "category": "Majors",
            "base_currency": base,
            "quote_currency": quote,
            "point_digits": 5
        });
        assert!(
            run_backfill_with_source(
                &job,
                &mut store,
                &clock,
                &p,
                &src,
                DataOriginClass::SyntheticFixture,
                "***0001",
                &cond,
            )
            .is_err(),
            "{sym} must be rejected as forex"
        );
        let (_, lid) = exness_listing_id(sym).unwrap();
        assert!(
            store
                .load_stored_instrument_registration(&lid)
                .unwrap()
                .is_none(),
            "{sym} must have 0 rows in listings"
        );
    }

    // A8: fetch_historical fails closed when currency fields are missing.
    let ex_fixture = dir.path().join("ex_no_ccy.json");
    std::fs::write(
        &ex_fixture,
        json!({
            "instrument": "EURUSD",
            "category": "Majors",
            "point_digits": 5,
            "timeframe": "H1",
            "candles": [candle("2026-12-14T00:00:00Z", "1.05", "1.06")]
        })
        .to_string(),
    )
    .unwrap();
    assert!(ExnessMarketDataAdapter::new()
        .fetch_historical(&HistoricalRequest {
            source: ex_fixture.to_string_lossy().into(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: clock.now(),
        })
        .is_err());

    let bn_fixture = dir.path().join("bn_no_ccy.json");
    std::fs::write(
        &bn_fixture,
        json!({
            "symbol": "BTCUSDT",
            "interval": "1h",
            "klines": []
        })
        .to_string(),
    )
    .unwrap();
    assert!(BinanceMarketDataAdapter::new()
        .fetch_historical(&HistoricalRequest {
            source: bn_fixture.to_string_lossy().into(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: clock.now(),
        })
        .is_err());
}

/// Criterion 3, A7, A9, B8, Mutations M9 & M10:
/// - Crypto spread in bps matches independent calculation (86000 / 86021.6 -> 2.5113 bps).
/// - Crypto ending in JPY still uses bps (not pips -> kills M10).
/// - Forex EURUSD keeps exact pre-change pip summary & digest.
/// - Missing listing gives unit="unknown", sample_count=0.
/// - Binance outputs `venue_calendar: deferred_no_provider` and stores `price_currency="USDT"`.
#[test]
fn c3_spread_units_bps_for_crypto_pips_for_forex_and_cli_intraday_summary() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("spreads.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());

    // 1. Exness Forex EURUSD (exact baseline fixture from a19c04a).
    let fx_params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T02:00:00Z".to_string(),
        count_per_page: 100,
        calendar_config_path: None,
    };
    let fx_job = submit_and_claim(&mut store, "spread-eurusd", &fx_params, &clock);
    let fx_src = ScriptedExness {
        pages: vec![json!({
            "candles": [
                {
                    "time": "2026-12-14T00:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05000"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05012"},
                    "volume": 100
                },
                {
                    "time": "2026-12-14T01:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05200", "low": "1.04950", "close": "1.05100"},
                    "ask": {"open": "1.05015", "high": "1.05215", "low": "1.04965", "close": "1.05118"},
                    "volume": 120
                },
                {
                    "time": "2026-12-14T02:00:00Z",
                    "bid": {"open": "1.05100", "high": "1.05300", "low": "1.05050", "close": "1.05200"},
                    "ask": {"open": "1.05120", "high": "1.05320", "low": "1.05070", "close": "1.05225"},
                    "volume": 140
                }
            ]
        })],
        fail_on_call: None,
        calls: AtomicUsize::new(0),
    };
    let fx_cond = json!({
        "category": "Majors",
        "base_currency": "EUR",
        "quote_currency": "USD",
        "point_digits": 5
    });
    let fx_res = run_backfill_with_source(
        &fx_job,
        &mut store,
        &clock,
        &fx_params,
        &fx_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &fx_cond,
    )
    .unwrap();
    assert!(fx_res
        .report
        .findings
        .iter()
        .any(|f| f.starts_with("spread_close_pips_median=")));
    let (_, eur_id) = exness_listing_id("EURUSD").unwrap();
    let fx_sum = store
        .intraday_bars_summary(&eur_id, "EURUSD", "H1")
        .unwrap();
    assert_eq!(fx_sum.spread_close.unit, "pips");
    assert_eq!(fx_sum.spread_close.sample_count, 3);
    assert_eq!(fx_sum.spread_close.min, Some(1.2));
    assert_eq!(fx_sum.spread_close.median, Some(1.8));
    assert_eq!(fx_sum.spread_close.p90, Some(2.5));
    assert_eq!(fx_sum.spread_close.p99, Some(2.5));
    assert_eq!(fx_sum.spread_close.max, Some(2.5));
    assert_eq!(
        fx_sum.canonical_digest_sha256,
        "5b13d3a46408f2a3bda47fb441cf88ada5b88eedf03b0eb6e006b0e730bdbab0"
    );

    // 2. Exness Crypto BTCUSD: bid=86000, ask=86021.6 -> 21.6 / 86010.8 * 10000 = 2.5113125328... bps (M9).
    let btc_params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "BTCUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let btc_job = submit_and_claim(&mut store, "spread-btcusd", &btc_params, &clock);
    let btc_src =
        ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "86000.00", "86021.60")]);
    let btc_cond = json!({
        "category": "Crypto",
        "base_currency": "BTC",
        "quote_currency": "USD",
        "point_digits": 2,
        "trade_sessions": crypto_24_7_sessions()
    });
    let btc_res = run_backfill_with_source(
        &btc_job,
        &mut store,
        &clock,
        &btc_params,
        &btc_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &btc_cond,
    )
    .unwrap();
    assert!(btc_res
        .report
        .findings
        .iter()
        .any(|f| f.starts_with("spread_close_bps_median=")));
    let (_, btc_id) = exness_listing_id("BTCUSD").unwrap();
    let btc_reg = store
        .load_stored_instrument_registration(&btc_id)
        .unwrap()
        .unwrap();
    assert_eq!(btc_reg.listing.price_currency.as_str(), "USD");
    let btc_sum = store
        .intraday_bars_summary(&btc_id, "BTCUSD", "H1")
        .unwrap();
    assert_eq!(btc_sum.spread_close.unit, "bps");
    assert_eq!(btc_sum.spread_close.sample_count, 1);
    let expected_bps = (86021.6_f64 - 86000.0_f64) / ((86021.6_f64 + 86000.0_f64) / 2.0) * 10_000.0;
    let actual_bps = btc_sum.spread_close.median.unwrap();
    assert!(
        (actual_bps - expected_bps).abs() < 1e-9 && (actual_bps - 2.5113).abs() < 1e-4,
        "expected ~2.5113 bps ({expected_bps}), got {actual_bps}"
    );

    // 3. Crypto symbol ending in JPY MUST still report bps (market_class, not symbol suffix -> M10).
    let btcjpy_params = BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "BTCJPY".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let btcjpy_job = submit_and_claim(&mut store, "spread-btcjpy", &btcjpy_params, &clock);
    let btcjpy_src = ScriptedExness::single(vec![candle(
        "2026-12-14T00:00:00Z",
        "13000000.00",
        "13013000.00",
    )]);
    let btcjpy_cond = json!({
        "category": "Crypto",
        "base_currency": "BTC",
        "quote_currency": "JPY",
        "point_digits": 2,
        "trade_sessions": crypto_24_7_sessions()
    });
    run_backfill_with_source(
        &btcjpy_job,
        &mut store,
        &clock,
        &btcjpy_params,
        &btcjpy_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &btcjpy_cond,
    )
    .unwrap();
    let (_, btcjpy_id) = exness_listing_id("BTCJPY").unwrap();
    let btcjpy_sum = store
        .intraday_bars_summary(&btcjpy_id, "BTCJPY", "H1")
        .unwrap();
    assert_eq!(btcjpy_sum.spread_close.unit, "bps");
    let expected_jpy_bps = 13000.0 / 13006500.0 * 10_000.0;
    assert!((btcjpy_sum.spread_close.median.unwrap() - expected_jpy_bps).abs() < 1e-6);

    // 4. Binance real backfill: price_currency="USDT", venue_calendar="deferred_no_provider" (B8).
    let t0 = utc_from_text("2026-12-14T00:00:00Z")
        .unwrap()
        .timestamp_millis();
    let bn_params = BackfillProviderBarsParams {
        provider: "binance".to_string(),
        instrument: "BTCUSDT".to_string(),
        timeframe: "1h".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T00:00:00Z".to_string(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let bn_job = submit_and_claim(&mut store, "spread-bn-btcusdt", &bn_params, &clock);
    let bn_src = ScriptedBinance {
        bars: vec![KlineBar {
            open_time_ms: t0,
            open: dec!(86000.0),
            high: dec!(86100.0),
            low: dec!(85900.0),
            close: dec!(86050.0),
            volume: dec!(10.0),
            close_time_ms: t0 + 3_599_999,
            quote_volume: dec!(860500.0),
            trade_count: 50,
        }],
        raw_json: json!([[
            t0,
            "86000.0",
            "86100.0",
            "85900.0",
            "86050.0",
            "10.0",
            t0 + 3_599_999,
            "860500.0",
            50
        ]]),
        calls: AtomicUsize::new(0),
    };
    let bn_info = json!({
        "symbol": "BTCUSDT",
        "status": "TRADING",
        "baseAsset": "BTC",
        "quoteAsset": "USDT"
    });
    let bn_res = run_binance_backfill_with_source(
        &bn_job,
        &mut store,
        &clock,
        &bn_params,
        &bn_src,
        DataOriginClass::SyntheticFixture,
        &bn_info,
    )
    .unwrap();
    let bn_out: Value = serde_json::from_str(&bn_res.output_json).unwrap();
    assert_eq!(bn_out["venue_calendar"], DEFERRED_NO_PROVIDER);
    assert!(bn_res
        .report
        .findings
        .iter()
        .any(|f| f == "venue_calendar=deferred_no_provider"));
    let (_, bn_id) = binance_spot_listing_id("BTCUSDT").unwrap();
    assert_eq!(
        store
            .load_stored_instrument_registration(&bn_id)
            .unwrap()
            .unwrap()
            .listing
            .price_currency
            .as_str(),
        "USDT"
    );
    // Binance must NOT fabricate any venue calendar rows.
    assert!(store
        .load_venue_calendars()
        .unwrap()
        .iter()
        .all(|c| !c.venue_id.as_str().contains("BINANCE")));

    // 5. Missing listing -> unit="unknown", sample_count=0.
    let (_, missing_id) = exness_listing_id("NOEXIST").unwrap();
    let missing_sum = store
        .intraday_bars_summary(&missing_id, "NOEXIST", "H1")
        .unwrap();
    assert_eq!(missing_sum.spread_close.unit, "unknown");
    assert_eq!(missing_sum.spread_close.sample_count, 0);
    assert_eq!(missing_sum.spread_close.median, None);

    drop(store);

    // 6. Real CLI `intraday-summary` works for BTCUSD without needing `--category` or currency (A7).
    let cli = Command::new(bin())
        .args(["intraday-summary", "--db"])
        .arg(&db_path)
        .args([
            "--provider",
            "exness",
            "--instrument",
            "BTCUSD",
            "--timeframe",
            "H1",
        ])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "intraday-summary failed: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let cli_json: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(
        cli_json["instrument_summary"]["spread_close"]["unit"],
        "bps"
    );
    assert_eq!(
        cli_json["instrument_summary"]["spread_close"]["sample_count"],
        1
    );
}

/// Criterion 8, A4, A5, Mutations M5, M6, M7:
/// - Old DB with legacy pipeline pages (no currency in context) rebuilds via CLI with exact
///   pre-change digest `940ba9ea...`, preserving `price_currency` and counting copied pages.
/// - Deleting source listing breaks legacy rebuild naming the page and leaves no target DB.
/// - New pipeline version page missing currency/symbol_info fails rebuild naming the page (M6).
/// - Existing listing with wrong currency is fixed by upsert without changing bar count/digest (M7).
#[test]
fn c8_legacy_rebuild_and_new_page_guard_and_listing_currency_upsert() {
    let dir = tempfile::tempdir().unwrap();
    let src_db = dir.path().join("legacy_src.sqlite");
    let mut store = SqliteMarketStore::open(&src_db).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());

    // Build exact legacy pages matching the baseline probe recorded on a19c04a:
    // 1) Exness EURUSD with pipeline_version = aiges-exness-p0a-v0.2.0 and provider_condition = {"point_digits": 5}
    let eur_reg = exness_registration_from_condition(
        "EURUSD",
        &json!({"category":"Majors","base_currency":"EUR","quote_currency":"USD","point_digits":5}),
    )
    .unwrap();
    let eur_cond_legacy = json!({"point_digits": 5});
    let eur_bar_cond =
        ExnessBarConditions::from_legacy_provider_condition(&eur_reg, &eur_cond_legacy).unwrap();
    let ex_body = json!({
        "candles": [
            {
                "time": "2026-12-14T00:00:00Z",
                "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05000"},
                "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05012"},
                "volume": 100
            },
            {
                "time": "2026-12-14T01:00:00Z",
                "bid": {"open": "1.05000", "high": "1.05200", "low": "1.04950", "close": "1.05100"},
                "ask": {"open": "1.05015", "high": "1.05215", "low": "1.04965", "close": "1.05118"},
                "volume": 120
            },
            {
                "time": "2026-12-14T02:00:00Z",
                "bid": {"open": "1.05100", "high": "1.05300", "low": "1.05050", "close": "1.05200"},
                "ask": {"open": "1.05120", "high": "1.05320", "low": "1.05070", "close": "1.05225"},
                "volume": 140
            }
        ]
    });
    let ex_raw = serde_json::to_vec(&ex_body).unwrap();
    let ex_norm = normalize_and_validate_exness_page(
        &eur_reg,
        &eur_bar_cond,
        "H1",
        "/v1/market-data/accounts/***5678/candles?page=0",
        &ex_raw,
        &ex_body,
        DataOriginClass::SyntheticFixture,
        clock.now(),
        &mut HashSet::new(),
        &mut None,
    )
    .unwrap();
    let ex_bars: Vec<_> = ex_norm
        .bars
        .into_iter()
        .map(|mut b| {
            b.timestamps.valid_to = b.timestamps.available_at;
            b
        })
        .collect();
    let ex_payload = write_raw_payload_file(dir.path(), "exness", &ex_raw, clock.now()).unwrap();
    let ex_job = submit_and_claim(
        &mut store,
        "legacy-ex",
        &BackfillProviderBarsParams {
            provider: "exness".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            from: "2026-12-14T00:00:00Z".into(),
            to: "2026-12-14T02:00:00Z".into(),
            count_per_page: 100,
            calendar_config_path: None,
        },
        &clock,
    );
    let ex_page = RawPayloadPageRecord {
        job_id: ex_job.job_id.clone(),
        page_seq: 1,
        provider: "exness".into(),
        source_kind: "rest_candles".into(),
        instrument: "EURUSD".into(),
        timeframe: "H1".into(),
        origin_class: DataOriginClass::SyntheticFixture,
        payload_sha256: ex_payload.payload_sha256.clone(),
        locator_masked: "/v1/market-data/accounts/***5678/candles?page=0".into(),
        received_at: clock.now(),
        pipeline_version: "aiges-exness-p0a-v0.2.0".into(),
        request_context_json: json!({
            "from_utc": "2026-12-14T00:00:00.000000Z",
            "to_utc": "2026-12-14T02:00:00.000000Z",
            "cursor_utc": "2026-12-14T00:00:00.000000Z",
            "count_per_page": 100,
            "provider_condition": eur_cond_legacy
        })
        .to_string(),
    };
    store
        .persist_intraday_page_with_raw(
            "backfill-legacy-ex",
            "aiges-exness-p0a-v0.2.0",
            DataOriginClass::SyntheticFixture,
            clock.now(),
            &ex_norm.artifact,
            &eur_reg,
            "H1",
            &ex_bars,
            &ex_norm.quarantine,
            None,
            Some((&ex_payload, &ex_page)),
        )
        .unwrap();

    // 2) Binance BTCUSDT with pipeline_version = aiges-binance-p0a-v0.1.0 and NO symbol_info
    let btc_reg = binance_spot_registration(
        "BTCUSDT",
        &json!({"symbol":"BTCUSDT","baseAsset":"BTC","quoteAsset":"USDT"}),
    )
    .unwrap();
    let t0 = utc_from_text("2026-12-14T00:00:00Z")
        .unwrap()
        .timestamp_millis();
    let t1 = t0 + 3_600_000;
    let bn_raw_json = json!([
        [
            t0,
            "86000.00",
            "86100.00",
            "85900.00",
            "86050.00",
            "12.5",
            t0 + 3_599_999,
            "1075625.0",
            100
        ],
        [
            t1,
            "86050.00",
            "86200.00",
            "86000.00",
            "86150.00",
            "15.0",
            t1 + 3_599_999,
            "1292250.0",
            120
        ]
    ]);
    let bn_raw = serde_json::to_vec(&bn_raw_json).unwrap();
    let bn_kline_bars = vec![
        KlineBar {
            open_time_ms: t0,
            open: dec!(86000.00),
            high: dec!(86100.00),
            low: dec!(85900.00),
            close: dec!(86050.00),
            volume: dec!(12.5),
            close_time_ms: t0 + 3_599_999,
            quote_volume: dec!(1075625.0),
            trade_count: 100,
        },
        KlineBar {
            open_time_ms: t1,
            open: dec!(86050.00),
            high: dec!(86200.00),
            low: dec!(86000.00),
            close: dec!(86150.00),
            volume: dec!(15.0),
            close_time_ms: t1 + 3_599_999,
            quote_volume: dec!(1292250.0),
            trade_count: 120,
        },
    ];
    let bn_norm = aiges_data::providers::binance::normalize_and_validate_binance_page(
        &btc_reg,
        "1h",
        "https://api.binance.com/api/v3/klines?page=0",
        "rest_klines",
        &bn_raw,
        &bn_kline_bars,
        DataOriginClass::SyntheticFixture,
        clock.now(),
        clock.now(),
        &mut HashSet::new(),
        &mut None,
    )
    .unwrap();
    let bn_bars: Vec<_> = bn_norm
        .bars
        .into_iter()
        .map(|mut b| {
            b.timestamps.valid_to = b.timestamps.available_at;
            b
        })
        .collect();
    let bn_payload = write_raw_payload_file(dir.path(), "binance", &bn_raw, clock.now()).unwrap();
    let bn_job = submit_and_claim(
        &mut store,
        "legacy-bn",
        &BackfillProviderBarsParams {
            provider: "binance".into(),
            instrument: "BTCUSDT".into(),
            timeframe: "1h".into(),
            from: "2026-12-14T00:00:00Z".into(),
            to: "2026-12-14T01:00:00Z".into(),
            count_per_page: 100,
            calendar_config_path: None,
        },
        &clock,
    );
    let bn_page = RawPayloadPageRecord {
        job_id: bn_job.job_id.clone(),
        page_seq: 1,
        provider: "binance".into(),
        source_kind: "rest_klines".into(),
        instrument: "BTCUSDT".into(),
        timeframe: "H1".into(),
        origin_class: DataOriginClass::SyntheticFixture,
        payload_sha256: bn_payload.payload_sha256.clone(),
        locator_masked: "https://api.binance.com/api/v3/klines?page=0".into(),
        received_at: clock.now(),
        pipeline_version: "aiges-binance-p0a-v0.1.0".into(),
        request_context_json: json!({
            "from_utc": "2026-12-14T00:00:00.000000Z",
            "to_utc": "2026-12-14T01:00:00.000000Z",
            "cursor_utc": "2026-12-14T00:00:00.000000Z",
            "binance_interval": "1h",
            "count_per_page": 100
        })
        .to_string(),
    };
    store
        .persist_intraday_page_with_raw(
            "backfill-legacy-bn",
            "aiges-binance-p0a-v0.1.0",
            DataOriginClass::SyntheticFixture,
            clock.now(),
            &bn_norm.artifact,
            &btc_reg,
            "H1",
            &bn_bars,
            &bn_norm.quarantine,
            None,
            Some((&bn_payload, &bn_page)),
        )
        .unwrap();
    drop(store);

    // Real CLI rebuild-from-raw must succeed with exact baseline digest (M5)!
    let dst_dir = tempfile::tempdir().unwrap();
    let dst_db = dst_dir.path().join("rebuilt_legacy.sqlite");
    let cli = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&src_db)
        .args(["--target-db"])
        .arg(&dst_db)
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "legacy rebuild failed: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let summary: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(summary["digest_exact_match"], true);
    assert_eq!(summary["pages_replayed"], 2);
    assert_eq!(summary["pages_using_copied_currency"], 2);
    assert_eq!(
        summary["target_db_digest_sha256"],
        "940ba9eac52effe22247c8a472729ada335b28a973d0853efb03c9bb375a5d3f"
    );

    // Must verify price_currency in target DB (not just digest!).
    let rebuilt_store = SqliteMarketStore::open(&dst_db).unwrap();
    let (_, eur_id) = exness_listing_id("EURUSD").unwrap();
    let (_, btc_id) = binance_spot_listing_id("BTCUSDT").unwrap();
    assert_eq!(
        rebuilt_store
            .load_stored_instrument_registration(&eur_id)
            .unwrap()
            .unwrap()
            .listing
            .price_currency
            .as_str(),
        "USD"
    );
    assert_eq!(
        rebuilt_store
            .load_stored_instrument_registration(&btc_id)
            .unwrap()
            .unwrap()
            .listing
            .price_currency
            .as_str(),
        "USDT"
    );
    drop(rebuilt_store);

    // Delete BTCUSDT listing from a copy of source DB -> legacy rebuild MUST fail naming the page
    // and exit non-zero leaving NO partial target DB!
    let broken_src = dir.path().join("legacy_no_listing.sqlite");
    std::fs::copy(&src_db, &broken_src).unwrap();
    sqlite_exec(
        &broken_src,
        "PRAGMA foreign_keys = OFF; DELETE FROM listings WHERE listing_id = 'binance:BINANCE:BTCUSDT:SPOT';",
    );
    let failed_target = dst_dir.path().join("should_not_exist.sqlite");
    let fail_cli = Command::new(bin())
        .args(["rebuild-from-raw", "--source-db"])
        .arg(&broken_src)
        .args(["--target-db"])
        .arg(&failed_target)
        .args(["--raw-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!fail_cli.status.success());
    let stderr = String::from_utf8_lossy(&fail_cli.stderr);
    assert!(
        stderr.contains(bn_job.job_id.as_str()) && stderr.contains("page_seq=1"),
        "error must name failing page, got: {stderr}"
    );
    assert!(
        !failed_target.exists(),
        "failed rebuild must remove target DB"
    );

    // M6: New pipeline version page WITHOUT currency in context MUST fail even when listing exists!
    let m6_bn_dir = tempfile::tempdir().unwrap();
    let m6_bn_src = m6_bn_dir.path().join("m6_bn_src.sqlite");
    {
        let mut s = SqliteMarketStore::open(&m6_bn_src).unwrap();
        let bn_p =
            write_raw_payload_file(m6_bn_dir.path(), "binance", &bn_raw, clock.now()).unwrap();
        let bn_j = submit_and_claim(
            &mut s,
            "m6-bn",
            &BackfillProviderBarsParams {
                provider: "binance".into(),
                instrument: "BTCUSDT".into(),
                timeframe: "1h".into(),
                from: "2026-12-14T00:00:00Z".into(),
                to: "2026-12-14T01:00:00Z".into(),
                count_per_page: 100,
                calendar_config_path: None,
            },
            &clock,
        );
        let m6_page = RawPayloadPageRecord {
            job_id: bn_j.job_id.clone(),
            page_seq: 1,
            provider: "binance".into(),
            source_kind: "rest_klines".into(),
            instrument: "BTCUSDT".into(),
            timeframe: "H1".into(),
            origin_class: DataOriginClass::SyntheticFixture,
            payload_sha256: bn_p.payload_sha256.clone(),
            locator_masked: "https://api.binance.com/api/v3/klines?page=0".into(),
            received_at: clock.now(),
            pipeline_version: BINANCE_PIPELINE_VERSION.into(),
            request_context_json: json!({
                "from_utc": "2026-12-14T00:00:00.000000Z",
                "to_utc": "2026-12-14T01:00:00.000000Z",
                "cursor_utc": "2026-12-14T00:00:00.000000Z",
                "binance_interval": "1h",
                "count_per_page": 100
            })
            .to_string(),
        };
        s.persist_intraday_page_with_raw(
            "backfill-m6-bn",
            BINANCE_PIPELINE_VERSION,
            DataOriginClass::SyntheticFixture,
            clock.now(),
            &bn_norm.artifact,
            &btc_reg,
            "H1",
            &bn_bars,
            &bn_norm.quarantine,
            None,
            Some((&bn_p, &m6_page)),
        )
        .unwrap();
        drop(s);
        let m6_target = dst_dir.path().join("m6_should_not_exist.sqlite");
        let m6_err = rebuild_db_from_raw_payloads(&m6_bn_src, &m6_target, None)
            .expect_err("new pipeline version page missing symbol_info must fail (M6)");
        assert!(
            m6_err.contains(bn_j.job_id.as_str()) && m6_err.contains("page_seq=1"),
            "{m6_err}"
        );
        assert!(!m6_target.exists());
    }

    // Also test M6 for Exness new pipeline version missing currency in provider_condition.
    let m6_ex_dir = tempfile::tempdir().unwrap();
    let m6_ex_src = m6_ex_dir.path().join("m6_ex_src.sqlite");
    {
        let mut s = SqliteMarketStore::open(&m6_ex_src).unwrap();
        let ex_p =
            write_raw_payload_file(m6_ex_dir.path(), "exness", &ex_raw, clock.now()).unwrap();
        let ex_j = submit_and_claim(
            &mut s,
            "m6-ex",
            &BackfillProviderBarsParams {
                provider: "exness".into(),
                instrument: "EURUSD".into(),
                timeframe: "H1".into(),
                from: "2026-12-14T00:00:00Z".into(),
                to: "2026-12-14T02:00:00Z".into(),
                count_per_page: 100,
                calendar_config_path: None,
            },
            &clock,
        );
        let m6_page = RawPayloadPageRecord {
            job_id: ex_j.job_id.clone(),
            page_seq: 1,
            provider: "exness".into(),
            source_kind: "rest_candles".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            origin_class: DataOriginClass::SyntheticFixture,
            payload_sha256: ex_p.payload_sha256.clone(),
            locator_masked: "/v1/market-data/accounts/***5678/candles?page=0".into(),
            received_at: clock.now(),
            pipeline_version: EXNESS_PIPELINE_VERSION.into(),
            request_context_json: json!({
                "from_utc": "2026-12-14T00:00:00.000000Z",
                "to_utc": "2026-12-14T02:00:00.000000Z",
                "cursor_utc": "2026-12-14T00:00:00.000000Z",
                "count_per_page": 100,
                "provider_condition": eur_cond_legacy
            })
            .to_string(),
        };
        s.persist_intraday_page_with_raw(
            "backfill-m6-ex",
            EXNESS_PIPELINE_VERSION,
            DataOriginClass::SyntheticFixture,
            clock.now(),
            &ex_norm.artifact,
            &eur_reg,
            "H1",
            &ex_bars,
            &ex_norm.quarantine,
            None,
            Some((&ex_p, &m6_page)),
        )
        .unwrap();
        drop(s);
        let m6_ex_target = dst_dir.path().join("m6_ex_should_not_exist.sqlite");
        let m6_ex_err = rebuild_db_from_raw_payloads(&m6_ex_src, &m6_ex_target, None)
            .expect_err("new Exness pipeline page missing currency must fail (M6)");
        assert!(
            m6_ex_err.contains(ex_j.job_id.as_str()) && m6_ex_err.contains("page_seq=1"),
            "{m6_ex_err}"
        );
        assert!(!m6_ex_target.exists());
    }

    // A5 & M7: DB with wrong guessed currency on existing listing gets repaired by next backfill,
    // keeping bar count and canonical digest identical!
    let upsert_dir = tempfile::tempdir().unwrap();
    let upsert_db = upsert_dir.path().join("upsert.sqlite");
    {
        let mut s = SqliteMarketStore::open(&upsert_db).unwrap();
        let p = BackfillProviderBarsParams {
            provider: "exness".into(),
            instrument: "BTCUSDT".into(),
            timeframe: "H1".into(),
            from: "2026-12-14T00:00:00Z".into(),
            to: "2026-12-14T00:00:00Z".into(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let j1 = submit_and_claim(&mut s, "upsert-1", &p, &clock);
        let cond_ok = json!({
            "category": "Crypto",
            "base_currency": "BTC",
            "quote_currency": "USDT",
            "point_digits": 2,
            "trade_sessions": crypto_24_7_sessions()
        });
        run_backfill_with_source(
            &j1,
            &mut s,
            &clock,
            &p,
            &ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "86000.00", "86020.00")]),
            DataOriginClass::SyntheticFixture,
            "***0001",
            &cond_ok,
        )
        .unwrap();
    }
    let digest_before = SqliteMarketStore::open(&upsert_db)
        .unwrap()
        .intraday_db_canonical_digest()
        .unwrap();
    // Corrupt stored listing currency & canonical market_class to simulate old guessed DB row.
    sqlite_exec(
        &upsert_db,
        "UPDATE listings SET price_currency = 'SDT', settlement_currency = 'SDT' WHERE symbol = 'BTCUSDT'; \
         UPDATE canonical_instruments SET market_class = 'other', underlying = 'BTCU/SDT' WHERE canonical_instrument_id = 'BTCUSDT';",
    );
    // Re-run backfill with real provider condition -> must repair listing & canonical_instruments!
    {
        let mut s = SqliteMarketStore::open(&upsert_db).unwrap();
        let p = BackfillProviderBarsParams {
            provider: "exness".into(),
            instrument: "BTCUSDT".into(),
            timeframe: "H1".into(),
            from: "2026-12-14T00:00:00Z".into(),
            to: "2026-12-14T00:00:00Z".into(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let j2 = submit_and_claim(&mut s, "upsert-2", &p, &clock);
        let cond_ok = json!({
            "category": "Crypto",
            "base_currency": "BTC",
            "quote_currency": "USDT",
            "point_digits": 2,
            "trade_sessions": crypto_24_7_sessions()
        });
        run_backfill_with_source(
            &j2,
            &mut s,
            &clock,
            &p,
            &ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "86000.00", "86020.00")]),
            DataOriginClass::SyntheticFixture,
            "***0001",
            &cond_ok,
        )
        .unwrap();
        let (_, lid) = exness_listing_id("BTCUSDT").unwrap();
        let repaired = s
            .load_stored_instrument_registration(&lid)
            .unwrap()
            .unwrap();
        assert_eq!(repaired.listing.price_currency.as_str(), "USDT");
        assert_eq!(repaired.listing.settlement_currency.as_str(), "USDT");
        assert_eq!(repaired.instrument.market_class, MarketClass::Crypto);
        assert_eq!(
            repaired.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("BTC/USDT")
        );
        assert_eq!(s.intraday_db_canonical_digest().unwrap(), digest_before);
        assert_eq!(s.intraday_db_bar_counts().unwrap(), (2, 2));
    }
}

/// Criterion 5 & Mutation M14: 17:00 America/New_York across both DST transitions,
/// plus rejection of spring-forward gap and fall-back ambiguous local times.
#[test]
fn c5_dst_session_close_america_new_york_across_both_transitions() {
    let venue = VenueId::new("NY_FX").unwrap();
    let make_cal = |date: NaiveDate, close_local: &str, tz: &str| VenueCalendar {
        calendar_id: format!("cal-ny-{date}-{close_local}"),
        venue_id: venue.clone(),
        calendar_version: "v1".into(),
        source: "test".into(),
        source_status: "verified".into(),
        valid_from: date,
        valid_to: date,
        recorded_at: utc_from_text("2026-01-01T00:00:00Z").unwrap(),
        days: vec![VenueCalendarDay {
            calendar_date: date,
            availability: Availability::Open,
            note: None,
            sessions: vec![VenueCalendarSession {
                sequence: 1,
                open_time_local: "00:00".into(),
                close_time_local: close_local.into(),
                timezone: tz.into(),
            }],
        }],
    };

    for (date_s, expected_utc) in [
        ("2026-10-30", "2026-10-30T21:00:00Z"),
        ("2026-11-02", "2026-11-02T22:00:00Z"),
        ("2027-03-12", "2027-03-12T22:00:00Z"),
        ("2027-03-15", "2027-03-15T21:00:00Z"),
    ] {
        let d = NaiveDate::parse_from_str(date_s, "%Y-%m-%d").unwrap();
        let cal = make_cal(d, "17:00", "America/New_York");
        let got = resolve_historical_decision_time(None, d, &[cal], Some(&venue)).unwrap();
        assert_eq!(
            got,
            utc_from_text(expected_utc).unwrap(),
            "DST close mismatch on {date_s} (M14)"
        );
    }

    // Fall-back ambiguous local time (2026-11-01 01:30 America/New_York) -> error!
    let ambig_d = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let ambig_err = resolve_historical_decision_time(
        None,
        ambig_d,
        &[make_cal(ambig_d, "01:30", "America/New_York")],
        Some(&venue),
    )
    .unwrap_err();
    assert!(ambig_err.contains("ambiguous"), "{ambig_err}");

    // Spring-forward non-existent local time (2027-03-14 02:30 America/New_York) -> error!
    let gap_d = NaiveDate::from_ymd_opt(2027, 3, 14).unwrap();
    let gap_err = resolve_historical_decision_time(
        None,
        gap_d,
        &[make_cal(gap_d, "02:30", "America/New_York")],
        Some(&venue),
    )
    .unwrap_err();
    assert!(gap_err.contains("non-existent"), "{gap_err}");

    // Legacy fixed aliases still work.
    let d_idx = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    for (tz, expected) in [
        ("WIB", "2026-12-20T09:00:00Z"),
        ("WITA", "2026-12-20T08:00:00Z"),
        ("WIT", "2026-12-20T07:00:00Z"),
        ("+07:00", "2026-12-20T09:00:00Z"),
    ] {
        let got = resolve_historical_decision_time(
            None,
            d_idx,
            &[make_cal(d_idx, "16:00", tz)],
            Some(&venue),
        )
        .unwrap();
        assert_eq!(got, utc_from_text(expected).unwrap(), "{tz}");
    }
}

/// Criterion 4 & Mutations M11, M12:
/// - 11 Mar 2027 (last projected day = 25 Mar = valid_to) -> NO warning.
/// - 12 Mar 2027 (last projected day = 26 Mar > valid_to) -> warning with version & valid_to.
/// - Crypto-only watchlist -> NO warning.
/// - Real recorder loop crossing midnight 11 Mar -> 12 Mar emits warning on daily refresh (M11).
#[test]
fn c4_calendar_expiry_warning_at_start_and_daily_refresh_and_silent_for_crypto() {
    let cfg = repo_calendar_cfg();
    let fx_entry = WatchlistEntry {
        instrument: "EURUSD".into(),
        tier: RecordingTier::Active,
        asset_class: InstrumentAssetClass::ForexMajor,
        data_label: "live_forex_major".into(),
        point_digits: 5,
    };
    let crypto_entry = WatchlistEntry {
        instrument: "BTCUSD".into(),
        tier: RecordingTier::Active,
        asset_class: InstrumentAssetClass::CryptoCfd,
        data_label: "live_crypto_cfd".into(),
        point_digits: 2,
    };

    // Boundary check (M12): 11 March -> None; 12 March -> Some(warning).
    let mar11 = utc_from_text("2027-03-11T12:00:00Z").unwrap();
    let mar12 = utc_from_text("2027-03-12T00:00:01Z").unwrap();
    assert!(
        calendar_window_expiry_warning(std::slice::from_ref(&fx_entry), mar11, Some(&cfg))
            .is_none(),
        "11 Mar 2027 (14d -> 25 Mar == valid_to) must not warn yet (M12)"
    );
    let warn = calendar_window_expiry_warning(&[fx_entry], mar12, Some(&cfg))
        .expect("12 Mar 2027 (14d -> 26 Mar > valid_to) must warn (M12)");
    assert!(warn.contains("exness_calendar_v0.3"), "{warn}");
    assert!(warn.contains("2027-03-25"), "{warn}");

    // Crypto-only watchlist never warns.
    assert!(calendar_window_expiry_warning(&[crypto_entry], mar12, Some(&cfg)).is_none());

    // Real recorder loop crossing UTC midnight 2027-03-11 -> 2027-03-12 triggers daily refresh warning (M11).
    struct ShiftedClock {
        offset: Mutex<chrono::Duration>,
        reads: AtomicUsize,
    }
    impl Clock for ShiftedClock {
        fn now(&self) -> DateTime<Utc> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Utc::now() + *self.offset.lock().unwrap()
        }
    }
    // Starts well before midnight. The test moves it past midnight only once the recorder runs,
    // so a slow machine cannot start the recorder on the next day.
    let clock = Arc::new(ShiftedClock {
        offset: Mutex::new(utc_from_text("2027-03-11T23:30:00Z").unwrap() - Utc::now()),
        reads: AtomicUsize::new(0),
    });

    // Local minimal WebSocket server accepting the recorder connection.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let (subscribed_tx, subscribed_rx) = std::sync::mpsc::channel();
    let server_handle = rt.spawn(async move {
        #[allow(clippy::result_large_err)]
        let accept =
            |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
             mut resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                resp.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    "exness-ws-protocol".parse().unwrap(),
                );
                Ok(resp)
            };
        while let Ok((stream, _)) = listener.accept().await {
            if let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, accept).await {
                use futures_util::StreamExt;
                while let Some(Ok(_)) = ws.next().await {
                    let _ = subscribed_tx.send(());
                }
            }
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let _ = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    let cfg_path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/venue_calendar.exness_v0_3.toml"
    ))
    .to_path_buf();
    let params = RecorderRunParams {
        data_dir: dir.path().to_path_buf(),
        db_file: "aiges.sqlite".into(),
        active_instruments: vec!["EURUSD".into()],
        discovery_instruments: vec![],
        config: RecorderConfig {
            // Above the clock jump, so the jump is not taken for a stalled feed.
            gap_threshold_seconds: 3_600,
            flush_interval_ms: 100,
            ..Default::default()
        },
        // Longer than every wait below, so only the stop file ends the recording.
        duration_sec: 180,
        simulate_disconnects: 0,
        holidays_config: Some(cfg_path),
        summary_out: None,
    };
    let creds = HashMap::from([
        ("EXN_APIKEY".to_string(), "exnsk-test-local".to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        ("EXN_DEMO_ACCOUNT_ID".to_string(), "1".to_string()),
        (
            "EXN_DISCOVERY_BASE_URL".to_string(),
            "test.invalid".to_string(),
        ),
    ]);
    let url = format!("ws://{addr}");
    let clock_clone = clock.clone();
    let handle = std::thread::spawn(move || {
        let cond = json!({
            "category": "Majors",
            "base_currency": "EUR",
            "quote_currency": "USD",
            "point_digits": 5,
            "trade_sessions": regular_fx_sessions()
        });
        run_price_recorder_with(
            params,
            RecorderTiming {
                connect_timeout: Duration::from_secs(2),
                backoff_base: Duration::from_millis(50),
                backoff_max: Duration::from_millis(200),
                strike_cooldown: Duration::from_secs(1),
                stable_after: Duration::from_secs(1),
                calendar_retry: Duration::from_millis(200),
                pong_timeout: Duration::from_secs(5),
                silence_factor: 20,
            },
            clock_clone.as_ref(),
            || {
                Ok(RecorderProvider {
                    access_point: url,
                    ws_creds: aiges_data::providers::exness::ExnessCredentials::from_map(&creds)
                        .map_err(|e| e.to_string())?,
                    account_masked: "***0001".into(),
                    ws_strike_threshold: 10,
                    fetch_condition: Arc::new(move |_| Ok(cond.clone())),
                })
            },
        )
    });

    let eurusd_v = exness_instrument_venue_id("EURUSD");
    let calendars = || {
        let store = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
        let cals = store.load_venue_calendars().unwrap_or_default();
        cals.iter().filter(|c| c.venue_id == eurusd_v).count()
    };
    // Every wait ends with a clear failure: on its deadline, or when the recorder ends early.
    let wait_for = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(!handle.is_finished(), "recorder ended before: {what}");
            assert!(Instant::now() < deadline, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    // The recorder reads the clock about four times in every pass of its loop, so this many more
    // reads are about three whole passes: enough to fetch and store a wrong extra calendar.
    let several_passes = |when: &str| {
        let from = clock.reads.load(Ordering::SeqCst);
        wait_for(when, &|| clock.reads.load(Ordering::SeqCst) >= from + 12);
    };

    // The recorder runs on 11 March: it stored that day's calendar and subscribed to the feed.
    wait_for("the recorder to subscribe", &|| {
        subscribed_rx.try_recv().is_ok()
    });
    several_passes("recorder passes before midnight");
    assert_eq!(calendars(), 1, "no refresh before midnight");

    // Cross midnight to 2027-03-12. Only the daily refresh stores a second calendar, once.
    *clock.offset.lock().unwrap() = utc_from_text("2027-03-12T00:00:01Z").unwrap() - Utc::now();
    wait_for(
        "daily calendar refresh across 2027-03-11 -> 2027-03-12",
        &|| calendars() >= 2,
    );
    several_passes("recorder passes after the refresh");
    assert_eq!(calendars(), 2, "one refresh per day");

    std::fs::write(dir.path().join("engine.stop"), b"stop\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !handle.is_finished() {
        assert!(Instant::now() < deadline, "recorder did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    let summary = handle.join().unwrap().unwrap();
    server_handle.abort();
    assert!(
        summary
            .calendar_warnings
            .iter()
            .any(|w| w.contains("exness_calendar_v0.3") && w.contains("2027-03-25")),
        "daily refresh crossing into 2027-03-12 must record expiry warning (M11), got: {:?}",
        summary.calendar_warnings
    );
}

/// Criterion 6 & Mutation M15:
/// - Early close 24 Dec 2026 from provider trade_sessions: 21:58:59 OPEN, 21:59:00 CLOSED.
/// - Daily refresh supersedes earlier regular-week projection.
/// - Provider-vs-config mismatch takes earliest close and emits warning naming both sources.
#[test]
fn c6_early_close_dec24_daily_refresh_override_and_provider_config_mismatch() {
    let venue = exness_instrument_venue_id("EURUSD");
    let cfg = repo_calendar_cfg();

    // 1. Provider Christmas-week sessions (Thu 21:58:59 close) -> 21:58:59 OPEN, 21:59:00 CLOSED (M15).
    let (cal_xmas, warnings_match) = parse_exness_trade_sessions_to_calendar_with_warnings(
        "EURUSD",
        &christmas_week_fx_sessions(),
        utc_from_text("2026-12-24T00:00:00Z").unwrap(),
        14,
        Some(&cfg),
    )
    .unwrap();
    assert!(
        warnings_match.is_empty(),
        "matching provider & config on Christmas week should emit 0 mismatch warnings, got: {warnings_match:?}"
    );
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T21:58:59Z").unwrap(),
            std::slice::from_ref(&cal_xmas),
        )
        .availability,
        Some(Availability::Open)
    );
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T21:59:00Z").unwrap(),
            std::slice::from_ref(&cal_xmas),
        )
        .availability,
        Some(Availability::Closed)
    );

    // 2. Daily refresh replaces an earlier projection recorded on 20 Dec (without early close).
    let cal_early_unrestricted = parse_exness_trade_sessions_to_calendar(
        "EURUSD",
        &regular_fx_sessions(),
        utc_from_text("2026-12-20T00:00:00Z").unwrap(),
        14,
        None,
    )
    .unwrap();
    let cal_refreshed = parse_exness_trade_sessions_to_calendar(
        "EURUSD",
        &christmas_week_fx_sessions(),
        utc_from_text("2026-12-24T00:00:00Z").unwrap(),
        14,
        None,
    )
    .unwrap();
    let cals = vec![cal_early_unrestricted, cal_refreshed];
    // Before refresh (23 Dec), 24 Dec isn't reached yet; at 24 Dec 21:59:00Z newer calendar wins -> CLOSED!
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T21:58:59Z").unwrap(),
            &cals,
        )
        .availability,
        Some(Availability::Open)
    );
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T21:59:00Z").unwrap(),
            &cals,
        )
        .availability,
        Some(Availability::Closed)
    );

    // 3. Mismatch (B6): provider says Thu 23:59:59 while config says early_close 21:58:59 ->
    // earliest (21:58:59) wins AND warning names both sources.
    let (cal_mismatch_a, warns_a) = parse_exness_trade_sessions_to_calendar_with_warnings(
        "EURUSD",
        &regular_fx_sessions(),
        utc_from_text("2026-12-24T00:00:00Z").unwrap(),
        14,
        Some(&cfg),
    )
    .unwrap();
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T21:59:00Z").unwrap(),
            &[cal_mismatch_a],
        )
        .availability,
        Some(Availability::Closed)
    );
    assert!(
        warns_a.iter().any(|w| {
            w.contains("2026-12-24")
                && w.contains("exness_trade_sessions")
                && w.contains("exness_calendar_v0.3")
        }),
        "mismatch warning must name both provider and config sources: {warns_a:?}"
    );

    // 4. Mismatch (reverse): provider closes earlier (18:00:00) than config (21:58:59) ->
    // earliest (18:00:00) wins AND warning names both sources.
    let earlier_provider = json!([
        {"trade_mode":"enabled","week_start_time":"Thu, 00:00:00","week_end_time":"Thu, 18:00:00"},
        {"trade_mode":"trading_disabled","week_start_time":"Thu, 18:00:01","week_end_time":"Sat, 23:59:59"}
    ]);
    let (cal_mismatch_b, warns_b) = parse_exness_trade_sessions_to_calendar_with_warnings(
        "EURUSD",
        &earlier_provider,
        utc_from_text("2026-12-24T00:00:00Z").unwrap(),
        14,
        Some(&cfg),
    )
    .unwrap();
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T18:00:00Z").unwrap(),
            std::slice::from_ref(&cal_mismatch_b),
        )
        .availability,
        Some(Availability::Open)
    );
    assert_eq!(
        evaluate_market_clock_at(
            &venue,
            utc_from_text("2026-12-24T18:00:01Z").unwrap(),
            &[cal_mismatch_b],
        )
        .availability,
        Some(Availability::Closed)
    );
    assert!(
        warns_b.iter().any(|w| {
            w.contains("2026-12-24")
                && w.contains("exness_trade_sessions")
                && w.contains("exness_calendar_v0.3")
        }),
        "reverse mismatch warning must name both sources: {warns_b:?}"
    );
}

/// Criterion 7, B7, Mutations M16 & M17:
/// - Exness crypto backfill persists venue calendar BEFORE page 1 without forex holiday overlay
///   (BTCUSD 25 Dec 2026 stays OPEN -> kills M17).
/// - Missing/corrupt trade_sessions fails crypto backfill before page 1.
/// - Crash right after persisting crypto calendar and before page 1 resumes cleanly with 0 duplicates.
/// - Forex backfill does NOT persist venue calendar.
#[test]
fn c7_crypto_backfill_persists_calendar_resumes_after_crash_and_ignores_fx_holidays() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("crypto_cal.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());
    let cfg = repo_calendar_cfg();

    // 1. Missing trade_sessions for crypto -> fails before page 1.
    let p_bad = BackfillProviderBarsParams {
        provider: "exness".into(),
        instrument: "BTCUSD".into(),
        timeframe: "H1".into(),
        from: "2026-12-14T00:00:00Z".into(),
        to: "2026-12-14T00:00:00Z".into(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let j_bad = submit_and_claim(&mut store, "crypto-no-ts", &p_bad, &clock);
    assert!(run_backfill_with_source_and_calendar(
        &j_bad,
        &mut store,
        &clock,
        &p_bad,
        &ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "86000", "86010")]),
        DataOriginClass::SyntheticFixture,
        "***0001",
        &json!({"category": "Crypto", "base_currency": "BTC", "quote_currency": "USD", "point_digits": 2}),
        Some(&cfg),
    )
    .is_err());

    // 2. Crash AFTER crypto calendar is persisted and BEFORE page 1 -> calendar exists in DB,
    //    0 bars committed; resuming on the exact same clock second (same calendar_id!) succeeds
    //    without error and with 0 duplicate bars!
    let p_btc = BackfillProviderBarsParams {
        provider: "exness".into(),
        instrument: "BTCUSD".into(),
        timeframe: "H1".into(),
        from: "2026-12-14T00:00:00Z".into(),
        to: "2026-12-14T01:00:00Z".into(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let j_btc = submit_and_claim(&mut store, "crypto-crash-resume", &p_btc, &clock);
    let btc_cond = json!({
        "category": "Crypto",
        "base_currency": "BTC",
        "quote_currency": "USD",
        "point_digits": 2,
        "trade_sessions": crypto_24_7_sessions()
    });
    let crash_src = ScriptedExness::fail_first_then_single(vec![
        candle("2026-12-14T00:00:00Z", "86000", "86010"),
        candle("2026-12-14T01:00:00Z", "86100", "86110"),
    ]);
    assert!(run_backfill_with_source_and_calendar(
        &j_btc,
        &mut store,
        &clock,
        &p_btc,
        &crash_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &btc_cond,
        Some(&cfg),
    )
    .is_err());
    // Calendar was already persisted BEFORE page 1 (M16)!
    let btc_venue = exness_instrument_venue_id("BTCUSD");
    let cals_mid = store.load_venue_calendars().unwrap();
    assert!(
        cals_mid.iter().any(|c| c.venue_id == btc_venue),
        "crypto calendar must be persisted before page 1 (M16)"
    );
    assert_eq!(store.intraday_db_bar_counts().unwrap(), (0, 0));

    // Resume on same clock second -> identical calendar_id skipped cleanly, bars persisted, 0 duplicates!
    let ok_src = ScriptedExness::single(vec![
        candle("2026-12-14T00:00:00Z", "86000", "86010"),
        candle("2026-12-14T01:00:00Z", "86100", "86110"),
    ]);
    let res = run_backfill_with_source_and_calendar(
        &j_btc,
        &mut store,
        &clock,
        &p_btc,
        &ok_src,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &btc_cond,
        Some(&cfg),
    )
    .unwrap();
    finish_job_result(&mut store, &j_btc, Ok(res), &clock).unwrap();
    assert_eq!(store.intraday_db_bar_counts().unwrap(), (4, 4));

    // M17: Persisted BTCUSD calendar must NOT use the forex holiday overlay:
    // - stays OPEN on Christmas 2026-12-25;
    // - has no `+hol-` holiday-overlay tag in calendar_id;
    // - stays OPEN outside the forex config window (2027-03-26, after valid_to=2027-03-25).
    let cals = store.load_venue_calendars().unwrap();
    let btc_cal = cals
        .iter()
        .find(|c| c.venue_id == btc_venue)
        .expect("BTCUSD calendar must exist");
    assert!(
        !btc_cal.calendar_id.contains("+hol-"),
        "crypto calendar must be built without holiday overlay (M17): {}",
        btc_cal.calendar_id
    );
    let xmas_eval = evaluate_market_clock_at(
        &btc_venue,
        utc_from_text("2026-12-25T12:00:00Z").unwrap(),
        &cals,
    );
    assert_eq!(
        xmas_eval.availability,
        Some(Availability::Open),
        "BTCUSD must stay OPEN on Christmas (M17): {xmas_eval:?}"
    );
    let clock_post_window = FixedClock::new(utc_from_text("2027-03-26T00:00:00Z").unwrap());
    let j_btc_post = submit_and_claim(
        &mut store,
        "crypto-post-fx-window",
        &p_btc,
        &clock_post_window,
    );
    run_backfill_with_source_and_calendar(
        &j_btc_post,
        &mut store,
        &clock_post_window,
        &p_btc,
        &ScriptedExness::single(vec![
            candle("2026-12-14T00:00:00Z", "86000", "86010"),
            candle("2026-12-14T01:00:00Z", "86100", "86110"),
        ]),
        DataOriginClass::SyntheticFixture,
        "***0001",
        &btc_cond,
        Some(&cfg),
    )
    .unwrap();
    let cals_post = store.load_venue_calendars().unwrap();
    let post_window_eval = evaluate_market_clock_at(
        &btc_venue,
        utc_from_text("2027-03-26T12:00:00Z").unwrap(),
        &cals_post,
    );
    assert_eq!(
        post_window_eval.availability,
        Some(Availability::Open),
        "BTCUSD must stay OPEN after forex config valid_to (M17): {post_window_eval:?}"
    );

    // 3. Forex backfill must NOT persist a venue calendar row (B7).
    let p_fx = BackfillProviderBarsParams {
        provider: "exness".into(),
        instrument: "EURUSD".into(),
        timeframe: "H1".into(),
        from: "2026-12-14T00:00:00Z".into(),
        to: "2026-12-14T00:00:00Z".into(),
        count_per_page: 10,
        calendar_config_path: None,
    };
    let j_fx = submit_and_claim(&mut store, "fx-no-cal-persist", &p_fx, &clock);
    run_backfill_with_source_and_calendar(
        &j_fx,
        &mut store,
        &clock,
        &p_fx,
        &ScriptedExness::single(vec![candle("2026-12-14T00:00:00Z", "1.05", "1.06")]),
        DataOriginClass::SyntheticFixture,
        "***0001",
        &json!({
            "category": "Majors",
            "base_currency": "EUR",
            "quote_currency": "USD",
            "point_digits": 5,
            "trade_sessions": regular_fx_sessions()
        }),
        Some(&cfg),
    )
    .unwrap();
    let eurusd_venue = exness_instrument_venue_id("EURUSD");
    assert!(
        store
            .load_venue_calendars()
            .unwrap()
            .iter()
            .all(|c| c.venue_id != eurusd_venue),
        "forex backfill must not persist venue calendar rows"
    );
}

/// Criteria 10, 11, 12 & Mutations M18, M19, M20, M21:
/// - C10 (AUD-P0-DATA-15, M18): same page with regular-week vs Christmas-week trade_sessions
///   produces identical data_quality (`Gap` on regular Friday 2026-12-11) and identical digest.
/// - B9 availability_note labels: `regular_week_extrapolated`, `regular_week`, `closure:<date>`.
/// - C11 (M19): instrument absent from calendar config (EURGBP) never inherits another instrument.
/// - C12 (M20): past holiday (2023-12-25) stays `Gap` even though 2026-12-25 is a closure.
/// - M21: rebuild-from-raw uses the `historical_calendar` saved in `request_context_json`, so
///   changing or removing the on-disk config does NOT change rebuilt data_quality or digest.
#[test]
fn c10_c11_c12_historical_gap_calendar_k25_and_rebuild_uses_saved_context() {
    let cfg = repo_calendar_cfg();
    let clock = FixedClock::new(utc_from_text("2027-01-15T00:00:00Z").unwrap());

    // 1. Criterion 10 & M18: regular Friday 2026-12-11 gap (10:00Z -> 12:00Z) under regular-week
    //    vs Christmas-week trade_sessions -> BOTH produce Gap and identical DB digest!
    let run_with_sessions = |sessions: Value| {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c10.sqlite");
        let mut store = SqliteMarketStore::open(&db).unwrap();
        let p = BackfillProviderBarsParams {
            provider: "exness".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            from: "2026-12-11T10:00:00Z".into(),
            to: "2026-12-11T12:00:00Z".into(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let j = submit_and_claim(&mut store, "c10-job", &p, &clock);
        let src = ScriptedExness::single(vec![
            candle("2026-12-11T10:00:00Z", "1.05000", "1.05010"),
            candle("2026-12-11T12:00:00Z", "1.05050", "1.05060"),
        ]);
        let cond = json!({
            "category": "Majors",
            "base_currency": "EUR",
            "quote_currency": "USD",
            "point_digits": 5,
            "trade_sessions": sessions
        });
        run_backfill_with_source_and_calendar(
            &j,
            &mut store,
            &clock,
            &p,
            &src,
            DataOriginClass::SyntheticFixture,
            "***0001",
            &cond,
            Some(&cfg),
        )
        .unwrap();
        let (_, lid) = exness_listing_id("EURUSD").unwrap();
        let rows = store.load_intraday_bars(&lid, "H1").unwrap();
        let digest = store.intraday_db_canonical_digest().unwrap();
        (rows[2].data_quality, digest)
    };
    let (dq_reg, dig_reg) = run_with_sessions(regular_fx_sessions());
    let (dq_xmas, dig_xmas) = run_with_sessions(christmas_week_fx_sessions());
    assert_eq!(dq_reg, DataQuality::Gap);
    assert_eq!(
        dq_xmas,
        DataQuality::Gap,
        "Christmas-week trade_sessions must not hide regular Friday gap (AUD-P0-DATA-15 / M18)"
    );
    assert_eq!(dig_reg, dig_xmas);

    // 2. B9 availability_note basis labels + C11 (M19) + C12 (M20).
    let eur_reg = exness_registration_from_condition(
        "EURUSD",
        &json!({"category":"Majors","base_currency":"EUR","quote_currency":"USD"}),
    )
    .unwrap();
    let eur_hist = HistoricalGapCalendar::from_venue_calendar_config("EURUSD", &cfg);
    let eur_cond = ExnessBarConditions::from_provider_condition_with_calendar(
        &eur_reg,
        &json!({"point_digits": 5}),
        Some(&eur_hist),
    )
    .unwrap();
    let norm_pair = |reg: &aiges_domain::InstrumentRegistration,
                     cond: &ExnessBarConditions,
                     a: &str,
                     b: &str| {
        let body = json!({"candles": [candle(a, "1.05", "1.06"), candle(b, "1.05", "1.06")]});
        let raw = serde_json::to_vec(&body).unwrap();
        normalize_and_validate_exness_page(
            reg,
            cond,
            "H1",
            "fixture",
            &raw,
            &body,
            DataOriginClass::SyntheticFixture,
            clock.now(),
            &mut HashSet::new(),
            &mut None,
        )
        .unwrap()
    };

    // Before evidence_from (2026-12-20) -> regular_week_extrapolated.
    let pre_ev = norm_pair(
        &eur_reg,
        &eur_cond,
        "2026-12-11T21:00:00Z",
        "2026-12-13T22:00:00Z",
    );
    assert_eq!(pre_ev.bars[2].data_quality, DataQuality::Fresh);
    assert!(
        pre_ev.bars[2]
            .availability_note
            .as_deref()
            .unwrap_or("")
            .contains("regular_week_extrapolated"),
        "{:?}",
        pre_ev.bars[2].availability_note
    );

    // On/after evidence_from (2026-12-20) -> regular_week (not extrapolated).
    let post_ev = norm_pair(
        &eur_reg,
        &eur_cond,
        "2027-01-08T21:00:00Z",
        "2027-01-10T22:00:00Z",
    );
    assert_eq!(post_ev.bars[2].data_quality, DataQuality::Fresh);
    let post_note = post_ev.bars[2].availability_note.as_deref().unwrap_or("");
    assert!(
        post_note.contains("regular_week") && !post_note.contains("regular_week_extrapolated"),
        "{post_note}"
    );

    // Christmas 2026 (24 Dec early close + 25 Dec full day + weekend) -> Fresh with closure:<date>.
    let xmas_2026 = norm_pair(
        &eur_reg,
        &eur_cond,
        "2026-12-24T21:00:00Z",
        "2026-12-27T22:00:00Z",
    );
    assert_eq!(xmas_2026.bars[2].data_quality, DataQuality::Fresh);
    let xmas_note = xmas_2026.bars[2].availability_note.as_deref().unwrap_or("");
    assert!(
        xmas_note.contains("closure:2026-12-24") && xmas_note.contains("closure:2026-12-25"),
        "{xmas_note}"
    );

    // Criterion 12 & M20: past holiday 25 Dec 2023 (Monday) has NO closure row -> stays GAP!
    let xmas_2023 = norm_pair(
        &eur_reg,
        &eur_cond,
        "2023-12-25T09:00:00Z",
        "2023-12-25T15:00:00Z",
    );
    assert_eq!(
        xmas_2023.bars[2].data_quality,
        DataQuality::Gap,
        "2023-12-25 must stay GAP without a 2023 closure row (C12 / M20)"
    );

    // Criterion 11 & M19: unlisted instrument EURGBP never inherits EURUSD's calendar!
    let gbp_reg = exness_registration_from_condition(
        "EURGBP",
        &json!({"category":"Minors","base_currency":"EUR","quote_currency":"GBP"}),
    )
    .unwrap();
    let gbp_hist = HistoricalGapCalendar::from_venue_calendar_config("EURGBP", &cfg);
    assert!(gbp_hist.regular_weeks.is_empty() && gbp_hist.closures.is_empty());
    let gbp_cond = ExnessBarConditions::from_provider_condition_with_calendar(
        &gbp_reg,
        &json!({"point_digits": 5}),
        Some(&gbp_hist),
    )
    .unwrap();
    let gbp_xmas = norm_pair(
        &gbp_reg,
        &gbp_cond,
        "2026-12-24T21:00:00Z",
        "2026-12-27T22:00:00Z",
    );
    assert_eq!(
        gbp_xmas.bars[2].data_quality,
        DataQuality::Gap,
        "unlisted instrument EURGBP must not inherit EURUSD closures (C11 / M19)"
    );

    // 3. M21: rebuild-from-raw reads `historical_calendar` from the page's request_context_json,
    //    NOT from the current on-disk config!
    // Run backfill with a CUSTOM calendar config containing a special closure on 2027-02-15
    // (not in the committed repo config!), then run `aiges-worker rebuild-from-raw` (which only
    // sees the committed repo config without 2027-02-15) -> MUST still rebuild with Fresh and exact digest!
    let custom_toml = format!(
        "{}\n[[closure]]\ninstruments = [\"EURUSD\"]\ndate = \"2027-02-15\"\nkind = \"full_day\"\nname = \"Custom Test Closure\"\nsource = \"exness_provider_trade_sessions\"\nobserved_utc = \"2026-12-25T00:00:00Z\"\nstatus = \"provider_verified\"\nreason = \"custom_test_closure\"\n",
        repo_calendar_toml()
    );
    let custom_cfg = load_venue_holidays_config_from_str(&custom_toml).unwrap();
    let m21_dir = tempfile::tempdir().unwrap();
    let m21_src = m21_dir.path().join("m21_src.sqlite");
    {
        let mut s = SqliteMarketStore::open(&m21_src).unwrap();
        let c = FixedClock::new(utc_from_text("2027-02-20T00:00:00Z").unwrap());
        let p = BackfillProviderBarsParams {
            provider: "exness".into(),
            instrument: "EURUSD".into(),
            timeframe: "H1".into(),
            from: "2027-02-14T23:00:00Z".into(),
            to: "2027-02-16T00:00:00Z".into(),
            count_per_page: 10,
            calendar_config_path: None,
        };
        let j = submit_and_claim(&mut s, "m21-custom-closure", &p, &c);
        run_backfill_with_source_and_calendar(
            &j,
            &mut s,
            &c,
            &p,
            &ScriptedExness::single(vec![
                candle("2027-02-14T23:00:00Z", "1.05000", "1.05010"),
                candle("2027-02-16T00:00:00Z", "1.05050", "1.05060"),
            ]),
            DataOriginClass::SyntheticFixture,
            "***0001",
            &json!({
                "category": "Majors",
                "base_currency": "EUR",
                "quote_currency": "USD",
                "point_digits": 5
            }),
            Some(&custom_cfg),
        )
        .unwrap();
        let (_, lid) = exness_listing_id("EURUSD").unwrap();
        let rows = s.load_intraday_bars(&lid, "H1").unwrap();
        assert_eq!(rows[2].data_quality, DataQuality::Fresh);
        assert!(rows[2]
            .availability_note
            .as_deref()
            .unwrap_or("")
            .contains("closure:2027-02-15"));
    }
    let m21_dst_dir = tempfile::tempdir().unwrap();
    let m21_dst = m21_dst_dir.path().join("m21_rebuilt.sqlite");
    let rebuilt = rebuild_db_from_raw_payloads(&m21_src, &m21_dst, None).expect(
        "rebuild-from-raw must use saved historical_calendar context, not current config (M21)",
    );
    assert!(rebuilt.digest_exact_match);
    let rebuilt_store = SqliteMarketStore::open(&m21_dst).unwrap();
    let (_, lid) = exness_listing_id("EURUSD").unwrap();
    let rows = rebuilt_store.load_intraday_bars(&lid, "H1").unwrap();
    assert_eq!(rows[2].data_quality, DataQuality::Fresh);
    assert!(rows[2]
        .availability_note
        .as_deref()
        .unwrap_or("")
        .contains("closure:2027-02-15"));
}
