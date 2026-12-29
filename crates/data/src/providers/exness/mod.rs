//! Exness Trader API provider module (A-06, TO-06 interim, ADR-030, ADR-033, P21-01).
//!
//! Read client is strictly GET-only: discovery, account (demo guard), limits, instruments,
//! conditions, candles, trading snapshot, operation status. This crate exports **no** mutation
//! transport and **no** mutation signing; the signed mutation transport is private inside
//! `aiges-execution` (`P21-01-A1`).
//!
//! ```compile_fail
//! use aiges_data::providers::exness::ExnessMutationClient;
//! ```
//!
//! ```compile_fail
//! use aiges_data::providers::exness::build_mutation_signed_headers;
//! ```
//!
//! ```compile_fail
//! let _ = aiges_data::providers::exness::ExnessMutationClient::new;
//! ```

pub mod adapter;
pub mod client;
pub mod credentials;
pub mod rate_limiter;
pub mod signing;

pub use adapter::{
    exness_capability_declaration, exness_category_from_provider, exness_listing_id,
    exness_registration_from_condition, explain_missing_bars_with_schedule,
    has_unexplained_missing_bars, has_unexplained_missing_bars_with_schedule,
    is_iso_4217_active_currency, normalize_and_validate_exness_page, parse_decimal_from_json_text,
    ExnessBarConditions, ExnessGapSchedule, ExnessInstrumentCategory, ExnessMarketDataAdapter,
    ExnessPageNormalization, HistoricalGapCalendar, ProviderWeeklySessions, EXNESS_ADAPTER_ID,
    EXNESS_LEGACY_PIPELINE_VERSIONS, EXNESS_PIPELINE_VERSION, EXNESS_PROVIDER_ID,
    EXNESS_SCHEMA_VERSION, EXNESS_SOURCE_PRODUCT_CRYPTO_H1, EXNESS_SOURCE_PRODUCT_H1,
    EXNESS_SOURCE_PRODUCT_STOCK_H1, EXNESS_VENUE_ID, ISO_4217_ACTIVE_CURRENCIES,
};
pub use client::{
    account_summary_from_json, enforce_demo_flag, AccountSummary, ExnessBlockingClient,
    ExnessCandlePage, ExnessCandleSource, ExnessClientError, RetryStats,
};
pub use credentials::{CredentialError, ExnessCredentials};
pub use rate_limiter::{BlockingRateLimiter, DEFAULT_HEADROOM, MAX_CONSECUTIVE_429};
pub use signing::{build_get_signed_headers, SignedHeaders, EMPTY_BODY_HASH};
