# STATUS — Tracker task AIGES

Satu-satunya tempat untuk melihat **kondisi aktual setiap task**: mana yang sudah, sebagian, belum, menunggu keputusan, atau terhalang, beserta alasannya. Dibuat atas keputusan owner 20 Des 2026.

- **Daftar kerja dan isi task** tetap ada di [`ROADMAP.md`](ROADMAP.md) Bab 4 dan 6. File ini tidak mengubah scope.
- **Unit kerja** ada di [`batches/`](batches/README.md): 1 batch = 1 file = 1 branch = 1 PR = 1 sesi agen.
- **Laporan** setiap batch ter-commit di [`docs/reports/`](../reports/README.md).
- **Diperbarui di setiap PR.** Batch yang mengubah status task wajib memperbarui barisnya di sini (dan kolom status/evidence ROADMAP). CI `roadmap-status` gagal bila ada task ROADMAP tanpa baris, status tidak sah, alasan kosong, atau status di sini berbeda dengan kata pertama sel status ROADMAP.

**Status yang sah:** `Selesai` · `Sebagian` · `Berjalan` · `Belum mulai` · `Menunggu keputusan` · `Terhalang` · `Tidak diperlukan`. Selain `Selesai` dan `Belum mulai`, kolom **Alasan** wajib diisi. Kolom **Batch** menunjuk batch yang mengerjakan atau akan mengerjakan task itu; task yang tidak butuh coding (keputusan owner, mis. D-01, atau aksi owner seperti ToS A-04) tidak punya batch. Untuk `Belum mulai`, kolom Alasan menyebut apakah task **bisa mulai** sekarang dan apa yang ditunggu. `Selesai` dengan Alasan diawali **Modul saja** berarti kodenya lengkap dan teruji, tetapi belum dipanggil job mana pun ([`batches/README.md`](batches/README.md) Bab 4).

Terakhir disinkronkan: 30 Des 2026 (P21-04 `Review` — order manual lewat Engine API `serve-trading`, kontrak `docs/api/manual-order-v1.md`, tanpa migrasi, PoC 1.000 urutan acak 0 pelanggaran, 10/10 mutasi `KILLED`, bug `P21-04-B1` ditutup; sebelumnya P0B-07 `Review` — validator sinyal anti-lookahead/dedup/umur dengan hitung ulang baca-saja, `docs/reports/P0B-07.md`; sebelumnya K-57: wewenang lead, P1/P2 untuk demo, satu daftar keputusan owner; sebelumnya P21-02 `Review` — pengirim order `submit_manual_order`, gerbang pra-kirim `0018`, pemulihan `SIGKILL`, rekonsiliasi `FR-BOT-13`/`FR-RISK-14`, tutup posisi saat kill switch aktif `FR-BOT-29` c, penutupan `P15-01-A5`/`A6`/`A7`, `P21-01-A5`, `P21-02-A1..A6`, `docs/reports/P21-02.md`; P21-05 `Review` — penilaian order manual `FR-BOT-29` (peringatan batas risiko, penolakan kondisi tidak aman, hash verdict/warnings), `docs/reports/P21-05.md`; sebelumnya P21-01 `Review` — adapter eksekusi Exness hanya demo, temuan audit `P21-01-A1` s.d. `-A4` ditutup di kepala fix, `docs/reports/P21-01.md`; sebelumnya P0B-20 `Selesai` — bukti di kartu sinyal menutup `P14-08-F1`, `docs/reports/P0B-20.md`; sebelumnya P0A-26 `Selesai` — kalender eksplisit untuk job backfill Exness, `docs/reports/P0A-26.md`; sebelumnya P0A-25 `Selesai` sesudah audit independen, `docs/reports/P0A-25-audit.md`: kalender v0.4; P0B-16 `Selesai` sesudah audit independen, `docs/reports/P0B-16-audit.md` — tabel penyimpanan strategi opsi B migrasi `0016`, penghapusan penulis opsi A, penutupan `P0B-06-A8`/`A9`/bagian penyimpanan `A10`/sisa `AUD-P0-RESEARCH-26`; sebelumnya P0B-06 `Selesai` sesudah audit independen, `docs/reports/P0B-06-audit.md`: 7 bug diperbaiki auditor (`P0B-06-A1` s.d. `-A7`), 3 temuan Low terbuka; hanya data sintetis, opsi A tanpa migrasi `K-56`). Sebelumnya 28 Des 2026 (P0B-06 `Siap`: izin mulai diberikan owner, dengan batas K-56. K-56: penyimpanan P0B-06 memakai opsi A tanpa migrasi untuk demo sintetis, opsi B wajib sebelum data historis asli, dan `not_applicable` di lima kolom lama ditolak. K-55: akibat K-54 ditegaskan, profil gap sintetis dibatasi ke data sintetis dan `F-75` wajib di Tier 1 (`AUD-P0-RISK-17`); usulan penyimpanan P0B-06 ditulis. K-54: kalender harus mencakup timeout, masa berlaku event exit, dan tipe data EWMAC tanpa TP dikunci; tabel dan migrasinya belum disetujui. Spesifikasi P0B-06 ditulis, tetap `Draft` tanpa izin coding. P0A-24 `Selesai` sesudah audit independen, `docs/reports/P0A-24-audit.md`; `P0A-21-A5`, `-A7`, `-A9` `RESOLVED` dengan bukti sintetis. Isinya: migrasi `0015`, identitas kalender `calendar_sha256`, urutan `observation_id` + fail-closed `INVALID`/`received_order_untrusted`, dual digest, 19/19 mutasi `KILLED`. K-53: target demo P0A-24 → P0B-06 → demo data sintetis, generasi seri bar harian per kalender, syarat merge P0A-24; batch P0A-24 `Siap` untuk `P0A-21-A5`, `-A7`, `-A9`. K-52: aturan R4 batch P0B-04 diganti owner; R1–R4 `PASS`, P0B-04 dan B-01 `Selesai`. K-51: keputusan owner atas `P0B-04-A8` s.d. `-A12`, `T1`, dan `T2`; PRD v0.23, ROADMAP v1.43, spesifikasi EWMAC v1 diperbarui; audit ulang `b93f142` R1–R3 `PASS`, R4 `FAIL` menurut aturan lama. K-50: persetujuan owner atas usulan audit `P0B-04-A1` s.d. `-A5`; spesifikasi EWMAC v1 diperbaiki untuk `A1`–`A7` dan audit ulang `91a34c3` tetap R4 `FAIL`, jadi batch P0B-04 kembali `Berjalan`. K-49: perincian spesifikasi EWMAC v1 dikunci, P0B-05 bukan lagi syarat mulai P0B-06, histori harga tetap tertutup, P0B-04 kembali `Berjalan` karena R4 `FAIL`; K-48: strategi awal P0-B S1–S9 dikunci sebagai hipotesis, `OD-17` ditutup untuk spesifikasi strategi, `OD-21` ditutup; K-45: `p0a-22/db` baseline acuan, canonical bersyarat; K-46: perubahan kalender = dataset generation baru; K-47: pair tanpa kalender valid ditolak; `P0A-21-A5`, `-A7`, `-A9` menjadi prasyarat P0B-06; dependensi yang sudah selesai dirapikan; P0A-23 ditambahkan untuk K-47 dan `Selesai` sesudah uji mutasinya diulang auditor). Sebelumnya 26 Des 2026 (K-44: Market Data Digest tanpa `data_quality`/`availability` sebagai pembanding data pasar, Full Database Digest tetap dihitung, P0A-22 `Selesai`; berita pindah ke P1 sebagai P11-03, `OD-14` ditutup, `OD-06` ditutup untuk kalender ekonomi, K-43; P0B-14 `Selesai`, K-41; P0A-22 ditambahkan untuk `P0A-16-F2`, K-42; P0A-16 `Selesai` — kriteria 1 crypto diterima sebagai pengecualian terbatas volume dari raw payload Exness, K-40; K-38; PoC Alpaca, K-39; baseline 29 gelombang, K-37; P0A-21 `Selesai`; P0A-12 `Selesai` dengan catatan, K-34; `F-08` diterima, K-35; VPS sampai 3 sesi, K-36; P0A-18 `Selesai`; P0B-09 dipindah ke sesudah P0A-21). Sebelumnya 25 Des 2026 (K-33: kredensial demo di VPS, laptop hanya untuk bukti Windows; jadwal gelombang 1 sampai 4, P0A-19 `Siap`, P0B-10, P0B-12, P0B-13 selesai; K-25 disetujui dengan batasan, K-27 final, K-32; K-29 saham lewat MT5, K-30 pemeriksaan sesuai risiko, K-31 dua environment; P0A-11 selesai; kode P0A-12 masuk, PoC Exness-nya masih menunggu; P0B-11 selesai, B-07 tetap `Sebagian`; K-24 final; delapan batch P0 dilebur, K-24..K-28; label **Modul saja** untuk B-04, B-09, B-10; `AUD-P0-WORKER-36` masuk P0A-12). Sebelumnya 24 Des 2026 (rekonsiliasi temuan dan batch, [`rekonsiliasi-temuan.md`](../reports/phase-audit/P0/rekonsiliasi-temuan.md); K-16..K-18; pecahan batch UI dan order manual, K-20..K-23).

## Ringkasan

Angka di tabel ini dihitung ulang oleh CI dari baris task (`roadmap-status`). Kalau dua PR paralel bentrok di sini, isi dengan angka hasil hitung, bukan salah satu sisi.

| Fase | Selesai | Sebagian | Berjalan | Belum mulai | Menunggu keputusan | Terhalang | Tidak diperlukan |
|---|---|---|---|---|---|---|---|
| Tahap 0 — Penyelarasan kode | 18 | 2 | 0 | 0 | 0 | 0 | 1 |
| P0-A — Data Foundation | 6 | 5 | 0 | 0 | 0 | 1 | 0 |
| P0-B — Research Baseline | 6 | 3 | 0 | 2 | 0 | 0 | 0 |
| P0-C — SAKSI | 0 | 1 | 0 | 7 | 1 | 0 | 0 |
| P0-D — Statistical Evaluation | 0 | 0 | 0 | 4 | 1 | 0 | 0 |
| P1 — Expansion | 0 | 2 | 0 | 4 | 0 | 0 | 0 |
| P2 — Execution | 0 | 1 | 0 | 4 | 0 | 0 | 0 |
| PoC wajib | 4 | 2 | 0 | 4 | 0 | 0 | 1 |

Dari 6 task P0-B yang `Selesai`, dua (B-04, B-10) masih **Modul saja**; B-01 adalah spesifikasi. B-02, B-06, dan B-09 baru dipakai job EWMAC dengan data sintetis (K-56).

## Rencana batch (0 → live)

Detail dan aturan di [`batches/README.md`](batches/README.md). **Siap** = boleh dikerjakan sekarang. **Draft** = sudah dipetakan, tapi isinya dilengkapi auditor saat dependensinya hampir selesai. Paralel hanya untuk pasangan yang saling dideklarasikan di header batch (dicek CI).

Maksimal 3 sesi bersamaan di VPS dan 2 di laptop (K-31, K-36). Tiga sesi hanya bila ketiganya tidak bentrok. Dua batch Critical boleh bersamaan bila saling dideklarasikan dan filenya tidak bertumpuk (K-32); masing-masing tetap diaudit sebelum merge. Permintaan REST Exness dari dua batch jangan bersamaan, karena batasnya per akun.

