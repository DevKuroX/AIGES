use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;

use aiges_domain::{
    CorporateActionEvent, DailyBar, DataOriginClass, DomainError, DomainResult, IndexBar,
    InstrumentRegistration, IntegrityReport, Observation, ProvenanceRecord, QuarantineRecord,
    RawArtifact, TradingStateEvent,
};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::bei_dbf::parse_so_dbf;
use crate::bei_e0x3_xml::parse_e0x3_xml;
use crate::bei_eod_txt::{
    parse_bei_filename_date, parse_eod_basic_sq_txt, parse_eod_indices_txt,
    parse_eod_professional_txt,
};
use crate::bei_itch::parse_itch_stream;
use crate::validator::{
    build_unambiguous_isin_lookup, validate_and_merge_identities, validate_daily_bars,
    validate_index_bars,
};

pub const PIPELINE_VERSION: &str = "aiges-p0a-bei-v0.1.0";

#[derive(Debug)]
pub struct IngestionBatch {
    pub provenance: ProvenanceRecord,
    pub artifacts: Vec<RawArtifact>,
    pub instruments: Vec<InstrumentRegistration>,
    pub daily_bars: Vec<DailyBar>,
    /// Normalized universal observations mapped from `daily_bars` (T0-04 contract).
    pub observations: Vec<Observation>,
    pub index_bars: Vec<IndexBar>,
    pub corporate_actions: Vec<CorporateActionEvent>,
    pub trading_states: Vec<TradingStateEvent>,
    pub quarantine: Vec<QuarantineRecord>,
    pub report: IntegrityReport,
}

