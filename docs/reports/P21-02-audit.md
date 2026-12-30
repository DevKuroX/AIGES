# Laporan Audit — Batch P21-02 (PR #148)

| Field | Nilai |
|---|---|
| PR | [#148](https://github.com/DevKuroX/AIGES/pull/148) (`feat/p21-02-p2e1-order-state-machine` → `main`) |
| SHA dasar | `8775e17` |
| Commit diaudit | `2b90b91` (putaran 1) dan `cdf0af1` (putaran 2), dikembalikan; `eb92d74` (putaran 3), sempat diluluskan lalu dicabut; `a22b71c` (putaran 4) |
| Perubahan auditor | Dokumen saja |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (sesi `agy2`, Gemini) |
| Tanggal | 29 Des 2026 |
| Keputusan | **PASS.** Uji akun demo (`FR-BOT-22`) lulus 30 Des 2026: [`P21-02.md`](P21-02.md) Bab "Uji akun demo", diverifikasi sesi `cb` di PR #151 |

Alasan diaudit: ini satu-satunya kode yang mengirim order.

## 0. Kelulusan putaran 3 dicabut

Auditor meluluskan `eb92d74` sebelum CI selesai. CI Windows lalu gagal: dua penutupan untuk posisi yang sama sama-sama terkirim. CI tidak diulang. Auditor menelusuri penyebabnya dan membuktikan `P21-02-A7`, yang terlewat pada tiga putaran sebelumnya karena serangan auditor hanya menguji penutupan yang masih berjalan, bukan yang baru saja selesai.

## 1. Yang diperiksa

| Serangan auditor | Putaran 1 | Putaran 2 | Putaran 3 |
|---|---|---|---|
| Kill switch ditekan sesudah order disahkan; izin kedaluwarsa; dua order bersamaan (`P15-01-A5`, `-A6`) | Ditolak | Ditolak | Ditolak |
| Engine mati sesudah alarm posisi tanpa SL ditulis | Kill switch **mati** (`A1`) | Aktif | Aktif |
| Dua penutupan sebagian untuk posisi yang sama saat jawaban pertama tidak pasti | Dua request terkirim (`A2`) | Satu | Satu |
| Posisi buatan tangan sebelum order | Diakui sebagai order AIGES (`A3`) | Tidak diakui | Tidak diakui |
| Jam broker tertinggal 1 ms, posisi sah tanpa SL | Tidak diuji | Tidak dikenali, kill switch **mati** (`A5`) | Dikenali; juga pada selisih 10 menit ke dua arah |

Putaran 4 mengulang semua serangan di atas dengan hasil sama seperti putaran 3, ditambah:

| Serangan auditor | `eb92d74` | `a22b71c` |
|---|---|---|
| Penutupan A selesai di antara foto posisi B dan gerbang B; hasil kirim B tidak pasti dan broker tidak menjalankannya | B tercatat **`CLOSED`** padahal posisi masih terbuka (`A7`) | B ditolak `stale_position_snapshot`, 0 request |

`P21-02-A8` (jalur cepat meninggalkan `SUBMITTED` yang tidak pernah dikirim) ditemukan auditor dari kode dan dibuktikan pelaksana.

Dibaca baris per baris: urutan catat, kirim sekali, simpulkan; satu transaksi untuk tulisan yang berpasangan; tidak ada jalur kirim ulang; pengikatan izin ke isi order. Test P21-02 dijalankan ulang auditor di `a22b71c` (22 lulus, termasuk PoC SIGKILL); test balapan diulang 15 kali, semuanya lulus. Mutasi pelaksana tertangkap semua dan tidak diulang auditor.

## 2. Temuan

`P21-02-A1` s.d. `-A9`, `P15-01-A5` s.d. `-A7`, dan `P21-01-A5` ditutup. `P21-01-A6` (klien Exness bersama masih di `aiges-data`) tetap terbuka.

## 3. Batas bukti

- Putaran audit memakai server tiruan. Uji akun demo dijalankan sesudahnya (PR #151); akun live belum pernah dipakai.
- Jawaban status operasi Exness tidak memuat `position_id`. Posisi dikenali dari daftar posisi sebelum kirim, instrumen, arah, dan volume. Bila pengguna membuka posisi kembar di aplikasi Exness pada detik yang sama, hasilnya `UNKNOWN` dan butuh keputusan pengguna.
- Order market bisa terisi lebih buruk dari harga terburuk yang disetujui; broker tidak menegakkan batas itu.
- Pengguna yang menutup posisi langsung di aplikasi Exness bersamaan dengan AIGES tidak punya nomor urut di DB AIGES; pengaman `A7` tidak menjangkaunya. Perilaku foto posisi broker tepat sesudah penutupan belum terbukti sampai uji akun demo.
- Jeda minimal sebelum pengguna boleh menyelesaikan order `UNKNOWN` adalah keputusan owner.