**Jadwal gelombang: baseline rencana (K-37, 26 Des 2026).** Ini **estimasi urutan, bukan komitmen tanggal**. Saat ditetapkan, sebelum P0A-18 merge: 71 batch = 17 selesai + 54 tersisa, dalam 29 gelombang (P0 13, P1 8, P2 8). Sesudah K-43, perkiraan P1 menjadi 9 gelombang. Angka terkini ada di "Jumlah batch" di bawah. Syarat perkiraannya: keputusan owner tersedia tepat waktu, PoC data saham MT5 cukup, dan strategi lulus uji statistik. Bila strategi `FAIL`, P1 tetap tertutup.

Dihitung dari dependensi, `Touches`, dan migrasi di tiap file batch, dengan paling banyak 3 sesi. Diperiksa ulang setiap kali sebuah batch naik ke `Siap`. Batch yang sudah `Siap` tidak menunggu batch lain yang tidak berhubungan. Status tiap batch hanya dibaca dari tabel batch di bawah: `Siap` (boleh mulai), `Berjalan` (sedang dikerjakan), `Review` (PR terbuka), `Selesai` (sudah merge; untuk Critical termasuk verdict auditor).

Semua gelombang P0 berjalan di VPS. **C** = Critical, **H** = High.

| Gelombang | Batch | Mulai sesudah |
|---|---|---|
| 1 dan 2 (selesai) | P0A-17, P0A-13 bagian A, P0C-09, P0A-19 | — |
| 3 (selesai) | P0A-18 **C** | — |
| 4 | P0A-21 **C** (selesai) · P0A-16 **H** (selesai) · P0B-04 **C** (selesai) | — |
| 5 | P0B-14 **C** (selesai) · P0A-22 **H** (selesai) · P0B-05 **C** · P0C-01 **C** | P0B-05: keputusan model swap historis (K-48 S5; P0B-04 selesai); P0C-01: sisa OD-15, O-13 |
| 6 | P0A-07 **C** · P0C-02 **C** | P0B-14 (selesai), P0C-01; P0C-02: definisi forward exposure |
| 7 | P0B-06 **C** · P0C-04 **C** | P0B-06: selesai (sintetis); P0C-04: P0C-02 |
| 8 | P0A-08 **C** · P0B-07 **C** · P0C-03 **C** | P0A-14; P0B-06; P0C-01 |
| 9 | P0A-05 **H** · P0A-06 **H** · P0D-01 **C** | PoC MT5; P0A-08, durasi blackout dan perilaku saat kalender gagal; P0B-05, OD-08 |
| 10 | P0B-08 **H** | P0A-07, rumus Discovery (sisa OD-17, K-48) |
| 11 | P0B-09 **C** | Ambang shock (P0A-21 selesai) |
| 12 | P0C-07 **H** | P0C-01, P0C-03, P0A-08 |
| 13 | P0C-06 **H** | semua batch P0-A, P0-B, dan P0-C yang disebut di file batch-nya |
| 14 | P0D-02 **C** | P0C-06, P0D-01 |
| 15 | P0D-03 **H** | P0D-02 |

Di luar gelombang:

| Batch | Mesin | Kapan |
|---|---|---|
| P0A-14 **C** | VPS | Saat tidak ada build berat; sesudah owner menyetujui jam mulai dan `sudo`. Selesai sebelum gelombang 8 |
| P0A-13 bagian B **H** | Laptop | Saat owner hadir; tidak menahan gelombang lain |
| PoC histori MT5 | Laptop | Mulai 28 Des 2026, saat pasar buka. Prasyarat P0A-05. Memulainya bukan bukti bahwa data saham akan tersedia |
| PoC histori Alpaca | VPS | Bisa kapan saja; ringan, tanpa build. Jalur kedua data riset saham (K-39) |

P1 dan P2 dibuka sebelum P0 lulus **hanya** untuk akun demo dan rilis demo 12 Jan 2027 (K-57); P0 tetap wajib lulus sebelum akun live. Pembagiannya masih kasar:

| Gelombang P1 | Batch | Gelombang P2 | Batch |
|---|---|---|---|
| 1 | P11-03 · P11-01 · P14-01 | 1 | P21-01 · P24-01 |
| 2 | P14-02 · P11-02 | 2 | P21-02 |
| 3 | P12-01 · P14-03 | 3 | P21-03 |
| 4 | P12-02 · P12-03 · P14-05 | 4 | P21-04 |
| 5 | P12-04 · P13-01 · P14-06 | 5 | P22-01 · P23-01 |
| 6 | P13-02 · P13-03 · P14-04 | 6 | P22-02 · P25-01 |
| 7 | P15-01 | 7 | P25-02 |
| 8 | P15-02 | 8 | P25-03 |
| 9 | P15-03 | — | — |

P11-03 ditaruh di gelombang 1 supaya berita terekam sejak awal P1 (K-43). P11-03, P14-02, dan P12-01 sama-sama menambah migrasi, jadi masing-masing di gelombang berbeda. Akibatnya P14-02 mundur satu gelombang dan P1 menjadi 9 gelombang, satu lebih banyak dari perkiraan K-37. Bila P11-03 ditaruh di gelombang 2, P1 bisa tetap 8 gelombang, tetapi perekaman berita mulai lebih lambat.

Hasil pemeriksaan pasangan di `ffab66f` (file di `Touches`, migrasi, dependensi):

| Pasangan | Hasil |
|---|---|
| P0A-17 + P0A-13 bagian A | **Boleh.** Tidak ada file, migrasi, atau dependensi yang sama |
| P0C-09 + P0A-19 | **Boleh.** P0C-09 di storage, `runner.rs`, dan SAKSI; P0A-19 di klien Exness, `recorder_runner.rs`, dan `daemon.rs`. Hanya P0C-09 yang menambah migrasi. File test dipisah per nama |
| P0A-17 + P0C-09 | **Tidak.** Sama-sama mengubah `runner.rs` dan `intraday.rs` masuk cakupan keduanya |
| P0A-17 + P0A-19 | **Tidak.** Sama-sama mengubah `recorder_runner.rs` dan `Cargo.toml` |
| P0A-21 + P0A-16 (dicek di `c46ed29`) | **Boleh.** P0A-16 tidak mengubah kode. P0A-21 memakai salinan DB forex lama, jadi tidak menunggu hasil P0A-16 |
| P0A-21 + P0A-07 | **Tidak.** Keduanya menambah migrasi |
| P0B-14 + P0A-22 (dicek di `a14ec12`) | **Boleh.** P0B-14 di `aiges-gapcal`, `config.rs`, dan Risk; P0A-22 di `runner.rs` dan memakai Exness. Tidak ada migrasi. File test dipisah per nama |
| P0B-14 + P0A-07 | **Tidak.** Sama-sama mengubah `config.rs` (P0A-07 harus menerima profil selain `equity`) |
| P0A-22 + P0C-01 | **Tidak.** Sama-sama mengubah `runner.rs` |
| P0A-14 + batch yang build | **Tidak.** Rekaman tidak boleh terganggu build berat |
| P0B-09 | **Sesudah P0A-21.** Job riset hanya membaca bar harian saham IDX, jadi bukti forex menunggu bar harian dari P0A-21 |

**Pemakaian mesin:** VPS tempat utama. Beberapa sesi di VPS bukan beberapa build: hanya satu build Rust berat pada satu waktu. Laptop dipakai hanya bila yang dibuktikan memang perilaku Windows (K-33).

**Di laptop:** P0A-13 bagian B (Windows Service, owner hadir). Pengulangan test Windows P0A-19 sudah selesai lewat runner CI (500/500, [`P0A-19.md`](../reports/P0A-19.md) Bab 6.3).

**Uji live di VPS:** P0A-14, sesudah owner menyetujui jam mulai dan `sudo`. Akses Exness dari VPS sudah terbukti (P0A-12). Tidak bersamaan dengan build berat atau permintaan Exness lain.

**Yang menahan jalur ke live:** laporan Technical PASS (C-05) butuh bukti tiga kelas pasar (`TP-09`), jadi A-08 (saham belum didukung Trading API, dicari lewat MT5, K-29) menahan P0C-06, P0D-02, P0D-03, lalu akun live. Pekerjaan forex dan crypto sebelum itu tidak tertahan.

**Jumlah batch** (dihitung ulang dari file di `batches/`, 29 Des 2026): 79 dikurangi 8 yang dilebur (K-28), ditambah P0A-22, P11-03, P0A-23, P0A-24, P0A-25, P0A-26, P0B-16, P0B-19, P0B-20, P14-08, P14-07, P14-09, P21-05, P14-10, P15-04, dan P21-06 = **87 = 42 `Selesai` + 3 `Review` + 1 `Siap` + 0 `Berjalan` + 41 `Draft`**. Per fase: P0 50, P1 24, P2 13. Sisa P0: 18 (11 Critical, 7 bukan Critical). P1 dan P2: 32, dibuka hanya untuk kebutuhan demo dan rilis; pemecahannya difinalkan saat fase itu dibuka.

| Batch lama | Dilebur ke | Alasan |
|---|---|---|
| P0A-15 | P0A-12 | Sama-sama Exness, sama-sama `Siap`, tanpa file yang bentrok |
| P0A-20 | P0A-17 | Mengubah jalur backfill yang sama, dan wajib sebelum P0A-16 |
| P0A-09 | P0A-06 | Sama-sama menunggu sumber data dari owner. Isinya (A-13) keluar lagi ke P11-03 (K-43) |
| T0X-01 | P0A-13 | Sama-sama butuh PC owner; owner duduk satu kali |
| P0B-15 | P0B-11 | Task sama (B-07), fungsi sama; tetap satu task Critical |
| P0C-05 | P0C-06 | Laporan Technical PASS memakai bukti C-06 langsung |
| P0C-08 | P0C-07 | Sama-sama analisis atas hasil SAKSI |
| P0D-04 | P0D-03 | Laporan statistik wajib membandingkan dengan benchmark nol |

