# Milestone M-P2 — Execution

| Atribut | Nilai |
|---|---|
| Fase | P2 |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-D (`PASS` untuk versi strategi yang dipromosikan), M-P1 (khususnya P1.5) |
| Acuan | PRD Bab 7.3, 7.10, 7.11, 8.7–8.9, 12.5, 13.2 · ARCHITECTURE Bab 12, 13 |

## 1. Tujuan

Menambahkan eksekusi nyata bertahap demo → canary → live melalui adapter terisolasi, untuk versi strategi yang lolos seluruh gerbang dan dengan otorisasi owner, serta menyiapkan distribusi binary berlisensi (PRD Bab 13.2).

## 2. MVP

Satu versi strategi yang lolos promosi berjalan di akun demo Exness lewat level L2 (approve), dengan rapor eksekusi terhadap SAKSI, rekonsiliasi, dan kill switch yang teruji.

## 3. Requirement

- **Utama:** `FR-BOT-18`, `FR-BOT-19`, `FR-BOT-20`, `FR-BOT-22`, `FR-BOT-23`, `FR-BOT-24`, `FR-BOT-25`, `FR-BOT-26`, `FR-BOT-27` (PoC dulu), `FR-BOT-28` (PoC dulu), `FR-BOT-29` (pengiriman order manual), `FR-DATA-14` (penggunaan), `FR-RISK-21`, `FR-PLAT-03` (engine service produksi), `FR-PLAT-04`, `FR-PLAT-05`, `FR-SAKSI-16` (cap waktu server dan kartu bagikan), `FR-UX-02` (L2–L3), `FR-UX-03`
- **Dependensi:** kontrak promosi `PR-01` s.d. `PR-06`; requirement P1.5

## 4. Keputusan yang harus ditutup

`OD-03` (angka master rules final), `OD-10` (kontrak Trade Proposal dan Execution Order), `OD-20` (EULA dan regulasi) dan `ADR-036` (`PROPOSED`), `OD-23` (konfirmasi protective order per provider); otorisasi owner per kenaikan tahap.

## 5. Entry criteria

- Versi strategi kandidat punya Technical PASS, Simulation Assumption Validity, dan Statistical PASS untuk versi persis yang sama.
- M-P1 lulus, termasuk dry-run anti-bypass dan rekonsiliasi.
- Akun demo/uji dan kredensial tersimpan di credential store OS.

## 6. Task

ROADMAP Bab 4.7: epic `P2-E1` s.d. `P2-E5`, dipecah menjadi task S/M/L saat P2 dibuka.

## 7. Boleh dan tidak boleh

**Boleh:**

- Eksekusi di akun demo.
- Canary dan live hanya setelah otorisasi tertulis owner per tahap.

**Tidak boleh:**

- Membuka live tanpa otorisasi owner.
- Membangun bridge MT4/MT5 sebelum PoC-06 dan PoC-07 selesai.
- Mengaktifkan manajemen akun MT5 (`FR-BOT-28`) sebelum PoC-11 lulus.
- Server lisensi menyimpan kredensial broker atau data trading.
- Mengulang order pada status unknown sebelum rekonsiliasi.
- Membuka listener engine atau bridge ke antarmuka publik tanpa TLS dan autentikasi.

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables

1. Adapter Exness Trader API dengan contract test; adapter MT4/MT5 bridge bila dipilih.
2. State machine order, token otorisasi, rekonsiliasi; rapor eksekusi vs SAKSI.
3. Level otomasi L2–L3 dan cara pakai full-auto.
4. Server lisensi dan lisensi client; rilis bertanda tangan dengan EULA dan notice pihak ketiga.
5. Catatan keputusan promosi owner per tahap.

## 9. PoC wajib

- PoC-02 engine sebagai Windows Service (produksi).
- PoC-05 kapabilitas Exness Trader API.
- PoC-06 dan PoC-07 latensi bridge MT5 (sebelum `P2-E2`).
- PoC-11 manajemen akun MT5 lewat bridge tanpa penyimpanan kredensial oleh AIGES (sebelum `P2-E2`, `FR-BOT-28`).

## 10. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `FR-BOT-22`, `FR-BOT-17` | Contract test place/cancel/status/rekonsiliasi; status unknown memicu rekonsiliasi |
| `FR-BOT-23` | Laporan selisih fill nyata vs SAKSI per provider |
| `FR-UX-02`, `FR-UX-03` | Uji gerbang level otomasi dan setup full-auto |
| `FR-BOT-29` | Uji order manual: peringatan tampil dan tercatat, order terkirim setelah konfirmasi, token `MANUAL` ditolak untuk bot, worker, AI, MCP, dan persetujuan L2; kill switch menolak entry manual; bukti demo sebelum akun live |
| `FR-PLAT-04` | Uji lisensi kedaluwarsa tanpa meninggalkan posisi; audit server tanpa kredensial broker |
| `FR-PLAT-05` | Updater menolak paket tanpa tanda tangan valid |
| Keamanan | Audit secret (`NFR-01`) dan listener (`NFR-08`) |
| Ledger | Rantai `signal_id → proposal_id → order_id → fill/rekonsiliasi` utuh selama observasi demo/canary |

**Jenis evidence wajib** (RULES Bab 4.1): contract test adapter eksekusi, mutation test token/idempotency, demo run di akun demo, rapor eksekusi, bukti UI, review keamanan.

**Bukti UI:** Wajib. Screenshot alur approve L2, aktivasi L3, setup full-auto, order manual beserta peringatannya, kill switch, dan status lisensi di setiap platform target, dicek terhadap design.md Bab 9 dan 10.

## 11. Exit criteria

1. **Demo:** periode observasi minimum (`PR-02`) terpenuhi tanpa pelanggaran master rules oleh bot dan tanpa rekonsiliasi yang tidak tertangani; deviasi eksekusi vs SAKSI dalam batas yang diterima owner.
2. **Canary** (bila dibuka owner): eksposur kecil nyata sesuai master rules dan batas drift.
3. **Live:** hanya dengan keputusan eksplisit owner setelah demo dan canary lulus; tetap di bawah drift monitor dan kill switch.

## 12. Kondisi gagal

- **BLOCKED:** gerbang P0/P1 belum lulus; master rules final atau otorisasi tahap belum ada.
- **FAIL:** bypass Risk; order ganda karena idempotency gagal; retry pada status unknown; mismatch rekonsiliasi tidak memblokir entry; kebocoran kredensial atau listener publik; deviasi eksekusi melampaui batas drift.
- **INCONCLUSIVE:** periode observasi atau sampel eksekusi belum cukup.

## 13. Ditunda

Routing multi-venue/TWAP dan broker tambahan di luar kebutuhan terverifikasi (Gerbang C, PRD Bab 15.3).

## 14. Definition of Done

- [ ] Prasyarat gerbang P0 dan P1 tercatat untuk versi strategi yang diajukan.
- [ ] Contract test adapter eksekusi lulus; tidak ada jalur eksekusi di Research, UI, atau AI/MCP.
- [ ] Demo lulus dengan rapor eksekusi.
- [ ] Server lisensi dan rilis bertanda tangan berjalan sesuai `FR-PLAT-04`/`05`.
- [ ] Setiap kenaikan tahap punya catatan otorisasi owner.
