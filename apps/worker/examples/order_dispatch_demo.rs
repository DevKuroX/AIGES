//! Demo contract check for the order dispatcher (`P21-02`, `FR-BOT-22`): the real
//! `submit_manual_order` / `close_manual_position` / reconciliation path against an Exness DEMO
//! account, one minimum-size position at a time.
//!
//! Refuses to run without `--kirim-order-demo`. The adapter verifies `is_demo=true` at creation and
//! before every open. Credentials come from the environment and are never printed. The database is
//! temporary. Every position opened here is closed at the end.

use std::collections::{HashMap, HashSet};
use std::process;
use std::time::Duration;

use aiges_data::providers::exness::ExnessCredentials;
use aiges_domain::{
    AuthorizationOrigin, Clock, ConsumeAuthorizationTokenRequest, DrawdownLimits,
    IssueAuthorizationTokenRequest, KillSwitchScope, KillSwitchTriggerSource, NewOrderRequest,
    OrderDirection, PositionCloseRequest, ProtectionStatus,
};
use aiges_execution::exness::{ExnessExecutionAdapter, InstrumentConstraints};
use aiges_execution::probe_cleanup::{cleanup_exit_status, cleanup_opened_positions};
use aiges_execution::{ExecutionAdapter, OpenPositionRequest, PositionState, Side};
use aiges_storage::SqliteMarketStore;
use aiges_worker::account_safety::run_reconciliation_cycle;
use aiges_worker::clock::SystemClock;
use aiges_worker::orders::{
    close_manual_position, recover_and_reconcile_orders, submit_manual_order,
    submit_manual_order_with_hook, CrashHookPoint, OrderSubmissionOutcome, PositionCloseOutcome,
    SubmissionCrashHook, SubmitOrderConfig,
};
use rust_decimal::Decimal;

const ACCOUNT: &str = "acc-demo-dispatch";
const SYMBOL: &str = "EURUSD";
/// Temporary demo value (`K-57`).
const TOKEN_TTL_SECONDS: i64 = 60;
const ENGINE_RUN: &str = "run-demo-check";

const DEATH: &str = "simulated engine death after send";

struct DieAfterSend;

impl SubmissionCrashHook for DieAfterSend {
    fn on_point(&self, point: CrashHookPoint, _store: &mut SqliteMarketStore) {
        if point == CrashHookPoint::AfterSendBeforeRecordOutcome {
            std::panic::panic_any(DEATH);
        }
    }
}

struct Bench {
    adapter: ExnessExecutionAdapter,
    store: SqliteMarketStore,
    constraints: InstrumentConstraints,
    baseline: HashSet<String>,
    run: String,
    failed: usize,
}

struct Ticket {
    id: String,
    consume: ConsumeAuthorizationTokenRequest,
    open: OpenPositionRequest,
}

impl Bench {
    fn check(&mut self, name: &str, ok: bool, detail: String) {
        println!("[{}] {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed += 1;
        }
    }

    fn open_ids(&self) -> Vec<String> {
        self.adapter
            .snapshot()
            .expect("snapshot")
            .positions
            .into_iter()
            .filter(|p| p.state == PositionState::Open && !self.baseline.contains(&p.position_id))
            .map(|p| p.position_id)
            .collect()
    }

    /// Creates the order request and its single-use token, like a confirmed manual ticket.
    fn ticket(&mut self, name: &str, ttl_seconds: i64) -> Ticket {
        self.try_ticket(name, ttl_seconds, &SystemClock)
            .expect("ticket")
    }

