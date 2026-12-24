# Batch <ID> — <judul singkat>

| Field | Nilai |
|---|---|
| ID | <ID> |
| Status | Draft |
| Task | <ID task ROADMAP> |
| Risiko | <Critical / High / Low> |
| Mode | <Single / Paralel> |
| Kelas agen | <A / B / C> |
| Touches | <path/, path/file.rs> |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | <tipe>/<id>-<slug> |
| Laporan | docs/reports/<ID>.md |

Prioritas: <P0 jalur kritis / ...> · Kesulitan: <Rendah / Sedang / Tinggi> · Model kelas <X>: <nama model ditentukan owner>

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

## 1. MVP

- **Peran:** (pelaksana; bukan auditor, tidak me-merge PR sendiri)
- **Masalah:**
- **Tujuan terukur:**
- **Deliverable:**
- **Kriteria terima:**
- **Temuan yang ditutup:** (ID di `bug_finding.md`)
- **Dependensi:** (dependensi teknis; semua harus `Selesai` di STATUS)
- **Prasyarat owner:** (tindakan atau keputusan owner; `Tidak ada` bila tidak ada)
- **Yang tidak boleh berubah:**
- **Di luar scope:**

## 2. Wajib dibaca

- PRD: <FR-...>
- ARCHITECTURE: <bab / ADR>
- ROADMAP: <task>
- Kode: <path>
- Temuan terkait: <F-xx>

## 3. Keputusan owner yang berlaku

1. ...

## 4. Pekerjaan

### 4.1 ...

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** <Ya + hipotesis dan prosedur / Tidak + alasan>

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | | |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Setiap FR di scope dipetakan ke test/bukti | NOT RUN |
| B — Design | Batas crate, ADR terkait | NOT RUN |
| C — PoC | (bila ada asumsi teknis yang belum terbukti) | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test (jumlah sebelum/sesudah), semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: BEI (`AIGES_BEI_SAMPLES_DIR`), sintetis T0-17, SAKSI suite Python, A-06, recorder | NOT RUN |
| F — Evidence | Semua klaim berbukti; diff bersih dari secret/data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- ...
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.

## 8. Laporan (Task Report 10 bagian, ke `docs/reports/<ID>.md`)

1. **Identitas task:** task, tujuan, status, scope, SHA dasar `main`, SHA kepala yang diuji, model/sesi pembuat
2. **Temuan awal:** kondisi aktual, implementasi yang ada, yang belum ada, asumsi
3. **Pendekatan teknis:** solusi, alternatif, alasan, dependensi dan risiko
4. **Deliverable MVP:** deliverable, kriteria terima, di luar scope
5. **Bukti PoC:** hipotesis, lingkungan, input dan prosedur, hasil yang diharapkan dan aktual
6. **Hasil validasi:** per gate (verdict, test, expected, actual, bukti, sisa masalah), plus apa yang **tidak** dibuktikan test itu. Gate yang dilewati wajib disertai alasan teknis
7. **Perubahan:** file, apa dan kenapa, test yang dijalankan
8. **Risiko dan keterbatasan:** cacat yang diketahui, asumsi belum terbukti, utang teknis
9. **Penilaian akhir:** verdict, yang terbukti, yang belum terbukti
10. **Task berikutnya yang disarankan:** aksi, alasan, dependensi, otorisasi yang dibutuhkan

Temuan baru: `<ID>-F1`, `<ID>-F2`, dan seterusnya.
