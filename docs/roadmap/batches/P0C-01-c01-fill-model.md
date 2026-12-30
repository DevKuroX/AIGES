# Batch P0C-01 — C-01 fill bid/ask, latency, jenis order, event exit, timeout

| Field | Nilai |
|---|---|
| ID | P0C-01 |
| Status | Selesai |
| Task | C-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/saksi-stats/, tests/saksi_reference/, docs/reports/P0C-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak (kolom uang ledger lama rupiah pindah ke P0C-03) |
| Paralel dengan | — |
| Branch | feat/p0c-01-c01-fill-model |
| Laporan | docs/reports/P0C-01.md |

> **Status Siap (30 Des 2026, lead).** Dikerjakan dua sesi berbeda dalam dua PR: (A) evaluator referensi Python, (B) modul Rust. Penulis (B) tidak membaca kode atau expected result (A) sebelum implementasinya di-commit, supaya kecocokannya menjadi bukti.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Rekonsiliasi 24 Des 2026:** dua cacat di evaluator referensi menunggu keputusan owner O-13 (`AUD-P0-SAKSI-14`). Kalibrasi gap (`AUD-P0-DATA-13`, `AUD-P0-RESEARCH-17`, `P0B-03-A6`) pindah ke P0B-14. Versi harga simulasi (`AUD-P0-STORAGE-24`) dan pemuatan bar per tanggal (`AUD-P0-STORAGE-27`) pindah ke P0C-09.

## 1. MVP

