# PRD AIGES — Product Requirements Document

Tanggal konsolidasi: 15 Desember 2026
Versi: 0.5
Status: **SOURCE OF TRUTH — BASELINE v0.5 (FROZEN FOR IMPLEMENTATION — CHANGES VIA CHANGE CONTROL)**. Dokumen ini adalah satu-satunya PRD AIGES yang berlaku dan merupakan kenaikan versi hasil merge konsep AIGES ke PRD v0.4. Pasangan arsitekturnya adalah `ARCHITECTURE.md` v0.4. Dokumen konsep, PRD v0.4, architecture v0.3, perbandingan, dan laporan konsolidasi adalah arsip/superseded, bukan source of truth. Penetapan baseline ini mengunci scope dan requirement sebagai acuan implementasi (perubahan berikutnya melalui change control) dan **bukan** klaim bahwa persyaratan P0-A telah terpenuhi; keputusan pada Bab 15 yang masih terbuka tetap berlaku sebagai `OPEN DECISION`.

## Source Inventory dan aturan konsolidasi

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

Catatan perubahan v0.1 → v0.2 (14 Desember 2026): (1) P0 dipangkas menjadi gerbang sempit pembuktian pertama saham IDX (P0-A s.d. P0-D) — sesi forex, Bot Research, Calibration Lab, partial TP/trailing, replay lab, dan sejumlah requirement operasional turun ke P1, NFR-07 naik ke P0, kontradiksi NFR-04/FR-RISK-14 diselaraskan; (2) kontrak simulator SAKSI dilengkapi secara matematis (Bab 7.3.1) dengan asumsi fill konservatif; (3) acceptance criteria dipisah menjadi Technical PASS dan Statistical PASS, dan kriteria promosi engine menjadi kontrak tertulis (Bab 11.3). Tidak ada scope baru; Reference Harvest Matrix tidak diubah.

Catatan perubahan v0.2 → v0.3 (14 Desember 2026): hanya tujuh titik audit lanjutan — (A) ABSTAIN dibedakan `ABSTAIN_WITH_CANDIDATE` vs `ABSTAIN_NO_SETUP` dengan field `null`/`not_applicable`; (B) kontrak portfolio simulation minimum SAKSI di P0-C; (C) sizing dibedakan `planned_risk`/`stressed_risk`/`actual_simulated_risk` terhadap risiko gap; (D) data cacat dipisah dari suspensi dan corporate action yang sah; (E) satu model order hipotetis entry zone (limit aktif sampai expiry) dan definisi latency; (F) metodologi statistik anti false discovery (penguncian pra-uji, resampling berkelompok, perlindungan multiple testing); (G) momentum sesi dipindah dari kelas event ke lapisan market condition. Tidak ada scope atau requirement baru; angka ambang dan master rules tetap menunggu keputusan pengguna di Bab 14; Reference Harvest Matrix tidak diubah.

Catatan perubahan v0.3 → v0.4 (14 Desember 2026): tiga fitur ditambahkan atas keputusan pengguna dengan batas tegas — Kalender Ekonomi relevan IDX sebagai sumber event detection P0 (kalender global P1), Berita P0 hanya metadata konteks di evidence ledger dan bukan input sinyal (analisis sentimen/reaksi P1 sebagai hipotesis yang diuji SAKSI), Top Mover IDX P0 sebagai scanner konteks pasar/kandidat universe dan bukan pemicu entry (top mover aset lain mengikuti tahap asetnya). Sumber data ketiganya belum dipilih dan masuk Open Decisions; aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan dapat dipakai. Reference Harvest Matrix tidak diubah.

Sumber penyusunan: `research/RANGKUMAN-GAGASAN-AIGES.md`, `research/REFERENCE-HARVEST-MATRIX.md` (107 item: Adopt 17, Adapt 57, Reject 14, Defer 19), dan brief keputusan Reject/Defer.

Konvensi status dalam dokumen ini:

- **Keputusan pengguna** — ditetapkan pengguna dan menjadi requirement atau batasan.
- **Asumsi awal** — angka atau gagasan pengguna yang wajib divalidasi sebelum menjadi angka final.
- **Usulan asisten** — belum diputuskan pengguna; tempatnya di Bab 14 Open Decisions, bukan requirement.
- Requirement hanya berasal dari keputusan/gagasan pengguna dan item matriks berstatus **Adopt/Adapt**. Item **Reject** tidak menjadi requirement (kecuali PE-44/PE-45 yang menjadi larangan eksplisit di Bab 8). Item **Defer** masuk Open Decisions beserta gerbang pembukanya.

## 1. Overview

**AIGES** adalah workspace riset pasar personal yang independen — bukan kelanjutan repo ForexEngine lama dan bukan salinan PEARL. AIGES menggabungkan pembacaan technical chart taktis ala trader besar dengan data aktual untuk menghasilkan sinyal saham dan forex yang terdisiplin oleh master rules, timing sesi, kelas event, dan market condition. Eksekusi adalah lapisan terakhir, bukan pusat produk.

**SAKSI** adalah modul simulator dan evidence di dalam AIGES. SAKSI merekam harga berinterval, mengikuti hidup setiap sinyal bermetadata, dan menilai hasil sinyal dari pergerakan harga sesudah sinyal dibuat — tanpa entry nyata dan tanpa mempertaruhkan modal. SAKSI adalah hakim kualitas sinyal dan research engine: versi engine harus membuktikan dirinya di SAKSI sebelum boleh menyentuh modal.

Pembeda AIGES bukan jumlah pattern atau engine, melainkan integrasinya: analisis taktis, audit sinyal oleh simulator sebelum modal tersentuh, rules berjenjang yang tidak dapat dinegosiasi bot, dan satu workspace yang terkontrol.

### 1.1 Pipeline end-to-end AIGES

Pipeline konseptual AIGES adalah:

```text
Market Data & Data Intelligence
  -> Historical Market Repository + Price Recorder
  -> Research Engine
  -> Research Signal / ABSTAIN
  -> Risk Management & Event Gate
  -> SAKSI Shadow Evaluation
  -> Research Evidence & Statistical Evaluation
  -> Trade Proposal per provider/akun (Deferred Capability tahap eksekusi)
  -> Execution Order (Deferred Capability tahap eksekusi)
  -> Outcome Feedback
```

Urutan di atas adalah hubungan logis, bukan kewajiban bahwa semua komponen tersedia pada P0. SAKSI menilai Research Signal dan counterfactual yang memenuhi syarat sebelum modal nyata dipertimbangkan. Trade Proposal dan Execution Order hanya muncul pada tahap provider/akun dan eksekusi; Research Signal tidak terikat langsung ke akun atau order.

| Komponen | Input utama | Output utama | Batas tanggung jawab | Fase |
|---|---|---|---|---|
| Market Data & Data Intelligence | Data provider, kalender, berita metadata, Top Mover, identitas sumber | Data raw/normalized/derived yang tervalidasi atau dikarantina | Tidak menciptakan sinyal dari data yang tidak terverifikasi | P0 untuk IDX dan konteks yang ditetapkan |
| Historical Market Repository | Data historis beridentitas, universe berversi, corporate action/suspensi | Konteks historis dan dataset riset point-in-time sejauh dapat dibuktikan | Tidak mengarang timestamp ketersediaan historis | P0-A |
| Price Recorder | Feed/rekaman berinterval dan jadwal sesi | Rekaman harga, gap eksplisit, timestamp sumber/terima | Tidak mengisi gap dengan data karangan | P0-A |
| Research Engine | Data tervalidasi, regime, struktur, fitur, konteks/event | Research Signal atau ABSTAIN beserta bukti | Tidak mengirim order dan tidak melabeli skor mentah sebagai probabilitas | P0-B baseline IDX; perluasan P1 |
| Risk Management & Event Gate | Research Signal, master rules, market condition, kelas event, model biaya | ALLOW/REDUCE/REJECT/HALT, sizing hipotetis, ABSTAIN beralasan | Bot tidak dapat melonggarkan master rules | P0 untuk master rules/Event Gate IDX; token/kill switch tahap eksekusi |
| SAKSI | Research Signal, rekaman harga sesudah sinyal, kontrak simulator, model biaya | Hasil simulasi, MFE/MAE, status ambigu/unfilled, evidence | Tidak membuktikan edge pasar nyata hanya dari simulasi | P0-C |
| Research Evidence & Statistical Evaluation | Evidence ledger, hasil SAKSI, baseline, jendela uji terkunci | Expectancy, ketidakpastian, degradasi, keputusan bukti | Tidak memilih hasil sesudah melihat data uji | P0-D |
| Worker Management | Job, izin, heartbeat, lifecycle | Orkestrasi Research/Explore/Executor sesuai fase | P0 hanya Data Recorder/proses sederhana; Bot Manager P1 | P0 terbatas, P1 penuh |
| Provider/Account/Execution | Trade Proposal terotorisasi, kontrak provider, token Risk | Execution Order, fill, reconciliation, outcome aktual | Tidak tersedia di P0; provider tidak diasumsikan setara | P1/P2 sesuai gerbang |

### 1.2 Tiga objek keputusan yang wajib dipisah

**Proposed Design dari dokumen konsep, selaras dengan pemisahan otoritas PRD:**

1. **Research Signal** — hasil analisis pasar, tidak terikat akun. Memuat instrumen, arah atau ABSTAIN, entry model/zone, invalidasi, SL/TP bila berkandidat, expiry, versi metode, dan snapshot bukti.
2. **Trade Proposal** — rencana transaksi untuk provider dan akun tertentu. Memuat equity, allocation cap, risk budget, biaya provider, ukuran posisi, margin, dan verdict Risk Gate. Satu Research Signal dapat menghasilkan proposal berbeda atau penolakan berbeda per akun.
3. **Execution Order** — perintah aktual ke provider/sekuritas setelah otorisasi. Memuat idempotency key, token, status ack/fill/reject/unknown, dan reconciliation.

Pemisahan ini adalah Deferred Capability untuk tahap multi-account/execution. Pada P0, objek yang dibuktikan adalah Research Signal/ABSTAIN dan hasil SAKSI; tidak ada Execution Order nyata.

## 2. Problem Statement

1. Sinyal trading umumnya dinilai dari klaim atau dari saldo setelah modal terlanjur dipakai. Tidak ada catatan yang dapat diaudit tentang apa yang sinyal itu hasilkan seandainya diikuti, lengkap dengan biaya realistis.
2. Aturan risiko sering tidak konsisten: ukuran posisi flat, batas rugi tidak tertulis, dan bot dapat melanggar batas yang seharusnya tidak dapat ditawar.
3. Timing dan event diabaikan. Sistem yang memaksa sinyal sepanjang waktu masuk di jam sepi, spread lebar, dan sekitar event high risk — kondisi ketika pattern apa pun tidak layak dieksekusi.
4. Kualitas research engine tidak terukur per versi, pattern, regime, dan sesi, sehingga engine yang memburuk tetap memegang modal dan perubahan strategi tidak dapat dibedakan dari keberuntungan.
5. Referensi yang ada (ForexEngine lama dan PEARL) tidak dapat diwarisi apa adanya: yang satu belum terverifikasi di kode dan belum terbukti profitable, yang lain adalah produk proprietary dengan klaim yang belum diaudit live serta praktik packaging/keamanan yang tidak boleh ditiru.

## 3. Objectives & Success Metrics

Tujuan AIGES adalah membangun kemampuan riset dan audit sinyal yang terbukti, tahap demi tahap, sebelum eksekusi modal nyata dipertimbangkan.

Keberhasilan tahap awal diukur dari **kualitas bukti**, bukan janji profit. Profitabilitas adalah hasil yang harus dibuktikan data; dokumen ini tidak menjanjikannya.

