# Batch P0B-07 — B-08 validator anti-lookahead, dedup, umur sinyal

| Field | Nilai |
|---|---|
| ID | P0B-07 |
| Status | Selesai |
| Task | B-08 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/research/src/validator.rs, crates/research/src/lib.rs, crates/storage/src/ewmac.rs (pembaca saja), apps/worker/src/main.rs, apps/worker/tests/p0b07_signal_validator.rs, docs/reports/bug_finding.md, docs/reports/P0B-07.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-07-b08-signal-validator |
| Laporan | docs/reports/P0B-07.md |

> **Status Review** (30 Des 2026). Dependensi B-02 `Selesai`.
>
> **Perubahan 30 Des 2026 (keputusan lead atas blokir PoC awal):** verifikasi memakai **hitung ulang**. PoC awal berhenti karena `strategy_decisions` tidak menyimpan tautan yang cukup lengkap dari keputusan ke bar yang dipakai (`known_at` per bar), sehingga pemeriksaan langsung atas tautan itu tidak bisa dibuktikan tanpa menebak. Keputusan EWMAC deterministik, jadi keputusan tersimpan dihitung ulang persis dari data yang tersedia pada waktu keputusannya; perbedaan berarti ada kebocoran, perubahan data, atau perubahan kode. Tidak ada migrasi, tidak ada tautan bar baru, dan `EwmacDecisionRecord` tidak berubah. Bab 4–5 disesuaikan karena alasan ini.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-08 validator anti-lookahead, dedup, umur sinyal. Isi task dan acceptance ada di ROADMAP (B-08) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** B-02
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-RESEARCH-04, FR-RESEARCH-10
- ARCHITECTURE: ARCHITECTURE Bab 9
- ROADMAP: B-08; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-49 (histori harga tetap tertutup), K-48 dan K-51 (spesifikasi EWMAC, "satu kesempatan per pergantian" `P-06`), K-56 (data sintetis atau forward yang terdaftar), K-57 (parameter EWMAC tidak berubah selama forward).

Angka umur maksimum dan cooldown **tidak dikarang**. Untuk EWMAC keduanya sudah ada di spesifikasi: masa berlaku = `expiry_utc` kandidat, cooldown = satu kesempatan per `reversal_id`. Strategi tanpa aturan tertulis ditolak `validator_rule_missing`.

## 4. Pekerjaan

1. Modul murni `crates/research/src/validator.rs`: masukan berupa keputusan riset, waktu setiap data yang dipakai (`period_end`, `available_at`/`known_at`, `received_at`, nomor koreksi), waktu pemeriksaan, dan riwayat sinyal yang sudah diterima. Tidak membaca jam sistem atau DB. Juga menyediakan pemilihan versi terbaik pada waktu T dari baris mentah menurut K-27, ditulis terpisah dari loader produksi.
2. Hasil per sinyal: `ACCEPTED`, `REJECTED_LOOKAHEAD`, `REJECTED_STALE`, `REJECTED_DUPLICATE`, `REJECTED_COOLDOWN`, beserta alasan yang bisa dicatat. Urutan pemeriksaan tetap dan look-ahead selalu lebih dulu.
3. **Look-ahead:** semua bar, kuotasi, event, dan keputusan gerbang yang dipakai sudah tersedia (`known_at`, bukan waktu bar) pada waktu keputusan, dan bar pemicunya sudah tutup. Waktu tidak diketahui = ditolak. Termasuk keputusan gerbang yang umurnya melewati waktu keputusan (`AUD-P0-RESEARCH-06`, bagian umur).
4. Pemeriksa baca-saja atas keputusan yang sudah tersimpan (`strategy_decisions` dan run terkait) lewat subcommand `validate-signals` dengan **hitung ulang**:
   - **Pemilihan data sendiri:** pilih "versi terbaik yang tersedia pada waktu T" langsung dari baris mentah, terpisah dari `bars_as_of` dan `load_derived_daily_bars_as_of`, memakai aturan K-27 dan spesifikasi. Bila memakai ulang loader produksi, bug di dalamnya tidak akan pernah terlihat.
   - **Bar harian dihitung ulang** dari H1 yang terpilih lalu dibandingkan dengan `derived_daily_bars` yang dipakai.
   - **Rantai keputusan per instrumen dihitung dari awal berurutan** (arah dan sinyal sebelumnya berasal dari hasil hitung ulang, bukan dari DB) memakai `evaluate_ewmac_decision` dan konfigurasi yang hash-nya tercatat. Konfigurasi dengan hash berbeda = gagal, bukan dilewati.
   - **Bandingkan seluruh field yang menentukan:** keputusan, alasan, arah, indikator, jumlah bar, kuotasi (waktu, bid, ask, fallback), harga entry, SL, `expiry_utc`, `reversal_id`. Pengecualian disebut satu per satu beserta alasannya.
   - Hasil per sinyal: `REPRODUCED`, `MISMATCH` (field, tersimpan, dihitung), atau `UNVERIFIABLE` (sebabnya). `MISMATCH` dan `UNVERIFIABLE` membuat exit bukan nol. Validator tidak menulis satu byte pun ke DB yang diperiksa.
   - Batas yang diakui: kebocoran yang tidak mengubah hasil apa pun tidak terdeteksi, dan validator tidak menunjuk bar mana yang bocor.
