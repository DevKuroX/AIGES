---
name: AIGES
description: Terminal chart OpenTick dengan papan bot, bukti, dan kendali risiko AIGES
colors:
  background: "#0c0e13"
  panel: "#12151c"
  panel-raised: "#171b24"
  border: "#222836"
  grid: "#161a22"
  text: "#d7dce5"
  text-muted: "#7d8698"
  text-dim: "#4b5366"
  up: "#16c784"
  on-up: "#04140d"
  down: "#ea3943"
  blue: "#3b82f6"
  orange: "#f59e0b"
  purple: "#a78bfa"
typography:
  title:
    fontFamily: "Inter, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 700
  body:
    fontFamily: "Inter, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.4
  label:
    fontFamily: "Inter, system-ui, sans-serif"
    fontSize: "10px"
    fontWeight: 700
    letterSpacing: "0.6px"
  number:
    fontFamily: "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
    fontSize: "11.5px"
rounded:
  sm: "4px"
  control: "6px"
  panel: "7px"
  dialog: "9px"
components:
  button-buy:
    backgroundColor: "{colors.up}"
    textColor: "{colors.on-up}"
    rounded: "{rounded.panel}"
    padding: "11px"
  button-action:
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    padding: "3px 8px"
  panel:
    backgroundColor: "{colors.panel}"
    rounded: "{rounded.panel}"
  switch-on:
    backgroundColor: "{colors.up}"
    width: "32px"
    height: "18px"
---

# Design System: AIGES

Versi: 1.0 · 24 Desember 2026 · Status: **berlaku** (keputusan owner K-20 sampai K-23). Menggantikan v0.3 yang mengacu ke gambar Chartwright.

**Sumber kebenaran tampilan adalah prototipe yang jalan di [`ui/reference/`](ui/reference/README.md).** Dokumen ini hanya menjelaskan cara membacanya, peta panel ke requirement, dan aturan yang tidak terlihat di prototipe. Urutan yang menang untuk tampilan: keputusan owner, prototipe, dokumen ini, lalu skill UI. Untuk logika produk, [`PRD.md`](PRD.md) dan [`ARCHITECTURE.md`](ARCHITECTURE.md) selalu menang. Konteks pengguna ada di [`PRODUCT.md`](PRODUCT.md).

## Overview

**Creative North Star: "Terminal yang menjelaskan dirinya"**

Dasarnya terminal chart OpenTick apa adanya: gelap, rapat, dan tenang, dengan chart sebagai pusat. Fitur AIGES masuk ke tempat yang sudah disediakan OpenTick, yaitu header, tab panel kanan, dan tab bawah. Layar yang butuh ruang penuh dibuka sebagai lapisan di bawah header, sehingga harga tetap terlihat.

**Key Characteristics:**

- Chart selalu satu klik jauhnya.
- Hijau dan merah berarti arah atau status, bukan hiasan.
- Angka memakai huruf monospace supaya kolom tidak bergeser.
- Satu tampilan untuk semua pengguna. Tidak ada mode pemula atau master.

## Colors

Hampir hitam kebiruan dengan satu aksen hijau. Nilainya ada di `:root` pada `opentick.css` dan di frontmatter.

- **Up** (`--up`): naik, untung, beli, menyala, pilihan aktif.
- **Down** (`--down`): turun, rugi, jual, berhenti darurat.
- **Orange**: peringatan dan tipe bot Breakout. **Blue**: status riset, fokus keyboard, dan tipe bot Trend. **Purple**: tipe bot Reversion.
- **Text-muted**: label dan penjelasan. **Text-dim** tidak dipakai untuk teks yang harus dibaca (kontras 2,4:1).

**The Same Source Rule.** Tidak ada warna baru di luar variabel OpenTick, kecuali turunan transparannya, warna teks status `#ff8a92`, `#ff6b75`, `#fbbf4a`, `#93b4f5`, merah tombol SHORT `#d92f3a`, serta abu-abu sakelar dan batang `#3a4254`, `#2a3040`. Semuanya sudah ada di `aiges.css`; yang baru perlu persetujuan owner.

