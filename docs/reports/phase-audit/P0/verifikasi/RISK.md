# Verifikasi independen: fix P0 RISK

- Commit yang diperiksa: `0057237` (branch `fix/p0-risk`) dibanding `origin/main` (`4d2156c`).
- Tanggal: 23 Des 2026. Verifier tidak ikut menulis perubahan ini.
- **Keputusan: DO NOT MERGE dulu.** Ada satu masalah yang menahan (B1). Perbaikannya kecil.
- Dampak nyata sekarang: tidak ada. `portfolio.rs` belum dipanggil jalur produksi.

## 1. Masalah yang menahan merge

### B1. Izin buka soft stop tidak terikat tanggal (temuan 01 belum selesai penuh)

- **Lokasi:** `crates/risk-event/src/portfolio.rs:94` (struct) dan `:204` (pemakaian).
- **Masalah:** `DailyStopState` tidak menyimpan tanggal. Kode tidak bisa tahu state itu milik hari ini atau kemarin. Bila pemanggil menggulir anchor tetapi lupa mengosongkan state, izin owner kemarin tetap berlaku hari ini.
- **Kenapa penting:** ini jalur fail-open. RISK.md temuan 01 juga menyebut bahwa izin reopen tidak terikat tanggal. Anchor basi ditolak kode, tetapi state basi tidak.
- **Bukan regresi baru:** di `origin/main` izin itu juga hanya boolean. Bedanya, sekarang izin ikut di state yang disimpan dan dikirim ulang, jadi lebih mudah terbawa.
- **Bukti** (anchor hari ini 10.000, state terbawa dari kemarin):

| State terbawa | Equity 9.650 (rugi 3,5%) | Arah |
|---|---|---|
| soft kena + reopen | `Allow`, lot 0,28 | **fail-open** |
| hanya reopen | `Allow`, lot 0,28 | **fail-open** |
| soft kena | `Halt` | aman, tetapi mengunci hari yang salah |
| hard kena | `Halt` | aman, tetapi mengunci hari yang salah |

- **Usulan fix:** tambah `trading_day: NaiveDate` di `DailyStopState`. Bila berbeda dari hari ini, hasilkan `Unknown` dan `HALT`, sama seperti anchor basi (`:161`). `Default` diganti pembuat state yang meminta tanggal.
- **Test:** state kemarin (reopen, soft, hard) dengan anchor hari ini harus `HALT`.

## 2. Masalah lain (tidak menahan, sebaiknya ikut diperbaiki)

| ID | Lokasi | Masalah | Bukti | Usulan |
|---|---|---|---|---|
| N1 | `portfolio.rs:427` | Kunci ganda beda huruf (`AUDUSD` dan `audusd`) tidak ditolak. Yang pertama menurut urutan peta dipakai diam-diam | Swap posisi 3,15 atau 0, tergantung model mana di kunci mana | Lebih dari satu yang cocok → `None` (HALT/REJECT) |
| N2 | `portfolio.rs:412` | `max_age_seconds` sangat besar membuat `Duration::seconds` panic. Bug baru dari commit ini | `i64::MAX` → panic di chrono | Pakai `Duration::try_seconds`; gagal → tidak segar |
| N3 | `portfolio.rs:412` | Umur maksimum negatif dianggap 0, bukan input salah | `-1` dengan waktu sama → `Allow` | Negatif → tidak segar |
| N4 | `portfolio.rs:1057` | Snapshot basi tetap mengubah state stop yang harus disimpan | Snapshot 3 hari lalu → `hard_stop_hit: true` | Jangan ubah state bila snapshot basi |
| N5 | `portfolio.rs:598` | Komentar masih menulis `[valid_from, valid_to]` | Baca kode | Ganti menjadi `valid_to)` |

Catatan N4: arahnya aman (mengunci, bukan membuka), tetapi data lama bisa mengunci akun sepanjang hari.

Dua batas lain dari baca kode, tidak dijalankan:

- Bid/ask milik proposal tetap tidak punya waktu. Temuan 05 hanya menyebut akun dan posisi terbuka.
- Umur maksimum datang dari pemanggil, bukan dari config seperti usulan temuan 05.

## 3. Status tiap temuan

| Temuan | Status | Catatan |
|---|---|---|
| 01 | **Sebagian** | Latch hard dan soft benar dalam satu hari. Tanggal state belum dicek (B1) |
| 02 | Selesai | Horizon <= 0 dihitung satu malam terburuk |
| 03 | Selesai | Model per instrumen, contract size dicek. Lihat N1 |
| 04 | Selesai | Posisi → HALT, proposal → REJECT; base kosong juga ditolak |
| 05 | Selesai | Batas umur tepat diterima, lewat batas dan masa depan ditolak. Lihat N2, N3 |
| 08 | Selesai | Spread nol sah; quote terbalik atau nol → HALT |
| 09 | Selesai | Beda instrumen → REJECT |
| 10 | Selesai | V1 dan V2 memakai `>=`. V1 belum diuji di batas (M28) |
| 11 | Selesai | Kuantil 0,99 dan minimal 100 observasi wajib; jumlah per grup tetap dicek loader |
| 12 | Selesai | Kurs lebih besar yang dipakai, tidak tergantung urutan |
| 13 | Selesai | FX cost model hilang → HALT |
| 14 | Selesai | Status `Unknown`, anchor tidak digulir diam-diam |