**P0-A Data Foundation**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P0A-01](batches/P0A-01-a11-live-forex.md) | Bukti live A-11 (forex 7 major saat pasar buka) | A-11 | Critical | Selesai | A-06, PoC-10 |
| [P0A-02](batches/P0A-02-a02-binance-poc.md) | A-02 PoC Binance read-only | A-02 | High | Selesai | Tahap 0 |
| [P0A-03](batches/P0A-03-a07-crypto-adapter.md) | A-07 adapter crypto: Binance (riset) + CFD crypto Exness (venue) | A-07 | High | Selesai | — |
| [P0A-04](batches/P0A-04-a03-exness-stock-cfd-validation.md) | A-03 validasi CFD saham US Exness | A-03 | High | Selesai | — |
| [P0A-05](batches/P0A-05-a08-exness-stock-cfd-adapter.md) | A-08 adapter CFD saham US Exness | A-08 | High | Draft | A-06; data saham bisa diambil (`P0A-04-F1`); **prasyarat owner:** PoC histori MT5 di laptop (K-29) |
| [P0A-06](batches/P0A-06-a10-calendar-closure.md) | Kalender ekonomi dan `WARM_UP` | A-10 | High | Draft | P0A-17, P0A-08 (ukuran `WARM_UP`); keputusan: durasi blackout, tingkat dampak per instrumen, perilaku saat kalender gagal |
| [P0A-07](batches/P0A-07-a09-registry-market-profile.md) | A-09 Registry dan Market Profile berversi tiga kelas | A-09 | Critical | Selesai | PR #157 ([`P0A-07.md`](../reports/P0A-07.md), [audit](../reports/P0A-07-audit.md)); bagian saham menunggu A-08 |
| [P0A-08](batches/P0A-08-a11-recorder-crypto-idx.md) | A-11 lanjutan: recorder untuk crypto dan saham + F-48 | A-11 | Critical | Draft | P0A-01, P0A-14, P0B-13, P0A-19; bagian saham menunggu A-08 |
| [P0A-10](batches/P0A-10-a11-price-parse-frame-batching.md) | A-11 perbaikan: harga ditolak, ukuran frame, ukur ulang sesi London | A-11 | Critical | Selesai | — |
| [P0A-11](batches/P0A-11-raw-payload-store.md) | Simpan payload mentah provider dan normalisasi ulang dari situ | A-07 | Critical | Selesai | — (tidak bersamaan dengan P0B-11, P0B-12, P0B-13) |
| [P0A-12](batches/P0A-12-exness-client-pacing.md) | Exness: jeda klien, 401/1001, dan kalender venue | A-07, A-10 | High | Selesai | — (Gate C `INCONCLUSIVE`, diterima owner, K-34) |
| [P0A-13](batches/P0A-13-db-backup-upgrade.md) | Operasi engine di PC owner: backup/upgrade DB dan Windows Service | T0-15, T0-18, PoC-02 | High | Review | bagian A selesai di VPS (alat, panduan, PoC DB forex dan DB BEI); bagian B: owner hadir di laptop, Administrator, dan restart OS |
| [P0A-14](batches/P0A-14-live-recorder-btcusd.md) | Bukti live recorder dengan kode sekarang (BTCUSD, 24/7) | A-11 | Critical | Siap | **prasyarat owner:** persetujuan jam mulai dan `sudo` di VPS |
| [P0A-16](batches/P0A-16-reingest-forex-crypto.md) | Ingest ulang forex dan crypto ke DB baru, baseline digest baru | A-07 | High | Selesai | — |
| [P0A-17](batches/P0A-17-provider-currency-units.md) | Mata uang, satuan spread, dan kalender venue lengkap | A-07, A-10 | High | Selesai | — |
| [P0A-18](batches/P0A-18-natural-keys.md) | Kunci alami untuk tabel event | T0-15 | Critical | Selesai | — |
| [P0A-19](batches/P0A-19-demo-guard-tests.md) | Test penjaga akun demo dan pelepasan lock | A-11 | Critical | Selesai | — |
| [P0A-21](batches/P0A-21-derived-bars.md) | Bar multi-timeframe dari rekaman (FR-DATA-03) | A-06 | Critical | Selesai | — |
| [P0A-22](batches/P0A-22-backfill-calendar-required.md) | Backfill forex wajib memakai kalender, dan DB baseline berlabel benar (`P0A-16-F2`) | A-07 | High | Selesai | — |
| [P0A-23](batches/P0A-23-calendar-mapping-guard.md) | Tolak pair tanpa kalender valid di backfill dan bar harian (K-47) | A-10 | High | Selesai | [`P0A-23-audit.md`](../reports/P0A-23-audit.md). `P0A-23-A1` (Low, celah test) ditutup di #128 |
| [P0A-24](batches/P0A-24-daily-bar-versions.md) | Versi bar harian yang benar: identitas kalender, koreksi sebelum H1 telat, dan jam mundur (`P0A-21-A5`, `-A7`, `-A9`) | A-06 | Critical | Selesai | PR #131 ([`P0A-24.md`](../reports/P0A-24.md), [`P0A-24-audit.md`](../reports/P0A-24-audit.md)). `P0A-24-A1` (Low) terbuka |
| [P0A-25](batches/P0A-25-calendar-extension.md) | Perluasan kalender Exness FX ke v0.4: 2025-10-01..=2028-01-31, jam musiman DST, `[[unverified_date]]` (K-54 D-1) | A-07 | Critical | Selesai | PR #137 ([`P0A-25.md`](../reports/P0A-25.md), [audit](../reports/P0A-25-audit.md)). `P0A-25-A2` dikerjakan P0B-05 |
| [P0A-26](batches/P0A-26-backfill-calendar.md) | Kalender yang dipilih eksplisit untuk job backfill Exness (`calendar_config_path`) | A-07 | High | Selesai | PR #141 ([`P0A-26.md`](../reports/P0A-26.md)); diperiksa lead |

**P0-B Research Baseline**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P0B-01](batches/P0B-01-b09-forecast-contract.md) | B-09 kontrak forecast/gerbang | B-09 | Critical | Selesai | T0-13 |
| [P0B-02](batches/P0B-02-b07-research-jobs.md) | B-07 job research + registry tim | B-07 | High | Selesai | T0-16 |
| [P0B-03](batches/P0B-03-b04b-risk-aggregate.md) | B-04b risiko gabungan, stres agregat, rugi harian, kalibrasi G | B-04 | Critical | Selesai | — |
| [P0B-04](batches/P0B-04-b01-strategy-spec.md) | B-01 spesifikasi tertulis strategi awal | B-01 | Critical | Selesai | A-01, A-05, A-06 (Selesai); K-48, K-49, K-50, K-51. Audit `a870731`: R1–R3 `PASS`, R4 `FAIL`; audit ulang `91a34c3`: R4 masih `FAIL` ([audit](../reports/P0B-04-audit.md)). Revisi `K-51` (`A8`–`A13`, `T1`–`T2`) dan PRD v0.23 selesai ditulis. Audit `b93f142`: R1–R3 `PASS`, R4 `FAIL` menurut aturan lama dan `PASS` menurut K-52. `P0B-04-A14` s.d. `-A17` dibawa ke P0B-06, P0C-01, P0C-02 |
| [P0B-05](batches/P0B-05-b11-preregistration.md) | B-11 dokumen pra-registrasi baseline (di-hash sebelum histori dibuka) | B-11 | Critical | Selesai | PR #140 ([`P0B-05.md`](../reports/P0B-05.md), [audit](../reports/P0B-05-audit.md)). Evaluasi historis tetap terkunci sampai `OD-08` |
| [P0B-06](batches/P0B-06-b02-strategy-impl.md) | B-02 implementasi strategi awal di registry | B-02 | Critical | Selesai | PR #135 ([`P0B-06.md`](../reports/P0B-06.md), [audit](../reports/P0B-06-audit.md)). Penyimpanan: opsi A, hanya data sintetis (K-56) |
| [P0B-07](batches/P0B-07-b08-signal-validator.md) | B-08 validator anti-lookahead, dedup, umur sinyal | B-08 | Critical | Selesai | PR #155 ([`P0B-07.md`](../reports/P0B-07.md), [audit](../reports/P0B-07-audit.md)). Validator murni + `validate-signals` baca-saja dengan hitung ulang; 2.254 keputusan forward `REPRODUCED`, 0 `MISMATCH`, 0 `UNVERIFIABLE`; 9/9 mutasi `KILLED`; `P0B-07-F1` (loader menerima `available_at` NULL) `DEFERRED`. Menunggu audit lead |
| [P0B-08](batches/P0B-08-b03-market-discovery.md) | B-03 Market Discovery | B-03 | High | Draft | P0A-07; keputusan: rumus/alasan Discovery P0-B (sisa OD-17, dikerjakan di batch ini, K-48); bagian saham menunggu A-08 |
| [P0B-09](batches/P0B-09-b05-event-gate-profile.md) | B-05 Event Gate per profile | B-05 | Critical | Draft | P0A-12, P0A-17, P0A-21 (selesai); keputusan: ambang shock per kelas pasar, durasi blackout dan perilaku saat kalender ekonomi gagal |
| [P0B-10](batches/P0B-10-b06-trade-proposal.md) | B-06 Trade Proposal hipotetis dan data Signal Card per akun | B-06 | High | Selesai | — |
| [P0B-11](batches/P0B-11-b07-admission-wiring.md) | B-07 penutup: gerbang penerimaan job di antrean dan kunci job kembar | B-07 | Critical | Selesai | — |
| [P0B-12](batches/P0B-12-db-first-open.md) | DB dibuka dua proses bersamaan tanpa gagal | T0-15 | Critical | Selesai | — (tidak bersamaan dengan P0A-18) |
| [P0B-13](batches/P0B-13-queue-robustness.md) | Antrean job tahan attempt basi dan baris rusak | T0-16 | Critical | Selesai | — |
| [P0B-14](batches/P0B-14-gap-calibration-pit.md) | Kalibrasi gap tanpa bocor masa depan | B-04 | Critical | Selesai | — |
| [P0B-16](batches/P0B-16-strategy-storage.md) | Tabel penyimpanan strategi append-only (opsi B, migrasi `0016`, K-56) | B-02 | Critical | Selesai | PR #136 ([`P0B-16.md`](../reports/P0B-16.md), [audit](../reports/P0B-16-audit.md)). Histori asli tetap tertutup sampai P0B-05 selesai |
| [P0B-19](batches/P0B-19-forward-demo.md) | Demo EWMAC forward data Exness asli satu perintah | P1-E4 | High | Selesai | PR #144 ([`P0B-19.md`](../reports/P0B-19.md)). Dijalankan lead pada data Exness asli 29 Des 2026 |
| [P0B-20](batches/P0B-20-card-evidence.md) | Bukti pendukung/penentang di kartu sinyal | B-02 | Critical | Selesai | PR #142 ([`P0B-20.md`](../reports/P0B-20.md), [audit](../reports/P0B-20-audit.md)). Menutup `P14-08-F1` |

**P0-C SAKSI**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P0C-01](batches/P0C-01-c01-fill-model.md) | C-01 fill bid/ask, latency, jenis order, event exit, timeout | C-01 | Critical | Draft | A-06, B-04, B-10, C-07 suite v1, P0C-09; keputusan: sisa OD-15, O-13 |
| [P0C-02](batches/P0C-02-c02-portfolio-sim.md) | C-02 portfolio simulation minimum | C-02 | Critical | Draft | C-01, P0B-14 (selesai); keputusan: OD-03 (batas config), definisi forward exposure (`AUD-P0-RISK-15`) |
| [P0C-03](batches/P0C-03-c03-ledger-integrity.md) | C-03 integritas ledger dua arah dan rekonstruksi independen | C-03 | Critical | Draft | C-01 |
| [P0C-04](batches/P0C-04-c04-oracle-mutation.md) | C-04 suite oracle, mutation test, sensitivity sweep; cocok 100% dengan suite sintetis (menutup C-07) | C-04 | Critical | Draft | C-01, C-02, C-07 |
| [P0C-06](batches/P0C-06-c06-ops-evidence.md) | C-06 evidence operasional tiga kelas dan C-05 laporan Technical PASS | C-05, C-06 | High | Draft | C-03, C-04, C-08, A-07, A-08, A-09, B-02, B-03, B-05, B-08 |
| [P0C-07](batches/P0C-07-c08-tick-quality-costs.md) | C-08 kualitas tick dan biaya, C-09 laporan counterfactual | C-08, C-09 | High | Draft | C-01, C-03, P0A-08 |
| [P0C-09](batches/P0C-09-saksi-price-version.md) | SAKSI memakai versi harga yang diketahui saat itu | C-01 | Critical | Selesai | — |

