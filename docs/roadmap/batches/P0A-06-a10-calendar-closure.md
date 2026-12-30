# Batch P0A-06 — A-10: kalender ekonomi

| Field | Nilai |
|---|---|
| ID | P0A-06 |
| Status | Selesai |
| Task | A-10 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/domain/src/economic_calendar.rs, crates/domain/src/lib.rs, config/economic_calendar.official_v0_1.toml, config/economic_event_policy.v0_1.toml, docs/reports/P0A-06.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-06-a10-calendar-closure |
| Laporan | docs/reports/P0A-06.md |

> **Status Siap (30 Des 2026, lead).** `WARM_UP` (`FR-EVENT-09`, `F-06`) dipindah ke P0B-09, karena durasinya menunggu pengukuran P0A-08 sedangkan kalender tidak.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: High: uji mutasi untuk logika baru.

**Rekonsiliasi 24 Des 2026:** batch ini tinggal memuat kalender ekonomi dan `WARM_UP`. `AUD-P0-RESEARCH-23`, `-24`, `F-27`, `F-42` (sisa), `P0A-03-F4`, dan kalender crypto pindah ke P0A-17; `AUD-P0-DATA-14` pindah ke P0A-12. Temuan yang ditutup di sini: `F-06` (Medium; `WARM_UP` ada di ARCHITECTURE 7.3 tetapi belum ada di kode). Sesuai FR-EVENT-09, durasinya diukur dulu dari rekaman P0A-08.

**Pemisahan (26 Des 2026, K-43):** A-13 metadata berita (P0A-09 lama, digabung ke sini 25 Des) pindah ke P1.1 sebagai [`P11-03`](P11-03-p1e1-news-metadata.md). Batch ini tidak lagi menunggu P0A-07, karena P0A-07 hanya dibutuhkan untuk berita.

## 1. MVP

- **Masalah / tujuan:** A-10 penutup (kalender ekonomi dan `WARM_UP`). Isi task dan acceptance ada di ROADMAP (A-10) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-17
- **Keputusan owner yang dibutuhkan:** tidak ada. Sumber: K-43. Blackout dan perilaku saat kalender gagal: K-58 butir 6. Tingkat dampak: keputusan lead di Bab 3, berlabel eksplorasi
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md).

## 2. Wajib dibaca

