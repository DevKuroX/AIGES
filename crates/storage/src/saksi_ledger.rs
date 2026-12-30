//! Append-only ledger of SAKSI fill results (P0C-03; `FR-SAKSI-06`, `FR-SAKSI-07`,
//! `SAKSI-C13`, `TP-07`, migration 0023).
//!
//! A run is written in three steps, each in its own `BEGIN IMMEDIATE` transaction:
//! 1. [`SqliteMarketStore::begin_saksi_fill_run`]: the run header and every signal that must
//!    have a result (`TRADE`) or is counted as abstained (`ABSTAIN`, `FR-SAKSI-05`);
//! 2. [`SqliteMarketStore::append_saksi_fill_results`], any number of times;
//! 3. [`SqliteMarketStore::close_saksi_fill_run`] (or `abandon_saksi_fill_run`).
//!
//! A run without a closure is visibly unfinished ([`SqliteMarketStore::open_saksi_fill_runs`])
//! and is never reported ([`SqliteMarketStore::closed_saksi_fill_results`] refuses it).
//! Price records are files `<data_dir>/saksi_price_records/<sha256>.json` referenced by hash.
//! This module stores texts and hashes only; the canonical texts are made by
//! `aiges_saksi_stats::reconstruct`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use aiges_domain::{utc_to_text, DomainError, DomainResult};
use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::Value;

use crate::{sha256_hex_bytes, SqliteMarketStore};

pub const SAKSI_PRICE_RECORD_DIR: &str = "saksi_price_records";
pub const SAKSI_FILL_DIGEST_VERSION: &str = "aiges-saksi-fill-digest-v1";

fn storage_err(e: rusqlite::Error) -> DomainError {
    DomainError::StorageError(e.to_string())
}

fn invalid(msg: impl Into<String>) -> DomainError {
    DomainError::ValidationError(msg.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SaksiFillCohort {
    PrimarySignalQuality,
    PrimaryPortfolioConstrained,
    CounterfactualRejected,
}

impl SaksiFillCohort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PrimarySignalQuality => "primary_signal_quality",
            Self::PrimaryPortfolioConstrained => "primary_portfolio_constrained",
            Self::CounterfactualRejected => "counterfactual_rejected",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaksiSignalDecision {
    Trade,
    Abstain,
}

impl SaksiSignalDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trade => "TRADE",
            Self::Abstain => "ABSTAIN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaksiDataOrigin {
    Synthetic,
    Recorded,
}

impl SaksiDataOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synthetic => "synthetic",
            Self::Recorded => "recorded",
        }
    }
}

/// Run header. `manifest_sha256` is computed from `manifest_json` by the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaksiFillRun {
    pub run_id: String,
    pub simulator_version: String,
    pub ledger_format: String,
    /// Canonical JSON of the run parameters.
    pub params_json: String,
    /// Canonical JSON manifest of the run.
    pub manifest_json: String,
    pub dataset_sha256: String,
    pub data_origin: SaksiDataOrigin,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaksiFillSignal {
    pub signal_id: String,
    pub cohort: SaksiFillCohort,
    pub account_id: String,
    pub decision: SaksiSignalDecision,
}

/// One result to append. The texts and hashes come from `aiges_saksi_stats::reconstruct`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaksiFillResult {
    pub signal_id: String,
    pub cohort: SaksiFillCohort,
    pub account_id: String,
    pub input_json: String,
    pub input_sha256: String,
    pub price_record_sha256: String,
    pub output_json: String,
    pub output_sha256: String,
    pub status: String,
    pub account_ccy: String,
    pub total_pnl: Option<String>,
    pub r_multiple: Option<String>,
}

/// A stored result row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaksiFillStoredResult {
    pub result_seq: i64,
    pub run_id: String,
    pub signal_id: String,
    pub cohort: String,
    pub account_id: String,
    pub input_json: String,
    pub input_sha256: String,
    pub price_record_sha256: String,
    pub output_json: String,
    pub output_sha256: String,
    pub status: String,
    pub account_ccy: String,
    pub total_pnl: Option<String>,
    pub r_multiple: Option<String>,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaksiFillRunState {
    Open,
    Closed,
    Abandoned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaksiFillClosure {
    pub run_id: String,
    /// `CLOSED` or `ABANDONED`.
    pub outcome: String,
    pub expected_count: i64,
    pub result_count: i64,
    pub abstain_count: i64,
    pub missing_count: i64,
    pub last_result_seq: Option<i64>,
    pub counts_json: String,
    pub results_digest_sha256: String,
    pub reason: String,
    pub closed_at: String,
}

/// `run / signal / cohort / account`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SaksiResultKey {
    pub run_id: String,
    pub signal_id: String,
    pub cohort: String,
    pub account_id: String,
}