**P0-D Statistical Evaluation**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P0D-01](batches/P0D-01-d02-preregistration-protocol.md) | D-02 protokol pra-registrasi terkunci dan trial registry | D-02 | Critical | Draft | D-01, B-11; keputusan: OD-08 (D-01) |
| [P0D-02](batches/P0D-02-d03-bootstrap-walkforward.md) | D-03 block bootstrap, walk-forward, koreksi multiple testing | D-03 | Critical | Draft | D-02, C-05 |
| [P0D-03](batches/P0D-03-d05-null-benchmarks.md) | D-05 benchmark nol dan D-04 laporan statistik | D-04, D-05 | High | Draft | D-02, D-03, C-05 |

**P1.1 Adapter coverage**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P11-01](batches/P11-01-p1e1-next-adapters.md) | P1.1 adapter berikutnya per kelas pasar | P1-E1 | High | Draft | M-P0-D; keputusan: Prioritas adapter berikutnya (owner) |
| [P11-02](batches/P11-02-p1e1-provider-failover.md) | P1.1 failover provider | P1-E1 | High | Draft | P11-01 |
| [P11-03](batches/P11-03-p1e1-news-metadata.md) | P1.1 perekaman metadata berita, wajib (K-43) | A-13 | High | Draft | M-P0-D, P0A-07 bagian forex dan crypto; keputusan: sumber berita (sisa OD-06) |

**P1.2 Research expansion**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P12-01](batches/P12-01-p1e2-lifecycle-library.md) | P1.2 CandidateLifecycle, strategy library, varian exit | P1-E2 | High | Draft | M-P0-D; keputusan: OD-13 |
| [P12-02](batches/P12-02-p1e2-strategy-builder.md) | P1.2 Strategy Builder | P1-E2 | High | Draft | P12-01; keputusan: TO-04 (format spesifikasi deklaratif) |
| [P12-03](batches/P12-03-p1e2-router-market-status.md) | P1.2 strategy–market router dan status pasar | P1-E2 | High | Draft | P12-01 |
| [P12-04](batches/P12-04-p1e2-risk-conflict-sentiment.md) | P1.2 partial scaling, konflik lintas strategi, sentimen/intermarket sebagai hipotesis | P1-E2 | High | Draft | P12-01, P11-03 (K-43) |

**P1.3 Calibration, evidence, drift**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P13-01](batches/P13-01-p1e3-calibration-replay.md) | P1.3 Calibration/Strategy Lab, replay lab, Monte Carlo | P1-E3 | High | Draft | M-P0-D |
| [P13-02](batches/P13-02-p1e3-drift-track-record.md) | P1.3 drift, rekam jejak lokal, kesehatan provider, edge per provider | P1-E3 | High | Draft | M-P0-D; keputusan: OD-11 |
| [P13-03](batches/P13-03-p1e3-fingerprint-attribution.md) | P1.3 drawdown fingerprint, atribusi, alert korelasi, adaptive cooldown | P1-E3 | High | Draft | M-P0-D |

**P1.4 Engine API, client, cara pakai**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P14-01](batches/P14-01-poc04-tauri-android.md) | PoC-04 client Tauri Android ke engine + notifikasi | PoC-04 | High | Draft | — |
| [P14-02](batches/P14-02-p1e4-engine-api.md) | P1.4 Engine API berversi, pairing token, profil koneksi, penilaian tiket manual | P1-E4 | High | Draft | M-P0-D; keputusan: TO-01 (ADR-029), TO-05 |
| [P14-07](batches/P14-07-readonly-api.md) | Engine API baca-saja untuk demo: serve-api loopback, /v1/status + /v1/signals, read-only DB (ADR-029) | P1-E4 | High | Selesai | PR #139 ([`P14-07.md`](../reports/P14-07.md)); audit lead lulus |
| [P14-03](batches/P14-03-p1e4-client-ui.md) | P1.4 client Tauri: kerangka, chart, tiket order, status engine | P1-E4 | High | Draft | P14-01, P14-02; keputusan: OD-07 (framework frontend) |
| [P14-05](batches/P14-05-p1e4-bots-ui.md) | P1.4 layar Bots, Bot activity, dan alert operator | P1-E4 | High | Draft | P14-03; keputusan: prototipe pengaturan alert disetujui (K-20) |
| [P14-06](batches/P14-06-p1e4-insight-ui.md) | P1.4 layar Signals, SAKSI, Events, dan Risk | P1-E4 | High | Draft | P14-05; keputusan: OD-12 (scorecard), prototipe akun dan isi Signal Card lengkap disetujui (K-20) |
| [P14-04](batches/P14-04-p1e4-user-modes.md) | P1.4 koreksi per tahap, level otomasi L0–L1, mode belajar, replay keputusan | P1-E4 | High | Draft | P14-06; keputusan: prototipe layarnya disetujui (K-20) |
| [P14-08](batches/P14-08-signals-screen.md) | Demo layar Signals baca-saja dari `GET /v1/signals` | P1-E4 | High | Selesai | PR #138 ([`P14-08.md`](../reports/P14-08.md)). Tampil dari API nyata dibuktikan di P14-07 |
| [P14-09](batches/P14-09-signals-readable.md) | Layar Signals terbaca di data asli: tren, peran, asal data | P1-E4 | High | Selesai | PR #143 ([`P14-09.md`](../reports/P14-09.md)); diperiksa dan dilengkapi lead |
| [P14-10](batches/P14-10-api-auth-killswitch.md) | Autentikasi device token, sesi browser, guard perintah, kill switch lewat API | P1-E4 | High | Selesai | PR #149 ([`P14-10.md`](../reports/P14-10.md), [audit](../reports/P14-10-audit.md) lulus): masuk dengan token perangkat, sesi browser, penjaga perintah, dan kill switch lewat API; migrasi 0019 |

**P1.5 Dry-run safety**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P15-01](batches/P15-01-p1e5-token-killswitch.md) | P1.5 token otorisasi, kill switch persisten, order log minimal (parsial; emergency exit FR-RISK-12 ditunda) | P1-E5 | Critical | Selesai | PR #146 ([`P15-01.md`](../reports/P15-01.md), [audit](../reports/P15-01-audit.md)). `P15-01-A5` dan `-A6` wajib ditutup di P21-02 sebelum order pertama |
| [P15-02](batches/P15-02-p1e5-reconciliation-startup.md) | P1.5 rekonsiliasi, worker posisi, startup fail-closed | P1-E5 | Critical | Review | P15-01 (selesai); PR #154 ([`P15-02.md`](../reports/P15-02.md), [audit](../reports/P15-02-audit.md) lulus; menunggu uji akun demo dan butir 10): migrasi `0020` v20 (8 tabel append-only), `P15-02-A1`..`-A5` diperbaiki (`de025b4`), PoC 2 proses + 200 urutan acak `0` galat generik, `16/16` mutasi `KILLED`; `FR-BOT-06/07/08` di P15-04; menunggu audit ulang & uji akun demo |
| [P15-03](batches/P15-03-p1e5-dry-run-anti-bypass.md) | P1.5 dry-run anti-bypass dan pemeriksaan operasional sebelum entry | P1-E5 | Critical | Draft | P15-02 |
| [P15-04](batches/P15-04-p1e5-bot-safeguards.md) | P1.5 pengaman posisi bot: respons bertingkat, batal saat harga lari, batas waktu | P1-E5 | Critical | Draft | P15-02, P15-03 |

**P2-E1 Eksekusi Exness**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P21-01](batches/P21-01-p2e1-exness-adapter.md) | P2-E1 adapter eksekusi Exness Trader API + contract test | P2-E1 | Critical | Selesai | PR #145, uji akun demo PR #151 ([`P21-01.md`](../reports/P21-01.md), [audit](../reports/P21-01-audit.md)). `P21-01-A6` terbuka (Medium) |
| [P21-02](batches/P21-02-p2e1-order-state-machine.md) | P2-E1 state machine order, token, rekonsiliasi eksekusi | P2-E1 | Critical | Selesai | PR #148, uji akun demo PR #151 ([`P21-02.md`](../reports/P21-02.md), [audit](../reports/P21-02-audit.md)) |
| [P21-03](batches/P21-03-p2e1-execution-report.md) | P2-E1 rapor kualitas eksekusi vs SAKSI | P2-E1 | Critical | Draft | P21-02 |
| [P21-04](batches/P21-04-p2e1-manual-order.md) | P2-E1 order manual lewat Engine API: preview, konfirmasi, kirim, tutup | P2-E1 | Critical | Review | P15-02 (#154), P14-10 (#149); [`docs/api/manual-order-v1.md`](../api/manual-order-v1.md), [`P21-04.md`](../reports/P21-04.md): `serve-trading` satu proses, preview sesi/30 dtk, migrasi `0022` (log SL append-only + bukti penilaian), perbaikan audit `P21-04-A1` s.d. `-A5` (task pemimpin terpisah, rekonsiliasi SL terkonfirmasi, hash angka tampilan 2 desimal, `REJECTED` sesudah catat, volume maks dari spesifikasi), PoC 1.000 urutan acak `0` pelanggaran, `10/10` + `6/6` mutasi `KILLED`; menunggu audit ulang & uji akun demo lead |
| [P21-06](batches/P21-06-p2e1-manual-order-ui.md) | P2-E1 layar order manual dan kill switch | P2-E1 | Critical | Draft | P21-04, P14-10, P14-09 |
| [P21-05](batches/P21-05-manual-order-assessment.md) | P2-E1 penilaian order manual: peringatan batas risiko dan penolakan kondisi tidak aman | P2-E1 | Critical | Selesai | PR #147 ([`P21-05.md`](../reports/P21-05.md), [audit](../reports/P21-05-audit.md)) |

**P2-E2 Bridge MT5**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P22-01](batches/P22-01-p2e2-mt5-pocs.md) | PoC-06, PoC-07, PoC-11 bridge MT5 (latensi Windows/Linux, multi-akun) | PoC-06, PoC-07, PoC-11 | High | Draft | P2-E1 |
| [P22-02](batches/P22-02-p2e2-mt5-bridge.md) | P2-E2 bridge MT4/MT5 dan manajemen akun Managed/Attach | P2-E2 | Critical | Draft | P22-01; keputusan: Keputusan owner atas hasil PoC MT5 |

**P2-E3 Level otomasi**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P23-01](batches/P23-01-p2e3-automation-levels.md) | P2-E3 level otomasi L2–L3 dan full-auto | P2-E3 | Critical | Draft | P2-E1; keputusan: prototipe layar L2 dan setup full-auto disetujui (K-20) |

**P2-E4 Lisensi dan rilis**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P24-01](batches/P24-01-p2e4-license-release.md) | P2-E4 server lisensi, rilis bertanda tangan, EULA | P2-E4 | High | Draft | P1-E4; keputusan: OD-20 (EULA dan regulasi), ADR-036 |

**P2-E5 Demo → canary → live**

| Batch | Isi | Task | Risiko | Status | Menunggu |
|---|---|---|---|---|---|
| [P25-01](batches/P25-01-p2e5-demo.md) | P2-E5 tahap demo dengan otorisasi owner | P2-E5 | Critical | Draft | P2-E1, P2-E3; keputusan: PR-01..PR-06 (kontrak promosi), otorisasi owner |
| [P25-02](batches/P25-02-p2e5-canary.md) | P2-E5 tahap canary | P2-E5 | Critical | Draft | P25-01; keputusan: Otorisasi owner |
| [P25-03](batches/P25-03-p2e5-live.md) | P2-E5 tahap live | P2-E5 | Critical | Draft | P25-02; keputusan: Otorisasi owner, OD-03 final |

