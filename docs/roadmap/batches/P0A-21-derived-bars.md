# Batch P0A-21 — Bar multi-timeframe dari rekaman (FR-DATA-03)

| Field | Nilai |
|---|---|
| ID | P0A-21 |
| Status | Berjalan |
| Task | A-06 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/data/src/derived_bars.rs, crates/data/src/lib.rs, crates/storage/migrations/, crates/storage/src/, apps/worker/src/main.rs, apps/worker/tests/p0a21_derived_bars.rs, docs/reports/P0A-21.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | P0A-16 |
| Branch | feat/p0a-21-derived-bars |
| Laporan | docs/reports/P0A-21.md |

> **Siap sejak 26 Des 2026.** Dicocokkan dengan `main` `c46ed29` (sesudah P0A-18 merge; skema versi 13). Batas hari dan aturan hari Minggu adalah keputusan owner (K-26). Rincian teknis di Bab 4 adalah usulan auditor yang diturunkan dari PRD, ARCHITECTURE, dan aturan versi harga yang sudah berlaku; bukan keputusan owner baru.

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** AIGES membentuk bar harian sendiri dari bar H1 yang tersimpan, dengan batas hari eksplisit dan tanpa bocor masa depan.
- **Masalah:** Agregasi H1 ke harian belum ada. Bar harian broker berisi bar Minggu pendek (`F-10`), jadi tidak boleh dipakai. Strategi harian (B-02) dan Event Gate forex (B-05) menunggu bar ini.
- **Temuan yang ditutup:** `F-10` (High, `PROVIDER_LIMITATION`)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-21.md`.
- **Dependensi:** P0A-11 dan P0A-18 (`Selesai`; nomor migrasi). Tidak menunggu P0A-16: PoC memakai salinan DB forex lama.
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** indikator dan strategi (P0B-06); keputusan apakah bar tidak lengkap boleh dipakai strategi (B-01, B-11); pemanggilan dari job riset (P0B-06, P0B-09); timeframe selain harian; saham (K-16); perubahan jalur backfill atau kalender.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, isi `intraday_bars`, digest yang sudah ada, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Hasil sama dengan agregasi manual, bid dan ask terpisah.
  2. Koreksi H1 menghasilkan versi derived baru.
  3. Forex tidak punya bar Sabtu atau Minggu; H1 Minggu terhitung di bar Senin. Crypto tetap tujuh bar per minggu.
  4. Tidak ada bar harian yang tersedia sebelum bar H1 terakhirnya tersedia.
  5. Hari yang belum berakhir tidak menghasilkan bar. Jam yang hilang tidak diisi: bar ditandai tidak lengkap, dan jamnya tercatat.
  6. Dijalankan ulang tanpa input baru: tidak ada baris baru, dan digest tidak berubah.
  7. Setiap bar menautkan semua observasi H1 yang dipakai dan versi algoritmanya (`FR-DATA-03`).

  Butir 1 sampai 4 sudah ada sejak rekonsiliasi 24 Des dan tidak diubah. Butir 5 sampai 7 memperjelas `FR-DATA-03` dan `FR-DATA-06`.

## 2. Wajib dibaca

PRD FR-DATA-03, FR-DATA-06, `OD-01` di Bab 15; ARCHITECTURE 7.2, 7.5, 7.6, ADR-037; `load_intraday_bars_as_of` di `crates/storage/src/intraday.rs` (aturan versi yang sudah berlaku); `explain_missing_bars_with_schedule` dan `HistoricalGapCalendar` di `crates/data/src/providers/exness/adapter.rs`; migrasi 0009 (pola versi) dan 0013 (pola trigger append-only); `docs/operations/db-backup-upgrade.md`; `docs/reports/P0A-18-audit.md` Bab 5 (celah trigger yang sudah pernah lolos)

## 3. Keputusan owner yang berlaku

- `OD-01`: bar harian broker tidak dipakai.
- K-26: batas hari 00:00 UTC; jam Minggu masuk Senin untuk instrumen yang tutup akhir pekan. K-11: batas hari trading juga 00:00 UTC.
- K-27: setiap bar dibaca dalam versi yang diketahui saat dipakai.
- K-25: kalender per instrumen, dinilai pada tanggal datanya.

Definisi bar harian strategi masih dikunci lagi di B-11. Batch ini tidak memutuskan `OD-17`.

## 4. Pekerjaan

### 4.1 Input

Bar `timeframe = H1` dari `intraday_bars`, per `listing_id` dan `price_basis`. Bid dan ask tidak pernah dicampur dan tidak dijadikan mid. Bar H1 yang belum tutup sudah dibuang saat ingest (`incomplete_bars_skipped`); agregasi tetap menolak input yang `period_end`-nya melewati waktu eksekusi.

### 4.2 Batas hari dan sesi

Semua waktu UTC. Tidak ada konversi zona waktu dan tidak ada pergeseran DST pada batas hari. DST hanya memengaruhi jam mana yang dianggap tutup, dan itu sudah ditangani kalender yang ada.

| Aturan | Instrumen | Isi bar `trade_date` D |
|---|---|---|
| `merge_sunday_into_monday` | forex | Selasa–Jumat: H1 dengan awal di `[D 00:00, D+1 00:00)`. Senin: `[Minggu 00:00, Selasa 00:00)` |
| `calendar_day` | crypto | `[D 00:00, D+1 00:00)`, tujuh hari |

- Batas hari dan aturan akhir pekan adalah parameter wajib, tanpa nilai bawaan. Kombinasi yang salah (forex dengan `calendar_day`, crypto dengan `merge_sunday_into_monday`) adalah error.
- H1 forex yang jatuh pada hari Sabtu tidak digabung diam-diam: dihitung dan dilaporkan sebagai anomali.
- H1 Minggu tetap masuk Senin walau Senin libur. Barnya ditandai tidak lengkap bila jam yang hilang tidak dijelaskan kalender.

### 4.3 Nilai

- `open` = open H1 pertama; `high` = maksimum; `low` = minimum; `close` = close H1 terakhir. Urutan menurut `period_start`, bukan urutan baris.
- Semua hitungan `Decimal`. Komponen H1 yang `NULL` membuat komponen harian itu `NULL` beserta alasannya, bukan dihitung dari sisa jam.
- `volume` dijumlahkan hanya bila semua input punya `volume_kind` yang sama; selain itu `NULL` beserta alasannya. `turnover` tidak pernah dijadikan volume.

### 4.4 Jam yang hilang

- Jam tanpa H1 dikelompokkan per rentang, lalu diperiksa dengan `explain_missing_bars_with_schedule` memakai kalender instrumen itu. Tidak ada logika kalender baru.
- Semua rentang terjelaskan → `FRESH`. Ada yang tidak terjelaskan → `GAP`, beserta daftar jamnya. Crypto tidak punya jadwal tutup, jadi butuh 24 jam penuh.
- Hanya H1 berkualitas `FRESH` dan `GAP` yang dipakai. Kualitas lain dihitung sebagai jam hilang yang tidak terjelaskan. Label `GAP` pada H1 berarti ada lubang sebelum bar itu, bukan barnya yang rusak.
- Hari tanpa satu pun H1 tidak menghasilkan bar. Jumlahnya dilaporkan, dipisah antara yang dijelaskan kalender dan yang tidak.
- **Keterbatasan yang harus ditulis di laporan:** libur sebelum Desember 2026 belum ada di `config/venue_calendar.exness_v0_3.toml`, jadi harinya akan tampil `GAP`. Jangan menambah tanggal libur dari dugaan.

### 4.5 Waktu dan versi

- `period_end` = akhir hari (00:00 UTC hari berikutnya). `available_at` = yang paling akhir di antara `period_end` dan `available_at` semua inputnya.
- Bar hanya dibuat bila `period_end` sudah lewat menurut `Clock` yang disuntikkan.
- **Versi pertama** dibentuk dari versi H1 pertama. Koreksi H1 diputar ulang menurut `received_at`, dan setiap perubahan menjadi versi harian baru dengan `corrects`. `received_at` versi baru = `received_at` H1 yang mengubahnya. Membangun versi pertama langsung dari H1 terbaru **membocorkan koreksi ke keputusan lama**.
- H1 yang baru datang sesudah bar harinya tersimpan juga menjadi versi baru. Akibatnya, riwayat versi bisa berbeda antara DB yang diisi bertahap dan DB yang dibangun sekaligus; tampilan terbarunya tetap sama. Tulis ini di laporan.
- Pembacaan: satu fungsi tampilan terbaru, dan satu fungsi `as_of(decision_time)` dengan aturan yang sama seperti `load_intraday_bars_as_of`.

### 4.6 Penyimpanan dan duplikat

- Migrasi baru dengan nomor bebas berikutnya (0014 bila belum terpakai): tabel bar harian turunan dan tabel relasi ke `observation_id` inputnya. Keduanya append-only dengan trigger `UPDATE`, `DELETE`, dan `INSERT` seperti 0013, dan masuk ke test append-only. Trigger `INSERT` memeriksa setiap kunci unik **dan** `rowid` (`P0A-18-A1`). Kolom kunci tidak boleh punya nilai default, karena default dipasang sesudah trigger berjalan (`P0A-18-A3`).
- Kunci versi pertama: `listing_id`, `trade_date`, `price_basis`, batas hari, aturan akhir pekan, dan versi algoritma. Satu versi hanya boleh dikoreksi satu kali (`corrects` unik).
- Setiap bar menyimpan hash isi inputnya. Hash dihitung dari waktu, basis, dan nilai, **bukan** dari `observation_id`, supaya dua DB berbeda memberi hash yang sama. Input sama → tidak ada baris baru.
- Versi algoritma baru tidak menimpa versi lama.

### 4.7 Perintah

- Subperintah baru di `aiges-worker` (usulan nama `derive-daily-bars`) dengan argumen DB, provider, instrumen, batas hari, dan aturan akhir pekan. Keluaran JSON: jumlah bar per kualitas, jam yang hilang, hari tanpa bar, anomali Sabtu, versi baru, dan digest.
- Instrumen tidak terdaftar atau tanpa H1 → exit code bukan 0, tanpa baris tersimpan. Satu instrumen disimpan dalam satu transaksi.
- Tidak ada `JobType` baru. Pemanggilan otomatis dari job diputuskan di P0B-06. Tulis di laporan bahwa bar ini belum dipakai job riset mana pun.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: pada histori forex nyata, hasil Rust sama persis dengan hitungan independen dan tidak ada H1 yang hilang atau terhitung dua kali.

1. Salinan DB forex dari `~/.local/share/AIGES/migration/aiges-p0a-db1.tar.gz` di VPS (SHA `788b7b7a…`). Jangan pakai `p0a/db1` (`P0A-13-F1`). Kerja hanya pada salinan yang sudah di-upgrade.
2. **Hitungan pembanding ditulis terpisah** (SQL atau Python, tidak memanggil kode Rust), untuk semua hari, 7 pair, bid dan ask. Target: 0 perbedaan pada tanggal, OHLC, dan jumlah input.
3. **Kekekalan jumlah:** total H1 yang dipakai per basis sama dengan H1 di DB: 48.202 per pair, USDCHF 48.201. Bila ada H1 yang tidak dipakai, setiap barisnya dijelaskan.
4. 0 bar Sabtu dan Minggu. Laporkan jumlah bar harian per pair dan jumlah `GAP`.
5. Lima hari diperiksa manual di laporan (tanpa data mentah berlebih): Senin biasa, Senin sesudah pergantian DST, Jumat, satu hari `GAP`, dan hari pertama data.

**Yang tidak dibuktikan PoC ini:** crypto pada data nyata (hanya data uji; DB crypto lama tidak tersedia, dan DB baru menunggu P0A-16), kebenaran harga provider, dan libur sebelum Desember 2026.

**Test wajib:** jalur asli lewat binary dengan pencocokan angka; `as_of` pada tiga waktu (sebelum tutup, tepat tutup, sesudah koreksi); untuk DB yang dibangun sekaligus, `as_of(t)` harian sama dengan agregasi hasil `load_intraday_bars_as_of(t)`; proses dimatikan di tengah lalu diulang; DB versi sebelumnya berisi data naik versi tanpa kehilangan; dua DB memberi digest sama.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | H1 Minggu membentuk bar sendiri | test forex akhir pekan |
| M2 | Aturan Minggu diterapkan ke crypto | test crypto tujuh hari |
| M3 | Batas hari digeser satu jam | test agregasi manual |
| M4 | `open`/`close` diambil menurut urutan baris, bukan waktu | test input teracak |
| M5 | Bid dan ask tertukar atau tercampur | test bid/ask |
| M6 | Bar dibuat untuk hari yang belum berakhir | test jam tiruan |
| M7 | `available_at` = awal hari atau waktu input pertama | test `as_of` sebelum tutup |
| M8 | Versi pertama dibangun dari H1 terbaru | test koreksi dengan `as_of` sebelum koreksi |
| M9 | Jam hilang tidak menurunkan kualitas | test jam hilang |
| M10 | Hash input memuat `observation_id` | test dua DB |
| M11 | Jalan ulang menyimpan baris baru | test jalan ulang |
| M12 | Input `NULL` dianggap 0 atau dilewati | test komponen `NULL` |
| M13 | Volume dijumlahkan walau `volume_kind` berbeda | test volume campuran |
| M14 | Trigger append-only salah satu tabel dihapus, atau cabang `rowid`/satu kunci uniknya hilang | test append-only |
| M15 | Satu kolom hilang dari kunci versi pertama atau dari hash input | test yang membedakan tiap kolom |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-21.md`.
