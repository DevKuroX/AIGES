# Audit P0 — domain STORAGE

**Verdict: FAIL.** 23 temuan: 5 High, 13 Medium, 5 Low. Semuanya CONFIRMED (22 dengan test yang dijalankan, 1 dengan trace kode).

Semua hasil di bawah dijalankan di target terisolasi `<audit>/t-STORAGE`. Hasil awal dari target bersama tidak dipakai.

## 1. Komponen yang diaudit
Commit `4d2156ced58e`, worktree `<audit>/wt-STORAGE`.
- `crates/storage/src/`: `lib.rs`, `migrations.rs`, `jobs.rs`, `teams.rs`, `intraday.rs`, `exit_events.rs`, `tick_segments.rs` (dibaca penuh, termasuk test)
- `crates/storage/migrations/0001`–`0008`
- Pemanggil, dibaca sebagian: `apps/worker/src/{runner,daemon,recorder_runner,main}.rs`, `crates/domain/src/{job,exit_event,provenance,numeric}.rs`

## 2. Laporan lama yang diverifikasi
| Klaim | Hasil |
|---|---|
| T0-15: migrasi atomik, rerun no-op, versi lebih baru dan DB tanpa versi ditolak | Terkonfirmasi untuk satu proses (test + M14). Tidak untuk dua proses bersamaan |
| T0-15: raw dan ledger immutable | **Ditolak sebagian**: UPDATE/DELETE ditolak, REPLACE lolos, dan record keputusan tidak dilindungi |
| ADR-031: desimal bolak-balik tanpa kehilangan | Terkonfirmasi, termasuk 28 digit dan nilai maksimum |
| T0-16: idempotency, retry terbatas, timeout, late result | Terkonfirmasi untuk status terminal. Cancel setelah crash dan late result antar-attempt gagal |
| F-37: segmen rusak tidak di-append lagi | Terkonfirmasi untuk segmen yang sudah terindeks. Sisa kasus: file tanpa baris indeks dan retry setelah indeks gagal |
| F-35 (dua timestamp, v1 tetap terbaca), F-36 (`tick_rejections`), P0A-10-A1 | Terkonfirmasi lewat test yang ada |
| P0A-01 "13/13" dan P0A-10 "14/14 segmen utuh" | **Tak terverifikasi**: angka berasal dari scan yang tidak bisa melihat frame hilang di batas frame |
| B-10: setiap delivery exit event tercatat | **Ditolak** untuk `event_id` yang dipakai ulang |
| P0A-03: `available_at` = penutupan bar | Benar di adapter, **hilang** di storage |
| P0B-02-A2 (gerbang admission belum dipanggil) | Masih Open; tidak dilaporkan ulang |

## 3. Bukti test
| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-storage --locked` (kode bersih) | 49 lulus, 0 gagal, 1 ignored |
| `cargo test -p aiges-worker --locked --lib --test a06_exness_backfill --test t0_16_engine_host --test t0_17_synthetic_fixture` | 36 lulus, 0 gagal |
| Probe audit di `aiges-storage` | 27 probe: 26 gagal sesuai dugaan bug, 1 lulus (desimal) |
| Repro end-to-end `audit_storage_e2e` lewat `run_cli_job` | Keputusan run pertama tertimpa |

Dua probe (`p20`, `p20b`) menunjuk bug yang sama; beberapa temuan memakai dua probe.

**Tidak dibuktikan:** listrik padam sungguhan, perilaku di Windows, data live/broker, beban DB besar, suite worker lain (`t0_18`, `p0a_vertical_slice`), dan trigger REPLACE pada tabel selain raw dan ledger.

## 4. PoC / runtime
- End-to-end: DB file baru, fixture sintetis (`source_product` diganti agar terbaca job SAKSI), lalu job `RunSaksiShadow` dua kali dengan equity 100.000.000 dan 1.000.000.
- `strace`: file `.atks` ditulis tanpa satu pun `fsync`/`fdatasync`, sedangkan WAL SQLite di-fsync 12 kali.
- Tidak ada koneksi ke broker.

## 5. Temuan
Helper yang dipakai semua test ada di Lampiran A.

### AUD-P0-STORAGE-01 — Decision record yang sudah dirujuk Evidence Ledger bisa tertimpa run berikutnya
- **Status:** CONFIRMED (jalur nyata) · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P0
- **Lokasi:** `crates/storage/src/lib.rs:1544` (`INSERT OR REPLACE INTO evaluated_research_records`); `migrations/0001_universal_schema.sql:288` (tanpa trigger); jalur nyata `apps/worker/src/runner.rs:1008`
- **Commit asal:** `8395b24`
- **Expected:** FR-SAKSI-06/NFR-05: snapshot keputusan append-only; keputusan run lama dapat direkonstruksi dari ledger.
- **Actual:** `signal_id` hanya dari engine/pattern/listing/tanggal, tidak dari equity atau rules. Job SAKSI kedua dengan equity lain me-REPLACE keputusan run pertama. Ledger lama tetap `primary_*`, tetapi record keputusannya kini `REJECT` / `eligible=0`. `audit_saksi_ledger_integrity` tetap melaporkan 0 orphan. UPDATE langsung juga diterima.
- **Akar masalah:** REPLACE dipakai sebagai upsert; tabel keputusan tidak dianggap bagian evidence; identitas keputusan tidak memuat run/config.
- **Dampak:** Rekonstruksi hasil lama menghasilkan keputusan yang salah tanpa tanda. Commit evaluasi terjadi sebelum `persist_saksi_run`, jadi keputusan sudah tertimpa walau penyimpanan ledger kemudian gagal.
- **Usulan fix:** Jadikan insert-only: kunci `(signal_id, hash payload)` atau `run_id`; payload identik = idempotent, payload beda = record baru. Tambah trigger UPDATE/DELETE. Satukan evaluasi dan ledger dalam satu transaksi.
- **Test yang dibutuhkan:** Dua run SAKSI beda equity pada satu DB: keputusan run pertama tetap utuh.

**Reproduksi:**
```rust
#[test]
fn p01_ledger_referenced_decision_must_not_be_overwritten() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_research_evaluation(&[], &[record("ALLOW", "rules-A")]).unwrap();
    s.conn.execute_batch(LEDGER).unwrap();
    let second = s.persist_research_evaluation(&[], &[record("REJECT", "rules-B")]);
    let (risk, payload): (String, String) = s.conn.query_row(
        "SELECT risk_decision, payload_json FROM evaluated_research_records WHERE signal_id='signal-1'",
        [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    println!("second write={second:?} risk now={risk} rulesA_kept={}", payload.contains("rules-A"));
    println!("integrity audit={:?}", s.audit_saksi_ledger_integrity("run-1").unwrap());
    assert_eq!(risk, "ALLOW", "decision under ledger run-1 was replaced");
}
#[test]
fn p01b_direct_update_and_delete_on_decision() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_research_evaluation(&[], &[record("ALLOW", "rules-A")]).unwrap();
    s.conn.execute_batch(LEDGER).unwrap();
    let r = s.conn.execute("UPDATE evaluated_research_records SET payload_json='{}'", []);
    assert!(r.is_err(), "UPDATE accepted: {r:?}");
}
```
Repro jalur nyata (`apps/worker/tests/audit_storage_e2e.rs`, jalankan dengan `AUD_DB=<path baru>`):
```rust
//! AUDIT ONLY: real SAKSI job path twice on one DB with a different account equity.
use aiges_data::{synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED};
use aiges_domain::{utc_from_text, DataOriginClass, FixedClock, JobType};
use aiges_storage::SqliteMarketStore;
use aiges_worker::{fetch_for_research_saksi, runner::run_cli_job};