    fn try_ticket(
        &mut self,
        name: &str,
        ttl_seconds: i64,
        clock: &SystemClock,
    ) -> Result<Ticket, String> {
        let id = format!("{}-{name}", self.run);
        let (_, ask) = self.adapter.latest_bid_ask(SYMBOL).expect("quote");
        let volume = self.constraints.volume_min;
        let stop_loss = ask - Decimal::new(20, 4);
        let hash = |c: char| c.to_string().repeat(64);
        self.store
            .issue_authorization_token(
                &IssueAuthorizationTokenRequest {
                    token_id: format!("tok-{id}"),
                    request_hash_sha256: hash('a'),
                    account_id: ACCOUNT.into(),
                    symbol: SYMBOL.into(),
                    direction: OrderDirection::Long,
                    max_volume: volume,
                    worst_price: ask,
                    stop_loss,
                    origin: AuthorizationOrigin::Manual,
                    verdict_hash_sha256: hash('b'),
                    warnings_hash_sha256: hash('c'),
                    actor: "user:demo".into(),
                    ttl_seconds,
                },
                clock,
            )
            .map_err(|err| err.to_string())?;
        self.store
            .create_order_request(
                &NewOrderRequest {
                    order_id: id.clone(),
                    request_hash_sha256: hash('a'),
                    account_id: ACCOUNT.into(),
                    symbol: SYMBOL.into(),
                    direction: OrderDirection::Long,
                    requested_volume: volume,
                    worst_price: ask,
                    stop_loss,
                    origin: AuthorizationOrigin::Manual,
                    verdict_hash_sha256: hash('b'),
                    warnings_hash_sha256: hash('c'),
                    actor: "user:demo".into(),
                },
                clock,
            )
            .map_err(|err| err.to_string())?;
        Ok(Ticket {
            consume: ConsumeAuthorizationTokenRequest {
                token_id: format!("tok-{id}"),
                consumption_id: format!("use-{id}"),
                request_hash_sha256: hash('a'),
                account_id: ACCOUNT.into(),
                symbol: SYMBOL.into(),
                direction: OrderDirection::Long,
                requested_volume: volume,
                requested_price: ask,
                requested_stop_loss: stop_loss,
                origin: AuthorizationOrigin::Manual,
                verdict_hash_sha256: hash('b'),
                warnings_hash_sha256: hash('c'),
                actor: "user:demo".into(),
            },
            open: OpenPositionRequest::new(
                SYMBOL,
                Side::Buy,
                volume,
                stop_loss,
                ask,
                self.constraints,
            ),
            id,
        })
    }

    fn submit(&mut self, t: &Ticket, polls: usize) -> Result<OrderSubmissionOutcome, String> {
        submit_manual_order(
            &mut self.store,
            &self.adapter,
            &t.id,
            &t.consume,
            t.open.clone(),
            SubmitOrderConfig::new(Duration::from_millis(250), polls),
            "user:demo",
            &SystemClock,
        )
        .map_err(|err| err.to_string())
    }

    /// The dispatcher refused for `reason`, no operation exists, and the broker has no new position.
    fn check_refused(&mut self, name: &str, t: &Ticket, reason: &str) {
        let out = self.submit(t, 40);
        let text = format!("{out:?}");
        let refused = matches!(
            out,
            Err(_) | Ok(OrderSubmissionOutcome::RejectedBeforeSend { .. })
        ) && text.contains(reason);
        let (op, open) = (self.operation_id(&t.id), self.open_ids().len());
        self.check(
            name,
            refused && op == "-" && open == 0,
            format!("{text}; operation_id={op}; posisi baru {open}"),
        );
    }

    fn close(&mut self, name: &str, position_id: &str) -> PositionCloseOutcome {
        close_manual_position(
            &mut self.store,
            &self.adapter,
            &PositionCloseRequest {
                close_id: format!("{}-{name}", self.run),
                account_id: ACCOUNT.into(),
                broker_position_id: position_id.into(),
                requested_volume: None,
                actor: "user:demo".into(),
            },
            SubmitOrderConfig::new(Duration::from_millis(250), 40),
            &SystemClock,
        )
        .expect("close")
    }

    fn kill_switch(&mut self, on: bool) {
        let scope = KillSwitchScope::Account(ACCOUNT.into());
        let clock = SystemClock;
        if on {
            self.store
                .activate_kill_switch(
                    &scope,
                    KillSwitchTriggerSource::Manual,
                    "manual_activation",
                    "demo contract check",
                    "user:demo",
                    &clock,
                )
                .expect("activate");
        } else {
            self.store
                .deactivate_kill_switch(&scope, "demo contract check", "user:demo", &clock)
                .expect("deactivate");
        }
    }

    /// One real reconciliation cycle; returns its status and finding kinds.
    fn cycle(&mut self, name: &str) -> String {
        // Owner limits for the demo account (`K-58`): 3% daily, 6% weekly, 10% from the peak.
        let limits = DrawdownLimits::from_toml_str(include_str!(
            "../../../config/drawdown_limits.demo_v0_1.toml"
        ))
        .expect("demo limits");
        let report = run_reconciliation_cycle(
            &mut self.store,
            &self.adapter,
            &format!("{}-{name}", self.run),
            ACCOUNT,
            ENGINE_RUN,
            Some(&limits),
            "engine:demo",
            &SystemClock,
        )
        .expect("cycle");
        let kinds: Vec<_> = report
            .findings
            .iter()
            .map(|f| f.finding_kind.as_str())
            .collect();
        format!("{} {kinds:?}", report.run.status.as_str())
    }

