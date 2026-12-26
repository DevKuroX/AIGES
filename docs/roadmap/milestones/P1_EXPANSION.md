# Milestone M-P1 — Expansion

| Atribut | Nilai |
|---|---|
| Fase | P1 (gelombang P1.1–P1.5) |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-D (`PASS`, atau keputusan eksplisit owner atas ruang lingkup pembukaan P1) |
| Acuan | PRD Bab 7.4–7.12, 8, 9, 12.5, 12.6, 13.2 · ARCHITECTURE Bab 5, 6, 9, 11, 12 |

## 1. Tujuan

Memperdalam cakupan adapter, research, evidence, operasional, client, dan kontrol keselamatan di atas fondasi P0 yang sudah terbukti (PRD Bab 13.2).

## 2. MVP

Client Tauri di Windows dan Android menampilkan Discovery, Signal Card, dan laporan SAKSI dari engine lewat Engine API, dengan level otomasi L0–L1 dan koreksi per tahap; dry-run anti-bypass lulus. Belum ada order nyata.

## 3. Gelombang dan requirement

Gelombang dikerjakan berurutan. Pemetaan requirement ke gelombang ada di ROADMAP Bab 8 dan diulang di sini sebagai daftar kerja:

| Gelombang | Fokus | Requirement |
|---|---|---|
| **P1.1** Adapter coverage | Adapter forex, bursa saham, crypto berikutnya; evaluasi SAKSI per pasar; failover provider; perekaman metadata berita (wajib, K-43) | `FR-BOT-16`, `FR-BOT-17`, `FR-DATA-09`, `FR-DATA-13` |
| **P1.2** Research expansion | `CandidateLifecycle`, strategy library, Strategy Builder, router, sentimen sebagai hipotesis, varian exit, status pasar | `FR-RESEARCH-03`, `08`, `11`–`15`, `18`–`20`; `FR-RISK-07`, `23`, `24`; `FR-EVENT-04`, `06`; `FR-DATA-07` (partial scaling pra-rencana dan monitor konflik lintas strategi) |
| **P1.3** Calibration, evidence, drift | Calibration/Strategy Lab, replay lab, Monte Carlo, drift, rekam jejak terverifikasi (lokal), cermin trader, nilai dari diam, edge per provider, peluang akun bertahan | `FR-DATA-08`, `12` (penuh); `FR-SAKSI-09`–`11`, `13`–`15`, `16` (lokal), `17`–`19`, `24`, `25`; `FR-RISK-13`, `22`, `25`; `FR-UX-06`, `07` (CLI) (drawdown fingerprint, atribusi, alert korelasi, adaptive cooldown, skor kesehatan provider, replay mode) |
| **P1.4** Engine API, client, cara pakai | Engine API, client Tauri, Control Center, alert, cara pakai per tahap, level otomasi L0–L1, mode belajar | `FR-PLAT-02`, `FR-PLAT-03` (client); `FR-PLAT-06` (profil koneksi); `FR-BOT-11`, `12`, `14`, `15`, `21`, `29` (tiket dan peringatan, tanpa order nyata); `FR-SAKSI-23` (UI heatmap); `FR-UX-01` (tampilan), `FR-UX-02` (L0–L1), `FR-UX-04`, `FR-UX-05`, `FR-UX-07` (UI replay); `NFR-08` |
| **P1.5** Dry-run safety | Token, kill switch, emergency exit, rekonsiliasi, worker posisi, startup fail-closed, dry-run anti-bypass | `FR-RISK-08`, `10`–`12`, `14`; `FR-BOT-03`, `06`–`10`, `13`; `FR-SAKSI-12`; `FR-RISK-18` (runtime) |

NFR phase-gated (`NFR-03`, `06`, `09`–`14`) diselesaikan sebelum fitur terkaitnya aktif.

Requirement penyelarasan v0.15 yang jatuh di P1 (ROADMAP Bab 4.8) sudah dipetakan ke gelombang di atas: `FR-DATA-13` → P1.1; `FR-RISK-23`, `FR-RISK-24` → P1.2; `FR-DATA-12` (penuh), `FR-SAKSI-24`, `FR-SAKSI-25`, `FR-RISK-22`, `FR-RISK-25`, `FR-UX-07` (CLI) → P1.3; `FR-SAKSI-23` (UI), `FR-UX-07` (UI) → P1.4. Matriks traceability rinci dibuat saat P1 dibuka.

## 4. Keputusan yang harus ditutup

`OD-02`, `OD-04`, `OD-06` (sumber berita), `OD-07`, `OD-09`, `OD-11`, `OD-12`, `OD-13`, `OD-14` (ditutup 26 Des 2026, K-43), `OD-16` (ditutup 20 Des 2026, K-1: Android hanya client), `OD-19`; `TO-04`, `TO-05` (padanan `TO-05` = `ADR-029` `PROPOSED`), `TO-06`. Angka kontrak promosi (`PR-02`, `PR-04`) sebelum demo.

