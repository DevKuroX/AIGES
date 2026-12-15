# Perbandingan Rancangan Konseptual vs PRD AIGES v0.4 dan architecture.md v0.3

**Tanggal:** 15 Desember 2026  
**Dokumen konseptual:** `~/workspace/user/files/rangkuman_0_3jcc.md`  
**Pembanding:** `~/workspace/aiges/PRD-AIGES.md` versi 0.4 dan `~/workspace/aiges/architecture.md` versi 0.3 (Proposed Architecture)  
**Status:** Analisis perbandingan. Dokumen ini tidak mengubah PRD, architecture, roadmap, kontrak P0, dan tidak mengizinkan coding.

## 1. Kesimpulan utama

Rancangan konseptual **searah** dengan PRD v0.4 dan architecture.md. Keduanya menolak gagasan AIGES sebagai signal generator BUY/SELL dan menempatkan pusat sistem pada keputusan berbasis bukti: research menghasilkan kandidat, SAKSI/shadow evaluation menilai kualitasnya tanpa modal nyata, Risk Guard/master rules membatasi risiko, eksekusi hanya tahap akhir, dan outcome feedback menilai apakah strategi masih sehat.

Perbedaannya bukan pada filosofi, tetapi pada **tingkat keketatan, urutan pembuktian, dan ruang lingkup**:

- Rancangan konseptual menggambarkan bentuk akhir sistem yang luas: multi-asset, multi-account, multi-provider, Research/Explore/Executor Worker, risk allocation, execution, dan enam area workspace.
- PRD v0.4 mempersempit pembuktian pertama menjadi saham IDX P0-A sampai P0-D, tanpa Bot Manager lengkap, tanpa eksekusi broker, tanpa crypto, dan dengan kontrak simulator serta metodologi statistik yang jauh lebih ketat.
- architecture.md menerjemahkan penyempitan itu menjadi modular monolith Rust, enam kelompok crate, SQLite P0, dan worker P0 khusus Data Recorder. Bot Manager P1 dan broker execution P2.

Dengan kata lain, rancangan konseptual adalah **peta arah produk**, sedangkan PRD dan architecture adalah **kontrak pembuktian bertahap**. Rancangan konseptual tidak boleh dibaca sebagai izin memperluas P0.

## 2. Keselarasan inti

| Dimensi | Rancangan konseptual | PRD v0.4 / architecture.md | Penilaian |
|---|---|---|---|
| Definisi produk | Bukan signal generator; alur Market Research → Signal Intelligence → Shadow Evaluation → Risk Allocation → Execution → Outcome Feedback | Workspace riset independen; SAKSI hakim kualitas sinyal; eksekusi lapisan terakhir | Selaras |
| Research | Mulai dari regime dan struktur, bukan voting indikator | Pattern adalah hipotesis terspesifikasi; bukti pendukung dan penentang wajib; skor mentah bukan probabilitas | Selaras, PRD lebih ketat |
| ABSTAIN | WAIT/ABSTAIN keputusan sah | ABSTAIN sah, dibedakan `ABSTAIN_WITH_CANDIDATE` dan `ABSTAIN_NO_SETUP`, ikut dinilai sesuai jenisnya | Selaras, PRD lebih presisi |
| Shadow evaluation | Semua sinyal dinilai walau tidak dieksekusi | SAKSI menilai sinyal eksekutabel dan counterfactual yang memenuhi syarat; kontrak fill konservatif | Selaras, PRD lebih ketat |
| Biaya | Spread, komisi, swap, slippage masuk hasil bersih | Model biaya berversi per sekuritas/provider; expectancy setelah biaya | Selaras |
| Ambiguitas TP/SL | Satu candle menyentuh TP dan SL harus ambigu atau memakai resolusi lebih tinggi | Hasil utama ambigu-konservatif dihitung SL dulu; sensitivitas TP-dulu terpisah | Selaras, PRD lebih konservatif |
| Worker | Research, Explore, Executor di bawah Master Risk Controller | Bot Leader, Research, Trading/Worker P1; P0 proses sederhana dan Data Recorder | Selaras arah, berbeda fase dan nama peran |
| Risk hierarchy | Master Rules > Asset/Account Rules > Bot Rules | Master rules tidak dapat dinegosiasi bot; Risk Guard berhak veto | Selaras |
| Sizing | Risk budget dibagi risiko per lot termasuk biaya, dibulatkan ke bawah, tolak bila minimum lot melewati budget | Rumus berbasis risk budget dan jarak invalidasi, dibulatkan ke bawah ke lot, ABSTAIN bila tidak layak | Selaras |
| Feedback | Strategy health dan outcome feedback | Drift monitor, karantina, promosi bergerbang, atribusi per versi/pattern/regime/sesi | Selaras |
| Kritik | Overengineering, false confidence, risk illusion | P0 sempit, Statistical PASS, anti false discovery, risiko gap diakui | Selaras |

