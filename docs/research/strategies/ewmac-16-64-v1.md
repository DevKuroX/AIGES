# Spesifikasi strategi: EWMAC 16/64 harian, versi 1

| Atribut | Nilai |
|---|---|
| ID dan versi | `ewmac-16-64`, `v1` |
| Tanggal | 28 Desember 2026 |
| Task | B-01 (batch [`P0B-04`](../../roadmap/batches/P0B-04-b01-strategy-spec.md)) |
| Dasar keputusan | `K-48`, `K-49`, `K-50`, `K-51`, `K-54`, dan `K-55` ([`ROADMAP.md`](../../roadmap/ROADMAP.md)); `PRD` v0.23; teks lengkap K-48 di [catatan S1–S9](../../dev-notes/2026-12-27-s1-s9-opsi-strategi.md) Bagian E; usulan audit A1–A13 di [`P0B-04-audit.md`](../../reports/P0B-04-audit.md) |
| Menggantikan | [`ewmac-16-64-proposal.md`](ewmac-16-64-proposal.md) sebagai acuan aturan. Asal angka, estimasi sampel, dan skripnya tetap di sana |
| Histori harga | Tidak dibuka dan tidak dipakai untuk memilih parameter |
| Status | **R1–R4 `PASS`** (28 Des 2026, `K-52`; [audit](../../reports/P0B-04-audit.md) Bab 11). **Belum boleh dikoding** sampai syarat lain di batch [`P0B-06`](../../roadmap/batches/P0B-06-b02-strategy-impl.md) terpenuhi. Latency 0 bukan konfigurasi sah untuk order produksi (`K-52`). `P0B-04-A14` s.d. `-A17` dibawa ke P0B-06, P0C-01, dan P0C-02 |

**Batas dokumen ini.** Yang dikunci adalah hipotesis dan cara mengujinya. Dokumen ini tidak menyatakan EWMAC punya edge, bukan Statistical PASS, dan bukan izin live trading. Perubahan aturan sesudah pra-registrasi (B-11) adalah versi dan trial baru.

## 1. Arti status

| Status | Arti |
|---|---|
| `LOCKED` | Ada keputusan owner atau requirement yang menyatakannya. `LOCKED` tidak berarti terbukti |
| `UNVERIFIED` | Asumsi atau estimasi yang belum punya bukti cukup |

## 2. Hipotesis

- **Yang diuji:** arah tren harian forex major cenderung bertahan cukup lama, sehingga posisi searah EMA(16) − EMA(64) punya hasil rata-rata positif **sesudah semua biaya**.
- **Hipotesis nol:** hasil rata-rata sesudah biaya nol atau negatif, atau tidak lebih baik dari benchmark acak dan tanpa trading (`SP-03`).
- `INCONCLUSIVE` adalah hasil yang sah (K-48 S8). Parameter tidak diubah dan strategi tidak ditambah untuk mengejar PASS.

## 3. Unsur wajib `FR-RESEARCH-05`

| Unsur | Isi | Rincian |
|---|---|---|
| Kondisi pembentukan | Arah forecast berganti | L-07, L-10, L-11 |
| Konfirmasi | Bar harian sudah selesai dan bar terakhir layak pakai. Tidak ada konfirmasi tambahan | L-04, L-09, P-04 |
| Invalidasi | SL kena, arah berganti, atau order hangus | L-12, L-14, L-16 |
| Parameter | Semua nilai di Bab 4 dan 5 | Bab 4, Bab 5 |
| Kondisi tidak berlaku | Data kurang atau cacat, kalender tidak mencakup instrumen, kalender tidak mencakup timeout (`K-54` D-1), biaya melewati batas atau tidak diketahui | Bab 4.4, Bab 6, P-07 |
| Horizon | Exit saat arah berganti, paling lama 250 hari bursa | L-12, L-17 |
| Data | H1 bid/ask, kalender venue, model biaya | L-02, L-03, L-18 |

## 4. Aturan yang dikunci

### 4.1 Data dan ruang lingkup

| ID | Aturan | Nilai | Dasar |
|---|---|---|---|
| L-01 | Instrumen | EURUSD, GBPUSD, USDJPY, AUDUSD, USDCAD, USDCHF, NZDUSD | `OD-01` |
| L-02 | Sumber histori | Bar H1 bid/ask Exness, mulai 2019-03-25 | `OD-01` |
| L-03 | Bar harian | Dibentuk dari H1, batas 00:00 UTC, jam Minggu masuk Senin | K-26 |
| L-04 | Larangan look-ahead | Keputusan hanya memakai data yang tersedia pada waktu keputusan. Versi harga mengikuti K-27 | `FR-RESEARCH-04`, K-27 |
| L-05 | Harga hitungan | Mid per bar H1: rata-rata bid dan ask untuk close, high, dan low. Close harian = mid-close H1 terakhir; high harian = mid-high H1 tertinggi; low harian = mid-low H1 terendah. Bila ada jam H1 yang hanya punya satu sisi, bar harian itu tidak layak (P-03) | K-48 S2; K-50 (`P0B-04-A3`) |

