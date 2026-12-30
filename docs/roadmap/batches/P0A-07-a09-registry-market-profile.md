# Batch P0A-07 — A-09 Registry dan Market Profile berversi tiga kelas

| Field | Nilai |
|---|---|
| ID | P0A-07 |
| Status | Selesai |
| Task | A-09 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/domain/src/profile.rs, crates/domain/src/config.rs, crates/domain/src/lib.rs, crates/data/src/providers/exness/adapter.rs, crates/data/src/providers/binance/adapter.rs, crates/storage/migrations/0021_versioned_registry_profiles.sql, crates/storage/src/lib.rs, crates/storage/src/migrations.rs, crates/storage/src/registry.rs, config/market_profile.exness_fx_v0_1.toml, config/market_profile.exness_crypto_v0_1.toml, config/market_profile.binance_spot_v0_1.toml, config/provider_health.thresholds_v0_1.toml, apps/worker/tests/p0a07_registry_market_profile.rs, docs/reports/P0A-07.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya (`0021_versioned_registry_profiles.sql`, sesudah `0020` milik PR #154; sementara 0020 didaftarkan kosong sampai #154 masuk) |
| Paralel dengan | — |
| Branch | feat/p0a-07-a09-registry-market-profile |
| Laporan | docs/reports/P0A-07.md |

> **Status Review (30 Des 2026).** Keputusan lead: `D1`–`D5` = Opsi A, ditetapkan 30 Des 2026; batas di Bab 3 ikut mengikat. Implementasi forex dan crypto selesai dan diuji; bagian saham global menunggu A-08 (`K-16`). Data spesifikasi provider diambil lead 30 Des 2026 dan dipakai sebagai pengganti rekaman lama (deviasi disetujui lead). Setelah rebase ke `origin/main` yang memuat PR #154 (`0020_account_safety.sql`), placeholder `0020` dihapus dan migrasi registry/profile tetap `0021_versioned_registry_profiles.sql`.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Rekonsiliasi 24 Des 2026:** temuan yang semula ditaruh di sini punya batch sendiri: `AUD-P0-DATA-12` → P0A-11, `AUD-P0-DATA-10` → P0A-17 (bagian mata uang dari provider & guard ISO 4217 forex sudah masuk di `P0A-17`; daftar instrumen terdaftar & profil kontrak berversi ditangani di sini), `AUD-P0-STORAGE-15` → P0A-18, `AUD-P0-STORAGE-23` → P0B-12, `AUD-P0-STORAGE-21` dan `-26` → P0A-16. Batch ini juga memuat desain skor kesehatan provider (`FR-DATA-12`, bagian P0-A).

---

## 1. MVP dan kriteria terima

### 1.1 Masalah dan tujuan MVP

Registry instrumen dan `MarketProfile` di kode saat ini baru melayani saham IDX (`idx-profile-v0.1`, mata uang tunggal `IDR`, timezone terkunci `Asia/Jakarta`, satu `lot_size = 100`, tanpa pemisahan `contract_size` vs `lot_min`/`lot_step`/`lot_max`, tanpa fungsi baca profil berdasarkan tanggal keputusan dari SQLite, dan tanpa penanda kejujuran point-in-time untuk spesifikasi kontrak yang baru direkam Desember 2026).

**Tujuan MVP batch ini:**
1. Menyediakan registry instrumen dan `MarketProfile` berversi di atas satu kontrak inti bersama (`FR-RESEARCH-01`, `FR-EVIDENCE-02`, ARCHITECTURE Bab 7.1 & 7.4, ADR-032) yang mencakup spesifikasi per listing, masa berlaku, `observed_at` dan `recorded_at` jujur, serta pencarian deterministik menurut `decision_time` yang **fail-closed** bila profil tidak tersedia.
2. Menyelesaikan cakupan nyata **forex** (Exness CFD) dan **crypto** (Exness Crypto CFD + Binance Spot) sambil menjaga kompatibilitas penuh jalur **equity IDX** yang sudah ada. Sesuai **`K-16`** (`docs/roadmap/ROADMAP.md:114`), cakupan **saham global terpisah dan menunggu `A-08`**; status task `A-09` secara utuh baru `Selesai` setelah bagian saham global tervalidasi (lihat Keputusan `D2` di Bab 3).
3. Menetapkan kontrak desain skor kesehatan provider (`FR-DATA-12` porsi P0-A: definisi tipe, metrik gap/staleness/drift, dan konfigurasi ambang berversi `HEALTHY`/`DEGRADED`/`CRITICAL` per provider; implementasi runtime penuh tetap di P1.3).

### 1.2 Acuan kriteria resmi (tidak diubah)

Acceptance resmi tetap mengacu pada:
- `docs/PRD.md:583` (`FR-RESEARCH-01`), `docs/PRD.md:540` (`FR-EVIDENCE-02`), `docs/PRD.md:570` (`FR-DATA-12`, porsi desain P0-A), `docs/PRD.md:915-916` (`TP-01`, `TP-02`);
- `docs/roadmap/ROADMAP.md:187` (`A-09`) dan `docs/roadmap/milestones/P0-A_DATA_FOUNDATION.md` Bab 3, 7, 8 (#4), 10–12.

### 1.3 Kriteria terima batch (turunan resmi + `[USULAN]`)

1. **Kontrak inti tiga kelas tanpa konstanta kode (`FR-RESEARCH-01`, `FR-EVIDENCE-02`, ADR-032):** Loader konfigurasi dan tipe domain menerima spesifikasi berversi ber-hash untuk `Forex`, `Crypto`, dan `Equity` (termasuk kompatibilitas penuh `config/market_profile.idx_equity_v0_1.toml` tanpa mengubah hasil/digest regresi BEI). Listing berbeda dengan underlying sama (mis. `BTC/USD` CFD Exness vs `BTC/USDT` Spot Binance) memiliki `ListingId` dan `MarketProfile` terpisah dan tidak pernah digabung.
2. **`[USULAN]` Spesifikasi kontrak lengkap & presisi desimal (ARCHITECTURE Bab 7.4, ADR-031):** Setiap `MarketProfile` listing menyimpan secara eksplisit `contract_size`, `lot_min`, `lot_step`, `lot_max` (opsional bila venue tidak membatasi), `min_notional` (opsional, wajib untuk Binance Spot), `tick_tiers` kontigu mulai `0` (atau `point_digits` yang menurunkan satu tier eksak `10^-point_digits`), `base_currency`, `quote_currency`, `price_currency`, `settlement_currency`, aturan sesi/rujukan `venue_id` kalender, serta sumber dan hash spesifikasi. Seluruh angka memakai `Decimal`; harga/ukuran di luar grid atau `lot_min` yang bukan kelipatan `lot_step` ditolak.
3. **Pencarian menurut `decision_time` dan fail-closed (`FR-RESEARCH-01`, `NFR-04`):** Fungsi pencarian profil untuk `(listing_id, decision_time)` mengembalikan tepat versi profil yang masa berlakunya mencakup `decision_time` tanpa memakai universe/perubahan kontrak masa depan. **`[USULAN]`** Bila listing belum terdaftar, tidak aktif pada tanggal itu, atau tidak memiliki profil yang mencakup `decision_time`, fungsi mengembalikan error bertipe yang menyebut `listing_id` dan `decision_time` — tidak pernah memakai nilai default (`100` lembar, `100_000` unit) atau profil tanggal lain.
4. **`[USULAN]` Kejujuran point-in-time untuk histori pra-rekaman (2019–Nov 2026 vs kondisi Desember 2026):** `observed_at` dan `recorded_at` pada profil hasil tangkapan Desember 2026 tidak pernah dimundurkan ke 2019. Evaluasi dengan `decision_time < recorded_at`:
   - ditolak secara fail-closed pada mode PIT ketat (`allow_retrospective = false`); dan
   - pada mode riset historis (`allow_retrospective = true`, menunggu keputusan owner `D1`), selalu menghasilkan penanda retrospektif yang dihitung dari perbandingan timestamp (`recorded_at > decision_time`), bukan diisi pemanggil, sehingga tidak pernah bisa diklaim sebagai point-in-time.
5. **`[USULAN]` Pemisahan spesifikasi dari nilai teramati (ARCHITECTURE Bab 7.4):** Tabel/penyimpanan profil berversi hanya menyimpan spesifikasi kontrak dan provenance; nilai teramati (likuiditas, volatilitas, spread rata-rata) tetap di seri turunan (`derived_market_metrics`) dengan jendela data, `recorded_at`, dan versi formula.
6. **`[USULAN]` Imutabilitas penyimpanan SQLite (`P0A-18` invariant):** Tabel baru pada migrasi `0015` bersifat append-only dengan trigger `BEFORE UPDATE`, `BEFORE DELETE`, dan `BEFORE INSERT` (`no_replace` yang memeriksa seluruh kunci `UNIQUE` dan `rowid`), menolak `INSERT OR REPLACE` bahkan dari koneksi tanpa `PRAGMA recursive_triggers`, serta idempoten saat registrasi/impor ulang spesifikasi yang identik.
7. **`[USULAN]` Desain skor kesehatan provider (`FR-DATA-12` P0-A):** Kontrak domain dan loader TOML berversi untuk ambang `ProviderHealthThresholds` (`gap_rate_1h/6h/24h`, `staleness_rate`, `drift_mean_ms`, `drift_p95_ms` dari `received_at - source_published_at` → `HEALTHY | DEGRADED | CRITICAL`) tersedia dan teruji deterministik pada input sintetis, tanpa menggantikan `DataQuality` per record (`FR-DATA-06`).

---

## 2. Kondisi kode sekarang & jawaban tiga pertanyaan wajib

### 2.1 Kondisi kode pada `563cacf`

#### A. Yang sudah ada
- **Identitas berlapis domain:** `MarketClass` (`Forex`, `Equity`, `Crypto`, `Metal`, `Index`, `Other`) di `crates/domain/src/identity.rs:21-54`; ID bertipe `VenueId`, `ProviderId`, `CanonicalInstrumentId`, `ListingId` di `crates/domain/src/identity.rs:105-124`; struct `Venue`, `Provider`, `CanonicalInstrument`, `Listing` (`valid_from: Option<NaiveDate>`, `valid_to: Option<NaiveDate>`, `is_valid_on`), dan `InstrumentRegistration` di `crates/domain/src/identity.rs:263-358`.
- **Registrasi identitas dari metadata provider (`P0A-17`):**
  - Exness: `exness_registration_from_condition` di `crates/data/src/providers/exness/adapter.rs:545-645` membangun `CanonicalInstrument` dan `Listing` (`ContractType::Cfd`) dari `category`, `base_currency`, dan `quote_currency` pada `getInstrumentCondition` dengan validasi ISO 4217 aktif untuk `Forex` (`:435-465`).
  - Binance Spot: `extract_binance_symbol_info` dan `binance_spot_registration` di `crates/data/src/providers/binance/adapter.rs:88-183` membangun `CanonicalInstrument` dan `Listing` (`ContractType::Spot`) dari `baseAsset` dan `quoteAsset` pada `GET /api/v3/exchangeInfo`.
- **Tipe `MarketProfile` & seri turunan IDX:** `TickSizeTier` (`crates/domain/src/profile.rs:10-14`), `MarketProfileSpec` (`:24-37`), `MarketProfile` (`:44-110`), `DerivedMetric` & `DerivedMarketMetrics` (`:160-233`), serta satu file konfigurasi `config/market_profile.idx_equity_v0_1.toml:1-41`.
- **Loader konfigurasi TOML:** `RawMarketProfileSpec`, `load_market_profile_spec_from_str`, dan `load_market_profile_spec` di `crates/domain/src/config.rs:545-712`.
- **Skema & persistensi SQLite saat ini (versi skema terakhir `0014`):**
  - Tabel `venues`, `providers`, `canonical_instruments`, `listings` di `crates/storage/migrations/0001_universal_schema.sql:55-103`.
  - Tabel `market_profiles` (`0001_universal_schema.sql:251-266`) dan `derived_market_metrics` (`0001_universal_schema.sql:271-284`).
  - Upsert `canonical_instruments` + `listings`: jalur BEI di `crates/storage/src/lib.rs:667-710` dan jalur intraday di `crates/storage/src/intraday.rs:258-310`; pembacaan kembali identitas listing untuk `rebuild-from-raw` di `crates/storage/src/intraday.rs:904-975`.
  - Penulisan `market_profiles` dan `derived_market_metrics` di `persist_research_evaluation` (`crates/storage/src/lib.rs:2337-2405`).
- **Pemakaian `MarketProfile` saat ini:**
  - Pembentukan on-the-fly dari bar harian IDX: `derive_market_profile` di `crates/research/src/lib.rs:137-245`, dipanggil oleh `run_research_baseline` (`apps/worker/src/runner.rs:797-836`) dan `run_saksi_shadow` (`apps/worker/src/runner.rs:1074-1083,1188-1198`).
  - Pemeriksaan kelas pasar saat admisi job riset: `resolve_research_market_class` di `apps/worker/src/runner.rs:2242-2267` (default CLI `--market-profile-config` masih `config/market_profile.idx_equity_v0_1.toml` di `apps/worker/src/main.rs:178-179,215-216`).
  - Konsumen hilir: `evaluate_risk` & `evaluate_event_gate` (`crates/risk-event/src/lib.rs:92,434,525`) dan `run_saksi_simulation*` (`crates/saksi-stats/src/lib.rs:32,208,238`). *(Rincian setiap pembacaan field internal `profile.*` di seluruh baris `crates/risk-event/src/lib.rs` dan `crates/saksi-stats/src/lib.rs` di luar tanda tangan di atas: **`BELUM DICEK`** penuh pada sesi penyusunan draf ini; wajib diaudit baris-per-baris bila batch hilir mengubah `evaluate_risk`/SAKSI.)*

#### B. Yang kurang / belum memenuhi kontrak tiga kelas
1. **Loader menolak semua kelas selain `equity` dan timezone selain `Asia/Jakarta`:** `crates/domain/src/config.rs:573-611` mengunci `version == "idx-profile-v0.1"`, `status == "exploratory_p0_idx_equity_spec"`, `market_class == "equity"`, dan `session_timezone == "Asia/Jakarta"`.
2. **Field kontrak `MarketProfile` tidak cukup untuk forex dan crypto:**
   - `MarketProfile` (`crates/domain/src/profile.rs:45-63`) hanya punya satu `lot_size: Decimal` dan satu `currency: String`. Tidak ada `contract_size`, `lot_min`, `lot_step`, `lot_max`, `min_notional`, `base_currency`, `quote_currency`, `price_currency`, `settlement_currency`, maupun `point_digits`. Akibatnya `contract_size = "100000"` untuk FX saat ini ditaruh di `CostModel` (`config/cost_model.fx_exploratory_v0_1.toml:12`), bukan di `MarketProfile` sebagaimana ditetapkan ARCHITECTURE Bab 7.4.
   - Satu file `MarketProfileSpec` level kelas dengan satu field `currency` tidak dapat menampung multi-pair dalam satu kelas/venue (`EURUSD` quote `USD`, `USDJPY` quote `JPY`, `EURGBP` quote `GBP`; `BTCUSDT` quote `USDT`, `BTCEUR` quote `EUR`).
3. **Metadata kondisi kontrak dari provider belum diekstrak ke profil:**
   - Exness `ExnessBarConditions` (`crates/data/src/providers/exness/adapter.rs:373-408`) baru membaca `point_digits`, sedangkan `getInstrumentCondition` menyediakan `contract_size`, `volume_min`, `volume_max`, `volume_step`, `margin_percent`, `swap_long`, `swap_short`, `swap_multipliers` (terverifikasi pada bukti probe di `research/poc/exness-api/README.md:52,69` dan `docs/reports/P0A-04.md:57`).
   - Binance `extract_binance_symbol_info` (`crates/data/src/providers/binance/adapter.rs:88-124`) baru menyalin `symbol`, `status`, `baseAsset`, `quoteAsset` dan membuang `filters[]` (`PRICE_FILTER.tickSize`, `LOT_SIZE.minQty/maxQty/stepSize`, `NOTIONAL`/`MIN_NOTIONAL` yang terbukti ada di `docs/reports/P0A-02.md:52`).
4. **Tidak ada penyimpanan registry/profile berversi yang dapat di-query `as_of(decision_time)`:**
   - `listings` (`0001_universal_schema.sql:73-100`) menimpa baris tunggal per `listing_id` lewat `ON CONFLICT(listing_id) DO UPDATE` (`crates/storage/src/lib.rs:689-708`, `crates/storage/src/intraday.rs:285-288`), dan `valid_from` listing Exness/Binance masih `None` (`exness/adapter.rs:644`, `binance/adapter.rs:181`).
   - Tidak ada satu pun fungsi `load_market_profile*` di `crates/storage`. Di `apps/worker/src/runner.rs:1082,1188-1198`, `derive_market_profile` memalsukan `recorded_at = decision_time` secara on-the-fly dan SAKSI hanya diberi `latest_profiles_map: BTreeMap<String, MarketProfile>` (satu profil terakhir per listing untuk seluruh rentang simulasi).
   - `MarketProfile::is_effective_on` (`crates/domain/src/profile.rs:98-108`) hanya mengecek `effective_from <= date <= effective_to`, tanpa memeriksa `recorded_at` terhadap `decision_time`.
5. **Tabel `market_profiles` lama mencampur derived metrics & belum append-only:**
   - `0001_universal_schema.sql:251-266` mewajibkan `estimated_spread_bps TEXT NOT NULL` di dalam `market_profiles`, belum memiliki kolom `recorded_at`/`observed_at`/`spec_sha256`, memakai `INSERT OR REPLACE` (`crates/storage/src/lib.rs:2339`), dan tidak masuk dalam 24 tabel ber-trigger append-only (`0013_event_natural_keys.sql:188-580`, `0014_derived_daily_bars.sql:92-115`).
6. **Kontrak `CapabilityDeclaration` vs registry & desain `FR-DATA-12`:**
   - Kontrak desain `FR-DATA-12` (`ProviderHealthThresholds` / `ProviderHealthSnapshot`) belum ada di `crates/domain` maupun `config/`.
   - Integrasi struct `CapabilityDeclaration` adapter di `crates/data` ke registry SQLite: **`BELUM DICEK`** baris-per-baris dalam batas waktu draf ini (wajib dicek sebelum status batch naik ke `Siap`).

### 2.2 Jawaban eksplisit tiga pertanyaan wajib

1. **Kondisi instrumen Exness baru direkam sejak Desember 2026, sedangkan histori mulai 2019. Bagaimana profile dipakai untuk tanggal lama tanpa mengaku point-in-time?**
   - **Fakta:** Endpoint `getInstrumentCondition` Exness (serta `exchangeInfo` Binance) hanya mengembalikan spesifikasi kontrak **saat dipanggil** (Desember 2026) dan tidak menyediakan riwayat perubahan `contract_size`, `volume_min/step/max`, `point_digits`, atau `tickSize` sejak 2019.
   - **Aturan yang tidak boleh dilanggar:** `observed_at` (waktu respons provider diterima) dan `recorded_at` (waktu profil ditulis) **wajib tetap jujur Desember 2026** — dilarang keras memundurkan `recorded_at` ke `2019-01-01` atau memberi klaim point-in-time (`P0-A_DATA_FOUNDATION.md` Bab 7 & 12, `RULES.md` Bab 5).
   - **Mekanisme yang diusulkan (selaras pola `K-41` di `P0B-14`):**
     - Pisahkan **masa berlaku spesifikasi** `[valid_from, valid_to)` dari **waktu pencatatan bukti** (`observed_at`, `recorded_at`, dengan invariansi `observed_at <= recorded_at`), ditambah `origin_mode: ProfileOriginMode` (`ObservedPointInTime` vs `RetrospectiveStaticAssumption`).
     - Untuk backtest histori 2019–Desember 2026, profil hasil snapshot Desember 2026 dapat diberi `valid_from = 2019-01-01T00:00:00Z` (bila disetujui owner pada Keputusan `D1`), tetapi `observed_at` dan `recorded_at` tetap Desember 2026.
     - Fungsi `resolve_profile_at(listing_id, decision_time, policy)` menghitung status temporal langsung dari timestamp (tidak pernah dari parameter boolean pemanggil):
       - `recorded_at <= decision_time` → `ProfileTemporalStatus::PointInTime`.
       - `recorded_at > decision_time` dengan `policy == LookupPolicy::StrictPointInTime` → **gagal (fail-closed)** `ProfileLookupError::OnlyRetrospectiveProfileAvailable`.
       - `recorded_at > decision_time` dengan `policy == LookupPolicy::AllowRetrospective` → mengembalikan `ResolvedMarketProfile { profile, is_retrospective: true, disclosure: Some("retrospective simulation using a newly observed market profile") }` sehingga setiap assessment, manifest, dan laporan hilir otomatis berlabel retrospektif/rekonstruksi terbatas (`FR-EVIDENCE-02`), dan hash SHA-256 profil dikunci untuk mencegah *selection leakage*.

2. **Apakah loader profile sekarang menerima kelas selain `equity`?**
   - **Tidak.** `load_market_profile_spec_from_str` di `crates/domain/src/config.rs:567-612` secara eksplisit menolak semua kelas selain `"equity"`:
     - `crates/domain/src/config.rs:573-577`: menolak semua `version != "idx-profile-v0.1"`.
     - `crates/domain/src/config.rs:579-583`: menolak semua `status != "exploratory_p0_idx_equity_spec"`.
     - `crates/domain/src/config.rs:585-592`: hanya memetakan `"equity" => MarketClass::Equity` dan mengembalikan `ValidationError("unsupported market profile market_class '{other}' (supported: equity)")` untuk nilai lain (dikunci juga oleh test negatif `market_class = "crypto"` di `crates/domain/src/config.rs:2362-2365`).
     - `crates/domain/src/config.rs:605-611`: menolak semua `session_timezone != "Asia/Jakarta"`.

3. **Apa yang terjadi bila profile untuk tanggal itu tidak ada?**
   - **Wajib gagal tertutup (fail-closed) dengan error bertipe yang jelas (`ProfileLookupError`), tanpa nilai pengganti/default:**
     - `listing_id` tidak ada di registry → `Err(ProfileLookupError::ListingNotRegistered { listing_id })`.
     - `decision_time` berada di luar masa aktif listing `[listing.valid_from, listing.valid_to)` → `Err(ProfileLookupError::ListingInactiveAt { listing_id, decision_time, valid_from, valid_to })`.
     - Tidak ada versi `MarketProfile` dengan `valid_from <= decision_time < valid_to` → `Err(ProfileLookupError::NoProfileForTimestamp { listing_id, decision_time })`.
     - Hanya ada profil dengan `recorded_at > decision_time` pada mode PIT ketat → `Err(ProfileLookupError::OnlyRetrospectiveProfileAvailable { listing_id, decision_time, earliest_recorded_at })`.
     - Tidak pernah jatuh kembali ke `lot_size = 100`, `contract_size = 100_000`, `tick_size = 0.00001`, ataupun memakai profil terdekat dari tanggal lain (menjaga invarian `AUD-P0-SAKSI-09` dan `NFR-04`).

---

## 3. Keputusan owner yang berlaku

Lead menetapkan **`D1`–`D5` = Opsi A** pada 30 Des 2026. Saran arsitek di bawah ini menjadi keputusan yang mengikat.

### D1 — Pemakaian Market Profile Desember 2026 pada histori 2019–Nov 2026
- **Masalah:** Candle H1 Exness mulai 2019 dan Binance Spot mulai sebelum Desember 2026, sedangkan snapshot spesifikasi instrumen (`getInstrumentCondition`, `exchangeInfo`) baru direkam Desember 2026.
- **Opsi A (Saran arsitek):** Ikuti pola `K-41` (`P0B-14`). Izinkan profil ber-`observed_at`/`recorded_at` Desember 2026 memiliki `valid_from = 2019-01-01T00:00:00Z` dengan `origin_mode = "retrospective_static_assumption"`. Mode `StrictPointInTime` tetap menolak `decision_time < recorded_at`, sedangkan mode backtest `AllowRetrospective` mengizinkannya dengan penanda retrospektif wajib yang dihitung otomatis dari `recorded_at > decision_time` dan hash TOML terkunci.
- **Opsi B:** Larang semua pemakaian profil sebelum `recorded_at` di semua mode (konsekuensi: backtest P0-B/P0-C tidak dapat dijalankan pada histori 2019–Nov 2026).

### D2 — Pemisahan cakupan saham global (`A-08`) dari batch `P0A-07` (`K-16`)
- **Masalah:** `K-16` mengizinkan bagian forex dan crypto `A-09` berjalan tanpa menunggu `A-08`, tetapi `A-09` di ROADMAP mencakup tiga kelas.
- **Opsi A (Saran arsitek):** `P0A-07` menyelesaikan kontrak universal tiga kelas + profil nyata **Forex (Exness 7 major)** dan **Crypto (Exness Crypto CFD + Binance Spot)** + kompatibilitas **Equity IDX** + desain `FR-DATA-12`, lalu membuka `P0B-03` untuk forex/crypto. Setelah `P0A-07` merge, task `A-09` berstatus `Berjalan` (atau sebagian selesai), dan batch kecil terpisah (`P0A-07b`) menambahkan registrasi/profil saham global begitu `A-08` selesai.
- **Opsi B:** Tahan `P0A-07` sampai `A-08` selesai agar tiga kelas masuk dalam satu PR (konsekuensi: menahan jalur `B-03` forex/crypto).

### D3 — Sumber otoritatif `contract_size` antara `MarketProfile` dan `CostModel`
- **Masalah:** ARCHITECTURE Bab 7.4 menetapkan `contract_size`, `lot_min`, dan `lot_step` di `MarketProfile`, tetapi `config/cost_model.fx_exploratory_v0_1.toml:12` saat ini sudah menyimpan `contract_size = "100000"` yang dibaca `crates/risk-event`.
- **Opsi A (Saran arsitek):** `MarketProfile` v2 wajib menyimpan `contract_size`, `lot_min`, `lot_step`, `lot_max`, `min_notional` sebagai sumber otoritatif spesifikasi instrumen; `P0A-07` tidak mengubah `crates/risk-event` atau `crates/saksi-stats` (agar tidak bentrok dengan `P0C-01`), tetapi menyediakan fungsi validasi silang `verify_cost_model_matches_profile` yang gagal bila `cost_model.contract_size != profile.contract_size` untuk dipakai di batch integrasi `P0B`/`P0C`.
- **Opsi B:** Hapus `contract_size` dari `CostModel` langsung di dalam `P0A-07` (konsekuensi: memperluas `Touches` ke `crates/risk-event`, `crates/saksi-stats`, dan `apps/worker/src/runner.rs`, sehingga bentrok dengan `P0A-22` dan `P0C-01`).

### D4 — Tipe batas masa berlaku profil (`DateTime<Utc>` half-open vs `NaiveDate` inklusif)
- **Masalah:** `MarketProfile` IDX v0.1 (`crates/domain/src/profile.rs:58-59`) memakai `effective_from: NaiveDate` dan `effective_to: Option<NaiveDate>` inklusif, sedangkan ARCHITECTURE Bab 7.5 dan `P0B-14` (`AUD-P0-RESEARCH-16`) memakai `DateTime<Utc>` dengan interval half-open `[valid_from, valid_to)`.
- **Opsi A (Saran arsitek):** Untuk kontrak baru multi-kelas (`ListingProfileSpec` / `MarketProfileVersion`), gunakan `valid_from: DateTime<Utc>` dan `valid_to: Option<DateTime<Utc>>` half-open `[valid_from, valid_to)` (`valid_from <= decision_time < valid_to`), sambil mempertahankan konverter lossless untuk `MarketProfile` IDX v0.1 agar test regresi BEI tidak berubah.
- **Opsi B:** Gunakan `NaiveDate` untuk seluruh kelas pasar.

### D5 — Batas deliverable `FR-DATA-12` di `P0A-07`
- **Masalah:** `PRD.md:570` dan `ROADMAP.md:262` menetapkan `FR-DATA-12` di P0-A sebagai **desain** dan di P1.3 sebagai **implementasi penuh**.
- **Opsi A (Saran arsitek):** Di `P0A-07`, wujudkan desain `FR-DATA-12` sebagai kontrak tipe Rust di `crates/domain` (`ProviderHealthStatus`, `ProviderHealthMetrics`, `ProviderHealthThresholdsSpec`, fungsi evaluasi murni `evaluate_provider_health`) + file ambang berversi `config/provider_health.thresholds_v0_1.toml` + unit test injeksi gap/stale/drift sintetis, tanpa tabel SQLite/loop daemon (yang baru dibuat di P1.3).
- **Opsi B:** Sertakan juga tabel SQLite `provider_health_snapshots` di migrasi `0015` sekarang.

---

## 4. Pekerjaan per langkah (rancangan eksekusi)

### 4.1 Langkah 1 — Kontrak domain Registry & Market Profile v2 (`crates/domain/src/{identity,profile}.rs`)
1. Pertahankan `MarketProfileSpec` dan `MarketProfile` v0.1 untuk jalur legacy IDX BEI tanpa merusak tanda tangan publik yang sedang dipakai `crates/research`, `crates/risk-event`, dan `crates/saksi-stats`.
2. Tambahkan tipe spesifikasi multi-listing berversi `RegistryProfileBundle` dan `ListingMarketProfile` (nama final mengikuti konvensi `crates/domain/src/profile.rs`) yang memuat per `ListingId`:
   - Identitas: `listing_id`, `canonical_instrument_id`, `market_class`, `venue_id`, `provider_id`, `symbol`, `contract_type`, `base_currency`, `quote_currency`, `price_currency`, `settlement_currency`.
   - Spesifikasi ukuran & harga (`Decimal`, wajib `> 0`):
     - `contract_size` (mis. FX `100000`, Exness Crypto CFD `1`, Binance Spot `1`),
     - `lot_min`, `lot_step`, `lot_max: Option<Decimal>` (wajib `lot_min >= lot_step`, `(lot_min % lot_step).is_zero()`, dan bila `lot_max` ada: `lot_max >= lot_min` serta `(lot_max % lot_step).is_zero()`),
     - `min_notional: Option<Decimal>` (dalam `quote_currency`; wajib `> 0` bila hadir),
     - `point_digits: Option<u8>` (`<= 12`) dan `tick_tiers: Vec<TickSizeTier>` kontigu mulai `0` dengan tier terakhir terbuka (`max_price_exclusive = None`). Bila `point_digits = Some(d)` diberikan untuk instrumen ber-tick tetap (forex/crypto), tier tunggal `[0, None) -> 10^-d` wajib sama persis dengan `tick_tiers`.
   - Aturan sesi & venue: `session_timezone: String` (divalidasi terhadap zona IANA / `UTC`, tidak lagi dikunci `Asia/Jakarta`), `calendar_venue_id: VenueId`, `daily_price_limit_pct: Option<Decimal>`.
   - Provenance & masa berlaku: `profile_version`, `spec_sha256`, `source`, `origin_mode` (`ObservedPointInTime | RetrospectiveStaticAssumption`), `observed_at: DateTime<Utc>`, `recorded_at: DateTime<Utc>` (`observed_at <= recorded_at`), `valid_from: DateTime<Utc>`, `valid_to: Option<DateTime<Utc>>` (`valid_to > valid_from`).
3. Generalisasi metrik teramati: sediakan representasi mata-uang-netral (`avg_daily_turnover_quote`, `atr_pct`, `estimated_spread_bps`) di samping field legacy `avg_daily_value_idr` agar kelas non-IDR tidak dipaksa memakai label `_idr`.

### 4.2 Langkah 2 — Loader TOML multi-kelas & desain `FR-DATA-12` (`crates/domain/src/config.rs`, `config/`)
1. Perluas atau tambahkan loader `load_registry_profile_bundle_from_str` (`#[serde(deny_unknown_fields)]`) yang mendukung `market_class` `"forex"`, `"crypto"`, dan `"equity"`, sambil menjaga `load_market_profile_spec_from_str` tetap menerima `idx-profile-v0.1` dan tetap lolos seluruh test negatif lama (`crates/domain/src/config.rs:2347-2435,2950-2958`).
2. Tolak pada waktu load:
   - versi format tidak dikenal, field kosong/asing, `observed_at > recorded_at`, `valid_to <= valid_from`;
   - dua entri untuk `listing_id` yang sama dengan interval `[valid_from, valid_to)` yang tumpang tindih, bahkan bila `recorded_at` berbeda (satu berkas TOML adalah satu snapshot; koreksi lintas-waktu dicatat sebagai berkas/impor terpisah);
   - `origin_mode == ObservedPointInTime` padahal `valid_from < observed_at` (mencegah profil hasil tangkapan Desember 2026 mengaku `ObservedPointInTime` untuk tahun 2019!).
3. Tambahkan kontrak & loader `FR-DATA-12` (`load_provider_health_thresholds_from_str` + `config/provider_health.thresholds_v0_1.toml`):
   - Metrik input per `(provider_id, listing_id, evaluated_at)`: `gap_rate_1h`, `gap_rate_6h`, `gap_rate_24h`, `staleness_rate`, `drift_mean_ms`, `drift_p95_ms` (dihitung dari `received_at - source_published_at` bila `source_published_at` tersedia; dinyatakan `NotApplicable` eksplisit bila capability provider tidak memberi `source_published_at`).
   - Fungsi murni `evaluate_provider_health` memetakan metrik ke `HEALTHY | DEGRADED | CRITICAL` secara monotonik (pelanggaran satu ambang `CRITICAL` tidak boleh tertutup metrik lain yang `HEALTHY`; input negatif/NaN/ambang terbalik `degraded > critical` ditolak fail-closed).

### 4.3 Langkah 3 — Fungsi pencarian menurut tanggal keputusan (`resolve_profile_at`)
1. Implementasikan `resolve_profile_at(profiles, listing_listings, listing_id, decision_time, policy) -> Result<ResolvedMarketProfile, ProfileLookupError>`:
   - Cek keberadaan listing dan masa aktif listing pada `decision_time`.
   - Saring kandidat profil milik `listing_id` yang memenuhi `valid_from <= decision_time` dan `valid_to.is_none_or(|end| decision_time < end)`.
   - Pada `LookupPolicy::StrictPointInTime`: saring `recorded_at <= decision_time`. Bila kandidat habis padahal ada kandidat ber-`recorded_at > decision_time`, kembalikan `Err(OnlyRetrospectiveProfileAvailable { .. })`.
   - **Pemilihan bitemporal (koreksi P0A-07-A1):** di antara kandidat yang memenuhi `valid_from <= decision_time < valid_to` dan `recorded_at <= decision_time`, pilih `valid_from` terbesar, lalu `recorded_at` terbesar (terakhir `profile_version` sebagai pemecah seri deterministik). Alasannya: versi yang direkam belakangan (`recorded_at` lebih besar) boleh menimpa rentang versi lama tanpa mengubah baris lama, tetapi koreksi atas rentang lama tidak boleh mengalahkan spesifikasi yang lebih baru berlaku; urutan ini juga membuat keputusan yang sama stabil sebelum dan sesudah versi baru direkam. Aturan urutan yang sama berlaku pada mode retrospektif.
   - Pada `LookupPolicy::AllowRetrospective`: prioritaskan kandidat PIT (`recorded_at <= decision_time`) dengan urutan bitemporal di atas; hanya bila tidak ada kandidat PIT, pilih kandidat retrospektif yang mencakup `decision_time` secara deterministik dengan urutan yang sama dan tetapkan `is_retrospective = true` (`recorded_at > decision_time`) beserta label pengungkapan standar.
   - Bila tidak ada kandidat sama sekali, kembalikan `Err(NoProfileForTimestamp { .. })`.

### 4.4 Langkah 4 — Ekstraksi spesifikasi Forex & Crypto dari metadata provider (`crates/data/src/providers/{exness,binance}/adapter.rs`, `config/`)
1. **Tanpa koneksi jaringan ke Exness atau Binance:** seluruh ekstraksi bekerja murni di atas JSON kondisi provider yang sudah terekam lokal / diarsipkan dari PoC P0A-02 dan P0A-04/P0A-16.
2. **Exness (`Forex` & `Crypto` CFD):**
   - Tambahkan ekstraktor `exness_profile_from_condition(symbol, condition, observed_at, recorded_at, validity)` di `crates/data/src/providers/exness/adapter.rs` di atas `exness_registration_from_condition` (`:545`).
   - Wajibkan field `point_digits`, `contract_size`, `volume_min`, `volume_step` (dan `volume_max` bila ada) hadir dan valid desimal `> 0`; gagal tertutup bila hilang, kosong, `<= 0`, atau bukan string/angka valid.
   - Hasilkan dan kunci `config/market_profile.exness_fx_v0_1.toml` (7 major FX: `EURUSD`, `GBPUSD`, `USDJPY`, `AUDUSD`, `USDCAD`, `USDCHF`, `NZDUSD`) dan `config/market_profile.exness_crypto_v0_1.toml` (instrumen crypto CFD Exness yang tervalidasi, mis. `BTCUSD`, `ETHUSD`), dengan `observed_at` & `recorded_at` Desember 2026 serta `origin_mode = "retrospective_static_assumption"` untuk rentang mulai `2019-01-01T00:00:00Z` (mengikuti Keputusan `D1`).
3. **Binance Spot (`Crypto`):**
   - Perluas ekstraktor `exchangeInfo` di `crates/data/src/providers/binance/adapter.rs` (fungsi baru `extract_binance_symbol_profile_fields` agar `extract_binance_symbol_info` `:88` yang dipakai backfill P0A-17 tidak rusak) untuk membaca `filters[]`:
     - `PRICE_FILTER` → `tickSize` (`> 0`),
     - `LOT_SIZE` → `minQty`, `maxQty`, `stepSize` (`> 0`, selaras grid),
     - `NOTIONAL` atau `MIN_NOTIONAL` → `minNotional` (`> 0`).
   - Gagal tertutup bila salah satu filter wajib tidak ditemukan di `filters[]`.
   - Hasilkan dan kunci `config/market_profile.binance_spot_v0_1.toml` (minimal `BTCUSDT`, `ETHUSDT`).
4. **Saham (`Equity`):**
   - Saham global (`A-08`) **tidak dikarang** dan tidak dimasukkan sebelum `A-08` selesai (`K-16`).
   - Jalur saham IDX legacy (`config/market_profile.idx_equity_v0_1.toml`) tetap terdukung dan diuji lewat konverter ke kontrak registry sehingga uji kontrak tiga kelas pada level skema domain dapat diverifikasi dengan fixture `Equity` tanpa mengklaim validasi saham global `A-08`.

### 4.5 Langkah 5 — Migrasi `0021` dan penyimpanan append-only (`crates/storage/`)
1. **Kebutuhan migrasi (terakhir `0014_derived_daily_bars.sql`):**
   - **Perlu migrasi `0021_versioned_registry_profiles.sql`.** Tabel `market_profiles` lama (`0001_universal_schema.sql:251-266`) mencampur `estimated_spread_bps TEXT NOT NULL`, tidak punya kolom `observed_at`/`recorded_at`/`contract_size`/`lot_min`/`lot_step`/`spec_sha256`, dan masih memakai `INSERT OR REPLACE` di `persist_research_evaluation` (`crates/storage/src/lib.rs:2339`). Mengubah tabel `market_profiles` lama secara destruktif akan merusak jalur regresi BEI sebelum `runner.rs` dipindahkan.
2. **Desain migrasi `0021` (non-destruktif terhadap `0001..0020`):**
   - Buat tabel append-only `listing_registry_versions` dan `market_profile_versions` (beserta `tick_tiers_json` dan `payload_json` kanonis, `spec_sha256`, `observed_at`, `recorded_at`, `valid_from`, `valid_to`, `origin_mode`), merujuk `listings(listing_id)`.
   - **Aturan bitemporal (koreksi P0A-07-A1):** versi dengan `recorded_at` lebih besar boleh menimpa rentang `[valid_from, valid_to)` versi lama untuk `listing_id` sama tanpa mengubah baris lama. Tetap ditolak trigger: (a) dua versi dengan `recorded_at` sama yang tumpang tindih, dan (b) `recorded_at` baru yang lebih kecil dari versi yang sudah ada untuk `listing_id` itu (menyelipkan sejarah). Tanpa aturan ini profil `valid_to = None` dari berkas asli akan memblokir selamanya versi baru yang direkam belakangan.
   - Ikuti semua aturan `P0A-18` (`docs/reports/P0A-18-audit.md` Bab 5): tidak ada nilai `DEFAULT` pada kolom kunci unik; pasang trigger `BEFORE UPDATE`, `BEFORE DELETE`, dan `BEFORE INSERT` (`no_replace`) yang memeriksa baik `INTEGER PRIMARY KEY` (`rowid`) maupun seluruh kombinasi `UNIQUE` dengan `COALESCE(..., x'00')` untuk kolom opsional.
   - Penulisan memakai `INSERT INTO ... SELECT ... WHERE NOT EXISTS (...)` sehingga impor ulang bundle TOML yang sama bersifat idempoten (0 baris baru), sementara perubahan isi pada kunci versi yang sama ditolak secara eksplisit.
   - Sediakan fungsi baca `load_listing_registry_as_of` dan `load_market_profile_as_of(listing_id, decision_time, policy)` di `crates/storage/src/registry.rs`.

### 4.6 Touches yang tepat
- `crates/domain/src/{identity.rs,profile.rs,config.rs,lib.rs}`
- `crates/data/src/providers/exness/adapter.rs`
- `crates/data/src/providers/binance/adapter.rs`
- `crates/storage/migrations/0021_versioned_registry_profiles.sql`
- `crates/storage/src/{lib.rs,migrations.rs,registry.rs}`
- `config/market_profile.exness_fx_v0_1.toml`
- `config/market_profile.exness_crypto_v0_1.toml`
- `config/market_profile.binance_spot_v0_1.toml`
- `config/provider_health.thresholds_v0_1.toml`
- `apps/worker/tests/p0a07_registry_market_profile.rs`
- `docs/reports/P0A-07.md`, `docs/roadmap/STATUS.md`, `docs/roadmap/ROADMAP.md`

### 4.7 Analisis bentrok dengan `P0A-22` (PR #120) dan `P0C-01`

| Batch lain | `Touches` batch lain | Migrasi | Potensi bentrok dengan `P0A-07` | Mitigasi di spesifikasi ini |
|---|---|---|---|---|
| `P0A-22` (PR #120) | `apps/worker/src/runner.rs`, `apps/worker/tests/p0a22_calendar_required.rs`, `research/p0-a/exness-h1-backfill/`, `docs/reports/P0A-22.md`, `STATUS.md`, `ROADMAP.md` | Tidak | `apps/worker/src/runner.rs` bila `P0A-07` menyentuh runner; konflik baris ringan di `STATUS.md` & `ROADMAP.md` | **`P0A-07` tidak menyentuh `apps/worker/src/runner.rs`** dan tidak menyentuh `research/p0-a/exness-h1-backfill/`. Bebas bentrok kode & nomor migrasi. |
| `P0C-01` | `crates/saksi-stats/`, `tests/saksi_reference/`, `apps/worker/src/runner.rs`, `docs/reports/P0C-01.md`, `STATUS.md`, `ROADMAP.md` | Tidak | `apps/worker/src/runner.rs` dan `crates/saksi-stats/` bila `P0A-07` langsung mengubah simulasi SAKSI | **`P0A-07` tidak menyentuh `crates/saksi-stats/` maupun `apps/worker/src/runner.rs`** (sesuai Opsi A pada Keputusan `D3`). Integrasi pemanggilan `load_market_profile_as_of` ke loop riset/SAKSI dilakukan di batch hilir sesudah `P0A-22` dan `P0C-01` merge. |

> **Catatan nomor migrasi:** Baik `P0A-22` maupun `P0C-01` ber-`Migrasi: tidak`, sehingga nomor `0015` tidak bentrok dengan keduanya. Pelaksana tetap wajib menjalankan `ls crates/storage/migrations/` saat sinkronisasi awal untuk memastikan tidak ada batch lain yang lebih dulu memakai `0015`.

---

## 5. PoC risiko tertinggi, jalur gagal, dan tabel uji mutasi

### 5.1 PoC wajib sebelum implementasi penuh

1. **PoC-1 (Asumsi paling berisiko — kecukupan & keselarasan grid desimal metadata provider nyata tanpa koneksi jaringan):**
   - **Asumsi berisiko:** Seluruh instrumen target Forex Exness (7 major), Crypto CFD Exness, dan Crypto Spot Binance memiliki field kontrak lengkap di arsip payload lokal (`rest_probe_summary.json` / `raw_payload_pages` P0A-16 dan arsip `exchangeInfo` P0A-02), serta setiap harga close/high/low/open dan ukuran minimal habis dibagi `tick_size` (`10^-point_digits` / `PRICE_FILTER.tickSize`) dan `lot_step` (`volume_step` / `LOT_SIZE.stepSize`) dalam `rust_decimal::Decimal` tanpa sisa pembulatan float.
   - **Cara uji PoC:** Jalankan skrip/test pembacaan murni di atas salinan arsip lokal (tanpa meminta data ke Exness/Binance dan tanpa menyentuh DB sumber asli). Bila ada satu instrumen yang field-nya hilang atau bar tersimpannya melanggar `tick_size` kondisi Desember 2026 (indikasi perubahan `point_digits` historis antara 2019–2026!), **berhenti dan laporkan** karena itu membuktikan spesifikasi kontrak berubah sepanjang 2019–2026.
2. **PoC-2 (Trigger append-only `0015` & resolusi temporal `as_of` di SQLite `rusqlite`):**
   - Buktikan pada DB in-memory / sementara bahwa: (a) `INSERT OR REPLACE` pada `listing_registry_versions` dan `market_profile_versions` dari koneksi baru tanpa `PRAGMA recursive_triggers` ditolak `ABORT` dan baris lama utuh; (b) upgrade dari DB versi `14` berisi data existing tidak kehilangan satu baris pun; (c) query `as_of` dengan `EXPLAIN QUERY PLAN` memakai index `(listing_id, valid_from)`.

### 5.2 Jalur gagal wajib (harus menghasilkan `Err` bertipe / exit code `!= 0`, tanpa baris setengah jadi)

1. Pencarian `(listing_id, decision_time)` untuk listing yang tidak terdaftar → `ListingNotRegistered`.
2. Pencarian untuk `decision_time` sebelum `valid_from` atau `>= valid_to` (batas atas eksklusif) → `NoProfileForTimestamp`.
3. Pencarian pada ` decision_time = 2021-06-15T12:00:00Z` terhadap profil ber-`recorded_at = 2026-12-20T00:00:00Z` di mode `StrictPointInTime` → `OnlyRetrospectiveProfileAvailable`.
4. File TOML menyatakan `origin_mode = "observed_point_in_time"` tetapi `valid_from < observed_at` → ditolak loader.
5. Dua versi profil untuk `listing_id` sama memiliki jendela `[valid_from, valid_to)` yang tumpang tindih → ditolak loader dan ditolak penyimpanan.
6. Field kontrak `contract_size`, `lot_min`, `lot_step`, `tick_size`, atau `min_notional` bernilai `<= 0`, kosong, hilang, atau `lot_min` tidak habis dibagi `lot_step`, atau `lot_max < lot_min` → ditolak loader/ekstraktor.
7. `tick_tiers` kosong, tidak mulai dari `0`, bercelah/tumpang tindih, atau tier terakhir tertutup → ditolak loader.
8. JSON `getInstrumentCondition` Exness tanpa `contract_size`/`volume_min`/`volume_step`/`point_digits`, atau JSON `exchangeInfo` Binance tanpa filter `PRICE_FILTER`/`LOT_SIZE` → ditolak ekstraktor dengan pesan menyebut simbol dan field.
9. `INSERT OR REPLACE`, `UPDATE`, atau `DELETE` pada tabel baru migrasi `0015` (tanpa `recursive_triggers`) → ditolak trigger SQLite; data lama utuh.
10. Konfigurasi `FR-DATA-12` dengan ambang terbalik (`degraded > critical`), persentase di luar `[0, 1]`, atau field tak dikenal → ditolak loader.

### 5.3 Tabel uji mutasi wajib (`M1`–`M16`)

Setiap mutasi diuji satu per satu pada worktree terpisah dan **wajib gagal saat test berjalan** (gagal kompilasi tidak dihitung):

| ID | Lokasi target | Mutasi | Test yang wajib menangkap |
|---|---|---|---|
| M1 | `resolve_profile_at` (`crates/domain/src/profile.rs`) | Ubah syarat batas bawah `valid_from <= decision_time` menjadi `valid_from < decision_time` | Test pencarian tepat pada detik `decision_time == valid_from` |
| M2 | `resolve_profile_at` (`crates/domain/src/profile.rs`) | Ubah syarat batas atas `decision_time < end` menjadi `decision_time <= end` | Test batas half-open tepat pada `decision_time == valid_to` (dan pergantian versi v1 → v2 tanpa ambigu) |
| M3 | `resolve_profile_at` (`crates/domain/src/profile.rs`) | Hapus filter `recorded_at <= decision_time` pada `LookupPolicy::StrictPointInTime` | Test penolakan profil Desember 2026 untuk keputusan tahun 2021 di mode PIT ketat |
| M4 | `resolve_profile_at` (`crates/domain/src/profile.rs`) | Ubah perhitungan `is_retrospective` dari `profile.recorded_at > decision_time` menjadi `profile.recorded_at >= decision_time` atau selalu `false` | Test label retrospektif pada `decision_time < recorded_at` vs tanpa label tepat pada `decision_time == recorded_at` |
| M5 | `resolve_profile_at` (`crates/domain/src/profile.rs`) | Saat profil tanggal itu tidak ditemukan, kembalikan versi profil terbaru milik `listing_id` tersebut sebagai fallback | Test fail-closed tanggal di luar masa berlaku (`NoProfileForTimestamp`) |
| M6 | Loader bundle TOML (`crates/domain/src/config.rs`) | Izinkan `origin_mode = "observed_point_in_time"` walaupun `valid_from < observed_at` | Test anti-klaim PIT palsu pada profil historis |
| M7 | Loader bundle TOML (`crates/domain/src/config.rs`) | Matikan deteksi tumpang tindih interval `[valid_from, valid_to)` untuk `listing_id` yang sama | Test penolakan dua versi profil yang beririsan waktu |
| M8 | Validator grid lot (`crates/domain/src/profile.rs`) | Hapus pemeriksaan `(lot_min % lot_step).is_zero()` | Test ketidakcocokan grid `lot_min = 0.015` dengan `lot_step = 0.01` |
| M9 | Validator grid tick (`crates/domain/src/profile.rs`) | Hapus pemeriksaan kesamaan `tick_tiers` terhadap `10^-point_digits` | Test ketidakcocokan `point_digits = 5` dengan `tick_size = 0.0001` |
| M10 | Ekstraktor Exness (`crates/data/src/providers/exness/adapter.rs`) | Ganti pembacaan `contract_size` dari JSON kondisi dengan default `"100000"` bila field hilang | Test jalur gagal kondisi Exness tanpa `contract_size` (termasuk kasus Crypto CFD `contract_size = 1`) |
| M11 | Ekstraktor Binance (`crates/data/src/providers/binance/adapter.rs`) | Ganti pembacaan `LOT_SIZE.stepSize` atau `PRICE_FILTER.tickSize` dengan nilai fallback tetap bila filter hilang | Test jalur gagal `exchangeInfo` tanpa filter `LOT_SIZE` / `PRICE_FILTER` |
| M12 | Identitas berlapis (`crates/storage/src/registry.rs`) | Cari profil hanya berdasarkan `canonical_instrument_id` atau `symbol` tanpa `listing_id` penuh (`provider:venue:symbol:segment`) | Test isolasi dua listing berbeda ber-underlying/simbol berdekatan (Exness CFD vs Binance Spot) |
| M13 | Penyimpanan idempoten (`crates/storage/src/registry.rs`) | Hapus klausa `WHERE NOT EXISTS` atau biarkan duplikat dengan `recorded_at` baru masuk saat isi spesifikasi sama | Test re-impor bundle yang sama dua kali tidak menambah baris & digest tetap |
| M14 | Trigger `0015` (`crates/storage/migrations/0015_versioned_registry_profiles.sql`) | Hapus trigger `trg_market_profile_versions_no_replace` (hanya menyisakan `no_update` dan `no_delete`) | Test koneksi SQLite murni tanpa `recursive_triggers` yang menjalankan `INSERT OR REPLACE` wajib gagal |
| M15 | Kompatibilitas IDX v0.1 (`crates/domain/src/config.rs`) | Longgarkan `load_market_profile_spec_from_str` v0.1 sehingga menerima `tick_tiers` bercelah atau `lot_size = 0` | Suite test regresi `crates/domain/src/config.rs` untuk `idx-profile-v0.1` |
| M16 | Evaluasi `FR-DATA-12` (`crates/domain/src/profile.rs` / `config.rs`) | Ubah operator ambang `gap_rate >= critical_threshold` menjadi `>` atau ambil rata-rata status bukan status terburuk (`max` severity) | Test batas tepat pada ambang `DEGRADED`/`CRITICAL` dan kombinasi 1 metrik `CRITICAL` + 5 metrik `HEALTHY` |

---

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance `FR-RESEARCH-01`, `FR-EVIDENCE-02`, `FR-DATA-12` (desain P0-A), `TP-01`/`TP-02` terkait registry/profile dipetakan ke test kontrak | PASS — T1–T6, PoC-1 `PROVEN`, PoC-2 PASS, test `p0a07_registry_market_profile` 10/10, fixture Equity sintetis (bukan klaim A-08) |
| B — Design | Batas crate (`domain` murni tanpa I/O jaringan/SQLite), ADR-031 (`Decimal`), ADR-032 (TOML ber-hash), pemisahan spesifikasi vs derived metrics (ARCHITECTURE Bab 7.4), bebas bentrok `P0A-22` & `P0C-01` | PASS — tanpa dependensi baru; tidak menyentuh `runner.rs`, `crates/saksi-stats`, `crates/risk-event`; `MarketProfile` lama dipertahankan |
| C — PoC | PoC-1 (verifikasi grid desimal & histori bar vs kondisi provider lokal tanpa jaringan) dan PoC-2 (trigger append-only `0021` & query plan `as_of`) terbukti sebelum implementasi penuh | PASS — PoC-1 `PROBLEMS: []`; PoC-2 trigger, query plan, upgrade v20→v21; tambahan retrospektif 1 Jul 2026 ditolak mode ketat dan berlabel mode retrospektif |
| D — Implementation | `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, test gagal sebelum implementasi & hijau sesudahnya, mutasi `M1`–`M16` 16/16 `KILLED` | PASS — fmt bersih; clippy exit 0; suite penuh 1063 passed/0 failed/1 ignored (commit `9ad9f5c`) + test Equity terarah 10/10; M1–M16 16/16 `KILLED` (`mutasi-p0a07.log`) |
| E — System | Regresi seluruh suite workspace (termasuk sampel BEI dengan `AIGES_BEI_SAMPLES_DIR`, suite Python SAKSI, dan rebuild digest) lulus tanpa penurunan jumlah test | PASS — lokal Rust 1063 passed/0 failed/1 ignored; digest demo EWMAC tetap; `validate-signals` 0 `MISMATCH`; CI PR #157 4/4 sukses pada kepala 4818f74 |
| F — Evidence | Laporan `docs/reports/P0A-07.md` lengkap 10 bagian; `aiges-audit roadmap-status` dan `aiges-audit secret-scan --ref HEAD` lulus | PASS — roadmap-status `ROADMAP_STATUS_OK`; secret-scan findings=0 exit 0 |

## 7. Selesai bila

- Keputusan owner `D1`–`D5` di Bab 3 sudah ditetapkan dan status batch telah dinaikkan ke `Siap` sebelum eksekusi dimulai.
- Semua gate A–F `PASS` dan diverifikasi auditor independen (risiko `Critical`).
- Status batch di [`STATUS.md`](../STATUS.md) dan kolom status/evidence di [`ROADMAP.md`](../ROADMAP.md) diperbarui sesuai bukti (dengan memperhatikan cakupan saham global `A-08` sesuai Keputusan `D2`).
- Laporan `docs/reports/P0A-07.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