## 3. Hal yang sudah tercakup PRD/architecture

### 3.1 Research bukan voting indikator

Rancangan konseptual memperingatkan RSI, MACD, MA, Bollinger, dan Fibonacci dapat mengukur fenomena yang sama. PRD menegakkan prinsip ini melalui FR-RESEARCH-05 dan FR-RESEARCH-06: pattern harus terspesifikasi sebagai hipotesis, memiliki kondisi pembentukan, konfirmasi, invalidasi, parameter, kondisi tidak berlaku, horizon, dan data yang dibutuhkan. Bukti pendukung dan penentang wajib dicatat.

Architecture menempatkan fungsi ini di crate `research`, terpisah dari `risk-event` dan `saksi-stats`.

### 3.2 Historical repository dan recorder terpisah

Konsep membedakan Historical Market Repository dan Price Recorder. PRD membedakan data historis beridentitas sumber, perekaman harga berinterval, gap eksplisit, validasi fail-closed, dan karantina. Architecture menambahkan pemisahan raw, normalized, dan derived data serta larangan menimpa raw data diam-diam.

PRD dan architecture lebih ketat karena menuntut timestamp sumber, timestamp terima, identitas instrumen/sesi, status adjusted/unadjusted, suspensi, dan corporate action.

### 3.3 Shadow evaluation adalah SAKSI

Konsep Shadow Evaluation pada dasarnya adalah SAKSI. PRD memberi kontrak yang lebih lengkap:

- satu model order hipotetis P0: limit aktif sejak timestamp sinyal + latency sampai expiry;
- sentuhan entry zone tidak otomatis membuktikan fill;
- gap melewati SL menghasilkan kerugian aktual, dapat melebihi 1R;
- suspensi membekukan posisi hipotetis;
- corporate action tidak boleh menciptakan profit semu;
- timeout dan unfilled adalah kategori tersendiri;
- partial TP/trailing hanya varian hipotesis P1;
- portfolio simulation minimum untuk posisi overlap dan daily loss;
- rekonstruksi independen dari ledger.

### 3.4 Risk allocation dan master rules

Konsep membedakan allocation cap, trade risk cap, dan portfolio/daily loss cap. PRD membedakan capital allocation, exposure, risk per trade, daily loss limit, dan RR. PRD juga menambahkan tiga angka risiko yang tidak ada di dokumen konseptual:

- `planned_risk`;
- `stressed_risk`;
- `actual_simulated_risk`.

Ini penting karena SL tidak menjamin batas kerugian maksimum ketika harga gap.

### 3.5 Worker tidak bebas

Konsep menolak bot yang membuat dan menjalankan keputusan sendiri. PRD dan architecture sepakat: Research tidak memiliki jalur order, Leader tidak mengirim order sendiri, UI tidak memiliki jalur order langsung, AI/MCP hanya observasi/analisis, dan eksekusi membutuhkan token Risk pada tahapnya.

## 4. Tambahan bernilai dari rancangan konseptual

Bagian berikut belum sejelas itu di PRD/architecture dan layak dipertimbangkan sebagai amendemen masa depan, bukan perubahan diam-diam.

### 4.1 Lima lapisan Research Engine

Konsep menawarkan urutan eksplisit:

