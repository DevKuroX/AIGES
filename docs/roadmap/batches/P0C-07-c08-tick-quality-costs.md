# Batch P0C-07 — C-08 kualitas tick dan biaya, C-09 laporan counterfactual

| Field | Nilai |
|---|---|
| ID | P0C-07 |
| Status | Draft |
| Task | C-08, C-09 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/saksi-stats/src/costs.rs, crates/saksi-stats/src/counterfactual.rs, crates/saksi-stats/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0C-07.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0c-07-c08-tick-quality-costs |
| Laporan | docs/reports/P0C-07.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Gabungan (25 Des 2026):** memuat P0C-08 lama (C-09 dan desain heatmap keyakinan sinyal `FR-SAKSI-23`, bagian P0-C). Keduanya analisis di atas hasil SAKSI yang sudah jadi. C-09 semula kelas C, padahal kelas C dilarang menyentuh SAKSI; sekarang kelas B.

## 1. MVP

- **Masalah / tujuan:** C-08 kualitas tick, celah feed, biaya terobservasi/estimasi + sweep swap, dan C-09 laporan counterfactual per gerbang dan per asal instrumen. Isi task dan acceptance ada di ROADMAP (C-08, C-09) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-01, C-03, P0A-08 (rekaman tick nyata)
- **Keputusan owner yang dibutuhkan:** — (OD-22 sudah diputuskan, K-10). Swap historis tetap estimasi berlabel (`F-11`)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: FR-SAKSI-03, FR-SAKSI-05, FR-SAKSI-20, FR-SAKSI-21, FR-SAKSI-23, FR-RESEARCH-21, SAKSI-C08, SAKSI-C10, SAKSI-C14
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-08, C-09; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

_Diisi saat batch naik ke Siap._

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

_Diisi saat batch naik ke Siap._

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0C-07.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
