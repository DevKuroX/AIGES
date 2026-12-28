# Proposal baseline: EWMAC 16/64 harian pada forex major

> **Digantikan sebagai acuan aturan oleh [`ewmac-16-64-v1.md`](ewmac-16-64-v1.md)** (27 Des 2026, K-48). Label status di dokumen ini adalah keadaan 25 Des 2026 dan tidak dipakai lagi. Yang masih dirujuk dari sini: asal angka, estimasi sampel, daftar yang belum terbukti, sumber, dan skrip di Lampiran.

| Atribut | Nilai |
|---|---|
| Tanggal | 25 Desember 2026 |
| Status | **PROPOSAL.** Bukan strategi yang terbukti untung, dan bukan spesifikasi terkunci |
| Task | B-01 (batch [`P0B-04`](../../roadmap/batches/P0B-04-b01-strategy-spec.md)), `OD-17`, `OD-21` |
| Persetujuan owner | 25 Des 2026: **APPROVED WITH LIMITATIONS**. PR proposal boleh dibuat; parameter strategi dan penguncian fase belum disetujui |
| Histori harga | Tidak dibuka dan tidak dipakai untuk memilih parameter |

## 1. Arti status

| Status | Arti |
|---|---|
| `LOCKED` | Ada keputusan owner atau requirement yang bisa dirujuk. Hanya keputusan owner yang mengubahnya |
| `PROPOSED` | Kandidat. Belum boleh dikoding sebagai aturan final |
| `UNVERIFIED` | Asumsi atau estimasi yang belum punya bukti cukup |

Pilihan owner di kartu tanya 25 Des (SL 4 ATR, tunggu tren berbalik, biaya termasuk swap) dicatat sebagai **kandidat**, bukan keputusan final, sesuai penegasan owner di hari yang sama. Semua `PROPOSED` baru bisa menjadi `LOCKED` lewat konfirmasi owner yang tertulis, lalu diberi hash di pra-registrasi B-11.

## 2. Hipotesis

- **Dugaan yang diuji:** arah tren harian forex major cenderung bertahan cukup lama, sehingga posisi searah EMA(16) − EMA(64) punya hasil rata-rata positif **sesudah semua biaya**.
- **Hipotesis nol:** hasil rata-rata sesudah biaya nol atau negatif, atau tidak lebih baik dari benchmark acak dan tanpa trading (`SP-03`).
- **Alasan memilihnya:** strategi ini sederhana, parameternya sedikit, dan berasal dari literatur. Karena itu ia cocok untuk menguji mesin. Fungsinya sebagai alat validasi, bukan pertama-tama mencari profit ([catatan 18 Des](../../dev-notes/2026-12-18-baseline-strategy-decisions.md) Bab 1).
- **Bukti yang melawan:** Hutchinson dkk. (2022) mengulang aturan teknikal di mata uang. Sharpe rata-ratanya turun dari 0,66 ke 0,06 di luar sampel, dan hasilnya tidak bertahan sesudah biaya. Hasil `INCONCLUSIVE` atau `FAIL` adalah kemungkinan yang wajar dan sah.

## 3. Aturan dan statusnya

### 3.1 Sudah punya dasar keputusan

