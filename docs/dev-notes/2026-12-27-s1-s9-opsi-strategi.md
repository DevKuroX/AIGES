# S1–S9: teks asli dan opsi keputusan untuk OD-17 dan OD-21

Tanggal: 27 Des 2026. **Status: keputusan owner (27 Des 2026), dicatat sebagai K-48.** Bagian A dan B di bawah adalah bahan keputusan (opsi dan saran buatan Claude); keputusan owner yang mengikat ada di Bagian E di akhir dokumen. Bila Bagian B dan Bagian E berbeda, Bagian E yang berlaku.

Sumber: [`PRD.md`](../PRD.md) Bab 15.2 dan 7.6, [`ewmac-16-64-proposal.md`](../research/strategies/ewmac-16-64-proposal.md), [`P0B-04`](../roadmap/batches/P0B-04-b01-strategy-spec.md).

**Asal nomor S1–S9.** Nomor itu dibuat di dokumen ini untuk memecah pertanyaan terbuka di `OD-17`, `OD-21`, proposal EWMAC, dan batch P0B-04. Teks sumbernya dikutip utuh di bawah. Opsi dan saran adalah buatan penulis dokumen ini (Claude), bukan keputusan owner.

| # | Pertanyaan singkat | Sumber asli |
|---|---|---|
| S1 | Satu atau dua strategi | `OD-17`; `FR-RESEARCH-05` |
| S2 | Aturan strategi | Proposal Bab 3.2; Bab 9 butir 1 |
| S3 | Pengganti net RR | `OD-21`; proposal Bab 4 |
| S4 | Swap untuk konfigurasi utama | Proposal Bab 9 butir 2 |
| S5 | Model swap histori | Proposal Bab 4 dan Bab 9 butir 2 |
| S6 | Lima lapisan, keluarga sinyal, skala, ambang | `OD-17`; proposal Bab 9 butir 3; PRD Bab 7.6 |
| S7 | Rumus Discovery | `OD-17`; proposal Bab 9 butir 3 |
| S8 | Bila sampel tidak cukup | Proposal Bab 9 butir 4 |
| S9 | Pengecualian uji mutasi P0B-04 | Batch P0B-04 Bab 5 |

---

## A. Teks asli

### A1. `OD-17` (PRD Bab 15.2)

> Pemilihan dan spesifikasi matematis 1–2 strategi awal P0-B (`FR-RESEARCH-05`), definisi operasional komposisi lima lapisan Research Engine, rumus/alasan Market Discovery P0-B, skala forecast, ambang ABSTAIN, dan pengelompokan keluarga sinyal. **Arah owner 18 Des 2026 (belum spesifikasi final):** baseline kandidat trend following klasik EWMAC 16/64 pada bar harian, posisi biner long/short, protective SL berbasis ATR, exit signal reversal, tanpa TP tetap, sizing oleh Risk Engine; forecast tepat nol mempertahankan arah sebelumnya dan tanpa posisi sebelumnya tidak entry

### A2. `OD-21` (PRD Bab 15.2)

> Syarat pengganti pemeriksaan net RR untuk strategi ber-exit signal reversal tanpa TP (`FR-RISK-15`), mis. batas biaya terhadap expectancy yang diharapkan.

### A3. "Yang harus diputuskan sebelum LOCKED" (proposal Bab 9)

> 1. Konfirmasi tertulis owner untuk setiap baris `PROPOSED` di Bab 3.2 dan definisi biaya di Bab 4.
> 2. Bukti swap-free, model swap estimasi untuk histori, dan keadaan swap mana yang menjadi konfigurasi utama.
> 3. Sisa `OD-17`: rumus Discovery, pengelompokan keluarga sinyal, dan komposisi lima lapisan.
> 4. Apa yang dilakukan bila sampel tidak cukup: histori tambahan, strategi kedua, atau menerima `INCONCLUSIVE`. Diputuskan sebelum histori dibuka.

### A4. Pengecualian uji mutasi (batch P0B-04 Bab 5)

> Batch ini hanya dokumen, jadi tidak ada kode untuk dimutasi. README mewajibkan uji mutasi untuk batch Critical; **pengecualian ini usulan dan butuh persetujuan owner** sebelum batch naik ke `Siap`.

---

## B. Pertanyaan dan opsi

### S1. Berapa strategi di P0-B?

