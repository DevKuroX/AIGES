# Dev Note: Catatan Keputusan Diskusi Simulator (SAKSI)

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Peserta | Owner dan agent |
| Status | **Disepakati dalam diskusi sebagai arah konseptual, belum berlaku.** Belum mengubah dokumen terkunci. Spesifikasi teknis final menunggu PoC-10 (Bab 5). Usulan perubahan dokumen di Bab 7 diterapkan sekaligus setelah seri diskusi selesai, atas keputusan owner (RULES Bab 9.2) |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Bukti | [`docs/research/2026-12-18-riset-domain-trading.md`](../research/2026-12-18-riset-domain-trading.md) (bagian simulator), [`research/poc/tick-recording/`](../../research/poc/tick-recording/README.md) (PoC-01) |
| Seri diskusi | Poin 1: Research Engine ([catatan](2026-12-18-research-engine-decisions.md)). Poin 2: Simulator (catatan ini). Poin berikutnya: bot management, risk |

## 1. Konsep dari owner

Simulator dirancang **independen dari Research Engine**. Research Engine menerbitkan sinyal bermetadata (ID, entry, jenis entry tunggal atau layering, SL, TP, timeframe, trailing). Simulator merekam harga instrumen sinyal sejak sinyal terbit dan memeriksa apakah harga menyentuh entry, SL, atau TP. Hasilnya menunjukkan kualitas sinyal tanpa membuka posisi. Data rekaman juga dapat dipakai sebagai data riset.

Kekhawatiran owner: rekaman banyak instrumen dari beberapa pasar (forex, saham, crypto) pada interval detik atau menit dapat menimbulkan overhead penyimpanan dan memperlambat pemrosesan Research Engine.

Konsep ini sejalan dengan PRD Bab 7.7 dan `FR-SAKSI-01`: SAKSI mengikuti setiap sinyal sejak terbit memakai rekaman harga sesudah sinyal, tanpa entry nyata.

## 2. Temuan yang menjadi dasar

| Temuan | Sumber | Implikasi |
|---|---|---|
| Pengecekan harga per interval (misalnya per jam) melewatkan sentuhan SL/TP yang terjadi di antara dua pengecekan | Penalaran langsung; MT5 dan QuantConnect mendokumentasikan masalah yang sama pada data bar | Penilaian level harus berbasis tick bid/ask |
| MT5 mengisi menit tanpa tick nyata dengan tick sintetis tanpa memberi tahu; "History Quality 100%" dapat muncul walau sebagian besar menit sintetis | Dokumentasi MT5; laporan forum MQL5 (anekdot) | Rekaman tick sendiri lebih dapat dipercaya; cakupan tick dihitung sendiri |
| Kecepatan tulis SQLite WAL batch 1000: 388.413 tick/detik di sandbox, sekitar 100× perkiraan puncak 1.000–4.000 tick/detik | PoC-01 (sandbox, data sintetis) | Kecepatan tulis bukan bottleneck |
| PoC-01 menyimpulkan file biner append-only dipertimbangkan hanya bila terbukti SQLite tidak cukup (ADR-007, `NFR-14`) | PoC-01 | Format penyimpanan tick tidak boleh diputuskan tanpa pengukuran |
| Estimasi beban: 50 instrumen forex/gold/indeks (rata-rata 3 tick/detik) dan 20 instrumen crypto (rata-rata 5 tick/detik) ≈ 21,6 juta tick/hari ≈ 0,6 GB/hari mentah (27 byte/tick, angka PoC-01) | **Estimasi agent dengan asumsi, belum diukur** | Masalah utama adalah volume dan retensi, bukan kecepatan tulis |
| Bar 1 menit untuk 70 instrumen ≈ 100 ribu bar/hari | Estimasi agent | Data riset berbasis bar jauh lebih ringan daripada tick |

## 3. Keputusan yang disepakati

### SM-01 — SAKSI independen dari Research Engine