/// Runs the complete P0-A BEI vertical slice over a directory containing official BEI sample files:
/// 1. Registers immutable raw artifact SHA-256 hashes & provenance.
/// 2. Parses EoD Basic (`SQ`), EoD Professional (`MB`/`DB`), EoD Full (`MB`/`DB`/`SQ` + `SO*.DBF` Open),
///    EoD Indices (`IX`), Data Reference (`E0X3` XML), and ITCH Basic (`Type R` ISIN + `Type H` state).
/// 3. Validates fail-closed and separates Symbol vs ISIN identity cleanly.
/// 4. Computes a deterministic `canonical_digest_sha256` independent of wall-clock `received_at`.
pub fn ingest_bei_directory(
    dir: &Path,
    origin_class: DataOriginClass,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<IngestionBatch> {
    let adapter = crate::adapter::BeiMarketDataAdapter::new();
    let request =
        crate::adapter::HistoricalRequest::local_directory(dir, origin_class, received_at);
    crate::adapter::fetch_historical_checked(
        &adapter,
        &request,
        &crate::adapter::CapabilityRequirement::bar(),
    )
}

/// Actual BEI ingestion implementation used by [`BeiMarketDataAdapter`].
pub(crate) fn run_bei_ingestion(
    dir: &Path,
    origin_class: DataOriginClass,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<IngestionBatch> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| DomainError::IoError(format!("cannot read {}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    // Deterministic file processing order
    entries.sort();

    let mut artifacts = Vec::new();
    let mut raw_instruments = Vec::new();
    let mut raw_daily_bars = Vec::new();
    let mut raw_index_bars = Vec::new();
    let mut corporate_actions = Vec::new();
    let mut trading_states = Vec::new();
    let mut quarantine = Vec::new();

    for path in entries {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let lower = file_name.to_lowercase();

        // Only process recognized BEI official sample files (skip helper scripts / inventory JSONs)
        let is_bei_sample = lower.starts_with("idx-equity-eod")
            || lower.contains("idx-data-reference-sample_e0x3")
            || lower.starts_with("itch-basic-message");
        if !is_bei_sample {
            continue;
        }

        let bytes = fs::read(&path)
            .map_err(|e| DomainError::IoError(format!("failed to read {}: {e}", path.display())))?;
        let sha256_hex = sha256_bytes(&bytes);
        let file_size = bytes.len() as u64;

        let (source_product, schema_version, limitations) = classify_bei_product(&lower);
        let artifact_id = format!("bei:{}:{}", source_product, &sha256_hex[..16]);

        artifacts.push(RawArtifact {
            artifact_id,
            provider: "BEI_IDX_DATA_SERVICES".to_string(),
            source_product: source_product.to_string(),
            file_name: file_name.clone(),
            file_size_bytes: file_size,
            sha256_hex,
            origin_class,
            schema_version: schema_version.to_string(),
            received_at,
            limitations,
        });

        match source_product {
            "idx_equity_eod_professional" => {
                process_eod_professional_zip(
                    &bytes,
                    source_product,
                    received_at,
                    &mut raw_daily_bars,
                    &mut raw_instruments,
                    &mut quarantine,
                )?;
            }
            "idx_equity_eod_basic" => {
                process_eod_basic_zip(
                    &bytes,
                    source_product,
                    received_at,
                    &mut raw_daily_bars,
                    &mut raw_instruments,
                    &mut quarantine,
                )?;
            }
            "idx_equity_eod_full" => {
                process_eod_full_zip(
                    &bytes,
                    source_product,
                    received_at,
                    &mut raw_daily_bars,
                    &mut raw_index_bars,
                    &mut raw_instruments,
                    &mut quarantine,
                )?;
            }
            "idx_equity_eod_indices" => {
                process_eod_indices_zip(
                    &bytes,
                    source_product,
                    received_at,
                    &mut raw_index_bars,
                    &mut quarantine,
                )?;
            }
            "idx_data_reference_e0x3" => {
                let xml = String::from_utf8_lossy(&bytes);
                let (mut evs, mut q) =
                    parse_e0x3_xml(&xml, source_product, &file_name, received_at)?;
                corporate_actions.append(&mut evs);
                quarantine.append(&mut q);
            }
            "idx_itch_basic" => {
                process_itch_zip(
                    &bytes,
                    source_product,
                    &mut raw_instruments,
                    &mut trading_states,
                    &mut quarantine,
                )?;
            }
            // Indices Weight (.xls) and Recapitulation (market-wide aggregates) are registered
            // as immutable raw artifacts with provenance; per-ticker OHLCV parsing is not applicable.
            _ => {}
        }
    }

    // 1. Validate & merge identities (strict Symbol vs ISIN separation)
    let (instruments, mut id_quarantine) = validate_and_merge_identities(raw_instruments);
    quarantine.append(&mut id_quarantine);

    // 2. Attach verified ISIN to daily bars ONLY where unambiguous from ITCH Type R
    let isin_map = build_unambiguous_isin_lookup(&instruments);
    for bar in &mut raw_daily_bars {
        if bar.isin.is_none() {
            if let Some(isin) = isin_map.get(bar.symbol.as_str()) {
                bar.isin = Some(isin.clone());
            }
        }
    }

    // 3. Fail-closed validation of daily bars and index bars
    let validated_daily = validate_daily_bars(raw_daily_bars);
    let mut daily_bars = validated_daily.valid;
    quarantine.extend(validated_daily.quarantine);

    let (mut index_bars, mut ix_q) = validate_index_bars(raw_index_bars);
    quarantine.append(&mut ix_q);

    // 4. Deterministic sorting across all outputs for byte-level reproducibility
    daily_bars.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.trade_date,
            a.segment.as_str(),
            a.symbol.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.trade_date,
                b.segment.as_str(),
                b.symbol.as_str(),
            ))
    });
    index_bars.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.trade_date,
            a.index_name.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.trade_date,
                b.index_name.as_str(),
            ))
    });
    corporate_actions.sort_by(|a, b| {
        (
            a.symbol.as_str(),
            a.form_code.as_str(),
            a.data_version,
            a.submit_datetime.as_deref().unwrap_or(""),
        )
            .cmp(&(
                b.symbol.as_str(),
                b.form_code.as_str(),
                b.data_version,
                b.submit_datetime.as_deref().unwrap_or(""),
            ))
    });
    trading_states.sort_by(|a, b| {
        (
            a.session_date,
            a.orderbook_id,
            a.timestamp_ns,
            a.trading_state.as_str(),
        )
            .cmp(&(
                b.session_date,
                b.orderbook_id,
                b.timestamp_ns,
                b.trading_state.as_str(),
            ))
    });
    quarantine.sort_by(|a, b| {
        (
            a.source_product.as_str(),
            a.source_file.as_str(),
            a.record_locator.as_str(),
            a.reason.as_str(),
        )
            .cmp(&(
                b.source_product.as_str(),
                b.source_file.as_str(),
                b.record_locator.as_str(),
                b.reason.as_str(),
            ))
    });

    let observations: Vec<Observation> = daily_bars.iter().map(Observation::from).collect();

    // 5. Compute deterministic canonical digest (excludes wall-clock `received_at`)
    let canonical_digest_sha256 = compute_canonical_digest(
        PIPELINE_VERSION,
        &artifacts,
        &instruments,
        &daily_bars,
        &index_bars,
        &corporate_actions,
        &trading_states,
        &quarantine,
    );

    let explicit_limitations = vec![
        "Samples verify BEI schema/capability (1-26 trading days), NOT historical backfill depth.".to_string(),
        "EoD Basic and EoD Professional do NOT contain Open price; Open is sourced only from EoD Full SO*.DBF.".to_string(),
        "Corporate actions are absent from all EoD price products and exist only in Data Reference (E0X3) without ISIN.".to_string(),
        "ITCH Type H captures intraday state changes only; pre-session suspensions (e.g., COWL) emit no Type H record.".to_string(),
        "Delisted historical retention, backfill pricing, and individual/non-corporate licensing remain EXTERNAL CONFIRMATION REQUIRED.".to_string(),
    ];

    let instruments_with_verified_isin = instruments.iter().filter(|i| i.isin().is_some()).count();
    let instruments_without_isin = instruments.len() - instruments_with_verified_isin;
    let daily_bars_with_open = daily_bars.iter().filter(|b| b.open.is_some()).count();
    let daily_bars_missing_open = daily_bars.len() - daily_bars_with_open;
    let daily_bars_unverified_zero_trade = daily_bars
        .iter()
        .filter(|b| b.is_unverified_zero_trade())
        .count();
    let corporate_actions_post_ex_revisions = corporate_actions
        .iter()
        .filter(|c| c.is_post_ex_revision)
        .count();

    let mut quarantine_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    for q in &quarantine {
        *quarantine_by_reason
            .entry(q.reason.as_str().to_string())
            .or_insert(0) += 1;
    }

    let run_id = format!("run-{}", &canonical_digest_sha256[..16]);
    let provenance = ProvenanceRecord {
        run_id: run_id.clone(),
        pipeline_version: PIPELINE_VERSION.to_string(),
        origin_class,
        started_at: received_at,
        artifact_count: artifacts.len(),
        canonical_digest_sha256: canonical_digest_sha256.clone(),
        explicit_limitations: explicit_limitations.clone(),
    };

    let report = IntegrityReport {
        run_id,
        pipeline_version: PIPELINE_VERSION.to_string(),
        origin_class,
        canonical_digest_sha256,
        artifacts_ingested: artifacts.len(),
        instruments_total: instruments.len(),
        instruments_with_verified_isin,
        instruments_without_isin,
        daily_bars_valid: daily_bars.len(),
        daily_bars_missing_open,
        daily_bars_with_open,
        daily_bars_unverified_zero_trade,
        index_bars_valid: index_bars.len(),
        corporate_actions_valid: corporate_actions.len(),
        corporate_actions_post_ex_revisions,
        trading_state_events_valid: trading_states.len(),
        quarantine_total: quarantine.len(),
        quarantine_by_reason,
        explicit_limitations,
        p0a_gate_note: "P0-A REMAINS OPEN (NOT PASS): vertical slice proves parser/normalizer/validator/SQLite/reproducibility on official BEI samples, not historical backfill depth, delisted retention, or individual licensing.".to_string(),
    };

    Ok(IngestionBatch {
        provenance,
        artifacts,
        instruments,
        daily_bars,
        observations,
        index_bars,
        corporate_actions,
        trading_states,
        quarantine,
        report,
    })
}

