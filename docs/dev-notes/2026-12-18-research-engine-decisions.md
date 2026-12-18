# Dev Note: Catatan Keputusan Diskusi Research Engine

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Peserta | Owner dan agent |
| Status | **Diterapkan ke PRD v0.14, ARCHITECTURE v0.14, dan ROADMAP v1.11 (kandidat baseline v2, 18 Des 2026; peta di PRD Lampiran C). Catatan ini tetap dokumen pendukung: alasan dan pembahasan, bukan source of truth.** Bukan persetujuan implementasi |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Bukti | [`docs/research/2026-12-18-riset-domain-trading.md`](../research/2026-12-18-riset-domain-trading.md), riset enam topik: workflow sinyal, strategi baseline, backtesting, LLM/multi-agent, risk/sizing, broker/EA |
| Seri diskusi | Poin 1: Research Engine dan sumber sinyal (catatan ini). Poin berikutnya: bot management, simulator, risk |

## 1. Pertanyaan yang dibahas

Owner mengusulkan lima sumber sebagai "baseline": technical chart, kalender ekonomi, sentimen, berita finansial, dan sumber eksternal lain. Pertanyaannya:

1. Mana yang menjadi baseline utama?
2. Bila sumber-sumber menghasilkan klaim berbeda (satu BUY, lainnya SELL), keputusan mana yang diambil?
3. Bagaimana memastikan Research Engine menghasilkan edge yang benar, bukan sekadar menumpuk modul?

## 2. Temuan bukti yang menjadi dasar

Rincian dan sumber ada di dokumen riset. Ringkasnya:

| Temuan | Kekuatan bukti | Implikasi |
|---|---|---|
| Backtest menjelaskan kurang dari 2,5% variasi Sharpe live (888 algoritma Quantopian). Celahnya melebar seiring jumlah backtest yang dijalankan. | Kuat | Nilai engine ada pada kemampuan menolak sinyal palsu, bukan menemukan banyak sinyal |
| Trend following lambat terdiversifikasi positif di setiap dekade 1880–2016 di 67 pasar, tetapi Sharpe-nya hanya sekitar 0,4 per pasar. | Kuat | Sinyal berbasis harga yang spesifik adalah satu-satunya sumber edge dengan bukti kuat. Hasil backtest Sharpe ≥ 2 adalah tanda bug atau look-ahead |
| Carry FX dan carry/basis crypto menghasilkan premi setelah biaya, dengan risiko crash saat volatilitas melonjak. | Kuat | Carry adalah keluarga sinyal kedua yang terpisah dari trend |
| Pola chart, support/resistance, multi-timeframe, dan liquidity sweep (SMC) tidak memiliki bukti peer-review. Pengecualian: penumpukan order di angka bulat (Osler, NY Fed). | Kuat (ketiadaan bukti) | "Technical chart" tidak dapat menjadi baseline tanpa dipersempit menjadi hipotesis spesifik |
| Sentimen headline GPT-4 tidak lagi untung pada biaya 20 bps pulang-pergi, dan Sharpe-nya meluruh dari 6,54 ke 1,22 dalam tiga tahun. | Kuat, sempit | Berita/sentimen adalah kandidat, bukan penghasil sinyal utama |
| Bot LLM multi-agent turun 51–62% Sharpe setelah batas data latih model (uji ulang independen). LLM menghafal harga historis. | Kuat | Hasil LLM pada data historis bukan data point-in-time |
| Regime filter lebih konsisten mengurangi drawdown daripada menaikkan return. Volatility targeting tidak menaikkan Sharpe di FX dan komoditas. | Kuat | Regime mengatur ukuran posisi, bukan pemicu entry |
| 62,8% trade menang tetapi hanya 16,2% trader untung (broker FX Polandia). | Kuat | Win rate bukan tujuan. Ukurannya expectancy setelah biaya |
| Dengan data harian 2 tahun, hanya sekitar 7 varian yang dapat diuji sebelum hasil tak terbedakan dari kebetulan (Minimum Backtest Length). | Kuat | Setiap bobot, sumber, dan kombinasi yang diuji adalah percobaan yang harus dicatat |
| Penggabungan sinyal profesional (Carver, López de Prado): forecast kontinu per keluarga, bobot berbasis korelasi, tanpa voting. | Lemah (kerangka praktisi), aritmetika transparan | Konflik diselesaikan dengan formula, bukan pemilihan pemenang |

## 3. Keputusan yang disepakati

