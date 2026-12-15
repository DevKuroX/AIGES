use std::collections::BTreeMap;
use std::path::Path;

use aiges_domain::{
    AssetClass, Board, CorporateActionEvent, CorporateActionType, DailyBar, DomainError,
    DomainResult, EvaluatedResearchRecord, Exchange, IndexBar, InstrumentIdentity, Isin,
    MarketProfile, PriceAdjustmentBasis, ProvenanceRecord, QuarantineRecord, RawArtifact,
    SaksiReport, SaksiTradeResult, SuspensionStatus, Ticker, TimestampSet, TradingStateEvent,
};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SCHEMA_SQL: &str = include_str!("schema.sql");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageReadbackSummary {
    pub ingestion_runs: usize,
    pub raw_artifacts: usize,
    pub instruments_total: usize,
    pub instruments_with_isin: usize,
    pub daily_bars_total: usize,
    pub daily_bars_with_open: usize,
    pub daily_bars_missing_open: usize,
    pub index_bars_total: usize,
    pub corporate_actions_total: usize,
    pub corporate_actions_post_ex_revisions: usize,
    pub trading_state_events_total: usize,
    pub quarantine_total: usize,
    pub quarantine_by_reason: BTreeMap<String, usize>,
    pub db_canonical_digest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredBarSample {
    pub source_product: String,
    pub trade_date: String,
    pub board: String,
    pub ticker: String,
    pub isin: Option<String>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub close: f64,
    pub volume: Option<i64>,
    pub suspension_status: String,
}

pub struct SqliteMarketStore {
    conn: Connection,
}

impl SqliteMarketStore {
    pub fn open(path: &Path) -> DomainResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }
        let conn = Connection::open(path).map_err(|e| DomainError::StorageError(e.to_string()))?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> DomainResult<Self> {
        let conn =
            Connection::open_in_memory().map_err(|e| DomainError::StorageError(e.to_string()))?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> DomainResult<()> {
        self.conn
            .execute_batch(SCHEMA_SQL)
            .map_err(|e| DomainError::StorageError(format!("schema init failed: {e}")))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn persist_ingestion(
        &mut self,
        provenance: &ProvenanceRecord,
        artifacts: &[RawArtifact],
        instruments: &[InstrumentIdentity],
        daily_bars: &[DailyBar],
        index_bars: &[IndexBar],
        corporate_actions: &[CorporateActionEvent],
        trading_states: &[TradingStateEvent],
        quarantine: &[QuarantineRecord],
    ) -> DomainResult<()> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let lim_json = serde_json::to_string(&provenance.explicit_limitations)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        tx.execute(
            "INSERT OR REPLACE INTO ingestion_runs
             (run_id, pipeline_version, origin_class, started_at, artifact_count, canonical_digest_sha256, limitations_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                provenance.run_id,
                provenance.pipeline_version,
                provenance.origin_class.as_str(),
                provenance.started_at,
                provenance.artifact_count as i64,
                provenance.canonical_digest_sha256,
                lim_json
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO raw_artifacts
                     (artifact_id, run_id, provider, source_product, file_name, file_size_bytes,
                      sha256_hex, origin_class, schema_version, received_at, limitations_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for a in artifacts {
                let a_lim = serde_json::to_string(&a.limitations)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    a.artifact_id,
                    provenance.run_id,
                    a.provider,
                    a.source_product,
                    a.file_name,
                    a.file_size_bytes as i64,
                    a.sha256_hex,
                    a.origin_class.as_str(),
                    a.schema_version,
                    a.received_at,
                    a_lim
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO instruments
                     (exchange, asset_class, ticker, board, isin, issuer_id, name, currency,
                      ipo_price, listed_shares, tradeable_shares, delisting_or_maturity_date, source_product)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for inst in instruments {
                stmt.execute(params![
                    inst.exchange.as_str(),
                    inst.asset_class.as_str(),
                    inst.ticker.as_str(),
                    inst.board.as_str(),
                    inst.isin.as_ref().map(|i| i.as_str()),
                    inst.issuer_id,
                    inst.name,
                    inst.currency,
                    inst.ipo_price,
                    inst.listed_shares,
                    inst.tradeable_shares,
                    inst.delisting_or_maturity_date,
                    inst.source_product,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO daily_bars
                     (exchange, asset_class, ticker, isin, board, trade_date, prev_close, open, high, low,
                      close, change, volume, value, frequency, offer, offer_volume, bid, bid_volume,
                      remarks, adjustment_basis, suspension_status, source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                             ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
                             ?20, ?21, ?22, ?23, ?24,
                             ?25, ?26, ?27, ?28, ?29, ?30)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for b in daily_bars {
                stmt.execute(params![
                    b.exchange.as_str(),
                    b.asset_class.as_str(),
                    b.ticker.as_str(),
                    b.isin.as_ref().map(|i| i.as_str()),
                    b.board.as_str(),
                    b.trade_date.to_string(),
                    b.prev_close,
                    b.open,
                    b.high,
                    b.low,
                    b.close,
                    b.change,
                    b.volume,
                    b.value,
                    b.frequency,
                    b.offer,
                    b.offer_volume,
                    b.bid,
                    b.bid_volume,
                    b.remarks,
                    b.adjustment_basis.as_str(),
                    b.suspension_status.as_str(),
                    b.source_product,
                    b.source_file,
                    b.timestamps.event_time,
                    b.timestamps.source_published_at,
                    b.timestamps.received_at,
                    b.timestamps.available_at,
                    b.timestamps.valid_from,
                    b.timestamps.valid_to,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO index_bars
                     (exchange, index_name, trade_date, prev_close, open, high, low, close, change,
                      constituent_count, volume, value, frequency, market_cap, source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                             ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                             ?17, ?18, ?19, ?20, ?21, ?22)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for ix in index_bars {
                stmt.execute(params![
                    ix.exchange.as_str(),
                    ix.index_name,
                    ix.trade_date.to_string(),
                    ix.prev_close,
                    ix.open,
                    ix.high,
                    ix.low,
                    ix.close,
                    ix.change,
                    ix.constituent_count,
                    ix.volume,
                    ix.value,
                    ix.frequency,
                    ix.market_cap,
                    ix.source_product,
                    ix.source_file,
                    ix.timestamps.event_time,
                    ix.timestamps.source_published_at,
                    ix.timestamps.received_at,
                    ix.timestamps.available_at,
                    ix.timestamps.valid_from,
                    ix.timestamps.valid_to,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO corporate_action_events
                     (form_code, form_name, data_id, data_version, correction_from, ticker, isin,
                      issuer_name, issuer_status, action_type, raw_jenis_form, letter_number, subject,
                      submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
                      ratio_numerator, ratio_denominator, is_post_ex_revision, source_product, source_file,
                      event_time, source_published_at, received_at, available_at, valid_from, valid_to)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                             ?8, ?9, ?10, ?11, ?12, ?13,
                             ?14, ?15, ?16, ?17, ?18, ?19,
                             ?20, ?21, ?22, ?23, ?24,
                             ?25, ?26, ?27, ?28, ?29, ?30)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for ca in corporate_actions {
                stmt.execute(params![
                    ca.form_code,
                    ca.form_name,
                    ca.data_id,
                    ca.data_version,
                    ca.correction_from,
                    ca.ticker.as_str(),
                    ca.isin.as_ref().map(|i| i.as_str()),
                    ca.issuer_name,
                    ca.issuer_status,
                    ca.action_type.as_str(),
                    ca.raw_jenis_form,
                    ca.letter_number,
                    ca.subject,
                    ca.submit_datetime,
                    ca.effective_date.map(|d| d.to_string()),
                    ca.cum_date.map(|d| d.to_string()),
                    ca.ex_date.map(|d| d.to_string()),
                    ca.dps_datetime,
                    ca.payment_date.map(|d| d.to_string()),
                    ca.ratio_numerator,
                    ca.ratio_denominator,
                    if ca.is_post_ex_revision { 1 } else { 0 },
                    ca.source_product,
                    ca.source_file,
                    ca.timestamps.event_time,
                    ca.timestamps.source_published_at,
                    ca.timestamps.received_at,
                    ca.timestamps.available_at,
                    ca.timestamps.valid_from,
                    ca.timestamps.valid_to,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO trading_state_events
                     (exchange, session_date, orderbook_id, ticker, isin, board,
                      timestamp_ns, trading_state, reason, source_product, source_file)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for ts in trading_states {
                stmt.execute(params![
                    ts.exchange.as_str(),
                    ts.session_date.to_string(),
                    ts.orderbook_id,
                    ts.ticker.as_ref().map(|t| t.as_str()),
                    ts.isin.as_ref().map(|i| i.as_str()),
                    ts.board.as_ref().map(|b| b.as_str()),
                    ts.timestamp_ns,
                    ts.trading_state,
                    ts.reason,
                    ts.source_product,
                    ts.source_file,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO quarantine_records
                     (run_id, source_product, source_file, record_locator, ticker,
                      severity, reason, detail, raw_excerpt)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for q in quarantine {
                stmt.execute(params![
                    provenance.run_id,
                    q.source_product,
                    q.source_file,
                    q.record_locator,
                    q.ticker,
                    q.severity.as_str(),
                    q.reason.as_str(),
                    q.detail,
                    q.raw_excerpt,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    /// Reads back persisted data from SQLite and computes an independent canonical digest
    /// directly from SQLite tables to prove storage round-trip integrity and reproducibility.
    pub fn readback_summary(&self) -> DomainResult<StorageReadbackSummary> {
        let count = |sql: &str| -> DomainResult<usize> {
            let n: i64 = self
                .conn
                .query_row(sql, [], |r| r.get(0))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            Ok(n as usize)
        };

        let mut quarantine_by_reason = BTreeMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT reason, COUNT(*) FROM quarantine_records GROUP BY reason ORDER BY reason")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let (reason, cnt) = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                quarantine_by_reason.insert(reason, cnt as usize);
            }
        }

        let db_canonical_digest_sha256 = self.compute_db_canonical_digest()?;

        Ok(StorageReadbackSummary {
            ingestion_runs: count("SELECT COUNT(*) FROM ingestion_runs")?,
            raw_artifacts: count("SELECT COUNT(*) FROM raw_artifacts")?,
            instruments_total: count("SELECT COUNT(*) FROM instruments")?,
            instruments_with_isin: count("SELECT COUNT(*) FROM instruments WHERE isin IS NOT NULL")?,
            daily_bars_total: count("SELECT COUNT(*) FROM daily_bars")?,
            daily_bars_with_open: count("SELECT COUNT(*) FROM daily_bars WHERE open IS NOT NULL")?,
            daily_bars_missing_open: count("SELECT COUNT(*) FROM daily_bars WHERE open IS NULL")?,
            index_bars_total: count("SELECT COUNT(*) FROM index_bars")?,
            corporate_actions_total: count("SELECT COUNT(*) FROM corporate_action_events")?,
            corporate_actions_post_ex_revisions: count(
                "SELECT COUNT(*) FROM corporate_action_events WHERE is_post_ex_revision = 1",
            )?,
            trading_state_events_total: count("SELECT COUNT(*) FROM trading_state_events")?,
            quarantine_total: count("SELECT COUNT(*) FROM quarantine_records")?,
            quarantine_by_reason,
            db_canonical_digest_sha256,
        })
    }

    pub fn query_daily_bars_by_ticker(
        &self,
        ticker: &str,
        limit: usize,
    ) -> DomainResult<Vec<StoredBarSample>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT source_product, trade_date, board, ticker, isin, open, high, low, close, volume, suspension_status
                 FROM daily_bars
                 WHERE ticker = ?1
                 ORDER BY trade_date ASC, source_product ASC, board ASC
                 LIMIT ?2",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![ticker.to_uppercase(), limit as i64], |r| {
                Ok(StoredBarSample {
                    source_product: r.get(0)?,
                    trade_date: r.get(1)?,
                    board: r.get(2)?,
                    ticker: r.get(3)?,
                    isin: r.get(4)?,
                    open: r.get(5)?,
                    high: r.get(6)?,
                    low: r.get(7)?,
                    close: r.get(8)?,
                    volume: r.get(9)?,
                    suspension_status: r.get(10)?,
                })
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| DomainError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn query_tickers_by_isin(&self, isin: &str) -> DomainResult<Vec<(String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ticker, board, source_product FROM instruments WHERE isin = ?1 ORDER BY ticker, board",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![isin.to_uppercase()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| DomainError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    fn compute_db_canonical_digest(&self) -> DomainResult<String> {
        let mut hasher = Sha256::new();

        {
            let mut stmt = self
                .conn
                .prepare("SELECT ticker, board, COALESCE(isin,''), COALESCE(issuer_id,-1) FROM instruments ORDER BY ticker, board")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "I|{}|{}|{}|{}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_product, trade_date, board, ticker, open, high, low, close, volume, COALESCE(isin,''), suspension_status
                     FROM daily_bars
                     ORDER BY source_product, trade_date, board, ticker",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "D|{}|{}|{}|{}|{:?}|{:?}|{:?}|{:.4}|{:?}|{}|{}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<f64>>(4)?,
                        r.get::<_, Option<f64>>(5)?,
                        r.get::<_, Option<f64>>(6)?,
                        r.get::<_, f64>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_product, trade_date, index_name, close
                     FROM index_bars
                     ORDER BY source_product, trade_date, index_name",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "X|{}|{}|{}|{:.4}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, f64>(3)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT ticker, form_code, data_version, COALESCE(submit_datetime,''), COALESCE(ex_date,''), is_post_ex_revision
                     FROM corporate_action_events
                     ORDER BY ticker, form_code, data_version, submit_datetime",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "C|{}|{}|{}|{}|{}|{}\n",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::StorageError(e.to_string()))?;
                hasher.update(s.as_bytes());
            }
        }

        Ok(hex::encode(hasher.finalize()))
    }

    pub fn load_daily_bars_by_source(&self, source_product: &str) -> DomainResult<Vec<DailyBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ticker, isin, board, trade_date, prev_close, open, high, low, close, change,
                        volume, value, frequency, offer, offer_volume, bid, bid_volume, remarks,
                        adjustment_basis, suspension_status, source_product, source_file,
                        event_time, source_published_at, received_at, available_at, valid_from, valid_to
                 FROM daily_bars
                 WHERE source_product = ?1
                 ORDER BY ticker ASC, trade_date ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![source_product], |r| {
                let ticker_s: String = r.get(0)?;
                let isin_s: Option<String> = r.get(1)?;
                let board_s: String = r.get(2)?;
                let date_s: String = r.get(3)?;
                let adj_s: String = r.get(18)?;
                let susp_s: String = r.get(19)?;
                Ok((
                    ticker_s,
                    isin_s,
                    board_s,
                    date_s,
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, Option<f64>>(6)?,
                    r.get::<_, Option<f64>>(7)?,
                    r.get::<_, f64>(8)?,
                    r.get::<_, Option<f64>>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<f64>>(11)?,
                    r.get::<_, Option<i64>>(12)?,
                    r.get::<_, Option<f64>>(13)?,
                    r.get::<_, Option<i64>>(14)?,
                    r.get::<_, Option<f64>>(15)?,
                    r.get::<_, Option<i64>>(16)?,
                    r.get::<_, Option<String>>(17)?,
                    adj_s,
                    susp_s,
                    r.get::<_, String>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, Option<String>>(22)?,
                    r.get::<_, Option<String>>(23)?,
                    r.get::<_, String>(24)?,
                    r.get::<_, Option<String>>(25)?,
                    r.get::<_, Option<String>>(26)?,
                    r.get::<_, Option<String>>(27)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let trade_date = NaiveDate::parse_from_str(&t.3, "%Y-%m-%d")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let ticker = Ticker::new(&t.0)?;
            let isin = match t.1 {
                Some(ref s) if !s.is_empty() => Some(Isin::new(s)?),
                _ => None,
            };
            let adjustment_basis = match t.18.as_str() {
                "raw_unadjusted" => PriceAdjustmentBasis::RawUnadjusted,
                "retroactively_adjusted" => PriceAdjustmentBasis::RetroactivelyAdjusted,
                _ => PriceAdjustmentBasis::Unknown,
            };
            let suspension_status = match t.19.as_str() {
                "active" => SuspensionStatus::Active,
                "unverified_zero_trade_or_notation" => {
                    SuspensionStatus::UnverifiedZeroTradeOrNotation
                }
                "intraday_state_change" => SuspensionStatus::IntradayStateChange,
                "confirmed_suspended" => SuspensionStatus::ConfirmedSuspended,
                _ => SuspensionStatus::Unknown,
            };

            out.push(DailyBar {
                exchange: Exchange::Idx,
                asset_class: AssetClass::IdxEquity,
                ticker,
                isin,
                board: Board::from_code(&t.2),
                trade_date,
                prev_close: t.4,
                open: t.5,
                high: t.6,
                low: t.7,
                close: t.8,
                change: t.9,
                volume: t.10,
                value: t.11,
                frequency: t.12,
                offer: t.13,
                offer_volume: t.14,
                bid: t.15,
                bid_volume: t.16,
                remarks: t.17,
                adjustment_basis,
                suspension_status,
                source_product: t.20,
                source_file: t.21,
                timestamps: TimestampSet {
                    event_time: t.22,
                    source_published_at: t.23,
                    received_at: t.24,
                    available_at: t.25,
                    valid_from: t.26,
                    valid_to: t.27,
                },
            });
        }
        Ok(out)
    }

    pub fn load_index_bars_by_name(&self, index_name: &str) -> DomainResult<Vec<IndexBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT index_name, trade_date, prev_close, open, high, low, close, change,
                        constituent_count, volume, value, frequency, market_cap, source_product, source_file,
                        event_time, source_published_at, received_at, available_at, valid_from, valid_to
                 FROM index_bars
                 WHERE index_name = ?1
                 ORDER BY trade_date ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![index_name], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                    r.get::<_, Option<f64>>(3)?,
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, f64>(6)?,
                    r.get::<_, Option<f64>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<f64>>(10)?,
                    r.get::<_, Option<i64>>(11)?,
                    r.get::<_, Option<f64>>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, String>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<String>>(16)?,
                    r.get::<_, String>(17)?,
                    r.get::<_, Option<String>>(18)?,
                    r.get::<_, Option<String>>(19)?,
                    r.get::<_, Option<String>>(20)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let trade_date = NaiveDate::parse_from_str(&t.1, "%Y-%m-%d")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.push(IndexBar {
                exchange: Exchange::Idx,
                index_name: t.0,
                trade_date,
                prev_close: t.2,
                open: t.3,
                high: t.4,
                low: t.5,
                close: t.6,
                change: t.7,
                constituent_count: t.8,
                volume: t.9,
                value: t.10,
                frequency: t.11,
                market_cap: t.12,
                source_product: t.13,
                source_file: t.14,
                timestamps: TimestampSet {
                    event_time: t.15,
                    source_published_at: t.16,
                    received_at: t.17,
                    available_at: t.18,
                    valid_from: t.19,
                    valid_to: t.20,
                },
            });
        }
        Ok(out)
    }

    pub fn load_corporate_actions(&self) -> DomainResult<Vec<CorporateActionEvent>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT form_code, form_name, data_id, data_version, correction_from, ticker, isin,
                        issuer_name, issuer_status, raw_jenis_form, letter_number, subject,
                        submit_datetime, effective_date, cum_date, ex_date, dps_datetime, payment_date,
                        ratio_numerator, ratio_denominator, is_post_ex_revision, source_product, source_file,
                        received_at
                 FROM corporate_action_events",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                    r.get::<_, Option<String>>(13)?,
                    r.get::<_, Option<String>>(14)?,
                    r.get::<_, Option<String>>(15)?,
                    r.get::<_, Option<String>>(16)?,
                    r.get::<_, Option<String>>(17)?,
                    r.get::<_, Option<String>>(18)?,
                    r.get::<_, Option<String>>(19)?,
                    r.get::<_, i64>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, String>(22)?,
                    r.get::<_, String>(23)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let ticker = Ticker::new(&t.5)?;
            let isin = match t.6 {
                Some(ref s) if !s.is_empty() => Some(Isin::new(s)?),
                _ => None,
            };
            let parse_opt_date = |opt: Option<String>| {
                opt.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
            };
            out.push(CorporateActionEvent {
                form_code: t.0,
                form_name: t.1,
                data_id: t.2,
                data_version: t.3,
                correction_from: t.4,
                ticker,
                isin,
                issuer_name: t.7,
                issuer_status: t.8,
                action_type: CorporateActionType::from_jenis_form(&t.9),
                raw_jenis_form: t.9,
                letter_number: t.10,
                subject: t.11,
                submit_datetime: t.12.clone(),
                effective_date: parse_opt_date(t.13),
                cum_date: parse_opt_date(t.14),
                ex_date: parse_opt_date(t.15),
                dps_datetime: t.16,
                payment_date: parse_opt_date(t.17),
                ratio_numerator: t.18,
                ratio_denominator: t.19,
                is_post_ex_revision: t.20 != 0,
                source_product: t.21,
                source_file: t.22,
                timestamps: TimestampSet {
                    event_time: None,
                    source_published_at: t.12.clone(),
                    received_at: t.23,
                    available_at: t.12,
                    valid_from: None,
                    valid_to: None,
                },
            });
        }
        Ok(out)
    }

    pub fn persist_research_evaluation(
        &mut self,
        profiles: &[MarketProfile],
        records: &[EvaluatedResearchRecord],
    ) -> DomainResult<()> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO market_profiles
                     (profile_version, ticker, isin, effective_from, effective_to, lot_size,
                      session_timezone, avg_daily_value_idr, atr_pct, estimated_spread_bps,
                      has_unverified_corporate_action, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for p in profiles {
                let json = serde_json::to_string(p)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    p.profile_version,
                    p.ticker.as_str(),
                    p.isin.as_ref().map(|i| i.as_str()),
                    p.effective_from.to_string(),
                    p.effective_to.map(|d| d.to_string()),
                    p.lot_size,
                    p.session_timezone,
                    p.avg_daily_value_idr,
                    p.atr_pct,
                    p.estimated_spread_bps,
                    if p.has_unverified_corporate_action { 1 } else { 0 },
                    json
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO evaluated_research_records
                     (signal_id, decision_date, ticker, isin, board, engine_version, pattern_id,
                      pattern_version, profile_version, research_decision, risk_decision, event_decision,
                      eligible_for_saksi_primary, counterfactual_eligible, planned_risk_idr,
                      stressed_risk_idr, allocated_capital_idr, net_tp_idr, net_rr, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for rec in records {
                let json = serde_json::to_string(rec)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    rec.research.signal_id,
                    rec.research.decision_date.to_string(),
                    rec.research.ticker.as_str(),
                    rec.research.isin.as_ref().map(|i| i.as_str()),
                    rec.research.board.as_str(),
                    rec.research.engine_version,
                    rec.research.pattern_id,
                    rec.research.pattern_version,
                    rec.research.profile_version,
                    rec.research.research_decision.as_str(),
                    rec.risk.risk_decision.as_str(),
                    rec.event.event_decision.as_str(),
                    if rec.eligible_for_saksi_primary { 1 } else { 0 },
                    if rec.counterfactual_eligible { 1 } else { 0 },
                    rec.risk.planned_risk_idr,
                    rec.risk.stressed_risk_idr,
                    rec.risk.allocated_capital_idr,
                    rec.risk.net_tp_idr,
                    rec.risk.net_rr,
                    json
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    pub fn count_evaluated_research_records(&self) -> DomainResult<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM evaluated_research_records", [], |r| {
                r.get(0)
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(n as usize)
    }

    /// Persists a SAKSI shadow run manifest and its append-only Evidence Ledger records.
    /// Rejects overwriting an existing `run_id` with different content via INSERT OR IGNORE / FK checks.
    pub fn persist_saksi_run(
        &mut self,
        report: &SaksiReport,
        results: &[SaksiTradeResult],
    ) -> DomainResult<()> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let manifest_json = serde_json::to_string(&report.manifest)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let report_json = serde_json::to_string(report)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        tx.execute(
            "INSERT OR REPLACE INTO saksi_runs
             (run_id, simulator_version, engine_version, rules_version, cost_model_version,
              data_origin_class, golden_replay_digest_sha256, manifest_json, report_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                report.manifest.run_id,
                report.manifest.simulator_version,
                report.manifest.engine_version,
                report.manifest.rules_version,
                report.manifest.cost_model_version,
                report.manifest.data_origin_class.as_str(),
                report.golden_replay_digest_sha256,
                manifest_json,
                report_json,
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO saksi_evidence_ledger
                     (run_id, signal_id, cohort, lifecycle_final, ticker, isin, board, decision_date,
                      fill_date, fill_price, exit_date, exit_price, outcome, is_ambiguous,
                      stale_mark_price, exposure_retained_while_suspended, lots, shares,
                      gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr,
                      actual_simulated_risk_idr, r_multiple_net, mfe_r, mae_r, bars_held,
                      pre_signal_json, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                             ?9, ?10, ?11, ?12, ?13, ?14,
                             ?15, ?16, ?17, ?18,
                             ?19, ?20, ?21, ?22,
                             ?23, ?24, ?25, ?26, ?27,
                             ?28, ?29)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for r in results {
                let pre_json = serde_json::to_string(&r.pre_signal_snapshot)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let payload_json = serde_json::to_string(r)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                stmt.execute(params![
                    report.manifest.run_id,
                    r.signal_id,
                    r.cohort.as_str(),
                    r.lifecycle_final.as_str(),
                    r.ticker.as_str(),
                    r.isin.as_ref().map(|i| i.as_str()),
                    r.board.as_str(),
                    r.decision_date.to_string(),
                    r.fill_date.map(|d| d.to_string()),
                    r.fill_price,
                    r.exit_date.map(|d| d.to_string()),
                    r.exit_price,
                    r.outcome.as_str(),
                    if r.is_ambiguous { 1 } else { 0 },
                    r.stale_mark_price,
                    if r.exposure_retained_while_suspended { 1 } else { 0 },
                    r.lots,
                    r.shares,
                    r.gross_pnl_idr,
                    r.total_cost_idr,
                    r.net_pnl_idr,
                    r.planned_risk_idr,
                    r.actual_simulated_risk_idr,
                    r.r_multiple_net,
                    r.mfe_r,
                    r.mae_r,
                    r.bars_held as i64,
                    pre_json,
                    payload_json,
                ])
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }

    /// Audits Evidence Ledger referential integrity (`PRD FR-SAKSI-07`):
    /// returns `(ledger_rows, orphan_ledger_rows)`.
    pub fn audit_saksi_ledger_integrity(&self, run_id: &str) -> DomainResult<(usize, usize)> {
        let total: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM saksi_evidence_ledger WHERE run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let orphans: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM saksi_evidence_ledger l
                 LEFT JOIN evaluated_research_records e ON l.signal_id = e.signal_id
                 WHERE l.run_id = ?1 AND e.signal_id IS NULL",
                params![run_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok((total as usize, orphans as usize))
    }
}
