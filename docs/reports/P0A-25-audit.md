# Laporan Audit — Batch P0A-25 (PR #137)

| Field | Nilai |
|---|---|
| PR | [#137](https://github.com/DevKuroX/AIGES/pull/137) (`feat/p0a-25-calendar-extension` → `main`) |
| SHA dasar | `8048f33` |
| Commit diaudit | `260a4a3` (putaran 1, dikembalikan), `d104e87` (putaran 2) |
| Perubahan auditor | Test (`apps/worker/tests/p0a25_calendar_extension.rs`), dokumen, dan satu pengecualian pemindai secret untuk pesan commit #136 (`P0B-16-A2`, Bab 4). Kode kalender tidak diubah |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (sesi `debug`, lewat IBM Bob) |
| Tanggal | 29 Des 2026 |
| Keputusan | **PASS; merge (squash)** setelah CI hijau di SHA kepala |

Alasan diaudit: kalender menentukan bar yang layak dan tanggal timeout, jadi salah kalender berarti salah sinyal.

## 1. Yang diperiksa

| Pemeriksaan | Hasil |
|---|---|
| Isi kalender: 853 hari × 7 pair dibandingkan dengan aturan DST AS (`zoneinfo`), di luar kode produksi | 0 perbedaan; setiap hari tercakup tepat satu jadwal mingguan |
| Closure dibandingkan dengan gap historis di `P0A-22.md` Bab 5.9 | Cocok sesudah `P0A-25-A5` diperbaiki |
| Timeout 250 hari bursa dari 2027-01-04 dan 2027-01-29, dihitung terpisah | 2027-12-20 dan 2028-01-14, dalam jangkauan |
| Hari bursa ke-300 sejak 2025-10-01 | 2026-11-26 |
| Biner asli `derive-daily-bars` dengan v0.4 | Seri v0.4 tersimpan dengan hash yang benar; data di luar jendela ditolak dengan exit bukan nol |
| Mutasi kode auditor: pemilihan versi, batas 366 hari, batas 1100 hari, geseran DST, batas rentang tanggal belum terverifikasi | 5 dari 5 tertangkap |

## 2. Temuan

Sembilan temuan, `P0A-25-A1` s.d. `-A9`, di [`bug_finding.md`](bug_finding.md). Yang utama:

- **`A1` (menahan merge putaran 1):** tidak ada jalur produksi yang bisa membaca v0.4, walau 28 test lulus. Diperbaiki.
- **`A4`:** kelonggaran geser ±1 jam menyembunyikan satu jam yang hilang pada kalender yang musimnya eksplisit. Diperbaiki untuk v0.4; v0.3 tidak berubah.
- **`A2` (terbuka, pemilik P0B-05):** pada libur hari kerja yang pasarnya buka lagi 22:05 UTC, dua H1 membentuk bar harian FRESH. EWMAC harus menyaring hari bukan bursa.
- **`A9`:** test CLI pelaksana melewati dirinya sendiri di CI dan laporannya menulis exit code yang salah. Diganti auditor.
- **`A8` (`DEFERRED`):** isi pemuat v0.4 masih menyalin pemuat v0.3.

## 3. Batas bukti

- Pergantian jam yang punya sumber resmi hanya November 2026; lainnya pola yang sama dan diberi sumber pola.
- Tiga belas tanggal, termasuk Good Friday dan Easter Monday 2027, belum diumumkan Exness untuk FX. Semuanya dihitung sebagai hari biasa dan tercatat di `[[unverified_date]]`. Bila dua hari libur penuh ternyata berlaku di 2027, timeout bergeser paling banyak dua hari bursa. Pengumuman resmi menjadi versi kalender baru (K-46).
- Belum dijalankan pada data harga asli.

## 4. Pengecualian pemindai (`P0B-16-A2`)

Bukan bagian kalender, dititipkan di PR ini karena tanpa itu CI semua PR merah. Pesan squash #136 memuat SHA commit yang terbaca sebagai kunci. Pengecualiannya hanya berlaku untuk commit `72b5cc608688` dan nilai itu; aturan pemindai tidak berubah. Diverifikasi sesi lain sebelum merge (AUDIT Bab 1): PASS oleh sesi `cb` (DeepSeek) pada 29 Des 2026. Dengan pengecualian: 0 temuan. Tanpa pengecualian: tepat satu temuan, di commit itu. Commit lain, nilai lain, dan berkas biasa tetap terdeteksi; melonggarkan jalurnya menggagalkan test. Sisa risiko hanya teoretis: nilai dicocokkan lewat 24 karakter awal.
