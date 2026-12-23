# Audit P0 domain RISK

## 1. Komponen yang diaudit

Commit `4d2156c`. Dibaca penuh: `crates/risk-event/src/portfolio.rs`, `tier1.rs` (kode), `lib.rs` (kode), `gapcal.rs`, dan `portfolio/tests.rs`. Dibaca per bagian: loader dan tipe terkait di `crates/domain/src/config.rs` dan `decision.rs`, pemanggil di `apps/worker/src/runner.rs` dan `aiges-gapcal.rs`, serta config `master_rules.*`, `cost_model.*`, `event_gate.*`, `gap_profile.*`. Badan test di `tier1.rs` dan `lib.rs` hanya dilihat nama dan sebagian assert-nya.

## 2. Laporan lama yang diverifikasi

| Klaim | Hasil |
|---|---|
| A1: SL nol/terlewati dianggap tidak sah | Terkonfirmasi, long dan short. SL tepat sama dengan harga sekarang benar di kode, tetapi tidak diuji |
| A2: lot/contract/harga <= 0 → HALT | Terkonfirmasi. Sisi quote lawan yang tidak valid menjadi `Err` (temuan 08) |
| A3: anchor basi → HALT | Terkonfirmasi untuk keputusan portfolio. Catatan `daily_loss` dan fungsi publiknya masih salah (temuan 14) |
| A4: horizon <= 0 fail-closed | **Ditolak sebagian**: G benar, swap masih 0 (temuan 02) |
| A5: `worst_case_swap_charges` | Terkonfirmasi. Rumus sama dengan hitungan ulang Python untuk 1 sampai 12 malam |
| F-71 (exposure mata uang quote), F-72 (kurs terbaru) | Kode sesuai. F-72 masih punya kasus seri (temuan 12) |
| FR-RISK-04 terpenuhi | **Ditolak**: hard stop tidak mengunci hari (temuan 01) |
| FR-RISK-16 tanpa hitung ganda | Terkonfirmasi |
| F-75 profil sintetis ditolak di produksi | Terkonfirmasi untuk jalur portfolio |
| Angka p99 kalibrasi G | Tidak terverifikasi: DB A-06 tidak ada di sini. Hanya isi file dan metode yang diperiksa |

## 3. Bukti test

Semua hasil berikut diulang di `CARGO_TARGET_DIR=<audit>/t-RISK`.

- `cargo test -p aiges-risk-event --locked`: 50 lulus, 0 gagal (kode asli).
- `cargo test -p aiges-domain --locked config`: 19 lulus, 0 gagal.
- Dengan PoC: 52 lulus, 13 gagal. Ke-13 kegagalan adalah PoC temuan di bawah.
- Tidak dijalankan: test workspace, clippy, fmt.

**Tidak dibuktikan:** ketepatan G terhadap gap masa depan, angka OD-03, satuan mentah swap Exness, dan perilaku dengan akun nyata.

## 4. PoC/runtime: hitung ulang uang

6.000 kasus acak dari Rust dihitung ulang dengan Python `Fraction` (`<audit>/py/risk_ref.py`). Isinya EURUSD, USDJPY, EURGBP, BTCUSD (contract 1), dan AAPL (contract 100); long dan short; akun USD dan IDR; 0 sampai 3 posisi terbuka.

```text
cases 6000 {'Allow': 1634, 'Halt': 2519, 'Reject': 1174, 'Reduce': 673} mismatch 0
```

Yang dibandingkan: keputusan, lot, `planned_risk`, `stressed_risk`, forward exposure, stressed exposure, dan swap stress. Konversi FX, pembulatan lot ke bawah, serta cap margin, leverage, exposure, dan cluster cocok. Net RR dan margin hanya diperiksa lewat keputusan akhir.

Batas uji ini: semua horizon > 0, semua SL sah, tanpa kalender, G intra = G cross, dan tanpa reopen soft stop. Referensi memakai aturan setengah spread yang sama dengan kode (temuan 15) dan satu cost model (temuan 03), jadi kedua hal itu tidak diuji di sini. Kurs dan harga adalah angka buatan.

## 5. Temuan

Helper bersama untuk test di `portfolio/tests.rs`:

```rust
fn aday() -> NaiveDate { NaiveDate::from_ymd_opt(2026, 12, 20).unwrap() }

fn fxq(b: &str, q: &str, r: Decimal, at: &str) -> aiges_domain::FxRateQuote {
    aiges_domain::FxRateQuote { base_currency: b.into(), quote_currency: q.into(), rate: r,
        as_of_utc: utc_from_text(at).unwrap(), max_age_seconds: 3600, source: "poc".into() }
}
```

`poc10` dan `poc11` ditaruh di modul test `lib.rs`. Patch lengkap: `<audit>/wt-RISK/repro_AUD-P0-RISK.txt`.

### AUD-P0-RISK-01: Hard stop harian tidak mengunci hari itu; terbuka sendiri saat equity pulih

