# P0-A A2 — Temuan Yahoo chart publik (tanpa kredensial)

Diakses **15 Des 2026 06:35 WIB** (data pasar terakhir 14 Des 2026). Tanpa cookie/
authorization/crumb; 22 request sekuensial (jeda 0,5 dtk), tidak ada 429 pada sampel kecil ini.
Lisensi/ToS Yahoo **tidak** dinilai di probe ini.

File bukti:
- `probe_yahoo_chart.py` + `summary.md`/`summary.json` + `raw/<SYM>.JK.json` — probe utama sesuai tugas (`range=max&interval=1d&events=div,split`)
- `probe_yahoo_chart_daily.py` + `summary_daily.md`/`summary_daily.json` + `raw_daily/<SYM>.JK.json` — pelengkap harian (`period1=0&period2=<now+1d>&interval=1d&events=div,split`)
- `analyse_daily_extra.py` + `extra_daily.md`/`extra_daily.json` — analisis offline dari `raw_daily`

## Temuan paling penting: `range=max&interval=1d` BUKAN harian

Yahoo mengasarkan granularity secara diam-diam (kolom `dataGranularity` di meta):
ticker berhistori panjang → `1mo`, ticker muda → `1wk`. Bar bertimestamp tengah malam WIB
di awal periode (tgl 1 / Senin), **plus satu bar ekstra di ekor** bertimestamp
`regularMarketTime` (14 Des 2026 ~16:14 WIB) untuk ticker aktif — periode berjalan
sudah termasuk hari itu, jadi menjumlah volume seri ini = double-counting.
Contoh: BBCA bar Des-2026 (1 Des) volume 1.148.644.600 lalu bar ekstra 14 Des
volume 87.832.300 (= volume harian 14 Des). GOTO bar mingguan 14 Des volume
4.506.746.800 (= harian) lalu bar ekstra hari yang sama volume 211.779.504.
SMCB (suspensi) tidak punya bar ekstra; seri bulanannya berhenti di 1 Des 2026
tetapi tetap flat. AADI/ASLI bar mingguan pertama **mendahului** `firstTradeDate`
(AADI 2 Des 2024 vs listing 5 Des; ASLI 1 Jan 2024 vs 5 Jan), sedangkan ticker lama
kehilangan bulan parsial pertama (BBCA mulai 1 Jul 2004, `firstTradeDate` 8 Jun 2004).

| Ticker | Kelompok | HTTP | Granularity `range=max` | Bar | Pertama (WIB) | Terakhir (WIB) | Div | Split |
|---|---|---:|---|---:|---|---|---:|---:|
| BBCA | aktif/split | 200 | 1mo | 271 | 2004-07-01 00:00 | 2026-12-14 16:14:57 | 48 | 2 |
| TLKM | aktif | 200 | 1mo | 268 | 2004-10-01 00:00 | 2026-12-14 16:14:58 | 29 | 1 |
| GOTO | IPO | 200 | 1wk | 246 | 2022-04-11 00:00 | 2026-12-14 16:14:38 | 0 | 0 |
| AADI | IPO | 200 | 1wk | 108 | 2024-12-02 00:00 | 2026-12-14 16:14:46 | 3 | 0 |
| SRIL | delisting | **404** | - | - | - | - | - | - |
| COWL | delisting | **404** | - | - | - | - | - | - |
| SMCB | suspensi | 200 | 1mo | 299 | 2002-02-01 00:00 | 2026-12-01 00:00 | 17 | 0 |
| ASLI | suspensi | 200 | 1wk | 156 | 2024-01-01 00:00 | 2026-12-14 16:14:37 | 0 | 0 |
| BBRI | rights | 200 | 1mo | 278 | 2003-12-01 00:00 | 2026-12-14 16:14:41 | 29 | 2 |
| BMRI | dividen | 200 | 1mo | 282 | 2003-08-01 00:00 | 2026-12-14 16:14:55 | 29 | 2 |

## Probe pelengkap harian (`period1/period2`, granularity `1d` asli)

