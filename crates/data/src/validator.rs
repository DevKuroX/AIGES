use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    DailyBar, IndexBar, InstrumentIdentity, Isin, QuarantineReason, QuarantineRecord,
    QuarantineSeverity,
};

/// Result of fail-closed validation on normalized daily bars.
pub struct ValidatedBars {
    pub valid: Vec<DailyBar>,
    pub quarantine: Vec<QuarantineRecord>,
}

/// Validates normalized `DailyBar` rows fail-closed per PRD `FR-DATA-04`, `FR-DATA-05`, `FR-DATA-06`.
/// - Rejects missing source identity, non-positive close, negative prices, OHLC invariant breaches,
///   crossed bid/offer (`bid >= offer` when both > 0), and duplicate `(ticker, board, date, source_product)`.
/// - Preserves zero-trade rows (`High=0, Low=0, Vol=0, Freq=0`) as valid market-state rows when
///   `Close > 0` (consistent with IDX EoD convention where non-traded/suspended stocks carry `Prev` as `Close`).
pub fn validate_daily_bars(bars: Vec<DailyBar>) -> ValidatedBars {
    let mut valid = Vec::with_capacity(bars.len());
    let mut quarantine = Vec::new();
    let mut seen_keys: BTreeSet<(String, String, String, String)> = BTreeSet::new();

    for bar in bars {
        let locator = format!(
            "{}:{}:{}",
            bar.ticker,
            bar.board.as_str(),
            bar.trade_date
        );

        // 1. Source identity mandatory (fail-closed)
        if bar.source_product.trim().is_empty() || bar.source_file.trim().is_empty() {
            quarantine.push(QuarantineRecord {
                source_product: bar.source_product.clone(),
                source_file: bar.source_file.clone(),
                record_locator: locator,
                ticker: Some(bar.ticker.as_str().to_string()),
                severity: QuarantineSeverity::Rejected,
                reason: QuarantineReason::MissingSourceIdentity,
                detail: "source_product or source_file is empty".to_string(),
                raw_excerpt: format!("close={}", bar.close),
            });
            continue;
        }

        // 2. Duplicate detection on (ticker, board, trade_date, source_product)
        let dup_key = (
            bar.ticker.as_str().to_string(),
            bar.board.as_str().to_string(),
            bar.trade_date.to_string(),
            bar.source_product.clone(),
        );
        if !seen_keys.insert(dup_key) {
            quarantine.push(QuarantineRecord {
                source_product: bar.source_product.clone(),
                source_file: bar.source_file.clone(),
                record_locator: locator,
                ticker: Some(bar.ticker.as_str().to_string()),
                severity: QuarantineSeverity::Rejected,
                reason: QuarantineReason::DuplicateRecord,
                detail: "duplicate (ticker, board, trade_date, source_product) bar".to_string(),
                raw_excerpt: format!("close={}", bar.close),
            });
            continue;
        }

        // 3. Price positivity / finiteness
        if !bar.close.is_finite()
            || bar.close <= 0.0
            || bar.open.map(|v| !v.is_finite() || v < 0.0).unwrap_or(false)
            || bar.high.map(|v| !v.is_finite() || v < 0.0).unwrap_or(false)
            || bar.low.map(|v| !v.is_finite() || v < 0.0).unwrap_or(false)
            || bar.prev_close.map(|v| !v.is_finite() || v < 0.0).unwrap_or(false)
        {
            quarantine.push(QuarantineRecord {
                source_product: bar.source_product.clone(),
                source_file: bar.source_file.clone(),
                record_locator: locator,
                ticker: Some(bar.ticker.as_str().to_string()),
                severity: QuarantineSeverity::Rejected,
                reason: QuarantineReason::NegativeOrZeroPrice,
                detail: format!(
                    "invalid price values: open={:?} high={:?} low={:?} close={}",
                    bar.open, bar.high, bar.low, bar.close
                ),
                raw_excerpt: format!("close={}", bar.close),
            });
            continue;
        }

        // 4. OHLC invariants (only when stock actually traded, i.e., high > 0 and low > 0)
        if let (Some(h), Some(l)) = (bar.high, bar.low) {
            if h > 0.0 || l > 0.0 {
                let mut ohlc_bad = h < l || bar.close > h || bar.close < l;
                if let Some(o) = bar.open {
                    if o > 0.0 && (o > h || o < l) {
                        ohlc_bad = true;
                    }
                }
                if ohlc_bad {
                    quarantine.push(QuarantineRecord {
                        source_product: bar.source_product.clone(),
                        source_file: bar.source_file.clone(),
                        record_locator: locator,
                        ticker: Some(bar.ticker.as_str().to_string()),
                        severity: QuarantineSeverity::Rejected,
                        reason: QuarantineReason::OhlcInvariantViolation,
                        detail: format!(
                            "OHLC invariant violated: open={:?} high={h} low={l} close={}",
                            bar.open, bar.close
                        ),
                        raw_excerpt: format!("H={h} L={l} C={}", bar.close),
                    });
                    continue;
                }
            }
        }

        // 5. Crossed bid/offer check (`bid >= ask` when both sides present > 0; PRD FR-DATA-05)
        if let (Some(bid), Some(offer)) = (bar.bid, bar.offer) {
            if bid > 0.0 && offer > 0.0 && bid >= offer {
                quarantine.push(QuarantineRecord {
                    source_product: bar.source_product.clone(),
                    source_file: bar.source_file.clone(),
                    record_locator: locator,
                    ticker: Some(bar.ticker.as_str().to_string()),
                    severity: QuarantineSeverity::Rejected,
                    reason: QuarantineReason::CrossedBidOffer,
                    detail: format!("bid ({bid}) >= offer ({offer})"),
                    raw_excerpt: format!("bid={bid} offer={offer}"),
                });
                continue;
            }
        }

        valid.push(bar);
    }

    ValidatedBars { valid, quarantine }
}

