<p align="center">
    <img width="240" src=".github/logo.png" title="AIGES logo"><br />
    <img src="https://img.shields.io/badge/status-P0%20Universal%20Foundation-0f766e?style=for-the-badge" title="Project status">
    <img src="https://img.shields.io/badge/license-Proprietary-d6b25e?style=for-the-badge" title="License">
</p>

# AIGES

**Status dokumentasi:** BASELINE LOKAL BELUM TER-COMMIT (PRD v0.12 / ARCHITECTURE v0.11 / ROADMAP v1.7 — P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE; KESIAPAN ADAPTER BELUM TERBUKTI)  
**Source of truth produk:** [`PRD.md`](docs/PRD.md) v0.12  
**Source of truth teknis:** [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) v0.11  
**Aturan kerja:** [`RULES.md`](docs/RULES.md)  
**Entry point coding agent:** [`AGENTS.md`](AGENTS.md)

AIGES adalah workspace riset pasar personal untuk membangun, menguji, dan mengukur keputusan trading berbasis bukti. AIGES bukan sekadar signal generator BUY/SELL dan bukan trading bot yang langsung mengeksekusi indikator.

Alur intinya:

```text
Market Data
  -> Research Engine
  -> Research Signal / ABSTAIN
  -> Risk Guard + Event Gate
  -> SAKSI Shadow Evaluation
  -> Evidence & Statistical Evaluation
  -> Trade Proposal
  -> Execution Order
  -> Outcome Feedback
```

Trade Proposal dan Execution Order adalah tahap akhir. AIGES dibangun untuk analisis universal forex, saham global tanpa batasan negara/bursa, dan crypto; tidak ada pair/instrumen terkunci. Market Discovery mencari peluang dari pasar mana pun yang datanya layak, dan prioritas pekerjaan bukan pengabaian. Sampel lama hanya contoh validasi.

## ✨ Features

### Fitur dan kapabilitas

Status di bawah mengikuti PRD v0.12 dan ARCHITECTURE v0.11. Repository berisi dokumentasi, artefak riset, dan vertical slice lama sebagai contoh/fondasi; kesiapan semua pasar/provider belum terbukti dan aplikasi belum menjadi produk yang dapat dijalankan.

| Kapabilitas | Fungsi | Input -> output | Status |
|---|---|---|---|
| Data Intelligence | Mengumpulkan, memvalidasi, menormalisasi, dan mengarantina data | Data provider -> data tervalidasi atau karantina | Planned P0 |
| Historical Market Repository | Menyediakan konteks historis dan universe berversi | Data historis -> dataset riset | Planned P0-A |
| Price Recorder | Merekam harga berinterval dan gap eksplisit | Feed/sesi -> rekaman harga | Planned P0-A |
| Research Engine | Membaca regime, struktur, teknikal/momentum, konteks/event, lalu setup | Data tervalidasi -> Research Signal/ABSTAIN | Planned P0-B baseline |
| Risk Guard | Menegakkan master rules, sizing, batas risiko, dan veto | Signal + rules -> ALLOW/REDUCE/REJECT/HALT | Planned P0 rules; kontrol eksekusi P1 |
| Event Gate | Mengklasifikasikan event dan market condition | Kalender global/event -> lockout atau izin bersyarat | Fondasi P0 |
| SAKSI | Mensimulasikan hasil sinyal tanpa entry nyata | Signal + rekaman harga -> outcome dan evidence | Planned P0-C |
| Statistical Evaluation | Menilai expectancy, ketidakpastian, degradasi, dan baseline | Hasil SAKSI -> keputusan bukti | Planned P0-D |
| Bot Engine Manager & tim pasar | Mengatur tim forex/saham/crypto, petugas spesialis, prioritas, dan layanan bersama | Job/availability/prioritas -> pekerjaan terkoordinasi | Fondasi P0; otomasi diperdalam bertahap |
| Calibration/Strategy Lab | Menguji kombinasi parameter dan hipotesis | Profile -> laporan validasi | Planned P1 |
| Trade Proposal | Menyesuaikan sinyal ke provider dan akun | Research Signal -> proposal per akun | Deferred tahap eksekusi |
| Execution | Mengirim dan merekonsiliasi order nyata | Proposal terotorisasi -> Execution Order/fill | Deferred P2 |
| Adapter pasar/venue | Forex, bursa saham global (IDX salah satu contoh), dan crypto dengan profil/kalender/biaya masing-masing | Data provider -> riset/evaluasi terpisah | Bertahap berdasarkan kesiapan |
| Market Discovery | Prioritas penelitian beralasan lintas pasar; mencatat non-prioritas | Registry/data/availability -> prioritas penelitian | Fondasi P0 |

