//! Demo order probe for the Exness execution adapter (`P21-01`, tests 1–8 and 10 of `HASIL.md`).
//!
//! Runs against an Exness DEMO account only (the adapter verifies `is_demo=true` at creation and
//! before every position open). Requires the explicit argument `--kirim-order-demo`; without it
//! the program exits non-zero before reading credentials or touching the network.
//!
//! Credentials are read from environment variables (`EXN_DEMO_API_KEY`,
//! `EXN_DEMO_PRIVATE_KEY`, `EXN_DEMO_ACCOUNT_ID`, `EXN_DISCOVERY_BASE_URL`). This program never
//! reads `~/.config/aiges` and never prints the account number, API key, or signatures; only the
//! masked account id (`***NNNN`) is shown.
//!
//! Every position opened by this probe (not present in the baseline snapshot) is closed in the
//! cleanup phase even when an earlier step fails.
//!
//! Compiled with `--features test-support` (the manifest marks this example as
//! `required-features = ["test-support"]`). P21-01 only writes and compiles this file; it is NOT
//! run by the batch.

use std::collections::{HashMap, HashSet};
use std::process;
use std::time::Duration;

use aiges_data::providers::exness::ExnessCredentials;
use aiges_execution::exness::ExnessExecutionAdapter;
use aiges_execution::probe_cleanup::{cleanup_exit_status, cleanup_opened_positions};
use aiges_execution::{
    ExecutionAdapter, MutationOutcome, OpenPositionRequest, OperationState, OperationStatus,
    OrderAmendment, OrderAuthorizationProof, OrderSnapshot, OrderState, OrderType,
    PositionSnapshot, PositionState, Side, TradingSnapshot,
};

fn probe_test_proof(req: &OpenPositionRequest) -> OrderAuthorizationProof {
    let now = chrono::Utc::now();
    let h = "0".repeat(64);
    let dir = match req.side() {
        Side::Buy => aiges_domain::OrderDirection::Long,
        Side::Sell => aiges_domain::OrderDirection::Short,
    };
    let token = aiges_domain::IssuedAuthorizationToken {
        token_id: "tok-probe".to_string(),
        request_hash_sha256: h.clone(),
        account_id: "acc-demo-probe".to_string(),
        symbol: req.instrument().to_string(),
        direction: dir,
        max_volume: req.volume(),
        worst_price: req.reference_price(),
        stop_loss: req.stop_loss_price(),
        origin: aiges_domain::AuthorizationOrigin::Manual,
        verdict_hash_sha256: h.clone(),
        warnings_hash_sha256: h.clone(),
        actor: "probe".to_string(),
        issued_at: now,
        expires_at: now + chrono::Duration::seconds(60),
        issued_after_ks_event_seq: 0,
    };
    let consume = aiges_domain::ConsumeAuthorizationTokenRequest {
        token_id: "tok-probe".to_string(),
        consumption_id: "cons-probe".to_string(),
        request_hash_sha256: h.clone(),
        account_id: "acc-demo-probe".to_string(),
        symbol: req.instrument().to_string(),
        direction: dir,
        requested_volume: req.volume(),
        requested_price: req.reference_price(),
        requested_stop_loss: req.stop_loss_price(),
        origin: aiges_domain::AuthorizationOrigin::Manual,
        verdict_hash_sha256: h.clone(),
        warnings_hash_sha256: h,
        actor: "probe".to_string(),
    };
    OrderAuthorizationProof::mint_for_test(&token, &consume, now).expect("probe test proof")
}
use rust_decimal::Decimal;

