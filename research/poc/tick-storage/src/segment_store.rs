//! Candidate B: Append-only compressed binary tick segments (`.atks`, delta-encoded +
//! zlib lossless) indexed by SQLite (`tick_segments`, `tick_segment_frames`,
//! `ledger_segment_refs`).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};

use crate::common::{checksum_ticks, IntegrityError, TickRecord};

pub const FRAME_MAGIC: [u8; 4] = *b"ATKS";
/// Header size: 4 (magic) + 8 (seq) + 4 (count) + 8 (min_ts) + 8 (max_ts) + 4 (payload_len) + 32 (sha256) = 68 bytes.
pub const FRAME_HEADER_LEN: usize = 68;

/// Encodes a tick batch with lossless delta encoding + zlib compression.
fn encode_payload(ticks: &[TickRecord]) -> Result<Vec<u8>, IntegrityError> {
    let mut raw = Vec::with_capacity(ticks.len() * 26);
    let mut prev_ts = 0i64;
    let mut prev_bid = [0i64; 16];
    for t in ticks {
        let idx = usize::from(t.instrument_idx);
        let d_ts = t.ts_us.wrapping_sub(prev_ts);
        prev_ts = t.ts_us;
        let pb = if idx < prev_bid.len() {
            prev_bid[idx]
        } else {
            0
        };
        let d_bid = t.bid_pts.wrapping_sub(pb);
        if idx < prev_bid.len() {
            prev_bid[idx] = t.bid_pts;
        }
        let spread = t.ask_pts.wrapping_sub(t.bid_pts);

        raw.extend_from_slice(&t.instrument_idx.to_le_bytes());
        write_varint_zigzag(&mut raw, d_ts);
        write_varint_zigzag(&mut raw, d_bid);
        write_varint_zigzag(&mut raw, spread);
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw)
        .map_err(|e| IntegrityError::Io(e.to_string()))?;
    enc.finish().map_err(|e| IntegrityError::Io(e.to_string()))
}

fn decode_payload(
    compressed: &[u8],
    expected_count: usize,
) -> Result<Vec<TickRecord>, IntegrityError> {
    let mut dec = ZlibDecoder::new(compressed);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| IntegrityError::Truncated {
            detail: format!("zlib decode error: {e}"),
        })?;

    let mut out = Vec::with_capacity(expected_count);
    let mut pos = 0usize;
    let mut prev_ts = 0i64;
    let mut prev_bid = [0i64; 16];
    while pos < raw.len() {
        if pos + 2 > raw.len() {
            return Err(IntegrityError::Truncated {
                detail: "truncated instrument_idx in decoded payload".to_string(),
            });
        }
        let inst = u16::from_le_bytes([raw[pos], raw[pos + 1]]);
        pos += 2;
        let d_ts = read_varint_zigzag(&raw, &mut pos)?;
        let d_bid = read_varint_zigzag(&raw, &mut pos)?;
        let spread = read_varint_zigzag(&raw, &mut pos)?;

        let ts_us = prev_ts.wrapping_add(d_ts);
        prev_ts = ts_us;
        let idx = usize::from(inst);
        let pb = if idx < prev_bid.len() {
            prev_bid[idx]
        } else {
            0
        };
        let bid_pts = pb.wrapping_add(d_bid);
        if idx < prev_bid.len() {
            prev_bid[idx] = bid_pts;
        }
        let ask_pts = bid_pts.wrapping_add(spread);
        out.push(TickRecord {
            instrument_idx: inst,
            ts_us,
            bid_pts,
            ask_pts,
        });
    }
    Ok(out)
}

#[inline]
fn write_varint_zigzag(buf: &mut Vec<u8>, v: i64) {
    let mut u = ((v << 1) ^ (v >> 63)) as u64;
    while u >= 0x80 {
        buf.push(((u as u8) & 0x7F) | 0x80);
        u >>= 7;
    }
    buf.push(u as u8);
}

