# Batch P0A-03 — A-07 adapter crypto: Binance (riset/histori) + CFD crypto Exness (venue)

| Field | Nilai |
|---|---|
| ID | P0A-03 |
| Status | Selesai |
| Task | A-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | A |
| Touches | crates/data/src/providers/binance/, crates/data/src/providers/mod.rs, crates/data/src/lib.rs, apps/worker/src/binance_job.rs, apps/worker/src/main.rs, apps/worker/src/runner.rs, apps/worker/src/recorder_runner.rs, crates/data/src/recorder.rs, crates/data/src/providers/exness/, crates/data/Cargo.toml, Cargo.lock, docs/reports/P0A-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-04 |
| Branch | feat/p0a-03-a07-crypto-adapter |
| Laporan | docs/reports/P0A-03.md |

Prioritas: P0-A (kelas crypto, pendamping akhir pekan) · Kesulitan: Sedang · Model kelas A (risiko High; kelas A karena menambah provider baru ke kontrak universal)

Aturan kerja umum: [`README.md`](README.md) Bab 5.

**Koreksi auditor 22 Des 2026 (dicek ke kode):** versi awal batch ini menyebut CFD crypto Exness bisa di-backfill "tanpa mengubah kode Exness". Itu **salah**. `exness_forex_registration` menerima 6 huruf apa pun, sehingga `BTCUSD`/`ETHUSD` lolos tetapi tercatat sebagai `MarketClass::Forex` (bug `AUD-2212-1`), dan `exness_capability_declaration` hanya menyatakan Forex. Adapter wajib diperbaiki dulu (§4.4).

**Paralel dengan P0A-04:** path tidak bertumpuk, tetapi akun Exness sama. Jangan menjalankan backfill Exness bersamaan dengan probe REST P0A-04.

**Pengecualian (audit fase P0):** batch ini `Selesai` karena sudah di-merge dan diaudit, padahal Gate E (digest regresi forex) FAIL. Penyebabnya, `P0A-03-F1`, sudah diperbaiki di PR #78. Digest baseline baru menunggu ingest ulang di PC, jadi task A-07 tetap `Sebagian`.

## 1. MVP

- **Masalah:** keputusan owner 21 Des 2026 (ROADMAP 3.5, K-8 dan K-9):
  - **venue eksekusi crypto = CFD crypto Exness** (bukan lagi `test_only_mechanics`);
  - **Binance Spot = sumber histori panjang dan riset**;
  - ToS Binance diterima sementara untuk riset pribadi tanpa redistribusi, dan wajib dicek ulang sebelum distribusi P2.

  Belum ada adapter Binance di kontrak universal, dan data CFD crypto Exness belum di-backfill sebagai venue resmi.
- **Tujuan terukur:**
  - Binance: backfill H1 `BTCUSDT` dan `ETHUSDT` sejak 2017 ke kontrak universal (digest stabil, revisi terdeteksi);
  - Exness: backfill H1 `BTCUSD` dan `ETHUSD` CFD dengan adapter A-06;
  - laporan perbandingan harga Binance vs CFD Exness pada rentang yang sama.
- **Deliverable:**
  - `crates/data/src/providers/binance/` (REST klines + arsip `data.binance.vision` berverifikasi `.CHECKSUM`, limiter berbasis weight dengan headroom ≤ 0,75);
  - job backfill + CLI di worker;
  - laporan `docs/reports/P0A-03.md`.
- **Dependensi:** A-02 (Selesai, K-9), T0-12, A-06.
- **Yang tidak boleh berubah:** kontrak universal yang dipakai forex (regresi A-06 identik), migrasi.
- **Di luar scope:**
  - rekaman tick crypto (P0A-08);
  - kalender crypto/maintenance (P0A-06);
  - Market Profile crypto final (A-09);
  - endpoint privat/API key Binance dan order apa pun.

## 2. Wajib dibaca

- ROADMAP Bab 3.5 (K-8, K-9), A-07; PRD `FR-EVIDENCE-01`, `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-11`
- ARCHITECTURE Bab 7–8, ADR-030 (Tokio hanya di lapisan I/O), TO-06 (lokasi klien provider; interim `crates/data/src/providers/<provider>/`)
- `research/poc/binance-api/README.md` + `docs/reports/P0A-02.md` (fakta endpoint, limit, arsip, mikrodetik sejak 2025 = P0A-02-F3)
- Kode: `crates/data/src/providers/exness/` (pola client/limiter/job), `apps/worker/src/runner.rs` (backfill A-06)

## 3. Keputusan owner yang berlaku

