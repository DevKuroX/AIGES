use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};

use aiges_domain::{
    DataQuality, DomainError, DomainResult, EquityReference, InstrumentRegistration, Isin,
    QuarantineReason, QuarantineRecord, QuarantineSeverity, Symbol, TradingStateEvent,
    VenueSegment,
};
use chrono::NaiveDate;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct ItchEnvelope {
    #[serde(rename = "Type")]
    msg_type: String,
    #[serde(rename = "Orderbook")]
    orderbook: Option<i64>,
    #[serde(rename = "ISIN")]
    isin: Option<String>,
    #[serde(rename = "SecCode")]
    sec_code: Option<String>,
    #[serde(rename = "Currency")]
    currency: Option<String>,
    #[serde(rename = "Group")]
    group: Option<String>,
    #[serde(rename = "IssuerId")]
    issuer_id: Option<i64>,
    #[serde(rename = "IPOPrice")]
    ipo_price: Option<i64>,
    #[serde(rename = "ListedShares")]
    listed_shares: Option<i64>,
    #[serde(rename = "TradeableShares")]
    tradeable_shares: Option<i64>,
    #[serde(rename = "DelistingOrMaturityDate")]
    delisting_date: Option<i64>,
    #[serde(rename = "Timestamp")]
    timestamp: Option<i64>,
    #[serde(rename = "TradingState")]
    trading_state: Option<String>,
    #[serde(rename = "Reason")]
    reason: Option<String>,
}

#[derive(Debug, Default)]
pub struct ItchParseOutput {
    pub total_messages: usize,
    pub message_counts: BTreeMap<String, usize>,
    pub instruments: Vec<InstrumentRegistration>,
    pub trading_states: Vec<TradingStateEvent>,
    pub quarantine: Vec<QuarantineRecord>,
}

