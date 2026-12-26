//! Content-addressed gzip raw provider payload store and append-only SQLite page index
//! (`P0A-11`, `A-07`, `AUD-P0-DATA-12`, ARCHITECTURE Bab 7.6 & 8.1, `FR-DATA-01`).
//!
//! Layout under `<data_dir>`:
//!   `<data_dir>/raw/<provider>/<first-2-hex>/<sha256>.gz`
//!
//! Invariants:
//! - SHA-256 is computed over the original uncompressed provider bytes.
//! - New files are written to a temporary file in the same directory, fsynced (`sync_all`),
//!   and atomically renamed into place.
//! - Existing files are NEVER overwritten; their decompressed content is verified against the
//!   expected SHA-256 and raw bytes (fail-closed on mismatch).
//! - Reading back a payload always verifies SHA-256 over the decompressed bytes.
//! - Account identifiers in locators are masked before persistence; headers, signatures, and
//!   API keys are never stored.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use aiges_domain::{utc_to_text, DataOriginClass, DomainError, DomainResult, JobId};
use chrono::{DateTime, Utc};
use flate2::read::{DeflateDecoder, GzDecoder};
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::{Compression, Crc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{parse_ts, SqliteMarketStore};

static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Metadata for one immutable compressed raw payload file on disk (`raw_payloads` table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPayloadRecord {
    pub provider: String,
    pub payload_sha256: String,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub relative_path: String,
    pub created_at: DateTime<Utc>,
}

/// Metadata for one fetched provider API page (`raw_payload_pages` table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPayloadPageRecord {
    pub job_id: JobId,
    pub page_seq: u64,
    pub provider: String,
    pub source_kind: String,
    pub instrument: String,
    pub timeframe: String,
    pub origin_class: DataOriginClass,
    pub payload_sha256: String,
    pub locator_masked: String,
    pub received_at: DateTime<Utc>,
    pub pipeline_version: String,
    pub request_context_json: String,
}

/// Joined row returned when reading stored pages for offline deterministic rebuild.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRawPayloadPage {
    pub page_id: i64,
    pub job_id: JobId,
    pub page_seq: u64,
    pub provider: String,
    pub source_kind: String,
    pub instrument: String,
    pub timeframe: String,
    pub origin_class: DataOriginClass,
    pub payload_sha256: String,
    pub locator_masked: String,
    pub received_at: DateTime<Utc>,
    pub pipeline_version: String,
    pub request_context_json: String,
    pub relative_path: String,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
}

/// Computes lowercase hex SHA-256 of raw uncompressed bytes.
pub fn sha256_hex_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn validate_provider_segment(provider: &str) -> DomainResult<String> {
    let normalized = provider.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || !normalized
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(DomainError::ValidationError(format!(
            "invalid raw payload provider segment '{provider}'"
        )));
    }
    Ok(normalized)
}

fn validate_sha256_hex(sha: &str) -> DomainResult<()> {
    if sha.len() != 64
        || !sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(DomainError::ValidationError(format!(
            "invalid sha256_hex '{sha}' (expected 64 lowercase hex chars)"
        )));
    }
    Ok(())
}

/// Builds the canonical relative path `raw/<provider>/<2-hex>/<sha256>.gz`.
pub fn raw_payload_relative_path(provider: &str, sha256_hex: &str) -> DomainResult<String> {
    let prov = validate_provider_segment(provider)?;
    validate_sha256_hex(sha256_hex)?;
    Ok(format!("raw/{prov}/{}/{sha256_hex}.gz", &sha256_hex[..2]))
}

fn safe_resolve_relative_path(data_dir: &Path, relative_path: &str) -> DomainResult<PathBuf> {
    let rel = Path::new(relative_path);
    if rel.is_absolute() {
        return Err(DomainError::StorageError(format!(
            "raw payload relative path must not be absolute: '{relative_path}'"
        )));
    }
    let mut out = data_dir.to_path_buf();
    let mut count = 0usize;
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                out.push(part);
                count += 1;
            }
            _ => {
                return Err(DomainError::StorageError(format!(
                    "raw payload relative path contains disallowed component: '{relative_path}'"
                )));
            }
        }
    }
    if count == 0 {
        return Err(DomainError::StorageError(
            "raw payload relative path must not be empty".to_string(),
        ));
    }
    Ok(out)
}

