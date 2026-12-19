//! Market data adapter contract and capability declaration (ARCHITECTURE Bab 7.7,
//! Bab 12.1, ADR-033).
//!
//! A `MarketDataAdapter` is the only boundary that knows a provider's raw formats.
//! It produces immutable raw artifacts plus normalized universal observations and
//! declares its capabilities explicitly so consumers can reject unsupported claims
//! instead of silently assuming data that the provider does not supply.

use std::path::Path;

use aiges_domain::{
    BarPriceBasis, DataOriginClass, DomainError, DomainResult, MarketClass, PriceSemantic,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::pipeline::IngestionBatch;

pub const BEI_ADAPTER_ID: &str = "bei-market-data-adapter-v0.1.0";
pub const BEI_PROVIDER: &str = "BEI_IDX_DATA_SERVICES";
pub const BEI_VENUE: &str = "IDX";

/// How completely an adapter supports an identity field, bar field, or capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilitySupport {
    /// Present on every supported source product.
    Full,
    /// Present only on some source products or under documented conditions.
    Partial,
    /// Not supplied by the adapter; consumers must not assume it.
    Unsupported,
}

/// Universal observation kinds a `MarketDataAdapter` can emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterObservationKind {
    Bar,
    InstrumentEvent,
}

/// Bar fields the adapter can populate. Missing fields stay `None`/`Missing` on output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarFieldCapability {
    pub prev_close: CapabilitySupport,
    pub open: CapabilitySupport,
    pub high: CapabilitySupport,
    pub low: CapabilitySupport,
    pub close: CapabilitySupport,
    pub volume: CapabilitySupport,
    pub turnover: CapabilitySupport,
    pub trade_count: CapabilitySupport,
    pub bid: CapabilitySupport,
    pub offer: CapabilitySupport,
    pub isin: CapabilitySupport,
}

/// Timestamp fields the adapter actually supplies (never guessed from a date).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimestampCapability {
    pub supported_fields: Vec<String>,
    pub exchange_timestamp_available: bool,
    pub source_published_at_available: bool,
    pub available_at_available: bool,
    pub notes: Vec<String>,
}

/// Calendar/availability coverage. Computing `Availability` itself belongs to Market
/// Clock (T0-14); an adapter only reports what the source states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailabilityCapability {
    pub computes_market_availability: bool,
    pub carries_availability_notes: bool,
    pub trading_state_events_supported: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoricalDepthCapability {
    pub sample_only: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseStorageCapability {
    pub license_status: String,
    pub storage_scope: String,
    pub redistribution: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitCapability {
    pub network_access: bool,
    pub requests_per_minute: Option<u32>,
    pub notes: Vec<String>,
}

/// Explicit adapter capability declaration (ARCHITECTURE Bab 7.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityDeclaration {
    pub adapter_id: String,
    pub provider: String,
    pub venue: String,
    pub market_classes: Vec<MarketClass>,
    pub supported_source_products: Vec<String>,
    pub identity_fields: Vec<String>,
    pub observation_kinds: Vec<AdapterObservationKind>,
    /// Non-price event records still emitted in legacy domain structs.
    pub legacy_event_outputs: Vec<String>,
    pub price_semantics: Vec<PriceSemantic>,
    pub bar_price_bases: Vec<BarPriceBasis>,
    pub bar_fields: BarFieldCapability,
    pub units: Vec<String>,
    pub timestamps: TimestampCapability,
    pub availability: AvailabilityCapability,
    pub historical_depth: HistoricalDepthCapability,
    pub license_storage: LicenseStorageCapability,
    pub rate_limit: RateLimitCapability,
    pub known_limitations: Vec<String>,
}

impl CapabilityDeclaration {
    pub fn supports_observation_kind(&self, kind: AdapterObservationKind) -> bool {
        self.observation_kinds.contains(&kind)
    }

    /// Rejects a consumer claim that depends on a capability this adapter does not
    /// fully provide (ARCHITECTURE Bab 7.7: unsupported claims fail closed).
    pub fn check_requirement(&self, requirement: &CapabilityRequirement) -> DomainResult<()> {
        if !self.supports_observation_kind(requirement.observation_kind) {
            return Err(DomainError::ValidationError(format!(
                "adapter {} does not support observation kind {:?}",
                self.adapter_id, requirement.observation_kind
            )));
        }
        if requirement.require_bar_open && self.bar_fields.open != CapabilitySupport::Full {
            return Err(DomainError::ValidationError(format!(
                "adapter {} does not guarantee open price on every source product",
                self.adapter_id
            )));
        }
        if requirement.require_bid_ask
            && (self.bar_fields.bid != CapabilitySupport::Full
                || self.bar_fields.offer != CapabilitySupport::Full)
        {
            return Err(DomainError::ValidationError(format!(
                "adapter {} does not guarantee bid/ask quotes on every source product",
                self.adapter_id
            )));
        }
        if requirement.require_market_availability
            && !self.availability.computes_market_availability
        {
            return Err(DomainError::ValidationError(format!(
                "adapter {} does not compute market availability (Market Clock responsibility)",
                self.adapter_id
            )));
        }
        Ok(())
    }
}

/// A consumer's required capabilities. Unsupported claims are rejected by
/// [`CapabilityDeclaration::check_requirement`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRequirement {
    pub observation_kind: AdapterObservationKind,
    pub require_bar_open: bool,
    pub require_bid_ask: bool,
    pub require_market_availability: bool,
}