const INSTRUMENT: &str = "EURUSD";
const OPEN_VOLUME: Decimal = Decimal::from_parts(1, 0, 0, false, 2); // 0.01
const DOUBLE_VOLUME: Decimal = Decimal::from_parts(2, 0, 0, false, 2); // 0.02
const INVALID_STEP_VOLUME: Decimal = Decimal::from_parts(5, 0, 0, false, 3); // 0.005
const FIVE_PIPS: Decimal = Decimal::from_parts(5, 0, 0, false, 4); // 0.0005
const TEN_PIPS: Decimal = Decimal::from_parts(10, 0, 0, false, 4); // 0.0010
const POLL_ATTEMPTS: usize = 30;
const POLL_INTERVAL: Duration = Duration::from_millis(500);

struct StepResult {
    name: &'static str,
    ok: bool,
    detail: String,
}

impl StepResult {
    fn pass(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            ok: true,
            detail: detail.into(),
        }
    }

    fn fail(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            ok: false,
            detail: detail.into(),
        }
    }
}

struct OpenState {
    request: OpenPositionRequest,
    position_id: String,
    operation_id: String,
    sl_order_id: Option<String>,
    sl_price: Option<Decimal>,
}

fn main() {
    if !std::env::args().any(|arg| arg == "--kirim-order-demo") {
        eprintln!(
            "usage: exness_demo_order_probe --kirim-order-demo\n\
             Refusing to run: --kirim-order-demo is mandatory for any demo order probe."
        );
        process::exit(2);
    }

    let credentials = match load_credentials_from_env() {
        Ok(creds) => creds,
        Err(err) => {
            eprintln!("credential error: {err}");
            process::exit(2);
        }
    };

    let adapter = match ExnessExecutionAdapter::new("acc-demo-probe", credentials) {
        Ok(adapter) => adapter,
        Err(err) => {
            eprintln!("adapter creation rejected: {err}");
            process::exit(2);
        }
    };

    let run_id = format!("p2101probe{}", chrono::Utc::now().timestamp());

    let baseline_ids: HashSet<String> = match adapter.snapshot() {
        Ok(snapshot) => snapshot
            .positions
            .iter()
            .map(|p| p.position_id.clone())
            .collect(),
        Err(err) => {
            eprintln!("baseline snapshot failed: {err}");
            process::exit(2);
        }
    };

    println!(
        "P21-01 demo order probe (instrument={INSTRUMENT}, volume={OPEN_VOLUME}, account={})",
        adapter.masked_account_id()
    );

    let results = run_probe(&adapter, &run_id, &baseline_ids);
    let cleanup_result = cleanup_opened_positions(&adapter, &baseline_ids, &run_id);
    let (cleanup_code, cleanup_line) = cleanup_exit_status(&cleanup_result);

    for result in &results {
        println!(
            "[{}] {}: {}",
            if result.ok { "PASS" } else { "FAIL" },
            result.name,
            result.detail
        );
    }
    if let Ok(report) = &cleanup_result {
        for note in &report.notes {
            println!("[CLEANUP] {note}");
        }
    }

    if let Some(line) = cleanup_line {
        eprintln!("{line}");
        process::exit(cleanup_code);
    }

    let failed = results.iter().filter(|r| !r.ok).count();
    if failed > 0 {
        eprintln!("probe finished with {failed} failed step(s)");
        process::exit(1);
    }
    println!("probe finished: all steps passed");
}

fn load_credentials_from_env() -> Result<ExnessCredentials, String> {
    let mut map = HashMap::new();
    for key in [
        "EXN_DEMO_API_KEY",
        "EXN_DEMO_PRIVATE_KEY",
        "EXN_DEMO_ACCOUNT_ID",
        "EXN_DISCOVERY_BASE_URL",
    ] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                map.insert(key.to_string(), value);
            }
        }
    }
    ExnessCredentials::from_map(&map).map_err(|err| err.to_string())
}