- **Masalah / tujuan:** C-01 fill bid/ask, latency, jenis order, event exit, timeout. Isi task dan acceptance ada di ROADMAP (C-01) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** A-06, B-04, B-10, C-07 (suite v1 terkunci sudah ada), P0C-09 (semula M-P0-B; K-16). Laporan expectancy atas sinyal nyata tetap menunggu B-02
- **Catatan audit PR #70 (`P0B-03-A6`):** `gap_profile.exness_fx_h1_v0_1` baru berlaku sejak 21 Des 2026 dan dikalibrasi dari seluruh histori 2019–2026. Untuk simulasi historis profil itu tidak tersedia (REJECT), dan memakainya mundur berarti look-ahead. Kalibrasi point-in-time dikerjakan di P0B-14; batch ini tidak memakai profil itu untuk periode sebelum berlakunya.
- **Keputusan owner yang dibutuhkan:** tidak ada. O-13 dan ambang ambigu/unfilled sudah diputuskan (K-58); batas sensitivitas OD-15 dipakai P0C-04
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: SAKSI-C01..C09, SAKSI-C11, SAKSI-C15, G-12
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-01; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-51 (28 Des 2026):** implementasikan `waktu_penilaian_akun + latency` (`SAKSI-C01`), expiry dan pembatalan inklusif `waktu_LOCKOUT + latency` (`T2`, `SAKSI-C02`, `C09`, `C11`) dengan status `CANCELLED` terpisah dari expired serta pembatalan belum terkonfirmasi, prioritas event exit atas timeout (`A13`), `quote_fallback` (`A11`, `T1`), dan kohor Primary Signal Quality dengan waktu penilaian = waktu sinyal (`FR-SAKSI-05`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #1, #4, #8–#11, #13, #15–#19.
- **K-58 butir 1 (O-13):** pada data bar tanpa tick, SL yang tersentuh ditandai `ambiguous` **hanya** bila TP atau event exit yang sudah berlaku tersentuh di bar yang sama. Harga keluar tetap `min(SL, open) − slippage` (short dibalik), waktu keluar close bar.
- **Keputusan lead atas bawaan P0B-04 (K-52; wewenang K-57), tidak mengubah PRD:**
  - `P0B-04-A15`: konfigurasi run dengan `latency_ms <= 0` **ditolak**. Fungsi inti tetap memakai batas inklusif `SAKSI-C01`, sehingga kasus 4 di Bab 10 spesifikasi EWMAC bisa diuji.
  - `P0B-04-A14` bagian SL: SL, TP, event exit, dan timeout posisi yang baru terisi diperiksa mulai quote **berikutnya** (sama dengan suite v1).
  - `P0B-04-A16` (a): order yang lewat expiry berstatus expired, walau pembatalan baru berlaku sesudahnya.

## 4. Pekerjaan

### 4.1 PR A: evaluator referensi (`tests/saksi_reference/`, Python saja)

1. O-13 sesuai K-58, dan `AUD-P0-SAKSI-14`: `spread_cost_entry` dalam mata uang akun, dihitung dari quote yang benar-benar mengisi (`t` **dan** `seq`).
2. Aturan K-51 yang belum ada: `account_eval_t`, batas `account_eval_t + latency > expiry` = order tidak dibuat, `LOCKOUT` pada waktu sinyal/penilaian/aktivasi, pembatalan inklusif pada `waktu_LOCKOUT + latency`, `CANCELLED` terpisah dari expired, pembatalan yang belum terkonfirmasi (fill tetap dicatat), dan prioritas event exit atas timeout.
3. Skenario baru `K-xx` untuk kasus Bab 10 spesifikasi EWMAC #1, #2, #4, #8–#11, #13, #19, masing-masing long dan short bila arahnya berpengaruh. Skenario short juga ditambahkan untuk SL, TP, gap, dan bar-only, karena suite v1 seluruhnya long.
4. Expected result v1 tidak boleh berubah selain `ambiguous` dan `spread_cost_entry` yang dijelaskan satu per satu di laporan.

### 4.2 PR B: modul fill Rust (`crates/saksi-stats/src/fill/`)

1. Fungsi murni: masukan instrumen, sinyal, parameter berversi, quote, bar, interval tidak dapat diperdagangkan, event exit, dan jadwal `LOCKOUT`; keluaran hasil bertipe. Tanpa SQLite, jaringan, jam sistem, atau `f64` untuk harga dan uang.
2. Semantik persis `SAKSI-C01`..`C09`, `C11`, `C15`, dan Bab 3 di atas. Setiap hasil membawa versi simulator dan versi parameter.
3. `simulate_single_candidate` lama (IDX) **tidak diubah**; ia tetap test regresi (K-13).
4. Test kecocokan membaca `tests/saksi_reference/fixtures/` dan `expected/` langsung dan membandingkan **semua** field. Skenario yang tidak didukung menggagalkan test, tidak dilewati.
5. Laporan proporsi: jumlah expired, dibatalkan, ambigu, dan tidak lengkap dihitung terpisah; ambang 10% (K-58 butir 2) memberi `INCONCLUSIVE`, dan tepat 10% belum melewati ambang.

### 4.3 Kontrak fixture v1.2 (berlaku untuk A dan B)

Masukan tambahan, semuanya opsional; tanpa field ini perilaku sama dengan v1:

| Field | Arti |
|---|---|
| `signal.account_eval_t` | Waktu penilaian akun (ISO UTC). Bawaan `t0`. Lebih kecil dari `t0` = fixture salah |
| `lockouts` | Daftar `[mulai, selesai)` ISO UTC, sudah urut |
| `cancel_confirmed` | Bawaan `true`. `false` = broker belum mengonfirmasi pembatalan |

Order tidak dibuat, diperiksa berurutan: `LOCKOUT` aktif pada `t0` → `NOT_CREATED_LOCKOUT`; aktif pada `account_eval_t` → `NOT_CREATED_LOCKOUT`; `account_eval_t + latency > expiry` → `NOT_CREATED_EXPIRED`; aktif atau mulai di antara `account_eval_t` dan waktu aktif (inklusif) → `NOT_CREATED_LOCKOUT`. `LOCKOUT` yang mulai dan selesai sebelum `account_eval_t` tidak berpengaruh.

`LOCKOUT` pertama yang mulai sesudah order aktif membatalkannya pada `cancel_t = mulai + latency`:

- Quote dengan `t < cancel_t` masih bisa mengisi. `t >= cancel_t` tidak bisa bila terkonfirmasi: status `CANCELLED`, keluaran memuat `cancel_t`.
- `cancel_t > expiry` → `EXPIRED_UNFILLED`. `cancel_t == expiry` → `CANCELLED`.
- `cancel_confirmed = false`: order tetap bisa terisi sampai expiry dan diproses sebagai posisi biasa; bila tidak terisi, status `CANCEL_UNCONFIRMED`.
- Posisi yang sudah terisi tidak terpengaruh `LOCKOUT`.

`R_at_fill` (diagnostik) kosong (ditulis `null` di JSON, sama seperti `exit_t` dan `zone_flag`) bila `planned_risk_at_fill <= 0`, misalnya saat harga melompati SL sebelum order terisi. Kecocokan A dan B membandingkan semua field kecuali teks bebas `notes`.

**Keputusan lead (audit PR #161, wewenang K-57; `P0C-01-B-A1`..`A4`):**

1. Bar sesudah fill dipakai bila `close_t > waktu tick terakhir`. Bila bar itu mulai sebelum order terisi, sentuhannya bisa terjadi sebelum posisi ada: SL tetap dihitung dengan `ambiguous = true`; TP tidak dihitung dan hasilnya `INCOMPLETE`. Asumsi jalur tidak boleh menguntungkan hasil (`SAKSI-C03`).
2. TP dan event exit atau timeout yang sudah berlaku di bar yang sama, tanpa SL: `INCOMPLETE`. SL tetap menang (K-58 butir 1).
3. Event exit milik sinyal yang sama berlaku untuk posisi yang terisi sesudah event terbit, pada quote pertama sesudah pengisian dengan `t >= event + latency`. Tanpa posisi sama sekali: `not_applicable_no_position`.
4. Rollover dihitung bila `buka < r <= tutup`.
5. `cancel_t` hanya untuk `CANCELLED`; event yang belum tereksekusi berlabel `pending`; `stale_mark` = harga terakhir sebelum penutupan terakhir.
6. Tetap: tanpa nol negatif; risiko sizing dikonversi pada `account_eval_t`; tanpa kurs = `INCOMPLETE`; `zone_flag` kosong untuk pengisian di harga limit; event atau timeout di bar tanpa quote = `INCOMPLETE`. Evaluator A menyusul di P0C-04.

**Di luar scope:** portfolio (`P0C-02`), penulisan ledger dan migrasi (`P0C-03`), sweep sensitivitas (`P0C-04`), pemanggilan dari job. Sampai `P0C-02` dan `P0C-03` selesai, hasil batch ini ditulis **"Modul saja"** di STATUS.

**Tidak boleh disentuh:** `crates/risk-event/`, `crates/research/`, `apps/worker/src/ewmac_job.rs` (beku selama forward, K-57).

## 5. PoC, test, dan uji mutasi

**PoC (PR B, sebelum sisanya):** E-01, E-06, E-11, dan Q-01 lulus dengan semua field sama. Hipotesis: representasi titik bilangan bulat dan `Decimal` di Rust memberi angka identik dengan Python, termasuk pembulatan `R` empat desimal dan konversi mata uang.

| # | Mutasi (PR B) | Harus ditangkap oleh |
|---|---|---|
| M1 | Limit terisi saat harga hanya menyentuh, bukan menembus satu tick | suite fill |
| M2 | Latency eksklusif (`>` menggantikan `>=`) | E-22 |
| M3 | TP diperiksa sebelum SL pada bar yang sama | E-08 |
| M4 | Gap melewati SL keluar tepat di harga SL | E-06 |
| M5 | Sisi bid/ask short tertukar | skenario short |
| M6 | Timeout didahulukan dari event exit | kasus #19 |
| M7 | Pembatalan eksklusif pada `waktu_LOCKOUT + latency` | kasus #9 |
| M8 | Pembatalan belum terkonfirmasi dilaporkan `CANCELLED` | kasus #13 |
| M9 | Swap atau komisi dinolkan | E-16 |
| M10 | `R` dibagi risiko saat fill, bukan `planned_risk` | E-05 |
| M11 | Konversi memakai quote sesudah waktu valuasi | test konversi |
| M12 | Bar-only SL selalu ambigu | O-13 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0C-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
