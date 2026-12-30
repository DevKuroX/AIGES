//! Binance Spot crypto adapter (A-07, P0A-03): layered identity, capability declaration,
//! and normalization of closed Spot klines into the universal data contract.
//!
//! - Provider `binance` and venue `BINANCE` are strictly separate from Exness (`K-8`).
//! - Binance Spot data is research/historical data, not an execution venue; every raw
//!   artifact carries `personal_research_no_redistribution` (`K-9`).
//! - Only closed bars are stored; a still-running bar is skipped (never persisted).
//! - Price basis is `Last` (Spot trade price), volume kind is `Exchange` (base asset),
//!   turnover is quote asset volume, trade_count is the exchange trade count.
//! - `available_at` is the bar close instant (`open_time + step`); no look-ahead.

use std::collections::HashSet;
use std::str::FromStr;

use aiges_domain::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, CanonicalInstrument,
    CanonicalInstrumentId, ContractType, CurrencyCode, DataOriginClass, DataQuality, Decimal,
    DomainError, DomainResult, InstrumentRegistration, IntegrityReport, Listing, ListingId,
    ListingMarketProfile, MarketClass, Observation, ObservationKind, ObservationValue,
    PriceAdjustmentBasis, PriceSemantic, ProfileOriginMode, ProfileValidity, ProvenanceRecord,
    QuarantineReason, QuarantineRecord, QuarantineSeverity, RawArtifact, Symbol, TickSizeTier,
    TimestampSet, VenueId, VenueSegment, VolumeKind,
};
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};

use crate::adapter::{
    AdapterObservationKind, AvailabilityCapability, BarFieldCapability, CapabilityDeclaration,
    CapabilitySupport, HistoricalDepthCapability, HistoricalRequest, LicenseStorageCapability,
    MarketDataAdapter, RateLimitCapability, TimestampCapability,
};
use crate::pipeline::IngestionBatch;
use crate::providers::binance::parser::{is_kline_closed, is_kline_ohlc_valid, KlineBar};

pub const BINANCE_ADAPTER_ID: &str = "binance-spot-h1-adapter-v0.1.0";
pub const BINANCE_PROVIDER_ID: &str = "binance";
pub const BINANCE_VENUE_ID: &str = "BINANCE";
pub const BINANCE_SOURCE_PRODUCT: &str = "binance_spot_klines";
pub const BINANCE_SCHEMA_VERSION: &str = "binance-spot-klines-v1";
pub const BINANCE_PIPELINE_VERSION: &str = "aiges-binance-p0a-v0.2.0";
/// Previous pipeline versions whose `raw_payload_pages` lack `symbol_info` in
/// `request_context_json` and may copy currency/class from the source DB listing during rebuild.
pub const BINANCE_LEGACY_PIPELINE_VERSIONS: &[&str] = &["aiges-binance-p0a-v0.1.0"];
pub const BINANCE_LICENSE_LABEL: &str = "personal_research_no_redistribution";

/// Builds the canonical Binance Spot [`ListingId`] for a symbol without requiring asset metadata
/// (used by read-only summary queries such as `intraday-summary`).
pub fn binance_spot_listing_id(symbol: &str) -> DomainResult<(String, ListingId)> {
    let norm = symbol.trim().to_ascii_uppercase();
    if norm.is_empty() || norm.len() > 24 || !norm.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(DomainError::ValidationError(format!(
            "invalid Binance spot symbol '{symbol}': expected ASCII alphanumeric"
        )));
    }
    let listing_id = ListingId::new(&format!(
        "{}:{}:{}:{}",
        BINANCE_PROVIDER_ID, BINANCE_VENUE_ID, norm, "SPOT"
    ))?;
    Ok((norm, listing_id))
}

fn required_binance_field<'a>(
    symbol: &str,
    info: &'a serde_json::Value,
    field: &str,
) -> DomainResult<&'a str> {
    let Some(raw) = info.get(field) else {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{symbol}' is missing required field '{field}'"
        )));
    };
    let Some(text) = raw.as_str() else {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{symbol}' field '{field}' must be a string, got {raw}"
        )));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{symbol}' field '{field}' must not be empty"
        )));
    }
    Ok(trimmed)
}

/// Extracts the compact symbol entry (`symbol`, `status`, `baseAsset`, `quoteAsset`) for
/// `symbol` from a Binance `GET /api/v3/exchangeInfo` JSON payload. Fails closed when the
/// `symbols` array is missing or does not contain `symbol`.
pub fn extract_binance_symbol_info(
    exchange_info: &serde_json::Value,
    symbol: &str,
) -> DomainResult<serde_json::Value> {
    let (norm, _) = binance_spot_listing_id(symbol)?;
    let symbols = exchange_info
        .get("symbols")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance exchangeInfo missing 'symbols' array while looking up '{norm}'"
            ))
        })?;
    let entry = symbols
        .iter()
        .find(|item| {
            item.get("symbol")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case(&norm))
        })
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance symbol '{norm}' not found in exchangeInfo.symbols (fail-closed)"
            ))
        })?;
    let base_asset = required_binance_field(&norm, entry, "baseAsset")?;
    let quote_asset = required_binance_field(&norm, entry, "quoteAsset")?;
    let status = entry.get("status").and_then(|v| v.as_str()).unwrap_or("");
    Ok(serde_json::json!({
        "symbol": norm,
        "status": status,
        "baseAsset": base_asset,
        "quoteAsset": quote_asset,
    }))
}