Setiap keputusan diberi ID `RE-*` agar dapat dirujuk saat dokumen diperbarui.

### RE-01 — Sumber bukan strategi

Technical chart, kalender, sentimen, berita, dan sumber eksternal adalah **sumber input dengan peran berbeda**, bukan lima baseline yang sejajar atau lima mesin penghasil sinyal. Strategi adalah hipotesis spesifik yang dapat diuji, misalnya "trend EWMAC pada bar harian". AIGES menguji hipotesis strategi yang spesifik dan hanya menerima kontribusi sumber yang terbukti meningkatkan hasil.

### RE-02 — Penghasil tesis utama: hipotesis strategi berbasis harga

Istilah "Technical Chart sebagai primary baseline" diganti menjadi **Price-Based Strategy Hypothesis**. Kandidat yang dipertimbangkan:

- Trend following/time-series momentum (misalnya EWMAC atau Donchian pada bar harian).
- Carry, bila tersedia dan relevan untuk kelas asetnya (swap FX, funding/basis crypto).

Keduanya kandidat, bukan otomatis strategi AIGES. Jenis strategi harga pertama **belum diputuskan** dan tetap mengikuti `OD-17`. Strategi pullback IDX di kode legacy bukan baseline resmi dan tidak dianggap terbukti.

### RE-03 — Peran setiap sumber

| Sumber | Peran | Bentuk output |
|---|---|---|
| Hipotesis strategi harga | Penghasil tesis transaksi | Forecast |
| Kalender ekonomi | Gerbang risiko (Event Gate) | Gerbang |
| Fakta terverifikasi (suspensi, aksi korporasi, perubahan status perdagangan) | Gerbang invalidasi | Gerbang |
| Berita | Kandidat forecast | Forecast, setelah lolos uji |
| Sentimen | Kandidat forecast | Forecast, setelah lolos uji |
| Sumber eksternal | Kandidat bukti | Forecast atau gerbang, setelah lolos uji |
| Regime | Pengatur ukuran posisi | Pengali ukuran, bukan pemicu entry |

### RE-04 — Kontrak output: hanya forecast atau gerbang

Setiap sumber wajib menghasilkan salah satu dari dua bentuk yang dapat diuji ulang:

- **Forecast**: nilai numerik dengan definisi jelas, misalnya skala risiko −20 sampai +20, estimasi return, atau probabilitas hasil tertentu. Arah dan besar pengaruhnya dipelajari dari data, tidak diasumsikan. Contoh: mayoritas posisi retail BUY tidak otomatis berarti forecast bullish, karena hubungannya bisa kontrarian.
- **Gerbang deterministik**: `PASS`, `REDUCE`, atau `BLOCK` berdasarkan aturan eksplisit yang tertulis.

Label kategori seperti Support/Conflict/Unknown tidak dipakai sebagai mekanisme keputusan, karena tidak dapat digabung secara matematis maupun diuji. Daftar bukti pendukung dan penentang (`FR-RESEARCH-06`) tetap dipertahankan sebagai penjelasan untuk pengguna, bukan sebagai mekanisme keputusan.

### RE-05 — Penyelesaian konflik dengan formula, tanpa voting dan tanpa diskresi

- Tidak ada majority voting dan tidak ada "pilih pemenang".
- Forecast dari keluarga yang berbeda dijumlah dengan bobot. Contoh: trend +15 dan mean reversion −5 menghasilkan net +10, yaitu BUY dengan ukuran lebih kecil.
- `ABSTAIN` diterbitkan bila forecast bersih di bawah ambang yang ditetapkan dan diuji, bukan setiap kali ada pertentangan.
- Gerbang diterapkan **setelah** forecast bersih dihitung dan tidak ikut dijumlah, untuk mencegah hitungan ganda.
- Tidak ada langkah "evaluasi apakah pertentangan relevan" yang dilakukan per kasus. Semua penanganan konflik berupa rumus atau aturan tertulis.

### RE-06 — Satu keluarga sinyal, satu suara

Sinyal yang mengukur fenomena yang sama dihitung sebagai satu suara. Contoh:

- EWMAC dan momentum berbasis return historis adalah satu keluarga (trend).
- RSI, Stochastic, dan CCI adalah satu keluarga (oscillator).
- Carry adalah keluarga terpisah dari trend.

Varian dalam satu keluarga yang berkorelasi sangat tinggi (misalnya di atas 0,95) tidak ditambahkan.

### RE-07 — Bobot default sama rata

