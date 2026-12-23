# Audit P0 — Domain RESEARCH

Auditor independen. Baseline `main` `4d2156c`. Hanya audit: tidak ada kode yang diperbaiki, di-commit, atau di-push.

## 1. Komponen yang diaudit

- `crates/domain/src/`: `config.rs`, `calendar.rs`, `identity.rs`, `observation.rs`, `provenance.rs`, `decision.rs`, `forecast.rs`, `exit_event.rs`, `job.rs`, `team.rs`, `profile.rs`, `quality.rs`, `quarantine.rs`, `numeric.rs`, `market.rs`, `saksi.rs` (commit `4d2156c`).
- `crates/research/src/`: `lib.rs`, `strategy.rs`, `forecast.rs`.
- Semua file `config/*.toml` sebagai data yang dimuat.
- Pemanggil yang diikuti seperlunya: `crates/storage/src/exit_events.rs`, `crates/data/src/recorder.rs` (kalender), `apps/worker/src/runner.rs` dan `recorder_runner.rs`, `crates/risk-event/src/portfolio.rs` (gap). Bagian lain dari file-file itu tidak diaudit di sini.

## 2. Laporan lama yang diverifikasi

| Klaim | Hasil |
|---|---|
| P0B-01: satu keluarga satu suara, pembagi = jumlah keluarga | Terkonfirmasi (kode dan test) |
| P0B-01: ambang ABSTAIN `<`, gerbang sesudah forecast, counterfactual tersimpan, tidak tergantung urutan | Terkonfirmasi |
| P0B-01: "fail-closed" untuk semua input tidak sah, 0 temuan baru | **Ditolak sebagian**: temuan 03, 04, 05, 06; 6 dari 7 mutasi validasi di `research/forecast.rs` lolos |
| P0B-01-A1 (gerbang diam) Fixed | Terkonfirmasi untuk gerbang; sisi forecast masih punya pola yang sama (03) |
| P0B-02: validasi penerimaan, izin tanpa order, jadwal tidak menganggap OPEN | Terkonfirmasi sebagai fungsi murni |
| P0B-02-A1 (job tanpa instrumen) Fixed | Terkonfirmasi untuk list kosong; nama kosong + `*` masih lolos (21) |
| P0B-02-A2 (gerbang belum dipanggil) Open | Benar masih terbuka: tidak ada pemanggil `validate_job_admission` di `apps/worker` |
| B-10: duplikat, konflik urutan, kedaluwarsa, posisi tertutup, idempoten lintas restart | Terkonfirmasi (test storage lulus) |
| B-10: setiap event yang diterima tercatat | **Ditolak sebagian**: `event_id` dipakai ulang tidak tercatat (11) |
| B-10 F-80 "non-blocking" | Perilaku terbukti dan masih ada (09); tidak tercatat di `bug_finding.md` |
| T0-07/ARCHITECTURE 7.5: akses data point-in-time | **Ditolak sebagian** (01) |
| F-34, F-40 Fixed | Terkonfirmasi untuk config yang tidak ada; config kosong/salah venue masih fail-open (02) |
| F-42 batas sesi inklusif detik terakhir | Terkonfirmasi |
| Angka test lama (259, 228, dst.), CI, bukti live, E2E BEI | Tidak diverifikasi ulang (di luar perintah; sampel BEI tidak tersedia di sini) |

## 3. Bukti test

Semua dijalankan dengan `CARGO_TARGET_DIR=<audit>/t-RESEARCH CARGO_INCREMENTAL=0`. Hasil awal di target bersama sudah diulang penuh di target terpisah ini, dan hasilnya sama.

- `cargo test -p aiges-domain -p aiges-research -p aiges-storage --locked`: domain 72 lulus, research 22 lulus, storage 49 lulus + 1 ignored, 0 gagal.
- `cargo test -p aiges-risk-event -p aiges-data -p aiges-storage -p aiges-saksi-stats --locked`: 0 gagal (54, 50, 13, 49 + 1 ignored).
- `cargo test -p aiges-worker --test t0_17_synthetic_fixture --locked`: lulus.
- Test reproduksi: 34 test, semuanya gagal seperti yang diduga (domain 20, research 10, storage 3, data 1).

**Yang TIDAK dibuktikan:** perilaku dengan data BEI atau Exness nyata; Windows; workspace penuh, clippy, dan fmt (dijalankan koordinator); perilaku `trade_sessions` Exness saat pergantian DST. Kalender Exness memproyeksikan jam UTC hari ini sampai 14 hari ke depan, jadi jam sesudah pergantian DST bisa meleset 1 jam sampai refresh harian; ini INCONCLUSIVE karena jawaban provider di hari itu tidak bisa diuji offline.

## 4. PoC/runtime

- Jalur kalender penuh (loader, `parse_exness_trade_sessions_to_calendar`, Market Clock) dijalankan dengan config libur kosong: 25 Des 2026 menjadi OPEN; dengan config repo menjadi CLOSED.
- `record_exit_event` dijalankan di SQLite in-memory dengan migrasi asli.
- Proses worker/daemon tidak dijalankan.

## 5. Temuan

22 temuan: 1 High, 10 Medium, 11 Low. 21 CONFIRMED, 1 SUSPECTED. Tidak ada Critical.

### AUD-P0-RESEARCH-01 — Look-ahead: Market Profile turunan dan regime IHSG mengabaikan `available_at`

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `crates/research/src/lib.rs:131-135` (`derive_market_profile`), `:37-41` (`build_market_context`) · **Commit asal:** `7062216f`, `8395b24c`
- **Expected:** ARCHITECTURE 7.5 dan 9.2: core hanya memakai record dengan `available_at <= decision_time`.
- **Actual:** Kedua fungsi hanya menyaring `trade_date <= decision_date`. `evaluate_idx_pullback` sudah membuang bar yang belum tersedia, tetapi `avg_daily_value_idr` dan regime tetap memakai bar itu. Keputusan berubah dari ABSTAIN menjadi SIGNAL_CANDIDATE.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn derived_liquidity_must_not_use_bar_not_yet_available() {
    let dt = t(DT);
    let mut bars = series(Some(dec!(1_000_000_000))); // 1B/day: below the 5B floor
    for b in &mut bars { b.timestamps.available_at = Some(t("2021-01-14T09:00:00Z")); }
    // Bar of day 1 is only published the next day, with a huge value.
    bars[1].value = Some(dec!(900_000_000_000));
    bars[1].timestamps.available_at = Some(t("2021-01-15T09:00:00Z"));
    let known: Vec<DailyBar> = bars.iter().filter(|b| b.timestamps.point_in_time(dt) == PointInTime::Available).cloned().collect();
    let (clean, cd) = eval(&known, dt, &[]);
    let (leak, ld) = eval(&bars, dt, &[]);
    assert_eq!(leak.research_decision, clean.research_decision, "avg_value leak={:?} clean={:?}", ld.avg_daily_value_idr.value, cd.avg_daily_value_idr.value);
}
#[test]
fn market_regime_must_not_use_index_bar_not_yet_available() {
    let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
    let ix: Vec<IndexBar> = (0..11).map(|i| IndexBar { listing_id: ListingId::new("bei:IDX:COMPOSITE").unwrap(), index_name: "Composite Index".into(),
        trade_date: base + Duration::days(i), prev_close: None, open: None, high: None, low: None, close: if i == 10 { dec!(9000) } else { dec!(6000) },
        change: None, constituent_count: None, volume: None, value: None, frequency: None, market_cap: None, source_product: "t".into(), source_file: "t".into(),
        timestamps: { let mut s = TimestampSet::received(t("2021-01-01T00:00:00Z"));
            s.available_at = Some(if i == 10 { t("2021-01-15T09:00:00Z") } else { t("2021-01-14T09:00:00Z") }); s } }).collect();
    let c = build_market_context(base + Duration::days(10), t(DT), &ix, &[]);
    assert_eq!(c.ihsg_close, Some(dec!(6000)), "regime={:?}", c.ihsg_regime);
}
```

Bukti (output nyata):

```text
avg_value leak=Some(90900000000) clean=Some(1000000000)
  left: SignalCandidate
 right: AbstainNoSetup