impl CapabilityRequirement {
    pub fn bar() -> Self {
        Self {
            observation_kind: AdapterObservationKind::Bar,
            require_bar_open: false,
            require_bid_ask: false,
            require_market_availability: false,
        }
    }
}

/// Request for historical ingestion. `source` is an adapter-defined locator;
/// for the BEI sample adapter it is a local directory path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoricalRequest {
    pub source: String,
    pub origin_class: DataOriginClass,
    pub received_at: DateTime<Utc>,
}

impl HistoricalRequest {
    pub fn local_directory(
        dir: &Path,
        origin_class: DataOriginClass,
        received_at: DateTime<Utc>,
    ) -> Self {
        Self {
            source: dir.to_string_lossy().into_owned(),
            origin_class,
            received_at,
        }
    }
}

/// Contract for market data adapters (ARCHITECTURE Bab 12.1, ADR-033).
///
/// Implementations own provider-specific parsing and normalization, return raw
/// artifacts plus normalized observations in [`IngestionBatch`], and declare
/// their capabilities up front. Streaming is added with the first streaming
/// adapter; this contract currently covers historical ingestion.
pub trait MarketDataAdapter {
    fn adapter_id(&self) -> &str;
    fn capability(&self) -> &CapabilityDeclaration;
    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch>;
}

/// Consumer-side gate (ARCHITECTURE Bab 7.7): validates the adapter's declared
/// capabilities against `requirement` **before** any data is fetched or consumed.
/// Fails closed with an error when the adapter cannot back the consumer's claim.
pub fn fetch_historical_checked(
    adapter: &dyn MarketDataAdapter,
    request: &HistoricalRequest,
    requirement: &CapabilityRequirement,
) -> DomainResult<IngestionBatch> {
    adapter.capability().check_requirement(requirement)?;
    adapter.fetch_historical(request)
}

/// First production adapter: BEI/IDX official sample files (EoD TXT/ZIP, SO DBF,
/// E0X3 XML, ITCH Basic JSON). Parsing itself stays in the existing BEI modules;
/// this type is the provider boundary and capability declaration.
#[derive(Debug, Clone)]
pub struct BeiMarketDataAdapter {
    capability: CapabilityDeclaration,
}

impl Default for BeiMarketDataAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl BeiMarketDataAdapter {
    pub fn new() -> Self {
        Self {
            capability: bei_capability_declaration(),
        }
    }
}

impl MarketDataAdapter for BeiMarketDataAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        crate::pipeline::run_bei_ingestion(
            Path::new(&request.source),
            request.origin_class,
            request.received_at,
        )
    }
}