- Bobot awal antar-keluarga sama rata, atau dibagi per kelompok korelasi.
- Bobot hanya boleh menyimpang dari default bila bukti out-of-sample setelah biaya kuat, diuji dengan walk-forward atau validasi yang sesuai.
- Predictive value tidak boleh menjadi alasan untuk terus mengubah bobot sampai ditemukan hasil terbaik.
- Setiap perubahan bobot dicatat sebagai percobaan baru di experiment registry.
- Bobot terpisah per regime tidak dipakai di awal, karena melipatgandakan jumlah parameter.

### RE-08 — Pemisahan kualitas data dari nilai prediktif

| Komponen | Perlakuan |
|---|---|
| Reliability (apakah informasinya benar) | Gerbang kualitas data (`DataQuality`) |
| Freshness | Gerbang kualitas data dan point-in-time |
| Timeframe (sesuai horizon) | Gerbang kelayakan |
| Predictive value (apakah membantu memprediksi) | Diukur out-of-sample setelah biaya |
| Kontribusi forecast | Bobot sesuai RE-07 |
| Invalidation | Gerbang deterministik berbasis fakta |

Informasi bisa 100% benar tetapi tidak memiliki nilai prediktif. Keduanya tidak dicampur dalam satu skor.

### RE-09 — Invalidation hanya dari fakta

Fakta terverifikasi yang memenuhi aturan invalidasi membatalkan tesis tanpa menunggu skor. Contoh fakta: suspensi resmi, aksi korporasi terverifikasi, perubahan status perdagangan. Berita yang memperkirakan harga akan turun adalah forecast atau opini, bukan invalidation.

### RE-10 — Gerbang juga hipotesis yang diuji

Gerbang punya biaya, yaitu peluang yang terlewat. Manfaatnya diuji lewat kandidat yang diblokir, yang tetap dinilai counterfactual oleh SAKSI. Bila kandidat yang diblokir rata-rata menguntungkan setelah biaya, gerbang tersebut dilonggarkan atau dibuang.

### RE-11 — Tujuan engine: expectancy, bukan win rate

Tujuannya adalah expectancy positif yang stabil setelah biaya dan risiko diperhitungkan. Win rate adalah salah satu metrik, bukan tujuan. Sumber atau aturan yang menaikkan win rate tetapi menurunkan expectancy (misalnya karena memperkecil profit) tidak dipertahankan. Evaluasi kontribusi mencakup expectancy per trade, profit factor, maximum drawdown, risk-adjusted return, false positive rate, jumlah transaksi, performa per kondisi pasar, dan stabilitas out-of-sample.

### RE-12 — Multiple testing dan data point-in-time sejak awal

- Setiap konfigurasi, kombinasi sumber, dan bobot yang diuji, termasuk yang gagal, masuk ke experiment registry.
- Evaluasi memperhitungkan multiple testing, termasuk Deflated Sharpe Ratio, dengan asumsi dan keterbatasannya dicatat. Deflated Sharpe bukan jaminan strategi bertahan. Tetap dibutuhkan data out-of-sample yang tidak dipakai untuk pemilihan strategi, serta evaluasi stabilitas dan biaya.
- Data berita dan sentimen wajib memiliki timestamp ketersediaan asli, bukan sekadar tanggal publikasi atau data yang dikumpulkan belakangan.
- Hasil LLM tidak dianggap data historis point-in-time hanya karena input beritanya berasal dari masa lalu. Berita dan sentimen tetap berstatus kandidat sampai masalah ini teratasi.

### RE-13 — Benchmark nol di gerbang promosi

Selain uji statistik, strategi harus mengalahkan dua patokan dengan biaya dan aturan exit yang sama:

- Random entry dengan frekuensi dan exit yang sama.
- Buy-and-hold yang di-vol-target pada universe yang sama.

Tanpa itu, edge tidak dianggap terbukti.

### RE-14 — Model A sebagai awal, Model C sebagai jalur promosi

- **Model A (awal):** hipotesis strategi harga menjadi penghasil tesis. Sumber lain menjadi gerbang, invalidasi, atau kandidat forecast.
- **Model C (jalur promosi):** sumber mana pun boleh menjadi strategi mandiri di strategy library bila lolos gerbang yang sama, yaitu SAKSI, Deflated Sharpe, kontrol multiple testing, biaya, dan benchmark nol.
- **Model B (setiap sumber menghasilkan tesis sendiri sejak awal):** ditolak, karena memperbanyak generator hipotesis berarti memperbanyak sinyal palsu yang tampak bagus.

