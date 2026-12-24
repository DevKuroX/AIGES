**VERDICT: MERGE** — PR #80, commit `987204f0`. No blocker found.

Independent check. I did not write this code. The author's claims were treated as unproven.

## Blockers
None. I found no data loss or corruption, no High finding (STORAGE-01 to 05) left unfixed, and no realistic permanent stuck state.

## Non-blocking findings

| # | Severity | Finding | Location |
|---|---|---|---|
| N1 | Medium | **A correction never reaches past decisions, but the simulation uses it.** A correction counts from `received_at`, so a 2021 bar corrected today stays wrong for every 2021 decision, permanently. The same SAKSI job then simulates fills on the corrected bars. One run can therefore mix two price versions (for example, a scale or split fix). The author documents the first half, not the mix. Owner should decide the rule; at minimum, flag such runs. | `crates/storage/src/lib.rs:1109`, `:1261`; `apps/worker/src/runner.rs:967` (simulation) and `:1018` (decisions) |
| N2 | Low | **Clock moved backwards.** A changed value with an older `received_at` fails the whole page, and the job ends as `Permanent`. It is not stuck: known values still pass, and a new job works once the clock passes the stored time (probe z1, steps d to f). It would last long only if data was once stored with a clock far in the future. | `lib.rs:201` |
| N3 | Low | **Replay with sub-microsecond time.** `received_at` is stored in microseconds but compared in nanoseconds. Replaying the same in-memory delivery of an older version adds a false correction (v04). In the real jobs each fetch takes a new time, so I did not see this there. | `lib.rs:198` |
| N4 | Low | **A→B→A with one identical `received_at`** keeps B (the third delivery counts as a duplicate). Needs three deliveries in the same microsecond. | `lib.rs:198` |
| N5 | Low | **REPLACE protection is per connection.** A connection without `recursive_triggers` (an external SQLite tool) can still REPLACE rows. The audit also asked for `BEFORE INSERT` triggers; those were not added. Every connection opened by the product code sets the pragma. | `lib.rs:165` |
| N6 | Low | **Old overwritten decision.** If an old run replaced a candidate with ABSTAIN while its ledger row is still `open_at_data_end`, a valid exit is refused as `no_position` (v11). Old data only; the rejection is recorded. A ledger row could count as proof that the signal was a candidate. | `crates/storage/src/exit_events.rs:94` |
| N7 | Low | **Hand-damaged databases do not upgrade.** A NULL `signal_id`, or an orphan in `intraday_bars` or `ledger_segment_refs`, makes 0009 fail and roll back. Data stays intact, but the message does not name the row. The old code always had foreign keys on, so it could not create the orphans. | `migrations/0009_storage_integrity.sql:31` (and the `intraday_bars` and `ledger_segment_refs` copies) |
| N8 | Low | **SAKSI job loads all daily bars once per decision date.** 300,000 rows took 5 to 6 s in a debug build; release not measured. Fine for the 26-day sample, slow for years of data. | `runner.rs:1018` |
| N9 | Low | **Test gaps** (the code is correct today; my probes cover some of them). See the surviving mutations below. | — |

## What I ran

**Regular tests:** `aiges-storage`, `aiges-worker`, `aiges-domain`: 246 passed, 0 failed, 1 ignored. `cargo fmt --check` clean. I did not run clippy or the other crates.

**1. Migration 0009**
- Failed at 45 points (after each block of the SQL): schema and every row stayed equal to version 8 each time.
- Database and WAL copied while the migration was written but not committed: opens as version 8 with all rows, then upgrades.
- Odd rows kept exactly: NULL, empty text, BLOB, text in an integer column, max integer, invalid JSON, `SUSPECT`, a daily bar without a listing. `foreign_key_check` and `integrity_check` clean; opened 3 times, no change.
- **Database written by the real old code** (`origin/main`: ingest, two SAKSI jobs, 8 tick frames): all old columns equal after the upgrade, both segments intact, and appending to an old segment works. Re-running the same jobs gives `duplicate_identical`.
- 300,000 daily bars upgraded in about 2.8 s (debug build).

**2. Correction chains**
- 150 random chains, 2,054 as-of reads at 1 microsecond steps on daily, index and intraday bars: all equal to a simple model. Replaying each older delivery added no row. The summary counts and digest use current rows only.
- Through the real backfill job: a revision gives 1 corrected and 5 duplicates. The final digest equals a new database that saw only the last value.
- An index correction received 1 s after the decision does not change the run; one received exactly at the decision time does.

**3. Decision link and append-only**
- After corrections A→B→A through the real job: 0 orphan ledger rows (this check also requires the record to belong to the same signal).
- 11 SQL ways around append-only (REPLACE, UPSERT, `UPDATE OR REPLACE`, and others) were all refused.

**4. Tick segments**
- 60 appends with failures forced at 4 different points: the file always ended at the indexed length, and all acknowledged ticks stayed readable.
- 527 damaged files (every cut length, one bit flipped in every byte, extra bytes, doubled file): all detected. Append refused every file with a wrong length and never changed it.
- 40 × `kill -9` during appends: 1,417 acknowledged ticks, 0 lost. In 19 cases an unindexed frame was left; that segment is marked and not appended to again.
- **After such a crash the recorder recovers:** each run uses a new segment name (start time to the second), and a new segment works.
- Two writers on one segment: 120 of 120 readable.
- `strace`: the `.atks` file is synced before the SQLite commit.

**5. Exit events**
- Accepted exactly at `issued_at` and `valid_until`; refused 1 ns before `issued_at`. A duplicate stays a duplicate before, during and after the valid period. A reused `event_id` is recorded, and the next valid sequence still applies.

## Mutations (27, using only the PR's own tests)
**18 killed:** 02, 03, 04, 05, 06, 07, 09, 11, 12, 13, 15, 16, 17, 18, 19, 20, 21, 23.

**9 survived:**

| Mutation | Meaning |
|---|---|
| 01 replay of a known version with equal `received_at` | Test gap; v04 only prints this case, no assertion |
| 08 remove `sync_data` | Cannot be seen in a normal test; confirmed with `strace` |
| 10 append to a file shorter than its index | Test gap; v06 covers it |
| 14 migration sets daily `availability_note` to NULL | **Real gap:** the test row has NULL there, so "every column is kept" is not proven by the PR's test. v01 has the same NULL; the old-code database check compares the column, but I did not run this mutation against it |
| 22 digest reads all index versions | Test gap; v03 covers it |
| 24 SAKSI job reads all corporate actions | Equivalent: the event gate filters them again |
| 25 SAKSI job reads current index bars | Test gap; z2 covers it |
| 26 baseline job reads current daily bars | Test gap; checked by reading only |
| 27 `observations_corrected` in job output | Test gap; z1 covers it |

Suggested follow-up: fill every column in the migration test row, and add z1 and z2 to the worker tests.

## Not proven
- Real power loss, Windows behaviour, and full disk.
- A copy of the owner's real database. **Back it up first:** an old binary refuses version 9.
- Recorder delay caused by syncing on each flush.
- The real recorder against a live feed (segment naming and stop on error checked by reading).
- The BEI path with real BEI files.

## Probes
In `/home/claude/audit/out/verify-storage-probes/`: `probes.rs` (v01 to v11), `job_probe.rs` (z1, z2), `upgrade_gen.rs` + `upgrade_check.rs` + `worker_common.rs` (old code to new code), `mut.py`. The header of each file says how to attach it. Use separate target folders for the old and new trees: with a shared one, cargo linked the old library and my first upgrade check was invalid. I repeated it after a clean build; the numbers above are from the repeat.

The worktree is clean at `987204f0`.
