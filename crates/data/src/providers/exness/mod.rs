//! Exness Trader API read-only market data provider (A-06, TO-06 interim, ADR-030, ADR-033).
//!
//! Strictly GET-only: discovery, account (demo guard), limits, instruments, conditions, candles.
//! No order placement, modification, or cancellation endpoints exist in this module.

pub mod adapter;
pub mod client;
pub mod credentials;
pub mod rate_limiter;
pub mod signing;

pub use adapter::{
    exness_capability_declaration, exness_category_from_provider, exness_forex_registration,
    exness_registration_for_category, has_unexplained_missing_bars,
    normalize_and_validate_exness_page, parse_decimal_from_json_text, ExnessBarConditions,
    ExnessInstrumentCategory, ExnessMarketDataAdapter, ExnessPageNormalization,
    ProviderWeeklySessions, EXNESS_ADAPTER_ID, EXNESS_PIPELINE_VERSION, EXNESS_PROVIDER_ID,
    EXNESS_SCHEMA_VERSION, EXNESS_SOURCE_PRODUCT_CRYPTO_H1, EXNESS_SOURCE_PRODUCT_H1,
    EXNESS_SOURCE_PRODUCT_STOCK_H1, EXNESS_VENUE_ID,
};
pub use client::{
    account_summary_from_json, enforce_demo_flag, AccountSummary, ExnessBlockingClient,
    ExnessCandlePage, ExnessCandleSource, ExnessClientError, RetryStats,
};
pub use credentials::{CredentialError, ExnessCredentials};
pub use rate_limiter::{BlockingRateLimiter, DEFAULT_HEADROOM, MAX_CONSECUTIVE_429};
pub use signing::{build_get_signed_headers, SignedHeaders, EMPTY_BODY_HASH};
