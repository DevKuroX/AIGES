# P0A-04 — Kapabilitas CFD Saham US di Exness (read-only)

| Atribut | Nilai |
|---|---|
| Batch / Task | `P0A-04` / `A-03` ([`docs/roadmap/batches/P0A-04-a03-exness-stock-cfd-validation.md`](../../../docs/roadmap/batches/P0A-04-a03-exness-stock-cfd-validation.md)) |
| Status | **Sebagian** — ketersediaan & kondisi instrumen terbukti; histori, sesi, bid/ask, corporate action, dan revisi **tidak dapat diverifikasi** karena seluruh 103 instrumen kategori `Stocks` berstatus `trading_disabled` dan `getCandleHistory` mengembalikan `404 MARKET_INSTRUMENT_NOT_FOUND`. |
| Tanggal pengukuran (UTC) | `2026-12-22T14:33Z` – `2026-12-22T14:41Z` (run final `2026-12-22T14:40:55Z`) |
| Lingkungan | Windows 10 Pro `10.0.19045`, `rustc 1.100.1`, crate PoC mandiri `research/poc/exness-api/` |
| Akun uji | Akun **DEMO** (`is_demo = true`, `account_id = ***8261`, `account_type = Standard`, `stream_id = sg4.3.trial.std`, `currency = IDR`, `leverage = 2000`) |
| Mode operasi | **100% read-only (`GET`)**; 0 order/posisi. |

Data mentah disimpan di luar repo (`data/poc05/` / `%TEMP%`), **tidak di-commit**. Ringkasan statistik: [`summary.json`](summary.json).

---

## 1. Metode

Perluasan read-only PoC-05 (`research/poc/exness-api/`):

- `stock.rs` — filter kategori saham (`is_stock_category`, hanya `category` provider: `stock`/`share`/`equity`, **bukan** `calc_mode`), parser `trade_sessions` (hanya entri `trade_mode == "enabled"`), klasifikasi gap luar/dalam sesi, pembanding jam bursa US (DST Maret/November), statistik spread bid/ask, seleksi simbol likuid.
- `stock_probe.rs` — subcommand `stock-cfd-probe` (butir 1–6, 8, 9) dan `stock-revision-check` (butir 7).
- `rate_limiter.rs` — **pacing per method** (`min_gap = window / effective_limit`) ditambahkan setelah run 1–2 memicu `HTTP 429` (lihat `P0A-04-F2`).
- `client.rs` — retry `HTTP 401 code 1001` sekali dengan signature baru (F-46, sama dengan adapter A-06); statistik `requests_total` / `http_429_count`.
- `main.rs` — subcommand `stock-cfd-probe`, `stock-revision-check`, diagnostik `condition-smoke` / `candle-smoke`.

Perintah:

```bash
cargo run --offline -- --raw-dir "$TEMP/aiges-p0a04-raw" stock-cfd-probe --top-n 5 --out-dir research/p0-a/exness-stock-cfd
```

---

## 2. Tabel Kapabilitas (Bab 4 Butir 1–9)

