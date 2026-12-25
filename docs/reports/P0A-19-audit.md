# Laporan Audit — Batch P0A-19 (PR #107)

| Field | Nilai |
|---|---|
| PR | [#107](https://github.com/DevKuroX/AIGES/pull/107) (`test/p0a-19-demo-guard` → `main`) |
| SHA dasar | `827f266` |
| Commit diaudit | `1551c18`; kode akhir sesudah fix auditor `afbe598` |
| Fix auditor | `afbe598` (kode produksi recorder, A1) |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Verifikator | Agen terpisah berkonteks baru, hanya untuk `afbe598` (Bab 6) |
| Tanggal | 25 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau di SHA kepala |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux pada `1551c18`: 643 lulus, 0 gagal, 1 ignored (sudah ada sebelumnya), sama dengan laporan pembuat. Sesudah fix auditor: 24 dari 24 test `recorder_loop` di Linux, suite penuh lewat CI. Python SAKSI 38/38 |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | 13 file: 12 di `Touches` ditambah file batch itu sendiri. Tanpa migrasi |
| Dependency | `rcgen`, `rustls`, dan `tokio-rustls` hanya di `[dev-dependencies]` |
| Test lama | Tidak ada asersi yang dilonggarkan; hanya pesan kegagalan yang ditambah |
| Status | `roadmap-status` OK |
| Secret | `secret-scan --ref HEAD`: 0 temuan. Sertifikat dan kunci dibuat saat test berjalan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Akun non-demo dan jawaban rusak ditolak | PASS | 7 jawaban buruk lewat klien asli dan server HTTPS lokal: tidak ada permintaan lain, tidak ada kalender atau tick, ketiga lock lepas |
| 2. Mutasi penjaga dihapus tertangkap | PASS | Mutasi M1 |
| 3. `AUD-P0-WORKER-35` | PASS sesudah A1 | Log run GitHub dibaca auditor: 3 dari 500 gagal sebelum fix, 0 dari 500 sesudahnya. Diulang pada kode akhir (Bab 3) |
| 4. Lock saat job tertahan dan saat berhenti bersih | PASS | Mutasi M6; kedua `engine.lock` dan `engine.ready` diperiksa |
| 5. Binary produksi tanpa celah uji | PASS | `cargo tree -p aiges-worker -e features,normal`: 0 kemunculan `test-tls-extra-root` dan `rcgen`. `connect_exness_demo_with` bersifat `pub` untuk test, tetapi tidak ada perintah CLI yang memanggilnya dengan pemuat lain |

## 3. Pengulangan Windows pada kode akhir

Kode recorder berubah sesudah bukti pelaksana diambil, jadi test `silent_feed_while_open_is_a_gap_and_reconnects` diulang dengan cara yang sama: runner `windows-latest`, branch sementara (sudah dihapus), run [`51827893896`](https://github.com/DevKuroX/AIGES/actions/runs/51827893896) pada `afbe598` ditambah file workflow saja.

| Kelompok | Total | Lulus | Gagal |
|---|---|---|---|
| Tanpa beban, 1 | 125 | 125 | 0 |
| Tanpa beban, 2 | 125 | 125 | 0 |
| Semua inti sibuk, 1 | 125 | 125 | 0 |
| Semua inti sibuk, 2 | 125 | 125 | 0 |

## 4. Uji mutasi

Semua yang tertangkap gagal saat test berjalan, bukan saat kompilasi.

| Mutasi | Hasil |
|---|---|
| M1, M2, M5, M6 | Tertangkap |
| Auditor 1: semua instrumen dianggap baru (bug A1 dikembalikan) | Tertangkap |
| Auditor 2: titik awal instrumen baru dan lanjutan tertukar | Tertangkap |
| Auditor 3: tick pertama dibandingkan ke `alive_at` (bug WORKER-35 dikembalikan) | Tertangkap |
| Auditor 4: deteksi macet dimatikan | Tertangkap |
| Auditor 5: macet hanya dihitung sesudah membaca | Lolos. Bedanya hanya macet yang melewati batas kurang dari 500 ms; dampaknya kecil, tidak ditambah test |
| Auditor 6: macet hanya dihitung sebelum membaca | Tertangkap |

M3, M4, dan M7 tidak diulang auditor; hasilnya dari laporan pembuat.

## 5. Temuan

### `P0A-19-A1` (Medium, menahan) — waktu startup sesudah restart hilang tanpa jejak — diperbaiki

- **Expected:** waktu pasar buka tanpa rekaman selalu tercatat (`NFR-07`, ARCHITECTURE: kegagalan feed menghasilkan `GAP` atau `PROVIDER_UNAVAILABLE`).
- **Actual di `1551c18`:** celah restart dicatat sampai engine mulai, lalu fix `AUD-P0-WORKER-35` menggeser titik awal semua instrumen ke waktu tersambung. Waktu di antaranya tidak dicatat siapa pun. Test auditor: 100 menit tanpa tick, 60 menit tercatat. Loop recorder di `main` lulus test yang sama, jadi ini regresi PR.
- **Dampak:** dengan setelan produksi, muncul bila waktu dari engine mulai sampai tick pertama melewati 300 detik, misalnya mesin tidur saat startup atau provider lambat menjawab.
- **Fix `afbe598`:** titik awal hanya digeser untuk instrumen yang belum pernah direkam. Instrumen yang sudah punya tick tetap dihitung sejak engine mulai.
- **Test:** `a_slow_restart_records_the_whole_time_without_ticks`, gagal sebelum fix dan lulus sesudahnya.

### `P0A-19-F1` (Medium, terbuka) — dari pelaksana

Penjaga demo di jalur backfill belum punya test serupa. Dicatat di registry; belum punya batch.

### `P0A-19-A2` (Low, belum terbukti) — potongan diam satu instrumen

Butir C verifikator di Bab 6: hanya dari membaca kode, tidak direproduksi, dan kodenya tidak diubah PR ini.

### Catatan

Pada rekaman pertama (belum ada tick sama sekali), waktu sebelum tersambung sengaja tidak dicatat sebagai celah, karena rekaman memang belum dimulai. Handshake di bawah batas diam juga tidak lagi dicatat sebagai `PROVIDER_UNAVAILABLE` (butir A verifikator).

## 6. Verdict verifikator (`afbe598`, disalin utuh)

> **Verdict: YES, afbe598 is safe to merge as far as this commit goes.** I found no defect introduced by it. Worktree restored: `git status --porcelain` empty, HEAD afbe598.
>
> **Ran**
> 1. Full `recorder_loop` at HEAD: 24 passed, 0 failed (41.9 s).
> 2. Production part reverted, committed tests kept: it compiles, and `a_slow_restart_records_the_whole_time_without_ticks` fails at run time (recorder_loop.rs:1238, "recorded PT3600s, lost PT6000S"). `slow_startup_and_connect...` still passes. After restoring, all 3 `slow_` tests pass.
> 3. Nine temporary probes (since removed), each run on afbe598, 1551c18 and the origin/main (827f266) `recorder_runner.rs`. They compare recorded time per instrument with expected time and check for overlap. No overlap in any probe on any version.
>    - Correct at HEAD, time lost on the parent: resumed BTC + new ETH with a slow start (BTC 100 min, ETH 0 rows); resumed ETH that sends no ticks for a whole run, then a third run; slow restart with no tick at all, stop, then a third run; market closed at start with the slow start running into the open session (only the open 30 min added).
>    - Correct at HEAD and on the parent: slow restart then silent feed; first connect gets 403 then succeeds; closed at start with the tick while still closed (no extra GAP).
>    - origin/main also covers the resumed time, but gives the new ETH a false 40 min PROVIDER_UNAVAILABLE and fails the WORKER-35 test.
>
> **Observations, not caused by afbe598**
> - A. Resumed instrument, 5 min handshake, limit 600 s: no row for those 5 min on HEAD or the parent; origin/main records PROVIDER_UNAVAILABLE. It comes from the earlier PR change to `last_pass` (its diff matches 92d76bb). It is below the silence limit, so within the contract. With defaults (limit 15 s x 20 = 300 s, connect timeout 20 s) a handshake alone should lose about 20 s at most.
> - B. New instrument, slow start (20 min), then a silent feed: the GAP starts at `now_utc`, so it includes the start time. Same on all three versions; not a slow start alone, so not a contract breach.
> - C. From reading only: when an outage begins, a piece of one instrument's silence before `alive_at` that is at or under the limit is dropped, even if the total exceeds the limit. That code is unchanged by the PR.
>
> **Not checked:** the rest of the PR, Windows, repeated runs for flakiness, clippy, other test targets, FX/holiday calendars or missing calendars combined with a slow restart, corrupt segments, backward clock jumps, real Exness.

## 7. Yang tidak dibuktikan auditor

- Server Exness asli. Semua test memakai server lokal dan kredensial palsu.
- Mesin yang benar-benar tidur saat startup; waktunya dimajukan lewat jam test.
- Laptop owner. Bukti Windows berasal dari runner GitHub.
