# PoC P0A-02 — Binance Spot Public Data Read-Only (`A-02`)

Crate PoC mandiri read-only (di luar workspace) untuk memverifikasi kapabilitas data publik Binance Spot (`BTCUSDT`, `ETHUSDT`) tanpa API key, tanpa akun, dan tanpa endpoint order/privat.

## Lingkungan & Metode

- **Tanggal UTC:** `2026-12-20` (`15:33Z` – `16:40Z`)
- **OS / Hardware:** Windows 10 Pro (`x86_64-pc-windows-msvc`), Intel Celeron N4000 (2 core)
- **Endpoint publik:** REST `https://api.binance.com`, WS `wss://stream.binance.com:9443`, Arsip `https://data.binance.vision`
- **Dependensi crate PoC:** `chrono`, `clap`, `futures-util`, `hex`, `reqwest` (rustls), `rust_decimal`, `serde`, `serde_json`, `sha2`, `thiserror`, `tokio`, `tokio-tungstenite` (rustls), `zip` (deflate). Tidak ada dependensi baru untuk workspace utama.
- **Ringkasan hasil ter-commit (tanpa data mentah):**
  - `results/network_access.json`
  - `results/rest_archive_summary.json`
  - `results/ws_bookticker_summary.json`
  - `results/revision_check.json`

## Tabel Kapabilitas (Bab 4 Butir 1–9)

