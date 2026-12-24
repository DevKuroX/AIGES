# Batch P0A-07 — A-09 Registry dan Market Profile berversi tiga kelas

| Field | Nilai |
|---|---|
| ID | P0A-07 |
| Status | Draft |
| Task | A-09 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/domain/src/profile.rs, crates/domain/src/identity.rs, crates/storage/, config/, docs/reports/P0A-07.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0a-07-a09-registry-market-profile |
| Laporan | docs/reports/P0A-07.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Dari audit fase P0:** simpan payload mentah halaman API (`AUD-P0-DATA-12`) sebelum ingest ulang histori; ambil mata uang kuotasi dari `quote_currency` provider dan batasi forex ke kode ISO (`AUD-P0-DATA-10`). Beri kunci alami untuk corporate action, trading state, dan karantina supaya ingest ulang tidak menggandakan baris (`AUD-P0-STORAGE-15`); tolak versi migrasi yang bolong saat DB dibuka (`AUD-P0-STORAGE-23`).

## 1. MVP

- **Masalah / tujuan:** A-09 Registry dan Market Profile berversi tiga kelas. Isi task dan acceptance ada di ROADMAP (A-09) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** A-06, A-07, A-08
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md).

## 2. Wajib dibaca

- PRD: FR-RESEARCH-01, FR-EVIDENCE-02
- ARCHITECTURE: ARCHITECTURE Bab 7.1–7.4, ADR-032
- ROADMAP: A-09; milestone [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md)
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
- Laporan `docs/reports/P0A-07.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