## Prasyarat owner

Tindakan owner yang ditunggu batch. Keputusan produk (`OD-*`) ada di tabel berikutnya.

| Batch | Yang dibutuhkan dari owner | Sifat |
|---|---|---|
| P22-01 | Memeriksa nomor akun, password, dan server akun demo MT5 di `~/.config/aiges/exness-demo.env`. Terminal di VPS sudah tersambung ke server demo, tetapi login dijawab `Invalid account` (30 Des 2026) | Menahan uji bridge MT5, tidak menahan rilis demo |
| P0A-14 | Butir 7 daftar keputusan di bawah | Wajib sebelum mulai |
| P0A-13 bagian B | Hadir, hak Administrator, dan izin restart OS | Wajib sebelum mulai bagian B; tidak menahan bagian A |
| P0A-08 | Izin rekaman Exness dari VPS | Wajib sebelum mulai |
| P0A-05 | PoC histori H1 saham lewat MT5 di laptop, tanpa order (K-29): [`research/poc/mt5-history/README.md`](../../research/poc/mt5-history/README.md). Sesudahnya owner memutuskan sumber data dan adapter saham di P0. Jalur kedua: [PoC Alpaca](../../research/poc/alpaca-history/README.md) (K-39) | Wajib sebelum mulai |
| P0B-09 | Butir 5 dan 6 daftar keputusan di bawah | Wajib sebelum mulai |
| P0C-01 | Butir 1 dan 2 daftar keputusan di bawah | Wajib sebelum mulai |
| P0C-02 | Butir 4 daftar keputusan di bawah | Wajib sebelum mulai |
| — | Rotasi kredensial lama di folder proyek ForexEngine (`F-13`) | Keamanan; tidak menahan batch |
| — | Severity `AUD-P0-DATA-12` dan `AUD-P0-STORAGE-24`: auditor mengusulkan Medium → High | Tidak menahan batch |

## Keputusan yang perlu dijawab owner

Satu-satunya daftar pertanyaan ke owner (K-57). Rekomendasi adalah usulan lead, bukan keputusan. Cukup jawab nomor dan huruf, misalnya "1B, 7A". Hanya butir 10 yang menahan rilis demo 12 Jan 2027.

| # | Masalah | Pilihan | Rekomendasi | Akibat |
|---|---|---|---|---|
| 1 | **O-13.** Di simulasi, kadang yang tersedia hanya bar, tanpa tick. Bila bar itu menyentuh stop loss, apakah hasilnya ditandai "ambigu"? Teks aturan dan alat acuan berbeda | **A** selalu ambigu. **B** ambigu hanya bila target atau sinyal keluar tersentuh di bar yang sama | **B**: stop loss pasti kena, yang diperkirakan hanya harganya | A: lebih banyak hasil "belum cukup bukti". Belum dijawab: P0C-01 (simulator) tidak bisa mulai |
| 2 | **Sisa OD-15.** Berapa banyak hasil ambigu atau order tidak terisi yang membuat laporan simulasi tidak boleh disimpulkan? | **A** di atas 10%. **B** di atas 20% | **A**: angka awal, belum diuji | B lebih mudah lolos tetapi lebih rapuh. Belum dijawab: P0C-01 tertahan |
| 3 | **OD-08.** Seberapa kuat bukti yang dibutuhkan sebelum strategi disebut lulus statistik (jumlah trade, tingkat kepercayaan, batas rugi)? | **A** ketat: kepercayaan 95%, minimal 200 trade selesai. **B** longgar: 90%, minimal 100 trade | **A**, sisanya (degradasi, drawdown, konsentrasi profit) diusulkan lead dalam satu tabel sesudah ini dijawab | EWMAC jarang trade, jadi A bisa berakhir "bukti belum cukup" selama bertahun-tahun. Belum dijawab: histori harga tetap terkunci |
| 4 | **Forward exposure.** Risiko posisi terbuka di kode ikut menghitung setengah spread, di PRD tidak | **A** ikuti kode, PRD disesuaikan. **B** ikuti PRD, kode diubah | **A**: sedikit lebih hati-hati | B memberi ruang risiko sedikit lebih besar. Menahan P0C-02 |
| 5 | **Ambang lonjakan harga.** Sekarang trading dikunci bila harga bergerak 15% sehari, angka untuk saham IDX. Forex hampir tidak pernah sampai ke sana | **A** forex 2%, crypto 10%. **B** dihitung dari gerak normal tiap instrumen (kelipatan ATR harian) | **B**, mulai dari 3 × ATR; menyesuaikan instrumen | A sederhana tetapi kaku. Angka di keduanya belum diuji. Menahan P0B-09 |
| 6 | **Blackout berita.** Berapa lama order baru ditahan di sekitar berita besar, dan apa yang terjadi bila kalender berita gagal dimuat? | **A** 30 menit sebelum dan sesudah; kalender gagal = bot ditahan. **B** 15 menit; kalender gagal = hanya peringatan | **A** | Order manual tetap hanya diperingatkan (`FR-BOT-29`). Menahan P0A-06 dan P0B-09 |
| 7 | **P0A-14.** Uji perekam harga 3 jam dengan internet perekam sengaja diputus. Butuh `sudo` untuk jaringan terpisah; SSH dan sesi lain tidak ikut putus | **A** lead memilih jam saat tidak ada build. **B** owner menentukan jam | **A** | Selama uji, build dan permintaan Exness lain berhenti. Menahan P0A-08 |
| 8 | **Order yang nasibnya tidak jelas.** Berapa lama menunggu sebelum pengguna boleh menyatakan sendiri "terisi" atau "tidak"? | **A** 30 detik. **B** 5 menit | **A**: di akun demo, jawaban akhir broker terlama yang terukur 1,2 detik (30 Des 2026) | Terlalu cepat berisiko salah menyimpulkan; terlalu lama menahan akun. Demo memakai 30 detik sebagai angka sementara |
| 9 | **Repo publik atau privat.** Kode AIGES sekarang bisa dibaca siapa saja | **A** privat. **B** tetap publik | **A**: kode proprietary dan jalur order | Di repo privat, menit CI terbatas dan Windows memakai kuota lebih cepat; aturan proteksi branch bisa butuh paket berbayar. Perlu dicek sebelum dipindah |
| 10 | **Batas rugi yang otomatis menyalakan kill switch** (`FR-RISK-18`, bagian OD-03): harian, mingguan, dan dari puncak saldo. Angkanya belum pernah diputuskan | **A** 5%, 8%, 15%. **B** 3%, 6%, 10% | **A** untuk demo | B lebih aman tetapi lebih sering berhenti. **Menahan P15-02 dan rilis demo:** tanpa angka ini entry tetap terkunci |

**Sementara untuk demo, bukan keputusan akhir:** masa berlaku token order 60 detik (K-57); sesi API habis sesudah 15 menit diam atau 8 jam.

## Gerbang keputusan owner

Isi keputusan ada di PRD Bab 15.2 dan ARCHITECTURE Bab 17. Tabel ini hanya menunjukkan apa yang tertahan.

| ID | Status | Yang tertahan |
|---|---|---|
| OD-01 | Ditutup dengan keterbatasan (20 Des) | — |
| OD-03 | Terbuka (angka dipakai sebagai asumsi eksplorasi berlabel) | Angka final master rules; validasi SAKSI; batas nilai config (`AUD-P0-RESEARCH-18`) |
| OD-05 | Ditutup untuk P0 (21 Des, K-7..K-9): forex Exness, crypto CFD Exness + data Binance, saham CFD US Exness; ToS dicek ulang sebelum P2 | Data saham belum bisa diambil lewat Trading API (`P0A-04-F1`), dicari lewat MT5 (K-29): A-08 |
| OD-06 | Ditutup untuk sumber kalender ekonomi (26 Des, K-43); sumber berita dan discovery terbuka | A-13 (sumber berita); discovery P0-B |
| OD-08 | Terbuka | D-01 |
| OD-14 | Ditutup (26 Des, K-43): berita wajib P1, bukan syarat P0 | — |
| OD-15 | Sebagian diputuskan (sisa: batas sensitivitas dan proporsi ambigu/unfilled) | C-01 |
| OD-16 | Ditutup (K-1) | — |
| OD-17 | Ditutup untuk spesifikasi strategi (27 Des, K-48): EWMAC 16/64 harian dikunci sebagai hipotesis v1; bar harian K-26. Rumus Market Discovery dikerjakan di P0B-08 | B-03 (rumus Discovery) |
| OD-18 | Terbuka | Kebijakan dataset historis per pasar |
| OD-21 | Ditutup (27 Des, K-48): total biaya ≤ 0,2 × ATR termasuk swap, tetap `UNVERIFIED`; biaya tidak diketahui = trade ditolak | Belum diimplementasikan: Risk Tier 1 masih menolak semua strategi signal reversal (fail-closed) |
| OD-22 | Diputuskan (21 Des, K-10) | — |
| OD-23 | Diputuskan untuk P0 (21 Des, K-11); 23e ke P1, 23f ke P2 | — |
| TO-02 | Sebagian (desktop Windows ACCEPTED, headless terbuka) | Secret di VPS headless |
| TO-06 | Interim | Lokasi klien provider bersama |
| TO-07 | Ditutup (PoC-10, `.atks`) | — |

## Task

