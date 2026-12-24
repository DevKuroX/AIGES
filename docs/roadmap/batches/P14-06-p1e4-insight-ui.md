# Batch P14-06 — P1.4 layar Signals, SAKSI, Events, dan Risk

| Field | Nilai |
|---|---|
| ID | P14-06 |
| Status | Draft |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/, docs/reports/P14-06.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-06-p1e4-insight-ui |
| Laporan | docs/reports/P14-06.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** P1.4 layar Signals, SAKSI, Events, dan Risk. Isi task dan acceptance ada di ROADMAP (P1-E4) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P14-05
- **Keputusan owner yang dibutuhkan:** OD-12 (scorecard); prototipe pemilihan akun dan isi Signal Card lengkap disetujui (K-20)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-UX-01, FR-UX-02 (L0–L1), FR-SAKSI-03, FR-SAKSI-06, FR-SAKSI-23, FR-RISK-01, FR-RISK-11 (tampilan; perilaku engine di P15-01), FR-RISK-16, FR-RISK-17
- ARCHITECTURE: ARCHITECTURE Bab 6.2, 10, 11
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P1-E4; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-19, K-20, K-22.

## 4. Pekerjaan

Layar acuan: `desktop-08` sampai `11`, `desktop-13`, `android-08` sampai `11`, dan `desktop-16`, `android-16` (kill switch).

- Signals dan tab Signal memakai satu bentuk kartu (`.sig`), dengan "Draw on chart" dan "Fill order ticket".
- SAKSI: rapor strategi, heatmap, dan ledger. Isi heatmap mengikuti `FR-SAKSI-23`: regime × sesi × strategi, jumlah sampel dan ketidakpastian tampil di sel.
- Events: kalender dan Event Gate per instrumen.
- Risk: master rules, pemakaian, level otomasi, dan kill switch.
- Salin markup, class, dan CSS dari prototipe, lalu ganti sumber datanya dengan Engine API. `opentick.css` tidak diubah.
- Tambahkan keadaan kosong, memuat, gagal, dan engine terputus sesuai `design.md` Bab 9.4.
- Lampirkan perbandingan dengan screenshot acuan di 1440×860 dan 390×844 (`design.md` Bab 10).

_Rincian lain diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

- `ResearchDecision`, `EventDecision`, dan `RiskDecision` tampil terpisah dengan nilai aslinya.
- ABSTAIN, `LOCKOUT`, dan `REJECT` tidak memakai tampilan error.
- L2 dan L3 terkunci di P1 dengan alasannya.
- Melepas kill switch tidak menyalakan bot.

_Rincian lain diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P14-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
