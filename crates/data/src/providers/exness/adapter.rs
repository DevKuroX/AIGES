//! `ExnessMarketDataAdapter` and forex H1 bid/ask normalization + validation (A-06).
//!
//! - Implements [`MarketDataAdapter`] with explicit [`CapabilityDeclaration`].
//! - Parses every price and volume directly into [`Decimal`] from JSON text (never `f64`).
//! - Emits two [`BarObservation`] rows per valid H1 candle (`BarPriceBasis::Bid` and
//!   `BarPriceBasis::Ask`), preserving Sunday session bars as-is.
//! - Quarantines `ask < bid`, `<= 0` prices, invalid OHLC, duplicate timestamps, and
//!   non-monotonic timestamps fail-closed.
//! - Labels weekend/holiday gaps without fabricating bars; marks bars immediately
//!   following a weekday gap with `DataQuality::Gap`.

use std::collections::HashSet;
use std::str::FromStr;

use aiges_domain::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    DomainError, DomainResult, InstrumentRegistration, IntegrityReport, Listing, ListingId,
    MarketClass, Observation, ObservationKind, ObservationValue, PriceSemantic, ProvenanceRecord,
    QuarantineReason, QuarantineRecord, QuarantineSeverity, RawArtifact, Symbol, TimestampSet,
    VenueId, VenueSegment, VolumeKind,
};
use chrono::{DateTime, Datelike, Duration, Timelike, Utc, Weekday};
use sha2::{Digest, Sha256};

use crate::adapter::{
    AdapterObservationKind, AvailabilityCapability, BarFieldCapability, CapabilityDeclaration,
    CapabilitySupport, HistoricalDepthCapability, HistoricalRequest, LicenseStorageCapability,
    MarketDataAdapter, RateLimitCapability, TimestampCapability,
};
use crate::pipeline::IngestionBatch;

pub const EXNESS_ADAPTER_ID: &str = "exness-forex-h1-adapter-v0.1.0";
pub const EXNESS_PROVIDER_ID: &str = "exness";
pub const EXNESS_VENUE_ID: &str = "EXNESS_OTC";
pub const EXNESS_SOURCE_PRODUCT_H1: &str = "exness_forex_h1_bid_ask";
pub const EXNESS_SOURCE_PRODUCT_CRYPTO_H1: &str = "exness_crypto_cfd_h1_bid_ask";
pub const EXNESS_SOURCE_PRODUCT_STOCK_H1: &str = "exness_stock_cfd_h1_bid_ask";
pub const EXNESS_SCHEMA_VERSION: &str = "exness-trader-api-v1-candles-both";
pub const EXNESS_PIPELINE_VERSION: &str = "aiges-exness-p0a-v0.1.0";

/// Parses a JSON string or number directly into [`Decimal`] from its exact decimal text
/// representation, never converting through `f64`.
pub fn parse_decimal_from_json_text(val: &serde_json::Value) -> Option<Decimal> {
    match val {
        serde_json::Value::String(s) => Decimal::from_str(s.trim()).ok(),
        serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).ok(),
        _ => None,
    }
}

/// Provider instrument category for Exness registration (A-07 P0A-03, P0A-05 prep).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExnessInstrumentCategory {
    Forex,
    Crypto,
    Stock,
}

/// Non-fiat asset codes that must never be registered as forex pairs (covers AUD-2212-1:
/// `BTCUSD`/`ETHUSD` previously slipped through the 6-letter check as `MarketClass::Forex`).
const NON_FIAT_CODES: &[&str] = &[
    "BTC", "ETH", "XRP", "SOL", "ADA", "DOGE", "LTC", "BCH", "DOT", "AVAX", "LINK", "MATIC",
    "SHIB", "TRX", "XLM", "ATOM", "UNI", "AAVE", "FIL", "NEAR", "APT", "ARB", "OP", "SUI", "PEPE",
    "WIF", "BNB", "TON", "ETC", "XMR", "ALGO", "ICP", "INJ", "SEI", "TIA", "ORDI", "EOS", "NEO",
    "DASH", "ZEC", "USDT", "USDC",
];

/// Maps the provider `category` field from `getInstrumentCondition` to a supported
/// instrument category. Unknown/unsupported categories return `None` (fail-closed).
/// Observed Exness categories (P0A-04 probe): Majors, Minors, Exotic, Crypto, Stocks,
/// plus unsupported Metals, Indices, Energies, Heartbeat, Other.
pub fn exness_category_from_provider(raw: Option<&str>) -> Option<ExnessInstrumentCategory> {
    let c = raw?.trim().to_ascii_lowercase();
    if c.is_empty() {
        return None;
    }
    if c.contains("crypto") {
        return Some(ExnessInstrumentCategory::Crypto);
    }
    if c.contains("stock") || c.contains("share") || c == "equity" || c == "equities" {
        return Some(ExnessInstrumentCategory::Stock);
    }
    if c.contains("major")
        || c.contains("minor")
        || c.contains("exotic")
        || c.contains("forex")
        || c.contains("cross")
    {
        return Some(ExnessInstrumentCategory::Forex);
    }
    None
}