fn mask_account_token(token: &str) -> String {
    if token.starts_with("***") {
        return token.to_string();
    }
    if token.len() > 4 {
        format!("***{}", &token[token.len() - 4..])
    } else {
        "***".to_string()
    }
}

/// Masks account identifiers in provider URLs/locators before storing them in SQLite
/// (`FR-DATA-04`, `AUD-P0-DATA-07`, `P0A-11` Criterion 5 / M4):
/// - `/accounts/<id>/...` or `/accounts/<id>?...` or trailing `/accounts/<id>`
/// - `account_id=<id>` query parameter (case-insensitive)
pub fn mask_locator_account_ids(locator: &str) -> String {
    // 1. Mask path segments `/accounts/<id>` (case-insensitive match on `/accounts/`).
    let mut after_path = String::with_capacity(locator.len());
    let mut rest = locator;
    let marker = "/accounts/";
    while let Some(pos) = rest.to_ascii_lowercase().find(marker) {
        let prefix_end = pos + marker.len();
        after_path.push_str(&rest[..prefix_end]);
        let tail = &rest[prefix_end..];
        let seg_end = tail.find(['/', '?', '&', '#']).unwrap_or(tail.len());
        let seg = &tail[..seg_end];
        if seg.is_empty() {
            after_path.push_str(seg);
        } else {
            after_path.push_str(&mask_account_token(seg));
        }
        rest = &tail[seg_end..];
    }
    after_path.push_str(rest);

    // 2. Mask query parameter `account_id=<id>` (case-insensitive).
    let mut out = String::with_capacity(after_path.len());
    let mut rem = after_path.as_str();
    let qmarker = "account_id=";
    while let Some(pos) = rem.to_ascii_lowercase().find(qmarker) {
        let before_ok = pos == 0
            || matches!(
                rem.as_bytes()[pos - 1],
                b'?' | b'&' | b';' | b':' | b' ' | b'/'
            );
        let val_start = pos + qmarker.len();
        out.push_str(&rem[..val_start]);
        let tail = &rem[val_start..];
        if before_ok {
            let val_end = tail.find(['&', '#', ' ']).unwrap_or(tail.len());
            let val = &tail[..val_end];
            if val.is_empty() {
                out.push_str(val);
            } else {
                out.push_str(&mask_account_token(val));
            }
            rem = &tail[val_end..];
        } else {
            rem = tail;
        }
    }
    out.push_str(rem);
    out
}

fn gunzip_bytes(compressed: &[u8], label: &str) -> DomainResult<Vec<u8>> {
    let mut decoder = GzDecoder::new(compressed);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|e| {
        DomainError::StorageError(format!("failed to gunzip raw payload '{label}': {e}"))
    })?;
    Ok(out)
}

