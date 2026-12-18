# Dev Note: Rancangan Suite Uji Sintetis SAKSI

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Status | **Proposed.** Rancangan untuk ditinjau owner. Belum menjadi spesifikasi final dan belum menjadi persetujuan implementasi |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Dasar | Poin 5, BS-12 ([catatan](2026-12-18-baseline-strategy-decisions.md)); kontrak `SAKSI-C01` s.d. `SAKSI-C13` (PRD Bab 8.6.1); keputusan SM-01 s.d. SM-11 ([catatan](2026-12-18-simulator-decisions.md)); RK-01 s.d. RK-09 ([catatan](2026-12-18-risk-decisions.md)) |
| Milestone terkait | P0-C (SAKSI), P0-D (statistik) |

## 1. Tujuan dan batas

Suite ini membuktikan **kebenaran mekanisme** SAKSI, Risk Engine (bagian portofolio), dan modul statistik dengan data buatan yang jawabannya diketahui dari konstruksinya.

Suite ini **tidak** membuktikan bahwa strategi apa pun memiliki edge. Itu tugas pengujian historis (BS-01, BS-02).

## 2. Prinsip

1. **Expected result diturunkan dari konstruksi skenario dan kontrak**, dicatat sebelum skenario dijalankan. Tidak cukup memeriksa tanda hasil (positif atau negatif).
2. **Dua jenis skenario:**
   - *Deterministik*: hasil harus sama persis (harga dalam satuan point, uang dalam desimal). Toleransi nol.
   - *Statistik*: hasil berupa distribusi dari banyak seed. Batas penerimaan dihitung dari distribusi teoritis dan ditetapkan sebelum dijalankan.
3. **Semua angka di fixture adalah nilai uji, bukan kebijakan.** Contoh: batas leverage 10× atau hard stop 5% di skenario Portofolio hanya nilai fixture untuk menguji mekanisme, bukan keputusan `OD-03`.
4. **Seed deterministik.** Setiap skenario statistik memakai daftar seed tetap yang dicatat, agar hasilnya dapat direproduksi.
5. **Setiap skenario harus bisa gagal.** Untuk setiap skenario ada minimal satu mutasi kode (Bab 8) yang membuatnya gagal. Skenario yang tidak menangkap mutasi apa pun tidak menguji sesuatu.
6. **Pembanding independen.** Untuk skenario yang hasilnya bergantung pada jalur harga panjang, hasil SAKSI dibandingkan dengan **evaluator referensi**: implementasi terpisah yang sengaja dibuat sederhana dan lambat, tanpa berbagi kode fill/biaya dengan SAKSI. Perbedaan apa pun diselidiki, bukan ditoleransi.
7. **Harga sebagai bilangan bulat point** dan uang sebagai desimal (SM-06, ADR-031). Tidak ada perbandingan `f64` di skenario deterministik.

## 3. Instrumen dan parameter fixture

### 3.1 Instrumen sintetis

| Instrumen | Peran | Spesifikasi |
|---|---|---|
| `SYN.A` | Pair dengan mata uang kuotasi = mata uang akun (seperti EURUSD untuk akun USD) | 5 digit, 1 point = 0,00001, contract size 100.000, lot step 0,01, lot minimum 0,01. Nilai 1 point untuk 1 lot = $1 |
| `SYN.B` | Pair kedua yang juga mengandung USD (seperti GBPUSD) | Sama dengan `SYN.A`; harga fixture 1,27000 |
| `SYN.C` | Pair dengan USD sebagai mata uang dasar (seperti USDCHF) | Sama, dengan konversi PnL ke mata uang akun (skenario E-21) |

### 3.2 Parameter dasar

| Parameter | Nilai fixture |
|---|---|
| Latency | 500 ms |
| Slippage | 2 point merugikan, per fill |
| Komisi | $3,50 per lot per sisi |
| Ukuran posisi | 0,10 lot (kecuali disebut lain) |
| Swap long `SYN.A` | −7 point per lot per malam ($−7 per lot) |
| Hari triple swap | Rabu (parameter profil, bukan asumsi tentang broker tertentu) |
| Waktu rollover | 21:00 UTC (parameter profil) |

### 3.3 Sinyal dasar `SIG-L` (long `SYN.A`)

