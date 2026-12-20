# Audit Baseline Proyek AIGES — 19 Desember 2026

| Atribut | Nilai |
|---|---|
| Tanggal audit | 19 Desember 2026 |
| Commit diaudit | `46072b1f428233bc485bd0afeef38c70bfae1f3e3c6e8341bf9816bbf6d1ffc3` (`main`) |
| Mode | Read-only; tidak ada file proyek yang diubah selama audit |
| Status | Baseline audit independen sebelum pekerjaan `T0-05` |
| Catatan | File untracked `docs/dev-notes/2026-12-18-project-audit.md` yang ada saat audit **tidak** dijadikan bukti dan tidak di-commit bersama dokumen ini |

## 1. Ringkasan Eksekutif

AIGES saat ini adalah workspace Rust 2021 berisi **vertical slice eksploratif IDX**: ingest BEI, satu strategi pullback, Risk/Event legacy, simulator SAKSI berbasis bar harian, SQLite, dan CLI worker satu kali. Ini belum sistem universal multi-pasar, belum daemon, belum punya client Tauri, dan belum punya jalur eksekusi.

Dokumen aktual adalah **PRD v0.14, ARCHITECTURE v0.14, ROADMAP v1.11** berstatus kandidat baseline dokumen v2. Baseline v1 (v0.13/v0.13/v1.10) masih rujukan terkunci sampai review owner, tetapi tidak ada tag Git lokal maupun di `origin` (`git tag -l` dan `git ls-remote --tags origin` kosong).

Posisi proyek: **Tahap 0 berjalan, pra-P0-A**. `T0-03` dan `T0-07` selesai; `T0-02`/PoC-01 dan `T0-21`/PoC-09 sebagian (sandbox); P0-A sampai P2 belum mulai.

Koreksi penting: **SAKSI Rust bukan “belum dimulai” secara literal.** Ada implementasi legacy di `crates/saksi-stats/src/lib.rs` dengan lima unit test. Yang belum dimulai adalah SAKSI yang kompatibel suite v1 (tick/bid-ask, latency, short, desimal, exit event, kualitas tick, aturan portofolio).

## 2. Keadaan Komponen

| Komponen | Implementasi aktual | Bukti | Status |
|---|---|---|---|
| Workspace & build | Enam crate layanan + `apps/worker`; Rust 2021. Tidak ada `api`, `execution`, desktop Tauri, Tokio, `rust_decimal`, `toml`, DuckDB, Parquet | `Cargo.toml`, `Cargo.lock` | Teruji; scope legacy |
| Domain | Identitas berlapis `CanonicalInstrument`/`Listing`/`Venue`/`Provider`, `MarketClass`, `TimestampSet` UTC/PIT. Masih `DailyBar`/`IndexBar` `f64`, `Direction` hanya `Long`, belum ada `Availability`/`DataQuality` | `crates/domain/src/{identity,market,decision,provenance,profile}.rs` | Sebagian |
| Data | Parser BEI DBF/E0X3/EoD/ITCH, `ingest_bei_directory`, validator, karantina. Belum ada `MarketDataAdapter`, capability declaration, feed live, recorder | `crates/data/src/*`, `pipeline.rs`, `validator.rs` | Sebagian; legacy IDX |
| Research | Satu strategi `IDX_PULLBACK_LIMIT_V1` lewat `evaluate_pullback_baseline`; `build_market_context`, `derive_market_profile`. Belum ada Discovery, trait/registry, EWMAC, forecast, exit event | `crates/research/src/lib.rs` | Sebagian; legacy |
| Risk & Event | `evaluate_risk`, `evaluate_event_gate`, `combine_decisions`. `f64`, rules/biaya hardcoded, kalender IDX hardcoded, `stressed_risk` dilaporkan tetapi tidak membatasi sizing | `crates/risk-event/src/lib.rs`, `domain/src/decision.rs` | Sebagian; legacy |
| SAKSI Rust | Simulator bar harian `run_saksi_simulation`/`simulate_single_candidate`; fill dari low/wick bar, long-only, `f64`, tanpa bid/ask latency, exit event, swap, kualitas tick, short | `crates/saksi-stats/src/lib.rs`; `SIMULATOR_VERSION = "aiges-saksi-p0c-v0.2.0"` | Sebagian; belum cocok suite v1 |
| Evaluator referensi | 38 unittest Python, 52 expected JSON, fixture; tidak mengimpor Rust | `tests/saksi_reference/` | Terverifikasi terhadap expected result |
| Storage | Skema IDX, `SqliteMarketStore::open`, `init_schema`, `migrate_saksi_evidence_ledger`; trigger immutable hanya tabel SAKSI; belum ada migrasi berversi produksi; kolom harga/uang `REAL` | `crates/storage/src/{lib.rs,schema.sql}` | Sebagian; legacy |
| Worker/runtime | CLI `clap` satu kali: `ingest-bei`, `verify-reproducibility`, `run-research-baseline`, `run-saksi-shadow`; belum daemon/job runner/scheduler/API | `apps/worker/src/main.rs` (`enum Commands`) | Sebagian; CLI eksploratif |
| Client/API/Execution | Tidak ada file `api`, `execution`, `apps/desktop`; tidak ada jalur order | Member workspace dan daftar file tracked | Belum mulai |
| PoC | PoC-01 dan PoC-09 sebagian sandbox; PoC-10 terdaftar; belum diulang di perangkat target | `research/poc/*`, ROADMAP Bab 6 | Sebagian; sandbox |