#[test]
fn second_saksi_run_rewrites_decisions_of_first_ledger() {
    let path = std::path::PathBuf::from(std::env::var("AUD_DB").unwrap());
    let req = HistoricalRequest { source: "synthetic_fixture".into(), origin_class: DataOriginClass::SyntheticFixture,
        received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap() };
    let mut b = fetch_for_research_saksi(&SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED), &req).unwrap();
    for x in &mut b.daily_bars { x.source_product = "idx_equity_eod_professional".into(); }
    let mut s = SqliteMarketStore::open(&path).unwrap();
    s.persist_ingestion(&b.provenance, &b.artifacts, &b.instruments, &b.daily_bars, &b.index_bars,
        &b.corporate_actions, &b.trading_states, &b.quarantine).unwrap();
    let clock = FixedClock::new(utc_from_text("2030-01-01T00:00:00Z").unwrap());
    let cfg = |n: &str| format!("{}/../../config/{n}", env!("CARGO_MANIFEST_DIR"));
    let d = synthetic_decision_date().to_string();
    let c = rusqlite_dump();
    for equity in ["100000000", "1000000"] {
        let payload = serde_json::json!({"start_date": d, "end_date": d, "decision_time": format!("{d}T09:00:00Z"),
            "equity_idr": equity, "horizon_bars": 10,
            "rules_config": cfg("master_rules.idx_exploratory_p0.toml"),
            "cost_model_config": cfg("cost_model.idx_exploratory_v0_2.toml"),
            "market_profile_config": cfg("market_profile.idx_equity_v0_1.toml"),
            "event_gate_config": cfg("event_gate.idx_exploratory_v0_1.toml")});
        let out = run_cli_job(JobType::RunSaksiShadow, payload, vec!["x".into()], &mut s, &clock).unwrap();
        println!("equity={equity} job={:?}", out.job.status);
        c(&path);
    }
}
fn rusqlite_dump() -> impl Fn(&std::path::Path) {
    |p| {
        let py = r#"
import sqlite3,sys,json
c=sqlite3.connect(sys.argv[1])
for r in c.execute("select signal_id,risk_decision,eligible_for_saksi_primary,planned_risk_idr,json_extract(payload_json,'$.risk.equity_idr') from evaluated_research_records where research_decision like '%CANDIDATE%' order by 1"): print('  decision',r)
for r in c.execute("select run_id,signal_id,cohort,outcome,planned_risk_idr from saksi_evidence_ledger order by run_id,signal_id,cohort"): print('  ledger  ',r)
"#;
        let o = std::process::Command::new("python3").args(["-I", "-c", py]).arg(p).output().unwrap();
        println!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}
```
**Bukti:**
```text
equity=100000000  decision sig-209ebc9b7cf135c5 ALLOW  eligible=1 planned_risk=856575
equity=1000000    decision sig-209ebc9b7cf135c5 REJECT eligible=0 planned_risk=0      <- record yang sama tertimpa
ledger saksi-17401e1663792017 / sig-209ebc9b7cf135c5 / primary_signal_quality / planned_risk=856575  (tetap ada)
p01 : second write=Ok(()) risk now=REJECT rulesA_kept=false ; integrity audit=(1, 0)
p01b: UPDATE accepted: Ok(1)
```

### AUD-P0-STORAGE-02 — Startup scan melaporkan "intact" walau frame hilang, dan file `.atks` tidak pernah di-fsync
- **Status:** CONFIRMED · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** High · **Prioritas:** P0
- **Lokasi:** `crates/storage/src/tick_segments.rs:481-535` (scan), `:283` (file kosong = tidak corrupt), `:427` (`flush()` bukan fsync)
- **Commit asal:** `b3c6b6c`
- **Expected:** FR-DATA-11: segmen terpotong terdeteksi dan ditandai.
- **Actual:** Scan hanya memeriksa isi file. `tick_frames`/`frame_count` di SQLite tidak dibandingkan. File terpotong tepat di batas frame, bahkan file 0 byte, dihitung `intact` dan status tetap `ACTIVE`.
- **Akar masalah:** Indeks tidak dipakai sebagai pembanding; durabilitas SQLite (fsync) dan file tick (tanpa fsync) berbeda.
- **Dampak:** Saat listrik padam, indeks bisa bertahan sementara isi file hilang, dan itulah kasus yang tidak terlihat scan. Skenario listrik padam sendiri TIDAK diuji; yang dibuktikan adalah ketiadaan fsync dan scan yang buta.
- **Usulan fix:** `sync_data()` sebelum commit indeks; saat scan cocokkan jumlah frame, `file_offset+byte_len`, dan sha dengan `tick_frames`.
- **Test yang dibutuhkan:** Potong di batas frame dan file 0 byte harus menjadi `TRUNCATED_RECOVERED`.

**Reproduksi:**
```rust
#[test]
fn p09_scan_must_detect_lost_frames_at_boundary_and_empty_file() {
    let d = tmp("scan");
    let mut s = SqliteMarketStore::open(&d.join("a.sqlite")).unwrap();
    app(&mut s, &d, "A", &[1, 2]).unwrap();
    let one = std::fs::metadata(d.join("A.atks")).unwrap().len();
    app(&mut s, &d, "A", &[3, 4]).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(d.join("A.atks")).unwrap();
    f.set_len(one).unwrap();
    let r1 = s.scan_and_verify_tick_segments_on_startup(&d).unwrap();
    println!("cut at boundary: {r1:?}");
    f.set_len(0).unwrap();
    let r2 = s.scan_and_verify_tick_segments_on_startup(&d).unwrap();
    let idx: (i64, i64, String) = s.conn.query_row("SELECT frame_count, record_count, status FROM tick_segments", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    println!("empty file: {r2:?} index(frames,records,status)={idx:?}");
    assert!(r1.intact_segments == 0 && r2.intact_segments == 0, "lost frames reported intact");
}
```
**Bukti:**
```text
cut at boundary: intact_segments: 1, truncated_or_corrupt_segments: [], total_verified_ticks: 2
empty file:      intact_segments: 1, truncated_or_corrupt_segments: [], total_verified_ticks: 0
index(frames,records,status)=(2, 4, "ACTIVE")
strace fsync per file: a.sqlite-wal 12, a.sqlite 2, a.sqlite-journal 2, direktori 2, A.atks 0
```

### AUD-P0-STORAGE-03 — Revisi bar intraday dari provider dibuang diam-diam sebagai "duplicate"
- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P0
- **Lokasi:** `crates/storage/src/intraday.rs:247`
- **Commit asal:** `28ad582`
- **Expected:** ARCH 7.6 / FR-DATA-06: koreksi menjadi record baru yang berelasi.
- **Actual:** Nilai berbeda untuk kunci yang sama diabaikan dan masuk `observations_duplicate_ignored`. Tidak ada record koreksi, karantina, atau error.
- **Akar masalah:** `INSERT OR IGNORE` tidak membedakan duplikat identik dari revisi.
- **Dampak:** Riset memakai harga lama dan tidak tahu bahwa provider merevisi. Uji revisi data PoC-05 #6 juga tidak bisa terlihat lewat jalur ini.
- **Usulan fix:** Bandingkan nilai saat konflik: identik = duplikat; beda = simpan revisi dengan `corrects`.
- **Test yang dibutuhkan:** Backfill ulang dengan close berbeda harus terlihat sebagai revisi.

**Reproduksi:**
```rust
#[test]
fn p04_intraday_revision_must_not_be_silently_ignored() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    page(&mut s, "r1", "a1", intraday(dec!(1.05), DataQuality::Fresh)).unwrap();
    let out = page(&mut s, "r2", "a2", intraday(dec!(1.09), DataQuality::Fresh));
    println!("second={out:?}");
    let rows = s.load_intraday_bars(&ListingId::new("exness:EXNESS:EURUSD").unwrap(), "H1").unwrap();
    println!("closes={:?}", rows.iter().map(|r| r.close).collect::<Vec<_>>());
    let q: i64 = s.conn.query_row("SELECT COUNT(*) FROM quarantine_records", [], |r| r.get(0)).unwrap();
    assert!(rows.len() == 2 || q > 0 || out.is_err(), "revision 1.05->1.09 dropped as 'duplicate'");
}
```
**Bukti:**
```text
second=Ok(observations_inserted: 0, observations_duplicate_ignored: 1, quarantine_inserted: 0)
closes=[1.05]   (nilai baru 1.09 hilang)
```

### AUD-P0-STORAGE-04 — Koreksi bar harian/index menimpa observasi lama
- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P0
- **Lokasi:** `crates/storage/src/lib.rs:392` dan `:448` (`INSERT OR REPLACE`); `migrations/0001_universal_schema.sql:142,174`
- **Commit asal:** `8395b24`
- **Expected:** FR-DATA-06: "koreksi tidak menimpa record lama".
- **Actual:** Record lama hilang; keputusan pada waktu lampau tidak lagi melihat nilai yang saat itu diketahui.
- **Akar masalah:** Primary key tanpa versi/`available_at`, ditulis dengan REPLACE.
- **Dampak:** Replay point-in-time setelah koreksi berubah. Jalur yang ada sekarang adalah ingest BEI (slice IDX lama).
- **Usulan fix:** Tabel append-only berversi dengan `corrects`; pembaca memilih versi terbaru yang tersedia pada `decision_time`.
- **Test yang dibutuhkan:** Koreksi + pembacaan sebelum dan sesudah waktu koreksi.

**Reproduksi:**
```rust
#[test]
fn p03_daily_bar_correction_must_not_overwrite_old_record() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    ingest_bars(&mut s, "r1", &[bar(dec!(100), "2021-01-04T10:00:00Z", "2021-01-04T10:00:00Z")]);
    ingest_bars(&mut s, "r2", &[bar(dec!(90), "2021-02-01T10:00:00Z", "2021-02-01T10:00:00Z")]);
    let rows = s.load_daily_bars_by_source("src").unwrap();
    println!("rows={} closes={:?}", rows.len(), rows.iter().map(|b| b.close).collect::<Vec<_>>());
    // Decision at 2021-01-05 legitimately knew close=100.
    let at = t("2021-01-05T00:00:00Z");
    let known: Vec<_> = rows.iter().filter(|b| b.timestamps.point_in_time(at) == PointInTime::Available).map(|b| b.close).collect();
    println!("known at 2021-01-05 = {known:?}");
    assert_eq!(known, vec![dec!(100)], "original observation lost");
}
```
**Bukti:**
```text
rows=1 closes=[90]
known at 2021-01-05 = []   (seharusnya [100])
```

### AUD-P0-STORAGE-05 — `available_at`, `event_time`, turnover, dan trade_count hilang saat bar intraday disimpan
- **Status:** CONFIRMED · **Kategori:** REQUIREMENT_MISMATCH · **Severity:** High · **Prioritas:** P0
- **Lokasi:** `crates/storage/migrations/0004_intraday_bars.sql`; `crates/storage/src/intraday.rs:247`; `StoredIntradayRow` `intraday.rs:71`
- **Commit asal:** `28ad582`
- **Expected:** ARCH 7.5 dan FR-DATA-02: timestamp kejadian/publikasi/diterima/tersedia tersimpan.
- **Actual:** Kolomnya tidak ada. Adapter Binance mengisi `available_at`, `event_time`, turnover, trade_count (`binance/adapter.rs:426-448`), lalu storage membuangnya tanpa error. `received_at` tersimpan tetapi tidak dikembalikan loader.
- **Akar masalah:** Migrasi 0004 dibuat untuk Exness H1 dan tidak diperluas ketika Binance masuk (#73).
- **Dampak:** Klaim "available_at = penutupan bar" hanya berlaku di memori; pembacaan point-in-time dari DB tidak mungkin.
- **Usulan fix:** Migrasi baru menambah kolom, dan loader mengembalikannya.
- **Test yang dibutuhkan:** Round-trip semua field `TimestampSet` + volume.

**Reproduksi:**
```rust
#[test]
fn p05_intraday_schema_must_keep_timestamps_and_fields() {
    let s = SqliteMarketStore::open_in_memory().unwrap();
    let mut st = s.conn.prepare("SELECT name FROM pragma_table_info('intraday_bars')").unwrap();
    let cols: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
    let missing: Vec<_> = ["event_time", "source_published_at", "available_at", "recorded_at", "turnover", "trade_count"]
        .into_iter().filter(|c| !cols.iter().any(|x| x == c)).collect();
    assert!(missing.is_empty(), "dropped on persist: {missing:?}");
}
```
**Bukti:**
```text
dropped on persist: ["event_time", "source_published_at", "available_at", "recorded_at", "turnover", "trade_count"]
```

### AUD-P0-STORAGE-06 — Bar dengan kualitas DELAYED/INVALID/PROVIDER_UNAVAILABLE hilang dan dihitung duplikat
- **Status:** CONFIRMED (laten) · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/migrations/0004_intraday_bars.sql:31-33`; `crates/storage/src/intraday.rs:247`
- **Commit asal:** `28ad582`
- **Expected:** Semua nilai `DataQuality` domain dapat disimpan, atau ditolak dengan error.
- **Actual:** CHECK tidak memuat tiga nilai itu (dan memuat `SUSPECT` yang tidak dikenal domain). `OR IGNORE` juga menelan pelanggaran CHECK, jadi baris hilang dengan hasil `Ok`.
- **Akar masalah:** Enum SQL dan enum domain berbeda; `OR IGNORE` terlalu luas.
- **Dampak:** Adapter sekarang hanya memberi FRESH/GAP untuk bar, jadi belum terjadi di jalur nyata.
- **Usulan fix:** Selaraskan CHECK; ganti ke `ON CONFLICT(kunci) DO NOTHING` agar CHECK tetap error.
- **Test yang dibutuhkan:** Test semua varian enum.