#[inline]
fn read_varint_zigzag(buf: &[u8], pos: &mut usize) -> Result<i64, IntegrityError> {
    let mut u = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= buf.len() {
            return Err(IntegrityError::Truncated {
                detail: "truncated varint".to_string(),
            });
        }
        let b = buf[*pos];
        *pos += 1;
        u |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift >= 64 {
            return Err(IntegrityError::Truncated {
                detail: "varint overflow".to_string(),
            });
        }
    }
    Ok(((u >> 1) as i64) ^ (-((u & 1) as i64)))
}

pub struct SegmentTickStore {
    root_dir: PathBuf,
    index_db_path: PathBuf,
    conn: Connection,
    next_seq: u64,
}

impl SegmentTickStore {
    pub fn open(root_dir: &Path) -> Result<Self, IntegrityError> {
        fs::create_dir_all(root_dir).map_err(|e| IntegrityError::Io(e.to_string()))?;
        let index_db_path = root_dir.join("tick_index.sqlite");
        let conn =
            Connection::open(&index_db_path).map_err(|e| IntegrityError::Storage(e.to_string()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS tick_segments (
                 segment_id    TEXT PRIMARY KEY,
                 file_name     TEXT NOT NULL,
                 min_ts_us     INTEGER NOT NULL,
                 max_ts_us     INTEGER NOT NULL,
                 record_count  INTEGER NOT NULL,
                 frame_count   INTEGER NOT NULL,
                 sha256_hex    TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS tick_frames (
                 seq_no        INTEGER PRIMARY KEY,
                 segment_id    TEXT NOT NULL,
                 file_offset   INTEGER NOT NULL,
                 byte_len      INTEGER NOT NULL,
                 min_ts_us     INTEGER NOT NULL,
                 max_ts_us     INTEGER NOT NULL,
                 record_count  INTEGER NOT NULL,
                 sha256_hex    TEXT NOT NULL,
                 FOREIGN KEY (segment_id) REFERENCES tick_segments(segment_id)
             );
             CREATE INDEX IF NOT EXISTS idx_tick_frames_seg ON tick_frames(segment_id, min_ts_us);
             CREATE TABLE IF NOT EXISTS ledger_segment_refs (
                 ledger_ref_id TEXT PRIMARY KEY,
                 segment_id    TEXT NOT NULL,
                 FOREIGN KEY (segment_id) REFERENCES tick_segments(segment_id)
             );
             CREATE TRIGGER IF NOT EXISTS trg_block_delete_referenced_segment
             BEFORE DELETE ON tick_segments
             WHEN EXISTS (SELECT 1 FROM ledger_segment_refs WHERE segment_id = OLD.segment_id)
             BEGIN
                 SELECT RAISE(ABORT, 'segment is referenced by evidence ledger');
             END;",
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        let max_seq: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(seq_no), 0) FROM tick_frames",
                [],
                |r| r.get(0),
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        Ok(Self {
            root_dir: root_dir.to_path_buf(),
            index_db_path,
            conn,
            next_seq: (max_seq as u64) + 1,
        })
    }

    pub fn open_readonly_index(root_dir: &Path) -> Result<Connection, IntegrityError> {
        let index_db_path = root_dir.join("tick_index.sqlite");
        let conn = Connection::open_with_flags(
            &index_db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(conn)
    }

    pub fn segment_path(&self, segment_id: &str) -> PathBuf {
        self.root_dir.join(format!("{segment_id}.atks"))
    }

    pub fn append_batch(
        &mut self,
        segment_id: &str,
        ticks: &[TickRecord],
    ) -> Result<u64, IntegrityError> {
        if ticks.is_empty() {
            return Ok(self.next_seq.saturating_sub(1));
        }
        let seq = self.next_seq;
        let min_ts = ticks.iter().map(|t| t.ts_us).min().unwrap_or(0);
        let max_ts = ticks.iter().map(|t| t.ts_us).max().unwrap_or(0);
        let sha_bytes = checksum_ticks(ticks);
        let sha_hex = hex::encode(sha_bytes);
        let payload = encode_payload(ticks)?;

        let seg_path = self.segment_path(segment_id);
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&seg_path)
            .map_err(|e| IntegrityError::Io(e.to_string()))?;
        let offset = file
            .seek(SeekFrom::End(0))
            .map_err(|e| IntegrityError::Io(e.to_string()))?;

        let mut header = [0u8; FRAME_HEADER_LEN];
        header[0..4].copy_from_slice(&FRAME_MAGIC);
        header[4..12].copy_from_slice(&seq.to_le_bytes());
        header[12..16].copy_from_slice(&(ticks.len() as u32).to_le_bytes());
        header[16..24].copy_from_slice(&min_ts.to_le_bytes());
        header[24..32].copy_from_slice(&max_ts.to_le_bytes());
        header[32..36].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        header[36..68].copy_from_slice(&sha_bytes);

        file.write_all(&header)
            .map_err(|e| IntegrityError::Io(e.to_string()))?;
        file.write_all(&payload)
            .map_err(|e| IntegrityError::Io(e.to_string()))?;
        file.flush()
            .map_err(|e| IntegrityError::Io(e.to_string()))?;

        let byte_len = (FRAME_HEADER_LEN + payload.len()) as u64;
        let tx = self
            .conn
            .transaction()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO tick_segments (segment_id, file_name, min_ts_us, max_ts_us, record_count, frame_count)
             VALUES (?1, ?2, ?3, ?4, ?5, 1)
             ON CONFLICT(segment_id) DO UPDATE SET
                 min_ts_us = MIN(min_ts_us, excluded.min_ts_us),
                 max_ts_us = MAX(max_ts_us, excluded.max_ts_us),
                 record_count = record_count + excluded.record_count,
                 frame_count = frame_count + 1",
            params![
                segment_id,
                format!("{segment_id}.atks"),
                min_ts,
                max_ts,
                ticks.len() as i64
            ],
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO tick_frames (seq_no, segment_id, file_offset, byte_len, min_ts_us, max_ts_us, record_count, sha256_hex)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                seq as i64,
                segment_id,
                offset as i64,
                byte_len as i64,
                min_ts,
                max_ts,
                ticks.len() as i64,
                sha_hex
            ],
        )
        .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        self.next_seq += 1;
        Ok(seq)
    }