| Aturan | Nilai | Status | Dasar |
|---|---|---|---|
| Jalur pembuktian pertama | Forex major: EURUSD, GBPUSD, USDJPY, AUDUSD, USDCAD, USDCHF, NZDUSD | `LOCKED` | `OD-01` |
| Sumber histori | Bar H1 bid/ask Exness, mulai 2019-03-25 | `LOCKED` | `OD-01` |
| Bar harian | Dibentuk dari H1, batas 00:00 UTC, jam Minggu masuk Senin | `LOCKED` | K-26 |
| Larangan look-ahead | Keputusan pada candle close atau titik keputusan eksplisit yang tidak memakai data masa depan | `LOCKED` | `FR-RESEARCH-04` |
| Model order dan fill | Limit sampai expiry, latency, SL dulu bila ambigu, exit sinyal sebagai event | `LOCKED` | `SAKSI-C01` s.d. `C04`, `SAKSI-C11` |
| Besar posisi | Risk Engine; SL tidak digeser supaya muat | `LOCKED` | `FR-RISK-02`, `FR-RISK-06` |
| Harga keputusan dan simulasi | Keputusan memakai harga yang tersedia saat keputusan; simulasi memakai harga yang tersedia pada timestamp simulasi | `LOCKED` | K-27 |
| Timeout | Wajib ada sebagai batas atas | `LOCKED` (nilainya belum) | `FR-RISK-15`, `SAKSI-C09` |

K-25 (kalender libur, Bab 6) disetujui owner 25 Des 2026 dengan batasan. K-27 final pada hari yang sama. K-26 tercatat dari jawaban owner 25 Des 2026 dan penegasannya masih diminta; bila owner menyebutnya kandidat, barisnya turun menjadi `PROPOSED`.

### 3.2 Kandidat strategi

| Aturan | Nilai kandidat | Status | Catatan |
|---|---|---|---|
| Sinyal | EMA(16) − EMA(64) dari penutupan mid harian. α = 2 / (N + 1); nilai awal = penutupan pertama | `PROPOSED` | Arah owner 18 Des; kandidat baseline awal |
| Waktu keputusan | 00:00 UTC hari bursa berikutnya sesudah bar selesai, menurut kalender venue. Sinyal dan event exit terbit dengan timestamp itu | `PROPOSED` | Bar Jumat diputuskan Senin 00:00 UTC; bar sebelum libur diputuskan pada hari bursa pertama sesudahnya. Pasar sudah buka saat sinyal terbit (`SAKSI-C06`), dan event exit terisi pada quote pertama sesudahnya (`SAKSI-C11`) |
| Posisi | Long bila positif, short bila negatif; besar posisi tidak mengikuti kekuatan sinyal | `PROPOSED` | Arah owner 18 Des (`OD-17`) |
| Penentuan arah | Tanda sinyal. Bila nol atau di bawah ambang, arah sebelumnya dipertahankan; tanpa arah sebelumnya, tidak entry | `PROPOSED` | Pergantian yang tertunda ambang tidak hilang: ia terjadi pada hari pertama sinyal melewati ambang |
| Entry | Saat arah berganti, satu kali per pergantian | `PROPOSED` | |
| Exit | Arah berganti: posisi ditutup, lalu arah baru dinilai Risk Engine | `PROPOSED` | Arah owner 18 Des |
| Take profit | Tidak ada | `PROPOSED` | Arah owner 18 Des; belum final |
| SL | Mid saat keputusan − 4 × ATR (long) atau + 4 × ATR (short). Ditetapkan saat sinyal terbit dan tidak berubah | `PROPOSED` | Pembanding: 3 dan 6 × ATR (Bab 5.4) |
| Sesudah kena SL | Tidak masuk lagi sampai arah berganti | `PROPOSED` | Pembanding: masuk lagi besoknya bila arah sama |
| Batas biaya | Total biaya ≤ 0,2 × ATR per trade | `PROPOSED` | Pengganti net RR (`OD-21`); definisi di Bab 4 |
| ATR | 20 hari, sampai bar terakhir yang selesai. TR = max(high, penutupan kemarin) − min(low, penutupan kemarin); ATR baru = ATR lama + (TR − ATR lama) / 20; nilai awal = rata-rata 20 TR pertama | `PROPOSED` | Nilai umum |
| Harga hitungan | Mid per bar H1: rata-rata bid dan ask untuk close, high, dan low. High harian = tertinggi mid-high H1, low harian = terendah mid-low H1 | `PROPOSED` | Pendekatan: high bid dan high ask bisa terjadi di saat berbeda |
| Batas harga entry | Mid saat keputusan + 0,25 × ATR (long) atau − 0,25 × ATR (short), berlaku 24 jam sejak waktu keputusan; tidak terisi = hangus | `PROPOSED` | Mid saat keputusan = quote terakhir yang diketahui pada waktu keputusan, bukan penutupan bar |
| Timeout | 250 hari bursa sejak waktu keputusan | `PROPOSED` | Memotong sekitar 1% trade di simulasi |
| Pemanasan | 300 bar harian sebelum sinyal pertama; entry pertama menunggu pergantian arah pertama | `PROPOSED` | |
| Skala forecast | Selisih EMA ÷ volatilitas harian (EWMA 32 hari) × 4,1, dibatasi ±20. Dipakai untuk laporan dan pemeriksaan ambang | `PROPOSED` | Angka 4,1 dari sumber sekunder |
| Ambang ABSTAIN | Tanpa ambang yang berarti: 0,000001 | `PROPOSED` | Arah berganti justru saat sinyal dekat nol. Pada harga acak, kekuatan sinyal di hari pergantian bermedian 0,34 dan paling tinggi 2,3 (skala ±20). Ambang 5 di config sekarang akan menunda **semua** entry sampai tren jauh lebih kuat, dan itu strategi yang berbeda. Loader menolak 0 |

