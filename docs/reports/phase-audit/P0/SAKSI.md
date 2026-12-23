# Audit P0 — domain SAKSI

## 1. Komponen yang diaudit

Commit `4d2156c`, worktree `<audit>/wt-SAKSI`.

- `crates/saksi-stats/src/lib.rs` (simulator, Tier-2, ringkasan kohor, digest) dan 13 test-nya
- `crates/domain/src/saksi.rs`; model biaya dan `Direction` di `crates/domain/src/decision.rs`
- `apps/worker/src/runner.rs` (fokus `run_saksi_shadow`, `run_research_baseline`, checkpoint)
- Bagian ledger di `crates/storage/src/lib.rs` dan migrasi 0001
- `tests/saksi_reference/` (evaluator Python, fixture, expected)
- Test `p0a_vertical_slice.rs`, `t0_17_synthetic_fixture.rs`, `json_contract.rs`

## 2. Laporan lama yang diverifikasi

| Klaim | Putusan |
|---|---|
| T0-17: end-to-end tanpa data provider sampai SAKSI dan ledger | **Ditolak sebagian.** Fungsi inti teruji, tetapi job nyata tidak, dan job itu rusak (01, 10) |
| T0-06: short dicerminkan | **Terkonfirmasi** untuk kasus yang diuji; bug 02 juga simetris di short |
| T0-12: bar non-FRESH tidak mengisi / tidak memicu exit | **Terkonfirmasi** (test ada dan membuat M01 gagal) |
| T0-10: hash config dicatat di manifest | **Terkonfirmasi**, tetapi hash tidak masuk digest/`run_id` (05) |
| Ledger append-only (audit kode 18 Des) | **Sebagian.** `saksi_runs` dan `saksi_evidence_ledger` dilindungi trigger; keputusan yang dirujuk bisa ditimpa (04) |
| F-25 Fixed: `received_at` memakai waktu run nyata | **Terkonfirmasi** lewat kode (`runner.rs`, `rt.clock.now()`) |
| C-07: evaluator referensi dan expected tersedia | **Terkonfirmasi**; dua cacat kecil (14) |
| C-01..C-06 belum mulai | **Terkonfirmasi.** Tidak ada test Rust yang membaca `tests/saksi_reference` |
| Run BEI `research/p0-c/` (7 trade terisi) | **Tak terverifikasi.** Data BEI tidak ada; artefak dari simulator v0.1.0 |

## 3. Bukti test

Semua hasil di bawah dari target dir terisolasi `<audit>/t-SAKSI`. Hasil awal dari target dir bersama sudah diulang.

| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-saksi-stats --locked --lib` | 13 lulus, 0 gagal |
| `cargo test -p aiges-worker --locked --test t0_17_synthetic_fixture --test p0a_vertical_slice --test json_contract` | 6 test lapor lulus; **1 di antaranya SKIPPED** (E2E BEI, data tidak ada), jadi 5 benar-benar jalan |
| `python3 -m unittest test_ref` | 38 lulus |
| `python3 run.py` | `reference self-check: OK`, git tetap bersih |
| Hitung tangan oracle (skrip terpisah, tidak mengimpor `ref_*`) | Cocok: PnL dan R E-05..E-10, E-12, E-13, E-16, E-19, E-21; P-04..P-07, P-09; M-03, M-05, M-06 |

**Tidak dibuktikan:** data BEI nyata; kecocokan simulator Rust dengan suite v1; biaya/swap forex dan crypto; Windows; jalur daemon untuk job SAKSI (yang diuji `run_cli_job`/`execute_job`). Tidak ada kode interval kepercayaan, bootstrap, atau walk-forward di `saksi-stats` (D-track), jadi matematika CI tidak bisa diaudit. Statistik yang ada menangani sampel kosong dengan `None`.

## 4. PoC/runtime

- 5 test runner dan 9 test simulator ditulis. 4 test runner dan semua 9 test simulator gagal sesuai dugaan; 1 test runner (`c_rerun_...`) hanya mencetak, buktinya isi DB.
- Runner tidak bisa membaca fixture sintetis langsung, jadi `source_product` bar diganti ke `idx_equity_eod_professional` di test. Kode produksi tidak diubah.
- Kode reproduksi disimpan sebagai `repro_AUD-P0-SAKSI_runner.txt` dan `repro_AUD-P0-SAKSI_simulator.txt` di worktree.

## 5. Temuan

### AUD-P0-SAKSI-01 — Jalur nyata `run-saksi-shadow` tidak pernah menemukan harga: semua kandidat jadi `unfilled_expired`

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | INTEGRATION_BUG | Critical | P0 | `crates/saksi-stats/src/lib.rs:201-207`; `apps/worker/src/runner.rs:908, 1013-1016`; `apps/worker/tests/p0a_vertical_slice.rs:471-499` | `eb09136` (T0-03, PR #9); terbawa ke `dafb2aa` |

- **Expected:** Fixture yang sama dengan T0-17 lewat job `run_saksi_shadow` memberi 1 TP, 1 SL, 1 unfilled.
- **Actual:** Runner memberi 0 terisi, 3 unfilled. Job tetap `SUCCEEDED`, `golden_replay_exact_match=true`, dan hasil salah masuk Evidence Ledger.
- **Reproduksi:** test `a_runner_fills_like_t0_17` (Lampiran A).
- **Bukti (output asli):**

```text
candidates=3 filled=0 tp=0 sl=0 unfilled=3
  left: (Some(0), Some(0), Some(3))
 right: (Some(1), Some(1), Some(1))

