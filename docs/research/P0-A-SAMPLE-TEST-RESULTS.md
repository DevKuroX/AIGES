# P0-A — Hasil Uji Sampel Sumber Data IDX (A1–A4)

**Status: P0-A BELUM PASS.** Tanggal akses/pengujian: 15 Desember 2026 (WIB). Dokumen ini hasil tahap A1 (ZIP sampel BEI), A2 (lima kelompok sampel publik), A3 (perbandingan sumber), A4 (kesimpulan). Tanpa coding proyek, tanpa kredensial/API key, tanpa mengubah PRD v0.4, architecture.md, design.md, matriks, gap analysis, atau inventaris P0-A.

Batas yang mengikat: `received_at` dan `available_at` yang direkam mulai sekarang hanya membuktikan ketersediaan sejak perekaman dimulai; keduanya tidak memperbaiki ketidakpastian timestamp historis.

## A1. ZIP sampel resmi BEI

Sumber resmi tercatat di inventaris: https://www.idx.co.id/media/8422/idx-equity-eod.zip dan https://www.idx.co.id/media/9655/idx-equity-eod-professional.zip (halaman layanan: https://www.idx.co.id/en/products/idx-data-services/).

**Cara perolehan (keterbatasan bukti):** unduhan langsung dari VM ke kedua URL resmi ditolak Cloudflare HTTP 403. File diperiksa berasal dari snapshot Wayback Machine 20 Juni 2025 atas URL resmi yang persis sama. Isi di bawah adalah sampel resmi sebagaimana terarsip Juni 2025; **tidak terbukti identik dengan file live 15 Desember 2026**. Konfirmasi file live memerlukan unduhan lewat browser pengguna.

| File | Ukuran | SHA-256 (awal–akhir) |
|---|---|---|
| idx-equity-eod.zip | 29.934.637 B | 893cdd35…92aa01b |
| idx-equity-eod-professional.zip | 1.296.593 B | a5685900…8b16b |

Bukti kerja: `../../research/p0-a/bei/` (ZIP, ekstraksi, inventory.py, inventory-summary.txt, inventory.json).

### Kesimpulan A1

**ZIP adalah contoh format, bukan histori bermakna.** EoD biasa = snapshot satu hari per jenis file (mayoritas 17 Feb 2020, sebagian 3 Mar 2020, satu file 15 Okt 2019). Professional = 26 hari bursa (4 Jan–8 Feb 2021). Tidak ada deret waktu yang cukup untuk backtest/validasi sinyal; nilainya membuktikan format/skema produk berbayar BEI.

### IDX Equity EoD — 32 file

23 TXT fixed-width + 9 ZIP bersarang (8 DBF + 34 XLS bobot indeks). Skema quotation dominan: `No | Code | Name | Remarks | Prev | High | Low | Close | Change | Volume | Value | Freq | Index | Offer | Offer Vol | Bid | Bid Vol` — **tanpa Open** pada quotation TXT.

- Quotation 17 Feb 2020: DK/SQ 683 kode saham, IDX30 30, LQ45 45, SMC-COM 358, SMC-LIQ 52, ET 44, WR 68, RI 3 (15 Okt 2019).
- Quotation 3 Mar 2020: SL/TN 795 kode (semua efek scripless), MB 335, DB 347.
- Lainnya: BA kepemilikan asing 685, FI 160, IX 34 indeks, MA/TG/TL/TB 20, TM 725, RC/IN agregat.
- DBF: CP closing price 795; TK transaction share 795 (`STK_OPEN` nol pada 750/795); SO first transaction 610 (proksi open); FI foreign 729; IX indeks 34; TM agregat.
- BobotIndeks: 34 XLS, skema `Code | Name | Shares for Index | Last Price | Market Capitalization | Weight (%)`, 17 Feb 2020.
- T1/T2 trade-level 3 Mar 2020: 316.848 record sesi 1; 531.147 kumulatif sesi 1+2; 20 field termasuk `TRX_DATE`, `TRX_TIME` HHMMSS, broker, tipe RG/NG/TN. Inilah isi terbesar ZIP.

### IDX Equity EoD Professional — 52 TXT

