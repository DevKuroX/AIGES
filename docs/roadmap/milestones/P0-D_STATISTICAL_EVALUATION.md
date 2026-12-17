# Milestone M-P0-D — Statistical Evaluation

| Atribut | Nilai |
|---|---|
| Fase | P0-D |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-C (Technical PASS dan Simulation Assumption Validity) |
| Acuan | PRD Bab 8.6, 12.4, 12.5, 13.2, 13.3 · ARCHITECTURE Bab 11.3 |

## 1. Tujuan

Menguji secara out-of-sample dan bebas data-snooping apakah jalur mendalam punya bukti edge setelah biaya (PRD Bab 12.4).

## 2. Requirement

- **Utama:** `FR-EVIDENCE-03`, `FR-SAKSI-08`
- **Dependensi:** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-SAKSI-01` s.d. `FR-SAKSI-07`

## 3. Keputusan yang harus ditutup

`OD-08` — seluruh angka `[menunggu keputusan]` di `SP-01` s.d. `SP-08` ditetapkan owner sebelum evaluasi. Agent tidak boleh menetapkan angka ini.

## 4. Entry criteria

- M-P0-C lulus kedua gerbangnya.
- Protokol pra-registrasi (hipotesis, baseline pembanding, jendela in/out-of-sample, metode CI, koreksi multiple testing, threshold) dikunci dan di-hash sebelum evaluasi.

## 5. Deliverables

1. Protokol pra-registrasi terkunci.
2. Trial registry append-only berisi semua percobaan, termasuk yang gagal.
3. Laporan evaluasi statistik reproducible.
4. Keputusan per kombinasi versi engine × strategi: `PASS`, `INCONCLUSIVE`, atau `FAIL`.

## 6. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| Pra-registrasi | Hash dan timestamp protokol mendahului eksekusi evaluasi |
| `SP-03` | Jumlah kombinasi di laporan cocok dengan trial registry |
| `SP-01` s.d. `SP-08` | Laporan statistik dari ledger P0-C dengan seed deterministik |
| Sensitivitas | Kesimpulan diuji di bawah asumsi biaya/slippage lebih konservatif |

## 7. Exit criteria

Laporan terbit dengan salah satu status sah. `PASS` membuka diskusi promosi ke P1; `INCONCLUSIVE` mempertahankan fase riset dan perekaman; `FAIL` menghentikan promosi (PRD Bab 13.3).

## 8. Kondisi gagal

- **BLOCKED:** M-P0-C belum lulus atau `OD-08` belum ditetapkan.
- **FAIL:** kriteria `SP-01` s.d. `SP-08` tidak terpenuhi, atau ditemukan kebocoran data atau perubahan threshold sesudah melihat hasil.
- **INCONCLUSIVE:** sampel di bawah minimum atau periode belum mencakup lebih dari satu kondisi regime.

## 9. Ditunda

Calibration Lab, Monte Carlo, Strategy Lab, Drift Monitor (P1.3); angka promosi tahap demo/canary/live bila belum ditetapkan (sebelum P2).

## 10. Definition of Done

- [ ] M-P0-C lulus.
- [ ] `OD-08` ditetapkan owner.
- [ ] Protokol dikunci sebelum evaluasi; trial registry lengkap.
- [ ] Laporan statistik reproducible terbit dengan status jujur.
