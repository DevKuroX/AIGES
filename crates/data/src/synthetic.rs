//! Deterministic synthetic fixture adapter (T0-17, G-18).
//!
//! This adapter implements [`MarketDataAdapter`] without touching any real provider
//! file: it generates a seeded, in-memory synthetic raw artifact and pushes it through
//! the same normalization/validation boundary as production ingestion. Every record is
//! explicitly labeled [`DataOriginClass::SyntheticFixture`] and the adapter refuses any
//! other origin class, so synthetic data can never be mislabeled as official or forward
//! recorded market data.
//!
//! The fixture intentionally contains, at minimum:
//! - one setup that fills and reaches take profit (`SYTP`),
//! - one setup that fills and hits the stop loss (`SYSL`),
//! - one setup whose limit entry is never reached (`SYUF`),
//! - one non-FRESH (`STALE`) decision bar (`SYNF`),
//! - one unverified zero-trade bar (`SYZT`),
//! - one OHLC-invariant-violating row (`SYBD`) that must be quarantined fail-closed.

use std::collections::BTreeMap;

use aiges_domain::{
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CorporateActionEvent, CurrencyCode,
    DailyBar, DataOriginClass, DataQuality, Decimal, DomainError, DomainResult, ExternalId,
    IndexBar, InstrumentRegistration, IntegrityReport, Isin, Listing, ListingId, MarketClass,
    Observation, PriceAdjustmentBasis, PriceSemantic, ProvenanceRecord, ProviderId,
    QuarantineRecord, RawArtifact, Symbol, TimestampSet, TradingStateEvent, VenueId, VenueSegment,
    AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use sha2::{Digest, Sha256};

use crate::adapter::{
    AdapterObservationKind, AvailabilityCapability, BarFieldCapability, CapabilityDeclaration,
    CapabilitySupport, HistoricalDepthCapability, HistoricalRequest, LicenseStorageCapability,
    MarketDataAdapter, RateLimitCapability, TimestampCapability,
};
use crate::pipeline::{compute_canonical_digest, IngestionBatch};
use crate::validator::{validate_and_merge_identities, validate_daily_bars, validate_index_bars};

pub const SYNTHETIC_ADAPTER_ID: &str = "synthetic-fixture-adapter-v0.1.0";
pub const SYNTHETIC_PROVIDER: &str = "AIGES_SYNTHETIC_FIXTURE";
pub const SYNTHETIC_VENUE: &str = "SYNTH";
pub const SYNTHETIC_SOURCE_PRODUCT: &str = "synthetic_equity_eod_fixture";
pub const SYNTHETIC_SCHEMA_VERSION: &str = "synthetic-fixture-v1";
pub const SYNTHETIC_PIPELINE_VERSION: &str = "aiges-synthetic-fixture-v0.1.0";
pub const DEFAULT_SYNTHETIC_SEED: u64 = 0x4149_4745_5300_0017;
pub const SYNTHETIC_DECISION_DATE_TEXT: &str = "2026-02-27";

pub const SYNTHETIC_TICKER_TAKE_PROFIT: &str = "SYTP";
pub const SYNTHETIC_TICKER_STOP_LOSS: &str = "SYSL";
pub const SYNTHETIC_TICKER_UNFILLED: &str = "SYUF";
pub const SYNTHETIC_TICKER_NON_FRESH: &str = "SYNF";
pub const SYNTHETIC_TICKER_ZERO_TRADE: &str = "SYZT";
pub const SYNTHETIC_TICKER_INVALID: &str = "SYBD";

// Day-8 close raised from 36_500 to 37_400 (T0-13/G-11) so the structural
// take-profit (prior 9-bar swing high) still clears min_net_rr for the TP/SL/
// unfilled scenarios; pullback stays inside the [1.5%, 8.0%] setup band.
const HISTORY_CLOSES: [i64; 10] = [
    33_000, 33_200, 33_500, 34_000, 34_500, 35_000, 35_500, 37_400, 35_700, 35_000,
];
const HISTORY_RANGE: i64 = 600;
const ROW_VOLUME: i64 = 5_000_000;
const ROW_FREQUENCY: i64 = 5_000;

/// Deterministic splitmix64 generator used only to derive the fixture scale and to
/// prove that data generation is seeded (same seed -> identical bytes and digest).
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Synthetic equity row in the generated raw artifact.
#[derive(Debug, Clone)]
struct EquityRow {
    ticker: &'static str,
    isin: &'static str,
    trade_date: NaiveDate,
    open: Option<i64>,
    high: Option<i64>,
    low: Option<i64>,
    close: i64,
    prev_close: Option<i64>,
    volume: Option<i64>,
    value: Option<i64>,
    frequency: Option<i64>,
    bid: Option<i64>,
    offer: Option<i64>,
    declared_quality: DataQuality,
    availability_note: Option<&'static str>,
}

struct SyntheticIndexRow {
    trade_date: NaiveDate,
    close: i64,
    prev_close: i64,
}

struct SyntheticFixture {
    file_name: String,
    artifact: RawArtifact,
    equity_rows: Vec<EquityRow>,
    instruments: Vec<InstrumentRegistration>,
    index_rows: Vec<SyntheticIndexRow>,
}

/// The fixed decision date of the synthetic fixture (a Friday trading day).
pub fn synthetic_decision_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 2, 27).expect("valid fixed synthetic decision date")
}

