//! Runs the real recorder loop against a scripted local WebSocket server
//! (AUD-P0-WORKER-01..10, 20). No network, no credentials: the provider session is injected.
//! Waits are event based; every fixed time below is a lower bound, never an upper bound.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aiges_data::providers::exness::ExnessCredentials;
use aiges_data::recorder::{
    classify_feed_interruption, exness_instrument_venue_id, RecorderConfig,
};
use aiges_domain::{utc_from_text, Clock};
use aiges_storage::{SqliteMarketStore, TickGapEventRow};
use aiges_worker::instance_lock::STOP_FILE_NAME;
use aiges_worker::recorder_runner::{
    run_price_recorder_with, ConditionFetcher, RecorderProvider, RecorderRunParams,
    RecorderRunSummary, RecorderTiming,
};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

const PATIENCE: Duration = Duration::from_secs(60);

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Real time shifted to a fixed Wednesday 10:00 UTC, so results do not depend on the test day.
struct ShiftedClock(AtomicI64);

impl ShiftedClock {
    fn new() -> Arc<Self> {
        let start = utc_from_text("2026-12-23T10:00:00Z").unwrap();
        Arc::new(Self(AtomicI64::new(
            (start - Utc::now()).num_milliseconds(),
        )))
    }
    fn advance(&self, by: chrono::Duration) {
        self.0.fetch_add(by.num_milliseconds(), Ordering::SeqCst);
    }
}

impl Clock for ShiftedClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now() + chrono::Duration::milliseconds(self.0.load(Ordering::SeqCst))
    }
}

/// What the server does with one accepted connection.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Accept TCP, never answer the handshake.
    Hang,
    /// Answer the handshake with HTTP 403.
    Forbid,
    /// One tick, then a close frame.
    TickThenClose,
    /// One tick per instrument, then nothing but answers to pings.
    TickThenSilent,
    /// One tick, never answers a ping, stays connected.
    TickThenDeaf,
    /// Answers one ping, sends one tick, then the peer is gone without closing anything.
    HalfOpen,
    /// One `BTCUSD` tick per interval; answers pings.
    Slow(Duration),
    /// Ticks for this long, then a close frame.
    StreamFor(Duration),
    /// One tick, answers to pings for this long, then the connection drops.
    PongsFor(Duration),
    /// An error reply to the subscribe message, then nothing at all.
    RejectSubscribe,
    /// One tick, then drop the connection and refuse new ones for this long.
    Outage(Duration),
    /// Advance the test clock before sending the first tick, simulating a slow WS handshake.
    SlowConnect(chrono::Duration),
    /// One tick per instrument, then `BTCUSD` ticks until the client leaves.
    Stream,
}

type Shared<T> = Arc<Mutex<T>>;

struct Server {
    url: String,
    accepted: Arc<Mutex<Vec<Instant>>>,
    /// (refusing since, accepting again) in recorder clock time.
    down: Shared<Option<(DateTime<Utc>, DateTime<Utc>)>>,
}

impl Server {
    fn connections(&self) -> usize {
        self.accepted.lock().unwrap().len()
    }

    fn start(clock: Arc<ShiftedClock>, script: impl Fn(usize) -> Act + Send + 'static) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let accepted: Arc<Mutex<Vec<Instant>>> = Arc::default();
        let down: Shared<Option<(DateTime<Utc>, DateTime<Utc>)>> = Arc::default();
        let (accepted_in, down_in) = (accepted.clone(), down.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let mut listener = tokio::net::TcpListener::from_std(listener).unwrap();
                let mut kept = Vec::new();
                loop {
                    let (mut tcp, _) = listener.accept().await.unwrap();
                    let act = {
                        let mut log = accepted_in.lock().unwrap();
                        log.push(Instant::now());
                        script(log.len())
                    };
                    match act {
                        Act::Hang => kept.push(tcp),
                        Act::Forbid => {
                            // Read the request first: closing with unread data sends a reset
                            // on Windows, and the client would never see the 403.
                            let mut request = Vec::new();
                            while !request.ends_with(b"\r\n\r\n") {
                                match tcp.read_u8().await {
                                    Ok(byte) => request.push(byte),
                                    Err(_) => break,
                                }
                            }
                            let _ = tcp
                                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                                .await;
                            let _ = tcp.shutdown().await;
                        }
                        Act::Outage(len) => {
                            serve(tcp, act).await;
                            let from = clock.now();
                            drop(listener);
                            tokio::time::sleep(len).await;
                            *down_in.lock().unwrap() = Some((from, clock.now()));
                            listener = tokio::net::TcpListener::bind(addr).await.unwrap();
                        }
                        Act::SlowConnect(delay) => {
                            clock.advance(delay);
                            tokio::spawn(serve(tcp, Act::Stream));
                        }
                        _ => {
                            tokio::spawn(serve(tcp, act));
                        }
                    }
                }
            });
        });
        Self {
            url: format!("ws://{addr}"),
            accepted,
            down,
        }
    }
}

fn tick(instrument: &str) -> Message {
    let body = json!({"tick": {"instrument": instrument, "timestamp": "2026-12-23T10:00:00Z",
                               "bid": "100.10", "ask": "100.20"}});
    Message::Text(body.to_string().into())
}

