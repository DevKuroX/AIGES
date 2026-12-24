# Batch P0A-17 — Mata uang dari provider dan satuan spread yang benar

| Field | Nilai |
|---|---|
| ID | P0A-17 |
| Status | Draft |
| Task | A-07 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/adapter.rs, crates/data/src/providers/binance/adapter.rs, crates/storage/src/intraday.rs, apps/worker/src/runner.rs, docs/reports/P0A-17.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | fix/p0a-17-provider-currency-units |
| Laporan | docs/reports/P0A-17.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Mata uang instrumen berasal dari provider, bukan dari potongan simbol, dan spread crypto dilaporkan dalam satuan bermakna.
- **Masalah:** Mata uang kuotasi crypto dan saham belum diambil dari `quote_currency`; daftar forex belum dibatasi ke kode ISO; spread crypto dihitung dalam pip.
- **Temuan yang ditutup:** `AUD-P0-DATA-10` (Medium), `P0A-03-F3` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-17.md`.
- **Dependensi:** P0A-11 dan P0A-15 (`Selesai`; file yang sama).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Registry berversi (P0A-07), saham.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Tidak ada mata uang yang diturunkan dari potongan simbol.
  2. Simbol enam huruf yang bukan pasangan ISO tidak menjadi forex.
  3. Ringkasan crypto memakai bps.

## 2. Wajib dibaca

PRD FR-DATA-04, FR-RESEARCH-01; `docs/reports/phase-audit/P0/DATA.md` (DATA-10); `docs/reports/P0A-03.md` (F3)

## 3. Keputusan owner yang berlaku

—

## 4. Pekerjaan

1. Ambil `base_currency` dan `quote_currency` dari kondisi instrumen; kosong → gagal, bukan ditebak.
2. Batasi kelas forex ke kode ISO.
3. Laporkan spread crypto dalam bps.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Fixture dari kondisi instrumen nyata cukup.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| — | _Dilengkapi auditor sebelum naik ke Siap._ | — |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-17.md`.
