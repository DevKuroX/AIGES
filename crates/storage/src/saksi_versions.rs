//! Point-in-time daily bar version selection and SAKSI price-version records (P0C-09, K-27).

use std::collections::BTreeMap;

use aiges_domain::{
    decimal_from_canonical_text, decimal_to_canonical_text, utc_from_text, utc_to_text, DailyBar,
    Decimal, DomainError, DomainResult, SaksiReport,
};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Rule identifier for K-27 price-version selection:
/// - decisions see the version known at `decision_time`;
/// - simulation uses the version known at each bar's first `available_at` (or the first stored
///   version when `available_at` is absent).
pub const SAKSI_PRICE_VERSION_RULE_V1: &str = "known_at_use_v1";

/// One stored row of `daily_bars` together with its append-only version chain columns.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyBarVersion {
    pub observation_id: i64,
    pub corrects: Option<i64>,
    pub bar: DailyBar,
}

/// Output of selecting simulation-time daily bars under K-27.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationBarSelection {
    pub bars: Vec<DailyBarVersion>,
    /// Bars that currently have a newer stored version than the version selected for simulation.
    pub bars_corrected_after_simulation: usize,
    /// Bars whose first stored version has no `available_at` (simulated from the first version).
    pub bars_without_available_at: usize,
}

/// Per-run SAKSI price-version audit header stored in `saksi_run_price_versions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaksiRunPriceVersionRecord {
    pub run_id: String,
    pub price_version_rule: String,
    pub decision_bars_sha256: String,
    pub simulation_bars_sha256: String,
}

/// Exact decision-bar price provenance stored in `saksi_decision_price_snapshots`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaksiDecisionPriceSnapshot {
    pub signal_id: String,
    pub listing_id: String,
    pub symbol: String,
    pub trade_date: NaiveDate,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub bid: Option<Decimal>,
    pub offer: Option<Decimal>,
    pub available_at: Option<DateTime<Utc>>,
    pub received_at: DateTime<Utc>,
    pub source_product: String,
    pub source_file: String,
    pub observation_id: i64,
}

impl SaksiDecisionPriceSnapshot {
    pub fn from_bar_version(signal_id: String, v: &DailyBarVersion) -> Self {
        Self {
            signal_id,
            listing_id: v.bar.listing_id.as_str().to_string(),
            symbol: v.bar.symbol.as_str().to_string(),
            trade_date: v.bar.trade_date,
            open: v.bar.open,
            high: v.bar.high,
            low: v.bar.low,
            close: v.bar.close,
            bid: v.bar.bid,
            offer: v.bar.offer,
            available_at: v.bar.timestamps.available_at,
            received_at: v.bar.timestamps.received_at,
            source_product: v.bar.source_product.clone(),
            source_file: v.bar.source_file.clone(),
            observation_id: v.observation_id,
        }
    }
}

/// Run loaded through the evidence gate (`load_saksi_run_for_evidence`), guaranteed to carry
/// a supported K-27 price-version record and complete per-decision snapshots.
#[derive(Debug, Clone)]
pub struct SaksiRunEvidenceRecord {
    pub run_id: String,
    pub report: SaksiReport,
    pub price_version: SaksiRunPriceVersionRecord,
    pub decision_snapshots: Vec<SaksiDecisionPriceSnapshot>,
}

/// Canonical bar identity key matching `load_daily_bars` SQL ordering:
/// `ORDER BY symbol ASC, trade_date ASC, venue_segment ASC, listing_id ASC`.
type BarChainKey = (String, NaiveDate, String, String, String);

fn chain_key(bar: &DailyBar) -> BarChainKey {
    (
        bar.symbol.as_str().to_string(),
        bar.trade_date,
        bar.segment.as_str().to_string(),
        bar.listing_id.as_str().to_string(),
        bar.source_product.clone(),
    )
}

