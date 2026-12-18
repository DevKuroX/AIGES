# Dev Note — Audit Codebase terhadap PRD v0.13

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Commit diaudit | `a8b32cf` (`main`) |
| Acuan | PRD v0.13 (APPROVED), ARCHITECTURE v0.12 (G-19 ditambahkan terhadap ARCHITECTURE v0.13) |
| Jenis | Dokumen pendukung; bukan source of truth dan bukan bukti milestone |
| Status kode | Legacy pra-penyelarasan (RULES Bab 9.3). Kode tidak berubah sejak `a8b32cf`; diperiksa ulang 18 Des 2026 terhadap `main` `b4e0714` |

## 1. Ringkasan

Kode saat ini adalah **vertical slice eksploratif IDX** yang dibangun sebelum kontrak data universal (ADR-026) dan keputusan owner 17 Desember 2026. Disiplin keputusan dan SAKSI-nya sudah baik dan sejalan dengan PRD. Namun model data, identitas, biaya, rules, kalender, dan runtime masih berbentuk IDX dan belum memenuhi kontrak universal.

Kesimpulan: **kode belum sesuai PRD untuk membuka P0-A.** Menambah adapter forex atau crypto di atas model saat ini akan memaksa penulisan ulang. Disarankan Tahap 0 — penyelarasan kode — sebelum P0-A (ROADMAP Bab 4.1).

## 2. Lingkungan dan hasil pemeriksaan

| Pemeriksaan | Hasil |
|---|---|
| Toolchain | `rustc 1.97.0`, `cargo 1.97.0` di sandbox |
| `cargo build --workspace` | Berhasil, 0 warning |
| `cargo clippy --workspace --all-targets` | Bersih, 0 warning |
| `cargo test --workspace` | 21 test lulus, 0 gagal |
| Test yang dilewati | `end_to_end_live_bei_samples_sqlite_roundtrip_and_reproducibility` melewati dirinya sendiri karena ZIP sampel BEI tidak ada di repository. Jalur end-to-end dengan data nyata **tidak teruji** di lingkungan ini. |
| Ukuran kode | ±9.500 baris Rust di 6 crate + 1 app |
| Secret di kode | Tidak ditemukan pola kredensial |

Distribusi test: `data` 3, `domain` 3, `research` 2, `risk-event` 2, `saksi-stats` 5, `storage` 2, integrasi `apps/worker` 4.

## 3. Yang sudah sesuai

| Area | Temuan | Requirement |
|---|---|---|
| Model keputusan | Tiga enum terpisah `ResearchDecision`, `RiskDecision`, `EventDecision` persis sesuai ADR-025 | `FR-RESEARCH-07`, `FR-RESEARCH-09` |
| Lifecycle | `CandidateLifecycle` memakai nilai kanonis | `FR-RESEARCH-08` |
| Kandidat vs ABSTAIN | `candidate: Option<ResearchCandidate>` bernilai `None` untuk ABSTAIN; test memastikan tanpa nilai sintetis | `FR-RESEARCH-07` |
| Counterfactual | Kandidat yang ditolak Risk/Event tetap `SIGNAL_CANDIDATE` dan masuk kohor counterfactual | `FR-SAKSI-05` |
| Kohor Primary | `PrimarySignalQuality` dan `PrimaryPortfolioConstrained` terpisah | `FR-SAKSI-03`, ADR-019 |
| SAKSI konservatif | TP/SL satu bar → SL-first dan ditandai ambigu; gap melewati SL keluar di harga eksekutabel; suspensi membekukan posisi dengan `stale_mark` dan exposure dipertahankan; timeout terpisah | `SAKSI-C03`, `C04`, `C06`, `C09` |
| Anti-lookahead SAKSI | Hanya bar dengan tanggal sesudah `decision_date` yang dipakai | `FR-SAKSI-01` |
| Tiga angka risiko | `planned_risk`, `stressed_risk`, `actual_simulated_risk` dihitung terpisah | `FR-RISK-02` |
| Ledger | Trigger SQLite menolak `UPDATE`/`DELETE` pada tabel SAKSI; manifest dan golden replay digest | `FR-SAKSI-06`, `TP-07` |
| Karantina | `QuarantineRecord` beralasan untuk data cacat; revisi corporate action sesudah ex-date terdeteksi | `FR-DATA-05`, `FR-DATA-06` |
| Reprodusibilitas | Digest kanonis identik pada dua run dengan waktu berbeda | `TP-07` |
| Field hilang | Field OHLC yang tidak disediakan sumber tetap `None` | `FR-DATA-01` |

## 4. Kesenjangan

