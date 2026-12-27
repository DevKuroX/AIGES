# AIGES — Architecture

## Kontrol Dokumen

| Atribut | Nilai |
|---|---|
| Dokumen | System Architecture |
| Versi | 0.20 |
| Status | **Baseline dokumen v2 + keputusan owner 20 Des 2026 (`ADR-035` desktop Windows ACCEPTED, `TO-06` interim) + keputusan owner K-1..K-6 (batas kepercayaan kredensial MT5, profil koneksi, Android client, MCP allowlist).** v0.13 terkunci di baseline v1; v0.14 menurunkan PRD v0.14; v0.15 menurunkan PRD v0.15 (penyelarasan 20 Des 2026: 16 FR baru, state `WARM_UP`, lihat Bab 16a) dan dikunci sebagai baseline v2 ([`RULES.md`](RULES.md) Bab 9). v0.16 mencatat penerimaan parsial `ADR-035` (desktop Windows) dan lokasi interim `TO-06`. v0.18 menambah ADR-039 (order manual, K-21, K-23) dan acuan UI K-20. v0.19 menyesuaikan ADR-015 dengan K-43. v0.20 menambah ADR-040 dan Bab 8.5: definisi, field, algoritma, dan versi Full Database Digest serta Market Data Digest (K-44). ADR berstatus `ACCEPTED` mengikat; ADR berstatus `PROPOSED` (ADR-029, ADR-035 headless/`TO-02`, ADR-036) adalah gerbang fase dan menunggu keputusan owner |
| Tanggal | 26 Desember 2026 |
| Mengikuti | [`PRD.md`](PRD.md) v0.21 |
| Diturunkan ke | [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md), [`roadmap/milestones/`](roadmap/milestones/), [`design.md`](design.md) |

### Porsi dokumen

Dokumen ini menjawab **bagaimana** sistem dibangun: topologi, modul dan crate, kontrak teknis, runtime, penyimpanan, adapter, keamanan teknis, tech stack, dan keputusan arsitektur (ADR).

Dokumen ini **tidak** berisi requirement, scope, fase, atau kriteria penerimaan. Semua itu ada di PRD dan dirujuk dengan ID (`FR-*`, `NFR-*`, `SAKSI-C*`, `TP-*`, `OD-*`). Bila ada konflik, PRD yang berlaku dan dokumen ini disesuaikan. Status implementasi dan urutan kerja ada di ROADMAP. Kesenjangan antara kode saat ini dan arsitektur ini dicatat di [`dev-notes/2026-12-18-codebase-audit.md`](dev-notes/2026-12-18-codebase-audit.md).

---

## Daftar Isi