### 4.2 Sinyal dan arah

| ID | Aturan | Nilai | Dasar |
|---|---|---|---|
| L-06 | EMA | EMA(16) dan EMA(64) dari close harian. α = 2 / (N + 1); nilai awal = close pertama | K-48 S2 |
| L-07 | Forecast | (EMA16 − EMA64) ÷ volatilitas harian × 4,1, dibatasi ±20. Volatilitas = EWMA 32 hari. Ini skala teknis, bukan probabilitas menang atau ukuran posisi | K-48 S2, S6b |
| L-08 | Pemanasan | 300 bar harian sebelum sinyal pertama. Entry pertama menunggu pergantian arah pertama | K-48 S2 |
| L-09 | Waktu keputusan | 00:00 UTC hari bursa berikutnya sesudah bar selesai, menurut kalender venue. Bar Jumat diputuskan Senin 00:00 UTC. Sinyal dan event exit terbit dengan timestamp itu | K-48 S2 |
| L-10 | Penentuan arah | Positif = long, negatif = short. Di bawah ambang, arah sebelumnya dipertahankan; tanpa arah sebelumnya, tidak entry. Ambang `0,000001` diterapkan pada **forecast ternormalisasi (L-07)**, bukan selisih EMA mentah. Ambang ini epsilon, bukan filter kekuatan tren | K-48 S2 klarifikasi 2, S6c |

Batas ±20 tidak memengaruhi arah. Besar posisi tidak mengikuti kekuatan forecast.

### 4.3 Entry dan exit

| ID | Aturan | Nilai | Dasar |
|---|---|---|---|
| L-11 | Entry | Saat arah berganti, satu kali per pergantian (P-06) | K-48 S2 |
| L-12 | Exit | Saat arah berganti, event exit diterbitkan pada waktu sinyal (Bab 6 langkah 5). Arah baru dinilai per akun pada waktu penilaian akun, yaitu sesudah penutupan terkonfirmasi posisi lama bila akun memegangnya (SL dan timeout juga penutupan terkonfirmasi); exposure dan floating loss posisi lama tetap dihitung sampai penutupan terkonfirmasi (Bab 6) | K-48 S2 (direvisi `K-51 A8`); `FR-RESEARCH-22`, `FR-RISK-16`, `SAKSI-C12` |
| L-13 | Take profit | Tidak ada. Jenis exit = `signal_reversal` | K-48 S2; `FR-RISK-15` |
| L-14 | Stop loss | Mid sinyal − 4 × ATR (long) atau + 4 × ATR (short). Ditetapkan saat sinyal terbit dan tidak digeser | K-48 S2; `FR-RISK-06`; `K-51 A8` |
| L-15 | Sesudah kena SL | Tidak masuk lagi sampai arah berganti | K-48 S2 |
| L-16 | Batas harga entry | Long: harga **beli maksimum** = mid sinyal + 0,25 × ATR. Short: harga **jual minimum** = mid sinyal − 0,25 × ATR. Ditetapkan saat sinyal terbit dan tidak dihitung ulang. Berlaku maksimal 24 jam inklusif sejak waktu sinyal (`SAKSI-C02`); aktif sejak waktu order aktif sampai expiry atau sampai pembatalan berlaku (Bab 5.1, Bab 6). Tidak terisi = hangus. Harga tepat di batas belum mengisi (`SAKSI-C02`). Urutan quote bertimestamp sama mengikuti Bab 6 | K-48 S2 klarifikasi 1; K-50 (`P0B-04-A4`); `K-51 A8/A10/T2`; `SAKSI-C01`/`C02` (`P0B-04-A7`) |
| L-17 | Timeout | 250 hari bursa sejak waktu sinyal. Timeout tanpa latency, event exit sesudah latency (`SAKSI-C09`, `SAKSI-C11`). Bila event exit dan timeout berlaku pada quote yang sama, event exit yang dicatat (`SAKSI-C09`) | K-48 S2; `SAKSI-C09`, `SAKSI-C11` (`P0B-04-A7`, `P0B-04-A13`) |
| L-18 | ATR | 20 hari, sampai bar terakhir yang selesai. TR = max(high, close kemarin) − min(low, close kemarin). ATR baru = ATR lama + (TR − ATR lama) / 20; nilai awal = rata-rata 20 TR pertama | K-48 S2 |
| L-19 | Besar posisi | Risk Engine. SL tidak digeser supaya muat | `FR-RISK-02`, `FR-RISK-06` |
| L-20 | Order dan fill | Limit aktif sejak waktu order aktif sampai expiry atau sampai pembatalan berlaku (status `CANCELLED` terpisah dari expired), latency inklusif, SL dulu bila ambigu, exit sinyal sebagai event, pembatalan `LOCKOUT` (Bab 5.1), dan urutan portofolio (`SAKSI-C12`, Bab 6). Kohor Primary Signal Quality menilai sinyal sendiri-sendiri (`waktu penilaian akun = waktu sinyal`); penundaan A8 hanya berlaku di kohor portofolio (`FR-SAKSI-05`) | `SAKSI-C01` s.d. `C04`, `C09`, `C11`, `C12`; `FR-SAKSI-05`; `K-51` |