| Ticker | HTTP | Bar harian | Pertama | Terakhir | Null close | Vol=0 | Vol null | Flat OHLC | Div | Split |
|---|---:|---:|---|---|---:|---:|---:|---:|---:|---:|
| BBCA | 200 | 5.551 | 2004-06-08 | 2026-12-14 | 0 | 119 | 0 | 121 | 48 | 2 |
| TLKM | 200 | 5.471 | 2004-09-28 | 2026-12-14 | 1 | 110 | 1 | 110 | 29 | 1 |
| GOTO | 200 | 1.120 | 2022-04-11 | 2026-12-14 | 0 | 3 | 0 | 119 | 0 | 0 |
| AADI | 200 | 481 | 2024-12-05 | 2026-12-14 | 0 | 0 | 0 | 4 | 3 | 0 |
| SRIL | 404 | - | - | - | - | - | - | - | - | - |
| COWL | 404 | - | - | - | - | - | - | - | - | - |
| SMCB | 200 | 6.183 | 2002-01-04 | 2026-12-14 | 0 | 623 | 0 | 780 | 17 | 0 |
| ASLI | 200 | 699 | 2024-01-05 | 2026-12-14 | 0 | 71 | 0 | 392 | 0 | 0 |
| BBRI | 200 | 5.702 | 2003-11-10 | 2026-12-14 | 0 | 135 | 0 | 136 | 29 | 2 |
| BMRI | 200 | 5.787 | 2003-07-14 | 2026-12-14 | 0 | 138 | 0 | 138 | 29 | 2 |

## Semantik timestamp & meta (teramati)

- Harian: `timestamp` epoch detik, **selalu 09:00 WIB / 02:00 UTC** (jam buka, bukan
  tutup), hanya Sen–Jum, monoton, tanpa duplikat, di semua 8 ticker yang hidup.
- `meta`: `exchangeName=JKT`, `fullExchangeName=Jakarta`, `currency=IDR`,
  `exchangeTimezoneName=Asia/Jakarta`, `gmtoffset=25200`. Tidak ada flag
  suspensi/delisting/status listing di meta.
- `regularMarketTime` ticker aktif ≈ 14 Des 2026 16:12–16:14 WIB; bar harian terakhir
  tanggal sama 09:00. SMCB `regularMarketTime` beku di **30 Jan 2025 16:00:03 WIB**.
- `firstTradeDate` = bar harian pertama persis (8/8). Untuk ticker lama ini awal
  cakupan Yahoo (BBCA 2004, TLKM 2004, SMCB 2002), **tidak boleh dianggap tanggal IPO**
  tanpa verifikasi eksternal. GOTO (11 Apr 2022, open 400, close 382) dan AADI
  (5 Des 2024, flat 6.650 selama 3 bar pertama, volume hari pertama 459.400)
  konsisten dengan awal listing mereka.
- `validRanges` GOTO/AADI/ASLI tidak memuat `10y` (histori < 10 tahun).

## Perilaku per kelompok

- **Delisting (SRIL, COWL): HTTP 404** di kedua mode, juga tanpa `events`.
  Body: `{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}`.
  Histori dihapus total → survivorship bias; tidak bisa direkonstruksi dari Yahoo.
- **Suspensi SMCB:** bar harian **terus diterbitkan** flat 775 volume 0 selama
  **447 bar (31 Jan 2025–14 Des 2026)**; bar volume>0 terakhir 30 Jan 2025
  (close 775, volume 10.800). Bukan gap, bukan null. Dividen tetap tercatat saat
  suspensi (7 Jul 2025 Rp41,30494; 5 Jun 2026 Rp36,518). Tanpa deteksi volume=0 +
  `regularMarketTime` beku, seri ini tampak "hidup".
- **Suspensi ASLI:** kini aktif lagi (14 Des 2026 close 204, volume 36.287.300),
  tetapi ada run volume=0 42 bar (30 Jul–29 Sep 2025, flat di 50), 9 bar
  (8–20 Okt 2025), 8 bar (2–11 Des 2025); volume=0 terakhir 5 Okt 2026 di harga 486.
  Flat OHLC 392/699 bar (56%), run flat terpanjang 143 bar (19 Feb–1 Okt 2025,
  mayoritas di lantai 50 dengan volume>0 sebagian).
- **IPO:** lihat di atas. GOTO tidak punya event dividen/split sama sekali
  (`events` kosong); flat OHLC 119 bar, termasuk 93 bar beruntun
  18 Mei–1 Okt 2026 yang OHLC-nya identik **di dalam hari** tetapi levelnya
  berpindah antarhari (50→43→37→32→28), volume tetap besar.
- **Aktif (BBCA/TLKM):** bersih di ekor seri; masalahnya di histori lama (di bawah).

## Null, volume nol/hilang, dan kalender yang berubah

- Null harian hampir tidak ada: hanya **TLKM 19 Jun 2019** satu bar null di semua
  field (termasuk volume & adjclose). Ticker lain 0 null. Di mode `range=max`,
  GOTO/ASLI masing-masing 1 bar null mingguan (artefak agregasi).
