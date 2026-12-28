# Opsi penyimpanan keputusan EWMAC (P0B-06, K-54 D-3)

Tanggal: 28 Des 2026. **Status: usulan, belum diputuskan.** Opsi dan rekomendasi di sini buatan auditor (Claude), bukan keputusan owner. Izin owner hanya untuk menulis dokumen ini: tidak ada kode, skema, migrasi, atau implementasi P0B-06 yang dimulai.

Dasar: [`P0B-06`](../roadmap/batches/P0B-06-b02-strategy-impl.md) Bab 4.8, K-54, dan K-55 di [`ROADMAP.md`](../roadmap/ROADMAP.md).

## 1. Ringkasan

| | A. Tanpa migrasi | B. Migrasi tambahan | C. Bangun ulang tabel lama |
|---|---|---|---|
| Perubahan skema | Tidak ada | Tabel baru saja | Tabel lama dan semua yang merujuknya |
| Satu keputusan per akun dan trial | Dijaga DB | Dijaga DB | Dijaga DB |
| Trial tercatat sebelum hitungan, tidak bisa diubah | **Tidak**: isi `jobs` bisa diubah | Ya | Ya |
| Kolom uang rupiah | Berisi `not_applicable` | Berisi `not_applicable` | Kosong |
| Risiko ke data IDX dan SAKSI | Rendah | Rendah | **Tinggi** |
| Rollback | Biner lama bisa membuka DB, dengan batasan (Bab 5) | Pulihkan salinan sebelum upgrade | Pulihkan salinan sebelum upgrade |

**Rekomendasi penulis:** A untuk demo sintetis, lalu B **sebelum** data asli dipakai. Alasannya di Bab 6.

## 2. Kondisi skema saat ini

Skema versi 15 (migrasi `0001` sampai `0015`), dibaca di `bc63dda`.

| Kebutuhan | Yang ada | Kendala |
|---|---|---|
| E1 Keputusan strategi | `evaluated_research_records`: satu baris per `signal_id`, tidak bisa diubah atau dihapus | Lima kolom (`planned_risk_idr`, `stressed_risk_idr`, `allocated_capital_idr`, `net_tp_idr`, `net_rr`) wajib diisi. Tipenya teks tanpa `CHECK`, dan tidak ada kode yang membacanya kembali |
| E2 Keputusan akun | `research_decision_records`: banyak catatan per sinyal, `record_id` unik, tidak bisa diubah atau dihapus | Akun dan trial hanya bisa disimpan di JSON |
| E3 Trial | Tidak ada | — |
| E4 Jalan | `jobs` (dicatat sebelum job berjalan), `job_attempts`, `job_reports` | `jobs` dan `job_attempts` bisa diubah, dan bisa dihapus selama belum punya laporan. `job_reports` tidak bisa diubah, tetapi baru ditulis saat job selesai |
| E5 Event exit | `exit_events`, `exit_event_journal` | Merujuk `evaluated_research_records`, jadi E1 harus punya baris di sana |

**Uji.** Setiap opsi dicoba di SQLite memori dengan migrasi repo yang asli dan data buatan:

| Percobaan | Hasil |
|---|---|
| Keputusan tanpa nilai uang (`NULL`) di tabel lama | Ditolak |
| Keputusan dengan `not_applicable` | Diterima |
| `signal_id` yang sama kedua kali; `INSERT OR REPLACE` | Ditolak |
| Keputusan akun dengan `record_id` dari hash sinyal, akun, dan trial | Diterima |
| Akun dan trial yang sama dengan isi berbeda | Ditolak |
| Akun lain, atau trial lain | Diterima |
| Mengubah atau menghapus keputusan akun | Ditolak |
| Event exit untuk sinyal yang tidak tersimpan | Ditolak |
| Mengubah isi baris `jobs`, juga sesudah laporannya ada | **Diterima** |
| Menghapus baris `jobs` | **Diterima** sebelum laporannya ada, ditolak sesudahnya |

Yang diuji adalah aturan di DB. Kode penulis dan pembacanya belum ada.

## 3. Opsi

### A. Tanpa migrasi