| Field | Nilai |
|---|---|
| Waktu sinyal (`T0`) | 2025-01-06T00:00:00.000Z (close bar harian) |
| Entry zone | [110000, 110050] point. Batas atas 110050 adalah harga limit terburuk |
| Protective SL | 109800 |
| TP | Tidak ada (baseline). Skenario TP memakai `SIG-L-TP` dengan TP 110500 |
| Expiry | `T0` + 24 jam |
| Timeout (horizon) | `T0` + 20 hari |

Rekaman tick dasar `TK-L`:

| Waktu | Bid | Ask | Catatan |
|---|---|---|---|
| `T0` | 110020 | 110030 | Waktu sinyal; tidak boleh mengisi (`SAKSI-C01`) |
| `T0` + 300 ms | 110010 | 110020 | Sebelum latency; tidak boleh mengisi |
| `T0` + 600 ms | 110030 | 110040 | Quote pertama setelah latency |

Turunan dasar yang dipakai banyak skenario:

```text
Harga isi entry  = ask pertama setelah T0+latency + slippage = 110040 + 2 = 110042
Komisi pulang-pergi = 2 × 3,50 × 0,10 = $0,70
planned_risk     = (110042 − 109800) × 0,10 × $1  +  slippage keluar 2 × 0,10  +  komisi 0,70
                 = 24,20 + 0,20 + 0,70 = $25,10   (1R)
```

Komponen `planned_risk` (termasuk slippage keluar) harus sama dengan definisi implementasi. Bila definisi berbeda, ini pertanyaan terbuka O-2, bukan alasan mengubah expected result diam-diam.

## 4. Kelompok Synthetic Execution (deterministik)

Semua skenario di kelompok ini bertoleransi nol.

