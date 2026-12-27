# Batch P0A-24 — Versi bar harian yang benar: identitas kalender dan urutan koreksi

| Field | Nilai |
|---|---|
| ID | P0A-24 |
| Status | Siap |
| Task | A-06 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/data/src/derived_bars.rs, crates/data/src/lib.rs, crates/storage/src/derived_bars.rs, crates/storage/src/lib.rs, crates/storage/src/migrations.rs, crates/storage/src/integrity_tests.rs, crates/storage/migrations/, apps/worker/src/main.rs, apps/worker/tests/p0a21_derived_bars.rs, apps/worker/tests/p0a23_calendar_mapping_guard.rs, apps/worker/tests/p0a24_daily_bar_versions.rs, docs/reports/P0A-24.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | fix/p0a-24-daily-bar-versions |
| Laporan | docs/reports/P0A-24.md |

> **Siap sejak 28 Des 2026.** Ketiga bug direproduksi di `main` `e036793` lewat binary `aiges-worker` dengan data sintetis. Tidak butuh kredensial, VPS live, atau data asli.

Prioritas: P0, menahan P0B-06 · Kesulitan: Tinggi

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, dan tidak me-merge: batch Critical diaudit sesi lain dulu.
- **Tujuan:** Bar harian yang dibaca strategi selalu bisa ditelusuri ke kalendernya, dan versinya sama dengan yang memang diketahui pada waktu keputusan.
- **Temuan yang ditangani:** `P0A-21-A5`, `P0A-21-A7`, `P0A-21-A9` (Medium). Bagian `derive-daily-bars` dari `AUD-P0-DATA-16` ikut tertutup.
- **Kenapa Critical:** menambah migrasi dan mengubah versi data yang dipakai keputusan. Kesalahannya tidak memunculkan error.
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan.
- **Dependensi:** P0A-21, P0A-23 (`Selesai`).
- **Prasyarat owner:** Tidak ada.

**Perilaku sekarang dan yang diminta** (EURUSD, 4 Juni 2024 untuk A7 dan A9; 22 Desember 2026 untuk A5):

| Temuan | Skenario | Sekarang | Diminta |
|---|---|---|---|
| A7 | Hari tersimpan tanpa jam 15. Sesudah itu masuk koreksi jam 10 (high 1,5; diterima 6 Juni), lalu H1 telat jam 15 (high 1,9; diterima 8 Juni). Job dijalankan sekali sesudah keduanya | `as_of` 7 Juni: high 1,2, 23 input | high 1,5, 23 input |
| A9a | Koreksi 1,5 diterima 10 Juni, lalu koreksi 1,7 untuk jam yang sama bertanggal 8 Juni. Job dijalankan sekali sesudah keduanya | `as_of` 11 Juni: 1,5. H1: 1,7 | 1,7 |
| A9b | Sama, tetapi job juga dijalankan di antara kedua koreksi | Koreksi 1,7 diabaikan: 0 versi baru; `as_of` 9 Juni 1,2 dan 11 Juni 1,5. H1: 1,7 di keduanya | 1,7 di keduanya |
| A5a | Bar dibentuk dengan kalender lama, lalu dibentuk lagi dengan kalender yang menjelaskan 4 jam hilang | Tetap `GAP`; 0 versi baru | Kalender baru memberi `FRESH`; hasil kalender lama tetap ada dan tetap `GAP` |
| A5b | Kebalikannya: kalender baru tidak menjelaskan 4 jam itu | Tetap `FRESH`; 0 versi baru, padahal laporan menulis 4 jam hilang | Kalender baru memberi `GAP`; hasil kalender lama tetap ada |

Di A5 kedua file kalender memakai teks versi yang sama. Menyimpan teks versi saja tidak cukup.

**Kriteria terima:**

