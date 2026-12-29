//! AIGES execution crate (`P21-01`, `P21-02` / `P2-E1`).
//!
//! Contains the [`ExecutionAdapter`] contract and the Exness adapter ([`exness`]).
//! It does not depend on `aiges-storage`, `aiges-research`, or `aiges-risk-event`.
//!
//! Opening a position requires an [`OrderAuthorizationProof`] from `aiges-domain`, consumed by
//! value so one authorization cannot be used twice (`FR-RISK-10`). Widening or removing a stop
//! loss via `amend` is NOT exposed on the production [`ExecutionAdapter`] trait (`P21-02`).
//!
//! The signed mutation transport is a private module (`pub(crate)`) of this crate. From another
//! crate, no symbol can send an Exness mutation except the [`ExecutionAdapter`] methods:
//!
//! ```compile_fail
//! use aiges_execution::mutation::ExnessMutationClient;
//! ```
//!
//! ```compile_fail
//! use aiges_execution::ExnessMutationClient;
//! ```
//!
//! ```compile_fail
//! let _ = aiges_execution::mutation::ExnessMutationClient::new;
//! ```
//!
//! `probe_cleanup` is gated behind `test-support` (`P21-01-A5`):
//!
//! Using one [`OrderAuthorizationProof`] for two orders does not compile:
//!
//! ```compile_fail
//! use aiges_execution::{ExecutionAdapter, OpenPositionRequest, OrderAuthorizationProof};
//! fn use_twice<A: ExecutionAdapter>(
//!     adapter: &A,
//!     first: OpenPositionRequest,
//!     second: OpenPositionRequest,
//!     proof: OrderAuthorizationProof,
//! ) {
//!     let _ = adapter.open_position(first, proof, "key-00001");
//!     let _ = adapter.open_position(second, proof, "key-00002");
//! }
//! ```
#![cfg_attr(
    not(feature = "test-support"),
    doc = r#"
```compile_fail
use aiges_execution::probe_cleanup::cleanup_opened_positions;
let _ = cleanup_opened_positions;
```
"#
)]

pub use aiges_domain::{AuthorizationOrigin, OrderAuthorizationProof, OrderDirection};
use rust_decimal::Decimal;
use thiserror::Error;

pub mod exness;
mod mutation;
#[cfg(any(test, feature = "test-support"))]
pub mod probe_cleanup;

pub use mutation::{MutationOutcome, MutationRequestError};

#[cfg(test)]
mod poc_tests;
#[cfg(test)]
mod test_support;

pub use exness::{
    AccountStateSnapshot, ExnessExecutionAdapter, InstrumentConstraints, OpenPositionRequest,
    OperationState, OperationStatus, OrderAmendment, OrderReason, OrderSnapshot, OrderState,
    OrderType, PositionSnapshot, PositionState, PriceChange, Side, TradingRequestType,
    TradingSnapshot,
};

