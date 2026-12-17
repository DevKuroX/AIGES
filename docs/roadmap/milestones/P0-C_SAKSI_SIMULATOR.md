# Milestone M-P0-C — SAKSI Simulator

| Atribut | Nilai |
|---|---|
| Fase | P0-C |
| Status | **NOT STARTED** untuk fondasi universal |
| Dependensi milestone | M-P0-A, M-P0-B |
| Acuan | PRD Bab 7.7, 8.1, 8.6, 8.6.1, 12.2, 12.3, 13.2 · ARCHITECTURE Bab 8.3, 11 |

## 1. Tujuan

Jalur mendalam dinilai SAKSI menurut kontrak `SAKSI-C01` s.d. `SAKSI-C13`; dua kelas lain menyelesaikan bukti operasional sampai evidence (PRD Bab 13.2).

## 2. Requirement

- **Utama:** `FR-EVIDENCE-01`, `FR-EVIDENCE-04`, `FR-SAKSI-01` s.d. `FR-SAKSI-07`, `NFR-05`
- **Dependensi:** `FR-EVIDENCE-02`, `FR-EVIDENCE-03`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-EVENT-03`

## 3. Keputusan yang harus ditutup

`OD-03`, `OD-15` (model fill konservatif pada data bar).

## 4. Entry criteria

- M-P0-A dan M-P0-B lulus.
- Kontrak asumsi fill, latency, slippage, dan model biaya berversi terdokumentasi.

## 5. Deliverables

1. Simulator SAKSI dan portfolio simulation minimum (`SAKSI-C12`) dengan manifest berversi.
2. Evidence Ledger append-only tanpa record yatim.
3. Suite test: golden replay, oracle (long/short, gap melewati SL, TP/SL satu candle, rollover/swap, penghentian kuotasi, corporate action, unfilled, overlap dan soft/hard stop, isolasi kohor Primary), mutation, sensitivitas fill/biaya.
4. Laporan Technical PASS dan laporan Simulation Assumption Validity yang terpisah.
5. Laporan evidence operasional dua kelas non-mendalam.

## 6. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `TP-03`, `TP-04`, `TP-05` | Hasil suite oracle dan portfolio |
| `TP-07` | Rekonstruksi independen dari ledger cocok 100% |
| `TP-09` | Laporan alur operasional tiga kelas |
| `TP-10` | Laporan jalur mendalam (snapshot, proposal, SAKSI, MFE/MAE, expectancy setelah biaya) |
| `SAV-01` s.d. `SAV-03` | Laporan asumsi dan hasil sensitivity sweep, termasuk proporsi ambigu dan unfilled |
| `FR-SAKSI-07` | Pemeriksaan integritas dua arah |

## 7. Exit criteria

1. `TP-01` s.d. `TP-10` terpenuhi; exit operasional dan exit mendalam dilaporkan terpisah.
2. `SAV-01` s.d. `SAV-03` terpenuhi dan direview terpisah dari Technical PASS.

## 8. Kondisi gagal

- **BLOCKED:** M-P0-A/M-P0-B belum lulus atau asumsi fill/biaya belum disepakati.
- **FAIL:** selisih golden replay atau rekonstruksi; record yatim; skenario TP-dulu dipakai sebagai expectancy utama; biaya diabaikan; gap dianggap keluar tepat di SL; pelanggaran master rules dalam simulasi portofolio.
- **INCONCLUSIVE:** proporsi ambigu/unfilled terlalu dominan untuk menilai kualitas simulasi pada resolusi data yang ada.

## 9. Ditunda

Statistical PASS (M-P0-D); varian exit dan entry (P1.2); Calibration Lab, Monte Carlo, Strategy Lab, Drift Monitor (P1.3).

## 10. Definition of Done

- [ ] M-P0-A dan M-P0-B lulus.
- [ ] Simulator dan portfolio accounting deterministik dengan manifest berversi.
- [ ] Ledger append-only tanpa record yatim dan lolos rekonstruksi independen.
- [ ] Suite test Bab 5 lulus dengan evidence tersimpan.
- [ ] Laporan Technical PASS dan Simulation Assumption Validity terbit terpisah, tanpa klaim edge.