1. Market Regime.
2. Market Structure.
3. Technical & Momentum.
4. Context & Event.
5. Setup & Decision.

PRD memiliki konteks interval besar, trigger interval kecil, pattern hypothesis, evidence, intermarket context, Event Gate, dan market condition, tetapi tidak mengunci lima lapisan ini sebagai struktur research. Architecture juga belum menamai lima lapisan tersebut.

Nilai tambahnya adalah urutan berpikir yang mencegah indikator mendahului regime dan struktur. Risikonya: Layer 3 dapat berubah menjadi voting indikator bila tidak diikat ke hipotesis pattern PRD.

**Rekomendasi:** kandidat adaptasi sebagai struktur internal research, dengan syarat Layer 3 hanya menghasilkan fitur/bukti untuk hipotesis terspesifikasi, bukan suara BUY/SELL independen.

### 4.2 Explore Worker

Konsep memisahkan Explore Worker untuk mencari instrumen potensial, berita, referensi, perubahan regime, dan konteks. PRD/architecture menyebar fungsi ini ke data ingestion, Top Mover, kalender, berita metadata, Event Gate, dan research context. Tidak ada Explore Worker sebagai peran eksplisit.

Nilai tambahnya adalah job desk pencarian konteks yang jelas. Risikonya adalah menambah worker dan ketergantungan sebelum P0 terbukti. Konsep sendiri memperingatkan Research tidak boleh bergantung berlebihan pada Explore.

**Rekomendasi:** tunda sebagai peran P1. Pada P0, fungsi explore tetap menjadi tugas data/research sederhana dan Data Recorder, bukan bot baru.

### 4.3 Market Profile per instrumen

Konsep mengusulkan liquidity, volatility, cost, trading session, market regime, dan data quality profile. PRD memiliki universe berversi, profile parameter per instrumen/timeframe, model biaya, sesi, dan kualitas data, tetapi belum menyatukannya sebagai Market Profile.

**Rekomendasi:** kandidat adaptasi P0/P1 sebagai kontrak metadata instrumen, terutama untuk universe IDX, likuiditas, fraksi harga, ARA/ARB, suspensi, dan biaya. Jangan menjadikannya skor kelayakan yang tidak terkalibrasi.

### 4.4 Tiga objek: Research Signal, Trade Proposal, Execution Order

Ini tambahan konseptual paling penting untuk tahap multi-account/provider. PRD sudah membedakan sinyal, identitas account/order, token otorisasi, dan eksekusi, tetapi belum menamai Trade Proposal sebagai objek kontrak tersendiri.

Pemisahan ini benar karena satu Research Signal dapat menghasilkan proposal berbeda per akun, provider, saldo, mata uang, leverage, spread, minimum lot, dan biaya. Satu akun dapat ALLOW, akun lain REJECT.

**Rekomendasi:** adopsi sebagai kontrak desain P1/P2 sebelum eksekusi multi-account. Tidak dibutuhkan untuk membuktikan sinyal IDX P0, tetapi arsitektur data tidak boleh mengunci sinyal langsung menjadi order.

### 4.5 Signal Intelligence Scorecard

Konsep mengusulkan tampilan win rate, net expectancy, profit factor, drawdown, jumlah sampel, regime terbaik/terburuk, periode, dan ketidakpastian. PRD sudah mewajibkan expectancy, winrate, MFE, MAE, waktu hasil, pemotongan dimensi, confidence interval, baseline, dan multiple testing. Yang belum eksplisit adalah bentuk scorecard sebagai kontrak tampilan/keputusan.

**Rekomendasi:** adaptasi sebagai tampilan SAKSI, dengan syarat selalu menampilkan jumlah sampel, periode, versi engine, biaya, hasil ambigu/unfilled, dan ketidakpastian. Scorecard tidak boleh menjadi confidence marketing.

### 4.6 Strategy Health Monitor

Konsep memberi status `HEALTHY`, `DEGRADING`, `SUSPENDED`, dan `REVALIDATION_REQUIRED`. PRD memiliki drift monitor, karantina, alokasi nol, dan pembuktian ulang, tetapi belum menamai status kesehatan strategi.