Main Board + Development Board, masing-masing 26 hari bursa 4 Jan–8 Feb 2021, 710–716 kode/hari, union 716. Skema sama tanpa Open. Anomali format: kolom Remarks kosong 4–8 Jan 2021 lalu terisi kode panjang mulai 11 Jan 2021 sehingga lebar kolom berubah; parser fixed-width wajib menangani dua varian.

### Temuan lintas file

- **Corporate action: tidak ada.** Tidak ada file/field dividen, split, bonus, ex/cum date, faktor penyesuaian. Harga mentah tak teradjust.
- **Identitas:** hanya Code + Name + papan. **Tidak ada ISIN.** Remarks kode opak tanpa legenda dalam sampel.
- **Timestamp:** TXT hanya tanggal; DBF tanggal YYYYMMDD; satu-satunya jam `TRX_TIME` di T1/T2, timezone tidak dinyatakan (WIB asumsi belum terverifikasi dari sampel).
- Konsistensi internal antarfile se-tanggal cocok (mis. AALI close 11.200 di empat file 17 Feb 2020).

## A2. Lima kelompok sampel publik (Yahoo chart publik)

Probe tanpa kredensial 15 Des 2026 06:35 WIB, data terakhir 14 Des 2026. Bukti: `../../research/p0-a/yahoo/` (FINDINGS.md, skrip probe, summary, raw JSON).

**Temuan metodologis:** `range=max&interval=1d` diam-diam mengasarkan granularity (ticker lama 1mo, muda 1wk) dan menambah bar ekor double-counting. Harian asli hanya via `period1/period2&interval=1d&events=div,split`. Timestamp harian epoch 09:00 WIB, Sen–Jum, monoton; meta Asia/Jakarta, IDR, tanpa status listing.

| Ticker | Kelompok | HTTP | Bar harian | Rentang | Null close | Vol=0 | Div/Split |
|---|---|---:|---:|---|---:|---:|---|
| BBCA | aktif/split | 200 | 5.551 | 2004-06-08–2026-12-14 | 0 | 119 | 48/2 |
| TLKM | aktif | 200 | 5.471 | 2004-09-28–2026-12-14 | 1 | 110 | 29/1 |
| GOTO | IPO | 200 | 1.120 | 2022-04-11–2026-12-14 | 0 | 3 | 0/0 |
| AADI | IPO | 200 | 481 | 2024-12-05–2026-12-14 | 0 | 0 | 3/0 |
| SRIL | delisting | 404 | — | — | — | — | — |
| COWL | delisting | 404 | — | — | — | — | — |
| SMCB | suspensi | 200 | 6.183 | 2002-01-04–2026-12-14 | 0 | 623 | 17/0 |
| ASLI | suspensi | 200 | 699 | 2024-01-05–2026-12-14 | 0 | 71 | 0/0 |
| BBRI | rights | 200 | 5.702 | 2003-11-10–2026-12-14 | 0 | 135 | 29/2 |
| BMRI | dividen | 200 | 5.787 | 2003-07-14–2026-12-14 | 0 | 138 | 29/2 |

Perilaku teramati:

- **Delisting:** SRIL/COWL 404, body menyatakan symbol may be delisted. Histori dihapus total → survivorship bias struktural terbukti.
- **Suspensi SMCB:** 447 bar flat 775 volume 0 (31 Jan 2025–14 Des 2026) seolah berdagang; regularMarketTime beku 30 Jan 2025; dividen tetap tercatat saat suspensi; tidak ada flag suspensi.
- **Suspensi ASLI:** run volume=0 42 bar di lantai 50, flat 392/699 bar (56%).
- **IPO:** bar pertama = firstTradeDate; tidak diisi mundur. Untuk ticker lama firstTradeDate hanya awal cakupan Yahoo (BBCA 2004, SMCB 2002), bukan tanggal IPO sebenarnya.
- **Kalender:** ticker likuid lama 110–138 bar volume=0 flat terkonsentrasi pra-2020 (libur diterbitkan sebagai bar), era baru libur menjadi gap; semantik kalender berubah antar-era. Null harian hanya TLKM 19 Jun 2019. OHLC inkonsisten 4–9 bar di ticker lama.
- **Corporate action:** split BBCA 2:1 (2008) dan 5:1 (13 Okt 2021) tercatat dan OHLC historis sudah diskala; dividen tercatat tetapi banyak amount pecahan (tampak adjusted, bukan nominal kas); **rights BBRI tidak punya event**, penyesuaian tertanam diam-diam di OHLC/volume (close pecahan ribuan bar). OHLC/volume/dividen historis Yahoo adalah data adjusted, bukan harga transaksi mentah.

