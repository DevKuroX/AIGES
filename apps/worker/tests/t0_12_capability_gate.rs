//! T0-12 consumer gate: the worker's research/SAKSI path must fail closed when an
//! adapter does not declare Bar observations (ARCHITECTURE Bab 7.7).

use std::sync::atomic::{AtomicUsize, Ordering};

use aiges_data::{
    AdapterObservationKind, BeiMarketDataAdapter, CapabilityDeclaration, HistoricalRequest,
    IngestionBatch, MarketDataAdapter,
};
use aiges_domain::{utc_from_text, DataOriginClass, DomainResult};
use aiges_worker::fetch_for_research_saksi;

/// Test double: declares only `InstrumentEvent`, never `Bar`. If its capability
/// gate were skipped, `fetch_historical` would happily return an Ok batch.
struct FakeNoBarAdapter {
    capability: CapabilityDeclaration,
    fetch_calls: AtomicUsize,
}

impl FakeNoBarAdapter {
    fn new() -> Self {
        let mut capability = BeiMarketDataAdapter::new().capability().clone();
        capability.adapter_id = "fake-no-bar-adapter".to_string();
        capability.observation_kinds = vec![AdapterObservationKind::InstrumentEvent];
        Self {
            capability,
            fetch_calls: AtomicUsize::new(0),
        }
    }
}

impl MarketDataAdapter for FakeNoBarAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        self.fetch_calls.fetch_add(1, Ordering::SeqCst);
        BeiMarketDataAdapter::new().fetch_historical(request)
    }
}

#[test]
fn consumer_path_rejects_adapter_without_bar_observation_kind() {
    let dir = tempfile::tempdir().unwrap();
    let request = HistoricalRequest::local_directory(
        dir.path(),
        DataOriginClass::OfficialSchemaSample,
        utc_from_text("2026-12-15T10:00:00Z").unwrap(),
    );
    let adapter = FakeNoBarAdapter::new();

    let err = fetch_for_research_saksi(&adapter, &request)
        .expect_err("adapter without Bar observation kind must be rejected fail-closed");
    assert!(
        err.to_string()
            .contains("does not support observation kind Bar"),
        "unexpected error: {err}"
    );
    assert_eq!(
        adapter.fetch_calls.load(Ordering::SeqCst),
        0,
        "capability check must run before any data is fetched"
    );
}

#[test]
fn consumer_path_accepts_bei_adapter_under_bar_requirement() {
    let dir = tempfile::tempdir().unwrap();
    let request = HistoricalRequest::local_directory(
        dir.path(),
        DataOriginClass::OfficialSchemaSample,
        utc_from_text("2026-12-15T10:00:00Z").unwrap(),
    );
    let adapter = BeiMarketDataAdapter::new();
    let batch = fetch_for_research_saksi(&adapter, &request)
        .expect("BEI adapter satisfies CapabilityRequirement::bar()");
    assert!(batch.artifacts.is_empty());
    assert!(batch.daily_bars.is_empty());
    assert!(batch.observations.is_empty());
}
