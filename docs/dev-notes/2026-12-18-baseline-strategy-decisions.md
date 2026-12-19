# Dev Note: Poin 5 — Baseline Strategy & Validation Design

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Peserta | Owner dan agent |
| Status | **Proposed / Accepted Direction.** Arah disetujui owner. Ini **bukan** keputusan final `OD-01` maupun `OD-17`. Arahnya dicatat di PRD v0.14 (`OD-01`, `OD-17`, `FR-RISK-15`, `FR-RESEARCH-22`, Bab 12.4; Lampiran C). Bukan persetujuan implementasi |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Bukti | [`docs/research/2026-12-18-riset-domain-trading.md`](../research/2026-12-18-riset-domain-trading.md) (bagian strategi baseline dan backtesting) |
| Seri diskusi | Poin 1: Research Engine ([catatan](2026-12-18-research-engine-decisions.md)). Poin 2: Simulator ([catatan](2026-12-18-simulator-decisions.md)). Poin 3: Bot management ([catatan](2026-12-18-bot-management-decisions.md)). Poin 4: Risk ([catatan](2026-12-18-risk-decisions.md)). Poin 5: Baseline strategy (catatan ini) |

## 1. Tujuan strategi pertama

Strategi pertama bukan terutama alat mencari profit. Ia adalah instrumen validasi untuk Research Engine, SAKSI, dan evaluasi statistik. Tiga fungsi validasi yang berbeda:

| Fungsi | Yang dibuktikan | Bukan berarti |
|---|---|---|
| Functional validation | Seluruh pipeline strategi berjalan sesuai kontrak | Simulasi sudah benar |
| Simulation validation | SAKSI menghitung entry, exit, spread, slippage, biaya, dan risiko dengan benar | Strategi menguntungkan |
| Statistical validation | Sistem mampu membedakan strategi yang memiliki bukti edge dari yang tidak | Edge pasti bertahan di masa depan |

Hasil historis yang diharapkan dari literatur **bukan** hasil yang wajib dikeluarkan simulator. Memakainya sebagai syarat lulus akan membuat alat uji dituning sampai mengeluarkan angka tersebut.

## 2. Pemisahan tujuan pengujian

| Pengujian | Membuktikan | Data |
|---|---|---|
| Synthetic tests | Kebenaran mekanisme SAKSI | Data buatan dengan jawaban yang diketahui dari konstruksi |
| Forex historical tests | Perilaku statistik strategi pada pasar nyata dan kelayakan ekonomi | Histori forex major dari provider terverifikasi |
| IDX operational tests | Kemampuan adapter dan pipeline kelas saham (`FR-EVIDENCE-01`, `FR-EVIDENCE-04`) | Data BEI |
| Gold/index expansion | Generalisasi strategi dan model biaya ke instrumen lain | Setelah baseline forex lolos pemeriksaan data dan implementasi |

IDX tetap menjadi bagian P0 tanpa harus menjadi jalur Statistical PASS pertama.

## 3. Arah yang disetujui

### BS-01 — Kandidat jalur mendalam pertama: forex major

- Forex major dipilih sebagai **kandidat** jalur mendalam pertama (`FR-EVIDENCE-03`), bukan IDX.
- Klarifikasi premis: PRD tidak menetapkan IDX sebagai proof gate. Adapter jalur mendalam dipilih berdasarkan kualitas data dan alasan penelitian (`FR-EVIDENCE-03`, `OD-01`). IDX terasa sebagai fokus karena kode legacy dibangun untuknya.
- Alasan forex major:
  - Sesuai kelas aset yang diteliti dalam bukti time-series momentum.
  - Menguji kedua arah, spread bid/ask, swap, dan gap akhir pekan.
  - Tidak ada corporate action; survivorship bias lebih rendah daripada saham individual, tetapi **bukan nol** (misalnya pair yang berhenti diperdagangkan atau berubah spesifikasi).
  - Searah dengan provider eksekusi pertama (Exness), sehingga biaya riil dapat diukur dari rekaman sendiri.