| # | Butir | Verdict | Bukti |
|---|---|---|---|
| 1 | Ketersediaan instrumen kategori saham | **PASS** | `getAvailableInstrumentList` 337 instrumen; `getInstrumentCondition` 337/337 sukses (`condition_errors=0`). Kategori: `Exotic 155`, `Stocks 103`, `Minors 21`, `Metals 17`, `Indices 15`, `Crypto 14`, `Majors 7`, `Energies 3`, `Heartbeat 1`, `Other 1`. Contoh saham: `AAPL, ABBV, ABT, ADBE, ADP, AMC, AMD, AMGN, AMT, AMZN, ANT, ATVI, AVGO, BA, BABA, …` |
| 2 | Kondisi 5 simbol likuid | **PASS** | `AAPL, MSFT, NVDA, AMZN, TSLA` (semua ada). `point_digits=2`, `contract_size=100`, `volume_min=0.01`, `volume_step=0.01`, `volume_max=10`, `margin_percent=0.05`, `swap_long/short` negatif (mis. AAPL `-6.2/-4.7`, MSFT `-8.3/-6.9`), `swap_multipliers` Jumat `3×`. **Semua `trade_mode: "trading_disabled"`**; 103/103 saham `trading_disabled`. |
| 3 | Kedalaman histori H1 & D1 | **FAIL** | `getCandleHistory` untuk 5/5 simbol (H1) mengembalikan `HTTP 404`, `code 4000`, `error_message: "MARKET_INSTRUMENT_NOT_FOUND"`. D1 tidak diminta (dihentikan setelah 404). `earliest_utc=null`, `bar_count=0`, `bid_ask_separate=false`. |
| 4 | Jam sesi vs bursa US (termasuk DST) | **FAIL** | Array `trade_sessions` non-kosong untuk 103/103 saham, tetapi **semua entri `trade_mode: "trading_disabled"`** → jendela sesi aktif (`enabled`) = **0/103**. Perbandingan terhadap sesi reguler US (Maret/November DST) tidak dapat dilakukan (`provider_open/close = null`). |
| 5 | Bid/ask & spread median | **FAIL** | Tidak ada bar (404) → `sample_count=0`; properti bid/ask terpisah dan spread median tidak teramati. |
| 6 | Corporate action | **INCONCLUSIVE** | Tidak ada bar D1 → lompatan harga pada tanggal split (`AAPL 2020-08-31 4:1`, `NVDA 2024-06-10 10:1`, `AMZN 2022-06-06 20:1`, `TSLA 2020-08-31 5:1`, `MSFT` tanpa split diketahui) tidak dapat diuji. Tidak ada asumsi. |
| 7 | Revisi (tarik ulang jeda ≥ 1 jam) | **NOT RUN** | Tidak ada bar yang bisa ditarik ulang; snapshot revisi kosong (`revision_check: null`). Uji digest tidak mungkin dilakukan tanpa histori. |
| 8 | Batas request (limiter A-06 cukup, 0× 429) | **PASS** (dengan pacing) | Run final: `346` request, **`0`× HTTP 429**. Sebelum pacing ditambahkan, run 1 (`476` req) mencatat `61`× 429 dan run 2 (`423` req) `62`× 429 hingga akun sempat di-throttle (`getAccessPoint` 429 ×3). Lihat `P0A-04-F2`. |
| 9 | Bias survivorship | **PASS** | `103` simbol saham saat ini; tidak ada endpoint instrumen delisted/dihapus di Trader API read-only → histori saham yang pernah dihapus tidak dapat diketahui. Label `survivorship_bias` wajib ikut ke setiap dataset saham (P0A-05/A-08). |

---

## 3. Kondisi 5 Simbol Terpilih (`2026-12-22T14:40Z`)

| Simbol | `category` | `calc_mode` | `trade_mode` | `digits` | `contract_size` | `vol_min/step/max` | `margin` | `swap_long/short` | Sesi aktif (`enabled`) |
|---|---|---|---|---:|---:|---|---:|---:|---|
| `AAPL` | Stocks | cfd | `trading_disabled` | 2 | 100 | `0.01 / 0.01 / 10` | 0.05 | `-6.2 / -4.7` | 0 |
| `MSFT` | Stocks | cfd | `trading_disabled` | 2 | 100 | `0.01 / 0.01 / 10` | 0.05 | `-8.3 / -6.9` | 0 |
| `NVDA` | Stocks | cfd | `trading_disabled` | 2 | 100 | `0.01 / 0.01 / 10` | 0.05 | `-2.6 / -3.1` | 0 |
| `AMZN` | Stocks | cfd | `trading_disabled` | 2 | 100 | `0.01 / 0.01 / 10` | 0.05 | `-4.9 / -3.7` | 0 |
| `TSLA` | Stocks | cfd | `trading_disabled` | 2 | 100 | `0.01 / 0.01 / 10` | 0.05 | `-7.2 / -5.4` | 0 |

Catatan: `trade_sessions` berisi jadwal mingguan (mis. `Thu 00:55:00–02:04:59`, `… Fri 23:59:59`, `Sat 00:55:00–23:59:59`) dengan `trade_mode: "trading_disabled"` pada setiap entri — **array tidak kosong bukan bukti sesi aktif**.

---

## 4. Temuan

