# Validasi dataset Dukascopy — AIGES P0-A global

- Retrieval: `2026-12-16T10:48:50.015843Z` sampai `2026-12-16T12:12:51.747535Z`
- URL pattern: `https://datafeed.dukascopy.com/datafeed/{SYMBOL}/{YYYY}/{MM_ZERO_INDEXED}/{DD}/{HH}h_ticks.bi5` (bulan zero-indexed)
- Sampel: empat minggu UTC penuh per instrumen; tick mentah tidak disimpan permanen.
- Status dokumen ini: bukti validasi kandidat, **bukan P0-A PASS dan bukan Statistical PASS**.

## Kesimpulan

**Layak bersyarat sebagai kandidat utama implementasi P0-A dari sisi kualitas tick yang berhasil diambil; kelengkapan retrieval belum terbukti dan belum layak dinyatakan provider final.**
Bid/ask tick, timestamp jam UTC, skala harga, dan agregasi H1 terbukti pada sampel. Syarat yang masih blocking untuk provider final adalah klarifikasi tertulis lisensi penggunaan personal, penyimpanan database lokal, akses otomatis, dan redistribusi; validasi ini tidak menemukan lisensi datafeed terpisah yang cukup jelas untuk menganggap semua pemakaian tersebut diizinkan.

## Audit jam error retrieval

Dari 2.688 jam diminta, 1.927 jam HTTP 200 (1.355 berisi tick, 572 kosong) dan 761 jam error retrieval. Kategori error: HTTP 503 sebanyak 373, timeout 205, koneksi ditutup tanpa respons 150, dan TLS EOF/handshake 33. Tidak ada HTTP 403, 429, atau 404. Karena itu jam error **bukan bukti gap dataset atau pasar tutup**; statistik tick/spread di laporan hanya mencakup file yang berhasil diambil.

Run awal memakai concurrency 16 dan tiga attempt per file dengan backoff sangat pendek, sehingga rate limiting/ketidakstabilan endpoint atau proxy dapat memperburuk kegagalan. Pemeriksaan ulang 48 jam pertama USDJPY 2020-03-09 dengan workers 4 dan 8 sama-sama hanya berhasil 30/48, jadi concurrency bukan satu-satunya penyebab. Retry sekuensial delapan jam error USDJPY/XAUUSD berhasil pada satu file (USDJPY 2024-06-03 01:00 UTC: HTTP 200, 18.575 byte, 3.980 tick), membuktikan setidaknya sebagian file error sebenarnya tersedia; tujuh lainnya tetap gagal transport dan berstatus inconclusive. Implementasi P0-A wajib memakai concurrency rendah, retry/backoff panjang, checkpoint per file, dan pemisahan status retrieval dari gap pasar.

## Hasil per instrumen/periode

