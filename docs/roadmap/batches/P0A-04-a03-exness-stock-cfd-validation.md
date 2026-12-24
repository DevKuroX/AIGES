# Batch P0A-04 — A-03 validasi saham: CFD saham US di Exness (read-only)

| Field | Nilai |
|---|---|
| ID | P0A-04 |
| Status | Selesai |
| Task | A-03 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | research/poc/exness-api/, research/p0-a/exness-stock-cfd/, docs/reports/P0A-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-03 |
| Branch | poc/p0a-04-exness-stock-cfd |
| Laporan | docs/reports/P0A-04.md |

Prioritas: P0-A (kelas saham P0) · Kesulitan: Rendah–sedang · Model kelas B

Aturan kerja umum: [`README.md`](README.md) Bab 5.

**Kalau berjalan paralel dengan P0A-03:** keduanya memakai akun Exness yang sama, dan batas request berlaku per akun. Jangan menjalankan probe REST batch ini bersamaan dengan backfill Exness P0A-03.

## 1. MVP

- **Masalah:** keputusan owner 21 Des 2026 (ROADMAP 3.5, K-7): kelas saham P0 adalah **CFD saham US di Exness**, bukan BEI/TICMI. Belum terbukti apakah CFD saham tersedia di akun demo, seberapa dalam historinya, bagaimana jam sesinya, dan apa batasannya.
- **Tujuan terukur:** tabel kapabilitas CFD saham (pola PoC-05), setiap butir dengan verdict berbukti.
- **Deliverable:**
  - perluasan read-only PoC `research/poc/exness-api/` (subcommand baru, tanpa endpoint order);
  - `research/p0-a/exness-stock-cfd/README.md` + `summary.json` (tanpa data mentah);
  - laporan `docs/reports/P0A-04.md`.
- **Dependensi:** PoC-05 dan A-06 (Selesai).
- **Di luar scope:** adapter produksi (A-08, batch P0A-05), BEI/TICMI (dicabut dari P0), endpoint privat selain yang sudah dipakai PoC-05, dan order.

## 2. Wajib dibaca

- ROADMAP Bab 3.5 (K-7), A-03, A-08; PRD `OD-05`, `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-11`
- `research/poc/exness-api/README.md` (PoC-05, pola dan perintahnya), `crates/data/src/providers/exness/`
- Laporan A-06 (`docs/reports/legacy/2026-12-21-a11-live-forex.md`, bagian backfill)

## 3. Keputusan owner yang berlaku

1. Saham P0 = CFD saham US Exness (K-7). Kode BEI/IDX lama tetap ada sebagai test regresi dan tidak dihapus.
2. Hanya akun demo, read-only, tanpa order.
3. **Bias survivorship wajib dilabeli:** daftar CFD hanya berisi saham yang masih tersedia sekarang, jadi saham yang pernah delisting/dihapus dari daftar tidak ada di histori. Label ini ikut ke setiap dataset saham.

## 4. Pekerjaan (setiap butir: verdict + bukti)

1. **Ketersediaan:** daftar instrumen kategori saham di akun demo (jumlah, contoh simbol, `calc_mode`/kategori). Kalau tidak ada sama sekali → verdict FAIL dan **berhenti**; laporkan untuk keputusan owner.
2. **Pilih 5 simbol likuid** (mis. AAPL, MSFT, NVDA, AMZN, TSLA bila tersedia; kalau tidak, 5 yang tersedia), lalu ambil kondisi instrumen: `digits`, contract size, lot min/step, margin, swap, `trade_sessions`.
3. **Kedalaman histori:** bar H1 dan D1 paling awal untuk 5 simbol, jumlah bar, dan celah di luar jam sesi.
4. **Jam sesi dan zona waktu:** `trade_sessions` (UTC, sesuai bukti OpenAPI F-34) dibandingkan dengan jam bursa US, termasuk perpindahan DST US (Maret/November) bila histori mencakupnya.
5. **Bid/ask:** apakah candle menyediakan bid dan ask (seperti forex), plus spread median per simbol.
6. **Corporate action:** cari bukti penyesuaian dividen/split di CFD (lompatan harga pada tanggal split yang diketahui, atau dokumentasi Exness). Laporkan apa adanya, tanpa asumsi.
7. **Revisi:** tarik ulang rentang yang sama dengan jeda ≥ 1 jam, bandingkan digest.
8. **Batas request:** pastikan limiter A-06 cukup (0× 429).
9. **Bias survivorship:** catat jumlah simbol saat ini, dan apakah ada cara mengetahui simbol yang pernah dihapus (biasanya tidak ada; nyatakan eksplisit).

## 5. Test dan uji mutasi

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Filter kategori saham ikut meloloskan forex/indeks | Unit test filter dengan fixture struktur nyata |
| M2 | Bar di luar sesi tidak ditandai | Unit test klasifikasi sesi |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | OD-05 (saham) dan FR-DATA-01/02/11 dipetakan ke butir §4 | PASS |
| C — PoC | Butir 1–9: 1, 2, 8, 9 PASS; 3, 4, 5 FAIL (404 MARKET_INSTRUMENT_NOT_FOUND / trading_disabled); 6 INCONCLUSIVE; 7 NOT RUN | FAIL |
| D — Implementation | PoC: fmt, clippy `-D warnings`, test, mutasi | PASS |
| F — Evidence | Angka dari program; tanpa data mentah/nomor akun; `secret-scan` lulus | PASS |

## 7. Selesai bila

- Tabel kapabilitas lengkap dengan verdict per butir.
- A-03 di STATUS dan ROADMAP: `Selesai` bila butir 1–5 dan 7–8 PASS (butir 6 dan 9 boleh berupa keterbatasan yang dilabeli). Kalau tidak, `Sebagian` dengan alasan.
- Rekomendasi isi batch P0A-05 (adapter saham).
