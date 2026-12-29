# Batch P14-08 — layar Signals untuk demo (baca-saja)

| Field | Nilai |
|---|---|
| ID | P14-08 |
| Status | Selesai |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/web/, docs/reports/P14-08.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-08-signals-screen |
| Laporan | docs/reports/P14-08.md |

> **Status Review.** Bagian kecil P14-03/P14-06 yang dibuka owner untuk demo 29 Des 2026: satu layar Signals baca-saja dari Engine API `GET /v1/signals`. PR terbuka, CI hijau, laporan ter-commit. **Belum di-merge:** lead melihat screenshot lebih dulu karena ini layar pertama.

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Peran:** frontend engineer.
- **Masalah:** belum ada layar Signals yang menampilkan keputusan EWMAC dan penilaian risiko per akun untuk demo.
- **Tujuan terukur:** satu layar di `apps/client/web/` pada lebar 390 dan 1440 yang menyalin tampilan prototipe dan membaca `GET /v1/signals` same-origin.
- **Deliverable:** `index.html`, `signals.js`, `signals.css`, `opentick.css` + `LICENSE-OpenTick.txt` (salinan utuh), `aiges.css` (salinan), fixture test, test Playwright, screenshot.
- **Kriteria terima:** lima kriteria `PROMPT.md` P14-08: (1) 65 baris keputusan, 4 sinyal dengan arah dan harga persis sample, 16 penilaian akun (8 `ALLOW`, 8 `REJECT`) dengan alasan; (2) test lima keadaan; (3) payload `<img onerror>` tidak dieksekusi; (4) screenshot 390/1440 dibandingkan prototipe; (5) bukti `impeccable detect` dan Delivery Gate `antislop`.
- **Temuan yang ditutup:** —. Temuan baru `P14-08-F1` dicatat di `docs/reports/bug_finding.md` (kode backend di luar scope).
- **Dependensi:** — (dibuka owner untuk demo 29 Des 2026).
- **Prasyarat owner:** izin demo 29 Des 2026; OD-07 per lead: tanpa framework dan tanpa build step.
- **Yang tidak boleh berubah:** `docs/ui/reference/`, PRD, ARCHITECTURE, `design.md`, kode Rust, isi `opentick.css`.
- **Di luar scope:** layar lain, tombol order, "Draw on chart", backend/API, Tauri, dependency npm di produk.

## 2. Wajib dibaca

- PRD: Bab 7.10 Signal Card, `FR-UX-01`.
- ARCHITECTURE: Bab 6.2.
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md) Bab 9–10 dan Components, [`PRODUCT.md`](../../PRODUCT.md).
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md), `impeccable`, `antislop`.
- ROADMAP: P1-E4; `PROMPT.md` P14-08 dan `signals.sample.json` dari lead.

## 3. Keputusan owner yang berlaku

K-19, K-20, K-22. OD-07 per lead: plain HTML/CSS/ES module tanpa framework/build step. Tampilan disalin dari prototipe; data dari `GET /v1/signals`; angka decimal string tidak dihitung ulang; tidak ada fallback diam-diam ke data contoh.

## 4. Pekerjaan

- Salin markup, class, dan CSS prototipe untuk layar Signals (`.ai-ov`, `.ov-h`, `.ov-b`, `.cols`, `.tbl`, `.sig`, `.summary`, `.why`, `.bg`).
- Daftar keputusan: tanggal, instrumen, decision (`LONG`, `SHORT`, `ABSTAIN`), Event, Risk per akun. `ABSTAIN` tampil dengan alasan, bukan error.
- Signal Card: status promosi `RESEARCH`, entry limit, zona entry, stop loss, expiry, timeout, invalidasi, sinyal lama yang harus tutup dulu, bukti pendukung dan penentang. Take profit dan Net RR ditulis `tidak ada` dengan alasan `signal_reversal`; tidak ada blok TP atau Net RR bernilai angka.
- Per akun: keputusan risiko dan alasan, lot, margin, risiko rencana, risiko stres, rincian biaya, mata uang akun.
- Field `unknown`/`not_applicable` ditampilkan `tidak ada` beserta alasan. Asal data `synthetic_fixture` ditulis `DATA SINTETIS`. Research, Event, dan Risk tampil terpisah.
- Keadaan memuat, kosong, gagal, dan engine terputus sesuai `design.md` Bab 9.4. Waktu lokal default dengan opsi UTC.
- Semua teks API dimasukkan sebagai teks (`textContent`), bukan HTML. Tidak ada URL engine, token, atau skrip pihak ketiga.
- Tidak membuat tombol order atau "Draw on chart".

## 5. Test dan uji mutasi

- Playwright Chromium headless, lima test: isi (65 baris, 4 kartu, 16 penilaian, harga persis, alasan), lima keadaan, keamanan `<img onerror>`, zona waktu dan keyboard, tanpa overflow horizontal di 320/390/768/1024/1440. Tiga mutasi UI (`M1` label asal data, `M2` keadaan terputus, `M3` opsi UTC) `KILLED`.
- Screenshot 1440×860 dan 390×844 (daftar, kartu, risiko) dibandingkan dengan `desktop-08-signals.webp` dan `android-08-signals.webp`.
- `impeccable detect --json --no-config` untuk `index.html` dan `signals.js`; Delivery Gate `antislop` per butir.
- Tidak ada perubahan Rust, jadi tidak ada mutasi Rust untuk batch ini. Test Rust penuh dijalankan sekali di akhir sebagai regresi.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Lima kriteria terima P14-08 dipetakan ke test atau bukti | PASS |
| B — Design | Salinan prototipe, tanpa perubahan kontrak/ADR/Rust | PASS |
| D — Implementation | Test UI 5/5 lulus; tidak ada perubahan Rust | PASS |
| E — System | Suite Rust penuh dijalankan CI, bukan lokal; batch tidak menyentuh Rust | PASS — CI 4/4 (run `52551564634`) |
| F — Evidence | `roadmap-status` dan `secret-scan` lulus; screenshot dan skill evidence terlampir | PASS |

## 7. Selesai bila

- Semua gate PASS.
- Lead meninjau screenshot dan menyetujui merge; batch tetap `Review` sampai itu terjadi.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P14-08.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
