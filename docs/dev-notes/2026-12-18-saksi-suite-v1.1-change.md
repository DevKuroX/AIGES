# Dev Note: Perubahan Suite SAKSI v1.1

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Status | **Proposed Change.** Keputusan isi disetujui owner, 18 Des 2026. Belum menggantikan suite v1. D-04a dicatat di PRD v0.14 Bab 8.5 dan `FR-RISK-19`; pertanyaan S-1 s.d. S-4 menjadi `OD-22` |
| Suite dasar | v1, terkunci ([rancangan suite](2026-12-18-saksi-synthetic-suite-design.md), commit `4467a64`, PR #20). Dokumen v1 tidak diubah oleh catatan ini |
| Evaluator | [`tests/saksi_reference/`](../../tests/saksi_reference/README.md); hasil P-11 bertanda `suite_version: 1.1-proposed` di [`EXPECTED.md`](../../tests/saksi_reference/EXPECTED.md) |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |

## 1. Status komponen

| Komponen | Status |
|---|---|
| Suite v1 | Terkunci, tidak diubah. Semua expected result v1 identik sebelum dan sesudah perubahan ini (diperiksa per file) |
| Suite v1.1 | Proposed Change |
| P-11 | Skenario dan expected result tersedia di evaluator. Belum "lulus": lulus berarti SAKSI/Risk Engine menghasilkan angka yang sama, dan itu belum ada |
| OD-03 | Tetap terbuka: nilai M, budget stres portfolio, dan metodologi parameter produksi |
| Implementasi SAKSI Rust | Belum diizinkan |

## 2. Klarifikasi keputusan v1

| ID | Klarifikasi |
|---|---|
| O-9 | `below_zone` / `above_zone` hanya metadata kualitas eksekusi. Harga fill tidak diubah dan trade tidak dibuang atau diperlakukan berbeda dalam statistik |
| O-10 | Forecast nol mempertahankan arah. Tidak menghasilkan reversal dan tidak menghasilkan exit event |
| O-12 | R memakai `planned_risk` saat sizing. R saat fill dicatat di kolom terpisah dan tidak dicampur dalam satu statistik |

## 3. D-04 dipecah

| Bagian | Isi | Ketergantungan |
|---|---|---|
| D-04a | Kontrak `stressed_risk`, sizing, dan profil gap berversi | Dapat diuji dengan data sintetis (P-11) |
| D-04b | Kalibrasi parameter G | Membutuhkan data historis |

### 3.1 D-04a — Kontrak

Profil stres per instrumen: instrumen, `gap_points` (G), sumber, versi, `valid_from`, `valid_until`.

Harga keluar stres:

- Long: `SL − G − slippage`
- Short: `SL + G + slippage`

`stressed_risk` per lot untuk proposal baru:

- Long: `(entry_terburuk − SL + G + slippage) × nilai_point + komisi_pulang_pergi`
- Short: `(SL − entry_terburuk + G + slippage) × nilai_point + komisi_pulang_pergi`

Semua besaran dalam satuan harga, kontrak, dan mata uang akun yang konsisten.

Sizing:

```text
Lot_planned   = Budget_planned  / PlannedRiskPerLot
Lot_stressed  = Budget_stressed / StressedRiskPerLot      Budget_stressed = M × Budget_planned
Lot_aggregate = (Budget_stress_portfolio − current_loss − Σ stressed_forward_posisi_terbuka) / StressedRiskPerLot
Lot_final     = floor_ke_step( min(Lot_planned, Lot_stressed, Lot_aggregate) )
```

Bila `Lot_final` di bawah lot minimum: `REJECT`. Tidak ada pembulatan ke atas.

M dan `Budget_stress_portfolio` adalah parameter OD-03. Nilai di fixture adalah nilai uji sintetis, bukan kebijakan.

### 3.2 RK-02 — Stres agregat

- Proposal baru: hitung `planned_risk` dan `stressed_risk`, terapkan kedua batas sizing, lalu periksa sisa budget stres portfolio.
- Posisi terbuka: `stressed_forward` = jarak dari harga keluar sekarang (bid untuk long, ask untuk short) ke harga keluar stres, ditambah komisi sisi keluar, memakai profil G yang berlaku. Floating loss tidak dihitung lagi karena sudah ada di `current_loss` (equity). Planned risk awal dari harga entry tidak diulang.
- Batas P0: pemeriksaan ini hanya membatasi penerimaan posisi baru. Ia tidak memaksa penutupan posisi lama. Penanganan posisi lama yang melanggar batas adalah kebijakan manajemen risiko tersendiri.
- Pemeriksaan `planned` agregat RK-02 (sisa kapasitas hard limit) tetap berlaku terpisah, diuji P-03.

### 3.3 Fail-closed

| Kondisi | Keputusan | Dasar |
|---|---|---|
| Profil G untuk instrumen proposal tidak ada atau kedaluwarsa | `REJECT` | O-7: data yang spesifik satu proposal |
| Profil G untuk posisi terbuka tidak ada atau kedaluwarsa | `HALT` | RK-08: exposure akun tidak dapat dihitung |
| Dua profil berlaku bersamaan untuk satu instrumen | Evaluator menolak (`Undecided`) | Lihat Bab 6 |

Masa berlaku profil: `valid_from ≤ waktu_keputusan < valid_until`.

### 3.4 D-04b — Kalibrasi G

Data gap historis menjadi dasar, tetapi kuantil tinggi saja bukan angka yang cukup. Metodologi wajib mencatat:

- definisi gap dan periode pengukurannya;
- sesi penutupan dan pembukaan pasar;
- instrumen dan provider;
- kuantil yang dipilih;
- jumlah observasi;
- periode data;
- versi profil dan tanggal berlaku.

Untuk forex, gap akhir pekan dipisahkan dari pergerakan selama sesi aktif.

G bukan jaminan kerugian maksimum. Gap aktual dapat lebih besar dari profil; `actual_simulated_risk` tetap dicatat apa adanya (`FR-RISK-02`).

## 4. Skenario P-11

Parameter bersama: `SYN.A` (nilai point $1/lot), equity $10.000, risiko 1% (budget planned $100), M = 2 (budget stres $200), entry terburuk 110050, SL 109800, slippage 2 point, komisi $3,50/lot/sisi, step dan minimum lot 0,01. Planned per lot = (250 + 2) + 7 = $259.

| Kasus | Konstruksi | Expected |
|---|---|---|
| P-11a | G = 0 | 0,38 lot, batas `planned` |
| P-11b | G = 300; stressed per lot $559 | 0,35 lot, batas `stressed` |
| P-11b' | Seperti P-11b, posisi short | 0,35 lot, batas `stressed` |
| P-11c | G = 20000; stressed per lot $20.259 | `REJECT`, di bawah lot minimum |
| P-11d | Budget stres portfolio $500; tiga posisi long 0,30 lot tanpa floating loss, bid 109900, G = 300; masing-masing `stressed_forward` $121,65 (total $364,95) | Sisa $135,05 → 0,24 lot, batas `aggregate` |
| P-11d' | Seperti P-11d, tetapi posisi dibuka di 110000 (floating −$90, current loss $90) | Sisa $45,05 → 0,08 lot. Menghitung dari entry akan memberi `REJECT`; itu hitung ganda |
| P-11e | Profil instrumen proposal kedaluwarsa | `REJECT` |
| P-11f | Salah satu posisi terbuka tanpa profil | `HALT` |

Angka resmi ada di `EXPECTED.md`. Hitungan tangan ada di `test_ref.py` (kelas `StressV11`).

Mutasi evaluator yang dibuktikan tertangkap: stres posisi terbuka dihitung dari entry; G diabaikan untuk posisi terbuka; lot minimum diabaikan; batas stres diabaikan; masa berlaku profil diperlonggar. Ini mutasi terhadap evaluator, bukan bagian dari 17 mutasi wajib untuk SAKSI.

## 5. Dependency map tambahan

| Aturan | Skenario |
|---|---|
| D-04a rumus stres dan sizing | P-11a s.d. P-11d' |
| RK-02 stres agregat | P-11d, P-11d', P-11f |
| Fail-closed profil | P-11e, P-11f |
| O-7 REJECT di bawah lot minimum | P-11c |

## 6. Pertanyaan terbuka

| No | Pertanyaan | Perilaku evaluator saat ini |
|---|---|---|
| S-1 | O-2 menetapkan ketidakpastian swap masuk `stressed_risk`, tetapi rumus D-04a tidak memuat suku swap. Tambahkan suku swap stres, atau tetapkan bahwa swap ditangani terpisah? | Tanpa swap, sesuai rumus yang disetujui |
| S-2 | Pembedaan `REJECT` (profil proposal) dan `HALT` (profil posisi terbuka) adalah tafsiran agent dari O-7 dan RK-08 | Dipakai |
| S-3 | Dua profil berlaku bersamaan untuk satu instrumen: tolak sebagai konfigurasi tidak valid, atau pakai versi terbaru? | `Undecided` |
| S-4 | G statis per instrumen, atau bergantung pada kondisi (misalnya hanya bila posisi melewati penutupan pasar)? | Statis |

Suite v1.1 dapat dikunci setelah S-1 s.d. S-4 diputuskan.