fn run_probe(
    adapter: &ExnessExecutionAdapter,
    run_id: &str,
    baseline_ids: &HashSet<String>,
) -> Vec<StepResult> {
    let mut results = Vec::new();

    let key_open = format!("{run_id}-open");
    let key_modify = format!("{run_id}-modify");
    let key_remove_sl = format!("{run_id}-removesl");
    let key_bad_volume = format!("{run_id}-badvol");
    let key_partial = format!("{run_id}-partial");
    let key_full = format!("{run_id}-full");

    let (step1, state) = step1_open(adapter, &key_open, baseline_ids);
    results.push(step1);

    let Some(state) = state else {
        for name in [
            "test 2 (same idempotency key returns original operation_id)",
            "test 3 (same key different volume rejected)",
            "test 4 (PATCH SL moved 10 pips further)",
            "test 5 (PATCH SL null removes SL)",
            "test 6 (DELETE partial volume below step rejected)",
            "test 7 (DELETE partial valid volume)",
            "test 8 (DELETE without volume full close)",
        ] {
            results.push(StepResult::fail(
                name,
                "not run: test 1 did not produce an open position",
            ));
        }
        results.push(step10_limits(adapter));
        return results;
    };

    results.push(step2_same_key(adapter, &key_open, &state, baseline_ids));
    results.push(step3_same_key_different_volume(
        adapter,
        &key_open,
        &state,
        baseline_ids,
    ));

    let (step4, state) = step4_move_sl(adapter, &key_modify, &state);
    results.push(step4);
    results.push(step5_remove_sl(adapter, &key_remove_sl, &state));
    results.push(step6_invalid_step(adapter, &state, &key_bad_volume));
    results.push(step7_partial_close(adapter, &state, &key_partial));
    results.push(step8_full_close(adapter, &state, &key_full));
    results.push(step10_limits(adapter));
    results
}

fn step1_open(
    adapter: &ExnessExecutionAdapter,
    key_open: &str,
    baseline_ids: &HashSet<String>,
) -> (StepResult, Option<OpenState>) {
    const NAME: &str = "test 1 (POST open EURUSD 0.01 buy with SL 5 pips below ask, no TP)";

    let constraints = match adapter.instrument_constraints(INSTRUMENT) {
        Ok(c) => c,
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("conditions error: {err}")),
                None,
            )
        }
    };
    let (_bid, ask) = match adapter.latest_bid_ask(INSTRUMENT) {
        Ok(q) => q,
        Err(err) => return (StepResult::fail(NAME, format!("quote error: {err}")), None),
    };
    let stop_loss = ask - FIVE_PIPS;
    let request = OpenPositionRequest::new(
        INSTRUMENT,
        Side::Buy,
        OPEN_VOLUME,
        stop_loss,
        ask,
        constraints,
    );

    let outcome = match adapter.open_position(request.clone(), probe_test_proof(&request), key_open)
    {
        Ok(outcome) => outcome,
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("request error: {err}")),
                None,
            )
        }
    };

    let operation_id = match &outcome {
        MutationOutcome::Accepted { operation_id, .. } => operation_id.clone(),
        other => {
            return (
                StepResult::fail(
                    NAME,
                    format!("expected Accepted, got {}", describe_outcome(other)),
                ),
                None,
            )
        }
    };

    match await_operation(adapter, &operation_id) {
        Ok(status) if status.status == OperationState::Confirmed => {}
        Ok(status) => {
            return (
                StepResult::fail(
                    NAME,
                    format!("operation not confirmed: {}", op_summary(&status)),
                ),
                None,
            )
        }
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("operation status error: {err}")),
                None,
            )
        }
    }

    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("snapshot error: {err}")),
                None,
            )
        }
    };
    let Some(position) = snapshot.positions.iter().find(|p| {
        p.state == PositionState::Open
            && p.instrument == INSTRUMENT
            && !baseline_ids.contains(&p.position_id)
    }) else {
        return (
            StepResult::fail(
                NAME,
                "operation confirmed but no new open position in snapshot",
            ),
            None,
        );
    };

    let sltp_order = find_sltp_order(&snapshot, &position.position_id);
    let (sl_order_id, sl_price) = match sltp_order {
        Some(order) => match order.stop_loss_price {
            Some(price) => (Some(order.order_id.clone()), Some(price)),
            None => (Some(order.order_id.clone()), None),
        },
        None => (None, None),
    };

    let detail = format!(
        "Accepted operation_id={operation_id}; confirmed; position_id={} volume={} SL={:?}",
        position.position_id, position.volume, sl_price
    );

    if sl_price.is_some() {
        (
            StepResult::pass(NAME, detail),
            Some(OpenState {
                request,
                position_id: position.position_id.clone(),
                operation_id,
                sl_order_id,
                sl_price,
            }),
        )
    } else {
        (
            StepResult::fail(
                NAME,
                format!("{detail}; position open WITHOUT stop loss in snapshot"),
            ),
            Some(OpenState {
                request,
                position_id: position.position_id.clone(),
                operation_id,
                sl_order_id,
                sl_price,
            }),
        )
    }
}