async fn serve(tcp: tokio::net::TcpStream, act: Act) {
    #[allow(clippy::result_large_err)]
    let accept = |_: &Request, mut resp: Response| {
        resp.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            "exness-ws-protocol".parse().unwrap(),
        );
        Ok(resp)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, accept).await else {
        return;
    };
    let Some(Ok(Message::Text(sub))) = ws.next().await else {
        return;
    };
    if let Act::HalfOpen = act {
        assert!(matches!(ws.next().await, Some(Ok(Message::Ping(_)))));
        ws.flush().await.unwrap();
    }
    let sub: Value = serde_json::from_str(&sub).unwrap();
    let first: Vec<Message> = sub["subscribe"]["instruments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| tick(i.as_str().unwrap()))
        .collect();
    if let Act::RejectSubscribe = act {
        let error = json!({"error": {"code": 3000, "message": "REQUEST_INVALID"}}).to_string();
        ws.send(Message::Text(error.into())).await.unwrap();
        ws.send(Message::Text("not json".into())).await.unwrap();
        ws.send(Message::Binary(vec![1, 2].into())).await.unwrap();
    } else {
        for t in first {
            ws.send(t).await.unwrap();
        }
    }
    match act {
        Act::TickThenClose => {
            let _ = ws.close(None).await;
        }
        // Let the client read the tick before the connection dies.
        Act::Outage(_) => tokio::time::sleep(Duration::from_millis(500)).await,
        Act::HalfOpen | Act::TickThenDeaf => std::future::pending().await,
        Act::Slow(every) => {
            let mut due = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
            loop {
                tokio::select! {
                    _ = due.tick() => {
                        if ws.send(tick("BTCUSD")).await.is_err() {
                            return;
                        }
                    }
                    got = ws.next() => {
                        if !matches!(got, Some(Ok(_))) {
                            return;
                        }
                    }
                }
            }
        }
        Act::PongsFor(len) => {
            let _ = tokio::time::timeout(len, async { while let Some(Ok(_)) = ws.next().await {} })
                .await;
        }
        Act::StreamFor(len) => {
            let until = Instant::now() + len;
            while Instant::now() < until && ws.send(tick("BTCUSD")).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let _ = ws.close(None).await;
        }
        Act::Stream => {
            while ws.send(tick("BTCUSD")).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        // Silent: read (so the client can close) but never send again.
        _ => while let Some(Ok(_)) = ws.next().await {},
    }
}

fn condition(trade_mode: &str) -> Value {
    let sessions: Vec<Value> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .iter()
        .map(|d| {
            json!({"trade_mode": trade_mode, "week_start_time": format!("{d}, 00:00:00"),
                         "week_end_time": format!("{d}, 23:59:59")})
        })
        .collect();
    json!({"category": "Crypto", "trade_mode": "enabled", "point_digits": 2,
           "trade_sessions": sessions})
}

fn always(cond: Value) -> ConditionFetcher {
    Arc::new(move |_| Ok(cond.clone()))
}

fn fast() -> RecorderTiming {
    RecorderTiming {
        connect_timeout: Duration::from_secs(30),
        backoff_base: Duration::from_millis(100),
        backoff_max: Duration::from_millis(400),
        strike_cooldown: Duration::from_millis(1_500),
        stable_after: Duration::from_secs(30),
        calendar_retry: Duration::from_millis(100),
        pong_timeout: Duration::from_secs(1),
        silence_factor: 20,
    }
}

struct Setup {
    instruments: Vec<&'static str>,
    timing: RecorderTiming,
    gap_threshold_seconds: i64,
    flush_interval_ms: u64,
    strikes: u32,
    fetch: ConditionFetcher,
    /// Use the committed FX holiday config.
    holidays: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            instruments: vec!["BTCUSD"],
            timing: fast(),
            gap_threshold_seconds: 30,
            flush_interval_ms: 50,
            strikes: 10,
            fetch: always(condition("enabled")),
            holidays: false,
        }
    }
}

/// Feed threshold for tests that must tell a silent feed from a stalled recorder. A pause of the
/// whole process longer than this is a stall by design, so it has to outlast a slow CI machine:
/// 1 s did not (AUD-P0-WORKER-44).
const FEED_THRESHOLD_SECS: i64 = 5;

/// Silence limit equal to [`FEED_THRESHOLD_SECS`].
fn short_silence() -> Setup {
    Setup {
        gap_threshold_seconds: FEED_THRESHOLD_SECS,
        timing: RecorderTiming {
            silence_factor: 1,
            ..fast()
        },
        ..Default::default()
    }
}

struct Running {
    dir: tempfile::TempDir,
    handle: Option<JoinHandle<Result<RecorderRunSummary, String>>>,
}