**Arti L-16.** Order boleh langsung terisi bila quote saat aktif masih di dalam batas. Ini bukan strategi menunggu pullback. Yang dilarang hanya membeli lebih mahal, atau menjual lebih murah, dari batas itu.

"Mid sinyal" adalah mid quote sinyal valid terakhir yang dipakai pada waktu sinyal (`P-04`), bukan penutupan bar. Nilai itu dipakai untuk `L-14`, `L-16`, `P-09`, dan slippage di Bab 5.2, dan tidak dihitung ulang pada waktu penilaian akun (`K-51 A8`).

### 4.4 Batas biaya, pengganti net RR (`OD-21`)

Dihitung Risk Engine **sebelum entry**, dalam satuan harga. Sinyal sendiri tidak membawa asumsi biaya (`FR-RESEARCH-07`).

```text
biaya = spread + slippage masuk + slippage keluar + komisi masuk + komisi keluar + swap harapan
diterima bila biaya / ATR <= 0,2
```

| ID | Aturan | Nilai | Dasar | Bukti |
|---|---|---|---|---|
| L-21 | Batas | Total biaya ≤ 0,2 × ATR, termasuk swap | K-48 S3 | `UNVERIFIED`: bergantung pada Sharpe 0,24 dan lama posisi sekitar 70 malam |
| L-22 | Biaya tidak diketahui | Komponen mana pun yang tidak diketahui membuat trade ditolak | K-48 S3 | — |
| L-23 | Spread | Ask − bid pada waktu penilaian akun, dihitung satu kali untuk masuk dan keluar. Dari quote akun yang dinilai (batas umur ≤ 1 jam dan `quote_fallback` mengikuti `P-04` serta Bab 5.2) | K-48 S3 (`P0B-04-A6`); direvisi `K-51 A8/A11/A12/T1` | — |
| L-24 | Slippage | Per sisi, dari model biaya berversi. Tetap dihitung untuk limit entry sebagai cadangan khusus gerbang ini | K-48 S3 | Angka 0,5 bps `UNVERIFIED` (`OD-03`) |
| L-25 | Komisi | Per lot per sisi, diubah ke satuan harga | K-48 S3 | — |
| L-26 | Swap harapan | Tarif sisi yang dibayar × 70 malam (sudah termasuk malam tiga kali lipat). Swap yang diterima dihitung nol. Satuannya wajib terbukti (P-10). Berjalan maju: kondisi instrumen akun pada waktu penilaian akun; histori: L-28 | K-48 S3, K-49 (`P0B-04-A6`); direvisi `K-51 A8` | 70 malam dan satuan swap API `UNVERIFIED` |
| L-27 | Konfigurasi swap | Swap penuh = konfigurasi utama. Swap nol = konfigurasi dan trial terpisah. Kesimpulan tidak boleh memilih yang lebih menguntungkan | K-48 S4; `FR-RESEARCH-23` | Akun swap-free `UNVERIFIED` |
| L-28 | Swap histori | Model belum dikunci. Diputuskan, dibekukan, dan dibandingkan dengan snapshot swap broker di P0B-05 sebelum histori dibuka. Tanpa model itu, trade histori pada konfigurasi swap penuh ditolak | K-48 S5 | — |

Trade yang ditolak batas ini tetap `SIGNAL_CANDIDATE` dengan `RiskDecision` `REJECT` (`FR-RESEARCH-09`).

### 4.5 Tempatnya di Research Engine

| ID | Aturan | Nilai | Dasar |
|---|---|---|---|
| L-29 | Keluarga sinyal | `trend_following` | K-48 S6a |
| L-30 | Regime | Pengali ukuran = 1. Bukan filter entry dan bukan pengubah posisi | K-48 S6d |
| L-31 | ABSTAIN | Tidak menutup posisi yang sudah terbuka. Exit hanya karena arah berganti, SL, atau timeout | K-48 S6e |
| L-32 | Discovery | Tidak dipakai strategi ini; instrumennya tetap (L-01). Spesifikasi Discovery dikerjakan di P0B-08 | K-48 S7 |

Alasan ABSTAIN: `ABSTAIN_NO_SETUP` bila arah tidak berganti; `ABSTAIN_INSUFFICIENT_DATA` bila bar kurang dari 300, venue berada dalam `WARM_UP` (`FR-EVENT-09`, `K-51 A9`), kalender tidak mencakup timeout (`P-07`, `K-54` D-1), atau data tidak layak (`P-01`, `P-03`, `P-04`, `P-08`; untuk `P-04`, `P-08`, `WARM_UP`, dan kalender arah tersimpan tidak berubah, tidak ada event exit, posisi terbuka tidak ditutup, dan pergantian diproses pada keputusan layak berikutnya).