Pengecualian kontras yang diterima karena mengikuti OpenTick: teks putih di tombol merah (4,1:1), teks merah di atas panel (4,49:1), dan label Ask (4,0:1). Semuanya disertai kata atau tanda minus.

## Typography

**Body:** Inter lalu font sistem. **Angka:** monospace sistem. Tidak ada font yang diunduh.

- **Title** (700, 14px): judul lapisan.
- **Body** (400, 12px): kalimat dan tombol.
- **Label** (700, 10px, kapital): judul kolom dan field. Di HP minimal 11px.
- **Number** (11,5px): harga, uang, persen, waktu.

Input di HP memakai 16px supaya layar tidak membesar sendiri.

## Layout

**Desktop:** header 42px, alat gambar 44px di kiri, chart di tengah, panel kanan 300px, dan panel bawah setinggi 120 sampai 230px. Lapisan penuh dimulai tepat di bawah header.

**HP (900px ke bawah):** header 48px, satu isi per layar, dan menu bawah 58px berisi Chart, Order, Bots, Positions, Menu. Tombol Sell dan Buy selalu ada di bawah chart. Posisi tampil sebagai kartu.

Titik ubah: 1500, 1360, 1200, dan 900px. Halaman tidak pernah bergeser ke samping; tabel yang lebar bergeser di dalam kotaknya sendiri.

## Elevation & Depth

Datar. Pemisah antarbagian adalah garis 1px dan beda warna panel. Bayangan hanya untuk benda yang melayang: menu, dialog, dan toast.

## Shapes

Sudut kecil: 4px untuk tombol aksi dan input tabel, 6px untuk field, 7px untuk kotak, 9px untuk dialog. Ikon garis 1,6px tanpa isi.

## Components

Class di bawah ini adalah kontrak. Contoh hidupnya ada di prototipe.

| Komponen | Class | Catatan |
|---|---|---|
| Tombol aksi | `.act`, `.act.pri`, `.act.red` | `.red` untuk aksi yang menutup atau menghentikan |
| Kirim order | `.submit.buy`, `.submit.sell` | Teksnya menyebut ukuran dan instrumen |
| Pilihan | `.seg`, `.presets`, `.tfs` | Satu pilihan aktif memakai `.on` |
| Sakelar | `.sw` dengan `role="switch"` | Selalu punya label |
| Label status | `.bg` dengan `.g`, `.o`, `.r`, `.b` | Berisi kata, bukan warna saja |
| Tabel | `.tbl` | Angka rata kanan memakai `.num` |
| Kotak | `.box`, `.summary` | Judul di dalam kotak |
| Kartu bot | `.card` | Chart, kegiatan sekarang, tiga angka, sakelar |
| Kartu sinyal | `.sig` | Dipakai di Signals dan panel kanan, satu bentuk |
| Lapisan penuh | `.ai-ov`, `.ov-h`, `.ov-b` | Tutup dengan tombol ✕ atau Esc |
| Dialog | `.ai-dlg` | Untuk konfirmasi dan detail |
| Pesan | `.toast`, `.msg` | Satu toast di HP |
| Peringatan batas | `.ai-lim` | Satu baris per batas yang dilewati |

### Peta panel ke fitur

| Tempat | Isi | Requirement |
|---|---|---|
| Header: Bots | Worker, Full auto, Stop all, tabel dan kartu bot, detail, kode aturan | `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-11` |
| Panel kanan: Bots | Sakelar dan kegiatan bot di samping chart | `FR-BOT-11` |
| Bawah: Bot activity | Riwayat kegiatan bot | `FR-BOT-11` |
| Header: Signals, panel kanan: Signal | Prioritas Discovery, keputusan, dan Signal Card | `FR-UX-01`, `FR-RESEARCH-07`, PRD 7.5 dan 7.10 |
| Header: SAKSI | Rapor strategi, R per jam, Evidence Ledger | `FR-SAKSI-03`, `FR-SAKSI-06`, `FR-SAKSI-23` |
| Header: Events | Kalender dan Event Gate per instrumen | PRD 8.4 |
| Header: Risk | Master rules, pemakaian, level otomasi, kill switch | `FR-RISK-01` sampai `04`, `FR-RISK-11`, `FR-RISK-16`, `FR-RISK-17`, `FR-UX-02` |
| Panel kanan: Order | Order manual, ukuran dari risiko, rugi bila kena stop loss | `FR-BOT-29`, `FR-RISK-02` |
| Bawah: Positions, Orders, History, Fills, Alerts | Akun dan alarm harga | `FR-BOT-24`, `FR-BOT-29` |
| Tombol mode (DEMO) | Status layanan dan sambungan engine | `FR-PLAT-02`, `FR-PLAT-06` |

