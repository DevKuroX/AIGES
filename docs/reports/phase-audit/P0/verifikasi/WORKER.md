**VERDICT: DO NOT MERGE** — PR #81, commit `92dfb1ef`. Two blockers.

I did not write this code. The author's claims were treated as unproven. Linux only; no real provider was contacted.

## Blockers

### B1 — On a quiet market the recorder disconnects itself and loses ticks it used to record

- **Where:** `apps/worker/src/recorder_runner.rs:1292-1301` (reconnect after 15 s without a tick), `:1296` (each one counts as a failure), `:1163-1166` (the counter resets only after 30 s on one connection), `:1106-1115` (the wait doubles, up to 60 s).
- **What happens:** 15 s without a tick closes a healthy connection. A feed that often pauses for 15 s or more keeps being cut before it reaches 30 s, so the wait climbs to 60 s and stays there. Ticks sent during the wait are lost. WebSocket pings from the server do not count as a sign of life.
- **Measured** with the production defaults (`RecorderTiming::default()`, 15 s threshold), 1,500 s in real time, one instrument, local server:

| Feed | Threshold | Ticks sent | Recorded | Connections | Time marked as gap |
|---|---|---|---|---|---|
| One tick every 20 s | 15 s (this PR) | 75 | **22** (71% lost) | 23 | 1,488 s |
| One tick every 20 s | off (old behaviour) | 75 | 75 | 1 | 0 |
| AUDUSD-like | 15 s (this PR) | 197 | **142** (28% lost) | 40 | 1,239 s |
| AUDUSD-like | off (old behaviour) | 197 | 197 | 1 | 0 |

  "AUDUSD-like" is a synthetic series fitted to the interval figures in `docs/reports/P0A-01.md:83`: median 1.6 s, p95 33 s, max 118 s (report: 1.5 / 31.6 / 121.5 s).
- **Realistic case:** recording one quiet pair, or a small watchlist in the Asian session, around rollover, or on a holiday eve. The loss is recorded as `GAP`, so it is not silent, but the recorder causes it. With all 7 majors it should be much rarer; I have no whole-feed interval data to put a number on it.
- **What the author said:** `FIX-WORKER.md` point 2 mentions that one quiet pair "can still trigger a reconnect". It does not mention the climb to 60 s or the lost ticks.
- **Assumption:** my server does not resend the last price on subscribe. Whether Exness does is unknown. That would shorten the gaps, but ticks sent during the wait would still be lost.
- **Steps:** copy `verify-worker-probes/vwk_probe.rs` to `apps/worker/tests/`, then `VWK_SECS=1500 cargo test -p aiges-worker --locked --test vwk_probe q3_long -- --ignored --nocapture`.
- **Suggested fix:** before cutting a silent feed, send a ping and wait for the pong. If the pong arrives, keep the connection and use a much longer limit before reconnecting. Do not raise the wait for a connection that delivered ticks. Add a test with a slow but healthy feed that expects zero lost ticks.

### B2 — The secret-scan gate fails on this commit

- **Where:** `apps/worker/tests/recorder_loop.rs:277` (rule `credential_assignment`) and `:278` (rule `unmasked_exness_account_id`). CI runs the same command at `.github/workflows/ci.yml:103`.
- **Steps:** `cargo run --locked -p aiges-worker --bin aiges-audit -- secret-scan --ref HEAD`
- **Result:** `findings=4`, exit code 1: the same two lines in the current files and in git history. `FIX-WORKER.md` claims 0 findings.
- **Impact:** no real secret leaked; both values are test dummies. But CI stays red.
- **Suggested fix:** build the dummy values so the scanner does not match them, and amend the commit. A follow-up commit alone is not enough, because the scan also reads history. Do not widen the allowlist for this.
- **Newer author commits:** the author's local branch is now at `3da5860` (amended commit plus one more). It differs from the reviewed commit only in `recorder_loop.rs`. The history scan at that commit has 0 findings, so B2 looks fixed there. I did not scan its checked-out files or run its tests. **B1 is unchanged**, because `recorder_runner.rs` is identical.

## Non-blocking findings