- Alasan tidak memilih IDX untuk kontrol positif: bukti momentum saham individual bersifat cross-sectional, IDX long-only, dan masalah data (survivorship, delisting, corporate action, ARA/ARB, lisensi BEI) paling berat.
- **Emas dan indeks tidak masuk baseline awal.** Masing-masing membawa model instrumen berbeda (spesifikasi kontrak, tick size, jadwal, rollover, pembiayaan). Bila hasil menyimpang, sumber masalah harus dapat diisolasi ke satu kelompok model instrumen.

Batasan bukti:

- Bukti futures tidak otomatis menjadi bukti forex spot atau CFD. Mekanisme harga dan biayanya berbeda. Literatur memberi dasar memilih hipotesis, bukan bukti bahwa EWMAC 16/64 memiliki edge pada data provider yang dipakai.
- Rekaman Exness berguna untuk kalibrasi biaya dan validasi eksekusi, tetapi tidak menggantikan histori panjang yang belum tersedia.

### BS-02 — Spesifikasi baseline

| Elemen | Rancangan |
|---|---|
| Strategi | Trend following klasik: EWMAC 16/64 |
| Forecast | Arah dari tanda forecast |
| Posisi | Biner: long atau short. Forecast menentukan arah, bukan besar posisi |
| Timeframe | Harian |
| Keputusan | Pada bar harian yang sudah selesai (`FR-RESEARCH-04`) |
| Entry | Harga pertama yang dapat dieksekusi setelah keputusan ditambah latency, dengan batas harga terburuk (BS-04) |
| Protective SL | Berbasis ATR |
| Exit strategi | Forecast berbalik arah (BS-03) |
| Take profit | Tidak ada TP tetap (BS-05) |
| Sizing | Risiko tetap per posisi, dihitung Risk Engine |
| Biaya | Bid/ask, komisi bila berlaku, swap, slippage (`SAKSI-C08`) |
| Instrumen | Beberapa pair major dengan data layak; daftar dikunci saat pra-registrasi |
| Periode | Target histori panjang, minimal 10 tahun bila tersedia dan tervalidasi |

- EWMAC 16/64 adalah **hipotesis baseline**, bukan parameter yang terbukti optimal.
- Biner tidak berarti parameter lain bebas bertambah. Lookback, periode ATR, kelipatan ATR, dan aturan proteksi dibatasi dan dikunci saat pra-registrasi.
- Sizing kontinu sesuai kekuatan forecast (K-05 di catatan Poin 1) menyusul setelah versi biner terbukti berjalan.

### BS-03 — Exit berbasis sinyal sebagai event, bukan logika di SAKSI

- Research Engine menerbitkan **event exit** bertimestamp yang merujuk `signal_id`, misalnya "tutup pada titik keputusan berikutnya".
- SAKSI mengeksekusi event tersebut pada harga pertama yang dapat dieksekusi setelah timestamp event ditambah latency, di sisi harga yang benar (long keluar di bid, short keluar di ask).
- SAKSI **tidak** menjalankan logika strategi dan tidak menghitung tren sendiri (SM-01). Batas tanggung jawab: Research Engine memutuskan; SAKSI mengevaluasi kontrak dan kondisi eksekusi.
- Kontrak event exit wajib memiliki:
  - **Validitas**: timestamp terbit, masa berlaku, dan posisi atau sinyal yang dirujuk.
  - **Urutan**: nomor urut per `signal_id`; event yang datang tidak berurutan ditolak atau ditandai.
  - **Idempotensi**: satu event exit tidak dieksekusi dua kali; event untuk posisi yang sudah ditutup (oleh SL, exit sebelumnya, atau timeout) dicatat sebagai tidak berlaku, bukan dieksekusi.