impl fmt::Display for SaksiResultKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{}/{}/{}",
            self.run_id, self.signal_id, self.cohort, self.account_id
        )
    }
}

/// What [`SqliteMarketStore::check_saksi_fill_ledger`] found, as lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaksiLedgerIntegrityReport {
    /// Results without an expected `TRADE` signal (missing, or `ABSTAIN`).
    pub results_without_signal: Vec<SaksiResultKey>,
    /// `TRADE` signals of a `CLOSED` run without a result.
    pub signals_without_result: Vec<SaksiResultKey>,
    /// `(key, what)`: `input`, `output` or `price_record` text does not match its hash.
    pub hash_mismatches: Vec<(SaksiResultKey, String)>,
    /// `(key, column)`: a summary column differs from the stored JSON.
    pub summary_mismatches: Vec<(SaksiResultKey, String)>,
    /// `(run_id, what)`: the closure digest, counts or manifest hash do not match the rows.
    pub digest_mismatches: Vec<(String, String)>,
    /// Results stored after their run's closure.
    pub results_after_close: Vec<SaksiResultKey>,
    /// Runs without a closure (not a fault: unfinished, never reported).
    pub open_runs: Vec<String>,
}

impl SaksiLedgerIntegrityReport {
    pub fn is_clean(&self) -> bool {
        self.results_without_signal.is_empty()
            && self.signals_without_result.is_empty()
            && self.hash_mismatches.is_empty()
            && self.summary_mismatches.is_empty()
            && self.digest_mismatches.is_empty()
            && self.results_after_close.is_empty()
    }
}

/// Digest of a run's results, independent of insertion order: SHA-256 of the canonical JSON
/// `[version, run_id, [[signal_id, cohort, account_id, input_sha256, price_record_sha256,
/// output_sha256], ...]]` with the entries sorted by `(signal_id, cohort, account_id)`.
pub fn saksi_fill_results_digest(run_id: &str, entries: &[[&str; 6]]) -> String {
    let mut sorted: Vec<&[&str; 6]> = entries.iter().collect();
    sorted.sort_by(|a, b| (a[0], a[1], a[2]).cmp(&(b[0], b[1], b[2])));
    let list: Vec<Value> = sorted
        .iter()
        .map(|e| Value::Array(e.iter().map(|s| Value::from(*s)).collect()))
        .collect();
    let v = Value::Array(vec![
        SAKSI_FILL_DIGEST_VERSION.into(),
        run_id.into(),
        Value::Array(list),
    ]);
    sha256_hex_bytes(canonical(&v).as_bytes())
}

fn canonical(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn require_canonical_json(what: &str, text: &str) -> DomainResult<Value> {
    let v: Value =
        serde_json::from_str(text).map_err(|e| invalid(format!("{what} is not JSON: {e}")))?;
    if canonical(&v) != text {
        return Err(invalid(format!("{what} is not canonical JSON")));
    }
    Ok(v)
}

fn require_sha(what: &str, sha: &str) -> DomainResult<()> {
    if sha.len() == 64
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(invalid(format!("{what} is not a lowercase SHA-256 hex")))
    }
}

fn require_id(what: &str, id: &str) -> DomainResult<()> {
    if id.trim().is_empty() {
        Err(invalid(format!("{what} is empty")))
    } else {
        Ok(())
    }
}

