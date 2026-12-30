# Batch P0B-09 — B-05 Event Gate per profile

| Field | Nilai |
|---|---|
| ID | P0B-09 |
| Status | Berjalan |
| Task | B-05 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/risk-event/, crates/domain/src/economic_calendar.rs, crates/domain/src/lib.rs, apps/worker/src/event_context.rs, apps/worker/src/lib.rs, apps/worker/src/manual_ticket.rs, apps/worker/src/api/orders.rs, apps/worker/tests/, config/, Cargo.lock, docs/reports/P0B-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P21-06 |
| Branch | feat/p0b-09-b1-konteks-event (bagian B1; A sudah merge di #170) |
| Laporan | docs/reports/P0B-09.md |

> **30 Des 2026: bagian A dikerjakan atas perintah lead (K-57), status `Berjalan`.** Bagian B (penyambungan) belum. Catatan Draft lama: diperiksa terhadap kode `32790b5` pada 26 Des 2026 dan **belum bisa `Siap`**. Yang menahan ada di Bab 1. Auditor melengkapi Bab 4 dan 5 serta memvalidasi `Touches` sesudah penahannya selesai. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat satu task, uji mutasi, audit independen sebelum merge.

**Alasan Critical (K-32).** Batch ini mengubah `evaluate_event_gate` di `crates/risk-event/src/lib.rs` dan pemanggilnya di `runner.rs`. Bila salah, kandidat bisa lolos saat pasar tutup atau di jendela event, dan dicatat `CLEAR`. Hari ini kalender yang tidak ditemukan menghasilkan `WARNING`, bukan `LOCKOUT` (bukti P0A-12, 25 Des). **Yang terdampak:** setiap keputusan riset, seluruh hasil SAKSI yang memakai keputusan itu, dan jalur order bot di P2. Kesalahannya tidak terlihat dari hasil job, karena job tetap `SUCCEEDED`.

**Penyambungan:** job asli mencari kalender lewat fungsi venue dari P0A-12, bukan lewat venue mentah di listing. Dibuktikan dengan job yang dijalankan pada 25 Des ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9).

## 1. MVP

- **Masalah / tujuan:** B-05 Event Gate per profile. Isi task dan acceptance ada di ROADMAP (B-05) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-12, P0A-17 (keduanya selesai), dan **P0A-21**. Job riset dan SAKSI hanya membaca bar harian `idx_equity_eod_professional` (`runner.rs:787`, `:1049`), jadi EURUSD dan BTCUSD belum bisa lewat job asli. A-10 masih `Sebagian`
- **Keputusan owner yang dibutuhkan:** (1) ambang shock untuk forex dan crypto. Satu-satunya config memakai angka saham IDX: gerak harian 15% dan rentang harian 18% (`config/event_gate.idx_exploratory_v0_1.toml`). Angka usulan harus diukur dari data, bukan ditebak. (2) durasi blackout dan perilaku saat kalender ekonomi gagal. Sumbernya sudah diputuskan (K-43) dan datanya masuk lewat P0A-06; sampai datanya ada, kalender ekonomi tetap `deferred_no_provider` (FR-EVENT-08)
- **Pindahan dari P0A-06 (30 Des 2026):** `WARM_UP` (`FR-EVENT-09`, `F-06`); durasinya menunggu pengukuran P0A-08.
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-EVENT-02, FR-EVENT-03, FR-EVENT-05
- ARCHITECTURE: ARCHITECTURE Bab 10
- ROADMAP: B-05; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-16, K-25 (kalender per instrumen), K-26 (bar harian 00:00 UTC), K-32 (Critical). `FR-EVENT-08`: provider yang belum ada menghasilkan status eksplisit, bukan `LOCKOUT` otomatis.