fn history_dates() -> Vec<NaiveDate> {
    let mut dates = Vec::with_capacity(10);
    let mut day = NaiveDate::from_ymd_opt(2026, 2, 16).expect("valid fixed synthetic start date");
    while dates.len() < 10 {
        if !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            dates.push(day);
        }
        day += Duration::days(1);
    }
    dates
}

fn future_dates() -> Vec<NaiveDate> {
    let mut dates = Vec::with_capacity(5);
    let mut day = synthetic_decision_date() + Duration::days(1);
    while dates.len() < 5 {
        if !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            dates.push(day);
        }
        day += Duration::days(1);
    }
    dates
}

fn round_to_tick(price: i64, tick: i64) -> i64 {
    ((price + tick / 2) / tick) * tick
}

fn scale_price(raw: i64, scale_pct: i64) -> i64 {
    round_to_tick(raw * scale_pct / 100, 25)
}

fn pct_price(base: i64, pct: i64) -> i64 {
    round_to_tick(base * pct / 100, 25)
}

fn ticker_isin(index: usize) -> &'static str {
    const ISINS: [&str; 6] = [
        "ZZ0000000001",
        "ZZ0000000002",
        "ZZ0000000003",
        "ZZ0000000004",
        "ZZ0000000005",
        "ZZ0000000006",
    ];
    ISINS[index]
}