regime=Uptrend
  left: Some(9000)
 right: Some(6000)
```

- **Akar masalah:** Filter point-in-time (`TimestampSet::point_in_time`) hanya dipasang di satu dari tiga pembaca bar. `build_market_context` menerima `decision_time` tetapi hanya menyimpannya.
- **Dampak:** Sinyal historis bisa memakai data masa depan. **Batas dampak:** masih laten. Bar harian dari parser BEI saat ini `available_at = None`, jadi belum ada data nyata yang kena. Bug aktif begitu ada adapter `DailyBar`/`IndexBar` yang mengisi `available_at`.
- **Usulan fix:** Satu fungsi filter PIT dipakai di ketiga tempat; `derive_market_profile` menerima `decision_time` eksplisit (bukan lewat `recorded_at`).
- **Test yang dibutuhkan:** Dua test di atas, ditambah kasus `OutsideValidity`.

### AUD-P0-RESEARCH-02 — Config libur kosong, salah venue, atau tidak mencakup tanggal diterima diam-diam

- **Status:** CONFIRMED · **Kategori:** CONFIGURATION_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/domain/src/config.rs:791-845`; `crates/domain/src/calendar.rs` (`VenueHolidayConfig::holiday_on`) · **Commit asal:** `eed3b03d`
- **Expected:** Fail-closed (F-34/F-40, FR-EVENT-07): forex tanpa data libur yang sah tidak boleh dianggap OPEN.
- **Actual:** (a) `holidays = []` lolos loader; (b) `venue_id = "NYSE"` lolos dan `venue_id` tidak pernah dibandingkan dengan venue yang dipakai; (c) config tidak punya masa cakupan, jadi tanggal sesudah 1 Jan 2027 (contoh 25 Des 2028, Senin) sama artinya dengan "bukan libur".

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn christmas_must_not_be_open_with_a_loaded_but_empty_holiday_config() {
    let s = serde_json::json!([{"trade_mode":"enabled","week_start_time":"Mon, 00:00:00","week_end_time":"Fri, 21:57:59"}]);
    let v = exness_instrument_venue_id("EURUSD");
    let at = utc_from_text("2026-12-25T12:00:00Z").unwrap();
    let clock = |cfg: &VenueHolidayConfig| {
        let cal = parse_exness_trade_sessions_to_calendar("EURUSD", &s, utc_from_text("2026-12-20T00:00:00Z").unwrap(), 14, Some(cfg)).unwrap();
        evaluate_market_clock_at(&v, at, &[cal]).availability
    };
    // control: the repo config closes the day
    assert_eq!(clock(&load_venue_holidays_config_from_str(HOL).unwrap()), Some(Availability::Closed));
    let head = HOL.split("[[holidays]]").next().unwrap();
    let empty = load_venue_holidays_config_from_str(&format!("{head}\nholidays = []\n")).unwrap();
    assert_ne!(clock(&empty), Some(Availability::Open), "25 Dec 2026 is OPEN");
}
#[test]
fn holidays_uncovered_year_must_not_be_silent() {
    let c = load_venue_holidays_config_from_str(HOL).unwrap();
    // 25 Dec 2028 (Monday) is outside what the owner ever filled in.
    assert!(c.holiday_on(NaiveDate::from_ymd_opt(2028, 12, 25).unwrap()).is_some(), "no holiday and no coverage signal");
}
#[test]
fn holidays_foreign_venue_must_be_rejected() {
    let r = load_venue_holidays_config_from_str(&HOL.replace("\"EXNESS_FX\"", "\"NYSE\""));
    assert!(r.is_err(), "venue_id accepted: {:?}", r.map(|c| c.venue_id));
}
```

Bukti (output nyata):

```text
assertion `left != right` failed: 25 Dec 2026 is OPEN
  left: Some(Open)
 right: Some(Open)
no holiday and no coverage signal
venue_id accepted: Ok("NYSE")
```

- **Akar masalah:** Fix F-40 hanya memeriksa apakah config ADA, bukan apakah isinya berlaku untuk venue dan tanggal itu.
- **Dampak:** Hari libur dianggap OPEN; recorder memberi label GAP/PROVIDER_UNAVAILABLE pada pasar yang tutup. Dengan config repo yang sekarang, 25 Des 2026 dan 1 Jan 2027 tetap CLOSED (kontrol test lulus).
- **Usulan fix:** Tolak list kosong; tambah `valid_from`/`valid_to` dan validasi venue; tanggal di luar cakupan menjadi `deferred_no_provider`.
- **Test yang dibutuhkan:** List kosong, venue lain, dan tanggal di luar cakupan.

### AUD-P0-RESEARCH-03 — Sumber forecast yang dideklarasikan tetapi tidak melapor diabaikan diam-diam

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P1 (sebelum B-02)
- **Lokasi:** `crates/research/src/forecast.rs:128-170`, `:271` · **Commit asal:** `c155b768`
- **Expected:** Sama dengan aturan gerbang (fix P0B-01-A1): sumber yang diam tidak boleh dianggap netral. Data kurang harus menjadi ABSTAIN beralasan (FR-RESEARCH-09).
- **Actual:** Keluarga yang hilang keluar dari pembagi. trend +8 dan carry −8 menghasilkan ABSTAIN; bila carry tidak melapor, hasilnya CANDIDATE net 8 tanpa alasan atau tanda apa pun.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn declared_forecast_without_value_must_not_be_dropped_silently() {
    let d = [fd("ewmac", "trend_following", dec!(20)), fd("fx_carry", "carry", dec!(20))];
    let full = combine_forecasts_and_gates(&d, &[fv("ewmac", "trend_following", dec!(8)), fv("fx_carry", "carry", dec!(-8))], &[], None, &cfg(), t0()).unwrap();
    assert_eq!(full.decision, CombinedDecision::Abstain);
    let missing = combine_forecasts_and_gates(&d, &[fv("ewmac", "trend_following", dec!(8))], &[], None, &cfg(), t0());
    assert!(missing.as_ref().map(|o| o.decision != CombinedDecision::Candidate).unwrap_or(true),
        "carry missing -> {:?}", missing.map(|o| (o.decision, o.net_forecast, o.family_count, o.abstain_reason)));
}
```

Bukti (output nyata):

```text
carry missing -> Ok((Candidate, 8, 1, None))
```

- **Akar masalah:** Fix P0B-01-A1 hanya menutup sisi gerbang (pemeriksaan satu sisi).
- **Dampak:** Kehilangan data justru memperbesar sinyal. Fungsi belum dipanggil di jalur nyata (memang di luar scope B-09), jadi belum ada dampak runtime.
- **Usulan fix:** Forecast yang tidak lengkap menjadi error atau ABSTAIN insufficient data, dengan daftar sumber yang hilang di output.
- **Test yang dibutuhkan:** Test di atas, ditambah kasus semua forecast hilang.

### AUD-P0-RESEARCH-04 — Forecast dari keluarga gerbang (`event_gate`) ikut memberi suara