**Rekomendasi:** adaptasi P1 sebagai state operasional yang terikat pada batas drift dan kontrak promosi. Status tidak boleh berubah hanya karena satu periode buruk.

### 4.7 Cross-Market Intelligence dan Portfolio Risk Aggregator

PRD memiliki konteks IHSG/regime, intermarket P1, exposure agregat, posisi overlap, floating/realized PnL, dan daily loss. Konsep memperluasnya ke korelasi lintas instrumen, mata uang, sektor, aset, akun, dan provider.

Nilai tambahnya nyata untuk multi-account: dua akun berbeda tidak berarti risiko independen. Namun PRD P0 hanya membutuhkan portfolio simulation minimum, bukan optimizer atau aggregator lintas provider.

**Rekomendasi:** portfolio aggregator lintas akun/provider adalah P1/P2. Cross-market context IDX/IHSG sudah P0 dalam batas PRD; DXY/yield/BTC mengikuti tahap aset dan hipotesisnya.

### 4.8 Enam area workspace

Konsep mengusulkan Market Intelligence, Research Lab, Signal & Shadow Lab, Risk & Portfolio, Execution Center, dan Worker & Data Center. Architecture memiliki Tauri workspace, dashboard, kalender/berita/Top Mover context views, job/recording monitoring, evidence inspection, dan SAKSI reports, tetapi frontend belum final dan enam area itu belum menjadi kontrak UI.

**Rekomendasi:** perlakukan sebagai kandidat information architecture, bukan requirement P0. Execution Center tidak boleh mendahului gerbang eksekusi, dan UI tidak boleh memiliki lifecycle recording/research/execution.

## 5. Ketegangan dan perbedaan yang harus diputuskan

### 5.1 Ruang lingkup dan urutan

Konsep membahas saham, forex, crypto, indeks, multi-account, provider Exness/OANDA, dan execution dalam satu gambaran. PRD menetapkan:

- bukti pertama saham IDX;
- forex P1;
- Bot Manager P1;
- eksekusi demo/canary/live setelah gerbang bukti;
- crypto di luar scope saat ini;
- indeks sebagai konteks/regime.

Ini bukan konflik filosofi, tetapi konflik bila konsep dibaca sebagai scope P0. PRD harus menang untuk urutan pembuktian sampai pengguna mengubahnya secara eksplisit.

### 5.2 Nama dan fase worker

Konsep: Research Worker, Explore Worker, Executor Worker, Master Risk Controller.

PRD: Bot Leader, Bot Research, Bot Trading/Worker pada P1; P0 proses riset sederhana.

Architecture: worker P0 hanya Data Recorder; Bot Manager P1; Trading Bot masa depan di luar bukti IDX awal.

Pemetaan yang masuk akal:

| Konsep | PRD/architecture | Catatan |
|---|---|---|
| Research Worker | Bot Research P1 / proses riset P0 | Tidak boleh order |
| Explore Worker | Data, Top Mover, kalender, berita metadata, Event Gate context | Belum menjadi peran bot tersendiri |
| Executor Worker | Bot Trading/Worker dan broker adapter tahap eksekusi | Bukan P0 |
| Master Risk Controller | Master rules + Risk Guard + Event Gate | Bukan bot analis; otoritas Leader masih open decision |

### 5.3 Lifecycle sinyal

Konsep memakai `CANDIDATE`, `QUALIFIED`, `ACTIVE`, `TRIGGERED`, `EXPIRED`, `INVALIDATED`, `CANCELLED`, `CLOSED`.

PRD P1 memakai watching, armed, triggered, active, weakened, invalidated, expired, abstain, blocked, quarantined, closed. PRD P0 juga membedakan jenis keputusan eksekutabel, `ABSTAIN_WITH_CANDIDATE`, dan `ABSTAIN_NO_SETUP`.