fn fresh_history_row(
    ticker: &'static str,
    isin: &'static str,
    trade_date: NaiveDate,
    raw_close: i64,
    raw_prev_close: i64,
    scale_pct: i64,
    declared_quality: DataQuality,
) -> EquityRow {
    let close = scale_price(raw_close, scale_pct);
    let volume = ROW_VOLUME;
    EquityRow {
        ticker,
        isin,
        trade_date,
        open: Some(close),
        high: Some(scale_price(raw_close + HISTORY_RANGE, scale_pct)),
        low: Some(scale_price(raw_close - HISTORY_RANGE, scale_pct)),
        close,
        prev_close: Some(scale_price(raw_prev_close, scale_pct)),
        volume: Some(volume),
        value: Some(close * volume),
        frequency: Some(ROW_FREQUENCY),
        bid: Some(close),
        offer: Some(close + 25),
        declared_quality,
        availability_note: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn future_row(
    ticker: &'static str,
    isin: &'static str,
    trade_date: NaiveDate,
    base: i64,
    prev_close: i64,
    open_pct: i64,
    high_pct: i64,
    low_pct: i64,
    close_pct: i64,
) -> EquityRow {
    let close = pct_price(base, close_pct);
    let volume = ROW_VOLUME;
    EquityRow {
        ticker,
        isin,
        trade_date,
        open: Some(pct_price(base, open_pct)),
        high: Some(pct_price(base, high_pct)),
        low: Some(pct_price(base, low_pct)),
        close,
        prev_close: Some(prev_close),
        volume: Some(volume),
        value: Some(close * volume),
        frequency: Some(ROW_FREQUENCY),
        bid: Some(close),
        offer: Some(close + 25),
        declared_quality: DataQuality::Fresh,
        availability_note: None,
    }
}

fn build_history(
    rows: &mut Vec<EquityRow>,
    ticker: &'static str,
    isin: &'static str,
    closes: &[i64],
    scale_pct: i64,
    last_quality: DataQuality,
) {
    let dates = history_dates();
    for (i, &raw_close) in closes.iter().enumerate() {
        let raw_prev = if i == 0 { raw_close } else { closes[i - 1] };
        let quality = if i + 1 == closes.len() {
            last_quality
        } else {
            DataQuality::Fresh
        };
        rows.push(fresh_history_row(
            ticker, isin, dates[i], raw_close, raw_prev, scale_pct, quality,
        ));
    }
}

fn build_fixture(
    seed: u64,
    origin_class: DataOriginClass,
    received_at: DateTime<Utc>,
) -> DomainResult<SyntheticFixture> {
    let mut rng = SplitMix64::new(seed);
    // Deterministic scale in [100%, 110%] keeps every scenario outcome inside its
    // structural margins while still making the seeded generator observable.
    let scale_pct = 100 + (rng.next_u64() % 11) as i64;
    let dates = history_dates();
    let futures = future_dates();

    let mut rows: Vec<EquityRow> = Vec::new();

    // 1. Invalid OHLC row -> must be quarantined fail-closed.
    let invalid_isin = ticker_isin(0);
    rows.push(EquityRow {
        ticker: SYNTHETIC_TICKER_INVALID,
        isin: invalid_isin,
        trade_date: synthetic_decision_date(),
        open: Some(scale_price(34_000, scale_pct)),
        high: Some(scale_price(33_000, scale_pct)),
        low: Some(scale_price(35_000, scale_pct)),
        close: scale_price(34_000, scale_pct),
        prev_close: Some(scale_price(34_000, scale_pct)),
        volume: Some(1_000),
        value: Some(scale_price(34_000, scale_pct) * 1_000),
        frequency: Some(1),
        bid: None,
        offer: None,
        declared_quality: DataQuality::Fresh,
        availability_note: None,
    });

    // 2. Non-FRESH (STALE) decision bar -> research/event fail closed.
    let non_fresh_isin = ticker_isin(1);
    build_history(
        &mut rows,
        SYNTHETIC_TICKER_NON_FRESH,
        non_fresh_isin,
        &HISTORY_CLOSES,
        scale_pct,
        DataQuality::Stale,
    );

    // 3. Shared signal history for TP / SL / unfilled scenarios.
    let signal_closes = HISTORY_CLOSES;
    let signal_isins = [
        (SYNTHETIC_TICKER_STOP_LOSS, ticker_isin(2)),
        (SYNTHETIC_TICKER_TAKE_PROFIT, ticker_isin(3)),
        (SYNTHETIC_TICKER_UNFILLED, ticker_isin(4)),
    ];
    for (ticker, isin) in signal_isins {
        build_history(
            &mut rows,
            ticker,
            isin,
            &signal_closes,
            scale_pct,
            DataQuality::Fresh,
        );
    }
    let base = scale_price(
        *HISTORY_CLOSES.last().expect("non-empty history"),
        scale_pct,
    );

    // 3a. TP scenario: fills on F1, reaches TP on F2.
    let tp_isin = ticker_isin(3);
    let tp_specs: [(i64, i64, i64, i64); 5] = [
        (100, 102, 99, 101),
        (101, 112, 100, 105),
        (104, 105, 103, 104),
        (104, 105, 103, 104),
        (104, 105, 103, 104),
    ];
    let mut prev = base;
    for (i, &(o, h, l, c)) in tp_specs.iter().enumerate() {
        let row = future_row(
            SYNTHETIC_TICKER_TAKE_PROFIT,
            tp_isin,
            futures[i],
            base,
            prev,
            o,
            h,
            l,
            c,
        );
        prev = row.close;
        rows.push(row);
    }

    // 3b. SL scenario: fills on F1, hits SL on F2.
    let sl_isin = ticker_isin(2);
    let sl_specs: [(i64, i64, i64, i64); 5] = [
        (100, 101, 99, 100),
        (100, 102, 94, 97),
        (98, 100, 96, 98),
        (98, 99, 97, 98),
        (98, 99, 97, 98),
    ];
    let mut prev = base;
    for (i, &(o, h, l, c)) in sl_specs.iter().enumerate() {
        let row = future_row(
            SYNTHETIC_TICKER_STOP_LOSS,
            sl_isin,
            futures[i],
            base,
            prev,
            o,
            h,
            l,
            c,
        );
        prev = row.close;
        rows.push(row);
    }

    // 3c. Unfilled scenario: future lows never reach the limit entry zone.
    let uf_isin = ticker_isin(4);
    let uf_specs: [(i64, i64, i64, i64); 5] = [
        (102, 103, 101, 102),
        (102, 103, 101, 102),
        (102, 103, 101, 102),
        (102, 103, 101, 102),
        (102, 103, 101, 102),
    ];
    let mut prev = base;
    for (i, &(o, h, l, c)) in uf_specs.iter().enumerate() {
        let row = future_row(
            SYNTHETIC_TICKER_UNFILLED,
            uf_isin,
            futures[i],
            base,
            prev,
            o,
            h,
            l,
            c,
        );
        prev = row.close;
        rows.push(row);
    }

    // 4. Unverified zero-trade decision bar -> research/event fail closed.
    let zero_trade_isin = ticker_isin(5);
    let zero_trade_closes = &HISTORY_CLOSES[..9];
    build_history(
        &mut rows,
        SYNTHETIC_TICKER_ZERO_TRADE,
        zero_trade_isin,
        zero_trade_closes,
        scale_pct,
        DataQuality::Fresh,
    );
    let zero_prev = scale_price(*zero_trade_closes.last().expect("non-empty"), scale_pct);
    rows.push(EquityRow {
        ticker: SYNTHETIC_TICKER_ZERO_TRADE,
        isin: zero_trade_isin,
        trade_date: synthetic_decision_date(),
        open: None,
        high: Some(0),
        low: Some(0),
        close: zero_prev,
        prev_close: Some(zero_prev),
        volume: Some(0),
        value: Some(0),
        frequency: Some(0),
        bid: None,
        offer: None,
        declared_quality: DataQuality::Fresh,
        availability_note: Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE),
    });

    // Deterministic row order independent of construction order.
    rows.sort_by(|a, b| (a.ticker, a.trade_date).cmp(&(b.ticker, b.trade_date)));

    // Index bars: IHSG-like uptrend so research regime is constructive.
    let mut index_rows = Vec::new();
    for (i, &date) in dates.iter().enumerate() {
        let close = 6_000 + (i as i64) * 20;
        let prev_close = if i == 0 {
            close
        } else {
            6_000 + ((i - 1) as i64) * 20
        };
        index_rows.push(SyntheticIndexRow {
            trade_date: date,
            close,
            prev_close,
        });
    }

    let file_name = format!("synthetic_fixture_seed_{seed}.csv");
    let artifact_text = render_artifact_text(seed, scale_pct, &rows, &index_rows);
    let artifact_bytes = artifact_text.as_bytes();
    let sha = sha256_bytes(artifact_bytes);
    let artifact = RawArtifact {
        artifact_id: format!("synthetic:{}:{}", SYNTHETIC_SOURCE_PRODUCT, &sha[..16]),
        provider: SYNTHETIC_PROVIDER.to_string(),
        source_product: SYNTHETIC_SOURCE_PRODUCT.to_string(),
        file_name: file_name.clone(),
        file_size_bytes: artifact_bytes.len() as u64,
        sha256_hex: sha,
        origin_class,
        schema_version: SYNTHETIC_SCHEMA_VERSION.to_string(),
        received_at,
        limitations: synthetic_limitations(),
    };

    let ticker_specs = [
        (SYNTHETIC_TICKER_INVALID, ticker_isin(0)),
        (SYNTHETIC_TICKER_NON_FRESH, ticker_isin(1)),
        (SYNTHETIC_TICKER_STOP_LOSS, ticker_isin(2)),
        (SYNTHETIC_TICKER_TAKE_PROFIT, ticker_isin(3)),
        (SYNTHETIC_TICKER_UNFILLED, ticker_isin(4)),
        (SYNTHETIC_TICKER_ZERO_TRADE, ticker_isin(5)),
    ];
    let mut instruments = Vec::with_capacity(ticker_specs.len());
    for (ticker, isin) in ticker_specs {
        instruments.push(build_instrument(ticker, isin)?);
    }

    Ok(SyntheticFixture {
        file_name,
        artifact,
        equity_rows: rows,
        instruments,
        index_rows,
    })
}

fn synthetic_limitations() -> Vec<String> {
    vec![
        "Synthetic deterministic fixture generated in-process; contains NO real provider or exchange data.".to_string(),
        "Models STALE and unverified zero-trade rows plus a quarantined OHLC violation for fail-closed testing only.".to_string(),
        "Not evidence for P0-A gate, historical backfill depth, or predictive edge.".to_string(),
    ]
}

fn opt_num(value: Option<i64>) -> String {
    value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn render_artifact_text(
    seed: u64,
    scale_pct: i64,
    rows: &[EquityRow],
    index_rows: &[SyntheticIndexRow],
) -> String {
    let mut text = String::new();
    text.push_str("# aiges synthetic fixture (NOT real market data)\n");
    text.push_str(&format!("# seed={seed}\n"));
    text.push_str(&format!("# scale_pct={scale_pct}\n"));
    text.push_str(&format!(
        "# origin_class={}\n",
        DataOriginClass::SyntheticFixture.as_str()
    ));
    text.push_str(
        "kind|ticker|trade_date|open|high|low|close|prev_close|volume|value|frequency|bid|offer|declared_quality|availability_note\n",
    );
    for row in rows {
        text.push_str(&format!(
            "EQ|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            row.ticker,
            row.trade_date,
            opt_num(row.open),
            opt_num(row.high),
            opt_num(row.low),
            row.close,
            opt_num(row.prev_close),
            opt_num(row.volume),
            opt_num(row.value),
            opt_num(row.frequency),
            opt_num(row.bid),
            opt_num(row.offer),
            row.declared_quality.as_str(),
            row.availability_note.unwrap_or("")
        ));
    }
    for row in index_rows {
        text.push_str(&format!(
            "IX|Composite Index|{}|null|{}|{}|{}|{}|0|0|0|null|null|FRESH|\n",
            row.trade_date,
            row.close + 30,
            row.close - 30,
            row.close,
            row.prev_close
        ));
    }
    text
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn listing_id_for(ticker: &str) -> DomainResult<ListingId> {
    ListingId::new(&format!("synthetic:SYNTH:{}:MB", ticker))
}

fn build_instrument(ticker: &str, isin: &str) -> DomainResult<InstrumentRegistration> {
    let symbol = Symbol::new(ticker)?;
    let listing_id = listing_id_for(ticker)?;
    let canonical_instrument_id =
        CanonicalInstrumentId::new(&format!("synthetic:SYNTH:{}", ticker))?;
    let venue_id = VenueId::new(SYNTHETIC_VENUE)?;
    let provider_id = ProviderId::new("aiges_synthetic_fixture")?;
    let currency = CurrencyCode::new("IDR")?;
    let segment = VenueSegment::new("MB")?;
    Ok(InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: canonical_instrument_id.clone(),
            market_class: MarketClass::Equity,
            underlying: None,
            external_ids: vec![ExternalId::Isin(Isin::new(isin)?)],
        },
        listing: Listing {
            listing_id,
            canonical_instrument_id,
            venue_id,
            provider_id,
            symbol,
            segment: Some(segment),
            price_currency: currency.clone(),
            settlement_currency: currency,
            contract_type: ContractType::Spot,
            valid_from: None,
            valid_to: None,
        },
        name: Some(format!("Synthetic Fixture {ticker}")),
        equity: None,
        delisting_or_maturity_date: None,
        source_product: SYNTHETIC_SOURCE_PRODUCT.to_string(),
    })
}

fn build_bar(
    row: &EquityRow,
    received_at: DateTime<Utc>,
    source_file: &str,
) -> DomainResult<DailyBar> {
    let symbol = Symbol::new(row.ticker)?;
    let listing_id = listing_id_for(row.ticker)?;
    Ok(DailyBar {
        listing_id,
        symbol,
        isin: Some(Isin::new(row.isin)?),
        segment: VenueSegment::new("MB")?,
        trade_date: row.trade_date,
        prev_close: row.prev_close.map(Decimal::from),
        open: row.open.map(Decimal::from),
        high: row.high.map(Decimal::from),
        low: row.low.map(Decimal::from),
        close: Decimal::from(row.close),
        change: row.prev_close.map(|p| Decimal::from(row.close - p)),
        volume: row.volume,
        value: row.value.map(Decimal::from),
        frequency: row.frequency,
        offer: row.offer.map(Decimal::from),
        offer_volume: row.offer.map(|_| 100_000),
        bid: row.bid.map(Decimal::from),
        bid_volume: row.bid.map(|_| 100_000),
        remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
        availability: None,
        availability_note: row.availability_note.map(str::to_string),
        data_quality: row.declared_quality,
        source_product: SYNTHETIC_SOURCE_PRODUCT.to_string(),
        source_file: source_file.to_string(),
        timestamps: TimestampSet::received(received_at),
    })
}

fn build_index_bars(
    rows: &[SyntheticIndexRow],
    received_at: DateTime<Utc>,
    source_file: &str,
) -> DomainResult<Vec<IndexBar>> {
    let listing_id = ListingId::new("synthetic:SYNTH:COMPOSITE:INDEX")?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let volume = 1_000_000;
        out.push(IndexBar {
            listing_id: listing_id.clone(),
            index_name: "Composite Index".to_string(),
            trade_date: row.trade_date,
            prev_close: Some(Decimal::from(row.prev_close)),
            open: Some(Decimal::from(row.close)),
            high: Some(Decimal::from(row.close + 30)),
            low: Some(Decimal::from(row.close - 30)),
            close: Decimal::from(row.close),
            change: Some(Decimal::from(row.close - row.prev_close)),
            constituent_count: None,
            volume: Some(volume),
            value: Some(Decimal::from(row.close * volume)),
            frequency: Some(1_000),
            market_cap: None,
            source_product: SYNTHETIC_SOURCE_PRODUCT.to_string(),
            source_file: source_file.to_string(),
            timestamps: TimestampSet::received(received_at),
        });
    }
    Ok(out)
}