fn process_eod_professional_zip(
    bytes: &[u8],
    source_product: &str,
    received_at: chrono::DateTime<chrono::Utc>,
    bars_out: &mut Vec<DailyBar>,
    inst_out: &mut Vec<InstrumentRegistration>,
    quarantine_out: &mut Vec<QuarantineRecord>,
) -> DomainResult<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| DomainError::ParseError {
        source_name: source_product.to_string(),
        message: e.to_string(),
    })?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    names.sort();

    for name in names {
        let lower = name.to_lowercase();
        if !lower.ends_with(".txt") {
            continue;
        }
        let stem = name.rsplit('/').next().unwrap_or(&name).to_uppercase();
        let board = if stem.starts_with("MB") {
            crate::bei_identity::segment(crate::bei_identity::SEG_MAIN_BOARD)
        } else if stem.starts_with("DB") {
            crate::bei_identity::segment(crate::bei_identity::SEG_DEVELOPMENT_BOARD)
        } else {
            continue;
        };
        let Some(trade_date) = parse_bei_filename_date(&stem) else {
            continue;
        };

        let mut buf = Vec::new();
        zip.by_name(&name)
            .map_err(|e| DomainError::IoError(e.to_string()))?
            .read_to_end(&mut buf)
            .map_err(|e| DomainError::IoError(e.to_string()))?;
        let text = decode_latin1(&buf);

        let (bars, mut q) = parse_eod_professional_txt(
            &text,
            board.clone(),
            trade_date,
            source_product,
            &name,
            received_at,
        )?;
        for b in &bars {
            inst_out.push(identity_from_bar(b, source_product)?);
        }
        bars_out.extend(bars);
        quarantine_out.append(&mut q);
    }
    Ok(())
}