Alasan utama memilih Model A bukan kesederhanaan, melainkan karena Model A membatasi ruang pencarian hipotesis dan mengurangi risiko data mining sebelum AIGES memiliki bukti edge.

## 4. Rancangan alur konseptual

```text
Hipotesis strategi harga (per keluarga: trend, carry)
  -> Forecast per keluarga (skala risiko)
  -> Penggabungan: jumlah berbobot, default sama rata (RE-05, RE-07)
  -> Ambang: forecast bersih kecil = ABSTAIN
  -> Pengatur ukuran oleh regime (RE-03)
  -> Gerbang: kualitas data, point-in-time, kelayakan timeframe (RE-08)
  -> Gerbang: invalidasi fakta (RE-09), kalender/Event Gate
  -> Risk Tier 1 dan Tier 2
  -> SAKSI: kandidat lolos dan kandidat ditolak (counterfactual)
  -> Gerbang promosi: OOS, Deflated Sharpe, multiple testing, benchmark nol (RE-12, RE-13)
  -> Strategy library (jalur Model C)
```

Ini pemisahan tanggung jawab di dalam pipeline Research Engine, bukan daftar engine atau proses terpisah.

## 5. Kesesuaian dengan dokumen terkunci

Hasil pemeriksaan terhadap PRD v0.13 dan ARCHITECTURE v0.13:

### 5.1 Sudah sesuai

| Keputusan | Rujukan dokumen |
|---|---|
| Berita dan sentimen sebagai hipotesis yang diuji terhadap baseline tanpa berita | `FR-RESEARCH-15` |
| Strategi sebagai hipotesis berversi; aktif hanya setelah lolos SAKSI (jalur Model C) | `FR-RESEARCH-13`, `FR-RESEARCH-18` |
| Trial registry dan koreksi multiple testing | PRD Bab 7.6, `SP-03` |
| Expectancy setelah biaya sebagai ukuran, bukan win rate | `SP-02` |
| Baseline pasif dan pattern acak sebagai pembanding | `SP-03` |
| Degradasi out-of-sample | `SP-05`, `FR-SAKSI-08` |
| Kalender di Event Gate, terpisah dari Research; kandidat yang diblokir dinilai counterfactual | ARCHITECTURE Bab 10.1, PRD Bab 7.3 |
| Point-in-time dan ABSTAIN sebagai hasil sah | ARCHITECTURE Bab 7.5, `FR-RESEARCH-09` |
| Indikator adalah pengukuran, bukan voting | PRD Bab 7.4 (peran Technical), Bab 7.6 |

### 5.2 Bertentangan atau belum ada

| No | Dokumen sekarang | Keputusan diskusi | Dampak bila tidak diubah |
|---|---|---|---|
| K-01 | `FR-RESEARCH-05` mendaftar enam keluarga pattern price action (trend pullback, breakout-retest, range rejection, liquidity sweep reversal, compression expansion, failed breakout) sebagai pattern awal | RE-02: trend following dan carry menjadi kandidat utama. Pola tanpa bukti hanya boleh diuji sebagai hipotesis biasa | Strategi awal dipilih dari keluarga dengan bukti lemah atau nol |
| K-02 | `FR-RESEARCH-11`: bukti yang konflik menghasilkan ABSTAIN, bukan rata-rata paksa | RE-05: forecast dijumlah dengan bobot; ABSTAIN hanya bila forecast bersih di bawah ambang | Banyak sinyal dengan edge terbuang setiap kali ada satu sumber menentang |
| K-03 | `FR-RESEARCH-11`: bobot out-of-sample per regime | RE-07: bobot default sama rata, tanpa bobot per regime di awal; regime mengatur ukuran (RE-03) | Jumlah parameter berlipat, mudah overfitting |
| K-04 | Kontrak output sumber belum didefinisikan; `ResearchOutput` berupa kandidat diskrit dengan bukti pendukung/penentang | RE-04: setiap sumber menghasilkan forecast atau gerbang | Penggabungan tidak dapat diuji ulang dan cenderung diskresioner |
| K-05 | Ukuran posisi tidak dikaitkan dengan kekuatan forecast; setiap sinyal diskrit dengan R tetap | RE-05: forecast bersih ikut menentukan ukuran | Sinyal lemah dan kuat diperlakukan sama |
| K-06 | Benchmark random entry dan buy-and-hold ber-vol-target belum tertulis eksplisit dengan biaya dan exit identik | RE-13 | Benchmark dapat dipilih yang mudah dikalahkan |
| K-07 | Gerbang (kalender, invalidasi) belum diwajibkan diuji manfaatnya | RE-10 | Gerbang yang merugikan tidak terdeteksi |
| K-08 | `FR-RESEARCH-06` memakai daftar bukti pendukung/penentang | RE-04: dipertahankan sebagai penjelasan, bukan mekanisme keputusan | Tidak ada bila diberi catatan peran |

