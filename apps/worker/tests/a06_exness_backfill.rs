//! Offline integration tests for A-06 (`backfill_provider_bars`, migration 0004,
//! Exness normalization/validation, idempotency, crash-resume checkpointing, and
//! canonical digest reproducibility). Uses synthetic JSON fixtures only — zero network
//! calls, zero credentials, zero real Exness data.

use std::sync::atomic::{AtomicUsize, Ordering};

use aiges_data::providers::exness::{
    exness_listing_id, ExnessCandlePage, ExnessCandleSource, ExnessClientError,
    ExnessMarketDataAdapter,
};
use aiges_data::{CapabilityRequirement, MarketDataAdapter};
use aiges_domain::{utc_from_text, Clock, DataOriginClass, FixedClock, JobScope, JobType, NewJob};
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::{
    finish_job_result, run_backfill_with_source, BackfillProviderBarsParams,
};
use serde_json::json;

struct FixtureExnessSource {
    pages: Vec<serde_json::Value>,
    fail_on_call: Option<usize>,
    calls: AtomicUsize,
}

impl FixtureExnessSource {
    fn new(pages: Vec<serde_json::Value>, fail_on_call: Option<usize>) -> Self {
        Self {
            pages,
            fail_on_call,
            calls: AtomicUsize::new(0),
        }
    }
}

impl ExnessCandleSource for FixtureExnessSource {
    fn fetch_candles_page(
        &self,
        instrument: &str,
        timeframe: &str,
        from_iso_z: &str,
        count: u32,
    ) -> Result<ExnessCandlePage, ExnessClientError> {
        let call_idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_on_call == Some(call_idx) {
            return Err(ExnessClientError::Api {
                status: 503,
                endpoint: "getCandleHistory".to_string(),
                message: "simulated crash/transient error on page 2".to_string(),
            });
        }
        // Pick page matching `from_iso_z` by returning candles >= from_iso_z
        let page_json = self
            .pages
            .get(call_idx)
            .cloned()
            .unwrap_or_else(|| json!({ "candles": [] }));
        let raw_bytes = serde_json::to_vec(&page_json).unwrap();
        Ok(ExnessCandlePage {
            path_and_query: format!(
                "/v1/market-data/accounts/0/candles?instrument={instrument}&timeframe={timeframe}&from={from_iso_z}&count={count}&price_type=both"
            ),
            raw_bytes,
            json: page_json,
            requests_made: 1,
            rate_limit_429_count: 0,
        })
    }
}

fn synthetic_two_pages() -> Vec<serde_json::Value> {
    vec![
        json!({
            "candles": [
                {
                    "time": "2026-12-14T00:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04950", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04960", "close": "1.05060"},
                    "volume": 100
                },
                {
                    "time": "2026-12-14T01:00:00Z",
                    "bid": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05150"},
                    "ask": {"open": "1.05062", "high": "1.05212", "low": "1.05012", "close": "1.05162"},
                    "volume": 150
                }
            ]
        }),
        json!({
            "candles": [
                {
                    "time": "2026-12-14T02:00:00Z",
                    "bid": {"open": "1.05150", "high": "1.05300", "low": "1.05100", "close": "1.05250"},
                    "ask": {"open": "1.05165", "high": "1.05315", "low": "1.05115", "close": "1.05265"},
                    "volume": 180
                }
            ]
        }),
        json!({ "candles": [] }),
    ]
}

fn make_backfill_params() -> BackfillProviderBarsParams {
    BackfillProviderBarsParams {
        provider: "exness".to_string(),
        instrument: "EURUSD".to_string(),
        timeframe: "H1".to_string(),
        from: "2026-12-14T00:00:00Z".to_string(),
        to: "2026-12-14T02:00:00Z".to_string(),
        count_per_page: 2,
        calendar_config_path: None,
    }
}