Uji sebab (kunci lookup simulator diganti ke listing_id, lalu dikembalikan):
candidates=3 filled=2 tp=1 sl=1 unfilled=1   -> test lulus
```
- **Akar masalah:** Runner membuat map bar dan profile berkunci `listing_id` (`bei:IDX:BBCA:MB`), tetapi simulator mencari dengan `symbol` (`BBCA`). Kalau tidak ketemu, `unwrap_or(&empty_bars)` diam-diam memakai daftar kosong. Test T0-17 tidak menangkapnya karena membuat map sendiri berkunci symbol; test BEI memakai kunci `listing_id`, tetapi tidak pernah memeriksa jumlah fill.
- **Dampak:** Setiap run SAKSI nyata sejak T0-03 tidak punya nilai: tidak ada trade, expectancy, MFE/MAE, atau Tier-2. Profile juga tidak ketemu, jadi lot size jatuh ke default 100 dan `pre_signal_snapshot` berisi `missing_decision_bar`. Artefak lama `research/p0-c/` berasal dari v0.1.0 (sebelum regresi), jadi tidak membuktikan kode sekarang.
- **Usulan fix:** Pakai `listing_id` sebagai kunci di simulator (termasuk `OpenPortfolioPos.ticker` untuk mark dan cek duplikat), sesuaikan map di T0-17, dan kembalikan error bila listing kandidat tidak ada di map.
- **Test yang dibutuhkan:** Test yang memanggil `run_cli_job(RunSaksiShadow)` dan memeriksa TP/SL/unfilled; test simulator: listing tidak ada -> error.

### AUD-P0-SAKSI-02 — Gap menembus entry dan SL di bar pengisian dicatat sebagai SL yang UNTUNG

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | LOGIC_BUG | High | P0 | `crates/saksi-stats/src/lib.rs:587, 645-653, 698, 738, 767` | `511c374` (T0-06); aturan awal `72a16c5` |

- **Expected:** Long limit 10.000, SL 9.500, bar dibuka 9.200: hasil tidak boleh laba. SL adalah stop-market, keluar di harga pertama sesudah gap (`SAKSI-C04`, `SAV-02`).
- **Actual:** Terisi di 9.200, lalu "keluar" di SL 9.500: gross +300.000, R +4,33. Short simetris: +3,68R. MFE menjadi 100 miliar R.
- **Reproduksi:** test `f1_fill_bar_gap_through_sl_must_not_be_a_profit` (Lampiran B).
- **Bukti (output asli):**

```text
LONG fill=Some(9200) exit=Some(9500) outcome=stop_loss_hit gross=300000 net=243750 R=Some(4.333333333256296) mfe=Some(100000000000.0) mae=Some(-200000000000.0)
SHORT fill=Some(10800) exit=Some(10500) outcome=stop_loss_hit gross=300000 net=235950 R=Some(3.683840749357005) mfe=Some(100000000000.0) mae=Some(-200000000000.0)
```
- **Akar masalah:** `gapped_through_sl` sengaja dimatikan di bar pengisian (`!is_fill_bar`), sementara fill memakai harga open yang sudah melewati SL. Jarak risiko negatif lalu ditutup dengan `.max(0.000000001)`.
- **Dampak:** Kejadian terburuk (gap besar) berubah jadi kemenangan. `win_rate`, `net_expectancy_r`, dan terutama `avg_mfe_r`/`avg_mae_r` rusak oleh satu trade. Fill model lain memang menunggu C-01, tetapi laba di SL salah menurut kontrak mana pun.
- **Usulan fix:** Bila fill berada di atau melewati SL: keluar di `min(SL, open)` untuk long (short dibalik) dengan status gap. Hapus lantai `1e-9`; jarak risiko <= 0 harus ditangani eksplisit.
- **Test yang dibutuhkan:** Gap entry+SL untuk long dan short; pastikan gross <= 0 dan MFE/MAE wajar.

### AUD-P0-SAKSI-03 — Tier-2 memakai fill masa depan: order yang belum terisi dihitung sebagai posisi terbuka dan punya floating PnL

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | LOGIC_BUG | High | P0 | `crates/saksi-stats/src/lib.rs:132-144, 247-277, 412-438` | `72a16c5`, `4f348ca` |

- **Expected:** Keputusan Tier-2 pada tanggal D hanya bergantung pada data sampai D (`SAKSI-C12`, larangan look-ahead).
- **Actual:** Kandidat disimulasikan sampai selesai lebih dulu, lalu dimasukkan ke buku bila KELAK terisi. Hasilnya: (a) B diterima/ditolak tergantung harga A tiga hari kemudian; (b) order A yang belum terisi punya floating PnL; (c) laba semu itu menutupi soft stop.
- **Reproduksi:** test `f2_...`, `f3_...`, `g1_...` (Lampiran B).
- **Bukti (output asli):**

```text
A terisi di hari 3 -> B skipped_portfolio_tier2_limit; A tidak terisi -> B timeout_close
A fill_date=Some(2021-01-07); snapshot B tgl 2021-01-05: open=1 floating=2000000
tanpa order pending: daily_loss_pct=0.035 skip=Some(SoftDailyLoss)
dengan order pending: daily_loss_pct=0.027 skip=None
```
- **Akar masalah:** `OpenPortfolioPos` tidak menyimpan `fill_date`, dan buku diisi dari hasil akhir simulasi, bukan dari kejadian per tanggal.
- **Dampak:** Kohor Primary Portfolio-Constrained mengandung look-ahead, dan daily loss stop bisa lolos (fail-open). C-02 memang belum mulai, tetapi angka dari kode sekarang sudah dilaporkan sebagai kohor resmi. Saat ini tertutup oleh temuan 01; begitu 01 diperbaiki, bug ini aktif.
- **Usulan fix:** Simpan `fill_date`. Sebelum fill: hitung sebagai order pending (kebijakan reservasi slot/margin yang tidak bergantung pada masa depan) dengan floating 0; buang saat expiry.
- **Test yang dibutuhkan:** Dua dunia dengan data identik sampai D tetapi beda sesudahnya harus memberi keputusan Tier-2 identik.

### AUD-P0-SAKSI-04 — Run kedua menimpa keputusan Research/Risk/Event yang dirujuk Evidence Ledger

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | DATA_INTEGRITY_BUG | High | P0 | `crates/storage/src/lib.rs:1544`; `apps/worker/src/runner.rs:1007-1009`; `crates/research/src/lib.rs:746` | `8395b24` (baris sekarang) |

- **Expected:** Keputusan di balik ledger append-only tidak berubah (`FR-SAKSI-06`, `NFR-05`, `TP-07`).
- **Actual:** Run 1 (equity 100 juta) mencatat 3 kandidat Primary. Run 2 (equity 1 juta) mengganti ketiga keputusan menjadi REJECT. Ledger run 1 tetap berkata Primary, tetapi record yang dirujuk berkata REJECT.
- **Reproduksi:** test `c_rerun_...` (Lampiran A), lalu DB dibaca. Test ini hanya mencetak; buktinya isi DB di bawah.
- **Bukti (output asli):**

```text
ledger:    ('saksi-17401e1663792017', 'SYTP', 'primary_portfolio_constrained')
           ('saksi-ece639b09b28d3d7', 'SYTP', 'counterfactual_risk_rejected')
