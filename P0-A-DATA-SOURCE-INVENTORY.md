# P0-A — Inventarisasi Kandidat Sumber Data IDX

**Status: P0-A BELUM PASS.** Dokumen ini adalah tahap pertama P0-A: inventarisasi kandidat sumber data IDX dan bukti kemampuan aktualnya dari sumber publik resmi/dokumentasi/sampel publik, untuk menentukan kandidat yang layak diuji. Tidak ada sumber yang dinyatakan lolos/PASS di dokumen ini, karena belum ada sampel data nyata dari kandidat berlisensi yang diperiksa.

Tanggal: 15 Desember 2026 (WIB). Metode: read-only, hanya sumber publik; tanpa coding proyek, tanpa API key/kredensial, tanpa mengubah PRD v0.4, architecture.md, design.md, Reference Harvest Matrix, atau gap analysis.

## 1. Kriteria yang mengikat

P0-A tidak memilih provider hanya berdasarkan kelengkapan histori. Kriteria penentu adalah **point-in-time**: apakah sumber mampu menyediakan informasi sebagaimana tersedia pada saat keputusan dibuat. Jika timestamp ketersediaan historis tidak bisa diverifikasi, itu dicatat sebagai keterbatasan, bukan diasumsikan aman. Timestamp `as_of` pada respons API hari ini tidak membuktikan kapan data historis pertama kali tersedia di masa lalu.

Semantik timestamp yang dinilai untuk setiap kandidat:

| Timestamp | Makna |
|---|---|
| `event_time` | Waktu kejadian di pasar |
| `source_published_at` | Waktu sumber mempublikasikan informasi |
| `received_at` | Waktu AIGES menerima informasi |
| `available_at` | Waktu informasi boleh digunakan Research Engine |
| `valid_from` / `valid_to` | Periode berlakunya informasi |
| `decision_time` | Waktu keputusan dibuat (selalu dicatat AIGES sendiri) |

Pemisahan bukti di seluruh dokumen: **fakta terverifikasi** (tertulis/teramati di sumber publik, ber-URL), **klaim sumber** (pernyataan penyedia, belum diverifikasi independen), **inferensi** (penilaian analitis), **unknown**.

## 2. Ringkasan keputusan tahap pertama

1. **Tidak ada kandidat yang terbukti point-in-time dari bukti publik.** Semua kandidat punya celah timestamp ketersediaan historis. Ini temuan utama, bukan kegagalan inventarisasi: artinya `received_at`/`available_at`/`decision_time` wajib dicatat sendiri oleh Data Recorder sejak hari pertama perekaman, dan data historis apa pun harus diperlakukan sebagai rekonstruksi dengan keterbatasan tertulis.
2. **BEI langsung** adalah otoritas sumber terkuat dengan katalog, harga, dan ketentuan 2027 terpublikasi resmi, tetapi tidak ada tier personal/individu: seluruh jalur mensyaratkan entitas perusahaan, perjanjian lisensi, dan deposit jaminan 300%.
3. **TICMI** adalah kandidat resmi paling lengkap cakupannya (anak SRO, Pusat Referensi Pasar Modal), tetapi dokumentasi publik tidak memuat skema respons, contoh data, harga API, maupun bukti point-in-time/survivorship. Gerbang berikutnya adalah pertanyaan tertulis + permintaan sampel, bukan komitmen biaya.
4. **Zapi** paling dapat diaudit di antara pihak ketiga untuk EoD/aksi korporasi/survivorship karena menunjuk sumber statistik IDX dan punya kontrak kelengkapan eksplisit, tetapi tampaknya scraper/wrapper situs publik IDX, bukan redistributor berlisensi; terms mengalihkan risiko ToS sumber asli ke pengguna.
5. **Api.co.id** relevan untuk intraday/orderbook, tetapi secara eksplisit menyatakan bukan feed resmi BEI (via Laboon), tidak menjamin data, dan tidak punya endpoint delisting/suspensi — risiko survivorship tinggi.
6. **Yahoo Finance** terbukti bisa diambil sekarang tanpa kunci, tetapi gagal sebagai basis bukti point-in-time yang berdiri sendiri pada tiga titik teramati: ticker delisting hilang (SRIL → 404), saham suspensi diberi bar datar seolah berdagang (SMCB), indeks tertinggal dari sahamnya (^JKSE). Perannya: pembanding harga prototipe, bukan fondasi.
7. **Halaman publik IDX/KSEI** adalah jangkar kebenaran peristiwa dan identitas (pengumuman pencatatan, suspensi, delisting, jadwal aksi korporasi bertanggal), bukan dataset harga historis bulk point-in-time.