**Tidak menghasilkan sinyal:** kurang dari 300 bar, atau data cacat atau basi (`ABSTAIN_INSUFFICIENT_DATA`); arah tidak berganti (`ABSTAIN_NO_SETUP`). `LOCKOUT` tidak menghapus sinyal: ia tetap `SIGNAL_CANDIDATE`, dan keputusan Event dicatat terpisah (`FR-RESEARCH-09`).

### 3.3 Belum terbukti

| Klaim | Status | Yang dibutuhkan |
|---|---|---|
| Akun Exness owner swap-free | `UNVERIFIED` | Posisi ditahan melewati 22:00 UTC pada **sisi yang swap-nya negatif di API** (mis. long EURUSD), lalu riwayatnya menunjukkan swap nol. Sisi yang swap-nya 0 tidak membuktikan apa-apa. Hasil akun demo tidak membuktikan akun real; akun real butuh buktinya sendiri. Dasar sekarang: keterangan owner dan halaman bantuan Exness, sedangkan API akun demo masih melaporkan swap |
| Satuan angka swap di API adalah point | `UNVERIFIED` | Dokumentasi resmi atau posisi demo. API tidak menyebut satuannya |
| Posisi ditahan rata-rata 50 hari bursa | `UNVERIFIED` | 260 / 5,17 = 50 hari antar-pergantian pada harga acak buatan, bukan pasar nyata |
| Sharpe harapan 0,24 per instrumen sebelum biaya | `UNVERIFIED` | Rata-rata di ringkasan buku Carver yang sebarannya lebar antar-instrumen, bukan khusus forex |
| Volatilitas 8% per tahun; ATR = 1,3 × volatilitas harian | `UNVERIFIED` | Asumsi untuk estimasi Bab 4 dan 5 |

## 4. Definisi biaya

Batas `OD-21` dihitung **sebelum entry**, dalam satuan harga, lalu dibagi ATR saat keputusan:

```text
biaya = spread + slippage masuk + slippage keluar + komisi masuk + komisi keluar + swap harapan
diterima bila biaya / ATR <= 0,2
```

| Komponen | Definisi | Sumber | Status |
|---|---|---|---|
| Spread | Ask − bid saat keputusan, dihitung satu kali untuk masuk dan keluar | Quote akun | Definisi `PROPOSED` |
| Slippage | Per sisi. Limit entry tidak dikenai slippage di SAKSI (`SAKSI-C01`); di sini tetap dihitung sebagai cadangan konservatif khusus gerbang ini | Model biaya berversi; sekarang 0,5 bps per sisi | `UNVERIFIED` (`OD-03`) |
| Komisi | Per lot per sisi, diubah ke satuan harga | Kondisi akun; akun Standard spread-only | Definisi `PROPOSED` |
| Swap harapan | Tarif sisi yang dibayar × 70 malam (50 hari bursa, termasuk malam tiga kali lipat). Swap yang diterima dihitung nol | Lihat di bawah | `UNVERIFIED` |

