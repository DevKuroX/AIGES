# AIGES — System Architecture

**Document:** `ARCHITECTURE.md`
**Status:** **SOURCE OF TRUTH — BASELINE v0.4 (OPEN DECISIONS PRESERVED)**
**Version:** 0.4
**Date:** 15 December 2026

> Dokumen ini adalah satu-satunya architecture document AIGES yang berlaku dan merupakan kenaikan versi hasil merge konsep AIGES ke architecture v0.3. Pasangan produknya adalah `PRD.md` v0.5. Dokumen konsep, PRD v0.4, architecture v0.3, perbandingan, dan laporan konsolidasi adalah arsip/superseded, bukan source of truth. Penetapan baseline ini menjadikannya acuan teknis untuk implementasi Rust core (dimulai dari headless vertical slice P0-A; Tauri UI ditunda hingga core terbukti berjalan), sementara keputusan terbuka pada Bab 17 tetap dicatat sebagai `OPEN DECISION`.

## Source Inventory dan label keputusan

| Sumber | Versi/tanggal | Status | Peran |
|---|---|---|---|
| Dokumen konsep AIGES | Dibagikan 15 Desember 2026 | Rancangan konseptual | Visi, pipeline, komponen, dan kapabilitas jangka panjang |
| PRD AIGES | v0.4, 14 Desember 2026 | Requirement dan fase P0/P1/P2 | Kontrak produk yang harus didukung arsitektur |
| architecture.md | v0.3 revised draft, 14 Desember 2026 | Proposed Architecture | Batas komponen, process boundary, stack preferensi, dan fase |

Arsip sumber berada di `archive/2026-12-15-pre-consolidation/`. Hash SHA-256 sumber: konsep `c3a43191fb1f108876e7ff0c424e72e46225edcac3831e1738747fa944e184fe`; PRD v0.4 `866fcfbd3ba68ed336f62a87edb62b6f1808d4e3cd16e31d22e159d530b79639`; architecture v0.3 `20be00da64af113ce62d440202c0f9dc5acb916a460e7ad8d36888231c9cd218`.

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
11. News is recorded context, not a P0 signal input; Top Mover ranking is market context, not an entry trigger.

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
       Rust Core Library          Data Recorder process
              |                           |
    +---------+----------+       Historical ingestion
    |         |          |       Interval recording
  Market   Research     Risk     Gap detection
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

The diagram represents logical ownership, not a requirement that every module runs in a separate operating-system process.

### Process boundaries

| Component | Execution model | Responsibility |
| --- | --- | --- |
| Tauri Desktop | Main application process | UI and user interaction |
| Rust Core | In-process library | Domain logic and computation |
| AIGES Worker (P0) | Independent process | Data Recorder only: historical ingestion, interval recording (including calendar, news-metadata, and Top Mover snapshots), and recording continuity without the UI |
| External Provider Adapter | In-process initially | Data-source integration |
| Isolated Plugin | Optional subprocess | Third-party or failure-prone integrations |
| Broker Adapter | Optional isolated module | Future execution integration, outside P0 |

The P0 worker exists for one reason: recording must continue without the desktop window. It is not a Bot Manager. Bot Manager and broader bot orchestration are P1.

### End-to-end conceptual pipeline

```text
Market Data & Data Intelligence
  -> Historical Market Repository + Price Recorder
  -> Research Engine (regime -> structure -> technical/momentum -> context/event -> setup/decision)
  -> Research Signal / ABSTAIN
  -> Risk Guard + Event Gate
  -> SAKSI Shadow Evaluation
  -> Evidence Ledger + Statistical Evaluation
  -> Trade Proposal per provider/account (Deferred Capability)
  -> Execution Order (Deferred Capability)
  -> Outcome Feedback / Strategy Health
```