fn exness_registration_inner(
    symbol: &str,
    category: ExnessInstrumentCategory,
) -> DomainResult<InstrumentRegistration> {
    let norm = symbol.trim().to_ascii_uppercase();
    if norm.is_empty() || norm.len() > 20 || !norm.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(DomainError::ValidationError(format!(
            "invalid Exness symbol '{symbol}': expected ASCII alphanumeric (1..=20 chars)"
        )));
    }
    let (market_class, source_product, quote, underlying, label): (
        MarketClass,
        &str,
        String,
        Option<String>,
        &str,
    ) = match category {
        ExnessInstrumentCategory::Forex => {
            if norm.len() != 6 || !norm.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err(DomainError::ValidationError(format!(
                    "invalid forex pair '{symbol}': expected 6 ASCII letters (e.g. EURUSD)"
                )));
            }
            let base = &norm[0..3];
            let quote = &norm[3..6];
            if NON_FIAT_CODES.contains(&base) || NON_FIAT_CODES.contains(&quote) {
                return Err(DomainError::ValidationError(format!(
                    "'{symbol}' is not a forex pair (non-fiat asset code); use category-aware registration"
                )));
            }
            (
                MarketClass::Forex,
                EXNESS_SOURCE_PRODUCT_H1,
                quote.to_string(),
                Some(format!("{base}/{quote}")),
                "Exness Demo OTC",
            )
        }
        ExnessInstrumentCategory::Crypto => {
            let quote = if norm.len() >= 6 && norm.bytes().all(|b| b.is_ascii_alphabetic()) {
                norm[norm.len() - 3..].to_string()
            } else {
                "USD".to_string()
            };
            let underlying = if norm.len() >= 6 && norm.bytes().all(|b| b.is_ascii_alphabetic()) {
                Some(format!(
                    "{}/{}",
                    &norm[..norm.len() - 3],
                    &norm[norm.len() - 3..]
                ))
            } else {
                None
            };
            (
                MarketClass::Crypto,
                EXNESS_SOURCE_PRODUCT_CRYPTO_H1,
                quote,
                underlying,
                "Exness Crypto CFD (Demo)",
            )
        }
        ExnessInstrumentCategory::Stock => (
            MarketClass::Equity,
            EXNESS_SOURCE_PRODUCT_STOCK_H1,
            "USD".to_string(),
            None,
            "Exness Stock CFD (Demo)",
        ),
    };
    let canonical_id = CanonicalInstrumentId::new(&norm)?;
    let venue_id = VenueId::new(EXNESS_VENUE_ID)?;
    let provider_id = aiges_domain::ProviderId::new(EXNESS_PROVIDER_ID)?;
    let listing_symbol = Symbol::new(&norm)?;
    let segment = VenueSegment::new("SPOT")?;
    let listing_id = ListingId::new(&format!(
        "{}:{}:{}:{}",
        EXNESS_PROVIDER_ID, EXNESS_VENUE_ID, norm, "SPOT"
    ))?;
    let quote_ccy = CurrencyCode::new(&quote)?;
    Ok(InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: canonical_id.clone(),
            market_class,
            underlying: underlying
                .as_deref()
                .map(CanonicalInstrumentId::new)
                .transpose()?,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id,
            canonical_instrument_id: canonical_id,
            venue_id,
            provider_id,
            symbol: listing_symbol,
            segment: Some(segment),
            price_currency: quote_ccy.clone(),
            settlement_currency: quote_ccy,
            contract_type: ContractType::Cfd,
            valid_from: chrono::NaiveDate::from_ymd_opt(2019, 3, 25),
            valid_to: None,
        },
        name: Some(format!("{norm} {label}")),
        equity: None,
        delisting_or_maturity_date: None,
        source_product: source_product.to_string(),
    })
}

/// Builds layered identity for an Exness instrument using the provider `category` field.
/// Forex, Crypto, and (prepared for P0A-05) Stock map to the correct `MarketClass`;
/// unknown/unsupported categories are rejected fail-closed.
pub fn exness_registration_for_category(
    symbol: &str,
    category: Option<&str>,
) -> DomainResult<InstrumentRegistration> {
    let cat = exness_category_from_provider(category).ok_or_else(|| {
        DomainError::ValidationError(format!(
            "unsupported or unknown Exness category {:?} for symbol '{symbol}' (fail-closed)",
            category.unwrap_or("<missing>")
        ))
    })?;
    exness_registration_inner(symbol, cat)
}

