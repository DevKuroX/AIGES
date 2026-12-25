# Backup, upgrade, dan rollback database SQLite

Panduan singkat untuk operasi engine (batch P0A-13 bagian A, menutup `F-64`). Berlaku untuk DB engine AIGES
(`aiges.sqlite`) beserta foldernya. **Tidak ada DB yang dihapus tanpa izin owner.**

## 1. Sebelum mulai

- Hentikan engine yang memakai DB (daemon, Windows Service, atau proses `aiges-worker` lain). Jangan menyalin
  DB saat masih ada penulis.
- Siapkan folder kerja baru untuk salinan. File di folder data asli diperlakukan sebagai **file asli**: jangan
  pernah dibuka langsung oleh `db_inspect` maupun binary baru, termasuk dengan mode baca-saja. DB mode WAL
  dapat meninggalkan `-wal` dan `-shm` di folder asli walaupun dibuka baca-saja.
- Catat SHA-256 semua file asli **sebelum** dan **sesudah** prosedur. Bila hash berubah atau tidak cocok dengan
  manifest paket, berhenti dan laporkan.

Contoh Linux:

```bash
cd "$HOME/.local/share/AIGES/p0a/recorder-live-fx"
sha256sum aiges.sqlite aiges.sqlite-wal aiges.sqlite-shm 2>/dev/null
find ticks raw -type f -exec sha256sum {} + 2>/dev/null
```

Contoh Windows (PowerShell):

```powershell
Get-ChildItem "$env:LOCALAPPDATA\AIGES\p0a\recorder-live-fx" -Recurse -File |
  Get-FileHash -Algorithm SHA256
```

## 2. Salin DB lengkap

Salin **satu folder** ke folder kerja baru, bukan hanya file `.sqlite`. Sertakan bila ada:

- `aiges.sqlite`
- `aiges.sqlite-wal`
- `aiges.sqlite-shm`
- folder `ticks/` (segmen `.atks`)
- folder `raw/` (payload mentah provider)

```bash
# Linux
mkdir -p "$HOME/aiges-backup/2026-12-25/recorder-live-fx"
cp -a "$HOME/.local/share/AIGES/p0a/recorder-live-fx/." \
      "$HOME/aiges-backup/2026-12-25/recorder-live-fx/"
```

```powershell
# Windows
New-Item -ItemType Directory -Force "$env:USERPROFILE\aiges-backup\2026-12-25\recorder-live-fx"
Copy-Item "$env:LOCALAPPDATA\AIGES\p0a\recorder-live-fx\*" `
          "$env:USERPROFILE\aiges-backup\2026-12-25\recorder-live-fx" -Recurse
```

Buat salinan kedua dari salinan pertama untuk diuji/di-upgrade (`copy/`, `upgrade/`, `rollback/`), sehingga
salinan cadangan tetap utuh. Bila file sumber hanya-baca (mis. mode `444`), salinannya ikut hanya-baca, jadi
jalankan `chmod u+w` pada salinan `upgrade/` (dan `rollback/` bila binary lama perlu menulis) sebelum dibuka.

## 3. Periksa salinan dengan `db_inspect`

`db_inspect` adalah example Rust di `crates/storage/examples/db_inspect.rs`. Alat ini membuka DB dengan
`SQLITE_OPEN_READ_ONLY`, **tidak** menjalankan migrasi, dan tidak butuh `sqlite3` CLI maupun modul SQLite
Python. Tanpa dependency baru.

```bash
cargo run --locked -p aiges-storage --example db_inspect -- \
  "$HOME/aiges-backup/2026-12-25/recorder-live-fx/aiges.sqlite"
