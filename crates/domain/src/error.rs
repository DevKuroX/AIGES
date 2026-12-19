use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("invalid symbol: {0}")]
    InvalidSymbol(String),

    #[error("invalid {kind}: {value}")]
    InvalidIdentifier { kind: &'static str, value: String },

    #[error("invalid ISIN format (expected 12 alphanumeric chars): {0}")]
    InvalidIsin(String),

    #[error("identity conflict for symbol {symbol}: existing ISIN {existing_isin} != incoming ISIN {incoming_isin}")]
    IdentityConflict {
        symbol: String,
        existing_isin: String,
        incoming_isin: String,
    },

    #[error("parse error in {source_name}: {message}")]
    ParseError {
        source_name: String,
        message: String,
    },

    #[error("validation failure: {0}")]
    ValidationError(String),

    #[error("idempotency conflict for key '{idempotency_key}': existing payload hash {existing_payload_hash} != incoming {incoming_payload_hash}")]
    IdempotencyConflict {
        idempotency_key: String,
        existing_payload_hash: String,
        incoming_payload_hash: String,
    },

    #[error("storage error: {0}")]
    StorageError(String),

    #[error("io error: {0}")]
    IoError(String),
}

pub type DomainResult<T> = Result<T, DomainError>;
