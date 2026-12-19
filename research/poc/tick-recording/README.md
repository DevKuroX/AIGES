# PoC-01 — Throughput rekaman tick

| Atribut | Nilai |
|---|---|
| PoC | PoC-01 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6) |
| Pertanyaan | Apakah menulis tick bid/ask ke SQLite cukup cepat untuk Price Recorder, atau perlu format biner khusus? |
| Status | **Sebagian** — diulang di PC Windows owner (3 run); throughput SQLite batch 1000 di bawah target asumsi 40.000 tick/detik; diterima owner sebagai Sebagian (19 Des 2026); beban puncak nyata dan format rekaman diputuskan di P0-A (`A-11`, PoC-10) |
| Tanggal | 18–19 Desember 2026 |

## Metode

Program Rust mandiri (`src/main.rs`, bukan bagian workspace AIGES) menulis 2.000.000 tick sintetis untuk 100 instrumen yang diselang-seling. Setiap tick: `listing_id`, `ts_ns`, `bid`, `ask` sebagai integer berskala (harga × 10⁵), sesuai arah ADR-031.

Varian yang diukur:

- SQLite (`rusqlite` 0.32.1 bundled, versi yang sama dengan workspace), tabel `WITHOUT ROWID` dengan primary key `(listing_id, ts_ns)`, `journal_mode=WAL`, commit per 1, 100, dan 1000 tick, `synchronous=NORMAL` dan `FULL`.
- File biner append-only, record tetap 28 byte, `BufWriter` 64 KiB, flush per 1000 tick, dengan dan tanpa `fsync`.

Menjalankan:

```bash
cd research/poc/tick-recording
cargo run --release
```

File uji ditulis ke direktori sementara OS (`std::env::temp_dir()`: `/tmp` di Unix, `%TEMP%` di Windows) dan dihapus setelah setiap varian diukur. Sebelum 19 Desember 2026 path di-hardcode `/tmp/...` sehingga gagal di Windows (`C:\tmp` tidak ada); perubahan ini hanya portabilitas path dan pembersihan file, tidak mengubah beban kerja yang diukur.

## Hasil (sandbox)

Lingkungan: Linux, 2 vCPU Intel Xeon 2.10 GHz, disk virtual ext4, `rustc 1.97.0`.

| Varian | Tick/detik | Byte/tick |
|---|---:|---:|
| SQLite WAL, `NORMAL`, commit per tick | 77.026 | 25,9 |
| SQLite WAL, `NORMAL`, batch 100 | 114.402 | 25,9 |
| SQLite WAL, `NORMAL`, batch 1000 | 388.413 | 25,9 |
| SQLite WAL, `FULL`, batch 1000 | 368.625 | 25,9 |
| Biner append, flush per 1000 | 68.590.401 | 28,0 |
| Biner append, `fsync` per 1000 | 8.245.960 | 28,0 |

## Hasil (PC Windows owner)

Lingkungan: Windows 10 Pro 10.0.19045 build 19045, Intel Celeron N4000 @ 1.10 GHz (2 core / 2 logical), RAM 11,8 GB, disk AP-SSD-A1-128 (SSD, SATA, 128 GB), `rustc 1.100.1`, `cargo 1.100.1`, SQLite 3.46.0 (bundled `rusqlite` 0.32.1). Direktori sementara di `C:\Users\devkurox\AppData\Local\Temp`. Windows Defender: service `WinDefend` berhenti (`Stopped`, Manual) dan `DisableRealtimeMonitoring = True`; tidak ada produk antivirus pihak ketiga yang terdeteksi lewat `SecurityCenter2`. Antivirus tidak dimatikan oleh agent.

Dijalankan 3 kali berurutan dengan mesin tanpa beban kompilasi/proses berat lain (`cargo run --release`, exit code 0 setiap run):

| Varian | Run 1 (tick/detik) | Run 2 (tick/detik) | Run 3 (tick/detik) | Rata-rata (tick/detik) |
|---|---:|---:|---:|---:|
| SQLite WAL, `NORMAL`, commit per tick | 3.708 | 3.651 | 3.714 | 3.691 |
| SQLite WAL, `NORMAL`, batch 100 | 5.564 | 5.322 | 5.516 | 5.467 |
| SQLite WAL, `NORMAL`, batch 1000 | 24.720 | 22.846 | 23.612 | **23.726** |
| SQLite WAL, `FULL`, batch 1000 | 20.852 | 19.948 | 20.597 | 20.466 |
| Biner append, flush per 1000 | 18.274.787 | 17.842.964 | 19.074.778 | 18.397.510 |
| Biner append, `fsync` per 1000 | 234.109 | 259.089 | 263.881 | 252.360 |

