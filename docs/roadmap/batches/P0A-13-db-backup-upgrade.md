# Batch P0A-13 — Operasi engine di PC owner: backup/upgrade DB dan Windows Service

| Field | Nilai |
|---|---|
| ID | P0A-13 |
| Status | Siap |
| Task | T0-15, T0-18, PoC-02 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/storage/examples/db_inspect.rs, crates/storage/Cargo.toml, docs/operations/db-backup-upgrade.md, research/poc/windows-service/, docs/reports/P0A-13.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-11, P0B-12, P0B-13, P0A-11, P0A-12, P0B-10, P0A-17 |
| Branch | docs/p0a-13-db-backup-upgrade |
| Laporan | docs/reports/P0A-13.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

**Gabungan (25 Des 2026):** memuat T0X-01 lama (PoC-02 Windows Service). Keduanya butuh PC owner dan tidak mengubah kode produksi, jadi owner cukup duduk satu kali. Bagian A dikerjakan lebih dulu.

| | Bagian A: backup, upgrade, rollback DB | Bagian B: Windows Service |
|---|---|---|
| Kriteria terima | 1 sampai 4 | 5 |
| Tempat | Laptop, karena kedua DB asli ada di sana. Alat dan panduannya sendiri tidak bergantung pada Windows | Laptop, wajib Windows |
| Owner | Laptop menyala | Hadir, Administrator, izin restart OS |
| Bersamaan dengan agen lain | Boleh | Tidak, di laptop |
| Yang menunggu | P0A-18 (alat dan panduan) | T0-18, PoC-02 |

Bagian A boleh di-merge lebih dulu dengan bagian B `BLOCKED`; status batch tetap `Review` sampai bagian B punya bukti.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** DB lama di PC bisa dinaikkan versinya dan dikembalikan tanpa kehilangan data, terbukti pada salinan. Engine terbukti hidup lagi sebagai Windows Service sesudah crash dan restart OS tanpa login.
- **Masalah:** Migrasi 0009 baru diuji di DB sintetis. Panduan backup dan rollback belum ada, padahal engine menaikkan versi DB otomatis saat dibuka. PoC-02 langkah a–e belum pernah dijalankan karena butuh admin dan restart.
- **Temuan yang ditutup:** Celah bukti PoC-7 di laporan baseline (belum ada bukti upgrade di DB nyata); `F-64` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, alat baca-saja `db_inspect`, dan laporan `docs/reports/P0A-13.md`.
- **Dependensi:** T0-15, T0-16 (`Selesai`).
- **Prasyarat owner:** PC menyala. Kedua DB asli berada di PC owner. Tidak ada DB yang dihapus tanpa izin owner. **Wajib sebelum mulai bagian B:** owner hadir di PC, menjalankan langkah yang butuh Administrator, dan mengizinkan restart OS; tidak ada sesi agen atau proses `aiges-worker` lain di PC, karena langkahnya mematikan proses itu dan me-restart PC. Hanya bagian A yang boleh paralel.
- **Di luar scope:** Mengubah kode produksi atau migrasi, menghapus DB lama, ingest ulang.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Hash file asli sama sebelum dan sesudah seluruh prosedur.
  2. Upgrade kedua salinan selesai; `integrity_check` `ok`; semua selisih baris terjelaskan.
  3. Rollback dari salinan terbaca oleh binary lama.
  4. Bila upgrade gagal, laporkan sebagai temuan dan berhenti; jangan diperbaiki di batch ini.
  5. PoC-02 langkah a–e tercatat dengan waktu dan hasil tiap langkah; engine kembali berjalan sesudah restart tanpa login (ROADMAP Bab 6).

## 2. Wajib dibaca

ARCHITECTURE 8.1, ADR-037; `crates/storage/src/migrations.rs`; `docs/reports/phase-audit/P0/STORAGE.md`. Bagian B: PRD FR-PLAT-03; ARCHITECTURE Bab 5, ADR-030; `research/poc/windows-service/README.md`

## 3. Keputusan owner yang berlaku

Tidak ada penghapusan DB lama tanpa izin owner.

## 4. Pekerjaan

### Bagian A — backup, upgrade, rollback DB

1. Panduan singkat: hentikan engine, salin `.sqlite`, `-wal`, `-shm`, folder `ticks/` dan `raw/`, catat SHA-256, buka salinan, bandingkan, baru pindah.
2. `F-64`: PC tidak punya `sqlite3` maupun modul SQLite Python, dan membuka DB lewat worker langsung menaikkan versinya. Buat alat kecil `crates/storage/examples/db_inspect.rs` yang membuka DB dengan `SQLITE_OPEN_READ_ONLY` tanpa menjalankan migrasi, lalu mencetak JSON: versi skema, jumlah baris tiap tabel, `integrity_check`, dan `foreign_key_check`. Tanpa dependency baru dan tanpa alat luar. Daftarkan di `crates/storage/Cargo.toml` sebagai `[[example]]` dengan `test = true`, karena tanpa itu test di dalamnya tidak dijalankan `cargo test --workspace`.
3. Rollback = memakai salinan lama dengan binary lama. Binary lama menolak DB versi baru; itu perilaku yang benar.
4. Jalankan di PC pada **salinan** dua DB nyata: `data\aiges-p0a-bei-sample.sqlite` di repo dan DB forex di `%LOCALAPPDATA%\AIGES\p0a`. File asli tidak pernah dibuka oleh binary baru.
5. Sebelum dan sesudah: jumlah baris tiap tabel, `PRAGMA integrity_check`, `foreign_key_check`, versi skema. Selisih jumlah baris wajib dijelaskan per tabel.

### Bagian B — Windows Service bersama owner

1. Jalankan PoC-02 a–e persis seperti di `research/poc/windows-service/README.md`: install/start, submit job, crash `taskkill /F`, restart OS tanpa login, stop/uninstall. Catat waktu setiap langkah.
2. Folder data service terpisah dari kedua DB asli.
3. Agen menyiapkan dan memverifikasi; owner menjalankan langkah yang butuh admin dan restart. Hasil yang tidak sesuai menjadi temuan, bukan diperbaiki di sini.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya, inilah isi utamanya. Hipotesis: DB nyata naik ke skema terbaru tanpa kehilangan data. Lingkungan: PC owner, SHA `main` tercatat.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | `db_inspect` membuka DB lewat `SqliteMarketStore::open` | test: versi skema dan hash file DB lama tidak berubah |
| M2 | Satu tabel dilewati | test daftar tabel |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, mutasi tertangkap; perintah dan SHA binary tercatat | NOT RUN |
| E — System | Test workspace tetap lulus; tidak ada kode produksi yang berubah | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-13.md`.
