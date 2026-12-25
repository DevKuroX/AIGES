# Batch P0B-13 — Antrean job tahan attempt basi dan baris rusak

| Field | Nilai |
|---|---|
| ID | P0B-13 |
| Status | Berjalan |
| Task | T0-16 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/storage/src/jobs.rs, crates/storage/src/teams.rs, apps/worker/src/daemon.rs, apps/worker/src/runner.rs, apps/worker/src/main.rs, apps/worker/src/instance_lock.rs, apps/worker/src/recorder_runner.rs, apps/worker/tests/t0_16_engine_host.rs, apps/worker/tests/b07_job_admission.rs, apps/worker/tests/p0b13_queue.rs, docs/reports/P0B-13.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-12, P0A-13, P0B-10, P0B-12 |
| Branch | fix/p0b-13-queue-robustness |
| Laporan | docs/reports/P0B-13.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1. Rujukan kode diperiksa pada `2e436d4`.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Hasil attempt lama tidak bisa menutup attempt baru, dan satu baris rusak tidak menghentikan daemon.
- **Masalah:**
  - `finish_attempt` dan `heartbeat_job` hanya menerima `job_id`.
  - `load_jobs_by_status` mem-parse semua baris dulu, jadi satu baris tak terbaca membuat `reap_stale_jobs` dan `claim_next_job` gagal dan daemon keluar berulang kali. `recover_interrupted_running_jobs` punya cacat yang sama.
  - Jalur CLI riset ikut mati: `recover_interrupted_cli_research_jobs` memanggil `list_jobs`, yang mem-parse semua baris termasuk yang sudah selesai. Menandai baris rusak `FAILED` saja tidak memperbaikinya.
