# Batch P0A-17 — Mata uang, satuan spread, dan kalender venue lengkap

| Field | Nilai |
|---|---|
| ID | P0A-17 |
| Status | Berjalan |
| Task | A-07, A-10 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/adapter.rs, crates/data/src/providers/exness/mod.rs, crates/data/src/providers/binance/adapter.rs, crates/data/src/providers/binance/mod.rs, crates/data/src/recorder.rs, crates/storage/src/intraday.rs, crates/domain/src/calendar.rs, crates/domain/src/config.rs, crates/domain/src/lib.rs, config/, Cargo.toml, Cargo.lock, apps/worker/Cargo.toml, apps/worker/src/runner.rs, apps/worker/src/binance_job.rs, apps/worker/src/main.rs, apps/worker/src/recorder_runner.rs, apps/worker/tests/, docs/reports/P0A-17.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-12, P0A-13 |
| Branch | fix/p0a-17-provider-currency-units |
| Laporan | docs/reports/P0A-17.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

**Gabungan (25 Des 2026):** memuat P0A-17 lama (mata uang dan spread, A-07) dan P0A-20 (kalender venue, A-10). Keduanya mengubah jalur backfill yang sama (`runner.rs`, `binance_job.rs`) dan harus selesai sebelum ingest ulang P0A-16. Commit dipisah per bagian.

Rujukan kode di bawah diperiksa pada `2e436d4`. Bila nomor baris bergeser, cari nama fungsinya.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Mata uang instrumen berasal dari provider, spread crypto dilaporkan dalam satuan bermakna, dan kalender venue forex serta crypto lengkap tanpa masa berlaku yang habis diam-diam.
- **Masalah:**
  - `exness_registration_inner` memotong tiga huruf terakhir simbol sebagai mata uang, dan memakai `USD` bila tidak bisa. `split_symbol_assets` menebak aset Binance dari daftar akhiran.
  - Kelas forex hanya menolak daftar kode tertentu, jadi enam huruf lain lolos (contoh: `XNGUSD`).
  - `intraday_bars_summary` menghitung spread semua instrumen dalam pip.
  - Jendela config libur habis 25 Maret 2027 tanpa peringatan, dan loader menerima jendela sangat panjang serta tanggal ganda.
  - `parse_timezone_offset` hanya mengenal offset tetap. Tutup awal dan kalender crypto dari backfill belum terbukti atau belum disimpan.
