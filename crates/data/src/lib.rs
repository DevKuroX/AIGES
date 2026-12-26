pub mod adapter;
pub mod bei_dbf;
pub mod bei_e0x3_xml;
pub mod bei_eod_txt;
pub mod bei_identity;
pub mod bei_itch;
pub mod derived_bars;
pub mod pipeline;
pub mod providers;
pub mod recorder;
pub mod synthetic;
pub mod validator;

pub use adapter::{
    fetch_historical_checked, AdapterObservationKind, BarFieldCapability, BeiMarketDataAdapter,
    CapabilityDeclaration, CapabilityRequirement, CapabilitySupport, HistoricalRequest,
    MarketDataAdapter, BEI_ADAPTER_ID, BEI_PROVIDER, BEI_VENUE,
};
pub use pipeline::{ingest_bei_directory, IngestionBatch, PIPELINE_VERSION};
pub use synthetic::{
    synthetic_decision_date, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED,
    SYNTHETIC_ADAPTER_ID, SYNTHETIC_DECISION_DATE_TEXT, SYNTHETIC_PIPELINE_VERSION,
    SYNTHETIC_PROVIDER, SYNTHETIC_SCHEMA_VERSION, SYNTHETIC_SOURCE_PRODUCT,
    SYNTHETIC_TICKER_INVALID, SYNTHETIC_TICKER_NON_FRESH, SYNTHETIC_TICKER_STOP_LOSS,
    SYNTHETIC_TICKER_TAKE_PROFIT, SYNTHETIC_TICKER_UNFILLED, SYNTHETIC_TICKER_ZERO_TRADE,
    SYNTHETIC_VENUE,
};