/// Builds layered identity for a Binance Spot symbol (e.g. `BTCUSDT`) strictly from its
/// `exchangeInfo` `symbols[]` entry (`baseAsset` and `quoteAsset`). Never guesses assets from
/// symbol suffixes (`AUD-P0-DATA-10`, P0A-17).
pub fn binance_spot_registration(
    symbol: &str,
    symbol_info: &serde_json::Value,
) -> DomainResult<InstrumentRegistration> {
    let (norm, listing_id) = binance_spot_listing_id(symbol)?;
    if !symbol_info.is_object() {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{norm}' must be a JSON object"
        )));
    }
    if let Some(raw_sym) = symbol_info.get("symbol") {
        let info_sym = raw_sym.as_str().ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance symbol_info for '{norm}' field 'symbol' must be a string, got {raw_sym}"
            ))
        })?;
        if !info_sym.trim().eq_ignore_ascii_case(&norm) {
            return Err(DomainError::ValidationError(format!(
                "Binance symbol_info symbol '{info_sym}' does not match requested symbol '{norm}'"
            )));
        }
    }
    let base = required_binance_field(&norm, symbol_info, "baseAsset")?.to_ascii_uppercase();
    let quote = required_binance_field(&norm, symbol_info, "quoteAsset")?.to_ascii_uppercase();
    if !base.bytes().all(|b| b.is_ascii_alphanumeric()) || base.len() > 16 {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{norm}' has invalid field 'baseAsset' value '{base}'"
        )));
    }
    let quote_ccy = CurrencyCode::new(&quote).map_err(|_| {
        DomainError::ValidationError(format!(
            "Binance symbol_info for '{norm}' has invalid field 'quoteAsset' value '{quote}'"
        ))
    })?;
    let canonical_id = CanonicalInstrumentId::new(&norm)?;
    let underlying_id = CanonicalInstrumentId::new(&format!("{base}/{quote}"))?;
    let venue_id = VenueId::new(BINANCE_VENUE_ID)?;
    let provider_id = aiges_domain::ProviderId::new(BINANCE_PROVIDER_ID)?;
    let listing_symbol = Symbol::new(&norm)?;
    let segment = VenueSegment::new("SPOT")?;
    Ok(InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: canonical_id.clone(),
            market_class: MarketClass::Crypto,
            underlying: Some(underlying_id),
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
            contract_type: ContractType::Spot,
            // Listing dates differ per symbol and are not in klines; never fabricate one.
            valid_from: None,
            valid_to: None,
        },
        name: Some(format!("{base}/{quote} Binance Spot")),
        equity: None,
        delisting_or_maturity_date: None,
        source_product: BINANCE_SOURCE_PRODUCT.to_string(),
    })
}

pub const BINANCE_SPOT_PROFILE_VERSION: &str = "market-profile-binance-spot-v0.1";
pub const BINANCE_PROFILE_SOURCE: &str = "binance:exchangeInfo";

/// Contract fields extracted from `exchangeInfo.symbols[].filters[]` (P0A-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinanceSymbolProfileFields {
    pub symbol: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub tick_size: Decimal,
    pub lot_min: Decimal,
    pub lot_max: Decimal,
    pub lot_step: Decimal,
    pub min_notional: Decimal,
}

fn binance_symbol_entry<'a>(
    exchange_info: &'a serde_json::Value,
    norm: &str,
) -> DomainResult<&'a serde_json::Value> {
    let symbols = exchange_info
        .get("symbols")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance exchangeInfo missing 'symbols' array while looking up '{norm}'"
            ))
        })?;
    symbols
        .iter()
        .find(|item| {
            item.get("symbol")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case(norm))
        })
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance symbol '{norm}' not found in exchangeInfo.symbols (fail-closed)"
            ))
        })
}

fn binance_filter_decimal(
    entry: &serde_json::Value,
    symbol: &str,
    filter_types: &[&str],
    field: &str,
) -> DomainResult<Decimal> {
    let filters = entry
        .get("filters")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance symbol_info for '{symbol}' is missing required 'filters' array"
            ))
        })?;
    let filter = filters
        .iter()
        .find(|item| {
            item.get("filterType")
                .and_then(|v| v.as_str())
                .is_some_and(|kind| filter_types.contains(&kind))
        })
        .ok_or_else(|| {
            DomainError::ValidationError(format!(
                "Binance symbol_info for '{symbol}' is missing required filter {}",
                filter_types.join("/")
            ))
        })?;
    let raw = filter.get(field).and_then(|v| v.as_str()).ok_or_else(|| {
        DomainError::ValidationError(format!(
            "Binance filter {} for '{symbol}' is missing string field '{field}'",
            filter_types.join("/")
        ))
    })?;
    let value = Decimal::from_str(raw.trim()).map_err(|_| {
        DomainError::ValidationError(format!(
            "Binance filter {} for '{symbol}' field '{field}' is not a valid decimal: '{raw}'",
            filter_types.join("/")
        ))
    })?;
    if value <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "Binance filter {} for '{symbol}' field '{field}' must be > 0, got {value}",
            filter_types.join("/")
        )));
    }
    Ok(value)
}

/// Extracts the contract specification fields used by `MarketProfile` from a Binance
/// `exchangeInfo` payload. Fails closed when a required filter or field is missing or <= 0.
pub fn extract_binance_symbol_profile_fields(
    exchange_info: &serde_json::Value,
    symbol: &str,
) -> DomainResult<BinanceSymbolProfileFields> {
    let (norm, _) = binance_spot_listing_id(symbol)?;
    let entry = binance_symbol_entry(exchange_info, &norm)?;
    let base_asset = required_binance_field(&norm, entry, "baseAsset")?.to_ascii_uppercase();
    let quote_asset = required_binance_field(&norm, entry, "quoteAsset")?.to_ascii_uppercase();
    let tick_size = binance_filter_decimal(entry, &norm, &["PRICE_FILTER"], "tickSize")?;
    let lot_min = binance_filter_decimal(entry, &norm, &["LOT_SIZE"], "minQty")?;
    let lot_max = binance_filter_decimal(entry, &norm, &["LOT_SIZE"], "maxQty")?;
    let lot_step = binance_filter_decimal(entry, &norm, &["LOT_SIZE"], "stepSize")?;
    let min_notional =
        binance_filter_decimal(entry, &norm, &["NOTIONAL", "MIN_NOTIONAL"], "minNotional")?;
    if lot_min % lot_step != Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{norm}' LOT_SIZE.minQty {lot_min} must be a multiple of stepSize {lot_step}"
        )));
    }
    if lot_max < lot_min {
        return Err(DomainError::ValidationError(format!(
            "Binance symbol_info for '{norm}' LOT_SIZE.maxQty {lot_max} must be >= minQty {lot_min}"
        )));
    }
    Ok(BinanceSymbolProfileFields {
        symbol: norm,
        base_asset,
        quote_asset,
        tick_size,
        lot_min,
        lot_max,
        lot_step,
        min_notional,
    })
}