/// Pure SQL-equivalent rule for selecting one bar's version known at `as_of` (K-27):
/// - `available_at` is `None` or `<= as_of` at stored UTC microsecond precision;
/// - a correction (`corrects.is_some()`) is visible only when `received_at <= as_of`;
/// - among eligible versions, the largest `observation_id` wins.
pub fn pick_version_known_at<'a>(
    chain: &'a [DailyBarVersion],
    as_of: DateTime<Utc>,
) -> Option<&'a DailyBarVersion> {
    let as_of_us = as_of.timestamp_micros();
    chain
        .iter()
        .filter(|v| {
            let avail_ok = v
                .bar
                .timestamps
                .available_at
                .is_none_or(|a| a.timestamp_micros() <= as_of_us);
            let corr_ok =
                v.corrects.is_none() || v.bar.timestamps.received_at.timestamp_micros() <= as_of_us;
            avail_ok && corr_ok
        })
        .max_by_key(|v| v.observation_id)
}

/// Selects every bar in the version known at `as_of`, in exact `load_daily_bars` order.
pub fn select_daily_bar_versions_as_of(
    versions: &[DailyBarVersion],
    as_of: DateTime<Utc>,
) -> Vec<DailyBarVersion> {
    let mut grouped: BTreeMap<BarChainKey, Vec<&DailyBarVersion>> = BTreeMap::new();
    for v in versions {
        grouped.entry(chain_key(&v.bar)).or_default().push(v);
    }
    let as_of_us = as_of.timestamp_micros();
    let mut out = Vec::with_capacity(grouped.len());
    for chain in grouped.into_values() {
        let selected = chain
            .into_iter()
            .filter(|v| {
                let avail_ok = v
                    .bar
                    .timestamps
                    .available_at
                    .is_none_or(|a| a.timestamp_micros() <= as_of_us);
                let corr_ok = v.corrects.is_none()
                    || v.bar.timestamps.received_at.timestamp_micros() <= as_of_us;
                avail_ok && corr_ok
            })
            .max_by_key(|v| v.observation_id);
        if let Some(v) = selected {
            out.push(v.clone());
        }
    }
    out
}

/// Convenience wrapper returning only the selected `DailyBar` values in `load_daily_bars` order.
pub fn select_daily_bars_as_of(versions: &[DailyBarVersion], as_of: DateTime<Utc>) -> Vec<DailyBar> {
    select_daily_bar_versions_as_of(versions, as_of)
        .into_iter()
        .map(|v| v.bar)
        .collect()
}

/// Selects the simulation version of every bar under K-27:
/// - for each bar, take the version known at `available_at` of its first stored version;
/// - when the first version has `available_at == None`, keep the first version and increment
///   `bars_without_available_at` (never drop the bar);
/// - when a newer stored version exists (`latest.observation_id > selected.observation_id`),
///   increment `bars_corrected_after_simulation`.
pub fn select_daily_bars_for_simulation(versions: &[DailyBarVersion]) -> SimulationBarSelection {
    let mut grouped: BTreeMap<BarChainKey, Vec<DailyBarVersion>> = BTreeMap::new();
    for v in versions {
        grouped
            .entry(chain_key(&v.bar))
            .or_default()
            .push(v.clone());
    }
    let mut bars = Vec::with_capacity(grouped.len());
    let mut bars_corrected_after_simulation = 0usize;
    let mut bars_without_available_at = 0usize;

    for mut chain in grouped.into_values() {
        chain.sort_by_key(|v| v.observation_id);
        let first = chain
            .iter()
            .find(|v| v.corrects.is_none())
            .unwrap_or(&chain[0]);
        let latest = chain.last().expect("non-empty chain");
        let selected = match first.bar.timestamps.available_at {
            Some(avail_at) => pick_version_known_at(&chain, avail_at).unwrap_or(first),
            None => {
                bars_without_available_at += 1;
                first
            }
        };
        if latest.observation_id > selected.observation_id {
            bars_corrected_after_simulation += 1;
        }
        bars.push(selected.clone());
    }

    SimulationBarSelection {
        bars,
        bars_corrected_after_simulation,
        bars_without_available_at,
    }
}

