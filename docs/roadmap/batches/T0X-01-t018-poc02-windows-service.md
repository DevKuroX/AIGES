# Batch T0X-01 — PoC-02 langkah a–e bersama owner (Windows Service)

| Field | Nilai |
|---|---|
| ID | T0X-01 |
| Status | Siap |
| Task | T0-18, PoC-02 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | research/poc/windows-service/, docs/reports/T0X-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | poc/t0x-01-t018-poc02-windows-service |
| Laporan | docs/reports/T0X-01.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** PoC-02 langkah a–e bersama owner (Windows Service). Isi task dan acceptance ada di ROADMAP (T0-18, PoC-02) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** T0-16 (Selesai)
- **Keputusan owner yang dibutuhkan:** —
- **Prasyarat owner:** **wajib sebelum mulai:** owner hadir di PC, menjalankan langkah yang butuh Administrator, dan mengizinkan restart OS
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di ROADMAP Bab 4.1 / Bab 6.

## 2. Wajib dibaca

- PRD: PoC-02, FR-PLAT-03
- ARCHITECTURE: ARCHITECTURE Bab 5 (runtime), ADR-030
- ROADMAP: T0-18, PoC-02; milestone ROADMAP Bab 4.1 / Bab 6
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

Lihat §1. Owner hadir untuk langkah yang butuh admin dan restart OS.

## 4. Pekerjaan

Jalankan langkah PoC-02 a–e persis seperti di `research/poc/windows-service/README.md`: install/start, submit job, crash `taskkill /F`, restart OS tanpa login, stop/uninstall. Catat waktu setiap langkah. Agen menyiapkan dan memverifikasi; owner menjalankan langkah yang butuh admin dan restart.

## 5. Test dan uji mutasi

Tidak ada perubahan kode yang direncanakan. Kalau ada perbaikan, wajib disertai test dan mutasi.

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
- Laporan `docs/reports/T0X-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
