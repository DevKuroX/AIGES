# STATUS — Tracker task AIGES

Satu-satunya tempat untuk melihat **kondisi aktual setiap task**: mana yang sudah, sebagian, belum, menunggu keputusan, atau terhalang, beserta alasannya. Dibuat atas keputusan owner 20 Des 2026.

- **Daftar kerja dan isi task** tetap ada di [`ROADMAP.md`](ROADMAP.md) Bab 4 dan 6. File ini tidak mengubah scope.
- **Unit kerja** ada di [`batches/`](batches/README.md): 1 batch = 1 file = 1 branch = 1 PR = 1 sesi agen.
- **Laporan** setiap batch ter-commit di [`docs/reports/`](../reports/README.md).
- **Diperbarui di setiap PR.** Batch yang mengubah status task wajib memperbarui barisnya di sini (dan kolom status/evidence ROADMAP). CI `roadmap-status` gagal bila ada task ROADMAP tanpa baris, status tidak sah, alasan kosong, atau status di sini berbeda dengan kata pertama sel status ROADMAP.

**Status yang sah:** `Selesai` · `Sebagian` · `Berjalan` · `Belum mulai` · `Menunggu keputusan` · `Terhalang` · `Tidak diperlukan`. Selain `Selesai` dan `Belum mulai`, kolom **Alasan** wajib diisi. Untuk `Belum mulai`, kolom Alasan menyebut apakah task **bisa mulai** sekarang dan apa yang ditunggu.

