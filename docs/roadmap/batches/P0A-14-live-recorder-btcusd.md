# Batch P0A-14 — Bukti live recorder dengan kode sekarang (BTCUSD, 24/7)

| Field | Nilai |
|---|---|
| ID | P0A-14 |
| Status | Siap |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | docs/reports/P0A-14/, docs/reports/P0A-14.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-10 |
| Branch | docs/p0a-14-live-recorder-btcusd |
| Laporan | docs/reports/P0A-14.md |

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Membuktikan sambung, putus, pulih, dan pencatatan gap terhadap server Exness asli, bukan server tiruan.
- **Masalah:** Kode recorder berubah banyak di PR #81, tetapi belum pernah tersambung ke Exness. Semua bukti lama berasal dari kode lama dan putus simulasi.
- **Temuan yang ditutup:** `AUD-P0-WORKER-33` (Low); bukti yang dibutuhkan `AUD-P0-WORKER-05` dan `-34`; `F-16` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4 dan laporan `docs/reports/P0A-14.md`.
- **Dependensi:** A-06 (`Selesai`), P0A-10 (`Selesai`).
- **Prasyarat owner:** **Wajib sebelum mulai:** (1) owner hadir sekitar 2,5 jam dan mematikan internet dua kali sesuai Bab 4; (2) PC menyala dengan Tailscale aktif; (3) owner menyetujui jam mulai.
- **Di luar scope:** Perbaikan kode, forex dan saham, recorder di dalam daemon (P0A-08), endpoint order.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Run 1: 0 tick ditolak tanpa alasan dan semua segmen utuh.
  2. Run 2: putus 3 menit tercatat, awal dan akhirnya cocok dengan jam owner dalam batas waktu deteksi yang berlaku. Putus 10 detik tercatat sebagai gap, atau terbukti koneksi bertahan tanpa tick hilang. Tidak ada data pengisi.
  3. Run 3: segmen terakhir terbaca atau ditandai tidak utuh, dan gap restart tercatat.
  4. `WORKER-33` dijawab ya atau tidak dengan bukti. `F-16` dijawab dengan jumlah bar yang berubah.
  5. Hasil yang tidak sesuai menjadi temuan baru, bukan diperbaiki di sini.

## 2. Wajib dibaca

PRD FR-DATA-02, FR-DATA-10, FR-DATA-11, NFR-07; `docs/reports/P0A-10.md`; `research/poc/exness-api/README.md` (uji revisi)

## 3. Keputusan owner yang berlaku

Akun demo saja. Owner harus hadir untuk memutus internet.

## 4. Pekerjaan

1. Folder data **baru** di `%LOCALAPPDATA%\AIGES\p0a-14`. DB lama tidak disentuh. Tailscale aktif sesuai README Bab 5.
2. Run 1: `record-ticks --discovery BTCUSD` 60 menit tanpa gangguan.
3. Run 2: 60 menit; di menit 15 owner mematikan internet 3 menit, di menit 35 selama 10 detik. Catat jam mulai dan selesai. Jangan pakai `--simulate-disconnects`.
4. Run 3: proses dihentikan paksa di tengah rekaman, lalu dijalankan lagi.
5. Ukur: apakah server membalas ping, isi balasan subscribe (tanpa data akun), tick per menit, jumlah tolak, gap tercatat, dan hasil pindai segmen.
6. Uji revisi histori: jalankan `revision-check` terhadap `data/poc05/revision_run1.json` (20 Des 2026) dengan `--results-dir` ke folder di `%TEMP%`, supaya hasil lama di repo tidak tertimpa. Catat jumlah bar yang berubah.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya, inilah isi utamanya. Yang **tidak** dibuktikan: perilaku forex saat buka, saham, dan run berhari-hari.

Uji mutasi tidak berlaku: batch ini tidak mengubah kode.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Tiap kriteria terima di Bab 1 dipetakan ke test atau bukti | NOT RUN |
| B — Design | Batas crate dan ADR terkait dipatuhi | NOT RUN |
| C — PoC | PoC di Bab 5 | NOT RUN |
| D — Implementation | Tidak ada perubahan kode; perintah dan SHA binary tercatat | NOT RUN |
| E — System | CI hijau pada SHA `main` yang dijalankan | NOT RUN |
| F — Evidence | Semua klaim berbukti; tanpa secret, nomor akun, atau data mentah; `roadmap-status` dan `secret-scan` lulus | NOT RUN |

## 7. Selesai bila

- Semua gate `PASS`. Gate yang tidak bisa dijalankan ditulis `BLOCKED` beserta alasannya, bukan `PASS`.
- Baris task di STATUS dan ROADMAP diperbarui sesuai bukti.
- Temuan baru dan usul status temuan lama ditulis di laporan. Auditor yang memperbarui `bug_finding.md` sesudah memverifikasi sendiri.

## 8. Laporan

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-14.md`.