- **Status:** CONFIRMED · **Kategori:** REQUIREMENT_MISMATCH · **Severity:** Medium · **Prioritas:** P1 (sebelum B-02)
- **Lokasi:** `crates/research/src/forecast.rs:47-80`; `config/forecast_combination.exploratory_v0_1.toml` (`registered_families`) · **Commit asal:** `c155b768`
- **Expected:** PRD 7.6: kalender ekonomi dan fakta terverifikasi berperan sebagai gerbang dan tidak ikut dijumlah.
- **Actual:** Daftar keluarga tidak punya peran. Forecast di keluarga `event_gate` diterima dan mengubah net dari 4 (ABSTAIN) menjadi 10 (CANDIDATE).

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn forecast_in_gate_family_must_be_rejected() {
    let d = [fd("ewmac", "trend_following", dec!(20)), fd("calendar", "event_gate", dec!(20))];
    let o = combine_forecasts_and_gates(&d, &[fv("ewmac", "trend_following", dec!(4)), fv("calendar", "event_gate", dec!(16))], &[], None, &cfg(), t0());
    assert!(o.is_err(), "{:?}", o.map(|o| (o.decision, o.net_forecast)));
}
```

Bukti (output nyata):

```text
Ok((Candidate, 10))
```

- **Akar masalah:** `registered_families` hanya daftar nama; validator tidak memeriksa pasangan keluarga dan jenis output.
- **Dampak:** Aturan "gerbang tidak ikut dijumlah" bisa dilanggar hanya lewat deklarasi yang salah.
- **Usulan fix:** Pisahkan `forecast_families` dan `gate_families` di config (versi baru) dan tolak pasangan yang salah, dua arah.
- **Test yang dibutuhkan:** Forecast di keluarga gerbang, dan gerbang di keluarga forecast.

### AUD-P0-RESEARCH-05 — Forecast dengan skala berbeda dirata-rata tanpa normalisasi

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P1 (sebelum B-02)
- **Lokasi:** `crates/research/src/forecast.rs:74`, `:247-292` · **Commit asal:** `c155b768`
- **Expected:** PRD 7.6: bobot antar-keluarga sama rata, sehingga sinyal berkekuatan penuh punya pengaruh yang sama.
- **Actual:** Validator hanya mensyaratkan skala sumber berada DI DALAM skala config. carry −1 pada skala [−1, 1] (kekuatan penuh berlawanan) hanya mengurangi net 0,5, sehingga hasilnya tetap CANDIDATE.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn different_scales_must_not_be_averaged_raw() {
    let d = [fd("ewmac", "trend_following", dec!(20)), fd("fx_carry", "carry", dec!(1))];
    // carry at its maximum opposing strength (-1 on [-1, 1]), trend at half strength.
    let o = combine_forecasts_and_gates(&d, &[fv("ewmac", "trend_following", dec!(11)), fv("fx_carry", "carry", dec!(-1))], &[], None, &cfg(), t0());
    assert!(o.as_ref().map(|o| o.decision != CombinedDecision::Candidate).unwrap_or(true), "{:?}", o.map(|o| (o.decision, o.net_forecast)));
}
```

Bukti (output nyata):

```text
Ok((Candidate, 5))
```

- **Akar masalah:** Skala per sumber dideklarasikan tetapi tidak pernah dipakai untuk menyamakan satuan.
- **Dampak:** Bobot efektif tidak sama rata; ambang ABSTAIN kehilangan arti.
- **Usulan fix:** Paling sederhana: wajibkan skala sumber sama dengan skala config. Alternatif: normalisasi eksplisit berversi.
- **Test yang dibutuhkan:** Dua sumber beda skala, termasuk skala tidak simetris (long dan short).

### AUD-P0-RESEARCH-06 — Forecast setahun lalu tetap menghasilkan CANDIDATE; hasil gerbang tidak punya waktu

- **Status:** CONFIRMED · **Kategori:** STATE_MANAGEMENT_BUG · **Severity:** Medium · **Prioritas:** P1 (sebelum B-02/B-08)
- **Lokasi:** `crates/research/src/forecast.rs:148`; `crates/domain/src/forecast.rs` (`GateOutcome`) · **Commit asal:** `c155b768`
- **Expected:** `ForecastValue` didefinisikan sebagai nilai pada `decision_time`; nilai basi harus ditolak atau ditandai.
- **Actual:** Hanya waktu masa depan yang ditolak. `GateOutcome` tidak punya field waktu, jadi PASS lama tidak bisa dibedakan dari PASS baru.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn year_old_forecast_must_not_make_a_candidate() {
    let d = [fd("ewmac", "trend_following", dec!(20))];
    let mut f = fv("ewmac", "trend_following", dec!(15));
    f.decision_time = t("2025-12-20T12:00:00Z");
    let o = combine_forecasts_and_gates(&d, &[f], &[], None, &cfg(), t0());
    assert!(o.as_ref().map(|o| o.decision != CombinedDecision::Candidate).unwrap_or(true), "{:?}", o.map(|o| (o.decision, o.net_forecast)));
}
```

Bukti (output nyata):

```text
Ok((Candidate, 15))
```

- **Akar masalah:** Pemeriksaan waktu satu sisi. Umur sinyal memang tugas B-08 (belum mulai), tetapi kontrak gerbang tidak menyediakan data yang dibutuhkan B-08.
- **Dampak:** PASS dari Event Gate sebelum rilis berita bisa dipakai sesudahnya.
- **Usulan fix:** Wajibkan `fv.decision_time == decision_time` atau `max_age` di config; tambah `decision_time` ke `GateOutcome`.
- **Test yang dibutuhkan:** Forecast basi dan gerbang basi.

### AUD-P0-RESEARCH-07 — Loader gap profile menerima G = 0, label kuantil salah, dan data sesudah `recorded_at`

- **Status:** CONFIRMED · **Kategori:** CONFIGURATION_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/domain/src/config.rs:1490-1520`, `:1551-1560`, `:1616` · **Commit asal:** `a1b498e0`
- **Expected:** FR-RISK-19/OD-22e: G adalah kuantil 99% hasil kalibrasi, tidak pernah default 0, dan profil tidak boleh mengklaim data dari masa depannya.
- **Actual:** Dengan status `calibrated_exploratory_od22`: semua kuantil 0 diterima (G = 0); `quantile = "0.50"` diterima padahal `gap()` selalu mengembalikan p99; `data_period_end` 2027-06-30 diterima walau `recorded_at` 2026-12-21.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn gap_all_zero_must_be_rejected() {
    let z: String = GAP.lines().map(|l| if l.contains("_price = ") { format!("{} = \"0\"\n", l.split(" = ").next().unwrap()) } else { format!("{l}\n") }).collect();
    let r = load_gap_profile_v2_from_str(&z);
    assert!(r.is_err(), "G = {:?}", r.map(|c| c.instruments[0].cross_close.as_ref().unwrap().gap()));
}
#[test]
fn gap_quantile_label_must_match_p99() {
    let r = load_gap_profile_v2_from_str(&GAP.replace("quantile = \"0.99\"", "quantile = \"0.50\""));
    assert!(r.is_err(), "quantile 0.50 accepted while gap() still = p99");
}
#[test]
fn gap_data_period_after_recorded_at_must_be_rejected() {
    let r = load_gap_profile_v2_from_str(&GAP.replace("data_period_end = \"2026-12-18T22:00:00.000000Z\"", "data_period_end = \"2027-06-30T22:00:00.000000Z\""));
    assert!(r.is_err(), "profile claims data from after recorded_at");
}
```

Bukti (output nyata):

```text
G = Ok(0)
quantile 0.50 accepted while gap() still = p99
profile claims data from after recorded_at
```

- **Akar masalah:** Validasi per field saja, tanpa validasi antar-field.
- **Dampak:** File yang rusak bisa menghapus stres gap tanpa error. File di repo saat ini berisi nilai yang wajar (dicek).
- **Usulan fix:** Wajibkan `quantile == 0.99`, `max_price > 0` dan p99 > 0 untuk status calibrated, serta `data_period_end <= recorded_at`.
- **Test yang dibutuhkan:** Tiga test di atas; pertimbangkan juga `gap_price = "0"` di loader v1.

### AUD-P0-RESEARCH-08 — Data turnover/kuotasi yang hilang diabaikan atau diganti angka karangan

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/research/src/lib.rs:159`, `:192-193` · **Commit asal:** `c7ad96d3`
- **Expected:** ARCHITECTURE prinsip 7: data hilang dinyatakan eksplisit, bukan diisi default.
- **Actual:** (a) Dari 10 bar, 9 tanpa `value`: rata-rata dihitung dari 1 bar, lolos lantai likuiditas 5 miliar, dan `bars_considered` tetap 10. (b) Tanpa bid/ask, spread dicatat `Some(25)` bps seolah hasil observasi.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn one_observed_value_out_of_ten_must_not_pass_liquidity_floor() {
    let mut bars = series(None);
    bars[5].value = Some(dec!(50_000_000_000));
    let (o, d) = eval(&bars, t(DT), &[]);
    assert_ne!(o.research_decision, ResearchDecision::SignalCandidate, "avg={:?} window={:?}", d.avg_daily_value_idr.value, d.avg_daily_value_idr.window);
}
#[test]
fn missing_quotes_must_not_become_an_observed_spread() {
    let (_, d) = eval(&series(Some(dec!(50_000_000_000))), t(DT), &[]);
    assert_eq!(d.estimated_spread_bps.value, None);
}
```

Bukti (output nyata):

```text
avg=Some(50000000000) window=DataWindow { start_date: 2021-01-05, end_date: 2021-01-14, bars_considered: 10 }
  left: SignalCandidate
 right: SignalCandidate
  left: Some(25)
 right: None