### Belum punya layar

Fitur berikut belum digambar. **Batch yang membutuhkannya menunggu prototipe ditambah dan disetujui owner. Jangan mengarang layarnya.**

- Setup pertama dan setup full-auto (`FR-UX-03`)
- Koreksi per tahap (`FR-UX-04`), mode belajar (`FR-UX-05`), dan replay keputusan (`FR-UX-07`)
- Persetujuan L2 (`FR-UX-02`)
- Strategy Lab dan Strategy Builder (`FR-SAKSI-14`, `FR-RESEARCH-19`)
- Cermin trader, nilai dari diam, dan peluang akun bertahan (`FR-SAKSI-17`, `FR-SAKSI-18`, `FR-UX-06`)
- Berita, konteks makro, dan riwayat run
- Memilih akun, dan level otomasi per akun (`FR-UX-02`)
- Signal Card lengkap: akun, entry zone, harga terburuk, masa berlaku, sisa budget, dan rekam jejak (PRD 7.10)
- Mengubah master rules (`FR-RISK-01`)
- Pengaturan alert operator (`FR-BOT-12`)
- Daftar profil koneksi dan pin sertifikat (`FR-PLAT-06`)
- Posisi bot di tab Positions, dengan kolom asal
- Manajemen akun broker dan MT5 (`FR-BOT-25`, `FR-BOT-28`), serta lisensi (`FR-PLAT-04`)

## Do's and Don'ts

### Do:

- **Do** menyalin markup, class, dan CSS dari prototipe, lalu mengganti sumber datanya.
- **Do** meletakkan fitur baru di header, tab panel kanan, atau tab bawah.
- **Do** menampilkan alasan di samping setiap keputusan sistem.
- **Do** menampilkan rugi dalam uang dan persen sebelum order dikirim.

### Don't:

- **Don't** mengubah `opentick.css`. Penyesuaian masuk ke `aiges.css`.
- **Don't** membuat layar, tombol, atau angka yang tidak ada di prototipe atau PRD.
- **Don't** membuat tampilan terpisah untuk pemula dan master.
- **Don't** memakai hijau atau merah sebagai hiasan.

## 9. Aturan produk di UI

### 9.1 Order manual dan bot

- **Order manual** boleh dikirim walau melewati batas risiko atau saat `LOCKOUT`. Kotak `.ai-lim` di atas tombol kirim menyebut setiap batas yang dilewati, lalu dialog meminta konfirmasi (`FR-BOT-29`).
- **Kondisi yang menolak order manual** (`FR-BOT-29` butir b) mematikan tombol kirim dan menulis alasannya di kotak yang sama.
- **Bot** tidak pernah melewati Event Gate, Risk Engine, atau token otorisasi. UI tidak menyediakan cara mengabaikannya.
- Posisi manual dan posisi bot selalu bisa dibedakan. Menghentikan bot tidak menutup posisi manual.
- Kill switch menghentikan semua posisi baru, dari bot maupun manual, dan membatalkan order yang belum terisi. Posisi terbuka tetap dijaga stop loss dan bisa ditutup. Melepasnya tidak menyalakan bot kembali.

### 9.2 Aksi yang wajib dikonfirmasi