SAKSI tidak membaca logika, parameter, atau state internal Research Engine. Ia hanya menerima sinyal yang sudah terbit dan menjalankan kontraknya. Pihak yang menilai terpisah dari pihak yang membuat sinyal.

### SM-02 — Penilaian entry, SL, TP, dan trailing berbasis tick bid/ask

- Long: entry di ask; SL, TP, dan trailing dievaluasi di bid.
- Short: entry di bid; SL, TP, dan trailing dievaluasi di ask.
- Trailing mengikuti sisi harga posisi.
- Interval bar (detik, menit, jam) hanya untuk visualisasi dan riset, tidak untuk memutuskan level tersentuh.
- Bila hanya tersedia OHLC dan SL serta TP tersentuh di bar yang sama: SL dianggap lebih dulu dan hasil ditandai ambigu.
- Gap: bila harga melompati SL, harga keluar adalah harga pertama yang tersedia sesudah gap ditambah model slippage, bukan harga SL.

Sesuai `SAKSI-C01`, `SAKSI-C03`, `SAKSI-C04`, dan `FR-SAKSI-04`.

### SM-03 — Rekaman data bertingkat

| Tingkat | Data | Tujuan |
|---|---|---|
| Universe | Bar 1 menit bid/ask | Riset dan pemantauan |
| Active | Tick penuh | Simulasi sinyal aktif |
| Discovery / Calibration | Tick penuh | Instrumen di watchlist Discovery dan kalibrasi biaya |

- **Buffer sebelum sinyal**: rekaman tick tidak boleh hanya dimulai setelah sinyal terbit, karena SAKSI membutuhkan kondisi bid/ask dan spread sebelum entry. Ini sudah diwajibkan `SAKSI-C13` (Pre-Signal Observation Snapshot dari recorder yang berjalan sebelum sinyal). Usulan teknis: buffer tick bergulir di memori untuk instrumen yang dipantau, ditulis ke disk saat sinyal terbit.
- **Batas watchlist**: tingkat Discovery/Calibration memiliki kapasitas maksimum dan kebijakan retensi, agar tidak tanpa sengaja berubah menjadi rekaman tick seluruh universe.
- **Ketergantungan yang belum diketahui**: kemampuan Exness API berlangganan stream tick banyak instrumen sekaligus belum diketahui (PoC-05). Desain tingkat Active dan Discovery menyesuaikan hasil PoC-05.

### SM-04 — Pemisahan konsumen data

| Konsumen | Data yang dibaca |
|---|---|
| Research Engine | Bar sesuai timeframe strategi |
| SAKSI | Tick bid/ask |
| Kalibrasi biaya | Tick dan spread historis |
| Dashboard pasar | Bar dan agregat |
| Evidence Ledger | Hasil dan referensi ke data simulasi |

Strategi yang secara eksplisit membutuhkan mikrostruktur (perilaku tick, spread intraday) tidak dipaksa memakai bar. Strategi tersebut mendeklarasikan kebutuhan datanya di `StrategySpec` dan harus membuktikan manfaatnya.

### SM-05 — Format penyimpanan tick diputuskan oleh PoC-10, bukan sekarang

**Koreksi atas usulan awal agent.** Dalam diskusi, agent mengusulkan tick disimpan di file segmen biner terpisah dari SQLite. Pemeriksaan ulang menunjukkan usulan itu tidak didukung PoC-01: PoC-01 membuktikan SQLite cukup cepat untuk menulis, dan menyimpulkan format biner hanya dipertimbangkan bila terbukti perlu (ADR-007). Karena itu keputusannya adalah:

- Format penyimpanan tick **belum diputuskan**. Dua kandidat diuji di PoC-10:
  1. SQLite (misalnya satu database atau tabel per periode).
  2. File segmen biner append-only per instrumen per periode, dengan metadata dan indeks di SQLite.
- Alasan yang **sah** untuk mempertimbangkan kandidat 2 adalah volume dan retensi (Bab 2 dan SM-07), serta kecepatan membaca untuk agregasi. Kecepatan tulis bukan alasan.
- SQLite tetap menyimpan sinyal, hasil simulasi, Evidence Ledger, dan metadata/indeks data apa pun format tick-nya.

