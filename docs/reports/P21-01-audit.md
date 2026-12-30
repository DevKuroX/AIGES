# Laporan Audit — Batch P21-01 (PR #145)

| Field | Nilai |
|---|---|
| PR | [#145](https://github.com/DevKuroX/AIGES/pull/145) (`feat/p21-01-p2e1-exness-adapter` → `main`) |
| SHA dasar | `3c04196` |
| Commit diaudit | `073fef5` (putaran 1, dikembalikan), `a7e14d8` (putaran 2) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (sesi `cb`, DeepSeek) |
| Tanggal | 29 Des 2026 |
| Keputusan | **PASS untuk merge; batch tetap `Review`** sampai contract test di akun demo dijalankan (`FR-BOT-22`) |

Alasan diaudit: kode ini mengirim order. Salah di sini berarti order ganda, order tanpa stop loss, atau order di akun yang salah.

## 1. Yang diperiksa

| Pemeriksaan | Hasil |
|---|---|
| Jalur mutasi dibaca baris per baris | Satu request per panggilan; tanpa redirect dan tanpa koneksi yang dipakai ulang; hasil tidak pasti selalu `Unknown` |
| Pembukaan posisi | Demo diverifikasi tepat sebelum order; SL wajib dan ikut di request yang sama; validasi sebelum jaringan |
| Contoh kode di `aiges-worker` tanpa `test-support` yang mengirim `POST .../positions` mentah | Putaran 1: **lolos compile** (`P21-01-A1`). Putaran 2: jalur lama hilang, jalur baru privat; alasan penolakan compiler tercatat |
| Test crate dijalankan auditor di `a7e14d8` | 30 test dan 8 doctest lulus |
| `aiges-worker` bergantung pada `aiges-execution` | Tidak; belum ada jalur order di program |
| Log mutasi pelaksana | 9 dari 9 tertangkap; tidak diulang auditor |

## 2. Temuan

`P21-01-A1` s.d. `-A4` ditutup di `a7e14d8`. Dua temuan tidak menahan merge dan dikerjakan di P21-02:

- **`P21-01-A5`:** modul `probe_cleanup` ikut publik di build produksi, padahal hanya untuk alat uji. Ia menutup semua posisi di luar daftar awal.
- **`P21-01-A6`:** `execution` bergantung pada `aiges-data`, sedangkan ARCHITECTURE 12.1 melarangnya. Asalnya prompt lead yang memakai lokasi interim `TO-06`. Klien bersama perlu pindah ke crate kecil per provider.

## 3. Batas bukti

- Belum ada request yang dikirim ke Exness, demo sekalipun. Server uji adalah tiruan.
- Perilaku bila SL ditolak, konflik kunci idempotensi, dan status operasi di server nyata: `NOT PROVEN`.
- `OrderAuthorization` belum terikat ke isi order; pengikatan dikerjakan P21-02 dengan tipe dari P15-01.

---

## Audit PR #151 (uji akun demo, 30 Des 2026)

Kode PR ini ditulis lead, jadi diaudit sesi `cb` (DeepSeek), bukan lead (K-57).

**Verdict `cb` pada `c81c6e1`: PASS WITH FINDINGS.** Ringkasan buktinya:

- 120.000 harga acak bernoise biner: 0 salah satu tick, selalu sama dengan `parse_price_json_to_points`; presisi berlebih asli, teks, dan notasi ilmiah ditolak.
- Semua `operation_id` di laporan cocok dengan log; alat uji tidak ikut di build rilis dan menolak jalan tanpa `--kirim-order-demo` tanpa mencetak rahasia.
- Tiga mutasi tertangkap oleh assert. Mutasi keempat (`check_refused` tanpa kode alasan) **NOT RUN**: butuh broker.
- Temuan: `P21-01-A10` s.d. `-A13`. Semuanya diterima lead dan diperbaiki.

**Verifikasi ulang `cb` pada `1cce72c`: PASS**, tidak ada temuan baru. `P21-01-A7` s.d. `-A13` ditutup.

Dengan uji akun demo lulus, syarat `FR-BOT-22` untuk P21-01 dan P21-02 terpenuhi **untuk akun demo**. Akun live tetap terkunci. `P21-01-A6` tetap terbuka.
