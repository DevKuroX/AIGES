# Batch P0A-23 — Tolak pair tanpa kalender valid di backfill dan bar harian

| Field | Nilai |
|---|---|
| ID | P0A-23 |
| Status | Berjalan |
| Task | A-10 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | apps/worker/src/runner.rs, apps/worker/src/main.rs, crates/data/src/providers/exness/adapter.rs, apps/worker/tests/p0a23_calendar_mapping_guard.rs, docs/reports/P0A-23.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-04 |
| Branch | fix/p0a-23-calendar-mapping-guard |
| Laporan | docs/reports/P0A-23.md |

> **Siap sejak 27 Des 2026 (K-47).** Dicocokkan dengan `main` `b7f9c0a`. Tidak butuh kredensial, VPS live, atau data asli; semua bukti memakai data sintetis.

Prioritas: P0 · Kesulitan: Rendah · Model kelas B: ditentukan owner

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Pair yang tidak punya kalender valid ditolak dengan error yang jelas. Tidak ada job backfill atau pembentukan bar harian yang berstatus sukses untuk pair itu.
- **Masalah:** `HistoricalGapCalendar::from_venue_calendar_config` membuat kalender kosong bila pair tidak terdaftar, dan kedua pemanggilnya tidak memeriksanya:
  - **Backfill:** `run_backfill_with_source_inner` (`apps/worker/src/runner.rs`) hanya memeriksa bahwa file kalender ada (`P0A-22-A2`, `AUD-P0-WORKER-43`).
  - **Bar harian:** `derive-daily-bars` (`apps/worker/src/main.rs`) juga begitu (`AUD-P0-WORKER-42`).
