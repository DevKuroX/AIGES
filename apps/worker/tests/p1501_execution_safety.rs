use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH};

use aiges_domain::{
    AuthorizationOrigin, ConsumeAuthorizationTokenRequest, FixedClock,
    IssueAuthorizationTokenRequest, OrderDirection,
};
use aiges_storage::SqliteMarketStore;
use chrono::{DateTime, Duration, Utc};
use rust_decimal_macros::dec;
use tempfile::TempDir;

const HASH_REQ: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const HASH_VERDICT: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const HASH_WARNINGS: &str = "3333333333333333333333333333333333333333333333333333333333333333";

fn base_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-29T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn make_issue_req(
    token_id: &str,
    account_id: &str,
    ttl_seconds: i64,
) -> IssueAuthorizationTokenRequest {
    IssueAuthorizationTokenRequest {
        token_id: token_id.to_string(),
        request_hash_sha256: HASH_REQ.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        max_volume: dec!(0.50),
        worst_price: dec!(1.1050),
        stop_loss: dec!(1.0950),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_VERDICT.to_string(),
        warnings_hash_sha256: HASH_WARNINGS.to_string(),
        actor: "owner-manual".to_string(),
        ttl_seconds,
    }
}

fn make_consume_req(
    token_id: &str,
    consumption_id: &str,
    account_id: &str,
    actor: &str,
) -> ConsumeAuthorizationTokenRequest {
    ConsumeAuthorizationTokenRequest {
        token_id: token_id.to_string(),
        consumption_id: consumption_id.to_string(),
        request_hash_sha256: HASH_REQ.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.50),
        requested_price: dec!(1.1045),
        requested_stop_loss: dec!(1.0950),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_VERDICT.to_string(),
        warnings_hash_sha256: HASH_WARNINGS.to_string(),
        actor: actor.to_string(),
    }
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

/// Child process entrypoint for the 8-process concurrency PoC and the A3 SIGKILL test.
/// Guarded by `AIGES_P1501_CHILD_MODE` so normal test runs return immediately.
#[test]
fn poc_worker_child() {
    let mode = std::env::var("AIGES_P1501_CHILD_MODE").ok();
    if mode.as_deref() == Some("submit_and_hang") {
        let db_path = PathBuf::from(std::env::var("AIGES_P1501_DB").unwrap());
        let order_id = std::env::var("AIGES_P1501_ORDER_ID").unwrap();
        let token_id = std::env::var("AIGES_P1501_TOKEN_ID").unwrap();
        let account_id = std::env::var("AIGES_P1501_ACCOUNT_ID").unwrap();
        let clock = FixedClock::new(base_time());
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        store
            .seed_ready_entry_safety_for_test(&account_id, &clock)
            .unwrap();
        store
            .issue_authorization_token(&make_issue_req(&token_id, &account_id, 60), &clock)
            .unwrap();
        store
            .create_order_request(&make_order_req(&order_id, &account_id), &clock)
            .unwrap();
        store
            .consume_authorization_token_and_authorize_order(
                &make_consume_req(&token_id, &format!("cons-{token_id}"), &account_id, "owner"),
                &order_id,
                "authorize",
                "child authorize before submit",
                &clock,
            )
            .unwrap();
        store
            .record_order_event(
                &order_id,
                aiges_domain::OrderLifecycleState::Submitted,
                aiges_domain::OrderEventKind::Transition,
                None,
                "sent_to_broker",
                "request sent; awaiting answer",
                "engine",
                &clock,
            )
            .unwrap();
        println!("SUBMITTED_COMMITTED:{order_id}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        thread::sleep(StdDuration::from_secs(30));
        return;
    }
    if mode.as_deref() != Some("consume") {
        return;
    }

    let db_path = PathBuf::from(std::env::var("AIGES_P1501_DB").unwrap());
    let token_id = std::env::var("AIGES_P1501_TOKEN_ID").unwrap();
    let account_id = std::env::var("AIGES_P1501_ACCOUNT_ID").unwrap();
    let actor = std::env::var("AIGES_P1501_ACTOR").unwrap();
    let consumption_id = std::env::var("AIGES_P1501_CONSUMPTION_ID").unwrap();
    let start_at_ms: u128 = std::env::var("AIGES_P1501_START_AT_MS")
        .unwrap()
        .parse()
        .unwrap();

    while now_unix_ms() < start_at_ms {
        thread::sleep(StdDuration::from_millis(1));
    }

    let clock = FixedClock::new(base_time() + Duration::seconds(5));
    let req = make_consume_req(&token_id, &consumption_id, &account_id, &actor);

    // Retry briefly only on transient SQLite lock contention inside child open/tx.
    let deadline = Instant::now() + StdDuration::from_secs(10);
    loop {
        match SqliteMarketStore::open(&db_path) {
            Ok(mut store) => match store.consume_authorization_token(&req, &clock) {
                Ok(proof) => {
                    println!(
                        "CONSUMED:{}:{}:{}",
                        proof.token_id(),
                        actor,
                        proof.consumption_id()
                    );
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                    return;
                }
                Err(e) => {
                    let msg = e.to_string();
                    if (msg.contains("database is locked") || msg.contains("SQLITE_BUSY"))
                        && Instant::now() < deadline
                    {
                        thread::sleep(StdDuration::from_millis(5));
                        continue;
                    }
                    println!("REJECTED:{token_id}:{actor}:{msg}");
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                    return;
                }
            },
            Err(e) => {
                let msg = e.to_string();
                if (msg.contains("database is locked") || msg.contains("SQLITE_BUSY"))
                    && Instant::now() < deadline
                {
                    thread::sleep(StdDuration::from_millis(5));
                    continue;
                }
                println!("OPEN_ERR:{token_id}:{actor}:{msg}");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                return;
            }
        }
    }
}

fn parse_consumed_lines(stdout: &str) -> Vec<(String, String, String)> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("CONSUMED:")?;
            let mut parts = rest.splitn(3, ':');
            Some((
                parts.next()?.to_string(),
                parts.next()?.to_string(),
                parts.next()?.to_string(),
            ))
        })
        .collect()
}