## A3. Perbandingan sumber

Berdasarkan bukti A1/A2 + inventaris. F=fakta terverifikasi, K=klaim sumber, I=inferensi, U=unknown.

| Dimensi | BEI sampel/produk | TICMI | Zapi | Api.co.id | Yahoo+IDX/KSEI publik |
|---|---|---|---|---|---|
| Bukti sampel nyata | F: skema EoD/Prof terbukti; histori sampel maks 26 hari | U: hanya dokumentasi | K/F: contoh respons publik | K: satu sampel quote | F: data nyata teruji A2 |
| Histori | U: backfill tidak dipublikasikan | K: sejak 1977 | K: sejak 2020 | U | F: panjang untuk yang masih tercatat |
| Corporate action | F: tidak ada di sampel EoD | K: endpoint lengkap | F/K: kontrak kelengkapan statistik bulanan | K: per emiten | F: div/split ada, rights tidak |
| Survivorship | U | U | Relatif terkuat (delistings) | Lemah | F: gagal (404 delisting) |
| Suspensi | F: ITCH memuat status; sampel EoD tanpa flag jelas | K: disclosure suspensi | Pengumuman, bukan interval | Tidak ada endpoint | F: bar flat menyamarkan |
| Identitas permanen | F: Code saja di sampel, tanpa ISIN | Ticker saja | Code+identityStatus | Symbol saja | Simbol saja; ISIN di dokumen IDX |
| Point-in-time | U: tidak terbukti | U | Tanggal efektif baik; laporan bulanan belakangan | as_of live saja | F: gagal teramati |
| Lisensi/akses | Primer; entitas perusahaan, deposit 300% | PRPM/SRO; perjanjian, harga tidak publik | Wrapper publik; risiko ToS ke pengguna | Eksplisit tidak resmi via Laboon | Abu-abu; IDX/KSEI jangkar peristiwa |

Inferensi: tidak ada kandidat yang terbukti point-in-time. BEI membuktikan skema resmi tetapi bukan histori; Yahoo membuktikan histori panjang tetapi adjusted dan bias survivorship; Zapi paling dapat diaudit untuk peristiwa; TICMI berpotensi terkuat tetapi belum ada sampel; Api.co.id bukan fondasi historis.

## A4. Kesimpulan P0-A

**P0-A BELUM PASS.** Bukti pengujian sampel publik dan sampel format BEI tersedia, tetapi belum ada sampel data nyata dari kandidat berlisensi, belum ada sumber terbukti point-in-time, dan file ZIP live BEI belum terkonfirmasi identik dengan arsip yang diperiksa.

- **Layak diuji lanjut:** BEI langsung (pertanyaan tertulis + konfirmasi file live + skema/backfill/hak individu), TICMI (skema respons, contoh JSON, harga, point-in-time, survivorship), Zapi (tier gratis/sampel lima kelompok, adjusted vs raw, lisensi).
- **Belum layak sebagai fondasi:** Yahoo (pembanding prototipe saja; adjusted, survivorship, suspensi tersamar), Api.co.id (tidak resmi, survivorship lemah) kecuali kebutuhan intraday terbukti.
- **Ditolak sebagai fondasi bukti:** tidak ada yang ditolak permanen pada tahap ini; yang ditolak adalah klaim point-in-time dari semua kandidat berdasarkan bukti publik saat ini.

Yang masih kurang untuk PASS: jawaban tertulis BEI/TICMI, sampel data berlisensi nyata lima kelompok kasus, bukti identitas permanen dan survivorship, semantik timestamp ketersediaan historis atau keterbatasan tertulis yang diterima, keputusan lisensi/biaya/entitas, dan perekaman received_at/available_at sendiri sejak Data Recorder berjalan.

Sumber: URL BEI/TICMI/Zapi/Api.co.id pada inventaris P0-A; Yahoo chart publik diakses 15 Des 2026; bukti mentah di `../../research/p0-a/bei/` dan `../../research/p0-a/yahoo/`.