| # | Butir | Verdict | Bukti & Angka Aktual |
|---|---|---|---|
| 1 | **Akses jaringan** (DNS + HTTPS, dengan & tanpa Tailscale DNS) | **PASS** | Dengan Tailscale DNS (`100.100.100.100`): `api.binance.com` (`18.64.21.130`), `stream.binance.com` (`52.194.121.38` dst.), `data.binance.vision` (`13.35.1.67` dst.), REST `/api/v3/ping` HTTP `200`, arsip `.CHECKSUM` HTTP `200`, WS tersambung & reconnect sukses. Query DNS langsung ke gateway ISP (`10.10.1.1`) juga mengembalikan IP AWS Binance asli (tidak ada sinkhole `::1`/`202.3.218.137`). |
| 2 | **Metadata & rate limit** | **PASS** | `exchangeInfo`: `BTCUSDT` (`TRADING`, tick `0.01`, step `0.00001`, minQty `0.00001`, minNotional `5`), `ETHUSDT` (`TRADING`, tick `0.01`, step `0.0001`, minQty `0.0001`, minNotional `5`). Rate limit resmi: `REQUEST_WEIGHT` `6000/1m`, `RAW_REQUESTS` `300000/5m`, header teramati `X-MBX-USED-WEIGHT-1M: 20`. Limiter headroom `75%` → efektif `4500/1m`. Sumber: `https://raw.githubusercontent.com/binance/binance-spot-api-docs/master/rest-api.md` (akses `2026-12-20`). |
| 3 | **Kedalaman histori & REST vs Arsip** | **PASS** | `BTCUSDT` & `ETHUSDT` `1d` sejak `2017-08-17T00:00:00Z`, `1h` sejak `2017-08-17T04:00:00Z` (arsip `2017-08` HTTP `200`). Pembanding 1 bulan (`2024-11`): `30/30` bar `1d` dan `720/720` bar `1h` untuk kedua simbol **100% identik** (canonical OHLCV SHA-256 cocok eksak, 4/4 `.CHECKSUM` SHA-256 cocok). |
| 4 | **Bid/ask** (histori + WS `bookTicker` ≥ 30 menit) | **PASS** | S3 `data/spot/monthly/` hanya memuat 3 prefix (`aggTrades/`, `klines/`, `trades/`); **tidak ada** histori `bookTicker` spot. Rekam WS `bookTicker` `1860s` (`15:39:34Z`–`16:10:34Z`): `BTCUSDT` `264.694` tick (median `88`/dtk, p95 `434`/dtk, maks `1.123`/dtk; spread median `0,01` / `0,0022 bps`, p99 `1,20` / `0,2589 bps`); `ETHUSDT` `178.739` tick (median `59`/dtk, p95 `313`/dtk, maks `793`/dtk; spread median `0,01` / `0,0652 bps`, p99 `0,07` / `0,4560 bps`); `0` `ask < bid`; `0` disconnect tak terduga; reconnect terencana berhasil. |
| 5 | **Kualitas & zona waktu UTC** | **PASS** | 4/4 set bulanan (`2024-11`): `0` duplikat, `0` non-monoton, `0` bar hilang, `0` OHLC invalid, `0` harga ≤ 0; WS: `0` `ask < bid`. Zona waktu resmi UTC (`"timezone": "UTC"`, `startTime`/`endTime` selalu UTC di `rest-api.md`). Catatan arsip: sejak `2025-01-01` timestamp arsip spot berformat mikrodetik (`binance-public-data/README.md`, akses `2026-12-20`). |
| 6 | **Revisi (jeda ≥ 1 jam)** | **PASS** | 72 bar `1h` tertutup (`BTCUSDT` & `ETHUSDT`) diambil pada `15:39:17Z` dan diambil ulang pada `16:39:55Z` (`elapsed_s = 3638s ≥ 3600s`): **100% identik** (`all_identical = true`). Catatan: `binance-public-data/README.md` menyatakan file arsip dapat diperbarui bila ditemukan koreksi historis. |
| 7 | **Kalender (masukan A-10)** | **PASS** | Spot crypto beroperasi **24/7 UTC**. Jadwal maintenance terencana diumumkan per-event di `https://www.binance.com/en/support/announcement` (akses `2026-12-20`), bukan kalender statis tahunan. Untuk A-10: venue `binance:SPOT` berstatus `OPEN` 24/7 kecuali jendela maintenance terjadwal/status simbol `!= TRADING`. |
| 8 | **Syarat pemakaian data (ToS)** | **INCONCLUSIVE** | `https://github.com/binance/binance-public-data` tidak memiliki file `LICENSE` (HTTP `404`, akses `2026-12-20`). `https://www.binance.com/en/terms` mengembalikan HTTP `202` dengan body kosong (`0` byte, WAF/JS challenge) ke klien non-browser sehingga klausul verbatim mengenai penyimpanan lokal, riset pribadi, redistribusi, dan penggunaan komersial tidak dapat diverifikasi langsung. **Tidak menyimpulkan izin yang tidak tertulis; butuh konfirmasi tertulis owner.** |
| 9 | **Catatan regulasi OJK** | **PASS** | Berdasarkan halaman resmi OJK (`https://ojk.go.id/id/Fungsi-Utama/ITSK/Perizinan-ITSK-Aset-Keuangan-Digital-Aset-Kripto/Default.aspx`, akses `2026-12-20`), `Binance.com` tidak tercantum dalam daftar Penyelenggara Perdagangan Aset Keuangan Digital (PAKD) berizin OJK (entitas berizin di Indonesia antara lain Tokocrypto/PT Aset Digital Berkat, Indodax, Pintu, dll.). Fakta ini bukan blocker data riset A-02, tetapi menjadi **risiko regulasi eksplisit untuk P2 (eksekusi)**. |

## Rekomendasi

- **Teknis:** Binance Spot **sangat layak lanjut ke A-07** sebagai sumber data crypto publik (histori `1d`/`1h` sejak `2017-08-17` UTC, 100% konsisten REST vs arsip ber-checksum, WS `bookTicker` stabil dengan 0 cacat). Perhatikan dua hal teknis di A-07/A-11: (1) normalisasi timestamp arsip mikrodetik mulai `2025-01-01`, dan (2) laju tick WS tinggi (`~147` median / `~1.900` puncak tick/dtk gabungan 2 pair) untuk proyeksi kapasitas disk P0A-08.
- **Tata kelola (blocker penutupan A-02 → Selesai):** Owner perlu meninjau dan mengonfirmasi secara tertulis klausul ToS `binance.com/en/terms` terkait penyimpanan lokal data pasar publik untuk riset pribadi sebelum A-02 dinaikkan ke `Selesai` (dan sebelum A-07 dimulai). Cadangan Indodax tetap disiapkan bila owner memilih platform berizin OJK untuk eksekusi P2.