### SM-06 — Integritas, presisi, dan recovery rekaman

Berlaku untuk kandidat format mana pun:

- **Lossless**: harga disimpan sebagai bilangan bulat dalam satuan point/tick instrumen, timestamp dalam bilangan bulat UTC. Kompresi (misalnya delta encoding) wajib lossless. Penghematan penyimpanan tidak boleh mengubah hasil evaluasi SL/TP.
- **Integritas**: setiap segmen atau batch memiliki nomor urut, rentang waktu, jumlah tick, dan checksum.
- **Recovery**: bila proses mati saat menulis, bagian yang tidak utuh terdeteksi dan ditandai. Data yang tersimpan tidak boleh diam-diam dianggap lengkap.

### SM-07 — Retensi tidak boleh merusak reproduksibilitas

`SAKSI-C13` mewajibkan pihak ketiga yang memegang ledger dan rekaman memperoleh hasil yang sama persis. Konsekuensinya:

- Rekaman yang dirujuk oleh sinyal mana pun di ledger **tidak boleh dihapus**.
- Retensi (pemindahan ke arsip atau penghapusan) hanya berlaku untuk rekaman yang tidak dirujuk sinyal.
- Rekaman yang diarsipkan tetap dapat dipulihkan dan diverifikasi dengan hash.
- Catatan konflik: tabel raw saat ini dilindungi trigger penolakan `UPDATE`/`DELETE`. Kebijakan retensi tick perlu dirancang tanpa melanggar prinsip raw immutable, misalnya dengan memindahkan segmen utuh ke arsip, bukan menghapus baris. Ini bagian dari PoC-10.

### SM-08 — Kualitas tick dan status hasil

SAKSI mendeteksi:

- Feed terputus.
- Timestamp tidak berurutan.
- Tick duplikat.
- Bid/ask tidak valid (misalnya bid ≥ ask, nol, atau negatif).
- Perubahan spread ekstrem.
- Selisih waktu antara timestamp provider dan recorder.

Bila ada gap yang membuat urutan SL/TP tidak dapat dipastikan, hasil simulasi ditandai tidak lengkap atau tidak valid, bukan dianggap berhasil. SAKSI tetap simulator konservatif: tick bid/ask tidak merepresentasikan fill aktual, antrean order, atau market impact.

### SM-09 — Kontrak sinyal: lengkap, tanpa tafsiran, tanpa syarat penilaian sendiri

Simulator tidak menafsirkan strategi. Setiap sinyal membawa spesifikasi order yang lengkap:

- Entry dan tipe order.
- Jumlah leg, harga, dan **porsi** setiap leg.
- SL dan TP.
- Aturan trailing.
- Masa berlaku (expiry).
- Aturan pembatalan dan invalidasi.

Dua koreksi atas usulan dalam diskusi:

1. **Asumsi biaya dan eksekusi tidak dibawa oleh sinyal.** Model biaya, latency, slippage, dan kebijakan fill adalah milik SAKSI (berversi per provider/akun, `SAKSI-C08`, ARCHITECTURE Bab 11.1). Bila sinyal membawa asumsi biayanya sendiri, pembuat sinyal ikut menentukan cara sinyalnya dinilai, dan itu melanggar SM-01.
2. **Ukuran leg ditulis sebagai porsi atau fraksi risiko, bukan lot.** Research Signal tidak terikat akun (PRD Bab 7.3). Lot dihitung di Trade Proposal per akun.

### SM-10 — Layering dan trailing mengikuti fase PRD

