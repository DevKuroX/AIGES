# Batch P0B-09 — B-05 Event Gate per profile

| Field | Nilai |
|---|---|
| ID | P0B-09 |
| Status | Draft |
| Task | B-05 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/risk-event/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0B-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-09-b05-event-gate-profile |
| Laporan | docs/reports/P0B-09.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat satu task, uji mutasi, audit independen sebelum merge.

**Alasan Critical (K-32).** Batch ini mengubah `evaluate_event_gate` di `crates/risk-event/src/lib.rs` dan pemanggilnya di `runner.rs`. Bila salah, kandidat bisa lolos saat pasar tutup atau di jendela event, dan dicatat `CLEAR`. Hari ini kalender yang tidak ditemukan menghasilkan `WARNING`, bukan `LOCKOUT` (bukti P0A-12, 25 Des). **Yang terdampak:** setiap keputusan riset, seluruh hasil SAKSI yang memakai keputusan itu, dan jalur order bot di P2. Kesalahannya tidak terlihat dari hasil job, karena job tetap `SUCCEEDED`.

**Penyambungan:** job asli mencari kalender lewat fungsi venue dari P0A-12, bukan lewat venue mentah di listing. Dibuktikan dengan job yang dijalankan pada 25 Des ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9).

## 1. MVP

- **Masalah / tujuan:** B-05 Event Gate per profile. Isi task dan acceptance ada di ROADMAP (B-05) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-12, P0A-17. A-10 masih `Sebagian`
- **Keputusan owner yang dibutuhkan:** OD-06 untuk bagian kalender ekonomi. Sampai diputuskan, kalender ekonomi tetap `deferred_no_provider` (FR-EVENT-08)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-EVENT-02, FR-EVENT-03, FR-EVENT-05
- ARCHITECTURE: ARCHITECTURE Bab 10
- ROADMAP: B-05; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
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
- Laporan `docs/reports/P0B-09.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
