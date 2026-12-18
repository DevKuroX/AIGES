# Dev Note: Catatan Keputusan Diskusi Risk Architecture

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Peserta | Owner dan agent |
| Status | **Disepakati dalam diskusi sebagai arah konseptual, belum berlaku.** Belum mengubah dokumen terkunci dan belum menjadi persetujuan implementasi. Catatan ini memisahkan tiga hal: aturan yang disepakati (Bab 3), definisi yang harus dilengkapi (Bab 4), dan parameter yang menunggu validasi (Bab 5). PRD dan kode tidak diubah sebelum ketiganya jelas |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Bukti | [`docs/research/2026-12-18-riset-domain-trading.md`](../research/2026-12-18-riset-domain-trading.md) (bagian risk layer dan broker) |
| Seri diskusi | Poin 1: Research Engine ([catatan](2026-12-18-research-engine-decisions.md)). Poin 2: Simulator ([catatan](2026-12-18-simulator-decisions.md)). Poin 3: Bot management ([catatan](2026-12-18-bot-management-decisions.md)). Poin 4: Risk (catatan ini) |

## 1. Prinsip dasar

**Risk Engine mengendalikan risiko portofolio dan akun, bukan sekadar memeriksa apakah satu transaksi memenuhi batas.**

Prinsip yang dipertahankan dari owner:

- Risiko dihitung terpusat di Risk Engine.
- Bot tidak boleh menentukan batas risiko yang melonggarkan Master Rules.
- Risiko posisi terbuka dan risiko posisi yang direncanakan diperhitungkan bersama.
- Batas broker tidak menjadi batas keselamatan utama AIGES.
- Bila data atau kondisi eksekusi tidak dapat dipercaya, sistem menolak transaksi.
- `capital_allocation`, `margin_utilization`, `planned_risk`, `stressed_risk`, dan `actual_simulated_risk` tetap terpisah (PRD Bab 8.5, `FR-RISK-02`).

## 2. Temuan yang menjadi dasar

### 2.1 Batas rugi harian

- PRD: `AS-02` (5–10% saldo, asumsi wajib validasi), `FR-RISK-04` (soft/hard stop, realized + floating), `OD-03` (angka final terbuka).
- Kode legacy memakai soft 3% dan hard 5%.
- Titik pembanding, **bukan standar industri**: FTMO 2-Step 5% harian, FTMO 1-Step 3% harian. Itu aturan prop firm tertentu, bukan angka yang dipakai semua sistem trading profesional.
- Aritmetika dari riset: dengan risiko 1% per trade dan peluang kalah 55%, peluang mengalami 10 kekalahan beruntun dalam 500 trade sekitar 43% (simulasi Monte Carlo). Hard stop 10% mengizinkan satu hari berisi 10 kekalahan penuh.
- Yang belum didefinisikan di PRD: dasar hitungan ("% saldo" yang mana), batas hari trading, dan tindakan hard stop.

### 2.2 Stop-out 0% Exness dan batas margin

- PRD: `FR-RISK-03` dan `AS-01` (margin terpakai maksimum 30% equity); ARCHITECTURE Bab 10.3 (margin dari margin requirement listing).
- Exness (halaman resmi, dibaca Desember 2026): leverage "1:Unlimited", stop-out 0%.
- Stop-out broker adalah mekanisme likuidasi, bukan perlindungan risiko yang boleh diandalkan AIGES.
- Celah: pada leverage sangat tinggi, batas margin 30% hampir tidak membatasi exposure. Contoh hitungan: equity $1.000 pada leverage 1:2000, posisi 1 lot EURUSD (~$100.000) memakai margin ~$50 (5% equity) dan lolos batas 30%, tetapi gerak 30 pip melawan posisi = rugi $300 (30% equity).
- PRD menyebut "exposure maksimum" di rumus sizing tetapi tidak pernah menetapkannya.
- Belum terverifikasi: apakah Exness menaikkan margin requirement menjelang berita atau akhir pekan.

### 2.3 Inkonsistensi di dalam PRD

Rumus sizing (Bab 8.5) dan `FR-RISK-05`, `FR-RISK-06`, `FR-RISK-15` menyebut hasil "ABSTAIN" bila lot di bawah minimum, RR di bawah batas, atau sizing tidak layak. Ini bertentangan dengan PRD Bab 7.3 dan ADR-025: Risk tidak mengubah keputusan Research, dan kandidat yang ditolak Risk tetap `SIGNAL_CANDIDATE` dengan `RiskDecision` `REJECT` agar dapat dinilai counterfactual. Kode legacy sudah memakai `REJECT`.

