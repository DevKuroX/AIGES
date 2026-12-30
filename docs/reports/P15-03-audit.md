# Laporan Audit — Batch P15-03 (PR #168)

| Field | Nilai |
|---|---|
| PR | [#168](https://github.com/DevKuroX/AIGES/pull/168) (`opus/p15-03-anti-bypass` → `main` `2de151d`) |
| Commit diaudit | `c6dbe7c` (putaran 1, dikembalikan), `df6413f` (putaran 2), `3897dc9` (kepala) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6 (lead), sesi terpisah dari pelaksana (`opus`, Claude Opus 5.5) |
| Tanggal | 30 Des 2026 |
| Keputusan | **PASS**, batch `Selesai` untuk akun demo |

Alasan diaudit: batch ini membuktikan tidak ada order yang bisa dikirim tanpa izin.

## 1. Akun demo Exness

Program asli, EURUSD 0,01 lot, SL wajib, semua posisi uji ditutup.

| Uji | Hasil |
|---|---|
| Baris order dan token palsu ditulis ke database dari proses lain, server hidup lalu dinyalakan ulang | 15 dari 15; 0 posisi di broker; keadaan menjadi `MISMATCH` dan entry terkunci |
| Alur order manual penuh, termasuk kill switch dan tutup posisi | 22 dari 22 |
| `order_dispatch_demo`, termasuk proses mati sesudah mengirim | Semua `PASS`, 0 posisi tersisa |

## 2. Kerusakan yang dipasang auditor

| # | Kerusakan | Putaran 1 | Putaran 2 |
|---|---|---|---|
| L1 | Cek ulang kill switch hanya global, bukan per akun | Tertangkap | — |
| L2 | Jalur order baru lewat `Trait::f(` | **Lolos** (`P15-03-A4`) | Tertangkap |
| L3 | Izin kirim bisa disalin | Tertangkap | — |
| L5–L7 | Fungsi disimpan, pemanggilan dipecah baris, nama diganti lewat `use` | — | Tertangkap |

Di `df6413f`, 57 dari 57 kelompok test dijalankan terpisah: 1.194 lulus. Kepala `3897dc9`: workspace terbangun, `p1503` 19 lulus, tiruan CRLF 3 dari 3, CI 4 dari 4. Mutasi pelaksana tidak diulang.

## 3. Temuan

`P15-03-A1`, `-A2`, `-A4`, `-A5` ditutup. `P15-03-A3` terbuka (Low): preview kadang ditolak palsu saat rekonsiliasi baru mencatat waktunya. Arahnya aman; dikerjakan bila terasa mengganggu di P21-06.

## 4. Batas bukti

- Suite ini kadang gagal saat disk sibuk (`P15-03-A6`, Low, terbuka). Penolakannya aman, tetapi CI bisa merah palsu.
- Jeda milidetik antara cek kill switch terakhir dan pengiriman tetap ada.
- Yang sudah punya akses tulis ke database dan ke memori proses tidak dicegah.
- Akun demo saja, EURUSD saja. Ambang latency 3.000 ms masih sementara.
