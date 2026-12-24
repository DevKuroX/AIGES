# Acuan UI AIGES

**Prototipe ini adalah source of truth tampilan AIGES** (keputusan owner K-20, 24 Des 2026). Bukan ilustrasi. Kalau dokumen lain berbeda dengan prototipe soal tampilan, prototipe yang benar.

Buka: jalankan `python -m http.server` di folder ini, lalu buka `http://localhost:8000`. Tidak butuh internet. Screenshot setiap layar ada di [`screens/`](screens/).

## Cara memakai (executor)

1. Buka prototipe dan coba layar yang akan dibangun, di lebar 1440 dan 390.
2. **Salin** markup, class, dan CSS layar itu. Jangan menggambar ulang dari deskripsi atau screenshot.
3. Ganti sumber datanya dengan Engine API. Komentar `SUMBER` di `aiges.js` menyebut kontraknya.
4. Bandingkan hasilnya dengan `screens/` di ukuran yang sama. Isi angka boleh beda; susunan, ukuran, warna, dan teks tidak.
5. Butuh layar atau elemen yang tidak ada di sini? **Berhenti dan laporkan.** Jangan mengarang. Prototipe ditambah dulu dan disetujui owner.

## Isi

| File | Asal | Aturan |
|---|---|---|
| `opentick.css` | OpenTick `5ca2a77`. Satu baris berbeda: gambar profil pembuatnya dibuang | Jangan diubah |
| `terminal.js` | Terminal OpenTick yang ditambal | Chart, alat gambar, order, posisi, alarm, replay. Dipakai ulang, bukan ditulis ulang |
| `engine.js` | Mesin simulasi OpenTick, instrumen dan akun diganti | Hanya untuk prototipe. Di produk diganti Engine API |
| `aiges.css` | Tambahan AIGES | Hanya memakai variabel warna `opentick.css` |
| `aiges.js` | Panel AIGES | Susunan dan teks dipakai. Perhitungannya contoh, diganti hasil engine |
| `LICENSE-OpenTick.txt` | MIT, © 2026 RitOnchain | Wajib ikut di setiap salinan dan di notice rilis (`FR-PLAT-05`) |

Tambalan pada `terminal.js`: titik sambung `AIGES`, dialog di dalam halaman sebagai ganti `prompt` dan `confirm`, menu yang tadinya terpotong header, judul chart ringkas di layar sempit, serta angka akun, leverage, dan biaya. Tombol promosi pembuat OpenTick dibuang.

## Yang di prototipe berbeda dengan produk

Bagian ini mengikuti PRD, bukan prototipe:

| Prototipe | Produk |
|---|---|
| Harga acak, 5 instrumen | Data dari Engine API. Tidak ada angka contoh |
| Lima bot langsung menyala | Semua bot mati sampai pengguna menyalakan (`FR-BOT-09`) |
| Bot dan sinyal dihitung di browser | Dihitung engine. UI tidak menghitung keputusan |
| L3 bebas dipilih | L2 dan L3 hanya untuk strategi yang lolos promosi (`FR-UX-02`) |
| Jadwal event contoh, jendela 15 menit | Kalender dan jendela dari Event Gate |
| Label Risk `PASS` | Nilai `RiskDecision`: `ALLOW`, `REDUCE`, `REJECT`, `HALT` |
| Biaya, leverage, dan batas risiko tetap | Dari konfigurasi berversi dan akun |
| Pairing engine hanya tampilan | Mengikuti `FR-PLAT-06` |
| Tersimpan di browser | Preferensi tampilan saja. Token di penyimpanan aman platform |

Keadaan memuat, error, dan engine terputus belum digambar. Aturannya di [`design.md`](../../design.md) Bab 9.4.

## Memperbarui

Hanya atas keputusan owner. PR yang mengubah folder ini memperbarui `screens/` dan peta panel di `design.md`.
