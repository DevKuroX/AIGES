# Roadmap — AIGES

## Kontrol dokumen

| Atribut | Keterangan |
|---|---|
| Status | `BASELINE LOKAL BELUM TER-COMMIT v1.7 — EXECUTION ROADMAP (P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE)` |
| Tanggal | 16 Desember 2026 (baseline awal 15 Desember 2026) |
| Source of truth produk | [`PRD.md`](../PRD.md) v0.12 *(baseline lokal belum ter-commit)* |
| Source of truth teknis | [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.11 *(baseline lokal belum ter-commit)* |
| Aturan kerja | [`RULES.md`](../RULES.md) |

> Dokumen ini mengikat urutan pengerjaan, dependensi, gerbang bukti, dan posisi aktual AIGES berdasarkan `PRD.md` v0.12 dan `ARCHITECTURE.md` v0.11 sebagai baseline lokal belum ter-commit. Keputusan owner 16 Desember 2026 menetapkan cakupan universal forex, saham global tanpa batasan negara/bursa, dan crypto serta bukti minimum P0 bertingkat; tidak ada pair/instrumen terkunci. Prioritas implementasi/penelitian berdasarkan ketersediaan pasar, alasan penelitian, kualitas data, biaya, peristiwa, kesiapan adapter, dan sumber daya—bukan pengabaian. Sampel EURUSD/GBPUSD/USDJPY/XAUUSD dan pekerjaan IDX lama hanya contoh/fondasi, bukan batas atau klaim PASS.

## Daftar isi

- [Kontrol dokumen](#kontrol-dokumen)
- [1. Arah Produk](#1-arah-produk)
- [2. Ringkasan Fase](#2-ringkasan-fase)
- [3. Dependensi dan Aturan Progresi](#3-dependensi-dan-aturan-progresi)
- [4. Posisi Proyek Saat Ini](#4-posisi-proyek-saat-ini)
- [5. Keputusan Terbuka dan Gerbang Bukti Eksternal](#5-keputusan-terbuka-dan-gerbang-bukti-eksternal)


## 1. Arah Produk

### 1.1 Tujuan akhir
AIGES adalah **personal universal-market research workspace** bagi satu operator untuk membangun, menguji, dan mengukur keputusan trading berbasis bukti sebelum modal nyata dipertimbangkan. Cakupan produknya **forex, saham global tanpa batasan negara/bursa (IDX salah satu bursa), dan crypto**. Market Discovery mencari peluang dari pasar mana pun yang datanya tersedia/layak; Bot Engine Manager mengatur tim/petugas dan layanan bersama; tiga keputusan—pemilihan instrumen, pemilihan peluang, keputusan transaksi setelah Event/Risk—dipisah. **P0 Tiered Evidence:** forex, saham, dan crypto masing-masing wajib jalur operasional nyata sampai evidence; satu adapter berdasarkan kualitas data menjalani jalur mendalam sampai SAKSI/statistik; dua kelas lain tidak wajib Statistical PASS/kedalaman SAKSI sama.

### 1.2 Prinsip pengembangan dan integritas bukti
1. **Research-first, risk-first, evidence-driven:** peluang lahir dari hipotesis tertulis, Risk Guard + Event Gate memegang veto di bawah master rules, dan kualitas dinilai dari bukti setelah biaya.
2. **Pemisahan keputusan Research / Risk / Event (`ADR-025`):** Research Engine (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`), Risk Guard dua tingkat (`ALLOW`, `REDUCE`, `REJECT`, `HALT`), dan Event Gate (`CLEAR`, `WARNING`, `LOCKOUT`) masing-masing menghasilkan objek keputusan sendiri agar kandidat yang ditolak tetap utuh untuk evaluasi counterfactual SAKSI. Event dinilai per profil pasar/venue (forex sesi/rollover/kalender mata uang; saham jam bursa/libur/suspensi/corporate action; crypto availability/pemeliharaan/gangguan data/peristiwa relevan); sumber tak tersedia eksplisit dan fail-closed sesuai kontrak, tidak otomatis `LOCKOUT`. `CandidateLifecycle` tetap P1.2 dan terpisah dari tiga keputusan.
3. **Kontrak data universal (`ADR-026`):** instrumen kanonis dibedakan dari listing/kontrak venue; observasi dan semantik harga spesifik sumber; `null` dibedakan dari `not_applicable` beralasan; availability pasar/venue terpisah dari kualitas data; Market Profile per listing berversi dengan `valid_from`/`valid_to` dan waktu pencatatan; raw immutable, normalized/derived berelasi, koreksi record baru; keputusan historis point-in-time; capability/keterbatasan adapter eksplisit dan tidak semua jenis data wajib pada tiap adapter P0.
4. **Tiga gerbang kelulusan terpisah:**
   - **Technical PASS** — data, simulator, Evidence Ledger, dan perhitungan berjalan benar (termasuk *golden replay* untuk konsistensi implementasi, bukan bukti realisme pasar).
   - **Simulation Assumption Validity** — asumsi fill, latency, biaya, resolusi data, gap, rollover/swap, penghentian kuotasi (`stale_mark` sambil mempertahankan exposure), dan kebijakan deterministik konservatif TP/SL dinyatakan eksplisit, berversi, dan diuji sensitivitasnya.
   - **Statistical PASS** — bukti edge out-of-sample cukup kuat dan stabil setelah biaya pada metrik inti (net expectancy, CI, drawdown, OOS degradation, sample sufficiency, multiple-testing adjustment) dengan threshold terkunci pra-uji oleh pengguna.
5. **Kejujuran data & statistik:** data rekonstruksi historis tidak boleh diklaim sebagai data *point-in-time* (PIT) sesungguhnya; data *forward-recorded* wajib mempertahankan timestamp penerimaan (`received_at`) dan ketersediaan (`available_at`); capital allocation ≠ margin utilization ≠ maximum loss; confidence score mentah bukan probabilitas menang; hasil negatif yang jujur menghentikan promosi.

### 1.3 Pipeline inti dan pemisahan objek keputusan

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
  -> [Tahap eksekusi] Trade Proposal provider/akun
  -> [Tahap eksekusi] Execution Order -> rekonsiliasi/outcome feedback
```

Ini satu-satunya pipeline kanonis. Diagram data, lima lapis Research, dan diagram modul adalah rincian tahap pipeline yang sama. Worker/fondasi Manager P0 mengoordinasikan job; Manager lengkap adalah pendalaman P1. Worker tidak mengambil alih logika Research atau mengubah Event/Risk.

- **Research Engine** menghasilkan hipotesis dan `Research Signal` / `ABSTAIN` (independen dari akun, tanpa jalur order).
- **SAKSI** mengevaluasi setiap sinyal yang memenuhi syarat dan counterfactual terhadap rekaman harga sesudah sinyal dengan aturan deterministik konservatif tanpa entry nyata.
- **Evidence Ledger** menyimpan catatan append-only (snapshot bukti, keputusan, versi engine/simulator/biaya, hasil) agar setiap keputusan dan hasil dapat direkonstruksi independen.
- **`Research Signal`**, **`Trade Proposal`**, dan **`Execution Order`** selalu dipisahkan; riset tidak pernah langsung menjadi order.

## 2. Ringkasan Fase

Setiap phase memiliki dokumen eksekusi ringkas di [`milestones/`](milestones/):

| Phase | Objective | MVP Outcome | Dependencies | Status |
|---|---|---|---|---|
| [P0-A — Data Foundation](milestones/P0-A_DATA_FOUNDATION.md) | Membuktikan registry, identitas kanonis vs listing/venue, data nyata spesifik sumber, Market Profile berversi, availability vs kualitas data, raw/normalized/derived, PIT, dan capability adapter pada satu jalur operasional masing-masing forex, saham, dan crypto; memilih adapter mendalam berdasarkan kualitas data | Tiga jalur data nyata bukan fixture kosong, semantik harga/satuan eksplisit, kalender/availability dan biaya sesuai karakteristik pasar, timestamp PIT, gap eksplisit, provenance/koreksi berelasi, reproducibility | Tidak ada (gerbang pembuka) | **NOT STARTED — SAMPEL/PROBE LAMA SAJA** *(provider/adapter per pasar belum dibuktikan)* |
| [P0-B — Research Baseline](milestones/P0-B_RESEARCH_BASELINE.md) | Membuktikan tiga kelas menghasilkan Discovery beralasan, Research Report, dan evaluasi Event/Risk; adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis | Prioritas + non-prioritas, laporan bersumber/berbukti, verdict Event/Risk per karakteristik pasar, anti-lookahead, anti-mengejar harga | P0-A | **NOT STARTED** |
| [P0-C — SAKSI Simulator](milestones/P0-C_SAKSI_SIMULATOR.md) | Membuktikan jalur mendalam adapter utama di SAKSI dan menyelesaikan evidence operasional dua kelas lain tanpa kedalaman SAKSI setara | Snapshot, proposal, MFE/MAE, expectancy setelah biaya, Primary Signal Quality vs Portfolio-Constrained, evidence ledger; exit operasional terpisah | P0-A + P0-B | **NOT STARTED UNTUK FONDASI UNIVERSAL** |
| [P0-D — Statistical Evaluation](milestones/P0-D_STATISTICAL_EVALUATION.md) | Menguji bukti statistik jalur mendalam adapter utama tanpa data-snooping; dua kelas lain tidak wajib Statistical PASS P0 | Expectancy, CI, drawdown, OOS degradation, sample sufficiency, multiple testing, batas sampel/asumsi eksplisit | P0-C Technical PASS + Simulation Assumption Validity | **NOT STARTED** |
| [P1 — Expansion](milestones/P1_EXPANSION.md) | Memperdalam cakupan adapter dan operasional dalam gelombang terurut | Adapter forex/bursa saham global/crypto berdasarkan kesiapan, lifecycle, calibration/drift, otomasi Manager, dry-run safety | Gerbang P0 + keputusan prioritas ekspansi | **NOT STARTED** |
| [P2 — Execution](milestones/P2_EXECUTION.md) | Menambahkan kapabilitas Trade Proposal dan Execution Order secara bertahap dan terotorisasi | Broker/sekuritas adapter terisolasi & teruji kontrak, Trade Proposal per akun, Execution Order bertoken Risk, demo → canary → live hanya setelah promosi eksplisit | P1 PASS + master rules final + dry-run anti-bypass & otorisasi pengguna | **NOT STARTED** |

## 3. Dependensi dan Aturan Progresi

```text
P0-A (Data Foundation)
  └──> P0-B (Research Baseline)
         └──> P0-C (SAKSI Simulator: Technical PASS + Simulation Assumption Validity)
                └──> P0-D (Statistical Evaluation: Statistical PASS / INCONCLUSIVE / FAIL)
                       └──> P1 (Coverage/Operational Deepening: adapter universal, otomasi Manager, Calibration, Safety)
                              └──> P2 (Execution: Trade Proposal -> Demo -> Canary -> Live)
```

Aturan progresi yang mengikat:

1. **Tidak ada progresi administratif otomatis:** menyelesaikan dokumen atau kompilasi kode tidak membuka phase berikutnya. Setiap transisi wajib memenuhi **Entry Criteria**, **Exit Criteria**, dan **Evidence Required** pada dokumen milestone terkait.
2. **Urutan tiga kelulusan tidak dapat dibalik:** `Technical PASS` dan `Simulation Assumption Validity` wajib lulus pada P0-C sebelum hasil `Statistical PASS` pada P0-D bermakna.
3. **Hasil negatif adalah hasil sah:** jika P0-D menghasilkan `FAIL` atau `INCONCLUSIVE` (mis. edge tidak terbukti setelah biaya atau sampel belum cukup), promosi ke P1/P2 **berhenti**; tim mengevaluasi ulang hipotesis pada data yang bersih dari kebocoran, bukan menambah fitur eksekusi atau menggeser threshold secara post-hoc.
4. **Exit P0 bertingkat:** exit operasional tiga kelas dan exit mendalam/statistik adapter utama dinilai terpisah. Kegagalan satu jalur operasional menghalangi klaim fondasi universal; ketiadaan Statistical PASS pada dua kelas non-mendalam bukan kegagalan P0 dan bukan bukti edge.
5. **Keputusan terbuka tetap mengikat sebagai gerbang:** selama `OPEN DECISION` pada `PRD.md` Bab 14–15 atau `ARCHITECTURE.md` Bab 17 belum ditetapkan pengguna, phase yang bergantung padanya tidak boleh menutup gate secara sepihak.

---

### 3.1 NFR bertahap dan Master/Beginner

NFR Tier 1 `REQUIRED` berlaku sejak P0. Tier 2 `PHASE_GATED` wajib selesai sebelum fitur terkait diaktifkan, tetapi bukan blocker P0 sebelum fase itu. Tier 3 `SCALE_TRIGGERED` hanya ditetapkan setelah pemicu dan pengukuran aktual; target numerik tanpa dossier workload/dataset, lingkungan, versi, metode, hasil, target, dan keterbatasan hanya proposed. `VERIFIED` memerlukan evidence acceptance yang diperiksa (`ADR-027`).

Master/Beginner (`FR-BOT-21`) adalah mode penyajian/kontrol P1.4 di atas satu Research Engine/evidence yang sama, bukan engine kedua atau bypass Event/Risk. Batasnya ditetapkan sebelum desktop/permission, tetapi tidak menghalangi P0-A.

### 3.2 Traceability dan status

Matriks kanonis requirement P0 berada di `PRD.md` Bab 7.8. Setiap requirement P0 mempunyai tepat satu pemilik implementasi dan satu milestone utama; milestone lain hanya mencantumkannya sebagai dependensi. Daftar requirement pada milestone dipisah menjadi **Requirement utama** dan **Dependensi**. P1/P2 tidak mengklaim penyelesaian P0.

Status requirement (`Belum mulai`, `Sebagian`, `Terverifikasi`, `Terhalang`) terpisah dari status implementasi eksploratif, kelulusan milestone, dan gerbang P0. Vertical slice/sampel lama dapat membuat requirement universal berstatus `Sebagian`, tetapi bukan bukti milestone atau gerbang lulus. Milestone belum selesai sebelum evidence requirement utamanya tersedia dan diperiksa; jumlah requirement terverifikasi bukan kelulusan P0.

## 4. Posisi Proyek Saat Ini

Status aktual berbasis dokumen dan bukti yang tersedia pada **16 Desember 2026** (tanpa persentase progress karangan):

| Area / Gerbang | Status Aktual | Dasar Bukti Faktual |
|---|---|---|
| **P0-A — Data Foundation universal** | **NOT STARTED — SAMPEL/PROBE LAMA SAJA** | Probe/sampel lama tidak membuktikan provider/adapter pasar mana pun. Registry universal, kalender/availability, lisensi, kelengkapan, gap, timezone/DST, dan kualitas data/biaya per pasar tetap harus dibuktikan bertahap. |
| **P0-B — Discovery/Tim/Research Baseline** | **NOT STARTED** | Belum ada bukti Market Discovery beralasan, Manager/tim/layanan bersama, dan baseline hipotesis universal yang reproducible. Sampel lama bukan bukti fondasi universal. |
| **P0-C — SAKSI Simulator** | **NOT STARTED UNTUK FONDASI UNIVERSAL** | Kontrak SAKSI dan pemisahan Primary sudah ditetapkan; implementasi/run universal dan Technical PASS belum terbukti. |
| **P0-D — Statistical Evaluation** | **NOT STARTED** | Belum ada hasil SAKSI fondasi universal, trial registry lengkap, evaluasi discovery, dan angka ambang Statistical PASS masih OPEN DECISION. Hasil wajib per pasar/instrumen/sesi/regime/versi; korelasi lintas pasar bukan bukti independen penuh. |
| **P1 — Coverage/Operational Deepening** | **NOT STARTED** | Menunggu gerbang P0 dan prioritas kesiapan adapter; bukan batas cakupan pasar. |
| **P2 — Execution** | **NOT STARTED** | Deferred menunggu gerbang P0 dan P1. |
| **Implementation Readiness** | **SAMPEL/VERTICAL SLICE LAMA TERSEDIA; FONDASI UNIVERSAL BELUM TERBUKTI** | Kode/artefak lama dipertahankan sebagai contoh/fondasi. Itu bukan bukti semua pasar/provider terimplementasi, Technical PASS, Simulation Assumption Validity, Statistical PASS, edge, atau profit. |

## 5. Keputusan Terbuka dan Gerbang Bukti Eksternal

Konflik substantif dan keputusan terbuka berikut **tidak diselesaikan sepihak** dalam dokumen roadmap ini dan menjadi gerbang eksplisit sesuai hierarki source of truth (`PRD.md` Bab 14–15, `ARCHITECTURE.md` Bab 17, `design.md` Bab 11):

| Kategori | Item | Dampak Phase | Status |
|---|---|---|---|
| `EXTERNAL EVIDENCE REQUIRED` | Provider/adapter per pasar: validasi dataset/lisensi/kelengkapan/gap/timezone/DST/biaya; sampel/probe lama belum cukup untuk klaim pasar mana pun | P0-A | `OPEN DECISION` |
| `EXTERNAL EVIDENCE REQUIRED` | Kelayakan data/adapter tiap bursa saham termasuk BEI/TICMI sebagai salah satu contoh; bukan batas saham global | P1.1 | `EXTERNAL CONFIRMATION REQUIRED` |
| `OPEN DECISION` | Kebijakan dataset historis per pasar (rekonstruksi berlabel vs forward recorder append-only) dan batas keterbatasan provider | P0-A | `PROPOSED — PENDING REVIEW` |
| `EXTERNAL EVIDENCE REQUIRED` | Pemilihan/verifikasi kalender, berita, dan discovery per pasar/venue (`ADR-017`/`ADR-020`) | P0-A / P0-B | `OPEN DECISION` |
| `CONFIRMED DECISION` | Cakupan universal forex/saham global/crypto; tidak ada pair terkunci; Market Discovery + Manager/tim fondasi; prioritas bukan pengabaian; sampel lama bukan batas | P0-A / P0-B / P1.1 | `CONFIRMED` |
| `CONFIRMED DECISION` | P0 Tiered Evidence: jalur operasional nyata tiga kelas, satu adapter mendalam berdasarkan kualitas data, dua kelas lain tanpa kewajiban Statistical PASS/kedalaman SAKSI sama (`FR-EVIDENCE-01` s.d. `FR-EVIDENCE-04`, `ADR-022`) | P0-A s.d. P0-D | `CONFIRMED` |
| `CONFIRMED DECISION` | Kontrak data universal spesifik sumber, identitas berlapis, availability vs kualitas data, profil berversi, raw/normalized/derived, PIT, capability adapter (`ADR-026`) | P0-A s.d. P0-D | `CONFIRMED` |
| `OPEN DECISION` | Spesifikasi matematis hipotesis baseline dan rumus/alasan Market Discovery P0-B; prioritas adapter berdasarkan kesiapan data | P0-B / P1.1 | `OPEN DECISION` |
| `OPEN DECISION` | Model asumsi fill konservatif SAKSI pada resolusi OHLCV (`PRD Bab 7.3.1 poin 2`) & batas sensitivitasnya | P0-C | `OPEN DECISION` |
| `OPEN DECISION` | Angka final master rules (alokasi, risk per trade, soft/hard daily loss stop, RR) & ambang `Statistical PASS` / kontrak promosi (`PRD Bab 11.2–11.3`) | P0-B / P0-C / P0-D | `OPEN DECISION` |
| `CONFIRMED DECISION` | Urutan eksekusi arsitektur P0: headless Rust Core vertical slice di atas SQLite terlebih dahulu; Tauri 2 Desktop UI ditunda hingga core terbukti bekerja | P0-A / P0-C | `CONFIRMED` |
| `OPEN DECISION` | Topologi pengiriman UI Desktop (`Tauri 2`) vs Mobile Responsive (`design.md` Bab 8) serta pilihan framework frontend (`ADR-012`) | P1 / UI | `OPEN DECISION` |
| `OPEN DECISION` | Kebijakan penjadwalan/sumber daya Manager dalam pagar Event/Risk | P1 | `OPEN DECISION` |
| `CONFIRMED DECISION` | Satu pipeline kanonis, status ADR kanonis, NFR bertahap, dan batas Master/Beginner di atas satu Research Engine/evidence (`ADR-027`) | P0-A s.d. P2 sesuai gerbang | `CONFIRMED` |
