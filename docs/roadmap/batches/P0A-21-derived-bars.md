# Batch P0A-21 — Bar multi-timeframe dari rekaman (FR-DATA-03)

| Field | Nilai |
|---|---|
| ID | P0A-21 |
| Status | Draft |
| Task | A-06 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/data/src/derived_bars.rs, crates/data/src/lib.rs, crates/storage/migrations/, crates/storage/src/, apps/worker/src/runner.rs, apps/worker/src/main.rs, apps/worker/tests/, docs/reports/P0A-21.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0a-21-derived-bars |
| Laporan | docs/reports/P0A-21.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Bar harian dibangun AIGES dari H1 dengan batas hari eksplisit.
- **Masalah:** Agregasi H1 ke harian belum ada, dan tidak ada batch lain yang memuatnya. Strategi harian (`OD-17`) membutuhkannya.
- **Temuan yang ditutup:** `F-10` (High, desain): bar harian broker berisi bar Minggu pendek dan tidak boleh dipakai langsung
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-21.md`.
- **Dependensi:** P0A-11 (`Selesai`; nomor migrasi dan `runner.rs`).
- **Prasyarat owner:** Tidak ada (definisi bar harian sudah diputuskan, K-26).
- **Di luar scope:** Indikator dan strategi (P0B-06).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Hasil sama dengan agregasi manual, bid dan ask terpisah.
  2. Koreksi H1 menghasilkan versi derived baru.
  3. Forex tidak punya bar Sabtu atau Minggu; H1 Minggu terhitung di bar Senin. Crypto tetap tujuh bar per minggu.
  4. Tidak ada bar harian yang tersedia sebelum bar H1 terakhirnya tersedia.

## 2. Wajib dibaca

PRD FR-DATA-03, FR-DATA-06; ARCHITECTURE 7.2, 7.6; keputusan `OD-01` di PRD 15.4

## 3. Keputusan owner yang berlaku

`OD-01`: D1 broker tidak dipakai. K-11: batas hari trading 00:00 UTC. K-26: bar harian memakai batas 00:00 UTC; untuk instrumen yang tutup akhir pekan, bar H1 hari Minggu digabung ke bar Senin. Crypto tetap punya bar tujuh hari. Definisi bar harian strategi dikunci di B-11.

## 4. Pekerjaan

1. Agregasi murni H1 → D1 dengan batas hari dan aturan akhir pekan sebagai parameter wajib.
2. Tabel derived bar yang merujuk input dan versi algoritma.
3. Bar tidak lengkap ditandai, tidak diisi.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: jumlah hari cocok dengan kalender pada DB nyata.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| — | _Dilengkapi auditor sebelum naik ke Siap._ | — |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-21.md`.