Order manual yang melewati batas atau tanpa stop loss, kill switch dan melepasnya, Stop all, mematikan Full auto, mematikan bot yang memegang posisi, menaikkan level otomasi, mengubah master rules, menambah atau menghapus akun, dan mereset akun demo. Dialog menyebut akibatnya dan apa yang tidak ikut berubah.

### 9.3 Kejujuran data

- `ResearchDecision`, `EventDecision`, dan `RiskDecision` tampil terpisah. Tidak ada lencana "lulus" gabungan.
- Angka hasil disertai periode atau jumlah sampel, dan dihitung setelah biaya.
- Strategi menampilkan status promosinya. Strategi berstatus research tidak boleh terlihat seperti sudah terbukti.
- Field yang tidak ada ditulis tidak ada beserta alasannya. Tidak diisi perkiraan.
- Berita dan Discovery adalah konteks, bukan pemicu entry.
- Demo dan live terlihat dari tombol mode di setiap layar.

### 9.4 Keadaan yang belum digambar

Pakai komponen yang ada, tanpa bentuk baru:

| Keadaan | Bentuk | Isi teks |
|---|---|---|
| Kosong | `.empty` | Kenapa kosong dan langkah berikutnya |
| Memuat | `.empty` | Apa yang sedang disiapkan. Data lama boleh tetap tampil bila diberi jam |
| Gagal | `.msg.err` | Apa yang gagal, akibatnya, dan tombol coba lagi. Tanpa pesan teknis mentah |
| Engine terputus | `.msg.err` di atas isi, tombol mode menjadi `OFFLINE` | Jam data terakhir. Order dan sakelar bot dimatikan sampai tersambung |

ABSTAIN, `LOCKOUT`, dan `REJECT` bukan error dan tidak memakai bentuk Gagal.

### 9.5 Bahasa

Istilah trading berbahasa Inggris, kalimat penjelasan berbahasa Indonesia dengan sapaan "kamu". Satu kalimat, satu maksud. Teks disimpan terpisah dari komponen supaya bisa diterjemahkan. Istilah AIGES punya penjelasan singkat dari glosarium PRD Bab 16.

### 9.6 Aksesibilitas dan perangkat

- Semua fungsi bisa dijangkau dengan keyboard dan fokusnya terlihat.
- Sakelar dan tombol ikon punya label untuk pembaca layar.
- Sasaran sentuh di HP minimal 36px dan tombol utama minimal 40px, kecuali alat gambar (30×34) dan nama bot yang mengikuti kerapatan tabel. Sakelar memperluas area sentuhnya di luar gambarnya.
- Fungsi di Android setara desktop (K-1). Notifikasi membuka layar konfirmasi, tidak pernah langsung mengeksekusi.
- Waktu mengikuti zona pengguna, dengan pilihan UTC.

## 10. Kriteria penerimaan visual

Setiap batch UI melampirkan ini di laporannya:

- [ ] Screenshot 1440×860 dan 390×844 berdampingan dengan `ui/reference/screens/`. Susunan, ukuran, warna, dan teks sama; setiap perbedaan disebut beserta alasannya.
- [ ] `opentick.css` sama persis dengan acuan.
- [ ] Tidak ada geser ke samping di lebar 320, 390, 768, 1024, dan 1440px.
- [ ] Keadaan kosong, memuat, gagal, dan engine terputus sesuai Bab 9.4.
- [ ] Tidak ada tombol mati dan tidak ada angka contoh yang tertinggal.
- [ ] Aksi di Bab 9.2 meminta konfirmasi.
- [ ] Dipakai penuh dengan keyboard di desktop dan sentuhan di HP asli.
- [ ] Bukti dua skill UI sesuai [`.agent/skills/README.md`](../.agent/skills/README.md).

## 11. Belum diputuskan

- Framework frontend (`OD-07`). Prototipe memakai HTML, CSS, dan JavaScript biasa. Apa pun pilihannya, markup dan CSS acuan harus terbawa utuh.
- Bentuk final Signal Intelligence Scorecard (`OD-12`).
- UI web yang ditanam di engine untuk VPS tanpa layar.
- Layar pada daftar "Belum punya layar".
