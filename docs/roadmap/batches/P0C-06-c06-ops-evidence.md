# Batch P0C-06 — C-06 evidence operasional tiga kelas dan C-05 laporan Technical PASS

| Field | Nilai |
|---|---|
| ID | P0C-06 |
| Status | Draft |
| Task | C-05, C-06 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/saksi-stats/src/report.rs, crates/saksi-stats/src/lib.rs, apps/worker/src/evidence_job.rs, apps/worker/src/lib.rs, apps/worker/src/main.rs, apps/worker/src/runner.rs, crates/domain/src/job.rs, apps/worker/tests/, docs/reports/P0C-06.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0c-06-c06-ops-evidence |
| Laporan | docs/reports/P0C-06.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Gabungan (25 Des 2026):** memuat P0C-05 lama. Laporan Technical PASS (C-05) memakai hasil C-06 secara langsung: `TP-09` adalah exit operasional tiga kelas. Batch lama tidak mencantumkan C-06 dan C-08 sebagai dependensi C-05; itu keliru dan dibetulkan di sini. Laporan Technical PASS dan Simulation Assumption Validity tetap **dua dokumen terpisah**.

## 1. MVP

- **Masalah / tujuan:** C-06 evidence operasional dua kelas non-mendalam, lalu C-05 laporan Technical PASS dan Simulation Assumption Validity. Isi task dan acceptance ada di ROADMAP (C-05, C-06) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-03, C-04, C-08, A-07, A-08, A-09, B-02, B-03, B-05, B-08. TP-09 butuh tiga kelas pasar (kalender ekonomi boleh `deferred_no_provider`, TP-08), TP-10 butuh sinyal nyata, TP-04 butuh kualitas tick (`FR-SAKSI-20`), SAV-03 butuh sweep swap (C-08)
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: FR-EVIDENCE-04, TP-01..TP-10, SAV-01..SAV-03
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-05, C-06; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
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
- Laporan `docs/reports/P0C-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