- P0: model order hipotetis satu-satunya adalah limit order aktif sejak `timestamp_sinyal + latency` sampai expiry (`SAKSI-C01`), dengan exit TP/SL/timeout tunggal (`SAKSI-C11`).
- P1: partial TP dan trailing dinilai sebagai **varian terpisah** dengan parameter berversi; hasilnya tidak menggantikan hasil dasar (`SAKSI-C11`, `FR-RISK-07`). Trailing hanya boleh memperketat risiko, tidak pernah memperlebar SL.
- Layering (entry bertahap beberapa leg) **belum ada di PRD**. Diusulkan diperlakukan seperti trailing: varian terpisah di P1, dinilai terhadap hasil dasar entry tunggal.
- Kontrak sinyal (SM-09) dirancang dengan daftar leg sejak awal agar dapat diperluas tanpa mengubah format, walaupun P0 hanya memakai satu leg.

### SM-11 — Data rekaman sebagai data riset

- Rekaman sendiri dimulai sejak recorder berjalan. Riset tetap membutuhkan data historis dari provider (`OD-05`, `OD-18`).
- Nilai utama rekaman sendiri adalah mengukur kondisi riil di provider eksekusi (spread, slippage, swap, celah feed), yang tidak tersedia di data publik.
- Bar yang dibaca Research Engine dan tick yang dibaca SAKSI harus berasal dari sumber dan versi yang tercatat, agar tidak ada perbedaan data antara pembuat dan penilai sinyal tanpa diketahui.

## 4. Rancangan alur konseptual

```text
Provider feed (bid/ask)
  -> Recorder
       -> buffer tick bergulir (instrumen dipantau)
       -> bar 1 menit bid/ask (seluruh universe)          -> Research Engine
       -> tick penuh (Active, Discovery/Calibration)      -> SAKSI, kalibrasi biaya
  -> Pemeriksaan kualitas tick (SM-08)

Research Engine -> sinyal (kontrak SM-09) -> Evidence Ledger
SAKSI: sinyal + tick + model biaya milik SAKSI -> hasil (filled/unfilled, TP/SL/timeout, ambigu, tidak valid)
                                              -> Evidence Ledger (merujuk segmen rekaman, SM-07)
```

## 5. PoC-10 yang diusulkan

| Atribut | Isi |
|---|---|
| Pertanyaan | Format penyimpanan tick mana yang memenuhi kebutuhan volume, retensi, kecepatan baca, dan integritas? |
| Kandidat | SQLite vs segmen biner append-only dengan indeks di SQLite (SM-05) |
| Data | Rekaman tick bid/ask nyata dari satu provider selama periode yang ditentukan, ditambah data sintetis untuk skala |
| Yang diukur | Kecepatan rekam aktual; ukuran mentah vs terkompresi per tick; kecepatan membaca dan mengagregasi bar; kesamaan bar hasil agregasi dengan data sumber; recovery setelah proses dihentikan paksa; deteksi tick hilang, duplikat, dan tidak berurutan; pengaruh retensi terhadap pembacaan historis dan reproduksi hasil SAKSI |
| Kriteria lulus | Ditetapkan owner sebelum PoC dijalankan, termasuk batas ukuran per tahun yang dapat diterima dan waktu baca maksimum untuk satu tahun bar 1 menit |
| Gerbang | Format tick dan perubahan ARCHITECTURE Bab 8 diputuskan setelah PoC-10. Arsitektur crate tidak diubah sebelum itu |
| Ketergantungan | PoC-05 (kemampuan stream Exness) untuk ukuran tingkat Active/Discovery |

Estimasi di Bab 2, termasuk rasio kompresi, tidak dianggap terbukti sampai PoC-10 selesai.

## 6. Kesesuaian dengan dokumen terkunci

### 6.1 Sudah sesuai

