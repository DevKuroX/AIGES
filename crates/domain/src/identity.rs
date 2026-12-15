use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::{DomainError, DomainResult};

/// Supported asset classes per PRD v0.5 (Crypto explicitly excluded from P0 scope).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    IdxEquity,
    IdxIndex,
    Forex,
}

impl AssetClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IdxEquity => "idx_equity",
            Self::IdxIndex => "idx_index",
            Self::Forex => "forex",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Exchange {
    Idx,
}

impl Exchange {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idx => "IDX",
        }
    }
}

/// IDX trading board or quotation segment.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Board {
    /// Regular market (ITCH `RG`)
    Rg,
    /// Negotiated market (ITCH `NG`)
    Ng,
    /// Cash market (ITCH `TN`)
    Tn,
    /// Main Board EoD quotation (`MB` / Board 1)
    MainBoard,
    /// Development Board EoD quotation (`DB` / Board 2)
    DevelopmentBoard,
    /// Consolidated Stock Quotation (`SQ`)
    AllBoards,
    /// Unknown or other IDX board code preserved verbatim
    Other(String),
}

impl Board {
    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_uppercase().as_str() {
            "RG" => Self::Rg,
            "NG" => Self::Ng,
            "TN" => Self::Tn,
            "MB" | "1" | "MAIN" => Self::MainBoard,
            "DB" | "2" | "DEV" => Self::DevelopmentBoard,
            "SQ" | "ALL" => Self::AllBoards,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Rg => "RG",
            Self::Ng => "NG",
            Self::Tn => "TN",
            Self::MainBoard => "MB",
            Self::DevelopmentBoard => "DB",
            Self::AllBoards => "SQ",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Exchange ticker code (e.g., `BBCA`, `INPC-W`). Strictly distinct from permanent `Isin`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Ticker(String);

impl Ticker {
    pub fn new(raw: &str) -> DomainResult<Self> {
        let cleaned = raw.trim().to_uppercase();
        if cleaned.is_empty()
            || cleaned.len() > 20
            || !cleaned
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            return Err(DomainError::InvalidTicker(raw.to_string()));
        }
        Ok(Self(cleaned))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Ticker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// ISO 6166 International Securities Identification Number (12 alphanumeric characters, e.g., `ID1000109507`).
/// Never conflated with mutable exchange ticker codes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Isin(String);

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

/// Canonical instrument identity record separating mutable `ticker` from permanent `isin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentIdentity {
    pub exchange: Exchange,
    pub asset_class: AssetClass,
    pub ticker: Ticker,
    /// Permanent ISIN — only populated when verified by an authoritative source (e.g., ITCH Type R).
    /// Must remain `None` for EoD TXT / E0X3 XML where ISIN is absent; never fabricated.
    pub isin: Option<Isin>,
    pub issuer_id: Option<i64>,
    pub name: Option<String>,
    pub board: Board,
    pub currency: String,
    pub ipo_price: Option<i64>,
    pub listed_shares: Option<i64>,
    pub tradeable_shares: Option<i64>,
    pub delisting_or_maturity_date: Option<String>,
    pub source_product: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticker_and_isin_validation_are_strict_and_distinct() {
        assert_eq!(Ticker::new(" bbca ").unwrap().as_str(), "BBCA");
        assert_eq!(Ticker::new("inpc-w").unwrap().as_str(), "INPC-W");
        assert!(Ticker::new("").is_err());
        assert!(Ticker::new("BAD TICKER").is_err());

        assert_eq!(Isin::new("id1000109507").unwrap().as_str(), "ID1000109507");
        assert!(Isin::new("BBCA").is_err());
        assert!(Isin::new("123456789012").is_err());
    }

    #[test]
    fn board_codes_normalize_cleanly() {
        assert_eq!(Board::from_code("RG"), Board::Rg);
        assert_eq!(Board::from_code("1"), Board::MainBoard);
        assert_eq!(Board::from_code("2"), Board::DevelopmentBoard);
        assert_eq!(Board::from_code("MB"), Board::MainBoard);
        assert_eq!(Board::from_code("DB"), Board::DevelopmentBoard);
    }
}