/// Builds layered identity (T0-03) for a 6-character forex pair (e.g. `EURUSD`) on Exness.
/// Rejects non-forex symbols (including crypto codes such as `BTCUSD`/`ETHUSD`, AUD-2212-1).
pub fn exness_forex_registration(pair: &str) -> DomainResult<InstrumentRegistration> {
    let norm = pair.trim().to_ascii_uppercase();
    if norm.len() != 6 || !norm.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(DomainError::ValidationError(format!(
            "invalid forex pair '{pair}': expected 6 ASCII letters (e.g. EURUSD)"
        )));
    }
    let base = &norm[0..3];
    let quote = &norm[3..6];
    if NON_FIAT_CODES.contains(&base) || NON_FIAT_CODES.contains(&quote) {
        return Err(DomainError::ValidationError(format!(
            "'{pair}' is not a forex pair (non-fiat asset code); use exness_registration_for_category"
        )));
    }
    exness_registration_inner(&norm, ExnessInstrumentCategory::Forex)
}

pub fn exness_capability_declaration() -> CapabilityDeclaration {
    CapabilityDeclaration {
        adapter_id: EXNESS_ADAPTER_ID.to_string(),
        provider: EXNESS_PROVIDER_ID.to_string(),
        venue: EXNESS_VENUE_ID.to_string(),
        market_classes: vec![MarketClass::Forex, MarketClass::Crypto, MarketClass::Equity],
        supported_source_products: vec![
            EXNESS_SOURCE_PRODUCT_H1.to_string(),
            EXNESS_SOURCE_PRODUCT_CRYPTO_H1.to_string(),
            EXNESS_SOURCE_PRODUCT_STOCK_H1.to_string(),
        ],
        identity_fields: vec![
            "listing_id".to_string(),
            "canonical_instrument_id".to_string(),
            "provider_id".to_string(),
            "venue_id".to_string(),
            "symbol".to_string(),
        ],
        observation_kinds: vec![AdapterObservationKind::Bar],
        legacy_event_outputs: vec![],
        price_semantics: vec![PriceSemantic::Bid, PriceSemantic::Ask],
        bar_price_bases: vec![BarPriceBasis::Bid, BarPriceBasis::Ask],
        bar_fields: BarFieldCapability {
            prev_close: CapabilitySupport::Unsupported,
            open: CapabilitySupport::Full,
            high: CapabilitySupport::Full,
            low: CapabilitySupport::Full,
            close: CapabilitySupport::Full,
            volume: CapabilitySupport::Full,
            turnover: CapabilitySupport::Unsupported,
            trade_count: CapabilitySupport::Unsupported,
            bid: CapabilitySupport::Full,
            offer: CapabilitySupport::Full,
            isin: CapabilitySupport::Unsupported,
        },
        units: vec![
            "price:quote_currency_per_base_unit".to_string(),
            "volume_kind:tick".to_string(),
            "timeframe:H1".to_string(),
        ],
        timestamps: TimestampCapability {
            supported_fields: vec!["period_start".to_string(), "period_end".to_string(), "received_at".to_string()],
            exchange_timestamp_available: false,
            source_published_at_available: false,
            available_at_available: false,
            notes: vec![
                "UTC RFC 3339 candle timestamps; broker OTC feed (no central exchange timestamp)"
                    .to_string(),
            ],
        },
        availability: AvailabilityCapability {
            computes_market_availability: false,
            carries_availability_notes: true,
            trading_state_events_supported: false,
            notes: vec![
                "Adapter labels weekend/holiday gaps; Market Clock owns Availability computation"
                    .to_string(),
            ],
        },
        historical_depth: HistoricalDepthCapability {
            sample_only: false,
            notes: vec![
                "H1 bid/ask history from 2019-03-25 UTC on Exness Trader API demo".to_string(),
                "Sunday session H1 bars preserved as-is; D1 aggregation owned by B-11".to_string(),
            ],
        },
        license_storage: LicenseStorageCapability {
            license_status: "research_personal_no_redistribution".to_string(),
            storage_scope: "local_private_research_only".to_string(),
            redistribution: "prohibited".to_string(),
            notes: vec![
                "Accepted temporarily by owner (2026-12-20) for personal research without redistribution; formal Exness ToS confirmation required before P2 distribution"
                    .to_string(),
            ],
        },
        rate_limit: RateLimitCapability {
            network_access: true,
            requests_per_minute: Some(180),
            notes: vec![
                "Dynamic limits loaded from GET /limits with <= 0.75 headroom".to_string(),
            ],
        },
        known_limitations: vec![
            "demo_feed_unverified_vs_real".to_string(),
            "volume_is_broker_tick_count_not_central_exchange_volume".to_string(),
            "historical_swap_not_in_candles_estimated_via_OD22".to_string(),
            "read_only_get_endpoints_only_no_order_execution".to_string(),
        ],
    }
}

