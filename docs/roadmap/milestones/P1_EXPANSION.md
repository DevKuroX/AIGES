# Milestone M-P1 — Expansion

| Atribut | Nilai |
|---|---|
| Fase | P1 (gelombang P1.1–P1.5) |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-D (`PASS`, atau keputusan eksplisit owner atas ruang lingkup pembukaan P1) |
| Acuan | PRD Bab 7.4–7.12, 8, 9, 12.5, 12.6, 13.2 · ARCHITECTURE Bab 5, 6, 9, 11, 12 |

## 1. Tujuan

Memperdalam cakupan adapter, research, evidence, operasional, client, dan kontrol keselamatan di atas fondasi P0 yang sudah terbukti (PRD Bab 13.2).

## 2. Gelombang dan requirement

Gelombang dikerjakan berurutan. Pemetaan requirement ke gelombang ada di ROADMAP Bab 6 dan diulang di sini sebagai daftar kerja:

| Gelombang | Fokus | Requirement |
|---|---|---|
| **P1.1** Adapter coverage | Adapter forex, bursa saham, crypto berikutnya; evaluasi SAKSI per pasar | `FR-BOT-16`, `FR-BOT-17` |
| **P1.2** Research expansion | `CandidateLifecycle`, strategy library, Strategy Builder, router, sentimen sebagai hipotesis, varian exit, status pasar | `FR-RESEARCH-03`, `08`, `11`–`15`, `18`–`20`; `FR-RISK-07`; `FR-EVENT-04`, `06`; `FR-DATA-07` |
| **P1.3** Calibration, evidence, drift | Calibration/Strategy Lab, replay lab, Monte Carlo, drift, rekam jejak terverifikasi (lokal), cermin trader, nilai dari diam, edge per provider, peluang akun bertahan | `FR-DATA-08`; `FR-SAKSI-09`–`11`, `13`–`15`, `16` (lokal), `17`–`19`; `FR-RISK-13`; `FR-UX-06` |
| **P1.4** Engine API, client, mode pengguna | Engine API, client Tauri, Control Center, alert, mode Master/Beginner, level otomasi L0–L1, mode belajar | `FR-PLAT-02`, `FR-PLAT-03` (client); `FR-BOT-11`, `12`, `14`, `15`, `21`; `FR-UX-02` (L0–L1), `FR-UX-04`, `FR-UX-05`; `NFR-08` |
| **P1.5** Dry-run safety | Token, kill switch, emergency exit, rekonsiliasi, worker posisi, startup fail-closed, dry-run anti-bypass | `FR-RISK-08`, `10`–`12`, `14`; `FR-BOT-03`, `06`–`10`, `13`; `FR-SAKSI-12` |

NFR phase-gated (`NFR-03`, `06`, `09`–`14`) diselesaikan sebelum fitur terkaitnya aktif.

## 3. Keputusan yang harus ditutup

`OD-02`, `OD-04`, `OD-07`, `OD-09`, `OD-11`, `OD-12`, `OD-13`, `OD-16`, `OD-19`; `TO-04`, `TO-05`, `TO-06`. Angka kontrak promosi (`PR-02`, `PR-04`) sebelum demo.

## 4. Entry criteria

- Gerbang P0 lulus dan tercatat.
- Prioritas adapter berikutnya dan keputusan terbuka gelombang yang akan dikerjakan sudah ditetapkan.

## 5. Deliverables per gelombang

1. **P1.1:** adapter dengan contract test dan laporan SAKSI per pasar.
2. **P1.2:** lifecycle kandidat, library dengan ≥2 strategi berlaporan terpisah, spesifikasi Strategy Builder, router dengan snapshot alasan, laporan uji hipotesis sentimen/varian.
3. **P1.3:** laporan kalibrasi dan drift, rantai hash ledger dan alat verifikasi, laporan cermin trader, nilai dari diam, edge per provider, estimasi peluang akun bertahan.
4. **P1.4:** Engine API berversi, client Tauri (Windows, Linux, Android), Control Center tanpa jalur order, level otomasi L0–L1, mode per tahap Master, mode belajar.
5. **P1.5:** laporan dry-run anti-bypass dan kontrol keselamatan.

## 6. Validasi dan evidence

Mengikuti acceptance setiap requirement di PRD dan kriteria kelompok PRD Bab 12.6. Hasil uji hipotesis yang tidak menambah edge out-of-sample dicatat sebagai hasil sah.

## 7. Exit criteria

1. Kontrol keselamatan pra-eksekusi (P1.5) lulus tanpa celah.
2. Fitur yang diaktifkan lulus acceptance-nya dan tidak melanggar pemisahan riset–eksekusi.
3. Tidak ada strategi aktif yang melewati kontrak promosi (`PR-01` s.d. `PR-06`).

## 8. Kondisi gagal

- **BLOCKED:** gerbang P0 belum lulus atau adapter gagal contract test.
- **FAIL:** jalur order melewati Risk; token kedaluwarsa/duplikat diterima; kill switch gagal; komponen riset atau UI memegang kredensial atau jalur order; hipotesis tanpa tambahan edge diaktifkan.
- **INCONCLUSIVE:** sampel belum cukup untuk kesimpulan.

## 9. Ditunda

Eksekusi nyata, L2–L3, full-auto Beginner, server lisensi, rilis bertanda tangan, adapter Exness/MT5 (M-P2).

## 10. Definition of Done

- [ ] Gerbang P0 lulus.
- [ ] Gelombang P1.1–P1.5 selesai dengan evidence per requirement.
- [ ] Dry-run anti-bypass dan kontrol keselamatan lulus.
- [ ] Tidak ada eksekusi live yang diaktifkan pada fase ini.