    fn token_refusal(&mut self, name: &str) -> String {
        let clock = SystemClock;
        self.try_ticket(name, TOKEN_TTL_SECONDS, &clock)
            .err()
            .unwrap_or_else(|| "token terbit".into())
    }

    /// `P15-02`: entries stay locked until the user activates them on a clean account.
    fn safety_gate(&mut self) {
        let clock = SystemClock;
        self.store
            .register_engine_run(ENGINE_RUN, std::process::id(), "engine:demo", &clock)
            .expect("engine run");
        let locked = self.token_refusal("kunci1");
        self.check(
            "entry terkunci saat engine baru menyala",
            locked.contains("entry_not_active"),
            locked,
        );
        self.store
            .activate_entry(
                ACCOUNT,
                AuthorizationOrigin::Manual,
                "user:demo",
                "demo contract check",
                &clock,
            )
            .expect("activate");
        let unreconciled = self.token_refusal("kunci2");
        self.check(
            "aktif tetapi belum direkonsiliasi tetap terkunci",
            unreconciled.contains("reconcil"),
            unreconciled,
        );
        let status = self.cycle("awal");
        self.check(
            "rekonsiliasi akun demo bersih",
            status == "CLEAN []",
            status,
        );
    }

    fn operation_id(&self, order_id: &str) -> String {
        self.store
            .latest_operation_id_for_order(order_id)
            .expect("operation id")
            .unwrap_or_else(|| "-".into())
    }

    fn run_steps(&mut self) {
        self.safety_gate();
        // 1. Kill switch pressed after the ticket was confirmed: nothing reaches the broker.
        let t = self.ticket("ks", TOKEN_TTL_SECONDS);
        self.kill_switch(true);
        self.check_refused(
            "kill switch menahan order yang sudah disetujui",
            &t,
            "kill_switch_active",
        );
        self.kill_switch(false);

        // 2. Expired token.
        let t = self.ticket("basi", 1);
        std::thread::sleep(Duration::from_millis(1_500));
        self.check_refused("izin kedaluwarsa ditolak", &t, "token_expired");

        // 3. Normal order, protected by its stop loss.
        let t = self.ticket("isi", TOKEN_TTL_SECONDS);
        let out = self.submit(&t, 40);
        let op = self.operation_id(&t.id);
        let ids = self.open_ids();
        self.check(
            "order terisi dengan stop loss",
            matches!(
                out,
                Ok(OrderSubmissionOutcome::Filled {
                    protection: ProtectionStatus::Protected,
                    ..
                })
            ) && ids.len() == 1,
            format!("{out:?}; operation_id={op}"),
        );

        let status = self.cycle("ada-posisi");
        self.check(
            "rekonsiliasi mengenali posisi AIGES dan SL-nya",
            status == "CLEAN []",
            status,
        );

        // 4. The same order again must not reach the broker.
        let again = self.submit(&t, 40);
        let open = self.open_ids().len();
        self.check(
            "order yang sama tidak terkirim dua kali",
            matches!(&again, Err(err) if err.contains("token_already_consumed")) && open == 1,
            format!("{again:?}; posisi baru {open}"),
        );

        // 5. Closing stays possible while the kill switch is active.
        self.kill_switch(true);
        let now_open = self.open_ids();
        self.check(
            "satu posisi siap ditutup",
            now_open.len() == 1 && now_open == ids,
            format!("posisi baru {}", now_open.len()),
        );
        for (i, id) in ids.into_iter().enumerate() {
            let out = self.close(&format!("tutup{i}"), &id);
            let open = self.open_ids().len();
            self.check(
                "tutup posisi saat kill switch aktif",
                matches!(out, PositionCloseOutcome::Closed { .. }) && open == 0,
                format!("{out:?}; posisi tersisa {open}"),
            );
        }
        self.kill_switch(false);

        let status = self.cycle("sesudah-tutup");
        self.check(
            "rekonsiliasi bersih sesudah tutup",
            status == "CLEAN []",
            status,
        );

        // One position at a time (K-57): never open the next one over a leftover.
        let left = self.open_ids().len();
        self.check(
            "tidak ada posisi sebelum order berikutnya",
            left == 0,
            format!("posisi tersisa {left}"),
        );
        if left != 0 {
            return;
        }

        // 6. The engine dies right after the broker accepted the request and before anything was
        //    recorded: reconcile from the broker, never resend.
        let t = self.ticket("mati", TOKEN_TTL_SECONDS);
        let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            submit_manual_order_with_hook(
                &mut self.store,
                &self.adapter,
                &t.id,
                &t.consume,
                t.open.clone(),
                SubmitOrderConfig::new(Duration::from_millis(250), 40),
                "user:demo",
                &SystemClock,
                &DieAfterSend,
            )
        }))
        .is_err_and(|payload| payload.downcast_ref::<&str>() == Some(&DEATH));
        let op = self.operation_id(&t.id);
        self.check(
            "engine mati sesudah kirim, sebelum mencatat hasil",
            died && op == "-",
            format!("mati={died}; operation_id lokal={op}"),
        );
        std::thread::sleep(Duration::from_secs(2));
        let rec = recover_and_reconcile_orders(
            &mut self.store,
            &self.adapter,
            "engine:demo",
            &SystemClock,
        )
        .expect("reconcile");
        let ids = self.open_ids();
        self.check(
            "rekonsiliasi menemukan posisi tanpa kirim ulang",
            ids.len() == 1
                && rec.len() == 1
                && rec[0].order_id == t.id
                && rec[0].protection == Some(ProtectionStatus::Protected)
                && rec[0].detail.contains(&format!("position_id={}", ids[0])),
            format!("{rec:?}; posisi baru {}", ids.len()),
        );
        for (i, id) in ids.into_iter().enumerate() {
            let out = self.close(&format!("akhir{i}"), &id);
            let open = self.open_ids().len();
            self.check(
                "posisi uji terakhir ditutup",
                matches!(out, PositionCloseOutcome::Closed { .. }) && open == 0,
                format!("{out:?}; posisi tersisa {open}"),
            );
        }
    }
}

