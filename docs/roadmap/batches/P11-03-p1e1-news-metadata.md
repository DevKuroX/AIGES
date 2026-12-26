# Batch P11-03 — P1.1 perekaman metadata berita

| Field | Nilai |
|---|---|
| ID | P11-03 |
| Status | Draft |
| Task | A-13 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/data/src/news/, crates/data/src/lib.rs, crates/storage/, docs/reports/P11-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p11-03-p1e1-news-metadata |
| Laporan | docs/reports/P11-03.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Tingkat risiko:** task A-13 berklasifikasi Low (K-6) saat berita masih opsional. Batch ini ditulis High karena menambah migrasi dan logika baru. Saat naik ke `Siap`, auditor menilai lagi apakah harus Critical, karena waktu diterima menentukan ada tidaknya look-ahead (ROADMAP Bab 4.9).

## 1. MVP

- **Masalah / tujuan:** A-13 metadata berita, wajib di P1 (K-43). Berita direkam sejak awal P1 supaya P12-04 punya data yang waktu terimanya terbukti. Isi task dan acceptance ada di ROADMAP (A-13) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** M-P0-D; P0A-07 bagian forex dan crypto (K-16)
- **Dibutuhkan oleh:** P12-04
- **Keputusan owner yang dibutuhkan:** sumber berita (sisa `OD-06`)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-DATA-09, DR-07; FR-RESEARCH-15 (pemakainya, bukan scope batch ini)
- ARCHITECTURE: ADR-015, Bab 7.5 (timestamp), Bab 8
- ROADMAP: A-13, K-43; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- Dev note: [`2026-12-26-kalender-ekonomi-dan-berita.md`](../../dev-notes/2026-12-26-kalender-ekonomi-dan-berita.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-43:** berita wajib di P1 sebagai data riset. Ketersediaannya bukan izin untuk memicu trading; berita tidak memicu atau mengubah entry sebelum P12-04 membuktikan kontribusinya.
- **Arahan desain owner (26 Des 2026):** simpan paling sedikit waktu publikasi, waktu pertama diterima AIGES, sumber, identitas artikel, dan versi atau koreksi artikel. Tanpa waktu pertama diterima, simulasi historis bisa memakai berita yang sebenarnya belum tersedia.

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
| C — PoC | Akses, lisensi, dan kualitas waktu sumber berita terpilih dibuktikan | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P11-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