/// Builds a versioned `ListingMarketProfile` for Binance Spot strictly from `exchangeInfo`
/// (P0A-07, D1-D5 Opsi A). `contract_size = 1` is the Spot 1:1 convention from the spec.
pub fn binance_spot_profile_from_exchange_info(
    symbol: &str,
    exchange_info: &serde_json::Value,
    observed_at: DateTime<Utc>,
    recorded_at: DateTime<Utc>,
    validity: ProfileValidity,
) -> DomainResult<ListingMarketProfile> {
    let fields = extract_binance_symbol_profile_fields(exchange_info, symbol)?;
    let symbol_info = extract_binance_symbol_info(exchange_info, symbol)?;
    let registration = binance_spot_registration(symbol, &symbol_info)?;
    let base_currency = CurrencyCode::new(&fields.base_asset)?;
    let quote_currency = CurrencyCode::new(&fields.quote_asset)?;
    let origin_mode = if validity.valid_from >= observed_at {
        ProfileOriginMode::ObservedPointInTime
    } else {
        ProfileOriginMode::RetrospectiveStaticAssumption
    };
    let exchange_text = serde_json::to_string(exchange_info).map_err(|err| {
        DomainError::ValidationError(format!(
            "Binance exchangeInfo for '{}' cannot be serialized for hashing: {err}",
            fields.symbol
        ))
    })?;
    let spec_sha256 = hex::encode(Sha256::digest(exchange_text.as_bytes()));
    let profile = ListingMarketProfile {
        listing_id: registration.listing.listing_id,
        canonical_instrument_id: registration.instrument.canonical_instrument_id,
        market_class: registration.instrument.market_class,
        venue_id: registration.listing.venue_id,
        provider_id: registration.listing.provider_id,
        symbol: registration.listing.symbol,
        contract_type: registration.listing.contract_type,
        base_currency,
        quote_currency: quote_currency.clone(),
        price_currency: quote_currency.clone(),
        settlement_currency: quote_currency,
        contract_size: Decimal::ONE,
        lot_min: fields.lot_min,
        lot_step: fields.lot_step,
        lot_max: Some(fields.lot_max),
        min_notional: Some(fields.min_notional),
        point_digits: None,
        tick_tiers: vec![TickSizeTier {
            min_price_inclusive: Decimal::ZERO,
            max_price_exclusive: None,
            tick_size: fields.tick_size,
        }],
        session_timezone: "UTC".to_string(),
        calendar_venue_id: VenueId::new("BINANCE_SPOT")?,
        daily_price_limit_pct: None,
        profile_version: BINANCE_SPOT_PROFILE_VERSION.to_string(),
        spec_sha256,
        source: BINANCE_PROFILE_SOURCE.to_string(),
        origin_mode,
        observed_at,
        recorded_at,
        valid_from: validity.valid_from,
        valid_to: validity.valid_to,
    };
    profile.validate()?;
    Ok(profile)
}

pub fn binance_capability_declaration() -> CapabilityDeclaration {
    CapabilityDeclaration {
        adapter_id: BINANCE_ADAPTER_ID.to_string(),
        provider: BINANCE_PROVIDER_ID.to_string(),
        venue: BINANCE_VENUE_ID.to_string(),
        market_classes: vec![MarketClass::Crypto],
        supported_source_products: vec![BINANCE_SOURCE_PRODUCT.to_string()],
        identity_fields: vec![
            "listing_id".to_string(),
            "canonical_instrument_id".to_string(),
            "provider_id".to_string(),
            "venue_id".to_string(),
            "symbol".to_string(),
        ],
        observation_kinds: vec![AdapterObservationKind::Bar],
        legacy_event_outputs: vec![],
        price_semantics: vec![PriceSemantic::Last],
        bar_price_bases: vec![BarPriceBasis::Last],
        bar_fields: BarFieldCapability {
            prev_close: CapabilitySupport::Unsupported,
            open: CapabilitySupport::Full,
            high: CapabilitySupport::Full,
            low: CapabilitySupport::Full,
            close: CapabilitySupport::Full,
            volume: CapabilitySupport::Full,
            turnover: CapabilitySupport::Full,
            trade_count: CapabilitySupport::Full,
            bid: CapabilitySupport::Unsupported,
            offer: CapabilitySupport::Unsupported,
            isin: CapabilitySupport::Unsupported,
        },
        units: vec![
            "price:quote_currency_per_base_unit".to_string(),
            "volume_kind:exchange".to_string(),
            "turnover:quote_asset_volume".to_string(),
            "timeframe:H1".to_string(),
            "timeframe:D1".to_string(),
        ],
        timestamps: TimestampCapability {
            supported_fields: vec![
                "period_start".to_string(),
                "period_end".to_string(),
                "available_at".to_string(),
                "received_at".to_string(),
            ],
            exchange_timestamp_available: true,
            source_published_at_available: false,
            available_at_available: true,
            notes: vec![
                "UTC epoch timestamps from Binance Spot exchange klines; available_at = bar close (open_time + interval)".to_string(),
                "Archive CSV timestamps are microseconds from 2025-01-01 (P0A-02-F3); unit selected by archive period date, never guessed from magnitude".to_string(),
            ],
        },
        availability: AvailabilityCapability {
            computes_market_availability: false,
            carries_availability_notes: true,
            trading_state_events_supported: false,
            notes: vec![
                "Binance Spot trades 24/7; missing-bar gaps are labeled, Market Clock owns availability (A-10)".to_string(),
            ],
        },
        historical_depth: HistoricalDepthCapability {
            sample_only: false,
            notes: vec![
                "Spot 1h history from 2017-08-17T04:00Z and 1d from 2017-08-17T00:00Z (P0A-02 fact)".to_string(),
                "Monthly/daily archives from data.binance.vision verified against .CHECKSUM SHA-256 before use".to_string(),
            ],
        },
        license_storage: LicenseStorageCapability {
            license_status: BINANCE_LICENSE_LABEL.to_string(),
            storage_scope: "local_private_research_only".to_string(),
            redistribution: "prohibited".to_string(),
            notes: vec![
                "Owner decision K-9 (2026-12-21): Binance Spot is research/historical source; personal research only, no redistribution; re-check ToS before P2 distribution".to_string(),
            ],
        },
        rate_limit: RateLimitCapability {
            network_access: true,
            requests_per_minute: Some(6000),
            notes: vec![
                "REQUEST_WEIGHT quota loaded from GET /api/v3/exchangeInfo rateLimits; headroom <= 0.75 (e.g. 4500/6000)".to_string(),
            ],
        },
        known_limitations: vec![
            "no_bid_ask_history_from_spot_klines".to_string(),
            "no_api_key_public_endpoints_only".to_string(),
            "no_order_execution_binance_is_research_source_only".to_string(),
            "archive_timestamp_unit_changes_2025_01_01".to_string(),
            "maintenance_calendar_not_included_24_7".to_string(),
        ],
    }
}

