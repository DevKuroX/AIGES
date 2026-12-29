//! Audit P0 regressions for the backfill jobs (AUD-P0-DATA-02/03/04, AUD-P0-WORKER-17).
//! Synthetic sources only: no network, no credentials.

use std::cell::RefCell;

use aiges_data::providers::binance::{
    BinanceClientError, BinanceKlinePage, BinanceKlineSource, BinanceSourceKind, KlineBar,
};
use aiges_data::providers::exness::{
    exness_listing_id, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
};
use aiges_domain::{
    utc_from_text, BarPriceBasis, Clock, DataOriginClass, Decimal, FixedClock, JobContract,
    JobScope, JobType, NewJob,
};
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::binance_job::run_binance_backfill_with_source;
use aiges_worker::runner::{
    run_backfill_with_source, BackfillProviderBarsParams, JobExecutionError,
};
use serde_json::{json, Value};

const HOUR_MS: i64 = 3_600_000;

fn ms(t: &str) -> i64 {
    utc_from_text(t).unwrap().timestamp_millis()
}

fn candle(t: &str, bid: &str, ask: &str) -> Value {
    json!({"time":t,
        "bid":{"open":bid,"high":bid,"low":bid,"close":bid},
        "ask":{"open":ask,"high":ask,"low":ask,"close":ask},
        "volume":1})
}

fn params(provider: &str, tf: &str, from: &str, to: &str, n: u32) -> BackfillProviderBarsParams {
    let instrument = if provider == "exness" {
        "EURUSD"
    } else {
        "BTCUSDT"
    };
    BackfillProviderBarsParams {
        provider: provider.into(),
        instrument: instrument.into(),
        timeframe: tf.into(),
        from: from.into(),
        to: to.into(),
        count_per_page: n,
        calendar_config_path: None,
    }
}

fn job(
    store: &mut SqliteMarketStore,
    key: &str,
    p: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> JobContract {
    let new_job = NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: "test".into(),
            instruments: vec![p.instrument.clone()],
            team: "data".into(),
            role: "backfill".into(),
            priority: 0,
            priority_reason: "audit regression".into(),
            requester: "test".into(),
        },
        input_refs: vec!["provider:fixture".into()],
        idempotency_key: key.into(),
        payload: serde_json::to_value(p).unwrap(),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 300,
        max_attempts: 3,
    };
    let sub = store.submit_job(&new_job, clock.now()).unwrap();
    store
        .claim_job(&sub.job.job_id, clock.now())
        .unwrap()
        .unwrap()
}

/// Provider model: candles with `time >= from`, ascending, at most `count`.
struct Exness {
    candles: Vec<Value>,
    calls: RefCell<Vec<String>>,
}

impl Exness {
    fn new(candles: Vec<Value>) -> Self {
        Self {
            candles,
            calls: RefCell::default(),
        }
    }
}

