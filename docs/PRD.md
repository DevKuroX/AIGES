# Product Requirements Document (PRD) — AIGES

## Kontrol dokumen

| Atribut | Keterangan |
|---|---|
| Produk | AIGES |
| Versi | 0.12 |
| Status | **SOURCE OF TRUTH — BASELINE LOKAL BELUM TER-COMMIT v0.12 (P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE; CHANGES VIA CHANGE CONTROL)** |
| Tanggal konsolidasi awal | 15 Desember 2026 |
| Change control universal-market owner | 16 Desember 2026 |
| Dokumen arsitektur pasangan | [`ARCHITECTURE.md`](ARCHITECTURE.md) v0.11 |
| Roadmap pasangan | [`ROADMAP.md`](roadmap/ROADMAP.md) v1.7 |

### Status dan otoritas dokumen

Status: **SOURCE OF TRUTH — BASELINE LOKAL BELUM TER-COMMIT v0.12 (P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE; CHANGES VIA CHANGE CONTROL)**. Dokumen ini adalah satu-satunya PRD AIGES yang berlaku di working tree lokal dan merupakan kenaikan versi dari PRD v0.11 atas keputusan owner 16 Desember 2026. Pasangan arsitekturnya adalah `ARCHITECTURE.md` v0.11 dan roadmap `ROADMAP.md` v1.7, juga baseline lokal belum ter-commit; ketiganya belum menjadi baseline repository sampai owner mengizinkan commit/push. Dokumen konsep, PRD v0.4/v0.5/v0.6, architecture v0.3/v0.4/v0.5, perbandingan, dan laporan konsolidasi adalah riwayat/arsip/superseded, bukan source of truth. **Keputusan owner yang mengikat:** AIGES dibangun untuk analisis universal **forex, saham global tanpa batasan negara/bursa (IDX hanya salah satu bursa), dan crypto**; tidak ada pair/instrumen yang dikunci sebagai batas produk. Market Discovery mencari peluang dari pasar mana pun yang datanya tersedia dan layak diteliti; perbedaan antar-pasar adalah prioritas pekerjaan, bukan pengabaian. Baseline lokal ini **bukan** klaim semua pasar/provider sudah terimplementasi, Technical PASS, Simulation Assumption Validity, Statistical PASS, edge, atau profit telah terbukti. Bukti minimum P0 mengikuti model bertingkat pada Bab 5 dan FR-EVIDENCE-01 s.d. FR-EVIDENCE-04. Kenaikan versi dokumentasi ini juga bukan izin commit/push.

### Riwayat perubahan

Catatan perubahan v0.11 → v0.12 (16 Desember 2026, keputusan owner Kelompok 2): NFR bertahap `REQUIRED`/`PHASE_GATED`/`SCALE_TRIGGERED`/`VERIFIED`, satu pipeline kanonis, status ADR kanonis, dan batas Master/Beginner ditetapkan tanpa memperluas P0; lihat Bab 1.1, 7.7, 8, dan ARCHITECTURE ADR-027. Riwayat — catatan perubahan v0.10 → v0.11 (16 Desember 2026, keputusan owner): kontrak data universal ditetapkan—identitas instrumen kanonis vs listing/kontrak venue, observasi spesifik sumber, semantik harga, availability terpisah dari kualitas data, Market Profile berversi, raw/normalized/derived, koreksi berelasi, point-in-time, dan capability/limitations adapter eksplisit. Lihat Bab 7.1, Bab 9, dan ARCHITECTURE ADR-026. Riwayat — catatan perubahan v0.9 → v0.10 (16 Desember 2026, keputusan owner Kelompok 2): model kanonis `ResearchDecision`/`RiskDecision`/`EventDecision`, Event Gate universal per profil pasar/venue, dan `CandidateLifecycle` P1.2 ditetapkan; `ABSTAIN_WITH_CANDIDATE`, `QUALIFIED`, `TRIGGERED`, dan `CANCELLED` hanya pemetaan historis/konsep. Lihat Bab 7.2 dan ARCHITECTURE ADR-025. Riwayat — catatan perubahan v0.8 → v0.9 (16 Desember 2026, keputusan owner Kelompok 1): kepemilikan enam crate/worker/desktop, batas Manager P0, kontrak job/report, semantik timestamp/point-in-time, dan matriks traceability kanonis P0 ditetapkan; lihat Bab 7.8 dan ARCHITECTURE ADR-023/ADR-024. Riwayat — catatan perubahan v0.7 → v0.8 (16 Desember 2026, keputusan owner): bukti minimum P0 ditetapkan sebagai **P0 Universal Foundation — Tiered Evidence** melalui FR-EVIDENCE-01 s.d. FR-EVIDENCE-04 dan acceptance Bab 11.1 #9–#10. Tiga kelas pasar wajib jalur operasional nyata; satu adapter berdasarkan kualitas data menjalani pembuktian mendalam; dua kelas lain tidak wajib Statistical PASS/kedalaman SAKSI sama.

Catatan perubahan v0.1 → v0.2 (14 Desember 2026): (1) P0 dipangkas menjadi gerbang sempit pembuktian pertama saham IDX (P0-A s.d. P0-D) — sesi forex, Bot Research, Calibration Lab, partial TP/trailing, replay lab, dan sejumlah requirement operasional turun ke P1, NFR-07 naik ke P0, kontradiksi NFR-04/FR-RISK-14 diselaraskan; (2) kontrak simulator SAKSI dilengkapi secara matematis (Bab 7.3.1) dengan asumsi fill konservatif; (3) acceptance criteria dipisah menjadi Technical PASS dan Statistical PASS, dan kriteria promosi engine menjadi kontrak tertulis (Bab 11.3). Tidak ada scope baru; Reference Harvest Matrix tidak diubah.

Catatan perubahan v0.2 → v0.3 (14 Desember 2026): hanya tujuh titik audit lanjutan — (A) ABSTAIN dibedakan `ABSTAIN_WITH_CANDIDATE` vs `ABSTAIN_NO_SETUP` dengan field `null`/`not_applicable`; (B) kontrak portfolio simulation minimum SAKSI di P0-C; (C) sizing dibedakan `planned_risk`/`stressed_risk`/`actual_simulated_risk` terhadap risiko gap; (D) data cacat dipisah dari suspensi dan corporate action yang sah; (E) satu model order hipotetis entry zone (limit aktif sampai expiry) dan definisi latency; (F) metodologi statistik anti false discovery (penguncian pra-uji, resampling berkelompok, perlindungan multiple testing); (G) momentum sesi dipindah dari kelas event ke lapisan market condition. Tidak ada scope atau requirement baru; angka ambang dan master rules tetap menunggu keputusan pengguna di Bab 14; Reference Harvest Matrix tidak diubah.

Catatan perubahan v0.3 → v0.4 (14 Desember 2026): tiga fitur ditambahkan atas keputusan pengguna dengan batas tegas — Kalender Ekonomi relevan IDX sebagai sumber event detection P0 (kalender global P1), Berita P0 hanya metadata konteks di evidence ledger dan bukan input sinyal (analisis sentimen/reaksi P1 sebagai hipotesis yang diuji SAKSI), Top Mover IDX P0 sebagai scanner konteks pasar/kandidat universe dan bukan pemicu entry (top mover aset lain mengikuti tahap asetnya). Sumber data ketiganya belum dipilih dan masuk Open Decisions; aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan dapat dipakai. Reference Harvest Matrix tidak diubah.

Catatan perubahan v0.6 → v0.7 (16 Desember 2026, keputusan owner): cakupan produk menjadi analisis universal forex, saham global tanpa batasan negara/bursa, dan crypto; penguncian universe EURUSD/GBPUSD/USDJPY/XAUUSD, status crypto di luar scope, pembatasan saham ke IDX/lokal, penempatan Market Discovery/Top Mover hanya sebagai ekspansi P1, dan penundaan fondasi Bot Engine Manager/tim pasar hanya ke P1 **digantikan**. Empat instrumen lama tetap dicatat hanya sebagai sampel/contoh validasi yang sudah dikerjakan; IDX tetap contoh adapter bursa saham dan pekerjaan lama. Prioritas implementasi/penelitian ditentukan oleh ketersediaan pasar, alasan penelitian, kualitas data, biaya, peristiwa, kesiapan adapter, dan sumber daya—bukan penguncian cakupan dan bukan pengabaian pasar lain. Tiga keputusan dipisah: pemilihan instrumen, pemilihan peluang, dan keputusan transaksi setelah Event/Risk. Bot Engine Manager mengatur tim forex/saham/crypto dan petugas scanner/discovery, technical, fundamental, news/event, sentiment, serta evaluator di atas layanan bersama; pasar tutup mengubah jenis pekerjaan, crypto berjalan 24/7. Tidak ada klaim implementasi/PASS untuk pasar/provider yang belum dibuktikan.

Riwayat yang digantikan — catatan perubahan v0.5 → v0.6 (16 Desember 2026, change control pengguna): bukti pertama digeser dari saham IDX ke market global dengan universe tetap **EURUSD, GBPUSD, USDJPY, dan XAUUSD** (XAUUSD profil logam tersendiri); H4 menjadi konteks, H1 setup/trigger, long/short dan ABSTAIN sah. IDX tidak dibuang: parser, vertical slice, dan pekerjaan SAKSI IDX yang sudah ada menjadi adapter/ekspansi berikutnya (P1) dengan lot, ARA/ARB, fraksi harga, corporate action, suspensi, IHSG, dan Top Mover IDX pada tahapnya; status historis P0-A IDX lama tetap **belum PASS** dan tidak lagi menjadi blocker/gerbang pertama. ID requirement existing dipertahankan. Perubahan prioritas/isi yang eksplisit: `FR-DATA-03` P1→P0 (bar H4/H1 dari rekaman yang sama), `FR-RESEARCH-16` P0→P1 (Top Mover IDX mengikuti adapter IDX), `FR-EVENT-07` Deferred/P0-IDX→P1 (kalender IDX mengikuti adapter IDX), dan `FR-EVENT-08` P1→P0 (kalender/Event Gate global relevan per instrumen sejak bukti pertama). Requirement lain yang menyebut IDX/forex disesuaikan isinya ke kontrak global P0 atau adapter IDX P1 tanpa menghapus ID-nya. Angka master rules dan ambang Statistical PASS tidak diubah dan tetap menunggu keputusan pengguna.

## Daftar isi

