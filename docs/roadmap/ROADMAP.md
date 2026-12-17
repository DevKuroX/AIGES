# Roadmap — AIGES

## Kontrol Dokumen

| Atribut | Nilai |
|---|---|
| Versi | 1.8 |
| Status | **ACTIVE** |
| Tanggal | 18 Desember 2026 |
| Mengikuti | [`PRD.md`](../PRD.md) v0.13 (APPROVED), [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.12 |
| Aturan kerja | [`RULES.md`](../RULES.md) |

### Porsi dokumen

Roadmap berisi **kapan dan sejauh mana**: posisi proyek saat ini, urutan kerja, pemetaan requirement ke milestone dan pemilik implementasi, serta status evidence. Requirement, fase, gerbang bukti, dan aturan progresi didefinisikan di PRD (Bab 12–13) dan tidak ditulis ulang di sini. Desain teknis ada di ARCHITECTURE. Rincian per milestone ada di [`milestones/`](milestones/).

---

## 1. Posisi Proyek Saat Ini

Per 18 Desember 2026, berdasarkan dokumen dan audit kode ([`dev-notes/2026-12-18-codebase-audit.md`](../dev-notes/2026-12-18-codebase-audit.md)):

| Area | Status | Dasar |
|---|---|---|
| Dokumentasi | PRD v0.13 APPROVED; ARCHITECTURE v0.12 ACTIVE; ADR-030 s.d. ADR-034 diterima owner 18 Des 2026; ADR-029 dan ADR-035 s.d. ADR-037 masih `PROPOSED` | Repository |
| Kode | Vertical slice eksploratif IDX: ingest BEI, research pullback IDX, Risk/Event, SAKSI, ledger. Build bersih, 21 test lulus | Audit kode |
| Kesesuaian kode dengan kontrak universal | **Belum sesuai**: identitas, observasi, availability/kualitas data, long-only, biaya, rules sebagai konstanta, worker belum daemon | Audit kode |
| P0-A Data Foundation | NOT STARTED — sampel/probe lama saja | Belum ada jalur data nyata tiga kelas |
| P0-B Research Baseline | NOT STARTED | Bergantung P0-A |
| P0-C SAKSI | NOT STARTED untuk fondasi universal | Kontrak SAKSI sebagian sudah diimplementasikan untuk IDX |
| P0-D Statistical Evaluation | NOT STARTED | Modul statistik belum ada |
| P1 / P2 | NOT STARTED | Menunggu gerbang P0 |

Kode lama bukan bukti milestone mana pun dan tidak membuat gerbang lulus.

---

## 2. Urutan Fase

```text
Tahap 0 (penyelarasan kode, diusulkan)
  └──> P0-A Data Foundation
         └──> P0-B Research Baseline
                └──> P0-C SAKSI (Technical PASS + Simulation Assumption Validity)
                       └──> P0-D Statistical Evaluation (PASS / INCONCLUSIVE / FAIL)
                              └──> P1 (P1.1 → P1.5)
                                     └──> P2 (demo → canary → live)
```

Gerbang dan aturan progresi: PRD Bab 12–13. Ringkasnya, tidak ada fase yang terbuka oleh selesainya dokumen atau kompilasi kode, dan hasil negatif menghentikan promosi.

---

## 3. Rencana Kerja Berikutnya

### 3.1 Tahap 0 — Penyelarasan kode (PROPOSED, menunggu persetujuan owner)

Audit menunjukkan kode dibentuk untuk IDX sebelum kontrak data universal ditetapkan. Menambah fitur di atas fondasi itu akan memaksa penulisan ulang. Usulan Tahap 0 sebelum P0-A:

| Langkah | Isi | Prasyarat |
|---|---|---|
| 0.1 | Putuskan ADR-030, ADR-031, ADR-032, ADR-033, ADR-034 — **selesai**, diterima owner 18 Des 2026 | Owner |
| 0.2 | Refactor `domain` ke kontrak universal: identitas berlapis, observasi dan semantik harga, availability terpisah dari kualitas data, timestamp lengkap bertipe UTC, arah long/short, tipe desimal, profile spesifikasi vs nilai teramati | 0.1 |
| 0.3 | Master rules dan model biaya dibaca dari konfigurasi berversi; alokasi 30% sebagai batas margin | 0.1 |
| 0.4 | Trait `MarketDataAdapter` + capability declaration; parser BEI dipindah menjadi satu adapter | 0.2 |
| 0.5 | Strategy trait + registry; strategi pullback IDX menjadi strategi pertama di belakang trait | 0.2 |
| 0.6 | Market Clock dari kalender di database; Event Gate per profile | 0.2 |
| 0.7 | Skema SQLite universal dengan migrasi berversi | 0.2 |
| 0.8 | Engine host: job runner dan kontrak job/report; mode daemon | 0.1 |

Rincian kesenjangan dan urutan ada di dev note audit. Tahap 0 tidak menambah requirement; ia menyiapkan kode untuk requirement P0 yang sudah ada.

### 3.2 Keputusan owner yang dibutuhkan untuk memulai P0-A

`OD-01` (instrumen contoh dan adapter mendalam), `OD-05` (provider data per pasar, termasuk verifikasi kapabilitas Exness), `OD-06` (sumber kalender), `OD-18` (kebijakan dataset historis).

---

## 4. Milestone

| Milestone | Fase | Dokumen | Status |
|---|---|---|---|
| M-P0-A | Data Foundation | [`P0-A_DATA_FOUNDATION.md`](milestones/P0-A_DATA_FOUNDATION.md) | NOT STARTED |
| M-P0-B | Research Baseline | [`P0-B_RESEARCH_BASELINE.md`](milestones/P0-B_RESEARCH_BASELINE.md) | NOT STARTED |
| M-P0-C | SAKSI Simulator | [`P0-C_SAKSI_SIMULATOR.md`](milestones/P0-C_SAKSI_SIMULATOR.md) | NOT STARTED |
| M-P0-D | Statistical Evaluation | [`P0-D_STATISTICAL_EVALUATION.md`](milestones/P0-D_STATISTICAL_EVALUATION.md) | NOT STARTED |
| M-P1 | Expansion (P1.1–P1.5) | [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md) | NOT STARTED |
| M-P2 | Execution | [`P2_EXECUTION.md`](milestones/P2_EXECUTION.md) | NOT STARTED |

---

## 5. Traceability P0

Matriks ini adalah satu-satunya pemetaan kanonis requirement P0 ke pemilik implementasi dan milestone utama.

**Aturan:**

1. Setiap requirement P0 punya tepat satu baris, satu pemilik, dan satu milestone utama. Milestone lain hanya mencantumkannya sebagai dependensi.
2. Status requirement: `Belum mulai`, `Sebagian`, `Terverifikasi`, `Terhalang`. Status ini terpisah dari kelulusan milestone; jumlah requirement `Terverifikasi` bukan kelulusan P0.
3. `Terverifikasi` hanya dengan evidence yang memenuhi acceptance requirement di PRD: dataset dan rentang, versi kode/commit, versi konfigurasi, hasil test, identitas run, dan keterbatasan. Nama file saja tidak cukup.
4. Kode IDX yang ada maksimal membuat requirement universal berstatus `Sebagian`.
5. P1/P2 tidak menyelesaikan requirement P0.

| Requirement | Pemilik | Kontrak ARCHITECTURE | Milestone utama | Acceptance (PRD) | Status |
|---|---|---|---|---|---|
| FR-EVIDENCE-01 | apps/worker | Bab 2–3; ADR-022 | P0-C | `FR-EVIDENCE-01`, `TP-09` | Belum mulai |
| FR-EVIDENCE-02 | domain | Bab 7; ADR-022, ADR-026 | P0-A | `FR-EVIDENCE-02`, `TP-01`, `TP-02` | Sebagian |
| FR-EVIDENCE-03 | saksi-stats | Bab 11; ADR-022 | P0-D | `FR-EVIDENCE-03`, `TP-10`, `SP-01`–`SP-08` | Sebagian |
| FR-EVIDENCE-04 | apps/worker | Bab 3; ADR-022 | P0-C | `FR-EVIDENCE-04`, `TP-09` | Belum mulai |
| FR-DATA-01 | data | Bab 7, 8 | P0-A | `FR-DATA-01`, `TP-02` | Sebagian |
| FR-DATA-02 | data | Bab 5, 7 | P0-A | `FR-DATA-02`, `TP-02` | Sebagian |
| FR-DATA-03 | data | Bab 7.2 | P0-A | `FR-DATA-03` | Sebagian |
| FR-DATA-04 | data | Bab 7.1 | P0-A | `FR-DATA-04` | Sebagian |
| FR-DATA-05 | data | Bab 7, 14 | P0-A | `FR-DATA-05` | Sebagian |
| FR-DATA-06 | data | Bab 7.3, 7.6 | P0-A | `FR-DATA-06` | Sebagian |
| FR-DATA-09 | data | Bab 7.5 | P0-A | `FR-DATA-09`, `TP-08` | Belum mulai |
| FR-RESEARCH-01 | data | Bab 7.1, 8.2 | P0-A | `FR-RESEARCH-01`, `TP-01` | Sebagian |
| FR-EVENT-01 | risk-event | Bab 10.4 | P0-A | `FR-EVENT-01`, `TP-02`, `TP-08` | Sebagian |
| FR-EVENT-07 | data | Bab 8.2, 10.4 | P0-A | `FR-EVENT-07` | Sebagian |
| FR-EVENT-08 | data | Bab 10.4 | P0-A | `FR-EVENT-08`, `TP-08` | Belum mulai |
| FR-PLAT-01 | apps/worker | Bab 5; ADR-028 | P0-A | `FR-PLAT-01` | Sebagian |
| NFR-01 | apps/worker | Bab 14; ADR-035 | P0-A | `NFR-01`, `TP-06` | Belum mulai |
| NFR-02 | apps/worker | Bab 13, 14 | P0-A | `NFR-02`, `TP-06` | Belum mulai |
| NFR-04 | risk-event | Bab 14 | P0-A | `NFR-04` | Sebagian |
| NFR-07 | data | Bab 7.3, 14 | P0-A | `NFR-07`, `TP-02` | Sebagian |
| FR-RESEARCH-02 | research | Bab 9.1 | P0-B | `FR-RESEARCH-02`, `TP-01` | Belum mulai |
| FR-RESEARCH-04 | research | Bab 9.2 | P0-B | `FR-RESEARCH-04` | Sebagian |
| FR-RESEARCH-05 | research | Bab 9.2; ADR-034 | P0-B | `FR-RESEARCH-05` | Sebagian |
| FR-RESEARCH-06 | research | Bab 9.3 | P0-B | `FR-RESEARCH-06` | Sebagian |
| FR-RESEARCH-07 | research | Bab 3; ADR-025 | P0-B | `FR-RESEARCH-07`, `TP-03` | Sebagian |
| FR-RESEARCH-09 | research | Bab 10.1; ADR-025 | P0-B | `FR-RESEARCH-09`, `TP-03` | Sebagian |
| FR-RESEARCH-10 | research | Bab 9 | P0-B | `FR-RESEARCH-10` | Sebagian |
| FR-RESEARCH-16 | research | Bab 9.1 | P0-B | `FR-RESEARCH-16` | Sebagian |
| FR-RESEARCH-17 | research | Bab 9.1 | P0-B | `FR-RESEARCH-17` | Belum mulai |
| FR-RISK-01 | risk-event | Bab 10.2; ADR-032 | P0-B | `FR-RISK-01`, `TP-05` | Sebagian |
| FR-RISK-02 | risk-event | Bab 10.3; ADR-031 | P0-B | `FR-RISK-02`, `TP-05` | Sebagian |
| FR-RISK-03 | risk-event | Bab 10.3 | P0-B | `FR-RISK-03`, `TP-05` | Sebagian |
| FR-RISK-04 | risk-event | Bab 10.1 | P0-B | `FR-RISK-04`, `TP-05` | Sebagian |
| FR-RISK-05 | risk-event | Bab 10.3 | P0-B | `FR-RISK-05`, `TP-05` | Sebagian |
| FR-RISK-06 | risk-event | Bab 10.3 | P0-B | `FR-RISK-06`, `TP-05` | Sebagian |
| FR-RISK-09 | risk-event | Bab 10.3; ADR-032 | P0-B | `FR-RISK-09`, `TP-05` | Sebagian |
| FR-RISK-15 | risk-event | Bab 10.3 | P0-B | `FR-RISK-15` | Sebagian |
| FR-EVENT-02 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-02` | Sebagian |
| FR-EVENT-03 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-03`, `TP-05` | Sebagian |
| FR-EVENT-05 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-05` | Sebagian |
| FR-BOT-01 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-01`, `TP-09` | Belum mulai |
| FR-BOT-02 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-02` | Belum mulai |
| FR-BOT-04 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-04` | Belum mulai |
| FR-BOT-05 | domain | Bab 5.2; ADR-024 | P0-B | `FR-BOT-05` | Belum mulai |
| FR-UX-01 | risk-event | Bab 3, 10.1 | P0-B (data) | `FR-UX-01` | Belum mulai |
| FR-SAKSI-01 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-01`, `TP-04` | Sebagian |
| FR-SAKSI-02 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-02`, `TP-04` | Sebagian |
| FR-SAKSI-03 | saksi-stats | Bab 11.1; ADR-019 | P0-C | `FR-SAKSI-03` | Sebagian |
| FR-SAKSI-04 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-04`, `TP-04` | Sebagian |
| FR-SAKSI-05 | saksi-stats | Bab 11.1; ADR-019, ADR-025 | P0-C | `FR-SAKSI-05`, `TP-03` | Sebagian |
| FR-SAKSI-06 | storage | Bab 8.3 | P0-C | `FR-SAKSI-06`, `TP-07` | Sebagian |
| FR-SAKSI-07 | saksi-stats | Bab 8.3 | P0-C | `FR-SAKSI-07` | Sebagian |
| NFR-05 | storage | Bab 8.3, 14 | P0-C | `NFR-05`, `TP-07` | Sebagian |
| FR-SAKSI-08 | saksi-stats | Bab 11.3 | P0-D | `FR-SAKSI-08`, `SP-01`–`SP-08` | Belum mulai |

Bila evidence sebuah requirement berubah, status di tabel ini diperbarui dalam perubahan yang sama dan merujuk run/commit evidence-nya.

---

## 6. Pemetaan P1 dan P2

Setiap requirement P1/P2 punya satu milestone. Gelombang P1 dijelaskan di [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md).

| Milestone | Requirement |
|---|---|
| P1.1 Adapter coverage | `FR-BOT-16`, `FR-BOT-17` |
| P1.2 Research expansion | `FR-RESEARCH-03`, `FR-RESEARCH-08`, `FR-RESEARCH-11`, `FR-RESEARCH-12`, `FR-RESEARCH-13`, `FR-RESEARCH-14`, `FR-RESEARCH-15`, `FR-RESEARCH-18`, `FR-RESEARCH-19`, `FR-RESEARCH-20`, `FR-RISK-07`, `FR-EVENT-04`, `FR-EVENT-06`, `FR-DATA-07` |
| P1.3 Calibration, evidence, drift | `FR-DATA-08`, `FR-SAKSI-09`, `FR-SAKSI-10`, `FR-SAKSI-11`, `FR-SAKSI-13`, `FR-SAKSI-14`, `FR-SAKSI-15`, `FR-SAKSI-16` (lokal), `FR-SAKSI-17`, `FR-SAKSI-18`, `FR-SAKSI-19`, `FR-RISK-13`, `FR-UX-06` |
| P1.4 Engine API, client, mode pengguna | `FR-PLAT-02`, `FR-PLAT-03` (client), `FR-BOT-11`, `FR-BOT-12`, `FR-BOT-14`, `FR-BOT-15`, `FR-BOT-21`, `FR-UX-02` (L0–L1), `FR-UX-04`, `FR-UX-05`, `NFR-08` |
| P1.5 Dry-run safety | `FR-RISK-08`, `FR-RISK-10`, `FR-RISK-11`, `FR-RISK-12`, `FR-RISK-14`, `FR-BOT-03`, `FR-BOT-06`, `FR-BOT-07`, `FR-BOT-08`, `FR-BOT-09`, `FR-BOT-10`, `FR-BOT-13`, `FR-SAKSI-12` |
| NFR phase-gated P1 | `NFR-03`, `NFR-06`, `NFR-09`, `NFR-10`, `NFR-11`, `NFR-12`, `NFR-13`, `NFR-14` — masing-masing sebelum fitur terkait aktif |
| P2 Execution | `FR-BOT-18`, `FR-BOT-19`, `FR-BOT-20`, `FR-BOT-22`, `FR-BOT-23`, `FR-PLAT-03` (engine service produksi), `FR-PLAT-04`, `FR-PLAT-05`, `FR-SAKSI-16` (server), `FR-UX-02` (L2–L3), `FR-UX-03` |

Matriks traceability rinci P1/P2 dibuat saat fase itu dibuka.

---

## 7. Keputusan Terbuka yang Menjadi Gerbang

Isi setiap keputusan ada di PRD Bab 15.2 dan ARCHITECTURE Bab 17. Fase yang bergantung padanya tidak menutup gerbang sebelum keputusan ditetapkan owner.

| Fase | Keputusan produk (PRD) | Keputusan teknis (ARCHITECTURE) |
|---|---|---|
| Tahap 0 | — | `TO-01` (ADR-037), `TO-03` |
| P0-A | `OD-01`, `OD-05`, `OD-06`, `OD-14`, `OD-18` | `TO-02` |
| P0-B | `OD-03`, `OD-17` | — |
| P0-C | `OD-03`, `OD-15` | — |
| P0-D | `OD-08` | — |
| P1 | `OD-02`, `OD-04`, `OD-07`, `OD-09`, `OD-11`, `OD-12`, `OD-13`, `OD-16`, `OD-19` | `TO-04`, `TO-05`, `TO-06` |
| P2 | `OD-10`, `OD-20` | — |
