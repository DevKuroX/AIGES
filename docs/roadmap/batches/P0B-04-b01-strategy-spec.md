# Batch P0B-04 — B-01 spesifikasi tertulis strategi awal

| Field | Nilai |
|---|---|
| ID | P0B-04 |
| Status | Selesai |
| Task | B-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | docs/PRD.md, docs/research/strategies/, docs/reports/P0B-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md, docs/roadmap/batches/P0B-06-b02-strategy-impl.md, docs/roadmap/batches/P0B-08-b03-market-discovery.md, docs/roadmap/batches/P0B-09-b05-event-gate-profile.md, docs/roadmap/batches/P0C-01-c01-fill-model.md, docs/roadmap/batches/P0C-02-c02-portfolio-sim.md, docs/roadmap/milestones/P0-B_RESEARCH_BASELINE.md |
| Migrasi | tidak |
| Paralel dengan | P0A-23 |
| Branch | feat/p0b-04-b01-strategy-spec |
| Laporan | docs/reports/P0B-04.md |

> Batch dokumen. Coding EWMAC tidak dimulai dari batch ini.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-01 spesifikasi tertulis strategi awal. Isi task dan acceptance ada di ROADMAP (B-01) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** A-01, A-05, A-06 (semula M-P0-A; K-16)
- **Keputusan owner yang dibutuhkan:** — (P-01 s.d. P-10 diputuskan di K-49). `OD-17` untuk spesifikasi strategi dan `OD-21` sudah ditutup (K-48)
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: OD-17, OD-21, FR-RESEARCH-05, FR-RISK-15
- ARCHITECTURE: ARCHITECTURE Bab 9, ADR-034
- ROADMAP: B-01; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- **K-48 (27 Des 2026):** S1–S9 dikunci sebagai hipotesis v1. `OD-17` ditutup untuk spesifikasi strategi, `OD-21` ditutup. Teks lengkap: [catatan S1–S9](../../dev-notes/2026-12-27-s1-s9-opsi-strategi.md) Bagian E.
- **Dua klarifikasi S2:** batas `mid ± 0,25 × ATR` adalah harga beli maksimum atau jual minimum dan boleh langsung terisi; ambang `0,000001` berlaku pada forecast ternormalisasi.
- **S5:** model swap histori diputuskan di P0B-05. **S7:** rumus Discovery dikerjakan di P0B-08. Keduanya tidak menahan batch ini.
- **S9:** uji mutasi diganti R1–R4 oleh pemeriksa independen, hanya untuk batch ini.
- Bar harian: K-26. Versi harga: K-27. Pair dan sumber histori: `OD-01`.
- **Urutan kerja (owner, 27 Des 2026):** spesifikasi ini, lalu validasi R1–R4, baru coding EWMAC. Lulus implementasi teknis tidak berarti strategi punya edge.
- **K-49 (28 Des 2026):** P-01 s.d. P-10 dikunci; P-06 dan P-10 dengan revisi owner. PR batch ini tidak di-merge sebelum R1–R4 semuanya `PASS`.
- **K-50 (28 Des 2026):** usulan audit `P0B-04-A1` s.d. `-A5` disetujui owner ([`P0B-04-audit.md`](../../reports/P0B-04-audit.md) Bab 6). `A6` dan `A7` mengikuti `K-48 S3` serta requirement yang sudah ada (`SAKSI-C02`, `SAKSI-C09`, `SAKSI-C11`, `FR-RESEARCH-22`). Spesifikasi diperbaiki; audit ulang `91a34c3` R4 masih `FAIL` (`P0B-04-A8` s.d. `-A13`).
- **K-51 (28 Des 2026):** keputusan owner atas `P0B-04-A8` s.d. `-A12`, `T1`, dan `T2` (termasuk `A13` dari `SAKSI-C09`); menyelaraskan `PRD` v0.23 (`SAKSI-C01`, `C02`, `C09`, `C12`, `FR-EVENT-03`), `ROADMAP` v1.43, dan spesifikasi EWMAC v1 tanpa mengubah teks `K-48`–`K-50`. Audit ulang `b93f142`: R1–R3 `PASS`, R4 `FAIL` menurut aturan lama (`P0B-04-A14` s.d. `-A16`).
- **K-52 (28 Des 2026):** R4 hanya gagal untuk temuan yang menahan menurut K-52; temuan lain dicatat ke batch pemiliknya. Menurut aturan ini R4 `PASS` ([audit](../../reports/P0B-04-audit.md) Bab 11).