Severity: **Tinggi** = memblokir P0-A atau memaksa penulisan ulang bila ditunda; **Sedang** = harus diperbaiki sebelum milestone terkait; **Rendah** = rapikan saat menyentuh area itu.

| ID | Area | Temuan | Requirement / ADR | Severity |
|---|---|---|---|---|
| G-01 | Identitas | `Exchange` hanya `Idx`; `AssetClass` hanya `IdxEquity`, `IdxIndex`, `Forex`; tidak ada crypto. Tidak ada `canonical_instrument_id`, listing, venue, provider, atau mata uang settlement; identitas berbasis ticker/ISIN IDX | `FR-RESEARCH-01`, `FR-DATA-04`, `FR-EVIDENCE-02`, ADR-026 | Tinggi |
| G-02 | Observasi | Hanya `DailyBar` EOD bentuk saham. Tidak ada tipe quote/tick bid-ask, semantik harga, basis harga bar, atau jenis volume (exchange/tick/turnover) | `FR-DATA-01`, `FR-DATA-03`, ARCHITECTURE Bab 7.2 | Tinggi |
| G-03 | Availability vs kualitas | Tidak ada enum `Availability` dan `DataQuality`. `SuspensionStatus` mencampur state pasar dengan keyakinan data | `FR-DATA-06`, ARCHITECTURE Bab 7.3 | Tinggi |
| G-04 | Arah posisi | `Direction` hanya `Long`; tidak ada short | `FR-RESEARCH-07`, `SAKSI-C01` | Tinggi |
| G-05 | Model biaya | `CostModel` hanya basis poin IDX (fee beli/jual + pajak + slippage). Tidak ada spread dari bid/ask, komisi per lot, swap/rollover, atau model per provider/tipe akun | `FR-RISK-09`, `SAKSI-C08` | Tinggi |
| G-06 | Kalender dan Event Gate | `is_idx_trading_day` memakai daftar tiga tanggal libur di kode; tidak ada Market Clock universal; deteksi shock memakai konstanta 18% | `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08` | Tinggi |
| G-07 | Adapter | Hanya parser BEI (DBF, E0X3 XML, EoD TXT, ITCH). Tidak ada trait adapter maupun capability declaration; Dukascopy hanya skrip Python di `research/`; belum ada Exness atau crypto | `FR-EVIDENCE-01`, `FR-BOT-17`, ADR-033 | Tinggi |
| G-08 | Runtime engine | `apps/worker` adalah CLI satu kali (`clap`). Tidak ada mode daemon, job runner, kontrak job/report, heartbeat, idempotency, atau scheduler; Tokio belum dipakai | `FR-PLAT-01`, `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-05`, ADR-024, ADR-028 | Tinggi |
| G-09 | Research | Satu strategi `IDX_PULLBACK_LIMIT_V1` dengan regime IHSG dan filter likuiditas IDR di kode. Tidak ada strategy interface/registry; Discovery belum ada (Top Mover hanya konteks) | `FR-RESEARCH-02`, `FR-RESEARCH-05`, `FR-RESEARCH-18`, ADR-034 | Tinggi |
| G-10 | Master rules | `RiskMasterRules::idx_exploratory_p0()` adalah konstanta di kode. `capital_allocation_cap_pct` diartikan sebagai alokasi per strategi/posisi dan `max_margin_utilization_pct = 1.0`; ini bertentangan dengan keputusan owner bahwa 30% adalah batas margin | `FR-RISK-01`, `FR-RISK-03`, ADR-032 | Sedang |
| G-11 | TP | TP dihitung sebagai `entry + 2 × jarak risiko` (rasio tetap), bukan dari struktur pasar | `FR-RISK-15` | Sedang |
| G-12 | Fill SAKSI | Order dianggap terisi bila *low* bar menyentuh batas atas zona (sentuhan wick OHLC). PRD mensyaratkan bukti quote yang dapat dieksekusi; model fill pada data bar masih `OD-15`. Tidak ada parameter latency | `SAKSI-C01`, `SAKSI-C02`, `OD-15` | Sedang |
| G-13 | Tipe numerik | Harga, lot, dan uang memakai `f64` | ADR-031 | Sedang |
| G-14 | Timestamp | `TimestampSet` tidak punya `decision_time` dan `recorded_at`; nilai waktu disimpan sebagai `String`, bukan tipe UTC | ADR-024, ARCHITECTURE Bab 7.5 | Sedang |
| G-15 | Market Profile | Profile berisi nilai teramati (`avg_daily_value_idr`, `atr_pct`, `estimated_spread_bps`) dan tick tier IDX di kode; tidak ada `recorded_at` | ADR-026, ARCHITECTURE Bab 7.4 | Sedang |
| G-16 | Storage | Skema berbentuk IDX; trigger immutable hanya pada tabel SAKSI, belum pada raw; tidak ada migrasi berversi; belum ada hash chain ledger | ADR-037, `FR-SAKSI-16` (P1) | Sedang |
| G-17 | Statistik | Belum ada walk-forward, block bootstrap, atau trial registry | `FR-SAKSI-08` (P0-D) | Sedang (sesuai fase) |
| G-18 | Test data nyata | Satu-satunya test end-to-end data nyata selalu dilewati di lingkungan tanpa ZIP BEI; tidak ada fixture sintetis pengganti untuk jalur end-to-end | `TP-02`, RULES Bab 4 | Rendah |
| G-19 | Rujukan dokumen di komentar kode | Komentar merujuk penomoran PRD lama dan isinya sudah tidak berlaku: `domain/src/identity.rs` ("PRD v0.5", crypto dikecualikan dari P0 — bertentangan dengan cakupan crypto di PRD v0.13), `domain/src/provenance.rs` ("PRD v0.5", enam timestamp — kontrak sekarang ARCHITECTURE Bab 7.5), `saksi-stats/src/lib.rs` ("PRD Bab 7.3.1 #4" → `SAKSI-C04`, "#6" → `SAKSI-C06`). Rujukan `FR-DATA-04/05/06`, `FR-RISK-06`, `FR-SAKSI-07` di kode masih sesuai PRD v0.13 | PRD Lampiran A, RULES Bab 9.3 | Rendah |