fn process_eod_basic_zip(
    bytes: &[u8],
    source_product: &str,
    received_at: chrono::DateTime<chrono::Utc>,
    bars_out: &mut Vec<DailyBar>,
    inst_out: &mut Vec<InstrumentRegistration>,
    quarantine_out: &mut Vec<QuarantineRecord>,
) -> DomainResult<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| DomainError::ParseError {
        source_name: source_product.to_string(),
        message: e.to_string(),
    })?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    names.sort();

    for name in names {
        if !name.to_lowercase().ends_with(".txt") {
            continue;
        }
        let stem = name.rsplit('/').next().unwrap_or(&name).to_uppercase();
        if !stem.starts_with("SQ") {
            continue;
        }
        let Some(trade_date) = parse_bei_filename_date(&stem) else {
            continue;
        };

        let mut buf = Vec::new();
        zip.by_name(&name)
            .map_err(|e| DomainError::IoError(e.to_string()))?
            .read_to_end(&mut buf)
            .map_err(|e| DomainError::IoError(e.to_string()))?;
        let text = decode_latin1(&buf);

        let (bars, mut q) =
            parse_eod_basic_sq_txt(&text, trade_date, source_product, &name, received_at)?;
        for b in &bars {
            inst_out.push(identity_from_bar(b, source_product)?);
        }
        bars_out.extend(bars);
        quarantine_out.append(&mut q);
    }
    Ok(())
}

