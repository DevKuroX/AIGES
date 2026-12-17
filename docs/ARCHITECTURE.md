# AIGES — System Architecture

**Document:** `ARCHITECTURE.md`
**Status:** **SOURCE OF TRUTH — BASELINE LOKAL BELUM TER-COMMIT v0.11 (P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE; OPEN DECISIONS PRESERVED)**
**Version:** 0.11
**Date:** 16 December 2026 (initial consolidation 15 December 2026)

> Dokumen ini adalah satu-satunya architecture document AIGES yang berlaku di working tree lokal dan merupakan kenaikan versi dari ARCHITECTURE v0.10 atas keputusan owner 16 Desember 2026. Pasangan produknya adalah `PRD.md` v0.12 dan roadmap `ROADMAP.md` v1.7, juga baseline lokal belum ter-commit; ketiganya belum menjadi baseline repository sampai owner mengizinkan commit/push. **Keputusan owner yang mengikat:** AIGES adalah arsitektur analisis universal untuk forex, saham global tanpa batasan negara/bursa (IDX hanya salah satu bursa), dan crypto; tidak ada pair/instrumen yang dikunci. Market Discovery dan Bot Engine Manager/tim pasar adalah fondasi; prioritas pekerjaan bukan pengabaian. Dokumen lama adalah riwayat/superseded. Baseline lokal ini bukan klaim semua pasar/provider sudah terimplementasi atau gerbang PASS; bukti P0 mengikuti Tiered Evidence (`FR-EVIDENCE-01` s.d. `FR-EVIDENCE-04`, `ADR-022`). Kenaikan versi dokumentasi ini bukan izin commit/push.

## Source Inventory dan label keputusan

| Sumber | Versi/tanggal | Status | Peran |
|---|---|---|---|
| Dokumen konsep AIGES | Dibagikan 15 Desember 2026 | Rancangan konseptual | Visi, pipeline, komponen, dan kapabilitas jangka panjang |
| PRD AIGES | v0.4, 14 Desember 2026 | Requirement dan fase P0/P1/P2 | Kontrak produk yang harus didukung arsitektur |
| architecture.md | v0.3 revised draft, 14 Desember 2026 | Proposed Architecture | Batas komponen, process boundary, stack preferensi, dan fase |

Arsip sumber berada di `archive/2026-12-15-pre-consolidation/`. Hash SHA-256 sumber: konsep `c3a43191fb1f108876e7ff0c424e72e46225edcac3831e1738747fa944e184fe`; PRD v0.4 `866fcfbd3ba68ed336f62a87edb62b6f1808d4e3cd16e31d22e159d530b79639`; architecture v0.3 `20be00da64af113ce62d440202c0f9dc5acb916a460e7ad8d36888231c9cd218`.

Catatan perubahan v0.10 → v0.11 (16 Desember 2026, keputusan owner Kelompok 2): satu pipeline kanonis, status ADR kanonis, NFR bertahap, dan batas Master/Beginner ditetapkan melalui ADR-027 tanpa memperluas P0. Riwayat — catatan perubahan v0.9 → v0.10 (16 Desember 2026, keputusan owner): kontrak data universal ditetapkan melalui ADR-026 dan dirinci pada Bab 5–6; identitas kanonis vs listing/venue, observasi/semantik harga spesifik sumber, availability vs kualitas data, Market Profile berversi, raw/normalized/derived, koreksi berelasi, PIT, dan capability adapter eksplisit. Riwayat — catatan perubahan v0.8 → v0.9 (16 Desember 2026, keputusan owner Kelompok 2): model kanonis tiga keputusan, Event Gate universal per profil pasar/venue, dan `CandidateLifecycle` P1.2 ditetapkan melalui ADR-025; istilah lama hanya pemetaan historis/konsep. Riwayat — catatan perubahan v0.7 → v0.8 (16 Desember 2026, keputusan owner Kelompok 1): kepemilikan enam crate/worker/desktop, batas Manager P0, kontrak job/report, dan semantik timestamp/point-in-time ditetapkan melalui ADR-023 dan ADR-024; diagram worker lama yang hanya menyebut Data Recorder digantikan. Riwayat — catatan perubahan v0.6 → v0.7 (16 Desember 2026, keputusan owner): kontrak teknis P0 ditetapkan sebagai **Tiered Evidence**—jalur operasional nyata forex, saham, dan crypto melalui kontrak inti bersama dan profil/adapter khusus kelas pasar; satu adapter berdasarkan kualitas data menjadi jalur mendalam sampai SAKSI/statistik; dua kelas lain tidak wajib Statistical PASS/kedalaman SAKSI sama. Lihat Bab 5 dan ADR-022.

Riwayat yang digantikan — catatan perubahan v0.5 → v0.6 (16 Desember 2026, keputusan owner): registry dan Market Discovery universal, tim forex/saham/crypto, petugas spesialis, layanan bersama, dan ketersediaan pasar menjadi fondasi arsitektur. Penguncian universe empat instrumen, crypto di luar scope, saham hanya IDX/lokal, Top Mover hanya ekspansi P1, dan Bot Manager hanya P1 digantikan. Empat instrumen lama hanya sampel validasi; IDX hanya contoh adapter bursa. Prioritas implementasi berdasarkan kesiapan data/adapter, bukan batas cakupan.

Riwayat yang digantikan — catatan perubahan v0.4 → v0.5 (16 Desember 2026): P0 menjadi bukti global H4/H1 long/short dengan bid/ask historis yang dapat diaudit, timestamp UTC, sesi Asia/London/New York dan rollover, biaya spread/komisi asumsi provider/slippage/swap, Event Gate global relevan per instrumen, serta pemisahan SAKSI Primary Signal Quality vs Primary Portfolio-Constrained. IDX menjadi adapter/ekspansi P1; parser, vertical slice, dan pekerjaan SAKSI IDX yang sudah ada tidak dibuang dan status historis P0-A IDX lama tetap belum PASS serta tidak lagi blocker. ADR-010, ADR-014, dan ADR-016 digantikan penugasan fasenya oleh ADR-018; ADR-019 mencatat pemisahan dua kohor Primary.

Label yang dipakai: **Confirmed Decision**, **Proposed Design**, **Deferred Capability**, **Open Decision**, dan **Implementation Constraint**. Arsitektur konseptual keseluruhan dibedakan dari implementasi per fase; komponen jangka panjang tidak otomatis masuk P0.

---

## 1. Architectural Vision

AIGES is a modular, multi-asset market research platform built around an independent Rust core and a cross-platform desktop application using Tauri 2. AIGES is the project name; no expanded form of the name has been established.

Its primary responsibility is to collect, validate, record, analyze, simulate, and evaluate market information and research signals.

AIGES is not initially designed as an automated trading terminal. Its first objective is to establish reliable market data, reproducible research, and statistically defensible evidence.

### Core principles

1. Research logic must not depend on the desktop UI.
2. Market data must be traceable to its original source.
3. Historical and recorded data must be reproducible.
4. Research signals must be evaluated through SAKSI.
5. Risk and event controls must be independent of strategy logic.
6. Background recording must survive UI closure.
7. Asset classes and providers must be extensible without rewriting the core.
8. Broker execution must remain optional and isolated.
9. Every important module must have explicit interfaces and ownership.
10. No statistical edge may be assumed from technical success.
11. News/sentiment must prove added value before signal use; Market Discovery/Top Mover creates research priority only, never an entry trigger or price-chasing rule.
12. Product scope is universal across forex, global equities without country/exchange limits, and crypto; implementation priority is not scope exclusion.
13. Instrument selection, opportunity selection, and transaction decision are separate contracts and must not collapse into one score.

---

## 2. High-Level Architecture

AIGES uses a **Modular Core + Independent Worker Process** architecture.

```text
                       AIGES DESKTOP
                         Tauri 2
                            |
                     Frontend Interface
                            |
                     Tauri Application
                            |
                    Local IPC / Commands
                            |
              +-------------+-------------+
              |                           |
         AIGES Core                  AIGES Worker (P0)
       Rust Core Library          Manager foundation + jobs
              |                           |
    +---------+----------+       Scheduling/execution
    |         |          |       Recording/research jobs
  Market   Research     Risk     Heartbeat/evidence refs
  Data     Engine       Guard
    |         |          |
    +---------+----------+
              |
        Event Gate
              |
            SAKSI
              |
       Evidence & Evaluation
              |
        Statistical Evaluation
```

The diagram represents logical ownership, not a requirement that every module runs in a separate operating-system process. It is a module view of the canonical pipeline below, not an alternative pipeline.

### Process boundaries