## 5. Rekomendasi urutan perbaikan (Tahap 0)

Urutan ini sama dengan ROADMAP Bab 4.1. Semua keputusan pembukanya sudah ditetapkan owner 18 Des 2026 (ADR-030 s.d. ADR-034, ADR-037, `TO-03`). G-19 diperbaiki bersama file yang disentuh `T0-03`, `T0-06`, dan `T0-07`.

1. **Putuskan ADR-030, ADR-031, ADR-032, ADR-033, ADR-034.** Kelima keputusan ini menentukan bentuk tipe dan modul; mengubahnya setelah refactor berarti refactor ulang.
2. **`domain`:** identitas berlapis (G-01), observasi dan semantik harga (G-02), `Availability` dan `DataQuality` (G-03), `Direction::Short` (G-04), timestamp lengkap bertipe UTC (G-14), tipe desimal (G-13), Market Profile sebagai spesifikasi (G-15).
3. **Konfigurasi berversi:** master rules dan model biaya dari file konfigurasi; alokasi sebagai batas margin (G-10); model biaya universal (G-05).
4. **`data`:** trait `MarketDataAdapter` dan capability declaration; parser BEI dipindah menjadi adapter pertama (G-07). Fixture sintetis untuk test end-to-end (G-18).
5. **`research`:** strategy trait dan registry; pullback IDX menjadi strategi pertama di belakang trait; TP dari struktur (G-09, G-11).
6. **`risk-event`:** Market Clock dari kalender di database; Event Gate per profile (G-06).
7. **`saksi-stats`:** dukungan short dan model biaya universal (G-04, G-05). Fill berbasis bid/ask, latency, dan model fill data bar (G-12) dikerjakan di `C-01` (P0-C) setelah `OD-15`; statistik (G-17) di `D-03` (P0-D).
8. **`storage`:** skema universal dengan migrasi berversi; trigger immutable untuk raw (G-16).
9. **`apps/worker`:** job runner, kontrak job/report, mode daemon (G-08).

Langkah 2–3 sebaiknya satu perubahan besar yang terkoordinasi karena hampir semua crate bergantung pada tipe `domain`. Langkah 4–9 dapat bertahap.

## 6. Yang dipertahankan

Disiplin berikut sudah benar dan wajib dibawa ke kode universal: pemisahan tiga keputusan, `None` untuk field ABSTAIN, kohor counterfactual, aturan SAKSI konservatif (SL-first, gap, `stale_mark`, timeout), tiga angka risiko, trigger append-only, manifest dan golden replay digest, serta karantina beralasan. Parser BEI tetap berguna sebagai adapter saham pertama.

## 7. Keterbatasan audit

- Audit membaca seluruh tipe di `domain` dan bagian kunci crate lain (fungsi publik, logika fill SAKSI, kalender, skema). Tidak setiap baris di `storage` dan `data/pipeline` diperiksa.
- Jalur end-to-end dengan data BEI nyata tidak dijalankan karena datanya tidak ada di lingkungan audit.
- Audit tidak menilai kualitas prediktif strategi apa pun.
