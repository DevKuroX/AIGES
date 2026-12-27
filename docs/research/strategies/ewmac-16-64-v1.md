# Spesifikasi strategi: EWMAC 16/64 harian, versi 1

| Atribut | Nilai |
|---|---|
| ID dan versi | `ewmac-16-64`, `v1` |
| Tanggal | 27 Desember 2026 |
| Task | B-01 (batch [`P0B-04`](../../roadmap/batches/P0B-04-b01-strategy-spec.md)) |
| Dasar keputusan | `K-48` ([`ROADMAP.md`](../../roadmap/ROADMAP.md)); teks lengkap di [catatan S1–S9](../../dev-notes/2026-12-27-s1-s9-opsi-strategi.md) Bagian E |
| Menggantikan | [`ewmac-16-64-proposal.md`](ewmac-16-64-proposal.md) sebagai acuan aturan. Asal angka, estimasi sampel, dan skripnya tetap di sana |
| Histori harga | Tidak dibuka dan tidak dipakai untuk memilih parameter |
| Status | **Belum boleh dikoding.** Menunggu konfirmasi owner atas Bab 5 dan validasi independen R1–R4 |

**Batas dokumen ini.** Yang dikunci adalah hipotesis dan cara mengujinya. Dokumen ini tidak menyatakan EWMAC punya edge, bukan Statistical PASS, dan bukan izin live trading. Perubahan aturan sesudah pra-registrasi (B-11) adalah versi dan trial baru.

## 1. Arti status

| Status | Arti |
|---|---|
| `LOCKED` | Ada keputusan owner atau requirement yang menyatakannya. `LOCKED` tidak berarti terbukti |
| `PROPOSED` | Perincian dari penulis yang belum diputuskan owner. Hanya ada di Bab 5 |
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
| Parameter | Semua nilai di Bab 4 | Bab 4 |
| Kondisi tidak berlaku | Data kurang atau cacat, kalender tidak mencakup instrumen, biaya melewati batas atau tidak diketahui | Bab 4.4, Bab 6 |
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
| L-05 | Harga hitungan | Mid per bar H1: rata-rata bid dan ask untuk close, high, dan low. Close harian = mid-close H1 terakhir; high harian = mid-high H1 tertinggi; low harian = mid-low H1 terendah | K-48 S2 |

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
| L-11 | Entry | Saat arah berganti, satu kali per pergantian | K-48 S2 |
| L-12 | Exit | Saat arah berganti: event exit diterbitkan lebih dulu, lalu arah baru dinilai Risk Engine | K-48 S2; `FR-RESEARCH-22` |
| L-13 | Take profit | Tidak ada. Jenis exit = `signal_reversal` | K-48 S2; `FR-RISK-15` |
| L-14 | Stop loss | Mid saat keputusan − 4 × ATR (long) atau + 4 × ATR (short). Ditetapkan saat sinyal terbit dan tidak digeser | K-48 S2; `FR-RISK-06` |
| L-15 | Sesudah kena SL | Tidak masuk lagi sampai arah berganti | K-48 S2 |
| L-16 | Batas harga entry | Long: harga **beli maksimum** = mid saat keputusan + 0,25 × ATR. Short: harga **jual minimum** = mid saat keputusan − 0,25 × ATR. Berlaku 24 jam sejak waktu keputusan; tidak terisi = hangus | K-48 S2 klarifikasi 1 |
| L-17 | Timeout | 250 hari bursa sejak waktu keputusan | K-48 S2; `SAKSI-C09` |
| L-18 | ATR | 20 hari, sampai bar terakhir yang selesai. TR = max(high, close kemarin) − min(low, close kemarin). ATR baru = ATR lama + (TR − ATR lama) / 20; nilai awal = rata-rata 20 TR pertama | K-48 S2 |
| L-19 | Besar posisi | Risk Engine. SL tidak digeser supaya muat | `FR-RISK-02`, `FR-RISK-06` |
| L-20 | Order dan fill | Limit sampai expiry, latency, SL dulu bila ambigu, exit sinyal sebagai event | `SAKSI-C01` s.d. `C04`, `SAKSI-C11` |

**Arti L-16.** Order boleh langsung terisi bila quote saat aktif masih di dalam batas. Ini bukan strategi menunggu pullback. Yang dilarang hanya membeli lebih mahal, atau menjual lebih murah, dari batas itu.

