# Rekonsiliasi temuan, batch, dan rencana perbaikan P0

24 Desember 2026, dasar `main` `4aa567b`. Dokumen ini memetakan semua temuan lama dan rencana PR 1–13 ke batch, sesudah keputusan owner K-16 s.d. K-18 (ROADMAP 3.5). Status temuan resmi tetap di [`bug_finding.md`](../../bug_finding.md); status batch tetap di [`STATUS.md`](../../../roadmap/STATUS.md).

Tidak ada temuan yang dihapus atau diturunkan severity-nya. Tidak ada kode yang berubah.

**Catatan 25 Des 2026:** delapan batch P0 di dokumen ini sudah dilebur (K-28). P0A-15 → P0A-12, P0A-20 → P0A-17, P0A-09 → P0A-06, T0X-01 → P0A-13, P0B-15 → P0B-11, P0C-05 → P0C-06, P0C-08 → P0C-07, P0D-04 → P0D-03. Tabel di bawah adalah keadaan 24 Des; tujuan yang berlaku ada di `bug_finding.md` dan STATUS.

## 1. Jumlah batch

Dihitung dari field `Status` tiap file di `docs/roadmap/batches/`.

| | Selesai | Siap | Draft | Total |
|---|---|---|---|---|
| Sebelum (`4aa567b`) | 8 | 1 (T0X-01) | 51 | **60** |
| Batch baru dengan definisi lengkap | — | +5 (P0A-11..15), +1 (P0B-12) | +1 (P0B-13) | +7 |
| Draft lama yang dilengkapi | — | +2 (P0B-10, P0B-11) | −2 | 0 |
| Batch baru berstatus kerangka | — | — | +9 (P0A-16..21, P0B-14, P0B-15, P0C-09) | +9 |
| **Sesudah** | **8** | **9** | **59** | **76** |

Laporan percakapan sebelumnya sempat menyebut "sekitar 57 batch, 7 Selesai" dan "52 dari 57". Angka itu keliru; yang benar 60 batch dengan 8 `Selesai`. "Sembilan batch gelombang 1" = 7 batch baru + 2 Draft lama yang dilengkapi.

## 2. Rencana PR 1–13

| PR | Isi | Batch sekarang |
|---|---|---|
| 1 | Registry lengkap, K-7, istilah status, audit ulang batch lama | PR dokumen ini. Audit ulang P0A-01, P0A-02, P0B-01, P0B-02 dikerjakan auditor terpisah dan **belum dilakukan** |
| 2 | Gerbang izin job, `team_id`, pasar job | P0B-11 |
| 3 | Payload mentah dan bangun ulang | P0A-11 |
| 4 | Run SAKSI campuran versi harga | P0C-09 |
| 5 | Token attempt | P0B-13 |
| 6 | Buka DB bersamaan; baris antrean rusak | P0B-12; P0B-13 |
| 7 | Kunci alami | P0A-18 |
| 8 | Venue Exness; mata uang provider | P0A-15; P0A-17 |
| 9 | Kalibrasi gap point-in-time | P0B-14 |
| 10 | Klien Exness 401/1001; jeda permintaan | P0A-12 |
| 11 | Recorder di dalam daemon; penjaga akun demo | P0A-08; P0A-19 |
| 12 | Temuan Low per domain | Dibagi ke batch di Bab 3 |
| 13 | Panduan backup, upgrade, rollback | P0A-13 |

## 3. Temuan yang masih terbuka