**Istilah `LOCKOUT` (`K-51`).** `LOCKOUT` hanya berarti `EventDecision` di PRD (`FR-EVENT-03`) dan tidak menghapus `ResearchSignal` (`FR-RESEARCH-09`). Larangan masuk ulang per `reversal_id` disebut "satu kesempatan per pergantian" (`P-06`), bukan lockout. Aturan `LOCKOUT` untuk order bot (dan pengecualian order manual `FR-BOT-29`) ada di Bab 5.1 dan Bab 6.

## 5. Perincian yang dikunci lewat K-49, K-50, dan K-51

K-48 tidak menyebut sepuluh hal ini. Owner memutuskannya 28 Des 2026; P-06 dan P-10 disetujui dengan revisi (`K-49`). Penjelasan `P0B-04-A1` s.d. `-A5` ditambahkan lewat `K-50`, lalu `P0B-04-A8` s.d. `-A12`, `T1`, dan `T2` lewat `K-51` (28 Des 2026). Tidak satu pun dipilih dari histori harga.

| ID | Hal | Aturan | Status |
|---|---|---|---|
| P-01 | Rumus volatilitas di L-07 | Akar dari EWMA kuadrat selisih close harian dalam satuan harga; α = 2/33; tanpa dikurangi rata-rata; nilai awal = kuadrat selisih pertama. Volatilitas nol = data tidak layak | `LOCKED` |
| P-02 | TR pertama | Dihitung dari bar kedua, karena bar pertama tidak punya close sebelumnya | `LOCKED` |
| P-03 | Bar yang dipakai | Hanya bar harian yang `FRESH` di sisi bid **dan** ask, serta tidak memiliki jam H1 dengan satu sisi saja (L-05, `K-50`), masuk hitungan EMA, volatilitas, ATR, dan pemanasan. 300 berarti 300 bar layak, bukan 300 hari kalender. "Kemarin" berarti bar layak sebelumnya | `LOCKED` |
| P-04 | Kelayakan keputusan dan `quote_fallback` | Bar hari bursa sebelumnya ada dan `FRESH`, venue tidak dalam `WARM_UP` (`FR-EVENT-09`, `K-51 A9`), dan tersedia quote sinyal valid (`bid > 0`, `ask > 0`, `bid < ask`; bid dan ask dari timestamp sama) berumur ≤ 1 jam (`waktu rujukan − waktu quote`). Bila quote terbaru tidak valid (mis. `bid ≥ ask`, `SAKSI-C14`), quote itu disaring dan dipakai quote valid sebelumnya berumur ≤ 1 jam dengan mencatat `quote_fallback` dan umur quote (jangan memakai label `STALE`; itu nilai `DataQuality`). Pada data bar, sumber quote hanya bar H1 selesai berlabel `FRESH` atau `GAP` yang punya close bid dan ask pada timestamp sama (`waktu quote = akhir bar`). Tanpa quote valid dalam 1 jam (atau bar sebelumnya tidak layak / `WARM_UP`): `ABSTAIN_INSUFFICIENT_DATA` — arah tersimpan tidak berubah, tidak ada event exit, posisi tidak ditutup, dan pergantian diproses pada keputusan layak berikutnya. Aturan `quote_fallback`, batas umur 1 jam, dan larangan label `STALE` yang sama berlaku untuk **quote akun** dan **kurs konversi**, dihitung dari **waktu penilaian akun** (`K-51 A8/A11/A12/T1`; gagal tertutup = `REJECT` akun itu saja) | `LOCKED` (`K-50`, direvisi `K-51 A9/A11/A12/T1`) |
| P-05 | Arah awal dan tepat di ambang | Arah mulai dicatat pada bar layak ke-300. Arah pertama hanya keadaan awal, bukan pergantian, jadi tidak entry. \|forecast\| ≥ 0,000001 menentukan arah; di bawahnya arah bertahan | `LOCKED` |
| P-06 | Satu kesempatan per pergantian | Lihat Bab 5.1 | `LOCKED` (revisi owner; `K-51`) |
| P-07 | Saat timeout jatuh | Hari keputusan (waktu sinyal) = hari ke-0. Timeout pada 00:00 UTC hari bursa ke-250 sesudahnya, memakai versi kalender yang dibekukan pada waktu sinyal. Kalender itu harus mencakup seluruh rentang sampai hari ke-250. Bila tidak, tanggal timeout tidak dikarang dan hasilnya `ABSTAIN_INSUFFICIENT_DATA` (`K-54` D-1) | `LOCKED` (`K-54`) |
| P-08 | Pembulatan ke tick | Batas entry dan SL: long ke bawah, short ke atas. Tick berasal dari metadata instrumen yang valid. Tick diperiksa di langkah 2. Tick tidak valid diperlakukan seperti P-04: arah tersimpan tidak berubah, tidak ada event exit, dan pergantian diproses pada keputusan layak berikutnya (`K-50`) | `LOCKED` |
| P-09 | Batas lain dari entry zone (`SAKSI-C02`) | Mid sinyal. Hanya memengaruhi label, bukan harga atau syarat fill | `LOCKED` |
| P-10 | Satuan biaya | Lihat Bab 5.2 | `LOCKED` (revisi owner; `K-50`, `K-51`) |

