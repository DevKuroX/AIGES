# Batch P0A-17 — Mata uang, satuan spread, dan kalender venue lengkap

| Field | Nilai |
|---|---|
| ID | P0A-17 |
| Status | Draft |
| Task | A-07, A-10 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/adapter.rs, crates/data/src/providers/binance/adapter.rs, crates/data/src/providers/binance/client.rs, crates/data/src/recorder.rs, crates/storage/src/intraday.rs, crates/domain/src/calendar.rs, crates/domain/src/config.rs, config/, Cargo.toml, Cargo.lock, crates/domain/Cargo.toml, apps/worker/Cargo.toml, apps/worker/src/runner.rs, apps/worker/src/binance_job.rs, apps/worker/src/main.rs, apps/worker/src/recorder_runner.rs, apps/worker/tests/, docs/reports/P0A-17.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-12 |
| Branch | fix/p0a-17-provider-currency-units |
| Laporan | docs/reports/P0A-17.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

**Gabungan (25 Des 2026):** memuat P0A-17 lama (mata uang dan spread, A-07) dan P0A-20 (kalender venue, A-10). Keduanya mengubah jalur backfill yang sama (`runner.rs`, `binance_job.rs`) dan harus selesai sebelum ingest ulang P0A-16. Commit dipisah per bagian.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Mata uang instrumen berasal dari provider, spread crypto dilaporkan dalam satuan bermakna, dan kalender venue forex serta crypto lengkap tanpa masa berlaku yang habis diam-diam.
- **Masalah:** Mata uang kuotasi crypto dan saham belum diambil dari `quote_currency`; daftar forex belum dibatasi ke kode ISO; spread crypto dihitung dalam pip. Jendela config libur habis 25 Maret 2027 tanpa peringatan; zona ber-DST tidak didukung; tutup awal 24 dan 31 Des tidak ada; kalender crypto tidak disimpan saat backfill.
- **Temuan yang ditutup:** `AUD-P0-DATA-10` (Medium), `P0A-03-F3`, `AUD-P0-RESEARCH-23`, `AUD-P0-RESEARCH-24`, `F-27`, `F-42` (sisa), `P0A-03-F4`, `F-08` (semua Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-17.md`.
- **Dependensi:** P0A-11 (`Selesai`; file yang sama) dan P0A-12 (`Selesai`; venue kalender Exness).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Registry berversi (P0A-07), saham, kalender ekonomi dan `WARM_UP` (P0A-06).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Tidak ada mata uang yang diturunkan dari potongan simbol, di jalur Exness maupun Binance.
  2. Simbol enam huruf yang bukan pasangan ISO tidak menjadi forex.
  3. Ringkasan crypto memakai bps.
  4. Jendela libur yang hampir habis menghasilkan peringatan.
  5. Batas 17:00 New York benar di kedua sisi pergantian DST.
  6. Tutup awal menghasilkan status tutup.
  7. Job backfill crypto yang asli menyimpan kalender venue-nya.

## 2. Wajib dibaca

PRD FR-DATA-04, FR-RESEARCH-01, FR-EVENT-01, FR-EVENT-07; `docs/reports/phase-audit/P0/DATA.md` (DATA-10); `docs/reports/P0A-03.md` (F3, F4); `verifikasi/RESEARCH.md` (N4, N6)

## 3. Keputusan owner yang berlaku

K-25: libur 25 Des 2026 dan 1 Jan 2027, jendela 20 Des 2026 s.d. 25 Maret 2027, berlaku untuk semua instrumen selain crypto. Komentar "waiting for owner confirmation" di `config/venue_holidays.exness_fx_v0_2.toml` diganti rujukan ke K-25; perubahan isi config menaikkan versinya.

## 4. Pekerjaan

### Bagian A — mata uang dan spread

1. Ambil mata uang kuotasi dan dasar dari metadata provider (`base_currency` dan `quote_currency` di kondisi instrumen Exness, `exchangeInfo` di Binance); kosong → gagal, bukan ditebak. Semua pemanggil registrasi ikut diubah: `runner.rs`, `binance_job.rs`, dan `main.rs`.
2. Batasi kelas forex ke kode ISO.
3. Laporkan spread crypto dalam bps.

### Bagian B — kalender venue

1. Peringatan sebelum jendela libur habis; batas panjang jendela; tolak tanggal ganda.
2. Zona waktu ber-DST (dependency baru didaftar beserta alasannya).
3. Tutup awal diambil dari `trade_sessions` provider. Pada 24 Des 2026 sesi EURUSD tercatat berakhir 21:58:59 UTC.
4. Simpan kalender crypto saat backfill. Nilai ulang `recorded_at` kalender IDX lama (`F-08`).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Fixture dari kondisi instrumen nyata dan test dengan jam tetap.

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
