# Batch P0B-06 — Strategi EWMAC 16/64 di registry, sampai demo sintetis

| Field | Nilai |
|---|---|
| ID | P0B-06 |
| Status | Berjalan |
| Task | B-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, config/, crates/domain/src/, crates/research/, crates/risk-event/src/tier1.rs, crates/risk-event/src/signal_card.rs, crates/risk-event/src/lib.rs, crates/risk-event/src/portfolio.rs, crates/risk-event/src/portfolio/, crates/storage/, apps/worker/src/main.rs, apps/worker/src/runner.rs, apps/worker/src/ewmac_job.rs, apps/worker/examples/, apps/worker/tests/, tests/ewmac_reference/, docs/reports/P0B-06.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-06-b02-strategy-impl |
| Laporan | docs/reports/P0B-06.md |

> **Implementasi diizinkan owner (28 Des 2026)** dengan batas K-56: opsi A, tanpa migrasi, dan hanya untuk data sintetis. Izin ini tidak mencakup opsi B, migrasi database, histori harga, atau order.

Prioritas: P0, jalur demo (K-53) · Kesulitan: Tinggi

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Tidak me-merge: batch Critical diaudit sesi lain.
- **Tujuan:** Untuk setiap hari keputusan, engine menghasilkan `SIGNAL_CANDIDATE` atau `ABSTAIN` EWMAC dari data H1 sintetis, keputusan risiko untuk dua akun uji, dan event exit. Hasilnya sama persis bila diulang.
- **Deliverable:** satu PR berisi isi Bab 4, test, contoh demo yang bisa dijalankan, dan laporan.
- **Bukan tujuan:** membuktikan edge, profit, atau hasil di data asli.
- **Dependensi (harus `Selesai`):** B-01, B-06, T0-13, P0A-12, P0A-16, P0A-21, P0A-24.
- **Prasyarat temuan (owner, K-49):** `P0A-21-A5`, `-A7`, dan `-A9` `RESOLVED` lewat implementasi dan audit P0A-24 (#131, [audit](../../reports/P0A-24-audit.md)). Batch ini tidak mengubah status itu. Bila salah satunya dibuka lagi, batch ini berhenti.
- **Prasyarat owner:** izin mulai sudah diberikan (28 Des 2026, Bab 3.4).
- **Temuan yang ditutup:** `AUD-P0-RESEARCH-12`, `AUD-P0-RESEARCH-20`, `AUD-P0-RESEARCH-26` (hanya penggabungan forecast; pemakaian `record_exit_event` menunggu opsi B), `AUD-P0-RISK-17`, `P0B-04-A16` (bagian pencatatan quote).

**Kriteria terima:**

1. **Hitungan.** EMA, volatilitas, forecast, ATR, batas entry, SL, dan timeout sama dengan hitungan pembanding di luar kode produksi, pada setiap hari keputusan. Contoh Bab 7 spesifikasi cocok persis.
2. **Data yang dipakai.** Bar harian strategi dibentuk menurut Bab 4.1. Bar yang tidak `FRESH` di bid dan ask, atau punya jam satu sisi, tidak masuk hitungan.
3. **Point-in-time.** Data yang baru diketahui sesudah waktu keputusan tidak mengubah keputusan itu: bar yang belum tutup, koreksi dengan `received_at` sesudahnya, dan H1 telat pada bar harian (P0A-24 Bab 4.3). Versi pertama H1 untuk quote dianggap diketahui sejak bar tutup (K-27); lihat Bab 4.2.
4. **Transisi.** Setiap baris tabel Bab 4.4 (T1 sampai T7) punya test, termasuk hari tidak layak di tengah pergantian arah.
5. **ABSTAIN.** Setiap alasan di Bab 4.5, termasuk kalender yang tidak mencakup timeout (D-1), menghasilkan jenis ABSTAIN yang benar, tanpa entry, SL, atau arah yang dikarang.
6. **Sinyal.** Satu pergantian menghasilkan tepat satu sinyal dengan `reversal_id` yang tetap. Sinyal tidak membawa asumsi biaya.
7. **Event exit.** Sinyal baru menerbitkan tepat satu event exit untuk sinyal sebelumnya pada waktu sinyal, dengan `valid_until` menurut D-2. Bila tidak bisa dibuat, catatan kegagalannya lengkap (Bab 4.6) dan tidak ada event yang tersimpan. Menjalankan ulang tidak menambah event.
8. **Biaya dan risiko per akun.** Aturan Bab 4.7. Akun A yang ditolak tidak mengubah sinyal atau keputusan akun B. Keputusan akun atas sinyal pengganti menyebut sinyal lama yang harus selesai dulu.
9. **Kasus kontrak K-51** nomor 14 sampai 18 (spesifikasi Bab 10) lulus. Kasus lain dikerjakan P0B-09, P0C-01, dan P0C-02.
10. **Ulang dan lanjut.** Dua DB kosong dengan input dan konfigurasi sama memberi digest sama. Menjalankan ulang job: 0 baris keputusan baru. Dijalankan bertahap atau sekaligus: hasil sama, bila semua data sudah ada sejak awal.
11. **Crash.** Proses dimatikan di titik mana pun lalu diulang memberi hasil yang sama dengan proses yang tidak terputus.
12. **Trial.** Setiap jalan tercatat **sebelum** keputusan pertama dihitung. Konfigurasi sama = satu trial, dua jalan. Swap penuh dan swap nol = dua trial. Laporan menyebut catatan ini bisa diubah dan bukan bukti statistik (K-56).
13. **Jalur lama utuh.** Keluaran job IDX, SAKSI, dan digest yang ada tidak berubah, juga bila DB-nya memuat laporan EWMAC. Job EWMAC tidak menambah baris di tabel yang disebut Bab 4.8, dan versi skema tidak berubah.
14. **Demo.** Satu perintah menghasilkan DB sintetis, menjalankan job asli, dan menampilkan sedikitnya satu sinyal long, satu short, kedua jenis ABSTAIN, satu event exit, satu `ALLOW` atau `REDUCE`, dan satu `REJECT` karena biaya. Asal sintetis tertulis di setiap keputusan, kartu, dan laporan.
15. **Batas sintetis (K-56).** Kelima butir penegakan Bab 4.8 punya test yang gagal bila butirnya dihapus, termasuk satu H1 asli di antara data sintetis, dan artefak asli yang ada di DB tetapi tidak dibaca.

**Di luar scope:** fill, latency, order aktif, dan pembatalan (P0C-01); penilaian akun yang tertunda, posisi terbuka, dan risiko gabungan (P0C-02, termasuk `P0B-04-A14` dan `-A17`); sumber `LOCKOUT`, `WARM_UP`, dan ambang shock (P0B-09, P0A-06); umur sinyal, dedup, dan cooldown (P0B-07); Discovery (P0B-08); Market Profile forex (P0A-07); model swap histori (P0B-05); perluasan kalender dan batas panjang jendelanya (D-1, belum punya batch); desain dan migrasi opsi B (K-56); protokol statistik trial (P0D-01); UI; order dalam bentuk apa pun.

## 2. Wajib dibaca

- Spesifikasi strategi, seluruhnya: [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md). Bila batch ini berbeda dengan spesifikasi, **spesifikasi yang berlaku**; berhenti dan laporkan.
- K-46 sampai K-56 di [`ROADMAP.md`](../ROADMAP.md); [`P0B-04-audit.md`](../../reports/P0B-04-audit.md) Bab 10 dan 11.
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

### 3.2 K-54 (owner, 28 Des 2026)

| Keputusan | Status |
|---|---|
| **D-1** Kalender beku harus mencakup seluruh rentang sampai timeout hari bursa ke-250. Bila tidak, tidak ada tanggal timeout yang dikarang dan sinyalnya menjadi `ABSTAIN_INSUFFICIENT_DATA`. Perluasan kalender adalah pekerjaan data terpisah | `LOCKED` |
| **D-2** `valid_until` event exit dihitung eksplisit dan disimpan, mengikuti timeout sinyal lama: tidak kurang dari 24 jam sesudah event dibuat dan tidak melewati timeout itu. Bila keduanya tidak bisa dipenuhi, event tidak dibuat dan statusnya kegagalan yang eksplisit. Perubahan atau pembatalan adalah event baru; riwayat tidak dihapus | `LOCKED` dengan batasan |
| **D-3a** Tipe data EWMAC tanpa TP | `LOCKED` |
| **D-3b** Tabel baru, jumlahnya, dan migrasinya | Diputuskan lewat K-56: tidak ada migrasi di batch ini |

### 3.3 K-55 (owner, 28 Des 2026)

| Keputusan | Status |
|---|---|
| **1. Arah berganti, kalender tidak cukup (T6).** `ABSTAIN_INSUFFICIENT_DATA`, tanpa event exit. Arah, status, SL, dan timeout posisi lama tidak berubah; posisi itu hanya berakhir lewat mekanisme exit yang sudah berlaku. Tidak ada order berlawanan dari sinyal yang tidak lolos pemeriksaan kalender | Disetujui |
| **2. Event exit gagal dibuat.** Sinyal baru tetap terbit sebagai hasil riset. Eksekusi tidak boleh membuka posisi berlawanan selama posisi lama belum selesai. Kegagalan dicatat (Bab 4.6), tidak diubah menjadi keberhasilan, dan jejak pergantiannya tidak dihapus | Disetujui dengan pengaman eksekusi |
| **3. Profil gap sintetis.** Hanya bila seluruh H1 dalam job sintetis; tercampur = job gagal. Asal data bisa ditelusuri dari input sampai output, dan hasilnya bukan bukti kualitas data historis. `F-75` juga diperiksa Risk Tier 1 | Disetujui dengan provenance dan pemeriksaan Tier 1 |
| **4. Usulan arsitektur penyimpanan** | Boleh ditulis; diputuskan di K-56 (Bab 3.4) |

Perluasan kalender tetap pekerjaan tersendiri. Demo sintetis tidak membuktikan Research Engine siap berjalan terus-menerus.

### 3.4 K-56 dan izin mulai (owner, 28 Des 2026)

| Keputusan | Status |
|---|---|
| **1. Opsi A** untuk demo sintetis, tanpa migrasi. DB demo terisolasi dan boleh dibuang; seluruh H1 sintetis, diperiksa di input job dan Tier 1; data campuran ditolak | Disetujui bersyarat |
| **2. Opsi B** selesai, diuji, dan diverifikasi sebelum data historis asli. Histori tidak dibuka untuk memilih parameter sebelum B selesai dan pra-registrasi aktif | Wajib; desain dan migrasinya belum disetujui |
| **3. Penanda `not_applicable`** di lima kolom lama | Tidak disetujui; penggantinya di Bab 4.8 |
| **4. Catatan trial A** hanya untuk data sintetis, ditegakkan kode | Disetujui |
| **5. Laporan IDX** hanya menghitung data IDX, menurut identitas dataset atau jenis instrumen, bukan nama job | Disetujui |

**Izin mulai implementasi:** diberikan owner pada 28 Des 2026. Tidak ada keputusan lain yang menahan coding.

Tidak menahan demo sintetis, tetapi wajib ditegaskan owner sebelum strategi berjalan maju di data asli: apakah H1 yang diterima terlambat boleh dipakai sebagai quote (Bab 4.2).

## 4. Pekerjaan

### 4.1 Input: bar harian strategi

- Sumber: bar harian turunan `derived_daily_h1_v2` untuk satu `calendar_sha256`, dibaca `as_of` waktu keputusan. Strategi tidak membentuk bar harian dengan aturan lain.
- Mid dihitung per jam dari H1 (L-05), bukan dari rata-rata high dan low harian bid dan ask.
- **H1 yang dipakai adalah input yang tertaut di versi harian itu** (`input_observation_ids`), bukan hasil `load_intraday_bars_as_of`. Fungsi itu selalu menampilkan versi pertama H1, termasuk yang datang terlambat, jadi memakainya di sini membocorkan data masa depan.
- Bar layak (P-03) = versi bid dan ask sama-sama `FRESH`, dan himpunan jamnya sama. `has_data_quality_block()` dipakai sebagai penolaknya. Bar tidak layak dilewati, bukan diisi.
- "Close pertama" (L-06) = bar layak paling awal di seri itu.

### 4.2 Input: quote, tick, dan kalender

- **Quote sinyal (P-04):** bar H1 selesai berlabel `FRESH` atau `GAP`, close bid dan ask dari jam yang sama, waktu quote = akhir bar, umur ≤ 1 jam inklusif. Quote tidak valid dilewati ke quote sebelumnya selama masih ≤ 1 jam. Dibaca lewat `load_intraday_bars_as_of`.
- **H1 yang diterima belakangan (K-27):** untuk quote, versi pertama yang tersimpan dianggap diketahui sejak bar tutup, sama seperti histori yang diunduh belakangan; koreksi hanya terbaca sesudah diterima. Untuk histori dan data sintetis ini mengikuti K-27. Untuk H1 yang telat saat berjalan maju, ini tafsir auditor dan wajib ditegaskan owner sebelum dipakai di data asli (Bab 3.4). Bar harian lebih ketat karena P0A-24 bisa membedakan H1 telat dari versi harian pertama. Keputusan yang sudah tersimpan tidak berubah oleh H1 yang datang kemudian (Bab 4.4).
- **Selalu disimpan (`P0B-04-A16`):** bid, ask, waktu, `received_at`, umur, dan `quote_fallback` (benar setiap kali bar atau quote yang lebih baru dilewati). Quote yang diterima sesudah waktu keputusan ditandai, supaya terlihat bahwa ia bergantung pada K-27. Label `STALE` tidak dipakai untuk ini.
- **Fungsi pemilih quote sama** untuk quote sinyal, quote akun, dan kurs. Waktu rujukannya parameter.
- **Tick (P-08)** dan ukuran kontrak dari konfigurasi instrumen berversi yang disebut di konfigurasi run. Untuk demo: file sintetis baru, berlabel jelas. Tidak ada nilai bawaan.
- **Hari bursa** = hari Senin sampai Jumat yang dibuka jadwal mingguan kalender dan bukan libur `full_day`. `early_close` tetap hari bursa.
- **Timeout (P-07, D-1)** hanya dihitung bila setiap tanggal dari hari sinyal sampai hari bursa ke-250 berada di dalam jendela kalender (`VenueHolidayConfig::covers_date`). Bila tidak: T6.
- **Jadwal keputusan** di luar jendela itu, misalnya pada masa pemanasan, boleh memakai jadwal mingguan. Libur yang tidak tercatat membuat bar hari itu tidak ada, jadi hasilnya T1, bukan sinyal.
- **Batas saat ini:** loader menerima jendela paling panjang 366 hari, sedangkan 250 hari bursa sekitar 350 hari. Satu kalender penuh hanya menyisakan 8 sampai 12 hari keputusan yang bisa memberi sinyal, tergantung tanggal awal dan libur (dihitung untuk semua tanggal awal 2020 sampai 2027, dengan dan tanpa libur 25 Des dan 1 Jan). Kalender repo sekarang tidak menyisakan satu pun. Cukup untuk demo sintetis, belum untuk berjalan terus.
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
| T1 | Data tidak layak: bar hari bursa sebelumnya tidak ada atau tidak layak, `WARM_UP`, tidak ada quote valid, tick tidak valid, volatilitas nol, atau harga entry/SL tidak positif (pengaman, bukan filter strategi) | `ABSTAIN_INSUFFICIENT_DATA` | Tetap | Tidak |
| T2 | Bar layak kurang dari 300 | `ABSTAIN_INSUFFICIENT_DATA` | Tetap `belum ada` | Tidak |
| T3 | Arah `belum ada`, \|forecast\| ≥ ambang | `ABSTAIN_NO_SETUP`, alasan `initial_direction` | Menurut tanda forecast | Tidak |
| T4 | \|forecast\| < ambang | `ABSTAIN_NO_SETUP` | Tetap | Tidak |
| T5 | Arah sama | `ABSTAIN_NO_SETUP` | Tetap | Tidak |
| T6 (K-55) | Arah berganti, tetapi kalender tidak mencakup timeout (D-1) | `ABSTAIN_INSUFFICIENT_DATA`, alasan `timeout_calendar_not_covered` | Tetap | Tidak |
| T7 | Arah berganti, kalender mencakup timeout | `SIGNAL_CANDIDATE` | Arah baru; sinyal terakhir = sinyal ini | Untuk sinyal terakhir sebelumnya, bila ada (Bab 4.6) |

- Pergantian yang terjadi saat T1 atau T6 diproses pada keputusan layak berikutnya (P-04), sekali saja.
- **Keputusan yang sudah tersimpan tidak dihitung ulang.** State dilanjutkan dari keputusan terakhir yang tersimpan, dan job memproses semua hari bursa sesudahnya tanpa melewati satu pun. Alasannya: H1 yang baru diunduh sesudah keputusan bisa masuk versi harian pertama (P0A-21 Bab 4.5), jadi hitung ulang bisa memberi sejarah yang berbeda dari yang pernah terbit.
- Satu DB memuat satu generasi kalender untuk pasangan strategi dan instrumen. Kalender lain ditolak dengan error, karena `reversal_id` (P-06) tidak memuat kalender (K-46: generasi baru, dataset baru).

### 4.5 Output riset

- **Setiap keputusan** menyimpan: `signal_id`, waktu sinyal, strategi dan versi, versi engine, instrumen, versi dan SHA kalender, versi dan SHA konfigurasi, jumlah bar layak, EMA, volatilitas, forecast, ATR, arah sebelum dan sesudah, quote (Bab 4.2), sesi, status event, bukti pendukung dan penentang, asal instrumen `user_selected`, dan status promosi `research`. Nilai yang belum bisa dihitung ditulis kosong beserta alasannya.
- **`SIGNAL_CANDIDATE`** menambah: arah, `reversal_id`, `exit_kind = signal_reversal`, mid sinyal, batas entry (L-16, P-08), batas lain zona (P-09), SL (L-14), expiry = waktu sinyal + 24 jam, waktu timeout beserta versi dan SHA kalendernya (P-07, D-1), kondisi invalidasi, status event exit sinyal lama, dan satu leg berporsi risiko 1. Tidak ada TP, lot, atau biaya.
- **Tipe data baru tanpa TP (D-3a).** Tipe kandidat lama mewajibkan `take_profit_gross` dan `valid_until` berupa tanggal, dan dibaca SAKSI. Tipe itu tidak diubah. TP tidak diisi nol, harga lain, atau nilai penanda.
- **`ABSTAIN`** menulis alasan rinci (mis. `bars_below_300`, `previous_bar_not_fresh`, `quote_unavailable`, `warm_up`, `tick_invalid`, `volatility_zero`, `price_not_positive`, `timeout_calendar_not_covered`, `initial_direction`, `direction_unchanged`, `below_threshold`) dan tidak memuat field kandidat (`FR-RESEARCH-09`).
- `signal_id` dan `reversal_id` dibentuk dari isi, bukan dari jam komputer.
- Tidak ada label probabilitas (`FR-RESEARCH-06`).

### 4.6 Event exit

- Dibuat sebagai `ExitEvent` dan diperiksa dengan `validate_exit_event`, lalu disimpan di laporan job (Bab 4.8). Seperti aturan yang ada, sinyal lama yang belum punya hasil simulasi dianggap `Open`. `record_exit_event` tidak dipakai, karena tabelnya merujuk `evaluated_research_records`; sisa `AUD-P0-RESEARCH-26` itu menunggu opsi B. `issued_at` = waktu sinyal, `received_at` = waktu sinyal (waktu logis; jam komputer dicatat di catatan jalan).
- **Masa berlaku (D-2):** `valid_until` = waktu timeout sinyal lama yang tersimpan, bila paling sedikit 24 jam sesudah `issued_at` (tepat 24 jam diterima).

| Keadaan sinyal lama | Status yang disimpan di keputusan baru |
|---|---|
| Tidak ada sinyal lama | `not_applicable` |
| Timeout ≥ 24 jam lagi | `created` |
| Timeout kurang dari 24 jam lagi, atau tepat pada waktu sinyal | `failed_timeout_within_24h`, tanpa event |
| Timeout sudah lewat | `failed_timeout_passed`, tanpa event |

- Waktu sinyal dan timeout sama-sama 00:00 UTC, jadi dari job selisihnya selalu kelipatan 24 jam. Selisih di antaranya diuji di tingkat fungsi.
- **Isi catatan kegagalan (K-55):** alasan, `signal_id` lama dan baru, timeout lama, dan sisa waktunya saat event seharusnya dibuat (nol atau negatif bila sudah lewat). Catatan ini tidak bisa diubah.
- Kedua status gagal dihitung di laporan job. Job tidak berhenti karenanya.
- **Riwayat:** event yang tersimpan tidak diubah atau dihapus. Batch ini tidak pernah mengubah atau membatalkan event exit; bila kelak dibutuhkan, itu event baru dengan nomor berikutnya dan kontraknya diputuskan tersendiri.
- **Aturan nomor urut (`AUD-P0-RESEARCH-12`):** nomor berikutnya = nomor terakhir yang **diterapkan** + 1. Event yang hangus tidak menghabiskan nomor.
- Dua enum `ExitKind` disatukan (`AUD-P0-RESEARCH-20`) memakai teks ARCHITECTURE Bab 9.2 (`tp_sl`, `signal_reversal`). Teks lama `fixed_target` tetap bisa dibaca.

### 4.7 Biaya, risiko, dan kartu per akun

- Dinilai untuk dua akun uji sintetis. Di batch ini **waktu penilaian akun = waktu sinyal** (kohor Primary Signal Quality, L-20). Fungsi biaya menerima waktu penilaian akun sebagai parameter dan diuji dengan waktu yang berbeda (kasus 17 dan 18).
- **Urutan:** status event → biaya (Bab 4.4 spesifikasi) → sizing dan batas Tier 1 yang sudah ada, dengan harga terburuk = batas entry dan SL dari sinyal. Batas net RR tidak dipakai untuk `signal_reversal`; semua batas lain tetap.
- **Biaya:** rumus Bab 4.4 dan 5.2 spesifikasi. Diterima bila `biaya ≤ 0,2 × ATR` (tepat di batas = diterima), ATR sebelum pembulatan. Mid untuk slippage = mid sinyal. Swap negatif = dibayar; swap yang diterima dihitung nol.
- **Kurs komisi:** biaya dalam mata uang A dinyatakan dalam mata uang kuotasi B memakai harga beli A: `ask` bila pair-nya A/B, `1 ÷ bid` bila B/A (`SAKSI-C08`).
- **Swap penuh atau nol** (L-27) dipilih di konfigurasi run dan ikut di-hash sebagai trial. Swap penuh membutuhkan tarif dalam satuan harga per malam beserta bukti satuannya. Tarif `account_currency_per_lot_per_night` di model biaya sekarang adalah asumsi, jadi hasilnya `REJECT`.
- Fungsi Tier 1 yang ada tetap menolak `signal_reversal` tanpa pemeriksaan biaya. Jalur baru memakai ulang perhitungan sizing-nya, bukan menyalin.
- **Profil gap** untuk test dan demo memakai file sintetis yang masa berlaku dan `recorded_at`-nya mencakup tanggal keputusan. Profil hasil kalibrasi histori tidak dipakai.
- **`F-75` di Tier 1 (K-55, `AUD-P0-RISK-17`):** semua jalur Tier 1 menolak profil `synthetic_test_only`, kecuali pemanggil membawa bukti bahwa seluruh H1 yang dibaca job berasal dari `SyntheticFixture`. Bukti itu hanya bisa dibentuk oleh pemeriksaan asal data, bukan oleh konfigurasi atau argumen CLI. Test Tier 1 yang ada tetap memakai mode test. `portfolio.rs` hanya diubah sejauh pemanggilan Tier 1 membutuhkannya; aturan risiko gabungannya tidak berubah.
- **Asal data:** diperiksa dari `raw_artifacts.origin_class` setiap H1 yang dibaca, sebelum keputusan pertama. H1 tanpa asal yang jelas dianggap bukan sintetis. Asalnya ditulis di keputusan, keputusan akun, kartu, dan laporan job.
- **Pengaman eksekusi (K-55):** keputusan akun atas sinyal yang menggantikan sinyal lama memuat `requires_closed_signal_id` = sinyal lama, baik event exit-nya berhasil dibuat maupun tidak. Batch ini tidak punya posisi atau order; yang menegakkannya adalah P0C-02 di simulasi dan jalur eksekusi di P2, sesuai aturan penutupan terkonfirmasi K-51 A8.
- **Event:** kalender ekonomi belum ada datanya, jadi `WARNING` dengan `deferred_no_provider` (`FR-EVENT-08`). `LOCKOUT` diterima sebagai input dan diuji: sinyal tetap tersimpan, tidak ada akun yang lolos.
- Hasilnya `HypotheticalTradeProposal` dan Signal Card dari `build_trade_proposals`, satu per akun. Risiko gabungan ditulis belum dinilai, bukan nol. Kesempatan akun per `reversal_id` (P-06) hanya sekali per trial. Dasarnya L-27: swap penuh dan swap nol adalah trial terpisah atas sinyal yang sama; ini evaluasi hipotetis, bukan order. Trial baru memakai sinyal yang sudah tersimpan hanya bila semua konfigurasi yang memengaruhi sinyal sama (parameter, konfigurasi forecast, tick); bila berbeda, job gagal. Keputusan akunnya memakai data `as_of` waktu sinyal itu.

### 4.8 Penyimpanan demo (K-56, opsi A)

Tanpa migrasi. Rincian dan buktinya: [opsi penyimpanan](../../dev-notes/2026-12-28-p0b-06-opsi-penyimpanan.md) Bab 2 dan 3.

- **EWMAC tidak menulis ke `evaluated_research_records`, `research_decision_records`, `exit_events`, atau tabel SAKSI.** Lima kolom di tabel pertama (`planned_risk_idr`, `stressed_risk_idr`, `allocated_capital_idr`, `net_tp_idr`, `net_rr`) bertipe `TEXT NOT NULL` tanpa `CHECK` dan bermakna angka, jadi tidak ada cara benar untuk mengisinya. Tabel lain merujuk tabel itu.
- **Hasil** (keputusan strategi, keputusan akun, kartu, event exit, catatan kegagalan) disimpan di laporan job (`job_reports`), satu laporan per job, dalam transaksi yang sama dengan status `SUCCEEDED`.
- **Nilai yang bisa tidak berlaku** disimpan sebagai nilai (`Decimal` atau `null`) dan status (`known`, `not_applicable`, `unknown`) beserta alasannya. Nilai ada bila dan hanya bila statusnya `known`; pasangan lain ditolak saat ditulis dan dibaca. Nol hanya berarti nol.
- **State** dilanjutkan dari laporan EWMAC sebelumnya di DB yang sama. Kode menolak dua keputusan berbeda untuk sinyal yang sama, atau untuk sinyal, akun, dan trial yang sama. Job EWMAC di satu DB berjalan berurutan.
- **Trial dan jalan:** konfigurasi dan hash trial masuk payload `jobs` sebelum job berjalan, lalu disalin ke laporan. Isi hash trial: strategi dan versi, parameter, konfigurasi forecast, model biaya, mode swap, dan versi konfigurasi instrumen. Rentang tanggal, path DB, kalender, dan akun dicatat di jalan, bukan di hash.
- **Keterbatasan yang disengaja:** payload `jobs` bisa diubah, dan job tanpa laporan bisa dihapus. Catatan trial A **bukan** bukti statistik dan tidak memenuhi `FR-RESEARCH-23`. Setiap laporan menulis hal ini dan `storage_profile = demo_synthetic_v1`.

**Batas sintetis, ditegakkan kode**

1. Pembuat demo hanya membuat file DB baru dan menolak file yang sudah ada.
2. Job menolak DB yang memuat satu saja `raw_artifacts` atau `raw_payload_pages` yang bukan `synthetic_fixture`, walau datanya tidak dibaca, lalu memeriksa asal setiap H1 yang dibaca (Bab 4.7).
3. Risk Tier 1 jalur EWMAC dan fungsi penyimpan hasil sama-sama meminta bukti asal sintetis di setiap panggilan. Tanpa bukti, keduanya menolak.
4. Penolakan = job gagal permanen dengan alasan `non_synthetic_input`, tanpa keputusan dan tanpa laporan hasil.
5. Tidak ada konfigurasi, argumen CLI, atau variabel env untuk mematikannya.

**Menuju B.** B wajib selesai, diuji, dan diverifikasi sebelum data historis asli dipakai, dan belum punya batch. PR yang mengaktifkan B menghapus penulis jalur A; laporan A tidak dipindahkan dan tidak dihitung sebagai trial.

### 4.9 Job, CLI, dan demo

- `JobType` baru lewat mesin job yang ada, dengan izin tim `RunResearch`. Job `run_research_baseline` tidak diubah. CLI: perintah baru dengan DB, konfigurasi run, instrumen, dan batas waktu akhir.
- Bar harian turunan wajib sudah ada; bila tidak ada, job gagal dan menyebut perintah yang harus dijalankan.
- Laporan job memuat hitungan per keputusan, per alasan ABSTAIN, dan per keputusan akun; versi serta SHA semua konfigurasi; asal data; dan `decisions_digest` tanpa jam komputer.
- **Kalender demo** adalah file sintetis berjendela 366 hari. Semua pergantian arah yang diharapkan menjadi sinyal jatuh di 8 hari keputusan pertama jendelanya; satu pergantian sesudahnya menunjukkan T6. Loader hanya menerima teks versi `exness_calendar_v0.3`, jadi kalender demo memakai teks itu dengan isi dan SHA berbeda, dan sumbernya ditulis sintetis; aturan loader tidak diubah. Profil gap demo juga memakai teks versi sintetis yang sudah dikenal loader, dengan isi dan SHA sendiri.
- **Demo:** `apps/worker/examples/` berisi pembuat H1 sintetis (`DataOriginClass::SyntheticFixture`) dan pemanggil biner asli: `derive-daily-bars`, lalu job strategi untuk swap nol dan swap penuh. Harganya rumus tetap yang ditulis di file, dibuat supaya arah berganti; tidak meniru histori nyata. Semua tanggalnya di masa lalu, karena `derive-daily-bars` menolak waktu di masa depan.
- Keluaran demo diawali tulisan bahwa datanya sintetis dan hasilnya bukan bukti edge. Tidak menampilkan PnL atau winrate.

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu:** (a) hitungan `Decimal` 1.000 bar sama antara dua jalan dan antara Linux dan Windows; (b) hasil EWMAC, termasuk event exit, tersimpan di laporan job dan terbaca kembali sama persis; (c) satu seri sintetis memberi sinyal long, short, dan event exit di dalam jendela kalender demo. Bila salah satu gagal, berhenti dan laporkan.

**Pembanding:** `tests/ewmac_reference/`, Python tanpa memakai kode Rust, menghasilkan nilai indikator, arah, dan keputusan untuk fixture yang sama.

**Test wajib:** job asli dari H1 sampai kartu dengan angka dicocokkan ke pembanding; kebocoran data (H1 telat, koreksi, dan bar hari berikutnya); T1 sampai T7; hari ke-250 tepat di hari terakhir jendela kalender dan satu hari sesudahnya; timeout sinyal lama tepat 24 jam lagi, kurang dari itu, tepat pada waktu sinyal, dan sudah lewat; arah berganti saat tidak layak lalu berganti lagi; quote umur tepat 1 jam dan lebih 1 detik; Senin sesudah akhir pekan dan sesudah libur; pair JPY (tick dan konversi komisi); biaya tepat di batas; bertahap lawan sekaligus; proses dimatikan di titik acak; keluaran job IDX dan SAKSI di DB yang juga memuat laporan EWMAC; satu H1 asli di antara data sintetis; artefak asli yang tidak dibaca; Tier 1 dan penyimpan hasil tanpa bukti asal data.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | High/low mid dihitung dari bar harian bid dan ask | kriteria 1 |
| M2 | H1 untuk **bar harian** dibaca lewat `load_intraday_bars_as_of` | kriteria 3, H1 telat |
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
| M26 | Tanggal di luar jendela kalender dihitung sebagai hari bursa | T6 |
| M27 | T6 mengubah arah, atau menerbitkan event exit | T6 |
| M28 | `valid_until` dipanjangkan ke 24 jam walau melewati timeout | D-2 |
| M29 | Event exit gagal dibuat tanpa status | D-2 |
| M30 | TP diisi nilai penanda | D-3a |
| M31 | Profil gap sintetis diterima walau ada H1 yang bukan sintetis | Bab 4.7 |
| M32 | Tier 1 menerima profil sintetis tanpa bukti asal data | `AUD-P0-RISK-17` |
| M33 | H1 tanpa asal yang jelas dianggap sintetis | Bab 4.7 |
| M34 | `requires_closed_signal_id` kosong saat event exit gagal dibuat | K-55 |
| M35 | Catatan kegagalan event exit tanpa sisa waktu atau `signal_id` lama | K-55 |
| M36 | Pemeriksaan seluruh DB dihapus; hanya H1 yang dibaca diperiksa | kriteria 15 |
| M37 | Tier 1 jalur EWMAC meminta bukti asal data hanya bila profil gapnya sintetis | kriteria 15 |
| M38 | Nilai tidak berlaku ditulis nol, atau status `known` tanpa nilai diterima | Bab 4.8 |
| M39 | Hasil EWMAC ditulis ke `evaluated_research_records` | kriteria 13 |
| M40 | Laporan tanpa pernyataan bahwa catatan trialnya bisa diubah | kriteria 12 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima dan requirement Bab 2 dipetakan ke test | NOT RUN |
| B — Design | Batas crate (strategi murni, tanpa I/O), kontrak IDX dan SAKSI tidak berubah, penyimpanan mengikuti K-56 | NOT RUN |
| C — PoC | Tiga PoC Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, semua mutasi tertangkap saat test berjalan | NOT RUN |
| E — System | Regresi seluruh suite; CI 4/4 termasuk Windows | NOT RUN |
| F — Evidence | Bukti berlabel sintetis; tanpa klaim edge; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

**Yang tidak dibuktikan batch ini:** edge atau expectancy, perilaku di data asli, satuan swap, kebenaran kalender, fill, dan risiko portofolio.

## 7. Selesai bila

- Semua gate `PASS`, dan audit independen Critical menyatakan `PASS` dengan membandingkan hasil ke hitungan auditor sendiri.
- Demo dijalankan auditor dari `main` sesudah merge, dan keluarannya diserahkan ke owner.
- Baris B-02, B-06, B-09, dan B-10 di STATUS dan ROADMAP diperbarui sesuai bukti. `FR-RESEARCH-23` tidak dinaikkan: catatan trial opsi A tidak memenuhinya (K-56). Label **Modul saja** dicabut hanya untuk bagian yang sudah dipanggil job.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-06.md`.
