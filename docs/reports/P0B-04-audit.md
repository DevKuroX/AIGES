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
| Audit ulang kedua | SHA `b93f142`: R1–R3 `PASS` · **R4 `FAIL`** menurut aturan lama (Bab 10) |
| Verdict akhir | R1–R4 **`PASS`** menurut aturan R4 baru dari owner, K-52 (Bab 11) |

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

1. Temuan bawaan A14 s.d. A17 diputuskan sebelum P0C-01 dan P0C-02 naik ke `Siap` (Bab 11).
2. `P0A-21-A5`, `-A7`, dan `-A9` diselesaikan dengan bukti test. `P0B-06` tetap belum boleh mulai sampai ketiganya `RESOLVED`.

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

## 10. Audit ulang di `b93f142` (K-51)

| Field | Nilai |
|---|---|
| SHA yang diaudit | `b93f1421fc4f1a51d7180e8aef5dc57972090edf4e7705e62c788154eeacf70e` |
| Tanggal | 28 Des 2026 WIB |
| CI | 4 job hijau di SHA itu (run [`52286040361`](https://github.com/DevKuroX/AIGES/actions/runs/52286040361)) |
| Lingkup | 10 file dokumen. Kode, `config/`, dan `tests/` tidak berubah. Teks baris K-48 s.d. K-50 sama persis |
| Verdict | R1 `PASS` · R2 `PASS` · R3 `PASS` · **R4 `FAIL`** |

**Batas independensi.** Kalimat urutan quote yang gagal di 10.4 berasal dari prompt yang ditulis auditor ini untuk penulis, bukan dari penulis.

### 10.1 R1 — `PASS`

K-51 dibandingkan dengan dua pesan keputusan owner: A8 s.d. A12 memuat isi yang sama, dan lima revisi atas K-48 s.d. K-50 tercatat dengan alasan serta dampaknya. T1 dan T2 adalah usulan auditor. Persetujuannya dibaca dari prompt yang dijalankan penulis; auditor tidak melihat pesan persetujuan owner sendiri.

Dari 42 baris L dan P, 30 tidak berubah, dan rujukannya di PRD serta ROADMAP juga tidak berubah. Rujukan itu dibaca ulang; hasil Bab 2 tetap berlaku. Yang berubah:

| ID | Rujukan | Hasil |
|---|---|---|
| L-12 | K-51 A8, `FR-RISK-16`, `SAKSI-C12` | Cocok |
| L-14 | K-51 A8 (SL dari sinyal, tidak dihitung ulang) | Cocok |
| L-16 | K-51 A8, A10, T2; `SAKSI-C01`, `C02` | Cocok |
| L-17 | `SAKSI-C09` (event exit di atas timeout) | Cocok |
| L-20 | `SAKSI-C01`, `C02`, `C12`; `FR-SAKSI-05` | Cocok |
| L-23, L-26 | K-51 A8, A11, A12, T1 | Cocok |
| P-04 | K-51 A9, A11, A12, T1 | Cocok |
| P-06 dan Bab 5.1 | K-51 A10, T2; `FR-EVENT-03`, `FR-BOT-29` | Cocok |
| P-07, P-09 | Hanya istilah "waktu sinyal" | Cocok |
| P-10 dan Bab 5.2 | K-51 A8, A11, A12, T1; `SAKSI-C08` | Cocok |

PRD v0.23 hanya mengubah `FR-EVENT-03`, `SAKSI-C01`, `C02`, `C09`, dan `C12`, dan isinya sejalan dengan K-51 dan spesifikasi.

Satu rujukan di luar tabel itu melebar: Bab 6 langkah 5 menyebut K-50 A4 untuk memproses **seluruh** urutan quote sebelum keputusan berikutnya, sedangkan K-50 A4 hanya mengatur **order lama**. Akibatnya ada di A15.

### 10.2 R2 — `PASS`

Tiga skrip masih ada utuh di proposal dan dijalankan ulang. Keluarannya sama dengan Bab 3. Bab 7 spesifikasi tidak berubah; dihitung ulang dengan `Decimal`: 0,1969 dan 0,5609.

### 10.3 R3 — `PASS`

Tidak ada parameter strategi yang baru atau berubah. Angka baru di Bab 1 sampai 9 hanya nomor versi, nomor keputusan, dan nomor bab. Asal parameter di Bab 4 tetap berlaku; halaman web sumbernya tidak dibuka lagi pada putaran ini.

### 10.4 R4 — `FAIL`

**H1–H5 selesai.** Implementasi referensi baru ditulis dari Bab 5.1, 5.2, dan 6. Sembilan belas kasus di Bab 10 spesifikasi memberi hasil yang tertulis, dan 43 cek putaran sebelumnya diulang dengan jawaban K-51 dan tetap lulus.

**Masih harus menebak: 2 titik.** Input sama, hasil berbeda:

| # | Baris | Tafsir A | Tafsir B | Hasil A / B | Temuan |
|---|---|---|---|---|---|
| J1a | Bab 6 urutan quote butir 1 dan 4; `SAKSI-C12` (d) | Order yang sudah ada terisi di butir 1, sebelum akun dinilai | Order terisi di butir 4, sesudah akun dinilai | `REJECT` / `ALLOW` | A14 |
| J1b | Sama; satu gap melewati batas entry dan SL | Terisi di butir 1, lalu kena SL di butir 2 pada quote yang sama | SL baru diperiksa pada quote berikutnya | Posisi tertutup / masih terbuka | A14 |
| J2a | Bab 6 butir 5, L-17, `SAKSI-C11`; latency 0, quote tepat pada waktu sinyal, hari ke-250 | Quote habis diproses sebelum event exit terbit | Event exit berlaku pada quote itu (inklusif) | `timeout` / event exit | A15 |
| J2b | Sama; `SAKSI-C01`, entry | Order memakai quote berikutnya | Order memakai quote itu | Terisi +1 jam di 1,17055 / terisi langsung di 1,17005 | A15 |

- **J1a bukan kasus langka.** Pada data H1 semua pair punya quote di jam yang sama, jadi order satu pair dan penutupan pair lain biasa jatuh pada waktu yang sama. Kasus ujinya: tiga posisi di pair lain, satu posisi lama yang ditutup, dua order pair lain terisi di jam itu, risiko 1% per trade, batas hard 5%.
- **J1b:** `tests/saksi_reference/ref_core.py` memeriksa exit mulai quote sesudah fill, jadi suite v1 mengikuti tafsir B.
- **J2 hanya muncul bila latency 0.** Dengan latency 500 ms hasilnya satu. Latency 0 tetap masukan yang sah, karena kasus uji 4 memakainya.
- Kesembilan belas kasus uji lulus di semua tafsir itu, jadi kasus yang ada tidak menangkap keduanya.

### 10.5 Temuan baru

Semuanya celah spesifikasi, bukan bug kode. Kalimatnya **usulan auditor dan belum diputuskan owner**.

| ID | Severity | Masalah | Usulan kalimat | Butuh owner |
|---|---|---|---|---|
| P0B-04-A14 | High | Kapan order terisi terhadap penilaian akun lain pada waktu yang sama | Bab 6 dan `SAKSI-C12` (d): "Butir 1: order yang dibuat sebelum `t` dicek pembatalan, lalu expiry, lalu dicocokkan fill. Posisi yang terisi di sini sudah dihitung di butir 3; SL, event exit, dan timeout-nya diperiksa mulai quote berikutnya. Butir 4 hanya untuk order dari akun yang dinilai pada `t` itu." | Ya, mengubah `SAKSI-C12` |
| P0B-04-A15 | Medium | Quote tepat pada waktu sinyal bila latency 0 | Bab 6, `SAKSI-C01`, `C11`: "Quote tepat pada waktu sinyal selesai diproses sebelum sinyal itu terbit. Event exit dan order dari sinyal itu memakai quote sesudahnya, juga bila latency 0." | Ya, pengecualian atas batas inklusif |
| P0B-04-A16 | Low | Dua catatan yang bisa ditulis berbeda, tanpa mengubah trade | (a) Bab 6 butir 1: "Order yang lewat expiry tetap expired, walau pembatalan baru berlaku sesudahnya" (sudah tersirat di L-16). (b) P-04: "`quote_fallback` dicatat setiap kali quote atau bar yang lebih baru dilewati, apa pun sebabnya." | (a) Tidak. (b) Ya |

Usulan A14 sudah dicoba di simulasi: J1a menjadi `REJECT`, J1b mengikuti suite v1, dan semua cek lain tetap lulus.

**Catatan di luar R4: `P0B-04-A17`, Medium, untuk P0C-02.** `SAKSI-C12` (b) dan `FR-RISK-16` hanya menghitung posisi terbuka, bukan order yang menunggu. Dalam simulasi, akun kosong dengan tujuh pair berbalik bersamaan mendapat tujuh `ALLOW` dan berakhir dengan risiko 7%, di atas batas hard 5%. Simulasi itu tidak memuat batas mata uang, cluster, dan stres, yang mungkin menahan sebagian. Teksnya punya satu arti, jadi bukan alasan `FAIL`, dan masalahnya sudah ada sebelum K-51. Owner perlu memutuskan apakah order menunggu ikut dihitung.

### 10.6 Yang tidak dibuktikan

- Seberapa sering J1 dan J2 terjadi di data asli. DB tidak dibuka.
- Perilaku broker nyata saat pembatalan gagal; kasus 13 memakai broker tiruan.
- Bahwa tidak ada titik tebakan lain. Tiga putaran audit masing-masing menemukan titik baru.

## 11. Verdict akhir menurut K-52

Owner mengganti kriteria gagal R4 pada 28 Des 2026 (K-52). **Yang berubah kriterianya, bukan hasil uji:** aturan di spesifikasi dan PRD sama dengan `b93f142`, dan verdict `FAIL` di Bab 10.4 tetap berlaku untuk aturan lama. Yang diubah di spesifikasi sesudahnya hanya baris Status.

| Temuan | Klasifikasi | Alasan | Batch pemilik |
|---|---|---|---|
| A14, urutan fill dan penilaian (J1a) | Tidak menahan (keputusan owner) | Syarat owner diperiksa: rumus sinyal, batas entry, SL, expiry, dan batas risiko tidak berubah. Untuk keadaan portofolio yang sama, Risk Engine memberi satu jawaban; yang belum pasti adalah keadaan yang disusun simulator pada timestamp sama. **Hasil simulasinya tetap bisa `REJECT` atau `ALLOW`**, jadi wajib diputuskan sebelum P0C-02 | P0C-02 |
| A14, SL pada quote yang sama (J1b) | Tidak menahan | Suite SAKSI v1 yang terkunci sudah menjawab: exit diperiksa mulai quote sesudah fill | P0C-01 |
| A15, latency 0 | Tidak menahan | Bukan konfigurasi sah untuk order produksi, didokumentasikan di K-52. Tidak ada parameter latency di `crates/`, `apps/`, atau `config/`; di PRD latency hanya asumsi simulasi | P0C-01 |
| A16 (a), status expired | Tidak menahan | Jawabannya ada di L-16; tidak mengubah trade | P0C-01 |
| A16 (b), catatan `quote_fallback` | Tidak menahan | Pengecualian owner diperiksa: `SAKSI-C13` sudah mewajibkan bid/ask dan timestamp sumbernya disimpan, jadi keputusan bisa direkonstruksi tanpa catatan itu. P0B-06 diminta selalu menyimpan waktu dan umur quote | P0B-06 |
| A17, order menunggu tidak dihitung | Tidak menahan (klasifikasi auditor) | Teksnya punya satu arti dan masalahnya sudah ada sebelum K-51. Ini menyangkut batas risiko, jadi wajib diputuskan owner sebelum P0C-02 | P0C-02 |
| `AUD-P0-STORAGE-32`, CI Windows | Tidak menahan | Infrastruktur; tidak menyentuh spesifikasi. Penyebab belum diketahui | [`bug_finding.md`](bug_finding.md) |

**R4 `PASS`** menurut K-52: tidak ada temuan tersisa yang menahan. R1, R2, dan R3 tetap `PASS` (Bab 10). Verdict ini tidak menyatakan strategi punya edge, tidak membuka histori harga, dan tidak mengizinkan P0B-06 dimulai.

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

## Lampiran: skrip R4 di `b93f142`

Taruh ketiga file di folder yang sama dengan `r4c_ref.py` dan `r4c_uji.py`, lalu jalankan `python3 r4d_uji.py` dan `python3 r4d_regresi.py`. Variabel `TAF` memilih tafsir J1 sampai J3, misalnya `TAF=BBB`; `P` di posisi pertama adalah usulan A14. J3 adalah A16 (a).

### Keluaran `r4d_uji.py`

```text
ok   #1 tanpa posisi lama: dinilai saat sinyal, aktif +500 ms
ok   #2 tertutup +700 ms: dinilai +700, aktif +1200; batas/SL/expiry dari sinyal
ok   #3 belum terkonfirmasi 24 jam: hangus
ok   #4 tepat 24 jam: 500 ms hangus; 0 aktif tepat di expiry
ok   #5 SL lama kena sebelum event exit: dinilai saat SL
ok   #6 dua pair tertutup bersamaan: tutup dulu, nilai urut signal_id
ok   #7 rugi lama dihitung sekali
ok   #8 LOCKOUT sesudah penilaian, dan tepat saat aktivasi
ok   #9 order menunggu, quote +499/+500/+501 ms
ok   #10 LOCKOUT sesudah terisi: posisi tetap
ok   #11 LOCKOUT saat sinyal, selesai sebelum dinilai: tanpa order, exit jalan
ok   #12 LOCKOUT mulai dan selesai saat menunggu: normal
ok   #13 batal belum terkonfirmasi: bukan CANCELLED, fill dicatat
ok   #15 fallback umur 1 menit, 1 jam, 1 jam 1 detik
ok   #16 bar STALE dilewati, bar GAP dipakai bila <= 1 jam
ok   #17 quote akun A rusak, B baik
ok   #18 quote akun dan kurs rusak: fallback 1 menit, dicatat; kurs > 1 jam = REJECT
ok   #19 event exit dan timeout pada quote yang sama
ok   kohor Primary Signal Quality: dinilai pada waktu sinyal
ok   timeout pada quote tepat waktu sinyal, latency 500 ms: akun dinilai pada waktu sinyal
ok   LOCKOUT mulai tepat pada waktu penilaian: kesempatan habis
21 cek pasti lulus (#14 WARM_UP diuji di r4d_regresi.py)

TAFSIR GANDA (input sama)
J1 pair lain terisi pada quote yang sama dengan penutupan posisi lama
     A: REJECT:risiko_gabungan
     B: ALLOW
     BERBEDA; usulan A14: REJECT:risiko_gabungan
J1 satu gap melewati batas entry dan SL order yang menunggu
     A: tertutup SL di quote yang sama
     B: posisi masih terbuka
     BERBEDA; usulan A14: posisi masih terbuka
J2 latency 0, quote tepat pada waktu sinyal, hari ke-250
     A: timeout
     B: event_exit
     BERBEDA
J2 latency 0, quote tepat pada waktu sinyal, entry
     A: [('1:00:00', '1.17055')]
     B: [('0:00:00', '1.17005')]
     BERBEDA
J3 order lewat expiry tanpa quote (akhir pekan), LOCKOUT mulai sesudahnya, lalu quote pertama
     A: CANCELLED
     B: EXPIRED
     BERBEDA

CATATAN: tujuh pair berbalik bersamaan, akun kosong, hard 5%: 7 ALLOW, risiko terbuka 7% (order menunggu tidak dihitung, SAKSI-C12 b)
tafsir yang hasilnya berbeda: ['J1', 'J2', 'J3']
```

### `r4d_ref.py`

```python
"""R4 putaran 3: Bab 5.1, 5.2, 6 dari teks ewmac-16-64-v1.md + PRD v0.23 di b93f142. Data buatan.
Indikator, arah, dan pembulatan dipakai ulang dari r4c_ref.py (teksnya tidak berubah).
TAF = pilihan di titik yang teksnya tidak menentukan (J1-J3). J1=P adalah usulan A14."""
import os
from r4c_ref import D, DT, TD, H, DAY, bulat, maju
NOL, AKHIR = TD(0), DT.max
TAF = dict(zip(("J1", "J2", "J3"), os.environ.get("TAF", "AAA")))
TICK = D("0.00001")

def pilih_quote(deret, t):
    """P-04. deret = [(waktu, bid, ask, label|None)]; -> (bid, ask, umur, ada_yang_dilewati) atau None."""
    lewat = False
    for w, b, a, lab in sorted((x for x in deret if x[0] <= t), key=lambda x: x[0], reverse=True):
        if lab in (None, "FRESH", "GAP") and b is not None and a is not None and 0 < b < a:
            return (b, a, t - w, lewat) if t - w <= H else None
        lewat = True
    return None

def biaya(sig, q, kurs, akun):
    """Bab 5.2. q dan kurs = hasil pilih_quote pada waktu penilaian akun; mid = mid sinyal."""
    if q is None: return None
    kom = 2 * akun.get("komisi", D(0)) / 100000
    if kom and akun.get("butuh_kurs"):
        if kurs is None: return None
        kom *= kurs[1]                                  # beli mata uang komisi = ask (SAKSI-C08)
    return (q[1] - q[0]) + 2 * akun.get("bps", D("0.5")) * D("0.0001") * sig["mid"] + kom

def sinyal(inst, t, arah, mid, atr=D("0.0075"), sid=None, libur=()):
    mid = D(mid)
    return dict(id=sid or f"{t:%Y%m%d}-{inst}", inst=inst, t=t, arah=arah, mid=mid, atr=atr,
                batas=bulat(mid + arah * atr / 4, TICK, arah), sl=bulat(mid - arah * 4 * atr, TICK, arah),
                expiry=t + DAY, horizon=maju(t, 250, libur))

class Sim:
    """Satu akun, banyak pair. quotes = {inst: [(t, bid, ask)]}; lockout = [(mulai, selesai)]."""
    def __init__(s, quotes, sinyal=(), lat=TD(milliseconds=500), lockout=(), taf=None, buka=(), risiko=D(1), hard=D(5),
                 psq=False, broker_gagal_batal=False, quote_akun=None, kurs=None, akun=None):
        s.q, s.lat, s.lock, s.taf = quotes, lat, sorted(lockout), dict(TAF, **(taf or {}))
        s.sig = sorted(sinyal, key=lambda x: (x["t"], x["id"])); s.risiko, s.hard, s.psq = risiko, hard, psq
        s.gagal, s.qa, s.kurs, s.akun = broker_gagal_batal, quote_akun, kurs, akun or {}
        s.pos = [dict(p) for p in buka]; s.order, s.tunggu, s.log, s.selesai = [], [], [], []
        s.realisasi = D(0); s.t_max = D(0)
    def catat(s, t, k, o, **x): s.log.append((t, k, o["id"] if isinstance(o, dict) else o, x))
    def kunci(s, t): return any(a <= t < b for a, b in s.lock)
    def kunci_antara(s, a, b): return any(x > a and x <= b for x, _ in s.lock)     # muncul sesudah a s.d. tepat b
    def loss(s): return s.realisasi + sum((p.get("rugi", D(0)) for p in s.pos), D(0))
    def forward(s): return sum((p.get("fwd", s.risiko) for p in s.pos), D(0))
    # --- langkah 7 pada waktu penilaian akun ---
    def nilai(s, sig, t):
        if s.kunci(t): return s.catat(t, "HABIS:LOCKOUT", sig)
        q = pilih_quote(s.qa if s.qa is not None else [x + (None,) for x in s.q[sig["inst"]]], t)
        b = biaya(sig, q, pilih_quote(s.kurs, t) if s.kurs is not None else None, s.akun)
        if b is None: return s.catat(t, "REJECT:biaya_tidak_diketahui", sig)
        if b / sig["atr"] > D("0.2"): return s.catat(t, "REJECT:batas_biaya", sig)
        if s.forward() + s.risiko > s.hard - s.loss(): return s.catat(t, "REJECT:risiko_gabungan", sig)
        s.catat(t, "ALLOW", sig, fallback=q[3], umur=q[2]); aktif = t + s.lat
        if aktif > sig["expiry"]: return s.catat(t, "HANGUS:lewat_expiry", sig)
        if s.kunci_antara(t, aktif): return s.catat(t, "HABIS:LOCKOUT_sebelum_aktif", sig)
        batal = min([a + s.lat for a, _ in s.lock if a > aktif], default=AKHIR)
        s.order.append(dict(sig=sig, aktif=aktif, batal=batal, lihat=False, dinilai=t))
    def tutup(s, p, t, sebab, harga):
        s.pos.remove(p); s.realisasi += p.get("rugi", D(0)); s.selesai.append((p["inst"], t, sebab, harga)); s.catat(t, "TUTUP:" + sebab, p["inst"])
    def isi(s, o, t, bid, ask):
        g = o["sig"]; h = ask if g["arah"] > 0 else bid
        if t < o["aktif"]: return
        if (g["batas"] - h) * g["arah"] >= TICK:
            s.order.remove(o); harga = g["batas"] if o["lihat"] else h
            s.pos.append(dict(inst=g["inst"], arah=g["arah"], sl=g["sl"], horizon=g["horizon"], harga=harga, masuk=t, id=g["id"])); s.catat(t, "ISI", g, harga=harga)
        else: o["lihat"] = True
    def cek_keluar(s, qs, t, hanya_event=False):
        for p in list(s.pos):
            if p["inst"] not in qs: continue
            bid, ask = qs[p["inst"]]; h = bid if p["arah"] > 0 else ask
            if s.taf["J1"] != "A" and p.get("masuk") == t: continue
            if not hanya_event and (p["sl"] - h) * p["arah"] >= 0: s.tutup(p, t, "SL", h)
            elif t >= p.get("event", AKHIR): s.tutup(p, t, "event_exit", h)
            elif not hanya_event and t >= p.get("horizon", AKHIR): s.tutup(p, t, "timeout", h)
    def nilai_tertunda(s, t):
        for g in sorted(s.tunggu, key=lambda x: x["id"]):
            if any(p["inst"] == g["inst"] for p in s.pos): continue
            s.tunggu.remove(g)
            if t <= g["expiry"]: s.nilai(g, t)
            else: s.catat(t, "HANGUS:belum_terkonfirmasi", g)
    def kuotasi(s, t, qs):
        """Bab 6, urutan pada satu quote bertimestamp t, langkah 1-4."""
        qs = {i: v for i, v in qs.items() if 0 < v[0] < v[1]}                      # SAKSI-C14
        for o in list(s.order):                                                    # 1
            batal, lewat = o["batal"] <= t, t > o["sig"]["expiry"]
            if s.taf["J3"] == "B" and batal and lewat: batal = o["batal"] <= o["sig"]["expiry"]
            if batal and not s.gagal: s.order.remove(o); s.catat(t, "CANCELLED", o["sig"]); continue
            if lewat: s.order.remove(o); s.catat(t, "EXPIRED", o["sig"]); continue
            if batal and not o.get("minta"): o["minta"] = True; s.catat(t, "CANCEL_REQUESTED", o["sig"])
            if s.taf["J1"] != "B" and o["sig"]["inst"] in qs: s.isi(o, t, *qs[o["sig"]["inst"]])
        s.cek_keluar(qs, t)                                                        # 2
        s.nilai_tertunda(t)                                                        # 3
        for o in list(s.order):                                                    # 4
            if o["sig"]["inst"] in qs and (s.taf["J1"] == "B" or o["dinilai"] == t): s.isi(o, t, *qs[o["sig"]["inst"]])
    def keputusan(s, t, qs):
        """Langkah 5-7 untuk semua sinyal yang terbit pada t."""
        baru = [g for g in s.sig if g["t"] == t]
        for g in baru:
            for o in [o for o in s.order if o["sig"]["inst"] == g["inst"]]: s.order.remove(o); s.catat(t, "CANCELLED", o["sig"], sebab="reversal")
            for p in s.pos:
                if p["inst"] == g["inst"]: p.setdefault("event", t + s.lat)
            s.catat(t, "SIGNAL_CANDIDATE", g)
        ulang = s.taf["J2"] == "B" and s.lat == NOL and baru                       # SAKSI-C11/C01: quote t masih memenuhi syarat
        if ulang: s.cek_keluar(qs, t, hanya_event=True)
        for g in baru:
            if s.kunci(t): s.catat(t, "HABIS:LOCKOUT_saat_sinyal", g); continue
            if not s.psq and any(p["inst"] == g["inst"] for p in s.pos): s.tunggu.append(g)
            else: s.nilai(g, t)
        if ulang:
            for o in list(s.order):
                if o["dinilai"] == t and o["sig"]["inst"] in qs: s.isi(o, t, *qs[o["sig"]["inst"]])
    def jalan(s):
        w = sorted({x[0] for v in s.q.values() for x in v} | {g["t"] for g in s.sig})
        for t in w:
            qs = {i: (x[1], x[2]) for i, v in s.q.items() for x in v if x[0] == t}
            # J2-B: quote pada waktu sinyal tidak memicu timeout sebelum event exit yang berlaku pada quote yang sama (L-17)
            if s.taf["J2"] == "B" and s.lat == NOL:
                for g in s.sig:
                    for p in s.pos:
                        if g["t"] == t and p["inst"] == g["inst"]: p.setdefault("event", t)
            if qs: s.kuotasi(t, qs)
            s.keputusan(t, qs); s.t_max = max(s.t_max, s.forward())
        return s
    def jenis(s, sid=None): return [k for _, k, i, _ in s.log if sid is None or i == sid]
```

### `r4d_uji.py`

```python
from r4d_ref import *
import r4c_ref as R
S = D("0.00005"); T = DT(2030, 1, 8); MS = lambda n: TD(milliseconds=n); L = MS(500); MIN = TD(minutes=1)
n = 0
def cek(nama, dapat, harap):
    global n
    assert dapat == harap, f"{nama}\n  dapat {dapat}\n  harap {harap}"; n += 1; print(f"ok   {nama}")
q = lambda t, m: (t, D(m) - S, D(m) + S)
E = "EURUSD"; M = "1.17"; JAUH = "1.18"           # JAUH: di atas batas beli, order menunggu
lama = lambda inst=E, arah=-1, sl="1.3", **k: dict(dict(inst=inst, arah=arah, sl=D(sl), horizon=T + 300 * DAY), **k)
g = sinyal(E, T, 1, M)
w = lambda s, k: [t - T for t, j, *_ in s.log if j == k]
def sim(qs, **k): return Sim({E: qs}, k.pop("sig", [g]), **k).jalan()

s = sim([q(T, M), q(T + MS(400), M), q(T + L, M)]); cek("#1 tanpa posisi lama: dinilai saat sinyal, aktif +500 ms", (w(s, "ALLOW"), w(s, "ISI")), ([NOL], [L]))
s = sim([q(T, M), q(T + MS(700), M), q(T + MS(1100), M), q(T + MS(1200), M)], buka=[lama()])
cek("#2 tertutup +700 ms: dinilai +700, aktif +1200; batas/SL/expiry dari sinyal", (w(s, "TUTUP:event_exit"), w(s, "ALLOW"), w(s, "ISI"), s.pos[0]["sl"]), ([MS(700)], [MS(700)], [MS(1200)], g["sl"]))
s = sim([q(T, M), q(T + DAY + MS(1), M), q(T + DAY + H, M)], buka=[lama()]); cek("#3 belum terkonfirmasi 24 jam: hangus", (s.jenis(g["id"])[-1], s.order, s.pos), ("HANGUS:belum_terkonfirmasi", [], []))
def k4(lat): s = sim([q(T - H, M), q(T + DAY, M)], lat=lat, buka=[lama()]); return s.jenis(g["id"])[-1], w(s, "ISI")
cek("#4 tepat 24 jam: 500 ms hangus; 0 aktif tepat di expiry", (k4(L), k4(NOL)), (("HANGUS:lewat_expiry", []), ("ISI", [DAY])))
s = sim([q(T, M), q(T + MS(200), "1.1755"), q(T + MS(700), M)], buka=[lama(sl="1.175")]); cek("#5 SL lama kena sebelum event exit: dinilai saat SL", (w(s, "TUTUP:SL"), w(s, "ALLOW"), w(s, "ISI")), ([MS(200)], [MS(200)], [MS(700)]))
G = "GBPUSD"; ga, gb = sinyal(E, T, 1, M, sid="b"), sinyal(G, T, 1, M, sid="a"); t1 = T + H
s = Sim({E: [q(T, M), q(t1, M)], G: [q(T, M), q(t1, M)]}, [ga, gb], buka=[lama(), lama(G)]).jalan()
cek("#6 dua pair tertutup bersamaan: tutup dulu, nilai urut signal_id", [(k, i) for t, k, i, _ in s.log if t == t1], [("TUTUP:event_exit", E), ("TUTUP:event_exit", G), ("ALLOW", "a"), ("ALLOW", "b")])
s = Sim({E: [q(T, M), q(t1, M)]}, [g], buka=[lama(rugi=D("0.7"))]); a = s.loss(); s.jalan(); cek("#7 rugi lama dihitung sekali", (a, s.loss(), s.realisasi), (D("0.7"),) * 3)
def k8(x): s = sim([q(T, M), q(T + L, M)], lockout=[(T + x, T + x + MS(1))]); return s.jenis(g["id"])[-1]
cek("#8 LOCKOUT sesudah penilaian, dan tepat saat aktivasi", (k8(MS(200)), k8(L)), ("HABIS:LOCKOUT_sebelum_aktif",) * 2)
def k9(x): s = sim([q(T, M), q(T + H, JAUH), q(T + 2 * H + x, M)], lockout=[(T + 2 * H, T + 2 * H + MS(1))]); return s.jenis(g["id"])[-1]
cek("#9 order menunggu, quote +499/+500/+501 ms", [k9(MS(x)) for x in (499, 500, 501)], ["ISI", "CANCELLED", "CANCELLED"])
s = sim([q(T, M), q(T + L, M), q(T + 3 * H, M)], lockout=[(T + 2 * H, T + 4 * H)]); cek("#10 LOCKOUT sesudah terisi: posisi tetap", (len(s.pos), s.selesai), (1, []))
s = sim([q(T, M), q(T + H, M), q(T + 2 * H, M)], buka=[lama()], lockout=[(T - H, T + MS(1))]); cek("#11 LOCKOUT saat sinyal, selesai sebelum dinilai: tanpa order, exit jalan", (s.jenis(g["id"])[-1], s.selesai[0][2], s.pos), ("HABIS:LOCKOUT_saat_sinyal", "event_exit", []))
s = sim([q(T, M), q(T + H, M), q(T + 2 * H, M)], buka=[lama()], lockout=[(T + MIN, T + 2 * MIN)]); cek("#12 LOCKOUT mulai dan selesai saat menunggu: normal", s.jenis(g["id"])[1:], ["ALLOW", "ISI"])
s = sim([q(T, M), q(T + H, JAUH), q(T + 3 * H, M)], lockout=[(T + 2 * H, T + 4 * H)], broker_gagal_batal=True)
cek("#13 batal belum terkonfirmasi: bukan CANCELLED, fill dicatat", (s.jenis(g["id"])[-2:], len(s.pos)), (["CANCEL_REQUESTED", "ISI"], 1))
x = lambda u, b="1.1690", a="1.1692", lab=None: (T - u, D(b), D(a), lab); rusak = x(NOL, "1.1693", "1.1692")
cek("#15 fallback umur 1 menit, 1 jam, 1 jam 1 detik", [(r := pilih_quote([x(u), rusak], T)) and (r[2], r[3]) for u in (MIN, H, H + TD(seconds=1))], [(MIN, True), (H, True), None])
cek("#16 bar STALE dilewati, bar GAP dipakai bila <= 1 jam", [pilih_quote([x(u, lab="GAP"), x(NOL, lab="STALE")], T) is not None for u in (H, 2 * H)], [True, False])
def ak(qa, **k): return sim([q(T, M), q(T + L, M)], quote_akun=qa, **k).jenis(g["id"])[1:]
cek("#17 quote akun A rusak, B baik", (ak([rusak]), ak([x(NOL, "1.16995", "1.17005")])), (["REJECT:biaya_tidak_diketahui"], ["ALLOW", "ISI"]))
baik = [x(MIN, "1.16995", "1.17005"), rusak]; kom = dict(komisi=D("3.5"), butuh_kurs=True)
s = sim([q(T, M)], quote_akun=baik, kurs=[x(MIN), rusak], akun=kom); r = [z for *_, k, _i, z in s.log if k == "ALLOW"][0]
cek("#18 quote akun dan kurs rusak: fallback 1 menit, dicatat; kurs > 1 jam = REJECT", (r, sim([q(T, M)], quote_akun=baik, kurs=[x(2 * H), rusak], akun=kom).jenis(g["id"])[-1]), (dict(fallback=True, umur=MIN), "REJECT:biaya_tidak_diketahui"))
s = sim([q(T - H, M), q(T + TD(seconds=1), M)], buka=[lama(horizon=T)]); cek("#19 event exit dan timeout pada quote yang sama", s.selesai[0][2], "event_exit")
s = sim([q(T, M), q(T + H, M)], buka=[lama()], psq=True); cek("kohor Primary Signal Quality: dinilai pada waktu sinyal", w(s, "ALLOW"), [NOL])
s = sim([q(T - H, M), q(T, M)], buka=[lama(horizon=T)]); cek("timeout pada quote tepat waktu sinyal, latency 500 ms: akun dinilai pada waktu sinyal", (s.selesai[0][2], w(s, "ALLOW")), ("timeout", [NOL]))
s = sim([q(T, M), q(T + H, M)], buka=[lama()], lockout=[(T + H, T + 2 * H)]); cek("LOCKOUT mulai tepat pada waktu penilaian: kesempatan habis", s.jenis(g["id"])[-1], "HABIS:LOCKOUT")
print(f"{n} cek pasti lulus (#14 WARM_UP diuji di r4d_regresi.py)\n\nTAFSIR GANDA (input sama)")
beda = []
def dua(j, ket, f):
    a, b = f({j: "A"}), f({j: "B"}); c = f({j: "P"}) if j == "J1" else None; beda.append(j) if a != b and j not in beda else None
    print(f"{j} {ket}\n     A: {a}\n     B: {b}\n     {'BERBEDA' if a != b else 'sama'}" + (f"; usulan A14: {c}" if c else ""))
P5 = ["AUDUSD", "USDCAD"]; lain = [lama(i, 1, "0.5") for i in ("USDCHF", "USDJPY", "NZDUSD")]
def j1a(taf):   # hard 5%, 1% per trade: 3 posisi lain + posisi lama EURUSD; dua pair lain berbalik tanpa posisi lama
    sg = [sinyal(i, T, 1, M) for i in [E] + P5]
    s = Sim({i: [q(T, M), q(T + H, M)] for i in [E] + P5}, sg, buka=lain + [lama()], taf=taf).jalan(); return s.jenis(sg[0]["id"])[-1]
dua("J1", "pair lain terisi pada quote yang sama dengan penutupan posisi lama", j1a)
def j1b(taf):   # gap melewati batas beli dan SL sekaligus, lalu harga kembali
    s = sim([q(T, M), q(T + H, JAUH), q(T + 2 * H, "1.13"), q(T + 3 * H, "1.15")], taf=taf); return "tertutup SL di quote yang sama" if s.selesai else "posisi masih terbuka"
dua("J1", "satu gap melewati batas entry dan SL order yang menunggu", j1b)
def j2a(taf): s = sim([q(T - H, M), q(T, M), q(T + H, "1.1705")], lat=NOL, buka=[lama(horizon=T)], taf=taf); return s.selesai[0][2]
dua("J2", "latency 0, quote tepat pada waktu sinyal, hari ke-250", j2a)
def j2b(taf): s = sim([q(T - H, M), q(T, M), q(T + H, "1.1705")], lat=NOL, taf=taf); return [(str(t - T), str(z["harga"])) for t, k, _, z in s.log if k == "ISI"]
dua("J2", "latency 0, quote tepat pada waktu sinyal, entry", j2b)
def j3(taf): s = sim([q(T, M), q(T + H, JAUH), q(T + 3 * DAY, M)], lockout=[(T + 2 * DAY, T + 2 * DAY + H)], taf=taf); return s.jenis(g["id"])[-1]
dua("J3", "order lewat expiry tanpa quote (akhir pekan), LOCKOUT mulai sesudahnya, lalu quote pertama", j3)
semua = P5 + [E, G, "USDCHF", "USDJPY", "NZDUSD"]
s = Sim({i: [q(T, M), q(T + H, M)] for i in semua}, [sinyal(i, T, 1, M) for i in semua]).jalan()
print(f"\nCATATAN: tujuh pair berbalik bersamaan, akun kosong, hard 5%: {s.jenis().count('ALLOW')} ALLOW, risiko terbuka {s.forward()}% (order menunggu tidak dihitung, SAKSI-C12 b)")
print("tafsir yang hasilnya berbeda:", beda)
```

### `r4d_regresi.py`

```python
"""Ulang 43 cek putaran 2 dengan jawaban K-51: H2=A (WARM_UP seperti P-04), H3=B (batal), H4=B (saring), H5=B (REJECT)."""
import r4c_ref
r4c_ref.AWAL.update(H1="B", H2="A", H3="B", H4="B", H5="B")
import r4c_uji as u
t = u.DT(2030, 1, 9); K = dict(r4c_ref.AWAL)
u.cek("#14 WARM_UP saat berganti", u.h2(K), ("ABSTAIN_INSUFFICIENT_DATA", "posisi lama terbuka=1", "besoknya", "SIGNAL_CANDIDATE"))
print("total cek pasti:", u.lulus)
```