Swap yang diterima tidak mengurangi biaya, supaya trade tidak lolos karena pendapatan yang belum pasti. Bila komponen mana pun tidak diketahui, trade ditolak.

**Sumber swap** (`PROPOSED`):

| Keadaan | Swap yang dipakai gerbang |
|---|---|
| Berjalan maju (demo, live) | Kondisi instrumen akun saat keputusan |
| Histori | Model swap estimasi berversi, dikunci di B-11, karena swap historis tidak tersedia (`F-11`). Tanpa model itu semua trade histori tertolak |

Selama swap-free belum terbukti, gerbang memakai **swap penuh**. Hasil dengan swap nol dilaporkan sebagai konfigurasi kedua dan dihitung sebagai trial terpisah (`FR-RESEARCH-23`). Kesimpulan tidak boleh memilih yang lebih menguntungkan.

**Asal angka 0,2.** Aturan praktis: biaya paling banyak sepertiga dari hasil yang diharapkan. Dengan Sharpe 0,24 dan 5,17 trade per tahun:

```text
hasil harapan per trade = 0,24 × √260 / 5,17 = 0,75 × volatilitas harian = 0,58 ATR
sepertiganya            = 0,19 ATR, dibulatkan 0,2
```

Angka ini hanya sekuat asumsi Sharpe 0,24. Bila Sharpe sebenarnya setengahnya, batas yang setara menjadi 0,1 ATR.

**Contoh** (volatilitas 8%, kurs EURUSD 1,17 dan USDJPY 155, swap dianggap point):

| Kasus | Spread + slippage | Swap 70 malam | Total | Hasil |
|---|---|---|---|---|
| EURUSD, swap nol (spread 1 pip) | 0,03 | 0 | 0,03 ATR | Diterima |
| Long EURUSD, swap −1,8 (API 25 Des) | 0,03 | 0,17 | 0,20 ATR | Di batas |
| Long EURUSD, swap −5,7 (API 20 Des) | 0,03 | 0,53 | 0,56 ATR | Ditolak |
| Short USDJPY, swap −5,2 (API 25 Des) | tidak dihitung | 0,36 | > 0,36 ATR | Ditolak |

Angka swap API berubah sekitar tiga kali lipat dalam lima hari; penyebabnya belum diketahui. Band swap K-10 tetap berlaku di `stressed_risk` dan tidak diganti oleh gerbang ini.

## 5. Estimasi dan cara mengulangnya

Semua angka di bab ini berstatus `UNVERIFIED`. Skripnya ada di Lampiran.

### 5.1 Kebutuhan sampel 785

785 **bukan** angka universal dan **bukan** syarat lulus. Ia jawaban untuk satu pertanyaan: berapa trade independen yang dibutuhkan supaya edge sebesar 0,10 kali simpangan baku per trade terdeteksi dengan peluang 80%, pada uji dua sisi 5%?

```text
n = (z(1 − α/2) + z(power))² / d² = (1,960 + 0,842)² / 0,10² = 785
```

| Edge per trade (d) | Power 80% | Power 90% |
|---|---|---|
| 0,05 | 3.140 | 4.203 |
| **0,10** | **785** | 1.051 |
| 0,15 | 349 | 467 |
| 0,20 | 197 | 263 |

