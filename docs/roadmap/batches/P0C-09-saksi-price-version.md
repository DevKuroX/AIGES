# Batch P0C-09 — SAKSI tidak mencampur versi harga tanpa tanda

| Field | Nilai |
|---|---|
| ID | P0C-09 |
| Status | Draft |
| Task | C-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/migrations/, crates/storage/src/, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0C-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0c-09-saksi-price-version |
| Laporan | docs/reports/P0C-09.md |

> **Status Draft.** Menunggu owner mengunci definisi K-27 di Bab 3. Bab 1, 4, dan 5 masih ditulis untuk redaksi lama (simulasi memakai harga terbaru) dan ditulis ulang sesudah dikunci. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1. Rujukan kode diperiksa pada `2e436d4`.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Setiap run SAKSI menyatakan versi harga yang dipakai, dan run campuran tidak bisa menjadi bukti.
- **Masalah:** Di `run_saksi_shadow`, keputusan memakai `load_daily_bars_as_of` (bar yang diketahui saat itu), sedangkan simulasi memakai `load_daily_bars_by_source` (bar yang sudah dikoreksi). Tidak ada tanda. `load_daily_bars_as_of` juga dipanggil sekali per tanggal keputusan dan memuat semua bar.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-24` (Medium; usul High menunggu owner, tidak menahan batch), `AUD-P0-STORAGE-27` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0C-09.md`.
- **Dependensi:** P0A-11 (`Selesai`). Task C-01 masih menunggu sisa OD-15 dan O-13, tetapi keduanya hanya menyangkut model fill di P0C-01, bukan batch ini. Tidak bersamaan dengan P0A-17, P0A-18, P0A-21, P0B-12, atau P0B-13 karena file atau nomor migrasinya sama.
- **Prasyarat owner:** Mengunci definisi K-27 (Bab 3).
- **Di luar scope:** Model fill (P0C-01), rumus digest dan isi `SimulationManifest`, versi bar index dan corporate action (simulasi tidak memakai harganya), laporan bukti (P0C-06).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Bar yang dikoreksi di antara keputusan dan simulasi menghasilkan tanda.
  2. Run bertanda ditolak oleh pembaca bukti. Run lama tanpa catatan versi harga juga ditolak, dengan alasan berbeda.
  3. Hasil tanpa koreksi identik dengan sebelumnya: `run_id`, golden digest, isi ledger, dan payload keputusan sama dengan nilai yang direkam sebelum perubahan.
  4. Bar harian dimuat sekali per run, berapa pun jumlah tanggalnya, dan bar yang dilihat setiap keputusan sama persis dengan hasil `load_daily_bars_as_of`.
  5. DB versi 11 berisi run SAKSI naik versi tanpa kehilangan baris, dan mengulang run lama yang sama tetap `duplicate_identical`.

## 2. Wajib dibaca

PRD FR-SAKSI-06, FR-SAKSI-07, NFR-05; ARCHITECTURE 7.5, 7.6, Bab 11; `docs/reports/phase-audit/P0/verifikasi/STORAGE.md` (N1, N8); `run_saksi_shadow` di `runner.rs`; `load_daily_bars` dan `persist_saksi_run` di `crates/storage/src/lib.rs`; `apps/worker/tests/saksi_shadow_job.rs`

## 3. Keputusan owner yang berlaku

**K-27, aturan owner (25 Des 2026, belum dikunci):** keputusan memakai harga yang tersedia saat keputusan dibuat; harga, timestamp, dan sumbernya disimpan sebagai snapshot; simulasi historis memakai harga yang tersedia pada timestamp simulasi, bukan harga terkini; simulasi ulang bisa direproduksi dari data dan versi yang sama.

**Usulan definisi teknis (auditor, menunggu owner):**

1. Setiap bar dibaca dalam versi yang diketahui pada waktu bar itu dipakai. Berlaku sama untuk keputusan dan simulasi. Untuk simulasi, waktu itu adalah saat bar tersebut tutup (`available_at`).
2. Bar yang belum tutup pada waktu itu tidak pernah terbaca. Koreksi provider yang baru diterima sesudahnya tidak dipakai, baik di keputusan maupun simulasi.
3. Tiap keputusan menyimpan snapshot: harga, timestamp bar, `received_at`, sumber, dan identitas versi bar. Tiap run menyimpan hash seluruh versi bar yang dipakai, sehingga run ulang dengan hash sama memberi hasil sama.
4. Bar yang kemudian dikoreksi provider tetap disimulasikan dengan harga lamanya. Run melaporkan jumlahnya, supaya harga yang ternyata salah tidak tersembunyi. Memakai harga hasil koreksi berarti run baru dengan data yang diberi identitas sendiri.

**Yang berubah di kode:** `run_saksi_shadow` sekarang mensimulasikan bar versi terkini lewat `load_daily_bars_by_source`. Itu melanggar butir 1.

## 4. Pekerjaan

