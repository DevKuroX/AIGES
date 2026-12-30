//! Worker pipeline helpers, job runner, and engine daemon shared by the CLI and tests.

use aiges_data::{
    fetch_historical_checked, CapabilityRequirement, HistoricalRequest, IngestionBatch,
    MarketDataAdapter,
};
use aiges_domain::DomainResult;

pub mod account_safety;
pub mod api;
pub mod clock;
pub mod daemon;
pub mod exness_credentials;
pub mod exness_ws;
pub mod instance_lock;
pub mod manual_ticket;
pub mod orders;
pub mod recorder_runner;
pub mod runner;
pub mod service;
#[cfg(windows)]
pub mod service_windows;

/// Adapter boundary for the worker's research/SAKSI data path (ARCHITECTURE Bab 7.7).
///
/// Before any adapter data is accepted for research/SAKSI consumption, the adapter's
/// capability declaration must satisfy [`CapabilityRequirement::bar`]:
/// - `observation_kind == Bar` is required;
/// - `require_bar_open`, `require_bid_ask`, and `require_market_availability` stay
///   `false`: BEI `open`/`bid`/`ask` are only `Partial` and the legacy path has
///   documented fallbacks, while Market Availability belongs to Market Clock (T0-14).
///
/// An adapter that cannot declare Bar observations fails closed with an error
/// instead of feeding research/SAKSI silently.
pub fn fetch_for_research_saksi(
    adapter: &dyn MarketDataAdapter,
    request: &HistoricalRequest,
) -> DomainResult<IngestionBatch> {
    fetch_historical_checked(adapter, request, &CapabilityRequirement::bar())
}
