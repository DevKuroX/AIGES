//! Option A persistence helpers for EWMAC 16/64 daily v1 (`K-56`, zero migrations).
//!
//! All EWMAC reports live exclusively inside `job_reports` (committed atomically with
//! `jobs.status = 'SUCCEEDED'`). Never writes to `evaluated_research_records`,
//! `research_decision_records`, `exit_events`, or SAKSI tables (`M39`).

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    decimal_from_canonical_text, AttemptOutcome, BarPriceBasis, DataOriginClass, DataQuality,
    Decimal, DomainError, DomainResult, EwmacJobReportPayload, JobId, JobType, ListingId,
    ReportContract, SyntheticOriginProof, SyntheticProvenanceAuditInput,
    REASON_NON_SYNTHETIC_INPUT,
};
use chrono::{DateTime, Utc};
use rusqlite::params;

use crate::jobs::FinishOutcome;
use crate::{opt_ts, parse_ts, SqliteMarketStore};

/// One `intraday_bars` row joined with its `raw_artifacts.origin_class` (`Bab 4.1`, `M2`, `M33`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIntradayBarWithOrigin {
    pub observation_id: i64,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub price_basis: BarPriceBasis,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Decimal,
    pub data_quality: DataQuality,
    pub received_at: DateTime<Utc>,
    pub raw_run_id: String,
    pub raw_artifact_id: String,
    pub origin_class: Option<DataOriginClass>,
}

type IntradayOriginRow = (
    i64,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn map_intraday_with_origin(r: &rusqlite::Row<'_>) -> rusqlite::Result<IntradayOriginRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
        r.get(12)?,
    ))
}

fn decode_intraday_with_origin(
    raw: IntradayOriginRow,
) -> DomainResult<StoredIntradayBarWithOrigin> {
    let (obs_id, ps_s, pe_s, basis_s, o_s, h_s, l_s, c_s, dq_s, rec_s, run_id, art_id, orig_s) =
        raw;
    let price_basis = BarPriceBasis::parse(&basis_s).ok_or_else(|| {
        DomainError::StorageError(format!("unknown price_basis '{basis_s}' on obs {obs_id}"))
    })?;
    let data_quality = DataQuality::parse(&dq_s).ok_or_else(|| {
        DomainError::StorageError(format!("unknown data_quality '{dq_s}' on obs {obs_id}"))
    })?;
    Ok(StoredIntradayBarWithOrigin {
        observation_id: obs_id,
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
        close: decimal_from_canonical_text(&c_s)?,
        data_quality,
        received_at: parse_ts(&rec_s)?,
        raw_run_id: run_id,
        raw_artifact_id: art_id,
        origin_class: orig_s.as_deref().and_then(DataOriginClass::parse),
    })
}

/// Authoritative single-calendar check for one `(strategy_id, instrument)` inside a DB (`M23`, `K-46`).
pub fn validate_single_calendar_sha(
    strategy_id: &str,
    instrument: &str,
    existing_sha: &str,
    requested_sha: &str,
) -> DomainResult<()> {
    if existing_sha != requested_sha {
        return Err(DomainError::ValidationError(format!(
            "calendar conflict for ({strategy_id}, {instrument}): existing calendar_sha256={existing_sha}, got {requested_sha} (M23, K-46)"
        )));
    }
    Ok(())
}

/// Validates consistency across chronological Option A EWMAC reports for one `(strategy, instrument)`:
/// - single `calendar_sha256` across the DB (`M23`, `K-46`);
/// - no conflicting decision content for the same `signal_id` (`M20`);
/// - no conflicting account decision for the same `(signal_id, account_id, trial_hash_sha256)`.
pub fn validate_ewmac_reports_consistency(
    existing: &[EwmacJobReportPayload],
    incoming: Option<&EwmacJobReportPayload>,
) -> DomainResult<()> {
    let mut cal_sha: Option<(&str, &str, &str)> = None;
    let mut seen_signals: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_accounts: BTreeMap<(String, String, String), String> = BTreeMap::new();

    for rep in existing.iter().chain(incoming) {
        rep.validate()?;
        let key = (
            rep.strategy_id.as_str(),
            rep.instrument.as_str(),
            rep.calendar_sha256.as_str(),
        );
        match cal_sha {
            None => cal_sha = Some(key),
            Some((sid, inst, prev_sha)) if sid == key.0 && inst == key.1 => {
                validate_single_calendar_sha(sid, inst, prev_sha, key.2)?;
            }
            Some(_) => {}
        }

        for dec in &rep.decisions {
            let dec_json = serde_json::to_string(dec).map_err(|e| {
                DomainError::ValidationError(format!("decision serialization failed: {e}"))
            })?;
            if let Some(prev) = seen_signals.insert(dec.signal_id.clone(), dec_json.clone()) {
                if prev != dec_json {
                    return Err(DomainError::ValidationError(format!(
                        "conflicting EWMAC decision recorded for signal_id '{}' (M20)",
                        dec.signal_id
                    )));
                }
            }
        }
        for acct in &rep.account_decisions {
            let acct_json = serde_json::to_string(acct).map_err(|e| {
                DomainError::ValidationError(format!("account decision serialization failed: {e}"))
            })?;
            let ak = (
                acct.signal_id.clone(),
                acct.account_id.clone(),
                acct.trial_hash_sha256.clone(),
            );
            if let Some(prev) = seen_accounts.insert(ak.clone(), acct_json.clone()) {
                if prev != acct_json {
                    return Err(DomainError::ValidationError(format!(
                        "conflicting EWMAC account decision for ({}, {}, {}) (M20)",
                        ak.0, ak.1, ak.2
                    )));
                }
            }
        }
    }
    Ok(())
}

