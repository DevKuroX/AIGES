# Batch P0A-08 — A-11 lanjutan: recorder untuk crypto dan saham + F-48

| Field | Nilai |
|---|---|
| ID | P0A-08 |
| Status | Draft |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/, apps/worker/tests/, crates/data/src/recorder.rs, crates/saksi-stats/src/lib.rs, docs/reports/P0A-08.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-08-a11-recorder-crypto-idx |
| Laporan | docs/reports/P0A-08.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Dari audit fase P0 (diperbarui 24 Des 2026):** Rekaman sebelum sinyal harus dibuktikan dari segmen nyata, bukan dari label asal (`AUD-P0-SAKSI-12`); recorder harus bisa berjalan bersama daemon (`AUD-P0-WORKER-18`). Ukur ulang K-P10, karena setiap flush kini menunggu data tersimpan ke disk (PR #80), dan hitung ulang kapasitas crypto (`P0A-02-F2`). Tutup sisa `AUD-P0-WORKER-05`, `-23`, `-28`, `-34`, dengan bukti ping dan ack dari P0A-14. Kumpulkan juga profil spread per sesi (`FR-DATA-14`) dan ukuran spread sesudah pasar buka (`FR-EVENT-09`). `AUD-P0-WORKER-33` pindah ke P0A-14 dan `-30` ke P0A-19. Nilai ulang pemakaian `tracing` (`F-07`, sisa). `F-48` sudah tertutup lewat `AUD-P0-WORKER-08` (PR #81).

## 1. MVP

- **Masalah / tujuan:** A-11 lanjutan: recorder untuk crypto dan saham + F-48. Isi task dan acceptance ada di ROADMAP (A-11) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-01, P0A-14, P0B-13, P0A-19. Bagian forex dan crypto boleh mulai tanpa saham (K-16). Bagian saham menunggu A-08
- **Keputusan owner yang dibutuhkan:** —
- **Prasyarat owner:** PC menyala dengan Tailscale aktif selama rekaman live
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md). Ukuran rekaman tick (`P0A-10-F4`, K-15) diukur ulang lebih dari satu sesi: laporkan median (batas 6 GB/tahun) dan p95.

## 2. Wajib dibaca

- PRD: FR-DATA-02, FR-DATA-10, FR-DATA-11, NFR-07
- ARCHITECTURE: ARCHITECTURE Bab 8, TO-07
- ROADMAP: A-11; milestone [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md)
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
- Laporan `docs/reports/P0A-08.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