### 5.1 P-06: satu kesempatan per pergantian, siklus hidup order, dan `LOCKOUT`

- **`reversal_id`** menandai satu pergantian arah. Isinya: strategi dan versinya, instrumen, waktu sinyal, dan arah baru. Input yang sama selalu menghasilkan `reversal_id` yang sama.
- **Tingkat riset:** satu `reversal_id` menghasilkan tepat satu `ResearchSignal`, dan tidak diterbitkan ulang.
- **Tingkat akun:** larangan masuk lagi berlaku per akun dengan kunci strategi, instrumen, dan `reversal_id`. Kesempatan akun itu habis bila: Risk Engine menolak (`REJECT`/`HALT`), `LOCKOUT` berlaku pada waktu sinyal/penilaian/aktivasi atau membatalkan order yang menunggu, penutupan posisi lama belum terkonfirmasi sampai 24 jam sejak waktu sinyal, `waktu order aktif > expiry`, order hangus sesudah 24 jam, atau posisi sudah ditutup SL atau timeout.
- **Antar-akun terpisah:** `RiskDecision` atau kegagalan quote akun (`P-04`, `K-51 A12`) pada akun A tidak menghapus, mengubah, atau memblokir `ResearchSignal`, dan tidak memengaruhi akun B.
- **Siklus hidup order dan `LOCKOUT` (`FR-EVENT-03`, `K-51 A10/T2`):** dipisahkan dari larangan masuk ulang di atas. Masa berlaku order tetap maksimal 24 jam inklusif sejak waktu sinyal (`L-16`), dan pergantian arah berikutnya membatalkan order lama yang belum terisi (Bab 6 langkah 5).
  - `LOCKOUT` aktif pada waktu sinyal → tidak ada order untuk akun mana pun, termasuk akun yang baru dinilai sesudah `LOCKOUT` selesai; event exit tetap jalan.
  - `LOCKOUT` diperiksa pada waktu penilaian akun, lalu diperiksa lagi sebelum order dikirim atau diaktifkan. Bila `LOCKOUT` muncul sesudah penilaian akun sampai sebelum atau tepat waktu order aktif, order tidak diteruskan.
  - `LOCKOUT` aktif saat order masih menunggu (sebelum terisi) → order dibatalkan dan akun itu tidak mencoba lagi untuk `reversal_id` itu. Di SAKSI (`T2`), pembatalan berlaku inklusif mulai `waktu LOCKOUT + latency` (seperti event exit `SAKSI-C11`): quote sebelum waktu itu masih bisa mengisi order; quote tepat atau sesudahnya membatalkan. Permintaan batal tidak ditarik walau `LOCKOUT` cepat selesai.
  - Pembatalan adalah event tersendiri yang dapat diaudit dengan status `CANCELLED` (terpisah dari expired, `SAKSI-C02`, `SAKSI-C09`). Pembatalan yang gagal atau belum terkonfirmasi (mis. `CANCEL_REQUESTED`, `ARCHITECTURE.md` Bab 12.4) tidak boleh dilaporkan `CANCELLED`, dan fill yang datang tetap dicatat sebagai posisi.
  - Posisi yang sudah terbuka tidak ditutup hanya karena `LOCKOUT` mulai.
  - **Order manual** dikecualikan: tetap mengikuti `FR-BOT-29` (`LOCKOUT` hanya memperingatkan).

### 5.2 P-10: satuan biaya

- **Spread** = mengikuti `L-23` dan `P-04` (quote akun pada waktu penilaian akun, umur ≤ 1 jam, `quote_fallback`). Tanpa quote akun valid dalam 1 jam: biaya tidak diketahui = `REJECT` untuk akun itu saja (`K-51 A12/T1`).
- **Slippage** = 2 × bps per sisi × mid sinyal (tetap memakai mid sinyal, Bab 4.3).
- **Komisi** = 2 × komisi per lot per sisi ÷ ukuran kontrak, dikonversi ke mata uang kuotasi pada kurs **pada waktu penilaian akun**. Kurs konversi memakai sisi bid/ask sesuai arah konversi (`SAKSI-C08`), dengan batas umur 1 jam dari waktu penilaian akun dan `quote_fallback` (`P-04`, `K-51 A8/A11/T1`). Kurs valid tidak ada dalam 1 jam = biaya tidak diketahui (`K-50 A5`, `K-51`).
- **Swap** harus sudah dalam satuan harga per malam, dari sumber yang satuannya terbukti dan tercatat (berjalan maju: `L-26`, waktu penilaian akun; histori: `L-28`). Satuan swap di API Exness masih `UNVERIFIED` dan **tidak boleh dianggap point**.
- Satuan swap belum terbukti berarti biaya tidak diketahui, jadi trade di konfigurasi swap penuh `REJECT` (L-22). Ini berlaku untuk kedua sisi, termasuk sisi yang swap-nya diterima.
- Konfigurasi swap nol (L-27) tidak memakai angka swap API, jadi tidak terkena aturan ini.

