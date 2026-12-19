use aiges_domain::{
    Availability, DailyBar, DataQuality, Decimal, DomainResult, IndexBar, PriceAdjustmentBasis,
    QuarantineReason, QuarantineRecord, QuarantineSeverity, TimestampSet, VenueSegment,
    AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
};
use chrono::NaiveDate;

/// Parses BEI EoD Professional `MB*.txt` / `DB*.txt` (and `MB`/`DB` inside `idx-equity-eod.zip`).
/// Dynamically detects header column offsets so the 2021-01-11 `Remarks` width shift is handled cleanly.
pub fn parse_eod_professional_txt(
    content: &str,
    board: VenueSegment,
    trade_date: NaiveDate,
    source_product: &str,
    source_file: &str,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<(Vec<DailyBar>, Vec<QuarantineRecord>)> {
    let mut bars = Vec::new();
    let mut quarantine = Vec::new();

    // Locate header line containing `Code`, `Name`, `Remarks`, `Prev`, `High`, `Low`, `Close`, `Offer`, `Bid`
    let header_line = content.lines().find(|l| {
        l.contains("Code") && l.contains("Prev") && l.contains("Close") && l.contains("Bid")
    });

    let Some(hdr) = header_line else {
        quarantine.push(QuarantineRecord {
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            record_locator: "header".to_string(),
            symbol: None,
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason: QuarantineReason::UnparseableRow,
            detail: "missing expected MB/DB column header".to_string(),
            raw_excerpt: content.lines().take(5).collect::<Vec<_>>().join(" | "),
        });
        return Ok((bars, quarantine));
    };

    // Derive robust byte offsets from header labels.
    // Data values are right-aligned under each numeric header label.
    let col_code = hdr.find("Code").unwrap_or(5);
    let col_name = hdr.find("Name").unwrap_or(14);
    let col_remarks = hdr.find("Remarks").unwrap_or(65);
    let col_prev_end = hdr.find("Prev").map(|i| i + 4).unwrap_or(col_remarks + 20);
    let col_high_end = hdr.find("High").map(|i| i + 4).unwrap_or(col_prev_end + 11);
    let col_low_end = hdr.find("Low").map(|i| i + 3).unwrap_or(col_high_end + 11);
    let col_close_end = hdr.find("Close").map(|i| i + 5).unwrap_or(col_low_end + 11);
    let col_change_end = hdr
        .find("Change")
        .map(|i| i + 6)
        .unwrap_or(col_close_end + 11);
    let col_vol_end = hdr
        .find("Volume")
        .map(|i| i + 6)
        .unwrap_or(col_change_end + 19);
    let col_val_end = hdr.find("Value").map(|i| i + 5).unwrap_or(col_vol_end + 19);
    let col_freq_end = hdr.find("Freq").map(|i| i + 4).unwrap_or(col_val_end + 11);
    let col_index_end = hdr
        .find("Index")
        .map(|i| i + 5)
        .unwrap_or(col_freq_end + 13);
    let col_offer_end = hdr
        .find("Offer")
        .map(|i| i + 5)
        .unwrap_or(col_index_end + 11);
    let col_offer_vol_end = hdr
        .find("Offer Vol")
        .map(|i| i + 9)
        .unwrap_or(col_offer_end + 21);
    let col_bid_end = hdr
        .rfind("Bid Vol")
        .and_then(|bv| hdr[..bv].rfind("Bid").map(|i| i + 3))
        .unwrap_or(col_offer_vol_end + 11);
    let col_bid_vol_end = hdr
        .find("Bid Vol")
        .map(|i| i + 7)
        .unwrap_or(col_bid_end + 21);

    for (line_idx, line) in content.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        // Data rows begin with an integer row number (`No`).
        let first_tok = trimmed.split_whitespace().next().unwrap_or("");
        if first_tok.parse::<u32>().is_err() {
            continue;
        }
        if line.len() < col_close_end {
            continue;
        }

        let raw_code = slice_safe(line, col_code, col_name).trim();
        let ticker = match crate::bei_identity::bei_symbol(raw_code) {
            Ok(t) => t,
            Err(err) => {
                quarantine.push(QuarantineRecord {
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                    record_locator: format!("line:{}", line_idx + 1),
                    symbol: Some(raw_code.to_string()),
                    severity: QuarantineSeverity::Rejected,
                    data_quality: DataQuality::Quarantined,
                    reason: QuarantineReason::InvalidSymbol,
                    detail: err.to_string(),
                    raw_excerpt: line.chars().take(120).collect(),
                });
                continue;
            }
        };

        // Remarks sits between `col_remarks` and start of `Prev` numeric field (approx `col_prev_end - 11`).
        let remarks_end = col_prev_end.saturating_sub(11).max(col_remarks);
        let remarks_str = slice_safe(line, col_remarks, remarks_end)
            .trim()
            .to_string();
        let remarks = if remarks_str.is_empty() {
            None
        } else {
            Some(remarks_str)
        };

        let prev_close = parse_num_decimal(slice_safe(line, remarks_end, col_prev_end));
        let high = parse_num_decimal(slice_safe(line, col_prev_end, col_high_end));
        let low = parse_num_decimal(slice_safe(line, col_high_end, col_low_end));
        let close = match parse_num_decimal(slice_safe(line, col_low_end, col_close_end)) {
            Some(c) => c,
            None => {
                quarantine.push(QuarantineRecord {
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                    record_locator: format!("line:{}", line_idx + 1),
                    symbol: Some(ticker.as_str().to_string()),
                    severity: QuarantineSeverity::Rejected,
                    data_quality: DataQuality::Quarantined,
                    reason: QuarantineReason::UnparseableRow,
                    detail: "missing or non-numeric Close price".to_string(),
                    raw_excerpt: line.chars().take(140).collect(),
                });
                continue;
            }
        };
        let change = parse_num_decimal(slice_safe(line, col_close_end, col_change_end));
        let volume = parse_num_i64(slice_safe(line, col_change_end, col_vol_end));
        let value = parse_num_decimal(slice_safe(line, col_vol_end, col_val_end));
        let frequency = parse_num_i64(slice_safe(line, col_val_end, col_freq_end));
        let offer = parse_num_decimal(slice_safe(line, col_index_end, col_offer_end));
        let offer_vol = parse_num_i64(slice_safe(line, col_offer_end + 6, col_offer_vol_end));
        let bid = parse_num_decimal(slice_safe(line, col_offer_vol_end, col_bid_end));
        let bid_vol = parse_num_i64(slice_safe(
            line,
            col_bid_end + 6,
            col_bid_vol_end.max(line.len()),
        ));

        let (availability, availability_note) =
            classify_eod_availability(volume, frequency, high, low, remarks.as_deref());

        bars.push(DailyBar {
            listing_id: crate::bei_identity::equity_listing_id(&ticker, &board)?,
            symbol: ticker,
            isin: None, // Absent in EoD Professional TXT; enriched only if verified externally.
            segment: board.clone(),
            trade_date,
            prev_close,
            open: None, // Empirically absent in EoD Professional.
            high,
            low,
            close,
            change,
            volume,
            value,
            frequency,
            offer,
            offer_volume: offer_vol,
            bid,
            bid_volume: bid_vol,
            remarks,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability,
            availability_note,
            data_quality: DataQuality::Fresh,
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            // Date-only source: the trading date is `trade_date`; no instant, publication or
            // availability time is stated, so those stay unknown (never derived from the date).
            timestamps: TimestampSet::received(received_at),
        });
    }

    Ok((bars, quarantine))
}