- **K-51 (28 Des 2026):** implementasikan `WARM_UP` (`A9`), pemeriksaan `LOCKOUT` pada waktu sinyal/penilaian/aktivasi, dan pembatalan order bot yang dapat diaudit tanpa menutup posisi terbuka dengan pengecualian order manual `FR-BOT-29` (`A10`, `FR-EVENT-03`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #8–#14.

- **K-57:** lead berwenang menetapkan aturan berlabel `exploratory`; tabel keputusan Bab 4.2 berasal dari lead (prompt P0B-09-A, 30 Des 2026).
- **K-58 butir 5:** shock = TR bar harian selesai terakhir >= 3 × ATR(20); satu rumus ATR (rumus EWMAC). **Butir 6:** blackout 30 menit sebelum dan sesudah event; kalender gagal dimuat berarti bot ditahan.

## 4. Pekerjaan

### 4.1 Pembagian A/B

- **Bagian A (modul saja, PR `feat(P0B-09): gerbang event waktu keputusan, bagian A`):** fungsi murni `evaluate_event_gate_v1` di `crates/risk-event/src/event_gate_v1.rs`, config `config/event_gate.fx_crypto_exploratory_v0_1.toml`, dan `apply_event_gate_to_origin` (`FR-BOT-29`). Tidak ada pemanggil; `evaluate_event_gate`, `EventAssessment`, `runner.rs`, `crates/research/`, `economic_calendar.rs`, dan `calendar.rs` tidak diubah.
- **Bagian B1 (boleh mulai):** Bab 4.4. **Bagian B2 (belum boleh mulai):** menyambung modul ke job riset di `runner.rs` (fakta 1–4 di 4.3), dimensi `FR-EVENT-05` di sinyal dan potongan SAKSI, `WARM_UP` (`A9`, menunggu durasi dari P0A-08), dan pembatalan order bot (`A10`, menunggu jalur order bot P23-01). B2 butuh spesifikasi sendiri dan menjadi PR terpisah. Keputusan lead 30 Des 2026 (K-57): dipisah supaya bagian yang siap tidak ikut menunggu.

### 4.2 Tabel keputusan (lead, K-57, `exploratory`)

| Kondisi | Keputusan | Bot boleh masuk |
|---|---|---|
| Pasar tidak `OPEN` | `LOCKOUT` | tidak |
| Kalender venue tidak ada (`availability` kosong) | `WARNING` | tidak |
| Kalender ekonomi `Lockout` | `LOCKOUT` | tidak |
| Kalender ekonomi `Unavailable` / `Expired` / `NotCovered` | `WARNING` beralasan (bukan `LOCKOUT` otomatis, FR-EVENT-08) | tidak (K-58 butir 6) |
| Kalender ekonomi `Warning` | `WARNING` | ya |
| Shock: TR bar harian selesai terakhir >= 3 × ATR(20) bar sebelumnya, tanpa event `high` relevan di periode bar itu | `LOCKOUT` | tidak |
| Shock sama, ada event `high` relevan di periode bar itu | `WARNING` | ya |
| Bar kurang (perlu 22: ATR(20) bar sebelumnya butuh 21 bar), bar terakhir basi, atau harga tidak valid | `WARNING`, `shock_check_unavailable` | tidak |
| Selain itu | `CLEAR` | ya |

Semua alasan dicatat; keputusan akhir yang paling ketat, dan bot boleh masuk hanya bila semua alasan membolehkan. Bar yang tersedia sesudah waktu keputusan tidak dipakai; bar ganda, tidak urut, atau mengaku tersedia sebelum periodenya selesai ditolak dengan error. Order manual: `LOCKOUT` menjadi peringatan dengan alasan asli; asal lain tidak pernah dilonggarkan. Shock volume dan spread: `not_configured`.

### 4.3 Fakta kode untuk bagian B

Fakta kode yang harus dijawab saat itu:

1. **Waktu yang dinilai.** Kedua pemanggil memakai `evaluate_market_clock`, yang menilai tanggal bar. Menurut usulan spesifikasi EWMAC (belum dikunci), keputusan harian forex terbit pada hari bursa berikutnya, jadi pasarnya perlu dinilai pada waktu keputusan (`evaluate_market_clock_at`). Hasil saham IDX tidak boleh berubah.
2. **Kalender untuk histori.** Kalender yang dicatat sesudah waktu keputusan tidak dipakai. Akibatnya keputusan lama akan `WARNING` (`deferred_no_provider`), termasuk hari libur. Tetapkan apakah itu diterima atau ditangani.
3. **Satu jalur bersama.** Pencarian venue, Market Clock, dan gate ditulis dua kali di `runner.rs` (sekitar baris 851 dan 1221). Keduanya harus memakai aturan venue yang sama.
4. **`Touches` belum lengkap.** `FR-EVENT-05` menambah data sesi, jarak ke event, kelas event, dan kondisi pasar pada sinyal, serta potongan laporan SAKSI. Itu menyentuh `crates/domain/src/decision.rs` dan crate SAKSI, yang belum tercantum. Pengaruhnya ke digest lama harus diperiksa.
5. **Shock volume dan spread** (`FR-EVENT-02`) belum ada di kode; yang ada hanya harga.

### 4.4 Bagian B1: satu konteks event, dan peringatan event di order manual

1. **Satu pembungkus** di `apps/worker/src/event_context.rs`: menerima `listing_id`, waktu keputusan, kalender venue, versi kalender ekonomi, kebijakan, config gerbang, dan bar harian. Market Clock (`evaluate_market_clock_at`), kalender ekonomi, dan `evaluate_event_gate_v1` dihitung di dalamnya untuk waktu dan pasangan yang sama. Pemanggil tidak bisa memasukkan hasil dari waktu atau pasangan lain. Venue dicari dengan `exness_venue_calendar_id_for_listing`.
2. **`P0B-09-A1`:** bila salah satu mata uang sedang di jendela event `high` yang diketahui, hasilnya `Lockout` walau mata uang lain tidak tercakup. Celah cakupan tetap dilaporkan. Yang tidak tercakup tanpa event yang diketahui tetap `NotCovered`.
3. **Order manual (`FR-BOT-29`):** `serve-trading` memuat kalender venue, kalender ekonomi 2027, dan kebijakannya, lalu mengisi peringatan `EventLockout` dan `nearest_event` yang sudah ada di kontrak. `LOCKOUT` hanya memperingatkan. Kalender yang tidak bisa dimuat tetap `CannotCompute`, bukan "aman". `--holidays-config` yang selama ini dibaca lalu dibuang harus dipakai.
4. **Bar harian di `serve-trading` tidak ada**, jadi shock dilaporkan tidak bisa dihitung. Jangan mengambil data baru untuk ini.

**Tidak berubah:** `runner.rs`, `crates/research/`, strategi EWMAC, `evaluate_event_gate` lama, bentuk JSON kontrak `manual-order-v1`, dan angka 30 menit atau 3 × ATR.

**Kriteria terima B1:** (a) 10 menit sebelum FOMC, tiket EURUSD dan NZDUSD memuat peringatan event dengan nama dan jamnya, EURGBP tidak; order tetap bisa dikonfirmasi. (b) Batas 30 menit inklusif, diuji 1 detik di kedua sisi. (c) Kalender hilang, rusak, habis masa cakup, atau direkam sesudah waktu keputusan menghasilkan `CannotCompute`. (d) Peringatan yang muncul di antara rincian dan konfirmasi menghasilkan `409`. (e) Digest EWMAC dan suite `p0b06`, `p0a_vertical_slice` tidak berubah tanpa mengedit test. (f) Program asli `serve-trading` dijalankan, bukan hanya fungsi.

**Mutasi wajib B1:** waktu Market Clock dibedakan dari waktu kalender; `NotCovered` didahulukan lagi; kalender gagal dimuat dianggap tidak ada event; `LOCKOUT` menolak order manual; mata uang quote diabaikan.

## 5. Test dan uji mutasi

**Bagian A** (`crates/risk-event/tests/`):

| Kriteria | Test |
|---|---|
| PoC ATR = EWMAC `atr20` di setiap bar | `p0b09a_atr_poc::poc_atr_matches_ewmac_atr20_on_every_bar` (3 deret, 1.020 bar) |
| 1. Setiap baris tabel, semua kombinasi, paling ketat | `k1_every_row_and_every_combination_yields_the_strictest_decision` (180 kombinasi, oracle terpisah) |
| 2. Batas 3 × ATR dan 30 menit | `k2_shock_boundary_exactly_three_atr_locks_one_tick_below_does_not`, `k2_blackout_thirty_minutes_inclusive_one_second_outside_clear` |
| 3. Kalender 2027 asli | `k3_real_calendar_fed_locks_eurusd_btcusd_not_eurgbp_and_nzdusd_bot_held` |
| 4. 1.000 kasus acak, bar masa depan | `k4_random_future_bars_never_change_the_result` |
| 5. Manual | `k5_manual_lockout_becomes_warning_other_origins_stay_lockout` |
| 6. Input hilang | `k6_no_combination_of_missing_inputs_is_clear_or_bot_allowed` |
| Bar ganda/tidak urut, `FR-EVENT-05`, config | `bars_duplicate_unordered_or_early_are_rejected_with_error`, `fr_event_05_dimensions_and_result_provenance`, `config_loads_with_hash_and_rejects_unknown_fields` |
| 7. Gerbang lama | seluruh test `aiges-risk-event`, `p0b06_*`, `p0a_vertical_slice` tanpa edit |

Mutasi M1–M8: log `ws/opus/mutasi-p0b09a.log` (lihat `docs/reports/P0B-09.md` Bab 6.3).

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0B-09.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