**Reproduksi:**
```rust
#[test]
fn p06_every_domain_data_quality_must_be_storable_intraday() {
    let mut lost = vec![];
    for q in [DataQuality::Fresh, DataQuality::Delayed, DataQuality::Stale, DataQuality::Gap,
        DataQuality::Invalid, DataQuality::Quarantined, DataQuality::ProviderUnavailable] {
        let mut s = SqliteMarketStore::open_in_memory().unwrap();
        let out = page(&mut s, "r1", "a1", intraday(dec!(1.05), q));
        let n = s.load_intraday_bars(&ListingId::new("exness:EXNESS:EURUSD").unwrap(), "H1").unwrap().len();
        println!("{} -> {out:?} rows={n}", q.as_str());
        if n == 0 { lost.push(q.as_str()); }
    }
    assert!(lost.is_empty(), "bar silently lost for: {lost:?}");
}
```
**Bukti:**
```text
DELAYED / INVALID / PROVIDER_UNAVAILABLE -> inserted: 0, duplicate_ignored: 1, rows=0
```

### AUD-P0-STORAGE-07 — `INSERT OR REPLACE` menembus trigger append-only
- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/lib.rs:180-207` (tidak ada `PRAGMA recursive_triggers`); trigger di 0001/0003/0007/0008
- **Commit asal:** `6c0c647`
- **Expected:** ARCH 8.1: raw dan ledger dilindungi dari perubahan.
- **Actual:** Trigger `BEFORE DELETE` tidak jalan untuk REPLACE karena `recursive_triggers=0`. Isi ledger, `saksi_runs`, dan `raw_artifacts` berubah.
- **Akar masalah:** Perilaku bawaan SQLite tidak ditutup.
- **Dampak:** Tidak ada kode sekarang yang memakai REPLACE pada tabel ini, jadi ini lubang pertahanan, bukan kerusakan aktif. Tabel append-only lain memakai pola trigger yang sama (tidak diuji satu per satu).
- **Usulan fix:** `PRAGMA recursive_triggers=ON` di setiap open, ditambah trigger `BEFORE INSERT ... WHEN EXISTS` karena pragma hanya berlaku per koneksi.
- **Test yang dibutuhkan:** REPLACE pada setiap tabel append-only harus ditolak.

**Reproduksi:**
```rust
#[test]
fn p02_replace_must_not_bypass_append_only_triggers() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_research_evaluation(&[], &[record("ALLOW", "rules-A")]).unwrap();
    s.conn.execute_batch(LEDGER).unwrap();
    let rt: i64 = s.conn.query_row("PRAGMA recursive_triggers", [], |r| r.get(0)).unwrap();
    println!("recursive_triggers={rt}");
    let mut bypassed = vec![];
    let r = s.conn.execute_batch(&LEDGER.replace("INSERT INTO saksi_evidence", "INSERT OR REPLACE INTO saksi_evidence")
        .replace("INSERT INTO saksi_runs", "INSERT OR REPLACE INTO saksi_runs")
        .replace("'-51'", "'999'").replace("'sl_hit'", "'tp_hit'"));
    let (o, p): (String, String) = s.conn.query_row(
        "SELECT outcome, net_pnl_idr FROM saksi_evidence_ledger", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    println!("ledger replace={r:?} outcome={o} pnl={p}");
    if o != "sl_hit" { bypassed.push("saksi_evidence_ledger/saksi_runs"); }
    ingest_bars(&mut s, "r", &[]);
    let ins = |v: &str| format!("INSERT OR REPLACE INTO raw_artifacts VALUES ('a','r','p','s','f',1,'{v}','o','v','t','[]')");
    s.conn.execute(&ins("sha-1"), []).unwrap();
    let r = s.conn.execute(&ins("sha-2"), []);
    let sha: String = s.conn.query_row("SELECT sha256_hex FROM raw_artifacts", [], |r| r.get(0)).unwrap();
    println!("raw replace={r:?} sha={sha}");
    if sha != "sha-1" { bypassed.push("raw_artifacts"); }
    assert!(bypassed.is_empty(), "append-only bypassed via REPLACE: {bypassed:?}");
}
```
**Bukti:**
```text
recursive_triggers=0
ledger replace=Ok(()) outcome=tp_hit pnl=999
raw replace=Ok(1) sha=sha-2
```

### AUD-P0-STORAGE-08 — Append tick tidak atomik: gagal di indeks lalu retry membuat tick berikutnya tidak terbaca
- **Status:** CONFIRMED (tingkat API) · **Kategori:** PERSISTENCE_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/tick_segments.rs:396-433`
- **Commit asal:** `b3c6b6c`
- **Expected:** Tick yang dijawab `Ok` harus terbaca lagi.
- **Actual:** File ditulis dulu, indeks kemudian. Bila commit indeks gagal, frame yatim tertinggal dan retry memakai `seq` yang sama; pembaca berhenti di situ. File tanpa baris indeks juga tidak di-scan dan langsung di-append.
- **Akar masalah:** Tidak ada pemotongan file saat gagal dan tidak ada pemeriksaan ujung file sebelum append (sisa dari F-37).
- **Dampak:** Recorder sekarang berhenti saat flush gagal dan restart memakai nama segmen baru, sehingga dampaknya terbatas; frame yatim tetap tidak tercatat.
- **Usulan fix:** Saat gagal `set_len(offset)`; sebelum append cocokkan panjang file dengan indeks; scan juga file yang tidak terindeks.
- **Test yang dibutuhkan:** Kunci DB dari koneksi lain lalu retry.