| Component | Input | Output | Boundary | Phase |
|---|---|---|---|---|
| Data Intelligence | Provider data, calendar, news metadata, Top Mover | Raw/normalized/derived data or quarantine | No signal from unverified data | P0 IDX/context |
| Historical Repository | Historical data, versioned universe, corporate actions/suspensions | Point-in-time-aware research dataset with stated limits | No fabricated availability timestamps | P0-A |
| Price Recorder | Interval feed and session schedule | Recorded prices and explicit gaps | No fabricated gap filling | P0-A |
| Research Engine | Validated data, regime, structure, features, context | Research Signal or ABSTAIN with evidence | No broker order; raw score is not probability | P0-B baseline |
| Risk/Event | Signal, master rules, event class, market condition, cost model | ALLOW/REDUCE/REJECT/HALT and hypothetical sizing | Bots cannot relax master rules | P0 rules/gate; execution controls later |
| SAKSI | Signal, post-signal recorded prices, simulator contract, cost model | Simulated outcome, MFE/MAE, ambiguity/unfilled status | Simulation does not prove live edge | P0-C |
| Evidence/Statistics | Ledger, SAKSI outcomes, locked baseline/windows | Expectancy, uncertainty, degradation, evidence decision | No post-hoc selection without correction | P0-D |
| Worker Management | Jobs, permissions, heartbeat, lifecycle | Coordinated background work | P0 Data Recorder only; Bot Manager P1 | P0 limited/P1 |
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
│   └── worker/           # P0 Data Recorder process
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

