# Batch P0B-19 — Demo EWMAC forward di data Exness asli, satu perintah

| Field | Nilai |
|---|---|
| ID | P0B-19 |
| Status | Selesai |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | config/instrument_specs.exness_fx_major_v0_1.toml, config/ewmac_forward_swap_full.toml, config/ewmac_forward_swap_zero.toml, tools/demo/, docs/roadmap/batches/P0B-19-forward-demo.md, docs/reports/P0B-19.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-19-forward-demo |
| Laporan | docs/reports/P0B-19.md |

Prioritas: P0 persiapan demo · Kesulitan: Sedang

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

## 1. MVP

- **Peran:** Pelaksana engineer integrasi (TOML, bash, Python, CLI Rust sebagai pemakai). Lead menjalankan alur ini di data asli setelah P0B-05 dan P14-07 merge.
- **Masalah:** Belum ada satu jalur yang membawa DB kosong menjadi keputusan EWMAC forward untuk 7 pair di layar Signals, aman diulang harian, dengan konfigurasi yang cocok persis dengan pra-registrasi terkunci (K-49).
- **Tujuan terukur:** Config, skrip, helper, dan harness siap di `main` (`14ddf73`); penolakan tanpa `--data-asli` terbukti tanpa panggilan engine/jaringan; `hitung` biner main menerima config forward dan DB berisi H1 buatan berlabel asal (khusus harness) dengan semua keputusan sebelum 4 Jan 2027 berperan `pre_activation_replay`; `layar` biner main melayani `/` dan `/v1/signals` dari DB itu (HTTP 200); setiap langkah gagal berhenti exit bukan nol; temuan lead F4–F6 diperbaiki dan diuji; tidak ada secret/nomor akun; `roadmap-status` dan `secret-scan` bersih.
- **Deliverable:** Tiga config, `tools/demo/ewmac-forward.sh` (`siapkan`, `ambil`, `hitung`, `layar`, `status`), helper Python (`ewmac_forward_util.py`, `check-ewmac-forward-config.py`, `fabricate_demo_h1.py` khusus harness), harness `tools/demo/test-ewmac-forward.sh`, laporan `docs/reports/P0B-19.md`, catatan temuan `P0B-19-F1` s.d. `-F6`.
- **Kriteria terima (Tugas 2 di main):**
  1. `ambil` tanpa `--data-asli` menolak dengan exit bukan nol tanpa panggilan engine/jaringan. **PASS** (fake worker tidak dipanggil, folder DB tidak dibuat).
  2. `hitung` di biner main menerima config forward dan DB berlabel asli berisi harga buatan; semua keputusan sebelum 4 Jan 2027 berperan `pre_activation_replay`. **PASS** (biner nyata, 2 trial, 14 run, 2254 keputusan, semuanya `pre_activation_replay`).
  3. `layar` melayani `/` dan `/v1/signals` dari DB itu lewat biner nyata. **PASS** (HTTP 200 untuk keduanya, JSON valid).
  4. Setiap langkah gagal berhenti dengan exit bukan nol. **PASS** (DB ada, folder terlarang, config rusak, submit backfill gagal, engine gagal, data H1 kurang satu jam).