- **Temuan yang ditutup:** `AUD-P0-STORAGE-12` (Medium), `AUD-P0-STORAGE-20`, `AUD-P0-WORKER-29` (Low), `P0B-11-A4` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-13.md`.
- **Dependensi:** T0-16 (`Selesai`), P0B-11 (`Selesai`; batas job tim dihitung dari `jobs.team_id`).
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Payload idempotency (`AUD-P0-STORAGE-19`), prioritas antrean, perilaku rekaman recorder, memperbaiki isi baris rusak, dan menghentikan attempt basi di tengah jalan (yang diabaikan hanya hasil dan heartbeat-nya; dua eksekutor pada satu DB dicegah `InstanceLock`).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, kontrak K-24, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. p13: hasil attempt 1 diabaikan dan attempt 2 tetap `RUNNING`. Laporan attempt 1 tidak tersimpan. Hasil attempt 1 yang datang saat job sudah kembali `QUEUED` juga diabaikan, bukan error.
  2. p15: job sehat tetap diambil, daemon tetap hidup, baris rusak `FAILED` beralasan. Berlaku untuk baris `QUEUED` dan `RUNNING`, di claim, reap, dan pemulihan saat start.
  3. Tiga skenario `WORKER-29` punya test yang gagal sebelum fix.
  4. Test host engine lama tetap lulus.
  5. `submit-job` dengan kunci berawalan `cli-` ditolak sebelum menyentuh DB: exit code bukan 0 dan file DB tidak dibuat.
  6. `run-research-baseline` dan `run-saksi-shadow` tetap berjalan saat DB berisi baris job rusak berstatus apa pun.
  7. Baris rusak milik tim tidak lagi memakai jatah `max_concurrent_jobs`.

## 2. Wajib dibaca

PRD FR-BOT-05; ARCHITECTURE Bab 5.1, 5.2; `docs/reports/phase-audit/P0/STORAGE.md` (p13, p15); `docs/reports/phase-audit/P0/verifikasi/WORKER.md` (N8, N9); `docs/reports/P0B-11-audit.md` (A4); `crates/storage/src/jobs.rs`, `apps/worker/src/daemon.rs`, `apps/worker/src/instance_lock.rs`

## 3. Keputusan owner yang berlaku

Tidak ada keputusan baru yang dibutuhkan. K-24 final dan tidak disentuh.

## 4. Pekerjaan

1. Pasang p13 dan p15 sebagai test, pastikan gagal dulu.
2. **Attempt.** `finish_attempt` dan `heartbeat_job` wajib menerima `attempt_number`. Nomor yang bukan attempt berjalan → `IgnoredLate` atau `false`, tanpa perubahan data dan tanpa laporan tersimpan. Pemeriksaannya di dalam transaksi `IMMEDIATE` yang sama, sebelum cek "bukan RUNNING". `finish_job_result` dan `JobRuntime::checkpoint` mengirim `attempt_count` dari kontrak job yang mereka pegang. Pemanggil lain hanya test (`jobs.rs`, `teams.rs`).
3. **Baris rusak.** Satu fungsi storage memeriksa baris `QUEUED` dan `RUNNING` satu per satu. Rusak berarti: tipe kolom salah, isi tidak bisa di-parse menjadi `JobContract`, atau baris `QUEUED` dengan `attempt_count >= max_attempts` (`transition_to_running` menolaknya dan daemon ikut berhenti).
   - Baris ditandai `FAILED`: `error_class` `PERMANENT`, `error_message` `unreadable_job_row: <alasan>`, `finished_at` = sekarang, `cancel_requested` = 0. Kolom lain tidak diubah.
   - Alamati baris dengan `rowid`, karena `job_id` sendiri bisa rusak atau `NULL`.
   - Attempt yang masih terbuka ditutup `FAILED_PERMANENT` dengan alasan yang sama.
   - Claim, reap, dan pemulihan saat start memanggil fungsi ini di dalam transaksinya, supaya satu baris rusak tidak pernah menggagalkan ketiganya.
   - Versi publiknya mengembalikan daftar baris yang baru ditandai. Daemon memanggilnya sebelum pemulihan dan di awal tiap putaran, lalu menulis satu baris log per job: `job_id`, status lama, alasan. Isi payload tidak ditulis ke log. Tipe baris itu tidak perlu diekspor dari `crates/storage/src/lib.rs`: file itu milik P0B-12 yang berjalan bersamaan (K-32), jadi jangan disentuh.
   - Error SQLite sungguhan (DB terkunci, disk) tetap diteruskan, tidak dianggap baris rusak.
4. Baris rusak berstatus `RUNNING` ikut ditutup, supaya tidak dihitung aktif selamanya oleh `count_active_team_jobs`.
5. **Pemulihan CLI.** `recover_interrupted_cli_research_jobs` tidak lagi memakai `list_jobs`. Pakai query khusus baris `QUEUED` yang empat huruf pertama kuncinya tepat `cli-` (peka huruf; `LIKE` di SQLite tidak peka huruf). `list_jobs` tetap gagal pada baris rusak.
6. **Stop saat engine mulai** (`WORKER-29`). Sekarang stop yang ditulis di antara `InstanceLock::acquire` dan `clear_stale_stop_file` terhapus, padahal `stop-daemon` melapor berhasil.
   - Tambah lock kedua, misalnya `engine.ready`, yang diambil **sesudah** stop file lama dibersihkan dan dilepas saat loop selesai. Artinya: pemegangnya mendengarkan `engine.stop`.
   - Yang mengambilnya: daemon dan recorder, karena keduanya membaca `engine.stop`. Job CLI sekali jalan tidak.
   - `stop-daemon` menulis stop file dan melapor berhasil hanya bila `engine.ready` dipegang. Bila hanya `engine.lock` yang dipegang: exit code bukan 0, pesan bahwa pemegangnya bukan daemon atau masih mulai, dan tidak ada stop file.
   - Jangan membaca isi `engine.lock` untuk mengenali pemegangnya: lock Windows membuat file itu tidak terbaca proses lain.
   - `is_held` mengambil lock sebentar untuk mengecek. Supaya cek itu tidak menggagalkan engine yang sedang mulai, `acquire` mencoba ulang singkat (total paling lama 200 ms) sebelum menyatakan lock dipegang.
7. **Path kanonis** (`WORKER-29`). `lock_for_db` di `main.rs` mengunci folder dari path DB kanonis dan membuka DB lewat path kanonis itu juga, supaya folder `raw/` ikut DB aslinya. DB belum ada → kanonkan foldernya. Symlink yang menunjuk file yang tidak ada → error. Daemon dan recorder: bila folder kanonis DB berbeda dari `data_dir`, kunci keduanya. Teks `input_refs` tidak berubah, karena ikut hash v2.
8. `P0B-11-A4`: `submit-job` menolak kunci berawalan `cli-` sebagai langkah pertama, sebelum DB dibuka. Awalan itu satu konstanta yang dipakai bersama `cli_idempotency_key` dan pemulihan CLI.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: daemon nyata bertahan. Prosedur, dengan binary dan DB file:

1. Isi DB dengan satu baris `QUEUED` ber-`job_type` tak dikenal, satu baris `RUNNING` dengan `scope_json` rusak, dan satu job sehat. Jalankan daemon; lampirkan log dan status akhir. Bandingkan dengan binary sebelum fix.
2. Matikan daemon dengan paksa (`kill -9` atau `taskkill /F`) saat job berjalan, jalankan lagi. Tidak ada attempt ganda atau baris yang tertahan.
3. Jalankan daemon lalu `stop-daemon` seketika, 60 kali. Setiap `stop-daemon` yang exit 0 harus diikuti daemon yang berhenti.

Langkah 1–3 cukup di Linux. Pengulangan di Windows dibuktikan CI; bila tidak, tulis `NOT PROVEN`.

**Test tambahan:** p15 untuk tiap jenis kerusakan (jenis job, JSON scope, waktu, tipe kolom, `attempt_count` habis); kolom lain baris rusak tetap sama byte demi byte; baris rusak `RUNNING` milik tim bercap 1 → job tim berikutnya diterima; lock dan stop recorder lewat `run_price_recorder_with` dengan `connect_provider` yang memeriksa lock lalu mengembalikan error. `recorder_loop.rs` milik P0A-12, jangan disentuh. Test symlink `#[cfg(unix)]`.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Abaikan `attempt_number` di finish | p13 |
| M2 | Abaikan `attempt_number` di heartbeat | test heartbeat basi |
| M3 | Error parse diteruskan lagi | p15 |
| M4 | Baris rusak dilewati tanpa ditandai | test status baris rusak |
| M5 | Path lock tidak dikanonkan | test symlink |
| M6 | Awalan `cli-` diterima lagi | test kriteria 5 |
| M7 | Hasil basi saat job `QUEUED` kembali menjadi error | test kriteria 1 bagian `QUEUED` |
| M8 | Hanya baris `QUEUED` yang diperiksa | test baris `RUNNING` rusak |
| M9 | Attempt terbuka tidak ditutup | test attempt baris rusak |
| M10 | Pemulihan CLI kembali memakai `list_jobs` | test kriteria 6 |
| M11 | `engine.ready` diambil sebelum stop file lama dibersihkan | test stop saat mulai |
| M12 | `stop-daemon` kembali memeriksa `engine.lock` | test lock dipegang job CLI |
| M13 | Recorder tidak mengambil `engine.ready` | test recorder |
| M14 | Baris `attempt_count` habis tidak dianggap rusak | test p15 varian itu |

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
