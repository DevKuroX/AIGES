# Batch P21-05 — P2-E1 penilaian order manual (peringatan dan penolakan)

| Field | Nilai |
|---|---|
| ID | P21-05 |
| Status | Selesai |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.lock, crates/risk-event/, docs/roadmap/batches/P21-05-manual-order-assessment.md, docs/reports/P21-05.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p21-05-manual-order-assessment |
| Laporan | docs/reports/P21-05.md |

Prioritas: P2 jalur eksekusi · Kesulitan: Tinggi · Model kelas A: ditentukan owner

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

> **Status Review.** PR terbuka; merge oleh lead sesudah audit independen (Critical). Batch ini tidak mengubah `config/`, tidak menyentuh `crates/execution`, `crates/data`, `crates/storage`, `apps/worker/src/main.rs`, atau file milik P15-01. P21-05-FIX (commit `80ea2ff`) menutup temuan audit `P21-05-A1` s.d. `-A4` dan temuan sendiri `-A5`; lihat `docs/reports/bug_finding.md` dan `docs/reports/P21-05.md` Bab 3b.

## 1. MVP

- **Peran:** Rust engineer Risk Engine (fungsi murni, deterministik, `Decimal`).
- **Masalah / tujuan:** order manual memakai ukuran yang ditentukan pengguna. Pelanggaran batas risiko harus menjadi peringatan yang lengkap dan terbaca (`FR-BOT-29` a, K-21), sedangkan keadaan tidak aman menolak pembukaan/penambahan posisi (`FR-BOT-29` b) tanpa menghalangi menutup, mengecilkan, atau mengetatkan SL (`FR-BOT-29` c).
- **Deliverable:** modul `crates/risk-event/src/manual_order.rs` berisi tipe tiket (buka, tambah, tutup penuh/sebagian, ubah SL), tipe keadaan akun/posisi/kutipan, kondisi (b) tiga keadaan, fungsi murni `assess_manual_order`, dua hash SHA-256 kanonis (`verdict_hash_sha256`, `warnings_hash_sha256`), dan test untuk seluruh kriteria terima.
- **Kriteria terima:** delapan kriteria pada prompt P21-05 dan `FR-BOT-29`; setiap batas (a) diuji sendiri, batas tidak bisa dihitung muncul eksplisit, setiap kondisi (b) menolak buka dan tambah untuk `Unhealthy` dan `Unknown`, matriks (c), klasifikasi SL long/short, hitungan tangan rugi SL untuk EURUSD/USDJPY/USDCHF, hash stabil/peka, dan hasil `evaluate_portfolio_risk` tidak berubah.
- **Dependensi:** tidak ada batch yang harus `Selesai` untuk modul murni ini. Hash keluaran dipakai oleh token P15-01 dan P21-02.
- **Prasyarat owner:** tidak ada. Aturan biaya dan risiko yang dipakai berstatus eksploratif (`exploratory_assumption_od03_open`) dan status itu dibawa di hasil.
- **Yang tidak boleh berubah:** hasil `evaluate_portfolio_risk`, rumus yang ada, `config/`, file milik sesi paralel, dan larangan data/order nyata.
- **Di luar scope:** jaringan, DB, API, UI, token, pengiriman order, pembacaan akun broker, kalender ekonomi baru, aturan/ambang baru, perubahan `config/`.

## 2. Wajib dibaca

- PRD: `FR-BOT-29` (utuh), `FR-RISK-04`, `FR-RISK-05`, `FR-RISK-19`, `FR-RISK-20`
- ARCHITECTURE: Bab 10 (Risk/Event), ADR-039
- ROADMAP: P2-E1
- Kode: `crates/risk-event/src/portfolio.rs`, `crates/risk-event/src/tier1.rs`, `crates/risk-event/src/lib.rs`, `config/master_rules.tier1_exploratory_v0_2.toml`, `config/cost_model.fx_exploratory_v0_1.toml`
- [`STATUS.md`](../STATUS.md) baris task P2-E1 dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-21: pelanggaran batas risiko oleh order manual hanya diperingatkan. K-23: kill switch menolak entry manual; menutup posisi tetap boleh, sedangkan melebarkan/menghapus SL ditolak saat kill switch aktif. `FR-BOT-29` (a)–(c) adalah requirement yang menang. Aturan dan biaya yang ada berstatus eksploratif dan tidak diubah.

## 4. Pekerjaan

- **Modul baru `crates/risk-event/src/manual_order.rs`:**
  - `ConditionState { Healthy, Unhealthy, Unknown }` dengan `Unknown` menghalangi (fail-closed); `OrderConditions` memuat sepuluh kondisi (b): kill switch, equity valid, exposure valid, harga segar, provider sehat, provider terhubung, rekonsiliasi, heartbeat bridge, lisensi entry, status order sebelumnya diketahui.
  - Tiket `Open`, `Add`, `CloseFull`, `ClosePartial`, `ChangeStopLoss`; keadaan `ManualAccountState`, `ManualPosition`, `ManualQuote`, `ManualMarketContext`, `EventContext`, `NearestEvent`.
  - `assess_manual_order` murni dan deterministik. Buka/tambah ditolak oleh kondisi (b), parameter tidak valid (termasuk lot tidak sesuai step; lot pengguna tidak pernah dibulatkan/diubah), atau margin tidak cukup. Tutup penuh/sebagian dan mengetatkan SL hanya dihalangi `provider_connected` dan `order_status_known`; melebarkan/menghapus SL diberi peringatan biasa dan ditolak saat kill switch aktif. Klasifikasi SL dihitung dari posisi sebenarnya dan arahnya; SL belum ada lalu dipasang = mengetatkan.
  - Peringatan (a) mencakup risiko per posisi, risiko gabungan, risiko stres, stres gabungan, cluster, margin, leverage, gross/instrument/currency/asset-class exposure, net RR, soft/hard stop harian, dan `LOCKOUT`; setiap pelanggaran membawa nilai sekarang dan nilai batas. Batas yang tidak dapat dihitung (profil gap, kurs, anchor harian, model biaya, take profit) muncul sebagai `CannotCompute` dengan teks "tidak bisa dihitung", tidak pernah dianggap lolos. Hasil memuat rugi bila SL kena dalam uang dan persen equity, event terdekat, serta status eksploratif aturan dan biaya.
  - Hash: SHA-256 bentuk kanonis berurutan tetap dengan pemisah domain `aiges.manual_order.verdict.v1` dan `aiges.manual_order.warnings.v1`; versi/hash/status aturan, versi/hash model biaya, versi/hash/status profil gap, dan identitas/versi kalender ikut dihitung; posisi diurutkan sehingga urutan input tidak memengaruhi hash.