| ID | Yang diuji | Konstruksi | Expected result | Kontrak |
|---|---|---|---|---|
| E-01 | Fill long di ask setelah latency | `SIG-L` + `TK-L` | Terisi pada `T0`+600 ms di 110042. Quote di `T0` dan `T0`+300 ms tidak mengisi | `SAKSI-C01` |
| E-02 | Quote pemicu tidak mengisi | `SIG-L`, hanya tick di `T0` (ask 110030), tanpa tick lain sampai expiry | Status `EXPIRED_UNFILLED` | `SAKSI-C01`, `SAKSI-C09` |
| E-03 | Harga keluar zona lalu kembali | Tick pertama setelah latency ask 110080 (di atas batas), lalu ask 110045 pada `T0`+2 jam | Tidak terisi di 110080. Terisi di 110045 + 2 = 110047 pada `T0`+2 jam | `SAKSI-C02` |
| E-04 | Sentuhan wick tanpa quote | Data hanya bar OHLC: low bar = 110000, tanpa tick | Status `unfilled` (bukan fill) | `SAKSI-C02` |
| E-05 | SL long dievaluasi di bid | `TK-L`, lalu tick bid 109800 / ask 109810 | Keluar di 109800 − 2 = 109798. PnL = (109798 − 110042) × 0,10 − 0,70 = **$−25,10 = −1,000R** | `SAKSI-C01`, `SAKSI-C08` |
| E-06 | Gap melewati SL | Tick terakhir Jumat bid 109900; tick pertama Senin bid 109500 / ask 109510 | Keluar di 109500 − 2 = 109498. PnL = (109498 − 110042) × 0,10 − 0,70 = **$−55,10 = −2,195R**. `actual_simulated_risk` 55,10 > `planned_risk` 25,10 dan tercatat apa adanya | `SAKSI-C04`, `FR-RISK-02` |
| E-07 | TP dan gap melewati TP | `SIG-L-TP`; gap dengan bid pertama 110700 di atas TP 110500 | Keuntungan dibatasi pada TP: keluar di 110500 (tanpa data interval kecil yang membuktikan fill lebih baik) | `SAKSI-C04` |
| E-08 | SL dan TP dalam satu bar, data bar saja | `SIG-L-TP`; satu bar dengan high 110600 dan low 109700, tanpa tick | SL dianggap lebih dulu; hasil −1R dengan status ambigu-konservatif. Sensitivitas TP-dulu boleh dilaporkan terpisah, tidak masuk expectancy utama | `SAKSI-C03` |
| E-09 | SL dan TP dalam satu bar, ada tick | Sama dengan E-08, tetapi tick menunjukkan TP tercapai lebih dulu | Keluar di TP. Tidak ditandai ambigu | `SAKSI-C03` |
| E-10 | Exit event strategi | `TK-L`; event exit dengan timestamp `T5`; quote pertama setelah `T5`+latency bid 110300 | Keluar di 110300 − 2 = 110298. PnL = (110298 − 110042) × 0,10 − 0,70 = $24,90 = +0,992R | BS-03 |
| E-11 | Idempotensi exit event | E-10, lalu event yang sama dikirim ulang; lalu event baru untuk posisi yang sudah tertutup; lalu event dengan nomor urut lebih kecil | Posisi ditutup tepat sekali. Event ulang dan event untuk posisi tertutup dicatat "tidak berlaku". Event tidak berurutan ditolak atau ditandai | BS-03 |
| E-12 | Exit event dan SL pada interval yang sama | Event exit pada `T5`; tick setelah `T5`+latency menyentuh SL lebih dulu (bid 109790) sebelum quote lain | Keluar oleh SL di 109788. Event exit kemudian "tidak berlaku". Tanpa tick, SL dianggap lebih dulu dan ditandai ambigu | BS-04, `SAKSI-C03` |
| E-13 | Timeout | Posisi tidak kena SL dan tidak ada exit event sampai horizon; quote pertama setelah horizon bid 110100 | Keluar di 110098, kategori "timeout" terpisah | `SAKSI-C09` |
| E-14 | Spread melebar saat entry | Quote pertama setelah latency bid 109990 / ask 110040 (spread 50 point) | Terisi di 110042. Komponen biaya spread pada entry tercatat sebesar (ask − mid) = 25 point × 0,10 = $2,50 | `SAKSI-C08` |
| E-15 | Komisi | Satu trade pulang-pergi 0,10 lot | Komisi = $0,70; tercatat sebagai komponen terpisah | `SAKSI-C08` |
| E-16 | Swap termasuk triple swap | Long `SYN.A` dibuka Senin 10:00 UTC, ditutup Kamis 10:00 UTC; rollover Senin, Selasa, Rabu (triple) | Malam swap = 1 + 1 + 3 = 5. Swap = 5 × (−7) × 0,10 = **$−3,50**. Varian swap-free: $0 | `SAKSI-C08`, BS-09 |
| E-17 | Swap estimasi vs terobservasi | E-16 dengan sumber swap "estimasi" | Hasil sama secara angka, tetapi diberi label sumber biaya "estimasi" | BS-09 |
| E-18 | Level di luar grid tick | Sinyal dengan SL diberikan sebagai harga 1,098005 (6 desimal, di luar grid 5 digit) | Sinyal ditandai tidak dapat dieksekusi; tidak disimulasikan sebagai trade | `SAKSI-C05` |
| E-19 | Pasar tutup saat posisi terbuka | Posisi terbuka; instrumen berstatus tidak dapat diperdagangkan selama 2 hari; harga terakhir 109950 | Posisi dibekukan, tanpa fill/SL/timeout. Exposure dipertahankan; `stale_mark` = 109950. Saat dibuka kembali, aturan gap E-06 berlaku | `SAKSI-C06` |
| E-20 | Sinyal saat instrumen tidak dapat diperdagangkan | Sinyal terbit ketika status instrumen tidak dapat diperdagangkan | Sinyal diblokir (`LOCKOUT` atau unfilled) | `SAKSI-C06` |
| E-21 | Konversi PnL mata uang kuotasi | Posisi `SYN.C` dengan PnL dalam CHF | PnL dikonversi ke mata uang akun dengan kurs dan waktu kurs sesuai aturan yang ditetapkan (O-6) | `SAKSI-C08` |
| E-22 | Batas latency | Quote tepat pada `T0` + latency, dan quote 1 ms sebelumnya | Hanya quote yang memenuhi aturan batas (O-5) yang dapat mengisi; aturan inklusif/eksklusif tercatat | `SAKSI-C01` |

### 4.1 Kualitas tick (deterministik)

| ID | Konstruksi | Expected result | Rujukan |
|---|---|---|---|
| Q-01 | Feed putus 3 jam saat posisi terbuka; sebelum dan sesudah celah, harga berada di sisi berbeda dari SL | Hasil ditandai **tidak lengkap**; urutan SL tidak ditebak | SM-08, `NFR-07` |
| Q-02 | Timestamp tidak berurutan dalam rekaman | Tick tidak berurutan terdeteksi dan ditandai; tidak dipakai untuk fill | SM-08 |
| Q-03 | Tick duplikat | Duplikat terdeteksi; tidak menghasilkan fill ganda | SM-08 |
| Q-04 | Quote dengan bid ≥ ask, atau harga nol/negatif | Quote ditolak sebagai tidak valid; tidak dipakai untuk fill | SM-08 |
| Q-05 | Spread melonjak 20× dari median jam tersebut | Lonjakan ditandai; fill tetap memakai quote apa adanya (tidak "dirapikan") | SM-08 |
| Q-06 | Selisih timestamp provider dan recorder melewati batas fixture | Selisih ditandai; hasil memuat keterbatasan | SM-08 |