```

- **Akar masalah:** `filter_map` membuang `None` tanpa batas minimum observasi. Fallback 25 bps adalah warisan legacy; test repo bahkan menguncinya dan `storage/src/lib.rs:1486` mewajibkan nilainya ada.
- **Dampak:** Saham tidak likuid bisa menjadi kandidat. Nilai spread 25 tidak dipakai Risk/SAKSI saat ini (hasil pencarian pemanggil), hanya disimpan.
- **Usulan fix:** Wajibkan jumlah observasi minimum dan simpan jumlahnya; spread tanpa kuotasi menjadi `None`.
- **Test yang dibutuhkan:** Dua test di atas.

### AUD-P0-RESEARCH-09 — Event exit diterapkan sebelum `issued_at`

- **Status:** CONFIRMED (sudah dicatat sebagai F-80 di laporan B-10, tetapi tidak ada di bug_finding.md dan belum diperbaiki) · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P1 (sebelum C-01)
- **Lokasi:** `crates/domain/src/exit_event.rs:233`; jalur nyata `crates/storage/src/exit_events.rs:122` · **Commit asal:** `df64e6f0`
- **Expected:** Event berlaku dari `issued_at` sampai `valid_until` (dokumentasi tipe itu sendiri).
- **Actual:** Hanya batas akhir yang diperiksa. Event yang diterima 1 hari sebelum terbit menjadi `Applied`, juga lewat `record_exit_event`.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn exit_event_before_issued_at_must_not_apply() {
    let st = ExitEventSequenceState { last_applied_seq: None, position: PositionState::Open };
    let d = validate_exit_event(&exit_ev(1, "2026-01-18T00:00:00Z", "2026-01-18T01:00:00Z"), &st, None, t("2026-01-17T00:00:00Z"));
    assert_ne!(d, ExitEventDisposition::Applied);
}
#[test]
    fn aud_event_received_before_issued_at() {
        let mut store = store_with_open_signal();
        let r = store.record_exit_event(&event(1), ts(-86_400)).unwrap();
        assert_ne!(r.disposition, ExitEventDisposition::Applied);
    }
```

Bukti (output nyata):

```text
  left: Applied
 right: Applied
```

- **Akar masalah:** Pemeriksaan masa berlaku satu sisi.
- **Dampak:** Look-ahead pada exit saat replay, atau jam mesin yang salah tidak terdeteksi.
- **Usulan fix:** Tambah penolakan `NotYetValid` bila `at < issued_at` (butuh migrasi CHECK `rejection_reason`).
- **Test yang dibutuhkan:** Batas tepat `at == issued_at` diterima, 1 mikrodetik sebelumnya ditolak.

### AUD-P0-RESEARCH-10 — Event exit diterapkan pada sinyal ABSTAIN yang tidak pernah punya posisi

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P1 (sebelum C-01)
- **Lokasi:** `crates/storage/src/exit_events.rs:52-85`, `:138-152` · **Commit asal:** `df64e6f0`
- **Expected:** FR-RESEARCH-22: event merujuk posisi yang sah.
- **Actual:** Posisi dianggap `Open` untuk semua `signal_id` yang dikenal dan belum punya baris ledger, termasuk `ABSTAIN_NO_SETUP`.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
    fn aud_abstain_signal_has_no_position_to_exit() {
        let mut store = store_with_open_signal();
        store.conn.execute("UPDATE evaluated_research_records SET research_decision='ABSTAIN_NO_SETUP', eligible_for_saksi_primary=0", []).unwrap();
        let r = store.record_exit_event(&event(1), ts(10)).unwrap();
        assert_ne!(r.disposition, ExitEventDisposition::Applied);
    }
```

Bukti (output nyata):

```text
  left: Applied
 right: Applied
```

- **Akar masalah:** Asumsi "sinyal dikenal = posisi terbuka" ditulis di komentar, tetapi tidak mengecek `research_decision`.
- **Dampak:** Ledger berisi exit "applied" untuk posisi yang tidak ada.
- **Usulan fix:** Hanya `SIGNAL_CANDIDATE` yang bisa punya posisi; selain itu tolak dan catat.
- **Test yang dibutuhkan:** ABSTAIN dan kandidat yang belum terisi.

### AUD-P0-RESEARCH-11 — `event_id` yang dipakai ulang menghasilkan error database dan tidak tercatat

- **Status:** CONFIRMED · **Kategori:** CONTRACT_VIOLATION · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/exit_events.rs:154-175`; `crates/domain/src/exit_event.rs:221-247` · **Commit asal:** `df64e6f0`
- **Expected:** FR-RESEARCH-22 dan komentar migrasi 0007: setiap event yang diterima tercatat di journal beserta keputusannya.
- **Actual:** Validator menjawab `Applied`, lalu INSERT gagal karena `UNIQUE(event_id)`; transaksi batal dan journal tetap 1 baris.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
    fn aud_reused_event_id_must_be_recorded_as_rejection() {
        let mut store = store_with_open_signal();
        store.record_exit_event(&event(1), ts(10)).unwrap();
        let mut two = event(2);
        two.event_id = "event-1".to_string();
        let r = store.record_exit_event(&two, ts(20));
        let n = store.load_exit_event_journal("signal-1").unwrap().len();
        assert!(r.is_ok() && n == 2, "journal rows={n}, result={r:?}");
    }
```

Bukti (output nyata):

```text
journal rows=1, result=Err(StorageError("UNIQUE constraint failed: exit_events.event_id"))
```

- **Akar masalah:** Keunikan `event_id` hanya ada di skema database, tidak diketahui validator murni.
- **Dampak:** Tidak ada penerapan ganda (database menolak), tetapi jejak audit hilang.
- **Usulan fix:** Cek `event_id` sebelum memutuskan dan catat sebagai penolakan.
- **Test yang dibutuhkan:** ID sama dengan seq lain, dan ID sama dengan sinyal lain.

### AUD-P0-RESEARCH-12 — Setelah satu event kedaluwarsa, nomor urut berikutnya selalu ditolak

- **Status:** SUSPECTED (perilaku terbukti; bug atau bukan tergantung aturan penomoran penerbit yang belum ditulis) · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/domain/src/exit_event.rs:239` · **Commit asal:** `df64e6f0`
- **Expected:** Penerbit yang menaikkan `seq` di setiap penerbitan tetap bisa menutup posisi.
- **Actual:** seq 1 kedaluwarsa ditolak; seq 2 yang masih berlaku ditolak `OutOfSequence { expected: 1 }`. Jalan keluarnya hanya menerbitkan event baru dengan seq 1 lagi.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn exit_event_after_expired_seq_must_not_be_stuck() {
    let st = ExitEventSequenceState { last_applied_seq: None, position: PositionState::Open };
    let at = t("2026-01-18T05:00:00Z");
    assert_eq!(validate_exit_event(&exit_ev(1, "2026-01-18T00:00:00Z", "2026-01-18T01:00:00Z"), &st, None, at), ExitEventDisposition::Rejected(ExitEventRejection::Expired));
    assert_eq!(validate_exit_event(&exit_ev(2, "2026-01-18T04:00:00Z", "2026-01-18T06:00:00Z"), &st, None, at), ExitEventDisposition::Applied);
}
```

Bukti (output nyata):

```text
  left: Rejected(OutOfSequence { expected: 1, actual: 2 })
 right: Applied
