//! BEI/IDX adapter identity rules (T0-03).
//!
//! All IDX-specific identity knowledge lives here, not in `aiges-domain`:
//! symbol normalization, board-code normalization, and how BEI records map to
//! [`CanonicalInstrument`] and [`Listing`].
//!
//! Known limitation: BEI files carry no stable instrument key other than the ticker
//! (ISIN is optional). The adapter therefore derives ids from the ticker. A ticker
//! change produces a new canonical instrument and listing; no continuity is assumed.
//! This is conservative (no false merge) and stays until a registry with verified
//! rename history exists.

use aiges_domain::{
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, DomainError,
    DomainResult, ExternalId, Isin, Listing, ListingId, MarketClass, ProviderId, Symbol, VenueId,
    VenueSegment,
};

pub const BEI_PROVIDER_ID: &str = "bei";
pub const IDX_VENUE_ID: &str = "IDX";
pub const IDX_CURRENCY: &str = "IDR";

/// Regular market (ITCH `RG`).
pub const SEG_REGULAR: &str = "RG";
/// Negotiated market (ITCH `NG`).
pub const SEG_NEGOTIATED: &str = "NG";
/// Cash market (ITCH `TN`).
pub const SEG_CASH: &str = "TN";
/// Main Board EoD quotation (`MB` / Board 1).
pub const SEG_MAIN_BOARD: &str = "MB";
/// Development Board EoD quotation (`DB` / Board 2).
pub const SEG_DEVELOPMENT_BOARD: &str = "DB";
/// Consolidated Stock Quotation across boards (`SQ`).
pub const SEG_ALL_BOARDS: &str = "SQ";

pub fn venue_id() -> VenueId {
    VenueId::new(IDX_VENUE_ID).expect("constant venue id is valid")
}

pub fn provider_id() -> ProviderId {
    ProviderId::new(BEI_PROVIDER_ID).expect("constant provider id is valid")
}

/// BEI tickers are case-insensitive; the adapter normalizes to upper case.
pub fn bei_symbol(raw: &str) -> DomainResult<Symbol> {
    Symbol::new(&raw.trim().to_uppercase())
}

/// Normalizes BEI/ITCH/EoD board codes. Unknown codes are kept verbatim (upper case);
/// codes that are not valid segment identifiers are rejected, never silently replaced.
pub fn bei_segment(raw: &str) -> DomainResult<VenueSegment> {
    let code = raw.trim().to_uppercase();
    let normalized = match code.as_str() {
        "RG" => SEG_REGULAR,
        "NG" => SEG_NEGOTIATED,
        "TN" => SEG_CASH,
        "MB" | "1" | "MAIN" => SEG_MAIN_BOARD,
        "DB" | "2" | "DEV" => SEG_DEVELOPMENT_BOARD,
        "SQ" | "ALL" => SEG_ALL_BOARDS,
        other => other,
    };
    VenueSegment::new(normalized)
}

/// Segment from a constant code above; panics only on a programming error.
pub fn segment(code: &'static str) -> VenueSegment {
    VenueSegment::new(code).expect("constant segment code is valid")
}

pub fn equity_canonical_id(symbol: &Symbol) -> DomainResult<CanonicalInstrumentId> {
    CanonicalInstrumentId::new(&format!("{IDX_VENUE_ID}:{}", symbol.as_str()))
}

pub fn equity_listing_id(symbol: &Symbol, segment: &VenueSegment) -> DomainResult<ListingId> {
    ListingId::new(&format!(
        "{BEI_PROVIDER_ID}:{IDX_VENUE_ID}:{}:{}",
        symbol.as_str(),
        segment.as_str()
    ))
}

/// Index names may contain characters that are not valid in ids (e.g. spaces).
/// They are mapped to `_`; the original name stays on the record (`IndexBar::index_name`).
pub fn index_listing_id(index_name: &str) -> DomainResult<ListingId> {
    let key: String = index_name
        .trim()
        .to_uppercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if key.is_empty() {
        return Err(DomainError::InvalidIdentifier {
            kind: "index_name",
            value: index_name.to_string(),
        });
    }
    ListingId::new(&format!("{BEI_PROVIDER_ID}:{IDX_VENUE_ID}:INDEX:{key}"))
}

