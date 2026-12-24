# Batch P24-01 — P2-E4 server lisensi, rilis bertanda tangan, EULA

| Field | Nilai |
|---|---|
| ID | P24-01 |
| Status | Draft |
| Task | P2-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/license-server/, .github/workflows/release.yml, docs/legal/, docs/reports/P24-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p24-01-p2e4-license-release |
| Laporan | docs/reports/P24-01.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Rekonsiliasi 24 Des 2026:** syarat hukum yang dibuka lagi di gerbang ini: ToS Exness (`F-14`), ToS Binance (`P0A-02-F1`, K-9), dan status izin Binance di Indonesia (`P0A-02-F4`).

## 1. MVP

- **Masalah / tujuan:** P2-E4 server lisensi, rilis bertanda tangan, EULA. Isi task dan acceptance ada di ROADMAP (P2-E4) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P1-E4
- **Keputusan owner yang dibutuhkan:** OD-20 (EULA dan regulasi), ADR-036
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).

## 2. Wajib dibaca

- PRD: FR-PLAT-04, FR-PLAT-05, FR-SAKSI-16, NFR-02
- ARCHITECTURE: ARCHITECTURE Bab 13, ADR-036
- ROADMAP: P2-E4; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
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
- Laporan `docs/reports/P24-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
