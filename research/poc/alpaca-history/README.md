# PoC — Riwayat saham US lewat Alpaca (hanya baca)

| Lingkungan | Verdict |
|---|---|
| VPS Ubuntu 24.04 | **PASS** (30 Des 2026) |

Jalur kedua untuk data saham (K-39). Jalur pertama tetap MT5 ([`mt5-history`](../mt5-history/README.md), K-29).

**Pertanyaan:** apakah API key Alpaca milik owner memberi riwayat bar dan quote yang cukup panjang, konsisten, dan bisa ditarik ulang untuk riset saham harian?

**Yang tidak berubah:** CFD saham US di Exness tetap scope dan tetap tempat eksekusi (K-7, K-17). PoC ini tidak memilih provider dan tidak menutup A-08. Itu keputusan owner sesudah hasilnya ada.

## Keamanan

- Hanya `GET` ke `https://data.alpaca.markets`. Host lain, termasuk host trading `api.alpaca.markets` dan `paper-api.alpaca.markets`, tidak dipanggil. Tidak ada order.
- Key dibaca dari env di VPS dengan nama `APCA_API_KEY_ID` dan `APCA_API_SECRET_KEY`. Owner menyatakan key-nya sudah ada (26 Des 2026); nama variabelnya belum dicek. Cek keberadaannya tanpa mencetak nilainya. Bila namanya berbeda, petakan saat menjalankan; jangan menyalin nilainya ke file di repo.
- Key tidak muncul di argumen perintah, log, laporan, atau pesan error.
- Data mentah disimpan di luar repo (`~/.local/share/AIGES/alpaca-poc/`). Yang di-commit hanya hitungan dan hash.

## Yang diuji

Simbol: `AAPL` `MSFT` `NVDA` `TSLA` `AMZN`, sama dengan PoC MT5. Rentang tetap: 2016-01-01 sampai 2026-12-24.

| # | Uji | Yang dicatat |
|---|---|---|
| 1 | Akses. Bar harian dengan `feed=sip`, lalu `feed=iex`, akhir rentang lebih tua dari 15 menit | Kode HTTP tiap feed, dan feed yang dipakai bila parameternya kosong. `feed` selalu ditulis eksplisit di uji lain |
| 2 | Panjang data. `1Day` dan `1Hour`, `adjustment=raw`, semua halaman sampai `next_page_token` kosong | Jumlah bar, bar pertama dan terakhir, bar ganda, urutan mundur, OHLC tidak masuk akal |
| 3 | Hari bursa. Tanggal bar harian dibanding hari kerja US | Hari tanpa bar, didaftar. Cocokkan dengan kalender libur resmi NYSE atau Nasdaq beserta sumbernya |
| 4 | Split. Tarik `raw` dan `split`, bandingkan rasionya di sekitar tanggal split | AAPL 4:1 (31 Agu 2020), TSLA 5:1 (31 Agu 2020) dan 3:1 (25 Agu 2022), NVDA 4:1 (20 Jul 2021) dan 10:1 (10 Jun 2024), AMZN 20:1 (6 Jun 2022). MSFT sebagai pembanding tanpa split. Konfirmasi tanggal dari sumber resmi |
| 5 | Tarik ulang seluruh data minimal 1 jam kemudian | Hash per simbol, timeframe, dan adjustment. Bar yang berubah didaftar menurut waktunya |
| 6 | Quote historis. Quote terakhir sebelum tiap jam sesi biasa (10:00–16:00 New York), pada 4 tanggal: 2016, 2020, 2024, 2026 | Ada atau tidak, umur quote, spread median dalam bps, quote dengan bid ≥ ask |
| 7 | Jam sesi bar `1Hour` | Jam pertama dan terakhir per hari di musim panas dan dingin, dan apakah jam di luar sesi biasa ikut |
| 8 | Agregasi. Bar harian dihitung ulang dari `1Hour` sesi biasa untuk 20 hari | Selisih OHLC. Perbedaan dijelaskan, bukan disembunyikan |
| 9 | Batas permintaan | Jumlah permintaan, 429, dan lama run. Tetap di bawah 200 per menit |

Uji 4 penting karena harga yang disesuaikan memakai pengetahuan masa depan. Laporan harus menyebut cara riset nanti memakai `raw` beserta tanggal split-nya, tanpa bocor.

## Verdict

Angka ini garis ukur PoC, **bukan batas yang disetujui owner**.

