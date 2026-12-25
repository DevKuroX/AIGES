# Laporan Audit — Batch P0A-12 (PR #93)

| Field | Nilai |
|---|---|
| PR | [#93](https://github.com/DevKuroX/AIGES/pull/93) (`fix/p0a-12-exness-client-pacing` → `main`) |
| Commit diaudit | Putaran 1: `76f188c`. Putaran 2: `a1be80d` |
| Fix auditor | Tidak ada pada kode |
| Auditor | Claude, sesi terpisah dari pembuat batch (sandbox Linux) |
| Tanggal | 25 Des 2026 |
| Keputusan | Putaran 1: dikembalikan. Putaran 2: **Merge (squash)** setelah CI 4 job hijau. Batch tetap `Review` sampai Gate C dijalankan |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux pada `a1be80d`: 542 lulus, 0 gagal, 1 ignored |
| Lingkup | Semua file di `Touches` atau file batch itu sendiri; tanpa migrasi dan dependency baru |
| Test lama | Dua test pembatas laju disesuaikan waktunya seperti diizinkan batch. Batas jendela tetap terbukti lewat test simulasi |
| CI | `a1be80d`: 4 dari 4 hijau |

## 2. Temuan putaran 1 dan hasilnya

| ID | Isi | Hasil di `a1be80d` |
|---|---|---|
| `P0A-12-A1` | Kode `"1001"` berupa teks ditulis sebagai penyebab insiden tanpa bukti. Dokumen resmi Exness menulis kode autentikasi sebagai angka | Dibatalkan. Kriteria 1 `INCONCLUSIVE`; `P0A-03-F2` tetap terbuka |
| `P0A-12-A2` (Medium) | Alat PoC membaca bentuk respons yang salah: 0 instrumen diuji, lalu ringkasan `0` kali 429 dan keluar sukses | Diperbaiki: bentuk respons diuji, kurang dari 337 permintaan = error, berhenti pada total 429 kelima |
| `P0A-12-A3` (Medium) | Pencarian kalender panic untuk simbol tidak sah, dan menerima listing venue lain | Diperbaiki: hanya listing ID 4 bagian `exness:EXNESS_OTC`, selain itu `Err` |
| `P0A-12-A4` | Test 25 Des tidak memanggil `evaluate_event_gate` | Diperbaiki, dengan kontrol venue `EXNESS_OTC` |
| `P0A-12-A5` | Jeda per operasi bisa dihapus tanpa test gagal | Diperbaiki |
| `P0A-12-A6` | Bukti lama terpotong di STATUS dan ROADMAP | Dipulihkan |

Koreksi auditor: putaran 1 menyebut penghapusan cek jendela sebagai mutasi setara. Itu salah. `1 s / 3` dibulatkan ke bawah, jadi tanpa cek jendela ada 4 permintaan dalam satu detik, dan test menangkapnya.

## 3. Uji mutasi auditor di `a1be80d`

Semua tertangkap: jeda per operasi, jeda global, cek jendela (semua dan global saja), jeda setengah, retry semua 401, hitungan retry, selisih jam (umum dan pada 1001 kedua), jumlah 429, venue tidak dicek, simbol tidak sah diterima, dan kalender `EXNESS_OTC`.

`AUD-P0-WORKER-36`, dengan test dari `main` lawan test dari PR:

| Mutasi | Test `main` | Test PR |
|---|---|---|
| M5: kalender tidak disimpan saat refresh harian | Test BTCUSD tetap hijau | Kedua test gagal (benar) |
| M6: jeda 300 ms sebelum menyimpan | Test EURUSD/EURGBP gagal | Kedua test lulus (benar) |

## 4. Yang belum terbukti

- **Gate C `BLOCKED`:** jeda belum diuji ke Exness. `P0A-04-F2` baru `FIXED_PENDING_VERIFICATION`.
- **`P0A-03-F2` terbuka.** Petunjuk baru dari PoC P0A-11: dua kegagalan 1001 terjadi saat jam PC tertinggal 1,4 sampai 1,5 detik dari server, dan insiden pertama 0,97 detik. Ini dugaan, bukan penyebab yang terbukti.
- **`AUD-P0-DATA-14`:** pemetaan venue terbukti sebagai fungsi, tetapi belum dipanggil job. Penyambungannya di P0B-09.
- **Test yang kadang gagal di Windows** (`AUD-P0-WORKER-37`), penyebab belum diketahui:
  - `silence_while_closed_is_not_a_gap` dan `silent_feed_while_open_is_a_gap_and_reconnects`: satu kali di CI `76f188c`;
  - `cli_two_processes_concurrent_same_key_same_and_different_content`: satu kali di PC;
  - `holidays_stay_closed_for_majors_and_crosses_after_the_daily_refresh`: dua kali di PC (`attempt to write a readonly database`, lalu timeout).

  Di Linux, test dua proses 0 gagal dari 120 kali, dan test kalender dari PR ini 0 gagal dari 6 kali dengan CPU dibebani.
