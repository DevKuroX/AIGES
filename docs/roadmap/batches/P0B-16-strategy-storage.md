# Batch P0B-16 — Tabel penyimpanan strategi (opsi B, K-56)

| Field | Nilai |
|---|---|
| ID | P0B-16 |
| Status | Selesai |
| Task | B-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/, crates/domain/src/ewmac.rs, crates/domain/src/lib.rs, apps/worker/src/ewmac_job.rs, apps/worker/src/runner.rs, apps/worker/src/main.rs, apps/worker/src/lib.rs, apps/worker/examples/ewmac_synthetic_demo.rs, apps/worker/tests/, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md, docs/roadmap/batches/P0B-16-strategy-storage.md, docs/roadmap/batches/P0C-01-c01-fill-model.md, docs/reports/P0B-16.md, docs/reports/bug_finding.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0b-16-strategy-storage |
| Laporan | docs/reports/P0B-16.md |

Prioritas: P0 jalur kritis (K-56) · Kesulitan: Tinggi

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

## 1. MVP

- **Peran:** Pelaksana (Critical: audit dan merge oleh lead/auditor, bukan pelaksana).
- **Masalah:** P0B-06 selesai dengan opsi A (`job_reports`, `storage_profile = demo_synthetic_v1`). Sebelum data historis asli boleh dipakai (K-56), hasil strategi butuh tabel sendiri yang append-only, trial tercatat sebelum hitungan, dan penulis opsi A dihapus.
- **Tujuan terukur:** Hasil strategi tersimpan di tabel umum append-only (migrasi `0016`), trial dan run ter-commit sebelum keputusan pertama, demo EWMAC sintetis menghasilkan `decisions_digest_sha256` identik lewat tabel baru (swap nol `4d8a41cbfb187fab7305fdf602c0e947de6064db8faff9ae0e7738bfb45132c6`, swap penuh `8ced8ec070372cd93aad1a155b23941f8f324d1b6654dc2c508240365ca1802e`), penulis opsi A dihapus, serta `P0B-06-A8`, `P0B-06-A9`, bagian penyimpanan `P0B-06-A10`, dan sisa `AUD-P0-RESEARCH-26` ditutup.
- **Deliverable:** Migrasi `0016_strategy_storage.sql`, modul penyimpanan strategi di `crates/storage/`, pembaruan `apps/worker/` & demo, test untuk 13 kriteria terima, bukti PoC upgrade v15→v16, uji mutasi ≥ 8, dan laporan `docs/reports/P0B-16.md`.
- **Kriteria terima:**
  1. Upgrade v15→v16 pada DB berisi (BEI/SAKSI/EWMAC opsi A) aman, tabel lama identik, gagal di tengah migrasi roll back utuh ke v15.
  2. Trial dan run ter-commit sebelum keputusan pertama; kill paksa meninggalkan run tanpa hasil dan 0 keputusan.
  3. Konfigurasi sama dijalankan dua kali = 1 trial, 2 run; swap penuh dan nol = 2 trial.
  4. `UPDATE`, `DELETE`, dan `INSERT OR REPLACE` (termasuk `recursive_triggers = OFF` dan `rowid`) ditolak di setiap tabel baru.
  5. `CHECK` pasangan nilai + status + alasan menolak semua kombinasi salah.
  6. Menjalankan ulang: 0 baris keputusan baru; bertahap atau sekaligus: hasil sama.
  7. Isi bentrok untuk kunci sama: ditolak, job `FAILED_PERMANENT`, tidak ada baris sebagian (`P0B-06-A8`).
  8. Event exit tercatat di tabel baru lewat validator domain yang sama; duplikat tidak menambah baris; kegagalan pembuatan event tercatat (`AUD-P0-RESEARCH-26`).
  9. H1 non-sintetis, sebagian atau seluruhnya, ditolak (`non_synthetic_input`) tanpa keputusan tersimpan; fungsi simpan mencocokkan bukti asal data dengan isi dan `finish_attempt` menolak sukses EWMAC tanpa bukti (`P0B-06-A10` bagian penyimpanan).
  10. Demo memberi `decisions_digest_sha256` sama persis untuk swap nol dan swap penuh.
  11. Penulis opsi A tidak ada lagi di kode; DB lama berisi laporan A tetap bisa dibuka dan laporannya tidak dibaca sebagai state.
  12. Keluaran job IDX dan SAKSI serta digest lama tidak berubah.
  13. Jumlah pembacaan H1 per run tidak bertambah menurut jumlah hari keputusan (`P0B-06-A9`), dengan filter point-in-time K-27 di memori yang setara persis.
