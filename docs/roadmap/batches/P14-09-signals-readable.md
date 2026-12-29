# Batch P14-09 — layar Signals terbaca di data asli

| Field | Nilai |
|---|---|
| ID | P14-09 |
| Status | Selesai |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/web/, docs/reports/P14-09.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-09-signals-readable |
| Laporan | docs/reports/P14-09.md |

> **Status Review.** Perbaikan tiga masalah nyata yang ditemukan lead saat membuka layar P14-08 di data Exness asli: (1) direction_after dan forecast tidak tampil, (2) activation_role (PUTAR ULANG/RESMI) tidak tampil, (3) kode data_origin mentah tampil (bukan label). PR terbuka, CI dijalankan. **Belum di-merge:** lead melihat screenshot lebih dulu.

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Peran:** frontend engineer.
- **Masalah:** tiga masalah nyata ditemukan lead saat membuka layar P14-08 di data Exness asli (29 Des 2026, 17:50 UTC): (1) semua baris ABSTAIN tanpa arah tren/forecast; (2) activation_role tidak tampil; (3) kode data_origin mentah tampil, alasan terpotong di HP.
- **Tujuan terukur:** layar Signals terbaca di data asli di 390px dan 1440px.
- **Deliverable:** `signals.js`, `signals.css`, fixture `signals.p1409.json`, test `p14_09.test.mjs`.

## 2. Temuan yang ditutup

P14-09-F1, P14-09-F2, P14-09-F3 (dicatat di `docs/reports/bug_finding.md`).

## 3. Pekerjaan

- Tambah `activationRoleLabel()` dan `sortSignals()`.
- `originText()`: tambah `reconstructed_historical` → `RIWAYAT PROVIDER`, `forward_recorded` → `DIREKAM LANGSUNG`.
- `buildList()`: sort, banner putar ulang, tren+forecast, label peran, kode alasan ke kartu.
- `buildCard()`: alasan ABSTAIN putar ulang "tidak dinilai: putar ulang", Peran, Kode alasan di kartu.
- `signals.css`: `.tren`, `.role-badge`, `.reason-raw` (hide di ≤480px), padding td.
- Fixture `signals.p1409.json` (6 baris sintetis, semua variasi).

## 4. Test

- `p14_09.test.mjs`: 8 test Playwright (C1–C6c). Semua PASS.
- Regresi `signals.test.mjs`: 6/6 PASS.
- Mutasi M1–M3: semua KILLED.

## 5. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | C1–C6 dipetakan ke test | PASS |
| B — Design | Hanya `apps/client/web/`; tidak menyentuh Rust, API, prototipe | PASS |
| D — Implementation | 8/8 P14-09 + 6/6 P14-08 lulus | PASS |
| E — System | Batch tidak menyentuh Rust; CI menjalankan suite Rust | PASS — CI dijalankan saat PR |
| F — Evidence | PoC BEFORE/AFTER, mutasi log, screenshot | PASS |
