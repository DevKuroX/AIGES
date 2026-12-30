# Laporan Audit — Batch P21-04 (PR #158)

| Field | Nilai |
|---|---|
| PR | [#158](https://github.com/DevKuroX/AIGES/pull/158) (`feat/p21-04-p2e1-manual-order` → `main`) |
| Commit diaudit | `fb001eb` (putaran 1), `0059798` (putaran 2), keduanya dikembalikan; `46a37ea` (putaran 3) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6 (lead), sesi terpisah dari pelaksana (`agy2` Gemini, `cb` DeepSeek) |
| Tanggal | 30 Des 2026 |
| Keputusan | **PASS** untuk akun demo. Task P2-E1 tetap `Sebagian` (layar P21-06, rapor P21-03) |

Alasan diaudit: jalur yang mengirim order sungguhan atas perintah pengguna.

## 1. Alur penuh di akun demo Exness

Program asli `aiges-worker serve-trading`, tanpa tambalan, EURUSD 0,01 lot, SL wajib, satu posisi, DB sementara. **22 dari 22** pemeriksaan lulus, posisi uji ditutup.

| Kejadian | Hasil |
|---|---|
| Entry belum diaktifkan | Rincian ditolak dengan alasan |
| Klien putus 50 ms sesudah mengirim, lalu mengulang dengan kunci sama | `FILLED` dan `PROTECTED` dalam 2,5 detik; tepat 1 posisi di broker |
| Diklik sekali lagi | Hasil yang sama, tidak ada order baru |
| Order kedua saat equity bergerak | Rincian stabil 4 dari 4 (jeda 3 detik) |
| SL dilonggarkan / diperketat | Ditolak / `confirmed`; rekonsiliasi tetap `CLEAN` |
| Kill switch menyala | Order baru ditahan; menutup posisi tetap berhasil |
| Log server dan database | Tanpa token perangkat dan tanpa nomor akun (log) |

Kunci permintaan yang pernah dipakai dengan isi lain ditolak broker (`3001`), juga saat database AIGES baru.

## 2. Serangan auditor pada broker tiruan

| Serangan | `fb001eb` | `46a37ea` |
|---|---|---|
| Klien putus saat broker memproses, lalu mencoba lagi | `503` terus; kunci baru mengirim order kedua (`A1`) | Hasil asli, 1 request |
| Perketat SL | `MISMATCH`, entry terkunci (`A2`) | `CLEAN` |
| Equity bergerak 1 sen sebelum konfirmasi | 0 dari 10 berhasil (`A3`) | 10 dari 10 |

Suite yang dijalankan auditor di `46a37ea`: `p2104_*` 5 + 12 + 13, `p1501` 16, `p1502` 16, `p2102` 22, `p14_10` 22, `p14_07` 23. Mutasi pelaksana (10 + 6 + 4) tidak diulang.

## 3. Temuan

`P21-04-A1` s.d. `-A9` ditutup. `A6` (program tidak bisa hidup) dan `A7` (setiap order ditolak) lolos dari semua test karena test melewati kunci proses dan memakai jam yang diam; keduanya hanya terlihat saat program asli dijalankan. Sekarang ada test yang menjalankan biner asli dan jam yang maju.

## 4. Batas bukti

- Hanya EURUSD, 0,01 lot, akun demo. Belum diuji: jaringan VPS putus ke Exness, hasil `UNKNOWN` asli, dan proses mati di tengah order lewat jalur HTTP ini.
- Kalender ekonomi, risiko stres, dan rasio untung-rugi bersih masih tampil "tidak bisa dihitung".
- `--holidays-config` dibaca tetapi belum dipakai menilai order.
- Angka batas harian dihitung dari equity pertama yang terbaca hari itu.