fn process_eod_full_zip(
    bytes: &[u8],
    source_product: &str,
    received_at: chrono::DateTime<chrono::Utc>,
    bars_out: &mut Vec<DailyBar>,
    index_out: &mut Vec<IndexBar>,
    inst_out: &mut Vec<InstrumentRegistration>,
    quarantine_out: &mut Vec<QuarantineRecord>,
) -> DomainResult<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| DomainError::ParseError {
        source_name: source_product.to_string(),
        message: e.to_string(),
    })?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    names.sort();

    // First extract `SO*.DBF` (`Stock First Transaction` -> Open prices keyed by (date, ticker))
    let mut open_map: BTreeMap<(String, String), aiges_domain::Decimal> = BTreeMap::new();
    for name in &names {
        let stem = name.rsplit('/').next().unwrap_or(name).to_uppercase();
        if stem.starts_with("SO") && stem.ends_with(".ZIP") {
            let mut nested_bytes = Vec::new();
            zip.by_name(name)
                .map_err(|e| DomainError::IoError(e.to_string()))?
                .read_to_end(&mut nested_bytes)
                .map_err(|e| DomainError::IoError(e.to_string()))?;
            let mut nested = ZipArchive::new(Cursor::new(nested_bytes)).map_err(|e| {
                DomainError::ParseError {
                    source_name: name.clone(),
                    message: e.to_string(),
                }
            })?;
            for i in 0..nested.len() {
                let mut f = nested
                    .by_index(i)
                    .map_err(|e| DomainError::IoError(e.to_string()))?;
                if f.name().to_uppercase().ends_with(".DBF") {
                    let mut dbf_bytes = Vec::new();
                    f.read_to_end(&mut dbf_bytes)
                        .map_err(|e| DomainError::IoError(e.to_string()))?;
                    for row in parse_so_dbf(&dbf_bytes, f.name())? {
                        open_map.insert((row.trade_date, row.ticker), row.open_price);
                    }
                }
            }
        }
    }

    // Parse MB/DB (2020-03-03), SQ (2020-02-17 enriched with SO*.DBF Open), and IX (2020-02-17)
    for name in names {
        if !name.to_lowercase().ends_with(".txt") {
            continue;
        }
        let stem = name.rsplit('/').next().unwrap_or(&name).to_uppercase();
        let Some(trade_date) = parse_bei_filename_date(&stem) else {
            continue;
        };

        let mut buf = Vec::new();
        zip.by_name(&name)
            .map_err(|e| DomainError::IoError(e.to_string()))?
            .read_to_end(&mut buf)
            .map_err(|e| DomainError::IoError(e.to_string()))?;
        let text = decode_latin1(&buf);

        if stem.starts_with("MB") || stem.starts_with("DB") {
            let board = if stem.starts_with("MB") {
                crate::bei_identity::segment(crate::bei_identity::SEG_MAIN_BOARD)
            } else {
                crate::bei_identity::segment(crate::bei_identity::SEG_DEVELOPMENT_BOARD)
            };
            let (mut bars, mut q) = parse_eod_professional_txt(
                &text,
                board,
                trade_date,
                source_product,
                &name,
                received_at,
            )?;
            let date_key = trade_date.to_string();
            for b in &mut bars {
                if let Some(&open) =
                    open_map.get(&(date_key.clone(), b.symbol.as_str().to_string()))
                {
                    b.open = Some(open);
                }
                inst_out.push(identity_from_bar(b, source_product)?);
            }
            bars_out.extend(bars);
            quarantine_out.append(&mut q);
        } else if stem.starts_with("SQ") {
            let (mut bars, mut q) =
                parse_eod_basic_sq_txt(&text, trade_date, source_product, &name, received_at)?;
            let date_key = trade_date.to_string();
            for b in &mut bars {
                if let Some(&open) =
                    open_map.get(&(date_key.clone(), b.symbol.as_str().to_string()))
                {
                    b.open = Some(open);
                }
                inst_out.push(identity_from_bar(b, source_product)?);
            }
            bars_out.extend(bars);
            quarantine_out.append(&mut q);
        } else if stem.starts_with("IX") {
            let (mut ix, mut q) =
                parse_eod_indices_txt(&text, trade_date, source_product, &name, received_at)?;
            index_out.append(&mut ix);
            quarantine_out.append(&mut q);
        }
    }

    Ok(())
}

