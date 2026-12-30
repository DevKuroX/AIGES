# Batch P15-02 — P1.5 rekonsiliasi, worker posisi, startup fail-closed

| Field | Nilai |
|---|---|
| ID | P15-02 |
| Status | Review |
| Task | P1-E5 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/, crates/domain/, crates/storage/, docs/reports/P15-02.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya (`0020_account_safety.sql`, versi `20`) |
| Paralel dengan | — |
| Branch | feat/p15-02-p1e5-reconciliation-startup |
| Laporan | docs/reports/P15-02.md |

> **Status Review.** Kode, migrasi `0020_account_safety.sql` (versi `20`, 8 tabel append-only), perbaikan audit `P15-02-A1` s.d. `-A5` (`de025b4`), PoC `SIGKILL` + PoC penghalang dua proses (200 urutan acak), kriteria terima 1–9 + 1–7, dan 16/16 mutasi `KILLED` sudah selesai di atas `origin/main` `05a6261`. Menunggu audit ulang sesi lain sebelum merge.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P1.5 rekonsiliasi, worker posisi, startup fail-closed. Sesudah engine menyala, tidak ada order baru yang bisa disahkan sampai pengguna mengaktifkan entry **dan** rekonsiliasi terbaru `CLEAN` pada engine run aktif. Menutup posisi tidak pernah dihalangi.
- **Dependensi (harus `Selesai` di STATUS):** P15-01
- **Keputusan owner yang dibutuhkan:**
  - `OD-03`: angka batas drawdown harian, mingguan, dan peak-to-trough (`DrawdownLimits` tanpa nilai bawaan di kode).
  - Selang loop rekonsiliasi (`PROPOSED_RECONCILE_INTERVAL_SECS = 15`) dan umur maksimal foto `CLEAN` (`PROPOSED_RECONCILE_MAX_AGE_SECS = 60`).
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti lewat kriteria 1–9, PoC `SIGKILL`, dan 10/10 uji mutasi, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-BOT-09, FR-BOT-13, FR-RISK-14, FR-RISK-18 (runtime). `FR-BOT-06` s.d. `-08` di P15-04, `FR-BOT-10` di P15-03
- ARCHITECTURE: ARCHITECTURE Bab 5, 12
- ROADMAP: P1-E5; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

1. **K-57 (PR `#150`):** P1/P2 dibuka hanya untuk akun demo sampai rilis demo 12 Jan 2027; pelaksana dan auditor wajib sesi berbeda.
2. **Pemisahan `FR-BOT-06/07/08` (PR `#152`):** pengaman posisi bot dipisah ke batch `P15-04` karena eksekutor bot belum ada; `FR-BOT-10` di `P15-03`. Tidak diklaim selesai di `P15-02`.
3. **`OD-03` tetap terbuka:** batas drawdown K-11 (`daily`, `weekly`, `peak`) diterima sebagai config wajib (`DrawdownLimits` tanpa `Default`). Tanpa config, entry gagal tertutup (`drawdown_limits_not_configured`). **K-58 (30 Des 2026)** menetapkan 3% harian, 6% mingguan, 10% dari puncak, hanya akun demo: `config/drawdown_limits.demo_v0_1.toml`. Terhadap syarat owner:
   - Equity dibaca dari broker, termasuk floating. Hari dan minggu berganti 00:00 UTC (minggu mulai Senin).
   - Entry tidak terbuka sendiri; kill switch hanya dibuka manual dengan alasan. Bila hari atau minggunya belum berganti dan batasnya masih terlampaui, ia menyala lagi pada siklus berikutnya.
   - Acuan puncak hanya dihitung ulang saat pengguna membuka kill switch sesudah batas puncak kena, dan dicatat di `drawdown_peak_resets`.
   - Posisi terbuka tidak ditutup otomatis; SL di broker tetap berlaku dan penutupan manual tidak pernah dihalangi. Kebijakan emergency exit (`FR-RISK-12`) belum ada.
   - Keterbatasan: acuan harian adalah pembacaan equity **pertama** hari itu. Bila engine baru menyala siang hari, kerugian sebelumnya di hari itu hanya tertangkap batas mingguan (bila engine sempat menyala minggu itu) dan puncak.