## 5. Entry criteria

- Gerbang P0 lulus dan tercatat.
- Prioritas adapter berikutnya dan keputusan terbuka gelombang yang akan dikerjakan sudah ditetapkan.

## 6. Task

ROADMAP Bab 4.6: epic `P1-E1` s.d. `P1-E5`, dipecah menjadi task S/M/L saat P1 dibuka. Ditambah `A-13` (metadata berita, batch P11-03, K-43), yang selesai sebelum P12-04.

## 7. Boleh dan tidak boleh

**Boleh:**

- Membangun Engine API, client, notifikasi, dan approval yang belum mengirim order nyata.
- Menambah adapter dan strategi sesuai gelombang.
- Menguji hipotesis baru dengan trial registry.

**Tidak boleh:**

- Mengirim order nyata atau mengaktifkan L2/L3.
- Membiarkan UI mengakses database atau logika internal engine secara langsung.
- Memberi komponen riset kredensial broker atau jalur order, atau memberi UI kredensial broker.
- Mengaktifkan hipotesis yang tidak menambah edge out-of-sample.
- Memakai berita untuk memicu atau mengubah entry sebelum P12-04 membuktikan kontribusinya (K-43).
- Membangun layar UI yang tidak ada di prototipe `docs/ui/reference/` dan belum disetujui owner (K-20).

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables per gelombang

1. **P1.1:** adapter dengan contract test dan laporan SAKSI per pasar; rekaman metadata berita dengan waktu pertama diterima.
2. **P1.2:** lifecycle kandidat, library dengan ≥2 strategi berlaporan terpisah, spesifikasi Strategy Builder, router dengan snapshot alasan, laporan uji hipotesis sentimen/varian.
3. **P1.3:** laporan kalibrasi dan drift, rantai hash ledger dan alat verifikasi, laporan cermin trader, nilai dari diam, edge per provider, estimasi peluang akun bertahan.
4. **P1.4:** Engine API berversi, client Tauri (Windows, Linux, Android), Control Center, tiket order manual tanpa pengiriman nyata, level otomasi L0–L1, koreksi per tahap, mode belajar.
5. **P1.5:** laporan dry-run anti-bypass dan kontrol keselamatan.

## 9. PoC wajib

- PoC-03 build core Android (sebelum `P1-E4`).
- PoC-04 client Tauri Android ↔ engine dan notifikasi (sebelum `P1-E4`).

## 10. Validasi dan evidence

Mengikuti acceptance setiap requirement di PRD dan kriteria kelompok PRD Bab 12.6. Hasil uji hipotesis yang tidak menambah edge out-of-sample dicatat sebagai hasil sah.

**Jenis evidence wajib** (RULES Bab 4.1): test otomatis, contract test Engine API, bukti UI, demo alur pengguna, dry-run anti-bypass, review desain.

**Bukti UI:** Wajib. Screenshot setiap halaman dalam status normal, kosong, error, dan loading, di Windows, Linux, dan Android. Dibandingkan dengan `docs/ui/reference/screens/` dan dicek terhadap design.md Bab 9 dan 10, disimpan sesuai RULES Bab 4.1.

## 11. Exit criteria

1. Kontrol keselamatan pra-eksekusi (P1.5) lulus tanpa celah.
2. Fitur yang diaktifkan lulus acceptance-nya dan tidak melanggar pemisahan riset–eksekusi.
3. Tidak ada strategi aktif yang melewati kontrak promosi (`PR-01` s.d. `PR-06`).

## 12. Kondisi gagal

- **BLOCKED:** gerbang P0 belum lulus atau adapter gagal contract test.
- **FAIL:** jalur order melewati Risk; token kedaluwarsa/duplikat diterima; kill switch gagal; komponen riset memegang kredensial atau jalur order; UI memegang kredensial broker atau mengirim order tanpa lewat Engine API; hipotesis tanpa tambahan edge diaktifkan.
- **INCONCLUSIVE:** sampel belum cukup untuk kesimpulan.

## 13. Ditunda

Eksekusi nyata, L2–L3, full-auto, server lisensi, rilis bertanda tangan, adapter Exness/MT5 (M-P2).

## 14. Definition of Done

- [ ] Gerbang P0 lulus.
- [ ] Gelombang P1.1–P1.5 selesai dengan evidence per requirement.
- [ ] Metadata berita (`FR-DATA-09`) terekam dan terbukti sebelum P12-04 (K-43).
- [ ] Dry-run anti-bypass dan kontrol keselamatan lulus.
- [ ] Tidak ada eksekusi live yang diaktifkan pada fase ini.
