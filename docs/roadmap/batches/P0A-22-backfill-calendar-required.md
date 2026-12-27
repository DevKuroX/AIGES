# Batch P0A-22 — Backfill forex wajib memakai kalender, dan DB baseline berlabel benar

| Field | Nilai |
|---|---|
| ID | P0A-22 |
| Status | Selesai |
| Task | A-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | apps/worker/src/runner.rs, apps/worker/src/main.rs, apps/worker/tests/p0a22_calendar_required.rs, crates/storage/src/intraday.rs, crates/storage/src/lib.rs, crates/storage/src/integrity_tests.rs, research/p0-a/exness-h1-backfill/, docs/reports/P0A-22.md, docs/ARCHITECTURE.md, docs/PRD.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-14 |
| Branch | fix/p0a-22-backfill-calendar-required |
| Laporan | docs/reports/P0A-22.md |

> **Siap sejak 26 Des 2026 (K-42).** Dicocokkan dengan `main` `a14ec12`. Izin backfill hanya untuk instrumen dan rentang P0A-16 Bab 4.1, dari VPS, dengan akun demo, ke DB baru yang terpisah. **DB yang berhasil dibuat belum berarti batch `Selesai`:** bukti bahwa label kalendernya benar (Bab 4.4) wajib ada.

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Backfill forex tidak bisa lagi berjalan diam-diam tanpa kalender, dan ada DB forex dan crypto yang label mutunya benar.
- **Masalah (`P0A-16-F2`):**
  - `load_default_exness_calendar_config` (`apps/worker/src/runner.rs`) mencari `config/venue_calendar.exness_v0_3.toml` relatif terhadap folder kerja. Bila tidak ketemu, hasilnya `Ok(None)`, dan backfill forex tetap jalan sampai `SUCCEEDED`.
  - Tanpa kalender, setiap jeda dianggap tidak terjelaskan. Bar pertama sesudah akhir pekan berlabel `GAP`.
  - Itu sudah terjadi di P0A-16. Halaman raw ingest pertama menyimpan `historical_calendar=null`. Laporan job mencatat jeda hari kerja/akhir pekan 413/0 per pair forex. Rerun yang memakai kalender mencatat 23/389 (USDCHF 24/388).
  - Full Database Digest memuat `data_quality` dan `availability`, jadi koreksi label `GAP→FRESH` mengubahnya; pembanding kesamaan data pasar memakai Market Data Digest yang tidak memuat kedua field itu (K-44).
  - `derive-bars` di `main.rs` dan recorder sudah menolak bila kalender tidak ada. Hanya jalur backfill yang tidak.