| Batch | Temuan |
|---|---|
| P0A-05 | `P0A-04-F1`, `P0A-04-F3` |
| P0A-06 | `F-06` |
| P0A-08 | `AUD-P0-WORKER-05`, `-18`, `-23`, `-28`, `-34`, `AUD-P0-SAKSI-12`, `P0A-02-F2` |
| P0A-11 | `AUD-P0-DATA-12` |
| P0A-12 | `P0A-03-F2`, `P0A-04-F2`, `F-33`, `AUD-P0-WORKER-36` |
| P0A-13 | `F-64` |
| P0A-14 | `AUD-P0-WORKER-33`, `F-16` |
| P0A-15 | `AUD-P0-DATA-14` |
| P0A-16 | `P0A-03-F1` (sisa: baseline baru), `F-31`, `P0B-03-F1`, `AUD-P0-STORAGE-21`, `-26` |
| P0A-17 | `AUD-P0-DATA-10`, `P0A-03-F3` |
| P0A-18 | `AUD-P0-STORAGE-15`, `-30` |
| P0A-19 | `AUD-P0-WORKER-30`, `AUD-P0-WORKER-35` |
| P0A-20 | `AUD-P0-RESEARCH-23`, `-24`, `F-08`, `F-27`, `F-42` (sisa), `P0A-03-F4` |
| P0A-21 | `F-10` |
| P0B-06 | `AUD-P0-RESEARCH-12` (dugaan), `AUD-P0-RESEARCH-20`, `-26` |
| P0B-11 | `P0B-02-A2`, `AUD-P0-WORKER-21` |
| P0B-12 | `AUD-P0-STORAGE-14`, `-23`, `-25`, `-29` |
| P0B-13 | `AUD-P0-STORAGE-12`, `-20`, `AUD-P0-WORKER-29` |
| P0B-14 | `P0B-03-A6`, `AUD-P0-DATA-13`, `AUD-P0-RESEARCH-17` |
| P0B-15 | `AUD-P0-STORAGE-19` |
| P0C-01 | `AUD-P0-SAKSI-14` |
| P0C-02 | `AUD-P0-RISK-15`, `-16`, `AUD-P0-RESEARCH-18` |
| P0C-04 | `F-19`, `F-70` (PC owner tanpa `tzdata`; CI menjalankan suite penuh) |
| P0C-07 | `F-11` |
| P0C-09 | `AUD-P0-STORAGE-24`, `-27` |
| P22-01 | `F-15` |
| P24-01 | `F-14`, `P0A-02-F1`, `P0A-02-F4` (diterima sementara, K-9; dibuka lagi sebelum distribusi) |
| Owner | `F-13` (rotasi kredensial di folder proyek lama) |

Tanpa batch: `F-07` (Low, sisa: `tracing` sudah `ACCEPTED` tetapi belum dipakai; dinilai ulang saat P0A-08), `F-20` dan `F-22` (Low, ruang disk PC; aturan 8 GB ada di README batch).

### Temuan baru dari PR ini: `AUD-P0-WORKER-35`

- **Expected:** feed yang diam saat pasar buka tercatat `GAP`.
- **Actual:** sekali di CI Windows tercatat `PROVIDER_UNAVAILABLE`, yaitu jenis untuk koneksi putus. Kode di SHA itu sama dengan `main` `4aa567b`, yang sebelumnya hijau.
- **Reproduksi:** belum ada; test bergantung pada waktu nyata satu detik.
- **Dugaan:** koneksi lebih dulu dianggap putus sebelum batas diam tercapai, karena runner lambat. Belum terbukti, dan bisa juga cacat recorder.
- **Dampak:** CI merah tanpa perubahan kode; bila penyebabnya recorder, jenis gap di data bisa salah.

### Tambahan 25 Des 2026: `AUD-P0-WORKER-36`

- **Expected:** test lulus bila recorder menyimpan satu kalender per hari per instrumen, dan gagal bila tidak.
- **Actual:** CI Ubuntu di `main` `6a7b234` gagal: `one calendar per day for EURGBP`, `left: 1 right: 2`. PR #87 tidak mengubah kode Rust, dan CI PR itu hijau. Percobaan kedua di SHA yang sama hijau.
- **Akar masalah:** test menunggu 4 kalender di seluruh DB. Migrasi 0002 sudah mengisi satu kalender IDX, sehingga syarat terpenuhi saat baru 3 kalender Exness tersimpan. Kalender EURGBP hari kedua belum ada ketika test membaca. `daily_calendar_refresh_keeps_reading_ticks_and_retries_failures` punya cacat yang sama: 1 kalender IDX + 1 kalender awal sudah memenuhi syarat 2.
- **Reproduksi** (Linux, `6a7b234`, perubahan sementara di worktree terpisah):

| Keadaan | Test EURUSD/EURGBP | Test BTCUSD |
|---|---|---|
| Kode asli, 24 kali (12 di antaranya CPU penuh) | lulus | tidak diulang |
| Jeda 300 ms sebelum tiap kalender disimpan | gagal, pesan sama dengan CI | lulus |
| Jeda sama, syarat tunggu dihitung per instrumen | lulus | lulus |
| Refresh harian tidak menyimpan kalender | gagal | **lulus (salah)** |
| Refresh tidak menyimpan, syarat tunggu per instrumen | gagal | gagal |