```

- **Akar masalah:** Urutan dihitung dari event yang DITERAPKAN, sedangkan kontrak tidak mengatakan penerbit harus memakai ulang nomor.
- **Dampak:** Exit strategi bisa macet sampai SL/timeout.
- **Usulan fix:** Owner/C-01 menetapkan aturan penomoran secara tertulis, lalu dikunci dengan test.
- **Test yang dibutuhkan:** Skenario kedaluwarsa lalu event baru.

### AUD-P0-RESEARCH-13 — `market-clock-status` memberi OPEN untuk hari tanpa jam sesi, dengan tanggal UTC

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/domain/src/calendar.rs:379-403` · **Commit asal:** `2301534a`
- **Expected:** FR-EVENT-01/08: tanpa jam sesi, status saat itu tidak diketahui.
- **Actual:** Kalender yang sama memberi `None` lewat `evaluate_market_clock_at`, tetapi `OPEN` lewat inventaris pada 20:00Z (03:00 WIB hari berikutnya).

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn inventory_open_without_sessions_must_not_be_open() {
    let c = vec![cal("IDX", "2026-12-21", vec![])];
    let at = t("2026-12-21T20:00:00Z"); // 03:00 WIB next day
    let v = VenueId::new("IDX").unwrap();
    assert_eq!(evaluate_market_clock_at(&v, at, &c).availability, None);
    let inv = evaluate_all_registered_venues(&[v], at, &c);
    assert_ne!(inv[0].assessment.availability, Some(Availability::Open), "{:?}", inv[0]);
}
```

Bukti (output nyata):

```text
evaluation_mode: "day_level_calendar", assessment: MarketClockAssessment { availability: Some(Open), calendar_status: "open_trading_day", ... }
```

- **Akar masalah:** Fallback tingkat hari dipakai untuk pertanyaan tingkat jam, dan tanggal lokal venue tidak dihitung.
- **Dampak:** Hanya CLI status. Kalender IDX bawaan berakhir 2021-12-31 dan `recorded_at`-nya waktu migrasi, jadi saat ini hasilnya `deferred`, bukan OPEN.
- **Usulan fix:** Laporkan sebagai status harian terpisah, bukan `availability` pada satu waktu.
- **Test yang dibutuhkan:** Kalender harian pada jam malam lokal.

### AUD-P0-RESEARCH-14 — Panic bila `venue_id` lebih dari 116 karakter

- **Status:** CONFIRMED · **Kategori:** RUNTIME_BUG · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `crates/domain/src/calendar.rs:389-390` · **Commit asal:** `2301534a`
- **Expected:** `VenueId` sah sampai 128 karakter tidak boleh membuat panic.
- **Actual:** Prefix `venue-probe:` (12 karakter) membuat `ListingId` melewati 128, lalu `.expect()` panic.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn inventory_long_venue_id_must_not_panic() {
    let v = VenueId::new(&"A".repeat(120)).unwrap();
    let _ = evaluate_all_registered_venues(&[v], t("2026-12-21T20:00:00Z"), &[]);
}
```

Bukti (output nyata):

```text
panicked at crates/domain/src/calendar.rs:390:72: valid listing: InvalidIdentifier { kind: "listing_id", ... }
```

- **Akar masalah:** `expect` pada nilai yang berasal dari database.
- **Dampak:** CLI status mati; venue lain ikut tidak dilaporkan. Tidak ada venue sepanjang itu sekarang.
- **Usulan fix:** Buat evaluasi harian yang tidak butuh `ListingId`.
- **Test yang dibutuhkan:** Venue 128 karakter.

### AUD-P0-RESEARCH-15 — Sesi rusak: hasil tergantung urutan, dan jam terbalik dianggap CLOSED sah

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/domain/src/calendar.rs:311-345` · **Commit asal:** `eed3b03d`/`2301534a`
- **Expected:** Sesi yang tidak sah membuat hari itu `deferred_no_provider` (dokumentasi fungsi).
- **Actual:** Sesi sah di depan sesi rusak menghasilkan OPEN, urutan sebaliknya `None`. Sesi 22:00–05:00 selalu CLOSED tanpa peringatan.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn invalid_session_result_must_not_depend_on_order() {
    let v = VenueId::new("X").unwrap();
    let at = t("2026-12-21T10:00:00Z");
    let a = evaluate_market_clock_at(&v, at, &[cal("X", "2026-12-21", vec![("09:00", "12:00"), ("bad", "12:00")])]).availability;
    let b = evaluate_market_clock_at(&v, at, &[cal("X", "2026-12-21", vec![("bad", "12:00"), ("09:00", "12:00")])]).availability;
    assert_eq!(a, b);
}
#[test]
fn inverted_session_must_be_deferred() {
    let v = VenueId::new("X").unwrap();
    let r = evaluate_market_clock_at(&v, t("2026-12-21T23:00:00Z"), &[cal("X", "2026-12-21", vec![("22:00", "05:00")])]);
    assert_eq!(r.availability, None, "{:?}", r.reason);
}
```

Bukti (output nyata):

```text
  left: Some(Open)
 right: None
assertion failed: Some("2026-12-21 23:00:00 UTC outside provider trade_sessions (...)")
  left: Some(Closed)
 right: None
```

- **Akar masalah:** Loop mengembalikan hasil sebelum semua sesi divalidasi; `open > close` tidak diperiksa.
- **Dampak:** Data kalender rusak tersamar. Parser Exness memecah sesi per hari, jadi jalur Exness normal tidak kena.
- **Usulan fix:** Validasi semua sesi dulu, baru evaluasi; tolak `open > close`.
- **Test yang dibutuhkan:** Dua test di atas.

### AUD-P0-RESEARCH-16 — Batas akhir gap profile inklusif, ARCHITECTURE menulis eksklusif

- **Status:** CONFIRMED · **Kategori:** CONTRACT_VIOLATION · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `crates/domain/src/config.rs:1420`, `crates/domain/src/decision.rs:605` · **Commit asal:** `a1b498e0` (v2)
- **Expected:** ARCHITECTURE 10.3: `valid_from ≤ waktu keputusan < valid_until`.
- **Actual:** Tepat pada `valid_to` profil masih dipakai (`>` bukan `>=`), di v1 dan v2.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn gap_valid_to_is_exclusive_per_architecture_10_3() {
    let c = load_gap_profile_v2_from_str(GAP).unwrap();
    assert!(c.entry_for("EURUSD", c.valid_to).is_none());
}
```

Bukti (output nyata):

```text
assertion failed: c.entry_for("EURUSD", c.valid_to).is_none()
```

- **Akar masalah:** Komentar kode menulis `[valid_from, valid_to]`, tidak disamakan dengan dokumen.
- **Dampak:** Satu instan saja; dua versi profil bisa sama-sama sah di titik sambung.
- **Usulan fix:** Samakan kode dan dokumen.
- **Test yang dibutuhkan:** Test batas tepat.

### AUD-P0-RESEARCH-17 — Noise float ter-commit di gap profile hasil kalibrasi (USDCAD)

- **Status:** CONFIRMED (penyebab: SUSPECTED terkait P0A-03-F1) · **Kategori:** DATA_QUALITY_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `config/gap_profile.exness_fx_h1_v0_1.toml:113` · **Commit asal:** `a1b498e0`
- **Expected:** Harga USDCAD punya 5 digit (`point_digits = 5`).
- **Actual:** `p50_price = "0.0000100000000002"`. Loader tidak memeriksa grid point.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn gap_price_must_be_on_point_grid() {
    let c = load_gap_profile_v2_from_str(GAP).unwrap();
    for i in &c.instruments { for q in [&i.intra_session, &i.cross_close].into_iter().flatten() {
        for p in [q.p50_price, q.p95_price, q.p99_price, q.max_price] {
            assert!(p.normalize().scale() <= i.point_digits, "{} {p}", i.canonical_instrument);
        } } }
}
```

