# Batch P15-01 — P1.5 token otorisasi, kill switch persisten, dan order log minimal

| Field | Nilai |
|---|---|
| ID | P15-01 |
| Status | Selesai |
| Task | P1-E5 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/domain/, crates/storage/, apps/worker/, docs/reports/P15-01.md, docs/roadmap/ |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p15-01-p1e5-token-killswitch |
| Laporan | docs/reports/P15-01.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

> **Catatan paralel:** Dieksekusi paralel dengan `P21-01` (PR `#145`, `crates/execution/`) tanpa irisan file; `Paralel dengan` dibiarkan `—` di header karena `P21-01` di `origin/main` masih `Draft` tanpa deklarasi balik (`roadmap-status` mewajibkan deklarasi simetris).

## 1. MVP

- **Masalah / tujuan:** Membangun fondasi keselamatan eksekusi offline untuk `P1-E5` (parsial): migrasi `0017_execution_safety.sql` (6 tabel append-only), kill switch persisten fail-closed global & per-akun dengan pencabutan atomik token yang belum dipakai, token otorisasi sekali pakai terikat penuh (khusus origin `MANUAL`) yang menghasilkan proof unforgeable `OrderAuthorizationProof`, serta order log minimal sesuai state machine `ARCHITECTURE` Bab 12.4.
- **Di luar scope (sisa `P1-E5` / `P21-02`):** pengiriman order/HTTP client, API endpoint, UI, perhitungan drawdown runtime, emergency exit (`FR-RISK-12`), rekonsiliasi broker, bot, dan pembatalan order entry broker-side (`FR-RISK-11` "mematalkan order entry yang belum terisi" dicatat sebagai `NOT PROVEN` untuk `P21-02`).
- **Dependensi:** Dikerjakan berdasarkan perintah eksplisit owner untuk menyiapkan kontrak keselamatan sebelum `P21-02`.
- **Keputusan owner yang dibutuhkan:** Penetapan nilai TTL token otorisasi (tanpa default tersembunyi di kode; usulan dicatat di laporan `docs/reports/P15-01.md`).
- **Kriteria terima:** PoC konkurensi 8 proses + 10 kriteria terima + 8 uji mutasi `KILLED`.

## 2. Wajib dibaca

- PRD: `FR-RISK-10`, `FR-RISK-11`, `FR-BOT-09`, `FR-BOT-29` (`FR-RISK-12` di luar scope parsial batch ini)
- ARCHITECTURE: Bab 10, Bab 12.4
- ROADMAP: `P1-E5`; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task `P1-E5`

## 3. Keputusan owner yang berlaku

- Scope parsial `P15-01` mencakup: migrasi `0017`, kill switch persisten fail-closed (`FR-RISK-11`, `FR-BOT-09`), token otorisasi sekali pakai `MANUAL` + `OrderAuthorizationProof` di `crates/domain` (`FR-RISK-10`, `FR-BOT-29` d), dan order log minimal (`ARCHITECTURE` Bab 12.4, `FR-BOT-29` b).
- Tidak menyentuh `crates/execution/`, `crates/data/`, migrasi `0016_*`, `/home/ubuntu/aiges/demo/`, `docs/PRD.md`, `docs/ARCHITECTURE.md`, atau `Cargo.lock` (nol dependency baru).
- Tidak ada nilai default TTL tersembunyi di kode; usulan nilai TTL diajukan ke owner di `docs/reports/P15-01.md`.
- Tidak ada nomor akun broker mentah di log, error, atau laporan (hanya `account_id` internal).

## 4. Pekerjaan

1. `crates/domain`: tambah feature internal `storage-mint` dan modul `execution_safety.rs` (tipe kill switch, token otorisasi, `OrderAuthorizationProof` move-only dengan field privat + 3 `compile_fail` doctest, serta state machine order Bab 12.4).
2. `crates/storage`: tambah migrasi aditif `0017_execution_safety.sql` (6 tabel append-only dengan trigger `BEFORE UPDATE`, `BEFORE DELETE`, dan anti-`REPLACE` `BEFORE INSERT` termasuk pengecekan `rowid`), implementasi transaksi `BEGIN IMMEDIATE` di `execution_safety.rs`, serta `inspect_kill_switch_status_from_path` fail-closed.
3. `apps/worker`: tambah subperintah CLI `aiges-worker kill-switch status|on|off --db --scope --reason --actor [--trigger]` (`off` tanpa alasan ditolak).
4. `apps/worker/tests/p1501_execution_safety.rs` dan `crates/storage/src/integrity_tests.rs`: PoC konkurensi 8 proses (50 ronde normal + 50 ronde `SIGKILL` acak), kriteria 1–10, dan uji migrasi v16→v17 + rollback.
5. Perbarui dokumentasi batch, laporan `docs/reports/P15-01.md`, `STATUS.md`, dan `ROADMAP.md`.

## 5. Test dan uji mutasi

- **PoC:** `poc_concurrent_8_processes_50_rounds_and_random_sigkill` (8 proses OS × 50 ronde normal + 50 ronde `SIGKILL` acak, batas < 120 detik).
- **Kriteria 1–10:** `p1501_c1`–`p1501_c8`, `p1501_c10` di `apps/worker/tests/p1501_execution_safety.rs`; `p1501_c9` di `crates/storage/src/integrity_tests.rs`; 3 `compile_fail` doctest `OrderAuthorizationProof` di `crates/domain`.
- **8 Mutasi wajib (log mentah `/home/ubuntu/aiges/lead/ws/neon/mutasi-p1501.log`):**
  1. Lewati cek pakai ulang token (`p1501_c1`).
  2. Ubah `>=` menjadi `>` pada batas expiry (`p1501_c2`).
  3. Abaikan batas volume (`p1501_c3`).
  4. Abaikan batas stop loss (`p1501_c3`).
  5. Aktifkan kill switch tanpa mencabut token (`p1501_c4`).
  6. Perlakukan gagal baca kill switch sebagai tidak aktif (`p1501_c5`).
  7. Terima origin `worker` (`p1501_c6`).
  8. Abaikan pemeriksaan order `UNKNOWN` (`p1501_c7`).

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Kriteria 1–10 terpetakan ke test dan bukti; `FR-RISK-11` broker-cancel `NOT PROVEN` (P21-02); `FR-RISK-12` di luar scope parsial | PASS (parsial) |
| B — Design | `OrderAuthorizationProof` di `crates/domain` tanpa ketergantungan `crates/execution` ke `aiges-storage`; migrasi `0017` aditif; `Cargo.lock` tidak berubah | PASS |
| C — PoC | 8 proses × (50 normal + 50 `SIGKILL` acak) selesai 22,04 detik tanpa pelanggaran single-use | PASS |
| D — Implementation | fmt, clippy `-D warnings`, test workspace, 3 doctest `compile_fail`, 8/8 mutasi `KILLED` | PASS |
| E — System | Regresi seluruh suite + double-run demo (`229d5f32...`/`a97e9b9e...`, baseline `P0B-20`) + SAKSI Python | PASS (live BEI SKIPPED) |
| F — Evidence | Laporan `docs/reports/P15-01.md`, `roadmap-status`, dan `secret-scan` | PASS (menunggu `secret-scan --ref HEAD` sesudah commit) |

## 7. Selesai bila

- Semua gate sesuai scope parsial PASS dan audit independen Critical selesai oleh auditor.
- Status task di [`STATUS.md`](../STATUS.md) dan [`ROADMAP.md`](../ROADMAP.md) diperbarui sesuai bukti (`P1-E5` tetap `Sebagian`).
- Laporan `docs/reports/P15-01.md` ter-commit.