| Component | Execution model | Responsibility |
| --- | --- | --- |
| Tauri Desktop | Main application process | UI and user interaction |
| Rust Core | In-process library | Domain logic and computation |
| AIGES Worker / Bot Engine Manager foundation | Independent process + logical teams | Discovery, recording, research jobs, market-availability scheduling, historical evaluation, and next-session preparation without the UI |
| External Provider Adapter | In-process initially | Data-source integration |
| Isolated Plugin | Optional subprocess | Third-party or failure-prone integrations |
| Broker Adapter | Optional isolated module | Future execution integration, outside P0 |

The independent worker keeps recording and scheduled research work alive without the desktop window. Bot Engine Manager contracts, team registry, shared services, and availability-aware job routing are architectural foundations from P0; deeper automation and adapter coverage are staged by readiness, not by locking scope.

### Canonical end-to-end pipeline

```text
Instrument/listing/venue registry + Market Profile
  -> Provider data / Price Recorder
  -> Raw -> validation/quarantine -> normalized -> derived
  -> Market/venue availability + data quality
  -> Market Discovery and reasoned research priority
  -> Research Report
  -> ResearchDecision / ResearchSignal or ABSTAIN
  -> EventDecision + RiskDecision
  -> Hypothetical/non-execution Trade Proposal (P0 deep path)
  -> SAKSI + Evidence Ledger
  -> Statistical evaluation and stage promotion
  -> Provider/account Trade Proposal (execution stage)
  -> Execution Order -> reconciliation/outcome feedback
```

This is the single canonical logical pipeline. Data-layer, five-layer Research, and module diagrams below are detailed views of this pipeline, not alternatives. The worker/P0 Manager foundation coordinates jobs across it; it does not own Research judgment or alter Event/Risk decisions. Full Manager/multi-agent automation is P1 deepening. Discovery produces priority, not a signal; a closed market changes job type rather than breaking the evidence pipeline.

| Component | Input | Output | Boundary | Phase |
|---|---|---|---|---|
| Market Discovery & Data Intelligence | Universal registry, provider data, calendars/news, availability, cost, data quality | Reasoned research priorities + validated/quarantined data | Priority is not a signal; largest move alone is insufficient | P0 foundation; adapter coverage staged |
| Historical Repository | Source-specific historical observations (bid/ask, trade/last, OHLC, volume/turnover, order book, funding/open interest, or instrument/venue events only where relevant/provided), layered identity, versioned universe, gaps/market states | Point-in-time-aware research dataset with stated limits | No fabricated availability timestamps | P0-A |
| Price Recorder | Interval feed and session schedule | Recorded prices and explicit gaps | No fabricated gap filling | P0-A |
| Market Teams & Research Engine | Selected instruments, validated data, regime, structure, fundamentals, context | Research Signal or ABSTAIN with supporting/opposing evidence | No broker order; timeframe/hypothesis is tested configuration | P0 foundation; depth staged |
| Risk/Event | Signal, master rules, event class, market condition, cost model | ALLOW/REDUCE/REJECT/HALT and hypothetical sizing | Bots cannot relax master rules | P0 rules/gate; execution controls later |
| SAKSI | Signal, post-signal recorded prices, simulator contract, cost model | Simulated outcome, MFE/MAE, ambiguity/unfilled status | Simulation does not prove live edge | P0-C |
| Evidence/Statistics | Ledger, SAKSI outcomes, locked baseline/windows | Expectancy, uncertainty, degradation, evidence decision | No post-hoc selection without correction | P0-D |
| Bot Engine Manager | Jobs, teams/roles, availability, priority, permissions, heartbeat | Coordinated forex/equity/crypto work over shared services | Schedules work; cannot bypass Event/Risk or force signals | P0 foundation; automation deepened later |
| Provider/Account/Execution | Authorized Trade Proposal and provider contract | Execution Order, fills, reconciliation | Research Signal is not bound directly to account/order | P1/P2 gates |

### Decision objects

**Proposed Design:** `ResearchSignal`, `TradeProposal`, and `ExecutionOrder` are separate contracts. A Research Signal is account-independent. A Trade Proposal is provider/account-specific and carries allocation cap, risk budget, provider costs, margin, calculated size, and Risk Gate verdict. An Execution Order is the actual provider instruction with authorization token, idempotency key, acknowledgement/fill/reject/unknown state, and reconciliation. Only Research Signal/ABSTAIN and SAKSI evaluation are P0 proof objects.

---

## 3. Technology Stack

| Layer | Preferred technology | Purpose |
| --- | --- | --- |
| Core language | Rust | Domain logic and computation |
| Desktop framework | Tauri 2 | Cross-platform application |
| Frontend | React + TypeScript (candidate, not final) | Desktop UI |
| Application and P0 data storage | SQLite | Configuration, metadata, job state, and initial market-data storage |
| Analytical database | DuckDB (deferred) | Analytical queries, only when an analytical need is proven |
| Historical data archive | Apache Parquet (optional) | Archive or large datasets; not a required P0 dependency |
| IPC | Versioned local IPC | Desktop-worker communication |
| Serialization | Serde | Structured data contracts |
| Async runtime | Tokio | Async I/O and background tasks |
| Logging | Structured tracing | Observability |
| Testing | Rust test framework | Unit, integration, and contract tests |

Rust + Tauri 2 is the preferred stack. The frontend framework and the analytical database are not locked by this document.

PostgreSQL, distributed messaging, Kubernetes, and microservices are deferred until actual deployment requirements justify them.

---

## 4. Rust Core

Rust Core is the authoritative domain layer. It must not depend on Tauri, the frontend framework, browser APIs, or desktop lifecycle.

The core is a **modular monolith**. It starts with six crate groups and splits further only when ownership, dependency boundaries, or testing prove the need:

```text
aiges/
├── apps/
│   ├── desktop/          # Tauri 2 shell and frontend
│   └── worker/           # execution, scheduling, and P0 Manager foundation
│
├── crates/
│   ├── domain/           # 1. identifiers, asset/instrument/session/timestamp contracts, shared errors
│   ├── data/             # 2. market data access, recorder, validation, quarantine
│   ├── research/         # 3. market context, pattern evaluation, candidate signals, evidence
│   ├── risk-event/       # 4. Risk Guard and Event Gate
│   ├── saksi-stats/      # 5. SAKSI simulation, evidence ledger, statistical evaluation
│   └── storage/          # 6. SQLite storage, optional Parquet archive, provider interfaces
│
├── tests/
└── docs/
```

This is a starting organization, not a fixed final structure. A crate group is split when a real boundary problem appears, not in advance.

### Conceptual Five-Intelligence Responsibility Split (within the 6 crates)

Without adding extra crates, AIGES enforces five distinct conceptual intelligence responsibilities across the six Rust crates:

1. **Data Intelligence (`crates/data`, `crates/storage`):** ensures data is accurate, available, uniquely identified by provider/venue and instrument (IDX adapter additionally preserves `Ticker` ≠ `ISIN`), carries provenance, and fails closed on corruption.
2. **Market Intelligence / Research (`crates/research` + shared `MarketProfile`):** interprets market regime, structure, momentum, market conditions, and candidate setups (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`).
3. **Risk & Event Intelligence (`crates/risk-event`):** two-tier control — Tier 1 Research Risk Screening (`ALLOW`/`REDUCE`/`REJECT`/`HALT`, net TP after costs, capital allocation ≠ margin utilization ≠ max loss) and Tier 2 Portfolio Risk Control (simultaneous positions, exposure, correlation, daily loss soft/hard stop), plus Event Gate (`CLEAR`/`WARNING`/`LOCKOUT`).
4. **SAKSI Intelligence (`crates/saksi-stats`):** tests decision consequences via deterministic conservative simulation (distinguishing simulation policy from real execution, and freezing non-tradable positions with `stale_mark` while retaining exposure; equity suspension handling belongs to each exchange profile) and statistical evaluation.
5. **Evidence & Decision (`crates/saksi-stats`, `crates/storage`):** produces auditable evidence separating `Technical PASS`, `Simulation Assumption Validity`, and `Statistical PASS` to keep, revise, or reject methodologies.

### Component ownership (owner decision)

Single ownership means one accountable implementation owner; it does not mean only that crate may use the contract. The six crates remain the P0 structure and there is no separate Manager crate in P0.

| Owner | Owns | Explicit boundary |
|---|---|---|
| `domain` | Core contracts and cross-module types: market class/canonical instrument/listing identity, observation and price semantics, Market Profile, timestamp/availability/data-quality, Research/Event/Risk decisions, job/report contracts, shared errors | Not a container for all business logic; Discovery algorithms, risk calculations, and simulation stay with their owners |
| `data` | Provider/venue adapters and explicit capability/limitations, ingestion, normalization, validation, quarantine, provenance, registry/calendar/news input ingestion, Price Recorder | Does not decide research priority, generate signals, determine risk, or fill unavailable observations with hidden assumptions |
| `research` | Market Discovery algorithm, research priority/non-priority, Research Report, hypothesis evaluation, ResearchSignal/ABSTAIN | Does not schedule jobs, own account/portfolio risk, persist final evidence, or execute orders |
| `risk-event` | Event Gate, Risk Guard, hypothetical risk evaluation, sizing/RR/portfolio constraints | Does not rewrite Research conclusions or execute orders |
| `saksi-stats` | Simulation, outcomes, counterfactuals, MFE/MAE, expectancy, statistical evaluation | Does not fetch market data, choose research priority, or alter historical signals |
| `storage` | Persistence of raw/normalized/derived layers and correction history, repositories, evidence ledger, job state, stored registry/report/decision records | Does not determine decision meaning or overwrite raw/history; semantic validation remains with the owning module |
| `apps/worker` | Job execution, basic scheduling, P0 Manager foundation, team/service coordination, heartbeat/result recording | Does not decide attractive instruments, alter ResearchSignal, or change Event/Risk decisions |
| `apps/desktop` | Presentation, user interaction, approval requests through worker IPC | Not an alternate decision/execution path; authority and validation remain in the responsible services |

Inter-service communication uses explicit versioned contracts. Service crates must not access another service's internal implementation or form dependency cycles. `apps/worker` is the composition root that connects services; `apps/desktop` communicates through worker IPC and does not access the database or internal logic directly.

#### P0 Manager boundary

P0 includes job identity, job/report contracts, job status and persisted state, basic scheduling/execution, idempotency, bounded retry, timeout, cancellation, heartbeat, result recording, and worker authority limits. P0 does **not** require complex team orchestration, dynamic allocation across many agents, elaborate multi-agent coordination, or a separate Manager process/crate. Those are later deepening only when evidence and operational need justify them.

---

## 5. Multi-Asset Architecture

AIGES is designed for multiple asset classes. The Research Engine is not duplicated per asset class; it uses a shared research contract with asset-specific market models and provider adapters.

### Universal asset scope

| Asset class | Product scope | Readiness rule |
|---|---|---|
| Forex | Universal; no pair locked | Adapter/data/provider readiness proven per venue/instrument |
| Global equities | Universal across countries/exchanges; IDX is one exchange example | Exchange calendar, corporate actions, suspension, lot/tick and costs proven per adapter |
| Crypto | In scope; monitored 24/7 where venue/data are suitable | Venue, custody/market structure, liquidity, fees and data quality proven per adapter |
| Metals/indices/other instruments | May be researched as instruments/context where data and profiles are valid | No sample or index becomes a product boundary |
| EURUSD, GBPUSD, USDJPY, XAUUSD | Historical validation samples/examples only | Not a locked universe |
| Existing IDX work | Example equity-exchange foundation | Not the only equity market and not a PASS claim |

Implementation order follows data/adapter readiness, research reason, cost, events, and resources. Lower priority never means out of scope or ignored.

### P0 Tiered Evidence contract

P0 does not require three full or equal-depth implementations. It requires two distinct evidence levels over one shared core:

1. **Operational evidence for all three classes.** Forex, equities, and crypto each prove a real path through the shared contracts: registered real instrument with correct metadata, real adapter data (not an empty fixture), market/data availability, reasoned Discovery, sourced Research Report with supporting/opposing evidence, Event Gate and Risk Engine evaluation appropriate to the market, and traceable evidence from data to decision.
2. **Deep evidence for one selected adapter.** The adapter is selected from examined data quality and research reason, not implementation convenience alone. Its path additionally proves ResearchSignal and evaluation lifecycle, Pre-Signal Observation Snapshot, hypothetical/non-execution Trade Proposal with Event/Risk evaluation, SAKSI recording, MFE/MAE, expectancy after costs, relevant metrics, and statistical evaluation with explicit sample and simulation-assumption limits.

The other two classes must prove the operational data-to-evidence path; merely listing an instrument or fetching a price is insufficient. They are not required to reach Statistical PASS or the same SAKSI depth in P0, and their operational evidence must not be reported as edge evidence. Example instruments do not become product boundaries.

### Asset abstraction

Identity is layered and must never depend on symbol alone. The contract distinguishes market class, AIGES `canonical_instrument_id`, the canonical instrument/underlying, the venue listing or traded contract, venue/exchange, provider, original provider symbol, price currency, settlement currency where applicable, and external identity such as ISIN or crypto asset identity. One company may have multiple listings and one crypto asset may trade on many venues; equal underlying does not imply identical price, liquidity, or traded instrument.

Asset-specific rules must not be hidden inside generic Research Engine logic. Forex session and bid/ask-spread rules (including pip/contract/swap/rollover where relevant), each equity exchange calendar/trading-hours/lot/tick/price-limit/corporate-action/suspension/liquidity model, and each crypto venue continuous-trading/fee/liquidity model belong to versioned class/venue profiles and adapters. The shared core owns identity, observation/price semantics, provenance, availability and data-quality states, Discovery priority, Research Report, Event/Risk verdicts, and evidence references; profiles/adapters supply differing market semantics and declare capability/limitations. This represents market differences without three separate systems. IDX rules are one equity-exchange profile, not the equity model for all countries.

---

## 6. Universal Market Data, Discovery, Calendar, News, and Recorder Architecture

Market data is a foundational dependency. AIGES distinguishes source data, normalized data, and derived data.

```text
External Data Providers
          |
          v
   Raw Data Ingestion
          |
          v
   Immutable Raw Storage
          |
          v
    Data Validation
          |
     +----+-----+
     |          |
     v          v
   Valid      Quarantine
     |
     v
 Normalization
     |
     v
 Canonical Market Data
     |
     v
 Research / SAKSI
```

- **Raw** — immutable original source payload or source-preserving representation, provider/venue identity, original provider symbol, source timestamps, receive timestamp, and integrity hash. Normalization, adjustment, or correction never overwrites raw.
- **Normalized** — layered canonical/listing identity, source-specific observation type, explicit price semantics and units, standardized timestamps, and references to raw record(s), provider, adapter version, and normalization version. It does not force every source into OHLCV or bid/ask.
- **Derived** — bars/aggregates, indicators, features, market context, pattern measurements, and research outputs; each retains references to input records and algorithm/processing version. A provider correction is a new record linked to the prior record, preserving correction history.

### Universal data contract (ADR-026)

**Identity.** Every market-data record identifies market class, canonical instrument, venue listing/contract, venue, provider, provider symbol, price currency, settlement currency where applicable, and external identity where relevant. Registry/profile records are versioned and effective-dated; a symbol reused by another venue/provider or at another time is not silently treated as the same listing.

**Observations and price semantics.** Observations are source-specific: bid/ask only when provided; trade/last; OHLC with period and price basis; volume/turnover with unit and definition; order book with depth and timestamp; funding/open interest only for relevant instruments; corporate actions, suspensions, and contract-specification changes as events. Unavailable values are never estimated as if original data. `null` means not yet available/unknown; `not_applicable` means the field genuinely does not apply and requires a reason. Bid, ask, mid, last, open, high, low, close, adjusted close, and reference price are distinct semantics and may be transformed only through an explicit, versioned transformation. Close and mid are not automatic SAKSI fill prices; SAKSI follows its stated fill, cost, and assumption contract.

**Availability versus data quality.** Market/venue availability is one dimension: `OPEN`, `CLOSED`, `HOLIDAY`, `HALT/SUSPENDED`, `MAINTENANCE`, `REOPENING`. Data quality/availability is independent: `FRESH`, `DELAYED`, `STALE`, `GAP`, `INVALID`, `QUARANTINED`, `PROVIDER_UNAVAILABLE`. A closed market is not corrupt data, and missing data while a market is open is not evidence that it closed.

**Market Profile.** Each listing/contract profile is versioned with `valid_from`, `valid_to`, and recorded/change time. It covers tick/pip, lot/contract size, trading hours/calendar, price limits, transaction costs, swap/funding, venue rules, and relevant instrument specifications. Historical research and simulation use the profile valid at the historical event/decision time, not current specifications retroactively.

**Point-in-time integrity.** Event/measurement time, source publication time, received time, available time, validity interval, decision time, and recorded time are distinct (Chapter 9). A historical decision may use only information actually available and valid at `decision_time`; this applies to prices, news, calendars, corporate actions, profiles, and provider corrections. Unproven historical availability remains a labeled limited reconstruction, not point-in-time evidence.

**Adapter capability.** Each adapter declares supported identity fields, observation types, price semantics, units, timestamp quality, calendar/availability coverage, history depth, licensing/storage limits, and known limitations. P0 does not require every data type from every adapter. Missing capability constrains dependent claims and must not be concealed by hidden defaults or synthetic observations.

**Ownership.** `domain` owns identity, observation, timestamp, availability/data-quality, and Market Profile contracts. `data` owns adapters, normalization, validation, quarantine, and provenance. `storage` preserves raw, normalized, derived, and correction history. `research`, `risk-event`, and `saksi-stats` consume data according to its semantics, quality, profile validity, and point-in-time availability.

### Discovery and context datasets: calendar, news, Top Mover

Market Discovery is a shared foundation service over the universal instrument registry. It records prioritized and non-prioritized instruments with explicit reasons and warnings based on market availability, structure/decision points, events, data quality, liquidity, spread/cost, adapter readiness, and resources. It must be evaluated against non-prioritized instruments and for late price-chasing bias. Discovery output is research priority only.

- **Calendars/availability** (`data` ingestion, `risk-event` consumption) — forex sessions/rollover, each equity exchange calendar/holiday/corporate action, and crypto 24/7 venue availability. Market/venue availability (`OPEN`/`CLOSED`/`HOLIDAY`/`HALT/SUSPENDED`/`MAINTENANCE`/`REOPENING`) is stored separately from data quality (`FRESH`/`DELAYED`/`STALE`/`GAP`/`INVALID`/`QUARANTINED`/`PROVIDER_UNAVAILABLE`). Closed markets switch jobs to historical evaluation, news/calendar review, and next-session preparation.
- **News/sentiment** (`data` recording, evidence ledger) — metadata/context first; sentiment or news reaction becomes a signal input only after versioned out-of-sample SAKSI evidence proves added value after costs.
- **Top Mover** (`data` snapshots, `research` discovery) — one universal discovery input across forex, global equities, and crypto, never an entry trigger and never sufficient by itself for priority.

Provider sources are selected and proven per market/venue. Access, licensing, completeness, gaps, timezone/DST, observation/price semantics, units, relevant cost data, timestamp quality, and adapter capability/limitations must be verified; absence is explicit and fail-closed for dependent claims.

### Storage policy

SQLite is the initial P0 storage choice, covering application state, configuration, job metadata, and initial market data. Parquet is optional for archiving or large historical datasets and is not a required P0 dependency. DuckDB is deferred until analytical query needs are proven by actual data volume or query patterns.

Raw market data must not be overwritten by normalization, adjustment, or correction. Normalized records reference raw/provider/adapter version/timestamps; derived records reference inputs/algorithm version; corrections are new linked records. Provider contract-specification and Market Profile changes are versioned with validity and recorded time. Adjusted, unadjusted, and reference prices remain distinguishable. A recording failure produces explicit `GAP` or `PROVIDER_UNAVAILABLE` quality state without relabeling market availability; the system never fabricates observations to make a dataset appear continuous.

### Data flow and event flow

Data flow is one-directional for evidence: provider payload -> immutable raw record -> validation/quarantine -> normalized canonical data -> derived features/context -> Research Signal -> Risk/Event verdict -> SAKSI outcome -> evidence/statistical evaluation. Derived data retains references to source records and processing versions.

Event flow is append-only. Important events include data gap, quarantine, calendar event detected/classified, market-condition change, signal created/updated/expired/invalidated, Risk verdict, SAKSI fill/unfilled/outcome, worker heartbeat failure, safeguard escalation, and—only in execution phases—proposal, order acknowledgement, fill, rejection, unknown state, and reconciliation mismatch. Events carry identity, schema version, source timestamp, receive timestamp, and evidence reference where applicable. Corrections are new records referencing old records; historical evidence is not rewritten.

**Market Profile (Shared Versioned Context):** each venue listing/contract carries versioned specifications with `valid_from`/`valid_to` and recorded/change time — tick/pip, lot/contract size, trading hours/calendar, price limits, transaction costs, swap/funding, venue rules, and relevant instrument specifications. Observed liquidity, volatility, and spread remain observations/derived context rather than fixed specifications. The profile is shared across Research Engine, Risk Guard, SAKSI, and portfolio accounting; historical simulations use the profile valid at the historical event/decision time. It is descriptive metadata and an implementation constraint, not an uncalibrated tradability score.

---

## 7. Research Engine

The Research Engine generates research candidates and explains the evidence behind them. It does not directly execute broker orders.

```text
Validated Market Data
        |
        v
  Market Context (global regime/session/event relevance in P0;
        news metadata is ledger context, not a signal input)
        |
        v
 Pattern Evaluation
        |
        v
 Candidate Signal
        |
        v
 Evidence Assessment
        |
        v
 Risk Guard + Event Gate
        |
        v
 Signal / ABSTAIN
        |
        v
      SAKSI
```

A research result includes signal identifier, instrument and asset class, timestamp and decision context, engine version, pattern identifier and version, candidate entry/SL/TP where applicable, supporting evidence, contradictory evidence, risk decision, event decision, final status, and ABSTAIN or rejection reason.

Research Engine, Risk Guard, and Event Gate each emit their own distinct decision objects so rejected research candidates preserve full candidate identity for SAKSI counterfactual evaluation:

- **ResearchDecision:** `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA` (with `null`/`not_applicable` candidate fields on abstention; never synthetic parameters).
- **RiskDecision:** `ALLOW`, `REDUCE`, `REJECT`, `HALT` (Tier-1 Research Risk Screening before simulation does NOT replace Tier-2 Portfolio Risk Control inside SAKSI/Portfolio; strictly separating capital allocation, margin utilization, and maximum loss).
- **EventDecision:** `CLEAR`, `WARNING`, `LOCKOUT`, evaluated from the market/venue profile: forex (sessions, rollover, currency calendar), equities (exchange hours, holidays, suspension, corporate actions), and crypto (venue availability, maintenance, data disruption, relevant events). An unavailable provider/source is explicit (for example `deferred_no_provider`); fail-closed behavior follows the applicable contract and decision type, so missing information is not automatically `LOCKOUT`—conditions requiring lockout are distinguished from `WARNING` and from `ABSTAIN_INSUFFICIENT_DATA` when Research data is inadequate. News metadata remains optional P0 context.
- **CandidateLifecycle (`P1.2`, strictly separate from the 3 decision enums):** tracks candidate progression (`WATCHLIST` → `CANDIDATE` → `CONFIRMED` → `ARMED` → `ACTIVE` → `WEAKENED` → `INVALIDATED`/`EXPIRED`/`CLOSED`). Establishing the terminology does not advance lifecycle implementation before P1.2.

Unavailable fields are `null` or `not_applicable` with a reason. Synthetic values are prohibited.

### Five-layer research detail (Proposed Design)

The concept document proposes five ordered layers: Market Regime, Market Structure, Technical & Momentum, Context & Event, and Setup & Decision. This structure is retained as a proposed internal detail of the Research stage in the canonical pipeline, not as a competing end-to-end pipeline. It does not replace specified pattern hypotheses and does not permit indicator voting. Technical indicators produce features/evidence for a versioned hypothesis; correlated indicators are not independent votes. Context/event inputs remain evidence-bound: news is context first, discovery/Top Mover is research priority only, and sentiment/reaction requires out-of-sample proof.

### Signal lifecycle boundary

The canonical model is ADR-025. `ResearchDecision` is only `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, or `ABSTAIN_INSUFFICIENT_DATA`; `RiskDecision` is only `ALLOW`, `REDUCE`, `REJECT`, or `HALT`; `EventDecision` is only `CLEAR`, `WARNING`, or `LOCKOUT`. Historical `ABSTAIN_WITH_CANDIDATE` is not an active value: it maps to an unchanged `SIGNAL_CANDIDATE` plus Risk `REJECT`/`HALT` or Event `LOCKOUT`, preserving the candidate for SAKSI counterfactual evaluation. `CandidateLifecycle` remains P1.2 (`WATCHLIST` → `CANDIDATE` → `CONFIRMED` → `ARMED` → `ACTIVE` → `WEAKENED` → `INVALIDATED`/`EXPIRED`/`CLOSED`) and is candidate status only, not a merged decision record; Research, Risk, and Event retain separate identities, times, and histories. Historical/concept mappings are `QUALIFIED` → `CONFIRMED`, `TRIGGERED` as the transition event into `ACTIVE`, and `CANCELLED` → `CLOSED` with `close_reason=CANCELLED`. `CLOSED` alone does not prove a real position closed; simulation closure and real-position closure are distinguished by context and evidence. Every signal carries `valid_until`, invalidation condition, method/strategy version, and evidence snapshot.

---

## 8. SAKSI — Simulation and Evidence System

SAKSI is a first-class module, not merely a reporting dashboard. It evaluates all relevant research outputs, including eligible counterfactual signals.

Responsibilities: signal lifecycle tracking; long/short entry and exit simulation using the correct bid/ask side; spread, provider commission assumption, rollover swap, and slippage; gap and ambiguous candle handling; quote-halt and equity suspension/corporate-action handling per exchange profile; position and portfolio state; realized and unrealized PnL; MFE and MAE; evidence ledger; independent reconstruction. Primary candidates are evaluated in two isolated cohorts with identical inputs/order/fill/costs: Primary Signal Quality without portfolio limits and Primary Portfolio-Constrained with Tier-2; only Tier-2 application differs.

### Portfolio simulation

SAKSI must support simultaneous simulated positions when evaluating portfolio-level risk rules. It must define available capital, position overlap, aggregate exposure, floating PnL, realized PnL, daily loss, deterministic decision ordering, position sizing, and rejected and unfilled orders. Individual signal simulation alone is insufficient to validate portfolio-level risk controls. No portfolio optimizer is required.

### Evidence integrity

Every result retains the original signal reference, immutable market-data reference, simulator version, cost-model version, configuration version, fill and exit events, final result, and reconstruction status. A result must be independently reproducible from its recorded inputs and versioned rules.

### Pass boundaries

Technical PASS, Simulation Assumption Validity, and Statistical PASS are separate. Technical PASS proves data, simulator, ledger, and calculations run correctly. Simulation Assumption Validity proves fill, latency, cost, data-resolution, gap, suspension, corporate-action, and ambiguity assumptions are explicit, versioned, conservative, and sensitivity-tested. Statistical PASS evaluates whether evidence of edge is sufficiently strong and stable after costs. None of the three guarantees live-market profit.

**Proposed Design:** Signal Intelligence Scorecard is an evidence view over SAKSI/statistics, always showing sample count, period, engine version, costs, ambiguity/unfilled rates, and uncertainty. Strategy Health Monitor states (`HEALTHY`, `DEGRADING`, `SUSPENDED`, `REVALIDATION_REQUIRED`) are proposed P1 operational states bound to drift, quarantine, and promotion contracts.

---

## 9. Bot Engine Manager, Market Teams, Workers, and Automation

Bot Engine Manager is the work coordinator. It separates **product scope** (forex, global equities, crypto), **market/venue availability** (`OPEN`/`CLOSED`/`HOLIDAY`/`HALT/SUSPENDED`/`MAINTENANCE`/`REOPENING`; crypto 24/7 where suitable), **data quality** (`FRESH`/`DELAYED`/`STALE`/`GAP`/`INVALID`/`QUARANTINED`/`PROVIDER_UNAVAILABLE`), and **work priority** (research reason, data quality, cost, events, adapter readiness, resources). Priority changes job order and type; it does not ignore a market.

| Team/role | Responsibility | Boundary |
|---|---|---|
| Forex team | Currency-market discovery and research | Uses shared data/evidence/Event/Risk services |
| Equity team | Global equity discovery/research across exchanges; IDX is one adapter example | Exchange-specific profiles/calendars required |
| Crypto team | 24/7 crypto discovery/research where venue/data are suitable | Venue/liquidity/fee/data readiness required |
| Scanner/Discovery | Reasoned instrument priorities and non-priorities | Not a signal or entry trigger |
| Technical | Price, structure, timeframe, features | Indicators are measurements, not votes |
| Fundamental | Macro/company/token/venue fundamentals as relevant | Claims carry source/time and uncertainty |
| News/Event | News, calendars, event context | Sentiment needs out-of-sample proof before signal use |
| Sentiment | Positioning/sentiment where data are valid | Hypothesis until proven |
| Evaluator | Combines supporting/opposing evidence into opportunity decision | Cannot bypass Event/Risk |

Roles may be logical responsibilities, shared workers, or separate processes according to load; process count is not the goal. Shared services own registry/Market Profiles, data/recording, calendars/news, evidence, SAKSI, statistics, Event, and Risk so teams do not duplicate them. Every job/report carries identity, scope, availability, priority reason, evidence for/against, sources/timestamps, validity/invalidation, heartbeat, permissions, resource limits, and failure history.

When a market is closed or on holiday, its team switches to historical evaluation, news/calendar review, data-quality work, strategy evaluation, and next-session preparation. Bad data blocks executable candidates. Reopening requires gap/spread/data checks before opportunity research resumes. Manager may request re-examination and combine reports, but cannot silently change conclusions, force signals, relax master rules, or bypass Event/Risk. Executor roles remain execution-stage only and receive authorized Trade Proposals.

### P0 job and report contract

The contract types are owned by `domain`, persisted state by `storage`, and execution/scheduling by `apps/worker`. A job must carry `job_id`, `job_type` and contract version, market/instrument/team/service scope, priority reason, requester, input references and versions, `idempotency_key` and payload hash, created/scheduled/started/finished times, deadline, timeout, attempt count, last heartbeat, status (`QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED`, or `TIMED_OUT`), and a result reference or error class.

- The same idempotency key with the same payload returns the existing job; the same key with a different payload is rejected.
- Retry is only for transient failure, is bounded, and is recorded as a new attempt under the same `job_id`.
- Cancellation is cooperative and recorded. A late result must not silently change a terminal status.
- A duplicate report with the same identity and payload does not create new evidence.

A report must carry `report_id`, `job_id`, producer, schema version, scope, `generated_at`, `decision_time`, findings, supporting evidence, opposing evidence, limitations, source/evidence references, and `supersedes` when it replaces an earlier report. The worker collects and records reports; it does not change the owning module's content or conclusion.

### Timestamp and point-in-time contract

Timestamp fields are distinct and must not be used as synonyms:

| Field | Meaning |
|---|---|
| `event_time` | When the market/permitted event occurred or the observation was measured |
| `source_published_at` | When the source published the information |
| `received_at` | When AIGES received it |
| `available_at` | When AIGES could actually use it |
| `valid_from` / `valid_to` | Information or decision validity interval |
| `decision_time` | When the decision was made |
| `recorded_at` | When the record was stored |

All timestamps are stored in UTC; the original timezone/offset is retained where relevant. A decision may use only information with `available_at <= decision_time` whose validity interval covers `decision_time`. This point-in-time rule covers prices, news, calendars, corporate actions, Market Profiles, and provider corrections. If historical `available_at` cannot be proven, the dataset is labeled a limited historical reconstruction and must not be claimed point-in-time merely because `event_time` precedes the decision.

## 10. Plugin and Subprocess Architecture

AIGES uses a hybrid extension model. Not every module is a plugin, and not every plugin is a subprocess.

Trusted core functionality runs in-process as Rust crates: Research Engine, Risk Guard, Event Gate, SAKSI, and statistical evaluation share typed domain contracts and need no IPC overhead.

Plugins are for replaceable external capabilities: market data providers, broker providers, external research integrations, optional strategy extensions, and external notification systems. Each plugin implements an explicit versioned interface.

| Plugin type | Execution |
| --- | --- |
| Built-in trusted module | In-process |
| First-party provider adapter | In-process initially |
| Third-party provider | Isolated subprocess when justified |
| Untrusted or failure-prone integration | Subprocess |
| Broker execution adapter | Isolated boundary preferred |
| Heavy independent workload | Worker job |

External plugins may communicate using versioned local IPC defining plugin identity, protocol version, capability declaration, request/response schema, timeout, cancellation, error handling, process health, and permission scope. Plugin failure must not crash the Research Engine or corrupt the evidence ledger.

There is no general-purpose dynamic plugin marketplace in P0. Start with compile-time Rust module registration and stable interfaces; add runtime discovery and third-party loading only when a concrete integration requirement exists.

---

## 11. Desktop Application — Tauri 2

Tauri 2 provides the cross-platform application shell: workspace UI, research dashboards, market-data monitoring, universal discovery, calendar/availability, and news-context views, job and recording monitoring, configuration, evidence inspection, SAKSI reports, and manual operational controls. Context views display recorded data; they do not create signals or orders.

It must not own market-data recording lifecycle, research job lifecycle, simulation execution lifecycle, or broker execution lifecycle. Those belong to Rust Core and the worker.

Frontend communication uses explicit Tauri commands and event contracts. The frontend must not directly modify analytical datasets or bypass core validation. Long-running tasks return job identifiers and progress events rather than blocking UI requests. The frontend framework (React + TypeScript is the current candidate) is not final.

---

### Master Trader and Beginner Trader boundary

Master and Beginner are presentation/control modes over the same Research Engine, Research Report, evidence, Event Gate, and Risk Engine (`FR-BOT-21`, P1.4). Master exposes deeper evidence/reasoning, advanced analysis/configuration, and broader research controls within master rules. Beginner provides guided explanation, mandatory risk preview, paper/demo default, and narrower directed approval/control. Neither mode creates a second engine, silently changes Research conclusions, relaxes master rules, bypasses Event/Risk, or orders directly from the UI. The boundary must be settled before desktop/permission implementation, but it is not a P0-A data/registry/Research blocker.

## 12. Security and Reliability

- No plaintext credentials in source files.
- Provider secrets stored using appropriate OS credential facilities.
- Strict validation of external provider responses.
- Explicit permissions for broker execution.
- Process isolation for risky integrations.
- Structured logs.
- Job failure recovery.
- Data integrity verification.
- Versioned configuration.
- No silent data correction.
- No implicit transition from research to execution.

Research output must never bypass Risk Guard and Event Gate to reach future execution adapters.

### Staged non-functional requirements

`ADR-027` separates applicability from implementation, milestone, and gate status. Tier 1 `REQUIRED` contracts apply from P0: no plaintext secrets, proportional fail-closed behavior for affected operations, auditable decisions/configuration, explicit recording gaps, auditable release artifacts, recorded error/timeout/retry/cancellation, and no silent overwrite of data/evidence. Tier 2 `PHASE_GATED` requirements cover inter-bot tokens/permissions, backup/recovery, retention, worker resource limits, measured processing-time targets, local listener/IPC security, and job/ledger recovery before their respective features are enabled. Tier 3 `SCALE_TRIGGERED` capacity, latency, throughput, storage, availability, and optimization targets require measured triggers and a complete measurement dossier; Parquet/DuckDB remain evidence-triggered options, not automatic obligations. `VERIFIED` requires checked acceptance evidence.

### Risk control boundaries

Master Rules sit above Asset/Account Rules, which sit above Bot Rules. Bots may tighten limits but cannot relax master rules. Allocation cap, trade risk cap, and portfolio/daily loss cap are distinct. Position size is derived from risk budget and invalidation distance including provider costs, rounded down to provider lot rules; if minimum size exceeds the risk budget, the proposal is rejected and the budget is not raised automatically. `planned_risk`, `stressed_risk`, and `actual_simulated_risk` remain separate because gaps can make actual loss exceed planned risk. Portfolio simulation minimum is P0-C; cross-account/provider Portfolio Risk Aggregator is a Deferred Capability for multi-account phases.

Entry models market, limit, stop, stop-limit, and conditional are retained as long-term capabilities. The P0 SAKSI contract remains one hypothetical limit order active until expiry; other entry models are later versioned hypotheses/variants subject to multiple-testing protection.

### Provider and account boundaries

Providers are not assumed equivalent. Each provider/account contract must state instrument identity, session, tick/lot rules, spread, commission, swap/tax where applicable, minimum size, margin, order types, latency, acknowledgement semantics, fill semantics, and reconciliation capability. A Research Signal may produce different Trade Proposals or rejections per provider/account. Provider adapters require contract tests before use. MT5, if selected later, remains dependent on the MT5 terminal and EA; on Linux it runs through Wine, not as a native Linux build, and must not be exposed directly to the public internet.

### Error handling, observability, and recovery

Fail-closed is the default for stale data, unverifiable timestamps, unknown account/order state, reconciliation mismatch, missing heartbeat, and provider failure. Recording failures create explicit gaps. Structured logs, metrics, job health, safeguard alerts, and evidence references must allow an operator to reconstruct what happened. Recovery reads the journal/ledger, reconciles account and position state where applicable, and only then permits new work. Unknown order state triggers reconciliation, not blind retry. UI failure must not stop P0 recording or corrupt evidence.

---

## 13. Development and Delivery Phases

Operational execution sequencing and per-phase entry/exit gates derived from `PRD.md` and this document live in [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) and [`roadmap/milestones/`](roadmap/milestones/).

### P0 — Universal Research Foundation and Initial Proof

Build the minimum universal foundation and prove it with Tiered Evidence (`ADR-022`), not three equal-depth implementations:

1. One real operational path for each of forex, equities, and crypto: registry/metadata, real adapter data, availability, reasoned Discovery, sourced Research Report, market-appropriate Event/Risk evaluation, and traceable evidence.
2. Shared universal data contract (`ADR-026`) plus class/venue profiles and adapters: canonical instrument versus listing/contract identity, source-specific observations/price semantics, availability separate from data quality, versioned Market Profiles, raw/normalized/derived correction history, point-in-time integrity, and explicit adapter capability/limitations. Not every data type is required from every P0 adapter.
3. Bot Engine Manager foundation and shared services sufficient to coordinate the three paths without bypassing Event/Risk.
4. One adapter selected by examined data quality and research reason for the deep path: ResearchSignal lifecycle, Pre-Signal Observation Snapshot, hypothetical Trade Proposal, Event/Risk, SAKSI, MFE/MAE, expectancy after costs, and statistical evaluation with explicit limits.
5. Technical PASS and Simulation Assumption Validity for the deep path; Statistical PASS assessed only for that path in P0. The other two classes have a separate operational exit and no Statistical PASS obligation.

Historical EURUSD/GBPUSD/USDJPY/XAUUSD and IDX work are samples/foundations, not scope limits or PASS claims. No live broker execution in P0.

### P1 — Coverage and Operational Deepening

- Add/deepen forex, global-equity exchange, and crypto adapters by data/provider readiness; IDX is one equity adapter among others.
- Deepen Manager automation, team specialization, lifecycle, calibration, drift, and operational controls.
- Test news/sentiment and cross-market hypotheses in SAKSI before signal use.
- Expand provider coverage and analytical storage only where evidence justifies it.

### P2 — Execution and Platform Expansion

- Broker adapters.
- Account control.
- Trading Bot.
- Demo execution.
- Canary deployment.
- Live execution after explicit promotion.

---

## 14. Architectural Decisions

| ID | Decision | Status |
| --- | --- | --- |
| ADR-001 | Rust for domain core | ACCEPTED |
| ADR-002 | Tauri 2 for desktop | ACCEPTED |
| ADR-003 | Modular monolith for core, starting with six crate groups | ACCEPTED |
| ADR-004 | Independent worker process for recording and scheduled research | ACCEPTED |
| ADR-005 | SQLite as initial P0 storage | ACCEPTED |
| ADR-006 | DuckDB deferred until analytical need is proven | PROPOSED — scale-triggered; DuckDB only after measured analytical need |
| ADR-007 | Parquet optional for archive/large data, not a P0 dependency | PROPOSED — scale-triggered; Parquet optional, not a P0 dependency |
| ADR-008 | In-process trusted core modules | ACCEPTED |
| ADR-009 | Subprocess only for isolated external plugins | PROPOSED — phase-gated isolation option |
| ADR-010 | IDX equities as first research proof; IHSG as P0 market context | SUPERSEDED by ADR-018, then ADR-020 (16 Dec 2026) |
| ADR-011 | Bot Manager in P1, not P0 | SUPERSEDED by ADR-020 and ADR-023 (owner decision 16 Dec 2026) |
| ADR-012 | React + TypeScript as frontend candidate | PROPOSED — frontend candidate, not final |
| ADR-013 | Broker execution excluded from P0 | ACCEPTED |
| ADR-014 | IDX-relevant economic calendar in P0; global calendar in P1 | SUPERSEDED by ADR-020 and ADR-025 (16 Dec 2026) |
| ADR-015 | News metadata as P0 ledger context, not a signal input; sentiment/reaction as P1 SAKSI-tested hypothesis | ACCEPTED |
| ADR-016 | IDX Top Mover as market context, never an entry trigger | SUPERSEDED/generalized by ADR-020 and ADR-021; never-entry-trigger rule retained |
| ADR-017 | Final P0 market-data/global-calendar sources and P1 news/Top Mover sources not yet selected; access, licensing, completeness, gaps, timezone/DST, bid/ask and timestamp quality to be verified. Dukascopy one-hour probe (15 Dec 2026 12:00 UTC) is access/decoding evidence only, not dataset validation; OANDA/HistData are comparators with stated limits; Yahoo mid/last is insufficient for spread/fill | PROPOSED — provider/calendar selection open |
| ADR-018 | Global-first fixed-universe proof | SUPERSEDED by ADR-020 (owner decision 16 Dec 2026); samples remain historical examples |
| ADR-019 | SAKSI Primary Signal Quality and Primary Portfolio-Constrained are isolated cohorts with identical inputs/order/fill/costs; only Tier-2 portfolio limits differ | ACCEPTED |
| ADR-020 | Universal market scope: forex, global equities without country/exchange limits, and crypto; no locked pair/instrument; Market Discovery and Bot Engine Manager/team/shared-service foundations; priority is not exclusion; closed markets switch work and crypto is 24/7 | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-021 | Instrument selection, opportunity selection, and transaction decision are separate contracts; discovery priority is reason-based, records non-priorities, and is evaluated for price-chasing bias | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-022 | P0 Universal Foundation — Tiered Evidence: real operational path for forex, equities, and crypto over shared core contracts and class-specific profiles/adapters; one data-quality-selected adapter proves the deep SAKSI/statistical path; other classes do not require Statistical PASS or equal SAKSI depth in P0 | ACCEPTED — owner decision 16 Dec 2026 |

| ADR-023 | Component ownership and P0 Manager boundary: six crates retained, no separate Manager crate in P0; domain contracts, data adapters/recorder, research Discovery/report/signal, risk-event Event/Risk, saksi-stats simulation/statistics, storage persistence/state, worker execution/scheduling/orchestration, desktop presentation/IPC | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-024 | P0 job/report and timestamp/point-in-time contract: identified/versioned/idempotent jobs and reports, bounded transient retry, cooperative cancellation, heartbeat, distinct event/publication/receipt/availability/validity/decision/recorded times, and `available_at <= decision_time` | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-025 | Canonical decision/lifecycle model: separate Research/Risk/Event decisions, universal market/venue Event Gate, `CandidateLifecycle` remains P1.2, historical terms only as mappings | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-026 | Universal data contract: layered canonical-instrument/listing identity, source-specific observations and explicit price semantics, `null` vs `not_applicable`, availability separate from data quality, versioned Market Profile, immutable raw/normalized/derived layers with linked corrections, point-in-time integrity, explicit adapter capability/limitations | ACCEPTED — owner decision 16 Dec 2026 |
| ADR-027 | Canonical pipeline, staged NFR applicability, ADR status governance, and Master/Beginner boundary over one Research Engine/evidence path | ACCEPTED — owner decision 16 Dec 2026 |

### ADR-022 — P0 Universal Foundation: Tiered Evidence

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** Universal scope must be proven without turning P0 into three full implementations or forcing unlike markets into identical rules. A single prioritized adapter would not prove that the shared contracts represent all three classes; three equal-depth adapters would delay learning whether one deep path has accountable predictive value.
- **Decision:** Forex, equities, and crypto each prove a real operational data-to-evidence path through shared core contracts and class/venue profiles/adapters. One adapter, selected by examined data quality and research reason rather than convenience alone, proves the deep ResearchSignal → snapshot → hypothetical Trade Proposal → Event/Risk → SAKSI → metrics/statistical-evaluation path. The other two classes do not require Statistical PASS or equal SAKSI depth in P0.
- **Alternative considered:** Three adapters at equal depth. It would provide stronger uniformity evidence, but makes P0 three research implementations before one path has proven value; rejected for P0 and left as later deepening.
- **Consequences:** P0 exit has separate operational and deep/statistical evidence; example instruments are not scope limits; market differences remain explicit in profiles/adapters; operational evidence from the two non-deep classes cannot be claimed as edge or Statistical PASS. Provider/instrument selection and statistical thresholds remain open decisions.

### ADR-023 — Component ownership and P0 Manager boundary

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** Registry, Discovery, Manager, shared services, and evidence were described without one accountable implementation owner for each responsibility, creating hidden-dependency and duplicate-logic risk.
- **Decision:** Retain the six crates and add no Manager crate in P0. `domain` owns core contracts/types but not all business logic; `data` owns adapters, ingestion, normalization, validation, and recording; `research` owns Discovery, priority, Research Report, and ResearchSignal; `risk-event` owns Event Gate, Risk Guard, and hypothetical risk evaluation; `saksi-stats` owns simulation, outcomes, and statistics; `storage` owns persistence, repositories, ledger, and job state without determining decision meaning; `apps/worker` owns execution, scheduling, and orchestration without taking over Research or changing Event/Risk; `apps/desktop` owns presentation, interaction, and approval through worker IPC, never an alternate decision/execution path. P0 Manager is the basic job foundation in the worker, not complex multi-agent orchestration or a separate process/crate.
- **Alternatives considered:** A separate Manager crate/process in P0, or placing Manager and Discovery in `research`. Rejected because they either add structure before operational need is proven or mix orchestration with research judgment.
- **Consequences:** Every component has one accountable owner while contracts remain usable across modules. Communication is through explicit contracts without cycles or internal-implementation access. Semantic validation stays with the owning module; storage and worker cannot silently reinterpret decisions.

### ADR-024 — P0 job/report and timestamp/point-in-time contract

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** Work, reports, market data, news, calendars, and decisions cannot be traced or audited if job identity, retry/cancellation semantics, and information-availability time are ambiguous.
- **Decision:** Use the P0 job/report contract and distinct timestamp fields defined in Chapter 9. Idempotency is key-plus-payload based, retry is bounded and transient-only under the same `job_id`, cancellation is cooperative and recorded, late results do not silently rewrite terminal state, and duplicate reports do not create duplicate evidence. Decisions may use only information available and valid at `decision_time`; unproven historical availability is a limited reconstruction, not point-in-time evidence.
- **Alternatives considered:** Treating source/event time as availability time, or leaving job/report fields to each team. Rejected because both permit look-ahead bias and incompatible evidence.
- **Consequences:** Historical datasets and reports must expose availability limitations; worker orchestration becomes auditable without giving the worker authority over research conclusions; traceability can join requirement, job, report, decision, and evidence without mixing event time with information availability.

### ADR-025 — Canonical decision and candidate lifecycle model

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** Older combined terminology could erase the distinction between a Research candidate and a later Risk/Event rejection, while forex-session language did not describe equities or crypto. Concept lifecycle terms also remained unresolved.
- **Decision:** `ResearchDecision` is only `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, or `ABSTAIN_INSUFFICIENT_DATA`; `RiskDecision` is only `ALLOW`, `REDUCE`, `REJECT`, or `HALT`; `EventDecision` is only `CLEAR`, `WARNING`, or `LOCKOUT`. `ABSTAIN_WITH_CANDIDATE` is historical mapping language for an unchanged candidate rejected by Risk or locked out by Event, never an active Research value. Event evaluation follows the market/venue profile (forex sessions/rollover/currency calendar; equity exchange hours/holidays/suspension/corporate actions; crypto venue availability/maintenance/data disruption/relevant events). Missing provider/source information is explicit and fail-closed under the applicable contract, but is not automatically `LOCKOUT`; `WARNING` and Research `ABSTAIN_INSUFFICIENT_DATA` remain distinct outcomes. `CandidateLifecycle` remains P1.2: `WATCHLIST` → `CANDIDATE` → `CONFIRMED` → `ARMED` → `ACTIVE` → `WEAKENED` → `INVALIDATED`/`EXPIRED`/`CLOSED`. `QUALIFIED` maps to `CONFIRMED`, `TRIGGERED` is a transition event into `ACTIVE`, and `CANCELLED` maps to `CLOSED` with `close_reason=CANCELLED`. Lifecycle is candidate status only; Research, Risk, and Event keep separate identities, times, and histories. `CLOSED` alone does not prove a real position closed; simulation and real-position closure differ by context and evidence.
- **Alternatives considered:** One combined signal status, retaining `ABSTAIN_WITH_CANDIDATE` as an active value, or advancing the full lifecycle into P0. Rejected because they destroy counterfactual identity, mix decision ownership, or expand P0 without evidence.
- **Consequences:** Active documents, diagrams, and code examples use only canonical values; old terms appear only in history/migration/mapping. Establishing terminology does not advance P1.2 or prove existing code consistent; code/tests require separate audit and any correction requires its own authorization.

### ADR-026 — Universal data contract

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** A single bid/ask/OHLCV-shaped model would erase differences among forex, global equities, and crypto, conflate listings sharing an underlying, and permit hidden estimates or look-ahead through later corrections.
- **Decision:** Use the Chapter 5–6 contract. Identity distinguishes market class, canonical instrument, venue listing/contract, venue, provider, provider symbol, price/settlement currencies, and external identity. Observations are source-specific with explicit price semantics and units; unavailable data is `null` (unknown/not yet available) or reasoned `not_applicable`, never an estimate disguised as source data. Market/venue availability and data quality are independent dimensions. Market Profiles are versioned by validity and recorded time. Raw is immutable, normalized references raw/provider/adapter version/timestamps, derived references inputs/algorithm version, and corrections are new linked records. Historical decisions use only information available and valid at `decision_time`. Adapters declare capability/limitations; P0 does not require every observation type from every adapter.
- **Alternatives considered:** Forcing all adapters into OHLCV plus bid/ask, or postponing the contract until providers are selected. Rejected because the first fabricates or discards market semantics and the second lets incompatible adapter models harden before the shared core is defined.
- **Consequences:** `domain` owns the contracts; `data` owns adapters/normalization/validation/provenance; `storage` preserves layers/history; consumers must respect semantics, quality, profile validity, and point-in-time availability. Existing IDX-shaped code is not automatically compliant merely because the contract is documented; code/tests require audit and separately authorized correction.


### ADR status governance

Every ADR has exactly one status: `PROPOSED` (not binding), `ACCEPTED` (binding decision), `SUPERSEDED` (replaced by a named ADR), `DEPRECATED` (not for new work, no complete replacement yet), or `REJECTED` (deliberately not chosen). Superseded ADRs remain history and are not rewritten as if they never applied. Active requirements may depend only on `ACCEPTED` ADRs; a `PROPOSED` ADR cannot support an implementation or PASS claim. When an ADR is superseded, affected requirements and milestones are reviewed in the same change. ADR acceptance does not prove implementation.

### ADR-027 — Canonical pipeline, staged NFR, and Master/Beginner boundary

- **Status:** ACCEPTED — owner decision, 16 December 2026.
- **Context:** Data, Research, module, and roadmap diagrams could be read as competing pipelines; NFRs mixed immediate safety contracts with phase and scale needs; Master/Beginner presentation could accidentally become separate engines or permission bypasses.
- **Decision:** Use the single canonical pipeline in Chapter 2. Detailed data/Research/module diagrams are views of that pipeline. Apply Tier 1 NFRs as `REQUIRED` from P0, Tier 2 as `PHASE_GATED`, and Tier 3 as `SCALE_TRIGGERED`; reserve `VERIFIED` for checked acceptance evidence and require a measurement dossier for numeric targets. Master/Beginner are P1.4 presentation/control modes over one Research Engine and evidence path, with no Event/Risk/order bypass.
- **Alternatives considered:** Keeping multiple equal pipelines, assigning numeric scale targets before measurement, or building separate Master/Beginner engines. Rejected because they create contradictory ownership, fabricated precision, and duplicated decision logic.
- **Consequences:** P0-A is not blocked by full Manager automation, desktop UI, Master/Beginner implementation, all adapters, or scale targets. Safety/integrity prerequisites still gate their own features. Existing code is not made compliant by this decision alone.

---

## 15. Non-Goals

The initial architecture does not require microservices, Kubernetes, distributed event streaming, a general-purpose plugin marketplace, cloud-hosted multi-user architecture, broker execution, an AI copilot, a P0 sentiment engine, a complex strategy optimizer, or dynamic module loading for every core feature. These may be considered later when actual requirements justify them.

---

## 16. Dependency and Interaction Rules

- `domain` owns shared contracts/types and depends on no other AIGES crate, UI, provider, or storage implementation.
- `data`, `research`, `risk-event`, `saksi-stats`, and `storage` depend on `domain` contracts. They communicate through explicit versioned contracts and must not access another service's internal implementation or form cycles.
- `data` supplies validated facts and availability; it does not generate research priority or signals.
- `research` owns Discovery/report/signal judgment; it does not schedule jobs, own portfolio risk, or depend on broker execution.
- `risk-event` owns Event/Risk judgment and may veto research output; it does not rewrite Research conclusions.
- `saksi-stats` evaluates recorded signals/outcomes and does not alter historical signals or fetch market data.
- `storage` persists records and state without determining decision meaning; semantic validation remains with the owning module.
- `apps/worker` is the composition root for execution, scheduling, and P0 Manager foundation; it does not take over Research judgment or change Event/Risk decisions.
- `apps/desktop` uses worker IPC for presentation, interaction, and approval; it is not an alternate decision/execution path and does not access the database/internal logic directly.
- Provider/broker adapters depend on explicit provider contracts; Research Signal does not depend on a provider account.

## 17. Consolidation Conflicts and Open Decisions

| Difference | Classification | Consolidated handling |
|---|---|---|
| Universal scope vs staged adapter readiness | Scope vs implementation priority | Owner decision makes forex/global equities/crypto product scope; adapter/data readiness is proven and prioritized in stages without locking instruments |
| Manager/teams/roles vs worker process | Responsibility boundary | Manager coordinates teams/roles over shared services; roles may be logical or separate processes; Executor is execution-stage only |
| Concept lifecycle vs PRD lifecycle | Terminology conflict resolved by owner decision 16 Dec 2026 | Canonical `CandidateLifecycle` remains P1.2; `QUALIFIED` → `CONFIRMED`, `TRIGGERED` is a transition event, `CANCELLED` → `CLOSED` with `close_reason=CANCELLED` (`ADR-025`) |
| Multiple entry models vs P0 limit-only simulator | Deferred Capability vs Implementation Constraint | Other models are later hypotheses/variants |
| Illustrative allocation/risk numbers vs unapproved master rules | Example vs Open Decision | No concept number becomes a rule |
| News/explore context vs P0 news-metadata boundary | Potential input-boundary conflict | News is not a P0 signal input; sentiment is P1 hypothesis |
| Six workspace areas vs frontend not final | Proposed Design | Candidate information architecture only |
| Master Risk Controller vs Risk Guard/master rules/Leader | Terminology and authority difference | Master rules + Risk Guard + Event Gate binding (`RULES.md` forbids bots from relaxing master rules); Leader coordination boundary remains Open Decision |
| Crypto scope vs adapter readiness | Resolved scope; open readiness | Crypto is in universal scope and 24/7 where venue/data suitable; provider/adapter PASS remains staged |
| Uniform bid/ask/OHLCV model vs market characteristics | Resolved by owner decision 16 Dec 2026 | Source-specific universal data contract (`ADR-026`); missing observations constrain claims and are never hidden estimates; adapter capability is explicit |
| Tauri 2 Desktop + dual-process IPC vs headless P0 core | Implementation sequencing open decision | `ADR-002`/`ADR-004` retained as proposed architecture; whether P0 starts headless before desktop UI/IPC is an Open Decision |
| Tauri 2 Desktop vs mobile responsive UI (`design.md` Bab 8) | Delivery-topology open decision | Mobile responsive visual contract preserved in `design.md`; delivery topology (desktop vs mobile/web companion) is an Open Decision |
| SAKSI limit-fill proof vs OHLCV resolution (`PRD 7.3.1 #2`) | Simulation assumption gap | Conservative non-optimistic principle binding; resolution-aware OHLCV fill model & sensitivity bounds are Open Decision pending data-source verification |
| News Metadata as P0 Technical PASS gate (`FR-DATA-09`, `ADR-015/017`) | Phase-gate open decision | Optional-P0 boundary retained until per-market provider evidence is collected; potential deferral to P1 is an Open Decision |

Open Decisions include how specialist roles map to logical/shared/separate workers, Trade Proposal/Execution Order contract details, Strategy Health thresholds, Scorecard/workspace final form, entry-model variants, OHLCV fill-assumption model, data providers (8 live BEI samples inspected; BEI/TICMI written confirmation on individual licensing, backfill depth, and delisted retention remains `EXTERNAL CONFIRMATION REQUIRED`), News Metadata P0 gate status, desktop vs mobile delivery topology, master-rule numbers, statistical/promotion thresholds, frontend framework, and detailed Manager scheduling/resource policy within Event/Risk limits. (Implementation sequencing for P0 is established by user direction: headless Rust Core vertical slice first, Tauri 2 desktop shell deferred until core proves working.)

## 18. Final Architecture Principle

AIGES must remain a research-first system.

Rust Core owns domain logic. Bot Engine Manager coordinates universal discovery and market-team work over shared services; the worker owns background recording and scheduled research. Tauri 2 owns the desktop experience. SAKSI owns simulation and evidence reconstruction. Plugins provide replaceable external capabilities. Broker execution remains an isolated future capability.

The architecture must prioritize reproducible market data, deterministic research evaluation, evidence integrity, and controlled expansion over premature infrastructure complexity.

---

**Status reminder:** **SOURCE OF TRUTH — BASELINE LOKAL BELUM TER-COMMIT v0.11 (P0 UNIVERSAL FOUNDATION — TIERED EVIDENCE; OPEN DECISIONS PRESERVED)**. This is the only current AIGES architecture document in the local working tree. Universal scope and Tiered Evidence do not mark any adapter/provider or downstream gate as `PASS`.
