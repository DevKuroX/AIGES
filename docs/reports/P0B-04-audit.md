# Laporan Audit — Batch P0B-04 (PR #130)

| Field | Nilai |
|---|---|
| PR | [#130](https://github.com/DevKuroX/AIGES/pull/130) (`feat/p0b-04-b01-strategy-spec` → `main`) |
| SHA dasar | `e036793` |
| SHA yang diaudit | `a8707319d7b77912788bde1b82682a6ba5954b5558fd328b90774fb19ac19b75` |
| Auditor | Claude Opus 5.6, sesi terpisah dari penulis (VPS Linux). Modelnya sama dengan penulis |
| Tanggal | 28 Des 2026 WIB |
| CI | 4 job hijau di SHA yang diaudit (run [`52179329970`](https://github.com/DevKuroX/AIGES/actions/runs/52179329970)) |
| Verdict | R1 `PASS` · R2 `PASS` · R3 `PASS` · **R4 `FAIL`** |
| Keputusan | **Dikembalikan.** PR tidak di-merge, batch kembali `Berjalan` |
| Audit ulang | SHA `91a34c3`: R1 baris yang berubah `PASS` · **R4 `FAIL`** (Bab 9) |

Auditor tidak mengubah spesifikasi, PRD, kode, atau config. Histori harga, DB, dan Exness tidak dibuka.

## 1. Pemeriksaan umum

| Butir | Hasil |
|---|---|
| Lingkup | 9 file, semuanya di `Touches` atau file batch itu sendiri. PRD, kode, dan config tidak berubah |
| `PROPOSED` tersisa | 0 (`grep -c PROPOSED docs/research/strategies/ewmac-16-64-v1.md`) |
| Test, fmt, clippy | Tidak dijalankan ulang di mesin auditor, karena tidak ada kode yang berubah. CI hijau |
| `roadmap-status`, `secret-scan --ref HEAD` | `ROADMAP_STATUS_OK`; secret-scan 0 temuan, dijalankan di commit audit |

## 2. R1: dasar setiap baris — `PASS`

Rujukan dibuka satu per satu: PRD v0.22, ROADMAP v1.41, dan catatan S1–S9 Bagian B dan E. Kolom terakhir menunjuk temuan bila aturannya cocok tetapi belum lengkap.

| ID | Rujukan | Isi rujukan | Hasil | Temuan |
|---|---|---|---|---|
| L-01 | `OD-01` | Tujuh forex major yang sama | Cocok | — |
| L-02 | `OD-01` | H1 bid/ask Exness (demo) mulai 2019-03-25 | Cocok | — |
| L-03 | K-26 | 00:00 UTC; jam Minggu digabung ke Senin | Cocok | — |
| L-04 | `FR-RESEARCH-04`, K-27 | Tanpa data masa depan; versi yang diketahui saat bar dipakai | Cocok | — |
| L-05 | K-48 S2 | Mid per bar H1 untuk close, high, low; high tertinggi, low terendah | Cocok | A3 |
| L-06 | K-48 S2 | EMA 16 dan 64, α = 2/(N+1), nilai awal close pertama | Cocok | — |
| L-07 | K-48 S2, S6b | ÷ volatilitas EWMA 32 hari × 4,1, batas ±20; ukuran tidak mengikuti sinyal | Cocok | — |
| L-08 | K-48 S2 | 300 bar; entry pertama menunggu pergantian pertama | Cocok | — |
| L-09 | K-48 S2 | 00:00 UTC hari bursa berikutnya; bar Jumat diputuskan Senin | Cocok | — |
| L-10 | K-48 S2 klarifikasi 2, S6c | 0,000001 pada forecast ternormalisasi; di bawahnya arah bertahan | Cocok | — |
| L-11 | K-48 S2 | Saat arah berganti, satu kali per pergantian | Cocok | — |
| L-12 | K-48 S2, `FR-RESEARCH-22` | Posisi ditutup, lalu arah baru dinilai; event exit bertimestamp | Cocok | A7 |
| L-13 | K-48 S2, `FR-RISK-15` | Tanpa TP; jenis exit signal reversal | Cocok | — |
| L-14 | K-48 S2, `FR-RISK-06` | Mid ∓ 4 × ATR; SL tidak digeser | Cocok | — |
| L-15 | K-48 S2 | Tidak masuk lagi sampai arah berganti | Cocok | — |
| L-16 | K-48 S2 klarifikasi 1 | Beli maksimum / jual minimum mid ± 0,25 ATR, boleh langsung terisi; 24 jam | Cocok | A4, A7 |
| L-17 | K-48 S2, `SAKSI-C09` | 250 hari bursa sejak waktu keputusan | Cocok | A7 |
| L-18 | K-48 S2 | Rumus TR, pembagi 20, rata-rata 20 TR pertama | Cocok | — |
| L-19 | `FR-RISK-02`, `FR-RISK-06` | Ukuran dari risk budget; SL lebar = `REJECT` | Cocok | — |
| L-20 | `SAKSI-C01`–`C04`, `C11` | Limit sampai expiry, latency, SL dulu, event exit | Cocok | — |
| L-21 | K-48 S3 | Total ≤ 0,2 × ATR termasuk swap, `UNVERIFIED` | Cocok | — |
| L-22 | K-48 S3 | Komponen tidak diketahui = ditolak | Cocok | — |
| L-23 | K-48 S3 | Ask − bid saat keputusan, satu kali. Rujukan juga menulis sumbernya: quote akun | Cocok | A6 |
| L-24 | K-48 S3 | Per sisi, model berversi, 0,5 bps `UNVERIFIED`, cadangan khusus gerbang | Cocok | — |
| L-25 | K-48 S3 | Per lot per sisi ke satuan harga | Cocok | — |
| L-26 | K-48 S3, K-49 (3) | Sisi yang dibayar × 70 malam; yang diterima nol; satuan wajib terbukti | Cocok | A6 |
| L-27 | K-48 S4, `FR-RESEARCH-23` | Swap penuh utama; swap nol trial terpisah | Cocok | — |
| L-28 | K-48 S5 | Ditunda ke P0B-05, dibekukan sebelum histori dibuka. Kalimat penolakan tanpa model berasal dari S3, bukan S5 | Cocok | — |
| L-29 | K-48 S6a | `trend_following` | Cocok | — |
| L-30 | K-48 S6d | Pengali 1, bukan filter | Cocok | — |
| L-31 | K-48 S6e | ABSTAIN tidak menutup posisi | Cocok | — |
| L-32 | K-48 S7 | Discovery di P0B-08; pair tetap | Cocok | — |
| P-01 | K-49 (1) | EWMA kuadrat selisih close tanpa rata-rata. α = 2/33 sesuai EWMA 32 hari | Cocok | — |
| P-02 | K-49 (1) | TR pertama tidak dihitung | Cocok | — |
| P-03 | K-49 (1) | Hanya `FRESH` di bid dan ask; 300 bar layak | Cocok | — |
| P-04 | K-49 (1) | Umur quote di kedua sisi, > 1 jam `ABSTAIN`, arah tersimpan tetap | Cocok | A2 |
| P-05 | K-49 (1) | Arah pertama keadaan awal; tepat di ambang menentukan arah | Cocok | — |
| P-06 | K-49 (2) | Per strategi, instrumen, `reversal_id`; akun saling lepas | Cocok | — |
| P-07 | K-49 (1) | Hari ke-0; 00:00 UTC hari bursa ke-250; kalender dibekukan | Cocok | — |
| P-08 | K-49 (1) | Long ke bawah, short ke atas; tick dari metadata valid | Cocok | A1 |
| P-09 | K-49 (1) | Mid saat keputusan untuk label | Cocok | — |
| P-10 | K-49 (3) | Rumus slippage dan komisi; satuan swap tidak diketahui = `REJECT` | Cocok | A5 |

### Empat uraian penulis atas K-49

| Uraian | Penilaian |
|---|---|
| Isi `reversal_id` | **Akibat K-49.** Kunci strategi, instrumen, dan `reversal_id` butuh identitas yang unik per pergantian. Isinya tidak mengubah trade mana yang masuk |
| Tidak masuk lagi sesudah order hangus, SL, dan timeout | **Akibat K-48 S2.** "Satu kali per pergantian" mencakup ketiganya; untuk SL juga ditulis langsung (L-15) |
| Tick tidak valid = `ABSTAIN_INSUFFICIENT_DATA` | **Labelnya akibat requirement:** kandidat wajib punya entry dan SL (`FR-RESEARCH-07`), dan data yang cacat memakai label itu (`FR-RESEARCH-09`). **Nasib arah tersimpan dan posisi terbuka belum diputuskan siapa pun** (A1) |
| Satuan swap tidak diketahui menolak kedua sisi | **Akibat K-49 (3).** Kalimatnya tidak mengecualikan sisi mana pun. K-48 S3 menghitung swap yang diterima sebagai nol, tetapi K-49 lebih baru dan lebih khusus |

## 3. R2: angka bisa diulang — `PASS`

Skrip diambil langsung dari Lampiran proposal. Python 3.12.3, `numpy` 2.5.5, venv di luar repo.

```text
rho1=0.998049 pergantian/tahun=5.17 tahun=6.60 trade=239
butuh: (0.05) 3140/4203  (0.1) 785/1051  (0.15) 349/467  (0.2) 197/263
korelasi 0: 239, 34%   0.1: 149, 23%   0.3: 85, 15%   d=0.106   batas biaya=0.192 ATR
modal vol 6%: 1840/2406/3538   8%: 2453/3208/4717   10%: 3066/4009/5896
normal SL 3/4/6: 30.0% / 9.8% / 0.2%   rata-rata 45/47/47  median 26/29/29  >250 hari 0.8-0.9%
t5     SL 3/4/6: 36.3% / 15.3% / 1.5%  rata-rata 45/48/48  median 25/29/30  >250 hari 0.8-0.9%
median 0.3407  p99 1.4464  max 2.2709
```

Semuanya sama dengan tabel proposal; modal di proposal dibulatkan ke atas ke ratusan. Contoh biaya proposal Bab 4 juga cocok (0,029; 0,196; 0,557; 0,364 ATR).

Bab 7 spesifikasi dihitung ulang dengan `Decimal`: batas 1,171875 dan 1,168125 menjadi 1,17187 dan 1,16813; SL 1,14000 dan 1,20000; slippage 0,000117; swap 0,001260 dan 0,003990; rasio 0,1969 (lolos) dan 0,5609 (`REJECT`). Semua cocok.

## 4. R3: asal parameter — `PASS`

| Parameter | Asal |
|---|---|
| EMA 16/64, posisi biner, tanpa TP | Arah owner 18 Des 2026 dari literatur ([catatan](../dev-notes/2026-12-18-baseline-strategy-decisions.md) BS-02), sebelum PoC data Exness (20 Des) |
| Pengali 4,1, batas ±20 | Carver lewat QuantConnect. Halamannya dibuka: "forecast scalar value of 4.1", batas [-20, 20] |
| Batas biaya 0,2 ATR | Sepertiga hasil harapan dengan Sharpe 0,24. Ringkasan buku Carver dibuka: rata-rata 0,24 dan aturan sepertiga ada |
| 70 malam | 260 / 5,17 = 50 hari bursa dari harga acak, ditambah akhir pekan |
| SL 4 ATR | Pilihan owner 25 Des 2026; pembandingnya harga acak |
| Ambang 0,000001, timeout 250 hari | Usulan penulis; diperiksa dengan harga acak |
| EWMA 32, ATR 20, 300 bar, 0,25 ATR, 24 jam, umur quote 1 jam, slippage 0,5 bps | Usulan penulis atau nilai umum, dikunci owner. Tidak ada jejak pemilihan dari histori |

Batas verdict ini: tidak ada parameter yang dipilih dari histori harga atau hasil uji **proyek ini**. Angka 4,1 dan 0,24 tetap berasal dari pengujian pasar milik penulis buku. K-48 S3 sudah menandai 0,2 sebagai `UNVERIFIED` karena bergantung pada Sharpe itu.

## 5. R4: aturan bisa dihitung tanpa tafsiran — `FAIL`

Implementasi referensi ditulis dari teks spesifikasi (Lampiran). Auditor sudah membaca proposal dan K-48 untuk R1, jadi titik yang jawabannya hanya ada di sana tetap dihitung sebagai tebakan.

**Lulus tanpa tebakan: 29 cek.** Bar layak ke-299, 300, 301; bar `GAP`; pergantian arah; ambang tepat dan di bawahnya; EMA, volatilitas, dan ATR; quote berumur 0, 1 jam, dan 1 jam 1 detik; pembulatan long dan short; biaya tepat 0,2 ATR dan sedikit di atasnya; swap; dua akun dengan satu ditolak; SL; order hangus; timeout hari ke-250; larangan masuk lagi. Ambang diuji langsung pada fungsi penentu arah, bukan lewat deret harga.

**Harus menebak: 9 titik.** Input sama, hasil berbeda:

| # | Baris | Tafsir A | Tafsir B | Hasil A / B | Temuan |
|---|---|---|---|---|---|
| G1 | P-08; Bab 6 langkah 2, 5, 6 | Tick diperiksa sebelum langkah 5: arah tetap, dicoba lagi besok | Langkah 5 sudah jalan: posisi ditutup, arah berubah, pergantian hilang | Posisi tetap terbuka dan sinyal terbit besok / posisi tertutup dan tidak ada sinyal | A1 |
| G2 | P-04, "close bid/ask H1 terakhir" | Satu bar yang punya kedua sisi | Bar terakhir masing-masing sisi | Mid 1,1691 / mid 1,1706 dengan spread negatif | A2 |
| G3 | L-05, jam H1 yang hanya punya satu sisi | Jam itu dilewati | Bar harian tidak layak | Close 1,17 terpakai / bar dibuang | A3 |
| G4 | L-16, P-06; quote tepat 24 jam = waktu keputusan berikutnya | Quote mengisi order dulu | Order dibatalkan dulu | Satu trade / tidak ada trade | A4 |
| G5 | P-10, "kurs saat keputusan" | Mid | Ask | Lolos / `REJECT` | A5 |
| G6 | L-23, "Ask − bid saat keputusan" | Quote sinyal | Quote akun yang dinilai | Lolos / `REJECT` | A6 |
| G7 | L-12, L-17; berganti tepat di hari ke-250 | Timeout | `signal_reversal` | Kategori hasil berbeda | A7 |
| G8 | Bab 6 langkah 5, "untuk posisi terbuka" | Event exit selalu terbit | Hanya bila ada posisi | 1 event / 0 event | A7 |
| G9 | L-16, harga tepat di batas | Terisi | Belum terisi | Terisi / belum | A7 |

## 6. Temuan

Semuanya celah spesifikasi, bukan bug kode, jadi dicatat di laporan ini dan tidak di `bug_finding.md`. Kalimat di bawah adalah usulan auditor. **Owner menyetujui usulan A1 s.d. A5 pada 28 Des 2026 (WIB)**, sesudah audit ini. Persetujuan itu tidak mengubah verdict R4: spesifikasi di SHA yang diaudit tetap `FAIL`.

| ID | Severity | Masalah | Usulan kalimat | Butuh owner |
|---|---|---|---|---|
| P0B-04-A1 | High | Tick tidak valid saat arah berganti. Posisi lama bisa ditutup tanpa pengganti, atau tetap terbuka | P-08 dan langkah 2: "Tick diperiksa di langkah 2. Tick tidak valid diperlakukan seperti P-04: arah tersimpan tidak berubah, tidak ada event exit, dan pergantian diproses pada keputusan layak berikutnya." | Ya |
| P0B-04-A2 | Medium | Quote bila satu sisi hilang. Pada keputusan Senin, quote berasal dari jam Minggu, yang tidak ikut pemeriksaan `FRESH` bar Jumat | P-04: "Pada data bar, quote diambil dari bar H1 terakhir yang selesai dan punya close bid dan ask. Quote dengan bid ≥ ask tidak layak (`SAKSI-C14`)." | Ya |
| P0B-04-A3 | Medium | Bar harian bisa `FRESH` walau satu jam hilang di satu sisi (kelonggaran `P0A-21-A10`). Mid jam itu tidak bisa dihitung | L-05: "Bila ada jam H1 yang hanya punya satu sisi, bar harian itu tidak layak (P-03)." | Ya |
| P0B-04-A4 | Medium | Pada data bar selalu ada quote tepat 24 jam sesudah keputusan, dan waktunya sama dengan keputusan berikutnya | L-16: "Batas 24 jam inklusif (`SAKSI-C02`). Quote yang waktunya sama dengan keputusan berikutnya diproses untuk order lama lebih dulu, baru langkah 5." | Ya |
| P0B-04-A5 | Medium | Sisi kurs konversi komisi. Tidak berpengaruh bila komisi nol | P-10: "Kurs konversi memakai sisi bid/ask sesuai arah konversi (`SAKSI-C08`). Kurs tidak ada atau lebih tua dari 1 jam = biaya tidak diketahui." | Ya |
| P0B-04-A6 | Medium | Sumber spread dan swap ada di tabel K-48 S3, tetapi tidak ikut disalin | L-23: "Dari quote akun yang dinilai." L-26: "Berjalan maju: kondisi instrumen akun saat keputusan." | Tidak, sudah ada di K-48 S3 |
| P0B-04-A7 | Low | Tiga detail yang jawabannya hanya ada di kontrak SAKSI | L-17: "Timeout tanpa latency, event exit sesudah latency (`SAKSI-C09`, `C11`)." Langkah 5: "Event exit terbit untuk sinyal sebelumnya tanpa melihat posisi akun; tanpa posisi dicatat tidak berlaku (`FR-RESEARCH-22`)." L-16: "Harga tepat di batas belum mengisi (`SAKSI-C02`)." | Tidak, mengikuti requirement |

**Catatan untuk P0B-06.** Dengan `float`, contoh SL di Bab 7 menjadi 1,13999, bukan 1,14000, karena pembulatan ke bawah. Harga dan pembulatan tick perlu aritmetika desimal.

## 7. Yang tidak dibuktikan

- Kata-kata asli owner untuk K-49. Yang diperiksa adalah barisnya di ROADMAP, dan baris itu ditulis penulis spesifikasi.
- Seberapa sering A2 dan A3 terjadi di data asli, karena DB tidak dibuka.
- Perilaku bila `LOCKOUT` mulai saat order masih menunggu. Tidak disimulasikan dan tidak diatur spesifikasi.
- Fill dengan latency, slippage exit, dan ukuran posisi. Simulasi R4 memakai latency nol.
- Buku Carver tidak dibaca; hanya halaman ringkasan dan QuantConnect.
- Edge strategi. Audit ini tidak menilainya.

## 8. Langkah berikutnya

1. Owner memutuskan A8–A12 (Bab 9.4).
2. Penulis mencatat keputusan itu di ROADMAP dan memperbaiki spesifikasi, termasuk A13.
3. Pemeriksa mengulang R4 dan bagian R1 yang berubah, di sesi yang bukan penulis.

`P0B-06` tetap belum boleh mulai: B-01 belum selesai, dan `P0A-21-A5`, `-A7`, `-A9` masih terbuka.

## 9. Audit ulang di `91a34c3`

| Field | Nilai |
|---|---|
| SHA yang diaudit | `91a34c3cd9c49447da5441c2811a1edc4be48b59ac0dac877a8edc0485fb7ab6` |
| Tanggal | 28 Des 2026 WIB |
| CI | 4 job hijau di SHA itu (run [`52223629727`](https://github.com/DevKuroX/AIGES/actions/runs/52223629727)) |
| Verdict | R1 baris yang berubah `PASS` · R2 dan R3 tidak diulang · **R4 `FAIL`** |

R2 dan R3 tetap berlaku: Bab 7 sampai 9 spesifikasi tidak berubah, dan tidak ada parameter strategi baru. Batas umur kurs 1 jam berasal dari K-50.

**Batas independensi.** Kalimat A1–A7 ditulis auditor ini, lalu disalin penulis. Satu celah baru (A11) berasal dari kalimat A2 itu sendiri.

### 9.1 R1 baris yang berubah — `PASS`

- K-50 memuat kalimat A1–A5 persis seperti usulan yang disetujui owner.
- L-05, L-16, L-17, L-23, L-26, P-03, P-04, P-08, P-10, Bab 4.5, serta Bab 6 langkah 2 dan 5 memuat isi A1–A7. Bedanya hanya bentuk rujukan. Tidak ada nilai lain yang berubah.
- **Koreksi atas Bab 2, L-12.** Baris itu dulu dinilai cocok tanpa catatan selain A7. K-48 S2 menulis "posisi **ditutup**, lalu arah baru dinilai Risk Engine"; spesifikasi menulis "event exit **diterbitkan** lebih dulu". Akibat beda itu terlewat di audit pertama dan sekarang menjadi A8.

### 9.2 R4 — `FAIL`

**G1–G9 dari audit pertama selesai.** Kesembilannya sekarang punya satu jawaban dan lulus. Total 43 cek pasti lulus, termasuk fill, event exit, dan timeout dengan latency 0 dan 500 ms. Hasil G7 sama dengan `tests/saksi_reference/ref_core.py` yang dijalankan pada kasus yang sama.

**Masih harus menebak: 5 titik.** Input sama, hasil berbeda:

| # | Baris | Tafsir A | Tafsir B | Hasil A / B | Temuan |
|---|---|---|---|---|---|
| H1 | L-12, Bab 6 langkah 7 | Posisi lama dianggap sudah ditutup (K-48 S2) | Posisi lama masih dihitung, karena event exit belum tereksekusi (`SAKSI-C12`) | `ALLOW` / `REJECT` | A8 |
| H2 | Bab 6 langkah 2, `WARM_UP` tidak disebut | Seperti P-04 | Seperti `LOCKOUT`: arah berganti, sinyal ditahan | Sinyal terbit besok / pergantian hilang dan posisi lama tertutup | A9 |
| H3 | L-16, `LOCKOUT` mulai saat order menunggu | Order tetap berlaku | Order dibatalkan | Terisi / tidak terisi | A10 |
| H4 | P-04, quote terakhir bid ≥ ask | Keputusan `ABSTAIN` | Quote itu disaring (`SAKSI-C14`), pakai quote sah sebelumnya | Tidak ada keputusan / mid 1,1691 | A11 |
| H5 | L-23, quote akun berumur 3 jam | Dipakai | Biaya tidak diketahui | `ALLOW` / `REJECT` | A12 |

H1 memakai angka `master_rules.tier1_exploratory_v0_2.toml`: risiko 1% per trade dan batas hard 5%. Kasusnya lima posisi terbuka, satu di antaranya di pair yang berbalik arah.

### 9.3 Delapan pertanyaan penulis

| No. | Pertanyaan | Penilaian |
|---|---|---|
| 1 | `LOCKOUT` saat order menunggu | **Belum diatur** (A10) |
| 2 | `LOCKOUT` tepat saat arah berganti | Terjawab. Event exit terbit di langkah 5, sebelum Event Gate di langkah 7. Sinyal saat `LOCKOUT` tidak eksekutabel (`FR-EVENT-03`). Besoknya arah tidak berganti, jadi tidak ada jalur mencoba lagi. Ditulis tegas di A10 |
| 3 | `WARM_UP` | **Belum diatur** (A9) |
| 4 | Bar `FRESH` saat quote atau tick tidak layak | Terjawab. P-03 hanya menyaring menurut kualitas bar, jadi bar itu masuk hitungan |
| 5 | ATR nol; harga nol atau negatif | ATR nol hanya terjadi bila semua close sama, dan itu sudah `ABSTAIN` lewat P-01. SL long nol atau negatif butuh ATR ≥ 25% harga. Tidak perlu aturan strategi; P0B-06 cukup menolak harga yang tidak positif |
| 6 | (a) mid slippage dan quote akun; (b) kualitas bar H1 | (a) Mid sudah didefinisikan di "Arti L-16" sebagai quote sinyal. Quote akun yang tidak ada = L-22. Umurnya **belum diatur** (A12). (b) P-04 tidak mensyaratkan `FRESH`; ditulis tegas di A11 |
| 7 | (a) timeout dan event exit bersamaan; (b) waktu batal order | (a) Terjawab. `SAKSI-C09`: timeout hanya bila belum ada event exit sampai horizon (A13). (b) Tidak berpengaruh. Keputusan berikutnya paling cepat 24 jam kemudian, saat order lama sudah di batas expiry |
| 8 | Bar H1 terakhir bid ≥ ask | **Dua tafsir** (A11) |

### 9.4 Temuan baru

Semuanya celah spesifikasi, bukan bug kode. Kalimat di bawah adalah **usulan auditor dan belum diputuskan owner**.

| ID | Severity | Masalah | Usulan kalimat | Butuh owner |
|---|---|---|---|---|
| P0B-04-A8 | High | Kena setiap akun yang masih memegang posisi saat arah berganti. Bila posisi lama ikut dihitung, arah baru bisa ditolak atau dikecilkan karena posisi yang sedang ditutup | L-12 dan langkah 7: "Saat arah baru dinilai, posisi lama strategi ini di instrumen yang sama dianggap sudah ditutup (K-48 S2). Posisi itu tidak dihitung dalam exposure, margin, risiko gabungan, dan stres; rugi berjalannya tetap masuk current loss." | Ya, karena bersinggungan dengan `FR-RISK-16` dan `SAKSI-C12` |
| P0B-04-A9 | Medium | `WARM_UP` belum aktif di kode, tetapi requirement-nya sudah ada (`FR-EVENT-09`) | Langkah 2: "`WARM_UP` pada waktu keputusan diperlakukan seperti P-04." | Ya |
| P0B-04-A10 | Medium | Nasib order yang menunggu saat `LOCKOUT` mulai | Langkah 7: "`LOCKOUT` dinilai pada waktu keputusan: event exit tetap jalan, akun tidak membuka order, dan tidak mencoba lagi untuk `reversal_id` itu. `LOCKOUT` yang mulai sesudahnya tidak membatalkan order yang sudah menunggu." | Ya |
| P0B-04-A11 | Medium | Satu quote rusak tepat 00:00 bisa menunda keputusan sehari, padahal `SAKSI-C14` menyaring quote seperti itu | P-04, mengganti kalimat kedua A2: "Quote dengan bid ≥ ask disaring (`SAKSI-C14`); yang dipakai quote sah terakhir, dengan batas umur 1 jam yang sama. Bar H1 `FRESH` atau `GAP` boleh menjadi sumber quote; label lain tidak." | Ya, mengubah kalimat K-50 |
| P0B-04-A12 | Medium | Umur quote akun tidak dibatasi. Hanya terasa saat berjalan maju, karena di histori quote akun dan quote sinyal sama | L-23: "Quote akun yang tidak ada, lebih tua dari 1 jam, atau bid ≥ ask = biaya tidak diketahui untuk akun itu." | Ya |
| P0B-04-A13 | Low | Jawaban no. 7a hanya ada di kontrak SAKSI. Hanya memengaruhi kategori exit, bukan harga | L-17: "Bila event exit dan timeout berlaku pada quote yang sama, event exit yang dicatat (`SAKSI-C09`)." | Tidak, mengikuti requirement |

**Pilihan lain untuk A10:** batalkan order yang menunggu. Itu lebih hati-hati, tetapi SAKSI perlu aturan pembatalan baru. Usulan di atas mengikuti `FR-EVENT-03`, yang melarang sinyal **terbit** saat `LOCKOUT`. Perlindungan order nyata bisa diputuskan terpisah sebelum P2.

### 9.5 Yang tidak dibuktikan

- Seberapa sering H1–H5 terjadi di data asli. DB tidak dibuka.
- Fill dari data H1 tanpa tick. `SAKSI-C02` tidak mengakui fill tanpa bukti quote; itu urusan SAKSI (`OD-15`), bukan spesifikasi ini.
- Tidak ada titik tebakan lain. Dua putaran audit tidak menjamin daftar ini lengkap.

## Lampiran: skrip R4 di `91a34c3`

Skrip dan keluaran audit pertama ada di versi file ini pada commit `9a3c491`. Jalankan `python3 r4c_uji.py` dengan kedua file di folder yang sama. Tanpa dependensi luar.

### Keluaran

```text
ok   bar layak ke-299: ('ABSTAIN_INSUFFICIENT_DATA', 0)
ok   bar layak ke-300 mencatat arah, tidak entry: ('ABSTAIN_NO_SETUP', 1)
ok   bar ke-301, arah tetap: ABSTAIN_NO_SETUP
ok   bar GAP (ask) tidak dihitung: ('ABSTAIN_INSUFFICIENT_DATA', 301, 1)
ok   pergantian arah sesudah GAP: ('SIGNAL_CANDIDATE', -1, -1, 1)
ok   ambang: [-1, 1, 1, -1]
ok   ambang tanpa arah sebelumnya: 0
ok   volatilitas dan EMA dihitung terpisah: (True, True)
ok   ATR: rata-rata 20 TR pertama lalu Wilder: 1.05
ok   volatilitas nol tidak layak: None
ok   quote umur 0, 1 jam, 1 jam 1 detik: [True, True, False]
ok   contoh Bab 7: [Decimal('1.17187'), Decimal('1.16813'), Decimal('1.1400'), Decimal('1.2000')]
ok   SL tidak pas tick: long turun, short naik: [Decimal('1.14000'), Decimal('1.14001')]
ok   contoh swap Bab 7: ['ALLOW', 'REJECT:batas_biaya']
ok   biaya tepat 0,2 ATR, lalu sedikit di atas: ['ALLOW', 'REJECT:batas_biaya']
ok   swap diterima dihitung nol: ALLOW
ok   satuan swap tidak diketahui, kedua sisi: ['REJECT:biaya_tidak_diketahui', 'REJECT:biaya_tidak_diketahui']
ok   satuan tidak diketahui, konfigurasi swap nol: ALLOW
ok   dua akun, A ditolak: (['B'], 1)
ok   fill langsung, short di bid: (Decimal('0.99995'), datetime.datetime(2031, 3, 4, 0, 0))
ok   SL tepat tersentuh sisi ask: SL
ok   sesudah SL dan ditolak: tidak masuk lagi: ('ABSTAIN_NO_SETUP', {}, {})
ok   order hangus sesudah 24 jam: ({}, {}, 'HANGUS')
ok   sesudah hangus: tidak masuk lagi: ('ABSTAIN_NO_SETUP', {})
ok   hari ke-249 masih terbuka: 1
ok   timeout hari bursa ke-250: ('timeout', True, 'ABSTAIN_NO_SETUP')
ok   sesudah timeout: tidak masuk lagi: ('ABSTAIN_NO_SETUP', {})
ok   quote basi saat berganti: ('ABSTAIN_INSUFFICIENT_DATA', 1)
ok   pergantian diproses pada keputusan layak berikutnya: ('SIGNAL_CANDIDATE', -1)

G1-G9 SESUDAH K-50
ok   G1 tick tidak valid: posisi tetap, sinyal terbit besok: ('ABSTAIN_INSUFFICIENT_DATA', 1, 'SIGNAL_CANDIDATE', 2)
ok   G2 bar terakhir yang punya dua sisi: (Decimal('1.1690'), Decimal('1.1692'))
ok   G3 jam satu sisi: bar tidak layak: (False, 0)
ok   G4 quote tepat 24 jam mengisi order lama di limit, lalu ditutup: (True, ['signal_reversal'])
ok   G5 kurs ask; kurs lebih tua dari 1 jam: ['REJECT:batas_biaya', 'REJECT:biaya_tidak_diketahui']
ok   G6 spread akun; quote akun tidak ada atau bid >= ask: ['REJECT:batas_biaya', 'REJECT:biaya_tidak_diketahui', 'REJECT:biaya_tidak_diketahui']
ok   G7 hari ke-250, sama dengan ref_core SAKSI: ['signal_reversal', 'timeout', 'signal_reversal']
ok   G8 event exit terbit, dicatat tidak berlaku: [False]
ok   G9 tepat di batas belum mengisi; tembus 1 tick mengisi di limit: (0, True)

PERTANYAAN PENULIS YANG SUDAH TERJAWAB
ok   no. 4: bar FRESH tetap masuk hitungan saat quote/tick tidak layak (P-03): 2
ok   no. 2: LOCKOUT saat berganti, exit jalan, tidak ada order, tidak ada jalur ulang: ('SIGNAL_CANDIDATE', 'signal_reversal', {}, 'ABSTAIN_NO_SETUP')
ok   no. 7b: keputusan berikutnya tidak pernah sebelum expiry: True
ok   no. 7b: batal saat keputusan atau sesudah latency, hasil sama: True
ok   no. 5: ATR nol hanya bila semua close sama, jadi volatilitas nol dan ABSTAIN (P-01): (Decimal('0'), None, True, True)

TAFSIR GANDA (input sama)
H1 arah berganti, posisi lama belum tereksekusi keluar saat Risk Engine menilai
     A: ALLOW
     B: REJECT:risiko_gabungan
     BERBEDA
H2 arah berganti saat WARM_UP
     A: ('ABSTAIN_INSUFFICIENT_DATA', 'posisi lama terbuka=1', 'besoknya', 'SIGNAL_CANDIDATE')
     B: ('SINYAL_DITAHAN', 'posisi lama terbuka=0', 'besoknya', 'ABSTAIN_NO_SETUP')
     BERBEDA
H3 LOCKOUT mulai saat order menunggu, harga menembus batas
     A: terisi
     B: tidak terisi
     BERBEDA
H4 quote terakhir bid >= ask, quote sah 1 menit sebelumnya
     A: None
     B: (Decimal('1.1690'), Decimal('1.1692'))
     BERBEDA
H5 quote akun berumur 3 jam
     A: ALLOW
     B: REJECT:biaya_tidak_diketahui
     BERBEDA

43 cek pasti lulus; tafsir yang hasilnya berbeda: ['H1', 'H2', 'H3', 'H4', 'H5']
```

### `r4c_ref.py`

```python
"""R4: implementasi referensi auditor untuk ewmac-16-64 v1, ditulis hanya dari teks spesifikasi
(SHA 91a34c3cd9c4). Data buatan. TAF = pilihan tafsir di titik yang teksnya tidak menentukan."""
from decimal import Decimal as D, getcontext, ROUND_FLOOR, ROUND_CEILING
from datetime import datetime as DT, timedelta as TD
getcontext().prec = 50
H, DAY = TD(hours=1), TD(days=1)
EPS, WARM = D("0.000001"), 300
AWAL = dict(H1="A", H2="A", H3="A", H4="A", H5="A")

# ---- 4.1 bar harian, 4.2 indikator (L-05..L-07, L-18, P-01..P-03) ----
def bar_harian(h1, taf):
    """h1: {start: (bid(h,l,c)|None, ask(h,l,c)|None)} -> (high, low, close) mid, atau None."""
    m = []
    for s in sorted(h1):
        b, a = h1[s]
        if b is None or a is None: return None    # L-05, P-03: jam satu sisi = bar tidak layak
        m.append(tuple((x + y) / 2 for x, y in zip(b, a)))
    return (max(x[0] for x in m), min(x[1] for x in m), m[-1][2]) if m else None

class Indikator:
    def __init__(s): s.n = 0; s.v = s.atr = None; s.tr = []
    def tambah(s, h, l, c):
        s.n += 1
        if s.n == 1: s.e16 = s.e64 = c
        else:
            d2 = (c - s.c) ** 2
            s.v = d2 if s.v is None else s.v + D(2) / 33 * (d2 - s.v)
            tr = max(h, s.c) - min(l, s.c)
            if s.atr is None:
                s.tr.append(tr)
                if len(s.tr) == 20: s.atr = sum(s.tr) / 20
            else: s.atr += (tr - s.atr) / 20
            s.e16 += D(2) / 17 * (c - s.e16); s.e64 += D(2) / 65 * (c - s.e64)
        s.c = c
    def forecast(s):
        if not s.v: return None               # P-01: volatilitas nol = tidak layak
        return max(D(-20), min(D(20), (s.e16 - s.e64) / s.v.sqrt() * D("4.1")))

def arah_baru(f, lama):                       # L-10, P-05
    return lama if abs(f) < EPS else (1 if f > 0 else -1)

def bulat(x, tick, arah):                     # P-08
    return (x / tick).to_integral_value(ROUND_FLOOR if arah > 0 else ROUND_CEILING) * tick

# ---- kalender buatan: Senin-Jumat, jam Minggu masuk Senin ----
def hari_bursa(d, libur=()): return d.weekday() < 5 and d not in libur
def maju(d, n, libur=()):
    while n:
        d += DAY
        n -= hari_bursa(d, libur)
    return d
def mundur(d, libur=()):
    d -= DAY
    while not hari_bursa(d, libur): d -= DAY
    return d

# ---- P-04: quote. deret = [(waktu, bid, ask)], tick atau penutupan H1 yang punya kedua sisi ----
def dari_bar(h1): return [(s + H, x[0][2], x[1][2]) for s, x in sorted(h1.items()) if x[0] and x[1]]
def quote_terakhir(deret, t, taf):
    d = [x for x in deret if x[0] <= t]
    if taf["H4"] == "B": d = [x for x in d if x[1] < x[2]]   # H4-B: disaring dulu (SAKSI-C14)
    if not d or t - d[-1][0] > H or d[-1][1] >= d[-1][2]: return None    # tepat 1 jam masih layak
    return d[-1][1:]

# ---- 4.4 dan 5.2: biaya per akun ----
def biaya(akun, arah, bid, ask, atr, taf):
    mid = (bid + ask) / 2                     # mid saat keputusan = quote sinyal (Arti L-16)
    if "quote" in akun:                       # L-23: spread dari quote akun = (umur, bid, ask)
        if akun["quote"] is None: return None                        # L-22
        umur, bid, ask = akun["quote"]
        if bid >= ask: return None                                   # SAKSI-C14, L-22
        if umur > H and taf["H5"] == "B": return None                # H5: umur quote akun tidak diatur
    if akun.get("bps") is None or akun.get("komisi") is None: return None
    kom = 2 * akun["komisi"] / akun["kontrak"]
    if kom and "kurs" in akun:                # P-10: beli USD dengan mata uang kuotasi = ask (SAKSI-C08)
        if akun["kurs"] is None or akun["kurs"][0] > H: return None
        kom *= akun["kurs"][2]
    swap = D(0)
    if akun["konfigurasi"] == "swap_penuh":
        if not akun["satuan_swap_terbukti"]: return None      # P-10, kedua sisi
        tarif = akun["swap"][arah]            # negatif = dibayar
        swap = -tarif * 70 if tarif < 0 else D(0)
    return (ask - bid) + 2 * akun["bps"] * D("0.0001") * mid + kom + swap

def risk(akun, arah, bid, ask, atr, taf, lama=False):
    b = biaya(akun, arah, bid, ask, atr, taf)
    if b is None: return "REJECT:biaya_tidak_diketahui"
    if b / atr > D("0.2"): return "REJECT:batas_biaya"
    if not akun.get("ukuran_ok", True): return "REJECT:ukuran"
    if "forward" in akun:                     # FR-RISK-16, dalam % equity
        fwd = akun["forward"] + (akun["forward_lama"] if lama and taf["H1"] == "B" else 0)
        if fwd + akun["planned"] > akun["hard"]: return "REJECT:risiko_gabungan"   # H1-B: posisi lama dihitung
    return "ALLOW"

# ---- Bab 6: satu instrumen ----
class Mesin:
    def __init__(s, akun, taf=None, libur=(), inst="EURUSD", lat=TD(0), batal_telat=False):
        s.akun, s.taf, s.libur, s.inst = akun, dict(AWAL, **(taf or {})), libur, inst
        s.ind, s.arah, s.log, s.sinyal, s.lat, s.telat = Indikator(), 0, [], [], lat, batal_telat
        s.order, s.posisi, s.selesai, s.dicoba, s.batal = {}, {}, [], set(), {}
    def terima_bar(s, bar):
        """bar = (h1, bid_quality, ask_quality)."""
        layak = bar is not None and bar[1] == bar[2] == "FRESH"
        m = bar_harian(bar[0], s.taf) if layak else None
        if m: s.ind.tambah(*m)                # P-03: masuk hitungan walau quote atau tick hari itu tidak layak
        return m is not None
    def catat(s, t, k, **x): s.log.append((t, k, x)); return k
    def putuskan(s, t, bar_ok, q, tick, warm_up=False, lockout=False):
        if not bar_ok or q is None or tick is None or s.ind.n < WARM:            # langkah 2
            return s.catat(t, "ABSTAIN_INSUFFICIENT_DATA")
        if warm_up and s.taf["H2"] == "A": return s.catat(t, "ABSTAIN_INSUFFICIENT_DATA")   # H2-A: seperti P-04
        f = s.ind.forecast()                                                     # langkah 3
        if f is None: return s.catat(t, "ABSTAIN_INSUFFICIENT_DATA")
        baru = arah_baru(f, s.arah)                                              # langkah 4
        if s.arah == 0 or baru == s.arah: s.arah = baru; return s.catat(t, "ABSTAIN_NO_SETUP")
        s.arah = baru; bid, ask = q; mid = (bid + ask) / 2; atr = s.ind.atr
        for a in list(s.order):                                                  # langkah 5
            if s.telat: s.batal[a] = t + s.lat
            else: s.catat(t, "BATAL", akun=a); del s.order[a]
        if s.sinyal:
            s.catat(t, "EVENT_EXIT", ref=s.sinyal[-1]["id"], berlaku=bool(s.posisi))
            for p in s.posisi.values(): p.setdefault("keluar", t + s.lat)
        if warm_up: return s.catat(t, "SINYAL_DITAHAN")                          # H2-B: seperti LOCKOUT
        sig = dict(id=("ewmac-16-64", "v1", s.inst, t, baru), terbit=t, arah=baru, mid=mid, atr=atr, tick=tick,
                   batas=bulat(mid + baru * atr / 4, tick, baru), sl=bulat(mid - baru * 4 * atr, tick, baru),
                   expiry=t + DAY, horizon=maju(t, 250, s.libur), jenis_exit="signal_reversal")
        s.sinyal.append(sig); s.catat(t, "SIGNAL_CANDIDATE", **sig)              # langkah 6
        for a in s.akun:                                                         # langkah 7
            n = a["nama"]; kunci = (n,) + sig["id"]
            assert kunci not in s.dicoba; s.dicoba.add(kunci)
            r = risk(a, baru, bid, ask, atr, s.taf, lama=any(x[0] == n for x in s.posisi))
            s.catat(t, "RISK", akun=n, hasil=r, event="LOCKOUT" if lockout else "CLEAR")
            if r == "ALLOW" and not lockout: s.order[n, len(s.sinyal)] = dict(sig)   # kunci (akun, nomor sinyal)
        return "SIGNAL_CANDIDATE"
    def tutup(s, a, t, sebab, q):
        p = s.posisi.pop(a); d = p["sig"]["arah"]
        s.selesai.append((a[0], p["masuk"], t, sebab, p["harga"], q[0] if d > 0 else q[1]))
    def quote(s, t, bid, ask, order_saja=False, lockout=False):
        """order_saja: quote pada waktu keputusan, untuk order lama sebelum langkah 5 (L-16)."""
        if bid >= ask: return                 # SAKSI-C14
        for a, p in list(s.posisi.items()):   # urutan referensi SAKSI: SL, event exit, timeout
            if order_saja or p["masuk"] == t: continue
            d = p["sig"]["arah"]
            if (bid <= p["sig"]["sl"]) if d > 0 else (ask >= p["sig"]["sl"]): s.tutup(a, t, "SL", (bid, ask))
            elif t >= p.get("keluar", DT.max): s.tutup(a, t, "signal_reversal", (bid, ask))
            elif t >= p["sig"]["horizon"]: s.tutup(a, t, "timeout", (bid, ask))
        for a, o in list(s.order.items()):
            if t > o["expiry"] or t >= s.batal.get(a, DT.max): s.catat(t, "HANGUS", akun=a); del s.order[a]; continue
            if t < o["terbit"] + s.lat: continue
            if lockout and s.taf["H3"] == "B": s.catat(t, "BATAL_LOCKOUT", akun=a); del s.order[a]; continue
            h = ask if o["arah"] > 0 else bid
            if (o["batas"] - h) * o["arah"] >= o["tick"]:     # harus menembus 1 tick (SAKSI-C02)
                langsung = not o.get("dilihat"); s.posisi[a] = dict(sig=o, masuk=t, harga=h if langsung else o["batas"]); del s.order[a]
            else: o["dilihat"] = True
```

### `r4c_uji.py`

```python
import math
from r4c_ref import *
S = D("0.00005"); T0 = DT(2030, 1, 7)          # Senin; tanggal buatan
def jam(d, mid, h=None, l=None, jam_ke=23, w=D("0.004")):
    x = (mid + w if h is None else h, mid - w if l is None else l, mid)
    return d + jam_ke * H, (tuple(v - S for v in x), tuple(v + S for v in x))
def bar(d, mid, **k): s, v = jam(d, mid, **k); return ({s: v}, "FRESH", "FRESH")
def akun(n="A", **k):
    return dict(dict(nama=n, bps=D("0.5"), komisi=D(0), kontrak=D(100000), konfigurasi="swap_nol",
                     satuan_swap_terbukti=False, swap={1: D(0), -1: D(0)}), **k)
TICK = D("0.00001")
def panas(m, n=300, langkah="0.0001", mid=D("1.17")):
    """n bar layak naik pelan; mengembalikan (hari berikutnya, mid terakhir)."""
    d = T0
    for i in range(n):
        mid += D(langkah); b = bar(d, mid); ok = m.terima_bar(b); t = maju(d, 1)
        m.putuskan(t, ok, (mid - S, mid + S), TICK); d = t
    return d, mid
def langkah(m, d, mid, tick=TICK, b="auto", q="auto", **k):
    """Bar hari d selesai, keputusan di hari bursa berikutnya."""
    b = bar(d, mid) if b == "auto" else b
    ok = m.terima_bar(b); t = maju(d, 1)
    return m.putuskan(t, ok, (mid - S, mid + S) if q == "auto" else q, tick, **k), t
lulus = 0
def cek(nama, dapat, harap):
    global lulus
    assert dapat == harap, f"{nama}: dapat {dapat}, harap {harap}"; lulus += 1; print(f"ok   {nama}: {dapat}")

# --- pasti menurut teks ---
m = Mesin([akun()]); d, mid = panas(m, 298)
cek("bar layak ke-299", (langkah(m, d, mid)[0], m.arah), ("ABSTAIN_INSUFFICIENT_DATA", 0)); d = maju(d, 1)
cek("bar layak ke-300 mencatat arah, tidak entry", (langkah(m, d, mid)[0], m.arah), ("ABSTAIN_NO_SETUP", 1)); d = maju(d, 1)
cek("bar ke-301, arah tetap", langkah(m, d, mid)[0], "ABSTAIN_NO_SETUP"); d = maju(d, 1)
n0 = m.ind.n
cek("bar GAP (ask) tidak dihitung", (langkah(m, d, mid, b=(bar(d, mid)[0], "FRESH", "GAP"))[0], m.ind.n, m.arah), ("ABSTAIN_INSUFFICIENT_DATA", n0, 1)); d = maju(d, 1)
r, t = langkah(m, d, mid - D("0.2")); s = m.sinyal[-1]
cek("pergantian arah sesudah GAP", (r, m.arah, s["id"][-1], len(m.sinyal)), ("SIGNAL_CANDIDATE", -1, -1, 1))
cek("ambang", [arah_baru(D(x), 1) for x in ("-0.000001", "-0.0000009999", "0", "-3")], [-1, 1, 1, -1])
cek("ambang tanpa arah sebelumnya", arah_baru(D("0.0000009999"), 0), 0)
i = Indikator()
for c in (D(1), D(2), D(2), D(4)): i.tambah(c, c, c)
v = D(1) + D(2) / 33 * (0 - 1); v += D(2) / 33 * (4 - v)
cek("volatilitas dan EMA dihitung terpisah", (i.v == v, i.e16 == ((D(1) + D(2) / 17) + D(2) / 17 * (1 - D(2) / 17)) * (1 - D(2) / 17) + D(4) * D(2) / 17), (True, True))
i = Indikator()
for k in range(22): i.tambah(D(10) + (k == 21), D(9), D(10))
cek("ATR: rata-rata 20 TR pertama lalu Wilder", (i.atr), D(1) + (D(2) - 1) / 20)
i = Indikator()
for k in range(300): i.tambah(D(1), D(1), D(1))
cek("volatilitas nol tidak layak", i.forecast(), None)
t = DT(2030, 1, 9); A = dict(AWAL)
cek("quote umur 0, 1 jam, 1 jam 1 detik", [quote_terakhir([(t - x, D(1), D(1) + 2 * S)], t, A) is not None for x in (TD(0), H, H + TD(seconds=1))], [True, True, False])
mid, atr = D("1.17"), D("0.0075")
cek("contoh Bab 7", [bulat(mid + atr / 4, TICK, 1), bulat(mid - atr / 4, TICK, -1), bulat(mid - 4 * atr, TICK, 1), bulat(mid + 4 * atr, TICK, -1)], [D("1.17187"), D("1.16813"), D("1.14"), D("1.2")])
cek("SL tidak pas tick: long turun, short naik", [bulat(D("1.140004"), TICK, 1), bulat(D("1.140004"), TICK, -1)], [D("1.14"), D("1.14001")])
q = (mid - S, mid + S)
penuh = lambda s, **k: akun(konfigurasi="swap_penuh", satuan_swap_terbukti=True, swap={1: D(s), -1: D("0.00001")}, **k)
pas = (D("0.0015") - D("0.0001") - D("0.000117")) / 70
R = lambda a, arah=1: risk(a, arah, *q, atr, A)
cek("contoh swap Bab 7", [R(penuh("-0.000018")), R(penuh("-0.000057"))], ["ALLOW", "REJECT:batas_biaya"])
kom = lambda x: akun(komisi=(D("0.0015") - D("0.000217")) * 100000 / 2 + D(x))
cek("biaya tepat 0,2 ATR, lalu sedikit di atas", [R(kom(0)), R(kom("0.0001"))], ["ALLOW", "REJECT:batas_biaya"])
cek("swap diterima dihitung nol", R(penuh("-0.01"), -1), "ALLOW")
tk = penuh("-0.000018"); tk["satuan_swap_terbukti"] = False
cek("satuan swap tidak diketahui, kedua sisi", [R(tk, 1), R(tk, -1)], ["REJECT:biaya_tidak_diketahui"] * 2)
cek("satuan tidak diketahui, konfigurasi swap nol", R(akun()), "ALLOW")

def balik(ak, taf=None, **k):
    m = Mesin(ak, taf, **k); d, mid = panas(m); mid -= D("0.2"); r, t = langkah(m, d, mid)
    assert r == "SIGNAL_CANDIDATE"; return m, t, mid
m, t, mid = balik([akun("A", ukuran_ok=False), akun("B")])
cek("dua akun, A ditolak", (sorted(z[0] for z in m.order), len(m.sinyal)), (["B"], 1))
m.quote(t, mid - S, mid + S)
cek("fill langsung, short di bid", (m.posisi["B", 1]["harga"], m.posisi["B", 1]["masuk"]), (mid - S, t))
sl = m.sinyal[-1]["sl"]; m.quote(t + H, sl - 3 * S, sl - S); assert ("B", 1) in m.posisi
m.quote(t + 2 * H, sl - 2 * S, sl); cek("SL tepat tersentuh sisi ask", m.selesai[-1][3], "SL")
r, _ = langkah(m, t, mid - D("0.001")); cek("sesudah SL dan ditolak: tidak masuk lagi", (r, m.order, m.posisi), ("ABSTAIN_NO_SETUP", {}, {}))
m, t, mid = balik([akun()]); b = m.sinyal[-1]["batas"]
m.quote(t + H, b - 3 * S, b - S); m.quote(t + DAY, b - 3 * S, b - S); assert m.order
m.quote(t + DAY + TD(seconds=1), mid - S, mid + S)
cek("order hangus sesudah 24 jam", (m.order, m.posisi, m.log[-1][1]), ({}, {}, "HANGUS"))
r, _ = langkah(m, t, mid - D("0.001")); cek("sesudah hangus: tidak masuk lagi", (r, m.order), ("ABSTAIN_NO_SETUP", {}))
m, t, mid = balik([akun()]); m.quote(t, mid - S, mid + S); d = t
for k in range(1, 251):
    mid -= D("0.0001"); r, d2 = langkah(m, d, mid); d = d2
    m.quote(d, mid - S, mid + S)
    if k == 249: cek("hari ke-249 masih terbuka", len(m.posisi), 1)
cek("timeout hari bursa ke-250", (m.selesai[-1][3], d == maju(t, 250), r), ("timeout", True, "ABSTAIN_NO_SETUP"))
r, _ = langkah(m, d, mid - D("0.0001")); cek("sesudah timeout: tidak masuk lagi", (r, m.order), ("ABSTAIN_NO_SETUP", {}))
m = Mesin([akun()]); d, mid = panas(m); mid -= D("0.2"); r, t = langkah(m, d, mid, q=None)
cek("quote basi saat berganti", (r, m.arah), ("ABSTAIN_INSUFFICIENT_DATA", 1))
r, _ = langkah(m, t, mid); cek("pergantian diproses pada keputusan layak berikutnya", (r, m.arah), ("SIGNAL_CANDIDATE", -1))

# --- titik G1-G9 dari audit pertama, sekarang tertulis (K-50, A6, A7) ---
print("\nG1-G9 SESUDAH K-50")
m, t, mid = balik([akun()]); m.quote(t, mid - S, mid + S); mid += D("0.5"); r1, t = langkah(m, t, mid, tick=None); buka = len(m.posisi)
r2, t = langkah(m, t, mid + D("0.001")); cek("G1 tick tidak valid: posisi tetap, sinyal terbit besok", (r1, buka, r2, len(m.sinyal)), ("ABSTAIN_INSUFFICIENT_DATA", 1, "SIGNAL_CANDIDATE", 2))
t = DT(2030, 1, 9); x = lambda c: (D(c),) * 3
cek("G2 bar terakhir yang punya dua sisi", quote_terakhir(dari_bar({t - 2 * H: (x("1.1690"), x("1.1692")), t - H: (x("1.1720"), None)}), t, A), (D("1.1690"), D("1.1692")))
s1, v1 = jam(t, D("1.17"), jam_ke=22); s2, v2 = jam(t, D("1.18"), jam_ke=23); m = Mesin([akun()])
cek("G3 jam satu sisi: bar tidak layak", (m.terima_bar(({s1: v1, s2: (v2[0], None)}, "FRESH", "FRESH")), m.ind.n), (False, 0))
m, t, mid = balik([akun()]); b = m.sinyal[-1]["batas"]; m.quote(t + H, b - 3 * S, b - S); mid2 = mid + D("0.5"); besok = t + DAY
qb = (b + 9 * S, b + 11 * S); m.quote(besok, *qb, order_saja=True); langkah(m, t, mid2, q=qb); m.quote(besok, *qb)
harga = [m.posisi["A", 1]["harga"]]; m.quote(besok + H, *qb)
cek("G4 quote tepat 24 jam mengisi order lama di limit, lalu ditutup", (harga == [b], [z[3] for z in m.selesai]), (True, ["signal_reversal"]))
usd = lambda umur: akun(komisi=D("3.5"), kurs=(umur, D("155.00"), D("155.40"))); mj, sp = D("155.2"), D("0.01")
aj = (sp + D("0.0001") * mj + D("7") / 100000 * mj) / D("0.2"); K = lambda a: risk(a, 1, mj - sp / 2, mj + sp / 2, aj, A)
cek("G5 kurs ask; kurs lebih tua dari 1 jam", [K(usd(H)), K(usd(H + TD(seconds=1)))], ["REJECT:batas_biaya", "REJECT:biaya_tidak_diketahui"])
cek("G6 spread akun; quote akun tidak ada atau bid >= ask", [R(akun(quote=z)) for z in ((TD(0), D("1.1692"), D("1.1708")), None, (TD(0), D("1.17"), D("1.17")))], ["REJECT:batas_biaya"] + ["REJECT:biaya_tidak_diketahui"] * 2)
def g7(lat, jeda):
    m, t, mid = balik([akun()], lat=lat); m.quote(t + H, mid - S, mid + S); d = t
    for k in range(249): mid -= D("0.0001"); _, d = langkah(m, d, mid)
    r, d = langkah(m, d, mid + D("0.05")); assert r == "SIGNAL_CANDIDATE" and d == maju(t, 250)
    m.quote(d + jeda, mid + D("0.05") - S, mid + D("0.05") + S); return m.selesai[-1][3]
L = TD(milliseconds=500)
cek("G7 hari ke-250, sama dengan ref_core SAKSI", [g7(TD(0), TD(0)), g7(L, TD(0)), g7(L, TD(seconds=1))], ["signal_reversal", "timeout", "signal_reversal"])
m, t, mid = balik([akun(ukuran_ok=False)]); langkah(m, t, mid + D("0.5"))
cek("G8 event exit terbit, dicatat tidak berlaku", [z[2]["berlaku"] for z in m.log if z[1] == "EVENT_EXIT"], [False])
m, t, mid = balik([akun()]); b = m.sinyal[-1]["batas"]; m.quote(t, b, b + 2 * S); n1 = len(m.posisi); m.quote(t + H, b + TICK, b + 2 * S)
cek("G9 tepat di batas belum mengisi; tembus 1 tick mengisi di limit", (n1, m.posisi["A", 1]["harga"] == b), (0, True))

# --- pertanyaan penulis yang jawabannya sudah ada di teks ---
print("\nPERTANYAAN PENULIS YANG SUDAH TERJAWAB")
m = Mesin([akun()]); d, mid = panas(m); n0 = m.ind.n; langkah(m, d, mid, q=None); langkah(m, maju(d, 1), mid, tick=None)
cek("no. 4: bar FRESH tetap masuk hitungan saat quote/tick tidak layak (P-03)", m.ind.n - n0, 2)
m, t, mid = balik([akun()]); m.quote(t, mid - S, mid + S); q0 = (mid - S, mid + S); mid += D("0.5"); r, t = langkah(m, t, mid, q=q0, lockout=True); m.quote(t, *q0)
r2, _ = langkah(m, t, mid + D("0.001"))
cek("no. 2: LOCKOUT saat berganti, exit jalan, tidak ada order, tidak ada jalur ulang", (r, m.selesai[-1][3], m.order, r2), ("SIGNAL_CANDIDATE", "signal_reversal", {}, "ABSTAIN_NO_SETUP"))
libur = {(DT(2030, 1, 1) + k * 37 * DAY) for k in range(60)}; hari = [z for z in (DT(2030, 1, 1) + k * DAY for k in range(2000)) if hari_bursa(z, libur)]
cek("no. 7b: keputusan berikutnya tidak pernah sebelum expiry", min(maju(z, 1, libur) - z for z in hari) >= DAY, True)
def g10(telat):
    m, t, mid = balik([akun()], lat=L, batal_telat=telat); b = m.sinyal[-1]["batas"]; m.quote(t + H, b - 3 * S, b - S); mid2 = mid + D("0.5")
    langkah(m, t, mid2); m.quote(t + DAY + TD(milliseconds=200), b + 9 * S, b + 11 * S); return len(m.posisi), len(m.selesai)
cek("no. 7b: batal saat keputusan atau sesudah latency, hasil sama", g10(False) == g10(True) == (0, 0), True)
i = Indikator(); i2 = Indikator()
for k in range(300): i.tambah(D(1), D(1), D(1)); i2.tambah(D(1), D(1), D(1) + (k == 5) * D("0.001"))
cek("no. 5: ATR nol hanya bila semua close sama, jadi volatilitas nol dan ABSTAIN (P-01)", (i.atr, i.forecast(), i2.atr > 0, i2.forecast() is not None), (0, None, True, True))

# --- titik yang masih harus ditebak ---
print("\nTAFSIR GANDA (input sama)")
beda = []
def dua(g, ket, f):
    a, b = f(dict(AWAL, **{g: "A"})), f(dict(AWAL, **{g: "B"}))
    beda.append(g) if a != b else None
    print(f"{g} {ket}\n     A: {a}\n     B: {b}\n     {'BERBEDA' if a != b else 'sama'}")
def h1(taf):   # angka master_rules v0.2: risiko 1% per trade, batas hard 5%; lima posisi terbuka, satu di pair ini
    m, t, mid = balik([akun(forward=D(4), forward_lama=D(1), planned=D(1), hard=D(5))], taf); m.quote(t, mid - S, mid + S)
    langkah(m, t, mid + D("0.5")); return [z[2]["hasil"] for z in m.log if z[1] == "RISK"][-1]
dua("H1", "arah berganti, posisi lama belum tereksekusi keluar saat Risk Engine menilai", h1)
def h2(taf):
    m, t, mid = balik([akun()], taf); m.quote(t, mid - S, mid + S); q0 = (mid - S, mid + S); mid += D("0.5"); r1, t = langkah(m, t, mid, q=q0, warm_up=True); m.quote(t + H, *q0)
    buka = len(m.posisi); r2, t = langkah(m, t, mid + D("0.001")); return r1, f"posisi lama terbuka={buka}", "besoknya", r2
dua("H2", "arah berganti saat WARM_UP", h2)
def h3(taf):
    m, t, mid = balik([akun()], taf); b = m.sinyal[-1]["batas"]; m.quote(t, b - 3 * S, b - S); m.quote(t + H, b + 9 * S, b + 11 * S, lockout=True); return "terisi" if m.posisi else "tidak terisi"
dua("H3", "LOCKOUT mulai saat order menunggu, harga menembus batas", h3)
t = DT(2030, 1, 9)
dua("H4", "quote terakhir bid >= ask, quote sah 1 menit sebelumnya", lambda taf: quote_terakhir([(t - TD(minutes=1), D("1.1690"), D("1.1692")), (t, D("1.1693"), D("1.1692"))], t, taf))
dua("H5", "quote akun berumur 3 jam", lambda taf: risk(akun(quote=(3 * H, *q)), 1, *q, atr, taf))
print(f"\n{lulus} cek pasti lulus; tafsir yang hasilnya berbeda: {beda}")
```