fn record(
    dir: &Path,
    url: String,
    clock: Arc<ShiftedClock>,
    setup: Setup,
) -> Result<RecorderRunSummary, String> {
    let params = RecorderRunParams {
        data_dir: dir.to_path_buf(),
        db_file: "aiges.sqlite".into(),
        active_instruments: setup.instruments.iter().map(|s| s.to_string()).collect(),
        discovery_instruments: vec![],
        config: RecorderConfig {
            gap_threshold_seconds: setup.gap_threshold_seconds,
            // Far fewer ticks than one batch: only the timer and the disconnect flush them.
            flush_interval_ms: setup.flush_interval_ms,
            ..Default::default()
        },
        duration_sec: 120,
        simulate_disconnects: 0,
        holidays_config: setup.holidays.then(|| {
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../config/venue_calendar.exness_v0_3.toml"
            )
            .into()
        }),
        summary_out: None,
    };
    // Obviously fake identity (account "1"): the server never checks it.
    let creds = HashMap::from([
        ("EXN_APIKEY".to_string(), "exnsk-test-local".to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        ("EXN_DEMO_ACCOUNT_ID".to_string(), "1".to_string()),
        (
            "EXN_DISCOVERY_BASE_URL".to_string(),
            "test.invalid".to_string(),
        ),
    ]);
    run_price_recorder_with(params, setup.timing, clock.as_ref(), || {
        Ok(RecorderProvider {
            access_point: url,
            ws_creds: ExnessCredentials::from_map(&creds).map_err(|e| e.to_string())?,
            account_masked: "***0001".into(),
            ws_strike_threshold: setup.strikes,
            fetch_condition: setup.fetch,
        })
    })
}

/// Data directory with a migrated database, so the test's reader never races its creation.
fn data_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    dir
}

fn start(server: &Server, clock: &Arc<ShiftedClock>, setup: Setup) -> Running {
    let dir = data_dir();
    let (path, url, clock) = (dir.path().to_path_buf(), server.url.clone(), clock.clone());
    let handle = std::thread::spawn(move || record(&path, url, clock, setup));
    Running {
        dir,
        handle: Some(handle),
    }
}

impl Running {
    /// Like [`wait_until`], but shows the recorder's error if it ended early.
    fn wait(&mut self, what: &str, mut ready: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !ready(self) {
            if self.finished() {
                let result = self.handle.take().unwrap().join();
                panic!("recorder ended before '{what}': {result:?}");
            }
            assert!(Instant::now() < deadline, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn finished(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }
    fn store(&self) -> SqliteMarketStore {
        SqliteMarketStore::open(&self.dir.path().join("aiges.sqlite")).unwrap()
    }
    fn events(&self) -> Vec<TickGapEventRow> {
        self.store().load_tick_gap_events().unwrap()
    }
    fn last_tick(&self, instrument: &str) -> Option<DateTime<Utc>> {
        self.store()
            .latest_verified_tick_receive_ts_us(instrument, &self.dir.path().join("ticks"))
            .unwrap()
            .and_then(DateTime::from_timestamp_micros)
    }
    /// Requests a stop and returns the summary, the recorded events, and the time it took.
    fn stop(mut self) -> (RecorderRunSummary, Vec<TickGapEventRow>, Duration) {
        std::fs::write(self.dir.path().join(STOP_FILE_NAME), b"stop\n").unwrap();
        let asked = Instant::now();
        let store_path = self.dir.path().join("aiges.sqlite");
        let summary = self
            .handle
            .take()
            .unwrap()
            .join()
            .unwrap()
            .expect("recorder must stop cleanly");
        let took = asked.elapsed();
        // Whatever happened to the feed, every accepted tick must be on disk.
        let on_disk: usize = std::fs::read_dir(self.dir.path().join("ticks"))
            .map(|files| {
                files
                    .map(|f| std::fs::read(f.unwrap().path()).unwrap())
                    .map(|bytes| aiges_storage::verify_atks_bytes(&bytes).0.len())
                    .sum()
            })
            .unwrap_or(0);
        let accepted: u64 = summary
            .ticks_recorded_per_instrument
            .values()
            .map(|s| s.total_ticks)
            .sum();
        assert_eq!(on_disk as u64, accepted, "accepted ticks missing on disk");
        let events = SqliteMarketStore::open(&store_path)
            .unwrap()
            .load_tick_gap_events()
            .unwrap();
        (summary, events, took)
    }
}

fn span(e: &TickGapEventRow) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        utc_from_text(&e.start_utc).unwrap(),
        utc_from_text(&e.end_utc).unwrap(),
    )
}

#[test]
fn silent_feed_while_open_is_a_gap_and_reconnects() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::TickThenSilent,
        _ => Act::Stream,
    });
    let mut rec = start(&server, &clock, short_silence());
    rec.wait("gap row after reconnect", |rec| {
        server.connections() >= 2 && !rec.events().is_empty()
    });

    // The recorder owns the data directory: a second one is refused.
    let second = record(
        rec.dir.path(),
        server.url.clone(),
        clock.clone(),
        Setup::default(),
    );
    assert!(second.unwrap_err().contains("already running"));

    let (summary, events, _) = rec.stop();
    assert_eq!(events.len(), 1, "one silence is one gap: {events:?}");
    assert_eq!(events[0].event_kind, "GAP", "{events:?}");
    assert!(events[0].reason.contains("feed silent"), "{events:?}");
    let (from, to) = span(&events[0]);
    assert!(
        to - from >= chrono::Duration::seconds(FEED_THRESHOLD_SECS),
        "{from} -> {to}"
    );
    assert_eq!(summary.gap_events_recorded, 1);
    assert_eq!(summary.reconnects_succeeded, 1);
}

