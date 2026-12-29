//! PoC (`P21-01` Bab 7): a mutation call sends at most one request on every failure path.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aiges_data::providers::exness::MutationOutcome;

use crate::test_support::{test_mutation_client, MockAction, MockServer, TEST_API_KEY};

const PATH: &str = "/v1/trading/accounts/123456/positions";
const BODY: &[u8] =
    br#"{"instrument":"EURUSD","side":"buy","volume":"0.01","stop_loss_price":"1.07500"}"#;
const KEY: &str = "poc-key-0001";

fn accepted_body(key: &str) -> String {
    format!(r#"{{"status":"accepted","operation_id":"789","client_request_id":"{key}"}}"#)
}

#[test]
fn poc_disconnect_after_full_body_is_unknown_and_sent_once() {
    let server = MockServer::start(|_req, _base| MockAction::drop_after_body());
    let client = test_mutation_client(&server, Duration::from_secs(2));
    let outcome = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, KEY)
        .expect("valid request");
    assert!(
        matches!(outcome, MutationOutcome::Unknown { .. }),
        "disconnect must be Unknown, got {outcome:?}"
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1, "server must receive exactly one request");
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].target, PATH);
    assert_eq!(requests[0].body, BODY, "server must receive the full body");
}

#[test]
fn poc_503_is_unknown_and_sent_once_even_if_retry_would_succeed() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_bg = Arc::clone(&calls);
    let server = MockServer::start(move |_req, _base| {
        let n = calls_bg.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            MockAction::json(
                503,
                r#"{"code":2,"error_message":"SYSTEM_TEMPORARY_UNAVAILABLE"}"#,
            )
        } else {
            MockAction::json(202, accepted_body(KEY))
        }
    });
    let client = test_mutation_client(&server, Duration::from_secs(2));
    let outcome = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, KEY)
        .expect("valid request");
    assert!(
        matches!(outcome, MutationOutcome::Unknown { .. }),
        "503 must be Unknown, got {outcome:?}"
    );
    assert_eq!(
        server.mutation_count(),
        1,
        "503 must not be retried (server saw {} requests)",
        server.mutation_count()
    );
}

#[test]
fn poc_429_without_clear_error_body_is_unknown_and_sent_once() {
    let server = MockServer::start(|_req, _base| MockAction::empty(429));
    let client = test_mutation_client(&server, Duration::from_secs(2));
    let outcome = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, KEY)
        .expect("valid request");
    assert!(
        matches!(outcome, MutationOutcome::Unknown { .. }),
        "429 without a clear error body must be Unknown, got {outcome:?}"
    );
    assert_eq!(server.mutation_count(), 1, "429 must not be retried");
}

#[test]
fn poc_slow_response_past_timeout_is_unknown_and_sent_once() {
    let server = MockServer::start(|_req, _base| {
        MockAction::delayed_json(202, accepted_body(KEY), Duration::from_millis(400))
    });
    let client = test_mutation_client(&server, Duration::from_millis(80));
    let outcome = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, KEY)
        .expect("valid request");
    match outcome {
        MutationOutcome::Unknown { reason } => assert_eq!(reason, "timeout"),
        other => panic!("timeout must be Unknown, got {other:?}"),
    }
    assert_eq!(server.mutation_count(), 1, "timeout must not be retried");
}

#[test]
fn poc_clear_429_is_rejected_and_sent_once() {
    let server = MockServer::start(|_req, _base| {
        MockAction::json(429, r#"{"code":3015,"error_message":"REQUEST_RATE_LIMIT"}"#)
    });
    let client = test_mutation_client(&server, Duration::from_secs(2));
    let outcome = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, KEY)
        .expect("valid request");
    assert_eq!(
        outcome,
        MutationOutcome::Rejected {
            code: 3015,
            message: "REQUEST_RATE_LIMIT".to_string()
        }
    );
    assert_eq!(server.mutation_count(), 1, "clear 429 must not be retried");
}

#[test]
fn poc_successful_calls_use_one_request_each_and_no_reused_connection() {
    let server = MockServer::start(|req, _base| {
        let key = req.header("exn-idempotency-key").unwrap_or_default();
        assert_eq!(req.header("exn-api-key"), Some(TEST_API_KEY));
        MockAction::json(202, accepted_body(key))
    });
    let client = test_mutation_client(&server, Duration::from_secs(2));
    let first = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, "poc-key-0001")
        .expect("valid request");
    let second = client
        .send_signed_mutation_once(&server.base_url, "POST", PATH, BODY, "poc-key-0002")
        .expect("valid request");
    assert!(matches!(first, MutationOutcome::Accepted { .. }));
    assert!(matches!(second, MutationOutcome::Accepted { .. }));
    let requests = server.mutation_requests();
    assert_eq!(requests.len(), 2, "one request per call");
    assert_ne!(
        requests[0].connection_id, requests[1].connection_id,
        "idle connection pooling must be disabled so hyper cannot resend on a reused connection"
    );
}
