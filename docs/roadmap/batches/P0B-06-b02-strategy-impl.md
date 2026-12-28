# Batch P0B-06 — Strategi EWMAC 16/64 di registry, sampai demo sintetis

| Field | Nilai |
|---|---|
| ID | P0B-06 |
| Status | Draft |
| Task | B-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, config/, crates/domain/src/, crates/research/, crates/risk-event/src/tier1.rs, crates/risk-event/src/signal_card.rs, crates/risk-event/src/lib.rs, crates/storage/, apps/worker/src/main.rs, apps/worker/src/runner.rs, apps/worker/examples/, apps/worker/tests/, tests/ewmac_reference/, docs/reports/P0B-06.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0b-06-b02-strategy-impl |
| Laporan | docs/reports/P0B-06.md |

> **Spesifikasi lengkap, implementasi belum diizinkan.** Owner (28 Des 2026) mengizinkan spesifikasi ini ditulis; izin mulai coding diberikan terpisah. Status tetap `Draft` sampai owner memutuskan D-1, D-2, dan D-3 (Bab 3.2) **dan** memberi izin mulai. Jangan dikerjakan sebelum itu.

Prioritas: P0, jalur demo (K-53) · Kesulitan: Tinggi

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Tidak me-merge: batch Critical diaudit sesi lain.
- **Tujuan:** Untuk setiap hari keputusan, engine menghasilkan `SIGNAL_CANDIDATE` atau `ABSTAIN` EWMAC dari data H1 sintetis, keputusan risiko untuk dua akun uji, dan event exit. Hasilnya sama persis bila diulang.
- **Deliverable:** satu PR berisi isi Bab 4, test, contoh demo yang bisa dijalankan, dan laporan.
- **Bukan tujuan:** membuktikan edge, profit, atau hasil di data asli.
- **Dependensi (harus `Selesai`):** B-01, B-06, T0-13, P0A-12, P0A-16, P0A-21, P0A-24.
- **Prasyarat temuan (owner, K-49):** `P0A-21-A5`, `-A7`, dan `-A9` `RESOLVED` lewat implementasi dan audit P0A-24 (#131, [audit](../../reports/P0A-24-audit.md)). Batch ini tidak mengubah status itu. Bila salah satunya dibuka lagi, batch ini berhenti.
- **Prasyarat owner (wajib sebelum mulai):** izin mulai implementasi, dan keputusan D-1 sampai D-3.
- **Temuan yang ditutup:** `AUD-P0-RESEARCH-12`, `AUD-P0-RESEARCH-20`, `AUD-P0-RESEARCH-26`, `P0B-04-A16` (bagian pencatatan quote).

**Kriteria terima:**

1. **Hitungan.** EMA, volatilitas, forecast, ATR, batas entry, SL, dan timeout sama dengan hitungan pembanding di luar kode produksi, pada setiap hari keputusan. Contoh Bab 7 spesifikasi cocok persis.
2. **Data yang dipakai.** Bar harian strategi dibentuk menurut Bab 4.1. Bar yang tidak `FRESH` di bid dan ask, atau punya jam satu sisi, tidak masuk hitungan.
3. **Point-in-time.** Mengubah, menambah, atau menghapus data yang baru diketahui sesudah waktu keputusan tidak mengubah keputusan itu.
4. **Transisi.** Setiap baris tabel Bab 4.4 punya test, termasuk hari tidak layak di tengah pergantian arah.
5. **ABSTAIN.** Setiap alasan di Bab 4.5 menghasilkan jenis ABSTAIN yang benar, tanpa entry, SL, atau arah yang dikarang.
6. **Sinyal.** Satu pergantian menghasilkan tepat satu sinyal dengan `reversal_id` yang tetap. Sinyal tidak membawa asumsi biaya.
7. **Event exit.** Pergantian arah menerbitkan tepat satu event exit untuk sinyal sebelumnya, pada waktu sinyal. Menjalankan ulang tidak menambah event.
8. **Biaya dan risiko per akun.** Aturan Bab 4.7. Akun A yang ditolak tidak mengubah sinyal atau keputusan akun B.
9. **Kasus kontrak K-51** nomor 14 sampai 18 (spesifikasi Bab 10) lulus. Kasus lain dikerjakan P0B-09, P0C-01, dan P0C-02.
10. **Ulang dan lanjut.** Dua DB kosong dengan input dan konfigurasi sama memberi digest sama. Menjalankan ulang job: 0 baris keputusan baru. Dijalankan bertahap atau sekaligus: hasil sama, bila semua data sudah ada sejak awal.
11. **Crash.** Proses dimatikan di titik mana pun lalu diulang memberi hasil yang sama dengan proses yang tidak terputus.
12. **Trial.** Setiap jalan tercatat **sebelum** keputusan pertama dihitung. Konfigurasi sama = satu trial, dua jalan. Swap penuh dan swap nol = dua trial.
13. **Jalur lama utuh.** Job IDX, SAKSI, dan digest yang ada tidak berubah. DB skema 15 berisi data naik ke 16 tanpa kehilangan.
14. **Demo.** Satu perintah menghasilkan DB sintetis, menjalankan job asli, dan menampilkan sedikitnya satu sinyal long, satu short, kedua jenis ABSTAIN, satu event exit, satu `ALLOW` atau `REDUCE`, dan satu `REJECT` karena biaya.

**Di luar scope:** fill, latency, order aktif, dan pembatalan (P0C-01); penilaian akun yang tertunda, posisi terbuka, dan risiko gabungan (P0C-02, termasuk `P0B-04-A14` dan `-A17`); sumber `LOCKOUT`, `WARM_UP`, dan ambang shock (P0B-09, P0A-06); umur sinyal, dedup, dan cooldown (P0B-07); Discovery (P0B-08); Market Profile forex (P0A-07); model swap histori (P0B-05); protokol statistik trial (P0D-01); UI; order dalam bentuk apa pun.

## 2. Wajib dibaca

- Spesifikasi strategi, seluruhnya: [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md). Bila batch ini berbeda dengan spesifikasi, **spesifikasi yang berlaku**; berhenti dan laporkan.
- K-46 sampai K-53 di [`ROADMAP.md`](../ROADMAP.md); [`P0B-04-audit.md`](../../reports/P0B-04-audit.md) Bab 10 dan 11.
- PRD `FR-RESEARCH-04`, `-06`, `-07`, `-09`, `-21`, `-22`, `-23`, `FR-RISK-02`, `-06`, `-15`, `-19`, `FR-UX-01`, `FR-EVENT-03`, `-08`, `SAKSI-C08`, `-C13`, `-C14`.
- ARCHITECTURE Bab 9 dan 10.1, ADR-031, ADR-032, ADR-034.
- [`P0A-24-daily-bar-versions.md`](P0A-24-daily-bar-versions.md) Bab 4.3; [`P0A-18-audit.md`](../../reports/P0A-18-audit.md) Bab 5 (tabel append-only).
- Kode: `crates/research/src/{strategy,forecast}.rs`; `crates/risk-event/src/{tier1,signal_card}.rs`; `crates/domain/src/{decision,exit_event,forecast,calendar}.rs`; `crates/storage/src/{derived_bars,intraday,exit_events}.rs`; `run_research_baseline` di `apps/worker/src/runner.rs`.

## 3. Keputusan

### 3.1 Yang berlaku

1. **Aturan strategi:** K-48 sampai K-51, dengan verdict R4 menurut K-52. Batch ini mengikutinya, tidak menafsirkan ulang, dan tidak menambah parameter atau filter.
2. **Data (K-49, K-53):** hanya sintetis. Histori harga tidak dibuka, juga tidak untuk memeriksa hasil. `p0a-22/db` dan `p0a-16/*` tidak disentuh (K-45).
3. **Biaya (P-10):** satuan swap yang belum terbukti = biaya tidak diketahui = `REJECT`.
4. **Per akun (P-06):** keputusan satu akun tidak memengaruhi `ResearchSignal` atau akun lain.
5. **Perubahan kontrak terkunci** (owner, 28 Des 2026): kembali ke owner. Temuan yang tidak menahan menurut K-52 dicatat ke batch pemiliknya dan tidak membuka putaran audit baru.

### 3.2 Yang dibutuhkan dari owner

D-1 dan D-2 adalah celah kontrak yang ditemukan saat batch ini ditulis. Keduanya memengaruhi exit, jadi menurut K-52 bukan wewenang auditor atau pelaksana.

| # | Masalah dan bukti | Usulan auditor | Alternatif |
|---|---|---|---|
| **D-1** Timeout melewati kalender | P-07 menghitung 250 hari bursa ke depan dengan kalender yang dibekukan. Itu sekitar 350 hari, sedangkan daftar libur di kalender repo lengkap hanya sampai 25 Mar 2027 dan loader membatasinya 366 hari. `VenueHolidayConfig::covers_date` melarang tanggal di luar jendela dianggap hari biasa | Hitung dengan jadwal mingguan dan semua libur yang sudah tercatat; hari di luar jendela dihitung sebagai hari bursa bila jadwal mingguannya buka. Simpan `timeout_basis = extrapolated`. Dampak: timeout bisa **lebih awal** sebanyak hari libur yang belum tercatat. Arah, entry, dan SL tidak berubah | `ABSTAIN` bila hari ke-250 di luar jendela. Dengan kalender sekarang, strategi tidak akan pernah memberi sinyal |
| **D-2** Masa berlaku event exit | Kontrak event exit mewajibkan `valid_until` sesudah `issued_at`; event yang lewat ditolak `expired`. Spesifikasi EWMAC tidak menyebut nilainya. Masa berlaku yang terlalu pendek membuat posisi lama tidak ditutup | Berlaku sampai waktu timeout sinyal lama, dan paling sedikit 24 jam sesudah terbit. Jadi event exit tidak hangus selama posisinya masih mungkin terbuka | 24 jam tetap, seperti masa berlaku order |
| **D-3** Skema dan tipe data | Kandidat riset sekarang mewajibkan TP dan tanggal kedaluwarsa tanpa jam, dan dibaca SAKSI. Keputusan per akun dan trial belum punya tabel | Tipe dan jalur baru **di samping** yang lama, tanpa mengubah kontrak IDX atau SAKSI, ditambah migrasi `0016` (Bab 4.8). P0C-01 memakai tipe baru itu | Mengubah kandidat lama: menyentuh kontrak SAKSI dan digest yang sudah ada |

## 4. Pekerjaan

### 4.1 Input: bar harian strategi

- Sumber: bar harian turunan `derived_daily_h1_v2` untuk satu `calendar_sha256`, dibaca `as_of` waktu keputusan. Strategi tidak membentuk bar harian dengan aturan lain.
- Mid dihitung per jam dari H1 (L-05), bukan dari rata-rata high dan low harian bid dan ask.
- **H1 yang dipakai adalah input yang tertaut di versi harian itu** (`input_observation_ids`), bukan hasil `load_intraday_bars_as_of`. Fungsi itu selalu menampilkan versi pertama H1, termasuk yang datang terlambat, jadi memakainya di sini membocorkan data masa depan.
- Bar layak (P-03) = versi bid dan ask sama-sama `FRESH`, dan himpunan jamnya sama. `has_data_quality_block()` dipakai sebagai penolaknya. Bar tidak layak dilewati, bukan diisi.
- "Close pertama" (L-06) = bar layak paling awal di seri itu.

### 4.2 Input: quote, tick, dan kalender

- **Quote sinyal (P-04):** bar H1 selesai berlabel `FRESH` atau `GAP`, close bid dan ask dari jam yang sama, waktu quote = akhir bar, umur ≤ 1 jam inklusif. Quote tidak valid dilewati ke quote sebelumnya selama masih ≤ 1 jam. Dibaca lewat `load_intraday_bars_as_of`.
- **Selalu disimpan (`P0B-04-A16`):** bid, ask, waktu, umur, dan `quote_fallback` (benar setiap kali bar atau quote yang lebih baru dilewati). Label `STALE` tidak dipakai untuk ini.
- **Fungsi pemilih quote sama** untuk quote sinyal, quote akun, dan kurs. Waktu rujukannya parameter.
- **Tick (P-08)** dan ukuran kontrak dari konfigurasi instrumen berversi yang disebut di konfigurasi run. Untuk demo: file sintetis baru, berlabel jelas. Tidak ada nilai bawaan.
- **Hari bursa** = hari Senin sampai Jumat yang dibuka jadwal mingguan kalender dan bukan libur `full_day`. `early_close` tetap hari bursa. Satu fungsi dipakai untuk waktu keputusan, "hari bursa sebelumnya", dan timeout.
- **`WARM_UP`:** diterima sebagai input. Belum ada sumbernya, jadi job menulis `warm_up_status = not_configured` dan tidak mengklaim sudah diperiksa.
- Pair tanpa kalender valid: job gagal dengan pesan jelas (K-47).

### 4.3 Indikator

- Rumus: L-05 sampai L-07, L-18, P-01, P-02. Semua `Decimal` (ADR-031), tanpa `f64`: dengan `float`, contoh SL Bab 7 menjadi 1,13999. Akar kuadrat memakai fitur `maths` dari `rust_decimal` yang sudah dipakai; tulis di laporan.
- Forecast dikirim ke `combine_forecasts_and_gates` sebagai satu sumber keluarga `trend_following` (menutup separuh `AUD-P0-RESEARCH-26`), dengan konfigurasi baru berambang `0,000001`. Konfigurasi lama (ambang 5) tidak diubah.
- Regime: pengali 1, dicatat saja (L-30).

### 4.4 State dan transisi

State per strategi, versi, instrumen, dan `calendar_sha256`: **arah** (`belum ada`, `long`, `short`) dan **sinyal terakhir** (atau kosong). Dievaluasi sekali per hari bursa, pada 00:00 UTC (L-09), diperiksa dari atas:

| # | Kondisi pada waktu keputusan | Keputusan | Arah sesudahnya | Event exit |
|---|---|---|---|---|
| T1 | Data tidak layak: bar hari bursa sebelumnya tidak ada atau tidak layak, `WARM_UP`, tidak ada quote valid, tick tidak valid, volatilitas nol, atau harga entry/SL tidak positif | `ABSTAIN_INSUFFICIENT_DATA` | Tetap | Tidak |
| T2 | Bar layak kurang dari 300 | `ABSTAIN_INSUFFICIENT_DATA` | Tetap `belum ada` | Tidak |
| T3 | Arah `belum ada`, \|forecast\| ≥ ambang | `ABSTAIN_NO_SETUP`, alasan `initial_direction` | Menurut tanda forecast | Tidak |
| T4 | \|forecast\| < ambang | `ABSTAIN_NO_SETUP` | Tetap | Tidak |
| T5 | Arah sama | `ABSTAIN_NO_SETUP` | Tetap | Tidak |
| T6 | Arah berganti | `SIGNAL_CANDIDATE` | Arah baru; sinyal terakhir = sinyal ini | Untuk sinyal terakhir sebelumnya, bila ada |

- Pergantian yang terjadi saat T1 diproses pada keputusan layak berikutnya (P-04), sekali saja.
- **Keputusan yang sudah tersimpan tidak dihitung ulang.** State dilanjutkan dari keputusan terakhir yang tersimpan, dan job memproses semua hari bursa sesudahnya tanpa melewati satu pun. Alasannya: H1 yang baru diunduh sesudah keputusan bisa masuk versi harian pertama (P0A-21 Bab 4.5), jadi hitung ulang bisa memberi sejarah yang berbeda dari yang pernah terbit.
- Satu DB memuat satu generasi kalender untuk pasangan strategi dan instrumen. Kalender lain ditolak dengan error, karena `reversal_id` (P-06) tidak memuat kalender (K-46: generasi baru, dataset baru).

### 4.5 Output riset

- **Setiap keputusan** menyimpan: `signal_id`, waktu sinyal, strategi dan versi, versi engine, instrumen, versi dan SHA kalender, versi dan SHA konfigurasi, jumlah bar layak, EMA, volatilitas, forecast, ATR, arah sebelum dan sesudah, quote (Bab 4.2), sesi, status event, bukti pendukung dan penentang, asal instrumen `user_selected`, dan status promosi `research`. Nilai yang belum bisa dihitung ditulis kosong beserta alasannya.
- **`SIGNAL_CANDIDATE`** menambah: arah, `reversal_id`, `exit_kind = signal_reversal`, mid sinyal, batas entry (L-16, P-08), batas lain zona (P-09), SL (L-14), expiry = waktu sinyal + 24 jam, waktu timeout (P-07, D-1), kondisi invalidasi, dan satu leg berporsi risiko 1. Tidak ada TP, lot, atau biaya.
- **`ABSTAIN`** menulis alasan rinci (mis. `bars_below_300`, `previous_bar_not_fresh`, `quote_unavailable`, `warm_up`, `tick_invalid`, `volatility_zero`, `initial_direction`, `direction_unchanged`, `below_threshold`) dan tidak memuat field kandidat (`FR-RESEARCH-09`).
- `signal_id` dan `reversal_id` dibentuk dari isi, bukan dari jam komputer.
- Tidak ada label probabilitas (`FR-RESEARCH-06`).

### 4.6 Event exit

- Diterbitkan lewat `record_exit_event` (menutup sisa `AUD-P0-RESEARCH-26`), `issued_at` = waktu sinyal, masa berlaku menurut D-2, `received_at` = waktu sinyal (waktu logis; jam komputer dicatat di catatan jalan).
- **Aturan nomor urut (`AUD-P0-RESEARCH-12`):** nomor berikutnya = nomor terakhir yang **diterapkan** + 1. Event yang hangus tidak menghabiskan nomor.
- Dua enum `ExitKind` disatukan (`AUD-P0-RESEARCH-20`) memakai teks ARCHITECTURE Bab 9.2 (`tp_sl`, `signal_reversal`). Teks lama `fixed_target` tetap bisa dibaca.

### 4.7 Biaya, risiko, dan kartu per akun

- Dinilai untuk dua akun uji sintetis. Di batch ini **waktu penilaian akun = waktu sinyal** (kohor Primary Signal Quality, L-20). Fungsi biaya menerima waktu penilaian akun sebagai parameter dan diuji dengan waktu yang berbeda (kasus 17 dan 18).
- **Urutan:** status event → biaya (Bab 4.4 spesifikasi) → sizing dan batas Tier 1 yang sudah ada, dengan harga terburuk = batas entry dan SL dari sinyal. Batas net RR tidak dipakai untuk `signal_reversal`; semua batas lain tetap.
- **Biaya:** rumus Bab 4.4 dan 5.2 spesifikasi. Diterima bila `biaya ≤ 0,2 × ATR` (tepat di batas = diterima), ATR sebelum pembulatan. Mid untuk slippage = mid sinyal. Swap negatif = dibayar; swap yang diterima dihitung nol.
- **Kurs komisi:** biaya dalam mata uang A dinyatakan dalam mata uang kuotasi B memakai harga beli A: `ask` bila pair-nya A/B, `1 ÷ bid` bila B/A (`SAKSI-C08`).
- **Swap penuh atau nol** (L-27) dipilih di konfigurasi run dan ikut di-hash sebagai trial. Swap penuh membutuhkan tarif dalam satuan harga per malam beserta bukti satuannya. Tarif `account_currency_per_lot_per_night` di model biaya sekarang adalah asumsi, jadi hasilnya `REJECT`.
- Fungsi Tier 1 yang ada tetap menolak `signal_reversal` tanpa pemeriksaan biaya. Jalur baru memakai ulang perhitungan sizing-nya, bukan menyalin.
- **Profil gap** untuk test dan demo memakai file sintetis yang masa berlakunya mencakup tanggal keputusan. Profil hasil kalibrasi histori tidak dipakai.
- **Event:** kalender ekonomi belum ada datanya, jadi `WARNING` dengan `deferred_no_provider` (`FR-EVENT-08`). `LOCKOUT` diterima sebagai input dan diuji: sinyal tetap tersimpan, tidak ada akun yang lolos.
- Hasilnya `HypotheticalTradeProposal` dan Signal Card dari `build_trade_proposals`, satu per akun. Risiko gabungan ditulis belum dinilai, bukan nol. Kesempatan akun per `reversal_id` (P-06) hanya sekali per trial. Trial baru memakai sinyal yang sudah tersimpan dan hanya menambah keputusan akun, dengan data `as_of` waktu sinyal itu.

### 4.8 Penyimpanan dan trial (menunggu D-3)

- Keputusan EWMAC masuk `evaluated_research_records` dan `research_decision_records`, karena event exit merujuk ke sana. Tabelnya tidak diubah. Kolom berakhiran `_idr` dan `net_rr` diisi `not_applicable`, `risk_decision` diisi `PER_ACCOUNT`, dan kedua penanda kelayakan SAKSI diisi 0 karena kelayakan dinilai per akun; tidak ada angka nol pengganti untuk uang atau rasio. Pembaca lama yang mengharapkan angka dicek dan diuji.
- Migrasi `0016`, semuanya append-only menurut aturan P0A-18:

| Tabel | Satu baris untuk | Kunci unik |
|---|---|---|
| `research_trials` | Satu konfigurasi | hash konfigurasi |
| `research_trial_runs` | Satu jalan, ditulis sebelum menghitung | `run_id` |
| `research_trial_run_results` | Jalan yang selesai, beserta digest-nya | `run_id` |
| `strategy_account_decisions` | Keputusan satu akun atas satu sinyal | `signal_id`, akun, trial |

- **Isi hash trial** (`FR-RESEARCH-23`): strategi dan versi, parameter, konfigurasi forecast, model biaya, mode swap, dan versi konfigurasi instrumen. Rentang tanggal, path DB, kalender, dan akun dicatat di baris jalan, bukan di hash.
- Jalan tanpa hasil berarti terputus atau gagal, dan tetap terlihat.
- Catatan ini hanya pencatat. Protokol dan hitungan statistiknya milik P0D-01.

### 4.9 Job, CLI, dan demo

- `JobType` baru lewat mesin job yang ada, dengan izin tim `RunResearch`. Job `run_research_baseline` tidak diubah. CLI: perintah baru dengan DB, konfigurasi run, instrumen, dan batas waktu akhir.
- Bar harian turunan wajib sudah ada; bila tidak ada, job gagal dan menyebut perintah yang harus dijalankan.
- Laporan job memuat hitungan per keputusan, per alasan ABSTAIN, dan per keputusan akun; versi serta SHA semua konfigurasi; asal data; dan `decisions_digest` tanpa jam komputer.
- **Demo:** `apps/worker/examples/` berisi pembuat H1 sintetis (`DataOriginClass::SyntheticFixture`) dan pemanggil biner asli: `derive-daily-bars`, lalu job strategi untuk swap nol dan swap penuh. Harganya rumus tetap yang ditulis di file, dibuat supaya arah berganti; tidak meniru histori nyata. Semua tanggalnya di masa lalu, karena `derive-daily-bars` menolak waktu di masa depan.
- Keluaran demo diawali tulisan bahwa datanya sintetis dan hasilnya bukan bukti edge. Tidak menampilkan PnL atau winrate.

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu:** (a) hitungan `Decimal` 1.000 bar sama antara dua jalan dan antara Linux dan Windows; (b) event exit bisa disimpan untuk keputusan EWMAC tanpa mengubah tabel lama. Bila salah satu gagal, berhenti dan laporkan.

**Pembanding:** `tests/ewmac_reference/`, Python tanpa memakai kode Rust, menghasilkan nilai indikator, arah, dan keputusan untuk fixture yang sama.

**Test wajib:** job asli dari H1 sampai kartu dengan angka dicocokkan ke pembanding; kebocoran data (H1 telat, koreksi, dan bar hari berikutnya); T1 sampai T6; arah berganti saat tidak layak lalu berganti lagi; quote umur tepat 1 jam dan lebih 1 detik; Senin sesudah akhir pekan dan sesudah libur; pair JPY (tick dan konversi komisi); biaya tepat di batas; bertahap lawan sekaligus; proses dimatikan di titik acak; migrasi 15 → 16 berisi data, termasuk gagal di tengah.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | High/low mid dihitung dari bar harian bid dan ask | kriteria 1 |
| M2 | H1 dibaca lewat `load_intraday_bars_as_of` | kriteria 3, H1 telat |
| M3 | Bar `GAP` atau `INVALID` ikut dihitung | kriteria 2 |
| M4 | Jam satu sisi diterima | kriteria 2 |
| M5 | Pemanasan 299 atau 301 bar | T2, T3 |
| M6 | Arah pertama menghasilkan sinyal | T3 |
| M7 | Ambang dipakai pada selisih EMA mentah | kriteria 1, pair JPY |
| M8 | Di bawah ambang, arah menjadi `belum ada` | T4 |
| M9 | T1 mengubah arah, atau menerbitkan event exit | T1 |
| M10 | Batas entry atau SL dihitung dari close bar, bukan mid sinyal | kriteria 1 |
| M11 | Pembulatan short ke bawah | kriteria 1 |
| M12 | Umur quote dihitung dari waktu terima, atau batas 1 jam eksklusif | kasus 15 |
| M13 | `quote_fallback` tidak dicatat | kasus 16, 18 |
| M14 | Satuan swap tidak terbukti dianggap nol | kriteria 8 |
| M15 | Swap yang diterima mengurangi biaya | kriteria 8 |
| M16 | Spread dihitung dua kali, atau slippage satu sisi | contoh Bab 7 |
| M17 | Kurs komisi memakai sisi yang salah | pair JPY |
| M18 | Penolakan akun A menghapus sinyal atau menolak akun B | kasus 17 |
| M19 | Event exit merujuk sinyal baru, bukan yang lama | kriteria 7 |
| M20 | Jalan ulang menerbitkan event atau keputusan lagi | kriteria 7, 10 |
| M21 | Trial dicatat sesudah hitungan selesai | kriteria 12, proses dimatikan |
| M22 | Mode swap tidak ikut hash trial | kriteria 12 |
| M23 | Kalender lain diterima di DB yang sama | Bab 4.4 |
| M24 | `LOCKOUT` diabaikan | Bab 4.7 |
| M25 | Timeout memakai hari kalender, atau hari sinyal dihitung hari ke-1 | kriteria 1 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima dan requirement Bab 2 dipetakan ke test | NOT RUN |
| B — Design | Batas crate (strategi murni, tanpa I/O), kontrak IDX dan SAKSI tidak berubah, tabel append-only | NOT RUN |
| C — PoC | Dua PoC Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, semua mutasi tertangkap saat test berjalan | NOT RUN |
| E — System | Regresi seluruh suite; CI 4/4 termasuk Windows | NOT RUN |
| F — Evidence | Bukti berlabel sintetis; tanpa klaim edge; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

**Yang tidak dibuktikan batch ini:** edge atau expectancy, perilaku di data asli, satuan swap, kebenaran kalender, fill, dan risiko portofolio.

## 7. Selesai bila

- Semua gate `PASS`, dan audit independen Critical menyatakan `PASS` dengan membandingkan hasil ke hitungan auditor sendiri.
- Demo dijalankan auditor dari `main` sesudah merge, dan keluarannya diserahkan ke owner.
- Baris B-02, B-06, B-09, B-10, dan `FR-RESEARCH-23` di STATUS dan ROADMAP diperbarui sesuai bukti. Label **Modul saja** dicabut hanya untuk bagian yang sudah dipanggil job.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-06.md`.