Fitur pendukung P0 yang sudah ditetapkan:

- Cakupan universal forex, saham global tanpa batasan negara/bursa, dan crypto; tidak ada pair/instrumen terkunci.
- Data bid/ask atau spread historis yang dapat diaudit, timestamp UTC, sesi Asia/London/New York dan rollover.
- Kalender Ekonomi global relevan per instrumen sebagai sumber deteksi Event Gate.
- Berita hanya metadata konteks, bukan input sinyal.
- IDX hanya salah satu bursa saham; Top Mover hanya masukan discovery, bukan pemicu entry.

### Apa yang dapat dilakukan AIGES?

Workflow yang dirancang:

1. **Mengelola data pasar.** Data historis dan rekaman berinterval disimpan dengan identitas sumber, timestamp, sesi, dan status kualitas.
2. **Menganalisis pasar.** Research Engine membaca regime dan struktur sebelum memakai indikator sebagai fitur pendukung.
3. **Meneliti hipotesis.** Pattern diperlakukan sebagai hipotesis berversi dengan kondisi pembentukan, konfirmasi, invalidasi, parameter, dan horizon.
4. **Menghasilkan keputusan.** Outputnya Research Signal atau ABSTAIN, lengkap dengan entry zone, invalidasi, SL/TP bila berkandidat, expiry, dan bukti.
5. **Memeriksa risiko dan event.** Risk Guard serta Event Gate dapat menolak, mengurangi, atau mengunci kandidat.
6. **Menguji di SAKSI.** Sinyal diikuti memakai harga sesudahnya tanpa entry nyata, termasuk biaya dan ambiguitas fill.
7. **Mengukur kualitas.** Expectancy, MFE/MAE, drawdown, degradasi out-of-sample, dan ketidakpastian dilaporkan.
8. **Menyimpan evidence.** Keputusan dan hasil dapat direkonstruksi untuk evaluasi berikutnya.
9. **Menyiapkan eksekusi secara bertahap.** Hanya versi engine yang lolos gerbang promosi dapat menjadi Trade Proposal dan Execution Order.

## 🚀 Getting started

### AIGES dibuat untuk apa?

AIGES dibuat untuk menjawab pertanyaan yang lebih ketat daripada “pasar sedang BUY atau SELL?”:

- Kondisi pasar apa yang mendukung atau menolak sebuah setup?
- Apakah peluangnya masih valid?
- Di mana tesisnya salah?
- Berapa risiko bersih setelah spread, komisi, pajak/swap, dan slippage?
- Apakah sinyal layak untuk akun dan provider tertentu?
- Jika tidak dieksekusi, apakah sinyal itu sebenarnya akan untung atau rugi?
- Apakah strategi benar-benar punya edge berdasarkan pengujian out-of-sample?

Target penggunanya adalah satu operator personal yang merancang, mengoperasikan, dan mengendalikan AIGES sendiri. AIGES bukan produk publik atau komersial pada scope saat ini.

### Masalah yang diselesaikan

