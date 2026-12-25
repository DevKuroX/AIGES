# Batch P0A-19 — Test penjaga akun demo dan pelepasan lock

| Field | Nilai |
|---|---|
| ID | P0A-19 |
| Status | Draft |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/data/src/providers/exness/client.rs, crates/data/Cargo.toml, Cargo.toml, Cargo.lock, apps/worker/Cargo.toml, apps/worker/src/recorder_runner.rs, apps/worker/src/daemon.rs, apps/worker/tests/, docs/reports/P0A-19.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | test/p0a-19-demo-guard |
| Laporan | docs/reports/P0A-19.md |

> **Status Draft.** Isinya lengkap terhadap kode `2e436d4`. Yang menahan hanya satu: **P0B-13 belum `Selesai`**. Batch itu mengubah `daemon.rs`, `recorder_runner.rs`, dan urutan lock yang diuji di sini. Tidak ada keputusan owner yang ditunggu. Saat P0B-13 `Selesai`, cocokkan lagi Bab 4 butir 4 dengan lock barunya, lalu ubah ke `Siap`. **Jangan dikerjakan selama masih Draft.**

Aturan kerja umum: [`README.md`](README.md) Bab 5, termasuk mulai dari `main` terbaru dan checklist Bab 5.1.

## 1. MVP

- **Peran:** Engineer Rust kelas A sebagai pelaksana. Bukan auditor; PR di-merge auditor sesudah audit.
- **Tujuan:** Penolakan akun real dan pelepasan lock dijaga test, bukan hanya benar di kode.
- **Masalah:** Kedua perilaku benar saat dibaca, tetapi mutasinya tidak tertangkap test mana pun. `connect_exness_demo` tidak bisa diuji sekarang: kredensialnya hanya dari Windows Credential Manager, dan klien hanya percaya sertifikat publik.
- **Temuan yang ditutup:** `AUD-P0-WORKER-30` (Medium), `AUD-P0-WORKER-35` (Medium)
- **Deliverable:** satu PR berisi isi Bab 4, test, dan laporan `docs/reports/P0A-19.md`.
- **Dependensi:** P0B-13 (**belum** `Selesai`; file yang sama).
- **Prasyarat owner:** PC menyala untuk pengulangan test di Windows. Coding tidak menunggu ini.
- **Di luar scope:** Mengubah perilaku produksi, kecuali bila penyebab `AUD-P0-WORKER-35` terbukti ada di recorder. Penjaga demo di jalur backfill (`run_backfill_provider_bars`) juga belum punya test jalur asli; catat sebagai temuan, jangan diperluas di sini.
- **Yang tidak boleh berubah:** keputusan produk dan arsitektur, ambang, migrasi lama, test yang sudah ada (tidak dihapus atau dilonggarkan), dan larangan jalur order.
- **Kriteria terima:**
  1. Recorder menolak akun non-demo dan jawaban yang tidak terbaca. Sesudah penolakan tidak ada permintaan lain ke server, tidak ada kalender atau tick yang tersimpan, dan lock dilepas.
  2. Mutasi "penjaga dihapus" tertangkap.
  3. `AUD-P0-WORKER-35`: penyebabnya tertulis dengan bukti dan test itu lulus 100 kali berturut-turut di Windows, atau 500 pengulangan tanpa kegagalan dilaporkan dan statusnya tetap `INCONCLUSIVE`.
  4. Daemon yang berhenti saat job masih berjalan tetap memegang lock sampai prosesnya selesai. Daemon yang berhenti bersih melepasnya.
  5. Binary produksi tidak punya jalan untuk menambah sertifikat atau mengganti pemuat kredensial.

## 2. Wajib dibaca

`docs/reports/phase-audit/P0/verifikasi/WORKER.md` (mutasi V11 dan V15); `docs/reports/phase-audit/P0/rekonsiliasi-temuan.md` (`AUD-P0-WORKER-35`); PRD FR-PLAT-01; ADR-035; `connect_exness_demo` di `recorder_runner.rs`; `run_daemon_with_log` di `daemon.rs`; `client.rs` (Exness)