- **E1:** satu baris di `evaluated_research_records`; lima kolom di atas diisi `not_applicable`, `risk_decision` diisi `PER_ACCOUNT`, dan isi lengkapnya di JSON.
- **E2:** satu baris di `research_decision_records` per akun dan trial. `record_id` dibentuk dari sinyal, akun, dan trial, sehingga DB menolak keputusan kedua.
- **E3 dan E4:** hash dan isi konfigurasi trial masuk payload job, yang dicatat sebelum job berjalan. Hasil dan digest masuk `job_reports`.
- **Kelebihan:** tidak ada upgrade DB; mudah dibuang bila desainnya salah.
- **Kekurangan:** isi catatan trial bisa diubah, dan trial yang gagal sebelum punya laporan bisa dihapus, jadi lemah sebagai bukti untuk koreksi multiple testing (`SP-03`). Pencarian per akun dan trial lewat JSON. Hubungan keputusan ke trial tidak dijaga DB.

### B. Migrasi tambahan

- E1 dan E5 sama dengan A. Tabel baru hanya untuk yang tidak bisa dijaga struktur lama: **trial**, **jalan** yang tertaut ke job, dan **keputusan akun** dengan kolom akun dan trial.
- **Kelebihan:** trial tidak bisa diubah atau dihapus; hubungan sinyal, akun, dan trial dijaga DB; P0C-02 dan P0D-01 bisa membaca kolom, bukan JSON.
- **Kekurangan:** setiap DB yang dibuka biner baru ikut naik versi, dan biner lama lalu menolaknya. Bentuk tabelnya dikunci sebelum kebutuhan P0C-01, P0C-02, dan P0D-01 diketahui penuh; perubahan sesudahnya butuh migrasi lagi.
- Nama, jumlah tabel, dan nomor migrasi ditentukan sesudah opsi ini dipilih.

### C. Bangun ulang tabel lama

- Lima kolom di `evaluated_research_records` dibuat boleh kosong, atau dipindah ke tabel khusus IDX.
- **Kelebihan:** satu-satunya opsi tanpa penanda teks di kolom uang.
- **Kekurangan:** tabel ini dirujuk `research_decision_records`, `exit_events`, dan `saksi_evidence_ledger`, jadi keempatnya ikut disentuh. Bukti IDX dan SAKSI yang sudah ada harus dibuktikan tidak berubah. Manfaatnya kecil, karena tidak ada kode yang membaca lima kolom itu.

### Dipertimbangkan, tidak diusulkan

- **DB terpisah untuk EWMAC.** Rujukan antar-file tidak dijaga SQLite, dan dalam mode WAL transaksi lintas file tidak utuh bila mesin mati di tengah. Sinyal dan event exit bisa berselisih.
- **Tabel event exit sendiri.** SAKSI nanti harus membaca dua sumber event exit dengan dua aturan nomor urut.

## 4. Dampak ke jalur lain

| Jalur | A | B | C |
|---|---|---|---|
| **IDX** | `count_evaluated_research_records` menghitung semua baris dan tampil sebagai `persisted_in_sqlite`. Harus dibatasi ke pola IDX supaya keluarannya tidak berubah | Sama | Sama, ditambah penulis dan pembaca tabelnya |
| **SAKSI** | Tidak terpengaruh: `run_saksi_shadow` menghitung risetnya sendiri. EWMAC baru disimulasikan di P0C-01 | Sama | Penulisan ledger harus diuji ulang |
| **Evidence Ledger** | Isi ledger tidak berubah. `load_ledger_decision` hanya mengenal tipe lama, jadi catatan EWMAC wajib memuat jenis catatannya, dan P0C-01 harus menambah pembacanya | Sama untuk E1; E2 tidak bercampur dengan catatan lama | Rujukan ledger ikut dibangun ulang |

**Rekonstruksi order.** Belum ada order di P0. Supaya kelak bisa ditelusuri, opsi mana pun wajib menyimpan:

- keputusan sinyal beserta quote, `received_at`, dan umurnya;
- keputusan akun: waktu penilaian, quote akun, kurs, komponen biaya, dan versi serta SHA aturan risiko, model biaya, dan profil gap;
- asal data sintetis dari input sampai output (K-55);
- `signal_id` lama yang harus selesai dulu sebelum posisi berlawanan boleh dibuka, dan status event exit-nya (K-55).

