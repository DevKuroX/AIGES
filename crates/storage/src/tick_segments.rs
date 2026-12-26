//! Production `.atks` tick segment storage & SQLite index (A-11, F-35, F-36, F-37, FR-DATA-11, TO-07).
//!
//! Each `.atks` file is an append-only sequence of self-verifying frames:
//! - **v1 (`ATKS`):** legacy format with single `ts_us` (`receive_ts_us`, `event_ts_us = None`);
//!   fully readable by `verify_atks_bytes` so weekend v1 segments remain intact & readable.
//! - **v2 (`ATK2`):** dual-timestamp format storing mandatory `receive_ts_us` (delta+zigzag varint)
//!   and optional `event_ts_us` (1-bit-per-tick presence bitmap + delta+zigzag varint only when
//!   present, NEVER filled with local clock), plus `bid_pts` and `spread_pts`, compressed with zlib.
//!   68-byte header: magic `"ATK2"` (4B), `seq_no` (u64 LE), `record_count` (u32 LE),
//!   `min_receive_ts_us` (i64 LE), `max_receive_ts_us` (i64 LE), `payload_len` (u32 LE), `sha256` (32B).
//!   SHA-256 covers `receive_ts_us`, `event_ts_us` presence + value, `bid_pts`, and `ask_pts`.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aiges_domain::{utc_to_text, DomainError, DomainResult};
use chrono::{DateTime, Utc};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SqliteMarketStore;

pub const ATKS_MAGIC: [u8; 4] = *b"ATKS";
pub const ATKS_MAGIC_V2: [u8; 4] = *b"ATK2";
pub const ATKS_HEADER_LEN: usize = 68;
pub const ATKS_FORMAT_VERSION_V1: i64 = 1;
pub const ATKS_FORMAT_VERSION_V2: i64 = 2;

/// Lossless bid/ask tick record (integer points + mandatory local `receive_ts_us` + optional
/// provider `event_ts_us`, never defaulted to local clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTick {
    pub receive_ts_us: i64,
    pub event_ts_us: Option<i64>,
    pub bid_pts: i64,
    pub ask_pts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickGapEventRow {
    pub instrument: String,
    pub event_kind: String,
    pub start_utc: String,
    pub end_utc: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickRejectionRow {
    pub instrument: String,
    pub reason: String,
    pub receive_ts_utc: String,
    pub raw_bid: Option<String>,
    pub raw_ask: Option<String>,
    pub raw_event_ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupScanReport {
    pub segments_scanned: usize,
    pub intact_segments: usize,
    pub truncated_or_corrupt_segments: Vec<String>,
    pub total_verified_frames: u64,
    pub total_verified_ticks: usize,
    /// `.atks` files in the segment directory that the index does not know.
    #[serde(default)]
    pub unindexed_files: Vec<String>,
}

fn next_frame_seq(conn: &Connection) -> DomainResult<u64> {
    let max_seq: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq_no), 0) FROM tick_frames",
            [],
            |r| r.get(0),
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    Ok((max_seq as u64) + 1)
}

