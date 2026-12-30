# Batch P0C-03 — C-03 integritas ledger dua arah dan rekonstruksi independen

| Field | Nilai |
|---|---|
| ID | P0C-03 |
| Status | Selesai |
| Task | C-03 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/0023_saksi_fill_ledger.sql, crates/storage/src/saksi_ledger.rs, crates/storage/src/lib.rs, crates/storage/src/migrations.rs, crates/storage/src/integrity_tests.rs, crates/saksi-stats/src/reconstruct.rs, crates/saksi-stats/src/lib.rs, tests/saksi_reference/reconstruct.py, tests/saksi_reference/test_reconstruct.py, docs/reports/P0C-03.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya (`0023_saksi_fill_ledger.sql`, tabel baru) |
| Paralel dengan | — |
| Branch | feat/p0c-03-c03-ledger-integrity |
| Laporan | docs/reports/P0C-03.md |

> **Status Siap (30 Des 2026, lead).**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** C-03 integritas ledger dua arah dan rekonstruksi independen. Isi task dan acceptance ada di ROADMAP (C-03) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-01
- **Keputusan owner yang dibutuhkan:** —
- **Pindahan dari P0C-01 (30 Des 2026):** kolom uang `saksi_evidence_ledger` lama berbasis rupiah dan `NOT NULL`; migrasinya dikerjakan di batch ini.
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: FR-SAKSI-06, FR-SAKSI-07, SAKSI-C13, TP-07
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-03; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan yang berlaku

1. **`FR-SAKSI-06`, `FR-SAKSI-07`, `SAKSI-C13`, `TP-07`:** append-only, nol yatim di kedua arah, dan pihak ketiga yang hanya memegang ledger dan rekaman harga memperoleh hasil yang sama persis.
2. **Keputusan lead (K-57):**
   - Tabel lama `saksi_evidence_ledger` (rupiah, `NOT NULL`) tidak diubah dan tetap dipakai jalur IDX lama. Hasil baru masuk tabel baru yang membawa mata uang akunnya sendiri.
   - Uang, harga, dan lot disimpan sebagai teks desimal atau titik bulat, tidak pernah `REAL`.
   - Rekonstruksi "independen" dibuktikan oleh evaluator Python, bukan hanya oleh kode Rust yang menulisnya.

## 4. Pekerjaan

1. **Migrasi `0023`**, semuanya append-only (tolak `UPDATE`, `DELETE`, dan `REPLACE`):
   - **run:** versi simulator dan parameter, manifest kanonis beserta hash-nya, hash kumpulan data, asal data (`synthetic`, `recorded`), waktu direkam;
   - **sinyal run:** daftar sinyal yang **harus** punya hasil, ditulis sebelum hasil pertama;
   - **hasil:** run, sinyal, kohor (`primary_signal_quality`, `primary_portfolio_constrained`, `counterfactual_rejected`), akun; masukan lengkap `FillInput` tanpa quote (JSON kanonis dan hash), hash rekaman harga, keluaran lengkap (JSON kanonis dan hash), serta kolom ringkas untuk dicari (status, mata uang, total PnL, R);
   - **penutupan run:** jumlah per status dan per kohor, serta digest seluruh hasil menurut urutan tetap. Sesudah ditutup, run tidak menerima hasil baru.
2. **Penulisan** satu run dalam satu transaksi, atau bertahap dengan penutupan di akhir. Run yang belum ditutup tidak pernah dilaporkan sebagai hasil.
3. **Pemeriksaan integritas** menjawab dengan daftar, bukan hanya jumlah: hasil tanpa sinyal, sinyal tanpa hasil, hash tidak cocok, kolom ringkas berbeda dari JSON, digest penutupan tidak cocok.
4. **Rekonstruksi Rust** (`reconstruct.rs`, fungsi murni): dari baris ledger dan rekaman harga, jalankan ulang `simulate_fill` dan bandingkan hash keluaran. Versi simulator berbeda = `VersionMismatch`, bukan "beda hasil".
5. **Rekonstruksi Python** (`reconstruct.py`, stdlib): membuka SQLite baca-saja dan berkas rekaman harga, menghitung ulang dengan `ref_core`, lalu membandingkan field. Selisih yang sudah dikenal (`P0C-01-A-F3`) dihitung terpisah dan disebut namanya, tidak disembunyikan.

**Di luar scope:** portfolio dan Tier 2 (`P0C-02`), pengisian dari job, tick asli, laporan expectancy. Hasilnya **"Modul saja"** sampai `P0C-02`.

**Tidak boleh disentuh:** migrasi `0001`–`0022`, `crates/saksi-stats/src/fill/`, `crates/risk-event/`, `crates/research/`, `apps/worker/src/ewmac_job.rs`, `ref_core.py`.

## 5. PoC, test, dan uji mutasi

**PoC dulu:** tulis E-05, E-21, dan K-13b ke ledger, tutup run, hapus semua objek di memori, lalu rekonstruksi dari berkas SQLite dan rekaman harga saja, dengan Rust dan dengan Python. Ketiganya harus sama. Kalau ada masukan yang ternyata tidak tersimpan, rancangan tabelnya yang diperbaiki.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Satu field masukan tidak disimpan | rekonstruksi |
| M2 | Hasil tanpa sinyal diterima | integritas |
| M3 | Sinyal tanpa hasil tidak dilaporkan saat penutupan | integritas |
| M4 | Hasil baru diterima sesudah run ditutup | test penutupan |
| M5 | Trigger append-only dihapus pada salah satu tabel | test tabel append-only |
| M6 | Kolom ringkas tidak dibandingkan dengan JSON | integritas |
| M7 | Versi simulator berbeda dianggap sama | rekonstruksi |
| M8 | Urutan hasil mengubah digest penutupan | test digest |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0C-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
