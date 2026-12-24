# PoC-06 persiapan — Jalur bridge MT5: EA + TCP dari Rust atau subprocess Python

| Atribut | Nilai |
|---|---|
| PoC | PoC-06 dan PoC-11 ([`ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), batch P22-01 |
| Pertanyaan | Jalur mana yang lebih baik untuk menghubungkan engine Rust ke terminal MT5? |
| Verdict | **INCONCLUSIVE.** Transport sudah diukur dengan terminal tiruan. Pengukuran dengan terminal MT5 asli **BLOCKED**: butuh Windows, terminal MT5, dan akun demo yang sudah login di PC owner |
| Tanggal | 24 Desember 2026 |
| Keamanan | Hanya baca. Tidak ada operasi order di harness, worker, maupun EA. Akun selain demo ditolak saat mulai dan sebelum setiap pembacaan. Tidak menerima login atau password |

## Dua jalur

| | A: `ea` | B: `python` |
|---|---|---|
| Alur | Engine Rust membuka server TCP di loopback, EA di terminal menyambung | Engine Rust menjalankan `mt5_worker.py`, bicara lewat stdin/stdout, worker memakai paket resmi `MetaTrader5` |
| Dependensi tambahan | EA `.ex5` dipasang di chart, `127.0.0.1` diizinkan di setelan terminal | Python dan paket `MetaTrader5` di PC |

"Rust native" murni, tanpa EA dan tanpa Python, tidak diuji. Saya tidak menemukan API resmi MetaQuotes untuk Rust. Meniru protokol internal paket Python tidak didokumentasikan dan bisa rusak setiap terminal diperbarui.

Kondisi uji dibuat sama: harness, protokol JSON per baris, operasi, dan ukuran data yang sama.

## Hasil dengan terminal tiruan (bukan latensi MT5)

Linux, 2 vCPU, build release, 5.000 panggilan per operasi, 3 kali ulang. Angka di bawah adalah rentang dari 3 run; data mentah di [`results/`](results/).

| Ukuran | A: EA tiruan (Rust) | B: worker Python |
|---|---:|---:|
| Tick, p50 | 31–32 µs | 37–38 µs |
| Tick, p99 | 58–63 µs | 62–72 µs |
| Bar per detik (1.000 per permintaan) | 395–416 ribu | 383–404 ribu |
| Mulai sampai siap, median | 1,1–1,5 ms | 18–19 ms |
| Peer mati sampai tick pertama dari peer baru | 1,5–1,6 ms | 19–20 ms |
| Memori peer | 4 MB | 14 MB |
| Peer mati terbaca sebagai error | ya | ya |
| Operasi order ditolak | ya | ya |

**Yang bisa disimpulkan:** dengan terminal tiruan, transport bukan pembeda. Selisihnya beberapa mikrodetik.

**Yang tidak bisa disimpulkan:** latensi MT5, kestabilan, dan jumlah akun per PC. EA tiruan juga ditulis dalam Rust dan tidak memakai timer, jadi angka A lebih bagus daripada yang mungkin dicapai EA asli.

## Fakta dari dokumentasi resmi

- Socket MQL5 hanya bisa dipakai EA dan script, maksimal 128 per program ([SocketCreate](https://www.mql5.com/en/docs/network/socketcreate)).
- Timer MQL5 paling cepat sekitar 10–16 ms ([EventSetMillisecondTimer](https://www.mql5.com/en/docs/eventfunctions/eventsetmillisecondtimer)). EA di PoC ini memeriksa socket lewat timer, jadi **hipotesis**: round-trip jalur A di terminal asli sekitar 10–16 ms, bukan mikrodetik.
- Paket Python `MetaTrader5` hanya punya wheel Windows ([PyPI](https://pypi.org/project/MetaTrader5/)). Di Linux, jalur B butuh Wine.
- `initialize()` bisa menyalakan terminal sendiri dan memakai password yang sudah tersimpan di terminal, jadi AIGES tidak perlu menerima password ([initialize](https://www.mql5.com/en/docs/python_metatrader5/mt5initialize_py)). `path` memilih terminal, sehingga beberapa akun kemungkinan berarti beberapa folder terminal. Ini belum diuji.

## Batas harness yang perlu diperhatikan di PC

- Pipa Python dan `accept()` belum punya batas waktu, jadi worker atau EA yang macet membuat harness menunggu terus. Tambahkan sebelum uji "terminal ditutup paksa".
- Waktu mulai jalur A mencakup orang memasang EA, dan jalur B bisa mencakup menyalakan terminal. Jangan dibandingkan langsung.
- Belum terbukti EA menyadari koneksi yang ditutup harness. Uji ini lebih dulu.
- Worker berjalan dengan `python -I`, yang mengabaikan paket di folder pengguna. Pasang `MetaTrader5` di venv dan pakai `--python`.

## Cara menjalankan

```bash
cd research/poc/mt5-bridge
cargo test
cargo run --release -- ea --stub --n 5000
cargo run --release -- python --stub --n 5000
```

Di PC Windows dengan terminal demo yang sudah login (jangan `--stub`):

```powershell
python -m venv .venv
.venv\Scripts\pip install MetaTrader5
cargo run --release -- python --python .venv\Scripts\python.exe --symbol EURUSD --n 5000 --out results\win-python-1.json
# Compile mql5\AigesBridgeProbe.mq5 di MetaEditor, izinkan 127.0.0.1, pasang di satu chart, lalu:
cargo run --release -- ea --symbol EURUSD --n 5000 --out results\win-ea-1.json
```

Nama simbol mengikuti terminal (akun Exness bisa memakai akhiran seperti `EURUSDm`).

## Sisa pekerjaan untuk PoC-06 dan PoC-11

1. `AigesBridgeProbe.mq5` belum pernah dikompilasi atau dijalankan.
2. Kedua jalur di terminal asli, minimal 3 run saat pasar buka, termasuk terminal ditutup paksa dan koneksi internet putus.
3. 2–3 terminal sekaligus: memori, CPU, dan pemisahan akun.
4. Waktu `OrderSend` di akun demo **tidak** termasuk PoC ini. Itu butuh izin owner dan jalur order yang melewati Event Gate, Risk Engine, dan token otorisasi.

Pilihan jalur ditetapkan owner sesudah butir 1–3 punya angka.