- [Kontrol dokumen](#kontrol-dokumen)
- [1. Ringkasan Produk](#1-ringkasan-produk)
- [2. Pernyataan Masalah](#2-pernyataan-masalah)
- [3. Tujuan dan Ukuran Keberhasilan](#3-tujuan-dan-ukuran-keberhasilan)
- [4. Pengguna Sasaran](#4-pengguna-sasaran)
- [5. Ruang Lingkup dan Non-Goals](#5-ruang-lingkup-dan-non-goals)
- [6. Prinsip Produk](#6-prinsip-produk)
- [7. Kebutuhan Fungsional](#7-kebutuhan-fungsional)
- [8. Kebutuhan Non-Fungsional](#8-kebutuhan-non-fungsional)
- [9. Kebutuhan Data](#9-kebutuhan-data)
- [10. Integrasi](#10-integrasi)
- [11. Kriteria Penerimaan](#11-kriteria-penerimaan)
- [12. Risiko dan Batasan](#12-risiko-dan-batasan)
- [13. Tahapan Produk Berbasis Gerbang Bukti](#13-tahapan-produk-berbasis-gerbang-bukti)
- [14. Keputusan Terbuka](#14-keputusan-terbuka)
- [15. Konsolidasi Konflik dan Keputusan](#15-konsolidasi-konflik-dan-keputusan)
- [Lampiran A. Source Inventory dan Aturan Konsolidasi](#lampiran-a-source-inventory-dan-aturan-konsolidasi)
- [Lampiran B. Reference Harvest Matrix dan Kebijakan Warisan](#lampiran-b-reference-harvest-matrix-dan-kebijakan-warisan)


## 1. Ringkasan Produk

**AIGES** adalah workspace riset pasar personal yang independen — bukan kelanjutan repo ForexEngine lama dan bukan salinan PEARL. AIGES dibangun untuk analisis universal **forex, saham global tanpa batasan negara/bursa, dan crypto**, menggabungkan Market Discovery, pembacaan technical chart, fundamental, berita/peristiwa, sentimen sebagai hipotesis teruji, dan data aktual. Tidak ada pair, saham, bursa, negara, atau aset crypto tertentu yang dikunci sebagai batas produk. IDX adalah salah satu bursa saham; EURUSD, GBPUSD, USDJPY, dan XAUUSD hanya sampel/contoh validasi yang sudah dikerjakan. Eksekusi adalah lapisan terakhir, bukan pusat produk.

**SAKSI** adalah modul simulator dan evidence di dalam AIGES. SAKSI merekam harga berinterval, mengikuti hidup setiap sinyal bermetadata, dan menilai hasil sinyal dari pergerakan harga sesudah sinyal dibuat — tanpa entry nyata dan tanpa mempertaruhkan modal. SAKSI adalah hakim kualitas sinyal dan research engine: versi engine harus membuktikan dirinya di SAKSI sebelum boleh menyentuh modal.

Pembeda AIGES bukan jumlah pattern atau engine, melainkan integrasinya: analisis taktis, audit sinyal oleh simulator sebelum modal tersentuh, rules berjenjang yang tidak dapat dinegosiasi bot, dan satu workspace yang terkontrol.

### 1.1 Pipeline end-to-end AIGES

Pipeline kanonis AIGES adalah:

```text
Registry instrumen/listing/venue + Market Profile
  -> Data provider/Price Recorder
  -> Raw -> validasi/karantina -> normalized -> derived
  -> Availability pasar/venue + kualitas data
  -> Market Discovery dan prioritas penelitian beralasan
  -> Research Report
  -> ResearchDecision / ResearchSignal atau ABSTAIN
  -> EventDecision + RiskDecision
  -> Trade Proposal hipotetis/non-eksekusi (jalur mendalam P0)
  -> SAKSI + Evidence Ledger
  -> Evaluasi statistik dan promosi tahap
  -> Trade Proposal provider/akun (tahap eksekusi)
  -> Execution Order -> rekonsiliasi/outcome feedback
```

Worker/Bot Engine Manager foundation mengoordinasikan job pada pipeline ini; ia bukan tahap logika Research dan tidak mengambil alih kesimpulan Research atau mengubah Event/Risk. Diagram data, lima lapis Research, dan diagram modul adalah rincian pipeline yang sama, bukan pipeline alternatif. Manager lengkap/otomasi multi-agent adalah pendalaman P1; fondasi job/worker P0 mengikuti ADR-023/024.

Tiga keputusan wajib dipisah dan tidak boleh dilebur menjadi satu skor: **(1) pemilihan instrumen** menentukan apa yang layak diteliti; **(2) pemilihan peluang** menentukan apakah ada kandidat yang memenuhi hipotesis; **(3) keputusan transaksi** menentukan apakah kandidat boleh diteruskan setelah Event Gate dan Risk Engine. Prioritas penelitian bukan peringkat keamanan, peluang, atau keuntungan.

Urutan di atas adalah hubungan logis, bukan kewajiban bahwa semua komponen tersedia pada P0. Discovery menghasilkan prioritas, bukan sinyal. Research menghasilkan kandidat atau ABSTAIN. Event/Risk menilai kandidat tanpa mengubah identitas Research. SAKSI menilai kandidat lolos dan counterfactual sebelum modal nyata dipertimbangkan. Trade Proposal hipotetis P0 tidak terhubung ke akun/order; Trade Proposal provider/akun dan Execution Order hanya muncul setelah gerbang promosi. Pasar tutup mengubah jenis job, bukan memutus pipeline evidence.

| Komponen | Input utama | Output utama | Batas tanggung jawab | Fase |
|---|---|---|---|---|
| Market Discovery & Data Intelligence | Registry instrumen universal, data provider, kalender/berita, ketersediaan pasar, biaya, kualitas data | Daftar prioritas penelitian beralasan + data tervalidasi/karantina | Prioritas bukan sinyal; gerakan terbesar saja tidak cukup; yang tidak diprioritaskan tetap dicatat | Fondasi P0; cakupan adapter bertahap |
| Historical Market Repository | Data historis spesifik sumber beridentitas berlapis (bid/ask, trade/last, OHLC, volume/turnover, atau observasi relevan lain hanya bila disediakan), universe berversi, gap dan state pasar | Konteks historis dan dataset riset point-in-time sejauh dapat dibuktikan | Tidak mengarang timestamp ketersediaan historis | P0-A |
| Price Recorder | Feed/rekaman berinterval dan jadwal sesi | Rekaman harga, gap eksplisit, timestamp sumber/terima | Tidak mengisi gap dengan data karangan | P0-A |
| Tim pasar & Research Engine | Instrumen terpilih, data tervalidasi, regime, struktur, fundamental, konteks/event | Research Signal/ABSTAIN beserta bukti pendukung dan penentang | Tidak mengirim order; timeframe/hipotesis adalah konfigurasi teruji per pasar/instrumen | Fondasi P0; kedalaman adapter/strategi bertahap |
| Risk Management & Event Gate | Research Signal, master rules, market condition, kelas event, model biaya | ALLOW/REDUCE/REJECT/HALT, sizing hipotetis, ABSTAIN beralasan | Bot tidak dapat melonggarkan master rules | P0 untuk master rules/Event Gate global; token/kill switch tahap eksekusi |
| SAKSI | Research Signal, rekaman harga sesudah sinyal, kontrak simulator, model biaya | Hasil simulasi, MFE/MAE, status ambigu/unfilled, evidence | Tidak membuktikan edge pasar nyata hanya dari simulasi | P0-C |
| Research Evidence & Statistical Evaluation | Evidence ledger, hasil SAKSI, baseline, jendela uji terkunci | Expectancy, ketidakpastian, degradasi, keputusan bukti | Tidak memilih hasil sesudah melihat data uji | P0-D |
| Bot Engine Manager | Job, tim/petugas, ketersediaan pasar, prioritas, izin, heartbeat, lifecycle | Pembagian pekerjaan forex/saham/crypto dan layanan bersama | Mengatur pekerjaan; tidak melewati Event/Risk dan tidak memaksa sinyal | Fondasi kontrak/orchestration P0; otomasi operasional diperdalam bertahap |
| Provider/Account/Execution | Trade Proposal terotorisasi, kontrak provider, token Risk | Execution Order, fill, reconciliation, outcome aktual | Tidak tersedia di P0; provider tidak diasumsikan setara | P1/P2 sesuai gerbang |

### 1.2 Tiga objek keputusan yang wajib dipisah

**Kontrak objek keputusan:**

1. **Research Signal** — hasil analisis pasar, tidak terikat akun. Memuat instrumen, arah atau ABSTAIN, entry model/zone, invalidasi, SL/TP bila berkandidat, expiry, versi metode, dan snapshot bukti.
2. **Trade Proposal** — rencana transaksi untuk provider dan akun tertentu. Memuat equity, allocation cap, risk budget, biaya provider, ukuran posisi, margin, dan verdict Risk Gate. Satu Research Signal dapat menghasilkan proposal berbeda atau penolakan berbeda per akun.
3. **Execution Order** — perintah aktual ke provider/sekuritas setelah otorisasi. Memuat idempotency key, token, status ack/fill/reject/unknown, dan reconciliation.

ResearchSignal dan Trade Proposal hipotetis/non-eksekusi adalah objek pembuktian P0 sesuai Tiered Evidence. Trade Proposal provider/akun dan Execution Order adalah Deferred Capability tahap multi-account/execution; tidak ada Execution Order nyata pada P0.

## 2. Pernyataan Masalah

1. Sinyal trading umumnya dinilai dari klaim atau dari saldo setelah modal terlanjur dipakai. Tidak ada catatan yang dapat diaudit tentang apa yang sinyal itu hasilkan seandainya diikuti, lengkap dengan biaya realistis.
2. Aturan risiko sering tidak konsisten: ukuran posisi flat, batas rugi tidak tertulis, dan bot dapat melanggar batas yang seharusnya tidak dapat ditawar.
3. Timing dan event diabaikan. Sistem yang memaksa sinyal sepanjang waktu masuk di jam sepi, spread lebar, dan sekitar event high risk — kondisi ketika pattern apa pun tidak layak dieksekusi.
4. Kualitas research engine tidak terukur per versi, pattern, regime, dan sesi, sehingga engine yang memburuk tetap memegang modal dan perubahan strategi tidak dapat dibedakan dari keberuntungan.
5. Referensi yang ada (ForexEngine lama dan PEARL) tidak dapat diwarisi apa adanya: yang satu belum terverifikasi di kode dan belum terbukti profitable, yang lain adalah produk proprietary dengan klaim yang belum diaudit live serta praktik packaging/keamanan yang tidak boleh ditiru.

## 3. Tujuan dan Ukuran Keberhasilan

Tujuan AIGES adalah membangun kemampuan riset dan audit sinyal yang terbukti, tahap demi tahap, sebelum eksekusi modal nyata dipertimbangkan.

Keberhasilan tahap awal diukur dari **kualitas bukti**, bukan janji profit. Profitabilitas adalah hasil yang harus dibuktikan data; dokumen ini tidak menjanjikannya.

| Metrik | Definisi | Target tahap bukti pertama |
|---|---|---|
| Kelengkapan metadata sinyal | Persentase sinyal (termasuk ABSTAIN) dengan `signal_id`, timestamp, versi engine, jenis keputusan, dan snapshot bukti; field entry zone/SL/TP/trailing terisi untuk sinyal berkandidat dan `null`/`not_applicable` beralasan untuk `ABSTAIN_NO_SETUP` (FR-RESEARCH-07) | 100% |
| Rekonstruksi hasil SAKSI | Persentase sinyal selesai yang hasilnya (TP/SL/timeout/invalidated) dapat direkonstruksi dari rekaman harga dan metadata | 100% |
| Expectancy terukur | Expectancy dalam R setelah spread, komisi asumsi provider, swap bila melewati rollover, dan asumsi slippage, per instrumen, versi engine, pattern, regime, dan sesi | Terlaporkan untuk setiap versi engine; tidak ada target nilai yang dijanjikan |
| Kepatuhan master rules | Jumlah pelanggaran batas alokasi, risiko per trade, RR, dan batas rugi harian dalam simulasi | 0 pelanggaran |
| Kepatuhan Event Gate | Jumlah sinyal eksekutabel yang diterbitkan saat status lockout high risk | 0 |
| Integritas data | Persentase record harga/sinyal dengan identitas sumber, instrumen, sesi, dan timestamp lengkap; record cacat masuk karantina | 100% teridentifikasi atau terkarantina |
| Auditabilitas keputusan | Persentase keputusan yang dapat direkonstruksi dari evidence ledger tanpa informasi di luar ledger | 100% |

## 4. Pengguna Sasaran

Satu operator personal: pemilik proyek yang merancang, mengoperasikan, dan mengendalikan AIGES sendiri. AIGES bukan produk publik atau komersial (FE-52); tidak ada kebutuhan lisensi, trial, pricing, atau multi-user dalam scope dokumen ini.

Use case utama operator:

1. Melihat hasil Market Discovery universal dan alasan instrumen forex, saham global, atau crypto diprioritaskan atau tidak diprioritaskan.
2. Menjalankan research baseline dan melihat alasan Research Signal atau ABSTAIN.
3. Mengikuti hasil sinyal di SAKSI tanpa entry nyata.
4. Menilai kualitas engine berdasarkan bukti statistik, bukan klaim winrate.
5. Mengatur master rules dan melihat mengapa Risk Guard menolak atau mengurangi kandidat.
6. Pada tahap berikutnya, mengelola worker, provider, akun, Trade Proposal, dan eksekusi hanya setelah gerbang promosi lolos.

## 5. Ruang Lingkup dan Non-Goals

### 5.1 Ruang lingkup

- **Cakupan produk universal (keputusan owner):** analisis **forex, saham global tanpa batasan negara/bursa, dan crypto**. Tidak ada pair/instrumen tertentu yang dikunci. IDX hanya salah satu bursa saham; saham tidak dibatasi ke Indonesia/lokal.
- **Market Discovery universal:** sistem mencari instrumen yang layak diteliti dari pasar mana pun yang datanya tersedia, legal digunakan, cukup berkualitas, dan biayanya dapat dinilai. Discovery menghasilkan prioritas penelitian beralasan, bukan sinyal dan bukan perintah transaksi.
- **Prioritas bukan pengabaian:** urutan pekerjaan ditentukan oleh ketersediaan pasar, alasan penelitian, kualitas data, biaya, peristiwa, kesiapan adapter/provider, dan sumber daya. Pasar/instrumen yang tidak diprioritaskan tetap berada dalam cakupan, dicatat alasannya, dan dapat naik prioritas ketika kondisi berubah.
- **Sampel lama bukan batas:** EURUSD, GBPUSD, USDJPY, dan XAUUSD adalah sampel/contoh validasi yang sudah dikerjakan (XAUUSD profil logam tersendiri). Pekerjaan IDX lama adalah contoh fondasi adapter bursa saham. Keduanya tidak membatasi universe produk.
- **Bot Engine Manager dan tim pasar:** Manager mengatur tim forex, saham, dan crypto serta petugas scanner/discovery, technical, fundamental, news/event, sentiment, dan evaluator. Layanan data, kalender/berita, Market Profile, evidence, SAKSI, statistik, Event, dan Risk adalah layanan bersama agar tidak diduplikasi per tim.
- **Ketersediaan pasar:** pasar buka, tutup, libur, data bermasalah, dan baru dibuka kembali menghasilkan jenis pekerjaan berbeda. Pasar tutup beralih ke evaluasi historis, berita/kalender, dan persiapan sesi berikut; crypto dipantau 24/7 sesuai ketersediaan venue/provider.
- **Tiga keputusan terpisah:** pemilihan instrumen, pemilihan peluang, dan keputusan transaksi setelah Event/Risk tidak boleh digabung menjadi satu nilai peringkat.
- SAKSI menilai seluruh sinyal termasuk ABSTAIN dan kandidat yang ditolak Event/Risk.
- Master rules, Market Clock, dan Event Gate berlaku per pasar/instrumen/venue dengan market condition sebagai lapisan terpisah.
- Kalender dan berita relevan per pasar/instrumen; berita metadata adalah konteks, sedangkan sentimen/reaksi berita hanya menjadi input sinyal setelah terbukti menambah nilai out-of-sample.
- Top Mover adalah salah satu masukan Market Discovery, bukan pemicu entry dan bukan satu-satunya alasan prioritas; peringkat gerakan tidak boleh dipakai mengejar harga.
- Kesiapan adapter/data/provider per pasar dibuktikan bertahap. Urutan implementasi berdasarkan kesiapan bukan penguncian cakupan dan bukan klaim pasar lain sudah terimplementasi/PASS.
- **P0 Universal Foundation — Tiered Evidence (keputusan owner 16 Desember 2026):** kontrak inti yang sama wajib dibuktikan melalui jalur operasional nyata pada forex, saham, dan crypto, tanpa menyamakan karakteristik pasar dan tanpa membuat tiga sistem terpisah. Setiap kelas wajib membuktikan registry instrumen nyata dan metadata benar, data nyata dari adapter (bukan fixture kosong), availability pasar/data, Discovery beralasan, Research Report bersumber dan berbukti, Event Gate serta Risk Engine sesuai karakteristik pasar, dan evidence yang dapat ditelusuri. Satu adapter dipilih berdasarkan kualitas data sebagai jalur pembuktian mendalam; dua adapter lain wajib membuktikan alur operasional data sampai evidence, tetapi tidak wajib Statistical PASS atau kedalaman SAKSI yang sama. Strategi dan kedalaman analisis antar-kelas tidak harus identik, dan P0 tidak menjadi tiga implementasi penuh/setara.
- Eksekusi hanya tahap akhir setelah gerbang bukti lolos (Bab 13).

### 5.2 Peta kapabilitas konsep terhadap fase

| Kapabilitas konsep | Status konsolidasi | Fase/batas |
|---|---|---|
| Lima lapisan Research Engine | Proposed Design | Struktur research; hipotesis/timeframe terspesifikasi per pasar/instrumen |
| Historical Market Repository dan Price Recorder | Confirmed Decision | P0-A |
| Market Profile per instrumen | Proposed Design | Metadata instrumen; tidak menjadi skor kelayakan tak terkalibrasi |
| Research Signal lifecycle | Confirmed Decision dengan pemetaan istilah | P0 metadata/keputusan; lifecycle hidup lengkap P1 |
| Shadow Evaluation | Confirmed Decision sebagai SAKSI | P0-C |
| Signal Intelligence Scorecard | Proposed Design | Tampilan evidence SAKSI; wajib sampel, periode, biaya, ketidakpastian |
| Strategy Health Monitor | Proposed Design | Terikat drift/karantina/promosi; operasional penuh P1 |
| Cross-Market Intelligence | Confirmed Decision sebagai konteks bersama | Hubungan forex/saham/crypto dicatat; penggunaan sebagai syarat sinyal tetap hipotesis berversi yang diuji |
| Portfolio Risk Aggregator | Deferred Capability sebagian | Portfolio simulation minimum P0-C; lintas akun/provider P1/P2 |
| Bot Engine Manager, tim pasar, petugas spesialis | Confirmed Decision | Fondasi kontrak, registry job, format laporan, dan prioritas sejak P0; kedalaman otomasi/adapter bertahap; Executor tahap eksekusi |
| Trade Proposal dan Execution Order | Trade Proposal hipotetis/non-eksekusi adalah bagian jalur mendalam P0; Execution Order Deferred Capability | Proposal P0 hanya untuk evaluasi Event/Risk dan SAKSI, tanpa akun/order nyata; proposal per provider/akun dan Execution Order tahap eksekusi |
| Enam area workspace | Proposed Design | Kandidat information architecture; frontend belum final |
| Crypto | Confirmed Decision dalam cakupan universal | Dipantau 24/7 bila venue/data layak; kesiapan adapter/provider dibuktikan bertahap |

### 5.3 Non-goals

- Bukan kelanjutan repo ForexEngine lama; status dan label proyek lama bukan milestone AIGES.
- Bukan salinan PEARL: kode, profile, parameter, dan aset proprietary PEARL tidak disalin; konsep yang diambil dibangun ulang secara orisinal.
- Mengunci AIGES ke pair/instrumen, negara, bursa, atau kelas pasar tertentu bertentangan dengan keputusan owner universal; prioritas implementasi tidak boleh disamakan dengan batas cakupan.
- Aturan/endpoint prop firm di luar scope (FE-50, PE-42 Reject).
- Dynamic Kelly sebagai otoritas sizing ditolak (PE-17 Reject); reinforcement learning ditolak (PE-16 Reject).
- Tidak mengarang data ketika provider gagal; kegagalan data menghasilkan status eksplisit dan NO_TRADE/ABSTAIN, bukan nilai pengganti diam-diam.
- Tidak menganggap semua instrumen berkarakteristik sama; setiap instrumen/venue memiliki Market Profile, kalender, sesi/ketersediaan, arah posisi, likuiditas, dan model biaya sendiri.
- Tidak ada eksekusi live sebelum gerbang bukti Bab 11 dan Bab 13 lolos.
- Jumlah engine/profile bukan ukuran kualitas (PE-06, PE-51 Reject).

## 6. Prinsip Produk

1. **Research-first, risk-first, evidence-driven** (FE-01 Adopt). Riset mencari peluang, Risk Guard memegang veto, eksekusi hanya menjalankan otorisasi.
2. **HOLD/ABSTAIN adalah keputusan sah** (FE-02 Adopt) dan ikut dinilai SAKSI.
3. **Pemisahan otoritas Research / Risk / Execution** (FE-03 Adopt); sinyal bukan perintah order.
4. **Risk Guard berhak veto** (FE-04 Adopt) di bawah master rules pengguna.
5. **Momentum dan timing di atas frekuensi.** AIGES bukan trading brutal 24/7; diam di jam dan kondisi yang salah adalah perilaku yang benar.
6. **Master rules tidak dapat dinegosiasi bot.** Rules per bot berada di bawah master rules.
7. **Bukti sebelum modal.** Versi engine membuktikan kualitasnya di SAKSI sebelum alokasi modal dipertimbangkan.
8. **Personal first** (FE-52 Adopt); cakupan pasar universal tetap dapat diaudit satu operator melalui prioritas, registry, dan bukti per adapter.
9. **Prioritas bukan pengabaian.** Pasar yang sedang tidak diprioritaskan atau tutup tetap menjadi tanggung jawab AIGES dengan jenis pekerjaan yang sesuai.
9. **Discovery bukan sinyal.** Instrumen aktif bergerak belum tentu menarik diteliti, dan instrumen menarik diteliti belum tentu mempunyai peluang atau layak ditransaksikan.

## 7. Kebutuhan Fungsional

Setiap requirement memiliki ID, prioritas (P0 = fondasi universal dengan bukti bertingkat tiga kelas pasar dan satu adapter mendalam, P1 = pendalaman cakupan adapter/operasional/kalibrasi, P2 = eksekusi/platform lanjutan), pernyataan yang dapat diuji, cara verifikasi, dan sumbernya. Prioritas fase tidak mengubah cakupan universal. Sumber berupa ID matriks (FE-/PE-) hanya untuk item Adopt/Adapt; sumber "Pengguna" berarti keputusan atau gagasan pengguna dalam rangkuman gagasan. Prioritas PRD v0.4 dapat berbeda dari prioritas matriks: matriks menilai nilai warisan, PRD menilai urutan pembuktian.

P0 membuktikan fondasi universal tanpa mengklaim semua pasar sudah siap dan tanpa tiga implementasi penuh/setara: **jalur operasional nyata forex, saham, dan crypto membuktikan kontrak inti yang sama, sedangkan satu adapter terpilih berdasarkan kualitas data menjalani pembuktian mendalam sampai SAKSI dan evaluasi statistik**. Sampel lama boleh dipakai sebagai contoh validasi, tetapi bukan universe terkunci atau pengganti jalur nyata kelas pasar. P0 dipecah menjadi empat sub-gerbang berurutan; sub-gerbang berikutnya tidak dibuka sebelum bukti sub-gerbang sebelumnya tercatat:

| Sub-gerbang | Yang dibuktikan | Requirement utama/dependensi yang relevan (kepemilikan utama kanonis: Bab 7.8) |
|---|---|---|
| P0-A Data, registry & integritas universal | Registry dan data nyata satu jalur operasional pada masing-masing forex, saham, dan crypto; Market Profile, availability, biaya relevan, timestamp UTC, gap dan provenance dapat diaudit; adapter mendalam dipilih berdasarkan kualitas data | FR-EVIDENCE-01, FR-EVIDENCE-02, FR-DATA-01 s.d. FR-DATA-06, FR-DATA-09, FR-RESEARCH-01, FR-RESEARCH-02, FR-EVENT-01, FR-EVENT-07, FR-EVENT-08, NFR-01, NFR-02, NFR-04, NFR-07 |
| P0-B Discovery, tim & research baseline | Tiga kelas pasar menghasilkan Discovery beralasan, Research Report bersumber/berbukti, serta evaluasi Event/Risk sesuai karakteristiknya; adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis | FR-EVIDENCE-01 s.d. FR-EVIDENCE-03, FR-RESEARCH-01 s.d. FR-RESEARCH-10, FR-RESEARCH-16, FR-RESEARCH-17, FR-BOT-01, FR-BOT-02, FR-BOT-04, FR-BOT-05, FR-RISK-01 s.d. FR-RISK-06, FR-RISK-09, FR-EVENT-01 s.d. FR-EVENT-03, FR-EVENT-05, FR-EVENT-07, FR-EVENT-08 |
| P0-C SAKSI & rekonstruksi hasil | Jalur mendalam dinilai kontrak simulator Bab 7.3.1 termasuk Pre-Signal Observation Snapshot, MFE/MAE, dan expectancy setelah biaya; dua kelas lain membuktikan evidence operasional tanpa kewajiban kedalaman SAKSI sama | FR-EVIDENCE-01, FR-EVIDENCE-03, FR-EVIDENCE-04, FR-SAKSI-01 s.d. FR-SAKSI-07, NFR-05 |
| P0-D Evaluasi statistik & bukti kualitas | Adapter mendalam dinilai out-of-sample terhadap baseline dengan batas sampel/asumsi simulasi eksplisit; dua kelas lain tidak wajib Statistical PASS pada P0 | FR-EVIDENCE-03, FR-EVIDENCE-04, FR-SAKSI-08 dan Statistical PASS Bab 11.2 |

P1 memperdalam jumlah/kualitas adapter, otomasi Bot Engine Manager, Calibration Lab, dan operasional; P2 menangani eksekusi. Pendalaman bertahap tidak boleh ditafsirkan sebagai penguncian pair/pasar atau pengabaian pasar yang adapter-nya belum siap.

### 7.0 FR-EVIDENCE — Bukti minimum P0 bertingkat

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-EVIDENCE-01 | P0 | Kontrak inti yang sama dibuktikan melalui satu jalur operasional nyata pada masing-masing kelas forex, saham, dan crypto. Setiap jalur wajib memiliki instrumen nyata terdaftar dengan metadata benar, data nyata dari adapter (bukan fixture kosong), availability pasar/data, Discovery yang menghasilkan prioritas penelitian beralasan, Research Report beserta sumber dan bukti pendukung/penentang, evaluasi Event Gate dan Risk Engine sesuai karakteristik pasar, serta evidence yang dapat ditelusuri dari data sampai keputusan. Strategi dan kedalaman analisis tidak harus identik. | Laporan bukti P0 per kelas menautkan registry, dataset/adapter, availability, prioritas/non-prioritas, Research Report, verdict Event/Risk, dan evidence record yang sama; jalur yang hanya mendaftarkan instrumen atau mengambil harga dinyatakan belum memenuhi requirement. | Keputusan owner 16 Des 2026 |
| FR-EVIDENCE-02 | P0 | Kontrak universal merepresentasikan perbedaan karakteristik pasar melalui profil/adapter khusus kelas pasar, bukan menyamakan aturan dan bukan membuat tiga sistem terpisah. Contoh minimum yang harus dapat direpresentasikan: sesi dan spread bid/ask forex; bursa, jam perdagangan, corporate action, dan likuiditas saham; perdagangan berkelanjutan serta biaya/likuiditas crypto. Identitas membedakan kelas pasar, instrumen kanonis, listing/kontrak venue, venue, provider, simbol provider, mata uang harga/penyelesaian, dan identitas eksternal; observasi serta semantik harga spesifik sumber; availability pasar/venue terpisah dari kualitas data. | Uji kontrak menunjukkan field dan aturan khusus tiap kelas tersimpan/dievaluasi melalui profil/adapter masing-masing, sementara identitas, provenance, discovery, report, Event/Risk verdict, dan evidence memakai kontrak inti bersama. Underlying sama pada listing/venue berbeda tidak digabung sebagai harga/likuiditas/instrumen yang identik; capability dan keterbatasan adapter dinyatakan eksplisit. | Keputusan owner 16 Des 2026 |
| FR-EVIDENCE-03 | P0 | Satu adapter dipilih sebagai jalur pembuktian mendalam berdasarkan hasil pemeriksaan kualitas data dan alasan penelitian, bukan kemudahan implementasi semata dan bukan batas produk. Jalur tersebut wajib mencapai ResearchSignal beserta siklus evaluasinya, Pre-Signal Observation Snapshot, Trade Proposal hipotetis/non-eksekusi beserta evaluasi Event/Risk, pencatatan SAKSI, MFE/MAE, expectancy setelah biaya, metrik relevan, dan evaluasi statistik dengan batas sampel serta asumsi simulasi dinyatakan eksplisit. | Catatan pemilihan adapter memuat bukti kualitas data dan alasan penelitian; laporan jalur mendalam menautkan signal, snapshot, proposal, verdict Event/Risk, hasil SAKSI, MFE/MAE, expectancy setelah biaya, dan laporan statistik beserta batas sampel/asumsinya. | Keputusan owner 16 Des 2026 |
| FR-EVIDENCE-04 | P0 | Dua adapter/kelas pasar di luar jalur mendalam wajib membuktikan alur operasional universal dari data nyata sampai evidence sesuai FR-EVIDENCE-01. Keduanya tidak wajib mencapai Statistical PASS atau kedalaman evaluasi SAKSI yang sama dengan adapter mendalam pada P0, dan ketiadaan kedalaman tersebut tidak boleh dilaporkan sebagai kegagalan Statistical PASS maupun sebagai bukti edge. | Exit P0 membedakan status bukti operasional tiga kelas dari status mendalam/statistik adapter utama; laporan dua kelas lain menunjukkan alur data sampai evidence dan secara eksplisit menyatakan batas kedalaman yang belum dibuktikan. | Keputusan owner 16 Des 2026 |

### 7.1 FR-DATA — Data dan integritas

**Kontrak data universal (keputusan owner 16 Desember 2026; ARCHITECTURE Bab 5–6 dan ADR-026).** Identitas tidak bergantung pada simbol saja: kelas pasar, `canonical_instrument_id`, instrumen kanonis, listing/kontrak venue, venue, provider, simbol asli provider, mata uang harga, mata uang penyelesaian bila berlaku, serta identitas eksternal seperti ISIN atau identitas aset crypto dibedakan. Satu perusahaan dapat memiliki beberapa listing dan satu aset crypto dapat diperdagangkan di banyak venue; underlying yang sama tidak berarti harga, likuiditas, atau instrumen perdagangan identik.

Observasi bersifat spesifik sumber: bid/ask hanya bila disediakan; trade/last; OHLC dengan periode dan basis harga; volume/turnover dengan satuan dan definisi; order book dengan kedalaman dan timestamp; funding/open interest hanya untuk instrumen relevan; corporate action, suspensi, dan perubahan kontrak sebagai peristiwa. Nilai yang tidak tersedia tidak diestimasi seolah data asli. `null` berarti belum tersedia/belum diketahui; `not_applicable` berarti memang tidak berlaku dan wajib beralasan. Jenis harga—bid, ask, mid, last, open, high, low, close, adjusted close, dan reference price—tidak dipertukarkan tanpa transformasi tertulis; close dan mid tidak otomatis menjadi harga fill SAKSI.

Availability pasar/venue (`OPEN`, `CLOSED`, `HOLIDAY`, `HALT/SUSPENDED`, `MAINTENANCE`, `REOPENING`) adalah dimensi terpisah dari kualitas/ketersediaan data (`FRESH`, `DELAYED`, `STALE`, `GAP`, `INVALID`, `QUARANTINED`, `PROVIDER_UNAVAILABLE`). Market Profile berversi dengan `valid_from`/`valid_to` dan waktu pencatatan; simulasi historis memakai profil yang berlaku saat kejadian. Raw immutable, normalized merujuk raw/provider/versi adapter/timestamp, derived merujuk input dan versi algoritma; koreksi provider adalah record baru berelasi dengan record lama. Keputusan historis hanya memakai data yang benar-benar tersedia pada `decision_time`, dengan waktu kejadian/pengukuran, publikasi sumber, diterima, tersedia, dan keputusan dibedakan untuk mencegah look-ahead pada berita, kalender, corporate action, dan koreksi. Adapter wajib menyatakan capability dan keterbatasannya; tidak semua jenis data wajib tersedia pada setiap adapter P0, tetapi kekurangan tidak boleh ditutup asumsi tersembunyi.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-DATA-01 | P0 | Sistem menyimpan data historis spesifik sumber per listing/kontrak venue yang terdaftar/diprioritaskan—bid/ask, trade/last, OHLC, volume/turnover, order book, funding/open interest, atau peristiwa instrumen/venue hanya bila relevan dan disediakan—beserta identitas berlapis, provider/venue, timestamp UTC, availability/kualitas data, dan rentang waktu; data tanpa identitas sumber ditolak masuk riset. Adapter menyatakan capability/keterbatasan dan tidak mengarang observasi yang tidak disediakan. | Impor data tanpa identitas sumber menghasilkan penolakan tercatat; sampel tersimpan dapat ditelusuri ke raw/provider/versi adapter; field tak tersedia berstatus `null` atau `not_applicable` beralasan; dataset mid-only/close-only ditandai tidak cukup untuk klaim fill/hasil setelah biaya tanpa kontrak transformasi dan asumsi eksplisit. | PE-22, keputusan owner 16 Des 2026 |
| FR-DATA-02 | P0 | Sistem merekam observasi berinterval untuk listing/kontrak yang diprioritaskan mengikuti availability pasar/venue (sesi forex, jam bursa saham global, crypto 24/7 bila venue/data layak), dengan semantik harga, timestamp kejadian/publikasi/diterima/tersedia, dan kualitas data eksplisit. | Rekaman jendela yang dinyatakan eksplisit lengkap tanpa celah tak terjelaskan; `CLOSED`/`HOLIDAY`/`HALT/SUSPENDED`/`MAINTENANCE`/`REOPENING` tidak dicatat sebagai data cacat, sedangkan data hilang saat pasar terbuka menjadi `GAP`/`PROVIDER_UNAVAILABLE` eksplisit, bukan bukti pasar tutup. | PE-23, Pengguna |
| FR-DATA-03 | P0 | Bar multi-timeframe dibangun dari rekaman yang sama dengan periode, basis harga, batas kalender/sesi/rollover/venue, alignment UTC, satuan/definisi volume-turnover, dan versi algoritma yang eksplisit; pilihan timeframe adalah konfigurasi hipotesis per pasar/instrumen, bukan aturan universal yang dikunci. OHLC tidak dikarang dari satu harga dan volume tidak dikarang dari turnover. | Bar interval besar hasil agregasi sama dengan agregasi manual dari input yang sama pada sampel uji; derived bar menautkan input dan versi algoritma; komponen yang tidak tersedia tetap `null`/`not_applicable` beralasan. | PE-21 |
| FR-DATA-04 | P0 | Identitas record dibedakan dua jenis. Record market data wajib membawa kelas pasar, `canonical_instrument_id`, listing/kontrak venue, venue, provider, simbol provider, mata uang harga dan penyelesaian bila berlaku, identitas eksternal bila relevan, jenis observasi/harga, serta timestamp kejadian/publikasi/diterima/tersedia—tanpa identitas akun. Record account/order (tahap eksekusi) wajib membawa tambahan provider/sekuritas, `account_id`, mata uang akun, dan environment. Record yang kehilangan identitas wajib jenisnya dikarantina. | Record market data uji tanpa identitas berlapis/timestamp wajib dan record account uji tanpa `account_id` masuk karantina beralasan; listing underlying sama pada venue berbeda tetap terpisah; record market data tanpa akun tidak dikarantina; tidak ada record cacat di dataset riset. | FE-12, FE-37, keputusan owner 16 Des 2026 |
| FR-DATA-05 | P0 | Validasi data fail-closed mengikuti jenis observasi dan capability adapter: bila quote bid/ask disediakan, crossed/locked quote dan spread tidak masuk akal ditolak; timestamp/semantik harga/satuan tidak valid, data stale untuk klaim yang membutuhkannya, dan nilai tidak masuk akal memicu penolakan, karantina, atau NO_TRADE sesuai kontrak. Ketiadaan bid/ask tidak otomatis invalid bila sumber memang tidak menyediakannya, tetapi membatasi klaim fill/biaya. | Injeksi data stale, bid≥ask, semantik harga tertukar, dan satuan volume/turnover tak dikenal menghasilkan penolakan/karantina/NO_TRADE tercatat; adapter tanpa bid/ask menyatakan keterbatasan tanpa mengarang quote. | FE-13 |
| FR-DATA-06 | P0 | Availability dan kualitas data adalah dua dimensi independen. Availability: `OPEN`, `CLOSED`, `HOLIDAY`, `HALT/SUSPENDED`, `MAINTENANCE`, `REOPENING`. Kualitas/ketersediaan data: `FRESH`, `DELAYED`, `STALE`, `GAP`, `INVALID`, `QUARANTINED`, `PROVIDER_UNAVAILABLE`. Data invalid dikarantina beralasan, bukan dihapus/diperbaiki diam-diam; state pasar sah bukan data buruk; suspensi, corporate action, dan perubahan kontrak terverifikasi adalah peristiwa sah; adjusted/unadjusted dan reference price dilabeli terpisah; informasi peristiwa tidak lengkap berstatus tidak terverifikasi. Koreksi menjadi record baru berelasi dengan record lama. | Record cacat muncul di karantina; pasar tutup tidak menjadi `INVALID`; data hilang saat pasar terbuka tidak menjadi `CLOSED`; suspensi/corporate action/perubahan kontrak tetap tersedia untuk rekonstruksi; koreksi tidak menimpa raw/normalized lama dan riwayatnya dapat ditelusuri. | FE-08, keputusan owner 16 Des 2026 |
| FR-DATA-07 | P1 | State, journal, dan audit lokal disimpan append-only untuk evidence; koreksi dilakukan sebagai record baru yang merujuk record lama. *(Batas P0/P1: append-only evidence ledger untuk sinyal dan hasil SAKSI sudah wajib pada P0 melalui FR-SAKSI-06 dan NFR-05; FR-DATA-07 memperluas disiplin append-only ke seluruh state operasional dan journal tahap P1.)* | Percobaan mengubah record evidence lama terdeteksi/ditolak; riwayat koreksi dapat ditelusuri. | FE-49, PE-03 |
| FR-DATA-08 | P1 | Laboratorium riset offline dapat memutar ulang (replay) data dan keputusan dengan semantics yang sama seperti runtime; perbedaan hasil replay dilaporkan, bukan disembunyikan. *(Batas P0/P1: rekonstruksi deterministik hasil sinyal SAKSI dari ledger sudah wajib pada P0-C melalui Bab 7.3.1 poin 13 dan Bab 11.1 #7; FR-DATA-08 adalah laboratorium replay penuh lintas komponen runtime P1.)* | Replay satu hari sesi menghasilkan keputusan yang sama, atau selisihnya terlaporkan per sinyal. | FE-47 |

| FR-DATA-09 | P0 *(Opsional — bukan blocker P0-A/P0-B)* | Berita dicatat hanya sebagai metadata konteks: headline, sumber, waktu kejadian/publikasi/diterima/tersedia, dan instrumen/listing terkait, tersimpan di evidence ledger sebagai konteks event/shock. Berita bukan input sinyal pada P0 dan **bukan blocker P0-A/P0-B**: headline, label sentimen pihak ketiga, dan opini analis tidak boleh memicu, mengarahkan, atau mengubah kandidat sinyal, entry, SL, atau TP. Sumber data berita belum dipilih (Bab 14). | Sinyal uji yang hanya didukung headline berita tanpa pattern terspesifikasi tidak diterbitkan; bila sumber berita tersedia, metadata di ledger memuat identitas dan timestamp lengkap tanpa memengaruhi keputusan sinyal; berita yang baru tersedia sesudah `decision_time` tidak dipakai untuk keputusan historis tersebut. | Pengguna |

### 7.2 FR-RESEARCH — Research engine dan sinyal

**Proposed Design — lima lapisan Research Engine.** Dokumen konsep mengusulkan urutan analisis berikut. Urutan ini dipertahankan sebagai struktur konseptual, tetapi tidak mengubah requirement P0 dan tidak mengizinkan voting indikator:

1. **Market Regime** — trending/ranging, volatilitas, risk-on/risk-off, momentum, kondisi abnormal.
2. **Market Structure** — swing, support/resistance, breakout/retest, supply/demand, liquidity area.
3. **Technical & Momentum** — fitur teknikal seperti moving average, RSI, MACD, ATR, volume, VWAP, dan divergence hanya sebagai bukti untuk hipotesis terspesifikasi.
4. **Context & Event** — kalender relevan per pasar/instrumen, ketersediaan pasar, hubungan lintas pasar, spread/biaya, likuiditas, karakter provider, serta corporate action/suspensi/indeks bursa bila relevan.
5. **Setup & Decision** — kandidat setup, entry zone, invalidasi, target/stop, estimasi biaya, dan keputusan LONG/SHORT/WAIT/ABSTAIN sesuai aset dan fase.

Research Engine tidak disederhanakan menjadi kumpulan indikator. Indikator yang mengukur fenomena sama tidak dihitung sebagai bukti independen. Pattern tetap harus memenuhi FR-RESEARCH-05.

**Pemisahan Keputusan Research, Risk, dan Event (keputusan owner 16 Desember 2026; ARCHITECTURE ADR-025).** Research Engine, Risk Guard, dan Event Gate memiliki tanggung jawab terpisah dan masing-masing menghasilkan objek keputusannya sendiri agar kandidat penelitian yang ditolak risiko/event tidak kehilangan identitas penelitiannya:

- **Research Decision:** `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`. (Kandidat mencakup keputusan masuk langsung vs menunggu level limit terbatas pada kontrak P0, expiry, invalidation, net TP estimasi setelah biaya, serta bukti pendukung & penentang.)
- **Risk Decision (2 tingkat — Tier-1 Screening & Tier-2 Portfolio):** `ALLOW`, `REDUCE`, `REJECT`, `HALT`. (Tier-1 menyaring kandidat sebelum simulasi; Tier-2 mengevaluasi konsekuensi terhadap seluruh portofolio & posisi terbuka—keduanya tidak saling menggantikan.)
- **Event Decision:** `CLEAR`, `WARNING`, `LOCKOUT`, dinilai menurut profil pasar/venue: forex (sesi, rollover, kalender mata uang), saham (jam bursa, libur, suspensi, corporate action), dan crypto (availability venue, pemeliharaan, gangguan data, peristiwa relevan). Provider/sumber yang belum tersedia dicatat eksplisit; fail-closed mengikuti kontrak dan jenis keputusan terkait, sehingga ketiadaan informasi tidak otomatis berarti `LOCKOUT`—kondisi yang mengharuskan penguncian dibedakan dari `WARNING` atau `ABSTAIN_INSUFFICIENT_DATA` karena data tidak memadai.
- **Candidate Lifecycle (terpisah dari 3 keputusan di atas — tetap P1.2):** perkembangan perjalanan kandidat (`WATCHLIST → CANDIDATE → CONFIRMED → ARMED → ACTIVE → WEAKENED → INVALIDATED / EXPIRED / CLOSED`), tidak pernah digabung ke dalam satu enum bersama `ResearchDecision`, `RiskDecision`, atau `EventDecision`. Penetapan istilahnya tidak memajukan implementasi lifecycle dari P1.2.

Istilah historis `ABSTAIN_WITH_CANDIDATE` bukan nilai aktif dan hanya dipetakan sebagai `ResearchDecision::SIGNAL_CANDIDATE` + (`RiskDecision::REJECT`/`HALT` atau `EventDecision::LOCKOUT`); kandidat asli tidak diubah menjadi ABSTAIN Research, sehingga seluruh metadata kandidat utuh untuk evaluasi counterfactual SAKSI. Pemetaan konsep lifecycle: `QUALIFIED` → `CONFIRMED`; `TRIGGERED` adalah peristiwa transisi menuju `ACTIVE`, bukan status; `CANCELLED` → `CLOSED` dengan `close_reason=CANCELLED`. `CLOSED` sendiri tidak membuktikan posisi nyata tertutup; penutupan simulasi dan posisi nyata dibedakan melalui konteks serta evidence. Lifecycle hanya status kandidat, sedangkan Research, Risk, dan Event masing-masing mempertahankan identitas, waktu, dan riwayat keputusannya.

**Market Profile sebagai konteks bersama (berversi & effective-dated).** Market Profile per listing/kontrak venue mencakup tick/pip, lot/contract size, jam perdagangan/kalender, price limit, biaya, swap/funding, aturan venue, dan spesifikasi instrumen yang relevan; likuiditas/volatilitas/spread teramati tidak menyamar sebagai spesifikasi tetap. Profil adalah sumber bersama bagi Research Engine, Risk Guard, SAKSI, dan portfolio accounting—wajib berversi dengan `valid_from`/`valid_to` dan waktu pencatatan perubahan agar simulasi historis memakai profil yang berlaku saat kejadian, bukan spesifikasi terkini secara retrospektif.

Setiap Research Signal wajib memiliki `valid_until`/expiry, `invalidation_condition`, versi metode/strategi, versi Market Profile, dan snapshot bukti. Confidence yang belum terkalibrasi bukan probabilitas menang.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-RESEARCH-01 | P0 | Registry instrumen universal dan berversi mencakup forex, saham global tanpa batasan negara/bursa, dan crypto; registry membedakan instrumen kanonis dari listing/kontrak venue dan mencatat kelas pasar, venue/provider/simbol provider, mata uang harga/penyelesaian, identitas eksternal, Market Profile, availability, kualitas data, biaya, capability/keterbatasan serta kesiapan adapter, dan masa berlaku. Tidak ada pair/instrumen yang dikunci sebagai batas produk; sampel lama hanya contoh validasi. | Instrumen uji dari tiga kelas pasar dapat didaftarkan tanpa mengubah kontrak inti; backtest memakai registry/profile yang berlaku pada tanggal uji dan tidak memakai universe masa depan. | Keputusan owner 16 Des 2026 |
| FR-RESEARCH-02 | P0 | Market Discovery memindai registry universal yang datanya tersedia dan layak diteliti, lalu menghasilkan prioritas penelitian berdasarkan alasan eksplisit (ketersediaan pasar, perubahan/struktur, titik keputusan, peristiwa, kualitas data, biaya/spread, likuiditas, kesiapan adapter, dan sumber daya), bukan semata gerakan terbesar. Instrumen yang tidak diprioritaskan tetap dicatat beserta alasannya; prioritas bukan sinyal/peluang/keputusan transaksi dan tidak boleh mengejar harga. | Snapshot discovery sampel memuat instrumen prioritas dan non-prioritas beserta alasan/peringatan; instrumen bergerak terbesar tanpa alasan penelitian lain tidak otomatis menjadi kandidat; evaluasi discovery membandingkan hasil prioritas vs non-prioritas. | Keputusan owner 16 Des 2026 |
| FR-RESEARCH-03 | P1 | Parameter per instrumen/timeframe disimpan sebagai profile berversi dengan metadata validasi; profile tanpa metadata validasi berstatus research dan tidak dapat dipromosikan. | Profile tanpa metrik validasi ditolak saat promosi status. | PE-05, FE-34 |
| FR-RESEARCH-04 | P0 | Research engine membaca timeframe konteks dan setup/trigger sesuai konfigurasi hipotesis per pasar/instrumen; keputusan utama diambil pada candle close atau titik keputusan eksplisit lain yang tidak memakai data masa depan. | Sinyal uji hanya terbit setelah candle trigger close; timestamp sinyal membuktikannya. | FE-16 |
| FR-RESEARCH-05 | P0 | Keluarga pattern awal (trend pullback, breakout-retest, range rejection, liquidity sweep reversal, compression expansion, failed breakout) adalah daftar hipotesis, bukan enam engine yang dibangun sekaligus. Setiap pattern yang diaktifkan wajib terspesifikasi tertulis: kondisi pembentukan, kondisi konfirmasi, kondisi invalidasi, parameter yang dapat diuji, kondisi tidak berlaku, horizon evaluasi, dan data yang dibutuhkan. Pattern tanpa spesifikasi lengkap tidak menghasilkan sinyal; keluarga baru hanya masuk setelah terdaftar sebagai hipotesis berversi. | Sinyal dari pattern tanpa spesifikasi hipotesis lengkap ditolak; daftar pattern aktif beserta spesifikasinya dapat diaudit; jumlah pattern aktif P0 dibatasi kebutuhan sampel Bab 11.2, bukan daftar nama. | FE-17 |
| FR-RESEARCH-06 | P0 | Setiap kandidat sinyal membawa bukti pendukung dan bukti penentang; skor mentah tidak dilabeli probabilitas sebelum terkalibrasi. | Sampel sinyal menampilkan kedua sisi bukti; tidak ada label probabilitas tanpa kalibrasi tercatat. | FE-18 |
| FR-RESEARCH-07 | P0 | Setiap hasil riset memiliki metadata lengkap yang memisahkan `ResearchDecision` (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`), `RiskDecision` (`ALLOW`, `REDUCE`, `REJECT`, `HALT`), dan `EventDecision` (`CLEAR`, `WARNING`, `LOCKOUT`), disertai `signal_id`, timestamp, versi engine, versi Market Profile, instrumen, arah, mode entry (`immediate`/`wait_limit`), entry zone, SL, TP (gross & net setelah biaya), trailing, horizon/expiry, invalidation condition, sesi, kelas event, market condition, serta bukti pendukung dan penentang. Untuk `SIGNAL_CANDIDATE` entry/SL/TP/expiry/invalidation wajib terisi; untuk `ABSTAIN_NO_SETUP` / `ABSTAIN_INSUFFICIENT_DATA` field kandidat bernilai `null`/`not_applicable` beralasan tanpa nilai sintetis. | Validator metadata menolak `SIGNAL_CANDIDATE` yang kehilangan entry/SL/TP/expiry, menolak `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA` dengan nilai sintetis, dan memastikan kandidat yang ditolak Risk/Event tetap menyimpan identitas `SIGNAL_CANDIDATE` untuk counterfactual SAKSI. | FE-20, Pengguna |
| FR-RESEARCH-08 | P1 | Sinyal adalah state hidup dengan lifecycle tercatat (watching, armed, triggered, active, weakened, invalidated, expired, abstain, blocked, quarantined, closed); setiap transisi state tercatat dengan pemicunya. | Riwayat satu sinyal menunjukkan seluruh transisi beserta pemicu dan timestamp. | FE-20 |
| FR-RESEARCH-09 | P0 | ABSTAIN dari Research Engine diterbitkan sebagai keputusan eksplisit dengan alasan dan snapshot bukti: `ABSTAIN_NO_SETUP` (tidak ada setup memenuhi metodologi) dan `ABSTAIN_INSUFFICIENT_DATA` (data tidak cukup/cacat/tidak memenuhi prasyarat). Penolakan oleh Risk Guard (`REJECT`/`HALT`) atau Event Gate (`LOCKOUT`) terhadap `SIGNAL_CANDIDATE` dicatat pada objek keputusan Risk/Event tanpa menghapus status `SIGNAL_CANDIDATE` (menggantikan label gabungan `ABSTAIN_WITH_CANDIDATE`). | Kondisi tanpa setup menghasilkan `ABSTAIN_NO_SETUP`, data kurang menghasilkan `ABSTAIN_INSUFFICIENT_DATA` (tanpa parameter sintetis), dan kandidat yang ditolak Risk/Event tetap tercatat sebagai `SIGNAL_CANDIDATE` + `RiskDecision`/`EventDecision` untuk counterfactual. | FE-02 |
| FR-RESEARCH-10 | P0 | Signal validator menyaring sinyal basi dan duplikat: umur maksimum, dedup, dan cooldown per instrumen/pattern ditegakkan. | Sinyal duplikat dan sinyal melewati umur maksimum pada data uji tersaring tercatat. | PE-36 |
| FR-RESEARCH-11 | P1 | Penggabungan opini engine memakai bobot out-of-sample per regime; bukti yang konflik menghasilkan ABSTAIN, bukan rata-rata paksa. | Skenario opini konflik pada data uji menghasilkan ABSTAIN beralasan. | FE-19, PE-12 |
| FR-RESEARCH-12 | P1 | Konteks intermarket lintas forex, saham global, dan crypto (mis. dolar, indeks bursa, dan aset terkait) tercatat pada snapshot sinyal dan dapat dipakai sebagai syarat ABSTAIN hanya sebagai hipotesis berversi. *(Batas P0/P1: korelasi antar-instrumen wajib dicatat dan tidak dihitung bukti independen penuh; penggunaan konteks lintas pasar sebagai syarat sinyal adalah hipotesis berversi.)* | Snapshot sinyal memuat state regime/korelasi yang dipakai; sinyal melawan regime terblokir hanya bila rules hipotesis mensyaratkannya. | PE-19 |
| FR-RESEARCH-13 | P1 | Keluarga engine tambahan hanya aktif setelah lolos validasi SAKSI per aset/regime/sesi; nama pattern bukan bukti kualitas. | Engine tanpa laporan validasi SAKSI tidak dapat berstatus aktif. | PE-07 |
| FR-RESEARCH-14 | P1 | Lapisan riset didefinisikan dari kebutuhan AIGES dengan fungsi tiap lapisan tertulis; label warisan tanpa definisi tidak dipakai. | Dokumen desain menyebut fungsi, input, dan output tiap lapisan; tidak ada label tak terdefinisi. | FE-15 |

| FR-RESEARCH-15 | P1 | Analisis sentimen dan reaksi berita hanya masuk sebagai hipotesis berversi yang diuji SAKSI out-of-sample terhadap baseline tanpa berita; sentimen tidak menjadi input sinyal sebelum terbukti menambah edge setelah biaya dan lolos perlindungan multiple testing Bab 11.2. | Laporan uji hipotesis berita membandingkan hasil dengan dan tanpa fitur berita pada data out-of-sample yang sama; fitur tanpa tambahan edge tidak diaktifkan. | Pengguna |
| FR-RESEARCH-16 | P0 | Top Mover adalah salah satu masukan Market Discovery universal untuk forex, saham global, dan crypto: perubahan harga, volume/aktivitas, likuiditas, spread/biaya, dan jendela waktu dinyatakan eksplisit serta snapshot-nya bertimestamp. Top Mover bukan pemicu entry, tidak mengubah entry zone, dan tidak membenarkan mengejar harga; prioritas akhir wajib mempertimbangkan alasan penelitian lain dan mencatat yang tidak diprioritaskan. | Instrumen peringkat teratas tanpa hipotesis terspesifikasi menghasilkan nol sinyal; snapshot dapat direkonstruksi; audit discovery memeriksa bias mengejar gerakan yang sudah terjadi. | Keputusan owner 16 Des 2026 |
| FR-RESEARCH-17 | P0 | Alat pemilihan instrumen dievaluasi berkala: hasil instrumen prioritas dibandingkan dengan non-prioritas, alasan prioritas dinilai satu per satu, dan keterlambatan terhadap gerakan harga diukur. Discovery tidak boleh dinilai hanya dari besar gerakan sesudah dipilih. | Laporan evaluasi discovery memuat peluang yang terlewat, kandidat yang dihasilkan, hasil setelah biaya bila tersedia, dan alasan prioritas yang berguna/tidak berguna. | Keputusan owner 16 Des 2026 |

### 7.3 FR-SAKSI — Simulator dan evidence

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-SAKSI-01 | P0 | SAKSI mengikuti setiap sinyal sejak timestamp terbitnya memakai rekaman harga sesudah sinyal, tanpa entry nyata, sampai TP, SL, expiry, atau invalidasi tercapai. | Hasil satu sinyal uji direkonstruksi penuh dari rekaman harga dan metadata. | PE-32, Pengguna |
| FR-SAKSI-02 | P0 | Hasil sinyal dihitung setelah biaya realistis: spread aktual dari bid/ask, komisi asumsi provider, swap bila posisi melewati rollover, dan asumsi slippage yang dinyatakan eksplisit. | Laporan hasil menyebut komponen biaya dan asumsinya; mengubah asumsi komisi/swap/slippage mengubah hasil secara terprediksi pada kasus uji. | FE-32, Pengguna |
| FR-SAKSI-03 | P0 | SAKSI melaporkan expectancy dalam R, winrate, MFE, MAE, dan waktu mencapai hasil per instrumen, versi engine, pattern, regime, sesi, kelas event, dan market condition; Primary Signal Quality dan Primary Portfolio-Constrained dilaporkan terpisah. | Laporan kualitas terpotong menurut dimensi tersebut dan kedua kohor Primary dari data uji. | FE-33 |
| FR-SAKSI-04 | P0 | Urutan sentuhan TP vs SL ditentukan dari rekaman interval terkecil yang tersedia; bila urutan tidak dapat ditentukan, hasil ditandai ambigu, bukan ditebak menguntungkan. | Kasus uji TP dan SL dalam satu bar besar menghasilkan status ambigu atau resolusi dari bar kecil. | FE-33 |
| FR-SAKSI-05 | P0 | Setiap `SIGNAL_CANDIDATE` yang ditolak Risk Guard (`REJECT`/`HALT`) atau Event Gate (`LOCKOUT`) dinilai counterfactual memakai entry/SL/TP kandidatnya dengan kontrak simulator yang sama, dan dilaporkan terpisah dari sinyal yang lolos (`ALLOW`/`REDUCE` + `CLEAR`/`WARNING`). `ABSTAIN_NO_SETUP` dan `ABSTAIN_INSUFFICIENT_DATA` tidak dipaksakan menjadi simulasi trade; keduanya dicatat sebagai frekuensi/konteks abstention. Primary yang lolos Risk Tier-1 dan Event Gate wajib dinilai dalam dua kohor terisolasi dengan input, urutan kandidat, aturan fill, dan biaya yang sama: **Primary Signal Quality** tanpa batas portfolio untuk mengukur kualitas sinyal, dan **Primary Portfolio-Constrained** dengan Tier-2 untuk mengukur hasil di bawah keterbatasan portfolio; perbedaan keduanya hanya penerapan Tier-2. | Laporan memisahkan hasil sinyal lolos, counterfactual kandidat ditolak Risk/Event, serta frekuensi `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA` tanpa hasil trade sintetis. | FE-33, FE-31 |
| FR-SAKSI-06 | P0 | Evidence ledger append-only menyimpan snapshot bukti, keputusan, transisi state, dan hasil akhir setiap sinyal; keputusan dapat direkonstruksi hanya dari ledger. | Rekonstruksi keputusan sampel hanya dari ledger menghasilkan keputusan yang sama. | FE-10, FE-11 |
| FR-SAKSI-07 | P0 | Journal dan metrik hasil terhubung ke evidence ledger melalui `signal_id`; tidak ada hasil tanpa sinyal dan tidak ada sinyal selesai tanpa hasil atau status ambigu. | Pemeriksaan integritas menemukan nol yatim pada kedua arah. | PE-33 |
| FR-SAKSI-08 | P0 | Validasi strategi memakai pemisahan in-sample/out-of-sample dan walk-forward dengan perlindungan lookahead; parameter yang dipilih dari data uji tidak dinilai pada data yang sama. | Laporan validasi menyebut jendela in/out dan membuktikan tidak ada data masa depan pada keputusan historis sampel. | FE-32 |
| FR-SAKSI-09 | P1 | Calibration Lab (P1, sesudah baseline P0 terbukti) membandingkan kombinasi parameter berdasarkan hasil out-of-sample, korelasi antar-engine, drawdown, dan degradasi; kombinasi terbaik in-sample tidak otomatis dipromosikan. | Laporan kalibrasi menampilkan degradasi OOS dan alasan pemilihan/penolakan kombinasi. | PE-08 |
| FR-SAKSI-10 | P1 | Profile/engine memiliki status promosi (research, shadow, demo, live, quarantined) dengan metrik validasi dan tanggal revalidasi; promosi tanpa metrik ditolak. | Percobaan promosi tanpa metrik validasi ditolak tercatat. | FE-34 |
| FR-SAKSI-11 | P1 | Mode observe dan shadow berjalan sebelum demo/live; tidak ada jalur dari research langsung ke live. | Konfigurasi uji yang melompat ke live ditolak oleh gerbang mode. | FE-31 |
| FR-SAKSI-12 | P1 | Skenario uji pipeline mencakup penolakan Risk, expiry, replay, crash recovery, dan HOLD; kegagalan skenario memblokir promosi tahap. | Suite skenario dijalankan dan hasilnya tercatat per skenario. | FE-38 |
| FR-SAKSI-13 | P1 | Monte Carlo dipakai sebagai stress distribusi hasil dan tail risk sesudah walk-forward, bukan penggantinya. | Laporan Monte Carlo merujuk hasil walk-forward yang menjadi dasarnya. | PE-11 |
| FR-SAKSI-14 | P1 | Strategy Lab menyediakan ruang uji hipotesis yang terhubung ke profile registry; hasil lab tidak mengubah profile aktif tanpa promosi tercatat. | Perubahan parameter di lab tidak mengubah profile aktif pada pengujian. | PE-09 |
| FR-SAKSI-15 | P1 | Drift monitor membandingkan kualitas berjalan terhadap baseline validasi; engine yang melewati batas drift masuk karantina dan kehilangan alokasi. | Injeksi degradasi hasil pada data uji memicu karantina tercatat. | FE-35, PE-53 |

**Proposed Design — Signal Intelligence Scorecard dan Strategy Health Monitor.** Scorecard boleh menampilkan win rate, net expectancy, profit factor, maximum drawdown, MFE/MAE, signal-to-entry conversion, expiration/unfilled rate, performa per regime/instrumen/timeframe, jumlah sampel, periode pengujian, versi engine, model biaya, proporsi ambigu, dan ketidakpastian. Scorecard tidak boleh menampilkan confidence sebagai probabilitas tanpa kalibrasi. Strategy Health Monitor boleh memakai status `HEALTHY`, `DEGRADING`, `SUSPENDED`, dan `REVALIDATION_REQUIRED` sebagai Proposed Design P1, tetapi transisinya harus terikat pada drift monitor, karantina, dan kontrak promosi Bab 11.3; satu periode buruk tidak otomatis mengubah status atau aturan.

#### 7.3.1 Kontrak simulator SAKSI (P0)

SAKSI tidak mengirim order nyata, tetapi wajib memiliki spesifikasi execution simulation yang lengkap. Prinsipnya: **asumsi fill tidak boleh optimistis; setiap ambiguitas diselesaikan konservatif dan dicatat pada hasil sinyal**. Kontrak ini adalah bagian dari requirement P0-C; perubahan kontrak adalah perubahan versi simulator, dan hasil versi lama tidak ditulis ulang.

1. **Titik keputusan, latency, dan model order hipotetis.** Sinyal diterbitkan pada candle close (FR-RESEARCH-04). Satu-satunya model order hipotetis P0 adalah **limit order yang aktif sejak `timestamp_sinyal + latency` sampai expiry sinyal**; tidak ada model market-entry yang bersaing. Latency adalah parameter asumsi berversi: hanya quote/trade pertama **setelah** `timestamp_sinyal + latency` dan sesudahnya yang dapat mengisi order — latency tidak ditambahkan ke timestamp quote pertama. Harga candle pemicu tidak pernah mengisi order. Slippage dan pembulatan ke tick/pip yang merugikan diterapkan pada harga isi. Long memakai ask untuk entry dan bid untuk exit; short memakai bid untuk entry dan ask untuk exit.
2. **Entry zone dan bukti fill.** Entry zone adalah rentang [batas bawah, batas atas]; untuk long batas atas adalah harga limit terburuk, untuk short batas bawah adalah harga limit terburuk. Karena modelnya limit aktif sampai expiry, harga pertama sesudah latency yang berada di luar zona (mis. zona 1.000–1.020, harga pertama 1.030) **tidak** membuat sinyal unfilled sejak awal: order tetap aktif, dan bila harga kemudian kembali masuk zona (mis. 1.010) sebelum expiry, entry terjadi pada saat itu. Sebaliknya, sentuhan zona tidak otomatis membuktikan fill: fill hanya diakui bila data membuktikan eksekusi yang masuk akal (quote bid/ask yang dapat dieksekusi mencapai harga limit pada resolusi rekaman yang tersedia). Sentuhan wick sesaat di dalam satu bar OHLC tanpa bukti quote bid/ask yang cukup berstatus **unfilled**, bukan diisi pada harga ideal. Bila fill terbukti tetapi harga isi persisnya tidak, harga isi adalah harga terburuk yang konsisten dengan data (batas atas rentang) kecuali rekaman interval lebih kecil membuktikan harga yang lebih baik. Harga tidak pernah masuk zona dengan bukti fill sampai expiry berarti expired/unfilled dan dilaporkan terpisah dari hasil trade.
3. **Urutan TP/SL dan keterbatasan OHLCV.** Urutan sentuhan ditentukan dari rekaman interval terkecil yang tersedia. Bila hanya OHLCV dan satu candle menyentuh TP maupun SL, urutan pergerakan di dalam candle tidak diketahui: aturan `TP/SL dalam satu candle → SL terlebih dahulu` adalah **kebijakan konservatif yang deterministik**, bukan bukti bahwa urutan tersebut benar-benar terjadi di pasar. Hasil utama dicatat **ambigu-konservatif** dan ditandai ambigu; analisis sensitivitas boleh melaporkan skenario TP-dulu secara terpisah, tetapi expectancy utama tidak memakai skenario menguntungkan. Asumsi jalur harga intra-candle (mis. open→high→low→close) tidak dipakai untuk menguntungkan hasil.
4. **Gap melewati SL/TP.** Bila harga membuka/melompat melewati SL, harga keluar adalah harga pertama yang dapat dieksekusi sesudah gap (open bar berikutnya atau quote pertama), bukan harga SL; kerugian dapat melebihi 1R dan dicatat apa adanya. Gap melewati TP diperlakukan simetris konservatif: keuntungan dibatasi pada TP kecuali data interval kecil membuktikan fill lebih baik yang realistis.
5. **Batas eksekutabilitas per pasar/venue.** Pada P0, sinyal yang entry/SL/TP-nya tidak sesuai tick/pip, contract size, sesi, rollover, atau spread/quote yang dapat dieksekusi ditandai tidak dapat dieksekusi pada titik itu; simulator tidak mengasumsikan fill pada harga yang tidak mungkin diperdagangkan. Pada saham/bursa terkait, batas gerak, fraksi harga, lot, dan antrean/volume memakai ketentuan resmi bursa yang diverifikasi (Bab 9), bukan dari ingatan; ARA/ARB hanya contoh aturan IDX.
6. **Penghentian kuotasi/perdagangan dan suspensi.** Penutupan pasar, rollover, penghentian kuotasi provider/venue, dan suspensi saham terverifikasi adalah market state yang sah (FR-DATA-06), bukan data cacat. Bila instrumen tidak dapat diperdagangkan saat posisi hipotetis terbuka, posisi dibekukan tanpa fill, TP/SL, atau timeout — namun posisi tidak otomatis hilang dan tidak memiliki harga pasar valid: simulator **wajib mempertahankan exposure**, mencatat harga terakhir sebelum suspensi sebagai **`stale_mark`** (penanda tidak likuid), serta **membedakan ketidakmampuan menjual dari perubahan nilai ekonomi posisi**. Saat perdagangan dibuka kembali, aturan gap (poin 4) berlaku pada harga pertama yang dapat dieksekusi. Sinyal yang terbit saat instrumen tidak dapat diperdagangkan diblokir (`EventDecision::LOCKOUT` / unfilled).
7. **Kontinuitas harga dan corporate action saham.** Perubahan contract specification provider/venue dicatat effective-dated dan tidak diterapkan retrospektif diam-diam. Pada saham/bursa mana pun, corporate action terverifikasi adalah event yang sah (FR-DATA-06), bukan data cacat; informasi corporate action yang tidak lengkap berstatus tidak terverifikasi dan hasil sinyal yang terdampak ditandai, bukan dihitung seolah lengkap. Harga historis yang disesuaikan (adjusted) dan tidak disesuaikan (unadjusted) disimpan dan dilabeli terpisah. Return sinyal dihitung pada basis yang konsisten: penyesuaian split/dividen/right issue diterapkan pada entry, SL, TP, dan harga penilaian dengan faktor yang sama, atau hasil dihitung dari harga unadjusted ditambah nilai hak/dividen yang benar-benar diterima pemegang hipotetis. Lonjakan harga semu akibat corporate action tidak pernah dihitung sebagai profit/kerugian pattern.
8. **Biaya transaksi.** Setiap hasil P0 memperhitungkan spread aktual melalui sisi bid/ask yang benar, komisi asumsi provider, swap bila posisi melewati rollover, dan slippage asumsi yang dinyatakan eksplisit per instrumen/sesi. Model biaya berversi (FR-RISK-09) disebut pada setiap laporan; biaya nol hanya bila ketentuan provider membuktikannya. Pada saham/bursa terkait biaya mencakup komisi sekuritas, pajak, dan biaya bursa/kliring bila berlaku. Expectancy utama adalah expectancy setelah seluruh biaya ini.
9. **Timeout dan expiry.** Sinyal yang tidak terisi sampai expiry berstatus expired/unfilled. Posisi hipotetis yang tidak mencapai TP/SL sampai horizon evaluasi ditutup pada harga pertama yang dapat dieksekusi sesudah horizon (time stop), dikurangi biaya keluar; hasil timeout dilaporkan sebagai kategori tersendiri, bukan digabung diam-diam ke win/loss.
10. **Primary terpisah, counterfactual ABSTAIN, dan lockout.** Primary Signal Quality dan Primary Portfolio-Constrained memakai kandidat, urutan, fill, horizon, dan biaya yang sama; Signal Quality tidak membaca/mengubah portfolio book dan bukan performa yang dapat direalisasikan, sedangkan Portfolio-Constrained menerapkan seluruh Tier-2. Hasil keduanya tidak digabung. `SIGNAL_CANDIDATE` yang ditolak Risk (`REJECT`/`HALT`) atau terkena Event `LOCKOUT` dinilai dengan kontrak yang sama persis (entry, biaya, gap, ambiguitas) memakai parameter kandidatnya dan dilaporkan terpisah; counterfactual membuktikan apakah penolakan/lockout menyelamatkan modal atau membuang peluang, dan hasilnya tidak pernah digabung ke expectancy sinyal eksekutabel. `ABSTAIN_NO_SETUP` tidak memiliki kandidat sehingga tidak disimulasikan sebagai trade dan tidak diberi parameter sintetis; ia hanya dicatat sebagai abstention tanpa kandidat.
10. **Partial TP dan trailing sebagai varian.** Exit dasar P0 adalah TP/SL/timeout tunggal. Partial TP dan trailing (FR-RISK-07, P1) hanya dinilai sebagai varian hipotesis terpisah dengan parameter berversi; hasil varian tidak menggantikan hasil dasar dan tidak boleh dipilih sesudah melihat hasil (cherry-picking exit dilarang).
11. **Kontrak portfolio simulation minimum (P0-C).** Selain perjalanan tiap sinyal, SAKSI mensimulasikan portofolio hipotetis agar master rules dan circuit breaker dapat dibuktikan: (a) beberapa sinyal boleh aktif bersamaan (overlap) selama master rules mengizinkan; sinyal baru dinilai terhadap keadaan portofolio saat itu, bukan dalam ruang hampa; (b) modal tersedia dan exposure agregat dihitung dari seluruh posisi hipotetis terbuka, dan entry baru yang melewati batas alokasi/exposure tetap `SIGNAL_CANDIDATE` dengan `RiskDecision::REJECT` (atau `HALT` bila circuit breaker berlaku); (c) floating PnL posisi terbuka dan realized PnL posisi tertutup dihitung terpisah dan digabungkan untuk daily loss limit; (d) urutan keputusan deterministik berdasarkan timestamp — sinyal bertimestamp sama diproses dalam urutan yang ditetapkan tertulis (mis. urutan `signal_id`) dan urutan itu tercatat di ledger agar rekonstruksi menghasilkan keputusan yang sama; (e) soft stop menghentikan entry baru dan hard stop mengunci hari itu berdasarkan akumulasi kerugian portofolio hari berjalan (FR-RISK-04), termasuk floating loss, bukan hanya kerugian terealisasi per sinyal. Kontrak ini adalah simulasi posisi simultan minimum, bukan portfolio optimizer atau allocation engine.
12. **Rekonstruksi yang dapat diaudit & Pre-Signal Observation Snapshot (P0-C).** Untuk setiap sinyal, ledger menyimpan: (a) **Pre-Signal Observation Snapshot** yang benar-benar tersedia saat keputusan dibuat (bid/ask & spread, timestamp sumber dan terima, harga terakhir serta candle yang tersedia, kondisi instrumen/sesi, *data freshness*, versi Research Engine & input analisis — berasal dari recorder yang sudah berjalan sebelum sinyal dibuat; bila tidak tersedia, wajib ditandai sebagai keterbatasan evidence, **bukan** dikarang secara retrospektif); (b) metadata sinyal, versi engine dan versi kontrak simulator, model biaya dan versinya, rekaman harga sesudah sinyal (atau rujukan tak berubah), harga isi dan alasan fill/unfilled, urutan kejadian TP/SL/timeout beserta status ambigu, komponen biaya, dan hasil akhir dalam R dan mata uang. Pihak ketiga yang hanya memegang ledger dan rekaman harga harus memperoleh hasil yang sama persis; selisih rekonstruksi adalah cacat Technical PASS.

### 7.4 FR-RISK — Master rules dan risiko

Master rules tertulis sejak awal dokumen ini, meskipun token otorisasi dan kill switch berada pada prioritas P1 tahap eksekusi. Master rules adalah kontrak matematis yang independen dari research engine: research mengusulkan peluang, Risk Guard memegang kendali dua tingkat (bukan sekadar filter sinyal), dan bot tidak dapat mengubah batas kebijakan:

1. **Tingkat 1 — Research Risk Screening (`P0-B`):** menilai kelayakan kandidat, risk budget, `planned_risk`, `stressed_risk`, estimasi biaya, **net TP setelah biaya**, dan net RR (`ALLOW`/`REDUCE`/`REJECT`/`HALT`).
2. **Tingkat 2 — Portfolio Risk Control (`P0-C` minimum di SAKSI; `P2` lintas akun/provider):** memeriksa seluruh posisi simultan, alokasi modal, exposure, korelasi, daily loss (soft/hard stop), dan batas portofolio.

**Pemisahan variabel wajib:** **capital allocation**, **margin utilization**, dan **maximum loss** adalah tiga variabel yang berbeda (contoh: alokasi modal 30% tidak pernah berarti batas risiko kerugian 30%).

Definisi yang tidak boleh dicampur:

| Parameter | Definisi matematis | Bukan berarti |
|---|---|---|
| Capital allocation | Modal yang dialokasikan ke strategi/engine, sebagai persentase saldo | Bukan risiko trade |
| Exposure | Nilai posisi (harga × contract size × unit/lot) terhadap modal | Bukan kerugian maksimum |
| Risk per trade | Kerugian bila invalidasi/SL tercapai, termasuk biaya, sebagai persentase saldo; dibedakan menjadi `planned_risk`, `stressed_risk`, dan `actual_simulated_risk` di bawah | Bukan nilai posisi dan bukan jaminan batas kerugian maksimum |
| Daily loss limit | Batas akumulasi kerugian terealisasi + belum terealisasi dalam satu hari perdagangan, dipecah soft stop dan hard stop | Bukan batas per trade |
| RR | Jarak TP terhadap entry dibagi jarak entry terhadap SL setelah biaya, dengan tanda arah long/short yang benar | Bukan winrate dan bukan expectancy |

Ukuran posisi diturunkan dari risk per trade: unit/lot = floor(risk budget / (jarak entry–SL × nilai tick/contract size + biaya per unit)), dibulatkan ke bawah ke increment provider dan dibatasi capital allocation serta exposure maksimum; bila hasilnya nol atau di bawah minimum provider, keputusan adalah ABSTAIN. Pada saham rumus yang sama dibulatkan ke lot/aturan bursa terkait. Rumus itu mengestimasi kerugian pada SL normal, padahal gap dapat membuat harga keluar lebih buruk daripada SL (Bab 7.3.1 poin 4), sehingga SL bukan jaminan batas kerugian maksimum. Tiga angka risiko wajib dibedakan dan dilaporkan terpisah: `planned_risk` (kerugian berdasarkan SL normal ditambah biaya, dasar rumus sizing), `stressed_risk` (estimasi kerugian pada skenario gap dan slippage yang dinyatakan eksplisit), dan `actual_simulated_risk` (kerugian yang benar-benar terjadi dalam rekonstruksi SAKSI, dapat melebihi 1R). Risk Guard membatasi skenario risiko yang disepakati dalam master rules; bila risiko gap tidak dapat dibatasi secara realistis, dokumen dan laporan wajib mengakui eksplisit bahwa risiko aktual dapat melampaui risk budget — pengakuan itu tidak boleh disembunyikan di balik angka `planned_risk`. Angka 30% alokasi, batas rugi harian 5–10%, dan target scalping 2% adalah **asumsi awal pengguna yang wajib divalidasi**, bukan parameter operasional: ketiganya tidak boleh dikunci hanya karena pernah disebut dalam gagasan awal, dan tidak satu pun dipakai sebagai angka final sebelum bukti SAKSI dan keputusan pengguna (Bab 14).

Dokumen konsep menyebut tiga batas yang selaras dengan definisi di atas: **allocation cap** (batas modal/margin yang boleh dipakai), **trade risk cap** (batas kerugian terencana per transaksi termasuk biaya), dan **portfolio/daily loss cap** (batas akumulasi kerugian posisi dan transaksi). Alokasi 30% tidak berarti risiko kerugian 30%. Contoh equity, alokasi, dan batas harian dalam dokumen konsep adalah ilustrasi, bukan angka master rules.

**Entry model.** Dokumen konsep mempertahankan market, limit, stop, stop-limit, dan conditional sebagai kapabilitas jangka panjang. Batas P0 tidak berubah: satu-satunya model order hipotetis SAKSI P0 adalah limit aktif sampai expiry menurut Bab 7.3.1. Entry model lain adalah Deferred Capability/hipotesis varian tahap berikutnya dan tidak boleh dipilih sesudah melihat hasil. Sinyal yang entry-nya tidak tersentuh adalah `EXPIRED_UNFILLED` atau missed opportunity, bukan WIN/LOSS.

**Portfolio Risk Aggregator.** Portfolio simulation minimum P0-C tetap mengikat. Aggregator lintas akun/provider/mata uang/sektor/aset adalah Deferred Capability P1/P2 untuk tahap multi-account; dua akun berbeda tidak dianggap independen bila exposure-nya berkorelasi.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-RISK-01 | P0 | Master rules tertulis sebagai konfigurasi berversi yang tidak dapat diubah bot; perubahan master rules hanya oleh pengguna dan tercatat di ledger. | Percobaan bot mengubah master rules ditolak dan tercatat. | Pengguna |
| FR-RISK-02 | P0 | Ukuran posisi dihitung dari persentase risk budget dan jarak invalidasi (entry ke SL), bukan lot flat; alokasi modal, exposure/margin, `planned_risk`, `stressed_risk` (skenario gap+slippage), dan `actual_simulated_risk` dihitung dan dilaporkan terpisah. Risk Guard membatasi skenario yang disepakati; risiko aktual yang dapat melampaui budget akibat gap diakui eksplisit, bukan dianggap terbatas oleh SL. | Kasus hitung uji cocok dengan rumus; laporan menyebut alokasi, exposure, dan ketiga angka risiko secara terpisah; kasus uji gap melewati SL menunjukkan `actual_simulated_risk` melebihi `planned_risk` dan tercatat apa adanya. | FE-06 |
| FR-RISK-03 | P0 | Asumsi awal pengguna — alokasi memakai 30% saldo dan 70% aman — diperlakukan sebagai asumsi yang wajib divalidasi SAKSI, bukan angka final; sistem menolak alokasi melewati batas yang sedang berlaku. | Sinyal uji yang melewati batas alokasi aktif ditolak; nilai batas terbaca dari konfigurasi berversi. | Pengguna (asumsi) |
| FR-RISK-04 | P0 | Batas rugi harian ditegakkan sebagai circuit breaker; asumsi awal pengguna 5–10% per hari wajib divalidasi dan dipecah menjadi soft stop (berhenti entry baru) dan hard stop (kunci hari itu) sebelum angka final ditetapkan. | Simulasi portofolio (Bab 7.3.1 poin 12) dengan posisi overlap mencapai soft stop menghentikan entry baru; mencapai hard stop mengunci hari itu; perhitungan memakai realized + floating PnL seluruh posisi. | Pengguna (asumsi) |
| FR-RISK-05 | P0 | RR ratio TP/SL setiap sinyal dihitung setelah biaya dan harus berada dalam batas master rules; sinyal di luar batas menjadi ABSTAIN. | Sinyal uji dengan RR di bawah minimum berubah menjadi ABSTAIN beralasan. | Pengguna |
| FR-RISK-06 | P0 | SL diletakkan pada invalidasi struktur ditambah buffer spread/volatilitas; bila sizing atau RR menjadi tidak layak, keputusan adalah ABSTAIN, bukan menggeser SL agar muat. | Kasus uji SL lebar menghasilkan ABSTAIN, bukan SL yang dipersempit. | FE-22 |
| FR-RISK-07 | P1 | Partial TP bertahap dan trailing adalah hipotesis exit terpisah yang diuji SAKSI sebagai varian, bukan kewajiban seluruh strategi; bila dipakai, keduanya hanya memperketat risiko; trailing tidak pernah memperlebar SL menjauhi harga. Ambang partial/trailing adalah parameter berversi yang dibuktikan SAKSI. | Urutan trailing pada kasus uji monoton memperketat; ambang tercatat sebagai versi parameter. | FE-23, Pengguna |
| FR-RISK-08 | P1 | Pemeriksaan operasional sebelum entry: spread, staleness data, latency, dan kesehatan provider/sekuritas; kegagalan salah satu memblokir sinyal eksekutabel. | Injeksi spread abnormal dan data basi memblokir sinyal pada pengujian. | PE-35 |
| FR-RISK-09 | P0 | Model biaya per provider (spread aktual, komisi asumsi provider, swap rollover, slippage, contract size, dan ketentuan minimum) dinyatakan eksplisit dan dipakai SAKSI maupun sizing; biaya tidak diasumsikan nol. Pada saham/bursa terkait model mencakup komisi sekuritas, pajak, dan biaya bursa/kliring bila berlaku. | Laporan hasil menyebut model biaya dan versinya; biaya nol hanya bila ketentuan provider/sekuritas membuktikannya. | Pengguna |
| FR-RISK-10 | P1 | Eksekusi hanya dengan token otorisasi single-use yang kedaluwarsa dan terikat pada hash keputusan, akun, simbol, arah, volume maksimum, dan harga terburuk; token dipakai ulang atau kedaluwarsa ditolak. | Uji pemakaian ulang dan expiry token menghasilkan penolakan tercatat. | FE-05 |
| FR-RISK-11 | P1 | Kill switch manual dan otomatis menghentikan entry baru, mencabut token aktif, dan membutuhkan izin eksplisit pengguna untuk restart. | Aktivasi kill switch pada uji mencabut token dan memblokir entry sampai izin restart. | FE-07 |
| FR-RISK-12 | P1 | Emergency exit hanya berjalan di dalam envelope kebijakan yang disetujui pengguna; di luar envelope, sistem berhenti dan meminta keputusan pengguna. | Skenario di luar envelope menghasilkan penghentian dan permintaan keputusan, bukan order. | FE-09 |
| FR-RISK-13 | P1 | Alokasi modal antar-engine mengikuti bukti SAKSI di bawah master rules; engine terkarantina menerima alokasi nol. | Laporan alokasi menunjukkan nol untuk engine terkarantina. | PE-34 |
| FR-RISK-14 | P1 | Reconciliation posisi/order antara state lokal dan broker/sekuritas berjalan berkala; mismatch memblokir entry baru sampai terselesaikan. | Injeksi mismatch pada uji memblokir entry dan tercatat. | PE-40 |

### 7.5 FR-EVENT — Market Clock dan Event Gate

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-EVENT-01 | P0 | Market Clock universal mengetahui ketersediaan setiap pasar/venue/instrumen: buka, tutup, libur, sesi/overlap, rollover, penghentian kuotasi, data bermasalah, dan baru dibuka kembali; forex mengikuti sesi, saham mengikuti kalender bursa masing-masing, crypto berjalan 24/7 sesuai venue. Semua timestamp UTC dengan timezone/DST eksplisit. | Status uji cocok untuk contoh forex, saham dari lebih dari satu bursa/negara, dan crypto termasuk libur, DST, rollover, dan reopen; pasar tutup tidak menghasilkan kandidat eksekutabel. | Keputusan owner 16 Des 2026 |
| FR-EVENT-02 | P0 | Event Gate memisahkan empat lapisan yang tidak boleh dicampur: (1) event detection — fakta event diperoleh dari sumber yang dinyatakan eksplisit (kalender ekonomi untuk event makro, event bank sentral/makro global yang relevan per instrumen; keterbukaan emiten dan corporate action pada saham/bursa terkait) dengan timestamp sumber dan timestamp terima; (2) event classification — event terdeteksi diklasifikasikan ke kelas sistemik, terjadwal terukur, atau shock tak terjadwal berdasarkan kriteria tertulis (potensi surprise, dampak likuiditas/spread, relevansi ke instrumen, kecepatan harga menemukan arah); (3) market condition — kondisi pasar yang bukan event, termasuk momentum sesi, regime, dan likuiditas sesi, dinilai pada lapisan terpisah dari klasifikasi event; momentum sesi adalah kondisi pasar (ladang utama mengikuti momentum), bukan kelas event, dan tidak memerlukan fakta event untuk dinyatakan; (4) strategy response — perilaku ditentukan kombinasi kelas event dan market condition: event sistemik dihindari lalu masuk setelah arah jelas, event terjadwal terukur boleh mengikuti momentum dengan syarat, shock tak terjadwal dilarang entry baru, dan market condition momentum sesi yang sehat adalah kondisi yang mengizinkan perburuan sinyal. Konflik timestamp antar-sumber, berita yang terlambat diterima, dan event yang tidak dapat diverifikasi menghasilkan status tidak pasti yang eksplisit dan fail-closed sesuai kontraknya: `LOCKOUT` hanya bila kondisi mengharuskan penguncian, `WARNING` bila risiko dapat dinyatakan tanpa penguncian, atau `ABSTAIN_INSUFFICIENT_DATA` bila data Research tidak memadai; bukan tebakan dan bukan `LOCKOUT` otomatis. Shock tak terjadwal dideteksi dari anomali terukur (pergerakan harga/volume/spread melewati ambang berversi tanpa event terjadwal yang menjelaskan), bukan dari label berita sesudah kejadian. | Event uji dari tiap kelas menghasilkan perilaku gate yang sesuai kelasnya; momentum sesi uji tercatat sebagai market condition, bukan event; event uji dengan timestamp konflik atau terlambat menghasilkan `LOCKOUT`, `WARNING`, atau `ABSTAIN_INSUFFICIENT_DATA` tercatat sesuai kontrak kondisi tersebut; sumber dan kedua timestamp event tersimpan di ledger. | PE-37, Pengguna |
| FR-EVENT-03 | P0 | Saat status lockout high risk, tidak ada sinyal eksekutabel yang diterbitkan apa pun kata pattern; sinyal hipotetis tetap dicatat untuk SAKSI. | Sinyal pattern kuat pada jendela lockout uji tidak menjadi eksekutabel tetapi tercatat hipotetis. | Pengguna |
| FR-EVENT-04 | P1 | Status pasar bernama dan terbaca operator: OFF, WATCH, ARMED, EVENT_LOCKOUT, COOLDOWN; transisi status tercatat dengan pemicunya. | Riwayat status satu hari uji dapat diaudit beserta pemicu tiap transisi. | PE-37 |
| FR-EVENT-05 | P0 | Sesi, jarak ke event terdekat, kelas event, dan market condition tercatat pada metadata sinyal untuk penilaian kualitas per sesi/kelas event/market condition. | Sampel sinyal memuat sesi, jarak event, kelas event, dan market condition; laporan SAKSI dapat memotong menurut keduanya. | Pengguna |
| FR-EVENT-06 | P1 | SAKSI mengukur dampak kelas event dan market condition terhadap kualitas sinyal; SAKSI tidak menentukan fakta bahwa event terjadi dan tidak mengubah klasifikasi secara otomatis. Perubahan kriteria klasifikasi atau strategy response adalah perubahan aturan berversi yang diputuskan pengguna dengan merujuk bukti dampak dari SAKSI, bukan penyesuaian diam-diam dan bukan reaksi atas satu periode buruk. | Perubahan kriteria tanpa versi aturan, keputusan pengguna, dan rujukan bukti dampak ditolak; fakta event historis di ledger tidak berubah oleh perubahan aturan. | Pengguna |

| FR-EVENT-07 | P0 | Kalender perdagangan dan ekonomi relevan tersedia per pasar/bursa/instrumen yang diprioritaskan, termasuk hari bursa, sesi, libur resmi, corporate action/keterbukaan saham, dan peristiwa makro; IDX hanya salah satu contoh bursa. Setiap event membawa jadwal, timestamp sumber/terima, relevansi, level dampak, dan kelas event. | Kalender uji memblokir hari libur/non-sesi dan mengaitkan event hanya ke instrumen relevan; ketiadaan provider dicatat eksplisit dan fail-closed untuk klaim yang bergantung padanya, tanpa otomatis mengubahnya menjadi `LOCKOUT`. | Keputusan owner 16 Des 2026 |
| FR-EVENT-08 | P0 | Kalender ekonomi/peristiwa universal masuk sejak fondasi dengan relevansi eksplisit per pasar/instrumen forex, saham global, dan crypto; tidak semua event diperlakukan setara. Provider per pasar belum tentu dipilih; sampai terverifikasi, Event Gate mencatat `deferred_no_provider` secara eksplisit dan fail-closed untuk klaim yang bergantung padanya; ketiadaan provider tidak otomatis berarti `LOCKOUT`, melainkan menghasilkan `WARNING`, `LOCKOUT`, atau `ABSTAIN_INSUFFICIENT_DATA` sesuai kontrak/jenis keputusan terkait. | Event uji hanya memengaruhi instrumen relevan; provider belum tersedia menghasilkan status eksplisit, bukan asumsi aman. | Keputusan owner 16 Des 2026 |

### 7.6 FR-BOT — Bot Engine Manager, tim pasar, dan job desk

**Keputusan owner:** Bot Engine Manager adalah fondasi pengatur pekerjaan AIGES, bukan tambahan yang baru dipikirkan setelah pasar dikunci. Manager membedakan **cakupan pasar** (forex, saham global, crypto), **ketersediaan pasar** (buka/tutup/libur/data bermasalah/reopen; crypto 24/7), dan **prioritas pekerjaan** (urutan berdasarkan alasan penelitian, kualitas data, biaya, peristiwa, kesiapan adapter, dan sumber daya). Prioritas tidak mengabaikan pasar lain: pasar tutup beralih ke evaluasi historis, berita/kalender, dan persiapan sesi berikut.

Tim pasar forex, saham, dan crypto memakai layanan bersama untuk data, registry/Market Profile, kalender/berita, evidence, SAKSI, statistik, Event, dan Risk. Petugas scanner/discovery, technical, fundamental, news/event, sentiment, dan evaluator dapat berupa peran logis atau worker terpisah sesuai beban; jumlah proses bukan tujuan. Setiap laporan bersama wajib memuat instrumen/venue, waktu, ketersediaan pasar, alasan prioritas, temuan tiap petugas, bukti pendukung/penentang, hipotesis, invalidasi, masa berlaku, sumber/timestamp, dan hal yang belum diketahui.

Manager mengatur tugas, meminta pemeriksaan ulang, dan menggabungkan laporan, tetapi tidak mengubah kesimpulan diam-diam, tidak memaksa sinyal, dan tidak melewati Event Gate/Risk Engine. Executor hanya menerima Trade Proposal terotorisasi pada tahap eksekusi.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-BOT-01 | P0 | Tim/petugas research forex, saham, dan crypto menjalankan discovery, technical, fundamental, news/event, sentiment sebagai hipotesis, dan evaluator di atas layanan bersama; tidak ada tim/petugas research yang memiliki jalur order. Kedalaman adapter dan otomasi dapat bertahap, tetapi kontrak peran dan format laporan berlaku sejak fondasi. | Laporan sampel dari tiga kelas pasar memakai format bersama; pemeriksaan izin menunjukkan research tidak dapat mengirim order. | Keputusan owner 16 Des 2026 |
| FR-BOT-02 | P0 | Bot Engine Manager mengatur prioritas, pembagian tugas, jadwal berdasarkan ketersediaan pasar, pemeriksaan ulang, dan koordinasi lintas pasar; pengguna dapat start/stop/membatasi. Manager tidak mengirim order, tidak memaksa sinyal, dan tidak melewati Event/Risk. | Skenario pasar tutup mengubah tugas menjadi evaluasi/persiapan; crypto tetap dapat dipantau 24/7; percobaan Manager melewati lockout/risk ditolak tercatat. | Keputusan owner 16 Des 2026 |
| FR-BOT-03 | P1 | Bot Trading/Worker menjaga sinyal/posisi sebagai state hidup: watcher, updater, position manager, dan safeguard; averaging melawan posisi, revenge trading, dan mengejar harga dilarang oleh rules worker. | Skenario uji averaging/revenge ditolak worker tercatat. | FE-27 |
| FR-BOT-04 | P0 | Setiap tim/petugas/bot terdaftar dengan identitas, kelas pasar, cakupan instrumen/venue, izin, heartbeat, lifecycle, versi aturan, dan batas sumber daya; yang tidak terdaftar tidak menerima job. Cakupan universal tidak berarti setiap petugas otomatis berwenang atas semua pasar. | Job uji untuk petugas tak terdaftar/di luar izin ditolak; registry menunjukkan cakupan dan status tiap tim. | Keputusan owner 16 Des 2026 |
| FR-BOT-05 | P0 | Kontrak job dan laporan antar-tim beridentitas, berversi, berexpiry, membawa hash payload, alasan prioritas, bukti pendukung/penentang, sumber/timestamp, dan referensi evidence; perintah tanpa otorisasi jelas ditolak. | Laporan tanpa alasan/sumber/hash ditolak; laporan lengkap dapat direkonstruksi dari evidence. | Keputusan owner 16 Des 2026 |
| FR-BOT-06 | P1 | Safeguard berespons bertingkat: watch, block entries, reduce exposure, emergency exit, kill switch; kill switch otomatis tidak menunggu Leader. | Skenario kondisi tidak wajar menaikkan respons bertingkat dan kill switch berjalan tanpa Leader. | FE-30 |
| FR-BOT-07 | P1 | Entry hanya di dalam entry zone dan tidak melewati harga terburuk yang diizinkan; harga yang sudah lari menghasilkan pembatalan, bukan pengejaran. | Harga uji melewati harga terburuk membatalkan entry. | FE-21 |
| FR-BOT-08 | P1 | Time stop dan regime invalidation exit menutup tesis yang tidak bergerak dalam horizonnya atau yang regime-nya batal. | Sinyal uji melewati horizon tanpa hasil ditutup oleh time stop tercatat. | FE-24 |
| FR-BOT-09 | P1 | Startup bersifat fail-closed: menyalakan sistem tidak otomatis mengaktifkan bot atau entry; aktivasi membutuhkan tindakan eksplisit. | Restart uji menghasilkan state non-aktif sampai aktivasi eksplisit. | FE-36 |
| FR-BOT-10 | P1 | Dry-run integrasi membuktikan tidak ada jalur order yang melewati otorisasi Risk; jalur bypass yang ditemukan memblokir promosi tahap. | Uji bypass pada dry-run terdeteksi dan memblokir promosi. | FE-39 |
| FR-BOT-11 | P1 | Control center menampilkan status bot, sinyal hidup, alasan accept/reject/ABSTAIN/lockout, risk monitor, dan journal; UI tidak memiliki jalur order langsung. | Operator dapat melihat alasan keputusan sampel; tidak ada kontrol order langsung di UI. | FE-43, PE-52 |
| FR-BOT-12 | P1 | Alert operator (mis. Telegram/Discord) menyampaikan status safeguard dan kejadian penting; alert bukan otoritas eksekusi. | Kejadian safeguard uji menghasilkan alert tanpa order. | PE-31 |
| FR-BOT-13 | P1 | Exit planner dan retry terencana: retry tidak membabi buta pada status order unknown; status unknown memicu reconciliation dulu. | Skenario status unknown memicu reconciliation, bukan order ulang. | PE-39 |
| FR-BOT-14 | P1 | Feature flag kemampuan tercatat dan berversi; mengaktifkan kemampuan adalah perubahan konfigurasi teraudit, bukan mutasi diam-diam. | Aktivasi flag uji tercatat dengan versi dan pelaku. | PE-46 |
| FR-BOT-15 | P1 | Preferensi akun/instrumen operator tersimpan tanpa membawa workspace bawaan yang sensitif. | Instalasi bersih tidak memuat akun/preferensi pihak lain. | PE-47 |
| FR-BOT-16 | P1 | Koordinasi provider terpusat; ranking provider berdasarkan bukti kualitas data/eksekusi yang tercatat, bukan klaim. | Laporan ranking merujuk metrik tercatat per provider. | PE-24 |
| FR-BOT-17 | P1 | Kontrak adapter provider seragam (account, quote, bars, positions, orders, submit, cancel, amend, reconciliation) dengan contract test per provider/sekuritas. | Contract test lulus/gagal tercatat per provider sebelum adapter dipakai. | PE-54 |
| FR-BOT-18 | P2 | Adapter MT5, bila dipilih, dibangun orisinal dengan autentikasi, heartbeat, dan fail-closed, mengakui ketergantungan pada terminal MT5 (di Linux melalui Wine, bukan native), dan tidak diekspos ke internet publik. | Uji putus heartbeat menghasilkan fail-closed; tidak ada listener publik. | FE-41, PE-26 |
| FR-BOT-19 | P2 | Backend lokal terpisah dari UI dengan health check; teknologi backend dipilih ulang, bukan warisan stack referensi. | Kegagalan backend terdeteksi health check dan UI menampilkan status jujur. | PE-02 |
| FR-BOT-20 | P2 | Jalur AI/MCP, bila ada, hanya untuk observasi dan analisis; tidak memiliki otoritas order di luar token Risk. | Permintaan order melalui jalur AI/MCP tanpa token ditolak. | PE-29 |
| FR-BOT-21 | P1 | Master Trader dan Beginner Trader memakai satu Research Engine, Research Report, evidence, Event Gate, dan Risk Engine yang sama. Master mendapat evidence/reasoning mendalam, advanced analysis, konfigurasi, dan kontrol penelitian lebih luas. Beginner mendapat guided explanation, risk preview, paper/demo mode, serta approval/kontrol lebih terarah. Mode tidak membuat engine kedua, mengubah kesimpulan Research, melonggarkan master rules, atau membuka bypass Event/Risk/order. | Skenario instrumen/signal yang sama pada kedua mode menunjukkan identitas Research/Event/Risk dan evidence yang sama dengan penyajian/kontrol berbeda; percobaan Beginner/Master melewati Event/Risk atau order langsung ditolak tercatat. | Keputusan owner 16 Des 2026 |

### 7.7 Workspace konseptual

**Market Discovery dan workspace:** prioritas penelitian universal adalah fondasi P0 dan ditampilkan terpisah dari kandidat peluang serta keputusan Event/Risk. **Signal Quality Registry** mencatat performa per `(strategi × timeframe × pasar/instrumen × regime)` dan dilarang menerbitkan rating bila sampel belum cukup.

**Master Trader dan Beginner Trader (`FR-BOT-21`, P1.4, phase-gated sebelum desktop/permission system):** keduanya adalah mode penyajian dan kontrol di atas **satu Research Engine serta evidence yang sama**, bukan dua engine dan bukan dua jalur keputusan.

| Batas | Master Trader | Beginner Trader |
|---|---|---|
| Evidence/reasoning | Evidence lengkap, bukti pendukung/penentang, counterfactual, audit, dan keterbatasan | Guided explanation berbahasa sederhana dengan alasan signal/ABSTAIN dan tautan evidence yang sama |
| Analisis/konfigurasi | Advanced analysis, konfigurasi penelitian, dan kontrol riset lebih luas dalam master rules | Pilihan terarah, risk preview wajib, dan batas konfigurasi lebih sempit |
| Persetujuan | Approval eksplisit sesuai tahap dan izin | Approval lebih terarah; paper/demo menjadi jalur bawaan sebelum tahap promosi |
| Larangan bersama | Tidak mengubah kesimpulan Research diam-diam, tidak melonggarkan master rules, tidak melewati Event/Risk, tidak order langsung dari UI | Sama; mode Beginner juga tidak menyembunyikan risiko, ketidakpastian, atau status evidence |

Batas ini wajib ditetapkan sebelum UI/permission dibangun, tetapi bukan blocker P0-A data/registry/Research Engine dan tidak memperluas P0.

### 7.8 Traceability kanonis P0

Matriks berikut adalah **satu-satunya pemetaan kanonis** requirement P0 ke pemilik implementasi dan milestone utama. Tabel sub-gerbang Bab 7 serta daftar requirement pada milestone adalah pandangan dependensi/operasional dan tidak boleh menciptakan kepemilikan utama kedua.

Aturan yang mengikat:

1. Setiap requirement P0 tepat satu baris, satu pemilik implementasi, dan satu milestone utama. Milestone lain hanya boleh mencantumkannya sebagai dependensi.
2. P1/P2 bukan penyelesaian P0. Pendalaman P1 wajib mempunyai requirement atau sub-tujuan tersendiri dan tidak mengubah status requirement P0.
3. Requirement tanpa pemilik, milestone utama, acceptance criteria, atau evidence yang wajib belum siap dikerjakan.
4. Milestone belum selesai sebelum evidence requirement utamanya tersedia dan diperiksa.
5. Evidence harus dapat diverifikasi sesuai acceptance: identitas/konteks seperti dataset dan rentang, versi kode/commit, versi kontrak/konfigurasi, hasil pengujian, identitas run, serta keterbatasan/asumsi. Nama file atau keberadaan laporan saja tidak cukup; tidak semua atribut wajib untuk setiap requirement.
6. Status requirement hanya `Belum mulai`, `Sebagian`, `Terverifikasi`, atau `Terhalang`. Status ini terpisah dari status implementasi eksploratif, kelulusan milestone, dan gerbang P0; jumlah requirement `Terverifikasi` bukan kelulusan P0.
7. Validasi dokumen wajib gagal bila requirement P0 hilang/duplikat, pemilik atau milestone utama ganda/tidak jelas, acceptance/evidence kosong, milestone mengklaim requirement yang bukan utamanya, atau klaim selesai tidak memiliki evidence valid yang sesuai acceptance.
8. Model ini dapat diperluas ke P1/P2 dalam matriks terpisah per fase tanpa mencampur status antar-fase.

Status awal di bawah jujur terhadap vertical slice IDX yang sudah ada: keberadaan kode/sampel IDX maksimal `Sebagian` untuk requirement universal yang relevan dan tidak pernah menjadi `Terverifikasi` tanpa evidence acceptance universal.

| Requirement ID | Pemilik implementasi | Kontrak Architecture | Milestone utama | Acceptance criteria | Evidence | Status |
|---|---|---|---|---|---|---|
| FR-EVIDENCE-01 | apps/worker | Bab 5; ADR-022/023 | P0-C | Bab 11.1 #9; verifikasi FR-EVIDENCE-01 | Run identity tiga kelas; dataset/adapter dan rentang; versi kode/kontrak/konfigurasi; report serta evidence IDs; keterbatasan | Belum mulai |
| FR-EVIDENCE-02 | domain | Bab 4–6; ADR-022/023/026 | P0-A | Verifikasi FR-EVIDENCE-02; Bab 11.1 #1–#2 | Contract-test tiga kelas; identitas kanonis vs listing/venue; observasi/semantik harga; availability vs kualitas data; versi kontrak/profile; capability/keterbatasan adapter; hasil test | Sebagian |
| FR-EVIDENCE-03 | saksi-stats | Bab 5, 8; ADR-022/023 | P0-D | Bab 11.1 #10; Bab 11.2; verifikasi FR-EVIDENCE-03 | Catatan pemilihan adapter; dataset/rentang; run identity; signal/snapshot/proposal IDs; hasil SAKSI/statistik; asumsi dan batas sampel | Sebagian |
| FR-EVIDENCE-04 | apps/worker | Bab 5, 9; ADR-022/023 | P0-C | Bab 11.1 #9; verifikasi FR-EVIDENCE-04 | Run identity dua kelas non-mendalam; dataset/rentang; report/evidence IDs; batas kedalaman eksplisit | Belum mulai |
| FR-DATA-01 | data | Bab 6; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-01; Bab 11.1 #2 | Dataset/provider/venue dan rentang; identitas berlapis; jenis observasi/harga; raw/normalized refs; versi adapter/kontrak; capability/keterbatasan; hasil impor/penolakan | Sebagian |
| FR-DATA-02 | data | Bab 6, 9; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-02; Bab 11.1 #2 | Run recorder; jendela pasar; availability dan kualitas data terpisah; timestamp lengkap; gap/provider-unavailable records; versi kode/konfigurasi; hasil test | Sebagian |
| FR-DATA-03 | data | Bab 6; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-03 | Dataset dan rentang; periode/basis harga; satuan volume/turnover; input refs dan versi algoritma; agregasi pembanding; hasil test | Sebagian |
| FR-DATA-04 | data | Bab 4, 6; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-04 | Record uji valid/karantina; identitas kanonis/listing/venue/provider/simbol/mata uang/eksternal; versi kontrak; hasil validator; alasan karantina | Sebagian |
| FR-DATA-05 | data | Bab 6, 12; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-05 | Kasus injeksi stale/crossed quote/semantik harga/satuan; capability adapter; versi validator/konfigurasi; hasil penolakan/karantina/NO_TRADE | Sebagian |
| FR-DATA-06 | data | Bab 6; ADR-023/024/026 | P0-A | Verifikasi FR-DATA-06 | Record invalid/state sah/corporate action/perubahan kontrak/koreksi; availability vs kualitas data; relasi koreksi; dataset/rentang; versi klasifikasi; hasil test; keterbatasan | Sebagian |
| FR-DATA-09 | data | Bab 6; ADR-015/023/024/026 | P0-A | Verifikasi FR-DATA-09; Bab 11.1 #8 | Sumber berita dan lisensi; metadata samples; waktu kejadian/publikasi/diterima/tersedia vs decision_time; bukti tidak memengaruhi sinyal | Belum mulai |
| FR-RESEARCH-01 | data | Bab 5–6; ADR-020/023/026 | P0-A | Verifikasi FR-RESEARCH-01; Bab 11.1 #1 | Registry snapshot tiga kelas; instrumen kanonis vs listing/venue; versi registry/profile dan validitas; capability adapter; hasil uji universe historis | Sebagian |
| FR-RESEARCH-02 | research | Bab 6–7, 9; ADR-021/023 | P0-B | Verifikasi FR-RESEARCH-02; Bab 11.1 #1, #9 | Snapshot discovery; dataset/registry version; prioritas/non-prioritas dan alasan; run identity; keterbatasan | Belum mulai |
| FR-RESEARCH-04 | research | Bab 7; ADR-023/024 | P0-B | Verifikasi FR-RESEARCH-04 | Dataset/rentang; konfigurasi timeframe; signal timestamps; versi engine; hasil anti-lookahead test | Sebagian |
| FR-RESEARCH-05 | research | Bab 7; ADR-023 | P0-B | Verifikasi FR-RESEARCH-05 | Spesifikasi hipotesis berversi; daftar pattern aktif; hasil penolakan pattern tak lengkap | Sebagian |
| FR-RESEARCH-06 | research | Bab 7; ADR-023 | P0-B | Verifikasi FR-RESEARCH-06 | Sampel Research Report/signal; bukti dua sisi; versi engine; audit label probabilitas | Sebagian |
| FR-RESEARCH-07 | research | Bab 7; ADR-023/024/025 | P0-B | Verifikasi FR-RESEARCH-07 | Sampel metadata valid/invalid; versi skema/engine/profile; hasil validator; signal IDs | Sebagian |
| FR-RESEARCH-09 | research | Bab 7; ADR-023/025 | P0-B | Verifikasi FR-RESEARCH-09 | Sampel ABSTAIN dan kandidat ditolak; versi engine; evidence IDs; hasil test counterfactual readiness | Sebagian |
| FR-RESEARCH-10 | research | Bab 7; ADR-023/024 | P0-B | Verifikasi FR-RESEARCH-10 | Kasus duplikat/stale; konfigurasi umur/cooldown; versi validator; hasil penyaringan | Sebagian |
| FR-RESEARCH-16 | research | Bab 6–7; ADR-020/021/023 | P0-B | Verifikasi FR-RESEARCH-16 | Snapshot Top Mover tiga kelas; jendela dan timestamp; dataset version; audit bias mengejar harga | Sebagian |
| FR-RESEARCH-17 | research | Bab 7–8; ADR-021/023 | P0-B | Verifikasi FR-RESEARCH-17 | Laporan evaluasi discovery; periode/dataset; prioritas vs non-prioritas; hasil setelah biaya bila tersedia; keterbatasan | Belum mulai |
| FR-SAKSI-01 | saksi-stats | Bab 6, 8; ADR-022/023/026 | P0-C | Verifikasi FR-SAKSI-01; Bab 11.1 #10 | Run identity; signal ID; rekaman observasi/semantik harga dan rentang; kontrak fill/biaya/asumsi; versi simulator; rekonstruksi hasil | Sebagian |
| FR-SAKSI-02 | saksi-stats | Bab 8, 12; ADR-022/023 | P0-C | Verifikasi FR-SAKSI-02 | Model biaya berversi; komponen/asumsi; kasus sensitivitas; run identity; hasil perhitungan | Sebagian |
| FR-SAKSI-03 | saksi-stats | Bab 8; ADR-019/023 | P0-C | Verifikasi FR-SAKSI-03 | Laporan metrik terpotong; dataset/periode; versi engine/simulator; kohor Primary terpisah | Sebagian |
| FR-SAKSI-04 | saksi-stats | Bab 8; ADR-023/024 | P0-C | Verifikasi FR-SAKSI-04 | Kasus ambigu/resolusi interval kecil; dataset; versi simulator; hasil test | Sebagian |
| FR-SAKSI-05 | saksi-stats | Bab 8; ADR-019/023/025 | P0-C | Verifikasi FR-SAKSI-05 | Run identity; kohor lolos/counterfactual/abstention; input/order/fill/biaya; hasil laporan terpisah | Sebagian |
| FR-SAKSI-06 | storage | Bab 8; ADR-023 | P0-C | Verifikasi FR-SAKSI-06; Bab 11.1 #7 | Ledger snapshot; signal/run IDs; versi skema/kode; rekonstruksi independen; hasil integritas | Sebagian |
| FR-SAKSI-07 | saksi-stats | Bab 8; ADR-023 | P0-C | Verifikasi FR-SAKSI-07 | Pemeriksaan integritas dua arah; dataset/run identity; versi kode; jumlah orphan dan status ambigu | Sebagian |
| FR-SAKSI-08 | saksi-stats | Bab 8; ADR-022/023/024 | P0-D | Verifikasi FR-SAKSI-08; Bab 11.2 | Protokol pra-uji; jendela in/out/walk-forward; dataset/rentang; trial registry; hasil statistik dan keterbatasan | Belum mulai |
| FR-RISK-01 | risk-event | Bab 12; ADR-023 | P0-B | Verifikasi FR-RISK-01 | Konfigurasi master rules berversi; percobaan perubahan bot; ledger record; hasil penolakan | Sebagian |
| FR-RISK-02 | risk-event | Bab 7–8, 12; ADR-023 | P0-B | Verifikasi FR-RISK-02 | Kasus hitung dan gap; versi rumus/konfigurasi; alokasi/exposure/tiga risiko; hasil test | Sebagian |
| FR-RISK-03 | risk-event | Bab 12; ADR-023 | P0-B | Verifikasi FR-RISK-03 | Konfigurasi batas berversi; kasus melewati alokasi; verdict; status asumsi belum final | Sebagian |
| FR-RISK-04 | risk-event | Bab 8, 12; ADR-023 | P0-B | Verifikasi FR-RISK-04 | Simulasi overlap; realized+floating PnL; soft/hard stop records; versi konfigurasi; asumsi angka | Sebagian |
| FR-RISK-05 | risk-event | Bab 12; ADR-023 | P0-B | Verifikasi FR-RISK-05 | Kasus RR setelah biaya; master rules version; verdict/ABSTAIN reason; hasil test | Sebagian |
| FR-RISK-06 | risk-event | Bab 7, 12; ADR-023 | P0-B | Verifikasi FR-RISK-06 | Kasus SL lebar; struktur/buffer; sizing/RR; verdict tanpa mempersempit SL | Sebagian |
| FR-RISK-09 | risk-event | Bab 8, 12; ADR-023 | P0-B | Verifikasi FR-RISK-09 | Model biaya provider/venue berversi; sumber ketentuan; laporan SAKSI/sizing; keterbatasan asumsi | Sebagian |
| FR-EVENT-01 | data | Bab 6, 9; ADR-020/023/024/025/026 | P0-A | Verifikasi FR-EVENT-01; Bab 11.1 #2, #8 | Kalender/availability samples forex, saham multi-bursa, crypto; availability vs kualitas data; timezone/DST; versi kalender/profile; hasil test | Sebagian |
| FR-EVENT-02 | risk-event | Bab 6–7; ADR-023/024/025 | P0-B | Verifikasi FR-EVENT-02 | Event samples per kelas; sumber dan timestamp lengkap; market condition terpisah; verdict; hasil test | Sebagian |
| FR-EVENT-03 | risk-event | Bab 7, 12; ADR-023/025 | P0-B | Verifikasi FR-EVENT-03 | Jendela lockout uji; signal hipotetis ID; verdict; bukti nol sinyal eksekutabel | Sebagian |
| FR-EVENT-05 | risk-event | Bab 7–8; ADR-023/024/025 | P0-B | Verifikasi FR-EVENT-05 | Sampel metadata sinyal; sesi/jarak event/kelas/kondisi; laporan potongan SAKSI; versi skema | Sebagian |
| FR-EVENT-07 | data | Bab 6; ADR-020/023/024/025/026 | P0-A | Verifikasi FR-EVENT-07 | Kalender per pasar/bursa; provider/lisensi; event relevance samples; status deferred/fail-closed | Sebagian |
| FR-EVENT-08 | data | Bab 6; ADR-020/023/024/025/026 | P0-A | Verifikasi FR-EVENT-08; Bab 11.1 #8 | Kalender universal samples; relevansi per listing/instrumen; provider status; waktu kejadian/publikasi/diterima/tersedia; dampak; keterbatasan | Belum mulai |
| FR-BOT-01 | apps/worker | Bab 9; ADR-020/023/024 | P0-B | Verifikasi FR-BOT-01; Bab 11.1 #9 | Report samples tiga kelas; job/report IDs; versi skema; pemeriksaan izin tanpa jalur order | Belum mulai |
| FR-BOT-02 | apps/worker | Bab 9; ADR-020/023/024 | P0-B | Verifikasi FR-BOT-02 | Skenario availability/pasar tutup/crypto; job records; percobaan bypass Event/Risk; hasil penolakan | Belum mulai |
| FR-BOT-04 | apps/worker | Bab 9; ADR-023/024 | P0-B | Verifikasi FR-BOT-04 | Registry tim/petugas; izin/cakupan/heartbeat; job tak terdaftar/di luar izin; hasil penolakan | Belum mulai |
| FR-BOT-05 | domain | Bab 9; ADR-023/024 | P0-B | Verifikasi FR-BOT-05 | Contract tests job/report; hash/idempotency/retry/timeout/cancel cases; versi skema; evidence refs | Belum mulai |
| NFR-01 | apps/worker | Bab 12; ADR-023 | P0-A | Verifikasi NFR-01 | Audit workspace/artefak; metode pemindaian; versi kode/artefak; hasil nol secret teks biasa; keterbatasan cakupan | Belum mulai |
| NFR-02 | apps/desktop | Bab 11, 12; ADR-023 | P0-A | Verifikasi NFR-02 | Daftar isi artefak rilis; checklist packaging; versi artefak; hasil audit duplikasi | Belum mulai |
| NFR-04 | risk-event | Bab 6, 12; ADR-023/024/026 | P0-A | Verifikasi NFR-04 | Injeksi data basi/provider unavailable/state tak terverifikasi; availability vs kualitas data; verdict/penghentian tercatat; versi konfigurasi; hasil test | Sebagian |
| NFR-05 | storage | Bab 8, 12; ADR-023/024 | P0-C | Verifikasi NFR-05; Bab 11.1 #7 | Ledger records; keputusan/transisi/konfigurasi samples; rekonstruksi; versi skema/kode | Sebagian |
| NFR-07 | data | Bab 6, 9; ADR-023/024/026 | P0-A | Verifikasi NFR-07; Bab 11.1 #2 | Simulasi putus feed; gap/provider-unavailable vs pasar tutup; jendela rekaman; versi recorder/konfigurasi; bukti tanpa data pengisi | Sebagian |

## 8. Kebutuhan Non-Fungsional

Model NFR bertahap (`ADR-027`) membedakan waktu pemberlakuan dari status requirement, milestone, dan gerbang:

| Status NFR | Makna |
|---|---|
| `REQUIRED` | Kontrak dasar Tier 1 yang sudah berlaku sejak P0 |
| `PHASE_GATED` | Tier 2; wajib selesai sebelum fase/fitur terkait diaktifkan, bukan blocker P0 sebelum fase itu |
| `SCALE_TRIGGERED` | Tier 3; baru ditetapkan setelah kebutuhan skala terbukti melalui pengukuran |
| `VERIFIED` | Acceptance telah dibuktikan dengan evidence yang sesuai; status ini tidak diberikan hanya karena requirement tertulis atau kode tersedia |

Tier 1 mencakup perlindungan secret, fail-closed proporsional, audit keputusan/konfigurasi, gap tanpa data palsu, artefak rilis teraudit, pencatatan error/timeout/retry/cancellation, dan perlindungan data/evidence dari penimpaan diam-diam. Fail-closed dibatasi pada operasi terdampak; keputusan berisiko tidak boleh berjalan dengan state invalid, tetapi kegagalan satu operasi tidak otomatis menghentikan seluruh sistem tanpa alasan.

Target numerik Tier 2/Tier 3 wajib mendokumentasikan workload/dataset, perangkat/lingkungan, versi kode/konfigurasi, metode pengukuran, hasil aktual, target, dan keterbatasan. Tanpa dasar itu target hanya `proposed`, bukan acceptance terbukti. Parquet/DuckDB tidak otomatis wajib; penggunaannya mengikuti workload dan keterbatasan SQLite yang terukur.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| NFR-01 | P0 | Larangan keamanan eksplisit: secret, token, dan kredensial tidak pernah disimpan sebagai teks biasa di file konfigurasi, tutorial, journal, laporan, atau artefak rilis; tidak ada file token backup di paket. Secret hanya di credential store sistem operasi. | Audit artefak dan workspace menemukan nol secret teks biasa; pemindaian pola kredensial bersih. | PE-45 Reject sebagai larangan, FE-53 |
| NFR-02 | P0 | Larangan packaging eksplisit: artefak rilis tidak membawa output build terduplikasi (bin/obj, Debug/Release ganda, multi-architecture tak perlu) dan daftar isi artefak dapat diaudit sebelum rilis. | Daftar isi artefak rilis diperiksa terhadap checklist packaging bersih. | PE-44 Reject sebagai larangan |
| NFR-03 | P1 | Token antarbot berumur pendek dan berscope sempit; secret tidak masuk journal atau laporan. | Token uji kedaluwarsa ditolak; journal sampel bebas secret. | FE-53 |
| NFR-04 | P0 | Fail-closed proporsional pada data basi dan state tidak terverifikasi: operasi terdampak berhenti/ditolak dan sinyal eksekutabel tidak diterbitkan dari state invalid, bukan menebak; penghentian tidak otomatis meluas ke seluruh sistem tanpa alasan. Mismatch reconciliation adalah perilaku P1 yang selaras dengan FR-RISK-14 dan bukan syarat gerbang P0. | Injeksi data basi dan state tak terverifikasi menghasilkan penghentian tercatat pada jalur P0. | FE-13, PE-35, PE-40 |
| NFR-05 | P0 | Auditabilitas: setiap keputusan, transisi state, perubahan konfigurasi, dan hasil dapat ditelusuri ke record ledger beridentitas dan bertimestamp. | Sampel keputusan direkonstruksi hanya dari ledger. | FE-10, FE-11 |
| NFR-06 | P1 | Pemisahan riset dan eksekusi ditegakkan oleh izin, bukan konvensi: komponen riset tidak memiliki kredensial atau jalur order. | Pemeriksaan izin komponen riset menunjukkan tidak ada jalur order. | FE-03 |
| NFR-07 | P0 | Keandalan perekaman: kegagalan perekaman harga terdeteksi dan tercatat sebagai gap; gap tidak diisi data karangan. | Simulasi putus feed menghasilkan gap tercatat tanpa data pengisi. | PE-23 |
| NFR-08 | P2 | Komponen lokal yang melayani UI/adapter hanya mendengarkan antarmuka lokal kecuali ada keputusan eksplisit pengguna dengan autentikasi. | Pemeriksaan listener menunjukkan tidak ada paparan publik bawaan. | PE-02, PE-26 |
| NFR-09 | P1 | Backup dan recovery database/ledger teruji sebelum penggunaan operasional berkelanjutan; backup tidak menimpa evidence dan pemulihan mempertahankan identitas/relasi record. | Latihan restore pada salinan terisolasi membuktikan record, hash/relasi, dan keterbatasan pemulihan. | Keputusan owner 16 Des 2026 |
| NFR-10 | P1 | Retensi raw/normalized/derived dan evidence ditetapkan sebelum recording jangka panjang, termasuk kelas data, masa simpan, arsip, penghapusan terotorisasi, dan dampak reproduksibilitas. | Kebijakan retensi berversi dan uji arsip/penghapusan menunjukkan evidence yang wajib dipertahankan tidak hilang diam-diam. | Keputusan owner 16 Des 2026 |
| NFR-11 | P1 | Batas sumber daya worker (CPU, memori, konkurensi job/adapter, antrean, dan backpressure) ditetapkan sebelum banyak adapter/job berjalan bersamaan; kelebihan beban ditolak/ditunda tercatat, bukan menghilangkan job/evidence. | Uji beban terkontrol menunjukkan batas, backpressure, dan pencatatan job tertunda/ditolak. | Keputusan owner 16 Des 2026 |
| NFR-12 | P1 | Target waktu pemrosesan hanya ditetapkan dari workload P0-A/P0-B terukur; pengukuran awal boleh berjalan paralel dengan P0-A/P0-B, tetapi target tanpa dossier pengukuran bukan acceptance. | Dossier workload/dataset, lingkungan, versi, metode, hasil aktual, target, dan keterbatasan diperiksa. | Keputusan owner 16 Des 2026 |
| NFR-13 | P1 | Pemulihan job dan ledger setelah crash/restart dibuktikan sebelum worker berjalan tanpa pengawasan; job tidak hilang, tidak berduplikasi sebagai evidence baru, dan status akhir tidak ditulis ulang diam-diam. | Uji crash/restart dan retry menunjukkan idempotency, heartbeat, status, dan rekonstruksi ledger. | Keputusan owner 16 Des 2026 |
| NFR-14 | P1 | Kebutuhan skala Tier 3 (throughput tick/order book, latensi ujung-ke-ujung, instrumen/venue/job bersamaan, ukuran/query database, Parquet/DuckDB, retensi/biaya, availability/recovery, CPU/memori/jaringan) hanya menjadi requirement terukur setelah pemicu skala dan pengukuran aktual tersedia. | Dossier pemicu dan pengukuran lengkap mendasari target; tanpa dossier tidak ada klaim kapasitas/latensi/availability. | Keputusan owner 16 Des 2026 |


### 8.1 Tata kelola NFR bertahap

| ID | Tier/status awal | Pemilik implementasi | Milestone utama | Gerbang pemberlakuan | Evidence wajib |
|---|---|---|---|---|---|
| NFR-01, NFR-02, NFR-04, NFR-07 | Tier 1 / `REQUIRED` | Sesuai matriks Bab 7.8 | P0-A | Sejak P0 | Sesuai matriks Bab 7.8 |
| NFR-05 | Tier 1 / `REQUIRED` | `storage` | P0-C | Sejak P0 | Sesuai matriks Bab 7.8 |
| NFR-03 | Tier 2 / `PHASE_GATED` | `apps/worker` | P1 | Sebelum Manager multi-agent/execution | Uji token kedaluwarsa/scope dan journal bebas secret |
| NFR-06 | Tier 2 / `PHASE_GATED` | `apps/worker` | P1 | Sebelum permission system/execution | Audit izin research/UI tanpa kredensial/jalur order |
| NFR-08 | Tier 2 / `PHASE_GATED` | `apps/desktop` | P2 | Sebelum desktop/IPC atau listener dibuka | Audit listener dan autentikasi |
| NFR-09 | Tier 2 / `PHASE_GATED` | `storage` | P1 | Sebelum operasional berkelanjutan | Latihan backup/restore terisolasi |
| NFR-10 | Tier 2 / `PHASE_GATED` | `storage` | P1 | Sebelum recording jangka panjang | Kebijakan retensi berversi dan uji arsip/penghapusan |
| NFR-11 | Tier 2 / `PHASE_GATED` | `apps/worker` | P1 | Sebelum banyak adapter/job bersamaan | Uji beban/backpressure terkontrol |
| NFR-12 | Tier 2 / `PHASE_GATED` | `apps/worker` | P1 | Setelah workload P0-A/P0-B terukur | Dossier pengukuran dan target |
| NFR-13 | Tier 2 / `PHASE_GATED` | `storage` | P1 | Sebelum worker tanpa pengawasan | Uji crash/restart/retry/rekonstruksi |
| NFR-14 | Tier 3 / `SCALE_TRIGGERED` | `apps/worker` | P1 | Setelah pemicu skala terbukti | Dossier pemicu, pengukuran, target, keterbatasan |
| FR-BOT-21 | `PHASE_GATED` | `apps/desktop` | P1 | Sebelum desktop/permission system | Skenario dua mode, evidence/keputusan sama, bypass ditolak |

`VERIFIED` hanya menggantikan status pemberlakuan setelah acceptance dan evidence diperiksa. NFR `PHASE_GATED`/`SCALE_TRIGGERED` yang belum waktunya tidak dihitung sebagai kegagalan P0; prasyarat keselamatan/integritas tetap wajib selesai sebelum fitur terkait diaktifkan.

## 9. Kebutuhan Data

1. **Data universal (fondasi P0):** registry dan jalur data forex, saham global, dan crypto yang diprioritaskan mengikuti kontrak Bab 7.1/ADR-026. Sampel EURUSD, GBPUSD, USDJPY, XAUUSD hanya contoh validasi lama, bukan kewajiban bid/ask untuk semua adapter atau batas produk. Setiap adapter menyatakan observasi yang disediakan, semantik harga, satuan volume/turnover, kedalaman order book bila ada, capability, dan keterbatasan. Mid-only/close-only tidak cukup untuk klaim fill/hasil setelah biaya tanpa transformasi serta asumsi eksplisit. Provider final belum dipilih dan wajib diverifikasi lisensi, kelengkapan, gap, timezone/DST, timestamp, serta kualitas observasi/biaya sebelum dataset dinyatakan layak P0-A.
2. **Saham global:** data historis dan perekaman berinterval untuk listing bursa yang diprioritaskan tanpa batasan negara; IDX adalah salah satu contoh adapter. Instrumen kanonis/perusahaan dibedakan dari listing tiap bursa; ISIN, simbol provider, mata uang harga/penyelesaian, volume/turnover bersatuan, sesi, lot, fraksi harga, batas harga, indeks bursa, serta corporate action/suspensi/perubahan kontrak dicatat sesuai profil venue. Pekerjaan parser/vertical slice IDX yang sudah ada dipertahankan sebagai fondasi adapter; status historis pekerjaan IDX lama tetap belum PASS dan bukan batas saham global. Sumber resmi/berlisensi dan ketentuan tiap bursa wajib diverifikasi sebelum adapter-nya dinyatakan siap.
3. **Kualitas data:** setiap dataset menyebut sumber, rentang, interval/periode, basis harga, satuan, zona waktu asal, capability/keterbatasan adapter, dan status kelengkapan. Availability pasar/venue terpisah dari kualitas data. Data hilang saat pasar terbuka adalah `GAP`/`PROVIDER_UNAVAILABLE`; pasar tutup bukan data cacat. Bid/ask/mid/last/OHLC/adjusted close/reference price tidak dipertukarkan tanpa transformasi tertulis; `null` dan `not_applicable` beralasan dibedakan (FR-DATA-06).
4. **Identitas dan lapisan record:** market data dan account data dibedakan sesuai FR-DATA-04. Raw immutable; normalized merujuk raw/provider/versi adapter/timestamp; derived merujuk input/versi algoritma; koreksi adalah record baru berelasi dengan record lama. Record market data tidak diwajibkan membawa identitas akun.
5. **Retensi evidence:** snapshot bukti, metadata sinyal, transisi state, dan hasil SAKSI disimpan append-only agar kualitas engine dapat dinilai ulang di masa depan.

6. **Kalender universal (fondasi P0):** event bank sentral, makro, bursa, emiten, dan crypto yang relevan per pasar/listing, masing-masing dengan jadwal serta waktu kejadian/publikasi/diterima/tersedia/validitas, level dampak, relevansi, dan kelas event (FR-EVENT-08). Koreksi jadwal tidak menimpa versi yang tersedia pada keputusan historis. Sumber data belum dipilih; akses API, lisensi, dan kualitas timestamp wajib diverifikasi. Kalender tiap bursa mengikuti FR-EVENT-07; IDX hanya salah satu contoh.
7. **Berita (P0 metadata konteks):** headline, sumber, waktu kejadian/publikasi/diterima/tersedia, dan instrumen/listing terkait untuk evidence ledger (FR-DATA-09). Berita yang baru tersedia sesudah `decision_time` tidak boleh masuk keputusan historis tersebut. Isi/opini berita bukan data sinyal P0. Sumber data belum dipilih; lisensi redistribusi/penyimpanan headline dan kualitas timestamp masuk Open Decisions.
8. **Market Discovery/Top Mover (fondasi P0):** prioritas penelitian beralasan dan peringkat konteks untuk forex, saham global, dan crypto dalam jendela eksplisit beserta snapshot bertimestamp (FR-RESEARCH-16, FR-RESEARCH-17). Top Mover bukan pemicu entry dan bukan satu-satunya alasan prioritas.

## 10. Integrasi

- **Skill `market-intelligence`** yang sudah terpasang di workspace Muse adalah kemampuan pendukung riset (routing aset, data teknikal, metodologi makro/thesis), bukan produk AIGES dan bukan pengganti PRD ini. Keterbatasannya dicatat jujur: data Yahoo Finance publik unofficial, forex tanpa bid/ask, layer berita/makro belum teruji live.
- **Provider data per pasar:** belum semuanya dipilih/dibuktikan. Kandidat dan status bukti awal: Dukascopy baru lolos probe akses/decoding satu jam 15 Desember 2026 12:00 UTC untuk EURUSD (5.256 tick, median spread 0,2 pip), GBPUSD (5.393 tick, 0,6 pip), USDJPY (5.125 tick, 0,4 pip), dan XAUUSD (14.062 tick, median spread USD 0,40); probe ini bukan validasi dataset, lisensi, kelengkapan, atau gap. OANDA adalah pembanding candle bid/ask/mid yang membutuhkan akun/token dan terikat provider; HistData adalah pembanding tick bid/ask dengan timezone EST tanpa DST, tanpa warranty/sertifikasi, dan keterbatasan lisensi yang harus dicatat; Yahoo hanya mid/last sehingga tidak cukup untuk spread/fill atau klaim setelah biaya.
- **Provider data saham/sekuritas per bursa:** dipilih dan diverifikasi per adapter, termasuk IDX sebagai salah satu contoh; integrasi eksekusi adalah tahap akhir (Bab 13).
- **Provider eksekusi forex/logam:** dipilih ulang dengan contract test akun demo pada tahapnya; daftar provider lama bukan roadmap bawaan (FE-40 Defer).
- **Adapter MT5** bersifat opsional dan tahap kemudian (FR-BOT-18), dengan ketergantungan terminal yang dinyatakan eksplisit.
- **Provider kalender, berita, dan discovery per pasar:** belum semuanya dipilih/dibuktikan. Pemilihan wajib memverifikasi akses API, lisensi pemakaian/penyimpanan, dan kualitas timestamp sumber; tidak ada asumsi bahwa aplikasi pihak ketiga yang menjadi referensi visual pengguna menyediakan akses yang boleh dipakai.
- **Alert operator** (Telegram/Discord) untuk status dan safeguard, bukan otoritas eksekusi (FR-BOT-12).
- **AI/MCP** hanya observasi/analisis bila kelak dipakai (FR-BOT-20).

## 11. Kriteria Penerimaan

Ada tiga jenis kelulusan yang tidak boleh disamakan:

| Kelulusan | Yang dibuktikan | Yang tidak dibuktikan |
|---|---|---|
| **Technical PASS** | Data, simulator, ledger, dan perhitungan berjalan benar | Pattern memiliki nilai prediktif |
| **Simulation Assumption Validity** | Asumsi fill, latency, biaya, resolusi data, gap, suspensi, corporate action, dan ambiguitas dinyatakan eksplisit, berversi, konservatif, dan diuji sensitivitasnya | Asumsi tersebut pasti sama dengan eksekusi pasar nyata |
| **Statistical PASS** | Strategi memiliki bukti edge yang cukup kuat dan stabil setelah biaya | Profit masa depan terjamin |

Pipeline yang berjalan sempurna dengan pattern tanpa edge adalah Technical PASS dan Statistical FAIL. Simulasi yang rapi dengan asumsi fill optimistis dapat lulus teknis tetapi gagal Simulation Assumption Validity. Hasil simulasi tidak otomatis membuktikan edge di pasar nyata. Urutan wajib: Technical PASS dan Simulation Assumption Validity dulu, baru penilaian Statistical PASS bermakna.

### 11.1 Technical PASS — gerbang P0-A s.d. P0-C

1. Registry universal forex/saham global/crypto terdefinisi dan berversi dengan instrumen kanonis terpisah dari listing/kontrak venue; masing-masing kelas mempunyai instrumen nyata dengan metadata benar dan data nyata dari adapter, bukan fixture kosong; capability/keterbatasan adapter eksplisit; discovery mencatat prioritas/non-prioritas beralasan (FR-EVIDENCE-01, FR-EVIDENCE-02, FR-RESEARCH-01, FR-RESEARCH-02).
2. Availability dan data nyata tiga kelas terbukti sesuai karakteristiknya—termasuk sesi/spread bid/ask forex bila disediakan, bursa/jam/corporate action/likuiditas saham, serta perdagangan berkelanjutan/biaya/likuiditas crypto—dengan identitas berlapis, observasi/semantik harga spesifik sumber, availability terpisah dari kualitas data, timestamp PIT lengkap, raw/normalized/derived berelasi, dan gap eksplisit, bukan data karangan (FR-EVIDENCE-01, FR-EVIDENCE-02, FR-DATA-01 s.d. FR-DATA-06, NFR-07). Smoke test teknis bukan validasi dataset historis atau statistik.
3. Seluruh sinyal bermetadata lengkap menurut jenis keputusannya dan masuk evidence ledger: sinyal berkandidat—termasuk `SIGNAL_CANDIDATE` yang ditolak Risk atau terkena Event `LOCKOUT`—membawa entry zone/SL/TP kandidat, `ABSTAIN_NO_SETUP` membawa field `null`/`not_applicable` beralasan tanpa nilai sintetis (FR-RESEARCH-07, FR-RESEARCH-09, FR-SAKSI-05, FR-SAKSI-06).
4. Hasil setiap sinyal selesai direkonstruksi SAKSI dari rekaman harga menurut kontrak Bab 7.3.1, setelah model biaya provider yang dinyatakan eksplisit, termasuk kasus uji long/short, gap melewati SL, TP/SL satu candle, rollover/swap, penghentian kuotasi, dan unfilled; Primary Signal Quality dan Primary Portfolio-Constrained terisolasi (FR-SAKSI-01, FR-SAKSI-02, FR-SAKSI-04).
5. Nol pelanggaran master rules dan nol sinyal eksekutabel saat lockout selama periode uji teknis, dibuktikan pada level portofolio: posisi overlap, modal tersedia, exposure agregat, floating+realized PnL, urutan deterministik sinyal bertimestamp sama, dan soft/hard stop daily loss limit bekerja menurut kontrak portfolio simulation (FR-RISK-01 s.d. FR-RISK-06, FR-RISK-09, FR-EVENT-03, Bab 7.3.1 poin 12).
6. Audit keamanan/packaging bersih: nol secret teks biasa dan nol artefak build terduplikasi (NFR-01, NFR-02).
7. Rekonstruksi independen dari ledger menghasilkan hasil yang sama persis untuk sampel sinyal yang diaudit (Bab 7.3.1 poin 13).
8. Batas konteks P0 terbukti per kelas pasar: availability, kalender/event, dan biaya relevan dievaluasi sesuai profil pasar/venue atau berstatus `deferred_no_provider` secara eksplisit dan fail-closed sesuai kontraknya tanpa `LOCKOUT` otomatis (FR-EVIDENCE-01, FR-EVIDENCE-02, FR-EVENT-01, FR-EVENT-08); Berita Metadata bersifat opsional P0 di ledger tanpa pernah menjadi input sinyal (FR-DATA-09); Top Mover bukan pemicu entry.
9. **Exit operasional tiga kelas:** forex, saham, dan crypto masing-masing membuktikan alur registry → data nyata → availability → Discovery beralasan → Research Report bersumber/berbukti → Event/Risk → evidence yang dapat ditelusuri. Mengambil harga atau mendaftarkan instrumen saja tidak cukup (FR-EVIDENCE-01, FR-EVIDENCE-04).
10. **Exit mendalam adapter utama:** adapter terpilih berdasarkan kualitas data membuktikan ResearchSignal dan siklus evaluasinya, Pre-Signal Observation Snapshot, Trade Proposal hipotetis/non-eksekusi beserta evaluasi Event/Risk, pencatatan SAKSI, MFE/MAE, expectancy setelah biaya, dan metrik relevan (FR-EVIDENCE-03). Exit ini terpisah dari exit operasional dua kelas lain.

### 11.2 Statistical PASS — gerbang P0-D

Statistical PASS pada P0 dinilai untuk jalur mendalam adapter utama per kombinasi versi engine × pattern, dan dilaporkan terpotong per regime dan sesi/availability yang relevan. Dua kelas pasar lain tidak wajib Statistical PASS pada P0 sesuai FR-EVIDENCE-04; hasil operasionalnya tidak boleh digabung untuk mengklaim Statistical PASS lintas kelas. Metodologi anti false discovery berikut mengikat sebelum angka ambang apa pun ditetapkan: **hipotesis pattern, baseline pembanding, jendela in-sample/out-of-sample, dan metode statistik (termasuk metode confidence interval dan koreksi multiple testing) dikunci tertulis sebelum pengujian dimulai**; perubahan sesudah melihat hasil menciptakan pengujian baru yang wajib memakai data out-of-sample yang belum tersentuh. Semakin banyak kombinasi pattern × regime × sesi yang diuji, semakin besar peluang satu kombinasi tampak profitable secara kebetulan, sehingga pemilihan pattern/regime/sesi sesudah melihat hasil tanpa koreksi multiple testing dilarang. Seluruh kriteria berikut wajib terpenuhi; angka ambang yang belum diputuskan pengguna ditandai **[menunggu keputusan]** dan menjadi kontrak Bab 11.3 sebelum demo/canary:

1. **Sampel minimum:** jumlah sinyal selesai (terisi, bukan unfilled) per pattern ≥ **[menunggu keputusan]**, dan per regime/sesi yang diklaim ≥ **[menunggu keputusan]**. Kombinasi di bawah sampel minimum berstatus "bukti belum cukup", bukan PASS dan bukan FAIL.
2. **Expectancy setelah biaya:** expectancy dalam R menurut kontrak Bab 7.3.1 positif, dengan confidence interval yang batas bawahnya > 0 pada tingkat kepercayaan **[menunggu keputusan]**. Metode interval wajib memperhitungkan ketergantungan antar-sinyal (mis. block-bootstrap per tanggal/periode perdagangan), bukan bootstrap per trade yang mengasumsikan sinyal saling bebas dan menghasilkan interval terlalu optimistis. Winrate saja tidak pernah cukup.
3. **Baseline pembanding dan multiple testing:** expectancy dan drawdown lebih baik daripada baseline sederhana yang dikunci sebelum pengujian (mis. baseline pasif/arah sederhana pada universe yang sama dan/atau pattern acak dengan frekuensi sama); baseline tidak dipilih atau diganti sesudah melihat hasil. Klaim atas kombinasi pattern × regime × sesi wajib melewati perlindungan multiple testing yang dikunci pra-uji (koreksi atas seluruh kombinasi yang diuji, bukan hanya kombinasi yang dilaporkan); kombinasi terbaik dari banyak pengujian tanpa koreksi bukan bukti edge.
4. **Stabilitas antarperiode:** hasil tidak bergantung pada satu periode; expectancy per sub-periode walk-forward dilaporkan dan tidak ada sub-periode yang menyumbang lebih dari **[menunggu keputusan]**% total profit.
5. **Degradasi out-of-sample:** expectancy out-of-sample tidak turun lebih dari **[menunggu keputusan]**% terhadap in-sample, dan tetap positif setelah biaya (FR-SAKSI-08).
6. **Drawdown:** maximum drawdown kurva R kumulatif dan kerugian beruntun terpanjang berada dalam batas **[menunggu keputusan]** yang konsisten dengan daily loss limit master rules.
7. **Kejujuran ambiguitas:** proporsi hasil ambigu-konservatif dan unfilled dilaporkan; Statistical PASS tidak boleh bergantung pada pengecualian hasil ambigu dari perhitungan.
8. **Multi-periode dan multi-regime:** penilaian memakai data multi-periode yang mencakup lebih dari satu kondisi regime global dan dilaporkan per instrumen/sesi/regime/versi; korelasi USD antar-instrumen tidak dihitung sebagai bukti independen penuh dan ketergantungan antar-sinyal wajib tercermin pada metode interval/resampling. Satu sesi atau satu bulan baik tidak pernah menjadi Statistical PASS.

Statistical PASS membuktikan bukti edge historis yang cukup kuat untuk dipertimbangkan ke tahap promosi. Statistical PASS **tidak** membuktikan profitabilitas masa depan dan tidak otomatis mengizinkan eksekusi live.

### 11.3 Kontrak promosi engine

Kriteria promosi bukan lagi sekadar Open Decision; strukturnya adalah kontrak berikut. Angka yang ditandai **[menunggu keputusan]** wajib ditetapkan pengguna sebelum demo/canary dibuka; selama angka belum ditetapkan, promosi dilarang.

1. Versi engine hanya dapat naik tahap (research → shadow → demo → canary → live) bila Technical PASS dan Statistical PASS untuk versi persis itu tercatat di ledger.
2. Setiap kenaikan tahap membutuhkan: sampel minimum tahap itu, expectancy setelah biaya dengan confidence interval sesuai Bab 11.2, batas drawdown tahap itu, dan periode observasi minimum tahap itu — seluruhnya **[menunggu keputusan]** per tahap.
3. Perubahan parameter, pattern, model biaya, atau kontrak simulator menciptakan versi baru yang mengulang pembuktian dari shadow; versi lama tidak mewariskan kelulusan.
4. Engine yang kualitas berjalannya menembus batas drift **[menunggu keputusan]** masuk karantina, alokasi nol, dan hanya dapat kembali melalui pembuktian ulang.
5. Promosi ke canary/live juga mensyaratkan master rules final ditetapkan pengguna, token otorisasi dan kill switch terbukti (FR-RISK-10, FR-RISK-11), reconciliation terbukti (FR-RISK-14), dan dry-run anti-bypass lulus (FR-BOT-10).
6. Keputusan promosi adalah keputusan pengguna yang tercatat dengan rujukan laporan SAKSI; tidak ada promosi otomatis oleh bot, Leader, atau Calibration Lab.

### 11.4 Kriteria per kelompok (P1/P2)

- **FR-DATA:** bar multi-interval dan replay laboratorium konsisten atau selisihnya terlaporkan.
- **FR-RESEARCH:** profile registry, lifecycle sinyal lengkap, penggabungan opini berbobot OOS menghasilkan ABSTAIN saat konflik; konteks regime tercatat pada snapshot; hipotesis sentimen/reaksi berita hanya aktif bila terbukti menambah edge out-of-sample (FR-RESEARCH-15); Market Discovery/Top Mover universal berstatus prioritas penelitian, bukan pemicu entry (FR-RESEARCH-02, FR-RESEARCH-16, FR-RESEARCH-17).
- **FR-SAKSI:** Calibration Lab, status promosi, skenario pipeline lengkap, drift memicu karantina; Monte Carlo dan Strategy Lab tidak mengubah profile aktif tanpa promosi.
- **FR-RISK:** partial TP/trailing terbukti sebagai varian atau ditolak; token single-use/expiry, kill switch, emergency exit dalam envelope, dan reconciliation mismatch terbukti pada dry-run/demo.
- **FR-EVENT:** kalender/sesi IDX adapter (FR-EVENT-07) dan perubahan kriteria klasifikasi global hanya dengan versi aturan, keputusan pengguna, dan bukti dampak SAKSI.
- **FR-BOT:** Bot Research dan job desk, registry, kontrak antarbot, safeguard bertingkat, dan dry-run anti-bypass terbukti; UI tanpa jalur order langsung.

## 12. Risiko dan Batasan

| Risiko/batasan | Dampak | Mitigasi dalam PRD ini |
|---|---|---|
| Sumber data global final belum dipilih dan kualitas/kelengkapan observasi historis dan capability adapter belum terverifikasi; probe Dukascopy satu jam bukan validasi dataset | Hasil SAKSI dapat bias oleh data buruk | Validasi dataset, lisensi, gap, timezone/DST, serta observasi/semantik harga/satuan/capability provider sebelum P0-A dinyatakan layak (Bab 9, Bab 14) |
| Korelasi USD membuat empat instrumen tampak lebih independen daripada kenyataannya | Bukti statistik terlalu optimistis | Laporan per instrumen/sesi/regime dan resampling yang memperhitungkan ketergantungan antar-sinyal |
| Regulasi bursa/venue (batas gerak, fraksi harga, biaya/pajak/fee) berubah atau salah diingat | Sinyal tidak dapat dieksekusi; biaya salah hitung | Angka regulasi diverifikasi dari sumber resmi, tidak ditulis dari ingatan |
| Overfitting pattern dan parameter | Kualitas semu yang runtuh out-of-sample | Walk-forward, purged validation, degradasi OOS, promosi bergerbang (FR-SAKSI-08 s.d. FR-SAKSI-10) |
| Biaya transaksi menghabiskan target scalping kecil | Expectancy negatif meski winrate tinggi | Model biaya eksplisit per provider/sekuritas; expectancy setelah biaya sebagai metrik utama |
| Angka asumsi pengguna (30%, 5–10%, 2%) diperlakukan sebagai final | Risiko modal tidak sesuai bukti | Ditulis sebagai asumsi wajib validasi; angka final di Open Decisions |
| Warisan referensi belum terverifikasi (source ForexEngine lama belum diperiksa; PEARL hanya inspeksi statis) | Requirement mengontrakkan hal yang belum terbukti | Gerbang Adopt/Adapt/Reject/Defer; status bukti dicatat di matriks |
| Kebocoran secret dan packaging kotor meniru referensi | Kompromi akun dan artefak | Larangan eksplisit NFR-01 dan NFR-02 dengan audit |
| Menganggap cakupan universal berarti semua adapter/provider sudah siap atau mengejar cakupan tanpa bukti data | Fokus bukti pertama buyar, overfitting | Registry universal + prioritas kesiapan adapter; klaim PASS per pasar/provider terpisah |
| Discovery/berita/Top Mover berubah menjadi pemicu entry atau alat mengejar harga | Bias opini analis terimpor ke sinyal; harga yang sudah bergerak dikejar | Berita P0 hanya metadata konteks (FR-DATA-09), sentimen P1 sebagai hipotesis teruji SAKSI (FR-RESEARCH-15); Discovery hanya prioritas beralasan, mencatat non-prioritas, dan dievaluasi terhadap bias gerakan (FR-RESEARCH-02, FR-RESEARCH-16, FR-RESEARCH-17) |
| Sumber kalender/berita/discovery tidak berlisensi atau timestamp-nya buruk | Event Gate dan rekonstruksi SAKSI tidak sah | Sumber belum dipilih dan wajib diverifikasi akses, lisensi, dan kualitas timestamp-nya (Bab 9, Bab 14) |
| Eksekusi live sebelum gerbang bukti | Modal menanggung kualitas engine yang belum terbukti | Roadmap bergerbang Bab 13; mode observe/shadow/demo sebelum live |

## 13. Tahapan Produk Berbasis Gerbang Bukti

Tahap berikutnya hanya dibuka oleh bukti tahap sebelumnya, bukan oleh tanggal. Urutan yang mengikat: **data valid → research valid → sinyal valid → SAKSI valid → edge terbukti → risk promotion → demo → live**. Penjabaran operasional per tahap dan kriteria masuk/keluarnya berada di [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) dan [`roadmap/milestones/`](roadmap/milestones/) (keduanya tunduk pada PRD ini).

1. **P0-A Data, registry & integritas universal:** satu jalur data nyata pada masing-masing forex, saham, dan crypto; identitas kanonis vs listing/venue, observasi/semantik harga spesifik sumber, Market Profile berversi, availability vs kualitas data, raw/normalized/derived, PIT, capability adapter, provenance, dan pemilihan adapter mendalam berdasarkan kualitas data; sampel lama bukan batas.
2. **P0-B Discovery, tim & research baseline:** tiga kelas menghasilkan Discovery beralasan, Research Report, dan evaluasi Event/Risk; adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis.
3. **P0-C — SAKSI valid:** jalur mendalam dinilai kontrak simulator Bab 7.3.1 termasuk snapshot, MFE/MAE, expectancy setelah biaya, pemisahan Primary, dan rekonstruksi hasil. Dua kelas lain menyelesaikan bukti operasional sampai evidence tanpa kewajiban kedalaman SAKSI sama. Tanpa entry nyata.
4. **P0-D — Edge terbukti:** adapter mendalam dievaluasi out-of-sample terhadap baseline menurut Statistical PASS (Bab 11.2), dengan batas sampel/asumsi eksplisit. Keluaran yang sah termasuk "edge tidak terbukti"; hasil negatif menghentikan promosi, bukan memicu penambahan fitur.
5. **Risk promotion:** kontrak promosi Bab 11.3 dilengkapi angkanya oleh pengguna; token otorisasi, kill switch, reconciliation, dan dry-run anti-bypass dibuktikan (P1).
6. **P1 Pendalaman cakupan & operasional:** menambah/memperdalam adapter forex, bursa saham global, dan crypto berdasarkan kesiapan data; Calibration Lab, otomasi Manager, lifecycle, dan kontrol keselamatan. Kualitas tiap pasar/instrumen dinilai SAKSI terpisah; pola satu pasar tidak otomatis sah di pasar lain.
7. **Demo/canary:** hanya untuk versi engine yang memenuhi kontrak promosi.
8. **Live:** hanya setelah gerbang demo/canary lolos dan master rules final ditetapkan pengguna. Live bukan tujuan otomatis roadmap ini.

Jangan membangun trading system yang terlihat canggih sebelum research engine terbukti memiliki edge. Penyederhanaan P0 membatasi apa yang wajib dibangun sebelum ada bukti, bukan membatasi kemampuan akhir AIGES.

## 14. Keputusan Terbuka

Keputusan owner universal bukan open decision: forex, saham global tanpa batasan negara/bursa, dan crypto adalah cakupan produk; yang terbuka adalah provider/adapter, urutan prioritas implementasi, rumus discovery, dan bukti kesiapan tiap pasar.

Keputusan berikut belum diambil pengguna. Item Defer dari matriks masuk di sini beserta gerbang pembukanya; tidak satu pun menjadi requirement sebelum diputuskan.

### 14.1 Keputusan produk yang terbuka

1. Pemilihan instrumen contoh tiap kelas dan satu adapter mendalam berdasarkan pemeriksaan kualitas data, likuiditas, biaya, peristiwa, dan alasan penelitian; provider/instrumen belum ditetapkan dalam keputusan Tiered Evidence dan contoh terpilih tidak menjadi batas produk.
2. Batas otoritas koordinasi Bot Leader terhadap Risk Guard (catatan konflik: `RULES.md` Bab 5 dan PRD Bab 6 #6 melarang bot melonggarkan master rules; keputusan terbuka adalah ruang koordinasi Bot Leader *di bawah* atau *sejajar* batas veto Risk Guard, bukan izin melanggar master rules).
3. Angka final master rules: alokasi modal, risiko per trade, batas rugi harian bertingkat (soft/hard stop), RR minimum/maksimum. Asumsi awal 30% alokasi dan max rugi harian 5–10% menunggu validasi SAKSI.
4. Definisi target scalping: 2% per trade, per hari, atau per sesi; skema partial TP dan ambang trailing.
5. Provider data historis/real-time per pasar/venue, termasuk validasi dataset/lisensi/gap/timezone/DST, kualitas harga, dan model biaya.
6. Sumber data kalender, berita, dan discovery per pasar: penyedia, akses API, lisensi pemakaian dan penyimpanan, serta kualitas timestamp sumber. Aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan tersedia atau boleh dipakai; fitur terkait tidak dapat dinyatakan terbukti sebelum sumbernya dipilih dan diverifikasi.
7. Tech stack dan bentuk workspace AIGES.
8. Angka ambang kontrak promosi Bab 11.3 dan Statistical PASS Bab 11.2: sampel minimum per pattern/regime/sesi, tingkat kepercayaan confidence interval, batas konsentrasi profit antarperiode, batas degradasi out-of-sample, batas drawdown, periode observasi per tahap, dan batas drift karantina. Struktur kontraknya sudah tertulis; angkanya menunggu keputusan pengguna dan promosi dilarang sebelum ditetapkan.

### 14.2 Defer gerbang A — keputusan stack/bentuk workspace

FE-45 Rust daemon, FE-46 Tauri+React, PE-01 desktop shell, PE-04 PostgreSQL, FE-48 DuckDB+Parquet. Dibuka oleh keputusan tech stack dan pengukuran volume data perekaman SAKSI.

### 14.3 Defer gerbang B — bukti pertama SAKSI lolos dulu

PE-14 sentiment, PE-15 ML, PE-18 factors/physics, PE-20 order flow, PE-30 AI copilot, PE-49 profile NAS100. XAUUSD adalah contoh instrumen/profil logam dalam registry universal, bukan profile PEARL yang diwarisi. Dibuka oleh bukti bahwa fitur menambah edge out-of-sample di atas baseline pattern, atau scope melebar atas keputusan pengguna.

### 14.4 Defer gerbang C — jalur provider/eksekusi dipilih dan diuji kontraknya

FE-40 daftar provider lama, FE-42 OANDA v20, PE-10 Lean/VectorBT, PE-25 banyak venue adapter, PE-28 cTrader bridge, PE-38 execution routing/TWAP, PE-41 terminal detector. Dibuka oleh pemilihan provider forex/sekuritas dan contract test akun demo.

## 15. Konsolidasi Konflik dan Keputusan

| Perbedaan sumber | Jenis | Penyelesaian konsolidasi |
|---|---|---|
| Konsep menggambarkan multi-asset, multi-account, execution; PRD v0.5 mengunci P0 IDX | Perbedaan visi vs fase yang diselesaikan keputusan owner universal dan Tiered Evidence 16 Desember 2026 | Cakupan universal forex/saham global/crypto; P0 membuktikan jalur operasional tiga kelas dan satu adapter mendalam, bukan universe tetap atau tiga implementasi setara; execution tetap tahap akhir |
| Bot Engine Manager/tim pasar vs worker sederhana lama | Keputusan owner menggantikan penundaan fondasi | Fondasi Manager/tim/layanan bersama sejak P0; Executor tahap eksekusi |
| Lifecycle konsep vs lifecycle PRD | Konflik istilah yang diselesaikan keputusan owner 16 Desember 2026 | `CandidateLifecycle` P1.2 kanonis; `QUALIFIED` → `CONFIRMED`, `TRIGGERED` peristiwa transisi ke `ACTIVE`, `CANCELLED` → `CLOSED` dengan `close_reason=CANCELLED` (ADR-025) |
| Entry model beragam vs limit hipotetis P0 | Perbedaan kapabilitas jangka panjang vs kontrak P0 | Model lain Deferred Capability/varian; P0 tetap limit aktif sampai expiry |
| Contoh alokasi/risiko konsep vs asumsi PRD | Ilustrasi vs angka belum final | Tidak ada angka konsep yang menjadi master rule |
| Berita/explore/cross-market vs batas berita P0 | Potensi konflik jalur input sinyal | Berita P0 hanya metadata; sentimen P1 hipotesis teruji SAKSI |
| Market Discovery universal vs penguncian universe lama | Keputusan owner menggantikan batas lama | Registry universal; prioritas beralasan; Top Mover bukan pemicu entry; non-prioritas dicatat |
| Enam area workspace vs frontend belum final | Proposed Design vs Open Decision | Dipertahankan sebagai kandidat information architecture |
| Master Risk Controller vs Risk Guard/master rules/Leader | Perbedaan istilah dan otoritas | Master rules + Risk Guard + Event Gate mengikat; otoritas Leader tetap Open Decision |
| Crypto dalam cakupan universal vs kesiapan adapter | Keputusan owner 16 Des 2026 | Crypto resmi dalam cakupan dan dipantau 24/7 bila data/venue layak; implementasi/PASS tetap bertahap |
| Model data seragam bid/ask/OHLCV vs karakteristik pasar | Keputusan owner 16 Des 2026 | Kontrak universal spesifik sumber (ADR-026): identitas berlapis, observasi/semantik harga eksplisit, availability vs kualitas data, profil berversi, raw/normalized/derived, PIT, capability adapter; tidak semua data wajib pada tiap adapter P0 |

Open Decision tambahan dari konsolidasi:

10. Bentuk proses petugas discovery/technical/fundamental/news-event/sentiment/evaluator: peran logis, worker bersama, atau proses terpisah berdasarkan beban dan bukti kebutuhan.
11. Bentuk kontrak Trade Proposal dan Execution Order untuk tahap multi-account/provider.
12. Status dan ambang Strategy Health Monitor.
13. Bentuk final Signal Intelligence Scorecard dan enam area workspace.
13. Entry model selain limit hipotetis yang akan diuji sebagai varian, beserta perlindungan multiple testing-nya.
14. Status News Metadata (`FR-DATA-09`, Bab 11.1 #8) sebagai blocker wajib Technical PASS P0 versus opsional/P1, dievaluasi ulang sesudah verifikasi provider data dan kalender per pasar (`EXTERNAL EVIDENCE REQUIRED`).
15. Model asumsi fill konservatif SAKSI pada resolusi OHLCV (`Bab 7.3.1 poin 2`), termasuk batas sensitivitas dan pengakuan eksplisit bahwa bar OHLC tidak membuktikan urutan quote intrabar (`OPEN DECISION` / `EXTERNAL EVIDENCE REQUIRED`).
16. Model eksekusi awal P0: apakah P0 dimulai secara headless (CLI + recorder di atas SQLite) sebelum Tauri 2 Desktop dan dual-process local IPC (`ADR-002`, `ADR-004` vs Defer Gerbang A), serta keselarasan target desktop Tauri 2 dengan kebutuhan mobile responsive pada [`design.md`](design.md) Bab 8.
17. Spesifikasi matematis 1–2 hipotesis pattern baseline P0-B (`FR-RESEARCH-05`) beserta definisi operasional komposisi lima lapisan Research Engine.

## Lampiran A. Source Inventory dan Aturan Konsolidasi

| Sumber | Versi/tanggal | Status sumber | Peran dalam konsolidasi | Arsip |
|---|---|---|---|---|
| Dokumen konsep AIGES (`rangkuman_0_3jcc.md`) | Dibagikan 15 Desember 2026 | Rancangan konseptual; secara eksplisit belum mengubah PRD, arsitektur, roadmap, atau kontrak P0 | Sumber utama visi, filosofi, pipeline end-to-end, dan kapabilitas jangka panjang | `archive/2026-12-15-pre-consolidation/CONCEPT-AIGES-source.md` |
| PRD AIGES | v0.4, 14 Desember 2026 | Dokumen kebutuhan produk; 91 requirement | Sumber requirement, scope, fase, acceptance criteria, dan open decisions | `archive/2026-12-15-pre-consolidation/PRD-AIGES-v0.4.md` |
| architecture.md | v0.3 revised draft, 14 Desember 2026 | Proposed Architecture, bukan baseline final | Sumber batas komponen, process boundary, stack preferensi, dan fase arsitektur | `archive/2026-12-15-pre-consolidation/architecture-v0.3.md` |

Hash SHA-256 sumber saat konsolidasi:

- Konsep: `c3a43191fb1f108876e7ff0c424e72e46225edcac3831e1738747fa944e184fe`
- PRD v0.4: `866fcfbd3ba68ed336f62a87edb62b6f1808d4e3cd16e31d22e159d530b79639`
- architecture.md v0.3: `20be00da64af113ce62d440202c0f9dc5acb916a460e7ad8d36888231c9cd218`

Label status yang dipakai dalam dokumen ini:

- **Confirmed Decision** — keputusan eksplisit yang sudah disepakati.
- **Proposed Design** — rancangan dari dokumen konsep atau architecture yang belum menjadi baseline final.
- **Deferred Capability** — kapabilitas dipertahankan dalam visi, tetapi implementasinya menunggu fase/gerbangnya.
- **Open Decision** — keputusan belum dapat ditentukan dari sumber dan tidak boleh diisi asumsi.
- **Implementation Constraint** — batas teknis, data, provider, atau keselamatan yang mengikat desain.

Konsolidasi ini mempertahankan seluruh requirement PRD v0.4 beserta ID dan prioritasnya. Kapabilitas konsep yang belum masuk P0 tidak dihapus, tetapi ditempatkan sebagai Proposed Design atau Deferred Capability sesuai fase. Tidak ada fitur yang dipindahkan ke P0 hanya karena dijelaskan dalam konsep.

Sumber penyusunan: `research/RANGKUMAN-GAGASAN-AIGES.md`, `research/REFERENCE-HARVEST-MATRIX.md` (107 item: Adopt 17, Adapt 57, Reject 14, Defer 19), dan brief keputusan Reject/Defer.

Konvensi status dalam dokumen ini:

- **Keputusan pengguna** — ditetapkan pengguna dan menjadi requirement atau batasan.
- **Asumsi awal** — angka atau gagasan pengguna yang wajib divalidasi sebelum menjadi angka final.
- **Usulan asisten** — belum diputuskan pengguna; tempatnya di Bab 14 Open Decisions, bukan requirement.
- Requirement hanya berasal dari keputusan/gagasan pengguna dan item matriks berstatus **Adopt/Adapt**. Item **Reject** tidak menjadi requirement (kecuali PE-44/PE-45 yang menjadi larangan eksplisit di Bab 8). Item **Defer** masuk Open Decisions beserta gerbang pembukanya.

## Lampiran B. Reference Harvest Matrix dan Kebijakan Warisan

Inventaris lengkap 107 item beserta status bukti, alasan, dan prioritasnya berada di `research/REFERENCE-HARVEST-MATRIX.md`. Ringkasannya:

| Keputusan | ForexEngine lama | PEARL | Total |
|---|---:|---:|---:|
| Adopt | 15 | 2 | 17 |
| Adapt | 29 | 28 | 57 |
| Reject | 4 | 10 | 14 |
| Defer | 5 | 14 | 19 |
| **Total** | **53** | **54** | **107** |

Prioritas matriks: P0 = 36 item, P1 = 36 item, P2 = 35 item.

Kebijakan warisan AIGES:

- **Adopt** — prinsip/kontrak diambil apa adanya menjadi requirement.
- **Adapt** — konsep diambil dan dibangun ulang dengan cara AIGES; requirement adalah hasil adaptasinya, bukan salinan referensi.
- **Reject** — ditolak dengan alasan tertulis dan tidak menjadi requirement. Dua pengecualian berbentuk larangan: PE-44 dan PE-45 menjadi NFR-02 dan NFR-01.
- **Defer** — ditunda di Bab 14 sampai gerbang pembukanya terpenuhi.
- Konsep PEARL dibangun ulang secara orisinal; kode, profile, parameter, dan aset proprietary PEARL tidak disalin. Tidak ada item PEARL yang di-Adopt sebagai kode/profile.
- ForexEngine lama adalah proyek pengguna dan boleh dipakai ulang bila source-nya tersedia dan terverifikasi; sampai saat itu statusnya adalah klaim sumber, bukan baseline terverifikasi.
- Naik menjadi requirement tidak sama dengan terbukti bekerja. Setiap requirement tetap wajib diverifikasi, dan kualitas sinyal/engine tetap harus dibuktikan SAKSI sebelum menyentuh modal.