1. **Sinyal dinilai dari klaim.** Banyak sistem terlihat bagus di chart, tetapi tidak punya catatan audit tentang apa yang sinyalnya hasilkan setelah biaya realistis.
2. **Indikator dihitung berulang.** RSI, MACD, moving average, Bollinger Bands, dan Fibonacci dapat mengukur fenomena yang sama; jumlah indikator searah bukan bukti independen.
3. **Timing dan event diabaikan.** Sistem yang memaksa sinyal sepanjang waktu dapat masuk saat sesi sepi, spread lebar, likuiditas tipis, atau sekitar event berisiko.
4. **Risk management hanya fitur tambahan.** Ukuran posisi flat dan batas rugi tidak tertulis membuat bot dapat melanggar batas yang seharusnya tidak dapat ditawar.
5. **Backtest tidak realistis.** Look-ahead bias, survivorship bias, multiple testing, data rekonstruksi, dan pengabaian biaya dapat menciptakan edge semu.
6. **Research, keputusan, simulasi, dan eksekusi tercampur.** Sinyal langsung dianggap perintah order, padahal kelayakan akun, provider, margin, dan biaya dapat berbeda.
7. **Kualitas strategi tidak terukur.** Tanpa pemotongan per versi engine, pattern, regime, dan sesi, strategi yang memburuk sulit dibedakan dari keberuntungan.

### Visi dan misi

#### Visi

Membangun workspace riset pasar personal yang independen, tempat keputusan trading lahir dari hipotesis yang dapat diuji, dibatasi risiko yang tidak dapat dinegosiasi bot, dan dinilai dari bukti sebelum modal nyata dipertimbangkan.

#### Misi

- Menggabungkan pembacaan technical chart taktis dengan data aktual.
- Memisahkan research, risk, simulasi, dan eksekusi.
- Menjadikan ABSTAIN keputusan yang sah.
- Mengukur kualitas sinyal melalui SAKSI sebelum menyentuh modal.
- Menjaga setiap keputusan dapat direkonstruksi dari evidence ledger.
- Mengembangkan kemampuan secara bertahap berdasarkan gerbang bukti, bukan jumlah fitur.

AIGES tidak menjanjikan profit, akurasi prediksi, atau keunggulan yang belum dibuktikan.

### Prinsip fondasi

- **Research-first:** peluang lahir dari hipotesis dan bukti.
- **Risk-first:** Risk Guard memegang veto di bawah master rules pengguna.
- **Evidence-driven:** bukti pendukung dan penentang sama-sama dicatat.
- **Simulation before trust:** versi engine membuktikan dirinya di SAKSI sebelum alokasi modal dipertimbangkan.
- **ABSTAIN is valid:** tidak trading adalah keputusan yang benar ketika bukti tidak cukup.
- **Fail-closed:** data, akun, koneksi, atau state yang tidak terverifikasi menghasilkan NO_TRADE/ABSTAIN.
- **Data spesifik sumber:** identitas instrumen kanonis dibedakan dari listing venue, semantik harga dan capability adapter dinyatakan eksplisit, availability pasar dipisah dari kualitas data, dan data yang tidak tersedia tidak dikarang.
- **Momentum dan timing di atas frekuensi:** AIGES bukan trading brutal 24/7.
- **Personal first:** scope dijaga sempit dan dapat diaudit satu operator.

### Pipeline sederhana

```text
Registry + data valid
  -> Discovery beralasan
  -> Research Report -> ResearchSignal/ABSTAIN
  -> Event/Risk
  -> Trade Proposal hipotetis (jalur mendalam P0)
  -> SAKSI + evidence
  -> Evaluasi statistik/promosi
  -> Trade Proposal provider/akun -> Execution Order (tahap eksekusi)
```

Ini ringkasan satu pipeline kanonis (`ADR-027`); diagram rinci adalah pandangan tahap yang sama. Fitur eksekusi tidak boleh mendahului bukti research dan simulasi.

### Beginner guide

#### Urutan membaca