Peringkat kandidat layak uji berikutnya ada di Bab 9. Status akhir: **P0-A belum PASS**; yang selesai adalah inventarisasi dan penentuan kandidat uji.

## 3. BEI langsung (IDX Data Services)

Sumber resmi: halaman Layanan Data BEI https://www.idx.co.id/en/products/idx-data-services/ ; katalog & harga 2027 https://www.idx.co.id/media/zmopzq1r/idx-data-services-catalogue-pricelist-2027_compressed.pdf ; Ketentuan Umum Penggunaan Lisensi v1.1 efektif 1 Januari 2027 https://www.idx.id/media/0j2ap3ru/idx-data-general-terms-of-use-1-januari-2027.pdf ; katalog 2025 pembanding https://www.idx.id/media/2r3pgvji/idx-catalogue-pricelist-2025-updated_rev.pdf

### Fakta terverifikasi

- **Penyesuaian 2027 terverifikasi:** halaman resmi memuat bagian penyesuaian katalog produk, biaya lisensi, dan ketentuan umum yang berlaku efektif **1 Januari 2027**, dengan dua dokumen unduhan (katalog+harga, ketentuan umum v1.1 menggantikan v0.3 tahun 2024). Ketentuan umum dapat diubah sepihak oleh IDX dan berlaku 90 hari sejak versi baru diunggah.
- **Produk:** distribusi system-to-system real-time, delayed (definisi resmi: lewat 10 menit), end-of-day, dan log/historical log. Equity EoD (orderbook summary, broker statistics, index constituent, index summary, recapitulation, trading summary by investor, public trade detail) lokal Rp11.000.000; EoD Professional (orderbook summary; katalog 2025 merinci Previous/High/Low/Close/Change/Volume/Value/Frequency/Best Bid/Offer) Rp6.000.000; EoD Indices Weight Rp4.000.000; EoD Indices Rp3.000.000; EoD Recapitulation Rp1.400.000. EoD Basic yang ada di katalog 2025 tidak muncul di tabel katalog 2027.
- **Real-time/delayed:** IDX ITCH (termasuk Suspended/Unsuspended Stocks, market by price 10 level) dan produk indirect Equity Real Time/Delayed (Summary, Stock Price, Indices, orderbook/depth). Stock Data memuat Stock Code, Listed Shares, IPO Price, Weight.
- **Data Reference:** laporan keuangan, aksi korporasi, laporan rutin, keterbukaan material, laporan suspensi/unsuspensi untuk >900 perusahaan tercatat; Enterprise Package Rp20.000.000 lokal; bersifat as-is dari laporan emiten.
- **Non-Display License:** Kategori 1 algorithmic trading; **Kategori 2 mencakup quantitative analysis** (real-time/delayed/EoD, output tidak boleh didistribusikan; catatan katalog: delayed/EoD Kategori 2 gratis bila bersumber indirect dari redistributor resmi); Kategori 3 pembuatan indeks; Kategori 4 persetujuan khusus. Pemegang lisensi Display otomatis berhak Non-Display Kategori 1–2.
- **Akses berorientasi perusahaan:** pengajuan via portal data.idx.co.id, registrasi perusahaan, dokumen perusahaan lokal (anggaran dasar, akta direksi, NIB, SKDP), Perjanjian Lisensi, simpanan jaminan 300% dari biaya langganan produk termahal, free trial 1 bulan untuk langganan baru, tagihan kuartalan, jangka waktu pertama 1 tahun kalender, hak audit IDX.
- **Hak data:** non-eksklusif, terbatas, tidak dapat dialihkan; boleh menyimpan ke Data Tersimpan, tetapi penggunaan setelah perjanjian berakhir wajib persetujuan tertulis IDX. Ada bab "Data Tidak Dijamin".
- **Sampel publik:** tautan Sample Data ZIP per produk tersedia tanpa kredensial, mis. EoD https://www.idx.co.id/media/8422/idx-equity-eod.zip dan EoD Professional https://www.idx.co.id/media/9655/idx-equity-eod-professional.zip — isi/skema kolom ZIP **belum diperiksa** dalam inventarisasi ini dan harus diperiksa langsung sebelum kesimpulan skema apa pun.

