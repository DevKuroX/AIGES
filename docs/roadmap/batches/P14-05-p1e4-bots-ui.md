# Batch P14-05 — P1.4 layar Bots, Bot activity, dan alert operator

| Field | Nilai |
|---|---|
| ID | P14-05 |
| Status | Draft |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/, docs/reports/P14-05.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-05-p1e4-bots-ui |
| Laporan | docs/reports/P14-05.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** P1.4 layar Bots, Bot activity, dan alert operator. Isi task dan acceptance ada di ROADMAP (P1-E4) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P14-03
- **Keputusan owner yang dibutuhkan:** Prototipe layar pengaturan alert disetujui (K-20)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-BOT-02, FR-BOT-04, FR-BOT-09 (tampilan; perilaku engine di P15-02), FR-BOT-11, FR-BOT-12
- ARCHITECTURE: ARCHITECTURE Bab 5.2, 6.2
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P1-E4; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-19, K-20, K-22.

## 4. Pekerjaan

Layar acuan: `desktop-04` sampai `07`, `android-04` sampai `07`.

- Layar Bots: worker, Full auto, Stop all, cari, filter, urutkan, tabel, kartu, detail, dan kode aturan.
- Tab Bots di samping chart, titik masuk dan keluar bot di chart, dan tab Bot activity.
- Alert operator (`FR-BOT-12`). Layar pengaturannya belum ada di prototipe.
- Salin markup, class, dan CSS dari prototipe, lalu ganti sumber datanya dengan Engine API. `opentick.css` tidak diubah.
- Tambahkan keadaan kosong, memuat, gagal, dan engine terputus sesuai `design.md` Bab 9.4.
- Lampirkan perbandingan dengan screenshot acuan di 1440×860 dan 390×844 (`design.md` Bab 10).

_Rincian lain diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

- UI menampilkan status bot dari engine apa adanya dan tidak menyalakan bot saat aplikasi dibuka.
- Event Gate, Risk, dan SAKSI tidak punya sakelar.
- Mematikan bot yang memegang posisi meminta pilihan, dan posisi manual tidak ikut tertutup.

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
- Laporan `docs/reports/P14-05.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