- **Temuan yang ditutup:** `AUD-P0-DATA-10` (Medium), `P0A-03-F3`, `AUD-P0-RESEARCH-23`, `AUD-P0-RESEARCH-24`, `F-27`, `F-42` (sisa), `P0A-03-F4` (semua Low), `AUD-P0-DATA-15` (Medium). `F-08` (Low) hanya dinilai ulang, lihat Bab 4 butir B5.
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-17.md`.
- **Dependensi:** P0A-11 (`Selesai`). Dari P0A-12 yang dipakai hanya kodenya, dan kode itu sudah ada di `main` (`cc41cb5`). PoC P0A-12 yang belum jalan mengukur 429 pada 337 permintaan beruntun; batch ini tidak menambah permintaan ke provider, jadi tidak menunggunya. P0A-16 tetap menunggu P0A-12 `Selesai`.
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Registry berversi (P0A-07), saham, kalender ekonomi dan `WARM_UP` (P0A-06), aturan `scope.market` job, backfill nyata (P0A-16), pemakaian kalender di jalur riset Exness (P0B-09).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, `listing_id`, digest kanonis bar, hash job `job-contract-v2` (K-24), test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Tidak ada mata uang yang diturunkan dari potongan simbol, di jalur Exness maupun Binance. Field mata uang yang hilang, kosong, atau bukan teks membuat registrasi gagal dengan pesan yang menyebut simbol dan field-nya.
  2. Simbol enam huruf yang bukan pasangan ISO tidak menjadi forex: registrasinya gagal dan tidak ada baris `listings`.
  3. Ringkasan crypto memakai bps dan nilainya cocok dengan hitungan terpisah. Ringkasan forex tetap dalam pip dengan angka yang sama seperti sebelumnya.
  4. Jendela libur yang hampir habis menghasilkan peringatan, saat start dan saat refresh harian, sebelum ada hari yang tidak tercakup.
  5. Batas 17:00 New York benar di kedua sisi pergantian DST.
  6. Tutup awal menghasilkan status tutup.
  7. Job backfill crypto yang asli menyimpan kalender venue-nya.
  8. DB yang dibuat sebelum batch ini tetap bisa dibangun ulang dengan `rebuild-from-raw`, dengan digest sama (aturan di Bab 4 butir A4).
  9. Hash v2 dan `scope.market` job tidak berubah untuk simbol yang sama.
  10. Hasil backfill tidak bergantung pada minggu saat dijalankan: halaman yang sama dengan `trade_sessions` minggu biasa dan minggu Natal menghasilkan `data_quality` dan digest yang sama.
  11. Penutupan berlaku per instrumen. Instrumen yang tidak punya baris kalender tidak pernah ikut kalender instrumen lain.
  12. Gap di tanggal libur masa lalu yang tidak punya catatan kalender tetap `GAP`.

## 2. Wajib dibaca

- PRD FR-DATA-04, FR-RESEARCH-01, FR-EVENT-01, FR-EVENT-07, FR-EVENT-08; ARCHITECTURE 7.1, 7.6, 10.4
- `docs/reports/phase-audit/P0/DATA.md` (DATA-10); `docs/reports/P0A-03.md` (F3, F4); `docs/reports/phase-audit/P0/verifikasi/RESEARCH.md` (N4, N6); `docs/reports/phase-audit/P0/bukti-konektor-exness.md` (baris libur Natal)
- `docs/roadmap/batches/P0B-11-b07-admission-wiring.md` Bab 4 butir 9 dan 10 (kenapa `scope.market` dibekukan); `docs/reports/P0A-11.md` (bangun ulang)
- Bentuk respons: contoh nyata Exness di `research/poc/exness-api/results/rest_probe_summary.json` (`base_currency`, `quote_currency`, `trade_sessions`); Binance [`exchangeInfo`](https://developers.binance.com/docs/binance-spot-api-docs/rest-api/general-endpoints) (`symbols[].symbol`, `status`, `baseAsset`, `quoteAsset`)

## 3. Keputusan owner yang berlaku

K-25 (disetujui dengan batasan, 25 Des 2026):

- Kalender libur spesifik per instrumen, sesi, dan sumber data. Tidak ada asumsi semua instrumen tutup penuh pada 25 Des dan 1 Jan.
- Libur menjelaskan bar yang hilang hanya bila sesuai kalender perdagangan yang berlaku untuk instrumen itu.
- Gap historis dinilai dengan kalender pada tanggal data itu, bukan kalender saat backfill dijalankan.

Bukti yang sudah ada: [`bukti-konektor-exness.md`](../../reports/phase-audit/P0/bukti-konektor-exness.md) Bab "Sesi Natal 2026 per instrumen", dan jadwal minggu biasa 7 major (diambil 20 Des 2026) di `research/poc/exness-api/results/rest_probe_summary.json` `.conditions_by_major`.

K-24 (final): kunci dan isi sama mengembalikan job yang ada. Karena itu aturan `scope.market` tidak boleh berubah di sini.

**Rancangan auditor, bukan teks K-25:** peringatan muncul bila ada hari dalam proyeksi kalender 14 hari yang berada di luar jendela; panjang jendela paling banyak 366 hari; jadwal minggu biasa yang diukur Desember 2026 dipakai mundur untuk akhir pekan dengan label `extrapolated`; bila config dan provider berbeda, hari itu dianggap tutup dan perbedaannya diperingatkan.

## 4. Pekerjaan

### Bagian A — mata uang dan spread

1. **Exness.** Ganti `exness_registration_for_category` dan `exness_forex_registration` dengan satu fungsi yang menerima simbol dan kondisi provider utuh. `category`, `base_currency`, dan `quote_currency` wajib ada; `price_currency` dan `settlement_currency` = `quote_currency`, `underlying` = `BASE/QUOTE`. Berlaku untuk ketiga kategori. Kategori hilang → gagal; cabang "tanpa kategori berarti forex" dihapus.
2. **Forex hanya ISO.** `base_currency` dan `quote_currency` harus berbeda dan keduanya kode mata uang ISO 4217 yang aktif. Daftarnya konstanta di `adapter.rs`. Jangan menyaring semua kode berawalan `X`: `XAF`, `XCD`, `XOF`, dan `XPF` adalah mata uang. Yang dikecualikan: `XAU`, `XAG`, `XPT`, `XPD`, `XDR`, `XBA` s.d. `XBD`, `XSU`, `XUA`, `XTS`, `XXX`. `CNH` bukan kode ISO, jadi `USDCNH` ditolak; tulis sebagai keterbatasan di laporan.
3. **Binance.** `binance_spot_registration` menerima entri `symbols[]` milik simbol itu. `baseAsset` dan `quoteAsset` wajib ada; daftar `QUOTE_ASSETS` dan `split_symbol_assets` dihapus. `configure_from_exchange_info` sudah mengembalikan JSON lengkap, jadi tidak ada permintaan baru. Simbol yang tidak ada di jawaban → job gagal sebelum mengunduh bar. `run_binance_backfill_with_source` mendapat parameter info simbol, seperti `provider_condition` di jalur Exness.
4. **Halaman mentah lama tetap bisa dibangun ulang** (`rebuild_db_from_raw_payloads`):
   - `request_context_json` Binance yang baru memuat `symbol_info` (`symbol`, `status`, `baseAsset`, `quoteAsset`). Exness sudah menyimpan `provider_condition` utuh.
   - Naikkan `EXNESS_PIPELINE_VERSION` dan `BINANCE_PIPELINE_VERSION`. Versi inilah pembeda halaman lama dan baru.
   - Halaman versi baru tanpa mata uang di konteksnya → bangun ulang gagal dan menyebut halamannya.
   - Halaman versi lama: pakai mata uang di konteks bila ada. Bila tidak ada (semua halaman Binance lama), **salin** `price_currency`, `settlement_currency`, `underlying`, dan `market_class` dari baris `listings` dan `canonical_instruments` di DB sumber. Nilai itu disalin, bukan dipotong ulang dari simbol. Barisnya tidak ada → gagal dan menyebut halamannya.
   - Baca baris listing itu sebelum `source_store` ditutup. Fungsi pembacanya ditaruh di `crates/storage/src/intraday.rs`; `crates/storage/src/lib.rs` milik P0B-12.
   - Ringkasan bangun ulang mencetak jumlah halaman yang memakai mata uang salinan.
   - Digest kanonis tidak memuat mata uang, jadi kecocokan digest saja tidak membuktikan mata uangnya benar. Test wajib memeriksa kolom `price_currency` di DB target.
5. **Listing yang sudah ada.** `persist_intraday_page` memakai `INSERT OR IGNORE` untuk `canonical_instruments` dan `listings`, jadi mata uang hasil tebakan di DB lama tidak pernah diperbaiki. Ganti menjadi upsert untuk `market_class`, `underlying`, `price_currency`, dan `settlement_currency`. Kolom lain dan `listing_id` tetap.
6. **`scope.market` dibekukan.** `derive_job_scope_market_and_instruments` memakai `exness_forex_registration` tanpa jaringan, dan hasilnya masuk hash v2. Pindahkan aturan lamanya (termasuk `NON_FIAT_CODES` dan `METAL_CODES`) ke fungsi klasifikasi khusus di `runner.rs` dengan hasil yang sama persis. Akibatnya label `scope.market` untuk simbol enam huruf non-ISO tetap `forex`, seperti keterbatasan yang sudah ditulis di P0B-11; registrasi datanya tetap ditolak oleh butir 2. Mengubah label itu butuh versi kontrak job baru, di luar batch ini.
7. **CLI `intraday-summary`** (`run_intraday_summary`) hanya butuh `listing_id`. Sediakan fungsi pembuat `listing_id` per provider tanpa mata uang dan pakai itu. Argumen `--category` tetap diterima.
8. **`fetch_historical`** kedua adapter membaca mata uang dari dokumen file (`base_currency`/`quote_currency`; `baseAsset`/`quoteAsset`). Tidak ada → gagal.
9. **Spread.** Field `spread_close_pips` menjadi `spread_close` dengan `unit`. Kelas pasar dibaca dari `canonical_instruments` lewat `listing_id`, bukan dari simbol. Forex: `pips`, rumus lama. Crypto: `bps` = `(ask − bid) / ((ask + bid) / 2) × 10.000`, dihitung dengan `Decimal`. Kelas lain juga `bps`, karena pip tidak terdefinisi. Listing tidak ada → `unit` `unknown` dan 0 sampel. Teks temuan di laporan job menyebut unitnya.

### Bagian B — kalender venue

1. **Config kalender per instrumen.** Ganti `config/venue_holidays.exness_fx_v0_2.toml` menjadi `config/venue_calendar.exness_v0_3.toml` (file lama tidak disisakan), versi `exness_calendar_v0.3`. Isinya dua jenis baris, dan setiap baris wajib menyebut `instruments` (daftar simbol eksplisit, tanpa wildcard), `source`, dan `observed_utc`:
   - `[[regular_week]]`: sesi minggu biasa, `valid_from`, `evidence_from`. Tanggal sebelum `evidence_from` berlabel `extrapolated`. Isi awal: 7 major dari jadwal 20 Des 2026. `AUDUSD` tutup Jumat 21:57:59, enam lainnya 21:58:59, jadi barisnya dipisah.
   - `[[closure]]`: `date`, jenis `full_day` atau `early_close` dengan jam tutup UTC. Isi awal untuk 7 major: 24 Des 2026 `early_close` 21:58:59 dan 25 Des 2026 `full_day`, bersumber dari provider; 1 Jan 2027 `full_day` bersumber owner dengan status `unverified` sampai jadwal provider minggu itu terbaca.
   - Jendela lengkap 20 Des 2026 s.d. 25 Maret 2027 tetap.
   - `holiday_on` menerima instrumen dan tanggal. Instrumen selain crypto yang tidak ada di config ditolak recorder dengan pesan `BLOCKED` seperti `F-40`; crypto tidak memakai config ini.
   - Ubah semua rujukan: `VENUE_HOLIDAYS_EXNESS_FX_VERSION`, path bawaan dan pesan error di `recorder_runner.rs`, teks bantuan `main.rs`, serta test di `config.rs`, `recorder.rs`, `recorder_runner.rs`, `exness_venue_calendar.rs`, dan `recorder_loop.rs`.
2. **Loader.** Tolak `valid_to` sebelum `valid_from`, jendela lebih dari 366 hari, daftar instrumen kosong, `source` kosong, pasangan instrumen dan tanggal ganda, dan dua `regular_week` yang bertumpuk untuk instrumen yang sama. Pesan menyebut nilainya.
3. **Peringatan.** Jadikan angka 14 hari di `recorder_runner.rs` satu konstanta. Saat start dan setiap refresh harian: bila ada hari dalam rentang itu yang tidak tercakup jendela, tulis peringatan ke stderr dan ke field baru di `RecorderRunSummary`. Pesannya memuat versi config dan `valid_to`. Hanya bila ada instrumen selain crypto. Recorder tetap berjalan; hari di luar jendela tetap `deferred_no_provider`.
4. **Zona ber-DST.** Tambah dependency `chrono-tz` di `apps/worker` (versi cocok dengan `chrono` 0.4; database zona ikut di binary, jadi tidak bergantung pada `tzdata` Windows). `derive_session_close` mengubah waktu lokal ke UTC memakai aturan zona pada tanggal itu. Alias lama (`WIB`, `WITA`, `WIT`, offset tetap) tetap bekerja. Waktu lokal yang ganda atau tidak ada → error. Market Clock per jam (`evaluate_market_clock_at`) tetap hanya menerima sesi UTC; test `any_invalid_session_defers_the_day_regardless_of_order` tidak diubah.
5. **`F-08`.** Migrasi lama tidak boleh diubah dan batch ini tanpa migrasi. Tulis di laporan akibat `recorded_at` kalender IDX lama terhadap keputusan 2020–2021 beserta buktinya, lalu usulkan statusnya. Menerimanya sebagai keterbatasan butuh owner, jadi temuan tetap `DEFERRED` sampai ada jawaban.
6. **Tutup awal.** Sesi diambil dari `trade_sessions` provider. Pada 24 Des 2026 sesi Kamis EURUSD berakhir 21:58:59 UTC, sedangkan minggu biasa 23:59:59. Buktikan dengan fixture sesi itu: 24 Des 21:58:59 `OPEN`, 21:59:00 `CLOSED`. Buktikan juga refresh harian mengganti proyeksi yang direkam sebelumnya. Jam tutup awal di config hanya untuk menilai histori dan wajib bersumber dari jadwal provider yang pernah terbaca. Bila jadwal provider minggu berjalan berbeda dari config, hari itu tutup menurut yang paling awal dan recorder menulis peringatan yang menyebut kedua sumber.
7. **Kalender crypto dari backfill.** Pada backfill Exness kelas crypto, simpan kalender dari `trade_sessions` dengan `parse_exness_trade_sessions_to_calendar` (tanpa overlay libur) sebelum halaman pertama. `trade_sessions` hilang atau rusak → job gagal. `calendar_id` memuat waktu sampai detik, jadi bila ID yang sama dengan isi yang sama sudah ada, lewati; jangan gagal. Forex tidak disimpan di sini.
8. **Binance** tidak melaporkan jadwal sesi. Jangan mengarang kalender 24/7; keluaran job menulis `venue_calendar: deferred_no_provider` (FR-EVENT-08).

9. **Gap historis** (`AUD-P0-DATA-15`). Sekarang `ProviderWeeklySessions` memakai `trade_sessions` minggu berjalan untuk seluruh histori. Gantinya:
   - Setiap slot bar yang hilang dinilai dengan kalender instrumen itu **pada tanggal slot tersebut**: `closure` di tanggal itu, lalu `regular_week` yang berlaku. Geseran DST ±1 jam yang ada tetap dipakai untuk jadwal minggu biasa.
   - `trade_sessions` dari respons tidak lagi menjelaskan gap histori. Ia tetap disimpan di `provider_condition`.
   - Tidak ada baris untuk instrumen atau tanggal itu → gap tetap `GAP`. Libur masa lalu, misalnya 25 Des 2023, tetap `GAP` sampai punya baris bersumber.
   - `availability_note` menyebut dasar penjelasannya: `closure:<tanggal>`, `regular_week`, atau `regular_week_extrapolated`.
   - Potongan kalender yang dipakai disimpan di `request_context_json` halaman versi pipeline baru, supaya `rebuild-from-raw` memberi digest sama walau config sudah berubah. Halaman versi lama memakai aturan lama dari `provider_condition`-nya.

### Test lama

Fixture kondisi Exness di `a06_exness_backfill.rs`, `raw_payload_store.rs`, dan `aud_p0_data_backfill.rs` hanya berisi `point_digits` atau tanpa mata uang. Tambahkan `category`, `base_currency`, dan `quote_currency`, serta info simbol di fixture Binance (`t0_16_engine_host.rs` dan test di `binance_job.rs` juga). Hanya penyiapannya yang berubah; asersi dan digest yang diharapkan tetap.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Fixture memakai bentuk respons nyata, dan test memakai jam tetap. `BTCUSD` dan `ETHUSD` terbukti membawa `quote_currency` (`USD`) lewat konektor baca-saja 25 Des 2026.

**Test wajib** (nama bebas):

- Registrasi: `EURUSD`; `BTCUSD`; simbol yang potongannya menyesatkan (`BTCUSDT` dengan `quote_currency` `USDT`; `1INCHEUR` dengan `EUR`); setiap field dihapus, dikosongkan, dan diisi angka.
- Non-ISO: `XNGUSD`, `XAUUSD`, dan `USDCNH` berkategori forex → gagal.
- Jalur asli: job backfill Exness crypto dan Binance di DB file; cocokkan `price_currency`, unit, dan angka bps dengan nilai yang dihitung di test. Contoh: bid 86.000, ask 86.021,6 → 2,5113 bps.
- DB lama: buat DB dengan halaman versi pipeline lama tanpa `symbol_info`, lalu `rebuild-from-raw` → digest sama dan `price_currency` sama dengan sumber. Ulangi dengan baris listing dihapus → gagal dan menyebut halaman.
- DB lama berisi listing dengan mata uang salah → backfill berikutnya memperbaikinya; jumlah bar dan digest tidak berubah.
- Proses dimatikan sesudah kalender crypto tersimpan dan sebelum halaman pertama, lalu dilanjutkan → selesai, tanpa bar ganda.
- `scope.market` dan hash v2 dibandingkan dengan nilai yang direkam **sebelum** perubahan, minimal untuk `EURUSD`, `BTCUSD`, `XAUUSD`, `SOLUSD`, dan `XNGUSD`.
- DST dengan tutup 17:00 `America/New_York`: 30 Okt 2026 → 21:00 UTC; 2 Nov 2026 → 22:00 UTC; 12 Maret 2027 → 22:00 UTC; 15 Maret 2027 → 21:00 UTC.
- Peringatan: 11 Maret 2027 (hari terakhir proyeksi = 25 Maret) belum ada; 12 Maret 2027 sudah ada; berlaku juga lewat refresh harian; watchlist crypto saja tidak menghasilkan peringatan.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Mata uang Exness kembali dari tiga huruf terakhir | test `BTCUSDT` |
| M2 | `quote_currency` hilang diganti `USD` | test field hilang |
| M3 | Aset Binance ditebak dari akhiran bila info simbol kosong | test info simbol kosong |
| M4 | Cek ISO hanya untuk kode kuotasi | test `XNGUSD` |
| M5 | Halaman lama tanpa mata uang membuat bangun ulang gagal | test DB lama |
| M6 | Halaman versi baru tanpa mata uang ikut menyalin dari listing | test halaman baru rusak |
| M7 | Listing kembali `INSERT OR IGNORE` | test listing salah |
| M8 | `scope.market` memakai daftar ISO baru | test hash v2 |
| M9 | Crypto kembali dihitung dalam pip | test angka bps |
| M10 | Satuan dipilih dari akhiran simbol, bukan kelas pasar | test ringkasan crypto berakhiran `JPY` |
| M11 | Peringatan hanya diperiksa saat start | test refresh harian |
| M12 | Batas peringatan bergeser satu hari | test 11 dan 12 Maret |
| M13 | Batas 366 hari atau cek tanggal ganda dihapus | test loader |
| M14 | New York memakai offset tetap −05:00 | test DST |
| M15 | Sesi Kamis selalu sampai 23:59:59 | test tutup awal |
| M16 | Kalender crypto tidak disimpan | test job backfill crypto |
| M17 | Overlay libur forex dipakai untuk crypto | test BTCUSD 25 Des tetap `OPEN` |
| M18 | Gap histori kembali memakai `trade_sessions` dari respons | test kriteria 10 |
| M19 | Pencarian penutupan mengabaikan instrumen | test instrumen tanpa baris |
| M20 | `closure` 25 Des berlaku untuk semua tahun | test 25 Des 2023 tetap `GAP` |
| M21 | Bangun ulang membaca config terbaru, bukan konteks halaman | test config diubah sebelum `rebuild-from-raw` |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-17.md`.