1. **Identitas kalender.** Setiap bar harian forex menyimpan versi dan SHA-256 isi kalender yang dipakai. SHA-nya sama dengan `venue_calendar_sha256` di laporan backfill.
2. **Kalender berbeda = seri berbeda.** SHA kalender ikut menentukan identitas bar. Seri lama tidak diubah, dikoreksi, atau disembunyikan. Skenario A5a dan A5b memberi hasil yang diminta.
3. **Pembaca menyebut kalender.** Fungsi terbaru, `as_of`, hitungan, dan digest wajib menerima identitas kalender. Tidak ada nilai bawaan dan tidak ada "kalender terbaru". Kalender yang belum pernah dipakai memberi hasil kosong, bukan seri kalender lain.
4. **Crypto** memakai penanda "tanpa kalender" yang eksplisit. Bar pertama yang sama tetap tidak bisa tersimpan dua kali.
5. **A7.** Untuk waktu terima yang maju, `as_of` di setiap waktu sama dengan hasil bila job dijalankan sesudah setiap kejadian. Tidak ada `as_of` yang memuat H1 sebelum H1 itu diterima, kecuali H1 di versi harian pertama (aturan P0A-21 Bab 4.5).
6. **A9.** Untuk hari yang semua H1 pertamanya ada sejak jalan pertama, `as_of` harian sama dengan agregasi `load_intraday_bars_as_of` di setiap waktu, termasuk saat jam mundur dan saat job jalan di antara koreksi.
7. **Jalan ulang** tanpa input baru: 0 baris baru, digest sama.
8. **Migrasi dari skema 14** yang sudah berisi bar harian: tidak ada baris hilang atau berubah nilainya. Kalender baris lama ditandai tidak diketahui dan tidak pernah dikembalikan untuk kalender yang diketahui. Migrasi yang gagal di tengah tidak meninggalkan perubahan.
9. **Kasus normal tidak berubah.** Pada fixture tanpa H1 telat dan tanpa jam mundur, OHLCV, label, jam hilang, `received_at`, dan `available_at` sama seperti sebelum perubahan.
10. **Laporan `derive-daily-bars`** memuat versi dan SHA kalender.

**Di luar scope:** label H1 yang sudah tersimpan (`P0A-22-A3`), `rebuild-from-raw` dengan kalender lain (`AUD-P0-WORKER-41`), pemeriksaan versi di loader kalender (sisa `AUD-P0-DATA-16`), dan identitas dataset generation secara utuh (K-46); `P0A-21-A6`, `-A8`, `-A10`; isi file kalender; pemanggilan bar harian oleh job riset (P0B-06).

## 2. Wajib dibaca

K-46, K-45, K-27, dan K-26 di [`ROADMAP.md`](../ROADMAP.md); [`P0A-21-audit.md`](../../reports/P0A-21-audit.md) Bab 5; [`P0A-21-derived-bars.md`](P0A-21-derived-bars.md) Bab 4.4 sampai 4.6; [`P0A-18-audit.md`](../../reports/P0A-18-audit.md) Bab 5 (aturan tabel append-only); `derive_daily_bars_from_h1_versions` di `crates/data/src/derived_bars.rs`; `versions_to_append` dan `load_derived_daily_rows` di `crates/storage/src/derived_bars.rs`; `load_intraday_bars_as_of` di `crates/storage/src/intraday.rs`

## 3. Keputusan owner yang berlaku

1. **Tiga temuan ini wajib `RESOLVED` sebelum P0B-06** (owner, 27 Des 2026). Keputusan K-46 saja tidak menyelesaikannya.
2. **K-46:** kalender baru tidak mengubah label lama, dan hasil harus bisa ditelusuri ke kalendernya. Batch ini menerapkannya hanya untuk bar harian turunan.
3. **K-27:** setiap bar dibaca dalam versi yang diketahui saat dipakai.
4. **K-45:** `p0a-22/db` tidak dibuka, juga tidak untuk membaca: membuka DB dengan kode baru akan memigrasikannya. `p0a-16/db1` dan `db2` juga tidak dipakai.

## 4. Pekerjaan

### 4.1 Identitas kalender (A5)

- Migrasi `0015`: tambahkan versi dan SHA kalender ke bar harian, dan masukkan SHA ke kunci versi pertama serta ke trigger `INSERT`. Migrasi `0014` tidak diubah.
- Kolom kunci tidak boleh punya nilai default (`P0A-18-A3`). SQLite menganggap `NULL` saling berbeda di indeks unik, jadi "tanpa kalender" dan "tidak diketahui" tidak boleh bergantung pada `NULL` tanpa penjagaan lain.
- SHA diambil dari `VenueHolidaysConfig.sha256`, tidak dihitung dengan cara baru.

### 4.2 Koreksi sebelum H1 telat (A7)

