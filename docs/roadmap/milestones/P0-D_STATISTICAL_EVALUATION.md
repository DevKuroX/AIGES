# Milestone P0-D — Statistical Evaluation

**Status Dokumen:** `BASELINE LOKAL BELUM TER-COMMIT v1.7 — P0 UNIVERSAL FOUNDATION: TIERED EVIDENCE (16 Desember 2026)`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) v0.12 (Bab 5, 7.0, 7.3 `FR-SAKSI-08`, Bab 11.2, 11.3, 13, 14 #8) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) v0.11 (Bab 5, 8, 13, `ADR-022`–`ADR-024`, `ADR-026`, `ADR-027`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-D`
- **Name:** Statistical Evaluation & Out-of-Sample Proof
- **Phase:** `P0-D`
- **Status:** `NOT STARTED` *(menunggu P0-C Technical PASS + Simulation Assumption Validity + penguncian threshold P0-D)*
- **Dependencies:** `M-P0-C` (`Technical PASS` + `Simulation Assumption Validity`)
- **Requirement utama (matriks PRD Bab 7.8):** `FR-EVIDENCE-03`, `FR-SAKSI-08`
- **Dependensi requirement P0 (bukan klaim penyelesaian milestone ini):** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-SAKSI-01`, `FR-SAKSI-02`, `FR-SAKSI-03`, `FR-SAKSI-04`, `FR-SAKSI-05`, `FR-SAKSI-06`, `FR-SAKSI-07`

---

## 2. Goal

Menguji secara statistik, out-of-sample, dan bebas data-snooping apakah jalur mendalam adapter utama memiliki bukti nilai yang cukup setelah biaya, dengan batas sampel/asumsi simulasi eksplisit. Dua kelas lain tidak wajib Statistical PASS pada P0 dan hasil operasionalnya tidak digabung sebagai bukti edge.

---

## 3. MVP Definition

- Dokumen pra-registrasi eksperimen yang terkunci **sebelum** melihat data uji: dataset & split in-sample/out-of-sample (walk-forward), baseline pembanding, metode confidence interval berkelompok (*block-bootstrap* per tanggal/periode), dan koreksi *multiple testing*.
- **Trial registry** append-only yang mencatat seluruh percobaan/kombinasi yang pernah dijalankan (termasuk eksperimen gagal) agar denominator multiple testing jujur.
- **6 Metrik Inti P0-D (wajib sebelum atribusi lanjutan):** (1) **Net expectancy** setelah biaya dalam R, (2) **Confidence interval** (block-bootstrap memperhitungkan korelasi antar-sinyal), (3) **Drawdown**, (4) **OOS degradation**, (5) **Trade/sample sufficiency**, dan (6) **Multiple-testing adjustment**.
- **Atribusi 6 dimensi** (versi engine, pattern, regime, sesi, kelas event, market condition) diposisikan sebagai **analisis diagnostik tambahan**, bukan syarat mutlak seluruh subgroup kecil menghasilkan kesimpulan statistik.
- Seluruh angka threshold `Statistical PASS` tetap **`OPEN DECISION`** yang ditetapkan pengguna; agent dilarang mengarang threshold saat implementasi.

---

## 4. Scope

- Penguncian pra-uji seluruh protokol evaluasi dan threshold `Statistical PASS` (`OPEN DECISION` yang wajib disetujui pengguna di `PRD Bab 11.2` & `Bab 14 #8` sebelum pengujian dimulai).
- Pelaksanaan evaluasi walk-forward/out-of-sample multi-periode/multi-regime dan evaluasi discovery pada hasil SAKSI P0-C.
- Pengukuran expectancy setelah biaya dalam R dengan confidence interval memperhitungkan ketergantungan antar-sinyal, degradasi OOS vs IS, konsentrasi profit antar sub-periode, max drawdown, proporsi ambigu/unfilled, dan atribusi performa (per instrumen, versi engine, pattern, regime, sesi, kelas event, market condition; Primary Signal Quality dan Primary Portfolio-Constrained terpisah, korelasi USD tidak dihitung bukti independen penuh).

---

## 5. Allowed

- Out-of-sample evaluation dan walk-forward validation pada jendela terkunci.
- Robustness tests dan sensitivity analysis terhadap variasi asumsi biaya, slippage, dan resolusi ambiguitas.
- Multiple-testing controls atas seluruh kombinasi yang diuji dalam trial registry.
- Performance attribution dan perbandingan terhadap baseline terkunci pra-uji.
- Menyimpulkan secara sah bahwa **edge tidak terbukti (`FAIL`)** atau **sampel belum cukup (`INCONCLUSIVE`)**.

---

## 6. Prohibited

- **Dilarang menetapkan threshold `Statistical PASS` secara sepihak oleh agent** (`PRD Bab 11.2 & 14 #8` berstatus `OPEN DECISION`).
- **Dilarang mengubah threshold, baseline pembanding, atau jendela uji setelah melihat hasil** tanpa mencatat perubahan sebagai eksperimen baru di atas data out-of-sample yang belum tersentuh.
- **Dilarang menghapus eksperimen gagal dari trial registry** atau mengecilkan denominator multiple testing.
- **Dilarang menyamakan profit positif (atau winrate tinggi) dengan `Statistical PASS`.**
- **Dilarang mengecualikan hasil `ambigu-konservatif`** agar metrik tampak lulus (`PRD Bab 11.2 #7`).
- **Dilarang memakai bootstrap i.i.d. per trade** yang mengabaikan ketergantungan antar-sinyal pada tanggal/periode sama (`PRD Bab 11.2 #2`).
- **Dilarang menganggap `Statistical PASS` sebagai jaminan profit masa depan** atau izin otomatis eksekusi live.

---

## 7. Dependencies

- `M-P0-C` lulus **Technical PASS** dan memiliki laporan **Simulation Assumption Validity** yang diterima.
- **OPEN DECISION wajib ditutup pengguna sebelum evaluasi dijalankan:** seluruh angka `[menunggu keputusan]` di `PRD Bab 11.2` dan `Bab 11.3` (sampel minimum per pattern dan per regime/sesi, tingkat kepercayaan CI, batas konsentrasi profit sub-periode, batas degradasi OOS, batas drawdown).

---

## 8. Entry Criteria

- `M-P0-C` berstatus `PASS` pada kedua gerbangnya (`Technical PASS` + `Simulation Assumption Validity`).
- Seluruh threshold `Statistical PASS` (`PRD Bab 11.2`) ditetapkan tertulis oleh pengguna.
- Protokol pra-registrasi (hipotesis, baseline, jendela IS/OOS, metode CI, koreksi multiple testing) dikunci dan dicatat hash/versinya sebelum evaluasi OOS dieksekusi.

---

## 9. Deliverables

1. Dokumen **Pre-Registration Protocol** terkunci (dataset, split IS/OOS, baseline, metode statistik, dan threshold yang disetujui pengguna).
2. **Trial Registry** append-only berisi seluruh eksperimen (berhasil maupun gagal) beserta manifest dan hash konfigurasi.
3. **Statistical Evaluation Report** reproducible (expectancy net-of-cost dalam R + block-bootstrap CI, perbandingan baseline, koreksi multiple testing, degradasi OOS, stabilitas sub-periode, drawdown, proporsi ambigu/unfilled, dan atribusi 6 dimensi).
4. Keputusan bukti formal per kombinasi versi engine × pattern: `PASS`, `INCONCLUSIVE`, atau `FAIL`.

---

## 10. Validation and Tests

- **Verifikasi pra-registrasi:** timestamp/hash protokol dan baseline mendahului eksekusi evaluasi OOS.
- **Verifikasi kebocoran & trial registry:** parameter/pilihan yang berasal dari data uji ditolak; jumlah kombinasi di laporan cocok 100% dengan seluruh trial di registry.
- **Uji reprodusibilitas statistik:** eksekusi ulang dari Evidence Ledger P0-C + seed deterministik menghasilkan estimasi, CI, dan p-value/koreksi identik.
- **Uji sensitivitas terhadap asumsi P0-C:** memeriksa apakah kesimpulan tetap bertahan di bawah skenario biaya/slippage lebih konservatif dan tetap menyertakan seluruh kasus ambigu.

---

## 11. Evidence Required

- Pre-registration manifest terkunci dan bukti penetapan threshold oleh pengguna.
- Trial registry utuh (termasuk eksperimen gagal).
- Laporan statistik lengkap yang dapat direproduksi langsung dari Evidence Ledger P0-C + dataset P0-A, disertai identitas listing, semantik harga, capability/keterbatasan adapter, versi profile/algoritma, serta catatan eksplisit keterbatasan data historis/PIT dan koreksi sesudah keputusan.

---

## 12. Exit Criteria

1. Seluruh evaluasi berjalan mengikuti protokol pra-registrasi tanpa pelanggaran multiple testing atau kebocoran data.
2. Laporan evaluasi statistik reproducible selesai dengan salah satu status sah:
   - **`PASS` (`Statistical PASS`):** seluruh kriteria `PRD Bab 11.2 #1–#8` terpenuhi untuk jalur mendalam adapter utama pada data multi-periode/multi-regime → membuka gerbang diskusi promosi ke `P1`.
   - **`INCONCLUSIVE`:** jumlah sampel terisi di bawah minimum yang ditetapkan → tetap di fase riset/perekaman sampai sampel cukup.
   - **`FAIL`:** edge tidak terbukti setelah biaya atau runtuh out-of-sample → promosi ke `P1`/`P2` **dihentikan**; revisi hipotesis memulai siklus versi baru tanpa menggeser aturan uji secara post-hoc.

---

## 13. Failure Conditions

- **BLOCKED:** `M-P0-C` belum lulus, atau angka threshold `PRD Bab 11.2` masih `OPEN DECISION`.
- **FAIL:** Expectancy net-of-cost ≤ 0 atau batas bawah CI ≤ 0; kalah dari baseline terkunci; gagal koreksi multiple testing; profit terkonsentrasi melampaui batas satu sub-periode; degradasi OOS atau drawdown melebihi batas; atau ditemukan data leakage / *post-hoc* threshold tampering.
- **INCONCLUSIVE:** Sampel sinyal terisi belum memenuhi batas minimum per pattern/regime/sesi, atau periode uji belum mencakup lebih dari satu kondisi regime global.

---

## 14. Deferred Work

- Calibration Lab (`FR-SAKSI-09`), Monte Carlo stress testing pasca walk-forward (`FR-SAKSI-13`), Strategy Lab (`FR-SAKSI-14`), dan Drift Monitor (`FR-SAKSI-15`) → `M-P1`.
- Penetapan angka promosi tahap demo/canary/live apabila belum seluruhnya diisi saat P0-D → sebelum gerbang `P1`/`P2`.

---

## 15. Definition of Done

- [ ] `M-P0-C` lulus `Technical PASS` dan `Simulation Assumption Validity`.
- [ ] Seluruh threshold `Statistical PASS` (`PRD Bab 11.2`) disetujui pengguna secara eksplisit (tidak dikarang agent).
- [ ] Protokol evaluasi & baseline dikunci sebelum pengujian OOS; trial registry menyimpan 100% percobaan.
- [ ] Evaluasi multi-periode/multi-regime global selesai dengan block-bootstrap CI, multiple-testing correction, dan menyertakan seluruh kasus ambigu.
- [ ] Laporan evaluasi statistik reproducible diterbitkan dengan status jujur (`PASS`, `INCONCLUSIVE`, atau `FAIL`), tanpa klaim jaminan profit masa depan.