fn process_eod_indices_zip(
    bytes: &[u8],
    source_product: &str,
    received_at: chrono::DateTime<chrono::Utc>,
    index_out: &mut Vec<IndexBar>,
    quarantine_out: &mut Vec<QuarantineRecord>,
) -> DomainResult<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| DomainError::ParseError {
        source_name: source_product.to_string(),
        message: e.to_string(),
    })?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    names.sort();

    for name in names {
        if !name.to_lowercase().ends_with(".txt") {
            continue;
        }
        let stem = name.rsplit('/').next().unwrap_or(&name).to_uppercase();
        if !stem.starts_with("IX") {
            continue;
        }
        let Some(trade_date) = parse_bei_filename_date(&stem) else {
            continue;
        };

        let mut buf = Vec::new();
        zip.by_name(&name)
            .map_err(|e| DomainError::IoError(e.to_string()))?
            .read_to_end(&mut buf)
            .map_err(|e| DomainError::IoError(e.to_string()))?;
        let text = decode_latin1(&buf);
        let (mut ix, mut q) =
            parse_eod_indices_txt(&text, trade_date, source_product, &name, received_at)?;
        index_out.append(&mut ix);
        quarantine_out.append(&mut q);
    }
    Ok(())
}

fn process_itch_zip(
    bytes: &[u8],
    source_product: &str,
    inst_out: &mut Vec<InstrumentRegistration>,
    states_out: &mut Vec<TradingStateEvent>,
    quarantine_out: &mut Vec<QuarantineRecord>,
) -> DomainResult<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| DomainError::ParseError {
        source_name: source_product.to_string(),
        message: e.to_string(),
    })?;
    for i in 0..zip.len() {
        let (name, is_lzma) = {
            let entry = zip
                .by_index_raw(i)
                .map_err(|e| DomainError::IoError(e.to_string()))?;
            (
                entry.name().to_string(),
                entry.compression() == zip::CompressionMethod::Lzma,
            )
        };
        if !name.to_lowercase().ends_with(".txt") {
            continue;
        }
        let Some(session_date) = parse_bei_filename_date(&name) else {
            quarantine_out.push(QuarantineRecord {
                source_product: source_product.to_string(),
                source_file: name.clone(),
                record_locator: format!("zip_entry:{i}"),
                symbol: None,
                severity: aiges_domain::QuarantineSeverity::Rejected,
                data_quality: aiges_domain::DataQuality::Quarantined,
                reason: aiges_domain::QuarantineReason::InvalidTimestamp,
                detail: "missing or invalid YYYYMMDD session date in BEI ITCH filename".to_string(),
                raw_excerpt: name,
            });
            continue;
        };

        let mut parsed = if is_lzma {
            // BEI's `itch-basic-message.zip` uses ZIP method 14 (LZMA1) with a 192 MB dictionary.
            // Decode per PKWARE APPNOTE 5.8.8: 4-byte version/prop-size header + 5-byte LZMA1 props + raw stream.
            let mut raw_entry = zip
                .by_index_raw(i)
                .map_err(|e| DomainError::IoError(e.to_string()))?;
            let mut hdr = [0u8; 4];
            raw_entry
                .read_exact(&mut hdr)
                .map_err(|e| DomainError::IoError(e.to_string()))?;
            let prop_size = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
            if prop_size != 5 {
                return Err(DomainError::ParseError {
                    source_name: name,
                    message: format!("unexpected ZIP LZMA property size: {prop_size}"),
                });
            }
            let mut props = [0u8; 5];
            raw_entry
                .read_exact(&mut props)
                .map_err(|e| DomainError::IoError(e.to_string()))?;

            let mut lc_lp_pb = props[0];
            let pb = (lc_lp_pb / 45) as u32;
            lc_lp_pb %= 45;
            let lp = (lc_lp_pb / 9) as u32;
            let lc = (lc_lp_pb % 9) as u32;
            let dict_size = u32::from_le_bytes([props[1], props[2], props[3], props[4]]);

            let mut opts = liblzma::stream::LzmaOptions::new_preset(6).map_err(|e| {
                DomainError::ParseError {
                    source_name: name.clone(),
                    message: e.to_string(),
                }
            })?;
            opts.literal_context_bits(lc)
                .literal_position_bits(lp)
                .position_bits(pb)
                .dict_size(dict_size);

            let mut filters = liblzma::stream::Filters::new();
            filters.lzma1(&opts);
            let stream = liblzma::stream::Stream::new_raw_decoder(&filters).map_err(|e| {
                DomainError::ParseError {
                    source_name: name.clone(),
                    message: e.to_string(),
                }
            })?;
            let decoder = liblzma::read::XzDecoder::new_stream(raw_entry, stream);
            parse_itch_stream(decoder, session_date, source_product, &name)?
        } else {
            let entry = zip
                .by_index(i)
                .map_err(|e| DomainError::IoError(e.to_string()))?;
            parse_itch_stream(entry, session_date, source_product, &name)?
        };

        inst_out.append(&mut parsed.instruments);
        states_out.append(&mut parsed.trading_states);
        quarantine_out.append(&mut parsed.quarantine);
    }
    Ok(())
}