1. Baca README ini untuk gambaran besar.
2. Baca [`RULES.md`](docs/RULES.md) untuk aturan kerja.
3. Baca [`PRD.md`](docs/PRD.md) untuk masalah, scope, requirement, fase, dan acceptance criteria.
4. Baca [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) untuk modul, tech stack, workflow, dan pipeline.
5. Baca [`design.md`](docs/design.md) hanya bila bekerja pada UI.
6. Baca dokumen pendukung sesuai task, misalnya sampel/artefak lama sebagai contoh validasi, bukan batas cakupan.
7. Coding agent wajib mulai dari [`AGENTS.md`](AGENTS.md).

#### Istilah penting

- **Research Signal:** hasil analisis pasar, bukan perintah order.
- **ABSTAIN:** keputusan sah untuk tidak mengambil peluang.
- **SAKSI:** simulator dan evaluator evidence yang menilai sinyal tanpa entry nyata.
- **Risk Guard:** otoritas veto dan pembatas risiko di bawah master rules.
- **Event Gate:** pengendali respons terhadap event dan market condition.
- **Evidence Ledger:** catatan append-only untuk merekonstruksi keputusan dan hasil.
- **Technical PASS:** data, simulator, ledger, dan perhitungan berjalan benar.
- **Simulation Assumption Validity:** asumsi fill, latency, biaya, gap, dan ambiguitas jujur serta konservatif.
- **Statistical PASS:** bukti edge cukup kuat dan stabil setelah biaya.
- **Trade Proposal:** rencana transaksi untuk provider dan akun tertentu.
- **Execution Order:** perintah aktual ke provider setelah otorisasi.

#### Struktur repository saat ini

Repository AIGES saat ini adalah folder dokumentasi dan riset, bukan aplikasi yang sudah dapat diinstal atau dijalankan.

Root repository hanya berisi file pintu masuk dan metadata proyek:

```text
.
├── Cargo.toml         # Rust workspace (aiges-domain, aiges-data, aiges-storage, aiges-worker)
├── apps/
│   └── worker/        # CLI headless P0-A (BEI ingestion, SQLite, reproducibility)
├── crates/
│   ├── domain/        # kontrak domain, identitas (Ticker/ISIN terpisah), timestamp, quarantine
│   ├── data/          # parser BEI (EoD Basic/Prof/Full/SO DBF/IX/E0X3/ITCH), normalizer, validator
│   └── storage/       # persistensi SQLite + verifikasi readback deterministik
├── README.md          # pengenalan proyek
├── AGENTS.md          # entry point coding agent
├── LICENSE
├── .gitignore
├── docs/
│   ├── PRD.md         # source of truth kebutuhan produk
│   ├── ARCHITECTURE.md # source of truth teknis
│   ├── RULES.md       # aturan kerja dan governance
│   ├── design.md      # kontrak visual UI
│   ├── roadmap/       # master roadmap dan 6 dokumen milestone per phase
│   ├── research/      # inventaris, gap analysis, dan hasil riset historis
│   └── archive/       # dokumen superseded dan sumber pra-konsolidasi
└── research/
    └── p0-a/          # skrip probe dan ringkasan bukti historis IDX
```

Dokumen pendukung dan arsip tidak diletakkan di root agar source of truth dan pintu masuk proyek mudah ditemukan.

Vertical slice IDX headless Rust core eksploratif sudah tersedia sebagai contoh fondasi adapter saham untuk pengujian lokal (`cargo test --workspace` dan `cargo run -p aiges-worker -- ingest-bei --dir research/p0-a/bei --db data/aiges-p0a-bei-sample.sqlite`). Aplikasi desktop Tauri 2 belum dibangun (sengaja ditunda sampai core terbukti).

## 🗺️ Project status and roadmap

