# Batch P0A-10 — A-11 perbaikan: harga ditolak (P0A-01-F1), ukuran frame `.atks` (P0A-01-F2), ukur ulang sesi London

| Field | Nilai |
|---|---|
| ID | P0A-10 |
| Status | Review |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, crates/data/Cargo.toml, crates/data/src/recorder.rs, apps/worker/src/exness_ws.rs, apps/worker/src/recorder_runner.rs, crates/storage/src/tick_segments.rs, research/p0-a/price-recorder-live/, docs/reports/P0A-10.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-04 |
| Branch | fix/p0a-10-a11-price-parse-frame-batching |
| Laporan | docs/reports/P0A-10.md |

Prioritas: P0 jalur kritis (penutup A-11) · Kesulitan: Sedang · Model kelas A

Aturan kerja umum: [`README.md`](README.md) Bab 5. Dibuat dari audit PR #65 ([`docs/reports/P0A-01.md`](../../reports/P0A-01.md)).

**Waktu:** Bagian 1–2 kapan saja. Bagian 3 (live) hanya saat pasar forex buka, **di sesi London 15:00–17:00 WIB**, sebagai pembanding run sesi Asia di P0A-01 (owner sengaja menjalankan P0A-01 di sesi Asia).

## 1. MVP

- **Masalah:**
  - **F1:** 53,5% tick live (10.524 dari 19.666) ditolak `invalid_or_lossy_bid/ask`. Harga dikirim Exness sebagai JSON number, lalu `parse_price_json_to_points` menolak bila ada digit bukan nol melewati `digits` instrumen. Penyebabnya belum dibuktikan: provider memang mengirim presisi lebih tinggi dari `digits`, `digits` yang dipakai salah, atau ada artefak `f64` saat angka dicetak ulang.
  - **F2:** recorder mem-flush hampir setiap tick (7.982 frame untuk 9.142 tick, 84,35 B/tick), sehingga K-P10 #3 FAIL (13,26–15,16 GB/tahun > 6 GB/tahun). PoC-10 mengukur ~4,5 B/tick dengan frame berisi banyak tick.
- **Tujuan terukur:** tick yang ditolak hanya yang memang tidak sah, tanpa kehilangan presisi diam-diam, dan K-P10 #3 PASS pada data live sesi London.
- **Dependensi:** P0A-01 (Selesai sebagai batch; A-11 masih Sebagian).
- **Yang tidak boleh berubah:** migrasi 0001–0008, format header `.atks` v2 (`ATK2`), dan keterbacaan segmen v1/v2 lama.
- **Di luar scope:** crypto/saham (P0A-08), F-48.

## 2. Wajib dibaca

- PRD `FR-DATA-02`, `FR-DATA-10`, `FR-DATA-11`, `NFR-07`; ARCHITECTURE Bab 8 (TO-07)
- [`docs/reports/P0A-01.md`](../../reports/P0A-01.md), `research/p0-a/price-recorder-live/summary.json`, PoC-10 README
- Kode: `crates/data/src/recorder.rs` (`parse_price_json_to_points`), `apps/worker/src/exness_ws.rs`, `apps/worker/src/recorder_runner.rs` (flush), `crates/storage/src/tick_segments.rs`
- Data lokal: tabel `tick_rejections` di `%LOCALAPPDATA%\AIGES\p0a\recorder-live-fx` (harga mentah sebagai teks). **Hanya baca**, lewat subcommand worker atau test Rust, bukan tool eksternal (F-64).

## 3. Keputusan owner yang berlaku

1. **Bukti dulu, baru perbaikan (F1).** Ambil minimal 20 contoh `raw_bid`/`raw_ask` yang ditolak dari `tick_rejections` (per pair), lalu tunjukkan di laporan: teks mentah, `digits` yang dipakai, dan `digits` dari `getInstrumentCondition`.
2. **Tidak ada pembulatan diam-diam.** Kalau provider memang mengirim presisi lebih dari `digits`:
   - simpan pada presisi provider (skala per instrumen tercatat di metadata segmen/indeks); atau
   - tolak dan hitung (perilaku sekarang), **hanya bila** ada bukti provider menganggap digit itu tidak sah.

   Pilih yang didukung bukti dan tulis alasannya. Kalau penyebabnya artefak `f64` saat parsing, parse angka JSON dari teks mentah aslinya (fitur `arbitrary_precision` serde_json, atau `RawValue`). Dependency/fitur baru dicatat.
