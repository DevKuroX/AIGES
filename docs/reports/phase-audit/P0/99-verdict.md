# Audit fase P0 — verdict akhir

**Fase P0: BLOCKED.** Semua bug Critical dan High yang ditemukan audit ini sudah diperbaiki, tetapi fase P0 belum lulus. Dua sebab utama: kelas saham tidak punya provider yang bisa dipakai, dan gerbang P0-A sampai P0-D belum lulus.

| Field | Nilai |
|---|---|
| Baseline | `main` `4d2156ced58e` (PR #73), 23 Des 2026 |
| SHA akhir yang diaudit ulang | `b5e706a4dac2` (PR #83), di `main` sebagai `7b6d50703496` |
| Cakupan | P0 (Tahap 0, P0-A s.d. P0-D): enam domain kode, kontrak, dokumen, dan PoC bridge MT5. P1, P2, dan UI tidak termasuk |
| Audit ulang | [`98-audit-ulang.md`](98-audit-ulang.md), oleh agen yang tidak menulis kode atau dokumen audit ini |
| Fase berikutnya | **Tidak dibuka.** Menunggu keputusan owner di Bab 8 |

## 1. Hasil per domain

| Domain | Baseline | Sesudah perbaikan | Yang menahan |
|---|---|---|---|
| DATA | FAIL | **BLOCKED** | Pengganti saham US (K-7) belum dipilih; ingest ulang untuk digest baru belum jalan |
| STORAGE | FAIL | **INCONCLUSIVE** | Upgrade DB asli dan listrik padam belum diuji |
| WORKER | FAIL | **INCONCLUSIVE** | `P0B-02-A2` (High, entri lama) masih Open; recorder baru belum pernah live; langkah a–e PoC-02 di PC belum dijalankan |
| RESEARCH | PASS WITH LIMITATIONS (tidak sah) | **INCONCLUSIVE** | OD-17 belum diputuskan; gerbang P0-B belum jalan |
| RISK | PASS WITH LIMITATIONS (tidak sah) | **INCONCLUSIVE** | Risk universal belum dipanggil jalur produksi (`AUD-P0-RISK-16`) |
| SAKSI | FAIL | **INCONCLUSIVE** | C-01 s.d. C-06 belum mulai; simulator Rust belum dicocokkan dengan suite acuan |
| KONTRAK | FAIL | **INCONCLUSIVE** | Aturan sudah diperbaiki; empat batch lama tanpa file audit belum diterima owner |

`PASS WITH LIMITATIONS` tidak dipakai, karena keterbatasannya belum diterima owner (`AUDIT.md` Bab 8).

## 2. Temuan

| Severity | Selesai | Ditunda | Dugaan | Jumlah |
|---|---:|---:|---:|---:|
| Critical | 1 | 0 | 0 | 1 |
| High | 23 | 0 | 0 | 23 |
| Medium | 56 | 12 | 0 | 68 |
| Low | 28 | 23 | 1 | 52 |
| **Jumlah** | **108** | **35** | **1** | **144** |

Dari 144 temuan, 121 berasal dari audit awal. Sisanya muncul saat pengerjaan, verifikasi, dan audit ulang. Daftar lengkap ada di [`bug_finding.md`](../../bug_finding.md). Setiap temuan yang ditunda menyebut batch tujuannya; penundaan itu **belum diterima owner**.

Entri lama di luar hitungan ini: `P0B-02-A2` (High) masih Open, dan `P0A-10-F4` (High) diterima owner lewat K-15.

**Yang paling berdampak:**

- `AUD-P0-SAKSI-01` (Critical): job SAKSI tidak pernah menemukan harga sejak PR #9. Hasil lama dengan digest v1 tidak boleh dipakai sebagai bukti. Hasil itu tidak dihapus, dan rerun menghasilkan `run_id` baru.
- Recorder kehilangan data tanpa jejak saat jaringan putus, feed diam, atau restart.
- Harga Exness tersimpan dengan noise, dan bar yang belum tutup ikut tersimpan.
- Market Profile dan regime IHSG membaca data masa depan.
- Perbaikan auditor sebelumnya (PR #70) ternyata sebagian salah. Karena itu auditor kini tidak boleh menyetujui perbaikannya sendiri.

## 3. PR

| PR | Isi | Verifikator |
|---|---|---|
| #74 | Rencana, kontrak, laporan domain, registry | Agen terpisah, 3 putaran |
| #75 | Alat gerbang `aiges-audit` | Lead auditor; bagian buatan lead auditor diperiksa pembuat awalnya |
| #76 | SAKSI | Lead auditor (pembuat: agen) |
| #77 | RISK | Agen terpisah, 2 putaran |
| #78 | DATA | Lead auditor (pembuat: agen) |
| #79 | RESEARCH | Agen terpisah |
| #80 | STORAGE, migrasi 0009 | Agen terpisah |
| #81 | WORKER | Agen terpisah, 2 putaran; putaran 1 menolak karena tick hilang di pasar sepi |
| #82 | PoC bridge MT5 | Agen terpisah, 2 putaran |
| #83 | Recorder, registry, penyelarasan dokumen | Agen audit ulang |

Semua di-merge sesudah CI 4/4 hijau pada SHA yang diverifikasi. Laporan verifikator ada di [`verifikasi/`](verifikasi/) untuk RISK, RESEARCH, STORAGE, WORKER, dan MT5. Untuk PR lain, verdict ada di komentar PR.

"Agen terpisah" berarti sesi AI lain dengan konteks sendiri, bukan orang.

## 4. Bukti

| Bukti | Hasil |
|---|---|
| Test Rust | 504 lulus, 0 gagal, 1 diabaikan (baseline 322). Test BEI nyata melewati diri sendiri karena sampel tidak ada |
| Suite Python SAKSI | 38 lulus |
| CI | Linux, Windows, Python, dan secret-scan hijau |
| Mutasi audit ulang | 15 dari 15 tertangkap |
| Migrasi 0009 | 45 titik gagal kembali bersih; DB buatan kode lama naik versi tanpa perubahan isi kolom lama |
| Recorder | 40 kali `kill -9`: 0 dari 1.417 tick yang sudah diakui hilang. Feed sepi 540 detik: 78/78 dan 27/27 tick |
| Data Exness lewat konektor (baca saja) | [`bukti-konektor-exness.md`](bukti-konektor-exness.md) |

Semua angka di atas dari data sintetis atau server lokal, kecuali baris terakhir.

## 5. Bridge MT5

**INCONCLUSIVE.** Dengan terminal tiruan, jalur EA + TCP dan subprocess Python hampir sama cepat (p99 tick sekitar 0,06–0,07 ms). Latensi MT5 asli, kestabilan, dan jumlah akun per PC **BLOCKED**: butuh Windows, terminal, dan akun demo yang login di PC owner. Belum ada jalur yang dipilih. Detail: [`research/poc/mt5-bridge/`](../../../../research/poc/mt5-bridge/README.md).

## 6. Kesesuaian PRD, Architecture, dan dokumen

- PRD tidak berubah. ARCHITECTURE hanya berubah satu rujukan versi. Tidak ada ambang, strategi, atau batas risiko terkunci yang berubah.
- Tidak ada jalur order baru, penjaga akun demo tetap ada, dan secret-scan bersih.
- ROADMAP v1.20, STATUS, milestone P0-A, dan catatan batch sudah diselaraskan dengan kode.
- Yang belum sesuai PRD: tiga kelas pasar (`TP-01`, `TP-02`) baru punya forex dan crypto, dan Risk universal belum dipakai jalur produksi.

## 7. Risiko yang tersisa

1. Kode baru belum pernah berjalan di PC owner. **Backup DB dulu**, karena binary lama menolak DB versi 9.
2. DB lama berisi noise harga dan nomor akun. Baseline baru butuh DB baru, sesudah payload mentah disimpan (`AUD-P0-DATA-12`).
3. Belum diketahui apakah server Exness membalas ping. Bila tidak, koneksi mati baru ketahuan sesudah 300 detik.
4. Hari libur belum mengunci Event Gate untuk listing Exness (`AUD-P0-DATA-14`). Wajib selesai sebelum strategi memakai data Exness.
5. Config libur forex berakhir 25 Maret 2027. Sesudah itu statusnya `deferred`, tidak pernah dianggap buka.

## 8. Keputusan yang dibutuhkan dari owner

1. **K-7:** ~~pengganti CFD saham US, misalnya indeks US yang aktif di akun ini, atau akun/provider lain.~~ Dicabut 24 Des 2026: CFD saham global tetap scope dan penyebab `trading_disabled` diselidiki dulu (K-17, ROADMAP 3.5).
2. **OD-17 dan OD-21:** spesifikasi strategi awal.
3. **`P0B-02-A2`:** dikerjakan sekarang atau ditunda resmi ke P0B-11.
4. **Jendela libur** 20 Des 2026 s.d. 25 Maret 2027, dan pemakaiannya untuk semua instrumen selain crypto.
5. **Temuan yang ditunda** dan empat batch lama tanpa file audit: diterima atau tidak.
6. **OD-06, OD-08, O-13, dan `AUD-P0-RISK-15`** sebelum batch masing-masing dimulai.

## 9. Rekomendasi milestone berikutnya

> Digantikan 24 Des 2026 oleh K-16 dan K-17 (ROADMAP 3.5). Urutan kerja yang berlaku ada di [`STATUS.md`](../../../roadmap/STATUS.md). Paragraf di bawah disimpan sebagai catatan saat verdict dibuat.

Tetap di **P0-A**. Urutannya: owner memutuskan K-7 → P0A-07 (payload mentah, registry, lalu ingest ulang ke DB baru) → P0A-08 (recorder live, crypto, ukur ulang K-P10) → gerbang P0-A. P0-B tidak dibuka sebelum gerbang itu lulus.
