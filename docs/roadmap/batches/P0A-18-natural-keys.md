# Batch P0A-18 — Kunci alami untuk tabel event

| Field | Nilai |
|---|---|
| ID | P0A-18 |
| Status | Draft |
| Task | T0-15 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, apps/worker/tests/p0a18_reingest.rs, docs/reports/P0A-18.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0a-18-natural-keys |
| Laporan | docs/reports/P0A-18.md |

> **Status Draft.** Isinya lengkap terhadap kode `2e436d4`. Yang menahan: **P0A-13 bagian A belum merge**, dan P0C-09 lebih dulu karena keduanya menambah migrasi. PoC batch ini memakai panduan salinan DB (`docs/operations/db-backup-upgrade.md`) dan alat `db_inspect` yang dibuat P0A-13. Tidak ada keputusan owner yang ditunggu. Saat bagian A merge, cocokkan lagi nomor migrasi dan nama fungsi (P0B-12 mengubah `migrations.rs` dan `lib.rs`), lalu ubah ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Ingest ulang batch yang sama tidak menggandakan baris.
- **Masalah:** `corporate_action_events`, `trading_state_events`, dan `quarantine_records` disimpan tanpa kunci unik. Perlindungan `INSERT OR REPLACE` bergantung pada `PRAGMA recursive_triggers`, yang hanya berlaku per koneksi.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-15` (Medium), `AUD-P0-STORAGE-30` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-18.md`.
- **Dependensi:** P0A-11 (`Selesai`; migrasi terakhir 0011), P0A-13 bagian A (**belum** merge; prosedur salinan DB dan `db_inspect`; bagian B tidak dipakai batch ini). Tidak bersamaan dengan P0B-12, P0A-21, atau P0C-09 karena file atau nomor migrasinya sama. Urutan yang disarankan: sesudah P0B-12.
- **Prasyarat owner:** PC menyala untuk PoC pada salinan DB. Coding tidak menunggu ini.
- **Di luar scope:** Mengubah migrasi lama, menghapus data owner, membersihkan baris ganda lama, menyatukan ejaan `origin_class` (P0A-16).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p08 lulus untuk tiga tabel, juga bila ingest kedua memakai `received_at` yang berbeda. Jumlah baris dan digest DB tidak berubah.
  2. Koreksi yang sah tetap tersimpan sebagai versi baru: `data_version` naik, atau isi berbeda pada `data_version` yang sama.
  3. DB berisi baris ganda lama tetap bisa naik versi. Tidak ada baris yang hilang atau berubah isinya, dan jumlah baris berulang per tabel dilaporkan.
  4. Dua baris yang isinya memang sama di dalam satu batch tetap dua baris.
  5. Dari koneksi **tanpa** `recursive_triggers`, `INSERT OR REPLACE` ditolak di semua tabel append-only dan data lama tetap utuh.

## 2. Wajib dibaca

`docs/reports/phase-audit/P0/STORAGE.md` (p08), `docs/reports/phase-audit/P0/verifikasi/STORAGE.md` (N5); ARCHITECTURE 7.6, 8.1, ADR-037; `crates/storage/migrations/0009_storage_integrity.sql` (pola yang dipakai); `persist_ingestion` di `lib.rs`; `persist_intraday_page` di `intraday.rs`

## 3. Keputusan owner yang berlaku

K-6 (migrasi DB = Critical, kelas A).

## 4. Pekerjaan

1. Pasang p08 untuk tiga tabel sebagai test yang gagal.
2. **Kunci alami.** Migrasi baru dengan nomor bebas berikutnya (0012 pada `2e436d4`) menambah kolom `occurrence INTEGER NOT NULL DEFAULT 1` di ketiga tabel. Kunci = semua kolom isi + `occurrence`, sebagai `UNIQUE INDEX`.
   - Corporate action: semua kolom kecuali `id`, `received_at`, dan `recorded_at`. Kedua waktu itu berbeda pada tiap ingest.
   - Trading state: semua kolom kecuali `id`.
   - Karantina: semua kolom kecuali `id`, termasuk `run_id`.
   - Kolom yang boleh `NULL` ditulis `COALESCE(kolom, x'00')`, karena `UNIQUE` menganggap setiap `NULL` berbeda. Jangan memakai `''`: teks kosong dan `NULL` adalah nilai yang berbeda.
