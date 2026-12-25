//! Binance Spot public data provider (A-07, P0A-03, K-8/K-9).
//!
//! Strictly public read-only GET endpoints: no API keys, no private/account/order endpoints.
//! Binance Spot is the research/historical crypto source; execution venue is Exness crypto CFD.

pub mod adapter;
pub mod client;
pub mod limiter;
pub mod parser;

pub use adapter::{
    binance_capability_declaration, binance_interval_for_timeframe, binance_interval_to_timeframe,
    binance_spot_listing_id, binance_spot_registration, extract_binance_symbol_info,
    normalize_and_validate_binance_page, BinanceMarketDataAdapter, BinancePageNormalization,
    BINANCE_ADAPTER_ID, BINANCE_LEGACY_PIPELINE_VERSIONS, BINANCE_LICENSE_LABEL,
    BINANCE_PIPELINE_VERSION, BINANCE_PROVIDER_ID, BINANCE_SCHEMA_VERSION, BINANCE_SOURCE_PRODUCT,
    BINANCE_VENUE_ID,
};
pub use client::{
    BinanceBlockingClient, BinanceClientError, BinanceKlinePage, BinanceKlineSource,
    BinanceRetryStats, BinanceSourceKind, BINANCE_ARCHIVE_BASE, BINANCE_REST_BASE,
};
pub use limiter::{BlockingWeightRateLimiter, DEFAULT_HEADROOM};
pub use parser::{
    archive_timestamp_unit_for_date, is_kline_closed, is_kline_ohlc_valid,
    normalize_timestamp_to_ms, parse_archive_kline_csv_line, parse_rest_kline_array, KlineBar,
    TimestampUnit, ARCHIVE_MICROSECOND_SWITCH_DATE,
};
