# Batch P21-02 — P2-E1 pengirim order, gerbang pra-kirim, pemulihan, dan rekonsiliasi

| Field | Nilai |
|---|---|
| ID | P21-02 |
| Status | Selesai |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, crates/domain/src/execution_safety.rs, crates/domain/src/lib.rs, crates/storage/migrations/0018_order_execution.sql, crates/storage/src/migrations.rs, crates/storage/src/execution_safety.rs, crates/storage/src/lib.rs, crates/storage/src/integrity_tests.rs, crates/execution/Cargo.toml, crates/execution/src/lib.rs, crates/execution/src/exness.rs, crates/execution/src/mutation.rs, crates/execution/src/probe_cleanup.rs, crates/execution/examples/exness_demo_order_probe.rs, apps/worker/Cargo.toml, apps/worker/src/lib.rs, apps/worker/src/orders.rs, apps/worker/tests/p0b06_ewmac_strategy.rs, apps/worker/tests/p0b16_strategy_storage.rs, apps/worker/tests/p1501_execution_safety.rs, apps/worker/tests/p2102_order_execution.rs, docs/roadmap/batches/P21-02-p2e1-order-state-machine.md, docs/reports/P21-02.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya (0018_order_execution.sql, aditif murni; 0001–0017 tidak disentuh) |
| Paralel dengan | — |
| Branch | feat/p21-02-p2e1-order-state-machine |
| Laporan | docs/reports/P21-02.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P2-E1 state machine order, token, rekonsiliasi eksekusi. Isi task dan acceptance ada di ROADMAP (P2-E1) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P21-01, P15-01 (`49ddf1b`, migrasi `0017` terkunci)
- **Keputusan owner yang dibutuhkan:** `OD-10` tetap terbuka (cukup satu akun demo, tanpa rancangan multi-akun)
- **Kriteria terima:** 10 kriteria pada prompt batch `P21-02` + PoC SIGKILL + 10/10 mutasi `KILLED` + penutupan `P15-01-A5`, `P15-01-A6`, `P15-01-A7`, dan `P21-01-A5`.

## 2. Wajib dibaca

- PRD: FR-BOT-13, FR-BOT-18, FR-BOT-19, FR-BOT-20, FR-BOT-22, FR-BOT-24, FR-BOT-29 (c, e), FR-RISK-10, FR-RISK-11, FR-RISK-14, FR-RISK-21
- ARCHITECTURE: ARCHITECTURE Bab 12
- ROADMAP: P2-E1; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan [`P15-01-audit.md`](../../reports/P15-01-audit.md), [`P21-01-audit.md`](../../reports/P21-01-audit.md)

## 3. Keputusan owner yang berlaku

