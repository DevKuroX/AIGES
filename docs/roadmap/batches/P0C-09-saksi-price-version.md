# Batch P0C-09 — SAKSI memakai versi harga yang diketahui saat itu

| Field | Nilai |
|---|---|
| ID | P0C-09 |
| Status | Berjalan |
| Task | C-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, crates/saksi-stats/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/saksi_shadow_job.rs, apps/worker/tests/p0c09_price_versions.rs, docs/reports/P0C-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | P0A-19 |
| Branch | fix/p0c-09-saksi-price-version |
| Laporan | docs/reports/P0C-09.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1. Rujukan kode diperiksa pada `910dc97`.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Keputusan dan simulasi SAKSI membaca setiap bar dalam versi yang diketahui saat bar itu dipakai, dan setiap run bisa diulang dengan hasil sama walau provider mengoreksi datanya kemudian.
- **Masalah:**
  - `run_saksi_shadow` memutuskan dengan `load_daily_bars_as_of`, tetapi mensimulasikan dengan `load_daily_bars_by_source`, yaitu bar yang sudah dikoreksi. Satu hasil mencampur dua versi, tanpa tanda.
  - `capture_pre_signal_snapshot` mengambil harga keputusan dari bar simulasi, bukan dari bar yang dilihat keputusan. Bila keduanya berbeda, snapshot tidak menunjukkan harga yang sebenarnya dipakai.
  - `load_daily_bars_as_of` dipanggil sekali per tanggal keputusan dan memuat semua bar.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-24` (Medium; usul High menunggu owner, tidak menahan batch), `AUD-P0-STORAGE-27` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0C-09.md`.
- **Dependensi:** P0A-11 (`Selesai`). Task C-01 masih menunggu sisa OD-15 dan O-13, tetapi keduanya hanya menyangkut model fill di P0C-01, bukan batch ini. Tidak bersamaan dengan P0A-17, P0A-18, P0A-21, P0B-12, atau P0B-13 karena file atau nomor migrasinya sama.
- **Prasyarat owner:** Tidak ada. K-27 final.
- **Di luar scope:** Model fill (P0C-01), rumus digest dan isi `SimulationManifest`, versi bar index dan corporate action (simulasi tidak memakai harganya), laporan bukti (P0C-06).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Bar yang dikoreksi sesudah tutup tetap disimulasikan dengan versi semula. `run_id`, golden digest, isi ledger, dan angka fill sama persis dengan run tanpa koreksi.
  2. Koreksi yang diterima sebelum atau tepat pada waktu keputusan dipakai keputusan itu, dan snapshot-nya memuat harga hasil koreksi.
  3. Setiap keputusan yang disimulasikan punya snapshot tersimpan: harga, tanggal bar, `available_at`, `received_at`, sumber, dan `observation_id` bar yang dipakai.
  4. Keluaran job melaporkan jumlah bar yang sekarang punya versi lebih baru daripada yang disimulasikan, dan jumlah bar tanpa `available_at`.
  5. Pembaca bukti menolak run tanpa catatan versi harga (run lama), dengan alasan yang jelas.
  6. Data tanpa koreksi: `run_id`, golden digest, ledger, dan payload keputusan identik dengan nilai yang direkam sebelum perubahan.
  7. Bar harian dimuat sekali per run, berapa pun jumlah tanggalnya, dan bar yang dilihat setiap keputusan sama persis dengan hasil `load_daily_bars_as_of`.
  8. DB versi 11 berisi run SAKSI naik versi tanpa kehilangan baris, dan mengulang run lama yang sama tetap `duplicate_identical`.

## 2. Wajib dibaca

PRD FR-SAKSI-06, FR-SAKSI-07, NFR-05; ARCHITECTURE 7.5, 7.6, Bab 11; `docs/reports/phase-audit/P0/verifikasi/STORAGE.md` (N1, N8); `run_saksi_shadow` di `runner.rs`; `load_daily_bars` dan `persist_saksi_run` di `crates/storage/src/lib.rs`; `capture_pre_signal_snapshot` dan `run_saksi_simulation` di `crates/saksi-stats/src/lib.rs`; `apps/worker/tests/saksi_shadow_job.rs`

## 3. Keputusan owner yang berlaku

**K-27 (final, 25 Des 2026):**

1. Setiap bar dibaca dalam versi yang diketahui saat bar itu dipakai. Untuk keputusan: waktu keputusan. Untuk simulasi: saat bar itu tutup (`available_at`).
2. Bar yang belum tutup, dan koreksi yang diterima sesudah waktu itu, tidak terbaca.
3. Harga, waktu, sumber, dan versi bar keputusan disimpan, sehingga run bisa diulang dengan hasil sama.
4. Bar yang belakangan dikoreksi dihitung dan dilaporkan. Memakai harga koreksi berarti run baru, di luar batch ini.

Batas yang diterima: untuk histori yang diunduh belakangan, versi yang diketahui adalah versi pertama yang disimpan.

## 4. Pekerjaan

