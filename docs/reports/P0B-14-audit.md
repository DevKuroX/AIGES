# Laporan Audit — Batch P0B-14 (PR #119)

| Field | Nilai |
|---|---|
| PR | [#119](https://github.com/DevKuroX/AIGES/pull/119) (`fix/p0b-14-gap-calibration-pit` → `main`) |
| SHA dasar | `1de0aa3` |
| Commit diaudit | `a831d70`; kode akhir sesudah fix auditor `7a97c60` |
| Fix auditor | `9ce3f0e` (A1), `0dc1126` (A2, A3, A4), `2a93712` dan `7a97c60` (A5), `0fd6f25` (hanya test). Tidak mengubah format profil, ambang, kuantil, atau kriteria terima |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Verifikator | Satu agen berkonteks baru, bukan pembuat fix. Menolak dua kali, lalu **SETUJU** untuk `a831d70..7a97c60` (Bab 6) |
| Tanggal | 26 Des 2026 |
| CI | 4 job hijau di `a831d70` (run [`51975476154`](https://github.com/DevKuroX/AIGES/actions/runs/51975476154)). Hijau juga di `0fd6f25` dan `2a93712`. Di `7a97c60` (run [`52016304271`](https://github.com/DevKuroX/AIGES/actions/runs/52016304271)) tiga job hijau dan Windows merah karena satu test recorder; lihat Bab 5. CI SHA kepala dicatat di komentar PR saat merge |
| Keputusan | **Merge (squash)** sesudah CI hijau di SHA kepala. Sesudah `7a97c60` hanya dokumen yang berubah |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked`: 685 lulus, 0 gagal, 1 ignored di `a831d70`, sama dengan laporan pembuat. Di `7a97c60`: 693 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`, sudah ada sebelumnya). Python SAKSI 38/38 |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | Semua file di `Touches` ditambah file batch itu sendiri. Tanpa migrasi dan dependency baru |
| Status | `roadmap-status` OK; batch `Selesai` di commit laporan ini |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Data sesudah batas tidak berpengaruh | PASS | DB forex asli, `EURUSD` dan `USDJPY`, batas 2023-06-15 12:00 UTC. 87.388 baris sesudah batas diubah, atau dihapus di salinan lain, dan 400 koreksi yang diterima belakangan ditambahkan: file sama byte demi byte |
| 2. Lompatan libur masuk lintas penutupan | PASS | Hitungan Python auditor cocok di kedua kelompok, 7 dari 7 pair; mutasi M4 |
| 3. Di bawah 100 observasi ditolak | PASS | Batas 2021-02-01: 99 observasi, kelompok tidak tersedia di 7 pair |
| 4. Data melewati awal masa berlaku ditolak | PASS | Mutasi D1 dan D2 |
| 5. Harga di luar grid ditolak | PASS | Test loader dibaca dan lulus; profil v0.2 dibuat ulang auditor, sama byte demi byte dengan yang ter-commit |
| 6. Label `FRESH`/`GAP` tidak berpengaruh | PASS | 105.420 label diacak di DB forex asli: file sama byte demi byte |
| 7. Label retrospektif di setiap hasil Risk | PASS sesudah A1 | Di `a831d70`, label bergantung pada urutan input bila dua profil punya G sama. Batasnya di A6 dan A7 |
| 8. Versi, sumber, `data_cutoff`, `recorded_at` wajib | PASS sesudah A3 | Di `a831d70`, sumber selalu tertulis Exness walau datanya dari provider lain |

Yang tertutup hanya data leakage. **Selection leakage belum tertutup** (K-41: P0B-05, P0C-02, P0D-01).

## 3. Jalur asli

DB yang dipakai: salinan `p0a-16/db1`, SHA-256 `40a9e582…`, belum canonical (K-40). Hash sumber sesudah audit sama dengan sebelumnya.

| Uji | Hasil |
|---|---|
| Hitungan terpisah | Script Python auditor membaca SQLite langsung. Jumlah bar, awal dan akhir data, jumlah observasi, p50, p95, p99, dan maksimum cocok untuk 7 pair di tiga batas: 2026-12-18 22:00, 2021-03-01, dan 2021-02-01 UTC |
| Batas paling awal untuk B-11 dan D-02 | 2021-03-01: 103 observasi lintas penutupan di 7 pair; sebulan sebelumnya 99. Sama dengan laporan pembuat |
| Lubang data di bawah 12 jam | 2 per pair, masuk kelompok dalam sesi |
| Masukan yang salah | Simbol ganda, timeframe tanpa bar, dan simbol dengan digit lain (`BTCUSD`): error, tanpa file |

## 4. Uji mutasi

**18 dari 18 tertangkap**, semuanya saat test berjalan. Dua di antaranya lolos di putaran pertama, sehingga test ditambah di `0fd6f25`: seri yang diputus lewat hash, dan batas tahun `--valid-days`.

| Kelompok | Mutasi |
|---|---|
| Batch | M2 (versi terkini, bukan `as_of`), M4 (`GAP` dibuang), M13 (label selalu tidak ada) |
| Fix auditor | Seri mengikuti urutan input; hash diabaikan; seri dibalik; cek sumber dihapus; listing provider lain; `recorded_at` masa depan; batas tahun |
| Kode pembuat | Penanda posisi terbuka hilang; penanda ringkasan hanya dari proposal; lompatan hanya dari bid; batas 12 jam digeser; digit yang kurang diterima; `data_period_end` melewati `data_cutoff`; `data_cutoff` melewati `recorded_at`; profil yang dibuat tepat saat keputusan dianggap retrospektif |

Mutasi atas fix A5 dijalankan verifikator (Bab 6). Dua lolos dan diterima: cek awal hanya mempercepat kegagalan karena cek kedua tetap menahan, dan `create_new` pada file sementara benar tetapi belum dijaga test.

## 5. Temuan

### `P0B-14-A1` (Medium, menahan) — label retrospektif bergantung pada urutan profil — diperbaiki

- **Expected:** hasil dan labelnya tidak bergantung pada urutan `gap_profiles` (kriteria 7).
- **Actual di `a831d70`:** dua profil dengan G sama, satu dibuat sesudah keputusan. Yang pertama di daftar yang dirujuk, jadi label muncul atau hilang tergantung urutan. G yang sama mudah terjadi karena harga berada di grid.
- **Fix `9ce3f0e`:** seri dimenangkan profil yang dibuat terakhir, lalu hash yang lebih besar. Profil retrospektif dengan G yang sama selalu terlihat. G yang terpilih tidak berubah.
- **Test:** `a1_equal_gap_retrospective_label_does_not_depend_on_profile_order`, gagal sebelum fix.

### `P0B-14-A2` (Medium, menahan) — run yang gagal meninggalkan profil — diperbaiki

Bila DB sumber berubah selama kalibrasi, program keluar dengan error sesudah profil tertulis. Fix `0dc1126` memeriksanya sebelum menulis. Test `a2_source_changed_during_run_leaves_no_new_profile`, gagal sebelum fix.

### `P0B-14-A3` (Medium, menahan) — data provider lain ditulis bersumber Exness — diperbaiki

- **Actual di `a831d70`:** listing dicari dari potongan nama. Pada salinan DB yang diberi listing `EURUSD` kedua dari provider lain, 17.269 bar provider itu yang dipakai, dengan `source` tetap Exness dan exit 0.
- **Dampak sekarang:** belum ada; DB P0A-16 hanya memuat Exness.
- **Fix `0dc1126`:** memakai ID listing Exness yang persis. Test `a3_same_symbol_from_another_provider_is_not_used`, gagal sebelum fix.

### `P0B-14-A4` (Low) — masukan CLI yang tidak masuk akal — diperbaiki

`--recorded-at` di masa depan diterima, dan `--valid-days` yang terlalu besar membuat program panic. Fix `0dc1126`, test `a4_future_recorded_at_and_overflowing_valid_days_are_rejected`, gagal sebelum fix.

### `P0B-14-A5` (Medium, menahan) — `--out` bisa menimpa DB sumber — diperbaiki

- **Actual:** di `a831d70`, `--out` yang menunjuk DB sumber menimpanya, lalu program keluar dengan error. Fix A2 dari auditor memperburuknya: di `0dc1126` program melaporkan sukses. Ditemukan verifikator (V1).
- **Fix pertama `2a93712` belum cukup:** folder induk yang belum ada (`nope/../aiges.sqlite`) dan hard link masih lolos (W1, W2).
- **Fix `7a97c60`:** profil ditulis ke file sementara, divalidasi, lalu diganti nama ke tujuan, sehingga file yang sudah ada tidak pernah ditulisi. Path diperiksa lagi sesudah folder tujuan pasti ada.
- **Test:** empat test `a5_…`. Tiga gagal sebelum fix; test DB berupa symlink sudah lulus di `2a93712` dan ditambahkan untuk menjaga perilaku itu.
- **Efek samping yang diterima:** `--out` berupa symlink ke profil lama kini diganti file biasa, izin file kembali ke bawaan, dan nama yang diawali `aiges.sqlite` di folder data ditolak.

### `P0B-14-A6` (Medium, terbuka, tidak menahan) — `--recorded-at` bisa dimundurkan

Profil yang dibuat hari ini dengan `--recorded-at` tanggal lampau terbaca seolah sudah ada saat keputusan, sehingga tidak berlabel K-41. Auditor menjalankannya dengan nilai yang sama dengan `--data-end`: diterima. Argumen itu diminta kriteria 1, jadi tidak diubah di sini. Usul: P0B-05 mengunci waktu pembuatan bersama hash profil.

### `P0B-14-A7` (Low, terbuka, tidak menahan) — `SignalCard` tidak membawa label

Hasil Risk membawa label sesuai Bab 4.4, tetapi kartu yang menampilkan ukuran dan risikonya tidak. Perlu ditambahkan sebelum kartu dipakai untuk simulasi historis. Usul: P0C-02.

### `P0B-14-A8` (Low, terbuka, tidak menahan) — perubahan yang hanya masuk ke `-wal` tidak terdeteksi

`source_unchanged=true` hanya memeriksa file utama. Angka profil tidak berubah di uji verifikator.

### `P0B-14-A9` (Low, terbuka, tidak menahan) — file sementara tertinggal bila proses dimatikan paksa

Profil lama dan DB utuh, dan run berikutnya tetap sukses.

### CI Windows merah di `7a97c60`: `AUD-P0-WORKER-37`, bukan dari PR ini

`holidays_stay_closed_for_majors_and_crosses_after_the_daily_refresh` gagal dengan `database is locked` saat test membuka DB yang sedang dipakai recorder. Test ini sudah tercatat kadang gagal di Windows, dan PR ini tidak menyentuh recorder atau storage. Semua test P0B-14 lulus di Windows pada run itu, kecuali test DB berupa symlink yang hanya ada di Unix. Target test sesudah `recorder_loop` tidak sempat jalan di run itu. Pesan errornya ditambahkan ke registry; penyebabnya belum diketahui. Merge tetap menunggu CI hijau penuh di SHA kepala.

**Temuan lama yang ditutup:** `P0B-03-A6`, `AUD-P0-DATA-13`, `AUD-P0-RESEARCH-17`.

## 6. Verdict verifikator

Ketiganya ditempel utuh. V2 dicatat sebagai `P0B-14-A8`, V4 sebagai `A6`, X3 sebagai `A9`. V3, W3, dan X1 adalah celah test; V3 dan W3 sudah ditutup. X2 dan X4 ada di "efek samping" A5.

<details>
<summary>Putaran 1, `0dc1126`: TIDAK SETUJU</summary>

VERDICT: TIDAK SETUJU

**Rentang:** `a831d709e725eb0060118c1ef462bfe6d73cb020f0ba15d26d9f7a8015bec9aa..0dc1126f105ad832e6a97c96d141d025c05640368143a82cc802548ca2f16a8d` (`9ce3f0e` = A1; `0dc1126` = A2, A3, A4).

**Alasan:** keempat fix bekerja dan masing-masing punya test yang menangkap revert-nya. Tapi fix A2 membawa satu regresi (V1): kasus yang dulu keluar dengan error sekarang dilaporkan sukses dengan label palsu, padahal DB sumber sudah tertimpa. Ini masuk kriteria menahan di AUDIT.md 5.0. Perbaikannya kecil.

**Baca diff terhadap kontrak**
- Tidak ada perubahan skema, format profil, ambang, kuantil, batas 12 jam, atau kriteria terima.
- Hanya 4 file yang berubah, semuanya ada di `Touches`.
- A1: G yang dipilih tetap yang terbesar. Pemecah seri hanya memengaruhi profil mana yang dirujuk.
- A3: ID listing memakai `exness_listing_id`, fungsi yang juga dipakai registrasi Exness.

**Perintah dan hasil** (Linux, `--locked`, lewat `flock`)

| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-risk-event --lib` | 78 passed, 0 failed, 0 ignored |
| `cargo test -p aiges-worker --test p0b14_gapcal` | 10 passed, 0 failed, 0 ignored |
| Test a2, a3, a4 diulang 25x | 0 gagal |
| `cargo clippy -p aiges-worker -p aiges-risk-event --all-targets -- -D warnings` | bersih |
| `cargo fmt --all -- --check` | exit 0 |

**Revert satu per satu** (hanya kode produksi; semua yang tertangkap gagal saat test berjalan, bukan saat kompilasi)

| Revert | Hasil | Test penangkap |
|---|---|---|
| A1: kembali ke `g > *cur` | tertangkap | `a1_equal_gap_retrospective_label_does_not_depend_on_profile_order` |
| A2: cek sumber kembali ke sesudah tulis | tertangkap ("failed run left a profile behind") | `a2_source_changed_during_run_leaves_no_new_profile` |
| A3: pencarian listing lama | tertangkap (isi profil berbeda) | `a3_same_symbol_from_another_provider_is_not_used` |
| A4a: cek `--recorded-at` masa depan dimatikan | tertangkap | `a4_future_recorded_at_and_overflowing_valid_days_are_rejected` |
| A4b: `Duration::days` lama | tertangkap (panic chrono, bukan exit 1) | test a4 yang sama |
| Tambahan: pemecah seri `sha256` dihapus | **LOLOS** (78 passed) | tidak ada (V3) |
| Tambahan: filter `year() <= 9999` dimatikan | **LOLOS** (10 passed) | tidak ada (V3) |

**Serangan sendiri** (test sementara, sudah dihapus)
1. `--out` menunjuk ke DB sumber: **tembus**, lihat V1.
2. Penulis WAL aktif selama kalibrasi: 4 run, 3–4 commit per run. Profil identik byte demi byte dengan run bersih, tapi perubahan sumber tidak terdeteksi (V2).
3. Empat profil dalam 24 urutan, dua skenario, dengan posisi terbuka GBPUSD: G sama, `recorded_at` sama dengan hash berbeda, dan profil retrospektif ber-G lebih kecil. Hasil selalu sama; label mengikuti profil yang dipilih.
4. Argumen aneh:
   - `--valid-days` 0, -5, 5000000, dan i64 max, serta `--valid-from 9999-12-31` + 1 hari: error bersih, tanpa file.
   - `--symbols` `SPOT`, `EXNESS_OTC`, `EUR/USD`, `GBPUSD` yang tidak ada di DB, dan `EURUSD,eurusd`: error bersih, tanpa file.

**Temuan**

| ID | Severity | Lokasi | Bukti | Menahan merge? |
|---|---|---|---|---|
| V1 | Medium | `apps/worker/src/bin/aiges-gapcal.rs:331-335`, `:388`, `:409` | Dengan `--out <data-dir>/aiges.sqlite`, DB sumber tertimpa teks TOML. Biner `a831d70`: exit 1, `source_unchanged=false`. Biner HEAD: **exit 0**, `source_unchanged=true`, `size_after=909312`, padahal isi file sudah `# AIGES conditi…`. Penimpaannya bug lama; laporan sukses palsunya baru dari rentang ini, karena cek dipindah ke sebelum tulis dan labelnya jadi teks tetap | **Ya** |
| V2 | Low | `aiges-gapcal.rs:253`, `:331-332` | Hanya `aiges.sqlite` yang dicap, `-wal` tidak. Commit WAL saat run tetap menghasilkan `source_unchanged=true`. Sudah ada sebelum rentang ini, tapi komentar baru "a changed source never leaves a profile behind" terlalu luas. Angka profil tidak terpengaruh di uji ini | Tidak |
| V3 | Low | `portfolio.rs:678`, `aiges-gapcal.rs:249` | Dua cabang baru tidak dijaga test (dua mutasi LOLOS di atas). Perilakunya benar di serangan 3 dan 4 | Tidak |
| V4 | Low | `aiges-gapcal.rs:224-231` | Dari baca kode, tidak dijalankan: `--recorded-at` boleh diisi tanggal lampau asal >= `--data-end`, jadi profil yang dibuat hari ini bisa terlihat sudah ada dulu dan lolos dari label K-41. Sudah ada sebelumnya, dan argumennya dibutuhkan kriteria 1. Perlu dicatat, dan keputusannya bukan di fix ini | Tidak |
| V5 | Proses | `docs/` | Pencarian `P0B-14-A` di `docs/` pada HEAD: tidak ada hasil. Entri `bug_finding.md` dan laporan audit untuk A1–A4 wajib ada sebelum merge (AUDIT.md 5 dan 6) | Ya, sampai dicatat |

**Saran untuk V1:** tolak sebelum apa pun ditulis bila `--out` menunjuk ke file yang sama dengan `aiges.sqlite`, `-wal`, atau `-shm` (bandingkan path kanonik, termasuk symlink), ditambah test bahwa DB tetap utuh dan exit bukan 0. Perubahan itu perlu diverifikasi ulang.

**Belum diverifikasi**
- Windows tidak dijalankan. Dari baca kode, test a2 tetap deterministik di sana: bila penyalinan gagal karena file sedang dipakai, run tetap gagal tanpa output. Test a2 tidak memeriksa pesan error, jadi di kasus itu ia lulus karena alasan lain. Andalkan job CI Windows pada SHA kepala.
- Profil ter-commit v0.2 tidak dihitung ulang dari `db1` P0A-16 dengan biner HEAD (DB di luar batas akses gua).
- Suite workspace penuh, SAKSI Python, `roadmap-status`, `secret-scan`, dan status CI tidak dijalankan atau dicek.
- `--out` lewat symlink/hardlink atau ke `-wal`/`-shm` tidak diuji.

Worktree bersih di `0dc1126` (`git status` kosong), tanpa commit.

</details>

<details>
<summary>Putaran 2, `2a93712`: TIDAK SETUJU</summary>

VERDICT: TIDAK SETUJU

**Rentang ronde 2:** `0dc1126f105ad832e6a97c96d141d025c05640368143a82cc802548ca2f16a8d..2a937120f472579c39986ebb48569234a6b8d550afd4f5cf6df7d9f18c033a66` (`0fd6f25` test saja; `2a93712` = A5). Penilaian merge untuk seluruh `a831d70..2a93712`.

**Alasan:** V1 baru tertutup sebagian. Bentuk yang gua laporkan dulu sekarang ditolak, begitu juga symlink, path relatif, dan file sidecar. Tapi dua bentuk `--out` lain masih menimpa DB sumber dengan **exit 0** dan `source_unchanged=true` (W1, W2). Akibatnya sama dengan V1, jadi masih menahan menurut AUDIT.md 5.0. Sisa rentang (A1–A4) gua setujui.

**Perintah dan hasil** (Linux, `--locked`, lewat `flock`)

| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-risk-event --lib` | 78 passed, 0 failed, 0 ignored |
| `cargo test -p aiges-worker --test p0b14_gapcal` | 11 passed, 0 failed, 0 ignored |
| Test a2–a5 diulang 20x | 0 gagal |
| `cargo clippy -p aiges-worker -p aiges-risk-event --all-targets -- -D warnings` | bersih |
| `cargo fmt --all -- --check` | exit 0 |

**Revert** (hanya kode produksi; semua yang tertangkap gagal saat test berjalan)

| Revert | Hasil | Test penangkap |
|---|---|---|
| A5: panggilan `refuse_out_on_source` dihapus | tertangkap | `a5_output_path_on_the_source_database_is_refused` (DB tertimpa) |
| A5: `canonicalize(out)` untuk file yang sudah ada | tertangkap | a5 (symlink) |
| A5: resolusi lewat direktori induk | tertangkap | a5 (`-wal`) |
| A5: abaikan huruf besar/kecil | tertangkap | a5 (`AIGES.SQLITE-journal`) |
| A5: awalan nama menjadi nama persis | tertangkap | a5 (`-wal`) |
| A5: cek terhadap `data_dir` saja dihapus | **LOLOS** (11 passed) | tidak ada (W3) |
| A5: cek terhadap induk DB asli saja dihapus | **LOLOS** (11 passed) | tidak ada (W3) |
| Ulangan: pemecah seri `sha256` (lolos di ronde 1) | tertangkap | a1 |
| Ulangan: filter `year() <= 9999` (lolos di ronde 1) | tertangkap | a4 |
| Ulangan: A1, A2, A3, A4a, A4b | tertangkap semua | a1, a2, a3, a4, a4 |

**Serangan pada `--out`** (test sementara, sudah dihapus)

| Kasus | Exit | DB utuh |
|---|---|---|
| `<data-dir>/nope/../aiges.sqlite`, `nope` belum ada | **0** | **TIDAK** |
| `new/../aiges.sqlite` relatif dari dalam data dir | **0** | **TIDAK** |
| Hard link `hl.toml` ke `aiges.sqlite` | **0** | **TIDAK** |
| Symlink menggantung ke `aiges.sqlite-wal` yang belum ada | 0 | ya, tapi TOML tertulis lewat link itu |
| Data dir berupa symlink, `--out` ke path asli | 1 | ya |
| `--out` ke DB lewat symlink direktori | 1 | ya |
| DB berupa symlink, `--out` ke file asli atau `-wal`-nya | 1 | ya |
| `aiges.sqlite` dan `./aiges.sqlite` dari dalam data dir | 1 | ya |
| `--out` berupa direktori | 1 | ya |
| Sah: induk belum ada (`a/b/c.toml`), nama relatif, `aiges.sqlite` di direktori lain, timpa profil lama | 0 | ya |
| `aiges.sqlite.profile.toml` di data dir | 1 | ya (penolakan berlebih, tapi aman) |

**Temuan**

| ID | Severity | Lokasi (`aiges-gapcal.rs`) | Bukti | Menahan merge? |
|---|---|---|---|---|
| W1 | Medium | `:142-143`, `:433`, `:437` | Bila induk `--out` belum ada, cek langsung `Ok(())`. Lalu `create_dir_all` membuat `nope`, sehingga `nope/..` menjadi data dir dan DB tertimpa. Komentar "A parent that does not exist yet cannot be the source directory" salah, dan docstring yang menjanjikan `..` ditolak tidak terpenuhi | **Ya** |
| W2 | Medium | `:128`, `:437` | Hard link tidak terlihat oleh `canonicalize`; `fs::write` memotong isi file yang sama. Exit 0, `source_unchanged=true` | **Ya** (akibat sama dengan W1, walau lebih jarang) |
| W3 | Low | `:161-162` | Dua cabang cek tidak dijaga test sendiri-sendiri karena saling menutupi saat DB bukan symlink. Perilaku kasus DB symlink benar di serangan gua | Tidak |
| W4 | Low | `:131-146` | Symlink menggantung ke `-wal` lolos cek. DB utama tetap utuh | Tidak |

Status temuan ronde 1:
- V1: tertutup sebagian (W1, W2).
- V2: sekarang diakui jujur di komentar kode sebagai A8; tidak menahan.
- V3: tertutup.
- V4: tidak disentuh rentang ini; tidak menahan.
- V5: langkah administratif, tidak dihitung.

**Saran** (belum gua uji): tulis profil ke file sementara baru di direktori induk, lalu `rename` ke `--out`. Itu mengganti entri direktorinya, bukan isi file, jadi hard link dan symlink tidak lagi merusak DB. Jalankan juga `refuse_out_on_source` sekali lagi sesudah `create_dir_all`, tepat sebelum tulis, untuk menutup W1. Tambah test untuk induk yang belum ada + `..`, hard link, dan DB berupa symlink.

**Belum diverifikasi**
- Windows tidak dijalankan. Penilaian berikut dari baca kode dan pengetahuan umum API-nya: W1 kemungkinan tidak muncul karena `..` dirapikan sebelum file dibuka; W2 tetap mungkin di NTFS; kasus symlink di test a5 hanya jalan di Unix.
- Profil ter-commit v0.2 tidak dihitung ulang dari `db1` P0A-16.
- Suite workspace penuh, SAKSI Python, `roadmap-status`, `secret-scan`, dan status CI tidak dijalankan atau dicek.

Worktree bersih di `2a93712` (`git status` kosong), tanpa commit.

</details>

<details>
<summary>Putaran 3, `7a97c60`: SETUJU</summary>

VERDICT: SETUJU

**Rentang ronde 3:** `2a937120f472579c39986ebb48569234a6b8d550afd4f5cf6df7d9f18c033a66..7a97c605e93ba23b25fca846730488d5277109ad90cd09480323ae040a997e0d`. Verdict berlaku untuk seluruh `a831d70..7a97c60` pada SHA kepala itu.

**Alasan:** W1 dan W2 tertutup. Dari semua serangan `--out` yang gua jalankan, tidak ada lagi yang merusak DB sumber atau melaporkan kegagalan sebagai sukses. Tidak ada temuan yang menahan menurut AUDIT.md 5.0. Skema, format profil, ambang, dan kriteria terima tidak berubah; 4 file yang berubah semuanya ada di `Touches`.

**Syarat merge di luar verdict ini:** CI hijau di SHA kepala, termasuk job Windows (tidak gua cek), serta entri `bug_finding.md` dan laporan audit (administratif).

**Perintah dan hasil** (Linux, `--locked`, lewat `flock`)

| Perintah | Hasil |
|---|---|
| `cargo test -p aiges-risk-event --lib` | 78 passed, 0 failed, 0 ignored |
| `cargo test -p aiges-worker --test p0b14_gapcal` | 14 passed, 0 failed, 0 ignored |
| Test a2–a5 (7 test) diulang 20x | 0 gagal |
| `cargo clippy -p aiges-worker -p aiges-risk-event --all-targets -- -D warnings` | bersih |
| `cargo fmt --all -- --check` | exit 0 |

**Revert** (hanya kode produksi; semua yang tertangkap gagal saat test berjalan)

| Revert | Hasil | Test penangkap |
|---|---|---|
| Cek kedua sesudah `create_dir_all` | tertangkap | `a5_output_through_a_missing_parent_is_refused` (DB tertimpa) |
| Cek awal saja | **LOLOS** (14 passed) | tidak ada; hanya untuk gagal lebih cepat, cek kedua tetap menahan |
| Kedua cek | tertangkap | 3 test a5 |
| `rename` diganti tulis langsung ke target | tertangkap | `a5_output_on_a_hard_link_never_writes_into_the_source` |
| Hapus file sementara saat gagal | tertangkap | test hard link yang sama |
| Cek hasil resolusi symlink `--out` | tertangkap | `a5_output_path_on_the_source_database_is_refused` |
| Cek entri langsung | tertangkap | 2 test a5 |
| Lindungi hanya sisi data dir, atau hanya sisi DB asli | tertangkap keduanya | `a5_output_on_a_symlinked_source_is_refused_on_both_sides` |
| Awalan nama menjadi nama persis | tertangkap | 2 test a5 |
| Abaikan huruf besar/kecil | tertangkap | `a5_output_path_on_the_source_database_is_refused` |
| `create_new` menjadi `create` + `truncate` | **LOLOS** (14 passed) | tidak ada (X1) |
| Ulangan A1, pemecah seri hash, A2, A3, A4a, A4b, batas tahun 9999 | tertangkap semua | a1, a1, a2, a3, a4, a4, a4 |

**Serangan `--out`: biner `a831d70` lawan `7a97c60`, argumen sama**

| Kasus | Lama: exit / DB utuh | Baru: exit / DB utuh |
|---|---|---|
| `nope/../aiges.sqlite` (absolut dan relatif) | 1 / tidak | 1 / ya |
| `x/y/../../aiges.sqlite-wal`, induk belum ada | 0 / ya | 1 / ya |
| Hard link ke DB | 1 / tidak | 0 / ya, profil sah menggantikan link |
| Symlink ke DB, juga symlink berantai | 1 / tidak | 1 / ya |
| Data dir berupa symlink; `--out` lewat symlink direktori | 1 / tidak | 1 / ya |
| DB berupa symlink: `--out` ke link atau file asli | 1 / tidak | 1 / ya |
| DB berupa symlink: `--out` ke `-wal` file asli | 0 / ya | 1 / ya |
| `aiges.sqlite`, `./aiges.sqlite` dari dalam data dir | 1 / tidak | 1 / ya |
| Symlink menggantung ke `-wal` (W4) | 0 / ya | 0 / ya, link diganti dan `-wal` tidak ditulis |
| `aiges.sqlite/`, `--out` direktori, `..`, induk berupa file | 1 / ya | 1 / ya |
| Sah: induk baru, nama relatif, `aiges.sqlite` di direktori lain, timpa profil lama, symlink ke profil lama, nama 240 karakter | 0 / ya | 0 / ya; **isi file dan stdout identik** |

**Kegagalan yang dipicu** (shim `LD_PRELOAD`, profil lama sudah ada di target)
- `write` gagal ENOSPC di tengah, `fsync` gagal EIO, `rename` gagal EACCES: exit 1, profil lama utuh, DB utuh, tanpa file sementara tersisa.
- Proses mati tepat sebelum `rename`: profil lama dan DB utuh. Satu file `.p.toml.tmp-<pid>` tertinggal; run berikutnya tetap sukses.
- 12 run bersamaan ke `--out` yang sama: semua exit 0. Dari 384 pembacaan selama run, 0 berisi file setengah jadi. Tidak ada file sementara tersisa.

**Temuan** (tidak ada yang menahan)

| ID | Severity | Lokasi (`aiges-gapcal.rs`) | Bukti |
|---|---|---|---|
| X1 | Low | `:181` | `create_new` tidak dijaga test. Perilakunya benar dari baca kode |
| X2 | Low | `:174-199` | Efek samping pindah ke `rename`, dibanding `a831d70`: symlink `--out` diganti file biasa, bukan ditulis lewat link; mode file kembali ke bawaan (0600 menjadi 0664); direktori read-only dengan file yang bisa ditulis sekarang exit 1; nama 250 karakter sekarang exit 1 (dulu 0). Semua yang gagal melapor jelas |
| X3 | Low | `:174-205`, `:471` | File sementara tertinggal bila proses dimatikan paksa. Direktori kosong `nope` tertinggal sesudah W1 ditolak |
| X4 | Low | `:145-156` | `aiges.sqlite.profile.toml` di data dir ikut ditolak (dulu sukses). Aman, hanya terlalu ketat |

**Status temuan sebelumnya**
- Tertutup: V1, V3, W1, W2, W3, W4.
- Masih terbuka, tidak menahan, perlu dicatat di registry: V2 (commit yang hanya masuk `-wal` tidak terdeteksi, A8) dan V4 (`--recorded-at` tanggal lampau bisa menghindari label K-41; dari baca kode, tidak dijalankan).

**Belum diverifikasi**
- Windows tidak dijalankan. Dari baca kode: handle ditutup sebelum `rename`, `std::fs::rename` mengganti file yang sudah ada, dan kedua sisi perbandingan path sama-sama dikanonikkan. Test hard link dan "target berupa direktori" ikut jalan di Windows, jadi job CI Windows adalah buktinya. Test DB symlink hanya jalan di Unix.
- Profil ter-commit v0.2 tidak dihitung ulang dari `db1` P0A-16. Kesamaan byte di atas dari DB sintetis EURUSD.
- Suite workspace penuh, SAKSI Python, `roadmap-status`, `secret-scan`, dan status CI tidak dijalankan atau dicek.

Worktree bersih di `7a97c60` (`git status` kosong), tanpa commit. File bantu uji masih ada di `/tmp/claude-1000/s/059219669402/scratchpad`.

</details>

## 7. Yang tidak dibuktikan

- Selection leakage; pemakaian profil di simulasi (P0C-02).
- Jalur koreksi pada DB forex asli yang memang punya koreksi: `db1` tidak punya, jadi koreksinya disisipkan auditor.
- Profil gap crypto, dan kesamaan feed demo dengan akun real.
- DB berupa symlink di Windows: test-nya hanya jalan di Unix.