1. [Prinsip Arsitektur](#1-prinsip-arsitektur)
2. [Konteks Sistem dan Topologi](#2-konteks-sistem-dan-topologi)
3. [Pemetaan Pipeline ke Modul](#3-pemetaan-pipeline-ke-modul)
4. [Struktur Workspace dan Kepemilikan](#4-struktur-workspace-dan-kepemilikan)
5. [Runtime Engine](#5-runtime-engine)
6. [Engine API dan Client](#6-engine-api-dan-client)
7. [Kontrak Data Teknis](#7-kontrak-data-teknis)
8. [Penyimpanan](#8-penyimpanan)
9. [Research Engine dan Strategy Interface](#9-research-engine-dan-strategy-interface)
10. [Risk Engine dan Event Gate](#10-risk-engine-dan-event-gate)
11. [SAKSI dan Evaluasi Statistik](#11-saksi-dan-evaluasi-statistik)
12. [Adapter Provider dan Eksekusi](#12-adapter-provider-dan-eksekusi)
13. [Lisensi, Distribusi, dan Update](#13-lisensi-distribusi-dan-update)
14. [Keamanan dan Keandalan](#14-keamanan-dan-keandalan)
15. [Tech Stack](#15-tech-stack)
16. [Architectural Decision Records](#16-architectural-decision-records)
17. [Keputusan Teknis Terbuka](#17-keputusan-teknis-terbuka)

---

## 1. Prinsip Arsitektur

1. **Core murni dan deterministik.** Logika Research, Risk, Event, dan SAKSI adalah fungsi murni atas input berversi: tanpa I/O, tanpa jam dinding, tanpa state global. Input yang sama menghasilkan output yang sama (ADR-030).
2. **I/O hanya di lapisan luar.** Jaringan, file, database, dan jadwal berada di adapter dan di engine host, bukan di crate logika.
3. **Engine independen dari UI.** Engine berjalan sebagai proses headless; UI hanyalah client (ADR-028).
4. **Satu jalur keputusan.** Semua jalan menuju order melewati Event Gate dan Risk Engine; tidak ada jalur pintas dari UI, bot, atau AI/MCP.
5. **Kontrak eksplisit dan berversi** antar-crate, antara engine dan client, serta antara engine dan provider.
6. **Konfigurasi adalah data berversi.** Master rules, model biaya, dan Market Profile dibaca dari konfigurasi berversi yang di-hash, bukan konstanta di kode (ADR-032).
7. **Tidak mengarang data.** Ketiadaan observasi direpresentasikan secara eksplisit (`null`/`not_applicable` beralasan, status kualitas data), bukan diisi nilai default.
8. **Modular monolith.** Crate dipecah hanya bila batas kepemilikan atau pengujian membuktikan kebutuhannya; tidak ada microservice (ADR-003).
9. **Tambah kemampuan tanpa menulis ulang core.** Kelas pasar, provider, dan strategi baru masuk lewat profile, adapter, dan strategy interface, bukan lewat perubahan logika inti.

---

## 2. Konteks Sistem dan Topologi

```text
 Perangkat/server milik pengguna                            Pihak luar
┌──────────────────────────────────────────────┐
│  AIGES Engine (daemon headless, 24/7)          │   ┌──────────────────────────┐
│  ├─ Job runner + scheduler + Manager          │──▶│ Provider data            │
│  ├─ Data adapters + Price Recorder            │   │ (Dukascopy, venue, dst.) │
│  ├─ Research / Risk-Event / SAKSI (core)      │   └──────────────────────────┘
│  ├─ Execution adapters (P2)                   │   ┌──────────────────────────┐
│  ├─ Storage (SQLite) + Evidence Ledger        │──▶│ Broker: Exness Trader API│
│  ├─ Credential store OS (API key broker)      │   │ MT4/MT5 bridge (nanti)   │
│  └─ Engine API (loopback default; TLS remote) │   └──────────────────────────┘
└───────────────▲──────────────────────────────┘   ┌──────────────────────────┐
                │ Engine API berversi              │ Server lisensi AIGES     │
     ┌──────────┴──────────┐                        │ (VPS): auth + lisensi    │
     │ UI client Tauri 2   │  validasi lisensi ───▶ │ tanpa kredensial broker  │
     │ Windows/Linux/      │                        └──────────────────────────┘
     │ Android             │
     └─────────────────────┘
```

| Komponen | Lokasi | Tanggung jawab | Requirement |
|---|---|---|---|
| Engine | Desktop pengguna (Windows/Linux) sebagai service OS, atau server milik pengguna | Semua kerja research, recording, SAKSI, job, dan (P2) eksekusi | `FR-PLAT-01`, `FR-PLAT-03` |
| UI client | Windows, Linux, Android | Presentasi, interaksi, approval; tidak memegang logika keputusan | `FR-PLAT-02`, `FR-PLAT-03`, `FR-BOT-11` |
| Server lisensi | VPS AIGES | Autentikasi pengguna, validasi lisensi, cap waktu bertanda tangan (P2) | `FR-PLAT-04`, `FR-SAKSI-16` |
| Provider/broker | Pihak luar | Data pasar, eksekusi order | `FR-BOT-17`, `FR-BOT-22` |

**Batas kepercayaan.** Kredensial yang dibutuhkan engine berulang kali (mis. key penandatanganan Exness) hanya ada di engine, di credential store OS (ADR-035). Kredensial login terminal MT5 tidak disimpan AIGES: diteruskan satu arah lewat Engine API ke bridge untuk login, lalu disimpan oleh terminal MT5 milik pengguna (`FR-BOT-28`). UI tidak pernah menyimpan atau membaca balik kredensial broker. Server lisensi tidak pernah menerima kredensial broker maupun data trading.

---

## 3. Pemetaan Pipeline ke Modul

Pipeline kanonis didefinisikan di PRD Bab 7.1. Tabel ini memetakan setiap tahap ke pemilik implementasi dan tipe kontraknya; tidak ada pipeline kedua.

| Tahap pipeline (PRD 7.1) | Pemilik | Tipe kontrak (di `domain`) |
|---|---|---|
| Registry instrumen/listing/venue + Market Profile | `domain` (tipe), `data` (ingest), `storage` (persist) | `CanonicalInstrument`, `Listing`, `MarketProfile` |
| Data provider / Price Recorder | `data` | `Observation`, `CapabilityDeclaration` |
| Raw → validasi/karantina → normalized → derived | `data` (logika), `storage` (lapisan) | `RawRecord`, `NormalizedObservation`, `DerivedSeries`, `QuarantineRecord` |
| Availability + kualitas data | `data` (penilaian), `risk-event` (Market Clock) | `Availability`, `DataQuality` |
| Market Discovery | `research` | `DiscoverySnapshot`, `PriorityEntry` |
| Research Report | `research` | `ResearchReport` |
| ResearchDecision | `research` | `ResearchOutput` (`ResearchDecision`) |
| EventDecision + RiskDecision | `risk-event` | `EventAssessment`, `RiskAssessment` |
| Trade Proposal hipotetis | `risk-event` | `TradeProposal` (mode hipotetis), `SignalCard` |
| SAKSI + Evidence Ledger | `saksi-stats` (simulasi), `storage` (ledger) | `SaksiTradeResult`, `LedgerEntry` |
| Evaluasi statistik dan promosi | `saksi-stats` | `StatisticalReport`, `TrialRecord` |
| Trade Proposal per akun, Execution Order, rekonsiliasi | `risk-event` (proposal), `execution` (order) | `TradeProposal`, `ExecutionOrder`, `ReconciliationRecord` |

Engine host (`apps/worker`) mengoordinasikan job di sepanjang pipeline tetapi tidak menghasilkan keputusan di tahap mana pun.

---

## 4. Struktur Workspace dan Kepemilikan

### 4.1 Struktur

```text
aiges/
├── crates/
│   ├── domain/        # tipe dan kontrak bersama; tanpa I/O
│   ├── data/          # adapter data, normalisasi, validasi, karantina, Price Recorder
│   ├── research/      # Discovery, strategy interface/registry, Research Report, ResearchDecision
│   ├── risk-event/    # Market Clock, Event Gate, Risk Engine, Trade Proposal, Signal Card
│   ├── saksi-stats/   # simulator SAKSI, metrik, evaluasi statistik, trial registry
│   ├── storage/       # SQLite, migrasi, repositori, Evidence Ledger, job state
│   ├── api/           # [P1] skema Engine API berversi, dipakai engine dan client
│   └── execution/     # [P2] adapter eksekusi, state machine order, rekonsiliasi
├── apps/
│   ├── worker/        # engine host (daemon): composition root, job runner, scheduler, Engine API server
│   └── desktop/       # [P1] client Tauri 2 untuk Windows, Linux, Android
├── docs/
└── research/          # skrip dan ringkasan riset (tanpa data mentah provider)
```

Item bertanda `[P1]`/`[P2]` belum ada di kode dan dibuat pada fasenya. Nama `apps/worker` dipertahankan untuk engine host agar tidak ada perubahan nama yang tidak perlu.

### 4.2 Kepemilikan (ADR-023)

| Pemilik | Memiliki | Tidak boleh |
|---|---|---|
| `domain` | Identitas kanonis/listing, observasi dan semantik harga, Market Profile, timestamp, availability/kualitas data, objek keputusan Research/Risk/Event, Trade Proposal, kontrak job/report, error bersama | Berisi algoritma bisnis atau I/O |
| `data` | Adapter data provider beserta capability declaration, ingest, normalisasi, validasi, karantina, provenance, Price Recorder | Menentukan prioritas riset, sinyal, atau risiko; mengisi observasi yang tidak tersedia |
| `research` | Market Discovery, strategy interface dan registry, Research Report, ResearchDecision, router (P1) | Menjadwalkan job, menghitung risiko portofolio, menyimpan evidence final, mengirim order |
| `risk-event` | Market Clock, Event Gate, Risk Engine Tier 1 dan Tier 2, sizing, Trade Proposal, Signal Card | Mengubah kesimpulan Research; mengirim order |
| `saksi-stats` | Simulasi, outcome, counterfactual, MFE/MAE, expectancy, statistik, trial registry | Mengambil data pasar; mengubah sinyal historis |
| `storage` | Persistensi lapisan data, riwayat koreksi, Evidence Ledger, job state, migrasi | Menentukan makna keputusan; menimpa raw atau evidence |
| `api` (P1) | Tipe request/response/event Engine API dan versinya | Berisi logika keputusan |
| `execution` (P2) | Adapter eksekusi, state machine order, idempotency, rekonsiliasi | Membuat keputusan trading; menerima order tanpa token Risk |
| `apps/worker` | Composition root, job runner, scheduler, Bot Engine Manager, Engine API server, lisensi client (P2) | Mengubah ResearchSignal atau keputusan Event/Risk |
| `apps/desktop` (P1) | Presentasi, interaksi, approval, dan order manual lewat Engine API (`FR-BOT-29`) | Mengakses database atau logika internal; mengirim order tanpa lewat Engine API |

### 4.3 Aturan dependensi

- `domain` tidak bergantung pada crate AIGES lain, UI, provider, atau storage.
- `data`, `research`, `risk-event`, `saksi-stats`, `storage` hanya bergantung pada `domain` (dan pustaka pihak ketiga). Tidak ada dependensi antar-crate service tersebut; hasil satu tahap diteruskan ke tahap lain oleh engine host.
- `research`, `risk-event`, dan `saksi-stats` tidak bergantung pada Tokio, jaringan, file, atau jam sistem (ADR-030).
- `execution` bergantung pada `domain`; adapter eksekusi hanya menerima `ExecutionOrder` yang membawa token Risk valid.
- `apps/worker` adalah satu-satunya tempat semua crate dirakit.
- `apps/desktop` hanya bergantung pada `api`.

---

## 5. Runtime Engine

### 5.1 Model proses

Engine adalah satu proses daemon (`apps/worker`) yang berjalan sebagai service OS: systemd di Linux, Windows Service di Windows. Menutup UI tidak memengaruhi engine (`FR-PLAT-01`). Satu instance per data directory dijamin dengan lock file; instance kedua menolak berjalan.

Selain mode daemon, binary yang sama menyediakan subcommand CLI untuk pekerjaan satu kali (ingest, replay, laporan). CLI memakai job runner yang sama agar perilakunya identik.

### 5.2 Job runner dan Bot Engine Manager

Bot Engine Manager di P0 adalah fondasi job di dalam engine host, bukan proses atau crate terpisah (ADR-023). Peran bot per-job (research per pasar, explore, executor) adalah **jenis job** dengan izin dan cakupan masing-masing (`FR-BOT-01`, `FR-BOT-04`).

**Kontrak job** (tipe di `domain`, state di `storage`, eksekusi di `apps/worker`; `FR-BOT-05`, ADR-024):

| Field | Isi |
|---|---|
| Identitas | `job_id`, `job_type`, versi kontrak |
| Cakupan | Pasar/instrumen/tim/peran, alasan prioritas, peminta |
| Input | Referensi input beserta versinya, `idempotency_key`, hash payload |
| Waktu | `created_at`, `scheduled_at`, `started_at`, `finished_at`, deadline, timeout |
| Eksekusi | Jumlah attempt, heartbeat terakhir, status: `QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED`, `TIMED_OUT` |
| Hasil | Referensi hasil atau kelas error |

Aturan: key dan payload sama mengembalikan job yang ada; key sama dengan payload berbeda ditolak; retry hanya untuk kegagalan transien, terbatas, dan dicatat sebagai attempt baru di `job_id` yang sama; pembatalan kooperatif; hasil yang terlambat tidak mengubah status terminal.

**Kontrak report:** `report_id`, `job_id`, producer, versi skema, cakupan, `generated_at`, `decision_time`, temuan, bukti pendukung, bukti penentang, keterbatasan, referensi sumber/evidence, dan `supersedes` bila menggantikan report lama. Engine host mencatat report tanpa mengubah isinya.

**Worker, layanan bersama, controller (PRD Bab 7.4).** Worker (Discovery, Research, Executor P2) adalah jenis job dengan kontrak input/output yang sama, baik dipanggil controller maupun langsung oleh pengguna lewat Engine API (`FR-BOT-02`). Controller hanya mengatur urutan, retry, timeout, pembatalan, dan status. Layanan bersama bukan job yang dapat dilewati:

| Layanan | Cara kerja |
|---|---|
| Event Gate, Risk Engine | Dipanggil sinkron di jalur menuju Trade Proposal dan eksekusi |
| SAKSI | Asinkron: job SAKSI dibuat sesudah sinyal terbit dan tidak memblokir Research |
| Recorder | Berjalan terus di lapisan I/O, terpisah dari alur keputusan |

**Provenance hasil worker.** Kontrak job dan report mencatat pemanggil (controller dan modenya, atau pengguna), konfigurasi, versi strategi/engine/Market Profile, versi dan sumber data, serta versi Scope Configuration. Scope Configuration adalah dokumen konfigurasi berversi tersendiri (ADR-032), terpisah dari rules.

**Penjadwalan.** Scheduler memilih jenis job berdasarkan availability pasar/venue dari Market Clock: pasar buka → recording dan research peluang; pasar tutup → evaluasi historis, review kalender/berita, persiapan sesi; reopen → pemeriksaan gap/spread/data sebelum research dilanjutkan. Kebijakan sumber daya rinci adalah `OD-19`.

### 5.3 Concurrency (ADR-030)

- Lapisan I/O (adapter, recorder, Engine API, scheduler) memakai Tokio.
- Job yang memanggil core (Research, Risk, SAKSI) menjalankannya sebagai fungsi sinkron di thread pool terpisah (`spawn_blocking` atau setara), sehingga core tetap deterministik dan dapat diuji tanpa runtime async.
- Satu writer database per engine (ADR-037). Pembaca boleh banyak.

### 5.4 Waktu

Engine memakai satu sumber jam (`Clock`) yang dapat diinjeksi. Core tidak pernah membaca jam sistem; `decision_time` selalu menjadi input. Ini memungkinkan replay dan golden test identik.

---

## 6. Engine API dan Client

### 6.1 Engine API (ADR-028, ADR-029)

UI berkomunikasi dengan engine hanya lewat satu Engine API berversi (`FR-PLAT-02`). Usulan transport (ADR-029, `PROPOSED`):

| Aspek | Usulan |
|---|---|
| Transport | HTTP/JSON untuk command dan query; WebSocket untuk event stream |
| Bind default | `127.0.0.1` saja |
| Akses jarak jauh | Hanya bila diaktifkan pengguna: TLS wajib dan token akses per perangkat; client Android dipasangkan lewat kode pairing. Client memakai profil koneksi (`FR-PLAT-06`) dengan jalur loopback, LAN/Tailscale, VPS via Tailscale (utama), atau VPS via domain publik di belakang reverse proxy TLS; engine tidak membuka Engine API langsung ke internet publik. MCP bukan jalur UI↔engine |
| Versi | Prefix versi di path (`/v1/...`); perubahan breaking menaikkan versi mayor; engine melayani versi lama selama masa transisi |
| Skema | Didefinisikan di crate `api`; client dan server memakai tipe yang sama |

Kategori endpoint:

| Kategori | Contoh | Catatan |
|---|---|---|
| Query | Status engine, job, Discovery snapshot, Research Report, Signal Card, laporan SAKSI | Read-only |
| Command | Start/stop bot, ubah level otomasi, approve/koreksi (`FR-UX-04`), order manual (`FR-BOT-29`), ubah master rules | Setiap command tercatat di ledger dengan identitas perangkat dan pengguna |
| Event stream | Heartbeat, job selesai, sinyal baru, perubahan status Event/Risk, notifikasi momen (L1) | Push ke client |

Command yang memengaruhi risiko (master rules, level otomasi, approval L2, order manual) divalidasi ulang di engine; client tidak pernah dianggap tepercaya. Tauri IPC hanya dipakai di dalam aplikasi desktop untuk antarmuka webview ↔ proses Tauri, bukan untuk mengakses engine.

### 6.2 Client Tauri 2

- Satu codebase Tauri 2 untuk Windows, Linux, dan Android (`FR-PLAT-03`).
- Client menyimpan token akses engine dan profil koneksi (`FR-PLAT-06`) di penyimpanan aman platform; tidak menyimpan kredensial broker.
- Android: client penuh setara desktop, tanpa engine (`OD-16` ditutup, K-1); notifikasi latar belakang lewat layanan push (PoC-04).
- Kontrak visual mengikuti prototipe di [`ui/reference/`](ui/reference/README.md) dan [`design.md`](design.md) (K-20); framework frontend adalah `OD-07` (ADR-012 `PROPOSED`).

---

## 7. Kontrak Data Teknis

Prinsip kontrak data ada di PRD Bab 8.2 (ADR-026). Bagian ini menetapkan bentuk teknisnya.

### 7.1 Identitas berlapis

| Tipe | Field utama |
|---|---|
| `CanonicalInstrument` | `canonical_instrument_id`, kelas pasar (`Forex`, `Equity`, `Crypto`, `Metal`, `Index`, `Other`), underlying, identitas eksternal (ISIN, identitas aset crypto) |
| `Listing` | `listing_id`, `canonical_instrument_id`, venue, provider, simbol provider asli, mata uang harga, mata uang settlement, jenis kontrak (spot, CFD, future, dll.), masa berlaku |
| `Venue` / `Provider` | Identitas venue/bursa/broker dan provider data yang terpisah |

Simbol yang sama di provider lain atau di waktu lain tidak otomatis menjadi listing yang sama.

### 7.2 Observasi dan semantik harga

Setiap observasi membawa `listing_id`, jenis observasi, semantik harga, satuan, `TimestampSet`, kualitas data, dan referensi raw. Jenis observasi minimal:

| Jenis | Isi |
|---|---|
| `Quote` | bid, ask (opsional sesuai capability), ukuran bila ada |
| `Trade` | harga, ukuran |
| `Bar` | periode, basis harga (`Bid`, `Ask`, `Mid`, `Last`, `Trade`), OHLC, volume beserta jenisnya (`Exchange`, `Tick`, `Turnover`) |
| `OrderBook` | kedalaman, level |
| `Funding` / `OpenInterest` | hanya untuk instrumen relevan |
| `InstrumentEvent` | corporate action, suspensi, perubahan kontrak |

Nilai yang tidak tersedia memakai tipe eksplisit (`Missing { reason }` / `NotApplicable { reason }`), bukan `0` atau nilai default. Transformasi antar-semantik (mis. bid/ask → mid) adalah fungsi berversi yang mencatat versinya pada output.

### 7.3 Availability dan kualitas data

```text
Availability = OPEN | CLOSED | HOLIDAY | HALT_SUSPENDED | MAINTENANCE | REOPENING | WARM_UP
DataQuality  = FRESH | DELAYED | STALE | GAP | INVALID | QUARANTINED | PROVIDER_UNAVAILABLE
```

Dua enum terpisah, disimpan di kolom terpisah, dan dihitung oleh modul berbeda (Market Clock untuk availability, validator `data` untuk kualitas). `WARM_UP` (`FR-EVENT-09`) adalah state pasca-`REOPENING` berdurasi berversi per venue selama Research Engine tidak menerbitkan sinyal baru; durasinya ditetapkan dari pengukuran spread, bukan asumsi. Di atas `DataQuality` per record, skor kesehatan agregat per provider (`HEALTHY`/`DEGRADED`/`CRITICAL`, `FR-DATA-12`) dihitung sebagai derived series dari gap/staleness/drift dan dapat membuat Event Gate lebih konservatif.

### 7.4 Market Profile

`MarketProfile` per listing berisi **spesifikasi**: tick/pip, lot/contract size, lot minimum dan increment, jam perdagangan/kalender, price limit, aturan venue, swap/funding, referensi model biaya. Setiap versi membawa `valid_from`, `valid_to`, `recorded_at`, dan sumber. Nilai **teramati** (likuiditas, volatilitas, spread rata-rata) disimpan sebagai derived series, bukan di profile.

### 7.5 Timestamp

| Field | Arti |
|---|---|
| `event_time` | Saat kejadian atau pengukuran |
| `source_published_at` | Saat sumber mempublikasikan |
| `received_at` | Saat engine menerima |
| `available_at` | Saat engine dapat memakai informasi |
| `valid_from` / `valid_to` | Masa berlaku informasi |
| `decision_time` | Saat keputusan dibuat |
| `recorded_at` | Saat record disimpan |

Semua disimpan sebagai UTC bertipe (`DateTime<Utc>`), dengan offset asal dicatat bila relevan. Fungsi akses data untuk core selalu menerima `decision_time` dan hanya mengembalikan record dengan `available_at <= decision_time` yang masa berlakunya mencakup `decision_time`.

### 7.6 Lapisan dan koreksi

`RawRecord` (payload asli + hash, immutable) → `NormalizedObservation` (merujuk raw, versi adapter, versi normalisasi) → `DerivedSeries` (merujuk input dan versi algoritma). Koreksi provider disimpan sebagai record baru dengan `corrects` yang menunjuk record lama.

### 7.7 Capability declaration

Setiap adapter mendeklarasikan `CapabilityDeclaration`: field identitas yang didukung, jenis observasi, semantik harga, satuan, kualitas timestamp, cakupan kalender/availability, kedalaman histori, batas lisensi/penyimpanan, rate limit, dan keterbatasan yang diketahui. Klaim yang bergantung pada capability yang tidak ada ditolak oleh konsumennya.

### 7.8 Tipe numerik (ADR-031)

Harga, ukuran posisi, dan uang memakai tipe desimal (`rust_decimal`), bukan `f64`, agar pembulatan ke tick, lot, dan nilai uang deterministik lintas platform. Statistik (expectancy, CI) boleh memakai `f64`.

---

## 8. Penyimpanan

### 8.1 SQLite (ADR-005, ADR-037)

- Satu database SQLite per data directory, mode WAL, satu writer di engine.
- Skema dikelola dengan migrasi berversi yang dijalankan saat engine start; versi skema dicatat. Migrasi dibuat sendiri tanpa pustaka (`TO-03`, diputuskan owner 18 Des 2026): file SQL bernomor yang ikut di-build ke binary dan satu tabel versi skema. Setiap migrasi berjalan dalam satu transaksi. Engine menolak start bila versi skema database tidak dikenal oleh binary. Perilaku ini dibuktikan lewat PoC-09 (ROADMAP Bab 6) sebelum `T0-15`.
- Tabel raw dan Evidence Ledger dilindungi trigger penolakan `UPDATE`/`DELETE`.
- Parquet dan DuckDB ditunda sampai pengukuran membuktikan kebutuhan (ADR-006, ADR-007, `NFR-14`).

### 8.1a Rekaman tick (`FR-DATA-10`, `FR-DATA-11`)

- Rekaman bertingkat: Universe (bar 1 menit bid/ask), Active dan Discovery/Calibration (tick penuh) dengan kapasitas watchlist. Buffer tick bergulir di memori untuk instrumen yang dipantau, ditulis ke penyimpanan saat sinyal terbit, sehingga `SAKSI-C13` memiliki kondisi sebelum sinyal.
- **Format penyimpanan tick belum diputuskan.** PoC-10 (ROADMAP Bab 6) membandingkan SQLite (tabel atau database per periode) dengan file segmen biner append-only per instrumen per periode yang indeks dan metadatanya di SQLite. Alasan yang sah untuk kandidat kedua adalah volume, retensi, dan kecepatan baca untuk agregasi; kecepatan tulis bukan alasan (PoC-01).
- Apa pun formatnya: harga bilangan bulat dalam point/tick, timestamp bilangan bulat UTC, kompresi lossless; setiap segmen/batch membawa nomor urut, rentang waktu, jumlah record, dan checksum; bagian tidak utuh setelah crash ditandai.
- Retensi tidak melanggar raw immutable: rekaman yang dirujuk ledger tidak dihapus; rekaman yang tidak dirujuk dipindah utuh ke arsip yang dapat diverifikasi dengan hash, bukan dihapus per baris.
- SQLite tetap menyimpan sinyal, hasil simulasi, Evidence Ledger, serta metadata dan indeks rekaman.

### 8.2 Kelompok tabel

| Kelompok | Isi |
|---|---|
| Registry | Instrumen kanonis, listing, venue, provider, Market Profile berversi |
| Data | Raw, normalized, derived, karantina, koreksi, gap, skor kesehatan provider (`FR-DATA-12`), profil spread intraday (`FR-DATA-14`) |
| Kalender | Kalender venue, event ekonomi/emiten, availability |
| Keputusan | Discovery snapshot, Research Report, ResearchOutput, assessment Event/Risk, Trade Proposal |
| Evidence | Evidence Ledger, hasil SAKSI, manifest simulasi, trial registry |
| Operasional | Job, report, heartbeat, konfigurasi berversi, perubahan master rules, command API |
| Eksekusi (P2) | Order, fill, rekonsiliasi |

### 8.3 Evidence Ledger

Ledger append-only (`FR-SAKSI-06`, `NFR-05`). Setiap entri memuat `prev_hash` dan `entry_hash` sehingga membentuk hash chain (`FR-SAKSI-16`, P1). Cap waktu bertanda tangan server ditambahkan pada P2 sebagai anchor periodik atas head hash, tanpa mengirim isi sinyal ke server.

### 8.4 Data provider di luar git

Data mentah provider disimpan di data directory engine, di luar repository. Repository hanya berisi skrip, ringkasan, dan fixture sintetis.

### 8.5 Digest intraday berversi (ADR-040, K-44)

Digest adalah SHA-256 hex huruf kecil (64 karakter) atas bar intraday. Ada dua kelas digest yang dihitung berdampingan dan tidak saling menggantikan:

| Kelas | Scope dan fungsi | Versi | Field yang dihitung |
|---|---|---|---|
| Full Database Digest | DB: `intraday_db_canonical_digest`; instrumen: `intraday_bars_summary.canonical_digest_sha256` | DB: `aiges-intraday-db-canonical-v1`; instrumen: `aiges-intraday-canonical-v1` | 13 field berurutan: `listing_id`, `timeframe`, `period_start`, `period_end`, `price_basis`, `open`, `high`, `low`, `close`, `volume`, `volume_kind`, `availability`, `data_quality` |
| Market Data Digest | DB: `intraday_db_market_data_digest`; instrumen: `intraday_bars_summary.market_data_digest_sha256` | DB: `aiges-intraday-db-market-data-v1`; instrumen: `aiges-intraday-market-data-v1` | 11 field berurutan: `listing_id`, `timeframe`, `period_start`, `period_end`, `price_basis`, `open`, `high`, `low`, `close`, `volume`, `volume_kind` |

Algoritma kedua kelas:

1. Prefix `<versi>\0` (byte versi diikuti satu byte NUL) di-hash lebih dulu dengan SHA-256.
2. Setiap bar menjadi satu baris `<field1>|<field2>|...|<fieldN>\n`; field null menjadi string kosong. `open`, `high`, `low`, `close`, `volume` memakai teks desimal kanonis (`rust_decimal` dinormalisasi: tanpa trailing zero, nol menjadi `0`, tanpa notasi ilmiah). `price_basis` dan `volume_kind` memakai `as_str()` huruf kecil; `availability` dan `data_quality` memakai `as_str()` huruf besar.
3. Scope instrumen membaca versi bar terbaru untuk `(listing_id, timeframe)` dan mengurutkan baris menurut `period_start`, `price_basis`. Scope DB membaca tampilan `intraday_bars_current` dan mengurutkan baris menurut `listing_id`, `timeframe`, `period_start`, `price_basis`.
4. Full Database Digest mencakup seluruh field di atas, termasuk `availability` dan `data_quality`. Market Data Digest tidak memasukkan `availability` dan `data_quality`. `availability_note` tidak dimasukkan ke kedua digest.
5. Perubahan field, urutan, atau format baris wajib menaikkan string versi; nilai digest versi lama tidak berubah.

Perbandingan kesamaan data pasar memakai Market Data Digest. Koreksi label `GAP→FRESH` boleh mengubah Full Database Digest, tetapi tidak boleh mengubah Market Data Digest; perbedaan data pasar selain pengecualian K-40 tetap `FAIL`. Digest bukan pengganti rekonsiliasi per bar dan bukti kebenaran label.

---

## 9. Research Engine dan Strategy Interface

### 9.1 Market Discovery

Modul `research::discovery` menerima registry, availability, kualitas data, biaya, kalender, dan Top Mover, lalu menghasilkan `DiscoverySnapshot` berisi prioritas dan non-prioritas beserta alasannya (`FR-RESEARCH-02`, `FR-RESEARCH-16`, `FR-RESEARCH-17`). Rumusnya adalah `OD-17`. Router strategi (`FR-RESEARCH-20`, P1) adalah tahap tambahan di modul ini yang membaca hasil SAKSI per kombinasi strategi × instrumen × regime × sesi.

### 9.2 Strategy interface (ADR-034)

Setiap strategi mengimplementasikan satu trait dengan bentuk konseptual:

```rust
pub trait Strategy {
    fn spec(&self) -> &StrategySpec;          // id, versi, pasar berlaku, data yang dibutuhkan, horizon
    fn evaluate(&self, ctx: &ResearchContext) -> ResearchOutput;   // murni, deterministik
}
```

- `ResearchContext` hanya berisi data yang tersedia pada `decision_time` (Bab 7.5).
- `StrategySpec` memuat elemen spesifikasi `FR-RESEARCH-05`: syarat setup, konfirmasi, invalidasi, parameter, kondisi tidak berlaku, horizon, data yang dibutuhkan.
- P0-B: strategi didaftarkan saat kompilasi di registry. P1: Strategy Builder (`FR-RESEARCH-19`) menghasilkan `StrategySpec` deklaratif (format data, bukan kode) yang dievaluasi interpreter yang sama.
- Setiap evaluasi mencatat id dan versi strategi; perubahan parameter adalah versi baru.
- `StrategySpec` mendeklarasikan jenis exit (`tp_sl` atau `signal_reversal`, PRD `FR-RISK-15`), keluarga sinyal (untuk satu keluarga satu suara), dan kebutuhan data (bar, atau tick bagi strategi mikrostruktur yang harus membuktikan manfaatnya).
- `ResearchOutput` memuat forecast numerik per keluarga, forecast bersih, dan hasil gerbang (`PASS`/`REDUCE`/`BLOCK`) yang diterapkan sesudah forecast bersih (`FR-RESEARCH-21`). Spesifikasi order berupa daftar leg dengan harga dan porsi/fraksi risiko, bukan lot; tanpa asumsi biaya. Sinyal membawa asal instrumen (Discovery atau pengguna).
- Event exit (`FR-RESEARCH-22`) adalah objek terpisah: `event_id` unik, `signal_id`, nomor urut, waktu terbit, masa berlaku. Ia ditulis ke Evidence Ledger dan dibaca SAKSI; `ResearchOutput` asal tidak diubah.

### 9.3 Lima lapisan

Lima lapisan Research (PRD 7.6) adalah struktur `ResearchContext` dan bukti, bukan modul terpisah: lapisan regime, struktur, teknikal, konteks/event, dan keputusan masing-masing menyumbang `EvidenceItem` bertag lapisannya ke `ResearchOutput`. `EvidenceItem` adalah penjelasan untuk pengguna; keputusan diambil dari forecast bersih dan gerbang (Bab 9.2). Regime menjadi pengali ukuran, bukan pemicu entry.

---

## 10. Risk Engine dan Event Gate

### 10.1 Urutan evaluasi

```text
ResearchOutput (SIGNAL_CANDIDATE)
  -> Market Clock: availability listing pada decision_time
  -> Event Gate: EventAssessment (CLEAR / WARNING / LOCKOUT)
  -> Risk Tier 1: sizing planned + stressed, biaya, net RR, batas per trade  -> RiskAssessment
  -> [per akun] Risk Tier 2, berurutan:
       status akun (kill switch, data equity/exposure valid; gagal -> HALT)
       -> daily loss / drawdown (FR-RISK-04, 18)
       -> risiko gabungan (FR-RISK-16)
       -> leverage efektif dan exposure (FR-RISK-17)
       -> cluster (FR-RISK-20)
       -> stres agregat (FR-RISK-19)
       -> batas margin (FR-RISK-03)
  -> [per akun] Trade Proposal + Signal Card (ALLOW / REDUCE / REJECT / HALT)
```

Assessment Risk dan Event disimpan sebagai objek terpisah yang merujuk `signal_id`; `ResearchOutput` tidak pernah diubah (ADR-025). Setiap langkah dapat menurunkan ukuran (`REDUCE`) ke ukuran valid terbesar; hasil di bawah lot minimum menjadi `REJECT`. `REDUCE` tidak menyentuh posisi terbuka. Status kill switch dan drawdown akun disimpan persisten di database dan dibaca saat engine start (fail-closed, `FR-BOT-09`).

### 10.2 Rules berlapis

Master rules, asset/account rules, dan bot rules adalah dokumen konfigurasi berversi (ADR-032). Rules efektif dihitung sebagai irisan yang paling ketat; hasil perhitungan dan versi setiap lapisan dicatat pada assessment. Perubahan master rules hanya lewat command pengguna dan tercatat di ledger (`FR-RISK-01`).

### 10.3 Sizing

Implementasi rumus sizing PRD Bab 8.5 memakai tipe desimal (ADR-031) dengan pembulatan ke bawah ke increment lot dari Market Profile. Batas margin (`FR-RISK-03`) dihitung dari margin requirement listing dan equity akun. Model biaya adalah konfigurasi berversi per provider/tipe akun (`FR-RISK-09`) dan dipakai identik oleh Risk dan SAKSI.

- `planned_risk` per lot dihitung dari harga entry terburuk ke harga trigger SL, ditambah slippage keluar, komisi masuk dan keluar, dan biaya lain yang diketahui.
- Lot final adalah minimum dari batas planned, batas stres per proposal, dan batas stres agregat (PRD Bab 8.5). Profil gap per instrumen adalah konfigurasi berversi ber-hash dengan masa berlaku `valid_from ≤ waktu keputusan < valid_until`; profil hilang atau kedaluwarsa fail-closed (`FR-RISK-19`).
- Forward exposure dan stressed forward posisi terbuka dihitung dari harga keluar sekarang, bukan dari entry, dan tidak memuat floating loss.
- Pengali ukuran dari forecast bersih dan regime (PRD Bab 7.6) adalah input sizing berikutnya; baseline P0-B memakai posisi biner sehingga pengali bernilai 1.

### 10.4 Market Clock dan kalender

Market Clock menghitung `Availability` per listing dari kalender venue yang disimpan di database (bukan daftar tanggal di kode). Sumber kalender per pasar adalah `OD-06`; bila belum ada, status `deferred_no_provider` dicatat eksplisit (`FR-EVENT-08`).

---

## 11. SAKSI dan Evaluasi Statistik

### 11.1 Simulator

- Simulator adalah fungsi murni atas: sinyal, rekaman observasi sesudah sinyal, Market Profile yang berlaku, model biaya, kontrak asumsi (latency, slippage, kebijakan fill), dan rules.
- Kontrak perilaku adalah `SAKSI-C01` s.d. `SAKSI-C15` di PRD. Setiap aturan diimplementasikan sebagai komponen yang dapat diuji terpisah dan diberi versi bersama dalam `simulator_version`.
- Fill memakai sisi bid/ask sesuai arah bila capability adapter menyediakannya; pada data bar-only, model fill konservatif mengikuti `SAKSI-C02`/`C03` dan `OD-15`, dan ditandai di manifest.
- SAKSI tidak bergantung pada crate `research` dan tidak membaca state Research; inputnya sinyal dan event exit dari ledger.
- Harga diproses sebagai bilangan bulat point instrumen dan uang sebagai desimal (ADR-031); konversi mata uang memakai quote konversi pada waktu valuasi.
- Sumber dan versi bar yang dibaca Research dan tick yang dibaca SAKSI dicatat di manifest, sehingga perbedaan data antara pembuat dan penilai sinyal terlihat.
- Kebenaran simulator dibuktikan terhadap suite uji sintetis (`FR-SAKSI-22`) yang expected result-nya dihasilkan evaluator referensi independen (ADR-038).
- Dua kohor Primary dan kohor counterfactual dijalankan dari input dan urutan yang sama; hanya penerapan Tier 2 yang berbeda (ADR-019).

### 11.2 Manifest dan replay

Setiap run menghasilkan `SimulationManifest`: hash dataset, versi engine/strategi/simulator/model biaya/rules/profile, parameter asumsi, dan digest hasil. Golden replay menjalankan ulang dari ledger + rekaman dan membandingkan digest (`TP-07`).

### 11.3 Statistik

Modul statistik menerima hasil SAKSI dari ledger dan protokol pra-registrasi terkunci (hash). Ia mengimplementasikan block bootstrap, walk-forward, dan koreksi multiple testing (`SP-01` s.d. `SP-08`) dengan seed deterministik. Trial registry append-only mencatat setiap percobaan, termasuk yang gagal.

---

## 12. Adapter Provider dan Eksekusi

### 12.1 Kontrak adapter (ADR-033)

Dua trait terpisah:

| Trait | Lokasi | Fungsi |
|---|---|---|
| `MarketDataAdapter` | `data` | Mengambil histori dan/atau streaming observasi, menghasilkan `RawRecord` + `NormalizedObservation`, mendeklarasikan capability |
| `ExecutionAdapter` | `execution` (P2) | `account`, `positions`, `orders`, `submit`, `cancel`, `amend`, `status`, `reconcile` (`FR-BOT-17`) |

Satu provider dapat mengimplementasikan keduanya (mis. Exness). Klien HTTP/WebSocket dan penandatanganan request untuk provider tersebut berada di modul bersama milik provider yang dipakai kedua adapter, tanpa dependensi antara `data` dan `execution`.

Setiap adapter wajib lulus contract test terhadap akun uji sebelum dipakai; hasilnya disimpan.

### 12.2 Exness Trader API (`FR-BOT-22`)

| Aspek | Desain |
|---|---|
| Autentikasi | Penandatanganan Ed25519 sesuai spesifikasi Exness; kunci privat dan API key di credential store OS |
| Access point | Discovery access point per akun, di-cache sesuai anjuran dokumentasi |
| Order | Setiap order membawa idempotency key yang diturunkan dari `ExecutionOrder.id`; ACK `operation_id` disimpan |
| Event | Stream event server via WebSocket memperbarui state order; event yang hilang memicu rekonsiliasi |
| State unknown | Tidak ada retry order; masuk rekonsiliasi (`FR-BOT-13`) |
| Data | Riwayat candle dan data live dipakai hanya setelah capability diverifikasi (`OD-05`) |

### 12.3 MT4/MT5 bridge (`FR-BOT-18`)

EA di terminal MT4/MT5 bertindak sebagai bridge ke engine lewat socket lokal terautentikasi (loopback). Engine adalah pihak yang memutuskan; EA hanya menjalankan perintah yang sudah membawa token Risk. Di Linux terminal berjalan lewat Wine. Bridge tidak pernah mendengarkan di antarmuka publik.

**Penyediaan hybrid tanpa bundling (`FR-BOT-27`, PoC dulu).** AIGES tidak mem-bundel `terminal64.exe`: bila MT5 tidak terpasang, engine/aplikasi mengunduh installer resmi dan memasang mode portable di luar Program Files. Kredensial broker di credential store OS; token kanal (mis. MCP terminal MT5) diambil dari UI/pengaturan MT5, tidak pernah dibaca dari memori proses. Kanal apa pun (socket EA, MCP, atau DLL) tetap tunduk aturan yang sama: tools yang memasang/mengubah/menutup order wajib lewat Event Gate, Risk Engine, dan token otorisasi; tools data/chart boleh dipakai UI. Aktivasi menunggu PoC (idempotensi order, stabilitas antar-versi MT5, koeksistensi dengan engine sebagai service, lisensi).

**Kesehatan bridge (`FR-BOT-25`).** EA mengirim heartbeat berkala (timestamp, simbol/timeframe, status AutoTrading, latency, koneksi broker). Heartbeat hilang → `HEARTBEAT_LOST` fail-closed (`NFR-04`): order baru diblokir, alert operator, event di ledger. Rapor kualitas eksekusi diperluas (`FR-BOT-26`) menyimpan distribusi slippage/latency/fill/requote per bucket sebagai masukan revisi model biaya (`FR-RISK-09`).

**Akun MT5 Managed/Attach (`FR-BOT-28`, PoC-11 dulu).** Mode Managed: engine menyiapkan satu instance terminal per akun, memakai instalasi yang ada atau portable di data dir AIGES per OS (Windows `%LOCALAPPDATA%\AIGES\mt5\<akun>\`, Linux/Wine `~/.local/share/aiges/mt5/<akun>/`). Mode Attach: engine menyinkronkan akun dari terminal yang sudah login, tanpa login ulang, dan tidak membaca, menyalin, atau mendekripsi file akun tersimpan MT5. Kredensial login diterima satu arah dari UI, dipakai sekali untuk login terminal, lalu dibuang; tidak pernah masuk DB, config, log, report, atau ledger AIGES. Bila terminal mewajibkan file config untuk login, file tersebut ber-ACL ketat dan dihapus segera setelah login (dibuktikan PoC-11). Tambah akun dan enable Algo Trading adalah command ber-approve gate yang tercatat di ledger tanpa password. Batas instance per mesin dari pengukuran RAM/CPU PoC-11.

**MCP MT5 (K-5).** Kanal data opsional dengan allowlist tools baca (deny-by-default); tools order hanya lewat Event Gate, Risk Engine, dan token otorisasi; versi server MCP dikunci dan dicatat; cara memperoleh API key MCP di VPS dibuktikan di PoC-11.

### 12.4 State machine order (P2)

```text
PROPOSED -> AUTHORIZED -> SUBMITTED -> ACKNOWLEDGED -> PARTIALLY_FILLED -> FILLED
                                    \-> REJECTED
                       any state ----> UNKNOWN -> (reconcile) -> state terverifikasi
                                    \-> CANCEL_REQUESTED -> CANCELLED
```

Token otorisasi Risk (`FR-RISK-10`) terikat ke hash keputusan, akun, simbol, arah, volume maksimum, dan harga terburuk; single-use dan kedaluwarsa. Adapter eksekusi menolak order tanpa token valid.

---
### 12.5 Protective order dan koneksi (`FR-RISK-21`, P2)

Capability adapter eksekusi menyatakan dukungan protective order per instrumen. State order menyimpan status perlindungan terpisah (`UNPROTECTED`, `PROTECTION_PENDING`, `PROTECTED`, `PROTECTION_LOST`); order baru tidak dianggap terlindungi sebelum broker mengonfirmasi. Saat koneksi putus, Risk memblokir entry baru; setelah tersambung, rekonsiliasi posisi, order, dan SL berjalan sebelum entry dibuka kembali, dan SL yang hilang memicu emergency policy (`FR-RISK-12`). Bukti konfirmasi per provider bergantung PoC-05 (`OD-23`).

## 13. Lisensi, Distribusi, dan Update

(P2; ADR-036, `PROPOSED`)

- **Lisensi client** di engine host: memvalidasi lisensi ke server secara berkala dan menyimpan bukti lisensi bertanda tangan secara lokal untuk masa tenggang offline. Status lisensi tidak valid hanya memblokir entry baru; pengelolaan posisi terbuka tetap berjalan (`FR-PLAT-04`).
- **Server lisensi** menyimpan akun pengguna, lisensi, dan perangkat terdaftar; tidak menerima kredensial broker atau data trading.
- **Rilis** ditandatangani (code signing Windows, APK signing Android, signature paket Linux). Updater Tauri hanya menerima paket bertanda tangan kunci rilis AIGES (`FR-PLAT-05`).
- **Notice pihak ketiga** dihasilkan otomatis dari dependency tree (mis. `cargo-about`) dan disertakan di setiap rilis bersama EULA.

---

## 14. Keamanan dan Keandalan

| Area | Desain | Requirement |
|---|---|---|
| Secret | Credential store OS (Windows Credential Manager, Linux Secret Service); server headless tanpa Secret Service mengikuti ADR-035 | `NFR-01` |
| Listener | Engine API dan bridge hanya loopback secara default; remote butuh TLS dan token | `NFR-08`, `FR-PLAT-02` |
| Fail-closed | Data stale, timestamp tidak terverifikasi, heartbeat hilang, state order unknown, atau rekonsiliasi mismatch menghentikan operasi terdampak saja | `NFR-04` |
| Audit | Keputusan, transisi state, perubahan konfigurasi, dan command API dicatat ke ledger | `NFR-05` |
| Recording | Kegagalan feed menghasilkan record `GAP`/`PROVIDER_UNAVAILABLE`, tanpa pengisian | `NFR-07` |
| Logging | `tracing` terstruktur; secret tidak pernah dilog | `NFR-03` |
| Recovery | Saat start, engine membaca job state dan ledger, merekonsiliasi akun/posisi (P2), baru menerima kerja baru | `NFR-13` |
| Backup | Snapshot database dan ledger terjadwal ke lokasi terpisah; pemulihan diuji | `NFR-09` |
| Packaging | Artefak rilis tanpa output build ganda; daftar isi diaudit | `NFR-02` |

Status pemberlakuan setiap NFR (`REQUIRED`, `PHASE_GATED`, `SCALE_TRIGGERED`) ada di PRD Bab 9.

---

## 15. Tech Stack

| Lapisan | Teknologi | Status |
|---|---|---|
| Bahasa core | Rust (edition 2021) | ACCEPTED (ADR-001) |
| Client | Tauri 2 (Windows, Linux, Android) | ACCEPTED (ADR-002) |
| Frontend client | React + TypeScript | PROPOSED (ADR-012, `OD-07`) |
| Async runtime | Tokio, hanya di lapisan I/O | ACCEPTED (ADR-030) |
| Database | SQLite (rusqlite, bundled), WAL | ACCEPTED (ADR-005) |
| Analitik | DuckDB, Parquet | Ditunda (ADR-006, ADR-007) |
| Numerik uang/harga | `rust_decimal` | ACCEPTED (ADR-031) |
| Serialisasi | Serde (JSON; TOML untuk konfigurasi) | ACCEPTED (ADR-032) |
| Engine API | HTTP/JSON + WebSocket | PROPOSED (ADR-029) |
| Logging | `tracing` | ACCEPTED |
| CLI | `clap` | ACCEPTED (sudah dipakai) |
| Testing | Rust test framework; golden dan contract test | ACCEPTED |
| Evaluator referensi suite SAKSI | Python 3.11+, standard library saja (`tests/saksi_reference/`); alat pengembangan, bukan bagian binary | ACCEPTED (ADR-038) |

PostgreSQL, message broker terdistribusi, Kubernetes, dan microservice tidak dipakai sampai kebutuhan nyata membuktikannya.

---

## 16. Architectural Decision Records

### 16.1 Tata kelola status

Setiap ADR punya tepat satu status: `PROPOSED` (belum mengikat), `ACCEPTED` (mengikat), `SUPERSEDED` (digantikan ADR yang disebut), `DEPRECATED`, atau `REJECTED`. Requirement dan implementasi aktif hanya boleh bergantung pada ADR `ACCEPTED`. ADR yang digantikan tetap tercatat sebagai riwayat. Penerimaan ADR bukan bukti implementasi.

### 16.2 Daftar ADR

| ID | Keputusan | Status |
|---|---|---|
| ADR-001 | Rust untuk domain core | ACCEPTED |
| ADR-002 | Tauri 2 untuk client | ACCEPTED |
| ADR-003 | Modular monolith, mulai dari enam crate service | ACCEPTED |
| ADR-004 | Proses engine independen untuk recording dan research terjadwal | ACCEPTED — diperluas ADR-028 |
| ADR-005 | SQLite sebagai penyimpanan awal | ACCEPTED |
| ADR-006 | DuckDB ditunda sampai kebutuhan analitik terukur | PROPOSED — scale-triggered |
| ADR-007 | Parquet opsional untuk arsip | PROPOSED — scale-triggered |
| ADR-008 | Modul core tepercaya berjalan in-process | ACCEPTED |
| ADR-009 | Subprocess hanya untuk integrasi eksternal yang perlu diisolasi | PROPOSED — phase-gated |
| ADR-010 | Saham IDX sebagai bukti pertama | SUPERSEDED oleh ADR-018, lalu ADR-020 |
| ADR-011 | Bot Manager di P1, bukan P0 | SUPERSEDED oleh ADR-020 dan ADR-023 |
| ADR-012 | React + TypeScript sebagai kandidat frontend | PROPOSED (`OD-07`) |
| ADR-013 | Eksekusi broker dikecualikan dari P0 | ACCEPTED |
| ADR-014 | Kalender ekonomi IDX di P0 | SUPERSEDED oleh ADR-020 dan ADR-025 |
| ADR-015 | Berita sebagai metadata konteks yang direkam mulai P1 (K-43), bukan input sinyal sebelum lolos uji `FR-RESEARCH-15` | ACCEPTED |
| ADR-016 | Top Mover IDX sebagai konteks pasar | SUPERSEDED oleh ADR-020 dan ADR-021 (aturan bukan pemicu entry tetap berlaku) |
| ADR-017 | Provider data dan kalender final belum dipilih; Exness Trader API dipilih sebagai provider eksekusi pertama, kapabilitas datanya belum diverifikasi | PROPOSED — pemilihan provider data terbuka (`OD-05`, `OD-06`) |
| ADR-018 | Bukti pertama global dengan universe tetap | SUPERSEDED oleh ADR-020 |
| ADR-019 | Kohor Primary Signal Quality dan Portfolio-Constrained terisolasi | ACCEPTED |
| ADR-020 | Cakupan pasar universal; Discovery dan Manager sebagai fondasi | ACCEPTED |
| ADR-021 | Tiga keputusan terpisah: instrumen, peluang, transaksi | ACCEPTED |
| ADR-022 | P0 Tiered Evidence | ACCEPTED |
| ADR-023 | Kepemilikan komponen dan batas Manager P0 | ACCEPTED |
| ADR-024 | Kontrak job/report dan timestamp point-in-time | ACCEPTED |
| ADR-025 | Model keputusan kanonis dan `CandidateLifecycle` | ACCEPTED |
| ADR-026 | Kontrak data universal | ACCEPTED |
| ADR-027 | Satu pipeline kanonis, NFR bertahap, batas Master/Beginner | ACCEPTED |
| ADR-028 | Engine headless sebagai daemon; UI sebagai client lewat Engine API | ACCEPTED |
| ADR-029 | Transport Engine API: HTTP/JSON + WebSocket, loopback default, TLS + token untuk remote | PROPOSED |
| ADR-030 | Core sinkron dan murni; Tokio hanya di lapisan I/O | ACCEPTED |
| ADR-031 | Tipe desimal untuk harga, ukuran, dan uang | ACCEPTED |
| ADR-032 | Master rules, model biaya, dan profile sebagai konfigurasi berversi ber-hash | ACCEPTED |
| ADR-033 | Kontrak adapter data dan eksekusi dengan capability declaration | ACCEPTED |
| ADR-034 | Strategy interface dan registry | ACCEPTED |
| ADR-035 | Penyimpanan secret di credential store OS | ACCEPTED (desktop Windows, 20 Des 2026); headless tetap `TO-02` |
| ADR-036 | Lisensi client, server lisensi, dan update bertanda tangan | PROPOSED (P2) |
| ADR-037 | SQLite WAL satu writer, migrasi berversi, Evidence Ledger berbentuk hash chain | ACCEPTED |
| ADR-038 | Evaluator referensi independen untuk suite uji sintetis SAKSI | ACCEPTED |
| ADR-039 | Order manual lewat pipeline order yang sama, pelanggaran batas sebagai peringatan | ACCEPTED |
| ADR-040 | Dua digest intraday berversi: Full Database Digest mencakup seluruh data; Market Data Digest tanpa `data_quality`/`availability` untuk kesamaan data pasar (K-44) | ACCEPTED |

### 16.3 Ringkasan ADR aktif

**ADR-022 — P0 Tiered Evidence.** Forex, saham, dan crypto masing-masing membuktikan jalur operasional lewat kontrak inti bersama dan profile/adapter per kelas; satu adapter terpilih menjalani jalur mendalam sampai statistik. Alternatif tiga implementasi setara ditolak untuk P0.

**ADR-023 — Kepemilikan komponen.** Enam crate service dipertahankan; tidak ada crate atau proses Manager terpisah di P0. Setiap tanggung jawab punya satu pemilik (Bab 4.2). Alternatif crate Manager terpisah atau Manager di `research` ditolak karena menambah struktur terlalu dini atau mencampur orkestrasi dengan penilaian riset.

**ADR-024 — Kontrak job/report dan point-in-time.** Job dan report beridentitas, berversi, idempoten; timestamp dibedakan (Bab 7.5); keputusan hanya memakai informasi dengan `available_at <= decision_time`. Alternatif menyamakan event time dengan availability ditolak karena membuka look-ahead.

**ADR-025 — Model keputusan.** `ResearchDecision`, `RiskDecision`, dan `EventDecision` adalah tiga enum terpisah; `CandidateLifecycle` terpisah lagi (P1.2). Istilah lama hanya pemetaan.

**ADR-026 — Kontrak data universal.** Identitas berlapis, observasi spesifik sumber, availability terpisah dari kualitas data, profile berversi, lapisan raw/normalized/derived, point-in-time, capability eksplisit (Bab 7). Kode yang dibentuk untuk IDX tidak otomatis patuh; lihat dev note audit.

**ADR-027 — Pipeline, NFR, Master/Beginner.** Satu pipeline kanonis (PRD 7.1); NFR bertahap (PRD Bab 9); cara pakai per tahap dan full-auto di atas satu engine dan satu tampilan (K-22; judul ADR memakai istilah lama).

**ADR-028 — Engine daemon dan client.** Engine berjalan sebagai service OS independen dari UI; semua client, termasuk desktop lokal, memakai Engine API yang sama. Alasan: engine 24/7, client Android dan remote, dan menghindari penulisan ulang saat UI berpindah perangkat. Alternatif Tauri in-process (core di dalam proses UI) ditolak karena engine akan mati saat UI ditutup dan tidak dapat diakses dari perangkat lain.

**ADR-029 — Transport API (PROPOSED).** HTTP/JSON + WebSocket dipilih karena didukung langsung oleh webview Tauri di semua platform dan mudah diuji. Alternatif gRPC menambah toolchain dan kurang ramah webview; Tauri IPC tidak bisa dipakai jarak jauh.

**ADR-030 — Core sinkron (ACCEPTED 18 Des 2026).** Research, Risk, dan SAKSI tetap sinkron dan murni agar deterministik dan mudah di-replay; Tokio hanya di lapisan I/O. Alternatif async di seluruh core menyulitkan determinisme dan pengujian.

**ADR-031 — Desimal (ACCEPTED 18 Des 2026).** Pembulatan tick/lot dan nilai uang dengan `f64` dapat berbeda hasil di kasus tepi dan tidak cocok untuk rekonsiliasi dengan broker. Biaya: konversi di batas statistik.

**ADR-032 — Konfigurasi berversi (ACCEPTED 18 Des 2026).** Master rules, model biaya, dan profile dibaca dari file konfigurasi (TOML) berversi; hash-nya dicatat di setiap assessment dan manifest. Alternatif konstanta di kode ditolak karena tidak dapat diubah pengguna tanpa build ulang dan tidak teraudit.

**ADR-033 — Kontrak adapter (ACCEPTED 18 Des 2026).** Trait data dan eksekusi dipisah; capability eksplisit; modul klien bersama per provider. Adapter in-process secara default; subprocess hanya bila ADR-009 membenarkannya (mis. bridge MT5).

**ADR-034 — Strategy interface (ACCEPTED 18 Des 2026).** Trait murni dengan `StrategySpec`; registry compile-time di P0-B; spesifikasi deklaratif untuk Strategy Builder di P1. Alternatif skrip bebas (mis. bahasa skrip tertanam) ditunda karena menyulitkan determinisme dan audit.

**ADR-035 — Secret (ACCEPTED desktop Windows 20 Des 2026; headless tetap `TO-02`).** Desktop Windows menggunakan Windows Credential Manager (`keyring` di lapisan worker). Untuk server headless tanpa Secret Service, pilihan terbuka antara file terenkripsi dengan kunci dari credential mekanisme service manager (mis. systemd credentials) atau passphrase saat start (`TO-02`).

**ADR-036 — Lisensi dan update (PROPOSED, P2).** Lihat Bab 13.

**ADR-037 — Penyimpanan (ACCEPTED 18 Des 2026).** WAL, satu writer, migrasi berversi buatan sendiri, ledger hash chain (Bab 8). Hash chain tetap diimplementasikan sesuai fase `FR-SAKSI-16` (P1). Owner memilih migrasi buatan sendiri dibanding pustaka pihak ketiga (`rusqlite_migration`, `refinery`); pilihan ini tidak menambah dependensi.

**ADR-038 — Evaluator referensi SAKSI (ACCEPTED 18 Des 2026, keputusan O-8).** Expected result suite sintetis dihitung oleh evaluator Python terpisah (standard library, Decimal/integer, tanpa mengimpor kode SAKSI) yang punya test sendiri dan uji mutasi. Expected result tidak diedit manual; perubahan aturan atau fixture menjalankan ulang evaluator. Keterbatasan: evaluator dan SAKSI dapat ditulis agent yang sama, sehingga salah tafsir kontrak yang sama dapat masuk ke keduanya; mitigasinya evaluator ditulis lebih dulu dari teks kontrak dan expected result deterministik ditinjau owner. Alternatif menulis expected result dengan tangan ditolak karena angka turunan mudah salah dan tidak dapat dihitung ulang.

**ADR-039 — Order manual (ACCEPTED 24 Des 2026, K-21 dan K-23).** Order manual (`FR-BOT-29`) memakai Engine API, Risk Engine, Event Gate, token otorisasi, state machine, dan ledger yang sama dengan order bot. Titik masuknya `ManualOrderRequest` dari client, bukan `ResearchOutput`; hash permintaan itu menggantikan hash keputusan di token (`FR-RISK-10`). Verdict dipisah dua: **pelanggaran batas** (`REJECT` karena rules, `LOCKOUT`) menjadi peringatan yang wajib ditampilkan, dikonfirmasi, dan dicatat; **keadaan tidak aman** (`HALT` karena kill switch atau equity/exposure tidak valid, dan penolakan operasional di `FR-BOT-29` butir b) tetap menolak. Untuk asal bot, semuanya menolak. Asal `MANUAL` ditentukan engine dari jenis command, tidak dari isian client; persetujuan L2 atas proposal bot tetap berasal bot. Worker, AI, dan MCP tidak punya izin atas command ini. Alternatif jalur order langsung dari UI ke broker ditolak karena melewati ledger, rekonsiliasi, dan perlindungan order ganda.

**ADR-040 — Full Database Digest dan Market Data Digest (ACCEPTED 26 Des 2026, K-44).** Kesamaan data pasar dan kesamaan seluruh isi DB dipisahkan. Full Database Digest (`aiges-intraday-db-canonical-v1`, instrumen `aiges-intraday-canonical-v1`) tetap mencakup seluruh field termasuk `availability` dan `data_quality`, sehingga koreksi label `GAP→FRESH` boleh mengubahnya. Market Data Digest (`aiges-intraday-db-market-data-v1`, instrumen `aiges-intraday-market-data-v1`) memakai urutan dan format baris yang sama tetapi hanya menghitung field data pasar tanpa `availability` dan `data_quality`; digest ini wajib cocok untuk data pasar yang sama, dengan pengecualian `volume` K-40. Definisi lengkap ada di Bab 8.5. Alternatif menghapus `data_quality`/`availability` dari digest yang ada ditolak karena menghilangkan pembanding isi DB penuh; alternatif mengabaikan koreksi label ditolak karena label adalah data yang wajib benar.

---

## 16a. Penyelarasan v0.15 — rumah teknis FR baru

16 requirement baru dari penyelarasan 20 Des 2026 memakai modul yang sudah ada; ARCHITECTURE merujuk ID PRD dan tidak menyalin requirement.

| Requirement | Modul / mekanisme |
|---|---|
| `FR-RESEARCH-23` registri hipotesis | Trial registry (kelompok Evidence, Bab 8.2); hook sebelum job research di job runner (Bab 5.2) |
| `FR-DATA-12` skor kesehatan provider | Derived series di kelompok Data; dibaca Event Gate (Bab 10.1) |
| `FR-DATA-13` failover provider | Capability declaration (Bab 7.7) + kontrak adapter (Bab 12.1); tanda `source_fallback` di observasi |
| `FR-DATA-14` profil spread intraday | Derived series (Bab 8.2); masukan kalibrasi latency SAKSI (Bab 11.1) |
| `FR-EVENT-09` warm-up | State `WARM_UP` di Market Clock (Bab 7.3, 10.4) |
| `FR-SAKSI-23/24/25` heatmap, drawdown fingerprint, atribusi | Laporan di atas data SAKSI (Bab 11.3); drawdown fingerprint memberi input drift monitor `FR-SAKSI-15` |
| `FR-RISK-22/24` alert korelasi, konflik lintas strategi | Scheduler periodik + Risk Engine (Bab 10.1, 10.2); netting opsional `FR-RESEARCH-11` |
| `FR-RISK-23` partial scaling pra-rencana | `StrategySpec` (Bab 12/ADR-034) dinilai utuh di SAKSI (Bab 11.1) |
| `FR-RISK-25` adaptive cooldown | State per instrumen×strategi di Risk/health; ambang dari distribusi streak, dipra-registrasi |
| `FR-BOT-25/26/27` bridge health, rapor eksekusi, MT5 hybrid | Bab 12.3 |
| `FR-UX-07` replay mode | Antarmuka di atas Evidence Ledger (Bab 8.3) dan replay `FR-DATA-08` (Bab 11.2) |

## 17. Keputusan Teknis Terbuka

Keputusan produk terbuka ada di PRD Bab 15.2. Keputusan teknis berikut belum ditetapkan, kecuali yang ditandai ditutup:

| ID | Keputusan | Terkait |
|---|---|---|
| TO-01 | Penerimaan ADR-029 dan ADR-036. (ADR-030 s.d. ADR-034 dan ADR-037 diterima owner 18 Des 2026; ADR-035 dibahas di `TO-02`.) | ROADMAP P1, P2 |
| TO-02 | Penyimpanan secret di server headless (ADR-035) | `NFR-01` |
| TO-03 | **Ditutup 18 Des 2026:** migrasi SQLite dibuat sendiri, tanpa pustaka (Bab 8.1) | ADR-037 |
| TO-04 | Format spesifikasi deklaratif Strategy Builder | ADR-034, `FR-RESEARCH-19` |
| TO-05 | Mekanisme pairing dan rotasi token client remote. Masukan: profil koneksi K-2 (`FR-PLAT-06`) | ADR-029 |
| TO-06 | Lokasi modul klien bersama per provider (submodul crate atau crate kecil per provider). **Interim 20 Des 2026:** klien Exness bersama ditaruh di `crates/data/src/providers/exness/`; tetap terbuka sampai P1/P2 saat adapter eksekusi masuk. | ADR-033 |
| TO-07 | **Ditutup 20 Des 2026 (PoC-10):** segmen biner append-only `.atks` (harga integer point, timestamp UTC mikrodetik, delta+zigzag varint+zlib lossless, header 68 byte dengan magic/seq/count/min-max ts/SHA-256) terindeks SQLite + guard retensi ledger (`tick_segments`, `tick_frames`, `ledger_segment_refs`). SQLite murni gagal K-P10 #3 (`11,718 GB/thn > 6 GB/thn`); segmen `.atks` lulus 6/6 K-P10 (`1,000 GB/thn`, `728.676,5` tick/dtk baca bersamaan p95 `1,83 ms`, replay 1 minggu `0,633 dtk`). **Catatan F-35 (`.atks` v2, magic `ATK2`):** setiap tick menyimpan `receive_ts_us` (wajib) dan `event_ts_us` (opsional via bitmap, tanpa fallback jam lokal), keduanya masuk SHA-256; verifier tetap membaca v1 (`ATKS`) dan v2 (`ATK2`). | Bab 8.1a, `FR-DATA-11` |