impl SqliteMarketStore {
    /// Loads exact H1 observations by `observation_id` joined with `raw_artifacts.origin_class`
    /// (`Bab 4.1`, `M2`). Never uses `load_intraday_bars_as_of`.
    pub fn load_intraday_bars_by_observation_ids(
        &self,
        obs_ids: &[i64],
    ) -> DomainResult<BTreeMap<i64, StoredIntradayBarWithOrigin>> {
        let unique: Vec<i64> = obs_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut out = BTreeMap::new();
        for chunk in unique.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT b.observation_id, b.period_start, b.period_end, b.price_basis,
                        b.open, b.high, b.low, b.close, b.data_quality, b.received_at,
                        b.raw_run_id, b.raw_artifact_id, a.origin_class
                 FROM intraday_bars AS b
                 LEFT JOIN raw_artifacts AS a
                   ON b.raw_run_id = a.run_id AND b.raw_artifact_id = a.artifact_id
                 WHERE b.observation_id IN ({placeholders})"
            );
            let mut stmt = self
                .conn
                .prepare(&sql)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let params_vec: Vec<&dyn rusqlite::ToSql> =
                chunk.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
            let rows = stmt
                .query_map(params_vec.as_slice(), map_intraday_with_origin)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for item in rows {
                let raw = item.map_err(|e| DomainError::StorageError(e.to_string()))?;
                let decoded = decode_intraday_with_origin(raw)?;
                out.insert(decoded.observation_id, decoded);
            }
        }
        Ok(out)
    }

    /// Loads `K-27` `as_of` intraday bars WITH `observation_id` and `raw_artifacts.origin_class`
    /// for quote selection (`Bab 4.2`), so callers can verify synthetic provenance of every quote H1.
    pub fn load_intraday_bars_as_of_with_origin(
        &self,
        listing_id: &ListingId,
        timeframe: &str,
        as_of: DateTime<Utc>,
    ) -> DomainResult<Vec<StoredIntradayBarWithOrigin>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT b.observation_id, b.period_start, b.period_end, b.price_basis,
                        b.open, b.high, b.low, b.close, b.data_quality, b.received_at,
                        b.raw_run_id, b.raw_artifact_id, a.origin_class
                 FROM intraday_bars AS b
                 LEFT JOIN raw_artifacts AS a
                   ON b.raw_run_id = a.run_id AND b.raw_artifact_id = a.artifact_id
                 WHERE b.listing_id = ?1 AND b.timeframe = ?2 AND b.observation_id = (
                     SELECT MAX(v.observation_id) FROM intraday_bars AS v
                     WHERE v.listing_id = b.listing_id AND v.timeframe = b.timeframe
                       AND v.period_start = b.period_start AND v.price_basis = b.price_basis
                       AND v.period_end <= ?3
                       AND (v.available_at IS NULL OR v.available_at <= ?3)
                       AND (v.corrects IS NULL OR v.received_at <= ?3)
                 )
                 ORDER BY b.period_start ASC, b.price_basis ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(
                params![listing_id.as_str(), timeframe, opt_ts(&Some(as_of))],
                map_intraday_with_origin,
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for item in rows {
            let raw = item.map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.push(decode_intraday_with_origin(raw)?);
        }
        Ok(out)
    }

    /// Inspects ALL rows of `raw_artifacts`, ALL rows of `raw_payload_pages` (even unread), and
    /// ALL read H1 bars (`read_h1_observation_ids`). Returns [`SyntheticOriginProof`] or fails
    /// closed with `non_synthetic_input` (`K-56`, `M31`, `M33`, `M36`).
    pub fn verify_synthetic_only_db_and_h1_bars(
        &self,
        read_h1_observation_ids: &[i64],
    ) -> DomainResult<SyntheticOriginProof> {
        let mut raw_artifacts = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT run_id, artifact_id, origin_class FROM raw_artifacts ORDER BY run_id, artifact_id")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for item in rows {
                let (run_id, art_id, orig_s) =
                    item.map_err(|e| DomainError::StorageError(e.to_string()))?;
                raw_artifacts.push((run_id, art_id, DataOriginClass::parse(&orig_s)));
            }
        }

        let mut raw_payload_pages = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT page_id, origin_class FROM raw_payload_pages ORDER BY page_id")
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            for item in rows {
                let (page_id, orig_s) =
                    item.map_err(|e| DomainError::StorageError(e.to_string()))?;
                raw_payload_pages.push((page_id, DataOriginClass::parse(&orig_s)));
            }
        }

        let unique_ids: BTreeSet<i64> = read_h1_observation_ids.iter().copied().collect();
        let loaded_h1 = self.load_intraday_bars_by_observation_ids(read_h1_observation_ids)?;
        for id in &unique_ids {
            if !loaded_h1.contains_key(id) {
                return Err(DomainError::ValidationError(format!(
                    "{REASON_NON_SYNTHETIC_INPUT}: H1 observation_id={id} not found for provenance check"
                )));
            }
        }
        let read_h1_bars = loaded_h1
            .into_values()
            .map(|b| {
                (
                    b.observation_id,
                    b.raw_run_id,
                    b.raw_artifact_id,
                    b.origin_class,
                )
            })
            .collect();

        SyntheticOriginProof::from_verified_db_audit(&SyntheticProvenanceAuditInput {
            raw_artifacts,
            raw_payload_pages,
            read_h1_bars,
        })
    }

    /// Loads and validates all committed Option A EWMAC reports for `(strategy_id, instrument)`
    /// from `job_reports` (`K-56`, `M20`, `M23`, `M38`, `M40`).
    pub fn load_ewmac_reports(
        &self,
        strategy_id: &str,
        instrument: &str,
    ) -> DomainResult<Vec<EwmacJobReportPayload>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.report_json
                 FROM job_reports AS r
                 JOIN jobs AS j ON j.job_id = r.job_id
                 WHERE j.job_type = ?1 AND j.status = 'SUCCEEDED'
                 ORDER BY r.generated_at ASC, r.report_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![JobType::RunEwmacStrategy.as_str()], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;

        let mut matching = Vec::new();
        for item in rows {
            let json_s = item.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let report: ReportContract = serde_json::from_str(&json_s).map_err(|e| {
                DomainError::StorageError(format!("invalid stored EWMAC ReportContract JSON: {e}"))
            })?;
            report.validate()?;
            let Some(payload) = EwmacJobReportPayload::decode_from_findings(&report.findings)?
            else {
                return Err(DomainError::ValidationError(format!(
                    "EWMAC report '{}' is missing structured payload",
                    report.report_id
                )));
            };
            if payload.strategy_id == strategy_id
                && payload.instrument.eq_ignore_ascii_case(instrument)
            {
                matching.push(payload);
            }
        }
        validate_ewmac_reports_consistency(&matching, None)?;
        Ok(matching)
    }

    /// Atomically persists an Option A EWMAC job report in the same transaction as `SUCCEEDED`
    /// (`K-56`, `M20`, `M23`, `M38`, `M39`, `M40`). Refuses unconditionally without
    /// `SyntheticOriginProof` (`Boundary 3`).
    #[allow(clippy::too_many_arguments)]
    pub fn finish_ewmac_job_attempt(
        &mut self,
        job_id: &JobId,
        attempt_number: u32,
        result_ref: Option<String>,
        payload: &EwmacJobReportPayload,
        report: &ReportContract,
        provenance: Option<&SyntheticOriginProof>,
        now: DateTime<Utc>,
    ) -> DomainResult<FinishOutcome> {
        let Some(_proof) = provenance else {
            return Err(DomainError::ValidationError(format!(
                "{REASON_NON_SYNTHETIC_INPUT}: EWMAC report writer requires verified SyntheticOriginProof on every call (K-56)"
            )));
        };
        let encoded = payload.encode_finding()?;
        if !report.findings.iter().any(|f| f == &encoded) {
            return Err(DomainError::ValidationError(
                "EWMAC ReportContract findings do not match validated EwmacJobReportPayload"
                    .to_string(),
            ));
        }
        let existing = self.load_ewmac_reports(&payload.strategy_id, &payload.instrument)?;
        validate_ewmac_reports_consistency(&existing, Some(payload))?;

        self.finish_attempt(
            job_id,
            attempt_number,
            AttemptOutcome::Succeeded,
            None,
            None,
            result_ref,
            Some(report),
            now,
        )
    }

    /// Read-only counts of legacy tables that Option A EWMAC must never write to (`M39`).
    pub fn ewmac_legacy_table_counts(&self) -> DomainResult<BTreeMap<String, i64>> {
        let mut out = BTreeMap::new();
        for table in [
            "evaluated_research_records",
            "research_decision_records",
            "exit_events",
            "exit_event_journal",
            "saksi_evidence_ledger",
        ] {
            let count: i64 = self
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.insert(table.to_string(), count);
        }
        Ok(out)
    }

    /// Current applied SQLite schema version (`schema_migrations`).
    pub fn current_schema_version(&self) -> DomainResult<i64> {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))
    }
}
