# Audit P0 — Domain DATA

Baseline `main` `4d2156c`. Worktree `<audit>/wt-DATA`, sudah dikembalikan bersih. Semua hasil test dan mutasi di laporan ini dijalankan di `CARGO_TARGET_DIR=<audit>/t-DATA` (terisolasi). Tidak ada panggilan ke broker.

## 1. Komponen yang diaudit

- Dibaca penuh: `crates/data/src/` `adapter.rs`, `pipeline.rs`, `validator.rs`, `recorder.rs`, `synthetic.rs`, `providers/exness/*`, `providers/binance/*`.
- Dibaca ringan (regresi legacy): `bei_*.rs`.
- Pemanggil nyata: `apps/worker/src/runner.rs` (backfill Exness), `binance_job.rs`, `crates/storage/src/intraday.rs`; sebagian `exness_ws.rs`, `recorder_runner.rs`, `aiges-gapcal.rs`.

## 2. Laporan lama yang diverifikasi

| Klaim | Hasil |
|---|---|
| `P0A-03-F1`: `arbitrary_precision` membuat noise tersimpan | **Terkonfirmasi, tapi penjelasannya kurang lengkap.** Noise sudah ada di DB A-06; lihat temuan 01 |
| P0A-03 §8: normalisasi akan "memulihkan digest `c696b8a6…`" | **Ditolak** (bukti kuat, bukan pengujian pada data asli) |
| `AUD-2212-1` Fixed | Terkonfirmasi untuk jalur live BTCUSD/ETHUSD; jalur tanpa kategori masih meloloskan `XAUUSD` (temuan 10) |
| `P0A-03-A1` (livelock limiter) Fixed | Terkonfirmasi, test lulus |
| `P0A-01-F1`, `P0A-10-A2` (parser tick) Fixed | Terkonfirmasi, test lulus dan M13 tertangkap. Notasi eksponen ditolak (fail-closed) |
| F-45, F-46, F-32 Fixed | Terkonfirmasi lewat test server lokal |
| F-34 Fixed (tanpa jam/libur hardcode) | **Sebagian.** Benar di `recorder.rs`; aturan Sabtu/25 Des/1 Jan masih hardcode di adapter Exness (temuan 05) |
| P0A-03: checksum arsip selalu diverifikasi sebelum dipakai | Benar di kode, tapi pemanggilannya tidak dijaga test (M6 lolos) |
| P0A-03: bar berjalan tidak disimpan | Benar untuk Binance saja; Exness tidak (temuan 02) |
| `P0A-03-F2`: 401/1001 gagal dengan `auth_1001_retries=0` | **Tak terverifikasi.** Test menunjukkan retry terpicu untuk body `{"code":1001}`; penyebab insiden live tidak bisa direproduksi offline |
| Angka live (0× 429, jumlah bar, 23.707 tick, ukuran `.atks`) | Tak terverifikasi (butuh akun/DB lokal owner) |

## 3. Bukti test

| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-data --locked` (kode asli) | 54 passed, 0 failed |
| `cargo test -p aiges-worker --locked --lib --test a06_exness_backfill` (kode asli) | 28 + 3 passed, 0 failed |
| PoC `aud_p0_data.rs` | 17 test: 14 gagal (perilaku salah), 3 lulus (informasi) |
| PoC `aud_p0_data_jobs.rs` | 4 test, 4 gagal |
| PoC di `client.rs` | 2 test, 2 gagal |

**Tidak dibuktikan:** bentuk teks angka REST Exness yang sebenarnya; apakah API Exness mengirim candle berjalan; isi DB A-06; perilaku saat 429/418 nyata; test workspace penuh, clippy, dan fmt (tugas koordinator).

## 4. PoC / runtime

File PoC lengkap: `<audit>/scratch-DATA/poc/` (`aud_p0_data.rs` → `crates/data/tests/`, `aud_p0_data_jobs.rs` → `apps/worker/tests/`). Helper bersama untuk test `d*`:

```rust
use std::collections::HashSet;
use std::str::FromStr;
use aiges_data::providers::binance::*;
use aiges_data::providers::exness::*;
use aiges_data::recorder::{parse_price_text_to_points, LiveTick, PreSignalTickBuffer};
use aiges_data::{HistoricalRequest, MarketDataAdapter};
use aiges_domain::*;
use serde_json::Value;

