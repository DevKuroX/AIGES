//! Intraday bar persistence, backfill checkpointing, and canonical summaries (A-06,
//! migration `0004_intraday_bars.sql`).

use std::collections::BTreeMap;

use aiges_domain::{
    decimal_from_canonical_text, decimal_to_canonical_text, utc_from_text, utc_to_text,
    Availability, BarPriceBasis, CanonicalInstrument, CanonicalInstrumentId, ContractType,
    CurrencyCode, DataOriginClass, DataQuality, Decimal, DomainError, DomainResult, ExternalId,
    InstrumentRegistration, JobId, Listing, ListingId, MarketClass, Observation, ObservationKind,
    ProviderId, QuarantineRecord, RawArtifact, Symbol, VenueId, VenueSegment, VolumeKind,
};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::raw_payloads::{
    insert_raw_payload_and_page_in_tx, RawPayloadPageRecord, RawPayloadRecord,
};
use crate::{
    contract_type_text, insert_quarantine_records_tx, observation_version, opt_ts, parse_opt_ts,
    parse_ts, ObservationVersion, SqliteMarketStore,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackfillCheckpoint {
    pub job_id: JobId,
    pub provider: String,
    pub instrument: String,
    pub timeframe: String,
    pub next_cursor_utc: DateTime<Utc>,
    pub last_bar_utc: Option<DateTime<Utc>>,
    pub pages_fetched: u64,
    pub requests_made: u64,
    pub rate_limit_429_count: u64,
    pub bars_inserted: u64,
    pub quarantine_count: u64,
    pub weekday_gap_count: u64,
    pub weekend_gap_count: u64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntradayPagePersistOutcome {
    pub observations_inserted: usize,
    /// Provider values changed for a stored bar: recorded as a new version (`corrects`).
    pub observations_corrected: usize,
    /// Provider values equal to a stored version.
    pub observations_duplicate_ignored: usize,
    pub quarantine_inserted: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntradaySpreadSummary {
    pub unit: String,
    pub sample_count: usize,
    pub min: Option<f64>,
    pub median: Option<f64>,
    pub p90: Option<f64>,
    pub p99: Option<f64>,
    pub max: Option<f64>,
}

pub const INTRADAY_INSTRUMENT_CANONICAL_DIGEST_VERSION: &str = "aiges-intraday-canonical-v1";
pub const INTRADAY_INSTRUMENT_MARKET_DATA_DIGEST_VERSION: &str = "aiges-intraday-market-data-v1";
pub const INTRADAY_DB_CANONICAL_DIGEST_VERSION: &str = "aiges-intraday-db-canonical-v1";
pub const INTRADAY_DB_MARKET_DATA_DIGEST_VERSION: &str = "aiges-intraday-db-market-data-v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntradayInstrumentSummary {
    pub listing_id: String,
    pub symbol: String,
    pub timeframe: String,
    pub observation_rows_total: usize,
    pub bid_bars_total: usize,
    pub ask_bars_total: usize,
    pub paired_timestamps_total: usize,
    pub first_bar_utc: Option<String>,
    pub last_bar_utc: Option<String>,
    pub quality_counts: BTreeMap<String, usize>,
    pub spread_close: IntradaySpreadSummary,
    pub canonical_digest_version: String,
    pub canonical_digest_sha256: String,
    pub market_data_digest_version: String,
    pub market_data_digest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIntradayRow {
    pub listing_id: String,
    pub timeframe: String,
    pub period_start: String,
    pub period_end: String,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub availability: Option<Availability>,
    pub availability_note: Option<String>,
    pub data_quality: DataQuality,
    pub raw_artifact_id: String,
    pub turnover: Option<Decimal>,
    pub trade_count: Option<i64>,
    pub event_time: Option<DateTime<Utc>>,
    pub source_published_at: Option<DateTime<Utc>>,
    pub source_time_raw: Option<String>,
    pub received_at: DateTime<Utc>,
    /// `None` = availability unverified (always so for rows stored before migration 0009).
    pub available_at: Option<DateTime<Utc>>,
    pub recorded_at: Option<DateTime<Utc>>,
}

fn pip_size_for_symbol(symbol: &str) -> Decimal {
    if symbol.to_ascii_uppercase().ends_with("JPY") {
        Decimal::new(1, 2)
    } else {
        Decimal::new(1, 4)
    }
}

fn percentile_sorted(sorted: &[f64], pct: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len() - 1) as f64 * pct).round() as usize;
    Some(sorted[idx.min(sorted.len() - 1)])
}

impl SqliteMarketStore {
    /// Persists one normalized intraday page atomically in a single transaction:
    /// - ensures the `ingestion_runs` parent row exists (idempotent);
    /// - inserts the immutable `raw_artifacts` row (append-only, `INSERT OR IGNORE` by PK);
    /// - upserts layered identity (`venues`, `providers`, `canonical_instruments`, `listings`);
    /// - inserts `intraday_bars` per `(listing_id, timeframe, period_start, price_basis)`: equal
    ///   provider values are a duplicate, different ones a new version that `corrects` the old.
    ///   The gap label (`data_quality`, `availability_note`) depends on where a fetch started,
    ///   so a different label alone is not a provider correction;
    /// - inserts `quarantine_records` for the page;
    /// - optionally upserts `backfill_checkpoints` for crash-resume.
    #[allow(clippy::too_many_arguments)]
    pub fn persist_intraday_page(
        &mut self,
        run_id: &str,
        pipeline_version: &str,
        origin_class: DataOriginClass,
        started_at: DateTime<Utc>,
        artifact: &RawArtifact,
        registration: &InstrumentRegistration,
        timeframe: &str,
        bars: &[Observation],
        quarantine: &[QuarantineRecord],
        checkpoint: Option<&BackfillCheckpoint>,
    ) -> DomainResult<IntradayPagePersistOutcome> {
        self.persist_intraday_page_with_raw(
            run_id,
            pipeline_version,
            origin_class,
            started_at,
            artifact,
            registration,
            timeframe,
            bars,
            quarantine,
            checkpoint,
            None,
        )
    }

    /// Same as [`Self::persist_intraday_page`], additionally recording immutable `raw_payloads`
    /// and `raw_payload_pages` rows inside the exact same `IMMEDIATE` transaction (`P0A-11`).
    #[allow(clippy::too_many_arguments)]
    pub fn persist_intraday_page_with_raw(
        &mut self,
        run_id: &str,
        pipeline_version: &str,
        origin_class: DataOriginClass,
        started_at: DateTime<Utc>,
        artifact: &RawArtifact,
        registration: &InstrumentRegistration,
        timeframe: &str,
        bars: &[Observation],
        quarantine: &[QuarantineRecord],
        checkpoint: Option<&BackfillCheckpoint>,
        raw_page: Option<(&RawPayloadRecord, &RawPayloadPageRecord)>,
    ) -> DomainResult<IntradayPagePersistOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        // 1. Ensure parent ingestion_runs row exists.
        let limitations_json = serde_json::to_string(&artifact.limitations)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "INSERT OR IGNORE INTO ingestion_runs
             (run_id, pipeline_version, origin_class, started_at, artifact_count, canonical_digest_sha256, limitations_json)
             VALUES (?1, ?2, ?3, ?4, 0, '', ?5)",
            params![
                run_id,
                pipeline_version,
                origin_class.as_str(),
                utc_to_text(&started_at),
                limitations_json
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;

        // 2. Append-only raw_artifacts row for this API page.
        let art_inserted = tx
            .execute(
                "INSERT INTO raw_artifacts
                 (artifact_id, run_id, provider, source_product, file_name, file_size_bytes, sha256_hex, origin_class, schema_version, received_at, limitations_json)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11
                 WHERE NOT EXISTS (
                     SELECT 1 FROM raw_artifacts
                     WHERE run_id = ?2
                       AND artifact_id = ?1
                 )",
                params![
                    artifact.artifact_id,
                    run_id,
                    artifact.provider,
                    artifact.source_product,
                    artifact.file_name,
                    artifact.file_size_bytes as i64,
                    artifact.sha256_hex,
                    artifact.origin_class.as_str(),
                    artifact.schema_version,
                    utc_to_text(&artifact.received_at),
                    limitations_json,
                ],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        if art_inserted > 0 {
            tx.execute(
                "UPDATE ingestion_runs SET artifact_count = artifact_count + 1 WHERE run_id = ?1",
                params![run_id],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        }

        // 2b. Append-only raw payload file + page index in the same transaction (P0A-11).
        if let Some((raw_payload, raw_page_rec)) = raw_page {
            insert_raw_payload_and_page_in_tx(&tx, raw_payload, raw_page_rec)?;
        }

        // 3. Layered identity registration.
        tx.execute(
            "INSERT OR IGNORE INTO venues (venue_id) VALUES (?1)",
            params![registration.listing.venue_id.as_str()],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "INSERT OR IGNORE INTO providers (provider_id) VALUES (?1)",
            params![registration.listing.provider_id.as_str()],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let ext_ids_json = serde_json::to_string(&registration.instrument.external_ids)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "INSERT INTO canonical_instruments
             (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(canonical_instrument_id) DO UPDATE SET
               market_class = excluded.market_class,
               underlying = excluded.underlying",
            params![
                registration.instrument.canonical_instrument_id.as_str(),
                registration.instrument.market_class.as_str(),
                registration
                    .instrument
                    .underlying
                    .as_ref()
                    .map(|u| u.as_str()),
                registration.isin().map(|i| i.as_str()),
                ext_ids_json,
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "INSERT INTO listings
             (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment,
              price_currency, settlement_currency, contract_type, valid_from, valid_to, name,
              isin, issuer_id, ipo_price, listed_shares, tradeable_shares,
              delisting_or_maturity_date, source_product)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, NULL, NULL, NULL, NULL, ?14)
             ON CONFLICT(listing_id) DO UPDATE SET
               price_currency = excluded.price_currency,
               settlement_currency = excluded.settlement_currency",
            params![
                registration.listing.listing_id.as_str(),
                registration.listing.canonical_instrument_id.as_str(),
                registration.listing.venue_id.as_str(),
                registration.listing.provider_id.as_str(),
                registration.listing.symbol.as_str(),
                registration
                    .listing
                    .segment
                    .as_ref()
                    .map(|s| s.as_str())
                    .unwrap_or(""),
                registration.listing.price_currency.as_str(),
                registration.listing.settlement_currency.as_str(),
                contract_type_text(&registration.listing.contract_type),
                registration.listing.valid_from.map(|d| d.to_string()),
                registration.listing.valid_to.map(|d| d.to_string()),
                registration.name,
                registration.isin().map(|i| i.as_str()),
                registration.source_product,
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;

        // 4. Insert intraday bars.
        let recorded_now = Utc::now();
        let mut inserted = 0usize;
        let mut corrected = 0usize;
        let mut dup_ignored = 0usize;
        {
            // Rows from before migration 0009 (`recorded_at IS NULL`) never stored turnover or
            // trade_count, so those two cannot show a difference there.
            let mut versions = tx
                .prepare(
                    "SELECT observation_id, received_at,
                            (period_end IS ?5 AND open IS ?6 AND high IS ?7 AND low IS ?8
                             AND close IS ?9 AND volume IS ?10 AND volume_kind IS ?11
                             AND (recorded_at IS NULL
                                  OR (turnover IS ?12 AND trade_count IS ?13)))
                     FROM intraday_bars
                     WHERE listing_id = ?1 AND timeframe = ?2 AND period_start = ?3
                       AND price_basis = ?4
                     ORDER BY observation_id DESC",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut stmt = tx
                .prepare(
                    "INSERT INTO intraday_bars
                     (listing_id, canonical_instrument_id, provider_id, venue_id, symbol,
                      timeframe, period_start, period_end, price_basis,
                      open, high, low, close, volume, volume_kind,
                      availability, availability_note, data_quality,
                      raw_run_id, raw_artifact_id, received_at, source_product,
                      turnover, trade_count, event_time, source_published_at, available_at,
                      source_time_raw, recorded_at, corrects)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22,
                             ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;

            for obs in bars {
                let ObservationKind::Bar(ref bar) = obs.kind else {
                    continue;
                };
                let period_start = obs.timestamps.valid_from.ok_or_else(|| {
                    DomainError::StorageError("bar observation missing valid_from".to_string())
                })?;
                let period_end = obs.timestamps.valid_to.ok_or_else(|| {
                    DomainError::StorageError("bar observation missing valid_to".to_string())
                })?;
                let price_basis = bar.price_basis.as_present().ok_or_else(|| {
                    DomainError::StorageError("bar observation missing price_basis".to_string())
                })?;
                let close_val = bar.close.as_present().ok_or_else(|| {
                    DomainError::StorageError("bar observation missing close price".to_string())
                })?;
                let open_txt = bar.open.as_present().map(decimal_to_canonical_text);
                let high_txt = bar.high.as_present().map(decimal_to_canonical_text);
                let low_txt = bar.low.as_present().map(decimal_to_canonical_text);
                let close_txt = decimal_to_canonical_text(close_val);
                let vol_txt = bar.volume.as_present().map(decimal_to_canonical_text);
                let vol_kind_txt = bar.volume_kind.as_present().map(|k| k.as_str());
                let avail_txt = obs.availability.map(|a| a.as_str());
                let turnover_txt = bar.turnover.as_present().map(decimal_to_canonical_text);
                let trade_count = bar.trade_count.as_present().copied();
                let corrects = match observation_version(
                    &mut versions,
                    params![
                        obs.listing_id.as_str(),
                        timeframe,
                        utc_to_text(&period_start),
                        price_basis.as_str(),
                        utc_to_text(&period_end),
                        open_txt,
                        high_txt,
                        low_txt,
                        close_txt,
                        vol_txt,
                        vol_kind_txt,
                        turnover_txt,
                        trade_count,
                    ],
                    &obs.timestamps.received_at,
                )? {
                    ObservationVersion::First => None,
                    ObservationVersion::Correction { corrects } => Some(corrects),
                    ObservationVersion::Duplicate => {
                        dup_ignored += 1;
                        continue;
                    }
                };
                stmt.execute(params![
                    obs.listing_id.as_str(),
                    registration.listing.canonical_instrument_id.as_str(),
                    registration.listing.provider_id.as_str(),
                    registration.listing.venue_id.as_str(),
                    registration.listing.symbol.as_str(),
                    timeframe,
                    utc_to_text(&period_start),
                    utc_to_text(&period_end),
                    price_basis.as_str(),
                    open_txt,
                    high_txt,
                    low_txt,
                    close_txt,
                    vol_txt,
                    vol_kind_txt,
                    avail_txt,
                    obs.availability_note,
                    obs.data_quality.as_str(),
                    run_id,
                    artifact.artifact_id,
                    utc_to_text(&obs.timestamps.received_at),
                    artifact.source_product,
                    turnover_txt,
                    trade_count,
                    opt_ts(&obs.timestamps.event_time),
                    opt_ts(&obs.timestamps.source_published_at),
                    opt_ts(&obs.timestamps.available_at),
                    obs.timestamps.source_time_raw,
                    utc_to_text(&obs.timestamps.recorded_at.unwrap_or(recorded_now)),
                    corrects,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
                if corrects.is_some() {
                    corrected += 1;
                } else {
                    inserted += 1;
                }
            }
        }

        // 5. Quarantine records for this page (P0A-18: idempotent natural key + exact inserted count).
        let quarantine_inserted = insert_quarantine_records_tx(&tx, run_id, quarantine)?;

        // 6. Optional crash-resume checkpoint update in the same transaction.
        if let Some(cp) = checkpoint {
            tx.execute(
                "INSERT INTO backfill_checkpoints
                 (job_id, provider, instrument, timeframe, next_cursor_utc, last_bar_utc,
                  pages_fetched, requests_made, rate_limit_429_count, bars_inserted,
                  quarantine_count, weekday_gap_count, weekend_gap_count, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(job_id) DO UPDATE SET
                    next_cursor_utc = excluded.next_cursor_utc,
                    last_bar_utc = excluded.last_bar_utc,
                    pages_fetched = excluded.pages_fetched,
                    requests_made = excluded.requests_made,
                    rate_limit_429_count = excluded.rate_limit_429_count,
                    bars_inserted = excluded.bars_inserted,
                    quarantine_count = excluded.quarantine_count,
                    weekday_gap_count = excluded.weekday_gap_count,
                    weekend_gap_count = excluded.weekend_gap_count,
                    updated_at = excluded.updated_at",
                params![
                    cp.job_id.as_str(),
                    cp.provider,
                    cp.instrument,
                    cp.timeframe,
                    utc_to_text(&cp.next_cursor_utc),
                    cp.last_bar_utc.as_ref().map(utc_to_text),
                    cp.pages_fetched as i64,
                    cp.requests_made as i64,
                    cp.rate_limit_429_count as i64,
                    cp.bars_inserted as i64,
                    cp.quarantine_count as i64,
                    cp.weekday_gap_count as i64,
                    cp.weekend_gap_count as i64,
                    utc_to_text(&cp.updated_at),
                ],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        Ok(IntradayPagePersistOutcome {
            observations_inserted: inserted,
            observations_corrected: corrected,
            observations_duplicate_ignored: dup_ignored,
            quarantine_inserted,
        })
    }

    pub fn load_backfill_checkpoint(
        &self,
        job_id: &JobId,
    ) -> DomainResult<Option<BackfillCheckpoint>> {
        let row = self
            .conn
            .query_row(
                "SELECT job_id, provider, instrument, timeframe, next_cursor_utc, last_bar_utc,
                        pages_fetched, requests_made, rate_limit_429_count, bars_inserted,
                        quarantine_count, weekday_gap_count, weekend_gap_count, updated_at
                 FROM backfill_checkpoints
                 WHERE job_id = ?1",
                params![job_id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                        r.get::<_, i64>(10)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, i64>(12)?,
                        r.get::<_, String>(13)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let Some((
            jid,
            provider,
            instrument,
            timeframe,
            next_cursor_s,
            last_bar_s,
            pages_fetched,
            requests_made,
            rate_limit_429_count,
            bars_inserted,
            quarantine_count,
            weekday_gap_count,
            weekend_gap_count,
            updated_at_s,
        )) = row
        else {
            return Ok(None);
        };

        Ok(Some(BackfillCheckpoint {
            job_id: JobId::new(&jid)?,
            provider,
            instrument,
            timeframe,
            next_cursor_utc: utc_from_text(&next_cursor_s)
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
            last_bar_utc: last_bar_s
                .as_deref()
                .map(utc_from_text)
                .transpose()
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
            pages_fetched: pages_fetched.max(0) as u64,
            requests_made: requests_made.max(0) as u64,
            rate_limit_429_count: rate_limit_429_count.max(0) as u64,
            bars_inserted: bars_inserted.max(0) as u64,
            quarantine_count: quarantine_count.max(0) as u64,
            weekday_gap_count: weekday_gap_count.max(0) as u64,
            weekend_gap_count: weekend_gap_count.max(0) as u64,
            updated_at: utc_from_text(&updated_at_s)
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
        }))
    }

    /// Current view: the latest known version of every bar. Decisions at a past instant must
    /// use [`Self::load_intraday_bars_as_of`].
    pub fn load_intraday_bars(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
    ) -> DomainResult<Vec<StoredIntradayRow>> {
        self.load_intraday_rows(listing_id, timeframe, None)
    }

    /// Every bar in the version known at `decision_time`, by the rules of
    /// [`Self::load_daily_bars_as_of`]. A bar that had not closed at `decision_time` is never
    /// returned, also when its availability is unverified.
    pub fn load_intraday_bars_as_of(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
        decision_time: DateTime<Utc>,
    ) -> DomainResult<Vec<StoredIntradayRow>> {
        self.load_intraday_rows(listing_id, timeframe, Some(decision_time))
    }

    fn load_intraday_rows(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
        as_of: Option<DateTime<Utc>>,
    ) -> DomainResult<Vec<StoredIntradayRow>> {
        if timeframe == "H1" {
            self.record_h1_read_query();
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT listing_id, timeframe, period_start, period_end, price_basis,
                        open, high, low, close, volume, volume_kind,
                        availability, availability_note, data_quality, raw_artifact_id,
                        turnover, trade_count, event_time, source_published_at,
                        source_time_raw, received_at, available_at, recorded_at
                 FROM intraday_bars AS b
                 WHERE listing_id = ?1 AND timeframe = ?2 AND observation_id = (
                     SELECT MAX(v.observation_id) FROM intraday_bars AS v
                     WHERE v.listing_id = b.listing_id AND v.timeframe = b.timeframe
                       AND v.period_start = b.period_start AND v.price_basis = b.price_basis
                       AND (?3 IS NULL OR
                            (v.period_end <= ?3
                             AND (v.available_at IS NULL OR v.available_at <= ?3)
                             AND (v.corrects IS NULL OR v.received_at <= ?3))))
                 ORDER BY period_start ASC, price_basis ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(
                params![listing_id.as_str(), timeframe, opt_ts(&as_of)],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, String>(13)?,
                        r.get::<_, String>(14)?,
                        (
                            r.get::<_, Option<String>>(15)?,
                            r.get::<_, Option<i64>>(16)?,
                            r.get::<_, Option<String>>(17)?,
                            r.get::<_, Option<String>>(18)?,
                            r.get::<_, Option<String>>(19)?,
                            r.get::<_, String>(20)?,
                            r.get::<_, Option<String>>(21)?,
                            r.get::<_, Option<String>>(22)?,
                        ),
                    ))
                },
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for item in rows {
            let (
                lid,
                tf,
                p_start,
                p_end,
                basis_s,
                open_s,
                high_s,
                low_s,
                close_s,
                vol_s,
                vol_kind_s,
                avail_s,
                avail_note,
                dq_s,
                raw_art,
                (
                    turnover_s,
                    trade_count,
                    event_time_s,
                    source_published_s,
                    source_time_raw,
                    received_s,
                    available_s,
                    recorded_s,
                ),
            ) = item.map_err(|e| DomainError::StorageError(e.to_string()))?;

            let price_basis = BarPriceBasis::parse(&basis_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown price_basis '{basis_s}'"))
            })?;
            let volume_kind = vol_kind_s
                .as_deref()
                .map(|s| {
                    VolumeKind::parse(s).ok_or_else(|| {
                        DomainError::StorageError(format!("unknown volume_kind '{s}'"))
                    })
                })
                .transpose()?;
            let availability = avail_s
                .as_deref()
                .map(|s| {
                    Availability::parse(s).ok_or_else(|| {
                        DomainError::StorageError(format!("unknown availability '{s}'"))
                    })
                })
                .transpose()?;
            let data_quality = DataQuality::parse(&dq_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown data_quality '{dq_s}'"))
            })?;

            out.push(StoredIntradayRow {
                listing_id: lid,
                timeframe: tf,
                period_start: p_start,
                period_end: p_end,
                price_basis,
                open: open_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                high: high_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                low: low_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                close: decimal_from_canonical_text(&close_s)?,
                volume: vol_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume_kind,
                availability,
                availability_note: avail_note,
                data_quality,
                raw_artifact_id: raw_art,
                turnover: turnover_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                trade_count,
                event_time: parse_opt_ts(event_time_s)?,
                source_published_at: parse_opt_ts(source_published_s)?,
                source_time_raw,
                received_at: parse_ts(&received_s)?,
                available_at: parse_opt_ts(available_s)?,
                recorded_at: parse_opt_ts(recorded_s)?,
            });
        }
        Ok(out)
    }

    /// Computes a deterministic summary and canonical SHA-256 observation digest for one
    /// `(listing_id, timeframe)`. The digest hashes only canonical observation fields
    /// (independent of `received_at`, `raw_run_id`, or `job_id`).
    pub fn intraday_bars_summary(
        &self,
        listing_id: &ListingId,
        symbol: &str,
        timeframe: &str,
    ) -> DomainResult<IntradayInstrumentSummary> {
        let rows = self.load_intraday_bars(listing_id, timeframe)?;
        let mut bid_close_by_ts: BTreeMap<String, Decimal> = BTreeMap::new();
        let mut ask_close_by_ts: BTreeMap<String, Decimal> = BTreeMap::new();
        let mut quality_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut bid_bars_total = 0usize;
        let mut ask_bars_total = 0usize;
        let mut first_bar_utc: Option<String> = None;
        let mut last_bar_utc: Option<String> = None;

        let mut hasher = Sha256::new();
        hasher.update(format!("{INTRADAY_INSTRUMENT_CANONICAL_DIGEST_VERSION}\0").as_bytes());
        let mut market_data_hasher = Sha256::new();
        market_data_hasher
            .update(format!("{INTRADAY_INSTRUMENT_MARKET_DATA_DIGEST_VERSION}\0").as_bytes());

        for row in &rows {
            if first_bar_utc.is_none() {
                first_bar_utc = Some(row.period_start.clone());
            }
            last_bar_utc = Some(row.period_start.clone());
            *quality_counts
                .entry(row.data_quality.as_str().to_string())
                .or_insert(0) += 1;

            match row.price_basis {
                BarPriceBasis::Bid => {
                    bid_bars_total += 1;
                    bid_close_by_ts.insert(row.period_start.clone(), row.close);
                }
                BarPriceBasis::Ask => {
                    ask_bars_total += 1;
                    ask_close_by_ts.insert(row.period_start.clone(), row.close);
                }
                _ => {}
            }

            let open_text = row
                .open
                .as_ref()
                .map(decimal_to_canonical_text)
                .unwrap_or_default();
            let high_text = row
                .high
                .as_ref()
                .map(decimal_to_canonical_text)
                .unwrap_or_default();
            let low_text = row
                .low
                .as_ref()
                .map(decimal_to_canonical_text)
                .unwrap_or_default();
            let close_text = decimal_to_canonical_text(&row.close);
            let volume_text = row
                .volume
                .as_ref()
                .map(decimal_to_canonical_text)
                .unwrap_or_default();
            let volume_kind_text = row.volume_kind.map(|v| v.as_str()).unwrap_or("");
            let availability_text = row.availability.map(|a| a.as_str()).unwrap_or("");
            let data_quality_text = row.data_quality.as_str();

            let line = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                row.listing_id,
                row.timeframe,
                row.period_start,
                row.period_end,
                row.price_basis.as_str(),
                open_text,
                high_text,
                low_text,
                close_text,
                volume_text,
                volume_kind_text,
                availability_text,
                data_quality_text,
            );
            hasher.update(line.as_bytes());
            let market_data_line = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                row.listing_id,
                row.timeframe,
                row.period_start,
                row.period_end,
                row.price_basis.as_str(),
                open_text,
                high_text,
                low_text,
                close_text,
                volume_text,
                volume_kind_text,
            );
            market_data_hasher.update(market_data_line.as_bytes());
        }

        let market_class_raw: Option<String> = self
            .conn
            .query_row(
                "SELECT c.market_class
                 FROM listings l
                 JOIN canonical_instruments c
                   ON c.canonical_instrument_id = l.canonical_instrument_id
                 WHERE l.listing_id = ?1",
                params![listing_id.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let market_class = market_class_raw
            .as_deref()
            .map(MarketClass::parse)
            .transpose()?;

        let mut paired_timestamps_total = 0usize;
        let mut spreads: Vec<f64> = Vec::new();
        let spread_unit: &str = match market_class {
            None => "unknown",
            Some(MarketClass::Forex) => "pips",
            Some(_) => "bps",
        };
        let pip = pip_size_for_symbol(symbol);
        let two = Decimal::from(2);
        let ten_thousand = Decimal::from(10_000);
        for (ts, bid_c) in &bid_close_by_ts {
            if let Some(ask_c) = ask_close_by_ts.get(ts) {
                paired_timestamps_total += 1;
                match market_class {
                    None => {}
                    Some(MarketClass::Forex) => {
                        let diff_pips = (*ask_c - *bid_c) / pip;
                        if let Some(v) = diff_pips.to_f64() {
                            spreads.push(v);
                        }
                    }
                    Some(_) => {
                        let mid = (*ask_c + *bid_c) / two;
                        if mid > Decimal::ZERO {
                            let bps = ((*ask_c - *bid_c) / mid) * ten_thousand;
                            if let Some(v) = bps.to_f64() {
                                spreads.push(v);
                            }
                        }
                    }
                }
            }
        }
        spreads.sort_by(|a, b| a.total_cmp(b));

        let spread_close = IntradaySpreadSummary {
            unit: spread_unit.to_string(),
            sample_count: spreads.len(),
            min: spreads.first().copied(),
            median: percentile_sorted(&spreads, 0.50),
            p90: percentile_sorted(&spreads, 0.90),
            p99: percentile_sorted(&spreads, 0.99),
            max: spreads.last().copied(),
        };

        Ok(IntradayInstrumentSummary {
            listing_id: listing_id.as_str().to_string(),
            symbol: symbol.to_string(),
            timeframe: timeframe.to_string(),
            observation_rows_total: rows.len(),
            bid_bars_total,
            ask_bars_total,
            paired_timestamps_total,
            first_bar_utc,
            last_bar_utc,
            quality_counts,
            spread_close,
            canonical_digest_version: INTRADAY_INSTRUMENT_CANONICAL_DIGEST_VERSION.to_string(),
            canonical_digest_sha256: hex::encode(hasher.finalize()),
            market_data_digest_version: INTRADAY_INSTRUMENT_MARKET_DATA_DIGEST_VERSION.to_string(),
            market_data_digest_sha256: hex::encode(market_data_hasher.finalize()),
        })
    }

    /// Reads the stored `listings` + `canonical_instruments` metadata for `listing_id` so
    /// `rebuild-from-raw` can copy currency, underlying, and market class for legacy raw pages
    /// without guessing from symbols (`P0A-17` A4).
    pub fn load_stored_instrument_registration(
        &self,
        listing_id: &ListingId,
    ) -> DomainResult<Option<InstrumentRegistration>> {
        let row = self
            .conn
            .query_row(
                "SELECT l.listing_id, l.canonical_instrument_id, l.venue_id, l.provider_id,
                        l.symbol, l.venue_segment, l.price_currency, l.settlement_currency,
                        l.contract_type, l.valid_from, l.valid_to, l.name, l.source_product,
                        c.market_class, c.underlying, c.external_ids_json
                 FROM listings l
                 JOIN canonical_instruments c
                   ON c.canonical_instrument_id = l.canonical_instrument_id
                 WHERE l.listing_id = ?1",
                params![listing_id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, String>(12)?,
                        r.get::<_, String>(13)?,
                        r.get::<_, Option<String>>(14)?,
                        r.get::<_, String>(15)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let Some((
            lid,
            cid,
            vid,
            pid,
            sym,
            seg,
            price_ccy,
            settle_ccy,
            ctype,
            vfrom,
            vto,
            name,
            source_product,
            mclass,
            underlying,
            ext_ids_json,
        )) = row
        else {
            return Ok(None);
        };

        let parse_opt_date = |opt: Option<String>| -> DomainResult<Option<NaiveDate>> {
            opt.as_deref()
                .map(|s| {
                    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").map_err(|e| {
                        DomainError::StorageError(format!("invalid date '{s}' in listings: {e}"))
                    })
                })
                .transpose()
        };
        let contract_type = match ctype.as_str() {
            "spot" => ContractType::Spot,
            "cfd" => ContractType::Cfd,
            "future" => ContractType::Future,
            other => ContractType::Other(other.to_string()),
        };
        let external_ids: Vec<ExternalId> = serde_json::from_str(&ext_ids_json)
            .map_err(|e| DomainError::StorageError(format!("invalid external_ids_json: {e}")))?;
        let canonical_id = CanonicalInstrumentId::new(&cid)?;
        let segment = if seg.trim().is_empty() {
            None
        } else {
            Some(VenueSegment::new(&seg)?)
        };

        Ok(Some(InstrumentRegistration {
            instrument: CanonicalInstrument {
                canonical_instrument_id: canonical_id.clone(),
                market_class: MarketClass::parse(&mclass)?,
                underlying: underlying
                    .as_deref()
                    .map(CanonicalInstrumentId::new)
                    .transpose()?,
                external_ids,
            },
            listing: Listing {
                listing_id: ListingId::new(&lid)?,
                canonical_instrument_id: canonical_id,
                venue_id: VenueId::new(&vid)?,
                provider_id: ProviderId::new(&pid)?,
                symbol: Symbol::new(&sym)?,
                segment,
                price_currency: CurrencyCode::new(&price_ccy)?,
                settlement_currency: CurrencyCode::new(&settle_ccy)?,
                contract_type,
                valid_from: parse_opt_date(vfrom)?,
                valid_to: parse_opt_date(vto)?,
            },
            name,
            equity: None,
            delisting_or_maturity_date: None,
            source_product,
        }))
    }

    /// Number of current bars (covered by [`Self::intraday_db_canonical_digest`]) and of all
    /// stored bar versions, corrected ones included.
    pub fn intraday_db_bar_counts(&self) -> DomainResult<(i64, i64)> {
        self.conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM intraday_bars_current),
                        (SELECT COUNT(*) FROM intraday_bars)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    /// Computes the Full Database Digest: a canonical SHA-256 digest across the current view of
    /// ALL intraday bars in the database (sorted by `listing_id`, `timeframe`, `period_start`,
    /// `price_basis`), including `availability` and `data_quality`.
    pub fn intraday_db_canonical_digest(&self) -> DomainResult<String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT listing_id, timeframe, period_start, period_end, price_basis,
                        COALESCE(open, ''), COALESCE(high, ''), COALESCE(low, ''), close,
                        COALESCE(volume, ''), COALESCE(volume_kind, ''),
                        COALESCE(availability, ''), data_quality
                 FROM intraday_bars_current
                 ORDER BY listing_id ASC, timeframe ASC, period_start ASC, price_basis ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut hasher = Sha256::new();
        hasher.update(format!("{INTRADAY_DB_CANONICAL_DIGEST_VERSION}\0").as_bytes());
        let rows = stmt
            .query_map([], |r| {
                Ok(format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        for line in rows {
            let line = line.map_err(|e| DomainError::StorageError(e.to_string()))?;
            hasher.update(line.as_bytes());
        }
        Ok(hex::encode(hasher.finalize()))
    }

    /// Computes the Market Data Digest: a canonical SHA-256 digest across the current view of ALL
    /// intraday bars in the database, using the same row selection, ordering, separators, and
    /// canonical decimal formatting as [`Self::intraday_db_canonical_digest`], but hashing only
    /// market-data fields and excluding `availability` and `data_quality`.
    pub fn intraday_db_market_data_digest(&self) -> DomainResult<String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT listing_id, timeframe, period_start, period_end, price_basis,
                        COALESCE(open, ''), COALESCE(high, ''), COALESCE(low, ''), close,
                        COALESCE(volume, ''), COALESCE(volume_kind, '')
                 FROM intraday_bars_current
                 ORDER BY listing_id ASC, timeframe ASC, period_start ASC, price_basis ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut hasher = Sha256::new();
        hasher.update(format!("{INTRADAY_DB_MARKET_DATA_DIGEST_VERSION}\0").as_bytes());
        let rows = stmt
            .query_map([], |r| {
                Ok(format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        for line in rows {
            let line = line.map_err(|e| DomainError::StorageError(e.to_string()))?;
            hasher.update(line.as_bytes());
        }
        Ok(hex::encode(hasher.finalize()))
    }
}