    /// Scans and verifies every frame in a segment file: magic, truncation, sequence
    /// contiguity, record count, and SHA-256 checksum. Returns all decoded ticks.
    pub fn read_and_verify_segment(
        &self,
        segment_id: &str,
        expected_start_seq: u64,
    ) -> Result<(Vec<TickRecord>, u64), IntegrityError> {
        let seg_path = self.segment_path(segment_id);
        let bytes = fs::read(&seg_path).map_err(|e| IntegrityError::Io(e.to_string()))?;
        verify_and_decode_segment_bytes(&bytes, expected_start_seq)
    }

    pub fn verify_all(&self) -> Result<(u64, usize), IntegrityError> {
        let mut stmt = self
            .conn
            .prepare("SELECT segment_id FROM tick_segments ORDER BY segment_id ASC")
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let seg_ids: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| IntegrityError::Storage(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;

        let mut expected_seq = 1u64;
        let mut total_frames = 0u64;
        let mut total_ticks = 0usize;
        for seg_id in seg_ids {
            let (ticks, frames) = self.read_and_verify_segment(&seg_id, expected_seq)?;
            total_frames += frames;
            total_ticks += ticks.len();
            expected_seq += frames;
        }
        Ok((total_frames, total_ticks))
    }

    pub fn add_ledger_ref(
        &self,
        ledger_ref_id: &str,
        segment_id: &str,
    ) -> Result<(), IntegrityError> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO ledger_segment_refs (ledger_ref_id, segment_id) VALUES (?1, ?2)",
                params![ledger_ref_id, segment_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn is_segment_referenced(&self, segment_id: &str) -> Result<bool, IntegrityError> {
        let cnt: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM ledger_segment_refs WHERE segment_id = ?1",
                params![segment_id],
                |r| r.get(0),
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        Ok(cnt > 0)
    }

    pub fn delete_segment(&self, segment_id: &str) -> Result<(), IntegrityError> {
        if self.is_segment_referenced(segment_id)? {
            return Err(IntegrityError::LedgerRetentionBlocked {
                segment_id: segment_id.to_string(),
            });
        }
        self.conn
            .execute(
                "DELETE FROM tick_frames WHERE segment_id = ?1",
                params![segment_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "DELETE FROM tick_segments WHERE segment_id = ?1",
                params![segment_id],
            )
            .map_err(|e| IntegrityError::Storage(e.to_string()))?;
        let p = self.segment_path(segment_id);
        if p.exists() {
            fs::remove_file(p).map_err(|e| IntegrityError::Io(e.to_string()))?;
        }
        Ok(())
    }

    pub fn archive_and_verify_segment(
        &self,
        segment_id: &str,
        archive_path: &Path,
    ) -> Result<String, IntegrityError> {
        if self.is_segment_referenced(segment_id)? {
            return Err(IntegrityError::LedgerRetentionBlocked {
                segment_id: segment_id.to_string(),
            });
        }
        let seg_path = self.segment_path(segment_id);
        let bytes = fs::read(&seg_path).map_err(|e| IntegrityError::Io(e.to_string()))?;
        let sha = hex::encode(Sha256::digest(&bytes));
        fs::write(archive_path, &bytes).map_err(|e| IntegrityError::Io(e.to_string()))?;
        Ok(sha)
    }

    pub fn restore_segment_from_archive(
        &self,
        segment_id: &str,
        archive_path: &Path,
        expected_sha256: &str,
    ) -> Result<usize, IntegrityError> {
        let bytes = fs::read(archive_path).map_err(|e| IntegrityError::Io(e.to_string()))?;
        let actual_sha = hex::encode(Sha256::digest(&bytes));
        if actual_sha != expected_sha256 {
            return Err(IntegrityError::ChecksumMismatch {
                seq: 0,
                expected: expected_sha256.to_string(),
                actual: actual_sha,
            });
        }
        let seg_path = self.segment_path(segment_id);
        fs::write(&seg_path, &bytes).map_err(|e| IntegrityError::Io(e.to_string()))?;
        let start_seq = if bytes.len() >= 12 {
            u64::from_le_bytes(bytes[4..12].try_into().unwrap())
        } else {
            1
        };
        let (ticks, _) = verify_and_decode_segment_bytes(&bytes, start_seq)?;
        Ok(ticks.len())
    }

    pub fn total_disk_bytes(&self) -> u64 {
        let mut total = 0u64;
        if let Ok(entries) = fs::read_dir(&self.root_dir) {
            for e in entries.flatten() {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        total += m.len();
                    }
                }
            }
        }
        total
    }

    pub fn index_db_path(&self) -> &Path {
        &self.index_db_path
    }
}

/// Pure segment-bytes verifier and decoder (used for both live reads and negative/mutation tests).
pub fn verify_and_decode_segment_bytes(
    bytes: &[u8],
    expected_start_seq: u64,
) -> Result<(Vec<TickRecord>, u64), IntegrityError> {
    let mut pos = 0usize;
    let mut expected_seq = expected_start_seq;
    let mut frames = 0u64;
    let mut all_ticks = Vec::new();

    while pos < bytes.len() {
        if pos + FRAME_HEADER_LEN > bytes.len() {
            return Err(IntegrityError::Truncated {
                detail: format!(
                    "truncated frame header at byte offset {pos} (remaining {} < {FRAME_HEADER_LEN})",
                    bytes.len() - pos
                ),
            });
        }
        let magic = &bytes[pos..pos + 4];
        if magic != FRAME_MAGIC {
            return Err(IntegrityError::Truncated {
                detail: format!("invalid frame magic at byte offset {pos}"),
            });
        }
        let seq = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap());
        let rec_count = u32::from_le_bytes(bytes[pos + 12..pos + 16].try_into().unwrap());
        let payload_len =
            u32::from_le_bytes(bytes[pos + 32..pos + 36].try_into().unwrap()) as usize;
        let expected_sha = &bytes[pos + 36..pos + 68];

        if seq != expected_seq {
            return Err(IntegrityError::SequenceGap {
                expected: expected_seq,
                actual: seq,
            });
        }

        let payload_start = pos + FRAME_HEADER_LEN;
        let payload_end = payload_start + payload_len;
        if payload_end > bytes.len() {
            return Err(IntegrityError::Truncated {
                detail: format!(
                    "truncated frame payload at seq {seq}: need {payload_len} bytes, have {}",
                    bytes.len() - payload_start
                ),
            });
        }

        let ticks = decode_payload(&bytes[payload_start..payload_end], rec_count as usize)?;
        if ticks.len() as u32 != rec_count {
            return Err(IntegrityError::RecordCountMismatch {
                seq,
                expected: rec_count,
                actual: ticks.len() as u32,
            });
        }

        let actual_sha = checksum_ticks(&ticks);
        if actual_sha.as_slice() != expected_sha {
            return Err(IntegrityError::ChecksumMismatch {
                seq,
                expected: hex::encode(expected_sha),
                actual: hex::encode(actual_sha),
            });
        }

        all_ticks.extend(ticks);
        pos = payload_end;
        expected_seq += 1;
        frames += 1;
    }