#[derive(Debug, Clone)]
pub struct ExnessMarketDataAdapter {
    capability: CapabilityDeclaration,
}

impl Default for ExnessMarketDataAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ExnessMarketDataAdapter {
    pub fn new() -> Self {
        Self {
            capability: exness_capability_declaration(),
        }
    }
}

impl MarketDataAdapter for ExnessMarketDataAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    /// Reads an offline JSON file formatted as `{"instrument":"EURUSD","timeframe":"H1","candles":[...]}`
    /// (for offline contract/capability tests). Live paginated backfill runs via the engine host
    /// job `backfill_provider_bars` using [`ExnessBlockingClient`] + [`normalize_and_validate_exness_page`].
    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        let raw_bytes = std::fs::read(&request.source).map_err(|e| {
            DomainError::IoError(format!(
                "failed to read Exness fixture '{}': {e}",
                request.source
            ))
        })?;
        let val: serde_json::Value =
            serde_json::from_slice(&raw_bytes).map_err(|e| DomainError::ParseError {
                source_name: request.source.clone(),
                message: e.to_string(),
            })?;
        let instrument = val
            .get("instrument")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DomainError::ParseError {
                source_name: request.source.clone(),
                message: "missing 'instrument' field".to_string(),
            })?;
        let timeframe = val
            .get("timeframe")
            .and_then(|v| v.as_str())
            .unwrap_or("H1");
        let reg = exness_forex_registration(instrument)?;
        let mut seen = HashSet::new();
        let mut last_ts = None;
        let norm = normalize_and_validate_exness_page(
            &reg,
            timeframe,
            &request.source,
            &raw_bytes,
            &val,
            request.origin_class,
            request.received_at,
            &mut seen,
            &mut last_ts,
        )?;
        let observations: Vec<Observation> = norm.bars;
        let canonical_digest_sha256 = norm.artifact.sha256_hex.clone();
        let run_id = format!("exness-local-{}", &canonical_digest_sha256[..16]);
        let provenance = ProvenanceRecord {
            run_id: run_id.clone(),
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            origin_class: request.origin_class,
            started_at: request.received_at,
            artifact_count: 1,
            canonical_digest_sha256: canonical_digest_sha256.clone(),
            explicit_limitations: self.capability.known_limitations.clone(),
        };
        let report = IntegrityReport {
            run_id,
            pipeline_version: EXNESS_PIPELINE_VERSION.to_string(),
            origin_class: request.origin_class,
            artifacts_ingested: 1,
            instruments_total: 1,
            instruments_with_verified_isin: 0,
            instruments_without_isin: 1,
            daily_bars_valid: 0,
            daily_bars_with_open: 0,
            daily_bars_missing_open: 0,
            daily_bars_unverified_zero_trade: 0,
            index_bars_valid: 0,
            corporate_actions_valid: 0,
            corporate_actions_post_ex_revisions: 0,
            trading_state_events_valid: 0,
            quarantine_total: norm.quarantine.len(),
            quarantine_by_reason: std::collections::BTreeMap::new(),
            canonical_digest_sha256,
            explicit_limitations: self.capability.known_limitations.clone(),
            p0a_gate_note: "Exness H1 intraday adapter offline fixture load".to_string(),
        };
        Ok(IngestionBatch {
            provenance,
            artifacts: vec![norm.artifact],
            instruments: vec![reg],
            daily_bars: vec![],
            index_bars: vec![],
            corporate_actions: vec![],
            trading_states: vec![],
            observations,
            quarantine: norm.quarantine,
            report,
        })
    }
}

/// Output of normalizing and validating a single Exness candle API page.
#[derive(Debug, Clone)]
pub struct ExnessPageNormalization {
    pub artifact: RawArtifact,
    pub bars: Vec<Observation>,
    pub quarantine: Vec<QuarantineRecord>,
    pub raw_candles_seen: usize,
    pub valid_candle_pairs: usize,
    pub weekday_gap_count: usize,
    pub weekend_or_holiday_gap_count: usize,
    pub last_valid_timestamp: Option<DateTime<Utc>>,
}

fn is_ohlc_valid(o: Decimal, h: Decimal, l: Decimal, c: Decimal) -> bool {
    o > Decimal::ZERO
        && h > Decimal::ZERO
        && l > Decimal::ZERO
        && c > Decimal::ZERO
        && h >= l
        && h >= o
        && h >= c
        && l <= o
        && l <= c
}