| Fase | Tujuan | Status |
|---|---|---|
| P0-A Data, registry & integritas universal | Jalur data nyata forex, saham, dan crypto; adapter mendalam dipilih berdasarkan kualitas data | Sampel/probe lama saja; adapter per pasar belum dibuktikan |
| P0-B Discovery, tim & research baseline | Prioritas beralasan, Manager/tim/layanan bersama, sinyal/ABSTAIN bermetadata | Belum dimulai |
| P0-C SAKSI & rekonstruksi | Menilai sinyal; Primary Signal Quality terpisah dari Primary Portfolio-Constrained | Belum dimulai untuk fondasi universal |
| P0-D Evaluasi statistik | Menilai kualitas out-of-sample terhadap baseline | Belum dimulai |
| P1 Pendalaman cakupan & operasional | Adapter universal, otomasi Manager, Calibration Lab, kontrol keselamatan | Menunggu gerbang P0/prioritas kesiapan |
| P2 Eksekusi & platform | Broker adapter, demo, canary, live setelah promosi | Deferred |

Perpindahan fase mengikuti gerbang bukti di PRD, bukan tanggal. Hasil negatif yang jujur, misalnya edge tidak terbukti, menghentikan promosi dan bukan alasan menambah fitur.

## 🧰 Tech stack

- Rust untuk core domain.
- Tauri 2 untuk desktop shell.
- React + TypeScript sebagai kandidat frontend, belum final.
- SQLite untuk storage P0.
- Serde untuk kontrak data.
- Tokio untuk async I/O.
- Structured tracing untuk observability.
- DuckDB ditunda; Parquet opsional untuk arsip/data besar.

Arsitekturnya modular monolith dengan enam kelompok crate awal: `domain`, `data`, `research`, `risk-event`, `saksi-stats`, dan `storage`.

## 🤝 Contribute

1. Pahami fase aktif dan batas scope di PRD.
2. Baca aturan di `docs/RULES.md`.
3. Periksa kondisi repository aktual.
4. Kerjakan hanya task yang diotorisasi.
5. Sertakan bukti pengujian atau pemeriksaan yang sesuai.
6. Laporkan hal yang belum terverifikasi secara eksplisit.

Pembuatan dokumentasi bukan izin implementasi. Coding hanya dimulai atas perintah eksplisit pengguna.

Lihat juga [`RULES.md`](docs/RULES.md) untuk aturan kerja, [`ROADMAP.md`](docs/roadmap/ROADMAP.md) untuk arah pengembangan, dan [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) untuk gambaran arsitektur proyek.

## 📚 Documentation

- [`PRD.md`](docs/PRD.md) — kebutuhan produk dan scope.
- [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) — struktur dan batas sistem.
- [`RULES.md`](docs/RULES.md) — aturan kerja.
- [`AGENTS.md`](AGENTS.md) — instruksi coding agent.
- [`design.md`](docs/design.md) — kontrak visual UI.
- [`ROADMAP.md`](docs/roadmap/ROADMAP.md) — master roadmap operasional dan status phase (tunduk pada PRD & ARCHITECTURE).
- [`milestones/`](docs/roadmap/milestones/) — enam panduan eksekusi per phase (`P0-A` s.d. `P2`).
- [`REFERENCE-HARVEST-MATRIX.md`](docs/research/REFERENCE-HARVEST-MATRIX.md) — inventaris referensi.
- [`REFERENCE-GAP-ANALYSIS.md`](docs/research/REFERENCE-GAP-ANALYSIS.md) — gap analysis build-versus-reuse.
- [`P0-A-DATA-SOURCE-INVENTORY.md`](docs/research/P0-A-DATA-SOURCE-INVENTORY.md) — inventarisasi sumber data IDX.
- [`P0-A-SAMPLE-TEST-RESULTS.md`](docs/research/P0-A-SAMPLE-TEST-RESULTS.md) — hasil uji sampel P0-A.
- [`RANGKUMAN-GAGASAN-AIGES.md`](docs/research/RANGKUMAN-GAGASAN-AIGES.md) — rangkuman historis.

## 🎫 License

Perangkat lunak proprietary. Hak cipta © 2026 DevKuroX, seluruh hak dilindungi. Penggunaan hanya berdasarkan perjanjian lisensi tertulis atau EULA yang menyertai rilis binary. Lihat [LICENSE](LICENSE).
