# Batch P0B-20 — bukti di kartu sinyal

| Field | Nilai |
|---|---|
| ID | P0B-20 |
| Status | Selesai |
| Task | B-02 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/ewmac_job.rs, apps/worker/tests/p0b05_preregistration.rs, apps/worker/tests/p0b16_strategy_storage.rs, docs/roadmap/batches/P0B-20-card-evidence.md, docs/reports/P0B-20.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-20-card-evidence |
| Laporan | docs/reports/P0B-20.md |

Prioritas: P0 jalur kritis (sebelum penilaian akun forward tersimpan append-only) · Kesulitan: Rendah · Model kelas A: ditentukan owner

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

> Catatan risiko: prompt tugas menyebut risiko High, tetapi ROADMAP Bab 4.9 mengklasifikasikan task B-02 sebagai Critical · Single · A dan `aiges-audit roadmap-status` menolak batch yang risikonya lebih rendah dari task-nya. Header mengikuti ROADMAP (Critical · Single · A); perubahan kodenya kecil.

## 1. MVP

- **Peran:** Rust engineer yang mengubah sesedikit mungkin. PR dibuka sesudah #140 (`P0B-05`) masuk `main`; merge oleh lead.
- **Masalah:** `evaluate_accounts_for_candidate` di `apps/worker/src/ewmac_job.rs` mengirim `supporting_evidence: vec![]` dan `opposing_evidence: vec![]` ke `SignalCardSignal`, sehingga `crates/risk-event/src/signal_card.rs` bagian "9. Alasan" menulis `unavailable` walau keputusan risetnya punya bukti (`P14-08-F1`).
- **Tujuan terukur:** kartu sinyal setiap penilaian akun memuat bukti pendukung dan penentang yang sama persis dengan keputusan risetnya, untuk keputusan baru (`step.record`) dan keputusan tersimpan yang dinilai belakangan (`existing_dec`).
- **Deliverable:** penerusan dua daftar bukti ke `card_signal` di kedua pemanggil, test kriteria 1–2, konstanta digest demo diperbarui, bukti PoC pembanding DB sebelum/sesudah.
- **Kriteria terima:**
  1. Kartu keputusan baru memuat bukti yang sama dengan keputusannya (`P14-08-F1`). Test baru `p0b20_criterion1_new_decision_card_carries_decision_evidence`.
  2. Sama untuk keputusan tersimpan yang dinilai belakangan oleh trial kedua (`P14-08-F1`). Test baru `p0b20_criterion2_stored_decision_second_trial_card_carries_evidence` (swap penuh lalu swap nol).
  3. Semua isi lain identik sebelum/sesudah: jumlah baris, `signal_id`, verdict, ukuran, alasan (`K-53`). Keluaran skrip PoC.
  4. Jalankan ulang job yang sama tidak menambah atau mengubah baris (`K-24`). Test yang ada tetap lulus.
