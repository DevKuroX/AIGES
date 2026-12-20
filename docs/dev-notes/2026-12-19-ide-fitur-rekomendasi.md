# Dev Note: Ide dan Rekomendasi Fitur Tambahan

| Atribut | Nilai |
|---|---|
| Tanggal | 19 Desember 2026 |
| Jenis | Dokumen pendukung — ide dan gagasan dari sesi diskusi. **Bukan source of truth, bukan perintah implementasi, bukan persetujuan coding.** Implementasi hanya atas perintah eksplisit owner |
| Status | **Diterapkan.** Keputusan owner 20 Des 2026: keenam belas ide dipromosikan menjadi requirement di PRD v0.15 (`FR-DATA-12`–`14`, `FR-RESEARCH-23`, `FR-EVENT-09`, `FR-SAKSI-23`–`25`, `FR-RISK-22`–`25`, `FR-BOT-25`–`27`, `FR-UX-07`; peta lengkap di PRD Lampiran D.1 dan ROADMAP Bab 4.8). Dokumen ini tetap pendukung, bukan source of truth; isinya adalah alasan dan pembahasan di balik requirement |
| Revisi | 20 Des 2026 — koreksi klaim yang tidak didukung sumber: angka spread per sesi yang tidak ada di probe Dukascopy (#4, #8) diubah menjadi hipotesis yang diukur; klaim "~7 varian" (#1) dan peluang rentetan kalah (#14) dikoreksi; rujukan yang belum terverifikasi ditandai atau dihapus (#3, #5, #11, #12); tumpang tindih dengan requirement yang sudah ada dicatat per ide. Ditambah ide #16 (MT5 sebagai jembatan provider, hybrid tanpa bundling) |
| Dibaca bersama | `docs/PRD.md` v0.15 (Lampiran D), `docs/ARCHITECTURE.md` v0.15 (Bab 16a), `docs/roadmap/ROADMAP.md` v1.12 (Bab 4.8), `docs/research/REFERENCE-HARVEST-MATRIX.md` |

Dokumen ini mencatat 16 ide fitur. Sebagian belum ada di PRD/ROADMAP; sebagian lain sudah tercakup sebagian oleh requirement yang ada (dicatat per ide), beserta alasan konkrit mengapa setiap ide relevan dan kapan paling masuk akal dikerjakan. Setiap ide dinilai dari tiga sudut: **masalah nyata yang dipecahkan**, **bukti atau logika yang mendasari**, dan **risiko kalau tidak ada**.

---

## 1. Automatic Hypothesis Registry

### Masalah
Setiap kali parameter strategi diubah — threshold EWMAC, window ATR, ambang ABSTAIN — perubahan itu adalah satu trial baru. Kalau tidak dicatat sebelum run dijalankan, secara teknis terjadi multiple-testing diam-diam: owner melihat hasil, lalu memutuskan apakah trial itu "dihitung" atau tidak. Ini persis yang PRD `SP-03` coba cegah, tapi pencatatan manual rawan lupa dan rawan post-hoc selection.

### Dasar
Minimum Backtest Length (MinBTL, Bailey & López de Prado) menggambarkan hubungan antara panjang data dan jumlah varian yang diuji: makin banyak varian, makin panjang data yang dibutuhkan agar Sharpe terbaik tidak sekadar hasil kebetulan. Angka seperti "~7 varian untuk 2 tahun data harian" hanya ilustrasi dari rumus itu dengan asumsi tertentu, bukan batas yang terbukti (lihat dev note baseline Bab 10). Intinya: kalau trial tidak tercatat sejak sebelum run, jumlah percobaan nyata lebih besar dari yang dilaporkan, dan koreksi multiple testing (termasuk Deflated Sharpe) di P0-D memakai jumlah trial yang salah.

Pra-registrasi baseline sudah ada (`B-11`, P0-B) dan trial registry sudah ada di roadmap (`D-02`), tapi registry baru dikerjakan di P0-D. Masalahnya adalah trial pertama dimulai jauh sebelum P0-D — sejak spesifikasi strategi dikunci di P0-B. Kalau tidak ada mekanisme pencatatan otomatis sejak P0-B, trial registry di P0-D akan dimulai dengan data yang sudah tidak lengkap.

### Solusi yang diusulkan
Sebelum setiap run research atau backtest dimulai, engine secara otomatis:
1. Mengambil hash dari seluruh konfigurasi strategi yang aktif (parameter, versi, model biaya, versi Market Profile).
2. Mencatat entri baru di tabel `strategy_trials` di SQLite dengan: `trial_id`, `strategy_id`, `config_hash`, `timestamp`, `status = RUNNING`.
3. Kalau hash yang sama sudah ada, run **tidak ditolak** (run ulang dibutuhkan untuk pemeriksaan reproduksibilitas), tetapi dicatat sebagai run ulang dari trial yang sama. Yang dihitung sebagai trial untuk koreksi multiple testing adalah konfigurasi unik, bukan jumlah run.
4. Setelah run selesai, update status ke `COMPLETED` atau `FAILED` beserta ringkasan hasil.

Ini bukan fitur besar — cukup 1 tabel SQLite dan hook di engine host sebelum job research dijalankan. Kompleksitasnya rendah, tapi nilainya sangat tinggi karena melindungi validitas Statistical PASS nanti.

### Kapan
Sebelum P0-B dimulai. Kalau dikerjakan setelah P0-B berjalan, trial pertama sudah tidak tercatat dan registry tidak akan pernah lengkap.

### Risiko tanpa ini
Statistical PASS di P0-D bisa lolos padahal jumlah percobaan nyata lebih besar dari yang dilaporkan. Ini bukan kegagalan teknis yang terdeteksi — ini kegagalan senyap yang baru terasa saat strategi live dan hasilnya tidak sesuai ekspektasi.

---

## 2. Live Data Quality Score per Provider

### Masalah
Sekarang kualitas data direpresentasikan per record: setiap observasi punya `DataQuality` enum (`FRESH`, `STALE`, `GAP`, dll.). Ini benar secara kontrak, tapi tidak menjawab pertanyaan operasional yang lebih penting: **apakah provider ini sedang degradasi?** Satu tick `STALE` bisa kebetulan. Gap rate 15% dalam 6 jam terakhir adalah masalah serius yang butuh perhatian segera.

### Dasar
Provider data di lingkungan retail umumnya tidak memberi SLA yang kuat. Probe validasi Dukascopy kita sendiri mencatat 761 dari 2.688 jam yang diminta gagal diambil (HTTP 503, timeout, koneksi ditutup), dan 572 jam berhasil tetapi kosong (`research/p0-global/DUKASCOPY-VALIDATION.md`). Kalau engine tidak punya aggregated view dari kualitas feed per provider, dua hal bisa terjadi:
1. Engine terus beroperasi dengan data yang diam-diam degradasi, menghasilkan sinyal yang premisnya tidak valid.
2. Owner baru sadar ada masalah setelah melihat hasil SAKSI yang aneh, bukan saat masalah terjadi.

Fail-closed (`NFR-04`) mencegah sinyal eksekutabel dari data stale, tapi itu adalah pertahanan terakhir. Pertahanan pertama adalah mendeteksi tren degradasi sebelum data sudah stale.

### Solusi yang diusulkan
Sebuah view atau query terjadwal yang menghitung per provider per instrumen:
- **Gap rate 1h/6h/24h**: persentase interval yang seharusnya ada tapi berstatus `GAP` atau `PROVIDER_UNAVAILABLE`.
- **Staleness rate**: persentase tick dengan `available_at - event_time` di atas threshold normal untuk provider tersebut.
- **Timestamp drift**: rata-rata dan p95 dari selisih `received_at - source_published_at`.
- **Status agregat**: `HEALTHY` / `DEGRADED` / `CRITICAL` berdasarkan threshold yang dikonfigurasi per provider.

Status agregat ini bisa ditampilkan di Control Center (P1.4) sebagai kartu status provider, dan bisa menjadi input untuk Event Gate: kalau provider utama berstatus `DEGRADED`, Event Gate otomatis lebih konservatif untuk instrumen yang datanya dari provider itu.

### Kapan
Desain bisa dimulai bersamaan P0-A saat adapter pertama dibangun. Implementasi penuh bersama P1.4 (Control Center).

### Risiko tanpa ini
Engine beroperasi dengan data yang diam-diam degradasi. Fail-closed melindungi sinyal eksekutabel, tapi tidak melindungi dari research yang dijalankan pada data yang kualitasnya sudah menurun — menghasilkan false ABSTAIN atau false signal yang tidak terdeteksi sampai rekonstruksi SAKSI.

---

## 3. Signal Confidence Heatmap per Regime × Strategi × Sesi

### Masalah
SAKSI sudah track hasil per regime, sesi, dan strategi (`FR-SAKSI-03`). Tapi outputnya berupa tabel laporan. Kalau owner perlu memutuskan apakah EWMAC 16/64 layak di sesi Asia dengan regime ranging, harus baca laporan tekstual dan mental-model sendiri. Ini lambat dan rawan interpretasi yang salah.

### Dasar
Keputusan promosi engine (`PR-01` s.d. `PR-06`) sangat bergantung pada kualitas per kombinasi regime × sesi. Kalau satu kombinasi dominan mengangkat expectancy tapi banyak kombinasi lain negatif, Statistical PASS bisa lolos tapi kualitasnya sangat fragil — engine bagus hanya di satu kondisi. Tanpa visual yang jelas, kondisi ini sulit dideteksi dari laporan tabulasi.

Penurunan performa sering tidak seragam antar kondisi pasar, dan visualisasi 2D lebih cepat menunjukkan kombinasi yang menyimpang daripada angka rata-rata. (Klaim ini logika umum, belum didukung rujukan terverifikasi.)

Peringatan: setiap sel heatmap adalah subsampel kecil. Membaca puluhan sel lalu memilih yang "hijau" adalah multiple testing; heatmap adalah alat diagnosis, bukan bukti edge per sel. Taksonomi regime juga belum didefinisikan di PRD.

### Solusi yang diusulkan
Heatmap dengan sumbu X = sesi (Asia/London/NY/Overlap/Closed), sumbu Y = regime (Trending Up/Down/Ranging/High Vol/Low Vol), nilai = expectancy dalam R dengan color coding (ambang contoh, belum dikalibrasi): hijau (> +0.5R), kuning (-0.2R sampai +0.5R), merah (< -0.2R), abu (sampel kurang dari minimum). Setiap sel sebaiknya menampilkan jumlah sampel dan interval ketidakpastian.

Ini bisa dirender sebagai SVG statis dari data SAKSI — tidak butuh charting library besar. Disimpan sebagai artifact laporan SAKSI, bukan hanya tampilan UI.

### Kapan
Desain bersamaan P0-C. Implementasi UI di P1.4. Versi teks/ASCII untuk CLI bisa dibuat lebih awal.

### Risiko tanpa ini
Owner memutuskan promosi berdasarkan expectancy rata-rata yang menyembunyikan kolaps di satu regime/sesi. Ini lebih berbahaya dari Statistical FAIL yang jelas — karena hasilnya terlihat bagus sampai kondisi pasar berubah ke regime yang ternyata selalu buruk.

---

## 4. Session Warm-up Period

### Masalah
Saat market reopen — gap weekend forex, open IDX jam 09:00, awal sesi London setelah sesi Asia — ada periode di mana spread lebih lebar dari normal, likuiditas tipis, dan harga masih "mencari level". Entry di periode ini biasanya punya slippage lebih tinggi dan fill quality lebih buruk. SAKSI bisa mencatat ini sebagai hasil buruk, tapi tidak ada mekanisme untuk secara proaktif menunda research selama periode warm-up.

### Dasar
**Belum terukur.** Probe validasi Dukascopy (`research/p0-global/DUKASCOPY-VALIDATION.md`) hanya berisi ringkasan spread per periode (median/p90/p99/max), tanpa pembagian per sesi atau per jam, dan spread Dukascopy bukan spread broker eksekusi. Hipotesis yang perlu diukur di P0-A: apakah spread di menit-menit awal setelah reopen lebih lebar dari median, seberapa besar, dan berapa lama. Kalau terbukti, model biaya yang memakai spread rata-rata akan meremehkan biaya di periode itu.

Lebih penting: `SAKSI-C05` sudah mensyaratkan bahwa sinyal yang kondisi eksekusinya tidak memenuhi syarat ditandai tidak dapat dieksekusi. Warm-up period adalah kondisi venue yang dapat diidentifikasi sebelum sinyal dibuat, bukan hanya saat validasi.

### Solusi yang diusulkan
Tambahkan field `warm_up_minutes` di Market Profile per venue. Setelah `REOPENING` → `OPEN` transition, Market Clock mencatat state tambahan `WARM_UP` selama durasi yang dikonfigurasi. Selama `WARM_UP`:
- Price Recorder tetap berjalan (data dikumpulkan).
- Research Engine tidak dipanggil untuk instrumen yang venue-nya dalam status `WARM_UP`.
- Kalau sinyal masih aktif dari sesi sebelumnya, tidak ada sinyal baru yang terbit.
- Setelah `WARM_UP` selesai, Research Engine dijadwalkan ulang.

Durasi warm-up (bila hipotesis terbukti) dikalibrasi dari data spread yang direkam: "berapa menit setelah open spread kembali ke median ± 20%?" Ini menjadi parameter berversi di Market Profile.

### Kapan
Desain bersamaan P0-A (Market Clock). Implementasi konkret bersama P0-B (saat Research Engine dijadwalkan pertama kali).

### Risiko tanpa ini
Sinyal pertama setelah reopen dibuat pada kondisi spread yang jauh lebih buruk dari asumsi model biaya. SAKSI mencatat hasil yang lebih buruk dari median, tapi attribution-nya tidak jelas: apakah strategi yang buruk, atau entry timing yang buruk? Warm-up period yang eksplisit memisahkan kedua penjelasan ini.

---

## 5. Drawdown Fingerprint

### Masalah
Master rules punya drawdown limit tiga horizon (harian, mingguan, peak-to-trough) dari `FR-RISK-18`. Tapi angka drawdown saja tidak menjawab pertanyaan yang paling penting bagi trader: **apakah drawdown ini normal untuk strategi ini, atau ada sesuatu yang berubah?** Max drawdown 10% di strategi trend following yang biasanya drawdown 8–12% adalah kondisi normal. Max drawdown 10% di strategi yang biasanya drawdown 2–3% adalah sinyal darurat.

### Dasar
Trader sering berhenti menggunakan sistem yang sebenarnya bagus karena mengalami drawdown yang terasa tidak ada ujungnya, padahal secara statistik masih dalam distribusi normal. Sebaliknya, drawdown yang "kecil" tapi terjadi lebih lama dari biasanya bisa menjadi tanda regime shift yang serius. Angka threshold absolut tidak bisa membedakan keduanya.

Durasi drawdown dan recovery time menambah informasi di luar kedalaman drawdown. (Klaim bahwa keduanya "lebih prediktif terhadap perubahan regime" belum didukung rujukan terverifikasi.)

Tumpang tindih: drift monitor (`FR-SAKSI-15`) dan Strategy Health Monitor (Proposed Design, P1) sudah mencakup pemantauan kualitas berjalan terhadap baseline; ide ini paling tepat sebagai salah satu input metrik untuk keduanya, bukan modul terpisah.

### Solusi yang diusulkan
Untuk setiap strategi yang sudah punya cukup sampel SAKSI, hitung dan simpan:
- **Drawdown distribution**: histogram depth (dalam R) dari semua drawdown yang pernah terjadi.
- **Recovery time distribution**: berapa bar/hari rata-rata recovery dari berbagai depth.
- **Time underwater**: persentase waktu di mana equity berada di bawah previous peak.
- **Current drawdown percentile**: drawdown sekarang berada di persentil berapa dari distribusi historis.

Kalau drawdown sekarang > persentil 90 dari distribusi historis, engine menaikkan status ke `WATCH` tanpa menghentikan operasi. Kalau > persentil 95, trigger alert eksplisit ke owner. Ini bukan kill switch — itu tetap di threshold absolut — tapi early warning yang kontekstual.

### Kapan
Implementasi di P1.3 bersama Drift Monitor (`FR-SAKSI-15`). Data SAKSI dari P0-C/P0-D menjadi basis kalibrasi distribusi.

### Risiko tanpa ini
Kill switch berbasis threshold absolut (`FR-RISK-11`, `FR-RISK-18`) bekerja benar, tapi terlambat memberi sinyal. Owner hanya tahu ada masalah setelah threshold terlampaui, bukan saat tanda-tanda awal muncul.

---

## 6. Provider Failover Logic untuk Data

### Masalah
Sekarang kalau provider utama `PROVIDER_UNAVAILABLE`, hasilnya langsung `GAP` di recording dan Research Engine tidak bisa berjalan untuk instrumen tersebut. Ini benar secara fail-closed, tapi ada kasus di mana ada provider sekunder yang bisa mengisi — misalnya, kalau Dukascopy sedang down untuk EURUSD, ada provider lain yang punya data yang sama dengan capability yang sudah diverifikasi.

### Dasar
`FR-DATA-02` mensyaratkan recording mengikuti availability pasar. Tapi availability pasar dan availability provider adalah dua hal yang berbeda. Kalau forex sedang buka tapi provider down, hasilnya GAP yang sebenarnya bisa dihindari kalau ada fallback.

Lebih penting dari coverage: konsistensi data untuk SAKSI. Kalau beberapa hari data berasal dari provider A dan beberapa hari dari provider B dengan karakteristik spread yang berbeda, model biaya menjadi tidak konsisten. Failover yang tidak ditracking bisa merusak reproduksibilitas.

### Solusi yang diusulkan
Tambahkan field `fallback_providers` di capability declaration adapter. Failover hanya terjadi kalau:
1. Provider utama berstatus `PROVIDER_UNAVAILABLE` selama > N menit (threshold dikonfigurasi).
2. Provider fallback ada dan sudah diverifikasi capability-nya untuk instrumen yang sama.
3. Seluruh observasi dari provider fallback diberi tag `source_fallback = true` dan `primary_provider_id` tetap dicatat.

Kalau fallback digunakan, SimulationManifest SAKSI wajib mencatat periode fallback beserta provider-nya. Laporan hasil yang mencakup periode fallback diberi label "mixed source" dan asumsi model biaya untuk periode itu mengikuti provider yang dipakai, bukan provider utama.

Ini memastikan failover tidak menjadi sumber data inconsistency yang tersembunyi.

### Kapan
Desain bersama P0-A. Implementasi bisa ditunda ke P1.1 (saat ada lebih dari satu adapter aktif), karena failover tidak berguna kalau hanya ada satu provider.

### Risiko tanpa ini
Satu provider down bisa menyebabkan gap besar di data training SAKSI untuk strategi trend following yang butuh data kontinu. Kalau gap terjadi di periode yang secara historis penting (misalnya breakout besar), evaluasi statistik kehilangan data yang tidak bisa direcovery.

---

## 7. Correlated Position Alert

### Masalah
Cluster risk (`FR-RISK-20`) sudah ada dan benar. Tapi batas cluster dievaluasi saat proposal baru masuk — ini adalah gerbang yang reaktif. Yang tidak ada adalah deteksi proaktif ketika korelasi antara posisi yang sudah terbuka berubah secara signifikan karena kondisi pasar berubah, bukan karena ada posisi baru.

Contoh konkret: posisi EURUSD long dan GBPUSD long dibuka di waktu berbeda, keduanya lolos cluster check karena saat itu korelasi rendah. Dua hari kemudian DXY bergerak kuat, dan tiba-tiba kedua posisi berkorelasi sangat tinggi. Risk Engine tidak tahu ini sampai proposal baru masuk.

### Dasar
Korelasi antar-instrumen tidak statis. Penelitian tentang dynamic correlation (Engle, 2002; DCC-GARCH) menunjukkan bahwa korelasi antar-FX pair berubah signifikan terutama saat ada shock makro. Batas cluster yang dievaluasi hanya saat entry bisa melewatkan periode di mana exposure portfolio menjadi lebih terkonsentrasi dari yang direncanakan.

Tumpang tindih: Tier 2 Portfolio Risk Control (PRD Bab 8.5) sudah mencakup korelasi dan exposure; yang baru di ide ini adalah pemantauan berkala posisi yang sudah terbuka.

Ini bukan hanya masalah teoritis: kalau dua posisi yang dianggap terdiversifikasi ternyata berkorelasi 0.9 pada saat exit, actual risk jauh lebih besar dari planned risk.

### Solusi yang diusulkan
Scheduler periodik (setiap N menit, dikonfigurasi) yang menghitung korelasi rolling antara semua pasangan posisi terbuka berdasarkan return harga sejak entry. Kalau ada pasangan yang korelasi rolling-nya melewati threshold (misalnya 0.75), hasilkan `CorrelationAlert` di ledger dan notifikasi ke operator.

Alert ini tidak otomatis menutup posisi atau memblokir entry — itu tetap keputusan owner. Fungsinya adalah informasi: "portfolio Anda yang tadinya terdiversifikasi sekarang berkorelasi tinggi karena kondisi pasar berubah."

Implementasi sederhana bisa menggunakan window return 20–50 bar terakhir dan Pearson correlation — tidak butuh GARCH atau model kompleks untuk nilai alert ini.

### Kapan
P1.3 bersama fitur-fitur portfolio monitoring lainnya. Data yang dibutuhkan sudah tersedia di recording engine.

### Risiko tanpa ini
Portfolio yang terlihat terdiversifikasi saat entry bisa menjadi sangat terkonsentrasi saat regime berubah. Tail risk aktual jauh lebih besar dari yang dimodelkan. Ini persis skenario yang membuat many trading system runtuh bukan karena satu trade yang besar, tapi karena banyak posisi yang dianggap independen ternyata crash bersamaan.

---

## 8. Order Timing Optimizer

### Masalah
Untuk limit order di forex, waktu spesifik submission dalam satu menit bisa mempengaruhi fill probability dan spread yang didapat. Spread paling ketat biasanya 10–15 menit setelah sesi utama buka penuh, bukan tepat saat open ketika likuiditas masih warming up. Tapi SAKSI sekarang memodelkan latency sebagai parameter tunggal — tidak ada diferensiasi berdasarkan kondisi spread saat submission.

### Dasar
**Belum terukur.** Probe Dukascopy tidak memuat spread per sesi atau per jam, jadi perbedaan spread antar sesi belum diketahui besarnya. Hipotesis yang perlu diukur dari rekaman P0-A: apakah spread berbeda bermakna antar jam dalam sehari. Kalau ya, untuk strategi yang entry zone-nya bisa terpenuhi di berbagai waktu dalam hari yang sama, ada peluang memilih submission timing yang lebih baik.

Ini bukan market timing dalam arti prediksi arah harga — ini adalah operational optimization: kalau SL dan TP sudah ditetapkan dari struktur, timing submission limit order bisa dioptimalkan berdasarkan historical spread pattern tanpa mengubah tesis trading.

### Solusi yang diusulkan
Profil spread intraday per instrumen per sesi, disimpan sebagai derived metric berversi (bukan di Market Profile yang statis). Profil ini menunjukkan rata-rata dan standar deviasi spread per 15-menit bucket dalam satu hari trading.

Research Engine bisa menggunakan profil ini untuk menambahkan metadata `optimal_submission_window` pada sinyal: "spread historis paling ketat antara jam X dan Y." Ini bukan override timing — entry zone dan harga limit tetap dari strategi — tapi informasi tambahan untuk Executor di P2 dan untuk kalibrasi latency di SAKSI.

### Kapan
Profil spread bisa mulai dikumpulkan di P0-A saat Price Recorder berjalan. Penggunaan aktif di Executor baru di P2.

### Risiko tanpa ini
Model biaya SAKSI menggunakan spread rata-rata harian. Kalau banyak sinyal di periode ini tereksekusi di jam dengan spread di atas rata-rata, actual cost konsisten lebih tinggi dari modeled cost. Expectancy nyata lebih rendah dari expectancy SAKSI.

---

## 9. Partial Position Scaling (Planned, Pre-Declared)

### Masalah
Scaling in sudah ada di roadmap sebagai `SAKSI-C11` layering (P1). Tapi perlu ditegaskan satu constraint yang kritis: scaling harus **fully pre-planned** — semua level entry, ukuran per level, dan kondisi validasi setiap level harus ditetapkan dalam strategy spec sebelum posisi pertama dibuka. Ini bukan fitur yang memungkinkan penambahan posisi berdasarkan "bagaimana kelihatannya nanti."

### Dasar
Perbedaan antara pre-planned scaling dan averaging down secara psikologis sangat tipis tapi secara sistemik sangat besar. Pre-planned scaling adalah hipotesis: "kalau harga kembali ke zona kedua sebelum invalidasi, itu adalah konfirmasi tambahan." Averaging down adalah reaksi emosional: "posisi merugi, tambah lagi biar impas lebih cepat."

Kalau constraint pre-planned tidak ditegakkan di level sistem, ada risiko bahwa fitur scaling justru menjadi mekanisme averaging down yang legal. PRD sudah melarang averaging down (`FR-BOT-03`), tapi tanpa implementasi yang jelas di level kontrak, boundary ini mudah dilanggar.

### Solusi yang diusulkan
Scaling hanya valid kalau seluruh rencana ada dalam strategy spec sebelum job research dimulai:
- Jumlah level entry.
- Harga dan ukuran (porsi risiko) per level.
- Kondisi validasi: level kedua hanya dieksekusi kalau kondisi X masih terpenuhi saat harga mencapainya.
- Batas maksimum total ukuran (tidak boleh lebih dari yang lolos Risk Engine saat sinyal pertama terbit).

SAKSI mengevaluasi seluruh rencana scaling sebagai satu entitas, bukan sebagai dua sinyal terpisah. Kalau kondisi validasi level kedua tidak terpenuhi dan level kedua tidak dieksekusi, hasilnya dicatat sebagai "partial fill" dengan alasannya, bukan sebagai dua sinyal independen.

### Kapan
Spesifikasi kontrak perlu ada sebelum P1.2 (strategy library expansion). Implementasi di P1.2.

### Risiko tanpa ini
Fitur scaling yang tidak memiliki constraint pre-planned akan digunakan sebagai averaging down yang terselubung. Ini langsung merusak integritas Risk Engine dan membuat SAKSI tidak bisa menilai apakah scaling menghasilkan edge atau hanya meningkatkan exposure.

---

## 10. Strategy Performance Attribution

### Masalah
Kalau expectancy strategi turun setelah beberapa bulan berjalan, laporan SAKSI sekarang bisa menunjukkan bahwa expectancy turun, tapi tidak mudah menjawab pertanyaan: **mengapa?** Ada beberapa kemungkinan:
- Entry timing terlambat (harga sudah jauh dari zona optimal saat fill).
- SL terlalu ketat (sering hit sebelum trade punya waktu berkembang).
- TP terlalu jauh (banyak sinyal expire atau close manual sebelum reach TP).
- Regime berubah (strategi yang bagus di trending sekarang beroperasi di ranging).
- Biaya aktual lebih tinggi dari model (spread degradasi).

Tanpa attribution, debugging strategi yang underperform adalah proses trial-and-error.

### Dasar
Carver (2015) dalam "Systematic Trading" mendeskripsikan framework attribution untuk memisahkan kontribusi timing, sizing, exit, dan biaya terhadap total PnL. Ini bukan konsep baru — fund manager profesional melakukan ini rutin. Yang membuat ini jarang ada di retail tools adalah kompleksitas implementasinya.

Tapi untuk AIGES, sebagian besar data yang dibutuhkan sudah ada di SAKSI: harga fill vs harga sinyal (timing), jarak entry ke SL (sizing), MFE vs TP (exit quality), `actual_simulated_risk` vs `planned_risk` (biaya dan slippage).

### Solusi yang diusulkan
Laporan attribution per strategi yang memisahkan kontribusi tiap komponen ke total expectancy:
- **Entry contribution**: selisih antara harga sinyal dan harga fill aktual, dalam tick. Kalau fill konsisten lebih buruk dari limit yang direncanakan, ada masalah di timing atau model fill.
- **Exit contribution**: MFE vs TP yang tercapai. Kalau MFE rata-rata adalah 2× TP tapi banyak posisi close sebelum TP karena event exit, ada pertanyaan apakah TP terlalu ketat.
- **Cost contribution**: selisih `planned_risk` vs `actual_simulated_risk`. Kalau selisihnya besar dan konsisten, model biaya perlu direvisi.
- **Regime contribution**: expectancy per regime, sudah ada di `FR-SAKSI-03`, tapi dibuat lebih prominent dalam attribution report.

### Kapan
Implementasi di P1.3 bersama dengan Calibration Lab (`FR-SAKSI-09`). Data sudah tersedia dari P0-C.

### Risiko tanpa ini
Strategi yang underperform di-tune secara blind — owner mengubah parameter tanpa tahu komponen mana yang bermasalah. Setiap tuning adalah trial baru yang harus masuk trial registry, dan tanpa attribution, banyak trial yang tidak tepat sasaran.

---

## 11. MT5 Bridge Health Dashboard

### Masalah
Bridge MT5 (`FR-BOT-18`, P2) adalah komponen yang sangat fragil: ia bergantung pada MT5 terminal yang berjalan, EA yang aktif di chart, Wine yang stabil (di Linux), dan koneksi socket lokal. Status "connected" dari socket perspektif engine tidak berarti EA berfungsi dengan benar — terminal MT5 bisa freeze, EA bisa teremove dari chart, atau Wine bisa mengalami issue tanpa memutus socket.

### Dasar
MT5 tidak menyediakan kanal bawaan antara engine luar dan EA; kanalnya adalah apa pun yang dibangun bridge (misalnya socket MQL5, file, atau DLL). Kalau terminal freeze atau EA non-aktif, koneksi itu mungkin masih terlihat "open" dari sisi OS karena belum di-close secara eksplisit.

Tumpang tindih: `FR-BOT-18` sudah mensyaratkan heartbeat dan fail-closed untuk adapter MT5, dan `NFR-04` mensyaratkan heartbeat hilang menghentikan operasi terdampak. Ide ini merinci isi heartbeat dan dashboard-nya. Ini adalah kategori silent failure yang berbahaya di sistem trading: engine berpikir bridge aktif, tapi order tidak sampai ke broker.

Ini sudah disinggung di ARCHITECTURE Bab 12.3: "Engine adalah pihak yang memutuskan; EA hanya menjalankan perintah." Tapi kalau EA diam-diam tidak berfungsi, engine terus "memutuskan" tapi keputusannya tidak dieksekusi.

### Solusi yang diusulkan
EA wajib mengirim heartbeat setiap N detik (dikonfigurasi, default 5 detik) ke engine. Heartbeat berisi:
- Timestamp EA.
- Status chart: simbol dan timeframe yang sedang aktif.
- Status algo trading: apakah `AutoTrading` button aktif di terminal.
- Round-trip latency pesan terakhir.
- MT5 connection status ke broker (apakah terminal terkoneksi ke server broker).

Engine mencatat heartbeat di tabel `bridge_health`. Kalau heartbeat tidak diterima selama 3× interval, bridge masuk status `HEARTBEAT_LOST` dan engine:
1. Memblokir semua order baru lewat bridge ini.
2. Mengirim alert ke operator.
3. Mencatat event di ledger.

Dashboard bridge health menampilkan: last heartbeat time, latency trend (sparkline), status algo trading, dan status koneksi terminal ke broker.

### Kapan
Desain bersamaan implementasi bridge di P2-E2. Ini bukan fitur tambahan — ini adalah safety requirement untuk bridge yang tidak ada fail-closed yang baik tanpa heartbeat.

### Risiko tanpa ini
Order tidak sampai ke broker tapi engine tidak tahu. Posisi yang seharusnya ditutup karena SL tidak tereksekusi. Ini adalah skenario worst-case untuk trading system yang bekerja headless.

---

## 12. Cross-Strategy Interference Monitor

### Masalah
Kalau dua strategi berbeda aktif pada instrumen yang sama secara bersamaan — satu menghasilkan sinyal LONG, satu menghasilkan sinyal SHORT — mereka secara teknis bisa saling offset di portfolio. Ini bukan masalah kalau keduanya memang independent dan Risk Engine memperlakukannya sebagai dua posisi terpisah. Tapi ada kasus yang lebih subtle: satu strategi masuk LONG dan kemudian strategi lain mengirim event exit yang berlawanan.

### Dasar
`FR-RESEARCH-21` mensyaratkan "satu keluarga, satu suara" untuk mencegah double-counting. Tapi ini hanya untuk forecast dalam satu sinyal. Kalau dua strategi dari keluarga berbeda keduanya aktif di instrumen yang sama dengan arah berlawanan, hasilnya adalah portfolio yang membayar spread dua kali untuk posisi yang saling cancel.

Masalah ini makin relevan ketika strategy library berkembang. Alternatif yang umum di trading sistematis adalah netting di tingkat portfolio (menggabungkan forecast sebelum sizing, sejalan dengan `FR-RESEARCH-11`), sehingga konflik diselesaikan secara deterministik tanpa meminta konfirmasi owner setiap kali.

### Solusi yang diusulkan
Sebelum Research Engine mengirim sinyal ke Risk Engine, ada check: apakah ada sinyal aktif dari strategi lain pada instrumen yang sama? Kalau ada:
- Kalau arah sama: lanjut, Risk Engine akan handle cluster risk.
- Kalau arah berlawanan: hasilkan `ConflictAlert` di ledger, tunda pengiriman ke Risk Engine, dan notifikasi ke owner: "Strategi A LONG dan Strategi B SHORT pada instrumen X. Konfirmasi konflik ini."

Owner bisa memutuskan: izinkan keduanya (net hedged), batalkan yang lebih baru, atau batalkan yang lebih lama.

Ini tidak otomatis memblokir — owner bisa punya alasan valid untuk hedged position. Tapi tanpa alert, konflik ini tidak terlihat sampai owner melihat laporan PnL yang membingungkan.

### Kapan
Implementasi di P1.2 bersama strategy library expansion. Sebelum ada lebih dari satu strategi aktif, fitur ini tidak relevan.

### Risiko tanpa ini
Dua strategi aktif di instrumen yang sama dengan arah berlawanan menghasilkan biaya transaksi dua kali untuk nett position yang kecil atau nol. Ini langsung mengurangi expectancy tanpa ada sinyal bahwa ada masalah.

---

## 13. Research Replay Mode

### Masalah
Evidence Ledger sudah append-only dan mencatat seluruh keputusan beserta input-nya (`SAKSI-C13`, `NFR-05`). Tapi tidak ada interface untuk "memutar ulang" keputusan tersebut secara narasi: "di titik ini, engine melihat data X, menghasilkan sinyal Y dengan reasoning Z, Risk Engine menilai W, dan hasilnya adalah V."

Ini berbeda dari rekonstruksi SAKSI yang sudah ada — SAKSI merekonstruksi *hasil* simulasi dari ledger. Replay Mode merekonstruksi *proses keputusan* dari ledger, dalam urutan kronologis.

### Dasar
Debugging strategi yang underperform sangat bergantung pada pemahaman *mengapa* keputusan dibuat, bukan hanya apa hasilnya. Kalau engine membuat 50 sinyal ABSTAIN berturut-turut, apakah karena data quality gate? Karena event lockout terus-menerus? Karena regime filter? Atau karena parameter SL terlalu ketat sehingga tidak ada trade yang lolos RR minimum?

Jawaban berbeda memerlukan tindakan yang berbeda. Tanpa replay mode, analisis ini membutuhkan manual querying yang complex.

Untuk Beginner mode (`FR-UX-03`), replay mode juga bernilai edukatif: owner bisa melihat kembali "apa yang engine lakukan kemarin dan kenapa."

### Solusi yang diusulkan
Replay Mode adalah query interface ke Evidence Ledger yang menampilkan keputusan dalam urutan kronologis dengan context:
- Waktu: `decision_time`.
- Input yang tersedia: snapshot data, availability, kualitas data, Event Gate status.
- Keputusan yang dibuat: Research (`SIGNAL_CANDIDATE` / `ABSTAIN`), Event Gate (`CLEAR` / `WARNING` / `LOCKOUT`), Risk (`ALLOW` / `REDUCE` / `REJECT` / `HALT`).
- Alasan per keputusan: evidence items dari Research, trigger dari Event Gate, komponen yang menghasilkan REJECT dari Risk.
- Hasil aktual (dari SAKSI).

Format output bisa teks terstruktur di CLI untuk P0/P1, visual timeline di UI untuk P1.4.

### Kapan
Data sudah ada setelah P0-C. Interface CLI bisa dibuat di P1.3. Interface visual di P1.4.

### Risiko tanpa ini
Debugging keputusan engine yang tidak dimengerti owner harus dilakukan dengan manual SQL query ke SQLite. Ini barrier yang tinggi dan rawan salah interpretasi. Terutama untuk Beginner mode, kurangnya penjelasan tentang mengapa engine diam adalah friction yang besar.

---

## 14. Adaptive Cooldown per Instrumen

### Masalah
Setelah loss streak N berturut-turut pada instrumen yang sama, ada dua interpretasi yang sangat berbeda:
1. Loss streak karena bad luck dalam distribusi normal strategi.
2. Loss streak karena regime berubah dan strategi tidak lagi applicable.

Master rules sekarang hanya punya kill switch berbasis drawdown absolut. Tidak ada mekanisme untuk mendeteksi loss streak yang tidak biasa pada instrumen spesifik dan merespons secara lebih granular dari "stop semua" vs "lanjut semua."

### Dasar
Hati-hati dengan perhitungannya. Dengan win rate 45%, peluang 8 trade **tertentu** semuanya kalah adalah 0,55^8 ≈ 0,84%. Tetapi peluang muncul **minimal satu** rentetan 8 kalah di suatu titik jauh lebih besar: sekitar 16% dalam 50 trade, 31% dalam 100 trade, 53% dalam 200 trade, dan 85% dalam 500 trade (asumsi trade independen). Jadi rentetan seperti itu sering terjadi secara wajar, dan ambang harus memperhitungkan jumlah trade yang sudah berjalan.

Untuk trend following, rentetan kalah panjang memang bagian dari profilnya; cooldown berbasis streak berisiko memotong trade besar yang menjadi sumber expectancy. Cooldown adalah filter yang mengubah strategi, sehingga harus dipra-registrasi dan diuji seperti varian lain.

Tumpang tindih: drift monitor (`FR-SAKSI-15`) dan Strategy Health Monitor sudah menjadi tempat mekanisme penurunan status per strategi.

Ini berbeda dari Drawdown Fingerprint (ide #5) yang berbasis equity curve. Adaptive Cooldown berbasis streak pada instrumen spesifik — ini lebih targeted dan bisa bereaksi lebih cepat sebelum drawdown portfolio terasa.

### Solusi yang diusulkan
Per instrumen per strategi, engine melacak current loss streak. Kalau streak melewati threshold (misalnya 2× expected maximum streak dari win rate historis), instrumen tersebut masuk `COOLDOWN` selama N bar (dikonfigurasi). Selama cooldown:
- Price Recording tetap berjalan.
- Research Engine tidak menghasilkan sinyal baru untuk instrumen + strategi ini.
- Laporan SAKSI tetap berjalan untuk sinyal yang sudah aktif.

Setelah cooldown berakhir, engine melakukan satu run research untuk memeriksa apakah kondisi masih valid sebelum kembali ke mode normal.

Threshold harus dikalibrasi dari data SAKSI — bukan dari angka arbitrary. Ini juga harus masuk ke trial registry karena perubahan threshold adalah percobaan baru.

### Kapan
Implementasi di P1.3 bersama Drift Monitor. Kalibrasi threshold harus dari data P0-C.

### Risiko tanpa ini
Engine terus membuat sinyal pada instrumen yang sedang dalam regime yang sangat buruk untuk strategi tersebut, menghasilkan loss streak yang berlanjut sampai drawdown portfolio menyentuh kill switch. Adaptive cooldown memotong kerugian lebih awal dan memberikan waktu untuk diagnosis.

---

## 15. Broker Execution Quality Monitor (Extended)

### Masalah
`FR-BOT-23` sudah mensyaratkan rapor eksekusi: perbandingan fill nyata vs expectation SAKSI per provider. Tapi ini belum mencakup dimensi yang paling actionable untuk memperbaiki model biaya iteratif: **distribusi slippage per sesi, per order size, dan per order type**.

Rata-rata slippage 0.3 pip EURUSD adalah angka yang tidak berguna kalau pada order besar di sesi Asia slippage-nya 1.2 pip dan pada order kecil di sesi London overlap slippage-nya 0.1 pip. Model biaya yang menggunakan rata-rata akan secara sistematis underestimate cost di kondisi tertentu.

### Dasar
Fill quality di forex retail sangat bergantung pada kondisi likuiditas saat order dikirim. Penelitian tentang execution quality (Kissell, 2013) menunjukkan bahwa market impact adalah fungsi non-linear dari order size relative to typical volume, waktu dalam sesi, dan regime volatilitas. Untuk model biaya yang realistis, distribusi slippage lebih informatif dari rata-rata.

Ini langsung berkaitan dengan Simulation Assumption Validity (`SAV-02`, `SAV-03`): kalau slippage assumption konservatif tapi tidak sesuai distribusi aktual, ada kondisi yang understressed dan kondisi yang overstressed.

### Solusi yang diusulkan
Rapor eksekusi yang sudah ada di `FR-BOT-23` diperluas dengan:
- **Slippage distribution**: histogram slippage (dalam tick) per provider, dibagi per bucket: sesi (Asia/London/NY/Overlap), ukuran order (small/medium/large berdasarkan threshold yang dikonfigurasi), dan tipe order (market vs limit).
- **Fill rate per order type**: persentase limit order yang terisi vs expired/cancelled, per sesi dan instrumen.
- **Latency distribution**: P50/P95/P99 dari waktu antara order submission dan acknowledgement dari broker.
- **Requote rate**: persentase order yang mengalami requote atau reject oleh broker.

Output laporan ini langsung menjadi input untuk revisi model biaya (`FR-RISK-09`): kalau slippage di sesi Asia 3× lebih tinggi dari model, model biaya versi berikutnya bisa punya parameter `slippage_multiplier_by_session`.

### Kapan
Desain bersama P2-E1 (adapter Exness). Data baru tersedia setelah ada eksekusi nyata di demo account.

### Risiko tanpa ini
Model biaya tetap menggunakan asumsi flat yang tidak mencerminkan kondisi aktual. Expectancy SAKSI dan expectancy nyata akan diverge secara sistematis di kondisi tertentu tanpa ada mekanisme untuk mendeteksi dan memperbaikinya.

---

## 16. MT5 sebagai Jembatan Provider (Hybrid, Tidak Di-bundel)

### Masalah
AIGES butuh jalur eksekusi dan data ke broker, dan Exness adalah provider pertama. Membangun adapter broker dari nol (autentikasi, order, data tick, rekonsiliasi) besar dan berisiko. MetaTrader 5 sudah matang, dipakai Exness, dan kini punya MCP server bawaan dengan banyak tools (data, chart, akun, order) yang dapat dipakai sebagai jembatan.

### Dasar
MT5 menyediakan jalur resmi tanpa UI manual: installer `mt5setup.exe` mendukung mode otomatis `/auto` dengan `/path` untuk direktori kustom, dan terminal dapat dijalankan dengan `/portable` sehingga seluruh data tersimpan di folder instalasi, bukan AppData. MT5 juga mengekspos MCP server lokal (contoh `http://127.0.0.1:22346/mcp`) dengan Bearer token yang dibuat di pengaturan terminal. (Sumber: dokumentasi resmi MetaQuotes; semua detail ini sudah diverifikasi terhadap help MT5, bukan asumsi.)

### Solusi yang diusulkan (hybrid, tanpa bundling)
AIGES **tidak** mem-bundel `terminal64.exe` (menghindari soal redistribusi binary MetaQuotes dan agar update jadi urusan MetaQuotes):
1. Deteksi apakah MT5 sudah terpasang → jika ada, pakai yang itu.
2. Jika tidak ada, AIGES mengunduh `mt5setup.exe` dari sumber resmi lalu menjalankannya `/auto /path:"<folder di luar Program Files>"` (di luar Program Files agar mode portable tidak butuh admin tiap kali), lalu menjalankan `terminal64.exe /portable`.
3. Login broker dilakukan sekali di UI MT5, atau lewat UI AIGES yang menyimpan kredensial di OS credential store — AIGES tidak pernah menulis password broker sebagai teks biasa.
4. Token MCP diambil dari pengaturan/UI MT5 (dibuat sendiri), **bukan** dibaca dari memori proses. Scan memori proses lain ditolak: pola itu dikenali sebagai pencurian kredensial oleh antivirus/EDR dan rapuh antar-versi.

Pembatasan arsitektur yang wajib dijaga: MT5 adalah **client lokal, bukan backend AIGES**. Tools data/chart/akun boleh dipakai UI secara bebas. Tetapi tools yang memasang/mengubah/menutup order tidak boleh menjadi jalur otomasi yang melewati Event Gate, Risk Engine, dan token otorisasi (`FR-BOT-18`, aturan inti RULES Bab 5). Adapter MT5 berada di engine, bukan di aplikasi Tauri.

### Kapan
P2, dan hanya setelah PoC yang menjawab, bukan sebelum: (a) apakah MCP terminal dapat dipakai engine dengan aman — idempotensi order, konfirmasi status/fill, heartbeat, reconnect; (b) apakah kontrak tools MCP stabil antar-update MT5 (installer web selalu mengambil build terbaru, jadi versi bisa berubah di bawah AIGES); (c) apakah MT5 (aplikasi GUI) dapat hidup berdampingan dengan engine yang berjalan sebagai Windows Service tanpa sesi desktop; (d) apakah EULA MetaQuotes dan ketentuan Exness mengizinkan pola unduh-dan-install ini untuk perangkat lunak komersial. Semua ini `FR-BOT-18` dan P2-E2.

### Risiko tanpa ini
Adapter broker dibangun dari nol — lebih lama dan lebih rawan. Sebaliknya, mengerjakan jembatan MT5 tanpa PoC di atas berisiko menanamkan ketergantungan yang tidak teruji (idempotensi, stabilitas antar-versi) ke komponen yang nantinya memegang akun Exness nyata.

---

## Ringkasan Prioritas

| # | Ide | Fase Paling Tepat | Impact | Kompleksitas |
|---|-----|------------------|--------|--------------|
| 1 | Automatic Hypothesis Registry | Sebelum P0-B | Kritis | Rendah |
| 4 | Session Warm-up Period | P0-A bersamaan Market Clock | Tinggi | Rendah |
| 2 | Live Data Quality Score | P0-A bersamaan adapter pertama | Tinggi | Rendah |
| 9 | Partial Position Scaling (kontrak) | Sebelum P1.2 | Tinggi | Rendah (kontrak) |
| 3 | Signal Confidence Heatmap | P0-C/P0-D | Tinggi | Medium |
| 5 | Drawdown Fingerprint | P1.3 | Tinggi | Medium |
| 7 | Correlated Position Alert | P1.3 | Tinggi | Medium |
| 10 | Strategy Performance Attribution | P1.3 | Tinggi | Medium |
| 13 | Research Replay Mode | P1.3 (CLI), P1.4 (UI) | Tinggi | Medium |
| 6 | Provider Failover Logic | P1.1 | Medium | Medium |
| 12 | Cross-Strategy Interference Monitor | P1.2 | Medium | Rendah |
| 14 | Adaptive Cooldown | P1.3 | Medium | Medium |
| 11 | MT5 Bridge Health Dashboard | P2-E2 (wajib) | Kritis untuk bridge | Rendah |
| 8 | Order Timing Optimizer | P0-A (data), P2 (penggunaan) | Medium | Medium |
| 15 | Broker Execution Quality Monitor Extended | P2-E1 | Tinggi | Medium |
| 16 | MT5 sebagai Jembatan Provider (hybrid, tanpa bundling) | P2-E1/E2 (PoC dulu) | Tinggi | Tinggi |

**Tiga yang paling mendesak sebelum P0-B dimulai:**
1. **Ide #1** — Automatic Hypothesis Registry: mencegah multiple testing bias yang tidak terdeteksi sejak awal.
2. **Ide #4** — Session Warm-up Period: ukur dulu perilaku spread setelah reopen sejak hari pertama recording; fitur hanya dibuat bila hipotesisnya terbukti.
3. **Ide #2** — Live Data Quality Score: deteksi degradasi provider sebelum berdampak ke sinyal.

Semua ide di dokumen ini adalah masukan untuk pertimbangan owner. Tidak ada yang menjadi requirement sampai owner memutuskannya secara eksplisit dan dituangkan ke PRD dengan ID `FR-*` atau `NFR-*`.