/// Parses BEI EoD Basic `SQ*.txt` / `SQ*.TXT` (including `SQ200217.TXT` inside `idx-equity-eod.zip`).
/// Uses the dashed ruler line (`--- --------------- --- ...`) so layout shifts on 2021-01-11 are parsed cleanly.
pub fn parse_eod_basic_sq_txt(
    content: &str,
    trade_date: NaiveDate,
    source_product: &str,
    source_file: &str,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<(Vec<DailyBar>, Vec<QuarantineRecord>)> {
    let mut bars = Vec::new();
    let mut quarantine = Vec::new();

    // Locate dashed separator line with >= 8 dash groups
    let ruler = content.lines().find(|l| {
        let groups = dash_spans(l);
        groups.len() >= 8
    });

    let Some(ruler_line) = ruler else {
        quarantine.push(QuarantineRecord {
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            record_locator: "ruler".to_string(),
            symbol: None,
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason: QuarantineReason::UnparseableRow,
            detail: "missing dashed column ruler in SQ file".to_string(),
            raw_excerpt: content.lines().take(12).collect::<Vec<_>>().join(" | "),
        });
        return Ok((bars, quarantine));
    };

    let spans = dash_spans(ruler_line);
    // Expected SQ spans (12 columns):
    // 0:No, 1:Code, 2:Name, 3:Remarks, 4:Prev, 5:Close, 6:Change, 7:%, 8:Freq, 9:Volume, 10:Value, 11:Board
    // Older 2020 SQ may have 11 columns if Remarks column is absent or merged; detect by span count.
    let has_remarks_col = spans.len() >= 12;

    for (line_idx, line) in content.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with("---") {
            continue;
        }
        let first_tok = trimmed.split_whitespace().next().unwrap_or("");
        if first_tok.parse::<u32>().is_err() {
            continue;
        }

        let (code_s, remarks_opt, prev_s, close_s, change_s, freq_s, vol_s, val_s, board_s) =
            if has_remarks_col {
                let rem = span_slice(line, spans[3]).trim().to_string();
                (
                    span_slice(line, spans[1]).trim(),
                    if rem.is_empty() { None } else { Some(rem) },
                    span_slice(line, spans[4]),
                    span_slice(line, spans[5]),
                    span_slice(line, spans[6]),
                    span_slice(line, spans[8]),
                    span_slice(line, spans[9]),
                    span_slice(line, spans[10]),
                    spans
                        .get(11)
                        .map(|&sp| span_slice(line, sp).trim())
                        .unwrap_or("SQ"),
                )
            } else {
                // Fallback for 11-column or older SQ layouts: parse numeric columns from right to left.
                let code = span_slice(line, spans[1]).trim();
                let rem = if spans.len() >= 11 {
                    let s = span_slice(line, spans[3]).trim().to_string();
                    if s.is_empty() {
                        None
                    } else {
                        Some(s)
                    }
                } else {
                    None
                };
                let n = spans.len();
                (
                    code,
                    rem,
                    span_slice(line, spans[n - 7]),
                    span_slice(line, spans[n - 6]),
                    span_slice(line, spans[n - 5]),
                    span_slice(line, spans[n - 3]),
                    span_slice(line, spans[n - 2]),
                    span_slice(line, spans[n - 1]),
                    "SQ",
                )
            };

        let ticker = match crate::bei_identity::bei_symbol(code_s) {
            Ok(t) => t,
            Err(err) => {
                quarantine.push(QuarantineRecord {
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                    record_locator: format!("line:{}", line_idx + 1),
                    symbol: Some(code_s.to_string()),
                    severity: QuarantineSeverity::Rejected,
                    data_quality: DataQuality::Quarantined,
                    reason: QuarantineReason::InvalidSymbol,
                    detail: err.to_string(),
                    raw_excerpt: line.chars().take(120).collect(),
                });
                continue;
            }
        };

        let close = match parse_num_decimal(close_s) {
            Some(c) => c,
            None => {
                quarantine.push(QuarantineRecord {
                    source_product: source_product.to_string(),
                    source_file: source_file.to_string(),
                    record_locator: format!("line:{}", line_idx + 1),
                    symbol: Some(ticker.as_str().to_string()),
                    severity: QuarantineSeverity::Rejected,
                    data_quality: DataQuality::Quarantined,
                    reason: QuarantineReason::UnparseableRow,
                    detail: format!("invalid Close token in SQ: '{close_s}'"),
                    raw_excerpt: line.chars().take(120).collect(),
                });
                continue;
            }
        };

        let prev_close = parse_num_decimal(prev_s);
        let change = parse_num_decimal(change_s);
        let frequency = parse_num_i64(freq_s);
        let volume = parse_num_i64(vol_s);
        let value = parse_num_decimal(val_s);
        let board = if board_s.is_empty() {
            crate::bei_identity::segment(crate::bei_identity::SEG_ALL_BOARDS)
        } else {
            match crate::bei_identity::bei_segment(board_s) {
                Ok(b) => b,
                Err(err) => {
                    quarantine.push(QuarantineRecord {
                        source_product: source_product.to_string(),
                        source_file: source_file.to_string(),
                        record_locator: format!("line:{}", line_idx + 1),
                        symbol: Some(ticker.as_str().to_string()),
                        severity: QuarantineSeverity::Rejected,
                        data_quality: DataQuality::Quarantined,
                        reason: QuarantineReason::MissingSourceIdentity,
                        detail: format!("invalid board code in SQ: '{board_s}': {err}"),
                        raw_excerpt: line.chars().take(120).collect(),
                    });
                    continue;
                }
            }
        };
        let (availability, availability_note) =
            classify_eod_availability(volume, frequency, None, None, remarks_opt.as_deref());

        bars.push(DailyBar {
            listing_id: crate::bei_identity::equity_listing_id(&ticker, &board)?,
            symbol: ticker,
            isin: None,
            segment: board,
            trade_date,
            prev_close,
            open: None, // Absent in SQ; may be enriched from SO*.DBF when present in EoD full bundle.
            high: None, // Absent in EoD Basic SQ.
            low: None,  // Absent in EoD Basic SQ.
            close,
            change,
            volume,
            value,
            frequency,
            offer: None,
            offer_volume: None,
            bid: None,
            bid_volume: None,
            remarks: remarks_opt,
            adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
            availability,
            availability_note,
            data_quality: DataQuality::Fresh,
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            // Date-only source: the trading date is `trade_date`; no instant, publication or
            // availability time is stated, so those stay unknown (never derived from the date).
            timestamps: TimestampSet::received(received_at),
        });
    }

    Ok((bars, quarantine))
}