### Klaim sumber

Data "real-time, reliable, accurate, exclusive, langsung dari sumbernya"; layanan mencakup historical log data, tetapi katalog 2027 tidak mencantumkan produk log/historis tersendiri beserta harga dan kedalaman histori.

### Inferensi

Tidak ada tier personal/individu. Jalur terdekat secara struktur untuk riset kuantitatif adalah EoD Professional + EoD Indices/Weight + Data Reference dengan hak Non-Display Kategori 2, semuanya atas nama entitas. Rezim 2027 menaikkan harga jalur EoD termurah yang memuat OHLCV.

### Unknown

Kedalaman histori/backfill dan harganya; skema field persis (termasuk Open price pada seri EoD, adjusted close/faktor aksi korporasi, status delisting); identitas permanen instrumen dan kebijakan reuse ticker; semantik timestamp dan jaminan point-in-time/survivorship (konstituen/emiten delisted historis, penandaan koreksi); apakah individu dapat menjadi penerima lisensi; periode biaya katalog 2027 (per bulan?) dan pajak; hak Data Tersimpan pasca-berakhir untuk backtest; SLA dan waktu rilis EoD.

## 4. TICMI / TICMIDATA

Sumber: dokumentasi API publik https://doc-api.ticmidata.co.id ; pusat bantuan https://www.ticmidata.co.id/pusat-bantuan ; syarat & ketentuan https://www.ticmidata.co.id/term-conditions ; status kelembagaan via siaran pers IDX https://www.idx.co.id/id/berita/siaran-pers/2080

### Fakta terverifikasi

- Dokumentasi publik tanpa login memuat 10 kategori: Financial Statements, Financial Data & Ratios, Key Statistics, Company Profile, Corporate Action, Trading Data, News, Other Disclosures, Mutual Funds, Bonds. Semua endpoint GET JSON, base `https://api.ticmidata.co.id/direct/v1/...`. **Kredensial diterbitkan berdasarkan perjanjian kerja sama.**
- Trading data: saham harian/mingguan/bulanan, indeks, bobot konstituen indeks per rentang tanggal, top gainer/broker, beta, seasonality, investor summary, broker summary, dan **intraday 5 menit yang diperbarui akhir hari** (bukan streaming). Data harian umumnya diperbarui akhir hari.
- Corporate action satu endpoint dengan tipe IPO, dividen, bonus, stock split & reverse, rights, warrant, RUPS, public expose; disclosure mencakup insider activity (sumber IDX & KSEI), UMA, suspension & unsuspension, announcement, shareholders history; profil emiten, kepemilikan, UBO; laporan keuangan mengikuti taksonomi IDX plus PDF asli.
- Parameter emiten adalah ticker (`secCode`); endpoint profil tanpa parameter tanggal/as_of. Tanggal format YYYY-MM-DD; tidak ada jam/timezone terdokumentasi.
- Model akses: Direct API dan Pay Per Use; batas data/masa akses/frekuensi mengikuti paket; unduhan subscription dibatasi 5 tahun terakhir (batas ini tertulis untuk unduhan, tidak dinyatakan untuk API). S&K publik: lisensi terbatas hanya untuk kepentingan pribadi bukan komersial, dilarang redistribusi kecuali diatur perjanjian kerja sama. **Harga API tidak ditemukan di halaman publik.**
- Kelembagaan: TICMI anak perusahaan SRO (IDX, KPEI/IDClear, KSEI) pemegang amanat Pusat Referensi Pasar Modal; S&K menyatakan data berasal dari sumber primer regulator tanpa perubahan.

### Klaim sumber

Data pasar modal tercatat sejak 1977; transmisi "real-time" API-to-API (berlawanan arah dengan dokumentasi endpoint yang menyatakan pembaruan akhir hari — kemungkinan produk lain, belum jelas); 9.000+ institusi menarik data via API.

### Inferensi

Cakupan terdokumentasi paling lengkap di antara kandidat lokal dan asal kelembagaan terkuat, tetapi modelnya B2B berbasis perjanjian. Identitas hanya ticker; skema respons, contoh JSON, paginasi, dan kebijakan versioning tidak publik, sehingga kontrak data tidak bisa dikunci dari dokumentasi.

### Unknown (material)

