# Batch P0A-06 — A-10 dan A-13: kalender ekonomi, `WARM_UP`, dan metadata berita

| Field | Nilai |
|---|---|
| ID | P0A-06 |
| Status | Draft |
| Task | A-10, A-13 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/domain/src/calendar.rs, crates/data/src/calendar_providers/, crates/data/src/news/, crates/data/src/lib.rs, config/, docs/reports/P0A-06.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-06-a10-calendar-closure |
| Laporan | docs/reports/P0A-06.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Rekonsiliasi 24 Des 2026:** batch ini tinggal memuat kalender ekonomi dan `WARM_UP`. `AUD-P0-RESEARCH-23`, `-24`, `F-27`, `F-42` (sisa), `P0A-03-F4`, dan kalender crypto pindah ke P0A-17; `AUD-P0-DATA-14` pindah ke P0A-12. Temuan yang ditutup di sini: `F-06` (Medium; `WARM_UP` ada di ARCHITECTURE 7.3 tetapi belum ada di kode). Sesuai FR-EVENT-09, durasinya diukur dulu dari rekaman P0A-08.

**Gabungan (25 Des 2026):** memuat P0A-09 lama (A-13 metadata berita). Keduanya menunggu keputusan sumber data dari owner. Bila OD-14 memutuskan berita opsional dan ditunda, bagian berita dicoret, A-13 ditutup sesuai keputusan itu, dan bagian lain tetap jalan.

## 1. MVP

- **Masalah / tujuan:** A-10 penutup (kalender ekonomi dan `WARM_UP`) dan A-13 metadata berita. Isi task dan acceptance ada di ROADMAP (A-10, A-13) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-17; P0A-08 (hanya untuk ukuran `WARM_UP`); P0A-07 bagian forex dan crypto (K-16; hanya untuk metadata berita)
- **Keputusan owner yang dibutuhkan:** OD-06 (sumber kalender/berita per pasar), OD-14 (berita wajib atau opsional)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md).

## 2. Wajib dibaca

- PRD: FR-EVENT-01, FR-EVENT-07, FR-EVENT-08, FR-EVENT-09, FR-DATA-09
- ARCHITECTURE: ARCHITECTURE Bab 7, Bab 10.4 (Market Clock)
- ROADMAP: A-10, A-13; milestone [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md)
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
- Laporan `docs/reports/P0A-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
