# Bukti baca-saja lewat konektor Exness (23 Des 2026)

Akun demo owner, izin `trading.all:read`. Tidak ada order. Nomor akun dan data mentah tidak disimpan di sini.

| Hal | Hasil |
|---|---|
| Jumlah instrumen | 337 |
| Saham US (AAPL, NVDA) | Semua sesi `trading_disabled`; candle D1/H1 → HTTP 404 kode 4000. Cocok dengan P0A-04 (103/103 saham mati) |
| Indeks US500, USTEC, US30 | `enabled`; kategori `Indices`, `calc_mode=cfd_leverage`, contract size 1, min lot 0,14 / 0,05 / 0,05; triple swap Jumat |
| Histori US500 D1 | Diminta sejak 1 Jan 2019; bar pertama 5 Agu 2019 |
| Bid/ask USTEC H1 (59 bar, 21–23 Des 2026) | Lengkap; median spread close 0,90 poin indeks |
| BTCUSD, EURUSD | `enabled`, candle bid dan ask tersedia |
| Noise float teks harga | USTEC 36 dari 472 nilai (7,6%) punya digit melebihi `point_digits`; EURUSD 25 Mar–5 Apr 2019: 0 dari 1.664 |
| Candle berjalan | API **mengirim** candle yang belum tutup: BTCUSD D1 23 Des 2026 ikut terkirim pada hari yang sama (`to` = 23 Des 00:00 UTC). Ini membuktikan `AUD-P0-DATA-02` terjadi di data live |
| Jarak harga ke grid `point_digits` | Maksimum 4×10⁻¹⁰ tick (USTEC), 0 (EURUSD 2019): di bawah toleransi parser |
| Libur Natal | Indeks: Kamis tutup 18:15 UTC, Jumat tutup penuh. EURUSD: Kamis tutup 21:59 UTC |

**Yang tidak dibuktikan:** akun real bisa berbeda dengan demo; penyebab saham mati belum diketahui; kedalaman H1 indeks belum diukur.

**Akibat untuk K-7:** kelas saham P0 berstatus `PROVIDER_LIMITATION` di akun ini. Indeks adalah kelas `Index`, bukan `Equity`, jadi memakainya sebagai pengganti saham mengubah scope dan butuh keputusan owner.

## Sesi Natal 2026 per instrumen (25 Des 2026, baca saja)

Kondisi instrumen dibaca satu per satu lewat konektor. Jam dalam UTC.

| Instrumen | Kamis 24 Des tutup | Jumat 25 Des |
|---|---|---|
| EURUSD, GBPUSD, USDJPY, AUDUSD, USDCAD, USDCHF, NZDUSD | 21:58:59 | tutup penuh |
| XAUUSD | 18:44:59 | tutup penuh |
| USOIL | 18:29:59 | tutup penuh |
| US500, JP225 | 18:14:59 | tutup penuh |
| BTCUSD, ETHUSD | tidak tutup | buka 24 jam |

- Jam tutup awal berbeda per instrumen, jadi satu daftar libur untuk semua instrumen tidak cukup (K-25).
- Bahkan minggu biasa berbeda: pada jadwal 20 Des 2026, AUDUSD tutup Jumat 21:57:59 dan enam major lain 21:58:59.
- BTCUSD dan ETHUSD membawa `base_currency` dan `quote_currency` (`USD`).
- Satu dari 14 permintaan dijawab 429 karena dikirim bersamaan, lalu berhasil saat diulang.

**Yang tidak dibuktikan:** jadwal 1 Jan 2027 (baru terbaca di minggu itu), jadwal libur tahun-tahun sebelumnya, 324 instrumen lain, dan akun real.
