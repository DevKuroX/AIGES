# Laporan Audit — Batch P14-10 (PR #149)

| Field | Nilai |
|---|---|
| PR | [#149](https://github.com/DevKuroX/AIGES/pull/149) (`feat/p14-10-api-auth-killswitch` → `main`) |
| SHA dasar | `667ad38` |
| Commit diaudit | `f5c4fca` (putaran 1, dikembalikan), `dc58583` (putaran 2), `acb2970` (putaran 3, sesudah rebase) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6 (lead), sesi terpisah dari pelaksana (`cb`, DeepSeek, dan `debug`, Sonnet) |
| Tanggal | 30 Des 2026 |
| Keputusan | **PASS** |

Alasan diaudit: autentikasi, perintah berisiko, dan migrasi.

## 1. Yang diperiksa auditor

Biner dibangun sendiri dari `acb2970`. Browser: Chromium asli lewat Playwright, dengan server jahat di port lain.

| Pemeriksaan | Hasil |
|---|---|
| 4 kombinasi asal (127.0.0.1 dan localhost) dengan sekitar 20 cara: fetch, beacon, form, iframe, juga dengan CSRF yang bocor | 0 perintah berhasil |
| 12 permintaan mentah: Origin null, port lain, https, beda host, tanpa Origin, Host asing, cookie atau CSRF kosong atau salah, jenis isi mirip | Semua ditolak, 0 kejadian kill switch |
| Halaman AIGES di dalam `iframe`, `object`, dan `embed` situs lain | Tidak termuat (`f5c4fca`: termuat, `P14-10-A1`) |
| 300 permintaan asing tanpa masuk | 30 baris (`f5c4fca`: 293 baris, `P14-10-A2`); sesudahnya `login_failed` dan `login_succeeded` tetap tercatat |
| Pencabutan perangkat; token, cookie, dan CSRF di DB, WAL, dan log | Langsung ditolak; tidak ditemukan |
| 400 permintaan PUT, PATCH, OPTIONS, TRACE | 400 dijawab 405 |
| Salinan DB demo asli naik dari versi 16 ke 19 | 52 tabel lama identik, `integrity_check` ok, 0 pelanggaran kunci asing |

Mutasi dari pelaksana: 8 (putaran 1) dan 3 (putaran 2) tertangkap. Pada putaran 3, **M1 dan M2 pelaksana tidak sah**: keduanya gagal karena test tidak terkompilasi, tetapi dilaporkan `KILLED`. Auditor mengulang keduanya dengan test yang terkompilasi; keduanya tertangkap.

## 2. Temuan

`P14-10-F1` s.d. `-F5` dan `P14-10-A1` s.d. `-A3` ditutup.

## 3. Batas bukti

- Cookie tidak dibatasi port oleh browser, jadi server lain di `127.0.0.1` menerima cookie sesi. Tanpa CSRF ia tidak bisa memberi perintah, tetapi program jahat yang sudah berjalan di komputer pengguna berada di luar perlindungan ini.
- Endpoint baca tetap tanpa sesi dan hanya untuk loopback.
- Klien yang menutup sisi kirimnya lebih dulu kadang tidak menerima jawaban 405 (20 dari 400). Permintaannya tetap tidak dijalankan.
- Batas sesi (15 menit diam, 8 jam) dan batas pencatatan (30 per menit per alasan) adalah angka sementara untuk demo.
- Belum ada tombol di layar; itu batch terpisah.