#[test]
fn silence_while_closed_is_not_a_gap() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::TickThenSilent);
    let mut rec = start(
        &server,
        &clock,
        Setup {
            fetch: always(condition("trading_disabled")),
            ..short_silence()
        },
    );
    rec.wait("first tick", |rec| rec.last_tick("BTCUSD").is_some());
    std::thread::sleep(Duration::from_millis(12_500)); // 2.5x the threshold
    let (summary, events, _) = rec.stop();
    assert_eq!(server.connections(), 1, "closed market must not reconnect");
    assert_eq!(summary.gap_events_recorded, 0, "{events:?}");
    // Only the availability row written at startup; the silence itself is not an event.
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].event_kind, "CLOSED");
}

#[test]
fn outage_longer_than_the_strike_threshold_is_survived_and_fully_recorded() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        // Windows takes about 2 s to report one refused connection.
        1 => Act::Outage(Duration::from_secs(7)),
        _ => Act::Stream,
    });
    // Strike threshold 1: network failures must not count as provider strikes.
    let mut rec = start(
        &server,
        &clock,
        Setup {
            strikes: 1,
            // The timer never fires: only the disconnect itself can save the buffered tick.
            flush_interval_ms: 3_600_000,
            timing: RecorderTiming {
                strike_cooldown: Duration::from_secs(600),
                ..fast()
            },
            ..Default::default()
        },
    );
    rec.wait("gap row after the outage", |rec| !rec.events().is_empty());
    let (summary, events, _) = rec.stop();
    let (down_from, down_to) = server.down.lock().unwrap().unwrap();
    // More failures than the strike threshold of 1.
    assert!(summary.connect_failures_total >= 2, "{summary:?}");
    assert!(summary.last_connect_error.is_some());
    assert_eq!(events.len(), 1, "one outage is one gap: {events:?}");
    assert_eq!(events[0].event_kind, "PROVIDER_UNAVAILABLE");
    let (from, to) = span(&events[0]);
    assert!(
        from <= down_from && to >= down_to,
        "gap {from}..{to} must cover the outage {down_from}..{down_to}"
    );
}

#[test]
fn rejected_handshakes_pause_at_the_strike_threshold_but_never_exit() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1..=3 => Act::Forbid,
        _ => Act::Stream,
    });
    let mut rec = start(
        &server,
        &clock,
        Setup {
            strikes: 2,
            ..Default::default()
        },
    );
    rec.wait("first tick after rejections", |rec| {
        rec.last_tick("BTCUSD").is_some()
    });
    let (summary, events, _) = rec.stop();
    let at = server.accepted.lock().unwrap().clone();
    assert!(
        at[2] - at[1] >= Duration::from_millis(1_500),
        "cooldown after the 2nd strike was skipped: {:?}",
        at[2] - at[1]
    );
    assert_eq!(summary.connect_failures_total, 3);
    assert_eq!(events.len(), 1, "{events:?}");
}

#[test]
fn hung_handshake_does_not_block_stop_and_is_recorded() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Hang);
    let rec = start(&server, &clock, Setup::default());
    wait_until("hung connection", || server.connections() >= 1);
    let (_, events, took) = rec.stop();
    // The connect timeout is 30 s here, so only the stop request can end the wait this early.
    assert!(took < Duration::from_secs(15), "stop took {took:?}");
    assert_eq!(
        events.len(),
        1,
        "time without data is not silent: {events:?}"
    );
}

#[test]
fn hung_handshake_times_out_and_the_next_attempt_records() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::Hang,
        _ => Act::Stream,
    });
    let mut rec = start(
        &server,
        &clock,
        Setup {
            timing: RecorderTiming {
                connect_timeout: Duration::from_secs(2),
                ..fast()
            },
            ..Default::default()
        },
    );
    rec.wait("tick after timeout", |rec| {
        rec.last_tick("BTCUSD").is_some()
    });
    let (summary, ..) = rec.stop();
    assert!(summary.last_connect_error.unwrap().contains("timed out"));
}

#[test]
fn flapping_connection_backs_off() {
    let clock = ShiftedClock::new();
    // A tick on every connection: one tick is not proof of a stable connection.
    let server = Server::start(clock.clone(), |_| Act::TickThenClose);
    let rec = start(&server, &clock, Setup::default());
    wait_until("five connections", || server.connections() >= 5);
    let _ = rec.stop();
    let at = server.accepted.lock().unwrap().clone();
    for (i, min_ms) in [100, 200, 400, 400].into_iter().enumerate() {
        // The previous connection is accepted slightly before it is closed, so the distance
        // between accepts can only be longer than the backoff.
        let distance = at[i + 1] - at[i];
        assert!(
            distance >= Duration::from_millis(min_ms),
            "reconnect {} came after {distance:?}, expected >= {min_ms} ms",
            i + 1
        );
    }
}

#[test]
fn rejected_subscription_is_a_gap_and_messages_are_counted() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::RejectSubscribe,
        _ => Act::Stream,
    });
    let mut rec = start(&server, &clock, short_silence());
    rec.wait("gap row", |rec| !rec.events().is_empty());
    let (summary, events, _) = rec.stop();
    assert_eq!(events[0].event_kind, "GAP", "{events:?}");
    assert_eq!(summary.non_tick_messages_total, 1);
    assert_eq!(summary.malformed_messages_total, 2);
}