fn candle(t: &str, bid: &str, ask: &str, vol: &str) -> String {
    format!(r#"{{"time":"{t}","bid":{{"open":{bid},"high":{bid},"low":{bid},"close":{bid}}},"ask":{{"open":{ask},"high":{ask},"low":{ask},"close":{ask}}},"volume":{vol}}}"#)
}
fn norm(reg: &InstrumentRegistration, now: &str, candles: &[String]) -> ExnessPageNormalization {
    let raw = format!(r#"{{"candles":[{}]}}"#, candles.join(","));
    let json: Value = serde_json::from_str(&raw).unwrap();
    normalize_and_validate_exness_page(reg, "H1", "poc", raw.as_bytes(), &json,
        DataOriginClass::SyntheticFixture, utc_from_text(now).unwrap(),
        &mut HashSet::new(), &mut None).unwrap()
}
fn eur() -> InstrumentRegistration { exness_forex_registration("EURUSD").unwrap() }
fn btc() -> InstrumentRegistration { exness_registration_for_category("BTCUSD", Some("Crypto")).unwrap() }
fn close(o: &Observation) -> Decimal { match &o.kind { ObservationKind::Bar(b) => *b.close.as_present().unwrap(), _ => panic!() } }
const NOW: &str = "2026-12-20T00:00:00Z";
```

Helper untuk test `w*`:

```rust
use std::cell::RefCell;
use aiges_data::providers::binance::*;
use aiges_data::providers::exness::*;
use aiges_domain::*;
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::{run_backfill_with_source, BackfillProviderBarsParams};
use serde_json::{json, Value};

fn ms(t: &str) -> i64 { utc_from_text(t).unwrap().timestamp_millis() }
fn c(t: &str, bid: &str, ask: &str) -> Value {
    json!({"time":t,"bid":{"open":bid,"high":bid,"low":bid,"close":bid},"ask":{"open":ask,"high":ask,"low":ask,"close":ask},"volume":1})
}
/// Provider model: returns candles with time >= from, ascending, max `count`.
struct Ex(Vec<Value>, RefCell<Vec<String>>);
impl ExnessCandleSource for Ex {
    fn fetch_candles_page(&self, _i: &str, _t: &str, from: &str, count: u32) -> Result<ExnessCandlePage, ExnessClientError> {
        self.1.borrow_mut().push(from.to_string());
        let v: Vec<Value> = self.0.iter().filter(|x| ms(x["time"].as_str().unwrap()) >= ms(from)).take(count as usize).cloned().collect();
        let json = json!({"candles": v});
        Ok(ExnessCandlePage { path_and_query: "/x".into(), raw_bytes: serde_json::to_vec(&json).unwrap(), json, requests_made: 1, rate_limit_429_count: 0 })
    }
}
fn params(p: &str, i: &str, tf: &str, from: &str, to: &str, n: u32) -> BackfillProviderBarsParams {
    BackfillProviderBarsParams { provider: p.into(), instrument: i.into(), timeframe: tf.into(), from: from.into(), to: to.into(), count_per_page: n }
}
fn job(store: &mut SqliteMarketStore, key: &str, p: &BackfillProviderBarsParams, clock: &dyn Clock) -> JobContract {
    let nj = NewJob { job_type: JobType::BackfillProviderBars,
        scope: JobScope { market: "forex".into(), instruments: vec![p.instrument.clone()], team: "data".into(), role: "backfill".into(), priority: 0, priority_reason: "audit".into(), requester: "test".into() },
        input_refs: vec!["provider:fixture".into()], idempotency_key: key.into(), payload: serde_json::to_value(p).unwrap(), scheduled_at: None, deadline: None, timeout_seconds: 300, max_attempts: 3 };
    let s = store.submit_job(&nj, clock.now()).unwrap();
    store.claim_job(&s.job.job_id, clock.now()).unwrap().unwrap()
}
fn run_ex(store: &mut SqliteMarketStore, key: &str, now: &str, p: &BackfillProviderBarsParams, src: &Ex) -> Value {
    let clock = FixedClock::new(utc_from_text(now).unwrap());
    let j = job(store, key, p, &clock);
    let out = run_backfill_with_source(&j, store, &clock, p, src, DataOriginClass::SyntheticFixture, "***0001").expect("job must report success");
    serde_json::from_str(&out.output_json).unwrap()
}
```

Perbandingan parser angka memakai dua crate kecil di `<audit>/scratch-DATA/{oldp,newp}` (serde_json 1.0.157, tanpa dan dengan `arbitrary_precision`).

Catatan tanpa ID: `PreSignalTickBuffer::freeze_window` bisa mengklaim jendela 300 detik padahal buffer hanya berisi 60 detik, tanpa tanda. Fungsi ini belum dipanggil dari jalur nyata, jadi `SAKSI-C13` belum terpenuhi oleh recorder.

## 5. Temuan

### AUD-P0-DATA-01 — Noise float provider tersimpan sebagai harga Exness (perluasan `P0A-03-F1`, entri lama yang masih Open)

- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG / SERIALIZATION_BUG · **Severity:** High · **Prioritas:** P0
- **File:line:** `crates/data/src/providers/exness/adapter.rs:44-50`; `Cargo.toml:39`
- **Commit asal:** parser: `28ad582` (#51); perubahan perilaku: `41580ec` (#67)
- **Expected:** Harga yang tersimpan sama dengan tick provider (`1.13105`). Presisi ekstra nyata ditolak, seperti di recorder.
- **Actual:** `1.1310500000000001` disimpan apa adanya. Bid dan ask yang sama nilainya tapi beda teks dikarantina sebagai `CrossedBidOffer`.
- **Reproduksi:**

```rust
#[test] fn d01a_exness_price_has_no_float_noise() {
    let n = norm(&eur(), NOW, &[candle("2026-12-14T00:00:00Z", "1.1310500000000001", "1.1310600000000001", "1")]);
    assert_eq!(close(&n.bars[0]), Decimal::from_str("1.13105").unwrap());
}
#[test] fn d01b_equal_price_with_different_text_is_not_quarantined() {
    let n = norm(&eur(), NOW, &[candle("2026-12-14T00:00:00Z", "1.1310500000000001", "1.13105", "1")]);
    assert!(n.quarantine.is_empty(), "{:?} {}", n.quarantine[0].reason, n.quarantine[0].detail);
}
#[test] fn d01c_fix_candidates() {
    for t in ["1.1310500000000001", "1.0663200000000002", "0.8765400000000001"] {
        let f: f64 = t.parse().unwrap();
        println!("{t}: tick={:?} f64_shortest={f}", parse_price_text_to_points(t, 5));
    }
}
```

Helper `candle/norm/eur/btc/close` ada di Bab 4.

- **Bukti (output nyata):**

```text
d01a: left: 1.1310500000000001  right: 1.13105
d01b: CrossedBidOffer ask < bid at 2026-12-14 00:00:00 UTC (bid_close=1.1310500000000001, ask_close=1.13105, ...)
d01c: 1.1310500000000001: tick=Some(113105) f64_shortest=1.13105
      1.0663200000000002: tick=Some(106632) f64_shortest=1.0663200000000002
Crate scratch, serde_json 1.0.157, 30.000 harga EURUSD bentuk %.17g(points*1e-5):
  TANPA arbitrary_precision (jalur A-06): 1.1310500000000001 -> 1.13105 ; 1.0663200000000002 -> 1.0663200000000002
      hasil != tick: 7.783 ; hasil != std f64 shortest: 6.622
  DENGAN arbitrary_precision (main)     : keduanya tetap ber-noise ; hasil != tick: 22.234