| # | Severity | Finding | Location |
|---|---|---|---|
| N1 | Medium | **Finding 01 remains when the calendar answers `DEFERRED`.** A half-open connection is then never replaced: 1 connection and 1 tick in 20 s with a 1 s threshold (probes d1, d2). The time is recorded as `DEFERRED_NO_PROVIDER`, so it is visible. **From 26 March 2027 this covers every forex major**, because the holiday config ends on 25 March and is read only at start. It also happens if `trade_sessions` cannot be parsed. Not a blocker because the old code did the same and it needs an expired or missing calendar. Best fixed together with B1. | `recorder_runner.rs:1294`, `:806` |
| N2 | Medium | **Forex crosses are `OPEN` on 25 December.** Confirmed: on 25 Dec 2026 EURUSD is `CLOSED`, EURGBP is `GAP` and the recorder reconnects repeatedly. Only the 7 majors get the holiday overlay. Older behaviour, but this PR now adds reconnects and false gap rows. It applies in two days. | `recorder_runner.rs:349`; `crates/data/src/recorder.rs:70-88` |
| N3 | Medium | **No test guards the holiday overlay in the daily refresh.** The code is correct today: `.unwrap_or(None)` is gone, the config is loaded once, a bad file stops the start, and a missing overlay is an error for majors. But removing the overlay from the refresh (V01), from its argument (V02) or from startup (V03) passes all tests. Probe h2 catches V01 and can be adopted. | `recorder_runner.rs:664`, `:879`, `:1379` |
| N4 | Medium | **Restarts without a new tick write overlapping gaps.** Each start records again from the last stored tick. Three restarts gave 6 rows with 6 overlaps; adding them up counts the same hours several times. The old code did this too when the market was open; now it also happens after a restart while closed. | `recorder_runner.rs:607-652` |
| N5 | Low | **The access point is found only once, at start.** The recorder now retries forever, so if Exness moves it, the recorder keeps calling the old address. The old code exited. By reading. | `recorder_runner.rs:1118` |
| N6 | Low | **A storage error still ends the recorder** (for example a database locked for more than 5 s), and ticks still in memory are not flushed. The next start records the gap. Older behaviour, by reading. | `recorder_runner.rs:1218`, `:1435` |
| N7 | Low | **Clock moved backwards** (20 s) gives overlapping gap rows. Without that, 6 random runs with forward jumps gave no overlap and no negative row. | `recorder_runner.rs:750` |
| N8 | Low | **Stop file:** a stop written between taking the lock and clearing the old file is lost although `stop-daemon` reports success. Not hit in 60 tries. `stop-daemon` also reports success when a CLI job holds the lock, but that job ignores it. | `daemon.rs:77-84`; `main.rs:528-548` |
| N9 | Low | **CLI lock follows the folder of the path given.** A symlink to the database in another folder bypasses it. `--db :memory:` leaves an `engine.lock` in the current folder, and a mistyped folder is now created. | `main.rs:374-381` |
| N10 | Low | **`bug_finding.md` already says `RESOLVED` with "CI Windows dan Linux"** and an independent verifier. That was written before this check. | `docs/reports/bug_finding.md` |

## What I checked and found working

- **Outages:** refused connections, HTTP 403, hung handshake, dropped and silent feeds are survived. Every accepted tick was on disk after stop.
- **Stop latency (recorder):** at most 0.5 s in the strike pause, silent, streaming and hung-handshake states.
- **Secrets:** no account number, API key or private key in the summary, error text or database (4 states). The repository scan does fail on test dummies (B2). The diff adds no order path. The demo guard is still called, but no test covers it (V15, which the author also states).
- **Stop right after start:** 60 of 60 daemons stopped, exit code 0.
- **Job stuck between checkpoints** (real binary, blocked file read): the daemon ended after 20.1 s. While it waited, a second daemon and a CLI job were refused. The process was gone afterwards, so two engines never wrote at once. The next start ran the job as attempt 2; with `max_attempts=1` it became `TIMED_OUT`.
- **Lock:** released after `kill -9`; a folder symlink is recognised as the same folder.
- **Timeout:** counted per attempt from the claim time; cancel is checked before timeout and stop.
- **`service_windows.rs` (reading only):** the stop flag is in memory and shared before the handler is registered, so a stop before `Running` is kept. I found no fault. On an OS shutdown Windows may kill the service before the 20 s are over; the next start then recovers the job.

## What I ran

- `cargo test -p aiges-worker --locked`: 120 passed, 0 failed. `cargo fmt --check`: clean. I did not run clippy or the other crates.
- Repeats: `recorder_loop` 5 times idle and 6 times with 6 busy loops on 2 cores; `t0_16_engine_host` and the worker unit tests 6 times each under the same load. No failure.
- Probes: `verify-worker-probes/vwk_probe.rs`, `engine_probe.sh`, `engine_stuck_job.sh`. In `engine_probe.sh`, part E2 did not block as intended; `engine_stuck_job.sh` replaces it.

**Mutations: 18, of which 4 killed and 14 survived.** All restored.

| Result | Mutations |
|---|---|
| Killed | V04 silence not recorded at stop; V12 old stop file kept by the recorder; V13 stop makes the job fail permanently; V17 no calendar retry on the same day |
| Survived | V01-V03 holiday overlay (see N3); V05 wait never reset after a stable connection; V06 rejected tick is not a sign of life; V07 later outage start; V08 silence counter not reset after an outage; V09 stop ignored during the wait; V10 HTTP 5xx counted as a strike; V11 lock released with a job still running; V14 check for silence at the next tick removed; V15 demo guard removed; V16 reconnect only if all markets are open; V18 closed market does not end an outage |

The survivors are test gaps, not faults in the current code. V05, V09, V11 and V15 are the most useful to cover. V05 is part of B1.

## Not proven

- **Windows:** nothing was compiled or run there. CI must be green on Windows first.
- **Possible Windows test failure:** `outage_longer_than_the_strike_threshold_...` needs at least 3 failed connects in 2.5 s. On Windows a refused local connection can take about 2 s, so it may fail there. This is from general knowledge, not tested. The author's newer commit `3da5860` says it handles slow refused connects on Windows; I did not verify it.
- Real Exness behaviour: price on subscribe, pings, rejection format, holiday hours, runs over several days.
- How often all 7 majors together are silent for 15 s.
