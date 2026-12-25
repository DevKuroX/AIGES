# Laporan Audit — Batch P0C-09 (PR #106)

| Field | Nilai |
|---|---|
| PR | [#106](https://github.com/DevKuroX/AIGES/pull/106) (`fix/p0c-09-saksi-price-version` → `main`) |
| SHA dasar | `b95fa47` |
| Commit diaudit | `e2e5789` |
| Perubahan auditor | `3f1d98f`: hanya test. Kode produksi tidak diubah, jadi verifikator tidak diperlukan (AUDIT Bab 1) |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Tanggal | 25 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau di SHA kepala |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked` di Linux pada `e2e5789`: 632 lulus, 0 gagal, 1 ignored (sudah ada sebelumnya), sama dengan laporan pembuat. Sampel BEI tersedia. Python SAKSI 38/38, `run.py` OK |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | 13 file: 12 di `Touches` ditambah file batch itu sendiri. Migrasi lama tidak berubah, tanpa dependency baru |
| Test lama | Hanya jumlah migrasi (11 menjadi 12) dan pembersihan tabel baru di satu test `raw_payloads.rs`. Tidak ada asersi yang dilonggarkan |
| Status | `roadmap-status` OK |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Jalur asli: binary `main` lawan binary PR

Binary release dari `b95fa47` dan `e2e5789` menjalankan `run-saksi-shadow` pada salinan DB yang sama: 18.571 bar BEI (`idx_equity_eod_professional`), keputusan 18 Jan sampai 5 Feb 2021, 10.724 record. DB dibuat binary lama (skema versi 11), jadi binary baru juga menjalankan migrasi 0012. "Sama" berarti isi laporan, semua hash ledger, dan semua hash keputusan identik.

| Skenario | Hasil |
|---|---|
| Data BEI apa adanya (tanpa `available_at`) | Sama; 18.571 bar terhitung tanpa `available_at` |
| Run lama versi 11 diulang dengan binary baru | `duplicate_identical`, ledger tidak berubah, menjadi layak bukti |
| `available_at` diisi waktu tutup | Sama |
| 986 bar dikoreksi jauh sesudah keputusan (sebagian dua kali) | Binary baru sama persis dengan run tanpa koreksi; binary lama menghasilkan `run_id` lain; jumlah terkoreksi 986 |
| Koreksi masuk sesudah run, lalu run diulang di DB yang sama | `duplicate_identical`, jumlah terkoreksi 986 |
| Koreksi diterima sesudah tutup dan sebelum keputusan | Semua keputusan sama dengan `load_daily_bars_as_of` di binary lama; bar simulasi tetap versi pertama |
| Snapshot keputusan pada skenario itu, dicocokkan dengan query SQL terpisah | 274 snapshot untuk 274 sinyal, 50 memakai harga koreksi, 0 salah |
| Koreksi diterima sebelum bar tutup | Dipakai simulasi; sama dengan binary lama; jumlah terkoreksi 0 |
| Koreksi tepat saat tutup, dan 1 mikrodetik sesudahnya | Dipakai, dan tidak dipakai |
| `kill -9` 15 kali pada waktu berbeda, lalu diulang | 0 baris run, catatan, snapshot, atau ledger sesudah setiap kill; run ulang lengkap; `integrity_check` dan `foreign_key_check` bersih |
| 74.284 bar, 100 tanggal, release | 45,2 detik (663.960 KB) menjadi 24,4 detik (972.224 KB); laporan identik |

Waktu binary baru diukur sekali. Angka 300.000 bar di laporan pembuat tidak diulang.

## 3. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Koreksi belakangan tidak mengubah hasil | PASS | Bab 2; test `c1_c4_*` |
| 2. Koreksi sampai waktu keputusan dipakai | PASS | Bab 2; test `c2_c3_*` |
| 3. Snapshot setiap keputusan yang disimulasikan | PASS | Bab 2 (274 dari 274); test snapshot hilang (A1) |
| 4. Jumlah bar terkoreksi dan tanpa `available_at` | PASS | Bab 2 |
| 5. Pembaca bukti menolak run lama | PASS | Mutasi M7; test snapshot hilang (A1) |
| 6. Tanpa koreksi hasilnya identik | PASS | Bab 2; nilai beku `c6_*` |
| 7. Bar dimuat sekali, isi sama dengan `load_daily_bars_as_of` | PASS | Baca kode: satu query di luar perulangan tanggal; Bab 2; test `c7_*` (A1) |
| 8. DB versi 11 naik tanpa kehilangan | PASS | Bab 2; test migrasi gagal di tengah |

## 4. Uji mutasi

Semua yang tertangkap gagal saat test berjalan, bukan saat kompilasi.

| Mutasi | Hasil |
|---|---|
| M5, M7, M10 | Tertangkap |
| Auditor 1: simulasi selalu memakai versi pertama | **Lolos**, tertangkap sesudah A1 |
| Auditor 2: pembaca bukti tidak memeriksa snapshot yang hilang | **Lolos**, tertangkap sesudah A1 |
| Auditor 3: penyimpanan tidak memeriksa snapshot yang hilang | **Lolos**, tertangkap sesudah A1 |
| Auditor 4: bar yang belum tersedia ikut diberikan ke keputusan | Lolos, setara: strategi, profil, dan konteks pasar menyaring `available_at` lagi (`usable_at`), jadi hasilnya tidak berubah |
| Auditor 5: konteks pasar memakai versi pertama | **Lolos**, tertangkap sesudah A1 |
| Auditor 6: bar keputusan memakai versi pertama | Tertangkap |
| Auditor 7: hash bar tidak memuat harga penutupan | **Lolos**, tertangkap sesudah A1 |
| Auditor 8: catatan tidak ditulis saat run lama diulang | Tertangkap |

M1 sampai M4, M6, M8, M9, dan M11 tidak diulang auditor; hasilnya dari laporan pembuat.

## 5. Temuan

### `P0C-09-A1` (celah test) — ditutup

Kode sudah benar di Bab 2, tetapi lima mutasi di Bab 4 lolos dan semua test job hanya memakai satu tanggal keputusan. Test baru:

- `p0c09_correction_received_before_the_bar_closed_is_the_simulated_version`
- `p0c09_simulated_signal_without_decision_snapshot_is_refused`
- `p0c09_bar_version_hash_covers_every_price`
- `c7_multi_date_decisions_with_corrections_match_pre_change_code`: 14 keputusan di beberapa tanggal dengan bar terkoreksi. Nilai harapannya direkam dengan menjalankan test yang sama pada kode lama `b95fa47`.

Tidak ada bug kode yang ditemukan.

### Catatan

- Memori puncak naik (di Bab 2 sekitar 46%; laporan pembuat 21% pada 300.000 bar). Tidak melanggar kriteria terima.
- `evidence_eligible` bernilai `false` tanpa alasan bila pembaca bukti gagal. Sesudah run tersimpan, itu hanya bisa terjadi karena error penyimpanan.

## 6. Yang tidak dibuktikan auditor

- Pemakaian pembaca bukti oleh laporan (P0C-06) dan evaluasi statistik (P0D-03); keduanya wajib memakainya.
- Migrasi pada DB owner di `~/.local/share/AIGES`.
- Data provider yang benar-benar mengirim koreksi. Koreksi di Bab 2 dibuat auditor dari bar BEI asli.
- Di Windows hanya suite test lewat CI yang berjalan.