/// Parses BEI EoD Indices `IX*.txt` (including `Composite Index` / IHSG and sectoral indices).
pub fn parse_eod_indices_txt(
    content: &str,
    trade_date: NaiveDate,
    source_product: &str,
    source_file: &str,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<(Vec<IndexBar>, Vec<QuarantineRecord>)> {
    let mut bars = Vec::new();
    let mut quarantine = Vec::new();

    let ruler = content.lines().find(|l| dash_spans(l).len() >= 10);
    let Some(ruler_line) = ruler else {
        quarantine.push(QuarantineRecord {
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            record_locator: "ruler".to_string(),
            symbol: None,
            severity: QuarantineSeverity::Rejected,
            data_quality: DataQuality::Quarantined,
            reason: QuarantineReason::UnparseableRow,
            detail: "missing dashed column ruler in IX file".to_string(),
            raw_excerpt: content.lines().take(12).collect::<Vec<_>>().join(" | "),
        });
        return Ok((bars, quarantine));
    };

    // IX spans (12 columns):
    // 0:No, 1:Index, 2:Previous, 3:Highest, 4:Lowest, 5:Today(Close), 6:Change, 7:Stock,
    // 8:Volume, 9:Value, 10:Freq, 11:Market Capitalization
    let spans = dash_spans(ruler_line);
    if spans.len() < 11 {
        return Ok((bars, quarantine));
    }

    for (line_idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("---") {
            continue;
        }
        let all_toks: Vec<&str> = trimmed.split_whitespace().collect();
        if all_toks.len() < 12 || all_toks[0].parse::<u32>().is_err() {
            continue;
        }

        // Right-to-left split of the 10 trailing numeric columns makes parsing immune
        // to IDX-IC sector names overflowing the 32-char dashed ruler (introduced 2021-01-25).
        let num_start = all_toks.len() - 10;
        let index_name = all_toks[1..num_start].join(" ");
        if index_name.is_empty() {
            continue;
        }
        let toks = &all_toks[num_start..];

        let prev_close = parse_num_decimal(toks[0]);
        let high = parse_num_decimal(toks[1]);
        let low = parse_num_decimal(toks[2]);
        let Some(close) = parse_num_decimal(toks[3]) else {
            quarantine.push(QuarantineRecord {
                source_product: source_product.to_string(),
                source_file: source_file.to_string(),
                record_locator: format!("line:{}", line_idx + 1),
                symbol: Some(index_name),
                severity: QuarantineSeverity::Rejected,
                data_quality: DataQuality::Quarantined,
                reason: QuarantineReason::UnparseableRow,
                detail: format!("non-numeric Today/Close token in IX row: '{}'", toks[3]),
                raw_excerpt: line.chars().take(140).collect(),
            });
            continue;
        };
        let change = parse_num_decimal(toks[4]);
        let constituent_count = parse_num_i64(toks[5]);
        let volume = parse_num_i64(toks[6]);
        let value = parse_num_decimal(toks[7]);
        let frequency = parse_num_i64(toks[8]);
        let market_cap = parse_num_decimal(toks[9]);

        bars.push(IndexBar {
            listing_id: crate::bei_identity::index_listing_id(&index_name)?,
            index_name,
            trade_date,
            prev_close,
            open: None, // Empirically absent in BEI IX files.
            high,
            low,
            close,
            change,
            constituent_count,
            volume,
            value,
            frequency,
            market_cap,
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            // Date-only source: the trading date is `trade_date`; no instant, publication or
            // availability time is stated, so those stay unknown (never derived from the date).
            timestamps: TimestampSet::received(received_at),
        });
    }

    Ok((bars, quarantine))
}

/// Extracts `YYMMDD` date from BEI file names like `MB210104.txt`, `SQ200217.TXT`, `IX210208.txt`.
pub fn parse_bei_filename_date(file_name: &str) -> Option<NaiveDate> {
    let stem = file_name.rsplit('/').next().unwrap_or(file_name);
    let digits: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 6 {
        let yy: i32 = digits[0..2].parse().ok()?;
        let mm: u32 = digits[2..4].parse().ok()?;
        let dd: u32 = digits[4..6].parse().ok()?;
        NaiveDate::from_ymd_opt(2000 + yy, mm, dd)
    } else if digits.len() >= 8 {
        let yyyy: i32 = digits[0..4].parse().ok()?;
        let mm: u32 = digits[4..6].parse().ok()?;
        let dd: u32 = digits[6..8].parse().ok()?;
        NaiveDate::from_ymd_opt(yyyy, mm, dd)
    } else {
        None
    }
}

fn classify_eod_availability(
    volume: Option<i64>,
    frequency: Option<i64>,
    high: Option<Decimal>,
    low: Option<Decimal>,
    remarks: Option<&str>,
) -> (Option<Availability>, Option<String>) {
    let zero_activity = volume.unwrap_or(0) == 0 && frequency.unwrap_or(0) == 0;
    let zero_hl = high.map(|h| h == Decimal::ZERO).unwrap_or(false)
        && low.map(|l| l == Decimal::ZERO).unwrap_or(false);
    let has_special_l = remarks
        .map(|r| r.len() > 21 && r.as_bytes().get(21) == Some(&b'L'))
        .unwrap_or(false);

    if zero_activity || zero_hl || has_special_l {
        // EoD has no authoritative suspension flag: keep availability unknown and record why.
        (
            None,
            Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE.to_string()),
        )
    } else {
        // Market Clock (T0-14) has not computed availability yet; never default to OPEN.
        (None, None)
    }
}

