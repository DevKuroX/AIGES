# Batch P0A-04 — A-03 validasi provider saham BEI/TICMI

| Field | Nilai |
|---|---|
| ID | P0A-04 |
| Status | Draft |
| Task | A-03 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | research/poc/idx-data/, docs/reports/P0A-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | poc/p0a-04-a03-idx-data-validation |
| Laporan | docs/reports/P0A-04.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** A-03 validasi provider saham BEI/TICMI. Isi task dan acceptance ada di ROADMAP (A-03) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** Tahap 0 (Selesai)
- **Keputusan owner yang dibutuhkan:** OD-05 saham: konfirmasi tertulis lisensi non-display, kedalaman histori, saham delisted (owner menghubungi TICMI/BEI)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md).

## 2. Wajib dibaca

- PRD: OD-05, FR-DATA-01
- ARCHITECTURE: ARCHITECTURE Bab 7–8
- ROADMAP: A-03; milestone [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md)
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
- Laporan `docs/reports/P0A-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