/// Persists `raw_bytes` to `<data_dir>/raw/<provider>/<2-hex>/<sha256>.gz`.
///
/// - Hash is computed over uncompressed `raw_bytes`.
/// - If the destination file already exists, it is NEVER overwritten: its decompressed bytes
///   and SHA-256 are verified against `raw_bytes` (fail-closed on corruption/mismatch).
/// - Otherwise, compressed bytes are written to a temp file in the same directory, synced with
///   `sync_all()`, and atomically renamed into place.
pub fn write_raw_payload_file(
    data_dir: &Path,
    provider: &str,
    raw_bytes: &[u8],
    now: DateTime<Utc>,
) -> DomainResult<RawPayloadRecord> {
    let prov = validate_provider_segment(provider)?;
    let sha = sha256_hex_bytes(raw_bytes);
    let relative_path = raw_payload_relative_path(&prov, &sha)?;
    let dest_path = safe_resolve_relative_path(data_dir, &relative_path)?;
    let parent = dest_path.parent().ok_or_else(|| {
        DomainError::StorageError(format!(
            "raw payload path '{}' has no parent directory",
            dest_path.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|e| {
        DomainError::StorageError(format!(
            "failed to create raw payload directory '{}': {e}",
            parent.display()
        ))
    })?;

    if dest_path.exists() {
        let existing_compressed = fs::read(&dest_path).map_err(|e| {
            DomainError::StorageError(format!(
                "failed to read existing raw payload '{}': {e}",
                dest_path.display()
            ))
        })?;
        let existing_plain = gunzip_bytes(&existing_compressed, &relative_path)?;
        let existing_sha = sha256_hex_bytes(&existing_plain);
        if existing_sha != sha || existing_plain != raw_bytes {
            return Err(DomainError::StorageError(format!(
                "existing raw payload '{}' failed integrity verification (expected sha256 {sha}, actual {existing_sha}); refusing to overwrite",
                relative_path
            )));
        }
        return Ok(RawPayloadRecord {
            provider: prov,
            payload_sha256: sha,
            uncompressed_bytes: raw_bytes.len() as u64,
            compressed_bytes: existing_compressed.len() as u64,
            relative_path,
            created_at: now,
        });
    }

    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw_bytes).map_err(|e| {
        DomainError::StorageError(format!(
            "gzip compression failed for '{relative_path}': {e}"
        ))
    })?;
    let compressed = encoder.finish().map_err(|e| {
        DomainError::StorageError(format!("gzip finish failed for '{relative_path}': {e}"))
    })?;

    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{sha}.{}.{seq}.tmp", std::process::id());
    let tmp_path = parent.join(tmp_name);
    let write_res: Result<(), std::io::Error> = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(&compressed)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(DomainError::StorageError(format!(
            "failed to write/sync temporary raw payload '{}': {e}",
            tmp_path.display()
        )));
    }

    if let Err(rename_err) = fs::rename(&tmp_path, &dest_path) {
        let _ = fs::remove_file(&tmp_path);
        // Handle benign race where another writer committed the same content-addressed file.
        if dest_path.exists() {
            let existing_compressed = fs::read(&dest_path).map_err(|e| {
                DomainError::StorageError(format!(
                    "failed to verify concurrent raw payload '{}': {e}",
                    dest_path.display()
                ))
            })?;
            let existing_plain = gunzip_bytes(&existing_compressed, &relative_path)?;
            let existing_sha = sha256_hex_bytes(&existing_plain);
            if existing_sha == sha && existing_plain == raw_bytes {
                return Ok(RawPayloadRecord {
                    provider: prov,
                    payload_sha256: sha,
                    uncompressed_bytes: raw_bytes.len() as u64,
                    compressed_bytes: existing_compressed.len() as u64,
                    relative_path,
                    created_at: now,
                });
            }
        }
        return Err(DomainError::StorageError(format!(
            "failed to rename raw payload '{}' -> '{}': {rename_err}",
            tmp_path.display(),
            dest_path.display()
        )));
    }

    Ok(RawPayloadRecord {
        provider: prov,
        payload_sha256: sha,
        uncompressed_bytes: raw_bytes.len() as u64,
        compressed_bytes: compressed.len() as u64,
        relative_path,
        created_at: now,
    })
}

/// Reads and gunzips a raw payload file from `<data_dir>/<relative_path>` and verifies that
/// `sha256(decompressed) == expected_sha256` (fail-closed, catches M2).
pub fn read_and_verify_raw_payload(
    data_dir: &Path,
    relative_path: &str,
    expected_sha256: &str,
) -> DomainResult<Vec<u8>> {
    validate_sha256_hex(expected_sha256)?;
    let full_path = safe_resolve_relative_path(data_dir, relative_path)?;
    if !full_path.exists() {
        return Err(DomainError::StorageError(format!(
            "missing raw payload file '{}' (expected sha256 {expected_sha256})",
            full_path.display()
        )));
    }
    let compressed = fs::read(&full_path).map_err(|e| {
        DomainError::StorageError(format!(
            "failed to read raw payload file '{}': {e}",
            full_path.display()
        ))
    })?;
    let plain = gunzip_bytes(&compressed, relative_path)?;
    let actual_sha = sha256_hex_bytes(&plain);
    if actual_sha != expected_sha256 {
        return Err(DomainError::StorageError(format!(
            "raw payload hash mismatch for '{}': expected {expected_sha256}, actual {actual_sha}",
            relative_path
        )));
    }
    Ok(plain)
}

/// Reads the first entry of a standard PKZIP archive (Method 0 Stored or Method 8 Deflate)
/// as UTF-8, verifying uncompressed length and CRC-32 using `flate2` (zero extra dependencies).
pub fn read_single_zip_entry_utf8(zip_bytes: &[u8]) -> DomainResult<String> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
    const LFH_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

    if zip_bytes.len() < 22 {
        return Err(DomainError::StorageError(
            "invalid ZIP payload: shorter than EOCD header".to_string(),
        ));
    }
    let search_start = zip_bytes.len().saturating_sub(22 + 65_535);
    let eocd_pos = (search_start..=zip_bytes.len() - 22)
        .rev()
        .find(|&i| zip_bytes[i..i + 4] == EOCD_SIG)
        .ok_or_else(|| {
            DomainError::StorageError("invalid ZIP payload: EOCD signature not found".to_string())
        })?;
    let u16_le = |off: usize| -> u16 { u16::from_le_bytes([zip_bytes[off], zip_bytes[off + 1]]) };
    let u32_le = |off: usize| -> u32 {
        u32::from_le_bytes([
            zip_bytes[off],
            zip_bytes[off + 1],
            zip_bytes[off + 2],
            zip_bytes[off + 3],
        ])
    };
    let entries = u16_le(eocd_pos + 10);
    if entries == 0 {
        return Err(DomainError::StorageError(
            "invalid ZIP payload: archive has 0 entries".to_string(),
        ));
    }
    let cd_offset = u32_le(eocd_pos + 16) as usize;
    if cd_offset + 46 > zip_bytes.len() || zip_bytes[cd_offset..cd_offset + 4] != CD_SIG {
        return Err(DomainError::StorageError(
            "invalid ZIP payload: central directory header missing or truncated".to_string(),
        ));
    }
    let method = u16_le(cd_offset + 10);
    let expected_crc = u32_le(cd_offset + 16);
    let comp_size = u32_le(cd_offset + 20) as usize;
    let uncomp_size = u32_le(cd_offset + 24) as usize;
    let lfh_offset = u32_le(cd_offset + 42) as usize;
    if lfh_offset + 30 > zip_bytes.len() || zip_bytes[lfh_offset..lfh_offset + 4] != LFH_SIG {
        return Err(DomainError::StorageError(
            "invalid ZIP payload: local file header missing or truncated".to_string(),
        ));
    }
    let lfh_flags = u16_le(lfh_offset + 6);
    let lfh_crc = u32_le(lfh_offset + 14);
    if (lfh_flags & 0x0008) == 0 && lfh_crc != expected_crc {
        return Err(DomainError::StorageError(format!(
            "ZIP local header CRC-32 ({lfh_crc:#010x}) disagrees with central directory ({expected_crc:#010x})"
        )));
    }
    let lfh_name_len = u16_le(lfh_offset + 26) as usize;
    let lfh_extra_len = u16_le(lfh_offset + 28) as usize;
    let data_start = lfh_offset
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or_else(|| {
            DomainError::StorageError("invalid ZIP payload: local header offset overflow".into())
        })?;
    let data_end = data_start.checked_add(comp_size).ok_or_else(|| {
        DomainError::StorageError("invalid ZIP payload: compressed size overflow".into())
    })?;
    if data_end > zip_bytes.len() {
        return Err(DomainError::StorageError(
            "invalid ZIP payload: compressed entry truncated".to_string(),
        ));
    }
    let slice = &zip_bytes[data_start..data_end];
    let plain = match method {
        0 => slice.to_vec(),
        8 => {
            let mut dec = DeflateDecoder::new(slice);
            let mut out = Vec::with_capacity(uncomp_size);
            dec.read_to_end(&mut out).map_err(|e| {
                DomainError::StorageError(format!("ZIP deflate decompression failed: {e}"))
            })?;
            out
        }
        other => {
            return Err(DomainError::StorageError(format!(
                "unsupported ZIP compression method {other} (supported: 0 stored, 8 deflate)"
            )));
        }
    };
    if plain.len() != uncomp_size {
        return Err(DomainError::StorageError(format!(
            "ZIP uncompressed length mismatch: expected {uncomp_size}, actual {}",
            plain.len()
        )));
    }
    let mut crc = Crc::new();
    crc.update(&plain);
    let actual_crc = crc.sum();
    if actual_crc != expected_crc {
        return Err(DomainError::StorageError(format!(
            "ZIP CRC-32 mismatch: expected {expected_crc:#010x}, actual {actual_crc:#010x}"
        )));
    }
    String::from_utf8(plain)
        .map_err(|e| DomainError::StorageError(format!("ZIP entry is not valid UTF-8: {e}")))
}

