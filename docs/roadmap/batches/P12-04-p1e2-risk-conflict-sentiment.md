# Batch P12-04 — P1.2 partial scaling, konflik lintas strategi, sentimen/intermarket sebagai hipotesis

| Field | Nilai |
|---|---|
| ID | P12-04 |
| Status | Draft |
| Task | P1-E2 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/risk-event/, crates/research/src/hypotheses/, docs/reports/P12-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p12-04-p1e2-risk-conflict-sentiment |
| Laporan | docs/reports/P12-04.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** P1.2 partial scaling, konflik lintas strategi, sentimen/intermarket sebagai hipotesis. Isi task dan acceptance ada di ROADMAP (P1-E2) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P12-01, P11-03 (K-43: data berita untuk `FR-RESEARCH-15`)
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-RISK-23, FR-RISK-24, FR-RESEARCH-12, FR-RESEARCH-14, FR-RESEARCH-15, FR-DATA-07
- ARCHITECTURE: ARCHITECTURE Bab 9–10
- ROADMAP: P1-E2; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-43:** berita tidak memicu atau mengubah entry sebelum batch ini membuktikan kontribusinya. Uji historis hanya memakai berita yang waktu pertama diterimanya tidak sesudah `decision_time`. Lama rekaman yang dibutuhkan ditetapkan sebelum hasil dibuka.

_Sisanya diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P12-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
