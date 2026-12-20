# Batch P15-03 — P1.5 dry-run anti-bypass dan pemeriksaan operasional sebelum entry

| Field | Nilai |
|---|---|
| ID | P15-03 |
| Status | Draft |
| Task | P1-E5 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/, crates/risk-event/, docs/reports/P15-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p15-03-p1e5-dry-run-anti-bypass |
| Laporan | docs/reports/P15-03.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P1.5 dry-run anti-bypass dan pemeriksaan operasional sebelum entry. Isi task dan acceptance ada di ROADMAP (P1-E5) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P15-02
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-RISK-08, FR-SAKSI-12
- ARCHITECTURE: ARCHITECTURE Bab 10, 12
- ROADMAP: P1-E5; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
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
- Laporan `docs/reports/P15-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