`FR-RESEARCH-05`: "P0-B dimulai dengan 1–2 strategi awal", dan jumlah pattern aktif "dibatasi kebutuhan sampel".

| Opsi | Akibat |
|---|---|
| **A. Satu: EWMAC 16/64** | Spesifikasi dan kode paling sedikit. Jumlah percobaan yang dikoreksi paling kecil |
| B. Dua: EWMAC + strategi lain, misalnya mean reversion | Menguji penggabungan forecast antar-keluarga. Butuh spesifikasi kedua dari nol, dan koreksi multiple testing lebih berat |

**Saran: A.** Tujuan P0-B menurut PRD Bab 7.6 adalah membuktikan jalur pengujian bekerja jujur.

### S2. Apakah aturan strategi di bawah dikunci sebagai versi 1?

Teks utuh proposal Bab 3.2, 17 baris, semuanya masih `PROPOSED`:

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

**Asal angkanya**

| Asal | Baris |
|---|---|
| Arah owner 18 Des | Sinyal, posisi, penentuan arah, exit, tanpa TP |
| Pilihan owner di kartu tanya 25 Des, lalu ditegaskan masih kandidat | SL 4 × ATR, tunggu arah berganti sesudah SL, swap masuk biaya |
| Usulan penulis proposal | Sisanya |

Batas biaya diputuskan di S3. Skala dan ambang diputuskan di S6. Sisanya di sini.

| Opsi | Akibat |
|---|---|
| **A. Kunci semua sebagai hipotesis v1** | P0B-04 bisa menulis spesifikasi. Perubahan sesudahnya dihitung sebagai percobaan baru |
| B. Kunci dengan perubahan | Sebut baris dan nilai barunya. Alasannya tidak boleh dari hasil histori |
| C. Belum dikunci | P0B-04 sampai P0B-07 tetap tertahan |

**Saran: A.** Yang paling layak diperiksa dulu: SL 4 × ATR, batas entry 0,25 × ATR, dan timeout 250 hari. Pembanding SL di proposal: 3 × ATR kena SL 30–36% trade, 4 × ATR 10–15%, 6 × ATR 0–2% (harga acak buatan, bukan pasar nyata).

### S3. Apa pengganti pemeriksaan net RR (`OD-21`)?

Teks utuh proposal Bab 4:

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

| Opsi | Akibat |
|---|---|
| **A. Total biaya ≤ 0,2 × ATR, swap ikut dihitung** | Sesuai proposal. Hasilnya sangat bergantung pada angka swap |
| B. Total biaya ≤ 0,1 × ATR | Setara bila Sharpe sebenarnya setengah dari asumsi. Trade yang lolos lebih sedikit |
| C. Batas hanya untuk spread, slippage, dan komisi | Sinyal lebih banyak, tetapi biaya terbesar tidak dijaga sebelum entry |

**Saran: A, berlabel asumsi.** Trade yang ditolak tetap dicatat, supaya manfaat batas ini bisa diukur. Selama `OD-21` terbuka, Risk Tier 1 menolak semua sinyal EWMAC.

### S4. Swap mana yang menjadi konfigurasi utama?

Fakta: akun swap-free berstatus `UNVERIFIED`. API akun demo masih melaporkan swap.

| Opsi | Akibat |
|---|---|
| **A. Swap penuh utama; swap nol percobaan kedua** | Kesimpulan utama memakai biaya yang terlihat di API. Dihitung dua percobaan |
| B. Swap nol utama | Hasil lebih bagus, tetapi bertumpu pada klaim yang belum terbukti |
| C. Hanya swap penuh | Satu percobaan. Dampak swap-free tidak terukur |

**Saran: A.**

### S5. Dari mana swap untuk data 2019–2026?

Fakta: swap historis tidak tersedia (`F-11`). Tanpa model, semua trade histori ditolak. Swap di API berubah sekitar tiga kali lipat dalam lima hari.

| Opsi | Akibat |
|---|---|
| A. Satu tarif tetap per pair dan sisi, dari snapshot bertanggal | Mudah. Tidak mencerminkan suku bunga yang berubah besar sejak 2019. Bila memakai tarif −5,7, long EURUSD ditolak di contoh Bab 4 |
| **B. Model selisih suku bunga bank sentral + markup broker** | Mengikuti perubahan suku bunga. Butuh data suku bunga dan pencocokan dengan snapshot swap; ketepatannya belum diuji |
| C. Tanpa model | Konfigurasi swap penuh tidak bisa diuji di histori |

