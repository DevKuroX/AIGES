# Laporan Audit — Batch P0A-07 (PR #157)

| Field | Nilai |
|---|---|
| PR | [#157](https://github.com/DevKuroX/AIGES/pull/157) (`feat/p0a-07-a09-registry-market-profile` → `main`) |
| SHA dasar | `99d7915` |
| Commit diaudit | `4818f74` (putaran 1, dikembalikan), `f7be62d` (putaran 2) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6 (lead), sesi terpisah dari pelaksana (`cb`, DeepSeek) |
| Tanggal | 30 Des 2026 |
| Keputusan | **PASS** untuk batch. Task A-09 `Sebagian`: saham menunggu A-08 |

Alasan diaudit: migrasi, dan dasar bagi semua perhitungan yang memakai ukuran kontrak dan lot.

## 1. Yang diperiksa auditor

- Ukuran kontrak, lot minimum, kelipatan, maksimum, dan digit harga 9 instrumen Exness (7 forex, BTCUSD, ETHUSD) dibandingkan satu per satu dengan jawaban provider yang diambil lead: 0 beda. Dua berkas Binance dibaca, tidak dibandingkan otomatis.
- Digest demo EWMAC sintetis tidak berubah. `validate-signals` atas salinan DB forward: 2.254 `REPRODUCED`, 0 `MISMATCH`.
- Salinan DB forward asli naik dari versi 16 ke 21: 0 tabel lama berubah, `integrity_check` ok.
- Urutan versi dengan berkas asli, `f7be62d`:

| Waktu keputusan | Hanya versi asli | + versi berlaku 1 Mar 2027 | + koreksi lama direkam Mei 2027 |
|---|---|---|---|
| 1 detik sebelum direkam | Ditolak | Ditolak | Ditolak |
| 28 Feb 2027 23:59:59 | Asli | Asli | Asli |
| 1 Mar 2027 00:00:00 | Asli | **Baru** | Baru |
| 1 Jun 2027 | Asli | Baru | Baru |

Versi yang direkam mundur ditolak. Test P0A-07 13, domain profil 20, dan storage 149 lulus dijalankan auditor. 19 mutasi pelaksana tidak diulang; log tidak memuat galat kompilasi.

## 2. Temuan

**`P0A-07-A1` (High), ditutup.** Di `4818f74`, profil tanpa tanggal akhir ditambah larangan tumpang tindih pada tabel append-only membuat spesifikasi baru tidak pernah bisa dicatat. Test T3 tidak menangkapnya karena memberi tanggal akhir buatan.

## 3. Batas bukti

- Profil mulai 2019 adalah asumsi retrospektif berlabel (`D1`), bukan bukti spesifikasi di masa itu. Ia tidak membuka histori harga (K-49).
- Belum ada kode yang memakai registry ini. EWMAC tetap memakai `config/instrument_specs.*` selama forward.
- Ambang kesehatan provider adalah asumsi eksplorasi dan belum menahan apa pun.