#[test]
fn one_dead_instrument_is_a_gap_while_the_rest_of_the_feed_is_alive() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Stream);
    // Feed threshold 60 s -> single-instrument threshold 1200 s.
    let mut rec = start(
        &server,
        &clock,
        Setup {
            instruments: vec!["BTCUSD", "ETHUSD"],
            gap_threshold_seconds: 60,
            ..Default::default()
        },
    );
    rec.wait("first ETHUSD tick", |rec| rec.last_tick("ETHUSD").is_some());
    // 30 x 50 s, each step only after BTCUSD proved the feed alive at the new time.
    for _ in 0..30 {
        clock.advance(chrono::Duration::seconds(50));
        let stepped = clock.now();
        rec.wait("BTCUSD tick at the new time", |rec| {
            rec.last_tick("BTCUSD").is_some_and(|t| t >= stepped)
        });
    }
    let (_, events, _) = rec.stop();
    assert_eq!(server.connections(), 1, "one quiet pair must not reconnect");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].instrument, "ETHUSD");
    assert_eq!(events[0].event_kind, "GAP", "{events:?}");
    let (from, to) = span(&events[0]);
    assert!(to - from >= chrono::Duration::seconds(1_500));
}

#[test]
fn daily_calendar_refresh_keeps_reading_ticks_and_retries_failures() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Stream);
    let calls = Arc::new(Mutex::new(0u32));
    let release = Arc::new(AtomicBool::new(false));
    let fetch: ConditionFetcher = {
        let (calls, release) = (calls.clone(), release.clone());
        Arc::new(move |_| {
            // Like reqwest's blocking client: owns a runtime that must not be dropped on an
            // async thread.
            drop(tokio::runtime::Runtime::new().unwrap());
            let call = {
                let mut calls = calls.lock().unwrap();
                *calls += 1;
                *calls
            };
            if call == 2 {
                wait_until("release of the slow refresh", || {
                    release.load(Ordering::SeqCst)
                });
                return Err("HTTP 503".to_string());
            }
            Ok(condition("enabled"))
        })
    };
    let mut rec = start(
        &server,
        &clock,
        Setup {
            fetch,
            ..Default::default()
        },
    );
    rec.wait("first tick", |rec| rec.last_tick("BTCUSD").is_some());
    clock.advance(chrono::Duration::days(1));
    wait_until("refresh request after UTC midnight", || {
        *calls.lock().unwrap() == 2
    });
    // The HTTP request is still hanging; ticks must keep arriving.
    let during = clock.now() + chrono::Duration::milliseconds(300);
    rec.wait("ticks during the slow refresh", |rec| {
        rec.last_tick("BTCUSD").is_some_and(|t| t > during)
    });
    release.store(true, Ordering::SeqCst);
    wait_until("retry on the same day", || *calls.lock().unwrap() >= 3);
    rec.wait("second calendar version", |rec| {
        let cals = rec.store().load_venue_calendars().unwrap_or_default();
        let btcusd_venue = exness_instrument_venue_id("BTCUSD");
        cals.iter().filter(|c| c.venue_id == btcusd_venue).count() >= 2
    });
    let (summary, ..) = rec.stop();
    assert_eq!(*calls.lock().unwrap(), 3, "success ends the retries");
    assert_eq!(
        summary.provider_calendar_errors,
        vec![("BTCUSD".to_string(), "HTTP 503".to_string())]
    );
}

#[test]
fn stale_stop_file_does_not_end_a_new_recording() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Stream);
    let dir = data_dir();
    std::fs::write(dir.path().join(STOP_FILE_NAME), b"stop\n").unwrap();
    let (path, url, clock2) = (dir.path().to_path_buf(), server.url.clone(), clock.clone());
    let handle = std::thread::spawn(move || record(&path, url, clock2, Setup::default()));
    let mut rec = Running {
        dir,
        handle: Some(handle),
    };
    rec.wait("tick despite the stale stop file", |rec| {
        rec.last_tick("BTCUSD").is_some()
    });
    rec.stop();
}

#[test]
fn missing_or_impossible_point_digits_are_rejected() {
    let clock = ShiftedClock::new();
    for bad in [Value::Null, json!(300), json!(-1), json!("5")] {
        let mut cond = condition("enabled");
        cond["point_digits"] = bad.clone();
        let dir = tempfile::tempdir().unwrap();
        let result = record(
            dir.path(),
            "ws://127.0.0.1:1".into(),
            clock.clone(),
            Setup {
                fetch: always(cond),
                ..Default::default()
            },
        );
        assert!(
            result
                .as_ref()
                .is_err_and(|e| e.contains("no valid instruments")),
            "{bad}: {result:?}"
        );
    }
}

/// Connections and gap rows after a peer that vanished without closing the connection.
fn after_half_open(cond: Value) -> (usize, Vec<TickGapEventRow>) {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::HalfOpen,
        _ => Act::TickThenSilent,
    });
    // The silence limit is 100 s here, so only the unanswered ping can end the connection.
    let rec = start(
        &server,
        &clock,
        Setup {
            gap_threshold_seconds: FEED_THRESHOLD_SECS,
            fetch: always(cond),
            ..Default::default()
        },
    );
    let begun = Instant::now();
    wait_until("reconnect", || server.connections() >= 2);
    assert!(begun.elapsed() < Duration::from_secs(50));
    std::thread::sleep(Duration::from_secs(3)); // the second connection answers pings
    let (_, events, _) = rec.stop();
    (server.connections(), events)
}