- Event exit dicatat di Evidence Ledger, sehingga hasil dapat direproduksi dari ledger dan rekaman (`SAKSI-C13`, `TP-07`).

### BS-04 — Protective SL dan exit strategi adalah dua mekanisme berbeda

| Mekanisme | Pemilik | Fungsi |
|---|---|---|
| Protective SL | Ditetapkan saat sinyal terbit; ditegakkan SAKSI (dan broker pada P2, RK-07) | Membatasi kerugian bila tesis salah atau pasar bergerak cepat |
| Exit strategi | Event dari Research Engine (BS-03) | Menutup posisi ketika tesis tren tidak lagi berlaku |

- Bila keduanya terjadi pada interval yang sama, urutan ditentukan dari rekaman tick; tanpa tick, protective SL dianggap lebih dulu dan hasil ditandai ambigu (`SAKSI-C03`).
- Gap melewati SL keluar di harga pertama sesudah gap (`SAKSI-C04`).
- Entry memakai limit dengan batas harga terburuk agar sesuai model order P0 (`SAKSI-C01`) dan larangan mengejar harga (`FR-BOT-07`). Order tidak pernah terisi di harga yang lebih buruk dari batas terburuk. Sesuai `SAKSI-C02`, harga yang sempat keluar zona **tidak** membatalkan order: order tetap aktif sampai expiry dan terisi bila harga kembali masuk zona. *(Diperbaiki 18 Des 2026: versi awal kalimat ini menulis "membatalkan entry", bertentangan dengan `SAKSI-C02`.)*

### BS-05 — Pengecualian TP untuk strategi ber-exit sinyal

`FR-RISK-15` mewajibkan TP dari struktur, dan `SAKSI-C11` membatasi exit P0 pada TP/SL/timeout tunggal. Trend following klasik tidak memiliki TP tetap. Arah yang disetujui:

- Strategi dapat mendeklarasikan jenis exit "signal reversal" di `StrategySpec`.
- Untuk strategi tersebut, TP tidak wajib, dan pemeriksaan net RR (`FR-RISK-15`) diganti oleh syarat lain yang ditetapkan saat pembaruan PRD (misalnya batas biaya terhadap expectancy yang diharapkan). Bentuk persisnya belum diputuskan.
- Timeout tetap ada sebagai batas atas holding (`SAKSI-C09`), dengan nilai yang dikunci saat pra-registrasi.

## 4. Enam ketentuan validasi

### BS-06 — INCONCLUSIVE adalah hasil sah

- `INCONCLUSIVE` adalah hasil yang sah, sejalan dengan PRD Bab 13 ("hasil negatif adalah hasil sah") dan `SP-01` ("bukti belum cukup").
- Estimasi kasar agent: sekitar 7 pair major selama 10 tahun dengan sinyal biner 16/64 menghasilkan hanya beberapa ratus trade. Untuk mendeteksi edge 0,10σ dibutuhkan sekitar 785 trade independen (α 5%, power 80%).
- **Angka 785 hanya estimasi kasar dengan asumsi statistik tertentu, bukan ambang universal.** Ambang sampel final tetap `SP-01`/`OD-08`.
- Trade yang berkorelasi tidak dihitung sebagai observasi independen (`SP-08`). Metode interval memperhitungkan ketergantungan antar-sinyal (`SP-02`).
- Hasil INCONCLUSIVE tidak boleh menjadi alasan mengubah parameter. Perubahan apa pun mengikuti BS-07.

### BS-07 — Pra-registrasi

Sebelum histori dibuka, dikunci dan diberi hash:

- Parameter strategi: lookback EWMAC, periode dan kelipatan ATR, timeout.
- Universe: daftar pair.
- Periode data dan pembagian in-sample/out-of-sample.
- Model biaya dan versinya.
- Definisi bar harian (BS-08).
- Kriteria evaluasi statistik.