3. **Batching frame (F2):** flush saat buffer mencapai **256 tick atau 5 detik**, mana yang lebih dulu, plus flush saat disconnect, shutdown, dan pergantian segmen. Kehilangan data saat crash dibatasi ≤ 5 detik per instrumen, dan setelah restart rentang itu tercatat sebagai gap beralasan, bukan hilang diam-diam. Angka 256 dan 5 detik dibaca dari config/konstanta bernama; owner bisa mengubahnya.
4. A-11 naik ke `Selesai` hanya bila Bab 7 PASS seluruhnya.

## 4. Pekerjaan

1. **F1 investigasi:** contoh mentah (keputusan 1), klasifikasi penyebab, dan hitungan per pair per penyebab.
2. **F1 perbaikan** sesuai keputusan 2, beserta test dari contoh struktur nyata (angka sintetis dengan bentuk dan panjang digit yang sama, **bukan** salinan harga mentah).
3. **F2 perbaikan** sesuai keputusan 3. Verifier, reader replay, dan recovery tetap benar untuk frame berisi banyak tick.
4. **Live sesi London (15:00–17:00 WIB)** dengan perintah dan data dir baru (`recorder-live-fx-london`) seperti P0A-01, durasi ≥ 60 menit, 2× disconnect, 1× crash + restart. Laporkan semua metrik P0A-01 Bab 4 dan **bandingkan dengan sesi Asia** (tabel berdampingan: tick/dtk, spread, gap, rasio tolak).
5. **K-P10 #3 ulang:** byte/tick dari segmen nyata sesi London, proyeksi tahunan 7 major di laju median dan p95.

## 5. Test dan uji mutasi

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kembali ke parser lama (tolak semua digit berlebih) | Test dari bentuk harga nyata yang sah |
| M2 | Digit berlebih dibulatkan/dipotong diam-diam | Test lossless (round-trip teks → titik → teks) |
| M3 | Flush setiap tick (batas 256 diabaikan) | Test jumlah frame untuk N tick |
| M4 | Buffer tidak di-flush saat disconnect/shutdown | Test flush di event putus |
| M5 | Rentang crash tidak tercatat sebagai gap setelah restart | Test recovery |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-DATA-02/10/11, NFR-07 dipetakan ke test dan angka live | PASS (test F1/F2 + live: 23.707 tick, 0% tolak, 0% `missing_event_ts`) |
| B — Design | Batas crate; header `ATK2` dan migrasi tidak berubah | PASS |
| C — PoC lapangan | Bab 4 butir 4–5 di sesi London | FAIL (live 61 mnt London–NY overlap + 0% tolak + crash/restart PASS; K-P10 #3 median PASS `4,006 GB/thn`, **p95 FAIL `6,867 GB/thn` > 6** — `P0A-10-F4`) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, M1–M5 tertangkap | PASS (279 passed / 1 ignored; baseline 270; M1–M5 KILLED) |
| E — System | Segmen v1 (`recorder-weekend`) dan v2 sesi Asia (`recorder-live-fx`) tetap terbaca; regresi lain lulus | PASS (test unit v1/v2 + regresi Gate E 15/15 + `startup_scan` live 14/14) |
| F — Evidence | Angka dari program; tanpa harga mentah atau nomor akun di repo | PASS (`ROADMAP_STATUS_OK`, `secret-scan` 0 temuan; summary/kp10 ditulis program) |

## 7. Selesai bila

- Rasio tolak hanya berisi alasan sah yang terbukti (target mendekati 0% untuk pasar normal), tanpa pembulatan diam-diam.
- K-P10 #3 PASS (≤ 6 GB/tahun) di data live sesi London.
- Perbandingan sesi Asia vs London ada di laporan.
- A-11 di STATUS dan ROADMAP menjadi `Selesai` (kalau semua butir PASS), atau tetap `Sebagian` dengan alasan.
