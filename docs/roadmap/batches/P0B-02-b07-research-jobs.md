# Batch P0B-02 — B-07 job research per kelas pasar dan registry tim/peran

| Field | Nilai |
|---|---|
| ID | P0B-02 |
| Status | Siap |
| Task | B-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/domain/src/team.rs, crates/domain/src/lib.rs, crates/storage/src/teams.rs, crates/storage/src/lib.rs, crates/storage/src/migrations.rs, crates/storage/migrations/, apps/worker/, docs/reports/P0B-02.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | ya |
| Paralel dengan | P0A-02, P0A-01 |
| Branch | feat/p0b-02-b07-research-jobs |
| Laporan | docs/reports/P0B-02.md |

Prioritas: P0-B (fondasi tim research dan Bot Engine Manager) · Kesulitan: Sedang · Model kelas B

**Jangan dijalankan bersamaan dengan P0B-01.** Keduanya menyentuh `crates/domain/src/lib.rs`, dan P0B-01 Critical. Paralel hanya dengan P0A-02 atau P0A-01 (P0A-01 tanpa perubahan kode).

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Masalah:** engine host (T0-16) sudah punya job dengan idempotensi, retry, heartbeat, cancel, dan reaper, tetapi belum punya **siapa** yang boleh menjalankan job: registry tim/petugas per kelas pasar, izin, dan penjadwalan menurut ketersediaan pasar.
- **Tujuan terukur:** acceptance FR-BOT-01/02/04/05 untuk bagian P0-B terpenuhi dan teruji.
- **Deliverable:**
  - registry tim (tipe di `domain`, persist di `storage` + migrasi baru);
  - validasi penerimaan job;
  - fungsi murni penjadwalan berdasarkan Market Clock;
  - kontrak laporan bersama untuk tiga kelas pasar;
  - CLI di worker untuk daftar/start/stop/batasi tim;
  - laporan `docs/reports/P0B-02.md`.
- **Dependensi:** T0-16 (Selesai). Market Clock dari A-10 (`Sebagian`) dipakai apa adanya; venue tanpa kalender = `deferred_no_provider`.
- **Yang tidak boleh berubah:** kontrak job T0-16 yang ada, migrasi 0001–0007, dan perilaku daemon untuk job lama.
- **Di luar scope:**
  - isi riset (strategi, Discovery B-03);
  - kebijakan sumber daya Manager final (OD-19, P1);
  - UI;
  - jalur order apa pun.

## 2. Wajib dibaca

- PRD `FR-BOT-01`, `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-05`, Bab 7.4 (worker dipanggil langsung atau lewat controller), `OD-09`, `OD-19`
- ARCHITECTURE Bab 5 (runtime, ADR-030), Bab 4 (batas crate), ADR-037 (migrasi)
- ROADMAP B-07, T0-16, A-10
- Kode: `crates/domain/src/job.rs`, `crates/storage/src/jobs.rs`, `crates/storage/migrations/0003_engine_host.sql`, `apps/worker/src/daemon.rs`, `apps/worker/src/runner.rs`, `crates/domain/src/calendar.rs`
- Temuan terkait: F-30 (job RUNNING saat start dianggap crash). Catat `worker_id`/`team_id` di claim bila menyentuh area itu.

## 3. Keputusan owner yang berlaku

1. Tim research **tidak pernah punya izin order**. Izin bertipe enum tanpa varian order; percobaan memberi izin itu ditolak saat load/registrasi (FR-BOT-01).
2. Job untuk tim yang tidak terdaftar, nonaktif, atau di luar cakupan (kelas pasar/instrumen/venue) **ditolak dan tercatat** (FR-BOT-04).
3. Manager tidak mengirim order, tidak memaksa sinyal, dan tidak melewati Event/Risk. Percobaan melewati lockout/risk ditolak dan tercatat (FR-BOT-02).
4. Pasar tutup → tugas dijadwalkan sebagai evaluasi/persiapan, bukan riset live. Venue `deferred_no_provider` → tidak dianggap buka. Crypto 24/7 hanya bila kalendernya menyatakan begitu, tidak di-hardcode.
5. Laporan antar-tim tanpa alasan, sumber, timestamp, atau hash payload ditolak (FR-BOT-05).

## 4. Pekerjaan

1. **Registry (`team.rs` + migrasi `0008_...`):**
   - identitas, kelas pasar, cakupan instrumen/venue, izin, heartbeat, lifecycle (`registered` / `active` / `paused` / `retired`), versi aturan, batas sumber daya (mis. job bersamaan maksimum);
   - append-only untuk perubahan lifecycle (riwayat tercatat).
2. **Penerimaan job:** validasi tim + cakupan + izin + batas sumber daya sebelum job masuk antrean. Penolakan tercatat beralasan.
3. **Penjadwalan murni:** `schedule(team, venue_clock_state, now) -> Run | PrepareOnly | Defer(reason)`, tanpa jam sistem.
4. **Kontrak laporan bersama:** satu format untuk forex, saham, dan crypto (identitas, versi, expiry, hash payload, alasan prioritas, bukti pendukung/penentang, sumber + timestamp, referensi evidence). Validator menolak laporan yang tidak lengkap.
5. **CLI worker:** `team-register`, `team-list`, `team-start`, `team-stop`, `team-limit`. Output JSON UTF-8.
6. **Pemanggilan langsung (PRD 7.4):** worker yang dipanggil pengguna langsung memakai kontrak input/output dan provenance yang sama seperti lewat controller.

## 5. Test dan uji mutasi

Test wajib:
- tiap aturan di Bab 3;
- skenario pasar tutup → `PrepareOnly`;
- venue tanpa kalender → `Defer`;
- laporan dari tiga kelas pasar memakai format yang sama;
- migrasi baru: fresh, ulang (noop), dan DB versi lebih baru ditolak (pola PoC-09).

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Job untuk tim tak terdaftar diterima | Test penerimaan job |
| M2 | Cek cakupan kelas pasar dihapus | Test cakupan |
| M3 | Venue `deferred_no_provider` dianggap buka | Test penjadwalan |
| M4 | Laporan tanpa hash/sumber diterima | Test validator laporan |
| M5 | Batas job bersamaan diabaikan | Test batas sumber daya |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-BOT-01/02/04/05 (bagian P0-B) dipetakan ke test | NOT RUN |
| B — Design | Batas crate, ADR-030 (inti sinkron), ADR-037 (migrasi baru, lama tidak diubah) | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, M1–M5 tertangkap | NOT RUN |
| E — System | Regresi: engine-host/daemon, service, BEI, sintetis, recorder | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS dan semua mutasi tertangkap.
- B-07 di STATUS dan ROADMAP menjadi `Selesai`, dengan catatan bagian yang menunggu OD-09/OD-19 (P1).