| Metrik | Definisi | Target tahap bukti pertama |
|---|---|---|
| Kelengkapan metadata sinyal | Persentase sinyal (termasuk ABSTAIN) dengan `signal_id`, timestamp, versi engine, jenis keputusan, dan snapshot bukti; field entry zone/SL/TP/trailing terisi untuk sinyal berkandidat dan `null`/`not_applicable` beralasan untuk `ABSTAIN_NO_SETUP` (FR-RESEARCH-07) | 100% |
| Rekonstruksi hasil SAKSI | Persentase sinyal selesai yang hasilnya (TP/SL/timeout/invalidated) dapat direkonstruksi dari rekaman harga dan metadata | 100% |
| Expectancy terukur | Expectancy dalam R setelah spread, komisi, pajak/swap, dan asumsi slippage, per versi engine, pattern, regime, dan sesi | Terlaporkan untuk setiap versi engine; tidak ada target nilai yang dijanjikan |
| Kepatuhan master rules | Jumlah pelanggaran batas alokasi, risiko per trade, RR, dan batas rugi harian dalam simulasi | 0 pelanggaran |
| Kepatuhan Event Gate | Jumlah sinyal eksekutabel yang diterbitkan saat status lockout high risk | 0 |
| Integritas data | Persentase record harga/sinyal dengan identitas sumber, instrumen, sesi, dan timestamp lengkap; record cacat masuk karantina | 100% teridentifikasi atau terkarantina |
| Auditabilitas keputusan | Persentase keputusan yang dapat direkonstruksi dari evidence ledger tanpa informasi di luar ledger | 100% |

## 4. Target User

Satu operator personal: pemilik proyek yang merancang, mengoperasikan, dan mengendalikan AIGES sendiri. AIGES bukan produk publik atau komersial (FE-52); tidak ada kebutuhan lisensi, trial, pricing, atau multi-user dalam scope dokumen ini.

Use case utama operator:

1. Menyiapkan universe dan data IDX yang dapat diaudit.
2. Menjalankan research baseline dan melihat alasan Research Signal atau ABSTAIN.
3. Mengikuti hasil sinyal di SAKSI tanpa entry nyata.
4. Menilai kualitas engine berdasarkan bukti statistik, bukan klaim winrate.
5. Mengatur master rules dan melihat mengapa Risk Guard menolak atau mengurangi kandidat.
6. Pada tahap berikutnya, mengelola worker, provider, akun, Trade Proposal, dan eksekusi hanya setelah gerbang promosi lolos.

## 5. Scope & Non-Goals

### Scope

- Research engine untuk **saham dan forex** (keputusan pengguna).
- Bukti pertama simulator difokuskan ke **saham IDX**.
- Indeks (mis. IHSG, indeks global) berperan sebagai konteks/regime, bukan fokus sinyal awal.
- SAKSI sebagai simulator/evidence untuk seluruh sinyal, termasuk ABSTAIN dan sinyal hipotetis saat entry dilarang.
- Master rules, Market Clock, dan Event Gate per kelas event dengan market condition sebagai lapisan terpisah.
- Kalender Ekonomi relevan IDX (P0) sebagai sumber event detection Event Gate; kalender global semua negara adalah P1 bersama forex.
- Berita sebagai metadata konteks (P0) di evidence ledger, bukan input sinyal; analisis sentimen/reaksi berita adalah hipotesis P1 yang wajib diuji SAKSI.
- Top Mover IDX (P0) sebagai scanner konteks pasar dan kandidat universe, bukan pemicu entry; top mover forex/logam/crypto mengikuti tahap asetnya.
- Bot Manager dengan job desk Leader, Research, dan Trading/Worker adalah tahap operasional P1, bukan bagian gerbang pembuktian pertama; P0 cukup proses riset sederhana tanpa struktur bot.
- Eksekusi hanya sebagai tahap akhir setelah gerbang bukti lolos (Bab 13).

### Peta kapabilitas konsep terhadap fase

| Kapabilitas konsep | Status konsolidasi | Fase/batas |
|---|---|---|
| Lima lapisan Research Engine | Proposed Design | Struktur research; P0 hanya baseline pattern terspesifikasi IDX |
| Historical Market Repository dan Price Recorder | Confirmed Decision | P0-A |
| Market Profile per instrumen | Proposed Design | Metadata instrumen; tidak menjadi skor kelayakan tak terkalibrasi |
| Research Signal lifecycle | Confirmed Decision dengan pemetaan istilah | P0 metadata/keputusan; lifecycle hidup lengkap P1 |
| Shadow Evaluation | Confirmed Decision sebagai SAKSI | P0-C |
| Signal Intelligence Scorecard | Proposed Design | Tampilan evidence SAKSI; wajib sampel, periode, biaya, ketidakpastian |
| Strategy Health Monitor | Proposed Design | Terikat drift/karantina/promosi; operasional penuh P1 |
| Cross-Market Intelligence | Deferred Capability sebagian | IHSG konteks P0; konteks aset lain mengikuti tahap aset/hipotesis |
| Portfolio Risk Aggregator | Deferred Capability sebagian | Portfolio simulation minimum P0-C; lintas akun/provider P1/P2 |
| Research/Explore/Executor Worker | Proposed Design | P0 Data Recorder/proses sederhana; Bot Manager P1; Executor tahap eksekusi |
| Trade Proposal dan Execution Order | Deferred Capability | Tahap provider/akun/eksekusi, bukan P0 |
| Enam area workspace | Proposed Design | Kandidat information architecture; frontend belum final |
| Crypto | Deferred Capability di luar scope saat ini | Hanya dinilai ulang bila scope berubah atas keputusan pengguna |

### Non-Goals

- Bukan kelanjutan repo ForexEngine lama; status dan label proyek lama bukan milestone AIGES.
- Bukan salinan PEARL: kode, profile, parameter, dan aset proprietary PEARL tidak disalin; konsep yang diambil dibangun ulang secara orisinal.
- Crypto bukan fokus saat ini (PE-48 Reject untuk scope sekarang; dinilai ulang hanya bila scope berubah).
- Aturan/endpoint prop firm di luar scope (FE-50, PE-42 Reject).
- Dynamic Kelly sebagai otoritas sizing ditolak (PE-17 Reject); reinforcement learning ditolak (PE-16 Reject).
- Tidak mengarang data ketika provider gagal; kegagalan data menghasilkan status eksplisit dan NO_TRADE/ABSTAIN, bukan nilai pengganti diam-diam.
- Tidak menganggap semua instrumen berkarakteristik sama; saham IDX dan forex memiliki adapter, sesi, arah posisi, dan model biaya yang berbeda.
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
8. **Personal first** (FE-52 Adopt); scope dijaga sempit dan dapat diaudit satu operator.

## 7. Functional Requirements

Setiap requirement memiliki ID, prioritas (P0 = gerbang sempit pembuktian pertama saham IDX, P1 = tahap forex/operasional, P2 = kemudian), pernyataan yang dapat diuji, cara verifikasi, dan sumbernya. Sumber berupa ID matriks (FE-/PE-) hanya untuk item Adopt/Adapt; sumber "Pengguna" berarti keputusan atau gagasan pengguna dalam rangkuman gagasan. Prioritas PRD v0.4 dapat berbeda dari prioritas matriks: matriks menilai nilai warisan, PRD menilai urutan pembuktian.

P0 hanya membuktikan satu hal: **apakah research engine menghasilkan sinyal saham IDX yang memiliki nilai prediktif setelah biaya transaksi**. P0 dipecah menjadi empat sub-gerbang berurutan; sub-gerbang berikutnya tidak dibuka sebelum bukti sub-gerbang sebelumnya tercatat:

| Sub-gerbang | Yang dibuktikan | Requirement P0 |
|---|---|---|
| P0-A Data IDX & integritas | Data historis dan rekaman berinterval saham IDX valid, beridentitas, jujur soal gap, dengan IHSG, Top Mover turunan, dan Kalender Perdagangan IDX (Kalender Ekonomi makro deferred; Berita Metadata opsional P0) | FR-DATA-01, FR-DATA-02, FR-DATA-04, FR-DATA-05, FR-DATA-06, (FR-DATA-09 opsional P0), NFR-01, NFR-02, NFR-04, NFR-07 |
| P0-B Research baseline & sinyal | Sinyal/ABSTAIN bermetadata lengkap dari hipotesis pattern yang terspesifikasi, di bawah master rules dan Event Gate IDX | FR-RESEARCH-01, FR-RESEARCH-04, FR-RESEARCH-05, FR-RESEARCH-06, FR-RESEARCH-07, FR-RESEARCH-09, FR-RESEARCH-10, FR-RESEARCH-16, FR-RISK-01 s.d. FR-RISK-06, FR-RISK-09, FR-EVENT-01, FR-EVENT-02, FR-EVENT-03, FR-EVENT-05 |
| P0-C SAKSI & rekonstruksi hasil | Setiap sinyal dinilai kontrak simulator Bab 7.3.1 dan hasilnya dapat direkonstruksi dari ledger | FR-SAKSI-01 s.d. FR-SAKSI-07, NFR-05 |
| P0-D Evaluasi statistik & bukti kualitas | Kualitas sinyal dinilai out-of-sample terhadap baseline dengan ketidakpastian yang dinyatakan | FR-SAKSI-08 dan Statistical PASS Bab 11.2 |

Forex, Bot Manager lengkap, Calibration Lab, eksekusi, dan infrastruktur operasional bukan bagian gerbang pertama. Proses riset P0 adalah proses sederhana (skrip/pipeline terjadwal) tanpa struktur bot; job desk bot adalah P1.