/// Encodes one UTF-8/byte entry into a standard PKZIP Deflate archive (for deterministic offline
/// Binance archive fixtures without adding extra dependencies).
pub fn encode_single_entry_zip_deflate(filename: &str, content: &[u8]) -> Vec<u8> {
    let name_bytes = filename.as_bytes();
    let mut crc = Crc::new();
    crc.update(content);
    let crc32 = crc.sum();

    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(content).expect("deflate write in memory");
    let comp = enc.finish().expect("deflate finish in memory");

    let comp_len = comp.len() as u32;
    let uncomp_len = content.len() as u32;
    let name_len = name_bytes.len() as u16;

    let mut out = Vec::new();
    // Local file header
    out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&8u16.to_le_bytes()); // method: deflate
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&crc32.to_le_bytes());
    out.extend_from_slice(&comp_len.to_le_bytes());
    out.extend_from_slice(&uncomp_len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(name_bytes);
    out.extend_from_slice(&comp);

    let cd_offset = out.len() as u32;
    // Central directory header
    out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
    out.extend_from_slice(&20u16.to_le_bytes()); // version made by
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&8u16.to_le_bytes()); // method: deflate
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&crc32.to_le_bytes());
    out.extend_from_slice(&comp_len.to_le_bytes());
    out.extend_from_slice(&uncomp_len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name_bytes);
    let cd_size = (out.len() as u32) - cd_offset;

    // End of central directory
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // start disk
    out.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
    out.extend_from_slice(&1u16.to_le_bytes()); // total entries
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