**Reproduksi:**
```rust
#[test]
fn p10_retry_after_index_failure_must_not_corrupt_segment() {
    let d = tmp("retry");
    let db = d.join("a.sqlite");
    let mut s = SqliteMarketStore::open(&db).unwrap();
    s.conn.busy_timeout(std::time::Duration::from_millis(50)).unwrap();
    app(&mut s, &d, "A", &[1, 2]).unwrap();
    let other = Connection::open(&db).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    println!("append while locked: {:?}", app(&mut s, &d, "A", &[3, 4]));
    other.execute_batch("ROLLBACK").unwrap();
    println!("retry: {:?}", app(&mut s, &d, "A", &[3, 4]));
    println!("next: {:?}", app(&mut s, &d, "A", &[5, 6]));
    let (ticks, frames, corrupt) = read_atks_segment_file(&d.join("A.atks")).unwrap();
    println!("frames={frames} ts={:?} corrupt={corrupt}", ticks.iter().map(|x| x.receive_ts_us).collect::<Vec<_>>());
    assert!(!corrupt && ticks.iter().any(|x| x.receive_ts_us == 6), "ticks acknowledged Ok are unreadable");
}
#[test]
fn p10b_orphan_bytes_without_index_row_then_append() {
    let d = tmp("orphan");
    let mut s = SqliteMarketStore::open(&d.join("a.sqlite")).unwrap();
    std::fs::write(d.join("A.atks"), b"ATK2torn").unwrap(); // crash inside very first frame
    let r = s.scan_and_verify_tick_segments_on_startup(&d).unwrap();
    println!("scan={r:?} append={:?}", app(&mut s, &d, "A", &[1, 2]));
    let (ticks, _, corrupt) = read_atks_segment_file(&d.join("A.atks")).unwrap();
    assert!(!corrupt && ticks.len() == 2, "acknowledged ticks unreadable: {} corrupt={corrupt}", ticks.len());
}
```
**Bukti:**
```text
append while locked: Err("database is locked") ; retry: Ok(2) ; next: Ok(3)
frames=2 ts=[1, 2, 3, 4] corrupt=true      (tick 5, 6 hilang)
p10b: segments_scanned: 0, append=Ok(1) -> 0 tick terbaca, corrupt=true
```

### AUD-P0-STORAGE-09 — Rujukan ledger ke segmen kedua dibuang; segmen itu bisa dihapus
- **Status:** CONFIRMED (laten) · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/tick_segments.rs:547`; `:568-595`; `migrations/0005_tick_recorder.sql` (`ledger_ref_id` PRIMARY KEY)
- **Commit asal:** `b3c6b6c`
- **Expected:** FR-DATA-11: rekaman yang dirujuk ledger tidak boleh dihapus.
- **Actual:** Satu `ledger_ref_id` hanya bisa menunjuk satu segmen; rujukan kedua diabaikan dengan `Ok`. Baris `ledger_segment_refs` dan `tick_frames` milik segmen terujuk juga bisa dihapus.
- **Akar masalah:** Primary key salah dan `OR IGNORE` menyembunyikannya.
- **Dampak:** Sinyal yang melintasi pergantian segmen kehilangan buktinya. `add_tick_ledger_ref` dan `delete_tick_segment` belum punya pemanggil di luar test, jadi proteksi ini belum aktif sama sekali.
- **Usulan fix:** PK `(ledger_ref_id, segment_id)`, trigger pada dua tabel itu, dan retensi berupa arsip ber-hash, bukan hapus.
- **Test yang dibutuhkan:** Satu sinyal, dua segmen, keduanya terlindungi.

**Reproduksi:**
```rust
#[test]
fn p11_ledger_ref_must_protect_every_segment() {
    let d = tmp("ref");
    let mut s = SqliteMarketStore::open(&d.join("a.sqlite")).unwrap();
    app(&mut s, &d, "A", &[1]).unwrap();
    app(&mut s, &d, "B", &[2]).unwrap();
    s.add_tick_ledger_ref("sig-1", "A", sec(0)).unwrap();
    println!("second ref={:?}", s.add_tick_ledger_ref("sig-1", "B", sec(0)));
    let r = s.delete_tick_segment(&d, "B");
    println!("delete B={r:?} file exists={}", d.join("B.atks").exists());
    assert!(r.is_err(), "referenced segment B deleted");
}
#[test]
fn p11b_refs_and_frames_of_referenced_segment_must_not_be_deletable() {
    let d = tmp("ref2");
    let mut s = SqliteMarketStore::open(&d.join("a.sqlite")).unwrap();
    app(&mut s, &d, "A", &[1]).unwrap();
    s.add_tick_ledger_ref("sig-1", "A", sec(0)).unwrap();
    let f = s.conn.execute("DELETE FROM tick_frames WHERE segment_id='A'", []);
    let r = s.conn.execute("DELETE FROM ledger_segment_refs", []);
    assert!(f.is_err() && r.is_err(), "frames delete={f:?} refs delete={r:?}");
}
```
**Bukti:**
```text
second ref=Ok(()) ; delete B=Ok(()) file exists=false
frames delete=Ok(1) refs delete=Ok(1)
```

### AUD-P0-STORAGE-10 — Loader storage tidak menerima `decision_time`
- **Status:** CONFIRMED · **Kategori:** ARCHITECTURE_VIOLATION · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/lib.rs:872,1002,1084`; `intraday.rs:468`
- **Commit asal:** `8395b24` / `28ad582`
- **Expected:** ARCH 7.5: fungsi akses data untuk core selalu menerima `decision_time` dan hanya mengembalikan `available_at <= decision_time`.
- **Actual:** Semua loader mengembalikan seluruh isi tabel. Research menyaring bar sendiri (`crates/research/src/lib.rs:262-275`), tetapi `evaluate_event_gate` (`crates/risk-event/src/lib.rs:500-513`) memakai corporate action tanpa memeriksa `available_at`.
- **Akar masalah:** Penyaringan diserahkan ke tiap pemanggil.
- **Dampak:** Corporate action yang baru terbit sesudah keputusan dapat mengubah CLEAR menjadi WARNING (look-ahead).
- **Usulan fix:** API baca dengan `decision_time` wajib.
- **Test yang dibutuhkan:** CA dengan `available_at` sesudah keputusan tidak boleh ikut.

**Bukti:**
```text
Trace kode: `load_corporate_actions()` tanpa parameter -> `runner.rs:658` -> `evaluate_event_gate(&corporate_actions)`; `grep available_at crates/risk-event` = 0 hasil.
```

### AUD-P0-STORAGE-11 — Permintaan cancel hilang setelah crash dan job jalan lagi
- **Status:** CONFIRMED (laten) · **Kategori:** STATE_MANAGEMENT_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/jobs.rs:607-665` dan `:301`
- **Commit asal:** `28ad582`
- **Expected:** Cancel yang sudah diterima tetap berlaku setelah restart.
- **Actual:** Recovery mengembalikan job ke QUEUED, lalu claim mengatur `cancel_requested = 0`.
- **Akar masalah:** Recovery tidak melihat `cancel_requested`.
- **Dampak:** Job yang dibatalkan berjalan penuh. `request_cancel` belum dipanggil dari CLI/daemon, hanya dari test.
- **Usulan fix:** Saat recovery, bila flag aktif langsung CANCELLED.
- **Test yang dibutuhkan:** Cancel -> recover -> claim harus kosong.

**Reproduksi:**
```rust
#[test]
fn p12_cancel_request_must_survive_crash_recovery() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let id = s.submit_job(&job("k", 3), sec(0)).unwrap().job.job_id;
    s.claim_next_job(sec(1)).unwrap().unwrap();
    assert_eq!(s.request_cancel(&id, sec(2)).unwrap(), CancelOutcome::CancelRequestedRunning);
    s.recover_interrupted_running_jobs(sec(3)).unwrap();
    println!("after recover: {:?} flag={}", s.get_job(&id).unwrap().unwrap().status, s.is_cancel_requested(&id).unwrap());
    let again = s.claim_next_job(sec(4)).unwrap();
    println!("claimed again={} flag={}", again.is_some(), s.is_cancel_requested(&id).unwrap());
    assert!(again.is_none(), "cancelled job runs again after restart");
}
```
**Bukti:**
```text
after recover: Queued flag=true
claimed again=true flag=false
```

### AUD-P0-STORAGE-12 — Attempt lama bisa menutup attempt baru
- **Status:** CONFIRMED (tingkat API) · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/jobs.rs:489` (heartbeat), `:680` (finish)
- **Commit asal:** `dafb2aa`
- **Expected:** Hasil terlambat dari attempt 1 diabaikan ketika attempt 2 berjalan.
- **Actual:** `finish_attempt`/`heartbeat_job` hanya menerima `job_id`; hasil attempt 1 tercatat sebagai attempt 2.
- **Akar masalah:** Tidak ada token attempt.
- **Dampak:** Butuh dua eksekutor pada satu DB. CLI memang membuka DB tanpa `InstanceLock` (`main.rs:379`), tetapi job CLI memakai `max_attempts=1`, jadi di sana akibatnya lain: daemon yang start menandai job CLI yang masih jalan sebagai TIMED_OUT (trace, tidak dijalankan).
- **Usulan fix:** Wajibkan `attempt_number` pada heartbeat/finish.
- **Test yang dibutuhkan:** Test p13.