"Mid saat keputusan" adalah quote terakhir yang diketahui pada waktu keputusan, bukan penutupan bar.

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
| L-23 | Spread | Ask − bid saat keputusan, dihitung satu kali untuk masuk dan keluar | K-48 S3 | — |
| L-24 | Slippage | Per sisi, dari model biaya berversi. Tetap dihitung untuk limit entry sebagai cadangan khusus gerbang ini | K-48 S3 | Angka 0,5 bps `UNVERIFIED` (`OD-03`) |
| L-25 | Komisi | Per lot per sisi, diubah ke satuan harga | K-48 S3 | — |
| L-26 | Swap harapan | Tarif sisi yang dibayar × 70 malam (sudah termasuk malam tiga kali lipat). Swap yang diterima dihitung nol | K-48 S3 | 70 malam `UNVERIFIED` |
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

Alasan ABSTAIN: `ABSTAIN_NO_SETUP` bila arah tidak berganti; `ABSTAIN_INSUFFICIENT_DATA` bila bar kurang dari 300 atau data tidak layak (P-03, P-04). `LOCKOUT` tidak menghapus sinyal; keputusan Event dicatat terpisah (`FR-RESEARCH-09`).

## 5. Perincian yang menunggu konfirmasi owner

K-48 belum menyebut sepuluh hal ini, padahal dua orang bisa mengodenya berbeda. Isinya usulan penulis, tanpa melihat histori harga.

| ID | Yang belum tegas | Usulan | Status | Alasan |
|---|---|---|---|---|
| P-01 | Rumus volatilitas di L-07 | Akar dari EWMA kuadrat selisih close harian dalam satuan harga; α = 2/33; tanpa dikurangi rata-rata; nilai awal = kuadrat selisih pertama. Volatilitas nol = data tidak layak | `PROPOSED` | Sama dengan skrip di lampiran proposal. Sesudah 300 bar, bobot nilai awal sekitar 10⁻⁸ |
| P-02 | TR pertama | Dihitung dari bar kedua, karena bar pertama tidak punya close kemarin | `PROPOSED` | Rumus L-18 membutuhkannya |
| P-03 | Bar harian `GAP` atau cacat | Tidak masuk hitungan EMA, volatilitas, ATR, dan 300 bar. Hanya bar `FRESH` di sisi bid **dan** ask yang dipakai; "kemarin" berarti bar terpakai sebelumnya | `PROPOSED` | Sama dengan perlakuan bar `STALE`/`GAP` di Research Engine sekarang |
| P-04 | Kapan keputusan boleh dibuat | Bar hari bursa sebelumnya ada dan `FRESH`, dan quote terakhir berumur paling lama 1 jam. Selain itu `ABSTAIN_INSUFFICIENT_DATA`: arah tersimpan tidak berubah, dan pergantian diproses pada keputusan layak berikutnya. Pada histori, quote = close bid/ask H1 terakhir yang selesai | `PROPOSED` | Mencegah entry dan exit dengan harga basi |
| P-05 | Arah awal dan tepat di ambang | Arah mulai dicatat pada bar ke-300. Arah pertama bukan pergantian, jadi tidak entry. \|forecast\| ≥ 0,000001 menentukan arah; di bawahnya arah bertahan | `PROPOSED` | Sama dengan pembanding ambang di kode sekarang (`<` = ABSTAIN) |
| P-06 | Sesudah timeout, penolakan, atau order hangus | Tidak masuk lagi sampai arah berganti. Order yang belum terisi dibatalkan saat arah berganti | `PROPOSED` | Kelanjutan L-11 dan L-15 |
| P-07 | Saat timeout jatuh | 00:00 UTC pada hari bursa ke-250 sesudah hari keputusan, menurut versi kalender yang dipakai saat keputusan | `PROPOSED` | Horizon harus sudah diketahui saat sinyal terbit |
| P-08 | Pembulatan ke tick | Batas entry: long ke bawah, short ke atas. SL: long ke bawah, short ke atas | `PROPOSED` | Batas L-16 tidak pernah terlampaui, dan jarak SL tidak pernah kurang dari 4 × ATR |
| P-09 | Batas lain dari entry zone (`SAKSI-C02`) | Mid saat keputusan | `PROPOSED` | Hanya memengaruhi label, bukan harga atau syarat fill |
| P-10 | Satuan biaya | Slippage = 2 × bps × mid. Komisi per lot ÷ ukuran kontrak, dikonversi ke mata uang kuotasi pada kurs saat keputusan. Swap API dibaca sebagai point; **satuan ini `UNVERIFIED`** dan wajib dibuktikan sebelum dipakai di demo atau live | `PROPOSED` | Supaya semua komponen bisa dijumlahkan |