/// Heuristic classifier for forex OTC market weekend/holiday closures so weekend gaps are
/// labeled rather than misclassified as missing weekday data (never fabricated).
fn is_weekend_or_major_holiday_gap(prev: DateTime<Utc>, curr: DateTime<Utc>) -> bool {
    let diff_hours = (curr - prev).num_hours();
    if diff_hours <= 1 {
        return false;
    }
    // Check if the gap crosses a Saturday, or starts Friday evening (>= 19:00 UTC) and resumes
    // Sunday evening / Monday morning.
    let mut probe = prev + Duration::hours(1);
    while probe < curr {
        if probe.weekday() == Weekday::Sat {
            return true;
        }
        // Major global FX closures: Christmas Day (Dec 25) and New Year's Day (Jan 1).
        if (probe.month() == 12 && probe.day() == 25) || (probe.month() == 1 && probe.day() == 1) {
            return true;
        }
        probe += Duration::hours(1);
    }
    prev.weekday() == Weekday::Fri
        && prev.hour() >= 19
        && matches!(curr.weekday(), Weekday::Sun | Weekday::Mon)
}

fn bar_period_for_timeframe(timeframe: &str) -> DomainResult<(BarPeriod, Duration)> {
    match timeframe {
        "M1" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 1)?,
            Duration::minutes(1),
        )),
        "M5" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 5)?,
            Duration::minutes(5),
        )),
        "M15" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 15)?,
            Duration::minutes(15),
        )),
        "M30" => Ok((
            BarPeriod::new(BarPeriodUnit::Minute, 30)?,
            Duration::minutes(30),
        )),
        "H1" => Ok((BarPeriod::new(BarPeriodUnit::Hour, 1)?, Duration::hours(1))),
        "H4" => Ok((BarPeriod::new(BarPeriodUnit::Hour, 4)?, Duration::hours(4))),
        other => Err(DomainError::ValidationError(format!(
            "unsupported Exness intraday timeframe '{other}' (expected H1)"
        ))),
    }
}