## 3. Aturan yang disepakati

### RK-01 — Daily loss berbasis equity awal hari trading

- Rumus konseptual: `DailyLoss = Equity_start − Equity_now`.
- Equity mencakup realized PnL, floating PnL, komisi, swap, dan biaya lain.
- Setiap akun memiliki **trading-day boundary** eksplisit. Default mengikuti kalender operasional broker. Perubahan zona waktu dan DST dicatat.
- Crypto 24/7 memakai boundary yang ditetapkan eksplisit, tidak diasumsikan mengikuti broker forex.

| Status | Tindakan |
|---|---|
| Normal | Transaksi diperbolehkan |
| Soft stop | Blokir entry baru |
| Hard stop | Blokir entry baru dan jalankan kebijakan pengurangan risiko |
| Kill switch | Hentikan aktivitas sesuai kebijakan darurat (RK-04) |

Hard stop **tidak** otomatis berarti menutup semua posisi pada harga berapa pun. Penutupan mengikuti emergency execution envelope (`FR-RISK-12`), dengan prioritas mencegah kerugian yang tidak terkendali.

### RK-02 — Risiko gabungan tanpa hitung ganda

Risk Engine menilai kapasitas risiko akun, bukan transaksi baru secara terpisah. Dua pengukuran:

- **Current loss**: kerugian yang sudah terjadi, `Equity_start − Equity_now`. Floating loss sudah termasuk di sini.
- **Forward exposure**: potensi kerugian tambahan dari harga sekarang sampai SL (atau skenario stres, RK-05), untuk setiap posisi terbuka, ditambah `planned_risk` posisi baru.

Syarat penerimaan posisi baru:

```text
SisaKapasitas = BatasHard − CurrentLoss
Σ ForwardExposure(posisi terbuka, dari harga sekarang ke SL) + PlannedRisk(posisi baru) ≤ SisaKapasitas
```

- Forward exposure dihitung dari harga sekarang, bukan dari harga entry. Posisi yang sedang untung tetap dapat mengembalikan untungnya sampai SL.
- Floating loss tidak dihitung dua kali, karena sudah masuk current loss.

### RK-03 — Exposure dan leverage efektif milik AIGES

```text
EffectiveLeverage = GrossNotionalExposure / AccountEquity
```

Diukur terpisah:

- Gross exposure.
- Net exposure.
- Exposure per instrumen.
- Exposure per mata uang.
- Exposure per kelas aset.

Leverage broker hanya menjadi input perhitungan margin, bukan dasar menentukan seberapa besar risiko yang boleh diambil. Dua akun dengan equity sama tetapi margin requirement berbeda tidak dianggap berisiko sama.

### RK-04 — Drawdown tiga horizon dan kill switch persisten

| Horizon | Dasar |
|---|---|
| Harian | Equity awal hari trading (RK-01) |
| Mingguan | Equity awal minggu trading, dengan boundary eksplisit seperti RK-01 |
| Peak-to-trough akun | Equity puncak tertinggi yang pernah tercatat |

- Mencapai batas drawdown akun memicu kill switch (`FR-RISK-11`).
- Status kill switch **persisten**: tersimpan dan tidak ter-reset karena aplikasi atau engine restart. Ini sejalan dengan startup fail-closed (`FR-BOT-09`).
- Pembukaan kembali hanya dengan persetujuan manual pengguna.

### RK-05 — Stressed risk ikut membatasi sizing

- `stressed_risk` tidak lagi hanya angka laporan. Ia menjadi batas sizing, terutama untuk instrumen rawan gap (misalnya emas, crypto akhir pekan, saham overnight).
- Instrumen dengan karakter gap berbeda tidak mendapat ukuran posisi yang sama hanya karena jarak SL-nya sama.
- Skenario dan metodologi stres wajib terdokumentasi dan berversi. Angka stres tidak dibuat dari asumsi yang tidak diuji. Data gap historis per instrumen berasal dari rekaman dan SAKSI (`SAKSI-C04`).

### RK-06 — Batas cluster di SAKSI P0-C, berbasis exposure dan stres deterministik

