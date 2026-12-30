# Batch P0C-01 — C-01 fill bid/ask, latency, jenis order, event exit, timeout

| Field | Nilai |
|---|---|
| ID | P0C-01 |
| Status | Draft |
| Task | C-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/saksi-stats/, tests/saksi_reference/, apps/worker/src/runner.rs, docs/reports/P0C-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya (kolom uang saksi_evidence_ledger lama rupiah dan NOT NULL) |
| Paralel dengan | — |
| Branch | feat/p0c-01-c01-fill-model |
| Laporan | docs/reports/P0C-01.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Rekonsiliasi 24 Des 2026:** dua cacat di evaluator referensi menunggu keputusan owner O-13 (`AUD-P0-SAKSI-14`). Kalibrasi gap (`AUD-P0-DATA-13`, `AUD-P0-RESEARCH-17`, `P0B-03-A6`) pindah ke P0B-14. Versi harga simulasi (`AUD-P0-STORAGE-24`) dan pemuatan bar per tanggal (`AUD-P0-STORAGE-27`) pindah ke P0C-09.

## 1. MVP

- **Masalah / tujuan:** C-01 fill bid/ask, latency, jenis order, event exit, timeout. Isi task dan acceptance ada di ROADMAP (C-01) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** A-06, B-04, B-10, C-07 (suite v1 terkunci sudah ada), P0C-09 (semula M-P0-B; K-16). Laporan expectancy atas sinyal nyata tetap menunggu B-02
- **Catatan audit PR #70 (`P0B-03-A6`):** `gap_profile.exness_fx_h1_v0_1` baru berlaku sejak 21 Des 2026 dan dikalibrasi dari seluruh histori 2019–2026. Untuk simulasi historis profil itu tidak tersedia (REJECT), dan memakainya mundur berarti look-ahead. Kalibrasi point-in-time dikerjakan di P0B-14; batch ini tidak memakai profil itu untuk periode sebelum berlakunya.
- **Keputusan owner yang dibutuhkan:** OD-15 sisa batas sensitivitas; O-13 dan ambang ambigu/unfilled 10% sudah diputuskan (K-58)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: SAKSI-C01..C09, SAKSI-C11, SAKSI-C15, G-12
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-01; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-51 (28 Des 2026):** implementasikan `waktu_penilaian_akun + latency` (`SAKSI-C01`), expiry dan pembatalan inklusif `waktu_LOCKOUT + latency` (`T2`, `SAKSI-C02`, `C09`, `C11`) dengan status `CANCELLED` terpisah dari expired serta pembatalan belum terkonfirmasi, prioritas event exit atas timeout (`A13`), `quote_fallback` (`A11`, `T1`), dan kohor Primary Signal Quality dengan waktu penilaian = waktu sinyal (`FR-SAKSI-05`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #1, #4, #8–#11, #13, #15–#19.
- **Bawaan P0B-04 (K-52), diputuskan sebelum batch ini naik ke `Siap`** ([audit](../../reports/P0B-04-audit.md) Bab 10.5 dan 11):
  - `P0B-04-A15`: latency 0 bukan konfigurasi sah untuk order produksi. Untuk run SAKSI, pilih menolaknya atau menetapkan perilaku quote yang tepat pada waktu sinyal.
  - `P0B-04-A14` bagian SL: SL posisi yang baru terisi diperiksa mulai quote berikutnya, seperti suite v1 (`ref_core.py`).
  - `P0B-04-A16` (a): order yang lewat expiry tetap expired, walau pembatalan baru berlaku sesudahnya (L-16).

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
- Laporan `docs/reports/P0C-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