## 3. Keputusan owner yang berlaku

Dependency test baru didaftar beserta alasannya.

## 4. Pekerjaan

1. **Celah uji di klien.** `EXN_DISCOVERY_BASE_URL` di kredensial sudah bisa menunjuk server lokal; yang kurang hanya kepercayaan sertifikat. Tambah konstruktor klien yang menerima satu sertifikat root tambahan. Konstruktor itu berada di balik fitur Cargo non-default di `aiges-data`, dan fitur itu hanya diaktifkan lewat `[dev-dependencies]` `apps/worker`. Pemeriksaan sertifikat tidak pernah dimatikan (`danger_accept_invalid_certs` dilarang).
2. **Celah uji di recorder.** Pecah `connect_exness_demo` menjadi fungsi dalam yang menerima pemuat kredensial dan pembuat klien. Versi produksinya memanggil fungsi itu dengan pemuat dan klien asli. Urutan langkah tidak berubah: access point → cek demo → limits.
3. **Server HTTPS tiruan lokal** yang mencatat setiap permintaan. Sertifikat dibuat saat test berjalan (`rcgen`), untuk `127.0.0.1`; jangan commit kunci privat karena `secret-scan` akan gagal. Kredensial dummy dibuat dengan pola test yang sudah ada. Jawaban akun yang diuji: `is_demo=false`, `is_demo` hilang, `"true"` sebagai teks, `null`, badan kosong, JSON terpotong, dan HTTP 500. Kontrol: `is_demo=true` melewati penjaga sampai permintaan limits. Test menjalankan `run_price_recorder_with` dengan fungsi dari butir 2.
4. **Lock saat job masih berjalan.** Saat loop berakhir `JobAbandoned`, `run_daemon_with_log` sengaja menahan lock dengan `std::mem::forget`. Pecah fungsi itu supaya eksekutor dan masa tunggu bisa diberikan dari test di `daemon.rs`, lalu periksa `is_held` sesudah fungsi kembali: `true` untuk job yang tertahan, `false` untuk berhenti bersih. Samakan dengan lock tambahan dari P0B-13.
5. **`AUD-P0-WORKER-35`:** `silent_feed_while_open_is_a_gap_and_reconnects` gagal sekali di CI Windows. Ulangi test itu di Windows, paling banyak 500 kali. Bila tidak muncul lagi, temuan tetap `INCONCLUSIVE` dan dilaporkan begitu. Bila muncul, cari apakah penyebabnya test atau recorder, baru perbaiki. Menambah retry atau melonggarkan asersi bukan perbaikan.
   - Bangun sekali dengan `cargo test -p aiges-worker --locked --test recorder_loop --no-run`, lalu ulangi binary test-nya dengan `--exact silent_feed_while_open_is_a_gap_and_reconnects --nocapture`.
   - Separuh pengulangan tanpa beban, separuh dengan semua inti CPU sibuk, karena dugaannya runner lambat.
   - Simpan keluaran setiap kegagalan utuh, dan catat jumlah lulus, gagal, dan jenis gap-nya.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Tidak. Pengulangan di Windows (butir 5) adalah bukti kriteria 3; bila PC tidak tersedia, bagian itu `BLOCKED`.

Bukti kriteria 5: `cargo tree -p aiges-worker -e features,normal` tidak memuat fitur test itu.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Panggilan `verify_demo_account` di recorder dihapus | test `is_demo=false` |
| M2 | Error cek demo diabaikan | test `is_demo=false` |
| M3 | `is_demo` hilang dianggap demo | test field hilang |
| M4 | Teks `"true"` diterima | test teks |
| M5 | Cek demo dipindah sesudah permintaan limits | test urutan permintaan |
| M6 | Lock dilepas saat job masih berjalan | test lock tertahan |
| M7 | Lock selalu ditahan | test berhenti bersih |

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

Task Report 10 bagian ([`_TEMPLATE.md`](_TEMPLATE.md) Bab 8) di `docs/reports/P0A-19.md`.
