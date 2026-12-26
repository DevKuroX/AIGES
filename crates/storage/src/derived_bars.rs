//! Persistence, versioning, `as_of` queries, and canonical digests for derived daily bars
//! (`P0A-21`, migration `0014_derived_daily_bars.sql`).

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    decimal_from_canonical_text, decimal_to_canonical_text, utc_to_text, BarPriceBasis,
    DataQuality, Decimal, DomainError, DomainResult, ListingId, VolumeKind,
};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{opt_ts, parse_opt_ts, parse_ts, SqliteMarketStore};

/// One stored H1 version row from `intraday_bars` (all versions, corrections included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIntradayBarVersion {
    pub observation_id: i64,
    pub corrects: Option<i64>,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub data_quality: DataQuality,
    pub received_at: DateTime<Utc>,
    pub available_at: Option<DateTime<Utc>>,
}

/// Candidate derived daily bar version to persist atomically into `derived_daily_bars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDerivedDailyBar {
    pub trade_date: NaiveDate,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub day_boundary_utc: String,
    pub weekend_rule: String,
    pub algorithm_version: String,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub null_reasons: Vec<String>,
    pub data_quality: DataQuality,
    pub input_bar_count: usize,
    pub expected_slot_count: usize,
    pub missing_hours_utc: Vec<DateTime<Utc>>,
    pub gap_basis: Option<String>,
    pub input_hash_sha256: String,
    pub input_observation_ids: Vec<i64>,
    pub received_at: DateTime<Utc>,
    pub available_at: DateTime<Utc>,
}

/// Stored derived daily bar returned by latest and `as_of` readers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredDerivedDailyBar {
    pub derived_bar_id: i64,
    pub corrects: Option<i64>,
    pub listing_id: String,
    pub trade_date: NaiveDate,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub day_boundary_utc: String,
    pub weekend_rule: String,
    pub algorithm_version: String,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub volume: Option<Decimal>,
    pub volume_kind: Option<VolumeKind>,
    pub null_reasons: Vec<String>,
    pub data_quality: DataQuality,
    pub input_bar_count: usize,
    pub expected_slot_count: usize,
    pub missing_hours_utc: Vec<DateTime<Utc>>,
    pub gap_basis: Option<String>,
    pub input_hash_sha256: String,
    pub input_observation_ids: Vec<i64>,
    pub received_at: DateTime<Utc>,
    pub available_at: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
}

/// Persistence counters returned by [`SqliteMarketStore::persist_derived_daily_bars`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedDailyPersistOutcome {
    pub versions_inserted: usize,
    pub versions_corrected: usize,
    pub versions_unchanged: usize,
}

/// `(counts_by_quality, counts_by_basis_then_quality)`.
pub type DerivedDailyBarCounts = (
    BTreeMap<String, usize>,
    BTreeMap<String, BTreeMap<String, usize>>,
);

/// Identity of one stored version, in `derived_bar_id` order.
struct StoredVersionKey {
    derived_bar_id: i64,
    input_hash_sha256: String,
    received_at: DateTime<Utc>,
}

/// Versions of `chain` still missing from `stored`, each with the `received_at` to store.
///
/// When the stored history is a prefix of the chain, the rest is appended unchanged. Otherwise a
/// first-version H1 bar arrived after the day was stored, and every version of the chain now
/// contains it. None of them was known before that bar was received, so their `received_at` is
/// raised to the first version's (the latest one among the first-version bars). Without this, a
/// replayed older correction would expose the late bar to decisions made before it arrived
/// (`K-27`). Versions raised to the same instant collapse into the last one.
fn versions_to_append<'a>(
    stored: &[StoredVersionKey],
    chain: &'a [NewDerivedDailyBar],
) -> Vec<(&'a NewDerivedDailyBar, DateTime<Utc>)> {
    let is_prefix = stored.len() <= chain.len()
        && stored
            .iter()
            .zip(chain)
            .all(|(s, c)| s.input_hash_sha256 == c.input_hash_sha256);
    if is_prefix {
        return chain[stored.len()..]
            .iter()
            .map(|c| (c, c.received_at))
            .collect();
    }
    let (Some(head), Some(first)) = (stored.last(), chain.first()) else {
        return Vec::new();
    };
    let mut raised: Vec<(&NewDerivedDailyBar, DateTime<Utc>)> = Vec::new();
    for cand in chain {
        let received_at = cand.received_at.max(first.received_at);
        if raised.last().is_some_and(|(_, at)| *at == received_at) {
            raised.pop();
        }
        raised.push((cand, received_at));
    }
    let known = raised
        .iter()
        .rposition(|(c, at)| {
            c.input_hash_sha256 == head.input_hash_sha256 && *at == head.received_at
        })
        .map_or(0, |i| i + 1);
    raised.split_off(known)
}

