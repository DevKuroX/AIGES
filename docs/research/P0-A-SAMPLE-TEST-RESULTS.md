# P0-A — Hasil Uji Sampel Sumber Data IDX (A1–A5)

**Status:** `SAMPLE INSPECTION COMPLETE — P0-A OPEN` (**BELUM PASS**)  
**Tanggal akses & pengujian:** 15 Desember 2026 (WIB)  
**Cakupan dokumen:** Hasil empiris tahap A1 (inspeksi 8 file sampel resmi live BEI + verifikasi silang arsip Wayback A1), A2 (uji 5 kelompok sampel publik Yahoo), A3 (matriks kebutuhan P0-A vs kapabilitas produk BEI & perbandingan kandidat sumber), A4 (pertanyaan tertulis yang wajib dikonfirmasi BEI/TICMI), dan A5 (rekomendasi sementara Kebijakan Data P0-A — `PROPOSED — PENDING REVIEW`).

> **Batas yang mengikat:** Dokumen ini adalah dokumentasi bukti (*evidence*) P0-A, bukan implementasi kode, bukan Data Contract final, dan bukan deklarasi `P0-A PASS`. `received_at` dan `available_at` yang direkam mulai waktu operasional hanya membuktikan ketersediaan sejak perekaman dimulai; keduanya tidak memperbaiki ketidakpastian timestamp historis.

### Label Bukti yang Digunakan

- `VERIFIED` — dibuktikan langsung oleh file sampel atau hasil probe yang diperiksa.
- `PARTIALLY VERIFIED` — hanya sebagian kebutuhan terbukti; terdapat celah material yang teramati.
- `UNVERIFIED` — belum ada bukti empiris yang cukup dari sampel.
- `UNKNOWN` — informasi tidak tersedia pada sampel maupun sumber publik yang diperiksa.
- `EXTERNAL CONFIRMATION REQUIRED` — membutuhkan jawaban tertulis resmi dari penyedia data (BEI / TICMI).

---

## A1. Inspeksi Empiris 8 File Sampel Resmi Live BEI

