# PoC-09 — Migrasi SQLite buatan sendiri

| Atribut | Nilai |
|---|---|
| PoC | PoC-09 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), task `T0-21` |
| Pertanyaan | Apakah migrasi skema buatan sendiri (tanpa pustaka) aman dan dapat diulang? |
| Keputusan terkait | ADR-037, `TO-03` (ARCHITECTURE Bab 8.1) |
| Status | **Lulus di Windows** (9/9 skenario + uji mutasi); sebelumnya lulus di sandbox Linux |
| Tanggal | 18–19 Desember 2026 |

## Kontrak yang diuji

Sesuai ARCHITECTURE Bab 8.1:

- File SQL bernomor yang di-embed ke binary (`include_str!`) dan satu tabel `schema_migrations` (versi, nama, checksum SHA-256, waktu terap).
- Setiap migrasi berjalan dalam satu transaksi `IMMEDIATE`.
- Database dibuka dalam mode WAL dengan foreign key aktif.
- Menolak berjalan bila versi di database lebih baru dari yang dikenal binary, atau bila migrasi yang sudah diterapkan berbeda dari isi di binary (checksum).

Implementasi ada di `src/lib.rs` (sekitar 150 baris, tanpa dependensi selain `rusqlite`, `sha2`, `hex` yang sudah dipakai workspace). `tempfile` hanya untuk runner.

## Menjalankan

```bash
cd research/poc/sqlite-migrations
cargo run --release
```

Database uji dibuat di direktori sementara OS dan dihapus otomatis. Exit code 0 berarti semua skenario lulus.

## Skenario dan hasil (sandbox)

Lingkungan: Linux 6.18 x86_64, 2 vCPU, ext4, `rustc 1.97.0`, SQLite 3.46.0 (bundled `rusqlite` 0.32.1).

| ID | Skenario | Kriteria lulus | Hasil |
|---|---|---|---|
| S1 | Database baru | Migrasi 1..3 diterapkan, versi = 3 | PASS |
| S2 | Jalankan ulang setelah database dibuka ulang (seperti engine restart) | Tidak ada migrasi diterapkan; dump skema dan isi `schema_migrations` identik | PASS |
| S3 | Migrasi ke-4 gagal di tengah (tabel sudah dibuat dan diisi, lalu perintah berikutnya error) | Versi tetap 3; tabel setengah jadi tidak ada; skema identik | PASS |
| S4 | Database berversi 5, binary hanya kenal 3 | Ditolak `UnknownVersion`; database tidak berubah | PASS |
| S5 | SQL migrasi ke-2 diubah setelah diterapkan | Ditolak `ChecksumMismatch { version: 2 }` | PASS |
| S6 | Upgrade dari binary lama (v1) ke baru (v3) | Hanya 2 dan 3 yang diterapkan | PASS |
| S7 | Tabel raw dari migrasi ke-3 | `UPDATE` dan `DELETE` ditolak trigger | PASS |
| S8 | Mode jurnal | `journal_mode = wal` | PASS |
| S9 | Proses di-kill (SIGKILL) saat transaksi migrasi berisi 200.000 baris belum di-commit | Setelah dibuka ulang: versi tetap 3, tabel tidak ada, `integrity_check = ok`, jalankan ulang tidak menerapkan apa pun | PASS |

Waktu (rata-rata 200 kali): migrasi penuh di database baru 2,5–2,7 ms; jalankan ulang tanpa perubahan (biaya di setiap start engine) 10–15 µs.

## Skenario dan hasil (PC Windows owner)

Lingkungan: Windows 10 Pro 10.0.19045 build 19045, Intel Celeron N4000 @ 1.10 GHz (2 core / 2 logical), RAM 11,8 GB, disk AP-SSD-A1-128 (SSD, SATA, 128 GB), `rustc 1.100.1`, `cargo 1.100.1`, SQLite 3.46.0 (bundled `rusqlite` 0.32.1). Database uji di direktori sementara OS (`%TEMP%`). Windows Defender: service `WinDefend` Stopped (Manual), `DisableRealtimeMonitoring = True`; tidak ada AV pihak ketiga terdeteksi (`SecurityCenter2`).

Dijalankan `cargo run --release` (exit code 0):

