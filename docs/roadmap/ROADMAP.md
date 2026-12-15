# AIGES — Master Roadmap

**Status:** `PROPOSED — PENDING REVIEW`  
**Tanggal:** 15 Desember 2026  
**Source of truth produk:** [`PRD.md`](../PRD.md) v0.5  
**Source of truth teknis:** [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.4  
**Aturan kerja:** [`RULES.md`](../RULES.md)

> Dokumen ini menjabarkan urutan pengerjaan, dependensi, gerbang bukti, dan posisi aktual AIGES berdasarkan `PRD.md` dan `ARCHITECTURE.md`. Roadmap ini **tidak** menciptakan keputusan produk/arsitektur baru, **tidak** menggantikan source of truth, dan **bukan** otorisasi implementasi kode.

---

## A. Product Direction

### Tujuan Akhir
AIGES adalah **personal multi-asset market research workspace** bagi satu operator personal untuk membangun, menguji, dan mengukur keputusan trading berbasis bukti sebelum modal nyata dipertimbangkan. Fokus pembuktian awal adalah **saham IDX (P0)** dengan **IHSG** sebagai market context, diikuti ekspansi **Forex (P1)**, sementara **Crypto di luar scope saat ini** dan eksekusi broker berada di **P2**.

### Prinsip Pengembangan & Integritas Bukti
1. **Research-first, risk-first, evidence-driven:** peluang lahir dari hipotesis tertulis, Risk Guard + Event Gate memegang veto di bawah master rules, dan kualitas dinilai dari bukti setelah biaya.
2. **ABSTAIN adalah hasil valid:** `ABSTAIN_WITH_CANDIDATE` (ada kandidat, ditolak gate/lockout) dan `ABSTAIN_NO_SETUP` (tidak ada setup; field kandidat `null`/`not_applicable`) dibedakan tegas.
3. **Tiga gerbang kelulusan terpisah:**
   - **Technical PASS** — data, simulator, Evidence Ledger, dan perhitungan berjalan benar (termasuk *golden replay* untuk konsistensi implementasi, bukan bukti realisme pasar).
   - **Simulation Assumption Validity** — asumsi fill, latency, biaya, resolusi data, gap, suspensi, corporate action, dan ambiguitas dinyatakan eksplisit, konservatif, berversi, dan diuji sensitivitasnya.
   - **Statistical PASS** — bukti edge out-of-sample cukup kuat dan stabil setelah biaya dengan perlindungan multiple testing dan penguncian pra-uji.
4. **Kejujuran data & statistik:** data rekonstruksi historis tidak boleh diklaim sebagai data *point-in-time* (PIT) sesungguhnya; data *forward-recorded* wajib mempertahankan timestamp penerimaan (`received_at`) dan ketersediaan (`available_at`); confidence score mentah bukan probabilitas menang; hasil negatif yang jujur menghentikan promosi, bukan memicu penambahan fitur.

### Core Pipeline & Pemisahan Objek Keputusan

```text
Market Data
  -> Historical Market Repository / Price Recorder
  -> Research Engine (Regime -> Structure -> Technical & Momentum -> Context & Event -> Setup & Decision)
  -> Research Signal / ABSTAIN
  -> Risk Guard / Event Gate
  -> SAKSI Shadow Evaluation
  -> Evidence Ledger / Statistical Evaluation
  -> [Deferred P2] Trade Proposal (per provider/akun)
  -> [Deferred P2] Execution Order -> Outcome Feedback
```

- **Research Engine** menghasilkan hipotesis dan `Research Signal` / `ABSTAIN` (independen dari akun, tanpa jalur order).
- **SAKSI** mengevaluasi setiap sinyal yang memenuhi syarat dan counterfactual terhadap rekaman harga sesudah sinyal dengan aturan deterministik konservatif tanpa entry nyata.
- **Evidence Ledger** menyimpan catatan append-only (snapshot bukti, keputusan, versi engine/simulator/biaya, hasil) agar setiap keputusan dan hasil dapat direkonstruksi independen.
- **`Research Signal`**, **`Trade Proposal`**, dan **`Execution Order`** selalu dipisahkan; riset tidak pernah langsung menjadi order.

---

## B. Phase Overview

Setiap phase memiliki dokumen eksekusi ringkas di [`milestones/`](milestones/):

| Phase | Objective | MVP Outcome | Dependencies | Status |
|---|---|---|---|---|
| [P0-A — Data Foundation](milestones/P0-A_DATA_FOUNDATION.md) | Membuktikan ketersediaan, legalitas, dan integritas data pasar IDX untuk eksperimen awal | Satu jalur sumber data IDX legal/terakses, Data Contract minimum, validasi fail-closed, dan uji 5 kelompok kasus (Active, IPO, Delisted, Suspended, Corporate Action) | Tidak ada (gerbang pembuka) | **IN PROGRESS** *(BELUM PASS — `PENDING SAMPLE INSPECTION`)* |
| [P0-B — Research Baseline](milestones/P0-B_RESEARCH_BASELINE.md) | Membuktikan Research Engine dapat menghasilkan hipotesis & sinyal IDX yang konsisten dan dapat diuji | 1–2 baseline pattern terspesifikasi tertulis, konteks pasar minimum (termasuk IHSG), Risk/Event gate P0, penanganan `ABSTAIN` 2 jenis, output riset reproducible | P0-A PASS + keputusan universe & spesifikasi baseline pattern | **BLOCKED** *(menunggu P0-A & spesifikasi baseline)* |
| [P0-C — SAKSI Simulator](milestones/P0-C_SAKSI_SIMULATOR.md) | Membuktikan Research Signal dapat dievaluasi secara simulasi deterministik, konservatif, dan transparan | Simulator limit-order P0, position/portfolio accounting minimum, model biaya/slippage berversi, penanganan konservatif OHLCV ambigu, golden replay & simulation manifest | P0-A PASS + P0-B PASS + keputusan model asumsi fill & biaya | **NOT STARTED** |
| [P0-D — Statistical Evaluation](milestones/P0-D_STATISTICAL_EVALUATION.md) | Menguji apakah baseline memiliki bukti statistik yang cukup kuat dan stabil setelah biaya | Split IS/OOS & walk-forward terkunci pra-uji, trial registry, baseline comparison, bias controls, laporan evaluasi statistik reproducible | P0-C Technical PASS + Simulation Assumption Validity + penguncian threshold P0-D | **NOT STARTED** |
| [P1 — Expansion](milestones/P1_EXPANSION.md) | Memperluas kapabilitas pasca-bukti P0 (Forex, Bot Manager, Calibration Lab, kontrol eksekusi non-live) | Model pasar & evaluasi SAKSI Forex terpisah, Kalender global, hipotesis sentimen teruji SAKSI, Bot Manager & kontrol risk operasional (token, kill switch, dry-run anti-bypass) | P0-D Statistical PASS + kontrak promosi & keputusan ekspansi | **NOT STARTED** |
| [P2 — Execution](milestones/P2_EXECUTION.md) | Menambahkan kapabilitas Trade Proposal dan Execution Order secara bertahap dan terotorisasi | Broker/sekuritas adapter terisolasi & teruji kontrak, Trade Proposal per akun, Execution Order bertoken Risk, demo → canary → live hanya setelah promosi eksplisit | P1 PASS + master rules final + dry-run anti-bypass & otorisasi pengguna | **NOT STARTED** |

---

## C. Dependency and Progression

```text
P0-A (Data Foundation)
  └──> P0-B (Research Baseline)
         └──> P0-C (SAKSI Simulator: Technical PASS + Simulation Assumption Validity)
                └──> P0-D (Statistical Evaluation: Statistical PASS / INCONCLUSIVE / FAIL)
                       └──> P1 (Expansion: Forex, Bot Manager, Calibration Lab, Operational Risk Controls)
                              └──> P2 (Execution: Trade Proposal -> Demo -> Canary -> Live)
```

Aturan progresi yang mengikat:

1. **Tidak ada progresi administratif otomatis:** menyelesaikan dokumen atau kompilasi kode tidak membuka phase berikutnya. Setiap transisi wajib memenuhi **Entry Criteria**, **Exit Criteria**, dan **Evidence Required** pada dokumen milestone terkait.
2. **Urutan tiga kelulusan tidak dapat dibalik:** `Technical PASS` dan `Simulation Assumption Validity` wajib lulus pada P0-C sebelum hasil `Statistical PASS` pada P0-D bermakna.
3. **Hasil negatif adalah hasil sah:** jika P0-D menghasilkan `FAIL` atau `INCONCLUSIVE` (mis. edge tidak terbukti setelah biaya atau sampel belum cukup), promosi ke P1/P2 **berhenti**; tim mengevaluasi ulang hipotesis pada data yang bersih dari kebocoran, bukan menambah fitur eksekusi atau menggeser threshold secara post-hoc.
4. **Keputusan terbuka tetap mengikat sebagai gerbang:** selama `OPEN DECISION` pada `PRD.md` Bab 14–15 atau `ARCHITECTURE.md` Bab 17 belum ditetapkan pengguna, phase yang bergantung padanya tidak boleh menutup gate secara sepihak.

---

## D. Current Project Position

Status aktual berbasis pemeriksaan langsung repository pada **15 Desember 2026** (tanpa persentase progress karangan):

| Area / Gerbang | Status Aktual | Dasar Bukti Faktual |
|---|---|---|
| **P0-A — Data Foundation** | **IN PROGRESS** *(BELUM PASS)* | Inventarisasi 5 kandidat sumber data IDX selesai ([`P0-A-DATA-SOURCE-INVENTORY.md`](../research/P0-A-DATA-SOURCE-INVENTORY.md)) dan uji sampel publik tercatat ([`P0-A-SAMPLE-TEST-RESULTS.md`](../research/P0-A-SAMPLE-TEST-RESULTS.md)). Namun belum ada sumber data IDX berlisensi yang dipilih, pemeriksaan sampel ZIP resmi BEI berada pada status **`PENDING SAMPLE INSPECTION`** (pekerjaan evaluasi terpisah), dan belum ada Data Contract minimum maupun kode ingestion/recorder. |
| **P0-B — Research Baseline** | **BLOCKED** | Belum ada data tervalidasi P0-A, belum ada spesifikasi tertulis 1–2 baseline pattern (`FR-RESEARCH-05`), belum ada keputusan universe IDX awal, dan belum ada bukti baseline empiris. |
| **P0-C — SAKSI Simulator** | **BLOCKED / NOT STARTED** | Belum ada kode simulator, Evidence Ledger, maupun pembuktian *Simulation Assumption Validity*; model asumsi fill konservatif pada resolusi OHLCV masih `OPEN DECISION`. |
| **P0-D — Statistical Evaluation** | **NOT STARTED** | Belum ada hasil simulasi P0-C, belum ada trial registry, dan seluruh angka ambang `Statistical PASS` pada `PRD.md` Bab 11.2 & 11.3 masih berstatus `OPEN DECISION` (`[menunggu keputusan]`). |
| **P1 — Expansion** | **NOT STARTED** | Deferred menunggu gerbang P0. |
| **P2 — Execution** | **NOT STARTED** | Deferred menunggu gerbang P0 dan P1. |
| **Implementation Readiness (Aplikasi Inti)** | **FAIL** *(belum siap coding aplikasi)* | Repository saat ini hanya berisi dokumentasi (seluruhnya `PENDING REVIEW`) dan 4 skrip probe Python P0-A (`research/p0-a/`). Belum ada kode Rust/UI, skema SQLite, Data Contract, maupun test suite aplikasi. |

---

## E. Open Decisions & External Evidence Gates

Konflik substantif dan keputusan terbuka berikut **tidak diselesaikan sepihak** dalam dokumen roadmap ini dan menjadi gerbang eksplisit sesuai hierarki source of truth (`PRD.md` Bab 14–15, `ARCHITECTURE.md` Bab 17, `design.md` Bab 11):

| Kategori | Item | Dampak Phase | Status |
|---|---|---|---|
| `EXTERNAL EVIDENCE REQUIRED` | Pemeriksaan sampel ZIP resmi BEI + jawaban tertulis BEI/TICMI (akses individu, biaya, skema, backfill, PIT, survivorship) | P0-A | `PENDING SAMPLE INSPECTION` |
| `EXTERNAL EVIDENCE REQUIRED` | Pemilihan dan verifikasi sumber Kalender Ekonomi IDX, Berita Metadata, dan Top Mover (`ADR-017`) | P0-A / P0-B | `OPEN DECISION` |
| `OPEN DECISION` | Status Berita Metadata (`FR-DATA-09`, Bab 11.1 #8) sebagai blocker wajib Technical PASS P0 vs opsional/P1 | P0-A / P0-C | `OPEN DECISION` |
| `OPEN DECISION` | Universe IDX awal & 1–2 spesifikasi matematis pattern baseline P0-B (`FR-RESEARCH-05`) | P0-A / P0-B | `OPEN DECISION` |
| `OPEN DECISION` | Model asumsi fill konservatif SAKSI pada resolusi OHLCV (`PRD Bab 7.3.1 poin 2`) & batas sensitivitasnya | P0-C | `OPEN DECISION` |
| `OPEN DECISION` | Angka final master rules (alokasi, risk per trade, soft/hard daily loss stop, RR) & ambang `Statistical PASS` / kontrak promosi (`PRD Bab 11.2–11.3`) | P0-B / P0-C / P0-D | `OPEN DECISION` |
| `OPEN DECISION` | Urutan eksekusi arsitektur P0: headless CLI/recorder di atas SQLite dulu vs langsung Tauri 2 + Worker IPC (`ADR-002`/`ADR-004` vs PRD Defer Gerbang A) | P0-A / P0-C | `OPEN DECISION` |
| `OPEN DECISION` | Topologi pengiriman UI Desktop (`Tauri 2`) vs Mobile Responsive (`design.md` Bab 8) serta pilihan framework frontend (`ADR-012`) | P1 / UI | `OPEN DECISION` |
| `OPEN DECISION` | Ruang koordinasi Bot Leader terhadap Risk Guard (dengan pagar `RULES.md` Bab 5: bot tidak boleh melonggarkan master rules) & pemetaan lifecycle `QUALIFIED`/`CANCELLED` | P1 | `OPEN DECISION` |
