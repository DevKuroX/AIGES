# Product

<!-- impeccable:product-schema 1 -->

Konteks produk untuk pekerjaan UI. Dibaca skill `impeccable` sebelum merancang (K-19). Ini ringkasan [`docs/PRD.md`](PRD.md); kalau berbeda, PRD yang berlaku dan file ini diperbaiki. Tampilan ada di [`docs/design.md`](design.md), bukan di sini.

## Platform

web

## Users

Trader forex, saham global, dan crypto yang menjalankan AIGES di PC atau VPS miliknya, lalu memantaunya dari PC dan HP Android. Satu pemilik per instalasi.

**Satu tampilan untuk semua orang.** UI tidak membedakan pemula dan master, dan tidak punya sakelar mode. Yang berbeda hanya cara memakainya (K-22):

- **Per tahap:** lihat analisis, periksa alasannya, lalu buka posisi sendiri.
- **Full-auto:** nyalakan bot, lalu pantau kerjanya.

Orang yang sama boleh memakai keduanya pada waktu yang sama. Trader yang belum bisa membaca chart tetap harus bisa memahami apa yang sedang terjadi dan apa risikonya.

## Product Purpose

AIGES menganalisis pasar, menguji setiap sinyal setelah biaya, dan menjalankan bot di dalam batas risiko yang ditetapkan pengguna. Berhasil berarti pengguna bisa menjawab tiga hal tanpa bantuan: apa yang sedang dikerjakan sistem, kenapa, dan berapa yang bisa hilang.

## Positioning

Setiap sinyal, termasuk yang kalah dan yang diputuskan untuk tidak diambil, dinilai SAKSI setelah biaya dan bisa ditelusuri buktinya. Bot tidak bisa melonggarkan batas risiko.

## Operating Context

- Engine berjalan 24 jam di PC atau VPS. Menutup UI tidak menghentikan engine.
- Dipakai berjam-jam di samping chart, sering lewat HP saat tidak di depan PC.
- Harga bergerak terus. Data lama yang tampak baru adalah kesalahan serius.
- Forex dan saham di hari kerja, crypto juga di akhir pekan.

## Capabilities and Constraints

- Chart dan alat gambar, order manual, papan bot, Signals, SAKSI, Events, Risk, dan status engine.
- **Order manual:** pelanggaran batas risiko hanya diperingatkan, order tetap bisa dikirim setelah dikonfirmasi (K-21, `FR-BOT-29`).
- **Kill switch** menghentikan semua posisi baru, termasuk manual. Menutup posisi selalu boleh (K-23).
- **Bot:** selalu tunduk pada Event Gate, Risk Engine, dan token otorisasi. Tidak ada pengecualian.
- Level otomasi L0 sampai L3 per akun (PRD Bab 7.10).
- ABSTAIN, LOCKOUT, dan penolakan Risk adalah keputusan yang sah, bukan error.
- UI hanya berbicara dengan Engine API. UI tidak menyimpan kredensial broker.
- Istilah: `ABSTAIN`, `Event Gate`, `SAKSI`, `Net RR`, `R`, `Kill switch`. Artinya ada di PRD Bab 16.

**Belum diputuskan:** framework frontend (`OD-07`), cara pairing perangkat (`TO-05`), bahasa selain yang dipakai sekarang.

## Brand Commitments

- Nama: AIGES.
- Bahasa tampilan (K-22): istilah trading berbahasa Inggris seperti Order, Stop loss, dan Signals. Kalimat penjelasan berbahasa Indonesia, menyapa dengan "kamu".
- Acuan visual yang mengikat: prototipe di [`docs/ui/reference/`](ui/reference/README.md) (K-20).

## Evidence on Hand

- Belum ada bukti strategi yang untung dan belum ada pengguna selain owner. Jangan membuat testimoni, jumlah pengguna, atau klaim profit.
- Angka di prototipe berasal dari harga acak. Jangan disalin ke produk atau materi promosi.

## Product Principles

1. Risiko terlihat sebelum aksi.
2. Setiap keputusan sistem punya alasan yang bisa dibaca.
3. Diam juga keputusan, dan ditampilkan setara dengan sinyal.
4. Pengguna memegang kendali: bot tidak pernah menyala sendiri, dan order manual di atas batas diperingatkan, bukan dihalangi.
5. Data yang belum ada dinyatakan belum ada.

## Accessibility & Inclusion

- Target kontras teks WCAG 2.1 AA. Pengecualian yang diterima ada di `docs/design.md` bagian Colors.
- Warna bukan satu-satunya penanda naik, turun, atau status.
- Bisa dipakai dengan keyboard di PC dan satu tangan di HP.
