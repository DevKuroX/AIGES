# Batch P21-04 — P2-E1 pengiriman order manual dari UI

| Field | Nilai |
|---|---|
| ID | P21-04 |
| Status | Draft |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/execution/, crates/risk-event/, apps/worker/src/api/, apps/client/, docs/reports/P21-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p21-04-p2e1-manual-order |
| Laporan | docs/reports/P21-04.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P2-E1 pengiriman order manual dari UI. Isi task dan acceptance ada di ROADMAP (P2-E1) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P21-02, P14-03
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).

## 2. Wajib dibaca

- PRD: FR-BOT-29, FR-BOT-11, FR-RISK-10, FR-SAKSI-17
- ARCHITECTURE: ARCHITECTURE Bab 6, 10, 12, ADR-039
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P2-E1; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-21: pelanggaran batas risiko oleh order manual hanya diperingatkan. K-23: kill switch menolak entry manual, dan akun live dibuka setelah bukti demo batch ini tercatat. K-20 untuk tampilan.

## 4. Pekerjaan

Layar acuan: `desktop-02`, `desktop-03`, `desktop-14` sampai `16`, `android-02`, `android-03`, `android-14` sampai `16`.

- Command order manual di Engine API: buka, ubah SL/TP, tutup sebagian, dan tutup.
- Token asal `MANUAL` yang memuat verdict dan peringatan yang ditampilkan.
- Pencatatan di ledger dan penilaian SAKSI terpisah dari bot.

_Rincian lain diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

- Mutasi wajib: bot, worker, AI, atau MCP meminta token `MANUAL`, dan persetujuan L2 yang mengaku `MANUAL`, harus ditolak dan tercatat.
- Mutasi wajib: order manual saat kill switch aktif, equity tidak valid, data basi, atau rekonsiliasi mismatch harus ditolak; menutup posisi pada semua kondisi itu tetap berhasil. Melebarkan stop loss saat kill switch aktif ditolak.
- Akun live terkunci sampai bukti demo tercatat.
- Mutasi wajib: order bot dengan pelanggaran yang sama tetap ditolak.
- Order manual di atas batas terkirim hanya setelah peringatannya ditampilkan dan dikonfirmasi.
- Status order tidak diketahui memicu rekonsiliasi, bukan kirim ulang.

_Rincian lain diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P21-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
