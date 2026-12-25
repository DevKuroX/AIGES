# Laporan Audit — Batch P0B-12 (PR #99)

| Field | Nilai |
|---|---|
| PR | [#99](https://github.com/DevKuroX/AIGES/pull/99) (`fix/p0b-12-db-first-open` → `main`) |
| SHA dasar | `7e91a2e`; diuji sesudah digabung dengan `main` `8fd35e0` |
| Commit diaudit | `312998c` (kode di `de1a551`), hasil gabungan `d575d08` |
| Fix auditor | Hanya asersi test (A1). Kode produksi tidak diubah, jadi tidak butuh verifikator |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Tanggal | 25 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau di SHA kepala |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux pada `d575d08`: 576 lulus, 0 gagal, 1 ignored (sudah ada sebelumnya). Sampel BEI tersedia. Python SAKSI 38/38, `run.py` OK |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | 7 file: enam di `Touches` ditambah file batch itu sendiri. Migrasi lama tidak berubah, tanpa dependency baru |
| Test lama | Satu asersi di `daily_and_index_corrections_are_new_records_and_reads_are_point_in_time` dibalik: revisi saat jam mundur dulu ditolak, sekarang diterima. Ini diminta kriteria 4 dan butir 5 batch, bukan pelonggaran |
| Status | `roadmap-status` OK |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Dua thread dan dua proses, 15/15 | PASS | Kedua test `p17` lulus di Linux; di Windows lewat CI dan laporan pembuat |
| 2. DB legacy dan DB lebih baru ditolak tanpa diubah | PASS | Bab 3: SHA-256 file sama sebelum dan sesudah |
| 3. Titik gagal migrasi lama | PASS | Test rollback migrasi lulus |
| 4. Jam mundur | PASS | `storage_25_...` lulus dan menangkap mutasi A-3 |

## 3. Jalur asli (binary `aiges-worker`)

| Yang dijalankan | Hasil |
|---|---|
| 3 proses `team-list` bersamaan ke DB baru, 20 putaran | 60 dari 60 exit 0; semua DB versi 11 dengan 11 baris; `integrity_check` ok |
| Buka DB legacy tanpa `schema_migrations` | Exit 1, file tidak berubah |
| Buka DB versi 99 | Exit 1, file tidak berubah |
| Buka DB tanpa versi 1 | Exit 1, pesan menyebut `[1]`, file tidak berubah |

## 4. Uji mutasi

| Mutasi | Hasil |
|---|---|
| M2: versi tidak dibaca ulang sebelum tiap migrasi | Tertangkap, `p17` |
| M3: cek versi bolong dilewati | Tertangkap, `p18` |
| M4: cek legacy dilewati | Tertangkap, tiga test |
| Auditor 1: cek versi bolong mulai dari versi 2 | **Lolos** di `312998c`, tertangkap sesudah A1 |
| Auditor 2 (M1): cek awal `migrate` tanpa `IMMEDIATE` | Tertangkap, `p17` |
| Auditor 3: aturan duplikat lama dikembalikan | Tertangkap, `storage_25` |
| Auditor 4 (M1): cek legacy di `open` tanpa `IMMEDIATE` | Tertangkap, `p17` |
| Auditor 5: versi 0 diterima | Tertangkap, `p18` |

M1c (ulang coba pergantian WAL) tidak diulang; laporan pembuat menyebut penangkapannya bergantung waktu.

## 5. Temuan

### `P0B-12-A1` (celah test) — ditutup

`p18` mencari angka `1` di pesan galat. Pesan itu selalu memuat "max version 11", jadi versi 1 yang tidak dilaporkan tetap lulus. Asersinya sekarang mencocokkan daftar lengkap (`[3]` dan `[1, 4]`). Kode produksinya benar.

### `P0B-12-A2` (Low, terbuka) — kiriman duplikat yang diputar ulang menjadi koreksi

- **Reproduksi:** nilai A pukul 10.00 (tersimpan), A pukul 11.00 (duplikat, tidak tersimpan), B pukul 12.00 (koreksi), lalu A pukul 11.00 diputar ulang.
- **Expected:** diabaikan. **Actual:** dicatat sebagai koreksi, dan nilai yang terbaca kembali ke A.
- **Sebab:** kiriman yang dibuang tidak meninggalkan jejak waktu, sehingga tidak bisa dibedakan dari revisi asli saat jam mundur. Sebelum PR ini kasus itu diabaikan.
- **Dampak:** belum ada. Semua job ingest memakai jam saat itu, dan `rebuild-from-raw` hanya mengisi DB baru sesuai urutan halaman asli.
- **Tujuan:** diusulkan ke P0A-18 (kunci alami), karena kemungkinan butuh perubahan skema.

## 6. Yang tidak dibuktikan auditor

- Windows di luar CI; 15 putaran di PC owner berasal dari laporan pembuat.
- Lebih dari 4 pembuka bersamaan, dan kunci tulis yang dipegang lebih dari 5 detik (open tetap gagal dengan "database is locked").
- Listrik padam sungguhan.