Rumus ini menganggap trade independen, simpangan baku diketahui, dan sampel cukup besar untuk pendekatan normal. Trend following melanggar anggapan itu: hasilnya menceng, banyak rugi kecil dan sedikit untung besar. Karena itu penilaian resmi memakai deret return dan block bootstrap, bukan jumlah trade (PRD 12.4). Ambang sampel resmi tetap keputusan owner (`SP-01`, `OD-08`).

d = 0,10 dipilih karena Sharpe 0,24 per tahun ÷ √5,17 trade = 0,106.

### 5.2 Perkiraan 239 trade

```text
pergantian arah per tahun = 260 × arccos(ρ) / π = 5,17
panjang data              = 2.832 hari / 365,25 − 300 / 260 = 6,60 tahun
trade                     = 7 pair × 5,17 × 6,60 = 239
```

ρ = 0,998049 adalah korelasi selisih EMA hari ini dengan kemarin, dihitung untuk harga acak tanpa tren. Pasar yang bertren memberi lebih sedikit pergantian. Angka ini belum dikurangi trade yang ditolak biaya atau Risk Engine, order yang hangus, dan pembagian in-sample/out-of-sample.

### 5.3 Tujuh pair bukan tujuh bukti terpisah

Semua pair memuat USD. Dengan korelasi rata-rata r antar-pair, jumlah yang setara kira-kira `n / (1 + 6r)`:

| Korelasi hasil antar-pair | Setara trade independen | Peluang mendeteksi d = 0,10 |
|---|---|---|
| 0 | 239 | 34% |
| 0,1 | 149 | 23% |
| 0,3 | 85 | 15% |

Nilai r hanya contoh; r sebenarnya belum diukur. Kesimpulannya: histori yang ada **kemungkinan** tidak cukup untuk edge sekecil ini.

### 5.4 Jarak SL dan modal minimum

```text
modal minimum = (k + 0,25) × ATR × kurs × 100.000 × 0,01 lot / risiko per trade
```

`0,25` masuk karena sizing dihitung dari harga entry terburuk (`SAKSI-C15`). Asumsi: hanya EURUSD, kurs 1,17, akun USD, lot terkecil 0,01, risiko 1% per trade (`OD-03`, belum final), ATR = 1,3 × volatilitas harian. Belum termasuk biaya, batas stres gap, dan batas risiko gabungan, jadi modal nyata bisa lebih besar.

| SL | Trade kena SL (harga acak) | Modal, vol 6% | Modal, vol 8% | Modal, vol 10% |
|---|---|---|---|---|
| 3 × ATR | 30–36% | $1.900 | $2.500 | $3.100 |
| **4 × ATR** | 10–15% | $2.500 | **$3.300** | $4.100 |
| 6 × ATR | 0–2% | $3.600 | $4.800 | $5.900 |

Angka modal dibulatkan ke atas. Angka $3.000 yang disebut sebelumnya belum menghitung harga entry terburuk.

Rentang kolom kedua adalah hasil untuk ekor normal dan ekor tebal (t-5). Jarak SL tidak dipilih dari hasil untung, karena harga acak tidak punya edge. Sistem awal Carver memakai stop bergerak sejauh setengah volatilitas tahunan, kira-kira 6 × ATR dengan asumsi di sini; proposal ini bukan salinannya.

## 6. Asumsi data

- Histori H1 Exness berasal dari akun demo; kesamaannya dengan akun real belum terbukti (`F-15`).
- Belum diketahui apakah Exness merevisi histori (`F-16`).
- Baseline data baru menunggu ingest ulang (P0A-16) dan bar harian menunggu P0A-21.
- Swap historis tidak tersedia (`F-11`).
- Libur dan penutupan mengikuti kalender venue (K-25, P0A-12, P0A-17).

## 7. Metode evaluasi

Urutannya tidak boleh dibalik:

