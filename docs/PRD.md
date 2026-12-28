# Product Requirements Document — AIGES

## Kontrol Dokumen

| Atribut | Nilai |
|---|---|
| Produk | AIGES |
| Jenis dokumen | Product Requirements Document (PRD) |
| Versi | 0.23 |
| Status | **APPROVED — baseline dokumen v2 + keputusan owner 20 Des 2026 (`OD-01` ditutup dengan keterbatasan) + keputusan owner K-1..K-6 (Android client, profil koneksi, akun MT5 tanpa penyimpanan kredensial oleh AIGES, MCP allowlist, klasifikasi eksekusi; `FR-PLAT-06`, `FR-BOT-28`; `OD-16` ditutup).** v0.13 disetujui owner 18 Desember 2026 dan dikunci di baseline v1. v0.14 menerapkan keputusan owner dari seri diskusi 18 Desember 2026 (Lampiran C). v0.15 menerapkan perintah penyelarasan owner 20 Desember 2026: 16 ide fitur jadi requirement (`FR-DATA-12`–`14`, `FR-RESEARCH-23`, `FR-EVENT-09`, `FR-SAKSI-23`–`25`, `FR-RISK-22`–`25`, `FR-BOT-25`–`27`, `FR-UX-07`) dan penyempurnaan metodologi `SP-03`/Bab 12.4 (Lampiran D), dikunci sebagai baseline v2 (`RULES.md` Bab 9). v0.16: mencatat penutupan `OD-01` dengan keterbatasan berlabel (Bab 15.2 & 15.4) atas keputusan owner 20 Des 2026; tanpa requirement atau fitur baru. v0.19: keputusan owner K-20 sampai K-23 (acuan UI, order manual `FR-BOT-29`, satu tampilan untuk semua pengguna). v0.20: keputusan owner K-43 (`FR-DATA-09` wajib di P1, `OD-14` ditutup, `OD-06` ditutup untuk sumber kalender ekonomi). v0.21: keputusan owner K-44 (Full Database Digest tetap mencakup seluruh data; Market Data Digest tanpa `data_quality`/`availability` untuk pembanding kesamaan data pasar; definisi di ARCHITECTURE Bab 8.5/ADR-040). v0.22: keputusan owner K-48 (strategi awal P0-B S1–S9 dikunci sebagai hipotesis; `OD-17` ditutup untuk spesifikasi strategi, `OD-21` ditutup). v0.23: keputusan owner K-51 (penyesuaian kontrak `SAKSI-C01`, `SAKSI-C02`, `SAKSI-C09`, `SAKSI-C12`, dan `FR-EVENT-03` untuk waktu penilaian akun sesudah penutupan terkonfirmasi, pembatalan order saat `LOCKOUT` dengan pengecualian order manual `FR-BOT-29`, dan urutan pemrosesan timestamp sama). |
| Tanggal | 20 Desember 2026 (v0.13 disetujui 18 Desember 2026; v0.14 diselaraskan 18 Desember 2026; v0.15 diselaraskan 20 Desember 2026; v0.16 keputusan owner `OD-01` 20 Desember 2026; v0.17 keputusan owner K-1..K-6 20 Desember 2026; v0.18 keputusan owner K-16..K-18 24 Desember 2026; v0.19 keputusan owner K-20..K-23 24 Desember 2026; v0.20 keputusan owner K-43 26 Desember 2026; v0.21 keputusan owner K-44 26 Desember 2026; v0.22 keputusan owner K-48 27 Desember 2026; v0.23 keputusan owner K-51 28 Desember 2026) |
| Lisensi produk | Proprietary — distribusi binary (lihat `LICENSE`) |
| Otoritas | Source of truth produk. `ARCHITECTURE.md`, `roadmap/ROADMAP.md`, `roadmap/milestones/`, dan `design.md` diturunkan dari dokumen ini dan tidak boleh bertentangan dengannya. |

### Porsi dokumen

| Dokumen | Berisi | Tidak berisi |
|---|---|---|
| **PRD** (dokumen ini) | Masalah, visi, scope, fitur dan requirement, fase dan gerbang bukti, kriteria penerimaan, keputusan terbuka | Struktur crate/modul, skema data per field, status progres, jadwal |
| `ARCHITECTURE.md` | Modul, crate, kontrak teknis, tech stack, pipeline teknis, ADR | Requirement atau scope baru |
| `ROADMAP.md` + `milestones/` | Urutan pengerjaan, status aktual, evidence per milestone, traceability requirement ke pemilik implementasi | Requirement atau scope baru |
| `design.md` + `ui/reference/` | Kontrak visual UI; prototipe adalah source of truth tampilan (K-20) | Logika produk |
| `PRODUCT.md` | Ringkasan konteks produk untuk skill UI | Requirement baru |

Dokumen turunan **merujuk ID requirement** dari PRD (mis. `FR-DATA-01`, `SAKSI-C12`, `TP-07`), bukan menyalin isinya.

Riwayat perubahan dokumen dicatat oleh git. Alasan keputusan penting dicatat di Bab 15.4 dan di ADR (`ARCHITECTURE.md`).

---

## Daftar Isi