fn spawn_poc_children(
    db_path: &Path,
    token_id: &str,
    account_id: &str,
    round_label: &str,
    count: usize,
    start_at_ms: u128,
) -> Vec<(String, String, std::process::Child)> {
    let exe = std::env::current_exe().unwrap();
    let mut children = Vec::with_capacity(count);
    for idx in 0..count {
        let actor = format!("proc-{round_label}-{idx}");
        let consumption_id = format!("cons-{round_label}-{idx}");
        let child = Command::new(&exe)
            .args(["--exact", "poc_worker_child", "--nocapture"])
            .env("AIGES_P1501_CHILD_MODE", "consume")
            .env("AIGES_P1501_DB", db_path)
            .env("AIGES_P1501_TOKEN_ID", token_id)
            .env("AIGES_P1501_ACCOUNT_ID", account_id)
            .env("AIGES_P1501_ACTOR", &actor)
            .env("AIGES_P1501_CONSUMPTION_ID", &consumption_id)
            .env("AIGES_P1501_START_AT_MS", start_at_ms.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn poc_worker_child");
        children.push((actor, consumption_id, child));
    }
    children
}

#[test]
fn poc_concurrent_8_processes_50_rounds_and_random_sigkill() {
    let started = Instant::now();
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("poc.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let issue_clock = FixedClock::new(base_time());
    let account_id = "acc-poc-01";
    store
        .seed_ready_entry_safety_for_test(account_id, &issue_clock)
        .unwrap();

    let mut total_normal_consumed = 0usize;
    let mut total_sigkill_zero = 0usize;
    let mut total_sigkill_one = 0usize;
    let mut total_kills_sent = 0usize;

    // 50 normal rounds: 8 real OS processes race on 1 token per round.
    for round in 0..50usize {
        let token_id = format!("tok-poc-norm-{round:03}");
        store
            .issue_authorization_token(&make_issue_req(&token_id, account_id, 60), &issue_clock)
            .unwrap();

        let start_at_ms = now_unix_ms() + 80;
        let children = spawn_poc_children(
            &db_path,
            &token_id,
            account_id,
            &format!("n{round:03}"),
            8,
            start_at_ms,
        );

        let mut reported = Vec::new();
        for (_actor, _cons_id, child) in children {
            let out = child.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "child exited non-zero in normal round {round}: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            let stdout = String::from_utf8_lossy(&out.stdout);
            reported.extend(parse_consumed_lines(&stdout));
        }

        let db_count = store.count_token_consumptions(&token_id).unwrap();
        assert_eq!(
            db_count, 1,
            "normal round {round} must commit exactly 1 consumption"
        );
        assert_eq!(
            reported.len(),
            1,
            "normal round {round} must have exactly 1 winning process, got {reported:?}"
        );
        let row = store.get_token_consumption(&token_id).unwrap().unwrap();
        let (rep_tok, rep_actor, rep_cons) = &reported[0];
        assert_eq!(rep_tok, &row.token_id);
        assert_eq!(rep_actor, &row.actor);
        assert_eq!(rep_cons, &row.consumption_id);
        total_normal_consumed += 1;
    }

    // 50 SIGKILL rounds: 8 real OS processes race on 1 token per round while random children are killed.
    let mut rng_state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        rng_state ^= rng_state << 13;
        rng_state ^= rng_state >> 7;
        rng_state ^= rng_state << 17;
        rng_state
    };

    for round in 0..50usize {
        let token_id = format!("tok-poc-kill-{round:03}");
        store
            .issue_authorization_token(&make_issue_req(&token_id, account_id, 60), &issue_clock)
            .unwrap();

        let start_at_ms = now_unix_ms() + 80;
        let mut children = spawn_poc_children(
            &db_path,
            &token_id,
            account_id,
            &format!("k{round:03}"),
            8,
            start_at_ms,
        );

        // Wait until near the race window, then kill 2..=6 pseudo-randomly chosen children.
        let delay_ms = 60 + (next_u64() % 45);
        thread::sleep(StdDuration::from_millis(delay_ms));
        let kill_count = 2 + (next_u64() % 5) as usize;
        for _ in 0..kill_count {
            let idx = (next_u64() as usize) % children.len();
            if children[idx].2.kill().is_ok() {
                total_kills_sent += 1;
            }
        }

        let mut reported = Vec::new();
        for (_actor, _cons_id, mut child) in children {
            let _ = child.wait();
            let mut stdout = String::new();
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_to_string(&mut stdout);
            }
            reported.extend(parse_consumed_lines(&stdout));
        }

        let db_count = store.count_token_consumptions(&token_id).unwrap();
        assert!(
            db_count == 0 || db_count == 1,
            "sigkill round {round} violated single-use: db_count={db_count}"
        );
        assert!(
            reported.len() <= 1,
            "sigkill round {round} had >1 process reporting success: {reported:?}"
        );
        if let Some((rep_tok, rep_actor, rep_cons)) = reported.first() {
            let row = store
                .get_token_consumption(&token_id)
                .unwrap()
                .expect("process reporting CONSUMED must have its committed row in DB");
            assert_eq!(rep_tok, &row.token_id);
            assert_eq!(rep_actor, &row.actor);
            assert_eq!(rep_cons, &row.consumption_id);
        }
        if db_count == 0 {
            total_sigkill_zero += 1;
        } else {
            total_sigkill_one += 1;
        }
    }

    let elapsed = started.elapsed();
    println!(
        "POC_SUMMARY normal_rounds=50 normal_consumed={total_normal_consumed} sigkill_rounds=50 sigkill_zero={total_sigkill_zero} sigkill_one={total_sigkill_one} kills_sent={total_kills_sent} elapsed_ms={}",
        elapsed.as_millis()
    );
    assert!(
        elapsed < StdDuration::from_secs(120),
        "PoC exceeded 120s budget: {elapsed:?}"
    );
}

fn worker_bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn make_order_req(order_id: &str, account_id: &str) -> aiges_domain::NewOrderRequest {
    aiges_domain::NewOrderRequest {
        order_id: order_id.to_string(),
        request_hash_sha256: HASH_REQ.to_string(),
        account_id: account_id.to_string(),
        symbol: "EURUSD".to_string(),
        direction: OrderDirection::Long,
        requested_volume: dec!(0.50),
        worst_price: dec!(1.1050),
        stop_loss: dec!(1.0950),
        origin: AuthorizationOrigin::Manual,
        verdict_hash_sha256: HASH_VERDICT.to_string(),
        warnings_hash_sha256: HASH_WARNINGS.to_string(),
        actor: "owner-manual".to_string(),
    }
}

/// Criterion 1: single-use consumption succeeds once and rejects reuse with logged audit event.
#[test]
fn p1501_c1_single_use_rejects_reuse_and_logs() {
    use aiges_domain::{AuthorizationTokenEventKind, REASON_TOKEN_ALREADY_CONSUMED};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c1.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let issue_clock = FixedClock::new(base_time());
    let consume_clock = FixedClock::new(base_time() + Duration::seconds(5));

    store
        .seed_ready_entry_safety_for_test("acc-c1", &issue_clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c1", "acc-c1", 60), &issue_clock)
        .unwrap();

    let proof = store
        .consume_authorization_token(
            &make_consume_req("tok-c1", "cons-c1-1", "acc-c1", "owner"),
            &consume_clock,
        )
        .expect("first consume must succeed");
    assert_eq!(proof.token_id(), "tok-c1");
    assert_eq!(store.count_token_consumptions("tok-c1").unwrap(), 1);

    let err = store
        .consume_authorization_token(
            &make_consume_req("tok-c1", "cons-c1-2", "acc-c1", "owner"),
            &consume_clock,
        )
        .expect_err("second consume must fail");
    assert!(
        err.to_string().contains(REASON_TOKEN_ALREADY_CONSUMED),
        "expected {REASON_TOKEN_ALREADY_CONSUMED}, got: {err}"
    );
    assert_eq!(store.count_token_consumptions("tok-c1").unwrap(), 1);

    let events = store.list_token_events(Some("tok-c1")).unwrap();
    assert!(
        events.iter().any(|e| {
            e.event_kind == AuthorizationTokenEventKind::ConsumeRejected
                && e.reason_code == REASON_TOKEN_ALREADY_CONSUMED
        }),
        "expected CONSUME_REJECTED with {REASON_TOKEN_ALREADY_CONSUMED}, got: {events:?}"
    );
}

/// Criterion 2: expiry boundary (`consumed_at >= expires_at`), clock rollback (`< issued_at`),
/// and mandatory positive TTL (`<= 0` rejected at issue).
#[test]
fn p1501_c2_expiry_boundary_and_clock_rollback_rejected() {
    use aiges_domain::{AuthorizationTokenEventKind, REASON_CLOCK_ROLLBACK, REASON_TOKEN_EXPIRED};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c2.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let t0 = base_time();
    let issue_clock = FixedClock::new(t0);

    store
        .seed_ready_entry_safety_for_test("acc-c2", &issue_clock)
        .unwrap();
    // Zero and negative TTL must be rejected (no hidden default).
    assert!(store
        .issue_authorization_token(&make_issue_req("tok-ttl-0", "acc-c2", 0), &issue_clock)
        .is_err());
    assert!(store
        .issue_authorization_token(&make_issue_req("tok-ttl-neg", "acc-c2", -5), &issue_clock)
        .is_err());

    // Exact expiry boundary (consumed_at == expires_at) MUST be rejected.
    store
        .issue_authorization_token(&make_issue_req("tok-c2-eq", "acc-c2", 30), &issue_clock)
        .unwrap();
    let at_expiry = FixedClock::new(t0 + Duration::seconds(30));
    let err = store
        .consume_authorization_token(
            &make_consume_req("tok-c2-eq", "cons-c2-eq", "acc-c2", "owner"),
            &at_expiry,
        )
        .expect_err("consumed_at == expires_at must be rejected");
    assert!(
        err.to_string().contains(REASON_TOKEN_EXPIRED),
        "expected {REASON_TOKEN_EXPIRED}, got: {err}"
    );

    // Past expiry (consumed_at > expires_at) MUST be rejected.
    let after_expiry = FixedClock::new(t0 + Duration::seconds(31));
    let err = store
        .consume_authorization_token(
            &make_consume_req("tok-c2-eq", "cons-c2-gt", "acc-c2", "owner"),
            &after_expiry,
        )
        .expect_err("consumed_at > expires_at must be rejected");
    assert!(err.to_string().contains(REASON_TOKEN_EXPIRED));

    // Clock rollback (consumed_at < issued_at) MUST be rejected.
    let before_issue = FixedClock::new(t0 - Duration::milliseconds(1));
    let err = store
        .consume_authorization_token(
            &make_consume_req("tok-c2-eq", "cons-c2-rb", "acc-c2", "owner"),
            &before_issue,
        )
        .expect_err("clock rollback must be rejected");
    assert!(
        err.to_string().contains(REASON_CLOCK_ROLLBACK),
        "expected {REASON_CLOCK_ROLLBACK}, got: {err}"
    );

    // 1ms before expiry MUST succeed.
    let just_before = FixedClock::new(t0 + Duration::seconds(30) - Duration::milliseconds(1));
    let proof = store
        .consume_authorization_token(
            &make_consume_req("tok-c2-eq", "cons-c2-ok", "acc-c2", "owner"),
            &just_before,
        )
        .expect("consumed_at == expires_at - 1ms must succeed");
    assert_eq!(proof.token_id(), "tok-c2-eq");

    let events = store.list_token_events(Some("tok-c2-eq")).unwrap();
    let reasons: Vec<&str> = events
        .iter()
        .filter(|e| e.event_kind == AuthorizationTokenEventKind::ConsumeRejected)
        .map(|e| e.reason_code.as_str())
        .collect();
    assert_eq!(
        reasons,
        vec![
            REASON_TOKEN_EXPIRED,
            REASON_TOKEN_EXPIRED,
            REASON_CLOCK_ROLLBACK
        ]
    );
}

/// Criterion 3: tampering with ANY bound parameter is rejected and logged in `authorization_token_events`.
#[test]
fn p1501_c3_every_bound_parameter_mismatch_rejected_and_logged() {
    use aiges_domain::{
        AuthorizationTokenEventKind, REASON_ACCOUNT_MISMATCH, REASON_DIRECTION_MISMATCH,
        REASON_PRICE_WORSE_THAN_BOUND, REASON_REQUEST_HASH_MISMATCH, REASON_STOP_LOSS_MISMATCH,
        REASON_SYMBOL_MISMATCH, REASON_VERDICT_HASH_MISMATCH, REASON_VOLUME_EXCEEDS_BOUND,
        REASON_WARNINGS_HASH_MISMATCH,
    };

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c3.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let t0 = base_time();
    let issue_clock = FixedClock::new(t0);
    let consume_clock = FixedClock::new(t0 + Duration::seconds(5));

    store
        .seed_ready_entry_safety_for_test("acc-c3", &issue_clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c3", "acc-c3", 60), &issue_clock)
        .unwrap();

    type MutateCase<'a> = (
        &'static str,
        Box<dyn FnOnce(&mut ConsumeAuthorizationTokenRequest) + 'a>,
    );
    let other_hash = "9".repeat(64);
    let cases: Vec<MutateCase<'_>> = vec![
        (
            REASON_REQUEST_HASH_MISMATCH,
            Box::new(|r| r.request_hash_sha256 = other_hash.clone()),
        ),
        (
            REASON_ACCOUNT_MISMATCH,
            Box::new(|r| r.account_id = "acc-other".to_string()),
        ),
        (
            REASON_SYMBOL_MISMATCH,
            Box::new(|r| r.symbol = "GBPUSD".to_string()),
        ),
        (
            REASON_DIRECTION_MISMATCH,
            Box::new(|r| r.direction = OrderDirection::Short),
        ),
        (
            REASON_VOLUME_EXCEEDS_BOUND,
            Box::new(|r| r.requested_volume = dec!(0.51)),
        ),
        (
            REASON_VOLUME_EXCEEDS_BOUND,
            Box::new(|r| r.requested_volume = dec!(0.0)),
        ),
        (
            REASON_PRICE_WORSE_THAN_BOUND,
            Box::new(|r| r.requested_price = dec!(1.1051)),
        ),
        (
            REASON_STOP_LOSS_MISMATCH,
            Box::new(|r| r.requested_stop_loss = dec!(1.0940)),
        ),
        (
            REASON_VERDICT_HASH_MISMATCH,
            Box::new(|r| r.verdict_hash_sha256 = other_hash.clone()),
        ),
        (
            REASON_WARNINGS_HASH_MISMATCH,
            Box::new(|r| r.warnings_hash_sha256 = other_hash.clone()),
        ),
    ];

    for (idx, (expected_reason, mutate)) in cases.into_iter().enumerate() {
        let mut req = make_consume_req("tok-c3", &format!("cons-c3-{idx}"), "acc-c3", "owner");
        mutate(&mut req);
        let err = store
            .consume_authorization_token(&req, &consume_clock)
            .expect_err("tampered field must be rejected");
        assert!(
            err.to_string().contains(expected_reason),
            "case {idx}: expected {expected_reason}, got: {err}"
        );
    }

    assert_eq!(store.count_token_consumptions("tok-c3").unwrap(), 0);
    let rejected_count = store
        .list_token_events(Some("tok-c3"))
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == AuthorizationTokenEventKind::ConsumeRejected)
        .count();
    assert_eq!(rejected_count, 10);

    // Short-side worse price (< worst_price) must also fail.
    let mut short_issue = make_issue_req("tok-c3-short", "acc-c3", 60);
    short_issue.direction = OrderDirection::Short;
    short_issue.worst_price = dec!(1.1000);
    short_issue.stop_loss = dec!(1.1100);
    store
        .issue_authorization_token(&short_issue, &issue_clock)
        .unwrap();
    let mut short_consume = make_consume_req("tok-c3-short", "cons-c3-short", "acc-c3", "owner");
    short_consume.direction = OrderDirection::Short;
    short_consume.requested_price = dec!(1.0999);
    short_consume.requested_stop_loss = dec!(1.1100);
    let err = store
        .consume_authorization_token(&short_consume, &consume_clock)
        .unwrap_err();
    assert!(err.to_string().contains(REASON_PRICE_WORSE_THAN_BOUND));
}