/// Streams IDX ITCH Basic JSON array file line-by-line (memory-efficient for 150+ MB files).
/// Extracts `Type R` (Orderbook Directory with verified `ISIN`) and `Type H` (Trading State).
pub fn parse_itch_stream<R: Read>(
    reader: R,
    session_date: NaiveDate,
    source_product: &str,
    source_file: &str,
) -> DomainResult<ItchParseOutput> {
    let buf_reader = BufReader::new(reader);
    let mut out = ItchParseOutput::default();

    // Map Orderbook ID -> (Symbol, Option<Isin>, VenueSegment) for joining Type H events.
    let mut orderbook_map: BTreeMap<i64, (Symbol, Option<Isin>, VenueSegment)> = BTreeMap::new();

    for (line_idx, line_res) in buf_reader.lines().enumerate() {
        let line = line_res.map_err(|e| DomainError::IoError(e.to_string()))?;
        let trimmed = line
            .trim()
            .trim_start_matches('[')
            .trim_start_matches(',')
            .trim_end_matches(']')
            .trim_end_matches(',')
            .trim();

        if !trimmed.starts_with('{') {
            continue;
        }

        // Fast-path: count all message types, but only fully deserialize `R` and `H`
        // to keep parsing 1M+ messages fast (~0.4s in release / ~1.5s in debug).
        if let Some(msg_type) = extract_fast_type(trimmed) {
            out.total_messages += 1;
            *out.message_counts.entry(msg_type.to_string()).or_insert(0) += 1;
            if msg_type != "R" && msg_type != "H" {
                continue;
            }
        }

        let env: ItchEnvelope = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                out.quarantine.push(QuarantineRecord {
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                    record_locator: format!("line:{}", line_idx + 1),
                    symbol: None,
                    severity: QuarantineSeverity::Rejected,
                    data_quality: DataQuality::Quarantined,
                    reason: QuarantineReason::UnparseableRow,
                    detail: err.to_string(),
                    raw_excerpt: trimmed.chars().take(140).collect(),
                });
                continue;
            }
        };

        match env.msg_type.as_str() {
            "R" => {
                let raw_ticker = env.sec_code.as_deref().unwrap_or("").trim();
                let ticker = match crate::bei_identity::bei_symbol(raw_ticker) {
                    Ok(t) => t,
                    Err(err) => {
                        out.quarantine.push(QuarantineRecord {
                            source_product: source_product.to_string(),
                            source_file: source_file.to_string(),
                            record_locator: format!("line:{}", line_idx + 1),
                            symbol: Some(raw_ticker.to_string()),
                            severity: QuarantineSeverity::Rejected,
                            data_quality: DataQuality::Quarantined,
                            reason: QuarantineReason::InvalidSymbol,
                            detail: err.to_string(),
                            raw_excerpt: trimmed.chars().take(140).collect(),
                        });
                        continue;
                    }
                };

                let isin = match env.isin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(raw_isin) => match Isin::new(raw_isin) {
                        Ok(valid) => Some(valid),
                        Err(err) => {
                            out.quarantine.push(QuarantineRecord {
                                source_product: source_product.to_string(),
                                source_file: source_file.to_string(),
                                record_locator: format!("line:{}", line_idx + 1),
                                symbol: Some(ticker.as_str().to_string()),
                                severity: QuarantineSeverity::Rejected,
                                data_quality: DataQuality::Quarantined,
                                reason: QuarantineReason::InvalidIsin,
                                detail: err.to_string(),
                                raw_excerpt: trimmed.chars().take(140).collect(),
                            });
                            continue;
                        }
                    },
                    None => None,
                };

                let raw_group = env.group.as_deref().unwrap_or("");
                let board = match crate::bei_identity::bei_segment(raw_group) {
                    Ok(b) => b,
                    Err(err) => {
                        // Fail-closed: a listing without a valid board cannot be identified.
                        out.quarantine.push(QuarantineRecord {
                            source_product: source_product.to_string(),
                            source_file: source_file.to_string(),
                            record_locator: format!("line:{}", line_idx + 1),
                            symbol: Some(ticker.as_str().to_string()),
                            severity: QuarantineSeverity::Rejected,
                            data_quality: DataQuality::Quarantined,
                            reason: QuarantineReason::MissingSourceIdentity,
                            detail: format!("invalid or missing board/group '{raw_group}': {err}"),
                            raw_excerpt: trimmed.chars().take(140).collect(),
                        });
                        continue;
                    }
                };
                let currency = env
                    .currency
                    .as_deref()
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .unwrap_or(crate::bei_identity::IDX_CURRENCY)
                    .to_string();
                let (instrument, listing) = match (
                    crate::bei_identity::equity_instrument(&ticker, isin.as_ref()),
                    crate::bei_identity::equity_listing_in(&ticker, &board, &currency),
                ) {
                    (Ok(i), Ok(l)) => (i, l),
                    (Err(err), _) | (_, Err(err)) => {
                        out.quarantine.push(QuarantineRecord {
                            source_product: source_product.to_string(),
                            source_file: source_file.to_string(),
                            record_locator: format!("line:{}", line_idx + 1),
                            symbol: Some(ticker.as_str().to_string()),
                            severity: QuarantineSeverity::Rejected,
                            data_quality: DataQuality::Quarantined,
                            reason: QuarantineReason::MissingSourceIdentity,
                            detail: err.to_string(),
                            raw_excerpt: trimmed.chars().take(140).collect(),
                        });
                        continue;
                    }
                };
                if let Some(ob_id) = env.orderbook {
                    orderbook_map.insert(ob_id, (ticker.clone(), isin.clone(), board.clone()));
                }

                let delist = env.delisting_date.filter(|&d| d > 0).map(|d| d.to_string());

                out.instruments.push(InstrumentRegistration {
                    instrument,
                    listing,
                    name: None,
                    equity: Some(EquityReference {
                        issuer_id: env.issuer_id,
                        ipo_price: env.ipo_price,
                        listed_shares: env.listed_shares,
                        tradeable_shares: env.tradeable_shares,
                    }),
                    delisting_or_maturity_date: delist,
                    source_product: source_product.to_string(),
                });
            }
            "H" => {
                let ob_id = env.orderbook.unwrap_or(-1);
                let (ticker, isin, board) = orderbook_map
                    .get(&ob_id)
                    .map(|(t, i, b)| (Some(t.clone()), i.clone(), Some(b.clone())))
                    .unwrap_or((None, None, None));

                out.trading_states.push(TradingStateEvent {
                    venue_id: crate::bei_identity::venue_id(),
                    session_date,
                    orderbook_id: ob_id,
                    symbol: ticker,
                    isin,
                    segment: board,
                    timestamp_ns: env.timestamp.unwrap_or(0),
                    trading_state: env.trading_state.unwrap_or_default().trim().to_string(),
                    reason: env.reason.unwrap_or_default().trim().to_string(),
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                });
            }
            _ => {}
        }
    }

    Ok(out)
}

fn extract_fast_type(line: &str) -> Option<&str> {
    let needle = "\"Type\":\"";
    if let Some(idx) = line.find(needle) {
        let rest = &line[idx + needle.len()..];
        let end = rest.find('"')?;
        return Some(&rest[..end]);
    }
    let needle_sp = "\"Type\": \"";
    let idx = line.find(needle_sp)?;
    let rest = &line[idx + needle_sp.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}
