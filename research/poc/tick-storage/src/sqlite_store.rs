//! Candidate A: SQLite period-database (`WITHOUT ROWID` + WAL + batch integrity metadata
//! + ledger retention guard).

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};

use crate::common::{checksum_ticks, IntegrityError, TickRecord};

pub struct SqliteTickStore {
    db_path: PathBuf,
    conn: Connection,
    next_seq: u64,
}

impl SqliteTickStore {
    pub fn open(db_path: &Path) -> Result<Self, IntegrityError> {
        if let Some(p) = db_path.parent() {
            fs::create_dir_all(p).map_err(|e| IntegrityError::Io(e.to_string()))?;
        }
        let conn = Connection::open(db_path).map_err(|e| IntegrityError::Storage(e.to_string()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS tick_batches (
                 seq_no        INTEGER PRIMARY KEY,
                 period_id     TEXT NOT NULL,
                 min_ts_us     INTEGER NOT NULL,
                 max_ts_us     INTEGER NOT NULL,
                 record_count  INTEGER NOT NULL,
                 sha256_hex    TEXT NOT NULL,
                 archived      INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS ticks (
                 seq_no         INTEGER NOT NULL,
                 row_in_batch   INTEGER NOT NULL,
                 instrument_idx INTEGER NOT NULL,
                 ts_us          INTEGER NOT NULL,
                 bid_pts        INTEGER NOT NULL,
                 ask_pts        INTEGER NOT NULL,
                 PRIMARY KEY (seq_no, row_in_batch)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS idx_ticks_inst_ts ON ticks(instrument_idx, ts_us);
             CREATE TABLE IF NOT EXISTS ledger_batch_refs (
                 ledger_ref_id TEXT PRIMARY KEY,
                 period_id     TEXT NOT NULL
             );
             CREATE TRIGGER IF NOT EXISTS trg_block_delete_referenced_batch
             BEFORE DELETE ON tick_batches
             WHEN EXISTS (SELECT 1 FROM ledger_batch_refs WHERE period_id = OLD.period_id)
             BEGIN
                 SELECT RAISE(ABORT, 'period is referenced by evidence ledger');
             END;",
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        let max_seq: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(seq_no), 0) FROM tick_batches",
                [],
                |r| r.get(0),
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        Ok(Self {
            db_path: db_path.to_path_buf(),
            conn,
            next_seq: (max_seq as u64) + 1,
        })
    }

    pub fn open_readonly(db_path: &Path) -> Result<Connection, IntegrityError> {
        let conn = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(conn)
    }

    pub fn append_batch(
        &mut self,
        period_id: &str,
        ticks: &[TickRecord],
    ) -> Result<u64, IntegrityError> {
        if ticks.is_empty() {
            return Ok(self.next_seq.saturating_sub(1));
        }
        let seq = self.next_seq;
        let min_ts = ticks.iter().map(|t| t.ts_us).min().unwrap_or(0);
        let max_ts = ticks.iter().map(|t| t.ts_us).max().unwrap_or(0);
        let sha_hex = hex::encode(checksum_ticks(ticks));

        let tx = self
            .conn
            .transaction()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO tick_batches (seq_no, period_id, min_ts_us, max_ts_us, record_count, sha256_hex)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![seq as i64, period_id, min_ts, max_ts, ticks.len() as i64, sha_hex],
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO ticks (seq_no, row_in_batch, instrument_idx, ts_us, bid_pts, ask_pts)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| IntegrityError::Storage(e.to_string()))?;
            for (i, t) in ticks.iter().enumerate() {
                stmt.execute(params![
                    seq as i64,
                    i as i64,
                    i64::from(t.instrument_idx),
                    t.ts_us,
                    t.bid_pts,
                    t.ask_pts
                ])
                .map_err(|e| IntegrityError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        self.next_seq += 1;
        Ok(seq)
    }

    /// Reads all ticks sequentially in `(seq_no, row_in_batch)` order.
    pub fn read_all_sequential(&self) -> Result<Vec<TickRecord>, IntegrityError> {
        let mut stmt = self
            .conn
            .prepare("SELECT instrument_idx, ts_us, bid_pts, ask_pts FROM ticks ORDER BY seq_no ASC, row_in_batch ASC")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TickRecord {
                    instrument_idx: r.get::<_, i64>(0)? as u16,
                    ts_us: r.get(1)?,
                    bid_pts: r.get(2)?,
                    ask_pts: r.get(3)?,
                })
            })
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| IntegrityError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Verifies sequence contiguity, record counts, and per-batch SHA-256 checksums.
    pub fn verify_integrity(&self) -> Result<(u64, usize), IntegrityError> {
        // Also run SQLite quick_check to detect truncated DB files.
        let qc: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|e| IntegrityError::Truncated {
                detail: format!("sqlite quick_check failed: {e}"),
            })?;
        if qc != "ok" {
            return Err(IntegrityError::Truncated {
                detail: format!("sqlite quick_check returned '{qc}'"),
            });
        }

        let mut bstmt = self
            .conn
            .prepare(
                "SELECT seq_no, record_count, sha256_hex FROM tick_batches ORDER BY seq_no ASC",
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let batches: Vec<(u64, u32, String)> = bstmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, i64>(1)? as u32,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| IntegrityError::Storage(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        let mut total_ticks = 0usize;
        let mut tstmt = self
            .conn
            .prepare("SELECT instrument_idx, ts_us, bid_pts, ask_pts FROM ticks WHERE seq_no = ?1 ORDER BY row_in_batch ASC")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        for (expected_seq, (seq, expected_count, expected_sha)) in (1u64..).zip(batches.iter()) {
            if *seq != expected_seq {
                return Err(IntegrityError::SequenceGap {
                    expected: expected_seq,
                    actual: *seq,
                });
            }
            let ticks: Vec<TickRecord> = tstmt
                .query_map(params![*seq as i64], |r| {
                    Ok(TickRecord {
                        instrument_idx: r.get::<_, i64>(0)? as u16,
                        ts_us: r.get(1)?,
                        bid_pts: r.get(2)?,
                        ask_pts: r.get(3)?,
                    })
                })
                .map_err(|e| IntegrityError::Storage(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| IntegrityError::Storage(e.to_string()))?;

            if ticks.len() as u32 != *expected_count {
                return Err(IntegrityError::RecordCountMismatch {
                    seq: *seq,
                    expected: *expected_count,
                    actual: ticks.len() as u32,
                });
            }
            let actual_sha = hex::encode(checksum_ticks(&ticks));
            if actual_sha != *expected_sha {
                return Err(IntegrityError::ChecksumMismatch {
                    seq: *seq,
                    expected: expected_sha.clone(),
                    actual: actual_sha,
                });
            }
            total_ticks += ticks.len();
        }
        Ok((batches.len() as u64, total_ticks))
    }

    pub fn add_ledger_ref(
        &self,
        ledger_ref_id: &str,
        period_id: &str,
    ) -> Result<(), IntegrityError> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO ledger_batch_refs (ledger_ref_id, period_id) VALUES (?1, ?2)",
                params![ledger_ref_id, period_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn is_period_referenced(&self, period_id: &str) -> Result<bool, IntegrityError> {
        let cnt: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM ledger_batch_refs WHERE period_id = ?1",
                params![period_id],
                |r| r.get(0),
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(cnt > 0)
    }

    pub fn delete_period(&self, period_id: &str) -> Result<(), IntegrityError> {
        if self.is_period_referenced(period_id)? {
            return Err(IntegrityError::LedgerRetentionBlocked {
                segment_id: period_id.to_string(),
            });
        }
        self.conn
            .execute(
                "DELETE FROM ticks WHERE seq_no IN (SELECT seq_no FROM tick_batches WHERE period_id = ?1)",
                params![period_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "DELETE FROM tick_batches WHERE period_id = ?1",
                params![period_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Archives an unreferenced SQLite period DB to `archive_path`, returning its SHA-256 hash.
    pub fn archive_db_file(
        &self,
        period_id: &str,
        archive_path: &Path,
    ) -> Result<String, IntegrityError> {
        if self.is_period_referenced(period_id)? {
            return Err(IntegrityError::LedgerRetentionBlocked {
                segment_id: period_id.to_string(),
            });
        }
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let bytes = fs::read(&self.db_path).map_err(|e| IntegrityError::Io(e.to_string()))?;
        let sha = hex::encode(Sha256::digest(&bytes));
        fs::write(archive_path, &bytes).map_err(|e| IntegrityError::Io(e.to_string()))?;
        Ok(sha)
    }

    pub fn total_disk_bytes(&self) -> u64 {
        let mut total = 0u64;
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{}", self.db_path.display(), suffix));
            if let Ok(m) = fs::metadata(&p) {
                total += m.len();
            }
        }
        total
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}