impl ExnessCandleSource for Exness {
    fn fetch_candles_page(
        &self,
        _instrument: &str,
        _timeframe: &str,
        from: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        self.calls.borrow_mut().push(from.to_string());
        let page: Vec<Value> = self
            .candles
            .iter()
            .filter(|c| ms(c["time"].as_str().unwrap()) >= ms(from))
            .take(count as usize)
            .cloned()
            .collect();
        let json = json!({ "candles": page });
        Ok(ExnessCandlePage {
            path_and_query: "/fixture".into(),
            raw_bytes: serde_json::to_vec(&json).unwrap(),
            json,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn run_exness(
    store: &mut SqliteMarketStore,
    key: &str,
    now: &str,
    p: &BackfillProviderBarsParams,
    source: &Exness,
) -> Result<Value, JobExecutionError> {
    let clock = FixedClock::new(utc_from_text(now).unwrap());
    let j = job(store, key, p, &clock);
    let condition = json!({
        "point_digits": 5,
        "category": "Majors",
        "base_currency": "EUR",
        "quote_currency": "USD",
        "trade_sessions": [
            {"trade_mode":"enabled","week_start_time":"Sun, 22:05:00","week_end_time":"Fri, 21:57:59"},
            {"trade_mode":"trading_disabled","week_start_time":"Fri, 21:58:00","week_end_time":"Sun, 22:04:59"}
        ]
    });
    run_backfill_with_source(
        &j,
        store,
        &clock,
        p,
        source,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &condition,
    )
    .map(|out| serde_json::from_str(&out.output_json).unwrap())
}

const LATER: &str = "2026-12-20T00:00:00Z";

/// AUD-P0-DATA-03: a fully quarantined page must not end the backfill.
#[test]
fn exness_backfill_continues_after_fully_quarantined_page() {
    let mut candles = vec![
        candle("2026-12-14T00:00:00Z", "1.06", "1.05"),
        candle("2026-12-14T01:00:00Z", "1.06", "1.05"),
    ];
    for h in 2..6 {
        candles.push(candle(&format!("2026-12-14T0{h}:00:00Z"), "1.05", "1.06"));
    }
    let p = params(
        "exness",
        "H1",
        "2026-12-14T00:00:00Z",
        "2026-12-14T05:00:00Z",
        2,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let source = Exness::new(candles);
    let out = run_exness(&mut store, "w01", LATER, &p, &source).unwrap();
    assert_eq!(out["storage_summary"]["paired_timestamps_total"], 4);
    assert_eq!(out["quarantine_total"], 2);
    // The two rejected leading bars are an unexplained hole in the requested range.
    assert_eq!(out["weekday_gap_count"], 1);
    assert_eq!(out["coverage_status"], "INCOMPLETE");
    assert_eq!(out["trailing_gap"], false);
}

/// AUD-P0-DATA-03: no data for an open range is a failure, and a retry asks again.
#[test]
fn exness_empty_answer_for_open_range_fails_and_keeps_cursor() {
    let p = params(
        "exness",
        "H1",
        "2026-12-14T00:00:00Z",
        "2026-12-18T00:00:00Z",
        1000,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let clock = FixedClock::new(utc_from_text(LATER).unwrap());
    let err = run_exness(&mut store, "w02", LATER, &p, &Exness::new(vec![])).unwrap_err();
    assert!(format!("{err:?}").contains("no valid bar"), "{err:?}");
    let j = store
        .submit_job(
            &NewJob {
                job_type: JobType::BackfillProviderBars,
                scope: JobScope {
                    market: "test".into(),
                    instruments: vec!["EURUSD".into()],
                    team: "data".into(),
                    role: "backfill".into(),
                    priority: 0,
                    priority_reason: "audit regression".into(),
                    requester: "test".into(),
                },
                input_refs: vec!["provider:fixture".into()],
                idempotency_key: "w02".into(),
                payload: serde_json::to_value(&p).unwrap(),
                scheduled_at: None,
                deadline: None,
                timeout_seconds: 300,
                max_attempts: 3,
            },
            clock.now(),
        )
        .unwrap()
        .job;
    let cp = store.load_backfill_checkpoint(&j.job_id).unwrap().unwrap();
    assert_eq!(
        cp.next_cursor_utc,
        utc_from_text("2026-12-14T00:00:00Z").unwrap()
    );
}

/// AUD-P0-DATA-03: an empty answer for a range inside the provider's closure is fine.
#[test]
fn exness_empty_answer_for_closed_weekend_is_complete() {
    let p = params(
        "exness",
        "H1",
        "2026-12-12T00:00:00Z",
        "2026-12-13T12:00:00Z",
        1000,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let out = run_exness(&mut store, "w02b", LATER, &p, &Exness::new(vec![])).unwrap();
    assert_eq!(out["coverage_status"], "COMPLETE");
}

/// AUD-P0-DATA-03: data that stops before `to` is reported.
#[test]
fn exness_truncated_history_is_reported_as_trailing_gap() {
    let candles = vec![
        candle("2026-12-14T00:00:00Z", "1.05", "1.06"),
        candle("2026-12-14T01:00:00Z", "1.05", "1.06"),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let exact = params(
        "exness",
        "H1",
        "2026-12-14T00:00:00Z",
        "2026-12-14T01:00:00Z",
        1000,
    );
    let source = Exness::new(candles);
    let out = run_exness(&mut store, "t0", LATER, &exact, &source).unwrap();
    assert_eq!(out["coverage_status"], "COMPLETE");
    let longer = params(
        "exness",
        "H1",
        "2026-12-14T00:00:00Z",
        "2026-12-14T02:00:00Z",
        1000,
    );
    let out = run_exness(&mut store, "t1", LATER, &longer, &source).unwrap();
    assert_eq!(out["trailing_gap"], true);
    assert_eq!(out["weekday_gap_count"], 1);
    assert_eq!(out["coverage_status"], "INCOMPLETE");
}

/// AUD-P0-DATA-02: the running bar is skipped, so the final values are the ones stored.
#[test]
fn exness_running_bar_is_stored_only_with_final_values() {
    let p = params(
        "exness",
        "H1",
        "2026-12-14T09:00:00Z",
        "2026-12-14T10:00:00Z",
        1000,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let done = candle("2026-12-14T09:00:00Z", "1.05000", "1.05010");
    let running = candle("2026-12-14T10:00:00Z", "1.05100", "1.05110");
    let last = candle("2026-12-14T10:00:00Z", "1.05900", "1.05910");
    let first = run_exness(
        &mut store,
        "w03a",
        "2026-12-14T10:30:00Z",
        &p,
        &Exness::new(vec![done.clone(), running]),
    )
    .unwrap();
    assert_eq!(first["incomplete_bars_skipped_total"], 1);
    assert_eq!(first["quarantine_total"], 0);
    assert_eq!(first["coverage_status"], "COMPLETE");
    run_exness(
        &mut store,
        "w03b",
        "2026-12-14T12:00:00Z",
        &p,
        &Exness::new(vec![done, last]),
    )
    .unwrap();
    let (_, eur_listing_id) = exness_listing_id("EURUSD").unwrap();
    let rows = store.load_intraday_bars(&eur_listing_id, "H1").unwrap();
    let bid = rows
        .iter()
        .rfind(|r| r.price_basis == BarPriceBasis::Bid)
        .unwrap();
    assert_eq!(bid.close.to_string(), "1.059");
}

struct Binance<F: Fn(i64) -> (BinanceSourceKind, Vec<KlineBar>)>(F, RefCell<u32>);

impl<F: Fn(i64) -> (BinanceSourceKind, Vec<KlineBar>)> BinanceKlineSource for Binance<F> {
    fn fetch_klines_page(
        &self,
        _symbol: &str,
        _interval: &str,
        start: i64,
        limit: u32,
    ) -> Result<BinanceKlinePage, BinanceClientError> {
        *self.1.borrow_mut() += 1;
        let (source_kind, mut bars) = (self.0)(start);
        bars.retain(|b| b.open_time_ms >= start);
        bars.truncate(limit as usize);
        Ok(BinanceKlinePage {
            source_locator: format!("fixture-{start}"),
            source_kind,
            raw_bytes: start.to_string().into_bytes(),
            bars,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn kline(open_time_ms: i64) -> KlineBar {
    let d = Decimal::from(100);
    KlineBar {
        open_time_ms,
        open: d,
        high: d,
        low: d,
        close: d,
        volume: d,
        close_time_ms: open_time_ms + HOUR_MS - 1,
        quote_volume: d,
        trade_count: 1,
    }
}

fn run_binance(
    p: &BackfillProviderBarsParams,
    source: &dyn BinanceKlineSource,
) -> Result<Value, JobExecutionError> {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let clock = FixedClock::new(utc_from_text(LATER).unwrap());
    let j = job(&mut store, "binance", p, &clock);
    let symbol_info = json!({
        "symbol": "BTCUSDT",
        "status": "TRADING",
        "baseAsset": "BTC",
        "quoteAsset": "USDT"
    });
    run_binance_backfill_with_source(
        &j,
        &mut store,
        &clock,
        p,
        source,
        DataOriginClass::SyntheticFixture,
        &symbol_info,
    )
    .map(|out| serde_json::from_str(&out.output_json).unwrap())
}

/// AUD-P0-DATA-04: an outage at the end of a daily archive only skips to the next day.
#[test]
fn binance_daily_archive_gap_does_not_skip_rest_of_month() {
    let outage_day = ms("2026-12-14T00:00:00Z");
    let source = Binance(
        |start| {
            let day = start - start.rem_euclid(24 * HOUR_MS);
            let hours = if day == outage_day { 22 } else { 24 };
            let bars = (0..hours).map(|h| kline(day + h * HOUR_MS)).collect();
            (BinanceSourceKind::DailyArchive, bars)
        },
        RefCell::default(),
    );
    let p = params(
        "binance",
        "1h",
        "2026-12-14T00:00:00Z",
        "2026-12-16T23:00:00Z",
        1000,
    );
    let out = run_binance(&p, &source).unwrap();
    assert_eq!(out["storage_summary"]["observation_rows_total"], 22 + 48);
    assert_eq!(out["gap_count_total"], 1);
    assert_eq!(out["coverage_status"], "INCOMPLETE");
}

/// AUD-P0-WORKER-17: a fully quarantined middle page must not end the backfill.
#[test]
fn binance_backfill_continues_after_fully_quarantined_page() {
    let t0 = ms("2026-12-14T00:00:00Z");
    let source = Binance(
        |_| {
            let mut bars: Vec<_> = (0..6).map(|h| kline(t0 + h * HOUR_MS)).collect();
            for bad in &mut bars[2..4] {
                bad.high = Decimal::from(1);
            }
            (BinanceSourceKind::RestKlines, bars)
        },
        RefCell::default(),
    );
    let p = params(
        "binance",
        "1h",
        "2026-12-14T00:00:00Z",
        "2026-12-14T05:00:00Z",
        2,
    );
    let out = run_binance(&p, &source).unwrap();
    assert_eq!(*source.1.borrow(), 3);
    assert_eq!(out["storage_summary"]["observation_rows_total"], 4);
    assert_eq!(out["quarantine_total"], 2);
    assert_eq!(out["gap_count_total"], 1);
}

/// AUD-P0-DATA-03 (Binance): an empty answer fails; missing edges are reported.
#[test]
fn binance_empty_answer_fails_and_missing_edges_are_reported() {
    let p = params(
        "binance",
        "1h",
        "2026-12-14T00:00:00Z",
        "2026-12-14T05:00:00Z",
        1000,
    );
    let empty = Binance(
        |_| (BinanceSourceKind::RestKlines, vec![]),
        RefCell::default(),
    );
    let err = run_binance(&p, &empty).unwrap_err();
    assert!(format!("{err:?}").contains("no valid bar"), "{err:?}");

    let t0 = ms("2026-12-14T00:00:00Z");
    let run_hours = |from: i64, to: i64| {
        let source = Binance(
            |_| {
                let bars = (from..=to).map(|h| kline(t0 + h * HOUR_MS)).collect();
                (BinanceSourceKind::RestKlines, bars)
            },
            RefCell::default(),
        );
        let out = run_binance(&p, &source).unwrap();
        (out["gap_count_total"].clone(), out["trailing_gap"].clone())
    };
    assert_eq!(run_hours(0, 5), (json!(0), json!(false)));
    assert_eq!(run_hours(1, 5), (json!(1), json!(false)));
    assert_eq!(run_hours(0, 4), (json!(1), json!(true)));
}