- Contoh konsentrasi: EURUSD dan GBPUSD terhadap USD; BTC dan ETH pada kondisi tertentu; emas dan USD yang hubungannya berubah menurut regime.
- **Koreksi atas usulan awal agent:** crypto tidak otomatis diperlakukan sebagai satu cluster BTC.
- Korelasi historis tidak stabil. P0-C menguji batas cluster memakai exposure per mata uang/kelas aset dan skenario stres deterministik. Korelasi dinamis adalah pengembangan berikutnya.

### RK-07 — Perlindungan sisi broker untuk order nyata (P2)

- AIGES memverifikasi dukungan protective order (SL di sisi broker) per provider dan instrumen.
- Order tidak dianggap terlindungi sebelum status perlindungannya dikonfirmasi broker.
- Bila perlindungan wajib tidak tersedia, transaksi live ditolak.
- Bila koneksi terputus, entry baru diblokir.
- Setelah tersambung kembali: rekonsiliasi posisi, order, dan SL (`FR-RISK-14`, `FR-BOT-13`).
- Bila SL hilang atau tidak sesuai, emergency policy dijalankan (`FR-RISK-12`).
- SL broker bukan jaminan harga eksekusi. Gap dan slippage tetap dapat membuat kerugian melebihi `planned_risk`.

### RK-08 — Pemisahan ABSTAIN dan REJECT

| Kondisi | Hasil | Pemilik |
|---|---|---|
| Tidak ada setup valid | `ABSTAIN_NO_SETUP` | Research |
| Data tidak cukup atau cacat untuk riset | `ABSTAIN_INSUFFICIENT_DATA` | Research |
| RR berbasis struktur (sebelum biaya provider/akun) tidak layak menurut hipotesis strategi | `ABSTAIN_NO_SETUP` | Research |
| Setup valid | `SIGNAL_CANDIDATE` | Research |
| Akun tidak mampu memenuhi lot minimum | `REJECT` per akun | Risk |
| Risiko akun, risiko gabungan (RK-02), exposure (RK-03), atau stres (RK-05) melewati batas | `REJECT` atau `REDUCE` per akun | Risk |
| Net RR setelah biaya provider/akun di bawah minimum | `REJECT` per akun | Risk |
| Kondisi risiko satu proposal tidak dapat divalidasi | `REJECT` | Risk |
| Kondisi akun atau sistem tidak dapat divalidasi (data basi, rekonsiliasi gagal, kill switch) | `HALT` | Risk |

- Tidak ada nilai baru seperti `BLOCK`. Nilai `RiskDecision` tetap `ALLOW`, `REDUCE`, `REJECT`, `HALT` (ADR-025).
- Satu akun tidak menghapus validitas sinyal untuk akun lain. Contoh: akun A terlalu kecil mendapat `REJECT`, akun B yang memenuhi syarat tetap dapat `ALLOW`, dan Research Signal tetap ada.

### RK-09 — Struktur awal Asset/Account Rules dan Bot Rules

Belum daftar final. Beberapa field hanya berlaku untuk kelas aset atau akun tertentu.

| Asset/Account Rules | Bot Rules |
|---|---|
| Instrumen yang **layak** diperdagangkan akun (kelayakan risiko) | — (cakupan riset bot adalah Scope Configuration, BM-07) |
| Risiko maksimum per trade | Risiko maksimum per trade |
| Risiko gabungan maksimum (RK-02) | Risiko gabungan maksimum |
| Leverage efektif maksimum (RK-03) | Leverage efektif maksimum |
| Exposure maksimum (gross, per instrumen, per mata uang, per kelas aset) | Exposure maksimum |
| Batas cluster mata uang/kelas aset (RK-06) | Batas cluster khusus strategi |
| Batas margin terpakai | Batas margin tambahan |
| Net RR minimum | Net RR minimum |
| Sesi perdagangan yang diizinkan | Sesi perdagangan yang diizinkan |
| Batasan gap/stres (RK-05) | Batasan stres tambahan |

Bot Rules hanya boleh memperketat Asset/Account Rules dan Master Rules. Rules efektif adalah irisan paling ketat (ARCHITECTURE Bab 10.2).

## 4. Definisi yang harus dilengkapi

Disepakati arahnya, tetapi definisinya belum cukup untuk implementasi.