## 4. Pekerjaan

1. Tulis spesifikasi [`ewmac-16-64-v1.md`](../../research/strategies/ewmac-16-64-v1.md). Setiap baris `LOCKED` merujuk keputusan owner atau requirement yang menyatakannya.
2. Masukkan dua klarifikasi S2 ke aturan arah dan batas harga entry.
3. Aturan yang tidak disebut K-48 ditulis terpisah (P-01 s.d. P-10) dan dikunci sesudah owner memutuskannya (K-49). Tidak boleh ada `PROPOSED` tersisa.
4. Yang masih `UNVERIFIED` tetap berlabel begitu dan tidak menjadi syarat lulus.
5. Muat semua unsur `FR-RESEARCH-05`: pembentukan, konfirmasi, invalidasi, parameter, kondisi tidak berlaku, horizon, dan data.
6. Tandai proposal lama sebagai digantikan, dan rapikan sebutan `OD-17`/`OD-21` yang kedaluwarsa di file batch P0B-08 dan milestone P0-B.
7. Serah terima ke P0B-05 (hash) dan P0B-06 (implementasi), termasuk perubahan syarat mulai P0B-06 (K-49).

**Larangan:** membuka histori harga, memilih parameter dari hasil, mengubah kode atau config, dan mengisi ambang `OD-08`.

## 5. Pemeriksaan pengganti uji mutasi

Pengecualian uji mutasi disetujui owner khusus batch ini (K-48 S9). R1–R4 dikerjakan pemeriksa di sesi berbeda dari penulis, dan semuanya wajib `PASS` sebelum batch `Selesai`. Satu saja gagal: spesifikasi diperbaiki, lalu yang terdampak diperiksa ulang.

| # | Pemeriksaan | Cara | Gagal bila |
|---|---|---|---|
| R1 | Dasar setiap baris `LOCKED` | Buka rujukannya satu per satu dan cocokkan nilainya | Rujukan tidak menyatakan aturan itu, nilainya berbeda, atau masih ada `PROPOSED` |
| R2 | Angka bisa diulang | Jalankan tiga skrip di Lampiran proposal; hitung ulang Bab 7 spesifikasi | Ada angka yang berbeda |
| R3 | Tidak ada angka dari histori harga | Telusuri asal setiap parameter | Ada parameter yang dipilih dari harga atau hasil pasar |
| R4 | Aturan bisa dihitung tanpa tafsiran | Tulis perhitungan sendiri hanya dari spesifikasi, lalu uji pada deret buatan: pergantian arah, tepat di ambang, bar `GAP`, bar ke-300, SL, timeout, biaya di batas, satuan swap tidak diketahui, dan dua akun dengan satu akun ditolak | Pemeriksa harus menebak satu aturan pun (sejak K-52: hanya bila temuannya menahan menurut K-52) |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait, kontrak data | NOT RUN |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | NOT RUN |
| D — Implementation | Tidak ada kode. Diganti R1–R4 (K-48 S9): audit awal `a870731` R1–R3 `PASS`, R4 `FAIL` ([audit](../../reports/P0B-04-audit.md)). Audit ulang `91a34c3`: R1 baris yang berubah `PASS`, R4 `FAIL`. Audit ulang `b93f142` (`K-51`): R1–R3 `PASS`, R4 `FAIL` menurut aturan lama, `PASS` menurut K-52 | PASS |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | NOT RUN |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P0B-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