### Tahap 0 — Penyelarasan kode

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| T0-01 | Putuskan ADR-030 s.d | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-02 | PoC-01 throughput rekaman tick | — | Sebagian | — | PR #37; PoC-01/PoC-10 | PoC-01 kini Selesai lewat PoC-10 (format `.atks`, 728.676 tick/dtk di PC owner). Owner tinggal menutup T0-02 sebagai Selesai |
| T0-03 | domain: identitas berlapis (instrumen kanonis, listing, venue, provid… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-04 | domain: observasi, semantik harga, basis bar, jenis volume | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-05 | domain: enum Availability dan DataQuality terpisah | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-06 | domain + saksi-stats: arah short | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-07 | domain: timestamp lengkap bertipe UTC (decision_time, recorded_at) | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-08 | Tipe desimal untuk harga, lot, dan uang di semua crate | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-09 | Market Profile sebagai spesifikasi; nilai teramati jadi derived | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-10 | Loader konfigurasi TOML berversi ber-hash; master rules dari konfigur… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-11 | Model biaya universal (spread bid/ask, komisi per lot, swap) dari kon… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-12 | Trait MarketDataAdapter + capability declaration; parser BEI menjadi… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-13 | Trait Strategy + registry; pullback IDX di belakang trait; TP dari st… | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-14 | Market Clock dari kalender di database | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-15 | Skema SQLite universal dengan migrasi berversi | — | Selesai | P0B-12, P0A-13, P0A-18 | ROADMAP Bab 4.1; `docs/reports/P0B-12.md`; `docs/reports/P0B-12-audit.md`; `docs/reports/P0A-13.md` (bagian A: `db_inspect`, panduan, PoC upgrade/rollback DB forex dan DB BEI); `docs/reports/P0A-18.md` (migrasi `0013`, kunci alami + `occurrence`, 22 trigger `BEFORE INSERT`, PoC BEI `v3->v13` & DB1 `v4->v13`, 9/9 mutasi, `652` passed / `1` ignored); `docs/reports/P0A-18-audit.md` | — |
| T0-16 | Engine host: job runner, kontrak job/report, mode daemon | — | Selesai | P0B-13 | ROADMAP Bab 4.1; `docs/reports/P0B-13.md`; `docs/reports/P0B-13-audit.md` | — |
| T0-17 | Fixture sintetis untuk test end-to-end tanpa data provider | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-18 | PoC-02 build engine Windows dan jalan sebagai Windows Service | — | Sebagian | P0A-13 | PoC-02 README; `docs/reports/P0A-13.md` | Langkah PoC-02 a–e (install, crash, restart OS tanpa login) butuh admin dan restart oleh owner. Bagian A P0A-13 selesai di VPS; bagian B BLOCKED |
| T0-19 | PoC-03 build core untuk target Android | — | Tidak diperlukan | — | K-1 | Android hanya client tanpa engine (K-1, 20 Des 2026) |
| T0-20 | CI otomatis: build, test, clippy | — | Selesai | — | ROADMAP Bab 4.1 | — |
| T0-21 | PoC-09 migrasi SQLite buatan sendiri | — | Selesai | — | ROADMAP Bab 4.1 | — |

### P0-A — Data Foundation

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| A-01 | Validasi provider forex (lisensi, bid/ask, gap, DST, biaya) terhadap… | — | Selesai | — | PoC-05 README | — |
| A-02 | Validasi venue/provider crypto | Low · Paralel · C | Selesai | P0A-02 | `docs/reports/P0A-02.md`; `research/poc/binance-api/README.md` | — |
| A-03 | Validasi provider saham: CFD saham US Exness (K-7) | Low · Paralel · C | Sebagian | P0A-04 | `docs/reports/P0A-04.md`; `research/p0-a/exness-stock-cfd/README.md`; `research/p0-a/exness-stock-cfd/summary.json` | Batch P0A-04 selesai dan sudah diaudit. Audit fase P0 mengulang cek AAPL dan NVDA lewat konektor (23 Des 2026): keduanya tetap `trading_disabled`, cocok dengan hasil 103/103. CFD saham tetap scope (K-17); penyebabnya diselidiki dulu. 103 instrumen kategori `Stocks` ada di akun demo Standard, tetapi 103/103 `trading_disabled` (0 sesi `enabled`) dan `getCandleHistory` 5 simbol likuid (`AAPL, MSFT, NVDA, AMZN, TSLA`) mengembalikan `404 MARKET_INSTRUMENT_NOT_FOUND` → butir 3 (kedalaman), 4 (sesi vs bursa US), 5 (bid/ask/spread) FAIL; 6 INCONCLUSIVE; 7 NOT RUN; butir 1, 2, 8 (346 req, 0× 429 setelah pacing), 9 PASS. Blocker P0A-05 (`P0A-04-F1`) |
| A-04 | PoC-05 kapabilitas data dan eksekusi Exness Trader API | — | Sebagian | — | PoC-05 README | Aksi owner, bukan batch coding: ToS Exness Trader API belum dikonfirmasi (F-14); uji revisi data (#6) belum terukur |
| A-05 | Pilih instrumen contoh dan adapter jalur mendalam (arah owner: forex… | — | Selesai | — | PRD 15.4 | — |
| A-06 | Adapter forex | Critical · Single · A | Selesai | P0A-21, P0A-24 | PR #51; bukti limiter `docs/reports/legacy/2026-12-21-a11-live-forex.md`; `docs/reports/P0A-21.md`; `docs/reports/P0A-21-audit.md` (migrasi `0014`, agregasi murni H1→D1 `00:00` UTC, CLI `derive-daily-bars`, PoC DB1 `28.224` bar / `674.826` H1 / `0` diff vs dua hitungan Python terpisah, `676` passed / `1` ignored); `docs/reports/P0A-24.md` (PR #131: migrasi `0015`, `derived_daily_h1_v2`, identitas `calendar_sha256`, urutan `observation_id` + gagal tertutup `INVALID`/`received_order_untrusted`, dual digest, PoC 8/8, paritas 8/8 `v1`, 19/19 mutasi `KILLED`, `721` passed / `1` ignored) | `P0A-21-A5`, `-A7`, `-A9` `RESOLVED` (`docs/reports/P0A-24-audit.md`); bukti sintetis, belum dijalankan di dataset asli |
| A-07 | Adapter crypto: Binance (riset) + CFD crypto Exness (venue) | High · Paralel · B | Selesai | P0A-03, P0A-11, P0A-12, P0A-16, P0A-17, P0A-22 | `docs/reports/P0A-03.md`; `docs/reports/P0A-12.md`; `docs/reports/P0A-11.md`; `docs/reports/P0A-17.md`; branch `feat/p0a-03-a07-crypto-adapter` | `P0A-16-F2` dan `P0A-22-F1` ditutup di P0A-22 sesudah verifikasi auditor. DB baru P0A-22 menjadi baseline acuan, canonical bersyarat (K-45). `P0A-22-A2` ditutup di P0A-23 (K-47). Terbuka, tidak menahan A-07: `P0A-22-A3` (K-46). **P0A-16 Selesai (26 Des 2026; `docs/reports/P0A-16.md`):** ingest ulang 7 pair forex + `BTCUSD`/`ETHUSD` ke dua DB baru VPS (18 job `SUCCEEDED`, 0×429, 0×401/1001, 0 koreksi/duplikat/karantina); digest `db1` = `db2` untuk forex dan `ETHUSD`, `BTCUSD` hanya beda volume 2 baris (bid/ask) `2026-12-12T07:00Z` dari raw payload Exness (`P0A-16-F1`, diterima owner sebagai pengecualian terbatas K-40); rekonsiliasi forex 337.413 bar berpasangan per DB: 0 nilai berbeda/0 hanya DB lama/0 hanya DB baru, 11.620 noise-only, 2.863 bar beda kualitas (409/simbol, kalender P0A-17), `F-31` terjelaskan (raw Exness tidak mengirim jam USDCHF `2022-08-07T21:00Z`); crypto cocok dengan P0A-03 Bab 5.2 kecuali klasifikasi gap (dijelaskan P0A-17) dan digest; sampel 256/256 jam per simbol cocok dengan Exness; rerun 9 job dan `rebuild-from-raw` memberi digest sama; `origin_class` satu ejaan `reconstructed_historical`; `P0A-03-F1` baseline baru siap diverifikasi. Adapter Binance Spot + registrasi Exness per kategori (`AUD-2212-1` ditutup) + label recorder `live_crypto_cfd` selesai; bukti live: Binance 81.820 bar/simbol (0× 429, digest identik 2 DB, rerun 0 duplikat), Exness `BTCUSD`/`ETHUSD` 67.893 bar berpasangan (0× 429, digest identik 2 DB); temuan `P0A-03-F2` (401/1001 clock-skew gagal PERMANEN), `F3` (spread pips crypto), `F4` (kalender crypto A-10). **P0A-12 (Selesai dengan catatan, K-34; `docs/reports/P0A-12.md`):** pacing `rate_limiter.rs` min_gap per-operasi dan global; Gate C live di VPS 25 Des 2026 **`INCONCLUSIVE`** (SEBELUM 337/337 ok, 0× 429, 114,46 dtk; SESUDAH 337/337 ok, 0× 429, 114,30 dtk; `P0A-04-F2` tetap terbuka/`INCONCLUSIVE`); pesan gagal 401/1001 membawa jumlah retry, selisih jam, dan jumlah 429; kriteria 1 (reproduksi `P0A-03-F2`) **INCONCLUSIVE** — `P0A-03-F2` tetap terbuka; `F-33` tidak ditautkan. **P0A-11 (Selesai; `docs/reports/P0A-11.md`, `docs/reports/P0A-11-audit.md`):** payload mentah tersimpan gzip sebelum normalisasi (migrasi `0011`, indeks append-only, nomor akun disamarkan) dan DB bisa dibangun ulang tanpa jaringan lewat `rebuild-from-raw`. PoC BTCUSD H1 30 hari: `159.988 B` menjadi `34.983 B`, perkiraan 7 major sejak 2019 `~15,64 MB`. **P0A-17 (Selesai; `docs/reports/P0A-17.md`):** mata uang Exness (`base_currency`/`quote_currency`) & Binance (`exchangeInfo` `baseAsset`/`quoteAsset`) wajib dari provider, forex dibatasi ISO 4217 aktif (`USDCNH` ditolak sebagai keterbatasan), spread crypto & non-forex dilaporkan dalam `bps` (`Decimal`) sementara forex tetap `pips`, `rebuild-from-raw` kompatibel DB lama dengan digest identik, `scope.market`/hash `job-contract-v2` tetap beku (K-24), 617 test Rust lulus (1 pra-ada `ignored`), 22/22 mutasi M1–M21 `KILLED`. **P0A-22 (Selesai; `docs/reports/P0A-22.md`, `docs/reports/P0A-22-audit.md`):** backfill forex wajib kalender (fail-closed sebelum candle, crypto tetap jalan, laporan memuat versi+SHA kalender); DB baru `~/.local/share/AIGES/p0a-22/db` 9 job `SUCCEEDED` (0×429, 0×401/1001), 946.398 bar, label 7 pair forex cocok 100% dengan skrip independen, 23/389 (USDCHF 24/388), rekonsiliasi vs db1 hanya `GAP→FRESH` 389/388 bar + BTCUSD volume 2 baris (K-40), rerun dan `rebuild-from-raw` digest/label sama; M1–M5 `KILLED`; kriteria 4 diperbarui K-44: Market Data Digest (tanpa `data_quality`/`availability`) wajib cocok, Full Database Digest tetap dihitung (koreksi label boleh mengubahnya); bukti executor 9/9 `PASS`; `P0A-16-F2` dan `P0A-22-F1` diverifikasi auditor; DB baru calon baseline, belum canonical sampai ditetapkan owner. |
| A-08 | Adapter saham (CFD saham US Exness) | High · Paralel · B | Terhalang | P0A-05 | — | CFD saham US di akun Exness ini `trading_disabled` dan tidak punya histori (`P0A-04-F1`). Exness menyatakan Trading API belum mendukung saham. Tetap scope; menunggu PoC histori lewat MT5 (K-29); jalur kedua Alpaca (K-39) |
| A-09 | Registry dan Market Profile berversi tiga kelas | Critical · Single · A | Sebagian | P0A-07 | `docs/reports/P0A-07.md` | Batch P0A-07 (Selesai, 30 Des 2026): registry dan Market Profile berversi forex/crypto (7 FX Exness, 2 crypto CFD Exness, 2 crypto spot Binance), loader TOML ber-hash, pencarian `as_of` gagal tertutup, migrasi `0021`, desain `FR-DATA-12`; keputusan lead `D1`–`D5` = Opsi A; data spesifikasi provider diambil lead 30 Des 2026. Bagian saham global menunggu A-08 (K-16) |
| A-10 | Kalender/availability per venue atau deferred_no_provider | High · Paralel · B | Sebagian | P0A-12, P0A-17, P0A-23, P0A-06 | PR #55, #56; `docs/reports/P0A-12.md`; `docs/reports/P0A-17.md`; `docs/reports/P0A-23.md` | Kalender ekonomi belum ada datanya: sumber sudah dipilih (K-43), dikerjakan di P0A-06; `F-08` diterima sebagai keterbatasan sampai kalender resmi masuk di P0A-06 (K-35). **P0A-12 (Selesai dengan catatan, K-34; `docs/reports/P0A-12.md`):** `exness_venue_calendar_id_for_listing` hanya menerima listing ID lengkap `exness:EXNESS_OTC:<simbol>:<kontrak>` → `EXNESS:{simbol}`; test `evaluate_event_gate`: EURUSD 25 Des `LOCKOUT`, kontrol venue `EXNESS_OTC` bukan `LOCKOUT`, BTCUSD 25 Des dan EURUSD Rabu 23 Des bukan `LOCKOUT`. Fungsi belum dipanggil job mana pun; `AUD-P0-DATA-14` tetap terbuka sampai disambungkan di P0B-09. **P0A-17 (Selesai; `docs/reports/P0A-17.md`):** config per instrumen `config/venue_calendar.exness_v0_3.toml` (`exness_calendar_v0.3`, loader ketat maks 366 hari & anti-duplikat), peringatan jendela 14 hari saat start & refresh harian, konversi DST `America/New_York` lewat `chrono-tz`, tutup awal 24 Des + peringatan mismatch provider vs config, kalender crypto Exness disimpan sebelum halaman 1 (tanpa overlay libur forex), Binance `venue_calendar: deferred_no_provider`, dan evaluasi gap historis per instrumen pada tanggal bar + snapshot `historical_calendar` di `request_context_json` (K-25, menutup `AUD-P0-DATA-15`). **P0A-23 (Selesai; `docs/reports/P0A-23.md`, `docs/reports/P0A-23-audit.md`):** guard `HistoricalGapCalendar::validate_date_range` menolak pair tak terdaftar dan rentang penuh/sebagian di luar masa berlaku kalender di backfill (sebelum permintaan candle) dan `derive-daily-bars` (sebelum tulis DB); seluruh bukti sintetis, 9/9 kriteria `PASS`, 9/9 mutasi `M1`–`M7` (termasuk `M3a`/`M3b`, `M7a`/`M7b`) `KILLED`, diulang auditor dengan hasil sama. `P0A-23-A1` (Low, test batas `valid_to`) ditutup di #128. |
| A-11 | Price Recorder di engine daemon dengan deteksi gap, rekaman bertingkat, buffer sebelum sinyal, kapasitas watchlist, format lossless dan retensi sesuai hasil PoC-10; ulang PoC-01 dan PoC-08 di perangkat target | Critical · Single · A | Sebagian | P0A-01, P0A-10, P0A-14, P0A-19, P0A-08 | PR #54, #55, #56, #67; `docs/reports/P0A-01.md`; `docs/reports/P0A-10.md`; `docs/reports/P0A-10-audit.md`; `docs/reports/P0A-19.md`; `docs/reports/P0A-19-audit.md`; `research/p0-a/price-recorder-live/summary-london.json`; `kp10-london.json` | Batch P0A-10 (Selesai; PR #67 merged `41580ec` + fix audit `dcaf04e`): `P0A-01-F1`/`F2` diperbaiki dan diverifikasi live London–NY overlap 61 mnt (disetujui owner, `2026-12-21T14:49:42Z..15:50:43Z`): `23.707` tick, **0 ditolak (0,00%)**, `0%` `missing_event_ts`, 2× disconnect + 14 gap, crash/restart 14/14 segmen utuh + 7 restart gap. **K-P10 #3 median PASS `4,006 GB/thn`, p95 FAIL `6,867 GB/thn` > 6** (`P0A-10-F4`, diterima owner dengan basis median, K-15); **P0A-19 (`Selesai`; `docs/reports/P0A-19.md`):** penjaga demo recorder (`AUD-P0-WORKER-30`) dan penahanan/pelepasan 3 lock daemon (`JobAbandoned` vs `Clean`) dijaga test nyata (fitur `test-tls-extra-root` khusus `[dev-dependencies]`, `cargo tree` normal bersih), `7/7` mutasi M1–M7 `KILLED`, `AUD-P0-WORKER-35` direproduksi 3/500 gagal di Windows lalu diperbaiki di `recorder_runner.rs` dan diverifikasi `500/500` lulus di Windows (250 idle + 250 load), `643` test Rust lulus (1 pra-ada `ignored`); `A-11` tetap Sebagian sampai P0A-08 (crypto/saham) |
| A-12 | Audit secret dan packaging | High · Paralel · B | Selesai | — | PR #57 | — |

### P0-B — Research Baseline

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| B-01 | Spesifikasi tertulis 1–2 strategi awal, dikunci versinya | Critical · Single · A | Selesai | P0B-04 | `docs/reports/P0B-04.md` | Spesifikasi [`ewmac-16-64-v1.md`](../research/strategies/ewmac-16-64-v1.md) dan `PRD` v0.23 diperbaiki untuk K-51 (`P0B-04-A8` s.d. `-A12`, `A13`, `T1`, `T2`) sesudah audit ulang `91a34c3` (R4 `FAIL`, [audit](../reports/P0B-04-audit.md)). Audit `b93f142`: R1–R3 `PASS`, R4 `PASS` menurut K-52. Bukan klaim edge. Pemeriksaan biaya pengganti net RR (`OD-21`) belum ada di kode; dikerjakan di P0B-06 |
| B-02 | Implementasi strategi awal di registry | Critical · Single · A | Selesai | P0B-06, P0B-16, P0B-20 | PR #135; `docs/reports/P0B-06.md`; `docs/reports/P0B-06-audit.md`; PR #136; `docs/reports/P0B-16.md`; `docs/reports/P0B-16-audit.md`; `docs/reports/P0B-20.md` | Dipanggil job `run-ewmac`, hanya data sintetis (`K-56`). Batch `P0B-16` memindahkan penyimpanan ke tabel umum append-only opsi B (migrasi `0016`) dan menghapus penulis opsi A. Data historis asli menunggu B-11 (`P0B-05`). `P0B-20` (Review) menutup `P14-08-F1`: kartu sinyal membawa bukti pendukung/penentang yang sama dengan keputusan risetnya. Bukan klaim edge |
| B-03 | Market Discovery: snapshot prioritas/non-prioritas, Top Mover, evalua… | High · Paralel · B | Belum mulai | P0B-08 | — | Belum bisa mulai: menunggu P0A-07 dan rumus Discovery (sisa OD-17, dikerjakan di P0B-08, K-48) |
| B-04 | Risk Tier 1: sizing desimal (planned dan stressed), batas margin, net RR, TP setelah biaya, pemisahan ABSTAIN/REJECT, risiko gabungan, leverage efektif dan exposure, stres agregat | Critical · Single · A | Selesai | P0B-03, P0B-14 | PR #58, PR #70; `docs/reports/P0B-03.md`; `docs/reports/P0B-03-audit.md`; `docs/reports/legacy/2026-12-21-b04a-risk-tier1.md`; `docs/reports/P0B-14.md`; `docs/reports/P0B-14-audit.md`; `config/master_rules.tier1_exploratory_v0_2.toml`; `config/gap_profile.exness_fx_h1_v0_2.toml` | **Modul saja.** Belum dipanggil jalur produksi: batas rugi harian, risiko gabungan, cluster, dan stres baru berlaku sesudah P0C-02 (`AUD-P0-RISK-16`). **P0B-14 (`Selesai`):** kalibrasi gap v0.2 dengan `data_cutoff` & `load_intraday_bars_as_of`, `FRESH`+`GAP`, cek grid `point_digits`, validasi digit observasi, dan label retrospektif `K-41` (hanya menutup data leakage; selection leakage di `P0B-05`/`P0C-02`/`P0D-01`; `17/17` mutasi, `693` passed / `1` ignored sesudah perbaikan auditor) |
| B-05 | Event Gate per profile | Critical · Single · A | Belum mulai | P0B-09 | — | Belum bisa mulai: menunggu ambang shock per kelas pasar; bar harian forex dan crypto (P0A-21) sudah selesai; bagian kalender ekonomi menunggu data dari P0A-06 |
| B-06 | Trade Proposal hipotetis dan data Signal Card per akun | Low · Paralel · C | Selesai | P0B-10 | `docs/reports/P0B-10.md` | Tipe Trade Proposal hipotetis dan SignalCard per akun di `crates/risk-event/src/signal_card.rs`; dipanggil job EWMAC sejak P0B-06, hanya data sintetis (K-56) |
| B-07 | Job research per kelas pasar; registry tim/peran | High · Paralel · B | Sebagian | P0B-02, P0B-11 | `docs/reports/P0B-02.md`, `docs/reports/P0B-11.md`, `docs/reports/P0B-11-audit.md` | Gerbang penerimaan tim (`FR-BOT-04`) sudah tersambung ke `submit-job`, `run-research-baseline`, `run-saksi-shadow`, dan daemon (`P0B-11`: migrasi `0010`, transaksi `IMMEDIATE`, pemulihan job CLI terputus, `job-contract-v2` K-24, derivasi `scope`), tetapi `schedule_team_work` (`FR-BOT-02`) dan `SharedTeamReport` (`FR-BOT-01`, `FR-BOT-05`) belum dipanggil job mana pun dan belum punya batch. Kebijakan sumber daya Manager final (`OD-09`/`OD-19`) di P1 |
| B-08 | Validator anti-lookahead, dedup, umur sinyal | Critical · Single · A | Sebagian | P0B-07 | `docs/reports/P0B-07.md`; `docs/reports/P0B-07-audit.md` | Sebagian: batch P0B-07 selesai, tetapi penyaringan (`FR-RESEARCH-10`) belum terpasang di jalur sinyal; pemasangannya menunggu masa forward EWMAC atau eksekutor bot. Validator murni (`crates/research/src/validator.rs`) dan pemeriksa baca-saja `validate-signals` dengan pemilihan versi sendiri + hitung ulang bar harian/rantai keputusan; PoC sintetis bersih 65/65 `REPRODUCED`, salinan bergeser 16 `MISMATCH`, forward 2.254/2.254 `REPRODUCED` (1 mnt 16,5 dtk, DB tidak berubah); 9/9 mutasi `KILLED`; deviasi PoC 3 (korupsi loader +1 hari tidak mengubah DB) dan `P0B-07-F1` dicatat; menunggu audit lead |
| B-09 | Kontrak forecast/gerbang, keluarga sinyal, dan penggabungan forecast… | Critical · Single · A | Selesai | P0B-01 | `docs/reports/P0B-01.md` | Penggabungan forecast dipanggil job EWMAC sejak P0B-06, hanya data sintetis (K-56) |
| B-10 | Kontrak event exit (validitas, urutan, idempotensi) dan pencatatannya… | High · Paralel · B | Selesai | — | PR #59 | **Modul saja.** Pencatatan event exit belum dipanggil job mana pun. Job EWMAC (P0B-06) memakai validatornya; pencatatan ke tabelnya menunggu opsi B penyimpanan (K-56), dan dieksekusi SAKSI di P0C-01 (`AUD-P0-RESEARCH-26`) |
| B-11 | Dokumen pra-registrasi baseline: parameter, universe, periode IS/OOS,… | Critical · Single · A | Sebagian | P0B-05 | `docs/reports/P0B-05.md`; `docs/reports/P0B-05-audit.md`; `docs/research/preregistration/ewmac-16-64-v1.toml` | `Selesai`: pra-registrasi EWMAC 16/64 v1 terkunci SHA-256 LF (`4e6a5d4b...`) dengan hash nyata `exness_calendar_v0.4` (`f4a6b161...`, PR `#137`), gerbang forward-only (`PreregisteredForwardOriginProof`, `historical_evaluation_locked`, `swap_mode=full` REJECT, `swap_zero` eksploratif, SP-03 unik non-sintetis), bukti `venue_calendar_unverified` pada rentang timeout, perbaikan `P0A-25-A2`, dan bukti tanpa pintu belakang di build produksi. Menunggu audit independen Critical sebelum merge |

### P0-C — SAKSI

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| C-01 | Fill berbasis sisi bid/ask, latency, jenis order, event exit, timeout… | Critical · Single · A | Menunggu keputusan | P0C-09, P0C-01 | `docs/reports/P0C-09.md`, `docs/reports/P0C-09-audit.md` | Sisa OD-15 dan O-13 untuk model fill (`P0C-01`). **P0C-09 (`Selesai`; `docs/reports/P0C-09.md`):** versi harga K-27 final (`known_at_use_v1`), migrasi `0012` append-only (`saksi_run_price_versions`, `saksi_decision_price_snapshots`), pemuatan bar sekali per run (`AUD-P0-STORAGE-27`, benchmark 300k bar × 100 tanggal `263,89 → 92,09 dtk` / CPU `219,24 → 42,43 dtk`, digest identik), `capture_pre_signal_snapshot` dari bar keputusan, pembaca bukti menolak run lama, 632 test lulus (1 pra-ada `ignored`) + 11/11 mutasi M1–M11 `KILLED`. Tidak lagi menunggu M-P0-B (K-16) |
| C-02 | Portfolio simulation minimum dengan daily loss berboundary, drawdown… | Critical · Single · A | Belum mulai | P0C-02 | — | Belum bisa mulai: menunggu C-01 serta keputusan OD-03 (batas config) dan definisi forward exposure (`AUD-P0-RISK-15`); P0B-14 sudah selesai |
| C-03 | Integritas ledger dua arah dan rekonstruksi independen | Critical · Single · A | Belum mulai | P0C-03 | — | Belum bisa mulai: menunggu C-01 |
| C-04 | Suite oracle, mutation test, sensitivity sweep; implementasi cocok 10… | Critical · Single · A | Belum mulai | P0C-04 | — | Belum bisa mulai: menunggu C-01 dan C-02 |
| C-05 | Laporan Technical PASS dan Simulation Assumption Validity terpisah | High · Paralel · B | Belum mulai | P0C-06 | — | Belum bisa mulai: menunggu C-03, C-04, C-06, C-08, B-02, dan B-08. `TP-09` butuh tiga kelas pasar, jadi ikut tertahan A-08 |
| C-06 | Evidence operasional dua kelas non-mendalam | High · Paralel · B | Belum mulai | P0C-06 | — | Belum bisa mulai: menunggu C-03 dan jalur operasional tiga kelas (A-07, A-08, A-09, B-03, B-05) |
| C-07 | Suite uji sintetis tiga kelompok dan evaluator referensi independen | — | Sebagian | P0C-04 | `tests/saksi_reference/` | Desain v1 terkunci + evaluator Python tersedia; implementasi Rust yang cocok 100% dikerjakan di C-01..C-04 (ditutup lewat batch P0C-04) |
| C-08 | Kualitas tick, celah feed, dan pemisahan biaya terobservasi/estimasi… | High · Paralel · B | Belum mulai | P0C-07 | — | Belum bisa mulai: menunggu C-01 dan rekaman tick P0A-08 |
| C-09 | Laporan counterfactual per gerbang dan per asal instrumen | Low · Paralel · C | Belum mulai | P0C-07 | — | Belum bisa mulai: menunggu C-03; dikerjakan sebatch dengan C-08 |

### P0-D — Statistical Evaluation

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| D-01 | Owner menetapkan angka ambang statistik | — | Menunggu keputusan | — | — | OD-08: owner menetapkan angka ambang Statistical PASS |
| D-02 | Protokol pra-registrasi terkunci dan trial registry (memakai B-11 unt… | Critical · Single · A | Belum mulai | P0D-01 | — | Belum bisa mulai: menunggu D-01 dan B-11 |
| D-03 | Block bootstrap, walk-forward, koreksi multiple testing | Critical · Single · A | Belum mulai | P0D-02 | — | Belum bisa mulai: menunggu D-02 dan C-05 |
| D-05 | Benchmark nol: random entry dan buy-and-hold ber-vol-target dengan bi… | High · Paralel · B | Belum mulai | P0D-03 | — | Belum bisa mulai: menunggu D-02 dan C-05 |
| D-04 | Laporan statistik dan keputusan PASS/INCONCLUSIVE/FAIL | High · Paralel · B | Belum mulai | P0D-03 | — | Belum bisa mulai: menunggu D-03 dan D-05 |

### P1 — Expansion

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| A-13 | Metadata berita, wajib (K-43, dipindah dari P0-A) | Low · Paralel · C | Belum mulai | P11-03 | — | Belum bisa mulai: menunggu M-P0-D, A-09 bagian forex dan crypto (K-16), dan pilihan sumber berita (sisa OD-06) |
| P1-E1 | P1.1 Adapter coverage | High · Paralel · B | Belum mulai | P11-01, P11-02 | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E2 | P1.2 Research expansion: lifecycle, strategy library, Strategy Builde… | High · Single · A | Belum mulai | P12-01, P12-02, P12-03, P12-04 | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E3 | P1.3 Calibration, evidence, drift, fitur pembeda | High · Paralel · B | Belum mulai | P13-01, P13-02, P13-03 | — | Belum bisa mulai: menunggu M-P0-D |
| P1-E4 | P1.4 Engine API, client Tauri (Windows, Linux, Android), UI/UX, cara… | High · Single · A | Sebagian | P14-02, P14-03, P14-04, P14-05, P14-06, P14-07, P14-08, P14-09, P14-10, P0B-19 | `docs/reports/P14-07.md`; `docs/reports/P14-08.md`; `docs/reports/P14-09.md`; `apps/client/web/test/screenshots/` | Sebagian: demo layar Signals baca-saja P14-08 (Review, merge menunggu lead) dan P14-09 perbaikan keterbacaan (Review); sisa P1.4 belum mulai, menunggu M-P0-D |
| P1-E5 | P1.5 Dry-run safety | Critical · Single · A | Sebagian | P15-01, P15-02, P15-03, P15-04 | `docs/reports/P15-01.md`; `docs/reports/P15-02.md` | Sebagian: P15-01 menambah migrasi `0017`, kill switch persisten fail-closed global/per-akun, token otorisasi sekali pakai (`OrderAuthorizationProof`), order log minimal Bab 12.4, dan CLI `kill-switch`; P15-02 (`Review`, `docs/reports/P15-02.md`) menambah migrasi `0020` (v20), startup fail-closed terikat `engine_runs`, rekonsiliasi berkala append-only, gerbang entry 3 titik, drawdown K-11 tanpa nilai bawaan (`OD-03`), dan CLI `aiges-worker account-safety` (PoC `SIGKILL` 0 leaked, 10/10 mutasi `KILLED`, akun demo live belum diuji); sisa: emergency exit (`FR-RISK-12`), pembatalan order entry broker-side (`FR-RISK-11`, `NOT PROVEN` untuk P21-02), `FR-BOT-06/07/08` (dipisah ke P15-04, PR `#152`), dan P15-03 belum selesai |

### P2 — Execution

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| P2-E1 | Adapter Exness Trader API, state machine order, dan order manual (FR… | Critical · Single · A | Sebagian | P21-01, P21-02, P21-03, P21-04, P21-05, P21-06 | `docs/reports/P21-01.md`; `docs/reports/P21-02.md`; `docs/reports/P21-05.md`; `docs/reports/P21-04.md` | Sebagian: P21-01 adapter Exness demo (Selesai), P21-02 pengirim order/gerbang pra-kirim/pemulihan/rekonsiliasi migrasi `0018` (Selesai), P21-05 penilaian order manual (Selesai), dan P21-04 endpoint order manual `serve-trading` (`Review`, `docs/reports/P21-04.md`, menunggu audit & uji akun demo); P21-03 dan P21-06 belum selesai |
| P2-E2 | Bridge MT4/MT5 (opsional), manajemen akun MT5 Managed/Attach (FR-BOT-… | Critical · Single · A | Belum mulai | P22-02 | — | Belum bisa mulai: menunggu P1 |
| P2-E3 | Level otomasi L2–L3 dan full-auto | Critical · Single · A | Belum mulai | P23-01 | — | Belum bisa mulai: menunggu P1 |
| P2-E4 | Server lisensi, rilis bertanda tangan, EULA | High · Single · A | Belum mulai | P24-01 | — | Belum bisa mulai: menunggu P1 |
| P2-E5 | Demo → canary → live dengan otorisasi owner per tahap | Critical · Single · A | Belum mulai | P25-01, P25-02, P25-03 | — | Belum bisa mulai: menunggu P1 |

### PoC wajib

| ID | Task | Risiko · Mode · Kelas | Status | Batch | Bukti | Alasan |
|---|---|---|---|---|---|---|
| PoC-01 | Apakah SQLite cukup untuk merekam tick tanpa format biner khusus? | — | Selesai | — | PoC-10 README | — |
| PoC-02 | Apakah engine dapat di-build dan berjalan sebagai Windows Service? | — | Sebagian | P0A-13 | PoC-02 README; `docs/reports/P0A-13.md` | Sama dengan T0-18: langkah a–e butuh admin dan restart OS oleh owner; bagian B BLOCKED |
| PoC-03 | Apakah core dapat di-build untuk Android? | — | Tidak diperlukan | — | K-1 | Android hanya client (K-1) |
| PoC-04 | Apakah client Tauri 2 Android dapat terhubung ke engine dan menerima… | — | Belum mulai | P14-01 | — | Belum waktunya: dibutuhkan sebelum P1-E4 |
| PoC-05 | Apa kapabilitas nyata Exness Trader API? | — | Sebagian | — | PoC-05 README; `docs/reports/P0A-01.md` | #8 WS ticks ≥ 30 menit saat pasar buka terpenuhi (`61 menit` 7 major di P0A-01); tersisa #6 uji revisi di README PoC-05 dan konfirmasi ToS Exness oleh owner (F-14) |
| PoC-06 | Berapa latensi bridge MT5 di Windows? | — | Belum mulai | P22-01 | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
| PoC-07 | Berapa latensi bridge MT5 di Linux lewat Wine? | — | Belum mulai | P22-01 | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
| PoC-08 | Apakah pembacaan bersamaan mengganggu perekaman? | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-09 | Apakah migrasi buatan sendiri aman dan dapat diulang? | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-10 | Format penyimpanan tick apa yang memenuhi volume, retensi, dan reprod… | — | Selesai | — | ROADMAP Bab 6 | — |
| PoC-11 | Bisakah AIGES mengelola banyak akun MT5 lewat bridge tanpa menyimpan… | — | Belum mulai | P22-01 | — | Belum waktunya: dibutuhkan sebelum P2-E2 |