4. **Fakta akun demo Exness (30 Des 2026):** SL yang dihapus kembali sebagai angka `0`, bukan kosong; kode `P15-02` memperlakukan `SL <= 0` sebagai tidak ada.
5. **Usulan konstanta menunggu keputusan owner:** selang rekonsiliasi `15` detik dan umur maksimal `CLEAN` `60` detik (`crates/domain/src/execution_safety.rs`).
6. **Penomoran migrasi:** `0019_api_auth.sql` (PR `#149`) menjadi versi `19`; migrasi batch ini `0020_account_safety.sql` didaftarkan sebagai versi `20` sesudah rebase ke `origin/main` (`870bdda` → `0dca9bb`).

## 4. Pekerjaan

1. **Startup fail-closed (`FR-BOT-09`):** tabel append-only `engine_runs` dan `entry_activation_events`; entry aktif hanya bila aktivasi terbaru akun itu terikat ke `engine_run_id` terbaru. Aktivasi/penonaktifan hanya oleh `MANUAL` dengan alasan wajib; upaya dari `bot`/`worker`/`ai`/`mcp` ditolak dan dicatat.
2. **Rekonsiliasi berkala (`FR-RISK-14`, `FR-BOT-13`):** tabel append-only `reconciliation_runs`, `reconciliation_findings`, dan `position_reconciliation_events` (`CLEAN`, `MISMATCH`, `FAILED`). Menangani posisi broker asing (ack `external` terikat `position_id`/arah/volume), posisi lokal hilang di broker (foto ke-1 `MISMATCH`, foto ke-2 berturut-turut `CLOSED_AT_BROKER` tanpa mengarang sebab/PnL), divergensi volume/SL (ack `divergence` mewajibkan `SL > 0`), posisi AIGES tanpa SL atau `SL <= 0` (alarm + kill switch akun atomik), serta order `UNKNOWN` via `recover_and_reconcile_orders` tanpa kirim ulang.
3. **Gerbang entry tiga titik:** `check_entry_safety_gate_in_tx` dijalankan di dalam transaksi `BEGIN IMMEDIATE` yang sama pada penerbitan token (`issue_authorization_token`), pemakaian token (`verify_consume_preconditions_in_tx`), dan gerbang kirim (`verify_submit_gate_in_tx`). Kode alasan berbeda per sebab; jam mundur dianggap `reconciliation_stale`. Penutupan posisi (`FR-BOT-29` c) tidak pernah dicegat gerbang ini.
4. **Drawdown K-11 (`FR-RISK-18` runtime):** tabel append-only `equity_observations`; tiga horizon (hari UTC `00:00`, minggu Senin UTC `00:00`, puncak-ke-lembah). Mencapai atau melewati batas (`>=`) memicu kill switch akun persisten. `DrawdownLimits` tanpa `Default`.
5. **CLI `aiges-worker account-safety`:** `run --interval --once --drawdown-config --max-age --actor`, `status`, `activate-entry`, `deactivate-entry`, `acknowledge-position`. Kredensial hanya dari env, tidak dicetak. Satu instance per direktori DB kanonis.

## 5. Test dan uji mutasi

