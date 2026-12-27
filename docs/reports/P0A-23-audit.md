# Laporan Audit — Batch P0A-23 (PR #126)

| Field | Nilai |
|---|---|
| PR | [#126](https://github.com/DevKuroX/AIGES/pull/126) (`fix/p0a-23-calendar-mapping-guard` → `main`), sudah di-merge pelaksana menurut aturan High |
| Alasan diaudit | Batch High. Owner meminta uji mutasi diulang pihak lain di kedua jalur sebelum status `Selesai` (27 Des 2026) |
| SHA dasar | `b218434` |
| Commit diaudit | `6d61854` (hasil squash #126 di `main`) |
| Perubahan auditor | Tidak ada perubahan kode atau test. Semua mutasi dan test sementara dikerjakan di worktree terpisah, lalu dikembalikan |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (Linux, 2 vCPU, `cargo` 1.97.0) |
| Tanggal | 27 Des 2026 |
| CI | 4 job hijau di `6d61854` (run [`52094972203`](https://github.com/DevKuroX/AIGES/actions/runs/52094972203)), termasuk Windows |
| Keputusan | **PASS**, status `Selesai`. Satu temuan Low yang tidak menahan: `P0A-23-A1` (Bab 5), ditutup sesudah audit di #128 |

Semua bukti di laporan ini **sintetis**. `p0a-22/db`, `p0a-16/db1`, dan `p0a-16/db2` tidak dibuka, dan tidak ada akses ke Exness.

## 1. Pemeriksaan umum

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked --no-fail-fast`: 710 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`, sudah ada sebelumnya). Jumlahnya sama dengan laporan pelaksana. Sampel BEI tidak tersedia di mesin auditor |
| Lint | `cargo fmt --all -- --check` dan `cargo clippy --workspace --all-targets --locked -- -D warnings` bersih |
| Lingkup | Delapan file berubah: semua path di `Touches`, ditambah file batch itu sendiri. Tanpa migrasi dan dependency baru. Test lama tidak dihapus atau dilonggarkan |
| Kode | Satu fungsi, `HistoricalGapCalendar::validate_date_range`, dipakai kedua jalur. `from_venue_calendar_config` dan pembacaan kalender dari halaman raw tidak berubah |

## 2. Kode lama dengan test baru

`runner.rs`, `main.rs`, dan `adapter.rs` dikembalikan ke `b218434`, sedangkan file test tetap versi baru: 4 gagal, 3 lulus.

- **Gagal:** keempat test penolakan (kriteria 1 sampai 6). Artinya test itu memang mendeteksi masalah yang diperbaiki.
- **Lulus:** test kriteria 7, 8, dan 9. Artinya digest yang tertulis di test sama dengan hasil kode sebelum perubahan.

## 3. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Backfill, pair tidak terdaftar gagal permanen | PASS | Test; mutasi M1, X5 |
| 2. Backfill, rentang di luar masa berlaku ditolak, penuh atau sebagian | PASS | Test; mutasi M1, M3a, M3b, X3; test batas sementara (Bab 5) |
| 3. Ditolak sebelum candle diminta, tidak ada yang tersimpan | PASS | Test: 0 permintaan, 0 bar, 0 halaman raw, 0 checkpoint; mutasi M4 |
| 4. Bar harian, pair tidak terdaftar: exit bukan nol, 0 baris | PASS | Test lewat binary `aiges-worker`; mutasi M2, X2, X5 |
| 5. Bar harian, H1 di luar masa berlaku | PASS | Test lewat binary; mutasi M2, M3a, M3b, X2, X3, X4a |
| 6. Pesan menyebut pair, versi kalender, dan alasan | PASS | Test; mutasi M7a, M7b |
| 7. Tujuh pair terdaftar tidak berubah | PASS | Bab 2; mutasi X4b |
| 8. Crypto tetap jalan di kedua jalur | PASS | Bab 2; mutasi M5 (backfill), X1 (bar harian) |
| 9. `rebuild-from-raw` dengan kalender `null` atau kosong | PASS | Bab 2; mutasi M6 |

## 4. Uji mutasi

Perintah: `cargo test --locked -p aiges-worker --test p0a23_calendar_mapping_guard -- --test-threads=1 --nocapture`, dan `cargo test --locked -p aiges-data --lib validate_date_range`. Semua mutasi berhasil dikompilasi; kegagalannya terjadi saat test berjalan. "Unit" berarti test unit di `adapter.rs` ikut gagal. Sesudah mutasi terakhir, kode dikembalikan dan 7 test integrasi serta test unit lulus lagi.

### 4.1 Mutasi batch: 9 dari 9 tertangkap

| # | Mutasi | Jalur | Test yang gagal |
|---|---|---|---|
| M1 | Pemeriksaan backfill dihapus | Backfill | kriteria 1, 2 |
| M2 | Pemeriksaan bar harian dihapus | Bar harian | kriteria 4, 5 |
| M3a | Hanya tanggal awal yang diperiksa | Keduanya | kriteria 2, 5, unit |
| M3b | Hanya tanggal akhir yang diperiksa | Keduanya | kriteria 2, 5, unit |
| M4 | Pemeriksaan sesudah candle diminta | Backfill | kriteria 1, 2 (1 permintaan, seharusnya 0) |
| M5 | Crypto ikut ditolak | Backfill | kriteria 8 |
| M6 | Rebuild menolak kalender `null` atau kosong | Rebuild | kriteria 9 |
| M7a | Pesan tanpa nama pair | Keduanya | kriteria 1, 4, unit |
| M7b | Pesan tanpa tanggal yang tidak tercakup | Keduanya | kriteria 2, 5, unit |

### 4.2 Mutasi auditor: 6 dari 8 tertangkap

| # | Mutasi | Hasil |
|---|---|---|
| X1 | Crypto ditolak di `derive-daily-bars` | Tertangkap: kriteria 8 |
| X2 | Pemeriksaan bar harian dipindah ke sesudah tulis DB | Tertangkap: kriteria 4, 5 (2 baris tersimpan, seharusnya 0) |
| X3 | Tanggal awal dan akhir diperiksa, celah di tengah diabaikan | Tertangkap: kriteria 2, 5, unit |
| X4a | Batas `valid_from` longgar satu hari | Tertangkap: kriteria 5, unit |
| X4b | Batas `valid_from` ketat satu hari | Tertangkap: kriteria 7, unit |
| X4c | Batas `valid_to` longgar satu hari | **Lolos** → `P0A-23-A1` |
| X4d | Batas `valid_to` ketat satu hari | **Lolos** → `P0A-23-A1` |
| X5 | Pair tidak terdaftar diterima | Tertangkap: kriteria 1, 4, unit |

X3 dijalankan dua kali. Versi pertama gagal karena tanggal di pesannya salah, bukan karena celahnya diterima. Versi kedua menjaga pesannya tetap benar dan tetap tertangkap; hanya versi kedua yang dihitung.

## 5. Temuan

### `P0A-23-A1` (Low, celah test) — ditutup di #128

- **Isi:** tidak ada test permanen untuk rentang yang berakhir tepat di `valid_to`, atau tepat satu hari sesudahnya. Bila kelak batas itu bergeser satu hari, test tidak akan mendeteksinya.
- **Perilaku sekarang benar.** Test sementara dengan `valid_to = 2025-12-31` di kedua jalur: rentang yang berakhir 2025-12-31 diterima, dan yang berakhir 2026-01-01 ditolak dengan menyebut 2026-01-01. Test yang sama gagal pada X4c dan X4d.
- **Dampak sekarang: tidak ada.** Kedua entri `regular_week` di `config/venue_calendar.exness_v0_3.toml` tidak punya `valid_to`.
- **Kenapa tidak menahan:** kriteria 2 dan 5 terpenuhi, dan tidak ada data yang salah (AUDIT Bab 5.0). Tidak masuk `bug_finding.md`, karena registry itu hanya untuk perilaku salah.
- **Tindakan:** tambahkan test batas `valid_to` di kedua jalur, paling lambat sebelum entri `regular_week` pertama yang memakai `valid_to` masuk ke file kalender. Tidak ditambahkan di sini karena PR ini hanya dokumen.
- **Pembaruan (#128, `e44eb02`):** test `valid_to_boundary_is_inclusive_in_backfill_and_derive` ditambahkan untuk kedua jalur. X4c dan X4d sekarang tertangkap. Tabel di Bab 4.2 tetap mencatat hasil pada saat audit.

### Temuan yang ditutup

| ID | Dasar penutupan |
|---|---|
| `P0A-22-A2` | Kriteria 1 dan 3; mutasi M1, M4, X5 |
| `AUD-P0-WORKER-42` | Kriteria 4 dan 5; mutasi M2, X2, X5 |
| `AUD-P0-WORKER-43` | Kriteria 2 dan 3; mutasi M1, M3a, M3b, X3 |

## 6. Yang tidak dibuktikan

- Perilaku pada dataset asli. Tidak ada job yang dijalankan atas `p0a-22/db`.
- Jalur live ke Exness. Backfill diuji lewat fungsi job dengan sumber candle sintetis.
- Kebenaran isi kalender. Pemeriksaan ini hanya memastikan setiap tanggal tercakup; libur yang tidak tercatat tetap `GAP`.
- Kalender ekonomi. Itu bagian P0A-06, jadi A-10 tetap `Sebagian`.
