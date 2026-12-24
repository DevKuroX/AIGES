# VERIFY-MT5: PR #82, `research/poc/mt5-bridge`

HEAD checked: `5cf6a4a41867b6896f7ee5a402933132d184cd1b7f9cb647e0c20b0d76ad78db`. Worktree is unchanged.

## Verdict: MERGE

No blocker. There is no order, login or account-number path, the README numbers match the JSON, and the four cited pages support the stated facts.

One judgement call: the demo check in the Python worker runs only at startup (N1). Strictly, check 1 ("no path can run on a non-demo account") is therefore not fully met. I rate it non-blocking because the worker can only read ticks and bars. Fix it before the first run on the owner's PC.

## Blockers

None.

## Non-blocking (most important first)

**N1. The demo check is not repeated after startup.** `mt5_worker.py:33-38` checks `trade_mode` once. With a fake `MetaTrader5` module that switches to REAL during the first tick, the second tick was still answered. The README says "Akun selain demo ditolak" without that limit.
- Fix: check `account_info().trade_mode` in `tick` and `bars`, or write "diperiksa saat mulai".
- `initialize()` without a login uses the last trading account. If that account is real, the terminal may open it before the worker refuses.
- The EA checks only in `OnInit`. What `ACCOUNT_TRADE_MODE` returns with no account connected is not documented on the page I read, so also refuse when `ACCOUNT_LOGIN` is 0 (without printing it).

**N2. The harness can wait forever.** TCP reads have a 10 s timeout; the Python pipe has none. A worker that sleeps kept the harness blocked until my 20 s limit killed it. `accept()` in `ea` mode has no timeout either. This matters for the planned "terminal killed / internet lost" tests, and it is a difference between modes that the README's "kondisi uji dibuat sama" does not mention.

**N3. Real `ea` mode may stall on its second connection.** `bench` connects, drops, then connects again. The EA reconnects only if `SocketIsConnected` turns false, and it returns early when `SocketIsReadable` is 0. The official pages do not say how a remote close is reported. If it is not noticed, the EA idles and the harness waits in `accept()`. Test this first on Windows.

**N4. `python -I` ignores per-user packages.** `-I` sets `no_user_site=1` (confirmed). If `pip install MetaTrader5` lands in the user folder, the worker fails with `ModuleNotFoundError`. Use a venv and `--python`, or note it in the README.

**N5. Two timing labels are slightly off.** The effect is too small to change any conclusion.
- "Mulai sampai siap" also includes killing the peer (`main.rs:222-223`). In a scratch copy this added about 0.1-0.2 ms (EA) and 0.3-0.9 ms (Python).
- "Peer mati sampai tick pertama dari peer baru" starts after kill, wait and detection (`main.rs:249-261`). It is really "respawn to first tick", as the JSON key says.

**N6. In real mode, `startup_ms` will not be comparable.** `ea` includes the time a person takes to attach the EA; `python` includes a possible terminal launch. Do not put them side by side.

**N7. "Transport bukan pembeda" needs "di terminal tiruan" in the same sentence.** The README's own hypothesis is 10-16 ms per round trip for the real EA, which would be a difference. The limits paragraph below it covers this, so it is not a false claim. The broker network latency it compares with was not measured or cited.

**N8. Smaller points.**
- `order_op_refused` is true for any error, including a dead peer. It should check the "operation not allowed" text. I confirmed the real refusal directly for the worker; the unit test covers the EA stub.
- The Python worker does not call `symbol_select`, while the EA calls `SymbolSelect`. A symbol outside Market Watch may work in one mode only.
- The EA ignores the return value of `EventSetMillisecondTimer`.

## Results by check

**1. Safety.** Operations are a fixed list (`ping`, `tick`, `bars`) in all three peers. There is no trade function, no login or password argument, and no account number in any output. The TCP server binds to 127.0.0.1 only. With the fake module, REAL, CONTEST and "no account" were refused at startup. Exception: N1.

**2. Numbers.** All recomputed from the 6 JSON files (3 per mode, n = 5,000, all `stub: true`, `os: linux`).

| Measure | EA: README / JSON | Python: README / JSON | Match |
|---|---|---|---|
| Tick p50, µs | 31-32 / 31.2-31.6 | 37-38 / 37.4-38.0 | yes |
| Tick p99, µs | 58-63 / 57.5-63.0 | 62-72 / 62.1-71.5 | yes |
| Bars per second, thousand | 395-416 / 395.3-416.2 | 383-404 / 383.2-404.2 | yes |
| Startup median, ms | 1.1-1.5 / 1.1, 1.2, 1.5 | 18-19 / 18.05, 18.45, 18.55 | yes |
| New peer to first tick, ms | 1.5-1.6 / 1.51-1.64 | 19-20 / 19.2-20.3 | yes |
| Peer memory | 4 MB / 4,060-4,116 KiB | 14 MB / 13,832-13,868 KiB | yes |
| Death seen as error; order refused | yes / all true | yes / all true | yes |