fn step2_same_key(
    adapter: &ExnessExecutionAdapter,
    key_open: &str,
    state: &OpenState,
    baseline_ids: &HashSet<String>,
) -> StepResult {
    const NAME: &str = "test 2 (same idempotency key returns original operation_id)";
    let outcome = match adapter.open_position(
        state.request.clone(),
        probe_test_proof(&state.request),
        key_open,
    ) {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let same_operation = match &outcome {
        MutationOutcome::Accepted { operation_id, .. } => operation_id == &state.operation_id,
        _ => false,
    };
    let open_after = match open_positions_not_in_baseline(adapter, baseline_ids) {
        Ok(n) => n,
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let detail = format!(
        "outcome={}; open new positions={open_after}",
        describe_outcome(&outcome)
    );
    if same_operation && open_after == 1 {
        StepResult::pass(NAME, detail)
    } else {
        StepResult::fail(
            NAME,
            format!("{detail}; expected same operation_id and no duplicate position"),
        )
    }
}

fn step3_same_key_different_volume(
    adapter: &ExnessExecutionAdapter,
    key_open: &str,
    state: &OpenState,
    baseline_ids: &HashSet<String>,
) -> StepResult {
    const NAME: &str = "test 3 (same key different volume rejected)";
    let request = OpenPositionRequest::new(
        state.request.instrument(),
        state.request.side(),
        DOUBLE_VOLUME,
        state.request.stop_loss_price(),
        state.request.reference_price(),
        state.request.constraints(),
    );
    let outcome = match adapter.open_position(request.clone(), probe_test_proof(&request), key_open)
    {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let open_after = match open_positions_not_in_baseline(adapter, baseline_ids) {
        Ok(n) => n,
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let detail = format!(
        "outcome={}; open new positions={open_after}",
        describe_outcome(&outcome)
    );
    let rejected = matches!(outcome, MutationOutcome::Rejected { .. });
    if rejected && open_after == 1 {
        StepResult::pass(NAME, detail)
    } else {
        StepResult::fail(
            NAME,
            format!("{detail}; expected Rejected and no new position"),
        )
    }
}

fn step4_move_sl(
    adapter: &ExnessExecutionAdapter,
    key: &str,
    state: &OpenState,
) -> (StepResult, OpenState) {
    const NAME: &str = "test 4 (PATCH SL moved 10 pips further)";
    let clone_state = || OpenState {
        request: state.request.clone(),
        position_id: state.position_id.clone(),
        operation_id: state.operation_id.clone(),
        sl_order_id: state.sl_order_id.clone(),
        sl_price: state.sl_price,
    };
    let Some(order_id) = state.sl_order_id.as_deref() else {
        return (
            StepResult::fail(NAME, "no sltp order found for the opened position"),
            clone_state(),
        );
    };
    let Some(current_sl) = state.sl_price else {
        return (
            StepResult::fail(NAME, "sltp order has no stop_loss_price"),
            clone_state(),
        );
    };
    let new_sl = current_sl - TEN_PIPS;
    let outcome = match adapter.amend_for_test(
        order_id,
        OrderAmendment::set_stop_loss(new_sl),
        probe_test_proof(&state.request),
        key,
    ) {
        Ok(outcome) => outcome,
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("request error: {err}")),
                clone_state(),
            )
        }
    };
    let operation_id = match &outcome {
        MutationOutcome::Accepted { operation_id, .. } => operation_id.clone(),
        other => {
            return (
                StepResult::fail(
                    NAME,
                    format!("expected Accepted, got {}", describe_outcome(other)),
                ),
                clone_state(),
            )
        }
    };
    match await_operation(adapter, &operation_id) {
        Ok(status) if status.status == OperationState::Confirmed => {}
        Ok(status) => {
            return (
                StepResult::fail(
                    NAME,
                    format!("operation not confirmed: {}", op_summary(&status)),
                ),
                clone_state(),
            )
        }
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("operation status error: {err}")),
                clone_state(),
            )
        }
    }
    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => {
            return (
                StepResult::fail(NAME, format!("snapshot error: {err}")),
                clone_state(),
            )
        }
    };
    let observed_sl = snapshot
        .orders
        .iter()
        .find(|o| o.order_id == order_id)
        .and_then(|o| o.stop_loss_price);
    let detail = format!(
        "Accepted operation_id={operation_id}; confirmed; order_id={order_id} SL {:?} -> {:?}",
        current_sl, observed_sl
    );
    let mut updated = clone_state();
    if observed_sl == Some(new_sl) {
        updated.sl_price = Some(new_sl);
        (StepResult::pass(NAME, detail), updated)
    } else {
        (StepResult::fail(NAME, detail), updated)
    }
}