### 7.1 FR-DATA — Data dan integritas

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-DATA-01 | P0 | Sistem menyimpan data historis OHLCV per instrumen fokus beserta identitas sumber, bursa/provider, dan rentang waktu; data tanpa identitas sumber ditolak masuk riset. | Impor data tanpa identitas sumber menghasilkan penolakan tercatat; sampel data tersimpan dapat ditelusuri ke sumbernya. | PE-22 |
| FR-DATA-02 | P0 | Sistem merekam harga berinterval untuk instrumen fokus selama sesi relevan, dengan timestamp sumber dan timestamp terima. | Rekaman satu sesi IDX lengkap tanpa celah yang tidak terjelaskan; celah tercatat sebagai gap eksplisit. | PE-23, Pengguna |
| FR-DATA-03 | P1 | Bar multi-interval (konteks dan trigger) dibangun dari rekaman yang sama dengan batas sesi per aset yang eksplisit. | Bar interval besar hasil agregasi sama dengan agregasi manual dari bar kecil pada sampel uji. | PE-21 |
| FR-DATA-04 | P0 | Identitas record dibedakan dua jenis. Record market data wajib membawa: sumber/provider, instrumen, bursa, mata uang kuotasi, sesi, timestamp sumber, dan timestamp terima — tanpa identitas akun. Record account/order (tahap eksekusi) wajib membawa tambahan: provider/sekuritas, `account_id`, mata uang akun, dan environment. Record yang kehilangan identitas wajib jenisnya dikarantina. | Record market data uji tanpa timestamp sumber dan record account uji tanpa `account_id` masuk karantina dengan alasan; record market data tanpa akun tidak dikarantina; tidak ada record cacat di dataset riset. | FE-12, FE-37 |
| FR-DATA-05 | P0 | Validasi data fail-closed: bid harus lebih kecil dari ask bila bid/ask tersedia, tick basi, timestamp tidak valid, dan nilai harga tidak masuk akal memicu penolakan atau NO_TRADE. | Injeksi tick basi dan bid≥ask pada data uji menghasilkan penolakan/NO_TRADE tercatat. | FE-13 |
| FR-DATA-06 | P0 | Klasifikasi data dibedakan tegas: (1) data invalid (harga/timestamp/identitas rusak) dikarantina dengan alasan, bukan dihapus atau diperbaiki diam-diam; (2) suspensi terverifikasi adalah market state yang sah dan dicatat sebagai state, bukan data buruk; (3) corporate action terverifikasi adalah event yang sah dan dicatat sebagai event; (4) harga terdampak penyesuaian dilabeli adjusted/unadjusted; (5) informasi corporate action yang tidak lengkap atau tidak terverifikasi masuk karantina berstatus tidak terverifikasi sampai dilengkapi. | Record uji cacat muncul di karantina; suspensi dan corporate action uji yang terverifikasi tercatat sebagai market state/event dan tetap tersedia untuk rekonstruksi SAKSI; corporate action uji tanpa informasi lengkap berstatus tidak terverifikasi. | FE-08 |
| FR-DATA-07 | P1 | State, journal, dan audit lokal disimpan append-only untuk evidence; koreksi dilakukan sebagai record baru yang merujuk record lama. *(Batas P0/P1: append-only evidence ledger untuk sinyal dan hasil SAKSI sudah wajib pada P0 melalui FR-SAKSI-06 dan NFR-05; FR-DATA-07 memperluas disiplin append-only ke seluruh state operasional dan journal tahap P1.)* | Percobaan mengubah record evidence lama terdeteksi/ditolak; riwayat koreksi dapat ditelusuri. | FE-49, PE-03 |
| FR-DATA-08 | P1 | Laboratorium riset offline dapat memutar ulang (replay) data dan keputusan dengan semantics yang sama seperti runtime; perbedaan hasil replay dilaporkan, bukan disembunyikan. *(Batas P0/P1: rekonstruksi deterministik hasil sinyal SAKSI dari ledger sudah wajib pada P0-C melalui Bab 7.3.1 poin 13 dan Bab 11.1 #7; FR-DATA-08 adalah laboratorium replay penuh lintas komponen runtime P1.)* | Replay satu hari sesi menghasilkan keputusan yang sama, atau selisihnya terlaporkan per sinyal. | FE-47 |

| FR-DATA-09 | P0 *(Opsional — bukan blocker P0-A/P0-B)* | Berita dicatat hanya sebagai metadata konteks: headline, sumber, timestamp sumber, timestamp terima, dan instrumen/emiten terkait, tersimpan di evidence ledger sebagai konteks event/shock. Berita bukan input sinyal pada P0 dan **bukan blocker P0-A/P0-B**: headline, label sentimen pihak ketiga, dan opini analis tidak boleh memicu, mengarahkan, atau mengubah kandidat sinyal, entry, SL, atau TP. Sumber data berita belum dipilih (Bab 14). | Sinyal uji yang hanya didukung headline berita tanpa pattern terspesifikasi tidak diterbitkan; bila sumber berita tersedia, metadata di ledger memuat kelima field tanpa memengaruhi keputusan sinyal. | Pengguna |

### 7.2 FR-RESEARCH — Research engine dan sinyal

**Proposed Design — lima lapisan Research Engine.** Dokumen konsep mengusulkan urutan analisis berikut. Urutan ini dipertahankan sebagai struktur konseptual, tetapi tidak mengubah requirement P0 dan tidak mengizinkan voting indikator:

1. **Market Regime** — trending/ranging, volatilitas, risk-on/risk-off, momentum, kondisi abnormal.
2. **Market Structure** — swing, support/resistance, breakout/retest, supply/demand, liquidity area.
3. **Technical & Momentum** — fitur teknikal seperti moving average, RSI, MACD, ATR, volume, VWAP, dan divergence hanya sebagai bukti untuk hipotesis terspesifikasi.
4. **Context & Event** — kalender, corporate action, suspensi, IHSG/sektor, korelasi, spread, likuiditas, dan karakter provider dalam batas fase.
5. **Setup & Decision** — kandidat setup, entry zone, invalidasi, target/stop, estimasi biaya, dan keputusan LONG/SHORT/WAIT/ABSTAIN sesuai aset dan fase.

Research Engine tidak disederhanakan menjadi kumpulan indikator. Indikator yang mengukur fenomena sama tidak dihitung sebagai bukti independen. Pattern tetap harus memenuhi FR-RESEARCH-05.

**Pemisahan Keputusan Research, Risk, dan Event (Change Control v0.5.1).** Research Engine, Risk Guard, dan Event Gate memiliki tanggung jawab terpisah dan masing-masing menghasilkan objek keputusannya sendiri agar kandidat penelitian yang ditolak risiko/event tidak kehilangan identitas penelitiannya:

- **Research Decision:** `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`. (Kandidat mencakup keputusan masuk langsung vs menunggu level limit terbatas pada kontrak P0, expiry, invalidation, net TP estimasi setelah biaya, serta bukti pendukung & penentang.)
- **Risk Decision (2 tingkat — Tier-1 Screening & Tier-2 Portfolio):** `ALLOW`, `REDUCE`, `REJECT`, `HALT`. (Tier-1 menyaring kandidat sebelum simulasi; Tier-2 mengevaluasi konsekuensi terhadap seluruh portofolio & posisi terbuka—keduanya tidak saling menggantikan.)
- **Event Decision:** `CLEAR`, `WARNING`, `LOCKOUT`.
- **Candidate Lifecycle (terpisah dari 3 keputusan di atas — P1.2):** perkembangan perjalanan kandidat (`WATCHLIST → CANDIDATE → CONFIRMED → ARMED → ACTIVE → WEAKENED → INVALIDATED / EXPIRED / CLOSED`), tidak pernah digabung ke dalam satu enum bersama `ResearchDecision`, `RiskDecision`, atau `EventDecision`.

Istilah historis `ABSTAIN_WITH_CANDIDATE` dipetakan secara eksplisit sebagai `ResearchDecision::SIGNAL_CANDIDATE` + (`RiskDecision::REJECT`/`HALT` atau `EventDecision::LOCKOUT`), sehingga seluruh metadata kandidat utuh untuk evaluasi counterfactual SAKSI. `CLOSED` dibedakan antara simulasi selesai dan posisi nyata tertutup.

**Market Profile sebagai konteks bersama (berversi & effective-dated).** Market Profile (tick size, lot size, trading session, liquidity, volatility, spread, price limit, corporate action metadata) adalah sumber data bersama bagi Research Engine, Risk Guard, SAKSI, dan portfolio accounting—wajib berversi dengan tanggal efektivitas (`effective_from`/`effective_to`) agar simulasi historis tidak memakai spesifikasi terkini secara retrospektif.

Setiap Research Signal wajib memiliki `valid_until`/expiry, `invalidation_condition`, versi metode/strategi, versi Market Profile, dan snapshot bukti. Confidence yang belum terkalibrasi bukan probabilitas menang.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-RESEARCH-01 | P0 | Universe instrumen fokus terdefinisi eksplisit dan berversi; perubahan universe tercatat dengan tanggal berlaku agar backtest tidak memakai universe masa depan. | Backtest historis memakai versi universe yang berlaku pada tanggal uji. | PE-13, Pengguna |
| FR-RESEARCH-02 | P1 | Scanner hanya memindai instrumen dalam universe aktif; instrumen di luar universe tidak menghasilkan sinyal. | Sinyal uji dari instrumen luar universe tidak diterbitkan. | PE-13 |
| FR-RESEARCH-03 | P1 | Parameter per instrumen/timeframe disimpan sebagai profile berversi dengan metadata validasi; profile tanpa metadata validasi berstatus research dan tidak dapat dipromosikan. | Profile tanpa metrik validasi ditolak saat promosi status. | PE-05, FE-34 |
| FR-RESEARCH-04 | P0 | Research engine membaca konteks interval besar dan trigger interval lebih kecil; keputusan utama diambil pada candle close, bukan intra-candle yang belum selesai. | Sinyal uji hanya terbit setelah candle trigger close; timestamp sinyal membuktikannya. | FE-16 |
| FR-RESEARCH-05 | P0 | Keluarga pattern awal (trend pullback, breakout-retest, range rejection, liquidity sweep reversal, compression expansion, failed breakout) adalah daftar hipotesis, bukan enam engine yang dibangun sekaligus. Setiap pattern yang diaktifkan wajib terspesifikasi tertulis: kondisi pembentukan, kondisi konfirmasi, kondisi invalidasi, parameter yang dapat diuji, kondisi tidak berlaku, horizon evaluasi, dan data yang dibutuhkan. Pattern tanpa spesifikasi lengkap tidak menghasilkan sinyal; keluarga baru hanya masuk setelah terdaftar sebagai hipotesis berversi. | Sinyal dari pattern tanpa spesifikasi hipotesis lengkap ditolak; daftar pattern aktif beserta spesifikasinya dapat diaudit; jumlah pattern aktif P0 dibatasi kebutuhan sampel Bab 11.2, bukan daftar nama. | FE-17 |
| FR-RESEARCH-06 | P0 | Setiap kandidat sinyal membawa bukti pendukung dan bukti penentang; skor mentah tidak dilabeli probabilitas sebelum terkalibrasi. | Sampel sinyal menampilkan kedua sisi bukti; tidak ada label probabilitas tanpa kalibrasi tercatat. | FE-18 |
| FR-RESEARCH-07 | P0 | Setiap hasil riset memiliki metadata lengkap yang memisahkan `ResearchDecision` (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`), `RiskDecision` (`ALLOW`, `REDUCE`, `REJECT`, `HALT`), dan `EventDecision` (`CLEAR`, `WARNING`, `LOCKOUT`), disertai `signal_id`, timestamp, versi engine, versi Market Profile, instrumen, arah, mode entry (`immediate`/`wait_limit`), entry zone, SL, TP (gross & net setelah biaya), trailing, horizon/expiry, invalidation condition, sesi, kelas event, market condition, serta bukti pendukung dan penentang. Untuk `SIGNAL_CANDIDATE` entry/SL/TP/expiry/invalidation wajib terisi; untuk `ABSTAIN_NO_SETUP` / `ABSTAIN_INSUFFICIENT_DATA` field kandidat bernilai `null`/`not_applicable` beralasan tanpa nilai sintetis. | Validator metadata menolak `SIGNAL_CANDIDATE` yang kehilangan entry/SL/TP/expiry, menolak `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA` dengan nilai sintetis, dan memastikan kandidat yang ditolak Risk/Event tetap menyimpan identitas `SIGNAL_CANDIDATE` untuk counterfactual SAKSI. | FE-20, Pengguna |
| FR-RESEARCH-08 | P1 | Sinyal adalah state hidup dengan lifecycle tercatat (watching, armed, triggered, active, weakened, invalidated, expired, abstain, blocked, quarantined, closed); setiap transisi state tercatat dengan pemicunya. | Riwayat satu sinyal menunjukkan seluruh transisi beserta pemicu dan timestamp. | FE-20 |
| FR-RESEARCH-09 | P0 | ABSTAIN dari Research Engine diterbitkan sebagai keputusan eksplisit dengan alasan dan snapshot bukti: `ABSTAIN_NO_SETUP` (tidak ada setup memenuhi metodologi) dan `ABSTAIN_INSUFFICIENT_DATA` (data tidak cukup/cacat/tidak memenuhi prasyarat). Penolakan oleh Risk Guard (`REJECT`/`HALT`) atau Event Gate (`LOCKOUT`) terhadap `SIGNAL_CANDIDATE` dicatat pada objek keputusan Risk/Event tanpa menghapus status `SIGNAL_CANDIDATE` (menggantikan label gabungan `ABSTAIN_WITH_CANDIDATE`). | Kondisi tanpa setup menghasilkan `ABSTAIN_NO_SETUP`, data kurang menghasilkan `ABSTAIN_INSUFFICIENT_DATA` (tanpa parameter sintetis), dan kandidat yang ditolak Risk/Event tetap tercatat sebagai `SIGNAL_CANDIDATE` + `RiskDecision`/`EventDecision` untuk counterfactual. | FE-02 |
| FR-RESEARCH-10 | P0 | Signal validator menyaring sinyal basi dan duplikat: umur maksimum, dedup, dan cooldown per instrumen/pattern ditegakkan. | Sinyal duplikat dan sinyal melewati umur maksimum pada data uji tersaring tercatat. | PE-36 |
| FR-RESEARCH-11 | P1 | Penggabungan opini engine memakai bobot out-of-sample per regime; bukti yang konflik menghasilkan ABSTAIN, bukan rata-rata paksa. | Skenario opini konflik pada data uji menghasilkan ABSTAIN beralasan. | FE-19, PE-12 |
| FR-RESEARCH-12 | P1 | Konteks intermarket lintas aset (regime IHSG untuk saham IDX; indeks/DXY sebagai konteks forex) tercatat pada snapshot sinyal dan dapat dipakai sebagai syarat ABSTAIN. *(Batas P0/P1: konteks regime IHSG untuk saham IDX aktif sejak P0 sesuai Bab 5, Bab 11.2 #8, dan ADR-010; perluasan konteks forex/DXY serta aturan gating lintas aset berada di P1.)* | Snapshot sinyal memuat state regime; sinyal melawan regime terblokir bila rules mensyaratkannya. | PE-19 |
| FR-RESEARCH-13 | P1 | Keluarga engine tambahan hanya aktif setelah lolos validasi SAKSI per aset/regime/sesi; nama pattern bukan bukti kualitas. | Engine tanpa laporan validasi SAKSI tidak dapat berstatus aktif. | PE-07 |
| FR-RESEARCH-14 | P1 | Lapisan riset didefinisikan dari kebutuhan AIGES dengan fungsi tiap lapisan tertulis; label warisan tanpa definisi tidak dipakai. | Dokumen desain menyebut fungsi, input, dan output tiap lapisan; tidak ada label tak terdefinisi. | FE-15 |

| FR-RESEARCH-15 | P1 | Analisis sentimen dan reaksi berita hanya masuk sebagai hipotesis berversi yang diuji SAKSI out-of-sample terhadap baseline tanpa berita; sentimen tidak menjadi input sinyal sebelum terbukti menambah edge setelah biaya dan lolos perlindungan multiple testing Bab 11.2. | Laporan uji hipotesis berita membandingkan hasil dengan dan tanpa fitur berita pada data out-of-sample yang sama; fitur tanpa tambahan edge tidak diaktifkan. | Pengguna |
| FR-RESEARCH-16 | P0 | Top Mover IDX adalah scanner konteks pasar: peringkat instrumen IDX berdasarkan perubahan harga, volume, dan likuiditas dalam jendela yang dinyatakan eksplisit, dipakai sebagai konteks market condition dan bahan kandidat universe (FR-RESEARCH-01). Top Mover bukan pemicu entry: kemunculan instrumen di peringkat atas tidak menghasilkan sinyal, tidak mengubah entry zone, dan tidak membenarkan mengejar harga yang sudah bergerak; sinyal tetap hanya lahir dari pattern terspesifikasi (FR-RESEARCH-05) dan wajib lolos Risk Guard serta Event Gate. Snapshot peringkat beserta timestamp dan parameter jendelanya tercatat agar konteks dapat direkonstruksi. Sumber data Top Mover belum dipilih (Bab 14). | Instrumen uji peringkat teratas tanpa pattern terspesifikasi tidak menghasilkan sinyal; snapshot Top Mover sampel dapat direkonstruksi dari rekaman harga/volume dan parameter jendelanya. | Pengguna |
| FR-RESEARCH-17 | P1 | Top Mover forex dan logam mengikuti tahap asetnya pada P1 dengan batas yang sama (konteks, bukan pemicu entry). Top Mover crypto hanya dinilai ulang bila scope crypto dibuka atas keputusan pengguna; selama crypto di luar scope (Bab 5), tidak ada requirement Top Mover crypto yang aktif. | Pada tahap forex, instrumen Top Mover tanpa pattern terspesifikasi tidak menghasilkan sinyal; tidak ada jalur Top Mover crypto aktif selama scope belum berubah. | Pengguna |

### 7.3 FR-SAKSI — Simulator dan evidence

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-SAKSI-01 | P0 | SAKSI mengikuti setiap sinyal sejak timestamp terbitnya memakai rekaman harga sesudah sinyal, tanpa entry nyata, sampai TP, SL, expiry, atau invalidasi tercapai. | Hasil satu sinyal uji direkonstruksi penuh dari rekaman harga dan metadata. | PE-32, Pengguna |
| FR-SAKSI-02 | P0 | Hasil sinyal dihitung setelah biaya realistis: spread, komisi, pajak penjualan IDX atau swap forex, dan asumsi slippage yang dinyatakan eksplisit. | Laporan hasil menyebut komponen biaya dan asumsinya; mengubah asumsi mengubah hasil secara terprediksi pada kasus uji. | FE-32, Pengguna |
| FR-SAKSI-03 | P0 | SAKSI melaporkan expectancy dalam R, winrate, MFE, MAE, dan waktu mencapai hasil per versi engine, pattern, regime, sesi, kelas event, dan market condition. | Laporan kualitas terpotong menurut keenam dimensi tersebut dari data uji. | FE-33 |
| FR-SAKSI-04 | P0 | Urutan sentuhan TP vs SL ditentukan dari rekaman interval terkecil yang tersedia; bila urutan tidak dapat ditentukan, hasil ditandai ambigu, bukan ditebak menguntungkan. | Kasus uji TP dan SL dalam satu bar besar menghasilkan status ambigu atau resolusi dari bar kecil. | FE-33 |
| FR-SAKSI-05 | P0 | Setiap `SIGNAL_CANDIDATE` yang ditolak Risk Guard (`REJECT`/`HALT`) atau Event Gate (`LOCKOUT`) dinilai counterfactual memakai entry/SL/TP kandidatnya dengan kontrak simulator yang sama, dan dilaporkan terpisah dari sinyal yang lolos (`ALLOW`/`REDUCE` + `CLEAR`/`WARNING`). `ABSTAIN_NO_SETUP` dan `ABSTAIN_INSUFFICIENT_DATA` tidak dipaksakan menjadi simulasi trade; keduanya dicatat sebagai frekuensi/konteks abstention. | Laporan memisahkan hasil sinyal lolos, counterfactual kandidat ditolak Risk/Event, serta frekuensi `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA` tanpa hasil trade sintetis. | FE-33, FE-31 |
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

1. **Titik keputusan, latency, dan model order hipotetis.** Sinyal diterbitkan pada candle close (FR-RESEARCH-04). Satu-satunya model order hipotetis P0 adalah **limit order yang aktif sejak `timestamp_sinyal + latency` sampai expiry sinyal**; tidak ada model market-entry yang bersaing. Latency adalah parameter asumsi berversi: hanya quote/trade pertama **setelah** `timestamp_sinyal + latency` dan sesudahnya yang dapat mengisi order — latency tidak ditambahkan ke timestamp quote pertama. Harga candle pemicu tidak pernah mengisi order. Slippage dan pembulatan ke fraksi harga yang merugikan diterapkan pada harga isi.
2. **Entry zone dan bukti fill.** Entry zone adalah rentang [batas bawah, batas atas] untuk posisi long IDX; batas atas adalah harga limit terburuk. Karena modelnya limit aktif sampai expiry, harga pertama sesudah latency yang berada di luar zona (mis. zona 1.000–1.020, harga pertama 1.030) **tidak** membuat sinyal unfilled sejak awal: order tetap aktif, dan bila harga kemudian kembali masuk zona (mis. 1.010) sebelum expiry, entry terjadi pada saat itu. Sebaliknya, sentuhan zona tidak otomatis membuktikan fill: fill hanya diakui bila data membuktikan eksekusi yang masuk akal (harga trade di dalam zona dengan volume/antrean yang memadai pada resolusi rekaman yang tersedia). Sentuhan wick sesaat di dalam satu bar OHLC tanpa bukti eksekusi/likuiditas yang cukup berstatus **unfilled**, bukan diisi pada harga ideal. Bila fill terbukti tetapi harga isi persisnya tidak, harga isi adalah harga terburuk yang konsisten dengan data (batas atas rentang) kecuali rekaman interval lebih kecil membuktikan harga yang lebih baik. Harga tidak pernah masuk zona dengan bukti fill sampai expiry berarti expired/unfilled dan dilaporkan terpisah dari hasil trade.
3. **Urutan TP/SL dan keterbatasan OHLCV.** Urutan sentuhan ditentukan dari rekaman interval terkecil yang tersedia. Bila hanya OHLCV dan satu candle menyentuh TP maupun SL, urutan pergerakan di dalam candle tidak diketahui: aturan `TP/SL dalam satu candle → SL terlebih dahulu` adalah **kebijakan konservatif yang deterministik**, bukan bukti bahwa urutan tersebut benar-benar terjadi di pasar. Hasil utama dicatat **ambigu-konservatif** dan ditandai ambigu; analisis sensitivitas boleh melaporkan skenario TP-dulu secara terpisah, tetapi expectancy utama tidak memakai skenario menguntungkan. Asumsi jalur harga intra-candle (mis. open→high→low→close) tidak dipakai untuk menguntungkan hasil.
4. **Gap melewati SL/TP.** Bila harga membuka/melompat melewati SL, harga keluar adalah harga pertama yang dapat dieksekusi sesudah gap (open bar berikutnya atau quote pertama), bukan harga SL; kerugian dapat melebihi 1R dan dicatat apa adanya. Gap melewati TP diperlakukan simetris konservatif: keuntungan dibatasi pada TP kecuali data interval kecil membuktikan fill lebih baik yang realistis.
5. **Batas eksekutabilitas IDX.** Sinyal yang entry/SL/TP-nya berada di luar batas gerak harian (ARA/ARB) yang berlaku, tidak sesuai fraksi harga, atau berada pada harga tanpa antrean/volume yang masuk akal ditandai tidak dapat dieksekusi pada titik itu; simulator tidak mengasumsikan fill pada harga yang tidak mungkin diperdagangkan. Nilai ARA/ARB dan fraksi harga diambil dari ketentuan resmi yang diverifikasi (Bab 9), bukan dari ingatan.
6. **Suspensi dan penghentian perdagangan.** Suspensi terverifikasi adalah market state yang sah (FR-DATA-06), bukan data cacat. Bila saham tersuspensi saat posisi hipotetis terbuka, posisi dibekukan tanpa fill, TP/SL, atau timeout — namun posisi tidak otomatis hilang dan tidak memiliki harga pasar valid: simulator **wajib mempertahankan exposure**, mencatat harga terakhir sebelum suspensi sebagai **`stale_mark`** (penanda tidak likuid), serta **membedakan ketidakmampuan menjual dari perubahan nilai ekonomi posisi**. Saat perdagangan dibuka kembali, aturan gap (poin 4) berlaku pada harga pertama yang dapat dieksekusi. Sinyal yang terbit untuk saham tersuspensi diblokir (`EventDecision::LOCKOUT` / unfilled).
7. **Corporate action dan kontinuitas return.** Corporate action terverifikasi adalah event yang sah (FR-DATA-06), bukan data cacat; informasi corporate action yang tidak lengkap berstatus tidak terverifikasi dan hasil sinyal yang terdampak ditandai, bukan dihitung seolah lengkap. Harga historis yang disesuaikan (adjusted) dan tidak disesuaikan (unadjusted) disimpan dan dilabeli terpisah. Return sinyal dihitung pada basis yang konsisten: penyesuaian split/dividen/right issue diterapkan pada entry, SL, TP, dan harga penilaian dengan faktor yang sama, atau hasil dihitung dari harga unadjusted ditambah nilai hak/dividen yang benar-benar diterima pemegang hipotetis. Lonjakan harga semu akibat corporate action tidak pernah dihitung sebagai profit/kerugian pattern.
8. **Biaya transaksi.** Setiap hasil dikurangi: komisi beli dan jual sekuritas, pajak penjualan saham, biaya bursa/kliring bila berlaku, dan slippage asumsi yang dinyatakan eksplisit per likuiditas instrumen. Model biaya berversi (FR-RISK-09) disebut pada setiap laporan; biaya nol hanya bila ketentuan sekuritas membuktikannya. Expectancy utama adalah expectancy setelah seluruh biaya ini.
9. **Timeout dan expiry.** Sinyal yang tidak terisi sampai expiry berstatus expired/unfilled. Posisi hipotetis yang tidak mencapai TP/SL sampai horizon evaluasi ditutup pada harga pertama yang dapat dieksekusi sesudah horizon (time stop), dikurangi biaya keluar; hasil timeout dilaporkan sebagai kategori tersendiri, bukan digabung diam-diam ke win/loss.
10. **Counterfactual ABSTAIN dan lockout.** `ABSTAIN_WITH_CANDIDATE` dan sinyal hipotetis saat lockout dinilai dengan kontrak yang sama persis (entry, biaya, gap, ambiguitas) memakai parameter kandidatnya dan dilaporkan terpisah; counterfactual membuktikan apakah penolakan/lockout menyelamatkan modal atau membuang peluang, dan hasilnya tidak pernah digabung ke expectancy sinyal eksekutabel. `ABSTAIN_NO_SETUP` tidak memiliki kandidat sehingga tidak disimulasikan sebagai trade dan tidak diberi parameter sintetis; ia hanya dicatat sebagai abstention tanpa kandidat.
11. **Partial TP dan trailing sebagai varian.** Exit dasar P0 adalah TP/SL/timeout tunggal. Partial TP dan trailing (FR-RISK-07, P1) hanya dinilai sebagai varian hipotesis terpisah dengan parameter berversi; hasil varian tidak menggantikan hasil dasar dan tidak boleh dipilih sesudah melihat hasil (cherry-picking exit dilarang).
12. **Kontrak portfolio simulation minimum (P0-C).** Selain perjalanan tiap sinyal, SAKSI mensimulasikan portofolio hipotetis agar master rules dan circuit breaker dapat dibuktikan: (a) beberapa sinyal boleh aktif bersamaan (overlap) selama master rules mengizinkan; sinyal baru dinilai terhadap keadaan portofolio saat itu, bukan dalam ruang hampa; (b) modal tersedia dan exposure agregat dihitung dari seluruh posisi hipotetis terbuka, dan entry baru yang melewati batas alokasi/exposure menjadi `ABSTAIN_WITH_CANDIDATE`; (c) floating PnL posisi terbuka dan realized PnL posisi tertutup dihitung terpisah dan digabungkan untuk daily loss limit; (d) urutan keputusan deterministik berdasarkan timestamp — sinyal bertimestamp sama diproses dalam urutan yang ditetapkan tertulis (mis. urutan `signal_id`) dan urutan itu tercatat di ledger agar rekonstruksi menghasilkan keputusan yang sama; (e) soft stop menghentikan entry baru dan hard stop mengunci hari itu berdasarkan akumulasi kerugian portofolio hari berjalan (FR-RISK-04), termasuk floating loss, bukan hanya kerugian terealisasi per sinyal. Kontrak ini adalah simulasi posisi simultan minimum, bukan portfolio optimizer atau allocation engine.
13. **Rekonstruksi yang dapat diaudit & Pre-Signal Observation Snapshot (P0-C).** Untuk setiap sinyal, ledger menyimpan: (a) **Pre-Signal Observation Snapshot** yang benar-benar tersedia saat keputusan dibuat (bid/ask & spread, timestamp sumber dan terima, harga terakhir serta candle yang tersedia, kondisi instrumen/sesi, *data freshness*, versi Research Engine & input analisis — berasal dari recorder yang sudah berjalan sebelum sinyal dibuat; bila tidak tersedia, wajib ditandai sebagai keterbatasan evidence, **bukan** dikarang secara retrospektif); (b) metadata sinyal, versi engine dan versi kontrak simulator, model biaya dan versinya, rekaman harga sesudah sinyal (atau rujukan tak berubah), harga isi dan alasan fill/unfilled, urutan kejadian TP/SL/timeout beserta status ambigu, komponen biaya, dan hasil akhir dalam R dan mata uang. Pihak ketiga yang hanya memegang ledger dan rekaman harga harus memperoleh hasil yang sama persis; selisih rekonstruksi adalah cacat Technical PASS.

### 7.4 FR-RISK — Master rules dan risiko

Master rules tertulis sejak awal dokumen ini, meskipun token otorisasi dan kill switch berada pada prioritas P1 tahap eksekusi. Master rules adalah kontrak matematis yang independen dari research engine: research mengusulkan peluang, Risk Guard memegang kendali dua tingkat (bukan sekadar filter sinyal), dan bot tidak dapat mengubah batas kebijakan:

1. **Tingkat 1 — Research Risk Screening (`P0-B`):** menilai kelayakan kandidat, risk budget, `planned_risk`, `stressed_risk`, estimasi biaya, **net TP setelah biaya**, dan net RR (`ALLOW`/`REDUCE`/`REJECT`/`HALT`).
2. **Tingkat 2 — Portfolio Risk Control (`P0-C` minimum di SAKSI; `P2` lintas akun/provider):** memeriksa seluruh posisi simultan, alokasi modal, exposure, korelasi, daily loss (soft/hard stop), dan batas portofolio.

**Pemisahan variabel wajib:** **capital allocation**, **margin utilization**, dan **maximum loss** adalah tiga variabel yang berbeda (contoh: alokasi modal 30% tidak pernah berarti batas risiko kerugian 30%).

Definisi yang tidak boleh dicampur:

| Parameter | Definisi matematis | Bukan berarti |
|---|---|---|
| Capital allocation | Modal yang dialokasikan ke strategi/engine, sebagai persentase saldo | Bukan risiko trade |
| Exposure | Nilai posisi (harga × jumlah saham) terhadap modal | Bukan kerugian maksimum |
| Risk per trade | Kerugian bila invalidasi/SL tercapai, termasuk biaya, sebagai persentase saldo; dibedakan menjadi `planned_risk`, `stressed_risk`, dan `actual_simulated_risk` di bawah | Bukan nilai posisi dan bukan jaminan batas kerugian maksimum |
| Daily loss limit | Batas akumulasi kerugian terealisasi + belum terealisasi dalam satu hari perdagangan, dipecah soft stop dan hard stop | Bukan batas per trade |
| RR | (TP − entry) / (entry − SL) setelah biaya, untuk posisi long IDX | Bukan winrate dan bukan expectancy |

Ukuran posisi diturunkan dari risk per trade: jumlah saham = floor(risk budget / (entry − SL + biaya per saham)), dibulatkan ke bawah ke lot dan dibatasi capital allocation serta exposure maksimum; bila hasilnya nol atau di bawah lot minimum, keputusan adalah ABSTAIN. Rumus itu mengestimasi kerugian pada SL normal, padahal gap dapat membuat harga keluar lebih buruk daripada SL (Bab 7.3.1 poin 4), sehingga SL bukan jaminan batas kerugian maksimum. Tiga angka risiko wajib dibedakan dan dilaporkan terpisah: `planned_risk` (kerugian berdasarkan SL normal ditambah biaya, dasar rumus sizing), `stressed_risk` (estimasi kerugian pada skenario gap dan slippage yang dinyatakan eksplisit), dan `actual_simulated_risk` (kerugian yang benar-benar terjadi dalam rekonstruksi SAKSI, dapat melebihi 1R). Risk Guard membatasi skenario risiko yang disepakati dalam master rules; bila risiko gap tidak dapat dibatasi secara realistis, dokumen dan laporan wajib mengakui eksplisit bahwa risiko aktual dapat melampaui risk budget — pengakuan itu tidak boleh disembunyikan di balik angka `planned_risk`. Angka 30% alokasi, batas rugi harian 5–10%, dan target scalping 2% adalah **asumsi awal pengguna yang wajib divalidasi**, bukan parameter operasional: ketiganya tidak boleh dikunci hanya karena pernah disebut dalam gagasan awal, dan tidak satu pun dipakai sebagai angka final sebelum bukti SAKSI dan keputusan pengguna (Bab 14).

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
| FR-RISK-09 | P0 | Model biaya per provider/sekuritas (spread, komisi, pajak, swap, ketentuan minimum) dinyatakan eksplisit dan dipakai SAKSI maupun sizing; biaya tidak diasumsikan nol. | Laporan hasil menyebut model biaya dan versinya; biaya nol hanya bila ketentuan provider membuktikannya. | Pengguna |
| FR-RISK-10 | P1 | Eksekusi hanya dengan token otorisasi single-use yang kedaluwarsa dan terikat pada hash keputusan, akun, simbol, arah, volume maksimum, dan harga terburuk; token dipakai ulang atau kedaluwarsa ditolak. | Uji pemakaian ulang dan expiry token menghasilkan penolakan tercatat. | FE-05 |
| FR-RISK-11 | P1 | Kill switch manual dan otomatis menghentikan entry baru, mencabut token aktif, dan membutuhkan izin eksplisit pengguna untuk restart. | Aktivasi kill switch pada uji mencabut token dan memblokir entry sampai izin restart. | FE-07 |
| FR-RISK-12 | P1 | Emergency exit hanya berjalan di dalam envelope kebijakan yang disetujui pengguna; di luar envelope, sistem berhenti dan meminta keputusan pengguna. | Skenario di luar envelope menghasilkan penghentian dan permintaan keputusan, bukan order. | FE-09 |
| FR-RISK-13 | P1 | Alokasi modal antar-engine mengikuti bukti SAKSI di bawah master rules; engine terkarantina menerima alokasi nol. | Laporan alokasi menunjukkan nol untuk engine terkarantina. | PE-34 |
| FR-RISK-14 | P1 | Reconciliation posisi/order antara state lokal dan broker/sekuritas berjalan berkala; mismatch memblokir entry baru sampai terselesaikan. | Injeksi mismatch pada uji memblokir entry dan tercatat. | PE-40 |

### 7.5 FR-EVENT — Market Clock dan Event Gate

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-EVENT-01 | P0 | Market Clock P0 hanya mengetahui sesi perdagangan IDX (pra-pembukaan, sesi I, sesi II, pasca-penutupan) dan hari libur bursa dalam zona waktu Asia/Jakarta yang dinyatakan eksplisit. Sesi forex London/New York, overlap, dan rollover adalah P1 tahap forex dan tidak masuk gerbang pertama. | Status sesi pada jam uji yang diketahui cocok untuk IDX termasuk hari libur; tidak ada ketergantungan sesi forex pada jalur P0. | PE-37, Pengguna |
| FR-EVENT-02 | P0 | Event Gate memisahkan empat lapisan yang tidak boleh dicampur: (1) event detection — fakta event diperoleh dari sumber yang dinyatakan eksplisit (kalender ekonomi untuk event makro, keterbukaan informasi/berita perusahaan dan pengumuman corporate action untuk emiten IDX) dengan timestamp sumber dan timestamp terima; (2) event classification — event terdeteksi diklasifikasikan ke kelas sistemik, terjadwal terukur, atau shock tak terjadwal berdasarkan kriteria tertulis (potensi surprise, dampak likuiditas/spread, relevansi ke instrumen, kecepatan harga menemukan arah); (3) market condition — kondisi pasar yang bukan event, termasuk momentum sesi, regime, dan likuiditas sesi, dinilai pada lapisan terpisah dari klasifikasi event; momentum sesi adalah kondisi pasar (ladang utama mengikuti momentum), bukan kelas event, dan tidak memerlukan fakta event untuk dinyatakan; (4) strategy response — perilaku ditentukan kombinasi kelas event dan market condition: event sistemik dihindari lalu masuk setelah arah jelas, event terjadwal terukur boleh mengikuti momentum dengan syarat, shock tak terjadwal dilarang entry baru, dan market condition momentum sesi yang sehat adalah kondisi yang mengizinkan perburuan sinyal. Konflik timestamp antar-sumber, berita yang terlambat diterima, dan event yang tidak dapat diverifikasi menghasilkan status tidak pasti yang fail-closed (lockout/ABSTAIN), bukan tebakan. Shock tak terjadwal dideteksi dari anomali terukur (pergerakan harga/volume/spread melewati ambang berversi tanpa event terjadwal yang menjelaskan), bukan dari label berita sesudah kejadian. | Event uji dari tiap kelas menghasilkan perilaku gate yang sesuai kelasnya; momentum sesi uji tercatat sebagai market condition, bukan event; event uji dengan timestamp konflik atau terlambat menghasilkan lockout/ABSTAIN tercatat; sumber dan kedua timestamp event tersimpan di ledger. | PE-37, Pengguna |
| FR-EVENT-03 | P0 | Saat status lockout high risk, tidak ada sinyal eksekutabel yang diterbitkan apa pun kata pattern; sinyal hipotetis tetap dicatat untuk SAKSI. | Sinyal pattern kuat pada jendela lockout uji tidak menjadi eksekutabel tetapi tercatat hipotetis. | Pengguna |
| FR-EVENT-04 | P1 | Status pasar bernama dan terbaca operator: OFF, WATCH, ARMED, EVENT_LOCKOUT, COOLDOWN; transisi status tercatat dengan pemicunya. | Riwayat status satu hari uji dapat diaudit beserta pemicu tiap transisi. | PE-37 |
| FR-EVENT-05 | P0 | Sesi, jarak ke event terdekat, kelas event, dan market condition tercatat pada metadata sinyal untuk penilaian kualitas per sesi/kelas event/market condition. | Sampel sinyal memuat sesi, jarak event, kelas event, dan market condition; laporan SAKSI dapat memotong menurut keduanya. | Pengguna |
| FR-EVENT-06 | P1 | SAKSI mengukur dampak kelas event dan market condition terhadap kualitas sinyal; SAKSI tidak menentukan fakta bahwa event terjadi dan tidak mengubah klasifikasi secara otomatis. Perubahan kriteria klasifikasi atau strategy response adalah perubahan aturan berversi yang diputuskan pengguna dengan merujuk bukti dampak dari SAKSI, bukan penyesuaian diam-diam dan bukan reaksi atas satu periode buruk. | Perubahan kriteria tanpa versi aturan, keputusan pengguna, dan rujukan bukti dampak ditolak; fakta event historis di ledger tidak berubah oleh perubahan aturan. | Pengguna |

| FR-EVENT-07 | Deferred *(P0: Kalender Perdagangan IDX wajib; Kalender Ekonomi Makro deferred sampai provider terverifikasi tersedia)* | Kalender Perdagangan IDX (hari bursa, sesi, libur resmi) wajib sejak P0. Kalender Ekonomi Makro relevan IDX (makro Indonesia, BI, data AS penggerak IHSG) serta keterbukaan emiten membawa jadwal, timestamp sumber, timestamp terima, level dampak, dan kelas event, namun **tidak menjadi blocker P0-A/P0-B** sebelum provider terverifikasi tersedia; ketika belum tersedia, Event Gate mencatat status makro secara eksplisit (`deferred_no_provider`), bukan pura-pura `CLEAR` tanpa catatan. | Kalender perdagangan IDX terverifikasi memblokir hari libur/non-sesi sejak P0; saat provider makro aktif, event tanpa timestamp sumber menghasilkan fail-closed `LOCKOUT`. | Pengguna |
| FR-EVENT-08 | P1 | Kalender Ekonomi global semua negara masuk bersama tahap forex (P1), dengan field dan disiplin timestamp yang sama seperti FR-EVENT-07; relevansi event terhadap pair yang diperdagangkan dinyatakan eksplisit, bukan semua event diperlakukan setara. | Pada tahap forex, event global uji terklasifikasi dengan relevansi pair tercatat; event tanpa relevansi tidak memicu lockout pair tersebut. | Pengguna |

### 7.6 FR-BOT — Bot Manager dan job desk

**Pemetaan worker konsep ke fase PRD.** Dokumen konsep memisahkan Research Worker, Explore Worker, Executor Worker, dan Master Risk Controller. Konsolidasi mempertahankannya sebagai Proposed Design dengan batas fase berikut:

- **Research Worker** memetakan ke proses riset sederhana P0 dan Bot Research P1. Ia menganalisis struktur/regime/momentum dan menghasilkan kandidat, tanpa akses membuka posisi.
- **Explore Worker** belum menjadi peran bot resmi. Pada P0 fungsinya tersebar pada data ingestion, kalender, berita metadata, Top Mover, Event Gate, dan konteks research. Ia boleh diusulkan sebagai peran P1, tetapi Research Engine harus tetap dapat bekerja dari data tersedia bila Explore mati.
- **Executor Worker** memetakan ke Bot Trading/Worker dan broker adapter tahap eksekusi. Ia hanya menerima Trade Proposal yang lolos Risk Gate, menghitung/memverifikasi ukuran, mengirim order, mengelola SL/TP/trailing, dan melakukan reconciliation. Ia bukan bagian P0.
- **Master Risk Controller** bukan bot analis. Dalam PRD ia terwujud sebagai master rules, Risk Guard, dan Event Gate. Batas otoritas final Bot Leader terhadap veto Risk Guard tetap Open Decision.

Setiap worker/bot pada tahapnya wajib memiliki job ID, scope instrumen, jadwal/timeframe, versi rules, batas resource, status kesehatan/heartbeat, output teraudit, dan riwayat kegagalan. Bot forex tidak otomatis boleh meneliti saham atau crypto; scope kemampuan harus eksplisit.

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| FR-BOT-01 | P1 | Bot Research (P1) mengumpulkan data, pattern, fitur, dan perekaman harga berinterval untuk research engine dan SAKSI; Bot Research tidak memiliki jalur pengiriman order. Pada P0 fungsi ini dijalankan proses riset sederhana tanpa struktur bot. | Pemeriksaan izin menunjukkan Bot Research tidak dapat mengirim order. | FE-26, Pengguna |
| FR-BOT-02 | P1 | Bot Leader mengoordinasikan job bot lain dan dapat dikontrol pengguna (start, stop, batasi); Leader tidak mengirim order sendiri. | Perintah kontrol pengguna menghentikan job; Leader tidak memiliki jalur order. | FE-25, Pengguna |
| FR-BOT-03 | P1 | Bot Trading/Worker menjaga sinyal/posisi sebagai state hidup: watcher, updater, position manager, dan safeguard; averaging melawan posisi, revenge trading, dan mengejar harga dilarang oleh rules worker. | Skenario uji averaging/revenge ditolak worker tercatat. | FE-27 |
| FR-BOT-04 | P1 | Setiap bot terdaftar dengan identitas, izin, heartbeat, dan lifecycle; bot tanpa identitas atau izin tidak menerima job. | Bot uji tak terdaftar ditolak menerima job. | FE-28 |
| FR-BOT-05 | P1 | Kontrak antarbot beridentitas, berversi, berexpiry, dan membawa hash payload serta referensi evidence; perintah tanpa otorisasi jelas ditolak. | Perintah uji tanpa hash/expiry ditolak tercatat. | FE-29 |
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

### 7.7 Workspace konseptual

**Proposed Design — Signal Quality Registry, Market Opportunity Ranking, dan Master/Beginner Modes (P1).** Pada P1 (setelah fondasi P0 terbukti): (1) **Signal Quality Registry** (`P1.2`/`P1.3`) mencatat performa historis terpisah per kombinasi `(strategi × timeframe × instrumen × regime)` dan **dilarang menerbitkan rating apabila jumlah sampel belum mencukupi**; (2) **Market Opportunity Ranking** (`P1.2`) memeringkat instrumen berdasarkan kualitas data, likuiditas, regime, setup, biaya, dan bukti historis semata untuk **prioritas perhatian**, bukan pemicu transaksi otomatis; (3) **Master Mode vs Beginner Guided Mode** (`P1` UI) menggunakan **satu Research Engine yang sama** dengan dua tingkat penyajian dan kontrol (penjelasan bahasa sederhana, risk preview, paper/demo approval untuk pemula; audit penuh & kontrol lanjutan untuk master).

## 8. Non-Functional Requirements

| ID | Prioritas | Requirement | Verifikasi | Sumber |
|---|---|---|---|---|
| NFR-01 | P0 | Larangan keamanan eksplisit: secret, token, dan kredensial tidak pernah disimpan sebagai teks biasa di file konfigurasi, tutorial, journal, laporan, atau artefak rilis; tidak ada file token backup di paket. Secret hanya di credential store sistem operasi. | Audit artefak dan workspace menemukan nol secret teks biasa; pemindaian pola kredensial bersih. | PE-45 Reject sebagai larangan, FE-53 |
| NFR-02 | P0 | Larangan packaging eksplisit: artefak rilis tidak membawa output build terduplikasi (bin/obj, Debug/Release ganda, multi-architecture tak perlu) dan daftar isi artefak dapat diaudit sebelum rilis. | Daftar isi artefak rilis diperiksa terhadap checklist packaging bersih. | PE-44 Reject sebagai larangan |
| NFR-03 | P1 | Token antarbot berumur pendek dan berscope sempit; secret tidak masuk journal atau laporan. | Token uji kedaluwarsa ditolak; journal sampel bebas secret. | FE-53 |
| NFR-04 | P0 | Fail-closed pada data basi dan state tidak terverifikasi: sistem berhenti menerbitkan sinyal eksekutabel, bukan menebak. Mismatch reconciliation adalah perilaku P1 yang selaras dengan FR-RISK-14 dan bukan syarat gerbang P0. | Injeksi data basi dan state tak terverifikasi menghasilkan penghentian tercatat pada jalur P0. | FE-13, PE-35, PE-40 |
| NFR-05 | P0 | Auditabilitas: setiap keputusan, transisi state, perubahan konfigurasi, dan hasil dapat ditelusuri ke record ledger beridentitas dan bertimestamp. | Sampel keputusan direkonstruksi hanya dari ledger. | FE-10, FE-11 |
| NFR-06 | P1 | Pemisahan riset dan eksekusi ditegakkan oleh izin, bukan konvensi: komponen riset tidak memiliki kredensial atau jalur order. | Pemeriksaan izin komponen riset menunjukkan tidak ada jalur order. | FE-03 |
| NFR-07 | P0 | Keandalan perekaman: kegagalan perekaman harga terdeteksi dan tercatat sebagai gap; gap tidak diisi data karangan. | Simulasi putus feed menghasilkan gap tercatat tanpa data pengisi. | PE-23 |
| NFR-08 | P2 | Komponen lokal yang melayani UI/adapter hanya mendengarkan antarmuka lokal kecuali ada keputusan eksplisit pengguna dengan autentikasi. | Pemeriksaan listener menunjukkan tidak ada paparan publik bawaan. | PE-02, PE-26 |

## 9. Data Requirements

1. **Saham IDX (P0):** data historis dan perekaman berinterval untuk universe fokus, identitas emiten/bursa, volume transaksi nyata, sesi perdagangan, serta penanda aksi korporasi dan suspensi sebagai event/market state yang sah, bukan data cacat (FR-DATA-06). Sumber data resmi/berlisensi dan ketentuan sekuritas wajib diverifikasi dari sumber resmi IDX/OJK dan sekuritas yang dipilih sebelum implementasi (matriks U-15); angka regulasi seperti batas gerak harian dan fraksi harga tidak ditulis dari ingatan.
2. **Forex (P1):** data historis dan stream per provider dengan bid/ask bila tersedia. Forex tidak memiliki volume sentral; tick volume provider tidak diperlakukan setara volume saham. Spread, swap, dan ketentuan provider dicatat sebagai model biaya berversi.
3. **Kualitas data:** setiap dataset menyebut sumber, rentang, interval, zona waktu, dan status kelengkapan. Data hilang adalah gap eksplisit. Harga adjusted dan unadjusted dilabeli apa adanya; data invalid dikarantina, suspensi terverifikasi adalah market state, corporate action terverifikasi adalah event, dan informasi corporate action yang tidak lengkap berstatus tidak terverifikasi (FR-DATA-06).
4. **Identitas record:** market data dan account data dibedakan sesuai FR-DATA-04; record market data tidak diwajibkan membawa identitas akun.
5. **Retensi evidence:** snapshot bukti, metadata sinyal, transisi state, dan hasil SAKSI disimpan append-only agar kualitas engine dapat dinilai ulang di masa depan.

6. **Kalender Ekonomi (P0 relevan IDX, P1 global):** event makro Indonesia, BI, data AS yang menggerakkan IHSG, serta corporate action/keterbukaan emiten, masing-masing dengan jadwal, timestamp sumber, timestamp terima, level dampak, dan kelas event (FR-EVENT-07). Sumber data belum dipilih; akses API, lisensi, dan kualitas timestamp wajib diverifikasi sebelum implementasi, dan aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan dapat dipakai.
7. **Berita (P0 metadata konteks):** headline, sumber, timestamp sumber/terima, dan instrumen terkait untuk evidence ledger (FR-DATA-09). Isi/opini berita bukan data sinyal P0. Sumber data belum dipilih; lisensi redistribusi/penyimpanan headline dan kualitas timestamp masuk Open Decisions.
8. **Top Mover (P0 IDX):** peringkat perubahan harga, volume, dan likuiditas IDX dalam jendela eksplisit beserta snapshot bertimestamp untuk konteks pasar/kandidat universe (FR-RESEARCH-16). Sumber data belum dipilih; bila dihitung dari rekaman harga/volume sendiri, parameter jendela dan universe peringkat wajib tercatat agar dapat direkonstruksi.

## 10. Integrations

- **Skill `market-intelligence`** yang sudah terpasang di workspace Muse adalah kemampuan pendukung riset (routing aset, data teknikal, metodologi makro/thesis), bukan produk AIGES dan bukan pengganti PRD ini. Keterbatasannya dicatat jujur: data Yahoo Finance publik unofficial, forex tanpa bid/ask, layer berita/makro belum teruji live.
- **Provider data IDX dan sekuritas:** dipilih dan diverifikasi pada tahap bukti pertama; integrasi eksekusi sekuritas adalah tahap akhir (Bab 13).
- **Provider forex:** dipilih ulang dengan contract test akun demo; daftar provider lama bukan roadmap bawaan (FE-40 Defer).
- **Adapter MT5** bersifat opsional dan tahap kemudian (FR-BOT-18), dengan ketergantungan terminal yang dinyatakan eksplisit.
- **Provider Kalender Ekonomi, berita, dan Top Mover:** belum dipilih. Pemilihan wajib memverifikasi akses API, lisensi pemakaian/penyimpanan, dan kualitas timestamp sumber; tidak ada asumsi bahwa aplikasi pihak ketiga yang menjadi referensi visual pengguna menyediakan akses yang boleh dipakai.
- **Alert operator** (Telegram/Discord) untuk status dan safeguard, bukan otoritas eksekusi (FR-BOT-12).
- **AI/MCP** hanya observasi/analisis bila kelak dipakai (FR-BOT-20).

## 11. Acceptance Criteria

Ada tiga jenis kelulusan yang tidak boleh disamakan:

| Kelulusan | Yang dibuktikan | Yang tidak dibuktikan |
|---|---|---|
| **Technical PASS** | Data, simulator, ledger, dan perhitungan berjalan benar | Pattern memiliki nilai prediktif |
| **Simulation Assumption Validity** | Asumsi fill, latency, biaya, resolusi data, gap, suspensi, corporate action, dan ambiguitas dinyatakan eksplisit, berversi, konservatif, dan diuji sensitivitasnya | Asumsi tersebut pasti sama dengan eksekusi pasar nyata |
| **Statistical PASS** | Strategi memiliki bukti edge yang cukup kuat dan stabil setelah biaya | Profit masa depan terjamin |

Pipeline yang berjalan sempurna dengan pattern tanpa edge adalah Technical PASS dan Statistical FAIL. Simulasi yang rapi dengan asumsi fill optimistis dapat lulus teknis tetapi gagal Simulation Assumption Validity. Hasil simulasi tidak otomatis membuktikan edge di pasar nyata. Urutan wajib: Technical PASS dan Simulation Assumption Validity dulu, baru penilaian Statistical PASS bermakna.

### 11.1 Technical PASS — gerbang P0-A s.d. P0-C

1. Universe IDX fokus terdefinisi dan berversi; hanya instrumen universe aktif yang menghasilkan sinyal (FR-RESEARCH-01).
2. Smoke test perekaman: perekaman harga berinterval satu sesi penuh berjalan dengan gap tercatat eksplisit, bukan data karangan (FR-DATA-02, NFR-07). Satu sesi adalah smoke test teknis, bukan validasi statistik.
3. Seluruh sinyal bermetadata lengkap menurut jenis keputusannya dan masuk evidence ledger: sinyal berkandidat dan `ABSTAIN_WITH_CANDIDATE`/hipotetis lockout membawa entry zone/SL/TP kandidat, `ABSTAIN_NO_SETUP` membawa field `null`/`not_applicable` beralasan tanpa nilai sintetis (FR-RESEARCH-07, FR-RESEARCH-09, FR-SAKSI-05, FR-SAKSI-06).
4. Hasil setiap sinyal selesai direkonstruksi SAKSI dari rekaman harga menurut kontrak Bab 7.3.1, setelah model biaya sekuritas yang dinyatakan eksplisit, termasuk kasus uji gap melewati SL, TP/SL satu candle, suspensi, corporate action, dan unfilled (FR-SAKSI-01, FR-SAKSI-02, FR-SAKSI-04).
5. Nol pelanggaran master rules dan nol sinyal eksekutabel saat lockout selama periode uji teknis, dibuktikan pada level portofolio: posisi overlap, modal tersedia, exposure agregat, floating+realized PnL, urutan deterministik sinyal bertimestamp sama, dan soft/hard stop daily loss limit bekerja menurut kontrak portfolio simulation (FR-RISK-01 s.d. FR-RISK-06, FR-RISK-09, FR-EVENT-03, Bab 7.3.1 poin 12).
6. Audit keamanan/packaging bersih: nol secret teks biasa dan nol artefak build terduplikasi (NFR-01, NFR-02).
7. Rekonstruksi independen dari ledger menghasilkan hasil yang sama persis untuk sampel sinyal yang diaudit (Bab 7.3.1 poin 13).
8. Batas konteks P0 terbukti: IHSG dan Kalender Perdagangan IDX aktif; Top Mover IDX (diturunkan dari data yang dimiliki bila memungkinkan) tercatat sebagai konteks/kandidat universe tanpa memicu entry (FR-RESEARCH-16); Kalender Ekonomi Makro berstatus `deferred` hingga provider terverifikasi tersedia (FR-EVENT-07); Berita Metadata bersifat opsional P0 di ledger tanpa pernah menjadi input sinyal (FR-DATA-09).

### 11.2 Statistical PASS — gerbang P0-D

Statistical PASS dinilai per kombinasi versi engine × pattern, dan dilaporkan terpotong per regime dan sesi. Metodologi anti false discovery berikut mengikat sebelum angka ambang apa pun ditetapkan: **hipotesis pattern, baseline pembanding, jendela in-sample/out-of-sample, dan metode statistik (termasuk metode confidence interval dan koreksi multiple testing) dikunci tertulis sebelum pengujian dimulai**; perubahan sesudah melihat hasil menciptakan pengujian baru yang wajib memakai data out-of-sample yang belum tersentuh. Semakin banyak kombinasi pattern × regime × sesi yang diuji, semakin besar peluang satu kombinasi tampak profitable secara kebetulan, sehingga pemilihan pattern/regime/sesi sesudah melihat hasil tanpa koreksi multiple testing dilarang. Seluruh kriteria berikut wajib terpenuhi; angka ambang yang belum diputuskan pengguna ditandai **[menunggu keputusan]** dan menjadi kontrak Bab 11.3 sebelum demo/canary:

1. **Sampel minimum:** jumlah sinyal selesai (terisi, bukan unfilled) per pattern ≥ **[menunggu keputusan]**, dan per regime/sesi yang diklaim ≥ **[menunggu keputusan]**. Kombinasi di bawah sampel minimum berstatus "bukti belum cukup", bukan PASS dan bukan FAIL.
2. **Expectancy setelah biaya:** expectancy dalam R menurut kontrak Bab 7.3.1 positif, dengan confidence interval yang batas bawahnya > 0 pada tingkat kepercayaan **[menunggu keputusan]**. Metode interval wajib memperhitungkan ketergantungan antar-sinyal (mis. block-bootstrap per tanggal/periode perdagangan), bukan bootstrap per trade yang mengasumsikan sinyal saling bebas dan menghasilkan interval terlalu optimistis. Winrate saja tidak pernah cukup.
3. **Baseline pembanding dan multiple testing:** expectancy dan drawdown lebih baik daripada baseline sederhana yang dikunci sebelum pengujian (mis. buy-and-hold universe yang sama dan/atau pattern acak dengan frekuensi sama); baseline tidak dipilih atau diganti sesudah melihat hasil. Klaim atas kombinasi pattern × regime × sesi wajib melewati perlindungan multiple testing yang dikunci pra-uji (koreksi atas seluruh kombinasi yang diuji, bukan hanya kombinasi yang dilaporkan); kombinasi terbaik dari banyak pengujian tanpa koreksi bukan bukti edge.
4. **Stabilitas antarperiode:** hasil tidak bergantung pada satu periode; expectancy per sub-periode walk-forward dilaporkan dan tidak ada sub-periode yang menyumbang lebih dari **[menunggu keputusan]**% total profit.
5. **Degradasi out-of-sample:** expectancy out-of-sample tidak turun lebih dari **[menunggu keputusan]**% terhadap in-sample, dan tetap positif setelah biaya (FR-SAKSI-08).
6. **Drawdown:** maximum drawdown kurva R kumulatif dan kerugian beruntun terpanjang berada dalam batas **[menunggu keputusan]** yang konsisten dengan daily loss limit master rules.
7. **Kejujuran ambiguitas:** proporsi hasil ambigu-konservatif dan unfilled dilaporkan; Statistical PASS tidak boleh bergantung pada pengecualian hasil ambigu dari perhitungan.
8. **Multi-periode:** penilaian memakai data multi-periode yang mencakup lebih dari satu kondisi regime IHSG; satu sesi atau satu bulan baik tidak pernah menjadi Statistical PASS.

Statistical PASS membuktikan bukti edge historis yang cukup kuat untuk dipertimbangkan ke tahap promosi. Statistical PASS **tidak** membuktikan profitabilitas masa depan dan tidak otomatis mengizinkan eksekusi live.

### 11.3 Kontrak promosi engine

Kriteria promosi bukan lagi sekadar Open Decision; strukturnya adalah kontrak berikut. Angka yang ditandai **[menunggu keputusan]** wajib ditetapkan pengguna sebelum demo/canary dibuka; selama angka belum ditetapkan, promosi dilarang.

1. Versi engine hanya dapat naik tahap (research → shadow → demo → canary → live) bila Technical PASS dan Statistical PASS untuk versi persis itu tercatat di ledger.
2. Setiap kenaikan tahap membutuhkan: sampel minimum tahap itu, expectancy setelah biaya dengan confidence interval sesuai Bab 11.2, batas drawdown tahap itu, dan periode observasi minimum tahap itu — seluruhnya **[menunggu keputusan]** per tahap.
3. Perubahan parameter, pattern, model biaya, atau kontrak simulator menciptakan versi baru yang mengulang pembuktian dari shadow; versi lama tidak mewariskan kelulusan.
4. Engine yang kualitas berjalannya menembus batas drift **[menunggu keputusan]** masuk karantina, alokasi nol, dan hanya dapat kembali melalui pembuktian ulang.
5. Promosi ke canary/live juga mensyaratkan master rules final ditetapkan pengguna, token otorisasi dan kill switch terbukti (FR-RISK-10, FR-RISK-11), reconciliation terbukti (FR-RISK-14), dan dry-run anti-bypass lulus (FR-BOT-10).
6. Keputusan promosi adalah keputusan pengguna yang tercatat dengan rujukan laporan SAKSI; tidak ada promosi otomatis oleh bot, Leader, atau Calibration Lab.

### Kriteria per kelompok (P1/P2)

- **FR-DATA:** bar multi-interval dan replay laboratorium konsisten atau selisihnya terlaporkan.
- **FR-RESEARCH:** profile registry, lifecycle sinyal lengkap, penggabungan opini berbobot OOS menghasilkan ABSTAIN saat konflik; konteks regime tercatat pada snapshot; hipotesis sentimen/reaksi berita hanya aktif bila terbukti menambah edge out-of-sample (FR-RESEARCH-15); Top Mover forex/logam berstatus konteks, bukan pemicu entry (FR-RESEARCH-17).
- **FR-SAKSI:** Calibration Lab, status promosi, skenario pipeline lengkap, drift memicu karantina; Monte Carlo dan Strategy Lab tidak mengubah profile aktif tanpa promosi.
- **FR-RISK:** partial TP/trailing terbukti sebagai varian atau ditolak; token single-use/expiry, kill switch, emergency exit dalam envelope, dan reconciliation mismatch terbukti pada dry-run/demo.
- **FR-EVENT:** sesi forex, Kalender Ekonomi global (FR-EVENT-08), dan perubahan kriteria klasifikasi hanya dengan versi aturan, keputusan pengguna, dan bukti dampak SAKSI.
- **FR-BOT:** Bot Research dan job desk, registry, kontrak antarbot, safeguard bertingkat, dan dry-run anti-bypass terbukti; UI tanpa jalur order langsung.

## 12. Risks & Constraints

| Risiko/batasan | Dampak | Mitigasi dalam PRD ini |
|---|---|---|
| Sumber data IDX/forex belum dipilih dan kualitas bid/ask belum terverifikasi | Hasil SAKSI dapat bias oleh data buruk | Verifikasi sumber resmi/provider dan contract test sebelum tahap berjalan (Bab 9, Bab 14) |
| Regulasi IDX (batas gerak, fraksi harga, biaya/pajak) berubah atau salah diingat | Sinyal benar tidak dapat dieksekusi; biaya salah hitung | Angka regulasi diverifikasi dari sumber resmi, tidak ditulis dari ingatan |
| Overfitting pattern dan parameter | Kualitas semu yang runtuh out-of-sample | Walk-forward, purged validation, degradasi OOS, promosi bergerbang (FR-SAKSI-08 s.d. FR-SAKSI-10) |
| Biaya transaksi menghabiskan target scalping kecil | Expectancy negatif meski winrate tinggi | Model biaya eksplisit per provider/sekuritas; expectancy setelah biaya sebagai metrik utama |
| Angka asumsi pengguna (30%, 5–10%, 2%) diperlakukan sebagai final | Risiko modal tidak sesuai bukti | Ditulis sebagai asumsi wajib validasi; angka final di Open Decisions |
| Warisan referensi belum terverifikasi (source ForexEngine lama belum diperiksa; PEARL hanya inspeksi statis) | Requirement mengontrakkan hal yang belum terbukti | Gerbang Adopt/Adapt/Reject/Defer; status bukti dicatat di matriks |
| Kebocoran secret dan packaging kotor meniru referensi | Kompromi akun dan artefak | Larangan eksplisit NFR-01 dan NFR-02 dengan audit |
| Pelebaran scope ke crypto/prop firm/fitur ML sebelum bukti dasar | Fokus bukti pertama buyar, overfitting | Non-goals Bab 5; Defer bergerbang di Bab 14 |
| Berita dan Top Mover berubah menjadi pemicu entry | Bias opini analis terimpor ke sinyal; harga yang sudah bergerak dikejar | Berita P0 hanya metadata konteks (FR-DATA-09), sentimen P1 sebagai hipotesis teruji SAKSI (FR-RESEARCH-15); Top Mover hanya konteks/kandidat universe (FR-RESEARCH-16) |
| Sumber kalender/berita/Top Mover tidak berlisensi atau timestamp-nya buruk | Event Gate dan rekonstruksi SAKSI tidak sah | Sumber belum dipilih dan wajib diverifikasi akses, lisensi, dan kualitas timestamp-nya (Bab 9, Bab 14) |
| Eksekusi live sebelum gerbang bukti | Modal menanggung kualitas engine yang belum terbukti | Roadmap bergerbang Bab 13; mode observe/shadow/demo sebelum live |

## 13. Roadmap Berbasis Gerbang Bukti

Tahap berikutnya hanya dibuka oleh bukti tahap sebelumnya, bukan oleh tanggal. Urutan yang mengikat: **data valid → research valid → sinyal valid → SAKSI valid → edge terbukti → risk promotion → demo → live**. Penjabaran operasional per tahap dan kriteria masuk/keluarnya berada di [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) dan [`roadmap/milestones/`](roadmap/milestones/) (keduanya tunduk pada PRD ini).

1. **P0-A — Data IDX valid:** universe, data historis, perekaman berinterval, identitas record (`Ticker` ≠ `ISIN`), fail-closed, keandalan perekaman, IHSG, Top Mover turunan (konteks), dan Kalender Perdagangan IDX (Kalender Ekonomi Makro deferred sampai provider tersedia; Berita Metadata opsional P0).
2. **P0-B — Research dan sinyal valid:** hipotesis pattern terspesifikasi, sinyal/ABSTAIN bermetadata, master rules matematis, Event Gate IDX yang mengonsumsi kalender P0-A, dan Top Mover IDX sebagai konteks pasar/kandidat universe. Proses riset sederhana, tanpa struktur bot.
3. **P0-C — SAKSI valid:** kontrak simulator Bab 7.3.1 termasuk portfolio simulation minimum, evidence ledger, rekonstruksi hasil. Technical PASS (Bab 11.1) adalah keluaran tahap ini. Tanpa entry nyata.
4. **P0-D — Edge terbukti:** evaluasi out-of-sample terhadap baseline menurut Statistical PASS (Bab 11.2). Keluaran yang sah termasuk "edge tidak terbukti"; hasil negatif menghentikan promosi, bukan memicu penambahan fitur.
5. **Risk promotion:** kontrak promosi Bab 11.3 dilengkapi angkanya oleh pengguna; token otorisasi, kill switch, reconciliation, dan dry-run anti-bypass dibuktikan (P1).
6. **Forex dan operasional bot (P1):** adapter forex dengan model biaya per provider dan contract test demo, Kalender Ekonomi global, hipotesis sentimen/reaksi berita, Top Mover forex/logam, Bot Manager lengkap, Calibration Lab. Kualitas sinyal forex dinilai SAKSI terpisah; pattern saham tidak dianggap sah di forex.
7. **Demo/canary:** hanya untuk versi engine yang memenuhi kontrak promosi.
8. **Live:** hanya setelah gerbang demo/canary lolos dan master rules final ditetapkan pengguna. Live bukan tujuan otomatis roadmap ini.

Jangan membangun trading system yang terlihat canggih sebelum research engine terbukti memiliki edge. Penyederhanaan P0 membatasi apa yang wajib dibangun sebelum ada bukti, bukan membatasi kemampuan akhir AIGES.

## 14. Open Decisions

Keputusan berikut belum diambil pengguna. Item Defer dari matriks masuk di sini beserta gerbang pembukanya; tidak satu pun menjadi requirement sebelum diputuskan.

### Keputusan produk yang terbuka

1. Universe awal saham IDX: saham likuid papan atas, ranking volume/likuiditas dinamis, atau saham momentum volume meledak.
2. Batas otoritas koordinasi Bot Leader terhadap Risk Guard (catatan konflik: `RULES.md` Bab 5 dan PRD Bab 6 #6 melarang bot melonggarkan master rules; keputusan terbuka adalah ruang koordinasi Bot Leader *di bawah* atau *sejajar* batas veto Risk Guard, bukan izin melanggar master rules).
3. Angka final master rules: alokasi modal, risiko per trade, batas rugi harian bertingkat (soft/hard stop), RR minimum/maksimum. Asumsi awal 30% alokasi dan max rugi harian 5–10% menunggu validasi SAKSI.
4. Definisi target scalping: 2% per trade, per hari, atau per sesi; skema partial TP dan ambang trailing.
5. Sumber data historis dan real-time IDX serta forex, termasuk kualitas bid/ask dan model biaya per sekuritas/provider.
6. Sumber data Kalender Ekonomi, berita, dan Top Mover: penyedia, akses API, lisensi pemakaian dan penyimpanan, serta kualitas timestamp sumber. Aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan tersedia atau boleh dipakai; ketiga fitur tidak dapat dinyatakan terbukti sebelum sumbernya dipilih dan diverifikasi.
7. Tech stack dan bentuk workspace AIGES.
8. Angka ambang kontrak promosi Bab 11.3 dan Statistical PASS Bab 11.2: sampel minimum per pattern/regime/sesi, tingkat kepercayaan confidence interval, batas konsentrasi profit antarperiode, batas degradasi out-of-sample, batas drawdown, periode observasi per tahap, dan batas drift karantina. Struktur kontraknya sudah tertulis; angkanya menunggu keputusan pengguna dan promosi dilarang sebelum ditetapkan.

### Defer gerbang A — keputusan stack/bentuk workspace

FE-45 Rust daemon, FE-46 Tauri+React, PE-01 desktop shell, PE-04 PostgreSQL, FE-48 DuckDB+Parquet. Dibuka oleh keputusan tech stack dan pengukuran volume data perekaman SAKSI.

### Defer gerbang B — bukti pertama SAKSI lolos dulu

PE-14 sentiment, PE-15 ML, PE-18 factors/physics, PE-20 order flow, PE-30 AI copilot, PE-49 profile NAS100, PE-50 emas/perak. Dibuka oleh bukti bahwa fitur menambah edge out-of-sample di atas baseline pattern, atau scope melebar atas keputusan pengguna.

### Defer gerbang C — jalur provider/eksekusi dipilih dan diuji kontraknya

FE-40 daftar provider lama, FE-42 OANDA v20, PE-10 Lean/VectorBT, PE-25 banyak venue adapter, PE-28 cTrader bridge, PE-38 execution routing/TWAP, PE-41 terminal detector. Dibuka oleh pemilihan provider forex/sekuritas dan contract test akun demo.

## 15. Konsolidasi konflik dan keputusan

| Perbedaan sumber | Jenis | Penyelesaian konsolidasi |
|---|---|---|
| Konsep menggambarkan multi-asset, multi-account, execution; PRD mengunci P0 IDX | Perbedaan visi vs fase, bukan konflik filosofi | Visi dipertahankan sebagai Deferred Capability; P0 tidak diperluas |
| Research/Explore/Executor vs Leader/Research/Trading dan Data Recorder | Perbedaan nama/peran dan fase | Dipetakan di Bab 7.6; Explore belum peran resmi, Executor bukan P0 |
| Lifecycle konsep vs lifecycle PRD | Konflik istilah yang nyata | Status PRD mengikat; pemetaan `QUALIFIED`/`CANCELLED` menjadi Open Decision |
| Entry model beragam vs limit hipotetis P0 | Perbedaan kapabilitas jangka panjang vs kontrak P0 | Model lain Deferred Capability/varian; P0 tetap limit aktif sampai expiry |
| Contoh alokasi/risiko konsep vs asumsi PRD | Ilustrasi vs angka belum final | Tidak ada angka konsep yang menjadi master rule |
| Berita/explore/cross-market vs batas berita P0 | Potensi konflik jalur input sinyal | Berita P0 hanya metadata; sentimen P1 hipotesis teruji SAKSI |
| Top instrument/volume vs universe berversi/Top Mover konteks | Perbedaan tingkat detail dan risiko survivorship | Universe PRD mengikat; Top Mover bukan pemicu entry |
| Enam area workspace vs frontend belum final | Proposed Design vs Open Decision | Dipertahankan sebagai kandidat information architecture |
| Master Risk Controller vs Risk Guard/master rules/Leader | Perbedaan istilah dan otoritas | Master rules + Risk Guard + Event Gate mengikat; otoritas Leader tetap Open Decision |
| Crypto disebut dalam konsep vs non-goal PRD | Konflik scope saat ini | Crypto tetap di luar scope sampai keputusan pengguna mengubahnya |

Open Decision tambahan dari konsolidasi:

9. Pemetaan final lifecycle `QUALIFIED` dan `CANCELLED` ke status PRD.
10. Apakah Explore Worker menjadi peran resmi P1 atau tetap fungsi data/research/Event Gate.
11. Bentuk kontrak Trade Proposal dan Execution Order untuk tahap multi-account/provider.
12. Status dan ambang Strategy Health Monitor.
13. Bentuk final Signal Intelligence Scorecard dan enam area workspace.
14. Entry model selain limit hipotetis yang akan diuji sebagai varian, beserta perlindungan multiple testing-nya.
15. Status News Metadata (`FR-DATA-09`, Bab 11.1 #8) sebagai blocker wajib Technical PASS P0 versus opsional/P1, dievaluasi ulang sesudah verifikasi sumber data P0-A (`EXTERNAL EVIDENCE REQUIRED`).
16. Model asumsi fill konservatif SAKSI pada resolusi OHLCV (`Bab 7.3.1 poin 2`), termasuk batas sensitivitas dan pengakuan eksplisit bahwa volume bar tidak membuktikan posisi antrean orderbook (`OPEN DECISION` / `EXTERNAL EVIDENCE REQUIRED`).
17. Model eksekusi awal P0: apakah P0 dimulai secara headless (CLI + recorder di atas SQLite) sebelum Tauri 2 Desktop dan dual-process local IPC (`ADR-002`, `ADR-004` vs Defer Gerbang A), serta keselarasan target desktop Tauri 2 dengan kebutuhan mobile responsive pada [`design.md`](design.md) Bab 8.
18. Spesifikasi matematis 1–2 hipotesis pattern baseline P0-B (`FR-RESEARCH-05`) beserta definisi operasional komposisi lima lapisan Research Engine.

## Lampiran — Reference Harvest Matrix dan Kebijakan Warisan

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