- **Dampak:** CI merah tanpa perubahan kode, dan kegagalan menyimpan kalender hari kedua tidak terlihat di test BTCUSD. Recorder sendiri benar.
- **Tidak dibuktikan:** `AUD-P0-WORKER-35` punya sebab yang sama. Test itu tidak memakai kalender hari kedua, jadi tetap `INCONCLUSIVE`.

### Tambahan 25 Des 2026: `AUD-P0-RESEARCH-26`

- **Expected:** STATUS membedakan modul yang teruji dari fitur yang sudah dipakai mesin.
- **Actual:** B-09 dan B-10 tertulis `Selesai` tanpa keterangan. Pencarian di `apps/` dan `crates/` menunjukkan `combine_forecasts_and_gates` dan `record_exit_event` hanya dipanggil test.
- **Dampak:** tidak ada hasil yang salah. Risikonya, status dibaca seolah penggabungan sinyal dan event exit sudah berjalan.
- **Usulan fix:** disambung di P0B-06; sampai itu STATUS menulis **Modul saja**.

## 4. Temuan lama yang sudah tertutup

| Temuan | Ditutup oleh |
|---|---|
| `F-01` s.d. `F-05`, `F-07` (format) | PR #50 |
| `F-09` | PR #48 |
| `F-12` | B-04: konversi kurs akun, PR #58 |
| `F-17` | PR #49 |
| `F-18` | Remote tinggal satu branch (`main`) pada 24 Des 2026 |
| `F-21` | Recorder live 61 menit, P0A-01 dan P0A-10 |
| `F-23`, `F-24` | Keputusan K-2, K-3, PR #52 |
| `F-26`, `F-28`, `F-47`, `F-61`, `F-63` | Terjelaskan atau selesai; laporan di `docs/reports/legacy/` |
| `F-30` | `InstanceLock` juga dipakai job CLI, PR #81 |
| `F-39` | Lingkungan: blokir ISP; cara kerjanya ada di README batch Bab 5 |
| `F-43` | PR #55 |
| `F-48` | `AUD-P0-WORKER-08`, PR #81 |
| `F-73`, `F-75` | P0B-03, PR #70 |
| `F-74` | `AUD-P0-RISK-08`, PR #77 |
| `F-80` | `AUD-P0-RESEARCH-09`, PR #80 |
| `F-81` | `AUD-P0-RESEARCH-10`, PR #80 |
| `P0B-01-A2` | PR #61 |
| `P0A-01-F3`, `P0A-10-F1`, `-F2`, `-F3` | Deviasi tercatat dan diterima di laporan P0A-10 |
| `P0A-02-F3` | Satuan waktu arsip ditangani adapter Binance, PR #73 |
| `P0A-10-F4` | Diterima owner, K-15 |
| `P0A-10-A1`, `-A3`, `P0A-04-A2` | Laporan audit batch masing-masing |

`F-25`, `F-29`, `F-32`, `F-34` s.d. `F-38`, `F-40`, `F-41`, `F-45`, `F-46`, `F-60`, `F-62`, `F-71`, `F-72`, dan temuan `-A` lain sudah punya baris di registry format lama. 108 temuan audit fase P0 berstatus `RESOLVED` di registry.

## 5. Requirement yang belum dimuat batch mana pun

| Requirement | Batch sekarang |
|---|---|
| `FR-DATA-03` bar multi-timeframe | P0A-21 |
| `FR-RESEARCH-23` registri trial | P0B-06, wajib aktif sebelum backtest pertama |
| `FR-DATA-14` profil spread, `FR-EVENT-09` ukuran warm-up | P0A-08; penerapan `WARM_UP` di P0A-06 |
| `FR-DATA-12` desain skor provider | P0A-07 |
| `FR-SAKSI-23` desain heatmap | P0C-08 |

## 6. Menunggu owner

Daftarnya ada di STATUS Bab "Prasyarat owner" dan "Gerbang keputusan owner". Dua usul kenaikan severity (`AUD-P0-DATA-12` dan `AUD-P0-STORAGE-24`, Medium → High) belum diterapkan.
