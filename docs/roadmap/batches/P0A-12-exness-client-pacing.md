# Batch P0A-12 — Exness: jeda klien, 401/1001, dan kalender venue

| Field | Nilai |
|---|---|
| ID | P0A-12 |
| Status | Selesai |
| Task | A-07, A-10 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/client.rs, crates/data/src/providers/exness/rate_limiter.rs, crates/data/src/recorder.rs, apps/worker/examples/exness_condition_probe.rs, apps/worker/tests/recorder_loop.rs, apps/worker/tests/exness_venue_calendar.rs, docs/reports/P0A-12.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-11, P0B-12, P0B-13, P0A-11, P0A-13, P0B-10 |
| Branch | fix/p0a-12-exness-client-pacing |
| Laporan | docs/reports/P0A-12.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

**Selesai dengan catatan (K-34, 26 Des 2026).** Gate C tetap `INCONCLUSIVE`; owner menerimanya. `P0A-03-F2` dan `P0A-04-F2` tetap terbuka.

**Jangan tertukar:** batch P0A-12 mengerjakan task A-07 dan A-10. Task A-12 (audit secret, `Selesai`) adalah pekerjaan lain; statusnya bukan bukti batch ini.

**Gabungan (25 Des 2026):** memuat P0A-12 lama (klien, A-07) dan P0A-15 (kalender venue, A-10). Dua bagian itu tidak berbagi file. Commit dipisah per bagian: A klien, B kalender venue, C test recorder.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor; me-merge PR sendiri sesuai README Bab 4.1.
- **Tujuan:** Penyebab 401/1001 yang mematikan job terbukti dan diperbaiki sejauh aturan yang berlaku, dan permintaan beruntun tidak memicu HTTP 429. Hari libur forex menghasilkan `LOCKOUT`, bukan `WARNING`, untuk listing Exness.
- **Masalah:** Satu job `ETHUSD` gagal permanen pada 401 kode 1001 dengan selisih jam −974 ms dan laporan `auth_1001_retries=0`. Terpisah dari itu, run tanpa jeda memicu 61 dan 62 kali 429, sedangkan run dengan jeda 0. Pembatas di kode belum punya jeda antar permintaan. Listing memakai venue `EXNESS_OTC` (`adapter.rs:38`), kalender memakai `EXNESS:<simbol>` (`recorder.rs:36`); kalender tidak ditemukan, jadi 25 Des hanya `WARNING`.
- **Temuan yang ditutup:** `P0A-03-F2` (Medium), `P0A-04-F2` (Medium), `F-33` (Low), `AUD-P0-WORKER-36` (Medium, hanya test), `AUD-P0-DATA-14` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-12.md`.
- **Dependensi:** A-06 (`Selesai`). Bagian B wajib selesai sebelum B-05 dan B-02.
- **Prasyarat owner:** Untuk Gate C: izin menjalankan uji ke Exness, dan kredensial demo di mesin yang dipakai (default VPS, K-33). Coding tidak menunggu ini.
- **Di luar scope:** Endpoint selain GET, adapter dan registrasi instrumen, perubahan headroom 0,75, saham (`P0A-04-F1`). Pemakaian kalender di jalur riset Exness (B-02, B-05), kalender ekonomi (OD-06), perubahan `listing_id`.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Ada test yang gagal sebelum fix dan mereproduksi kegagalan `P0A-03-F2`. Bila tidak bisa direproduksi, `P0A-03-F2` tetap terbuka dan verdict bagian itu `INCONCLUSIVE`.
  2. Dengan jam tiruan, tidak ada dua permintaan lebih rapat dari jeda minimum, termasuk permintaan pertama sesudah diam.
  3. 401/1001 yang dikenali di-retry satu kali dengan tanda tangan baru; yang kedua gagal dengan jumlah retry dan selisih jam di pesannya. 401 kode lain gagal pada percobaan pertama.
  4. `F-33` ditautkan ke `P0A-03-F2` hanya bila buktinya sama.
  5. Kedua test kalender di `recorder_loop.rs` menunggu kalender instrumennya sendiri, dan M5 serta M6 terbukti.
  6. 25 Des EURUSD: Market Clock `HOLIDAY`/tutup dari kalender, bukan `deferred_no_provider`. Hari kerja biasa tetap `OPEN` pada jam buka. BTCUSD tidak ikut libur forex.
  7. `listing_id` dan digest tidak berubah.

## 2. Wajib dibaca

`docs/reports/P0A-03.md` (F2), `docs/reports/P0A-04.md` (F2 dan butir 8); ARCHITECTURE Bab 7.7; dokumen resmi Exness untuk kode 1001. Bagian B: PRD FR-EVENT-01, 02, 07; ARCHITECTURE 7.1, 10.4; `docs/reports/phase-audit/P0/98-audit-ulang.md`

## 3. Keputusan owner yang berlaku

Keputusan owner 2.2: jam lokal tidak dikoreksi otomatis. Aturan `F-46`: 401 di-retry satu kali, hanya untuk kode 1001. Keduanya tetap berlaku di batch ini.

## 4. Pekerjaan

### Bagian A dan C — klien dan test recorder

1. **Reproduksi dulu.** Penyebab `auth_1001_retries=0` belum diketahui. Uji minimal dua dugaan dengan server tiruan: (a) `code` datang sebagai teks atau bersarang sehingga `is_auth_1001_timestamp_error` tidak mengenalinya; (b) dua 401 berturut-turut karena retry hanya menunggu 10 ms dengan jam yang sama, dan hitungannya hilang saat job gagal. Tulis mana yang terbukti.
2. Perbaiki sesuai penyebab yang terbukti, di dalam aturan Bab 3. Bila perbaikannya butuh menggeser timestamp tanda tangan, menambah jumlah retry, atau mengubah klasifikasi kegagalan job di `runner.rs`: **berhenti di situ**, tulis buktinya di laporan, dan minta keputusan owner. Bagian jeda permintaan tetap diselesaikan.
3. 401 dengan kode lain tetap gagal langsung. Retry tetap terbatas.
4. Pembatas: jeda minimum per operasi dan global = `window / effective_limit`, dihitung dari batas yang dikembalikan `GET /limits`. Dua test di `rate_limiter.rs` (`headroom_caps_effective_limit_at_75_percent_and_blocks_excess` dan `global_account_rate_applies_across_operations`) meminta tiga slot pada saat yang sama, jadi waktunya boleh disesuaikan. Keduanya tetap harus membuktikan batas per jendela dan batas global bersama.
5. Alat PoC `apps/worker/examples/exness_condition_probe.rs`: hanya GET, memakai `ExnessBlockingClient` produksi dan `aiges_worker::exness_credentials`, memastikan akunnya demo sebelum permintaan lain, berhenti pada 429 kelima, dan tidak mencetak nomor akun. PoC di Bab 5 memakai alat ini, bukan crate PoC lama yang pembatasnya sudah berjeda.
6. Pesan kegagalan membawa jumlah retry dan 429, supaya hitungan tidak hilang.
7. **Test kalender recorder (`AUD-P0-WORKER-36`, commit terpisah, tanpa mengubah recorder).** Dua test di `apps/worker/tests/recorder_loop.rs` menunggu jumlah **semua** kalender di DB, padahal migrasi 0002 sudah mengisi satu kalender IDX. Ganti syarat tunggunya, jangan asersinya:
   - `holidays_stay_closed_for_majors_and_crosses_after_the_daily_refresh`: tunggu sampai EURUSD **dan** EURGBP masing-masing punya minimal 2 kalender, dihitung per `venue_id` (`exness_instrument_venue_id`);
   - `daily_calendar_refresh_keeps_reading_ticks_and_retries_failures`: tunggu sampai BTCUSD punya minimal 2 kalender, dihitung dengan cara yang sama.

   Menambah `sleep` atau menaikkan angka 4 menjadi 5 bukan perbaikan.
8. **Bukti jalur asli** ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9): angka job backfill dijaga `apps/worker/tests/a06_exness_backfill.rs` (dijalankan, tidak diubah). Jalur kliennya dibuktikan test server tiruan di `client.rs` dan Gate C.

### Bagian B — kalender venue

1. Tulis dulu test yang gagal: EURUSD pada 25 Des dengan kalender tersimpan → Market Clock lewat venue dari listing.
2. Satu fungsi publik di crate data yang memberi venue kalender untuk sebuah listing Exness. `listing_id` dan `EXNESS_VENUE_ID` **tidak** diubah, supaya identitas dan digest data tetap.
3. Listing provider lain tetap memakai venue-nya sendiri. Simbol kosong atau tak dikenal → error, bukan tebakan.
4. Test integrasi memanggil fungsi itu, Market Clock, lalu `evaluate_event_gate` sebagai fungsi murni.
5. Fungsi ini belum dipanggil job mana pun; penyambungannya di P0B-09. Tulis itu di laporan.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya, hanya bagian A. Hipotesis: jeda menghilangkan 429 pada beban yang dulu memicunya. Prosedur: di satu mesin yang sama (default VPS), minimal 337 permintaan `getInstrumentCondition` berurutan, yaitu beban yang memicu 429 di P0A-04. Permintaan candle tidak membuktikan apa-apa karena batasnya sudah satu per detik. Jalankan sebelum dan sesudah fix, hentikan run pertama pada 429 kelima, dan catat jumlah 429 dan 401. Bila Exness tidak terjangkau, Gate C `BLOCKED`.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Hapus jeda per operasi | test jeda operasi |
| M2 | Hapus jeda global | test jeda global |
| M3 | Retry semua 401 | test 401 kode lain |
| M4 | Jumlah retry tidak ditulis di pesan kegagalan | test pesan |
| M5 | Refresh harian di `recorder_runner.rs` tidak menyimpan kalender (sementara, tidak di-commit) | kedua test kalender. Sebelum perbaikan, test BTCUSD tetap hijau |
| M7 | Kembalikan `EXNESS_OTC` untuk kalender | test 25 Des |
| M8 | Simbol tidak dinormalkan huruf besar | test huruf kecil |
| M9 | BTCUSD dipetakan ke kalender forex | test BTCUSD |

**M6, kebalikan mutasi:** tambahkan jeda 300 ms sebelum tiap kalender disimpan saat refresh harian (sementara, tidak di-commit). Sebelum perbaikan, test EURUSD/EURGBP gagal dengan `left: 1 right: 2`; sesudahnya lulus.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | PASS |
| B — Design | Batas crate dan ADR terkait dipatuhi | PASS |
| C — PoC | PoC di Bab 5 | INCONCLUSIVE |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | PASS |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | PASS |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-12.md`.