**Reproduksi:**
```rust
#[test]
fn p13_stale_attempt_must_not_finish_newer_attempt() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let id = s.submit_job(&job("k", 3), sec(0)).unwrap().job.job_id;
    s.claim_next_job(sec(1)).unwrap().unwrap();
    s.recover_interrupted_running_jobs(sec(2)).unwrap();
    assert_eq!(s.claim_next_job(sec(3)).unwrap().unwrap().attempt_count, 2);
    let late = s.finish_attempt(&id, AttemptOutcome::Succeeded, None, None, Some("result-of-attempt-1".into()), None, sec(4)).unwrap();
    let a = s.load_job_attempts(&id).unwrap();
    println!("late={late:?} attempt2={:?} {:?}", a[1].outcome, a[1].result_ref);
    assert_eq!(late, FinishOutcome::IgnoredLate);
}
```
**Bukti:**
```text
late=Recorded attempt2=Some(Succeeded) Some("result-of-attempt-1")
```

### AUD-P0-STORAGE-13 — Transaksi baca-lalu-tulis langsung gagal "database is locked", busy timeout 5 detik tidak berlaku
- **Status:** CONFIRMED · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/storage/src/lib.rs:1640` (`persist_saksi_run` memakai `transaction()` DEFERRED)
- **Commit asal:** `72a16c5`
- **Expected:** Menunggu sampai 5 detik seperti dijanjikan komentar `lib.rs:177-179`.
- **Actual:** Bila koneksi lain menulis di antara SELECT dan INSERT, SQLite memberi BUSY_SNAPSHOT seketika.
- **Akar masalah:** DEFERRED dipakai untuk pola baca-lalu-tulis.
- **Dampak:** Job SAKSI gagal di akhir setelah semua perhitungan. Angka 364/400 berasal dari penulis yang sengaja terus-menerus; laju nyata jauh lebih kecil.
- **Usulan fix:** `TransactionBehavior::Immediate`.
- **Test yang dibutuhkan:** Test p20b.

**Reproduksi:**
```rust
#[test]
fn p20b_persist_saksi_run_fails_immediately_under_concurrent_writer() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let d = tmp("snap2");
    let p = d.join("a.sqlite");
    let mut a = SqliteMarketStore::open(&p).unwrap();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let (p2, st2) = (p.clone(), stop.clone());
    let h = std::thread::spawn(move || {
        let b = SqliteMarketStore::open(&p2).unwrap();
        let mut i = 0;
        while !st2.load(Ordering::SeqCst) {
            b.conn.execute("INSERT INTO venues VALUES (?1)", params![format!("V{i}")]).ok();
            i += 1;
        }
    });
    let mut fails = vec![];
    for i in 0..400 {
        let mut r = crate::tests::report();
        r.manifest.run_id = format!("run-{i}");
        let t0 = std::time::Instant::now();
        if let Err(e) = a.persist_saksi_run(&r, &[]) { fails.push((e.to_string(), t0.elapsed())); }
    }
    stop.store(true, Ordering::SeqCst);
    h.join().unwrap();
    println!("failures {}/400 max wait {:?} sample {:?}", fails.len(), fails.iter().map(|f| f.1).max(), fails.first());
    assert!(fails.is_empty());
}
```
**Bukti:**
```text
failures 364/400 max wait 17.1ms sample ("storage error: database is locked", 1.06ms)
```

### AUD-P0-STORAGE-14 — Dua proses membuka DB baru bersamaan: salah satu gagal dan disuruh menghapus DB
- **Status:** CONFIRMED · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/lib.rs:185-196`; `crates/storage/src/migrations.rs:172-184,212`
- **Commit asal:** `6c0c647`
- **Expected:** Keduanya berhasil atau yang kalah menunggu.
- **Actual:** Pemeriksaan versi di luar transaksi. Yang kalah mendapat "table ... already exists", "database is locked", atau "versionless legacy schema ... delete it manually" padahal DB sehat.
- **Akar masalah:** Cek lalu tulis tanpa kunci.
- **Dampak:** Operator bisa menghapus DB sehat. DB sendiri tidak rusak: sesudahnya 8 migrasi lengkap di semua 15 percobaan.
- **Usulan fix:** Ambil `BEGIN IMMEDIATE` sebelum memeriksa versi.
- **Test yang dibutuhkan:** Test p17.

**Reproduksi:**
```rust
#[test]
fn p17_concurrent_first_open_must_succeed() {
    let mut errs = vec![];
    for i in 0..15 {
        let d = tmp(&format!("open{i}"));
        let p = d.join("a.sqlite");
        let b = std::sync::Arc::new(std::sync::Barrier::new(2));
        let hs: Vec<_> = (0..2).map(|_| { let (p, b) = (p.clone(), b.clone());
            std::thread::spawn(move || { b.wait(); SqliteMarketStore::open(&p).map(|_| ()).map_err(|e| e.to_string()) }) }).collect();
        for h in hs { if let Err(e) = h.join().unwrap() { errs.push(e); } }
        // must be healthy afterwards
        let s = SqliteMarketStore::open(&p).unwrap();
        let n: i64 = s.conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 8);
    }
    errs.sort(); errs.dedup();
    assert!(errs.is_empty(), "{errs:?}");
}
```
**Bukti:**
```text
versionless legacy schema ... back it up and delete it manually
migration 1 failed and was rolled back: table ingestion_runs already exists
migration 2 failed and was rolled back: table venue_calendars already exists
database is locked
```

### AUD-P0-STORAGE-15 — Ingest ulang batch yang sama menggandakan corporate action, trading state, dan karantina
- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/lib.rs:483-598` (INSERT tanpa kunci unik); `:245` REPLACE `ingestion_runs`
- **Commit asal:** `8395b24`
- **Expected:** Ingest ulang `run_id` yang sama idempotent.
- **Actual:** Baris berlipat dan digest DB berubah, sementara `ingestion_runs` tetap 1.
- **Akar masalah:** Tabel event tanpa kunci alami. Hanya corporate action yang diuji; dua tabel lain dari trace.
- **Dampak:** Digest reproduksibilitas berubah hanya karena ingest diulang.
- **Usulan fix:** Kunci unik per sumber/versi, atau lewati `run_id` yang sudah ada.
- **Test yang dibutuhkan:** Test p08 untuk tiga tabel.

**Reproduksi:**
```rust
#[test]
fn p08_reingest_same_batch_is_idempotent() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let ca = CorporateActionEvent {
        form_code: "E0X3".into(), form_name: "D".into(), data_id: Some("d1".into()), data_version: 1,
        correction_from: None, canonical_instrument_id: CanonicalInstrumentId::new("IDX:BBCA").unwrap(),
        symbol: Symbol::new("BBCA").unwrap(), isin: None, issuer_name: None, issuer_status: None,
        action_type: CorporateActionType::CashDividend, raw_jenis_form: "Dividen Tunai".into(),
        letter_number: None, subject: None, submit_datetime: None, effective_date: None, cum_date: None,
        ex_date: None, dps_datetime: None, payment_date: None, ratio_numerator: None, ratio_denominator: None,
        is_post_ex_revision: false, source_product: "x".into(), source_file: "x".into(),
        timestamps: TimestampSet::received(t("2026-12-15T10:00:00Z")),
    };
    for _ in 0..2 {
        s.persist_ingestion(&prov("run-1"), &[], &[], &[], &[], std::slice::from_ref(&ca), &[], &[]).unwrap();
        let sum = s.readback_summary().unwrap();
        println!("runs={} ca={} digest={}", sum.ingestion_runs, sum.corporate_actions_total, &sum.db_canonical_digest_sha256[..12]);
    }
    assert_eq!(s.load_corporate_actions().unwrap().len(), 1, "same run_id duplicated events");
}
```
**Bukti:**
```text
runs=1 ca=1 digest=beae939d24bf
runs=1 ca=2 digest=db08fbbe03c5
```

### AUD-P0-STORAGE-16 — Delivery exit event dengan `event_id` yang dipakai ulang tidak masuk journal
- **Status:** CONFIRMED · **Kategori:** CONTRACT_VIOLATION · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/exit_events.rs:154-172`; `migrations/0007_exit_event.sql` (`event_id UNIQUE`)
- **Commit asal:** `df64e6f`
- **Expected:** Setiap delivery yang diputus menambah tepat satu baris journal (doc `record_exit_event`).
- **Actual:** Validator memutuskan Applied, UNIQUE gagal, transaksi rollback, dan tidak ada jejak.
- **Akar masalah:** Keunikan `event_id` hanya ada di SQL.
- **Dampak:** Percobaan event yang bermasalah tidak teraudit. Belum ada pemanggil di worker.
- **Usulan fix:** Periksa `event_id` sebelum memutuskan; catat sebagai rejected.
- **Test yang dibutuhkan:** Test p16, juga lintas signal.

