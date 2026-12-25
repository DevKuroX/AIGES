# Batch P0B-11 — B-07 penutup: gerbang penerimaan job di antrean dan kunci job kembar

| Field | Nilai |
|---|---|
| ID | P0B-11 |
| Status | Berjalan |
| Task | B-07 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/domain/src/job.rs, crates/storage/migrations/, crates/storage/src/migrations.rs, crates/storage/src/jobs.rs, crates/storage/src/teams.rs, crates/storage/src/lib.rs, crates/storage/src/integrity_tests.rs, apps/worker/src/main.rs, apps/worker/src/daemon.rs, apps/worker/src/runner.rs, apps/worker/src/binance_job.rs, apps/worker/tests/t0_16_engine_host.rs, apps/worker/tests/t0_18_service.rs, apps/worker/tests/saksi_shadow_job.rs, apps/worker/tests/json_contract.rs, apps/worker/tests/b07_job_admission.rs, docs/reports/P0B-11.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | P0A-12, P0A-13, P0B-10 |
| Branch | fix/p0b-11-b07-admission-wiring |
| Laporan | docs/reports/P0B-11.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

**Gabungan (25 Des 2026):** memuat P0B-15 lama (isi payload idempotency). Task-nya sama (B-07), fungsi dan filenya sama, dan tanpa bagian itu job tim lain dengan kunci yang sama akan dianggap job yang sudah ada.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Job riset hanya bisa masuk antrean lewat tim yang terdaftar, aktif, dan berizin (FR-BOT-04). Penolakan selalu tercatat.
- **Masalah:** `admit_research_job` (`crates/storage/src/teams.rs:349`) tidak punya pemanggil di luar test. Reproduksi 24 Des 2026: DB tanpa tim, `submit-job --job-type run_research_baseline --requester nobody-registered` tiga kali dengan key berbeda menghasilkan 3 job `QUEUED` dan 0 baris `job_admission_audit`.
- **Temuan yang ditutup:** `P0B-02-A2` (High), `AUD-P0-WORKER-21` (Low), `AUD-P0-STORAGE-19` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0B-11.md`.
- **Dependensi:** T0-16 (`Selesai`). Dependensi lama ke B-02 dihapus: dua jenis job riset sudah ada.
- **Prasyarat owner:** Tidak ada. PoC memakai DB sementara.
- **Di luar scope:** Mengubah siklus status job, token attempt (P0B-13), pemeriksaan ulang tim saat job diambil, UI, dan jalur order.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Reproduksi di atas dengan `--team nobody-registered`: 3 ditolak, 0 baris di `jobs`, 3 baris audit `team_not_registered`. Tanpa `--team`: perintah gagal dengan pesan yang menyebut `--team`, 0 baris di `jobs`, dan tidak ada baris audit karena tidak ada tim yang bisa dicatat.
  2. Tim paused, salah kelas pasar, salah venue, di luar cakupan instrumen, atau tanpa izin ditolak dengan `reason_code` yang tepat.
  3. Dua proses mengirim bersamaan ke tim ber-batas 1: tepat satu diterima.
  4. Key, payload, cakupan, dan versi input sama mengembalikan `job_id` dan status job yang ada, tanpa job baru dan tanpa baris audit baru.
  5. Job ingest, backfill, dan verifikasi berperilaku sama seperti sebelumnya, kecuali isi `scope` (kriteria 14) dan pemeriksaan key (kriteria 7).
  6. DB versi 0009 berisi job lama naik versi tanpa kehilangan baris.
  7. Untuk baris v2: key sama dengan pasar, instrumen, tim, atau `input_refs` berbeda → `IdempotencyConflict`, tidak ada job baru, dan job yang ada tidak berubah. Untuk job riset ada tepat satu baris audit `rejected` dengan `idempotency_conflict`. Terbukti juga lewat CLI: key sama, `--team` berbeda, dua tim aktif.
  8. Job lama (`job-contract-v1`) yang dikirim ulang dengan jenis, parameter, dan `input_refs` sama tetap dikenali, tidak menjadi konflik. `input_refs` berbeda → konflik.
  9. Isi yang sama dengan urutan field JSON, instrumen, atau `input_refs` berbeda tetap dianggap sama.
  10. Dua proses mengirim key yang sama bersamaan. Isi sama: satu job, keduanya mendapat `job_id` yang sama. Isi berbeda: satu job, pengirim lainnya mendapat `IdempotencyConflict`. Berlaku untuk `submit_job` dan fungsi penerimaan baru.
  11. Pemeriksaan atau penulisan yang gagal di tengah (mis. insert audit atau insert job ditolak DB) → error, tidak ada job baru, job yang ada tidak berubah, dan tidak ada baris audit `admitted` yang tertinggal. Baris dengan `contract_version` yang tidak dikenal → error selain `IdempotencyConflict`, bukan dianggap sama.
  12. Jalur asli lewat binary: tim aktif bercakupan `*` → `submit-job` → job ber-`team_id` dan tepat satu baris audit `admitted` → daemon menyelesaikannya `SUCCEEDED` dengan angka hasil yang sama seperti sebelum perubahan. `run-research-baseline` dan `run-saksi-shadow` juga lewat gerbang: tim tak terdaftar ditolak, tim aktif berhasil dengan angka yang sama.
  13. Job riset lama yang antre dengan `team_id` `NULL` diakhiri daemon tanpa dieksekusi.
  14. `scope.market` sesuai aturan Bab 4 butir 9 untuk EURUSD dan EURGBP (`forex`), BTCUSD Exness (`crypto`), simbol Binance (`crypto`), job BEI (`idx_equity`), serta XAUUSD dan SOLUSD Exness (`unclassified`). Job backfill EURUSD punya `scope.instruments` = `["EURUSD"]`.

## 2. Wajib dibaca

PRD FR-BOT-01, 02, 04, 05; ARCHITECTURE Bab 5.2, ADR-037; `docs/reports/P0B-02.md`; test p14 di `docs/reports/phase-audit/P0/STORAGE.md`; `crates/domain/src/team.rs`

## 3. Keputusan owner yang berlaku

K-6 (migrasi DB = Critical, kelas A). K-24, **final** (25 Des 2026):

| Kondisi | Perilaku wajib |
|---|---|
| Key baru | Job diterima dan dibuat |
| Key sama, isi sama | Tidak ada job duplikat; referensi dan status job yang ada dikembalikan |
| Key sama, isi berbeda | Ditolak dengan error konflik |
| Pemeriksaan gagal | Tidak ada job yang dibuat atau diubah |

"Key baru" untuk job riset tetap harus lolos gerbang tim (kriteria 1 dan 2).

**Cakupan key (rancangan auditor, bukan bagian teks K-24):** satu key berlaku untuk satu database engine, seperti sekarang (`jobs.idempotency_key` `UNIQUE`). Key yang sama dari peminta atau tim lain tidak pernah diam-diam dianggap job yang sama bila isinya berbeda; hasilnya error konflik. `requester` hanya teks bebas dari CLI, jadi tidak dipakai sebagai pemisah key. Bila isinya sama persis dan hanya `requester` yang berbeda, job yang ada dikembalikan.

**Pengecualian baris lama (rancangan auditor, bukan teks K-24):** untuk baris `job-contract-v1`, pasar, instrumen, dan tim tidak dibandingkan, karena CLI lama selalu menulis `idx_equity`, `[]`, dan `research` apa pun isi job-nya. Jadi key lama yang dikirim ulang dengan tim lain mengembalikan job lama, tanpa job baru. Job riset lama yang masih antre akan diakhiri `job_not_admitted`; kirim ulang dengan key baru.

## 4. Pekerjaan

1. Tulis dulu test yang gagal untuk reproduksi di atas.
2. Migrasi baru (nomor bebas berikutnya, saat ini 0010): kolom `jobs.team_id` yang boleh `NULL`, merujuk `research_teams`, plus indeks `(team_id, status)`. Baris lama tetap `NULL`; jangan diisi tebakan.
3. `JobType` menyatakan izin yang dibutuhkan lewat `match` tanpa cabang `_`: `RunResearchBaseline` → `RunResearch`, `RunSaksiShadow` → `EvaluateSaksi`, tiga jenis lain → tidak lewat gerbang.
4. Fungsi penerimaan baru di storage. Dalam **satu** transaksi `IMMEDIATE`: cek idempotency, hitung job `QUEUED`+`RUNNING` tim dari tabel `jobs`, `validate_job_admission`, tulis audit, lalu insert job dengan `team_id`. Penolakan meng-commit baris audit tanpa job. Konflik key pada job riset juga dicatat di audit sebagai `rejected` dengan `reason_code` `idempotency_conflict` (konstanta di `teams.rs` storage), lalu fungsi mengembalikan `IdempotencyConflict`. Error lain me-rollback semuanya. `team_id` adalah argumen fungsi ini, bukan field baru di `NewJob` atau `JobScope`, karena test di luar `Touches` membangun kedua struct itu. Pemanggil tidak lagi memberi angka job aktif.
5. `submit_job` menolak jenis job yang wajib lewat gerbang, supaya tidak ada jalan pintas.
6. CLI `submit-job`, `run-research-baseline`, dan `run-saksi-shadow` menerima `--team`, wajib untuk job riset (`InvocationMode::DirectUser`). Kelas pasar diambil dari config Market Profile. Venue memakai konstanta `BEI_VENUE`, karena kedua job hanya membaca data BEI (config profil belum punya venue). Kedua job menilai semua instrumen di DB, jadi instrumennya `["*"]`; hanya tim bercakupan `*` yang lolos. Penolakan keluar dengan exit code bukan 0 dan `reason_code`.
7. Daemon: job riset dengan `team_id` `NULL` (antrean lama) diakhiri dengan attempt `FAILED_PERMANENT` (status job `FAILED`) dan alasan `job_not_admitted`, tidak dieksekusi.
8. Test lama yang mengirim job riset lewat jalur tanpa tim boleh disesuaikan **hanya** pada penyiapannya: daftarkan dan aktifkan tim, tambahkan `--team`, atau ganti jenis job di fixture antrean umum. Asersinya tidak dilonggarkan. Yang diketahui kena: `t0_18_service.rs`, `saksi_shadow_job.rs`, `t0_16_engine_host.rs`, fixture di `jobs.rs` dan `integrity_tests.rs`, dan jumlah migrasi di `crates/storage/src/lib.rs`.
9. `WORKER-21`: `scope.market` diturunkan dari isi job. Semua job BEI `idx_equity`; provider Binance `crypto`; provider Exness tanpa panggilan jaringan, berurutan: `exness_forex_registration` berhasil → `forex`, lalu `classify_instrument(simbol, None)` = `CryptoCfd` → `crypto`; selain itu `unclassified`. Keterbatasan: simbol enam huruf yang tidak ada di daftar kode non-fiat/logam akan terbaca `forex`; tulis di laporan. Perubahan aturan ini sesudah batch ini wajib menaikkan versi kontrak job, karena `scope.market` ikut di hash. `scope.instruments` untuk `BackfillProviderBars` berisi satu nilai `instrument` dari parameternya; `IngestBei` dan `VerifyReproducibility` tetap `[]`. Untuk ketiga jenis non-riset, `--team` ditolak dengan pesan yang jelas, `scope.team` tetap `research`, dan `team_id` `NULL`.
10. `STORAGE-19` (K-24): naikkan `JOB_CONTRACT_VERSION` ke `job-contract-v2`. Hash v2 memuat jenis job, parameter, `scope.market`, `scope.instruments` (diurutkan), `scope.team`, dan `input_refs` (diurutkan). `requester`, `role`, dan prioritas tidak ikut. Saat key sudah ada, bandingkan memakai rumus versi baris yang tersimpan: baris v1 dengan hash v1 ditambah `input_refs` yang tersimpan (diurutkan), baris v2 dengan hash v2. Pasar, instrumen, dan tim di baris v1 tidak dibandingkan (Bab 3, pengecualian baris lama); tulis keterbatasan ini di laporan. Untuk baris v1, kedua hash di pesan `IdempotencyConflict` dihitung dari hash v1 ditambah `input_refs` terurut supaya terlihat berbeda; hash itu tidak disimpan. Versi yang tidak dikenal → error. Baris lama tidak ditulis ulang, dan rumus `job_id` (`aiges-job-v1`) tidak berubah supaya baris lama tetap ditemukan. Hash memakai JSON kanonik yang sudah ada (`canonical_json_string`). Kedua jalur CLI sekarang menulis tetap `team: "research"` (`main.rs:807`, `runner.rs:1842`): untuk job riset `scope.team` = `team_id` dan `scope.instruments` = `["*"]`, dan fungsi penerimaan mengembalikan `ValidationError` bila berbeda, tanpa job dan tanpa baris audit. Hash v2 disimpan di kolom `payload_hash_sha256` yang sudah ada. Pindahkan p14 (`STORAGE.md`) ke fungsi penerimaan baru, karena `submit_job` menolak job riset (butir 5), lalu buat satu test per field: pasar, instrumen, tim, `input_refs`. Test field instrumen memakai job non-riset (`BackfillProviderBars`) lewat `submit_job`; p14 di fungsi penerimaan memakai `["*"]` dan hanya membedakan tim dan `input_refs`.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: gerbang berlaku di binary nyata, bukan hanya di unit test. Prosedur: jalankan reproduksi lewat CLI + daemon di DB sementara, sebelum dan sesudah fix; lampirkan keluaran dan isi tabel.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Lewati `validate_job_admission` | test tim tak terdaftar |
| M2 | Hitung job aktif di luar transaksi | test `while_other_writer_commits` |
| M3 | Hitung hanya `RUNNING` | test batas job |
| M4 | Audit tidak ditulis saat ditolak | test audit |
| M5 | `submit_job` menerima job riset | test jalan pintas |
| M6 | Daemon menjalankan `team_id` `NULL` | test antrean lama |
| M7 | Hapus satu field dari hash v2, diulang untuk pasar, instrumen, tim, dan `input_refs` | test per field |
| M8 | Bandingkan baris v1 dengan hash v2 | test job lama |
| M9 | `scope.team` kembali ditulis tetap `"research"` | test CLI dua tim |
| M10 | Cek key di luar transaksi | test `while_other_writer_commits` dengan key sama (kriteria 10) |
| M11 | Tulis audit di luar transaksi job | test insert job gagal (kriteria 11) |
| M12 | Baris v1 dibandingkan tanpa `input_refs` | test job lama, `input_refs` berbeda |
| M13 | Hapus pengurutan instrumen atau `input_refs` | test urutan (kriteria 9) |
| M14 | Versi kontrak tidak dikenal dibandingkan dengan hash v2 | test versi tidak dikenal: baris berisi sama dengan hash v2 yang benar, hanya `contract_version` diganti (kriteria 11) |
| M15 | Konflik key tidak dicatat di audit | test audit konflik (kriteria 7) |
| M16 | Audit ditulis saat job yang ada dikembalikan | test kriteria 4 |
| M17 | Pemeriksaan `scope.team` = `team_id` dihapus | test scope berbeda |
| M18 | `scope.market` kembali ditulis tetap `idx_equity` | test kriteria 14 |

M2 dan M10 ditangkap secara deterministik dengan `while_other_writer_commits` (`integrity_tests.rs`): penulis lain menyisipkan job lalu commit. Test dua proses tetap ada sebagai bukti jalur asli, di DB yang sudah termigrasi; pembukaan DB baru secara bersamaan adalah P0B-12.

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0B-11.md`.