## 6. Urutan keputusan

**Empat waktu yang dibedakan (`K-51`):**
1. **waktu sinyal** = waktu keputusan (`L-09`);
2. **waktu penutupan terkonfirmasi** posisi lama (di SAKSI = waktu fill exit, SL, atau timeout; di akun nyata = konfirmasi broker);
3. **waktu penilaian akun** = waktu sinyal bila akun tidak memegang posisi lama strategi ini di instrumen itu, selain itu = waktu penutupan terkonfirmasi (pada kohor Primary Signal Quality selalu = waktu sinyal, `FR-SAKSI-05`);
4. **waktu order aktif** = waktu penilaian akun + latency, hanya bila akun lolos.

Untuk satu instrumen pada satu waktu sinyal:

1. Pair tanpa kalender venue yang valid tidak punya bar harian (K-47), jadi tidak ada keputusan.
2. Periksa kelayakan data (`P-04`, termasuk jam H1 satu sisi pada `L-05`/`P-03` dan `WARM_UP` `FR-EVENT-09`/`K-51 A9`), validitas tick dari metadata instrumen (`P-08`), dan jumlah bar (`L-08`). Tick diperiksa di langkah 2. `P-04`, `P-08`, dan `WARM_UP` yang tidak layak diperlakukan sama: arah tersimpan tidak berubah, tidak ada event exit, posisi tidak ditutup, dan pergantian diproses pada keputusan layak berikutnya (`K-50 A1`, `K-51 A9`). Tidak layak atau bar kurang dari 300: `ABSTAIN_INSUFFICIENT_DATA`, selesai.
3. Hitung EMA, volatilitas, forecast, dan ATR dari bar terpakai (`L-05` s.d. `L-07`, `L-18`, `P-01` s.d. `P-03`).
4. Tentukan arah (`L-10`, `P-05`). Tidak berganti: `ABSTAIN_NO_SETUP`, selesai. Posisi terbuka dibiarkan (`L-31`). Berganti, tetapi kalender tidak mencakup timeout (`P-07`): `ABSTAIN_INSUFFICIENT_DATA`, selesai (`K-54` D-1, `K-55`). Pergantian itu belum diproses: tidak ada event exit, sinyal baru, atau order berlawanan, dan arah tersimpan, SL, serta timeout posisi lama tidak berubah. Quote di waktu yang sama tetap diproses untuk order lama (`K-50 A4`). Pergantian diproses pada keputusan layak berikutnya.
5. Quote yang waktunya sama dengan waktu sinyal berikutnya diproses lebih dulu menurut urutan di bawah (`K-50 A4`). Arah berganti: batalkan order yang belum terisi (`P-06`). Event exit terbit pada waktu sinyal untuk sinyal sebelumnya tanpa melihat posisi akun; tanpa posisi dicatat tidak berlaku (`FR-RESEARCH-22`, `P0B-04-A7`; `L-12`). Masa berlakunya sampai timeout sinyal lama dan tidak kurang dari 24 jam; bila tidak bisa dipenuhi, event tidak dibuat dan statusnya kegagalan yang eksplisit (`K-54` D-2). Sinyal baru tetap terbit, tetapi posisi berlawanan tidak dibuka selama posisi lama belum selesai (`K-55`, langkah 7).
6. Terbitkan `SIGNAL_CANDIDATE` untuk arah baru dengan `reversal_id`, batas entry, SL, expiry (24 jam inklusif sejak waktu sinyal), dan horizon (`L-14`, `L-16`, `L-17`, `P-06` s.d. `P-09`). Batas entry, SL, dan expiry tidak dihitung ulang (`K-51 A8`).
7. Untuk **setiap akun secara terpisah** (`K-51 A8/A10/A12/T1`, `SAKSI-C01`, `C12`):
   - Cek `LOCKOUT` pada waktu sinyal: aktif → tidak ada order untuk akun mana pun, termasuk akun yang tertunda (`FR-EVENT-03`).
   - Tanpa posisi lama strategi ini di instrumen itu → **waktu penilaian akun** = waktu sinyal. Dengan posisi lama → tunggu **waktu penutupan terkonfirmasi** (SL, event exit, atau timeout); exposure dan floating loss tetap masuk `current loss` sampai penutupan terkonfirmasi lalu pindah ke realized loss tanpa hitung ganda (`FR-RISK-16`, `SAKSI-C12`). Belum terkonfirmasi melewati `waktu sinyal + 24 jam` → kesempatan akun hangus tanpa perpanjangan.
   - Pada **waktu penilaian akun**: cek `LOCKOUT` (bila `LOCKOUT` mulai dan sudah selesai sebelum waktu ini, akun tetap dinilai normal), batas biaya (`Bab 4.4`, `P-10`), dan risiko portofolio (`SAKSI-C12`).
   - Bila lolos: hitung `waktu order aktif = waktu penilaian akun + latency`. Bila `waktu order aktif > expiry` → order tidak dibuat = hangus (`SAKSI-C01`, `C02`). Bila masih `≤ expiry`, periksa ulang `LOCKOUT` sampai dan termasuk `waktu order aktif` (Bab 5.1); lolos → order aktif sampai expiry atau sampai pembatalan berlaku.

