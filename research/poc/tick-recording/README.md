# PoC-01 — Throughput rekaman tick

| Atribut | Nilai |
|---|---|
| PoC | PoC-01 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6) |
| Pertanyaan | Apakah menulis tick bid/ask ke SQLite cukup cepat untuk Price Recorder, atau perlu format biner khusus? |
| Status | **Sebagian** — hasil awal di sandbox; wajib diulang di perangkat target owner |
| Tanggal | 18 Desember 2026 |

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

File uji ditulis ke `/tmp/poc_*`.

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

## Pembanding beban nyata

Probe Dukascopy satu jam (15 Des 2026 12:00 UTC, PRD Bab 11): EURUSD 5.256 tick, GBPUSD 5.393 tick, USDJPY 5.125 tick, XAUUSD 14.062 tick — sekitar 1,4–3,9 tick/detik per instrumen. Untuk 100 instrumen dengan lonjakan 10×, beban puncak kira-kira 1.000–4.000 tick/detik.

## Kesimpulan sementara

- SQLite WAL dengan batch 1000 berada sekitar 100× di atas beban puncak perkiraan. Penyimpanan bukan bottleneck untuk rekaman quote forex/saham/crypto spot.
- Batching menentukan hasil: commit per tick 5× lebih lambat daripada batch 1000. Price Recorder sebaiknya flush berdasarkan waktu atau jumlah (mis. ±100 ms atau N tick), mana yang lebih dulu.
- Representasi hex tidak diuji karena hanya teks dari data biner: ukurannya dua kali lipat dan tidak menambah kecepatan.
- File biner append-only jauh lebih cepat, tetapi tanpa query, indeks, atau transaksi. Pertimbangkan hanya bila order book penuh atau tick sangat padat terbukti melebihi kemampuan SQLite (ADR-007, `NFR-14`).

## Keterbatasan

- Data sintetis; pola timestamp dan harga tidak sama dengan feed nyata.
- Disk virtual; `fsync` dapat di-cache oleh hypervisor sehingga angka `FULL` dan `fsync` optimistis.
- Tidak ada pembacaan bersamaan (research/UI membaca saat recorder menulis) — lihat PoC-08.
- Satu writer, satu proses; tidak mengukur latensi end-to-end dari provider.

## Kriteria lulus PoC

Diulang di perangkat target owner (PC Windows dan VPS) dengan throughput SQLite batch ≥ 10× beban puncak terukur dari adapter nyata.