/// AUD-P0-WORKER-01: an unanswered ping proves the connection dead, whatever the calendar says.
#[test]
fn dead_connection_is_replaced_in_open_closed_and_deferred_markets() {
    let (connections, events) = after_half_open(condition("enabled"));
    assert_eq!(connections, 2);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].event_kind, "PROVIDER_UNAVAILABLE");

    let (connections, events) = after_half_open(condition("trading_disabled"));
    assert_eq!(connections, 2);
    assert!(
        events.iter().all(|e| e.event_kind == "CLOSED"),
        "{events:?}"
    );

    let mut no_calendar = condition("enabled");
    no_calendar
        .as_object_mut()
        .unwrap()
        .remove("trade_sessions");
    let (connections, events) = after_half_open(no_calendar);
    assert_eq!(connections, 2);
    assert!(
        events
            .iter()
            .all(|e| e.event_kind == "DEFERRED_NO_PROVIDER"),
        "{events:?}"
    );
}

/// A quiet market is not a dead feed: cutting the connection would itself lose ticks.
#[test]
fn slow_but_healthy_feed_keeps_its_connection_and_every_tick() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Slow(Duration::from_secs(8)));
    // Longer than the feed threshold, and an unanswered ping would be noticed before each tick.
    let rec = start(
        &server,
        &clock,
        Setup {
            gap_threshold_seconds: FEED_THRESHOLD_SECS,
            timing: RecorderTiming {
                pong_timeout: Duration::from_secs(2),
                ..fast()
            },
            ..Default::default()
        },
    );
    std::thread::sleep(Duration::from_secs(30));
    let (summary, events, _) = rec.stop();
    assert_eq!(server.connections(), 1, "{summary:?}");
    assert!(events.is_empty(), "{events:?}");
    // One tick on subscribe, then one every 8 s.
    assert!(summary.ticks_recorded_per_instrument["BTCUSD"].total_ticks >= 4);
}

#[test]
fn a_stable_connection_resets_the_backoff() {
    let clock = ShiftedClock::new();
    let up = Duration::from_millis(600);
    let server = Server::start(clock.clone(), move |n| match n {
        1..=4 => Act::TickThenClose,
        5 => Act::StreamFor(up),
        _ => Act::Stream,
    });
    let rec = start(
        &server,
        &clock,
        Setup {
            timing: RecorderTiming {
                backoff_base: Duration::from_millis(200),
                backoff_max: Duration::from_secs(60),
                stable_after: Duration::from_millis(200),
                ..fast()
            },
            ..Default::default()
        },
    );
    wait_until("six connections", || server.connections() >= 6);
    let _ = rec.stop();
    let at = server.accepted.lock().unwrap().clone();
    // Without the reset the fifth failure waits 3.2 s.
    let waited = at[5] - at[4];
    assert!(waited < up + Duration::from_millis(2_500), "{waited:?}");
}

#[test]
fn stop_is_not_held_up_by_the_strike_pause() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Forbid);
    let rec = start(
        &server,
        &clock,
        Setup {
            strikes: 1,
            timing: RecorderTiming {
                strike_cooldown: Duration::from_secs(900),
                ..fast()
            },
            ..Default::default()
        },
    );
    wait_until("rejected handshake", || server.connections() >= 1);
    std::thread::sleep(Duration::from_millis(500));
    let (_, _, took) = rec.stop();
    assert!(took < Duration::from_secs(15), "stop took {took:?}");
}

fn forex_condition() -> Value {
    let mut cond = condition("enabled");
    cond["category"] = json!("Forex");
    cond["point_digits"] = json!(5);
    cond
}

