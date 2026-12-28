# Opsi penyimpanan keputusan EWMAC (P0B-06, K-54 D-3)

Tanggal: 28 Des 2026. **Status: opsi diputuskan owner lewat K-56 di [`ROADMAP.md`](../roadmap/ROADMAP.md): A untuk demo sintetis, B sebelum data historis asli, C tidak dipilih.** Bab 1 memisahkan keputusan owner dari penerapannya oleh auditor (Claude). Dokumen ini tidak mengizinkan coding P0B-06, perubahan skema, atau migrasi.

Dasar: [`P0B-06`](../roadmap/batches/P0B-06-b02-strategy-impl.md) Bab 4.8, K-54, K-55, dan K-56.

## 1. Hasil

**Keputusan owner (K-56)**

| Hal | Keputusan |
|---|---|
| A, tanpa migrasi | Disetujui bersyarat, hanya untuk demo sintetis |
| B, dengan migrasi | Wajib selesai, diuji, dan diverifikasi sebelum data historis asli dipakai |
| C, bangun ulang tabel lama | Tidak dipilih: risiko regresi IDX dan SAKSI terlalu besar |
| `not_applicable` di lima kolom lama | **Tidak disetujui.** Makna kolom lama tidak diubah demi EWMAC, dan nol tidak dipakai sebagai pengganti |
| Catatan trial di A | Hanya data sintetis, dan batasnya ditegakkan, bukan sekadar ditulis |
| Laporan IDX | Hanya menghitung data IDX, menurut identitas dataset atau jenis instrumen, bukan nama job |

**Penerapan auditor atas syarat itu**

- EWMAC **tidak menulis ke `evaluated_research_records`**, jadi lima kolom itu tidak pernah diisi untuk EWMAC (Bab 2).
- Di A, semua hasil EWMAC disimpan di laporan job (`job_reports`), yang tidak punya kolom uang (Bab 3).
- Akibatnya desain B juga berubah: tabel lama tidak dipakai untuk EWMAC (Bab 4).

## 2. Bukti lima kolom

Kolomnya ada di `evaluated_research_records` (migrasi `0001`, baris 304–308). Empat berisi rupiah; `net_rr` adalah rasio, bukan rupiah. Dibaca dari skema versi 15 dan dicoba di SQLite memori dengan migrasi repo yang asli:

| Kolom | Tipe | `NOT NULL` | Nilai bawaan | `CHECK` |
|---|---|---|---|---|
| `planned_risk_idr` | `TEXT` | Ya | Tidak ada | Tidak ada |
| `stressed_risk_idr` | `TEXT` | Ya | Tidak ada | Tidak ada |
| `allocated_capital_idr` | `TEXT` | Ya | Tidak ada | Tidak ada |
| `net_tp_idr` | `TEXT` | Ya | Tidak ada | Tidak ada |
| `net_rr` | `TEXT` | Ya | Tidak ada | Tidak ada |

| Isi yang dicoba | Hasil |
|---|---|
| `NULL`, satu per satu di kelima kolom | Ditolak (`NOT NULL constraint failed`) |
| `not_applicable`, teks kosong, `abc`, `0` | Diterima |

- **Maknanya angka, walau tipenya teks.** Penulisnya mengisi kelima kolom dari `Decimal` lewat `dec_text` (`crates/storage/src/lib.rs`), sesuai ADR-031. `decimal_from_canonical_text`, pembaca angka standar di repo, mengembalikan error untuk teks yang bukan angka.
- **DB tidak menjaga makna itu.** Teks apa pun lolos. `not_applicable` diterima bukan karena sah, melainkan karena tidak ada `CHECK`.
- **Kesimpulan:** `NULL` tidak mungkin tanpa migrasi, sedangkan teks dan nol mengubah makna kolom. Tidak ada cara yang benar untuk menyimpan "tidak berlaku" di sana, jadi EWMAC tidak ditulis ke sana.

**Penggantinya.** Di catatan EWMAC, setiap nilai yang bisa tidak berlaku atau belum diketahui punya dua bagian:

| Bagian | Isi |
|---|---|
| Nilai | Angka `Decimal`, atau `null` |
| Status | `known`, `not_applicable`, atau `unknown`, beserta alasannya |

Nilai ada bila dan hanya bila statusnya `known`. Nol hanya berarti nol. Pasangan yang tidak cocok ditolak saat ditulis dan saat dibaca.

## 3. Opsi A: demo sintetis

### 3.1 Tempat simpan

| Data | Tempat | Dijaga DB |
|---|---|---|
| Keputusan strategi, keputusan akun, event exit, dan catatan kegagalannya | `job_reports`, satu laporan per job, disimpan dalam transaksi yang sama dengan status `SUCCEEDED` | Tidak bisa diubah, dihapus, atau ditimpa (diuji) |
| Trial dan jalan | Konfigurasi dan hash-nya di payload `jobs`, sebelum job berjalan; disalin ke laporan saat selesai | **Payload `jobs` bisa diubah** (diuji) |

- State dan sinyal lama dilanjutkan dari laporan EWMAC sebelumnya di DB yang sama.
- Aturan event exit memakai fungsi murni `validate_exit_event`. `record_exit_event` tidak bisa dipakai, karena `exit_events` merujuk `evaluated_research_records` (diuji: ditolak foreign key). Pemakaiannya menunggu B.

### 3.2 Keterbatasan yang disengaja

- **Catatan trial di A bukan bukti statistik.** Payload `jobs` bisa diubah, dan job yang belum punya laporan bisa dihapus. Jumlah trial dari A tidak boleh dipakai untuk koreksi multiple testing (`SP-03`), Trial Registry (`FR-RESEARCH-23`), atau klaim apa pun tentang strategi.
- Laporan job tidak bisa diubah, tetapi hanya membuktikan job itu pernah selesai dengan isi tersebut. Ia tidak membuktikan tidak ada trial lain, dan file DB-nya sendiri boleh dibuang.
- DB tidak menjaga satu keputusan per sinyal, akun, dan trial. Kode yang memeriksanya saat membaca laporan lama, dan job EWMAC di satu DB dijalankan berurutan.
- Laporan belum bisa dirujuk Evidence Ledger SAKSI.

### 3.3 Batas yang ditegakkan

| Batas | Penegakan |
|---|---|
| DB terisolasi | Pembuat demo hanya membuat file DB baru dan menolak file yang sudah ada. Job menolak DB yang memuat satu saja `raw_artifacts` atau `raw_payload_pages` yang bukan `synthetic_fixture`, walau datanya tidak dibaca |
| Seluruh H1 sintetis | Asal setiap H1 diperiksa lewat `raw_artifacts.origin_class`, dalam pembacaan yang sama dengan datanya dan sebelum keputusan pertama. Asal yang tidak dikenal dianggap bukan sintetis |
| Risk Tier 1 | Jalur EWMAC wajib membawa bukti asal sintetis di **setiap** panggilan, bukan hanya saat profil gapnya sintetis. Bukti itu hanya bisa dibentuk oleh pemeriksaan di atas |
| Catatan trial | Fungsi yang menyimpan hasil EWMAC meminta bukti yang sama, jadi hasil dari data asli tidak bisa tersimpan |
| Tanpa pintu belakang | Tidak ada konfigurasi, argumen CLI, atau variabel env untuk mematikannya |
| Penolakan | Job gagal permanen dengan alasan `non_synthetic_input`, tanpa keputusan dan tanpa laporan hasil |
| Label | Setiap laporan memuat `storage_profile = demo_synthetic_v1` dan pernyataan bahwa catatan trialnya bisa diubah serta bukan bukti statistik |

**Yang tidak bisa dicegah:** data asli yang sengaja diberi label `synthetic_fixture`. Jalur ingest produksi memberi label selain itu lewat kode, bukan pilihan pengguna.

### 3.4 Supaya A tidak menjadi permanen