    Ok((all_ticks, frames))
}

/// Scans a segment file after a hard crash and reports the number of intact prefix frames
/// plus whether a trailing truncated/corrupt frame was detected.
pub fn inspect_segment_after_crash(path: &Path) -> Result<(u64, usize, bool), IntegrityError> {
    let mut f = File::open(path).map_err(|e| IntegrityError::Io(e.to_string()))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)
        .map_err(|e| IntegrityError::Io(e.to_string()))?;

    let mut pos = 0usize;
    let mut expected_seq = 1u64;
    let mut intact_frames = 0u64;
    let mut intact_ticks = 0usize;

    while pos < bytes.len() {
        if pos + FRAME_HEADER_LEN > bytes.len() {
            return Ok((intact_frames, intact_ticks, true));
        }
        if bytes[pos..pos + 4] != FRAME_MAGIC {
            return Ok((intact_frames, intact_ticks, true));
        }
        let seq = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap());
        let rec_count = u32::from_le_bytes(bytes[pos + 12..pos + 16].try_into().unwrap());
        let payload_len =
            u32::from_le_bytes(bytes[pos + 32..pos + 36].try_into().unwrap()) as usize;
        let expected_sha = &bytes[pos + 36..pos + 68];
        if seq != expected_seq || pos + FRAME_HEADER_LEN + payload_len > bytes.len() {
            return Ok((intact_frames, intact_ticks, true));
        }
        let payload = &bytes[pos + FRAME_HEADER_LEN..pos + FRAME_HEADER_LEN + payload_len];
        let Ok(ticks) = decode_payload(payload, rec_count as usize) else {
            return Ok((intact_frames, intact_ticks, true));
        };
        if ticks.len() as u32 != rec_count || checksum_ticks(&ticks).as_slice() != expected_sha {
            return Ok((intact_frames, intact_ticks, true));
        }
        intact_frames += 1;
        intact_ticks += ticks.len();
        expected_seq += 1;
        pos += FRAME_HEADER_LEN + payload_len;
    }

    Ok((intact_frames, intact_ticks, false))
}