Skema respons per endpoint; kedalaman histori per dataset via API; harga dan apakah individu bisa menjadi pihak perjanjian; hak simpan/database turunan dan nasib data pasca-kontrak; **point-in-time per record** (tanggal/jam publikasi sumber, waktu tersedia, kebijakan restatement — klaim "updated same day" adalah latensi proses, bukan bukti yang bisa diaudit); survivorship emiten delisting dan `secCode=All` historis; identitas permanen/ISIN dan perubahan ticker; raw vs adjusted price dan representasi suspensi; semantik tipe corporate action berakhiran `1` dan field tanggalnya.

Sampel publik yang bisa diperiksa sekarang: hanya dokumentasi. Tidak ada contoh respons, sandbox, atau trial — kualitas data aktual belum bisa diperiksa tanpa kerja sama.

## 5. Zapi

Sumber: https://zapi.ink/api/finance/idx/stock-history ; https://zapi.ink/api/finance/idx/corporate-actions ; https://zapi.ink/api/finance/idx/delistings ; https://zapi.ink/api/finance/idx/suspension ; https://zapi.ink/pricing ; https://zapi.ink/terms

### Fakta terverifikasi dari halaman publik

- `stock-history`: riwayat harian satu saham "sampai 2020" — OHLC, volume, value, frequency, bid/offer, listedShares, arus asing; parameter rentang atau `length` maks 2000 hari bursa; sampel publik memuat field lengkap dengan `provider:"idx"`.
- `corporate-actions`: menggabungkan enam laporan statistik bulanan IDX (dividend, rights, additional-listing, delisting, new-listing, stock-split) plus buyback/acquisition opt-in; maks 12 bulan per panggilan; kontrak kelengkapan eksplisit `completeForQuery`, `coverageStart/End`, `sourceDataset`, `sourcePeriod`, `sourceUrl`, `unpublishedMonths`, `unverifiedMonths`; sampel dividen memuat cum/ex/record/payment date. `announcementDate` hanya pada baris bulan berjalan.
- Identitas: `identityStatus` verified/historical (delisted tetapi dikenal ledger IDX)/unknown/unverified. Endpoint delistings per bulan dengan listing/last trading/delisting date dan sourceUrl statistik IDX. Endpoint suspension adalah riwayat pengumuman (tanggal, judul, tipe, lampiran PDF IDX), bukan interval suspensi terstruktur.
- Asal yang dinyatakan: statistik dan endpoint publik idx.co.id, termasuk raw passthrough. Biaya: Free 600 Zap/bulan (endpoint IDX 5 Zap/panggilan, ±120 panggilan), berbayar mulai Rp49.000/bulan. Terms: lisensi terbatas, dilarang mirroring/reselling, kepatuhan ToS sumber asli tanggung jawab pengguna, **tidak menjamin akurasi/kelengkapan**, data tersimpan wajib dihapus bila diminta saat terminasi.

### Klaim sumber

Histori "sampai 2020" (sampel publik hanya 2026; tidak ada sampel baris 2020 atau pernyataan cakupan saham delisted/suspensi); "every corporate action" yang oleh kontraknya sendiri terbatas pada laporan statistik bulanan IDX — dan karena laporan bulanan terbit setelah bulan berjalan, memakai ex/record date sebagai waktu ketersediaan menimbulkan look-ahead.

### Inferensi

Arsitekturnya tampak scraper/wrapper situs publik IDX, bukan redistributor berlisensi BEI; tidak ditemukan bukti lisensi BEI. Untuk riset EoD/aksi korporasi/survivorship ia paling dapat diaudit di antara pihak ketiga, tetapi rantai lisensinya lemah untuk fondasi jangka panjang.

### Unknown

Adjusted vs raw; representasi hari suspensi/no-trade; apakah stock-history bekerja untuk kode delisted; field rights lengkap; pasangan suspensi–unsuspensi; revisi data historis dan versioning; hak retensi data turunan.

## 6. Api.co.id

Sumber: https://api.co.id/api-saham-indonesia/ ; https://docs.api.co.id/products/idx-market-data/ ; https://api.co.id/pricing/

### Fakta terverifikasi dari halaman publik

