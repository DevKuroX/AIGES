# Batch P0B-03 — B-04b risiko gabungan, stres agregat, rugi harian, kalibrasi G

| Field | Nilai |
|---|---|
| ID | P0B-03 |
| Status | Review |
| Task | B-04 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/risk-event/, crates/domain/src/config.rs, config/master_rules.tier1_exploratory_v0_2.toml, config/gap_profile.exness_fx_h1_v0_1.toml, apps/worker/src/bin/aiges-gapcal.rs, docs/reports/P0B-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-03, P0A-04 |
| Branch | feat/p0b-03-b04b-risk-aggregate |
| Laporan | docs/reports/P0B-03.md |

Prioritas: P0-B inti risk engine · Kesulitan: Tinggi · Model kelas A

Aturan kerja umum: [`README.md`](README.md) Bab 5. Critical: satu task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge ([`../AUDIT.md`](../AUDIT.md)).

## 1. MVP

- **Masalah:** B-04a (PR #58) menilai satu proposal. Yang belum ada:
  - risiko gabungan posisi terbuka + proposal baru (FR-RISK-16);
  - stres agregat portfolio dan perlakuan profil gap (FR-RISK-19);
  - circuit breaker rugi harian (FR-RISK-04);
  - profil gap nyata (sekarang hanya `gap_profile.synthetic_test_v0_1.toml`).
- **Tujuan terukur:** acceptance FR-RISK-04/16/19 terbukti dengan test hitung manual, plus profil gap forex berversi yang dikalibrasi dari histori H1 Exness milik sendiri.
- **Deliverable:**
  - fungsi murni agregat di `crates/risk-event/` (tanpa I/O, tanpa jam sistem);
  - `config/master_rules.tier1_exploratory_v0_2.toml` (menambah batas harian/hard/soft dan budget stres; status `exploratory_assumption_od03_open`);
  - `config/gap_profile.exness_fx_h1_v0_1.toml` hasil kalibrasi;
  - bin `aiges-gapcal` (kalibrasi read-only dari DB A-06);
  - laporan.
- **Dependensi:** B-04a (merge #58), A-06 (data H1 7 major), A-10 (kalender sesi untuk G bersyarat).
- **Yang tidak boleh berubah:** hasil B-04a untuk proposal tunggal (regresi), migrasi, jalur order (tidak ada).
- **Di luar scope:**
  - eksekusi pengurangan posisi (P2);
  - field final Asset/Account dan Bot Rules (P1, OD-23e);
  - bukti protective order per provider (P2, OD-23f);
  - batas hari 17:00 New York (butuh zona waktu ber-DST, F-27);
  - profil gap crypto dan saham (menyusul setelah A-07/A-08).

## 2. Wajib dibaca

- PRD Bab 8.5, `FR-RISK-04`, `FR-RISK-12`, `FR-RISK-16`, `FR-RISK-18`, `FR-RISK-19`, `OD-03`, `OD-22`, `OD-23`
- ROADMAP Bab 3.5 (keputusan owner 21 Des 2026), B-04
- ARCHITECTURE Bab 10, ADR-031, ADR-032
- Kode: `crates/risk-event/src/tier1.rs`, `crates/domain/src/config.rs`, `config/master_rules.tier1_exploratory_v0_1.toml`, `config/gap_profile.synthetic_test_v0_1.toml`, `crates/domain/src/calendar.rs`
- Laporan: `docs/reports/legacy/2026-12-21-b04a-risk-tier1.md`; temuan F-73 (swap belum di stres), F-75 (profil sintetis bisa dimuat di jalur produksi)

## 3. Keputusan owner yang berlaku (21 Des 2026, ROADMAP 3.5)

**OD-22**
- **22a.** Ketidakpastian swap **masuk `stressed_risk`** sebagai band: estimasi swap per malam × jumlah malam yang mungkin dilewati × (1 + band). Band dibaca dari config. Swap historis tidak tersedia (F-11), jadi estimasi diberi label.
- **22b.** Profil gap tidak ada atau kedaluwarsa: proposal baru → `REJECT`; posisi terbuka → `HALT` (blokir entry baru di akun itu, tanpa menutup posisi).
- **22c.** Dua profil berlaku bersamaan → pakai **G terbesar**, jangan dijumlah.
- **22d.** **G bersyarat:** G "lintas penutupan" (akhir pekan/libur) hanya dipakai bila posisi bisa melewati penutupan pasar menurut kalender sebelum horizon maksimal posisi. Selain itu pakai G "intra-sesi".
- **22e.** Kalibrasi dari H1 Exness milik sendiri (A-06, sejak 2019):
  - gap = |open bar pertama setelah jeda − close bar terakhir sebelum jeda| dalam point;
  - dua kelompok terpisah: lintas penutupan (akhir pekan/libur) dan intra-sesi (antar-bar berurutan);
  - G = kuantil 99%, minimal 100 observasi per kelompok per instrumen; kurang dari itu → profil tidak tersedia (fail-closed);
  - profil berversi + hash, mencatat periode, jumlah observasi, versi data;
  - G bukan jaminan kerugian maksimum.

**OD-23**
- **23a.** Batas hari trading forex = **00:00 UTC**. Crypto 24/7 = **00:00 UTC**. Batas 17:00 New York dicatat sebagai opsi nanti.
- **23b.** Hard stop: **blokir semua entry baru** di akun itu sampai batas hari berikutnya. Posisi terbuka tetap berjalan dengan SL masing-masing. Pengurangan posisi diputuskan di P2. Soft stop: blokir entry baru juga, tapi bisa dibuka ulang oleh owner.
- **23c.** Posisi dengan SL hilang/belum terkonfirmasi: forward exposure = **notional penuh × faktor stres**, dan akun itu **menolak entry baru** (fail-closed).
- **23d.** Cluster awal: forex per **mata uang** (pair masuk cluster base dan cluster quote-nya); crypto **satu cluster**. Batas per cluster dibaca dari config.
- **23e/23f.** Ditunda ke P1/P2 (lihat §1 di luar scope).

Semua angka batas (persen harian, soft/hard, budget stres, band swap, batas cluster) dibaca dari `master_rules.tier1_exploratory_v0_2.toml` dengan status `exploratory_assumption_od03_open`. **Tidak ada angka di kode.**

## 4. Pekerjaan

1. **Kalibrasi G (`aiges-gapcal`):** baca DB A-06 read-only (path data dir sebagai argumen), hitung profil sesuai 22e, tulis `config/gap_profile.exness_fx_h1_v0_1.toml` + hash. Laporkan per instrumen: jumlah observasi, kuantil 50/95/99%, dan maksimum per kelompok.
2. **Loader profil gap:**
   - pilih profil per instrumen dan kondisi (22c, 22d);
   - kedaluwarsa → tidak tersedia;
   - **profil berstatus `synthetic_test_only` ditolak di jalur non-test** (menutup F-75): fungsi produksi menerima argumen mode, dan mode test hanya bisa dipakai dari kode `#[cfg(test)]`.
3. **Forward exposure posisi terbuka** dari harga **sekarang** ke SL (bukan dari entry), ditambah biaya keluar. SL hilang → 23c.
4. **Risiko gabungan (FR-RISK-16):** terima proposal hanya bila `Σ forward exposure + planned_risk baru ≤ batas hard − current loss`. Floating loss tidak dihitung dua kali.
5. **Stres agregat (FR-RISK-19):** Σ stressed exposure posisi terbuka + stressed proposal ≤ budget stres portfolio. Lot dipotong atau `REJECT`. Swap masuk stres (22a). Profil hilang → 22b.
6. **Rugi harian (FR-RISK-04):**
   - `Equity_start(batas hari) − Equity_now` (equity termasuk floating);
   - status `normal` / `soft_stop` / `hard_stop` (23b);
   - batas hari 00:00 UTC (23a), dengan test lintas tengah malam.
7. **Cluster (23d):** exposure per cluster ≤ batas config. Cluster ditampilkan di hasil keputusan.
8. **Integrasi:** keputusan akhir menggabungkan B-04a + langkah 3–7 dalam satu hasil terstruktur, dengan semua alasan dan versi/hash config. Regresi B-04a tetap identik.

## 5. Test dan uji mutasi

Test wajib (angka dihitung manual di laporan):
- dua posisi terbuka berfloating loss + proposal baru (tidak hitung ganda);
- kapasitas habis → REJECT;
- dua instrumen dengan SL sama dan G berbeda → lot berbeda;
- posisi menginap lewat akhir pekan memakai G lintas penutupan, intra-sesi tidak;
- profil kedaluwarsa → REJECT/HALT;
- profil sintetis di jalur produksi → error;
- soft/hard stop lintas 00:00 UTC;
- SL hilang → akun menolak entry baru;
- dua pair satu cluster USD melewati batas cluster → REDUCE/REJECT;
- swap menambah stressed risk posisi menginap;
- kalibrasi pada data sintetis dengan kuantil yang diketahui.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Forward exposure dihitung dari entry, bukan harga sekarang | Test floating loss tanpa hitung ganda |
| M2 | `current loss` tidak dikurangkan dari batas hard | Test kapasitas habis |
| M3 | Dua profil dijumlah / G terkecil dipakai | Test 22c |
| M4 | G lintas penutupan dipakai selalu / tidak pernah | Test 22d |
| M5 | Profil kedaluwarsa dianggap berlaku | Test fail-closed |
| M6 | Profil `synthetic_test_only` diterima jalur produksi | Test F-75 |
| M7 | Batas hari memakai jam lokal / tidak reset di 00:00 UTC | Test lintas tengah malam |
| M8 | SL hilang dianggap exposure 0 | Test 23c |
| M9 | Pair hanya masuk cluster base, tidak quote | Test cluster USD |
| M10 | Swap tidak masuk stres | Test 22a |
| M11 | Kalibrasi menerima < 100 observasi | Test kalibrasi |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-RISK-04/16/19 dan setiap butir §3 dipetakan ke test | PASS (tabel hitung manual §6.1 laporan; 22 test baru) |
| B — Design | Fungsi murni; ADR-031 (desimal, tanpa `f64` di jalur uang), ADR-032 (config berversi); batas crate | PASS (0 `f64`; config ber-hash; `tier1.rs` perilaku tidak berubah) |
| C — PoC | Kalibrasi G pada data A-06 nyata: angka per instrumen masuk akal (G akhir pekan > intra-sesi) | PASS (7 major; 48.200 bar berpasangan; cross p99 > intra p99 7/7; `profile_sha256=4dbdaa6b…`) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, M1–M11 tertangkap saat runtime | PASS (279→301 passed, 1 ignored; M1–M11 11/11 KILLED RC=101) |
| E — System | Regresi B-04a, BEI, sintetis, SAKSI suite Python, forecast B-09 | PASS (workspace 301 passed/1 ignored + CI 4/4 — lihat laporan) |
| F — Evidence | Tabel hitung manual; profil gap ber-hash tanpa data mentah; `roadmap-status` dan `secret-scan` lulus | PASS (`ROADMAP_STATUS_OK`; `secret-scan` 0 temuan) |

## 7. Selesai bila

- Semua gate PASS dan M1–M11 tertangkap.
- B-04 di STATUS dan ROADMAP menjadi `Selesai`, dengan catatan bahwa angka OD-03 masih asumsi eksplorasi dan bagian 23e/23f ditunda ke P1/P2.
- F-73 dan F-75 tertutup (catat di laporan).