fn bei_capability_declaration() -> CapabilityDeclaration {
    CapabilityDeclaration {
        adapter_id: BEI_ADAPTER_ID.to_string(),
        provider: BEI_PROVIDER.to_string(),
        venue: BEI_VENUE.to_string(),
        market_classes: vec![MarketClass::Equity, MarketClass::Index],
        supported_source_products: vec![
            "idx_equity_eod_professional".to_string(),
            "idx_equity_eod_basic".to_string(),
            "idx_equity_eod_full".to_string(),
            "idx_equity_eod_indices".to_string(),
            "idx_equity_eod_indices_weight".to_string(),
            "idx_equity_eod_recapitulation".to_string(),
            "idx_data_reference_e0x3".to_string(),
            "idx_itch_basic".to_string(),
        ],
        identity_fields: vec![
            "listing_id".to_string(),
            "canonical_instrument_id".to_string(),
            "symbol".to_string(),
            "venue_segment".to_string(),
            "isin_partial_via_itch_type_r".to_string(),
        ],
        observation_kinds: vec![AdapterObservationKind::Bar],
        legacy_event_outputs: vec![
            "corporate_action_event".to_string(),
            "trading_state_event".to_string(),
        ],
        price_semantics: vec![PriceSemantic::Last],
        bar_price_bases: vec![BarPriceBasis::Last],
        bar_fields: BarFieldCapability {
            prev_close: CapabilitySupport::Full,
            open: CapabilitySupport::Partial,
            high: CapabilitySupport::Partial,
            low: CapabilitySupport::Partial,
            close: CapabilitySupport::Full,
            volume: CapabilitySupport::Full,
            turnover: CapabilitySupport::Full,
            trade_count: CapabilitySupport::Full,
            bid: CapabilitySupport::Partial,
            offer: CapabilitySupport::Partial,
            isin: CapabilitySupport::Partial,
        },
        units: vec!["IDR".to_string()],
        timestamps: TimestampCapability {
            supported_fields: vec!["trade_date".to_string(), "received_at".to_string()],
            exchange_timestamp_available: false,
            source_published_at_available: false,
            available_at_available: false,
            notes: vec![
                "EoD source rows carry a trading date only; no exchange timestamp, publication time, or availability instant is stated and none is derived from the date.".to_string(),
            ],
        },
        availability: AvailabilityCapability {
            computes_market_availability: false,
            carries_availability_notes: true,
            trading_state_events_supported: true,
            notes: vec![
                "Market/venue Availability is computed by Market Clock (T0-14); this adapter leaves availability None unless the source states a state or note.".to_string(),
                "ITCH Type H records intraday trading-state transitions only and does not enumerate instruments suspended before session open.".to_string(),
            ],
        },
        historical_depth: HistoricalDepthCapability {
            sample_only: true,
            notes: vec![
                "Official BEI samples cover 26 trading days (2021-01-04..2021-02-08) for EoD Basic/Professional, single-day 2020 snapshots for EoD Full, and one mock ITCH session (2021-03-06); this is schema/capability evidence, not historical backfill depth.".to_string(),
            ],
        },
        license_storage: LicenseStorageCapability {
            license_status: "external_confirmation_required".to_string(),
            storage_scope: "local_sqlite_raw_artifacts_plus_normalized_records".to_string(),
            redistribution: "not_established".to_string(),
            notes: vec![
                "Delisted historical retention, backfill pricing, and individual/non-corporate licensing remain EXTERNAL CONFIRMATION REQUIRED.".to_string(),
            ],
        },
        rate_limit: RateLimitCapability {
            network_access: false,
            requests_per_minute: None,
            notes: vec![
                "Adapter reads local official sample files; no network request path or provider rate limit is implemented yet.".to_string(),
            ],
        },
        known_limitations: vec![
            "Samples verify BEI schema/capability (1-26 trading days), NOT historical backfill depth.".to_string(),
            "EoD Basic and EoD Professional do NOT contain Open price; Open is sourced only from EoD Full SO*.DBF.".to_string(),
            "EoD Basic does not contain High/Low or bid/offer; bid/offer are available only on EoD Professional/Full rows.".to_string(),
            "Corporate actions are absent from all EoD price products and exist only in Data Reference (E0X3) without ISIN.".to_string(),
            "ITCH Type H captures intraday state changes only; pre-session suspensions (e.g., COWL) emit no Type H record.".to_string(),
            "Universal InstrumentEvent observations are not mapped yet; corporate actions and trading states remain legacy domain outputs.".to_string(),
            "Currency unit is not carried per EoD row; Observation.unit stays Missing until resolved from the listing registry.".to_string(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;

    #[test]
    fn bei_adapter_declares_capabilities_and_rejects_unsupported_claims() {
        let adapter = BeiMarketDataAdapter::new();
        let capability = adapter.capability();

        assert_eq!(adapter.adapter_id(), BEI_ADAPTER_ID);
        assert_eq!(capability.provider, BEI_PROVIDER);
        assert_eq!(capability.venue, BEI_VENUE);
        assert!(capability.market_classes.contains(&MarketClass::Equity));
        assert!(capability
            .observation_kinds
            .contains(&AdapterObservationKind::Bar));
        assert_eq!(capability.price_semantics, vec![PriceSemantic::Last]);
        assert_eq!(capability.bar_price_bases, vec![BarPriceBasis::Last]);
        assert_eq!(capability.bar_fields.close, CapabilitySupport::Full);
        assert_eq!(capability.bar_fields.open, CapabilitySupport::Partial);
        assert_eq!(capability.bar_fields.bid, CapabilitySupport::Partial);
        assert_eq!(capability.bar_fields.isin, CapabilitySupport::Partial);
        assert_eq!(capability.units, vec!["IDR".to_string()]);
        assert!(!capability.timestamps.exchange_timestamp_available);
        assert!(!capability.timestamps.available_at_available);
        assert!(!capability.availability.computes_market_availability);
        assert!(capability.availability.trading_state_events_supported);
        assert!(capability.historical_depth.sample_only);
        assert_eq!(
            capability.license_storage.license_status,
            "external_confirmation_required"
        );
        assert!(!capability.rate_limit.network_access);
        assert!(capability.rate_limit.requests_per_minute.is_none());
        assert!(!capability.known_limitations.is_empty());
        assert!(capability
            .legacy_event_outputs
            .contains(&"corporate_action_event".to_string()));

        // Trait object usability.
        let dyn_adapter: &dyn MarketDataAdapter = &adapter;
        assert_eq!(dyn_adapter.adapter_id(), BEI_ADAPTER_ID);

        // Supported minimal claim passes; unsupported claims fail closed.
        assert!(capability
            .check_requirement(&CapabilityRequirement::bar())
            .is_ok());

        let mut require_open = CapabilityRequirement::bar();
        require_open.require_bar_open = true;
        let err = capability
            .check_requirement(&require_open)
            .expect_err("partial open support must not satisfy full-open requirement");
        assert!(err.to_string().contains("open price"));

        let mut require_bid_ask = CapabilityRequirement::bar();
        require_bid_ask.require_bid_ask = true;
        assert!(capability.check_requirement(&require_bid_ask).is_err());

        let mut require_availability = CapabilityRequirement::bar();
        require_availability.require_market_availability = true;
        let err = capability
            .check_requirement(&require_availability)
            .expect_err("adapter must not claim Market Clock availability");
        assert!(err.to_string().contains("availability"));

        let mut require_event = CapabilityRequirement::bar();
        require_event.observation_kind = AdapterObservationKind::InstrumentEvent;
        assert!(capability.check_requirement(&require_event).is_err());
    }

    #[test]
    fn bei_adapter_fetch_historical_delegates_to_ingestion_boundary() {
        let adapter = BeiMarketDataAdapter::new();
        let dir =
            std::env::temp_dir().join(format!("aiges-bei-adapter-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let request = HistoricalRequest::local_directory(
            &dir,
            DataOriginClass::OfficialSchemaSample,
            utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        );
        let batch = adapter.fetch_historical(&request).unwrap();
        assert!(batch.artifacts.is_empty());
        assert!(batch.daily_bars.is_empty());
        assert!(batch.observations.is_empty());
        let _ = std::fs::remove_dir_all(&dir);

        let missing = HistoricalRequest::local_directory(
            Path::new("definitely-missing-aiges-bei-dir"),
            DataOriginClass::OfficialSchemaSample,
            utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        );
        assert!(adapter.fetch_historical(&missing).is_err());
    }
}