5. **Data dengan waktu tidak diketahui:** loader saat ini menerima `available_at` kosong selama `period_end` sudah lewat. K-27 tidak membenarkannya karena waktu diketahui tidak bisa dibuktikan; validator menolak baris seperti itu (`UNVERIFIABLE`). Loader tidak diubah di batch ini; jumlah baris dihitung dan dilaporkan.
6. **Kuotasi forward:** `received_at` 2026-12-29 dari pengambilan mundur adalah data `pre_activation_replay`, bukan pelanggaran; jumlahnya diperiksa dengan `available_at` dan aturan koreksi, lalu dilaporkan terpisah dari keputusan yang benar-benar forward (mulai 4 Jan 2027). Waktu gerbang ditulis `NOT PROVEN` sampai P0B-09.
7. **Tidak** disambungkan ke jalur `run-ewmac` di batch ini. Digest EWMAC sintetis dan keputusan forward harus tetap identik.

## 5. Test dan uji mutasi

- PoC lebih dulu (disesuaikan ke keputusan hitung ulang):
  1. DB sintetis bersih: semua keputusan `REPRODUCED`, exit 0, hash DB tidak berubah.
  2. Salinan DB: geser `available_at` satu bar yang memengaruhi hasil menjadi 1 detik sesudah waktu keputusan; keputusan itu `MISMATCH`, exit bukan nol.
  3. Validator tidak memakai loader produksi: buktikan dengan test tetap. Korupsi loader `<=` menjadi `<= + 1 hari` pada `bars_as_of` atau loader harian pada DB demo sintetis ternyata tidak mengubah keputusan tersimpan karena penjaga hilir (`trade_date <= prev_day`, `select_quote_from_h1` menyaring `period_end > ref_time`), sehingga hasil `REPRODUCED` adalah benar untuk DB yang tidak berubah. Kemandirian dibuktikan dengan (a) baris H1 `available_at = NULL` yang diterima loader produksi tetapi ditolak validator (`UNVERIFIABLE`, alasan `unknown_availability_time`), dan (b) keputusan yang dihitung dari bar belum tutup menjadi `MISMATCH`.
  4. Ukur waktu 2.254 keputusan forward; lebih dari 5 menit dilaporkan sebelum optimasi.
- Property test: menggeser `known_at` data mana pun ke sesudah waktu keputusan selalu ditolak; menambah baris masa depan yang tidak dipakai tidak mengubah hasil pemilihan.
- Batas: `known_at` tepat sama dengan waktu keputusan, bar pemicu tutup tepat pada waktu keputusan, koreksi diterima tepat pada waktu keputusan, kedaluwarsa tepat pada `expiry_utc` (inklusif), keputusan gerbang tepat pada waktu keputusan, sinyal kembar beda urutan masuk, `reversal_id` sama pada instrumen berbeda.
- DB hilang, rusak, atau skema lama: exit bukan nol tanpa mengubah berkas.
- Salinan DB demo forward (baca-saja, disiapkan lead) diperiksa; hasilnya dilaporkan apa adanya. Validator tidak menulis byte ke DB (hash berkas sebelum dan sesudah sama).
- Mutasi (9):

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Pakai waktu bar sebagai ganti `known_at` | test batas `available_at` setelah waktu keputusan |
| M2 | `<` menjadi `<=` pada tiap batas | test batas tepat dan satu langkah di kedua sisi |
| M3 | Lewati kuotasi | test kuotasi tersedia setelah waktu keputusan |
| M4 | Lewati gerbang | test keputusan gerbang look-ahead dan basi |
| M5 | Dedup tanpa instrumen | test sinyal waktu sama pada instrumen berbeda |
| M6 | Cooldown diabaikan | test `reversal_id` sama pada instrumen sama ditolak |
| M7 | Waktu kosong dianggap lolos | test `available_at`/`period_end`/`received_at` kosong ditolak |
| M8 | Exit nol saat ada pelanggaran | test DB bergeser harus exit bukan nol |
| M9 | Validator memakai loader produksi | test baris `available_at = NULL` harus `UNVERIFIABLE` |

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
- Laporan `docs/reports/P0B-07.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