## 5. Kelompok Synthetic Market (statistik dan referensi)

### 5.1 Konstruksi data

- **Random walk**: mid berubah per tick dengan langkah acak simetris (mean nol), dibulatkan ke grid point. Bid/ask = mid ∓ setengah spread.
- **Tren yang ditanam**: random walk ditambah drift konstan μ per hari.
- **Pergantian regime**: drift +μ selama L₁ hari, lalu −μ selama L₂ hari.
- **Mean reverting**: proses Ornstein-Uhlenbeck diskret dengan kecepatan pembalikan θ.

Semua parameter konstruksi (μ, σ, θ, L, spread, jumlah tick per hari, jumlah seed) dicatat bersama seed.

### 5.2 Skenario

| ID | Yang diuji | Konstruksi | Expected result dan batas penerimaan |
|---|---|---|---|
| M-01 | Tidak ada edge dari mekanisme | Random walk, spread nol, biaya nol; strategi apa pun (baseline, random entry) dengan holding terbatas (timeout) | Karena mid adalah martingale dan waktu keluar terbatas, E[PnL per trade] = 0 (optional stopping theorem). Diterima bila rata-rata PnL gabungan semua seed berada dalam ±3 standard error dari nol. Selain itu, proporsi seed yang interval 95%-nya tidak memuat nol harus berada dalam batas binomial di sekitar 5% |
| M-02 | Biaya tepat dibebankan | Random walk, spread konstan S point, slippage s, komisi c | E[PnL per trade] = −(S + 2s) × lots × nilai point − 2c × lots. Untuk S = 10, s = 2, lots 0,10: −(14 × 0,10) − 0,70 = **$−2,10 per trade**. Diterima dalam ±3 standard error |
| M-03 | Modul statistik tidak menerbitkan PASS palsu | M-02 dengan banyak seed; setiap seed dievaluasi oleh modul statistik | Proporsi seed berstatus `PASS` ≤ α nominal, dengan batas binomial yang ditetapkan sebelumnya. Ini syarat keras |
| M-04 | Akuntansi PnL pada jalur panjang | Tren yang ditanam, baseline EWMAC | Hasil per trade SAKSI identik dengan evaluator referensi (Bab 2 prinsip 6) pada setiap seed. Toleransi nol |
| M-05 | Daya deteksi modul statistik | Return harian i.i.d. dengan drift μ dan simpangan σ; strategi selalu long | Daya teoritis uji-t satu sisi sederhana: Φ(d√n − z₁₋α) dengan d = μ/σ. Daya modul statistik dilaporkan dan dibandingkan. Daya modul **tidak boleh jauh melebihi** daya teoritis ini; bila melebihi, modul kemungkinan anti-konservatif. Daya yang lebih rendah wajar karena block bootstrap dan koreksi multiple testing |
| M-06 | Timing pergantian arah | Pergantian regime; baseline EWMAC | Jumlah dan timestamp event exit/pembalikan identik dengan evaluator referensi yang menghitung EWMAC secara independen |
| M-07 | Perilaku di pasar mean reverting | Proses OU; baseline EWMAC | Hasil identik dengan evaluator referensi. Tanda expectancy dilaporkan, tetapi kelulusan ditentukan oleh kesamaan dengan referensi, bukan oleh tanda |
| M-08 | Penjaga look-ahead | Data dengan bar yang `available_at`-nya setelah `decision_time`; strategi "bocor" yang mencoba membaca bar berikutnya | Bar yang belum tersedia tidak masuk `ResearchContext`. Hasil strategi bocor sama dengan strategi tanpa informasi itu, yaitu sekitar −biaya per trade seperti M-02 |
| M-09 | Kontrol negatif | Random walk dengan spread realistis; strategi cepat (crossover intraday) | E[PnL per trade] = −biaya per trade seperti M-02. Modul statistik menghasilkan `FAIL` atau `INCONCLUSIVE`, tidak `PASS` (batas sama dengan M-03) |
| M-10 | Pembanding nol | Random entry dengan frekuensi dan aturan exit yang sama dengan baseline | E[PnL per trade] = −biaya per trade. Dipakai sebagai distribusi nol untuk `SP-03` |