fn submit_and_claim(
    store: &mut SqliteMarketStore,
    key: &str,
    params: &BackfillProviderBarsParams,
    clock: &dyn Clock,
) -> aiges_domain::JobContract {
    let new_job = NewJob {
        job_type: JobType::BackfillProviderBars,
        scope: JobScope {
            market: "forex".to_string(),
            instruments: vec![params.instrument.clone()],
            team: "data".to_string(),
            role: "backfill".to_string(),
            priority: 0,
            priority_reason: "offline A-06 test".to_string(),
            requester: "test".to_string(),
        },
        input_refs: vec!["provider:exness:fixture".to_string()],
        idempotency_key: key.to_string(),
        payload: serde_json::to_value(params).unwrap(),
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

#[test]
fn exness_adapter_capability_satisfies_bid_ask_and_bar_open_requirements() {
    let adapter = ExnessMarketDataAdapter::new();
    let req = CapabilityRequirement {
        observation_kind: aiges_data::AdapterObservationKind::Bar,
        require_bar_open: true,
        require_bid_ask: true,
        require_market_availability: false,
    };
    assert!(adapter.capability().check_requirement(&req).is_ok());

    let req_avail = CapabilityRequirement {
        require_market_availability: true,
        ..req
    };
    assert!(adapter.capability().check_requirement(&req_avail).is_err());
}

fn eur_condition() -> serde_json::Value {
    json!({
        "category": "Majors",
        "base_currency": "EUR",
        "quote_currency": "USD",
        "point_digits": 5
    })
}

#[test]
fn backfill_is_idempotent_and_reproduces_identical_canonical_digest_across_dbs() {
    let params = make_backfill_params();
    let (_, eur_listing_id) = exness_listing_id("EURUSD").unwrap();

    // DB 1: run once, then re-run with a different key on the same DB -> 0 new rows.
    let dir1 = tempfile::tempdir().unwrap();
    let mut store1 = SqliteMarketStore::open_in_memory_with_data_dir(dir1.path()).unwrap();
    let clock1 = FixedClock::new(utc_from_text("2026-12-20T01:00:00Z").unwrap());
    let job1 = submit_and_claim(&mut store1, "backfill-run-1", &params, &clock1);
    let src1 = FixtureExnessSource::new(synthetic_two_pages(), None);
    let res1 = run_backfill_with_source(
        &job1,
        &mut store1,
        &clock1,
        &params,
        &src1,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_condition(),
    )
    .unwrap();
    finish_job_result(&mut store1, &job1, Ok(res1), &clock1).unwrap();

    let sum1 = store1
        .intraday_bars_summary(&eur_listing_id, "EURUSD", "H1")
        .unwrap();
    assert_eq!(sum1.paired_timestamps_total, 3);
    assert_eq!(sum1.observation_rows_total, 6);
    assert_eq!(sum1.bid_bars_total, 3);
    assert_eq!(sum1.ask_bars_total, 3);

    // Re-run on same DB with new key -> UNIQUE constraint ignores duplicates, row count unchanged!
    let job1b = submit_and_claim(&mut store1, "backfill-run-1b", &params, &clock1);
    let src1b = FixtureExnessSource::new(synthetic_two_pages(), None);
    let res1b = run_backfill_with_source(
        &job1b,
        &mut store1,
        &clock1,
        &params,
        &src1b,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_condition(),
    )
    .unwrap();
    let out1b: serde_json::Value = serde_json::from_str(&res1b.output_json).unwrap();
    assert_eq!(out1b["observations_inserted_this_job"], 0);
    assert_eq!(out1b["observations_duplicate_ignored"], 6);
    finish_job_result(&mut store1, &job1b, Ok(res1b), &clock1).unwrap();

    let sum1_after = store1
        .intraday_bars_summary(&eur_listing_id, "EURUSD", "H1")
        .unwrap();
    assert_eq!(sum1_after.observation_rows_total, 6);
    assert_eq!(
        sum1.canonical_digest_sha256,
        sum1_after.canonical_digest_sha256
    );

    // DB 2: fresh DB at a different clock timestamp -> identical canonical digest!
    let dir2 = tempfile::tempdir().unwrap();
    let mut store2 = SqliteMarketStore::open_in_memory_with_data_dir(dir2.path()).unwrap();
    let clock2 = FixedClock::new(utc_from_text("2026-12-21T15:30:00Z").unwrap());
    let job2 = submit_and_claim(&mut store2, "backfill-run-2", &params, &clock2);
    let src2 = FixtureExnessSource::new(synthetic_two_pages(), None);
    let res2 = run_backfill_with_source(
        &job2,
        &mut store2,
        &clock2,
        &params,
        &src2,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_condition(),
    )
    .unwrap();
    finish_job_result(&mut store2, &job2, Ok(res2), &clock2).unwrap();

    assert_eq!(
        store1.intraday_db_canonical_digest().unwrap(),
        store2.intraday_db_canonical_digest().unwrap(),
        "canonical observation digest must be identical across independent runs/DBs"
    );
}

#[test]
fn backfill_crash_resume_continues_from_checkpoint_without_duplicates() {
    let params = make_backfill_params();
    let (_, eur_listing_id) = exness_listing_id("EURUSD").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteMarketStore::open_in_memory_with_data_dir(dir.path()).unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T02:00:00Z").unwrap());

    // Attempt 1: page 0 succeeds (2 bars persisted + checkpoint saved), page 1 fails.
    let job = submit_and_claim(&mut store, "backfill-crash-resume", &params, &clock);
    let src_crash = FixtureExnessSource::new(synthetic_two_pages(), Some(1));
    let err = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src_crash,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_condition(),
    )
    .expect_err("simulated page 2 failure must abort attempt 1");
    assert!(format!("{err:?}").contains("simulated crash"));

    let cp = store
        .load_backfill_checkpoint(&job.job_id)
        .unwrap()
        .expect("checkpoint must exist after page 1");
    assert_eq!(cp.pages_fetched, 1);
    assert_eq!(
        cp.next_cursor_utc,
        utc_from_text("2026-12-14T02:00:00Z").unwrap()
    );
    let mid = store
        .intraday_bars_summary(&eur_listing_id, "EURUSD", "H1")
        .unwrap();
    assert_eq!(mid.paired_timestamps_total, 2);

    // Attempt 2 (resume on same job_id): source only provides remaining page 2.
    let remaining_pages = vec![synthetic_two_pages()[1].clone(), json!({ "candles": [] })];
    let src_resume = FixtureExnessSource::new(remaining_pages, None);
    let res = run_backfill_with_source(
        &job,
        &mut store,
        &clock,
        &params,
        &src_resume,
        DataOriginClass::SyntheticFixture,
        "***0001",
        &eur_condition(),
    )
    .unwrap();
    let out: serde_json::Value = serde_json::from_str(&res.output_json).unwrap();
    assert_eq!(out["resumed_from_checkpoint"], true);
    assert_eq!(out["observations_duplicate_ignored"], 0);

    let final_sum = store
        .intraday_bars_summary(&eur_listing_id, "EURUSD", "H1")
        .unwrap();
    assert_eq!(final_sum.paired_timestamps_total, 3);
    assert_eq!(final_sum.observation_rows_total, 6);
}
