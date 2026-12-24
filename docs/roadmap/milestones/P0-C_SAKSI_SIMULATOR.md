# Milestone M-P0-C — SAKSI Simulator

| Atribut | Nilai |
|---|---|
| Fase | P0-C |
| Status | **NOT STARTED** untuk fondasi universal |
| Dependensi milestone | M-P0-A, M-P0-B |
| Acuan | PRD Bab 7.7, 8.1, 8.6, 8.6.1, 12.2, 12.3, 13.2 · ARCHITECTURE Bab 8.3, 11 |

## 1. Tujuan

Jalur mendalam dinilai SAKSI menurut kontrak `SAKSI-C01` s.d. `SAKSI-C15`; dua kelas lain menyelesaikan bukti operasional sampai evidence (PRD Bab 13.2).

## 2. MVP

Run SAKSI atas sinyal M-P0-B menghasilkan laporan expectancy setelah biaya untuk jalur mendalam—dua kohor Primary dan counterfactual terpisah—dan rekonstruksi independen dari ledger menghasilkan angka yang identik.

## 3. Requirement

- **Utama:** `FR-EVIDENCE-01`, `FR-EVIDENCE-04`, `FR-SAKSI-01` s.d. `FR-SAKSI-07`, `FR-SAKSI-20` s.d. `FR-SAKSI-22`, `FR-SAKSI-23` (desain heatmap), `FR-RISK-18` (simulasi), `FR-RISK-20`, `NFR-05`
- **Dependensi:** `FR-EVIDENCE-02`, `FR-EVIDENCE-03`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-RISK-16`, `FR-RISK-17`, `FR-RISK-19`, `FR-RESEARCH-21`, `FR-RESEARCH-22`, `FR-EVENT-03`

## 4. Keputusan yang harus ditutup

`OD-03`, `OD-15` (model fill data bar; sebagian diputuskan, sisa: batas sensitivitas), `OD-22`, `OD-23`.

## 5. Entry criteria

- Task boleh mulai saat dependensi teknisnya `Selesai` (K-16). M-P0-C dinyatakan lulus hanya sesudah M-P0-A dan M-P0-B lulus.
- Kontrak asumsi fill, latency, slippage, dan model biaya berversi terdokumentasi (PRD `SAKSI-C01` s.d. `C15`, diselaraskan v0.14).
- Suite uji sintetis yang berlaku terkunci dengan expected result dari evaluator referensi (C-07).

## 6. Task

ROADMAP Bab 4.4: `C-01` s.d. `C-09`.

## 7. Boleh dan tidak boleh

**Boleh:**

- Menjalankan varian sensitivitas yang dilabeli sebagai varian.
- Menerapkan kebijakan fill yang lebih konservatif daripada kontrak.

**Tidak boleh:**

- Memakai skenario TP-dulu sebagai expectancy utama.
- Mengecualikan hasil ambigu atau unfilled dari laporan.
- Menggabungkan counterfactual ke expectancy sinyal eksekutabel.
- Memakai biaya nol tanpa bukti ketentuan provider.
- Mengubah perilaku simulator tanpa menaikkan versi simulator.
- Mengklaim edge (milik M-P0-D).

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables

1. Simulator SAKSI dan portfolio simulation minimum (`SAKSI-C12`) dengan manifest berversi.
2. Evidence Ledger append-only tanpa record yatim.
3. Suite test: golden replay, oracle (long/short, gap melewati SL, TP/SL satu candle, rollover/swap, penghentian kuotasi, corporate action, unfilled, overlap dan soft/hard stop, isolasi kohor Primary, event exit, kualitas tick, risiko gabungan, cluster, stres), mutation, sensitivitas fill/biaya, dan kecocokan 100% dengan expected result suite uji sintetis (`FR-SAKSI-22`).
4. Laporan Technical PASS dan laporan Simulation Assumption Validity yang terpisah.
5. Laporan evidence operasional dua kelas non-mendalam.

## 9. PoC wajib

- Tidak ada PoC baru.

## 10. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `TP-03`, `TP-04`, `TP-05` | Hasil suite oracle dan portfolio |
| `TP-07` | Rekonstruksi independen dari ledger cocok 100% |
| `TP-09` | Laporan alur operasional tiga kelas |
| `TP-10` | Laporan jalur mendalam (snapshot, proposal, SAKSI, MFE/MAE, expectancy setelah biaya) |
| `SAV-01` s.d. `SAV-03` | Laporan asumsi dan hasil sensitivity sweep, termasuk proporsi ambigu dan unfilled |
| `FR-SAKSI-07` | Pemeriksaan integritas dua arah |

**Jenis evidence wajib** (RULES Bab 4.1): test otomatis, golden replay, mutation test (SL-first dibalik, biaya dinolkan, gap diabaikan), oracle test kasus tepi, sensitivity sweep, review asumsi oleh owner.

**Bukti UI:** Tidak ada UI di milestone ini. Bukti berupa laporan SAKSI, manifest, dan hasil rekonstruksi.

## 11. Exit criteria

1. `TP-01` s.d. `TP-10` terpenuhi; exit operasional dan exit mendalam dilaporkan terpisah.
2. `SAV-01` s.d. `SAV-03` terpenuhi dan direview terpisah dari Technical PASS.

## 12. Kondisi gagal

- **BLOCKED:** M-P0-A/M-P0-B belum lulus atau asumsi fill/biaya belum disepakati.
- **FAIL:** selisih golden replay atau rekonstruksi; record yatim; skenario TP-dulu dipakai sebagai expectancy utama; biaya diabaikan; gap dianggap keluar tepat di SL; pelanggaran master rules dalam simulasi portofolio.
- **INCONCLUSIVE:** proporsi ambigu/unfilled terlalu dominan untuk menilai kualitas simulasi pada resolusi data yang ada.

## 13. Ditunda

Statistical PASS (M-P0-D); varian exit dan entry (P1.2); Calibration Lab, Monte Carlo, Strategy Lab, Drift Monitor (P1.3).

## 14. Definition of Done

- [ ] M-P0-A dan M-P0-B lulus.
- [ ] Simulator dan portfolio accounting deterministik dengan manifest berversi.
- [ ] Ledger append-only tanpa record yatim dan lolos rekonstruksi independen.
- [ ] Suite test Bab 8 lulus dengan evidence tersimpan.
- [ ] Laporan Technical PASS dan Simulation Assumption Validity terbit terpisah, tanpa klaim edge.