impl SqliteMarketStore {
    /// Loads every stored version of `timeframe` bars for `listing_id`, ordered by
    /// `observation_id ASC` so pure derivation can replay corrections by `received_at`.
    pub fn load_intraday_bar_versions(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
    ) -> DomainResult<Vec<StoredIntradayBarVersion>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT observation_id, corrects, period_start, period_end, price_basis,
                        open, high, low, close, volume, volume_kind, data_quality,
                        received_at, available_at
                 FROM intraday_bars
                 WHERE listing_id = ?1 AND timeframe = ?2
                 ORDER BY observation_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![listing_id.as_str(), timeframe], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                    r.get::<_, Option<String>>(13)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for item in rows {
            let (
                obs_id,
                corrects,
                ps_s,
                pe_s,
                basis_s,
                o_s,
                h_s,
                l_s,
                c_s,
                v_s,
                vk_s,
                dq_s,
                rec_s,
                av_s,
            ) = item.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let price_basis = BarPriceBasis::parse(&basis_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown price_basis '{basis_s}'"))
            })?;
            let volume_kind = vk_s
                .as_deref()
                .map(|s| {
                    VolumeKind::parse(s).ok_or_else(|| {
                        DomainError::StorageError(format!("unknown volume_kind '{s}'"))
                    })
                })
                .transpose()?;
            let data_quality = DataQuality::parse(&dq_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown data_quality '{dq_s}'"))
            })?;
            out.push(StoredIntradayBarVersion {
                observation_id: obs_id,
                corrects,
                period_start: parse_ts(&ps_s)?,
                period_end: parse_ts(&pe_s)?,
                price_basis,
                open: o_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                high: h_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                low: l_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                close: c_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume: v_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume_kind,
                data_quality,
                received_at: parse_ts(&rec_s)?,
                available_at: parse_opt_ts(av_s)?,
            });
        }
        Ok(out)
    }

    /// Persists derived daily bar version chains for one instrument in ONE `IMMEDIATE`
    /// transaction. Identical reruns insert zero rows; changed chains append new `corrects`
    /// versions without overwriting prior versions.
    pub fn persist_derived_daily_bars(
        &mut self,
        listing_id: &ListingId,
        chains: &[Vec<NewDerivedDailyBar>],
        recorded_at: DateTime<Utc>,
    ) -> DomainResult<DerivedDailyPersistOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut versions_inserted = 0usize;
        let mut versions_corrected = 0usize;
        let mut versions_unchanged = 0usize;
        let recorded_txt = utc_to_text(&recorded_at);

        {
            let mut lookup_stmt = tx
                .prepare(
                    "SELECT derived_bar_id, input_hash_sha256, received_at
                     FROM derived_daily_bars
                     WHERE listing_id = ?1
                       AND trade_date = ?2
                       AND price_basis = ?3
                       AND day_boundary_utc = ?4
                       AND weekend_rule = ?5
                       AND algorithm_version = ?6
                     ORDER BY derived_bar_id ASC",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut insert_bar = tx
                .prepare(
                    "INSERT INTO derived_daily_bars
                     (corrects, listing_id, trade_date, period_start, period_end, price_basis,
                      day_boundary_utc, weekend_rule, algorithm_version,
                      open, high, low, close, volume, volume_kind, null_reasons_json,
                      data_quality, input_bar_count, expected_slot_count, missing_hours_json,
                      gap_basis, input_hash_sha256, received_at, available_at, recorded_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                             ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                             ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let mut insert_input = tx
                .prepare(
                    "INSERT INTO derived_daily_bar_inputs
                     (derived_bar_id, input_observation_id)
                     VALUES (?1, ?2)",
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?;

            for chain in chains {
                let Some(first) = chain.first() else {
                    continue;
                };
                let td_txt = first.trade_date.to_string();
                let stored_rows: Vec<(i64, String, String)> = lookup_stmt
                    .query_map(
                        params![
                            listing_id.as_str(),
                            td_txt,
                            first.price_basis.as_str(),
                            first.day_boundary_utc,
                            first.weekend_rule,
                            first.algorithm_version,
                        ],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
                let stored = stored_rows
                    .into_iter()
                    .map(|(derived_bar_id, input_hash_sha256, received_at)| {
                        Ok(StoredVersionKey {
                            derived_bar_id,
                            input_hash_sha256,
                            received_at: parse_ts(&received_at)?,
                        })
                    })
                    .collect::<DomainResult<Vec<_>>>()?;

                let pending = versions_to_append(&stored, chain);
                if pending.is_empty() {
                    versions_unchanged += 1;
                    continue;
                }

                let mut prev_id: Option<i64> = stored.last().map(|v| v.derived_bar_id);
                for (cand, received_at) in pending {
                    let null_reasons_json = serde_json::to_string(&cand.null_reasons)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    let missing_strs: Vec<String> =
                        cand.missing_hours_utc.iter().map(utc_to_text).collect();
                    let missing_hours_json = serde_json::to_string(&missing_strs)
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    insert_bar
                        .execute(params![
                            prev_id,
                            listing_id.as_str(),
                            cand.trade_date.to_string(),
                            utc_to_text(&cand.period_start),
                            utc_to_text(&cand.period_end),
                            cand.price_basis.as_str(),
                            cand.day_boundary_utc,
                            cand.weekend_rule,
                            cand.algorithm_version,
                            cand.open.as_ref().map(decimal_to_canonical_text),
                            cand.high.as_ref().map(decimal_to_canonical_text),
                            cand.low.as_ref().map(decimal_to_canonical_text),
                            cand.close.as_ref().map(decimal_to_canonical_text),
                            cand.volume.as_ref().map(decimal_to_canonical_text),
                            cand.volume_kind.map(|k| k.as_str()),
                            null_reasons_json,
                            cand.data_quality.as_str(),
                            cand.input_bar_count as i64,
                            cand.expected_slot_count as i64,
                            missing_hours_json,
                            cand.gap_basis,
                            cand.input_hash_sha256,
                            utc_to_text(&received_at),
                            utc_to_text(&cand.available_at),
                            recorded_txt,
                        ])
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    let new_id = tx.last_insert_rowid();
                    let unique_ids: BTreeSet<i64> =
                        cand.input_observation_ids.iter().copied().collect();
                    for obs_id in unique_ids {
                        insert_input
                            .execute(params![new_id, obs_id])
                            .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    }
                    if prev_id.is_some() {
                        versions_corrected += 1;
                    } else {
                        versions_inserted += 1;
                    }
                    prev_id = Some(new_id);
                }
            }
        }

        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        Ok(DerivedDailyPersistOutcome {
            versions_inserted,
            versions_corrected,
            versions_unchanged,
        })
    }

    /// Current view of derived daily bars for one listing and parameter tuple.
    pub fn load_derived_daily_bars(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
    ) -> DomainResult<Vec<StoredDerivedDailyBar>> {
        self.load_derived_daily_rows(
            listing_id,
            day_boundary_utc,
            weekend_rule,
            algorithm_version,
            None,
        )
    }

    /// Point-in-time reader matching [`Self::load_intraday_bars_as_of`] rules (`K-27`).
    pub fn load_derived_daily_bars_as_of(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
        decision_time: DateTime<Utc>,
    ) -> DomainResult<Vec<StoredDerivedDailyBar>> {
        self.load_derived_daily_rows(
            listing_id,
            day_boundary_utc,
            weekend_rule,
            algorithm_version,
            Some(decision_time),
        )
    }

    fn load_derived_daily_rows(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
        as_of: Option<DateTime<Utc>>,
    ) -> DomainResult<Vec<StoredDerivedDailyBar>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT derived_bar_id, corrects, listing_id, trade_date, period_start, period_end,
                        price_basis, day_boundary_utc, weekend_rule, algorithm_version,
                        open, high, low, close, volume, volume_kind, null_reasons_json,
                        data_quality, input_bar_count, expected_slot_count, missing_hours_json,
                        gap_basis, input_hash_sha256, received_at, available_at, recorded_at
                 FROM derived_daily_bars AS b
                 WHERE listing_id = ?1
                   AND day_boundary_utc = ?2
                   AND weekend_rule = ?3
                   AND algorithm_version = ?4
                   AND derived_bar_id = (
                       SELECT MAX(v.derived_bar_id) FROM derived_daily_bars AS v
                       WHERE v.listing_id = b.listing_id
                         AND v.trade_date = b.trade_date
                         AND v.price_basis = b.price_basis
                         AND v.day_boundary_utc = b.day_boundary_utc
                         AND v.weekend_rule = b.weekend_rule
                         AND v.algorithm_version = b.algorithm_version
                         AND (?5 IS NULL OR (
                             v.period_end <= ?5
                             AND v.available_at <= ?5
                             AND (v.corrects IS NULL OR v.received_at <= ?5)
                         ))
                   )
                 ORDER BY trade_date ASC, price_basis ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let raw_rows = stmt
            .query_map(
                params![
                    listing_id.as_str(),
                    day_boundary_utc,
                    weekend_rule,
                    algorithm_version,
                    opt_ts(&as_of),
                ],
                |r| {
                    Ok((
                        (
                            r.get::<_, i64>(0)?,
                            r.get::<_, Option<i64>>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, String>(7)?,
                            r.get::<_, String>(8)?,
                            r.get::<_, String>(9)?,
                        ),
                        (
                            r.get::<_, Option<String>>(10)?,
                            r.get::<_, Option<String>>(11)?,
                            r.get::<_, Option<String>>(12)?,
                            r.get::<_, Option<String>>(13)?,
                            r.get::<_, Option<String>>(14)?,
                            r.get::<_, Option<String>>(15)?,
                            r.get::<_, String>(16)?,
                            r.get::<_, String>(17)?,
                        ),
                        (
                            r.get::<_, i64>(18)?,
                            r.get::<_, i64>(19)?,
                            r.get::<_, String>(20)?,
                            r.get::<_, Option<String>>(21)?,
                            r.get::<_, String>(22)?,
                            r.get::<_, String>(23)?,
                            r.get::<_, String>(24)?,
                            r.get::<_, String>(25)?,
                        ),
                    ))
                },
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut inputs_stmt = self
            .conn
            .prepare(
                "SELECT input_observation_id FROM derived_daily_bar_inputs
                 WHERE derived_bar_id = ?1
                 ORDER BY input_observation_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for item in raw_rows {
            let (
                (id, corrects, lid, td_s, ps_s, pe_s, basis_s, boundary, rule, alg),
                (o_s, h_s, l_s, c_s, v_s, vk_s, null_json, dq_s),
                (in_cnt, exp_cnt, miss_json, gap_basis, hash, rec_s, av_s, recd_s),
            ) = item.map_err(|e| DomainError::StorageError(e.to_string()))?;

            let trade_date = NaiveDate::parse_from_str(&td_s, "%Y-%m-%d").map_err(|e| {
                DomainError::StorageError(format!("invalid trade_date '{td_s}': {e}"))
            })?;
            let price_basis = BarPriceBasis::parse(&basis_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown price_basis '{basis_s}'"))
            })?;
            let volume_kind = vk_s
                .as_deref()
                .map(|s| {
                    VolumeKind::parse(s).ok_or_else(|| {
                        DomainError::StorageError(format!("unknown volume_kind '{s}'"))
                    })
                })
                .transpose()?;
            let data_quality = DataQuality::parse(&dq_s).ok_or_else(|| {
                DomainError::StorageError(format!("unknown data_quality '{dq_s}'"))
            })?;
            let null_reasons: Vec<String> = serde_json::from_str(&null_json).map_err(|e| {
                DomainError::StorageError(format!("invalid null_reasons_json: {e}"))
            })?;
            let missing_raw: Vec<String> = serde_json::from_str(&miss_json).map_err(|e| {
                DomainError::StorageError(format!("invalid missing_hours_json: {e}"))
            })?;
            let mut missing_hours_utc = Vec::with_capacity(missing_raw.len());
            for s in missing_raw {
                missing_hours_utc.push(parse_ts(&s)?);
            }
            let input_observation_ids: Vec<i64> = inputs_stmt
                .query_map(params![id], |r| r.get(0))
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(|e| DomainError::StorageError(e.to_string()))?;

            out.push(StoredDerivedDailyBar {
                derived_bar_id: id,
                corrects,
                listing_id: lid,
                trade_date,
                period_start: parse_ts(&ps_s)?,
                period_end: parse_ts(&pe_s)?,
                price_basis,
                day_boundary_utc: boundary,
                weekend_rule: rule,
                algorithm_version: alg,
                open: o_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                high: h_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                low: l_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                close: c_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume: v_s
                    .as_deref()
                    .map(decimal_from_canonical_text)
                    .transpose()?,
                volume_kind,
                null_reasons,
                data_quality,
                input_bar_count: in_cnt.max(0) as usize,
                expected_slot_count: exp_cnt.max(0) as usize,
                missing_hours_utc,
                gap_basis,
                input_hash_sha256: hash,
                input_observation_ids,
                received_at: parse_ts(&rec_s)?,
                available_at: parse_ts(&av_s)?,
                recorded_at: parse_ts(&recd_s)?,
            });
        }
        Ok(out)
    }

    /// Computes a deterministic SHA-256 digest over the current derived daily bar view.
    /// Excludes DB-assigned IDs (`derived_bar_id`, `observation_id`), `received_at`, and
    /// `recorded_at`, so two independent databases with identical H1 data produce the same digest.
    pub fn derived_daily_bars_canonical_digest(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
    ) -> DomainResult<String> {
        let rows = self.load_derived_daily_bars(
            listing_id,
            day_boundary_utc,
            weekend_rule,
            algorithm_version,
        )?;
        let mut hasher = Sha256::new();
        hasher.update(b"aiges-derived-daily-canonical-v1\0");
        for r in rows {
            let line = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                r.listing_id,
                r.trade_date,
                utc_to_text(&r.period_start),
                utc_to_text(&r.period_end),
                r.price_basis.as_str(),
                r.day_boundary_utc,
                r.weekend_rule,
                r.algorithm_version,
                r.open
                    .as_ref()
                    .map(decimal_to_canonical_text)
                    .unwrap_or_default(),
                r.high
                    .as_ref()
                    .map(decimal_to_canonical_text)
                    .unwrap_or_default(),
                r.low
                    .as_ref()
                    .map(decimal_to_canonical_text)
                    .unwrap_or_default(),
                r.close
                    .as_ref()
                    .map(decimal_to_canonical_text)
                    .unwrap_or_default(),
                r.volume
                    .as_ref()
                    .map(decimal_to_canonical_text)
                    .unwrap_or_default(),
                r.volume_kind.map(|k| k.as_str()).unwrap_or_default(),
                serde_json::to_string(&r.null_reasons)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?,
                r.data_quality.as_str(),
                r.input_bar_count,
                r.expected_slot_count,
                serde_json::to_string(
                    &r.missing_hours_utc
                        .iter()
                        .map(utc_to_text)
                        .collect::<Vec<_>>()
                )
                .map_err(|e| DomainError::StorageError(e.to_string()))?,
                r.input_hash_sha256,
                utc_to_text(&r.available_at),
            );
            hasher.update(line.as_bytes());
        }
        Ok(hex::encode(hasher.finalize()))
    }

    /// Counts current derived daily bars grouped by `price_basis` and `data_quality`.
    pub fn derived_daily_bar_counts_by_basis_and_quality(
        &self,
        listing_id: &ListingId,
        day_boundary_utc: &str,
        weekend_rule: &str,
        algorithm_version: &str,
    ) -> DomainResult<DerivedDailyBarCounts> {
        let mut by_q: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_bq: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        for r in self.load_derived_daily_bars(
            listing_id,
            day_boundary_utc,
            weekend_rule,
            algorithm_version,
        )? {
            *by_q.entry(r.data_quality.as_str().to_string()).or_insert(0) += 1;
            *by_bq
                .entry(r.price_basis.as_str().to_string())
                .or_default()
                .entry(r.data_quality.as_str().to_string())
                .or_insert(0) += 1;
        }
        Ok((by_q, by_bq))
    }
}
