# Pra-registrasi EWMAC 16/64 harian v1 (`B-11` / `P0B-05`)

| Field | Nilai |
|---|---|
| ID Pra-registrasi | `ewmac-16-64-v1-p0b05` |
| Sumber mesin (terkunci) | [`ewmac-16-64-v1.toml`](ewmac-16-64-v1.toml) |
| SHA-256 (LF, byte-eksak) | `4e6a5d4b41142058247a03335082a4832cc69f473b4e8dad8951a0cabf45ffeb` |
| Strategi / versi | `ewmac-16-64` / `v1` ([spesifikasi](../strategies/ewmac-16-64-v1.md), SHA-256 `ff63c46db41ec07c5e0b46c7148e264b4b1f70aa4a7145c8f0abc9470251c745`) |
| Status | **Forward-only terkunci; `historical_evaluation` tetap TERTUTUP** |

## 1. Tujuan dan batas pemakaian data asli
- **`forward`:** menghasilkan keputusan mulai **`2027-01-04T00:00:00Z`** (`forward_start`). Histori sebelumnya hanya dipakai untuk pemanasan indikator dan replay arah: setiap keputusan sebelum `forward_start` berlabel `pre_activation_replay`, tidak dinilai risikonya per akun, tidak punya Signal Card, dan tidak dihitung sebagai hasil.
- **`historical_evaluation` (backtest):** **TERTUTUP** (`historical_evaluation_locked`). Ambang `OD-08` belum ditetapkan dan simulator SAKSI forex belum tersedia.
- **In-sample (`2019-03-25`..`2021-12-31`)** dan **holdout (`2022-01-01`..`2026-12-18`)** keduanya **belum dibuka**. Holdout yang pernah dilihat dinyatakan hangus di trial registry (`PRD` Bab 12.4).

## 2. Isi yang dikunci
- **Hipotesis:** arah tren harian forex major bertahan cukup lama sehingga posisi searah `EMA(16) - EMA(64)` menghasilkan rata-rata return positif sesudah seluruh biaya. `INCONCLUSIVE` adalah hasil yang sah.
- **Universe (`L-01`):** `EURUSD`, `GBPUSD`, `USDJPY`, `AUDUSD`, `USDCAD`, `USDCHF`, `NZDUSD` (Exness `EXNESS_OTC`, H1 bid/ask; asal data `reconstructed_historical` atau `forward_recorded`, tanpa campuran sintetis).
- **Bar & kalender:** `00:00` UTC, `merge_sunday_into_monday`, `derived_daily_h1_v2`, mid H1 `FRESH`, quote `FRESH`/`GAP`, PIT `K-27`. Kalender dikunci ke `config/venue_calendar.exness_v0_4.toml` (`exness_calendar_v0.4`, `2025-10-01..=2028-01-31`, SHA-256 kanonis `f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf`, PR `#137` / `301bdec`). Tanggal `[[unverified_date]]` pada rentang timeout ditampilkan sebagai bukti `venue_calendar_unverified` di `opposing_evidence` pada jalur forward data asli.
- **Config berversi (SHA-256 kanonis):**
  - `forecast_combination.ewmac_v1.toml` (`forecast-combination-ewmac-v1.0`): `d7ea2249af216c7dd644af23b4142d366bd2d349306d8f6c1bf44c1c8ba81cff`
  - `cost_model.fx_exploratory_v0_1.toml` (`fx-cost-synthetic-v0.1`): `7152cdcb6092e134ef5c7a66d93ea3f99cdcbe5f9d1141705029216ec650780c`
  - `master_rules.tier1_exploratory_v0_2.toml` (`master-rules-tier1-exploratory-v0.2`): `932a26cfd364cf5e51e59e3fa5930f5ec743facf0ecf7ed4407ad6c4826dfb37`
  - `gap_profile.exness_fx_h1_v0_2.toml` (`gap-profile-exness-fx-h1-v0.2`, `calibrated_exploratory_od22`, `data_cutoff = 2026-12-18T22:00:00.000000Z` < `forward_start`): `67d034a921bf0898719f01fc4886fbc8b346aa6d89d1a2ca06e21b633a3b74b8`
- **Kebijakan swap (`K-48 S5`):** histori swap tidak tersedia dan satuannya `UNVERIFIED_NOT_PROVEN` (riset 29 Des 2026: dokumentasi Exness menyebut pip tanpa uji silang angka; tidak boleh mengasumsikan pip atau point). Trial utama `swap_mode = full` → biaya tidak diketahui → `REJECT`. Trial `swap_mode = zero` → terpisah dan wajib berlabel `exploratory_zero_swap_not_real_cost_evidence`.
- **Benchmark nol (`SP-03`):** random entry yang dicocokkan waktu/arah/eksposur/risiko/biaya, serta posisi pasif carry atau *no-trade* (buy-and-hold tidak berlaku untuk forex).
- **Metode statistik & trial:** block bootstrap pada deret return dengan uji sensitivitas panjang blok, koreksi multiple testing (mis. Deflated Sharpe) atas seluruh trial data asli unik termasuk yang gagal; trial sintetis tidak dihitung.

## 3. Ambang `OD-08`
Seluruh ambang (`SP-01`, `SP-02`, `SP-04`, `SP-05`, `SP-06`): **`BELUM DITETAPKAN`**.