/// Errors from the execution adapter. No secret, API key, signature, or full account number is
/// ever placed in these messages.
#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("invalid idempotency key: must be 5..=128 characters from A-Z a-z 0-9 . _ - ~")]
    InvalidIdempotencyKey,
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("invalid identifier '{field}': must be a decimal UInt64String")]
    InvalidIdentifier { field: &'static str },
    #[error("authorization mismatch on '{field}': {detail}")]
    AuthorizationMismatch { field: &'static str, detail: String },
    #[error(
        "REAL ACCOUNT REJECTED: execution adapter is restricted to demo accounts (is_demo=true)"
    )]
    RealAccountRejected,
    #[error("demo flag missing or unreadable in account response")]
    DemoFlagUnreadable,
    #[error("demo account verification failed before opening position: {0}")]
    DemoCheckFailed(&'static str),
    #[error("signed mutation request error: {0}")]
    MutationRequest(#[from] MutationRequestError),
    #[error("read request failed: {0}")]
    ReadRequest(String),
    #[error("invalid API response: {0}")]
    InvalidResponse(String),
}

/// Verifies every binding between an [`OpenPositionRequest`] and its [`OrderAuthorizationProof`]
/// before any network call (`FR-RISK-10`, `P21-02`).
pub fn verify_open_request_against_proof(
    internal_account_id: &str,
    request: &OpenPositionRequest,
    proof: &OrderAuthorizationProof,
) -> Result<(), ExecutionError> {
    if proof.origin() != AuthorizationOrigin::Manual {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "origin",
            detail: format!("origin '{}' is not MANUAL", proof.origin().as_str()),
        });
    }
    if proof.account_id() != internal_account_id {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "account_id",
            detail: format!(
                "proof account '{}' does not match adapter internal account '{}'",
                proof.account_id(),
                internal_account_id
            ),
        });
    }
    if proof.symbol() != request.instrument() {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "symbol",
            detail: format!(
                "proof symbol '{}' does not match request instrument '{}'",
                proof.symbol(),
                request.instrument()
            ),
        });
    }
    let expected_side = match proof.direction() {
        OrderDirection::Long => Side::Buy,
        OrderDirection::Short => Side::Sell,
    };
    if request.side() != expected_side {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "direction",
            detail: format!(
                "proof direction '{}' does not match request side {:?}",
                proof.direction().as_str(),
                request.side()
            ),
        });
    }
    if request.volume() <= Decimal::ZERO
        || request.volume() > proof.max_volume()
        || request.volume() != proof.requested_volume()
    {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "volume",
            detail: format!(
                "request volume {} does not match authorized volume {} (max {})",
                request.volume(),
                proof.requested_volume(),
                proof.max_volume()
            ),
        });
    }
    if request.stop_loss_price() != proof.stop_loss() {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "stop_loss",
            detail: format!(
                "request stop_loss {} does not match authorized stop_loss {}",
                request.stop_loss_price(),
                proof.stop_loss()
            ),
        });
    }
    let price_ok = match request.side() {
        Side::Buy => request.reference_price() <= proof.worst_price(),
        Side::Sell => request.reference_price() >= proof.worst_price(),
    };
    if !price_ok {
        return Err(ExecutionError::AuthorizationMismatch {
            field: "worst_price",
            detail: format!(
                "request reference_price {} violates authorized worst_price {} for {:?}",
                request.reference_price(),
                proof.worst_price(),
                request.side()
            ),
        });
    }
    Ok(())
}

/// Contract for execution adapters (`ARCHITECTURE` 12.1, `FR-BOT-17`).
///
/// Opening a position requires an [`OrderAuthorizationProof`] consumed by value; closing a
/// position and tightening a stop loss do not (`FR-BOT-29` c). Widening or removing a stop loss
/// is intentionally absent from this production trait (`P21-02`).
pub trait ExecutionAdapter {
    /// Internal AIGES account identifier bound to this adapter instance (never raw broker ID).
    fn internal_account_id(&self) -> &str;

    /// Opens a market position with a mandatory stop loss in the same request.
    ///
    /// The caller supplies the idempotency key; the adapter never generates one.
    fn open_position(
        &self,
        request: OpenPositionRequest,
        authorization: OrderAuthorizationProof,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError>;

    /// Tightens a stop loss without requiring [`OrderAuthorizationProof`] (`FR-BOT-29` c).
    /// Rejects a value that is not strictly tighter than `current_stop_loss` before network.
    fn tighten_stop_loss(
        &self,
        order_id: &str,
        new_stop_loss: Decimal,
        side: Side,
        current_stop_loss: Decimal,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError>;

    /// Closes a position fully (`volume = None`) or partially (`volume = Some`). No token needed.
    fn close_position(
        &self,
        position_id: &str,
        volume: Option<Decimal>,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError>;

    /// Reads the current trading snapshot (orders, positions, account state).
    fn snapshot(&self) -> Result<TradingSnapshot, ExecutionError>;

    /// Reads the status of an asynchronous operation by `operation_id`.
    fn operation_status(&self, operation_id: &str) -> Result<OperationStatus, ExecutionError>;
}