Perlu pemetaan resmi bila lifecycle konsep diadopsi. `QUALIFIED` dan `ACTIVE` berpotensi tumpang tindih; `CLOSED` pada konsep berarti simulasi selesai, sedangkan pada posisi nyata dapat berarti posisi tertutup. `CANCELLED` perlu dibedakan dari invalidated, expired, blocked, dan rejected oleh Risk.

### 5.4 Entry model

Konsep mengizinkan market, limit, stop, stop-limit, dan conditional. PRD P0 hanya mengizinkan satu model order hipotetis: limit aktif sampai expiry. Model lain adalah hipotesis/varian tahap berikutnya dan tidak boleh dipilih setelah melihat hasil.

Ini perbedaan penting untuk kejujuran SAKSI. Menambah entry model berarti menambah hipotesis dan risiko multiple testing.

### 5.5 Angka alokasi dan risiko

Konsep memakai contoh equity $100, allocation cap $30, protected capital $70, risiko transaksi $0,50, dan batas harian $2 sebagai ilustrasi. PRD memperlakukan 30% alokasi, batas rugi harian 5–10%, dan target scalping 2% sebagai asumsi awal yang wajib divalidasi, bukan parameter final.

Tidak ada angka konsep yang boleh menjadi master rule tanpa keputusan pengguna dan bukti.

### 5.6 Berita, explore, dan cross-market

Konsep memberi Explore Worker tugas mengumpulkan berita dan konteks. PRD membatasi berita P0 hanya metadata konteks di evidence ledger, bukan input sinyal. Sentimen/reaksi berita adalah hipotesis P1 yang harus membuktikan tambahan edge out-of-sample.

Karena itu Explore Worker tidak boleh menjadi jalur belakang untuk memasukkan opini berita ke sinyal P0.

### 5.7 Universe dan Top Mover

Konsep menyebut top pair/instrumen dan memperingatkan volume tinggi saja tidak cukup. PRD lebih ketat: universe eksplisit dan berversi, perubahan tercatat, Top Mover IDX hanya konteks pasar/kandidat universe dan bukan pemicu entry.

Konsep belum membahas survivorship bias, universe masa depan, delisting, dan point-in-time membership. PRD dan pekerjaan P0-A menuntut hal itu.

## 6. Hal penting di PRD/architecture yang belum cukup dibahas konsep

1. **Point-in-time data:** informasi apa yang tersedia pada saat keputusan dibuat, termasuk timestamp sumber, timestamp terima, dan keterbatasan histori.
2. **Mikrostruktur IDX:** lot, fraksi harga, ARA/ARB, suspensi, corporate action, antrean/likuiditas, pajak dan biaya sekuritas.
3. **Kontrak fill konservatif:** latency, bukti fill, harga terburuk, gap, ambiguitas, timeout, unfilled.
4. **ABSTAIN split:** kandidat ditolak berbeda dari tidak ada setup; parameter sintetis dilarang.
5. **Portfolio simulation deterministik:** overlap, modal tersedia, exposure agregat, floating/realized PnL, urutan sinyal bertimestamp sama, soft/hard stop.
6. **Statistical PASS:** penguncian hipotesis/baseline/jendela/metode sebelum uji, confidence interval yang memperhitungkan ketergantungan, baseline pembanding, koreksi multiple testing, stabilitas antarperiode, degradasi OOS.
7. **Kontrak promosi:** versi persis, sampel dan periode per tahap, perubahan parameter menciptakan versi baru, drift/karantina, token/kill switch/reconciliation sebelum canary/live.
8. **Event Gate:** pemisahan event detection, classification, market condition, dan strategy response; timestamp konflik fail-closed; shock dideteksi dari anomali terukur.
9. **Kalender, berita, Top Mover:** batas P0/P1 dan sumber data yang belum dipilih serta wajib diverifikasi lisensi/timestamp.
10. **Keamanan dan packaging:** secret di credential store, larangan token backup dan artefak build terduplikasi.
11. **Architecture process boundary:** modular monolith, enam crate, Data Recorder worker, SQLite P0, DuckDB deferred, Parquet opsional, plugin/subprocess hanya untuk isolasi.
12. **Status dokumen:** architecture masih Proposed Architecture dan belum dinyatakan konsisten final dengan PRD; persetujuan dokumen bukan baseline final dan bukan izin coding.

