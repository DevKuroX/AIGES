# Batch P0C-03 — C-03 integritas ledger dua arah dan rekonstruksi independen

| Field | Nilai |
|---|---|
| ID | P0C-03 |
| Status | Draft |
| Task | C-03 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/src/ledger.rs, crates/saksi-stats/src/reconstruct.rs, docs/reports/P0C-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0c-03-c03-ledger-integrity |
| Laporan | docs/reports/P0C-03.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** C-03 integritas ledger dua arah dan rekonstruksi independen. Isi task dan acceptance ada di ROADMAP (C-03) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-01
- **Keputusan owner yang dibutuhkan:** —
- **Pindahan dari P0C-01 (30 Des 2026):** kolom uang `saksi_evidence_ledger` lama berbasis rupiah dan `NOT NULL`; migrasinya dikerjakan di batch ini.
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: FR-SAKSI-06, FR-SAKSI-07, SAKSI-C13, TP-07
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-03; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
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
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0C-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