| Verdict | Syarat |
|---|---|
| FAIL | Key ditolak; ada bar ganda atau OHLC rusak; bar lama berubah di tarikan kedua tanpa penjelasan; atau rasio split salah |
| INCONCLUSIVE | Hanya IEX yang bisa diambil; histori harian kurang dari 5 tahun; hari bursa hilang tanpa penjelasan; atau quote historis tidak tersedia |
| PASS | Tidak ada satu pun di atas |

Exit code bukan 0 untuk key yang hilang, HTTP selain 200, halaman terpotong, dan data kosong. Kegagalan tidak boleh tercatat sebagai sukses.

## Fakta dari dokumentasi (dicek 26 Des 2026, belum diuji)

- Paket gratis: histori sejak 2016, 200 panggilan per menit, 15 menit terakhir tidak bisa diambil ([sumber](https://docs.alpaca.markets/docs/about-market-data-api)).
- Tanpa langganan, SIP bisa diambil bila `end` minimal 15 menit yang lalu. Bar harian dikelompokkan menurut hari New York, dan bar tanpa transaksi tidak dikirim ([FAQ](https://docs.alpaca.markets/us/docs/market-data-faq)).
- Satu halaman paling banyak 10.000 data; `adjustment` bawaannya `raw` ([bar](https://docs.alpaca.markets/us/reference/stockbars)).
- **Belum jelas:** halaman lama menyebut akun khusus paper hanya berhak atas data IEX ([sumber](https://alpaca.markets/deprecated/docs/trading-on-alpaca/account-plans)). Uji 1 yang menjawabnya.

## Yang tidak dibuktikan walau PASS

- Kesamaan harga, jam, spread, dan biaya dengan CFD Exness. Datanya dari bursa US, bukan dari tempat eksekusi. Perbandingannya butuh hasil PoC MT5.
- Izin lisensi. Syarat pemakaian Alpaca belum dibaca. Laporan harus mengutip pasal soal pemakaian pribadi dan redistribusi, dan owner yang memutuskan sebelum datanya dipakai.
- Bias survivorship: lima simbol ini dipilih karena masih ada sekarang.
- Adanya edge.

## Hasil

Script, hasil ringkas, dan laporan disimpan di folder ini (`results/`). Pengerjaannya ringan: tanpa build Rust, jadi boleh bersamaan dengan batch lain di VPS.

### Status pengerjaan (30 Des 2026)

Dijalankan: `research/k-39-alpaca-history` branch, VPS Ubuntu 24.04, Python 3 stdlib.

| # | Uji | Hasil | Catatan |
|---|---|---|---|
| 1 | Akses | **OK** (exit 0) | SIP: HTTP 200, 2761 bar harian AAPL; IEX: 1613 bar; default = SIP; quote 2016: HTTP 200, 2 quote |
| 2 | Panjang data | **OK** (exit 0) | 10 set bar: 5×1Day (2761 bar/simbol), 5×1Hour (41K–43K bar/simbol); 0 dup, 0 rev, 0 OHLC rusak |
| 3 | Hari bursa | **OK** (exit 0) | 2761 hari ada = 2761 hari kerja diharapkan; 0 hilang; sumber kalender: ir.theice.com + web.archive.org NYSE + isstockmarketopentoday.com |
| 4 | Split | **OK** (exit 0) | 6 event split cocok ±2%: AAPL×4, TSLA×5, TSLA×3, NVDA×4, NVDA×10, AMZN×20; MSFT tidak berubah |
| 5 | Tarik ulang | **OK** (exit 0) | 20/20 kombinasi match=True (run1→run2 ≥1 jam, termasuk AMZN_1Hour_split selesai 08:24 UTC) |
| 6 | Quote historis | **OK** (exit 0) | 4 tanggal (2016, 2020, 2024, 2026): semua tersedia, 0 bad bid>ask, spread 0–0.95 bps |
| 7 | Jam sesi | **OK** (exit 0) | Bar 1Hour mencakup pre-market dan after-hours (expected); sesi biasa 09:30–16:00 ET terwakili |
| 8 | Agregasi | **OK** (exit 0) | 20 hari 2024; selisih open max 2.34% (pre-market); H/L/C max 0.40%; dicatat, bukan error |
| 9 | Batas permintaan | **OK** (exit 0) | 0 HTTP 429 selama seluruh pengujian; rate sleep 0.35s/req |

**Verdict: PASS** — semua 9 uji selesai, 0 FAIL, 0 INCONCLUSIVE.
