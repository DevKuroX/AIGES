# Milestone M-P0-D — Statistical Evaluation

| Atribut | Nilai |
|---|---|
| Fase | P0-D |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-C (Technical PASS dan Simulation Assumption Validity) |
| Acuan | PRD Bab 8.6, 12.4, 12.5, 13.2, 13.3 · ARCHITECTURE Bab 11.3 |

## 1. Tujuan

Menguji secara out-of-sample dan bebas data-snooping apakah jalur mendalam punya bukti edge setelah biaya (PRD Bab 12.4).

## 2. MVP

Satu laporan statistik terkunci untuk satu kombinasi strategi × adapter jalur mendalam, dengan status PASS, INCONCLUSIVE, atau FAIL yang dapat direproduksi dari ledger dan protokol pra-registrasi.

## 3. Requirement

- **Utama:** `FR-EVIDENCE-03`, `FR-SAKSI-08`
- **Dependensi:** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-SAKSI-01` s.d. `FR-SAKSI-07`

## 4. Keputusan yang harus ditutup

`OD-08` — seluruh angka `[menunggu keputusan]` di `SP-01` s.d. `SP-08` ditetapkan owner sebelum evaluasi. Agent tidak boleh menetapkan angka ini.

## 5. Entry criteria

- Evaluasi statistik (D-03 dan seterusnya) baru berjalan sesudah M-P0-C lulus kedua gerbangnya (PRD 13.3 butir 2). Penyusunan protokol D-02 boleh mulai saat D-01 dan B-11 `Selesai` (K-16).
- Protokol pra-registrasi (hipotesis, baseline pembanding, jendela in/out-of-sample, metode CI, koreksi multiple testing, threshold) dikunci dan di-hash sebelum evaluasi.

## 6. Task

ROADMAP Bab 4.5: `D-01` s.d. `D-05`.

## 7. Boleh dan tidak boleh

**Boleh:**

- Melaporkan hasil negatif atau tidak meyakinkan sebagai hasil sah.
- Menjalankan analisis sensitivitas yang lebih konservatif.

**Tidak boleh:**

- Agent menetapkan angka ambang `OD-08`.
- Mengubah hipotesis, baseline, atau threshold sesudah melihat hasil.
- Memakai data uji untuk memilih parameter yang kemudian dinilai di data yang sama.
- Menyembunyikan percobaan yang gagal dari trial registry.

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables

1. Protokol pra-registrasi terkunci.
2. Trial registry append-only berisi semua percobaan, termasuk yang gagal.
3. Laporan evaluasi statistik reproducible.
4. Keputusan per kombinasi versi engine × strategi: `PASS`, `INCONCLUSIVE`, atau `FAIL`.

## 9. PoC wajib

- Tidak ada PoC baru.

## 10. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| Pra-registrasi | Hash dan timestamp protokol mendahului eksekusi evaluasi |
| `SP-03` | Jumlah kombinasi di laporan cocok dengan trial registry |
| `SP-01` s.d. `SP-08` | Laporan statistik dari ledger P0-C dengan seed deterministik |
| Sensitivitas | Kesimpulan diuji di bawah asumsi biaya/slippage lebih konservatif |

**Jenis evidence wajib** (RULES Bab 4.1): test otomatis dengan seed deterministik, golden replay laporan, review protokol oleh owner sebelum evaluasi.

**Bukti UI:** Tidak ada UI di milestone ini. Bukti berupa protokol ber-hash, trial registry, dan laporan statistik.

## 11. Exit criteria

Laporan terbit dengan salah satu status sah. `PASS` membuka diskusi promosi ke P1; `INCONCLUSIVE` mempertahankan fase riset dan perekaman; `FAIL` menghentikan promosi (PRD Bab 13.3).

## 12. Kondisi gagal

- **BLOCKED:** M-P0-C belum lulus atau `OD-08` belum ditetapkan.
- **FAIL:** kriteria `SP-01` s.d. `SP-08` tidak terpenuhi, atau ditemukan kebocoran data atau perubahan threshold sesudah melihat hasil.
- **INCONCLUSIVE:** sampel di bawah minimum atau periode belum mencakup lebih dari satu kondisi regime.

## 13. Ditunda

Calibration Lab, Monte Carlo, Strategy Lab, Drift Monitor (P1.3); angka promosi tahap demo/canary/live bila belum ditetapkan (sebelum P2).

## 14. Definition of Done

- [ ] M-P0-C lulus.
- [ ] `OD-08` ditetapkan owner.
- [ ] Protokol dikunci sebelum evaluasi; trial registry lengkap.
- [ ] Laporan statistik reproducible terbit dengan status jujur.