- **PoC `SIGKILL` dua proses:** `poc_p1502_two_process_sigkill_and_20_random_rounds` (`apps/worker/tests/p1502_account_safety.rs`) — proses A dibunuh `Child::kill()` di 6 titik deterministik + 20 putaran acak saat proses B mencoba menerbitkan/mengirim order dan menutup posisi. Hasil: `POC_P1502_SUMMARY deterministic_hooks=6 random_rounds=20 leaked_orders=0`.
- **Kriteria terima 1–9:** `c1`–`c7` di `apps/worker/tests/p1502_account_safety.rs`, `p1502_c8_upgrade_v18_to_v20_preserves_rows_and_enforces_append_only` di `crates/storage/src/integrity_tests.rs`, serta regresi `p1501_execution_safety`, `p2102_order_execution`, `p0b06_ewmac_strategy`, `p0b16_strategy_storage`, `aiges-storage`, `aiges-domain`, dan `aiges-risk-event`.
- **10 uji mutasi wajib (log mentah `/home/ubuntu/aiges/lead/ws/neon/mutasi-p1502.log`):**

| # | Mutasi | Harus ditangkap oleh | Verdict |
|---|---|---|---|
| M1 | Abaikan ikatan `engine_run_id` saat cek aktivasi entry | `c1_restart_locks_entry_and_requires_new_run_activation` | KILLED (exit 101) |
| M2 | Anggap status rekonsiliasi `FAILED` sama dengan `CLEAN` | `c6_broker_unreadable_and_missing_drawdown_config_fail_closed` | KILLED (exit 101) |
| M3 | Hapus batas umur rekonsiliasi dan deteksi jam mundur | `c2_every_mismatch_type_blocks_entry_and_clears_when_resolved` | KILLED (exit 101) |
| M4 | Periksa gerbang entry hanya saat token terbit (lewati consume & submit) | `c3_mismatch_after_token_issued_blocks_consume_and_submit` | KILLED (exit 101) |
| M5 | Abaikan posisi broker asing yang belum diakui | `c2_every_mismatch_type_blocks_entry_and_clears_when_resolved` | KILLED (exit 101) |
| M6 | Simpulkan posisi tertutup di broker dari satu foto saja | `c2_every_mismatch_type_blocks_entry_and_clears_when_resolved` | KILLED (exit 101) |
| M7 | Anggap broker `SL=0` sebagai stop loss valid | `c2_every_mismatch_type_blocks_entry_and_clears_when_resolved` | KILLED (exit 101) |
| M8 | Blokir penutupan posisi memakai gerbang keselamatan entry | `c4_close_position_succeeds_when_locked_mismatch_stale_or_kill_switch` | KILLED (exit 101) |
| M9 | Drawdown K-11 memakai `>` bukan `>=` | `c5_three_horizon_drawdown_triggers_persistent_kill_switch_at_exact_boundary` | KILLED (exit 101) |
| M10 | Pasang nilai bawaan tersembunyi saat config drawdown `None` | `c6_broker_unreadable_and_missing_drawdown_config_fail_closed` | KILLED (exit 101) |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance `FR-BOT-09`, `FR-BOT-13`, `FR-RISK-14`, `FR-RISK-18` (runtime), `FR-BOT-29` (b)(c)(d) dipetakan ke test (`FR-BOT-06/07/08` dipisah ke `P15-04`, `FR-BOT-10` di `P15-03`) | PASS (offline mock; akun demo live belum diuji) |
| B — Design | Migrasi aditif `0020_account_safety.sql` (v20), 6 tabel append-only, tanpa ubah `0001`–`0019`, `ExecutionAdapter`, atau `apps/worker/src/api/` | PASS |
| C — PoC | Dua proses nyata + `SIGKILL` (6 titik deterministik + 20 acak): `leaked_orders=0` | PASS |
| D — Implementation | `fmt`, `clippy -D warnings`, test `p1502`/`p1501`/`p2102`/`p0b06`/`p0b16`/`aiges-storage`/`aiges-domain`/`aiges-risk-event`, 10/10 mutasi `KILLED` | PASS |
| E — System | Regresi penuh Linux/Windows/SAKSI Python lewat CI PR | PENDING CI |
| F — Evidence | Laporan 10 bagian, `bug_finding.md` (`P15-02-F1`), `roadmap-status`, dan `secret-scan` | PASS (menunggu `secret-scan` & CI PR) |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P15-02.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
