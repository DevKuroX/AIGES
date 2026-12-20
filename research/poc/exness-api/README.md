# PoC-05 — Kapabilitas Nyata Exness Trader API (`research/poc/exness-api`)

| Atribut | Nilai |
|---|---|
| PoC / Task | `PoC-05` / `A-04` ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 4.2 & Bab 6), `OD-01`, `OD-05`, `FR-BOT-22` |
| Status | **Sebagian** — REST read-only (#1–#5, #7), WS handshake/subprotocol/ACK/reconnect, dan audit dokumentasi (#9–#10) **terukur/terbukti**; uji revisi jeda ≥1 jam (#6) dan WS ticks ≥30 menit di jam pasar aktif (#8) **belum terukur** (dijalankan Minggu saat pasar Forex tutup). |
| Tanggal pengukuran (UTC) | `2026-12-20T03:40Z` – `2026-12-20T03:47Z` |
| Lingkungan | Windows 10 Pro `10.0.19045` build `19045`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Akun uji | Akun **DEMO** (`is_demo = true`, `account_id = ***8261`, `account_type = Standard`, `stream_id = sg4.3.trial.std`, `currency = IDR`, `leverage = 2000`) |
| Mode operasi | **100% read-only (`GET` + WS subscribe)**; 0 order/posisi dibuka, diubah, atau ditutup. |

---

## 1. Metode & Daftar Dependency (Khusus PoC-05)

Crate ini berdiri sendiri di luar Cargo workspace produksi AIGES (`[workspace]` kosong di `Cargo.toml`). Kredensial dibaca dari **Windows Credential Manager** target `AIGES/exness-demo` lewat crate `keyring` (tidak ada file secret teks biasa, tidak ada nilai key/signature/token yang dicetak atau di-log). Client secara struktural hanya menyediakan method `GET` dan menolak keras (`RealAccountRejected`) apabila `is_demo != true`. Pacing request mengikuti `GET /limits` dengan headroom **75%** (`≤ 80%`) + jitter `10–40 ms` dan abort bila terjadi 3× `HTTP 429` berturut-turut (selama run ini: **0× HTTP 429**).

Data mentah disimpan ke `data/poc05/` (di-ignore `.gitignore`) dan **tidak di-commit**. Ringkasan statistik JSON tanpa data mentah disimpan di:
- [`results/rest_probe_summary.json`](results/rest_probe_summary.json)
- [`results/ws_probe_summary.json`](results/ws_probe_summary.json)

### Daftar Dependency & Alasan

| Crate | Versi | Alasan pemakaian di PoC-05 |
|---|---|---|
| `reqwest` | `0.12` (`json`, `rustls-tls`) | HTTP/HTTPS client read-only untuk endpoint REST Exness Trader API. |
| `tokio` | `1` (`rt-multi-thread`, `macros`, `time`, `sync`) | Runtime async untuk REST, WebSocket, dan pacing rate limit. |
| `tokio-tungstenite` | `0.26` (`rustls-tls-webpki-roots`) | Client WebSocket dengan header signing kustom `EXN-*` dan negosiasi `Sec-WebSocket-Protocol`. |
| `futures-util` | `0.3` | Helper stream/sink untuk frame WebSocket. |
| `ed25519-dalek` | `2` (`pkcs8`) | Penandatanganan Ed25519 (`EXN-SIGN`) untuk kunci format hex 128-char maupun PKCS#8 DER/PEM. |
| `sha2` | `0.10` | SHA-256 untuk `body_hash` signing dan hash kanonis per bar pada uji revisi. |
| `base64` | `0.22` | Encoding base64url tanpa padding (`EXN-DATA`, `EXN-SIGN`, `body_hash`) & decode Credential Manager. |
| `hex` | `0.4` | Decode kunci Ed25519 hex 128 karakter & encoding hex SHA-256. |
| `keyring` | `3` (`windows-native`) | Membaca kredensial demo dari Windows Credential Manager (`AIGES/exness-demo`). |
| `serde` & `serde_json` | `1` (`derive`) | Deserialisasi respons API & `dukascopy-validation.json`, serialisasi ringkasan JSON. |
| `chrono` | `0.4` (`serde`) | Parsing timestamp UTC dan klasifikasi gap weekday vs weekend/libur. |
| `rust_decimal` | `1` (`serde`) | Aritmetika desimal untuk harga bid/ask, spread, dan cek anomali (tanpa float untuk harga). |
| `clap` | `4.5` (`derive`) | Subcommand CLI (`rest-probe`, `revision-check`, `ws-probe`). |
| `thiserror` | `2` | Tipe error terstruktur yang disanitasi dari secret. |
| `rand` | `0.8` | Jitter acak pada pacing & backoff rate limit. |

---

## 2. Tabel Kapabilitas vs Kebutuhan `FR-BOT-22`

| Kebutuhan `FR-BOT-22` / PoC-05 | Status | Bukti |
|---|---|---|
| Discovery Access Point & signing Ed25519 6 header `EXN-*` | **terbukti** | `GET /v1/trading/access-point` → `https://ap-e3b37595.exness.com` (`HTTP 200`); format key: `exness_hex_128_seed_plus_pub` (verifikasi 32B seed → 32B pubkey cocok). Catatan penting: `sign_version` di JSON `EXN-DATA` **wajib integer `1`**, bukan string `"1"`. |
| Deteksi & isolasi akun Demo (`is_demo`) | **terbukti** | `GET /v1/configuration/accounts/{id}/account` mengembalikan `is_demo: true`, `account_type: "Standard"`, `stream_id: "sg4.3.trial.std"`, `currency: "IDR"`, `leverage: "2000"`. Unit test memverifikasi `is_demo: false` ditolak. |
| Kredensial di OS credential store (`keyring`) | **terbukti** | Dibaca dari Windows Credential Manager target `AIGES/exness-demo`; unit test `debug_redacts_all_secrets` lulus. |
| Dynamic rate limits (`GET /limits`) | **terbukti** | Global REST `15/1s`; `getCandleHistory`/`getTradingStateSnapshot`/`getLimits`/`getAvailableInstrumentList`/`getOrdersHistory`/`getDealsHistory` = `2/1s`; `getAccountDetails`/`getInstrumentCondition`/5 mutasi order = `4/1s`; `getOperationStatus` = `10/1s`; `max_candles_per_request = 1000`; orders/deals `history_age_days = 30`, `history_range_days = 30`. WS: `max_active_connections = 5`, `max_inbound_message_bytes = 8192`, `strikes = {threshold: 10, refill: 1, period_ms: 600000}`. |
| Daftar instrumen & metadata kondisi (`getInstrumentCondition`) | **terbukti** | `337` instrumen total; 7 major FX tersedia (`EURUSD`, `GBPUSD`, `USDJPY`, `AUDUSD`, `USDCAD`, `USDCHF`, `NZDUSD`) dengan `contract_size`, `point_digits`, `volume_min/max/step`, `margin_percent`, `swap_long/short`, `swap_multipliers`, dan `trade_sessions`. |
| Riwayat candle bid/ask terpisah (`price_type=both`) | **terbukti** | 100% bar `D1`, `H1`, `M15`, `M1` memiliki OHLC `bid` dan `ask` terpisah dalam UTC. Kedalaman: `D1`/`H1` sejak `2019-03-25` (~7,7 thn), `M15` sejak `2022-05-01` (~4,6 thn), `M1` sejak `2024-05-01` (~2,6 thn). |
| Histori tick bid/ask via REST API | **tidak ada** | OpenAPI `trading.public.yaml` hanya menyediakan endpoint `candles` (`S1` s.d. `MN`), tidak ada endpoint historical raw ticks. |
| Histori swap & histori perubahan spesifikasi instrumen | **tidak ada** | `getInstrumentCondition` hanya mengembalikan snapshot saat ini (terbukti berubah antar tanggal: mis. `EURUSD` swap long `-5.7` pada 20 Des 2026 vs `-6.0` pada catatan 13 Des 2026). |
| Kalender hari libur & kalender ekonomi resmi | **tidak ada** | `trade_sessions` hanya menyediakan jadwal rutin mingguan (`Sun 22:05`–`Fri 21:58:59`), tanpa daftar hari libur historis atau jadwal rilis makro. |
| Snapshot state akun (`GET /snapshot`) | **terbukti** | Mengembalikan kunci `["account_state", "orders", "positions"]` (`HTTP 200`). |
| WebSocket `/ws/ticks`: handshake, subprotocol, ACK, bid/ask, reconnect | **terbukti** | Negosiasi subprotocol wajib **`exness-ws-protocol`**; ACK diterima (`code` bertipe `int`); `send-last-ticks-on-subscribe: true` mengembalikan 3 tick cached (`EURUSD`, `GBPUSD`, `USDJPY`) dengan `bid` & `ask`; forced disconnect + reconnect berhasil dan kembali menerima 3 tick cached. |
| WebSocket `/ws/ticks`: distribusi interval ≥30 menit di jam pasar aktif | **tidak terukur** | Dijalankan Minggu `2026-12-20T03:46Z` saat pasar Forex tutup (`trade_mode: "trading_disabled"`). Perlu diulang saat pasar buka: `cargo run --offline -- ws-probe --duration-sec 1800`. |
| Stabilitas / revisi histori candle (jeda ≥1 jam) | **tidak terukur** | Snapshot Run 1 tersimpan di `data/poc05/revision_run1.json` pada `2026-12-20T03:45:53Z`; jeda ≥1 jam belum terlewati pada saat PR ini dibuat. Perlu dijalankan ≥1 jam setelahnya: `cargo run --offline -- revision-check`. |
| Order types, idempotency `202`, `operation_id`, `transaction_event` | **dari spec saja** | Berdasarkan `trading.public.yaml` (`v1.0.2`, diunduh `2026-12-20`): `InstrumentOrderType` = `{market, limit, stop, stoplimit}`, `FillingMode` = `{fok, ioc, boc}`, `NewPendingOrderRequest` = `{limit, stop, sltp}`; 5 mutasi (`openPosition`, `closePosition`, `placePendingOrder`, `modifyOrder`, `cancelPendingOrder`) mengembalikan `HTTP 202 Accepted` dengan `operation_id` + `client_request_id` (echo `EXN-IDEMPOTENCY-KEY`). **Belum diuji empiris** (dilarang di PoC-05 read-only). |

---

## 3. Hasil Pengukuran Detail

### 3.1 Snapshot Kondisi 7 Major FX (`2026-12-20T03:40:59Z`)

Seluruh 7 major ber-`category: "Majors"`, `calc_mode: "forex"`, `exec_mode: "market"`, `contract_size: "100000"`, `volume_min: "0.01"`, `volume_step: "0.01"`, `margin_percent: "1"`, `commission_settings: null` (akun Standard spread-only), dan `trade_mode: "trading_disabled"` (akhir pekan).

| Instrumen | `point_digits` | `volume_max` | `swap_long` | `swap_short` | Triple-Swap Day (`3×`) | Sesi Mingguan (`trade_sessions`) |
|---|---:|---:|---:|---:|---|---|
| `EURUSD` | `5` | `200` | `-5.7` | `0` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |
| `GBPUSD` | `5` | `200` | `-2.1` | `-0.5` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |
| `USDJPY` | `3` | `300` | `0` | `-14.3` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |
| `AUDUSD` | `5` | `200` | `0` | `-1.9` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |
| `USDCAD` | `5` | `200` | `0` | `-8.7` | **`THU`** *(settlement T+1!)* | `Sun 22:05:00` – `Fri 21:58:59` |
| `USDCHF` | `5` | `200` | `0` | `-11.6` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |
| `NZDUSD` | `5` | `200` | `-3.8` | `0` | `WED` | `Sun 22:05:00` – `Fri 21:58:59` |

*(Catatan penting: field `swap_mode` tidak dikembalikan oleh endpoint; pada akun Standard Exness, carry positif tampak di-cap pada `0`.)*

### 3.2 Kedalaman Histori & Kualitas Data (`price_type=both`)

- **Zona waktu:** 100% timestamp berformat UTC (`Z` / `+00:00`).
- **Batas candle harian (`D1`):** **100% (`2.417 / 2.417` bar di semua 7 major) membuka pada jam `00:00 UTC`**, bukan `17:00 America/New_York` (`21:00`/`22:00 UTC`).
- **Semantik volume:** 100% bar memiliki `volume > 0` (bilangan bulat non-negatif, mis. `M1` `1–1.213`, `H1` `14–113.334`, `D1` `238–127.978`) — ini adalah **tick volume broker**, bukan volume transaksi terpusat pasar OTC.

| Instrumen | TF | Rentang UTC | Bar diambil (Req) | Est. Req Penuh | Dup / NonMono / Ask<Bid / Zero / OHLC Inv | Gap Weekday (Max) | Gap Weekend/Libur | Jump >50bps | Spread Close med/p90/p99/max (pip) |
|---|---|---|---:|---:|---|---:|---:|---:|---:|
| `EURUSD` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `433` | `1.00 / 2.50 / 10.00 / 39.60` |
| `GBPUSD` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `542` | `1.20 / 3.50 / 11.80 / 22.90` |
| `USDJPY` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `523` | `1.10 / 6.90 / 12.00 / 35.00` |
| `AUDUSD` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `731` | `1.50 / 2.10 / 7.20 / 33.80` |
| `USDCAD` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `360` | `2.20 / 4.00 / 11.00 / 40.00` |
| `USDCHF` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `493` | `1.40 / 3.10 / 10.00 / 50.00` |
| `NZDUSD` | `D1` | `2019-03-25`–`2026-12-18` | `2.417` (`4`) | `4` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `405` | `785` | `2.00 / 4.90 / 11.40 / 50.00` |
| `EURUSD` | `H1` | `2019-03-25`–`2026-12-18` | `48.202` (`50`) | `50` | `0 / 0 / 0 / 0 / 0` | `2` (`10.800s`) | `409` | `155` | `1.00 / 1.20 / 8.20 / 45.00` |
| `GBPUSD` | `H1` | `2019-03-25`–`2026-12-18` | `48.202` (`50`) | `50` | `0 / 0 / 0 / 0 / 0` | `2` (`10.800s`) | `409` | `248` | `1.20 / 2.10 / 11.90 / 40.00` |
| `USDJPY` | `H1` | `2019-03-25`–`2026-12-18` | `48.202` (`50`) | `50` | `0 / 0 / 0 / 0 / 0` | `2` (`10.800s`) | `409` | `258` | `1.10 / 3.80 / 12.90 / 35.00` |
| `EURUSD` | `M15` | `2022-05-01`–`2026-12-18` *(sampel 30d)* | `1.993` (`3`) | `117` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `4` | `1` | `0.60 / 0.80 / 4.90 / 9.80` |
| `GBPUSD` | `M15` | `2022-05-01`–`2026-12-18` *(sampel 30d)* | `1.992` (`3`) | `117` | `0 / 0 / 0 / 0 / 0` | `1` (`1.800s`) | `4` | `1` | `0.80 / 1.00 / 8.60 / 21.30` |
| `USDJPY` | `M15` | `2022-05-01`–`2026-12-18` *(sampel 30d)* | `1.993` (`3`) | `117` | `0 / 0 / 0 / 0 / 0` | `0` (`0s`) | `4` | `0` | `1.00 / 1.00 / 14.60 / 26.30` |
| `EURUSD` | `M1` | `2024-05-01`–`2026-12-18` *(sampel 7d)* | `7.189` (`9`) | `991` | `0 / 0 / 0 / 0 / 0` | `5` (`120s`) | `0` | `0` | `0.60 / 0.60 / 5.20 / 11.00` |
| `GBPUSD` | `M1` | `2024-05-01`–`2026-12-18` *(sampel 7d)* | `7.162` (`9`) | `991` | `0 / 0 / 0 / 0 / 0` | `5` (`960s`) | `0` | `0` | `0.80 / 0.80 / 10.60 / 28.30` |
| `USDJPY` | `M1` | `2024-05-01`–`2026-12-18` *(sampel 7d)* | `7.174` (`9`) | `991` | `0 / 0 / 0 / 0 / 0` | `4` (`360s`) | `0` | `0` | `1.00 / 1.00 / 13.80 / 28.40` |

*(Dua gap weekday H1 yang sama persis di ketiga pair: `2024-12-08T23:00Z → 2024-12-09T02:00Z` [3 jam] dan `2022-02-08T23:00Z → 2022-02-09T01:00Z` [2 jam].)*

### 3.3 Pembanding Spread H1 Exness vs Sampel Dukascopy (`DUKASCOPY-VALIDATION.md`)

Pada keempat minggu sampel Dukascopy (`2020-covid-us-dst`, `2022-eu-dst-end`, `2024-normal`, `2026-latest-complete-week`), Exness memiliki **`120/120` bar H1** per minggu (100% overlap terhadap seluruh jam non-kosong Dukascopy). Selisih mid close pada jam contoh `12:00 UTC` sangat kecil (`0,05–0,20 pip`), sedangkan spread Exness Standard (spread-only, komisi 0) secara konsisten lebih lebar dari raw tick Dukascopy (ECN + komisi):

| Instrumen | Periode Dukascopy | Jam Duka / Exn / Overlap | Dukascopy Tick Spread med/p90/p99/max (pip) | Exness H1 Close Spread (Overlap) med/p90/p99/max (pip) | Jam Contoh (`12:00 UTC`): Duka vs Exn Spread & ΔMid |
|---|---|---:|---:|---:|---|
| `EURUSD` | `2020-covid-us-dst` | `116 / 120 / 116` | `0.50 / 0.90 / 5.00 / 34.40` | `1.00 / 2.50 / 8.00 / 8.00` | `0.30` vs `1.00` pip (Δmid `0.15` pip) |
| `EURUSD` | `2022-eu-dst-end` | `103 / 120 / 103` | `0.50 / 0.60 / 1.00 / 13.90` | `1.00 / 4.00 / 7.50 / 8.70` | `0.50` vs `0.80` pip (Δmid `0.15` pip) |
| `EURUSD` | `2024-normal` | `118 / 120 / 118` | `0.20 / 0.30 / 1.60 / 10.40` | `1.00 / 1.30 / 3.40 / 6.40` | `0.30` vs `1.00` pip (Δmid `0.15` pip) |
| `EURUSD` | `2026-latest-complete-week` | `111 / 120 / 111` | `0.30 / 0.40 / 1.40 / 11.20` | `0.60 / 0.60 / 2.70 / 3.40` | `0.30` vs `0.60` pip (Δmid `0.15` pip) |
| `GBPUSD` | `2020-covid-us-dst` | `119 / 120 / 119` | `1.40 / 2.20 / 12.40 / 40.00` | `1.50 / 3.50 / 5.90 / 5.90` | `0.80` vs `1.50` pip (Δmid `0.15` pip) |
| `GBPUSD` | `2022-eu-dst-end` | `115 / 120 / 115` | `1.40 / 1.90 / 3.50 / 25.00` | `1.20 / 4.00 / 8.10 / 15.20` | `1.50` vs `0.80` pip (Δmid `0.05` pip) |
| `GBPUSD` | `2024-normal` | `104 / 120 / 104` | `0.70 / 1.00 / 3.50 / 18.50` | `1.20 / 1.90 / 14.30 / 22.10` | `0.50` vs `1.20` pip (Δmid `0.05` pip) |
| `GBPUSD` | `2026-latest-complete-week` | `112 / 120 / 112` | `0.60 / 0.80 / 2.66 / 29.80` | `0.80 / 0.80 / 9.30 / 9.30` | `0.60` vs `0.80` pip (Δmid `0.10` pip) |
| `USDJPY` | `2020-covid-us-dst` | `16 / 120 / 16` | `0.60 / 1.30 / 5.00 / 26.50` | `1.10 / 4.30 / 6.90 / 6.90` | `0.30` vs `1.10` pip (Δmid `0.10` pip) |
| `USDJPY` | `2022-eu-dst-end` | `46 / 120 / 46` | `0.70 / 1.20 / 8.40 / 28.60` | `1.10 / 7.10 / 12.00 / 12.00` | `0.80` vs `1.10` pip (Δmid `0.05` pip) |
| `USDJPY` | `2024-normal` | `93 / 120 / 93` | `0.60 / 0.90 / 2.00 / 34.40` | `1.10 / 6.90 / 13.80 / 35.00` | `0.70` vs `1.10` pip (Δmid `0.20` pip) |
| `USDJPY` | `2026-latest-complete-week` | `64 / 120 / 64` | `0.40 / 0.60 / 0.90 / 13.70` | `1.00 / 1.80 / 6.50 / 16.00` | `0.10` vs `1.00` pip (Δmid `0.15` pip) |

*(Catatan: `max` spread Dukascopy tampak lebih tinggi pada beberapa minggu karena Dukascopy mencatat setiap tick intra-jam termasuk puncak rollover, sedangkan `Exness H1 Close Spread` adalah snapshot pada penutupan jam.)*

### 3.4 Demo vs Real (#9) & Ketentuan Pakai / ToS (#10)

- **Demo vs Real:** Seluruh pengukuran dilakukan pada akun **Demo** (`is_demo = true`, `stream_id = "sg4.3.trial.std"`). Di spesifikasi publik `https://www.exness-api.com/openapi/trading.public.yaml` (diakses `2026-12-20`), `is_demo` didefinisikan sebagai *"Whether the account belongs to a demo trading server."* (9 kata) dan `stream_id` sebagai *"Identifier of the price stream serving this account."* (8 kata), tanpa pernyataan bahwa feed harga atau candle server demo identik dengan server real. **Kesimpulan: kesamaan feed demo vs real = `tidak terbukti`.**
- **Ketentuan Pakai / ToS (diakses `2026-12-20`):**
  - `https://www.exness-api.com/trading/guides/runtime-semantics`: *"These request constraints do not guarantee historical data retention."* (8 kata) dan *"The endpoint returns configured limits, not remaining quota."* (8 kata).
  - `https://www.exness-api.com/terms` tidak memuat teks legal *API Terms of Use* (mengembalikan halaman portal dokumentasi), dan `https://www.exness.com/legal-documents/` mengembalikan `HTTP 403 Forbidden` terhadap request otomatis. Dokumen *API Terms of Use* dan *Client Agreement* spesifik entitas hukum berada di dalam Exness Personal Area (authenticated).
  - **Simpulan per aspek (butuh konfirmasi tertulis owner setelah membaca dokumen legal di Personal Area):**
    - **Penyimpanan data lokal:** `tidak jelas` (tidak ada klausul publik yang secara eksplisit mengizinkan arsip historis jangka panjang di luar operasional akun).
    - **Pemakaian di software sendiri (proprietary AIGES):** `tidak jelas` (perlu verifikasi klausul *API Terms of Use* & *Client Agreement* entitas akun owner).
    - **Otomasi akun sendiri:** `diizinkan secara fungsional` (tujuan Trader API), namun tunduk pada *API Terms of Use* & *General Business Terms* (klausul pembatasan trafik/abusive patterns).
    - **Redistribusi data ke pihak ketiga / pengguna lain AIGES:** **`dilarang / tidak diizinkan`** (AIGES tidak boleh membundel atau mendistribusikan ulang data mentah Exness).

---

## 4. Penilaian Empat Bukti Penutupan `OD-01`

| Bukti `OD-01` | Penilaian | Alasan Berbasis Fakta PoC-05 |
|---|---|---|
| **1. Histori bid/ask panjang dan konsisten** | **sebagian** | **Kuat untuk bar `H1`/`D1`:** 7,7 tahun (`2019-03-25`–`2026-12-18`), `48.202` bar H1 & `2.417` bar D1 per major, 0 duplikat, 0 `ask<bid`, 0 OHLC invalid, hanya 2 weekday gap di H1. **Kurang:** tidak ada histori raw tick, tidak teruji revisi ≥1 jam (#6), dan berasal dari akun demo (`sg4.3.trial.std`). |
| **2. Lisensi penelitian dan penyimpanan** | **tidak terbukti** | Teks *API Terms of Use* tidak terbuka publik (`exness.com/legal-documents/` HTTP 403); izin penyimpanan lokal jangka panjang & penggunaan riset dalam produk proprietary belum terkonfirmasi tertulis oleh owner. |
| **3. Metadata instrumen, perubahan spesifikasi, dan kalender** | **sebagian** | Snapshot `getInstrumentCondition` lengkap (termasuk `trade_sessions` mingguan & triple-swap day per pair, termasuk `USDCAD = THU`), **tetapi tidak ada riwayat perubahan spesifikasi maupun kalender hari libur / ekonomi resmi**. |
| **4. Model biaya historis (terobservasi vs estimasi)** | **sebagian** | Spread bid/ask terobservasi di bar & komisi `0` (Standard) tercatat, **tetapi histori swap tidak tersedia** (hanya snapshot hari ini yang terbukti berubah antar minggu, sehingga swap historis wajib diberi label *estimasi* + band stres di `OD-22`). |

---

## 5. Analisis Khusus: Apakah Bar H1/D1 Bid/Ask Exness Cukup untuk Baseline D1 (`EWMAC 16/64`) Tanpa Tick Historis?

**Jawaban singkat (Pendapat berbasis bukti):** **Cukup secara mekanis untuk tahap baseline riset D1 (`P0-B` / `P0-C`) JIKA lisensi disetujui owner dan keterbatasan resolusi dicatat eksplisit — tetapi tetap membawa 5 risiko nyata yang tidak boleh disembunyikan:**

1. **Batas harian `00:00 UTC` vs `17:00 NY`:** Karena 100% bar `D1` Exness membuka di `00:00 UTC` (bukan rollover FX `17:00 NY`), baseline `EWMAC 16/64` pada `D1` Exness tidak identik dengan bar harian New York close — atau harus diagregasi sendiri dari `H1` Exness (`48.202` bar) bila definisi bar harian di `B-11` memilih `17:00 NY`.
2. **Urutan intrabar SL vs sinyal/rollover tanpa tick:** Untuk `EWMAC 16/64` (tanpa TP tetap, protective SL berbasis ATR, exit signal reversal), bar `D1` sendiri menyembunyikan urutan pergerakan intrabar dan lonjakan spread rollover; memakai `H1` untuk memeriksa pemicu SL (dengan aturan konservatif `OD-15`) mengurangi — tetapi tidak menghilangkan — ketidakpastian intrabar di bawah 1 jam.
3. **Spread close bar vs spread eksekusi riil saat rollover/berita:** Bar `H1`/`D1` menyimpan `bid_close`/`ask_close` di ujung bar, bukan distribusi tick penuh selama bar berlangsung; pada jam rollover `21:00–22:00 UTC` atau berita besar, slippage & pelebaran spread bisa melampaui spread close bar (terlihat dari `max` spread Dukascopy `34–40 pip` vs Exness H1 close `8–15 pip` di minggu yang sama).
4. **Ketiadaan histori swap untuk strategi hold multi-hari:** Strategi trend-following `EWMAC 16/64` harian menahan posisi berhari-hari hingga berminggu-minggu, sehingga **biaya swap sangat material** — sementara Exness tidak menyediakan seri swap historis dan carry positif akun Standard di-cap `0`.
5. **Kesenjangan Demo vs Real (`stream_id`):** Data berasal dari server demo (`sg4.3.trial.std`); tanpa bukti kesamaan feed dengan server real, hasil SAKSI pada data ini hanya menguji mekanika & hipotesis, bukan jaminan eksekusi live.

---

## 6. Keterbatasan & Rekomendasi untuk Keputusan Owner

### Keterbatasan
- Uji stabilitas/revisi (#6) belum melewati jeda ≥1 jam; WS ticks (#8) baru membuktikan handshake, subprotocol, ACK, bid/ask cached, dan reconnect, belum mengukur interval tick ≥30 menit di jam pasar aktif (Minggu pasar tutup).
- Hanya 1 akun Demo Standard (`IDR`, spread-only) yang diukur; akun Raw Spread / Pro (dengan komisi) belum diuji.
- Seluruh kemampuan mutasi order (`openPosition`, `modifyOrder`, `closePosition`, `cancelPendingOrder`, idempotency `202`) baru dicatat dari OpenAPI spec, belum diuji empiris.

### Rekomendasi
1. **Lengkapi 2 pengukuran yang tertunda saat pasar Forex buka (Senin):** jalankan `cargo run --offline -- revision-check` (jeda ≥1 jam) dan `cargo run --offline -- ws-probe --duration-sec 1800` (≥30 menit di jam aktif), lalu mutakhirkan `PoC-05` ke `Selesai`.
2. **Konfirmasi tertulis owner atas *API Terms of Use* Exness** dari Personal Area (Legal Documents) untuk memutuskan legalitas penyimpanan lokal & riset internal AIGES.
3. **Jangan jadikan Exness satu-satunya penutup `OD-01` tanpa keputusan eksplisit atas 3 celah:** (a) putuskan di `OD-01`/`OD-18` apakah baseline D1 memakai bar `H1`/`D1` Exness + forward tick recorder (`A-11`) sambil melabeli ketiadaan tick historis; (b) lengkapi sumber kalender resmi (`OD-06`); (c) tetapkan model band ketidakpastian swap historis di `OD-22`.

---

## 7. Reproduksi

```bash
# Unit test lokal (offline, tanpa jaringan & tanpa kredensial)
cargo test --offline --manifest-path research/poc/exness-api/Cargo.toml
cargo clippy --offline --manifest-path research/poc/exness-api/Cargo.toml --all-targets -- -D warnings

# Pengukuran read-only terhadap akun Demo (memerlukan target AIGES/exness-demo di Windows Credential Manager)
cargo run --offline --manifest-path research/poc/exness-api/Cargo.toml -- rest-probe
cargo run --offline --manifest-path research/poc/exness-api/Cargo.toml -- revision-check
cargo run --offline --manifest-path research/poc/exness-api/Cargo.toml -- ws-probe --duration-sec 1800
```