/// Normalizes and validates one Exness candle API page (with `price_type=both`) into:
/// - one immutable [`RawArtifact`];
/// - two [`BarObservation`] rows (`Bid` and `Ask`) per valid candle;
/// - fail-closed [`QuarantineRecord`] entries for any malformed/invalid/crossed/duplicate/
///   non-monotonic candle;
/// - explicit gap classification (weekend/holiday labeled, weekday marked `DataQuality::Gap`).
#[allow(clippy::too_many_arguments)]
pub fn normalize_and_validate_exness_page(
    registration: &InstrumentRegistration,
    timeframe: &str,
    source_locator: &str,
    raw_bytes: &[u8],
    json: &serde_json::Value,
    origin_class: DataOriginClass,
    received_at: DateTime<Utc>,
    seen_timestamps: &mut HashSet<DateTime<Utc>>,
    last_valid_ts: &mut Option<DateTime<Utc>>,
) -> DomainResult<ExnessPageNormalization> {
    let (period, step_dur) = bar_period_for_timeframe(timeframe)?;
    let sha256_hex = hex::encode(Sha256::digest(raw_bytes));
    let artifact_id = format!("exness-{}-{}", timeframe, &sha256_hex[..24]);

    let artifact = RawArtifact {
        artifact_id: artifact_id.clone(),
        provider: EXNESS_PROVIDER_ID.to_string(),
        source_product: registration.source_product.clone(),
        file_name: source_locator.to_string(),
        file_size_bytes: raw_bytes.len() as u64,
        sha256_hex,
        origin_class,
        schema_version: EXNESS_SCHEMA_VERSION.to_string(),
        received_at,
        limitations: vec![
            "demo_feed_unverified_vs_real".to_string(),
            "research_personal_no_redistribution".to_string(),
        ],
    };

    let Some(arr) = json.get("candles").and_then(|v| v.as_array()) else {
        return Err(DomainError::ParseError {
            source_name: source_locator.to_string(),
            message: "Exness candles response missing 'candles' array".to_string(),
        });
    };

    let sym = registration.listing.symbol.as_str().to_string();
    let mut bars = Vec::with_capacity(arr.len() * 2);
    let mut quarantine = Vec::new();
    let mut valid_pairs = 0usize;
    let mut weekday_gap_count = 0usize;
    let mut weekend_or_holiday_gap_count = 0usize;

    let push_q = |quarantine: &mut Vec<QuarantineRecord>,
                  idx: usize,
                  reason: QuarantineReason,
                  detail: String,
                  item: &serde_json::Value| {
        let raw_excerpt: String = item.to_string().chars().take(240).collect();
        quarantine.push(QuarantineRecord {
            source_product: registration.source_product.clone(),
            source_file: source_locator.to_string(),
            record_locator: format!("candles[{idx}]"),
            symbol: Some(sym.clone()),
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason,
            detail,
            raw_excerpt,
        });
    };

    for (idx, item) in arr.iter().enumerate() {
        let Some(raw_time) = item.get("time").and_then(|v| v.as_str()) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                "candle missing 'time' string".to_string(),
                item,
            );
            continue;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(raw_time) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!("unparseable RFC3339 candle time '{raw_time}'"),
                item,
            );
            continue;
        };
        let ts_utc = dt.with_timezone(&Utc);

        if seen_timestamps.contains(&ts_utc) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::DuplicateRecord,
                format!("duplicate candle timestamp {ts_utc}"),
                item,
            );
            continue;
        }
        if let Some(prev) = *last_valid_ts {
            if ts_utc < prev {
                push_q(
                    &mut quarantine,
                    idx,
                    QuarantineReason::NonMonotonicTimestamp,
                    format!("non-monotonic candle timestamp {ts_utc} < previous {prev}"),
                    item,
                );
                continue;
            }
        }

        let (Some(bid_obj), Some(ask_obj)) = (item.get("bid"), item.get("ask")) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::UnparseableRow,
                "candle missing separate 'bid' and 'ask' objects".to_string(),
                item,
            );
            continue;
        };

        let parse_ohlc = |obj: &serde_json::Value| -> Option<(Decimal, Decimal, Decimal, Decimal)> {
            let o = obj
                .get("open")
                .or_else(|| obj.get("o"))
                .and_then(parse_decimal_from_json_text)?;
            let h = obj
                .get("high")
                .or_else(|| obj.get("h"))
                .and_then(parse_decimal_from_json_text)?;
            let l = obj
                .get("low")
                .or_else(|| obj.get("l"))
                .and_then(parse_decimal_from_json_text)?;
            let c = obj
                .get("close")
                .or_else(|| obj.get("c"))
                .and_then(parse_decimal_from_json_text)?;
            Some((o, h, l, c))
        };

        let (Some((bo, bh, bl, bc)), Some((ao, ah, al, ac))) =
            (parse_ohlc(bid_obj), parse_ohlc(ask_obj))
        else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::UnparseableRow,
                "candle bid/ask OHLC missing or non-decimal".to_string(),
                item,
            );
            continue;
        };

        if bo <= Decimal::ZERO
            || bh <= Decimal::ZERO
            || bl <= Decimal::ZERO
            || bc <= Decimal::ZERO
            || ao <= Decimal::ZERO
            || ah <= Decimal::ZERO
            || al <= Decimal::ZERO
            || ac <= Decimal::ZERO
        {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::NegativeOrZeroPrice,
                format!("non-positive bid/ask OHLC at {ts_utc}"),
                item,
            );
            continue;
        }

        if !is_ohlc_valid(bo, bh, bl, bc) || !is_ohlc_valid(ao, ah, al, ac) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::OhlcInvariantViolation,
                format!("OHLC invariant violated at {ts_utc}"),
                item,
            );
            continue;
        }

        if ao < bo || ah < bh || al < bl || ac < bc {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::CrossedBidOffer,
                format!(
                    "ask < bid at {ts_utc} (bid_close={bc}, ask_close={ac}, bid_open={bo}, ask_open={ao})"
                ),
                item,
            );
            continue;
        }

        // Gap check against previous valid timestamp.
        let mut data_quality = DataQuality::Fresh;
        let mut availability_note: Option<String> = None;
        if let Some(prev) = *last_valid_ts {
            let delta = ts_utc - prev;
            if delta > step_dur {
                if is_weekend_or_major_holiday_gap(prev, ts_utc) {
                    weekend_or_holiday_gap_count += 1;
                    availability_note =
                        Some(format!("weekend_or_holiday_gap:{}s", delta.num_seconds()));
                } else {
                    weekday_gap_count += 1;
                    data_quality = DataQuality::Gap;
                    availability_note = Some(format!("weekday_gap:{}s", delta.num_seconds()));
                }
            }
        }

        let (volume_val, volume_kind_val) =
            match item.get("volume").and_then(parse_decimal_from_json_text) {
                Some(v) => (
                    ObservationValue::present(v),
                    ObservationValue::present(VolumeKind::Tick),
                ),
                None => (
                    ObservationValue::missing("volume absent from Exness candle"),
                    ObservationValue::missing("volume absent from Exness candle"),
                ),
            };

        let period_end = ts_utc + step_dur;
        let timestamps = TimestampSet {
            event_time: Some(ts_utc),
            source_published_at: None,
            received_at,
            available_at: None,
            valid_from: Some(ts_utc),
            valid_to: Some(period_end),
            source_time_raw: Some(raw_time.to_string()),
            recorded_at: None,
        };

        for (basis, (o, h, l, c)) in [
            (BarPriceBasis::Bid, (bo, bh, bl, bc)),
            (BarPriceBasis::Ask, (ao, ah, al, ac)),
        ] {
            let bar_payload = BarObservation {
                period,
                price_basis: ObservationValue::present(basis),
                adjustment_basis: ObservationValue::present(
                    aiges_domain::PriceAdjustmentBasis::RawUnadjusted,
                ),
                open: ObservationValue::present(o),
                high: ObservationValue::present(h),
                low: ObservationValue::present(l),
                close: ObservationValue::present(c),
                volume: volume_val.clone(),
                volume_kind: volume_kind_val.clone(),
                turnover: ObservationValue::missing("turnover not supplied by Exness candles"),
                trade_count: ObservationValue::missing(
                    "trade_count not supplied by Exness candles",
                ),
            };
            bars.push(Observation {
                listing_id: registration.listing.listing_id.clone(),
                kind: ObservationKind::Bar(bar_payload),
                unit: ObservationValue::present(registration.listing.price_currency.clone()),
                timestamps: timestamps.clone(),
                data_quality,
                availability: None,
                availability_note: availability_note.clone(),
                raw_reference: ObservationValue::present(artifact_id.clone()),
            });
        }

        seen_timestamps.insert(ts_utc);
        *last_valid_ts = Some(ts_utc);
        valid_pairs += 1;
    }

    Ok(ExnessPageNormalization {
        artifact,
        bars,
        quarantine,
        raw_candles_seen: arr.len(),
        valid_candle_pairs: valid_pairs,
        weekday_gap_count,
        weekend_or_holiday_gap_count,
        last_valid_timestamp: *last_valid_ts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;
    use rust_decimal_macros::dec;
    use serde_json::json;

    #[test]
    fn capability_declaration_exposes_bid_ask_h1_license_and_demo_flag() {
        let adapter = ExnessMarketDataAdapter::new();
        let cap = adapter.capability();
        assert_eq!(cap.provider, "exness");
        assert_eq!(
            cap.market_classes,
            vec![MarketClass::Forex, MarketClass::Crypto, MarketClass::Equity]
        );
        assert_eq!(
            cap.bar_price_bases,
            vec![BarPriceBasis::Bid, BarPriceBasis::Ask]
        );
        assert_eq!(
            cap.license_storage.license_status,
            "research_personal_no_redistribution"
        );
        assert!(cap
            .known_limitations
            .iter()
            .any(|l| l == "demo_feed_unverified_vs_real"));
        assert!(cap.units.iter().any(|u| u == "volume_kind:tick"));
    }

    #[test]
    fn registration_by_provider_category_maps_classes_and_rejects_unknown_or_non_forex() {
        // M7: BTCUSD must never register as Forex.
        assert!(exness_forex_registration("BTCUSD").is_err());
        assert!(exness_forex_registration("ETHUSD").is_err());
        assert!(exness_forex_registration("EURUSD").is_ok());

        let btc = exness_registration_for_category("BTCUSD", Some("Crypto")).unwrap();
        assert_eq!(btc.instrument.market_class, MarketClass::Crypto);
        assert_eq!(btc.listing.contract_type, ContractType::Cfd);
        assert_eq!(btc.listing.provider_id.as_str(), "exness");
        assert_eq!(btc.listing.venue_id.as_str(), "EXNESS_OTC");
        assert_eq!(btc.source_product, EXNESS_SOURCE_PRODUCT_CRYPTO_H1);
        assert_eq!(btc.listing.price_currency.as_str(), "USD");

        let aapl = exness_registration_for_category("AAPL", Some("Stocks")).unwrap();
        assert_eq!(aapl.instrument.market_class, MarketClass::Equity);
        assert_eq!(aapl.listing.price_currency.as_str(), "USD");

        let eur = exness_registration_for_category("EURUSD", Some("Majors")).unwrap();
        assert_eq!(eur.instrument.market_class, MarketClass::Forex);
        assert_eq!(eur.source_product, EXNESS_SOURCE_PRODUCT_H1);
        let xau = exness_registration_for_category("XAUUSD", Some("Exotic"));
        assert!(xau.is_ok());
        assert_eq!(
            exness_registration_for_category("EURUSD", Some("Minors"))
                .unwrap()
                .instrument
                .market_class,
            MarketClass::Forex
        );

        // M8: unknown/unsupported/missing categories fail closed.
        assert!(exness_registration_for_category("XAUUSD", Some("Metals")).is_err());
        assert!(exness_registration_for_category("US30", Some("Indices")).is_err());
        assert!(exness_registration_for_category("AAPL", Some("Energies")).is_err());
        assert!(exness_registration_for_category("EURUSD", None).is_err());
        assert!(exness_registration_for_category("EURUSD", Some("")).is_err());
        assert!(exness_registration_for_category("EURUSD", Some("Heartbeat")).is_err());
    }

    #[test]
    fn decimal_parser_preserves_exact_text_precision_without_f64_loss() {
        // 19 significant digits exceeds IEEE-754 f64 (~15-17 digits) precision!
        let exact = json!("1.0876543210987654321");
        let parsed = parse_decimal_from_json_text(&exact).unwrap();
        assert_eq!(parsed.to_string(), "1.0876543210987654321");
    }

    #[test]
    fn normalizer_quarantines_crossed_ohlc_dup_non_monotonic_and_labels_gaps() {
        let reg = exness_forex_registration("EURUSD").unwrap();
        let page = json!({
            "candles": [
                // 0: valid Friday 20:00 UTC
                {
                    "time": "2026-12-11T20:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 120
                },
                // 1: duplicate timestamp -> quarantined
                {
                    "time": "2026-12-11T20:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 120
                },
                // 2: non-monotonic -> quarantined
                {
                    "time": "2026-12-11T19:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05100", "low": "1.04900", "close": "1.05050"},
                    "ask": {"open": "1.05010", "high": "1.05110", "low": "1.04910", "close": "1.05060"},
                    "volume": 50
                },
                // 3: ask < bid (crossed) -> quarantined
                {
                    "time": "2026-12-11T21:00:00Z",
                    "bid": {"open": "1.05100", "high": "1.05200", "low": "1.05000", "close": "1.05150"},
                    "ask": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05100"},
                    "volume": 80
                },
                // 4: invalid OHLC (high < close) -> quarantined
                {
                    "time": "2026-12-11T22:00:00Z",
                    "bid": {"open": "1.05000", "high": "1.05020", "low": "1.04900", "close": "1.05100"},
                    "ask": {"open": "1.05010", "high": "1.05030", "low": "1.04910", "close": "1.05110"},
                    "volume": 80
                },
                // 5: Sunday 22:00 UTC -> kept as-is, weekend gap labeled, FRESH
                {
                    "time": "2026-12-13T22:00:00Z",
                    "bid": {"open": "1.05050", "high": "1.05200", "low": "1.05000", "close": "1.05120"},
                    "ask": {"open": "1.05070", "high": "1.05220", "low": "1.05020", "close": "1.05140"},
                    "volume": 90
                },
                // 6: Monday 02:00 UTC (3h weekday gap from Sun 22:00 -> Mon 02:00) -> DataQuality::Gap
                {
                    "time": "2026-12-14T02:00:00Z",
                    "bid": {"open": "1.05120", "high": "1.05300", "low": "1.05100", "close": "1.05250"},
                    "ask": {"open": "1.05130", "high": "1.05310", "low": "1.05110", "close": "1.05260"},
                    "volume": 200
                }
            ]
        });
        let raw = serde_json::to_vec(&page).unwrap();
        let mut seen = HashSet::new();
        let mut last = None;
        let out = normalize_and_validate_exness_page(
            &reg,
            "H1",
            "synthetic-page-1",
            &raw,
            &page,
            DataOriginClass::SyntheticFixture,
            utc_from_text("2026-12-20T00:00:00Z").unwrap(),
            &mut seen,
            &mut last,
        )
        .unwrap();

        assert_eq!(out.valid_candle_pairs, 3);
        assert_eq!(out.bars.len(), 6); // 3 candles * 2 (Bid + Ask)
        assert_eq!(out.quarantine.len(), 4);
        assert_eq!(out.quarantine[0].reason, QuarantineReason::DuplicateRecord);
        assert_eq!(
            out.quarantine[1].reason,
            QuarantineReason::NonMonotonicTimestamp
        );
        assert_eq!(out.quarantine[2].reason, QuarantineReason::CrossedBidOffer);
        assert_eq!(
            out.quarantine[3].reason,
            QuarantineReason::OhlcInvariantViolation
        );
        assert_eq!(out.weekend_or_holiday_gap_count, 1);
        assert_eq!(out.weekday_gap_count, 1);

        // Sunday H1 bar preserved with FRESH quality and weekend label.
        assert_eq!(out.bars[2].data_quality, DataQuality::Fresh);
        assert!(out.bars[2]
            .availability_note
            .as_deref()
            .unwrap_or("")
            .starts_with("weekend_or_holiday_gap:"));
        if let ObservationKind::Bar(ref b) = out.bars[2].kind {
            assert_eq!(b.price_basis.as_present(), Some(&BarPriceBasis::Bid));
            assert_eq!(b.close.as_present(), Some(&dec!(1.05120)));
            assert_eq!(b.turnover.as_present(), None);
        } else {
            panic!("expected Bar observation");
        }

        // Bar after weekday gap marked DataQuality::Gap.
        assert_eq!(out.bars[4].data_quality, DataQuality::Gap);
        assert_eq!(out.bars[5].data_quality, DataQuality::Gap);
    }
}