**Sumber resmi:** halaman produk IDX Data Services (https://www.idx.co.id/en/products/idx-data-services/).  
**Artefak lokal yang diperiksa:** `../../research/p0-a/bei/` (8 file sampel resmi live yang diunduh langsung dari `idx.co.id` melalui browser pengguna pada 15 Desember 2026, serta artefak pembanding Wayback A1 Jun 2025).

### A1.1 Inventaris 8 File Sampel & Verifikasi SHA-256 vs Wayback A1

| # | Nama File | Ukuran | SHA-256 Lengkap | Verifikasi Live vs Wayback A1 (Jun 2025) | Status Bukti |
|---|---|---:|---|---|---|
| 1 | `idx-equity-eod.zip` | 29.934.637 B | `893cdd353947970cceb8a880fc48d626a84a101bd6bec5e754ea8706d92aa01b` | **Identik byte-for-byte** dengan snapshot Wayback A1 (`893cdd35…92aa01b`) | `VERIFIED` |
| 2 | `idx-equity-eod-professional.zip` | 1.296.593 B | `a5685900149adc0365a61ce532646423c37c4be335354081b4864fa60ab8b16b` | **Identik byte-for-byte** dengan snapshot Wayback A1 (`a5685900…8b16b`) | `VERIFIED` |
| 3 | `idx-equity-eod-basic.zip` | 897.437 B | `aa570ccc74874fef121f81fb5d87bd9c92eccfff757e499e671197949f7f0cde` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |
| 4 | `idx-equity-eod-indices.zip` | 92.344 B | `95fe6ce0df488e02c148e17f4eceed84ddda0fdf1229a46b05156035241b7255` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |
| 5 | `idx-equity-eod-indices-weight.zip` | 9.146.739 B | `648f736dddc47c0aef717090caac46d40fd564abd8f98a16021a0ae14632611f` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |
| 6 | `idx-equity-eod-recapitulation.zip` | 75.542 B | `632a86526de15cc4ccb99e7c50d8578ee8ce91ac86f3f54209f861e987a83122` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |
| 7 | `20250206_idx-data-reference-sample_e0x3.txt` | 22.604 B | `69d43c810c859c6b7a9f46fba12713be59cc48408be2576b81bce80a94b870ef` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |
| 8 | `itch-basic-message.zip` | 3.832.256 B | `923becd87eaa7bfe08bf8052bcc72b19911377ab1cda8e36aad98ae341deb112` | Diunduh langsung dari live `idx.co.id` (baru diperiksa) | `VERIFIED` |

> **Temuan kunci A1.1 (`VERIFIED`):** Dua ZIP EoD yang sebelumnya hanya diunduh via Wayback Machine (`idx-equity-eod.zip` dan `idx-equity-eod-professional.zip`) terbukti **identik byte-for-byte** dengan file live `idx.co.id` per 15 Desember 2026. Namun, seluruh 8 sampel hanya memverifikasi **format dan kapabilitas skema produk**, **bukan** kedalaman *historical backfill* berbayar.

### A1.2 Struktur Arsip, Rentang Tanggal, dan Skema Setiap Produk

1. **`idx-equity-eod.zip` (IDX Equity EoD lengkap — 32 file)** (`VERIFIED`)
   - **Rentang waktu:** snapshot 1 hari per komponen (mayoritas `2020-02-17`, sebagian `2020-03-03`, satu file `RI191015.TXT` bertanggal `2019-10-15`).
   - **Isi arsip:** 23 file `.TXT` fixed-width + 9 nested `.zip` (8 `.DBF` + 34 `.xls` `BobotIndeks200217.zip` + trade-level `T1200303.zip` & `T2200303.zip`).
   - **Komponen utama:**
     - Quotation papan (`MB`, `DB`, `SL`, `TN`, `DK`, `SQ`, `ID`, `LQ`, `COM`, `LIQ`, `ET`, `WR`, `RI`): skema fixed-width `No | Code | Name | Remarks | Prev | High | Low | Close | Change | Volume | Value | Freq | Index | Offer | Offer Vol | Bid | Bid Vol` — **tanpa `Open`** pada TXT quotation.
     - **`Stock First Transaction` (`SO200217.zip` → `SO200217.DBF`):** memuat field `STK_CDAT`, `STK_CODE`, `STK_NAME`, **`STK_FIRST`** (harga transaksi pertama / proksi `Open`, 610 record).
     - **`Closing Price` (`CP200217.zip` → `CP200217.DBF`):** `STK_CODE`, `STK_CLOS` (795 record).
     - **`Transaction Share` (`TK200217.zip`):** 795 record (`STK_OPEN` bernilai 0 pada 750/795 record — bukan pengganti andal `SO`).
     - **Top Mover resmi:** `Top Gainers` (`TG200217.TXT`), `Top Loser` (`TL200217.TXT`), `Most Active Stock` (`MA200217.TXT`), `Top Brokers` (`TB200217.TXT`).
     - **Indeks & bobot:** `IX200217.TXT` / `IX200217.zip`, `BobotIndeks200217.zip` (34 `.xls`).
     - **Trade-level (`T1200303.zip` & `T2200303.zip`):** 316.848 record sesi 1; 531.147 kumulatif sesi 1+2 (`TRX_DATE`, `TRX_TIME` HHMMSS tanpa deklarasi timezone, broker, papan `RG`/`NG`/`TN`).
   - **Celah:** **tidak ada `ISIN`**, **tidak ada corporate action**, dan format campuran fixed-width TXT + legacy `.DBF` + `.xls`.

2. **`idx-equity-eod-professional.zip` (52 TXT)** (`VERIFIED`)
   - **Rentang waktu:** 26 hari bursa (`2021-01-04` s.d. `2021-02-08`), masing-masing papan `MB` (Main Board) dan `DB` (Development Board).
   - **Skema:** `Code | Name | Remarks | Prev | High | Low | Close | Change | Volume | Value | Freq | Index | Offer | Offer Vol | Bid | Bid Vol`.
   - **Celah & anomali format:** **tidak ada `Open`**, **tidak ada `ISIN`**, **tidak ada corporate action**. Mulai `2021-01-11`, kolom `Remarks` berubah dari kosong menjadi string kode 30 karakter (menggeser lebar fixed-width; parser wajib menangani dua varian tata letak).

3. **`idx-equity-eod-basic.zip` (26 TXT)** (`VERIFIED`)
   - **Rentang waktu:** 26 hari bursa (`2021-01-04` s.d. `2021-02-08`), file `SQ210104`–`SQ210208` (catatan implementasi: ekstensi campuran `.txt` dan `.TXT`).
   - **Cakupan kode:** 717 kode pada `2021-01-04` naik menjadi 723 kode pada `2021-02-08`.
   - **Skema:** `Code | Name | Remarks | Prev | Close | Change | % | Freq | Volume`.
   - **Celah:** **tidak ada `Open`, `High`, `Low`, `Value`, `Bid/Offer`, `ISIN`, maupun corporate action** — tidak memadai untuk membentuk bar OHLCV. Mengalami anomali pergeseran lebar `Remarks` yang sama per `2021-01-11`.

4. **`idx-equity-eod-indices.zip` (26 TXT)** (`VERIFIED`)
   - **Rentang waktu:** 26 hari bursa (`2021-01-04` s.d. `2021-02-08`), file `IX210104.txt`–`IX210208.txt`.
   - **Skema:** `No. | Index | Previous | Highest | Lowest | Today | Change | Stock | Volume | Value | Freq | Market Cap`. Memuat **`Composite Index` (IHSG)** dan indeks sektoral/tematik.
   - **Celah:** **tidak ada `Open`** untuk IHSG maupun indeks lainnya.

5. **`idx-equity-eod-indices-weight.zip` (26 nested ZIP)** (`VERIFIED`)
   - **Rentang waktu:** 26 hari bursa (`2021-01-04` s.d. `2021-02-08`), `BobotIndeks210104.zip`–`BobotIndeks210208.zip`.
   - **Isi:** masing-masing ZIP berisi **36 file `.xls`** (`COMPOSITE`, `IDX30`, `IDX80`, `LQ45`, `BISNIS-27`, sektoral, dll.) yang memuat konstituen dan bobot harian.
   - **Celah:** format biner legacy `.xls`, bukan CSV/JSON/Parquet.

6. **`idx-equity-eod-recapitulation.zip` (52 TXT)** (`VERIFIED`)
   - **Rentang waktu:** 26 hari bursa (`2021-01-04` s.d. `2021-02-08`), terdiri dari 26 file `RC` (rekapitulasi pasar) + 26 file `IN` (ringkasan transaksi Domestik vs Asing).
   - **Celah:** agregat tingkat pasar; **tidak memuat baris per ticker**.

7. **`20250206_idx-data-reference-sample_e0x3.txt` (IDX Data Reference — 1 push XML `idxnet`)** (`VERIFIED`)
   - **Struktur XML:** root `<mwData>` berisi `<header>` dan `<req>` (`<raw><formData>` + `<evenList>`).
   - **Metadata keterbukaan (`formData/header`):** `formCode=E0X3`, `formName="Keterbukaan Informasi terkait Aksi Korporasi"`, `nomorSurat="B.040-Corpsec-ETT-BEEF-IX-2024"`, `kodeEmiten=BEEF`, `namaEmiten="PT Estika Tata Tiara Tbk."`, `statusEmiten=tercatat`, `publishStatus=1`, **`dataVersion=2`**, **`submitDateTime=2024-09-30T10:15:30`**, tag **`correctionFrom`** tersedia (kosong pada contoh ini), `effectiveDate` kosong pada contoh ini.
   - **Sub-skema corporate action (`formData/body`):** `jenisForm="Saham Bonus"`, `koreksiText`, `e007` (`devidenTunai`, `devidenTunaiInterim`, `devidenSaham`, `sahamBonus`, `hmetd`, `stockSplit`, `reverseStock`, `koreksiText`, `tglEfektif`), `e008` (`konversiUtang`, `obligasiKonversi`, `esopMsop`, `penempatanTerbatas`, `inbreng`), `e025b` (transaksi material), `e006` (`part1`/`periode`/`part2`/`part3`), `e017` (`penggabungan`, `peleburan`, `rasioKonversiList`, `tglRencana`, `tglPerkiraanEfektif`), `E0X1StockSplit`, dan `E0X1ReverseStock`.
   - **Jadwal peristiwa (`evenList`):** `<korpDividen>` + `<calendarList>` (4 entri `<calendar>`) memuat `tglCum=2024-09-25`, `tglExRegulerDanNegosiasi=2024-09-26`, `tglDPS=2024-09-27 15:00:00`, dan tag `tglPembayaran` (kosong di sampel).
   - **Temuan PIT kritis (`VERIFIED`):** untuk sampel `BEEF`, `tglCum` (`2024-09-25`) dan `tglExRegulerDanNegosiasi` (`2024-09-26`) **mendahului `submitDateTime` (`2024-09-30T10:15:30`) selama 4–5 hari** pada `dataVersion=2`. Ini membuktikan secara empiris bahwa revisi/koreksi aksi korporasi dapat masuk **setelah** tanggal cum/ex; Data Contract wajib menyimpan `submitDateTime`, `dataVersion`, dan `correctionFrom` (serta tidak menggunakan `tglEx`/`tglCum` sebagai `available_at` secara otomatis).
   - **Celah:** **tidak ada `ISIN`** di seluruh XML (hanya `kodeEmiten`); produk ini merupakan paket terpisah (*Enterprise Package* pada katalog BEI).

8. **`itch-basic-message.zip` (IDX ITCH Basic — 1 sesi JSON)** (`VERIFIED`)
   - **Isi arsip:** 1 file `ITCH_BASIC_20210306.txt` (156.312.188 B, array JSON berisi **1.015.839 pesan**). *Catatan kalender:* `2021-03-06` adalah hari **Sabtu** (sesi uji/simulasi bursa, bukan hari perdagangan reguler).
   - **Distribusi tipe pesan terverifikasi:** `T` (5.827 timestamp detik), `S` (144 system event), `L` (11) & `M` (1) (tabel fraksi/tick-size harga & lot resmi IDX), `K` (100 partisipan broker), `V` (759 direktori emiten), `F` (130 sektor/industri), **`R` (2.506 Orderbook Directory)**, `J` (18 instrumen lain/obligasi), `Z` (47 direktori indeks), **`H` (2.424 Trading State: `T`=2.412, `V`=12)**, `Q` (657.061 top-of-book `BestBid`/`BestBidSize`/`BestOffer`/`BestOfferSize` dengan nilai sentinel `2147483647` saat sisi book kosong), `P` (346.811 eksekusi trade `ExecutionPrice`, `ExecutedQuantity`, `MatchNumber`, `BuyParticipantId`, `SellParticipantId`, `Printable`).
   - **Temuan identitas `ISIN` (`VERIFIED`):** `Type R` adalah **satu-satunya produk BEI yang diuji yang memuat `ISIN`**, dan **100% record (`2.506/2.506`) memiliki `ISIN` non-kosong** beserta `SecCode`, `Group` (`RG`/`NG`/`TN`), `IssuerId`, `IPOPrice`, `ListedShares`, `TradeableShares`, `SharesPerLot`, `PriceTickSizeTableId`, `DelistingOrMaturityDate`, `DelistingTime`, `Remarks1`, `SectorId`. Contoh pada papan `RG`: `BBCA` (`ID1000109507`), `BBRI` (`ID1000118201`), `BMRI` (`ID1000095003`), `TLKM` (`ID1000129000`), `SRIL` (`ID1000127400`), `SMCB` (`ID1000072309`), `COWL` (`ID1000108707`).
   - **Celah:** feed real-time (bukan backfill historis); tidak memuat corporate action; dan `Type H` tidak memulihkan status suspensi yang sudah berlangsung lintas hari (lihat A1.4).

### A1.3 Perbandingan Kemampuan: EoD Basic vs EoD Professional vs EoD Lengkap

| Kemampuan | `EoD Basic` | `EoD Professional` | `EoD` Lengkap (`idx-equity-eod.zip`) | Status |
|---|---|---|---|---|
| Harga `Close` & `Prev` | Ada | Ada | Ada | `VERIFIED` |
| Harga `High` & `Low` | **Tidak ada** | Ada | Ada | `VERIFIED` |
| Harga `Open` | **Tidak ada** | **Tidak ada** | **Ada** via komponen `SO*.DBF` (`STK_FIRST`) | `VERIFIED` |
| `Bid` / `Offer` (EoD) | **Tidak ada** | Ada | Ada | `VERIFIED` |
| Indeks (`IX`) & Bobot (`BobotIndeks`) | **Tidak ada** (produk terpisah) | **Tidak ada** (produk terpisah) | **Ada** (terbundel) | `VERIFIED` |
| Top Mover (`TG`/`TL`/`MA`) | **Tidak ada** | **Tidak ada** | **Ada** | `VERIFIED` |
| Trade-level (`T1`/`T2`) | **Tidak ada** | **Tidak ada** | **Ada** | `VERIFIED` |
| `ISIN` & Corporate Action | **Tidak ada** | **Tidak ada** | **Tidak ada** | `VERIFIED` |

### A1.4 Hasil Pencocokan 5 Kelompok Uji P0-A pada Sampel BEI

| Kelompok Uji | Bukti Aktual pada 8 Sampel BEI | Status |
|---|---|---|
| **1. Active** (`BBCA`, `TLKM`, `BBRI`, `BMRI`, `SRIL`*, `SMCB`*) | Semua hadir di `SQ` & `MB`/`DB` (2021) serta di `ITCH Type R` dengan `ISIN` lengkap. Harga **raw/unadjusted** (`BBCA` Close 26 hari Jan–Feb 2021 = `33.800`–`36.725` IDR pra-split 1:5). `Open` hanya tersedia di `EoD` lengkap (`SO*.DBF`) atau trade pertama `ITCH Type P`. | `VERIFIED` *(skema)* |
| **2. IPO** | `GOTO` (2022) dan `AADI` (2024) di luar rentang 2021. Namun **6 IPO nyata Jan–Feb 2021** muncul tepat pada hari listing-nya di `SQ` dan `MB`/`DB` tanpa backfill sintetis: `DCII` (`210106`, `Prev=420, Close=525`), `DGNS` (`210115`, `Prev=200`), `BANK` (`210201`, `Prev=103`), `UFOE` (`210201`, `Prev=101`), `WMUU` (`210202`, `Prev=180`), `EDGE` (`210208`, `Prev=7.375`). | `VERIFIED` *(perilaku listing baru 2021)* |
| **3. Delisted** (`SRIL`, `COWL`) | Pada Jan–Mar 2021 keduanya masih tercatat (belum delisted). Selama 26 hari bursa `SQ210104`–`SQ210208` terjadi **0 delisting** (`removed=[]`). Skema `ITCH Type R` memiliki field `DelistingOrMaturityDate`, namun **retensi saham delisted dalam backfill historis berbayar belum terbukti dari sampel**. | `UNVERIFIED` / `EXTERNAL CONFIRMATION REQUIRED` |
| **4. Suspended** (`COWL`; temuan intraday `INPC`) | **Di EoD (`SQ` & `MB/DB`):** `COWL` muncul setiap hari dengan `Prev=50, Close=50, Change=0, Freq=0, Vol=0`, tanpa kolom boolean `Suspended`; kolom `Remarks` berubah dari kosong (`210104`) menjadi `--U-210000000061-----L--------` (`210111`) lalu `--U-2100000000H111---L---Y----` (`210208`). **Di `ITCH`:** perubahan status intraday tertangkap pada `INPC-RG` (`Type H`: `TradingState="T"` → `"V"`, `Reason="N"`, `P=4`, `Q=33`), **tetapi `COWL-RG` yang sudah tersuspensi sebelum sesi tidak mengeluarkan pesan `Type H` sama sekali (`H=[]`, `P=0`, `Q=1`)**. Dengan demikian, **`Type H` tidak cukup untuk memulihkan status suspensi lintas hari** tanpa tabel/pengumuman state suspensi sebelumnya. | `PARTIALLY VERIFIED` |
| **5. Corporate Action** | **Nihil** di seluruh produk EoD harga/indeks (`EoD`, `EoD Prof`, `EoD Basic`, `Indices`, `Weight`, `Recap`). **Terstruktur lengkap** di produk terpisah `IDX Data Reference` (`E0X3` XML: `e007`, `e008`, `e017`, `E0X1StockSplit`, `E0X1ReverseStock`, `korpDividen`, `calendarList`) dengan `submitDateTime`, `dataVersion`, dan `correctionFrom`, namun tanpa `ISIN` dan terbukti dapat direvisi pasca ex-date (`BEEF`, `dataVersion=2`). | `VERIFIED` *(di Data Reference)* / `ABSENT` *(di semua EoD harga)* |

*\*`SRIL` dan `SMCB` berada dalam status aktif/tercatat pada rentang waktu sampel 2021.*

---

## A2. Lima Kelompok Sampel Publik (Yahoo Chart Publik — Pembanding)

Probe tanpa kredensial 15 Des 2026 06:35 WIB, data terakhir 14 Des 2026. Bukti: `../../research/p0-a/yahoo/` (`FINDINGS.md`, skrip probe, summary, raw JSON). Seluruh temuan pada bagian ini berstatus `VERIFIED` sebagai bukti keterbatasan sumber publik gratis.

**Temuan metodologis:** `range=max&interval=1d` diam-diam mengasarkan granularity (ticker lama `1mo`, muda `1wk`) dan menambah bar ekor double-counting. Harian asli hanya via `period1/period2&interval=1d&events=div,split`. Timestamp harian epoch 09:00 WIB, Sen–Jum, monoton; meta `Asia/Jakarta`, `IDR`, tanpa status listing.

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

Perilaku teramati (`VERIFIED`):

- **Delisting:** `SRIL`/`COWL` mengembalikan HTTP 404 (*symbol may be delisted*). Histori dihapus total → *survivorship bias* struktural terbukti.
- **Suspensi `SMCB`:** 447 bar datar 775 dengan volume 0 (31 Jan 2025–14 Des 2026) seolah berdagang; `regularMarketTime` beku 30 Jan 2025; dividen tetap tercatat saat suspensi; tidak ada flag suspensi.
- **Suspensi `ASLI`:** 42 bar berurutan volume=0 di lantai 50, datar pada 392/699 bar (56%).
- **IPO:** bar pertama = `firstTradeDate`; tidak diisi mundur. Untuk ticker lama, `firstTradeDate` hanya awal cakupan Yahoo (`BBCA` 2004, `SMCB` 2002), bukan tanggal IPO sebenarnya.
- **Kalender:** ticker likuid lama memiliki 110–138 bar volume=0 datar terkonsentrasi pra-2020 (hari libur diterbitkan sebagai bar), sedangkan era baru hari libur menjadi gap; semantik kalender berubah antar-era. Null harian ditemukan pada `TLKM` 19 Jun 2019. OHLC inkonsisten ditemukan 4–9 bar pada ticker lama.
- **Corporate action:** split `BBCA` 2:1 (2008) dan 5:1 (13 Okt 2021) tercatat dan OHLC historis sudah diskala; dividen tercatat tetapi banyak nilai pecahan (tampak adjusted, bukan nominal kas); **rights `BBRI` tidak punya event**, penyesuaian tertanam diam-diam di OHLC/volume (close pecahan pada ribuan bar). OHLC/volume/dividen historis Yahoo adalah data adjusted, bukan harga transaksi mentah.

---

## A3. Matriks Kebutuhan P0-A vs Kapabilitas Produk BEI & Perbandingan Sumber

### A3.1 Matriks Kebutuhan P0-A vs Produk BEI

> **Catatan keputusan:** Matriks ini memetakan kemampuan teknis produk BEI berdasarkan sampel aktual. Matriks ini **tidak menyimpulkan bahwa seluruh produk BEI wajib dibeli sekaligus**; kombinasi sumber final harus ditentukan setelah Data Contract, acceptance criteria, dan jawaban resmi BEI/TICMI tersedia.

| Kebutuhan P0-A / Konteks P0 | Status Bukti (BEI) | Produk BEI Terkait | Catatan & Celah Aktual |
|---|---|---|---|
| OHLCV harian raw lengkap (`Open` + `H/L/C/V`) | `PARTIALLY VERIFIED` | `IDX Equity EoD` (`MB`/`DB` + `SO*.DBF`) atau agregasi `ITCH` | `EoD Basic` & `EoD Professional` **tidak memuat `Open`**; `EoD` lengkap baru memuat `Open` lewat `SO*.DBF` (`STK_FIRST`) |
| Identitas permanen (`ISIN`) | `PARTIALLY VERIFIED` | `ITCH Basic` (`Type R`: `2.506/2.506`) | **Tidak ada** di seluruh EoD TXT maupun XML `E0X3` |
| Konteks IHSG & bobot indeks | `VERIFIED` *(tanpa `Open`)* | `EoD Indices` (`IX`) + `EoD Indices Weight` (`BobotIndeks`) | `IX` memuat `Previous/Highest/Lowest/Today/Volume/Value/Freq/Market Cap`, tetapi **tanpa `Open`** |
| Top Mover IDX (konteks P0) | `VERIFIED` | `IDX Equity EoD` (`TG`, `TL`, `MA`) | Tidak tersedia di `EoD Basic` maupun `EoD Professional` |
| Corporate Action terstruktur + versi/revisi | `VERIFIED` *(produk terpisah)* | `IDX Data Reference` (`E0X3` XML) | Lengkap (`e007`/`e008`/`e017`/`E0X1*`, `submitDateTime`, `dataVersion`, `correctionFrom`), tetapi **tidak ada di seluruh produk EoD harga** dan tanpa `ISIN` |
| Status Suspended lintas hari (eksplisit) | `PARTIALLY VERIFIED` | `EoD` (`Remarks`), `ITCH` (`Type H` intraday), `Data Reference` (klaim katalog, belum ada sampel) | EoD tidak punya boolean `Suspended`; `ITCH Type H` tidak memulihkan suspensi yang sudah berlangsung sebelum sesi (`COWL` `H=[]`) |
| Retensi saham delisted dalam historical backfill | `UNVERIFIED` / `EXTERNAL CONFIRMATION REQUIRED` | Historical log / backfill BEI | Tidak ada sampel backfill multi-tahun; `0` delisting dalam 26 hari `SQ` |
| Kedalaman historical backfill & harga/periode | `UNKNOWN` / `EXTERNAL CONFIRMATION REQUIRED` | Historical log BEI | Katalog publik 2027 tidak merinci kedalaman, skema, dan harga backfill |
| Lisensi individu / personal non-korporat | `EXTERNAL CONFIRMATION REQUIRED` | Seluruh produk BEI langsung | Ketentuan umum 2027 berorientasi entitas perusahaan (NIB/akta/deposit 300%); pengecualian/jalur personal belum terkonfirmasi |
| Kalender Ekonomi makro & Berita Metadata (konteks P0) | `UNKNOWN` *(di luar produk sampel BEI)* | Tidak ada pada 8 sampel BEI | Memerlukan sumber eksternal terpisah atau keputusan scope P0 (`PRD.md` Bab 15) |

### A3.2 Ringkasan Perbandingan Kandidat Sumber Data IDX

Ringkasan silang bukti A1/A2 dan [`P0-A-DATA-SOURCE-INVENTORY.md`](P0-A-DATA-SOURCE-INVENTORY.md):

| Dimensi | BEI (8 sampel resmi) | TICMI | Zapi | Api.co.id | Yahoo publik (A2) |
|---|---|---|---|---|---|
| Sampel nyata terinspeksi | `VERIFIED`: 8 file skema (1–26 hari) | `UNVERIFIED`: dokumentasi saja | `PARTIALLY VERIFIED`: contoh publik | `PARTIALLY VERIFIED`: 1 quote publik | `VERIFIED`: uji 10 ticker A2 |
| Kedalaman histori | `UNKNOWN` / `EXTERNAL CONFIRMATION REQUIRED` | `UNVERIFIED` (klaim sejak 1977) | `UNVERIFIED` (klaim sejak 2020) | `UNKNOWN` | `VERIFIED`: panjang untuk aktif |
| Corporate action | `VERIFIED`: terpisah di `Data Reference` (`E0X3`); nihil di EoD harga | `UNVERIFIED` (klaim endpoint lengkap) | `PARTIALLY VERIFIED` (statistik bulanan IDX) | `UNVERIFIED` | `VERIFIED`: div/split ada, rights tidak |
| Survivorship (delisted) | `UNVERIFIED` / `EXTERNAL CONFIRMATION REQUIRED` | `UNKNOWN` / `EXTERNAL CONFIRMATION REQUIRED` | `PARTIALLY VERIFIED` (endpoint delisting, histori harga `UNKNOWN`) | `UNVERIFIED` (tanpa endpoint delisting) | `VERIFIED` gagal (404) |
| Suspensi lintas hari | `PARTIALLY VERIFIED` (`Remarks` EoD; `Type H` intraday saja) | `UNVERIFIED` (klaim disclosure suspensi) | `PARTIALLY VERIFIED` (pengumuman PDF) | `UNKNOWN` (tanpa endpoint) | `VERIFIED` gagal (bar datar menyamarkan) |
| Identitas permanen (`ISIN`) | `VERIFIED` hanya di `ITCH Type R` (`2.506/2.506`) | `UNVERIFIED` (parameter ticker saja) | `PARTIALLY VERIFIED` (`Code` + `identityStatus`) | `UNVERIFIED` (simbol saja) | `VERIFIED` gagal (simbol saja) |
| Point-in-time (PIT) | `PARTIALLY VERIFIED` (`E0X3` punya `submitDateTime`/`dataVersion`; backfill `UNKNOWN`) | `UNKNOWN` / `EXTERNAL CONFIRMATION REQUIRED` | `PARTIALLY VERIFIED` (laporan bulanan terbit belakangan) | `PARTIALLY VERIFIED` (`as_of` live saja) | `VERIFIED` gagal (adjusted retrospektif) |
| Lisensi / akses personal | `EXTERNAL CONFIRMATION REQUIRED` (katalog berorientasi korporat) | `EXTERNAL CONFIRMATION REQUIRED` (B2B / perjanjian) | `PARTIALLY VERIFIED` (wrapper publik; risiko ToS ke pengguna) | `VERIFIED` tidak resmi (via Laboon) | `PARTIALLY VERIFIED` (tidak resmi, tanpa jaminan) |

---

## A4. Pertanyaan Tertulis Wajib untuk BEI dan TICMI (`EXTERNAL CONFIRMATION REQUIRED`)

Sebelum menetapkan pembelian atau menutup gerbang P0-A, poin berikut wajib diajukan secara tertulis kepada **BEI (IDX Data Services)** dan **TICMI (TICMIDATA)**:

1. **Kelayakan lisensi individu / personal non-korporat:** apakah operator personal (riset kuantitatif pribadi, non-redistribusi / Non-Display Kategori 2) dapat menjadi penerima lisensi langsung atau via paket khusus (termasuk persyaratan badan hukum, NIB, dan deposit jaminan 300%)?
2. **Kedalaman, cakupan, dan format *historical backfill*:** berapa tahun histori harian/intraday yang tersedia untuk dibeli secara retrospektif, apakah tersedia `Open` (`SO`) secara konsisten di seluruh tahun, dan dalam format apa (TXT/DBF/CSV/JSON)?
3. **Retensi saham delisted & ticker reuse:** apakah *historical backfill* mencakup seluruh saham yang telah delisted hingga tanggal terakhir perdagangannya (mis. `SRIL`, `COWL`), bagaimana penandaan tanggal delisting, dan bagaimana kebijakan jika kode ticker dipakai ulang?
4. **Identitas permanen (`ISIN`) di data EoD & Corporate Action:** apakah tersedia tabel pemetaan resmi `Code ↔ ISIN ↔ IssuerId` historis yang dapat digabungkan dengan produk EoD dan `Data Reference` (`E0X3`)?
5. **Status suspensi/unsuspensi lintas hari:** apakah tersedia dataset interval suspensi/unsuspensi terstruktur (tanggal mulai–selesai + alasan), atau sampel produk `Data Reference` khusus laporan suspensi untuk melengkapi keterbatasan `EoD Remarks` dan `ITCH Type H`?
6. **Semantik *point-in-time* (PIT) & koreksi historis:** apakah arsip historis menyimpan `submitDateTime`, `dataVersion`, dan `correctionFrom` seperti yang teramati di sampel `E0X3`, serta apakah harga historis bersifat *raw/unadjusted* murni tanpa penimpaan diam-diam?
7. **Struktur biaya, periode tagihan, dan hak retensi data pasca-kontrak:** apakah tarif katalog 2027 merupakan tarif bulanan/tahunan (sebelum/sesudah pajak), bagaimana biaya *one-time historical backfill*, apakah tersedia paket riset/non-display terpisah tanpa membeli seluruh produk sekaligus, serta bagaimana hak penyimpanan dan penggunaan *Data Tersimpan* untuk riset internal apabila langganan dihentikan?

---

## A5. Rekomendasi Sementara Kebijakan Data P0-A (`PROPOSED — PENDING REVIEW`)

**Status kebijakan:** `PROPOSED — PENDING REVIEW` *(bukan keputusan final, dan belum memenuhi seluruh acceptance criteria P0-A)*.

Sambil menunggu jawaban tertulis BEI/TICMI dan penetapan kontrak data final, arah kebijakan yang direkomendasikan memisahkan tegas **dua jalur data** agar tidak mencampur kualitas bukti yang berbeda:

### Jalur 1 — Historical Research Dataset (Eksplorasi Awal)

- **Tujuan:** memungkinkan eksperimen baseline awal tanpa menghentikan seluruh pekerjaan riset secara permanen, selama sumber dan keterbatasannya terdokumentasi eksplisit.
- **Label wajib:** `reconstructed historical data`.
- **Batas klaim keras:**
  - **Tidak boleh** diklaim sebagai *genuine historical point-in-time (PIT)*.
  - **Tidak boleh** diklaim *survivorship-complete* tanpa bukti empiris pada emiten delisted.
  - Seluruh hasil eksperimen di atas jalur ini hanya boleh diperlakukan sebagai **hasil eksploratif**, bukan dasar `Statistical PASS` atau promosi ke P1/P2.

### Jalur 2 — Forward Data Recorder (Perekaman Aktual Berjalan)

- **Tujuan:** mengumpulkan data pasar aktual secara disiplin sejak waktu operasional recorder dimulai.
- **Kewajiban kontrak:**
  - Menyimpan `received_at` dan `available_at` sesuai definisi kontrak data.
  - Bersifat *append-only* sesuai kebutuhan integritas bukti dan keputusan arsitektur yang berlaku (gap dicatat eksplisit, tidak diisi data sintetis).
- **Batas klaim keras:**
  - **Tidak boleh** mengklaim memiliki informasi historis atau ketersediaan *point-in-time* untuk periode sebelum recorder mulai berjalan.

> **Kontra-argumen & risiko yang diakui:** pemisahan dua jalur ini mempercepat awal eksperimen, tetapi **tidak menghilangkan** bias survivorship dan keterbatasan PIT pada data historis. Kebijakan ini **tidak** mengubah status P0-A menjadi `PASS`; gerbang P0-A tetap terbuka hingga kelayakan sumber data legal, jawaban BEI/TICMI, Data Contract v0.1, dan uji integritas P0-A terpenuhi.

---

## Ringkasan Status Akhir P0-A

- **Status P0-A:** `SAMPLE INSPECTION COMPLETE — P0-A OPEN` (**BELUM PASS**).
- **Sudah terverifikasi:** format, skema, hash, dan batas kemampuan 8 produk sampel resmi live BEI + bukti keterbatasan sumber publik Yahoo (A2).
- **Belum terverifikasi / masih terbuka:** kedalaman *historical backfill*, retensi delisted historis, kelayakan lisensi individu dan biaya akhir (BEI/TICMI), sumber konteks P0 (Kalender Ekonomi & Berita Metadata), persetujuan kebijakan data dua-jalur, serta penyusunan Data Contract Minimum v0.1.

**Sumber & artefak bukti:** `../../research/p0-a/bei/` (8 sampel live BEI + artefak pembanding Wayback A1), `../../research/p0-a/yahoo/` (probe 10 ticker 15 Des 2026), dan [`P0-A-DATA-SOURCE-INVENTORY.md`](P0-A-DATA-SOURCE-INVENTORY.md).