1. **Mesin dulu, dengan data buatan.** Suite sintetis membuktikan sinyal, event exit, SL, timeout, dan biaya sama persis dengan evaluator referensi (`FR-SAKSI-22`, C-07).
2. **SAKSI valid.** Technical PASS dan Simulation Assumption Validity (PRD 12.2, 12.3). SAKSI memvalidasi kualitas evaluasi; ia tidak menetapkan bahwa strategi layak untung.
3. **Pra-registrasi (B-11).** Parameter, universe, tanggal in-sample dan holdout, model biaya, definisi bar, metode statistik, dan kriteria diberi hash.
4. **Histori dibuka satu kali per konfigurasi.** Setiap perubahan sesudahnya adalah trial baru (`FR-RESEARCH-23`).
5. **Penilaian `SP-01` s.d. `SP-08`:** interval kepercayaan dari block bootstrap, koreksi multiple testing, benchmark random entry dan tanpa trading/carry, stabilitas antarperiode, dan drawdown.

Proposal ini tidak mengisi ambang mana pun; semuanya tetap `OD-08`. `INCONCLUSIVE` tidak menjadi alasan mengubah parameter.

## 8. Empat hal yang dinilai terpisah

Hasil statistik EWMAC hanya menjawab apakah **strategi ini** punya bukti edge. Bukti untuk tiga hal lain berbeda:

| Yang dinilai | Bukti yang dibutuhkan | Ketentuan sekarang |
|---|---|---|
| Kelulusan statistik strategi | `SP-01` s.d. `SP-08` | Wajib untuk promosi versi engine/strategi (`PR-01`) |
| Kelulusan Research Engine dan SAKSI | Technical PASS dan Simulation Assumption Validity | Bisa lulus walau strateginya `FAIL` (PRD 12.1) |
| Kesiapan UI | Acceptance P1.4 | [`P1_EXPANSION.md`](../../roadmap/milestones/P1_EXPANSION.md): dependensinya M-P0-D `PASS` **atau keputusan eksplisit owner**; bagian lain dokumen yang sama hanya menyebut gerbang P0 lulus |
| Kesiapan order manual | `FR-BOT-29`: tiket di P1, pengiriman di P2, live sesudah terbukti di demo | Akun live tidak menunggu promosi bot (K-23) |

**Konsekuensi dengan teks sekarang:** bila EWMAC berakhir `INCONCLUSIVE` atau `FAIL`, P1 tetap tertutup, termasuk UI, kecuali owner memutuskan lain. Peluang itu besar (Bab 5.3). Jadi UI secara praktis ikut tertahan hasil strategi, walau bukti kesiapannya tidak ada hubungannya.

**Teks yang bertentangan, belum diubah di sini:**

1. Pembukaan P1. Baris dependensi `P1_EXPANSION.md` memberi jalur keputusan owner. Yang tidak memuat jalur itu: entry criteria, kondisi `BLOCKED`, dan Definition of Done di dokumen yang sama; K-16 ("P1 dan P2 tetap tertutup selama P0 belum lulus"); ROADMAP 4.6; STATUS. `P0-D_STATISTICAL_EVALUATION.md` Bab 11 menulis `INCONCLUSIVE` mempertahankan fase riset.
2. Entry criteria [`P2_EXECUTION.md`](../../roadmap/milestones/P2_EXECUTION.md) mewajibkan strategi kandidat yang lulus statistik. Pengiriman order manual ada di P2, jadi ikut tertahan. Itu tidak sejalan dengan `FR-BOT-29` butir (e) dan K-23.

Perubahannya diajukan terpisah kepada owner. Dokumen ini tidak mengubah PRD, acceptance criteria, atau urutan fase.

## 9. Yang harus diputuskan sebelum `LOCKED`

1. Konfirmasi tertulis owner untuk setiap baris `PROPOSED` di Bab 3.2 dan definisi biaya di Bab 4.
2. Bukti swap-free, model swap estimasi untuk histori, dan keadaan swap mana yang menjadi konfigurasi utama.
3. Sisa `OD-17`: rumus Discovery, pengelompokan keluarga sinyal, dan komposisi lima lapisan.
4. Apa yang dilakukan bila sampel tidak cukup: histori tambahan, strategi kedua, atau menerima `INCONCLUSIVE`. Diputuskan sebelum histori dibuka.