Rantainya: order (P2) → keputusan akun → sinyal → bar harian → H1. Di A, mata rantai order ke keputusan akun memakai `record_id`; di B, kunci tabelnya. Keduanya cukup. Yang berbeda hanya kekuatan bukti trial.

## 5. Migrasi, rollback, dan data lama

| | A | B | C |
|---|---|---|---|
| Upgrade | Tidak ada | Satu transaksi; gagal di tengah = tidak ada perubahan | Sama, tetapi menyalin tabel berisi data |
| Data lama | Tidak disentuh | Tidak disentuh | Disalin; jumlah baris, isi, dan rujukan wajib dibuktikan sama |
| Rollback | Skema tidak perlu dikembalikan. Biner lama menghitung baris EWMAC di `persisted_in_sqlite`, dan gagal menampilkan daftar job karena tidak mengenal jenis job baru (`JobType::parse`). Untuk demo, buang DB-nya | Salinan sebelum upgrade dengan biner lama ([`db-backup-upgrade.md`](../operations/db-backup-upgrade.md) Bab 6). Tidak ada migrasi turun | Sama dengan B |
| `p0a-22/db` (K-45) | Tetap tidak dibuka | Tetap tidak dibuka; membukanya dengan biner baru akan menaikkan versinya | Sama |

Dari A ke B: DB demo berisi data sintetis dan bisa dibuat ulang, jadi tidak perlu dipindahkan.

## 6. Rekomendasi penulis

**A untuk demo sintetis, B sebelum data asli.**

- **Kenapa A cukup sekarang:** demo hanya membuktikan alur dan pengulangan. DB-nya bisa dibuang, dan aturan yang memengaruhi keputusan (satu sinyal, satu keputusan per akun, riwayat tidak bisa diubah) sudah dijaga DB. Bentuk tabel tidak dikunci sebelum demo menunjukkan apa yang benar-benar dibaca.
- **Kenapa A tidak cukup nanti:** begitu histori asli dibuka, jumlah trial menjadi bukti statistik. Catatan yang bisa diubah tidak layak untuk itu.
- **Pengaman:** selama memakai A, job menolak H1 yang bukan sintetis. Opsi B wajib selesai sebelum gerbang histori K-49 dibuka.

**Risikonya:**

- Jalur sementara bisa menjadi permanen. Pengaman di atas ditulis sebagai kriteria dan diuji, bukan catatan saja.
- Kode penyimpanan ditulis dua kali untuk trial dan keputusan akun. Dikurangi dengan satu batas penyimpanan yang jelas di `storage`.
- Jenis catatan baru bercampur di tabel lama. Setiap catatan wajib memuat jenisnya, dan pembaca lama diuji dengan DB campuran.

**Kapan B lebih baik langsung dipilih:** bila owner tidak menerima catatan trial yang bisa diubah, juga untuk data sintetis, atau tidak ingin menulis penyimpanannya dua kali.

## 7. Yang perlu diputuskan owner

1. **Opsi:** A lalu B (rekomendasi), langsung B, atau C.
2. **Penanda `not_applicable`** di lima kolom rupiah untuk keputusan EWMAC. Dibutuhkan A dan B. Bab 4.8 batch sekarang melarang teks penanda di kolom uang; larangan itu tulisan auditor dan perlu dicabut bila A atau B dipilih.
3. **Bila A:** catatan trial di `jobs` diterima untuk data sintetis saja, dan B menjadi syarat sebelum histori asli dibuka.
4. **Keluaran IDX:** `persisted_in_sqlite` dibatasi ke pola IDX, supaya angkanya tetap seperti sekarang. Ini satu-satunya perubahan di jalur IDX.

Memilih opsi bukan izin coding P0B-06.

## 8. Yang belum terbukti

- Kinerja opsi mana pun dengan banyak baris.
- Pembaca lama dengan DB campuran; baru dibaca di kode, belum dijalankan.
- Kebutuhan pasti P0C-01, P0C-02, dan P0D-01.