- **Temuan yang ditutup:** `P0B-06-A8`, `P0B-06-A9`, bagian penyimpanan `P0B-06-A10`, sisa `AUD-P0-RESEARCH-26`.
- **Dependensi:** `B-02` (`P0B-06`), `P0A-18`, `P0A-24` (semua `Selesai`).
- **Prasyarat owner:** Keputusan K-56 sudah diberikan owner.
- **Yang tidak boleh berubah:** `evaluated_research_records`, `saksi_evidence_ledger`, migrasi `0001`–`0015`, rumus strategi (`crates/research/`), Risk/Event, parameter, config, jalur IDX/SAKSI, hash trial (keterbatasan Market Profile forex dicatat di laporan), PRD, ARCHITECTURE, aturan CI.
- **Di luar scope:** Data asli, histori harga, akses Exness, order, kalender, pra-registrasi (`P0B-05`), SAKSI forex (`P0C-01`), API, UI.

## 2. Wajib dibaca

- PRD: `FR-RESEARCH-22`, `FR-RESEARCH-23`, `SP-03`
- ARCHITECTURE: Bab 8.2, `ADR-031`, `ADR-037`
- ROADMAP: `K-44`, `K-46`, `K-49`, `K-54`, `K-55`, `K-56`
- Dev note & operasi: [`2026-12-28-p0b-06-opsi-penyimpanan.md`](../../dev-notes/2026-12-28-p0b-06-opsi-penyimpanan.md), [`P0B-06-audit.md`](../../reports/P0B-06-audit.md), [`db-backup-upgrade.md`](../../operations/db-backup-upgrade.md) Bab 6
- Kode: `crates/storage/src/{ewmac,exit_events,jobs,lib}.rs`, `crates/domain/src/ewmac.rs`, `apps/worker/src/{ewmac_job,runner}.rs`, migrasi `0007`, `0009`, `0012`, `0013`, `0015`
- Temuan terkait: `P0B-06-A8`, `P0B-06-A9`, `P0B-06-A10`, `AUD-P0-RESEARCH-26`

## 3. Keputusan owner yang berlaku

1. **K-56:** `evaluated_research_records` dan isinya tidak disentuh; tidak ada `not_applicable` atau nol pengganti di kolom lama; penulis opsi A dihapus di PR yang sama; laporan A tidak dipindahkan dan tidak dihitung trial; histori asli tetap tertutup sampai `P0B-05`.
2. **Keputusan teknis lead:** 8 tabel umum append-only (`strategy_trials`, `strategy_runs`, `strategy_run_outcomes`, `strategy_decisions`, `strategy_account_decisions`, `strategy_exit_events`, `strategy_exit_event_journal`, `strategy_exit_event_failures`); trigger `BEFORE UPDATE`/`DELETE`/`INSERT` anti-REPLACE; kolom nilai nullable + status (`known`/`not_applicable`/`unknown`) + alasan dengan `CHECK`; jumlah trial SP-03 hanya menghitung konfigurasi unik dengan run non-sintetis; `saksi_evidence_ledger` tidak disentuh dan `P0C-01` ditandai `Migrasi: ya`; hash trial tidak diubah karena Market Profile forex belum ada (`P0A-07`).

## 4. Pekerjaan

