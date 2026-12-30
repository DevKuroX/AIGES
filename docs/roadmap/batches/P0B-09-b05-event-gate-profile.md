# Batch P0B-09 — B-05 Event Gate per profile

| Field | Nilai |
|---|---|
| ID | P0B-09 |
| Status | Draft |
| Task | B-05 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/risk-event/src/lib.rs, apps/worker/src/runner.rs, apps/worker/tests/, docs/reports/P0B-09.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-09-b05-event-gate-profile |
| Laporan | docs/reports/P0B-09.md |

> **Status Draft.** Diperiksa terhadap kode `32790b5` pada 26 Des 2026 dan **belum bisa `Siap`**. Yang menahan ada di Bab 1. Auditor melengkapi Bab 4 dan 5 serta memvalidasi `Touches` sesudah penahannya selesai. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat satu task, uji mutasi, audit independen sebelum merge.

**Alasan Critical (K-32).** Batch ini mengubah `evaluate_event_gate` di `crates/risk-event/src/lib.rs` dan pemanggilnya di `runner.rs`. Bila salah, kandidat bisa lolos saat pasar tutup atau di jendela event, dan dicatat `CLEAR`. Hari ini kalender yang tidak ditemukan menghasilkan `WARNING`, bukan `LOCKOUT` (bukti P0A-12, 25 Des). **Yang terdampak:** setiap keputusan riset, seluruh hasil SAKSI yang memakai keputusan itu, dan jalur order bot di P2. Kesalahannya tidak terlihat dari hasil job, karena job tetap `SUCCEEDED`.

**Penyambungan:** job asli mencari kalender lewat fungsi venue dari P0A-12, bukan lewat venue mentah di listing. Dibuktikan dengan job yang dijalankan pada 25 Des ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9).

## 1. MVP

- **Masalah / tujuan:** B-05 Event Gate per profile. Isi task dan acceptance ada di ROADMAP (B-05) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P0A-12, P0A-17 (keduanya selesai), dan **P0A-21**. Job riset dan SAKSI hanya membaca bar harian `idx_equity_eod_professional` (`runner.rs:787`, `:1049`), jadi EURUSD dan BTCUSD belum bisa lewat job asli. A-10 masih `Sebagian`
- **Keputusan owner yang dibutuhkan:** (1) ambang shock untuk forex dan crypto. Satu-satunya config memakai angka saham IDX: gerak harian 15% dan rentang harian 18% (`config/event_gate.idx_exploratory_v0_1.toml`). Angka usulan harus diukur dari data, bukan ditebak. (2) durasi blackout dan perilaku saat kalender ekonomi gagal. Sumbernya sudah diputuskan (K-43) dan datanya masuk lewat P0A-06; sampai datanya ada, kalender ekonomi tetap `deferred_no_provider` (FR-EVENT-08)
- **Pindahan dari P0A-06 (30 Des 2026):** `WARM_UP` (`FR-EVENT-09`, `F-06`); durasinya menunggu pengukuran P0A-08.
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-EVENT-02, FR-EVENT-03, FR-EVENT-05
- ARCHITECTURE: ARCHITECTURE Bab 10
- ROADMAP: B-05; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-16, K-25 (kalender per instrumen), K-26 (bar harian 00:00 UTC), K-32 (Critical). `FR-EVENT-08`: provider yang belum ada menghasilkan status eksplisit, bukan `LOCKOUT` otomatis.

- **K-51 (28 Des 2026):** implementasikan `WARM_UP` (`A9`), pemeriksaan `LOCKOUT` pada waktu sinyal/penilaian/aktivasi, dan pembatalan order bot yang dapat diaudit tanpa menutup posisi terbuka dengan pengecualian order manual `FR-BOT-29` (`A10`, `FR-EVENT-03`); kasus uji [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md) Bab 10: #8–#14.

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._ Fakta kode yang harus dijawab saat itu:

1. **Waktu yang dinilai.** Kedua pemanggil memakai `evaluate_market_clock`, yang menilai tanggal bar. Menurut usulan spesifikasi EWMAC (belum dikunci), keputusan harian forex terbit pada hari bursa berikutnya, jadi pasarnya perlu dinilai pada waktu keputusan (`evaluate_market_clock_at`). Hasil saham IDX tidak boleh berubah.
2. **Kalender untuk histori.** Kalender yang dicatat sesudah waktu keputusan tidak dipakai. Akibatnya keputusan lama akan `WARNING` (`deferred_no_provider`), termasuk hari libur. Tetapkan apakah itu diterima atau ditangani.
3. **Satu jalur bersama.** Pencarian venue, Market Clock, dan gate ditulis dua kali di `runner.rs` (sekitar baris 851 dan 1221). Keduanya harus memakai aturan venue yang sama.
4. **`Touches` belum lengkap.** `FR-EVENT-05` menambah data sesi, jarak ke event, kelas event, dan kondisi pasar pada sinyal, serta potongan laporan SAKSI. Itu menyentuh `crates/domain/src/decision.rs` dan crate SAKSI, yang belum tercantum. Pengaruhnya ke digest lama harus diperiksa.
5. **Shock volume dan spread** (`FR-EVENT-02`) belum ada di kode; yang ada hanya harga.

## 5. Test dan uji mutasi

_Diisi saat batch naik ke Siap._

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0B-09.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