/// Validates `IndexBar` rows fail-closed (source identity, close > 0, high >= low, no duplicates).
pub fn validate_index_bars(bars: Vec<IndexBar>) -> (Vec<IndexBar>, Vec<QuarantineRecord>) {
    let mut valid = Vec::with_capacity(bars.len());
    let mut quarantine = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();

    for bar in bars {
        let key = (
            bar.index_name.clone(),
            bar.trade_date.to_string(),
            bar.source_product.clone(),
        );
        if !seen.insert(key) {
            quarantine.push(QuarantineRecord {
                source_product: bar.source_product.clone(),
                source_file: bar.source_file.clone(),
                record_locator: format!("{}:{}", bar.index_name, bar.trade_date),
                ticker: Some(bar.index_name.clone()),
                severity: QuarantineSeverity::Rejected,
                reason: QuarantineReason::DuplicateRecord,
                detail: "duplicate index bar".to_string(),
                raw_excerpt: format!("close={}", bar.close),
            });
            continue;
        }
        if !bar.close.is_finite() || bar.close <= 0.0 {
            quarantine.push(QuarantineRecord {
                source_product: bar.source_product.clone(),
                source_file: bar.source_file.clone(),
                record_locator: format!("{}:{}", bar.index_name, bar.trade_date),
                ticker: Some(bar.index_name.clone()),
                severity: QuarantineSeverity::Rejected,
                reason: QuarantineReason::NegativeOrZeroPrice,
                detail: format!("non-positive index close={}", bar.close),
                raw_excerpt: format!("close={}", bar.close),
            });
            continue;
        }
        if let (Some(h), Some(l)) = (bar.high, bar.low) {
            if h < l {
                quarantine.push(QuarantineRecord {
                    source_product: bar.source_product.clone(),
                    source_file: bar.source_file.clone(),
                    record_locator: format!("{}:{}", bar.index_name, bar.trade_date),
                    ticker: Some(bar.index_name.clone()),
                    severity: QuarantineSeverity::Rejected,
                    reason: QuarantineReason::OhlcInvariantViolation,
                    detail: format!("index high ({h}) < low ({l})"),
                    raw_excerpt: format!("H={h} L={l}"),
                });
                continue;
            }
        }
        valid.push(bar);
    }

    (valid, quarantine)
}

