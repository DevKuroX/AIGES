# Batch P0B-12 — DB dibuka dua proses bersamaan tanpa gagal

| Field | Nilai |
|---|---|
| ID | P0B-12 |
| Status | Berjalan |
| Task | T0-15 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/src/migrations.rs, crates/storage/src/lib.rs, crates/storage/src/integrity_tests.rs, docs/reports/P0B-12.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-12, P0A-13, P0A-17, P0B-10, P0B-13 |
| Branch | fix/p0b-12-db-first-open |
| Laporan | docs/reports/P0B-12.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Membuka DB baru dari dua proses selalu berhasil, dan DB sehat tidak pernah disebut "legacy, hapus manual".
- **Masalah:** Pemeriksaan versi di `migrations::migrate` dan `SqliteMarketStore::open` berjalan di luar transaksi tulis. Proses yang kalah mendapat "table already exists", "database is locked", atau anjuran menghapus DB.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-14` (Medium), `AUD-P0-STORAGE-23`, `-25`, `-29` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-12.md`.
- **Dependensi:** T0-15 (`Selesai`). P0A-11 dan P0B-11 sudah `Selesai`. Boleh bersamaan dengan P0B-13 (K-32): batch itu tidak menyentuh `crates/storage/src/lib.rs`, `migrations.rs`, atau `integrity_tests.rs`, dan batch ini tidak menyentuh `jobs.rs` atau `teams.rs`.
- **Prasyarat owner:** PC menyala untuk mengulang test dua proses di Windows. Tidak ada keputusan yang ditunggu.
- **Di luar scope:** Mengubah file migrasi lama, menghapus atau memperbaiki DB otomatis, `AUD-P0-STORAGE-30`.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p17 lulus 15 dari 15, dan versi dua **proses** (bukan hanya thread) lulus 15 dari 15.
  2. DB legacy sungguhan dan DB dari binary lebih baru tetap ditolak tanpa diubah.
  3. Titik gagal migrasi yang sudah diuji di audit sebelumnya tetap lulus.
  4. Jam mundur: job backfill selesai dan revisi terbaru yang terbaca.

## 2. Wajib dibaca

ARCHITECTURE 8.1, ADR-037; `docs/reports/phase-audit/P0/STORAGE.md` (reproduksi p17) dan `verifikasi/STORAGE.md` (N2–N4)

## 3. Keputusan owner yang berlaku

Tidak ada keputusan baru yang dibutuhkan.

## 4. Pekerjaan

1. Pasang reproduksi p17 sebagai test (jumlah migrasi dibaca dari `MIGRATIONS.len()`), pastikan gagal dulu.
2. Cek tabel versi, cek DB legacy, baca versi, dan verifikasi checksum dilakukan sesudah memegang kunci `IMMEDIATE`. Versi dibaca ulang sebelum tiap migrasi. Satu migrasi tetap satu transaksi.
3. Pergantian ke WAL saat rebutan ditunggu sampai batas `busy_timeout`, bukan langsung gagal.
4. `STORAGE-23`: urutan versi yang bolong ditolak saat open dengan pesan yang menyebut versi yang hilang.
5. `STORAGE-25`: jam PC mundur tidak menggagalkan job backfill; urutan revisi tidak bergantung pada jam saja. Reproduksi dulu dengan jam tiruan. Bila butuh perubahan skema, berhenti dan laporkan.
6. `STORAGE-29`: tambah test storage untuk aturan "koreksi berlaku sejak diterima" pada bar harian.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: kunci SQLite di Windows berperilaku sama dengan di Linux. Prosedur: jalankan test dua proses di PC owner dan di CI Windows, 15 putaran.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kembalikan cek versi ke luar transaksi | p17 |
| M2 | Versi tidak dibaca ulang | p17 |
| M3 | Lewati cek versi bolong | test versi bolong |
| M4 | Lewati cek legacy | test DB legacy |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-12.md`.