Terakhir disinkronkan: 20 Des 2026, main `df64e6f` (PR #59).

## Ringkasan

| Fase | Selesai | Sebagian | Belum mulai | Menunggu keputusan | Tidak diperlukan |
|---|---|---|---|---|---|
| Tahap 0 — Penyelarasan kode | 18 | 2 | 0 | 0 | 1 |
| P0-A — Data Foundation | 4 | 3 | 6 | 0 | 0 |
| P0-B — Research Baseline | 1 | 1 | 8 | 1 | 0 |
| P0-C — SAKSI | 0 | 1 | 8 | 0 | 0 |
| P0-D — Statistical Evaluation | 0 | 0 | 4 | 1 | 0 |
| P1 — Expansion | 0 | 0 | 5 | 0 | 0 |
| P2 — Execution | 0 | 0 | 5 | 0 | 0 |
| PoC wajib | 4 | 2 | 4 | 0 | 1 |

## Antrean batch

Detail dan aturan di [`batches/README.md`](batches/README.md). Paralel hanya untuk pasangan yang saling dideklarasikan di header batch (dicek CI).

| Batch | Task | Risiko | Status | Bisa paralel dengan | Catatan |
|---|---|---|---|---|---|
| [P0A-01](batches/P0A-01-a11-live-forex.md) | A-11 (+ PoC-05 #8) | Critical | Siap | — | Hanya saat pasar forex buka; utamakan 15:00–17:00 WIB |
| [P0A-02](batches/P0A-02-a02-binance-poc.md) | A-02 | High | Siap | P0B-01 atau P0B-02 | PoC read-only, tanpa API key |
| [P0B-01](batches/P0B-01-b09-forecast-contract.md) | B-09 | Critical | Siap | P0A-02 | Kontrak forecast/gerbang dan keluarga sinyal |
| [P0B-02](batches/P0B-02-b07-research-jobs.md) | B-07 | High | Siap | P0A-02 | Job research per kelas pasar dan registry tim |

## Gerbang keputusan owner

Isi keputusan ada di PRD Bab 15.2 dan ARCHITECTURE Bab 17. Tabel ini hanya menunjukkan apa yang tertahan.

| ID | Status | Yang tertahan |
|---|---|---|
| OD-01 | Ditutup dengan keterbatasan (20 Des) | — |
| OD-03 | Terbuka (angka dipakai sebagai asumsi eksplorasi berlabel) | Angka final master rules; validasi SAKSI |
| OD-05 | Sebagian (Exness ditutup; crypto: Binance kandidat; saham: TICMI/BEI belum) | A-02, A-03 |
| OD-06 | Terbuka | A-10 (kalender ekonomi), B-05 |
| OD-08 | Terbuka | D-01 |
| OD-14 | Terbuka | A-13 |
| OD-15 | Sebagian diputuskan | C-01 |
| OD-16 | Ditutup (K-1) | — |
| OD-17 | Terbuka (arah EWMAC 16/64 ada) | B-01, B-02, B-11 |
| OD-18 | Terbuka | Kebijakan dataset historis per pasar |
| OD-21 | Terbuka | Strategi signal reversal ditolak fail-closed di Risk Tier 1 |
| OD-22 | Terbuka | B-04b (stres agregat, swap dalam stres) |
| OD-23 | Terbuka | B-04b (rugi harian, kebijakan hard stop) |
| TO-02 | Sebagian (desktop Windows ACCEPTED, headless terbuka) | Secret di VPS headless |
| TO-06 | Interim | Lokasi klien provider bersama |
| TO-07 | Ditutup (PoC-10, `.atks`) | — |

## Task

### Tahap 0 — Penyelarasan kode

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| T0-01 | Putuskan ADR-030 s.d | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-02 | PoC-01 throughput rekaman tick | — | Sebagian | — | PR #37; PoC-01/PoC-10 | PoC-01 kini Selesai lewat PoC-10 (format `.atks`, 728.676 tick/dtk di PC owner). Owner tinggal menutup T0-02 sebagai Selesai |
| T0-03 | domain: identitas berlapis (instrumen kanonis, listing, venue, provid… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-04 | domain: observasi, semantik harga, basis bar, jenis volume | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-05 | domain: enum Availability dan DataQuality terpisah | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-06 | domain + saksi-stats: arah short | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-07 | domain: timestamp lengkap bertipe UTC (decision_time, recorded_at) | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-08 | Tipe desimal untuk harga, lot, dan uang di semua crate | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-09 | Market Profile sebagai spesifikasi; nilai teramati jadi derived | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-10 | Loader konfigurasi TOML berversi ber-hash; master rules dari konfigur… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-11 | Model biaya universal (spread bid/ask, komisi per lot, swap) dari kon… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-12 | Trait MarketDataAdapter + capability declaration; parser BEI menjadi… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-13 | Trait Strategy + registry; pullback IDX di belakang trait; TP dari st… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-14 | Market Clock dari kalender di database | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-15 | Skema SQLite universal dengan migrasi berversi | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-16 | Engine host: job runner, kontrak job/report, mode daemon | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-17 | Fixture sintetis untuk test end-to-end tanpa data provider | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-18 | PoC-02 build engine Windows dan jalan sebagai Windows Service | — | Sebagian | — | PoC-02 README | Langkah PoC-02 a–e (install, crash, restart OS tanpa login) butuh admin dan restart oleh owner |
| T0-19 | PoC-03 build core untuk target Android | — | Tidak diperlukan | — | K-1 | Android hanya client tanpa engine (K-1, 20 Des 2026) |
| T0-20 | CI otomatis: build, test, clippy | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-21 | PoC-09 migrasi SQLite buatan sendiri | — | Selesai | — | ROADMAP Bab 4.1 | — |

### P0-A — Data Foundation

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| A-01 | Validasi provider forex (lisensi, bid/ask, gap, DST, biaya) terhadap… | — | Selesai | — | PoC-05 README | — |
| A-02 | Validasi venue/provider crypto | Low · Paralel · C | Belum mulai | P0A-02 | — | Bisa mulai: batch P0A-02 (PoC Binance read-only, keputusan owner 20 Des) |
| A-03 | Validasi provider saham, termasuk lisensi BEI/TICMI | Low · Paralel · C | Belum mulai | — | — | Belum bisa mulai: owner perlu konfirmasi tertulis lisensi non-display TICMI/BEI, kedalaman histori, saham delisted (OD-05) |
| A-04 | PoC-05 kapabilitas data dan eksekusi Exness Trader API | — | Sebagian | — | PoC-05 README | ToS Exness Trader API belum dikonfirmasi owner (F-14); uji revisi data (#6) belum terukur |
| A-05 | Pilih instrumen contoh dan adapter jalur mendalam (arah owner: forex… | — | Selesai | — | PRD 15.4 | — |
| A-06 | Adapter forex | Critical · Single · A | Selesai | — | PR #51; bukti limiter `docs/reports/legacy/2026-12-21-a11-live-forex.md` | — |
| A-07 | Adapter crypto | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu A-02 |
| A-08 | Adapter saham divalidasi ulang di kontrak universal | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu A-03 |
| A-09 | Registry dan Market Profile berversi tiga kelas | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu A-07 dan A-08 |
| A-10 | Kalender/availability per venue atau deferred_no_provider | High · Paralel · B | Sebagian | — | PR #55, #56 | Venue crypto belum ada (A-02) dan kalender ekonomi menunggu OD-06 |
| A-11 | Price Recorder di engine daemon dengan deteksi gap, rekaman bertingka… | Critical · Single · A | Sebagian | P0A-01 | PR #54, #55, #56 | Bukti live forex 7 major ≥ 60 menit saat pasar buka belum ada (batch P0A-01) |
| A-12 | Audit secret dan packaging | High · Paralel · B | Selesai | — | PR #57 | — |
| A-13 | Metadata berita (opsional) | Low · Paralel · C | Belum mulai | — | — | Belum bisa mulai: menunggu A-09; opsional (OD-14) |

### P0-B — Research Baseline

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| B-01 | Spesifikasi tertulis 1–2 strategi awal, dikunci versinya | Critical · Single · A | Menunggu keputusan | — | — | OD-17 (spesifikasi strategi final; arah EWMAC 16/64 sudah ada) dan M-P0-A belum lulus |
| B-02 | Implementasi strategi awal di registry | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu B-01 |
| B-03 | Market Discovery: snapshot prioritas/non-prioritas, Top Mover, evalua… | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu A-09 |
| B-04 | Risk Tier 1: sizing desimal (planned dan stressed), batas margin, net… | Critical · Single · A | Sebagian | — | PR #58 | B-04a selesai; B-04b (rugi harian, risiko gabungan, stres agregat) menunggu OD-22 dan OD-23 |
| B-05 | Event Gate per profile | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu A-10 Selesai |
| B-06 | Trade Proposal hipotetis dan data Signal Card per akun | Low · Paralel · C | Belum mulai | — | — | Belum bisa mulai: menunggu B-04 Selesai |
| B-07 | Job research per kelas pasar; registry tim/peran | High · Paralel · B | Belum mulai | P0B-02 | — | Bisa mulai: batch P0B-02 |
| B-08 | Validator anti-lookahead, dedup, umur sinyal | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu B-02 |
| B-09 | Kontrak forecast/gerbang, keluarga sinyal, dan penggabungan forecast… | Critical · Single · A | Belum mulai | P0B-01 | — | Bisa mulai: batch P0B-01 |
| B-10 | Kontrak event exit (validitas, urutan, idempotensi) dan pencatatannya… | High · Paralel · B | Selesai | — | PR #59 | — |
| B-11 | Dokumen pra-registrasi baseline: parameter, universe, periode IS/OOS,… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu B-01 |

### P0-C — SAKSI

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| C-01 | Fill berbasis sisi bid/ask, latency, jenis order, event exit, timeout… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-02 | Portfolio simulation minimum dengan daily loss berboundary, drawdown… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-03 | Integritas ledger dua arah dan rekonstruksi independen | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-04 | Suite oracle, mutation test, sensitivity sweep; implementasi cocok 10… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-05 | Laporan Technical PASS dan Simulation Assumption Validity terpisah | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-06 | Evidence operasional dua kelas non-mendalam | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-07 | Suite uji sintetis tiga kelompok dan evaluator referensi independen | — | Sebagian | — | `tests/saksi_reference/` | Desain v1 terkunci + evaluator Python tersedia; implementasi Rust yang cocok 100% dikerjakan di C-01..C-04 |
| C-08 | Kualitas tick, celah feed, dan pemisahan biaya terobservasi/estimasi… | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |
| C-09 | Laporan counterfactual per gerbang dan per asal instrumen | Low · Paralel · C | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-B / C-01 |

### P0-D — Statistical Evaluation

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| D-01 | Owner menetapkan angka ambang statistik | — | Menunggu keputusan | — | — | OD-08: owner menetapkan angka ambang Statistical PASS |
| D-02 | Protokol pra-registrasi terkunci dan trial registry (memakai B-11 unt… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-C dan D-01 |
| D-03 | Block bootstrap, walk-forward, koreksi multiple testing | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-C dan D-01 |
| D-05 | Benchmark nol: random entry dan buy-and-hold ber-vol-target dengan bi… | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-C dan D-01 |
| D-04 | Laporan statistik dan keputusan PASS/INCONCLUSIVE/FAIL | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-C dan D-01 |

### P1 — Expansion

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| P1-E1 | P1.1 Adapter coverage | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E2 | P1.2 Research expansion: lifecycle, strategy library, Strategy Builde… | High · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E3 | P1.3 Calibration, evidence, drift, fitur pembeda | High · Paralel · B | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E4 | P1.4 Engine API, client Tauri (Windows, Linux, Android), UI/UX, mode… | High · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E5 | P1.5 Dry-run safety | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu M-P0-D |

### P2 — Execution

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| P2-E1 | Adapter Exness Trader API dan state machine order | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu P1 |
| P2-E2 | Bridge MT4/MT5 (opsional), manajemen akun MT5 Managed/Attach (FR-BOT-… | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu P1 |
| P2-E3 | Level otomasi L2–L3 dan full-auto Beginner | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu P1 |
| P2-E4 | Server lisensi, rilis bertanda tangan, EULA | High · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu P1 |
| P2-E5 | Demo → canary → live dengan otorisasi owner per tahap | Critical · Single · A | Belum mulai | — | — | Belum bisa mulai: menunggu P1 |

### PoC wajib

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| PoC-01 | Apakah SQLite cukup untuk merekam tick tanpa format biner khusus? | — | Selesai | — | PoC-10 README | — |
| PoC-02 | Apakah engine dapat di-build dan berjalan sebagai Windows Service? | — | Sebagian | — | PoC-02 README | Sama dengan T0-18: langkah a–e butuh admin dan restart OS oleh owner |
| PoC-03 | Apakah core dapat di-build untuk Android? | — | Tidak diperlukan | — | K-1 | Android hanya client (K-1) |
| PoC-04 | Apakah client Tauri 2 Android dapat terhubung ke engine dan menerima… | — | Belum mulai | — | — | Belum waktunya: dibutuhkan sebelum P1-E4 |
| PoC-05 | Apa kapabilitas nyata Exness Trader API? | — | Sebagian | P0A-01 | PoC-05 README | #8 WS ticks ≥ 30 menit saat pasar buka (batch P0A-01), #6 uji revisi, ToS Exness (F-14) |
| PoC-06 | Berapa latensi bridge MT5 di Windows? | — | Belum mulai | — | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
| PoC-07 | Berapa latensi bridge MT5 di Linux lewat Wine? | — | Belum mulai | — | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
| PoC-08 | Apakah pembacaan bersamaan mengganggu perekaman? | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-09 | Apakah migrasi buatan sendiri aman dan dapat diulang? | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-10 | Format penyimpanan tick apa yang memenuhi volume, retensi, dan reprod… | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-11 | Bisakah AIGES mengelola banyak akun MT5 lewat bridge tanpa menyimpan… | — | Belum mulai | — | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
