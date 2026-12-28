# Batch P0B-06 — B-02 implementasi strategi awal di registry

| Field | Nilai |
|---|---|
| ID | P0B-06 |
| Status | Draft |
| Task | B-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/research/, crates/domain/src/decision.rs, crates/domain/src/exit_event.rs, crates/risk-event/src/tier1.rs, crates/storage/, apps/worker/src/runner.rs, docs/reports/P0B-06.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0b-06-b02-strategy-impl |
| Laporan | docs/reports/P0B-06.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

**Dari audit fase P0:** Satukan dua enum `ExitKind` sebelum strategi memakai exit (`AUD-P0-RESEARCH-20`). Tulis dan uji aturan nomor urut event exit di sisi penerbit (`AUD-P0-RESEARCH-12`, masih dugaan): usul auditor, nomor hanya naik sesudah event diterima, jadi event kedaluwarsa diterbitkan ulang dengan nomor yang sama. Registri trial (`FR-RESEARCH-23`) wajib aktif sebelum backtest pertama.

**Penyambungan (`AUD-P0-RESEARCH-26`):** job asli memanggil penggabungan forecast B-09 (`combine_forecasts_and_gates`) dan mencatat event exit B-10 (`record_exit_event`). Hasil job juga memuat Signal Card B-06 untuk dua akun uji (`FR-UX-01`, MVP M-P0-B). Dibuktikan dengan test yang menjalankan job itu dan mencocokkan angka hasilnya ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9).

## 1. MVP

- **Masalah / tujuan:** B-02 implementasi strategi awal di registry. Isi task dan acceptance ada di ROADMAP (B-02) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** B-01, B-06, T0-13, P0A-12, P0A-16, P0A-21. B-11 (P0B-05) bukan syarat mulai (K-49), tetapi tetap gerbang sebelum histori harga dibuka (Bab 3)
- **Prasyarat temuan (owner, 27 Des 2026; ditegaskan K-49):** batch ini tidak boleh dimulai sebelum tiga temuan berikut selesai (`RESOLVED` di [`bug_finding.md`](../../reports/bug_finding.md)). Ketiganya memengaruhi kebenaran dan reproduksibilitas bar harian yang dipakai strategi:
  - `P0A-21-A5`: kualitas bar harian tidak dinilai ulang saat kalender berubah, dan versi kalender tidak tersimpan di baris. Strategi bisa memakai label usang tanpa peringatan (K-46).
  - `P0A-21-A7`: versi antara tidak tersimpan bila koreksi lalu H1 telat masuk di antara dua kali jalan. `as_of` di antaranya memberi versi yang lebih lama.
  - `P0A-21-A9`: bila jam mesin mundur di antara dua koreksi H1, bar harian terbaru memakai koreksi yang salah.
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-RESEARCH-04, FR-RESEARCH-06, FR-RESEARCH-07, FR-RESEARCH-23
- ARCHITECTURE: ARCHITECTURE Bab 9, ADR-034
- ROADMAP: B-02; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **Spesifikasi:** [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) (K-48, K-49), sesudah R1–R4 `PASS`. Batch ini mengikutinya dan tidak mengubahnya.
- **Batas sebelum P0B-05 selesai (K-49):**
  - Coding dan test hanya memakai data sintetis.
  - Histori harga tidak dibuka, dibaca, atau diinspeksi, juga tidak untuk memilih atau mengubah parameter.
  - Backtest historis dilarang sampai P0B-05 `Selesai`, pra-registrasi di-hash, model swap historis dibekukan, dan Trial Registry (`FR-RESEARCH-23`) aktif.
- **P-06:** keputusan risiko satu akun tidak memengaruhi `ResearchSignal` atau akun lain.
- **P-10:** satuan swap yang belum terbukti = biaya tidak diketahui = `REJECT`. Tidak ada nilai pengganti.
- **K-51 (28 Des 2026):** implementasikan `WARM_UP` (`A9`), `quote_fallback` + pencatatan umur + sumber bar H1 `FRESH`/`GAP` untuk quote sinyal/akun/kurs (`A11`, `A12`, `T1`), dan evaluasi biaya pada waktu penilaian akun dengan mid sinyal tetap (`A8`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #14–#18.
- **Bawaan P0B-04 (K-52), `P0B-04-A16`:** waktu dan umur quote yang dipakai selalu disimpan, juga tanpa fallback, supaya keputusan bisa direkonstruksi. Usulan auditor: `quote_fallback` dicatat setiap kali quote atau bar yang lebih baru dilewati.

_Sisanya diisi saat batch naik ke Siap. `Touches` perlu ditinjau: spesifikasi Bab 9 membutuhkan perubahan di `config/`, yang belum terdaftar._

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

_Diisi saat batch naik ke Siap._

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
- Laporan `docs/reports/P0B-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