1. **K-8:** CFD crypto Exness adalah venue resmi. Binance adalah data riset/histori. Keduanya berlabel provider dan venue berbeda di kontrak universal. Data Binance **tidak boleh** diberi label venue Exness, dan sebaliknya.
2. **K-9:** tanpa API key Binance. Label pemakaian: `personal_research_no_redistribution` di metadata dataset Binance.
3. Timestamp arsip spot sejak 2025-01-01 dalam mikrodetik (P0A-02-F3) harus dinormalisasi dengan test. Unit tidak boleh ditebak dari besar angka; ikuti tanggal perubahan resmi atau deteksi berdasar dokumen.
4. Arsip `.zip` diverifikasi `.CHECKSUM` sebelum dipakai. Checksum gagal → file ditolak, bukan dipakai.
5. Dependency baru (mis. pembaca zip) didaftar beserta alasannya. Kalau bisa, pakai yang sudah ada di workspace.

## 4. Pekerjaan

1. **Klien Binance** (`providers/binance/`): klines REST + arsip bulanan/harian. Limiter berbasis weight dibaca dari `exchangeInfo` (headroom ≤ 0,75). Retry body/transport seperti F-45.
2. **Normalisasi ke kontrak universal:** OHLC, volume, `open_time` UTC, sumber (REST/arsip + checksum), dan `available_at`. Bar tidak lengkap (bar yang masih berjalan) tidak disimpan.
3. **Job backfill + CLI:** `backfill-binance --symbols BTCUSDT,ETHUSDT --interval 1h --from 2017-08-17`, resumable dari checkpoint, idempoten. Digest per simbol seperti `intraday-summary` A-06.
4. **CFD crypto Exness:**
   - registrasi instrumen berdasarkan **kategori provider**, bukan panjang simbol: forex, crypto, dan (disiapkan untuk P0A-05) saham masing-masing dengan `MarketClass` yang benar; kategori tidak dikenal → ditolak. `exness_forex_registration` menolak simbol non-forex;
   - `exness_capability_declaration` menyatakan kelas yang benar-benar didukung;
   - label recorder `CryptoCfdTestOnly` / `test_only_mechanics` di `crates/data/src/recorder.rs` dan `recorder_runner.rs` diganti menjadi label venue resmi (K-8). Segmen lama yang berlabel `test_only_mechanics` **tidak** diubah labelnya;
   - lalu backfill H1 `BTCUSD` dan `ETHUSD`. Catat kedalaman histori, bid/ask, spread median, dan jam sesi (`trade_sessions`).
5. **Perbandingan venue:** pada rentang yang sama, bandingkan close H1 Binance vs mid CFD Exness: selisih median dan p99 dalam bps, serta bar yang hilang di salah satu sisi. Hanya angka ringkasan.
6. **Bukti live:** backfill penuh dua kali di data dir berbeda → digest identik; jalankan ulang (resume) → tidak ada duplikasi; 0× HTTP 429/418.

## 5. Test dan uji mutasi

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Urutan kolom kline tertukar (open/close) | Test parser dengan fixture struktur resmi |
| M2 | Timestamp mikrodetik dianggap milidetik | Test normalisasi 2024 vs 2025 |
| M3 | Checksum arsip gagal tapi file tetap dipakai | Test checksum |
| M4 | Bar yang masih berjalan ikut disimpan | Test bar tidak lengkap |
| M5 | Limiter mengabaikan weight | Test limiter |
| M6 | Data Binance diberi label venue Exness | Test label provider/venue |
| M7 | `BTCUSD` Exness didaftarkan sebagai Forex | Test registrasi per kategori (menutup `AUD-2212-1`) |
| M8 | Kategori tidak dikenal diterima | Test fail-closed |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-EVIDENCE-01 / FR-DATA-01/02/11 untuk crypto dipetakan ke test dan bukti | PASS |
| B — Design | TO-06 interim, ADR-030, kontrak universal tidak berubah untuk forex | PASS |
| C — PoC | Bukti live §4.4–4.6 | PASS (catatan `P0A-03-F2`) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, M1–M8 tertangkap | PASS (310 → 327 atribut test; 326 passed / 0 failed / 1 ignored; M1–M8 `RC=101`) |
| E — System | Regresi A-06 (digest EURUSD identik), BEI, sintetis, recorder | FAIL — digest EURUSD `c696b8a6…` → `8a832aeb…`, regresi `main` `41580ec` (`P0A-03-F1`), terbukti juga pada `main` `a1b498e`; BEI/sintetis/recorder lulus |
| F — Evidence | Tanpa data mentah di repo; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate PASS dan M1–M8 tertangkap.
- A-07 di STATUS dan ROADMAP menjadi `Selesai`.
- Perbandingan Binance vs CFD Exness ada di laporan sebagai masukan SAKSI (biaya dan fill memakai venue Exness).