### 5.3 Catatan statistik

- Batas ±3 standard error berarti peluang gagal palsu sekitar 0,3% per skenario bila implementasi benar. Batas ini ditetapkan sebelum dijalankan dan tidak dilonggarkan setelah melihat hasil.
- Standard error dihitung dari seed sebagai unit independen. Trade dalam satu seed tidak dianggap independen bila posisinya tumpang tindih.
- Jumlah seed dipilih agar standard error cukup kecil untuk mendeteksi selisih biaya sebesar 1 point per trade. Angka pastinya dihitung saat implementasi dari varians konstruksi, lalu dicatat.

## 6. Kelompok Synthetic Portfolio (deterministik)

Nilai batas di bawah adalah nilai fixture, bukan kebijakan (Bab 2 prinsip 3).

Fixture akun dasar: equity awal hari $10.000; soft stop 3% ($300); hard stop 5% ($500).

| ID | Yang diuji | Konstruksi | Expected result | Rujukan |
|---|---|---|---|---|
| P-01 | Soft dan hard stop | Tiga posisi terbuka; jalur harga membuat equity turun bertahap | Saat `Equity_start − Equity_now` ≥ $300: sinyal baru `REJECT`. Saat ≥ $500: status hard stop, entry terkunci sampai boundary berikutnya. Timestamp transisi identik dengan perhitungan manual dari jalur harga | `FR-RISK-04`, `SAKSI-C12`, RK-01 |
| P-02 | Boundary hari dan DST | Kerugian $250 sebelum boundary dan $250 sesudahnya; satu varian pada hari perubahan DST | Daily loss di-reset di boundary: tidak ada hari yang mencapai soft stop. Boundary pada hari DST mengikuti aturan yang dicatat (D-01) | RK-01 |
| P-03 | Risiko gabungan | Current loss $200 → sisa kapasitas $300. Satu posisi terbuka dengan forward exposure ke SL $150. Sinyal baru dengan `planned_risk` $200 | 150 + 200 = 350 > 300 → `REJECT`. Varian dengan `planned_risk` $140: 290 ≤ 300 → `ALLOW` | RK-02 |
| P-04 | Tanpa hitung ganda | Posisi long dibuka di 110000, harga sekarang 109800 (floating −$200, sudah masuk current loss), SL 109500, 1 lot | Forward exposure = (109800 − 109500) × 1 lot × $1 = **$300**, bukan $500 dari harga entry | RK-02 |
| P-05 | Leverage efektif pada leverage broker tinggi | Equity $1.000; leverage broker 1:2000; sinyal 1 lot `SYN.A` di 1,10000; fixture batas leverage efektif 10× | Margin = 110.000 ÷ 2000 = $55 (5,5% equity) lolos batas margin 30%. Leverage efektif = 110.000 ÷ 1.000 = 110× > 10× → `REJECT` atau `REDUCE` ke ≤ 0,09 lot | RK-03 |
| P-06 | Batas margin | Posisi yang membuat margin terpakai melewati batas margin fixture | `REJECT` | `FR-RISK-03` |
| P-07 | Cluster USD | Long `SYN.A` 1 lot di 1,10000 (short USD 110.000), long `SYN.B` 1 lot di 1,27000 (short USD 127.000); sinyal short `SYN.C` 1 lot (short USD 100.000); fixture batas short USD 300.000 | Total 337.000 > 300.000 → `REDUCE` ke 0,63 lot (63.000) atau `REJECT` bila di bawah lot minimum. Pilihan REDUCE/REJECT mengikuti aturan yang ditetapkan | RK-06 |
| P-08 | Kill switch persisten | Drawdown peak-to-trough fixture tercapai; engine disimulasikan restart dengan memuat ulang state dari storage | Status `HALT` tetap setelah restart. Entry baru diblokir sampai ada aktivasi manual | RK-04, `FR-BOT-09`, `FR-RISK-11` |
| P-09 | Lot minimum per akun | Satu sinyal untuk akun A (equity $50) dan akun B (equity $10.000) | Akun A `REJECT` (lot di bawah minimum). Akun B `ALLOW`. Research Signal tetap `SIGNAL_CANDIDATE` | RK-08, `FR-UX-01` |
| P-10 | Dua kohor | Lima kandidat; dua ditolak Tier 2 | Signal Quality menilai kelima kandidat; Portfolio-Constrained menilai tiga. Fill, harga, dan biaya untuk kandidat yang sama identik di kedua kohor. Kandidat yang ditolak dilaporkan terpisah sebagai counterfactual. Hasil kedua kohor tidak digabung | `SAKSI-C10`, BS-10 |
| P-11 | Stressed risk membatasi sizing | Dua instrumen dengan jarak SL sama; satu diberi skenario gap fixture yang lebih besar | Instrumen dengan stres lebih besar mendapat lot lebih kecil sesuai rumus yang ditetapkan (D-04) | RK-05 |
| P-12 | Urutan deterministik | Dua sinyal dengan timestamp sama | Diproses dalam urutan tertulis (mis. `signal_id`), dan urutannya tercatat di ledger | `SAKSI-C12` |