| Instrumen | Periode | Jam isi/kosong/error | Tick | Tick/jam isi | Spread med/p90/p99/max | Mid min–max | Anomali utama |
|---|---|---:|---:|---:|---:|---:|---|
| EURUSD | 2020-covid-us-dst | 116/44/8 | 1,337,354 | 11,529 | 0.500/0.900/5.000/34.400 pip | 1.10550–1.14957 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 1 |
| EURUSD | 2022-eu-dst-end | 103/41/24 | 986,155 | 9,574 | 0.500/0.600/1.000/13.900 pip | 0.98069–1.00937 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| EURUSD | 2024-normal | 118/48/2 | 317,111 | 2,687 | 0.200/0.300/1.600/10.400 pip | 1.07653–1.09160 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| EURUSD | 2026-latest-complete-week | 111/38/19 | 656,586 | 5,915 | 0.300/0.400/1.400/11.200 pip | 1.07545–1.08977 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| GBPUSD | 2020-covid-us-dst | 119/48/1 | 1,155,865 | 9,713 | 1.400/2.200/12.400/40.000 pip | 1.22612–1.32005 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| GBPUSD | 2022-eu-dst-end | 115/46/7 | 1,411,205 | 12,271 | 1.400/1.900/3.500/25.000 pip | 1.12582–1.16454 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| GBPUSD | 2024-normal | 104/44/20 | 291,820 | 2,806 | 0.700/1.000/3.500/18.500 pip | 1.26944–1.28180 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| GBPUSD | 2026-latest-complete-week | 112/41/15 | 675,736 | 6,033 | 0.600/0.800/2.665/29.800 pip | 1.28971–1.30628 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| USDJPY | 2020-covid-us-dst | 16/0/152 | 214,650 | 13,416 | 0.600/1.300/5.000/26.500 pip | 101.56750–104.26750 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 2 |
| USDJPY | 2022-eu-dst-end | 46/9/113 | 417,492 | 9,076 | 0.700/1.200/8.400/28.600 pip | 145.98100–149.10000 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 1 |
| USDJPY | 2024-normal | 93/41/34 | 531,473 | 5,715 | 0.600/0.900/2.000/34.400 pip | 154.55050–157.47500 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| USDJPY | 2026-latest-complete-week | 64/39/65 | 497,070 | 7,767 | 0.400/0.600/0.900/13.700 pip | 160.30200–161.74250 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>50bps 0 |
| XAUUSD | 2020-covid-us-dst | 45/42/81 | 800,788 | 17,795 | 0.367/0.477/0.747/2.960 USD | 1,504.75000–1,703.14500 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>100bps 4 |
| XAUUSD | 2022-eu-dst-end | 88/38/42 | 718,265 | 8,162 | 0.445/0.486/0.526/4.295 USD | 1,638.12500–1,674.92000 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>100bps 0 |
| XAUUSD | 2024-normal | 45/35/88 | 441,479 | 9,811 | 0.400/0.440/0.500/1.974 USD | 2,286.83650–2,387.79500 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>100bps 0 |
| XAUUSD | 2026-latest-complete-week | 60/18/90 | 1,436,897 | 23,948 | 0.500/0.687/0.842/8.579 USD | 3,644.79500–3,843.06500 | ask<bid 0; zero 0; dup 0; nonmono 0; jump>100bps 2 |

## Skala harga

- EURUSD: skala `100,000`; raw sample median `113,450.0` menghasilkan mid `1.13450`, konsisten dengan rentang lebar 0.5–2.0 dan rentang teramati seluruh sampel. Kandidat skala lain dicatat di JSON.
- GBPUSD: skala `100,000`; raw sample median `129,243.0` menghasilkan mid `1.29243`, konsisten dengan rentang lebar 0.5–2.5 dan rentang teramati seluruh sampel. Kandidat skala lain dicatat di JSON.
- USDJPY: skala `1,000`; raw sample median `102,330.5` menghasilkan mid `102.33050`, konsisten dengan rentang lebar 50.0–250.0 dan rentang teramati seluruh sampel. Kandidat skala lain dicatat di JSON.
- XAUUSD: skala `1,000`; raw sample median `1,662,515.0` menghasilkan mid `1,662.51500`, konsisten dengan rentang lebar 500.0–10000.0 dan rentang teramati seluruh sampel. Kandidat skala lain dicatat di JSON.

## Gap, weekend, DST, dan rollover

Jam kosong/error dan timestamp tick pertama/terakhir per hari dicatat lengkap di JSON. Klasifikasi `trading_hours_empty_approx_utc` memakai pendekatan penutupan weekend Jumat 21:00 UTC–Minggu 20:00 UTC, sehingga jam transisi DST harus dibaca sebagai observasi, bukan kalender resmi provider. Gap weekday terpanjang dan gap keseluruhan juga tersedia per instrumen/periode di JSON.

