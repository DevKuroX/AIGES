# Laporan Audit — Batch P0A-22 (PR #120)

| Field | Nilai |
|---|---|
| PR | [#120](https://github.com/DevKuroX/AIGES/pull/120) (`fix/p0a-22-backfill-calendar-required` → `main`) |
| Alasan diaudit | Batch High. Diperiksa auditor karena `P0A-22-F1` (High) masih terbuka dan K-44 meminta verifikasi independen |
| SHA dasar | `563cacf` |
| Commit diaudit | `bdbdb95` |
| Perubahan auditor | `095d88d`, hanya test. Kode produksi tidak diubah, jadi verifikator tidak diperlukan (AUDIT Bab 1) |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Tanggal | 27 Des 2026 |
| CI | 4 job hijau di `bdbdb95` (run [`52028640636`](https://github.com/DevKuroX/AIGES/actions/runs/52028640636)). CI SHA kepala dicatat di komentar PR saat merge |
| Keputusan | **Merge (squash)** sesudah CI hijau di SHA kepala. DB baru **belum** canonical; penetapannya keputusan owner (K-40, K-44) |

## 1. Pemeriksaan umum

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di `bdbdb95`: 701 lulus, 0 gagal, 1 ignored (sudah ada sebelumnya). Python SAKSI 38/38 |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | Semua file di `Touches`, ditambah file batch itu sendiri. Tanpa migrasi dan dependency baru |
| Status dan secret | `roadmap-status` OK; `secret-scan --ref HEAD` 0 temuan |

## 2. Kriteria terima

DB diuji lewat salinan. SHA-256 `db1`, `db2`, DB baru, dan kedua hasil rebuild sama sebelum dan sesudah audit. Skrip auditor ditulis terpisah dan hanya membaca SQLite, raw payload, dan file kalender.

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Forex tanpa kalender ditolak sebelum candle | PASS | Test dibaca dan dijalankan: 0 permintaan, 0 bar, 0 halaman raw, 0 checkpoint. Jalur live tidak dijalankan (lihat Bab 6) |
| 2. Crypto tetap jalan | PASS | Test; dua job `BTCUSD` di DB baru melaporkan `not_applicable` |
| 3. Laporan memuat versi dan SHA kalender | PASS | Laporan job `EURUSD` dan `USDCHF` di DB baru dibaca langsung; mutasi X6 |
| 4. Market Data Digest sama | PASS | Hitungan Python auditor cocok untuk DB dan 9 simbol di `db1`, `db2`, dan DB baru, juga dengan binary `intraday-summary` untuk tingkat DB |
| 5. Kalender tersimpan di setiap halaman raw forex | PASS | 686 halaman (ingest dan rerun): 0 `null`, 0 berbeda dari file konfigurasi |
| 6. Label jeda cocok | PASS | 5.754 jeda (bid dan ask, 7 pair): 0 berbeda. Laporan job `EURUSD` 23/389 dan `USDCHF` 24/388 |
| 7. `rebuild-from-raw` sama | PASS | 24 kolom per bar dibandingkan dengan rebuild sesudah rerun: 0 berbeda, kedua digest sama |
| 8. Rerun tidak mengubah apa pun | PASS | 18 job `SUCCEEDED`, 946.398 bar, 0 koreksi. Keadaan sebelum rerun diambil dari laporan pembuat |
| 9. DB lama tidak berubah, riwayat tetap ada | PASS | SHA-256 `db1` dan `db2` sama dengan laporan; baris `P0A-16-F2` tetap ada |

**Tambahan:** 946.398 bar dicocokkan ke raw payload gzip di DB baru. Hash semua payload benar, tidak ada bar tanpa raw, dan selisih harga hanya derau angka desimal dari Exness (paling besar 1e-11) yang hilang saat dibulatkan ke `point_digits`.

## 3. Verifikasi temuan yang diminta K-44

### `P0A-16-F2` (Medium) — RESOLVED

- **Kode:** backfill forex tanpa file kalender kini gagal di fungsi yang dipakai jalur asli dan jalur test.
- **Data:** dibanding `db1` dan `db2`, DB baru hanya berbeda di `data_quality` dan `availability_note`, semuanya `GAP` menjadi `FRESH`: 389 bar berpasangan per pair, USDCHF 388. Tidak ada harga atau waktu yang berubah.
- `db1` dan `db2` tetap berlabel salah, sebagai bukti.

### `P0A-22-F1` (High) — RESOLVED lewat K-44

- **Penyebab:** digest lama memuat `availability` dan `data_quality`. Isi batch dan baris `P0A-16-F2` di registry menyebut sebaliknya, dan itu salah. `db1` dan `db2` punya digest forex yang sama karena label keduanya salah dengan cara yang sama.
- **Dampak:** hanya pada pembanding. Kriteria 4 yang lama tidak mungkin lulus bersama perbaikan label. Data pasar tidak terpengaruh: Market Data Digest 7 pair forex dan `ETHUSD` sama di ketiga DB. `BTCUSD` sama dengan `db2` dan berbeda dari `db1` hanya di `volume` 2 baris (5061 dan 5049, 2026-12-12 07:00 UTC, K-40).
- Algoritma digest lama tidak berubah: nilai `db1` dan `db2` tetap sama.

## 4. Uji mutasi

Lima mutasi batch (M1 sampai M5) dilaporkan pembuat tertangkap dan tidak diulang. Mutasi auditor:

| # | Mutasi | `bdbdb95` | `095d88d` |
|---|---|---|---|
| X1 | Digest pasar tingkat DB tanpa `volume` | **lolos** | tertangkap |
| X2 | Digest pasar tingkat instrumen tanpa `volume` | **lolos** | tertangkap |
| X3 | Digest pasar tingkat instrumen tanpa `high` | **lolos** | tertangkap |
| X4 | Digest penuh tingkat DB tanpa `availability` | **lolos** | tertangkap |
| X5 | Kalender `null` di halaman raw | tertangkap | tidak diulang |
| X6 | Versi dan SHA kalender tertukar di laporan | tertangkap | tidak diulang |

## 5. Temuan

### `P0A-22-A1` (Low) — test tidak menjaga isi digest — diperbaiki

Bar di test tidak punya `volume`, dan `availability` selalu diubah bersama `data_quality`. Field yang hilang dari digest tidak akan ketahuan, padahal digest ini pembanding resmi. Test `digest_lines_match_the_documented_fields_and_order` menyusun nilai harapan dari teks baris ADR-040 untuk keempat digest. Hasil batch ini tidak terpengaruh karena digest dihitung ulang terpisah.

### `P0A-22-A2` (Medium, terbuka, tidak menahan) — pair yang tidak ada di file kalender tetap `SUCCEEDED`

- **Actual:** backfill sintetis `EURGBP` dengan file kalender yang ada: `SUCCEEDED`, bar pembukaan Minggu `GAP`, dan laporan tetap menulis `exness_calendar_v0.3` walau tidak ada satu entri pun untuk pair itu.
- **Dampak sekarang:** belum ada; tujuh pair yang dipakai semuanya terdaftar. Gejalanya sama dengan `P0A-16-F2` bila pair lain ditambahkan.
- **Kenapa tidak diubah:** kriteria 1 hanya menyebut file yang hilang, dan K-25 serta test P0A-17 menetapkan pair tak terdaftar berlabel `GAP`. Menolaknya adalah perubahan perilaku yang perlu keputusan owner.
- **Usul:** tolak dengan pesan yang menyebut pair-nya, sebelum pair di luar tujuh itu di-backfill.

### `P0A-22-A3` (Medium, terbuka, tidak menahan) — backfill ulang tidak memperbaiki label lama

- **Actual:** bar tersimpan `GAP`, lalu di-backfill ulang dengan kalender yang benar. Laporan job menulis 0 jeda hari kerja dan 1 akhir pekan, tetapi bar di DB tetap `GAP`. Itu juga yang terjadi di rerun P0A-16.
- **Penyebab:** perbedaan label saja sengaja tidak dianggap koreksi (`persist_intraday_page`). Kode dari sebelum batch ini.
- **Dampak:** angka jeda di laporan job bukan bukti isi DB, dan pembaruan kalender tidak sampai ke bar yang sudah tersimpan. Sejenis dengan `P0A-21-A5` untuk bar harian.
- **Usul:** diputuskan bersama `P0A-21-A5`, sebelum kalender diperbarui.

### `P0A-22-A4` (Low) — test path gagal di Windows — diperbaiki pembuat

Dua test kriteria 1 gagal di CI Windows (run `52017872911` dan `52018833030`) karena membandingkan teks path. Diperbaiki di `3a4432d` dan `90ccb00`; Windows hijau sejak `90ccb00`.

## 6. Yang tidak dibuktikan

- Penolakan pada jalur live tidak dijalankan, karena audit ini tidak menghubungi Exness. Jalur itu memakai fungsi yang sama dengan test.
- Yang terbukti adalah label sesuai kalender yang dikunci, bukan bahwa kalendernya sesuai jam buka Exness di masa lalu. Dari jeda yang berlabel `FRESH`, 262 per pair (USDCHF 261) hanya lolos lewat kelonggaran satu jam (`P0A-21-A10`).
- Keputusan K-44 dibaca dari ROADMAP di PR ini; auditor tidak melihat percakapan aslinya.
