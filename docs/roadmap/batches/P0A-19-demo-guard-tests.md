# Batch P0A-19 — Test penjaga akun demo dan pelepasan lock

| Field | Nilai |
|---|---|
| ID | P0A-19 |
| Status | Draft |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/recorder_runner.rs, apps/worker/src/daemon.rs, apps/worker/tests/, docs/reports/P0A-19.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | test/p0a-19-demo-guard |
| Laporan | docs/reports/P0A-19.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Penolakan akun real dan pelepasan lock dijaga test, bukan hanya benar di kode.
- **Masalah:** Kedua perilaku benar saat dibaca, tetapi mutasinya tidak tertangkap test mana pun.
- **Temuan yang ditutup:** `AUD-P0-WORKER-30` (Medium), `AUD-P0-WORKER-35` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-19.md`.
- **Dependensi:** P0B-13 (`Selesai`; file yang sama).
- **Prasyarat owner:** PC menyala untuk pengulangan test di Windows. Coding tidak menunggu ini.
- **Di luar scope:** Mengubah perilaku produksi, kecuali bila penyebab `AUD-P0-WORKER-35` terbukti ada di recorder.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Recorder menolak akun non-demo dan jawaban yang tidak terbaca.
  2. Mutasi "penjaga dihapus" tertangkap.
  3. `AUD-P0-WORKER-35`: penyebabnya tertulis dengan bukti dan test itu lulus 100 kali berturut-turut di Windows, atau 500 pengulangan tanpa kegagalan dilaporkan dan statusnya tetap `INCONCLUSIVE`.

## 2. Wajib dibaca

`docs/reports/phase-audit/P0/verifikasi/WORKER.md`

## 3. Keputusan owner yang berlaku

Dependency test baru didaftar beserta alasannya.

## 4. Pekerjaan

1. Server HTTPS tiruan lokal yang menjawab `is_demo=false`, kosong, dan rusak.
2. Test lock saat job masih berjalan.
3. `AUD-P0-WORKER-35`: `silent_feed_while_open_is_a_gap_and_reconnects` gagal sekali di CI Windows. Ulangi test itu di Windows, paling banyak 500 kali. Bila tidak muncul lagi, temuan tetap `INCONCLUSIVE` dan dilaporkan begitu. Bila muncul, cari apakah penyebabnya test atau recorder, baru perbaiki. Menambah retry atau melonggarkan asersi bukan perbaikan.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-19.md`.