## 7. Penilaian per gagasan

| Gagasan konsep | Penilaian terhadap PRD/architecture |
|---|---|
| Alur research → shadow → risk → execution → feedback | Sudah menjadi arah PRD; tidak perlu perubahan filosofi |
| Lima lapisan Research Engine | Kandidat adaptasi struktur research; belum kontrak resmi |
| Lifecycle sinyal konsep | Perlu pemetaan ke lifecycle PRD dan ABSTAIN split |
| Historical Repository vs Price Recorder | Sudah tercakup dan diperketat PRD/architecture |
| Market Profile | Kandidat adaptasi metadata instrumen |
| Shadow Evaluation | Sudah menjadi SAKSI dengan kontrak lebih ketat |
| Research/Explore/Executor Worker | Arah selaras; Explore belum peran resmi, Executor bukan P0 |
| Research Signal / Trade Proposal / Execution Order | Tambahan penting untuk P1/P2 multi-account |
| Allocation/trade/portfolio caps | Sudah tercakup; PRD menambahkan planned/stressed/actual risk |
| Master Rules hierarchy | Sudah tercakup |
| TP net setelah biaya | Sudah tercakup |
| Entry models beragam | Hanya limit hipotetis pada P0; model lain hipotesis berikutnya |
| Scorecard | Kandidat tampilan SAKSI dengan ketidakpastian |
| Strategy Health Monitor | Kandidat state P1 terikat drift/promosi |
| Cross-Market Intelligence | Sebagian P0 untuk IHSG; selebihnya tahap aset/hipotesis |
| Portfolio Risk Aggregator | Minimum portfolio simulation P0; lintas akun/provider P1/P2 |
| Enam area workspace | Kandidat information architecture; bukan kontrak UI P0 |
| Multi-account/provider execution | Arah masa depan; bukan gerbang P0 |
| Crypto | Di luar scope PRD saat ini |

## 8. Rekomendasi keputusan

1. **Jangan ubah PRD v0.4 atau architecture.md hanya karena dokumen konseptual ini.** Dokumen konseptual memperkuat arah, tetapi tidak menyelesaikan open decisions, angka master rules, sumber data, atau ambang Statistical PASS.
2. **Catat tiga kandidat amendemen masa depan** yang paling bernilai:
   - lima lapisan Research Engine sebagai struktur internal yang tunduk pada hipotesis pattern;
   - Market Profile per instrumen;
   - pemisahan Research Signal, Trade Proposal, dan Execution Order untuk tahap multi-account.
3. **Tunda Explore Worker, scorecard formal, strategy health states, portfolio aggregator lintas akun, dan enam area workspace** sampai kebutuhan P0/P1 membuktikannya.
4. **Pertahankan batas PRD:** IDX P0, SAKSI sebelum modal, Bot Manager P1, forex P1, eksekusi setelah promosi, crypto di luar scope.
5. Bila pengguna ingin memasukkan gagasan konsep ke dokumen resmi, lakukan sebagai revisi berversi dengan daftar perubahan eksplisit dan pemeriksaan konsistensi PRD–architecture. Jangan menyisipkan istilah baru tanpa pemetaan lifecycle, fase, dan requirement yang dapat diuji.

## 9. Kesimpulan akhir

Rancangan konseptual dan PRD/architecture berada di jalur yang sama. Konsep memberi gambaran sistem akhir yang lebih utuh, terutama pemisahan sinyal/proposal/order dan kebutuhan portfolio risk lintas akun. PRD dan architecture memberi disiplin yang membuat gambaran itu tidak berubah menjadi overengineering: buktikan data IDX, research baseline, SAKSI, dan edge statistik terlebih dahulu.

Pusat sistem tetap sama: **evidence-backed decision**. Bot hanya menjalankan tugas, Research menemukan peluang, SAKSI mengadili kualitasnya, Risk Guard menentukan batas, dan eksekusi hanya boleh terjadi setelah bukti serta otorisasi terpenuhi.
