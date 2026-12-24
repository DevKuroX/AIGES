# Batch P0B-14 — Kalibrasi gap tanpa bocor masa depan

| Field | Nilai |
|---|---|
| ID | P0B-14 |
| Status | Draft |
| Task | B-04 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/bin/aiges-gapcal.rs, config/, crates/domain/src/config.rs, crates/risk-event/src/gapcal.rs, apps/worker/tests/, docs/reports/P0B-14.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | fix/p0b-14-gap-calibration-pit |
| Laporan | docs/reports/P0B-14.md |

> **Status Draft.** Cakupan, temuan, dan prasyarat sudah ditetapkan (rekonsiliasi 24 Des 2026). Auditor melengkapi rincian Bab 4 dan mutasi sesudah dependensi dan prasyaratnya terpenuhi. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Profil gap untuk periode uji hanya memakai data sebelum periode itu.
- **Masalah:** Profil sekarang memakai seluruh 2019–2026, dan bar sesudah libur dibuang karena berlabel `GAP`.
- **Temuan yang ditutup:** `P0B-03-A6` (High), `AUD-P0-DATA-13` (Medium), `AUD-P0-RESEARCH-17` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-14.md`.
- **Dependensi:** P0A-16 (`Selesai`).
- **Prasyarat owner:** PC menyala; DB hasil P0A-16 ada di PC.
- **Di luar scope:** Mengubah rumus risiko atau kuantil.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Profil periode uji tidak memuat data sesudah batasnya.
  2. Lompatan libur masuk kelompok lintas penutupan.
  3. Kelompok di bawah 100 observasi tetap ditolak.

## 2. Wajib dibaca

`docs/reports/P0B-03-audit.md`; K-10; `docs/reports/phase-audit/P0/DATA.md` (DATA-13)

## 3. Keputusan owner yang berlaku

K-10 (kuantil 99%, minimal 100 observasi per kelompok).

## 4. Pekerjaan

1. Kalibrasi menerima batas akhir data dan menulisnya di profil.
2. Lompatan sesudah libur ikut dihitung.
3. Profil dengan data sesudah awal periode uji ditolak.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: jumlah observasi per kelompok cukup di setiap jendela uji.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| — | _Dilengkapi auditor sebelum naik ke Siap._ | — |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-14.md`.
