# Batch P14-02 — P1.4 Engine API berversi, pairing token, profil koneksi, penilaian tiket manual

| Field | Nilai |
|---|---|
| ID | P14-02 |
| Status | Draft |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/api/, crates/domain/src/api.rs, docs/reports/P14-02.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p14-02-p1e4-engine-api |
| Laporan | docs/reports/P14-02.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** P1.4 Engine API berversi, pairing token, profil koneksi, penilaian tiket manual. Isi task dan acceptance ada di ROADMAP (P1-E4) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** M-P0-D
- **Keputusan owner yang dibutuhkan:** TO-01 (ADR-029), TO-05
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-PLAT-02, FR-PLAT-06, NFR-08, FR-BOT-29 (penilaian tiket tanpa pengiriman)
- ARCHITECTURE: ARCHITECTURE Bab 6, ADR-029, ADR-039
- ROADMAP: P1-E4; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

_Diisi saat batch naik ke Siap._

## 4. Pekerjaan

- Endpoint penilaian tiket order manual: mengembalikan verdict Risk dan Event beserta daftar batas yang dilewati. Tidak mengirim order.

_Rincian lain diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P14-02.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