Perubahan parameter, universe, biaya, atau periode **setelah** histori dibuka menghasilkan trial baru di trial registry (RE-12), bukan revisi diam-diam atas trial lama. Hasil verifikasi provider tidak digunakan untuk mengubah baseline yang sudah dipra-registrasi.

### BS-08 — Definisi bar harian dikunci

Ditetapkan dan dikunci sebelum pengujian:

- Batas hari (misalnya 17:00 New York atau 00:00 UTC).
- Perlakuan DST.
- Perlakuan bar Minggu yang pendek (digabung atau berdiri sendiri).
- Aturan agregasi dari data sumber ke bar harian, termasuk basis harga (bid, ask, atau mid untuk perhitungan forecast) dan penanganan gap data.

Pilihan ini tidak boleh ditentukan setelah melihat hasil.

### BS-09 — Swap: terobservasi vs estimasi

- Histori swap broker kemungkinan besar tidak tersedia dari provider data.
- Rekonstruksi dari selisih suku bunga bank sentral ditambah markup broker (diukur dari rekaman Exness) **bukan pengganti sempurna** swap historis broker.
- Hasil dipisahkan antara periode dengan biaya **terobservasi** dan periode dengan biaya **estimasi**, dan setiap hasil diberi label sumber biayanya.
- Analisis sensitivitas wajib: hasil dilaporkan pada beberapa tingkat asumsi swap untuk menunjukkan seberapa bergantung hasil pada estimasi tersebut.

### BS-10 — Konsentrasi USD dan dua kohor

- Kebanyakan pair major mengandung USD. Batas cluster (RK-06) berlaku di kohor Primary Portfolio-Constrained.
- Primary Signal Quality dan Primary Portfolio-Constrained adalah dua kohor evaluasi terpisah dengan kandidat, urutan, fill, horizon, dan biaya yang sama; hanya penerapan Tier 2 yang berbeda (`SAKSI-C10`).
- Pelaporan per instrumen tidak menganggap pair yang berkorelasi sebagai bukti independen penuh (`SP-08`).

### BS-11 — Pekerjaan paralel

- Synthetic validation tidak bergantung pada keputusan provider maupun `OD-01`, sehingga dapat dimulai lebih dulu.
- Verifikasi provider forex berjalan paralel, terhadap empat syarat di BS-13.

## 5. Desain uji sintetis

### BS-12 — Tiga kelompok uji sintetis

| Kelompok | Yang diuji |
|---|---|
| Synthetic Market | Respons strategi terhadap random walk, tren yang ditanam, dan perubahan regime |
| Synthetic Execution | Ketepatan fill, spread, gap, latency, protective SL, exit event, timeout, dan biaya |
| Synthetic Portfolio | Akumulasi risiko, posisi bersamaan, equity, drawdown, dan batas akun (RK-01 s.d. RK-06) |

Prinsip:

- **Expected result diturunkan secara matematis dari konstruksi skenario.** Tidak cukup menguji apakah hasil positif atau negatif. Contoh: pada random walk tanpa drift, expectancy strategi apa pun mendekati nol dikurangi biaya yang dapat dihitung; pada skenario fill manual, harga isi dan hasil dalam R harus persis sesuai kontrak.
- Setiap skenario memiliki seed deterministik, parameter konstruksi, dan expected result yang dicatat sebelum dijalankan.
- Toleransi untuk hasil yang bersifat statistik (misalnya pada random walk) ditetapkan dari distribusi yang dapat dihitung, bukan dipilih setelah melihat hasil.
- Kontrol negatif (strategi cepat yang tergerus biaya) dan pembanding nol (random entry, buy-and-hold ber-vol-target, RE-13) ikut dijalankan pada data sintetis untuk membuktikan alat uji dapat menolak edge palsu.

Rincian skenario per kelompok adalah pekerjaan berikutnya (Bab 8).

## 6. Status OD-01 dan OD-17