- **Status:** CONFIRMED
- **Kategori:** STATE_MANAGEMENT_BUG / REQUIREMENT_MISMATCH
- **Severity / prioritas:** High / P1
- **Lokasi:** `crates/risk-event/src/portfolio.rs:155`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** FR-RISK-04: "hard stop mengunci hari itu". OD-23b: semua entry baru diblokir sampai 00:00 UTC berikutnya. Pesan alasan di kode sendiri juga menyebut itu.
- **Actual:** Status dihitung ulang dari `equity_now` di setiap panggilan. Tidak ada input atau output latch. Setelah rugi 5,1% (HALT), equity naik ke rugi 2,8% dan entry baru langsung `Allow`. Soft stop punya pola sama: bisa terbuka tanpa owner. `soft_stop_reopened_by_owner` juga tidak terikat ke tanggal.
- **Akar masalah:** Circuit breaker dibuat sebagai fungsi tanpa state, dan kontrak latch tidak pernah diminta dari pemanggil (berbeda dari anchor harian).
- **Dampak:** Akun yang sudah kena batas rugi bisa entry lagi di hari yang sama. Belum ada pemanggil produksi, jadi belum berdampak nyata; akan muncul di P0C-02 dan runtime.
- **Usulan fix:** Tambah state persisten per akun dan hari (`hard_stop_hit_on: Option<NaiveDate>`, status soft, tanggal reopen) sebagai input wajib, dan kembalikan state baru.
- **Test yang dibutuhkan:** Hard kena lalu equity pulih di hari sama → HALT; lewat 00:00 UTC → normal; soft pulih tanpa reopen → tetap HALT.

Reproduksi:

```rust
#[test]
fn poc01_hard_stop_locks_the_day() {
    let (r, cm, p) = (rules(), cost_model(), vec![default_profile()]);
    let ev = |eq: Decimal, at: &str| {
        let mut a = usd_account(eq);
        a.equity_day_start = dec!(10_000);
        eval(&request_with(proposal_with(long_proposal_at("EURUSD", utc_from_text(at).unwrap()), eurusd_spec(), 3600), a, aday()), &r, &cm, &p, &[])
    };
    let hit = ev(dec!(9_490), "2026-12-20T10:00:00Z");
    let later = ev(dec!(9_720), "2026-12-20T11:00:00Z");
    println!("POC01 10:00 {:?} {:?}; 11:00 {:?} {:?} lot={}", hit.decision, hit.daily_loss.status, later.decision, later.daily_loss.status, later.lot_size);
    assert_eq!(hit.decision, RiskDecision::Halt);
    assert_eq!(later.decision, RiskDecision::Halt, "hard stop must lock until next 00:00 UTC");
}
```

Bukti:

```text
POC01 10:00 Halt HardStop; 11:00 Allow Normal lot=0.28
```

### AUD-P0-RISK-02: Horizon <= 0 (lewat/tidak diketahui) membuat swap stress 0; fix P0B-03-A4 baru setengah

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG
- **Severity / prioritas:** Medium / P2
- **Lokasi:** `crates/risk-event/src/portfolio.rs:612`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** Komentar fix A4: horizon non-positif berarti "unknown or overdue", harus fail-closed. Swap stress tidak boleh lebih kecil daripada horizon 1 detik.
- **Actual:** G memakai `CrossClose`, tetapi `nights_over_horizon` memberi 0 malam. Swap posisi dan proposal menjadi 0. Test yang ada (`nights_over_horizon(0) == 0`, regresi B-04a) justru mengunci perilaku ini.
- **Akar masalah:** Fix A4 hanya mengubah pemilihan G; fungsi jumlah malam tidak ikut diubah.
- **Dampak:** Posisi yang sudah lewat horizon, yang paling mungkin menginap, dihitung tanpa swap.
- **Usulan fix:** Horizon <= 0: HALT untuk posisi terbuka dan REJECT untuk proposal, atau minimal pakai satu malam terburuk.
- **Test yang dibutuhkan:** Kasus h = 0 dan negatif untuk posisi dan proposal; ubah regresi B-04a agar memakai cost model tanpa swap.

Reproduksi:

```rust
#[test]
fn poc02_overdue_horizon_swap_not_zero() {
    let (r, cm, p) = (rules(), cost_model(), vec![default_profile()]);
    let mut v = vec![];
    for h in [-60i64, 0, 1] {
        let mut a = usd_account(dec!(10_000));
        a.open_positions = vec![audit_position(Some(dec!(0.6590)), h)];
        let o = eval(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), h), a, aday()), &r, &cm, &p, &[]);
        println!("POC02 h={h} {:?} gap={:?} open_swap={} prop_swap={} stress_open={}", o.decision, o.proposal_gap_condition, o.swap_stress_open_total, o.swap_stress_proposal, o.stressed_exposure_open_total);
        v.push(o.swap_stress_open_total);
    }
    assert!(v[0] >= v[2] && v[1] >= v[2], "unknown/overdue horizon must not have less swap stress than 1 s: {v:?}");
}
```

Bukti:

```text
h=-60: open_swap=0 prop_swap=0 stress_open=35.67825
h=0:   open_swap=0 prop_swap=0 stress_open=35.67825
h=1:   open_swap=3.15 prop_swap=9.135 stress_open=38.82825
```