- EURUSD 2020-covid-us-dst: trading-empty approx `1`, gap weekday terpanjang `3,602.5` detik (2020-03-12T00:59:58.086000Z → 2020-03-12T02:00:00.576000Z), first/last `2020-03-09T00:00:00.627000Z` / `2020-03-15T23:59:59.972000Z`.
- EURUSD 2022-eu-dst-end: trading-empty approx `1`, gap weekday terpanjang `7,203.5` detik (2022-10-27T00:59:56.591000Z → 2022-10-27T03:00:00.121000Z), first/last `2022-10-24T00:00:00.254000Z` / `2022-10-30T23:59:58.543000Z`.
- EURUSD 2024-normal: trading-empty approx `1`, gap weekday terpanjang `3,601.5` detik (2024-06-06T08:59:59.187000Z → 2024-06-06T10:00:00.677000Z), first/last `2024-06-03T00:00:00.018000Z` / `2024-06-09T23:59:57.598000Z`.
- EURUSD 2026-latest-complete-week: trading-empty approx `2`, gap weekday terpanjang `7,202.5` detik (2026-12-10T08:59:57.531000Z → 2026-12-10T11:00:00.061000Z), first/last `2026-12-07T00:00:00.113000Z` / `2026-12-13T23:59:58.072000Z`.
- GBPUSD 2020-covid-us-dst: trading-empty approx `1`, gap weekday terpanjang `3,600.1` detik (2020-03-12T07:59:59.928000Z → 2020-03-12T09:00:00.005000Z), first/last `2020-03-09T00:00:00.189000Z` / `2020-03-15T23:59:59.993000Z`.
- GBPUSD 2022-eu-dst-end: trading-empty approx `1`, gap weekday terpanjang `7,200.6` detik (2022-10-27T10:59:59.461000Z → 2022-10-27T13:00:00.031000Z), first/last `2022-10-24T01:00:00.028000Z` / `2022-10-30T23:59:59.496000Z`.
- GBPUSD 2024-normal: trading-empty approx `1`, gap weekday terpanjang `7,202.0` detik (2024-06-06T07:59:59.128000Z → 2024-06-06T10:00:01.125000Z), first/last `2024-06-03T00:00:00.167000Z` / `2024-06-09T23:59:53.664000Z`.
- GBPUSD 2026-latest-complete-week: trading-empty approx `2`, gap weekday terpanjang `10,800.6` detik (2026-12-09T16:59:59.483000Z → 2026-12-09T20:00:00.046000Z), first/last `2026-12-07T00:00:00.114000Z` / `2026-12-13T23:59:59.681000Z`.
- USDJPY 2020-covid-us-dst: trading-empty approx `0`, gap weekday terpanjang `7,200.3` detik (2020-03-09T08:59:59.961000Z → 2020-03-09T11:00:00.258000Z), first/last `2020-03-09T00:00:00.016000Z` / `2020-03-10T00:59:59.442000Z`.
- USDJPY 2022-eu-dst-end: trading-empty approx `1`, gap weekday terpanjang `75,600.6` detik (2022-10-27T00:59:59.616000Z → 2022-10-27T22:00:00.172000Z), first/last `2022-10-24T18:00:00.199000Z` / `2022-10-28T09:59:57.419000Z`.
- USDJPY 2024-normal: trading-empty approx `1`, gap weekday terpanjang `10,804.4` detik (2024-06-03T21:59:57.357000Z → 2024-06-04T01:00:01.769000Z), first/last `2024-06-03T00:00:00.058000Z` / `2024-06-09T23:59:59.993000Z`.
- USDJPY 2026-latest-complete-week: trading-empty approx `1`, gap weekday terpanjang `54,000.2` detik (2026-12-07T07:59:59.798000Z → 2026-12-07T23:00:00.011000Z), first/last `2026-12-07T00:00:00.098000Z` / `2026-12-13T23:59:56.041000Z`.
- XAUUSD 2020-covid-us-dst: trading-empty approx `3`, gap weekday terpanjang `129,600.6` detik (2020-03-10T12:59:59.959000Z → 2020-03-12T01:00:00.582000Z), first/last `2020-03-09T00:00:00.038000Z` / `2020-03-15T23:59:59.902000Z`.
- XAUUSD 2022-eu-dst-end: trading-empty approx `4`, gap weekday terpanjang `14,400.5` detik (2022-10-27T06:59:59.645000Z → 2022-10-27T11:00:00.099000Z), first/last `2022-10-24T00:00:00.159000Z` / `2022-10-28T19:59:56.804000Z`.
- XAUUSD 2024-normal: trading-empty approx `2`, gap weekday terpanjang `39,600.4` detik (2024-06-05T05:59:59.603000Z → 2024-06-05T17:00:00.048000Z), first/last `2024-06-03T22:00:01.123000Z` / `2024-06-07T20:59:58.139000Z`.
- XAUUSD 2026-latest-complete-week: trading-empty approx `3`, gap weekday terpanjang `28,800.7` detik (2026-12-09T14:59:59.888000Z → 2026-12-09T23:00:00.555000Z), first/last `2026-12-07T00:00:00.050000Z` / `2026-12-11T07:59:59.941000Z`.