## 10. Sumber

- Hutchinson dkk. (2022), *Technical trading rule profitability in currencies: It's all about momentum*: <https://research.ucc.ie/en/publications/technical-trading-rule-profitability-in-currencies-its-all-about--2/> (abstrak saja yang dibaca)
- Sharpe 0,24, batas biaya, dan stop setengah volatilitas tahunan: ringkasan *Leveraged Trading* (Carver) di <https://the7circles.uk/?p=27855> dan <https://the7circles.uk/?p=27861>. Buku aslinya belum dibaca
- Pengali 4,1: <https://www.quantconnect.com/research/15875/futures-fast-trend-following-with-trend-strength/>
- Swap-free: <https://get.exness.help/hc/en-us/articles/18055079599132-Swap-free-status-Islamic-countries>
- Swap 20 Des: [`research/poc/exness-api/README.md`](../../../research/poc/exness-api/README.md) Bab 3.1. Swap 25 Des: `getInstrumentCondition` akun demo, baca saja

## Lampiran — skrip

Tanpa data pasar. Python 3; skrip kedua butuh `numpy`.

### Rumus Bab 4 dan 5

```python
import math
from statistics import NormalDist

# 1. Pergantian arah per tahun: selisih EMA pada random walk adalah proses Gaussian stasioner,
#    jadi peluang ganti tanda per hari = arccos(rho1) / pi.
af, as_ = 2 / 17, 2 / 65
w = [(1 - as_) ** (j + 1) - (1 - af) ** (j + 1) for j in range(5000)]
rho1 = sum(a * b for a, b in zip(w, w[1:])) / sum(a * a for a in w)
flips = 260 * math.acos(rho1) / math.pi
# 2. Perkiraan jumlah trade: 25 Mar 2019 s.d. 25 Des 2026, dikurangi 300 bar pemanasan, 7 pair.
years = 2832 / 365.25 - 300 / 260
trades = 7 * flips * years
# 3. Sampel untuk edge d (rata-rata / simpangan baku per trade).
z = NormalDist().inv_cdf
def need(d, alpha=0.05, power=0.80):
    return math.ceil((z(1 - alpha / 2) + z(power)) ** 2 / d ** 2)
def power(n, d, alpha=0.05):
    return 1 - NormalDist().cdf(z(1 - alpha / 2) - d * math.sqrt(n))
print(f"rho1={rho1:.6f} pergantian/tahun={flips:.2f} tahun={years:.2f} trade={trades:.0f}")
print("butuh:", {(d, p): need(d, power=p) for d in (0.05, 0.10, 0.15, 0.20) for p in (0.8, 0.9)})
for rho in (0, 0.1, 0.3):
    neff = trades / (1 + 6 * rho)
    print(f"korelasi {rho}: setara {neff:.0f} trade, power untuk d=0,10: {power(neff, 0.10):.0%}")
# 4. Sharpe tahunan ke edge per trade.
print(f"Sharpe 0,24 -> d={0.24 / math.sqrt(flips):.3f}")
# 5. Batas biaya: sepertiga hasil harapan per trade, dalam ATR (ATR = 1,3 x volatilitas harian).
print(f"batas biaya={0.24 * math.sqrt(260) / flips / 1.3 / 3:.3f} ATR")
# 6. Modal minimum EURUSD: (k + 0,25) x ATR x kurs x 100.000 x 0,01 lot / risiko 1%.
for vol in (0.06, 0.08, 0.10):
    atr = 1.3 * vol / math.sqrt(260)
    print(f"vol {vol:.0%}: ATR={atr * 1.17 * 1e4:.0f} pip, modal", {k: math.ceil((k + 0.25) * atr * 1.17 * 1000 / 0.01) for k in (3, 4, 6)})
```