### 5.3 Kode

Kode belum sesuai. Isinya baru satu strategi pullback IDX legacy, tanpa strategy trait. Trait dikerjakan di `T0-13` (ADR-034) dan tidak terhalang keputusan di atas. Perubahan perilaku pada K-01 s.d. K-07 tidak dikerjakan sebelum dokumen diperbarui.

## 6. Usulan perubahan dokumen (diterapkan di PRD v0.14)

Diterapkan sekaligus setelah seri diskusi selesai, atas keputusan owner. Setiap perubahan menaikkan versi dokumen terkait.

| Dokumen | Bagian | Usulan |
|---|---|---|
| PRD | Bab 7.6 | Tambahkan prinsip RE-01, RE-03, dan RE-14 (Model A dengan jalur promosi Model C). Regime ditulis sebagai pengatur ukuran |
| PRD | `FR-RESEARCH-05` | Daftar keluarga awal memuat trend following/time-series momentum dan carry sebagai kandidat utama. Pola price action lain tetap boleh diuji sebagai hipotesis biasa. Pemilihan akhir tetap `OD-17` (K-01) |
| PRD | `FR-RESEARCH-11` | Ganti dengan penggabungan forecast berbobot, bobot default sama rata, ABSTAIN berdasarkan ambang forecast bersih, tanpa bobot per regime di awal (K-02, K-03) |
| PRD | Requirement baru | Kontrak output sumber: forecast atau gerbang (RE-04). Satu keluarga satu suara (RE-06). Gerbang diuji counterfactual (RE-10) |
| PRD | `SP-03` | Benchmark random entry dan buy-and-hold ber-vol-target dengan biaya dan exit identik (RE-13, K-06) |
| PRD | `FR-RESEARCH-06` | Catatan bahwa bukti pendukung/penentang adalah penjelasan, bukan mekanisme keputusan (K-08) |
| PRD | `OD-17` | Diperbarui agar mencakup ambang ABSTAIN, skala forecast, dan pengelompokan keluarga |
| ARCHITECTURE | Bab 9.2–9.3 | `ResearchOutput` atau tipe pendampingnya memuat forecast numerik per keluarga dan forecast bersih. Tipe gerbang `PASS`/`REDUCE`/`BLOCK`. Lima lapisan tetap struktur bukti |
| ARCHITECTURE | Bab 10.3 | Sizing menerima pengali dari forecast bersih dan regime, tetap dibatasi master rules (K-05) |
| ROADMAP | P0-B | Task untuk penggabungan forecast, benchmark nol, dan uji counterfactual gerbang |

## 7. Yang sengaja belum diputuskan

- Jenis strategi harga pertama dan parameternya (`OD-17`).
- Skala forecast, ambang ABSTAIN, dan cara memetakan forecast ke ukuran posisi.
- Rumus regime yang dipakai sebagai pengatur ukuran.
- Aturan blackout kalender (misalnya rentang waktu di sekitar rilis berdampak tinggi). Manfaatnya belum terkuantifikasi dan diuji lewat RE-10.
- Sumber data berita dan sentimen yang memiliki timestamp ketersediaan asli.

## 8. Catatan untuk diskusi berikutnya

Ditemukan saat pemeriksaan, tidak diputuskan di sini:

- `FR-RISK-04` dan `AS-02` menyebut batas rugi harian 5–10%. Riset menunjukkan acuan industri lebih ketat: prop firm 3–5% harian dengan kill switch 10% dari puncak. Ini dibahas di poin risk, bersama `OD-03`.
- Exness memakai stop-out 0% dan leverage tanpa batas, sehingga seluruh batas risiko harus ditegakkan di dalam AIGES. Ini dibahas di poin risk dan simulator.
- Kebijakan fill konservatif untuk simulator (bid/ask, spread persentil per jam, SL lebih dulu pada bar ambigu, rekaman tick sendiri) dibahas di poin simulator, bersama `OD-15`.