- **Pernyataan eksplisit bukan feed resmi:** produk berlabel "Unofficial"; data disalurkan dari pihak ketiga laboon.id, bukan data resmi BEI; tidak berafiliasi dengan BEI; ketersediaan/kelengkapan/ketepatan mengikuti penyedia dan **tidak dijamin**; untuk keputusan transaksi/pelaporan rujuk data resmi BEI/broker.
- Cakupan 37 endpoint: quote, intraday, daily/weekly/monthly, running trade, orderbook, order queue, trade flow 1 menit, foreign/broker flow, movers, calendar, news, insider, corporate actions per emiten, fundamental, instruments. Setiap respons membawa `meta.as_of` dan `stale_seconds`.
- Biaya kumulatif: Free 500 hit/bulan termasuk Daily; Starter Rp149.000 (quote, intraday, corporate actions); Trader Rp399.000 (seluruh endpoint termasuk orderbook); Business Rp999.000; Enterprise mulai Rp2,5 juta dengan opsi data dump.

### Klaim sumber

Daily "cocok untuk backtest rentang panjang" tanpa tahun awal histori yang dinyatakan dan tanpa sampel baris Daily/Intraday/Orderbook/Corporate-Actions publik (satu-satunya sampel JSON adalah quote). Kesegaran intraday tidak dinyatakan real-time atau delayed berapa menit.

### Inferensi

Rantai pasok minimal dua lapis BEI → (tidak diketahui) → Laboon → Api.co.id; asal data Laboon dan rantai lisensinya tidak dinyatakan. Universe instruments adalah instrumen yang bisa diperdagangkan saat ini dan tidak ada endpoint delisting/suspensi — risiko survivorship bias tinggi. `as_of` membantu kesegaran live, bukan point-in-time historis.

### Unknown

Kedalaman histori Daily/intraday dan retensi orderbook historis; field OHLCV dan corporate actions persis; adjusted vs raw; lisensi retensi/redistribusi data saham; identitas permanen dan perubahan ticker; kebijakan koreksi.

## 7. Pembanding publik: Yahoo Finance dan halaman resmi IDX/KSEI

### Fakta terverifikasi (uji empiris 15 Desember 2026, endpoint chart publik tanpa kunci)

| Simbol | Hasil teramati | Makna point-in-time |
|---|---|---|
| BBCA.JK | 239 bar harian bersih, terakhir 2026-12-14 | Saham aktif likuid terambil |
| AADI.JK | 239 bar; histori mulai IPO Des 2024 | Tidak diisi mundur |
| GOTO.JK | 1 bar null; bar mingguan pertama bertanggal 2022-04-10, pencatatan 11 Apr 2022 | Timestamp bar = label periode, bukan sesi |
| ^JKSE | 5 bar null; bar terakhir 2026-12-11, tertinggal dari BBCA | Ketersediaan indeks dan saham tidak sinkron |
| SMCB.JK | 239 bar datar persis 775, volume tidak tersedia, selama suspensi sejak 31 Jan 2025 | Suspensi disamarkan sebagai perdagangan normal |
| SRIL.JK | HTTP 404 setelah delisting efektif 10 Nov 2026 | Survivorship bias terbukti, bukan teori |

Halaman resmi IDX publik: ringkasan saham per tanggal (baris tanpa transaksi tampil tertinggi/terendah 0, penutupan harga lama, volume 0) https://www.idx.co.id/id/data-pasar/ringkasan-perdagangan/ringkasan-saham ; arsip pengumuman PDF sebagai sumber primer peristiwa; kalender libur bursa https://www.idx.co.id/id/berita/jadwal-libur-bursa . KSEI adalah jangkar jadwal hak aksi korporasi (cum/ex/recording/distribusi) dan identitas efek, bukan sumber harga: https://web.ksei.co.id/faqs

### Klaim sumber dan inferensi

Yahoo tidak punya API publik resmi terdokumentasi; pembacaan pihak ketiga atas ToS-nya melarang pengumpulan otomatis dan penggunaan komersial. Semantik adjustment untuk .JK tidak terverifikasi dan sumber sekunder saling bertentangan; adjclose bersifat back-adjusted sehingga memakainya untuk simulasi tanggal lampau adalah look-ahead halus; rights issue/HMETD tidak termasuk events yang disebut tersedia, padahal penurunan ex-right bersifat mekanis. Identitas Yahoo hanya simbol tanpa ISIN, padahal kode bisa berubah (saham MVS GOTO menjadi GOTOM mulai 13 Nov 2024). Kesimpulan: Yahoo pembanding prototipe; IDX/KSEI jangkar peristiwa/identitas; celah tersisa adalah data EoD berlisensi atau perekaman snapshot sendiri sejak sekarang.

## 8. Penilaian per dimensi