Keluaran utama: `pergantian/tahun=5.17`, `trade=239`, `(0.1, 0.8): 785`, `batas biaya=0.192 ATR`.

### Simulasi jarak SL dan lama posisi

Harga acak per jam tanpa arah, 4.000 jalur × 1.300 hari sesudah pemanasan. Posisi yang masih terbuka di akhir tidak dihitung, jadi rata-rata lama posisi (47 hari) sedikit di bawah 50 hari di Bab 3.3.

```python
import numpy as np
rng = np.random.default_rng(20261225)
PATHS, DAYS, WARM = 4000, 1600, 300
for tail in ("normal", "t5"):
    for k in (3, 4, 6):
        p = np.zeros(PATHS); prev = p.copy(); fast = p.copy(); slow = p.copy(); atr = np.zeros(PATHS)
        side = np.zeros(PATHS); pos = np.zeros(PATHS); stop = np.zeros(PATHS); held = np.zeros(PATHS)
        n = sl = 0; hold = []
        for day in range(DAYS):
            vol = np.ones(PATHS) if tail == "normal" else np.sqrt(3 / rng.chisquare(5, PATHS))
            path = p + np.cumsum(rng.standard_normal((24, PATHS)) * vol / np.sqrt(24), axis=0)
            hi = np.maximum(path.max(0), prev); lo = np.minimum(path.min(0), prev); p = path[-1]
            hit = ((pos > 0) & (path.min(0) <= stop)) | ((pos < 0) & (path.max(0) >= stop))
            held[pos != 0] += 1
            n += hit.sum(); sl += hit.sum(); hold.append(held[hit]); pos[hit] = 0
            atr = hi - lo if day == 0 else atr + (hi - lo - atr) / 20
            prev = p; fast = fast + 2 / 17 * (p - fast); slow = slow + 2 / 65 * (p - slow)
            if day < WARM:
                side = np.sign(fast - slow); continue
            new = np.sign(fast - slow); flip = new != side; side = new
            out = flip & (pos != 0)
            n += out.sum(); hold.append(held[out].copy())
            pos[flip] = new[flip]; stop[flip] = (p - new * k * atr)[flip]; held[flip] = 0
        h = np.concatenate(hold)
        print(f"{tail:6} SL {k} ATR: kena SL {sl / n:.1%}, ditahan rata-rata {h.mean():.0f} hari, median {np.median(h):.0f}, >250 hari {np.mean(h > 250):.1%}")
```

| Ekor | SL | Kena SL | Rata-rata / median hari | Lebih dari 250 hari |
|---|---|---|---|---|
| normal | 3 / 4 / 6 ATR | 30,0% / 9,8% / 0,2% | 45 / 47 / 47; median 26 / 29 / 29 | 0,8–0,9% |
| t-5 | 3 / 4 / 6 ATR | 36,3% / 15,3% / 1,5% | 45 / 48 / 48; median 25 / 29 / 30 | 0,8–0,9% |

### Kekuatan sinyal di hari arah berganti

```python
import numpy as np
rng=np.random.default_rng(1);P,D=4000,1600
p=np.zeros(P);f=p.copy();s=p.copy();side=p.copy();v=np.ones(P);a=2/33;out=[]
for d in range(D):
    r=rng.standard_normal(P);p=p+r;f+=2/17*(p-f);s+=2/65*(p-s);v+=a*(r*r-v)
    n=np.sign(f-s)
    if d>300: out.append(np.abs(4.1*(f-s)/np.sqrt(v))[n!=side])
    side=n
x=np.concatenate(out);print('median',np.median(x),'p99',np.quantile(x,.99),'max',x.max(),'<0.01',np.mean(x<.01))
```

Keluaran: median 0,34; persentil 99 1,45; maksimum 2,27.