/// Runs the synthetic fixture through the same fail-closed normalization boundary
/// as production ingestion (validation, deterministic sorting, observations, canonical
/// digest, provenance, integrity report). Excludes wall-clock `received_at` from the
/// canonical digest so replaying the same seed yields the same digest.
pub(crate) fn run_synthetic_ingestion(
    seed: u64,
    origin_class: DataOriginClass,
    received_at: DateTime<Utc>,
) -> DomainResult<IngestionBatch> {
    if origin_class != DataOriginClass::SyntheticFixture {
        return Err(DomainError::ValidationError(format!(
            "synthetic fixture ingestion requires origin_class synthetic_fixture, got {}",
            origin_class.as_str()
        )));
    }
    let fixture = build_fixture(seed, origin_class, received_at)?;

    let mut raw_bars = Vec::with_capacity(fixture.equity_rows.len());
    let mut declared_quality: BTreeMap<(String, NaiveDate), DataQuality> = BTreeMap::new();
    for row in &fixture.equity_rows {
        if row.declared_quality != DataQuality::Fresh {
            declared_quality.insert(
                (row.ticker.to_string(), row.trade_date),
                row.declared_quality,
            );
        }
        raw_bars.push(build_bar(row, received_at, &fixture.file_name)?);
    }
    let raw_index_bars = build_index_bars(&fixture.index_rows, received_at, &fixture.file_name)?;

    let mut quarantine: Vec<QuarantineRecord> = Vec::new();

    // 1. Fail-closed validation of daily bars; invalid rows are quarantined, never emitted.
    let validated = validate_daily_bars(raw_bars);
    let mut daily_bars = validated.valid;
    quarantine.extend(validated.quarantine);
    // The validator marks every valid row FRESH. The synthetic fixture models an
    // upstream-declared STALE record, so its declared quality is restored explicitly.
    for bar in &mut daily_bars {
        if let Some(&quality) =
            declared_quality.get(&(bar.symbol.as_str().to_string(), bar.trade_date))
        {
            bar.data_quality = quality;
        }
    }

    // 2. Validate identities and index bars.
    let (instruments, mut id_quarantine) =
        validate_and_merge_identities(fixture.instruments.clone());
    quarantine.append(&mut id_quarantine);
    let (mut index_bars, mut ix_quarantine) = validate_index_bars(raw_index_bars);
    quarantine.append(&mut ix_quarantine);

    // 3. Deterministic sorting across all outputs (same keys as BEI pipeline).
    daily_bars.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.trade_date,
            a.segment.as_str(),
            a.symbol.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.trade_date,
                b.segment.as_str(),
                b.symbol.as_str(),
            ))
    });
    index_bars.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.trade_date,
            a.index_name.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.trade_date,
                b.index_name.as_str(),
            ))
    });
    quarantine.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.source_file.as_str(),
            a.record_locator.as_str(),
            a.reason.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.source_file.as_str(),
                b.record_locator.as_str(),
                b.reason.as_str(),
            ))
    });

    let observations: Vec<Observation> = daily_bars.iter().map(Observation::from).collect();
    let artifacts = vec![fixture.artifact.clone()];
    let corporate_actions: Vec<CorporateActionEvent> = Vec::new();
    let trading_states: Vec<TradingStateEvent> = Vec::new();

    // 4. Deterministic canonical digest (excludes wall-clock `received_at`).
    let canonical_digest_sha256 = compute_canonical_digest(
        SYNTHETIC_PIPELINE_VERSION,
        &artifacts,
        &instruments,
        &daily_bars,
        &index_bars,
        &corporate_actions,
        &trading_states,
        &quarantine,
    );

    let explicit_limitations = synthetic_limitations();
    let instruments_with_verified_isin = instruments.iter().filter(|i| i.isin().is_some()).count();
    let instruments_without_isin = instruments.len() - instruments_with_verified_isin;
    let daily_bars_with_open = daily_bars.iter().filter(|b| b.open.is_some()).count();
    let daily_bars_missing_open = daily_bars.len() - daily_bars_with_open;
    let daily_bars_unverified_zero_trade = daily_bars
        .iter()
        .filter(|b| b.is_unverified_zero_trade())
        .count();

    let mut quarantine_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    for q in &quarantine {
        *quarantine_by_reason
            .entry(q.reason.as_str().to_string())
            .or_insert(0) += 1;
    }

    let run_id = format!("run-{}", &canonical_digest_sha256[..16]);
    let provenance = ProvenanceRecord {
        run_id: run_id.clone(),
        pipeline_version: SYNTHETIC_PIPELINE_VERSION.to_string(),
        origin_class,
        started_at: received_at,
        artifact_count: artifacts.len(),
        canonical_digest_sha256: canonical_digest_sha256.clone(),
        explicit_limitations: explicit_limitations.clone(),
    };

    let report = IntegrityReport {
        run_id,
        pipeline_version: SYNTHETIC_PIPELINE_VERSION.to_string(),
        origin_class,
        canonical_digest_sha256,
        artifacts_ingested: artifacts.len(),
        instruments_total: instruments.len(),
        instruments_with_verified_isin,
        instruments_without_isin,
        daily_bars_valid: daily_bars.len(),
        daily_bars_missing_open,
        daily_bars_with_open,
        daily_bars_unverified_zero_trade,
        index_bars_valid: index_bars.len(),
        corporate_actions_valid: 0,
        corporate_actions_post_ex_revisions: 0,
        trading_state_events_valid: 0,
        quarantine_total: quarantine.len(),
        quarantine_by_reason,
        explicit_limitations,
        p0a_gate_note: "SYNTHETIC FIXTURE (origin_class=synthetic_fixture): not real market data; proves pipeline mechanics only, NOT P0-A gate evidence or predictive edge.".to_string(),
    };

    Ok(IngestionBatch {
        provenance,
        artifacts,
        instruments,
        daily_bars,
        observations,
        index_bars,
        corporate_actions,
        trading_states,
        quarantine,
        report,
    })
}