fn step5_remove_sl(adapter: &ExnessExecutionAdapter, key: &str, state: &OpenState) -> StepResult {
    const NAME: &str = "test 5 (PATCH SL null removes SL)";
    let Some(order_id) = state.sl_order_id.as_deref() else {
        return StepResult::fail(NAME, "no sltp order found for the opened position");
    };
    let outcome = match adapter.amend_for_test(
        order_id,
        OrderAmendment::remove_stop_loss(),
        probe_test_proof(&state.request),
        key,
    ) {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let operation_id = match &outcome {
        MutationOutcome::Accepted { operation_id, .. } => operation_id.clone(),
        other => {
            return StepResult::fail(
                NAME,
                format!("expected Accepted, got {}", describe_outcome(other)),
            )
        }
    };
    match await_operation(adapter, &operation_id) {
        Ok(status) if status.status == OperationState::Confirmed => {}
        Ok(status) => {
            return StepResult::fail(
                NAME,
                format!("operation not confirmed: {}", op_summary(&status)),
            )
        }
        Err(err) => return StepResult::fail(NAME, format!("operation status error: {err}")),
    }
    let snapshot = match adapter.snapshot() {
        Ok(s) => s,
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let order = snapshot.orders.iter().find(|o| o.order_id == order_id);
    let still_has_sl = order
        .map(|o| o.stop_loss_price.is_some() && o.state == OrderState::Placed)
        .unwrap_or(false);
    let detail = format!(
        "Accepted operation_id={operation_id}; confirmed; order_id={order_id} still_has_sl={still_has_sl}"
    );
    if still_has_sl {
        StepResult::fail(NAME, detail)
    } else {
        StepResult::pass(NAME, detail)
    }
}

fn step6_invalid_step(
    adapter: &ExnessExecutionAdapter,
    state: &OpenState,
    key: &str,
) -> StepResult {
    const NAME: &str = "test 6 (DELETE partial volume below step rejected)";
    let outcome = match adapter.close_position(&state.position_id, Some(INVALID_STEP_VOLUME), key) {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let rejected = match &outcome {
        MutationOutcome::Rejected { .. } => true,
        MutationOutcome::Accepted { operation_id, .. } => {
            match await_operation(adapter, operation_id) {
                Ok(status) => status.status != OperationState::Confirmed,
                Err(err) => {
                    return StepResult::fail(
                        NAME,
                        format!(
                            "Accepted operation_id={operation_id}; operation status error: {err}"
                        ),
                    )
                }
            }
        }
        MutationOutcome::Unknown { .. } => false,
    };
    let position_unchanged = match find_position(adapter, &state.position_id) {
        Ok(Some(pos)) => pos.state == PositionState::Open && pos.volume == OPEN_VOLUME,
        Ok(None) => false,
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let detail = format!(
        "outcome={}; rejected={rejected}; position_unchanged={position_unchanged}",
        describe_outcome(&outcome)
    );
    if rejected && position_unchanged {
        StepResult::pass(NAME, detail)
    } else {
        StepResult::fail(NAME, detail)
    }
}

fn step7_partial_close(
    adapter: &ExnessExecutionAdapter,
    state: &OpenState,
    key: &str,
) -> StepResult {
    const NAME: &str = "test 7 (DELETE partial valid volume)";
    let outcome = match adapter.close_position(&state.position_id, Some(OPEN_VOLUME), key) {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let operation_id = match &outcome {
        MutationOutcome::Accepted { operation_id, .. } => operation_id.clone(),
        other => {
            return StepResult::fail(
                NAME,
                format!("expected Accepted, got {}", describe_outcome(other)),
            )
        }
    };
    match await_operation(adapter, &operation_id) {
        Ok(status) if status.status == OperationState::Confirmed => {}
        Ok(status) => {
            return StepResult::fail(
                NAME,
                format!("operation not confirmed: {}", op_summary(&status)),
            )
        }
        Err(err) => return StepResult::fail(NAME, format!("operation status error: {err}")),
    }
    let position = match find_position(adapter, &state.position_id) {
        Ok(pos) => pos,
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let remaining = position.as_ref().map(|p| (p.state, p.volume));
    let reduced = match &position {
        None => true,
        Some(p) => p.state == PositionState::Closed || p.volume < OPEN_VOLUME,
    };
    let detail =
        format!("Accepted operation_id={operation_id}; confirmed; remaining={remaining:?}");
    if reduced {
        StepResult::pass(NAME, detail)
    } else {
        StepResult::fail(NAME, detail)
    }
}

fn step8_full_close(adapter: &ExnessExecutionAdapter, state: &OpenState, key: &str) -> StepResult {
    const NAME: &str = "test 8 (DELETE without volume full close)";
    let open_before = match find_position(adapter, &state.position_id) {
        Ok(pos) => pos.map(|p| p.state == PositionState::Open).unwrap_or(false),
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let outcome = match adapter.close_position(&state.position_id, None, key) {
        Ok(outcome) => outcome,
        Err(err) => return StepResult::fail(NAME, format!("request error: {err}")),
    };
    let outcome_note = describe_outcome(&outcome);
    if open_before {
        let operation_id = match &outcome {
            MutationOutcome::Accepted { operation_id, .. } => operation_id.clone(),
            _ => return StepResult::fail(NAME, format!("expected Accepted, got {outcome_note}")),
        };
        match await_operation(adapter, &operation_id) {
            Ok(status) if status.status == OperationState::Confirmed => {}
            Ok(status) => {
                return StepResult::fail(
                    NAME,
                    format!("operation not confirmed: {}", op_summary(&status)),
                )
            }
            Err(err) => return StepResult::fail(NAME, format!("operation status error: {err}")),
        }
    }
    let still_open = match find_position(adapter, &state.position_id) {
        Ok(pos) => pos.map(|p| p.state == PositionState::Open).unwrap_or(false),
        Err(err) => return StepResult::fail(NAME, format!("snapshot error: {err}")),
    };
    let detail = if open_before {
        format!("outcome={outcome_note}; position still open={still_open}")
    } else {
        format!(
            "position already closed by test 7; DELETE without volume outcome={outcome_note}; \
             position still open={still_open}"
        )
    };
    if !still_open {
        StepResult::pass(NAME, detail)
    } else {
        StepResult::fail(NAME, detail)
    }
}

fn step10_limits(adapter: &ExnessExecutionAdapter) -> StepResult {
    const NAME: &str = "test 10 (GET limits exposes global_account_rate.limit and window_seconds)";
    let limits = match adapter.limits() {
        Ok(value) => value,
        Err(err) => return StepResult::fail(NAME, format!("limits error: {err}")),
    };
    // Live responses wrap the body in an outer `limits` object (`F-32`).
    let global = limits
        .get("limits")
        .unwrap_or(&limits)
        .get("rest")
        .and_then(|rest| rest.get("global_account_rate"));
    let limit = global.and_then(|g| g.get("limit")).and_then(|v| v.as_u64());
    let window = global
        .and_then(|g| g.get("window_seconds"))
        .and_then(|v| v.as_u64());
    match (limit, window) {
        (Some(limit), Some(window)) => StepResult::pass(
            NAME,
            format!("global_account_rate limit={limit} window_seconds={window}"),
        ),
        _ => StepResult::fail(
            NAME,
            "global_account_rate.limit or window_seconds missing/non-numeric",
        ),
    }
}

fn await_operation(
    adapter: &ExnessExecutionAdapter,
    operation_id: &str,
) -> Result<OperationStatus, String> {
    for attempt in 0..POLL_ATTEMPTS {
        let status = adapter
            .operation_status(operation_id)
            .map_err(|err| err.to_string())?;
        if status.status != OperationState::Pending {
            return Ok(status);
        }
        if attempt + 1 < POLL_ATTEMPTS {
            std::thread::sleep(POLL_INTERVAL);
        }
    }
    Err(format!(
        "operation_id={operation_id} still pending after {POLL_ATTEMPTS} polls"
    ))
}

fn find_position(
    adapter: &ExnessExecutionAdapter,
    position_id: &str,
) -> Result<Option<PositionSnapshot>, String> {
    let snapshot = adapter.snapshot().map_err(|err| err.to_string())?;
    Ok(snapshot
        .positions
        .iter()
        .find(|p| p.position_id == position_id)
        .cloned())
}

fn find_sltp_order<'a>(
    snapshot: &'a TradingSnapshot,
    position_id: &str,
) -> Option<&'a OrderSnapshot> {
    snapshot.orders.iter().find(|o| {
        o.position_id.as_deref() == Some(position_id)
            && o.state == OrderState::Placed
            && (o.order_type == OrderType::Sltp || o.stop_loss_price.is_some())
    })
}

fn open_positions_not_in_baseline(
    adapter: &ExnessExecutionAdapter,
    baseline_ids: &HashSet<String>,
) -> Result<usize, String> {
    let snapshot = adapter.snapshot().map_err(|err| err.to_string())?;
    Ok(snapshot
        .positions
        .iter()
        .filter(|p| p.state == PositionState::Open && !baseline_ids.contains(&p.position_id))
        .count())
}

fn describe_outcome(outcome: &MutationOutcome) -> String {
    match outcome {
        MutationOutcome::Accepted {
            operation_id,
            client_request_id,
        } => {
            format!("Accepted(operation_id={operation_id}, client_request_id={client_request_id})")
        }
        MutationOutcome::Rejected { code, message } => {
            format!("Rejected(code={code}, message={message})")
        }
        MutationOutcome::Unknown { reason } => format!("Unknown(reason={reason})"),
    }
}

fn op_summary(status: &OperationStatus) -> String {
    format!(
        "status={:?} error_code={:?}",
        status.status, status.error_code
    )
}
