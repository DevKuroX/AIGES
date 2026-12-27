# Batch P0B-04 — B-01 spesifikasi tertulis strategi awal

| Field | Nilai |
|---|---|
| ID | P0B-04 |
| Status | Draft |
| Task | B-01 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | docs/research/strategies/, docs/reports/P0B-04.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-23 |
| Branch | feat/p0b-04-b01-strategy-spec |
| Laporan | docs/reports/P0B-04.md |

> **Status Draft.** Batch ini memetakan pekerjaan ke depan agar seluruh jalur 0→live terlihat. Isinya baru kerangka. Auditor melengkapi Bab 3–5 (keputusan owner, pekerjaan rinci, mutasi) dan memvalidasi `Touches` serta `Paralel dengan` saat dependensinya hampir selesai, lalu status naik ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** B-01 spesifikasi tertulis strategi awal. Isi task dan acceptance ada di ROADMAP (B-01) dan PRD (§2); tidak disalin ke sini.
- **Dependensi (harus `Selesai` di STATUS):** A-01, A-05, A-06 (semula M-P0-A; K-16)
- **Keputusan owner yang dibutuhkan:** OD-17 (spesifikasi final; arah EWMAC 16/64), OD-21
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md).

## 2. Wajib dibaca

- PRD: OD-17, OD-21, FR-RESEARCH-05, FR-RISK-15
- ARCHITECTURE: ARCHITECTURE Bab 9, ADR-034
- ROADMAP: B-01; milestone [`milestones/P0-B_RESEARCH_BASELINE.md`](../milestones/P0-B_RESEARCH_BASELINE.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

- Bar harian: K-26 (penegasan owner sedang diminta). Jalur pembuktian pertama: `OD-01`. EWMAC 16/64 harian: kandidat baseline (`OD-17`, arah 18 Des 2026).
- 25 Des 2026, **APPROVED WITH LIMITATIONS**: proposal boleh masuk repo; parameter strategi dan penguncian fase belum disetujui.
- Proposal dan status tiap parameter (`LOCKED`, `PROPOSED`, `UNVERIFIED`): [`ewmac-16-64-proposal.md`](../../research/strategies/ewmac-16-64-proposal.md).

**Batch ini tetap `Draft`.** Yang menahannya:

| Yang terbuka | Dari siapa |
|---|---|
| Konfirmasi tertulis setiap baris `PROPOSED` (Bab 3.2 proposal) dan definisi biaya (Bab 4 proposal, `OD-21`) | Owner |
| Bukti swap-free, model swap estimasi untuk histori, dan konfigurasi swap utama | Owner; bukti lewat akun demo, lalu akun real sebelum live |
| Pengecualian uji mutasi (Bab 5) dan butir mutasi di Gate D | Owner |
| Sisa `OD-17`: rumus Discovery, keluarga sinyal, lima lapisan | Owner |

## 4. Pekerjaan

Dikerjakan sesudah semua baris di Bab 3 tertutup:

1. Ubah proposal menjadi spesifikasi berversi `ewmac-16-64-v1.md` di folder yang sama. Setiap parameter merujuk keputusan owner yang mengonfirmasinya; tidak ada baris `PROPOSED` tersisa.
2. Estimasi yang masih `UNVERIFIED` tetap berlabel begitu dan tidak menjadi syarat lulus.
3. Spesifikasi memuat semua unsur `FR-RESEARCH-05`: pembentukan, konfirmasi, invalidasi, parameter, kondisi tidak berlaku, horizon, dan data.
4. Serahkan daftar parameter ke B-11 untuk diberi hash.

**Larangan:** membuka histori harga, memilih parameter dari hasil, mengubah kode, atau mengisi ambang `OD-08`.

## 5. Test dan uji mutasi

Batch ini hanya dokumen, jadi tidak ada kode untuk dimutasi. README mewajibkan uji mutasi untuk batch Critical; **pengecualian ini usulan dan butuh persetujuan owner** sebelum batch naik ke `Siap`. Usulan gantinya, pemeriksa independen:

| # | Pemeriksaan |
|---|---|
| R1 | Setiap baris `LOCKED` punya rujukan keputusan owner atau requirement yang benar-benar menyatakannya |
| R2 | Skrip di Lampiran proposal dijalankan ulang dan angkanya sama |
| R3 | Tidak ada angka yang berasal dari histori harga |
| R4 | Aturan entry, exit, SL, timeout, dan biaya bisa dihitung tanpa tafsiran tambahan |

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
- Laporan `docs/reports/P0B-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