/// Criterion 4: persistent global & per-account kill switch, atomic token revocation,
/// automatic `drawdown_limit` trigger, race vs consume, explicit deactivation with reason, and CLI.
#[test]
fn p1501_c4_kill_switch_persistence_revocation_race_and_cli() {
    use aiges_domain::{
        KillSwitchScope, KillSwitchTriggerSource, REASON_DRAWDOWN_LIMIT, REASON_MANUAL_ACTIVATION,
        REASON_TOKEN_REVOKED,
    };

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c4.sqlite");
    let t0 = base_time();
    let issue_clock = FixedClock::new(t0);
    let act_clock = FixedClock::new(t0 + Duration::seconds(5));
    let later_clock = FixedClock::new(t0 + Duration::seconds(10));

    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        store
            .seed_ready_entry_safety_for_test("acc-a", &issue_clock)
            .unwrap();
        store
            .seed_ready_entry_safety_for_test("acc-b", &issue_clock)
            .unwrap();
        store
            .seed_ready_entry_safety_for_test("acc-c", &issue_clock)
            .unwrap();
        store
            .issue_authorization_token(&make_issue_req("tok-a-1", "acc-a", 120), &issue_clock)
            .unwrap();
        store
            .issue_authorization_token(&make_issue_req("tok-b-1", "acc-b", 120), &issue_clock)
            .unwrap();

        // Account kill switch revokes acc-a tokens only.
        let report = store
            .activate_kill_switch(
                &KillSwitchScope::Account("acc-a".to_string()),
                KillSwitchTriggerSource::Manual,
                REASON_MANUAL_ACTIVATION,
                "halt acc-a",
                "owner",
                &act_clock,
            )
            .unwrap();
        assert!(report.effective_active);
        assert_eq!(report.revoked_tokens_count, Some(1));

        // acc-b token is unaffected and succeeds.
        store
            .consume_authorization_token(
                &make_consume_req("tok-b-1", "cons-b-1", "acc-b", "owner"),
                &later_clock,
            )
            .unwrap();

        // Deactivation without reason / whitespace reason / empty actor fails.
        assert!(store
            .deactivate_kill_switch(
                &KillSwitchScope::Account("acc-a".to_string()),
                "",
                "owner",
                &later_clock
            )
            .is_err());
        assert!(store
            .deactivate_kill_switch(
                &KillSwitchScope::Account("acc-a".to_string()),
                "   ",
                "owner",
                &later_clock
            )
            .is_err());
        assert!(store
            .deactivate_kill_switch(
                &KillSwitchScope::Account("acc-a".to_string()),
                "resolved",
                " ",
                &later_clock
            )
            .is_err());
    }

    // Reopen simulates restart: kill switch MUST stay active.
    {
        let mut store = SqliteMarketStore::open(&db_path).unwrap();
        let status =
            store.query_kill_switch_status_fail_closed(&KillSwitchScope::Account("acc-a".into()));
        assert!(status.effective_active);

        // Explicitly deactivate with valid reason; previously revoked token stays permanently unusable.
        let off = store
            .deactivate_kill_switch(
                &KillSwitchScope::Account("acc-a".into()),
                "issue reviewed and cleared",
                "owner",
                &later_clock,
            )
            .unwrap();
        assert!(!off.effective_active);

        let err = store
            .consume_authorization_token(
                &make_consume_req("tok-a-1", "cons-a-1", "acc-a", "owner"),
                &later_clock,
            )
            .unwrap_err();
        assert!(
            err.to_string().contains(REASON_TOKEN_REVOKED),
            "revoked token must stay unusable after kill switch deactivation, got: {err}"
        );

        // Automatic drawdown_limit trigger revokes unused tokens in global scope.
        store
            .issue_authorization_token(&make_issue_req("tok-dd-1", "acc-c", 120), &issue_clock)
            .unwrap();
        let dd_report = store
            .activate_kill_switch_drawdown_limit(
                &KillSwitchScope::Global,
                "max daily drawdown reached",
                "risk-guard",
                &act_clock,
            )
            .unwrap();
        assert!(dd_report.effective_active);
        assert_eq!(dd_report.revoked_tokens_count, Some(1));
        assert_eq!(
            dd_report.last_event.unwrap().reason_code,
            REASON_DRAWDOWN_LIMIT
        );
    }

    // Race test: 30 rounds of concurrent activate_kill_switch vs consume_authorization_token.
    let race_db = dir.path().join("c4-race.sqlite");
    let mut setup_store = SqliteMarketStore::open(&race_db).unwrap();
    for round in 0..30usize {
        let tok = format!("tok-race-{round:02}");
        let acc = format!("acc-race-{round:02}");
        setup_store
            .seed_ready_entry_safety_for_test(&acc, &issue_clock)
            .unwrap();
        setup_store
            .issue_authorization_token(&make_issue_req(&tok, &acc, 120), &issue_clock)
            .unwrap();

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let b1 = barrier.clone();
        let b2 = barrier.clone();
        let p1 = race_db.clone();
        let p2 = race_db.clone();
        let tok_c = tok.clone();
        let acc_c = acc.clone();
        let acc_k = acc.clone();

        let t_consume = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&p1).unwrap();
            let clock = FixedClock::new(base_time() + Duration::seconds(5));
            let req = make_consume_req(&tok_c, &format!("cons-{tok_c}"), &acc_c, "owner");
            b1.wait();
            s.consume_authorization_token(&req, &clock).is_ok()
        });
        let t_kill = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&p2).unwrap();
            let clock = FixedClock::new(base_time() + Duration::seconds(5));
            b2.wait();
            s.activate_kill_switch(
                &KillSwitchScope::Account(acc_k),
                KillSwitchTriggerSource::Manual,
                REASON_MANUAL_ACTIVATION,
                "race halt",
                "owner",
                &clock,
            )
            .unwrap()
        });

        let consumed = t_consume.join().unwrap();
        let kill_report = t_kill.join().unwrap();
        let revoked = kill_report.revoked_tokens_count.unwrap_or(0);
        assert!(
            (consumed && revoked == 0) || (!consumed && revoked == 1),
            "round {round} violated atomicity: consumed={consumed}, revoked={revoked}"
        );
    }

    // End-to-end CLI tests (`aiges-worker kill-switch status|on|off`).
    let cli_db = dir.path().join("c4-cli.sqlite");
    drop(SqliteMarketStore::open(&cli_db).unwrap());

    let status_out = Command::new(worker_bin())
        .args([
            "kill-switch",
            "status",
            "--db",
            cli_db.to_str().unwrap(),
            "--scope",
            "global",
        ])
        .output()
        .unwrap();
    assert!(status_out.status.success());
    let status_json: serde_json::Value = serde_json::from_slice(&status_out.stdout).unwrap();
    assert_eq!(status_json["effective_active"], false);
    assert_eq!(status_json["state_source"], "default_empty_database");

    let on_out = Command::new(worker_bin())
        .args([
            "kill-switch",
            "on",
            "--db",
            cli_db.to_str().unwrap(),
            "--scope",
            "global",
            "--reason",
            "cli test halt",
            "--actor",
            "operator",
        ])
        .output()
        .unwrap();
    assert!(on_out.status.success());
    let on_json: serde_json::Value = serde_json::from_slice(&on_out.stdout).unwrap();
    assert_eq!(on_json["effective_active"], true);

    // `off` without --reason MUST fail non-zero.
    let off_missing = Command::new(worker_bin())
        .args([
            "kill-switch",
            "off",
            "--db",
            cli_db.to_str().unwrap(),
            "--scope",
            "global",
            "--actor",
            "operator",
        ])
        .output()
        .unwrap();
    assert!(
        !off_missing.status.success(),
        "kill-switch off without --reason must fail"
    );

    // `off` with explicit reason succeeds and persists.
    let off_ok = Command::new(worker_bin())
        .args([
            "kill-switch",
            "off",
            "--db",
            cli_db.to_str().unwrap(),
            "--scope",
            "global",
            "--reason",
            "cli test resumed",
            "--actor",
            "operator",
        ])
        .output()
        .unwrap();
    assert!(off_ok.status.success());
    let off_json: serde_json::Value = serde_json::from_slice(&off_ok.stdout).unwrap();
    assert_eq!(off_json["effective_active"], false);
}

