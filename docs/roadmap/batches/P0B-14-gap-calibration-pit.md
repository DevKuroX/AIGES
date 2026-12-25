# Batch P0B-14 — Kalibrasi gap tanpa bocor masa depan

| Field | Nilai |
|---|---|
| ID | P0B-14 |
| Status | Draft |
| Task | B-04 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/bin/aiges-gapcal.rs, config/, crates/domain/src/config.rs, crates/domain/src/lib.rs, crates/risk-event/src/gapcal.rs, crates/risk-event/src/portfolio.rs, crates/risk-event/src/portfolio/tests.rs, apps/worker/tests/, docs/reports/P0B-14.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | fix/p0b-14-gap-calibration-pit |
| Laporan | docs/reports/P0B-14.md |

> **Status Draft.** Isinya ditulis terhadap kode `2e436d4`. Yang menahan:
> 1. **P0A-16 belum `Selesai`** (dan P0A-16 sendiri menunggu P0A-12, P0A-13, P0A-17, P0A-18). Profil baru harus dihitung dari DB hasil ingest ulang itu.
> 2. **PC owner** dan DB P0A-16 wajib ada sebelum mulai.
> 3. **Bab 4 butir 4 perlu dikonfirmasi saat naik ke `Siap`:** profil historis pasti direkam sesudah tanggal uji, sedangkan kode sekarang menolak profil seperti itu. Usul auditor ada di sana; ia mengubah satu penjaga fail-closed di Risk.
>
> **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Profil gap untuk periode uji hanya memakai data sebelum periode itu.
- **Masalah:**
  - `aiges-gapcal` memakai semua bar di DB (2019–2026) dan tidak punya batas akhir data.
  - `pair_bars` hanya menerima bar `FRESH`. Bar pertama sesudah libur berlabel `GAP`, jadi terbuang; lompatannya diukur dari pembukaan bar **kedua**.
  - `GapProfileConfigV2::entry_for` menolak profil dengan `recorded_at` sesudah waktu keputusan. Profil yang dikalibrasi hari ini untuk periode uji lama selalu ditolak.
  - Profil yang ter-commit memuat harga di luar grid (`p50_price` USDCAD) dan loader tidak memeriksanya.
- **Temuan yang ditutup:** `P0B-03-A6` (High), `AUD-P0-DATA-13` (Medium), `AUD-P0-RESEARCH-17` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-14.md`.
- **Dependensi:** P0A-16 (**belum** `Selesai`).
- **Prasyarat owner:** PC menyala; DB hasil P0A-16 ada di PC. Wajib sebelum mulai.
- **Di luar scope:** Mengubah rumus risiko atau kuantil, menetapkan tanggal jendela uji (B-11 dan D-02), memanggil profil dari simulasi (P0C-02).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, batas 12 jam lintas penutupan, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Profil periode uji tidak memuat data sesudah batasnya. Menambah, mengubah, atau menghapus bar sesudah batas menghasilkan file yang sama byte demi byte (dengan `--recorded-at` tetap).
  2. Lompatan libur masuk kelompok lintas penutupan, dengan nilai pembukaan bar pertama sesudah libur.
  3. Kelompok di bawah 100 observasi tetap ditolak.
  4. Profil yang datanya melewati awal masa berlakunya ditolak loader.
  5. Harga profil yang tidak berada di grid `point_digits` ditolak loader, dan profil yang ter-commit lolos.

## 2. Wajib dibaca

`docs/reports/P0B-03-audit.md` (A6); K-10 di ROADMAP; `docs/reports/phase-audit/P0/DATA.md` (DATA-13); `docs/reports/phase-audit/P0/RESEARCH.md` (RESEARCH-17); PRD FR-RISK-19; `GapProfileConfigV2` dan `load_gap_profile_v2_from_str` di `config.rs`

## 3. Keputusan owner yang berlaku

K-10 (kuantil 99%, minimal 100 observasi per kelompok; profil gap hilang → `REJECT` proposal atau `HALT` posisi terbuka).

## 4. Pekerjaan

1. **Batas data.** `aiges-gapcal` mendapat argumen wajib `--data-end <RFC3339>`. Bar dibaca lewat `load_intraday_bars_as_of(listing, timeframe, data_end)`, sehingga bar yang belum tutup dan koreksi yang diterima sesudah batas tidak ikut. `data_end` di masa depan → error. Tanpa argumen → error, bukan "semua data".
2. **Format profil v0.2.** Field baru `data_cutoff`, versi `gap-profile-exness-fx-h1-v0.2`. `valid_from` bawaannya sama dengan `data_cutoff` dan tidak boleh lebih awal. Loader menolak bila `data_period_end` instrumen mana pun > `data_cutoff`, `data_cutoff` > `valid_from`, atau `data_cutoff` > `recorded_at`.
3. **Bar sesudah libur.** `pair_bars` menerima `FRESH` dan `GAP`; mutu lain tetap dibuang. Label `GAP` hanya berarti ada bar yang hilang sebelumnya, harganya sah. Pembagian kelompok tetap berdasarkan jeda 12 jam di `calibrate_instrument`. Akibatnya lubang data di bawah 12 jam ikut kelompok dalam sesi; itu konservatif, tulis di laporan berapa jumlahnya.
4. **Pemakaian mundur (perlu konfirmasi, rancangan auditor, bukan teks K-10).** Untuk profil v0.2, `entry_for` memeriksa `data_cutoff <= valid_from <= waktu keputusan < valid_to` dan tidak lagi menolak karena `recorded_at`. Yang mencegah look-ahead adalah batas data, bukan tanggal pembuatan file. Alternatifnya: penjaga lama tetap, dan simulasi historis selalu `REJECT`.
5. **Grid.** Loader memeriksa semua harga kelompok terhadap `point_digits`.
6. **Profil baru.** Hitung dari DB P0A-16 di PC dan commit sebagai `config/gap_profile.exness_fx_h1_v0_2.toml`. Hapus file v0.1 dan dukungan versinya, karena isinya memuat noise. Test yang memuat file v0.1 (`portfolio/tests.rs`, `gapcal.rs`, `config.rs`) pindah ke v0.2; angka boleh menyesuaikan profil baru, asersinya tidak dilonggarkan. File tidak diedit tangan.
7. `point_digits_for` menebak digit dari akhiran `JPY`. Cocokkan dengan grid harga di DB; bila tidak cocok → error.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: jumlah observasi per kelompok cukup di setiap jendela uji. Tanggal jendela uji belum ditetapkan (B-11, D-02), jadi yang diukur adalah batasnya: untuk tiap instrumen, `data_end` paling awal yang memberi ≥ 100 observasi di **kedua** kelompok, dicari per awal bulan. Tulis hasilnya sebagai syarat bagi B-11 dan D-02. Perkiraan kasar dari profil lama: 409 observasi lintas penutupan dalam 7,7 tahun, jadi sekitar dua tahun data. Lampirkan juga G lama lawan G baru per instrumen beserta penjelasan selisihnya.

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

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-14.md`.
