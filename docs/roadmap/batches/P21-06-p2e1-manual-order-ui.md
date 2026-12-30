# Batch P21-06 — P2-E1 layar order manual dan kill switch

| Field | Nilai |
|---|---|
| ID | P21-06 |
| Status | Siap |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | apps/client/web/, docs/reports/P21-06.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md |
| Migrasi | tidak |
| Paralel dengan | P0B-09, P0C-02 |
| Branch | feat/p21-06-p2e1-manual-order-ui |
| Laporan | docs/reports/P21-06.md |

> **Status Siap** (30 Des 2026, lead, K-57): P21-04, P14-10, dan P14-09 `Selesai`, dan kontrak [`manual-order-v1.md`](../../api/manual-order-v1.md) tetap. Batch ini tidak menyentuh Rust. Bila kontraknya ternyata kurang, berhenti dan lapor; jangan mengubah server.
>
> **PoC lebih dulu:** halaman disajikan `aiges-worker serve-api --web-dir` yang asli; masuk, kill switch menyala, dan kill switch dibuka lewat browser. Alur order diuji ke server tiruan Node yang mengikuti kontrak, karena `serve-trading` selalu tersambung ke Exness. Hasil server tiruan bukan bukti integrasi: alur order terhadap `serve-trading` dan akun demo dijalankan lead saat audit, dan wajib lulus sebelum merge.

Aturan kerja umum: [`README.md`](README.md) Bab 5. Aturan ukuran: Critical: tepat 1 task, Single, kelas A, uji mutasi wajib, audit independen sebelum merge.

## 1. MVP

- **Masalah / tujuan:** pemilik bisa masuk, melihat keadaan akun, menilai dan mengirim order manual, menutup posisi, serta menekan kill switch dari HP dan desktop.
- **Dependensi (harus `Selesai` di STATUS):** P21-04, P14-10, P14-09
- **Keputusan owner yang dibutuhkan:** —
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).

## 2. Wajib dibaca

- PRD: FR-BOT-29, FR-BOT-11, FR-RISK-10, FR-SAKSI-17
- ARCHITECTURE: ARCHITECTURE Bab 6, 10, 12, ADR-039
- **Acuan UI wajib (K-20):** [`docs/ui/reference/`](../../ui/reference/README.md), [`design.md`](../../design.md), [`PRODUCT.md`](../../PRODUCT.md)
- Skill UI wajib (K-19): [`.agent/skills/README.md`](../../../.agent/skills/README.md)
- ROADMAP: P2-E1; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

K-19 (skill `impeccable` dan `antislop` wajib), K-20 (tampilan disalin dari prototipe, tidak dikarang), K-21 dan K-23 (peringatan, penolakan, kill switch), K-57 (demo saja).

## 4. Pekerjaan

Layar acuan: `desktop-02`, `desktop-03`, `desktop-14` sampai `16`, `android-02`, `android-03`, `android-14` sampai `16`. Aturan tampilan: `docs/design.md` Bab 9.1.

1. Masuk dengan token perangkat, keluar, dan sesi habis. Token tidak disimpan di browser.
2. Tiket order: instrumen, arah, volume, SL. Rugi bila kena SL tampil dalam uang dan persen sebelum tombol kirim aktif.
3. Peringatan disebut satu per satu, lalu dialog konfirmasi. Kondisi yang menolak mematikan tombol kirim dan menulis alasannya.
4. Posisi terbuka dengan status SL, tutup penuh dan sebagian. Order `UNKNOWN` tampil jelas dan tidak pernah disebut gagal atau berhasil.
5. Kill switch terlihat di setiap layar. Menyalakan butuh satu konfirmasi; membuka butuh alasan dan teks konfirmasi.
6. Label `DEMO` selalu terlihat. Entry terkunci dan rekonsiliasi basi atau mismatch dijelaskan dengan bahasa biasa.
7. Engine terputus: data terakhir diberi jam, semua perintah dimatikan.

## 5. Test dan uji mutasi

- Playwright pada 390 px dan 1440 px: alur order lengkap, penolakan, klik ganda, sesi habis di tengah alur, jawaban lambat, dan jawaban galat. Klik ganda menghasilkan satu permintaan.
- Tidak ada informasi yang disembunyikan supaya muat di HP; sasaran sentuh minimal 44 px; kontras diperiksa.
- Mutasi wajib: tombol kirim aktif tanpa peringatan dibaca; `UNKNOWN` ditampilkan sebagai berhasil; label `DEMO` hilang; galat jaringan ditampilkan sebagai sukses.
- Bukti pemakaian kedua skill UI dan tangkapan layar ikut di PR.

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
- Laporan `docs/reports/P21-06.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