decisions: ('SYTP', 'REJECT', 0) equity= 1000000      <- keputusan run 1 (equity 100000000) hilang
```
- **Akar masalah:** `signal_id` hanya hash dari engine/pattern/listing/tanggal, tabel `evaluated_research_records` ditulis dengan `INSERT OR REPLACE`, dan tidak punya trigger append-only. `audit_saksi_ledger_integrity` hanya mengecek id ada, jadi tetap 0 orphan.
- **Dampak:** Keputusan run lama tidak bisa direkonstruksi. Penulisan ini juga di-commit sebelum simulasi, jadi run yang gagal pun sudah mengubah keputusan lama.
- **Usulan fix:** Simpan keputusan per run (kunci `run_id + signal_id`) atau insert-only dengan cek hash isi; tambahkan trigger; tulis keputusan dan hasil dalam satu transaksi.
- **Test yang dibutuhkan:** Run ulang dengan rules/equity berbeda tidak mengubah record run pertama; `UPDATE`/`REPLACE` ditolak DB.

### AUD-P0-SAKSI-05 — `run_id`/digest tidak mencakup input run: konfigurasi berbeda bertabrakan dan run sah gagal

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | DATA_INTEGRITY_BUG | Medium | P1 | `crates/saksi-stats/src/lib.rs:1158-1215`; `apps/worker/src/runner.rs:1037-1043` | `72a16c5` |

- **Expected:** Run dengan input berbeda punya identitas berbeda (ADR-032, ARCHITECTURE 11.2).
- **Actual:** Digest hanya memuat versi rules/biaya, bukan `rules_sha256`/`cost_model_sha256`. SL, TP, MFE/MAE, lot, `bars_held`, jumlah ABSTAIN, dan hash dataset juga tidak masuk. Rentang tanggal lebih lebar yang hanya menambah ABSTAIN menghasilkan `run_id` sama lalu job gagal permanen.
- **Reproduksi:** test `f6_...` (Lampiran B) dan `b_rerun_...` (Lampiran A).
- **Bukti (output asli):**

```text
rules sha beda: run_id saksi-3a72f08116e3dffd vs saksi-3a72f08116e3dffd
TP beda: run_id saksi-3a72f08116e3dffd
high bar beda (mfe Some(0.2) vs Some(1.8)): run_id saksi-3a72f08116e3dffd
run2 = Err("storage error: SAKSI run identity already exists with different payload: run_id=saksi-02316f53ed775a2f")
```
- **Akar masalah:** Digest disusun dari daftar field terbatas, padahal dipakai juga sebagai identitas run.
- **Dampak:** Storage menolak tabrakan (fail-closed, bagus), jadi tidak ada data tertimpa di `saksi_runs`. Tetapi run sah gagal, dan "golden replay cocok" tidak membuktikan MFE/MAE, level, atau dataset sama.
- **Usulan fix:** Masukkan hash config, hash dataset, rentang tanggal, equity, jumlah ABSTAIN, dan seluruh payload hasil (tanpa `received_at`) ke digest. Naikkan `simulator_version`.
- **Test yang dibutuhkan:** Ubah tiap input satu per satu; digest harus berubah.

### AUD-P0-SAKSI-06 — `--decision-time` eksplisit tidak dicek terhadap tanggal, dan satu nilai dipakai untuk semua tanggal

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | LOGIC_BUG | Medium | P1 | `apps/worker/src/runner.rs:593-603, 929-947` | `52173f5` (PR #50) |

- **Expected:** `decision_time` sebelum bar keputusan tersedia harus ditolak; run banyak hari memakai waktu keputusan per hari.
- **Actual:** Bar 27 Feb diputuskan dengan `decision_time` 1 Feb dan tetap menghasilkan 3 kandidat.
- **Reproduksi:** test `d_decision_time_...` (Lampiran A).
- **Bukti (output asli):**

```text
diterima: signal=5 records
3
decision_time 2026-02-01 untuk bar 2026-02-27 diterima
```
- **Akar masalah:** Cabang eksplisit langsung mengembalikan nilai tanpa validasi. Seed kalender IDX tidak mengisi `venue_calendar_sessions`, jadi pada DB IDX sekarang nilai eksplisit adalah satu-satunya jalan, dan otomatis sama untuk semua tanggal.
- **Dampak:** Filter point-in-time tidak berarti. Bar tanpa `available_at` memang dicatat sebagai bukti penentang, tetapi tetap dipakai. Nilai yang jauh di depan juga membuat Market Clock memilih versi kalender yang belum diketahui saat itu.
- **Usulan fix:** Tolak bila `decision_time` lebih awal dari penutupan tanggal itu; untuk rentang, minta jam lokal + zona, bukan satu instant.
- **Test yang dibutuhkan:** Eksplisit sebelum tanggal -> error; rentang 2 hari -> dua `decision_time` berbeda.

### AUD-P0-SAKSI-07 — `timeout_seconds` tidak membatasi durasi job

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | RUNTIME_BUG | Medium | P1 | `apps/worker/src/runner.rs:265-276` | `dafb2aa` (T0-16, PR #42) |

- **Expected:** Job dengan timeout 5 detik berhenti sebagai `TIMED_OUT`.
- **Actual:** Job berjalan 30 detik (jam simulasi) dan sukses.
- **Reproduksi:** test `e_timeout_...` (Lampiran A).
- **Bukti (output asli):**

```text
waktu simulasi terpakai = 30 dtk, timeout = 5 dtk, ok=true
```
- **Akar masalah:** Timeout dihitung dari heartbeat terakhir, dan heartbeat diperbarui setiap checkpoint >= 1 detik. Yang terdeteksi hanya jeda antar checkpoint. Test T0-16 hanya menguji jeda itu.
- **Dampak:** Job panjang (SAKSI, backfill) bisa berjalan tanpa batas selama terus melewati checkpoint. `deadline` tetap bekerja. Mungkin beririsan dengan auditor engine host.
- **Usulan fix:** Bandingkan dengan `started_at` attempt; pisahkan ambang heartbeat basi.
- **Test yang dibutuhkan:** Clock maju 2 detik per panggilan, timeout 5 detik -> `TIMED_OUT`.

### AUD-P0-SAKSI-08 — Data kosong atau terpotong dilaporkan sebagai hasil (`unfilled_expired` / `timeout_close`)

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | DATA_QUALITY_BUG | Medium | P1 | `crates/saksi-stats/src/lib.rs:202-206, 594-640, 853-932` | `72a16c5` |

- **Expected:** Tanpa data sampai expiry/horizon, hasil berstatus tidak lengkap/masih terbuka (`SAKSI-C09`; evaluator referensi memakai `OPEN_AT_END`).
- **Actual:** Tanpa bar sama sekali -> `unfilled_expired`. Baru 1 dari 10 bar -> `timeout_close` dan masuk expectancy.
- **Reproduksi:** test `g2_...` (Lampiran B).
- **Bukti (output asli):**

```text
tanpa bar: outcome=unfilled_expired lifecycle=EXPIRED held=0 R=None note=LONG limit 10000 not reached within expiry (5 bars / 2021-01-14)
1 dari 10 bar: outcome=timeout_close lifecycle=CLOSED held=1 R=Some(-0.018226600985221674) note=observation sample ended on 2021-01-05 before horizon (1/10 bars); marked closed at 10050
```
- **Akar masalah:** Tidak ada status untuk pengamatan yang belum selesai.
- **Dampak:** Inilah yang menyembunyikan temuan 01. Pada sampel pendek (26 hari), trade di akhir sampel mengaburkan statistik timeout; petunjuknya hanya di `audit_note`.
- **Usulan fix:** Tambah outcome tidak lengkap dan keluarkan dari win rate/expectancy; hitung terpisah.
- **Test yang dibutuhkan:** Dua kasus di atas.

### AUD-P0-SAKSI-09 — Lot dan lot size karangan: Primary dengan lot < 1 disimulasikan 1 lot, profile hilang = 100 lembar

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED (laten untuk IDX) | LOGIC_BUG | Medium | P1 | `crates/saksi-stats/src/lib.rs:208-218` | `72a16c5` |

- **Expected:** Primary memakai ukuran dari Risk; profile hilang -> error.
- **Actual:** Risk 0,10 lot disimulasikan 1 lot (10x). Profile yang tidak ada diganti lot size 100.
- **Reproduksi:** test `f5_...` (Lampiran B).
- **Bukti (output asli):**

```text
risk lots=0.10 -> simulated lots=1 shares=100
```
- **Akar masalah:** Fallback "1 lot" untuk counterfactual juga berlaku di Primary.
- **Dampak:** IDX memakai lot bulat sehingga belum kena. Forex/crypto (0,01 lot) akan salah PnL, margin, dan daily loss.
- **Usulan fix:** Fallback 1 unit hanya untuk counterfactual yang ditolak Risk; Primary wajib lot Risk > 0; hapus default 100.
- **Test yang dibutuhkan:** Lot pecahan di Primary; profile hilang -> error.

### AUD-P0-SAKSI-10 — Klaim end-to-end berlebih: job SAKSI sendiri tidak punya test

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | TECHNICAL_DEBT | Medium | P1 | `apps/worker/src/runner.rs:882-1120`; `docs/roadmap/ROADMAP.md:136` | `dafb2aa` |

- **Expected:** T0-17 "Selesai" mencakup jalur research -> risk -> event -> SAKSI -> ledger yang dipakai produk.
- **Actual:** Test menyusun ulang pipeline di dalam test; `run_saksi_shadow` tidak dipanggil test mana pun. `t0_17` tidak bisa lewat runner karena sumber data runner di-hardcode `idx_equity_eod_professional`.
- **Reproduksi:** mutasi M16, M17, M18 (Bab 6).
- **Bukti (output asli):**

```text
M16 runner: Event Gate diabaikan (paksa Clear) | pass(38)
M17 runner: Risk diabaikan (paksa Allow) | pass(38)
M18 runner: ledger tidak ditulis, sukses dilaporkan | pass(38)
```
- **Akar masalah:** Logika orkestrasi digandakan di test.
- **Dampak:** Gerbang Event/Risk atau penulisan ledger bisa hilang dari jalur nyata tanpa CI merah. Kode sekarang memang memanggil kedua gerbang; yang kurang adalah penjaganya.
- **Usulan fix:** Pisahkan inti `run_saksi_shadow` agar test memakai fungsi yang sama; sumber data jadi parameter.
- **Test yang dibutuhkan:** Test job nyata dengan kasus LOCKOUT, REJECT, dan jumlah baris ledger.

### AUD-P0-SAKSI-11 — MFE/MAE menghitung harga sesudah posisi keluar karena gap

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | LOGIC_BUG | Low | P2 | `crates/saksi-stats/src/lib.rs:675-691` | `72a16c5` |

- **Expected:** Posisi keluar di open 9.200: MFE <= 0 dan MAE = -1,6R.
- **Actual:** MFE 1,8R dan MAE -4,0R dari high/low sesudah keluar.
- **Reproduksi:** test `f4_...` (Lampiran B).
- **Bukti (output asli):**

```text
outcome=gap_through_sl exit=Some(9200) mfe=Some(1.8) mae=Some(-4.0)
```
- **Akar masalah:** Ekskursi dihitung dari seluruh bar sebelum cek gap.
- **Dampak:** Bias diagnosis exit; tidak mengubah PnL.
- **Usulan fix:** Untuk exit di open, pakai harga open saja.
- **Test yang dibutuhkan:** Kasus gap keluar lalu harga berbalik.

### AUD-P0-SAKSI-12 — `recorder_pre_signal_available=true` hanya karena label origin

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED (laten) | DATA_INTEGRITY_BUG | Low | P2 | `crates/saksi-stats/src/lib.rs:67-83` | `72a16c5` |

- **Expected:** Hanya true bila ada snapshot recorder sebelum sinyal (`SAKSI-C13`).
- **Actual:** True walau bid kosong dan bar keputusan tidak ada.
- **Reproduksi:** test `f7_...` (Lampiran B).
- **Bukti (output asli):**

```text
recorder=true bid=None state=missing_decision_bar limitation=None
```
- **Akar masalah:** Flag diturunkan dari `DataOriginClass::ForwardRecorded`, bukan dari bukti.
- **Dampak:** Belum kena: runner selalu mengirim `OfficialSchemaSample`.
- **Usulan fix:** Minta referensi segmen recorder sebagai input.
- **Test yang dibutuhkan:** ForwardRecorded tanpa quote -> false + limitation.

### AUD-P0-SAKSI-13 — Job tetap sukses walau replay tidak cocok atau ada orphan

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED (trace kode) | FAILURE_RECOVERY_BUG | Low | P2 | `apps/worker/src/runner.rs:1037-1043, 1053-1080` | `dafb2aa` |

- **Expected:** Mismatch replay atau orphan > 0 menggagalkan job (`FR-SAKSI-07`, `TP-07`).
- **Actual:** Keduanya hanya dicetak di laporan; ledger sudah ditulis.
- **Reproduksi:** trace: tidak ada cabang yang membaca `golden_replay_exact_match` atau `orphan_rows` selain output JSON/findings.
- **Bukti (output asli):**

```text
let golden_replay_exact_match = sim...digest == replay...digest;   // hanya masuk JSON dan findings
let (ledger_rows, orphan_rows) = ...audit_saksi_ledger_integrity(...)?;   // idem
```
- **Akar masalah:** Hasil cek tidak dijadikan gerbang.
- **Dampak:** Orphan sulit terjadi karena FOREIGN KEY; replay dijalankan di proses yang sama dengan input di memori, jadi buktinya lemah.
- **Usulan fix:** Kembalikan error sebelum persist bila tidak cocok.
- **Test yang dibutuhkan:** Suntik mismatch -> job gagal, ledger kosong.

### AUD-P0-SAKSI-14 — Oracle: dua cacat kecil di evaluator referensi

| Status | Kategori | Severity | Prioritas | Lokasi | Commit asal |
|---|---|---|---|---|---|
| CONFIRMED | LOGIC_BUG | Low | P2 | `tests/saksi_reference/ref_core.py:425, 539` | tidak dicek |

- **Expected:** (a) Komponen uang E-21 dalam mata uang akun atau berlabel. (b) O-13: bar tanpa tick yang menyentuh SL ditandai ambigu.
- **Actual:** (a) `spread_cost_entry` 0,50 adalah CHF di samping angka USD (seharusnya 0,56 USD). (b) SL bar-only tanpa TP diberi `ambiguous=False`.
- **Reproduksi:** skrip hitung tangan + variasi E-08 tanpa TP.
- **Bukti (output asli):**

```text
E-21 spread_cost_entry 0.50 | CHF 0.5 | USD 0.5554
bar-only SL tanpa TP: reason SL ambiguous False (teks O-13: ditandai ambigu)
```
- **Akar masalah:** (a) Tidak lewat `convert_to_account`. (b) Flag diisi `hit_tp`.
- **Dampak:** PnL dan R tidak salah. (a) akan membuat SAKSI yang benar terlihat beda di field itu. (b) bisa juga berarti teks O-13 hanya untuk kasus E-08; perlu keputusan owner karena suite terkunci.
- **Usulan fix:** Konversi atau beri label mata uang; owner menegaskan O-13.
- **Test yang dibutuhkan:** Assertion untuk kedua kasus.

## 6. Tabel mutasi

| ID | Mutasi | Hasil |
|---|---|---|
| M01 | Entry look-ahead (`>` jadi `>=` decision_date) | KILLED |
| M02 | Bar ambigu keluar di TP | KILLED |
| M03 | Gap keluar di harga SL | KILLED |
| M04 | `expiry_bars` off-by-one | **SURVIVED** |
| M05 | `valid_until` jadi eksklusif | **SURVIVED** |
| M06 | Biaya menambah PnL | KILLED |
| M07 | Horizon off-by-one | **SURVIVED** |
| M08 | Hard daily loss dimatikan | **SURVIVED** |
| M09 | Soft daily loss dimatikan | **SURVIVED** |
| M10 | Settlement `<=` jadi `<` | **SURVIVED** |
| M11 | Cek duplicate ticker dimatikan | **SURVIVED** |
| M12 | SL di bar pengisian diabaikan | **SURVIVED** |
| M13 | TP di bar pengisian dihitung menang | **SURVIVED** |
| M14 | Expectancy dibagi semua trade terisi | **SURVIVED** |
| M15 | Max drawdown selalu 0 | **SURVIVED** |
| M16 | Runner: Event Gate diabaikan | **SURVIVED** |
| M17 | Runner: Risk diabaikan | **SURVIVED** |
| M18 | Runner: ledger tidak ditulis | **SURVIVED** |

18 mutasi, 4 tertangkap, 14 lolos, 0 gagal compile. Mutasi simulator diuji dengan 13 test `saksi-stats`; bila lolos, lanjut 38 test worker. M16-M18 diuji dengan 38 test worker (lib, t0_17, p0a_vertical_slice, json_contract, t0_16). Test crate lain (storage, daemon, service) tidak dijalankan untuk mutasi ini. Semua dikembalikan (`git diff` bersih).

## 7. Kepatuhan PRD

"Sebagian/Tidak" yang masuk C-01..C-09 adalah pekerjaan belum mulai, bukan bug.

| FR | Status | Keterangan |
|---|---|---|
| FR-SAKSI-01, SAKSI-C01, C02 | Sebagian | Bar harian, sentuhan wick, tanpa latency/bid-ask (C-01) |
| SAKSI-C03 | Sebagian | SL-first dan ambigu ada; exit SL tanpa `min(SL, open)` di bar pengisian (02) |
| SAKSI-C04 | Sebagian | Gap sesudah bar pengisian benar; di bar pengisian salah (02) |
| SAKSI-C05, C07, C11, C14; FR-SAKSI-20 | Tidak | C-01 / C-08. Harga raw tanpa penyesuaian corporate action |
| SAKSI-C06 | Ada | Beku, exposure dipertahankan, `stale_mark` |
| FR-SAKSI-02, SAKSI-C08, FR-SAKSI-21 | Sebagian | Bps/per lot ada; swap tidak dibebankan simulator; `bid_ask` ditolak fail-closed |
| SAKSI-C09 | Sebagian | Timeout/expiry ada; data terpotong salah label (08) |
| FR-SAKSI-05, SAKSI-C10 | Sebagian | Kohor terpisah di simulator; jalur nyata rusak (01) |
| SAKSI-C12, TP-05 | Sebagian | Urutan deterministik ada; look-ahead (03); sisanya C-02 |
| SAKSI-C13, FR-SAKSI-06, 07, TP-07 | Sebagian | Trigger ada; 04, 05, 13; sisanya C-03 |
| SAKSI-C15 | Tidak | R dihitung dari harga fill, bukan `planned_risk` sizing (C-01) |
| FR-SAKSI-22, TP-04 | Sebagian | Oracle ada; belum dipakai Rust (C-04) |

## 8. Kepatuhan ARCHITECTURE

| Bagian | Status |
|---|---|
| Bab 11.1 simulator murni, tidak bergantung `research` | Sesuai |
| Bab 11.2 manifest memuat hash dataset dan versi profile | Tidak: hash dataset/profile tidak ada (05) |
| Bab 8.3 ledger append-only | Sebagian (04); hash chain memang P1 |
| Bab 5.4 `Clock` dan `decision_time` sebagai input | Sesuai, tetapi nilai eksplisit tidak divalidasi (06) |
| Bab 5.2 timeout job | Tidak sesuai (07) |
| Bab 11.3 statistik | Belum ada (D-track) |

## 9. Perbaikan yang dibutuhkan

1. **P0:** 01 dulu, beserta test job nyata (10). Lalu 02, 03, 04 sebelum hasil SAKSI dipakai.
2. **P1:** 05, 06, 07, 08, 09.
3. **P2:** 11, 12, 13, 14.
4. Tutup 14 mutasi yang lolos; paling penting hard/soft daily loss, SL di bar pengisian, dan gerbang di runner.
5. Run SAKSI yang dibuat antara `eb09136` dan fix 01 harus ditandai tidak valid.

## 10. Verdict domain

**FAIL.** Jalur nyata `run-saksi-shadow` tidak pernah mengisi satu trade pun, tetapi melapor sukses dan menulis hasil itu ke ledger. Fungsi simulator yang dipanggil langsung masih mencatat laba pada gap terburuk dan memakai fill masa depan di Tier-2. Evaluator referensi Python: PASS WITH LIMITATIONS; angka sampelnya benar.

## Lampiran A — reproduksi runner

Salin ke `apps/worker/tests/aud_saksi_runner.rs`, lalu `cargo test -p aiges-worker --locked --test aud_saksi_runner -- --nocapture --test-threads=1`.

```rust
use aiges_data::{synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED};
use aiges_domain::{utc_from_text, Clock, DataOriginClass, FixedClock, JobType, NewJob, JobScope};
use aiges_storage::SqliteMarketStore;
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::runner::{execute_job, run_cli_job, JobExecutionError, JobInterrupt, RunSaksiShadowParams};
use chrono::{DateTime, Duration, Utc};
use std::sync::atomic::{AtomicI64, Ordering};