3. **Arti `occurrence`:** urutan ke-n baris berisi sama di dalam satu panggilan simpan. Ingest ulang menghasilkan urutan yang sama, jadi dilewati. Baris sama yang sah di dalam satu batch tetap tersimpan.
4. **Baris lama.** Migrasi mengisi `occurrence` dengan `ROW_NUMBER() OVER (PARTITION BY <kolom isi> ORDER BY id)` sebelum indeks dibuat. Tidak ada baris yang dihapus. `StorageReadbackSummary` mendapat field baru berisi jumlah baris dengan `occurrence > 1` per tabel.
5. **Penyimpanan.** `persist_ingestion` dan `persist_intraday_page` melewati baris yang sudah ada dengan `INSERT … SELECT … WHERE NOT EXISTS`. `quarantine_inserted` menghitung baris yang benar-benar masuk.
6. **`ingestion_runs`** tidak lagi memakai `INSERT OR REPLACE`. `run_id` yang sudah ada dengan digest sama dibiarkan; dengan digest berbeda → error. Baris yang ada tidak ditimpa.
7. **Trigger.** Untuk setiap tabel append-only, tambah trigger `BEFORE INSERT … WHEN EXISTS (baris dengan kunci sama)` yang memanggil `RAISE(ABORT, '<tabel> is append-only')`. Periksa **setiap** kunci unik tabel itu, termasuk kolom `INTEGER PRIMARY KEY` dan indeks unik parsial. Daftar tabelnya diambil dari test `append-only` di `integrity_tests.rs` (tabel ber-trigger `no_update`), ditambah ketiga tabel event, yang juga mendapat trigger `no_update` dan `no_delete`.
8. **Akibat trigger.** `RAISE(ABORT)` juga menggagalkan `INSERT OR IGNORE` dan `ON CONFLICT DO NOTHING`. Ubah semua pemakaiannya pada tabel append-only menjadi `INSERT … SELECT … WHERE NOT EXISTS`: `raw_artifacts` (`lib.rs`, `intraday.rs`), `evaluated_research_records` (`lib.rs`), `raw_payloads` (`raw_payloads.rs`), `ledger_segment_refs` (`tick_segments.rs`), dan penyiapan test `saksi_runs` di `exit_events.rs`.
9. Sesuaikan jumlah migrasi yang ditulis tetap di test `lib.rs` (`assert_eq!(count, 11)`).

Rancangan butir 2, 4, 7, dan 8 sudah dicoba auditor pada SQLite 3.53 di luar repo. Ulangi sebagai test pada SQLite bawaan `rusqlite`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: migrasi berjalan pada salinan DB nyata tanpa kehilangan baris. Prosedur mengikuti `docs/operations/db-backup-upgrade.md` dari P0A-13, pada **salinan** kedua DB owner. Catat jumlah baris tiap tabel sebelum dan sesudah, `integrity_check`, `foreign_key_check`, jumlah baris berulang, dan waktu migrasi. Bila P0A-13 menemukan kegagalan upgrade, berhenti dan laporkan.

**Crash dan upgrade wajib:** DB versi 11 berisi baris ganda di tiga tabel → naik versi tanpa kehilangan; migrasi digagalkan di tengah → skema dan isi tetap versi 11; proses dimatikan di tengah ingest lalu diulang → tidak ada baris ganda (binary asli, `p0a18_reingest.rs`); DB dibuka tiga kali → tidak ada perubahan.

**Regresi angka:** ingest sampel BEI di PC tetap menghasilkan 2.424 trading state dan jumlah lain yang sama (`p0a_vertical_slice.rs`). Bila jumlahnya turun, berhenti dan laporkan.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Indeks unik salah satu tabel dihapus dan baris disimpan tanpa cek | p08 tabel itu |
| M2 | `received_at` ikut kunci corporate action | p08 dengan waktu berbeda |
| M3 | Kunci hanya memakai `data_id` dan `data_version` | test isi berbeda pada versi sama |
| M4 | `occurrence` selalu 1 | test dua baris sama dalam satu batch |
| M5 | `COALESCE` dihapus dari kunci | p08 dengan kolom `NULL` lewat SQL langsung |
| M6 | Migrasi menghapus baris ganda lama | test upgrade |
| M7 | Trigger satu tabel dihapus | test `REPLACE` tanpa pragma, diulang per tabel |
| M8 | Trigger hanya memeriksa kunci utama | test `REPLACE` lewat kunci unik lain |
| M9 | `ingestion_runs` kembali `INSERT OR REPLACE` | test `started_at` pertama bertahan |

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