/// The per-instrument calendar covers listed crosses too, and survives the daily calendar refresh.
#[test]
fn holidays_stay_closed_for_majors_and_crosses_after_the_daily_refresh() {
    let clock = ShiftedClock::new();
    clock.advance(utc_from_text("2026-12-23T23:55:00Z").unwrap() - clock.now());
    let server = Server::start(clock.clone(), |_| Act::Stream);
    let cfg_dir = tempfile::tempdir().unwrap();
    let cfg_path = cfg_dir.path().join("venue_calendar_with_eurgbp.toml");
    let base_toml = include_str!("../../../config/venue_calendar.exness_v0_3.toml");
    let with_cross = base_toml.replace("\"NZDUSD\"]", "\"NZDUSD\", \"EURGBP\"]");
    std::fs::write(&cfg_path, with_cross).unwrap();
    let dir = data_dir();
    let params = RecorderRunParams {
        data_dir: dir.path().to_path_buf(),
        db_file: "aiges.sqlite".into(),
        active_instruments: vec!["EURUSD".into(), "EURGBP".into()],
        discovery_instruments: vec![],
        config: RecorderConfig {
            gap_threshold_seconds: 10,
            flush_interval_ms: 100,
            ..Default::default()
        },
        duration_sec: 120,
        simulate_disconnects: 0,
        holidays_config: Some(cfg_path),
        summary_out: None,
    };
    let creds = HashMap::from([
        ("EXN_APIKEY".to_string(), "exnsk-test-local".to_string()),
        ("EXN_PRIVATE_KEY".to_string(), "07".repeat(32)),
        ("EXN_DEMO_ACCOUNT_ID".to_string(), "1".to_string()),
        (
            "EXN_DISCOVERY_BASE_URL".to_string(),
            "test.invalid".to_string(),
        ),
    ]);
    let url = server.url.clone();
    let clock_for_thread = clock.clone();
    let handle = std::thread::spawn(move || {
        run_price_recorder_with(
            params,
            Setup::default().timing,
            clock_for_thread.as_ref(),
            || {
                Ok(RecorderProvider {
                    access_point: url,
                    ws_creds: ExnessCredentials::from_map(&creds).map_err(|e| e.to_string())?,
                    account_masked: "***0001".into(),
                    ws_strike_threshold: 10,
                    fetch_condition: always(forex_condition()),
                })
            },
        )
    });
    // The recorder connects only after it stored the first day's calendars. Moving the clock
    // earlier would let a slow start land on the new day, with no rollover left to observe.
    wait_until("recorder connection", || server.connections() >= 1);
    let store = SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    clock.advance(utc_from_text("2026-12-24T00:00:01Z").unwrap() - clock.now());
    let deadline = Instant::now() + Duration::from_secs(20);
    let calendars = loop {
        let cals = store.load_venue_calendars().unwrap_or_default();
        let eurusd_venue = exness_instrument_venue_id("EURUSD");
        let eurgbp_venue = exness_instrument_venue_id("EURGBP");
        let eurusd_count = cals.iter().filter(|c| c.venue_id == eurusd_venue).count();
        let eurgbp_count = cals.iter().filter(|c| c.venue_id == eurgbp_venue).count();
        if eurusd_count >= 2 && eurgbp_count >= 2 {
            break cals;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for refreshed calendars"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    std::fs::write(dir.path().join("engine.stop"), b"stop\n").unwrap();
    let _ = handle.join().unwrap().unwrap();
    let christmas = utc_from_text("2026-12-25T10:00:00Z").unwrap();
    for instrument in ["EURUSD", "EURGBP"] {
        let venue = exness_instrument_venue_id(instrument);
        let (kind, why) = classify_feed_interruption(&venue, christmas, &calendars, false);
        assert_eq!(kind.as_str(), "CLOSED", "{instrument}: {why}");
        let own = calendars.iter().filter(|c| c.venue_id == venue);
        assert_eq!(own.count(), 2, "one calendar per day for {instrument}");
    }
}

/// Restarts without a single new tick must not record the same hours twice.
#[test]
fn repeated_restarts_record_each_hour_once() {
    let clock = ShiftedClock::new();
    let dir = data_dir();
    let run = |act: Act, ready: &dyn Fn(&Server) -> bool| {
        let server = Server::start(clock.clone(), move |_| act);
        let (path, url, clock) = (dir.path().to_path_buf(), server.url.clone(), clock.clone());
        let handle = std::thread::spawn(move || record(&path, url, clock, Setup::default()));
        wait_until("run", || ready(&server));
        std::fs::write(dir.path().join(STOP_FILE_NAME), b"stop\n").unwrap();
        handle.join().unwrap().unwrap();
    };
    let store = || SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    run(Act::Stream, &|_| {
        store()
            .latest_verified_tick_receive_ts_us("BTCUSD", &dir.path().join("ticks"))
            .unwrap()
            .is_some()
    });
    let first = clock.now();
    for _ in 0..3 {
        clock.advance(chrono::Duration::hours(1));
        run(Act::Hang, &|server| server.connections() >= 1);
    }
    let mut spans: Vec<_> = store()
        .load_tick_gap_events()
        .unwrap()
        .iter()
        .map(span)
        .collect();
    spans.sort();
    assert!(spans.len() >= 3, "{spans:?}");
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{spans:?}");
    let total = spans
        .iter()
        .fold(chrono::Duration::zero(), |sum, (from, to)| {
            sum + (*to - *from)
        });
    let elapsed = clock.now() - first;
    assert!(
        (total - elapsed).abs() < chrono::Duration::seconds(30),
        "recorded {total}, elapsed {elapsed}"
    );
}

/// An answered ping proves the connection, not the tick source: a gateway may answer while the
/// source is stuck. The gap therefore starts at the last tick.
#[test]
fn a_gap_starts_at_the_last_tick_even_if_pings_were_answered() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::PongsFor(Duration::from_secs(5)),
        _ => Act::Stream,
    });
    let mut rec = start(
        &server,
        &clock,
        Setup {
            gap_threshold_seconds: 1,
            ..Default::default()
        },
    );
    rec.wait("first tick", |rec| rec.last_tick("BTCUSD").is_some());
    let first = rec.last_tick("BTCUSD").unwrap();
    rec.wait("gap row", |rec| !rec.events().is_empty());
    let (_, events, _) = rec.stop();
    assert_eq!(events.len(), 1, "{events:?}");
    let (from, _) = span(&events[0]);
    assert!(
        from - first < chrono::Duration::seconds(1),
        "{first} {from}"
    );
}

/// Without a calendar and without pongs only the silence limit can reveal a dead connection.
#[test]
fn a_silent_feed_is_replaced_without_calendar_and_without_pongs() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |n| match n {
        1 => Act::TickThenDeaf,
        _ => Act::Stream,
    });
    let mut cond = condition("enabled");
    cond.as_object_mut().unwrap().remove("trade_sessions");
    let mut rec = start(
        &server,
        &clock,
        Setup {
            fetch: always(cond),
            ..short_silence()
        },
    );
    rec.wait("gap row", |rec| {
        server.connections() >= 2 && !rec.events().is_empty()
    });
    let (_, events, _) = rec.stop();
    assert!(
        events
            .iter()
            .all(|e| e.event_kind == "DEFERRED_NO_PROVIDER"),
        "{events:?}"
    );
}

