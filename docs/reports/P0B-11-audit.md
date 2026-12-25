# Laporan Audit — Batch P0B-11 (PR #92)

| Field | Nilai |
|---|---|
| PR | [#92](https://github.com/DevKuroX/AIGES/pull/92) (`fix/p0b-11-b07-admission-wiring` → `main`) |
| SHA dasar | `458918c` |
| Commit diaudit | Putaran 1: `fb63674`. Putaran 2: `cceb483` (kode di `6a51c67`) |
| Fix auditor | Tidak ada; semua fix dikerjakan pembuat batch |
| Auditor | Claude, sesi terpisah dari pembuat batch (sandbox Linux) |
| Tanggal | 25 Des 2026 |
| Keputusan | Putaran 1: dikembalikan. Putaran 2: **Merge (squash)** setelah CI 4 job hijau |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux: 527 lulus di `fb63674`, 532 lulus di `cceb483`, 0 gagal, 1 ignored (sudah ada sebelumnya). Test khusus Windows hanya lewat CI |
| Lint | `clippy -D warnings` dan `fmt` bersih di `cceb483` |
| Lingkup | 18 file, semuanya di `Touches` atau file batch itu sendiri. Migrasi lama tidak berubah, tanpa dependency baru |
| Test lama | Hanya penyiapan yang berubah (daftar tim, `--team`, jenis job di fixture) dan jumlah migrasi 9 → 10. Asersi lain tidak dilonggarkan |
| Status | `roadmap-status` OK. B-07 `Sebagian` (lihat A2) |
| Secret | `secret-scan --ref HEAD`: 0 temuan |
| CI `cceb483` | 4 dari 4 hijau |

## 2. Jalur asli (binary, DB sintetis)

DB dibuat dengan kode `458918c` (skema 0009), lalu dijalankan dengan binary lama dan baru.

| Yang dijalankan | Hasil |
|---|---|
| Tiga `submit-job` tanpa tim terdaftar | Lama: 3 job masuk, 0 audit. Baru: 0 job, 3 audit `team_not_registered` |
| `run-research-baseline` dan `run-saksi-shadow`, lama lawan baru | Riset identik. SAKSI identik kecuali cap waktu proses `received_at` |
| Kunci sama, isi sama / tim beda / `input_refs` beda | Job yang ada dikembalikan / ditolak / ditolak; tiap konflik satu audit `idempotency_conflict` |
| Batas job, kelas pasar, instrumen | Ditolak dengan `reason_code` yang tepat |
| `submit-job` → daemon | `SUCCEEDED`, 5 instrumen, 3 `SIGNAL_CANDIDATE` |
| DB 0009 dengan 3 job riset antre | Naik ke 0010, `integrity_check` ok, 0 pelanggaran foreign key, 65 bar tetap; ketiga job `FAILED` `job_not_admitted` tanpa dijalankan |

## 3. Temuan

### `P0B-11-A1` (Medium) — job CLI yang mati di tengah jalan menahan jatah tim

- **Expected:** perintah riset berikutnya bisa jalan, seperti sebelum PR ini.
- **Actual di `fb63674`:** job `RUNNING` atau `QUEUED` yang tertinggal terus dihitung aktif. Tim dengan batas 1 (nilai bawaan) ditolak `max_concurrent_jobs_exceeded` sampai daemon dinyalakan.
- **Reproduksi:** proses CLI dimatikan paksa pada waktu acak, lalu perintah yang sama dijalankan lagi. `458918c`: 65 dari 65 berhasil. `fb63674`: 0 dari 58 berhasil.
- **Fix:** `6a51c67`, `recover_interrupted_cli_research_jobs` dipanggil sesudah lock didapat dan sebelum submit.
- **Verifikasi di `cceb483`:** 159 dari 159 berhasil (riset 47, SAKSI 112), angka hasil sama dengan run bersih, `integrity_check` ok.

### `P0B-11-A2` (Medium) — B-07 ditulis `Selesai` padahal sebagian modulnya belum dipakai

`schedule_team_work` (FR-BOT-02) dan `SharedTeamReport` (FR-BOT-01, FR-BOT-05) tidak punya pemanggil di luar test, dan belum ada batch yang mengerjakannya. Definisi batch ini, yang ditulis auditor, juga tidak memuatnya. Status sudah dikembalikan ke `Sebagian`. Penyambungannya masih terbuka dan butuh batch.

### `P0B-11-A3` (celah test) — ditutup

Tiga mutasi auditor lolos di `fb63674`; dua ditutup langsung dan satu dikoreksi. Permintaan awal auditor untuk profil `forex` yang sampai ke gerbang tidak mungkin dipenuhi, karena loader hanya menerima `equity`.

### `P0B-11-A4` (Low, terbuka) — awalan kunci `cli-` tidak dilindungi

`submit-job` menerima kunci apa pun. Job antrean yang diberi kunci berawalan `cli-` oleh pengguna akan dibatalkan oleh perintah riset CLI berikutnya (`apps/worker/src/runner.rs` `recover_interrupted_cli_research_jobs`). Usulan: `submit-job` menolak awalan itu. Tujuan: P0B-13.

## 4. Uji mutasi auditor

Semua tertangkap saat test berjalan, bukan saat kompilasi.

| Putaran | Mutasi | Hasil |
|---|---|---|
| 1 | 24 mutasi: M1–M3, M5, M6, M7 (4 field), M10 (dua jalur), M12, M14, M15, M17, M18, dan mutasi tambahan auditor | Tertangkap |
| 1 | Hitung job semua tim; hash v2 tanpa `job_type`; kelas pasar profil ditulis tetap | **Lolos** → A3 |
| 2 | Hitung job semua tim; hash v2 tanpa `job_type`; loader profil dilewati | Tertangkap |
| 2 | Tanpa pemulihan `RUNNING`; tanpa pembatalan `QUEUED`; batalkan semua `QUEUED`; pemulihan sebelum lock | Tertangkap |

Mutasi yang tetap memanggil loader lalu mengembalikan `Equity` adalah mutasi setara selama loader hanya menerima `equity`.

M4, M8, M9, M11, M13, dan M16 tidak diulang auditor; hasilnya dari laporan pembuat.

## 5. Yang tidak dibuktikan auditor

- Regresi E2E dengan data BEI asli. Sampel di sandbox tidak lengkap, jadi hasil itu hanya dari laporan pembuat.
- Suite Rust di Windows di luar CI, dan engine sebagai Windows Service (P0A-13).
- Dua proses membuka DB baru bersamaan (P0B-12).
- Profil pasar selain equity (P0A-07).