/// Validates and deduplicates instrument identities while enforcing strict separation
/// between mutable `ticker` and permanent `isin`. Any conflicting ISIN for the same
/// `(ticker, board)` is quarantined fail-closed.
pub fn validate_and_merge_identities(
    identities: Vec<InstrumentIdentity>,
) -> (Vec<InstrumentIdentity>, Vec<QuarantineRecord>) {
    let mut merged: BTreeMap<(String, String), InstrumentIdentity> = BTreeMap::new();
    let mut quarantine = Vec::new();

    for inst in identities {
        let key = (
            inst.ticker.as_str().to_string(),
            inst.board.as_str().to_string(),
        );
        match merged.get_mut(&key) {
            None => {
                merged.insert(key, inst);
            }
            Some(existing) => {
                // Check for conflicting verified ISINs
                if let (Some(ex_isin), Some(in_isin)) = (&existing.isin, &inst.isin) {
                    if ex_isin != in_isin {
                        quarantine.push(QuarantineRecord {
                            source_product: inst.source_product.clone(),
                            source_file: "identity_merge".to_string(),
                            record_locator: format!("{}:{}", inst.ticker, inst.board.as_str()),
                            ticker: Some(inst.ticker.as_str().to_string()),
                            severity: QuarantineSeverity::Rejected,
                            reason: QuarantineReason::TickerIsinConflict,
                            detail: format!(
                                "conflicting ISIN for ({}, {}): existing={} vs incoming={}",
                                inst.ticker,
                                inst.board.as_str(),
                                ex_isin,
                                in_isin
                            ),
                            raw_excerpt: format!("{ex_isin} != {in_isin}"),
                        });
                        continue;
                    }
                }
                // Fill missing authoritative metadata without overwriting verified ISIN
                if existing.isin.is_none() && inst.isin.is_some() {
                    existing.isin = inst.isin;
                }
                if existing.issuer_id.is_none() && inst.issuer_id.is_some() {
                    existing.issuer_id = inst.issuer_id;
                }
                if existing.name.is_none() && inst.name.is_some() {
                    existing.name = inst.name;
                }
                if existing.ipo_price.is_none() && inst.ipo_price.is_some() {
                    existing.ipo_price = inst.ipo_price;
                }
                if existing.listed_shares.is_none() && inst.listed_shares.is_some() {
                    existing.listed_shares = inst.listed_shares;
                }
                if existing.tradeable_shares.is_none() && inst.tradeable_shares.is_some() {
                    existing.tradeable_shares = inst.tradeable_shares;
                }
                if existing.delisting_or_maturity_date.is_none()
                    && inst.delisting_or_maturity_date.is_some()
                {
                    existing.delisting_or_maturity_date = inst.delisting_or_maturity_date;
                }
            }
        }
    }

    (merged.into_values().collect(), quarantine)
}

/// Builds a verified `Ticker -> ISIN` lookup map strictly from authoritative `RG` / `Main` identities
/// where a single unambiguous `ISIN` exists per ticker. Never guesses or invents ISINs.
pub fn build_unambiguous_isin_lookup(identities: &[InstrumentIdentity]) -> BTreeMap<String, Isin> {
    let mut candidates: BTreeMap<String, BTreeSet<Isin>> = BTreeMap::new();
    for inst in identities {
        if let Some(ref isin) = inst.isin {
            candidates
                .entry(inst.ticker.as_str().to_string())
                .or_default()
                .insert(isin.clone());
        }
    }
    candidates
        .into_iter()
        .filter_map(|(ticker, set)| {
            if set.len() == 1 {
                Some((ticker, set.into_iter().next().unwrap()))
            } else {
                None
            }
        })
        .collect()
}