/// One bar's version chain paired with precomputed per-version hashes for fast multi-date hashing.
#[derive(Debug, Clone)]
pub struct DailyBarChain {
    pub trade_date: NaiveDate,
    pub versions: Vec<DailyBarVersion>,
    pub version_hashes: Vec<[u8; 32]>,
}

/// Per-listing grouped bar chains with a pre-built slice of first-version bars so multi-date
/// scans avoid cloning unchanged `DailyBar` structs (`AUD-P0-STORAGE-27`).
#[derive(Debug, Clone)]
pub struct ListingBarChains {
    pub chains: Vec<DailyBarChain>,
    pub first_bars: Vec<DailyBar>,
}

/// Pre-indexed daily bar versions loaded once per SAKSI run (`AUD-P0-STORAGE-27`).
///
/// Listings are stored in deterministic `listing_id` order (`BTreeMap`), and chains within each
/// listing are in exact `load_daily_bars` order (`symbol, trade_date, venue_segment, listing_id`).
#[derive(Debug, Clone)]
pub struct DailyBarVersionTable {
    by_listing: BTreeMap<String, ListingBarChains>,
}

impl DailyBarVersionTable {
    pub fn from_versions(versions: Vec<DailyBarVersion>) -> Self {
        let mut grouped: BTreeMap<BarChainKey, Vec<DailyBarVersion>> = BTreeMap::new();
        for v in versions {
            grouped.entry(chain_key(&v.bar)).or_default().push(v);
        }
        let mut by_listing: BTreeMap<String, ListingBarChains> = BTreeMap::new();
        for mut chain_versions in grouped.into_values() {
            chain_versions.sort_by_key(|v| v.observation_id);
            let trade_date = chain_versions[0].bar.trade_date;
            let listing_id = chain_versions[0].bar.listing_id.as_str().to_string();
            let first_bar = chain_versions[0].bar.clone();
            let version_hashes = chain_versions
                .iter()
                .map(hash_daily_bar_version)
                .collect();
            let entry = by_listing
                .entry(listing_id)
                .or_insert_with(|| ListingBarChains {
                    chains: Vec::new(),
                    first_bars: Vec::new(),
                });
            entry.first_bars.push(first_bar);
            entry.chains.push(DailyBarChain {
                trade_date,
                versions: chain_versions,
                version_hashes,
            });
        }
        Self { by_listing }
    }

    pub fn by_listing(&self) -> &BTreeMap<String, ListingBarChains> {
        &self.by_listing
    }

    /// Selects the version index known at `as_of` inside `chain`, using the shared pure K-27 rule.
    pub fn pick_index_known_at(chain: &DailyBarChain, as_of: DateTime<Utc>) -> Option<usize> {
        let selected = pick_version_known_at(&chain.versions, as_of)?;
        chain
            .versions
            .iter()
            .position(|v| v.observation_id == selected.observation_id)
    }

    /// Computes simulation bars directly from the pre-indexed table without re-grouping.
    pub fn select_for_simulation(&self) -> SimulationBarSelection {
        let mut all_entries: Vec<(BarChainKey, DailyBarVersion)> = Vec::new();
        let mut bars_corrected_after_simulation = 0usize;
        let mut bars_without_available_at = 0usize;

        for listing in self.by_listing.values() {
            for chain in &listing.chains {
                let first = chain
                    .versions
                    .iter()
                    .find(|v| v.corrects.is_none())
                    .unwrap_or(&chain.versions[0]);
                let latest = chain.versions.last().expect("non-empty chain");
                let selected = match first.bar.timestamps.available_at {
                    Some(avail_at) => {
                        pick_version_known_at(&chain.versions, avail_at).unwrap_or(first)
                    }
                    None => {
                        bars_without_available_at += 1;
                        first
                    }
                };
                if latest.observation_id > selected.observation_id {
                    bars_corrected_after_simulation += 1;
                }
                all_entries.push((chain_key(&selected.bar), selected.clone()));
            }
        }
        all_entries.sort_by(|a, b| a.0.cmp(&b.0));
        SimulationBarSelection {
            bars: all_entries.into_iter().map(|(_, v)| v).collect(),
            bars_corrected_after_simulation,
            bars_without_available_at,
        }
    }
}

