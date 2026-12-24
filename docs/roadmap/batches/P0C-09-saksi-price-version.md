# Batch P0C-09 — SAKSI tidak mencampur versi harga tanpa tanda

| Field | Nilai |
|---|---|
| ID | P0C-09 |
| Status | Draft |
| Task | C-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, crates/saksi-stats/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0C-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0c-09-saksi-price-version |
| Laporan | docs/reports/P0C-09.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Setiap run SAKSI menyatakan versi harga yang dipakai, dan run campuran tidak bisa menjadi bukti.
- **Masalah:** Keputusan memakai bar yang diketahui saat itu, simulasi memakai bar yang sudah dikoreksi, tanpa tanda. Job juga memuat semua bar sekali per tanggal.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-24` (Medium; usul High menunggu owner), `AUD-P0-STORAGE-27` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0C-09.md`.
- **Dependensi:** P0A-11 (`Selesai`; nomor migrasi dan `runner.rs`).
- **Prasyarat owner:** Tidak ada (aturan versi harga sudah diputuskan, K-27).
- **Di luar scope:** Model fill (P0C-01).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Bar yang dikoreksi di antara keputusan dan simulasi menghasilkan tanda.
  2. Run bertanda ditolak oleh pembaca bukti.
  3. Hasil tanpa koreksi identik dengan sebelumnya.

## 2. Wajib dibaca

PRD FR-SAKSI-06, FR-SAKSI-07, NFR-05; `docs/reports/phase-audit/P0/verifikasi/STORAGE.md` (N1, N8)

## 3. Keputusan owner yang berlaku

K-27: keputusan memakai harga yang diketahui saat itu, simulasi memakai harga terbaru, dan run yang mencampur dua versi ditandai serta tidak sah sebagai bukti.

## 4. Pekerjaan

1. Terapkan aturan K-27.
2. Simpan versi harga di hasil run.
3. Muat bar sekali per run.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0C-09.md`.