- **`P0A-04-F1` (High — blocker data saham di akun demo Standard):** 103 instrumen kategori `Stocks` terdaftar, tetapi **103/103 `trading_disabled`**, 0/103 memiliki sesi `enabled`, dan `getCandleHistory` untuk 5 simbol likuid mengembalikan `404 MARKET_INSTRUMENT_NOT_FOUND` pada H1 (D1 tidak diuji setelah 404). Tidak ada satu bar pun yang dapat diambil dari akun demo ini. Penyebab belum dapat dipastikan dari API read-only (kemungkinan entitlement akun/tipe akun atau ketersediaan produk CFD saham pada akun demo `Standard` `sg4.3.trial.std`); perlu konfirmasi Exness atau uji pada akun demo tipe lain sebelum P0A-05.
- **`P0A-04-F2` (Medium — pacing limiter Exness):** Dengan limiter bucket A-06 tanpa pacing (`headroom 0.75`, `getCandleHistory 2/1s`, global `15/1s`), probe run 1–2 memicu `61`–`62`× `HTTP 429`; setelah 62× 429 akun sempat di-throttle sementara (`getAccessPoint` 429 berturut-turut → `RepeatedRateLimit`), pulih setelah ±10 menit. Setelah ditambahkan pacing per method (`min_gap = window / effective_limit`), run 3–4 (`346` req) menghasilkan **0× 429**. Implikasi: limiter produksi `crates/data/src/providers/exness/rate_limiter.rs` (A-06) perlu diverifikasi ulang untuk beban backfill beruntun (P0A-03/P0A-05); retry 429 saja tidak cukup.
- **`P0A-04-F3` (Low — bentuk `trade_sessions` saham):** Semua saham mengembalikan array `trade_sessions` tidak kosong yang seluruh entrinya `trading_disabled`. Konsumen wajib memfilter `trade_mode == "enabled"` (seperti `parse_trade_sessions`), bukan memeriksa panjang array.

---

## 5. Rekomendasi untuk P0A-05 (Adapter Saham, A-08)

1. **Jangan mulai backfill live saham** sampai `P0A-04-F1` diselesaikan owner/Exness (konfirmasi ketersediaan CFD saham pada akun demo yang dipakai, atau akun demo tipe lain). Adapter A-08 tetap dapat dibangun offline dengan fixture, tetapi tanpa bukti live Gate C tidak dapat PASS.
2. Wajib membawa label `survivorship_bias` di setiap dataset saham (butir 9).
3. Gunakan pacing per method pada limiter Exness (`P0A-04-F2`) sebelum menjalankan backfill apa pun.
4. Uji ulang `stock-cfd-probe` (biaya 346 request, ±3 menit, 0× 429) setelah akun/entitlement berubah; verdict butir 3–7 akan terisi otomatis.
5. Jangan mengandalkan array `trade_sessions` non-kosong sebagai bukti sesi (`P0A-04-F3`); gunakan jendela `enabled` dan bandingkan dengan sesi reguler US (DST Maret/November).

---

## 6. Investigasi `trading_disabled` (24 Des 2026, baca saja)

Atas keputusan owner K-17. Tidak ada akun dibuat, tidak ada order. Sumber: konektor Exness baca-saja, dokumentasi API, dan Exness Help Center.

**Kesimpulan: penyebab belum terbukti.** Akun aktif dan empat instrumen non-saham yang dicek (EURUSD, US500, XAUUSD, BTCUSD) bisa diperdagangkan, sedangkan saham mati. Jenis akun `Standard` bukan alasan yang didukung dokumen resmi. Pembacaan 24 Des dilakukan lewat konektor dan tidak disimpan sebagai file mentah di repo.

