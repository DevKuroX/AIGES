# Batch P0A-12 — Klien Exness: 401/1001 dan jeda permintaan

| Field | Nilai |
|---|---|
| ID | P0A-12 |
| Status | Siap |
| Task | A-07 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/data/src/providers/exness/client.rs, crates/data/src/providers/exness/rate_limiter.rs, docs/reports/P0A-12.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-11, P0B-12, P0B-13, P0A-11, P0A-13 |
| Branch | fix/p0a-12-exness-client-pacing |
| Laporan | docs/reports/P0A-12.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Backfill panjang tidak berhenti permanen karena jam, dan tidak memicu HTTP 429.
- **Masalah:** Satu job `ETHUSD` gagal permanen pada 401 kode 1001 dengan selisih jam −974 ms dan laporan `auth_1001_retries=0`. Terpisah dari itu, run tanpa jeda memicu 61 dan 62 kali 429, sedangkan run dengan jeda 0. Pembatas di kode belum punya jeda antar permintaan.
- **Temuan yang ditutup:** `P0A-03-F2` (Medium), `P0A-04-F2` (Medium), `F-33` (Low)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-12.md`.
- **Dependensi:** A-06 (`Selesai`).
- **Prasyarat owner:** Untuk Gate C: PC menyala, Tailscale aktif, dan kredensial demo di Windows Credential Manager. Coding tidak menunggu ini.
- **Di luar scope:** Endpoint selain GET, adapter dan registrasi instrumen, perubahan headroom 0,75, saham (`P0A-04-F1`).
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Ada test yang gagal sebelum fix dan mereproduksi kegagalan `P0A-03-F2`. Bila tidak bisa direproduksi, `P0A-03-F2` tetap terbuka dan verdict bagian itu `INCONCLUSIVE`.
  2. Dengan jam tiruan, tidak ada dua permintaan lebih rapat dari jeda minimum, termasuk permintaan pertama sesudah diam.
  3. Dua 401/1001 berturut-turut dari selisih jam pulih; 401 kode lain gagal pada percobaan pertama.
  4. `F-33` ditautkan ke `P0A-03-F2` hanya bila buktinya sama.

## 2. Wajib dibaca

`docs/reports/P0A-03.md` (F2), `docs/reports/P0A-04.md` (F2 dan butir 8); ARCHITECTURE Bab 7.7; dokumen resmi Exness untuk kode 1001

## 3. Keputusan owner yang berlaku

Tidak ada keputusan baru yang dibutuhkan.

## 4. Pekerjaan

1. **Reproduksi dulu.** Penyebab `auth_1001_retries=0` belum diketahui. Uji minimal dua dugaan dengan server tiruan: (a) `code` datang sebagai teks atau bersarang sehingga `is_auth_1001_timestamp_error` tidak mengenalinya; (b) dua 401 berturut-turut karena retry hanya menunggu 10 ms dengan jam yang sama, dan hitungannya hilang saat job gagal. Tulis mana yang terbukti.
2. Perbaiki sesuai penyebab yang terbukti. Bila jam terbukti berperan, geser timestamp tanda tangan memakai header `Date` dari server, dengan batas geser yang tertulis dan dicatat di log. Jam di data tidak ikut digeser.
3. 401 dengan kode lain tetap gagal langsung. Retry tetap terbatas.
4. Pembatas: jeda minimum per operasi dan global = `window / effective_limit`, dihitung dari batas yang dikembalikan `GET /limits`.
5. Pesan kegagalan membawa jumlah retry dan 429, supaya hitungan tidak hilang.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis: jeda menghilangkan 429 pada beban nyata. Prosedur: di PC, minimal 346 permintaan candle berurutan (jumlah yang sama dengan P0A-04), catat jumlah 429 dan 401. Bila Exness tidak terjangkau, Gate C `BLOCKED`.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Hapus jeda per operasi | test jeda operasi |
| M2 | Hapus jeda global | test jeda global |
| M3 | Retry semua 401 | test 401 kode lain |
| M4 | Geser jam tanpa batas | test batas geser |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-12.md`.
