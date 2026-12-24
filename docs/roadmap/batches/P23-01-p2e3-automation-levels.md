# Batch P23-01 — P2-E3 level otomasi L2–L3 dan full-auto

| Field | Nilai |
|---|---|
| ID | P23-01 |
| Status | Draft |
| Task | P2-E3 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/, apps/client/, crates/risk-event/, docs/reports/P23-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p23-01-p2e3-automation-levels |
| Laporan | docs/reports/P23-01.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P2-E3 level otomasi L2–L3 dan full-auto. Isi task dan acceptance ada di ROADMAP (P2-E3) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P2-E1
- **Keputusan owner yang dibutuhkan:** Prototipe layar persetujuan L2 dan setup full-auto disetujui (K-20)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).

## 2. Wajib dibaca

- PRD: FR-UX-02, FR-UX-03
- ARCHITECTURE: ARCHITECTURE Bab 10, 12
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P2-E3; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

_Diisi saat batch naik ke Siap._

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

- Mutasi wajib: proposal bot yang disetujui di L2 tetap berasal bot; pelanggaran batas ditolak, bukan diperingatkan (`FR-BOT-29` butir d).

_Rincian lain diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P23-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