### BS-13 — OD-01 tetap terbuka

Forex major tidak ditetapkan sebagai jalur mendalam final hanya karena secara teori lebih cocok. `OD-01` ditutup setelah empat bukti tersedia:

1. Histori bid/ask yang cukup panjang dan konsisten.
2. Lisensi penggunaan data untuk penelitian dan penyimpanan yang jelas.
3. Metadata instrumen, perubahan spesifikasi kontrak, dan kalender perdagangan.
4. Model biaya historis yang dapat direkonstruksi, termasuk swap dan perubahan spread, dengan pemisahan terobservasi/estimasi sesuai BS-09.

Bila provider tidak dapat memenuhinya, pilihan pasar dievaluasi ulang. Forex tidak dipaksakan hanya karena sudah dipilih secara konseptual.

`OD-17` (strategi awal dan spesifikasinya) juga tetap terbuka. Catatan ini menetapkan arah dan kandidat, bukan spesifikasi final.

## 7. Kesesuaian dengan dokumen terkunci

### 7.1 Sudah sesuai

| Arah | Rujukan dokumen |
|---|---|
| Satu adapter jalur mendalam dipilih berdasarkan kualitas data | `FR-EVIDENCE-03`, `OD-01` |
| Kelas lain cukup jalur operasional | `FR-EVIDENCE-01`, `FR-EVIDENCE-04` |
| 1–2 strategi awal sebagai hipotesis | `FR-RESEARCH-05`, `OD-17` |
| Keputusan pada candle close | `FR-RESEARCH-04` |
| Model order limit dengan latency | `SAKSI-C01`, `SAKSI-C02` |
| SL lebih dulu pada bar ambigu; gap melewati SL | `SAKSI-C03`, `SAKSI-C04` |
| Biaya bid/ask, komisi, swap, slippage | `SAKSI-C08` |
| Dua kohor dengan input sama | `SAKSI-C10` |
| Hasil negatif dan INCONCLUSIVE sah | PRD Bab 13, `SP-01` |
| Baseline pembanding sederhana dan multiple testing | `SP-03` |
| Korelasi antar-instrumen bukan bukti independen penuh | `SP-08` |
| SL dari invalidasi, tidak digeser | `FR-RISK-06` |

### 7.2 Perlu diubah atau ditambah

| No | Dokumen sekarang | Arah diskusi |
|---|---|---|
| K-33 | `FR-RISK-15` mewajibkan TP dari struktur untuk setiap kandidat | Pengecualian untuk strategi ber-exit sinyal (BS-05) |
| K-34 | `SAKSI-C11`: exit P0 hanya TP/SL/timeout tunggal | Tambahkan exit event dari Research Engine dengan kontrak validitas, urutan, idempotensi (BS-03) |
| K-35 | `FR-RESEARCH-05` mendaftar pola price action; trend following klasik tidak ada (sama dengan K-01 di catatan Poin 1) | Trend following klasik sebagai kandidat baseline (BS-02) |
| K-36 | Pra-registrasi disebut untuk statistik (ARCHITECTURE Bab 11.3), tetapi definisi bar, model biaya, dan universe belum diwajibkan masuk pra-registrasi | BS-07, BS-08 |
| K-37 | Pemisahan biaya terobservasi vs estimasi dan analisis sensitivitas swap belum ada | BS-09 |
| K-38 | Uji sintetis tiga kelompok dengan expected result turunan matematis belum didefinisikan | BS-12 |

### 7.3 Kode

Kode legacy hanya memuat strategi pullback IDX long-only tanpa strategy trait. Strategy trait dan registry dikerjakan di `T0-13`; arah short di `T0-06`. Tidak ada implementasi baseline sebelum dokumen diperbarui dan `OD-17` diputuskan.

## 8. Langkah berikutnya