/// Makes a newly created segment file name durable. Windows cannot open a directory as a file
/// and does not need this.
fn sync_new_file_name(dir: &Path) -> std::io::Result<()> {
    if cfg!(unix) {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// True when the file holds exactly the frames the index acknowledged: same offsets, lengths
/// and headers, and nothing before, between or after them. The frame contents are checked by
/// [`verify_atks_bytes`]; that alone cannot see whole frames that are missing.
fn file_matches_index(conn: &Connection, segment_id: &str, bytes: &[u8]) -> DomainResult<bool> {
    let storage_err = |e: rusqlite::Error| DomainError::StorageError(e.to_string());
    let (frame_count, record_count): (i64, i64) = conn
        .query_row(
            "SELECT frame_count, record_count FROM tick_segments WHERE segment_id = ?1",
            params![segment_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(storage_err)?;
    let mut stmt = conn
        .prepare(
            "SELECT file_offset, byte_len, seq_no, record_count, min_ts_us, max_ts_us, sha256_hex
             FROM tick_frames WHERE segment_id = ?1 ORDER BY file_offset",
        )
        .map_err(storage_err)?;
    let mut rows = stmt.query(params![segment_id]).map_err(storage_err)?;
    let (mut end, mut frames, mut records) = (0usize, 0i64, 0i64);
    while let Some(r) = rows.next().map_err(storage_err)? {
        let offset: i64 = r.get(0).map_err(storage_err)?;
        let byte_len: i64 = r.get(1).map_err(storage_err)?;
        let seq: i64 = r.get(2).map_err(storage_err)?;
        let frame_records: i64 = r.get(3).map_err(storage_err)?;
        let min_ts: i64 = r.get(4).map_err(storage_err)?;
        let max_ts: i64 = r.get(5).map_err(storage_err)?;
        let sha_hex: String = r.get(6).map_err(storage_err)?;
        let Some(header) = bytes.get(end..end + ATKS_HEADER_LEN) else {
            return Ok(false);
        };
        let same = offset == end as i64
            && header[4..12] == seq.to_le_bytes()
            && header[12..16] == (frame_records as u32).to_le_bytes()
            && header[16..24] == min_ts.to_le_bytes()
            && header[24..32] == max_ts.to_le_bytes()
            && header[32..36] == ((byte_len - ATKS_HEADER_LEN as i64) as u32).to_le_bytes()
            && hex::encode(&header[36..68]) == sha_hex;
        if !same {
            return Ok(false);
        }
        end += byte_len as usize;
        frames += 1;
        records += frame_records;
    }
    Ok(end == bytes.len() && frames == frame_count && records == record_count)
}

/// Legacy v1 checksum (single `ts_us`, `bid_pts`, `ask_pts`).
pub fn checksum_stored_ticks_v1(ticks: &[StoredTick]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for t in ticks {
        hasher.update(t.receive_ts_us.to_le_bytes());
        hasher.update(t.bid_pts.to_le_bytes());
        hasher.update(t.ask_pts.to_le_bytes());
    }
    hasher.finalize().into()
}

/// v2 checksum covering BOTH `receive_ts_us` AND optional `event_ts_us` (presence + value),
/// plus `bid_pts` and `ask_pts` (`F-35`).
pub fn checksum_stored_ticks_v2(ticks: &[StoredTick]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for t in ticks {
        hasher.update(t.receive_ts_us.to_le_bytes());
        match t.event_ts_us {
            Some(ets) => {
                hasher.update([1u8]);
                hasher.update(ets.to_le_bytes());
            }
            None => {
                hasher.update([0u8]);
                hasher.update(0i64.to_le_bytes());
            }
        }
        hasher.update(t.bid_pts.to_le_bytes());
        hasher.update(t.ask_pts.to_le_bytes());
    }
    hasher.finalize().into()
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
fn read_varint_zigzag(buf: &[u8], pos: &mut usize) -> DomainResult<i64> {
    let mut u = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= buf.len() {
            return Err(DomainError::StorageError(
                "truncated varint in .atks".into(),
            ));
        }
        let b = buf[*pos];
        *pos += 1;
        u |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift >= 64 {
            return Err(DomainError::StorageError("varint overflow in .atks".into()));
        }
    }
    Ok(((u >> 1) as i64) ^ (-((u & 1) as i64)))
}

/// Encodes a v1 frame payload (kept for v1 backward-compatibility tests).
#[cfg(test)]
fn encode_ticks_v1_zlib(ticks: &[StoredTick]) -> DomainResult<Vec<u8>> {
    let mut raw = Vec::with_capacity(ticks.len() * 16);
    let mut prev_ts = 0i64;
    let mut prev_bid = 0i64;
    for t in ticks {
        write_varint_zigzag(&mut raw, t.receive_ts_us.wrapping_sub(prev_ts));
        prev_ts = t.receive_ts_us;
        write_varint_zigzag(&mut raw, t.bid_pts.wrapping_sub(prev_bid));
        prev_bid = t.bid_pts;
        write_varint_zigzag(&mut raw, t.ask_pts.wrapping_sub(t.bid_pts));
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw)
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    enc.finish()
        .map_err(|e| DomainError::StorageError(e.to_string()))
}

fn decode_ticks_v1_zlib(compressed: &[u8], expected_count: usize) -> DomainResult<Vec<StoredTick>> {
    let mut dec = ZlibDecoder::new(compressed);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| DomainError::StorageError(format!("corrupt zlib v1 frame: {e}")))?;

    let mut out = Vec::with_capacity(expected_count);
    let mut pos = 0usize;
    let mut prev_ts = 0i64;
    let mut prev_bid = 0i64;
    while pos < raw.len() {
        let d_ts = read_varint_zigzag(&raw, &mut pos)?;
        let d_bid = read_varint_zigzag(&raw, &mut pos)?;
        let spread = read_varint_zigzag(&raw, &mut pos)?;
        let ts_us = prev_ts.wrapping_add(d_ts);
        prev_ts = ts_us;
        let bid_pts = prev_bid.wrapping_add(d_bid);
        prev_bid = bid_pts;
        let ask_pts = bid_pts.wrapping_add(spread);
        out.push(StoredTick {
            receive_ts_us: ts_us,
            event_ts_us: None,
            bid_pts,
            ask_pts,
        });
    }
    Ok(out)
}

fn encode_ticks_v2_zlib(ticks: &[StoredTick]) -> DomainResult<Vec<u8>> {
    let bitmap_len = ticks.len().div_ceil(8);
    let mut raw = Vec::with_capacity(bitmap_len + ticks.len() * 20);
    let mut bitmap = vec![0u8; bitmap_len];
    for (i, t) in ticks.iter().enumerate() {
        if t.event_ts_us.is_some() {
            bitmap[i / 8] |= 1u8 << (i % 8);
        }
    }
    raw.extend_from_slice(&bitmap);

    let mut prev_rx = 0i64;
    let mut prev_ev = 0i64;
    let mut prev_bid = 0i64;
    for t in ticks {
        write_varint_zigzag(&mut raw, t.receive_ts_us.wrapping_sub(prev_rx));
        prev_rx = t.receive_ts_us;
        if let Some(ev) = t.event_ts_us {
            write_varint_zigzag(&mut raw, ev.wrapping_sub(prev_ev));
            prev_ev = ev;
        }
        write_varint_zigzag(&mut raw, t.bid_pts.wrapping_sub(prev_bid));
        prev_bid = t.bid_pts;
        write_varint_zigzag(&mut raw, t.ask_pts.wrapping_sub(t.bid_pts));
    }

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw)
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
    enc.finish()
        .map_err(|e| DomainError::StorageError(e.to_string()))
}

fn decode_ticks_v2_zlib(compressed: &[u8], expected_count: usize) -> DomainResult<Vec<StoredTick>> {
    let mut dec = ZlibDecoder::new(compressed);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| DomainError::StorageError(format!("corrupt zlib v2 frame: {e}")))?;

    let bitmap_len = expected_count.div_ceil(8);
    if raw.len() < bitmap_len {
        return Err(DomainError::StorageError(
            "truncated event_ts bitmap in .atks v2".into(),
        ));
    }
    let bitmap = &raw[..bitmap_len];
    let mut pos = bitmap_len;
    let mut out = Vec::with_capacity(expected_count);
    let mut prev_rx = 0i64;
    let mut prev_ev = 0i64;
    let mut prev_bid = 0i64;

    for i in 0..expected_count {
        let d_rx = read_varint_zigzag(&raw, &mut pos)?;
        let receive_ts_us = prev_rx.wrapping_add(d_rx);
        prev_rx = receive_ts_us;

        let has_ev = (bitmap[i / 8] & (1u8 << (i % 8))) != 0;
        let event_ts_us = if has_ev {
            let d_ev = read_varint_zigzag(&raw, &mut pos)?;
            let ev = prev_ev.wrapping_add(d_ev);
            prev_ev = ev;
            Some(ev)
        } else {
            None
        };

        let d_bid = read_varint_zigzag(&raw, &mut pos)?;
        let spread = read_varint_zigzag(&raw, &mut pos)?;
        let bid_pts = prev_bid.wrapping_add(d_bid);
        prev_bid = bid_pts;
        let ask_pts = bid_pts.wrapping_add(spread);
        out.push(StoredTick {
            receive_ts_us,
            event_ts_us,
            bid_pts,
            ask_pts,
        });
    }
    if pos != raw.len() {
        return Err(DomainError::StorageError(
            "trailing unconsumed bytes in .atks v2 payload".into(),
        ));
    }
    Ok(out)
}

/// Verifies every frame in an `.atks` byte buffer (supports BOTH v1 `"ATKS"` and v2 `"ATK2"`).
/// Returns `(decoded_ticks, verified_frames, has_truncated_or_corrupt_tail)`.
pub fn verify_atks_bytes(bytes: &[u8]) -> (Vec<StoredTick>, u64, bool) {
    let mut pos = 0usize;
    let mut frames = 0u64;
    let mut ticks_all = Vec::new();
    let mut prev_seq: Option<u64> = None;

    while pos < bytes.len() {
        if pos + ATKS_HEADER_LEN > bytes.len() {
            return (ticks_all, frames, true);
        }
        let magic = &bytes[pos..pos + 4];
        let is_v2 = if magic == ATKS_MAGIC_V2 {
            true
        } else if magic == ATKS_MAGIC {
            false
        } else {
            return (ticks_all, frames, true);
        };

        let seq = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap());
        let rec_count = u32::from_le_bytes(bytes[pos + 12..pos + 16].try_into().unwrap());
        let payload_len =
            u32::from_le_bytes(bytes[pos + 32..pos + 36].try_into().unwrap()) as usize;
        let expected_sha = &bytes[pos + 36..pos + 68];

        if let Some(p) = prev_seq {
            if seq <= p {
                return (ticks_all, frames, true);
            }
        }
        let payload_start = pos + ATKS_HEADER_LEN;
        let payload_end = payload_start + payload_len;
        if payload_end > bytes.len() {
            return (ticks_all, frames, true);
        }

        let decoded = if is_v2 {
            decode_ticks_v2_zlib(&bytes[payload_start..payload_end], rec_count as usize)
        } else {
            decode_ticks_v1_zlib(&bytes[payload_start..payload_end], rec_count as usize)
        };
        let Ok(ticks) = decoded else {
            return (ticks_all, frames, true);
        };
        if ticks.len() as u32 != rec_count {
            return (ticks_all, frames, true);
        }
        let actual_sha = if is_v2 {
            checksum_stored_ticks_v2(&ticks)
        } else {
            checksum_stored_ticks_v1(&ticks)
        };
        if actual_sha.as_slice() != expected_sha {
            return (ticks_all, frames, true);
        }
        ticks_all.extend(ticks);
        frames += 1;
        prev_seq = Some(seq);
        pos = payload_end;
    }

    (ticks_all, frames, false)
}