## Agregasi H1/H4

Setiap file jam membentuk satu bar H1 bid/ask/mid dari tick di `[jam, jam+1 jam)` tanpa forward-fill; contoh bar hasil rekonsiliasi per instrumen/periode ada di JSON. H4 dapat dibangun dengan mengelompokkan empat bar H1 UTC berurutan dan menandai grup yang memiliki jam kosong/error sebagai tidak lengkap. Ini membuktikan kelayakan mekanis agregasi, bukan memilih alignment sesi final.

## Lisensi dan provenance

- Fakta endpoint: file `.bi5` per jam dapat diakses tanpa kredensial pada retrieval ini; setiap file dicatat status HTTP, byte, SHA-256, attempts, dan tick count di JSON.
- Dokumentasi resmi Dukascopy Historical Price Data menjelaskan file `.bi5`, record 20 byte big-endian, timestamp UTC, serta point value FX/JPY; untuk instrumen non-FX dokumentasi itu meminta konfirmasi point value ke provider. URL: https://wiki.dukascopy.com/en/development/data-export
- Dokumentasi resmi tersebut terutama menjelaskan jalur S3 Requester Pays harian, bukan memberi lisensi eksplisit untuk endpoint hourly `datafeed.dukascopy.com`, penyimpanan database AIGES, atau redistribusi.
- Ketentuan website Dukascopy yang ditemukan melalui kutipan sekunder membatasi penggunaan personal/non-commercial dan memuat larangan automated acquisition, database construction, serta redistribution. Karena teks resmi yang berlaku persis untuk datafeed ini belum terverifikasi langsung, status lisensi adalah **blocking untuk provider final/repository**, bukan izin yang diasumsikan.
- Artefak validasi ini hanya menyimpan ringkasan, hash, dan contoh bar; tick mentah tidak disimpan atau didistribusikan.

## Penilaian terhadap PRD P0-A

| Kebutuhan | Bukti sampel | Status |
|---|---|---|
| Bid/ask historis | Tick ask dan bid terpisah pada empat instrumen | Terpenuhi pada sampel |
| Timestamp UTC | Path jam + offset ms; pola weekend/DST teramati | Terpenuhi mekanis; semantik resmi perlu konfirmasi |
| Sesi/rollover | Kepadatan dan jam kosong dapat dipetakan | Perlu Data Contract final |
| Gap eksplisit | Status/byte/hash/tick count per jam | Terpenuhi untuk audit sampel |
| Provenance/reproducibility | URL pattern, retrieval time, hash file, script | Terpenuhi |
| Lisensi personal/database/redistribusi | Belum jelas/restriktif | **Blocking provider final** |
| Kelengkapan histori penuh | Hanya empat minggu sampel | Belum terbukti |

## Keterbatasan

- Empat minggu tidak membuktikan kelengkapan bertahun-tahun, semua hari libur, perubahan format/skala, atau kualitas saat event ekstrem lain.
- Volume adalah field provider dan tidak diperlakukan sebagai volume transaksi terpusat.
- Spread Dukascopy adalah spread provider, bukan jaminan spread broker eksekusi AIGES kelak.
- Timestamp historis adalah rekonstruksi file provider; tidak membuktikan `received_at`/`available_at` point-in-time pada masa lalu.
- Kalender ekonomi, swap, komisi, contract size, dan aturan sesi final berada di luar validasi dataset ini.

## Reproduksi

```bash
python3 research/p0-global/validate_dukascopy.py --workers 4 --resume
```

JSON hasil: `dukascopy-validation.json`; SHA-256 ringkasan kanonis: `88b18ba1fbb342708a81a62229de46d23120b20276d0301966bc7f71109c32b5`.