| No | Definisi | Pertanyaan yang harus dijawab |
|---|---|---|
| D-01 | Trading-day dan trading-week boundary | Sumber jam per akun/broker; aturan crypto 24/7; perlakuan DST dan hari libur |
| D-02 | Kebijakan pengurangan risiko saat hard stop | Posisi mana yang dikurangi lebih dulu; kapan menutup dan kapan membiarkan SL bekerja; batas envelope `FR-RISK-12` |
| D-03 | Forward exposure tanpa SL | Bagaimana menghitung forward exposure bila SL hilang atau belum terkonfirmasi (RK-07) |
| D-04 | Metodologi skenario stres | Skenario gap per kelas instrumen, sumber data gap, cara memperbarui dan memberi versi |
| D-05 | Definisi cluster awal | Daftar cluster mata uang/kelas aset untuk P0-C dan cara exposure dipetakan ke cluster |
| D-06 | Field final Asset/Account dan Bot Rules | Validasi tipe dan rentang, field per kelas aset |
| D-07 | Konfirmasi protective order | Bukti konfirmasi per provider (bergantung PoC-05 untuk Exness) |

## 5. Parameter yang menunggu validasi

Tidak diisi dengan angka yang sekadar tampak konservatif. Ketiganya membutuhkan metodologi pengujian.

| No | Parameter | Status |
|---|---|---|
| P-01 | Soft dan hard daily loss limit | `OD-03` |
| P-02 | Batas leverage efektif, exposure, dan risiko gabungan | Baru; diusulkan masuk `OD-03` |
| P-03 | Batas drawdown harian, mingguan, dan peak-to-trough akun | Baru; diusulkan masuk `OD-03` |

### 5.1 Usulan metodologi penetapan angka

1. Ambil distribusi hasil out-of-sample per strategi dari SAKSI (walk-forward), termasuk biaya dan `actual_simulated_risk`.
2. Jalankan Monte Carlo atas distribusi tersebut sebagai stress tail (`FR-SAKSI-13`), dengan memperhitungkan ketergantungan antar-sinyal dan posisi overlap (`SAKSI-C12`).
3. Untuk setiap kombinasi kandidat parameter, hitung peluang akun mencapai drawdown tertentu dalam periode tertentu (`FR-UX-06`) dan frekuensi soft/hard stop terpicu.
4. Pilih parameter berdasarkan target peluang ruin dan target frekuensi henti yang ditetapkan owner lebih dulu, bukan berdasarkan hasil terbaik.
5. Setiap kombinasi yang diuji dicatat di trial registry (RE-12).

Sebelum ada strategi yang lolos SAKSI, angka sementara untuk demo dan simulasi boleh dipakai, tetapi ditandai sebagai asumsi dan tidak dipakai untuk live.

## 6. Rancangan arsitektur konseptual

```text
Risk Configuration (berversi, ADR-032)
  Master Rules > Asset/Account Rules > Bot Rules  -> irisan paling ketat
        |
Risk Engine (terpusat, deterministik)
  Position Sizing (planned_risk, stressed_risk)
  Aggregate Risk (current loss + forward exposure, RK-02)
  Exposure & Effective Leverage (RK-03)
  Margin Utilization
  Drawdown harian/mingguan/peak (RK-04)
  Cluster (RK-06)
        |
Risk Guard: ALLOW / REDUCE / REJECT / HALT (per akun)
        |
Execution Authorization (P2)
  TradeProposal -> Risk validation -> token (FR-RISK-10) -> ExecutionOrder
  -> protective order terkonfirmasi (RK-07)
        |
Status persisten: kill switch, hard stop, HALT (RK-04)
```

## 7. Kesesuaian dengan dokumen terkunci

### 7.1 Sudah sesuai

| Keputusan | Rujukan dokumen |
|---|---|
| Lima besaran risiko terpisah | PRD Bab 8.5, `FR-RISK-02` |
| Master rules berversi, tidak dapat diubah bot | `FR-RISK-01` |
| Batas margin sebagai persentase equity | `FR-RISK-03` |
| Daily loss dari realized + floating, soft/hard stop | `FR-RISK-04` |
| SL dari invalidasi struktur; tidak digeser agar muat | `FR-RISK-06` |
| Cek operasional sebelum entry | `FR-RISK-08` |
| Token otorisasi single-use | `FR-RISK-10` |
| Kill switch dengan restart manual | `FR-RISK-11` |
| Emergency exit dalam envelope | `FR-RISK-12` |
| Rekonsiliasi; mismatch memblokir entry | `FR-RISK-14` |
| Fail-closed pada data basi | `NFR-04` |
| Startup fail-closed | `FR-BOT-09` |
| Safeguard bertingkat | `FR-BOT-06` |
| Lisensi bermasalah tidak meninggalkan posisi tanpa pengelolaan | `FR-PLAT-04` |
| Hierarki rules dan irisan paling ketat | PRD Bab 7.8, ARCHITECTURE Bab 10.2 |

