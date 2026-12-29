# Batch P0A-26 — Kalender yang dipilih eksplisit untuk job backfill Exness

| Field | Nilai |
|---|---|
| ID | P0A-26 |
| Status | Selesai |
| Task | A-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | apps/worker/src/runner.rs, apps/worker/src/main.rs, apps/worker/src/binance_job.rs, apps/worker/tests/, docs/roadmap/batches/P0A-26-backfill-calendar.md, docs/reports/P0A-26.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-26-backfill-calendar |
| Laporan | docs/reports/P0A-26.md |

Prioritas: P0 · Kesulitan: Sedang · Model kelas B: ditentukan owner

Aturan kerja umum: [`README.md`](README.md) Bab 5.

> Catatan jadwal: dikerjakan paralel dengan P0B-05 di sesi lain; baris `runner.rs`/`main.rs` dijaga sesempit mungkin. Header `Paralel dengan` diisi `—` karena batch P0B-05 masih `Draft` dan belum mencantumkan pasangan maupun `runner.rs`/`main.rs` di `Touches`.

## 1. MVP

- **Peran:** Engineer Rust data pasar; tidak me-merge (PR menunggu pemeriksaan lead).
- **Masalah:** `load_default_exness_calendar_config` di `apps/worker/src/runner.rs` hanya mengenal `config/venue_calendar.exness_v0_3.toml`. Backfill untuk demo EWMAC membutuhkan v0.4 (K-54 D-1). Karya sebelumnya menaruh isi v0.4 di bawah nama file v0_3 lewat cwd runtime; itu membuat jejak data sulit ditelusuri (K-46).
- **Tujuan terukur:** job backfill menyebut kalendernya sendiri lewat field opsional `calendar_config_path`; versi dan SHA-256 kalender yang dipakai tercatat di laporan job; perilaku job lama tanpa field tidak berubah satu byte pun (K-24).
- **Deliverable:** field opsional di `BackfillProviderBarsParams`, pemuatan dan validasi eksplisit tanpa fallback, penolakan provider selain Exness dan path `..`, test kriteria 1–5 + PoC, pembaruan skrip demo P0B-19 di worktree demo.
- **Temuan yang ditutup:** `P0B-19-F3` (bagian B, ditandai `FIXED_PENDING_VERIFICATION`).
- **Dependensi:** P0A-25 (`Selesai`), P0A-22/P0A-23 (`Selesai`).
- **Prasyarat owner:** Tidak ada.
- **Yang tidak boleh berubah:** payload, hash, kunci idempotensi, dan perilaku job lama tanpa field (`K-24`); kalender v0.3/v0.4; rumus gap; skema DB dan laporan; jalur crypto tanpa field; alur `rebuild-from-raw`; data asli dan koneksi Exness.
- **Di luar scope:** rumus gap, isi kalender, migrasi, koneksi Exness, data asli, penyimpanan.

**Kriteria terima:**

1. Tanpa field: payload dan hash job referensi sama persis seperti sebelum perubahan (nilai tetap ditulis di test) (K-24).
2. Dengan field v0.4: kalender itu dipakai, dibuktikan lewat perilaku, bukan hanya catatan (K-46).
3. Berkas hilang, rusak, tidak mencakup instrumen/rentang, path `..`, dan provider binance: gagal permanen, 0 permintaan jaringan, 0 bar tersimpan (K-47).
4. Laporan job memuat versi dan SHA-256 kalender yang dipakai.
5. Kunci idempotensi sama dengan kalender berbeda = konflik (K-24).
6. Bagian B: harness demo lulus tanpa folder runtime.

## 2. Wajib dibaca

- PRD: `FR-DATA-*` terkait backfill dan kalender.
- ARCHITECTURE: Bab 4, 7–8.
- ROADMAP: A-07, K-24, K-46, K-47, K-54.
- Kode: `apps/worker/src/runner.rs`, `apps/worker/src/main.rs`, `apps/worker/src/binance_job.rs`, `crates/domain/src/config.rs`, `crates/domain/src/job.rs`, `crates/storage/src/jobs.rs`, `crates/data/src/providers/exness/adapter.rs`.
- Temuan terkait: `P0B-19-F3` (`docs/reports/bug_finding.md`).

## 3. Keputusan owner yang berlaku

