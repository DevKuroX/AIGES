# Batch P0B-10 — B-06 Trade Proposal hipotetis dan data Signal Card per akun

| Field | Nilai |
|---|---|
| ID | P0B-10 |
| Status | Selesai |
| Task | B-06 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/risk-event/src/signal_card.rs, crates/risk-event/src/lib.rs, crates/risk-event/Cargo.toml, Cargo.lock, docs/reports/P0B-10.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-11, P0B-12, P0B-13, P0A-11, P0A-12, P0A-13, P0A-14 |
| Branch | feat/p0b-10-b06-trade-proposal |
| Laporan | docs/reports/P0B-10.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Satu sinyal menghasilkan satu kartu per akun dengan semua field PRD 7.10 (FR-UX-01).
- **Masalah:** Belum ada tipe Signal Card. Draft lama menaruhnya di `crates/domain` dengan kelas C, padahal isinya memakai keluaran Risk Engine: kelas C dilarang menyentuh Risk, dan crate domain tidak boleh bergantung ke `risk-event`.
- **Temuan yang ditutup:** —
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-10.md`.
- **Dependensi:** B-04 (`Selesai`).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** UI, notifikasi, tombol "Pakai sinyal", penyimpanan ke DB, perhitungan risiko baru, order.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Satu sinyal, dua akun dengan ekuitas dan mata uang berbeda: lot, margin, risiko, dan budget sama persis dengan penilaian risiko akun masing-masing.
  2. Setiap field PRD 7.10 ada di JSON: terisi atau beralasan. Test membandingkan daftar field, jadi field yang hilang ketahuan.
  3. Tidak ada nomor akun asli di kartu atau fixture.
  4. Uang dan harga memakai `Decimal`.

## 2. Wajib dibaca

PRD FR-UX-01, Bab 7.10, FR-RISK-15; ARCHITECTURE Bab 3, 10.1; `crates/risk-event/src/tier1.rs`, `portfolio.rs`

## 3. Keputusan owner yang berlaku

Akun baru default L1. Tidak ada jalur order di P0.

## 4. Pekerjaan

1. Tipe `SignalCard` berversi dengan semua bagian tabel PRD 7.10. Tiap field yang bisa kosong memakai bentuk "nilai" atau "tidak tersedia + alasan"; tidak ada `0` atau teks kosong sebagai pengganti.
2. Fungsi murni pembuat kartu dari sinyal, spesifikasi instrumen, dan daftar hasil penilaian risiko per akun. Kartu tidak menghitung ulang risiko: angka disalin dari `Tier1RiskAssessment` dan penilaian portfolio.
3. Sinyal yang ditolak Risk atau Event tetap punya kartu, lengkap dengan verdict dan alasannya.
4. Budget harian diambil dari `remaining_hard_capacity` bila penilaian portfolio akun itu diberikan; tanpa penilaian itu, atau bila `daily_loss.status` = `Unknown` (nilainya 0 padahal tidak diketahui), ditulis "tidak tersedia" beralasan. Rekam jejak SAKSI selalu "tidak tersedia" beralasan sampai C-05.
5. `serde_json` dari workspace ditambahkan ke `aiges-risk-event` untuk test bentuk JSON; bukan dependency baru di workspace.
6. Exit `signal_reversal`: TP dan net RR `not_applicable` beralasan.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Fungsi murni; contoh dua akun dilampirkan di laporan sebagai JSON.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Pakai penilaian akun pertama untuk semua akun | test dua akun |
| M2 | Field kosong ditulis 0 | test alasan |
| M3 | Kartu tidak dibuat saat ditolak | test verdict tolak |
| M4 | Hapus satu field | test daftar field |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | PASS |
| B — Design | Batas crate dan ADR terkait dipatuhi | PASS |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | PASS |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC (skipped di Linux VPS karena sampel lokal hanya di PC owner) | PASS |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- B-06 ditulis `Selesai` dengan label **Modul saja**; kartu disambung ke job asli di P0B-06.
- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-10.md`.
