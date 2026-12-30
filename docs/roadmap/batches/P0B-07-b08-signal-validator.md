# Batch P0B-07 — B-08 validator anti-lookahead, dedup, umur sinyal

| Field | Nilai |
|---|---|
| ID | P0B-07 |
| Status | Siap |
| Task | B-08 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/research/src/validator.rs, crates/research/src/lib.rs, crates/storage/src/ewmac.rs (pembaca saja), apps/worker/src/main.rs, apps/worker/tests/p0b07_signal_validator.rs, docs/reports/bug_finding.md, docs/reports/P0B-07.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0b-07-b08-signal-validator |
| Laporan | docs/reports/P0B-07.md |

> **Status Siap** (lead, 30 Des 2026, K-57). Dependensi B-02 `Selesai`.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-08 validator anti-lookahead, dedup, umur sinyal. Isi task dan acceptance ada di ROADMAP (B-08) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** B-02
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: FR-RESEARCH-04, FR-RESEARCH-10
- ARCHITECTURE: ARCHITECTURE Bab 9
- ROADMAP: B-08; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-49 (histori harga tetap tertutup), K-48 dan K-51 (spesifikasi EWMAC, "satu kesempatan per pergantian" `P-06`), K-56 (data sintetis atau forward yang terdaftar), K-57 (parameter EWMAC tidak berubah selama forward).

Angka umur maksimum dan cooldown **tidak dikarang**. Untuk EWMAC keduanya sudah ada di spesifikasi: masa berlaku = `expiry_utc` kandidat, cooldown = satu kesempatan per `reversal_id`. Strategi tanpa aturan tertulis ditolak `validator_rule_missing`.

## 4. Pekerjaan

1. Modul murni `crates/research/src/validator.rs`: masukan berupa keputusan riset, waktu setiap data yang dipakai, waktu pemeriksaan, dan riwayat sinyal yang sudah diterima. Tidak membaca jam sistem atau DB.
2. Hasil per sinyal: `ACCEPTED`, `REJECTED_LOOKAHEAD`, `REJECTED_STALE`, `REJECTED_DUPLICATE`, `REJECTED_COOLDOWN`, beserta alasan yang bisa dicatat. Urutan pemeriksaan tetap dan look-ahead selalu lebih dulu.
3. **Look-ahead:** semua bar, kuotasi, event, dan keputusan gerbang yang dipakai sudah tersedia (`known_at`, bukan waktu bar) pada waktu keputusan, dan bar pemicunya sudah tutup. Waktu tidak diketahui = ditolak. Termasuk keputusan gerbang yang umurnya melewati waktu keputusan (`AUD-P0-RESEARCH-06`, bagian umur).
4. Pemeriksa baca-saja atas keputusan yang sudah tersimpan (`strategy_decisions` dan run terkait) lewat subcommand `validate-signals`: exit bukan nol bila ada pelanggaran, laporan per sinyal.
5. **Tidak** disambungkan ke jalur `run-ewmac` di batch ini. Digest EWMAC sintetis dan keputusan forward harus tetap identik.

## 5. Test dan uji mutasi

- PoC lebih dulu: satu bar dengan `known_at` 1 detik sesudah waktu keputusan ditemukan pada DB sintetis buatan `run-ewmac`; DB yang bersih memberi 0 pelanggaran.
- Property test: menggeser `known_at` data mana pun ke sesudah waktu keputusan selalu ditolak; menambah data masa depan yang tidak dipakai tidak mengubah hasil.
- Batas: `known_at` tepat sama dengan waktu keputusan, kedaluwarsa tepat pada `expiry_utc`, sinyal kembar beda urutan masuk, `reversal_id` sama pada instrumen berbeda.
- Salinan DB demo forward (baca-saja, disiapkan lead) diperiksa; hasilnya dilaporkan apa adanya.
- Mutasi: pakai waktu bar sebagai ganti `known_at`; `<` menjadi `<=` pada tiap batas; lewati kuotasi; lewati gerbang; dedup tanpa instrumen; cooldown diabaikan; waktu kosong dianggap lolos; exit nol saat ada pelanggaran.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0B-07.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
