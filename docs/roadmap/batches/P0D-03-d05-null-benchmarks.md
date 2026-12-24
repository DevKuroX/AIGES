# Batch P0D-03 — D-05 benchmark nol dan D-04 laporan statistik

| Field | Nilai |
|---|---|
| ID | P0D-03 |
| Status | Draft |
| Task | D-04, D-05 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/saksi-stats/src/benchmarks.rs, crates/saksi-stats/src/stats_report.rs, crates/saksi-stats/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0D-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0d-03-d05-null-benchmarks |
| Laporan | docs/reports/P0D-03.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Gabungan (25 Des 2026):** memuat P0D-04 lama. Laporan statistik (D-04) wajib membandingkan dengan dua benchmark nol (`SP-03`), tetapi batch lama tidak mencantumkan D-05 sebagai dependensinya.

## 1. MVP

- **Masalah / tujuan:** D-05 benchmark nol: random entry dan buy-and-hold ber-vol-target, lalu D-04 laporan statistik dan keputusan PASS/INCONCLUSIVE/FAIL. Isi task dan acceptance ada di ROADMAP (D-04, D-05) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** D-02, D-03, C-05 (PRD 13.3 butir 2)
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-D_STATISTICAL_EVALUATION.md`](../milestones/P0-D_STATISTICAL_EVALUATION.md).

## 2. Wajib dibaca

- PRD: SP-01..SP-08, FR-EVIDENCE-03
- ARCHITECTURE: —
- ROADMAP: D-04, D-05; milestone [`milestones/P0-D_STATISTICAL_EVALUATION.md`](../milestones/P0-D_STATISTICAL_EVALUATION.md)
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
- Laporan `docs/reports/P0D-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
