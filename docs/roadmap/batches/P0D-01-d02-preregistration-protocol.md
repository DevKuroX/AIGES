# Batch P0D-01 — D-02 protokol pra-registrasi terkunci dan trial registry

| Field | Nilai |
|---|---|
| ID | P0D-01 |
| Status | Draft |
| Task | D-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/saksi-stats/src/registry.rs, crates/storage/, docs/reports/P0D-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0d-01-d02-preregistration-protocol |
| Laporan | docs/reports/P0D-01.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** D-02 protokol pra-registrasi terkunci dan trial registry. Isi task dan acceptance ada di ROADMAP (D-02) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** D-01, B-11 (semula juga M-P0-C; K-16)
- **Keputusan owner yang dibutuhkan:** OD-08 sisa (degradasi, drawdown, konsentrasi profit); 95% dan 200 trade sudah diputuskan (K-58)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-D_STATISTICAL_EVALUATION.md`](../milestones/P0-D_STATISTICAL_EVALUATION.md).

## 2. Wajib dibaca

- PRD: FR-SAKSI-08, SP-03
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: D-02; milestone [`milestones/P0-D_STATISTICAL_EVALUATION.md`](../milestones/P0-D_STATISTICAL_EVALUATION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-41 (selection leakage):** profil dan parameter tidak diubah sesudah hasil pengujian dilihat. Perubahan sesudah itu adalah percobaan baru dan butuh periode uji yang belum pernah dibuka (`SP-03`, PRD Bab 12.4).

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
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0D-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