**Urutan pada satu quote bertimestamp `t` (`K-50 A4`, `K-51 A8/T2`, `SAKSI-C01`, `C02`, `C09`, `C12`):**
1. Order lama: cek pembatalan berlaku (`waktu LOCKOUT + latency ≤ t`, inklusif, `T2`) dan expiry (`t > expiry`, `K-50 A4`) sebelum pencocokan fill.
2. Semua penutupan terkonfirmasi posisi pada `t` (SL, event exit, timeout; bila event exit dan timeout berlaku pada quote yang sama, event exit yang dicatat, `SAKSI-C09`).
3. Penilaian akun yang jatuh pada `t`, diurutkan menurut `signal_id` (`SAKSI-C12`).
4. Order baru yang sudah aktif (`waktu order aktif ≤ t ≤ expiry`, `SAKSI-C01`).
5. Bila `t` sama dengan waktu sinyal berikutnya, jalankan langkah 5 keputusan berikutnya (`K-50 A4`).

## 7. Contoh hitungan

Angka buatan, bukan data pasar: mid 1,17000, spread 0,00010, ATR 0,00750, tick 0,00001. Tarif swap di contoh ini sudah dalam satuan harga per malam.

| Yang dihitung | Long | Short |
|---|---|---|
| Batas entry sebelum pembulatan | 1,171875 | 1,168125 |
| Batas entry | 1,17187 (beli maksimum) | 1,16813 (jual minimum) |
| SL | 1,14000 | 1,20000 |

| Biaya long, komisi 0, slippage 0,5 bps per sisi | Swap −0,000018 per malam | Swap −0,000057 per malam | Satuan swap tidak diketahui |
|---|---|---|---|
| Spread | 0,000100 | 0,000100 | 0,000100 |
| Slippage dua sisi | 0,000117 | 0,000117 | 0,000117 |
| Swap 70 malam | 0,001260 | 0,003990 | tidak diketahui |
| Total ÷ ATR | 0,1969 | 0,5609 | tidak diketahui |
| Keputusan | Lolos batas biaya | `REJECT` | `REJECT` |

## 8. Yang belum terbukti

| Klaim | Dibutuhkan |
|---|---|
| Strategi punya edge | `SP-01` s.d. `SP-08`; ambangnya `OD-08` |
| Sampel cukup | Kemungkinan besar tidak cukup untuk edge kecil: estimasi 239 trade, sedangkan edge 0,10 butuh 785 (proposal Bab 5) |
| Batas 0,2 × ATR tepat | Bergantung pada Sharpe 0,24 yang belum terbukti untuk strategi ini |
| Akun swap-free | Bukti posisi demo, lalu akun real terpisah (proposal Bab 3.3) |
| Satuan swap di API Exness | Dokumentasi resmi atau riwayat posisi demo. Sampai terbukti, trade di konfigurasi swap penuh ditolak (P-10) |
| Pengali 4,1 | Dari sumber sekunder. Tidak memengaruhi arah, kecuali di sekitar epsilon |
| Feed demo sama dengan real; Exness tidak merevisi histori | `F-15`, `F-16` |

## 9. Serah terima