fn dash_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'-' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'-' {
                i += 1;
            }
            if i - start >= 2 {
                spans.push((start, i));
            }
        } else {
            i += 1;
        }
    }
    spans
}

fn span_slice(line: &str, (start, end): (usize, usize)) -> &str {
    slice_safe(line, start, end)
}

fn slice_safe(line: &str, start: usize, end: usize) -> &str {
    if start >= line.len() || start >= end {
        return "";
    }
    let e = end.min(line.len());
    // BEI TXT files are ASCII/Latin-1 decoded to UTF-8; clamp to valid char boundaries.
    let mut s = start;
    while s < line.len() && !line.is_char_boundary(s) {
        s += 1;
    }
    let mut e2 = e;
    while e2 > s && !line.is_char_boundary(e2) {
        e2 -= 1;
    }
    &line[s..e2]
}

fn parse_num_decimal(raw: &str) -> Option<Decimal> {
    let cleaned = raw.trim().replace(',', "");
    if cleaned.is_empty() || cleaned == "-" {
        return None;
    }
    cleaned.parse::<Decimal>().ok()
}

fn parse_num_i64(raw: &str) -> Option<i64> {
    let cleaned = raw.trim().replace(',', "");
    if cleaned.is_empty() || cleaned == "-" {
        return None;
    }
    cleaned.parse::<i64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn parses_bei_filename_dates() {
        assert_eq!(
            parse_bei_filename_date("IDX Equity EoD Basic/Stock Quotation/SQ210104.txt"),
            NaiveDate::from_ymd_opt(2021, 1, 4)
        );
        assert_eq!(
            parse_bei_filename_date("MB200303.TXT"),
            NaiveDate::from_ymd_opt(2020, 3, 3)
        );
        assert_eq!(
            parse_bei_filename_date("ITCH_BASIC_20210306.txt"),
            NaiveDate::from_ymd_opt(2021, 3, 6)
        );
    }

    #[test]
    fn handles_eod_professional_remarks_width_shift() {
        let pre_shift = "\
List of Securities Quotation Main Board
Date: Monday, 04 January 2021

 No  Code     Name                                               Remarks          Prev       High        Low      Close     Change             Volume              Value       Freq        Index      Offer  T/J          Offer Vol        Bid  T/B            Bid Vol

   1 AALI     Astra Agro Lestari Tbk.                                           12,325     13,200     12,000     13,075        750          7,612,600     97,245,612,500      5,964    1,062.180     13,100  J               29,400     13,075  T/B            185,400
";
        let post_shift = "\
List of Securities Quotation Main Board
Date: Monday, 11 January 2021

 No  Code     Name                                               Remarks                                          Prev       High        Low      Close     Change             Volume              Value       Freq        Index      Offer  T/J          Offer Vol        Bid  T/B            Bid Vol

   1 AALI     Astra Agro Lestari Tbk.                            --M-1M3EM2000012--------------                 13,000     13,200     12,675     12,700       -300          3,662,600     47,210,752,500      3,969    1,031.716     12,750  J                  100     12,700  T/B            186,500
";
        let (b1, q1) = parse_eod_professional_txt(
            pre_shift,
            crate::bei_identity::segment(crate::bei_identity::SEG_MAIN_BOARD),
            NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
            "idx_equity_eod_professional",
            "MB210104.txt",
            aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        )
        .unwrap();
        assert!(q1.is_empty());
        assert_eq!(b1.len(), 1);
        assert_eq!(b1[0].symbol.as_str(), "AALI");
        assert_eq!(b1[0].prev_close, Some(dec!(12325)));
        assert_eq!(b1[0].high, Some(dec!(13200)));
        assert_eq!(b1[0].low, Some(dec!(12000)));
        assert_eq!(b1[0].close, dec!(13075));
        assert_eq!(b1[0].open, None);
        assert_eq!(b1[0].offer, Some(dec!(13100)));
        assert_eq!(b1[0].bid, Some(dec!(13075)));
        assert_eq!(b1[0].availability, None);
        assert_eq!(b1[0].availability_note, None);
        assert_eq!(b1[0].data_quality, DataQuality::Fresh);

        // The legacy EoD row maps to a universal daily Bar observation without guessing
        // the absent open price or the price basis of zero-activity rows.
        let observation = aiges_domain::Observation::from(&b1[0]);
        assert_eq!(
            observation.price_semantic(),
            aiges_domain::ObservationValue::present(aiges_domain::PriceSemantic::Last)
        );
        match observation.kind {
            aiges_domain::ObservationKind::Bar(bar_obs) => {
                assert_eq!(
                    bar_obs.price_basis,
                    aiges_domain::ObservationValue::present(aiges_domain::BarPriceBasis::Last)
                );
                assert_eq!(
                    bar_obs.volume_kind,
                    aiges_domain::ObservationValue::present(aiges_domain::VolumeKind::Exchange)
                );
                assert!(matches!(
                    bar_obs.open,
                    aiges_domain::ObservationValue::Missing { .. }
                ));
            }
            other => panic!("expected Bar observation, got {other:?}"),
        }

        let (b2, q2) = parse_eod_professional_txt(
            post_shift,
            crate::bei_identity::segment(crate::bei_identity::SEG_MAIN_BOARD),
            NaiveDate::from_ymd_opt(2021, 1, 11).unwrap(),
            "idx_equity_eod_professional",
            "MB210111.txt",
            aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        )
        .unwrap();
        assert!(q2.is_empty());
        assert_eq!(b2.len(), 1);
        assert_eq!(b2[0].symbol.as_str(), "AALI");
        assert_eq!(b2[0].close, dec!(12700));
        assert_eq!(
            b2[0].remarks.as_deref(),
            Some("--M-1M3EM2000012--------------")
        );
        assert_eq!(b2[0].offer, Some(dec!(12750)));
        assert_eq!(b2[0].bid, Some(dec!(12700)));
    }

    #[test]
    fn handles_long_idx_ic_sector_index_names_overflowing_ruler() {
        let sample = "\
                                                                  IDX INDEX LIST
  --- --------------------------------        -------- -------- -------- -------- --------- ------ --------------- -------------------  -------   ---------------------
  40  IDX Sector Consumer Non-Cyclicals        786.367  787.929  770.534  781.652    -4.715     87   1,067,754,030   1,075,732,057,422  136,310   1,177,996,271,484,270
  47  IDX Sector Transportation & Logistic     956.481  958.304  919.827  935.098   -21.383     26   1,113,392,800     175,553,813,800   23,676      26,556,122,576,362
";
        let (bars, q) = parse_eod_indices_txt(
            sample,
            NaiveDate::from_ymd_opt(2021, 1, 25).unwrap(),
            "idx_equity_eod_indices",
            "IX210125.TXT",
            aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        )
        .unwrap();
        assert!(q.is_empty());
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].index_name, "IDX Sector Consumer Non-Cyclicals");
        assert_eq!(bars[0].prev_close, Some(dec!(786.367)));
        assert_eq!(bars[0].high, Some(dec!(787.929)));
        assert_eq!(bars[0].low, Some(dec!(770.534)));
        assert_eq!(bars[0].close, dec!(781.652));
        assert_eq!(bars[1].index_name, "IDX Sector Transportation & Logistic");
        assert_eq!(bars[1].high, Some(dec!(958.304)));
        assert_eq!(bars[1].low, Some(dec!(919.827)));
    }

    #[test]
    fn eod_zero_trade_keeps_availability_unknown_with_reason_and_never_defaults_open() {
        // Active row: availability not computed yet (Market Clock T0-14), never OPEN.
        let (availability, note) = classify_eod_availability(
            Some(1_000),
            Some(10),
            Some(dec!(1100)),
            Some(dec!(1000)),
            None,
        );
        assert_eq!(availability, None);
        assert_eq!(note, None);

        // Zero-trade row: availability stays unknown, reason recorded.
        let (availability, note) =
            classify_eod_availability(Some(0), Some(0), Some(dec!(0)), Some(dec!(0)), None);
        assert_eq!(availability, None);
        assert_eq!(
            note.as_deref(),
            Some(AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE)
        );
    }
}