### AUD-P0-RISK-03: Semua posisi terbuka dihitung dengan satu cost model, tanpa cek instrumen atau contract size

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG
- **Severity / prioritas:** Medium / P1
- **Lokasi:** `crates/risk-event/src/portfolio.rs:704 (dipakai di :794)`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** OD-22a dan FR-RISK-09: swap dan biaya posisi memakai model yang berlaku untuk instrumen itu. Bila tidak ada, fail-closed.
- **Actual:** `evaluate_portfolio_risk` hanya menerima satu `CostModel`. Short USDJPY memakai swap short model EURUSD (+2, kredit), sehingga swap stress 0. Snapshot proyek (`research/poc/exness-api/README.md` 3.1) mencatat swap short USDJPY -14,3. BTCUSD dengan contract size 1 juga memakai model ber-contract size 100.000 tanpa error.
- **Akar masalah:** Cost model diperlakukan per provider, padahal swap per lot, komisi per lot, dan contract size berbeda per instrumen.
- **Dampak:** Stres agregat portfolio campuran bisa terlalu kecil atau terlalu besar tanpa peringatan.
- **Usulan fix:** Terima peta cost model per instrumen; model hilang atau contract size berbeda → HALT/REJECT. Loader Exness wajib mengubah swap ke mata uang akun per lot; satuan mentahnya belum terbukti karena `swap_mode` tidak dikembalikan endpoint.
- **Test yang dibutuhkan:** Portfolio EURUSD + USDJPY short + BTCUSD, tiap instrumen dengan swap sendiri; model hilang → HALT.

Reproduksi:

```rust
#[test]
fn poc05b_open_short_usdjpy_swap_uses_eurusd_model() {
    let (r, cm) = (rules(), cost_model());
    let p = vec![profile_with(aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))), inst("USDJPY", Some(dec!(0.30)), Some(dec!(0.30)))])];
    let mut pos = open_long("USDJPY", "USD", "JPY", dec!(0.10), dec!(155.00), dec!(155.000), dec!(155.010), Some(dec!(155.310)), 5 * 86_400);
    pos.direction = Direction::Short;
    let mut a = usd_account(dec!(10_000));
    a.open_positions = vec![pos];
    let o = evaluate_portfolio_risk(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), a, aday()), &r, &cm, &p, &[],
        &[fxq("USD", "JPY", dec!(155), "2026-12-20T11:59:00Z")], GapProfileAccessMode::Production).unwrap();
    println!("POC05b {:?} swap_open={} ", o.decision, o.swap_stress_open_total);
    assert!(o.swap_stress_open_total > Decimal::ZERO, "USDJPY short is a debit swap at Exness (-14.3 points)");
}

#[test]
fn poc05_open_btc_position_uses_fx_cost_model() {
    let (r, cm) = (rules(), cost_model());
    let p = vec![profile_with(aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))), inst("BTCUSD", Some(dec!(10)), Some(dec!(10)))])];
    let mut pos = open_long("BTCUSD", "BTC", "USD", dec!(0.1), dec!(100_000), dec!(100_000), dec!(100_020), Some(dec!(99_900)), 86_400);
    pos.asset_class = MarketClass::Crypto;
    pos.contract_size = dec!(1);
    let mut a = usd_account(dec!(10_000));
    a.open_positions = vec![pos];
    let o = eval(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), a, aday()), &r, &cm, &p, &[]);
    println!("POC05 {:?} model_contract={} pos_contract=1 swap_open={} forward={} notional={}", o.decision, cm.contract_size, o.swap_stress_open_total, o.forward_exposure_open_total, o.open_positions[0].notional_now);
}
```

Bukti:

```text
POC05b Reduce swap_open=0   (short USDJPY 0,10 lot, 5 hari)
POC05 Allow model_contract=100000 pos_contract=1 swap_open=3.15000
```