1. **Data Intelligence (`crates/data`, `crates/storage`):** ensures data is accurate, available, uniquely identified (`Ticker` ≠ `ISIN`), carries provenance, and fails closed on corruption.
2. **Market Intelligence / Research (`crates/research` + shared `MarketProfile`):** interprets market regime, structure, momentum, market conditions, and candidate setups (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`).
3. **Risk & Event Intelligence (`crates/risk-event`):** two-tier control — Tier 1 Research Risk Screening (`ALLOW`/`REDUCE`/`REJECT`/`HALT`, net TP after costs, capital allocation ≠ margin utilization ≠ max loss) and Tier 2 Portfolio Risk Control (simultaneous positions, exposure, correlation, daily loss soft/hard stop), plus Event Gate (`CLEAR`/`WARNING`/`LOCKOUT`).
4. **SAKSI Intelligence (`crates/saksi-stats`):** tests decision consequences via deterministic conservative simulation (distinguishing simulation policy from real execution, and freezing suspended positions with `stale_mark` while retaining exposure) and statistical evaluation.
5. **Evidence & Decision (`crates/saksi-stats`, `crates/storage`):** produces auditable evidence separating `Technical PASS`, `Simulation Assumption Validity`, and `Statistical PASS` to keep, revise, or reject methodologies.

### Module responsibilities

**Domain** — common identifiers and domain types; asset, instrument, market session, and timestamp contracts; shared errors and validation rules.

**Data** — historical market data access; provider normalization; source identity; historical ingestion; interval recording with explicit gap detection; source and receive timestamps; immutable raw-data references; schema, duplicate, stale, and timestamp validation; invalid-record quarantine; corporate action and suspension state validation. The `data` group also ingests and records the P0 context datasets: the IDX-relevant economic calendar, news metadata (headline, source, timestamps, related instruments), and IDX Top Mover snapshots. Their data sources are not yet selected; no third-party application is assumed to provide usable or licensed access.

**Research** — market context, including IDX Top Mover ranking as context and universe-candidate input; pattern evaluation; candidate signal generation; supporting and opposing evidence; research versioning. Top Mover presence never generates a signal or justifies chasing a price that has already moved; signals still come only from specified patterns. News sentiment/reaction analysis is a later hypothesis evaluated by SAKSI, not a P0 research input. Research does not execute broker orders.

**Risk/Event** — Risk Guard: position sizing, exposure constraints, risk budget, daily loss controls, ABSTAIN and rejection decisions. Event Gate: scheduled event detection consuming the economic calendar (IDX-relevant events in P0; global calendar with the Forex phase), issuer event classification, market shock detection, market-condition assessment, lockout and uncertainty state. Calendar events carry source timestamp, receive timestamp, impact level, and event class; unverifiable timestamps fail closed.

**SAKSI/Statistics** — signal and counterfactual tracking; trade and portfolio simulation; fill and exit reconstruction; evidence ledger; expectancy, confidence intervals, baseline comparison, walk-forward and out-of-sample evaluation, stability and degradation analysis.

**Storage** — SQLite persistence for application state and P0 data; optional Parquet archive for large historical datasets; provider and plugin interface contracts.

---

## 5. Multi-Asset Architecture

AIGES is designed for multiple asset classes. The Research Engine is not duplicated per asset class; it uses a shared research contract with asset-specific market models and provider adapters.

### Initial asset scope

| Asset class | Status |
| --- | --- |
| IDX equities | First proof |
| IHSG (IDX composite index) | Market context and regime input from P0; not a deferred instrument |
| Forex | Later phase |
| Crypto | Deferred |
| Other equities/markets | Extensible |
| Other indices and commodities | Deferred as instruments; index-as-context role is established by IHSG in P0 |

### Asset abstraction

The system must distinguish asset class, instrument identity, exchange or trading venue, trading calendar, session definition, currency denomination, tick size, lot size, price precision, trading restrictions, and cost model.

Asset-specific rules must not be hidden inside generic Research Engine logic. IDX sessions, lot size, corporate actions, and price limits belong to the IDX market model. Forex pip precision, swap, and session rules belong to the Forex market model.

---

## 6. Market Data, Calendar, News, Top Mover, and Recorder Architecture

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

- **Raw** — original source payload or source-preserving representation, provider identity, source timestamp, receive timestamp, original instrument identity, integrity hash.
- **Normalized** — canonical instrument identifiers, standardized timestamps, standardized OHLCV and available quote fields, explicit source and normalization versions.
- **Derived** — indicators, features, market context, pattern measurements, research outputs; each retaining references to source data and processing version.

### Context datasets: calendar, news, Top Mover

Three context features are placed inside the existing six crate groups; no new crate is added:

- **Economic calendar** (`data` ingestion/recording, `risk-event` consumption) — P0 covers only IDX-relevant events: Indonesian macro, Bank Indonesia decisions and communication, United States data that moves the IHSG, and issuer corporate actions/disclosures. Each event records schedule, source timestamp, receive timestamp, impact level, and event class, and feeds Event Gate detection. A global all-country calendar arrives with the Forex phase (P1).
- **News** (`data` recording, `saksi-stats` evidence ledger) — P0 records metadata only: headline, source, source timestamp, receive timestamp, and related instruments, stored as event/shock context in the evidence ledger. News is not a P0 signal input: headlines, third-party sentiment labels, and analyst opinion must not trigger, direct, or modify candidate signals. Sentiment/reaction analysis is a P1 hypothesis that must prove added out-of-sample edge in SAKSI before any use.
- **Top Mover** (`data` snapshot recording, `research` context) — P0 ranks IDX instruments by price change, volume, and liquidity over an explicit window, with timestamped snapshots, as market-condition context and universe-candidate material. It is not an entry trigger and never justifies chasing a moved price. Forex/metals Top Mover follows its asset phase (P1); crypto Top Mover is assessed only if the crypto scope is opened by user decision.

The data sources for all three are **not yet selected**. Provider choice must verify API access, usage/storage licensing, and source-timestamp quality; the third-party application in the user's visual reference is not assumed to offer usable access.

### Storage policy

SQLite is the initial P0 storage choice, covering application state, configuration, job metadata, and initial market data. Parquet is optional for archiving or large historical datasets and is not a required P0 dependency. DuckDB is deferred until analytical query needs are proven by actual data volume or query patterns.

Raw market data must not be silently overwritten by normalization or adjustment. Corporate action-adjusted and unadjusted data must remain distinguishable. A recording failure must produce an explicit gap record; the system must never fabricate market observations to make a dataset appear continuous.

### Data flow and event flow

Data flow is one-directional for evidence: provider payload -> immutable raw record -> validation/quarantine -> normalized canonical data -> derived features/context -> Research Signal -> Risk/Event verdict -> SAKSI outcome -> evidence/statistical evaluation. Derived data retains references to source records and processing versions.

Event flow is append-only. Important events include data gap, quarantine, calendar event detected/classified, market-condition change, signal created/updated/expired/invalidated, Risk verdict, SAKSI fill/unfilled/outcome, worker heartbeat failure, safeguard escalation, and—only in execution phases—proposal, order acknowledgement, fill, rejection, unknown state, and reconciliation mismatch. Events carry identity, schema version, source timestamp, receive timestamp, and evidence reference where applicable. Corrections are new records referencing old records; historical evidence is not rewritten.

**Market Profile (Shared Versioned Context):** each instrument carries versioned, effective-dated (`effective_from`/`effective_to`) specifications — tick size, lot size, trading session, liquidity, volatility, spread, price limit, suspension, and corporate-action metadata. It is shared across Research Engine, Risk Guard, SAKSI, and portfolio accounting; historical simulations must use the profile effective at that historical period, not retroactively apply current specs. It is descriptive metadata and an implementation constraint, not an uncalibrated tradability score.

---

## 7. Research Engine

The Research Engine generates research candidates and explains the evidence behind them. It does not directly execute broker orders.

```text
Validated Market Data
        |
        v
  Market Context (IHSG regime and IDX Top Mover context in P0;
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
- **EventDecision:** `CLEAR`, `WARNING`, `LOCKOUT` (with IDX trading calendar active in P0, macro economic calendar deferred until verified provider availability, and news metadata optional P0 context).
- **CandidateLifecycle (`P1.2`, strictly separate from the 3 decision enums):** tracks candidate progression (`WATCHLIST` → `CANDIDATE` → `CONFIRMED` → `ARMED` → `ACTIVE` → `WEAKENED` → `INVALIDATED`/`EXPIRED`/`CLOSED`).

Unavailable fields are `null` or `not_applicable` with a reason. Synthetic values are prohibited.

### Five-layer research pipeline (Proposed Design)

The concept document proposes five ordered layers: Market Regime, Market Structure, Technical & Momentum, Context & Event, and Setup & Decision. This structure is retained as a proposed internal research pipeline. It does not replace specified pattern hypotheses and does not permit indicator voting. Technical indicators produce features/evidence for a versioned hypothesis; correlated indicators are not independent votes. Context/event inputs remain phase-bound: P0 news is metadata context only, Top Mover is market context/universe candidate material, and sentiment/reaction analysis is a P1 hypothesis.

### Signal lifecycle boundary

PRD status remains binding. P0 decision types are executable candidate, `ABSTAIN_WITH_CANDIDATE`, and `ABSTAIN_NO_SETUP`. The P1 living-signal lifecycle is watching, armed, triggered, active, weakened, invalidated, expired, abstain, blocked, quarantined, and closed. Concept terms `CANDIDATE`, `QUALIFIED`, `ACTIVE`, `TRIGGERED`, `EXPIRED`, `INVALIDATED`, `CANCELLED`, and `CLOSED` require an explicit mapping before implementation; `QUALIFIED` and `CANCELLED` are Open Decisions. Simulation-closed and position-closed must be distinct states. Every signal carries `valid_until`, invalidation condition, method/strategy version, and evidence snapshot.

---

## 8. SAKSI — Simulation and Evidence System

SAKSI is a first-class module, not merely a reporting dashboard. It evaluates all relevant research outputs, including eligible counterfactual signals.

Responsibilities: signal lifecycle tracking; entry and exit simulation; spread, commission, tax, and slippage; gap and ambiguous candle handling; suspension handling; corporate action handling; position and portfolio state; realized and unrealized PnL; MFE and MAE; evidence ledger; independent reconstruction.

### Portfolio simulation

SAKSI must support simultaneous simulated positions when evaluating portfolio-level risk rules. It must define available capital, position overlap, aggregate exposure, floating PnL, realized PnL, daily loss, deterministic decision ordering, position sizing, and rejected and unfilled orders. Individual signal simulation alone is insufficient to validate portfolio-level risk controls. No portfolio optimizer is required.

### Evidence integrity

Every result retains the original signal reference, immutable market-data reference, simulator version, cost-model version, configuration version, fill and exit events, final result, and reconstruction status. A result must be independently reproducible from its recorded inputs and versioned rules.

### Pass boundaries

Technical PASS, Simulation Assumption Validity, and Statistical PASS are separate. Technical PASS proves data, simulator, ledger, and calculations run correctly. Simulation Assumption Validity proves fill, latency, cost, data-resolution, gap, suspension, corporate-action, and ambiguity assumptions are explicit, versioned, conservative, and sensitivity-tested. Statistical PASS evaluates whether evidence of edge is sufficiently strong and stable after costs. None of the three guarantees live-market profit.

**Proposed Design:** Signal Intelligence Scorecard is an evidence view over SAKSI/statistics, always showing sample count, period, engine version, costs, ambiguity/unfilled rates, and uncertainty. Strategy Health Monitor states (`HEALTHY`, `DEGRADING`, `SUSPENDED`, `REVALIDATION_REQUIRED`) are proposed P1 operational states bound to drift, quarantine, and promotion contracts.

---

## 9. Worker, Bots, and Automation

Three responsibilities must not be conflated:

- **Worker** — the process that manages background work.
- **Bot** — a mechanism for running work automatically.
- **Plugin** — a mechanism for adding capability or integration.

### P0 worker scope

In P0 the independent worker process has one job: the Data Recorder. It performs historical ingestion and interval recording — including scheduled recording of economic-calendar events, news metadata, and Top Mover snapshots as part of data recording — tracks recording health, detects missing intervals and gaps, and reports provider failures, continuing while the Tauri window is closed. Recording these context datasets does not make the worker a Bot Manager. It exposes controlled start, stop, pause, and status operations.

The worker must not silently execute broker orders merely because a research job has completed.

### Later phases

Bot Manager, Research Bot orchestration, and broader job scheduling are P1 (`P1.4`). Research Worker execution is **event-driven with scheduler and frequency rate limits** (intensity follows sessions, volatility, regime shifts, and events rather than unconstrained constant heavy computation). A Trading Bot (account management, order placement, position monitoring, broker reconciliation) is a future module outside the initial IDX proof. The UI is a controller and monitor, not the owner of background execution.

### Concept worker mapping

| Concept role | Consolidated architecture | Phase/boundary |
|---|---|---|
| Research Worker | Simple research process, later Bot Research | P0 process/P1 bot; no order path |
| Explore Worker | Data ingestion, calendar/news metadata, Top Mover, Event Gate context | Proposed P1 role; Research must not depend excessively on it |
| Executor Worker | Trading Worker plus provider/broker adapter | Execution phase only; receives authorized Trade Proposal |
| Master Risk Controller | Master rules + Risk Guard + Event Gate | Not an analyst bot; Leader authority remains Open Decision |

Every worker/bot in its phase has job identity, instrument scope, schedule/timeframe, rules version, resource limits, heartbeat/health, auditable output, failure history, and explicit permissions. A Forex worker does not automatically gain equity or crypto scope.

---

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

Tauri 2 provides the cross-platform application shell: workspace UI, research dashboards, market-data monitoring, economic-calendar, news-metadata, and Top Mover context views, job and recording monitoring, configuration, evidence inspection, SAKSI reports, and manual operational controls. Context views display recorded data; they do not create signals or orders.

It must not own market-data recording lifecycle, research job lifecycle, simulation execution lifecycle, or broker execution lifecycle. Those belong to Rust Core and the worker.

Frontend communication uses explicit Tauri commands and event contracts. The frontend must not directly modify analytical datasets or bypass core validation. Long-running tasks return job identifiers and progress events rather than blocking UI requests. The frontend framework (React + TypeScript is the current candidate) is not final.

---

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

### Risk control boundaries

Master Rules sit above Asset/Account Rules, which sit above Bot Rules. Bots may tighten limits but cannot relax master rules. Allocation cap, trade risk cap, and portfolio/daily loss cap are distinct. Position size is derived from risk budget and invalidation distance including provider costs, rounded down to provider lot rules; if minimum size exceeds the risk budget, the proposal is rejected and the budget is not raised automatically. `planned_risk`, `stressed_risk`, and `actual_simulated_risk` remain separate because gaps can make actual loss exceed planned risk. Portfolio simulation minimum is P0-C; cross-account/provider Portfolio Risk Aggregator is a Deferred Capability for multi-account phases.

Entry models market, limit, stop, stop-limit, and conditional are retained as long-term capabilities. The P0 SAKSI contract remains one hypothetical limit order active until expiry; other entry models are later versioned hypotheses/variants subject to multiple-testing protection.

### Provider and account boundaries

Providers are not assumed equivalent. Each provider/account contract must state instrument identity, session, tick/lot rules, spread, commission, tax/swap, minimum size, margin, order types, latency, acknowledgement semantics, fill semantics, and reconciliation capability. A Research Signal may produce different Trade Proposals or rejections per provider/account. Provider adapters require contract tests before use. MT5, if selected later, remains dependent on the MT5 terminal and EA; on Linux it runs through Wine, not as a native Linux build, and must not be exposed directly to the public internet.

### Error handling, observability, and recovery

Fail-closed is the default for stale data, unverifiable timestamps, unknown account/order state, reconciliation mismatch, missing heartbeat, and provider failure. Recording failures create explicit gaps. Structured logs, metrics, job health, safeguard alerts, and evidence references must allow an operator to reconstruct what happened. Recovery reads the journal/ledger, reconciles account and position state where applicable, and only then permits new work. Unknown order state triggers reconciliation, not blind retry. UI failure must not stop P0 recording or corrupt evidence.

---

## 13. Development and Delivery Phases

Operational execution sequencing and per-phase entry/exit gates derived from `PRD.md` and this document live in [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) and [`roadmap/milestones/`](roadmap/milestones/).

### P0 — IDX Research Proof

Build only the minimum required to prove the research pipeline:

1. Market data ingestion and validation, with IHSG as market context/regime input, the IDX-relevant economic calendar as the Event Gate detection source, news metadata recorded as ledger context (not a signal input), and IDX Top Mover snapshots as market context (not an entry trigger).
2. Data Recorder in the independent worker process, with integrity and gap tracking.
3. IDX market model.
4. Research Engine.
5. Risk Guard and Event Gate.
6. SAKSI signal and portfolio simulation.
7. Statistical evaluation.
8. Technical PASS and Statistical PASS.

No live broker execution. No Bot Manager. No general-purpose plugin marketplace. No multi-user server infrastructure. SQLite storage; Parquet optional; DuckDB deferred.

### P1 — Capability Expansion

- Forex market model, including the global economic calendar and Forex/metals Top Mover context.
- News sentiment/reaction hypotheses, evaluated by SAKSI before any signal use.
- Additional data providers.
- Bot Manager and Research Bot improvements.
- Calibration Lab.
- More advanced portfolio and strategy evaluation.
- Additional asset classes where justified.
- Analytical database adoption if proven necessary.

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
| ADR-001 | Rust for domain core | Preferred |
| ADR-002 | Tauri 2 for desktop | Preferred |
| ADR-003 | Modular monolith for core, starting with six crate groups | Recommended |
| ADR-004 | Independent worker process in P0 for Data Recorder only | Recommended |
| ADR-005 | SQLite as initial P0 storage | Preferred |
| ADR-006 | DuckDB deferred until analytical need is proven | Deferred |
| ADR-007 | Parquet optional for archive/large data, not a P0 dependency | Optional |
| ADR-008 | In-process trusted core modules | Recommended |
| ADR-009 | Subprocess only for isolated external plugins | Conditional |
| ADR-010 | IDX equities as first research proof; IHSG as P0 market context | Established |
| ADR-011 | Bot Manager in P1, not P0 | Established |
| ADR-012 | React + TypeScript as frontend candidate | Not final |
| ADR-013 | Broker execution excluded from P0 | Established |
| ADR-014 | IDX-relevant economic calendar in P0 as Event Gate detection source; global calendar in P1 | Established |
| ADR-015 | News metadata as P0 ledger context, not a signal input; sentiment/reaction as P1 SAKSI-tested hypothesis | Established |
| ADR-016 | IDX Top Mover as P0 market context/universe candidate, never an entry trigger; other assets follow their phase | Established |
| ADR-017 | Calendar, news, and Top Mover data sources not yet selected; access, licensing, and timestamp quality to be verified | Open |

---

## 15. Non-Goals

The initial architecture does not require microservices, Kubernetes, distributed event streaming, a general-purpose plugin marketplace, cloud-hosted multi-user architecture, broker execution, an AI copilot, a P0 sentiment engine, a complex strategy optimizer, or dynamic module loading for every core feature. These may be considered later when actual requirements justify them.

---

## 16. Dependency and Interaction Rules

- `domain` defines shared contracts and does not depend on UI, provider, or storage implementations.
- `data` depends on domain contracts and provider interfaces; it does not generate signals.
- `research` depends on validated data and domain contracts; it does not depend on broker execution.
- `risk-event` depends on domain, market condition, event, account/proposal contracts where phase-appropriate; it can veto research output.
- `saksi-stats` depends on signal, recorded-price, simulator, cost-model, and ledger contracts; it does not alter historical signals.
- `storage` implements persistence interfaces; domain logic does not depend on SQLite-specific behavior.
- Tauri UI depends on core commands/events; core and worker do not depend on UI lifecycle.
- Provider/broker adapters depend on explicit provider contracts; Research Signal does not depend on a provider account.
- Explore/context functions may enrich research context within phase limits, but Research must remain operable from available validated data if Explore is unavailable.

## 17. Consolidation Conflicts and Open Decisions

| Difference | Classification | Consolidated handling |
|---|---|---|
| Broad concept vision vs narrow P0 IDX proof | Vision vs phase | Vision retained as Deferred Capability; P0 unchanged |
| Research/Explore/Executor vs Leader/Research/Trading/Data Recorder | Proposed Design vs phase boundary | Mapped in Section 9; Explore not yet official, Executor not P0 |
| Concept lifecycle vs PRD lifecycle | Real terminology conflict | PRD status binding; `QUALIFIED`/`CANCELLED` mapping is Open Decision |
| Multiple entry models vs P0 limit-only simulator | Deferred Capability vs Implementation Constraint | Other models are later hypotheses/variants |
| Illustrative allocation/risk numbers vs unapproved master rules | Example vs Open Decision | No concept number becomes a rule |
| News/explore context vs P0 news-metadata boundary | Potential input-boundary conflict | News is not a P0 signal input; sentiment is P1 hypothesis |
| Six workspace areas vs frontend not final | Proposed Design | Candidate information architecture only |
| Master Risk Controller vs Risk Guard/master rules/Leader | Terminology and authority difference | Master rules + Risk Guard + Event Gate binding (`RULES.md` forbids bots from relaxing master rules); Leader coordination boundary remains Open Decision |
| Crypto in concept vs PRD non-goal | Current scope conflict | Crypto remains out of scope until user decision changes it |
| Tauri 2 Desktop + dual-process IPC vs headless P0 core | Implementation sequencing open decision | `ADR-002`/`ADR-004` retained as proposed architecture; whether P0 starts headless before desktop UI/IPC is an Open Decision |
| Tauri 2 Desktop vs mobile responsive UI (`design.md` Bab 8) | Delivery-topology open decision | Mobile responsive visual contract preserved in `design.md`; delivery topology (desktop vs mobile/web companion) is an Open Decision |
| SAKSI limit-fill proof vs OHLCV resolution (`PRD 7.3.1 #2`) | Simulation assumption gap | Conservative non-optimistic principle binding; resolution-aware OHLCV fill model & sensitivity bounds are Open Decision pending data-source verification |
| News Metadata as P0 Technical PASS gate (`FR-DATA-09`, `ADR-015/017`) | Phase-gate open decision | P0 boundary retained until P0-A provider evidence is collected; potential deferral to P0-optional/P1 is an Open Decision |

Open Decisions include final lifecycle mapping, whether Explore Worker becomes an official P1 role, Trade Proposal/Execution Order contract details, Strategy Health thresholds, Scorecard/workspace final form, entry-model variants, OHLCV fill-assumption model, data providers (8 live BEI samples inspected; BEI/TICMI written confirmation on individual licensing, backfill depth, and delisted retention remains `EXTERNAL CONFIRMATION REQUIRED`), News Metadata P0 gate status, desktop vs mobile delivery topology, master-rule numbers, statistical/promotion thresholds, frontend framework, and Leader coordination authority within Risk Guard limits. (Implementation sequencing for P0 is established by user direction: headless Rust Core vertical slice first, Tauri 2 desktop shell deferred until core proves working.)

## 18. Final Architecture Principle

AIGES must remain a research-first system.

Rust Core owns the domain logic. The worker owns background recording in P0 and broader background execution later. Tauri 2 owns the desktop experience. SAKSI owns simulation and evidence reconstruction. Plugins provide replaceable external capabilities. Broker execution remains an isolated future capability.

The architecture must prioritize reproducible market data, deterministic research evaluation, evidence integrity, and controlled expansion over premature infrastructure complexity.

---

**Status reminder:** **SOURCE OF TRUTH — BASELINE v0.4 (OPEN DECISIONS PRESERVED)**. This is the only current AIGES architecture document. Baseline status does not mark P0-A or any downstream gate as `PASS`.
