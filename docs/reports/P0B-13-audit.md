# Laporan Audit — Batch P0B-13 (PR #100)

| Field | Nilai |
|---|---|
| PR | [#100](https://github.com/DevKuroX/AIGES/pull/100) (`fix/p0b-13-queue-robustness` → `main`) |
| SHA dasar | `7e91a2e`; digabung dengan `main` `d657cf9` (P0B-10 dan P0B-12 sudah masuk) |
| Commit diaudit | `b3483ef`; kode akhir sesudah fix auditor `622d672` |
| Fix auditor | `dfa85a1` (kode produksi, A1); test di commit yang sama dan dua commit sesudahnya (A3) |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Verifikator | Agen terpisah berkonteks baru, hanya untuk `dfa85a1` (Bab 6) |
| Tanggal | 25 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau di SHA kepala |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux pada `622d672`: 601 lulus, 0 gagal, 1 ignored (sudah ada sebelumnya). Sampel BEI tersedia. Python SAKSI 38/38, `run.py` OK |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | 14 file: 13 di `Touches` ditambah file batch itu sendiri. Tanpa migrasi, tanpa dependency baru. `lib.rs` storage dan `recorder_loop.rs` tidak disentuh |
| Test lama | Hanya menambah argumen nomor attempt dan pemeriksaan `engine.ready`; tidak ada asersi yang dilonggarkan |
| Status | `roadmap-status` OK |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Hasil attempt basi | PASS | Test p13; mutasi M1 dan M2; probe nomor 0, 2, dan 99 saat `RUNNING` diabaikan |
| 2. Baris rusak tidak menghentikan daemon | PASS sesudah A1 | PoC 1. Di `b3483ef` gagal untuk `job_id` bukan UTF-8 |
| 3. Tiga skenario `WORKER-29` | PASS | Test `worker29_*`; mutasi M11, M12, M13, auditor 5 dan 6 |
| 4. Test host engine lama | PASS | Suite penuh |
| 5. Awalan `cli-` ditolak | PASS | Mutasi M6 |
| 6. Riset CLI dengan baris rusak | PASS | Test mencocokkan angka (5 instrumen, 3 kandidat); mutasi M10 |
| 7. Jatah tim | PASS | Test `teams` dan test daemon asli dengan batas 1 |

## 3. Jalur asli (binary `aiges-worker` pada `622d672`, DB file)

| Yang dijalankan | Hasil |
|---|---|
| 8 baris rusak (jenis job, scope, waktu, tipe kolom, `job_id` bukan UTF-8, `job_id` `NULL`, attempt habis, `RUNNING` rusak) dan satu job sehat | Job sehat `SUCCEEDED`, daemon hidup, 8 baris `FAILED` beralasan, 8 baris log |
| `kill -9` saat job `RUNNING`, 6 kali, lalu dinyalakan lagi | 6 job `SUCCEEDED` di attempt 2, 0 attempt terbuka, 0 laporan ganda |
| Start lalu `stop-daemon` seketika, 60 kali | 60 dari 60 berhenti sesudah stop exit 0; 21 stop yang datang terlalu awal ditolak |

## 4. Uji mutasi

Semua gagal saat test berjalan, bukan saat kompilasi.

| Mutasi | Hasil |
|---|---|
| M1, M2, M6, M8, M10, M11, M12, M13, M14 | Tertangkap |
| Auditor 1: karantina menimpa attempt yang sudah tertutup | **Lolos**, tertangkap sesudah A3 |
| Auditor 2: awalan kunci tidak peka huruf | Tertangkap |
| Auditor 3: alasan karantina tidak disimpan | **Lolos**, tertangkap sesudah A3 |
| Auditor 4: `cancel_requested` tidak dibersihkan | Tertangkap |
| Auditor 5: daemon hanya mengunci `data_dir` | Tertangkap |
| Auditor 6: job CLI membuka DB lewat path yang diketik | **Lolos**, tertangkap sesudah A3 |

M3, M4, M5, M7, dan M9 tidak diulang auditor; hasilnya dari laporan pembuat.

## 5. Temuan

### `P0B-13-A1` (Medium) — `job_id` bukan UTF-8 mematikan daemon — diperbaiki

- **Expected:** baris ditandai `FAILED` seperti baris rusak lain (batch Bab 4 butir 3 menyebut `job_id` bisa rusak).
- **Actual di `b3483ef`:** panic `invalid UTF-8` di `quarantine_unreadable_active_jobs_in_tx`. Fungsi itu dipanggil saat start, jadi daemon mati lagi setiap dinyalakan.
- **Akar masalah:** konversi `ValueRef` ke `Value` milik rusqlite memakai `expect` untuk teks.
- **Fix `dfa85a1`:** byte dibaca langsung, dan attempt dicari lewat `rowid` job.
- **Test:** `job_id_with_invalid_utf8_is_quarantined_without_panic`, gagal sebelum fix dan lulus sesudahnya.

### `P0B-13-A2` (Low, terbuka) — attempt berikutnya sudah ada

Job `QUEUED` yang terbaca, tetapi baris `job_attempts` untuk nomor berikutnya sudah ada, membuat `claim_next_job` gagal dengan `UNIQUE constraint failed` dan daemon berhenti. Engine sendiri tidak pernah membuat keadaan ini. Kasus ini di luar definisi baris rusak di batch, jadi definisinya tidak diperluas auditor.

### `P0B-13-A3` (celah test) — ditutup

Tiga mutasi auditor yang lolos di Bab 4 ditutup dengan `quarantine_keeps_closed_attempts_and_stores_the_reason` dan `lock_for_db_returns_the_canonical_database_path`.

### `P0B-13-A4` (Low, terbuka) — `job_id` dengan spasi di ujung

Ditemukan verifikator; reproduksinya di Bab 6. Sudah ada sebelum fix auditor. Sama seperti A2, engine tidak pernah menulis baris seperti ini, dan baris itu masih bisa di-parse sehingga di luar definisi baris rusak di batch.

### Catatan

Untuk job `QUEUED`, hasil dengan nomor 0 atau nomor yang lebih besar dari `attempt_count` tetap menjadi error. Pemanggil asli selalu mengirim nomor attempt yang dipegangnya, jadi ini tidak terjangkau.

## 6. Verdict verifikator (`dfa85a1`, disalin utuh)

> **Verdict: YES**, dfa85a1 is safe to merge at 622d672 as far as this commit goes. I found no regression against its parent, and one older gap outside this diff (see Defect).
>
> **What I ran** (`-p aiges-storage --lib` only)
> 1. `jobs::` at HEAD: 26 passed, 0 failed. Same result again after cleanup.
> 2. Production hunk reversed, tests kept: it compiles, 25 passed, 1 failed. `job_id_with_invalid_utf8_is_quarantined_without_panic` panics at run time (`jobs.rs:228`, `invalid UTF-8: Utf8Error`).
> 3. 12 temporary probes: 12/12 pass at HEAD. On the reversed code 8 pass and 4 fail, all 4 with that same panic. My first run had 6 failures caused by a probe setup mistake (the comparison job was itself a bad active row); I fixed the probe and reran both versions.
>    - **job_id kinds**, QUEUED and RUNNING: text, empty, NULL, integer, real, blob, embedded NUL, invalid UTF-8. Only the 5 contract columns change. The open attempt closes with the same reason; closed attempts and a near-identical job's open attempt stay untouched. Kinds that did not panic before behave the same on both versions. Integer and real are stored as text because the column is TEXT.
>    - **Invalid UTF-8 in each of 18 text columns**, through claim, reap, recover and the CLI cancel: both bad rows FAILED, no open attempts left, no marker content in `error_message`.
>    - **SQLite error forced in the changed attempts UPDATE**: propagated from claim, reap and recover, and rolled back.
>
> **Defect (older, identical on the reversed code, not caused by this commit):** a job_id with leading or trailing space is not quarantined, because `JobId::new` trims it (`crates/domain/src/job.rs:72`). Repro: with foreign_keys off, set a QUEUED row's job_id to `' job-x'`, turn them on, call `claim_next_job`. It returns `FOREIGN KEY constraint failed` and the row stays QUEUED, so each claim fails while it is the chosen candidate. If RUNNING, reap reports it reaped and recover skips it, but it stays RUNNING. This breaks "one bad row never makes claim fail"; I only reached it by editing the DB directly. Suggested fix: treat a stored job_id that differs from its parsed form as unreadable.
>
> **Not checked:** the rest of the PR, the real daemon binary, Windows, clippy/fmt, other crates, and whether JSON parse errors can echo `scope_json` text into the reason. The worktree is clean at 622d672 and nothing was committed or pushed.

## 7. Yang tidak dibuktikan auditor

- PoC 1 sampai 3 di Windows. Yang ada di Windows hanya suite test lewat CI; test symlink hanya jalan di Unix.
- Engine sebagai Windows Service (P0A-13).
- Attempt basi yang masih berjalan tidak dihentikan, hanya hasilnya yang diabaikan (di luar scope batch).
- Listrik padam dan disk penuh.