1. **Pertama (dipilih owner): rancangan suite uji sintetis SAKSI.** Daftar skenario per kelompok (BS-12), konstruksi data, expected result matematis, dan toleransi. Ini menguji kebenaran alat ukur sebelum dipakai menilai strategi.
2. **Paralel: verifikasi kandidat provider data forex** terhadap empat syarat BS-13. Hasilnya tidak dipakai untuk mengubah baseline yang sudah dipra-registrasi.
3. **Setelah keduanya:** dokumen pra-registrasi baseline (BS-07, BS-08), lalu pembaruan PRD/ARCHITECTURE/ROADMAP bersama hasil Poin 1–5.

## 9. Yang sengaja belum diputuskan

- Daftar pair final dan periode data.
- Periode dan kelipatan ATR, nilai timeout.
- Definisi bar harian (BS-08).
- Pengganti pemeriksaan net RR untuk strategi tanpa TP (BS-05).
- Provider data forex (`OD-05`, `OD-18`).
- Ambang statistik (`OD-08`).

## 10. Revisi metodologi validasi (Proposed, 19 Des 2026)

**Status: Proposed — belum disetujui.** Dicatat atas persetujuan owner untuk dibawa ke batch revisi PRD berikutnya (`SP-03`, PRD Bab 12.4). Tidak mengubah `OD-01`, tidak mengunci EWMAC 16/64, tidak mengubah kriteria PASS yang sudah ditetapkan, tidak mengubah suite SAKSI v1, dan tidak mengubah PRD sekarang.

| Area | Revisi yang diusulkan |
|---|---|
| `SP-03` — pembanding acak | Entry acak dicocokkan dengan strategi dalam distribusi waktu, arah, eksposur, risiko, dan biaya, bukan hanya frekuensi dan exit |
| `SP-03` — pembanding pasif | Definisi ulang pembanding pasif untuk forex. Buy-and-hold ber-vol-target tidak jelas maknanya untuk pair forex karena arah "hold" arbitrer. Opsi yang dievaluasi: posisi carry dan tidak trading (*no-trade*) |
| Bab 12.4 — periode data | Pra-registrasi wajib mencantumkan tanggal awal, cutoff in-sample, dan periode holdout secara eksak (mis. in-sample berakhir 31 Desember 2021, holdout mulai 1 Januari 2022) |
| Bab 12.4 — tata kelola holdout | Holdout yang hasilnya telah dilihat dinyatakan hangus dan dicatat di trial registry. Pengujian berikutnya memerlukan periode baru yang belum terekspos |
| Bab 12.4 — ketidakpastian statistik | Ketidakpastian dihitung dari deret return dengan memperhitungkan ketergantungannya (mis. block bootstrap), bukan dari jumlah trade. Metode dan panjang blok ditetapkan berdasarkan karakteristik data dan diuji sensitivitasnya; hasil PASS tidak boleh bergantung pada satu pilihan panjang blok |

Catatan pendukung:

- Angka 785 di Bab 4 berasal dari N = (z₁₋α/₂ + z₁₋β)² × (σ/δ)² untuk edge mean return 0,10σ (α 5% dua sisi, power 80%): (1,96 + 0,84)² ÷ 0,10² = 784, dibulatkan 785. Tetap estimasi kasar, bukan syarat PASS.
- Angka sekitar 7 varian (Minimum Backtest Length, dev note research engine) adalah ilustrasi dengan asumsi tertentu, bukan batas jumlah percobaan. Jumlah percobaan dikendalikan lewat trial registry dan koreksi multiple testing (DSR), bukan batas angka tetap.
- Pengetahuan peneliti tentang periode yang diuji tetap menjadi risiko walaupun ada pra-registrasi. Pemisahan antara hipotesis, pengujian mekanisme oleh SAKSI, evaluasi statistik, dan keputusan promosi tetap dijaga; pengetahuan tentang hasil historis tidak boleh masuk diam-diam menjadi filter atau perubahan parameter.

