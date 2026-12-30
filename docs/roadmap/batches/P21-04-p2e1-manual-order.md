# Batch P21-04 — P2-E1 order manual lewat Engine API

| Field | Nilai |
|---|---|
| ID | P21-04 |
| Status | Selesai |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/worker/src/api/, apps/worker/src/manual_ticket.rs, apps/worker/src/lib.rs, apps/worker/src/main.rs, apps/worker/src/account_safety.rs, apps/worker/tests/p2104_manual_order_api.rs, apps/worker/tests/p2104_fix_manual_order.rs, crates/storage/src/api_auth.rs, crates/storage/src/execution_safety.rs, crates/storage/src/lib.rs, crates/storage/migrations/0022_position_stop_loss_changes.sql, config/instrument_volume_limits.exness_fx_major_v0_1.toml, docs/api/manual-order-v1.md, docs/reports/P21-04.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md |
| Migrasi | `0022_position_stop_loss_changes.sql` (P21-04-FIX; `0021` milik P0A-07 sudah di main) |
| Paralel dengan | — |
| Branch | feat/p21-04-p2e1-manual-order |
| Laporan | docs/reports/P21-04.md |

> **Status Draft**, isi Bab 3–5 dilengkapi lead (30 Des 2026, K-57). Naik ke `Siap` saat P15-02 `Selesai`. Layarnya dipisah ke [P21-06](P21-06-p2e1-manual-order-ui.md).

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** pengguna yang sudah masuk bisa menilai, mengonfirmasi, mengirim, dan menutup order manual lewat Engine API. Dispatcher, token, dan penilaian risiko sudah ada, tetapi belum ada yang memanggilnya dari proses nyata.
- **Dependensi (harus `Selesai` di STATUS):** P15-02, P14-10. P21-01 dan P21-02 sudah lulus uji akun demo.
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).

## 2. Wajib dibaca

- PRD: FR-BOT-29, FR-BOT-11, FR-RISK-10, FR-SAKSI-17
- ARCHITECTURE: ARCHITECTURE Bab 6, 10, 12, ADR-039
- ROADMAP: P2-E1; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-21: pelanggaran batas risiko oleh order manual hanya diperingatkan. K-23: kill switch menolak entry manual; akun live baru dibuka sesudah bukti demo. K-57: hanya akun demo, token 60 detik (sementara), `UNKNOWN` = rekonsiliasi. Jeda penyelesaian manual 30 detik (sementara, butir 8 daftar keputusan).

## 4. Pekerjaan

Semua perintah memakai penjaga P14-10 (Origin, sesi, CSRF, batas badan, catatan perintah). Pelaku selalu dari sesi, tidak pernah dari badan permintaan.

1. **`POST /v1/orders/preview`.** Mengumpulkan keadaan akun, kuotasi, spesifikasi, kalender, event, dan kondisi operasional, lalu memanggil `assess_manual_order`. Mengembalikan semua peringatan, rugi bila kena SL (uang dan persen), penolakan, dan `preview_id` yang terikat pada hash permintaan, verdict, dan peringatan. Tidak menerbitkan token.
2. **`POST /v1/orders/confirm`.** Menerima `preview_id` dan pernyataan bahwa peringatan sudah dibaca. **Menilai ulang** dengan data terbaru. Bila verdict, peringatan, atau harga terburuk berubah, permintaan ditolak dan pengguna harus melihat preview baru. Bila sama: token `MANUAL` terbit dan dipakai sekali oleh `submit_manual_order`.
3. **`POST /v1/positions/{id}/close`** (penuh atau sebagian) dan **`POST /v1/positions/{id}/tighten-stop`**. Tidak dihalangi batas risiko, kill switch, entry terkunci, atau mismatch (`FR-BOT-29` c). Melebarkan atau menghapus SL belum disediakan.
4. **`GET /v1/orders`, `/v1/positions`, `/v1/account-safety`** (baca): status order, posisi, perlindungan SL, entry aktif atau terkunci, hasil dan umur rekonsiliasi.
5. **`POST /v1/entry/activate`, `/deactivate`, `/v1/orders/{id}/resolve`, `/v1/positions/{id}/acknowledge`**: pembungkus fungsi P15-02 dan P21-02.
6. **Kuotasi** dari aliran tick dengan umur dan spread diperiksa (`FR-RISK-08`). `latest_bid_ask` milik alat uji dilarang dipakai (`P21-01-A12`). Kuotasi tidak ada atau basi = ditolak.
7. **Klik ganda.** Klien mengirim kunci permintaan; kunci sama mengembalikan hasil yang sama, kunci sama dengan isi berbeda ditolak.
8. Data yang tidak ada (kalender ekonomi, profil gap, model biaya) ditulis "tidak bisa dihitung" di peringatan, tidak diam-diam dianggap aman.
9. Hanya satu proses yang memegang adapter dan dispatcher. Jalan bersama siklus `account-safety` milik P15-02.

