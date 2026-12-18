# PoC-09 — Migrasi SQLite buatan sendiri

| Atribut | Nilai |
|---|---|
| PoC | PoC-09 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), task `T0-21` |
| Pertanyaan | Apakah migrasi skema buatan sendiri (tanpa pustaka) aman dan dapat diulang? |
| Keputusan terkait | ADR-037, `TO-03` (ARCHITECTURE Bab 8.1) |
| Status | **Sebagian**: semua kriteria lulus di sandbox Linux; wajib diulang di perangkat target owner (Windows) |
| Tanggal | 18 Desember 2026 |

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

## Uji mutasi

Untuk membuktikan bahwa skenario dapat gagal, transaksi di `migrate` dihapus sementara (salinan di luar repository). Hasilnya S3 **FAIL**: `half_done_exists=true`, skema berubah. Artinya S3 benar-benar menguji rollback, bukan lulus kebetulan. Versi tanpa mutasi lulus semua.

## Keterbatasan

- Hanya dijalankan di sandbox Linux. Perilaku kill di Windows memakai `TerminateProcess`; skenario yang sama harus diulang di Windows (target owner) sebelum status menjadi lulus.
- Kehilangan daya listrik sesungguhnya (bukan kill proses) tidak diuji; S9 bergantung pada jaminan atomik SQLite WAL, bukan pada kode PoC.
- Migrasi hanya maju (forward-only). Tidak ada down-migration; rollback versi dilakukan dengan backup (di luar cakupan PoC).
- Skema contoh (`instrument`, `listing`, `raw_observation`) hanya untuk uji, bukan skema `T0-15`.

## Kesimpulan

Pendekatan buatan sendiri memenuhi semua kriteria PoC-09 di sandbox dengan kode kecil dan tanpa dependensi baru. Pola ini dapat dipakai untuk `T0-15` setelah diulang di Windows.
