# Batch P0A-22 — Backfill forex wajib memakai kalender, dan DB baseline berlabel benar

| Field | Nilai |
|---|---|
| ID | P0A-22 |
| Status | Draft |
| Task | A-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | apps/worker/src/runner.rs, apps/worker/tests/p0a22_calendar_required.rs, research/p0-a/exness-h1-backfill/, docs/reports/P0A-22.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-14 |
| Branch | fix/p0a-22-backfill-calendar-required |
| Laporan | docs/reports/P0A-22.md |

> **Status Draft.** Isinya sudah lengkap dan dicocokkan dengan `main` `a14ec12`. Yang ditunggu hanya persetujuan owner atas batch ini dan izin backfill ulang di Bab 4.3. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Backfill forex tidak bisa lagi berjalan diam-diam tanpa kalender, dan ada DB forex dan crypto yang label mutunya benar.
- **Masalah (`P0A-16-F2`):**
  - `load_default_exness_calendar_config` (`apps/worker/src/runner.rs`) mencari `config/venue_calendar.exness_v0_3.toml` relatif terhadap folder kerja. Bila tidak ketemu, hasilnya `Ok(None)`, dan backfill forex tetap jalan sampai `SUCCEEDED`.
  - Tanpa kalender, setiap jeda dianggap tidak terjelaskan. Bar pertama sesudah akhir pekan berlabel `GAP`.
  - Itu sudah terjadi di P0A-16. Halaman raw ingest pertama menyimpan `historical_calendar=null`. Laporan job mencatat jeda hari kerja/akhir pekan 413/0 per pair forex. Rerun yang memakai kalender mencatat 23/389 (USDCHF 24/388).
  - Digest tidak memuat `data_quality`, jadi semua pemeriksaan digest tetap `PASS`.
  - `derive-bars` di `main.rs` dan recorder sudah menolak bila kalender tidak ada. Hanya jalur backfill yang tidak.
- **Dampak:** harga, waktu, dan volume tidak terpengaruh. Labelnya yang salah, di `db1`, `db2`, dan hasil `rebuild-from-raw`. Riset, Event Gate, dan SAKSI menolak bar `GAP`, jadi bar pembukaan tiap awal pekan akan ditolak bila DB itu dipakai langsung. Bar harian P0A-21 menilai jam yang hilang dengan kalendernya sendiri dan menerima `GAP`.
- **Temuan yang ditutup:** `P0A-16-F2` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-22.md`.
- **Dependensi:** P0A-16, P0A-17 (`Selesai`).
- **Prasyarat owner:** izin backfill ulang (Bab 4.3). Wajib sebelum bagian itu dijalankan.
- **Di luar scope:** mengubah kalender atau aturan penjelasan jeda (K-25), mengubah isi digest, menghapus atau memperbaiki DB P0A-16, lokasi file konfigurasi untuk Windows Service, saham, Binance.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, migrasi lama, format `request_context_json`, pembacaan halaman raw lama yang konteksnya `null`, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Backfill forex tanpa file kalender gagal sebelum meminta candle, dengan pesan yang menyebut path yang dicari. Tidak ada bar, halaman raw, atau checkpoint yang tersimpan.
  2. Backfill crypto tetap berjalan tanpa file kalender.
  3. Laporan job forex memuat versi dan SHA-256 kalender yang dipakai.
  4. DB baru: digest tiap pair forex dan `ETHUSD` sama dengan `db1` P0A-16. `BTCUSD` hanya boleh berbeda di `volume` menurut K-40.
  5. DB baru: jumlah jeda per pair forex sama dengan rerun P0A-16 (23/389; USDCHF 24/388), dan tidak ada halaman raw forex dengan `historical_calendar=null`.
  6. `rebuild-from-raw` dari DB baru memberi digest **dan** jumlah bar per `data_quality` yang sama.

## 2. Wajib dibaca

`docs/reports/P0A-16.md` Bab 5.4 dan 5.6; `docs/reports/P0A-17.md` B9; `load_default_exness_calendar_config`, `run_backfill_with_source_inner`, dan jalur `rebuild-from-raw` di `apps/worker/src/runner.rs`; jalur `derive-bars` di `apps/worker/src/main.rs` (contoh penolakan yang benar)

## 3. Keputusan owner yang berlaku

K-25 (kalender per instrumen, dinilai pada tanggal datanya), K-33 (VPS, kredensial demo), K-40 (`volume` boleh berbeda bila terbukti dari raw payload).

## 4. Pekerjaan

### 4.1 Tolak bila kalender tidak ada

1. Fungsi pemuat membedakan "tidak ketemu" dari "ketemu". Untuk instrumen selain crypto, tidak ketemu adalah error yang menyebut semua path yang dicoba dan folder kerjanya.
2. Pemeriksaan dilakukan sesudah kelas pasar diketahui dan sebelum permintaan candle pertama. Penjaga akun demo tetap berjalan lebih dulu.
3. Penolakan ada di fungsi yang dipakai bersama oleh jalur asli dan jalur test, bukan hanya di salah satunya. Test lama yang sengaja memberi kalender kosong untuk forex disesuaikan dengan memberi kalender, bukan dengan melonggarkan cek.
4. `rebuild-from-raw` tidak berubah: halaman lama dengan `null` tetap terbaca dan memberi hasil yang sama.

### 4.2 Catat kalender di laporan job

Laporan job backfill memuat `venue_calendar_version` dan `venue_calendar_sha256`. Untuk crypto nilainya `not_applicable`.

### 4.3 DB baseline baru

1. Folder data kosong `~/.local/share/AIGES/p0a-22/db`. Instrumen dan rentangnya sama dengan P0A-16 Bab 4.1. DB P0A-16 tidak disentuh.
2. Satu job pada satu waktu, dengan binary dari SHA kepala PR. Tidak ada proses lain yang memakai Exness. Perkiraannya sekitar 500 permintaan.
3. Bandingkan dengan `db1` P0A-16 (salinan): jumlah bar, digest, dan jumlah bar per `data_quality`. Setiap bar yang labelnya berubah harus dari `GAP` ke `FRESH`.
4. Commit hanya ringkasan angka dan hash sebagai `summary-p0a-22.json`. Ringkasan lama tidak ditimpa.
5. Laporan menulis bahwa DB ini **diusulkan** sebagai baseline untuk batch berikutnya. Penetapannya keputusan owner (K-40).

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu:** jalankan job backfill sintetis dari folder kerja yang tidak punya `config/` pada kode sekarang. Buktikan job itu `SUCCEEDED` dengan bar Senin berlabel `GAP`. Bila tidak terulang, berhenti dan laporkan.

**Test jalur asli:** job backfill dengan sumber candle sintetis yang memuat satu akhir pekan dan satu jam hilang di hari kerja.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kalender tidak ketemu kembali menjadi `None` | test kriteria 1 |
| M2 | Penolakan dilakukan sesudah halaman pertama tersimpan | test DB kosong |
| M3 | Crypto ikut ditolak | test kriteria 2 |
| M4 | Laporan memuat versi kalender tetap, bukan yang dimuat | test kriteria 3 dengan kalender lain |
| M5 | `rebuild-from-raw` menolak halaman lama yang konteksnya `null` | test halaman lama |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite; DB baru dan `rebuild-from-raw` cocok | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Usul status `P0A-16-F2` ditulis di laporan; `bug_finding.md` diperbarui sesudah diverifikasi pihak lain.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-22.md`.
