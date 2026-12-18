# Dev Note: Serah Terima Tahap 0 (sesi 18 Desember 2026)

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Commit acuan | `main` setelah PR #10 (`7c395bc`) |
| Jenis | Dokumen pendukung untuk melanjutkan kerja di sesi baru; bukan source of truth dan bukan bukti milestone |
| Dibaca bersama | `AGENTS.md`, `docs/RULES.md` (Bab 9: baseline terkunci, kode legacy), `docs/roadmap/ROADMAP.md` Bab 4.1, [`2026-12-18-codebase-audit.md`](2026-12-18-codebase-audit.md) |

## 1. Posisi

- Dokumen sudah terkunci sebagai baseline dokumen v1 (PR #6, #7). Isinya tidak diubah tanpa keputusan owner; kolom status dan evidence boleh diperbarui.
- Tahap 0 **berjalan** atas perintah coding owner tanggal 18 Desember 2026.
- Status per task ada di ROADMAP Bab 4.1. Ringkasnya:

| Task | Status | Bukti |
|---|---|---|
| T0-01 keputusan ADR | Selesai | ADR-030 s.d. 034 dan 037 `ACCEPTED`, `TO-03` ditutup |
| T0-02 PoC-01 tick | Berjalan | Hasil sandbox; perlu diulang di perangkat owner |
| T0-21 PoC-09 migrasi | Berjalan | 9/9 skenario lulus di sandbox, uji mutasi terdeteksi; perlu diulang di Windows (PR #8) |
| T0-03 identitas berlapis | Selesai | PR #9 dan #10 |
| T0-07 timestamp UTC | Selesai | PR #10 |
| T0-04, T0-05, T0-06, T0-08 s.d. T0-20 | Belum mulai | — |

Hasil verifikasi terakhir: `cargo build`, `cargo test` (37 test lulus), dan `cargo clippy --all-targets` bersih. Satu test data BEI asli selalu dilewati (*skipped*) karena datanya tidak ada; laporkan sebagai skipped, bukan lulus.

## 2. Keputusan teknis yang sudah diterapkan di kode

Keputusan ini mengikuti dokumen terkunci. Dicatat di sini agar sesi berikutnya tidak mengulang diskusi.

### T0-03

- Domain memakai `CanonicalInstrument`, `Listing`, `Venue`, `Provider`, `MarketClass` (`Forex`, `Equity`, `Crypto`, `Metal`, `Index`, `Other`), ID bertipe (`ListingId`, `CanonicalInstrumentId`, `VenueId`, `ProviderId`), `Symbol`, `VenueSegment`, `CurrencyCode`, dan `ExternalId`.
- `Symbol` mempertahankan huruf besar/kecil (contoh: `EURUSDm`). Normalisasi huruf dilakukan adapter.
- Semua aturan identitas BEI ada di `crates/data/src/bei_identity.rs`:
  - `listing_id` berbentuk `bei:IDX:<SYMBOL>:<SEGMENT>`, `canonical_instrument_id` berbentuk `IDX:<SYMBOL>`.
  - Keterbatasan yang disengaja: perubahan ticker menghasilkan instrumen baru; tidak ada penggabungan yang dikira-kira.
- Kode board BEI yang kosong atau tidak valid dikarantina (`MissingSourceIdentity`), tidak lagi disimpan apa adanya.
- `signal_id` diturunkan dari `listing_id`. Research menghasilkan `ABSTAIN_INSUFFICIENT_DATA` bila bar dan profile berasal dari listing berbeda.
- Storage menyimpan `listing_id` dan `canonical_instrument_id`. Kolom lain masih berbentuk IDX sampai `T0-15`.

### T0-07

- Semua waktu di `TimestampSet` bertipe `DateTime<Utc>`. Field baru: `source_time_raw` dan `recorded_at`. `TimestampSet` tidak punya `Default`; pakai `TimestampSet::received(t)`.
- `utc_from_text` menolak waktu tanpa offset. Zona waktu tidak pernah diasumsikan.
- Data BEI harian hanya punya tanggal. Tanggal tetap ada di `trade_date`; `event_time`, `available_at`, dan `valid_*` dibiarkan `None`.
- `submitDateTime` E0X3 BEI tidak punya offset (contoh nyata di test: `2024-09-30T10:15:30`). Teksnya disimpan di `source_time_raw`, dan `available_at` tetap `None`.
- `PointInTime`: `Available`, `NotYetAvailable`, `OutsideValidity`, `AvailabilityUnverified`.
- Research membuang bar `NotYetAvailable` dan `OutsideValidity`. Bar `AvailabilityUnverified` tetap dipakai, tetapi dicatat sebagai opposing evidence `data_availability`.
- `decision_time` ada di `MarketContextSnapshot` dan `ResearchOutput`. Worker memakai `Utc::now()`. Replay yang butuh waktu simulasi harus memberikannya secara eksplisit (harness P0-B/P0-C).
- Akibat yang perlu diketahui owner: semua data BEI saat ini berstatus availability unverified, karena sumbernya tidak memberikan waktu tersedia. Penyelesaiannya ada di P0-A (`OD-05`, `OD-18`).

### Perubahan yang memutus kompatibilitas

- File SQLite lokal dari skema lama tidak kompatibel (`CREATE TABLE IF NOT EXISTS` tanpa migrasi). Buat ulang file tersebut; migrasi datang di `T0-15`.

## 3. Tafsiran yang disiapkan untuk task berikutnya

Tafsiran berikut **belum** diterapkan. Ini usulan agent berdasarkan dokumen terkunci; laporkan ke owner bila ada keraguan, sesuai RULES Bab 9.2 poin 4.

### T0-05 Availability dan DataQuality (ARCHITECTURE Bab 7.3)

- Dua enum terpisah, persis seperti di ARCHITECTURE. `SuspensionStatus` lama dipecah ke keduanya.
- Enum `Availability` tidak punya nilai "tidak diketahui". Karena itu field availability bertipe `Option<Availability>`. Nilainya `None` sampai Market Clock (`T0-14`) menghitungnya, dan tidak pernah diisi `OPEN` sebagai default.
  - Suspensi yang terkonfirmasi menjadi `HALT_SUSPENDED`.
  - Baris zero-trade tanpa bukti suspensi tetap `None`, dengan alasan tercatat (setara `UnverifiedZeroTradeOrNotation`).
- `DataQuality` diisi validator `data`.
  - Record yang valid dan lengkap untuk periodenya diberi `FRESH`, dengan arti "valid untuk periodenya", bukan "baru diterima".
  - Record yang dikarantina diberi `QUARANTINED`; yang gagal validasi diberi `INVALID`.

### T0-04 Observasi dan semantik harga (ARCHITECTURE Bab 7.2)

- Tambah tipe observasi: `Quote`, `Trade`, `Bar` (dengan basis harga `Bid`, `Ask`, `Mid`, `Last`, `Trade` dan jenis volume `Exchange`, `Tick`, `Turnover`), serta `InstrumentEvent`. `OrderBook`, `Funding`, dan `OpenInterest` ditambah saat ada adapter yang membutuhkannya.
- Nilai yang tidak tersedia memakai `Missing { reason }` atau `NotApplicable { reason }`, bukan `0`.
- `DailyBar` BEI dipetakan ke `Bar` harian dengan basis `Last`/`Trade` sesuai isi file. Basis yang tidak dapat dipastikan dicatat sebagai `Missing`, tidak ditebak.
- Harga tetap `f64` sampai `T0-08` (lihat Bab 4).

### T0-06 Arah short

- `Direction::Short` di domain, research, risk, dan SAKSI. Urutan SL/TP, gap, dan biaya dicerminkan untuk short. Wajib ada test oracle khusus short.
- Strategi pullback IDX tetap long-only. Short adalah kemampuan kontrak, bukan perubahan strategi.

## 4. Kendala

- Install paket tidak tersedia di sesi agent ini. Paket yang belum ada di cache Cargo: `rust_decimal` (dibutuhkan `T0-08`, ADR-031) dan `toml` (dibutuhkan `T0-10`, ADR-032).
  - Jalan keluarnya: owner mengizinkan install paket di pengaturan jaringan (berlaku di chat baru), atau dua task itu dikerjakan di perangkat owner.
- Pembuatan tag git dari sesi agent diblokir. Tag `docs-baseline-v1` dipasang owner (RULES Bab 9).
- Repository masih publik saat catatan ini ditulis. Mengubahnya menjadi privat adalah tindakan owner.

## 5. Langkah berikutnya

1. `T0-05`, lalu `T0-04`, lalu `T0-06`. Ketiganya tidak membutuhkan paket baru.
2. `T0-17` fixture sintetis, untuk menutup celah verifikasi ingest end-to-end.
3. `T0-08` dan `T0-10` setelah kendala paket di Bab 4 selesai.

Cara kerja yang dipakai di sesi ini dan sebaiknya diteruskan:

- Satu task per PR.
- Perubahan nama field dilakukan berdasarkan error kompiler, bukan cari-ganti teks, agar string SQL tidak rusak.
- Setiap aturan baru diberi test dan diuji dengan mutasi sementara di salinan kode.
- Status di ROADMAP dan bukti diperbarui di PR yang sama.
