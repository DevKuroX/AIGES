# Batch P0A-18 — Kunci alami untuk tabel event

| Field | Nilai |
|---|---|
| ID | P0A-18 |
| Status | Draft |
| Task | T0-15 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, docs/reports/P0A-18.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0a-18-natural-keys |
| Laporan | docs/reports/P0A-18.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Ingest ulang batch yang sama tidak menggandakan baris.
- **Masalah:** Corporate action, trading state, dan karantina disimpan tanpa kunci unik. Perlindungan `INSERT OR REPLACE` hanya berlaku per koneksi.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-15` (Medium), `AUD-P0-STORAGE-30` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-18.md`.
- **Dependensi:** P0A-11 (`Selesai`; nomor migrasi dan file yang sama), P0A-13 (`Selesai`; prosedur salinan DB).
- **Prasyarat owner:** PC menyala untuk PoC pada salinan DB. Coding tidak menunggu ini.
- **Di luar scope:** Mengubah migrasi lama, menghapus data owner.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p08 lulus untuk tiga tabel.
  2. Koreksi yang sah tetap tersimpan sebagai versi baru.
  3. DB berisi baris ganda lama tetap bisa naik versi.

## 2. Wajib dibaca

`docs/reports/phase-audit/P0/STORAGE.md` (p08), `verifikasi/STORAGE.md`

## 3. Keputusan owner yang berlaku

K-6.

## 4. Pekerjaan

1. Pasang p08 untuk tiga tabel sebagai test yang gagal.
2. Migrasi baru dengan kunci alami; baris ganda lama dilaporkan, tidak dihapus diam-diam.
3. Trigger yang menolak penimpaan dari koneksi mana pun.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: migrasi berjalan pada salinan DB nyata. Prosedur mengikuti P0A-13.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-18.md`.
