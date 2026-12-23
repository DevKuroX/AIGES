//! Layered instrument identity (ARCHITECTURE Bab 7.1, ADR-026).
//!
//! - [`CanonicalInstrument`]: what is traded (EUR/USD, BBCA shares, BTC), independent of venue.
//! - [`Listing`]: where and how it is quoted — one venue, one provider, the provider's own
//!   symbol, currencies, contract type, and validity period.
//! - [`Venue`] / [`Provider`]: exchange/broker identity and data-provider identity, kept separate.
//!
//! A symbol is never an identity: the same symbol at another provider, or at another time,
//! is not automatically the same listing. Provider-specific normalization (for example BEI
//! board codes) lives in the provider adapter, not here.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::{DomainError, DomainResult};

/// Market class of a canonical instrument (ARCHITECTURE Bab 7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketClass {
    Forex,
    Equity,
    Crypto,
    Metal,
    Index,
    Other,
}

impl MarketClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Forex => "forex",
            Self::Equity => "equity",
            Self::Crypto => "crypto",
            Self::Metal => "metal",
            Self::Index => "index",
            Self::Other => "other",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw {
            "forex" => Ok(Self::Forex),
            "equity" => Ok(Self::Equity),
            "crypto" => Ok(Self::Crypto),
            "metal" => Ok(Self::Metal),
            "index" => Ok(Self::Index),
            "other" => Ok(Self::Other),
            _ => Err(DomainError::InvalidIdentifier {
                kind: "market_class",
                value: raw.to_string(),
            }),
        }
    }
}

fn valid_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/')
}

/// Conversion used by `#[serde(try_from = "String")]`: JSON gets the same validation as `new()`.
macro_rules! deserialize_via_new {
    ($name:ident) => {
        impl TryFrom<String> for $name {
            type Error = DomainError;

            fn try_from(raw: String) -> DomainResult<Self> {
                Self::new(&raw)
            }
        }
    };
}

macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String")]
        pub struct $name(String);

        deserialize_via_new!($name);

        impl $name {
            /// Validates without changing case: ASCII alphanumerics and `- _ . : /`, 1..=128 chars.
            pub fn new(raw: &str) -> DomainResult<Self> {
                let s = raw.trim();
                if s.is_empty() || s.len() > 128 || !s.chars().all(valid_id_char) {
                    return Err(DomainError::InvalidIdentifier { kind: $kind, value: raw.to_string() });
                }
                Ok(Self(s.to_string()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

identifier!(
    /// Venue identity: exchange, broker, or crypto exchange (e.g. `IDX`, `EXNESS`).
    VenueId,
    "venue_id"
);
identifier!(
    /// Data-provider identity, separate from the venue (e.g. `bei`, `dukascopy`).
    ProviderId,
    "provider_id"
);
identifier!(
    /// Venue-independent instrument identity.
    CanonicalInstrumentId,
    "canonical_instrument_id"
);
identifier!(
    /// Identity of one listing: instrument × venue × provider × symbol × validity.
    ListingId,
    "listing_id"
);

/// Symbol exactly as the provider publishes it (e.g. `BBCA`, `EURUSDm`, `BTC/USDT`).
/// Case is preserved because some providers encode meaning in it; adapters normalize.
/// A symbol is display and lookup data, never an identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Symbol(String);

deserialize_via_new!(Symbol);

impl Symbol {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let s = raw.trim();
        if s.is_empty()
            || s.len() > 32
            || !s
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        {
            return Err(DomainError::InvalidSymbol(raw.to_string()));
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Venue sub-market or board a listing trades on (e.g. IDX `RG`, `NG`).
/// Codes are normalized by the provider adapter; the domain only validates them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct VenueSegment(String);

deserialize_via_new!(VenueSegment);

impl VenueSegment {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let s = raw.trim();
        if s.is_empty() || s.len() > 32 || !s.chars().all(valid_id_char) {
            return Err(DomainError::InvalidIdentifier {
                kind: "venue_segment",
                value: raw.to_string(),
            });
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VenueSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Price or settlement currency: ISO 4217 code or crypto asset code (e.g. `IDR`, `USD`, `USDT`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CurrencyCode(String);

deserialize_via_new!(CurrencyCode);

impl CurrencyCode {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let s = raw.trim().to_uppercase();
        if !(2..=10).contains(&s.len()) || !s.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(DomainError::InvalidIdentifier {
                kind: "currency",
                value: raw.to_string(),
            });
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// ISO 6166 International Securities Identification Number (12 alphanumeric characters).
/// An external identifier of a canonical instrument; never conflated with a symbol.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Isin(String);

deserialize_via_new!(Isin);

impl Isin {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let cleaned = raw.trim().to_uppercase();
        if cleaned.len() != 12
            || !cleaned.chars().take(2).all(|c| c.is_ascii_alphabetic())
            || !cleaned.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(DomainError::InvalidIsin(raw.to_string()));
        }
        Ok(Self(cleaned))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Isin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identifier assigned to an instrument by an outside authority.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum ExternalId {
    Isin(Isin),
    /// Crypto asset identity (e.g. a chain + contract address or a well-known asset code).
    CryptoAsset(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VenueKind {
    Exchange,
    Broker,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Venue {
    pub venue_id: VenueId,
    pub kind: VenueKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub provider_id: ProviderId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalInstrument {
    pub canonical_instrument_id: CanonicalInstrumentId,
    pub market_class: MarketClass,
    /// Underlying for derivatives/CFDs; `None` when the instrument is its own underlying.
    pub underlying: Option<CanonicalInstrumentId>,
    pub external_ids: Vec<ExternalId>,
}

impl CanonicalInstrument {
    pub fn isin(&self) -> Option<&Isin> {
        self.external_ids.iter().find_map(|e| match e {
            ExternalId::Isin(i) => Some(i),
            ExternalId::CryptoAsset(_) => None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractType {
    Spot,
    Cfd,
    Future,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub listing_id: ListingId,
    pub canonical_instrument_id: CanonicalInstrumentId,
    pub venue_id: VenueId,
    pub provider_id: ProviderId,
    pub symbol: Symbol,
    pub segment: Option<VenueSegment>,
    pub price_currency: CurrencyCode,
    pub settlement_currency: CurrencyCode,
    pub contract_type: ContractType,
    /// Validity period; `None` means unknown, not unbounded.
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

impl Listing {
    /// `false` when the date is outside a known validity bound. Unknown bounds do not reject.
    pub fn is_valid_on(&self, date: NaiveDate) -> bool {
        self.valid_from.is_none_or(|f| date >= f) && self.valid_to.is_none_or(|t| date <= t)
    }
}

/// Equity reference data published by some venues; optional and never fabricated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EquityReference {
    pub issuer_id: Option<i64>,
    pub ipo_price: Option<i64>,
    pub listed_shares: Option<i64>,
    pub tradeable_shares: Option<i64>,
}

/// One registry entry produced by an adapter: the instrument, its listing, and reference data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentRegistration {
    pub instrument: CanonicalInstrument,
    pub listing: Listing,
    pub name: Option<String>,
    pub equity: Option<EquityReference>,
    pub delisting_or_maturity_date: Option<String>,
    pub source_product: String,
}

impl InstrumentRegistration {
    pub fn isin(&self) -> Option<&Isin> {
        self.instrument.isin()
    }

    pub fn symbol(&self) -> &Symbol {
        &self.listing.symbol
    }

    pub fn segment(&self) -> Option<&VenueSegment> {
        self.listing.segment.as_ref()
    }

    /// Adds an ISIN only when none is recorded; never overwrites a verified one.
    pub fn fill_isin_if_missing(&mut self, isin: Option<Isin>) {
        if self.isin().is_none() {
            if let Some(i) = isin {
                self.instrument.external_ids.push(ExternalId::Isin(i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn symbol_preserves_case_and_rejects_invalid() {
        assert_eq!(Symbol::new(" BBCA ").unwrap().as_str(), "BBCA");
        assert_eq!(Symbol::new("EURUSDm").unwrap().as_str(), "EURUSDm");
        assert_eq!(Symbol::new("BTC/USDT").unwrap().as_str(), "BTC/USDT");
        assert_eq!(Symbol::new("INPC-W").unwrap().as_str(), "INPC-W");
        assert!(Symbol::new("").is_err());
        assert!(Symbol::new("BAD SYMBOL").is_err());
        assert!(Symbol::new(&"X".repeat(33)).is_err());
    }

    #[test]
    fn isin_validation_is_strict_and_distinct_from_symbol() {
        assert_eq!(Isin::new("id1000109507").unwrap().as_str(), "ID1000109507");
        assert!(Isin::new("BBCA").is_err());
        assert!(Isin::new("123456789012").is_err());
    }

    #[test]
    fn identifiers_validate_without_changing_case() {
        assert_eq!(
            ListingId::new("bei:IDX:BBCA:RG").unwrap().as_str(),
            "bei:IDX:BBCA:RG"
        );
        assert!(ListingId::new("").is_err());
        assert!(ListingId::new("has space").is_err());
        assert!(VenueId::new(&"a".repeat(129)).is_err());
        assert!(VenueSegment::new("RG").is_ok());
    }

    #[test]
    fn currency_accepts_iso_and_crypto_codes() {
        assert_eq!(CurrencyCode::new("idr").unwrap().as_str(), "IDR");
        assert_eq!(CurrencyCode::new("USDT").unwrap().as_str(), "USDT");
        assert!(CurrencyCode::new("U").is_err());
        assert!(CurrencyCode::new("US-D").is_err());
    }

    #[test]
    fn market_class_covers_all_classes_and_round_trips() {
        for c in [
            MarketClass::Forex,
            MarketClass::Equity,
            MarketClass::Crypto,
            MarketClass::Metal,
            MarketClass::Index,
            MarketClass::Other,
        ] {
            assert_eq!(MarketClass::parse(c.as_str()).unwrap(), c);
        }
        assert!(MarketClass::parse("idx_equity").is_err());
    }

    fn listing(symbol: &str, provider: &str) -> Listing {
        Listing {
            listing_id: ListingId::new(&format!("{provider}:VENUE:{symbol}")).unwrap(),
            canonical_instrument_id: CanonicalInstrumentId::new("EURUSD").unwrap(),
            venue_id: VenueId::new("VENUE").unwrap(),
            provider_id: ProviderId::new(provider).unwrap(),
            symbol: Symbol::new(symbol).unwrap(),
            segment: None,
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: Some(d("2024-01-01")),
            valid_to: Some(d("2024-12-31")),
        }
    }

    #[test]
    fn same_symbol_at_another_provider_is_another_listing() {
        let a = listing("EURUSD", "p1");
        let b = listing("EURUSD", "p2");
        assert_eq!(a.symbol, b.symbol);
        assert_eq!(a.canonical_instrument_id, b.canonical_instrument_id);
        assert_ne!(a.listing_id, b.listing_id);
    }

    #[test]
    fn listing_validity_respects_known_bounds_only() {
        let mut l = listing("EURUSD", "p1");
        assert!(l.is_valid_on(d("2024-06-01")));
        assert!(!l.is_valid_on(d("2023-12-31")));
        assert!(!l.is_valid_on(d("2025-01-01")));
        l.valid_from = None;
        l.valid_to = None;
        assert!(l.is_valid_on(d("1990-01-01")));
    }

    #[test]
    fn canonical_instrument_exposes_isin_from_external_ids() {
        let inst = CanonicalInstrument {
            canonical_instrument_id: CanonicalInstrumentId::new("IDX:BBCA").unwrap(),
            market_class: MarketClass::Equity,
            underlying: None,
            external_ids: vec![
                ExternalId::CryptoAsset("n/a".into()),
                ExternalId::Isin(Isin::new("ID1000109507").unwrap()),
            ],
        };
        assert_eq!(inst.isin().unwrap().as_str(), "ID1000109507");
    }

    /// AUD-P0-RESEARCH-19: stored or received JSON gets the same validation as `new()`.
    #[test]
    fn deserialization_applies_constructor_validation() {
        fn bad<T: serde::de::DeserializeOwned>(raw: &str) -> bool {
            serde_json::from_str::<T>(raw).is_err()
        }
        for raw in ["\"\"", "\"has space\""] {
            assert!(bad::<VenueId>(raw), "VenueId {raw}");
            assert!(bad::<ProviderId>(raw), "ProviderId {raw}");
            assert!(
                bad::<CanonicalInstrumentId>(raw),
                "CanonicalInstrumentId {raw}"
            );
            assert!(bad::<ListingId>(raw), "ListingId {raw}");
            assert!(bad::<Symbol>(raw), "Symbol {raw}");
            assert!(bad::<VenueSegment>(raw), "VenueSegment {raw}");
            assert!(bad::<CurrencyCode>(raw), "CurrencyCode {raw}");
            assert!(bad::<Isin>(raw), "Isin {raw}");
        }
        // The wire format is unchanged: a plain string that round-trips.
        let id = ListingId::new("bei:IDX:BBCA:RG").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"bei:IDX:BBCA:RG\"");
        assert_eq!(serde_json::from_str::<ListingId>(&json).unwrap(), id);
        let isin = Isin::new("ID1000109507").unwrap();
        let json = serde_json::to_string(&isin).unwrap();
        assert_eq!(json, "\"ID1000109507\"");
        assert_eq!(serde_json::from_str::<Isin>(&json).unwrap(), isin);
    }
}