/// Deterministic SHA-256 of one bar version's exact identity, provenance, and prices.
pub fn hash_daily_bar_version(v: &DailyBarVersion) -> [u8; 32] {
    let mut h = Sha256::new();
    let mut put = |label: &str, val: &str| {
        h.update(label.as_bytes());
        h.update(b"=");
        h.update(val.as_bytes());
        h.update(b"\n");
    };
    let b = &v.bar;
    put("obs_id", &v.observation_id.to_string());
    put(
        "corrects",
        &v.corrects.map_or_else(|| "NULL".into(), |c| c.to_string()),
    );
    put("listing_id", b.listing_id.as_str());
    put("symbol", b.symbol.as_str());
    put("segment", b.segment.as_str());
    put("trade_date", &b.trade_date.to_string());
    put(
        "open",
        &b.open
            .map_or_else(|| "NULL".into(), |d| decimal_to_canonical_text(&d)),
    );
    put(
        "high",
        &b.high
            .map_or_else(|| "NULL".into(), |d| decimal_to_canonical_text(&d)),
    );
    put(
        "low",
        &b.low
            .map_or_else(|| "NULL".into(), |d| decimal_to_canonical_text(&d)),
    );
    put("close", &decimal_to_canonical_text(&b.close));
    put(
        "bid",
        &b.bid
            .map_or_else(|| "NULL".into(), |d| decimal_to_canonical_text(&d)),
    );
    put(
        "offer",
        &b.offer
            .map_or_else(|| "NULL".into(), |d| decimal_to_canonical_text(&d)),
    );
    put(
        "available_at",
        &b.timestamps
            .available_at
            .map_or_else(|| "NULL".into(), |t| utc_to_text(&t)),
    );
    put("received_at", &utc_to_text(&b.timestamps.received_at));
    put("source_product", &b.source_product);
    put("source_file", &b.source_file);
    put("data_quality", b.data_quality.as_str());
    put(
        "availability",
        b.availability.map_or("NULL", |a| a.as_str()),
    );
    h.finalize().into()
}

/// Canonical SHA-256 hex digest over a sequence of bar versions.
pub fn hash_daily_bar_versions<'a>(versions: impl IntoIterator<Item = &'a DailyBarVersion>) -> String {
    let mut h = Sha256::new();
    for v in versions {
        h.update(hash_daily_bar_version(v));
    }
    hex::encode(h.finalize())
}

/// Streaming canonical hasher for the bar versions seen across all decision dates in a SAKSI run.
///
/// Binds both the exact per-`(decision_date, listing)` sequence of `observation_id`s and the full
/// content digest of every distinct `observation_id` observed, without re-hashing full bar fields
/// on every decision date.
#[derive(Default)]
pub struct DecisionBarsHasher {
    schedule: Sha256,
    distinct_versions: BTreeMap<i64, [u8; 32]>,
}

impl DecisionBarsHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_date(&mut self, date: NaiveDate) {
        self.schedule.update(b"D:");
        self.schedule.update(date.to_string().as_bytes());
        self.schedule.update(b"\n");
    }

    pub fn record_listing(&mut self, listing_id: &str) {
        self.schedule.update(b"L:");
        self.schedule.update(listing_id.as_bytes());
        self.schedule.update(b"\n");
    }

    pub fn record_bar(&mut self, observation_id: i64, version_hash: &[u8; 32]) {
        self.schedule.update(observation_id.to_le_bytes());
        self.distinct_versions
            .entry(observation_id)
            .or_insert(*version_hash);
    }

    pub fn finalize(mut self) -> String {
        self.schedule.update(b"VERSIONS:\n");
        for (obs_id, hash) in self.distinct_versions {
            self.schedule.update(obs_id.to_le_bytes());
            self.schedule.update(hash);
        }
        hex::encode(self.schedule.finalize())
    }
}

