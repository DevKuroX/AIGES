# Batch P0B-05 — B-11 dokumen pra-registrasi baseline (di-hash sebelum histori dibuka)

| Field | Nilai |
|---|---|
| ID | P0B-05 |
| Status | Draft |
| Task | B-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | docs/research/preregistration/, docs/reports/P0B-05.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-05-b11-preregistration |
| Laporan | docs/reports/P0B-05.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-11 dokumen pra-registrasi baseline (di-hash sebelum histori dibuka). Isi task dan acceptance ada di ROADMAP (B-11) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** B-01, A-01
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: PRD Bab 12.4, SP-03
- ARCHITECTURE: —
- ROADMAP: B-11; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-41:** profil risiko untuk jendela uji dibuat dan dibekukan sebelum pengujian. Dokumen ini mengunci versi, SHA-256, sumber data, `data_cutoff`, dan `recorded_at` profil itu, dengan `data_cutoff` sebelum awal periode uji.
- **K-56:** histori harga baru boleh dibuka bila pra-registrasi aktif **dan** opsi B penyimpanan sudah selesai, diuji, dan diverifikasi, di samping syarat K-49. Catatan trial dari demo sintetis (opsi A) tidak dihitung.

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
- Laporan `docs/reports/P0B-05.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