| Dimensi | BEI langsung | TICMI | Zapi | Api.co.id | Yahoo/IDX-KSEI publik |
|---|---|---|---|---|---|
| Cakupan | EoD, indeks, konstituen, Data Reference, ITCH | Terlengkap terdokumentasi | EoD, aksi korporasi statistik, delisting, pengumuman suspensi | Intraday/orderbook/flow kuat; delisting/suspensi tidak ada | OHLCV per ticker; peristiwa resmi bertanggal |
| Kedalaman histori | Unknown (backfill tidak dipublikasikan) | Klaim sejak 1977, belum terverifikasi per dataset | Klaim sejak 2020, maks 2000 hari/panggilan | Tidak dinyatakan | Sejak IPO untuk yang masih tercatat; delisted hilang |
| Identitas permanen | Unknown, hanya Stock Code | Hanya ticker | Code + identityStatus | Hanya symbol | Simbol; ISIN ada di dokumen IDX |
| Point-in-time | Tidak ada bukti publik | Tidak terbukti dari publik | Tanggal efektif baik; laporan bulanan terbit belakangan | as_of live saja | Gagal teramati (suspensi/delisting/indeks) |
| Survivorship | Tidak dinyatakan | Tidak dinyatakan | Relatif terkuat (delistings, historical) | Lemah | Terbukti bias |
| Lisensi/asal | Primer, jelas, berorientasi perusahaan | PRPM/SRO, restriktif, via perjanjian | Wrapper publik IDX, risiko ToS ke pengguna | Eksplisit tidak resmi via Laboon | Abu-abu (Yahoo); baca publik ≠ lisensi sistematis |
| Biaya/akses | Jutaan/bulan + deposit 300%, entitas perusahaan | Harga tidak publik, kerja sama | Free terbatas; mulai Rp49 rb | Free terbatas; mulai Rp149 rb | Gratis tanpa kunci (Yahoo) |
| Sampel publik sekarang | ZIP sampel resmi (isi belum diperiksa) | Hanya dokumentasi | Contoh respons lengkap per endpoint | Satu sampel quote | Data nyata terambil hari ini |

Semantik timestamp: **tidak ada kandidat yang menyediakan rantai point-in-time lengkap**. Zapi terbaik untuk tanggal efektif aksi korporasi, Api.co.id untuk kesegaran live, BEI/TICMI belum membuktikan apa pun dari publik. `received_at`, `available_at`, dan `decision_time` wajib dibangun dan dicatat AIGES sendiri.

## 9. Rancangan uji empiris lima kelompok kasus

Ticker contoh konkret (fakta pendukung ber-URL di catatan riset; contoh dapat diganti setara):

| Kelompok | Contoh | Alasan uji |
|---|---|---|
| Aktif histori panjang | BBCA (tercatat 2000, split 1:5 2021, dividen rutin), TLKM (listing 1995) | Kedalaman histori dan akumulasi adjustment |
| IPO | GOTO (tercatat 11 Apr 2022; kode MVS berubah GOTOM 13 Nov 2024), AADI (perdana 5 Des 2024, pengumuman memuat ISIN) | Awal ketersediaan data dan identitas |
| Delisting | SRIL dan COWL (delisting efektif 10 Nov 2026; COWL suspensi sejak 2020) | Survivorship: seri masih ada atau hilang |
| Suspensi | SMCB (suspensi reguler/tunai sejak 31 Jan 2025), ASLI (suspensi sejak 30 Jul 2025) | Representasi hari tanpa perdagangan |
| Split/rights/dividen | BBCA split 1:5 perdagangan nominal baru 13 Okt 2021; BBRI rights cum 7 Sep 2021 ex 8 Sep 2021 harga pelaksanaan Rp3.400; BMRI dividen interim cum 5 Jan 2026 ex 6 Jan 2026 bayar 14 Jan 2026 | Adjustment, penurunan mekanis ex-right, semantik ex vs payment date |

Checklist pemeriksaan per sampel, untuk kandidat mana pun:

- Kelengkapan OHLCV dan konsistensi kalender perdagangan (hari hilang, bar null, hari suspensi/no-trade).
- Identitas permanen instrumen (ISIN/ID), riwayat perubahan kode/nama, ticker reuse.
- Histori corporate action dan perubahan jumlah saham tercatat, termasuk faktor penyesuaian dan raw vs adjusted.
- Enam semantik timestamp: `event_time`, `source_published_at`, `received_at`, `available_at`, `valid_from/to`, `decision_time` — mana yang disediakan sumber, mana yang harus dicatat sendiri, mana yang tidak bisa diverifikasi.
- Asal data, rantai lisensi, batas penggunaan personal/riset, hak simpan dan data turunan, kemampuan mengulang pengambilan persis (reproducibility, snapshot/hash/versioning, kebijakan koreksi).