| Keputusan | Rujukan dokumen |
|---|---|
| SAKSI mengikuti sinyal sejak terbit tanpa entry nyata | PRD Bab 7.7, `FR-SAKSI-01` |
| Fill di sisi bid/ask yang benar; latency; harga candle pemicu tidak mengisi | `SAKSI-C01` |
| SL lebih dulu pada bar ambigu dan ditandai | `SAKSI-C03`, `FR-SAKSI-04` |
| Gap melewati SL keluar di harga pertama sesudah gap | `SAKSI-C04` |
| Biaya dari spread bid/ask, komisi, swap, slippage berversi | `SAKSI-C08`, `FR-SAKSI-02` |
| Pre-Signal Observation Snapshot dari recorder sebelum sinyal | `SAKSI-C13` |
| Reproduksi hasil dari ledger dan rekaman | `SAKSI-C13`, `TP-07` |
| Simulator sebagai fungsi murni dengan model biaya dan kontrak asumsi miliknya | ARCHITECTURE Bab 11.1 |
| Price Recorder bagian crate `data` | ARCHITECTURE Bab 4 |
| Format biner/Parquet ditunda sampai terukur | ARCHITECTURE Bab 8.1, ADR-006, ADR-007, `NFR-14` |

### 6.2 Belum ada atau perlu dipertegas

| No | Dokumen sekarang | Keputusan diskusi |
|---|---|---|
| K-09 | Tidak ada konsep rekaman bertingkat; cakupan rekaman tick tidak dibatasi | SM-03 |
| K-10 | ARCHITECTURE Bab 8 hanya menyebut SQLite; tidak ada kebijakan format dan retensi tick | SM-05, SM-07, menunggu PoC-10 |
| K-11 | Raw immutable (trigger) belum memperhitungkan retensi tick | SM-07 |
| K-12 | Aturan kualitas tick dan status hasil "tidak lengkap/tidak valid" belum eksplisit | SM-08 |
| K-13 | Kontrak sinyal belum memuat daftar leg, porsi leg, dan aturan pembatalan; belum ditegaskan bahwa asumsi biaya bukan milik sinyal | SM-09 |
| K-14 | Layering tidak ada di PRD | SM-10 |
| K-15 | PoC-10 belum terdaftar di ROADMAP Bab 6 | Bab 5 |

### 6.3 Kode

Kode SAKSI legacy saat ini berbasis bar harian dan mengisi order saat wick menyentuh harga (G-12 di audit kode). Perubahan fill dikerjakan di `C-01` setelah `OD-15`. Tidak ada perubahan kode dari catatan ini sebelum dokumen diperbarui dan PoC-10 selesai.

## 7. Usulan perubahan dokumen (belum diterapkan)

| Dokumen | Bagian | Usulan |
|---|---|---|
| PRD | Bab 7.7 | Tegaskan SM-01 (independen) dan SM-02 (penilaian berbasis tick; interval hanya untuk tampilan dan riset) |
| PRD | `FR-DATA` / Price Recorder | Requirement rekaman bertingkat, buffer sebelum sinyal, batas kapasitas watchlist (SM-03, K-09) |
| PRD | `FR-SAKSI` | Requirement kualitas tick dan status hasil tidak lengkap/tidak valid (SM-08, K-12) |
| PRD | `FR-RESEARCH-07` / `TP-03` | Kontrak sinyal dengan daftar leg, porsi leg, aturan pembatalan; asumsi biaya bukan milik sinyal (SM-09, K-13) |
| PRD | `SAKSI-C11`, `FR-RISK-07` | Tambahkan layering sebagai varian P1 seperti trailing (SM-10, K-14) |
| ARCHITECTURE | Bab 8 | Setelah PoC-10: format tick, retensi yang menjaga reproduksibilitas, aturan lossless dan integritas (SM-05 s.d. SM-07, K-10, K-11) |
| ARCHITECTURE | Bab 11.1 | Sumber data SAKSI (tick) dan Research (bar) tercatat versinya (SM-11) |
| ROADMAP | Bab 6 | Daftarkan PoC-10 dan kaitkan ke `A-11` dan `C-01` (K-15) |

## 8. Yang sengaja belum diputuskan

- Format penyimpanan tick (SM-05, menunggu PoC-10).
- Ukuran buffer sebelum sinyal, kapasitas watchlist, dan masa retensi tick panas.
- Kriteria lulus PoC-10.
- Model fill untuk data bar-only (`OD-15`) dan parameter latency serta slippage awal.
- Cakupan stream tick Exness (PoC-05).