Bukti (output nyata):

```text
USDCAD 0.0000100000000002
```

- **Akar masalah:** Teks harga provider membawa noise float; gejalanya sama dengan P0A-03-F1 (Open), tetapi hubungannya belum saya buktikan.
- **Dampak:** p50 tidak dipakai untuk keputusan; semua p95/p99/max di file ini bersih. Tanda bahwa data sumber kalibrasi memuat noise.
- **Usulan fix:** Setelah P0A-03-F1 diperbaiki, kalibrasi ulang dengan versi baru; loader menolak skala > `point_digits`.
- **Test yang dibutuhkan:** Test grid di atas.

### AUD-P0-RESEARCH-18 — Nilai config tidak masuk akal diterima

- **Status:** CONFIRMED (perilaku; batas angkanya belum ditetapkan dokumen, OD-03) · **Kategori:** CONFIGURATION_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/domain/src/config.rs:1222`, `:1237`, `:594`, `:452`; `crates/research/src/forecast.rs:112` · **Commit asal:** `a1b498e0`, `c155b768`
- **Expected:** Loader menolak nilai yang jelas salah ketik.
- **Actual:** Risiko per trade 100%, hard daily loss 100%, leverage efektif 1.000.000, timezone `Mars/Phobos`, dan pengali regime 1000 semuanya diterima; versi rules tetap `v0.2`.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn absurd_risk_rules_must_be_rejected() {
    let r = load_tier1_master_rules_v2_from_str(&RULES
        .replace("max_trade_risk_pct = \"0.01\"", "max_trade_risk_pct = \"1\"")
        .replace("hard_daily_loss_pct = \"0.05\"", "hard_daily_loss_pct = \"1\"")
        .replace("max_effective_leverage = \"10.0\"", "max_effective_leverage = \"1000000\""));
    assert!(r.is_err(), "{:?}", r.map(|x| (x.version, x.max_trade_risk_pct, x.hard_daily_loss_pct, x.max_effective_leverage)));
}
#[test]
fn unknown_timezone_must_be_rejected() {
    let r = load_market_profile_spec_from_str(&PROFILE.replace("Asia/Jakarta", "Mars/Phobos"));
    assert!(r.is_err(), "{:?}", r.map(|x| x.session_timezone));
}
#[test]
fn absurd_regime_multiplier_must_be_rejected() {
    let d = [fd("ewmac", "trend_following", dec!(20))];
    let r = RegimeSizingContext { regime_label: "x".into(), size_multiplier: dec!(1000) };
    let o = combine_forecasts_and_gates(&d, &[fv("ewmac", "trend_following", dec!(15))], &[], Some(r), &cfg(), t0());
    assert!(o.is_err(), "{:?}", o.map(|o| o.regime_sizing));
}
```

Bukti (output nyata):

```text
Ok(("master-rules-tier1-exploratory-v0.2", 1, 1, 1000000))
Ok("Mars/Phobos")
Ok(Some(RegimeSizingContext { regime_label: "x", size_multiplier: 1000 }))
```

- **Akar masalah:** Validasi hanya `> 0` atau `(0, 1]`; timezone hanya dicek tidak kosong.
- **Dampak:** Salah ketik satu nol tidak tertangkap. SHA-256 tetap berubah, jadi masih bisa diaudit.
- **Usulan fix:** Tambah batas atas kewajaran (angka dari owner) dan daftar timezone yang dikenal.
- **Test yang dibutuhkan:** Test per field.

### AUD-P0-RESEARCH-19 — Deserialisasi melewati validasi tipe identitas dan `BarPeriod`

- **Status:** CONFIRMED · **Kategori:** SERIALIZATION_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/domain/src/identity.rs:66,117,148,176`; `crates/domain/src/observation.rs` (`BarPeriod`) · **Commit asal:** `eb091368`
- **Expected:** Tipe yang hanya bisa dibuat lewat `new()` tervalidasi juga tervalidasi saat dibaca dari JSON.
- **Actual:** `ListingId` kosong dan `BarPeriod { count: 0 }` lolos lewat serde.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn deserialized_ids_must_be_validated() {
    assert!(serde_json::from_str::<ListingId>("\"\"").is_err(), "empty ListingId");
}
#[test]
fn deserialized_bar_period_must_be_validated() {
    assert!(serde_json::from_str::<BarPeriod>("{\"unit\":\"minute\",\"count\":0}").is_err());
}
```

Bukti (output nyata):

```text
empty ListingId
assertion failed: serde_json::from_str::<BarPeriod>("{\"unit\":\"minute\",\"count\":0}").is_err()
```

- **Akar masalah:** `#[derive(Deserialize)]` transparan mengisi field privat langsung.
- **Dampak:** Payload rusak dari database/API nanti dianggap sah.
- **Usulan fix:** `#[serde(try_from = "String")]` dan validasi untuk `BarPeriod`.
- **Test yang dibutuhkan:** Round-trip dan penolakan per tipe.

### AUD-P0-RESEARCH-20 — Dua enum `ExitKind` dengan teks berbeda

- **Status:** CONFIRMED · **Kategori:** CONTRACT_VIOLATION · **Severity:** Low · **Prioritas:** P2 (sebelum B-02)
- **Lokasi:** `crates/domain/src/decision.rs:518`, `crates/research/src/strategy.rs:22` · **Commit asal:** `2872c308` (domain)
- **Expected:** ARCHITECTURE 9.2: jenis exit adalah `tp_sl` atau `signal_reversal`.
- **Actual:** Research memakai `tp_sl`, domain/Risk memakai `fixed_target`; tidak ada konversi, dan teks `tp_sl` gagal dibaca tipe domain.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn exit_kind_text_matches_architecture() {
    assert!(serde_json::from_str::<ExitKind>("\"tp_sl\"").is_ok(), "domain text = {}", ExitKind::FixedTarget.as_str());
}
```

Bukti (output nyata):

```text
domain text = fixed_target
```

- **Akar masalah:** Tipe kontrak bersama dibuat dua kali (ARCHITECTURE 4.2: milik `domain`).
- **Dampak:** Penyambungan strategi ke Risk perlu tebakan manual.
- **Usulan fix:** Satu enum di `domain`, dipakai `research`.
- **Test yang dibutuhkan:** Round-trip teks antar-crate.

### AUD-P0-RESEARCH-21 — Job dengan nama instrumen kosong lolos untuk tim ber-scope `*`

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P2 (bersama P0B-11)
- **Lokasi:** `crates/domain/src/team.rs:338-347` · **Commit asal:** `a0937636`, fix P0B-02-A1
- **Expected:** Job wajib menyebut instrumen (alasan fix P0B-02-A1).
- **Actual:** `instruments: ["  "]` dengan `allowed_instruments: ["*"]` menghasilkan `Admitted`.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn admission_blank_instrument_with_wildcard_must_be_rejected() {
    let team = TeamRecord { team_id: "a".into(), role: TeamRole::ResearchTeam, market_class: MarketClass::Forex,
        allowed_venues: vec!["E".into()], allowed_instruments: vec!["*".into()], permissions: vec![TeamPermission::RunResearch],
        lifecycle: TeamLifecycle::Active, rules_version: "r".into(), max_concurrent_jobs: 1, last_heartbeat_at: None,
        registered_at: t("2026-01-01T00:00:00Z"), updated_at: t("2026-01-01T00:00:00Z") };
    let req = ResearchJobAdmissionRequest { team_id: "a".into(), market_class: MarketClass::Forex, venue_id: "E".into(),
        instruments: vec!["  ".into()], required_permission: TeamPermission::RunResearch, bypass_event_or_risk: false,
        invocation_mode: InvocationMode::Controller, requester: "x".into() };
    assert_ne!(validate_job_admission(Some(&team), 0, &req), JobAdmissionDecision::Admitted);
    let _ = dec!(1);
}
```

Bukti (output nyata):

```text
  left: Admitted
 right: Admitted
```

