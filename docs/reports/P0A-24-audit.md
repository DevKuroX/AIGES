# Laporan Audit — Batch P0A-24 (PR #131)

| Field | Nilai |
|---|---|
| PR | [#131](https://github.com/DevKuroX/AIGES/pull/131) (`docs/p0a-24-batch` → `main`) |
| SHA dasar | `a4fbc67` (memuat `main` `83bdebf`) |
| Commit diaudit | `ba7cc15`; kode di `6ddb302` |
| Perubahan auditor | Hanya test (Bab 5) dan dokumen. Kode produksi dan migrasi tidak diubah |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (VPS Linux, 2 vCPU). Auditor juga penulis aturan Bab 4.3 di batch, tetapi bukan penulis kodenya |
| Tanggal | 28 Des 2026 |
| CI | 4 job hijau di `ba7cc15` (run [`52306098830`](https://github.com/DevKuroX/AIGES/actions/runs/52306098830)). CI SHA kepala dicatat di komentar PR saat merge |
| Keputusan | **PASS, merge (squash)** sesudah CI hijau di SHA kepala |

Semua bukti di sini memakai **data sintetis**. Dataset asli tidak dibuka (K-45).

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di `ba7cc15`: 721 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`), sama dengan laporan pelaksana. BEI E2E tidak dilewati. SAKSI Python lulus |
| Lint | `fmt` dan `clippy -D warnings` bersih, termasuk sesudah test auditor |
| Lingkup | Semua file di `Touches`, ditambah file batch dan `P0C-02` (diminta owner, K-53). Migrasi lama tidak berubah; tanpa dependency baru |
| Status | `roadmap-status` OK; batch `Selesai` di commit laporan ini |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Syarat merge owner (K-53)

| Syarat | Verdict | Bukti auditor |
|---|---|---|
| A5, A7, A9 benar-benar diimplementasikan | PASS | Bab 3 |
| Test membuktikan sebelum dan sesudah | PASS | Tabel di bawah; G1 sampai G3 di kode lama diukur auditor sebelum implementasi ada (nilainya sama, labelnya `FRESH`) |
| Kasus gabungan diuji | PASS | G1, G2, G3 lewat biner, dan uji acak Bab 4 |
| STATUS konsisten | PASS | `ROADMAP_STATUS_OK` |
| CI 4/4 | PASS di `ba7cc15` | Diulang di SHA kepala sebelum merge |
| Verifikasi independen Critical | PASS | Laporan ini |

Skenario yang sama lewat biner `83bdebf` dan `ba7cc15` (high/jumlah input/label):

| Skenario | Sebelum | Sesudah |
|---|---|---|
| A7, `as_of` 7 Juni, job sekali | 1.2/23/`GAP` | 1.5/23/`GAP` |
| A9 job sekali, `as_of` 11 Juni | 1.5/24/`FRESH` | 1.7/24/`INVALID` |
| A9 job di antara koreksi, `as_of` 9 dan 11 Juni | 1.2 lalu 1.5, `FRESH` | 1.7 dan 1.7, `INVALID` |
| A5a, dibaca dengan kalender baru | tetap `GAP`, 0 versi baru | `FRESH`; seri lama tetap `GAP` |
| A5b, dibaca dengan kalender baru | tetap `FRESH`, 0 versi baru | `GAP`; seri lama tetap `FRESH` |

## 3. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Identitas kalender | PASS | SHA di laporan sama dengan SHA-256 file kalender; backfill memakai field yang sama (`VenueHolidayConfig.sha256`) |
| 2. Kalender berbeda = seri berbeda | PASS | A5a dan A5b; mutasi X6; X8 sesudah test ditambah (Bab 5) |
| 3. Pembaca menyebut kalender | PASS | Dibaca di kode; mutasi X6 dan X9 |
| 4. Crypto tanpa kalender | PASS | `BTCUSD` menulis `not_applicable`; mutasi X11 |
| 5. A7 | PASS | Skenario A7 lewat biner; uji acak |
| 6. A9 | PASS | Skenario A9 lewat biner; uji acak dibandingkan dengan `load_intraday_bars_as_of` |
| 7. Jalan ulang | PASS untuk data yang bisa disimpan adapter | 0 baris baru di semua seed; pengecualian `P0A-24-A1` (Bab 6) |
| 8. Migrasi dari skema 14 | PASS | DB dibuat biner lama `83bdebf`: 445 bar harian (131 koreksi) dan 10.530 tautan input sama persis sesudah migrasi. Proses dimatikan 120 kali di sekitar migrasi: 63 kali tetap versi 14, 57 kali versi 15, tidak pernah setengah jadi. Biner lama menolak DB versi 15 |
| 9. Kasus normal tidak berubah | PASS | 3 bulan `EURUSD` dan `BTCUSD` dengan koreksi: semua kolom 190 dan 255 baris sama persis antara biner lama dan biner baru dengan `--algorithm-version derived_daily_h1_v1`, termasuk `received_at`, `available_at`, dan digest |
| 10. Laporan CLI | PASS | Dibaca dari keluaran biner |
| 11. Gabungan H1 telat dan jam mundur | PASS | G1, G2, G3 lewat biner, job sekali dan di antara setiap kejadian |
| 12. Gagal tertutup | PASS | Uji acak; mutasi X2, X3, X4, X5, X7, X10 |
| 13. Dua digest harian | PASS | Digest data pasar v1 sama dengan v2, digest penuh berbeda |

## 4. Uji acak auditor

Uji acak pelaksana mengambil daftar input versi pertama dari kode produksi dan hanya 8 percobaan. Auditor menulis pembanding terpisah dari catatan kejadiannya sendiri:

- 3 hari (termasuk Minggu yang digabung ke Senin), bid dan ask, dua pair di DB yang sama, OHLCV lengkap;
- H1 telat, koreksi bertumpuk, koreksi dibalik, waktu sama persis, jam mundur, dan job pertama yang baru jalan sesudah beberapa kejadian;
- dua DB per seed: job di titik acak, dan job sekali di akhir.

Hasil: 420 seed, 89.854 bar dibandingkan di setiap waktu kejadian ±1 detik, 13.175 di antaranya `INVALID`, 257 seri memuat H1 telat dan jam mundur sekaligus. **0 perbedaan.**

## 5. Mutasi

Semua gagal saat test berjalan, bukan saat kompilasi. Baseline tanpa mutasi lulus lebih dulu.

| # | Mutasi | Hasil |
|---|---|---|
| M8, M10, M15 | Diulang dari tabel batch | KILLED |
| X1 | Waktu terima yang sama dianggap mundur | KILLED |
| X2, X3 | H1 telat, atau koreksi, yang meragukan diabaikan | KILLED |
| X4 | Jam mundur hanya dilihat dari sisi bid | KILLED |
| X5 | `GAP` mengalahkan `INVALID` | KILLED |
| X6 | `as_of` mencampur kalender | KILLED |
| X7 | Perubahan label saja tidak disimpan | KILLED |
| X8 | Input versi pertama diambil dari kalender lain | **Lolos di `ba7cc15`**, KILLED sesudah `new_calendar_generation_ignores_first_version_inputs_of_other_calendars` ditambahkan |
| X9 | SHA kalender kosong diterima | KILLED |
| X10 | `has_data_quality_block()` meloloskan `INVALID` | KILLED |
| X11 | Crypto ditandai `unknown` | KILLED |
| X12 | DB menerima `INVALID` tanpa alasan | **Lolos di `ba7cc15`**, KILLED sesudah aturan `CHECK` diuji langsung di `p0a24_calendar_and_quality_constraints` |

X8 dan X12 adalah celah test. Kodenya sudah benar: kedua test lulus tanpa mengubah kode produksi.

## 6. Temuan

**P0A-24-A1 (Low, tidak menahan).** Satu hari punya H1 `QUARANTINED` sejak jalan pertama, di jam yang dijelaskan kalender.

- Diharapkan: jalan ulang tanpa input baru menambah 0 baris.
- Aktual: setiap jalan ulang menambah 2 baris. Label dan nilai terbaru tetap benar (`GAP`) di kasus yang diuji.
- Penyebab: daftar input versi pertama hanya memuat H1 yang layak pakai. H1 tidak layak itu dianggap H1 telat pada jalan berikutnya, jadi versi tanpa dan dengan H1 itu terus ditulis bergantian.
- Kenapa tidak menahan: adapter Exness dan Binance hanya menyimpan bar `FRESH` atau `GAP` (dicek di `normalize` keduanya), jadi keadaan ini belum bisa terjadi. Sama dengan `P0A-21-A6`.
- Usulan: simpan juga H1 tidak layak yang ada saat versi pertama dibentuk. Ini mengubah isi tabel, jadi dikerjakan bersama `P0A-21-A6` sebelum ada sumber yang menyimpan H1 tidak layak.

**Status temuan lama:** `P0A-21-A5`, `-A7`, dan `-A9` menjadi `RESOLVED`. Bagian `derive-daily-bars` dari `AUD-P0-DATA-16` tertutup; pemeriksaan isi kalender di loader tetap terbuka. `P0A-21-A6`, `-A8`, `-A10`, dan `P0A-22-A3` tidak berubah.

## 7. Yang belum terbukti

- Perilaku di dataset asli dan kebenaran isi kalender.
- Strategi benar-benar menolak bar `INVALID` dan `GAP`: baru ada fungsinya (`has_data_quality_block()`), pemakaiannya di P0B-06.
- Jam mundur hanya terdeteksi bila listing itu sudah punya H1 dengan waktu terima yang lebih baru.
