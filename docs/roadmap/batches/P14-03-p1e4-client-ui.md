# Batch P14-03 — P1.4 client Tauri: kerangka, chart, tiket order, status engine

| Field | Nilai |
|---|---|
| ID | P14-03 |
| Status | Draft |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/, docs/reports/P14-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-03-p1e4-client-ui |
| Laporan | docs/reports/P14-03.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

## 1. MVP

- **Masalah / tujuan:** P1.4 client Tauri: kerangka, chart, tiket order, status engine. Isi task dan acceptance ada di ROADMAP (P1-E4) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P14-01, P14-02
- **Keputusan owner yang dibutuhkan:** OD-07 (framework frontend)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-PLAT-03, FR-PLAT-06, FR-BOT-15, FR-BOT-21, FR-BOT-29 (tiket dan peringatan)
- ARCHITECTURE: ARCHITECTURE Bab 6.2, ADR-039
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P1-E4; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-19, K-20, K-22. K-21 untuk tiket order.

## 4. Pekerjaan

Layar acuan: `desktop-01` sampai `03`, `desktop-12`, `desktop-14`, `desktop-15`, `android-01` sampai `03`, `android-12` sampai `15`.

- Kerangka aplikasi: header, alat gambar, panel kanan, panel bawah, lapisan penuh, dan menu bawah HP.
- Chart, indikator, alat gambar, alarm, dan replay dari `terminal.js`.
- Tiket order dengan ukuran dari risiko dan peringatan batas. Pengiriman nyata dimatikan sampai P21-04.
- Layar System: status layanan dan profil koneksi.
- Salin markup, class, dan CSS dari prototipe, lalu ganti sumber datanya dengan Engine API. `opentick.css` tidak diubah.
- Tambahkan keadaan kosong, memuat, gagal, dan engine terputus sesuai `design.md` Bab 9.4.
- Lampirkan perbandingan dengan screenshot acuan di 1440×860 dan 390×844 (`design.md` Bab 10).

_Rincian lain diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

- Tiket di atas batas risiko menampilkan peringatan dan dialog konfirmasi. Tombol kirim hanya mati untuk kondisi `FR-BOT-29` butir b.
- Tidak ada panggilan yang mengirim order nyata di P1.
- Engine terputus mematikan order dan menampilkan jam data terakhir.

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
- Laporan `docs/reports/P14-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