Versi antara dibentuk dari input versi yang sudah tersimpan (`derived_daily_bar_inputs`) ditambah koreksi yang diterima sebelum H1 telat. Tempat logikanya pilihan pelaksana; agregasinya tetap satu fungsi, bukan salinan kedua. Perlindungan `P0A-21-A1` tidak boleh hilang.

### 4.3 Koreksi dengan jam mundur (A9)

Untuk satu jam H1, versi yang berlaku adalah `observation_id` terbesar di antara yang sudah diterima, sama seperti `load_intraday_bars_as_of`. `received_at` hanya menentukan kapan versi mulai terlihat.

### 4.4 Versi algoritma

Aturan pemilihan versi berubah, jadi versi algoritma bawaan naik menjadi `derived_daily_h1_v2`. Baris `v1` tidak ditimpa. Perbandingan kriteria 9 dijalankan dengan `--algorithm-version` yang sama di kode lama dan baru, karena versi itu ikut di-hash.

## 5. PoC, test, dan uji mutasi

**PoC lebih dulu,** di kode sebelum perubahan: ulangi lima skenario di Bab 1 lewat binary asli dan cocokkan kolom "Sekarang". Bila ada yang tidak terulang, berhenti dan laporkan.

**Test wajib:**

- Lima skenario Bab 1 lewat binary asli, dengan nilai persis.
- **Uji acak dengan seed tetap:** H1 telat, koreksi, koreksi dibalik, waktu terima sama, jam mundur, dan job yang jalan di titik acak. Pembandingnya kriteria 5 dan 6, dan dihitung terpisah dari kode produksi. Seed yang sama harus gagal di kode lama. Penyimpangan yang ternyata berasal dari `P0A-21-A6` atau `-A8` dicatat, bukan disembunyikan dengan membuang seed-nya.
- Migrasi skema 14 berisi bar harian dengan koreksi, termasuk kegagalan di tengah.
- Proses dimatikan di tengah penulisan, lalu diulang.

Test lama tidak dilonggarkan. Yang boleh berubah hanya argumen kalender, nama versi algoritma, dan digest harian yang berubah **karena nama versi itu**. Untuk setiap digest yang diganti, laporan menunjukkan bahwa kode baru dengan `--algorithm-version derived_daily_h1_v1` masih memberi digest lama.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | SHA kalender dikeluarkan dari kunci pencarian saat menyimpan | A5a, A5b |
| M2 | SHA kalender dikeluarkan dari indeks unik atau trigger | test kunci versi pertama |
| M3 | Yang dibandingkan teks versi, bukan SHA | A5 dengan versi yang sama |
| M4 | Pembaca mengembalikan seri kalender lain bila yang diminta tidak ada | kriteria 3 |
| M5 | Baris lama ditandai dengan kalender yang sedang dipakai | kriteria 8 |
| M6 | Bar crypto pertama bisa tersimpan dua kali | kriteria 4 |
| M7 | Versi antara A7 tidak dibentuk | A7 |
| M8 | H1 telat ikut masuk ke versi antara | A7: 23 input, bukan 24 |
| M9 | `received_at` versi antara diisi waktu H1 telat | A7, `as_of` 7 Juni |
| M10 | Koreksi dipilih menurut `received_at` | A9a |
| M11 | Koreksi yang bertanggal mundur dilewati bila job sudah pernah jalan | A9b |
| M12 | Jalan ulang menambah baris | kriteria 7 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima dipetakan ke test | NOT RUN |
| B — Design | Batas crate dipatuhi; satu fungsi agregasi; aturan append-only P0A-18 | NOT RUN |
| C — PoC | Lima skenario terulang di kode lama | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite; CI 4/4 termasuk Windows | NOT RUN |
| F — Evidence | Bukti sintetis tidak ditulis sebagai bukti dataset asli; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

**Yang tidak dibuktikan batch ini:** perilaku di dataset asli, dan kebenaran isi kalender. Riwayat versi juga tetap bisa berbeda antara DB yang diisi bertahap dan yang dibangun sekaligus (P0A-21 Bab 4.5).

## 7. Selesai bila

- Semua gate `PASS` dan audit independen menyatakan `PASS`.
- Pelaksana menulis usul status ketiga temuan di laporan. Auditor yang mengubahnya menjadi `RESOLVED` di `bug_finding.md`.
- Baris A-06 di [`STATUS.md`](../STATUS.md) dan ROADMAP diperbarui sesuai bukti.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-24.md`.