/// Summary columns derived from the stored JSON (as `aiges_saksi_stats::reconstruct`).
fn summary_of(input: &Value, output: &Value) -> [(&'static str, Option<String>); 4] {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let money = |k: &str| text(output.get("money").and_then(|m| m.get(k)));
    [
        ("status", text(output.get("status"))),
        ("account_ccy", text(input.get("account_ccy"))),
        ("total_pnl", money("total_pnl")),
        ("r_multiple", money("R")),
    ]
}

fn summary_mismatch(
    input_json: &str,
    output_json: &str,
    stored: [(&'static str, Option<&str>); 4],
) -> Vec<String> {
    let parsed = (
        serde_json::from_str::<Value>(input_json),
        serde_json::from_str::<Value>(output_json),
    );
    let (Ok(i), Ok(o)) = parsed else {
        return vec!["json".into()];
    };
    summary_of(&i, &o)
        .iter()
        .zip(stored.iter())
        .filter(|((_, want), (_, have))| want.as_deref() != *have)
        .map(|((k, _), _)| (*k).to_string())
        .collect()
}

struct Counts {
    status: BTreeMap<String, i64>,
    cohort: BTreeMap<String, i64>,
}

fn counts_json(c: &Counts, abstain: i64, missing: i64) -> String {
    canonical(&serde_json::json!({
        "abstain": abstain,
        "cohort": c.cohort,
        "missing": missing,
        "status": c.status,
    }))
}

/// Rows `(result_seq, signal, cohort, account, input_sha, price_sha, output_sha, status)`.
type DigestRow = (i64, String, String, String, String, String, String, String);

fn digest_rows(conn: &rusqlite::Connection, run_id: &str) -> DomainResult<Vec<DigestRow>> {
    let mut st = conn
        .prepare(
            "SELECT result_seq, signal_id, cohort, account_id, input_sha256,
                    price_record_sha256, output_sha256, status
             FROM saksi_fill_results WHERE run_id = ?1 ORDER BY result_seq",
        )
        .map_err(storage_err)?;
    let rows = st
        .query_map(params![run_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;
    Ok(rows)
}

fn digest_and_counts(run_id: &str, rows: &[DigestRow]) -> (String, Counts) {
    let entries: Vec<[&str; 6]> = rows
        .iter()
        .map(|r| [&*r.1, &*r.2, &*r.3, &*r.4, &*r.5, &*r.6])
        .collect();
    let mut c = Counts {
        status: BTreeMap::new(),
        cohort: BTreeMap::new(),
    };
    for r in rows {
        *c.status.entry(r.7.clone()).or_default() += 1;
        *c.cohort.entry(r.2.clone()).or_default() += 1;
    }
    (saksi_fill_results_digest(run_id, &entries), c)
}

fn missing_trade_signals(
    conn: &rusqlite::Connection,
    run_id: &str,
) -> DomainResult<Vec<SaksiResultKey>> {
    let mut st = conn
        .prepare(
            "SELECT s.run_id, s.signal_id, s.cohort, s.account_id
             FROM saksi_fill_run_signals s
             WHERE s.run_id = ?1 AND s.decision = 'TRADE'
               AND NOT EXISTS (
                   SELECT 1 FROM saksi_fill_results r
                   WHERE r.run_id = s.run_id AND r.signal_id = s.signal_id
                     AND r.cohort = s.cohort AND r.account_id = s.account_id)
             ORDER BY s.signal_id, s.cohort, s.account_id",
        )
        .map_err(storage_err)?;
    let rows = st
        .query_map(params![run_id], key_of)
        .map_err(storage_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_err)?;
    Ok(rows)
}

fn key_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<SaksiResultKey> {
    Ok(SaksiResultKey {
        run_id: r.get(0)?,
        signal_id: r.get(1)?,
        cohort: r.get(2)?,
        account_id: r.get(3)?,
    })
}

fn signal_counts(conn: &rusqlite::Connection, run_id: &str) -> DomainResult<(i64, i64)> {
    conn.query_row(
        "SELECT COALESCE(SUM(decision = 'TRADE'), 0), COALESCE(SUM(decision = 'ABSTAIN'), 0)
         FROM saksi_fill_run_signals WHERE run_id = ?1",
        params![run_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(storage_err)
}

fn closure_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<SaksiFillClosure> {
    Ok(SaksiFillClosure {
        run_id: r.get(0)?,
        outcome: r.get(1)?,
        expected_count: r.get(2)?,
        result_count: r.get(3)?,
        abstain_count: r.get(4)?,
        missing_count: r.get(5)?,
        last_result_seq: r.get(6)?,
        counts_json: r.get(7)?,
        results_digest_sha256: r.get(8)?,
        reason: r.get(9)?,
        closed_at: r.get(10)?,
    })
}

const CLOSURE_COLUMNS: &str = "run_id, outcome, expected_count, result_count, abstain_count,
     missing_count, last_result_seq, counts_json, results_digest_sha256, reason, closed_at";

impl SqliteMarketStore {
    /// Path of a price record file (it may not exist).
    pub fn saksi_price_record_path(&self, sha256: &str) -> DomainResult<PathBuf> {
        require_sha("price record sha256", sha256)?;
        Ok(self
            .require_data_dir()?
            .join(SAKSI_PRICE_RECORD_DIR)
            .join(format!("{sha256}.json")))
    }

    /// Stores a canonical price record by its hash and returns the hash. An existing file is
    /// never overwritten: it must already hold the same bytes.
    pub fn put_saksi_price_record(&self, bytes: &[u8]) -> DomainResult<String> {
        let text = std::str::from_utf8(bytes).map_err(|e| invalid(e.to_string()))?;
        require_canonical_json("price record", text)?;
        let sha = sha256_hex_bytes(bytes);
        let path = self.saksi_price_record_path(&sha)?;
        if let Some(existing) = read_file(&path)? {
            if existing != bytes {
                return Err(DomainError::StorageError(format!(
                    "price record '{}' exists with other content; refusing to overwrite",
                    path.display()
                )));
            }
            return Ok(sha);
        }
        let dir = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir).map_err(|e| DomainError::StorageError(e.to_string()))?;
        let tmp = dir.join(format!(".{sha}.{}.tmp", std::process::id()));
        let written = (|| -> std::io::Result<()> {
            let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()
        })();
        if let Err(e) = written.and_then(|()| fs::rename(&tmp, &path)) {
            let _ = fs::remove_file(&tmp);
            if read_file(&path)?.as_deref() == Some(bytes) {
                return Ok(sha);
            }
            return Err(DomainError::StorageError(format!(
                "failed to write price record '{}': {e}",
                path.display()
            )));
        }
        Ok(sha)
    }

    /// Bytes of a stored price record, `None` when the file is missing.
    pub fn read_saksi_price_record(&self, sha256: &str) -> DomainResult<Option<Vec<u8>>> {
        read_file(&self.saksi_price_record_path(sha256)?)
    }

    /// Writes the run header and its signal list in one transaction. Signals cannot be added
    /// later, so they always precede the first result.
    pub fn begin_saksi_fill_run(
        &mut self,
        run: &SaksiFillRun,
        signals: &[SaksiFillSignal],
    ) -> DomainResult<()> {
        require_id("run_id", &run.run_id)?;
        require_id("simulator_version", &run.simulator_version)?;
        require_id("ledger_format", &run.ledger_format)?;
        require_canonical_json("params_json", &run.params_json)?;
        require_canonical_json("manifest_json", &run.manifest_json)?;
        require_sha("dataset_sha256", &run.dataset_sha256)?;
        let mut seen = BTreeSet::new();
        for s in signals {
            require_id("signal_id", &s.signal_id)?;
            require_id("account_id", &s.account_id)?;
            if !seen.insert((s.signal_id.as_str(), s.cohort, s.account_id.as_str())) {
                return Err(invalid(format!(
                    "signal {}/{}/{} listed twice",
                    s.signal_id,
                    s.cohort.as_str(),
                    s.account_id
                )));
            }
        }
        let at = utc_to_text(&run.recorded_at);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM saksi_fill_runs WHERE run_id = ?1)",
                params![run.run_id],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        if exists {
            return Err(invalid(format!("run '{}' already exists", run.run_id)));
        }
        tx.execute(
            "INSERT INTO saksi_fill_runs
             (run_id, simulator_version, ledger_format, params_json, manifest_json,
              manifest_sha256, dataset_sha256, data_origin, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run.run_id,
                run.simulator_version,
                run.ledger_format,
                run.params_json,
                run.manifest_json,
                sha256_hex_bytes(run.manifest_json.as_bytes()),
                run.dataset_sha256,
                run.data_origin.as_str(),
                at
            ],
        )
        .map_err(storage_err)?;
        for s in signals {
            tx.execute(
                "INSERT INTO saksi_fill_run_signals
                 (run_id, signal_id, cohort, account_id, decision, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run.run_id,
                    s.signal_id,
                    s.cohort.as_str(),
                    s.account_id,
                    s.decision.as_str(),
                    at
                ],
            )
            .map_err(storage_err)?;
        }
        tx.commit().map_err(storage_err)
    }

    /// Appends results to an open run in one transaction: all rows or none. Each row needs an
    /// expected `TRADE` signal without a result, texts that match their hashes, summary
    /// columns that match the JSON, and its price record file.
    pub fn append_saksi_fill_results(
        &mut self,
        run_id: &str,
        rows: &[SaksiFillResult],
        recorded_at: DateTime<Utc>,
    ) -> DomainResult<usize> {
        for row in rows {
            let key = format!(
                "{run_id}/{}/{}/{}",
                row.signal_id,
                row.cohort.as_str(),
                row.account_id
            );
            require_sha("input_sha256", &row.input_sha256)?;
            require_sha("output_sha256", &row.output_sha256)?;
            require_sha("price_record_sha256", &row.price_record_sha256)?;
            require_canonical_json("input_json", &row.input_json)?;
            require_canonical_json("output_json", &row.output_json)?;
            if sha256_hex_bytes(row.input_json.as_bytes()) != row.input_sha256 {
                return Err(invalid(format!(
                    "{key}: input_json does not match its hash"
                )));
            }
            if sha256_hex_bytes(row.output_json.as_bytes()) != row.output_sha256 {
                return Err(invalid(format!(
                    "{key}: output_json does not match its hash"
                )));
            }
            let bad = summary_mismatch(
                &row.input_json,
                &row.output_json,
                [
                    ("status", Some(row.status.as_str())),
                    ("account_ccy", Some(row.account_ccy.as_str())),
                    ("total_pnl", row.total_pnl.as_deref()),
                    ("r_multiple", row.r_multiple.as_deref()),
                ],
            );
            if !bad.is_empty() {
                return Err(invalid(format!(
                    "{key}: summary columns differ from the output: {}",
                    bad.join(", ")
                )));
            }
            match self.read_saksi_price_record(&row.price_record_sha256)? {
                Some(b) if sha256_hex_bytes(&b) == row.price_record_sha256 => {}
                _ => {
                    return Err(invalid(format!(
                        "{key}: price record {} is missing or changed",
                        row.price_record_sha256
                    )))
                }
            }
        }
        let at = utc_to_text(&recorded_at);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let state: Option<Option<String>> = tx
            .query_row(
                "SELECT (SELECT outcome FROM saksi_fill_run_closures c WHERE c.run_id = r.run_id)
                 FROM saksi_fill_runs r WHERE r.run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        match state {
            None => return Err(invalid(format!("run '{run_id}' does not exist"))),
            Some(Some(outcome)) => {
                return Err(invalid(format!(
                    "run '{run_id}' is {outcome}: it accepts no new results"
                )))
            }
            Some(None) => {}
        }
        for row in rows {
            let key = format!(
                "{run_id}/{}/{}/{}",
                row.signal_id,
                row.cohort.as_str(),
                row.account_id
            );
            let decision: Option<String> = tx
                .query_row(
                    "SELECT decision FROM saksi_fill_run_signals
                     WHERE run_id = ?1 AND signal_id = ?2 AND cohort = ?3 AND account_id = ?4",
                    params![run_id, row.signal_id, row.cohort.as_str(), row.account_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(storage_err)?;
            match decision.as_deref() {
                Some("TRADE") => {}
                Some(other) => {
                    return Err(invalid(format!(
                        "{key}: signal is {other}; it has no trade result (FR-SAKSI-05)"
                    )))
                }
                None => return Err(invalid(format!("{key}: signal is not in the run"))),
            }
            let already: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM saksi_fill_results
                     WHERE run_id = ?1 AND signal_id = ?2 AND cohort = ?3 AND account_id = ?4)",
                    params![run_id, row.signal_id, row.cohort.as_str(), row.account_id],
                    |r| r.get(0),
                )
                .map_err(storage_err)?;
            if already {
                return Err(invalid(format!("{key}: result already recorded")));
            }
            tx.execute(
                "INSERT INTO saksi_fill_results
                 (run_id, signal_id, cohort, account_id, input_json, input_sha256,
                  price_record_sha256, output_json, output_sha256, status, account_ccy,
                  total_pnl, r_multiple, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    run_id,
                    row.signal_id,
                    row.cohort.as_str(),
                    row.account_id,
                    row.input_json,
                    row.input_sha256,
                    row.price_record_sha256,
                    row.output_json,
                    row.output_sha256,
                    row.status,
                    row.account_ccy,
                    row.total_pnl,
                    row.r_multiple,
                    at
                ],
            )
            .map_err(storage_err)?;
        }
        tx.commit().map_err(storage_err)?;
        Ok(rows.len())
    }

    /// Closes a run whose every `TRADE` signal has a result; otherwise refuses and names the
    /// signals without a result. The closure carries counts and the results digest.
    pub fn close_saksi_fill_run(
        &mut self,
        run_id: &str,
        closed_at: DateTime<Utc>,
    ) -> DomainResult<SaksiFillClosure> {
        self.finish_saksi_fill_run(run_id, "CLOSED", "", closed_at)
    }

    /// Ends an unfinished run without deleting anything: the closure records how many
    /// results are missing, and the run is never reported.
    pub fn abandon_saksi_fill_run(
        &mut self,
        run_id: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> DomainResult<SaksiFillClosure> {
        require_id("reason", reason)?;
        self.finish_saksi_fill_run(run_id, "ABANDONED", reason, at)
    }

    fn finish_saksi_fill_run(
        &mut self,
        run_id: &str,
        outcome: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> DomainResult<SaksiFillClosure> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        match run_state(&tx, run_id)? {
            None => return Err(invalid(format!("run '{run_id}' does not exist"))),
            Some(SaksiFillRunState::Open) => {}
            Some(s) => return Err(invalid(format!("run '{run_id}' is already {s:?}"))),
        }
        let missing = missing_trade_signals(&tx, run_id)?;
        if outcome == "CLOSED" && !missing.is_empty() {
            let names: Vec<String> = missing.iter().map(ToString::to_string).collect();
            return Err(invalid(format!(
                "run '{run_id}' cannot close: {} signal(s) without a result: {}",
                missing.len(),
                names.join(", ")
            )));
        }
        let rows = digest_rows(&tx, run_id)?;
        let (expected, abstain) = signal_counts(&tx, run_id)?;
        let (digest, counts) = digest_and_counts(run_id, &rows);
        let closure = SaksiFillClosure {
            run_id: run_id.to_string(),
            outcome: outcome.to_string(),
            expected_count: expected,
            result_count: rows.len() as i64,
            abstain_count: abstain,
            missing_count: missing.len() as i64,
            last_result_seq: rows.last().map(|r| r.0),
            counts_json: counts_json(&counts, abstain, missing.len() as i64),
            results_digest_sha256: digest,
            reason: reason.to_string(),
            closed_at: utc_to_text(&at),
        };
        tx.execute(
            &format!(
                "INSERT INTO saksi_fill_run_closures ({CLOSURE_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
            ),
            params![
                closure.run_id,
                closure.outcome,
                closure.expected_count,
                closure.result_count,
                closure.abstain_count,
                closure.missing_count,
                closure.last_result_seq,
                closure.counts_json,
                closure.results_digest_sha256,
                closure.reason,
                closure.closed_at
            ],
        )
        .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        Ok(closure)
    }

    pub fn saksi_fill_run_state(&self, run_id: &str) -> DomainResult<Option<SaksiFillRunState>> {
        run_state(&self.conn, run_id)
    }

    /// Runs without a closure, oldest first.
    pub fn open_saksi_fill_runs(&self) -> DomainResult<Vec<String>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT run_id FROM saksi_fill_runs r
                 WHERE NOT EXISTS (SELECT 1 FROM saksi_fill_run_closures c WHERE c.run_id = r.run_id)
                 ORDER BY recorded_at, run_id",
            )
            .map_err(storage_err)?;
        let rows = st
            .query_map([], |r| r.get(0))
            .map_err(storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_err)?;
        Ok(rows)
    }

    pub fn saksi_fill_run_closure(&self, run_id: &str) -> DomainResult<Option<SaksiFillClosure>> {
        self.conn
            .query_row(
                &format!("SELECT {CLOSURE_COLUMNS} FROM saksi_fill_run_closures WHERE run_id = ?1"),
                params![run_id],
                closure_of,
            )
            .optional()
            .map_err(storage_err)
    }

    /// The simulator version and results of a `CLOSED` run, in `result_seq` order. Open and
    /// abandoned runs are refused: they are never reported as results.
    pub fn closed_saksi_fill_results(
        &self,
        run_id: &str,
    ) -> DomainResult<(String, Vec<SaksiFillStoredResult>)> {
        if run_state(&self.conn, run_id)? != Some(SaksiFillRunState::Closed) {
            return Err(invalid(format!(
                "run '{run_id}' is not closed; its results are not reported"
            )));
        }
        let version: String = self
            .conn
            .query_row(
                "SELECT simulator_version FROM saksi_fill_runs WHERE run_id = ?1",
                params![run_id],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        let mut st = self
            .conn
            .prepare(
                "SELECT result_seq, run_id, signal_id, cohort, account_id, input_json,
                        input_sha256, price_record_sha256, output_json, output_sha256, status,
                        account_ccy, total_pnl, r_multiple, recorded_at
                 FROM saksi_fill_results WHERE run_id = ?1 ORDER BY result_seq",
            )
            .map_err(storage_err)?;
        let rows = st
            .query_map(params![run_id], stored_of)
            .map_err(storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_err)?;
        Ok((version, rows))
    }

    /// Checks the whole SAKSI fill ledger in both directions and answers with lists.
    pub fn check_saksi_fill_ledger(&self) -> DomainResult<SaksiLedgerIntegrityReport> {
        let mut rep = SaksiLedgerIntegrityReport::default();
        let conn = &self.conn;
        let keys = |sql: &str| -> DomainResult<Vec<SaksiResultKey>> {
            let mut st = conn.prepare(sql).map_err(storage_err)?;
            let rows = st
                .query_map([], key_of)
                .map_err(storage_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(storage_err)?;
            Ok(rows)
        };
        rep.results_without_signal = keys(
            "SELECT r.run_id, r.signal_id, r.cohort, r.account_id FROM saksi_fill_results r
             WHERE NOT EXISTS (
                 SELECT 1 FROM saksi_fill_run_signals s
                 WHERE s.run_id = r.run_id AND s.signal_id = r.signal_id
                   AND s.cohort = r.cohort AND s.account_id = r.account_id
                   AND s.decision = 'TRADE')
             ORDER BY 1, 2, 3, 4",
        )?;
        rep.signals_without_result = keys(
            "SELECT s.run_id, s.signal_id, s.cohort, s.account_id FROM saksi_fill_run_signals s
             JOIN saksi_fill_run_closures c ON c.run_id = s.run_id AND c.outcome = 'CLOSED'
             WHERE s.decision = 'TRADE' AND NOT EXISTS (
                 SELECT 1 FROM saksi_fill_results r
                 WHERE r.run_id = s.run_id AND r.signal_id = s.signal_id
                   AND r.cohort = s.cohort AND r.account_id = s.account_id)
             ORDER BY 1, 2, 3, 4",
        )?;
        rep.results_after_close = keys(
            "SELECT r.run_id, r.signal_id, r.cohort, r.account_id FROM saksi_fill_results r
             JOIN saksi_fill_run_closures c ON c.run_id = r.run_id
             WHERE r.result_seq > COALESCE(c.last_result_seq, -9223372036854775808)
             ORDER BY 1, 2, 3, 4",
        )?;
        rep.open_runs = self.open_saksi_fill_runs()?;

        let mut st = conn
            .prepare(
                "SELECT result_seq, run_id, signal_id, cohort, account_id, input_json,
                        input_sha256, price_record_sha256, output_json, output_sha256, status,
                        account_ccy, total_pnl, r_multiple, recorded_at
                 FROM saksi_fill_results ORDER BY run_id, signal_id, cohort, account_id",
            )
            .map_err(storage_err)?;
        let rows = st
            .query_map([], stored_of)
            .map_err(storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_err)?;
        for r in &rows {
            let key = SaksiResultKey {
                run_id: r.run_id.clone(),
                signal_id: r.signal_id.clone(),
                cohort: r.cohort.clone(),
                account_id: r.account_id.clone(),
            };
            if sha256_hex_bytes(r.input_json.as_bytes()) != r.input_sha256 {
                rep.hash_mismatches.push((key.clone(), "input".into()));
            }
            if sha256_hex_bytes(r.output_json.as_bytes()) != r.output_sha256 {
                rep.hash_mismatches.push((key.clone(), "output".into()));
            }
            let record = match self.data_dir() {
                Some(_) => self
                    .read_saksi_price_record(&r.price_record_sha256)
                    .ok()
                    .flatten(),
                None => None,
            };
            if record.map(|b| sha256_hex_bytes(&b)).as_deref() != Some(&r.price_record_sha256) {
                rep.hash_mismatches
                    .push((key.clone(), "price_record".into()));
            }
            for col in summary_mismatch(
                &r.input_json,
                &r.output_json,
                [
                    ("status", Some(r.status.as_str())),
                    ("account_ccy", Some(r.account_ccy.as_str())),
                    ("total_pnl", r.total_pnl.as_deref()),
                    ("r_multiple", r.r_multiple.as_deref()),
                ],
            ) {
                rep.summary_mismatches.push((key.clone(), col));
            }
        }

        let mut st = conn
            .prepare(&format!(
                "SELECT {CLOSURE_COLUMNS} FROM saksi_fill_run_closures ORDER BY run_id"
            ))
            .map_err(storage_err)?;
        let closures = st
            .query_map([], closure_of)
            .map_err(storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_err)?;
        for c in &closures {
            let rows: Vec<DigestRow> = digest_rows(conn, &c.run_id)?
                .into_iter()
                .filter(|r| c.last_result_seq.is_some_and(|last| r.0 <= last))
                .collect();
            let (digest, counts) = digest_and_counts(&c.run_id, &rows);
            if digest != c.results_digest_sha256 {
                rep.digest_mismatches
                    .push((c.run_id.clone(), "results_digest".into()));
            }
            let (expected, abstain) = signal_counts(conn, &c.run_id)?;
            if c.result_count != rows.len() as i64
                || c.expected_count != expected
                || c.abstain_count != abstain
                || c.counts_json != counts_json(&counts, abstain, c.missing_count)
            {
                rep.digest_mismatches
                    .push((c.run_id.clone(), "counts".into()));
            }
        }
        let mut st = conn
            .prepare("SELECT run_id, manifest_json, manifest_sha256 FROM saksi_fill_runs ORDER BY run_id")
            .map_err(storage_err)?;
        let runs = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(storage_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_err)?;
        for (run_id, manifest, sha) in runs {
            if sha256_hex_bytes(manifest.as_bytes()) != sha {
                rep.digest_mismatches.push((run_id, "manifest".into()));
            }
        }
        Ok(rep)
    }
}

fn stored_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<SaksiFillStoredResult> {
    Ok(SaksiFillStoredResult {
        result_seq: r.get(0)?,
        run_id: r.get(1)?,
        signal_id: r.get(2)?,
        cohort: r.get(3)?,
        account_id: r.get(4)?,
        input_json: r.get(5)?,
        input_sha256: r.get(6)?,
        price_record_sha256: r.get(7)?,
        output_json: r.get(8)?,
        output_sha256: r.get(9)?,
        status: r.get(10)?,
        account_ccy: r.get(11)?,
        total_pnl: r.get(12)?,
        r_multiple: r.get(13)?,
        recorded_at: r.get(14)?,
    })
}

fn run_state(conn: &rusqlite::Connection, run_id: &str) -> DomainResult<Option<SaksiFillRunState>> {
    let row: Option<Option<String>> = conn
        .query_row(
            "SELECT (SELECT outcome FROM saksi_fill_run_closures c WHERE c.run_id = r.run_id)
             FROM saksi_fill_runs r WHERE r.run_id = ?1",
            params![run_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_err)?;
    Ok(row.map(|o| match o.as_deref() {
        None => SaksiFillRunState::Open,
        Some("CLOSED") => SaksiFillRunState::Closed,
        Some(_) => SaksiFillRunState::Abandoned,
    }))
}

fn read_file(path: &Path) -> DomainResult<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(DomainError::StorageError(format!(
            "failed to read '{}': {e}",
            path.display()
        ))),
    }
}
