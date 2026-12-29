# Batch P0B-05 — B-11 dokumen pra-registrasi baseline (di-hash sebelum histori dibuka)

| Field | Nilai |
|---|---|
| ID | P0B-05 |
| Status | Selesai |
| Task | B-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | docs/research/preregistration/, crates/domain/, crates/storage/, crates/research/src/ewmac.rs, crates/risk-event/src/tier1.rs, apps/worker/Cargo.toml, apps/worker/src/{ewmac_job,runner,main}.rs, apps/worker/tests/p0b05_preregistration.rs, docs/roadmap/batches/P0B-05-b11-preregistration.md, docs/reports/{P0B-05,bug_finding}.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-05-b11-preregistration |
| Laporan | docs/reports/P0B-05.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-11 dokumen pra-registrasi baseline (di-hash sebelum histori dibuka) dan gerbang kode yang hanya mengizinkan data asli untuk pemakaian maju (`forward`) sesuai pra-registrasi tersebut.
- **Dependensi:** B-01 (`Selesai`), A-01 (`Selesai`), P0B-16 (PR `#136`, `72b5cc6`), P0A-25 (PR `#137`, `301bdec` — `config/venue_calendar.exness_v0_4.toml`, SHA-256 kanonis `f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf`).
- **Keputusan owner/lead:** lihat Bab 3.
- **Kriteria terima:** Kriteria 1–9 (`PROMPT-P0B-05.md`), `P0A-25-A2` (`TAMBAHAN2.md`), serta Kriteria A, B, dan C (`PROMPT-P0B-05-LANJUT.md`).

## 2. Wajib dibaca

- PRD: PRD Bab 12.4–12.5, SP-01 s.d. SP-08, FR-RESEARCH-23
- ARCHITECTURE: ADR terkait opsi B penyimpanan (`0016`)
- ROADMAP: B-11; K-41, K-44, K-46, K-48, K-49, K-51, K-54, K-55, K-56; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait dan [`docs/reports/bug_finding.md`](../../reports/bug_finding.md)

## 3. Keputusan owner dan lead yang berlaku

- **K-41:** profil gap v0.2 dengan `data_cutoff = 2026-12-18` (strictly before `forward_start = 2027-01-04T00:00:00Z`) dikunci versi, SHA-256, sumber, dan waktunya.
- **K-48 S5 / K-49 / K-56:** `historical_evaluation` tetap tertutup (`historical_evaluation_locked`); konfigurasi `swap_mode = full` = `REJECT` (`swap_unit_unverified`); `swap_mode = zero` = trial terpisah berlabel eksploratif; trial data asli unik dihitung untuk SP-03 (termasuk gagal), sintetis tidak.
- **Keputusan lead (29 Des 2026):**
  - `crates/research/src/ewmac.rs` dibuka **hanya** untuk penerimaan bukti asal (`evaluate_ewmac_decision_with_proof` berbagi inti `evaluate_ewmac_decision_core`, nol perubahan rumus/ambang/urutan/alasan/evidence).
  - Tidak ada pintu belakang publik: `verify_with_pinned_preregistration_for_test` dan `verify_preregistered_real_forward_with_h1_cache_for_test` dibalik fitur cargo `test-support` (khusus `[dev-dependencies]`); helper E2E worker `#[cfg(test)]`; field `production_locked` dihapus.
  - Hash `exness_calendar_v0.4` (`f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf`) sudah dikunci sesudah `#137` (`301bdec`) merge; tanggal `[[unverified_date]]` pada rentang timeout ditampilkan sebagai bukti `venue_calendar_unverified` di `opposing_evidence` pada jalur forward data asli (Keputusan #8).
  - Bug **`P0A-25-A2`** (H1 22:00/23:00 pada libur `full_day`) disaring memakai `is_trading_day` tepat sebelum `build_eligible_mid_daily_bars`.

## 4. Pekerjaan

- Dokumen pra-registrasi terkunci: `docs/research/preregistration/ewmac-16-64-v1.toml` (SHA-256 LF `4e6a5d4b41142058247a03335082a4832cc69f473b4e8dad8951a0cabf45ffeb`, dengan `calendar.sha256 = f4a6b16183c2906b91488393a7cdcc54993b5f67dfe9a16b46faef43d96a61bf`) + `.md` ringkas.
- Verifier dan tipe bukti tertutup `PreregisteredForwardOriginProof` (`Copy`, seluruh field private, batas waktu `[in_sample_start, run_end_utc]`) di `crates/domain/src/preregistration.rs`; integrasi `GapProfileAccessMode::PreregisteredRealForward` di `crates/domain/src/config.rs` & `crates/risk-event/src/tier1.rs`.
- Penyimpanan real-forward di `crates/storage/src/ewmac.rs` (`activation_roles` di `strategy_decisions.payload_json`, tanpa migrasi `0017`, `0016` tidak disentuh).
- Jalur riset `evaluate_ewmac_decision_with_proof` di `crates/research/src/ewmac.rs` (berbagi `evaluate_ewmac_decision_core`).
- Wiring worker `apps/worker/src/{ewmac_job,runner,main}.rs` (`--data-purpose`, tanpa flag bypass, `pre_activation_replay` sebelum `2027-01-04T00:00:00Z`, filter `P0A-25-A2`).
- Fitur `test-support` khusus `[dev-dependencies]` di `crates/domain/Cargo.toml`, `crates/storage/Cargo.toml`, dan `apps/worker/Cargo.toml`.

## 5. Test dan uji mutasi

- Unit + doctest `aiges-domain`: `98 passed; 0 failed` + `2/2 compile_fail` doctest pada `PreregisteredForwardOriginProof`.
- Worker internal E2E (`runner::ewmac_job::p0b05_forward_e2e_tests`): 6 test (`poc`, `c4`, `c5`, `c6`, `c7`, `p0a25_a2`).
- Integration test (`apps/worker/tests/p0b05_preregistration.rs`): 6 test (`c1`, `c2`, `c3`, `c8`, `c9`, `ca`).
- Regresi `aiges-research`: `34 passed; 0 failed`; Python `ewmac_reference` (`4/4 OK`) & `saksi_reference` (`38/38 OK` + self-check OK).
- Uji mutasi (15 mutasi: `M1`, `M2a`, `M2b`, `M2c`, `M3`, `M4a`, `M4b`, `M5`, `M6a`, `M6b`, `M7`, `M_A2`, `M_A_ORIGIN`, `M_A_INST_CAL`, `M_A_TIME`): hasil lengkap di [`docs/reports/P0B-05.md`](../../reports/P0B-05.md).

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Kriteria 1–9, `P0A-25-A2`, A, B, C, dan Keputusan #8 (`unverified_date`) dipetakan ke test dan bukti | PASS |
| B — Design | Batas crate terjaga; tanpa pintu belakang di build produksi; `Cargo.lock` tidak berubah | PASS |
| C — PoC | `poc_p0b05_real_labeled_forward_mechanism_e2e` lulus (`PROVEN`, bukti mekanisme) | PASS |
| D — Implementation | fmt, clippy `-D warnings`, test workspace, 15/15 mutasi tertangkap (detail di `P0B-05.md`) | PASS |
| E — System | Regresi seluruh suite workspace, BEI, sintetis (`4d8a41cb...`/`8ced8ec0...`), Python EWMAC & SAKSI | PASS |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan --ref HEAD` lulus | PASS |

## 7. Selesai bila

- Audit independen Critical selesai dan PR di-merge oleh lead/auditor.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui ke `Selesai` sesudah audit & merge selesai.
- Laporan `docs/reports/P0B-05.md` ter-commit.
