# Batch P0A-16 — Ingest ulang forex dan crypto ke DB baru, baseline digest baru

| Field | Nilai |
|---|---|
| ID | P0A-16 |
| Status | Draft |
| Task | A-07 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | research/p0-a/exness-h1-backfill/, docs/reports/P0A-16.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | docs/p0a-16-reingest-forex-crypto |
| Laporan | docs/reports/P0A-16.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Histori forex dan crypto dibangun ulang dengan kode sekarang, dan digest-nya menjadi baseline baru.
- **Masalah:** Baseline lama `c696b8a6…` dibuat sebelum harga dipetakan ke grid provider, dan DB lama menyimpan `origin_class` dua ejaan.
- **Temuan yang ditutup:** `P0A-03-F1` (High; kode sudah benar, baseline belum), `F-31`, `AUD-P0-STORAGE-21`, `AUD-P0-STORAGE-26` (Low), `P0B-03-F1` (Low). Bukti untuk `P0A-04-F2` (Medium, K-34)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-16.md`.
- **Dependensi:** P0A-11, P0A-12, P0A-17, P0A-18 (`Selesai`), dan P0A-13 bagian A (sudah merge; bagian B soal Windows Service tidak dipakai di sini). P0A-17 termasuk kalender crypto yang disimpan saat backfill; tanpa itu ingest harus diulang.
- **Prasyarat owner:** Izin backfill dari VPS (K-33). DB baru di VPS menjadi salinan utamanya. DB lama tidak dihapus. P0A-17 menghapus ketergantungan pada minggu saat backfill dijalankan (`AUD-P0-DATA-15`).
- **Di luar scope:** Mengubah kode, menghapus DB lama, saham.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Dua folder data memberi digest identik.
  2. Selisih terhadap DB lama terjelaskan per simbol.
  3. Satu ejaan `origin_class` di seluruh DB baru.
  4. 0 kali 429, dan tidak ada job gagal permanen.

## 2. Wajib dibaca

`docs/reports/P0A-03.md`; `docs/reports/phase-audit/P0/DATA.md`

## 3. Keputusan owner yang berlaku

—

## 4. Pekerjaan

1. Backfill 7 forex major dan BTCUSD, ETHUSD ke DB baru; dua kali ke dua folder data.
2. Bandingkan jumlah bar dengan DB lama dan jelaskan setiap selisih, termasuk satu bar USDCHF (`F-31`).
3. Catat jumlah 429 dan 401 kode 1001 dari laporan setiap job, beserta jumlah permintaan dan lamanya (`P0A-04-F2`, `P0A-03-F2`).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: hasil ingest reproducible dengan kode sekarang.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-16.md`.
