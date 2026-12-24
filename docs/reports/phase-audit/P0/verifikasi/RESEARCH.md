MERGE — PR #79 @ 5c23170 (no blockers)

Independent verifier. The code was not written by me. Worktree left clean at the same commit.

## Blockers

None.

## Holiday config v0.2 (written by the lead auditor)

| Check | Result |
|---|---|
| Remaining references to the v0_1 file | None in code, tests or default path. Only docs (N1) |
| Holidays unchanged | Yes. Diff v0.1 -> v0.2 is the version, a comment, `valid_from`, `valid_to`; the two `[[holidays]]` entries are identical |
| TOML comments honest | Yes. Easter 2027 is 28 March, so Good Friday is 26 March; the comment says the window was set by the auditor and awaits the owner. That there is no other full-day closure in the window is a claim, not evidence |
| Real binary, `--holidays-config` = old v0.1 file | rc=1, "unsupported holiday config version" |
| Real binary, path to the deleted v0_1 file | rc=1, "No such file" |
| Real binary, old content saved under the v0_2 name | rc=1, version error. The config is loaded before credentials and network |
| Recorder started in another folder, no v0_2 file | No config, then `holiday_overlay_for` returns `BLOCKED` for forex majors. Proven by unit test only: on Linux the binary stops earlier, at credentials. Crypto still runs, by design |
| v0.1 body relabelled v0.2 | Rejected: missing `valid_from` |
| `valid_from` > `valid_to` | Rejected, indirectly: the list may not be empty and every holiday must lie inside the window |
| Bad, empty or impossible window dates | Rejected |
| Long runs | Calendar is rebuilt at each UTC day change, 14 days ahead, with the config loaded at start. A new TOML needs a restart |
| Window end | Simulated 15 daily refreshes through SQLite with the real EURUSD sessions: 25 Mar 23:00Z OPEN, 26 Mar 00:00Z onward DEFERRED. An older stored calendar saying OPEN for 26 March is not picked |
| Whole window, real EURUSD sessions, 12:00Z each day, 10 Dec 2026 - 30 Apr 2027 | First OPEN 21 Dec 2026, last OPEN 25 Mar 2027; 25 Dec and 1 Jan not OPEN; no OPEN outside the window |

`venue_calendar_window_is_inclusive_at_both_ends` tests `VenueCalendar::covers_date`, not the holiday config. The holiday window has its own test, `venue_holidays_config_rejects_empty_list_and_other_venue`. Both catch an off-by-one.

## Other findings checked

- **01:** one filter covers profile, index regime, Top Mover and evaluation. Removing it from profile or Top Mover, or loosening it, fails tests. Both callers in `runner.rs` pass the real `decision_time`. One neighbouring reader is still unfiltered (N3).
- **03-06:** hold; four mutations killed (03, 05, 06 twice). 04 read plus its test, not mutated. Still no production caller, so unit-level only.
- **07:** p99 = 0 and data after `recorded_at` are rejected; two mutations killed.
- **08:** read, not mutated. Missing turnover gives ABSTAIN insufficient data.
- **19:** stored JSON still loads. For all 9 string ID types the text is still a plain string and round-trips as value, `Value`, reader and map key. Inner fields are private, so stored values already passed `new()`. The 49 storage tests pass. No real database file was available.
- **21, 22:** hold; one mutation each, killed.
- **13, 14, 15:** read plus their tests; not mutated.

## Non-blocking

- **N1 Docs:** the `record-ticks` commands in `docs/reports/P0A-10.md:100`, `docs/reports/P0A-01.md:53` and `docs/roadmap/batches/P0A-01-a11-live-forex.md:52` name the deleted file. Copying them now fails loudly.
- **N2 Register written early:** `docs/reports/bug_finding.md` marks the findings RESOLVED and cites a separate agent for the holiday window before this check was finished. It also says 9 lead-auditor mutations and CI, which I did not verify. "439 test" is correct.
- **N3 Residual look-ahead near 01:** `apps/worker/src/runner.rs` passes the decision-date bar to the Event Gate without the `available_at` filter (baseline: `decision_bar`; SAKSI: `Some(d_bar)`). Not in the locations listed by 01, old behaviour, latent because BEI bars have no `available_at`. Needs its own entry.
- **N4 Quiet end of window:** from 26 March 2027 the recorder keeps running, but disconnects become DEFERRED and restart gaps are not recorded as GAP. The summary counts deferred events; nothing warns that the config has expired. Suggest a startup warning near `valid_to`.
- **N5 Test gaps in `apps/worker/src/recorder_runner.rs`:** three mutations survived: default path back to v0_1 (would still block forex), default-config load error swallowed, and overlay dropped in the daily refresh. The last one would make holidays OPEN after the first midnight. The current code is correct; no test guards it. The refresh also uses `.unwrap_or(None)`, which would drop the overlay on an error; unreachable today because startup blocks first.
- **N6 Loader:** `valid_to = 2099-...` and duplicate holiday dates are accepted.
- **N7 Existing, not from this PR:** only the 7 forex majors get the holiday overlay. Class `Other` (for example a forex cross) can still be OPEN on 25 December.
- **N8 Versioning:** `ENGINE_VERSION` stays `aiges-research-v0.1.0` although 08 and 22 can change decisions. Re-running a baseline replaces old rows with the same `signal_id`; a changed SAKSI run is refused loudly.

## What I ran

- `cargo test --workspace --locked`: 439 passed, 0 failed, 1 ignored. `cargo fmt --check`: clean.
- 23 own mutations, one at a time, each restored: 20 killed, 3 survived (N5).
  - Holiday part: 10 mutations, 7 killed.
  - Rest: 13 mutations, 13 killed.
- 4 temporary probe tests (removed) and 4 runs of the real `aiges-worker` binary.

## Not proven

- Windows, a live recorder run, real BEI data (that test needs sample files), a real existing user database.
- Exness's actual hours on 25 December, 1 January, early-close days and 26 March.
- Clippy and CI: not run or checked by me. The author's 45 mutations: not repeated.
