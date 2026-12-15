# AIGES — Master Roadmap

**Status:** `BASELINE v1.0 — EXECUTION ROADMAP (P0-A CORE IMPLEMENTATION AUTHORIZED)`  
**Tanggal:** 15 Desember 2026  
**Source of truth produk:** [`PRD.md`](../PRD.md) v0.5 *(Baseline)*  
**Source of truth teknis:** [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.4 *(Baseline)*  
**Aturan kerja:** [`RULES.md`](../RULES.md)

> Dokumen ini mengikat urutan pengerjaan, dependensi, gerbang bukti, dan posisi aktual AIGES berdasarkan `PRD.md` v0.5 dan `ARCHITECTURE.md` v0.4. Strategi eksekusi yang ditetapkan pengguna: **Documentation Baseline → Headless Rust Core Vertical Slice (P0-A) → Research Baseline (P0-B) → SAKSI (P0-C/P0-D) → Tauri Desktop Shell** (pertanyaan tertulis BEI/TICMI berjalan paralel). Pengesahan baseline **tidak** mengubah status P0-A menjadi `PASS`.

---

## A. Product Direction

### Tujuan Akhir
AIGES adalah **personal multi-asset market research workspace** bagi satu operator personal untuk membangun, menguji, dan mengukur keputusan trading berbasis bukti sebelum modal nyata dipertimbangkan. Fokus pembuktian awal adalah **saham IDX (P0)** dengan **IHSG** sebagai market context, diikuti ekspansi **Forex (P1)**, sementara **Crypto di luar scope saat ini** dan eksekusi broker berada di **P2**.

### Prinsip Pengembangan & Integritas Bukti
1. **Research-first, risk-first, evidence-driven:** peluang lahir dari hipotesis tertulis, Risk Guard + Event Gate memegang veto di bawah master rules, dan kualitas dinilai dari bukti setelah biaya.
2. **Pemisahan keputusan Research / Risk / Event:** Research Engine (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`), Risk Guard dua tingkat (`ALLOW`, `REDUCE`, `REJECT`, `HALT`), dan Event Gate (`CLEAR`, `WARNING`, `LOCKOUT`) masing-masing menghasilkan objek keputusan sendiri agar kandidat yang ditolak tetap utuh untuk evaluasi counterfactual SAKSI.
3. **Market Profile bersama & berversi:** spesifikasi instrumen (tick, lot, sesi, likuiditas, volatilitas, spread, batas gerak, aksi korporasi) bersifat *effective-dated* dan dipakai bersama oleh Research, Risk Guard, SAKSI, dan portfolio accounting.
4. **Tiga gerbang kelulusan terpisah:**
   - **Technical PASS** — data, simulator, Evidence Ledger, dan perhitungan berjalan benar (termasuk *golden replay* untuk konsistensi implementasi, bukan bukti realisme pasar).
   - **Simulation Assumption Validity** — asumsi fill, latency, biaya, resolusi data, gap, suspensi (`stale_mark` sambil mempertahankan exposure), corporate action, dan kebijakan deterministik konservatif TP/SL dinyatakan eksplisit, berversi, dan diuji sensitivitasnya.
   - **Statistical PASS** — bukti edge out-of-sample cukup kuat dan stabil setelah biaya pada metrik inti (net expectancy, CI, drawdown, OOS degradation, sample sufficiency, multiple-testing adjustment) dengan threshold terkunci pra-uji oleh pengguna.
5. **Kejujuran data & statistik:** data rekonstruksi historis tidak boleh diklaim sebagai data *point-in-time* (PIT) sesungguhnya; data *forward-recorded* wajib mempertahankan timestamp penerimaan (`received_at`) dan ketersediaan (`available_at`); capital allocation ≠ margin utilization ≠ maximum loss; confidence score mentah bukan probabilitas menang; hasil negatif yang jujur menghentikan promosi.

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
| [P0-A — Data Foundation](milestones/P0-A_DATA_FOUNDATION.md) | Membuktikan ketersediaan, legalitas, dan integritas data pasar IDX untuk eksperimen awal | Vertical slice Rust core (BEI parser, normalizer, validator fail-closed, pemisahan Ticker/ISIN, SQLite storage, provenance, reproducibility) + satu jalur sumber data legal & uji 5 kelompok kasus | Tidak ada (gerbang pembuka) | **SAMPLE INSPECTION COMPLETE — P0-A OPEN** *(CORE IMPLEMENTATION IN PROGRESS — BELUM PASS)* |
| [P0-B — Research Baseline](milestones/P0-B_RESEARCH_BASELINE.md) | Membuktikan Research Engine + Risk Screening + Event Gate IDX menghasilkan keputusan terpisah yang reproducible | Shared versioned `MarketProfile`, 1–2 baseline pattern matematis (entry mode, net TP, expiry/invalidation, bukti pro/kontra), keputusan terpisah Research/Risk/Event, Risk Tier-1 screening | P0-A vertical slice / data tervalidasi (jalur eksploratif berlabel jelas) + spesifikasi baseline | **IN PROGRESS** *(VERTICAL SLICE #2 — EKSPLORATIF DI ATAS DATA SAMPEL BEI)* |
| [P0-C — SAKSI Simulator](milestones/P0-C_SAKSI_SIMULATOR.md) | Membuktikan kandidat & counterfactual dapat dievaluasi secara simulasi deterministik, konservatif, dan transparan | **Pre-Signal + Post-Signal Observation** (jujur atas data pra-sinyal), simulator limit-order P0, Portfolio Risk Tier-2 minimum, kohor terpisah (Primary vs Risk-Rejected vs Event-Lockout vs Unfilled), kebijakan konservatif TP/SL, suspensi `stale_mark` + exposure tetap, Evidence Ledger & golden replay | P0-A + P0-B + keputusan model asumsi fill & biaya | **IN PROGRESS** *(VERTICAL SLICE #3 — EKSPLORATIF DI ATAS DATA SAMPEL BEI)* |
| [P0-D — Statistical Evaluation](milestones/P0-D_STATISTICAL_EVALUATION.md) | Menguji bukti statistik pada 6 metrik inti (net expectancy, CI, drawdown, OOS degradation, sample sufficiency, multiple testing); atribusi 6 dimensi sebagai diagnostik tambahan | Split IS/OOS & walk-forward terkunci pra-uji, trial registry, baseline comparison, laporan evaluasi statistik reproducible | P0-C Technical PASS + Simulation Assumption Validity + penguncian threshold P0-D oleh pengguna | **NOT STARTED** |
| [P1 — Expansion](milestones/P1_EXPANSION.md) | Memperluas kapabilitas pasca-bukti P0 dalam **5 gelombang internal terurut (`P1.1`–`P1.5`)** | `P1.1` Forex Model/Adapter → `P1.2` Research Expansion & Lifecycle → `P1.3` Calibration/Strategy/Drift → `P1.4` Bot Manager → `P1.5` Dry-Run Safety & Anti-Bypass | P0-D Statistical PASS + kontrak promosi & keputusan ekspansi | **NOT STARTED** |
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
| **P0-A — Data Foundation** | **SAMPLE INSPECTION COMPLETE — P0-A OPEN** *(CORE IMPLEMENTATION IN PROGRESS — BELUM PASS)* | 8 file sampel live BEI selesai diperiksa ([`P0-A-SAMPLE-TEST-RESULTS.md`](../research/P0-A-SAMPLE-TEST-RESULTS.md)) dan implementasi vertical slice Rust core headless dimulai. Namun **P0-A belum PASS**: kedalaman backfill, retensi delisted historis, dan lisensi individu masih `EXTERNAL CONFIRMATION REQUIRED` (pertanyaan BEI/TICMI berjalan paralel), dan bukti eksekusi core masih dalam pembangunan. |
| **P0-B — Research Baseline** | **IN PROGRESS** *(VERTICAL SLICE #2 — EKSPLORATIF)* | Membangun shared versioned `MarketProfile`, `crates/research` (5 lapisan + 1 pattern baseline matematis), dan `crates/risk-event` (Risk Screening Tier-1 + Event Gate IDX) dengan pemisahan keputusan `ResearchDecision`/`RiskDecision`/`EventDecision`. Eksekusi awal di atas sampel BEI bersifat **eksploratif teknis**, bukan `Statistical PASS`. |
| **P0-C — SAKSI Simulator** | **IN PROGRESS** *(VERTICAL SLICE #3 — EKSPLORATIF)* | Membangun `crates/saksi-stats` (Pre/Post-Signal Observation, shadow limit simulator, Portfolio Risk Tier-2, pemisahan kohor Primary vs Risk-Rejected vs Event-Lockout vs Unfilled, `stale_mark` suspensi, append-only Evidence Ledger, dan golden replay) di atas data SQLite BEI. Hasil di sampel 26 hari adalah **bukti teknis eksploratif**, bukan `Statistical PASS`. |
| **P0-D — Statistical Evaluation** | **NOT STARTED** | Belum ada hasil simulasi P0-C, belum ada trial registry, dan seluruh angka ambang `Statistical PASS` pada `PRD.md` Bab 11.2 & 11.3 masih `OPEN DECISION` (`[menunggu keputusan]` — dilarang dikarang agent). |
| **P1 — Expansion** | **NOT STARTED** | Deferred menunggu gerbang P0; dipecah menjadi 5 gelombang internal (`P1.1`–`P1.5`). |
| **P2 — Execution** | **NOT STARTED** | Deferred menunggu gerbang P0 dan P1. |
| **Implementation Readiness (Rust Core Headless)** | **IN PROGRESS (VERTICAL SLICE #1 VERIFIED)** | Workspace Rust aktif (`Cargo.toml`, `crates/domain`, `crates/data`, `crates/storage`, `apps/worker`), skema SQLite terverifikasi, `9/9` test lulus termasuk ingest 8 sampel live BEI & reproducibility byte-level. Aplikasi penuh, Data Recorder daemon, SAKSI, dan Tauri UI belum selesai. |

---

## E. Open Decisions & External Evidence Gates

Konflik substantif dan keputusan terbuka berikut **tidak diselesaikan sepihak** dalam dokumen roadmap ini dan menjadi gerbang eksplisit sesuai hierarki source of truth (`PRD.md` Bab 14–15, `ARCHITECTURE.md` Bab 17, `design.md` Bab 11):

| Kategori | Item | Dampak Phase | Status |
|---|---|---|---|
| `EXTERNAL EVIDENCE REQUIRED` | Jawaban tertulis BEI/TICMI atas lisensi individu, kedalaman backfill, retensi delisted, pemetaan ISIN/suspensi lintas hari, dan biaya (sampel 8 file live BEI sudah selesai diperiksa) | P0-A | `EXTERNAL CONFIRMATION REQUIRED` |
| `OPEN DECISION` | Persetujuan kebijakan data dua-jalur P0-A (*Historical Research Dataset* berlabel reconstructed vs *Forward Data Recorder* append-only) | P0-A | `PROPOSED — PENDING REVIEW` |
| `EXTERNAL EVIDENCE REQUIRED` | Pemilihan dan verifikasi sumber Kalender Ekonomi IDX, Berita Metadata, dan Top Mover (`ADR-017`) | P0-A / P0-B | `OPEN DECISION` |
| `CONFIRMED DECISION` | De-risk konteks P0-A: IHSG, Top Mover turunan, dan Kalender Perdagangan IDX aktif di P0; Kalender Ekonomi Makro `deferred` sampai provider tersedia; Berita Metadata `opsional P0` (bukan input sinyal/blocker) | P0-A / P0-B | `CONFIRMED` |
| `OPEN DECISION` | Universe IDX awal & 1–2 spesifikasi matematis pattern baseline P0-B (`FR-RESEARCH-05`) | P0-A / P0-B | `OPEN DECISION` |
| `OPEN DECISION` | Model asumsi fill konservatif SAKSI pada resolusi OHLCV (`PRD Bab 7.3.1 poin 2`) & batas sensitivitasnya | P0-C | `OPEN DECISION` |
| `OPEN DECISION` | Angka final master rules (alokasi, risk per trade, soft/hard daily loss stop, RR) & ambang `Statistical PASS` / kontrak promosi (`PRD Bab 11.2–11.3`) | P0-B / P0-C / P0-D | `OPEN DECISION` |
| `CONFIRMED DECISION` | Urutan eksekusi arsitektur P0: headless Rust Core vertical slice di atas SQLite terlebih dahulu; Tauri 2 Desktop UI ditunda hingga core terbukti bekerja | P0-A / P0-C | `CONFIRMED` |
| `OPEN DECISION` | Topologi pengiriman UI Desktop (`Tauri 2`) vs Mobile Responsive (`design.md` Bab 8) serta pilihan framework frontend (`ADR-012`) | P1 / UI | `OPEN DECISION` |
| `OPEN DECISION` | Ruang koordinasi Bot Leader terhadap Risk Guard (dengan pagar `RULES.md` Bab 5: bot tidak boleh melonggarkan master rules) & pemetaan lifecycle `QUALIFIED`/`CANCELLED` | P1 | `OPEN DECISION` |