| Dugaan | Bukti | Hasil |
|---|---|---|
| Akun dinonaktifkan atau close-only | `account_status = active`, `trade_mode = enabled` di tingkat akun | **Disingkirkan** |
| Izin baca konektor kurang | Kondisi EURUSD, US500, XAUUSD, BTCUSD terbaca dengan izin yang sama dan semuanya `enabled` | **Disingkirkan** untuk kondisi instrumen |
| Bursa US sedang tutup | Seluruh sesi mingguan saham `trading_disabled`, termasuk sesi 14:40–20:44 UTC. Kalau hanya sedang tutup, sesi bukanya akan `enabled` seperti pada US500 | **Disingkirkan** |
| Jenis akun `Standard` tidak punya saham | [Help Center](https://get.exness.help/hc/en-us/articles/17854435814428-Stocks): saham tersedia di Standard, Pro, Raw Spread, dan Zero; yang tidak punya hanya Standard Cent | **Tidak didukung dokumen.** Saran lama untuk membuat akun Pro ditarik |
| Platform akun | Help Center: saham ada di Exness Terminal, MT5, dan MT4; 18 simbol hanya di MT5 (termasuk TSM). Akun berbasis platform Exness juga tercantum punya saham. API tidak menyebut platform akun ini | **Belum terjawab** |
| Entitas atau wilayah akun | Help Center hanya mengecualikan entitas Yordania (Exness Limited Jordan Ltd). API tidak menyebut entitas akun | **Belum terjawab** |
| Khusus server demo ini (`sg4.3.trial.std`) | Data saham tetap dirawat: swap AAPL berubah dari `-6.2/-4.7` (22 Des) ke `-6.3/-5.5` (24 Des), dan jadwal 24 Des ikut dipotong. Hanya mode dagangnya yang mati. Halaman Help Center tidak membahas demo | **Dugaan terkuat, belum terbukti** |
| Instrumen dimatikan sementara oleh Exness | [Help Center](https://get.exness.help/hc/en-us/articles/360013352479--Trade-is-disabled-error): instrumen bisa dimatikan dan diminta dicoba lagi nanti. Statusnya sama pada 22, 23, dan 24 Des, untuk 103 dari 103 saham pada pengukuran penuh | **Mungkin, belum terbukti** |

Candle dijawab `404`/`4000` untuk H1 (22 Des) dan D1 (TSM, 24 Des), padahal simbolnya ada di daftar instrumen. Dokumentasi API menyebut sebagian metode tidak tersedia saat `trade_mode = trading_disabled`, tanpa merinci metodenya. Jadi daftar instrumen bukan bukti datanya bisa diambil.

### Langkah owner (tanpa akun baru)

1. **Personal Area:** catat tiga hal dari akun demo ini: jenis akun, platform (Exness, MT5, atau MT4), dan nama entitas Exness di bagian bawah halaman atau di perjanjian klien.
2. **Exness Terminal**, akun demo yang sama, hari kerja 14:40–20:40 UTC (21:40–03:40 WIB): buka AAPL. Catat apakah harga bergerak dan tombol order aktif. Jangan kirim order.
3. **Support Exness**, kirim pesan ini:

> On my demo account (Standard, server group `sg4.3.trial.std`), all stock CFDs return `trade_mode: trading_disabled` from the Trading API, and `getCandleHistory` returns 404 / code 4000. Forex, metals, indices and crypto work. Is this caused by the demo server, the account platform, or my account's entity? Which account configuration gives API access to US stock CFD quotes and candle history?

### Cara membaca hasilnya

| Hasil | Arti | Lanjutan |
|---|---|---|
| Langkah 2 aktif, API tetap mati | Batasan di API, bukan di akun | Jawaban support menentukan |
| Langkah 2 juga mati | Batasan di server demo, platform, atau entitas | Bandingkan dengan langkah 1 dan jawaban support |
| Support menyebut konfigurasi yang benar | Penyebab terbukti | Owner memutuskan soal akun; ulangi `stock-cfd-probe`, lalu P0A-05 dilengkapi |

---

## 7. Pembaruan 25 Des 2026: Trading API tidak mendukung saham, MT5 pernah memberi datanya

**Trading API.** [Pusat bantuan Exness](https://get.exness.help/hc/en-us/articles/27866287512476-Exness-API) menyatakan Trading API saat ini belum mendukung saham. Halaman ini terlewat di investigasi 24 Des. Isinya cocok dengan hasil uji: 103 dari 103 saham mati dan candle dijawab `404`. Halaman itu memuat catatan sedang diperbarui, jadi dicek lagi sebelum adapter dibangun. Pertanyaan ke support di Bab 6 tidak lagi menahan langkah berikutnya.

**MT5.** Proyek lama owner (ForexEngine) menyimpan data H1 dari akun demo MT5 Exness yang diambil 13 Des 2026. Auditor menghitung ulang dari file aslinya. Data mentah tidak ikut di-commit.

| | AAPL | MSFT | NVDA |
|---|---:|---:|---:|
| Bar H1 | 10.993 | 10.990 | 10.994 |
| Rentang (UTC) | 2022-08-01 10:00 s.d. 2026-12-11 21:00 | sama | sama |
| Bar ganda, OHLC rusak, volume nol | 0 | 0 | 0 |
| Hari berisi data, dari 1.140 hari kerja | 1.097 | 1.097 | 1.097 |
| Spread tengah | 5,1 bps | 7,2 bps | 11,3 bps |

- Jam sesi biasa bergeser antara 10:00–19:00 dan 11:00–20:00 UTC (jam buka bar), mengikuti DST Amerika. Itu cocok dengan server berjam UTC.
- NVDA tidak melompat di split 10 banding 1 pada 10 Juni 2024, jadi harganya sudah disesuaikan. Split sebelum Agustus 2022 tidak bisa diuji karena datanya belum ada.
- Harga ask dibentuk dari bid ditambah spread per bar, bukan ask asli seperti di Trading API.
- Sebagian besar hari berisi 10 bar per hari dan mencakup jam sebelum bursa buka.

**Yang belum terbukti:** akun MT5 itu masih aktif, data yang sama bisa ditarik ulang tanpa berubah, MT5 berjalan stabil di Ubuntu lewat Wine, dan order saham. Keempatnya di luar bukti ini. PoC berikutnya: [`research/poc/mt5-history/`](../../poc/mt5-history/README.md) (K-29).