- **Dampak:** belum ada di dataset asli. Tujuh pair yang dipakai terdaftar, dan historinya mulai 2019-03-25, sama dengan awal kalender.
- **Temuan yang ditutup:** `P0A-22-A2` (Medium), `AUD-P0-WORKER-42` (Medium), `AUD-P0-WORKER-43` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-23.md`.
- **Dependensi:** P0A-17, P0A-21, P0A-22 (`Selesai`).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** isi file kalender dan menambah pair; versi atau hash kalender (`AUD-P0-DATA-16`); label yang sudah tersimpan dan dataset generation (K-46, `P0A-22-A3`, `P0A-21-A5`, `AUD-P0-WORKER-41`); recorder; aturan penjelasan jeda (K-25) dan kelonggaran satu jam (`P0A-21-A10`); perhitungan bar harian (`P0A-21-A7`, `-A9`).
- **Yang tidak boleh berubah:** hasil dan kedua digest untuk pair yang terdaftar; `rebuild-from-raw`, termasuk halaman lama yang kalendernya `null` atau kosong; jalur crypto; urutan penjaga akun demo; skema DB; test yang sudah ada (tidak dihapus atau dilonggarkan).

**Definisi "kalender valid" di batch ini:** pair itu punya entri `regular_week` di file kalender, dan setiap tanggal UTC pada rentang data yang diproses berada dalam masa berlaku entri itu. Libur (`closure`) yang tidak tercatat **bukan** alasan menolak; jeda itu tetap `GAP` seperti sekarang.

**Kriteria terima:**

1. **Backfill, pair tidak terdaftar** (contoh `EURGBP`): job gagal permanen, bukan sukses.
2. **Backfill, rentang di luar masa berlaku:** gagal, baik seluruh rentang maupun hanya sebagian tanggalnya yang tidak tercakup. Rentang tidak dipotong diam-diam.
3. Penolakan backfill terjadi sebelum candle pertama diminta. Tidak ada bar, halaman raw, atau checkpoint yang tersimpan.
4. **Bar harian, pair tidak terdaftar:** `derive-daily-bars` keluar dengan exit code bukan nol. Tidak ada baris bar harian yang tersimpan.
5. **Bar harian, ada H1 di luar masa berlaku:** gagal seperti kriteria 4.
6. Pesan error kedua jalur menyebut pair, versi kalender, dan alasannya: tidak terdaftar, atau tanggal pertama yang tidak tercakup.
7. Tujuh pair forex yang terdaftar tetap diterima di kedua jalur, dengan bar, label, dan digest yang sama seperti sebelum perubahan pada fixture sintetis yang sama.
8. Crypto tetap berjalan tanpa kalender di kedua jalur.
9. `rebuild-from-raw` atas halaman raw lama yang kalendernya `null` atau kosong tetap memberi hasil yang sama.

## 2. Wajib dibaca

K-47, K-46, dan K-25 di [`ROADMAP.md`](../ROADMAP.md); baris `P0A-22-A2`, `AUD-P0-WORKER-42`, dan `-43` di [`bug_finding.md`](../../reports/bug_finding.md); [`P0A-22-audit.md`](../../reports/P0A-22-audit.md); `run_backfill_with_source_inner` di `apps/worker/src/runner.rs`; jalur `derive-daily-bars` di `apps/worker/src/main.rs`; `HistoricalGapCalendar` di `crates/data/src/providers/exness/adapter.rs`; `holiday_overlay_for` di `apps/worker/src/recorder_runner.rs` (contoh penolakan pair tidak terdaftar)

## 3. Keputusan owner yang berlaku

1. **K-47 (27 Des 2026):** pair tanpa kalender valid ditolak secara eksplisit, di backfill dan di pembentukan bar harian.
2. **K-46:** label historis tidak diubah. Batch ini tidak menyentuh data yang sudah tersimpan.
3. **K-45:** `p0a-22/db` tidak dibuka, disalin, atau dipakai di batch ini.

## 4. Pekerjaan

### 4.1 Satu pemeriksaan untuk dua jalur

Tambahkan satu fungsi di `HistoricalGapCalendar` yang menerima rentang tanggal dan mengembalikan error bila pair tidak terdaftar atau ada tanggal yang tidak tercakup. Kedua jalur memanggil fungsi yang sama. Pembuatan kalender (`from_venue_calendar_config`) dan pembacaan kalender dari halaman raw tidak berubah, supaya halaman lama tetap terbaca.

### 4.2 Backfill

Periksa rentang `from`–`to` di `run_backfill_with_source_inner`, sesudah kelas pasar diketahui dan sebelum candle diminta, supaya berlaku untuk jalur asli dan jalur test.

### 4.3 Bar harian

Periksa rentang H1 yang akan diproses, sebelum bar harian pertama ditulis.

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu**, pada kode sebelum perubahan: tunjukkan bahwa backfill `EURGBP` sintetis `SUCCEEDED`, backfill EURUSD Desember 2018 `SUCCEEDED`, dan `derive-daily-bars` `EURGBP` exit 0. Bila salah satunya tidak terulang, berhenti dan laporkan.

**Test jalur asli:** backfill lewat fungsi job dengan sumber candle sintetis yang menghitung permintaan; bar harian lewat binary `aiges-worker`, supaya exit code ikut teruji.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Pemeriksaan di jalur backfill dihapus | test kriteria 1 |
| M2 | Pemeriksaan di jalur bar harian dihapus | test kriteria 4 |
| M3 | Hanya tanggal awal, atau hanya tanggal akhir, yang diperiksa | test kriteria 2 dengan rentang sebagian |
| M4 | Pemeriksaan dilakukan sesudah candle diminta atau halaman tersimpan | test kriteria 3 |
| M5 | Crypto ikut ditolak | test kriteria 8 |
| M6 | `rebuild-from-raw` ikut menolak kalender kosong | test kriteria 9 |
| M7 | Pesan error tidak menyebut pair atau tanggal yang tidak tercakup | test kriteria 6 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test | NOT RUN |
| B — Design | Batas crate dipatuhi; satu fungsi pemeriksaan dipakai kedua jalur | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite; CI 4/4 termasuk Windows | NOT RUN |
| F — Evidence | Semua klaim berbukti; bukti sintetis tidak ditulis sebagai bukti dataset asli; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris A-10 di [`STATUS.md`](../STATUS.md) dan ROADMAP diperbarui sesuai bukti. A-10 tetap `Sebagian`, karena kalender ekonomi masih di P0A-06.
- Usul status ketiga temuan ditulis di laporan; `bug_finding.md` diperbarui sesudah diverifikasi pihak lain.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-23.md`.