/// Maps a CLI/archive interval (`1h`, `H1`, `4h`, `1d`, `D1`) to canonical timeframe
/// string, `BarPeriod`, and step duration. Only intervals with <= 1000 bars/month are
/// accepted for archive-safe backfill.
pub fn binance_interval_to_timeframe(
    interval: &str,
) -> DomainResult<(String, BarPeriod, Duration)> {
    match interval.trim().to_ascii_lowercase().as_str() {
        "1h" => Ok((
            "H1".to_string(),
            BarPeriod::new(BarPeriodUnit::Hour, 1)?,
            Duration::hours(1),
        )),
        "4h" => Ok((
            "H4".to_string(),
            BarPeriod::new(BarPeriodUnit::Hour, 4)?,
            Duration::hours(4),
        )),
        "1d" => Ok((
            "D1".to_string(),
            BarPeriod::new(BarPeriodUnit::Day, 1)?,
            Duration::days(1),
        )),
        other => Err(DomainError::ValidationError(format!(
            "unsupported Binance interval '{other}' (expected 1h, 4h, or 1d)"
        ))),
    }
}

/// Maps a canonical timeframe label (`H1`/`H4`/`D1`) or Binance interval (`1h`/`4h`/`1d`)
/// to the official Binance kline interval string used by REST/archive endpoints.
pub fn binance_interval_for_timeframe(timeframe: &str) -> DomainResult<&'static str> {
    match timeframe.trim().to_ascii_lowercase().as_str() {
        "1h" | "h1" => Ok("1h"),
        "4h" | "h4" => Ok("4h"),
        "1d" | "d1" => Ok("1d"),
        other => Err(DomainError::ValidationError(format!(
            "unsupported Binance interval '{other}' (expected 1h, 4h, or 1d)"
        ))),
    }
}

#[derive(Debug, Clone)]
pub struct BinancePageNormalization {
    pub artifact: RawArtifact,
    pub bars: Vec<Observation>,
    pub quarantine: Vec<QuarantineRecord>,
    pub raw_bars_seen: usize,
    pub valid_bars: usize,
    pub incomplete_bars_skipped: usize,
    pub gap_count: usize,
    /// Latest closed kline time in the page, including quarantined klines.
    pub last_closed_timestamp: Option<DateTime<Utc>>,
    pub last_valid_timestamp: Option<DateTime<Utc>>,
}

