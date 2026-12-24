# Batch P0C-08 — C-09 laporan counterfactual per gerbang dan per asal instrumen

| Field | Nilai |
|---|---|
| ID | P0C-08 |
| Status | Draft |
| Task | C-09 |
| Risiko | Low |
| Mode | Paralel |
| Kelas agen | C |
| Touches | crates/saksi-stats/src/counterfactual.rs, docs/reports/P0C-08.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | chore/p0c-08-c09-counterfactual-report |
| Laporan | docs/reports/P0C-08.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Low: boleh digabung dengan task kecil lain saat dilengkapi.

**Rekonsiliasi 24 Des 2026:** batch ini juga memuat desain heatmap keyakinan sinyal (`FR-SAKSI-23`, bagian P0-C).

## 1. MVP

- **Masalah / tujuan:** C-09 laporan counterfactual per gerbang dan per asal instrumen. Isi task dan acceptance ada di ROADMAP (C-09) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-03
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: FR-SAKSI-03, FR-SAKSI-05, FR-RESEARCH-21, SAKSI-C10
- ARCHITECTURE: —
- ROADMAP: C-09; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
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
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0C-08.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