pub fn equity_instrument(
    symbol: &Symbol,
    isin: Option<&Isin>,
) -> DomainResult<CanonicalInstrument> {
    Ok(CanonicalInstrument {
        canonical_instrument_id: equity_canonical_id(symbol)?,
        market_class: MarketClass::Equity,
        underlying: None,
        external_ids: isin
            .map(|i| vec![ExternalId::Isin(i.clone())])
            .unwrap_or_default(),
    })
}

pub fn equity_listing(symbol: &Symbol, segment: &VenueSegment) -> DomainResult<Listing> {
    equity_listing_in(symbol, segment, IDX_CURRENCY)
}

/// Same as [`equity_listing`] with the currency the source states (e.g. ITCH `currency`).
pub fn equity_listing_in(
    symbol: &Symbol,
    segment: &VenueSegment,
    currency: &str,
) -> DomainResult<Listing> {
    let idr = CurrencyCode::new(currency)?;
    Ok(Listing {
        listing_id: equity_listing_id(symbol, segment)?,
        canonical_instrument_id: equity_canonical_id(symbol)?,
        venue_id: venue_id(),
        provider_id: provider_id(),
        symbol: symbol.clone(),
        segment: Some(segment.clone()),
        price_currency: idr.clone(),
        settlement_currency: idr,
        // Cash equity traded outright on the exchange.
        contract_type: ContractType::Spot,
        valid_from: None,
        valid_to: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_codes_normalize_like_the_legacy_board_enum() {
        for (raw, want) in [
            ("RG", "RG"),
            ("ng", "NG"),
            ("TN", "TN"),
            ("1", "MB"),
            ("MAIN", "MB"),
            ("MB", "MB"),
            ("2", "DB"),
            ("dev", "DB"),
            ("SQ", "SQ"),
            ("ALL", "SQ"),
            ("XY", "XY"),
        ] {
            assert_eq!(bei_segment(raw).unwrap().as_str(), want, "raw={raw}");
        }
        assert!(bei_segment("").is_err());
        assert!(bei_segment("A B").is_err());
    }

    #[test]
    fn symbol_is_uppercased_for_bei_only() {
        assert_eq!(bei_symbol(" bbca ").unwrap().as_str(), "BBCA");
        assert!(bei_symbol("BAD TICKER").is_err());
    }

    #[test]
    fn listing_ids_separate_boards_and_share_canonical_instrument() {
        let s = bei_symbol("BBCA").unwrap();
        let rg = equity_listing(&s, &segment(SEG_REGULAR)).unwrap();
        let ng = equity_listing(&s, &segment(SEG_NEGOTIATED)).unwrap();
        assert_eq!(rg.listing_id.as_str(), "bei:IDX:BBCA:RG");
        assert_ne!(rg.listing_id, ng.listing_id);
        assert_eq!(rg.canonical_instrument_id, ng.canonical_instrument_id);
        assert_eq!(rg.price_currency.as_str(), "IDR");
    }

    #[test]
    fn isin_becomes_external_id_of_the_instrument() {
        let s = bei_symbol("BBCA").unwrap();
        let isin = Isin::new("ID1000109507").unwrap();
        assert_eq!(
            equity_instrument(&s, Some(&isin)).unwrap().isin(),
            Some(&isin)
        );
        assert!(equity_instrument(&s, None).unwrap().external_ids.is_empty());
    }

    #[test]
    fn index_listing_id_sanitizes_names() {
        assert_eq!(
            index_listing_id("Composite Index").unwrap().as_str(),
            "bei:IDX:INDEX:COMPOSITE_INDEX"
        );
        assert!(index_listing_id("  ").is_err());
    }
}