## 3. Konsistensi Dokumen dan Arsitektur

**Konsisten**

- PRD v0.14, ARCHITECTURE v0.14, ROADMAP v1.11 menyatakan kandidat baseline v2; baseline v1 tetap rujukan terkunci (`docs/RULES.md` Bab 9.4).
- Batas utama konsisten: Research, Risk/Event, SAKSI, Storage, eksekusi terpisah; Risk punya veto; Research Signal bukan order; tidak ada live trading di P0; Technical PASS ≠ Simulation Assumption Validity ≠ Statistical PASS.
- O-9, O-10, O-12 diterima dan terdokumentasi di desain suite, PRD, serta commit `4467a64` (#20). E-23, M-04/M-06, dan aturan R vs R_at_fill tercermin di evaluator dan expected.
- Suite v1 terkunci di `4467a64`; mencakup E-23 selain E-01..E-22 dan E-16b.
- Pemecahan D-04 terdokumentasi di `2026-12-18-saksi-suite-v1.1-change.md` Bab 3: D-04a kontrak stres/sizing, D-04b kalibrasi G. D-04a tercatat di kandidat PRD v0.14 Bab 8.5 dan `FR-RISK-19`; D-04b dan S-1..S-4 tetap `OD-22`. Commit `b254de3` (#21) menandai v1.1/P-11 sebagai Proposed Change; `expected/P-11.json` bertanda `suite_version: "1.1-proposed"`.

**Kontradiksi, teks basi, dan spesifikasi yang belum ada**

1. ROADMAP Bab 1 masih menulis “21 test lulus”; checkout memiliki 37 test Rust. ROADMAP juga menulis “Implementasi SAKSI belum dimulai”; hanya benar jika dimaknai “SAKSI yang cocok suite v1 belum dimulai”.
2. RULES menyebut tag `docs-baseline-v1` dipasang owner, tetapi tidak ada tag lokal maupun remote. Baseline v2 belum dikunci.
3. Artefak run committed `research/p0-c/saksi-run-report.json` dan manifest masih `aiges-saksi-p0c-v0.1.0`; kode saat ini `v0.2.0`. Tidak ditemukan artefak run v0.2.0.
4. `research/p0-c/tier2-first-blocker-baseline.md` merujuk commit `1928013976832f61...` yang tidak ada di object database.
5. Test E2E BEI mencari ZIP di `research/p0-a/bei`; ZIP sebenarnya ada di `data/bei-samples` (ignored). README memakai `data/bei` yang juga tidak ada.
6. Spesifikasi yang belum tersedia: `OD-22` S-1..S-4, angka dan metodologi `OD-03`, spesifikasi EWMAC `OD-17`, pengganti net RR `OD-21`, definisi risiko `OD-23`, format/retensi tick `TO-07`/PoC-10.

## 4. Status Test dan Bukti

- `cargo test --workspace --locked --offline` (target eksternal): **37 dilaporkan lulus, 0 gagal**. Namun **36 benar-benar dijalankan**; `end_to_end_live_bei_samples_sqlite_roundtrip_and_reproducibility` mencetak “Skipping live BEI test…” lalu mengembalikan `ok` karena ZIP tidak ditemukan di path yang dicari.
- `cargo clippy --workspace --all-targets --locked --offline`: bersih, tanpa warning.
- Evaluator Python: `python -B -m unittest -v test_ref` pada Windows Python 3.13.12 menghasilkan **37 ok, 1 error** (`ZoneInfoNotFoundError: America/New_York`, karena `tzdata` tidak tersedia). Dengan `tzdata` yang sudah ada di `PYTHONPATH`: **38/38 ok**.
- Recompute 52 expected JSON secara in-memory: **0 mismatch**; self-check M-02 OK.
- Belum ada harness Rust terhadap suite v1, belum ada 17 mutation test SAKSI, belum ada bukti run v0.2.0, dan belum ada bukti edge historis/Statistical PASS.
- `research/p0-c/saksi-run-report.json` adalah run eksploratif 26 hari BEI: 7 trade terisi dari 312 kandidat Primary, net expectancy Primary `-0.2092 R`, dengan catatan eksplisit “NOT predictive edge”. Ini bukan Statistical PASS.

## 5. Keputusan dan Blocker

| ID | Status | Alasan / bukti yang dibutuhkan | Pekerjaan terdampak |
|---|---|---|---|
| Baseline v2 | Kandidat, belum terkunci | Review/penguncian atau pengembalian oleh owner; tag belum ada | Kejelasan rujukan dokumen |
| `OD-01` | Terbuka; forex major kandidat | Empat bukti: histori bid/ask, lisensi, metadata/kalender, biaya historis | A-01, A-05, jalur mendalam |
| `OD-03` | Terbuka | Angka master rules, `M`, budget stres, metodologi kalibrasi | B-04, C-01/C-02 |
| `OD-05`/`OD-18` | Terbuka | Provider, lisensi, PIT/backfill, kelengkapan retrieval | A-01..A-08 |
| `OD-06`/`OD-14` | Terbuka | Sumber kalender/berita, timestamp, lisensi | A-10, B-05 |
| `OD-08` | Terbuka | Ambang Statistical PASS, sampel minimum, CI, multiple testing | D-01/D-02 |
| `OD-15` | Sebagian diputuskan | Fill bar-only sudah diputuskan; batas sensitivitas dan proporsi ambigu belum | C-01 |
| `OD-17` | Terbuka; EWMAC arah saja | Spesifikasi lengkap, definisi bar, parameter ATR/exit, ambang ABSTAIN, pra-registrasi | B-01, B-02, B-11 |
| `OD-21` | Terbuka | Pengganti pemeriksaan net RR untuk exit signal reversal | B-01, B-04 |
| `OD-22` | Terbuka; D-04a di v0.14 | S-1..S-4 dan kalibrasi G (D-04b) | B-04, C-01/C-02, penguncian v1.1 |
| `OD-23` | Terbuka | Boundary hari/minggu, hard-stop reduction, exposure tanpa SL, cluster, field rules | B-04, C-02, P2 |
| `TO-02`/ADR-035 | Proposed | Penyimpanan secret headless | NFR-01 |
| `TO-07`/PoC-10 | Terbuka | Format dan retensi tick | A-11, C-01 |
| ADR-029/036/TO-01 | Proposed | Transport Engine API, lisensi/update | P1/P2 |

## 6. Risiko Kritis

1. **Kritis — SAKSI legacy dianggap suite v1.** Fill dari wick bar, long-only, `f64`, tanpa bid/ask latency/exit event/swap/tick quality/short; dapat menghasilkan simulasi eksekusi yang salah.
2. **Kritis — data/lisensi/PIT/survivorship/biaya belum terbukti.** Sampel BEI pendek; probe Yahoo/Dukascopy bukan validasi P0-A; `OD-01/05/18` terbuka.
3. **Tinggi — governance dan evidence drift.** Baseline v2 belum terkunci, tag tidak ada, ROADMAP masih “21 test”, artefak run committed v0.1.0, commit yang dirujuk hilang.
4. **Tinggi — risk legacy.** Rules/biaya hardcoded, `f64`, `stressed_risk` tidak mengikat sizing, D-04a belum diimplementasikan.
5. **Tinggi — v1.1/P-11 atau D-04a diperlakukan final.** v1.1 Proposed Change; `OD-22`/`OD-03` terbuka.
6. **Sedang-tinggi — celah verifikasi.** E2E BEI skip, Python Windows butuh `tzdata`, CI (`T0-20`) belum mulai, tidak ada harness Rust-oracle, tidak ada run 17 mutasi.

## 7. Rekomendasi

**Langkah utama:** kerjakan `T0-05` — pisahkan `Availability` dan `DataQuality` di `domain`.

- **Alasan:** Critical, ukuran S, dependensi `T0-03` selesai; membuka `T0-12` (`MarketDataAdapter`) dan `T0-14` (Market Clock); memperbaiki `G-03` tanpa menyentuh suite terkunci atau keputusan stres/provider yang masih terbuka.
- **Prasyarat:** tidak ada dependensi baru; perintah owner adalah otorisasi.
- **Deliverable:** enum `Availability` dan `DataQuality` terpisah; `Option<Availability>` bila availability belum dihitung; pemetaan validator untuk `FRESH`/`INVALID`/`QUARANTINED`/`STALE`/`GAP`; test; pembaruan status/evidence ROADMAP.
- **Acceptance:** `cargo test --workspace --locked` dan `cargo clippy --workspace --all-targets` bersih; tidak ada default `OPEN`; suspensi, zero-trade, invalid, quarantined, stale, gap tetap terpisah; tidak mengubah kontrak terkunci.
- **Jangan dulu:** adapter P0-A, EWMAC, SAKSI penuh `C-01`/`C-04`, penerapan P-11/D-04a produksi, Tauri/API/daemon/execution.
- **Dua langkah berikutnya:** `T0-04` (observasi/semantik harga), lalu `T0-12` (trait `MarketDataAdapter`), dengan `T0-06` (short) paralel.

## 8. Keyakinan dan Keterbatasan

**Terverifikasi:** HEAD `46072b1`; branch `main`; 61 commit; tidak ada tag lokal/remote; dokumen v0.14/v0.14/v1.11; 37 test Rust dilaporkan lulus tetapi 36 dieksekusi dan 1 skip; clippy bersih; evaluator Python 38/38 dengan `tzdata` dan 52 expected JSON cocok; detail API/tipe legacy sebagaimana tabel di atas.

**Inferensi:** repositori berada di akhir Tahap 0/pra-P0-A; kontrak universal sudah ditulis tetapi belum diimplementasikan; tidak ada dasar klaim edge historis.

**Belum diketahui:** otorisasi task tertentu di luar repo; apakah baseline v2 akan dikunci; apakah klaim mutation test benar-benar dijalankan; apakah data SQLite lokal (ignored) dihasilkan dari commit yang sama.

## 9. Catatan susulan (20 Desember 2026)

- **Baseline v2 dikunci.** PRD v0.15, ARCHITECTURE v0.15, ROADMAP v1.12 menerapkan penyelarasan 20 Des 2026 (16 FR baru dari dev note ide fitur, penyempurnaan SP-03). Commit baseline v2: `9adee2e`. Tag `docs-baseline-v1` dan `docs-baseline-v2` **belum** di origin: push tag dari sesi otomatis diblokir proxy (HTTP 403), jadi menunggu owner memasang tag; temuan Bab 7 poin 2 belum tertutup penuh sampai tag ada.
- **Adapter sintetis di crate produksi.** Adapter data sintetis masih berada di crate `data` produksi (dari T0-17). Belum ada pemisahan ke crate khusus uji; dicatat sebagai utang teknis untuk P0-A saat adapter nyata pertama dibangun. Bukan requirement; tidak memengaruhi digest.
- **Model margin universal sudah diimplementasikan.** Margin = notional ÷ leverage (IDX leverage 1), cap margin akun 30% (G-10), sudah ada sejak T0-10; asumsi lama di dokumen yang menyebut margin belum tergarap tidak berlaku lagi.
- **Suite SAKSI v1.1 (P-11 stres) tetap Proposed Change** menunggu `OD-22`; tidak diubah oleh penyelarasan ini.