1. Histori asli tetap tertutup sampai B selesai **dan** pra-registrasi aktif, di samping semua syarat K-49.
2. PR yang mengaktifkan B juga menghapus penulis jalur A. Keduanya tidak boleh hidup bersama.
3. Laporan A tidak dipindahkan ke B dan tidak dihitung sebagai trial. Demo diulang di B bila dibutuhkan.

## 4. Opsi B: sebelum data historis asli

Arahnya disetujui; **desain tabel, nomor migrasi, dan izin membuatnya belum.** B juga belum punya batch. Syarat minimalnya:

- Keputusan strategi, keputusan akun, trial, dan jalan punya tabel sendiri yang tidak bisa diubah atau dihapus, dengan kunci per sinyal, akun, dan trial.
- Trial tercatat sebelum hitungan dimulai.
- Nilai yang bisa tidak berlaku memakai kolom yang boleh `NULL` beserta kolom statusnya, dan `CHECK` menjaga pasangan Bab 2.
- `evaluated_research_records` dan isinya tidak disentuh.
- Upgrade satu transaksi; kegagalan di tengah tidak mengubah apa pun. Rollback memakai salinan sebelum upgrade ([`db-backup-upgrade.md`](../operations/db-backup-upgrade.md) Bab 6).

**Yang harus dijawab desain B.** `exit_events` dan `saksi_evidence_ledger` merujuk `evaluated_research_records`. Karena EWMAC tidak ditulis ke sana, keduanya belum bisa memuat EWMAC. Pilihannya antara lain tabel tersendiri untuk EWMAC atau rujukan baru; masing-masing berdampak ke SAKSI, jadi diputuskan bersama kebutuhan P0C-01.

`p0a-22/db` (K-45) tidak dibuka oleh A maupun B; membukanya dengan biner bermigrasi baru akan menaikkan versinya.

## 5. Dampak ke jalur lain di A

| Jalur | Dampak |
|---|---|
| **IDX** | Tidak ada. Penghitung `persisted_in_sqlite` membaca `evaluated_research_records`, yang tidak memuat EWMAC. Kodenya tidak perlu diubah, dan test membuktikan keluarannya sama di DB yang juga memuat laporan EWMAC. Bila kelak satu tabel memuat lebih dari satu pasar, filternya memakai `listings.venue_id` dan `canonical_instruments.market_class` |
| **SAKSI** | Tidak ada. `run_saksi_shadow` menghitung risetnya sendiri |
| **Evidence Ledger** | Tidak ada baris baru |
| **Biner lama** | Gagal menampilkan daftar job di DB demo, karena tidak mengenal jenis job baru (`JobType::parse`). DB-nya dibuang, bukan dikembalikan |

**Rekonstruksi order.** Belum ada order di P0. Supaya kelak bisa ditelusuri, A dan B sama-sama menyimpan:

- keputusan sinyal beserta quote, `received_at`, dan umurnya;
- keputusan akun: waktu penilaian, quote akun, kurs, komponen biaya, dan versi serta SHA aturan risiko, model biaya, dan profil gap;
- asal data dari input sampai output (K-55);
- `signal_id` lama yang harus selesai dulu, dan status event exit-nya (K-55).

## 6. Opsi yang tidak dipilih

- **C, bangun ulang tabel lama.** Lima kolom dibuat boleh kosong. Tabelnya dirujuk `research_decision_records`, `exit_events`, dan `saksi_evidence_ledger`, jadi bukti IDX dan SAKSI yang ada ikut disalin.
- **`research_decision_records` untuk keputusan akun EWMAC.** Tabel ini juga merujuk `evaluated_research_records`.
- **DB terpisah yang dirujuk DB utama.** SQLite tidak menjaga rujukan antar-file, dan dalam mode WAL transaksi lintas file tidak utuh bila mesin mati di tengah.

## 7. Yang belum terbukti

- Yang diuji adalah aturan DB. Penulis, pembaca, dan pemeriksa asal data EWMAC belum ada; semuanya dikerjakan dan diuji di P0B-06 sesudah izin coding.
- Ukuran laporan job dengan ratusan keputusan.
- Desain B, termasuk kebutuhan P0C-01, P0C-02, dan P0D-01.
