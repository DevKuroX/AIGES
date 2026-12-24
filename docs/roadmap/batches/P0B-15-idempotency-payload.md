# Batch P0B-15 — Isi payload idempotency job

| Field | Nilai |
|---|---|
| ID | P0B-15 |
| Status | Draft |
| Task | B-07 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/domain/src/job.rs, crates/storage/src/jobs.rs, apps/worker/tests/, docs/reports/P0B-15.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | fix/p0b-15-idempotency-payload |
| Laporan | docs/reports/P0B-15.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Key yang sama dengan cakupan atau versi input berbeda ditolak, bukan dianggap job yang sama.
- **Masalah:** Hash payload hanya memuat jenis job dan parameter.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-19` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-15.md`.
- **Dependensi:** P0B-13 (`Selesai`; file yang sama).
- **Prasyarat owner:** Keputusan isi payload. Saran auditor: tambahkan pasar, instrumen, tim, dan versi input.
- **Di luar scope:** Mengubah siklus status job.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Key sama dengan cakupan berbeda → `IdempotencyConflict`.
  2. Job lama tetap terbaca.

## 2. Wajib dibaca

PRD FR-BOT-05; ARCHITECTURE Bab 5.2

## 3. Keputusan owner yang berlaku

—

## 4. Pekerjaan

1. Terapkan isi payload yang diputuskan owner.
2. Job lama tetap terbaca dengan hash lamanya.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-15.md`.
