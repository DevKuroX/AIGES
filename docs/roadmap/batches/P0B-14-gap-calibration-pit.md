# Batch P0B-14 — Kalibrasi gap tanpa bocor masa depan

| Field | Nilai |
|---|---|
| ID | P0B-14 |
| Status | Berjalan |
| Task | B-04 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/bin/aiges-gapcal.rs, config/gap_profile.exness_fx_h1_v0_1.toml, config/gap_profile.exness_fx_h1_v0_2.toml, crates/domain/src/config.rs, crates/domain/src/lib.rs, crates/risk-event/src/gapcal.rs, crates/risk-event/src/portfolio.rs, crates/risk-event/src/portfolio/tests.rs, crates/risk-event/src/signal_card.rs, apps/worker/tests/p0b14_gapcal.rs, docs/reports/P0B-14.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-22 |
| Branch | fix/p0b-14-gap-calibration-pit |
| Laporan | docs/reports/P0B-14.md |

> **Siap sejak 26 Des 2026 (K-41).** Dicocokkan dengan `main` `a14ec12` (skema versi 14). P0A-16 sudah `Selesai` dan DB-nya ada di VPS, jadi laptop tidak dibutuhkan. Owner menyetujui Bab 4 butir 4 dengan syarat di Bab 3.

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Profil gap untuk periode uji hanya memakai data sebelum periode itu.
- **Masalah:**
  - `aiges-gapcal` memakai semua bar di DB (2019–2026) dan tidak punya batas akhir data.
  - `pair_bars` hanya menerima bar `FRESH`. Bar pertama sesudah libur berlabel `GAP`, jadi terbuang; lompatannya diukur dari pembukaan bar **kedua**. Di DB P0A-16 ini mengenai 411 bar per pair, termasuk pembukaan sesudah akhir pekan (`P0A-16-F2`).
  - `GapProfileConfigV2::entry_for` menolak profil dengan `recorded_at` sesudah waktu keputusan. Profil yang dikalibrasi hari ini untuk periode uji lama selalu ditolak.
  - Profil yang ter-commit memuat harga di luar grid (`p50_price` USDCAD) dan loader tidak memeriksanya.