**Reproduksi:**
```rust
#[test]
fn p16_reused_event_id_must_be_journaled() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_research_evaluation(&[], &[record("ALLOW", "rules-A")]).unwrap();
    let e1 = ExitEvent::new("ev-1", "signal-1", 1, sec(0), sec(1000), "r");
    let e2 = ExitEvent::new("ev-1", "signal-1", 2, sec(0), sec(1000), "r");
    s.record_exit_event(&e1, sec(1)).unwrap();
    let r = s.record_exit_event(&e2, sec(2));
    let n = s.load_exit_event_journal("signal-1").unwrap().len();
    println!("second={r:?} journal rows={n}");
    assert_eq!(n, 2, "delivery not journaled");
}
```
**Bukti:**
```text
second=Err(StorageError("UNIQUE constraint failed: exit_events.event_id")) journal rows=1
```

### AUD-P0-STORAGE-17 — Tim yang sudah `retired` bisa aktif lagi lewat transisi bersamaan
- **Status:** CONFIRMED · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/teams.rs:202-214`
- **Commit asal:** `a093763`
- **Expected:** Retired bersifat final.
- **Actual:** Status dibaca sebelum transaksi IMMEDIATE.
- **Akar masalah:** Check-then-act di luar transaksi. `update_team_limit` (`:259`) memakai pola yang sama.
- **Dampak:** Butuh dua perintah CLI hampir bersamaan.
- **Usulan fix:** Baca status di dalam transaksi.
- **Test yang dibutuhkan:** Test p21.

**Reproduksi:**
```rust
#[test]
fn p21_concurrent_team_transition_must_not_resurrect_retired_team() {
    let d = tmp("team");
    let p = d.join("a.sqlite");
    let mut resurrected = 0;
    let mut s = SqliteMarketStore::open(&p).unwrap();
    for i in 0..60 {
        let id = format!("t{i}");
        s.register_team(&TeamRecord { team_id: id.clone(), role: TeamRole::ResearchTeam, market_class: MarketClass::Forex,
            allowed_venues: vec!["EXNESS".into()], allowed_instruments: vec!["EURUSD".into()], permissions: vec![TeamPermission::RunResearch],
            lifecycle: TeamLifecycle::Active, rules_version: "r".into(), max_concurrent_jobs: 1, last_heartbeat_at: None,
            registered_at: sec(0), updated_at: sec(0) }, "a", "r").unwrap();
        let b = std::sync::Arc::new(std::sync::Barrier::new(2));
        let hs: Vec<_> = [TeamLifecycle::Retired, TeamLifecycle::Active].into_iter().map(|to| {
            let (p, b, id) = (p.clone(), b.clone(), id.clone());
            std::thread::spawn(move || { let mut s = SqliteMarketStore::open(&p).unwrap(); b.wait();
                s.transition_team_lifecycle(&id, to, "a", "r", sec(1)).map(|_| ()) }) }).collect();
        for h in hs { let _ = h.join().unwrap(); }
        let hist = s.load_team_lifecycle_history(&id).unwrap();
        let now = s.get_team(&id).unwrap().unwrap().lifecycle;
        if hist.iter().any(|e| e.to_lifecycle == TeamLifecycle::Retired) && now != TeamLifecycle::Retired { resurrected += 1; }
    }
    assert_eq!(resurrected, 0, "retired teams resurrected (of 60)");
}
```
**Bukti:**
```text
retired teams resurrected (of 60)  left: 21  right: 0
```

### AUD-P0-STORAGE-18 — Dua listing dengan simbol sama dari satu sumber saling menimpa
- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `crates/storage/migrations/0001_universal_schema.sql:142`
- **Commit asal:** `6c0c647`
- **Expected:** FR-DATA-04: listing di venue berbeda tetap terpisah.
- **Actual:** Primary key `daily_bars` tidak memuat `listing_id`.
- **Akar masalah:** Kunci warisan IDX.
- **Dampak:** Data satu venue hilang diam-diam bila satu `source_product` memuat dua venue. Belum ada adapter harian seperti itu.
- **Usulan fix:** Masukkan `listing_id` ke kunci.
- **Test yang dibutuhkan:** Test p03b.

**Reproduksi:**
```rust
#[test]
fn p03b_same_symbol_two_listings_same_source_must_stay_separate() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let a = bar(dec!(100), "2021-01-04T10:00:00Z", "2021-01-04T10:00:00Z");
    let mut b = a.clone();
    b.listing_id = ListingId::new("bei:OTHER:BBCA:MB").unwrap();
    b.close = dec!(55);
    ingest_bars(&mut s, "r1", &[a, b]);
    assert_eq!(s.load_daily_bars_by_source("src").unwrap().len(), 2, "listing lost");
}
```
**Bukti:**
```text
listing lost  left: 1  right: 2
```

### AUD-P0-STORAGE-19 — Key sama dengan scope atau versi input berbeda dianggap job yang sama
- **Status:** CONFIRMED · **Kategori:** REQUIREMENT_MISMATCH · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/jobs.rs:369-383`; `crates/domain/src/job.rs` (`JobPayload`)
- **Commit asal:** `dafb2aa`
- **Expected:** Perbedaan versi input (kolom Input, ARCH 5.2) terdeteksi.
- **Actual:** Hash hanya `job_type` + `parameters`. Tim, instrumen, dan `input_refs` berbeda diterima diam-diam (`created=false`).
- **Akar masalah:** Definisi payload sempit. ARCH hanya menyebut "payload", jadi batasnya perlu keputusan owner.
- **Dampak:** Pemanggil mengira pekerjaannya diantrekan.
- **Usulan fix:** Masukkan scope dan `input_refs` ke hash, atau tolak bila berbeda.
- **Test yang dibutuhkan:** Test p14.

**Reproduksi:**
```rust
#[test]
fn p14_same_key_different_scope_or_inputs() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.submit_job(&job("k", 1), sec(0)).unwrap();
    let mut other = job("k", 1);
    other.scope.team = "b".into();
    other.scope.instruments = vec!["XAUUSD".into()];
    other.input_refs = vec!["data:v2".into()];
    let r = s.submit_job(&other, sec(1));
    assert!(r.is_err(), "accepted as same job: created={} team={} inputs={:?}", r.as_ref().unwrap().created,
        r.as_ref().unwrap().job.scope.team, r.as_ref().unwrap().job.input_refs);
}
```
**Bukti:**
```text
accepted as same job: created=false team=a inputs=["data:v1"]
```