fn cfg(n: &str) -> String { format!("{}/../../config/{n}", env!("CARGO_MANIFEST_DIR")) }

fn store() -> SqliteMarketStore {
    let mut b = fetch_for_research_saksi(
        &SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED),
        &HistoricalRequest { source: "synthetic_fixture".into(), origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap() }).unwrap();
    // satu-satunya source_product yang dibaca runner
    for bar in &mut b.daily_bars { bar.source_product = "idx_equity_eod_professional".into(); }
    let mut s = SqliteMarketStore::open_in_memory().unwrap();
    s.persist_ingestion(&b.provenance, &b.artifacts, &b.instruments, &b.daily_bars, &b.index_bars,
        &b.corporate_actions, &b.trading_states, &b.quarantine).unwrap();
    s
}

fn params(start: chrono::NaiveDate, end: chrono::NaiveDate, dt: &str, equity: &str, rules: &str) -> serde_json::Value {
    serde_json::to_value(RunSaksiShadowParams {
        start_date: start.to_string(), end_date: end.to_string(), decision_time: Some(dt.into()),
        equity_idr: equity.into(), horizon_bars: 10, rules_config: rules.into(),
        cost_model_config: cfg("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: cfg("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: cfg("event_gate.idx_exploratory_v0_1.toml"),
    }).unwrap()
}
fn clk() -> FixedClock { FixedClock::new(utc_from_text("2026-12-20T00:00:00Z").unwrap()) }
const DT: &str = "2026-12-18T00:00:00Z";
fn rules() -> String { cfg("master_rules.idx_exploratory_p0.toml") }
fn run(s: &mut SqliteMarketStore, p: serde_json::Value) -> Result<serde_json::Value, String> {
    run_cli_job(JobType::RunSaksiShadow, p, vec!["db:mem".into()], s, &clk())
        .map(|o| serde_json::from_str(&o.output_json).unwrap())
}

/// Jalur nyata harus memberi hasil yang sama dengan test T0-17: 1 TP, 1 SL, 1 unfilled.
#[test]
fn a_runner_fills_like_t0_17() {
    let d = synthetic_decision_date();
    let v = run(&mut store(), params(d, d, DT, "100000000", &rules())).unwrap();
    let q = &v["saksi_report"]["primary_signal_quality_cohort"];
    println!("candidates={} filled={} tp={} sl={} unfilled={}", q["candidates_total"], q["filled_trades"], q["tp_hits"], q["sl_hits"], q["unfilled_expired"]);
    assert_eq!((q["tp_hits"].as_u64(), q["sl_hits"].as_u64(), q["unfilled_expired"].as_u64()), (Some(1), Some(1), Some(1)));
}

/// Menambah hari yang hanya berisi ABSTAIN harus sah.
#[test]
fn b_rerun_with_wider_window_of_abstains() {
    let d = synthetic_decision_date();
    let mut s = store();
    let early = d - Duration::days(4);
    let a = run(&mut s, params(early, early, DT, "100000000", &rules())).unwrap();
    println!("run1 id={} records={}", a["saksi_report"]["manifest"]["run_id"], a["saksi_report"]["total_evaluated_records"]);
    let b = run(&mut s, params(early - Duration::days(3), early, DT, "100000000", &rules()));
    println!("run2 = {:?}", b.as_ref().map(|v| v["saksi_report"]["manifest"]["run_id"].clone()));
    assert!(b.is_ok(), "jendela lebih lebar gagal: {:?}", b.err());
}

/// Keputusan yang dirujuk ledger run pertama tidak boleh berubah oleh run kedua.
#[test]
fn c_rerun_must_not_mutate_decisions_behind_ledger() {
    let d = synthetic_decision_date();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("a.sqlite");
    let mut b = fetch_for_research_saksi(&SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED),
        &HistoricalRequest { source: "synthetic_fixture".into(), origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap() }).unwrap();
    for bar in &mut b.daily_bars { bar.source_product = "idx_equity_eod_professional".into(); }
    let mut s = SqliteMarketStore::open(&db).unwrap();
    s.persist_ingestion(&b.provenance, &b.artifacts, &b.instruments, &b.daily_bars, &b.index_bars,
        &b.corporate_actions, &b.trading_states, &b.quarantine).unwrap();
    let a = run(&mut s, params(d, d, DT, "100000000", &rules())).unwrap();
    let n1 = s.count_evaluated_research_records().unwrap();
    // equity kecil -> Risk menolak kandidat yang sama
    let c = run(&mut s, params(d, d, DT, "1000000", &rules())).unwrap();
    println!("run1={} primary={}", a["saksi_report"]["manifest"]["run_id"], a["saksi_report"]["primary_cohort"]["candidates_total"]);
    println!("run2={} primary={}", c["saksi_report"]["manifest"]["run_id"], c["saksi_report"]["primary_cohort"]["candidates_total"]);
    println!("records sesudah run1={n1} sesudah run2={}", s.count_evaluated_research_records().unwrap());
    drop(s);
    std::fs::copy(&db, "/tmp/aud_saksi_c.sqlite").unwrap();
    for ext in ["-wal", "-shm"] { let _ = std::fs::copy(format!("{}{ext}", db.display()), format!("/tmp/aud_saksi_c.sqlite{ext}")); }
}