fn main() {
    if !std::env::args().any(|arg| arg == "--kirim-order-demo") {
        eprintln!("Refusing to run: --kirim-order-demo is mandatory for any demo order.");
        process::exit(2);
    }
    let env: HashMap<String, String> = [
        "EXN_DEMO_API_KEY",
        "EXN_DEMO_PRIVATE_KEY",
        "EXN_DEMO_ACCOUNT_ID",
        "EXN_DISCOVERY_BASE_URL",
    ]
    .into_iter()
    .filter_map(|key| {
        std::env::var(key)
            .ok()
            .map(|value| (key.to_string(), value))
    })
    .collect();
    let adapter = ExnessCredentials::from_map(&env)
        .map_err(|err| err.to_string())
        .and_then(|creds| ExnessExecutionAdapter::new(ACCOUNT, creds).map_err(|e| e.to_string()))
        .unwrap_or_else(|err| {
            eprintln!("adapter rejected: {err}");
            process::exit(2);
        });
    let dir = tempfile::tempdir().expect("temp dir");
    let baseline = adapter
        .snapshot()
        .expect("baseline snapshot")
        .positions
        .into_iter()
        .map(|p| p.position_id)
        .collect();
    let mut bench = Bench {
        constraints: adapter.instrument_constraints(SYMBOL).expect("conditions"),
        store: SqliteMarketStore::open(&dir.path().join("demo.sqlite")).expect("temp db"),
        run: format!("p2102demo{}", SystemClock.now().timestamp()),
        adapter,
        baseline,
        failed: 0,
    };
    println!(
        "P21-02 demo dispatch check (account={}, volume={})",
        bench.adapter.masked_account_id(),
        bench.constraints.volume_min
    );
    let panicked =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bench.run_steps())).is_err();
    let cleanup = cleanup_opened_positions(&bench.adapter, &bench.baseline, &bench.run);
    let (code, line) = cleanup_exit_status(&cleanup);
    if let Some(line) = line {
        eprintln!("{line}");
        process::exit(code);
    }
    println!("[CLEANUP] tidak ada posisi uji yang tersisa");
    if panicked || bench.failed > 0 {
        eprintln!(
            "demo check failed: {} step(s), panic={panicked}",
            bench.failed
        );
        process::exit(1);
    }
    println!("demo check finished: all steps passed");
}