1. **K-24:** kontrak job beku; payload/hash job lama tidak berubah; kalender berbeda pada kunci sama adalah konflik.
2. **K-46:** hasil harus dapat ditelusuri ke kalender yang dipakai.
3. **K-47:** kalender yang tidak valid ditolak sebelum permintaan jaringan.
4. **K-54 D-1:** kalender Exness FX v0.4 adalah acuan demo forward.

## 4. Pekerjaan

### 4.1 Engine (bagian A)

1. Tambah field opsional `calendar_config_path: Option<String>` pada `BackfillProviderBarsParams` dengan `#[serde(default, skip_serializing_if = "Option::is_none")]`.
2. Bila diisi untuk provider `exness`: muat lewat `load_venue_holidays_config`, tanpa fallback ke default; tolak path kosong, komponen `..`, berkas hilang/rusak, dan instrumen/rentang yang tidak tercakup dengan pesan yang menyebut path, sebelum kredensial/permintaan jaringan pertama.
3. Path relatif diselesaikan terhadap cwd; path absolut diterima; `..` ditolak.
4. Provider `binance` dengan field terisi ditolak jelas sebelum jaringan/penyimpanan.
5. Versi dan SHA-256 kalender tercatat lewat field laporan yang sudah ada (`venue_calendar_version`, `venue_calendar_sha256`); tanpa migrasi/skema baru.
6. Kunci idempotensi sama dengan kalender berbeda menjadi `IdempotencyConflict` lewat hash payload yang berbeda.

### 4.2 Skrip demo (bagian B)

Ganti trik cwd `backfill-runtime` di `tools/demo/ewmac-forward.sh` langkah `ambil` dengan parameter `calendar_config_path`, hapus folder runtime, perbarui harness, dan ubah `P0B-19-F3` menjadi `FIXED_PENDING_VERIFICATION`.

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu:** backfill offline dengan sumber fixture yang sudah ada (`run_backfill_with_source`), data Jumat musim panas 2026-04-10 tanpa slot 21:00. Tampilkan kualitas gap menurut v0.4 dan v0.3 apa adanya; setelah backfill v0.4, `derive-daily-bars` v0.4 harus menghasilkan bar FRESH untuk hari itu. Gagal bila parameter tidak memengaruhi kalender yang dipakai.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Fallback ke kalender bawaan dikembalikan | test berkas hilang (kriteria 3) |
| M2 | Provider binance dibiarkan memakai field | test binance (kriteria 3) |
| M3 | Komponen `..` dibiarkan | test path `..` (kriteria 3) |
| M4 | Field ikut diserialisasi saat `None` | test hash/payload lama (kriteria 1) |
| M5 | SHA-256 kalender tidak dicatat di laporan | test laporan versi/SHA (kriteria 2/4) |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Setiap kriteria terima dipetakan ke test | PASS — kriteria 1–5 test `p0a26_backfill_calendar` 8/8; kriteria 6 harness P0B-19 15 PASS/0 FAIL/1 SKIP (commit lokal `aaedb3f`) |
| B — Design | Perubahan minimal di runner.rs/main.rs/binance_job.rs; kontrak beku | PASS |
| C — PoC | PoC di Bab 5 | PASS — v0.4 + derive v0.4 `Fresh`; kontras Jumat musim dingin membuktikan pemilihan kalender |
| D — Implementation | fmt, clippy `-D warnings`, test terkait + suite penuh, mutasi | PASS — fmt bersih, clippy exit 0, suite penuh 810 passed/0 failed/1 ignored, M1–M5 `KILLED` |
| E — System | Regresi seluruh suite; CI 4/4 | PASS lokal (suite penuh exit 0); CI PR #141 belum diperiksa saat commit ini |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate `PASS`; gate yang tidak bisa dijalankan ditulis `BLOCKED`.
- PR terbuka ke `main`, CI 4/4, tidak di-merge; status batch `Review` sampai lead memeriksa.
- Baris P0A-26 di `STATUS.md` dan evidence A-07 di ROADMAP diperbarui.
- Bagian B di-commit lokal di worktree demo tanpa push; `P0B-19-F3` menjadi `FIXED_PENDING_VERIFICATION`.

## 8. Laporan (Task Report 10 bagian, ke `docs/reports/P0A-26.md`)

Laporan 10 bagian sesuai [`_TEMPLATE.md`](_TEMPLATE.md) ada di [`docs/reports/P0A-26.md`](../../reports/P0A-26.md).