/// decision_time sebelum tanggal keputusan = look-ahead; harus ditolak.
#[test]
fn d_decision_time_before_decision_date_must_be_rejected() {
    let d = synthetic_decision_date();
    let r = run(&mut store(), params(d, d, "2026-02-01T00:00:00Z", "100000000", &rules()));
    if let Ok(v) = &r { println!("diterima: signal={} records", v["saksi_report"]["total_evaluated_records"]); println!("{}", v["saksi_report"]["primary_signal_quality_cohort"]["candidates_total"]); }
    assert!(r.is_err(), "decision_time 2026-02-01 untuk bar 2026-02-27 diterima");
}

struct Ticking { t: AtomicI64, step: i64 }
impl Clock for Ticking { fn now(&self) -> DateTime<Utc> {
    DateTime::from_timestamp(self.t.fetch_add(self.step, Ordering::SeqCst), 0).unwrap() } }

/// timeout_seconds=5, tiap checkpoint maju 2 dtk, total jauh > 5 dtk.
#[test]
fn e_timeout_is_enforced_on_total_runtime() {
    let d = synthetic_decision_date();
    let mut s = store();
    let t0 = utc_from_text("2026-12-20T00:00:00Z").unwrap();
    let job = NewJob { job_type: JobType::RunSaksiShadow,
        scope: JobScope { market: "idx_equity".into(), instruments: vec![], team: "research".into(), role: "saksi-shadow".into(),
            priority: 0, priority_reason: "audit".into(), requester: "cli:owner".into() },
        input_refs: vec!["db:mem".into()], idempotency_key: "k".into(),
        payload: params(d - Duration::days(14), d, DT, "100000000", &rules()),
        scheduled_at: None, deadline: None, timeout_seconds: 5, max_attempts: 1 };
    let id = s.submit_job(&job, t0).unwrap().job.job_id;
    let c = s.claim_job(&id, t0).unwrap().unwrap();
    let k = Ticking { t: AtomicI64::new(t0.timestamp()), step: 2 };
    let r = execute_job(&c, &mut s, &k);
    println!("waktu simulasi terpakai = {} dtk, timeout = 5 dtk, ok={}", k.t.load(Ordering::SeqCst) - t0.timestamp(), r.is_ok());
    assert!(matches!(r, Err(JobExecutionError::Interrupted(JobInterrupt::TimedOut))));
}
```

## Lampiran B — reproduksi simulator

Salin ke `crates/saksi-stats/tests/aud_saksi_sim.rs`, lalu `cargo test -p aiges-saksi-stats --locked --test aud_saksi_sim -- --nocapture --test-threads=1`.

```rust
use aiges_domain::*;
use aiges_saksi_stats::run_saksi_simulation;
use chrono::{Duration, NaiveDate};
use rust_decimal_macros::dec;
use std::collections::BTreeMap;