INCONCLUSIVE and BLOCKED are the right labels. The README says clearly that these are not MT5 latencies.

**3. Links.** All four pages were readable (some as stored copies).

| Page | Stated fact | Result |
|---|---|---|
| SocketCreate | EA and script only, 128 per program | confirmed (page excludes indicators, does not mention services) |
| EventSetMillisecondTimer | about 10-16 ms at best | confirmed, for real-time mode |
| initialize | can launch the terminal, uses the saved password, `path` selects the terminal | confirmed |
| PyPI | Windows wheels only | confirmed |

For PyPI, WebFetch returned an old copy (5.0.6) that lists a source archive. The live PyPI JSON shows 5.0.6231: 9 `win_amd64` wheels, no source archive, and no non-Windows wheel in any release.

**4. Harness.** Fair for a stub test: same requests, same 106 bytes per bar, same client code, same percentile method (nearest rank, correct). The remaining differences are TCP against pipe and Rust against Python, and the README discloses that the EA stub is Rust. The few-microsecond gap is not a stable ranking: in the committed files, tick p50 with 3 peers is 8-24 µs, lower than the 31-38 µs with one peer, so scheduling affects these numbers a lot. The README does not report the 3-peer figures.

**5. MQL5.** I read it against the official socket signatures and found no obvious compile error. The loops in `Reply`, `Field` and `OnTimer` all end, including after a failed send. A failed connect blocks for at most 1 s per try. Open risk: N3.

## What I ran

- `cargo test --locked`: 2 passed.
- Release build, then `ea --stub --n 200` and `python --stub --n 200` to stdout: both exit 0. Timings were not used for the verdict.
- Worker with `order_send`, `login`, `__init__` and invalid JSON: all refused. Without `--stub` on Linux: exits 1 (package missing).
- Fake-terminal, sleeping-worker and teardown probes, in `/home/claude/audit/out/verify-mt5-probes/`.

## Not proven

- Nothing was tested with MetaEditor, Windows or a real MT5 terminal. The EA has never been compiled.
- N1 used a fake module. Whether the real package follows an account switch in the terminal was not tested.
- The JSON files do not record build type or commit, so "build release" for the committed runs cannot be confirmed from them.

## Re-check, 2026-12-24

HEAD checked: `7068d53a99c13159ea02eda198d1f9771478b0cd4763cfbcef452ba8bfc8c469`. Scope: `git diff 5cf6a4a HEAD` only (4 files; `main.rs` and `results/` unchanged). Worktree is unchanged.

### Verdict: MERGE

No blocker. The earlier judgement call (N1) is closed: check 1 is now met in the code, subject to "Not proven" below.

**Demo check, Python worker.** `_demo_only()` runs first in `_digits()`, which both `tick` and `bars` call before any read. With the fake module switching to REAL during the first tick:
- The later ticks and the later `bars` were all refused, and the fake terminal logged no read after the switch.
- The result was the same when the fake returns no account after `shutdown()`; the message then becomes "no account is logged in".
- Starting on REAL, CONTEST or no account is still refused.
- Through the Rust harness, a switch at tick 10 ended the run with "peer refused" and exit code 1.

The tick during which the switch happens is still answered, because the check comes before the read. That is one price read at most.

**Demo check, EA.** `DemoOnly()` is called in `OnInit` and in `Answer`, before `SymbolSelect` and every read. I found no obvious compile error: both properties are read with `AccountInfoInteger`, as the official page shows. It also refuses when the login is 0, and it does not print the login.

**README.**
- "Ditolak saat mulai dan sebelum setiap pembacaan" matches the code in both peers.
- The transport conclusion is now limited to the stub terminal, and the unsupported broker-latency comparison is gone (N7 closed).
- The new limits section correctly covers N2, N3, N4 and N6.
- The venv steps follow the right pattern. On Linux, a venv with the fake package worked through the harness with `--python` and `-I` (exit 0). The Windows commands were not run.

**Also re-run:** `cargo test --locked` 2 passed; both stub modes exit 0.

### Non-blocking

- The README says a stuck EA makes the harness wait forever. That is true before the EA connects; after that, the 10 s TCP read timeout applies. The wording is on the cautious side.
- The worker does not refuse login 0 as the EA does. It relies on `account_info()` returning None when no account is logged in.
- N5 and N8 are still open and still minor.

### Not proven

- The EA is still uncompiled, and nothing was tested on Windows or with a real MT5 terminal.
- The account switch was tested with a fake module only, not with the real `MetaTrader5` package.