- **P0B-05 (B-11):** meng-hash dokumen ini, lalu mengunci model swap histori dalam satuan harga per malam (L-28, P-10), periode uji, dan kriteria evaluasi sebelum histori dibuka.
- **P0B-06 (B-02):** mengimplementasikan Bab 4 sampai 6 dengan data buatan saja; histori harga tetap tertutup sampai P0B-05 selesai (K-49). Termasuk `WARM_UP`, `quote_fallback` + umur + sumber bar H1 `FRESH`/`GAP`, dan evaluasi biaya pada waktu penilaian akun dengan mid sinyal tetap (`K-51`; kasus uji Bab 10: #14–#18). Yang berbeda di repo saat ini:
  - `config/forecast_combination.exploratory_v0_1.toml` memakai ambang 5, bukan 0,000001.
  - Penggabung forecast tidak menyimpan arah sebelumnya, padahal L-10 dan L-31 membutuhkannya.
  - Risk Tier 1 menolak semua `signal_reversal`; pemeriksaan Bab 4.4 belum ada.
  - Bar harian turunan menyimpan bid dan ask terpisah. High dan low L-05 harus dihitung dari H1, bukan dari rata-rata high harian bid dan ask.
  - `reversal_id` dan pembatasan per akun (P-06) belum ada.
- **P0B-09 (B-05):** `WARM_UP` (`K-51 A9`), pemeriksaan `LOCKOUT` pada waktu sinyal/penilaian/aktivasi, dan pembatalan order bot yang dapat diaudit dengan pengecualian order manual `FR-BOT-29` (kasus uji Bab 10: #8–#14).
- **P0C-01 (C-01):** `waktu_penilaian_akun + latency`, pembatalan inklusif `waktu_LOCKOUT + latency` terpisah dari expired, status belum terkonfirmasi, prioritas event exit atas timeout (`A13`), `quote_fallback`, dan kohor Primary Signal Quality (kasus uji Bab 10: #1, #4, #8–#11, #13, #15–#19).
- **P0C-02 (C-02):** penundaan penilaian akun sampai penutupan terkonfirmasi (batas 24 jam), exposure dan floating ke realized tanpa hitung ganda, evaluasi biaya/`LOCKOUT` pada waktu penilaian akun, dan urutan quote bertimestamp sama (kasus uji Bab 10: #1–#12, #17–#18).

## 10. Kasus uji kontrak (`K-51`)

Latency 500 ms kecuali disebut lain. Semua kasus memakai data sintetis.

| # | Kasus | Hasil | Rujukan |
|---|---|---|---|
| 1 | Akun tanpa posisi lama | Dinilai pada waktu sinyal, order aktif +500 ms | Bab 6, `SAKSI-C01` |
| 2 | Posisi lama terkonfirmasi tertutup pada sinyal +700 ms | Dinilai +700 ms, order aktif +1.200 ms, batas/SL/expiry tetap dari sinyal | `L-12`, `L-14`, `L-16`, Bab 6, `SAKSI-C01` |
| 3 | Penutupan belum terkonfirmasi sampai 24 jam | Hangus, tidak mencoba lagi | Bab 5.1, Bab 6 langkah 7, `SAKSI-C01` |
| 4 | Terkonfirmasi tepat 24 jam, latency 500 ms dan 0 | 500 ms: hangus. 0: order aktif tepat di expiry | `L-16`, Bab 5.1, Bab 6 langkah 7, `SAKSI-C01`, `C02` |
| 5 | Posisi lama kena SL sebelum event exit dieksekusi | Dinilai pada waktu SL itu | `L-12`, Bab 6 langkah 7, `SAKSI-C01` |
| 6 | Dua pair tertutup pada timestamp sama | Kedua penutupan dulu, lalu nilai urut `signal_id` | Bab 6 (urutan `t`), `SAKSI-C12` |
| 7 | Rugi posisi lama sebelum dan sesudah ditutup | Dihitung sekali | `L-12`, Bab 6 langkah 7, `FR-RISK-16`, `SAKSI-C12` |
| 8 | `LOCKOUT` mulai antara penilaian dan aktivasi, atau tepat saat aktivasi | Order tidak diteruskan | Bab 5.1, Bab 6 langkah 7, `FR-EVENT-03` |
| 9 | `LOCKOUT` mulai saat order menunggu; quote sebelum, tepat, dan sesudah +500 ms | Sebelum: bisa terisi. Tepat dan sesudah: batal | Bab 5.1, Bab 6 (urutan `t`), `FR-EVENT-03`, `SAKSI-C02`, `C11` |
| 10 | `LOCKOUT` mulai sesudah order terisi | Posisi tetap | Bab 5.1, `FR-EVENT-03` |
| 11 | `LOCKOUT` aktif saat sinyal, selesai sebelum akun dinilai | Tidak ada order | Bab 5.1, Bab 6 langkah 7, `FR-EVENT-03` |
| 12 | `LOCKOUT` mulai dan selesai saat akun masih menunggu penutupan | Dinilai normal | Bab 6 langkah 7 |
| 13 | Pembatalan belum terkonfirmasi | Status bukan `CANCELLED`; fill yang datang tetap dicatat sebagai posisi | Bab 5.1, `FR-EVENT-03`, `SAKSI-C02`, `C09` |
| 14 | Arah berganti saat `WARM_UP` | `ABSTAIN_INSUFFICIENT_DATA`, posisi tetap, diproses pada keputusan layak berikutnya | Bab 4.5, `P-04`, Bab 6 langkah 2, `FR-EVENT-09` |
| 15 | Quote sinyal terbaru bid ≥ ask; quote valid berumur 1 menit, tepat 1 jam, 1 jam 1 detik | Fallback, fallback, `ABSTAIN` | `P-04`, `SAKSI-C14` |
| 16 | Bar H1 terakhir `STALE`, bar sebelumnya `GAP` | Bar `GAP` dipakai bila umurnya ≤ 1 jam | `P-04` |
| 17 | Quote akun A rusak tanpa pengganti, akun B baik | A `REJECT`, B dinilai normal | `L-23`, `P-04`, Bab 5.1, Bab 5.2 |
| 18 | Quote akun atau kurs terbaru rusak, quote valid berumur 1 menit | Fallback dipakai dan dicatat (`T1`) | `L-23`, `P-04`, Bab 5.2, `SAKSI-C08` |
| 19 | Event exit dan timeout pada quote yang sama | Event exit | `L-17`, Bab 6 (urutan `t`), `SAKSI-C09` |
