# Laporan Audit — Batch P0B-06 (PR #135)

| Field | Nilai |
|---|---|
| PR | [#135](https://github.com/DevKuroX/AIGES/pull/135) (`feat/p0b-06-b02-strategy-impl` → `main`) |
| SHA dasar | `76105f1` |
| Commit diaudit | `a1f7656` (kode pelaksana di `b5c9d93`) |
| Perubahan auditor | Kode produksi dan test: `92cb3c7` dan `f63b98e`; test saja: `d7aab3d`. Diverifikasi agen lain (Bab 6) |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (VPS Linux, 2 vCPU). Auditor juga penulis spesifikasi batch, tetapi bukan penulis kodenya |
| Tanggal | 29 Des 2026 |
| CI | 4 job hijau di `a1f7656` (run [`52419488103`](https://github.com/DevKuroX/AIGES/actions/runs/52419488103)). CI SHA kepala dicatat di komentar PR saat merge |
| Keputusan | **PASS sesudah 7 bug diperbaiki; merge (squash)** setelah CI hijau di SHA kepala |

Semua bukti memakai **data sintetis**. Histori harga dan dataset asli tidak dibuka (K-45, K-49, K-56). Laporan ini bukan klaim edge.

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test pelaksana | `cargo test --workspace --locked` di `a1f7656`: 742 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`), sama dengan laporan |
| Test sesudah perbaikan | 747 lulus, 0 gagal, 1 ignored di `f63b98e` (+5 test auditor). BEI E2E tidak dilewati. Pembanding Python EWMAC dan SAKSI lulus |
| Lint | `fmt` dan `clippy -D warnings` bersih di kedua keadaan |
| Lingkup | Semua file di `Touches`, ditambah file batch. Tanpa migrasi, `Cargo.lock` tidak berubah, tanpa dependency baru |
| Status dan secret | `roadmap-status` OK, `secret-scan --ref HEAD` 0 temuan |
| Jalur asli | `derive-daily-bars` dan `run-ewmac` dijalankan lewat biner; hasilnya dibandingkan dengan hitungan auditor (Bab 3) |

## 2. Temuan

Semua ditemukan di `a1f7656`. Rinciannya di [`bug_finding.md`](bug_finding.md).

| ID | Severity | Bug | Tindakan |
|---|---|---|---|
| A1 | High | Arah awal dicatat di awal jendela kalender, bukan pada bar layak ke-300 (P-05), jadi sinyal bisa hilang. `--start-utc` juga bisa melewati hari keputusan | Diperbaiki |
| A2 | High | Nomor event exit dihitung lintas sinyal. Mulai event kedua, kontrak `ExitEvent` akan menolaknya | Diperbaiki |
| A3 | Medium | Gerbang biaya tidak memakai waktu penilaian akun untuk umur quote | Diperbaiki |
| A4 | Medium | Trial yang mengaku memakai parameter atau versi konfigurasi lain diterima | Diperbaiki |
| A5 | Medium | State salah bila jam komputer mundur di antara dua jalan | Diperbaiki |
| A6 | Low | Hari kerja tanpa jadwal mingguan dihitung sebagai hari bursa untuk timeout | Diperbaiki |
| A7 | Medium | `account_id` ganda membuat job tertinggal `RUNNING`; menurut kode, daemon juga berhenti | Diperbaiki |
| A8 | Low | Kegagalan validasi lain saat menyimpan hasil tetap meninggalkan job `RUNNING` | Terbuka, opsi B |
| A9 | Low | Job membaca ulang seluruh H1 per hari keputusan | Terbuka, opsi B |
| A10 | Low | Tiga pagar bergantung pada pemanggilnya, belum ditegakkan fungsinya sendiri | Terbuka, P0C-02 dan opsi B |

**Kenapa A1 dan A2 lolos dari test pelaksana.** Pembanding Python menerima daftar hari keputusan dari hasil job, jadi tidak bisa melihat hari yang tidak pernah diproses. Event exit hanya diperiksa ada atau tidaknya, bukan diputar ulang terhadap kontraknya.

**Dampak A1 di demo.** Sebelum perbaikan ada 3 sinyal, sesudahnya 4: SHORT 3 Jan 2025 sebelumnya hilang. Pergantian arahnya terjadi pada masa pemanasan, ditahan T6, lalu diproses pada hari layak pertama (K-55).

## 3. Pembanding auditor

Model terpisah (Python, `Decimal`) ditulis dari spesifikasi dan membaca H1 langsung dari SQLite. Yang diambil dari kode produksi hanya label kualitas dan daftar input bar harian (sudah diaudit di P0A-24). Data diacak: jam hilang, jam satu sisi, quote silang, H1 telat, koreksi, libur tambahan, EURUSD dan USDJPY, dijalankan sekaligus atau bertahap, lalu trial swap penuh.

| Yang diuji | Hasil |
|---|---|
| 30 skenario di `92cb3c7`: keputusan, alasan, EMA, volatilitas, forecast, ATR, quote, `quote_fallback`, entry, SL, timeout, event exit | **0 perbedaan**; 77 sinyal, 139 T6, 34 quote pengganti |
| Skenario yang sinyalnya salah menurut aturan hari pertama yang lama (A1) | 9 dari 30 |
| Biaya, lot, margin, dan risiko 8 keputusan akun di demo | Dihitung tangan untuk satu short di dua akun: cocok (risiko 1.068,92 per lot, 0,93 dan 0,23 lot). Sisanya hanya dibaca |
| Proses dimatikan (`SIGKILL`) 24 kali di titik acak, lalu diulang | 0 perbedaan dengan jalan tanpa putus; 22 kali tanpa laporan, 2 kali laporan lengkap, tidak pernah setengah jadi |

`f63b98e` ditulis sesudah kedua uji itu. Isinya hanya menolak job yang label versi konfigurasinya tidak cocok.

## 4. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Hitungan | PASS | Bab 3; contoh Bab 7 lewat test pelaksana; X1 dan X2 |
| 2. Data yang dipakai | PASS | Bab 3; X4 |
| 3. Point-in-time | PASS | Bab 3 (H1 telat dan koreksi); M2 |
| 4. Transisi | PASS sesudah A1 | Bab 3; M27 |
| 5. ABSTAIN | PASS sesudah A6 | Bab 3; `volatility_zero`, `tick_invalid`, dan `warm_up` hanya lewat test pelaksana |
| 6. Sinyal | PASS sesudah A1 | Bab 3 |
| 7. Event exit | PASS sesudah A2 | Setiap event diputar ulang terhadap kontrak; M19 |
| 8. Biaya dan risiko | PASS sesudah A3 | Bab 3; X3 |
| 9. K-51 nomor 14 sampai 18 | PASS sesudah A3 | Test pelaksana; X5 |
| 10. Ulang dan lanjut | PASS sesudah A5 | Bab 3 |
| 11. Crash | PASS | 24 kali dimatikan; test pelaksana hanya satu kali, 50 ms sesudah mulai |
| 12. Trial | PASS sesudah A4 | Test pelaksana; verifikator |
| 13. Jalur lama utuh | PASS | `criterion13_*` dijalankan ulang; tidak ada pembaca `job_reports` lain yang menghitung hasil riset |
| 14. Demo | PASS dengan catatan | `REJECT` di demo berasal dari satuan swap yang tidak terbukti (biaya tidak diketahui, L-22), bukan biaya di atas batas |
| 15. Batas sintetis | PASS | X6 dan X7; sisa penguatan di A10 |

## 5. Mutasi

Semua gagal saat test berjalan, bukan saat kompilasi.

| # | Mutasi | Hasil |
|---|---|---|
| M2, M19, M27 | Diulang dari tabel batch | KILLED |
| X1 | ATR awal dari 19 TR | **Lolos**, KILLED sesudah test ditambah |
| X2 | SL short dibulatkan ke bawah | KILLED |
| X3 | Biaya tepat di batas ditolak | KILLED |
| X4 | Hanya sisi bid yang wajib `FRESH` di bar harian | **Lolos**, KILLED sesudah test ditambah |
| X5 | Quote `INVALID` di sisi ask diterima | **Lolos**, KILLED sesudah test ditambah |
| X6 | Halaman mentah asli diterima | KILLED |
| X7 | Fungsi simpan tidak meminta bukti asal data | KILLED |

X1, X4, dan X5 adalah celah test; kodenya sudah benar. Mutasi M lain tidak diulang auditor.

## 6. Verifikasi perbaikan auditor

Agen berkonteks baru, bukan pembuat perubahan.

- **`92cb3c7`: PASS.** Test batch 20 lulus, test tiga crate 206 lulus, dan setiap bug yang dikembalikan membuat test gagal saat berjalan. Tiga panjang histori, dengan 9 tahap dan jam mundur, sama dengan sekali jalan.
- **Temuan verifikator:** label versi konfigurasi di trial belum diperiksa, dan `strategy_id` serta `strategy_version` belum punya test. Keduanya diperbaiki di `f63b98e`.
- **`d7aab3d` dan `f63b98e`:** PASS. Lima pemeriksaan identitas dicabut satu per satu dan semuanya tertangkap. Job sah lewat CLI serta `submit-job` dengan daemon tetap `SUCCEEDED`; label palsu menjadi `FAILED_PERMANENT`

## 7. Angka laporan pelaksana yang berubah

[`P0B-06.md`](P0B-06.md) ditulis untuk `b5c9d93`. Sesudah A1 dan A2, hasil demo menjadi:

| | Laporan pelaksana | Sesudah perbaikan |
|---|---|---|
| Sinyal, event exit | 3, 2 | 4, 3 |
| Keputusan `INSUFFICIENT_DATA`, `NO_SETUP` | 5, 9 | 49, 12 |
| Keputusan akun, swap nol dan swap penuh | 6 `ALLOW`, 6 `REJECT` | 8 `ALLOW`, 8 `REJECT` |
| Digest swap nol | `2fb31b06…` | `4d8a41cbfb187fab7305fdf602c0e947de6064db8faff9ae0e7738bfb45132c6` |
| Digest swap penuh | `af58b13e…` | `8ced8ec070372cd93aad1a155b23941f8f324d1b6654dc2c508240365ca1802e` |

Hash trial tidak berubah.

## 8. Yang belum terbukti

- Edge, expectancy, dan perilaku di data asli.
- Satuan swap Exness, kebenaran isi kalender, fill, latency, dan risiko gabungan.
- Berjalan terus-menerus: satu kalender hanya menyisakan 8 sampai 12 hari yang bisa memberi sinyal (K-54 D-1).
- Apakah H1 yang diterima terlambat boleh dipakai sebagai quote. Wajib ditegaskan owner sebelum data asli.
