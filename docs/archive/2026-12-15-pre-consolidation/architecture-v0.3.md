# AIGES — System Architecture

**Document:** `architecture.md`
**Status:** Proposed Architecture
**Version:** 0.3 (revised draft)
**Date:** 14 December 2026

> This document is a design proposal, not a final baseline and not an instruction to write code. The user approved this document on 14 December 2026; approval is recorded here without changing its status to a final baseline. Consistency with the AIGES PRD has not been checked in this document; a separate consistency check is required before this architecture is treated as aligned with any PRD version.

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

ABSTAIN distinguishes two cases:

- `ABSTAIN_WITH_CANDIDATE` — a candidate exists but is rejected by Risk Guard, Event Gate, or lockout; it is evaluated counterfactually with the candidate parameters.
- `ABSTAIN_NO_SETUP` — no valid research setup exists; it is recorded as an abstention without a trade candidate and must not be forced to contain fabricated entry or exit parameters.

Unavailable fields are `null` or `not_applicable` with a reason. Synthetic values are prohibited.

---

## 8. SAKSI — Simulation and Evidence System

SAKSI is a first-class module, not merely a reporting dashboard. It evaluates all relevant research outputs, including eligible counterfactual signals.

Responsibilities: signal lifecycle tracking; entry and exit simulation; spread, commission, tax, and slippage; gap and ambiguous candle handling; suspension handling; corporate action handling; position and portfolio state; realized and unrealized PnL; MFE and MAE; evidence ledger; independent reconstruction.

### Portfolio simulation

SAKSI must support simultaneous simulated positions when evaluating portfolio-level risk rules. It must define available capital, position overlap, aggregate exposure, floating PnL, realized PnL, daily loss, deterministic decision ordering, position sizing, and rejected and unfilled orders. Individual signal simulation alone is insufficient to validate portfolio-level risk controls. No portfolio optimizer is required.

### Evidence integrity

Every result retains the original signal reference, immutable market-data reference, simulator version, cost-model version, configuration version, fill and exit events, final result, and reconstruction status. A result must be independently reproducible from its recorded inputs and versioned rules.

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

Bot Manager, Research Bot orchestration, and broader job scheduling are P1. A Trading Bot (account management, order placement, position monitoring, broker reconciliation) is a future module outside the initial IDX proof. The UI is a controller and monitor, not the owner of background execution.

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

---

## 13. Development and Delivery Phases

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

## 16. Final Architecture Principle

AIGES must remain a research-first system.

Rust Core owns the domain logic. The worker owns background recording in P0 and broader background execution later. Tauri 2 owns the desktop experience. SAKSI owns simulation and evidence reconstruction. Plugins provide replaceable external capabilities. Broker execution remains an isolated future capability.

The architecture must prioritize reproducible market data, deterministic research evaluation, evidence integrity, and controlled expansion over premature infrastructure complexity.

---

**Status reminder:** Proposed Architecture, approved by the user as a document on 14 December 2026 without becoming a final baseline. This document has not been checked for consistency against the AIGES PRD, and it does not authorize coding or project file changes.