- **Akar masalah:** Fix P0B-02-A1 hanya memeriksa list kosong.
- **Dampak:** Celah kecil; gerbang ini juga belum dipanggil di jalur nyata (P0B-02-A2, Open).
- **Usulan fix:** Tolak nama kosong sebelum cek `*`.
- **Test yang dibutuhkan:** Test di atas.

### AUD-P0-RESEARCH-22 — Dua bar pada tanggal yang sama membuat hasil tergantung urutan input

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `crates/research/src/lib.rs:275` · **Commit asal:** `8395b24c`
- **Expected:** Input yang sama menghasilkan output yang sama tanpa melihat urutan.
- **Actual:** Entry/SL berubah dari 35.300/34.575 menjadi 35.000/34.275 hanya karena urutan dibalik; bar ganda juga dihitung dua kali ke minimum 10 bar.

Reproduksi (helper ada di Lampiran A):

```rust
#[test]
fn duplicate_date_input_order_must_not_change_result() {
    let mut a = series(Some(dec!(50_000_000_000)));
    let mut dup = a[10].clone(); dup.close = dec!(35_500); // second revision, same date
    a.push(dup);
    let mut b = a.clone(); b.reverse();
    let (x, y) = (eval(&a, t(DT), &[]).0, eval(&b, t(DT), &[]).0);
    assert_eq!(x.candidate.map(|c| (c.entry_price, c.stop_loss)), y.candidate.map(|c| (c.entry_price, c.stop_loss)));
}
```

Bukti (output nyata):

```text
  left: Some((35300, 34575))
 right: Some((35000, 34275))
```

- **Akar masalah:** Sort hanya memakai `trade_date`, tanpa deteksi duplikat.
- **Dampak:** Tidak bisa terjadi dari database sekarang: primary key `(source_product, trade_date, venue_segment, symbol)` mencegahnya. Akan relevan bila koreksi disimpan sebagai record baru (ARCHITECTURE 7.6).
- **Usulan fix:** Tolak duplikat (fail-closed) atau pilih revisi secara eksplisit.
- **Test yang dibutuhkan:** Test di atas.

## 6. Tabel mutasi

20 mutasi, masing-masing dikembalikan sesudahnya. Kolom "domain+research" = test kedua crate itu; kolom "test hilir" = mutan yang lolos diuji lagi di crate lain (— = tidak diuji lagi). Mutan yang lolos adalah celah test, bukan bug.

| # | Mutasi | File | domain+research | Test hilir | Test yang dibutuhkan |
|---|---|---|---|---|---|
| M01 | dua gerbang REDUCE: `*=` jadi `=` | `forecast.rs` | SURVIVED | — | test dengan 2 REDUCE |
| M02 | REDUCE dengan multiplier > 1 diterima | `forecast.rs` | SURVIVED | — | multiplier 1,5 ditolak |
| M03 | cek gerbang duplikat dihapus | `forecast.rs` | SURVIVED | — | outcome ganda ditolak |
| M04 | cek `rule_id` vs deklarasi dihapus | `forecast.rs` | SURVIVED | — | rule_id beda ditolak |
| M05 | cek keluarga forecast vs deklarasi dihapus | `forecast.rs` | SURVIVED | — | keluarga beda ditolak |
| M06 | validasi regime dihapus | `forecast.rs` | SURVIVED | — | label kosong / multiplier 0 ditolak |
| M07 | penolakan forecast masa depan dihapus | `forecast.rs` | KILLED | — | — |
| M08 | kalender dengan `recorded_at` masa depan dipakai | `calendar.rs` | KILLED | — | — |
| M09 | `valid_to` kalender jadi eksklusif | `calendar.rs` | KILLED | — | — |
| M10 | hari OPEN tanpa sesi tidak lagi `deferred` (jatuh ke CLOSED) | `calendar.rs` | SURVIVED | SURVIVED (risk-event, data, storage, saksi-stats) | OPEN tanpa sesi menjadi `None` |
| M11 | sesi non-UTC dibaca sebagai UTC | `calendar.rs` | SURVIVED | SURVIVED (risk-event, data, storage, saksi-stats) | sesi `Asia/Jakarta` menjadi `None` |
| M12 | instrumen ganda di gap profile v2 diterima | `config.rs` | SURVIVED | SURVIVED (risk-event, data, storage, saksi-stats) | instrumen ganda ditolak |
| M13 | batas currency dan instrument tertukar di rules v2 | `config.rs` | SURVIVED | SURVIVED (risk-event, data, storage, saksi-stats) | assert SEMUA field rules v2 |
| M14 | headwind berat IHSG diabaikan | `research/lib.rs` | SURVIVED | SURVIVED (worker t0_17) | IHSG 4% di bawah SMA menjadi ABSTAIN |
| M15 | lantai likuiditas diabaikan | `research/lib.rs` | SURVIVED | SURVIVED (worker t0_17) | avg 1 miliar menjadi ABSTAIN |
| M16 | batas pullback 8% jadi 80% | `research/lib.rs` | SURVIVED | SURVIVED (worker t0_17) | pullback 8,1% menjadi ABSTAIN |
| M17 | kedaluwarsa `>` jadi `>=` | `exit_event.rs` | KILLED | — | — |
| M18 | swap long/short tertukar | `decision.rs` | KILLED | — | — |
| M19 | HALT/MAINTENANCE dijadwalkan `Run` | `team.rs` | SURVIVED | — | tiap varian Availability |
| M20 | regime IHSG memakai bar 30 hari ke depan (look-ahead) | `research/lib.rs` | SURVIVED | SURVIVED (worker t0_17) | bar indeks masa depan diabaikan |

15 dari 20 lolos di domain+research; tidak ada yang tertangkap test hilir yang dijalankan. M01–M06 dan M19 hanya diuji di crate-nya sendiri. M10 lolos tetapi hasilnya CLOSED, jadi tetap tertutup; M11, M13, dan M20 paling berbahaya.

## 7. Kepatuhan PRD

| FR | Status | File / catatan |
|---|---|---|
| FR-RESEARCH-01 | Sebagian | `identity.rs`; registry berversi = A-09, belum mulai |
| FR-RESEARCH-02, 16, 17 | Tidak | B-03 belum mulai; Top Mover hanya konteks (`context_only`) di `research/lib.rs` |
| FR-RESEARCH-04 | Sebagian | Keputusan pada bar `decision_date`; temuan 01 |
| FR-RESEARCH-05 | Sebagian | `StrategySpec` hanya id, versi, exit, keluarga, kebutuhan data; B-01/B-02 belum mulai |
| FR-RESEARCH-06 | Ada | Bukti dua sisi, tanpa label probabilitas |
| FR-RESEARCH-07 | Sebagian | Belum ada asal instrumen, leg, sesi, kelas event |
| FR-RESEARCH-09 | Sebagian | ABSTAIN beralasan ada; di penggabung forecast, data kurang tidak dibedakan (03) |
| FR-RESEARCH-10 | Tidak | B-08 belum mulai |
| FR-RESEARCH-21 | Sebagian | `research/forecast.rs`; temuan 03–06; belum dipanggil jalur nyata |
| FR-RESEARCH-22 | Sebagian | `exit_event.rs`, `storage/exit_events.rs`; temuan 09–12 |
| FR-RESEARCH-23 | Tidak | Belum mulai (ROADMAP) |
| FR-EVENT-01 | Sebagian | `calendar.rs`; kalender crypto belum ada (A-10); temuan 13, 15 |
| FR-EVENT-02, 03, 05 | Sebagian/tidak | Di luar domain ini (B-05); hanya loader ambang shock yang diaudit |
| FR-EVENT-04, 06 | Tidak | P1 |
| FR-EVENT-07 | Sebagian | Kalender perdagangan ada; temuan 02; kalender ekonomi OD-06 |
| FR-EVENT-08 | Ada | Tanpa kalender menjadi `None` + `deferred_no_provider`, tidak pernah OPEN |
| FR-EVENT-09 | Tidak | Belum mulai; `WARM_UP` belum ada di enum |
| FR-BOT-04 | Sebagian | `team.rs`; belum dipanggil jalur nyata (P0B-02-A2); temuan 21 |

