# Batch P0A-16 — Ingest ulang forex dan crypto ke DB baru, baseline digest baru

| Field | Nilai |
|---|---|
| ID | P0A-16 |
| Status | Berjalan |
| Task | A-07 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | research/p0-a/exness-h1-backfill/, docs/reports/P0A-16.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-21 |
| Branch | docs/p0a-16-reingest-forex-crypto |
| Laporan | docs/reports/P0A-16.md |

> **Siap sejak 26 Des 2026 (K-38).** Owner mengizinkan backfill Exness dari VPS dan menetapkan cara menilai kriteria 2 untuk crypto (Bab 4.2). Izin ini hanya untuk instrumen dan rentang di Bab 4.1, dengan akun demo.

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Histori forex dan crypto dibangun ulang dengan kode sekarang, dan digest-nya menjadi baseline baru.
- **Masalah:** Baseline lama `c696b8a6…` dibuat sebelum harga dipetakan ke grid provider, dan DB lama menyimpan `origin_class` dua ejaan.
- **Temuan yang ditutup:** `P0A-03-F1` (High; kode sudah benar, baseline belum), `F-31`, `AUD-P0-STORAGE-21`, `AUD-P0-STORAGE-26` (Low), `P0B-03-F1` (Low). Bukti untuk `P0A-04-F2` (Medium, K-34)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-16.md`.
- **Dependensi:** P0A-11, P0A-12, P0A-17, P0A-18 (`Selesai`), dan P0A-13 bagian A (sudah merge; bagian B soal Windows Service tidak dipakai di sini). P0A-17 termasuk kalender crypto yang disimpan saat backfill; tanpa itu ingest harus diulang.
- **Prasyarat owner:** Terpenuhi (K-38). DB baru di VPS menjadi salinan utamanya. DB lama tidak dihapus. P0A-17 menghapus ketergantungan pada minggu saat backfill dijalankan (`AUD-P0-DATA-15`).
- **Di luar scope:** Mengubah kode, menghapus DB lama, saham, data Binance, memperpanjang rentang waktu.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Dua folder data memberi digest identik.
  2. Selisih terhadap DB lama terjelaskan per simbol.
  3. Satu ejaan `origin_class` di seluruh DB baru.
  4. 0 kali 429, dan tidak ada job gagal permanen.

## 2. Wajib dibaca

`docs/reports/P0A-03.md`; `docs/reports/phase-audit/P0/DATA.md`

## 3. Keputusan owner yang berlaku

K-33 (VPS, kredensial demo), K-25 (kalender per instrumen), K-34 (jumlah 429 dicatat di sini untuk `P0A-04-F2`), K-38 (izin backfill dan cara menilai crypto).

## 4. Pekerjaan

### 4.1 Instrumen dan rentang

Rentangnya sama dengan run lama, supaya bisa dibandingkan. Memperpanjang histori adalah pekerjaan lain.

| Kelompok | Instrumen | Dari (UTC) | Sampai (UTC) | Rujukan run lama |
|---|---|---|---|---|
| Forex | `EURUSD` `GBPUSD` `USDJPY` `AUDUSD` `USDCAD` `USDCHF` `NZDUSD` | 2019-03-25 00:00 | 2026-12-18 22:00 | [`summary.json`](../../../research/p0-a/exness-h1-backfill/summary.json) |
| Crypto (CFD Exness) | `BTCUSD` `ETHUSD` | 2017-01-01 00:00 | 2026-12-22 14:00 | `docs/reports/P0A-03.md` Bab 5.2 |

Semuanya H1, bid dan ask.

### 4.2 Data pembanding

Diperiksa 26 Des 2026.

| | Forex | Crypto |
|---|---|---|
| DB lama | **Ada di VPS:** `~/.local/share/AIGES/migration/aiges-p0a-db1.tar.gz`, SHA-256 `788b7b7a…`; isi `db1/aiges.sqlite` `ea152d28…`. Keduanya cocok dengan manifest (`docs/reports/P0A-13.md`) | **Tidak ditemukan.** Tidak ada di inventaris VPS. Laporan P0A-03 menyatakan DB-nya berada di `%TEMP%` dan dihapus. Di laptop tidak ada folder P0A-03 di `%TEMP%`, dan folder data AIGES hanya berisi DB forex dan recorder (dicek dari nama folder, bukan isinya) |
| Yang tersedia | Setiap bar | Hanya angka ringkasan: 67.893 bar berpasangan per simbol, 135.786 baris, bar pertama dan terakhir, 0 karantina, 3 `GAP`, dan digest |
| Yang bisa dibuktikan | Perbandingan per bar | Perbandingan jumlah, dan sampel terhadap Exness |

- `~/.local/share/AIGES/p0a/db1` di VPS **tidak dipakai**; isinya sudah berubah (`P0A-13-F1`).
- **Digest dan jumlah bar bukan pengganti DB sumber.** Jumlah sama tidak membuktikan nilainya sama. Digest berbeda tidak menunjukkan bar mana yang berbeda. Digest crypto lama juga dibuat saat harga masih memuat noise (`P0A-03-F1`), jadi digest baru wajar berbeda.
- **Kriteria 2 untuk crypto (K-38):** `PASS` bila keduanya terpenuhi:
  1. Semua angka ringkasan di tabel cocok dengan DB baru, kecuali digest. Setiap selisih dijelaskan.
  2. Sampel di Bab 4.6 cocok seluruhnya dengan candle yang ditarik terpisah dari Exness.
- Ini membuktikan ingest sesuai sumbernya, **bukan** sesuai DB lama. Kalimat itu wajib ada di laporan. Ingest ini menjadi baseline crypto pertama yang DB-nya disimpan.
- Bila DB lama ternyata ditemukan, bandingkan per bar seperti forex (Bab 4.3).
- Data sumbernya masih ada: 26 Des 2026 Exness masih memberi H1 `BTCUSD` bid dan ask mulai 2019-03-25 09:00 UTC (dicek empat bar; `ETHUSD` belum dicek).

### 4.3 Transfer, bila DB crypto lama ditemukan

1. Hentikan proses yang memakainya. Jangan membuka DB-nya. Salin satu folder utuh, termasuk `-wal` dan `-shm`.
2. Catat SHA-256 di laptop (`Get-FileHash -Algorithm SHA256`), lalu kirim dengan `scp` ke `~/.local/share/AIGES/asli-laptop/p0a-03/`.
3. `sha256sum` di VPS harus sama untuk setiap file. Bila berbeda, hapus salinan yang rusak itu dan ulangi; jangan dipakai.
4. File sumber di VPS dibuat hanya-baca (`chmod 444`). Kerja hanya pada salinan.
5. Pada salinan: `db_inspect` harus memberi `integrity_check` `ok` dan `foreign_key_check` kosong.
6. Pastikan ini memang file yang dicari: `intraday-summary` pada salinan memberi digest `e1f5eca7…` (BTCUSD) dan `63a78239…` (ETHUSD). Bila tidak cocok, file itu bukan pembandingnya.

Langkah 3 sampai 5 berlaku juga untuk paket forex.

### 4.4 Ingest

1. Catat SHA `main` dan SHA-256 binary. Semua run memakai binary yang sama.
2. Ingest ke dua folder data baru yang terpisah, misalnya `~/.local/share/AIGES/p0a-16/db1` dan `db2`. Folder itu harus kosong. DB lama tidak disentuh.
3. Satu job pada satu waktu. Tidak ada proses lain yang meminta data ke Exness selama run, karena batasnya per akun.
4. Untuk setiap job catat: status, jumlah percobaan, jumlah permintaan, lama run, 429, 401 kode 1001, bar masuk, koreksi, duplikat diabaikan, karantina, dan `GAP` (`P0A-04-F2`, `P0A-03-F2`). Run forex lama mencatat 1 sampai 9 kali 429 per pair, jadi angka ini pembandingnya.
5. 429 muncul atau job gagal permanen → kriteria 4 `FAIL`. Selesaikan pencatatan dan laporkan; jangan mengubah kode di batch ini.

### 4.5 Duplikat

Aturan yang sudah ada di kode, dibuktikan dan tidak diubah:

- kunci bar: `listing_id`, `timeframe`, `period_start`, `price_basis`;
- isi sama → tidak ada baris baru; isi berbeda → versi koreksi baru, versi lama tetap ada;
- satu job per simbol dijalankan ulang di `db1` dengan kunci baru: jumlah baris dan digest tidak berubah.

### 4.6 Rekonsiliasi

- **Forex, per bar.** Harga lama dibulatkan ke `point_digits` lebih dulu, karena DB lama memuat noise. Setiap bar masuk tepat satu golongan: sama; hanya berbeda noise; nilai berbeda; hanya ada di DB lama; hanya ada di DB baru. Tiga golongan terakhir dilaporkan jumlahnya dan dijelaskan per simbol. Yang tidak bisa dijelaskan ditulis sebagai temuan.
- **`F-31`:** sebutkan jam bar USDCHF yang hilang di DB lama, dan apakah bar itu ada di DB baru.
- **Crypto, jumlah:** bandingkan semua angka ringkasan di Bab 4.2.
- **Crypto, sampel:** 10 tanggal tetap per simbol, semua jam, bid dan ask: 2019-04-15, 2020-03-12, 2021-05-19, 2022-06-18, 2022-11-09, 2023-03-11, 2024-03-05, 2024-08-05, 2025-10-10, 2026-12-21. Ditambah jam di sekitar ketiga `GAP`.
  - Candle ditarik dari Exness dengan klien terpisah (script sendiri atau `research/poc/exness-api`), bukan adapter di `crates/data` dan bukan dari DB. Akun demo yang sama.
  - Cocokkan waktu, OHLC sesudah dibulatkan ke `point_digits`, dan volume. Jam yang tidak ada harus sama-sama tidak ada.
  - Laporkan jumlah bar yang dibandingkan dan yang berbeda. Harga mentah tidak di-commit. Satu perbedaan yang tidak terjelaskan membuat kriteria 2 crypto bukan `PASS`.
  - Tanggalnya jangan diganti sesudah melihat hasil.
- **`origin_class`:** hitung ejaan per tabel di DB baru; harus satu.
- **`P0B-03-F1` dan `AUD-P0-STORAGE-26`:** jelaskan dengan bukti apakah masih berlaku di DB baru.

## 5. Bukti dan uji

**PoC dibutuhkan:** Ya, inilah isi batch. Hipotesis: hasil ingest dengan kode sekarang bisa diulang persis.

| Bukti | Forex | Crypto |
|---|---|---|
| Digest `db1` = `db2`, per simbol dan seluruh DB | wajib | wajib |
| `integrity_check`, `foreign_key_check` pada salinan | wajib | wajib |
| `rebuild-from-raw` dari `db1` memberi digest yang sama | wajib | wajib |
| Rekonsiliasi | per bar dengan DB lama | jumlah dengan laporan P0A-03, dan sampel dengan Exness |
| Verdict | sendiri | sendiri |

Verdict forex tidak menutupi crypto, dan sebaliknya. Batch `Selesai` hanya bila keduanya selesai. Ringkasan tanpa data mentah disimpan di `research/p0-a/exness-h1-backfill/`; `summary.json` lama tidak ditimpa.

**Yang tidak dibuktikan:** kesamaan nilai crypto dengan DB lama, kesamaan feed demo dengan real, dan kebenaran harga provider.

Uji mutasi tidak berlaku: batch ini tidak mengubah kode.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | Tidak ada perubahan kode; SHA `main`, SHA-256 binary, dan semua perintah tercatat | NOT RUN |
| E — System | CI hijau pada SHA `main` yang dijalankan; jalan ulang dan `rebuild-from-raw` memberi digest sama | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-16.md`.
