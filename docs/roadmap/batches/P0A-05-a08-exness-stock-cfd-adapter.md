# Batch P0A-05 — A-08 adapter saham: CFD saham US Exness di kontrak universal

| Field | Nilai |
|---|---|
| ID | P0A-05 |
| Status | Draft |
| Task | A-08 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/, apps/worker/src/runner.rs, docs/reports/P0A-05.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-05-a08-exness-stock-cfd-adapter |
| Laporan | docs/reports/P0A-05.md |

> **Status Draft.** Diubah dari BEI/TICMI ke CFD saham US Exness (keputusan owner 21 Des 2026, ROADMAP 3.5 K-7). Dilengkapi auditor setelah hasil P0A-04 keluar. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Masalah / tujuan:** backfill dan normalisasi CFD saham US lewat adapter Exness yang sudah ada (A-06) ke kontrak universal, dengan label kelas aset saham, sesi saham, dan label bias survivorship.
- **Dependensi (harus `Selesai` di STATUS):** A-06, dan data CFD saham bisa diambil (`P0A-04-F1` tertutup). A-03 (batch P0A-04) memberi daftar simbol
- **Keputusan owner yang dibutuhkan:** daftar simbol saham awal (dari rekomendasi P0A-04)
- **Prasyarat owner:** PoC histori H1 lewat MT5 di laptop ([`research/poc/mt5-history/README.md`](../../../research/poc/mt5-history/README.md), K-29), lalu keputusan owner soal sumber data saham dan adapter di P0. PoC Alpaca ([`research/poc/alpaca-history/README.md`](../../../research/poc/alpaca-history/README.md), K-39) adalah jalur kedua untuk data riset; eksekusi tetap CFD Exness. Isi batch ini masih ditulis untuk Trading API dan ditulis ulang sesudah keputusan itu
- **Temuan yang ditutup:** `P0A-04-F1` (High), `P0A-04-F3` (Low: jendela sesi hanya dari entri `enabled`, bukan dari panjang array)
- **Di luar scope:** mengganti saham dengan indeks US (K-17)
- **Kriteria terima:** acceptance FR-EVIDENCE-01 untuk kelas saham; digest stabil seperti A-06.

## 2. Wajib dibaca

- PRD: FR-EVIDENCE-01, FR-DATA-01, FR-DATA-02
- ARCHITECTURE: Bab 7–8
- ROADMAP: A-08, Bab 3.5; laporan P0A-04

## 3. Keputusan owner yang berlaku

_Diisi saat batch naik ke Siap._

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

_Diisi saat batch naik ke Siap._

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance FR-EVIDENCE-01 kelas saham | NOT RUN |
| B — Design | Batas crate, kontrak universal | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test, mutasi | NOT RUN |
| E — System | Regresi A-06, BEI (kode lama tetap), sintetis | NOT RUN |
| F — Evidence | `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS; A-08 di STATUS dan ROADMAP menjadi `Selesai`; laporan ter-commit.