| ID | Skenario | Kriteria lulus | Hasil Windows |
|---|---|---|---|
| S1 | Database baru | Migrasi 1..3 diterapkan, versi = 3 | PASS (`applied=[1, 2, 3] version=3`) |
| S2 | Jalankan ulang setelah database dibuka ulang | Tidak ada migrasi diterapkan; dump skema dan `schema_migrations` identik | PASS (`applied=[] schema_identical=true`) |
| S3 | Migrasi ke-4 gagal di tengah | Versi tetap 3; tabel setengah jadi tidak ada; skema identik | PASS (`version=3 half_done_exists=false schema_identical=true`) |
| S4 | Database berversi 5, binary hanya kenal 3 | Ditolak `UnknownVersion`; database tidak berubah | PASS (`UnknownVersion { db_version: 5, binary_max: 3 } db_untouched=true`) |
| S5 | SQL migrasi ke-2 diubah setelah diterapkan | Ditolak `ChecksumMismatch { version: 2 }` | PASS |
| S6 | Upgrade dari binary lama (v1) ke baru (v3) | Hanya 2 dan 3 yang diterapkan | PASS (`first=[1] second=[2, 3]`) |
| S7 | Tabel raw dari migrasi ke-3 | `UPDATE` dan `DELETE` ditolak trigger | PASS (`update_rejected=true delete_rejected=true`) |
| S8 | Mode jurnal | `journal_mode = wal` | PASS (`journal_mode=wal`) |
| S9 | Proses di-kill (`TerminateProcess`) saat transaksi migrasi berisi 200.000 baris belum di-commit | Setelah dibuka ulang: versi tetap 3, tabel tidak ada, `integrity_check = ok`, jalankan ulang tidak menerapkan apa pun | PASS (`version=3 crash_t_exists=false rerun=[] integrity_check=ok`) |

Waktu Windows (rata-rata 200 kali): migrasi penuh di database baru **167,15 ms**; jalankan ulang tanpa perubahan **89,54 µs**. Jauh lebih lambat dari sandbox Linux (2,5–2,7 ms dan 10–15 µs), konsisten dengan biaya pembuatan file/WAL/fsync Windows pada CPU/disk kelas rendah; biaya no-op per start tetap < 0,1 ms.

Perilaku khusus Windows yang diamati:
- S9 memakai `TerminateProcess` (`child.kill()`); proses anak dihentikan paksa saat transaksi 200.000 baris belum commit. Setelah dibuka ulang, rollback WAL SQLite bekerja: versi tetap 3, tabel `crash_t` tidak ada, `integrity_check = ok`, dan migrasi ulang tidak menerapkan apa pun.
- Sidecar `-wal`/`-shm` ditangani SQLite; `tempfile::TempDir` menghapus database beserta sidecar setelah handle ditutup. Tidak ada skenario PoC yang membuka database bersamaan dari dua proses, sehingga perilaku file terkunci Windows (mis. `ERROR_SHARING_VIOLATION`) tidak diuji di sini.
- Tidak ada perbedaan hasil skenario antara Windows dan sandbox Linux; perbedaannya hanya waktu tempuh.

## Uji mutasi

Untuk membuktikan bahwa skenario dapat gagal, transaksi di `migrate` dihapus sementara (salinan di luar repository). Hasilnya S3 **FAIL**: `half_done_exists=true`, skema berubah. Artinya S3 benar-benar menguji rollback, bukan lulus kebetulan. Versi tanpa mutasi lulus semua.

Diulang di Windows (19 Des 2026) dengan mutasi yang sama: `FAIL S3 ... half_done_exists=true schema_identical=false`, exit code 1, `RESULT: FAILURES`; file dipulihkan dan run tanpa mutasi kembali 9/9 PASS (exit 0).

## Keterbatasan

- Kehilangan daya listrik sesungguhnya (bukan kill proses) tidak diuji; S9 bergantung pada jaminan atomik SQLite WAL, bukan pada kode PoC.
- Tidak ada uji konkurensi dua proses (file lock Windows / pembaca bersamaan) di PoC ini; single writer diasumsikan (ADR-037).
- Migrasi hanya maju (forward-only). Tidak ada down-migration; rollback versi dilakukan dengan backup (di luar cakupan PoC).
- Skema contoh (`instrument`, `listing`, `raw_observation`) hanya untuk uji, bukan skema `T0-15`.

## Kesimpulan

Pendekatan buatan sendiri memenuhi semua kriteria PoC-09 di sandbox Linux dan di PC Windows owner (9/9 skenario lulus, termasuk kill di tengah migrasi dan uji mutasi), dengan kode kecil dan tanpa dependensi baru. Pola ini dipakai untuk `T0-15`.
