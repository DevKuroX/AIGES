# Batch P0B-11 — B-07 penutup: gerbang penerimaan job di antrean

| Field | Nilai |
|---|---|
| ID | P0B-11 |
| Status | Draft |
| Task | B-07 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | crates/storage/migrations/, crates/storage/src/migrations.rs, crates/storage/src/jobs.rs, crates/storage/src/teams.rs, apps/worker/src/main.rs, apps/worker/src/daemon.rs, docs/reports/P0B-11.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | — |
| Branch | feat/p0b-11-b07-admission-wiring |
| Laporan | docs/reports/P0B-11.md |

> **Status Draft.** Dibuat dari audit PR #64. Dilengkapi auditor saat P0B-06 (job research pertama) hampir selesai, lalu naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5.

**Dari audit fase P0:** Attempt lama tidak boleh menutup attempt baru (`AUD-P0-STORAGE-12`); dua proses yang membuka DB baru bersamaan harus sama-sama berhasil (`AUD-P0-STORAGE-14`); satu baris antrean rusak tidak boleh menghentikan daemon (`AUD-P0-STORAGE-20`). Owner memutuskan isi payload idempotency (`AUD-P0-STORAGE-19`). Tutup juga `AUD-P0-WORKER-21`, `AUD-P0-WORKER-29`, dan `AUD-P0-STORAGE-25`. Tutup `AUD-P0-STORAGE-29` dan `-30`.

## 1. MVP

- **Masalah:** P0B-02 membuat registry tim, `validate_job_admission`, dan `admit_research_job` beserta audit append-only, tetapi gerbang itu belum dipanggil di jalur `submit-job`/daemon. Jumlah job aktif per tim juga masih diberikan oleh pemanggil, karena tabel `jobs` belum punya `team_id`. Akibatnya FR-BOT-04 ("job di luar cakupan ditolak sebelum masuk antrean") belum berlaku di jalur nyata.
- **Tujuan terukur:**
  - setiap job research yang masuk antrean wajib lolos `admit_research_job`; yang ditolak tidak pernah masuk `jobs`;
  - `team_id` tercatat di `jobs` (migrasi baru);
  - jumlah job aktif per tim dihitung dari `jobs` (status `QUEUED`/`RUNNING`), bukan dari pemanggil.
- **Dependensi (harus `Selesai` di STATUS):** B-02 (job research pertama, batch P0B-06).
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance FR-BOT-04 dan FR-BOT-02 di jalur `submit-job` dan daemon; job lama non-research tidak berubah perilakunya.

## 2. Wajib dibaca

- PRD: FR-BOT-01, FR-BOT-02, FR-BOT-04, FR-BOT-05
- ARCHITECTURE: Bab 5 (ADR-030), ADR-037
- ROADMAP: B-07; laporan `docs/reports/P0B-02.md`
- Kode: `crates/domain/src/team.rs`, `crates/storage/src/teams.rs`, `crates/storage/src/jobs.rs`, `apps/worker/src/main.rs`, `apps/worker/src/daemon.rs`

## 3. Keputusan owner yang berlaku

_Diisi saat batch naik ke Siap._

## 4. Pekerjaan

_Diisi saat batch naik ke Siap._

## 5. Test dan uji mutasi

_Diisi saat batch naik ke Siap._ Minimal: submit job research untuk tim tak terdaftar / di luar cakupan / melebihi batas → tidak masuk `jobs` dan tercatat di `job_admission_audit`.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-BOT-02/04 di jalur nyata dipetakan ke test | NOT RUN |
| B — Design | Batas crate, ADR-037 (migrasi baru) | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi daemon/service/engine-host, BEI, sintetis | NOT RUN |
| F — Evidence | `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS; B-07 di STATUS dan ROADMAP menjadi `Selesai`.
- Laporan `docs/reports/P0B-11.md` ter-commit.