/// Criterion 5: empty DB is inactive; missing file, corrupt file, dropped table,
/// foreign state value, and locked DB ALL fail closed (`effective_active == true`).
#[test]
fn p1501_c5_unreadable_kill_switch_fails_closed() {
    use aiges_domain::{KillSwitchReadSource, KillSwitchScope};
    use aiges_storage::inspect_kill_switch_status_from_path;

    let dir = TempDir::new().unwrap();
    let scope = KillSwitchScope::Global;

    // 1. Fresh empty DB -> inactive.
    let empty_db = dir.path().join("empty.sqlite");
    drop(SqliteMarketStore::open(&empty_db).unwrap());
    let rep = inspect_kill_switch_status_from_path(&empty_db, &scope, 500);
    assert!(!rep.effective_active);
    assert_eq!(rep.state_source, KillSwitchReadSource::DefaultEmptyDatabase);

    // 2. Missing file -> fail-closed active.
    let missing_db = dir.path().join("does-not-exist.sqlite");
    let rep = inspect_kill_switch_status_from_path(&missing_db, &scope, 500);
    assert!(rep.effective_active);
    assert_eq!(rep.state_source, KillSwitchReadSource::FailClosedUnreadable);

    // 3. Corrupt file -> fail-closed active.
    let corrupt_db = dir.path().join("corrupt.sqlite");
    std::fs::write(&corrupt_db, b"not a valid sqlite database").unwrap();
    let rep = inspect_kill_switch_status_from_path(&corrupt_db, &scope, 500);
    assert!(rep.effective_active);
    assert_eq!(rep.state_source, KillSwitchReadSource::FailClosedUnreadable);

    // 4. Dropped `kill_switch_events` table -> fail-closed active.
    let dropped_db = dir.path().join("dropped.sqlite");
    {
        drop(SqliteMarketStore::open(&dropped_db).unwrap());
        let conn = rusqlite::Connection::open(&dropped_db).unwrap();
        conn.execute_batch("DROP TABLE kill_switch_events;")
            .unwrap();
    }
    let rep = inspect_kill_switch_status_from_path(&dropped_db, &scope, 500);
    assert!(rep.effective_active);
    assert_eq!(rep.state_source, KillSwitchReadSource::FailClosedUnreadable);

    // 5. Foreign state string in `kill_switch_events` -> fail-closed active.
    let foreign_db = dir.path().join("foreign.sqlite");
    {
        drop(SqliteMarketStore::open(&foreign_db).unwrap());
        let conn = rusqlite::Connection::open(&foreign_db).unwrap();
        conn.execute_batch(
            "DROP TABLE kill_switch_events;
             CREATE TABLE kill_switch_events (
                 event_seq INTEGER PRIMARY KEY AUTOINCREMENT,
                 scope_type TEXT NOT NULL,
                 scope_key TEXT NOT NULL,
                 state TEXT NOT NULL,
                 trigger_source TEXT NOT NULL,
                 reason_code TEXT NOT NULL,
                 reason_detail TEXT NOT NULL,
                 actor TEXT NOT NULL,
                 recorded_at TEXT NOT NULL
             );
             INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('global', 'global', 'mystery_state', 'manual', 'x', 'y', 'z', '2026-12-29T00:00:00Z');",
        )
        .unwrap();
    }
    let rep = inspect_kill_switch_status_from_path(&foreign_db, &scope, 500);
    assert!(rep.effective_active);
    assert_eq!(rep.state_source, KillSwitchReadSource::FailClosedUnreadable);

    // 6. Locked DB (`BEGIN EXCLUSIVE` held by another connection) -> fail-closed active.
    let locked_db = dir.path().join("locked.sqlite");
    {
        drop(SqliteMarketStore::open(&locked_db).unwrap());
        let locker = rusqlite::Connection::open(&locked_db).unwrap();
        locker
            .execute_batch("PRAGMA journal_mode = DELETE; BEGIN EXCLUSIVE;")
            .unwrap();
        let rep = inspect_kill_switch_status_from_path(&locked_db, &scope, 100);
        assert!(
            rep.effective_active,
            "locked DB must fail closed as active, got: {rep:?}"
        );
        assert_eq!(rep.state_source, KillSwitchReadSource::FailClosedUnreadable);
        locker.execute_batch("ROLLBACK;").unwrap();
    }
}

