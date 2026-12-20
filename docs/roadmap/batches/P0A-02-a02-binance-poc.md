# Batch P0A-02 — A-02 validasi provider crypto: PoC Binance read-only

| Field | Nilai |
|---|---|
| ID | P0A-02 |
| Status | Berjalan |
| Task | A-02 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | research/poc/binance-api/, docs/reports/P0A-02.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-01, P0B-02 |
| Branch | poc/p0a-02-binance-readonly |
| Laporan | docs/reports/P0A-02.md |

Prioritas: P0-A (membuka A-07 adapter crypto, lalu A-09) · Kesulitan: Rendah–sedang · Model kelas B

Risiko dinaikkan dari Low (ROADMAP 4.9) ke High karena ada akses jaringan ke venue di luar daftar OJK dan penilaian lisensi data. Paralel aman: crate PoC mandiri di `research/poc/binance-api/`, bukan anggota workspace, tanpa migrasi.

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Masalah:** P0-A butuh satu jalur data crypto nyata. Owner memakai Binance (keputusan 20 Des 2026), tapi kapabilitas, akses jaringan dari Indonesia, kedalaman histori, bid/ask, dan syarat pemakaian datanya belum terbukti.
- **Tujuan terukur:** tabel kapabilitas lengkap (pola PoC-05 Exness), setiap butir terbukti dengan output atau tercatat "tidak ada".
- **Deliverable:**
  - crate PoC mandiri read-only `research/poc/binance-api/` (sama polanya dengan `research/poc/exness-api/`);
  - `README.md` berisi hasil;
  - `results/*.json` ringkasan (tanpa data mentah);
  - laporan `docs/reports/P0A-02.md`.
- **Kriteria terima:** semua butir Bab 4 punya verdict berbukti. A-02 naik ke `Selesai` hanya bila butir 1–7 PASS **dan** butir 8 (ToS) jelas mengizinkan simpan lokal untuk riset pribadi. Kalau tidak, statusnya `Sebagian` dengan alasan.
- **Dependensi:** Tahap 0 (Selesai). Tidak butuh A-01/A-06.
- **Di luar scope:** API key, akun, endpoint privat, order apa pun, adapter produksi (itu A-07), Indodax (cadangan).

## 2. Wajib dibaca

- PRD `OD-05`, `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-11`, Bab 10 (data), `NFR-01`
- ROADMAP A-02, A-07, PoC-05 (contoh format hasil)
- `research/poc/exness-api/README.md` (pola laporan kapabilitas)
- **Dokumentasi resmi Binance Spot API dan arsip `data.binance.vision`.** Semua fakta endpoint, batas request, dan format dikutip dari dokumen resmi beserta URL dan tanggal akses. Jangan dari ingatan.

## 3. Keputusan owner yang berlaku

1. Binance adalah kandidat utama A-02; Indodax cadangan (20 Des 2026).
2. Tanpa API key dan tanpa akun: hanya endpoint publik dan arsip publik.
3. Instrumen uji: `BTCUSDT` dan `ETHUSDT` spot.
4. Tidak mengakali blokir jaringan. Kalau `api.binance.com` atau `data.binance.vision` diblokir ISP, catat bukti (resolusi DNS, halaman blokir), coba lewat Tailscale DNS seperti Exness, dan laporkan. Jangan pakai proxy/VPN pihak ketiga.

## 4. Pekerjaan (setiap butir: verdict + bukti)

1. **Akses jaringan:** resolusi DNS dan HTTPS ke REST, WS, dan arsip, dari PC owner (dengan dan tanpa Tailscale DNS).
2. **Metadata dan batas request:** `exchangeInfo` (tick size, lot step, min notional, status simbol) dan aturan rate limit resmi (berat request, header penggunaan). Tentukan limiter dengan headroom ≤ 0,75 seperti Exness.
3. **Kedalaman histori candle:** bar 1d dan 1h paling awal yang tersedia untuk kedua simbol, lewat REST dan arsip. Bandingkan 1 bulan REST vs arsip (jumlah bar, OHLC identik, checksum arsip bila disediakan).
4. **Bid/ask:**
   - Apakah ada histori bid/ask spot (cek dokumentasi dan arsip)?
   - Kalau tidak ada, rekam `bookTicker` WS selama **≥ 30 menit** (crypto 24/7, bisa kapan saja). Laporkan laju update/detik, spread median/p99, dan reconnect.
5. **Kualitas:** duplikat, bar hilang, OHLC tidak valid, `ask < bid`, zona waktu (harus UTC, dibuktikan dari dokumen).
6. **Revisi:** tarik ulang rentang yang sama dengan jeda ≥ 1 jam, lalu bandingkan digest.
7. **Kalender:** sesi 24/7 dan jadwal maintenance yang diumumkan (sumber resmi), sebagai masukan A-10.
8. **Syarat pemakaian data (ToS):** temukan dokumen resmi yang mengatur pemakaian data pasar publik. Kutip pasal yang relevan (simpan lokal, riset pribadi, redistribusi, produk komersial) dengan URL dan tanggal. **Tidak boleh menyimpulkan izin yang tidak tertulis.** Kalau tidak jelas, nilainya INCONCLUSIVE dan butuh konfirmasi owner.
9. **Catatan regulasi:** Binance.com tidak ada di daftar platform berizin OJK. Catat faktanya beserta sumber resmi, tanpa opini hukum. Dampaknya untuk P2 (eksekusi) dicatat sebagai risiko, bukan blocker A-02.

## 5. Test dan uji mutasi

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Parser candle menukar urutan kolom open/close | Unit test dengan fixture struktur resmi |
| M2 | Limiter mengabaikan berat request | Unit test limiter |
| M3 | `ask < bid` diterima | Unit test kualitas |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | OD-05 (crypto) dan FR-DATA-01/02/11 dipetakan ke butir Bab 4 | NOT RUN |
| C — PoC | Bab 4 butir 1–9 | NOT RUN |
| D — Implementation | Crate PoC: fmt, clippy `-D warnings`, test, mutasi | NOT RUN |
| F — Evidence | Kutipan dokumen resmi + URL; tanpa data mentah di repo; `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- README PoC berisi tabel kapabilitas dengan verdict per butir.
- STATUS dan ROADMAP A-02 diperbarui sesuai bukti (Selesai / Sebagian + alasan). Hasil butir 7 dicatat sebagai masukan A-10.
- Rekomendasi: Binance lanjut ke A-07, atau beralih ke cadangan, dengan alasan berbukti.