### AUD-P0-RISK-04: Pair forex tanpa `base_currency` melonggarkan batas cluster dan mata uang

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG (fail-open)
- **Severity / prioritas:** Medium / P2
- **Lokasi:** `crates/risk-event/src/portfolio.rs:682; crates/risk-event/src/tier1.rs:331,372`
- **Commit asal:** a1b498e (PR #70); 2872c30 untuk tier1
- **Expected:** OD-23d: pair masuk cluster base dan quote. Base hilang pada kelas Forex berarti input tidak valid.
- **Actual:** Base yang hilang diabaikan diam-diam. Exposure EUR dari posisi EURCHF tidak dihitung, dan lot proposal EURUSD naik dari 0,01 ke 0,29.
- **Akar masalah:** `Option<String>` dilewati dengan `if let` tanpa cabang error.
- **Dampak:** Batas konsentrasi bisa dilewati bila metadata tidak lengkap.
- **Usulan fix:** Kelas Forex wajib punya base; kosong → HALT (posisi) atau REJECT (proposal).
- **Test yang dibutuhkan:** Base `None` dan string kosong, untuk posisi dan proposal.

Reproduksi:

```rust
#[test]
fn poc03_forex_position_without_base_currency() {
    let (r, cm) = (rules(), cost_model());
    let p = vec![profile_with(aiges_domain::config::GAP_PROFILE_STATUS_CALIBRATED_OD22,
        vec![inst("EURUSD", Some(dec!(0.0020)), Some(dec!(0.0020))), inst("EURCHF", Some(dec!(0.0020)), Some(dec!(0.0020)))])];
    let run = |base: Option<String>| {
        let mut pos = open_long("EURCHF", "EUR", "CHF", dec!(0.32), dec!(1.1000), dec!(1.0999), dec!(1.1001), Some(dec!(1.0990)), 3600);
        pos.base_currency = base;
        let mut a = usd_account(dec!(10_000));
        a.open_positions = vec![pos];
        evaluate_portfolio_risk(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), a, aday()), &r, &cm, &p, &[],
            &[fxq("CHF", "USD", dec!(1.1), "2026-12-20T11:59:00Z")], GapProfileAccessMode::Production).unwrap()
    };
    let (with, without) = (run(Some("EUR".into())), run(None));
    println!("POC03 with base {:?} lot={} clusters={:?}", with.decision, with.lot_size, with.cluster_exposures);
    println!("POC03 none base {:?} lot={} clusters={:?} codes={:?}", without.decision, without.lot_size, without.cluster_exposures, without.reason_codes);
    assert!(without.lot_size <= with.lot_size, "missing base_currency must not relax the EUR cluster");
}
```

Bukti:

```text
with base Reduce lot=0.01 clusters={CHF: 38716.48, EUR: 39816.48, USD: 1100}
none base Allow  lot=0.29 clusters={CHF: 38716.48, EUR: 31900, USD: 31900}
```

### AUD-P0-RISK-05: Snapshot akun dan harga posisi tidak punya waktu; data basi tidak bisa ditolak

- **Status:** CONFIRMED (jejak kode)
- **Kategori:** REQUIREMENT_MISMATCH
- **Severity / prioritas:** Medium / P1
- **Lokasi:** `crates/risk-event/src/portfolio.rs:304 dan :258`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** PRD 8.5 dan ARCHITECTURE 10.1: data equity/exposure basi → `HALT`.
- **Actual:** `AccountPortfolioSnapshot` dan `OpenPositionRisk` tidak punya `as_of`. Hanya kurs FX yang punya umur maksimum. Fungsi tidak dapat membedakan equity 1 detik dari 3 hari.
- **Akar masalah:** Kontrak input tidak memuat waktu.
- **Dampak:** Rugi harian dan exposure bisa dihitung dari data lama tanpa tanda.
- **Usulan fix:** Tambah `as_of_utc` dan umur maksimum dari config; basi atau dari masa depan → HALT.
- **Test yang dibutuhkan:** Snapshot basi, tepat di batas umur, dan dari masa depan.

Reproduksi:

Jejak kode: baca field kedua struct; tidak ada timestamp, dan tidak ada reason code untuk snapshot basi.

Bukti:

```text
Daftar field di `portfolio.rs` (struct mulai :304 dan field harga :258).
```

### AUD-P0-RISK-06: Event Gate memberi CLEAR saat `prev_close` hilang

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG (fail-open)
- **Severity / prioritas:** Medium / P2
- **Lokasi:** `crates/risk-event/src/lib.rs:466`
- **Commit asal:** 4f348ca
- **Expected:** Cek shock yang tidak bisa dijalankan harus tercatat, minimal `WARNING`.
- **Actual:** `prev_close` kosong membuat cek shock dilewati. Hasilnya `Clear` dengan alasan "no suspension/shock detected", padahal cek tidak pernah berjalan. Jalur ini dipakai produksi (`runner.rs`). Parser BEI (`bei_eod_txt.rs:125`) dapat menghasilkan `None` dengan data quality `Fresh`. Alur parser sampai gate tidak dijalankan end-to-end.
- **Akar masalah:** `if let Some(prev)` tanpa cabang `None`; hal sama untuk high/low.
- **Dampak:** Bar tanpa harga penutupan sebelumnya lolos gate dengan klaim yang tidak benar.
- **Usulan fix:** `None` atau <= 0 → WARNING/LOCKOUT dengan alasan `shock_check_unavailable`.
- **Test yang dibutuhkan:** prev_close None/0, high/low None.

Reproduksi:

```rust
#[test]
    fn poc10_event_gate_missing_prev_close() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let run = |prev, h, l| {
            let b = test_decision_bar(d, prev, h, l, dec!(50), DataQuality::Fresh, None, None);
            evaluate_event_gate(d, Some(&b), &test_profile(), &[], &open_clock(d), &test_event_config())
        };
        let known = run(Some(dec!(100)), Some(dec!(100)), Some(dec!(50)));
        let missing = run(None, None, None);
        println!("POC10 known={:?} missing={:?} {:?}", known.event_decision, missing.event_decision, missing.reasons);
        assert_ne!(missing.event_decision, EventDecision::Clear);
    }
```

Bukti:

```text
POC10 known=Lockout missing=Clear ["venue trading calendar open, no suspension/shock detected"]
```

### AUD-P0-RISK-07: Corporate action yang belum diketahui saat keputusan ikut dipakai (look-ahead)

- **Status:** CONFIRMED
- **Kategori:** DATA_INTEGRITY_BUG
- **Severity / prioritas:** Low / P2
- **Lokasi:** `crates/risk-event/src/lib.rs:499`
- **Commit asal:** 8395b24
- **Expected:** Hanya event dengan `available_at <= decision_time` yang boleh dipakai.
- **Actual:** Gate hanya membandingkan `ex_date`. Runner mengirim semua corporate action tanpa filter. Event yang baru terbit 20 Feb 2021 mengubah keputusan 5 Feb 2021 menjadi `WARNING`. Batas 5 hari juga tertulis di kode, bukan di config.
- **Akar masalah:** Fungsi hanya menerima tanggal, bukan `decision_time`.
- **Dampak:** Label event historis tercemar. Kelayakan sinyal tidak berubah karena `WARNING` tetap lolos.
- **Usulan fix:** Saring dengan status point-in-time di `TimestampSet`; pindahkan jendela 5 hari ke config.
- **Test yang dibutuhkan:** Event diketahui sebelum, sesudah, dan tanpa `available_at`.

Reproduksi:

```rust
#[test]
    fn poc11_corporate_action_not_yet_known() {
        let d = NaiveDate::from_ymd_opt(2021, 2, 5).unwrap();
        let mut ts = TimestampSet::received(aiges_domain::utc_from_text("2026-12-15T10:00:00Z").unwrap());
        ts.available_at = Some(aiges_domain::utc_from_text("2021-02-20T03:00:00Z").unwrap());
        let ca = CorporateActionEvent {
            form_code: "E0X3".into(), form_name: "x".into(), data_id: None, data_version: 1, correction_from: None,
            canonical_instrument_id: serde_poc(), symbol: Symbol::new("BBCA").unwrap(), isin: None, issuer_name: None, issuer_status: None,
            action_type: aiges_domain::CorporateActionType::StockSplit, raw_jenis_form: "x".into(), letter_number: None, subject: None,
            submit_datetime: Some("2021-02-20T10:00:00".into()), effective_date: None, cum_date: None,
            ex_date: NaiveDate::from_ymd_opt(2021, 2, 8), dps_datetime: None, payment_date: None, ratio_numerator: None, ratio_denominator: None,
            is_post_ex_revision: true, source_product: "t".into(), source_file: "t".into(), timestamps: ts,
        };
        let b = test_decision_bar(d, Some(dec!(50)), Some(dec!(50)), Some(dec!(50)), dec!(50), DataQuality::Fresh, None, None);
        let e = evaluate_event_gate(d, Some(&b), &test_profile(), &[ca], &open_clock(d), &test_event_config());
        println!("POC11 {:?} {:?}", e.event_decision, e.reasons);
        assert_eq!(e.event_decision, EventDecision::Clear);
    }

    fn serde_poc() -> aiges_domain::CanonicalInstrumentId { aiges_domain::CanonicalInstrumentId::new("bei:BBCA").unwrap() }
```

Bukti:

```text
POC11 Warning ["within 5 days of corporate action E0X3 (ex_date=2021-02-08, post_ex_rev=true)"]
```

### AUD-P0-RISK-08: Quote dengan spread nol membuat evaluasi `Err`, bukan keputusan terstruktur

- **Status:** CONFIRMED
- **Kategori:** RUNTIME_BUG
- **Severity / prioritas:** Low / P2
- **Lokasi:** `crates/domain/src/decision.rs:364`
- **Commit asal:** 43cea81
- **Expected:** `ask == bid` adalah quote yang sah (adapter Exness hanya mengkarantina `ask < bid`). Kondisi tak valid menghasilkan HALT/REJECT yang tercatat.
- **Actual:** Syarat `ask > bid` ketat. Satu posisi ber-spread nol membuat seluruh `evaluate_portfolio_risk` mengembalikan `Err` tanpa assessment. Kasus `ask = 0` belum dijalankan, tetapi melewati cabang yang sama.
- **Akar masalah:** Batas `>` dan bukan `>=`; error biaya dilempar dengan `?`.
- **Dampak:** Fail-closed, tetapi entry terblokir tanpa catatan keputusan.
- **Usulan fix:** Terima `ask >= bid`; error quote posisi → HALT terstruktur.
- **Test yang dibutuhkan:** ask == bid, ask < bid, ask = 0, long dan short.

Reproduksi:

```rust
#[test]
fn poc07_zero_spread_quote_on_open_position() {
    let (r, cm, p) = (rules(), cost_model(), vec![default_profile()]);
    for (l, bid, ask) in [("equal", dec!(0.6599), dec!(0.6599)), ("ask=0", dec!(0.6599), dec!(0))] {
        let mut pos = audit_position(Some(dec!(0.6590)), 3600);
        pos.current_bid = bid; pos.current_ask = ask;
        let o = evaluate_portfolio_risk(&audit_request(pos), &r, &cm, &p, &[], &[], GapProfileAccessMode::Production);
        println!("POC07 {l}: {:?}", o.as_ref().map(|x| x.decision).map_err(|e| e.clone()));
        assert!(o.is_ok(), "{l}: expected a structured decision");
    }
}
```

Bukti:

```text
POC07 equal: Err("cost model error for open position AUDUSD: validation failure: spread component 'bid_ask' requires bid > 0 and ask > bid")
```

### AUD-P0-RISK-09: Instrumen proposal dan spec tidak dicocokkan

- **Status:** CONFIRMED
- **Kategori:** CONTRACT_VIOLATION
- **Severity / prioritas:** Low / P2
- **Lokasi:** `crates/risk-event/src/portfolio.rs:1219`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** Proposal dan `InstrumentRiskSpec` beda instrumen → REJECT.
- **Actual:** Proposal EURUSD dengan spec GBPUSD diterima. G diambil dari EURUSD, sedangkan cluster dari GBPUSD.
- **Akar masalah:** Dua sumber nama instrumen tanpa validasi.
- **Dampak:** Salah sambung di pemanggil tidak terdeteksi.
- **Usulan fix:** Cek kesamaan nama di awal Tier 1 dan portfolio.
- **Test yang dibutuhkan:** Beda instrumen → REJECT.

Reproduksi:

```rust
#[test]
fn poc08_proposal_and_spec_instrument_mismatch() {
    let (r, cm, p) = (rules(), cost_model(), vec![default_profile()]);
    let o = eval(&request_with(proposal_with(eurusd_proposal(), fx_spec("GBPUSD", "GBP", "USD"), 3600), usd_account(dec!(10_000)), aday()), &r, &cm, &p, &[]);
    println!("POC08 proposal=EURUSD spec=GBPUSD {:?} lot={} G={:?} clusters={:?}", o.decision, o.lot_size, o.proposal_gap_price, o.cluster_exposures);
    assert_eq!(o.decision, RiskDecision::Reject);
}
```

Bukti:

```text
POC08 proposal=EURUSD spec=GBPUSD Allow lot=0.29 G=Some(0.0020) clusters={GBP: 31900, USD: 31900}
```

### AUD-P0-RISK-10: Profil gap masih berlaku tepat di `valid_to`

- **Status:** CONFIRMED
- **Kategori:** CONTRACT_VIOLATION
- **Severity / prioritas:** Low / P3
- **Lokasi:** `crates/domain/src/config.rs:1420`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** ARCHITECTURE 10.3: `valid_from <= waktu keputusan < valid_until`.
- **Actual:** Kode memakai `decision_time > valid_to`, jadi batas akhir ikut berlaku.
- **Akar masalah:** Operator batas berbeda dari dokumen; `gap_for` (V1) sama.
- **Dampak:** Kecil: satu titik waktu.
- **Usulan fix:** Pakai `>=`.
- **Test yang dibutuhkan:** Tepat di batas dan sesaat sebelumnya.

Reproduksi:

```rust
#[test]
fn poc06_gap_profile_expires_at_valid_until() {
    let (r, cm) = (rules(), cost_model());
    let mut pr = default_profile();
    pr.valid_to = decision_time();
    let o = eval(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), usd_account(dec!(10_000)), aday()), &r, &cm, &[pr], &[]);
    println!("POC06 t==valid_to {:?}", o.decision);
    assert_eq!(o.decision, RiskDecision::Reject, "ARCH 10.3: t < valid_until");
}
```

Bukti:

```text
POC06 t==valid_to Allow
```

### AUD-P0-RISK-11: Loader menerima profil "calibrated" yang tidak memenuhi OD-22e

- **Status:** CONFIRMED
- **Kategori:** CONFIGURATION_BUG
- **Severity / prioritas:** Low / P2
- **Lokasi:** `crates/domain/src/config.rs:1552,1558`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** Status `calibrated_exploratory_od22` mensyaratkan kuantil 0,99 dan minimal 100 observasi.
- **Actual:** Profil dengan kuantil 0,50, `min_observations = 1`, dan 1 observasi lolos loader.
- **Akar masalah:** Ambang dibaca dari dokumen yang sedang diperiksa.
- **Dampak:** File yang salah edit bisa masuk jalur produksi. File yang ter-commit saat ini benar.
- **Usulan fix:** Untuk status calibrated, wajibkan 0,99 dan >= 100.
- **Test yang dibutuhkan:** Dua kasus penolakan loader.

Reproduksi:

```rust
#[test]
fn poc09_loader_accepts_weak_calibrated_profile() {
    let t = include_str!("../../../../config/gap_profile.exness_fx_h1_v0_1.toml")
        .replace("quantile = \"0.99\"", "quantile = \"0.50\"")
        .replace("min_observations = 100", "min_observations = 1")
        .replace("observations = 409", "observations = 1");
    let l = load_gap_profile_v2_from_str(&t);
    println!("POC09 {:?}", l.as_ref().map(|x| (x.status.clone(), x.quantile, x.min_observations)));
    assert!(l.is_err(), "OD-22e: calibrated status needs q=0.99 and >=100 obs");
}
```

Bukti:

```text
POC09 Ok(("calibrated_exploratory_od22", 0.50, 1))
```

### AUD-P0-RISK-12: Dua kurs FX dengan waktu sama: hasil tergantung urutan input

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG
- **Severity / prioritas:** Low / P3
- **Lokasi:** `crates/risk-event/src/tier1.rs:229`
- **Commit asal:** 2872c30 (PR #58)
- **Expected:** Hasil deterministik terhadap urutan.
- **Actual:** Kurs pertama yang menang.
- **Akar masalah:** Tidak ada tie-break pada `as_of` yang sama.
- **Dampak:** Lot bisa berbeda antar-run bila urutan sumber berubah.
- **Usulan fix:** Kurs bertentangan di waktu sama → ambil yang konservatif atau fail-closed.
- **Test yang dibutuhkan:** Dua urutan input.

Reproduksi:

```rust
#[test]
fn poc12_fx_tie_order() {
    let a = fxq("USD", "IDR", dec!(16000), "2026-12-20T11:59:00Z");
    let b = fxq("USD", "IDR", dec!(17000), "2026-12-20T11:59:00Z");
    let x = resolve_fx_rate("USD", "IDR", decision_time(), &[a.clone(), b.clone()]).unwrap().0;
    let y = resolve_fx_rate("USD", "IDR", decision_time(), &[b, a]).unwrap().0;
    println!("POC12 {x} vs {y}");
    assert_eq!(x, y);
}
```

Bukti:

```text
POC12 16000 vs 17000
```

### AUD-P0-RISK-13: FX cost model hilang: posisi terbuka tercatat exposure 0, hasil REJECT bukan HALT

- **Status:** CONFIRMED
- **Kategori:** LOGIC_BUG
- **Severity / prioritas:** Low / P3
- **Lokasi:** `crates/risk-event/src/portfolio.rs:950`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** Posisi terbuka yang tidak bisa dinilai → HALT.
- **Actual:** Hanya FX mata uang quote yang diperiksa. Bila FX cost model hilang, exposure posisi 0 dan akun tidak HALT. Proposal tetap `Reject` di Tier 1 karena kurs yang sama, jadi tidak ada entry yang lolos.
- **Akar masalah:** Pemeriksaan memakai field `fx_quote_to_account`, bukan reason code.
- **Dampak:** Assessment tersimpan dengan exposure palsu 0.
- **Usulan fix:** Periksa reason code FX di breakdown.
- **Test yang dibutuhkan:** FX cost model hilang dengan quote = mata uang akun.

Reproduksi:

```rust
#[test]
fn poc04_missing_cost_model_fx_on_open_position_halts() {
    let (r, cm) = (rules(), cost_model());
    let p = vec![default_profile()];
    let mut a = usd_account(dec!(10_000));
    a.account_currency = "EUR".into();
    let mut pos = audit_position(Some(dec!(0.6590)), 3600);
    pos.quote_currency = "EUR".into();
    a.open_positions = vec![pos];
    let o = evaluate_portfolio_risk(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), a, aday()), &r, &cm, &p, &[], &[], GapProfileAccessMode::Production).unwrap();
    println!("POC04 {:?} {:?} pos_codes={:?} forward={} notional={}", o.decision, o.reason_codes, o.open_positions[0].reason_codes, o.forward_exposure_open_total, o.open_positions[0].notional_now);
    assert_eq!(o.decision, RiskDecision::Halt);
}
```

Bukti:

```text
POC04 Reject ["fx_conversion_unavailable"] pos_codes=["fx_conversion_unavailable"] forward=0 notional=0
```

### AUD-P0-RISK-14: Saat anchor basi, catatan `daily_loss` berisi Normal dan rugi 0

- **Status:** CONFIRMED
- **Kategori:** DATA_QUALITY_BUG
- **Severity / prioritas:** Low / P3
- **Lokasi:** `crates/risk-event/src/portfolio.rs:1081 (cek anchor :1122)`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** Rugi hari ini tidak diketahui, dan tercatat demikian.
- **Actual:** Keputusan `Halt` benar, tetapi field `daily_loss` memakai anchor yang digulir diam-diam: start 9.000, rugi 0, Normal. `evaluate_daily_loss` yang publik juga masih menggulir sendiri.
- **Akar masalah:** Fix A3 menambah cek setelah assessment harian dibuat.
- **Dampak:** UI atau ledger yang membaca `daily_loss` menampilkan data salah. Pemanggil langsung `evaluate_daily_loss` masih fail-open.
- **Usulan fix:** Jangan menggulir di `evaluate_daily_loss`; kembalikan status tidak diketahui.
- **Test yang dibutuhkan:** Panggil langsung dengan anchor kemarin.

Reproduksi:

```rust
#[test]
fn poc14_stale_anchor_audit_record() {
    let (r, cm, p) = (rules(), cost_model(), vec![default_profile()]);
    let mut a = usd_account(dec!(9_000));
    a.equity_day_start = dec!(10_000);
    let o = eval(&request_with(proposal_with(eurusd_proposal(), eurusd_spec(), 3600), a, aday().pred_opt().unwrap()), &r, &cm, &p, &[]);
    println!("POC14 {:?} {:?} daily={:?} start={} loss={} cap={}", o.decision, o.reason_codes, o.daily_loss.status, o.daily_loss.equity_day_start, o.daily_loss.current_loss, o.remaining_hard_capacity);
    assert_ne!(o.daily_loss.status, DailyLossStatus::Normal);
}
```

Bukti:

```text
POC14 Halt ["daily_anchor_stale"] daily=Normal start=9000 loss=0 cap=450.00
```

### AUD-P0-RISK-15: Forward exposure memuat setengah spread, berbeda dari definisi PRD

- **Status:** CONFIRMED (jejak kode)
- **Kategori:** REQUIREMENT_MISMATCH
- **Severity / prioritas:** Low / P3
- **Lokasi:** `crates/risk-event/src/portfolio.rs:808`
- **Commit asal:** a1b498e (PR #70)
- **Expected:** PRD 8.5: jarak dari bid/ask sekarang ke SL + slippage keluar + komisi keluar.
- **Actual:** Kode menambah setengah spread, padahal jarak sudah diukur dari sisi keluar. Arahnya konservatif.
- **Akar masalah:** Helper biaya proposal dipakai ulang untuk posisi terbuka.
- **Dampak:** Kapasitas sedikit lebih kecil dari definisi.
- **Usulan fix:** Owner memilih: ubah kode atau ubah definisi PRD.
- **Test yang dibutuhkan:** Angka tangan sesuai pilihan owner.

Reproduksi:

Jejak: test repo `audit_short_side_open_position_and_proposal_match_hand_calculation` menghitung biaya keluar `3.31 + 3.50 + 10.00`; angka 10,00 adalah setengah spread.

Bukti:

```text
20,681 di kode; 19,681 menurut definisi PRD.
```

### AUD-P0-RISK-16: Risk universal B-04 belum dipanggil jalur produksi

- **Status:** CONFIRMED (sudah diketahui)
- **Kategori:** INTEGRATION_LIMITATION
- **Severity / prioritas:** Medium / P1
- **Lokasi:** `apps/worker/src/runner.rs:726`
- **Commit asal:** dafb2aa
- **Expected:** STATUS menyatakan B-04 `Selesai`; pembaca bisa mengira FR-RISK-04/16/17/19 sudah berlaku.
- **Actual:** Runner hanya memanggil `evaluate_risk` lama dengan `PortfolioState::empty`. `evaluate_tier1_risk` dan `evaluate_portfolio_risk` hanya dipanggil dari dalam crate dan test. `P0B-03-audit.md` Bab 4 sudah mencatat hal ini untuk portfolio, tetapi baris STATUS tidak.
- **Akar masalah:** Integrasi dijadwalkan di P0C-02.
- **Dampak:** Batas rugi harian, risiko gabungan, cluster, dan stres belum melindungi apa pun di jalur nyata.
- **Usulan fix:** Tulis keterbatasan ini di baris B-04 STATUS; wajibkan pemanggil di P0C-02.
- **Test yang dibutuhkan:** Test integrasi simulator portfolio.

Reproduksi:

Jejak: grep pemanggil di seluruh workspace.

Bukti:

```text
Pemanggil di luar crate hanya `runner.rs:726,978` dan dua test worker, semuanya `evaluate_risk`.
```

Catatan tanpa ID (SUSPECTED): `InstrumentRiskSpec` tidak punya lot maksimum, padahal snapshot Exness mencatat `volume_max` 10 untuk saham dan 200 untuk sebagian besar major. Order besar akan ditolak broker, bukan dipotong.

## 6. Tabel mutasi

15 mutasi dijalankan dengan `cargo test -p aiges-risk-event --locked`: 3 tertangkap, 12 lolos, 0 gagal kompilasi. Semua sudah dikembalikan. Mutasi yang lolos adalah celah test, bukan bug.

| Mutasi | Hasil |
|---|---|
| Hard stop `>=` → `>` | Tertangkap |
| `margin_used` diabaikan di cap margin | Tertangkap |
| `worst_case_swap_charges` max → min | Tertangkap |
| SL sama dengan harga sekarang dianggap sah | **Lolos** |
| Forward exposure posisi terbuka tanpa FX | **Lolos** |
| Stressed exposure posisi terbuka tanpa FX | **Lolos** |
| Notional posisi terbuka tanpa FX | **Lolos** |
| Swap stress tanpa konversi mata uang | **Lolos** |
| Lot stres per trade tanpa swap | **Lolos** |
| Kalender dengan `recorded_at` masa depan dipakai | **Lolos** |
| Sesi non-UTC dianggap UTC | **Lolos** |
| Profil gap V2 dengan `recorded_at` masa depan dipakai (hanya test `aiges-risk-event` yang dijalankan) | **Lolos** |
| Cluster kosong tidak lagi memblokir | **Lolos** |
| Budget stres memakai equity awal hari | **Lolos** |
| Jendela corporate action 5 → 0 hari | **Lolos** |

Celah terbesar: test portfolio yang ada tidak punya posisi terbuka yang berhasil dikonversi dengan kurs selain 1.

## 7. Kepatuhan PRD

| FR | Status | File / catatan |
|---|---|---|
| FR-RISK-01 | Sebagian | Config berversi dan ber-hash; pencatatan perubahan tidak diperiksa |
| FR-RISK-02, 03, 05, 06, 15 | Ada di fungsi murni | `tier1.rs`; signal reversal ditolak sampai OD-21 |
| FR-RISK-04 | Sebagian | `portfolio.rs`; temuan 01, 05, 14 |
| FR-RISK-09 | Sebagian | Temuan 03 |
| FR-RISK-16 | Ada di fungsi murni | Temuan 15 |
| FR-RISK-17 | Ada di fungsi murni | Temuan 04 |
| FR-RISK-19 | Sebagian | Temuan 02, 03, 10 |
| FR-RISK-20 | Sebagian (fase P0-C) | Temuan 04 |
| FR-EVENT-02, 03 | Sebagian | `lib.rs`; hanya IDX harian; B-05 belum mulai |
| FR-EVENT-08 | Ada | `deferred_no_provider` tercatat |

FR-RISK-04, 16, 17, dan 19 belum berlaku di jalur produksi (temuan 16).

## 8. Kepatuhan ARCHITECTURE

- Sesuai: `risk-event` hanya bergantung pada `domain`, tanpa I/O dan jam sistem; uang memakai `Decimal`; threshold risk dari config ber-hash; `ResearchOutput` tidak diubah.
- Tidak sesuai: batas akhir masa berlaku profil (temuan 10); validasi data akun basi (temuan 05); jendela 5 hari corporate action tertulis di kode (temuan 07).

## 9. Perbaikan yang dibutuhkan

1. Sebelum P0C-02 memakai `evaluate_portfolio_risk`: temuan 01, 03, 05, lalu 02 dan 04.
2. Jalur produksi sekarang: temuan 06 dan 07.
3. Tambah test portfolio dengan kurs bukan 1 (JPY, GBP, akun IDR) dan test `recorded_at` masa depan.
4. Perjelas baris B-04 di STATUS (temuan 16).
5. Sisanya bisa digabung dalam satu batch kecil.

## 10. Verdict domain

**PASS WITH LIMITATIONS.** Aritmetika uang cocok dengan hitungan ulang independen pada 6.000 kasus, dan tidak ada temuan Critical. Ada satu temuan High: hard stop tidak mengunci hari, sehingga acceptance FR-RISK-04 belum terpenuhi. Dampaknya tertahan karena mesin ini belum dipanggil produksi. Verdict berubah menjadi FAIL bila `evaluate_portfolio_risk` disambungkan sebelum temuan 01 diperbaiki.