/// Criterion 6: all 5 forbidden origins (`bot`, `worker`, `ai`, `mcp`, `l2_approval`)
/// are rejected and logged on BOTH issue and consume.
#[test]
fn p1501_c6_forbidden_origins_rejected_and_logged() {
    use aiges_domain::{AuthorizationTokenEventKind, REASON_FORBIDDEN_ORIGIN};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c6.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let issue_clock = FixedClock::new(base_time());
    let consume_clock = FixedClock::new(base_time() + Duration::seconds(5));

    store
        .seed_ready_entry_safety_for_test("acc-c6", &issue_clock)
        .unwrap();
    // Seed one valid MANUAL token to test forbidden consume attempts against it.
    store
        .issue_authorization_token(&make_issue_req("tok-c6-valid", "acc-c6", 60), &issue_clock)
        .unwrap();

    for origin in [
        AuthorizationOrigin::Bot,
        AuthorizationOrigin::Worker,
        AuthorizationOrigin::Ai,
        AuthorizationOrigin::Mcp,
        AuthorizationOrigin::L2Approval,
    ] {
        let mut issue_req = make_issue_req(&format!("tok-bad-{}", origin.as_str()), "acc-c6", 60);
        issue_req.origin = origin;
        let err = store
            .issue_authorization_token(&issue_req, &issue_clock)
            .expect_err("forbidden origin issue must fail");
        assert!(err.to_string().contains(REASON_FORBIDDEN_ORIGIN));

        let mut consume_req = make_consume_req(
            "tok-c6-valid",
            &format!("cons-bad-{}", origin.as_str()),
            "acc-c6",
            origin.as_str(),
        );
        consume_req.origin = origin;
        let err = store
            .consume_authorization_token(&consume_req, &consume_clock)
            .expect_err("forbidden origin consume must fail");
        assert!(err.to_string().contains(REASON_FORBIDDEN_ORIGIN));
    }

    let events = store.list_token_events(None).unwrap();
    for origin in [
        AuthorizationOrigin::Bot,
        AuthorizationOrigin::Worker,
        AuthorizationOrigin::Ai,
        AuthorizationOrigin::Mcp,
        AuthorizationOrigin::L2Approval,
    ] {
        assert!(events.iter().any(|e| {
            e.event_kind == AuthorizationTokenEventKind::IssueRejected
                && e.origin_attempted == origin.as_str()
                && e.reason_code == REASON_FORBIDDEN_ORIGIN
        }));
        assert!(events.iter().any(|e| {
            e.event_kind == AuthorizationTokenEventKind::ConsumeRejected
                && e.origin_attempted == origin.as_str()
                && e.reason_code == REASON_FORBIDDEN_ORIGIN
        }));
    }
    assert_eq!(store.count_token_consumptions("tok-c6-valid").unwrap(), 0);
}

/// Criterion 7: `UNKNOWN` order blocks new token consumption on THAT account only,
/// and exits exclusively via `RECONCILIATION`.
#[test]
fn p1501_c7_unknown_order_blocks_only_affected_account_until_reconciled() {
    use aiges_domain::{OrderEventKind, OrderLifecycleState, REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c7.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let t0 = base_time();
    let clock = FixedClock::new(t0);

    store
        .seed_ready_entry_safety_for_test("acc-a", &clock)
        .unwrap();
    store
        .seed_ready_entry_safety_for_test("acc-b", &clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c7-a1", "acc-a", 120), &clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c7-b1", "acc-b", 120), &clock)
        .unwrap();

    store
        .create_order_request(&make_order_req("ord-a-1", "acc-a"), &clock)
        .unwrap();
    store
        .record_order_event(
            "ord-a-1",
            OrderLifecycleState::Unknown,
            OrderEventKind::Transition,
            None,
            "network_timeout",
            "submission response lost",
            "worker",
            &clock,
        )
        .unwrap();
    assert_eq!(store.count_unknown_orders_for_account("acc-a").unwrap(), 1);
    assert_eq!(store.count_unknown_orders_for_account("acc-b").unwrap(), 0);

    // acc-a is blocked.
    let err = store
        .consume_authorization_token(
            &make_consume_req("tok-c7-a1", "cons-c7-a1", "acc-a", "owner"),
            &clock,
        )
        .unwrap_err();
    assert!(
        err.to_string()
            .contains(REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT),
        "expected {REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT}, got: {err}"
    );

    // acc-b is NOT blocked.
    store
        .consume_authorization_token(
            &make_consume_req("tok-c7-b1", "cons-c7-b1", "acc-b", "owner"),
            &clock,
        )
        .unwrap();

    // Non-reconciliation exit from UNKNOWN is rejected.
    assert!(store
        .record_order_event(
            "ord-a-1",
            OrderLifecycleState::Cancelled,
            OrderEventKind::Transition,
            None,
            "guess",
            "illegal transition out of UNKNOWN",
            "owner",
            &clock,
        )
        .is_err());

    // Reconciliation resolves UNKNOWN -> CANCELLED, unblocking acc-a.
    store
        .record_order_event(
            "ord-a-1",
            OrderLifecycleState::Cancelled,
            OrderEventKind::Reconciliation,
            None,
            "reconciled_absent",
            "verified order absent",
            "reconciler",
            &clock,
        )
        .unwrap();
    assert_eq!(store.count_unknown_orders_for_account("acc-a").unwrap(), 0);

    store
        .consume_authorization_token(
            &make_consume_req("tok-c7-a1", "cons-c7-a1-ok", "acc-a", "owner"),
            &clock,
        )
        .unwrap();
}

