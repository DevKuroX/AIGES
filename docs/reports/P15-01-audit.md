# Laporan Audit — Batch P15-01 (PR #146)

| Field | Nilai |
|---|---|
| PR | [#146](https://github.com/DevKuroX/AIGES/pull/146) (`feat/p15-01-p1e5-token-killswitch` → `main`) |
| SHA dasar | `01002ff` |
| Commit diaudit | `d99715f` (putaran 1, dikembalikan), `4c98655` (putaran 2) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (sesi `agy2`, Gemini) |
| Tanggal | 29 Des 2026 |
| Keputusan | **PASS; merge (squash)** setelah CI hijau di SHA kepala |

Alasan diaudit: ini kontrol keselamatan terakhir sebelum order.

## 1. Yang diperiksa

| Pemeriksaan | Putaran 1 | Putaran 2 |
|---|---|---|
| Token terbit saat kill switch aktif | Diterima, dan sah sesudah dibuka (`A2`) | Ditolak; penerbitan normal sesudah dibuka tetap jalan |
| Engine mati sesudah `SUBMITTED`, lalu token baru | Diterima (`A3`) | Ditolak |
| Token bekas mengesahkan order lain | Diterima untuk akun, simbol, dan volume berbeda (`A4`) | Ditolak, juga untuk order kembar |
| `AUTHORIZED` tanpa konsumsi; `SUBMITTED` tanpa `AUTHORIZED` | Lolos; tidak diuji | Keduanya ditolak |
| Bukti otorisasi dibentuk tanpa DB | Bisa (`A1`) | Tetap bisa di memori, tetapi tidak cukup: DB menolak order tanpa baris konsumsi. Batas ini didokumentasikan dan dijaga pemindai sumber |
| Migrasi `0017` dan CLI pada salinan DB data Exness asli | — | 52 tabel lama identik; 6 tabel baru; `integrity_check` ok |
| Kill switch pada DB yang belum dimigrasi | — | Dibaca aktif (gagal tertutup); `off` tanpa alasan ditolak |

Dibaca di kode, tidak diuji ulang: konsumsi atomik, balapan aktivasi, dan PoC 8 proses. Mutasi pelaksana 14 dari 14 tertangkap.

## 2. Temuan yang belum ditutup

Ditemukan di putaran 2. Tidak menahan merge karena belum ada kode yang mengirim order. **Wajib ditutup di P21-02 sebelum order pertama, demo sekalipun.**

- **`P15-01-A5` (High):** `AUTHORIZED → SUBMITTED` tidak memeriksa ulang kill switch maupun masa berlaku token. Order yang sudah disahkan tetap bisa ditandai terkirim sesudah kill switch ditekan.
- **`P15-01-A6` (High):** dua order akun yang sama yang sudah disahkan bisa berstatus `SUBMITTED` bersamaan, tanpa menunggu jawaban order pertama.
- **`P15-01-A7` (Low):** pemindai sumber `audit_proof_mint_boundaries` berada di kode produksi `crates/domain`, padahal hanya dipakai test.

## 3. Batas bukti

- Membatalkan order yang belum terisi di broker (`FR-RISK-11`) belum ada: `NOT PROVEN`, dikerjakan P21-02.
- Masa berlaku token adalah keputusan owner. Usulan 60 detik belum diputuskan.
- Tindakan pengguna belum terautentikasi; `actor` masih teks bebas sampai API order ada.