Sesudah owner menyetujui, barisnya menjadi `LOCKED` dengan rujukan keputusannya. Bila owner mengubah nilai, nilai owner yang dipakai.

## 6. Urutan keputusan

Untuk satu instrumen pada satu waktu keputusan:

1. Pair tanpa kalender venue yang valid tidak punya bar harian (K-47), jadi tidak ada keputusan.
2. Periksa kelayakan data (P-04) dan jumlah bar (L-08). Tidak layak: `ABSTAIN_INSUFFICIENT_DATA`, selesai.
3. Hitung EMA, volatilitas, forecast, dan ATR dari bar terpakai (L-05 s.d. L-07, L-18, P-01 s.d. P-03).
4. Tentukan arah (L-10, P-05). Tidak berganti: `ABSTAIN_NO_SETUP`, selesai. Posisi terbuka dibiarkan (L-31).
5. Arah berganti: batalkan order yang belum terisi (P-06) dan terbitkan event exit untuk posisi terbuka (L-12).
6. Terbitkan `SIGNAL_CANDIDATE` untuk arah baru dengan batas entry, SL, expiry, dan horizon (L-14, L-16, L-17, P-07 s.d. P-09).
7. Risk Engine menilai batas biaya (Bab 4.4) dan ukuran posisi; Event Gate dicatat terpisah. Penolakan tidak membuka kesempatan kedua sampai arah berganti (P-06).

## 7. Contoh hitungan

Angka buatan, bukan data pasar: mid 1,17000, spread 0,00010, ATR 0,00750, tick 0,00001.

| Yang dihitung | Long | Short |
|---|---|---|
| Batas entry sebelum pembulatan | 1,171875 | 1,168125 |
| Batas entry | 1,17187 (beli maksimum) | 1,16813 (jual minimum) |
| SL | 1,14000 | 1,20000 |

| Biaya long, komisi 0, slippage 0,5 bps per sisi | Swap −1,8 point | Swap −5,7 point |
|---|---|---|
| Spread | 0,000100 | 0,000100 |
| Slippage dua sisi | 0,000117 | 0,000117 |
| Swap 70 malam | 0,001260 | 0,003990 |
| Total ÷ ATR | 0,1969 | 0,5609 |
| Keputusan | Lolos batas biaya | `REJECT` |

## 8. Yang belum terbukti

| Klaim | Dibutuhkan |
|---|---|
| Strategi punya edge | `SP-01` s.d. `SP-08`; ambangnya `OD-08` |
| Sampel cukup | Kemungkinan besar tidak cukup untuk edge kecil: estimasi 239 trade, sedangkan edge 0,10 butuh 785 (proposal Bab 5) |
| Batas 0,2 × ATR tepat | Bergantung pada Sharpe 0,24 yang belum terbukti untuk strategi ini |
| Akun swap-free; satuan swap API adalah point | Bukti posisi demo, lalu akun real terpisah (proposal Bab 3.3) |
| Pengali 4,1 | Dari sumber sekunder. Tidak memengaruhi arah, kecuali di sekitar epsilon |
| Feed demo sama dengan real; Exness tidak merevisi histori | `F-15`, `F-16` |

## 9. Serah terima

- **P0B-05 (B-11):** meng-hash dokumen ini, lalu mengunci model swap histori (L-28), periode uji, dan kriteria evaluasi sebelum histori dibuka.
- **P0B-06 (B-02):** mengimplementasikan Bab 4 sampai 6. Yang berbeda di repo saat ini:
  - `config/forecast_combination.exploratory_v0_1.toml` memakai ambang 5, bukan 0,000001.
  - Penggabung forecast tidak menyimpan arah sebelumnya, padahal L-10 dan L-31 membutuhkannya.
  - Risk Tier 1 menolak semua `signal_reversal`; pemeriksaan Bab 4.4 belum ada.
  - Bar harian turunan menyimpan bid dan ask terpisah. High dan low L-05 harus dihitung dari H1, bukan dari rata-rata high harian bid dan ask.
