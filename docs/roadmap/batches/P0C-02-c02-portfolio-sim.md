# Batch P0C-02 — C-02 portfolio simulation minimum

| Field | Nilai |
|---|---|
| ID | P0C-02 |
| Status | Draft |
| Task | C-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/saksi-stats/, crates/risk-event/, crates/domain/src/config.rs, crates/research/src/forecast.rs, apps/worker/src/runner.rs, docs/reports/P0C-02.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P21-06 |
| Branch | feat/p0c-02-c02-portfolio-sim |
| Laporan | docs/reports/P0C-02.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Dari audit fase P0:** Panggil Risk universal B-04 dari jalur produksi, termasuk batas rugi harian dan stres gabungan (`AUD-P0-RISK-16`). Tolak nilai config yang tidak masuk akal (`AUD-P0-RESEARCH-18`). Owner memilih definisi forward exposure: dengan atau tanpa setengah spread (`AUD-P0-RISK-15`).

## 1. MVP

- **Masalah / tujuan:** C-02 portfolio simulation minimum. Isi task dan acceptance ada di ROADMAP (C-02) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** C-01, P0B-14 (`P0B-03-A6`: profil gap tidak boleh bocor ke masa depan)
- **Catatan audit PR #70:** `evaluate_portfolio_risk` belum punya pemanggil. Batch ini pemanggil pertamanya: simulator menggulir anchor harian sekali di 00:00 UTC dengan `roll_daily_anchor` dan menyimpannya; anchor basi menghasilkan `HALT` (`daily_anchor_stale`).
- **Keputusan owner yang dibutuhkan:** hanya `P0B-04-A14` dan `-A17` (K-53 butir 5; STATUS butir 13 dan 14). Forward exposure sudah diputuskan (K-58 butir 4), OD-23 juga (K-11)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md).

## 2. Wajib dibaca

- PRD: SAKSI-C12, FR-RISK-18, FR-RISK-20
- ARCHITECTURE: ARCHITECTURE Bab 11
- ROADMAP: C-02; milestone [`milestones/P0-C_SAKSI_SIMULATOR.md`](../milestones/P0-C_SAKSI_SIMULATOR.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-41:** simulasi historis hanya memakai profil risiko yang hash-nya sudah dikunci (P0B-05). Laporan yang memakai profil yang dibuat belakangan membawa label `retrospective simulation using a newly created risk profile`.
- **K-51 (28 Des 2026):** implementasikan penundaan penilaian akun sampai penutupan terkonfirmasi/SL/timeout (batas 24 jam, `A8`), exposure dan floating ke realized tanpa hitung ganda (`FR-RISK-16`), quote/kurs/swap/`LOCKOUT` pada waktu penilaian akun (`A8`, `A12`, `T1`), dan urutan quote bertimestamp sama (`SAKSI-C12`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #1–#12, #17–#18.
- **Bawaan P0B-04 (K-52), wajib diputuskan owner sebelum batch ini naik ke `Siap`; implementasi tidak menentukannya sendiri (K-53)** ([audit](../../reports/P0B-04-audit.md) Bab 10.5 dan 11):
  - `P0B-04-A14`: apakah order yang terisi pada waktu `t` sudah dihitung saat sinyal pair lain dinilai pada `t` yang sama. Hasilnya bisa `REJECT` atau `ALLOW`. Usulan auditor: dihitung. Keputusannya mencakup aturan SL di P0C-01.
  - `P0B-04-A17`: order yang menunggu belum dihitung `SAKSI-C12` (b) dan `FR-RISK-16`, sehingga total risiko bisa melewati batas hard sesudah semuanya terisi. Keputusannya mencakup exposure, margin, risiko gabungan, dan stress risk.

- **K-58 butir 2 dan 10:** hasil ambigu atau unfilled di atas 10% membuat laporan tidak boleh disimpulkan; batas rugi 3%/6%/10% hanya berlaku untuk simulasi akun demo.
- **Keputusan lead (K-57, `exploratory`), 30 Des 2026:**
  1. `AUD-P0-RESEARCH-18`: loader menolak nilai yang tidak mungkin, yaitu persen di luar `(0, 100]`, soft stop di atas hard stop, dan pengali atau jumlah yang tidak positif. Ini cek kewarasan, bukan batas risiko baru; angka risikonya tetap milik owner (`OD-03`).
  2. Simulasi memakai mesin fill `P0C-01` dan ledger `P0C-03` apa adanya. Tidak ada model fill kedua.
  3. Hasilnya **modul dan CLI eksplisit** dengan data sintetis. Histori harga asli tetap tertutup (`P0B-05`).

## 4. Pekerjaan

1. **Urutan peristiwa** di satu timestamp mengikuti `SAKSI-C12` (d): order lama (pembatalan, expiry, fill), penutupan, penilaian akun menurut `signal_id`, lalu order baru. Urutan masukan tidak boleh mengubah hasil.
2. **Penilaian tertunda (`K-51`):** akun yang masih memegang posisi strategi yang sama dinilai sesudah penutupan terkonfirmasi; lewat expiry berarti kesempatan hangus.
3. **Risiko:** panggil `evaluate_portfolio_risk` dari jalur simulasi (`AUD-P0-RISK-16`), dengan batas harian, tiga horizon drawdown, cluster, dan stres. Anchor harian digulir sekali di 00:00 UTC lewat `roll_daily_anchor`; anchor basi = `HALT`.
4. **Pembukuan:** floating pindah ke realized tepat sekali saat penutupan terkonfirmasi. Equity akhir sama dengan equity awal ditambah seluruh realized dikurangi biaya, sampai angka terakhir `Decimal`.
5. **Order yang baru terisi dan yang menunggu** (`A14`, `A17`): kerjakan sesudah owner menjawab, lalu tulis jawabannya di Bab 3.

## 5. Test dan uji mutasi

**PoC lebih dulu:** tujuh pair berbalik bersamaan pada akun kosong, kasus yang memunculkan `A17`. Hitungannya dibandingkan dengan skrip Python terpisah.

- Kasus `ewmac-16-64-v1.md` Bab 10 nomor 1–12, 17, dan 18.
- 1.000 skenario acak dibanding hitungan Python terpisah, 0 beda; urutan masukan diacak, hasil sama.
- Batas harian tepat 00:00 UTC, soft stop, hard stop, dan tiap horizon drawdown: satu angka di bawah, tepat, dan di atas batas.
- Mutasi wajib: floating dihitung dua kali; posisi dilepas saat event exit terbit, bukan saat tertutup; anchor basi diterima; urutan butir 2 dan 3 `SAKSI-C12` ditukar; profil gap hilang dianggap nol.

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
- Laporan `docs/reports/P0C-02.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