- **Temuan yang ditutup:** `P14-08-F1` menjadi `FIXED_PENDING_VERIFICATION`.
- **Dependensi:** P0B-05 (#140) — branch dikerjakan di atas `origin/feat/p0b-05-b11-preregistration` lalu dipindahkan ke `main` sesudah #140 merge.
- **Prasyarat owner:** Tidak ada.
- **Yang tidak boleh berubah:** rumus, ambang, dan alasan EWMAC; `crates/research/`; `crates/risk-event/`; skema DB; kontrak API; layar; dokumen pra-registrasi; isi `config/`; verdict atau ukuran keputusan.
- **Di luar scope:** perubahan bukti di riset/risk-event, skema, API, UI, konfigurasi.

## 2. Wajib dibaca

- PRD: Bab 7.10 Signal Card, `FR-UX-01`.
- ARCHITECTURE: Bab 6.2.
- ROADMAP: B-02.
- Kode: `apps/worker/src/ewmac_job.rs`, `crates/risk-event/src/signal_card.rs`.
- Temuan terkait: `P14-08-F1`.

## 3. Keputusan owner yang berlaku

K-53 (isi lain identik), K-24 (idempotensi/job sama), K-56 (penyimpanan opsi B append-only). Keputusan teknis: meneruskan `&[EvidenceItem]` dari `EwmacDecisionRecord` ke `evaluate_accounts_for_candidate`; daftar kosong tetap menjadi `unavailable` dengan alasan yang ada.

## 4. Pekerjaan

### 4.1 Bukti di kedua jalur

- Tambah parameter `supporting_evidence: &[EvidenceItem]` dan `opposing_evidence: &[EvidenceItem]` pada `evaluate_accounts_for_candidate`.
- Isi `SignalCardSignal` dengan `supporting_evidence.to_vec()` dan `opposing_evidence.to_vec()`.
- Pemanggil 1 (`existing_dec`): kirim `&existing_dec.supporting_evidence` dan `&existing_dec.opposing_evidence`.
- Pemanggil 2 (`step.record`): kirim `&step.record.supporting_evidence` dan `&step.record.opposing_evidence` sesudah penambahan bukti kalender bila ada.

### 4.2 Test dan konstanta

- Dua test baru di `apps/worker/tests/p0b16_strategy_storage.rs` memeriksa `signal_card_json` dan `proposal_json.card` untuk kedua jalur; daftar kosong harus tetap `unavailable` dengan alasan lama.
- Test `d8_real_v04_production_locked_surfaces_unverified_dates_in_evidence` di `apps/worker/src/ewmac_job.rs` kini juga memeriksa bukti penentang non-kosong (`venue_calendar_unverified`) pada kartu.
- Perbarui konstanta digest demo di `p0b05_preregistration.rs` dan `p0b16_strategy_storage.rs` (`ZERO` `229d5f32...`, `FULL` `a97e9b9e...`).

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Jalankan `ewmac_synthetic_demo` sebelum dan sesudah perubahan; bandingkan `payload_json` semua baris `strategy_decisions` dan `strategy_account_decisions` dengan skrip Python. Gagal bila ada beda di luar `rationale.supporting_evidence` dan `rationale.opposing_evidence` pada kartu.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kosongkan bukti pendukung (`supporting_evidence: vec![]`) | `p0b20_criterion1` dan `p0b20_criterion2` |
| M2 | Kosongkan bukti penentang (`opposing_evidence: vec![]`) | `d8_real_v04_production_locked_surfaces_unverified_dates_in_evidence` |
| M3 | Kembalikan `vec![]` hanya di jalur keputusan tersimpan (`existing_dec`) | `p0b20_criterion2` |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Setiap kriteria terima dipetakan ke test/bukti | PASS — kriteria 1–4, test baru dan PoC |
| B — Design | Batas crate, ADR terkait; tanpa perubahan skema/API | PASS |
| C — PoC | Pembanding DB sebelum/sesudah | PASS — 65 keputusan identik; 16 penilaian hanya beda di bukti kartu |
| D — Implementation | fmt, clippy `-D warnings`, test terkait + suite penuh, 3 mutasi tertangkap | PASS — fmt bersih, clippy exit 0, test terkait lulus, M1–M3 `KILLED`; suite penuh exit 0 |
| E — System | Regresi suite penuh; CI 4/4 | PASS lokal (suite penuh exit 0); CI menunggu |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Kriteria 1–4 PASS dan 3 mutasi tertangkap.
- `P14-08-F1` menjadi `FIXED_PENDING_VERIFICATION`.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0B-20.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).

## 8. Laporan (Task Report 10 bagian, ke `docs/reports/P0B-20.md`)

Laporan 10 bagian sesuai [`_TEMPLATE.md`](_TEMPLATE.md) ada di [`docs/reports/P0B-20.md`](../../reports/P0B-20.md).