### 7.2 Bertentangan atau belum ada

| No | Dokumen sekarang | Keputusan diskusi |
|---|---|---|
| K-23 | "% saldo" tanpa definisi dasar hitungan, boundary hari, dan tindakan hard stop (Bab 8.5, `FR-RISK-04`) | RK-01, D-01, D-02 |
| K-24 | Tidak ada batas risiko gabungan posisi terbuka + rencana | RK-02 |
| K-25 | "Exposure maksimum" disebut tetapi tidak ditetapkan; tidak ada leverage efektif | RK-03 |
| K-26 | Tidak ada batas drawdown akun harian/mingguan/peak; pemicu otomatis kill switch belum ada; persistensi status belum eksplisit | RK-04 |
| K-27 | `stressed_risk` hanya dilaporkan | RK-05 |
| K-28 | Batas cluster hanya P1/P2 (Portfolio Risk Aggregator) | RK-06 (minimum di SAKSI P0-C) |
| K-29 | Protective order di sisi broker tidak diwajibkan | RK-07 |
| K-30 | Bab 8.5, `FR-RISK-05`, `FR-RISK-06`, `FR-RISK-15` menyebut ABSTAIN untuk kegagalan sizing/RR per akun, bertentangan dengan Bab 7.3 dan ADR-025 | RK-08 |
| K-31 | Isi Asset/Account dan Bot Rules tidak didefinisikan | RK-09, D-06 |
| K-32 | `AS-02` 5–10% sebagai satu-satunya asumsi angka harian; `OD-03` belum memuat leverage efektif, exposure, risiko gabungan, dan drawdown | Bab 5 |

### 7.3 Kode

Kode legacy di `risk-event`:

- Soft 3% dan hard 5% harian berbasis equity, PnL realized + floating (`PortfolioState`).
- `capital_allocation_cap_pct` diartikan per posisi dan `max_margin_utilization_pct = 1.0`, bertentangan dengan keputusan owner soal batas margin (G-10).
- Nilai konstanta di kode, bukan konfigurasi berversi (G-10, `T0-09`/`T0-10`).
- Kegagalan sizing sudah menghasilkan `REJECT`, sejalan dengan RK-08.
- `f64`, bukan desimal (G-13, `T0-08`).

Tidak ada perubahan kode dari catatan ini sebelum PRD diperbarui. Task Tahap 0 yang sudah ada tidak berubah.

## 8. Usulan perubahan dokumen (belum diterapkan)

| Dokumen | Bagian | Usulan |
|---|---|---|
| PRD | Bab 8.5 | Prinsip Bab 1; definisi daily loss (RK-01); risiko gabungan (RK-02); leverage efektif dan jenis exposure (RK-03); drawdown tiga horizon (RK-04); stres membatasi sizing (RK-05) |
| PRD | Bab 8.5, `FR-RISK-05`, `06`, `15` | Ganti "ABSTAIN" menjadi `REJECT`/`REDUCE` per akun untuk kegagalan sizing dan net RR setelah biaya; pertahankan ABSTAIN hanya untuk kondisi Research (RK-08, K-30) |
| PRD | `FR-RISK-04` | Basis equity awal hari, boundary eksplisit, tindakan per status (RK-01) |
| PRD | `FR-RISK-11` | Pemicu otomatis dari drawdown akun; status persisten (RK-04) |
| PRD | Requirement baru | Risiko gabungan (RK-02), leverage efektif dan exposure (RK-03), cluster minimum di P0-C (RK-06), protective order P2 (RK-07) |
| PRD | `AS-02`, `OD-03` | Perluas `OD-03` dengan P-02 dan P-03; tambahkan metodologi Bab 5.1 |
| PRD | Bab 7.8 | Struktur awal field Asset/Account dan Bot Rules (RK-09) |
| ARCHITECTURE | Bab 10 | Komponen Risk Engine pada Bab 6; status persisten; urutan validasi RK-02 → RK-03 → RK-05 → margin |
| ARCHITECTURE | Bab 12 | Konfirmasi protective order dan perilaku saat koneksi putus (RK-07) |