/// Reads and verifies all ticks from an `.atks` segment file (v1 or v2) for replay.
pub fn read_atks_segment_file(path: &Path) -> DomainResult<(Vec<StoredTick>, u64, bool)> {
    let bytes = fs::read(path).map_err(|e| DomainError::StorageError(e.to_string()))?;
    Ok(verify_atks_bytes(&bytes))
}

impl SqliteMarketStore {
    pub fn next_tick_frame_seq(&self) -> DomainResult<u64> {
        next_frame_seq(&self.conn)
    }

    /// Appends one compressed, SHA-256-verified `.atks` v2 frame (`ATK2`) for `segment_id`
    /// and updates the SQLite index (`tick_segments`, `tick_frames`).
    ///
    /// The frame is synced to disk before the index commits, so the index never acknowledges
    /// ticks the file does not hold. When any step fails the file is cut back to its indexed
    /// length, and a file whose length differs from the index is never appended to.
    #[allow(clippy::too_many_arguments)]
    pub fn append_tick_frame(
        &mut self,
        segments_dir: &Path,
        segment_id: &str,
        instrument: &str,
        tier: &str,
        data_label: &str,
        point_digits: u8,
        ticks: &[StoredTick],
    ) -> DomainResult<u64> {
        if ticks.is_empty() {
            return Ok(0);
        }
        fs::create_dir_all(segments_dir).map_err(|e| DomainError::StorageError(e.to_string()))?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        // F-37: only an ACTIVE (or new) segment may grow.
        let existing_status: Option<String> = tx
            .query_row(
                "SELECT status FROM tick_segments WHERE segment_id = ?1",
                params![segment_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        if let Some(status) = existing_status {
            if status != "ACTIVE" {
                return Err(DomainError::StorageError(format!(
                    "segment '{segment_id}' is {status}; refusing to append (start a new segment)"
                )));
            }
        }

        let seq = next_frame_seq(&tx)?;
        let min_ts = ticks.iter().map(|t| t.receive_ts_us).min().unwrap_or(0);
        let max_ts = ticks.iter().map(|t| t.receive_ts_us).max().unwrap_or(0);
        let sha_bytes = checksum_stored_ticks_v2(ticks);
        let sha_hex = hex::encode(sha_bytes);
        let payload = encode_ticks_v2_zlib(ticks)?;

        let file_name = format!("{segment_id}.atks");
        let seg_path = segments_dir.join(&file_name);
        let indexed_len: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(file_offset + byte_len), 0) FROM tick_frames
                 WHERE segment_id = ?1",
                params![segment_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        // Not append mode: on Windows an append-only handle cannot be cut back on failure.
        let mut file = OpenOptions::new()
            .create(indexed_len == 0)
            .write(true)
            .truncate(false)
            .open(&seg_path)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let offset = file
            .seek(SeekFrom::End(0))
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        if offset != indexed_len as u64 {
            return Err(DomainError::StorageError(format!(
                "segment '{segment_id}' file has {offset} bytes but its index ends at {indexed_len}; refusing to append (start a new segment)"
            )));
        }

        let mut header = [0u8; ATKS_HEADER_LEN];
        header[0..4].copy_from_slice(&ATKS_MAGIC_V2);
        header[4..12].copy_from_slice(&seq.to_le_bytes());
        header[12..16].copy_from_slice(&(ticks.len() as u32).to_le_bytes());
        header[16..24].copy_from_slice(&min_ts.to_le_bytes());
        header[24..32].copy_from_slice(&max_ts.to_le_bytes());
        header[32..36].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        header[36..68].copy_from_slice(&sha_bytes);

        let appended = (|| -> DomainResult<()> {
            file.write_all(&header)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            file.write_all(&payload)
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            file.sync_data()
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            if offset == 0 {
                sync_new_file_name(segments_dir)
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
            }

            let byte_len = (ATKS_HEADER_LEN + payload.len()) as u64;
            tx.execute(
            "INSERT INTO tick_segments
             (segment_id, instrument, tier, data_label, point_digits, file_name, min_ts_us, max_ts_us, record_count, frame_count, status, format_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, 'ACTIVE', ?10)
             ON CONFLICT(segment_id) DO UPDATE SET
                 min_ts_us = MIN(min_ts_us, excluded.min_ts_us),
                 max_ts_us = MAX(max_ts_us, excluded.max_ts_us),
                 record_count = record_count + excluded.record_count,
                 frame_count = frame_count + 1",
            params![
                segment_id,
                instrument,
                tier,
                data_label,
                i64::from(point_digits),
                file_name,
                min_ts,
                max_ts,
                ticks.len() as i64,
                ATKS_FORMAT_VERSION_V2
            ],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
            tx.execute(
            "INSERT INTO tick_frames
             (seq_no, segment_id, file_offset, byte_len, min_ts_us, max_ts_us, record_count, sha256_hex)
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
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
            tx.commit()
                .map_err(|e| DomainError::StorageError(e.to_string()))
        })();
        if let Err(cause) = appended {
            // Nothing was acknowledged: remove the unindexed bytes so a retry starts clean.
            return Err(match file.set_len(offset).and_then(|()| file.sync_data()) {
                Ok(()) => cause,
                Err(undo) => DomainError::StorageError(format!(
                    "{cause}; removing the unindexed frame from segment '{segment_id}' also failed: {undo}"
                )),
            });
        }
        Ok(seq)
    }

    /// Scans all non-archived `.atks` segments (v1 and v2) on startup, verifies checksums &
    /// truncation, compares every file with its index, and marks any segment that is damaged,
    /// truncated (also exactly between two frames, or to 0 bytes) or not equal to its index as
    /// `TRUNCATED_RECOVERED`. Files without an index row are reported, never modified.
    pub fn scan_and_verify_tick_segments_on_startup(
        &mut self,
        segments_dir: &Path,
    ) -> DomainResult<StartupScanReport> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT segment_id, file_name FROM tick_segments WHERE status != 'ARCHIVED' ORDER BY segment_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let segs: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| DomainError::StorageError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        drop(stmt);

        let mut report = StartupScanReport {
            segments_scanned: segs.len(),
            intact_segments: 0,
            truncated_or_corrupt_segments: Vec::new(),
            total_verified_frames: 0,
            total_verified_ticks: 0,
            unindexed_files: Vec::new(),
        };
        report.unindexed_files = self.unindexed_segment_files(segments_dir)?;

        for (seg_id, file_name) in segs {
            let p: PathBuf = segments_dir.join(&file_name);
            let bytes = match fs::read(&p) {
                Ok(b) => b,
                Err(_) => {
                    report.truncated_or_corrupt_segments.push(seg_id.clone());
                    self.conn
                        .execute(
                            "UPDATE tick_segments SET status = 'TRUNCATED_RECOVERED' WHERE segment_id = ?1",
                            params![seg_id],
                        )
                        .map_err(|e| DomainError::StorageError(e.to_string()))?;
                    continue;
                }
            };
            let (ticks, frames, corrupt) = verify_atks_bytes(&bytes);
            report.total_verified_frames += frames;
            report.total_verified_ticks += ticks.len();
            if corrupt || !file_matches_index(&self.conn, &seg_id, &bytes)? {
                report.truncated_or_corrupt_segments.push(seg_id.clone());
                self.conn
                    .execute(
                        "UPDATE tick_segments SET status = 'TRUNCATED_RECOVERED' WHERE segment_id = ?1",
                        params![seg_id],
                    )
                    .map_err(|e| DomainError::StorageError(e.to_string()))?;
            } else {
                report.intact_segments += 1;
            }
        }
        Ok(report)
    }

    fn unindexed_segment_files(&self, segments_dir: &Path) -> DomainResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT EXISTS (SELECT 1 FROM tick_segments WHERE file_name = ?1)")
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut unindexed = Vec::new();
        if !segments_dir.exists() {
            return Ok(unindexed);
        }
        let entries =
            fs::read_dir(segments_dir).map_err(|e| DomainError::StorageError(e.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".atks") {
                continue;
            }
            let indexed: bool = stmt
                .query_row(params![name], |r| r.get(0))
                .map_err(|e| DomainError::StorageError(e.to_string()))?;
            if !indexed {
                unindexed.push(name);
            }
        }
        unindexed.sort();
        Ok(unindexed)
    }

    /// Protects `segment_id` from deletion for one ledger entry. An entry may reference several
    /// segments; repeating the same pair changes nothing.
    pub fn add_tick_ledger_ref(
        &self,
        ledger_ref_id: &str,
        segment_id: &str,
        recorded_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        self.conn
            .execute(
                "INSERT INTO ledger_segment_refs (ledger_ref_id, segment_id, recorded_at)
                 SELECT ?1, ?2, ?3
                 WHERE NOT EXISTS (
                     SELECT 1 FROM ledger_segment_refs
                     WHERE ledger_ref_id = ?1
                       AND segment_id = ?2
                 )",
                params![ledger_ref_id, segment_id, utc_to_text(&recorded_at)],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn is_tick_segment_referenced(&self, segment_id: &str) -> DomainResult<bool> {
        let cnt: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM ledger_segment_refs WHERE segment_id = ?1",
                params![segment_id],
                |r| r.get(0),
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(cnt > 0)
    }

    /// Deletes a tick segment only if it is NOT referenced by the Evidence Ledger (FR-DATA-11).
    pub fn delete_tick_segment(&self, segments_dir: &Path, segment_id: &str) -> DomainResult<()> {
        if self.is_tick_segment_referenced(segment_id)? {
            return Err(DomainError::ValidationError(format!(
                "cannot delete tick segment '{segment_id}': referenced by evidence ledger"
            )));
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "DELETE FROM tick_frames WHERE segment_id = ?1",
            params![segment_id],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.execute(
            "DELETE FROM tick_segments WHERE segment_id = ?1",
            params![segment_id],
        )
        .map_err(|e| DomainError::StorageError(e.to_string()))?;
        tx.commit()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let seg_path = segments_dir.join(format!("{segment_id}.atks"));
        if seg_path.exists() {
            fs::remove_file(seg_path).map_err(|e| DomainError::StorageError(e.to_string()))?;
        }
        Ok(())
    }

    pub fn record_tick_gap_event(
        &self,
        instrument: &str,
        event_kind: &str,
        start_utc: DateTime<Utc>,
        end_utc: DateTime<Utc>,
        reason: &str,
        recorded_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        self.conn
            .execute(
                "INSERT INTO tick_gap_events
                 (instrument, event_kind, start_utc, end_utc, reason, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    instrument,
                    event_kind,
                    utc_to_text(&start_utc),
                    utc_to_text(&end_utc),
                    reason,
                    utc_to_text(&recorded_at)
                ],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn load_tick_gap_events(&self) -> DomainResult<Vec<TickGapEventRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT instrument, event_kind, start_utc, end_utc, reason
                 FROM tick_gap_events ORDER BY id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TickGapEventRow {
                    instrument: r.get(0)?,
                    event_kind: r.get(1)?,
                    start_utc: r.get(2)?,
                    end_utc: r.get(3)?,
                    reason: r.get(4)?,
                })
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(rows)
    }

    pub fn record_watchlist_rejection(
        &self,
        instrument: &str,
        tier: &str,
        reason: &str,
        recorded_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        self.conn
            .execute(
                "INSERT INTO tick_watchlist_rejections (instrument, tier, reason, recorded_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![instrument, tier, reason, utc_to_text(&recorded_at)],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Audits a rejected live tick in `tick_rejections` (`F-36`) so rejected ticks are never
    /// silently dropped and never mixed into `.atks` recordings.
    pub fn record_tick_rejection(
        &self,
        instrument: &str,
        reason: &str,
        receive_ts_utc: DateTime<Utc>,
        raw_bid: Option<&str>,
        raw_ask: Option<&str>,
        raw_event_ts: Option<&str>,
    ) -> DomainResult<()> {
        self.conn
            .execute(
                "INSERT INTO tick_rejections
                 (instrument, reason, receive_ts_utc, raw_bid, raw_ask, raw_event_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    instrument,
                    reason,
                    utc_to_text(&receive_ts_utc),
                    raw_bid,
                    raw_ask,
                    raw_event_ts
                ],
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn load_tick_rejections(&self) -> DomainResult<Vec<TickRejectionRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT instrument, reason, receive_ts_utc, raw_bid, raw_ask, raw_event_ts
                 FROM tick_rejections ORDER BY id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TickRejectionRow {
                    instrument: r.get(0)?,
                    reason: r.get(1)?,
                    receive_ts_utc: r.get(2)?,
                    raw_bid: r.get(3)?,
                    raw_ask: r.get(4)?,
                    raw_event_ts: r.get(5)?,
                })
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        Ok(rows)
    }

    /// Returns the `receive_ts_us` of the last VERIFIED tick persisted for `instrument` across
    /// non-archived `.atks` segments (newest segment first), or `None` when none exist.
    /// Segment files are re-verified (`verify_atks_bytes`) so a torn tail from a crash yields
    /// the last intact tick of the valid prefix, never an unverified SQLite index value.
    pub fn latest_verified_tick_receive_ts_us(
        &self,
        instrument: &str,
        segments_dir: &Path,
    ) -> DomainResult<Option<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT file_name FROM tick_segments
                 WHERE instrument = ?1 AND status != 'ARCHIVED'
                 ORDER BY max_ts_us DESC, segment_id DESC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let files = stmt
            .query_map(params![instrument], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::StorageError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        for file_name in files {
            let Ok(bytes) = fs::read(segments_dir.join(&file_name)) else {
                continue;
            };
            let (ticks, _frames, _corrupt) = verify_atks_bytes(&bytes);
            if let Some(last) = ticks.last() {
                return Ok(Some(last.receive_ts_us));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atks_v2_decoder_rejects_trailing_bytes_after_last_tick() {
        let ticks = vec![
            StoredTick {
                receive_ts_us: 1_766_300_000_000_000,
                event_ts_us: Some(1_766_299_999_990_000),
                bid_pts: 117_000,
                ask_pts: 117_012,
            },
            StoredTick {
                receive_ts_us: 1_766_300_000_250_000,
                event_ts_us: None,
                bid_pts: 117_001,
                ask_pts: 117_013,
            },
        ];
        let good = encode_ticks_v2_zlib(&ticks).unwrap();
        assert_eq!(decode_ticks_v2_zlib(&good, ticks.len()).unwrap(), ticks);

        let mut raw = Vec::new();
        ZlibDecoder::new(&good[..]).read_to_end(&mut raw).unwrap();
        raw.push(0x00);
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(&raw).unwrap();
        let padded = enc.finish().unwrap();
        assert!(decode_ticks_v2_zlib(&padded, ticks.len()).is_err());
    }
    use aiges_domain::utc_from_text;

    #[test]
    fn tick_segment_append_startup_scan_detects_truncation_and_checksum_and_blocks_ledger_delete() {
        let dir = std::env::temp_dir().join(format!(
            "aiges-storage-tick-seg-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("aiges.sqlite");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&db_path).unwrap();

        let ticks = vec![
            StoredTick {
                receive_ts_us: 1_766_000_000_000_000,
                event_ts_us: Some(1_765_999_999_950_000),
                bid_pts: 108_500,
                ask_pts: 108_510,
            },
            StoredTick {
                receive_ts_us: 1_766_000_001_000_000,
                event_ts_us: None,
                bid_pts: 108_502,
                ask_pts: 108_512,
            },
        ];
        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-2026-W51",
                "EURUSD",
                "active",
                "live_fx",
                5,
                &ticks,
            )
            .unwrap();

        let scan_ok = store
            .scan_and_verify_tick_segments_on_startup(&seg_dir)
            .unwrap();
        assert_eq!(scan_ok.intact_segments, 1);
        assert!(scan_ok.truncated_or_corrupt_segments.is_empty());
        assert_eq!(scan_ok.total_verified_ticks, 2);

        // Round-trip v2 lossless check: both timestamps preserved and None stays None
        let (decoded, frames, corrupt) =
            read_atks_segment_file(&seg_dir.join("EURUSD-2026-W51.atks")).unwrap();
        assert!(!corrupt);
        assert_eq!(frames, 1);
        assert_eq!(decoded, ticks);
        assert_eq!(decoded[1].event_ts_us, None);

        // Ledger reference blocks delete
        let now = utc_from_text("2026-12-20T07:00:00Z").unwrap();
        store
            .add_tick_ledger_ref("sig-001", "EURUSD-2026-W51", now)
            .unwrap();
        assert!(store
            .delete_tick_segment(&seg_dir, "EURUSD-2026-W51")
            .is_err());

        // Tamper checksum byte -> startup scan detects and marks TRUNCATED_RECOVERED
        let seg_path = seg_dir.join("EURUSD-2026-W51.atks");
        let mut bytes = fs::read(&seg_path).unwrap();
        bytes[40] ^= 0xFF;
        fs::write(&seg_path, &bytes).unwrap();
        let scan_bad = store
            .scan_and_verify_tick_segments_on_startup(&seg_dir)
            .unwrap();
        assert_eq!(scan_bad.intact_segments, 0);
        assert_eq!(
            scan_bad.truncated_or_corrupt_segments,
            vec!["EURUSD-2026-W51".to_string()]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atks_v2_checksum_covers_receive_and_event_ts_and_v1_remains_readable() {
        let t_a = vec![StoredTick {
            receive_ts_us: 1_766_000_000_000_000,
            event_ts_us: Some(1_765_999_999_900_000),
            bid_pts: 108_500,
            ask_pts: 108_510,
        }];
        let t_diff_rx = vec![StoredTick {
            receive_ts_us: 1_766_000_000_000_001,
            event_ts_us: Some(1_765_999_999_900_000),
            bid_pts: 108_500,
            ask_pts: 108_510,
        }];
        let t_diff_ev = vec![StoredTick {
            receive_ts_us: 1_766_000_000_000_000,
            event_ts_us: None,
            bid_pts: 108_500,
            ask_pts: 108_510,
        }];
        assert_ne!(
            checksum_stored_ticks_v2(&t_a),
            checksum_stored_ticks_v2(&t_diff_rx),
            "receive_ts_us must affect v2 checksum"
        );
        assert_ne!(
            checksum_stored_ticks_v2(&t_a),
            checksum_stored_ticks_v2(&t_diff_ev),
            "event_ts_us presence/value must affect v2 checksum"
        );

        // Build a genuine v1 frame ("ATKS") and prove verify_atks_bytes still decodes it cleanly.
        let v1_ticks = vec![StoredTick {
            receive_ts_us: 1_766_100_000_000_000,
            event_ts_us: None,
            bid_pts: 9_800_000,
            ask_pts: 9_801_500,
        }];
        let v1_payload = encode_ticks_v1_zlib(&v1_ticks).unwrap();
        let v1_sha = checksum_stored_ticks_v1(&v1_ticks);
        let mut v1_frame = vec![0u8; ATKS_HEADER_LEN];
        v1_frame[0..4].copy_from_slice(&ATKS_MAGIC);
        v1_frame[4..12].copy_from_slice(&1u64.to_le_bytes());
        v1_frame[12..16].copy_from_slice(&1u32.to_le_bytes());
        v1_frame[16..24].copy_from_slice(&v1_ticks[0].receive_ts_us.to_le_bytes());
        v1_frame[24..32].copy_from_slice(&v1_ticks[0].receive_ts_us.to_le_bytes());
        v1_frame[32..36].copy_from_slice(&(v1_payload.len() as u32).to_le_bytes());
        v1_frame[36..68].copy_from_slice(&v1_sha);
        v1_frame.extend_from_slice(&v1_payload);

        let (decoded_v1, frames_v1, corrupt_v1) = verify_atks_bytes(&v1_frame);
        assert!(!corrupt_v1, "v1 .atks frame must remain readable");
        assert_eq!(frames_v1, 1);
        assert_eq!(decoded_v1, v1_ticks);
    }

    #[test]
    fn tick_rejections_table_records_rejected_ticks_with_raw_text() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        let now = utc_from_text("2026-12-20T08:00:00Z").unwrap();
        store
            .record_tick_rejection(
                "EURUSD",
                "crossed_quote",
                now,
                Some("1.08530"),
                Some("1.08520"),
                Some("2026-12-20T08:00:00Z"),
            )
            .unwrap();
        let rows = store.load_tick_rejections().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instrument, "EURUSD");
        assert_eq!(rows[0].reason, "crossed_quote");
        assert_eq!(rows[0].raw_bid.as_deref(), Some("1.08530"));
        assert_eq!(rows[0].raw_ask.as_deref(), Some("1.08520"));
    }

    #[test]
    fn recovered_segment_is_never_appended_to_and_new_segment_stays_readable() {
        let dir = std::env::temp_dir().join(format!(
            "aiges-storage-tick-recover-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("aiges.sqlite");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let t = |ts: i64| StoredTick {
            receive_ts_us: ts,
            event_ts_us: Some(ts - 100),
            bid_pts: 108_000,
            ask_pts: 108_010,
        };

        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-A",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[t(1), t(2)],
            )
            .unwrap();
        let path = seg_dir.join("EURUSD-A.atks");
        let len = fs::metadata(&path).unwrap().len();
        let f = OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(len - 5).unwrap();
        drop(f);
        let scan = store
            .scan_and_verify_tick_segments_on_startup(&seg_dir)
            .unwrap();
        assert_eq!(
            scan.truncated_or_corrupt_segments,
            vec!["EURUSD-A".to_string()]
        );

        let err = store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-A",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[t(3)],
            )
            .expect_err("append to a TRUNCATED_RECOVERED segment must be refused");
        assert!(err.to_string().contains("refusing to append"), "{err}");

        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-B",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[t(3), t(4)],
            )
            .unwrap();
        let bytes = fs::read(seg_dir.join("EURUSD-B.atks")).unwrap();
        let (ticks, frames, corrupt) = verify_atks_bytes(&bytes);
        assert!(!corrupt);
        assert_eq!((frames, ticks.len()), (1, 2));
        let _ = fs::remove_dir_all(&dir);
    }

    /// P0A-10 investigation helper: reads the local `tick_rejections` audit table READ-ONLY
    /// (`SQLITE_OPEN_READ_ONLY`, never migrates or writes) and prints per-instrument digit-shape
    /// statistics (excess-digit counts, exact-decimal distance in ticks from the nearest
    /// `digits`-decimal value). Raw price text is printed only when `AIGES_P0A10_SHOW_RAW` is
    /// set (local inspection; never committed). Ignored unless `AIGES_P0A10_REJECTION_DB` is set.
    #[test]
    #[ignore]
    fn p0a10_local_rejection_diagnostic() {
        let Ok(db) = std::env::var("AIGES_P0A10_REJECTION_DB") else {
            return;
        };
        let conn = rusqlite::Connection::open_with_flags(
            &db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .unwrap();
        let mut stmt = conn
            .prepare("SELECT instrument, reason, raw_bid, raw_ask FROM tick_rejections ORDER BY id")
            .unwrap();
        #[derive(Default)]
        struct Agg {
            total: u64,
            bid_excess: u64,
            ask_excess: u64,
            bid_within_noise: u64,
            ask_within_noise: u64,
            bid_real_extra: u64,
            ask_real_extra: u64,
            sig_digits: std::collections::BTreeMap<usize, u64>,
            frac_lens: std::collections::BTreeMap<usize, u64>,
            max_noise_ticks: f64,
            samples: Vec<(String, String, String)>,
        }
        let mut by_inst: std::collections::BTreeMap<String, Agg> = Default::default();
        fn digits_for(inst: &str) -> usize {
            if inst == "USDJPY" {
                3
            } else {
                5
            }
        }
        fn sig_digits(s: &str) -> usize {
            let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            digits.trim_start_matches('0').trim_end_matches('0').len()
        }
        fn frac_len(s: &str) -> usize {
            s.split_once('.').map(|(_, f)| f.len()).unwrap_or(0)
        }
        // Exact-decimal distance (in ticks) from the nearest `digits`-decimal value.
        fn noise_ticks(s: &str, digits: usize) -> Option<f64> {
            let fl = frac_len(s);
            if fl <= digits {
                return Some(0.0);
            }
            let excess = &s.split_once('.').unwrap().1[digits..];
            let r: u128 = excess.parse().ok()?;
            let pow: u128 = 10u128.checked_pow(excess.len() as u32)?;
            Some(r.min(pow - r) as f64 / pow as f64)
        }
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .unwrap();
        for row in rows {
            let (inst, reason, bid, ask) = row.unwrap();
            let digits = digits_for(&inst);
            let e = by_inst.entry(inst).or_default();
            e.total += 1;
            for (raw, is_bid) in [(&bid, true), (&ask, false)] {
                if let Some(s) = raw {
                    *e.frac_lens.entry(frac_len(s)).or_insert(0) += 1;
                    *e.sig_digits.entry(sig_digits(s)).or_insert(0) += 1;
                    if frac_len(s) > digits {
                        if is_bid {
                            e.bid_excess += 1;
                        } else {
                            e.ask_excess += 1;
                        }
                        let t = noise_ticks(s, digits).unwrap_or(f64::INFINITY);
                        if t > e.max_noise_ticks {
                            e.max_noise_ticks = t;
                        }
                        if t <= 1e-9 {
                            if is_bid {
                                e.bid_within_noise += 1;
                            } else {
                                e.ask_within_noise += 1;
                            }
                        } else if is_bid {
                            e.bid_real_extra += 1;
                        } else {
                            e.ask_real_extra += 1;
                        }
                    }
                    if e.samples.len() < 4 {
                        e.samples.push((
                            reason.clone(),
                            if is_bid { "bid".into() } else { "ask".into() },
                            s.clone(),
                        ));
                    }
                }
            }
        }
        for (inst, a) in by_inst {
            println!(
                "AGG {inst} digits={} total={} bid_excess={} bid_within_1e-9_tick={} bid_real_extra={} ask_excess={} ask_within_1e-9_tick={} ask_real_extra={} max_noise_ticks={:.3e} sig_digits={:?} frac_lens={:?}",
                digits_for(&inst),
                a.total,
                a.bid_excess,
                a.bid_within_noise,
                a.bid_real_extra,
                a.ask_excess,
                a.ask_within_noise,
                a.ask_real_extra,
                a.max_noise_ticks,
                a.sig_digits,
                a.frac_lens
            );
            if std::env::var("AIGES_P0A10_SHOW_RAW").is_ok() {
                for (reason, side, s) in a.samples {
                    println!("  RAW {inst} {reason} {side}={s}");
                }
            }
        }
    }

    #[test]
    fn latest_verified_tick_receive_ts_uses_valid_prefix_and_ignores_other_instruments() {
        let dir = std::env::temp_dir().join(format!(
            "aiges-storage-latest-tick-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("aiges.sqlite");
        let seg_dir = dir.join("ticks");
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let t = |ts: i64| StoredTick {
            receive_ts_us: ts,
            event_ts_us: Some(ts - 10),
            bid_pts: 108_000,
            ask_pts: 108_010,
        };

        // No ticks yet -> None (fresh data dir must not fabricate a restart gap).
        assert_eq!(
            store
                .latest_verified_tick_receive_ts_us("EURUSD", &seg_dir)
                .unwrap(),
            None
        );

        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-A",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[t(100), t(200)],
            )
            .unwrap();
        store
            .append_tick_frame(
                &seg_dir,
                "GBPUSD-A",
                "GBPUSD",
                "active",
                "live_forex_major",
                5,
                &[t(900)],
            )
            .unwrap();
        assert_eq!(
            store
                .latest_verified_tick_receive_ts_us("EURUSD", &seg_dir)
                .unwrap(),
            Some(200)
        );
        assert_eq!(
            store
                .latest_verified_tick_receive_ts_us("GBPUSD", &seg_dir)
                .unwrap(),
            Some(900)
        );

        // Truncate the tail of a newer EURUSD frame (torn write): the last VERIFIED tick is the
        // last intact tick of the prefix, never the unverified index value (300).
        store
            .append_tick_frame(
                &seg_dir,
                "EURUSD-B",
                "EURUSD",
                "active",
                "live_forex_major",
                5,
                &[t(300), t(400)],
            )
            .unwrap();
        // Before truncation, two intact EURUSD segments must yield the NEWEST verified tick (400),
        // not the oldest (200) (P0A-10-A1).
        assert_eq!(
            store
                .latest_verified_tick_receive_ts_us("EURUSD", &seg_dir)
                .unwrap(),
            Some(400)
        );
        let p = seg_dir.join("EURUSD-B.atks");
        let len = fs::metadata(&p).unwrap().len();
        let f = OpenOptions::new().write(true).open(&p).unwrap();
        f.set_len(len - 3).unwrap();
        drop(f);
        let latest = store
            .latest_verified_tick_receive_ts_us("EURUSD", &seg_dir)
            .unwrap()
            .unwrap();
        assert!(
            latest == 200 || latest == 300,
            "torn frame tail must not yield the unverified tick 400; got {latest}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