**Saran: B sebagai arah, angkanya dikunci di P0B-05 sebelum histori dibuka.** Bila B tidak cocok dengan snapshot, owner memilih lagi. Pertanyaan ini tidak menahan P0B-04, tetapi menahan P0B-05.

### S6. Lima lapisan, keluarga sinyal, skala, dan ambang

| Butir | Usulan | Opsi lain |
|---|---|---|
| S6a. Keluarga | EWMAC masuk `trend_following`. Nama keluarga lain di config tetap ada, belum dipakai | Susun ulang daftar keluarga sekarang. Dua nama di config (`event_gate`, `invalidation_gate`) sebenarnya gerbang, bukan forecast |
| S6b. Skala | ±20, pengali 4,1 (dari sumber sekunder) | Skala lain, misalnya hanya −1/0/+1 |
| S6c. Ambang | 0,000001 | 5 seperti config sekarang. Entry tertunda sampai tren kuat, jadi strateginya berbeda |
| S6d. Regime | Pengali ukuran = 1, belum memengaruhi posisi | Aktifkan pengali regime sekarang. Butuh definisi dan percobaan tambahan |
| S6e. Hari ABSTAIN | Tidak menutup posisi. Exit hanya karena arah berganti, SL, atau timeout | Tutup posisi saat ABSTAIN. Strateginya berubah |

**Lapisan yang dipakai strategi ini (usulan):** lapisan 3 (EMA dan ATR), lapisan 4 (kalender dan biaya sebagai gerbang), lapisan 5 (keputusan). Lapisan 1 netral. Lapisan 2 tidak dipakai.

**Saran: terima S6a sampai S6e.** S6e perlu ditulis tegas, karena penggabung forecast di kode tidak menyimpan arah sebelumnya.

### S7. Apakah rumus Discovery harus selesai sebelum P0B-04?

| Opsi | Akibat |
|---|---|
| **A. Pindahkan ke P0B-08** | P0B-04 tidak tertahan. Discovery tetap wajib di P0-B (`FR-RESEARCH-02`, `-16`, `-17`) |
| B. Putuskan sekarang | Semua sisa `OD-17` tertutup, tetapi P0B-04 menunggu lebih lama |

**Saran: A.** EWMAC memakai tujuh pair tetap (`OD-01`), jadi tidak butuh Discovery. Yang pindah hanya waktunya, bukan requirement-nya.

### S8. Apa yang dilakukan bila sampel tidak cukup?

Harus dijawab sebelum histori dibuka. Estimasi proposal, semuanya `UNVERIFIED`: sekitar 239 trade, sedangkan edge 0,10 butuh 785 trade untuk peluang deteksi 80%. Peluang deteksi dengan data yang ada 15–34%.

| Opsi | Akibat |
|---|---|
| **A. Terima `INCONCLUSIVE`** | Jujur dan murah. P1 tetap tertutup kecuali owner memutuskan lain |
| B. Tambah histori sebelum 2019 dari provider lain | Sampel bertambah. Butuh provider baru, kalender lama, dan pemeriksaan data |
| C. Tambah strategi kedua | Bukan menambah bukti untuk EWMAC; menambah percobaan |

**Saran: A.** B bisa diusulkan terpisah sebelum pra-registrasi. Parameter tidak boleh diubah karena hasilnya `INCONCLUSIVE`.

### S9. Apakah P0B-04 dikecualikan dari uji mutasi?

| Opsi | Akibat |
|---|---|
| **A. Ya, diganti R1–R4 oleh pemeriksa independen** | R1: tiap baris `LOCKED` punya rujukan keputusan. R2: skrip dijalankan ulang, angkanya sama. R3: tidak ada angka dari histori harga. R4: aturan bisa dihitung tanpa tafsiran |
| B. Tidak | Batch tidak bisa selesai, karena tidak ada kode untuk dimutasi |

**Saran: A.** Hanya untuk P0B-04.

---

## C. Ketergantungan antar-jawaban

- **S3, S4, dan S5 saling mengikat.** Ketiganya bersama-sama menentukan trade mana yang lolos di histori.
- **S6c mengubah strategi.** Ambang 5 bukan setelan kecil.
- P0B-04 butuh S1–S4 dan S6–S9. P0B-05 butuh S5.
- Tidak ada jawaban di sini yang mengisi ambang statistik (`OD-08`) atau membuktikan strategi untung.