pub(crate) fn insert_raw_payload_and_page_in_tx(
    conn: &Connection,
    payload: &RawPayloadRecord,
    page: &RawPayloadPageRecord,
) -> DomainResult<()> {
    validate_provider_segment(&payload.provider)?;
    validate_sha256_hex(&payload.payload_sha256)?;
    if payload.provider != page.provider || payload.payload_sha256 != page.payload_sha256 {
        return Err(DomainError::ValidationError(format!(
            "raw payload metadata mismatch: payload ({}, {}) != page ({}, {})",
            payload.provider, payload.payload_sha256, page.provider, page.payload_sha256
        )));
    }
    conn.execute(
        "INSERT INTO raw_payloads
         (provider, payload_sha256, uncompressed_bytes, compressed_bytes, relative_path, created_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE NOT EXISTS (
             SELECT 1 FROM raw_payloads
             WHERE provider = ?1
               AND payload_sha256 = ?2
         )",
        params![
            payload.provider,
            payload.payload_sha256,
            payload.uncompressed_bytes as i64,
            payload.compressed_bytes as i64,
            payload.relative_path,
            utc_to_text(&payload.created_at),
        ],
    )
    .map_err(|e| DomainError::StorageError(format!("failed to insert raw_payloads: {e}")))?;

    conn.execute(
        "INSERT INTO raw_payload_pages
         (job_id, page_seq, provider, source_kind, instrument, timeframe, origin_class,
          payload_sha256, locator_masked, received_at, pipeline_version, request_context_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            page.job_id.as_str(),
            page.page_seq as i64,
            page.provider,
            page.source_kind,
            page.instrument,
            page.timeframe,
            page.origin_class.as_str(),
            page.payload_sha256,
            page.locator_masked,
            utc_to_text(&page.received_at),
            page.pipeline_version,
            page.request_context_json,
        ],
    )
    .map_err(|e| DomainError::StorageError(format!("failed to insert raw_payload_pages: {e}")))?;
    Ok(())
}

impl SqliteMarketStore {
    /// Lists all persisted raw payload records ordered by `(provider, payload_sha256)`.
    pub fn list_raw_payloads(&self) -> DomainResult<Vec<RawPayloadRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT provider, payload_sha256, uncompressed_bytes, compressed_bytes,
                        relative_path, created_at
                 FROM raw_payloads
                 ORDER BY provider ASC, payload_sha256 ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for item in rows {
            let (provider, payload_sha256, uncomp, comp, relative_path, created_s) =
                item.map_err(|e| DomainError::StorageError(e.to_string()))?;
            out.push(RawPayloadRecord {
                provider,
                payload_sha256,
                uncompressed_bytes: uncomp.max(0) as u64,
                compressed_bytes: comp.max(0) as u64,
                relative_path,
                created_at: parse_ts(&created_s)?,
            });
        }
        Ok(out)
    }

    /// Lists all persisted raw payload pages joined with their file metadata, ordered by
    /// `page_id ASC` so deterministic replay preserves exact ingestion sequence.
    pub fn list_raw_payload_pages(&self) -> DomainResult<Vec<StoredRawPayloadPage>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.page_id, p.job_id, p.page_seq, p.provider, p.source_kind, p.instrument,
                        p.timeframe, p.origin_class, p.payload_sha256, p.locator_masked,
                        p.received_at, p.pipeline_version, p.request_context_json,
                        r.relative_path, r.uncompressed_bytes, r.compressed_bytes
                 FROM raw_payload_pages AS p
                 JOIN raw_payloads AS r
                   ON r.provider = p.provider AND r.payload_sha256 = p.payload_sha256
                 ORDER BY p.page_id ASC",
            )
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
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
                    r.get::<_, String>(13)?,
                    r.get::<_, i64>(14)?,
                    r.get::<_, i64>(15)?,
                ))
            })
            .map_err(|e| DomainError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for item in rows {
            let (
                page_id,
                job_id_s,
                page_seq,
                provider,
                source_kind,
                instrument,
                timeframe,
                origin_s,
                payload_sha256,
                locator_masked,
                received_s,
                pipeline_version,
                request_context_json,
                relative_path,
                uncomp,
                comp,
            ) = item.map_err(|e| DomainError::StorageError(e.to_string()))?;
            let origin_class = match origin_s.as_str() {
                "official_schema_sample" => DataOriginClass::OfficialSchemaSample,
                "reconstructed_historical" => DataOriginClass::ReconstructedHistorical,
                "forward_recorded" => DataOriginClass::ForwardRecorded,
                "synthetic_fixture" => DataOriginClass::SyntheticFixture,
                other => {
                    return Err(DomainError::StorageError(format!(
                        "unknown origin_class '{other}'"
                    )));
                }
            };
            out.push(StoredRawPayloadPage {
                page_id,
                job_id: JobId::new(&job_id_s)?,
                page_seq: page_seq.max(0) as u64,
                provider,
                source_kind,
                instrument,
                timeframe,
                origin_class,
                payload_sha256,
                locator_masked,
                received_at: parse_ts(&received_s)?,
                pipeline_version,
                request_context_json,
                relative_path,
                uncompressed_bytes: uncomp.max(0) as u64,
                compressed_bytes: comp.max(0) as u64,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::utc_from_text;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aiges-raw-payload-test-{label}-{}-{}",
            std::process::id(),
            TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_verify_existing_and_detect_corruption() {
        let dir = temp_dir("roundtrip");
        let now = utc_from_text("2026-12-25T00:00:00Z").unwrap();
        let bytes = br#"{"candles":[{"time":"2026-12-14T00:00:00Z"}]}"#;
        let rec = write_raw_payload_file(&dir, "exness", bytes, now).unwrap();
        assert_eq!(rec.uncompressed_bytes, bytes.len() as u64);
        assert!(rec.compressed_bytes > 0);
        assert_eq!(
            rec.relative_path,
            format!(
                "raw/exness/{}/{}.gz",
                &rec.payload_sha256[..2],
                rec.payload_sha256
            )
        );
        // Existing file is verified, not overwritten.
        let rec2 = write_raw_payload_file(&dir, "exness", bytes, now).unwrap();
        assert_eq!(rec.payload_sha256, rec2.payload_sha256);

        let read_back =
            read_and_verify_raw_payload(&dir, &rec.relative_path, &rec.payload_sha256).unwrap();
        assert_eq!(read_back, bytes);

        // Flip 1 byte in the .gz file -> both read_and_verify and write_raw_payload_file reject.
        let full = dir.join(&rec.relative_path);
        let mut corrupted = fs::read(&full).unwrap();
        let mid = corrupted.len() / 2;
        corrupted[mid] ^= 0xFF;
        fs::write(&full, &corrupted).unwrap();
        assert!(
            read_and_verify_raw_payload(&dir, &rec.relative_path, &rec.payload_sha256).is_err()
        );
        assert!(write_raw_payload_file(&dir, "exness", bytes, now).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mask_locator_masks_path_and_query_account_ids() {
        let raw_path = "/v1/market-data/accounts/9876543210/candles?instrument=EURUSD&timeframe=H1";
        let masked = mask_locator_account_ids(raw_path);
        assert!(!masked.contains("9876543210"), "masked={masked}");
        assert!(
            masked.contains("/accounts/***3210/candles"),
            "masked={masked}"
        );

        let already = "/v1/market-data/accounts/***3210/candles?instrument=EURUSD";
        assert_eq!(mask_locator_account_ids(already), already);

        let query = "/v1/discovery?account_id=1122334455&foo=bar";
        let masked_q = mask_locator_account_ids(query);
        assert!(!masked_q.contains("1122334455"), "masked_q={masked_q}");
        assert!(
            masked_q.contains("account_id=***4455&foo=bar"),
            "masked_q={masked_q}"
        );
    }

    #[test]
    fn zip_deflate_roundtrip_and_crc_check() {
        let csv = "1735689600000,100,101,99,100.5,12,1735693199999,1200,5,0,0,0\n";
        let zip = encode_single_entry_zip_deflate("BTCUSDT-1h-2025-01.csv", csv.as_bytes());
        let decoded = read_single_zip_entry_utf8(&zip).unwrap();
        assert_eq!(decoded, csv);

        // Corrupt a CRC byte -> must fail closed.
        let mut bad = zip.clone();
        bad[14] ^= 0x01;
        assert!(read_single_zip_entry_utf8(&bad).is_err());
    }

    /// P0A-11-A3(a): an existing file that is valid gzip but holds other data is refused, and
    /// it is left as it was.
    #[test]
    fn existing_valid_gzip_with_other_content_is_refused_and_kept() {
        let dir = temp_dir("swapped");
        let now = utc_from_text("2026-12-25T00:00:00Z").unwrap();
        let rec = write_raw_payload_file(&dir, "exness", b"payload-a", now).unwrap();
        let other = write_raw_payload_file(&dir, "exness", b"payload-b", now).unwrap();
        let path = dir.join(&rec.relative_path);
        let swapped = fs::read(dir.join(&other.relative_path)).unwrap();
        fs::write(&path, &swapped).unwrap();

        let err = write_raw_payload_file(&dir, "exness", b"payload-a", now)
            .unwrap_err()
            .to_string();
        assert!(err.contains("failed integrity verification"), "{err}");
        assert_eq!(fs::read(&path).unwrap(), swapped);
        let _ = fs::remove_dir_all(&dir);
    }

    /// P0A-11-A3(b): both ZIP headers agree on a CRC that the data does not have.
    #[test]
    fn zip_with_consistent_but_wrong_crc_is_rejected() {
        let mut zip = encode_single_entry_zip_deflate("a.csv", b"1,2,3\n");
        let eocd = zip.len() - 22;
        let cd = u32::from_le_bytes(zip[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        zip[14] ^= 0x01;
        zip[cd + 16] ^= 0x01;
        let err = read_single_zip_entry_utf8(&zip).unwrap_err().to_string();
        assert!(err.contains("ZIP CRC-32 mismatch"), "{err}");
    }

    /// P0A-11-A2: a missing source is an error that creates nothing; an older schema is an
    /// error that migrates nothing.
    #[test]
    fn read_only_open_never_creates_or_migrates() {
        let dir = temp_dir("readonly");
        let missing = dir.join("typo").join("aiges.sqlite");
        let err = SqliteMarketStore::open_existing_read_only(&missing)
            .err()
            .expect("missing source must fail")
            .to_string();
        assert!(err.contains("does not exist"), "{err}");
        assert!(!missing.parent().unwrap().exists());

        let old = dir.join("v10.sqlite");
        let store = SqliteMarketStore::open(&old).unwrap();
        store
            .conn
            .execute_batch(
                "DROP TABLE saksi_decision_price_snapshots; DROP TABLE saksi_run_price_versions;
                 DROP TABLE raw_payload_pages; DROP TABLE raw_payloads;
                 DELETE FROM schema_migrations WHERE version >= 11;",
            )
            .unwrap();
        drop(store);
        let before = fs::read(&old).unwrap();
        let err = SqliteMarketStore::open_existing_read_only(&old)
            .err()
            .expect("schema without raw payload tables must fail")
            .to_string();
        assert!(err.contains("schema version 10"), "{err}");
        assert_eq!(fs::read(&old).unwrap(), before);

        let current = dir.join("current.sqlite");
        drop(SqliteMarketStore::open(&current).unwrap());
        let ro = SqliteMarketStore::open_existing_read_only(&current).unwrap();
        assert!(ro.list_raw_payload_pages().unwrap().is_empty());
        assert!(ro
            .conn
            .execute("DELETE FROM schema_migrations", [])
            .is_err());
        // The snapshot does not see what another connection writes afterwards.
        let venues = |s: &SqliteMarketStore| -> i64 {
            s.conn
                .query_row("SELECT COUNT(*) FROM venues", [], |r| r.get(0))
                .unwrap()
        };
        let before = venues(&ro);
        let writer = SqliteMarketStore::open(&current).unwrap();
        writer
            .conn
            .execute("INSERT INTO venues (venue_id) VALUES ('LATER')", [])
            .unwrap();
        assert_eq!((venues(&ro), venues(&writer)), (before, before + 1));
        drop(writer);
        drop(ro);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_payload_tables_reject_update_and_delete_by_trigger() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        let now = utc_from_text("2026-12-25T00:00:00Z").unwrap();
        let sha = sha256_hex_bytes(b"{}");
        let payload = RawPayloadRecord {
            provider: "exness".to_string(),
            payload_sha256: sha.clone(),
            uncompressed_bytes: 2,
            compressed_bytes: 22,
            relative_path: raw_payload_relative_path("exness", &sha).unwrap(),
            created_at: now,
        };
        let page = RawPayloadPageRecord {
            job_id: JobId::new("job-raw-trigger").unwrap(),
            page_seq: 1,
            provider: "exness".to_string(),
            source_kind: "rest_candles".to_string(),
            instrument: "EURUSD".to_string(),
            timeframe: "H1".to_string(),
            origin_class: DataOriginClass::SyntheticFixture,
            payload_sha256: sha.clone(),
            locator_masked: "/v1/market-data/accounts/***0001/candles".to_string(),
            received_at: now,
            pipeline_version: "test-v1".to_string(),
            request_context_json: "{}".to_string(),
        };
        insert_raw_payload_and_page_in_tx(&store.conn, &payload, &page).unwrap();

        let u1 = store
            .conn
            .execute(
                "UPDATE raw_payloads SET relative_path = 'x' WHERE payload_sha256 = ?1",
                params![sha],
            )
            .unwrap_err()
            .to_string();
        assert!(u1.contains("raw_payloads is append-only"), "{u1}");

        let d1 = store
            .conn
            .execute(
                "DELETE FROM raw_payloads WHERE payload_sha256 = ?1",
                params![sha],
            )
            .unwrap_err()
            .to_string();
        assert!(d1.contains("raw_payloads is append-only"), "{d1}");

        let u2 = store
            .conn
            .execute(
                "UPDATE raw_payload_pages SET locator_masked = 'x' WHERE job_id = 'job-raw-trigger'",
                [],
            )
            .unwrap_err()
            .to_string();
        assert!(u2.contains("raw_payload_pages is append-only"), "{u2}");

        let d2 = store
            .conn
            .execute(
                "DELETE FROM raw_payload_pages WHERE job_id = 'job-raw-trigger'",
                [],
            )
            .unwrap_err()
            .to_string();
        assert!(d2.contains("raw_payload_pages is append-only"), "{d2}");
    }
}
