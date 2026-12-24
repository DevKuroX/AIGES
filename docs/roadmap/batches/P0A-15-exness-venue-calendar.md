# Batch P0A-15 — Listing Exness menemukan kalender venue-nya

| Field | Nilai |
|---|---|
| ID | P0A-15 |
| Status | Siap |
| Task | A-10 |
| Risiko | High |
| Mode | Paralel |
| Kelas agen | B |
| Touches | crates/data/src/recorder.rs, apps/worker/tests/exness_venue_calendar.rs, docs/reports/P0A-15.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-11, P0B-12, P0B-13, P0A-11, P0A-13, P0B-10 |
| Branch | fix/p0a-15-exness-venue-calendar |
| Laporan | docs/reports/P0A-15.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas B sebagai pelaksana. Bukan auditor, tidak me-merge PR sendiri.
- **Tujuan:** Hari libur forex menghasilkan `LOCKOUT`, bukan `WARNING`, untuk listing Exness.
- **Masalah:** Listing memakai venue `EXNESS_OTC` (`adapter.rs:38`), kalender memakai `EXNESS:<simbol>` (`recorder.rs:36`). Kalender tidak ditemukan, jadi 25 Des hanya `WARNING`.
- **Temuan yang ditutup:** `AUD-P0-DATA-14` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-15.md`.
- **Dependensi:** A-06 (`Selesai`). Wajib selesai sebelum B-05 dan B-02.
- **Prasyarat owner:** Tidak ada.
- **Di luar scope:** Pemakaian di jalur riset Exness (B-02, B-05), kalender ekonomi (OD-06), perubahan listing_id, saham.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. 25 Des EURUSD: Market Clock `HOLIDAY`/tutup dari kalender, bukan `deferred_no_provider`.
  2. Hari kerja biasa tetap `OPEN` pada jam buka.
  3. BTCUSD tidak ikut libur forex.
  4. `listing_id` dan digest tidak berubah.

## 2. Wajib dibaca

PRD FR-EVENT-01, 02, 07; ARCHITECTURE 7.1, 10.4; `docs/reports/phase-audit/P0/98-audit-ulang.md`

## 3. Keputusan owner yang berlaku

Tidak ada keputusan baru yang dibutuhkan.

## 4. Pekerjaan

1. Tulis dulu test yang gagal: EURUSD pada 25 Des dengan kalender tersimpan → Market Clock lewat venue dari listing.
2. Satu fungsi publik di crate data yang memberi venue kalender untuk sebuah listing Exness. `listing_id` dan `EXNESS_VENUE_ID` **tidak** diubah, supaya identitas dan digest data tetap.
3. Listing provider lain tetap memakai venue-nya sendiri. Simbol kosong atau tak dikenal → error, bukan tebakan.
4. Test integrasi memanggil fungsi itu, Market Clock, lalu `evaluate_event_gate` sebagai fungsi murni.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Fungsi murni; test dengan jam tetap cukup.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Kembalikan `EXNESS_OTC` untuk kalender | test 25 Des |
| M2 | Simbol tidak dinormalkan huruf besar | test huruf kecil |
| M3 | BTCUSD dipetakan ke kalender forex | test BTCUSD |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | NOT RUN |
| E — System | Regresi: sintetis T0-17, suite Python SAKSI, A-06, recorder; BEI (`AIGES_BEI_SAMPLES_DIR`) di PC | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-15.md`.