1. **Rekam dulu nilai sekarang** (`run_id`, digest, ledger, payload keputusan) dari job asli tanpa koreksi, sebagai nilai harapan kriteria 6.
2. **Muat sekali.** Fungsi storage baru mengembalikan semua versi bar harian satu sumber beserta `observation_id` dan `corrects`, urut seperti `load_daily_bars`. Satu fungsi murni memilih versi yang diketahui pada satu waktu, dengan aturan SQL yang sama: `available_at` kosong atau ≤ waktu itu; koreksi hanya bila `received_at` ≤ waktu itu; lalu `observation_id` terbesar. Bandingkan sebagai waktu UTC pada presisi yang tersimpan. Query index dan corporate action per tanggal tetap.
3. **Bar untuk keputusan:** fungsi itu dengan waktu keputusan.
4. **Bar untuk simulasi:** fungsi itu per bar, dengan waktu = `available_at` versi pertamanya. `available_at` kosong → versi pertama, dan bar itu dihitung di kriteria 4. Pakai hasil ini juga untuk daftar tanggal yang ada dan untuk `dataset_sha256`. `load_daily_bars_by_source` tidak lagi dipakai `run_saksi_shadow`.
5. **Snapshot keputusan.** `capture_pre_signal_snapshot` menerima bar yang dilihat keputusan, bukan bar simulasi. Pemanggil lama di test tetap berjalan tanpa mengubah asersinya.
6. **Simpan.** Migrasi baru dengan nomor bebas berikutnya (0012 pada `910dc97`), dua tabel append-only yang menolak `UPDATE` dan `DELETE`:
   - `saksi_run_price_versions`: satu baris per `run_id`, berisi versi aturan (`known_at_use_v1`), hash bar yang dilihat keputusan, dan hash bar simulasi.
   - `saksi_decision_price_snapshots`: satu baris per `(run_id, signal_id)` dengan isi kriteria 3.
   - **Jangan** menaruhnya di `SimulationManifest`, `SaksiReport`, atau hasil per sinyal. Ketiganya ikut digest atau hash payload, sehingga kriteria 6 dan 8 gagal.
   - Ditulis di transaksi yang sama dengan run dan ledger. `persist_saksi_run` yang lama tetap ada untuk test dan tidak menulis catatan.
   - Run yang sama diulang: catatan sama → `duplicate_identical`; catatan berbeda → error; run lama tanpa catatan → catatan ditambahkan.
   - Jumlah bar yang kemudian dikoreksi berubah seiring waktu. Tulis di keluaran job saja, jangan di tabel dan jangan ikut dibandingkan.
7. **Pembaca bukti.** Belum ada di kode. Tambah satu fungsi storage yang memuat run sebagai bukti dan menolak run tak dikenal, run tanpa catatan, atau versi aturan lain. P0C-06 dan P0D-03 wajib memakainya. `load_ledger_decision` dan audit ledger tidak berubah.
8. **Keluaran job.** JSON memuat versi aturan, kedua hash, kedua jumlah di kriteria 4, dan `evidence_eligible` dari pembaca bukti. Jumlah bar yang dikoreksi lebih dari nol ditulis di `limitations` laporan.
9. Sesuaikan jumlah migrasi yang ditulis tetap di test `lib.rs` dan daftar tabel append-only di `integrity_tests.rs`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak ada asumsi teknis baru. Untuk `AUD-P0-STORAGE-27`, ukur job yang sama dengan build release sebelum dan sesudah, 300.000 bar dan minimal 100 tanggal keputusan; lampirkan waktu dan memori puncak.

**Test wajib:**

- Job asli dengan bar sesudah keputusan dikoreksi sehingga SL yang tadinya tidak kena menjadi kena: hasil sama dengan run tanpa koreksi, dan jumlah bar terkoreksi = 1. Test ini harus gagal di kode lama.
- Bar tanggal keputusan dikoreksi: diterima sebelum keputusan → keputusan dan snapshot memakai harga baru; tepat pada waktu keputusan → sama; satu mikrodetik sesudahnya → harga lama.
- Run diulang sesudah koreksi masuk → `duplicate_identical`.
- Rantai koreksi acak: fungsi murni dibandingkan dengan `load_daily_bars_as_of` di setiap batas waktu ± 1 mikrodetik, termasuk urutannya.
- Bar tanpa `available_at` memakai versi pertama dan terhitung.
- DB versi 11 berisi run dan ledger dinaikkan. Migrasi digagalkan di tengah → tetap versi 11.
- Proses dimatikan sesudah simulasi dan sebelum commit, lalu diulang: satu run, satu catatan, snapshot dan ledger lengkap.
- `correction_received_after_the_decision_does_not_change_the_decision` tetap lulus.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Simulasi kembali memakai bar versi terkini | test SL |
| M2 | Simulasi memakai waktu keputusan untuk semua bar | test job biasa: bar sesudah keputusan hilang |
| M3 | `received_at <=` menjadi `<` | test koreksi tepat pada waktu keputusan |
| M4 | `available_at` diabaikan di fungsi murni | test rantai koreksi acak |
| M5 | Snapshot kembali diambil dari bar simulasi | test koreksi sebelum keputusan |
| M6 | Jumlah bar terkoreksi selalu 0 | test SL |
| M7 | Pembaca bukti menerima run tanpa catatan | test run lama |
| M8 | Catatan atau snapshot masuk manifest | test nilai lama kriteria 6 |
| M9 | Catatan ditulis di luar transaksi run | test insert catatan gagal → tidak ada run dan ledger |
| M10 | Catatan berbeda pada run yang sama diterima | test konflik catatan |
| M11 | Bar tanpa `available_at` dibuang | test bar tanpa `available_at` |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0C-09.md`.