/// Normalizes and validates one Binance Spot kline page into the universal contract.
/// Closed bars only (running bar skipped); invalid rows fail closed into quarantine.
#[allow(clippy::too_many_arguments)]
pub fn normalize_and_validate_binance_page(
    registration: &InstrumentRegistration,
    timeframe: &str,
    source_locator: &str,
    source_kind: &str,
    raw_bytes: &[u8],
    bars: &[KlineBar],
    origin_class: DataOriginClass,
    received_at: DateTime<Utc>,
    now_utc: DateTime<Utc>,
    seen_timestamps: &mut HashSet<DateTime<Utc>>,
    last_valid_ts: &mut Option<DateTime<Utc>>,
) -> DomainResult<BinancePageNormalization> {
    let (_, period, step_dur) = binance_interval_to_timeframe(timeframe)?;
    let step_ms = step_dur.num_milliseconds();
    let now_ms = now_utc.timestamp_millis();
    let sha256_hex = hex::encode(Sha256::digest(raw_bytes));
    let artifact_id = format!("binance-{}-{}", timeframe, &sha256_hex[..24]);

    let artifact = RawArtifact {
        artifact_id: artifact_id.clone(),
        provider: BINANCE_PROVIDER_ID.to_string(),
        source_product: BINANCE_SOURCE_PRODUCT.to_string(),
        file_name: source_locator.to_string(),
        file_size_bytes: raw_bytes.len() as u64,
        sha256_hex,
        origin_class,
        schema_version: BINANCE_SCHEMA_VERSION.to_string(),
        received_at,
        limitations: vec![
            BINANCE_LICENSE_LABEL.to_string(),
            "public_endpoints_no_api_key".to_string(),
            format!("source_kind:{source_kind}"),
        ],
    };

    let sym = registration.listing.symbol.as_str().to_string();
    let mut out_bars = Vec::with_capacity(bars.len());
    let mut quarantine = Vec::new();
    let mut valid_bars = 0usize;
    let mut incomplete_bars_skipped = 0usize;
    let mut gap_count = 0usize;
    let mut last_closed_timestamp: Option<DateTime<Utc>> = None;

    let push_q = |quarantine: &mut Vec<QuarantineRecord>,
                  idx: usize,
                  reason: QuarantineReason,
                  detail: String,
                  bar: &KlineBar| {
        let raw_excerpt: String = format!(
            "open_time_ms={} o={} h={} l={} c={} v={} close_time_ms={}",
            bar.open_time_ms, bar.open, bar.high, bar.low, bar.close, bar.volume, bar.close_time_ms
        )
        .chars()
        .take(240)
        .collect();
        quarantine.push(QuarantineRecord {
            source_product: BINANCE_SOURCE_PRODUCT.to_string(),
            source_file: source_locator.to_string(),
            record_locator: format!("bars[{idx}]"),
            symbol: Some(sym.clone()),
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason,
            detail,
            raw_excerpt,
        });
    };

    for (idx, bar) in bars.iter().enumerate() {
        if bar.open_time_ms <= 0 || bar.close_time_ms <= 0 {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!(
                    "non-positive kline timestamp open={} close={}",
                    bar.open_time_ms, bar.close_time_ms
                ),
                bar,
            );
            continue;
        }
        let Some(ts_utc) = DateTime::<Utc>::from_timestamp_millis(bar.open_time_ms) else {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!("unrepresentable open_time_ms {}", bar.open_time_ms),
                bar,
            );
            continue;
        };
        // Checked before the closed-bar rule: a wrong timestamp unit must surface as invalid, not
        // be skipped as "still running".
        let span_ms = bar.close_time_ms - bar.open_time_ms;
        if bar.open_time_ms % step_ms != 0 || span_ms <= 0 || span_ms >= step_ms {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::InvalidTimestamp,
                format!("kline {ts_utc} span_ms={span_ms} does not fit interval {timeframe}"),
                bar,
            );
            continue;
        }
        // Running/incomplete bar: never stored (no look-ahead into an unfinished period).
        if !is_kline_closed(bar, now_ms) || bar.open_time_ms + step_ms > now_ms {
            incomplete_bars_skipped += 1;
            continue;
        }
        last_closed_timestamp = last_closed_timestamp.max(Some(ts_utc));
        if seen_timestamps.contains(&ts_utc) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::DuplicateRecord,
                format!("duplicate kline open_time {ts_utc}"),
                bar,
            );
            continue;
        }
        if let Some(prev) = *last_valid_ts {
            if ts_utc < prev {
                push_q(
                    &mut quarantine,
                    idx,
                    QuarantineReason::NonMonotonicTimestamp,
                    format!("non-monotonic kline open_time {ts_utc} < previous {prev}"),
                    bar,
                );
                continue;
            }
        }
        if bar.open <= Decimal::ZERO
            || bar.high <= Decimal::ZERO
            || bar.low <= Decimal::ZERO
            || bar.close <= Decimal::ZERO
        {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::NegativeOrZeroPrice,
                format!("non-positive OHLC at {ts_utc}"),
                bar,
            );
            continue;
        }
        if !is_kline_ohlc_valid(bar) {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::OhlcInvariantViolation,
                format!("OHLC invariant violated at {ts_utc}"),
                bar,
            );
            continue;
        }
        if bar.volume < Decimal::ZERO || bar.quote_volume < Decimal::ZERO {
            push_q(
                &mut quarantine,
                idx,
                QuarantineReason::UnparseableRow,
                format!("negative volume at {ts_utc}"),
                bar,
            );
            continue;
        }

        let mut data_quality = DataQuality::Fresh;
        let mut availability_note: Option<String> = None;
        if let Some(prev) = *last_valid_ts {
            let delta_ms = (ts_utc - prev).num_milliseconds();
            if step_ms > 0 && delta_ms > step_ms {
                let missing = delta_ms / step_ms - 1;
                gap_count += 1;
                data_quality = DataQuality::Gap;
                availability_note = Some(format!("missing_bars:{missing}"));
            }
        }

        let period_end = ts_utc + step_dur;
        let timestamps = TimestampSet {
            event_time: Some(ts_utc),
            source_published_at: None,
            received_at,
            available_at: Some(period_end),
            // A closed bar stays valid information forever; its period is valid_from + `period`.
            valid_from: Some(ts_utc),
            valid_to: None,
            source_time_raw: Some(bar.open_time_ms.to_string()),
            recorded_at: None,
        };
        let bar_payload = BarObservation {
            period,
            price_basis: ObservationValue::present(BarPriceBasis::Last),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(bar.open),
            high: ObservationValue::present(bar.high),
            low: ObservationValue::present(bar.low),
            close: ObservationValue::present(bar.close),
            volume: ObservationValue::present(bar.volume),
            volume_kind: ObservationValue::present(VolumeKind::Exchange),
            turnover: ObservationValue::present(bar.quote_volume),
            trade_count: ObservationValue::present(bar.trade_count),
        };
        out_bars.push(Observation {
            listing_id: registration.listing.listing_id.clone(),
            kind: ObservationKind::Bar(bar_payload),
            unit: ObservationValue::present(registration.listing.price_currency.clone()),
            timestamps,
            data_quality,
            availability: None,
            availability_note,
            raw_reference: ObservationValue::present(artifact_id.clone()),
        });
        seen_timestamps.insert(ts_utc);
        *last_valid_ts = Some(ts_utc);
        valid_bars += 1;
    }

    Ok(BinancePageNormalization {
        artifact,
        bars: out_bars,
        quarantine,
        raw_bars_seen: bars.len(),
        valid_bars,
        incomplete_bars_skipped,
        gap_count,
        last_closed_timestamp,
        last_valid_timestamp: *last_valid_ts,
    })
}

#[derive(Debug, Clone)]
pub struct BinanceMarketDataAdapter {
    capability: CapabilityDeclaration,
}

impl Default for BinanceMarketDataAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl BinanceMarketDataAdapter {
    pub fn new() -> Self {
        Self {
            capability: binance_capability_declaration(),
        }
    }
}