- **Refactor bersama `crates/risk-event/src/portfolio.rs`:** perhitungan per-lot dan per-lot-final dipindah ke `pub(crate) compute_proposal_per_lot` dan `pub(crate) compute_proposal_at_lot`; `evaluate_portfolio_risk` memanggil helper yang sama sehingga jalur bot dan manual memakai satu rumus. Hasil `evaluate_portfolio_risk` tidak berubah; `cost_model_for` dibuka menjadi `pub(crate)`.
- **Dependency:** `sha2` dan `hex` (sudah ada di workspace) ditambahkan ke `crates/risk-event/Cargo.toml`; `Cargo.lock` diperbarui.
- **Ekspor:** tipe dan fungsi modul diekspor dari `crates/risk-event/src/lib.rs`.
- **Test:** `crates/risk-event/src/manual_order/tests.rs` (PoC 200 kasus, kriteria 1–8, hitungan tangan, mutasi).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: rumus yang ada dapat dipakai pada lot pengguna tanpa menyimpang. Prosedur: ambil proposal yang lolos `evaluate_portfolio_risk`, masukkan lot hasilnya ke `assess_manual_order`; peringatan harus kosong dan `planned_risk`, `stressed_risk`, margin, serta exposure sama persis. Lalu lot + satu step: minimal satu peringatan muncul pada batas yang mengikat. Seed tetap `0x5EED_2105`, minimal 200 kasus acak; gagal bila satu saja berbeda. Hasil: `poc_cases_passed=200 attempts=226` (PROVEN).

| # | Mutasi | Harus ditangkap oleh | Hasil |
|---|---|---|---|
| M1 | satu batas (a) dihapus (peringatan `PositionRisk` tidak dibuat) | test `criterion1_position_risk_only` dan PoC | KILLED |
| M2 | "tidak bisa dihitung" dianggap lolos (`push_uncomputable` tidak mencatat) | test kriteria 2 | KILLED |
| M3 | "tidak diketahui" dianggap sehat (`is_blocking` hanya `Unhealthy`) | test kriteria 3 dan matriks kriteria 4 | KILLED |
| M4 | kill switch ikut menghalangi tutup posisi (`technical_failures` memuat kill switch) | test matriks kriteria 4 | KILLED |
| M5 | melebarkan SL dianggap mengetatkan untuk short | test kriteria 5 | KILLED |
| M6 | lot dibulatkan ke step (lot tidak sesuai step diterima) | test kriteria 3 | KILLED |
| M7 | biaya tidak dihitung di rugi SL | test kriteria 6 (hitungan tangan) | KILLED |
| M8 | versi aturan dikeluarkan dari hash | test kriteria 7 | KILLED |
| M9 | cek entry terhadap ask dihapus (P21-05-FIX) | test A1 | KILLED |
| M10 | arah cek entry short dibalik (P21-05-FIX) | test A1 | KILLED |
| M11 | umur akun diabaikan (P21-05-FIX) | test A2 | KILLED |
| M12 | margin tidak diketahui dianggap cukup (P21-05-FIX) | test A3 | KILLED |
| M13 | rugi SL lama dipakai saat melebarkan SL (P21-05-FIX) | test A4 | KILLED |
| M14 | menghapus SL tanpa pernyataan rugi (P21-05-FIX) | test A4 | KILLED |

Keluaran asli: `/home/ubuntu/aiges/lead/ws/cb/mutasi-p2105.log` (14/14 `KILLED`).

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Setiap `FR-BOT-29` a–c dan kriteria 1–8 dipetakan ke test atau bukti di laporan | PASS |
| B — Design | Modul murni di `crates/risk-event`, tanpa menyentuh `crates/execution`/`crates/data`/file P15-01; rumus bersama tidak mengubah hasil `evaluate_portfolio_risk` | PASS |
| C — PoC | 200 kasus ber-seed tetap, lot hasil `evaluate_portfolio_risk` sama persis, lot + satu step memperingatkan batas yang mengikat | PASS |
| D — Implementation | fmt, clippy `-D warnings`, 114 test `aiges-risk-event` (termasuk 7 test P21-05-FIX dan 1.000 kasus monoton), 14/14 mutasi `KILLED` | PASS |
| E — System | Suite penuh workspace sekali; test lama tanpa perubahan; digest demo tetap | PASS |
| F — Evidence | Semua klaim berbukti; diff bersih dari secret/data mentah; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P21-05.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
- Merge oleh lead sesudah audit independen (Critical).
