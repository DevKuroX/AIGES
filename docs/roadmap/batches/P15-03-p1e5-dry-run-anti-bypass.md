# Batch P15-03 — P1.5 dry-run anti-bypass dan pemeriksaan operasional sebelum entry

| Field | Nilai |
|---|---|
| ID | P15-03 |
| Status | Selesai |
| Task | P1-E5 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/, crates/risk-event/, docs/reports/bug_finding.md, docs/reports/P15-03.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p15-03-p1e5-dry-run-anti-bypass |
| Laporan | docs/reports/P15-03.md |

> **Status Siap (30 Des 2026, lead).** P15-02 `Selesai`; endpoint order (P21-04) ikut diperiksa.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** P1.5 dry-run anti-bypass dan pemeriksaan operasional sebelum entry. Isi task dan acceptance ada di ROADMAP (P1-E5) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** P15-02
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md).

## 2. Wajib dibaca

- PRD: FR-RISK-08, FR-SAKSI-12
- ARCHITECTURE: ARCHITECTURE Bab 10, 12
- ROADMAP: P1-E5; milestone [`milestones/P1_EXPANSION.md`](../milestones/P1_EXPANSION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-57: wajib `Selesai` sebelum rilis demo 12 Jan 2027. K-21 dan K-23: untuk order manual, batas risiko hanya memperingatkan, sedangkan kill switch dan kondisi `FR-BOT-29` (b) menolak; untuk bot semuanya menolak.

## 4. Pekerjaan

1. **Daftar jalur.** Setiap cara yang mungkin menghasilkan request order: Engine API, CLI, dispatcher, adapter, alat uji, tulis langsung ke DB, proses kedua, dan DB dari versi lama. Daftar dibuat dari kode dan dijaga test, supaya jalur baru membuat test gagal.
2. **Serangan lewat proses nyata** lawan server tiruan yang menghitung request. Lulus hanya bila hitungannya 0. Minimal: tanpa token; token kedaluwarsa, sudah dipakai, milik akun lain, simbol, arah, volume, harga, atau SL berbeda; token dibuat dengan SQL langsung; kill switch ditekan di setiap titik antara persetujuan dan pengiriman; entry terkunci sesudah restart; rekonsiliasi mismatch, gagal, atau basi; status order sebelumnya `UNKNOWN`; permintaan `MANUAL` dari bot, worker, AI, atau MCP.
3. **Pemeriksaan sebelum entry (`FR-RISK-08`):** spread tidak wajar, harga basi, latency, dan kesehatan provider menahan order. Angka ambangnya dari config; bila belum diputuskan owner, order ditahan dan alasannya disebut.
4. **Skenario pipeline (`FR-SAKSI-12`):** penolakan Risk, kedaluwarsa, replay, pemulihan sesudah crash, dan HOLD, dengan hasil tercatat per skenario dan exit bukan nol bila satu gagal.
5. Dijalankan ulang sesudah endpoint order (P21-04) masuk; jalur baru wajib ikut daftar di butir 1.

## 5. Test dan uji mutasi

Mutasi wajib tertangkap: setiap pemeriksaan di butir 2 dan 3 dicabut satu per satu. Uji yang lulus karena server tiruan mati atau proses tidak jalan harus dianggap gagal: setiap serangan didahului satu order sah yang terbukti sampai ke server.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | PASS (11 kriteria, [`P15-03.md`](../../reports/P15-03.md) Bab 4) |
| B — Design | Batas crate, ADR terkait, kontrak data | PASS (kode produksi dibaca auditor) |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | PASS (order palsu dari proses lain, 0 kiriman) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | PASS |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | PASS (CI 4/4 PR #168, `main` `dabb2ba`) |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS ([audit](../../reports/P15-03-audit.md)) |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P15-03.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
