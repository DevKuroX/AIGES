# Batch P0A-20 — Kalender venue: jendela libur, DST, tutup awal, dan crypto

| Field | Nilai |
|---|---|
| ID | P0A-20 |
| Status | Draft |
| Task | A-10 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/domain/src/calendar.rs, crates/domain/src/config.rs, config/, apps/worker/src/runner.rs, apps/worker/src/recorder_runner.rs, apps/worker/tests/, docs/reports/P0A-20.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | fix/p0a-20-venue-calendar-gaps |
| Laporan | docs/reports/P0A-20.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Kalender venue lengkap untuk forex dan crypto, dan masa berlakunya tidak habis diam-diam.
- **Masalah:** Jendela config libur habis 25 Maret 2027 tanpa peringatan; zona ber-DST tidak didukung; tutup awal 24 dan 31 Des tidak ada; kalender crypto tidak disimpan saat backfill.
- **Temuan yang ditutup:** `AUD-P0-RESEARCH-23`, `AUD-P0-RESEARCH-24`, `F-27`, `F-42` (sisa), `P0A-03-F4`, `F-08` (semua Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-20.md`.
- **Dependensi:** P0A-11 dan P0A-15 (`Selesai`; file yang sama).
- **Prasyarat owner:** Konfirmasi jendela libur forex 20 Des 2026 s.d. 25 Maret 2027 dan pemakaiannya untuk semua instrumen selain crypto.
- **Di luar scope:** Kalender ekonomi (P0A-06), `WARM_UP` (P0A-06).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Jendela yang hampir habis menghasilkan peringatan.
  2. Batas 17:00 New York benar di kedua sisi pergantian DST.
  3. Tutup awal menghasilkan status tutup.

## 2. Wajib dibaca

PRD FR-EVENT-01, FR-EVENT-07; `verifikasi/RESEARCH.md` (N4, N6)

## 3. Keputusan owner yang berlaku

Jendela libur 20 Des 2026 s.d. 25 Maret 2027 menunggu konfirmasi owner.

## 4. Pekerjaan

1. Peringatan sebelum jendela habis; batas panjang jendela; tolak tanggal ganda.
2. Zona waktu ber-DST (dependency baru didaftar beserta alasannya).
3. Tutup awal diambil dari `trade_sessions` provider. Pada 24 Des 2026 sesi EURUSD tercatat berakhir 21:58:59 UTC.
4. Simpan kalender crypto saat backfill. Nilai ulang `recorded_at` kalender IDX lama (`F-08`).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Test dengan jam tetap.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-20.md`.