- **Temuan yang ditutup:** `P0B-19-F1` (forward gate) dan `P0B-19-F2` (`serve-api`) tersedia di main lewat #140 dan #139; `P0B-19-F3` (kalender backfill eksplisit) selesai lewat #141 dan terverifikasi uji data asli lead; `P0B-19-F4` (daemon_pid unbound), `P0B-19-F5` (`end-utc` mundur satu hari), `P0B-19-F6` (tidak ada precheck kesegaran H1) diperbaiki di batch ini.
- **Dependensi:** P0A-26 (#141, `14ddf73`), P0B-05 (#140, `0b288a9`), P14-07 (#139, `d297868`), P14-08 (#138), P0B-16 (#136) semuanya sudah di main.
- **Prasyarat owner:** Arahan lead: pindahkan hanya berkas P0B-19 ke main, perbaiki F4–F6, uji dengan DB sementara berisi harga buatan; jangan menjalankan `ambil --data-asli`, jangan baca `~/.config/aiges`, jangan hubungi Exness, jangan sentuh `/home/ubuntu/aiges/demo/`.
- **Yang tidak boleh berubah:** kode Rust, UI, PRD, ARCHITECTURE, config terkunci/berkas lama, data mentah provider, nomor akun/kredensial.
- **Di luar scope:** kode Rust, UI, data asli, koneksi Exness, order, cron; merge oleh lead.

## 2. Wajib dibaca

- PRD: `FR-RESEARCH-22`, `FR-RESEARCH-23`, `FR-PLAT-06`, `SP-03`
- ARCHITECTURE: Bab 5, 8.2, 12; ADR-029, ADR-031, ADR-037
- ROADMAP: K-33, K-49, K-54, K-56
- Kode/config: `config/venue_calendar.exness_v0_4.toml`, `config/ewmac_demo_swap_*.toml`, `config/gap_profile.exness_fx_h1_v0_2.toml`, `docs/research/preregistration/ewmac-16-64-v1.toml`, `apps/worker/src/{main,runner,ewmac_job}.rs`, `apps/worker/src/api/server.rs`
- Laporan: [`P0A-16.md`](../reports/P0A-16.md), [`P0A-22.md`](../reports/P0A-22.md), [`P0A-25.md`](../reports/P0A-25.md), [`P0B-05.md`](../reports/P0B-05.md), [`P0B-16.md`](../reports/P0B-16.md), [`P0A-26.md`](../reports/P0A-26.md)
- Temuan terkait: `P0B-19-F1` s.d. `P0B-19-F6`

## 3. Keputusan owner yang berlaku

1. **K-49:** parameter, universe, dan config pra-registrasi dikunci; config demo harus cocok persis dan di-hash.
2. **K-54:** kalender v0.4 dipakai untuk jendela 2025-10-01..=2028-01-31; `unverified_date` diperlakukan sebagai hari bursa dengan peringatan.
3. **K-56:** data historis asli hanya lewat opsi B dan gerbang pra-registrasi P0B-05; penyimpanan strategi append-only.
4. **K-33:** kredensial demo hanya di VPS; batch ini tidak membaca/menulis kredensial dan tidak menghubungi Exness.
5. **Arahan lead P0B-19 (29 Des 2026):** pindahkan hanya berkas P0B-19 ke main, hapus cabang tunggu, perbaiki `P0B-19-F4`/`-F5`/`-F6`, uji dengan harga buatan di DB sementara, jangan ubah jam sistem, jangan sentuh data asli lead.

## 4. Pekerjaan

### 4.1 Config baru
- `config/instrument_specs.exness_fx_major_v0_1.toml`: 7 pair sesuai urutan `[[universe.instrument_specs]]` pra-registrasi, versi/status yang diterima loader forward P0B-05.
- `config/ewmac_forward_swap_full.toml` dan `config/ewmac_forward_swap_zero.toml`: kalender v0.4, forecast, biaya, master rules, gap profile sesuai pra-registrasi; dua akun hipotetis `hypo-usd-100k` dan `hypo-usd-25k`.

### 4.2 Skrip `tools/demo/ewmac-forward.sh`
- `siapkan`: DB baru + tim riset aktif; menolak DB yang sudah ada.
- `ambil`: backfill H1 bid/ask 7 pair dari 2025-10-01 sampai H1 terakhir yang selesai lewat `daemon` + `submit-job` + `job-status`, satu pair pada satu waktu, dengan `calendar_config_path` v0.4; menolak tanpa `--data-asli`. `DAEMON_PID` global dan `cleanup_ambil` idempoten dipanggil sebelum pesan selesai (F4).
- `hitung`: validasi config + pemeriksaan kesetaraan pra-registrasi tanpa cabang tunggu; `--end-utc` = hari bursa D terakhir dengan D 00:00 UTC <= sekarang (F5); precheck kesegaran H1 bid+ask semua pair sebelum langkah engine (F6); `derive-daily-bars` v0.4, lalu `run-ewmac` forward swap penuh dan nol.
- `layar`: `serve-api` langsung tanpa cabang tunggu.
- `status`: ringkasan jujur (replay/forward dipisah, alasan ABSTAIN, REJECT swap penuh, disclaimer bukan bukti edge).

### 4.3 Pemeriksa, helper, dan harness
- `tools/demo/check-ewmac-forward-config.py` membandingkan tiap bidang config dengan TOML pra-registrasi dan hash kanonis config terkait; gagal bila satu angka diubah.
- `tools/demo/ewmac_forward_util.py`: `end-utc` (F5), `backfill-to`, `check-h1` (F6), `validate-config`, `counts`, `summary`.
- `tools/demo/fabricate_demo_h1.py`: menanam H1 bid/ask buatan (mode `minimal`/`history`) hanya ke DB sementara harness; label `reconstructed_historical` semata agar gerbang forward bisa diuji tanpa jaringan, dan ditandai jelas bukan data pasar nyata.
- `tools/demo/test-ewmac-forward.sh`: menguji kriteria 1–4, F4–F6, jalur gagal, alur sintetis, `bash -n`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya — hipotesis: urutan CLI di main cukup untuk alur forward + API tanpa kode engine baru, dan temuan F4–F6 bisa ditutup di skrip/helper.

Prosedur: DB sementara dibuat `siapkan`; `fabricate_demo_h1.py` menanam H1 buatan; `hitung` biner nyata; periksa `strategy_decisions` (peran) dan ringkasan; `layar` biner nyata + `curl` `/` dan `/v1/signals`; uji `ambil` jalur berhasil/gagal dengan fake worker; uji vektor `end-utc`; uji precheck H1 data cukup/kurang 1 jam.

Hasil: harness **26 PASS / 0 FAIL / 1 SKIP** (SKIP: shellcheck tidak tersedia); `hitung` biner nyata exit 0 dengan 2 trial, 14 run, 2254 keputusan semuanya `pre_activation_replay`; `layar` HTTP 200 `/` dan `/v1/signals`; F4 jalur berhasil exit 0 dan daemon tiruan mati; F5 lima vektor lulus; F6 data cukup `H1_FRESH_OK` dan data kurang 1 jam exit 1 tanpa panggilan engine.

| # | Mutasi | Harus ditangkap oleh | Hasil |
|---|---|---|---|
| M1 | Ubah satu angka `tick_size` EURUSD di salinan config | `check-ewmac-forward-config.py` | KILLED (exit 1, `EURUSD.tick_size`) |
| M2 | Uji negatif (bukan mutasi kode): data satu pair kurang 1 jam | Uji F6 `hitung` | LULUS: exit 1, GBPUSD disebut, 0 baris strategi |
| M3 | Uji negatif (bukan mutasi kode): vektor `end-utc` hari sebelumnya | Uji vektor F5 | LULUS: vektor 2026-12-29 17:42 akan gagal bila perilaku lama kembali |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Kriteria 1–4 + F4–F6 | PASS — semua kriteria teruji di biner main; shellcheck tidak tersedia |
| B — Design | Batas file, tanpa Rust/UI, config hanya file baru | PASS |
| C — PoC | Alur forward + API nyata pada DB sementara harga buatan | PASS |
| D — Implementation | `bash -n`, parse Python, harness 26 PASS/0 FAIL/1 SKIP | PASS (tanpa suite Rust lokal; batch non-Rust, CI menjalankan suite Rust) |
| E — System | Regresi sintetis (65/16 keputusan, digest tetap), tanpa data asli/jaringan | PASS |
| F — Evidence | `roadmap-status`, `secret-scan`, laporan, bug registry | PASS |

## 7. Selesai bila

- Config, skrip, helper, harness siap di main dan temuan F1–F6 tercatat dengan status tepat.
- `roadmap-status` dan `secret-scan` bersih; commit tanpa atribusi; PR dibuka ke `main`; merge oleh lead.
- Uji data asli ulang oleh lead setelah merge (F4–F6).

## 8. Laporan (Task Report 10 bagian, ke `docs/reports/P0B-19.md`)
