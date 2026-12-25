# Laporan Audit — Batch P0A-11 (PR #94)

| Field | Nilai |
|---|---|
| PR | [#94](https://github.com/DevKuroX/AIGES/pull/94) (`feat/p0a-11-raw-payload-store` → `main`) |
| SHA dasar | `cc41cb5` |
| Commit diaudit | Kode pembuat: `d1e1014`. Sesudah fix auditor: `ecec737` |
| Fix auditor | `7453de4`, `b81f878`, `90a039e`, `dff328b`, `7a63be4`, `ecec737` (kode dan test), `1651efc` (laporan) |
| Auditor | Claude, sesi terpisah dari pembuat batch (sandbox Linux) |
| Verifikator fix auditor | Agen Claude terpisah dengan konteks baru, tiga putaran |
| Tanggal | 25 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau dan verifikator menyatakan aman |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux: 541 lulus di `d1e1014`, 561 lulus di `ecec737`, 0 gagal, 1 ignored |
| Lint | `clippy -D warnings` dan `fmt` bersih di `ecec737` |
| Lingkup | Semua file di `Touches`, ditambah registry dan laporan audit. Migrasi `0001` sampai `0010` tidak berubah; tanpa dependency baru |
| Status | `roadmap-status` OK. A-07 tetap `Sebagian` |
| Secret | `secret-scan --ref HEAD`: 0 temuan. Nomor akun dummy tersamar di DB dan nama file |

## 2. Jalur asli (binary, data sintetis)

| Yang dijalankan | Hasil |
|---|---|
| Proses dimatikan paksa 63 kali di 40 DB, lalu dilanjutkan dan dibangun ulang (`d1e1014`) | 0 baris ganda, 0 file hilang, digest identik |
| Satu byte file payload dirusak, 60 kali (`d1e1014`) | 60 ditolak dengan nama halaman |
| 120 DB acak dibangun ulang (kode `dff328b`): halaman tumpang tindih, 757 koreksi harga, 166 job putus lalu lanjut | 120 cocok, 0 salah tolak |

## 3. Temuan

### `P0A-11-A1` (Medium) — hasil tidak lengkap dilaporkan sukses

- **Expected:** `rebuild-from-raw` gagal bila hasilnya tidak sama dengan DB sumber.
- **Actual di `d1e1014`:** 428 dari 528 bar terbangun, exit code 0, hanya ada `digest_exact_match=false`.
- **Fix:** `90a039e`. Digest berbeda menjadi error yang memuat jumlah bar, dan DB target dihapus.
- **Lanjutan dari verifikator:** versi lama sebuah bar yang tidak punya payload mentah masih lolos, karena digest hanya mencakup bar terbaru. `dff328b` juga mencocokkan jumlah versi.

### `P0A-11-A2` (Low) — DB sumber bisa dibuat atau dimigrasi

- **Actual di `d1e1014`:** salah ketik path sumber membuat DB kosong, dan DB versi lama langsung dimigrasi.
- **Fix:** `b81f878`. Sumber dibuka hanya baca. File yang tidak ada dan versi skema lain ditolak. File DB tidak berubah, tetapi SQLite bisa meninggalkan `-wal` dan `-shm` di sebelahnya.

### `P0A-11-A3` (celah test) — ditutup

Enam mutasi auditor lolos di `d1e1014`. Test ditambah di `7453de4`; perilaku kodenya sudah benar kecuali yang di A1.

### `P0A-11-A4` (laporan) — ditutup

Laporan pembuat menulis `P0A-03-F2` diperbaiki di P0A-12. Itu tidak benar; bug itu masih terbuka.

### Dari verifikator, ditutup di `dff328b`

Target yang gagal dibuka sekarang dibersihkan. File `-wal`, `-shm`, atau symlink yang sudah ada di lokasi target ditolak, tidak dihapus. DB sumber dilepas sebelum proses panjang dimulai.

### `P0A-11-A5` (Low) — pembersihan bisa menghapus DB milik proses lain

- **Actual di `7a63be4`:** DB yang dibuat proses lain di lokasi target, saat digest sumber sedang dihitung, ikut terhapus.
- **Fix:** `ecec737`. File target dibuat secara eksklusif lebih dulu, jadi yang dihapus hanya file buatan proses ini. Tidak ada test otomatis karena bergantung waktu; buktinya reproduksi verifikator.

## 4. Uji mutasi auditor

Semua tertangkap saat test berjalan, bukan saat kompilasi.

| Kode | Mutasi | Hasil |
|---|---|---|
| `d1e1014` | 14 mutasi | 8 tertangkap, 6 **lolos** → A1 dan A3 |
| `90a039e` | 14 mutasi yang sama dan 3 mutasi untuk fix auditor | 17 tertangkap |
| `dff328b` | 5 mutasi untuk kode baru | 4 tertangkap, 1 **lolos** (digest diabaikan) → test di `7a63be4` |
| `7a63be4` | 5 mutasi yang sama | 5 tertangkap |

## 5. Yang tidak dibuktikan

- Kill dan resume multi-halaman ke Exness sungguhan. Terhalang `P0A-03-F2` (`401/1001`).
- Angka PoC ukuran (`159.988 B` menjadi `34.983 B`) berasal dari laporan pembuat; auditor tidak punya akses ke akun demo.
- Listrik mati tiba-tiba. Folder tidak di-`fsync`, dan file `.tmp` yang tertinggal sesudah proses mati tidak dibersihkan.
- Digest tidak mencakup spread dan `received_at`. Tabel selain bar intraday provider tidak ikut dibangun ulang.
- Ingest ulang data sejak 2019 (P0A-16) dan data lama yang tidak punya payload mentah.
- Pembersihan sesudah DB target gagal dibuka tidak punya test otomatis; buktinya reproduksi verifikator dengan batas ukuran file.
- Windows di luar CI.
