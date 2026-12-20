# PoC-10 — Format Penyimpanan Tick Lossless (`research/poc/tick-storage`)

| Atribut | Nilai |
|---|---|
| PoC / Keputusan | `PoC-10` (+ `PoC-08` baca bersamaan), menutup **`TO-07`** ([`docs/ARCHITECTURE.md`](../../../docs/ARCHITECTURE.md) Bab 17) |
| Status | **LULUS di PC Windows target (`6/6` K-P10)** — **Kandidat B (Segmen Biner Append-Only `.atks` terkompresi lossless + Indeks SQLite) TERPILIH** |
| Tanggal pengukuran (UTC) | `2026-12-20T07:27Z` |
| Lingkungan | Windows 10 Pro `10.0.19045` x86_64, Intel Celeron N4000 (2 core), SSD SATA, `rustc 1.100.1`, `cargo 1.100.1` |
| Basis laju tick | Asumsi tertulis **`1 tick/detik/pair`** (pasar forex tutup saat pengukuran; `7 major × 86.400 dtk × 5 hari = 3.024.000` tick/minggu; `× 52 minggu = 157.248.000` tick/tahun) |

---

## 1. Metode & Daftar Dependency

Crate mandiri di luar Cargo workspace produksi (`[workspace]` kosong). Kedua kandidat diuji pada PC target dengan generator tick deterministik (`DEFAULT_SEED = 0xA16E_5010_2026_1220`), batch `1.000` tick, 7 forex major dengan `point_digits` Exness (`5` untuk 6 pair, `3` untuk `USDJPY`), harga integer dalam satuan point, dan timestamp integer UTC mikrodetik:
- **Kandidat A (`sqlite_period_db`):** SQLite WAL `WITHOUT ROWID`, tabel `ticks` + `tick_batches` (SHA-256 per batch, `seq_no`) + `ledger_batch_refs` + trigger retensi.
- **Kandidat B (`binary_segment_zlib_sqlite_index`):** File segmen biner append-only `.atks` (header 68 byte: magic `"ATKS"`, `seq_no`, `record_count`, `min_ts_us`, `max_ts_us`, `payload_len`, SHA-256 32 byte + payload delta-encoded zigzag varint terkompresi zlib lossless) terindeks SQLite (`tick_segments`, `tick_frames`, `ledger_segment_refs` + trigger retensi).

| Dependency | Versi | Alasan |
|---|---|---|
| `rusqlite` | `0.32` (`bundled`) | Kandidat A & tabel indeks + retensi ledger Kandidat B (sama dengan workspace) |
| `flate2` | `1` | Kompresi lossless zlib pada payload frame `.atks` (Kandidat B) |
| `sha2` / `hex` | `0.10` / `0.4` | Checksum SHA-256 per batch/frame dan verifikasi arsip |
| `serde` / `serde_json` | `1` | Serialisasi ringkasan benchmark ke `results/benchmark_summary.json` |
| `chrono` | `0.4` | Cap waktu UTC pada laporan hasil |

---

## 2. Tabel Hasil K-P10 × Kandidat

Sumber angka: [`results/benchmark_summary.json`](results/benchmark_summary.json) + uji crash `Stop-Process -Force` di PC target.

| Kriteria K-P10 | Target | Kandidat A (SQLite Period DB) | Kandidat B (Segmen Biner `.atks` + Indeks SQLite) |
|---|---|---|---|
| **K-P10 #1** Round-trip lossless 100% (integer + teks harga) | 100% identik | **PASS** | **PASS** |
| **K-P10 #2** Throughput tulis berkelanjutan + baca bersamaan (PoC-08) | ≥ 2.000 tick/detik | **PASS** — `72.038,6` tick/dtk (876 query baca: p50 `23,29 ms`, p95 `58,66 ms`) | **PASS** — `728.676,5` tick/dtk (189 query baca: p50 `0,76 ms`, p95 `1,83 ms`) |
| **K-P10 #3** Proyeksi ukuran 1 tahun (7 major, termasuk indeks) | **≤ 6,0 GB/tahun** | **FAIL** — **`11,718 GB/tahun`** (`225,35 MB/minggu`, `74,52 B/tick`) | **PASS** — **`1,000 GB/tahun`** (`19,22 MB/minggu`, `6,36 B/tick`) |
| **K-P10 #4** Replay baca berurutan 1 minggu × 7 pair (`3.024.000` tick) | ≤ 20,0 detik | **PASS** — `1,460 detik` | **PASS** — `0,633 detik` |
| **K-P10 #5** Crash `Stop-Process -Force` + deteksi 100% (hilang ≤ 1 batch) | 100% terdeteksi, hilang ≤ 1 batch | **PASS** — `325` batch utuh (`325.000` tick), 0 korupsi, hilang ≤ 1 batch | **PASS** — `959` frame utuh (`959.000` tick), 0 korupsi, hilang ≤ 1 batch |
| **K-P10 #6** Retensi ledger (tolak hapus dirujuk) + arsip/hash/pulihkan | Lulus keduanya | **PASS** | **PASS** |
| **Verdict Akhir** | Semua 6 PASS | **FAIL** (gagal K-P10 #3) | **PASS (6/6)** — **TERPILIH** |

---

## 3. Uji Negatif & Uji Mutasi

- **Unit test (`cargo test --locked`):** 3/3 lulus (`k_p10_1_roundtrip_lossless_price_and_timestamp_both_candidates`, `negative_tests_segment_truncated_checksum_seq_gap_and_ledger_retention`, `negative_tests_sqlite_checksum_seq_gap_and_ledger_retention`).
- **4 uji negatif wajib:** file/segmen terpotong (`Truncated`), checksum diubah (`ChecksumMismatch`), nomor urut loncat (`SequenceGap`), dan percobaan hapus/arsip segmen dirujuk ledger (`LedgerRetentionBlocked`) — semua terdeteksi 100%.
- **3 uji mutasi (worktree sementara `%TEMP%\aiges-mut-poc10`):** checksum diabaikan, deteksi segmen terpotong dimatikan, guard ledger dilepas — 3/3 tertangkap (`FAILED`).

---

## 4. Keputusan (`TO-07` Ditutup)

Mengikuti aturan keputusan owner (pilih format paling sederhana yang lulus semua K-P10):
- Kandidat A (SQLite murni) **gagal** K-P10 #3 (`11,718 GB/tahun > 6,0 GB/tahun`).
- **Kandidat B (Segmen biner append-only `.atks` terkompresi delta+zlib dengan header integritas 68 byte + indeks SQLite + guard retensi ledger)** lulus 6/6 K-P10 (`1,000 GB/tahun`, `728.676,5` tick/detik, replay 1 minggu `0,633` detik) dan dipilih sebagai format resmi Price Recorder (`A-11`, `FR-DATA-11`, menutup `TO-07`).