## D. Format jawaban

```text
S1: A / B
S2: A / B (baris dan nilai baru) / C
S3: A / B / C
S4: A / B / C
S5: A / B / C / jawab nanti di P0B-05
S6a–S6e: terima / ubah (sebut butirnya)
S7: A / B
S8: A / B / C
S9: A / B
```

---

## E. Keputusan owner (27 Desember 2026)

Dicatat sebagai `K-48` di [`ROADMAP.md`](../roadmap/ROADMAP.md); menutup `OD-17` untuk spesifikasi strategi dan `OD-21` di PRD Bab 15.2. Teks di bawah adalah keputusan owner yang mengikat.

- **S1: A.** P0-B dimulai dengan satu strategi, EWMAC 16/64 harian.
- **S2: B.** Aturan kandidat dikunci sebagai hipotesis v1, dengan klarifikasi:
  1. Batas entry long `mid + 0,25 ATR` adalah harga beli maksimum; batas entry short `mid − 0,25 ATR` adalah harga jual minimum. Keduanya dapat langsung marketable jika quote memenuhi batas. Ini bukan strategi menunggu pullback; spesifikasi harus menyebutkan semantik ini eksplisit.
  2. Ambang arah `0,000001` diterapkan pada forecast yang sudah dinormalisasi, bukan selisih EMA mentah. Nilai mentah berbeda skala antar-pair (mis. EURUSD vs USDJPY). Ambang ini hanya epsilon untuk mendeteksi arah yang benar-benar berubah, bukan filter kekuatan tren.
  3. Semua parameter tetap merupakan hipotesis yang belum terbukti. Perubahan setelah pra-registrasi dihitung sebagai trial baru.
- **S3: A.** Total biaya maksimal `0,2 × ATR`, termasuk swap. Angka ini adalah asumsi eksperimen v1 berlabel `UNVERIFIED` (bergantung asumsi Sharpe 0,24 dan holding ~70 malam yang belum tervalidasi), bukan batas optimal yang terbukti. Komponen biaya yang tidak diketahui menyebabkan penolakan trade.
- **S4: A.** Swap penuh menjadi konfigurasi utama. Swap nol menjadi konfigurasi dan trial terpisah.
- **S5: Tunda ke P0B-05.** Model selisih suku bunga bank sentral ditambah markup broker boleh diteliti sebagai kandidat, tetapi belum dikunci. Model harus selesai, dibekukan, dan dibandingkan dengan snapshot swap broker sebelum histori dibuka.
- **S6a–S6e: Terima**, dengan ambang S6c mengikuti klarifikasi pada S2 butir 2. Regime multiplier tetap 1 (belum menjadi filter entry atau pengubah posisi); ABSTAIN tidak menutup posisi yang sudah terbuka.
- **S7: A.** Spesifikasi Market Discovery dikerjakan pada P0B-08. Requirement Discovery P0-B tidak dihapus atau diturunkan fasenya.
- **S8: A.** Hasil `INCONCLUSIVE` diterima sebagai hasil sah. Tidak boleh mengubah parameter atau menambah strategi hanya untuk mengejar PASS. Promosi strategi tetap tertutup jika bukti statistik tidak cukup. Pembukaan UI dan pekerjaan platform P1 mengikuti gerbang kesiapan masing-masing, bukan otomatis ditutup hanya karena hasil EWMAC `INCONCLUSIVE`.
- **S9: A.** Setujui pengecualian uji mutasi khusus P0B-04 karena batch ini hanya dokumen. Penggantinya adalah R1–R4 yang dilakukan dan diverifikasi pemeriksa independen sebelum batch dinyatakan selesai. Pengecualian ini hanya berlaku untuk P0B-04, bukan alasan menghapus uji mutasi dari batch Critical lain.

**Batas keputusan:** persetujuan ini mengunci hipotesis dan aturan pengujian, bukan menyatakan EWMAC 16/64 memiliki edge, bukan Statistical PASS, dan bukan izin live trading. S5 tidak menahan P0B-04; P0B-04 tetap Critical dan wajib lewat validasi independen R1–R4. `P0B-05` tetap menunggu keputusan dan bukti model swap historis.
