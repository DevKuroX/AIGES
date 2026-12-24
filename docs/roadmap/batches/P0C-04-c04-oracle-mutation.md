# Batch P0C-04 — C-04 suite oracle, mutation test, sensitivity sweep; cocok 100% dengan suite sintetis (menutup C-07)

| Field | Nilai |
|---|---|
| ID | P0C-04 |
| Status | Draft |
| Task | C-04 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/saksi-stats/, tests/, docs/reports/P0C-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0c-04-c04-oracle-mutation |
| Laporan | docs/reports/P0C-04.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Rekonsiliasi 24 Des 2026:** suite referensi tidak bisa jalan penuh di PC owner tanpa `tzdata` (`F-19`, `F-70`); CI Linux menjalankannya penuh.

## 1. MVP

- **Masalah / tujuan:** C-04 suite oracle, mutation test, sensitivity sweep; cocok 100% dengan suite sintetis (menutup C-07). Isi task dan acceptance ada di ROADMAP (C-04) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-01, C-02, C-07
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: TP-04, TP-05, SAV-03, FR-SAKSI-22, ADR-038
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-04; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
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
- Laporan `docs/reports/P0C-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
