//! AIGES execution crate (`P21-01` / `P2-E1`).
//!
//! Contains the [`ExecutionAdapter`] contract and the Exness adapter ([`exness`]).
//! It does not depend on `aiges-storage`, `aiges-research`, or `aiges-risk-event`.
//!
//! Opening a position requires an [`OrderAuthorization`] value that production builds cannot
//! construct; P15-01 supplies the real Risk Engine token builder. The value is consumed by value
//! so one authorization cannot be used twice (`FR-RISK-10`).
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

use rust_decimal::Decimal;
use thiserror::Error;

pub mod exness;
mod mutation;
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

/// Unforgeable proof token that an opening order was authorized by Risk Engine (`FR-RISK-10`).
///
/// All fields are private so code outside this crate cannot fabricate one:
///
/// ```compile_fail
/// use aiges_execution::OrderAuthorization;
/// let _ = OrderAuthorization { _private: () };
/// ```
///
/// The test-only constructor is absent from default/production builds:
///
#[cfg_attr(
    not(feature = "test-support"),
    doc = r#"```compile_fail
use aiges_execution::OrderAuthorization;
let _ = OrderAuthorization::new_for_test;
```"#
)]
///
/// The token is consumed by value and is neither `Clone` nor `Copy`; using one token for two
/// orders does not compile:
///
/// ```compile_fail
/// use aiges_execution::{ExecutionAdapter, OpenPositionRequest, OrderAuthorization};
/// fn use_twice<A: ExecutionAdapter>(
///     adapter: &A,
///     first: OpenPositionRequest,
///     second: OpenPositionRequest,
///     token: OrderAuthorization,
/// ) {
///     let _ = adapter.open_position(first, token, "key-00001");
///     let _ = adapter.open_position(second, token, "key-00002");
/// }
/// ```
#[derive(Debug)]
pub struct OrderAuthorization {
    _private: (),
}

impl OrderAuthorization {
    /// Test-only constructor. Compiled ONLY under `cfg(test)` or the non-default `test-support`
    /// feature (enabled solely in `[dev-dependencies]`). P15-01 will provide the production
    /// builder that consumes a real single-use Risk Engine token.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_for_test() -> Self {
        Self { _private: () }
    }
}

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

/// Contract for execution adapters (`ARCHITECTURE` 12.1, `FR-BOT-17`; only the methods used by
/// `P21-01`).
///
/// Opening a position requires an [`OrderAuthorization`] token; closing a position and
/// tightening a stop loss do not (`FR-BOT-29` butir c). Widening or removing a stop loss goes
/// through [`ExecutionAdapter::amend`], which also requires the token.
pub trait ExecutionAdapter {
    /// Opens a market position with a mandatory stop loss in the same request.
    ///
    /// The caller supplies the idempotency key; the adapter never generates one.
    ///
    /// ```compile_fail
    /// use aiges_execution::{ExecutionAdapter, OrderAuthorization};
    /// let forged = OrderAuthorization { _private: () };
    /// # fn cannot_call<A: ExecutionAdapter>(a: &A) { let _ = forged; }
    /// ```
    fn open_position(
        &self,
        request: OpenPositionRequest,
        authorization: OrderAuthorization,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError>;

    /// Modifies SL/TP (including removing either with `null`) on an active order.
    /// Requires [`OrderAuthorization`] because it can widen or remove a stop loss.
    fn amend(
        &self,
        order_id: &str,
        amendment: OrderAmendment,
        authorization: OrderAuthorization,
        idempotency_key: &str,
    ) -> Result<MutationOutcome, ExecutionError>;

    /// Tightens a stop loss without requiring [`OrderAuthorization`] (`FR-BOT-29` c).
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