/// Criterion 8: ARCHITECTURE Bab 12.4 order lifecycle transitions enforced; illegal transitions
/// rejected; SQLite UPDATE/DELETE/INSERT OR REPLACE blocked on all 6 tables (triggers ON & OFF).
#[test]
fn p1501_c8_order_lifecycle_and_append_only_triggers_off() {
    use aiges_domain::{OrderEventKind, OrderLifecycleState};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c8.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(base_time());

    store
        .seed_ready_entry_safety_for_test("acc-c8", &clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c8", "acc-c8", 120), &clock)
        .unwrap();
    let proof = store
        .consume_authorization_token(
            &make_consume_req("tok-c8", "cons-c8", "acc-c8", "owner"),
            &clock,
        )
        .unwrap();
    store
        .create_order_request(&make_order_req("ord-c8", "acc-c8"), &clock)
        .unwrap();

    // Illegal: PROPOSED -> FILLED and PROPOSED -> AUTHORIZED without token_id.
    assert!(store
        .record_order_event(
            "ord-c8",
            OrderLifecycleState::Filled,
            OrderEventKind::Transition,
            None,
            "bad",
            "skip lifecycle",
            "owner",
            &clock
        )
        .is_err());
    assert!(store
        .record_order_event(
            "ord-c8",
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            None,
            "bad",
            "missing token_id",
            "owner",
            &clock
        )
        .is_err());

    // Valid full lifecycle.
    for (next, tok) in [
        (OrderLifecycleState::Authorized, Some(proof.token_id())),
        (OrderLifecycleState::Submitted, None),
        (OrderLifecycleState::Acknowledged, None),
        (OrderLifecycleState::PartiallyFilled, None),
        (OrderLifecycleState::Filled, None),
    ] {
        store
            .record_order_event(
                "ord-c8",
                next,
                OrderEventKind::Transition,
                tok,
                "step",
                "lifecycle step",
                "owner",
                &clock,
            )
            .unwrap();
    }
    assert_eq!(
        store.current_order_state("ord-c8").unwrap(),
        Some(OrderLifecycleState::Filled)
    );
    // Terminal state cannot transition further.
    assert!(store
        .record_order_event(
            "ord-c8",
            OrderLifecycleState::Cancelled,
            OrderEventKind::Transition,
            None,
            "bad",
            "after filled",
            "owner",
            &clock
        )
        .is_err());

    // Seed one kill_switch_events row so all 6 new tables have >= 1 row.
    store
        .activate_kill_switch(
            &aiges_domain::KillSwitchScope::Global,
            aiges_domain::KillSwitchTriggerSource::Manual,
            "test_seed",
            "seed row",
            "owner",
            &clock,
        )
        .unwrap();
    drop(store);

    // Direct SQLite UPDATE, DELETE, and INSERT OR REPLACE with recursive_triggers = OFF.
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    conn.execute_batch("PRAGMA recursive_triggers = OFF;")
        .unwrap();
    for table in [
        "kill_switch_events",
        "authorization_tokens",
        "authorization_token_consumptions",
        "authorization_token_events",
        "order_requests",
        "order_events",
    ] {
        let col: String = conn
            .query_row(
                &format!("SELECT name FROM pragma_table_info('{table}') LIMIT 1"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        for sql in [
            format!("UPDATE {table} SET {col} = {col}"),
            format!("DELETE FROM {table}"),
            format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
        ] {
            let err = conn.execute(&sql, []).unwrap_err().to_string();
            assert!(
                err.contains("append-only"),
                "expected append-only rejection for `{sql}`, got: {err}"
            );
        }
    }
}

/// Criterion 10: execution boundary accepts `OrderAuthorizationProof` using ONLY
/// `aiges_domain` types (zero `aiges_storage` dependency).
#[test]
fn p1501_c10_proof_consumable_with_domain_only_signature() {
    fn execution_boundary_stub(proof: aiges_domain::OrderAuthorizationProof) -> String {
        format!("{}:{}", proof.token_id(), proof.proof_digest_hex())
    }

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("c10.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(base_time());
    store
        .seed_ready_entry_safety_for_test("acc-c10", &clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-c10", "acc-c10", 60), &clock)
        .unwrap();
    let proof = store
        .consume_authorization_token(
            &make_consume_req("tok-c10", "cons-c10", "acc-c10", "owner"),
            &clock,
        )
        .unwrap();
    let summary = execution_boundary_stub(proof);
    assert!(summary.starts_with("tok-c10:"));
}

/// Test-only workspace source guard (moved out of production `crates/domain` to close `P15-01-A7`).
fn audit_proof_mint_boundaries(workspace_root: &Path) -> Result<(), Vec<String>> {
    const ALLOWED_SEAL_CALLERS: &[&str] = &[
        "crates/domain/src/execution_safety.rs",
        "crates/storage/src/execution_safety.rs",
    ];
    const ALLOWED_FEATURE_REFS: &[&str] = &[
        "crates/domain/Cargo.toml",
        "crates/domain/src/execution_safety.rs",
        "crates/storage/Cargo.toml",
    ];
    let seal_needle = concat!("seal_after_", "storage_commit");
    let feat_needle = concat!("storage-", "mint");

    fn walk(dir: &Path, root: &Path, seal_needle: &str, feat_needle: &str, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if path.is_dir() {
                if name == "target" || name == ".git" {
                    continue;
                }
                walk(&path, root, seal_needle, feat_needle, out);
                continue;
            }
            let is_rs = path.extension().and_then(|e| e.to_str()) == Some("rs");
            let is_cargo_toml = name == "Cargo.toml";
            if !is_rs && !is_cargo_toml {
                continue;
            }
            let Ok(rel_path) = path.strip_prefix(root) else {
                continue;
            };
            let rel_norm = rel_path
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let Ok(contents) = std::fs::read_to_string(&path) else {
                out.push(format!("{rel_norm}:0: unreadable source file"));
                continue;
            };
            for (idx, line) in contents.lines().enumerate() {
                let line_no = idx + 1;
                if line.contains(seal_needle) && !ALLOWED_SEAL_CALLERS.contains(&rel_norm.as_str())
                {
                    out.push(format!(
                        "{rel_norm}:{line_no}: forbidden reference to {seal_needle}"
                    ));
                }
                if line.contains(feat_needle) && !ALLOWED_FEATURE_REFS.contains(&rel_norm.as_str())
                {
                    out.push(format!(
                        "{rel_norm}:{line_no}: forbidden reference to {feat_needle}"
                    ));
                }
            }
        }
    }

    let mut violations = Vec::new();
    for top in ["crates", "apps"] {
        let dir = workspace_root.join(top);
        if dir.is_dir() {
            walk(
                &dir,
                workspace_root,
                seal_needle,
                feat_needle,
                &mut violations,
            );
        }
    }
    violations.sort();
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// P15-01-FIX Criterion 1: Inverted proofs from lead's `audit_p1501.rs` — all 4 findings
/// (A1, A2 including Defense 2 without REVOKED row, A3, A4) are rejected and logged.
#[test]
fn p1501_fix_c1_inverted_audit_proofs_all_rejected_and_logged() {
    use aiges_domain::{
        AuthorizationTokenEventKind, KillSwitchScope, KillSwitchTriggerSource, NewOrderRequest,
        OrderEventKind, OrderLifecycleState, REASON_KILL_SWITCH_ACTIVE,
        REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
        REASON_TOKEN_NOT_CONSUMED,
    };

    let dir = TempDir::new().unwrap();
    let clock = FixedClock::new(base_time());

    // A1: source guard passes on real workspace; DB rejects AUTHORIZED without consumption row.
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(
        audit_proof_mint_boundaries(ws_root).is_ok(),
        "workspace source guard must pass"
    );
    let mut s_a1 = SqliteMarketStore::open(&dir.path().join("a1.sqlite")).unwrap();
    s_a1.seed_ready_entry_safety_for_test("akun-1", &clock)
        .unwrap();
    s_a1.issue_authorization_token(&make_issue_req("t-nocons", "akun-1", 60), &clock)
        .unwrap();
    s_a1.create_order_request(&make_order_req("o-nocons", "akun-1"), &clock)
        .unwrap();
    let err = s_a1
        .record_order_event(
            "o-nocons",
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            Some("t-nocons"),
            "auth",
            "attempt without consumption row",
            "engine",
            &clock,
        )
        .expect_err("AUTHORIZED without consumption row must fail");
    assert!(err.to_string().contains(REASON_TOKEN_NOT_CONSUMED));

    // A2: kill switch active blocks issuance (logged ISSUE_REJECTED); after deactivate,
    // token t2 never existed and cannot be consumed.
    let mut s_a2 = SqliteMarketStore::open(&dir.path().join("a2.sqlite")).unwrap();
    let g = KillSwitchScope::Global;
    s_a2.activate_kill_switch(
        &g,
        KillSwitchTriggerSource::Manual,
        "manual",
        "uji",
        "owner",
        &clock,
    )
    .unwrap();
    let err = s_a2
        .issue_authorization_token(&make_issue_req("t2", "akun-1", 60), &clock)
        .expect_err("token issued while kill switch active must fail");
    assert!(err.to_string().contains(REASON_KILL_SWITCH_ACTIVE));
    assert!(s_a2.list_token_events(Some("t2")).unwrap().iter().any(|e| {
        e.event_kind == AuthorizationTokenEventKind::IssueRejected
            && e.reason_code == REASON_KILL_SWITCH_ACTIVE
    }));
    s_a2.deactivate_kill_switch(&g, "buka", "owner", &clock)
        .unwrap();
    let later = FixedClock::new(base_time() + Duration::seconds(5));
    assert!(s_a2
        .consume_authorization_token(&make_consume_req("t2", "c2", "akun-1", "owner"), &later)
        .is_err());

    // A2 Defense 2: pre-activation token inserted WITHOUT a REVOKED row is STILL rejected
    // at consume time with `token_issued_before_kill_switch`.
    let db_a2_def = dir.path().join("a2-def2.sqlite");
    let mut s_def = SqliteMarketStore::open(&db_a2_def).unwrap();
    s_def
        .seed_ready_entry_safety_for_test("akun-1", &clock)
        .unwrap();
    s_def
        .issue_authorization_token(&make_issue_req("t-pre", "akun-1", 120), &clock)
        .unwrap();
    drop(s_def);
    {
        // Insert activation + deactivation directly without REVOKED token event.
        let conn = rusqlite::Connection::open(&db_a2_def).unwrap();
        let t_act = aiges_domain::utc_to_text(&(base_time() + Duration::seconds(2)));
        let t_off = aiges_domain::utc_to_text(&(base_time() + Duration::seconds(3)));
        conn.execute(
            "INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('global', 'global', 'active', 'manual', 'manual', 'uji', 'owner', ?1)",
            rusqlite::params![t_act],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO kill_switch_events
             (scope_type, scope_key, state, trigger_source, reason_code, reason_detail, actor, recorded_at)
             VALUES ('global', 'global', 'inactive', 'manual', 'manual_deactivation', 'buka', 'owner', ?1)",
            rusqlite::params![t_off],
        )
        .unwrap();
    }
    let mut s_def = SqliteMarketStore::open(&db_a2_def).unwrap();
    let err = s_def
        .consume_authorization_token(
            &make_consume_req("t-pre", "c-pre", "akun-1", "owner"),
            &later,
        )
        .expect_err("pre-activation token must be rejected even without REVOKED row");
    assert!(
        err.to_string()
            .contains(REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH),
        "expected {REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH}, got: {err}"
    );
    assert!(s_def
        .list_token_events(Some("t-pre"))
        .unwrap()
        .iter()
        .any(|e| {
            e.event_kind == AuthorizationTokenEventKind::ConsumeRejected
                && e.reason_code == REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH
        }));

    // A3 + A4: SUBMITTED without answer blocks issue AND consume on akun-1;
    // consumed token t1 cannot authorize a different order o2.
    let db_a34 = dir.path().join("a34.sqlite");
    let mut s = SqliteMarketStore::open(&db_a34).unwrap();
    s.seed_ready_entry_safety_for_test("akun-1", &clock)
        .unwrap();
    s.issue_authorization_token(&make_issue_req("t1", "akun-1", 60), &clock)
        .unwrap();
    s.create_order_request(&make_order_req("o1", "akun-1"), &clock)
        .unwrap();
    s.consume_authorization_token_and_authorize_order(
        &make_consume_req("t1", "c1", "akun-1", "owner"),
        "o1",
        "auth",
        "authorized",
        &clock,
    )
    .unwrap();
    s.record_order_event(
        "o1",
        OrderLifecycleState::Submitted,
        OrderEventKind::Transition,
        None,
        "submit",
        "sent",
        "engine",
        &clock,
    )
    .unwrap();
    drop(s);
    let mut s = SqliteMarketStore::open(&db_a34).unwrap();
    let err = s
        .issue_authorization_token(&make_issue_req("t3", "akun-1", 60), &clock)
        .expect_err("issue must fail while order is SUBMITTED");
    assert!(err
        .to_string()
        .contains(REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT));
    assert!(s.list_token_events(Some("t3")).unwrap().iter().any(|e| {
        e.event_kind == AuthorizationTokenEventKind::IssueRejected
            && e.reason_code == REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT
    }));
    // Reusing t1 to authorize order o2 with different account/symbol/direction/volume/price/SL must fail.
    s.create_order_request(
        &NewOrderRequest {
            order_id: "o2".into(),
            request_hash_sha256: HASH_REQ.into(),
            account_id: "akun-2".into(),
            symbol: "USDJPY".into(),
            direction: OrderDirection::Short,
            requested_volume: dec!(5),
            worst_price: dec!(1),
            stop_loss: dec!(2),
            origin: AuthorizationOrigin::Manual,
            verdict_hash_sha256: HASH_VERDICT.into(),
            warnings_hash_sha256: HASH_WARNINGS.into(),
            actor: "owner".into(),
        },
        &clock,
    )
    .unwrap();
    assert!(s
        .record_order_event(
            "o2",
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            Some("t1"),
            "reuse",
            "attempt reuse",
            "engine",
            &clock,
        )
        .is_err());
}

/// P15-01-FIX Criterion 2 (A2): kill switch active rejects issuance; reopened allows new tokens;
/// 30 concurrent rounds racing `activate_kill_switch` vs `issue_authorization_token` never leave
/// a consumable token behind.
#[test]
fn p1501_fix_a2_kill_switch_blocks_issue_and_race() {
    use aiges_domain::{KillSwitchScope, KillSwitchTriggerSource, REASON_KILL_SWITCH_ACTIVE};

    let dir = TempDir::new().unwrap();
    let db = dir.path().join("a2-race.sqlite");
    let clock = FixedClock::new(base_time());
    let later = FixedClock::new(base_time() + Duration::seconds(5));

    // Normal cycle: active blocks, off allows new token.
    {
        let mut s = SqliteMarketStore::open(&db).unwrap();
        let acc = KillSwitchScope::Account("acc-norm".into());
        s.activate_kill_switch(
            &acc,
            KillSwitchTriggerSource::Manual,
            "manual",
            "halt",
            "owner",
            &clock,
        )
        .unwrap();
        let err = s
            .issue_authorization_token(&make_issue_req("tok-blocked", "acc-norm", 60), &clock)
            .unwrap_err();
        assert!(err.to_string().contains(REASON_KILL_SWITCH_ACTIVE));
        s.deactivate_kill_switch(&acc, "resume", "owner", &clock)
            .unwrap();
        s.seed_ready_entry_safety_for_test("acc-norm", &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("tok-fresh", "acc-norm", 60), &clock)
            .unwrap();
        s.consume_authorization_token(
            &make_consume_req("tok-fresh", "cons-fresh", "acc-norm", "owner"),
            &later,
        )
        .unwrap();
    }

    // 30 concurrent rounds: activate_kill_switch vs issue_authorization_token.
    for round in 0..30usize {
        let round_db = dir.path().join(format!("a2-r{round:02}.sqlite"));
        drop(SqliteMarketStore::open(&round_db).unwrap());
        let acc_id = format!("acc-r{round:02}");
        let tok_id = format!("tok-r{round:02}");

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let b1 = barrier.clone();
        let b2 = barrier.clone();
        let p1 = round_db.clone();
        let p2 = round_db.clone();
        let a1 = acc_id.clone();
        let a2 = acc_id.clone();
        let t1 = tok_id.clone();

        let th_issue = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&p1).unwrap();
            let c = FixedClock::new(base_time());
            s.seed_ready_entry_safety_for_test(&a1, &c).unwrap();
            b1.wait();
            s.issue_authorization_token(&make_issue_req(&t1, &a1, 120), &c)
                .is_ok()
        });
        let th_kill = thread::spawn(move || {
            let mut s = SqliteMarketStore::open(&p2).unwrap();
            let c = FixedClock::new(base_time());
            b2.wait();
            s.activate_kill_switch(
                &KillSwitchScope::Account(a2),
                KillSwitchTriggerSource::Manual,
                "manual",
                "race halt",
                "owner",
                &c,
            )
            .unwrap()
        });

        let _issued = th_issue.join().unwrap();
        let _kill = th_kill.join().unwrap();

        let mut s = SqliteMarketStore::open(&round_db).unwrap();
        s.deactivate_kill_switch(
            &KillSwitchScope::Account(acc_id.clone()),
            "after race",
            "owner",
            &later,
        )
        .unwrap();
        assert!(
            s.consume_authorization_token(
                &make_consume_req(&tok_id, &format!("cons-r{round:02}"), &acc_id, "owner"),
                &later,
            )
            .is_err(),
            "round {round}: token racing with kill switch activation must never be consumable"
        );
    }
}

/// P15-01-FIX Criterion 3 (A3): SIGKILL after `SUBMITTED` blocks issue and consume on the
/// affected account across processes while other accounts remain unaffected; startup recovery
/// is idempotent and reconciliation unblocks the account.
#[test]
fn p1501_fix_a3_submitted_blocks_cross_process_sigkill_and_recovery() {
    use aiges_domain::{
        OrderEventKind, OrderLifecycleState, REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
        REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT, REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT,
    };
    use std::io::{BufRead, BufReader};

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("a3-sigkill.sqlite");
    let clock = FixedClock::new(base_time());

    // Prepare DB and one pre-issued token on acc-a to test consume blocking after SIGKILL.
    {
        let mut s = SqliteMarketStore::open(&db_path).unwrap();
        s.seed_ready_entry_safety_for_test("acc-a", &clock).unwrap();
        s.seed_ready_entry_safety_for_test("acc-b", &clock).unwrap();
        s.issue_authorization_token(&make_issue_req("tok-a-waiting", "acc-a", 120), &clock)
            .unwrap();
        s.issue_authorization_token(&make_issue_req("tok-b-ok", "acc-b", 120), &clock)
            .unwrap();
    }

    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(&exe)
        .args(["--exact", "poc_worker_child", "--nocapture"])
        .env("AIGES_P1501_CHILD_MODE", "submit_and_hang")
        .env("AIGES_P1501_DB", &db_path)
        .env("AIGES_P1501_ORDER_ID", "ord-sigkill")
        .env("AIGES_P1501_TOKEN_ID", "tok-sigkill")
        .env("AIGES_P1501_ACCOUNT_ID", "acc-a")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut saw_commit = false;
    while reader.read_line(&mut line).unwrap() > 0 {
        if line.contains("SUBMITTED_COMMITTED:ord-sigkill") {
            saw_commit = true;
            break;
        }
        line.clear();
    }
    assert!(saw_commit, "child never reported SUBMITTED_COMMITTED");
    child.kill().unwrap();
    let _ = child.wait();

    // New process / store sees SUBMITTED order -> blocks issue AND consume for acc-a only.
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    assert_eq!(
        store.count_blocking_orders_for_account("acc-a").unwrap(),
        (1, 0)
    );
    assert_eq!(
        store.count_blocking_orders_for_account("acc-b").unwrap(),
        (0, 0)
    );

    let err_issue = store
        .issue_authorization_token(&make_issue_req("tok-a-after", "acc-a", 60), &clock)
        .unwrap_err();
    assert!(err_issue
        .to_string()
        .contains(REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT));
    let err_consume = store
        .consume_authorization_token(
            &make_consume_req("tok-a-waiting", "cons-a-waiting", "acc-a", "owner"),
            &clock,
        )
        .unwrap_err();
    assert!(err_consume
        .to_string()
        .contains(REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT));

    // acc-b is unaffected.
    store
        .consume_authorization_token(
            &make_consume_req("tok-b-ok", "cons-b-ok", "acc-b", "owner"),
            &clock,
        )
        .unwrap();

    // Startup recovery converts SUBMITTED -> UNKNOWN once, second call is idempotent no-op.
    let rec1 = store
        .recover_submitted_orders_on_startup("engine restarted after crash", "engine", &clock)
        .unwrap();
    assert_eq!(rec1.len(), 1);
    assert_eq!(rec1[0].order_id, "ord-sigkill");
    assert_eq!(rec1[0].from_state, Some(OrderLifecycleState::Submitted));
    assert_eq!(rec1[0].to_state, OrderLifecycleState::Unknown);
    assert_eq!(
        rec1[0].reason_code,
        REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN
    );
    let rec2 = store
        .recover_submitted_orders_on_startup("engine restarted again", "engine", &clock)
        .unwrap();
    assert!(rec2.is_empty(), "startup recovery must be idempotent");
    assert_eq!(
        store.count_blocking_orders_for_account("acc-a").unwrap(),
        (0, 1)
    );

    // UNKNOWN still blocks acc-a until RECONCILIATION.
    let err_unk = store
        .consume_authorization_token(
            &make_consume_req("tok-a-waiting", "cons-a-waiting-2", "acc-a", "owner"),
            &clock,
        )
        .unwrap_err();
    assert!(err_unk
        .to_string()
        .contains(REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT));

    store
        .record_order_event(
            "ord-sigkill",
            OrderLifecycleState::Cancelled,
            OrderEventKind::Reconciliation,
            None,
            "broker_absent",
            "verified absent at broker",
            "reconciler",
            &clock,
        )
        .unwrap();
    assert_eq!(
        store.count_blocking_orders_for_account("acc-a").unwrap(),
        (0, 0)
    );
    store
        .consume_authorization_token(
            &make_consume_req("tok-a-waiting", "cons-a-waiting-3", "acc-a", "owner"),
            &clock,
        )
        .unwrap();
}

/// P15-01-FIX Criterion 4 (A4): all 9 bound fields must match between order and consumption,
/// one token authorizes at most one order, and atomic consume+authorize leaves zero orphan
/// consumptions on failure.
#[test]
fn p1501_fix_a4_authorize_field_match_single_order_and_atomic() {
    use aiges_domain::{
        NewOrderRequest, OrderEventKind, OrderLifecycleState, REASON_ACCOUNT_MISMATCH,
        REASON_DIRECTION_MISMATCH, REASON_PRICE_WORSE_THAN_BOUND, REASON_REQUEST_HASH_MISMATCH,
        REASON_STOP_LOSS_MISMATCH, REASON_SYMBOL_MISMATCH, REASON_TOKEN_ALREADY_BOUND_TO_ORDER,
        REASON_VERDICT_HASH_MISMATCH, REASON_VOLUME_EXCEEDS_BOUND, REASON_WARNINGS_HASH_MISMATCH,
    };

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("a4.sqlite");
    let mut store = SqliteMarketStore::open(&db_path).unwrap();
    let clock = FixedClock::new(base_time());

    store
        .seed_ready_entry_safety_for_test("acc-a4", &clock)
        .unwrap();
    store
        .issue_authorization_token(&make_issue_req("tok-a4-1", "acc-a4", 120), &clock)
        .unwrap();
    store
        .consume_authorization_token(
            &make_consume_req("tok-a4-1", "cons-a4-1", "acc-a4", "owner"),
            &clock,
        )
        .unwrap();

    type OrderMutate = (&'static str, Box<dyn FnOnce(&mut NewOrderRequest)>);
    let cases: Vec<OrderMutate> = vec![
        (
            REASON_REQUEST_HASH_MISMATCH,
            Box::new(|o| o.request_hash_sha256 = "9".repeat(64)),
        ),
        (
            REASON_ACCOUNT_MISMATCH,
            Box::new(|o| o.account_id = "acc-other".into()),
        ),
        (
            REASON_SYMBOL_MISMATCH,
            Box::new(|o| o.symbol = "GBPUSD".into()),
        ),
        (
            REASON_DIRECTION_MISMATCH,
            Box::new(|o| o.direction = OrderDirection::Short),
        ),
        (
            REASON_VOLUME_EXCEEDS_BOUND,
            Box::new(|o| o.requested_volume = dec!(0.40)),
        ),
        (
            REASON_PRICE_WORSE_THAN_BOUND,
            Box::new(|o| o.worst_price = dec!(1.1060)),
        ),
        (
            REASON_STOP_LOSS_MISMATCH,
            Box::new(|o| o.stop_loss = dec!(1.0940)),
        ),
        (
            REASON_VERDICT_HASH_MISMATCH,
            Box::new(|o| o.verdict_hash_sha256 = "8".repeat(64)),
        ),
        (
            REASON_WARNINGS_HASH_MISMATCH,
            Box::new(|o| o.warnings_hash_sha256 = "7".repeat(64)),
        ),
    ];

    for (idx, (expected, mutate)) in cases.into_iter().enumerate() {
        let oid = format!("ord-bad-{idx}");
        let mut req = make_order_req(&oid, "acc-a4");
        mutate(&mut req);
        store.create_order_request(&req, &clock).unwrap();
        let err = store
            .record_order_event(
                &oid,
                OrderLifecycleState::Authorized,
                OrderEventKind::Transition,
                Some("tok-a4-1"),
                "auth",
                "mismatch check",
                "engine",
                &clock,
            )
            .expect_err("order mismatching consumed token must be rejected");
        assert!(
            err.to_string().contains(expected),
            "case {idx}: expected {expected}, got: {err}"
        );
    }

    // Matching order succeeds once.
    store
        .create_order_request(&make_order_req("ord-ok-1", "acc-a4"), &clock)
        .unwrap();
    store
        .record_order_event(
            "ord-ok-1",
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            Some("tok-a4-1"),
            "auth",
            "matched",
            "engine",
            &clock,
        )
        .unwrap();

    // Second identical order trying the SAME consumed token MUST fail.
    store
        .create_order_request(&make_order_req("ord-ok-2", "acc-a4"), &clock)
        .unwrap();
    let err = store
        .record_order_event(
            "ord-ok-2",
            OrderLifecycleState::Authorized,
            OrderEventKind::Transition,
            Some("tok-a4-1"),
            "auth",
            "double bind",
            "engine",
            &clock,
        )
        .expect_err("same token must not authorize two orders");
    assert!(
        err.to_string()
            .contains(REASON_TOKEN_ALREADY_BOUND_TO_ORDER),
        "expected {REASON_TOKEN_ALREADY_BOUND_TO_ORDER}, got: {err}"
    );

    // Atomic consume + authorize: failure on non-matching order leaves 0 orphan consumptions.
    store
        .issue_authorization_token(&make_issue_req("tok-atom-bad", "acc-a4", 60), &clock)
        .unwrap();
    let mut mismatch_order = make_order_req("ord-atom-mismatch", "acc-a4");
    mismatch_order.symbol = "USDJPY".into();
    store.create_order_request(&mismatch_order, &clock).unwrap();
    assert!(store
        .consume_authorization_token_and_authorize_order(
            &make_consume_req("tok-atom-bad", "cons-atom-bad", "acc-a4", "owner"),
            "ord-atom-mismatch",
            "auth",
            "must rollback",
            &clock,
        )
        .is_err());
    assert_eq!(
        store.count_token_consumptions("tok-atom-bad").unwrap(),
        0,
        "failed atomic consume+authorize must leave zero orphan consumptions"
    );

    // Atomic consume + authorize happy path commits both together.
    store
        .create_order_request(&make_order_req("ord-atom-ok", "acc-a4"), &clock)
        .unwrap();
    let (proof, ev) = store
        .consume_authorization_token_and_authorize_order(
            &make_consume_req("tok-atom-bad", "cons-atom-ok", "acc-a4", "owner"),
            "ord-atom-ok",
            "auth",
            "atomic ok",
            &clock,
        )
        .unwrap();
    assert_eq!(proof.token_id(), "tok-atom-bad");
    assert_eq!(ev.to_state, OrderLifecycleState::Authorized);
    assert_eq!(store.count_token_consumptions("tok-atom-bad").unwrap(), 1);
    assert_eq!(
        store.current_order_state("ord-atom-ok").unwrap(),
        Some(OrderLifecycleState::Authorized)
    );
}

/// P15-01-FIX Criterion 5 (A1): source guard passes on real workspace and rejects any new
/// unauthorized reference to the proof mint constructor or internal feature flag.
#[test]
fn p1501_fix_a1_source_guard_and_db_enforcement() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    audit_proof_mint_boundaries(ws_root).expect("real workspace must have zero mint violations");

    // Temp workspace with unauthorized reference MUST fail.
    let tmp = TempDir::new().unwrap();
    let bad_dir = tmp.path().join("apps").join("demo").join("src");
    std::fs::create_dir_all(&bad_dir).unwrap();
    let bad_rs = bad_dir.join("main.rs");
    let sym_seal = concat!("seal_after_", "storage_commit");
    std::fs::write(&bad_rs, format!("fn bad() {{ let _ = {sym_seal}; }}\n")).unwrap();
    let violations = audit_proof_mint_boundaries(tmp.path())
        .expect_err("source guard must fail on unauthorized caller");
    assert!(
        violations
            .iter()
            .any(|v| v.contains("apps/demo/src/main.rs")),
        "expected apps/demo/src/main.rs violation, got: {violations:?}"
    );
}