### AUD-P0-STORAGE-20 — Satu baris antrean yang tidak terbaca menghentikan seluruh daemon
- **Status:** CONFIRMED · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/jobs.rs:444,566,585`; `apps/worker/src/daemon.rs:180-186`
- **Commit asal:** `dafb2aa`
- **Expected:** Baris rusak diisolasi, job lain tetap jalan.
- **Actual:** `reap_stale_jobs` dan `claim_next_job` gagal, lalu daemon keluar; restart mengulang hal yang sama.
- **Akar masalah:** Semua baris di-parse sebelum dipilih.
- **Dampak:** Contoh pemicu: downgrade binary ketika jenis job baru tidak disertai migrasi.
- **Usulan fix:** Tandai baris itu FAILED dan lanjutkan.
- **Test yang dibutuhkan:** Test p15.

**Reproduksi:**
```rust
#[test]
fn p15_unreadable_queued_row_must_not_block_queue() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    let bad = s.submit_job(&job("bad", 1), sec(0)).unwrap().job.job_id;
    s.submit_job(&job("good", 1), sec(1)).unwrap();
    s.conn.execute("UPDATE jobs SET job_type='future_job_type' WHERE job_id=?1", params![bad.as_str()]).unwrap();
    println!("reap={:?}", s.reap_stale_jobs(sec(2)).map_err(|e| e.to_string()));
    let c = s.claim_next_job(sec(2));
    assert!(matches!(c, Ok(Some(_))), "queue blocked: {:?}", c.err().map(|e| e.to_string()));
}
```
**Bukti:**
```text
reap=Err("validation failure: unknown job_type 'future_job_type'")
queue blocked: unknown job_type
```

### AUD-P0-STORAGE-21 — `origin_class` ditulis dalam dua bentuk teks
- **Status:** CONFIRMED · **Kategori:** SERIALIZATION_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `crates/storage/src/intraday.rs:144,166`
- **Commit asal:** `28ad582`
- **Expected:** Satu enum, satu teks (`as_str()`).
- **Actual:** Jalur intraday memakai `{:?}`.
- **Akar masalah:** `format!("{:?}")` alih-alih `as_str()`.
- **Dampak:** Filter provenance per kelas melewatkan data.
- **Usulan fix:** Pakai `as_str()` + migrasi data lama.
- **Test yang dibutuhkan:** Test p07.

**Reproduksi:**
```rust
#[test]
fn p07_origin_class_text_is_consistent() {
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_ingestion(&prov("eod"), &[artifact("a0", "s")], &[], &[], &[], &[], &[], &[]).unwrap();
    page(&mut s, "intraday", "a1", intraday(dec!(1.05), DataQuality::Fresh)).unwrap();
    let mut st = s.conn.prepare("SELECT DISTINCT origin_class FROM raw_artifacts").unwrap();
    let v: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(v.len(), 1, "same enum, two encodings: {v:?}");
}
```
**Bukti:**
```text
same enum, two encodings: ["reconstructed_historical", "ReconstructedHistorical"]
```

### AUD-P0-STORAGE-22 — Rentang waktu di header `.atks` tidak dilindungi checksum
- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `crates/storage/src/tick_segments.rs:283-330`
- **Commit asal:** `b3c6b6c`
- **Expected:** Kerusakan metadata segmen terdeteksi.
- **Actual:** `min/max_receive_ts` tidak dibaca atau dibandingkan dengan tick.
- **Akar masalah:** Checksum hanya mencakup tick.
- **Dampak:** Kecil: pembaca memakai tick, bukan header.
- **Usulan fix:** Hitung ulang min/max dan bandingkan.
- **Test yang dibutuhkan:** Test p09b.

**Reproduksi:**
```rust
#[test]
fn p09b_scan_must_detect_corrupt_header_time_range() {
    let d = tmp("hdr");
    let mut s = SqliteMarketStore::open(&d.join("a.sqlite")).unwrap();
    app(&mut s, &d, "A", &[1, 2]).unwrap();
    let p = d.join("A.atks");
    let mut b = std::fs::read(&p).unwrap();
    b[20] ^= 0xFF;
    std::fs::write(&p, b).unwrap();
    let r = s.scan_and_verify_tick_segments_on_startup(&d).unwrap();
    assert_eq!(r.intact_segments, 0, "header min_ts corrupted but intact: {r:?}");
}
```
**Bukti:**
```text
header min_ts corrupted but intact: intact_segments: 1
```

### AUD-P0-STORAGE-23 — Versi migrasi yang bolong diterima saat open
- **Status:** CONFIRMED · **Kategori:** PERSISTENCE_BUG · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `crates/storage/src/migrations.rs:181`
- **Commit asal:** `6c0c647`
- **Expected:** Riwayat versi harus lengkap 1..N.
- **Actual:** Hanya `MAX(version)` yang diperiksa.
- **Akar masalah:** Tidak ada cek kontiguitas.
- **Dampak:** Hanya terjadi bila tabel versi diubah manual.
- **Usulan fix:** Tolak bila versi tidak berurutan.
- **Test yang dibutuhkan:** Test p18.

**Reproduksi:**
```rust
#[test]
fn p18_gap_in_applied_versions_must_be_refused() {
    let d = tmp("gap");
    let p = d.join("a.sqlite");
    { let s = SqliteMarketStore::open(&p).unwrap(); s.conn.execute("DELETE FROM schema_migrations WHERE version=3", []).unwrap(); }
    assert!(SqliteMarketStore::open(&p).is_err(), "opened with version 3 missing");
}
```
**Bukti:**
```text
opened with version 3 missing
```

## 6. Tabel mutasi
18 mutasi, masing-masing dijalankan di `aiges-storage`, lalu 4 target test worker bila lolos. 8 tertangkap, 10 lolos. Semua sudah dikembalikan.

| ID | Mutasi | Hasil |
|---|---|---|
| M1 | Recovery: `attempt_count < max` → `<=` | **LOLOS** |
| M2 | Reaper: `>` → `>=` | Tertangkap |
| M3 | `finish_attempt` mengabaikan cancel | Tertangkap |
| M4 | Cek urutan `seq` di `.atks` dihapus | **LOLOS** |
| M5 | Cek checksum `.atks` dihapus | Tertangkap |
| M6 | File segmen hilang dihitung `intact` | **LOLOS** |
| M7 | `record_count` indeks tidak diakumulasi | **LOLOS** |
| M8 | Cek rujukan ledger di kode dihapus | **LOLOS** (trigger M9 masih menahan) |
| M9 | Trigger rujukan ledger dimatikan | **LOLOS** (cek kode M8 masih menahan) |
| M10 | Cek hash evidence dihapus | Tertangkap |
| M11 | Cek hash run SAKSI dihapus | **LOLOS** |
| M12 | Intraday IGNORE → REPLACE | Tertangkap (test worker) |
| M13 | `busy_timeout` 5000 → 0 | **LOLOS** |
| M14 | Versi DB lebih baru diterima | Tertangkap |
| M15 | Audit orphan selalu 0 | **LOLOS** |
| M16 | Posisi exit event selalu Open | Tertangkap |
| M17 | Penjaga tim `retired` dihapus | **LOLOS** |
| M18 | Trigger UPDATE `job_reports` dimatikan | Tertangkap |

M8 dan M9 saling menutupi; keduanya butuh test sendiri. Mutasi yang lolos adalah celah test, bukan bug.

## 7. Kepatuhan PRD
| FR | Status | Catatan |
|---|---|---|
| FR-DATA-01 | Sebagian | Identitas dan raw ada; field kosong intraday tersimpan NULL tanpa alasan |
| FR-DATA-02 | Sebagian | Gap tercatat (0005/0006); timestamp intraday hilang (05) |
| FR-DATA-03 | Tidak ada di storage | Tabel derived bar multi-timeframe belum ada |
| FR-DATA-04 | Sebagian | Kunci `daily_bars` tanpa listing (18) |
| FR-DATA-05 | Sebagian | Karantina dan `tick_rejections` ada; kualitas tertentu hilang (06) |
| FR-DATA-06 | **Tidak** | Koreksi menimpa atau dibuang (03, 04) |
| FR-DATA-07, 08, 12, 13 | Tidak ada di storage | P1 atau desain; bukan bug |
| FR-DATA-09 | Tidak ada di storage | Opsional; bukan bug |
| FR-DATA-10 | Sebagian | Penolakan watchlist tercatat; buffer sebelum sinyal ada di worker |
| FR-DATA-11 | Sebagian | Lossless dan checksum ada; deteksi potongan (02), proteksi rujukan (09), dan arsip belum |
| FR-DATA-14 | Tidak ada di storage | Profil spread belum disimpan |
| FR-SAKSI-06 | Sebagian | Ledger insert-only, tetapi keputusan bisa berubah (01) |
| FR-SAKSI-07 | Sebagian | Hanya arah ledger → sinyal; arah sebaliknya milik C-03 (belum mulai) |
| FR-BOT-05 | Sebagian | Hash, alasan, sumber, retry, timeout ada; cancel (11), attempt (12), admission (P0B-02-A2). `expires_at` disimpan tetapi loader tidak menyaring laporan kedaluwarsa |
| NFR-05 | **Tidak** | Record keputusan tidak stabil (01) |

## 8. Kepatuhan ARCHITECTURE
| Bab | Status |
|---|---|
| 5.2 Job runner | Sebagian (11, 12, 19, 20) |
| 5.3 / 8.1 Satu writer | Sebagian: CLI menulis ke DB yang sama tanpa `InstanceLock`; bersandar pada busy timeout (13, 14) |
| 7.5 Timestamp dan point-in-time | Tidak (05, 10) |
| 7.6 Koreksi | Tidak: kolom `corrects` tidak ada di tabel mana pun (03, 04) |
| 7.8 Desimal | Ya |
| 8.1 WAL, migrasi, trigger | Sebagian (07, 14, 23) |
| 8.1a Tick | Sebagian (02, 08, 09, 22) |
| 8.3 Hash chain | P1, belum ada; bukan bug |

## 9. Perbaikan yang dibutuhkan
1. **Sebelum hasil SAKSI dipakai sebagai bukti:** 01, lalu 07.
2. **Sebelum rekaman tick diandalkan:** 02, 08, 09, lalu ulangi klaim "14/14 utuh" dengan scan baru.
3. **Sebelum riset memakai bar intraday:** 03, 05, 06, 10. Gabungkan dalam satu migrasi baru.
4. **Koreksi data harian:** 04, 18, 15.
5. **Job dan konkurensi:** 11, 12, 13, 14, 17.
6. **Sisanya:** 16, 19–23, dan test untuk mutasi yang lolos.

Keputusan owner yang diperlukan: identitas keputusan (per run atau per versi config) dan isi "payload" untuk idempotency.

## 10. Verdict domain
**FAIL.** Dua acceptance P0 dilanggar dengan bukti yang dijalankan: koreksi tidak boleh menimpa record lama (FR-DATA-06) dan keputusan harus dapat direkonstruksi dari ledger (FR-SAKSI-06/NFR-05). Deteksi kehilangan tick (FR-DATA-11) juga bisa memberi hasil "intact" yang salah. Bagian yang kuat: desimal, migrasi satu proses, idempotency ledger, dan state machine job pada jalur normal.

## Lampiran A — helper test
Simpan sebagai `crates/storage/src/audit_probe.rs`, tambahkan `#[cfg(test)] mod audit_probe;` di `lib.rs`, dan buat `tests::report()` serta `mod tests` menjadi `pub(crate)`. File lengkap: `<audit>/wt-STORAGE/repro_AUD-P0-STORAGE.txt`.
```rust
//! AUDIT ONLY (AUD-P0-STORAGE). Each test asserts the EXPECTED contract; failure = defect.
use crate::*;
use aiges_domain::*;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use rusqlite::{params, Connection};
use rust_decimal_macros::dec;
use serde_json::json;

fn t(s: &str) -> DateTime<Utc> {
    utc_from_text(s).unwrap()
}
fn sec(s: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + s, 0).unwrap()
}
fn tmp(label: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "aud-storage-{label}-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn prov(run: &str) -> ProvenanceRecord {
    ProvenanceRecord {
        run_id: run.into(),
        pipeline_version: "test".into(),
        origin_class: DataOriginClass::ReconstructedHistorical,
        started_at: t("2026-12-15T10:00:00Z"),
        artifact_count: 1,
        canonical_digest_sha256: "x".into(),
        explicit_limitations: vec![],
    }
}
fn bar(close: Decimal, recv: &str, avail: &str) -> DailyBar {
    let mut ts = TimestampSet::received(t(recv));
    ts.available_at = Some(t(avail));
    DailyBar {
        listing_id: ListingId::new("bei:IDX:BBCA:MB").unwrap(),
        symbol: Symbol::new("BBCA").unwrap(),
        isin: None,
        segment: VenueSegment::new("MB").unwrap(),
        trade_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
        prev_close: None,
        open: None,
        high: None,
        low: None,
        close,
        change: None,
        volume: None,
        value: None,
        frequency: None,
        offer: None,
        offer_volume: None,
        bid: None,
        bid_volume: None,
        remarks: None,
        adjustment_basis: PriceAdjustmentBasis::RawUnadjusted,
        availability: None,
        availability_note: None,
        data_quality: DataQuality::Fresh,
        source_product: "src".into(),
        source_file: format!("{recv}.txt"),
        timestamps: ts,
    }
}
fn ingest_bars(s: &mut SqliteMarketStore, run: &str, bars: &[DailyBar]) {
    s.persist_ingestion(&prov(run), &[], &[], bars, &[], &[], &[], &[])
        .unwrap();
}
fn artifact(id: &str, sha: &str) -> RawArtifact {
    RawArtifact {
        artifact_id: id.into(),
        provider: "p".into(),
        source_product: "bars_h1".into(),
        file_name: "f".into(),
        file_size_bytes: 1,
        sha256_hex: sha.into(),
        origin_class: DataOriginClass::ReconstructedHistorical,
        schema_version: "v1".into(),
        received_at: t("2026-12-20T00:00:00Z"),
        limitations: vec![],
    }
}
fn registration() -> InstrumentRegistration {
    let cid = CanonicalInstrumentId::new("FX:EURUSD").unwrap();
    InstrumentRegistration {
        instrument: CanonicalInstrument {
            canonical_instrument_id: cid.clone(),
            market_class: MarketClass::Forex,
            underlying: None,
            external_ids: vec![],
        },
        listing: Listing {
            listing_id: ListingId::new("exness:EXNESS:EURUSD").unwrap(),
            canonical_instrument_id: cid,
            venue_id: VenueId::new("EXNESS").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
            segment: None,
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: None,
            valid_to: None,
        },
        name: None,
        equity: None,
        delisting_or_maturity_date: None,
        source_product: "bars_h1".into(),
    }
}
fn intraday(close: Decimal, q: DataQuality) -> Observation {
    let mut ts = TimestampSet::received(t("2026-12-20T00:00:00Z"));
    ts.valid_from = Some(t("2026-12-14T00:00:00Z"));
    ts.valid_to = Some(t("2026-12-14T01:00:00Z"));
    ts.available_at = ts.valid_to;
    Observation {
        listing_id: ListingId::new("exness:EXNESS:EURUSD").unwrap(),
        kind: ObservationKind::Bar(BarObservation {
            period: BarPeriod::new(BarPeriodUnit::Hour, 1).unwrap(),
            price_basis: ObservationValue::present(BarPriceBasis::Bid),
            adjustment_basis: ObservationValue::present(PriceAdjustmentBasis::RawUnadjusted),
            open: ObservationValue::present(close),
            high: ObservationValue::present(close),
            low: ObservationValue::present(close),
            close: ObservationValue::present(close),
            volume: ObservationValue::missing("none"),
            volume_kind: ObservationValue::missing("none"),
            turnover: ObservationValue::present(dec!(123)),
            trade_count: ObservationValue::present(7),
        }),
        unit: ObservationValue::present(CurrencyCode::new("USD").unwrap()),
        timestamps: ts,
        data_quality: q,
        availability: None,
        availability_note: None,
        raw_reference: ObservationValue::missing("none"),
    }
}
fn page(
    s: &mut SqliteMarketStore,
    run: &str,
    art: &str,
    o: Observation,
) -> DomainResult<IntradayPagePersistOutcome> {
    s.persist_intraday_page(
        run,
        "pv",
        DataOriginClass::ReconstructedHistorical,
        t("2026-12-20T00:00:00Z"),
        &artifact(art, art),
        &registration(),
        "H1",
        &[o],
        &[],
        None,
    )
}
fn record(risk_decision: &str, rules: &str) -> EvaluatedResearchRecord {
    serde_json::from_value(json!({
        "research": {
            "signal_id": "signal-1", "decision_time": "2021-01-18T09:00:00Z",
            "listing_id": "bei:IDX:BBCA:MB", "symbol": "BBCA", "isin": null, "segment": "MB",
            "decision_date": "2021-01-18", "engine_version": "e", "pattern_id": "p",
            "pattern_version": "1", "profile_version": "pr",
            "research_decision": ResearchDecision::SignalCandidate,
            "abstain_reason": null, "candidate": null,
            "supporting_evidence": [], "opposing_evidence": [],
            "market_context": {"trade_date": "2021-01-18", "decision_time": "2021-01-18T09:00:00Z",
                "ihsg_close": null, "ihsg_sma": null, "ihsg_regime": "insufficient_data",
                "top_movers_derived": [], "context_note": ""}
        },
        "risk": {"risk_decision": risk_decision, "rules_version": rules, "rules_sha256": rules,
            "cost_model_version": "c", "cost_model_sha256": "c", "equity_idr": "1",
            "account_margin_cap_idr": "1", "allocated_capital_idr": "1",
            "margin_utilization_pct": "1", "max_trade_risk_budget_idr": "1",
            "planned_risk_idr": "1", "stressed_risk_idr": "1", "estimated_roundtrip_cost_idr": "1",
            "net_tp_idr": "1", "net_rr": "1", "lot_size_calculated": "1", "shares_calculated": "1",
            "reasons": []},
        "event": {"event_decision": EventDecision::Clear, "trading_calendar_status": "x",
            "macro_calendar_status": "x", "news_metadata_status": "x", "reasons": []},
        "eligible_for_saksi_primary": risk_decision == "ALLOW",
        "counterfactual_eligible": risk_decision != "ALLOW"
    }))
    .unwrap()
}
const LEDGER: &str = "INSERT INTO saksi_runs (run_id, simulator_version, engine_version, rules_version,
   cost_model_version, data_origin_class, golden_replay_digest_sha256, manifest_json, report_json)
   VALUES ('run-1','sim','e','rules-A','c','synthetic_fixture','d','{}','{}');
 INSERT INTO saksi_evidence_ledger (run_id, signal_id, cohort, lifecycle_final, listing_id, symbol,
   venue_segment, decision_date, outcome, is_ambiguous, exposure_retained_while_suspended, lots, shares,
   gross_pnl_idr, total_cost_idr, net_pnl_idr, planned_risk_idr, actual_simulated_risk_idr, bars_held,
   pre_signal_json, payload_json)
   VALUES ('run-1','signal-1','primary','closed_sl','bei:IDX:BBCA:MB','BBCA','MB','2021-01-18','sl_hit',
   0,0,'1','100','-50','1','-51','50','50',5,'{}','{}');";
fn tick(ts: i64) -> StoredTick {
    StoredTick { receive_ts_us: ts, event_ts_us: Some(ts - 1), bid_pts: 108_000, ask_pts: 108_010 }
}
fn app(s: &mut SqliteMarketStore, d: &std::path::Path, seg: &str, ts: &[i64]) -> DomainResult<u64> {
    let v: Vec<_> = ts.iter().map(|x| tick(*x)).collect();
    s.append_tick_frame(d, seg, "EURUSD", "active", "live", 5, &v)
}
fn job(key: &str, max: u32) -> NewJob {
    NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope { market: "m".into(), instruments: vec!["EURUSD".into()], team: "a".into(), role: "r".into(),
            priority: 0, priority_reason: "p".into(), requester: "u".into() },
        input_refs: vec!["data:v1".into()],
        idempotency_key: key.into(), payload: json!({}), scheduled_at: None, deadline: None,
        timeout_seconds: 60, max_attempts: max,
    }
}
```