fn d0() -> NaiveDate { NaiveDate::from_ymd_opt(2021, 1, 4).unwrap() }
fn day(n: i64) -> NaiveDate { d0() + Duration::days(n) }
fn ts() -> chrono::DateTime<chrono::Utc> { utc_from_text("2026-12-16T00:00:00Z").unwrap() }
fn rules() -> RiskMasterRules { load_master_rules_from_str(include_str!("../../../config/master_rules.idx_exploratory_p0.toml")).unwrap() }
fn cost() -> CostModel { load_cost_model_from_str(include_str!("../../../config/cost_model.idx_exploratory_v0_2.toml")).unwrap() }
fn bar(t: &str, n: i64, o: Decimal, h: Decimal, l: Decimal, c: Decimal) -> DailyBar {
    DailyBar { listing_id: ListingId::new(&format!("bei:IDX:{t}:MB")).unwrap(), symbol: Symbol::new(t).unwrap(), isin: None,
        segment: VenueSegment::new("MB").unwrap(), trade_date: day(n), prev_close: Some(c), open: Some(o), high: Some(h), low: Some(l), close: c,
        change: None, volume: Some(1000), value: Some(c * dec!(1000)), frequency: Some(10), offer: None, offer_volume: None, bid: None, bid_volume: None,
        remarks: None, adjustment_basis: PriceAdjustmentBasis::RawUnadjusted, availability: None, availability_note: None, data_quality: DataQuality::Fresh,
        source_product: "t".into(), source_file: "t".into(), timestamps: TimestampSet::received(ts()) }
}
#[allow(clippy::too_many_arguments)]
fn rec(id: &str, t: &str, n: i64, dir: Direction, entry: Decimal, sl: Decimal, tp: Decimal, lots: Decimal) -> EvaluatedResearchRecord {
    let research = ResearchOutput { signal_id: id.into(), decision_time: ts(), listing_id: ListingId::new(&format!("bei:IDX:{t}:MB")).unwrap(),
        symbol: Symbol::new(t).unwrap(), isin: None, segment: VenueSegment::new("MB").unwrap(), decision_date: day(n), engine_version: "e".into(),
        pattern_id: "p".into(), pattern_version: "1".into(), profile_version: "v".into(), research_decision: ResearchDecision::SignalCandidate,
        abstain_reason: None, candidate: Some(ResearchCandidate { direction: dir, entry_mode: EntryMode::WaitLimitLevel, entry_price: entry,
            entry_zone_low: entry, entry_zone_high: entry, stop_loss: sl, take_profit_gross: tp, invalidation_condition: "x".into(), expiry_bars: 5,
            valid_until: day(n + 10) }), supporting_evidence: vec![], opposing_evidence: vec![],
        market_context: MarketContextSnapshot { trade_date: day(n), decision_time: ts(), ihsg_close: None, ihsg_sma: None,
            ihsg_regime: MarketRegimeState::Uptrend, top_movers_derived: vec![], context_note: "x".into() } };
    let risk = RiskAssessment { risk_decision: RiskDecision::Allow, rules_version: "r".into(), rules_sha256: "s".into(), cost_model_version: "c".into(),
        cost_model_sha256: "s".into(), equity_idr: dec!(100_000_000), account_margin_cap_idr: dec!(30_000_000), allocated_capital_idr: lots * dec!(100) * entry,
        margin_utilization_pct: dec!(0), max_trade_risk_budget_idr: dec!(1_000_000), planned_risk_idr: dec!(1), stressed_risk_idr: dec!(1),
        estimated_roundtrip_cost_idr: dec!(0), net_tp_idr: dec!(1), net_rr: dec!(2), lot_size_calculated: lots, shares_calculated: lots * dec!(100), reasons: vec![] };
    let event = EventAssessment { event_decision: EventDecision::Clear, trading_calendar_status: "open".into(), macro_calendar_status: "x".into(),
        news_metadata_status: "x".into(), reasons: vec![] };
    EvaluatedResearchRecord { research, risk, event, eligible_for_saksi_primary: true, counterfactual_eligible: false }
}
fn sim(recs: &[EvaluatedResearchRecord], bars: Vec<(&str, Vec<DailyBar>)>, r: &RiskMasterRules, origin: DataOriginClass) -> aiges_saksi_stats::SaksiRunOutput {
    let m: BTreeMap<String, Vec<DailyBar>> = bars.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    run_saksi_simulation(recs, &m, &BTreeMap::new(), r, &cost(), dec!(100_000_000), origin, 10, ts()).unwrap()
}
const O: DataOriginClass = DataOriginClass::OfficialSchemaSample;
fn pc<'a>(o: &'a aiges_saksi_stats::SaksiRunOutput, id: &str) -> &'a SaksiTradeResult {
    o.results.iter().find(|r| r.signal_id == id && r.cohort == SaksiCohort::PrimaryPortfolioConstrained).unwrap()
}