Temuan 06, 07, 15, dan 16 memang di luar cakupan commit ini.

## 4. Bagian yang diperiksa dan tidak bermasalah

- **Urutan HALT:** snapshot basi → stop harian → input posisi → cost model → FX → gap → SL. Setiap cabang berhenti dengan lot 0.
- **Spread nol di `decision.rs`:** hanya melonggarkan `ask == bid`. `bid <= 0` dan `ask < bid` tetap ditolak. Pemanggil di luar test hanya `tier1.rs` dan perhitungan biaya di `decision.rs`.
- **Masa berlaku setengah terbuka:** profil sementara di jalur portfolio sudah diberi akhir +1 detik, jadi tidak menolak dirinya sendiri.
- **`nights_over_horizon`:** minimum 1. Nilai sangat besar sekarang mentok di batas atas, tidak lagi terpotong.

## 5. Test lama yang diedit

- Lima test memakai `no_swap_model`. Angka harapan tidak berubah.
- Cek silang: kode `origin/main` dijalankan dengan lima test itu, hanya cost model-nya diganti ke `no_swap_model`. Hasil: 50 lulus, 0 gagal. Jadi edit itu hanya mematikan swap, dan tidak menutupi regresi.
- `nights_over_horizon(0) = 1` dan `(-1) = 1` sesuai usulan temuan 02. Nilai lama 0 memang perilaku yang salah.
- Swap tetap diuji di test lain, termasuk `aud_non_positive_horizon_still_pays_swap`.

## 6. Mutasi

33 mutasi dengan test `aiges-risk-event` dan `aiges-domain`: **27 tertangkap, 6 lolos**, 0 gagal kompilasi.

| Mutasi yang lolos | Lokasi | Perlu test? |
|---|---|---|
| M04: equity awal hari `<= 0` → `< 0` | `portfolio.rs:169` | **Ya** |
| M05: equity awal hari <= 0 diberi status `Normal` | `portfolio.rs:169` | **Ya**, ini fail-open |
| M11: quote currency kosong diterima | `portfolio.rs:434` | **Ya** |
| M28: `gap_for` V1 `>=` → `>` | `decision.rs:606` | **Ya**, bagian dari temuan 10 |
| M14: contract size posisi <= 0 diterima | `portfolio.rs:814` | Opsional; masih tertahan cek contract size cost model |
| M18: malam meluap menjadi 0 | `portfolio.rs:668` | Opsional; horizon tidak realistis |

Yang tertangkap mencakup latch hard dan soft, reopen melawan hard stop, batas umur snapshot, contract size, base currency, instrumen berbeda, urutan kurs, spread nol, quote terbalik, dan ambang loader.

## 7. Bukti dan batas verifikasi

- Kode asli: domain 72 lulus, risk-event 63 lulus, 0 gagal. Diulang setelah semua mutasi dikembalikan, hasil sama.
- `cargo fmt --check`: lulus.
- Tidak dijalankan: clippy, test workspace penuh, PoC asli dari RISK.md, dan hitung ulang 6.000 kasus. Status temuan memakai test baru di commit ini, mutasi, probe sendiri, dan baca kode.

## 8. Putaran 2: commit `cf62b68`

**Keputusan: MERGE.** Bagian 1 sampai 7 di atas adalah hasil putaran 1. `range-diff` menunjukkan commit pertama tidak berubah setelah rebase, jadi hanya `cf62b68` yang diperiksa.

| Poin | Hasil |
|---|---|
| B1 state hari lain | Selesai. State kemarin atau besok → `HALT`. Izin reopen hari ini tetap bekerja |
| N1 kunci ganda | Selesai. Posisi → `HALT`, proposal → `REJECT`, juga bila salah satu contract size berbeda |
| N2, N3 umur ekstrem | Selesai. `i64::MAX` tidak panic; negatif → `HALT`, untuk akun dan quote |
| N4 latch dari equity lama | Selesai. State pemanggil tidak berubah, untuk snapshot basi dan dari masa depan |
| N5 komentar | Selesai |

Test: domain 72 lulus, risk-event 66 lulus, 0 gagal. `cargo fmt --check` lulus. Clippy dan test workspace penuh tidak dijalankan.

Mutasi: dari 6 yang lolos di putaran 1, 4 sekarang tertangkap (M04, M05, M11, M28). M14 dan M18 tetap lolos; keduanya opsional.

Tujuh mutasi baru pada baris yang berubah: 3 tertangkap, 4 lolos.

| Mutasi baru yang lolos | Perlu test? |
|---|---|
| Cek tanggal anchor (`trading_day != today`) dihapus | **Ya.** Dulu dijaga test anchor basi. Sekarang helper test memberi state tanggal yang sama dengan anchor, jadi cek state menutupinya. Kode benar, hanya test yang melemah. Tambah kasus: anchor kemarin, state hari ini |
| Tanggal state dari masa depan diterima | Opsional; probe menunjukkan kode sudah `HALT` |
| Cek umur negatif dihapus | Opsional; hanya berpengaruh untuk nilai negatif yang sangat besar |
| Umur meluap dianggap nol | Tidak perlu; arahnya aman |