1. **Rekam dulu nilai sekarang** (`run_id`, digest, ledger) dari job asli tanpa koreksi, sebagai nilai harapan kriteria 3.
2. **Muat sekali.** Fungsi storage baru mengembalikan semua versi bar harian satu sumber beserta `observation_id` dan `corrects`, urut seperti `load_daily_bars`. Fungsi murni memilih versi yang diketahui pada satu waktu dengan aturan SQL yang sama: `available_at` kosong atau ≤ waktu keputusan, koreksi hanya bila `received_at` ≤ waktu keputusan, lalu `observation_id` terbesar. Bandingkan waktu sebagai waktu UTC pada presisi yang tersimpan. `run_saksi_shadow` memakai keduanya untuk keputusan dan untuk pandangan terkini. Query index dan corporate action per tanggal tetap.
3. **Tanda campuran.** Untuk setiap keputusan, bandingkan setiap bar yang diketahui saat itu dengan versi terkini bar yang sama (sumber, tanggal, segmen, simbol, listing). Semua bar dihitung, bukan hanya milik kandidat, karena `build_market_context` memakai semuanya.
   - Berbeda berarti ada kolom isi yang berbeda. Yang tidak dibandingkan: `source_file` dan semua kolom waktu. Dengan begitu koreksi A→B→A yang kembali ke harga semula bukan campuran.
   - Bar yang baru dikenal sesudah keputusan bukan versi kedua, jadi tidak menandai run.
4. **Simpan.** Migrasi baru dengan nomor bebas berikutnya (0012 pada `2e436d4`): tabel append-only `saksi_run_price_versions`, satu baris per `run_id` (kunci utama, merujuk `saksi_runs`), berisi versi aturan, hash bar yang dilihat keputusan, hash bar versi terkini untuk kunci yang sama, jumlah bar berbeda, dan `price_versions_mixed` (0 atau 1, dengan `CHECK` bahwa nilainya cocok dengan jumlah). Trigger menolak `UPDATE` dan `DELETE`.
   - **Jangan** menaruhnya di `SimulationManifest`, `SaksiReport`, atau hasil per sinyal. Ketiganya ikut digest, `run_id`, atau hash payload, sehingga kriteria 3 dan 5 akan gagal.
   - Baris ditulis di transaksi yang sama dengan run dan ledger, lewat fungsi simpan yang menerima catatan versi harga. `persist_saksi_run` yang lama tetap ada untuk test dan tidak menulis catatan; run seperti itu tidak sah sebagai bukti.
   - Run yang sama diulang: catatan sama → `duplicate_identical`; catatan berbeda → error; run lama tanpa catatan → catatan ditambahkan.
5. **Pembaca bukti.** Belum ada pembaca di kode. Tambah satu fungsi storage yang memuat run sebagai bukti dan mengembalikan error untuk run tak dikenal, tanpa catatan, atau campuran. Dokumentasikan bahwa P0C-06 dan P0D-03 wajib memakainya. `load_ledger_decision` dan audit ledger tidak berubah, karena rekonstruksi run campuran tetap boleh.
6. **Keluaran job.** Job tetap `SUCCEEDED` (K-27 meminta tanda, bukan kegagalan). Keluaran JSON memuat `price_versions_mixed`, jumlah bar, kedua hash, dan `evidence_eligible`, yang diambil dengan memanggil pembaca bukti. Laporan job menulisnya di `findings`, dan di `limitations` bila campuran.
7. Sesuaikan jumlah migrasi yang ditulis tetap di test `lib.rs` (`assert_eq!(count, 11)`) dan daftar tabel append-only di `integrity_tests.rs`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak ada asumsi teknis baru. Untuk `AUD-P0-STORAGE-27`, ukur job yang sama dengan build release sebelum dan sesudah, 300.000 bar dan minimal 100 tanggal keputusan; lampirkan waktu dan memori puncak.

**Test wajib:**

- Job asli dengan satu bar dikoreksi sesudah keputusan: tanda ada, jumlah = 1, angka fill memakai harga baru, keputusan memakai harga lama, dan pembaca bukti menolak.
- Koreksi pada instrumen tanpa kandidat; koreksi yang diterima tepat pada waktu keputusan (bukan campuran) dan satu mikrodetik sesudahnya (campuran); A→B→A.
- Sifat: rantai koreksi acak, bandingkan fungsi murni dengan `load_daily_bars_as_of` di setiap batas waktu ± 1 mikrodetik, termasuk urutannya.
- Upgrade: DB versi 11 berisi run dan ledger. Migrasi digagalkan di tengah → tetap versi 11.
- Proses dimatikan sesudah simulasi dan sebelum commit, lalu diulang: satu run, satu catatan, ledger lengkap.
- Test lama `correction_received_after_the_decision_does_not_change_the_decision` tetap lulus.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Tanda selalu `false` | test job dengan koreksi |
| M2 | Hanya bar milik kandidat yang diperiksa | test instrumen tanpa kandidat |
| M3 | `received_at <=` menjadi `<` | test koreksi tepat pada waktu keputusan |
| M4 | `available_at` diabaikan di fungsi murni | test sifat |
| M5 | Simulasi memakai bar versi keputusan | test angka fill |
| M6 | Perbandingan memakai `observation_id`, bukan isi | test A→B→A |
| M7 | Pembaca bukti menerima run campuran | test pembaca |
| M8 | Pembaca bukti menerima run tanpa catatan | test run lama |
| M9 | Tanda masuk manifest | test `run_id` dan digest tetap |
| M10 | Catatan ditulis di luar transaksi run | test insert catatan gagal → tidak ada run dan ledger |
| M11 | Catatan berbeda pada run yang sama diterima | test konflik catatan |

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
