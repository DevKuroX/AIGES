# Batch P0A-18 — Kunci alami untuk tabel event

| Field | Nilai |
|---|---|
| ID | P0A-18 |
| Status | Berjalan |
| Task | T0-15 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, apps/worker/tests/p0a18_reingest.rs, docs/reports/P0A-18.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0a-18-natural-keys |
| Laporan | docs/reports/P0A-18.md |

> **Siap sejak 26 Des 2026.** Isinya dicocokkan dengan kode `32790b5`: skema versi 12, migrasi bebas berikutnya 0013. Rancangan kunci, `occurrence`, dan trigger dicoba ulang pada SQLite 3.53 di luar repo; `REPLACE` tanpa pragma ditolak dan baris ganda lama tetap ada. Yang belum dicoba: SQLite bawaan `rusqlite` dan DB nyata.

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Ingest ulang batch yang sama tidak menggandakan baris.
- **Masalah:** `corporate_action_events`, `trading_state_events`, dan `quarantine_records` disimpan tanpa kunci unik. Perlindungan `INSERT OR REPLACE` bergantung pada `PRAGMA recursive_triggers`, yang hanya berlaku per koneksi.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-15` (Medium), `AUD-P0-STORAGE-30` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-18.md`.
- **Dependensi:** P0A-11, P0B-12, P0C-09 (`Selesai`; migrasi terakhir 0012) dan P0A-13 bagian A (merge #104; prosedur salinan DB dan `db_inspect`). Bagian B P0A-13 tidak dipakai. Tidak bersamaan dengan P0A-21 dan P0A-07, karena sama-sama menambah migrasi.
- **Prasyarat owner:** Tidak ada. PoC memakai salinan DB di VPS (K-33).
- **Di luar scope:** Mengubah migrasi lama, menghapus data owner, membersihkan baris ganda lama, menyatukan ejaan `origin_class` (P0A-16).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p08 lulus untuk tiga tabel, juga bila ingest kedua memakai `received_at` yang berbeda. Jumlah baris dan digest DB tidak berubah.
  2. Koreksi yang sah tetap tersimpan sebagai versi baru: `data_version` naik, atau isi berbeda pada `data_version` yang sama.
  3. DB berisi baris ganda lama tetap bisa naik versi. Tidak ada baris yang hilang atau berubah isinya, dan jumlah baris berulang per tabel dilaporkan.
  4. Dua baris yang isinya memang sama di dalam satu batch tetap dua baris.
  5. Dari koneksi **tanpa** `recursive_triggers`, `INSERT OR REPLACE` ditolak di semua tabel append-only dan data lama tetap utuh.

## 2. Wajib dibaca

`docs/reports/phase-audit/P0/STORAGE.md` (p08), `docs/reports/phase-audit/P0/verifikasi/STORAGE.md` (N5); ARCHITECTURE 7.6, 8.1, ADR-037; `crates/storage/migrations/0009_storage_integrity.sql` (pola yang dipakai) dan `0012_saksi_price_versions.sql` (tabel append-only terbaru); `docs/operations/db-backup-upgrade.md`; `docs/reports/P0A-13.md` Bab 5 (hasil upgrade DB nyata); `persist_ingestion` di `lib.rs`; `persist_intraday_page` di `intraday.rs`

## 3. Keputusan owner yang berlaku

K-6 (migrasi DB = Critical, kelas A). K-33 (dikerjakan di VPS). K-27 (tabel versi harga SAKSI tidak berubah isinya).

## 4. Pekerjaan

1. Pasang p08 untuk tiga tabel sebagai test yang gagal.
2. **Kunci alami.** Migrasi baru dengan nomor bebas berikutnya (0013 pada `32790b5`) menambah kolom `occurrence INTEGER NOT NULL DEFAULT 1` di ketiga tabel. Kunci = semua kolom isi + `occurrence`, sebagai `UNIQUE INDEX`.
   - Corporate action: semua kolom kecuali `id`, `received_at`, dan `recorded_at`. Kedua waktu itu berbeda pada tiap ingest.
   - Trading state: semua kolom kecuali `id`.
   - Karantina: semua kolom kecuali `id`, termasuk `run_id`.
   - Kolom yang boleh `NULL` ditulis `COALESCE(kolom, x'00')`, karena `UNIQUE` menganggap setiap `NULL` berbeda. Jangan memakai `''`: teks kosong dan `NULL` adalah nilai yang berbeda.
3. **Arti `occurrence`:** urutan ke-n baris berisi sama di dalam satu panggilan simpan. Ingest ulang menghasilkan urutan yang sama, jadi dilewati. Baris sama yang sah di dalam satu batch tetap tersimpan.
4. **Baris lama.** Migrasi mengisi `occurrence` dengan `ROW_NUMBER() OVER (PARTITION BY <kolom isi> ORDER BY id)` sebelum indeks dibuat. Tidak ada baris yang dihapus. Pengisian `occurrence` memakai `UPDATE`, jadi trigger `no_update` ketiga tabel dibuat sesudahnya, di migrasi yang sama. `StorageReadbackSummary` mendapat field baru berisi jumlah baris dengan `occurrence > 1` per tabel.
5. **Penyimpanan.** `persist_ingestion` dan `persist_intraday_page` melewati baris yang sudah ada dengan `INSERT … SELECT … WHERE NOT EXISTS`. Syaratnya memakai ekspresi `COALESCE` yang sama persis dengan indeks, supaya indeksnya terpakai; buktikan dengan `EXPLAIN QUERY PLAN`. `quarantine_inserted` menghitung baris yang benar-benar masuk.
6. **`ingestion_runs`** di `persist_ingestion` tidak lagi memakai `INSERT OR REPLACE`. `run_id` yang sudah ada dengan digest sama dibiarkan; dengan digest berbeda → error. Baris yang ada tidak ditimpa. `persist_intraday_page` tetap boleh menambah `artifact_count` lewat `UPDATE`; `ingestion_runs` bukan tabel append-only.
7. **Trigger.** Untuk setiap tabel append-only, tambah trigger `BEFORE INSERT … WHEN EXISTS (baris dengan kunci sama)` yang memanggil `RAISE(ABORT, '<tabel> is append-only')`. Periksa **setiap** kunci unik tabel itu, termasuk kolom `INTEGER PRIMARY KEY` dan indeks unik parsial. Daftar tabelnya diambil dari test `append-only` di `integrity_tests.rs` (`append_only_tables_refuse_update_delete_and_replace`; 19 tabel pada `32790b5`, termasuk `saksi_run_price_versions` dan `saksi_decision_price_snapshots` dari 0012), ditambah ketiga tabel event, yang juga mendapat trigger `no_update` dan `no_delete`.
8. **Akibat trigger.** `RAISE(ABORT)` juga menggagalkan `INSERT OR IGNORE` dan `ON CONFLICT DO NOTHING`. Ubah semua pemakaiannya pada tabel append-only menjadi `INSERT … SELECT … WHERE NOT EXISTS`: `raw_artifacts` (`lib.rs:514`, `intraday.rs:208`), `evaluated_research_records` (`lib.rs:2096`), `raw_payloads` (`raw_payloads.rs:573`), `ledger_segment_refs` (`tick_segments.rs:677`), dan penyiapan test `saksi_runs` di `exit_events.rs:775`. Daftar ini dari `32790b5`; cari ulang sebelum mulai.
9. Sesuaikan jumlah dan versi migrasi yang ditulis tetap di test: `lib.rs:3236` dan `integrity_tests.rs:2616` (keduanya 12), serta daftar tabel di test append-only.

Rancangan butir 2, 4, 7, dan 8 sudah dicoba auditor pada SQLite 3.53 di luar repo. Ulangi sebagai test pada SQLite bawaan `rusqlite`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: migrasi berjalan pada salinan DB nyata tanpa kehilangan baris. Prosedur mengikuti `docs/operations/db-backup-upgrade.md` dari P0A-13, pada **salinan** kedua DB owner di VPS: DB BEI `data/aiges-p0a-bei-sample.sqlite` (versi 3) dan DB forex dari paket `migration/aiges-p0a-db1.tar.gz` (versi 4). Jangan pakai `p0a/db1`, karena isinya sudah berubah (`P0A-13-F1`). File sumber hanya-baca dan hash-nya sama sebelum dan sesudah. Catat jumlah baris tiap tabel sebelum dan sesudah, `integrity_check`, `foreign_key_check`, jumlah baris berulang, dan waktu migrasi. Bila upgrade gagal atau ada baris hilang, berhenti dan laporkan.

**Crash dan upgrade wajib:** DB versi 12 berisi baris ganda di tiga tabel → naik versi tanpa kehilangan; migrasi digagalkan di tengah → skema dan isi tetap versi 12; proses dimatikan di tengah ingest lalu diulang → tidak ada baris ganda (binary asli, `p0a18_reingest.rs`); DB dibuka tiga kali → tidak ada perubahan.

**Regresi angka:** ingest sampel BEI di VPS (`AIGES_BEI_SAMPLES_DIR=~/.local/share/AIGES/data/bei-samples`) tetap menghasilkan 2.424 trading state dan jumlah lain yang sama (`p0a_vertical_slice.rs`). Bila jumlahnya turun, berhenti dan laporkan.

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
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di VPS | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-18.md`.