Yang bisa diuji sekarang dari sampel publik: Yahoo (sudah teramati sebagian di Bab 7), contoh respons Zapi, sampel quote Api.co.id, dokumentasi TICMI, dan isi ZIP sampel BEI (belum diperiksa — langkah berikutnya yang paling murah). Yang menunggu sampel/kontrak provider: skema dan data aktual BEI berlisensi, seluruh data TICMI, histori penuh Zapi/Api.co.id di luar sampel.

## 10. Peringkat kandidat layak uji dan pertanyaan persis

Peringkat layak uji berikutnya (bukan peringkat adopsi):

1. **BEI langsung** — periksa isi ZIP sampel publik sekarang; ajukan pertanyaan tertulis. Otoritas tertinggi, hambatan terbesar adalah entitas/biaya.
2. **TICMI** — kandidat resmi paling lengkap; gerbangnya pertanyaan tertulis + skema/sampel sebelum komitmen apa pun.
3. **Zapi** — uji sampel publik dan, bila perlu, tier gratis untuk lima kelompok kasus; perlakukan sebagai pembanding yang dapat diaudit, bukan fondasi lisensi.
4. **Yahoo + IDX/KSEI publik** — pembanding prototipe dan jangkar peristiwa; sudah terbukti tidak cukup sendiri.
5. **Api.co.id** — hanya bila kebutuhan intraday/orderbook terbukti perlu di P0; rantai asal tidak resmi dan survivorship lemah membuatnya bukan fondasi riset historis.

Pertanyaan persis yang harus diajukan (tanpa meminta/mengirim kredensial):

**Ke BEI (idxdata@idx.co.id):** periode dan pajak biaya katalog 2027; nasib EoD Basic 2027; ketersediaan, kedalaman, dan harga data historis/backfill EoD, indeks, konstituen, Data Reference; skema field persis termasuk Open, adjusted/faktor aksi korporasi, status suspensi/delisting, tanggal listing/delisting; identitas permanen dan kebijakan perubahan kode; timestamp publikasi disclosure, penandaan koreksi, retensi emiten/konstituen delisted historis; apakah individu/usaha perorangan dapat menjadi penerima lisensi dan kategori Non-Display yang tepat untuk riset personal tanpa distribusi output; hak Data Tersimpan untuk backtest setelah berakhir; SLA, waktu rilis EoD, mekanisme koreksi.

**Ke TICMI:** skema respons lengkap dan contoh JSON per endpoint; kedalaman histori per dataset via API dan apakah batas unduhan 5 tahun berlaku untuk API; harga Direct API/Pay Per Use untuk riset personal dan apakah individu bisa pihak perjanjian; hak simpan lokal, database turunan, nasib data pasca-kontrak; field publikasi sumber dan waktu tersedia per record, kebijakan restatement, apakah query historis mengembalikan nilai sebagaimana diketahui saat itu; survivorship delisting, perubahan ticker, ISIN/ID permanen; raw vs adjusted dan representasi suspensi; semantik tipe berakhiran `1` dan field tanggal corporate action; latensi aktual dan definisi real-time vs EOD; format bucket/bulk.

**Ke Zapi:** bukti baris 2020 untuk saham aktif, delisted, dan suspensi; adjusted atau raw; field rights lengkap; hak retensi data turunan; status lisensi terhadap ToS IDX/BEI; ID permanen, ganti ticker, koreksi/restatement, versioning.

## 11. Status akhir

Inventarisasi tahap pertama selesai. Kandidat layak uji sudah ditentukan dan pertanyaan penentunya tertulis. **P0-A belum PASS**: belum ada sampel data nyata dari kandidat berlisensi yang diperiksa, belum ada sumber yang membuktikan point-in-time, dan belum ada keputusan provider. Langkah berikutnya yang menentukan, berurutan: periksa isi ZIP sampel BEI, kirim pertanyaan tertulis ke BEI dan TICMI, uji lima kelompok kasus pada sampel publik yang tersedia — lalu nilai ulang dengan bukti sampel, bukan dokumentasi.