1. [Ringkasan Eksekutif](#1-ringkasan-eksekutif)
2. [Latar Belakang dan Masalah](#2-latar-belakang-dan-masalah)
3. [Visi, Misi, Tujuan, dan Ukuran Keberhasilan](#3-visi-misi-tujuan-dan-ukuran-keberhasilan)
4. [Pengguna dan Use Case](#4-pengguna-dan-use-case)
5. [Ruang Lingkup](#5-ruang-lingkup)
6. [Prinsip Produk](#6-prinsip-produk)
7. [Gambaran Solusi](#7-gambaran-solusi)
8. [Kebutuhan Fungsional](#8-kebutuhan-fungsional)
9. [Kebutuhan Non-Fungsional](#9-kebutuhan-non-fungsional)
10. [Kebutuhan Data](#10-kebutuhan-data)
11. [Integrasi dan Dependensi Eksternal](#11-integrasi-dan-dependensi-eksternal)
12. [Kriteria Penerimaan](#12-kriteria-penerimaan)
13. [Fase Produk dan Gerbang Bukti](#13-fase-produk-dan-gerbang-bukti)
14. [Risiko dan Mitigasi](#14-risiko-dan-mitigasi)
15. [Asumsi dan Keputusan Terbuka](#15-asumsi-dan-keputusan-terbuka)
16. [Glosarium](#16-glosarium)
- [Lampiran A. Peta Perubahan dari v0.12](#lampiran-a-peta-perubahan-dari-v012)
- [Lampiran B. Sumber Konsolidasi dan Kebijakan Warisan](#lampiran-b-sumber-konsolidasi-dan-kebijakan-warisan)
- [Lampiran C. Perubahan v0.14](#lampiran-c-perubahan-v014)
- [Lampiran D. Perubahan v0.15](#lampiran-d-perubahan-v015)

---

## 1. Ringkasan Eksekutif

**AIGES** adalah workspace analisis pasar dengan **research engine sebagai otak utama**, ditambah bot yang mengeksekusi transaksi secara terkontrol. Tujuannya mempermudah pekerjaan trader: analisis pasar yang presisi, terkontrol, dan lebih cepat daripada analisis manual, dengan menggabungkan technical chart, analisis data, fundamental, berita/peristiwa, dan sentimen dalam satu sistem untuk forex, saham global, dan crypto.

AIGES **bukan bot trading yang memaksa transaksi 24 jam.** Research engine bekerja terus mencari dan menilai peluang; bot trading hanya bekerja ketika ada momen yang didukung bukti. Diam adalah keputusan yang sah.

Cara kerjanya:

1. **Market Discovery** memilih pasar, instrumen, dan momen yang layak diteliti dari seluruh pasar yang datanya tersedia. Tidak ada pair atau pasar yang dikunci, karena kondisi terbaik pasar selalu berubah.
2. **Bot per-job** yang dikoordinasikan **Bot Engine Manager** mengerjakan tugasnya masing-masing: research per pasar (forex, saham, crypto), explore (data, berita, kalender, dan kondisi pasar terbaru), dan executor (entry, SL, TP, dan pemantauan posisi).
3. **Research Engine** menghasilkan kandidat sinyal beserta bukti pendukung dan penentang, atau ABSTAIN bila tidak ada setup yang layak.
4. **Event Gate** dan **Risk Engine** memegang hak veto di bawah **master rules** yang tidak dapat dilonggarkan bot. Lot dihitung dari persentase risiko, setelah fee, spread, dan komisi.
5. **SAKSI**, modul simulator dan evidence, menguji setiap sinyal terhadap harga sesudah sinyal dengan biaya realistis, tanpa modal, sehingga kualitas setiap strategi terukur.
6. **Eksekusi** mengikuti **level otomasi** yang dipilih pengguna, dari L0 (research saja) sampai L3 (auto-trade), hanya untuk versi strategi yang lolos gerbang bukti, melalui demo dan canary sebelum live.

AIGES tidak mengklaim dapat memprediksi pasar 100% dan tidak menjamin profit. Yang diperhitungkan lebih dulu adalah risiko dan biaya: rugi maksimum, fee, spread, dan komisi setiap provider. Pembedanya adalah integrasi: discovery lintas pasar, analisis taktis, audit sinyal sebelum modal tersentuh, rules berjenjang yang tidak dapat dinegosiasi bot, dan satu workspace yang dapat diaudit.

AIGES adalah perangkat lunak proprietary yang didistribusikan sebagai binary. Setiap pengguna menjalankan instalasinya sendiri; engine dan kredensial broker tetap di perangkat pengguna, dan server AIGES hanya menangani autentikasi dan lisensi (Bab 4.1).

Status implementasi dan progres setiap fase dicatat di `roadmap/ROADMAP.md`.

---

## 2. Latar Belakang dan Masalah

| ID | Masalah | Dampak |
|---|---|---|
| PB-01 | Sinyal trading umumnya dinilai dari klaim atau dari saldo setelah modal terpakai. Tidak ada catatan yang dapat diaudit tentang hasil sinyal seandainya diikuti, lengkap dengan biaya realistis. | Kualitas sinyal baru diketahui setelah uang hilang. |
| PB-02 | Aturan risiko tidak konsisten: ukuran posisi flat, batas rugi tidak tertulis, dan bot dapat melanggar batas yang seharusnya mutlak. | Satu kesalahan bot dapat menghabiskan modal. |
| PB-03 | Timing dan event diabaikan. Sistem yang memaksa sinyal sepanjang waktu masuk di jam sepi, saat spread lebar, dan di sekitar event berisiko tinggi. | Pattern apa pun gagal pada kondisi yang salah. |
| PB-04 | Kualitas engine tidak terukur per versi, pattern, regime, dan sesi. | Engine yang memburuk tetap memegang modal; perubahan strategi tidak dapat dibedakan dari keberuntungan. |
| PB-05 | Instrumen dan pasar yang layak selalu berubah. Mengunci satu pair membuat sistem melewatkan peluang di pasar lain atau memaksa sinyal di pasar yang sedang buruk. | Peluang hilang atau risiko dipaksakan. |
| PB-06 | Referensi yang ada (ForexEngine lama dan PEARL) tidak dapat diwarisi apa adanya: yang satu belum terverifikasi di kode dan belum terbukti profitable, yang lain produk proprietary dengan klaim yang belum diaudit serta praktik packaging/keamanan yang tidak boleh ditiru. | Membangun di atas klaim, bukan bukti. |
| PB-07 | Analisis manual yang mendalam lambat dan melelahkan: memantau banyak pasar, membaca chart, mengecek berita, serta menghitung lot dan biaya dilakukan berulang setiap hari. | Momen terlewat, atau keputusan diambil tergesa-gesa tanpa perhitungan lengkap. |

---

## 3. Visi, Misi, Tujuan, dan Ukuran Keberhasilan

### 3.1 Visi

Mempermudah pekerjaan trader dengan analisis pasar yang presisi, terkontrol, dan lebih cepat daripada analisis manual, serta hanya bertransaksi ketika bukti mendukung, dan diam ketika tidak.

### 3.2 Misi

- Menemukan peluang dari pasar mana pun yang datanya layak, tanpa mengunci instrumen.
- Membuktikan kualitas setiap sinyal secara jujur sebelum modal disentuh.
- Menegakkan risiko secara matematis dan tidak dapat ditawar oleh bot.
- Membuka eksekusi otomatis bertahap hanya untuk strategi yang lolos gerbang bukti.
- Memberi setiap pengguna, dari pemula sampai master trader, kendali atas seberapa jauh bot bekerja sendiri.

### 3.3 Tujuan produk

| ID | Tujuan |
|---|---|
| G-01 | Bukti sebelum modal: setiap versi engine dinilai SAKSI dengan biaya realistis sebelum alokasi modal dipertimbangkan. |
| G-02 | Analisis universal: Discovery dan bot per-job mencakup forex, saham global, dan crypto dengan prioritas beralasan. |
| G-03 | Risiko terkendali: master rules, Event Gate, dan Risk Engine tidak pernah dilewati modul, bot, UI, atau AI. Order manual pengguna tetap dinilai gerbang yang sama, tetapi pelanggaran batas risiko hanya menjadi peringatan (`FR-BOT-29`). |
| G-04 | Eksekusi terkontrol: order nyata dari bot hanya sesuai level otomasi pengguna, melalui token otorisasi Risk, setelah promosi demo → canary → live. Order manual mengikuti `FR-BOT-29`. |
| G-05 | Efisiensi trader: pekerjaan analisis berulang (memindai pasar, membaca chart, menghitung lot dan biaya) dikerjakan engine, dan setiap hasil dapat dijelaskan dan diperiksa. |

### 3.4 Ukuran keberhasilan

Keberhasilan tahap awal diukur dari **kualitas bukti**, bukan janji profit. Profitabilitas harus dibuktikan data.

| ID | Metrik | Definisi | Target tahap bukti pertama |
|---|---|---|---|
| KPI-01 | Kelengkapan metadata sinyal | Persentase sinyal (termasuk ABSTAIN) dengan `signal_id`, timestamp, versi engine, jenis keputusan, dan snapshot bukti; field kandidat terisi untuk `SIGNAL_CANDIDATE`, `null`/`not_applicable` beralasan untuk ABSTAIN (`FR-RESEARCH-07`) | 100% |
| KPI-02 | Rekonstruksi hasil SAKSI | Persentase sinyal selesai yang hasilnya (TP/SL/timeout/invalidated) dapat direkonstruksi dari rekaman harga dan metadata | 100% |
| KPI-03 | Expectancy terukur | Expectancy dalam R setelah spread, komisi, swap, dan slippage per instrumen, versi engine, pattern, regime, dan sesi | Terlaporkan untuk setiap versi engine; tidak ada target nilai yang dijanjikan |
| KPI-04 | Kepatuhan master rules | Jumlah pelanggaran batas alokasi, risiko per trade, RR, dan batas rugi harian dalam simulasi | 0 |
| KPI-05 | Kepatuhan Event Gate | Jumlah sinyal eksekutabel yang terbit saat `LOCKOUT` | 0 |
| KPI-06 | Integritas data | Persentase record harga/sinyal dengan identitas sumber, instrumen, sesi, dan timestamp lengkap; record cacat dikarantina | 100% teridentifikasi atau terkarantina |
| KPI-07 | Auditabilitas keputusan | Persentase keputusan yang dapat direkonstruksi hanya dari evidence ledger | 100% |

---

## 4. Pengguna dan Use Case

### 4.1 Model produk

- AIGES adalah perangkat lunak **proprietary** yang didistribusikan sebagai **binary** kepada banyak pengguna berlisensi. Kode sumber tidak didistribusikan.
- **Satu operator per instalasi.** Engine, data, ledger, dan kredensial broker milik pengguna berada di perangkat atau server milik pengguna.
- **Server AIGES (VPS) hanya untuk autentikasi dan lisensi.** Server tidak menyimpan API key broker dan tidak mengeksekusi transaksi atas nama pengguna.

### 4.2 Persona

| Persona | Kondisi dan kebutuhan | Yang diberikan AIGES |
|---|---|---|
| **Master Trader** | Sudah bisa analisis manual, tetapi lambat dan hanya sanggup memantau sedikit pasar; ingin tahu apakah strateginya benar-benar bagus setelah biaya. | Discovery lintas pasar; mode per tahap yang dapat ditinjau dan dikoreksi; rekam jejak strategi setelah biaya; strategi buatan sendiri yang diuji SAKSI; kalkulasi lot, biaya, dan net RR otomatis; master rules untuk banyak akun; journal lengkap. |
| **Beginner Trader** | Belum bisa membaca chart dan data pasar; ingin bot yang bekerja sendiri tanpa pusing. | Mode full-auto dengan preset rules konservatif; penjelasan sederhana kenapa sinyal muncul atau sistem diam; risk preview; demo/paper sebagai awal; laporan harian. |

### 4.3 Value proposition

- **Untuk Master Trader:** analisis yang biasanya dikerjakan manual berjam-jam dikerjakan engine lintas forex, saham, dan crypto. AIGES memberi tahu saat setup sesuai kriteria muncul, menampilkan rekam jejak strategi setelah biaya (bukan winrate klaim), menghitung lot sesuai risiko, menjaga disiplin lewat master rules di banyak akun, dan mencatat setiap keputusan. Setiap tahap dapat dikoreksi, dan SAKSI mengukur apakah koreksi itu menambah nilai.
- **Untuk Beginner Trader:** tidak perlu bisa membaca chart. AIGES menjelaskan kenapa sinyal muncul atau kenapa sistem memilih diam, dalam bahasa sederhana, dan menampilkan risiko sebelum apa pun dijalankan. Bot dapat berjalan full-auto, tetapi mulai dari demo, hanya dengan strategi yang lolos uji, di dalam batas rugi yang diset, dan setelah pengguna sendiri mengaktifkannya.
- **Untuk keduanya:** tidak ada jaminan profit. Yang dijamin adalah setiap keputusan terkendali, dihitung setelah biaya, dan dapat diperiksa.

### 4.4 Use case

| ID | Use case |
|---|---|
| UC-01 | Melihat hasil Market Discovery dan alasan sebuah instrumen forex, saham, atau crypto diprioritaskan atau tidak. |
| UC-02 | Menjalankan research dan melihat alasan Research Signal atau ABSTAIN, beserta bukti pendukung dan penentang. |
| UC-03 | Mengikuti hasil sinyal di SAKSI tanpa entry nyata. |
| UC-04 | Menilai kualitas strategi dari bukti statistik setelah biaya, bukan dari klaim winrate. |
| UC-05 | Mengatur master rules dan melihat alasan Risk Engine atau Event Gate menolak atau mengurangi kandidat. |
| UC-06 | Mengelola bot per-job: start, stop, membatasi cakupan, dan melihat status/heartbeat. |
| UC-07 | Setelah gerbang promosi lolos: mengelola provider, akun, Trade Proposal, dan eksekusi demo → canary → live. |
| UC-08 | (Full-auto) Mengaktifkan bot lewat setup terpandu, lalu membaca laporan harian tentang apa yang dilakukan bot dan alasannya. |
| UC-09 | (Per tahap) Meninjau dan mengoreksi hasil Discovery, analisis, sinyal, atau Trade Proposal sebelum eksekusi, lalu membandingkan hasil engine dengan hasil koreksinya di SAKSI. |
| UC-10 | Membaca Signal Card per akun: provider, akun, pair, entry, SL/TP, lot, biaya, net RR, dan sisa budget harian. |

---

## 5. Ruang Lingkup

### 5.1 Dalam scope

- **Cakupan pasar universal (keputusan owner):** forex, saham global tanpa batasan negara/bursa, dan crypto. Tidak ada pair, saham, bursa, negara, atau aset crypto yang dikunci. IDX hanya salah satu bursa; EURUSD, GBPUSD, USDJPY, dan XAUUSD hanya sampel validasi yang sudah dikerjakan.
- **Prioritas bukan pengabaian:** urutan pekerjaan ditentukan oleh ketersediaan pasar, alasan penelitian, kualitas data, biaya, peristiwa, kesiapan adapter, dan sumber daya. Pasar yang tidak diprioritaskan tetap dalam cakupan dan dicatat alasannya.
- **Market Discovery** sebagai fondasi pemilihan instrumen dan momen.
- **Bot Engine Manager dan bot per-job** di atas layanan bersama.
- **Ketersediaan pasar:** pasar buka, tutup, libur, data bermasalah, dan baru dibuka mengubah jenis pekerjaan; crypto dipantau 24/7 sesuai venue.
- **Research Engine, Event Gate, Risk Engine, SAKSI, evidence ledger, evaluasi statistik.**
- **Kalender dan berita** relevan per pasar/instrumen; berita sebagai metadata konteks, sentimen sebagai hipotesis yang diuji.
- **Eksekusi** sebagai tahap akhir setelah gerbang bukti (Bab 13), mengikuti **level otomasi L0–L3** per akun dan cara pakai per tahap atau full-auto (Bab 7.9–7.10).
- **Model distribusi:** proprietary, binary, satu operator per instalasi, server lisensi (Bab 4.1).
- **Platform:** engine headless 24/7 di Windows/Linux (desktop atau server milik pengguna); UI client untuk Windows, Linux, dan Android (Bab 7.11).
- **Provider eksekusi pertama: Exness Trader API**; MT4/MT5 lewat bridge terminal, Finex, dan OANDA menyusul (`FR-BOT-22`).

### 5.2 Peta kapabilitas ke fase

| Kapabilitas | Status | Fase |
|---|---|---|
| Registry instrumen universal, Historical Market Repository, Price Recorder | Confirmed | P0-A |
| Market Discovery dan Top Mover sebagai input prioritas | Confirmed | P0-B |
| Bot Engine Manager, bot per-job, layanan bersama | Confirmed | Fondasi kontrak P0; otomasi lengkap P1 |
| Lima lapisan Research Engine | Proposed Design | Struktur research; hipotesis per pasar/instrumen |
| Market Profile per listing/kontrak | Proposed Design | Metadata berversi; bukan skor kelayakan |
| Research Signal dan keputusan Research/Risk/Event | Confirmed | P0-B |
| `CandidateLifecycle` | Confirmed | P1.2 |
| SAKSI (Shadow Evaluation) | Confirmed | P0-C |
| Signal Intelligence Scorecard | Proposed Design | Tampilan evidence; wajib sampel, periode, biaya, ketidakpastian |
| Strategy Health Monitor | Proposed Design | P1; terikat drift, karantina, promosi |
| Cross-Market Intelligence | Confirmed sebagai konteks | Penggunaan sebagai syarat sinyal tetap hipotesis teruji |
| Portfolio simulation minimum | Confirmed | P0-C |
| Portfolio Risk Aggregator lintas akun/provider | Deferred | P1/P2 |
| Trade Proposal hipotetis | Confirmed | P0 jalur mendalam, tanpa akun/order |
| Trade Proposal per akun dan Execution Order | Deferred | P2 |
| Workspace: chart sebagai pusat, dengan Bots, Signals, SAKSI, Events, dan Risk (K-20) | Confirmed | Mengikuti prototipe di `ui/reference/`; framework frontend belum final (`OD-07`) |
| Dua cara pakai dalam satu tampilan: per tahap dan full-auto (K-22) | Confirmed | Per tahap P1; full-auto P2 |
| Order manual oleh pengguna (K-21) | Confirmed | Tiket dan peringatan P1, tanpa order nyata; pengiriman ke broker P2 |
| Level otomasi L0–L3 | Confirmed | L0–L1 P1; L2–L3 P2 |
| Signal Card | Confirmed | Data P0-B; tampilan P1 |
| Strategy library dan Strategy Builder | Confirmed | 1–2 strategi awal P0-B; library dan builder P1 |
| Engine headless dan UI client lokal/jarak jauh | Confirmed | Engine P0-A; API dan UI P1 |
| Server lisensi dan rilis binary bertanda tangan | Confirmed | P2, sebelum distribusi |
| Adapter Exness Trader API | Confirmed | Kapabilitas data diperiksa P0-A; eksekusi P2 |
| Fitur pembeda (Bab 7.12): rekam jejak terverifikasi, cermin trader, nilai dari diam, strategy–market router, edge per provider dan rapor eksekusi, mode belajar, peluang akun bertahan | Confirmed | P1/P2; tidak menambah beban P0 |

### 5.3 Di luar scope (non-goals)

- Bukan bot yang memaksa transaksi sepanjang waktu.
- Tidak menjanjikan atau menjamin profit.
- Bukan layanan yang menjalankan trading pengguna di server AIGES; server tidak menyimpan kredensial broker.
- Bukan proyek open source; kode sumber tidak didistribusikan.
- Bukan kelanjutan repo ForexEngine lama; status dan label proyek lama bukan milestone AIGES.
- Bukan salinan PEARL: kode, profile, parameter, dan aset proprietary PEARL tidak disalin; konsep yang diambil dibangun ulang secara orisinal.
- Tidak mengunci AIGES ke pair, negara, bursa, atau kelas pasar tertentu.
- Aturan/endpoint prop firm (FE-50, PE-42 Reject).
- Dynamic Kelly sebagai otoritas sizing (PE-17 Reject) dan reinforcement learning (PE-16 Reject).
- Mengarang data ketika provider gagal; kegagalan data menghasilkan status eksplisit dan NO_TRADE/ABSTAIN.
- Menganggap semua instrumen berkarakter sama; setiap instrumen/venue punya Market Profile, kalender, sesi, likuiditas, dan model biaya sendiri.
- Eksekusi live oleh bot sebelum gerbang bukti Bab 12 dan Bab 13 lolos. Order manual ke akun live mengikuti `FR-BOT-29`.
- Jumlah engine atau profile sebagai ukuran kualitas (PE-06, PE-51 Reject).

---

## 6. Prinsip Produk

1. **Research-first, risk-first, evidence-driven** (FE-01). Riset mencari peluang, Risk Engine memegang veto, eksekusi hanya menjalankan otorisasi.
2. **HOLD/ABSTAIN adalah keputusan sah** (FE-02) dan ikut dinilai SAKSI.
3. **Pemisahan otoritas Research / Risk / Execution** (FE-03). Sinyal bukan perintah order.
4. **Risk Engine berhak veto** (FE-04) di bawah master rules pengguna.
5. **Momentum dan timing di atas frekuensi.** Research engine bekerja terus; bot trading hanya bekerja saat ada momen yang didukung bukti. Diam di jam dan kondisi yang salah adalah perilaku yang benar.
6. **Master rules tidak dapat dinegosiasi bot.** Rules per bot berada di bawah master rules dan hanya boleh memperketat.
7. **Bukti sebelum modal.** Versi engine membuktikan kualitasnya di SAKSI sebelum alokasi modal dipertimbangkan.
8. **Satu operator per instalasi** (FE-52, Adapt). Setiap instalasi dikendalikan satu operator; cakupan universal tetap dapat diaudit melalui prioritas, registry, dan bukti per adapter.
9. **Prioritas bukan pengabaian.** Pasar yang tidak diprioritaskan atau sedang tutup tetap ditangani dengan jenis pekerjaan yang sesuai.
10. **Discovery bukan sinyal.** Instrumen yang bergerak belum tentu layak diteliti, dan instrumen yang layak diteliti belum tentu punya peluang atau layak ditransaksikan.

---

## 7. Gambaran Solusi

Bab ini menjelaskan konsep produk. Rincian modul, crate, dan kontrak teknis berada di `ARCHITECTURE.md`.

### 7.1 Alur kerja sistem

Satu-satunya alur kanonis AIGES:

```text
Registry instrumen/listing/venue + Market Profile
  -> Data provider / Price Recorder
  -> Raw -> validasi/karantina -> normalized -> derived
  -> Availability pasar/venue + kualitas data
  -> Market Discovery: prioritas penelitian beralasan
  -> Research Report
  -> ResearchDecision: ResearchSignal atau ABSTAIN
  -> EventDecision + RiskDecision
  -> Trade Proposal hipotetis (P0, tanpa akun/order)
  -> SAKSI + Evidence Ledger
  -> Evaluasi statistik dan promosi tahap
  -> [Tahap eksekusi] Trade Proposal per provider/akun
  -> [Tahap eksekusi] Execution Order -> rekonsiliasi -> outcome feedback
```

- Urutan di atas adalah hubungan logis, bukan kewajiban semua komponen tersedia di P0.
- Discovery menghasilkan prioritas, bukan sinyal. Research menghasilkan kandidat atau ABSTAIN. Event/Risk menilai kandidat tanpa mengubah identitas Research. SAKSI menilai kandidat yang lolos maupun yang ditolak (counterfactual).
- Bot Engine Manager mengoordinasikan job di sepanjang alur ini, tetapi bukan tahap logika Research dan tidak mengubah keputusan Event/Risk.
- Pasar tutup mengubah jenis job, tidak memutus alur evidence.

### 7.2 Tiga keputusan terpisah

Tiga keputusan wajib dipisah dan tidak boleh dilebur menjadi satu skor:

| Keputusan | Menjawab | Pemilik |
|---|---|---|
| Pemilihan instrumen | Apa yang layak diteliti sekarang? | Market Discovery |
| Pemilihan peluang | Apakah ada kandidat yang memenuhi hipotesis? | Research Engine |
| Keputusan transaksi | Bolehkah kandidat diteruskan? | Event Gate + Risk Engine |

Prioritas penelitian bukan peringkat keamanan, peluang, atau keuntungan.

### 7.3 Objek dan nilai keputusan

**Tiga objek keputusan:**

| Objek | Isi | Terikat akun? | Fase |
|---|---|---|---|
| **Research Signal** | Instrumen, arah atau ABSTAIN, entry model/zone, invalidasi, SL/TP bila berkandidat, expiry, versi metode, snapshot bukti | Tidak | P0 |
| **Trade Proposal** | Equity, allocation cap, risk budget, biaya provider, ukuran posisi, margin, verdict Risk. Satu Research Signal dapat menghasilkan proposal atau penolakan berbeda per akun. | Ya (hipotetis di P0) | P0 hipotetis; P2 per akun |
| **Execution Order** | Idempotency key, token otorisasi, status ack/fill/reject/unknown, rekonsiliasi | Ya | P2 |

**Nilai keputusan kanonis (ADR-025):**

| Keputusan | Nilai | Catatan |
|---|---|---|
| `ResearchDecision` | `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA` | Field kandidat pada ABSTAIN bernilai `null`/`not_applicable` beralasan, tanpa nilai sintetis. |
| `RiskDecision` | `ALLOW`, `REDUCE`, `REJECT`, `HALT` | Tier 1 Research Risk Screening dan Tier 2 Portfolio Risk Control (Bab 7.8). |
| `EventDecision` | `CLEAR`, `WARNING`, `LOCKOUT` | Dinilai menurut profil pasar/venue; sumber yang tidak tersedia tidak otomatis `LOCKOUT`. |

Kandidat yang ditolak Risk (`REJECT`/`HALT`) atau terkena Event `LOCKOUT` tetap tercatat sebagai `SIGNAL_CANDIDATE` agar dapat dinilai counterfactual oleh SAKSI. Istilah lama `ABSTAIN_WITH_CANDIDATE` bukan nilai aktif; ia dipetakan menjadi `SIGNAL_CANDIDATE` + `RiskDecision` `REJECT`/`HALT` atau `EventDecision` `LOCKOUT`.

**`CandidateLifecycle` (P1.2, terpisah dari tiga keputusan):**

```text
WATCHLIST -> CANDIDATE -> CONFIRMED -> ARMED -> ACTIVE -> WEAKENED -> INVALIDATED / EXPIRED / CLOSED
```

- Pemetaan istilah konsep: `QUALIFIED` → `CONFIRMED`; `TRIGGERED` adalah peristiwa transisi menuju `ACTIVE`, bukan status; `CANCELLED` → `CLOSED` dengan `close_reason=CANCELLED`.
- Lifecycle hanya status kandidat. Research, Risk, dan Event tetap menyimpan identitas, waktu, dan riwayat keputusannya sendiri.
- `CLOSED` sendiri tidak membuktikan posisi nyata tertutup; penutupan simulasi dan posisi nyata dibedakan lewat konteks dan evidence.

### 7.4 Bot Engine Manager dan bot per-job

Bot Engine Manager adalah pengatur pekerjaan. Ia membedakan **cakupan pasar** (forex, saham, crypto), **ketersediaan pasar**, **kualitas data**, dan **prioritas pekerjaan**. Prioritas mengubah urutan dan jenis job, bukan mengabaikan pasar.

| Tim / peran | Tanggung jawab | Batas |
|---|---|---|
| Tim forex | Discovery dan research pasar mata uang | Memakai layanan bersama |
| Tim saham | Discovery dan research saham lintas bursa; IDX salah satu contoh | Profil dan kalender per bursa wajib |
| Tim crypto | Discovery dan research crypto 24/7 bila venue/data layak | Kesiapan venue, likuiditas, fee, dan data wajib |
| Scanner/Discovery (*explore*) | Prioritas dan non-prioritas instrumen beralasan; mencari data dan kondisi pasar terbaru | Bukan sinyal, bukan pemicu entry |
| Technical | Harga, struktur, timeframe, fitur | Indikator adalah pengukuran, bukan voting |
| Fundamental | Fundamental makro/perusahaan/token/venue | Klaim membawa sumber, waktu, ketidakpastian |
| News/Event (*explore*) | Berita, kalender, referensi kondisi pasar, konteks peristiwa | Sentimen butuh bukti out-of-sample |
| Sentiment | Positioning/sentimen bila data valid | Hipotesis sampai terbukti |
| Evaluator | Menggabungkan forecast dengan rumus tertulis (Bab 7.6); daftar bukti pendukung/penentang hanya penjelasan | Tidak melewati Event/Risk |
| Executor | Entry, SL, TP, trailing, dan pemantauan posisi dari Trade Proposal terotorisasi | Hanya pada tahap eksekusi, sesuai level otomasi |

- Layanan bersama dipakai semua tim agar tidak diduplikasi: registry dan Market Profile, data dan recording, kalender/berita, evidence, SAKSI, statistik, Event Gate, Risk Engine.
- Peran dapat berupa peran logis, worker bersama, atau proses terpisah sesuai beban; jumlah proses bukan tujuan.
- Saat pasar tutup atau libur, tim beralih ke evaluasi historis, review berita/kalender, pekerjaan kualitas data, dan persiapan sesi berikutnya. Saat pasar dibuka kembali, pemeriksaan gap/spread/data dilakukan sebelum research peluang dilanjutkan.
- Manager boleh meminta pemeriksaan ulang dan menggabungkan laporan, tetapi tidak mengubah kesimpulan diam-diam, tidak memaksa sinyal, tidak melonggarkan master rules, dan tidak melewati Event/Risk.
**Tiga kelompok peran (keputusan owner 18 Des 2026):**

| Kelompok | Anggota | Sifat |
|---|---|---|
| Worker | Discovery/Explore, Research (strategi × instrumen), Executor (P2) | Pekerja tunggal; dijalankan controller atau langsung oleh pengguna dengan kontrak input/output yang sama (`FR-BOT-02`) |
| Layanan bersama | Event Gate, Risk Engine, SAKSI, Recorder | Bukan bot dan tidak dapat dilewati. Event Gate dan Risk sinkron di jalur menuju Trade Proposal; SAKSI asinkron sesudah sinyal terbit; Recorder berjalan terus |
| Controller | Satu, dipakai per tahap atau full-auto (Bab 7.9) | Mengatur urutan, retry, timeout, pembatalan, dan status; tidak mengubah hasil worker, tidak memaksa sinyal, tidak melonggarkan Event/Risk, tidak mengirim order |

- Setiap hasil worker mencatat provenance: pemanggil (controller dan modenya, atau pengguna), konfigurasi, versi strategi/engine/Market Profile, versi dan sumber data, serta Scope Configuration yang berlaku.
- Research Engine tidak menunggu SAKSI untuk menerbitkan sinyal. Hasil SAKSI memengaruhi alur hanya lewat status promosi strategi, bukan per sinyal.
- Independensi worker bukan independensi dari aturan sistem: setiap jalur menuju eksekusi melewati Event Gate, Risk Engine, dan token otorisasi, siapa pun yang memulainya.
- P0 hanya membutuhkan fondasi job: identitas job, kontrak job/report, status, penjadwalan dasar, idempotency, retry terbatas, timeout, pembatalan, heartbeat, dan pencatatan hasil. Orkestrasi multi-agent yang kompleks adalah pendalaman P1.

### 7.5 Market Discovery

- Memindai registry universal yang datanya tersedia dan layak diteliti.
- Menghasilkan prioritas penelitian berdasarkan alasan eksplisit: ketersediaan pasar, perubahan/struktur, titik keputusan, peristiwa, kualitas data, biaya/spread, likuiditas, kesiapan adapter, dan sumber daya.
- Gerakan harga terbesar saja tidak cukup menjadi alasan. **Top Mover** adalah salah satu input, bukan pemicu entry dan bukan satu-satunya alasan.
- Instrumen yang tidak diprioritaskan tetap dicatat beserta alasannya.
- Discovery dievaluasi berkala terhadap non-prioritas dan terhadap bias mengejar harga yang sudah bergerak.

### 7.6 Research Engine lima lapisan (Proposed Design)

1. **Market Regime** — trending/ranging, volatilitas, risk-on/risk-off, momentum, kondisi abnormal.
2. **Market Structure** — swing, support/resistance, breakout/retest, supply/demand, area likuiditas.
3. **Technical & Momentum** — fitur seperti MA, RSI, MACD, ATR, volume, VWAP, divergence, hanya sebagai bukti untuk hipotesis terspesifikasi.
4. **Context & Event** — kalender relevan, ketersediaan pasar, hubungan lintas pasar, spread/biaya, likuiditas, karakter provider, corporate action/suspensi/indeks bila relevan.
5. **Setup & Decision** — kandidat setup, entry zone, invalidasi, target/stop, estimasi biaya, dan keputusan LONG/SHORT/WAIT/ABSTAIN.

**Prinsip penggabungan bukti (keputusan owner 18 Des 2026):**

- **Sumber bukan strategi.** Chart, kalender, sentimen, berita, dan sumber eksternal adalah input dengan peran berbeda. Strategi adalah hipotesis spesifik yang dapat diuji (*Price-Based Strategy Hypothesis*); kandidat utamanya trend following/time-series momentum dan carry (`FR-RESEARCH-05`, `OD-17`).
- **Peran sumber:**

| Sumber | Peran | Bentuk output |
|---|---|---|
| Hipotesis strategi harga | Penghasil tesis transaksi | Forecast |
| Kalender ekonomi | Gerbang risiko (Event Gate) | Gerbang |
| Fakta terverifikasi (suspensi, corporate action, status perdagangan) | Gerbang invalidasi | Gerbang |
| Berita, sentimen, sumber eksternal | Kandidat | Forecast atau gerbang, setelah lolos uji (`FR-RESEARCH-15`) |
| Regime | Pengatur ukuran posisi | Pengali ukuran, bukan pemicu entry |

- **Kontrak output:** setiap sumber menghasilkan *forecast* numerik terdefinisi atau *gerbang* deterministik `PASS`/`REDUCE`/`BLOCK` (`FR-RESEARCH-21`). Label Support/Conflict/Unknown bukan mekanisme keputusan.
- **Konflik diselesaikan dengan rumus,** tanpa voting dan tanpa diskresi per kasus: forecast antar-keluarga dijumlah berbobot; ABSTAIN bila forecast bersih di bawah ambang yang diuji; gerbang diterapkan sesudah forecast bersih dan tidak ikut dijumlah.
- **Satu keluarga, satu suara.** Sinyal yang mengukur fenomena sama (mis. EWMAC dan momentum return; RSI, Stochastic, CCI) dihitung satu suara.
- **Bobot default sama rata**, tanpa bobot per regime di awal. Penyimpangan hanya dengan bukti out-of-sample setelah biaya dan dicatat sebagai trial baru.
- **Kualitas data dipisahkan dari nilai prediktif.** Reliability dan freshness adalah gerbang kualitas data; nilai prediktif diukur out-of-sample. Invalidasi hanya dari fakta terverifikasi.
- **Gerbang juga hipotesis.** Manfaat gerbang diuji lewat counterfactual kandidat yang diblokir (`FR-SAKSI-05`).
- **Tujuan engine adalah expectancy setelah biaya,** bukan win rate.
- **Model A sebagai awal, Model C sebagai jalur promosi.** Hipotesis strategi harga menjadi penghasil tesis; sumber lain menjadi gerbang, invalidasi, atau kandidat forecast. Sumber mana pun boleh menjadi strategi mandiri di strategy library bila lolos gerbang yang sama (SAKSI, multiple testing, biaya, benchmark nol `SP-03`). Model "setiap sumber menghasilkan tesis sendiri sejak awal" ditolak.

Research Engine tidak disederhanakan menjadi kumpulan indikator. Indikator yang mengukur fenomena yang sama tidak dihitung sebagai bukti independen, dan pattern tetap wajib memenuhi `FR-RESEARCH-05`. Confidence yang belum terkalibrasi bukan probabilitas menang.

**Strategy library.** Engine mendukung banyak strategi. Setiap strategi adalah hipotesis berversi yang diuji dan dinilai sendiri-sendiri oleh SAKSI per pasar, instrumen, dan regime, lalu naik status (research → shadow → demo → live) hanya lewat bukti. Pengembangannya bertahap:

| Tahap | Isi | Fungsi |
|---|---|---|
| P0-B | 1–2 strategi awal | Membuktikan seluruh jalur pengujian (data → sinyal → SAKSI → statistik) bekerja jujur |
| P1 | Keluarga strategi lain dari `FR-RESEARCH-05` | Memperluas library di atas jalur yang sudah terbukti |
| P1 | Strategy Builder (strategi buatan master trader) | Strategi pengguna diuji dengan kontrak yang sama |

Setiap strategi dan varian yang diuji dicatat di trial registry, karena makin banyak strategi yang dicoba, makin besar peluang satu strategi tampak bagus secara kebetulan (`SP-03`). *Strategi awal* berbeda dari *baseline pembanding* di `SP-03`, yaitu strategi sederhana yang dipakai sebagai patokan.

### 7.7 SAKSI — simulator dan evidence

SAKSI merekam harga berinterval, mengikuti hidup setiap sinyal bermetadata, dan menilai hasilnya dari pergerakan harga sesudah sinyal, tanpa entry nyata dan tanpa mempertaruhkan modal. SAKSI adalah hakim kualitas sinyal: versi engine harus membuktikan dirinya di SAKSI sebelum menyentuh modal.

- SAKSI independen dari Research Engine: ia tidak membaca logika, parameter, atau state internal Research, hanya sinyal yang sudah terbit dan event exit-nya.
- Penilaian entry, SL, TP, dan trailing berbasis quote/tick bid/ask (long entry di ask, keluar di bid; short sebaliknya). Interval bar hanya untuk tampilan dan riset, bukan untuk memutuskan level tersentuh; pada data bar-only berlaku kebijakan konservatif `SAKSI-C03`.
- Asumsi biaya, latency, slippage, dan kebijakan fill adalah milik SAKSI, bukan milik sinyal.
- Kebenaran SAKSI dibuktikan dulu dengan suite uji sintetis yang expected result-nya diturunkan matematis dari konstruksi skenario (`FR-SAKSI-22`).
- Menilai seluruh sinyal, termasuk ABSTAIN (sebagai frekuensi/konteks) dan kandidat yang ditolak Event/Risk (counterfactual).
- Kandidat yang lolos dinilai dalam dua kohor terisolasi: **Primary Signal Quality** (tanpa batas portfolio) dan **Primary Portfolio-Constrained** (dengan Tier 2).
- Kontrak simulasinya konservatif: asumsi fill tidak boleh optimistis dan setiap ambiguitas diselesaikan secara konservatif (Bab 8.6.1).
- **Signal Intelligence Scorecard** (Proposed Design) menampilkan win rate, net expectancy, profit factor, maximum drawdown, MFE/MAE, konversi sinyal ke entry, expiration/unfilled rate, performa per regime/instrumen/timeframe, jumlah sampel, periode, versi engine, model biaya, proporsi ambigu, dan ketidakpastian. Confidence tidak ditampilkan sebagai probabilitas tanpa kalibrasi.
- **Strategy Health Monitor** (Proposed Design, P1) memakai status `HEALTHY`, `DEGRADING`, `SUSPENDED`, `REVALIDATION_REQUIRED`, dengan transisi terikat drift monitor, karantina, dan kontrak promosi. Satu periode buruk tidak otomatis mengubah status atau aturan.
- **Signal Quality Registry** mencatat performa per (strategi × timeframe × pasar/instrumen × regime) dan tidak menerbitkan rating bila sampel belum cukup.

### 7.8 Master rules dan kendali risiko

Master rules adalah kontrak matematis yang independen dari Research Engine. Hierarki: **Master Rules > Asset/Account Rules > Bot Rules**. Bot boleh memperketat batas, tidak pernah melonggarkan.

Kendali risiko dua tingkat:

| Tingkat | Fungsi | Fase |
|---|---|---|
| Tier 1 — Research Risk Screening | Kelayakan kandidat, risk budget, `planned_risk`, `stressed_risk`, estimasi biaya, net TP dan net RR setelah biaya | P0-B |
| Tier 2 — Portfolio Risk Control | Posisi simultan, alokasi modal, exposure, korelasi, daily loss soft/hard stop, batas portfolio | P0-C (minimum di SAKSI); P2 lintas akun/provider |

Tier 1 tidak menggantikan Tier 2. Definisi parameter risiko dan rumus sizing ada di Bab 8.5.

Semua lapisan rules ditegakkan oleh Risk Engine, bukan di dalam setiap bot. Rules efektif adalah irisan paling ketat. Untuk order manual pengguna, pelanggaran batas rules menjadi peringatan, bukan penolakan (`FR-BOT-29`). **Scope Configuration** (instrumen, watchlist, kelas pasar, dan strategi yang diteliti) terpisah dari rules: cakupan menentukan apa yang diteliti, tidak mengubah batas risiko.

Struktur awal Asset/Account Rules dan Bot Rules (field final `OD-23`):

| Asset/Account Rules | Bot Rules (hanya memperketat) |
|---|---|
| Instrumen yang layak diperdagangkan akun | — (cakupan riset bot adalah Scope Configuration) |
| Risiko maksimum per trade | Risiko maksimum per trade |
| Risiko gabungan maksimum (`FR-RISK-16`) | Risiko gabungan maksimum |
| Leverage efektif maksimum dan exposure maksimum: gross, per instrumen, per mata uang, per kelas aset (`FR-RISK-17`) | Leverage efektif dan exposure maksimum |
| Batas cluster mata uang/kelas aset (`FR-RISK-20`) | Batas cluster khusus strategi |
| Batas margin terpakai | Batas margin tambahan |
| Net RR minimum | Net RR minimum |
| Sesi perdagangan yang diizinkan | Sesi perdagangan yang diizinkan |
| Batasan gap/stres (`FR-RISK-19`) | Batasan stres tambahan |

### 7.9 Cara pakai: per tahap dan full-auto

**UI tidak membedakan siapa pemula dan siapa master** (keputusan owner K-22). Semua pengguna melihat tampilan, data, dan evidence yang sama. Yang berbeda hanya cara memakainya, dan keduanya boleh dipakai bersamaan (`FR-BOT-21`).

| Aspek | Per tahap | Full-auto |
|---|---|---|
| Cara kerja | Meninjau, menyetujui, atau mengoreksi setiap tahap: Discovery, analisis, sinyal (`FR-UX-04`), lalu membuka posisi sendiri (`FR-BOT-29`) | Cukup jalankan bot; engine mengerjakan Discovery sampai eksekusi di dalam rules (`FR-UX-03`) |
| Yang membuka posisi | Pengguna | Bot, sesuai level otomasi (Bab 7.10) |
| Pelanggaran batas risiko atau `LOCKOUT` | Peringatan yang jelas; pengguna memutuskan | Ditolak. Tidak ada pengecualian |
| Kill switch aktif | Tidak ada posisi baru; menutup posisi tetap boleh | Tidak ada posisi baru |
| Awal pemakaian | Sesuai pilihan pengguna | Demo/paper; auto-trade live hanya setelah syarat `FR-UX-03` terpenuhi |

Larangan untuk keduanya: mengubah kesimpulan Research diam-diam, melonggarkan master rules, dan menyembunyikan risiko, ketidakpastian, atau status evidence. Persona Bab 4.2 tetap menjelaskan kebutuhan pengguna, bukan mode tampilan.

**Koreksi oleh pengguna** dicatat sebagai keputusan manusia terpisah beserta alasannya; output engine tidak ditimpa. SAKSI menilai hasil engine dan hasil koreksi secara terpisah, sehingga terlihat apakah koreksi menambah nilai. Koreksi tidak dapat melonggarkan master rules atau melewati Event/Risk.

### 7.10 Level otomasi dan Signal Card

**Level otomasi** ditetapkan per akun (`FR-UX-02`):

| Level | Nama | Perilaku |
|---|---|---|
| L0 | Research saja | Engine menganalisis dan mencatat; tidak ada notifikasi atau eksekusi. |
| L1 | Notifikasi | Pengguna diberi tahu saat ada momen yang lolos rules; pengguna mengeksekusi sendiri. |
| L2 | Approve | Engine menyiapkan Trade Proposal lengkap; eksekusi setelah pengguna menyetujui. |
| L3 | Auto-trade | Engine mengeksekusi sendiri di dalam master rules dan batas risiko yang diset pengguna. |

- Akun baru default **L1 di demo**.
- L2/L3 memerlukan fase eksekusi (P2) dan hanya untuk versi strategi yang lolos promosi (`PR-01`). L3 live hanya dengan aktivasi eksplisit pengguna.
- Kill switch tersedia di setiap level. Level otomasi tidak pernah melonggarkan master rules.

**Signal Card** adalah format tetap hasil sinyal untuk pengguna. Satu Research Signal menghasilkan satu kartu **per akun**, karena lot, margin, dan budget dihitung dari saldo dan rules masing-masing akun (`FR-UX-01`).

| Bagian | Isi |
|---|---|
| Identitas | `signal_id`, waktu sinyal, versi strategi/engine, **status promosi strategi** (research/shadow/demo/live), asal instrumen (Discovery atau pilihan pengguna), masa berlaku |
| Instrumen | Pair/instrumen, kelas pasar, venue |
| Provider dan akun | Provider, `account_id` |
| Entry | Arah, mode entry (menunggu entry zone atau harga sekarang), entry zone, harga terburuk |
| Exit | SL, TP atau jenis exit *signal reversal* (`FR-RISK-15`), timeout, trailing/partial bila varian aktif |
| Ukuran | Lot, margin, persentase batas margin yang terpakai |
| Risiko dan biaya | `planned_risk` dan `stressed_risk` (% dan nominal), spread, komisi, swap, net TP, net RR, winrate minimum impas (atau syarat pengganti untuk exit signal reversal) |
| Budget | Sisa risk budget harian dan sisa batas margin akun |
| Alasan | Bukti pendukung dan penentang, kondisi pasar, event terdekat |
| Rekam jejak | Performa strategi ini di SAKSI setelah biaya: jumlah sampel, expectancy, periode |
| Keputusan | Verdict Event/Risk; alasan bila ditolak |

**"Pakai sinyal".** Di L1 tombol ini mengisi tiket order dengan parameter sinyal; pengguna memeriksa lalu mengirimnya sendiri sebagai order manual (`FR-BOT-29`). Selama belum ada broker yang tersambung, parameternya disalin untuk dimasukkan di aplikasi broker. Di L2 (P2) ia mengirim proposal ke jalur persetujuan yang tetap melalui Event Gate dan Risk Engine. Strategi berstatus research boleh ditampilkan untuk dianalisis, dengan statusnya terlihat jelas; strategi yang belum lolos promosi tidak dipakai untuk auto-trading live dengan cara pakai apa pun.

**Mode entry.** Default-nya menunggu harga masuk entry zone (limit dengan masa berlaku) agar tidak mengejar harga. Entry di harga sekarang hanya untuk strategi yang memang mensyaratkannya (mis. breakout/momentum), dengan spread normal dan harga masih di dalam zona. Harga yang sudah melewati harga terburuk membatalkan entry (`FR-BOT-07`).

### 7.11 Platform, runtime, dan distribusi

- **Engine** (research, bot, SAKSI, recorder) berjalan sebagai proses headless 24/7 yang tidak bergantung pada UI: sebagai service OS di Windows/Linux, di desktop atau di server milik pengguna. Menutup UI tidak menghentikan engine (`FR-PLAT-01`).
- **UI** (Tauri 2) adalah client untuk Windows, Linux, dan Android, terhubung ke engine lewat satu API berversi yang dapat dipakai lokal maupun jarak jauh dengan TLS dan autentikasi (`FR-PLAT-02`, `FR-PLAT-03`). Android adalah client penuh tanpa engine, dengan fungsi setara client desktop (Engine API dan halaman `design.md` yang sama); notifikasi latar belakang lewat layanan push; semua runtime bot berjalan di engine Windows/Linux milik pengguna, PC atau VPS (keputusan owner K-1; `OD-16` ditutup). Koneksi client ↔ engine memakai profil koneksi (`FR-PLAT-06`).
- **Server lisensi** di VPS AIGES hanya untuk autentikasi dan validasi lisensi. Lisensi tidak valid atau server tidak terjangkau menghentikan entry baru, tetapi tidak pernah meninggalkan posisi terbuka tanpa pengelolaan (`FR-PLAT-04`).
- **Rilis** berupa binary bertanda tangan dengan auto-update bertanda tangan, EULA, dan notice lisensi pihak ketiga (`FR-PLAT-05`).

Rincian teknis berada di `ARCHITECTURE.md`.

### 7.12 Fitur pembeda

Fitur-fitur ini memanfaatkan fondasi yang sudah ada (SAKSI, evidence ledger, counterfactual, Discovery, strategy library), sehingga tidak menambah beban P0. Semuanya baru bernilai setelah P0 menghasilkan bukti pertama.

| Fitur | Isi | Requirement | Fase |
|---|---|---|---|
| **Rekam jejak terverifikasi** | Setiap sinyal, termasuk yang kalah dan ABSTAIN, di-hash dan diberi cap waktu sebelum hasilnya diketahui, sehingga rekam jejak terbukti tidak diedit atau dipilih-pilih. Kartu performa dapat dibagikan dan diverifikasi pihak lain. | `FR-SAKSI-16` | P1 (lokal), P2 (cap waktu server, kartu bagikan) |
| **Cermin trader** | SAKSI menilai keputusan dan koreksi manusia seperti menilai engine, lalu menunjukkan polanya: koreksi mana yang menambah nilai dan kebiasaan mana yang merugikan. | `FR-SAKSI-17` | P1 |
| **Nilai dari diam** | Laporan berapa yang diselamatkan atau dilewatkan oleh ABSTAIN, LOCKOUT, dan penolakan Risk, dari counterfactual SAKSI. | `FR-SAKSI-18` | P1 |
| **Strategy–market router** | Discovery memilih instrumen sekaligus strategi yang terbukti cocok untuk instrumen, regime, dan sesi saat itu, berdasarkan bukti out-of-sample. | `FR-RESEARCH-20` | P1 |
| **Edge per provider dan rapor eksekusi** | Expectancy dilaporkan per provider dan tipe akun; fill simulasi dibandingkan dengan fill nyata untuk mengukur slippage dan kualitas eksekusi tiap broker. | `FR-SAKSI-19`, `FR-BOT-23` | P1 (per provider), P2 (rapor eksekusi) |
| **Mode belajar** | Pengguna menebak keputusan (naik, turun, atau diam) sebelum melihat keputusan engine, lalu melihat alasan dan hasilnya di SAKSI; tebakannya dinilai dari waktu ke waktu. | `FR-UX-05` | P1 |
| **Peluang akun bertahan** | Risiko ditampilkan sebagai peluang akun mengalami drawdown tertentu dalam periode tertentu, dihitung dari statistik strategi dan rules akun. | `FR-UX-06` | P1 |

---

## 8. Kebutuhan Fungsional

**Cara membaca tabel:**

- **Fase** menunjukkan gerbang tempat requirement dibuktikan: `P0-A`, `P0-B`, `P0-C`, `P0-D` (fondasi dan bukti), `P1` (pendalaman), `P2` (eksekusi/platform). Fase tidak mengubah cakupan universal.
- **Ref** menunjukkan asal requirement: ID Reference Harvest Matrix (`FE-`/`PE-`, hanya Adopt/Adapt), `Owner` (keputusan owner), atau `Pengguna` (gagasan pengguna).
- Pemilik implementasi dan status setiap requirement dicatat di ROADMAP.

### 8.1 FR-EVIDENCE — Bukti minimum P0 bertingkat (Tiered Evidence)

P0 membuktikan fondasi universal tanpa membangun tiga implementasi penuh yang setara: **jalur operasional nyata forex, saham, dan crypto membuktikan kontrak inti yang sama, sedangkan satu adapter terpilih berdasarkan kualitas data menjalani pembuktian mendalam sampai SAKSI dan evaluasi statistik.**

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-EVIDENCE-01 | P0-C | Setiap kelas pasar (forex, saham, crypto) membuktikan satu jalur operasional nyata melalui kontrak inti yang sama: instrumen nyata terdaftar dengan metadata benar, data nyata dari adapter (bukan fixture kosong), availability pasar/data, Discovery beralasan, Research Report bersumber dengan bukti pendukung/penentang, evaluasi Event Gate dan Risk Engine sesuai karakter pasar, dan evidence yang tertelusur dari data sampai keputusan. Strategi dan kedalaman analisis tidak harus identik. | Laporan bukti per kelas menautkan registry, dataset/adapter, availability, prioritas/non-prioritas, Research Report, verdict Event/Risk, dan evidence record yang sama. Jalur yang hanya mendaftarkan instrumen atau mengambil harga belum memenuhi. | Owner |
| FR-EVIDENCE-02 | P0-A | Perbedaan karakter pasar direpresentasikan melalui profil/adapter per kelas, bukan aturan seragam dan bukan tiga sistem terpisah. Contoh minimum: sesi dan spread bid/ask forex; jam bursa, corporate action, dan likuiditas saham; perdagangan berkelanjutan serta biaya/likuiditas crypto. | Uji kontrak menunjukkan aturan khusus tiap kelas tersimpan/dievaluasi lewat profil/adapter, sementara identitas, provenance, discovery, report, verdict Event/Risk, dan evidence memakai kontrak inti bersama. Listing berbeda dengan underlying sama tidak digabung. Capability dan keterbatasan adapter eksplisit. | Owner |
| FR-EVIDENCE-03 | P0-D | Satu adapter dipilih sebagai jalur pembuktian mendalam berdasarkan pemeriksaan kualitas data dan alasan penelitian, bukan kemudahan implementasi dan bukan batas produk. Jalur ini mencapai ResearchSignal beserta siklus evaluasinya, Pre-Signal Observation Snapshot, Trade Proposal hipotetis dengan evaluasi Event/Risk, pencatatan SAKSI, MFE/MAE, expectancy setelah biaya, metrik relevan, dan evaluasi statistik dengan batas sampel serta asumsi simulasi eksplisit. | Catatan pemilihan adapter memuat bukti kualitas data dan alasan penelitian. Laporan jalur mendalam menautkan signal, snapshot, proposal, verdict Event/Risk, hasil SAKSI, MFE/MAE, expectancy setelah biaya, dan laporan statistik beserta batasnya. | Owner |
| FR-EVIDENCE-04 | P0-C | Dua kelas di luar jalur mendalam wajib membuktikan alur operasional sesuai `FR-EVIDENCE-01`, tetapi tidak wajib Statistical PASS atau kedalaman SAKSI yang sama. Ketiadaan kedalaman itu tidak dilaporkan sebagai kegagalan Statistical PASS maupun sebagai bukti edge. | Exit P0 membedakan status operasional tiga kelas dari status mendalam adapter utama. Laporan dua kelas lain menyatakan eksplisit batas kedalaman yang belum dibuktikan. | Owner |

### 8.2 FR-DATA — Data dan integritas

**Prinsip kontrak data universal (keputusan owner; rincian teknis di ARCHITECTURE, ADR-026):**

- **Identitas berlapis, tidak bergantung pada simbol saja:** kelas pasar, `canonical_instrument_id`, listing/kontrak venue, venue, provider, simbol asli provider, mata uang harga, mata uang settlement bila berlaku, dan identitas eksternal (ISIN, identitas aset crypto). Satu perusahaan dapat punya beberapa listing dan satu aset crypto dapat diperdagangkan di banyak venue; underlying sama tidak berarti harga, likuiditas, atau instrumen identik.
- **Observasi spesifik sumber:** bid/ask hanya bila disediakan; trade/last; OHLC dengan periode dan basis harga; volume/turnover dengan satuan dan definisi; order book dengan kedalaman dan timestamp; funding/open interest hanya untuk instrumen relevan; corporate action, suspensi, dan perubahan kontrak sebagai event.
- **Tidak ada estimasi yang menyamar sebagai data asli.** `null` berarti belum tersedia/belum diketahui; `not_applicable` berarti memang tidak berlaku dan wajib beralasan.
- **Semantik harga tidak dipertukarkan** (bid, ask, mid, last, open, high, low, close, adjusted close, reference price) tanpa transformasi tertulis dan berversi. Close dan mid tidak otomatis menjadi harga fill SAKSI.
- **Availability pasar/venue terpisah dari kualitas data.** Availability: `OPEN`, `CLOSED`, `HOLIDAY`, `HALT/SUSPENDED`, `MAINTENANCE`, `REOPENING`. Kualitas data: `FRESH`, `DELAYED`, `STALE`, `GAP`, `INVALID`, `QUARANTINED`, `PROVIDER_UNAVAILABLE`. Pasar tutup bukan data cacat; data hilang saat pasar buka bukan bukti pasar tutup.
- **Market Profile berversi** dengan `valid_from`/`valid_to` dan waktu pencatatan; simulasi historis memakai profil yang berlaku saat kejadian.
- **Raw immutable → normalized → derived.** Normalized merujuk raw/provider/versi adapter/timestamp; derived merujuk input dan versi algoritma; koreksi provider adalah record baru yang berelasi dengan record lama.
- **Point-in-time (PIT):** keputusan historis hanya memakai informasi dengan `available_at <= decision_time` yang masa berlakunya mencakup `decision_time`. Waktu kejadian, publikasi sumber, diterima, tersedia, dan keputusan dibedakan. Data tanpa bukti availability historis dilabeli rekonstruksi terbatas, bukan PIT.
- **Capability adapter eksplisit:** setiap adapter menyatakan capability dan keterbatasannya. Tidak semua jenis data wajib pada setiap adapter P0, tetapi kekurangannya tidak boleh ditutup asumsi tersembunyi.

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-DATA-01 | P0-A | Sistem menyimpan data historis spesifik sumber per listing/kontrak yang terdaftar/diprioritaskan, beserta identitas berlapis, provider/venue, timestamp UTC, availability/kualitas data, dan rentang waktu. Data tanpa identitas sumber ditolak masuk riset. | Impor data tanpa identitas sumber ditolak tercatat; sampel tersimpan dapat ditelusuri ke raw/provider/versi adapter; field tak tersedia berstatus `null`/`not_applicable` beralasan; dataset mid-only/close-only ditandai tidak cukup untuk klaim fill/hasil setelah biaya. | PE-22, Owner |
| FR-DATA-02 | P0-A | Sistem merekam observasi berinterval untuk listing yang diprioritaskan mengikuti availability pasar/venue (sesi forex, jam bursa, crypto 24/7), dengan semantik harga, timestamp kejadian/publikasi/diterima/tersedia, dan kualitas data eksplisit. | Rekaman jendela uji lengkap tanpa celah tak terjelaskan; state `CLOSED`/`HOLIDAY`/`HALT/SUSPENDED`/`MAINTENANCE`/`REOPENING` tidak dicatat sebagai data cacat; data hilang saat pasar buka menjadi `GAP`/`PROVIDER_UNAVAILABLE`. | PE-23, Pengguna |
| FR-DATA-03 | P0-A | Bar multi-timeframe dibangun dari rekaman yang sama dengan periode, basis harga, batas kalender/sesi/rollover/venue, alignment UTC, satuan volume/turnover, dan versi algoritma eksplisit. Pilihan timeframe adalah konfigurasi hipotesis per pasar/instrumen. OHLC tidak dikarang dari satu harga; volume tidak dikarang dari turnover. | Bar hasil agregasi sama dengan agregasi manual dari input yang sama; derived bar menautkan input dan versi algoritma; komponen tak tersedia tetap `null`/`not_applicable` beralasan. | PE-21 |
| FR-DATA-04 | P0-A | Identitas record dibedakan dua jenis. Record market data membawa identitas berlapis, jenis observasi/harga, dan timestamp lengkap, tanpa identitas akun. Record account/order (tahap eksekusi) membawa tambahan provider/sekuritas, `account_id`, mata uang akun, dan environment. Record yang kehilangan identitas wajib jenisnya dikarantina. | Record market data tanpa identitas/timestamp wajib dan record account tanpa `account_id` masuk karantina beralasan; listing underlying sama di venue berbeda tetap terpisah; record market data tanpa akun tidak dikarantina. | FE-12, FE-37, Owner |
| FR-DATA-05 | P0-A | Validasi data fail-closed sesuai jenis observasi dan capability adapter: crossed/locked quote dan spread tidak wajar ditolak bila bid/ask tersedia; timestamp/semantik harga/satuan tidak valid, data stale, dan nilai tidak masuk akal memicu penolakan, karantina, atau NO_TRADE. Ketiadaan bid/ask tidak otomatis invalid, tetapi membatasi klaim fill/biaya. | Injeksi data stale, bid ≥ ask, semantik harga tertukar, dan satuan tak dikenal menghasilkan penolakan/karantina/NO_TRADE tercatat; adapter tanpa bid/ask menyatakan keterbatasan tanpa mengarang quote. | FE-13 |
| FR-DATA-06 | P0-A | Availability dan kualitas data diperlakukan sebagai dua dimensi independen. Data invalid dikarantina beralasan, bukan dihapus atau diperbaiki diam-diam. Suspensi, corporate action, dan perubahan kontrak terverifikasi adalah peristiwa sah. Harga adjusted, unadjusted, dan reference dilabeli terpisah. Informasi peristiwa tidak lengkap berstatus tidak terverifikasi. Koreksi menjadi record baru berelasi. | Record cacat muncul di karantina; pasar tutup tidak menjadi `INVALID`; data hilang saat pasar buka tidak menjadi `CLOSED`; suspensi/corporate action tersedia untuk rekonstruksi; koreksi tidak menimpa record lama. | FE-08, Owner |
| FR-DATA-07 | P1 | State, journal, dan audit lokal disimpan append-only; koreksi berupa record baru yang merujuk record lama. *Ledger append-only untuk sinyal dan hasil SAKSI sudah wajib di P0 melalui `FR-SAKSI-06` dan `NFR-05`; requirement ini memperluasnya ke seluruh state operasional.* | Percobaan mengubah record evidence lama terdeteksi/ditolak; riwayat koreksi tertelusur. | FE-49, PE-03 |
| FR-DATA-08 | P1 | Laboratorium riset offline dapat memutar ulang (replay) data dan keputusan dengan semantik yang sama seperti runtime; perbedaan hasil dilaporkan. *Rekonstruksi deterministik hasil SAKSI dari ledger sudah wajib di P0 melalui `SAKSI-C13` dan `TP-07`.* | Replay satu hari sesi menghasilkan keputusan yang sama atau selisihnya terlaporkan per sinyal. | FE-47 |
| FR-DATA-10 | P0-A | Rekaman bertingkat: tingkat Universe (bar 1 menit bid/ask untuk riset dan pemantauan), tingkat Active (tick penuh untuk sinyal aktif), dan tingkat Discovery/Calibration (tick penuh untuk watchlist dan kalibrasi biaya) dengan kapasitas maksimum dan kebijakan retensi. Rekaman tick tidak dimulai hanya sesudah sinyal: buffer sebelum sinyal menyediakan kondisi bid/ask dan spread untuk `SAKSI-C13`. Cakupan stream mengikuti hasil PoC-05. | Instrumen watchlist yang melewati kapasitas ditolak tercatat; sinyal uji memiliki rekaman tick sejak sebelum `timestamp_sinyal`; tingkat Universe tidak berubah menjadi rekaman tick seluruh universe. | Owner |
| FR-DATA-11 | P0-A | Rekaman harga lossless: harga sebagai bilangan bulat dalam satuan point/tick instrumen, timestamp bilangan bulat UTC; kompresi wajib lossless. Setiap segmen/batch membawa nomor urut, rentang waktu, jumlah record, dan checksum; bagian yang tidak utuh setelah crash terdeteksi dan ditandai. Rekaman yang dirujuk sinyal mana pun di ledger tidak boleh dihapus; retensi hanya untuk rekaman yang tidak dirujuk, memindahkan segmen utuh ke arsip yang dapat diverifikasi dengan hash. Format penyimpanan tick diputuskan PoC-10. | Round-trip rekaman menghasilkan nilai identik; segmen terpotong terdeteksi; percobaan menghapus rekaman yang dirujuk ledger ditolak. | Owner |
| FR-DATA-12 | P0-A (desain), P1 (penuh) | Skor kualitas data agregat per provider per instrumen: gap rate 1h/6h/24h, staleness rate, dan drift timestamp (rata-rata dan p95 `received_at − source_published_at`), dengan status `HEALTHY`/`DEGRADED`/`CRITICAL` berambang berversi per provider. Skor ini melengkapi `DataQuality` per record (`FR-DATA-06`) dan fail-closed (`NFR-04`), bukan menggantikannya; provider `DEGRADED` dapat membuat Event Gate lebih konservatif untuk instrumen dari provider itu. | Injeksi gap/stale beruntun menaikkan status provider sesuai ambang; status tampil di Control Center; penurunan provider terdeteksi sebelum data individual menjadi stale. | NFR-04, Owner |
| FR-DATA-13 | P1 | Failover provider: deklarasi `fallback_providers` di capability adapter. Failover hanya terjadi bila provider utama `PROVIDER_UNAVAILABLE` melewati ambang waktu berversi DAN fallback sudah terverifikasi capability-nya untuk instrumen sama. Observasi fallback ditandai `source_fallback=true` dengan `primary_provider_id`; periode fallback wajib tercatat di SimulationManifest SAKSI dan laporan yang mencakupnya dilabeli "mixed source". | Simulasi provider utama down melewati ambang memicu fallback hanya bila capability terverifikasi; observasi fallback tertandai; laporan campur-sumber dilabeli dan asumsi biaya mengikuti provider yang dipakai. | FR-DATA-02, FR-BOT-16 |
| FR-DATA-14 | P0-A (pengumpulan), P2 (penggunaan) | Profil spread intraday per instrumen per sesi sebagai derived metric berversi (rata-rata dan deviasi spread per bucket 15 menit). Profil ini **mengukur dulu** apakah spread berbeda bermakna antar jam/sesi sebelum dipakai, bukan mengasumsikannya. Dipakai sebagai metadata `optimal_submission_window` (informasi, bukan override entry zone/harga limit) dan kalibrasi latency SAKSI. | Profil dibangun dari rekaman P0-A dan dapat direkonstruksi; metadata submission window tidak mengubah entry zone/harga limit; perbedaan antar-sesi dilaporkan dengan sampel, bukan diasumsikan. | FR-RISK-09, FR-DATA-10 |
| FR-DATA-09 | P1 (wajib, P1.1; K-43) | Berita dicatat hanya sebagai metadata konteks: headline, sumber, waktu kejadian/publikasi/diterima/tersedia, dan instrumen/listing terkait, di evidence ledger. Berita bukan input sinyal sebelum lolos uji `FR-RESEARCH-15`: headline, label sentimen pihak ketiga, dan opini analis tidak boleh memicu atau mengubah kandidat, entry, SL, atau TP. | Sinyal uji yang hanya didukung headline tanpa pattern terspesifikasi tidak terbit; metadata berita memuat identitas dan timestamp lengkap tanpa memengaruhi keputusan; berita yang tersedia sesudah `decision_time` tidak dipakai untuk keputusan historis itu. | Pengguna |

### 8.3 FR-RESEARCH — Discovery dan Research Engine

Setiap Research Signal wajib memiliki `valid_until`/expiry, `invalidation_condition`, versi metode/strategi, versi Market Profile, dan snapshot bukti.

**Registry dan Market Discovery**

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-RESEARCH-01 | P0-A | Registry instrumen universal dan berversi mencakup forex, saham global, dan crypto. Registry membedakan instrumen kanonis dari listing/kontrak venue dan mencatat kelas pasar, venue/provider/simbol provider, mata uang, identitas eksternal, Market Profile, availability, kualitas data, biaya, capability/kesiapan adapter, dan masa berlaku. Tidak ada instrumen yang dikunci sebagai batas produk. | Instrumen uji dari tiga kelas pasar dapat didaftarkan tanpa mengubah kontrak inti; backtest memakai registry/profile yang berlaku pada tanggal uji, tanpa universe masa depan. | Owner |
| FR-RESEARCH-02 | P0-B | Market Discovery memindai registry yang datanya tersedia dan layak diteliti, lalu menghasilkan prioritas penelitian berdasarkan alasan eksplisit (Bab 7.5), bukan semata gerakan terbesar. Non-prioritas dicatat beserta alasannya. Prioritas bukan sinyal, bukan peluang, bukan keputusan transaksi, dan tidak boleh mengejar harga. | Snapshot discovery memuat prioritas dan non-prioritas dengan alasan/peringatan; instrumen bergerak terbesar tanpa alasan lain tidak otomatis menjadi kandidat; evaluasi membandingkan prioritas vs non-prioritas. | Owner |
| FR-RESEARCH-16 | P0-B | Top Mover adalah salah satu input Discovery untuk forex, saham global, dan crypto: perubahan harga, volume/aktivitas, likuiditas, spread/biaya, dan jendela waktu eksplisit, dengan snapshot bertimestamp. Volume forex dari broker adalah tick volume, bukan volume pasar, dan dilabeli demikian. Top Mover bukan pemicu entry, tidak mengubah entry zone, dan tidak membenarkan mengejar harga. | Instrumen peringkat teratas tanpa hipotesis terspesifikasi menghasilkan nol sinyal; snapshot dapat direkonstruksi; audit memeriksa bias mengejar gerakan yang sudah terjadi. | Owner |
| FR-RESEARCH-17 | P0-B | Alat pemilihan instrumen dievaluasi berkala: hasil prioritas dibandingkan dengan non-prioritas, alasan prioritas dinilai satu per satu, dan keterlambatan terhadap gerakan harga diukur. Discovery tidak dinilai hanya dari besar gerakan sesudah dipilih. | Laporan evaluasi memuat peluang terlewat, kandidat yang dihasilkan, hasil setelah biaya bila tersedia, dan alasan prioritas yang berguna/tidak berguna. | Owner |

**Research Engine dan sinyal**

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-RESEARCH-03 | P1 | Parameter per instrumen/timeframe disimpan sebagai profile berversi dengan metadata validasi; profile tanpa metadata validasi berstatus research dan tidak dapat dipromosikan. | Profile tanpa metrik validasi ditolak saat promosi. | PE-05, FE-34 |
| FR-RESEARCH-04 | P0-B | Research Engine membaca timeframe konteks dan setup/trigger sesuai konfigurasi hipotesis per pasar/instrumen; keputusan diambil pada candle close atau titik keputusan eksplisit lain yang tidak memakai data masa depan. | Sinyal uji hanya terbit setelah candle trigger close; timestamp sinyal membuktikannya. | FE-16 |
| FR-RESEARCH-05 | P0-B | Kandidat utama strategi awal adalah hipotesis strategi berbasis harga yang memiliki bukti empiris: trend following/time-series momentum (mis. EWMAC atau Donchian pada bar harian) dan carry bila tersedia untuk kelas asetnya. Keluarga pattern price action (trend pullback, breakout-retest, range rejection, liquidity sweep reversal, compression expansion, failed breakout) tetap boleh diuji sebagai hipotesis biasa. Daftar ini bukan enam engine sekaligus; P0-B dimulai dengan 1–2 strategi awal (`OD-17`). Strategi pullback IDX legacy bukan baseline resmi. Pattern yang diaktifkan wajib terspesifikasi tertulis: kondisi pembentukan, konfirmasi, invalidasi, parameter yang dapat diuji, kondisi tidak berlaku, horizon evaluasi, dan data yang dibutuhkan. Pattern tanpa spesifikasi lengkap tidak menghasilkan sinyal. | Sinyal dari pattern tanpa spesifikasi lengkap ditolak; daftar pattern aktif dapat diaudit; jumlah pattern aktif P0 dibatasi kebutuhan sampel (`SP-01`). | FE-17 |
| FR-RESEARCH-06 | P0-B | Setiap kandidat membawa bukti pendukung dan penentang sebagai **penjelasan** untuk pengguna, bukan mekanisme keputusan (keputusan memakai `FR-RESEARCH-21`); skor mentah tidak dilabeli probabilitas sebelum terkalibrasi. | Sampel sinyal menampilkan kedua sisi bukti; tidak ada label probabilitas tanpa kalibrasi tercatat. | FE-18 |
| FR-RESEARCH-07 | P0-B | Setiap hasil riset bermetadata lengkap dan memisahkan `ResearchDecision`, `RiskDecision`, dan `EventDecision`, disertai `signal_id`, timestamp, versi engine, versi Market Profile, instrumen, arah, mode entry (`immediate`/`wait_limit`), entry zone, SL, TP gross dan net setelah biaya atau jenis exit *signal reversal* (`FR-RISK-15`), trailing, horizon/expiry, invalidation condition, sesi, kelas event, market condition, **asal instrumen** (Discovery atau pilihan pengguna), serta bukti pendukung dan penentang. Spesifikasi order lengkap dan tanpa tafsiran: daftar leg dengan harga dan **porsi atau fraksi risiko** setiap leg (bukan lot; P0 satu leg), aturan pembatalan dan invalidasi. Sinyal tidak membawa asumsi biaya, latency, slippage, atau kebijakan fill (milik SAKSI). `SIGNAL_CANDIDATE` wajib mengisi entry/SL/expiry/invalidation serta TP atau jenis exit signal reversal; ABSTAIN memakai `null`/`not_applicable` beralasan tanpa nilai sintetis. | Validator menolak `SIGNAL_CANDIDATE` tanpa entry/SL/expiry, tanpa TP maupun deklarasi exit signal reversal, atau yang membawa asumsi biaya sendiri; menolak ABSTAIN bernilai sintetis, dan memastikan kandidat yang ditolak Risk/Event tetap menyimpan identitas `SIGNAL_CANDIDATE`. | FE-20, Pengguna |
| FR-RESEARCH-08 | P1 | Lifecycle kandidat tercatat sebagai state hidup mengikuti `CandidateLifecycle` kanonis (Bab 7.3); setiap transisi tercatat dengan pemicu dan timestamp. *Diselaraskan ke ADR-025 di v0.13. State lama v0.12 dipetakan: watching → `WATCHLIST`; armed → `ARMED`; triggered → peristiwa transisi ke `ACTIVE`; active/weakened/invalidated/expired/closed → nilai kanonis yang sama; abstain → `ResearchDecision` ABSTAIN; blocked → `RiskDecision`/`EventDecision`; quarantined → status karantina data/engine.* | Riwayat satu kandidat menunjukkan seluruh transisi beserta pemicu dan timestamp. | FE-20 |
| FR-RESEARCH-09 | P0-B | ABSTAIN diterbitkan sebagai keputusan eksplisit dengan alasan dan snapshot bukti: `ABSTAIN_NO_SETUP` (tidak ada setup yang memenuhi metodologi) atau `ABSTAIN_INSUFFICIENT_DATA` (data tidak cukup/cacat). Penolakan Risk (`REJECT`/`HALT`) atau Event (`LOCKOUT`) dicatat pada objek keputusan Risk/Event tanpa menghapus status `SIGNAL_CANDIDATE`. | Kondisi tanpa setup menghasilkan `ABSTAIN_NO_SETUP`; data kurang menghasilkan `ABSTAIN_INSUFFICIENT_DATA`; kandidat yang ditolak tetap tercatat sebagai `SIGNAL_CANDIDATE` + keputusan Risk/Event. | FE-02 |
| FR-RESEARCH-10 | P0-B | Signal validator menyaring sinyal basi dan duplikat: umur maksimum, dedup, dan cooldown per instrumen/pattern. | Sinyal duplikat dan melewati umur maksimum tersaring tercatat. | PE-36 |
| FR-RESEARCH-11 | P1 | Penggabungan forecast lintas keluarga memakai jumlah berbobot dengan bobot default sama rata (atau per kelompok korelasi), tanpa bobot per regime di awal. ABSTAIN diterbitkan bila forecast bersih di bawah ambang yang ditetapkan dan diuji, bukan setiap kali ada pertentangan. Penyimpangan bobot dari default hanya dengan bukti out-of-sample setelah biaya dan dicatat sebagai trial baru (`SP-03`). | Skenario trend +15 dan mean reversion −5 menghasilkan forecast bersih +10 (ukuran lebih kecil), bukan ABSTAIN; forecast bersih di bawah ambang menghasilkan ABSTAIN beralasan; perubahan bobot tercatat di trial registry. | FE-19, PE-12, Owner |
| FR-RESEARCH-21 | P0-B | Kontrak output sumber: setiap sumber menghasilkan forecast numerik dengan definisi dan skala tertulis, atau gerbang deterministik `PASS`/`REDUCE`/`BLOCK` dari aturan eksplisit. Sinyal yang mengukur fenomena sama dihitung satu keluarga dan satu suara; varian berkorelasi sangat tinggi tidak ditambahkan. Gerbang diterapkan sesudah forecast bersih dan diuji manfaatnya lewat counterfactual kandidat yang diblokir (`FR-SAKSI-05`). | Sumber tanpa definisi forecast/gerbang ditolak; dua indikator satu keluarga menghasilkan satu suara; laporan counterfactual tersedia per gerbang. | Owner |
| FR-RESEARCH-22 | P0-B | Event exit strategi: Research Engine dapat menerbitkan event exit bertimestamp yang merujuk `signal_id`, dengan validitas (waktu terbit, masa berlaku, posisi yang dirujuk), nomor urut per `signal_id`, dan idempotensi. SAKSI mengeksekusinya (`SAKSI-C11`) tanpa menjalankan logika strategi. Event exit tercatat di Evidence Ledger. | Event duplikat tidak dieksekusi dua kali; event tidak berurutan ditolak tercatat; event untuk posisi yang sudah tertutup dicatat tidak berlaku. | Owner |
| FR-RESEARCH-23 | P0-B | Registri hipotesis otomatis: sebelum setiap run research/backtest, engine mencatat entri trial (`trial_id`, `strategy_id`, hash dari konfigurasi strategi+parameter+model biaya+versi Market Profile, timestamp, status). Run dengan hash sama **tidak ditolak** (run ulang diperlukan untuk uji reproduksibilitas) tetapi dicatat sebagai run ulang dari trial yang sama; jumlah trial untuk koreksi multiple testing (`SP-03`) dihitung dari konfigurasi unik, bukan jumlah run. Registri aktif sejak P0-B agar trial pertama tercatat sebelum `D-02`. | Dua run konfigurasi identik menghasilkan satu trial unik dengan dua run tercatat; konfigurasi berbeda menghasilkan trial baru; denominator multiple testing memakai jumlah konfigurasi unik. | SP-03, D-02, Owner |
| FR-RESEARCH-12 | P1 | Konteks intermarket lintas forex, saham global, dan crypto (mis. dolar, indeks bursa, aset terkait) tercatat pada snapshot sinyal dan dapat menjadi syarat ABSTAIN hanya sebagai hipotesis berversi. Korelasi antar-instrumen dicatat dan tidak dihitung sebagai bukti independen penuh. | Snapshot memuat state regime/korelasi; sinyal melawan regime hanya terblokir bila rules hipotesis mensyaratkannya. | PE-19 |
| FR-RESEARCH-13 | P1 | Keluarga engine tambahan hanya aktif setelah lolos validasi SAKSI per aset/regime/sesi; nama pattern bukan bukti kualitas. | Engine tanpa laporan validasi SAKSI tidak dapat berstatus aktif. | PE-07 |
| FR-RESEARCH-14 | P1 | Lapisan riset didefinisikan dari kebutuhan AIGES dengan fungsi, input, dan output tertulis; label warisan tanpa definisi tidak dipakai. | Dokumen desain menyebut fungsi, input, dan output tiap lapisan. | FE-15 |
| FR-RESEARCH-15 | P1 | Analisis sentimen dan reaksi berita hanya masuk sebagai hipotesis berversi yang diuji SAKSI out-of-sample terhadap baseline tanpa berita; tidak menjadi input sinyal sebelum terbukti menambah edge setelah biaya dan lolos perlindungan multiple testing (`SP-03`). | Laporan membandingkan hasil dengan dan tanpa fitur berita pada data out-of-sample yang sama; fitur tanpa tambahan edge tidak diaktifkan. | Pengguna |
| FR-RESEARCH-18 | P1 | Strategy library: engine menjalankan banyak strategi sebagai hipotesis berversi, masing-masing dengan identitas, parameter, pasar/instrumen yang berlaku, dan status promosi sendiri. Hasil SAKSI dilaporkan per strategi; strategi yang bagus di satu pasar tidak otomatis berlaku di pasar lain. Strategi awal P0-B adalah awal library, bukan batasnya. | Dua strategi atau lebih berjalan pada data yang sama dengan laporan SAKSI terpisah; setiap strategi/varian yang diuji tercatat di trial registry. | Owner |
| FR-RESEARCH-19 | P1 | Strategy Builder untuk master trader: pengguna mendefinisikan strategi sendiri lewat spesifikasi terstruktur (syarat setup, konfirmasi, invalidasi, entry, SL, TP, horizon). Strategi pengguna diuji SAKSI dengan kontrak yang sama dan tidak dapat dipakai di level otomasi L2/L3 tanpa lolos promosi. | Strategi dengan spesifikasi lengkap menghasilkan laporan SAKSI; spesifikasi tidak lengkap ditolak; strategi tanpa bukti tidak dapat diaktifkan di L2/L3. | Owner |
| FR-RESEARCH-20 | P1 | Strategy–market router: Discovery memilih instrumen sekaligus strategi yang dijalankan untuknya, berdasarkan bukti SAKSI out-of-sample per kombinasi strategi × instrumen/kelas pasar × regime × sesi. Kombinasi dengan sampel di bawah minimum (`SP-01`) tidak dipakai sebagai dasar routing. Pemilihan oleh router dicatat di trial registry dan dikoreksi untuk multiple testing (`SP-03`). Router tidak memakai data uji yang sama untuk memilih dan menilai. | Snapshot routing menunjukkan alasan pemilihan strategi beserta bukti dan sampelnya; kombinasi di bawah sampel minimum tidak dipilih; evaluasi router memakai data yang tidak dipakai untuk memilih. | Owner |

### 8.4 FR-EVENT — Market Clock dan Event Gate

Event Gate memisahkan empat lapisan yang tidak boleh dicampur:

1. **Event detection** — fakta event dari sumber eksplisit (kalender ekonomi, bank sentral/makro yang relevan per instrumen, keterbukaan emiten dan corporate action pada saham) dengan timestamp sumber dan timestamp terima.
2. **Event classification** — event diklasifikasikan sebagai **sistemik**, **terjadwal terukur**, atau **shock tak terjadwal** berdasarkan kriteria tertulis (potensi surprise, dampak likuiditas/spread, relevansi ke instrumen, kecepatan harga menemukan arah).
3. **Market condition** — kondisi pasar yang bukan event, termasuk momentum sesi, regime, dan likuiditas sesi. Momentum sesi adalah market condition, bukan kelas event.
4. **Strategy response** — ditentukan kombinasi kelas event dan market condition: event sistemik dihindari lalu masuk setelah arah jelas; event terjadwal terukur boleh mengikuti momentum dengan syarat; shock tak terjadwal melarang entry baru; momentum sesi yang sehat mengizinkan perburuan sinyal.

Konflik timestamp antar-sumber, berita terlambat, dan event yang tidak dapat diverifikasi menghasilkan status tidak pasti yang eksplisit: `LOCKOUT` bila kondisi mengharuskan penguncian, `WARNING` bila risiko dapat dinyatakan tanpa penguncian, atau `ABSTAIN_INSUFFICIENT_DATA` bila data Research tidak memadai. Bukan tebakan, dan bukan `LOCKOUT` otomatis.

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-EVENT-01 | P0-A | Market Clock universal mengetahui ketersediaan setiap pasar/venue/instrumen: buka, tutup, libur, sesi/overlap, rollover, penghentian kuotasi, data bermasalah, dan reopen. Forex mengikuti sesi, saham mengikuti kalender bursa masing-masing, crypto 24/7 sesuai venue. Semua timestamp UTC dengan timezone/DST eksplisit. | Status uji cocok untuk forex, saham dari lebih dari satu bursa/negara, dan crypto, termasuk libur, DST, rollover, dan reopen; pasar tutup tidak menghasilkan kandidat eksekutabel. | Owner |
| FR-EVENT-02 | P0-B | Event Gate menerapkan empat lapisan di atas. Shock tak terjadwal dideteksi dari anomali terukur (harga/volume/spread melewati ambang berversi tanpa event terjadwal yang menjelaskan), bukan dari label berita sesudah kejadian. | Event uji tiap kelas menghasilkan perilaku gate sesuai kelasnya; momentum sesi tercatat sebagai market condition; event dengan timestamp konflik/terlambat menghasilkan `LOCKOUT`, `WARNING`, atau `ABSTAIN_INSUFFICIENT_DATA` sesuai kontrak; sumber dan kedua timestamp tersimpan di ledger. | PE-37, Pengguna |
| FR-EVENT-03 | P0-B | Saat `LOCKOUT` berisiko tinggi, tidak ada sinyal eksekutabel yang terbit apa pun kata pattern; sinyal hipotetis tetap dicatat untuk SAKSI. **Untuk order bot (K-51):** bila `LOCKOUT` aktif saat sinyal terbit, tidak ada order untuk akun mana pun (termasuk akun yang baru dinilai sesudah `LOCKOUT` selesai). `LOCKOUT` diperiksa ulang sebelum order dikirim atau diaktifkan: muncul sesudah penilaian akun sampai sebelum atau tepat waktu order aktif → order tidak diteruskan. `LOCKOUT` aktif sebelum order yang menunggu terisi membatalkan order itu; di SAKSI pembatalan berlaku inklusif mulai `waktu_LOCKOUT + latency` (seperti `SAKSI-C11`) dan tidak ditarik walau `LOCKOUT` cepat selesai. Pembatalan adalah event tersendiri yang bisa diaudit; pembatalan gagal atau belum terkonfirmasi tidak boleh dilaporkan `CANCELLED`. Posisi terbuka tidak ditutup hanya karena `LOCKOUT` mulai. **Order manual** tetap mengikuti `FR-BOT-29` (`LOCKOUT` hanya memperingatkan). | Sinyal pattern kuat pada jendela lockout tidak eksekutabel tetapi tercatat hipotetis; `LOCKOUT` saat sinyal/sebelum aktivasi menahan order bot termasuk akun tertunda; `LOCKOUT` saat order menunggu membatalkan order bot inklusif mulai `waktu_LOCKOUT + latency` di SAKSI dengan event audit terpisah dan tanpa menutup posisi terbuka; order belum terkonfirmasi tidak dilaporkan `CANCELLED`; order manual hanya diperingatkan (`FR-BOT-29`). | Pengguna |
| FR-EVENT-04 | P1 | Status pasar bernama dan terbaca operator: `OFF`, `WATCH`, `ARMED`, `EVENT_LOCKOUT`, `COOLDOWN`; transisi tercatat dengan pemicunya. | Riwayat status satu hari uji dapat diaudit beserta pemicunya. | PE-37 |
| FR-EVENT-05 | P0-B | Sesi, jarak ke event terdekat, kelas event, dan market condition tercatat pada metadata sinyal untuk penilaian kualitas per dimensi tersebut. | Sampel sinyal memuat keempat dimensi; laporan SAKSI dapat memotong menurut dimensi tersebut. | Pengguna |
| FR-EVENT-06 | P1 | SAKSI mengukur dampak kelas event dan market condition terhadap kualitas sinyal, tetapi tidak menentukan fakta event dan tidak mengubah klasifikasi otomatis. Perubahan kriteria klasifikasi atau strategy response adalah perubahan aturan berversi yang diputuskan pengguna dengan rujukan bukti SAKSI. | Perubahan kriteria tanpa versi aturan, keputusan pengguna, dan rujukan bukti ditolak; fakta event historis di ledger tidak berubah. | Pengguna |
| FR-EVENT-07 | P0-A | Kalender perdagangan dan ekonomi relevan tersedia per pasar/bursa/instrumen yang diprioritaskan: hari bursa, sesi, libur resmi, corporate action/keterbukaan saham, dan peristiwa makro. Setiap event membawa jadwal, timestamp sumber/terima, relevansi, level dampak, dan kelas event. | Kalender uji memblokir hari libur/non-sesi dan mengaitkan event hanya ke instrumen relevan; ketiadaan provider dicatat eksplisit dan fail-closed untuk klaim yang bergantung padanya, tanpa otomatis `LOCKOUT`. | Owner |
| FR-EVENT-08 | P0-A | Kalender ekonomi/peristiwa universal masuk sejak fondasi dengan relevansi eksplisit per pasar/instrumen; tidak semua event diperlakukan setara. Sampai provider terverifikasi, Event Gate mencatat `deferred_no_provider` secara eksplisit dan fail-closed untuk klaim yang bergantung padanya, menghasilkan `WARNING`, `LOCKOUT`, atau `ABSTAIN_INSUFFICIENT_DATA` sesuai kontrak. | Event uji hanya memengaruhi instrumen relevan; provider belum tersedia menghasilkan status eksplisit, bukan asumsi aman. | Owner |
| FR-EVENT-09 | P0-A (ukur), P0-B (terap) | Periode warm-up sesi: Market Clock dapat mencatat state `WARM_UP` setelah transisi `REOPENING`→`OPEN` selama durasi berversi per venue di Market Profile. Durasi **ditetapkan dari pengukuran** apakah dan berapa lama spread melebar setelah reopen, bukan dari asumsi. Selama `WARM_UP`: Price Recorder tetap berjalan; Research Engine tidak menerbitkan sinyal baru untuk instrumen venue itu. | Pengukuran spread pasca-reopen tersedia sebelum `WARM_UP` diaktifkan; selama `WARM_UP` rekaman berjalan tanpa sinyal baru; durasi berasal dari profil berversi. | SAKSI-C05, FR-EVENT-01 |

### 8.5 FR-RISK — Master rules dan manajemen risiko

**Definisi parameter (tidak boleh dicampur):**

| Parameter | Definisi | Bukan berarti |
|---|---|---|
| Capital allocation (batas margin) | Batas margin yang boleh terpakai, sebagai persentase equity akun. Keputusan owner: alokasi 30% berarti margin terpakai maksimum 30% equity | Bukan risiko trade dan bukan batas rugi |
| Exposure | Nilai posisi (harga × contract size × unit/lot) terhadap modal | Bukan kerugian maksimum |
| Margin utilization | Margin yang sedang terpakai terhadap equity; dibatasi capital allocation | Bukan risiko |
| Risk per trade | Kerugian bila SL/invalidasi tercapai termasuk biaya, sebagai persentase saldo (keputusan owner: selalu persentase, angkanya `OD-03`) | Bukan nilai posisi dan bukan jaminan batas kerugian maksimum |
| Daily loss | `Equity_start − Equity_now` sejak trading-day boundary eksplisit per akun; equity mencakup realized, floating, komisi, swap, dan biaya lain. Batasnya dipecah soft stop dan hard stop; sisanya adalah risk budget harian | Bukan batas per trade |
| Forward exposure | Potensi kerugian tambahan dari harga keluar sekarang (bid untuk long, ask untuk short) sampai SL, ditambah slippage keluar dan komisi sisi keluar. Floating loss tidak termasuk karena sudah ada di daily loss | Bukan planned risk dari harga entry |
| Leverage efektif | Gross notional exposure ÷ equity akun, milik AIGES. Leverage broker hanya input perhitungan margin | Bukan leverage yang ditawarkan broker |
| RR | Jarak entry–TP dibagi jarak entry–SL setelah biaya, dengan tanda arah yang benar | Bukan winrate dan bukan expectancy |

Contoh: alokasi 30% berarti margin terpakai maksimum 30% equity, tidak pernah berarti batas rugi 30%.

**Tiga batas utama:** allocation cap (batas modal/margin yang boleh dipakai), trade risk cap (batas kerugian terencana per transaksi termasuk biaya), dan portfolio/daily loss cap (batas akumulasi kerugian posisi dan transaksi).

**Rumus sizing:** `unit/lot = floor(risk budget / (jarak entry terburuk–SL × nilai tick/contract size + biaya per unit))`, dibulatkan ke bawah ke increment provider/lot bursa dan dibatasi capital allocation, exposure, leverage efektif, risiko gabungan, cluster, dan stres. `planned_risk` per lot = kerugian harga dari entry terburuk ke harga trigger SL + estimasi slippage keluar + komisi masuk dan keluar + biaya lain yang diketahui; ketidakpastian swap masuk `stressed_risk`. Bila hasilnya nol atau di bawah minimum provider, keputusannya `REJECT` per akun; risk budget tidak dinaikkan otomatis dan Research Signal tetap ada untuk akun lain.

**Sizing dengan stres (`FR-RISK-19`):** `Lot_final = floor(min(Budget_planned ÷ PlannedRiskPerLot, Budget_stressed ÷ StressedRiskPerLot, Lot_aggregate))`, dengan `Budget_stressed = M × Budget_planned` dan `StressedRiskPerLot` memakai harga keluar stres `SL − G − slippage` (long) atau `SL + G + slippage` (short). G berasal dari profil gap berversi per instrumen. M, budget stres portfolio, dan G produksi belum ditetapkan (`OD-03`, `OD-22`).

**Pemisahan ABSTAIN dan penolakan Risk:**

| Kondisi | Hasil | Pemilik |
|---|---|---|
| Tidak ada setup valid, atau RR struktur (sebelum biaya provider/akun) tidak layak menurut hipotesis strategi | `ABSTAIN_NO_SETUP` | Research |
| Data tidak cukup atau cacat untuk riset | `ABSTAIN_INSUFFICIENT_DATA` | Research |
| Akun tidak mampu memenuhi lot minimum; net RR setelah biaya akun di bawah minimum; risiko akun, gabungan, exposure, leverage, cluster, atau stres melewati batas; kondisi risiko satu proposal tidak dapat divalidasi | `REJECT`, atau `REDUCE` bila ukuran lebih kecil yang valid memenuhi semua batas | Risk, per akun |
| Kondisi akun atau sistem tidak dapat divalidasi (data equity/exposure basi, rekonsiliasi gagal, kill switch) | `HALT` | Risk |

`REDUCE` hanya berlaku untuk proposal baru dan tidak mengurangi posisi yang sudah terbuka. Tidak ada nilai `RiskDecision` baru.

**Contoh ilustrasi** (angka asumsi, bukan rules final): saldo $100, batas margin 30% ($30), risiko per trade 2% ($2), EURUSD 0,01 lot = $0,10/pip, spread 1,2 pip, komisi $0.

| Kasus | Hitungan | Hasil |
|---|---|---|
| SL 15 pip, TP 30 pip dari struktur | Rugi per 0,01 lot = (15 + 1,2) × 0,10 = $1,62; untung bersih = (30 − 1,2) × 0,10 = $2,88 | Lot 0,01; net RR 1,78; winrate impas 1 ÷ (1 + 1,78) = 36% |
| SL 30 pip | Rugi per 0,01 lot = (30 + 1,2) × 0,10 = $3,12 > $2 | Di bawah lot minimum → `REJECT` untuk akun ini ("akun terlalu kecil untuk setup ini"); sinyal tetap ada untuk akun lain |
| Scalping TP 5 / SL 5 pip | Untung bersih $0,38; rugi $0,62 | Net RR 0,61; winrate impas 62% — biaya memakan sebagian besar target |

Dua akun yang menerima sinyal yang sama dihitung terpisah dari saldo dan rules masing-masing.

**Tiga angka risiko yang dilaporkan terpisah:**

- `planned_risk` — kerugian pada SL normal ditambah biaya; dasar rumus sizing.
- `stressed_risk` — estimasi kerugian pada skenario gap dan slippage yang dinyatakan eksplisit.
- `actual_simulated_risk` — kerugian yang benar-benar terjadi dalam rekonstruksi SAKSI; dapat melebihi 1R.

Gap dapat membuat harga keluar lebih buruk daripada SL, sehingga SL bukan jaminan batas kerugian maksimum. Bila risiko gap tidak dapat dibatasi secara realistis, laporan wajib mengakuinya secara eksplisit.

**Entry model:** market, limit, stop, stop-limit, dan conditional dipertahankan sebagai kapabilitas jangka panjang. Di P0 satu-satunya model order hipotetis SAKSI adalah limit aktif sampai expiry (`SAKSI-C01`). Model lain adalah varian hipotesis tahap berikutnya dan tidak boleh dipilih sesudah melihat hasil. Sinyal yang entry-nya tidak tersentuh berstatus `EXPIRED_UNFILLED`, bukan WIN/LOSS.

**Portfolio Risk Aggregator** lintas akun/provider/mata uang/sektor/aset adalah kapabilitas P1/P2. Batas cluster minimum per akun berbasis exposure mata uang/kelas aset dan stres deterministik sudah diuji di SAKSI P0-C (`FR-RISK-20`). Dua akun tidak dianggap independen bila exposure-nya berkorelasi.

Angka 30% alokasi, batas rugi harian 5–10%, dan target scalping 2% adalah **asumsi awal pengguna yang wajib divalidasi** (Bab 15.1), bukan parameter operasional.

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-RISK-01 | P0-B | Master rules tertulis sebagai konfigurasi berversi yang tidak dapat diubah bot; perubahan hanya oleh pengguna dan tercatat di ledger. | Percobaan bot mengubah master rules ditolak dan tercatat. | Pengguna |
| FR-RISK-02 | P0-B | Ukuran posisi dihitung dari persentase risk budget dan jarak invalidasi, bukan lot flat. Alokasi, exposure/margin, `planned_risk`, `stressed_risk`, dan `actual_simulated_risk` dihitung dan dilaporkan terpisah; risiko aktual yang dapat melampaui budget akibat gap diakui eksplisit. | Kasus hitung cocok dengan rumus; laporan menyebut alokasi, exposure, dan tiga angka risiko terpisah; kasus gap melewati SL menunjukkan `actual_simulated_risk` > `planned_risk` tercatat apa adanya. | FE-06 |
| FR-RISK-03 | P0-B | Batas margin terpakai dikonfigurasi berversi (keputusan owner: alokasi 30% equity sebagai batas margin, 70% aman); angka 30% tetap asumsi yang divalidasi SAKSI. Entry yang membuat margin terpakai melewati batas ditolak. | Sinyal uji yang membuat margin terpakai melewati batas aktif ditolak (`REJECT`); nilai batas terbaca dari konfigurasi berversi. | Pengguna, Owner |
| FR-RISK-04 | P0-B | Batas rugi harian ditegakkan sebagai circuit breaker berbasis `Equity_start − Equity_now` sejak trading-day boundary eksplisit per akun (default kalender operasional broker; perubahan zona waktu dan DST dicatat; crypto 24/7 memakai boundary yang ditetapkan eksplisit). Status: normal; soft stop memblokir entry baru; hard stop memblokir entry baru dan menjalankan kebijakan pengurangan risiko (`OD-23`) di dalam envelope `FR-RISK-12`, bukan menutup semua posisi pada harga berapa pun. Untuk order manual, soft dan hard stop hanya memperingatkan (`FR-BOT-29`). Angka batasnya asumsi yang wajib divalidasi (`OD-03`). | Simulasi portfolio dengan posisi overlap (`SAKSI-C12`) mencapai soft stop menghentikan entry baru dan hard stop mengunci hari itu; perhitungan memakai equity termasuk floating; boundary DST diuji. | Pengguna (asumsi), Owner |
| FR-RISK-05 | P0-B | RR setiap sinyal dihitung setelah biaya dan wajib berada dalam batas master rules. RR struktur yang tidak layak sebelum biaya akun adalah `ABSTAIN_NO_SETUP` (Research); net RR setelah biaya akun di bawah minimum adalah `REJECT` per akun (Risk). | Sinyal uji dengan net RR akun di bawah minimum menghasilkan `REJECT` beralasan untuk akun itu tanpa menghapus Research Signal. | Pengguna, Owner |
| FR-RISK-06 | P0-B | SL diletakkan pada invalidasi struktur ditambah buffer spread/volatilitas. Bila sizing atau RR menjadi tidak layak untuk akun, keputusannya `REJECT` per akun, bukan menggeser SL agar muat. | Kasus SL lebar menghasilkan `REJECT` per akun, bukan SL yang dipersempit. | FE-22 |
| FR-RISK-07 | P1 | Partial TP dan trailing adalah hipotesis exit terpisah yang diuji SAKSI sebagai varian. Bila dipakai, keduanya hanya memperketat risiko; trailing tidak pernah memperlebar SL. Ambangnya adalah parameter berversi. | Urutan trailing pada kasus uji monoton memperketat; ambang tercatat sebagai versi parameter. | FE-23, Pengguna |
| FR-RISK-08 | P1 | Pemeriksaan operasional sebelum entry: spread, staleness data, latency, dan kesehatan provider/sekuritas; kegagalan salah satu memblokir sinyal eksekutabel. | Injeksi spread abnormal dan data basi memblokir sinyal. | PE-35 |
| FR-RISK-09 | P0-B | Model biaya per provider (spread aktual, komisi, swap rollover, slippage, contract size, ketentuan minimum; untuk saham juga komisi sekuritas, pajak, dan biaya bursa/kliring) dinyatakan eksplisit dan berversi, dipakai SAKSI maupun sizing. Biaya tidak diasumsikan nol. | Laporan hasil menyebut model biaya dan versinya; biaya nol hanya bila ketentuan provider membuktikannya. | Pengguna |
| FR-RISK-10 | P1 | Eksekusi hanya dengan token otorisasi single-use yang kedaluwarsa dan terikat pada hash keputusan (untuk order manual: hash permintaan pengguna, `FR-BOT-29`), akun, simbol, arah, volume maksimum, dan harga terburuk. | Uji pemakaian ulang dan expiry token menghasilkan penolakan tercatat. | FE-05 |
| FR-RISK-11 | P1 | Kill switch manual dan otomatis menghentikan **semua** entry baru, dari bot maupun order manual (K-23), membatalkan order entry yang belum terisi, mencabut token aktif, dan membutuhkan izin eksplisit pengguna untuk restart. Pemicu otomatis mencakup batas drawdown akun (`FR-RISK-18`). Status kill switch persisten: tidak ter-reset oleh restart aplikasi atau engine. | Aktivasi kill switch mencabut token, membatalkan order entry yang belum terisi, dan memblokir entry bot maupun manual sampai izin restart; restart engine tidak membuka kill switch. | FE-07, Owner |
| FR-RISK-12 | P1 | Emergency exit hanya berjalan di dalam envelope kebijakan yang disetujui pengguna; di luar envelope, sistem berhenti dan meminta keputusan pengguna. | Skenario di luar envelope menghasilkan penghentian dan permintaan keputusan, bukan order. | FE-09 |
| FR-RISK-13 | P1 | Alokasi modal antar-engine mengikuti bukti SAKSI di bawah master rules; engine terkarantina mendapat alokasi nol. | Laporan alokasi menunjukkan nol untuk engine terkarantina. | PE-34 |
| FR-RISK-14 | P1 | Reconciliation posisi/order antara state lokal dan broker/sekuritas berjalan berkala; mismatch memblokir entry baru sampai terselesaikan. | Injeksi mismatch memblokir entry dan tercatat. | PE-40 |
| FR-RISK-15 | P0-B | TP ditentukan dari struktur pasar atau hipotesis strategi (mis. level berikutnya, area likuiditas, volatilitas), bukan dari rasio tetap. Setelah biaya (spread, komisi, swap), TP wajib menghasilkan net RR ≥ minimum master rules; bila tidak, keputusannya `REJECT` per akun (`FR-RISK-05`). Net RR dan winrate minimum impas (`1 ÷ (1 + net RR)`) dihitung dan dilaporkan untuk setiap kandidat. **Pengecualian:** strategi yang mendeklarasikan jenis exit *signal reversal* di spesifikasinya (mis. trend following klasik) tidak wajib TP; pemeriksaan net RR untuk strategi tersebut diganti syarat lain (`OD-21`), dan timeout tetap menjadi batas atas holding (`SAKSI-C09`). | Kasus TP struktur dengan net RR akun di bawah minimum menghasilkan `REJECT`; strategi signal reversal tanpa TP diterima hanya dengan syarat pengganti tercatat; laporan kandidat memuat net RR dan winrate impas; mengubah asumsi spread mengubah net RR sesuai rumus. | Owner |
| FR-RISK-16 | P0-B | Risiko gabungan tanpa hitung ganda: posisi baru diterima hanya bila `Σ forward exposure posisi terbuka + planned_risk posisi baru ≤ batas hard − current loss`. Forward exposure dihitung dari harga sekarang, bukan dari entry. | Kasus posisi terbuka berfloating loss tidak menghitung floating loss dua kali; kasus melewati sisa kapasitas menghasilkan `REJECT`. | Owner |
| FR-RISK-17 | P0-B | Exposure dan leverage efektif milik AIGES diukur terpisah: gross, net, per instrumen, per mata uang, per kelas aset, dan `gross notional ÷ equity`. Batas leverage efektif dan batas margin diuji terpisah. Dua akun dengan equity sama tetapi margin requirement berbeda tidak dianggap berisiko sama. | Proposal yang melewati leverage efektif menghasilkan `REDUCE` ke ukuran valid terbesar atau `REJECT`; laporan memuat kelima ukuran exposure. | Owner |
| FR-RISK-18 | P0-C (simulasi) / P1 (runtime) | Drawdown akun tiga horizon: harian (equity awal hari), mingguan (equity awal minggu dengan boundary eksplisit), dan peak-to-trough (equity puncak tercatat). Mencapai batas memicu kill switch persisten (`FR-RISK-11`). | Simulasi mencapai batas tiap horizon memicu kill switch; status bertahan sesudah restart. | Owner |
| FR-RISK-19 | P0-B | `stressed_risk` ikut membatasi sizing, bukan hanya dilaporkan (rumus Bab 8.5). Stressed exposure posisi terbuka (dari harga sekarang ke harga keluar stres, memakai profil gap berversi yang berlaku) dan proposal baru diperiksa secara agregat terhadap budget stres portfolio. Profil gap tidak tersedia atau kedaluwarsa: `REJECT` untuk proposal pada instrumen itu, `HALT` bila menyangkut posisi terbuka. Pemeriksaan ini membatasi penerimaan posisi baru dan tidak otomatis menutup posisi lama. Kalibrasi G memakai data gap historis dengan metodologi terdokumentasi; G bukan jaminan kerugian maksimum. | Dua instrumen dengan jarak SL sama dan G berbeda mendapat lot berbeda; akumulasi stres beberapa posisi membatasi posisi baru; profil kedaluwarsa fail-closed. | Owner |
| FR-RISK-20 | P0-C | Batas cluster minimum berbasis exposure per mata uang/kelas aset dan skenario stres deterministik (mis. konsentrasi USD pada pair major). Crypto tidak otomatis satu cluster BTC. Korelasi dinamis adalah pengembangan berikutnya. Definisi cluster awal `OD-23`. | Tiga pair ber-USD searah yang melewati batas cluster menghasilkan `REDUCE`/`REJECT` untuk proposal baru. | Owner |
| FR-RISK-21 | P2 | Perlindungan sisi broker: dukungan protective order diverifikasi per provider/instrumen; order tidak dianggap terlindungi sebelum dikonfirmasi broker; bila perlindungan wajib tidak tersedia transaksi live ditolak; saat koneksi putus entry baru diblokir; setelah tersambung, rekonsiliasi posisi/order/SL (`FR-RISK-14`) dan emergency policy bila SL hilang (`FR-RISK-12`). SL broker bukan jaminan harga eksekusi. | Order tanpa konfirmasi proteksi berstatus tidak terlindungi; skenario koneksi putus memblokir entry; SL hilang memicu emergency policy. | Owner |
| FR-RISK-22 | P1.3 | Alert korelasi posisi: scheduler periodik menghitung korelasi rolling antar pasangan posisi terbuka (return sejak entry, window berversi). Melewati ambang berversi menghasilkan `CorrelationAlert` di ledger dan notifikasi operator. Alert bersifat informasi — tidak menutup posisi atau memblokir entry otomatis (keputusan owner). Melengkapi cluster risk `FR-RISK-20` yang dievaluasi saat entry. | Pasangan posisi yang korelasi rolling-nya melewati ambang menghasilkan alert tercatat; alert tidak mengubah posisi secara otomatis. | FR-RISK-20 |
| FR-RISK-23 | P1.2 | Partial position scaling hanya sah bila **sepenuhnya pra-rencana** di strategy spec sebelum posisi pertama dibuka: jumlah level, harga dan porsi risiko per level, kondisi validasi tiap level, dan batas total ≤ yang lolos Risk Engine saat sinyal pertama. SAKSI menilai seluruh rencana sebagai satu entitas; level yang kondisinya tidak terpenuhi dicatat sebagai partial fill beralasan, bukan dua sinyal independen. Tidak ada penambahan posisi diskresioner (`FR-BOT-03`, larangan averaging down). | Scaling tanpa rencana lengkap pra-deklarasi ditolak; total melebihi persetujuan Risk Engine awal ditolak; rencana dinilai sebagai satu entitas di SAKSI. | SAKSI-C11, FR-BOT-03 |
| FR-RISK-24 | P1.2 | Monitor konflik lintas strategi: sebelum sinyal dikirim ke Risk Engine, diperiksa apakah ada sinyal/posisi aktif strategi lain pada instrumen sama. Arah berlawanan diselesaikan deterministik lewat netting forecast tingkat portofolio (`FR-RESEARCH-11`) bila diaktifkan; bila tidak, `ConflictAlert` dicatat dan keputusan diserahkan owner. | Dua sinyal arah berlawanan pada instrumen sama memicu netting atau `ConflictAlert` tercatat; tidak ada eksekusi ganda yang saling meniadakan tanpa jejak. | FR-RESEARCH-21, FR-RESEARCH-11 |
| FR-RISK-25 | P1.3 | Adaptive cooldown per instrumen × strategi: engine melacak loss streak berjalan. Ambang cooldown **diturunkan dari distribusi streak historis dengan memperhitungkan jumlah trade yang sudah berjalan**, bukan dari peluang satu urutan tunggal. Cooldown adalah filter yang mengubah strategi, sehingga wajib dipra-registrasi dan diuji SAKSI (`SP-03`). Selama cooldown: rekaman berjalan, tidak ada sinyal baru untuk instrumen×strategi itu. | Ambang dikalibrasi dari distribusi streak dan jumlah trade (bukan 0,55^n urutan tunggal); perubahan ambang tercatat sebagai trial; rekaman berjalan selama cooldown. | FR-SAKSI-15, SP-03 |

### 8.6 FR-SAKSI — Simulator dan evidence

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-SAKSI-01 | P0-C | SAKSI mengikuti setiap sinyal sejak timestamp terbitnya memakai rekaman harga sesudah sinyal, tanpa entry nyata, sampai TP, SL, event exit strategi (`FR-RESEARCH-22`), timeout, expiry, atau invalidasi tercapai. | Hasil satu sinyal uji direkonstruksi penuh dari rekaman harga dan metadata. | PE-32, Pengguna |
| FR-SAKSI-02 | P0-C | Hasil sinyal dihitung setelah biaya realistis: spread aktual dari bid/ask, komisi asumsi provider, swap bila melewati rollover, dan slippage eksplisit. | Laporan menyebut komponen biaya dan asumsinya; mengubah asumsi komisi/swap/slippage mengubah hasil secara terprediksi. | FE-32, Pengguna |
| FR-SAKSI-03 | P0-C | SAKSI melaporkan expectancy dalam R, winrate, MFE, MAE, dan waktu mencapai hasil per instrumen, versi engine, pattern, regime, sesi, kelas event, market condition, dan asal instrumen (Discovery vs pilihan pengguna, karena pemilihan manual rawan bias seleksi); kohor Primary Signal Quality dan Primary Portfolio-Constrained dilaporkan terpisah. | Laporan kualitas terpotong menurut dimensi tersebut dan kedua kohor Primary. | FE-33 |
| FR-SAKSI-04 | P0-C | Urutan sentuhan TP vs SL ditentukan dari rekaman interval terkecil yang tersedia; bila tidak dapat ditentukan, hasil ditandai ambigu, bukan ditebak menguntungkan. | Kasus TP dan SL dalam satu bar besar menghasilkan status ambigu atau resolusi dari bar kecil. | FE-33 |
| FR-SAKSI-05 | P0-C | Setiap `SIGNAL_CANDIDATE` yang ditolak Risk (`REJECT`/`HALT`) atau Event (`LOCKOUT`) dinilai counterfactual dengan kontrak simulator yang sama dan dilaporkan terpisah dari sinyal yang lolos. ABSTAIN tidak dipaksakan menjadi simulasi trade; ia dicatat sebagai frekuensi/konteks. Kandidat yang lolos dinilai dalam dua kohor terisolasi (Primary Signal Quality dan Primary Portfolio-Constrained) dengan input, urutan, aturan fill, dan biaya yang sama; perbedaannya hanya penerapan Tier 2. | Laporan memisahkan hasil sinyal lolos, counterfactual kandidat ditolak, dan frekuensi ABSTAIN tanpa hasil trade sintetis. | FE-33, FE-31 |
| FR-SAKSI-06 | P0-C | Evidence ledger append-only menyimpan snapshot bukti, keputusan, transisi state, dan hasil akhir setiap sinyal; keputusan dapat direkonstruksi hanya dari ledger. | Rekonstruksi sampel hanya dari ledger menghasilkan keputusan yang sama. | FE-10, FE-11 |
| FR-SAKSI-07 | P0-C | Journal dan metrik hasil terhubung ke ledger melalui `signal_id`; tidak ada hasil tanpa sinyal dan tidak ada sinyal selesai tanpa hasil atau status ambigu. | Pemeriksaan integritas menemukan nol yatim pada kedua arah. | PE-33 |
| FR-SAKSI-20 | P0-C | SAKSI mendeteksi kualitas tick: feed terputus, timestamp tidak berurutan, tick duplikat, bid/ask tidak valid, lonjakan spread, dan selisih jam provider–recorder (`SAKSI-C14`). Bila celah membuat urutan level tidak dapat dipastikan, hasil berstatus tidak lengkap, bukan dianggap berhasil. | Injeksi setiap jenis cacat menghasilkan penanda tercatat; celah feed melintasi SL menghasilkan status tidak lengkap. | Owner |
| FR-SAKSI-21 | P0-C | Biaya terobservasi dipisahkan dari biaya estimasi (mis. swap historis yang direkonstruksi dari selisih suku bunga ditambah markup terukur). Setiap hasil berlabel sumber biayanya, dan analisis sensitivitas swap wajib dilaporkan pada beberapa tingkat asumsi. | Laporan memisahkan periode biaya terobservasi dan estimasi; sweep swap mengubah hasil secara terprediksi. | Owner |
| FR-SAKSI-22 | P0-C | Suite uji sintetis tiga kelompok (Synthetic Market, Synthetic Execution, Synthetic Portfolio) dengan seed deterministik dan expected result yang diturunkan matematis dari konstruksi skenario, dihitung evaluator referensi independen dan ditinjau owner sebelum dijalankan. Toleransi hasil statistik diturunkan dari distribusi yang dapat dihitung. Kontrol negatif dan pembanding nol ikut dijalankan. Perubahan suite memerlukan keputusan tercatat. | Implementasi SAKSI cocok 100% dengan expected result deterministik suite yang berlaku; mutasi wajib terdeteksi; hasil statistik berada dalam toleransi yang ditetapkan sebelumnya. | Owner |
| FR-SAKSI-23 | P0-C (desain), P1.4 (UI) | Heatmap keyakinan sinyal per regime × sesi × strategi dari data SAKSI (`FR-SAKSI-03`): expectancy dalam R dengan jumlah sampel dan interval ketidakpastian per sel. Heatmap adalah alat diagnosis, **bukan bukti edge per sel**: memilih sel terbaik sesudah melihat hasil adalah multiple testing dan tunduk pada `SP-03`. Taksonomi regime ditetapkan tertulis sebelum dipakai. | Setiap sel menampilkan jumlah sampel dan ketidakpastian; sel di bawah sampel minimum ditandai; laporan menyatakan heatmap tidak dipakai sebagai bukti edge per sel tanpa koreksi multiple testing. | FR-SAKSI-03, SP-03 |
| FR-SAKSI-24 | P1.3 | Drawdown fingerprint sebagai input drift monitor (`FR-SAKSI-15`) dan Strategy Health Monitor: distribusi kedalaman drawdown (R), distribusi recovery time, time-underwater, dan persentil drawdown berjalan terhadap distribusi historis. Melewati persentil tinggi menaikkan status `WATCH`/alert kontekstual — **bukan kill switch** (ambang absolut tetap `FR-RISK-18`). | Drawdown di atas persentil berversi menaikkan status tanpa menghentikan operasi; distribusi dikalibrasi dari data SAKSI; tidak menggantikan kill switch absolut. | FR-SAKSI-15, FR-RISK-18 |
| FR-SAKSI-25 | P1.3 | Atribusi performa strategi: laporan yang memisahkan kontribusi entry (harga sinyal vs fill), exit (MFE vs TP tercapai), biaya (`planned_risk` vs `actual_simulated_risk`), dan regime terhadap expectancy, dari data SAKSI yang sudah ada. | Laporan atribusi satu strategi memisahkan keempat kontribusi dengan angka dari ledger SAKSI; tuning parameter akibat atribusi tercatat sebagai trial baru. | FR-SAKSI-09 |
| FR-SAKSI-08 | P0-D | Validasi strategi memakai pemisahan in-sample/out-of-sample dan walk-forward dengan perlindungan lookahead; parameter yang dipilih dari data uji tidak dinilai pada data yang sama. | Laporan validasi menyebut jendela in/out dan membuktikan tidak ada data masa depan pada keputusan historis sampel. | FE-32 |
| FR-SAKSI-09 | P1 | Calibration Lab (sesudah baseline P0 terbukti) membandingkan kombinasi parameter berdasarkan hasil out-of-sample, korelasi antar-engine, drawdown, dan degradasi; kombinasi terbaik in-sample tidak otomatis dipromosikan. | Laporan kalibrasi menampilkan degradasi OOS dan alasan pemilihan/penolakan. | PE-08 |
| FR-SAKSI-10 | P1 | Profile/engine memiliki status promosi (research, shadow, demo, live, quarantined) dengan metrik validasi dan tanggal revalidasi; promosi tanpa metrik ditolak. | Percobaan promosi tanpa metrik validasi ditolak tercatat. | FE-34 |
| FR-SAKSI-11 | P1 | Mode observe dan shadow berjalan sebelum demo/live; tidak ada jalur dari research langsung ke live. | Konfigurasi yang melompat ke live ditolak gerbang mode. | FE-31 |
| FR-SAKSI-12 | P1 | Skenario uji pipeline mencakup penolakan Risk, expiry, replay, crash recovery, dan HOLD; kegagalan skenario memblokir promosi. | Suite skenario dijalankan dan hasilnya tercatat per skenario. | FE-38 |
| FR-SAKSI-13 | P1 | Monte Carlo dipakai sebagai stress distribusi hasil dan tail risk sesudah walk-forward, bukan penggantinya. | Laporan Monte Carlo merujuk hasil walk-forward dasarnya. | PE-11 |
| FR-SAKSI-14 | P1 | Strategy Lab menyediakan ruang uji hipotesis yang terhubung ke profile registry; hasil lab tidak mengubah profile aktif tanpa promosi tercatat. | Perubahan parameter di lab tidak mengubah profile aktif. | PE-09 |
| FR-SAKSI-15 | P1 | Drift monitor membandingkan kualitas berjalan terhadap baseline validasi; engine yang melewati batas drift masuk karantina dan kehilangan alokasi. | Injeksi degradasi memicu karantina tercatat. | FE-35, PE-53 |
| FR-SAKSI-16 | P1 / P2 | Rekam jejak terverifikasi: setiap Research Signal, termasuk ABSTAIN dan kandidat yang ditolak, dicatat sebagai record ber-hash dalam rantai append-only sebelum hasilnya diketahui. P1: rantai hash lokal dan alat verifikasi. P2: cap waktu bertanda tangan dari server AIGES dan kartu performa yang dapat dibagikan. Kartu yang dibagikan wajib memuat jumlah sampel, periode, versi strategi, model biaya, proporsi ambigu, dan pernyataan bahwa kinerja masa lalu bukan jaminan; `account_id`, saldo, dan nominal tidak ditampilkan kecuali pengguna memilihnya. | Mengubah, menghapus, atau menyisipkan record lama terdeteksi oleh verifikasi; kartu yang dibagikan dapat diverifikasi pihak ketiga tanpa akses ke akun pengguna; kartu tanpa sampel/periode/biaya ditolak dibuat. | Owner |
| FR-SAKSI-17 | P1 | Cermin trader: keputusan manual dan koreksi manusia (`FR-UX-04`) dinilai SAKSI dengan kontrak yang sama seperti engine. Laporan menunjukkan dampak koreksi (dalam R, setelah biaya) dibanding output engine, dipotong per jenis koreksi, sesi, instrumen, dan strategi, dengan jumlah sampel dan ketidakpastian. Pola dengan sampel kurang dari minimum ditandai "bukti belum cukup". | Laporan sampel memisahkan hasil engine, hasil koreksi, dan selisihnya; pola dengan sampel di bawah minimum tidak disajikan sebagai kesimpulan. | Owner |
| FR-SAKSI-18 | P1 | Nilai dari diam: laporan berkala hasil counterfactual dari ABSTAIN berkandidat, Event `LOCKOUT`, dan Risk `REJECT`/`HALT` — berapa R yang terselamatkan atau terlewat — dipisah per alasan penolakan. Hasil ini tidak pernah digabung ke expectancy sinyal eksekutabel (`SAKSI-C10`). `ABSTAIN_NO_SETUP` hanya dilaporkan sebagai frekuensi. | Laporan memisahkan hasil per alasan penolakan; total expectancy sinyal eksekutabel tidak berubah oleh laporan ini. | Owner |
| FR-SAKSI-19 | P1 | Edge per provider: expectancy setelah biaya dilaporkan per provider dan tipe akun memakai model biaya masing-masing, sehingga sinyal yang sama dapat dinilai layak di satu akun dan tidak layak di akun lain. | Satu set sinyal yang dinilai dengan dua model biaya provider menghasilkan dua laporan expectancy yang berbeda sesuai biayanya. | Owner |

#### 8.6.1 Kontrak simulator SAKSI (P0-C)

SAKSI tidak mengirim order nyata, tetapi wajib memiliki spesifikasi simulasi eksekusi yang lengkap. Prinsipnya: **asumsi fill tidak boleh optimistis; setiap ambiguitas diselesaikan konservatif dan dicatat pada hasil sinyal.** Perubahan kontrak ini adalah perubahan versi simulator, dan hasil versi lama tidak ditulis ulang.

| ID | Aturan | Isi |
|---|---|---|
| SAKSI-C01 | Titik keputusan, latency, model order | Sinyal terbit pada candle close (`FR-RESEARCH-04`). Model order hipotetis entry P0 adalah **limit order aktif sejak `waktu_penilaian_akun + latency` sampai expiry atau sampai pembatalan berlaku** (K-51; perubahan kontrak). Tanpa posisi lama strategi yang sama pada instrumen itu — termasuk di kohor Primary Signal Quality (`FR-SAKSI-05`) — `waktu_penilaian_akun = timestamp_sinyal` (perilaku sama seperti sebelumnya). Bila akun memegang posisi lama strategi yang sama pada instrumen itu, `waktu_penilaian_akun = waktu_penutupan_terkonfirmasi` (di SAKSI: waktu fill exit, SL, atau timeout); batas harga, SL, dan expiry tetap dari sinyal awal dan tidak dihitung ulang. Bila penutupan belum terkonfirmasi sampai expiry (24 jam sejak waktu sinyal pada strategi yang memakainya), atau `waktu_penilaian_akun + latency > expiry`, order tidak dibuat dan kesempatan akun itu hangus. Latency adalah parameter asumsi berversi dengan batas inklusif: quote/trade dengan waktu ≥ `waktu_penilaian_akun + latency` dapat mengisi order; quote bertimestamp sama diurutkan dengan nomor urutnya. Harga candle pemicu tidak pernah mengisi order. **Jenis order menentukan slippage:** limit tidak dikenai slippage merugikan dan tidak pernah terisi lebih buruk dari harga limit; market dan stop-market (exit SL, event exit, timeout) dikenai slippage merugikan berversi. Pembulatan tick/pip yang merugikan diterapkan. Long: entry di ask, exit di bid. Short: entry di bid, exit di ask |
| SAKSI-C02 | Entry zone dan bukti fill | Entry zone adalah rentang [batas bawah, batas atas]; untuk long batas atas adalah harga limit terburuk, untuk short batas bawah. Karena P0 tidak memodelkan antrean, fill limit diakui hanya bila quote yang dapat dieksekusi **menembus** limit minimal satu tick (BUY: ask ≤ limit − 1 tick; SELL: bid ≥ limit + 1 tick) pada resolusi rekaman yang tersedia. Bila order sudah *marketable* saat aktif, ia terisi di harga quote yang tersedia; bila order *menunggu* lalu tertembus (termasuk lewat gap), ia terisi di harga limit. Harga quote yang berada di luar zona pada sisi menguntungkan tetap mengisi order di harga quote dan ditandai `below_zone`/`above_zone` sebagai metadata kualitas eksekusi, tanpa mengubah harga fill dan tanpa mengeluarkan trade dari statistik. Harga pertama di luar zona pada sisi merugikan tidak membuat sinyal unfilled; order tetap aktif sampai expiry (inklusif) **atau sampai pembatalan berlaku** (K-51; mis. pembatalan `LOCKOUT` inklusif mulai `waktu_LOCKOUT + latency` seperti `SAKSI-C11`, atau pembatalan akibat pergantian arah). Sentuhan wick dalam satu bar OHLC tanpa bukti quote berstatus **unfilled**. Tidak terisi sampai expiry berarti **expired/unfilled**, terpisah dari status **dibatalkan (`CANCELLED`)** yang dilaporkan tersendiri; pembatalan gagal atau belum terkonfirmasi tidak boleh dilaporkan `CANCELLED`, dan fill yang datang tetap dicatat sebagai posisi |
| SAKSI-C03 | Urutan TP/SL dan batas OHLCV | Urutan ditentukan dari rekaman interval terkecil. Bila hanya OHLCV dan satu candle menyentuh TP maupun SL, atau SL dan event exit, diterapkan kebijakan deterministik konservatif **SL terlebih dahulu**, dicatat ambigu-konservatif. Harga keluar SL pada data bar-only adalah `min(SL, open) − slippage` untuk long (short dibalik) dengan waktu keluar pada close bar. Ini kebijakan, bukan bukti urutan pasar. Skenario TP-dulu boleh dilaporkan terpisah sebagai sensitivitas, tetapi expectancy utama tidak memakainya. Asumsi jalur intra-candle tidak dipakai untuk menguntungkan hasil |
| SAKSI-C04 | Gap melewati SL/TP | SL adalah stop-market: bila harga melompati SL, harga keluar adalah harga pertama yang dapat dieksekusi sesudah gap dikurangi slippage, bukan harga SL; kerugian dapat melebihi 1R. TP adalah limit yang menunggu: gap melewati TP keluar di harga TP, bukan harga sesudah gap |
| SAKSI-C05 | Batas eksekutabilitas per pasar/venue | Sinyal yang entry/SL/TP-nya tidak sesuai tick/pip, contract size, sesi, rollover, atau quote yang dapat dieksekusi ditandai tidak dapat dieksekusi. Pada saham, batas gerak, fraksi harga, lot, dan antrean/volume memakai ketentuan resmi bursa yang diverifikasi, bukan dari ingatan (ARA/ARB hanya contoh IDX). |
| SAKSI-C06 | Penghentian kuotasi dan suspensi | Penutupan pasar, rollover, penghentian kuotasi, dan suspensi terverifikasi adalah market state sah. Bila instrumen tidak dapat diperdagangkan saat posisi terbuka, posisi dibekukan tanpa fill/TP/SL/timeout, **exposure tetap dipertahankan**, harga terakhir dicatat sebagai **`stale_mark`**, dan ketidakmampuan menjual dibedakan dari perubahan nilai ekonomi. Saat dibuka kembali, `SAKSI-C04` berlaku. Sinyal yang terbit saat instrumen tidak dapat diperdagangkan diblokir (`LOCKOUT`/unfilled). |
| SAKSI-C07 | Kontinuitas harga dan corporate action | Perubahan contract specification dicatat effective-dated dan tidak diterapkan retrospektif diam-diam. Corporate action terverifikasi adalah event sah; informasi tidak lengkap ditandai tidak terverifikasi dan hasil terdampak ditandai. Harga adjusted dan unadjusted disimpan terpisah. Return dihitung pada basis konsisten: penyesuaian split/dividen/right issue diterapkan sama pada entry, SL, TP, dan harga penilaian, atau dihitung dari harga unadjusted ditambah hak/dividen yang benar-benar diterima. Lonjakan semu akibat corporate action tidak pernah dihitung sebagai profit/kerugian pattern. |
| SAKSI-C08 | Biaya transaksi | Setiap hasil memperhitungkan spread aktual lewat sisi bid/ask yang benar, komisi, swap bila melewati rollover, dan slippage eksplisit per instrumen/sesi, memakai model biaya berversi (`FR-RISK-09`). Swap dan rollover memakai profil instrumen/provider berversi (waktu dan zona rollover, DST, hari pembebanan dan multiplier, swap long/short, satuan, masa berlaku, provenance). PnL dalam mata uang kuotasi dikonversi ke mata uang akun: realized pada kurs waktu exit, floating pada setiap valuasi, sisi bid/ask mengikuti arah konversi, tanpa quote masa depan; tanpa quote konversi valid, valuasi ditandai tidak lengkap. Biaya nol hanya bila ketentuan provider membuktikannya. Expectancy utama adalah expectancy setelah seluruh biaya |
| SAKSI-C09 | Timeout dan expiry | Order aktif sampai expiry (inklusif) **atau sampai pembatalan berlaku** (K-51). Sinyal yang tidak terisi sampai expiry berstatus **expired/unfilled**, terpisah dari status **dibatalkan (`CANCELLED`)** (pembatalan yang gagal atau belum terkonfirmasi tidak dilaporkan `CANCELLED`). Posisi yang tidak mencapai TP/SL/event exit sampai horizon evaluasi ditutup sebagai market order pada quote pertama dengan waktu ≥ horizon (tanpa latency, karena horizon terjadwal), dikurangi slippage dan biaya keluar; **bila event exit dan timeout berlaku pada quote yang sama, event exit yang dicatat** (K-51). Hasil timeout dilaporkan sebagai kategori sendiri |
| SAKSI-C10 | Kohor Primary dan counterfactual | Primary Signal Quality dan Primary Portfolio-Constrained memakai kandidat, urutan, fill, horizon, dan biaya yang sama; Signal Quality tidak membaca/mengubah portfolio book dan bukan performa yang dapat direalisasikan. Hasil keduanya tidak digabung. Kandidat yang ditolak Risk/Event dinilai dengan kontrak yang sama persis dan dilaporkan terpisah, tidak pernah digabung ke expectancy sinyal eksekutabel. `ABSTAIN_NO_SETUP` tidak disimulasikan sebagai trade. |
| SAKSI-C11 | Exit dasar, event exit, dan varian | Exit dasar P0 adalah TP/SL/timeout tunggal ditambah **event exit strategi** (`FR-RESEARCH-22`), yang dieksekusi sebagai market order pada quote pertama dengan waktu ≥ waktu event + latency. Event duplikat, tidak berurutan, atau untuk posisi yang sudah tertutup tidak dieksekusi dan dicatat. Partial TP, trailing (`FR-RISK-07`), dan layering (entry bertahap beberapa leg) adalah varian P1 yang dinilai terpisah dengan parameter berversi; hasil varian tidak menggantikan hasil dasar dan tidak boleh dipilih sesudah melihat hasil |
| SAKSI-C12 | Portfolio simulation minimum | (a) Beberapa sinyal boleh aktif bersamaan selama master rules mengizinkan; sinyal baru dinilai terhadap keadaan portfolio saat itu (untuk strategi yang menunda penilaian sampai penutupan terkonfirmasi posisi lama strategi yang sama pada instrumen itu, `waktu_penilaian_akun` mengikuti `SAKSI-C01` dan K-51). (b) Modal tersedia dan exposure agregat dihitung dari seluruh posisi terbuka **sampai penutupan terkonfirmasi** (penerbitan event exit belum mengurangi exposure); entry yang melewati batas tetap `SIGNAL_CANDIDATE` dengan `REJECT` (atau `HALT` bila circuit breaker). (c) Floating dan realized PnL dihitung terpisah lalu digabung untuk daily loss limit; floating loss posisi lama masuk `current loss` sampai penutupan terkonfirmasi, lalu tercatat sebagai realized loss tanpa hitung ganda (`FR-RISK-04`, `FR-RISK-16`, K-51). (d) Urutan keputusan deterministik berdasarkan timestamp. Pada quote bertimestamp sama, urutan pemrosesannya adalah: (1) order lama — cek pembatalan berlaku (`waktu_LOCKOUT + latency ≤ t`, inklusif) dan expiry (`t > expiry`) sebelum pencocokan fill (`SAKSI-C02`, K-50, K-51); (2) semua penutupan terkonfirmasi posisi (SL, event exit, timeout); (3) penilaian akun yang jatuh pada timestamp itu dalam urutan tertulis `signal_id` yang tercatat di ledger (K-51); (4) order baru yang sudah aktif (`SAKSI-C01`). (e) Soft stop menghentikan entry baru dan hard stop mengunci hari itu berdasarkan akumulasi kerugian portfolio termasuk floating loss, dengan trading-day boundary eksplisit (`FR-RISK-04`). (f) Proposal baru dinilai terhadap risiko gabungan, leverage efektif, cluster, dan stres (`FR-RISK-16`, `17`, `19`, `20`) dengan keputusan `ALLOW`/`REDUCE`/`REJECT`/`HALT` (Bab 8.5). Ini simulasi posisi simultan minimum, bukan portfolio optimizer. |
| SAKSI-C13 | Rekonstruksi dan Pre-Signal Observation Snapshot | Untuk setiap sinyal, ledger menyimpan: (a) **Pre-Signal Observation Snapshot** yang benar-benar tersedia saat keputusan (bid/ask & spread, timestamp sumber dan terima, harga terakhir dan candle yang tersedia, kondisi instrumen/sesi, data freshness, versi Research Engine dan input), berasal dari recorder yang berjalan sebelum sinyal; bila tidak tersedia, ditandai sebagai keterbatasan evidence, bukan dikarang retrospektif; (b) metadata sinyal, versi engine dan simulator, model biaya dan versinya, rekaman harga sesudah sinyal, harga isi dan alasan fill/unfilled, urutan TP/SL/timeout dan status ambigu, komponen biaya, dan hasil akhir dalam R dan mata uang. Pihak ketiga yang hanya memegang ledger dan rekaman harga harus memperoleh hasil yang sama persis. |
| SAKSI-C14 | Kualitas tick dan celah feed | Quote duplikat, tidak valid (bid ≥ ask, nol, negatif), dan tidak berurutan disaring dan dicatat; lonjakan spread dan selisih jam provider–recorder ditandai. Ambang celah feed dikonfigurasi per instrumen. Bila level SL/TP berada di antara harga sebelum dan sesudah celah yang bukan penutupan pasar, hasil berstatus tidak lengkap (`FR-SAKSI-20`) |
| SAKSI-C15 | Satuan R | R = total PnL setelah biaya ÷ `planned_risk` saat sizing (dihitung dari harga entry terburuk). R yang dihitung dari harga fill boleh dilaporkan sebagai diagnostik di kolom terpisah dan tidak dicampur dalam satu statistik |

### 8.7 FR-BOT — Bot Engine Manager, bot per-job, dan eksekusi

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-BOT-01 | P0-B | Tim/petugas research forex, saham, dan crypto menjalankan discovery, technical, fundamental, news/event, sentiment (sebagai hipotesis), dan evaluator di atas layanan bersama; tidak ada tim/petugas research yang memiliki jalur order. Kontrak peran dan format laporan berlaku sejak fondasi. | Laporan sampel dari tiga kelas memakai format bersama; pemeriksaan izin menunjukkan research tidak dapat mengirim order. | Owner |
| FR-BOT-02 | P0-B | Bot Engine Manager mengatur prioritas, pembagian tugas, jadwal berdasarkan ketersediaan pasar, pemeriksaan ulang, dan koordinasi lintas pasar; pengguna dapat start/stop/membatasi. Worker (Discovery, Research) juga dapat dipanggil langsung oleh pengguna dengan kontrak input/output dan provenance yang sama seperti bila dipanggil controller (Bab 7.4). Manager tidak mengirim order, tidak memaksa sinyal, dan tidak melewati Event/Risk. | Skenario pasar tutup mengubah tugas menjadi evaluasi/persiapan; crypto tetap dipantau 24/7; percobaan Manager melewati lockout/risk ditolak tercatat. | Owner |
| FR-BOT-03 | P1 | Bot Trading/Worker menjaga sinyal/posisi sebagai state hidup: watcher, updater, position manager, dan safeguard. Averaging melawan posisi, revenge trading, dan mengejar harga dilarang oleh rules worker. | Skenario averaging/revenge ditolak worker tercatat. | FE-27 |
| FR-BOT-04 | P0-B | Setiap tim/petugas/bot terdaftar dengan identitas, kelas pasar, cakupan instrumen/venue, izin, heartbeat, lifecycle, versi aturan, dan batas sumber daya; yang tidak terdaftar tidak menerima job. Cakupan universal tidak berarti setiap petugas berwenang atas semua pasar. | Job untuk petugas tak terdaftar/di luar izin ditolak; registry menunjukkan cakupan dan status tiap tim. | Owner |
| FR-BOT-05 | P0-B | Kontrak job dan laporan antar-tim beridentitas, berversi, berexpiry, membawa hash payload, alasan prioritas, bukti pendukung/penentang, sumber/timestamp, dan referensi evidence; perintah tanpa otorisasi jelas ditolak. Job mendukung idempotency, retry terbatas untuk kegagalan transien, timeout, pembatalan kooperatif, dan heartbeat. | Laporan tanpa alasan/sumber/hash ditolak; kasus idempotency/retry/timeout/cancel lulus; laporan lengkap dapat direkonstruksi dari evidence. | Owner |
| FR-BOT-06 | P1 | Safeguard berespons bertingkat: watch, block entries, reduce exposure, emergency exit, kill switch; kill switch otomatis tidak menunggu Leader. | Kondisi tidak wajar menaikkan respons bertingkat dan kill switch berjalan tanpa Leader. | FE-30 |
| FR-BOT-07 | P1 | Entry hanya di dalam entry zone dan tidak melewati harga terburuk yang diizinkan; harga yang sudah lari menghasilkan pembatalan, bukan pengejaran. | Harga uji melewati harga terburuk membatalkan entry. | FE-21 |
| FR-BOT-08 | P1 | Time stop dan regime invalidation exit menutup tesis yang tidak bergerak dalam horizonnya atau yang regime-nya batal. | Sinyal melewati horizon tanpa hasil ditutup time stop tercatat. | FE-24 |
| FR-BOT-09 | P1 | Startup fail-closed: menyalakan sistem tidak otomatis mengaktifkan bot atau entry; aktivasi membutuhkan tindakan eksplisit. | Restart uji menghasilkan state non-aktif sampai aktivasi eksplisit. | FE-36 |
| FR-BOT-10 | P1 | Dry-run integrasi membuktikan tidak ada jalur order yang melewati otorisasi Risk; jalur bypass yang ditemukan memblokir promosi. | Uji bypass terdeteksi dan memblokir promosi. | FE-39 |
| FR-BOT-11 | P1 | Control center menampilkan status bot, sinyal hidup, alasan accept/reject/ABSTAIN/lockout, risk monitor, dan journal. UI tidak menyediakan cara apa pun agar bot melewati Event Gate, Risk Engine, atau token otorisasi. Order manual pengguna diatur `FR-BOT-29`. | Operator dapat melihat alasan keputusan; tidak ada kontrol UI yang membuat order bot terkirim tanpa verdict Event/Risk dan token. | FE-43, PE-52 |
| FR-BOT-12 | P1 | Alert operator (mis. Telegram/Discord) menyampaikan status safeguard dan kejadian penting; alert bukan otoritas eksekusi. | Kejadian safeguard menghasilkan alert tanpa order. | PE-31 |
| FR-BOT-13 | P1 | Exit planner dan retry terencana: retry tidak membabi buta pada status order unknown; status unknown memicu reconciliation dulu. | Status unknown memicu reconciliation, bukan order ulang. | PE-39 |
| FR-BOT-14 | P1 | Feature flag kemampuan tercatat dan berversi; mengaktifkan kemampuan adalah perubahan konfigurasi teraudit. | Aktivasi flag tercatat dengan versi dan pelaku. | PE-46 |
| FR-BOT-15 | P1 | Preferensi akun/instrumen operator tersimpan tanpa membawa workspace bawaan yang sensitif. | Instalasi bersih tidak memuat akun/preferensi pihak lain. | PE-47 |
| FR-BOT-16 | P1 | Koordinasi provider terpusat; ranking provider berdasarkan bukti kualitas data/eksekusi yang tercatat, bukan klaim. | Laporan ranking merujuk metrik tercatat per provider. | PE-24 |
| FR-BOT-17 | P1 | Kontrak adapter provider seragam (account, quote, bars, positions, orders, submit, cancel, amend, reconciliation) dengan contract test per provider/sekuritas. | Contract test lulus/gagal tercatat per provider sebelum adapter dipakai. | PE-54 |
| FR-BOT-18 | P2 | Adapter MT5, bila dipilih, dibangun orisinal dengan autentikasi, heartbeat, dan fail-closed; mengakui ketergantungan pada terminal MT5 (di Linux melalui Wine, bukan native) dan tidak diekspos ke internet publik. | Uji putus heartbeat menghasilkan fail-closed; tidak ada listener publik. | FE-41, PE-26 |
| FR-BOT-19 | P2 | Backend lokal terpisah dari UI dengan health check; teknologi backend dipilih ulang, bukan warisan stack referensi. *Pemisahan engine dan UI sudah diwajibkan lebih awal oleh `FR-PLAT-01` (P0-A) dan `FR-PLAT-02` (P1); requirement ini tersisa untuk health check dan status jujur di UI pada tahap eksekusi.* | Kegagalan backend terdeteksi dan UI menampilkan status jujur. | PE-02 |
| FR-BOT-20 | P2 | Jalur AI/MCP, bila ada, hanya untuk observasi dan analisis; tidak memiliki otoritas order di luar token Risk. | Permintaan order lewat AI/MCP tanpa token ditolak. | PE-29 |
| FR-BOT-21 | P1 | Satu tampilan untuk semua pengguna, tanpa mode Master atau Beginner (K-22). Cara pakai per tahap dan full-auto memakai Research Engine, Research Report, evidence, Event Gate, dan Risk Engine yang sama (Bab 7.9). Cara pakai tidak membuat engine kedua, mengubah kesimpulan Research, melonggarkan master rules, atau membuka bypass Event/Risk/order bagi bot. | Tidak ada sakelar mode di UI; skenario sama pada kedua cara pakai menunjukkan identitas Research/Event/Risk, evidence, dan penyajian yang sama; percobaan bypass oleh bot ditolak tercatat. | Owner |
| FR-BOT-22 | P2 | Adapter eksekusi pertama adalah **Exness Trader API** resmi. Adapter memakai penandatanganan request sesuai spesifikasi Exness, idempotency key untuk setiap order, pelacakan `operation_id`, dan stream event server; status order yang tidak pasti memicu rekonsiliasi, bukan order ulang. API key disimpan di credential store OS dengan scope dan allowlist IP seminimal mungkin. Kapabilitas data dan eksekusi (riwayat candle, bid/ask, order type, akses demo, rate limit) diperiksa dan dicatat sebelum dipakai. MT4/MT5 (`FR-BOT-18`), Finex, dan OANDA menyusul di belakang kontrak adapter yang sama (`FR-BOT-17`). | Contract test place/cancel/status/rekonsiliasi lulus pada akun uji yang disetujui pengguna; status unknown memicu rekonsiliasi; API key tidak muncul di log atau konfigurasi teks biasa; laporan kapabilitas tercatat. | Owner |
| FR-BOT-24 | P2 | Sinkronisasi read-only posisi yang dibuka manual di luar AIGES, bila provider mendukungnya. Sinkronisasi tidak dianggap bukti bahwa seluruh entry manual terdeteksi; bila provider tidak menyediakan data yang memadai, posisi berstatus "belum tersinkronisasi", bukan dianggap tidak ada, dan Risk memperlakukannya fail-closed. | Posisi manual pada provider yang didukung muncul read-only; provider tanpa dukungan menampilkan status belum tersinkronisasi. | Owner |
| FR-BOT-25 | P2-E2 | Dashboard kesehatan bridge MT5: EA mengirim heartbeat tiap N detik (berversi) berisi timestamp, simbol/timeframe chart, status AutoTrading, latency pesan terakhir, dan status koneksi terminal ke broker. Heartbeat hilang 3× interval → `HEARTBEAT_LOST`: order baru lewat bridge diblokir, alert ke operator, event di ledger. Merinci `FR-BOT-18` dan `NFR-04`. | Heartbeat berhenti memicu `HEARTBEAT_LOST`, memblokir order, dan alert tercatat; dashboard menampilkan heartbeat terakhir, latency, status AutoTrading, dan koneksi broker. | FR-BOT-18, NFR-04 |
| FR-BOT-26 | P2-E1 | Rapor kualitas eksekusi diperluas (`FR-BOT-23`): distribusi slippage per bucket (sesi, ukuran order, tipe market/limit), fill rate limit order per sesi/instrumen, distribusi latency P50/P95/P99 submission→ack, dan requote/reject rate. Output menjadi input revisi model biaya berversi (`FR-RISK-09`). | Rapor memuat distribusi slippage/latency per bucket (bukan hanya rata-rata) dan fill/requote rate; revisi model biaya dapat menambahkan parameter per sesi dari rapor ini. | FR-BOT-23, FR-RISK-09 |
| FR-BOT-27 | P2-E1/E2 (PoC dulu) | MT5 sebagai jembatan provider, hybrid tanpa bundling: deteksi MT5 terpasang; bila tidak ada, AIGES mengunduh installer resmi dan memasang mode portable di luar Program Files, tanpa mem-bundel `terminal64.exe`. Kredensial broker di OS credential store (tidak pernah teks biasa); token MCP dari UI/pengaturan MT5, bukan dari memori proses. Adapter berada di engine; tools order wajib lewat Event Gate, Risk Engine, dan token otorisasi (`FR-BOT-18`). Path portable per OS mengikuti `FR-BOT-28`. Tools MCP baca lewat allowlist (deny-by-default), versi server MCP dikunci; cara memperoleh API key MCP di VPS dibuktikan di PoC-11. Aktivasi menunggu PoC: idempotensi order, status/heartbeat, stabilitas antar-versi, koeksistensi dengan engine-as-service, dan kejelasan lisensi MetaQuotes/Exness. | PoC membuktikan idempotensi order, heartbeat, dan koeksistensi service sebelum aktivasi; tidak ada jalur order yang melewati gerbang; token tidak dibaca dari memori proses; binary tidak di-bundel. | FR-BOT-18, OD-16, FR-BOT-28, PoC-11 |
| FR-BOT-28 | P2-E2 (PoC dulu) | Manajemen akun MT5 dari UI AIGES (keputusan owner K-3, K-4): mode Managed (satu instance terminal per akun; pakai instalasi MT5 yang ada bila tersedia, bila tidak pasang portable dari installer resmi di data dir AIGES per OS: Windows `%LOCALAPPDATA%\AIGES\mt5\<akun>\`, Linux (Wine) `~/.local/share/aiges/mt5/<akun>/`) dan mode Attach (sinkron dari terminal yang sudah login tanpa login ulang; AIGES tidak membaca, menyalin, atau mendekripsi file akun tersimpan MT5). Kredensial login dikirim satu arah (write-only) lewat Engine API terautentikasi ke bridge, dipakai untuk login terminal, lalu dibuang dari memori AIGES; penyimpanan dilakukan terminal MT5 milik pengguna di mesin lokal/VPS pengguna, tidak pernah oleh AIGES. Tambah akun dan enable Algo Trading lewat approve gate dan tercatat di ledger (login, server, perangkat, pengguna, waktu) tanpa password. Batas jumlah instance per mesin dari hasil PoC-11. | Password tidak ditemukan di DB, config, log, report, ledger, maupun memori proses AIGES setelah login; tambah akun dan enable trading ditolak tanpa approval; mode Attach tidak membuka file akun MT5; instance per akun terisolasi dan dibatasi hasil PoC-11; order setiap akun tetap lewat Event Gate, Risk Engine, dan token otorisasi. | FR-BOT-18, FR-BOT-25, FR-BOT-27, PoC-11 |
| FR-BOT-29 | P1 (tiket dan peringatan, tanpa order nyata) / P2 (pengiriman) | Order manual (keputusan owner K-21, K-23): pengguna dapat membuka, mengubah, dan menutup posisi sendiri dari UI lewat Engine API. **(a) Batas risiko dan event hanya memperingatkan:** risiko per posisi, risiko gabungan, stres (`FR-RISK-19`), cluster (`FR-RISK-20`), margin, leverage, exposure, net RR, soft/hard stop harian (`FR-RISK-04`), dan `LOCKOUT`. Batas yang tidak bisa dihitung, misalnya karena profil gap tidak ada, disebut tidak bisa dihitung. Peringatan menyebut batas yang dilewati, rugi bila kena stop loss dalam uang dan persen, dan event terdekat; order terkirim setelah pengguna mengonfirmasi. **(b) Membuka posisi baru atau menambah posisi tetap ditolak bila:** kill switch aktif (`FR-RISK-11`), termasuk yang dipicu batas drawdown `FR-RISK-18`, equity atau exposure tidak valid, data harga basi atau provider tidak sehat (`FR-RISK-08`), mismatch rekonsiliasi (`FR-RISK-14`), heartbeat bridge hilang (`FR-BOT-25`), lisensi menghentikan entry baru (`FR-PLAT-04`), parameter tidak valid, margin tidak cukup, dan status order sebelumnya tidak diketahui. **(c) Menutup atau mengecilkan posisi dan memperketat stop loss** tidak dihalangi (a) maupun (b), kecuali secara teknis tidak bisa dikirim: provider terputus atau status order sebelumnya belum diketahui. Melebarkan atau menghapus stop loss dinilai seperti (a), dan ditolak saat kill switch aktif. **(d) Asal order:** token bertanda `MANUAL` terikat pada hash permintaan pengguna beserta verdict dan peringatan yang ditampilkan, hanya terbit dari tindakan pengguna di client terautentikasi, dan tidak bisa diminta bot, worker, AI, atau MCP. Proposal bot yang disetujui di L2 tetap berasal dari bot dan ditolak bila melanggar. **(e) Akun live** boleh dipakai setelah seluruh acceptance ini terbukti di akun demo; tidak menunggu promosi strategi bot (`PR-01`). | Untuk setiap batas di (a): peringatan tampil, order terkirim hanya setelah konfirmasi, dan ledger memuat verdict, peringatan, dan pengguna; order bot dengan pelanggaran yang sama ditolak. Untuk setiap kondisi di (b): posisi baru ditolak dengan alasan, sedangkan menutup posisi tetap berhasil selain untuk penghalang teknis di (c). Melebarkan stop loss memunculkan peringatan, dan ditolak saat kill switch aktif. Token `MANUAL` dari bot, worker, AI, MCP, atau persetujuan L2 ditolak tercatat. Akun live terkunci sampai bukti demo tercatat. | FR-BOT-11, FR-RISK-10, FR-RISK-11, FR-SAKSI-17 |
| FR-BOT-23 | P2 | Rapor eksekusi: setiap order nyata dibandingkan dengan fill yang diharapkan SAKSI pada sinyal yang sama (harga, slippage, latency, requote/reject), lalu dirangkum per provider, instrumen, dan sesi. Selisih dipakai untuk mengoreksi model biaya (`FR-RISK-09`) sebagai versi baru, bukan menimpa versi lama. | Laporan memuat selisih fill per order dan ringkasan per provider; koreksi model biaya tercatat sebagai versi baru. | Owner |

### 8.8 FR-UX — Signal Card, level otomasi, dan cara pakai

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-UX-01 | P0-B (data) / P1 (tampilan) | Setiap Trade Proposal menghasilkan Signal Card dengan field Bab 7.10, satu kartu per akun. Field yang tidak tersedia ditampilkan `null`/`not_applicable` beralasan, bukan dikarang. Kartu menampilkan status promosi strategi dan asal instrumen. Tombol "Pakai sinyal" di L1 hanya mengisi tiket order atau menyalin parameter untuk entry manual pengguna (Bab 7.10). | Kartu sampel dari satu sinyal untuk dua akun menunjukkan lot, margin, risiko, dan budget yang dihitung terpisah per akun; semua field terisi atau beralasan. | Owner |
| FR-UX-02 | P1 (L0–L1) / P2 (L2–L3) | Level otomasi L0–L3 ditetapkan per akun (Bab 7.10). Akun baru default L1 di demo. L2/L3 hanya untuk versi strategi yang lolos promosi (`PR-01`); L3 live hanya setelah aktivasi eksplisit pengguna. Kill switch tersedia di setiap level. Level otomasi tidak melonggarkan master rules dan tidak melewati Event/Risk. Di L2, "Pakai sinyal" mengirim proposal ke jalur persetujuan yang melalui Event Gate dan Risk Engine. Sebelum ada strategi yang lolos promosi, akun hanya berjalan di L0 atau L1. | Akun baru berstatus L1 demo; percobaan L3 dengan strategi yang belum dipromosikan ditolak tercatat; kill switch menghentikan entry di semua level. | Owner |
| FR-UX-03 | P2 | Cara pakai full-auto: setup terpandu, preset master rules konservatif, pernyataan risiko yang wajib disetujui, mulai di demo, hanya strategi yang lolos promosi, daily stop aktif, dan laporan harian sederhana tentang apa yang dilakukan bot dan alasannya. Pengguna dapat menghentikan bot kapan saja. | Setup tidak dapat dilewati tanpa persetujuan risiko; preset tidak dapat melebihi master rules; laporan harian menautkan setiap transaksi ke evidence. | Owner |
| FR-UX-04 | P1 | Cara pakai per tahap: pengguna dapat meninjau, menyetujui, atau mengoreksi hasil Discovery, analisis, sinyal, dan Trade Proposal. Koreksi dicatat sebagai keputusan manusia terpisah beserta alasannya, tanpa menimpa output engine. SAKSI melaporkan hasil engine dan hasil yang dikoreksi secara terpisah. Koreksi tidak dapat melonggarkan master rules atau melewati Event/Risk. | Koreksi sampel tersimpan sebagai record terpisah yang merujuk output engine; laporan SAKSI menampilkan dua hasil; koreksi yang melanggar master rules ditolak. | Owner |
| FR-UX-05 | P1 | Mode belajar: pengguna dapat menebak keputusan (naik, turun, atau diam) sebelum melihat keputusan engine, lalu melihat alasan engine dan hasil SAKSI. Tebakan disimpan terpisah, dinilai dari waktu ke waktu, dan tidak pernah memengaruhi keputusan engine atau eksekusi. | Tebakan tersimpan sebagai record terpisah; keputusan engine pada sinyal yang sama tidak berubah; laporan perkembangan tebakan tersedia. | Owner |
| FR-UX-06 | P1 | Peluang akun bertahan: dari distribusi hasil out-of-sample strategi aktif dan rules akun, sistem menampilkan estimasi peluang akun mengalami drawdown tertentu dalam periode tertentu (`FR-SAKSI-13`). Estimasi selalu disertai asumsi, jumlah sampel, dan pernyataan bahwa itu bukan jaminan. Tanpa sampel yang cukup, estimasi tidak ditampilkan. | Mengubah risiko per trade mengubah estimasi sesuai simulasi; estimasi tanpa sampel cukup tidak tampil; asumsi tercantum. | Owner |
| FR-UX-07 | P1.3 (CLI), P1.4 (UI) | Research Replay Mode: antarmuka yang memutar ulang **proses keputusan** dari Evidence Ledger secara kronologis (waktu, input tersedia, keputusan Research/Event/Risk, alasan per keputusan, hasil SAKSI), melengkapi replay data+keputusan `FR-DATA-08` dan rekonstruksi `SAKSI-C13`. Menjelaskan juga dalam bahasa sederhana "mengapa engine diam". | Replay satu hari menampilkan urutan keputusan dengan konteks dan alasan; untuk rentetan ABSTAIN, alasan (gate/data/RR) terlihat; tidak mengubah ledger. | FR-DATA-08, FR-UX-03 |

### 8.9 FR-PLAT — Platform, runtime, dan distribusi

| ID | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|
| FR-PLAT-01 | P0-A | Engine berjalan headless tanpa UI dan tetap bekerja saat UI ditutup: recording, research, job, dan SAKSI tidak bergantung pada proses UI. | Menutup/membuka UI tidak menghentikan rekaman atau job; tidak ada gap rekaman akibat UI. | Owner |
| FR-PLAT-02 | P1 | UI terhubung ke engine hanya lewat satu API berversi yang dapat dipakai lokal maupun jarak jauh. Akses jarak jauh wajib TLS dan autentikasi; default hanya lokal (`NFR-08`). UI tidak mengakses database atau logika internal engine secara langsung. | UI lokal dan jarak jauh memakai API yang sama; koneksi jarak jauh tanpa autentikasi ditolak. | Owner |
| FR-PLAT-03 | P1 / P2 | Target platform: engine di Windows dan Linux (desktop atau server milik pengguna, sebagai service OS); UI client di Windows, Linux, dan Android. | Build dan smoke test per platform target tercatat; engine kembali berjalan setelah restart OS sebagai service. | Owner |
| FR-PLAT-04 | P2 | Server lisensi: binary memvalidasi lisensi ke server AIGES. Server hanya menyimpan data akun pengguna dan lisensi, tidak pernah kredensial broker atau data trading. Lisensi tidak valid atau server tidak terjangkau menghentikan entry baru setelah masa tenggang yang ditetapkan, tetapi tidak meninggalkan posisi terbuka tanpa pengelolaan. | Uji lisensi kedaluwarsa menghentikan entry baru tanpa meninggalkan posisi terbuka; audit server tidak menemukan kredensial broker. | Owner |
| FR-PLAT-05 | P2 | Rilis binary ditandatangani (code signing Windows, APK signing Android); auto-update hanya menerima paket bertanda tangan; setiap rilis menyertakan EULA dan notice lisensi pihak ketiga. | Paket tanpa tanda tangan valid ditolak updater; artefak rilis memuat EULA dan notice lisensi. | Owner |
| FR-PLAT-06 | P1 | Profil koneksi client ↔ engine (keputusan owner K-2): client menyimpan profil (nama, base URL, pin sertifikat/CA, token perangkat) di penyimpanan aman platform; tidak ada base URL yang di-hardcode di binary. Jalur yang didukung: loopback (UI di mesin yang sama), LAN atau Tailscale (engine di PC pengguna), VPS lewat Tailscale (jalur utama), atau VPS lewat domain publik di belakang reverse proxy TLS dengan token perangkat (mTLS dianjurkan). Engine tidak membuka Engine API langsung ke internet publik; koneksi remote tanpa TLS ditolak client dan engine. Transport tetap ADR-029; MCP bukan jalur UI↔engine. | Uji koneksi pada keempat jalur; client menolak base URL `http://` non-loopback; pemeriksaan binary/config tidak menemukan base URL tertanam; profil dapat diganti tanpa rilis ulang. | FR-PLAT-02, NFR-08, ADR-029, TO-05 |

---

## 9. Kebutuhan Non-Fungsional

NFR diberlakukan bertahap (ADR-027):

| Status | Makna |
|---|---|
| `REQUIRED` (Tier 1) | Kontrak dasar yang berlaku sejak P0. |
| `PHASE_GATED` (Tier 2) | Wajib selesai sebelum fase/fitur terkait diaktifkan; bukan blocker P0 sebelum fase itu. |
| `SCALE_TRIGGERED` (Tier 3) | Ditetapkan setelah kebutuhan skala terbukti melalui pengukuran. |
| `VERIFIED` | Acceptance terbukti dengan evidence yang diperiksa; tidak diberikan hanya karena requirement tertulis atau kode tersedia. |

- Fail-closed bersifat proporsional: keputusan berisiko tidak boleh berjalan dengan state invalid, tetapi kegagalan satu operasi tidak otomatis menghentikan seluruh sistem tanpa alasan.
- Target numerik Tier 2/Tier 3 wajib didukung dossier pengukuran: workload/dataset, lingkungan, versi kode/konfigurasi, metode, hasil aktual, target, dan keterbatasan. Tanpa dossier, target hanya `proposed`.
- Parquet/DuckDB tidak otomatis wajib; penggunaannya mengikuti workload dan keterbatasan SQLite yang terukur.

| ID | Tier / status | Fase | Requirement | Acceptance | Ref |
|---|---|---|---|---|---|
| NFR-01 | Tier 1 / `REQUIRED` | P0-A | Secret, token, dan kredensial tidak pernah disimpan sebagai teks biasa di konfigurasi, tutorial, journal, laporan, atau artefak rilis; tidak ada file token backup di paket. Secret hanya di credential store sistem operasi. | Audit artefak dan workspace menemukan nol secret teks biasa; pemindaian pola kredensial bersih. | PE-45 (larangan), FE-53 |
| NFR-02 | Tier 1 / `REQUIRED` | P0-A | Artefak rilis tidak membawa output build terduplikasi (bin/obj, Debug/Release ganda, multi-architecture tak perlu) dan daftar isinya dapat diaudit sebelum rilis. | Daftar isi artefak diperiksa terhadap checklist packaging bersih. | PE-44 (larangan) |
| NFR-03 | Tier 2 / `PHASE_GATED` | P1 | Token antarbot berumur pendek dan berscope sempit; secret tidak masuk journal atau laporan. Gerbang: sebelum Manager multi-agent/eksekusi. | Token kedaluwarsa ditolak; journal sampel bebas secret. | FE-53 |
| NFR-04 | Tier 1 / `REQUIRED` | P0-A | Fail-closed proporsional pada data basi dan state tidak terverifikasi: operasi terdampak berhenti/ditolak dan sinyal eksekutabel tidak terbit dari state invalid. Mismatch reconciliation adalah perilaku P1 (`FR-RISK-14`), bukan syarat gerbang P0. | Injeksi data basi dan state tak terverifikasi menghasilkan penghentian tercatat. | FE-13, PE-35, PE-40 |
| NFR-05 | Tier 1 / `REQUIRED` | P0-C | Setiap keputusan, transisi state, perubahan konfigurasi, dan hasil dapat ditelusuri ke record ledger beridentitas dan bertimestamp. | Sampel keputusan direkonstruksi hanya dari ledger. | FE-10, FE-11 |
| NFR-06 | Tier 2 / `PHASE_GATED` | P1 | Pemisahan riset dan eksekusi ditegakkan oleh izin, bukan konvensi: komponen riset tidak memiliki kredensial atau jalur order. Gerbang: sebelum permission system/eksekusi. | Pemeriksaan izin komponen riset menunjukkan tidak ada jalur order. | FE-03 |
| NFR-07 | Tier 1 / `REQUIRED` | P0-A | Kegagalan perekaman harga terdeteksi dan tercatat sebagai gap; gap tidak diisi data karangan. | Simulasi putus feed menghasilkan gap tercatat tanpa data pengisi. | PE-23 |
| NFR-08 | Tier 2 / `PHASE_GATED` | P1 | Komponen lokal yang melayani UI/adapter hanya mendengarkan antarmuka lokal kecuali ada keputusan eksplisit pengguna dengan autentikasi. Gerbang: sebelum Engine API (`FR-PLAT-02`) atau listener lain dibuka. | Pemeriksaan listener menunjukkan tidak ada paparan publik bawaan. | PE-02, PE-26 |
| NFR-09 | Tier 2 / `PHASE_GATED` | P1 | Backup dan recovery database/ledger teruji sebelum penggunaan operasional berkelanjutan; backup tidak menimpa evidence dan pemulihan mempertahankan identitas/relasi record. | Latihan restore pada salinan terisolasi membuktikan record, hash/relasi, dan keterbatasan pemulihan. | Owner |
| NFR-10 | Tier 2 / `PHASE_GATED` | P1 | Retensi raw/normalized/derived dan evidence ditetapkan sebelum recording jangka panjang: kelas data, masa simpan, arsip, penghapusan terotorisasi, dan dampak reproduksibilitas. | Kebijakan retensi berversi dan uji arsip/penghapusan menunjukkan evidence wajib tidak hilang diam-diam. | Owner |
| NFR-11 | Tier 2 / `PHASE_GATED` | P1 | Batas sumber daya worker (CPU, memori, konkurensi job/adapter, antrean, backpressure) ditetapkan sebelum banyak adapter/job berjalan bersamaan; kelebihan beban ditolak/ditunda tercatat. | Uji beban terkontrol menunjukkan batas, backpressure, dan pencatatan job tertunda/ditolak. | Owner |
| NFR-12 | Tier 2 / `PHASE_GATED` | P1 | Target waktu pemrosesan hanya ditetapkan dari workload P0-A/P0-B terukur; pengukuran awal boleh berjalan paralel. | Dossier pengukuran diperiksa. | Owner |
| NFR-13 | Tier 2 / `PHASE_GATED` | P1 | Pemulihan job dan ledger setelah crash/restart dibuktikan sebelum worker berjalan tanpa pengawasan; job tidak hilang, tidak berduplikasi sebagai evidence baru, dan status akhir tidak ditulis ulang diam-diam. | Uji crash/restart dan retry menunjukkan idempotency, heartbeat, status, dan rekonstruksi ledger. | Owner |
| NFR-14 | Tier 3 / `SCALE_TRIGGERED` | P1 | Kebutuhan skala (throughput tick/order book, latensi ujung-ke-ujung, jumlah instrumen/venue/job bersamaan, ukuran/query database, Parquet/DuckDB, retensi/biaya, availability/recovery, CPU/memori/jaringan) hanya menjadi requirement terukur setelah pemicu skala dan pengukuran aktual tersedia. | Dossier pemicu dan pengukuran mendasari target; tanpa dossier tidak ada klaim kapasitas/latensi/availability. | Owner |

---

## 10. Kebutuhan Data

| ID | Kebutuhan |
|---|---|
| DR-01 | **Data universal:** registry dan jalur data forex, saham global, dan crypto yang diprioritaskan mengikuti kontrak data (Bab 8.2). Setiap adapter menyatakan observasi yang disediakan, semantik harga, satuan volume/turnover, kedalaman order book bila ada, capability, dan keterbatasan. Mid-only/close-only tidak cukup untuk klaim fill atau hasil setelah biaya. Provider wajib diverifikasi lisensi, kelengkapan, gap, timezone/DST, timestamp, dan kualitas observasi/biaya sebelum dataset dinyatakan layak P0-A. Volume forex dari broker adalah tick volume dan dilabeli demikian. |
| DR-02 | **Saham global:** data historis dan rekaman untuk listing bursa yang diprioritaskan tanpa batasan negara. Instrumen kanonis/perusahaan dibedakan dari listing tiap bursa; ISIN, simbol provider, mata uang, volume/turnover bersatuan, sesi, lot, fraksi harga, batas harga, indeks bursa, serta corporate action/suspensi/perubahan kontrak dicatat sesuai profil venue. Parser/vertical slice IDX yang sudah ada dipertahankan sebagai fondasi adapter, statusnya belum PASS. Ketentuan tiap bursa diverifikasi dari sumber resmi. |
| DR-03 | **Kualitas data:** setiap dataset menyebut sumber, rentang, interval/periode, basis harga, satuan, zona waktu asal, capability/keterbatasan adapter, dan status kelengkapan. |
| DR-04 | **Identitas dan lapisan record:** market data dan account data dibedakan (`FR-DATA-04`); raw immutable, normalized dan derived berelasi, koreksi berupa record baru. |
| DR-05 | **Retensi evidence:** snapshot bukti, metadata sinyal, transisi state, dan hasil SAKSI disimpan append-only agar kualitas engine dapat dinilai ulang. |
| DR-06 | **Kalender universal:** event bank sentral, makro, bursa, emiten, dan crypto yang relevan per pasar/listing, dengan jadwal, waktu kejadian/publikasi/diterima/tersedia/validitas, level dampak, relevansi, dan kelas event (`FR-EVENT-07`, `FR-EVENT-08`). Koreksi jadwal tidak menimpa versi yang tersedia pada keputusan historis. |
| DR-07 | **Berita (metadata konteks, direkam mulai P1):** headline, sumber, waktu kejadian/publikasi/diterima/tersedia, dan instrumen/listing terkait (`FR-DATA-09`). Isi/opini berita bukan data sinyal sebelum lolos uji `FR-RESEARCH-15`. Lisensi redistribusi/penyimpanan headline wajib diverifikasi. |
| DR-08 | **Market Discovery/Top Mover:** prioritas penelitian beralasan dan peringkat konteks untuk tiga kelas pasar dalam jendela eksplisit dengan snapshot bertimestamp (`FR-RESEARCH-16`, `FR-RESEARCH-17`). |

---

## 11. Integrasi dan Dependensi Eksternal

| Integrasi | Status | Catatan |
|---|---|---|
| Provider data forex | Dipilih untuk P0: Exness (`OD-01`) | H1 bid/ask 7 major sudah berjalan. Riwayat evaluasi sebelumnya: Dukascopy baru lolos probe akses/decoding satu jam (15 Des 2026 12:00 UTC): EURUSD 5.256 tick (median spread 0,2 pip), GBPUSD 5.393 tick (0,6 pip), USDJPY 5.125 tick (0,4 pip), XAUUSD 14.062 tick (median spread USD 0,40). Probe ini bukan validasi dataset, lisensi, kelengkapan, atau gap. OANDA: pembanding candle bid/ask/mid, butuh akun/token. HistData: pembanding tick bid/ask, timezone EST tanpa DST, tanpa warranty, lisensi terbatas. Yahoo: hanya mid/last, tidak cukup untuk spread/fill. |
| Provider data saham per bursa | Dipilih untuk P0: CFD saham US Exness (K-7); belum divalidasi | Validasi di batch P0A-04; BEI/TICMI bukan syarat P0. Prinsip umum: Dipilih dan diverifikasi per adapter, termasuk IDX sebagai salah satu contoh. |
| Provider data crypto per venue | Dipilih untuk P0: venue CFD Exness, data riset Binance Spot (K-8) | PoC Binance selesai; adapter di batch P0A-03. Prinsip umum: Venue, likuiditas, fee, dan kualitas data dibuktikan per adapter. |
| Provider kalender, berita, discovery | Kalender ekonomi: situs resmi pemerintah dan bank sentral (K-43), akses belum diuji. Berita dan discovery: belum dipilih | Wajib verifikasi akses API, lisensi pemakaian/penyimpanan, dan kualitas timestamp. Aplikasi pihak ketiga pada referensi visual pengguna tidak diasumsikan boleh dipakai. |
| **Exness Trader API** | Provider eksekusi pertama (P2); kandidat data live | API resmi Exness: request bertanda tangan, idempotency key, `operation_id`, event lewat WebSocket, riwayat candle, pending order; API key dibatasi per akun, IP, dan scope. Belum terverifikasi: kedalaman riwayat dan bid/ask untuk riset, order type lengkap, akses demo, rate limit, ketentuan pemakaian (`FR-BOT-22`, `OD-05`). |
| Provider eksekusi lain | Setelah Exness | MT4/MT5 lewat bridge terminal (`FR-BOT-18`), Finex, OANDA; masing-masing lewat contract test (`FR-BOT-17`). Daftar provider lama bukan roadmap bawaan (FE-40 Defer). |
| Server lisensi (VPS AIGES) | P2 | Autentikasi dan lisensi saja; tidak menyimpan kredensial broker (`FR-PLAT-04`). |
| Adapter MT5 | Opsional, P2 | `FR-BOT-18`; ketergantungan terminal dinyatakan eksplisit. |
| Alert operator (Telegram/Discord) | P1 | `FR-BOT-12`; bukan otoritas eksekusi. |
| AI/MCP | P2, opsional | `FR-BOT-20`; hanya observasi/analisis. |
| Skill `market-intelligence` (workspace Muse) | Pendukung riset | Bukan produk AIGES dan bukan pengganti PRD. Keterbatasan: data Yahoo Finance publik unofficial, forex tanpa bid/ask, layer berita/makro belum teruji live. |

---

## 12. Kriteria Penerimaan

### 12.1 Tiga jenis kelulusan

| Kelulusan | Yang dibuktikan | Yang tidak dibuktikan |
|---|---|---|
| **Technical PASS** | Data, simulator, ledger, dan perhitungan berjalan benar | Pattern memiliki nilai prediktif |
| **Simulation Assumption Validity** | Asumsi fill, latency, biaya, resolusi data, gap, suspensi, corporate action, dan ambiguitas eksplisit, berversi, konservatif, dan diuji sensitivitasnya | Asumsi tersebut pasti sama dengan eksekusi nyata |
| **Statistical PASS** | Strategi memiliki bukti edge yang cukup kuat dan stabil setelah biaya | Profit masa depan terjamin |

Pipeline sempurna dengan pattern tanpa edge adalah Technical PASS dan Statistical FAIL. Simulasi rapi dengan asumsi fill optimistis dapat lulus teknis tetapi gagal Simulation Assumption Validity. **Urutan wajib:** Technical PASS dan Simulation Assumption Validity lebih dulu, baru Statistical PASS bermakna.

### 12.2 Technical PASS — gerbang P0-A s.d. P0-C

| ID | Kriteria | Requirement terkait |
|---|---|---|
| TP-01 | Registry universal terdefinisi dan berversi dengan instrumen kanonis terpisah dari listing; tiap kelas punya instrumen nyata dengan metadata benar dan data nyata dari adapter; capability adapter eksplisit; discovery mencatat prioritas/non-prioritas beralasan. | FR-EVIDENCE-01, FR-EVIDENCE-02, FR-RESEARCH-01, FR-RESEARCH-02 |
| TP-02 | Availability dan data nyata tiga kelas terbukti sesuai karakternya, dengan identitas berlapis, semantik harga spesifik sumber, availability terpisah dari kualitas data, timestamp PIT lengkap, raw/normalized/derived berelasi, dan gap eksplisit. Smoke test teknis bukan validasi dataset historis. | FR-EVIDENCE-01, FR-EVIDENCE-02, FR-DATA-01 s.d. 06, NFR-07 |
| TP-03 | Seluruh sinyal bermetadata lengkap menurut jenis keputusannya dan masuk ledger: kandidat (termasuk yang ditolak Risk/Event) membawa entry zone/SL/TP; ABSTAIN membawa `null`/`not_applicable` beralasan. | FR-RESEARCH-07, FR-RESEARCH-09, FR-SAKSI-05, FR-SAKSI-06 |
| TP-04 | Hasil setiap sinyal selesai direkonstruksi SAKSI menurut kontrak Bab 8.6.1 setelah model biaya eksplisit, termasuk kasus long/short, gap melewati SL, TP/SL satu candle, rollover/swap, penghentian kuotasi, unfilled, event exit, dan kualitas tick; kohor Primary terisolasi. Implementasi cocok 100% dengan expected result deterministik suite uji sintetis yang berlaku. | FR-SAKSI-01, FR-SAKSI-02, FR-SAKSI-04, FR-SAKSI-20, FR-SAKSI-22 |
| TP-05 | Nol pelanggaran master rules dan nol sinyal eksekutabel saat lockout selama periode uji, dibuktikan di level portfolio: posisi overlap, modal tersedia, exposure agregat, floating+realized PnL, urutan deterministik, dan soft/hard stop, risiko gabungan, leverage efektif, cluster, dan stres. | FR-RISK-01 s.d. 06, FR-RISK-09, FR-RISK-16, 17, 19, 20, FR-EVENT-03, SAKSI-C12 |
| TP-06 | Audit keamanan/packaging bersih: nol secret teks biasa dan nol artefak build terduplikasi. | NFR-01, NFR-02 |
| TP-07 | Rekonstruksi independen dari ledger menghasilkan hasil yang sama persis untuk sampel yang diaudit. | SAKSI-C13, FR-SAKSI-06, NFR-05 |
| TP-08 | Batas konteks P0 terbukti per kelas: availability, kalender/event, dan biaya dievaluasi sesuai profil pasar atau berstatus `deferred_no_provider` eksplisit tanpa `LOCKOUT` otomatis; berita tidak pernah menjadi input sinyal, dan perekamannya bukan syarat P0 (K-43); Top Mover bukan pemicu entry. | FR-EVIDENCE-01, FR-EVIDENCE-02, FR-EVENT-01, FR-EVENT-08 |
| TP-09 | **Exit operasional tiga kelas:** forex, saham, dan crypto masing-masing membuktikan alur registry → data nyata → availability → Discovery → Research Report → Event/Risk → evidence. Mengambil harga atau mendaftarkan instrumen saja tidak cukup. | FR-EVIDENCE-01, FR-EVIDENCE-04 |
| TP-10 | **Exit mendalam adapter utama:** ResearchSignal dan siklus evaluasinya, Pre-Signal Observation Snapshot, Trade Proposal hipotetis dengan Event/Risk, SAKSI, MFE/MAE, expectancy setelah biaya, dan metrik relevan. Terpisah dari exit operasional. | FR-EVIDENCE-03 |

### 12.3 Simulation Assumption Validity — gerbang P0-C

| ID | Kriteria |
|---|---|
| SAV-01 | Setiap asumsi fill, latency, biaya, resolusi data, gap, rollover/swap, suspensi (`stale_mark` dengan exposure dipertahankan), corporate action, dan kebijakan TP/SL ambigu dinyatakan eksplisit dan berversi sesuai `SAKSI-C01` s.d. `C13`. |
| SAV-02 | Asumsi bersifat konservatif: tidak ada aturan yang memilih skenario menguntungkan saat data ambigu. |
| SAV-03 | Sensitivitas hasil terhadap asumsi utama (latency, slippage, komisi, swap, kebijakan TP/SL ambigu) diuji dan dilaporkan. |

### 12.4 Statistical PASS — gerbang P0-D

Statistical PASS di P0 dinilai untuk jalur mendalam adapter utama per kombinasi versi engine × pattern, dilaporkan per regime dan sesi/availability. Dua kelas lain tidak wajib Statistical PASS di P0, dan hasil operasionalnya tidak boleh digabung untuk mengklaim Statistical PASS lintas kelas.

**Metodologi anti false discovery (mengikat):** hipotesis pattern, baseline pembanding, jendela in-sample/out-of-sample, dan metode statistik (termasuk metode confidence interval dan koreksi multiple testing) **dikunci tertulis sebelum pengujian**. Perubahan sesudah melihat hasil menciptakan pengujian baru yang wajib memakai data out-of-sample yang belum tersentuh. Pemilihan pattern/regime/sesi sesudah melihat hasil tanpa koreksi multiple testing dilarang. Pra-registrasi mengunci dan memberi hash pada parameter strategi, universe, periode data dan pembagian in-sample/out-of-sample, model biaya dan versinya, definisi bar (batas hari, DST, bar pendek, basis harga, penanganan gap), dan kriteria evaluasi. Perubahan sesudah histori dibuka adalah trial baru di trial registry, bukan revisi trial lama. `INCONCLUSIVE` adalah hasil sah dan tidak menjadi alasan mengubah parameter.

**Disiplin periode dan holdout (penyempurnaan `SP-03`/Bab 12.4, 20 Desember 2026):** pra-registrasi mencantumkan tanggal awal, cutoff in-sample, dan periode holdout secara eksak (mis. in-sample berakhir 31 Desember 2021, holdout mulai 1 Januari 2022). Holdout yang hasilnya sudah dilihat dinyatakan hangus dan dicatat di trial registry; pengujian berikutnya memerlukan periode baru yang belum terekspos. Ketidakpastian statistik dihitung dari deret return dengan memperhitungkan ketergantungannya (mis. block bootstrap), bukan dari jumlah trade; metode dan panjang blok ditetapkan dari karakteristik data dan diuji sensitivitasnya — hasil PASS tidak boleh bergantung pada satu pilihan panjang blok. Penyempurnaan ini tidak mengubah ambang kriteria PASS, tidak mengunci EWMAC 16/64, dan tidak menyentuh `OD-01`.

Seluruh kriteria wajib terpenuhi. Angka bertanda **[menunggu keputusan]** ditetapkan pengguna (`OD-08`).

| ID | Kriteria |
|---|---|
| SP-01 | **Sampel minimum:** sinyal selesai (terisi) per pattern ≥ [menunggu keputusan], dan per regime/sesi yang diklaim ≥ [menunggu keputusan]. Di bawah minimum berstatus "bukti belum cukup", bukan PASS dan bukan FAIL. |
| SP-02 | **Expectancy setelah biaya:** expectancy dalam R positif dengan confidence interval yang batas bawahnya > 0 pada tingkat kepercayaan [menunggu keputusan]. Metode interval memperhitungkan ketergantungan antar-sinyal (mis. block-bootstrap per tanggal/periode), bukan bootstrap per trade. Winrate saja tidak pernah cukup. |
| SP-03 | **Baseline dan multiple testing:** expectancy dan drawdown lebih baik daripada baseline sederhana yang dikunci sebelum pengujian (mis. baseline pasif/arah sederhana pada universe yang sama, atau pattern acak dengan frekuensi sama). Dua benchmark nol wajib: **random entry** yang dicocokkan dengan strategi dalam distribusi waktu, arah, eksposur, risiko, dan biaya (bukan hanya frekuensi dan exit), dan **benchmark pasif** pada universe yang sama dengan biaya dan aturan exit identik. Untuk forex, buy-and-hold ber-vol-target tidak bermakna karena arah "hold" arbitrer, sehingga benchmark pasif memakai posisi carry atau tidak trading (*no-trade*). Evaluasi memperhitungkan seluruh trial termasuk yang gagal (mis. Deflated Sharpe Ratio dengan asumsi tercatat); ini bukan jaminan strategi bertahan. Klaim atas kombinasi pattern × regime × sesi wajib melewati koreksi multiple testing atas seluruh kombinasi yang diuji. |
| SP-04 | **Stabilitas antarperiode:** expectancy per sub-periode walk-forward dilaporkan; tidak ada sub-periode yang menyumbang lebih dari [menunggu keputusan]% total profit. |
| SP-05 | **Degradasi out-of-sample:** expectancy OOS tidak turun lebih dari [menunggu keputusan]% terhadap in-sample dan tetap positif setelah biaya (`FR-SAKSI-08`). |
| SP-06 | **Drawdown:** maximum drawdown kurva R kumulatif dan kerugian beruntun terpanjang berada dalam batas [menunggu keputusan] yang konsisten dengan daily loss limit. |
| SP-07 | **Kejujuran ambiguitas:** proporsi hasil ambigu-konservatif dan unfilled dilaporkan; Statistical PASS tidak bergantung pada pengecualian hasil ambigu. |
| SP-08 | **Multi-periode dan multi-regime:** data mencakup lebih dari satu kondisi regime dan dilaporkan per instrumen/sesi/regime/versi; korelasi antar-instrumen (mis. USD) tidak dihitung sebagai bukti independen penuh. Satu sesi atau satu bulan baik tidak pernah menjadi Statistical PASS. |

Statistical PASS membuktikan bukti edge historis yang cukup kuat untuk dipertimbangkan ke tahap promosi. Statistical PASS **tidak** membuktikan profitabilitas masa depan dan tidak otomatis mengizinkan eksekusi live.

### 12.5 Kontrak promosi engine

Angka bertanda [menunggu keputusan] wajib ditetapkan pengguna sebelum demo/canary dibuka; selama belum ditetapkan, promosi dilarang.

| ID | Ketentuan |
|---|---|
| PR-01 | Versi engine hanya naik tahap (research → shadow → demo → canary → live) bila Technical PASS dan Statistical PASS untuk versi persis itu tercatat di ledger. |
| PR-02 | Setiap kenaikan tahap membutuhkan sampel minimum, expectancy setelah biaya dengan confidence interval sesuai `SP-02`, batas drawdown, dan periode observasi minimum tahap itu — semuanya [menunggu keputusan] per tahap. |
| PR-03 | Perubahan parameter, pattern, model biaya, atau kontrak simulator menciptakan versi baru yang mengulang pembuktian dari shadow; versi lama tidak mewariskan kelulusan. |
| PR-04 | Engine yang kualitasnya menembus batas drift [menunggu keputusan] masuk karantina dengan alokasi nol dan hanya kembali melalui pembuktian ulang. |
| PR-05 | Promosi ke canary/live juga mensyaratkan master rules final, token otorisasi dan kill switch terbukti (`FR-RISK-10`, `FR-RISK-11`), reconciliation terbukti (`FR-RISK-14`), dan dry-run anti-bypass lulus (`FR-BOT-10`). |
| PR-06 | Keputusan promosi adalah keputusan pengguna yang tercatat dengan rujukan laporan SAKSI; tidak ada promosi otomatis oleh bot, Leader, atau Calibration Lab. |

### 12.6 Kriteria per kelompok (P1/P2)

- **FR-DATA:** bar multi-interval dan replay laboratorium konsisten atau selisihnya terlaporkan.
- **FR-RESEARCH:** profile registry, lifecycle kandidat lengkap, penggabungan opini berbobot OOS menghasilkan ABSTAIN saat konflik, konteks regime tercatat pada snapshot, hipotesis sentimen hanya aktif bila terbukti menambah edge OOS, dan Discovery/Top Mover tetap prioritas penelitian, bukan pemicu entry.
- **FR-SAKSI:** Calibration Lab, status promosi, skenario pipeline lengkap, drift memicu karantina; Monte Carlo dan Strategy Lab tidak mengubah profile aktif tanpa promosi.
- **FR-RISK:** partial TP/trailing terbukti sebagai varian atau ditolak; token single-use/expiry, kill switch, emergency exit dalam envelope, dan reconciliation mismatch terbukti pada dry-run/demo.
- **FR-EVENT:** status pasar bernama; perubahan kriteria klasifikasi hanya dengan versi aturan, keputusan pengguna, dan bukti dampak SAKSI.
- **FR-BOT:** job desk, registry, kontrak antarbot, safeguard bertingkat, dan dry-run anti-bypass terbukti untuk order bot; order manual menampilkan dan mencatat setiap peringatan (`FR-BOT-29`).

---

## 13. Fase Produk dan Gerbang Bukti

### 13.1 Urutan gerbang

Tahap berikutnya hanya dibuka oleh bukti tahap sebelumnya, bukan oleh tanggal:

```text
data valid -> research valid -> sinyal valid -> SAKSI valid -> edge terbukti
  -> risk promotion -> demo -> canary -> live
```

Penjabaran operasional, status, dan evidence per milestone berada di `roadmap/ROADMAP.md` dan `roadmap/milestones/`.

### 13.2 Fase dan requirement utama

| Fase | Tujuan | Requirement utama |
|---|---|---|
| **P0-A — Data, registry & integritas** | Satu jalur data nyata pada masing-masing forex, saham, dan crypto; identitas berlapis, semantik harga, Market Profile berversi, availability vs kualitas data, raw/normalized/derived, PIT, capability adapter, provenance; pemilihan adapter mendalam berdasarkan kualitas data. | FR-EVIDENCE-02, FR-DATA-01 s.d. 06, FR-DATA-10, FR-DATA-11, FR-RESEARCH-01, FR-EVENT-01, FR-EVENT-07, FR-EVENT-08, FR-PLAT-01, NFR-01, NFR-02, NFR-04, NFR-07 |
| **P0-B — Discovery, bot & research baseline** | Tiga kelas menghasilkan Discovery beralasan, Research Report, dan evaluasi Event/Risk; adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis. | FR-RESEARCH-02, 04, 05, 06, 07, 09, 10, 16, 17, 21, 22; FR-RISK-01 s.d. 06, FR-RISK-09, FR-RISK-15 s.d. 17, FR-RISK-19; FR-EVENT-02, 03, 05; FR-BOT-01, 02, 04, 05; FR-UX-01 (data) |
| **P0-C — SAKSI valid** | Jalur mendalam dinilai kontrak simulator Bab 8.6.1 termasuk snapshot, MFE/MAE, expectancy setelah biaya, kohor Primary, dan rekonstruksi. Dua kelas lain menyelesaikan bukti operasional sampai evidence. Tanpa entry nyata. | FR-EVIDENCE-01, FR-EVIDENCE-04, FR-SAKSI-01 s.d. 07, FR-SAKSI-20 s.d. 22, FR-RISK-18 (simulasi), FR-RISK-20, NFR-05 |
| **P0-D — Edge terbukti** | Adapter mendalam dievaluasi out-of-sample terhadap baseline menurut Statistical PASS. "Edge tidak terbukti" adalah keluaran sah. | FR-EVIDENCE-03, FR-SAKSI-08 |
| **Risk promotion** | Angka kontrak promosi ditetapkan; token otorisasi, kill switch, reconciliation, dan dry-run anti-bypass dibuktikan. | FR-RISK-10, 11, 14; FR-BOT-10; Bab 12.5 |
| **P1 — Pendalaman cakupan & operasional** | Menambah/memperdalam adapter forex, bursa saham global, dan crypto berdasarkan kesiapan data; otomasi Manager, lifecycle (P1.2), Calibration Lab, drift, cara pakai per tahap (P1.4), kontrol keselamatan. Kualitas tiap pasar dinilai SAKSI terpisah; pola satu pasar tidak otomatis sah di pasar lain. | Requirement berfase P1 di Bab 8–9 |
| **P2 — Eksekusi & platform** | Broker/sekuritas adapter terisolasi dan teruji kontrak, Trade Proposal per akun, Execution Order bertoken Risk, demo → canary → live. | Requirement berfase P2 di Bab 8–9 |
| **Demo / canary** | Hanya untuk versi engine yang memenuhi kontrak promosi. | Bab 12.5 |
| **Live** | Tujuan akhir produk, hanya dibuka setelah gerbang demo/canary lolos dan master rules final ditetapkan pengguna. Live tidak pernah dibuka otomatis. | Bab 12.5 |

Sub-gerbang P0 tidak dinyatakan lulus sebelum bukti sub-gerbang sebelumnya tercatat. Task di sub-gerbang berikutnya boleh mulai saat dependensi teknisnya terpenuhi, tanpa menunggu semua kelas pasar (keputusan owner K-16, 24 Des 2026); setiap sub-gerbang tetap lulus hanya bila seluruh kriterianya terpenuhi. Fase tidak membatasi cakupan pasar: pendalaman bertahap tidak boleh ditafsirkan sebagai penguncian pasar atau pengabaian pasar yang adapter-nya belum siap.

### 13.3 Aturan progresi

1. **Tidak ada progresi administratif:** menyelesaikan dokumen atau kompilasi kode tidak membuka fase berikutnya.
2. **Urutan tiga kelulusan tidak dapat dibalik:** Technical PASS dan Simulation Assumption Validity wajib lulus di P0-C sebelum Statistical PASS di P0-D bermakna.
3. **Hasil negatif adalah hasil sah:** bila P0-D menghasilkan FAIL atau INCONCLUSIVE, promosi berhenti; hipotesis dievaluasi ulang pada data yang bersih dari kebocoran, bukan menambah fitur eksekusi atau menggeser threshold post-hoc.
4. **Exit P0 bertingkat:** exit operasional tiga kelas dan exit mendalam/statistik adapter utama dinilai terpisah. Kegagalan satu jalur operasional menghalangi klaim fondasi universal; ketiadaan Statistical PASS pada dua kelas non-mendalam bukan kegagalan P0.
5. **Keputusan terbuka mengikat sebagai gerbang:** fase yang bergantung pada keputusan terbuka (Bab 15) tidak menutup gerbang sebelum keputusan itu ditetapkan pengguna.

Jangan membangun sistem trading yang terlihat canggih sebelum Research Engine terbukti memiliki edge. Penyederhanaan P0 membatasi apa yang wajib dibangun sebelum ada bukti, bukan membatasi kemampuan akhir AIGES.

---

## 14. Risiko dan Mitigasi

| ID | Risiko | Dampak | Mitigasi |
|---|---|---|---|
| R-01 | Sumber data final belum dipilih; kualitas observasi historis dan capability adapter belum terverifikasi; probe Dukascopy satu jam bukan validasi dataset | Hasil SAKSI bias oleh data buruk | Validasi dataset, lisensi, gap, timezone/DST, semantik harga, dan capability sebelum P0-A dinyatakan layak (Bab 10, `OD-05`) |
| R-02 | Korelasi antar-instrumen (mis. USD) membuat instrumen tampak lebih independen | Bukti statistik terlalu optimistis | Laporan per instrumen/sesi/regime dan resampling yang memperhitungkan ketergantungan (`SP-08`) |
| R-03 | Regulasi bursa/venue (batas gerak, fraksi harga, biaya/pajak) berubah atau salah diingat | Sinyal tidak dapat dieksekusi; biaya salah hitung | Angka regulasi diverifikasi dari sumber resmi (`SAKSI-C05`) |
| R-04 | Overfitting pattern dan parameter | Kualitas semu yang runtuh out-of-sample | Walk-forward, purged validation, degradasi OOS, promosi bergerbang (`FR-SAKSI-08` s.d. `10`) |
| R-05 | Biaya transaksi menghabiskan target scalping kecil | Expectancy negatif meski winrate tinggi | Model biaya eksplisit; expectancy setelah biaya sebagai metrik utama |
| R-06 | Angka asumsi pengguna (30%, 5–10%, 2%) diperlakukan sebagai final | Risiko modal tidak sesuai bukti | Dicatat sebagai asumsi wajib validasi (Bab 15.1) |
| R-07 | Warisan referensi belum terverifikasi (source ForexEngine lama belum diperiksa; PEARL hanya inspeksi statis) | Requirement mengontrakkan hal yang belum terbukti | Gerbang Adopt/Adapt/Reject/Defer (Lampiran B) |
| R-08 | Kebocoran secret dan packaging kotor meniru referensi | Kompromi akun dan artefak | `NFR-01`, `NFR-02` dengan audit |
| R-09 | Cakupan universal dianggap berarti semua adapter siap, atau cakupan dikejar tanpa bukti data | Fokus bukti pertama buyar | Registry universal + prioritas kesiapan adapter; klaim PASS per pasar/provider terpisah (Tiered Evidence) |
| R-10 | Discovery/berita/Top Mover berubah menjadi pemicu entry atau alat mengejar harga | Bias opini masuk ke sinyal; harga yang sudah bergerak dikejar | Berita hanya metadata sampai lolos uji (`FR-DATA-09`, P1); sentimen P1 sebagai hipotesis (`FR-RESEARCH-15`); Discovery dievaluasi terhadap bias gerakan (`FR-RESEARCH-02`, `16`, `17`) |
| R-11 | Sumber kalender/berita/discovery tidak berlisensi atau timestamp-nya buruk | Event Gate dan rekonstruksi SAKSI tidak sah | Verifikasi akses, lisensi, dan kualitas timestamp (`OD-06`) |
| R-12 | Eksekusi live sebelum gerbang bukti | Modal menanggung engine yang belum terbukti | Gerbang Bab 13; observe/shadow/demo/canary sebelum live |
| R-13 | Pengguna pemula memakai full-auto tanpa memahami risiko | Kerugian modal pengguna | Default demo, preset konservatif, persetujuan risiko wajib, hanya strategi terpromosi, daily stop (`FR-UX-03`) |
| R-14 | Server lisensi down atau lisensi bermasalah saat posisi terbuka | Posisi tidak terkelola | Masa tenggang; hanya entry baru yang dihentikan (`FR-PLAT-04`) |
| R-15 | Perubahan API, ketentuan, atau kebijakan provider (mis. Exness) | Adapter rusak; akun dibatasi | Hanya API resmi; contract test; adapter lain di belakang kontrak yang sama (`FR-BOT-17`, `FR-BOT-22`) |
| R-16 | Distribusi software auto-trading ke pihak lain dapat diatur regulasi di beberapa yurisdiksi | Risiko hukum | EULA dan disclaimer, tanpa jaminan profit, server tidak mengeksekusi atas nama pengguna, konsultasi hukum (`OD-20`) |

---

## 15. Asumsi dan Keputusan Terbuka

Cakupan universal forex, saham global, dan crypto adalah keputusan owner, bukan keputusan terbuka. Yang terbuka adalah provider/adapter, urutan prioritas implementasi, rumus discovery, angka-angka aturan, dan bukti kesiapan tiap pasar. Tidak satu pun item di bawah menjadi requirement sebelum diputuskan.

### 15.1 Asumsi awal pengguna (wajib divalidasi)

| ID | Asumsi | Status |
|---|---|---|
| AS-01 | Batas margin terpakai 30% equity, 70% aman. Makna 30% sebagai batas margin adalah keputusan owner; angkanya tetap asumsi | Wajib divalidasi SAKSI (`FR-RISK-03`) |
| AS-02 | Batas rugi harian 5–10% saldo. Angka 3–5% yang lazim adalah contoh aturan prop firm, bukan standar industri universal | Wajib divalidasi dan dipecah soft/hard stop (`FR-RISK-04`) dengan metodologi `OD-03` |
| AS-03 | Target scalping 2% | Definisinya belum ditetapkan (`OD-04`) |

Contoh equity, alokasi, dan batas harian dalam dokumen konsep adalah ilustrasi, bukan angka master rules.

### 15.2 Keputusan terbuka

| ID | Keputusan | Fase terdampak |
|---|---|---|
| OD-01 | **Ditutup dengan keterbatasan (20 Des 2026).** Jalur mendalam P0 adalah forex major (7 pair: `EURUSD`, `GBPUSD`, `USDJPY`, `AUDUSD`, `USDCAD`, `USDCHF`, `NZDUSD`). Sumber histori: bar H1 bid/ask Exness Trader API (demo) mulai 2019-03-25; bar harian dibentuk AIGES sendiri dari H1 (dikunci di B-11; D1 broker tidak dipakai karena bar Minggu). Tick dikumpulkan lewat forward recorder (`A-11`). Swap historis = estimasi + band stres (`OD-22`). Lisensi diterima sementara untuk riset pribadi tanpa redistribusi (konfirmasi ToS Exness syarat sebelum distribusi P2). Feed demo vs real belum terbukti dan diberi label di capability. | P0-A |
| OD-02 | Batas otoritas koordinasi Bot Leader terhadap Risk Engine: di bawah atau sejajar batas veto Risk Engine. Ini bukan izin melanggar master rules (`RULES.md` Bab 5, Prinsip 6). | P1 |
| OD-03 | Angka final master rules: batas margin, risiko per trade (%), batas rugi harian soft/hard (%), net RR minimum, batas leverage efektif, exposure, dan risiko gabungan, batas drawdown harian/mingguan/peak-to-trough, pengali stres M dan budget stres portfolio, serta preset konservatif untuk full-auto. **Metodologi:** distribusi hasil out-of-sample per strategi dari SAKSI (walk-forward, termasuk biaya dan `actual_simulated_risk`) → Monte Carlo sebagai stress tail dengan ketergantungan antar-sinyal dan posisi overlap → peluang mencapai drawdown dan frekuensi soft/hard stop per kombinasi kandidat → pilih berdasarkan target peluang ruin dan frekuensi henti yang ditetapkan owner lebih dulu; setiap kombinasi dicatat di trial registry. Angka sementara untuk demo/simulasi ditandai asumsi dan tidak dipakai live | P0-B / P0-C |
| OD-04 | Definisi target scalping (2% per trade, per hari, atau per sesi), skema partial TP, dan ambang trailing. | P1 |
| OD-05 | Provider data historis/real-time per pasar/venue, termasuk validasi dataset, lisensi, gap, timezone/DST, kualitas harga, dan model biaya. Untuk BEI/TICMI: konfirmasi tertulis lisensi individual, kedalaman backfill, dan retensi delisted masih diperlukan. Untuk Exness Trader API: kedalaman riwayat candle, bid/ask, order type, akses demo, rate limit, dan ketentuan pemakaian. **Keputusan owner 21 Des 2026 (ROADMAP 3.5 K-7..K-9): saham P0 = CFD saham US Exness (BEI/TICMI dicabut dari P0); crypto venue = CFD Exness, data riset = Binance Spot; ToS Binance diterima sementara untuk riset pribadi, wajib dicek sebelum P2.** | P0-A |
| OD-06 | Sumber kalender, berita, dan discovery per pasar: penyedia, akses API, lisensi pemakaian/penyimpanan, kualitas timestamp. **Ditutup 26 Des 2026 (K-43) hanya untuk sumber kalender ekonomi:** kalender resmi gratis AS, ECB, BoE, BoJ, SNB, BoC, RBA, dan RBNZ. **Masih terbuka:** sumber berita dan sumber discovery. Durasi blackout, tingkat dampak per instrumen, dan perilaku saat kalender gagal atau kedaluwarsa juga belum diputuskan. | P0-A / P0-B (discovery); P1 (berita) |
| OD-07 | Framework frontend. Bentuk workspace sudah diputuskan (K-20, Bab 15.4); tech stack inti sudah ditetapkan (Bab 15.4). | P1 / UI |
| OD-08 | Angka ambang Statistical PASS dan kontrak promosi: sampel minimum per pattern/regime/sesi, tingkat kepercayaan CI, batas konsentrasi profit, batas degradasi OOS, batas drawdown, periode observasi per tahap, dan batas drift karantina. | P0-D / promosi |
| OD-09 | Bentuk proses petugas spesialis: peran logis, worker bersama, atau proses terpisah berdasarkan beban dan bukti kebutuhan. | P1 |
| OD-10 | Bentuk kontrak Trade Proposal dan Execution Order untuk tahap multi-account/provider. | P2 |
| OD-11 | Status dan ambang Strategy Health Monitor. | P1 |
| OD-12 | Bentuk final Signal Intelligence Scorecard. Area workspace sudah diputuskan (K-20). | P1 |
| OD-13 | Entry model selain limit hipotetis yang akan diuji sebagai varian, beserta perlindungan multiple testing-nya. | P1 |
| OD-14 | **Ditutup 26 Des 2026 (K-43): berita adalah komponen data wajib P1, bukan syarat P0.** Pertanyaan asal: status News Metadata (`FR-DATA-09`, `TP-08`) sebagai blocker wajib Technical PASS versus opsional/P1. | P1 |
| OD-15 | Model asumsi fill konservatif SAKSI pada resolusi OHLCV. **Sebagian diputuskan owner 18 Des 2026:** wick tanpa bukti quote tidak mengisi; SL dulu bila SL dan TP/event exit dalam satu bar; harga keluar SL `min(SL, open) − slippage` (long) pada close bar (`SAKSI-C02`, `SAKSI-C03`). Masih terbuka: batas sensitivitas dan proporsi ambigu/unfilled yang membuat hasil INCONCLUSIVE | P0-C |
| OD-16 | **Ditutup 20 Des 2026 (K-1): Android hanya client tanpa engine, fungsi setara client desktop.** Pertanyaan asal: apakah engine boleh berjalan di perangkat Android, atau Android hanya sebagai client. Android membatasi proses latar belakang sehingga engine 24/7 di Android tidak terjamin. | P1 / UI |
| OD-17 | **Ditutup 27 Des 2026 (K-48) untuk spesifikasi strategi: EWMAC 16/64 harian dikunci sebagai hipotesis v1 (S1–S6); rumus Market Discovery dikerjakan di P0B-08 (S7).** Pemilihan dan spesifikasi matematis 1–2 strategi awal P0-B (`FR-RESEARCH-05`), definisi operasional komposisi lima lapisan Research Engine, rumus/alasan Market Discovery P0-B, skala forecast, ambang ABSTAIN, dan pengelompokan keluarga sinyal. **Arah owner 18 Des 2026 (belum spesifikasi final):** baseline kandidat trend following klasik EWMAC 16/64 pada bar harian, posisi biner long/short, protective SL berbasis ATR, exit signal reversal, tanpa TP tetap, sizing oleh Risk Engine; forecast tepat nol mempertahankan arah sebelumnya dan tanpa posisi sebelumnya tidak entry | P0-B |
| OD-18 | Kebijakan dataset historis per pasar: rekonstruksi berlabel vs forward recorder append-only, dan batas keterbatasan provider. | P0-A |
| OD-19 | Kebijakan penjadwalan dan sumber daya Bot Engine Manager di dalam pagar Event/Risk. | P1 |
| OD-20 | Isi EULA, disclaimer, dan kepatuhan regulasi untuk distribusi software trading dan auto-trading ke pengguna lain, per yurisdiksi target. | P2 |
| OD-21 | **Ditutup 27 Des 2026 (K-48): pengganti net RR = total biaya ≤ `0,2 × ATR` termasuk swap (`UNVERIFIED`); biaya tak diketahui menolak trade (S3).** Syarat pengganti pemeriksaan net RR untuk strategi ber-exit signal reversal tanpa TP (`FR-RISK-15`), mis. batas biaya terhadap expectancy yang diharapkan. | P0-B |
| OD-22 | Rincian kontrak stres: suku swap dalam `stressed_risk` atau ditangani terpisah; pembedaan `REJECT`/`HALT` saat profil gap hilang; perlakuan dua profil berlaku bersamaan; G statis atau bergantung kondisi (mis. hanya saat melewati penutupan pasar); metodologi kalibrasi G dari data gap historis (definisi gap, sesi, provider, kuantil, jumlah observasi, periode, versi; gap akhir pekan forex dipisahkan). **Diputuskan owner 21 Des 2026 (ROADMAP 3.5 K-10).** | P0-B / P0-C |
| OD-23 | Definisi risiko yang belum lengkap: trading-day/week boundary per akun dan crypto; kebijakan pengurangan risiko saat hard stop; forward exposure bila SL hilang atau belum terkonfirmasi; definisi cluster awal; field final Asset/Account dan Bot Rules; bukti konfirmasi protective order per provider (PoC-05). **Diputuskan owner 21 Des 2026 untuk P0 (ROADMAP 3.5 K-11); field final Asset/Account dan Bot Rules ditunda ke P1, bukti protective order ke P2.** | P0-B / P0-C / P2 |

### 15.3 Item yang ditunda beserta gerbang pembukanya

| Gerbang | Item | Dibuka oleh |
|---|---|---|
| **A — Stack/bentuk workspace** | Bagian React dari FE-46, PE-04 PostgreSQL, FE-48 DuckDB+Parquet. (FE-45 Rust daemon, Tauri dari FE-46, dan PE-01 desktop shell sudah ditetapkan, Bab 15.4.) | Keputusan framework frontend (`OD-07`) dan pengukuran volume data perekaman SAKSI |
| **B — Bukti pertama SAKSI lolos** | PE-14 sentiment, PE-15 ML, PE-18 factors/physics, PE-20 order flow, PE-30 AI copilot, PE-49 profile NAS100. (XAUUSD adalah contoh instrumen/profil logam dalam registry, bukan profile PEARL yang diwarisi.) | Bukti fitur menambah edge out-of-sample di atas baseline, atau keputusan pengguna memperluas scope |
| **C — Provider/eksekusi dipilih dan diuji kontraknya** | FE-40 daftar provider lama, FE-42 OANDA v20, PE-10 Lean/VectorBT, PE-25 banyak venue adapter, PE-28 cTrader bridge, PE-38 execution routing/TWAP, PE-41 terminal detector | Pemilihan provider forex/sekuritas dan contract test akun demo |

### 15.4 Keputusan owner yang sudah ditetapkan

Daftar ini mencatat keputusan beserta alasannya agar tidak dibuka ulang saat coding. Rincian teknis keputusan arsitektur ada di ADR.

| Keputusan | Alasan | Dampak |
|---|---|---|
| Cakupan universal forex, saham global, dan crypto; tidak ada pair terkunci | Kondisi pasar terbaik selalu berubah; Discovery yang memilih | Registry universal; Discovery sebagai fondasi (ADR-020/021) |
| P0 Tiered Evidence | Membuktikan kontrak universal tanpa tiga implementasi setara | `FR-EVIDENCE-01` s.d. `04` (ADR-022) |
| Research engine sebagai otak utama; bot pendukung | Bukan bot 24 jam; trading hanya saat momen didukung bukti | Bab 1, Prinsip 5 |
| Tech stack inti Rust + Tauri 2 | Satu core untuk Windows, Linux, dan Android tanpa runtime; kontrak antar-modul ditegakkan type system | ADR-001/002 |
| Engine headless lebih dulu; UI menyusul | Engine harus berjalan 24/7 tanpa UI; core dibuktikan sebelum UI | `FR-PLAT-01`, Bab 13 |
| Produk proprietary, distribusi binary, server lisensi | Banyak pengguna berlisensi tanpa membuka kode sumber | Bab 4.1, `FR-PLAT-04`/`05`, `LICENSE` |
| Provider eksekusi pertama Exness Trader API | API resmi tersedia; MT5 butuh bridge terminal | `FR-BOT-22` |
| Alokasi 30% berarti batas margin terpakai | Memisahkan pemakaian margin dari risiko rugi | Bab 8.5, `FR-RISK-03` |
| Risiko per trade dan batas rugi selalu dalam persentase saldo | Lot mengikuti saldo, bukan flat | `FR-RISK-02`/`04`, `OD-03` |
| Level otomasi L0–L3; dua cara pakai: full-auto, dan per tahap dengan koreksi (disempurnakan K-22: satu tampilan, tanpa mode) | Satu produk untuk pemula dan master tanpa engine ganda | Bab 7.9–7.10, `FR-UX-02` s.d. `04` |
| Strategy library: 1–2 strategi awal di P0-B, library dan Strategy Builder di P1 | Jalur pengujian dibuktikan dulu, lalu strategi diperbanyak di atasnya | Bab 7.6, `FR-RESEARCH-18`/`19` |
| Tujuh fitur pembeda masuk P1/P2, tidak menambah beban P0 | Pembeda utama AIGES adalah kepercayaan yang dapat diverifikasi; fitur ini memakai fondasi P0 | Bab 7.12 |
| Research Engine Model A dengan jalur promosi Model C; sumber berperan sebagai forecast atau gerbang; penggabungan berbobot sama rata tanpa voting (18 Des 2026) | Membatasi ruang pencarian hipotesis dan risiko data mining sebelum ada bukti edge | Bab 7.6, `FR-RESEARCH-05`, `06`, `11`, `21` |
| SAKSI independen, berbasis tick bid/ask, rekaman bertingkat, format tick lewat PoC-10 (18 Des 2026) | Pihak penilai terpisah dari pembuat sinyal; level tersentuh hanya dapat dibuktikan dari quote | Bab 7.7, `FR-DATA-10`/`11`, `FR-SAKSI-20` |
| Worker, layanan bersama, controller; Master dan Beginner satu engine; gerbang promosi sama untuk semua mode (18 Des 2026) | Mode berbeda hanya di titik intervensi, bukan di kualitas analisis atau aturan keselamatan | Bab 7.4, 7.10, `FR-BOT-02`, `FR-BOT-24`, `FR-UX-01`/`02` |
| Risk: daily loss dari equity awal hari, risiko gabungan, leverage efektif milik AIGES, drawdown tiga horizon, stres membatasi sizing, ABSTAIN vs REJECT dipisah (18 Des 2026) | Exness stop-out 0% dan leverage tak terbatas tidak boleh menjadi pengaman; kegagalan per akun bukan kegagalan riset | Bab 8.5, `FR-RISK-04` s.d. `06`, `11`, `15` s.d. `21` |
| Baseline kandidat trend following EWMAC 16/64 pada forex major; exit sebagai event; pra-registrasi; INCONCLUSIVE sah (18 Des 2026, Proposed / Accepted Direction) | Hipotesis dengan bukti empiris terpanjang; kelas aset yang menguji dua arah, spread, swap, dan gap | `OD-01`, `OD-17`, `FR-RESEARCH-22`, Bab 12.4 |
| Semantik eksekusi SAKSI O-1 s.d. O-16 dan suite uji sintetis v1 terkunci (18 Des 2026) | Alat ukur dibuktikan benar sebelum dipakai menilai strategi | Bab 8.6.1, `FR-SAKSI-22` |
| `OD-01` ditutup dengan keterbatasan berlabel: jalur mendalam P0 = 7 forex major via H1 bid/ask Exness Trader API (demo, mulai 2019-03-25); D1 diagregasi AIGES (B-11, D1 broker tidak dipakai); tick via forward recorder (`A-11`); swap historis estimasi + stres (`OD-22`); lisensi sementara riset pribadi tanpa redistribusi (konfirmasi ToS syarat P2); feed demo vs real berlabel belum terbukti (20 Des 2026) | PoC-05 membuktikan kedalaman & kualitas H1 bid/ask 7 major; membuka P0-A tanpa menunda riset sambil melabeli keterbatasan secara eksplisit | `OD-01`, `FR-EVIDENCE-03`, `A-01`, `A-05`, `A-06` |
| `ADR-035` bagian desktop Windows diterima: secret disimpan di Windows Credential Manager (`AIGES/exness-demo`); bagian server headless tetap terbuka (`TO-02`) (20 Des 2026) | Menghilangkan secret teks biasa di workstation desktop sambil memisahkan kebutuhan server headless | `NFR-01`, `ADR-035`, `TO-02` |
| `TO-06` interim: modul klien Exness bersama ditaruh di `crates/data/src/providers/exness/`; `TO-06` tetap terbuka sampai P1/P2 saat adapter eksekusi masuk (20 Des 2026) | Menghindari pembuatan crate prematur di P0-A sambil menjaga batas provider tetap terisolasi | `ADR-033`, `TO-06`, `A-06` |
| Android hanya client tanpa engine, dengan fungsi setara client desktop (Engine API dan halaman `design.md` yang sama); notifikasi latar belakang lewat layanan push (PoC-04); semua runtime bot di engine Windows/Linux milik pengguna, PC atau VPS (K-1, 20 Des 2026) | Engine 24/7 tidak terjamin di Android; satu codebase Tauri dan satu Engine API memberi kesetaraan fungsi tanpa menjalankan engine di perangkat | `OD-16` ditutup; `FR-PLAT-03`, `FR-PLAT-06`, PoC-04 |
| Koneksi client ↔ engine lewat profil koneksi: loopback, LAN/Tailscale, VPS via Tailscale (utama), atau VPS via domain publik di belakang reverse proxy TLS + token perangkat; tanpa base URL tertanam di binary; engine tidak membuka Engine API langsung ke internet publik; MCP bukan jalur UI↔engine (K-2, 20 Des 2026) | Engine memegang akses trading; jalur privat terautentikasi mengecilkan permukaan serangan; profil membuat perubahan alamat tanpa rilis ulang | `FR-PLAT-06`, ADR-029, `TO-05`, `NFR-08` |
| AIGES (engine, client, server lisensi) tidak menyimpan kredensial login broker MT5: dikirim satu arah dari UI lewat Engine API ke bridge untuk login, lalu disimpan terminal MT5 milik pengguna di mesin lokal/VPS pengguna; tambah akun dan enable trading lewat approve gate tercatat di ledger tanpa password; kredensial yang dipakai engine berulang (mis. key Exness) tetap ADR-035 (K-3, 20 Des 2026) | Kredensial tetap di perangkat milik pengguna; AIGES tidak menjadi tempat penyimpanan kredensial broker | `FR-BOT-28`, `FR-BOT-27`, ARCHITECTURE Bab 3 dan 12.3, PoC-11 |
| MT5 multi-akun hybrid: mode Managed (instance per akun; instalasi yang ada atau portable di data dir AIGES per OS) dan mode Attach (sinkron dari terminal yang sudah login, tanpa membaca file akun MT5); enable Algo Trading lewat bridge dengan approve gate; batas instance per mesin dari PoC-11 (K-4, 20 Des 2026) | Efisien untuk banyak akun di VPS dan tidak merepotkan pengguna yang sudah memakai MT5 | `FR-BOT-28`, `FR-BOT-27`, PoC-11 |
| MCP MT5 sebagai kanal data opsional: allowlist tools baca (deny-by-default), tools order hanya lewat gerbang, versi server MCP dikunci, cara memperoleh API key di VPS dibuktikan di PoC-11 (K-5, 20 Des 2026) | Server MCP pihak ketiga punya banyak tools termasuk order; deny-by-default menjaga invarian jalur order | `FR-BOT-27`, PoC-11 |
| Klasifikasi eksekusi task (risiko Critical/High/Low, mode Single/Paralel, kelas agen A/B/C) dicatat di ROADMAP Bab 4.9; pemetaan kelas ke nama model ditentukan owner di luar repo (K-6, 20 Des 2026) | Memilih kekuatan agen sesuai risiko tanpa mengikat repo ke nama model yang bisa berganti | ROADMAP Bab 4.9 |
| Task P0 boleh mulai saat dependensi teknisnya terpenuhi, tanpa menunggu semua kelas pasar; milestone tetap lulus hanya bila seluruh kriteria terima terpenuhi (K-16, 24 Des 2026) | Saham yang terhalang di provider menahan seluruh riset forex, padahal tidak ada ketergantungan teknis. Aturan progresi Bab 13.3 tidak berubah | Bab 13.2, ROADMAP 3.3 dan 3.5 |
| CFD saham global tetap scope P0 dan tidak diganti indeks; penyebab `trading_disabled` diselidiki sebelum membuat akun baru (K-17, 24 Des 2026) | Mengganti kelas aset mengubah scope; penyebabnya belum diketahui | `FR-EVIDENCE-01`, `A-08`, ROADMAP 3.5 |
| Tahap demo memakai milestone resmi P2-E5 (batch P25-01); tidak ada definisi "Demo Release" lain (K-18, 24 Des 2026) | Satu definisi demo dengan gerbang promosi yang sudah ada | Bab 12.5, ROADMAP 3.5 |
| Prototipe di `ui/reference/` (dasar OpenTick ditambah panel AIGES) adalah source of truth tampilan; acuan Chartwright dicabut (K-20, 24 Des 2026) | Dokumen yang hanya berisi token dan gaya membuat executor mengarang layout | `design.md` v1.0, Bab 5.2, `OD-07`, `OD-12` |
| Larangan order langsung berlaku untuk bot, bukan untuk pengguna. Order manual yang melewati batas risiko hanya diperingatkan (K-21, 24 Des 2026) | Pengguna memegang akunnya sendiri; bot tetap tidak boleh melewati gerbang | `FR-BOT-11`, `FR-BOT-29`, Bab 7.8–7.10, ADR-039 |
| Kill switch menghentikan semua entry baru, termasuk order manual. Order manual boleh ke akun live setelah lolos uji di demo, tanpa menunggu bot (K-23, 24 Des 2026) | Kill switch harus berarti berhenti total; bukti untung bot tidak ada hubungannya dengan order pengguna sendiri | `FR-BOT-29`, `FR-RISK-11`, ADR-039 |
| Satu tampilan untuk semua pengguna; yang berbeda hanya cara memakainya. Istilah trading berbahasa Inggris, penjelasan berbahasa Indonesia (K-22, 24 Des 2026) | UI tidak perlu tahu siapa pemula dan siapa master | `FR-BOT-21`, `FR-UX-02` s.d. `04`, Bab 7.9 |
| Berita menjadi komponen data wajib P1 (P1.1), bukan P0; tetap metadata dan tidak memicu entry sebelum lolos uji. Sumber kalender ekonomi P0 adalah kalender resmi gratis pemerintah dan bank sentral (K-43, 26 Des 2026) | Uji kontribusi berita (`FR-RESEARCH-15`) butuh berita yang waktu terimanya benar-benar tercatat; bila perekaman baru dimulai di P2, data itu tidak ada. Kalender adalah pengendali risiko, bukan sumber sinyal | `FR-DATA-09`, `TP-08`, `DR-07`, `OD-06`, `OD-14`, ADR-015, ROADMAP 3.5 |
| Kesamaan data pasar dibandingkan dengan Market Data Digest (tanpa `data_quality`/`availability`); Full Database Digest tetap mencakup seluruh data. Koreksi label `GAP→FRESH` boleh mengubah Full Database Digest, tetapi Market Data Digest wajib cocok; perbedaan data pasar selain pengecualian K-40 tetap `FAIL`. DB baru P0A-22 disetujui sebagai calon baseline berlabel benar dan belum menjadi canonical baseline sampai diverifikasi auditor (K-44, 26 Des 2026) | Label kualitas dan availability adalah data yang wajib benar tetapi boleh dikoreksi tanpa mengubah data pasar; digest tunggal yang memuat keduanya tidak dapat memisahkan kesamaan data pasar dari koreksi label. Verifikasi auditor tetap wajib sebelum baseline atau finding ditetapkan | `P0A-22` kriteria 4; `P0A-16-F2`; `P0A-22-F1`; ARCHITECTURE Bab 8.5 dan ADR-040 |

---

## 16. Glosarium

| Istilah | Arti |
|---|---|
| **EA (Expert Advisor)** | Sistem trading otomatis yang menganalisis dan, setelah otorisasi, mengeksekusi transaksi. |
| **SAKSI** | Modul simulator dan evidence AIGES; menilai sinyal tanpa entry nyata. |
| **ABSTAIN** | Keputusan sah untuk tidak menerbitkan kandidat (`ABSTAIN_NO_SETUP` atau `ABSTAIN_INSUFFICIENT_DATA`). |
| **Forecast** | Output numerik sumber atau strategi dengan definisi dan skala tertulis; dijumlah berbobot menjadi forecast bersih. |
| **Gerbang (gate)** | Output deterministik `PASS`/`REDUCE`/`BLOCK` dari aturan eksplisit; diterapkan sesudah forecast bersih. |
| **Event exit** | Event bertimestamp dari Research Engine yang meminta penutupan posisi sinyal; dieksekusi SAKSI sebagai market order. |
| **Forward exposure** | Potensi kerugian tambahan dari harga sekarang sampai SL (atau harga keluar stres) untuk posisi terbuka. |
| **Leverage efektif** | Gross notional exposure dibagi equity akun; milik AIGES, bukan leverage broker. |
| **Scope Configuration** | Pilihan instrumen, watchlist, kelas pasar, dan strategi yang diteliti; terpisah dari rules risiko. |
| **Market Discovery** | Layanan yang memilih instrumen yang layak diteliti dengan alasan eksplisit; menghasilkan prioritas, bukan sinyal. |
| **Top Mover** | Peringkat instrumen dengan pergerakan/aktivitas terbesar; salah satu input Discovery. |
| **Bot per-job** | Tim atau petugas dengan tugas spesifik (pasar atau jenis analisis) yang dikoordinasikan Bot Engine Manager. |
| **Market Profile** | Spesifikasi berversi per listing/kontrak: tick/pip, lot, jam perdagangan, batas harga, biaya, swap/funding, aturan venue. |
| **Point-in-time (PIT)** | Prinsip bahwa keputusan historis hanya memakai informasi yang benar-benar tersedia saat keputusan dibuat. |
| **Tiered Evidence** | Model bukti P0: jalur operasional untuk tiga kelas pasar dan satu jalur mendalam sampai statistik. |
| **Technical PASS** | Bukti bahwa data, simulator, ledger, dan perhitungan berjalan benar. |
| **Simulation Assumption Validity** | Bukti bahwa asumsi simulasi eksplisit, berversi, konservatif, dan diuji sensitivitasnya. |
| **Statistical PASS** | Bukti edge historis yang kuat dan stabil setelah biaya. |
| **R** | Satuan hasil relatif terhadap risiko terencana; 1R = kerugian bila SL tercapai. |
| **MFE / MAE** | Maximum Favorable / Adverse Excursion: pergerakan terbaik / terburuk selama posisi terbuka. |
| **Counterfactual** | Penilaian kandidat yang ditolak Risk/Event seolah-olah diambil, untuk menilai apakah penolakan itu tepat. |
| **Primary Signal Quality / Portfolio-Constrained** | Dua kohor penilaian kandidat yang lolos: tanpa dan dengan batas portfolio Tier 2. |
| **Master rules** | Aturan risiko tertinggi yang ditetapkan pengguna; bot hanya boleh memperketat. |
| **Event Gate** | Komponen yang menilai kondisi event dan pasar (`CLEAR`/`WARNING`/`LOCKOUT`). |
| **Risk Engine / Risk Guard** | Komponen yang menilai risiko kandidat (`ALLOW`/`REDUCE`/`REJECT`/`HALT`) dan memegang veto. |
| **Trade Proposal** | Rencana transaksi per provider/akun; hipotetis di P0. |
| **Execution Order** | Perintah nyata ke provider setelah otorisasi; tahap eksekusi. |
| **`stale_mark`** | Harga terakhir sebelum instrumen tidak dapat diperdagangkan, ditandai tidak likuid. |
| **Fail-closed** | Bila data atau state tidak terverifikasi, tindakan berisiko dihentikan, bukan ditebak. |
| **Level otomasi (L0–L3)** | Seberapa jauh bot bekerja sendiri per akun: research saja, notifikasi, approve, atau auto-trade. |
| **Signal Card** | Format tetap hasil sinyal per akun: provider, akun, pair, entry, SL/TP, lot, biaya, net RR, budget. |
| **Batas margin** | Persentase equity yang boleh terpakai sebagai margin (keputusan owner: alokasi 30%). |
| **Net RR** | Rasio untung terhadap rugi setelah spread, komisi, dan swap. |
| **Winrate minimum impas** | Winrate minimum agar strategi tidak rugi pada net RR tertentu: `1 ÷ (1 + net RR)`. |
| **Strategy library / Strategy Builder** | Kumpulan strategi berversi yang diuji SAKSI; builder untuk strategi buatan pengguna. |
| **Strategi awal vs baseline pembanding** | Strategi awal adalah strategi pertama yang diuji; baseline pembanding adalah strategi sederhana sebagai patokan. |
| **Rekam jejak terverifikasi** | Catatan sinyal ber-hash dan bercap waktu sebelum hasilnya diketahui, sehingga tidak dapat diedit atau dipilih-pilih. |
| **Strategy–market router** | Bagian Discovery yang memilih strategi berdasarkan bukti kecocokannya dengan instrumen, regime, dan sesi. |
| **Tick volume** | Jumlah perubahan harga yang tercatat broker; bukan volume transaksi pasar forex. |

---

## Lampiran A. Peta Perubahan dari v0.12

Peta ini membantu membaca dokumen riset dan arsip yang masih memakai penomoran v0.12. Dokumen aktif (`ARCHITECTURE.md`, `ROADMAP.md`, milestone) sudah memakai ID v0.13. Restrukturisasi v0.13 tidak menghapus requirement. Semua ID `FR-*` dan `NFR-*` v0.12 tetap ada; perubahan isinya tercantum di A.3.

### A.1 Peta bab

| v0.12 | v0.13 |
|---|---|
| Kontrol dokumen dan catatan perubahan panjang | Kontrol Dokumen; riwayat dicatat git; alasan keputusan di Bab 15.4 |
| Bab 1 Ringkasan, 1.1 Pipeline | Bab 1 dan Bab 7.1 |
| Bab 1.2 Objek keputusan | Bab 7.3 |
| Bab 2 Masalah | Bab 2 (ditambah PB-05) |
| Bab 3 Tujuan dan ukuran | Bab 3.3–3.4 |
| Bab 4 Pengguna | Bab 4 (model produk, persona, value proposition, use case) |
| Bab 5.1–5.3 Scope | Bab 5.1–5.3 |
| Bab 6 Prinsip (penomoran ganda "9") | Bab 6 (prinsip 1–10) |
| Bab 7 tabel sub-gerbang | Bab 13.2 |
| Bab 7.0 FR-EVIDENCE | Bab 8.1 |
| Bab 7.1 FR-DATA | Bab 8.2 |
| Bab 7.2 FR-RESEARCH | Bab 7.3, 7.6, 8.3 |
| Bab 7.3 FR-SAKSI | Bab 8.6 |
| Bab 7.3.1 Kontrak simulator (penomoran ganda "10") | Bab 8.6.1 dengan ID `SAKSI-C01` s.d. `C13` |
| Bab 7.4 FR-RISK | Bab 7.8 dan 8.5 |
| Bab 7.5 FR-EVENT | Bab 8.4 |
| Bab 7.6 FR-BOT | Bab 7.4 dan 8.7 |
| Bab 7.7 Workspace, Master/Beginner | Bab 7.7 dan 7.9 |
| Bab 7.8 Matriks traceability | Fase dan milestone utama → Bab 13.2 dan kolom Fase. Pemilik implementasi (crate) dan rincian evidence → dipindah ke ARCHITECTURE dan ROADMAP saat dokumen itu direstrukturisasi; sementara tetap tersedia di PRD v0.12 (riwayat git). |
| Bab 8 NFR, 8.1 Tata kelola | Bab 9 |
| Bab 9 Kebutuhan data | Bab 10 (`DR-01` s.d. `DR-08`) |
| Bab 10 Integrasi | Bab 11 |
| Bab 11 Kriteria penerimaan | Bab 12 (`TP-`, `SAV-`, `SP-`, `PR-`) |
| Bab 12 Risiko | Bab 14 (`R-01` s.d. `R-12`) |
| Bab 13 Tahapan | Bab 13 |
| Bab 14 Keputusan terbuka, Defer A/B/C | Bab 15.2–15.3 (`OD-01` s.d. `OD-08`) |
| Bab 15 tabel konsolidasi konflik | Penyelesaiannya sudah tertuang di bab terkait; daftar keputusan terbuka tambahan → `OD-09` s.d. `OD-17` (penomoran ganda "13" diperbaiki) |
| — (dari ROADMAP Bab 5) | `OD-18`, `OD-19` |
| Lampiran A Source inventory | Lampiran B.1 |
| Lampiran B Harvest Matrix | Lampiran B.2 |

### A.2 Rujukan lama ke ID baru

| Rujukan v0.12 | ID v0.13 |
|---|---|
| Bab 7.3.1 poin 1–9 | `SAKSI-C01` s.d. `SAKSI-C09` |
| Bab 7.3.1 poin 10 (Primary/counterfactual) | `SAKSI-C10` |
| Bab 7.3.1 poin "10" kedua (partial TP/trailing) | `SAKSI-C11` |
| Bab 7.3.1 poin 12 (portfolio simulation) | `SAKSI-C12` |
| Bab 7.3.1 poin 13 (rekonstruksi/snapshot) | `SAKSI-C13` |
| Bab 11.1 #1 s.d. #10 | `TP-01` s.d. `TP-10` |
| Bab 11.2 kriteria 1–8 | `SP-01` s.d. `SP-08` |
| Bab 11.3 poin 1–6 | `PR-01` s.d. `PR-06` |
| Bab 14 #1–#8 | `OD-01` s.d. `OD-08` |
| Bab 15 #10–#15, #17 | `OD-09` s.d. `OD-15`, `OD-17` |
| Bab 15 #16 (headless-first, topologi UI) | Diputuskan (Bab 15.4); sisa pertanyaan Android → `OD-16` |

### A.3 Perubahan isi yang perlu diketahui

| Perubahan | Alasan |
|---|---|
| AIGES diposisikan sebagai workspace analisis dengan research engine sebagai otak utama dan bot pendukung, bukan bot 24 jam; tanpa jaminan profit. Menggantikan framing "research workspace personal". | Keputusan owner 17 Des 2026. Aturan keselamatan tidak berubah: live tidak pernah dibuka otomatis. |
| Model produk: proprietary, distribusi binary, satu operator per instalasi, server lisensi (Bab 4.1, `FR-PLAT-04`/`05`). Menggantikan "personal, bukan produk publik". | Keputusan owner 17 Des 2026. |
| Fitur pembeda P1/P2 (Bab 7.12): `FR-SAKSI-16` s.d. `19`, `FR-RESEARCH-20`, `FR-BOT-23`, `FR-UX-05`/`06`. | Keputusan owner 17 Des 2026; tidak menambah beban P0. |
| Requirement baru: `FR-RESEARCH-18`/`19`, `FR-RISK-15`, `FR-BOT-22`, `FR-UX-01` s.d. `04`, `FR-PLAT-01` s.d. `05`. | Keputusan owner 17 Des 2026 (level otomasi, Signal Card, strategy library, platform, Exness, TP setelah biaya). |
| `NFR-08` dipindah ke P1 sebagai gerbang sebelum Engine API (`FR-PLAT-02`); `FR-BOT-19` diberi catatan bahwa pemisahan engine–UI sudah diwajibkan `FR-PLAT-01`/`02`. | Konsistensi fase, dicatat saat PRD disetujui 18 Des 2026. |
| Alokasi 30% didefinisikan sebagai batas margin; risiko per trade dan batas rugi dalam persentase (`FR-RISK-03`, Bab 8.5). | Keputusan owner 17 Des 2026. |
| `FR-RESEARCH-08` memakai `CandidateLifecycle` kanonis dengan pemetaan state lama. | Selaras dengan ADR-025 yang sudah diterima owner. |
| Urutan headless-first dicatat sebagai keputusan owner (Bab 15.4); `OD-16` kini hanya soal engine di Android. | ARCHITECTURE Bab 17 dan ROADMAP Bab 5 mencatatnya sebagai keputusan yang sudah ditetapkan. |
| Ditambah masalah PB-05 (instrumen terbaik selalu berubah). | Alasan owner untuk Discovery universal, konsisten dengan ADR-020. |
| Ditambah kriteria eksplisit Simulation Assumption Validity (`SAV-01` s.d. `03`). | v0.12 mendefinisikan gerbang ini tanpa daftar kriteria; isinya diambil dari definisi yang sudah ada, tanpa aturan baru. |

### A.4 Catatan v0.14

Perubahan v0.14 dicatat di Lampiran C.

---

## Lampiran B. Sumber Konsolidasi dan Kebijakan Warisan

### B.1 Sumber konsolidasi awal

| Sumber | Versi/tanggal | Peran | Arsip |
|---|---|---|---|
| Dokumen konsep AIGES (`rangkuman_0_3jcc.md`) | 15 Des 2026 | Visi, filosofi, pipeline end-to-end, kapabilitas jangka panjang | `archive/2026-12-15-pre-consolidation/CONCEPT-AIGES-source.md` |
| PRD AIGES | v0.4, 14 Des 2026 (91 requirement) | Requirement, scope, fase, acceptance, open decisions | `archive/2026-12-15-pre-consolidation/PRD-AIGES-v0.4.md` |
| architecture.md | v0.3 revised draft, 14 Des 2026 | Batas komponen, process boundary, stack, fase | `archive/2026-12-15-pre-consolidation/architecture-v0.3.md` |

Hash SHA-256 sumber saat konsolidasi:

- Konsep: `c3a43191fb1f108876e7ff0c424e72e46225edcac3831e1738747fa944e184fe`
- PRD v0.4: `866fcfbd3ba68ed336f62a87edb62b6f1808d4e3cd16e31d22e159d530b79639`
- architecture.md v0.3: `20be00da64af113ce62d440202c0f9dc5acb916a460e7ad8d36888231c9cd218`

Label status yang dipakai: **Confirmed** (keputusan eksplisit), **Proposed Design** (rancangan yang belum baseline final), **Deferred** (dipertahankan dalam visi, menunggu fase), **Open Decision** (belum ditentukan dan tidak boleh diisi asumsi), **Implementation Constraint** (batas teknis/data/provider/keselamatan yang mengikat).

Requirement hanya berasal dari keputusan/gagasan pengguna dan item matriks berstatus Adopt/Adapt. Item Reject tidak menjadi requirement, kecuali PE-44 dan PE-45 yang menjadi larangan (`NFR-02`, `NFR-01`). Item Defer masuk Bab 15.3. Usulan asisten yang belum diputuskan pengguna masuk Bab 15, bukan requirement.

### B.2 Reference Harvest Matrix

Inventaris lengkap 107 item ada di `research/REFERENCE-HARVEST-MATRIX.md`.

| Keputusan | ForexEngine lama | PEARL | Total |
|---|---:|---:|---:|
| Adopt | 15 | 2 | 17 |
| Adapt | 29 | 28 | 57 |
| Reject | 4 | 10 | 14 |
| Defer | 5 | 14 | 19 |
| **Total** | **53** | **54** | **107** |

Prioritas matriks: P0 = 36 item, P1 = 36 item, P2 = 35 item. Prioritas matriks menilai nilai warisan; fase PRD menilai urutan pembuktian.

**Kebijakan warisan:**

- **Adopt** — prinsip/kontrak diambil apa adanya menjadi requirement.
- **Adapt** — konsep diambil dan dibangun ulang dengan cara AIGES.
- **Reject** — ditolak dengan alasan tertulis dan tidak menjadi requirement.
- **Defer** — ditunda sampai gerbang pembukanya terpenuhi (Bab 15.3).
- Konsep PEARL dibangun ulang secara orisinal; kode, profile, parameter, dan aset proprietary PEARL tidak disalin.
- ForexEngine lama adalah proyek pengguna dan boleh dipakai ulang bila source-nya tersedia dan terverifikasi; sampai saat itu statusnya klaim sumber, bukan baseline terverifikasi.
- Naik menjadi requirement tidak sama dengan terbukti bekerja. Setiap requirement tetap wajib diverifikasi, dan kualitas sinyal/engine tetap harus dibuktikan SAKSI sebelum menyentuh modal.

---

## Lampiran C. Perubahan v0.14

v0.14 menerapkan keputusan owner dari seri diskusi 18 Desember 2026. Alasan dan pembahasan lengkap ada di dev note keputusan (`docs/dev-notes/2026-12-18-*-decisions.md`) dan rancangan suite SAKSI; dokumen tersebut tetap pendukung, bukan source of truth. Tidak ada requirement yang dihapus.

### C.1 Peta konflik ke perubahan

| Konflik | Perubahan di v0.14 |
|---|---|
| K-01, K-35 | `FR-RESEARCH-05`: trend following/time-series momentum dan carry sebagai kandidat utama |
| K-02, K-03 | `FR-RESEARCH-11`: penggabungan forecast berbobot sama rata, ABSTAIN berdasarkan ambang |
| K-04, K-07 | `FR-RESEARCH-21`: kontrak forecast/gerbang, satu keluarga satu suara, gerbang diuji counterfactual; Bab 7.6 |
| K-05 | Sizing kontinu dari forecast bersih menyusul setelah versi biner (`OD-17`); arsitektur menyiapkan pengali (ARCHITECTURE Bab 10.3) |
| K-06 | `SP-03`: dua benchmark nol |
| K-08 | `FR-RESEARCH-06`: bukti pendukung/penentang sebagai penjelasan |
| K-09 | `FR-DATA-10`: rekaman bertingkat, buffer sebelum sinyal, kapasitas watchlist |
| K-10, K-11 | `FR-DATA-11`: lossless, integritas, retensi; format tick lewat PoC-10 |
| K-12 | `FR-SAKSI-20`, `SAKSI-C14` |
| K-13 | `FR-RESEARCH-07`: daftar leg dan porsi, aturan pembatalan, tanpa asumsi biaya di sinyal |
| K-14 | `SAKSI-C11`: layering sebagai varian P1 |
| K-15 | PoC-10 di ROADMAP Bab 6 |
| K-16 | `FR-BOT-02`: pemanggilan worker langsung |
| K-17 | `FR-RESEARCH-07`, `FR-SAKSI-03`: asal instrumen |
| K-18, K-22 | Bab 7.10, `FR-UX-01`, `FR-UX-02`: "Pakai sinyal" dan status strategi |
| K-19 | `FR-BOT-24` |
| K-20 | Bab 7.8: Scope Configuration |
| K-21 | Bab 7.4; ARCHITECTURE Bab 5.2 |
| K-23 | `FR-RISK-04`, Bab 8.5 definisi daily loss |
| K-24 | `FR-RISK-16` |
| K-25 | `FR-RISK-17` |
| K-26 | `FR-RISK-11`, `FR-RISK-18` |
| K-27 | `FR-RISK-19`, Bab 8.5 sizing dengan stres |
| K-28 | `FR-RISK-20` |
| K-29 | `FR-RISK-21` |
| K-30 | Bab 8.5 tabel ABSTAIN vs penolakan Risk; `FR-RISK-05`, `06`, `15` |
| K-31 | Bab 7.8 struktur rules; `OD-23` |
| K-32 | `AS-02`, `OD-03` |
| K-33 | `FR-RISK-15`: pengecualian exit signal reversal; `OD-21` |
| K-34 | `FR-RESEARCH-22`, `SAKSI-C11` |
| K-36 | Bab 12.4: isi pra-registrasi |
| K-37 | `FR-SAKSI-21` |
| K-38 | `FR-SAKSI-22` |

### C.2 Semantik eksekusi SAKSI

| Keputusan | Lokasi |
|---|---|
| O-1 jenis order dan slippage; trade-through satu tick; marketable vs menunggu | `SAKSI-C01`, `SAKSI-C02`, `SAKSI-C04` |
| O-2 komponen `planned_risk` | Bab 8.5 |
| O-3 profil swap berversi | `SAKSI-C08` |
| O-4, O-5 event exit sebagai market order; latency inklusif | `SAKSI-C01`, `SAKSI-C11` |
| O-6 konversi mata uang | `SAKSI-C08` |
| O-7 ALLOW/REDUCE/REJECT/HALT | Bab 8.5, `SAKSI-C12` |
| O-9 harga di luar zona sisi menguntungkan | `SAKSI-C02` |
| O-10 forecast nol | `OD-17` (arah baseline) |
| O-11 timeout | `SAKSI-C09` |
| O-12 satuan R | `SAKSI-C15` |
| O-13 data bar-only | `SAKSI-C03`, `OD-15` |
| O-14 forward exposure | Bab 8.5 definisi |
| O-15 expiry inklusif | `SAKSI-C02` |
| O-16 celah feed | `SAKSI-C14` |
| D-04a kontrak stres dan sizing | Bab 8.5, `FR-RISK-19` |
| D-04b dan pertanyaan S-1 s.d. S-4 | `OD-22` |
| O-8 evaluator referensi | ARCHITECTURE ADR-038 |

### C.3 Status keputusan

- Keputusan Poin 1 s.d. 4 dan semantik SAKSI berstatus keputusan owner.
- Poin 5 (baseline) berstatus *Accepted Direction*: `OD-01` dan `OD-17` tetap terbuka.
- Suite sintetis v1 terkunci; perubahan v1.1 (P-11) berstatus *Proposed Change* sampai `OD-22` diputuskan.

---

## Lampiran D. Perubahan v0.15

v0.15 menerapkan perintah penyelarasan owner 20 Desember 2026 atas item pending: 16 ide di `docs/dev-notes/2026-12-19-ide-fitur-rekomendasi.md` dipromosikan menjadi requirement, dan penyempurnaan metodologi dari `docs/dev-notes/2026-12-18-baseline-strategy-decisions.md` Bab 10 masuk ke `SP-03`/Bab 12.4. Dev note tetap pendukung, bukan source of truth. Tidak ada requirement yang dihapus. `OD-01`, `OD-03`, `OD-15`, `OD-17`, dan `OD-22` tetap terbuka; suite SAKSI v1 tidak berubah dan v1.1 tetap *Proposed Change* sampai `OD-22`.

### D.1 Peta 16 ide ke requirement

| Ide | Requirement | Fase | Catatan penyesuaian |
|---|---|---|---|
| 1. Automatic Hypothesis Registry | `FR-RESEARCH-23` | P0-B | Run ulang hash sama tidak ditolak (diperlukan uji reproduksibilitas); trial unik dihitung dari konfigurasi |
| 2. Live Data Quality Score | `FR-DATA-12` | P0-A/P1 | Melengkapi `FR-DATA-06`/`NFR-04` |
| 3. Signal Confidence Heatmap | `FR-SAKSI-23` | P0-C/P1.4 | Ditambah syarat sampel+ketidakpastian per sel dan peringatan multiple testing |
| 4. Session Warm-up Period | `FR-EVENT-09` | P0-A/P0-B | Dijadikan hipotesis yang diukur dulu, bukan asumsi spread |
| 5. Drawdown Fingerprint | `FR-SAKSI-24` | P1.3 | Ditulis sebagai input drift monitor `FR-SAKSI-15`, bukan kill switch |
| 6. Provider Failover Logic | `FR-DATA-13` | P1 | Wajib tandai sumber fallback dan catat di SimulationManifest |
| 7. Correlated Position Alert | `FR-RISK-22` | P1.3 | Melengkapi cluster risk `FR-RISK-20`; informasi, bukan auto-close |
| 8. Order Timing Optimizer | `FR-DATA-14` | P0-A/P2 | Profil spread diukur dulu; tidak meng-override entry |
| 9. Partial Position Scaling | `FR-RISK-23` | P1.2 | Wajib pra-rencana; menegakkan larangan averaging down `FR-BOT-03` |
| 10. Strategy Performance Attribution | `FR-SAKSI-25` | P1.3 | — |
| 11. MT5 Bridge Health Dashboard | `FR-BOT-25` | P2-E2 | Merinci heartbeat/fail-closed `FR-BOT-18`/`NFR-04` |
| 12. Cross-Strategy Interference Monitor | `FR-RISK-24` | P1.2 | Alternatif netting portofolio `FR-RESEARCH-11`, bukan hanya konfirmasi owner |
| 13. Research Replay Mode | `FR-UX-07` | P1.3/P1.4 | Melengkapi replay `FR-DATA-08`/`SAKSI-C13` |
| 14. Adaptive Cooldown | `FR-RISK-25` | P1.3 | Ambang dari distribusi streak + jumlah trade (bukan 0,55^n); wajib pra-registrasi |
| 15. Broker Execution Quality Monitor Extended | `FR-BOT-26` | P2-E1 | Memperluas `FR-BOT-23` |
| 16. MT5 sebagai Jembatan Provider (hybrid) | `FR-BOT-27` | P2-E1/E2 | Tanpa bundling; token dari UI bukan memori; order tetap lewat gerbang; aktivasi menunggu PoC |

### D.2 Penyempurnaan SP-03 dan Bab 12.4

- `SP-03` benchmark acak: dicocokkan pada distribusi waktu, arah, eksposur, risiko, dan biaya.
- `SP-03` benchmark pasif forex: carry atau no-trade (buy-and-hold ber-vol-target tidak bermakna untuk pair).
- Bab 12.4: pra-registrasi wajib tanggal awal/cutoff in-sample/holdout eksak; holdout yang sudah dilihat hangus; ketidakpastian dari block bootstrap dengan uji sensitivitas panjang blok.
- Batasan: tidak mengubah ambang kriteria PASS, tidak mengunci EWMAC 16/64, tidak menyentuh `OD-01`.
