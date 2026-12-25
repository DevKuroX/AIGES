# Batch P0B-13 — Antrean job tahan attempt basi dan baris rusak

| Field | Nilai |
|---|---|
| ID | P0B-13 |
| Status | Draft |
| Task | T0-16 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/src/jobs.rs, apps/worker/src/daemon.rs, apps/worker/src/runner.rs, apps/worker/src/binance_job.rs, apps/worker/src/main.rs, apps/worker/src/instance_lock.rs, apps/worker/tests/t0_16_engine_host.rs, apps/worker/tests/p0b13_queue.rs, docs/reports/P0B-13.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-12, P0A-13, P0B-10 |
| Branch | fix/p0b-13-queue-robustness |
| Laporan | docs/reports/P0B-13.md |

> **Status Draft.** Definisinya lengkap. Naik ke `Siap` sesudah P0B-11 `Selesai`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Hasil attempt lama tidak bisa menutup attempt baru, dan satu baris rusak tidak menghentikan daemon.
- **Masalah:** `finish_attempt` dan `heartbeat_job` hanya menerima `job_id`. `claim_next_job` dan `reap_stale_jobs` mem-parse semua baris dulu, sehingga satu baris tak terbaca mematikan daemon berulang kali.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-12` (Medium), `AUD-P0-STORAGE-20`, `AUD-P0-WORKER-29` (Low), `P0B-11-A4` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-13.md`.
- **Dependensi:** T0-16 (`Selesai`), P0B-11 (`Selesai` dulu: batas job tim dari `team_id` dipakai di pekerjaan 4).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Payload idempotency (`AUD-P0-STORAGE-19`), prioritas antrean, recorder.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p13: hasil attempt 1 diabaikan dan attempt 2 tetap `RUNNING`.
  2. p15: job sehat tetap diambil, daemon tetap hidup, baris rusak `FAILED` beralasan.
  3. Tiga skenario `WORKER-29` punya test yang gagal sebelum fix.
  4. Test host engine lama tetap lulus.
  5. `submit-job` dengan kunci berawalan `cli-` ditolak sebelum menyentuh DB.

## 2. Wajib dibaca

PRD FR-BOT-05; ARCHITECTURE Bab 5.2; `docs/reports/phase-audit/P0/STORAGE.md` (p13, p15); `verifikasi/WORKER.md` (WORKER-29)

## 3. Keputusan owner yang berlaku

Tidak ada keputusan baru yang dibutuhkan.

## 4. Pekerjaan

1. Pasang p13 dan p15 sebagai test, pastikan gagal dulu.
2. `finish_attempt` dan `heartbeat_job` wajib menerima `attempt_number`. Nomor yang bukan attempt berjalan → `IgnoredLate` atau `false`, tanpa perubahan data dan tanpa laporan tersimpan.
3. Pembacaan antrean memisahkan baris rusak: baris itu ditandai `FAILED` dengan alasan parse, isi mentahnya tidak diubah, dicatat di log, dan job lain tetap berjalan. Berlaku untuk claim, reap, dan pemulihan saat start.
4. Baris rusak yang berstatus `RUNNING` juga ditutup, supaya tidak dihitung aktif selamanya oleh batas job tim.
5. `WORKER-29`: stop yang datang saat engine mulai tidak hilang; `stop-daemon` hanya melapor berhasil bila pemegang lock adalah daemon; lock memakai path DB kanonis sehingga symlink tidak melewatinya.
6. `P0B-11-A4`: `submit-job` menolak kunci berawalan `cli-`. Awalan itu dipakai pemulihan job CLI (`recover_interrupted_cli_research_jobs`).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: daemon nyata bertahan. Prosedur: jalankan binary daemon dengan satu baris `job_type` tak dikenal dan satu job sehat; lampirkan log dan status akhir.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Abaikan `attempt_number` di finish | p13 |
| M2 | Abaikan `attempt_number` di heartbeat | test heartbeat basi |
| M3 | Error parse diteruskan lagi | p15 |
| M4 | Baris rusak dilewati tanpa ditandai | test status baris rusak |
| M5 | Path lock tidak dikanonkan | test symlink |
| M6 | Awalan `cli-` diterima lagi | test kriteria 5 |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-13.md`.