fn opt_dec_str(v: Option<Decimal>) -> Option<String> {
    v.map(|d| decimal_to_canonical_text(&d))
}

fn parse_opt_dec_str(v: Option<String>) -> DomainResult<Option<Decimal>> {
    v.map(|s| decimal_from_canonical_text(&s)).transpose()
}

pub(crate) fn insert_saksi_price_versions_tx(
    conn: &Connection,
    pv: &SaksiRunPriceVersionRecord,
    snap_by_signal: &BTreeMap<String, SaksiDecisionPriceSnapshot>,
) -> DomainResult<()> {
    conn.execute(
        "INSERT INTO saksi_run_price_versions
         (run_id, price_version_rule, decision_bars_sha256, simulation_bars_sha256, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            pv.run_id,
            pv.price_version_rule,
            pv.decision_bars_sha256,
            pv.simulation_bars_sha256,
            utc_to_text(&Utc::now()),
        ],
    )
    .map_err(|e| DomainError::StorageError(e.to_string()))?;

    let mut stmt = conn
        .prepare(
            "INSERT INTO saksi_decision_price_snapshots
             (run_id, signal_id, listing_id, symbol, trade_date, open, high, low, close,
              bid, offer, available_at, received_at, source_product, source_file, observation_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    for snap in snap_by_signal.values() {
        stmt.execute(params![
            pv.run_id,
            snap.signal_id,
            snap.listing_id,
            snap.symbol,
            snap.trade_date.to_string(),
            opt_dec_str(snap.open),
            opt_dec_str(snap.high),
            opt_dec_str(snap.low),
            decimal_to_canonical_text(&snap.close),
            opt_dec_str(snap.bid),
            opt_dec_str(snap.offer),
            snap.available_at.as_ref().map(utc_to_text),
            utc_to_text(&snap.received_at),
            snap.source_product,
            snap.source_file,
            snap.observation_id,
        ])
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    }
    Ok(())
}

pub(crate) fn load_decision_price_snapshots_conn(
    conn: &Connection,
    run_id: &str,
) -> DomainResult<Vec<SaksiDecisionPriceSnapshot>> {
    let mut stmt = conn
        .prepare(
            "SELECT signal_id, listing_id, symbol, trade_date, open, high, low, close,
                    bid, offer, available_at, received_at, source_product, source_file,
                    observation_id
             FROM saksi_decision_price_snapshots
             WHERE run_id = ?1
             ORDER BY signal_id ASC",
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    let rows = stmt
        .query_map(params![run_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, Option<String>>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, i64>(14)?,
            ))
        })
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    let mut out = Vec::new();
    for row in rows {
        let t = row.map_err(|e| DomainError::StorageError(e.to_string()))?;
        let trade_date = NaiveDate::parse_from_str(&t.3, "%Y-%m-%d")
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        out.push(SaksiDecisionPriceSnapshot {
            signal_id: t.0,
            listing_id: t.1,
            symbol: t.2,
            trade_date,
            open: parse_opt_dec_str(t.4)?,
            high: parse_opt_dec_str(t.5)?,
            low: parse_opt_dec_str(t.6)?,
            close: decimal_from_canonical_text(&t.7)?,
            bid: parse_opt_dec_str(t.8)?,
            offer: parse_opt_dec_str(t.9)?,
            available_at: t
                .10
                .as_deref()
                .map(utc_from_text)
                .transpose()
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
            received_at: utc_from_text(&t.11)
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
            source_product: t.12,
            source_file: t.13,
            observation_id: t.14,
        });
    }
    Ok(out)
}