fn identity_from_bar(bar: &DailyBar, source_product: &str) -> DomainResult<InstrumentRegistration> {
    let listing = crate::bei_identity::equity_listing(&bar.symbol, &bar.segment)?;
    debug_assert_eq!(listing.listing_id, bar.listing_id);
    Ok(InstrumentRegistration {
        instrument: crate::bei_identity::equity_instrument(&bar.symbol, None)?,
        listing,
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: source_product.to_string(),
    })
}

fn classify_bei_product(lower_name: &str) -> (&'static str, &'static str, Vec<String>) {
    if lower_name == "idx-equity-eod.zip" {
        (
            "idx_equity_eod_full",
            "bei-eod-full-2020",
            vec![
                "1-day snapshot only (2020-02-17 / 2020-03-03)".to_string(),
                "No ISIN and no corporate actions".to_string(),
            ],
        )
    } else if lower_name.contains("professional") {
        (
            "idx_equity_eod_professional",
            "bei-eod-prof-2021",
            vec![
                "26 trading days only (2021-01-04..2021-02-08)".to_string(),
                "No Open price, no ISIN, no corporate actions".to_string(),
            ],
        )
    } else if lower_name.contains("basic") && lower_name.contains("eod") {
        (
            "idx_equity_eod_basic",
            "bei-eod-basic-2021",
            vec![
                "26 trading days only (2021-01-04..2021-02-08)".to_string(),
                "No Open/High/Low/Bid/Offer, no ISIN, no corporate actions".to_string(),
            ],
        )
    } else if lower_name.contains("indices-weight") {
        (
            "idx_equity_eod_indices_weight",
            "bei-eod-weight-xls-2021",
            vec![
                "Legacy .xls constituent weight files; stored as raw artifact provenance"
                    .to_string(),
            ],
        )
    } else if lower_name.contains("indices") {
        (
            "idx_equity_eod_indices",
            "bei-eod-indices-2021",
            vec!["26 trading days only; no Open price for IHSG/indices".to_string()],
        )
    } else if lower_name.contains("recapitulation") {
        (
            "idx_equity_eod_recapitulation",
            "bei-eod-recap-2021",
            vec!["Market-wide aggregates only; no per-ticker rows".to_string()],
        )
    } else if lower_name.contains("e0x3") {
        (
            "idx_data_reference_e0x3",
            "idxnet-e0x3-xml-v2",
            vec![
                "Single XML disclosure sample (BEEF); no ISIN".to_string(),
                "Demonstrates post-ex-date revision (submitDateTime > ex_date)".to_string(),
            ],
        )
    } else if lower_name.starts_with("itch-basic") {
        (
            "idx_itch_basic",
            "idx-itch-basic-json-2021",
            vec![
                "Single Saturday mock/test session (2021-03-06)".to_string(),
                "Type H misses pre-session suspended stocks (e.g., COWL)".to_string(),
            ],
        )
    } else {
        ("bei_unknown", "unknown", vec![])
    }
}

fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_canonical_digest(
    pipeline_version: &str,
    artifacts: &[RawArtifact],
    instruments: &[InstrumentRegistration],
    daily_bars: &[DailyBar],
    index_bars: &[IndexBar],
    corporate_actions: &[CorporateActionEvent],
    trading_states: &[TradingStateEvent],
    quarantine: &[QuarantineRecord],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(pipeline_version.as_bytes());
    for a in artifacts {
        hasher.update(a.source_product.as_bytes());
        hasher.update(a.sha256_hex.as_bytes());
    }
    for i in instruments {
        hasher.update(
            format!(
                "I|{}|{}|{}|{:?}\n",
                i.listing.listing_id,
                i.instrument.canonical_instrument_id,
                i.isin().map(ToString::to_string).unwrap_or_default(),
                i.equity.as_ref().and_then(|e| e.issuer_id)
            )
            .as_bytes(),
        );
    }
    for b in daily_bars {
        hasher.update(
            format!(
                "D|{}|{}|{}|{}|{}|{}|{}|{:.4}|{:?}|{:?}|{}|{}|{}\n",
                b.source_product,
                b.trade_date,
                b.segment.as_str(),
                b.symbol,
                b.open
                    .map(|v| format!("Some({})", aiges_domain::decimal_legacy_debug_text(&v)))
                    .unwrap_or_else(|| "None".to_string()),
                b.high
                    .map(|v| format!("Some({})", aiges_domain::decimal_legacy_debug_text(&v)))
                    .unwrap_or_else(|| "None".to_string()),
                b.low
                    .map(|v| format!("Some({})", aiges_domain::decimal_legacy_debug_text(&v)))
                    .unwrap_or_else(|| "None".to_string()),
                b.close.round_dp(4),
                b.volume,
                b.isin.as_ref().map(ToString::to_string),
                b.availability.map(|a| a.as_str()).unwrap_or("UNKNOWN"),
                b.availability_note.as_deref().unwrap_or(""),
                b.data_quality.as_str()
            )
            .as_bytes(),
        );
    }
    for ix in index_bars {
        hasher.update(
            format!(
                "X|{}|{}|{}|{:.4}\n",
                ix.source_product,
                ix.trade_date,
                ix.index_name,
                ix.close.round_dp(4)
            )
            .as_bytes(),
        );
    }
    for ca in corporate_actions {
        hasher.update(
            format!(
                "C|{}|{}|{}|{:?}|{:?}|{}\n",
                ca.symbol,
                ca.form_code,
                ca.data_version,
                ca.submit_datetime,
                ca.ex_date,
                ca.is_post_ex_revision
            )
            .as_bytes(),
        );
    }
    for ts in trading_states {
        hasher.update(
            format!(
                "H|{}|{}|{}|{}|{}\n",
                ts.session_date, ts.orderbook_id, ts.timestamp_ns, ts.trading_state, ts.reason
            )
            .as_bytes(),
        );
    }
    for q in quarantine {
        hasher.update(
            format!(
                "Q|{}|{}|{}|{}|{}\n",
                q.source_product,
                q.source_file,
                q.record_locator,
                q.severity.as_str(),
                q.reason.as_str()
            )
            .as_bytes(),
        );
    }
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn itch_zip_entry_without_valid_date_is_quarantined_without_fallback() {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            writer
                .start_file("itch_without_date.txt", SimpleFileOptions::default())
                .unwrap();
            writer
                .write_all(b"{\"msg_type\":\"H\",\"orderbook_id\":1}\n")
                .unwrap();
            writer.finish().unwrap();
        }
        let zip_bytes = cursor.into_inner();
        let mut inst_out = Vec::new();
        let mut states_out = Vec::new();
        let mut quarantine_out = Vec::new();
        process_itch_zip(
            &zip_bytes,
            "idx_itch_basic",
            &mut inst_out,
            &mut states_out,
            &mut quarantine_out,
        )
        .unwrap();

        assert!(inst_out.is_empty());
        assert!(states_out.is_empty());
        assert_eq!(quarantine_out.len(), 1);
        assert_eq!(quarantine_out[0].source_file, "itch_without_date.txt");
        assert_eq!(
            quarantine_out[0].reason,
            aiges_domain::QuarantineReason::InvalidTimestamp
        );
        assert_eq!(
            quarantine_out[0].severity,
            aiges_domain::QuarantineSeverity::Rejected
        );
    }
}