Byte per tick: SQLite 25,9; biner 28,0. Waktu per varian pada Run 1: batch 1 = 539,32 s; batch 100 = 359,47 s; batch 1000 = 80,91 s; `FULL` batch 1000 = 95,91 s; biner flush = 0,11 s; biner `fsync` = 8,54 s.

Perbandingan dengan sandbox Linux: SQLite batch 1000 di PC ini 16,4× lebih lambat (23.726 vs 388.413 tick/detik); commit per tick juga ~21× lebih lambat (3.691 vs 77.026). Biner append `fsync` per 1000 di PC ini 252.360 tick/detik (sandbox 8.245.960).

## Pembanding beban nyata

Probe Dukascopy satu jam (15 Des 2026 12:00 UTC, PRD Bab 11): EURUSD 5.256 tick, GBPUSD 5.393 tick, USDJPY 5.125 tick, XAUUSD 14.062 tick — sekitar 1,4–3,9 tick/detik per instrumen. Untuk 100 instrumen dengan lonjakan 10×, beban puncak kira-kira 1.000–4.000 tick/detik.

## Kesimpulan sementara

- Di sandbox, SQLite WAL batch 1000 berada sekitar 100× di atas beban puncak perkiraan. Di PC Windows owner, SQLite WAL batch 1000 (rata-rata 23.726 tick/detik) berada **5,9×** di atas perkiraan puncak tertinggi 4.000 tick/detik — **di bawah kriteria 10× (≥ 40.000 tick/detik)**.
- Batching menentukan hasil: commit per tick 6,4× lebih lambat daripada batch 1000 di PC ini. Price Recorder sebaiknya flush berdasarkan waktu atau jumlah (mis. ±100 ms atau N tick), mana yang lebih dulu.
- Representasi hex tidak diuji karena hanya teks dari data biner: ukurannya dua kali lipat dan tidak menambah kecepatan.
- File biner append-only jauh lebih cepat (flush 18,4 juta tick/detik; `fsync` per 1000 = 252.360 tick/detik), tetapi tanpa query, indeks, atau transaksi. Pertimbangkan hanya bila order book penuh atau tick sangat padat terbukti melebihi kemampuan SQLite (ADR-007, `NFR-14`).
- Konsekuensi keputusan: pada PC ini SQLite batch 1000 belum memenuhi kriteria 10× untuk asumsi puncak 4.000 tick/detik. Bila beban puncak nyata yang diukur di P0-A ≤ 2.372 tick/detik, kriteria 10× terpenuhi; bila 4.000 tick/detik, tidak. Keputusan (optimasi Price Recorder, hardware target lain/VPS, atau revisi kriteria) ada pada owner.

## Keterbatasan

- Data sintetis; pola timestamp dan harga tidak sama dengan feed nyata.
- Beban puncak nyata belum terukur: angka 4.000 tick/detik adalah perkiraan tertinggi dari probe Dukascopy satu jam (bukan hasil pengukuran adapter penuh). Ini asumsi sampai diukur di P0-A.
- Disk fisik SSD SATA pada PC kelas rendah (Celeron N4000, 2 core); `fsync` di sandbox dapat di-cache hypervisor sehingga angka sandbox optimistis.
- Tidak ada pembacaan bersamaan (research/UI membaca saat recorder menulis) — lihat PoC-08.
- Satu writer, satu proses; tidak mengukur latensi end-to-end dari provider.
- Pengukuran Windows memakai direktori sementara di drive sistem; tidak membandingkan drive data terpisah.

## Kriteria lulus PoC

Diulang di perangkat target owner (PC Windows dan VPS) dengan throughput SQLite batch ≥ 10× beban puncak terukur dari adapter nyata.

Status PC Windows (19 Des 2026): **belum lulus terhadap asumsi puncak tertinggi 4.000 tick/detik** — batch 1000 `NORMAL` rata-rata 23.726 tick/detik (59,3% dari target 40.000). Beban puncak nyata tetap harus diukur di P0-A sebelum status akhir ditetapkan.

## Keputusan owner (19 Des 2026)

- Hasil Windows 23.726 tick/detik diterima sebagai **Sebagian**. Angka hasil tidak diubah.
- Target 40.000 tick/detik berasal dari asumsi lama (100 instrumen tick penuh). Dengan rekaman bertingkat `FR-DATA-10`, kapasitas watchlist tick penuh di PC ini sekitar **60 instrumen** pada lonjakan 10×.
- Keputusan final kapasitas dan format rekaman ada di P0-A (`A-11`, PoC-10) setelah beban nyata dan perangkat target terukur.
- PoC-01 tidak menghalangi T0-21, T0-19, T0-15; gerbang "berhenti bila di bawah kriteria" hanya berlaku untuk PoC-01 sendiri.