- **Temuan yang ditutup:** `P0B-03-A6` (High), `AUD-P0-DATA-13` (Medium), `AUD-P0-RESEARCH-17` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-14.md`.
- **Dependensi:** P0A-16 (`Selesai`). Tidak menunggu P0A-22: harga di kedua DB sama, dan sesudah butir 3 hasilnya tidak bergantung pada label `GAP`.
- **Prasyarat owner:** Terpenuhi (K-41).
- **Di luar scope:** Mengubah rumus risiko atau kuantil, menetapkan tanggal jendela uji (B-11 dan D-02), memanggil profil dari simulasi (P0C-02).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, batas 12 jam lintas penutupan, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Profil periode uji tidak memuat data sesudah batasnya. Menambah, mengubah, atau menghapus bar sesudah batas menghasilkan file yang sama byte demi byte (dengan `--recorded-at` tetap).
  2. Lompatan libur masuk kelompok lintas penutupan, dengan nilai pembukaan bar pertama sesudah libur.
  3. Kelompok di bawah 100 observasi tetap ditolak.
  4. Profil yang datanya melewati awal masa berlakunya ditolak loader.
  5. Harga profil yang tidak berada di grid `point_digits` ditolak loader, dan profil yang ter-commit lolos.
  6. Mengganti label `FRESH` menjadi `GAP` pada bar mana pun tidak mengubah angka profil.
  7. Setiap hasil Risk yang memakai profil yang dibuat sesudah waktu keputusannya membawa label retrospektif dan `recorded_at` profil itu. Profil yang memang sudah ada saat keputusan tidak membawa label itu (K-41).
  8. Profil memuat versi, sumber data, `data_cutoff`, dan `recorded_at`. Salah satunya kosong → ditolak loader (K-41).

## 2. Wajib dibaca

`docs/reports/P0B-03-audit.md` (A6); K-10 di ROADMAP; `docs/reports/phase-audit/P0/DATA.md` (DATA-13); `docs/reports/phase-audit/P0/RESEARCH.md` (RESEARCH-17); PRD FR-RISK-19; `GapProfileConfigV2` dan `load_gap_profile_v2_from_str` di `config.rs`

## 3. Keputusan owner yang berlaku

K-40 (DB P0A-16 dipakai sebagai pembanding, belum canonical; laporan menyebut DB dan SHA-256 yang dipakai). K-10 (kuantil 99%, minimal 100 observasi per kelompok; profil gap hilang → `REJECT` proposal atau `HALT` posisi terbuka).

**K-41 (26 Des 2026).** Profil risiko yang dibuat sekarang boleh dipakai untuk simulasi historis, dengan pencegahan dua jenis kebocoran:

| Kebocoran | Arti | Yang mencegahnya |
|---|---|---|
| Data leakage | Data periode uji masuk ke perhitungan profil | Batch ini: `data_cutoff`, loader, dan `entry_for` |
| Selection leakage | Profil atau parameter dipilih sesudah melihat hasil periode uji | P0B-05 mengunci hash profil sebelum hasil dibuka; P0C-02 menolak profil di luar daftar terkunci; P0D-01 mencatat setiap percobaan |

- **Batch ini hanya menutup data leakage.** Laporan tidak boleh menyatakan selection leakage sudah tertutup.
- Label hasil: `retrospective simulation using a newly created risk profile`. Hasil berlabel ini bukan bukti bahwa profil tersebut tersedia pada masa historis itu.
- Profil dan aturannya tidak diubah sesudah hasil pengujian dilihat.

## 4. Pekerjaan

1. **Batas data.** `aiges-gapcal` mendapat argumen wajib `--data-end <RFC3339>`. Bar dibaca lewat `load_intraday_bars_as_of(listing, timeframe, data_end)`, sehingga bar yang belum tutup dan koreksi yang diterima sesudah batas tidak ikut. `data_end` di masa depan → error. Tanpa argumen → error, bukan "semua data".
2. **Format profil v0.2.** Field baru `data_cutoff`, versi `gap-profile-exness-fx-h1-v0.2`. `data_cutoff` = nilai `--data-end`. `valid_from` bawaannya sama dengan `data_cutoff` dan tidak boleh lebih awal. `valid_to` = `valid_from` + `--valid-days`; sekarang dihitung dari `recorded_at`. Loader menolak bila `data_period_end` instrumen mana pun > `data_cutoff`, `data_cutoff` > `valid_from`, atau `data_cutoff` > `recorded_at`.
3. **Bar sesudah libur.** `pair_bars` menerima `FRESH` dan `GAP`; mutu lain tetap dibuang. Label `GAP` hanya berarti ada bar yang hilang sebelumnya, harganya sah. Pembagian kelompok tetap berdasarkan jeda 12 jam di `calibrate_instrument`. Akibatnya lubang data di bawah 12 jam ikut kelompok dalam sesi; itu konservatif, tulis di laporan berapa jumlahnya.
4. **Pemakaian mundur (K-41).** Untuk profil v0.2, `entry_for` memeriksa `data_cutoff <= valid_from <= waktu keputusan < valid_to` dan tidak lagi menolak karena `recorded_at`. Batas data mencegah data leakage; tanggal pembuatan file tidak. Selection leakage tidak tertutup oleh batas data dan dicegah terpisah (Bab 3). `recorded_at` tetap wajib dan tetap tercatat, supaya terlihat profil itu dibuat belakangan. Profil di luar masa berlakunya tetap `REJECT`/`HALT` (K-10, `FR-RISK-19`). Bila `recorded_at` sesudah waktu keputusan, `EffectiveGap`, `GapProfileRef`, dan rincian stres per posisi membawa penanda retrospektif beserta `recorded_at` dan `data_cutoff`. Penandanya dihitung dari waktu, bukan diisi pemanggil. Teks labelnya satu konstanta, persis seperti di Bab 3.
5. **Grid.** Loader memeriksa semua harga kelompok terhadap `point_digits`.
6. **Profil baru.** Hitung dari salinan `~/.local/share/AIGES/p0a-16/db1` dengan `--data-end 2026-12-18T22:00:00Z` (akhir rentang forex P0A-16) dan commit sebagai `config/gap_profile.exness_fx_h1_v0_2.toml`. Hapus file v0.1 dan dukungan versinya, karena isinya memuat noise. Test yang memuat file atau versi v0.1 (`portfolio/tests.rs`, `gapcal.rs`, `signal_card.rs`, `config.rs`) pindah ke v0.2; angka boleh menyesuaikan profil baru, asersinya tidak dilonggarkan. File tidak diedit tangan. Profil ini untuk pemakaian sesudah batasnya. Profil untuk jendela uji masa lalu dibuat di B-11, sesudah tanggalnya ditetapkan.
7. `point_digits_for` menebak digit dari akhiran `JPY`. Cocokkan dengan jumlah digit desimal terbanyak pada harga bar yang dibaca; bila tidak sama → error, bukan nilai tebakan.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: jumlah observasi per kelompok cukup di setiap jendela uji. Tanggal jendela uji belum ditetapkan (B-11, D-02), jadi yang diukur adalah batasnya: untuk tiap instrumen, `data_end` paling awal yang memberi ≥ 100 observasi di **kedua** kelompok, dicari per awal bulan. Tulis hasilnya sebagai syarat bagi B-11 dan D-02. Perkiraan kasar dari profil lama: 409 observasi lintas penutupan dalam 7,7 tahun, jadi sekitar dua tahun data. PoC ini hanya menghitung jumlah observasi dan G. Tidak ada strategi yang dijalankan dan tidak ada hasil periode uji yang dibuka. Lampirkan juga G lama lawan G baru per instrumen beserta penjelasan selisihnya.

**Test jalur asli:** jalankan binary `aiges-gapcal` pada DB sintetis berisi akhir pekan, satu libur di hari kerja, dan bar sesudah batas; cocokkan p99 dengan nilai yang dihitung terpisah. DB sumber tidak berubah (ukuran dan hash).

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | `data_end` diabaikan saat membaca bar | test kriteria 1 |
| M2 | Pembacaan memakai versi terkini, bukan `as_of` | test koreksi sesudah batas |
| M3 | `<=` menjadi `<` pada bar yang tutup tepat di batas | test batas |
| M4 | Bar `GAP` dibuang lagi | test libur |
| M5 | Bar mutu lain ikut diterima | test bar `INVALID` |
| M6 | Batas 100 observasi menjadi 99 | test 99 observasi |
| M7 | Cek `data_cutoff <= valid_from` dihapus | test loader |
| M8 | Cek grid dihapus | test harga di luar grid |
| M9 | `entry_for` tidak memeriksa `valid_from` | test keputusan sebelum masa berlaku |
| M10 | `entry_for` tidak memeriksa `valid_to` | test keputusan sesudah masa berlaku |
| M11 | `valid_to` dihitung dari `recorded_at` | test dua `--recorded-at` berbeda |
| M12 | Cek digit di butir 7 dihapus | test simbol dengan digit lain |
| M13 | Penanda retrospektif selalu `false` | test kriteria 7, profil dibuat belakangan |
| M14 | Penanda retrospektif selalu `true` | test kriteria 7, profil sudah ada saat keputusan |
| M15 | `data_cutoff` boleh kosong | test loader kriteria 8 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di VPS | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-14.md`.