- Batch `P21-02` dibuka lead untuk rilis 12 Jan 2027 di atas `origin/main` `49ddf1b` (PR #146 / `P15-01` merged; migrasi `0017` terkunci).
- `OD-10` (multi-akun) tetap terbuka: satu akun demo saja, tanpa desain multi-akun.
- Audit wajib menutup `P15-01-A5`, `P15-01-A6`, `P15-01-A7`, dan `P21-01-A5`. `P21-01-A6` (pemindahan crate klien) bukan bagian batch ini.
- Tidak ada koneksi ke Exness, tidak membaca `~/.config/aiges`, tidak menjalankan `exness_demo_order_probe`, tidak menyentuh `/home/ubuntu/aiges/demo/`.
- Tidak ada subcommand CLI yang mengirim order; tidak ada API/UI/bot/live/pending order; nol dependency eksternal baru (`Cargo.lock` hanya 3 tepi dependensi internal workspace).

## 4. Pekerjaan

- **A. Gerbang pengiriman (`crates/storage`, migrasi `0018_order_execution.sql`):**
  - 4 tabel append-only baru (`order_submissions`, `order_broker_updates`, `position_close_requests`, `position_close_events`). Migrasi `0001`–`0017` tidak diubah.
  - `verify_submit_gate_in_tx` di dalam transaksi `BEGIN IMMEDIATE` memeriksa kill switch efektif (fail-closed) dan aktivasi sejak token diterbitkan (`P15-01-A5`), batas expiry dan clock rollback (`P15-01-A5`), serta tidak adanya order lain akun tersebut yang berstatus `SUBMITTED`/`ACKNOWLEDGED`/`UNKNOWN` (`P15-01-A6`).
  - `begin_order_submission` menurunkan `idempotency_key` deterministik dari `order_id` dan menyimpan `order_submissions` + `SUBMITTED` **sebelum** panggilan jaringan. Gagal = `REJECTED` beserta alasan, 0 request jaringan.
- **B. Pengikatan (`crates/execution`):**
  - Mengganti `OrderAuthorization` sementara dengan `aiges_domain::OrderAuthorizationProof` (by value).
  - `verify_open_request_against_proof` memverifikasi 6 pengikatan (`origin == MANUAL`, `account_id`, `symbol`, `direction`, `volume`, `stop_loss`, `reference_price` vs `worst_price` Buy/Sell) sebelum jaringan.
  - `amend` dihapus dari trait produksi `ExecutionAdapter` (`amend_for_test` hanya di `test-support`).
  - `probe_cleanup` dibatasi `#[cfg(any(test, feature = "test-support"))]` (`P21-01-A5`), disertai doctest `compile_fail`.
- **C. Pengirim (`apps/worker/src/orders.rs`):**
  - `submit_manual_order`: (1) konsumsi token + otorisasi atomik; (2) commit `SUBMITTED` + `idempotency_key`; (3) panggil `adapter.open_position` tepat sekali (tanpa retry); (4) `Accepted` → catat `operation_id` lalu poll; `Confirmed` → verifikasi snapshot (SL cocok → `FILLED`/`Protected`; tanpa SL → `UNPROTECTED`, `PROTECTION_ALARM`, kill switch akun aktif otomatis `FR-RISK-21`); `Rejected` → `REJECTED`; `Unknown`/timeout → `UNKNOWN`.
- **D. Pemulihan dan rekonsiliasi (`FR-BOT-13`, `FR-RISK-14`):**
  - `recover_and_reconcile_orders`: `SUBMITTED` dan `ACKNOWLEDGED` → `UNKNOWN` saat start (idempoten). Rekonsiliasi lewat `operation_id` bila tersedia, atau pencocokan snapshot (mengabaikan `broker_position_id` yang sudah diklaim dan posisi lebih lama dari `submitted_at - tolerance_secs`). Tepat 1 cocok → `FILLED` (`Protected`/`Unprotected`+alarm+kill switch); 0 atau ≥2 cocok → tetap `UNKNOWN` (tidak pernah menganggap snapshot kosong sebagai "tidak terkirim"). Tidak pernah mengirim ulang.
- **E. Menutup posisi (`FR-BOT-29` c):**
  - `close_manual_position`: tetap berjalan saat kill switch global/akun aktif; tercatat persisten; 1 request; hasil tidak pasti = `UNKNOWN`; ditolak hanya bila akun memiliki order `SUBMITTED`/`ACKNOWLEDGED`/`UNKNOWN` atau error pra-kirim.
- **F. Pembatalan pending order (`FR-RISK-11`):**
  - **Tidak berlaku (N/A)** di batch ini karena hanya mendukung order market; pending entry order tidak ditambahkan.
- **G. Pembersihan `P15-01-A7`:**
  - `audit_proof_mint_boundaries` dihapus dari kode produksi `crates/domain/src/execution_safety.rs` dan dipindahkan ke test (`apps/worker/tests/p1501_execution_safety.rs`), dilengkapi penjaga sumber batas pengiriman order di `apps/worker/tests/p2102_order_execution.rs`.

## 5. Test dan uji mutasi

- PoC (`apps/worker/tests/p2102_order_execution.rs::poc_p2102_sigkill_every_point_and_30_random_rounds`): server HTTPS TLS lokal `127.0.0.1:0` dengan deduplikasi `EXN-IDEMPOTENCY-KEY`, `Child::kill()` (kompatibel Windows & Linux) di 5 titik deterministik `CrashHookPoint` + 30 putaran waktu acak (`random_with_pos=7`, `random_zero_pos=23`), selesai dalam 27,03 detik (< 120 detik).
- Kriteria 2–10: `c2_a5_...`, `c3_a6_...`, `c4_proof_binding_...`, `c5_uncertain_outcomes_...`, `c6_reconciliation_...`, `c7_filled_without_sl_...`, `c8_close_position_...`, `c9_real_account_flip_...`, `c10_source_guard_...`.
- 10 mutasi wajib dijalankan ke `/home/ubuntu/aiges/lead/ws/neon/mutasi-p2102.log` (`10/10 KILLED` menunggu konfirmasi akhir di `docs/reports/P21-02.md`).

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Kriteria 1–10 dipetakan ke test otomatis; `FR-RISK-11` pending cancel dicatat N/A (hanya order market) | PASS |
| B — Design | `OrderAuthorizationProof` by value, `amend` keluar dari trait produksi, `probe_cleanup` di `test-support`, `audit_proof_mint_boundaries` di test saja, migrasi `0018` aditif tanpa sentuh `0001`–`0017` | PASS |
| C — PoC | 11 titik SIGKILL deterministik (5 terlindungi + 3 tanpa SL + 3 tutup sebagian) + 30 putaran acak (`4` berposisi, `19` tanpa posisi, `7` tutup sebagian) dengan jam broker dipotong detik & digeser `−3s`, 32,04 s (< 120 s) | PASS |
| D — Implementation | `fmt`, `clippy -D warnings`, `build`, doctests (`aiges-domain` 5/5, `aiges-execution` 6/6, `aiges-storage` 1/1), `p2102_order_execution` 16/16, `p1501_execution_safety` 16/16, dan `20/20` mutasi `KILLED` (`M1–M20`) | PASS |
| E — System | Rebase bersih di atas `origin/main` `8775e17`, suite workspace penuh, double-run `ewmac_synthetic_demo` digest cocok (`229d5f32...` / `a97e9b9e...`, `SP03_UNIQUE_TRIALS=0`), SAKSI Python 38/38 OK + self-check OK | PASS |
| F — Evidence | Laporan `docs/reports/P21-02.md`, `ROADMAP_STATUS_OK`, log mutasi mentah `/home/ubuntu/aiges/lead/ws/neon/mutasi-p2102.log`, `secret-scan` di langkah commit | PASS |

## 7. Selesai bila

- Semua gate PASS dan audit independen lead selesai sebelum merge.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P21-02.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
