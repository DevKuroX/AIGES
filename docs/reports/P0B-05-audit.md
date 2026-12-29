# Laporan Audit — Batch P0B-05 (PR #140)

| Field | Nilai |
|---|---|
| PR | [#140](https://github.com/DevKuroX/AIGES/pull/140) (`feat/p0b-05-b11-preregistration` → `main`) |
| SHA dasar | `301bdec` |
| Commit diaudit | `81c2ed8` |
| Perubahan auditor | Dokumen dan penggabungan `main`. Kode produksi dan test tidak diubah |
| Auditor | Claude Opus 5.6, sesi terpisah dari pelaksana (sesi `agy2`, Gemini) |
| Tanggal | 29 Des 2026 |
| Keputusan | **PASS; merge (squash)** setelah CI hijau di SHA kepala |

Alasan diaudit: ini satu-satunya pintu data harga asli ke strategi. Kalau bocor, pra-registrasi tidak ada artinya.

## 1. Yang diperiksa

Data uji adalah harga karangan yang **diberi label** `reconstructed_historical`, di DB sementara. Tidak ada harga asli yang dibuka. Biner produksi dijalankan dengan jam proses dimajukan 40 hari (`LD_PRELOAD`) karena program menolak tanggal di masa depan.

| Pemeriksaan | Hasil |
|---|---|
| 8 skenario acak (7 pair) lewat `derive-daily-bars` lalu `run-ewmac --data-purpose forward`, dibandingkan dengan model auditor yang ditulis dari spesifikasi | 0 perbedaan pada 2.656 keputusan |
| Peran keputusan: sebelum 2027-01-04 `pre_activation_replay`, sejak itu `forward` | Cocok di semua keputusan; replay tidak punya penilaian akun |
| Swap penuh dan swap nol | Swap penuh 44 dari 44 REJECT; swap nol 17 ALLOW dan 27 REJECT, semuanya berlabel eksploratif |
| Libur penuh yang pasarnya buka lagi pukul 22:00 UTC (`P0A-25-A2`) | Dua hari seperti ini ada di setiap skenario dan tidak masuk hitungan bar |
| Jalankan ulang | Tidak menambah keputusan |
| Penolakan lewat biner produksi: evaluasi historis (parameter dan config), data asli mengaku sintetis, data sintetis mengaku forward, koreksi sintetis tercampur, kalender v0.3, kalender/biaya/gap/aturan/spesifikasi instrumen diubah, profil gap sintetis, pra-registrasi ditambah 1 byte | Semuanya exit bukan nol dan 0 baris tersimpan |
| Pembentuk bukti khusus test di biner produksi | 0 kemunculan |
| Digest demo sintetis | Sama: `4d8a41cb…` (swap nol), `8ced8ec0…` (swap penuh); trial `SP-03` tetap 0 |
| Perubahan `crates/research/src/ewmac.rs` | Hanya penerimaan bukti; rumus, ambang, dan urutan keputusan tidak berubah |

Mutasi kode (15 dari 15 tertangkap) dijalankan pelaksana dan tidak diulang auditor.

## 2. Temuan

Tidak ada temuan baru pada kode. `P0A-25-A2` ditutup lewat pemeriksaan di atas.

## 3. Batas bukti

- Belum dijalankan pada harga Exness asli. Itu bagian `P0B-19`.
- Model biaya masih eksploratif dan satuan swap belum terbukti, jadi penilaian risiko bukan bukti hasil trading.
- Ambang `OD-08` belum ditetapkan. Evaluasi historis tetap terkunci.
- Kalender berisi 13 tanggal yang belum diumumkan Exness; tanggal yang masuk jendela timeout muncul sebagai bukti di kartu sinyal.