/// Deterministic synthetic fixture adapter implementing [`MarketDataAdapter`].
///
/// It never reads provider files and refuses to run under any origin class other
/// than [`DataOriginClass::SyntheticFixture`].
#[derive(Debug, Clone)]
pub struct SyntheticMarketDataAdapter {
    seed: u64,
    capability: CapabilityDeclaration,
}

impl Default for SyntheticMarketDataAdapter {
    fn default() -> Self {
        Self::new(DEFAULT_SYNTHETIC_SEED)
    }
}

impl SyntheticMarketDataAdapter {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            capability: synthetic_capability_declaration(),
        }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }
}

impl MarketDataAdapter for SyntheticMarketDataAdapter {
    fn adapter_id(&self) -> &str {
        &self.capability.adapter_id
    }

    fn capability(&self) -> &CapabilityDeclaration {
        &self.capability
    }

    fn fetch_historical(&self, request: &HistoricalRequest) -> DomainResult<IngestionBatch> {
        if request.origin_class != DataOriginClass::SyntheticFixture {
            return Err(DomainError::ValidationError(format!(
                "synthetic fixture adapter only accepts origin_class synthetic_fixture, got {}",
                request.origin_class.as_str()
            )));
        }
        if request.source.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "synthetic fixture request source must not be empty".to_string(),
            ));
        }
        run_synthetic_ingestion(self.seed, request.origin_class, request.received_at)
    }
}