## 8. Kepatuhan ARCHITECTURE

- **Bab 1 dan 4.3:** patuh. `domain` tanpa crate AIGES lain; `research` hanya bergantung pada `domain`; tidak ada jam sistem atau Tokio di keduanya. Prinsip 7 (tidak mengarang data) dilanggar oleh temuan 08.
- **Bab 3:** `ResearchReport` dan `DiscoverySnapshot` belum ada (task belum mulai).
- **Bab 4.2:** sebagian. Loader `domain` membaca file (ADR-032), dan `ExitKind` ganda (20). `Clock` adalah trait saja, patuh.
- **Bab 7:** identitas, semantik harga, `Missing`/`NotApplicable`, dan tipe desimal patuh. 7.5 dilanggar temuan 01. `WARM_UP` di 7.3 belum ada (terdaftar belum mulai).
- **Bab 9:** trait dan registry ada. `ResearchOutput` belum memuat forecast per keluarga dan hasil gerbang (menunggu B-02).
- **Bab 10.3:** batas masa berlaku gap berbeda (16).
- **Arah long/short:** `Direction`, biaya, dan swap simetris; match lengkap tanpa `_`. Hanya strategi legacy yang long-only.
- **Hash config:** stabil terhadap CRLF dan spasi akhir; field tak dikenal ditolak di semua loader (`deny_unknown_fields`).

## 9. Perbaikan yang dibutuhkan

1. **Sekarang (P1):** 01 look-ahead, 02 config libur, 07 validasi gap profile.
2. **Sebelum B-02 memakai penggabung forecast:** 03, 04, 05, 06, 20, ditambah test untuk M01–M06.
3. **Sebelum C-01 memakai event exit:** 09, 10, 11, dan keputusan tertulis untuk 12.
4. **Bersama P0B-11:** 21 dan test M19.
5. **Berikutnya:** 08, 13, 15, 17, 18, 19; lalu 14, 16, 22.
6. **Test lebih dulu:** M11, M13, M14–M16, M20.
7. Catat 09 (F-80) di `bug_finding.md`.

## 10. Verdict domain: PASS WITH LIMITATIONS

Inti yang diklaim memang ada dan teruji: satu keluarga satu suara, urutan gerbang, kalender tanpa default OPEN, idempotensi event exit, dan loader berversi ber-hash. Tidak ada temuan Critical.

Batasannya: satu look-ahead High yang masih laten (belum ada bar harian dengan `available_at`), dan beberapa celah fail-open di kontrak yang belum tersambung ke jalur nyata. Domain ini **tidak boleh dianggap siap** untuk B-02 atau C-01 sebelum butir 1–3 di Bab 9 selesai.

## Lampiran A — helper test reproduksi

Taruh sebagai `crates/domain/tests/aud_research.rs`:

```rust
use aiges_domain::*;
use aiges_domain::config::{load_gap_profile_v2_from_str, load_tier1_master_rules_v2_from_str};
use chrono::NaiveDate;
use rust_decimal_macros::dec;

fn t(s: &str) -> chrono::DateTime<chrono::Utc> { utc_from_text(s).unwrap() }
const HOL: &str = include_str!("../../../config/venue_holidays.exness_fx_v0_1.toml");
const GAP: &str = include_str!("../../../config/gap_profile.exness_fx_h1_v0_1.toml");
const RULES: &str = include_str!("../../../config/master_rules.tier1_exploratory_v0_2.toml");
const PROFILE: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

fn cal(venue: &str, date: &str, sessions: Vec<(&str, &str)>) -> VenueCalendar {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
    VenueCalendar {
        calendar_id: "c1".into(), venue_id: VenueId::new(venue).unwrap(), calendar_version: "v1".into(),
        source: "s".into(), source_status: "s".into(), valid_from: d, valid_to: d,
        recorded_at: t("2020-01-01T00:00:00Z"),
        days: vec![VenueCalendarDay { calendar_date: d, availability: Availability::Open, note: None,
            sessions: sessions.into_iter().enumerate().map(|(i, (o, c))| VenueCalendarSession {
                sequence: i as u32 + 1, open_time_local: o.into(), close_time_local: c.into(), timezone: "UTC".into() }).collect() }],
    }
}
fn exit_ev(seq: u64, from: &str, to: &str) -> ExitEvent { ExitEvent::new(format!("e{seq}"), "s", seq, t(from), t(to), "r") }
```

Taruh sebagai `crates/research/tests/aud_research.rs`:

```rust
use aiges_domain::*;
use aiges_research::*;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal_macros::dec;

const CFG: &str = include_str!("../../../config/forecast_combination.exploratory_v0_1.toml");
const PROFILE: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");
fn cfg() -> ForecastCombinationConfig { load_forecast_combination_config_from_str(CFG).unwrap() }
fn t(s: &str) -> DateTime<Utc> { utc_from_text(s).unwrap() }
fn t0() -> DateTime<Utc> { t("2026-12-20T12:00:00Z") }
fn fd(id: &str, fam: &str, lim: Decimal) -> SourceDeclaration {
    SourceDeclaration { id: id.into(), version: "1".into(), family: fam.into(),
        output: SourceOutputContract::Forecast { definition: "d".into(), scale_min: -lim, scale_max: lim } }
}
fn fv(id: &str, fam: &str, v: Decimal) -> ForecastValue { ForecastValue { source_id: id.into(), family: fam.into(), value: v, decision_time: t0() } }
fn lid() -> ListingId { ListingId::new("bei:IDX:BBCA:MB").unwrap() }
fn bar(date: NaiveDate, close: Decimal, value: Option<Decimal>) -> DailyBar {
    DailyBar { listing_id: lid(), symbol: Symbol::new("BBCA").unwrap(), isin: None, segment: VenueSegment::new("MB").unwrap(),
        trade_date: date, prev_close: Some(close), open: None, high: Some(close + dec!(300)), low: Some(close - dec!(300)), close,
        change: None, volume: Some(1), value, frequency: Some(1), offer: None, offer_volume: None, bid: None, bid_volume: None, remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted, availability: None, availability_note: None, data_quality: DataQuality::Fresh,
        source_product: "t".into(), source_file: "t".into(), timestamps: TimestampSet::received(t("2021-01-01T00:00:00Z")) }
}
fn series(value: Option<Decimal>) -> Vec<DailyBar> {
    let base = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
    [33000, 33000, 33200, 33500, 34000, 34500, 35000, 35500, 36000, 35600, 35000].iter().enumerate()
        .map(|(i, c)| bar(base + Duration::days(i as i64), Decimal::from(*c), value)).collect()
}
fn eval(bars: &[DailyBar], dt: DateTime<Utc>, ihsg: &[IndexBar]) -> (ResearchOutput, DerivedMarketMetrics) {
    let dd = NaiveDate::from_ymd_opt(2021, 1, 14).unwrap();
    let spec = load_market_profile_spec_from_str(PROFILE).unwrap();
    let sym = Symbol::new("BBCA").unwrap();
    let m = derive_market_profile(&spec, lid(), sym.clone(), None, bars, dd, false, dt);
    let ctx = build_market_context(dd, dt, ihsg, bars);
    let seg = VenueSegment::new("MB").unwrap();
    let o = evaluate_strategy(BASELINE_PATTERN_ID, &ResearchContext { ticker: &sym, isin: None, board: &seg, bars_all: bars, decision_date: dd,
        profile: &m.profile, derived: &m.derived, market_context: &ctx }).unwrap();
    (o, m.derived)
}
const DT: &str = "2021-01-14T10:00:00Z";
```

Taruh sebagai `crates/data/tests/aud_research.rs`:

```rust
use aiges_data::recorder::*;
use aiges_domain::*;
const HOL: &str = include_str!("../../../config/venue_holidays.exness_fx_v0_1.toml");
```

Test `aud_*` untuk storage ditaruh di dalam `mod tests` pada `crates/storage/src/exit_events.rs` (memakai helper yang sudah ada di sana).