/// A provider that never answers pings must not be cut before the silence limit.
#[test]
fn a_quiet_provider_without_pongs_keeps_its_connection() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::TickThenDeaf);
    let rec = start(
        &server,
        &clock,
        Setup {
            gap_threshold_seconds: 1, // pong timeout 1 s, silence limit 20 s
            ..Default::default()
        },
    );
    std::thread::sleep(Duration::from_secs(6));
    let _ = rec.stop();
    assert_eq!(server.connections(), 1);
}

/// The machine slept or the process stalled: that time is a gap even though the connection and
/// the ticks after it look healthy.
#[test]
fn a_stalled_recorder_records_the_time_it_was_not_reading() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| Act::Stream);
    let mut rec = start(&server, &clock, Setup::default());
    rec.wait("first tick", |rec| rec.last_tick("BTCUSD").is_some());
    clock.advance(chrono::Duration::seconds(60)); // threshold 30 s, silence limit 600 s
    rec.wait("gap row", |rec| !rec.events().is_empty());
    let (_, events, _) = rec.stop();
    assert_eq!(server.connections(), 1);
    assert_eq!(events.len(), 1, "{events:?}");
    let (from, to) = span(&events[0]);
    assert!(to - from >= chrono::Duration::seconds(60), "{from} -> {to}");
}

/// AUD-P0-WORKER-35 regression: slow startup (calendar fetch/persistence) or slow initial WS
/// handshake exceeding `gap_threshold_seconds` / `silence_limit` must not emit a bogus startup
/// `GAP` or `PROVIDER_UNAVAILABLE` ("recorder was not reading the feed") row on the first tick.
#[test]
fn slow_startup_and_connect_do_not_emit_false_gap_or_stall() {
    let clock = ShiftedClock::new();
    let server = Server::start(clock.clone(), |_| {
        Act::SlowConnect(chrono::Duration::seconds(3 * FEED_THRESHOLD_SECS))
    });
    let clock_fetch = clock.clone();
    let fetch: ConditionFetcher = Arc::new(move |_| {
        clock_fetch.advance(chrono::Duration::seconds(3 * FEED_THRESHOLD_SECS));
        Ok(condition("enabled"))
    });
    let mut rec = start(
        &server,
        &clock,
        Setup {
            fetch,
            ..short_silence()
        },
    );
    rec.wait("first tick after slow startup", |rec| {
        rec.last_tick("BTCUSD").is_some()
    });
    let (summary, events, _) = rec.stop();
    assert!(
        events.is_empty(),
        "slow startup/handshake must not record false startup gap/stall events: {events:?}"
    );
    assert_eq!(summary.gap_events_recorded, 0);
}

/// P0A-19-A1: a slow start only counts as "recording has not begun yet" when nothing was ever
/// recorded. After a restart, the time until the feed is back is lost data and must be recorded.
#[test]
fn a_slow_restart_records_the_whole_time_without_ticks() {
    let clock = ShiftedClock::new();
    let dir = data_dir();
    let store = || SqliteMarketStore::open(&dir.path().join("aiges.sqlite")).unwrap();
    let ticks_until = || {
        store()
            .latest_verified_tick_receive_ts_us("BTCUSD", &dir.path().join("ticks"))
            .unwrap()
    };
    let run = |act: Act, startup: chrono::Duration| {
        let before = ticks_until();
        let server = Server::start(clock.clone(), move |_| act);
        let clock_fetch = clock.clone();
        let setup = Setup {
            fetch: Arc::new(move |_| {
                clock_fetch.advance(startup);
                Ok(condition("enabled"))
            }),
            ..Default::default()
        };
        let (path, url, clock) = (dir.path().to_path_buf(), server.url.clone(), clock.clone());
        let handle = std::thread::spawn(move || record(&path, url, clock, setup));
        wait_until("a new tick on disk", || ticks_until() > before);
        std::fs::write(dir.path().join(STOP_FILE_NAME), b"stop\n").unwrap();
        handle.join().unwrap().unwrap();
    };
    run(Act::Stream, chrono::Duration::zero());
    assert_eq!(store().load_tick_gap_events().unwrap().len(), 0);

    let last_tick = DateTime::from_timestamp_micros(ticks_until().unwrap()).unwrap();
    clock.advance(chrono::Duration::hours(1));
    // Fetching the conditions and the handshake each take longer than the silence limit.
    run(
        Act::SlowConnect(chrono::Duration::minutes(20)),
        chrono::Duration::minutes(20),
    );
    let mut spans: Vec<_> = store()
        .load_tick_gap_events()
        .unwrap()
        .iter()
        .map(span)
        .collect();
    spans.sort();
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{spans:?}");
    let total = spans
        .iter()
        .fold(chrono::Duration::zero(), |sum, (from, to)| {
            sum + (*to - *from)
        });
    let lost = chrono::Duration::minutes(100);
    assert!(
        (total - lost).abs() < chrono::Duration::seconds(60),
        "last tick {last_tick}: recorded {total}, lost {lost}: {spans:?}"
    );
}