- Volume hilang dinyatakan sebagai **0, bukan null** (kecuali bar TLKM di atas).
- Ticker likuid lama punya 110–138 bar volume=0 flat, **108 tanggal sama** di
  BBCA+TLKM+BBRI+BMRI, terkonsentrasi sebelum 2020 dengan run libur panjang
  (mis. 11–19 Jun 2018, 7 bar; 23–30 Jun 2017, 6 bar) dan berhenti sekitar
  Mar 2020 (BBCA terakhir 16 Mar 2020, BBRI 7 Jun 2019). Sesudah itu libur bursa
  menjadi **gap** (gap terbesar 12 hari: 27 Mar–8 Apr 2025, pola Lebaran).
  Artinya semantik kalender tidak konsisten antar-era: bar volume=0 lama ≠ suspensi.
- Sebaliknya GOTO+ASLI volume=0 pada tanggal yang sama 15 Jan 2024 dan
  25–26 Mar 2024 saat BBCA bertransaksi normal → penghentian per-ticker, bukan libur.
- Anomali volume kecil: SMCB 666 bar volume <1.000 (minimum 1); BBCA/TLKM/BBRI/BMRI
  masing-masing 7–8 bar volume 4–30 pada 2007–2013. Unit/kualitas volume lama tidak seragam.
- OHLC inkonsisten (open di luar high/low) 4–9 bar pada ticker lama, contoh
  BBCA 24 Apr 2006 open 472,5 > high 467,5.

## Events, split, dividen, rights, dan penyesuaian harga

- `events=div,split` bekerja tanpa kredensial; `adjclose` selalu ikut terkirim.
  Kunci event hanya `dividends` dan/atau `splits` — **tidak ada event rights issue**.
- Di mode harian, key event = `date` internal (09:00 WIB pada tanggal event;
  satu dividen BBCA offset 1 hari). Di mode `range=max`, key **di-snap ke awal
  periode** (1 Des / Senin) sedangkan `date` internal mempertahankan tanggal asli —
  memakai key di mode max bisa meleset sampai ~sebulan. Selalu pakai `date` internal.
- **BBCA split tercatat 2:** 2:1 pada 28 Jan 2008 dan 5:1 pada 13 Okt 2021.
  OHLC historis sudah diskala split (12 Okt 2021 close 7.320, skala pasca-split).
  Dividen 48 event, terakhir 30 Nov 2026 Rp35; jumlah BBCA/BBRI belakangan integer.
- **BMRI dividen 29 event**, terakhir 16 Sep 2026 Rp66; tetapi banyak jumlah pecahan
  (14 Apr 2025 Rp466,18436; 11 Mei 2026 Rp376,95694). TLKM (18 Jun 2026 Rp223,16588),
  SMCB, dan AADI (Rp538,08/463,32/1.182,74) juga pecahan → **amount tampak sudah
  disesuaikan (adjusted), bukan nominal kas apa adanya**; jangan dipakai sebagai
  dividen per saham tanpa cross-check sumber primer. (Inferensi dari pola pecahan.)
- **BBRI rights tidak terlihat sebagai event:** hanya 29 dividen + 2 split
  (2:1 11 Jan 2011, 5:1 10 Nov 2017). Penyesuaian rights/split tertanam diam-diam
  di OHLC+volume: close pecahan pada 4.434/5.702 bar BBRI dan 3.450/5.787 bar BMRI
  (BBCA 310 bar), volume awal BBRI 5,66 miliar lembar. Harga historis Yahoo adalah
  harga **adjusted**, bukan harga transaksi saat itu; faktor rights vs split tidak
  bisa dipisahkan dari endpoint ini saja.
- Rasio close/adjclose bar pertama 1,27 (AADI) sampai 2,70 (BMRI); di ekor = 1,0
  untuk semua. GOTO/ASLI adjclose = close sepanjang seri (tanpa dividen/split).

## Kesimpulan untuk P0-A (bukti, bukan rekomendasi final)

1. Endpoint publik ini bisa diakses tanpa kredensial dan memberi histori harian
   panjang **hanya via `period1/period2`**; `range=max&interval=1d` menyesatkan
   (1mo/1wk + bar ekstra ekor).
2. Delisting = 404 + histori hilang (survivorship bias struktural).
3. Suspensi = bar flat volume=0 yang terus diterbitkan, tanpa flag; wajib deteksi
   volume=0 beruntun + `regularMarketTime` beku, dan hati-hati membedakannya dari
   bar libur volume=0 era pra-2020.
4. OHLC/volume/dividend-amount historis sudah adjusted (split+rights+dividen
   tercampur); rights tidak punya event; nominal dividen pecahan tidak bisa
   dipercaya apa adanya.
5. Null langka; volume hilang = 0. Timestamp harian = 09:00 WIB tanggal transaksi.