fn synthetic_capability_declaration() -> CapabilityDeclaration {
    CapabilityDeclaration {
        adapter_id: SYNTHETIC_ADAPTER_ID.to_string(),
        provider: SYNTHETIC_PROVIDER.to_string(),
        venue: SYNTHETIC_VENUE.to_string(),
        market_classes: vec![MarketClass::Equity, MarketClass::Index],
        supported_source_products: vec![SYNTHETIC_SOURCE_PRODUCT.to_string()],
        identity_fields: vec![
            "listing_id".to_string(),
            "canonical_instrument_id".to_string(),
            "symbol".to_string(),
            "venue_segment".to_string(),
            "isin".to_string(),
        ],
        observation_kinds: vec![AdapterObservationKind::Bar],
        legacy_event_outputs: vec![],
        price_semantics: vec![PriceSemantic::Last],
        bar_price_bases: vec![aiges_domain::BarPriceBasis::Last],
        bar_fields: BarFieldCapability {
            prev_close: CapabilitySupport::Full,
            open: CapabilitySupport::Full,
            high: CapabilitySupport::Full,
            low: CapabilitySupport::Full,
            close: CapabilitySupport::Full,
            volume: CapabilitySupport::Full,
            turnover: CapabilitySupport::Full,
            trade_count: CapabilitySupport::Full,
            bid: CapabilitySupport::Full,
            offer: CapabilitySupport::Full,
            isin: CapabilitySupport::Full,
        },
        units: vec!["IDR".to_string()],
        timestamps: TimestampCapability {
            supported_fields: vec!["trade_date".to_string(), "received_at".to_string()],
            exchange_timestamp_available: false,
            source_published_at_available: false,
            available_at_available: false,
            notes: vec![
                "Synthetic fixture rows carry a trading date plus ingestion received_at; no exchange timestamp or publication instant is modeled.".to_string(),
            ],
        },
        availability: AvailabilityCapability {
            computes_market_availability: false,
            carries_availability_notes: true,
            trading_state_events_supported: false,
            notes: vec![
                "Synthetic fixture carries one unverified zero-trade availability note; Market Clock availability stays None.".to_string(),
            ],
        },
        historical_depth: HistoricalDepthCapability {
            sample_only: true,
            notes: vec![
                "Synthetic deterministic fixture (10 history days + 5 future days) for pipeline mechanics only.".to_string(),
            ],
        },
        license_storage: LicenseStorageCapability {
            license_status: "synthetic_test_fixture_not_provider_data".to_string(),
            storage_scope: "in_memory_or_local_sqlite_test_only".to_string(),
            redistribution: "test_only".to_string(),
            notes: vec![
                "No real provider or exchange data is read, stored, or redistributed by this adapter.".to_string(),
            ],
        },
        rate_limit: RateLimitCapability {
            network_access: false,
            requests_per_minute: None,
            notes: vec![
                "Adapter generates data in-process; no network path or rate limit exists.".to_string(),
            ],
        },
        known_limitations: vec![
            "Synthetic deterministic fixture generated in-process; contains NO real provider or exchange data.".to_string(),
            "Models STALE and unverified zero-trade rows plus a quarantined OHLC violation for fail-closed testing only.".to_string(),
            "Not suitable for statistical inference, backtesting evidence, or P0-A gate evidence.".to_string(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::CapabilityRequirement;
    use aiges_domain::{utc_from_text, QuarantineReason};

    fn request(received_at: &str, origin_class: DataOriginClass) -> HistoricalRequest {
        HistoricalRequest {
            source: "synthetic_fixture".to_string(),
            origin_class,
            received_at: utc_from_text(received_at).unwrap(),
        }
    }

    #[test]
    fn synthetic_adapter_declares_capabilities_and_rejects_non_synthetic_origin() {
        let adapter = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED);
        let capability = adapter.capability();
        assert_eq!(adapter.adapter_id(), SYNTHETIC_ADAPTER_ID);
        assert_eq!(adapter.seed(), DEFAULT_SYNTHETIC_SEED);
        assert_eq!(capability.provider, SYNTHETIC_PROVIDER);
        assert_eq!(capability.venue, SYNTHETIC_VENUE);
        assert!(capability
            .observation_kinds
            .contains(&AdapterObservationKind::Bar));
        assert!(capability
            .check_requirement(&CapabilityRequirement::bar())
            .is_ok());
        assert!(!capability.rate_limit.network_access);
        assert!(capability.historical_depth.sample_only);
        assert_eq!(
            capability.license_storage.license_status,
            "synthetic_test_fixture_not_provider_data"
        );
        assert_eq!(
            DataOriginClass::SyntheticFixture.as_str(),
            "synthetic_fixture"
        );

        let err = adapter
            .fetch_historical(&request(
                "2026-12-15T10:00:00Z",
                DataOriginClass::OfficialSchemaSample,
            ))
            .expect_err("synthetic adapter must reject non-synthetic origin labels");
        assert!(err.to_string().contains("synthetic_fixture"), "{err}");

        let batch = adapter
            .fetch_historical(&request(
                "2026-12-15T10:00:00Z",
                DataOriginClass::SyntheticFixture,
            ))
            .expect("synthetic request must succeed");
        assert_eq!(
            batch.provenance.origin_class,
            DataOriginClass::SyntheticFixture
        );
        assert!(batch
            .artifacts
            .iter()
            .all(|a| a.origin_class == DataOriginClass::SyntheticFixture));
        assert_eq!(batch.observations.len(), batch.daily_bars.len());
        assert!(batch
            .observations
            .iter()
            .all(|o| matches!(o.kind, aiges_domain::ObservationKind::Bar(_))));
        assert_eq!(batch.provenance.canonical_digest_sha256.len(), 64);
        assert_eq!(
            batch.provenance.run_id,
            format!("run-{}", &batch.provenance.canonical_digest_sha256[..16])
        );
        assert_eq!(
            batch.report.canonical_digest_sha256,
            batch.provenance.canonical_digest_sha256
        );

        // Non-FRESH bar present and preserved.
        assert!(batch
            .daily_bars
            .iter()
            .any(|b| b.symbol.as_str() == SYNTHETIC_TICKER_NON_FRESH
                && b.data_quality == DataQuality::Stale));
        // Zero-trade bar present with explicit availability note and zero activity.
        let zero = batch
            .daily_bars
            .iter()
            .find(|b| {
                b.symbol.as_str() == SYNTHETIC_TICKER_ZERO_TRADE
                    && b.trade_date == synthetic_decision_date()
            })
            .expect("zero-trade decision bar must exist");
        assert!(zero.is_unverified_zero_trade());
        assert_eq!(zero.high, Some(Decimal::ZERO));
        assert_eq!(zero.low, Some(Decimal::ZERO));
        assert_eq!(zero.volume, Some(0));
        assert_eq!(zero.frequency, Some(0));
        assert_eq!(batch.report.daily_bars_unverified_zero_trade, 1);

        // Invalid OHLC row is quarantined, never emitted.
        assert!(batch
            .quarantine
            .iter()
            .any(|q| q.reason == QuarantineReason::OhlcInvariantViolation
                && q.symbol.as_deref() == Some(SYNTHETIC_TICKER_INVALID)));
        assert_eq!(batch.report.quarantine_total, batch.quarantine.len());
        assert!(!batch
            .daily_bars
            .iter()
            .any(|b| b.symbol.as_str() == SYNTHETIC_TICKER_INVALID));
        assert!(!batch.index_bars.is_empty());
    }

    #[test]
    fn synthetic_adapter_is_deterministic_for_seed_and_varies_by_seed() {
        let adapter = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED);
        let a = adapter
            .fetch_historical(&request(
                "2026-12-15T10:00:00Z",
                DataOriginClass::SyntheticFixture,
            ))
            .unwrap();
        let b = adapter
            .fetch_historical(&request(
                "2026-12-15T12:00:00Z",
                DataOriginClass::SyntheticFixture,
            ))
            .unwrap();
        assert_eq!(
            a.provenance.canonical_digest_sha256, b.provenance.canonical_digest_sha256,
            "same seed must produce the same canonical digest across received_at values"
        );
        assert_eq!(a.artifacts[0].sha256_hex, b.artifacts[0].sha256_hex);
        assert_eq!(a.provenance.run_id, b.provenance.run_id);

        let other = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED + 1)
            .fetch_historical(&request(
                "2026-12-15T10:00:00Z",
                DataOriginClass::SyntheticFixture,
            ))
            .unwrap();
        assert_ne!(a.artifacts[0].sha256_hex, other.artifacts[0].sha256_hex);
        assert_ne!(
            a.provenance.canonical_digest_sha256,
            other.provenance.canonical_digest_sha256
        );
    }
}