```

- **Akar masalah:** `parse_decimal_from_json_text` tidak tahu `point_digits` dan tidak menormalisasi. Sebelum `41580ec`, parser f64 serde_json (tanpa `float_roundtrip`) kebetulan membersihkan **sebagian** noise. Fitur `arbitrary_precision` menghilangkan efek kebetulan itu. Jadi `41580ec` memperbanyak noise, bukan menciptakannya.
- **Dampak:** **Blast radius:** 8 field harga per candle Exness (bid/ask x open/high/low/close) dan `volume`, untuk semua pair, crypto, dan saham yang lewat jalur ini. Turunannya: `intraday_bars`, digest kanonis, dan `aiges-gapcal`. **Tidak kena:** Binance (harga berupa string JSON), recorder tick (sudah memulihkan noise), dan BEI. Efek samping lain dari fitur ini: `serde_json::from_str::<Decimal>("1.5")` sekarang error (sebelumnya `Ok`); tidak ditemukan jalur nyata yang memakainya.

  **Apakah normalisasi mengembalikan nilai A-06?** Nilai harga yang benar: ya. Digest `c696b8a6…`: **hampir pasti tidak**. DB A-06 sendiri sudah ber-noise: `P0B-03-F1` mencatat bar EURUSD/GBPUSD seperti `1.0663200000000002`, dan `config/gap_profile.exness_fx_h1_v0_1.toml` memuat `p50_price = "0.0000100000000002"` untuk USDCAD. (Anggapan: DB yang dipakai P0B-03 adalah DB A-06 yang diisi sebelum #67; ini sesuai laporannya, tapi DB-nya tidak ada di sini.) Normalisasi ke tick akan menghasilkan digest ketiga. Memakai `f64` shortest juga tidak dijamin sama, karena parser lama tidak membulatkan dengan tepat. Catatan: angka 14.163/96.404 baris tidak cocok dengan model `%.17g` murni, jadi bentuk teks REST yang persis belum diketahui.
- **Usulan fix:** Teruskan `point_digits` dari `getInstrumentCondition` ke normalizer, pakai aturan `parse_price_text_to_points` (noise <= 1e-9 tick dipulihkan, selain itu karantina), dan naikkan `EXNESS_PIPELINE_VERSION`. Tetapkan baseline digest baru dan reingest; jangan mengejar `c696b8a6…`. Reingest butuh DB baru atau record koreksi karena `INSERT OR IGNORE`.
- **Test yang dibutuhkan:** d01a dan d01b, kasus presisi ekstra nyata harus dikarantina, dan digest regresi dari fixture ber-noise.

### AUD-P0-DATA-02 — Candle Exness yang masih berjalan disimpan sebagai bar final dan tidak pernah diperbaiki

- **Status:** CONFIRMED di kode; apakah API Exness memang mengirim candle berjalan belum diverifikasi · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P0
- **File:line:** `crates/data/src/providers/exness/adapter.rs:530` (normalizer tanpa cek bar tertutup); `crates/storage/src/intraday.rs:247` (`INSERT OR IGNORE`)
- **Commit asal:** `28ad582` (#51)
- **Expected:** Bar dengan `period_end > received_at` dilewati, seperti di Binance.
- **Actual:** Bar 10:00–11:00 yang diterima pukul 10:30 disimpan `FRESH`. Backfill ulang pukul 12:00 dengan harga final diabaikan sebagai duplikat.
- **Reproduksi:**

```rust
#[test] fn d02_exness_running_bar_is_not_emitted() {
    let n = norm(&eur(), "2026-12-14T10:30:00Z", &[candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1")]);
    assert_eq!(n.bars.len(), 0, "running 10:00-11:00 bar emitted at 10:30");
}
#[test] fn w03_running_exness_bar_is_frozen_forever() {
    let p = params("exness", "EURUSD", "H1", "2026-12-14T09:00:00Z", "2026-12-14T10:00:00Z", 1000);
    let mut st = SqliteMarketStore::open_in_memory().unwrap();
    let done = c("2026-12-14T09:00:00Z", "1.05000", "1.05010");
    run_ex(&mut st, "w03a", "2026-12-14T10:30:00Z", &p, &Ex(vec![done.clone(), c("2026-12-14T10:00:00Z", "1.05100", "1.05110")], Default::default()));
    // after 11:00 the final candle has a different close
    let o = run_ex(&mut st, "w03b", "2026-12-14T12:00:00Z", &p, &Ex(vec![done, c("2026-12-14T10:00:00Z", "1.05900", "1.05910")], Default::default()));
    let reg = exness_forex_registration("EURUSD").unwrap();
    let rows = st.load_intraday_bars(&reg.listing.listing_id, "H1").unwrap();
    let last = rows.iter().rfind(|r| r.price_basis == BarPriceBasis::Bid).unwrap();
    println!("stored close={} quality={:?} dup_ignored={}", last.close, last.data_quality, o["observations_duplicate_ignored"]);
    assert_eq!(last.close.to_string(), "1.059", "final close never replaces the running-bar close");
}
```

- **Bukti (output nyata):**

```text
d02: running 10:00-11:00 bar emitted at 10:30  left: 2  right: 0
w03: stored close=1.051 quality=Fresh dup_ignored=4  ->  left: "1.051"  right: "1.059"
```

- **Akar masalah:** Guard `is_kline_closed` hanya dibuat untuk Binance. Jalur Exness tidak punya padanannya.
- **Dampak:** Bila `to` >= jam sekarang, close/high/low setengah jadi menjadi data riset permanen tanpa tanda.
- **Usulan fix:** Lewati bar bila `ts_utc + step_dur > received_at`, dan hitung `incomplete_bars_skipped`. Laporkan bila duplikat datang dengan nilai berbeda, jangan diabaikan diam-diam.
- **Test yang dibutuhkan:** d02, w03, dan batas tepat `received_at == period_end`.

### AUD-P0-DATA-03 — Backfill berstatus SUCCEEDED walau berhenti lebih awal (halaman penuh karantina atau jawaban kosong)

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG (fail-open) · **Severity:** High · **Prioritas:** P1
- **File:line:** `apps/worker/src/runner.rs:1278-1281,1319-1325`; pola sama di `apps/worker/src/binance_job.rs:181-197`
- **Commit asal:** `28ad582` (#51); Binance `4d2156c` (#73)
- **Expected:** Cursor maju melewati bar yang dikarantina, dan rentang yang tidak tercakup dilaporkan atau menggagalkan job.
- **Actual:** Tanpa bar valid baru, cursor dilompatkan ke `to + step`. Sisa rentang tidak pernah diminta, gap = 0, job sukses.
- **Reproduksi:**

```rust
#[test] fn w01_page_with_only_quarantined_bars_must_not_end_backfill_silently() {
    // 2 crossed candles fill page 1 (count=2); 4 good candles follow.
    let mut v = vec![c("2026-12-14T00:00:00Z", "1.06", "1.05"), c("2026-12-14T01:00:00Z", "1.06", "1.05")];
    for h in 2..6 { v.push(c(&format!("2026-12-14T0{h}:00:00Z"), "1.05", "1.06")); }
    let src = Ex(v, Default::default());
    let mut st = SqliteMarketStore::open_in_memory().unwrap();
    let o = run_ex(&mut st, "w01", "2026-12-20T00:00:00Z", &params("exness", "EURUSD", "H1", "2026-12-14T00:00:00Z", "2026-12-14T05:00:00Z", 2), &src);
    println!("calls={:?} paired={} quarantine={} gaps={}", src.1.borrow(), o["storage_summary"]["paired_timestamps_total"], o["quarantine_total"], o["weekday_gap_count"]);
    assert_eq!(o["storage_summary"]["paired_timestamps_total"], 4);
}
#[test] fn w02_empty_provider_answer_is_not_a_successful_backfill() {
    let src = Ex(vec![], Default::default());
    let mut st = SqliteMarketStore::open_in_memory().unwrap();
    let o = run_ex(&mut st, "w02", "2026-12-20T00:00:00Z", &params("exness", "EURUSD", "H1", "2026-12-14T00:00:00Z", "2026-12-18T00:00:00Z", 1000), &src);
    println!("SUCCEEDED paired={} quarantine={} weekday_gap={}", o["storage_summary"]["paired_timestamps_total"], o["quarantine_total"], o["weekday_gap_count"]);
    assert_ne!(o["weekday_gap_count"], 0, "96 missing open-market hours reported nowhere");
}
```

- **Bukti (output nyata):**

```text
w01: calls=["2026-12-14T00:00:00Z"] paired=0 quarantine=2 gaps=0   left: Number(0) right: 4
w02: SUCCEEDED paired=0 quarantine=0 weekday_gap=0
```

- **Akar masalah:** Cursor hanya diturunkan dari bar **valid** terakhir. Tidak ada pemeriksaan cakupan `[from, to]` di akhir job, dan gap awal/akhir rentang tidak dihitung.
- **Dampak:** Data hilang tanpa jejak. Untuk Exness butuh satu halaman penuh yang invalid (default 1000 bar) atau jawaban kosong. Untuk Binance `1d` lewat arsip harian, satu bar invalid sudah cukup karena satu halaman berisi satu bar (trace kode).
- **Usulan fix:** Majukan cursor dari timestamp mentah terakhir. Di akhir job bandingkan bar pertama/terakhir dengan rentang yang diminta; catat gap tepi, dan jangan `SUCCEEDED` bila 0 bar untuk rentang yang seharusnya buka.
- **Test yang dibutuhkan:** w01, w02, dan versi Binance.

### AUD-P0-DATA-04 — Binance: gap di akhir hari membuat sisa bulan dilewati

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P1
- **File:line:** `apps/worker/src/binance_job.rs:185-194`
- **Commit asal:** `4d2156c` (#73)
- **Expected:** Arsip **harian** yang habis membuat cursor pindah ke hari berikutnya.
- **Actual:** Cursor pindah ke awal **bulan** berikutnya, sama seperti arsip bulanan.
- **Reproduksi:**

```rust
/// Binance model: monthly archive missing, daily archives exist for 14..=16 Dec.
/// Exchange outage 14 Dec 22:00 -> 15 Dec 00:00 (as in a maintenance window).
struct Bn(RefCell<Vec<String>>);
fn k(o: i64) -> KlineBar { let d = Decimal::from(100); KlineBar { open_time_ms: o, open: d, high: d, low: d, close: d, volume: d, close_time_ms: o + 3_599_999, quote_volume: d, trade_count: 1 } }
impl BinanceKlineSource for Bn {
    fn fetch_klines_page(&self, _s: &str, _i: &str, start: i64, limit: u32) -> Result<BinanceKlinePage, BinanceClientError> {
        let day0 = start - start.rem_euclid(86_400_000);
        let hours = if day0 == ms("2026-12-14T00:00:00Z") { 22 } else { 24 };
        let bars: Vec<_> = (0..hours).map(|h| k(day0 + h * 3_600_000)).filter(|b| b.open_time_ms >= start).take(limit as usize).collect();
        self.0.borrow_mut().push(format!("{}h bars={}", (start - ms("2026-12-14T00:00:00Z")) / 3_600_000, bars.len()));
        Ok(BinanceKlinePage { source_locator: format!("daily-{day0}"), source_kind: BinanceSourceKind::DailyArchive, raw_bytes: day0.to_string().into_bytes(), bars, requests_made: 1, rate_limit_429_count: 0 })
    }
}
#[test] fn w04_binance_daily_archive_gap_must_not_skip_rest_of_month() {
    let p = params("binance", "BTCUSDT", "1h", "2026-12-14T00:00:00Z", "2026-12-16T23:00:00Z", 1000);
    let mut st = SqliteMarketStore::open_in_memory().unwrap();
    let clock = FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap());
    let j = job(&mut st, "w04", &p, &clock);
    let src = Bn(Default::default());
    let out = aiges_worker::runner::binance_job::run_binance_backfill_with_source(&j, &mut st, &clock, &p, &src, DataOriginClass::SyntheticFixture).expect("success");
    let o: Value = serde_json::from_str(&out.output_json).unwrap();
    println!("calls={:?} rows={} gaps={}", src.0.borrow(), o["storage_summary"]["observation_rows_total"], o["gap_count_total"]);
    assert_eq!(o["storage_summary"]["observation_rows_total"], 22 + 48);
}
```

- **Bukti (output nyata):**

```text
calls=["0h bars=22", "22h bars=0"] rows=22 gaps=0   left: Number(22)  right: 70
```

- **Akar masalah:** `DailyArchive` disatukan dengan `MonthlyArchive` di satu cabang `next_month_start_utc`.
- **Dampak:** Pada bulan yang arsip bulanannya belum terbit, gangguan bursa yang berakhir tepat di 00:00 UTC menghapus sisa bulan tanpa gap tercatat.
- **Usulan fix:** Untuk `DailyArchive`, pindah ke hari berikutnya 00:00 UTC.
- **Test yang dibutuhkan:** w04.

### AUD-P0-DATA-05 — Klasifikasi gap candle memakai tebakan akhir pekan: crypto 24/7 dan hari kerja yang hilang ditandai FRESH

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG / REQUIREMENT_MISMATCH · **Severity:** High · **Prioritas:** P1
- **File:line:** `crates/data/src/providers/exness/adapter.rs:474-495,727-743`
- **Commit asal:** `28ad582` (#51); jadi berlaku untuk crypto sejak `4d2156c` (#73)
- **Expected:** Data hilang saat pasar buka menjadi `GAP` (`FR-DATA-02`, `NFR-07`), berdasarkan kalender venue.
- **Actual:** Semua jeda yang menyentuh satu jam hari Sabtu, 25 Des, atau 1 Jan diberi label `weekend_or_holiday_gap` dan `FRESH`, untuk kelas pasar apa pun dan jeda sepanjang apa pun.
- **Reproduksi:**

```rust
#[test] fn d03a_crypto_saturday_gap_is_gap() {
    // 2026-12-19 is Saturday; crypto CFD trades 24/7
    let n = norm(&btc(), NOW, &[candle("2026-12-19T03:00:00Z", "100", "101", "1"), candle("2026-12-19T15:00:00Z", "100", "101", "1")]);
    println!("{:?} {:?} weekday={} weekend={}", n.bars[2].data_quality, n.bars[2].availability_note, n.weekday_gap_count, n.weekend_or_holiday_gap_count);
    assert_eq!(n.bars[2].data_quality, DataQuality::Gap);
}
#[test] fn d03b_forex_two_missing_trading_days_is_gap() {
    // Wed 10:00 -> Mon 00:00: Thu+Fri missing (Fri close ~22:00)
    let n = norm(&eur(), NOW, &[candle("2026-12-09T10:00:00Z", "1.05", "1.06", "1"), candle("2026-12-14T00:00:00Z", "1.05", "1.06", "1")]);
    println!("{:?} {:?}", n.bars[2].data_quality, n.bars[2].availability_note);
    assert_eq!(n.bars[2].data_quality, DataQuality::Gap);
}
```

- **Bukti (output nyata):**

```text
d03a (BTCUSD, Sabtu 03:00->15:00): Fresh Some("weekend_or_holiday_gap:43200s") weekday=0 weekend=1
d03b (EURUSD, Rabu 10:00->Senin 00:00): Fresh Some("weekend_or_holiday_gap:396000s")
```

- **Akar masalah:** Heuristik forex di-hardcode di Rust dan tidak menerima `market_class` atau `trade_sessions`. Ini pola yang sama dengan F-34; F-34 hanya memperbaiki recorder.
- **Dampak:** Konsisten dengan data live P0A-03: BTCUSD/ETHUSD punya `weekend_or_holiday_gap_count=1`, dan jam yang hilang `2022-02-05T08:00Z` jatuh pada hari Sabtu. `aiges-gapcal` hanya memakai baris `FRESH`, jadi bar sesudah data hilang ikut masuk kalibrasi risiko.
- **Usulan fix:** Klasifikasikan dengan kalender venue berversi. Tanpa kalender, tandai `GAP`/belum terverifikasi. Untuk crypto, setiap jeda adalah `GAP`.
- **Test yang dibutuhkan:** d03a, d03b, dan akhir pekan forex normal tetap `FRESH`.

### AUD-P0-DATA-06 — Timestamp bar tidak bisa dipakai kontrak point-in-time

- **Status:** CONFIRMED (laten: belum ada pembaca riset untuk bar intraday) · **Kategori:** CONTRACT_VIOLATION · **Severity:** Medium · **Prioritas:** P1
- **File:line:** `crates/data/src/providers/exness/adapter.rs:762-764`; `crates/data/src/providers/binance/adapter.rs:432`; `crates/storage/migrations/0004_intraday_bars.sql`
- **Commit asal:** `28ad582`, `4d2156c`
- **Expected:** Bar tertutup berstatus `Available` pada setiap `decision_time >= period_end`.
- **Actual:** `valid_to = period_end`, jadi bar Binance `Available` hanya tepat pada detik penutupan dan `OutsideValidity` sesudahnya. Exness mengisi `available_at = None`. Tabel `intraday_bars` tidak punya kolom `available_at`, sehingga nilai Binance pun hilang saat disimpan.
- **Reproduksi:**

```rust
#[test] fn d08_exness_available_at_is_period_end() {
    let n = norm(&eur(), NOW, &[candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1")]);
    println!("{:?}", n.bars[0].timestamps.point_in_time(utc_from_text(NOW).unwrap()));
    assert!(n.bars[0].timestamps.available_at.is_some());
}
#[test] fn d12_closed_binance_bar_is_usable_after_close() {
    let o = 1_735_689_600_000i64; // 2025-01-01T00:00Z
    let b = parse_archive_kline_csv_line(&format!("{o},1,1,1,1,1,{},1,1", o + 3_599_999), TimestampUnit::Milliseconds).unwrap();
    let now = utc_from_text(NOW).unwrap();
    let n = normalize_and_validate_binance_page(&binance_spot_registration("BTCUSDT").unwrap(), "1h", "x", "x", b"x", &[b], DataOriginClass::SyntheticFixture, now, now, &mut HashSet::new(), &mut None).unwrap();
    let ts = &n.bars[0].timestamps;
    for t in ["2025-01-01T00:30:00Z", "2025-01-01T01:00:00Z", "2025-01-01T01:00:01Z", "2025-01-01T02:00:00Z"] { println!("{t} {:?}", ts.point_in_time(utc_from_text(t).unwrap())); }
    assert_eq!(ts.point_in_time(utc_from_text("2025-01-01T01:00:01Z").unwrap()), PointInTime::Available);
}
```

- **Bukti (output nyata):**

```text
d12: 00:30 NotYetAvailable | 01:00:00 Available | 01:00:01 OutsideValidity | 02:00 OutsideValidity
d08: point_in_time(2026-12-20) = OutsideValidity ; available_at = None
```

- **Akar masalah:** `valid_from/valid_to` dipakai untuk periode bar, padahal ARCHITECTURE 7.5 mengartikannya sebagai masa berlaku informasi.
- **Dampak:** `research` membuang record `OutsideValidity` (`crates/research/src/lib.rs:266-273`), jadi begitu bar ini disambungkan seluruh histori hilang. Orang bisa tergoda melonggarkan filter dan membuka look-ahead.
- **Usulan fix:** Simpan periode bar di field sendiri, `valid_to = None`, `available_at = period_end` untuk kedua provider, dan tambah kolom lewat migrasi baru.
- **Test yang dibutuhkan:** d08, d12, dan round-trip storage.

### AUD-P0-DATA-07 — Nomor akun penuh masuk ke locator raw artifact, karantina, dan teks error

- **Status:** CONFIRMED · **Kategori:** SECURITY_BUG / CONTRACT_VIOLATION · **Severity:** Medium · **Prioritas:** P1
- **File:line:** `crates/data/src/providers/exness/client.rs:476-484` dan `:25`; dipakai di `apps/worker/src/runner.rs:1263`
- **Commit asal:** `28ad582` (#51)
- **Expected:** Market data tidak membawa identitas akun (`FR-DATA-04`), dan error memakai akun ter-mask.
- **Actual:** `path_and_query` berisi `/accounts/<id>/` lalu disimpan ke `raw_artifacts.file_name` dan `quarantine_records.source_file`. Error koneksi `reqwest` mencetak URL lengkap, dan pesannya menjadi pesan kegagalan job.
- **Reproduksi:**

Test ditaruh di `mod tests` milik `client.rs` (memakai `spawn_scripted_server` dan `test_client` yang ada; nomor akun dummy):

```rust
#[test]
fn aud_account_id_not_in_artifact_locator() {
    let body = r#"{"candles":[]}"#;
    let ok = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).into_bytes();
    let (base, _c, h) = spawn_scripted_server(vec![ok]);
    let mut client = test_client();
    client.access_point = Some(base);
    let page = client.fetch_candles_page("EURUSD", "H1", "2026-12-14T00:00:00Z", 10).unwrap();
    h.join().unwrap();
    assert!(!page.path_and_query.contains("<akun-dummy>"), "locator leaks account id: {}", page.path_and_query);
}
#[test]
fn aud_account_id_not_in_errors() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let mut client = test_client();
    client.access_point = Some(format!("http://127.0.0.1:{port}"));
    let err = client.fetch_candles_page("EURUSD", "H1", "2026-12-14T00:00:00Z", 10).unwrap_err().to_string();
    assert!(!err.contains("<akun-dummy>"), "error text leaks account id: {err}");
}
```

- **Bukti (output nyata):**

```text
locator leaks account id: /v1/market-data/accounts/<akun-dummy>/candles?instrument=EURUSD&...
error text leaks account id: HTTP transport error: error sending request for url (http://127.0.0.1:46721/v1/market-data/accounts/<akun-dummy>/candles?...)
```

- **Akar masalah:** URL request dipakai langsung sebagai locator, dan `reqwest::Error` diteruskan tanpa `without_url()`.
- **Dampak:** DB, laporan job, atau log yang dibagikan membocorkan nomor akun. Baris `raw_artifacts` append-only, jadi tidak bisa dibersihkan di tempat. Error body terpotong tidak bocor (sudah diuji).
- **Usulan fix:** Bangun locator tanpa akun (atau ter-mask), dan pakai `err.without_url()`. Putuskan nasib DB lama.
- **Test yang dibutuhkan:** Kedua test di atas, juga untuk jalur discovery (`?account_id=`).

### AUD-P0-DATA-08 — Volume Exness yang rusak disebut "absent", dan volume negatif diterima

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **File:line:** `crates/data/src/providers/exness/adapter.rs:745-756`
- **Commit asal:** `28ad582` (#51)
- **Expected:** Volume tak terbaca atau negatif dikarantina (`FR-DATA-05`). Adapter Binance sudah menolak volume negatif.
- **Actual:** `"abc"` menjadi `Missing{"volume absent…"}`, dan `-5` menjadi `Present(-5)`; dua-duanya `FRESH`.
- **Reproduksi:**

```rust
#[test] fn d05_bad_volume_is_not_reported_absent_or_accepted() {
    let n = norm(&eur(), NOW, &[candle("2026-12-14T10:00:00Z", "1.05", "1.06", "\"abc\""), candle("2026-12-14T11:00:00Z", "1.05", "1.06", "-5")]);
    for b in &n.bars { if let ObservationKind::Bar(x) = &b.kind { println!("{:?} {:?}", x.volume, b.data_quality); } }
    assert_eq!(n.quarantine.len(), 2);
}
```

- **Bukti (output nyata):**

```text
Missing { reason: "volume absent from Exness candle" } Fresh
Present(-5) Fresh
```

- **Akar masalah:** `and_then(parse…)` menyamakan field yang tidak ada dengan field yang gagal dibaca, dan tidak ada cek tanda.
- **Dampak:** Alasan data yang salah dan tick volume mustahil masuk riset.
- **Usulan fix:** Bedakan tidak ada / gagal parse / negatif.
- **Test yang dibutuhkan:** d05.

### AUD-P0-DATA-09 — Timestamp yang mustahil atau di luar grid tidak ditolak

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **File:line:** `crates/data/src/providers/exness/adapter.rs` (loop candle, tanpa cek alignment); `crates/data/src/providers/binance/adapter.rs` (cek `is_kline_closed` paling awal)
- **Commit asal:** `28ad582`, `4d2156c`
- **Expected:** Bar H1 pukul 10:17 dan bar dengan satuan waktu salah dikarantina `InvalidTimestamp`.
- **Actual:** Bar 10:17 yang tumpang tindih diterima `FRESH`. Bar Binance dengan mikrodetik dibaca sebagai milidetik dihitung sebagai "bar berjalan" dan karantina 0.
- **Reproduksi:**

```rust
#[test] fn d04_offgrid_h1_bar_is_rejected() {
    let n = norm(&eur(), NOW, &[candle("2026-12-14T10:00:00Z", "1.05", "1.06", "1"), candle("2026-12-14T10:17:00Z", "1.05", "1.06", "1")]);
    println!("bars={} q={}", n.bars.len(), n.quarantine.len());
    assert_eq!(n.bars.len(), 2, "overlapping off-grid H1 bar accepted as FRESH");
}
#[test] fn d09_binance_wrong_unit_is_quarantined_not_running() {
    let b = parse_archive_kline_csv_line("1735689600000000,1,1,1,1,1,1735693199999000,1,1", TimestampUnit::Milliseconds).unwrap();
    let now = utc_from_text(NOW).unwrap();
    let n = normalize_and_validate_binance_page(&binance_spot_registration("BTCUSDT").unwrap(), "1h", "x", "x", b"x", &[b], DataOriginClass::SyntheticFixture, now, now, &mut HashSet::new(), &mut None).unwrap();
    println!("bars={} skipped_as_running={} quarantine={}", n.bars.len(), n.incomplete_bars_skipped, n.quarantine.len());
    assert_eq!(n.quarantine.len(), 1);
}
```

- **Bukti (output nyata):**

```text
d04: bars=4 q=0
d09: bars=0 skipped_as_running=1 quarantine=0
```

- **Akar masalah:** Tidak ada cek `open_time % step == 0`, `close_time - open_time == step - 1`, atau rentang tahun yang wajar.
- **Dampak:** Bila satuan arsip berubah lagi, seluruh data hilang dengan alasan yang salah. Belum ada bukti terjadi pada data live.
- **Usulan fix:** Tambah tiga cek itu sebelum cek bar tertutup.
- **Test yang dibutuhkan:** d04, d09.

### AUD-P0-DATA-10 — Registrasi instrumen memakai nilai karangan dan salah kelas di jalur tanpa kategori

- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **File:line:** `crates/data/src/providers/exness/adapter.rs:133-159,194,384`; `crates/data/src/providers/binance/adapter.rs:100`
- **Commit asal:** `28ad582`, `4d2156c`
- **Expected:** Mata uang diambil dari `quote_currency` provider; `valid_from` hanya diisi bila diketahui; metal bukan forex; adapter bisa memuat kelas yang dideklarasikannya.
- **Actual:** `XAUUSD` tanpa kategori menjadi `Forex`. `BTCUSDT` crypto mendapat kuotasi `SDT`, `1INCHEUR` mendapat `USD`. Semua simbol Binance `valid_from=2017-08-17`. `fetch_historical` menolak BTCUSD padahal capability menyatakan Crypto.
- **Reproduksi:**

```rust
#[test] fn d06a_metals_not_forex() { let r = exness_forex_registration("XAUUSD"); println!("{:?}", r.as_ref().map(|r| r.instrument.market_class)); assert!(r.is_err()); }
#[test] fn d06b_valid_from_not_fabricated() {
    let r = binance_spot_registration("SOLUSDT").unwrap();
    println!("SOLUSDT valid_from={:?}", r.listing.valid_from);
    assert_ne!(r.listing.valid_from, chrono::NaiveDate::from_ymd_opt(2017, 8, 17));
}
#[test] fn d06c_crypto_quote_currency() {
    for s in ["BTCUSDT", "1INCHEUR"] { println!("{s}: {:?}", exness_registration_for_category(s, Some("Crypto")).map(|r| r.listing.price_currency.as_str().to_string())); }
    assert_eq!(exness_registration_for_category("BTCUSDT", Some("Crypto")).unwrap().listing.price_currency.as_str(), "USDT");
}
#[test] fn d07_adapter_trait_loads_declared_crypto_class() {
    let p = std::env::temp_dir().join("aud_d07.json");
    std::fs::write(&p, format!(r#"{{"instrument":"BTCUSD","timeframe":"H1","candles":[{}]}}"#, candle("2026-12-14T10:00:00Z", "100", "101", "1"))).unwrap();
    let a = ExnessMarketDataAdapter::new();
    assert!(a.capability().market_classes.contains(&MarketClass::Crypto));
    let r = a.fetch_historical(&HistoricalRequest { source: p.to_string_lossy().into(), origin_class: DataOriginClass::SyntheticFixture, received_at: utc_from_text(NOW).unwrap() });
    if let Err(e) = &r { println!("{e}"); }
    assert!(r.is_ok());
}
```

- **Bukti (output nyata):**

```text
XAUUSD: Ok(Forex)
SOLUSDT valid_from=Some(2017-08-17)
BTCUSDT: Ok("SDT") ; 1INCHEUR: Ok("USD")
'BTCUSD' is not a forex pair (non-fiat asset code); use exness_registration_for_category
```

- **Akar masalah:** Daftar tolak (`NON_FIAT_CODES`) dipakai, bukan daftar mata uang yang sah. Kuotasi ditebak dari 3 huruf terakhir, padahal kondisi provider punya `quote_currency`.
- **Dampak:** Jalur live memakai kategori, jadi `AUD-2212-1` untuk BTCUSD/ETHUSD memang tertutup. Sisa risiko: jalur offline, `intraday-summary` tanpa `--category`, dan simbol crypto/saham non-USD.
- **Usulan fix:** Pakai `quote_currency` dari kondisi, daftar izin ISO untuk forex, dan `valid_from = None` bila tidak tahu.
- **Test yang dibutuhkan:** d06a–c, d07.

### AUD-P0-DATA-11 — Klien Binance mengabaikan `Retry-After` dan tetap mencoba saat 418

- **Status:** CONFIRMED (trace kode; tidak dijalankan ke Binance) · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** Medium · **Prioritas:** P2
- **File:line:** `crates/data/src/providers/binance/client.rs:353-367`
- **Commit asal:** `4d2156c` (#73)
- **Expected:** Setelah 429/418, klien menunggu sesuai `Retry-After`.
- **Actual:** Header tidak dibaca. Jeda tetap 0,6 / 1,2 / 2,4 detik, 4 percobaan, lalu job gagal PERMANENT.
- **Reproduksi:**

Trace: `status == 429 || status == 418` → `backoff(attempt + 1)` = `300 ms × 2^(attempt+1)`; tidak ada pembacaan header `retry-after` di seluruh crate.

- **Bukti (output nyata):**

```text
backoff(1)=600 ms, backoff(2)=1200 ms, backoff(3)=2400 ms, lalu Err(Api{status}) -> classify_failure = Permanent
```

- **Akar masalah:** 418 (ban IP) diperlakukan sama dengan gangguan sesaat.
- **Dampak:** Menurut salinan dokumen API Binance di GitHub (bukan situs resmi, dibaca saat audit: https://github.com/ldmax/binance-spot-api-docs/blob/master/rest-api.md), kedua status itu membawa header `Retry-After`, dan ban IP bisa berlangsung dari menit sampai hari. Mencoba lagi dalam hitungan detik berisiko memperpanjang ban. Live P0A-03 mencatat 0× 429.
- **Usulan fix:** Baca `Retry-After`; untuk 418 berhenti dan jadwalkan ulang sebagai kegagalan transien.
- **Test yang dibutuhkan:** Server lokal yang mengirim 429 dan 418 dengan `Retry-After`.

### AUD-P0-DATA-12 — Payload mentah halaman API dibuang; hanya hash yang disimpan

- **Status:** CONFIRMED (trace kode) · **Kategori:** REQUIREMENT_MISMATCH · **Severity:** Medium · **Prioritas:** P1
- **File:line:** `apps/worker/src/runner.rs:1264`; `apps/worker/src/binance_job.rs:163`; `crates/storage/migrations/0001_universal_schema.sql:21-24`
- **Commit asal:** `28ad582`, `4d2156c`
- **Expected:** ARCHITECTURE 7.6: `RawRecord` = payload asli + hash. Komentar migrasi 0001: payload mentah ada di data directory engine.
- **Actual:** `raw_bytes` hanya dipakai untuk menghitung hash dan ukuran, lalu hilang. Tidak ada kode yang menulisnya ke disk.
- **Reproduksi:**

Trace: `grep -rn raw_bytes crates apps` → di luar provider dan test, hanya dua pemanggilan normalizer di atas.

- **Bukti (output nyata):**

```text
apps/worker/src/runner.rs:1264: &page.raw_bytes,
apps/worker/src/binance_job.rs:163: &page.raw_bytes,
```

- **Akar masalah:** Langkah simpan raw tidak pernah dibuat untuk jalur API.
- **Dampak:** Hash tidak bisa diverifikasi. Kesalahan normalisasi seperti temuan 01 tidak bisa diperbaiki dari raw; semua harus diunduh ulang, dan provider bisa sudah merevisi data.
- **Usulan fix:** Tulis payload (terkompresi, nama = sha256) ke data directory sebelum transaksi halaman, dan simpan path-nya.
- **Test yang dibutuhkan:** Byte tersimpan cocok dengan `sha256_hex`, dan normalisasi ulang dari raw memberi digest sama.

## 6. Tabel mutasi

Setiap mutasi diuji dengan `aiges-data --lib`; yang lolos diuji lagi dengan `aiges-worker --lib --test a06_exness_backfill`. Tidak ada compile error. **4 tertangkap, 9 lolos.**

| # | Mutasi | Hasil |
|---|---|---|
| M1 | Gap Exness baru dicatat bila > 2× step | **LOLOS** |
| M2 | Cek crossed hanya pada open (high/low/close dilepas) | **LOLOS** |
| M3 | Volume Exness dilabeli `Exchange`, bukan `Tick` | **LOLOS** |
| M4 | Label Bid/Ask tertukar | Tertangkap |
| M5 | Retry 5xx Exness dimatikan | **LOLOS** |
| M6 | Verifikasi checksum tidak dipanggil di `fetch_archive_zip` | **LOLOS** |
| M7 | Arsip membuang bar tepat di cursor | **LOLOS** |
| M8 | `available_at` Binance = waktu buka | Tertangkap |
| M9 | `is_kline_closed` memakai `<=` | Tertangkap |
| M10 | `trade_mode` kosong dianggap `enabled` (fail-open) | **LOLOS** |
| M11 | Sesi multi-hari hanya mencatat hari pertama | **LOLOS** |
| M12 | `freeze_window` tanpa batas atas (look-ahead) | **LOLOS** |
| M13 | Toleransi noise dilonggarkan ke 0,01 tick | Tertangkap |

Yang lolos adalah celah test, bukan bug. Prioritas menutup: M6, M12, M10, M2.

## 7. Kepatuhan PRD

| FR | Status | Catatan |
|---|---|---|
| `FR-DATA-01` | Sebagian | Identitas dan provenance ada; raw tidak tersimpan (12), `valid_from` dikarang (10) |
| `FR-DATA-02` | Sebagian | Recorder memakai kalender; backfill menandai data hilang sebagai FRESH (05) |
| `FR-DATA-03` | Belum ada di domain ini | Agregasi multi-timeframe milik batch lain, tidak dinilai |
| `FR-DATA-04` | Sebagian | Identitas akun masuk ke record market data (07) |
| `FR-DATA-05` | Sebagian | Crossed dan OHLC ditolak; volume dan timestamp mustahil lolos (08, 09) |
| `FR-DATA-06` | Sebagian | Karantina ada; bar berjalan jadi final dan koreksi diabaikan (02) |
| `FR-DATA-10` | Sebagian | Kapasitas dan penolakan Universe ada; `freeze_window` belum dipakai jalur nyata |
| `FR-DATA-11` | Ada untuk parser harga (`recorder.rs`) | Segmen `.atks` milik domain STORAGE |
| `NFR-07` | Sebagian | Recorder benar; backfill tidak (03, 04, 05) |
| DR-01, DR-03 | Sebagian | Tick volume dilabeli benar; status kelengkapan dataset tidak ada (03) |

## 8. Kepatuhan ARCHITECTURE

- Bab 4 (dependensi): patuh. `aiges-data` hanya bergantung pada `aiges-domain`.
- 7.1: sebagian (10). 7.2: patuh untuk basis harga dan `Missing`, kecuali alasan volume (08).
- 7.5: **tidak patuh** (06). 7.6: **tidak patuh** untuk payload raw dan koreksi (12, 02).
- 7.7: sebagian; capability Exness menyatakan kelas yang tidak bisa dimuat trait-nya (10).
- 7.8: memakai `Decimal`, tapi noise float provider lolos masuk (01).
- 8.1a: parser tick patuh. Bab 12.1: trait ada; backfill live berjalan di luar `fetch_historical`.

## 9. Perbaikan yang dibutuhkan

1. **P0, sebelum data dipakai riset:** 01 (normalisasi ke tick + baseline digest baru + reingest) dan 02 (tolak bar berjalan).
2. **P1:** 12 sebaiknya dikerjakan sebelum reingest supaya raw tersimpan; lalu 03, 04, 05, 06, 07.
3. **P2:** 08, 09, 10, 11.
4. Tutup celah test M6, M12, M10, M2.

Keputusan owner yang dibutuhkan: mengganti baseline digest A-06, dan nasib DB lama (noise dan nomor akun di `raw_artifacts`).

## 10. Verdict domain: **FAIL**

Alasan: ada empat temuan High. Harga ber-noise tersimpan (01), candle berjalan bisa membeku sebagai final (02), backfill melapor sukses walau data tidak lengkap (03), dan data hilang ditandai FRESH (05). Yang sudah baik: parser tick recorder, limiter, retry F-45/F-46, pemisahan identitas Binance/Exness, dan cek bar tertutup Binance. Dari 12 temuan, 11 baru dan 1 (01) perluasan entri lama.