## 5. Test dan uji mutasi

- PoC lebih dulu: harga bergerak melewati harga terburuk antara preview dan confirm, 1.000 urutan acak lawan server tiruan; 0 order terkirim dengan verdict atau harga yang tidak dilihat pengguna.
- Penolakan yang tercatat: `preview_id` milik sesi lain, kedaluwarsa, dipakai dua kali, atau isinya diubah; bot, worker, AI, MCP, atau persetujuan L2 yang mengaku `MANUAL`; tiap kondisi `FR-BOT-29` (b).
- Penutupan berhasil pada semua kondisi itu.
- Order di atas batas risiko terkirim hanya sesudah peringatannya dikonfirmasi; order bot dengan pelanggaran sama ditolak.
- Server mati di antara confirm dan jawaban: panggilan ulang dengan kunci sama tidak mengirim dua kali.
- Mutasi wajib: lewati penilaian ulang; terima `preview_id` sesi lain; pelaku dari badan; kuotasi basi diterima; peringatan tidak diikat ke token; kunci permintaan diabaikan; penutupan ikut diblokir; data hilang dianggap aman.
- Sesudah audit, lead menjalankan alur penuh di akun demo dengan volume minimum.

## 5a. Perbaikan audit putaran 1 (`P21-04-FIX`)

Temuan audit PR #158: `P21-04-A1` s.d. `P21-04-A5` (registry di [`bug_finding.md`](../../reports/bug_finding.md), detail di [`P21-04.md`](../../reports/P21-04.md)). Perbaikan:

1. **A1.** Pemimpin confirm/close/tighten-stop berjalan di task terpisah, memegang `broker_serial_lock` sampai selesai, menulis `api_command_events` sendiri, dan melepas entri `inflight` lewat guard `Drop` (juga saat panic).
2. **A2.** Migrasi `0022` menambah tabel append-only `position_stop_loss_changes` dan `order_assessment_evidence`; rekonsiliasi memakai SL terakhir yang dikonfirmasi dan menyelesaikan hasil tidak pasti dari snapshot broker.
3. **A3.** Hash membandingkan angka tampilan 2 desimal, parameter, keputusan, peringatan `(limit, kind, current, limit)`, event terdekat, dan versi aturan/biaya; pesan tidak ikut hash; hash penilaian asli disimpan terpisah.
4. **A4.** Kegagalan sesudah order tercatat dan sebelum kirim menulis `REJECTED` dengan alasannya.
5. **A5.** Preview kedaluwarsa dibuang saat menyisipkan preview baru; volume maksimal dibaca dari spesifikasi lewat `volume_max_by_instrument` di `ManualTradingConfig`, tanpa menyentuh `crates/risk-event` atau `ewmac_job.rs` (K-57).

Test tetap baru: `apps/worker/tests/p2104_fix_manual_order.rs`; uji upgrade v20/v21 -> v22 ada di `crates/storage/src/integrity_tests.rs`.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | PASS (offline mock; akun demo live oleh lead) |
| B — Design | Batas crate, ADR terkait, kontrak data (`docs/api/manual-order-v1.md`, tanpa migrasi) | PASS |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu (1.000 urutan acak harga bergerak) | PASS (0 pelanggaran) |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, 10/10 mutasi tertangkap | PASS |
| E — System | Regresi seluruh suite workspace (P14-07, P14-10, P15-01, P15-02, P21-02, P21-05) | PASS |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P21-04.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
