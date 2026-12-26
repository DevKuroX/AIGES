# Dev Note: Kandidat strategi untuk diuji nanti

| Atribut | Nilai |
|---|---|
| Tanggal | 26 Desember 2026 |
| Jenis | Dokumen pendukung, daftar ide. **Bukan source of truth, keputusan, spesifikasi, atau perintah implementasi** |
| Status semua kandidat | `CANDIDATE / NOT APPROVED / NOT TESTED`. Label dokumen saja, bukan nilai `CandidateLifecycle` di PRD |
| Tidak mengubah | EWMAC 16/64 sebagai kandidat baseline, `OD-17`, pembukaan P0-B, arsitektur, dan acceptance criteria |

**Arahan owner:** lebih banyak strategi diuji nanti, sesudah alat ujinya akurat. P0-B memakai 1–2 strategi (`FR-RESEARCH-05`); sisanya masuk strategy library di P1.2 (`FR-RESEARCH-18`, batch P12-01 dan P12-02).

**Sumber:** satu infografik media sosial (berlabel ilustrasi, bukan hasil backtest) dan daftar 30 kandidat dari sesi AI yang dikirim owner. Keduanya bukan bukti. Pengelompokan dan catatan di bawah adalah penilaian auditor.

## 1. Kandidat per keluarga

Satu keluarga dihitung satu suara (PRD Bab 7.6). Pembagian ini usulan; pengelompokan resmi masih bagian dari `OD-17`.

| Keluarga | Isi | Hipotesis | Catatan |
|---|---|---|---|
| 1. Trend | EWMAC 16/64 (kandidat baseline), Donchian, time-series momentum, trend pullback, ATR channel breakout | Arah yang sudah berjalan cenderung lanjut | Trend pullback bergantung pada tren yang sama, jadi bukan bukti independen dari EWMAC |
| 2. Mean reversion | Bollinger, z-score, RSI, range boundary fade | Harga yang terlalu jauh dari rata-rata cenderung kembali | Bollinger dan z-score pada dasarnya rumus yang sama. Cukup satu wakil dulu |
| 3. Ekspansi volatilitas | Volatility compression, volatility expansion breakout, inside bar, opening range breakout | Pasar yang tenang diikuti gerakan besar | Opening range butuh bar lebih kecil dari H1; histori baseline forex adalah H1 |
| 4. Breakout gagal | Failed breakout reversal, liquidity sweep reversal | Penembusan yang gagal diikuti pembalikan | Sweep butuh data intraday; riset domain menyarankan ditunda |
| 5. Kekuatan antar-instrumen | Relative strength rotation, cross-asset momentum | Instrumen terkuat mengungguli yang lain | Dekat dengan keluarga 1. Eksposur mata uang yang sama harus dibatasi |
| 6. Nilai relatif | Pairs trading, cointegration spread, currency basket reversion | Hubungan antar-instrumen kembali normal | Aturan posisi ganda belum ditemukan di PRD dan ARCHITECTURE. Perlu desain dan keputusan owner |
| 7. Carry | FX carry | Selisih suku bunga memberi return | Lihat Bab 2 |
| 8. Waktu dan peristiwa | Seasonal pattern, calendar event drift | Return berpola pada waktu atau sekitar rilis | Risiko kebetulan tinggi. Kalender adalah pengendali risiko (K-43), jadi memakainya sebagai sinyal harus lolos jalur promosi |

## 2. Belum bisa diuji karena datanya

| Kandidat | Hambatan |
|---|---|
| FX carry | PoC Exness: histori swap tidak tersedia, dan carry positif di akun Standard dibatasi 0. Sisi untungnya mungkin tidak pernah diterima di akun itu |
| VWAP reversion, market profile | Volume forex dari broker adalah tick volume, bukan volume pasar |
| Order flow imbalance | Butuh data transaksi atau order flow; ketersediaannya untuk forex retail belum terverifikasi |
| Volatility risk premium | Butuh data volatilitas opsi, belum ada sumbernya di AIGES |

## 3. Bukan strategi mandiri

| Nama | Lebih tepat sebagai |
|---|---|
| Volatility-adjusted momentum | Cara menormalkan sinyal atau ukuran posisi |
| Multi-timeframe trend | Filter untuk strategi lain |
| Trend + carry | Penggabungan dua keluarga (`FR-RESEARCH-11`) |
| Adaptive regime strategy | Router strategi (`FR-RESEARCH-20`) |

## 4. Tidak masuk kandidat

- **Grid, martingale, dan averaging down.** PRD melarang averaging melawan posisi secara umum (`FR-BOT-03`), bukan hanya yang tanpa batas. Penambahan posisi hanya sah bila seluruh rencananya ditulis sebelum posisi pertama (`FR-RISK-23`).
- **Arbitrase latency.** Butuh infrastruktur dan kecepatan khusus.

## 5. Usulan urutan uji (belum diputuskan)

- Daftar yang dikirim owner: EWMAC → trend pullback → mean reversion → Donchian → volatility compression/expansion → failed breakout → FX carry → pairs trading.
- Usulan auditor: mean reversion naik ke nomor 2, supaya strategi kedua menguji perilaku pasar yang berbeda. Carry dan pairs menunggu hambatannya selesai.

## 6. Syarat sebelum sebuah kandidat diuji

- Hipotesisnya bisa dibuktikan salah, dan keluarganya ditulis.
- Aturan entry, exit, timeframe, stop, timeout, invalidasi, dan kondisi ABSTAIN dikunci sebelum hasil dilihat.
- Data dan biaya yang dibutuhkan sudah tersedia.
- Alat uji lolos suite sintetis lebih dulu (`FR-SAKSI-22`).
- Semua percobaan dicatat, termasuk yang gagal (`FR-RESEARCH-23`), dan dikoreksi untuk multiple testing (`SP-03`).
- Dinilai setelah biaya pada holdout yang belum pernah dilihat. `INCONCLUSIVE` bila sampel belum cukup.
- Khusus pairs: dua posisi dinilai sebagai satu paket, termasuk hedge ratio, biaya kedua sisi, dan kegagalan salah satu sisi.