- **Dampak:** harga, waktu, dan volume tidak terpengaruh. Labelnya yang salah, di `db1`, `db2`, dan hasil `rebuild-from-raw`. Riset, Event Gate, dan SAKSI menolak bar `GAP`, jadi bar pembukaan tiap awal pekan akan ditolak bila DB itu dipakai langsung. Bar harian P0A-21 menilai jam yang hilang dengan kalendernya sendiri dan menerima `GAP`.
- **Temuan yang ditutup:** `P0A-16-F2` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-22.md`.
- **Dependensi:** P0A-16, P0A-17 (`Selesai`).
- **Prasyarat owner:** Terpenuhi (K-42).
- **Di luar scope:** mengubah kalender atau aturan penjelasan jeda (K-25), mengubah algoritma Full Database Digest, mengubah, menimpa, atau menghapus DB P0A-16, lokasi file konfigurasi untuk Windows Service, saham, Binance. Penambahan Market Data Digest (tanpa menghilangkan Full Database Digest) dan dokumentasinya dilakukan atas keputusan owner K-44.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, migrasi lama, format `request_context_json`, pembacaan halaman raw lama yang konteksnya `null`, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Backfill forex tanpa file kalender gagal sebelum meminta candle, dengan pesan yang menyebut path yang dicari. Tidak ada bar, halaman raw, atau checkpoint yang tersimpan.
  2. Backfill crypto tetap berjalan tanpa file kalender.
  3. Laporan job forex memuat versi dan SHA-256 kalender yang dipakai.
  4. DB baru: **Market Data Digest** tiap pair forex dan `ETHUSD` sama dengan `db1` P0A-16; `BTCUSD` hanya boleh berbeda di `volume` menurut K-40. **Full Database Digest** tetap dihitung dan dilaporkan; koreksi label `GAP→FRESH` boleh mengubah Full Database Digest. Perbedaan data pasar selain pengecualian K-40 tetap `FAIL`. Definisi, field, algoritma, dan versi kedua digest mengikuti K-44 dan `ARCHITECTURE.md` Bab 8.5 / ADR-040.
  5. DB baru: setiap halaman raw forex menyimpan `historical_calendar` yang sama dengan kalender instrumen itu di file konfigurasi. Tidak ada yang `null`.
  6. Label setiap jeda forex di DB baru cocok 100% dengan hasil hitung terpisah dari file kalender (Bab 4.4). Jumlah jeda per pair sama dengan rerun P0A-16 (23/389; USDCHF 24/388), atau setiap selisihnya dijelaskan.
  7. `rebuild-from-raw` dari DB baru memberi digest **dan** label setiap bar yang sama.
  8. Menjalankan ulang semua job di DB baru tidak menambah bar atau koreksi, dan tidak mengubah digest maupun label.
  9. SHA-256 `db1` dan `db2` P0A-16 sama sebelum dan sesudah batch ini. Riwayat ingest pertama yang salah tetap ada di laporan dan `bug_finding.md`.

## 2. Wajib dibaca

`docs/reports/P0A-16.md` Bab 5.4 dan 5.6; `docs/reports/P0A-17.md` B9; `load_default_exness_calendar_config`, `run_backfill_with_source_inner`, dan jalur `rebuild-from-raw` di `apps/worker/src/runner.rs`; jalur `derive-bars` di `apps/worker/src/main.rs` (contoh penolakan yang benar)

## 3. Keputusan owner yang berlaku

K-25 (kalender per instrumen, dinilai pada tanggal datanya), K-33 (VPS, kredensial demo), K-40 (`volume` boleh berbeda bila terbukti dari raw payload), K-42 (tarik ulang diizinkan dengan DB terpisah, raw payload dan metadata tersimpan, verifikasi kalender sebelum dan sesudah ingest, rekonsiliasi, idempotency, dan riwayat kegagalan tidak dihapus), K-44 (Market Data Digest tanpa `data_quality`/`availability` sebagai pembanding kesamaan data pasar; Full Database Digest tetap mencakup seluruh data; koreksi `GAP→FRESH` boleh mengubah Full Database Digest; DB baru calon baseline berlabel benar sampai verifikasi auditor).

## 4. Pekerjaan

### 4.1 Tolak bila kalender tidak ada

1. Fungsi pemuat membedakan "tidak ketemu" dari "ketemu". Untuk instrumen selain crypto, tidak ketemu adalah error yang menyebut semua path yang dicoba dan folder kerjanya.
2. Pemeriksaan dilakukan sesudah kelas pasar diketahui dan sebelum permintaan candle pertama. Penjaga akun demo tetap berjalan lebih dulu.
3. Penolakan ada di fungsi yang dipakai bersama oleh jalur asli dan jalur test, bukan hanya di salah satunya. Test lama yang sengaja memberi kalender kosong untuk forex disesuaikan dengan memberi kalender, bukan dengan melonggarkan cek.
4. `rebuild-from-raw` tidak berubah: halaman lama dengan `null` tetap terbaca dan memberi hasil yang sama.

### 4.2 Catat kalender di laporan job

Laporan job backfill memuat `venue_calendar_version` dan `venue_calendar_sha256`. Untuk crypto nilainya `not_applicable`.

### 4.3 DB baseline baru

1. **Sebelum ingest.** Catat SHA-256 `db1` dan `db2` P0A-16, SHA `main` dan binary, versi dan SHA-256 file kalender, serta folder kerja daemon. Jalankan satu job kecil yang melewati satu akhir pekan di folder data sementara. Lanjut hanya bila `historical_calendar` di halaman raw-nya terisi dan bar pembukaannya `FRESH`.
2. **Ingest.** Folder data kosong `~/.local/share/AIGES/p0a-22/db`. Satu job pada satu waktu, dan tidak ada proses lain yang memakai Exness. Raw payload dan metadata fetch disimpan oleh jalur yang sudah ada (P0A-11). Catat waktu pengambilan, jumlah permintaan, 429, dan 401 per job.
3. **Job gagal atau hasil salah.** Folder itu dibiarkan sebagai bukti dan ditulis di laporan. Percobaan berikutnya memakai folder baru; tidak ada DB yang dihapus atau ditimpa.
4. **Rekonsiliasi per bar** dengan salinan `db1` P0A-16: harga, waktu, volume, dan label. Bar yang labelnya berubah hanya boleh dari `GAP` ke `FRESH`.
5. **Idempotency.** Salin DB lebih dulu, lalu jalankan ulang semua job dengan kunci baru. Bersama ingest, perkiraannya sekitar 1.000 permintaan.
6. Commit hanya ringkasan angka dan hash sebagai `summary-p0a-22.json`. Ringkasan lama tidak ditimpa.
7. Laporan menulis bahwa DB ini **diusulkan** sebagai baseline untuk batch berikutnya. Penetapannya keputusan owner (K-40).

### 4.4 Bukti bahwa label kalender benar

Jumlah yang cocok dengan rerun P0A-16 saja tidak cukup, karena keduanya memakai kode yang sama.

1. Skrip terpisah membaca file kalender dan waktu bar, tanpa memanggil fungsi penjelasan jeda dari `crates/data`. Aturannya ditulis ulang dari K-25 dan laporan P0A-17 B9.
2. Untuk setiap jeda di tujuh pair, skrip menghitung label yang seharusnya, lalu mencocokkannya dengan DB. Satu saja tidak cocok → kriteria 6 `FAIL`.
3. Laporan memuat daftar semua jeda yang tetap `GAP` (perkiraan 23 per pair, USDCHF 24): waktu mulai, waktu akhir, dan alasannya tidak dijelaskan kalender. Jeda ini tidak diberi label lain supaya angkanya terlihat bersih.
4. Kelonggaran satu jam di tepi sesi (`P0A-21-A10`) tidak diubah. Jeda yang hanya lolos karena kelonggaran itu dihitung dan ditulis terpisah.
5. Yang terbukti adalah label sesuai kalender yang dikunci, bukan bahwa kalendernya sendiri sesuai jam buka Exness di masa lalu. Kalimat itu wajib ada di laporan.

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
| E — System | Regresi seluruh suite; kriteria 4 sampai 9 terbukti pada DB baru | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Bukti di Bab 4.4 lengkap. DB berhasil dibuat, atau digest cocok, tidak cukup.
- Bila kodenya sudah merge tetapi bukti DB belum lengkap, status batch `Review`, bukan `Selesai`.
- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Usul status `P0A-16-F2` ditulis di laporan; `bug_finding.md` diperbarui sesudah diverifikasi pihak lain.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-22.md`.