/// Long limit 10_000, SL 9_500. Bar berikutnya dibuka 9_200 (gap menembus entry DAN SL).
#[test]
fn f1_fill_bar_gap_through_sl_must_not_be_a_profit() {
    let mut bad = false;
    for (dir, sl, tp, b) in [
        (Direction::Long, dec!(9500), dec!(11000), bar("AAA", 1, dec!(9200), dec!(9300), dec!(9000), dec!(9100))),
        (Direction::Short, dec!(10500), dec!(9000), bar("AAA", 1, dec!(10800), dec!(11000), dec!(10700), dec!(10900))),
    ] {
        let o = sim(&[rec("s", "AAA", 0, dir, dec!(10000), sl, tp, dec!(10))], vec![("AAA", vec![b])], &rules(), O);
        let r = pc(&o, "s");
        println!("{} fill={:?} exit={:?} outcome={} gross={} net={} R={:?} mfe={:?} mae={:?}", dir.as_str(), r.fill_price, r.exit_price, r.outcome.as_str(), r.gross_pnl_idr, r.net_pnl_idr, r.r_multiple_net, r.mfe_r, r.mae_r);
        bad |= r.gross_pnl_idr > Decimal::ZERO;
    }
    assert!(!bad, "SL hit tercatat PROFIT");
}

/// Keputusan Tier-2 untuk B (hari 0) tidak boleh berubah karena harga A di hari 3.
#[test]
fn f2_tier2_decision_must_not_depend_on_future_fill() {
    let mut r = rules(); r.max_concurrent_positions = 1;
    let recs = [rec("a", "AAA", 0, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(10)), rec("b", "BBB", 0, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(10))];
    let past = |t| bar(t, 0, dec!(1050), dec!(1060), dec!(1040), dec!(1050));
    let hi = |t, n| bar(t, n, dec!(1050), dec!(1060), dec!(1040), dec!(1050));
    let touch = |t, n| bar(t, n, dec!(1050), dec!(1060), dec!(990), dec!(1000));
    let bb = vec![past("BBB"), touch("BBB", 1), hi("BBB", 2), hi("BBB", 3)];
    let w1 = sim(&recs, vec![("AAA", vec![past("AAA"), hi("AAA", 1), hi("AAA", 2), touch("AAA", 3)]), ("BBB", bb.clone())], &r, O);
    let w2 = sim(&recs, vec![("AAA", vec![past("AAA"), hi("AAA", 1), hi("AAA", 2), hi("AAA", 3)]), ("BBB", bb)], &r, O);
    println!("A terisi di hari 3 -> B {}; A tidak terisi -> B {}", pc(&w1, "b").outcome.as_str(), pc(&w2, "b").outcome.as_str());
    assert_eq!(pc(&w1, "b").outcome, pc(&w2, "b").outcome);
}