- PRD: FR-EVENT-01, FR-EVENT-07, FR-EVENT-08, FR-EVENT-09
- ARCHITECTURE: ARCHITECTURE Bab 7, Bab 10.4 (Market Clock)
- ROADMAP: A-10; milestone [`milestones/P0-A_DATA_FOUNDATION.md`](../milestones/P0-A_DATA_FOUNDATION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-43:** kalender resmi gratis AS, ECB, BoE, BoJ, SNB, BoC, RBA, dan RBNZ. P0 memakai jadwal rilis, bukan angka aktual atau forecast. Batas desain dan celah yang belum terjawab: [`dev-notes/2026-12-26-kalender-ekonomi-dan-berita.md`](../../dev-notes/2026-12-26-kalender-ekonomi-dan-berita.md).

- **K-58 butir 6:** blackout 30 menit sebelum dan sesudah; kalender gagal dimuat berarti **bot ditahan**. Order manual hanya diperingatkan (`FR-BOT-29`).
- **Keputusan lead (K-57), berlabel `exploratory`:**
  1. **Berkas berversi, bukan pengambilan otomatis.** Jadwal disimpan di `config/economic_calendar.official_v*.toml` dengan hash, seperti kalender venue (K-25). Jadwal berubah = versi baru; versi lama tetap ada. Tidak ada migrasi dan tidak ada jaringan di engine.
  2. **Dampak `high`:** keputusan suku bunga delapan bank sentral, serta CPI dan Employment Situation AS. **`medium`:** PPI, PDB, dan PCE AS, serta risalah rapat. Lainnya `low`. Hanya `high` yang mengunci; `medium` memperingatkan.
  3. **Relevansi:** event berlaku untuk instrumen bila mata uangnya adalah base atau quote instrumen itu. BTCUSD terkena event USD.
  4. **Jam tidak diketahui** (misalnya BoJ yang tidak mengumumkan jam pasti): event membawa jendela eksplisit, dan seluruh jendela itu ditambah 30 menit di kedua sisi terkunci. Tanpa jam dan tanpa jendela, berkas ditolak.

## 4. Pekerjaan

1. `crates/domain/src/economic_calendar.rs`: tipe event (id, judul, negara, mata uang, kategori, dampak, waktu UTC atau jendela, status `scheduled`/`rescheduled`/`cancelled`, URL sumber, waktu terbit sumber bila ada, waktu diambil), berkas kalender (versi, `recorded_at`, masa cakup per sumber dan **kategori**, daftar yang **tidak** tercakup), dan kebijakan (durasi blackout, dampak yang mengunci, **sumber wajib per mata uang dinyatakan per kategori** `policy_rate`/`cpi`/`employment_situation`) dari berkas terpisah. Host resmi per kategori: bank sentral untuk `policy_rate`; `bls.gov`, `census.gov`, `whitehouse.gov` untuk `cpi` dan `employment_situation`.
2. Loader TOML ketat: field asing, waktu tanpa zona, event ganda, event di luar masa cakup sumbernya (host dan kategori harus cocok), kategori cakupan yang tidak terdaftar untuk host-nya, atau sumber bukan host resmi yang terdaftar = ditolak. Loader juga menolak kalender yang memuat event untuk mata uang selain USD tanpa entri `[[uncovered]]` untuk mata uang itu (atau `*`). Kalender dengan sumber wajib yang belum tercakup tetap boleh dimuat. Hash isi disimpan.
3. Fungsi murni `assess_economic_blackout(versi[], kebijakan, mata uang instrumen, waktu keputusan)`:
   - Hanya versi dengan `recorded_at <= waktu keputusan` yang dipakai, lalu yang terbaru. Tidak ada versi = `Unavailable`, bukan "tidak ada event".
   - Mata uang hanya tercakup bila **setiap** kategori wajibnya mencakup seluruh jendela `[waktu - after, waktu + before]` (cakupan satu kategori boleh tersusun dari beberapa rentang bersambung). Satu kategori tidak ada = `NotCovered`; ada tetapi berakhir sebelum ujung jendela = `Expired`; alasannya menyebut kategori sumber dan mata uang. Mata uang tanpa daftar wajib = `NotCovered`.
   - Hasil: `Clear`, `Warning`, `Lockout`, `Unavailable`, `Expired`. `Lockout` selalu membawa event penyebab dan waktu berakhirnya.
   - Batas jendela inklusif di kedua ujung.
   - Celah cakupan (misalnya CPI selain AS) selalu ikut di hasil, juga saat `Clear`.
4. `config/economic_calendar.official_v0_1.toml`: jadwal 2027 dari sumber K-43. Data dikumpulkan sesi lain; pelaksana hanya memasukkan yang ada bukti sumbernya. Yang belum terbit ditulis tidak tercakup.

**Di luar scope:** pemanggilan dari Event Gate (`P0B-09`), `WARM_UP`, berita, angka aktual atau forecast, pengambilan otomatis. Sampai `P0B-09` selesai, hasilnya **"Modul saja"**.

**Tidak boleh disentuh:** `crates/risk-event/`, `apps/worker/src/`, `crates/domain/src/calendar.rs`.

## 5. Test dan uji mutasi

Batas waktu diuji 1 detik sebelum, tepat, dan 1 detik sesudah, untuk event berjam, event berjendela, dan pergantian DST New York, London, dan Sydney.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kalender hilang atau kedaluwarsa dianggap `Clear` | test gagal tertutup |
| M2 | Versi yang direkam sesudah waktu keputusan dipakai | test point-in-time |
| M3 | Batas jendela eksklusif | test batas |
| M4 | Event EUR mengunci USDJPY | test relevansi |
| M5 | Event `cancelled` tetap mengunci, atau jadwal lama tetap dipakai sesudah digeser | test perubahan jadwal |
| M6 | Celah cakupan disembunyikan saat `Clear` | test cakupan |
| M7 | Event `medium` mengunci | test dampak |
| M8 | Host sumber tidak resmi diterima | test loader |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | PASS |
| B — Design | Batas crate, ADR terkait, kontrak data | PASS |
| C — PoC | Jadwal asli satu bank sentral dan BLS dimuat; jam UTC cocok dengan pengumuman resminya | PASS (76 tanggal dan 60 jam dihitung ulang auditor; BLS satu sumber) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | PASS |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | PASS (CI 4/4 PR #169) |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS ([audit](../../reports/P0A-06-audit.md)) |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0A-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
