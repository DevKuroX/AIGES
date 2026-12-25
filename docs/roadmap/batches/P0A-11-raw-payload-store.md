# Batch P0A-11 — Simpan payload mentah provider dan normalisasi ulang dari situ

| Field | Nilai |
|---|---|
| ID | P0A-11 |
| Status | Berjalan |
| Task | A-07 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, apps/worker/src/runner.rs, apps/worker/src/binance_job.rs, apps/worker/src/main.rs, apps/worker/tests/a06_exness_backfill.rs, apps/worker/tests/aud_p0_data_backfill.rs, apps/worker/tests/t0_16_engine_host.rs, apps/worker/tests/raw_payload_store.rs, docs/reports/P0A-11.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | P0A-12, P0A-13, P0B-10 |
| Branch | feat/p0a-11-raw-payload-store |
| Laporan | docs/reports/P0A-11.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Setiap halaman API tersimpan utuh sebelum dinormalisasi, dan DB bisa dibangun ulang dari situ tanpa mengunduh lagi (ARCHITECTURE 7.6).
- **Masalah:** `page.raw_bytes` hanya dipakai menghitung hash (`runner.rs:1440`, `binance_job.rs:176`), lalu hilang. Hash tidak bisa diverifikasi dan salah normalisasi tidak bisa diperbaiki dari sumber.
- **Temuan yang ditutup:** `AUD-P0-DATA-12` (Medium; usul High menunggu owner)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-11.md`.
- **Dependensi:** A-06 (`Selesai`), T0-15 (`Selesai`). Tidak bersamaan dengan P0B-11, P0B-12, atau P0B-13 karena file dan nomor migrasinya sama. Urutan yang disarankan: sesudah P0B-11.
- **Prasyarat owner:** Untuk PoC ukuran: PC menyala, Tailscale aktif, dan kredensial demo di Windows Credential Manager. Coding tidak menunggu ini.
- **Di luar scope:** Mengisi payload untuk data lama yang tidak punya mentah, tick recorder, retensi, ingest ulang nyata (P0A-16).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Byte hasil dekompresi menghasilkan `sha256_hex` yang sama dengan catatan DB, untuk Exness dan Binance (JSON dan ZIP).
  2. DB hasil bangun ulang punya digest kanonis identik dengan DB asal.
  3. Proses dimatikan di antara tulis file dan commit: dijalankan lagi, tidak ada baris ganda atau rujukan ke file yang tidak ada.
  4. Satu byte file dirusak → bangun ulang menolak.
  5. `secret-scan` bersih, dan nomor akun dummy di fixture tidak muncul utuh di DB maupun nama file.

## 2. Wajib dibaca

PRD FR-DATA-01, FR-DATA-06; ARCHITECTURE 7.6, 8.1; `docs/reports/phase-audit/P0/DATA.md` (DATA-12)

## 3. Keputusan owner yang berlaku

K-9: payload hanya untuk riset pribadi dan tetap lokal di data dir. Tidak ada keputusan baru yang dibutuhkan.

## 4. Pekerjaan

1. Modul baru di `crates/storage/src/` (crate itu sudah memakai `flate2`). `<data_dir>` = folder tempat file SQLite berada, disimpan `SqliteMarketStore` saat `open`, karena `execute_job` hanya menerima store. DB in-memory tidak punya folder: backfill di atasnya wajib diberi folder eksplisit, bukan diam-diam melewati penyimpanan. File `<data_dir>/raw/<provider>/<2 huruf awal hash>/<sha256>.gz`. Hash dihitung dari byte asli sebelum kompresi. Tulis ke file sementara, sync, lalu rename. Bila file sudah ada, isinya diverifikasi, bukan ditimpa.
2. Migrasi baru: tabel append-only untuk payload (hash, provider, ukuran asli dan terkompresi, path relatif) dan tabel append-only halaman (`job_id`, urutan, hash, locator tersamar, `received_at`, versi pipeline). Trigger menolak `UPDATE` dan `DELETE`.
3. Urutan wajib: file tersimpan → satu transaksi DB untuk halaman, bar, dan checkpoint. Gagal menyimpan file berarti halaman tidak dinormalisasi.
4. Locator di DB memakai nomor akun tersamar. Header, signature, dan API key tidak pernah disimpan.
5. Perintah CLI baru membangun DB baru dari payload tersimpan tanpa jaringan, memakai `received_at` asli. File hilang atau hash tidak cocok → gagal dan menyebut halamannya.
6. Tidak ada dependency baru.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: ukuran penyimpanan masih wajar. Prosedur: backfill nyata BTCUSD H1 30 hari di PC, ukur ukuran asli dan gzip, hitung perkiraan untuk 7 pair sejak 2019. Bila Exness tidak terjangkau, bagian ini `BLOCKED`, bukan `PASS`.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Simpan sesudah commit DB | test kill |
| M2 | Lewati verifikasi hash saat baca | test file rusak |
| M3 | Pakai jam sekarang saat bangun ulang | test digest identik |
| M4 | Simpan locator dengan akun asli | test penyamaran |
| M5 | Hapus trigger append-only | test UPDATE/DELETE |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-11.md`.