/// Order A belum terisi pada hari 1; floating PnL dan jumlah posisi terbuka harus 0.
#[test]
fn f3_unfilled_order_has_no_floating_pnl() {
    let recs = [rec("a", "AAA", 0, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(100)), rec("b", "BBB", 1, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(10))];
    let hi = |t, n| bar(t, n, dec!(1200), dec!(1210), dec!(1190), dec!(1200));
    let o = sim(&recs, vec![("AAA", vec![hi("AAA", 0), hi("AAA", 1), hi("AAA", 2), bar("AAA", 3, dec!(1050), dec!(1060), dec!(990), dec!(1000)), hi("AAA", 4)]), ("BBB", vec![hi("BBB", 1)])], &rules(), O);
    let s = &pc(&o, "b").tier2_audit.as_ref().unwrap().portfolio_snapshot;
    println!("A fill_date={:?}; snapshot B tgl {}: open={} floating={}", pc(&o, "a").fill_date, s.decision_date, s.open_positions_count, s.floating_pnl_idr);
    assert_eq!(s.floating_pnl_idr, Decimal::ZERO);
}

/// Posisi sudah keluar di open 9_200; high 10_900 sesudahnya bukan MFE posisi.
#[test]
fn f4_excursion_must_stop_at_gap_exit() {
    let o = sim(&[rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(12000), dec!(10))],
        vec![("AAA", vec![bar("AAA", 1, dec!(10000), dec!(10000), dec!(9990), dec!(10000)), bar("AAA", 2, dec!(9200), dec!(10900), dec!(8000), dec!(10800))])], &rules(), O);
    let r = pc(&o, "s");
    println!("outcome={} exit={:?} mfe={:?} mae={:?}", r.outcome.as_str(), r.exit_price, r.mfe_r, r.mae_r);
    assert!(r.mfe_r.unwrap() <= 0.0 && r.mae_r.unwrap() >= -1.6 - 1e-9);
}

/// Risk mengizinkan 0,10 lot; SAKSI Primary harus mensimulasikan 0,10 lot.
#[test]
fn f5_primary_uses_risk_lot_size() {
    let o = sim(&[rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(11000), dec!(0.10))],
        vec![("AAA", vec![bar("AAA", 1, dec!(10000), dec!(10100), dec!(9990), dec!(10050))])], &rules(), O);
    println!("risk lots=0.10 -> simulated lots={} shares={}", pc(&o, "s").lots, pc(&o, "s").shares);
    assert_eq!(pc(&o, "s").lots, dec!(0.10));
}

/// Hash config berbeda -> identitas run harus berbeda (ADR-032, ARCH 11.2).
#[test]
fn f6_digest_must_cover_config_hash_and_levels() {
    let bars = || vec![("AAA", vec![bar("AAA", 1, dec!(10050), dec!(10100), dec!(9990), dec!(10050))])];
    let base = [rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(11000), dec!(10))];
    let a = sim(&base, bars(), &rules(), O);
    let mut r2 = rules(); r2.rules_sha256 = "f".repeat(64); r2.min_net_rr = dec!(9);
    let b = sim(&base, bars(), &r2, O);
    println!("rules sha beda: run_id {} vs {}", a.report.manifest.run_id, b.report.manifest.run_id);
    let c = sim(&[rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(15000), dec!(10))], bars(), &rules(), O);
    println!("TP beda: run_id {}", c.report.manifest.run_id);
    let mut later = bars(); later[0].1[0].high = Some(dec!(10900));
    let e = sim(&base, later, &rules(), O);
    println!("high bar beda (mfe {:?} vs {:?}): run_id {}", pc(&a, "s").mfe_r, pc(&e, "s").mfe_r, e.report.manifest.run_id);
    assert_ne!(a.report.manifest.run_id, b.report.manifest.run_id);
}

/// Bar harian saja, tanpa recorder: tidak boleh mengaku punya rekaman pra-sinyal.
#[test]
fn f7_no_recorder_claim_from_label_only() {
    let o = sim(&[rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(11000), dec!(10))], vec![("AAA", vec![])], &rules(), DataOriginClass::ForwardRecorded);
    let p = &pc(&o, "s").pre_signal_snapshot;
    println!("recorder={} bid={:?} state={} limitation={:?}", p.recorder_pre_signal_available, p.bid, p.instrument_state, p.evidence_limitation);
    assert!(!p.recorder_pre_signal_available);
}

/// Rugi floating nyata 3,5% harus memicu soft stop 3% walau ada order lain yang belum terisi.
#[test]
fn g1_phantom_gain_must_not_hide_soft_stop() {
    let hi = |t, n| bar(t, n, dec!(1200), dec!(1210), dec!(1190), dec!(1200));
    let loser = || vec![bar("LLL", 1, dec!(1000), dec!(1000), dec!(990), dec!(1000)), bar("LLL", 2, dec!(900), dec!(900), dec!(860), dec!(860)), bar("LLL", 3, dec!(870), dec!(880), dec!(860), dec!(870))];
    let l = rec("l", "LLL", 0, Direction::Long, dec!(1000), dec!(500), dec!(1500), dec!(250));
    let p = rec("p", "PPP", 1, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(40));
    let c = rec("z", "CCC", 2, Direction::Long, dec!(1000), dec!(900), dec!(1300), dec!(1));
    let pend = vec![hi("PPP", 1), hi("PPP", 2), bar("PPP", 3, dec!(1050), dec!(1060), dec!(990), dec!(1000))];
    let a = sim(&[l.clone(), c.clone()], vec![("LLL", loser()), ("CCC", vec![hi("CCC", 2)])], &rules(), O);
    let b = sim(&[l, p, c], vec![("LLL", loser()), ("PPP", pend), ("CCC", vec![hi("CCC", 2)])], &rules(), O);
    for (n, o) in [("tanpa order pending", &a), ("dengan order pending", &b)] {
        let t = pc(o, "z").tier2_audit.as_ref().unwrap();
        println!("{n}: daily_loss_pct={} skip={:?}", t.portfolio_snapshot.daily_loss_pct, t.skip_reason);
    }
    assert_eq!(pc(&b, "z").tier2_audit.as_ref().unwrap().skip_reason, Some(Tier2SkipReason::SoftDailyLoss));
}

/// Tidak ada bar sama sekali / data habis setelah 1 bar bukan "expired" / "timeout".
#[test]
fn g2_missing_or_truncated_data_must_not_look_like_a_result() {
    let r = [rec("s", "AAA", 0, Direction::Long, dec!(10000), dec!(9500), dec!(11000), dec!(10))];
    let none = sim(&r, vec![], &rules(), O);
    let cut = sim(&r, vec![("AAA", vec![bar("AAA", 1, dec!(10050), dec!(10100), dec!(9990), dec!(10050))])], &rules(), O);
    for (n, o) in [("tanpa bar", &none), ("1 dari 10 bar", &cut)] {
        let x = pc(o, "s");
        println!("{n}: outcome={} lifecycle={} held={} R={:?} note={}", x.outcome.as_str(), x.lifecycle_final.as_str(), x.bars_held, x.r_multiple_net, x.audit_note);
    }
    assert!(pc(&none, "s").outcome != SaksiOutcome::UnfilledExpired && pc(&cut, "s").outcome != SaksiOutcome::TimeoutClose);
}
```