```

Keluaran JSON berisi:

| Field | Isi |
|---|---|
| `path` | path DB yang diperiksa |
| `schema_version` | `MAX(version)` dari `schema_migrations` (atau `null` bila tabel versi tidak ada) |
| `tables` | jumlah baris setiap tabel (`sqlite_master WHERE type='table'`) |
| `integrity_check` | hasil `PRAGMA integrity_check`; harus `["ok"]` |
| `foreign_key_check` | daftar pelanggaran `PRAGMA foreign_key_check` (`table`, `rowid`, `parent`, `fkid`); kosong berarti bersih |

Jalankan **hanya pada salinan**. File hilang, kosong, bukan SQLite, atau rusak menghasilkan pesan di stderr dan
exit code bukan `0` tanpa membuat file DB baru. Bila `integrity_check` bukan `ok`, alat keluar bukan `0`.

## 4. Upgrade salinan

Ambil salinan kedua (`upgrade/`), lalu buka dengan binary baru yang ingin dipakai. Membuka DB lewat engine
(`SqliteMarketStore::open`) otomatis menjalankan migrasi yang belum ada. Contoh perintah yang membuka DB lalu
keluar tanpa menjalankan job:

```bash
aiges-worker intraday-summary --db "$HOME/aiges-backup/2026-12-25/recorder-live-fx/upgrade/aiges.sqlite"
```

Catat waktu mulai/selesai dan SHA-256 binary baru. Bila upgrade gagal: berhenti, catat sebagai temuan, dan
jangan memperbaiki migrasi di batch ini.

Sesudah upgrade:

1. Jalankan `db_inspect` lagi pada salinan `upgrade/`.
2. Pastikan `integrity_check` `ok` dan `foreign_key_check` kosong.
3. Bandingkan `tables` sebelum dan sesudah **per tabel**. Selisih baris wajib dijelaskan. Selisih yang lazim:
   - `schema_migrations` bertambah satu baris per migrasi yang diterapkan;
   - tabel baru muncul dengan jumlah `0`;
   - `sqlite_sequence` (metadata internal SQLite) bertambah untuk tabel `AUTOINCREMENT` baru;
   - tabel lama yang dibangun ulang oleh migrasi (mis. `daily_bars`, `index_bars`, `intraday_bars`) harus
     mempertahankan jumlah baris.
4. Jangan lanjut memindahkan DB baru bila ada baris hilang tanpa penjelasan, `integrity_check` bukan `ok`, atau
   hash file asli berubah.

## 5. Pindahkan ke DB kerja

Setelah salinan `upgrade/` lolos semua pemeriksaan, hentikan engine, simpan DB lama sebagai cadangan
(termasuk `-wal`, `-shm`, `ticks/`, `raw/`), lalu pindahkan salinan `upgrade/` ke lokasi kerja. Jangan menimpa
atau menghapus DB lama tanpa izin owner. Simpan catatan hash dan waktu upgrade.

## 6. Rollback

Rollback memakai **salinan lama** (folder cadangan lengkap) dengan **binary lama** dari commit yang skemanya
sama dengan versi DB itu. Jangan mencoba menurunkan skema DB baru di tempat.

1. Hentikan engine.
2. Siapkan salinan lama (`rollback/`) lengkap dengan `ticks/` dan `raw/`.
3. Jalankan binary lama yang skemanya sama dengan `schema_version` salinan itu; misalnya
   `aiges-worker intraday-summary --db <salinan-lama>/aiges.sqlite`. Exit code `0` dan ringkasan JSON berarti DB
   terbaca.
4. Arahkan engine kembali ke salinan lama sesuai prosedur operator.
5. Binary lama **menolak** DB versi baru dengan pesan
   `database schema version N is newer than this binary supports (max M); refusing to start` dan exit code bukan
   `0`. Itu perilaku yang benar; jangan memaksa.

## 7. Batasan dan temuan

- `db_inspect` hanya membaca; ia tidak memvalidasi checksum migrasi terhadap binary dan tidak mengubah skema.
- File sumber yang hilang, hash tidak cocok dengan manifest, atau upgrade gagal adalah temuan yang dilaporkan;
  jangan diganti dengan DB buatan.
- Alat ini tidak mencetak isi baris, nomor akun, atau data provider; laporan hanya memuat jumlah baris dan hash.