### 4.1 Skema dan migrasi `0016_strategy_storage.sql`
Buat 8 tabel umum append-only dengan FK wajib, `CHECK` nilai/status/alasan, desimal kanonis (ADR-031), uang dalam mata uang akun, serta trigger anti-`UPDATE`/`DELETE`/`REPLACE` (termasuk `rowid`).

### 4.2 PoC upgrade v15→v16 lebih dulu
Buktikan upgrade pada DB v15 berisi BEI/SAKSI/EWMAC opsi A dan rollback utuh saat kegagalan disuntikkan di tengah migrasi sebelum menulis penulis baru.

### 4.3 Penyimpanan opsi B, penutupan A8/A9/A10, dan penghapusan opsi A
Hapus penulis/pembaca opsi A; terapkan pembacaan H1 sekali per run dengan filter K-27 di memori (`P0B-06-A9`); commit trial+run sebelum keputusan pertama; commit atomik hasil+`SUCCEEDED` dengan validasi bukti sintetis (`P0B-06-A10`); gagal konflik menjadi `FAILED_PERMANENT` tanpa baris sebagian (`P0B-06-A8`); catat event exit & jurnal lewat `validate_exit_event` (`AUD-P0-RESEARCH-26`); sediakan fungsi hitung trial unik SP-03.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya — upgrade DB v15 berisi data uji (BEI/SAKSI/EWMAC opsi A) ke v16 dan suntikan kegagalan di tengah migrasi untuk membuktikan rollback penuh tanpa mengubah DB v15.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Tidak commit trial+run sebelum keputusan pertama (Bab 9 #2) | Test crash / pre-decision commit |
| M2 | Hapus/longgarkan trigger anti-REPLACE atau `rowid` (Bab 9 #4) | Test append-only 8 tabel |
| M3 | Longgarkan `CHECK` nilai/status/alasan (Bab 9 #5) | Test matrix `CHECK` |
| M4 | Hilangkan dedup idempotent keputusan pada run ulang (Bab 9 #6) | Test rerun & bertahap |
| M5 | Abaikan konflik isi kunci sama atau biarkan job `RUNNING` (Bab 9 #7, A8) | Test konflik isi & `FAILED_PERMANENT` |
| M6 | Lewati `validate_exit_event` atau duplikat exit event menambah baris (Bab 9 #8) | Test event exit & jurnal |
| M7 | Longgarkan cek asal sintetis / izinkan `finish_attempt` meloloskan EWMAC (Bab 9 #9, A10) | Test `non_synthetic_input` & A10 |
| M8 | Muat ulang H1 per hari keputusan (Bab 9 #13, A9) | Test hitung jumlah query H1 per run |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | 13 kriteria terima + FR-RESEARCH-22, FR-RESEARCH-23, SP-03 | PASS |
| B — Design | Batas crate, ADR-031, ADR-037, tanpa sentuh tabel lama | PASS |
| C — PoC | Upgrade v15→v16 + rollback kegagalan di tengah migrasi | PASS |
| D — Implementation | fmt, clippy `-D warnings`, test workspace, Python EWMAC ref, ≥ 8 mutasi KILLED | PASS |
| E — System | Regresi IDX, SAKSI, BEI, demo digest exact match | PASS |
| F — Evidence | `roadmap-status`, `secret-scan`, laporan & `~/aiges/lead/laporan/agy2.md` | PASS |

## 7. Selesai bila

- Semua 13 kriteria terima dan 6 gate `PASS`, CI 4/4 hijau di PR terbuka.
- `P0C-01` diperbarui `Migrasi: ya`, `STATUS.md`, `ROADMAP.md`, `bug_finding.md`, dan `docs/reports/P0B-16.md` diperbarui.
- Status batch menjadi `Review` saat PR dibuka (merge dilakukan auditor).

## 8. Laporan

Task Report 10 bagian ke `docs/reports/P0B-16.md`, plus ringkasan operasional ke `LAPORAN.md`.
