# Laporan Audit — Batch P0A-21 (PR #114)

| Field | Nilai |
|---|---|
| PR | [#114](https://github.com/DevKuroX/AIGES/pull/114) (`feat/p0a-21-derived-bars` → `main`) |
| SHA dasar | `399a348` |
| Commit diaudit | `ca59924`; kode akhir sesudah fix auditor `fe9f503`. Kode produksinya sama dengan `7a79982` |
| Fix auditor | `8b6b186` (A1, A2), `a50ac0c` (A3), `af8aa90` (A4), `7a79982` dan `fe9f503` (hanya test). Tidak mengubah skema, format data, atau kriteria terima |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Verifikator | Satu agen berkonteks baru, bukan pembuat fix: **SETUJU** untuk `ca59924..7a79982` (Bab 6) |
| Tanggal | 26 Des 2026 |
| CI | 4 job hijau di `ca59924` (run [`51911243926`](https://github.com/DevKuroX/AIGES/actions/runs/51911243926)) dan di `7a79982` (run [`51913577827`](https://github.com/DevKuroX/AIGES/actions/runs/51913577827)). CI SHA kepala dicatat di komentar PR saat merge |
| Keputusan | **Merge (squash)** sesudah CI hijau di SHA kepala. Sesudah `7a79982` hanya satu test dan dokumen yang berubah |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked`: 671 lulus, 0 gagal, 1 ignored di `ca59924`, sama dengan laporan pembuat. Di `7a79982`: 675 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`, sudah ada sebelumnya). `fe9f503` menambah satu test. Python SAKSI 38/38 |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | Semua file di `Touches` ditambah file batch itu sendiri. Migrasi 0001 sampai 0013 tidak berubah. Tanpa dependency dan `JobType` baru |
| Perintah lain di CLI | Pemisahan argumen ke struct (`75b63be`) diperiksa: daftar flag dan teks bantuan yang lama tidak berubah, dan urutan argumen ke setiap fungsi sama |
| Status | `roadmap-status` OK; batch `Selesai` di commit laporan ini |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Sama dengan agregasi manual, bid dan ask terpisah | PASS | Hitungan Python auditor dari DB sumber v4, ditulis terpisah: 28.224 bar, 0 perbedaan OHLC, volume, jumlah input, batas waktu, dan `available_at` |
| 2. Koreksi H1 menghasilkan versi baru | PASS sesudah A1 dan A2 | Di `ca59924` versi baru bisa memuat H1 yang belum diterima, dan koreksi yang dibalik hilang |
| 3. Forex tanpa Sabtu dan Minggu, crypto tujuh bar | PASS | 0 bar akhir pekan pada DB forex; crypto hanya data uji |
| 4. Tidak tersedia sebelum H1 terakhirnya | PASS | `available_at` cocok di semua bar; mutasi A5 dan A6 |
| 5. Hari belum berakhir tanpa bar, jam hilang tercatat | PASS sesudah A3 dan A4 | Di `ca59924`, `--now-utc` di masa depan diterima |
| 6. Jalan ulang tanpa baris baru | PASS sesudah A1 | Di `ca59924`, satu koreksi baru pada hari yang punya H1 telat menyimpan ulang versi lama |
| 7. Tautan ke semua H1 dan versi algoritma | PASS | Himpunan tautan setiap bar sama persis dengan H1 yang seharusnya; 674.826 dari 674.826 terpakai |

## 3. Jalur asli

| Uji | Hasil |
|---|---|
| Salinan DB forex v4 naik ke v14, tujuh pair | Semua jumlah baris tabel lama sama, `quick_check` ok, `foreign_key_check` kosong. Tujuh digest sama dengan laporan pembuat |
| Penilaian jam hilang | Dibandingkan dengan jam pasar New York dari auditor: 294 bar `GAP`. 58 bar berbeda pada jam di tepi buka atau tutup pasar, karena kalender yang sudah ada memberi kelonggaran satu jam untuk DST. Dari 58 itu, 56 tetap `GAP`; dua sisanya USDCHF 8 Agustus 2022 (bid dan ask), yang kehilangan jam 7 Agustus 21:00 UTC tetapi tercatat `FRESH`. Perilaku kalender itu sudah ada sebelum batch ini |
| `kill -9` saat WAL mencapai 0,1, 1, dan 3 MB, di tengah transaksi (kode `a50ac0c`; jalur simpan tidak berubah sesudahnya) | 0 baris tersimpan tiap kali; jalan ulang memberi 4.032 bar, 96.404 tautan, dan digest yang sama |
| Uji acak lewat binary: H1 telat dan koreksi datang bergantian | `ca59924`: pelanggaran di 91 urutan, antara lain 711 pembacaan `as_of` lama yang berubah dan 628 tautan ke H1 yang belum diterima. `7a79982`: 50 urutan, 622 kali jalan, 0 pelanggaran, dan tampilan terbaru sama dengan DB yang dibangun sekaligus |

## 4. Uji mutasi

**21 dari 21 tertangkap**, semuanya saat test berjalan. Kode tanpa mutasi lulus lebih dulu sebagai pembanding.

| Kelompok | Mutasi |
|---|---|
| Batch | M1 (Minggu jadi bar sendiri), M6 (hari belum berakhir), M8 (versi pertama dari H1 terbaru), M14 (cabang `corrects` di trigger), M15 (`price_basis` hilang dari kunci) |
| Fix auditor | `received_at` tidak dinaikkan; versi serentak tidak digabung; versi lama ditambah lagi; kepala dicocokkan dengan hash saja; `--now-utc` masa depan; batas bukan jam bulat; `recorded_at` dari `--now-utc`; hitungan berhenti di bar terakhir; libur dihitung tak terjelaskan |
| Kode pembuat | `as_of` mengabaikan `received_at`; `available_at` mengabaikan input; kualitas buruk ikut dipakai; H1 Sabtu masuk Jumat; `low` memakai maksimum; hari yang tepat berakhir sekarang; H1 yang tepat tutup sekarang |

Yang terakhir lolos di `7a79982`. Kodenya benar, tetapi tidak dijaga test; `fe9f503` menambah `day_ending_exactly_now_uses_its_last_h1`.

Satu putaran dibuang: dua worktree auditor berbagi folder build, sehingga cargo memakai hasil build worktree lain. Semua mutasi diulang dengan folder build terpisah.

## 5. Temuan

### `P0A-21-A1` (High, menahan) — H1 telat terbaca oleh keputusan sebelum H1 itu diterima — diperbaiki

- **Expected:** `received_at` versi baru sama dengan `received_at` H1 yang mengubahnya (Bab 4.5), dan setiap bar dibaca dalam versi yang diketahui saat dipakai (K-27).
- **Actual di `ca59924`:** bar 4 Juni disimpan tanpa jam 15:00, lalu jam 10:00 dikoreksi 6 Juni, lalu jam 15:00 datang 8 Juni. Sesudah itu `as_of` 7 Juni berubah dari high 1,5 dengan 23 input menjadi 1,9 dengan 24 input.
- **Akar masalah:** rantai versi dibangun ulang dengan H1 telat di semua versinya, tetapi versi hasil koreksi lama tetap memakai `received_at` 6 Juni. Rantai itu lalu ditambahkan seluruhnya ke riwayat, dan ditambahkan lagi setiap kali ada koreksi berikutnya.
- **Fix `8b6b186`:** bila riwayat tersimpan bukan awalan rantai baru, `received_at` dinaikkan ke waktu H1 telat diterima, dan hanya versi yang belum tersimpan yang ditambahkan.
- **Test:** `a1_late_h1_after_a_correction_never_changes_an_earlier_decision`, gagal sebelum fix.
- **Batas:** lihat `P0A-21-A7`.

### `P0A-21-A2` (Medium, menahan) — koreksi yang dibalik hilang dari riwayat — diperbaiki

- **Actual di `ca59924`:** koreksi yang masuk lalu dibalik di antara dua kali jalan tidak disimpan, karena hanya hash terbaru yang dibandingkan. `as_of` di antaranya berbeda dengan H1 (kriteria 2).
- **Fix `8b6b186`**, test `a2_correction_reverted_between_runs_keeps_the_intermediate_version` (gagal sebelum fix) dan bagian akhir test A1. Pesan commit menyebut "store every correction"; itu tidak berlaku untuk kombinasi di `P0A-21-A7`.

### `P0A-21-A3` (Low) — masukan CLI yang tidak masuk akal diterima — diperbaiki

`--now-utc` di masa depan bisa membentuk bar untuk hari yang belum berakhir; batas hari 00:30 memotong bar H1; `recorded_at` berisi nilai `--now-utc`, bukan waktu tulis. Fix `a50ac0c`, test `a3_future_now_and_split_hour_boundary_are_refused_and_recorded_at_is_real` (gagal sebelum fix).

### `P0A-21-A4` (Low) — hari tanpa bar sesudah bar terakhir tidak dilaporkan — diperbaiki

Hitungan berhenti di bar terbaru, jadi data yang mandek dilaporkan sebagai nol hari kosong. Kedua hitungan itu juga belum punya test. Fix `af8aa90`, test `a4_days_without_bar_run_to_the_last_ended_day_and_split_by_calendar` (gagal sebelum fix). Pada DB forex, yang datanya berakhir 18 Desember, EURUSD sekarang melaporkan 2 hari terjelaskan (25 Desember) dan 16 tidak (sebelumnya 8), bid dan ask dihitung terpisah.

### `P0A-21-A5` (Medium, terbuka, tidak menahan) — kualitas bar tidak ikut berubah saat kalender diperbarui

Hash input tidak memuat kalender, dan versi kalender tidak disimpan di baris. Bila libur lama ditambahkan ke kalender sesudah bar dibentuk, bar itu tetap `GAP`, sedangkan `missing_hours_total` di keluaran sudah 0. Diuji dengan 24 Desember 2026. Sesuai Bab 4.6 ("input sama → tidak ada baris baru"), dan arahnya aman untuk libur yang ditambahkan. Sebaliknya, bar yang terlanjur `FRESH` karena kalender keliru juga tidak berubah. Bar baru bisa dibentuk dengan `--algorithm-version` lain. Perlu keputusan sebelum label kualitas dipakai strategi (P0B-06).

### `P0A-21-A6` (Low, terbuka, tidak menahan) — hari yang semua H1-nya dikoreksi menjadi tidak layak

Versi baru tidak dibuat, jadi versi lama tetap menjadi yang terbaru. Sebaliknya, bila semua H1 awalnya tidak layak lalu dikoreksi, versi harian pertama terlihat sebelum koreksinya diterima (verifikator V4). Keduanya belum bisa terjadi lewat adapter yang ada, yang hanya menyimpan H1 `FRESH` dan `GAP`.

### `P0A-21-A7` (Medium, terbuka, tidak menahan) — koreksi sebelum H1 telat baru terlihat bersama H1 telat itu

Ditemukan verifikator (V1), direproduksi auditor. Bila koreksi lalu H1 telat masuk di antara dua kali jalan, versi antaranya tidak disimpan. Contoh: koreksi 6 Juni dan H1 telat 8 Juni diproses sekaligus; `as_of` 7 Juni tetap memberi versi sebelum koreksi. Ini data yang lebih lama, bukan data masa depan, dan tampilan terbaru benar. Memperbaikinya butuh memutar ulang dari input versi yang tersimpan. Bereskan atau putuskan sebelum P0B-06.

### `P0A-21-A8` (Low, terbuka, tidak menahan) — satu versi berlebih

Ditemukan verifikator (V2): dua koreksi dengan `received_at` persis sama dan satu kali jalan di antaranya. Nilai `as_of` benar dan jalan ulang tidak menambah lagi.

### `P0A-21-A9` (Medium, terbuka, tidak menahan) — jam mesin mundur membuat koreksi salah terpilih

Ditemukan verifikator (V3) di kode pembuat, direproduksi auditor. Koreksi 1,5 diterima 10 Juni, lalu koreksi 1,7 untuk jam yang sama bertanggal 8 Juni karena jam mundur. H1 terbaru 1,7, tetapi bar harian terbaru memakai 1,5. Bar harian mengurutkan koreksi menurut `received_at` sesuai tulisan Bab 4.5, sedangkan tabel H1 menurut `observation_id`. Hanya terjadi bila jam mundur melewati koreksi sebelumnya, tetapi hasilnya salah tanpa peringatan. Bereskan sebelum P0B-06; belum ada job yang memakai bar ini.

`P0A-18-A4` (`rowid` -1) berlaku juga untuk kedua tabel baru. `F-10` ditutup: bar harian sekarang dibentuk dari H1 dan tidak memakai bar harian broker.

## 6. Verdict verifikator

Ditempel utuh. V1 dicatat sebagai `P0A-21-A7`, V2 sebagai `A8`, V3 sebagai `A9`, V4 di `A6`.

<details>
<summary>Laporan lengkap, verdict SETUJU</summary>

## Verifikasi independen PR #114, fix auditor `ca59924..7a79982`

**SHA yang diperiksa:** `7a799821dc9763eb66c4c94e9d2c5b55455112f0afe35ab35f9a381780acedef` (= kepala PR saat dicek). Commit: 8b6b186, a50ac0c, af8aa90, 7a79982. Saya bukan pembuat perubahan ini. Verifikasi memakai worktree dan folder target sendiri; keduanya sudah dihapus.

**Ringkas:** keempat fix (A1–A4) benar untuk masalah yang disebut. Tidak ada kebocoran masa depan pada urutan waktu normal. Ada 1 sisa Medium di rentang ini yang tidak menahan (V1), dan 2 bug lama di luar rentang.

### Test yang dijalankan di 7a79982

| Perintah | Hasil |
|---|---|
| `cargo test --locked -p aiges-worker --test p0a21_derived_bars` | 7 passed, 0 failed |
| `cargo test --locked -p aiges-data derived_bars` | 7 passed, 0 failed |
| `cargo test --locked -p aiges-storage p0a` | 9 passed, 0 failed, 1 ignored (`p0a10_local_rejection_diagnostic`) |

CI PR di GitHub: 4/4 hijau (hanya dibaca statusnya). Diff hanya menyentuh 4 file: tidak ada perubahan migrasi, skema, atau kriteria terima. Tidak ada test lama yang diubah atau dihapus.

### Perbaikan yang dikembalikan satu per satu (test tetap)

Semua gagal saat berjalan (rc=101), bukan saat kompilasi.

| # | Yang dikembalikan | Test yang gagal |
|---|---|---|
| R1 | A1: `received_at` tidak dinaikkan | `a1_late_h1_…` |
| R2 | A1: pencarian versi yang sudah tersimpan dihapus | `a1_late_h1_…` (jalan ulang menambah baris) |
| R3 | A1: penggabungan `received_at` yang sama dihapus | `a1_late_h1_…` |
| R4 | A2: kembali membandingkan hash terakhir saja | `a1_late_h1_…`, `a2_correction_reverted_…` |
| R5 | A1+A2: logika lama utuh | `a1_late_h1_…`, `a2_correction_reverted_…` |
| R6 | A3: `--now-utc` masa depan diterima | `a3_future_now_…` |
| R7 | A3: batas hari 00:30 diterima | `a3_future_now_…` |
| R8 | A3: `recorded_at` = `--now-utc` | `a3_future_now_…` |
| R9 | A4: hitungan berhenti di bar terakhir | `a4_days_without_bar_…` |
| R10 | A4: hitungan explained/unexplained tertukar | `a4_days_without_bar_…` |

### Skenario sendiri

**Uji acak.** Isinya H1 telat, koreksi, koreksi dibalik, 1–2 bar per halaman, `received_at` sama, dan beberapa kejadian di antara dua jalan. Datanya crypto `calendar_day`, 2 hari, lewat fungsi derive, persist, dan `as_of` yang asli (bukan CLI). Seed yang sama dijalankan pada kode storage lama sebagai pembanding.

| Pemeriksaan (80 skenario, 336 jalan) | `derived_bars.rs` storage dari ca59924 | 7a79982 |
|---|---|---|
| `as_of` memuat H1 yang belum diterima | 371 | **0** |
| `as_of` waktu lampau berubah sesudah jalan berikutnya | 97 | **0** |
| Jalan ulang tanpa input menambah baris atau mengubah digest | 0 | **0** |
| Tampilan terbaru beda dari DB yang dibangun sekaligus | 0 | **0** |
| DB sekaligus tidak setara dengan agregasi `load_intraday_bars_as_of(t)` | 0 | **0** |
| `as_of` basi: koreksi atau H1 yang sudah diterima belum tampak (V1) | 358 | **84** |

- Angka baris 1, 2, dan 6 adalah jumlah kejadian per titik waktu, bukan jumlah skenario.
- H1 pertama yang sudah ada saat jalan pertama tidak dihitung bocor, karena `load_intraday_bars_as_of` memakai aturan yang sama.
- Sekitar seperempat skenario memakai `available_at = received_at`. Kesetaraan dengan H1 dan kolom "basi" tidak dinilai di situ, karena bar harian memang ditahan sampai semua inputnya tersedia. Adapter Exness dan Binance memakai `available_at = period_end`.
- Putaran pertama uji ini memberi alarm palsu "bocor" dan "berubah" karena kesalahan di alat uji saya. Alatnya diperbaiki; tabel di atas dari putaran kedua.

**Skenario bernama.** Versi awal jam t0, jalan pertama t1.

| Skenario | Hasil di 7a79982 |
|---|---|
| Dua H1 telat, jalan tiap kali | Benar, satu versi per kejadian |
| Dua H1 telat di antara dua jalan (t2, t5) | Tidak bocor. H1 t2 baru tampak di t5 (V1) |
| Koreksi atas H1 telat, lalu dibalik | Benar, 3 versi pada t2, t4, t6 |
| Koreksi t2, H1 telat t6, tanpa jalan di antaranya | Tidak bocor. Koreksi t2 baru tampak di t6 (V1) |
| Koreksi t2, dibalik t4, H1 telat t6, tanpa jalan di antaranya | Tidak bocor. Kedua versi antara hilang (V1) |
| H1 telat dan koreksinya, `received_at` sama | Benar |
| Dua koreksi, `received_at` sama, jalan di antaranya | Nilai benar, satu baris berlebih (V2) |

### Temuan

**V1 — Medium, di rentang ini, tidak menahan.** Bila koreksi dan H1 telat masuk di antara dua jalan yang sama, dan H1 telat datang belakangan, versi antara tidak disimpan.
- Bukti: high awal 101, koreksi t2 menjadi 201, H1 telat t6. `as_of(t2..t5)` tetap 101. Kalau koreksinya sempat dibalik, tidak ada jejaknya sama sekali.
- Penyebab: `versions_to_append` menaikkan semua versi ke waktu H1 telat lalu menggabungkannya. Komentar kodenya menyebut ini. Klaim commit 8b6b186 "store every correction" jadi tidak berlaku untuk kombinasi ini.
- Kenapa tidak menahan: arahnya data basi, bukan look-ahead. Nilainya sama dengan yang sudah tersimpan sebelum jalan itu, versi terbaru benar, dan DB sekaligus tetap setara dengan H1. Bab 4.5 menerima bahwa riwayat DB bertahap bisa berbeda. Kode lama lebih buruk: H1 telat bocor sejak t2.
- Saran: catat di `bug_finding.md` dan di keterbatasan laporan P0A-21. Perbaikan yang tepat: putar ulang dari input versi pertama yang tersimpan, dengan H1 telat sebagai kejadian pada `received_at`-nya. Selesaikan atau putuskan sebelum bar ini dipakai job riset (P0B-06).

**V2 — Low, di rentang ini, tidak menahan.** Dua halaman dengan `received_at` persis sama dan satu jalan di antaranya membuat versi lama tersimpan ulang (2 baris untuk 1 perubahan; kode lama 1 baris). Nilai `as_of` benar, dan jalan ulang tidak menambah lagi.

**V3 — Medium, sudah ada sebelum rentang ini, tidak menahan fix ini.** Bila jam PC mundur di antara dua koreksi bar H1 yang sama, bar harian terbaru bisa salah.
- Bukti: koreksi 200 diterima t5, lalu koreksi 300 bertanggal t4. H1 terbaru = 300 (urutan `observation_id`, sesuai catatan AUD-P0-STORAGE-25 di kode), tetapi bar harian terbaru memakai 200.
- Penyebab: `derive_daily_bars_from_h1_versions` mengurutkan koreksi menurut `received_at`, sesuai tulisan Bab 4.5. Uji acak jam mundur: 28 ketidaksetaraan dengan H1.
- Jarang terjadi, tetapi hasilnya harga salah tanpa peringatan. Perlu masuk `bug_finding.md`.

**V4 — Low, sudah ada sebelum rentang ini, tidak menahan.** Bila semua H1 awal satu hari berkualitas selain `FRESH`/`GAP`, versi harian pertama dibentuk dari koreksi tetapi disimpan dengan `corrects = NULL`, sehingga terlihat sebelum koreksinya diterima. Hari yang semua inputnya berubah menjadi tak terpakai juga tetap menampilkan versi lama. Adapter Exness dan Binance saat ini hanya memberi `FRESH`/`GAP` untuk bar, jadi belum bisa terjadi lewat jalur itu. Asalnya disimpulkan dari kode derive yang tidak berubah di rentang ini, bukan dari menjalankan kode lama.

**Administrasi sebelum merge (AUDIT 5.1 dan 6):** di 7a79982 belum ada entri `P0A-21-A1..A4` di `docs/`, dan belum ada `docs/reports/P0A-21-audit.md`. Keduanya wajib ada sebelum merge.

### Yang tidak diperiksa

- PoC forex nyata tidak diulang. Fix A4 bisa mengubah angka hari tanpa bar pada PoC, karena hitungan kini sampai hari terakhir yang sudah berakhir.
- Seluruh test workspace, clippy, fmt, dan Windows tidak saya jalankan; hanya status CI yang dibaca.
- Kode ca59924 di luar jalur derive, persist, dan `as_of`, termasuk migrasi 0014 dan refactor `main.rs`.
- Uji acak lewat binary CLI, forex dengan kalender, dan bid/ask bersamaan. Itu hanya tercakup oleh test yang ada.
- DB yang sudah berisi baris buatan kode ca59924.

VERDICT: SETUJU

</details>

## 7. Yang tidak dibuktikan

- Crypto dan koreksi H1 pada data nyata; keduanya hanya data uji. DB crypto nyata menunggu P0A-16.
- Kebenaran harga provider, dan libur sebelum Desember 2026 yang belum ada di kalender.
- `kill -9` dan DB forex hanya diuji di Linux. Windows dibuktikan oleh CI.