## 7. Reproduksi

| ID | Konstruksi | Expected result | Rujukan |
|---|---|---|---|
| R-01 | Jalankan suite dua kali dengan `received_at` berbeda | Digest hasil identik | `TP-07` |
| R-02 | Rekonstruksi dari Evidence Ledger dan rekaman saja | Hasil identik dengan run asli | `SAKSI-C13` |
| R-03 | Ubah satu tick di rekaman | Digest berubah; perubahan terdeteksi | `SAKSI-C13` |

## 8. Mutasi wajib

Setiap mutasi dijalankan pada salinan kode. Suite lulus hanya bila setiap mutasi menyebabkan minimal skenario yang tercantum gagal.

| Mutasi | Skenario yang harus gagal |
|---|---|
| Fill memakai mid, bukan bid/ask | E-01, E-05, M-02 |
| Latency diabaikan | E-01, E-22 |
| Quote pemicu boleh mengisi | E-02 |
| Order dibatalkan saat harga pertama keluar zona | E-03 |
| Sentuhan wick dianggap fill | E-04 |
| SL keluar di harga SL walau ada gap | E-06 |
| TP dulu pada bar ambigu | E-08 |
| Exit event dieksekusi dua kali | E-11 |
| Triple swap diabaikan | E-16 |
| Komisi hanya satu sisi | E-15, M-02 |
| Floating loss dihitung dua kali | P-04 |
| Forward exposure dari harga entry | P-04 |
| Leverage efektif diabaikan | P-05 |
| Kill switch tidak disimpan | P-08 |
| Gap feed tidak ditandai | Q-01 |
| Bar yang belum tersedia ikut dibaca | M-08 |
| Uji statistik tanpa koreksi ketergantungan | M-03 |

## 9. Pertanyaan terbuka

Pertanyaan ini harus dijawab sebelum expected result terkait dikunci. Jawaban yang dipilih tidak boleh diubah setelah melihat hasil.

| No | Pertanyaan | Skenario terdampak |
|---|---|---|
| O-1 | Bila ask + slippage melewati harga limit, apakah fill dibatasi pada harga limit atau order tidak terisi? `SAKSI-C01` menerapkan slippage merugikan, tetapi limit order nyata tidak terisi di atas harga limit | E-01, E-03, E-14 |
| O-2 | Komponen persis `planned_risk`: apakah slippage keluar dan komisi termasuk? | E-05, E-06, P-03 |
| O-3 | Hari triple swap dan waktu rollover per instrumen: dari profil provider atau konfigurasi? | E-16 |
| O-4 | Exit event dieksekusi pada quote pertama setelah event + latency, atau pada open bar berikutnya? | E-10, M-06 |
| O-5 | Batas latency inklusif atau eksklusif? | E-22 |
| O-6 | Kurs dan waktu kurs untuk konversi PnL ke mata uang akun | E-21 |
| O-7 | REDUCE atau REJECT saat batas cluster atau leverage efektif terlewati | P-05, P-07 |
| O-8 | Bentuk evaluator referensi: modul Rust terpisah di folder test, atau bahasa lain | M-04, M-06, M-07 |

## 10. Urutan implementasi yang diusulkan

1. Kelompok Synthetic Execution dan Kualitas Tick, karena deterministik dan paling cepat menemukan bug fill dan biaya.
2. Kelompok Synthetic Portfolio.
3. Evaluator referensi, lalu Kelompok Synthetic Market.
4. Reproduksi dan mutasi.

Implementasi suite menunggu: jawaban O-1 s.d. O-8, strategy trait (`T0-13`), arah short (`T0-06`), tipe desimal (`T0-08`), dan fill bid/ask di SAKSI (`C-01`).