impl MarketDataAdapter for BinanceMarketDataAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    /// Reads an offline JSON file formatted as
    /// `{"symbol":"BTCUSDT","interval":"1h","klines":[[open_time,open,high,low,close,volume,close_time,quote_volume,trades],...]}`
    /// (official REST column order). Live paginated backfill runs through the worker job
    /// `backfill_provider_bars` provider `binance`.
    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        let raw_bytes = std::fs::read(&request.source).map_err(|e| {
            DomainError::IoError(format!(
                "failed to read Binance fixture '{}': {e}",
                request.source
            ))
        })?;
        let val: serde_json::Value =
            serde_json::from_slice(&raw_bytes).map_err(|e| DomainError::ParseError {
                source_name: request.source.clone(),
                message: e.to_string(),
            })?;
        let symbol =
            val.get("symbol")
                .and_then(|v| v.as_str())
                .ok_or_else(|| DomainError::ParseError {
                    source_name: request.source.clone(),
                    message: "missing 'symbol' field".to_string(),
                })?;
        let interval = val.get("interval").and_then(|v| v.as_str()).unwrap_or("1h");
        let (timeframe, _, _) = binance_interval_to_timeframe(interval)?;
        let reg = binance_spot_registration(symbol, &val)?;
        let arr = val
            .get("klines")
            .and_then(|v| v.as_array())
            .ok_or_else(|| DomainError::ParseError {
                source_name: request.source.clone(),
                message: "missing 'klines' array".to_string(),
            })?;
        let mut bars = Vec::with_capacity(arr.len());
        for row in arr {
            let bar =
                crate::providers::binance::parser::parse_rest_kline_array(row).map_err(|e| {
                    DomainError::ParseError {
                        source_name: request.source.clone(),
                        message: e,
                    }
                })?;
            bars.push(bar);
        }
        let mut seen = HashSet::new();
        let mut last_ts = None;
        let norm = normalize_and_validate_binance_page(
            &reg,
            &timeframe,
            &request.source,
            "offline_fixture",
            &raw_bytes,
            &bars,
            request.origin_class,
            request.received_at,
            request.received_at,
            &mut seen,
            &mut last_ts,
        )?;
        let canonical_digest_sha256 = norm.artifact.sha256_hex.clone();
        let run_id = format!("binance-local-{}", &canonical_digest_sha256[..16]);
        let provenance = ProvenanceRecord {
            run_id: run_id.clone(),
            pipeline_version: BINANCE_PIPELINE_VERSION.to_string(),
            origin_class: request.origin_class,
            started_at: request.received_at,
            artifact_count: 1,
            canonical_digest_sha256: canonical_digest_sha256.clone(),
            explicit_limitations: self.capability.known_limitations.clone(),
        };
        let report = IntegrityReport {
            run_id,
            pipeline_version: BINANCE_PIPELINE_VERSION.to_string(),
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
            p0a_gate_note: "Binance Spot kline adapter offline fixture load".to_string(),
        };
        Ok(IngestionBatch {
            provenance,
            artifacts: vec![norm.artifact],
            instruments: vec![reg],
            daily_bars: vec![],
            index_bars: vec![],
            corporate_actions: vec![],
            trading_states: vec![],
            observations: norm.bars,
            quarantine: norm.quarantine,
            report,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn bar(open_time_ms: i64, open: Decimal, close: Decimal) -> KlineBar {
        KlineBar {
            open_time_ms,
            open,
            high: open.max(close),
            low: open.min(close),
            close,
            volume: dec!(10),
            close_time_ms: open_time_ms + 3_599_999,
            quote_volume: dec!(1000),
            trade_count: 5,
        }
    }

    fn sym_info(symbol: &str, base: &str, quote: &str) -> serde_json::Value {
        json!({
            "symbol": symbol,
            "status": "TRADING",
            "baseAsset": base,
            "quoteAsset": quote
        })
    }

    #[test]
    fn registration_and_capability_separate_binance_provider_and_venue_from_exness() {
        let reg =
            binance_spot_registration("BTCUSDT", &sym_info("BTCUSDT", "BTC", "USDT")).unwrap();
        assert_eq!(reg.instrument.market_class, MarketClass::Crypto);
        assert_eq!(reg.listing.contract_type, ContractType::Spot);
        assert_eq!(reg.listing.provider_id.as_str(), "binance");
        assert_eq!(reg.listing.venue_id.as_str(), "BINANCE");
        assert_ne!(reg.listing.venue_id.as_str(), "EXNESS_OTC");
        assert_eq!(reg.listing.price_currency.as_str(), "USDT");
        assert_eq!(reg.listing.symbol.as_str(), "BTCUSDT");
        assert_eq!(
            reg.listing.listing_id.as_str(),
            "binance:BINANCE:BTCUSDT:SPOT"
        );
        assert!(binance_spot_registration("BTCUSDT", &json!({})).is_err());
        assert!(binance_spot_registration("", &sym_info("", "BTC", "USDT")).is_err());

        let oneinch =
            binance_spot_registration("1INCHEUR", &sym_info("1INCHEUR", "1INCH", "EUR")).unwrap();
        assert_eq!(oneinch.listing.price_currency.as_str(), "EUR");
        assert_eq!(
            oneinch.instrument.underlying.as_ref().map(|u| u.as_str()),
            Some("1INCH/EUR")
        );

        for field in ["baseAsset", "quoteAsset"] {
            let mut missing = sym_info("BTCUSDT", "BTC", "USDT");
            missing.as_object_mut().unwrap().remove(field);
            let err = binance_spot_registration("BTCUSDT", &missing)
                .unwrap_err()
                .to_string();
            assert!(err.contains("BTCUSDT") && err.contains(field), "{err}");

            let mut empty = sym_info("BTCUSDT", "BTC", "USDT");
            empty[field] = json!("");
            let err = binance_spot_registration("BTCUSDT", &empty)
                .unwrap_err()
                .to_string();
            assert!(err.contains("BTCUSDT") && err.contains(field), "{err}");

            let mut num = sym_info("BTCUSDT", "BTC", "USDT");
            num[field] = json!(42);
            let err = binance_spot_registration("BTCUSDT", &num)
                .unwrap_err()
                .to_string();
            assert!(err.contains("BTCUSDT") && err.contains(field), "{err}");
        }

        let cap = binance_capability_declaration();
        assert_eq!(cap.provider, "binance");
        assert_eq!(cap.venue, "BINANCE");
        assert_eq!(cap.market_classes, vec![MarketClass::Crypto]);
        assert_eq!(cap.bar_price_bases, vec![BarPriceBasis::Last]);
        assert_eq!(
            cap.license_storage.license_status,
            "personal_research_no_redistribution"
        );
    }

    #[test]
    fn normalization_skips_running_bar_and_quarantines_invalid_rows() {
        let reg =
            binance_spot_registration("BTCUSDT", &sym_info("BTCUSDT", "BTC", "USDT")).unwrap();
        let now = utc_from_text("2026-12-22T00:30:00Z").unwrap();
        let t0 = utc_from_text("2026-12-21T22:00:00Z")
            .unwrap()
            .timestamp_millis();
        let t1 = t0 + 3_600_000;
        let t2 = t1 + 3_600_000; // 2026-12-22T00:00Z bar still running at 00:30Z
        let bars = vec![
            bar(t0, dec!(100), dec!(101)),
            bar(t1, dec!(101), dec!(102)),
            bar(t2, dec!(102), dec!(103)),
        ];
        let raw = b"fixture-bytes";
        let mut seen = HashSet::new();
        let mut last = None;
        let out = normalize_and_validate_binance_page(
            &reg,
            "1h",
            "fixture",
            "offline_fixture",
            raw,
            &bars,
            DataOriginClass::SyntheticFixture,
            now,
            now,
            &mut seen,
            &mut last,
        )
        .unwrap();
        // Only the two closed bars are stored; running bar skipped (M4).
        assert_eq!(out.incomplete_bars_skipped, 1);
        assert_eq!(out.valid_bars, 2);
        assert_eq!(out.bars.len(), 2);
        assert!(out.quarantine.is_empty());

        let closed_bad = KlineBar {
            high: dec!(90),
            ..bar(t0 - 3_600_000, dec!(100), dec!(101))
        };
        let mut seen2 = HashSet::new();
        let mut last2 = None;
        let out2 = normalize_and_validate_binance_page(
            &reg,
            "1h",
            "fixture",
            "offline_fixture",
            raw,
            &[closed_bad],
            DataOriginClass::SyntheticFixture,
            now,
            now,
            &mut seen2,
            &mut last2,
        )
        .unwrap();
        assert_eq!(out2.bars.len(), 0);
        assert_eq!(out2.quarantine.len(), 1);
        assert_eq!(
            out2.quarantine[0].reason,
            QuarantineReason::OhlcInvariantViolation
        );
    }

    fn page(bars: &[KlineBar], now: &str) -> BinancePageNormalization {
        let now = utc_from_text(now).unwrap();
        normalize_and_validate_binance_page(
            &binance_spot_registration("SOLUSDT", &sym_info("SOLUSDT", "SOL", "USDT")).unwrap(),
            "1h",
            "fixture",
            "offline_fixture",
            b"raw",
            bars,
            DataOriginClass::SyntheticFixture,
            now,
            now,
            &mut HashSet::new(),
            &mut None,
        )
        .unwrap()
    }

    /// AUD-P0-DATA-06: a closed bar is usable at and after its period end, never before.
    #[test]
    fn closed_binance_bar_is_point_in_time_usable_from_period_end() {
        use aiges_domain::PointInTime;
        let out = page(
            &[bar(1_735_689_600_000, dec!(1), dec!(1))],
            "2026-12-20T00:00:00Z",
        );
        let at = |t: &str| {
            out.bars[0]
                .timestamps
                .point_in_time(utc_from_text(t).unwrap())
        };
        assert_eq!(at("2025-01-01T00:59:59Z"), PointInTime::NotYetAvailable);
        assert_eq!(at("2025-01-01T01:00:00Z"), PointInTime::Available);
        assert_eq!(at("2025-01-01T02:00:00Z"), PointInTime::Available);
    }

    /// AUD-P0-DATA-09: wrong units and off-grid klines are invalid, not "still running".
    #[test]
    fn wrong_unit_and_off_grid_klines_are_quarantined() {
        let t0 = 1_735_689_600_000i64;
        let wrong_unit = KlineBar {
            close_time_ms: (t0 + 3_599_999) * 1000,
            ..bar(t0 * 1000, dec!(1), dec!(1))
        };
        let out = page(
            &[wrong_unit, bar(t0 + 17 * 60_000, dec!(1), dec!(1))],
            "2026-12-20T00:00:00Z",
        );
        assert_eq!((out.bars.len(), out.incomplete_bars_skipped), (0, 0));
        assert_eq!(out.quarantine.len(), 2);
        assert!(out
            .quarantine
            .iter()
            .all(|q| q.reason == QuarantineReason::InvalidTimestamp));
    }

    /// AUD-P0-DATA-02: an early `close_time` never makes a bar final before its period ends.
    #[test]
    fn short_kline_is_not_stored_before_its_period_ends() {
        let short = KlineBar {
            close_time_ms: 1_735_689_600_000 + 60_000,
            ..bar(1_735_689_600_000, dec!(1), dec!(1))
        };
        let out = page(std::slice::from_ref(&short), "2025-01-01T00:30:00Z");
        assert_eq!((out.bars.len(), out.incomplete_bars_skipped), (0, 1));
        assert_eq!(page(&[short], "2025-01-01T01:00:00Z").bars.len(), 1);
    }

    /// AUD-P0-DATA-10 (part): listing dates are unknown, not Binance's launch date.
    #[test]
    fn listing_date_is_not_fabricated() {
        let reg =
            binance_spot_registration("SOLUSDT", &sym_info("SOLUSDT", "SOL", "USDT")).unwrap();
        assert_eq!(reg.listing.valid_from, None);
    }

    #[test]
    fn normalization_labels_gap_and_sets_last_basis_and_available_at_close() {
        let reg =
            binance_spot_registration("ETHUSDT", &sym_info("ETHUSDT", "ETH", "USDT")).unwrap();
        let now = utc_from_text("2026-12-22T10:00:00Z").unwrap();
        let t0 = utc_from_text("2026-12-22T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let bars = vec![
            bar(t0, dec!(3000), dec!(3010)),
            // skip 01:00 bar -> gap
            bar(t0 + 2 * 3_600_000, dec!(3010), dec!(3020)),
        ];
        let mut seen = HashSet::new();
        let mut last = None;
        let out = normalize_and_validate_binance_page(
            &reg,
            "1h",
            "fixture",
            "offline_fixture",
            b"raw",
            &bars,
            DataOriginClass::SyntheticFixture,
            now,
            now,
            &mut seen,
            &mut last,
        )
        .unwrap();
        assert_eq!(out.gap_count, 1);
        assert_eq!(out.bars.len(), 2);
        assert_eq!(out.bars[0].data_quality, DataQuality::Fresh);
        assert_eq!(out.bars[1].data_quality, DataQuality::Gap);
        assert_eq!(
            out.bars[1].availability_note.as_deref(),
            Some("missing_bars:1")
        );
        let ObservationKind::Bar(ref b) = out.bars[0].kind else {
            panic!("expected bar");
        };
        assert_eq!(b.price_basis.as_present(), Some(&BarPriceBasis::Last));
        assert_eq!(b.volume_kind.as_present(), Some(&VolumeKind::Exchange));
        assert_eq!(b.turnover.as_present(), Some(&dec!(1000)));
        assert_eq!(b.trade_count.as_present(), Some(&5));
        let expected_close = utc_from_text("2026-12-22T01:00:00Z").unwrap();
        assert_eq!(out.bars[0].timestamps.available_at, Some(expected_close));
        // Artifact metadata carries the K-9 license label and binance provider.
        assert_eq!(out.artifact.provider, "binance");
        assert!(out
            .artifact
            .limitations
            .iter()
            .any(|l| l == "personal_research_no_redistribution"));
        assert!(out.artifact.file_name.contains("fixture"));
        let _ = json!({});
    }
    fn exchange_info_with_filters(symbol: &str, base: &str, quote: &str) -> serde_json::Value {
        json!({
            "symbols": [{
                "symbol": symbol,
                "status": "TRADING",
                "baseAsset": base,
                "quoteAsset": quote,
                "filters": [
                    {"filterType": "PRICE_FILTER", "tickSize": "0.01000000"},
                    {"filterType": "LOT_SIZE", "minQty": "0.00010000", "maxQty": "9000.00000000", "stepSize": "0.00010000"},
                    {"filterType": "NOTIONAL", "minNotional": "5.00000000"}
                ]
            }]
        })
    }

    #[test]
    fn p0a07_binance_profile_fields_extract_and_fail_closed() {
        let info = exchange_info_with_filters("BTCUSDT", "BTC", "USDT");
        let fields = extract_binance_symbol_profile_fields(&info, "BTCUSDT").unwrap();
        assert_eq!(fields.tick_size, dec!(0.01));
        assert_eq!(fields.lot_min, dec!(0.0001));
        assert_eq!(fields.lot_max, dec!(9000));
        assert_eq!(fields.lot_step, dec!(0.0001));
        assert_eq!(fields.min_notional, dec!(5));

        let observed = utc_from_text("2026-12-30T02:05:25Z").unwrap();
        let recorded = utc_from_text("2026-12-30T02:06:00Z").unwrap();
        let validity = ProfileValidity {
            valid_from: utc_from_text("2019-01-01T00:00:00Z").unwrap(),
            valid_to: None,
        };
        let profile =
            binance_spot_profile_from_exchange_info("BTCUSDT", &info, observed, recorded, validity)
                .unwrap();
        assert_eq!(profile.listing_id.as_str(), "binance:BINANCE:BTCUSDT:SPOT");
        assert_eq!(profile.contract_size, dec!(1));
        assert_eq!(profile.lot_min, dec!(0.0001));
        assert_eq!(profile.min_notional, Some(dec!(5)));
        assert_eq!(profile.point_digits, None);
        assert_eq!(profile.tick_tiers[0].tick_size, dec!(0.01));
        assert_eq!(
            profile.origin_mode,
            ProfileOriginMode::RetrospectiveStaticAssumption
        );

        let mut no_price_filter = info.clone();
        no_price_filter["symbols"][0]["filters"]
            .as_array_mut()
            .unwrap()
            .retain(|f| f["filterType"] != "PRICE_FILTER");
        let err = extract_binance_symbol_profile_fields(&no_price_filter, "BTCUSDT").unwrap_err();
        assert!(err.to_string().contains("PRICE_FILTER"), "{err}");

        let mut no_lot_size = info.clone();
        no_lot_size["symbols"][0]["filters"]
            .as_array_mut()
            .unwrap()
            .retain(|f| f["filterType"] != "LOT_SIZE");
        assert!(extract_binance_symbol_profile_fields(&no_lot_size, "BTCUSDT").is_err());

        let mut no_notional = info.clone();
        no_notional["symbols"][0]["filters"]
            .as_array_mut()
            .unwrap()
            .retain(|f| f["filterType"] != "NOTIONAL");
        assert!(extract_binance_symbol_profile_fields(&no_notional, "BTCUSDT").is_err());

        let mut zero_tick = info.clone();
        zero_tick["symbols"][0]["filters"][0]["tickSize"] = json!("0");
        assert!(extract_binance_symbol_profile_fields(&zero_tick, "BTCUSDT").is_err());

        let mut bad_grid = info;
        bad_grid["symbols"][0]["filters"][1]["minQty"] = json!("0.00015");
        assert!(extract_binance_symbol_profile_fields(&bad_grid, "BTCUSDT").is_err());
    }
}
