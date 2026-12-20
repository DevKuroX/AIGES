# AIGES — Design Specification (design.md)

Tanggal: 18 Desember 2026
Versi: 0.3
Status: **Kandidat baseline dokumen v2** (v0.2 terkunci di baseline v1; v0.3 menyelaraskan PRD v0.14, terkunci setelah review owner, `RULES.md` Bab 9). Source of truth UI — kontrak visual dan kontrak panduan pengguna untuk semua platform client (Windows, Linux, Android). Dokumen ini adalah spesifikasi, **bukan** perintah coding atau implementasi. Instruksi pengguna yang berlaku: belum ada coding/implementasi sampai perintah eksplisit. Potongan CSS di dokumen ini adalah ilustrasi kontrak, bukan implementasi penuh.

Dokumen terkait (tidak diubah oleh dokumen ini):

- `PRD.md` v0.14 — source of truth kebutuhan produk, fase, dan pagar konten.
- `ARCHITECTURE.md` v0.14 — source of truth arsitektur; UI adalah client Tauri 2 (Windows, Linux, Android) yang terhubung ke engine lewat Engine API; frontend React + TypeScript masih kandidat (`OD-07`).
- Prototipe UI artefak `aiges-ui` *(artefak prototipe eksternal di luar repository ini)* — realisasi visual pertama kontrak ini untuk ditinjau pengguna.

## 1. Sumber Kebenaran Visual dan Aturan "100% Sama"

### 1.1 Sumber kebenaran

Sumber kebenaran visual AIGES, berurutan:

1. **Gambar referensi** yang dikirim pengguna (tampilan Chartwright: sidebar berkelompok, header kartu, chart candlestick, panel TOOLS indikator, kartu OHLCV).
2. **Prototipe `aiges-ui`** yang dibangun ulang mengikuti gambar tersebut dan ditinjau pengguna.
3. **Dokumen ini** — kontrak tertulisnya. Bila dokumen ini dan gambar referensi bertentangan, gambar referensi yang menang dan dokumen ini yang diperbaiki.

### 1.2 Aturan 100% sama

Perintah pengguna: *"sidebar, header, footer, menu, chart, tools indikatornya harus sama persis, yang membedakan isi content-nya doang"* dan *"design.md harus 100% sama dan modular terutama css-nya"*.

Artinya:

- **Shell tidak boleh diimprovisasi.** Sidebar, title bar/header, footer/status bar, struktur menu, kartu chart, dan panel tools indikator harus sama persis secara visual dengan referensi: proporsi, urutan, jarak, warna, radius, dan perilaku state aktif/nonaktif.
- **Yang berbeda hanya isi konten**: nama aplikasi AIGES, instrumen universal forex/saham global/crypto, mata uang/venue sesuai Market Profile, menu fitur AIGES (Bab 4), dan data contoh berlabel prototipe.
- Mengambil "pola umumnya saja" lalu berimprovisasi adalah pelanggaran kontrak ini. Itu kesalahan yang sudah terjadi sekali dan dikoreksi pengguna; tidak diulang.
- **Penyimpangan apa pun** dari referensi — sekecil apa pun, termasuk demi kenyamanan teknis — harus dicatat sebagai keputusan eksplisit di Bab 11 dengan alasan (riwayatnya tercatat di git). Penyimpangan diam-diam dilarang.
- Satu-satunya penyesuaian yang sudah disetujui pengguna di luar referensi desktop adalah **mobile responsive** (Bab 8), karena pengguna membuka dari HP. Di desktop, shell sama persis referensi; di ponsel, shell yang sama dilipat (drawer, bottom navigation, sheet), bukan didesain ulang menjadi tampilan lain.

### 1.3 Karakter visual

Dark Research Workstation, padat-terkontrol: latar nyaris hitam kebiruan, kartu sedikit lebih terang berborder abu sangat tipis dan sudut membulat besar, aksen biru untuk menu aktif, oranye untuk garis SMA dan indikator aktif, hijau/merah candle. Informasi penting mudah terlihat, tidak semua panel dan angka tampil sekaligus.

## 2. Design Tokens

Nilai warna dan geometri di bawah sudah **diukur dari piksel gambar referensi** yang dikirim pengguna (1415×860 px, median area datar tiap elemen; laporan: `pengukuran-token-referensi-aiges.md`, *catatan: file laporan pengukuran tersebut merupakan artefak eksternal yang tidak berada di repository ini*). Batasan: pengukuran dari JPEG terkompresi, bukan aplikasi aslinya, jadi nilai dapat bergeser beberapa poin dari CSS asli. Nilai bertanda **[estimasi visual]** yang tersisa (tipografi, radius, bayangan, teks) belum terukur dan wajib diverifikasi sebelum final (Bab 10 dan 11). Semua nilai token tinggal di satu tempat: `tokens.css` (Bab 6). Tidak ada nilai warna/jarak hardcode di luar tokens.

### 2.1 Warna

| Token | Nilai target | Pemakaian |
|---|---|---|
| `--color-bg-app` | `#101318` **[terukur]** | Latar aplikasi dan celah antar kartu (title bar bingkai jendela terukur `#232323`) |
| `--color-bg-sidebar` | `#15161a` **[terukur]** | Latar sidebar |
| `--color-bg-card` | `#101318` **[terukur]** | Kartu header, kartu chart, panel tools — sama dengan latar; pemisahan lewat border |
| `--color-bg-card-raised` | `#16191e` **[terukur]** | Kartu status sidebar, kartu OHLCV, input |
| `--color-bg-control` | `#1e2126` **[terukur]** | Dropdown, tombol indikator nonaktif, kontrol range |
| `--color-border` | `#23262b` **[terukur]** | Border kartu dan kontrol, 1px |
| `--color-border-strong` | `#2c3542` **[estimasi visual]** | Border hover/fokus halus |
| `--color-text-primary` | `#f2f4f7` **[estimasi visual]** | Judul, angka, item aktif |
| `--color-text-secondary` | `#a7b0bc` **[estimasi visual]** | Item menu nonaktif, teks pendukung |
| `--color-text-muted` | `#6b7684` **[estimasi visual]** | Label grup, label kapital kecil, sumbu chart |
| `--color-accent-blue` | `#2457ca` **[terukur]** | Pill menu aktif |
| `--color-accent-orange` | `±#b08d57` **[terukur, klaster garis SMA]** | Garis SMA, border indikator aktif |
| `--color-indicator-active-bg` | `#332a21` **[terukur]** | Latar cokelat-oranye gelap tombol indikator aktif |
| `--color-candle-up` | `±#7fbc80` **[terukur]** | Candle naik, nilai positif |
| `--color-candle-down` | `±#c0685a` **[terukur]** | Candle turun, nilai negatif |
| `--color-green-action` | `#222e2a` latar **[terukur]** / teks hijau **[estimasi visual]** | Tombol Add Level |
| `--color-live-dot` | `#3fb970` | Titik Live tape, status sehat |
| `--color-traffic-red` | `#ff5f57` | Titik macOS merah |
| `--color-traffic-yellow` | `#febc2e` | Titik macOS kuning |
| `--color-traffic-green` | `#28c840` | Titik macOS hijau |
| `--color-tooltip-bg` | `±#030303` **[terukur, nyaris hitam pekat]** | Tooltip chart |
| `--color-crosshair` | `#5a6572` **[estimasi visual]** | Garis putus-putus crosshair |

Aturan: hijau/merah hanya untuk arah harga dan status; biru hanya untuk menu aktif dan fokus; oranye hanya untuk SMA/indikator aktif. Warna aksen tidak dipakai sebagai dekorasi acak.

### 2.2 Tipografi

Font: sans-serif sistem / Inter atau setara **[belum final, Bab 11]**; angka memakai tabular numbers agar kolom harga tidak bergeser.

| Token | Ukuran / berat | Pemakaian |
|---|---|---|
| `--font-label` | 11px, 600, kapital, letter-spacing 0.08em | Label grup sidebar, CHARTS, CHART, TOOLS, TICKER, INTERVAL, PRICE LEVEL, label OHLCV |
| `--font-menu` | 13.5px, 500 **[estimasi visual]** | Item menu sidebar |
| `--font-title` | 20px, 650 | Judul header (Interactive workspace), judul panel (Indicators and levels) |
| `--font-ticker` | 22px, 700 | Nama ticker di kartu chart |
| `--font-body` | 13px, 400 | Teks umum, tooltip |
| `--font-number-lg` | 20px, 650, tabular | Angka kartu OHLCV |
| `--font-number-unit` | 11px, 500, muted | Satuan di bawah angka OHLCV (mis. Rp) |
| `--font-status` | 11.5px, 500 | Status bar, kartu status sidebar |

### 2.3 Spacing, radius, border, bayangan

| Token | Nilai target | Pemakaian |
|---|---|---|
| `--space-1` … `--space-6` | 4 / 8 / 12 / 16 / 20 / 24px | Skala jarak satu-satunya |
| `--radius-card` | 14px **[estimasi visual]** | Kartu header, chart, tools |
| `--radius-control` | 9px **[estimasi visual]** | Dropdown, tombol indikator, input |
| `--radius-pill` | 8px **[estimasi visual]** | Item menu aktif, kontrol range aktif |
| `--border-width` | 1px | Semua border kartu/kontrol |
| `--shadow-card` | sangat halus atau none **[estimasi visual]** | Referensi nyaris tanpa bayangan; pemisahan lewat border dan beda latar |
| `--sidebar-width` | ±280px pada lebar referensi 1415px (±19,6%) **[terukur]** | Lebar sidebar; kartu melayang inset ±8px, celah ke konten ±22px |
| `--tools-width` | ±283px pada lebar referensi 1415px (±20,0%) **[terukur]** | Lebar panel TOOLS/inspector; hampir sama dengan sidebar, celah dari chart ±20px |
| `--titlebar-height` | sekitar 40px **[estimasi visual]** | Title bar |
| `--statusbar-height` | sekitar 32px | Status bar/footer |

## 3. Layout Shell (Persis Referensi)

Urutan dan proporsi berikut wajib sama dengan gambar referensi di desktop:

```text
┌──────────────────────────────────────────────────────────────┐
│ TitleBar: ● ● ●  [panel]  AIGES          [play][refresh][⌘] │
├────────────┬──────────────────────────────────┬──────────────┤
│ Sidebar    │ HeaderCard                       │              │
│ (grup menu)│ ChartCard                        │ ToolsPanel   │
│            │ OhlcvCard ×5                     │              │
│ StatusCard │                                  │              │
│ StatusCard │                                  │              │
│ [Command   │                                  │              │
│  Palette]  │                                  │              │
├────────────┴──────────────────────────────────┴──────────────┤
│ StatusBar: feed · recorder · worker · database · update · ⚠ │
└──────────────────────────────────────────────────────────────┘
```

### 3.1 Title bar

Tipis, gelap, menyatu dengan latar aplikasi. Kiri: tiga titik macOS merah/kuning/hijau, ikon panel, judul aplikasi "AIGES". Kanan: ikon play, refresh, dan command. Tidak ada elemen tambahan.

### 3.2 Sidebar kiri

- Latar gelap, judul "AIGES" kapital di atas.
- Grup menu berlabel kecil abu-abu kapital (Research, Portfolio, Intelligence, World Intel, System), urutan persis Bab 4.
- Item menu: ikon garis kecil + label, teks abu terang saat nonaktif.
- **Item aktif: pill biru penuh selebar sidebar, teks putih** (di referensi: Charts). Hanya satu item aktif.
- Bagian bawah: dua kartu status kecil bertumpuk (Recorder, Core Engine), lalu tombol **Command Palette** selebar sidebar di paling bawah.
- Sidebar persisten: tidak berubah saat berpindah workspace.

### 3.3 Header konten

Kartu lebar membulat berisi: label kecil kapital (mis. CHARTS), judul besar (Interactive workspace), dua dropdown berlabel kecil di atasnya (TICKER, INTERVAL), tombol Refresh di kanan. Pola kartu header ini dipakai halaman lain dengan label/judul/kontrol sesuai modul, tanpa mengubah bentuk kartunya.

### 3.4 Kartu chart

- Label kecil CHART, nama ticker besar di bawahnya.
- Baris kontrol: range `1M 3M 6M YTD 1Y 5Y All` (item aktif pill gelap), toggle `Linear`/`Log`, `Export` di kanan.
- Area chart: candlestick hijau/merah, garis SMA oranye, sumbu harga di kiri, sumbu tanggal di bawah, garis putus-putus vertikal crosshair saat hover/sentuh.
- Tooltip gelap mengikuti crosshair: tanggal, `ticker — interval`, lalu Open/High/Low/Close/Change/Volume dengan titik berwarna.
- Di bawah chart: **lima kartu OHLCV sejajar** (OPEN, HIGH, LOW, CLOSE, VOLUME) — label kapital kecil abu, angka besar putih tabular, satuan kecil di bawah angka.

### 3.5 Panel kanan TOOLS

- Label kecil TOOLS, judul "Indicators and levels".
- Daftar tombol indikator selebar panel, bertumpuk: **SMA 20, SMA 50, SMA 200 aktif** (latar cokelat-oranye gelap, border oranye); **EMA 20, RSI, MACD, Bollinger nonaktif** (abu gelap).
- Di bawahnya: "Drawing Levels", label PRICE LEVEL, input placeholder harga, tombol **Add Level** (hijau gelap) dan **Clear**.
- Paling bawah: kartu **Live tape** dengan titik hijau dan teks status streaming.
- Panel ini adalah inspector kontekstual: pada halaman selain Charts isinya mengikuti objek terpilih (sinyal, posisi simulasi, event, sumber data), tetapi bentuk panel dan gaya tombolnya tetap sama. Panel dapat ditutup di desktop bila workspace butuh ruang penuh (chart/SAKSI).

### 3.6 Status bar / footer

Strip tipis permanen di bawah, gelap: status data feed, recorder, worker, database, last update, dan system alerts. Kesehatan sistem (gap perekaman, fail-closed) tidak boleh tersembunyi di halaman lain.


## 4. Struktur Menu Sidebar dan Pemetaan AIGES

Grup, urutan, dan rasa menu mengikuti referensi sedekat mungkin karena menu itu sendiri relevan dengan fitur AIGES. Yang disesuaikan hanya nama yang memang berbeda; sidebar tidak diganti menjadi modul generik.

| Grup | Item (urutan persis) | Pemetaan fitur AIGES |
|---|---|---|
| Research | Research Desk | Research engine, kandidat setup |
| Research | **Charts** (aktif default) | Chart workspace Bab 3.4 |
| Research | Run History | Riwayat run research/simulator |
| Portfolio | SAKSI Paper Simulation | Simulator/evidence SAKSI (paper, tanpa modal) |
| Portfolio | Watchlists | Registry universal dan prioritas discovery beralasan |
| Intelligence | Scenario Lab | Varian hipotesis, diuji SAKSI |
| Intelligence | Predictions | Kandidat sinyal LONG/SHORT/ABSTAIN dan Signal Card per akun |
| Intelligence | Macro Intel | Konteks lintas pasar dan regime per pasar/instrumen |
| Intelligence | Event Gate | Status gate, kelas event, lockout |
| Intelligence | Evidence Ledger | Ledger bukti dan lineage keputusan |
| World Intel | Kalender Ekonomi | Kalender/availability per pasar, bursa, venue, dan instrumen |
| World Intel | Berita | Metadata konteks, bukan input sinyal |
| World Intel | Market Discovery / Top Mover | Prioritas penelitian beralasan; bukan pemicu entry |
| World Intel | Data Recorder | Ingestion, recording, gap, kualitas data |
| System | Kartu status Recorder | Status perekaman |
| System | Kartu status Core Engine | Status engine/versi |
| System | Command Palette | Pencarian/perintah cepat |

## 5. Komponen Modular UI

Satu komponen = satu tanggung jawab = satu file CSS (Bab 6). Komponen tidak mengubah layout shell; shell yang mengatur posisi komponen.

| Komponen | Tanggung jawab | Data yang ditampilkan | State |
|---|---|---|---|
| `AppShell` | Grid shell: title bar, sidebar, workspace, tools, status bar | — | tools terbuka/tertutup, drawer mobile |
| `TitleBar` | Titik macOS, ikon panel, judul, ikon kanan | Nama aplikasi | — |
| `Sidebar` | Judul, grup menu, kartu status, Command Palette | Daftar grup/item Bab 4 | item aktif |
| `MenuGroup` | Label grup + daftar item | Label grup | — |
| `MenuItem` | Ikon garis + label | Label, ikon | aktif (pill biru) / nonaktif / hover |
| `StatusCard` | Kartu status kecil di bawah sidebar | Nama, status ringkas | sehat / peringatan / gagal |
| `CommandPaletteButton` | Tombol selebar sidebar | Label + shortcut | hover |
| `ContentHeader` | Kartu header halaman | Label kecil, judul | — |
| `TickerSelect` | Dropdown ticker berlabel | Ticker terpilih, daftar ticker | terbuka/tertutup |
| `IntervalSelect` | Dropdown interval berlabel | Interval terpilih | terbuka/tertutup |
| `ChartCard` | Kartu chart + kontrolnya | Ticker, interval | — |
| `RangeControl` | `1M 3M 6M YTD 1Y 5Y All` | Range terpilih | item aktif |
| `ScaleToggle` | Linear/Log | Skala terpilih | aktif |
| `ChartCanvas` | Candlestick, SMA, sumbu, crosshair | OHLCV, garis SMA, level | hover/sentuh, posisi crosshair |
| `ChartTooltip` | Tooltip gelap mengikuti crosshair | Tanggal, OHLC, Change, Volume | terlihat/sembunyi |
| `OhlcvCard` | Satu kartu OPEN/HIGH/LOW/CLOSE/VOLUME | Label, angka, satuan | — |
| `ToolsPanel` | Panel kanan TOOLS/inspector | Konteks objek terpilih | terbuka/tertutup, sheet mobile |
| `IndicatorButton` | Tombol indikator selebar panel | Nama indikator | aktif (oranye) / nonaktif (abu) |
| `DrawingLevels` | Input price level + Add Level/Clear | Level yang digambar | daftar level |
| `LiveTape` | Kartu status streaming | Jumlah simbol, status | live / terputus |
| `StatusBar` | Footer status permanen | Feed, recorder, worker, database, last update, alerts | ringkas/expanded (mobile) |
| `InspectorSheet` | Bentuk mobile ToolsPanel | Sama dengan ToolsPanel | terbuka/tertutup |
| `BottomNav` | Navigasi bawah mobile | Item utama + menu drawer | item aktif |

## 6. Arsitektur CSS Modular

Bagian terpenting dokumen ini. Tujuan: tampilan 100% sama dengan referensi dapat dijaga karena setiap bagian shell memiliki file-nya sendiri, dan halaman/modul baru tidak dapat merusak shell.

### 6.1 Struktur file

```text
styles/
  tokens.css                  ← satu-satunya tempat nilai warna/jarak/radius/font
  base.css                    ← reset, latar aplikasi, tipografi dasar, tabular numbers
  layout/
    shell.css                 ← grid AppShell, area titlebar/sidebar/workspace/tools/statusbar
    titlebar.css
    sidebar.css               ← termasuk MenuGroup, MenuItem, StatusCard, CommandPaletteButton
    header.css                ← ContentHeader + dropdown berlabel
    status-bar.css
  components/
    card.css                  ← kartu dasar membulat berborder tipis
    dropdown.css
    chart-card.css            ← termasuk RangeControl, ScaleToggle
    chart-tooltip.css
    ohlcv-card.css
    tools-panel.css           ← termasuk DrawingLevels, LiveTape
    indicator-button.css
    command-palette.css       ← overlay Command Palette
  pages/
    charts.css                ← hanya penyesuaian isi halaman Charts
    research.css              ← idem per halaman; dilarang menyentuh shell
    saksi.css
    ...
  responsive/
    mobile.css                ← breakpoint, drawer, bottom nav, sheet, safe-area
  main.css                    ← hanya @import berurutan + deklarasi @layer
```

Aturan struktur:

- **Satu komponen satu file.** File komponen hanya berisi class komponen itu dan elemen/modifier-nya.
- **`tokens.css` satu-satunya sumber nilai.** Warna, jarak, radius, ukuran font, lebar sidebar/tools, tinggi title/status bar hanya didefinisikan di sana sebagai CSS custom properties.
- **Dilarang hardcode** nilai warna/jarak/radius di file layout/components/pages/responsive. Semua lewat `var(--token)`. Pengecualian hanya 0, 1px border (`--border-width`), dan persentase layout.
- **Dilarang style inline** dan dilarang `!important` (kecuali utilitas aksesibilitas yang dicatat eksplisit).
- **Komponen tidak boleh mengubah layout shell.** Komponen mengisi area yang diberikan `shell.css`; komponen tidak mengatur posisi/ukuran area shell, tidak memakai margin negatif untuk menembus area, dan tidak menargetkan class komponen lain.
- **Halaman baru** menambah satu file di `pages/` dan memakai komponen yang ada. Menambah halaman tidak boleh mengedit file `layout/` atau `components/`; bila halaman butuh pola baru, pola itu menjadi komponen baru dengan file-nya sendiri.

### 6.2 Penamaan class (BEM)

- Format: `block`, `block__element`, `block--modifier`. Contoh: `.sidebar`, `.sidebar__group-label`, `.menu-item`, `.menu-item--active`, `.indicator-button--active`, `.tools-panel--collapsed`, `.status-bar--expanded`.
- Nama block sama dengan nama komponen (kebab-case): `AppShell` → `.app-shell`, `OhlcvCard` → `.ohlcv-card`.
- **State adalah modifier**, bukan class lepas: aktif/nonaktif/collapsed/expanded/terbuka selalu `--modifier` pada block-nya. Dilarang class state generik seperti `.active`, `.open`, `.hidden` yang dapat bertabrakan antar komponen.
- Selector hanya satu class (plus pseudo-class `:hover`/`:focus-visible`). Dilarang selector keturunan lintas komponen (`.sidebar .card`), dilarang selector ID untuk styling, dilarang menaikkan spesifisitas dengan rantai class.

### 6.3 Cascade dan layer

Urutan cascade dikunci dengan `@layer` di `main.css`, dari terendah ke tertinggi:

```css
@layer tokens, base, layout, components, pages, responsive;
```

- `responsive` menang atas `components`/`layout` pada breakpoint mobile tanpa perlu spesifisitas lebih tinggi.
- `pages` tidak dapat menimpa `layout` untuk mengubah shell secara diam-diam; penimpaan shell dari halaman adalah pelanggaran yang harus terlihat saat review.
- Tidak ada CSS di luar layer.

### 6.4 Ilustrasi kontrak (bukan implementasi penuh)

`tokens.css` (potongan):

```css
@layer tokens {
  :root {
    --color-bg-app: #0b0e13;
    --color-bg-card: #12161d;
    --color-border: #232a35;
    --color-text-primary: #f2f4f7;
    --color-text-muted: #6b7684;
    --color-accent-blue: #2f6bff;
    --color-accent-orange: #e8a33d;
    --color-indicator-active-bg: #3a2c17;
    --radius-card: 14px;
    --radius-control: 9px;
    --sidebar-width: 280px; /* terukur ±19,6% lebar referensi */
    --tools-width: 283px; /* terukur ±20,0% lebar referensi */
    --statusbar-height: 32px;
  }
}
```

`components/indicator-button.css` (potongan satu komponen):

```css
@layer components {
  .indicator-button {
    width: 100%;
    padding: var(--space-3) var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-control);
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-body);
    text-align: left;
  }

  .indicator-button--active {
    background: var(--color-indicator-active-bg);
    border-color: var(--color-accent-orange);
    color: var(--color-text-primary);
  }
}
```

Perhatikan: tidak ada satu pun nilai warna/jarak hardcode; state aktif adalah modifier; file ini tidak tahu apa-apa tentang sidebar atau shell.

### 6.5 Menambah halaman/modul baru

1. Tambah item menu di data menu (Bab 4) — bukan CSS baru; `MenuItem` yang ada dipakai ulang.
2. Buat `pages/<halaman>.css` hanya untuk susunan isi halaman, memakai komponen yang ada (`ContentHeader`, `card`, tabel/kartu yang sudah ada).
3. Bila butuh pola visual baru, buat komponen + file CSS-nya di `components/`, daftarkan di Bab 5 dokumen ini.
4. Verifikasi checklist Bab 10: shell tidak berubah satu piksel pun di halaman lama.


## 7. Interaksi

| Interaksi | Perilaku | Status |
|---|---|---|
| Ganti ticker / interval | Chart, tooltip, dan kartu OHLCV mengikuti pilihan | Lokal di prototipe (data contoh); nanti terhubung data nyata |
| Range 1M–All | Jendela chart berubah, item aktif pill gelap | Lokal |
| Linear/Log | Skala harga berubah | Lokal |
| Hover / sentuh chart | Crosshair putus-putus + tooltip OHLC/Change/Volume mengikuti titik | Lokal |
| Toggle indikator | Tombol berubah aktif (oranye) / nonaktif (abu); garis terkait tampil/sembunyi | Lokal |
| Add Level / Clear | Garis level harga digambar / dihapus di chart | Lokal |
| Export | Ekspor gambar chart | Lokal |
| Refresh | Muat ulang data halaman | Lokal di prototipe; nanti memicu pengambilan data |
| Command Palette | Overlay pencarian menu/perintah (tombol sidebar, ikon title bar, Cmd/Ctrl+K) | Lokal |
| Klik item menu | Workspace berganti, sidebar dan status bar tetap, item aktif pill biru berpindah | Lokal |
| Tutup/buka ToolsPanel | Workspace melebar mengisi ruang panel | Lokal |
| Drawer mobile | Sidebar tampil sebagai drawer di atas konten, tertutup penuh saat tidak dibuka | Lokal |

Tidak ada interaksi order/broker di P0 (Bab 9). Interaksi yang nanti terhubung data nyata harus mempertahankan perilaku visual yang sama; yang berubah hanya sumber datanya.

## 8. Responsive / Mobile

Wajib, karena pengguna membuka dari HP. Prinsip: shell yang sama dilipat, bukan tampilan lain.

- **Breakpoint utama: ≤760px** (ponsel). Antara 761–1100px tools panel boleh turun ke bawah workspace bila ruang sempit **[estimasi, verifikasi di prototipe]**.
- **Sidebar menjadi drawer**: tersembunyi penuh saat tertutup (`display: none`, bukan digeser keluar layar — kontrol bawah sidebar tidak boleh tertutup status bar/bottom nav), tampil sebagai drawer saat tombol menu ditekan, dengan padding bawah safe-area.
- **Bottom navigation** untuk item utama + tombol membuka drawer; target sentuh minimal sekitar 52px.
- **ToolsPanel turun ke bawah chart** atau menjadi bottom sheet yang dapat ditutup; tidak menekan chart menjadi sempit.
- **Kartu OHLCV membungkus** menjadi grid 3 kolom; lima kartu tetap terbaca tanpa zoom.
- **Status bar menyusut** menjadi strip ringkas yang dapat diperluas untuk melihat feed/recorder/worker/database/last update/alerts.
- **Larangan scroll horizontal halaman.** Tabel lebar berubah menjadi daftar kartu atau scroll di dalam komponennya saja.
- **Safe-area**: padding `env(safe-area-inset-bottom)` pada bottom nav, drawer, dan status bar.
- Semua aturan mobile tinggal di `responsive/mobile.css` (layer `responsive`); file komponen tidak berisi media query sendiri-sendiri.

## 9. Pagar Konten AIGES

Mengikat semua halaman, mengikuti `PRD.md` v0.14:

- Semua angka contoh **berlabel data contoh prototipe**; tidak ada angka yang menyamar sebagai data pasar nyata.
- **Berita/sentimen bukan input sinyal sebelum teruji** (konteks/hipotesis out-of-sample). Label itu tampil di halaman terkait.
- **Market Discovery/Top Mover bukan pemicu entry** (prioritas penelitian, non-prioritas, alasan, dan peringatan tampil terpisah dari kandidat serta Event/Risk).
- **Technical PASS, Simulation Assumption Validity, dan Statistical PASS terpisah** dan ditampilkan terpisah; tidak ada lencana "lulus" gabungan.
- Empat status domain tetap dipisahkan tampilannya (tidak digabung menjadi 1 badge generik): `ResearchDecision` (`SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`), `RiskDecision` (`ALLOW`, `REDUCE`, `REJECT`, `HALT`), `EventDecision` (`CLEAR`, `WARNING`, `LOCKOUT`), dan `CandidateLifecycle` (P1.2). Field kandidat pada `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA` tetap `null`/`not_applicable`, tidak diisi nilai sintetis.
- **Mode Penyajian Master vs Beginner (`FR-BOT-21`, P1.4, phase-gated sebelum desktop/permission):** kedua mode memakai **satu Research Engine, evidence, Event Gate, dan Risk Engine yang sama** serta shell visual yang sama. Beginner: guided explanation, alasan signal/ABSTAIN, risk preview wajib, paper/demo, approval/kontrol terarah. Master: evidence/reasoning lengkap, advanced analysis/configuration, kontrol penelitian lebih luas, counterfactual/audit. Keduanya dilarang mengubah kesimpulan Research diam-diam, melonggarkan master rules, melewati Event/Risk, atau order langsung dari UI; bukan blocker P0-A.
- **Tidak ada tombol order / broker execution di P0.** Tidak ada tombol buy/sell di mana pun.
- Sumber data yang belum dipilih dinyatakan terbuka, tidak disamarkan seolah sudah terhubung. Tampilan membedakan instrumen kanonis/listing venue, jenis harga, availability pasar, kualitas data, serta `null` vs `not_applicable` beralasan; field yang tidak disediakan adapter tidak diisi estimasi.

## 10. Kriteria Penerimaan Visual

### 10.1 Checklist 100% terhadap referensi (desktop)

Verifikasi dengan screenshot berdampingan prototipe vs gambar referensi, per item:

- [ ] Title bar: tiga titik macOS, ikon panel, judul, tiga ikon kanan; tinggi dan warna sama.
- [ ] Sidebar: judul kapital, grup dan urutan menu Bab 4, label grup abu kecil, ikon garis, item aktif pill biru penuh teks putih, dua kartu status, Command Palette paling bawah.
- [ ] Header: kartu membulat, label kecil, judul besar, dua dropdown berlabel, Refresh kanan.
- [ ] Chart: label CHART, ticker besar, range 1M–All dengan pill aktif, Linear/Log, Export, candle hijau/merah, SMA oranye, sumbu harga kiri, sumbu tanggal bawah, crosshair putus-putus, tooltip gelap OHLC/Change/Volume.
- [ ] Lima kartu OHLCV sejajar: label kapital abu, angka besar tabular, satuan kecil.
- [ ] Tools: label TOOLS, judul Indicators and levels, SMA 20/50/200 aktif cokelat-oranye, EMA 20/RSI/MACD/Bollinger abu, Drawing Levels, input PRICE LEVEL, Add Level hijau, Clear, Live tape titik hijau.
- [ ] Status bar: strip tipis permanen feed/recorder/worker/database/last update/alerts.
- [ ] Warna, radius, border, jarak sesuai token Bab 2; penyimpangan tercatat sebagai keputusan eksplisit.
- [ ] CSS modular Bab 6: tidak ada hardcode di luar tokens, tidak ada style inline, state sebagai modifier, halaman tidak menyentuh shell.

### 10.2 Checklist mobile (sekitar 390px)

- [ ] Overflow horizontal halaman = 0px.
- [ ] Bottom navigation terjangkau jempol; drawer membuka dan menutup penuh; kartu status dan Command Palette di drawer tidak tertutup bottom nav/status bar.
- [ ] Chart terbaca tanpa zoom; crosshair/tooltip bekerja dengan sentuhan.
- [ ] Kartu OHLCV membungkus 3 kolom, terbaca.
- [ ] ToolsPanel di bawah chart / sheet yang dapat ditutup.
- [ ] Status bar ringkas dapat diperluas.
- [ ] Target sentuh cukup besar; teks terbaca tanpa zoom.

### 10.3 Checklist panduan pengguna (setiap halaman)

- [ ] Spesifikasi panduan halaman (Bab 12.2) tertulis di Bab 12.4 sebelum halaman dibangun.
- [ ] Tujuan halaman terbaca di header tanpa membuka bantuan.
- [ ] Maksimal tiga highlight tampil di atas lipatan.
- [ ] Tips muncul pada kunjungan pertama, dapat ditutup, dan dapat dibuka lagi lewat ikon bantuan.
- [ ] Setiap istilah teknis punya penjelasan dari glosarium PRD Bab 16.
- [ ] Status kosong, loading, error, dan engine terputus punya tampilan dan teks sendiri.
- [ ] ABSTAIN, LOCKOUT, dan penolakan Risk tampil sebagai keputusan beralasan, bukan sebagai error.
- [ ] Aksi berisiko menampilkan risk preview dan konfirmasi.
- [ ] Versi Master dan Beginner diperiksa dengan data yang sama.
- [ ] Aksesibilitas Bab 12.5 terpenuhi.
- [ ] Diperiksa di Windows, Linux, dan Android sesuai Bab 12.6.

Cara verifikasi: screenshot desktop berdampingan dengan referensi + screenshot viewport ponsel sekitar 390px, diperiksa item per item terhadap checklist ini. Lulus berarti semua item tercentang atau penyimpangannya tercatat sebagai keputusan eksplisit.

## 11. Belum Diputuskan

- **Frontend final**: React + TypeScript kandidat, belum final (`OD-07`, ADR-012). Kontrak CSS modular Bab 6 berlaku apa pun frontend-nya; nama komponen Bab 5 adalah nama desain, bukan komitmen framework.
- **Nilai token persis**: warna dan geometri Bab 2 sudah diukur dari gambar referensi (v0.1.1); yang tersisa [estimasi visual] adalah tipografi, radius, bayangan, dan warna teks. Pengukuran ulang dari screenshot prototipe berdampingan tetap wajib di Bab 10.
- **Set ikon final**: ikon garis menu/title bar mengikuti gaya referensi; pustaka ikon persisnya belum dipilih.
- **Font final**: sans-serif/Inter atau setara, belum dikunci.
- **Topologi pengiriman** sudah diputuskan (PRD Bab 15.4, `FR-PLAT-03`): tampilan desktop dan mobile dikirim lewat client Tauri 2 untuk Windows, Linux, dan Android. Bab 8 dokumen ini menjadi kontrak tampilan client Android. Apakah engine boleh berjalan di Android masih `OD-16`.
- **Bahasa UI**: Indonesia sebagai bahasa awal; dukungan bahasa lain belum diputuskan. Teks UI tetap disimpan terpisah dari komponen agar dapat diterjemahkan.
- **Halaman pengaturan master rules, akun, dan level otomasi** belum ada di menu Bab 4; posisinya di menu belum diputuskan.
- **Cakupan fitur di Android**: apakah halaman kompleks (Strategy Builder, Scenario Lab) tampil penuh atau ringkas di Android belum diputuskan.
- Lebar sidebar/tools terukur ±20% lebar jendela masing-masing pada referensi; apakah dikunci sebagai px tetap atau proporsi pada lebar jendela lain belum diputuskan. Breakpoint tablet target awal, bukan final.

## 12. Panduan Pengguna per Halaman

Bab ini mengatur bagaimana UI dibuat mudah dipahami, termasuk oleh pemula. Panduan hidup **di dalam area konten dan memakai komponen yang ada**; ia tidak mengubah shell yang dikunci Bab 1.2.

### 12.1 Prinsip

1. **Lima detik pertama** — setiap halaman menjawab: ini halaman apa, apa yang sedang terjadi, dan apa yang bisa saya lakukan.
2. **Bahasa sederhana dulu** — istilah teknis tetap dipakai, tetapi selalu bisa dijelaskan lewat glosarium PRD Bab 16.
3. **Tidak ada angka tanpa konteks** — angka hasil dan risiko selalu disertai satuan, periode, jumlah sampel, dan asumsi biaya.
4. **Diam bukan error** — ABSTAIN, LOCKOUT, dan penolakan Risk ditampilkan sebagai keputusan beralasan.
5. **Risiko terlihat sebelum aksi** — setiap aksi yang memengaruhi risiko menampilkan risk preview dan meminta konfirmasi.
6. **Konsisten** — pola panduan, posisi tombol bantuan, dan format status sama di semua halaman.

### 12.2 Kontrak panduan per halaman

Setiap halaman wajib punya spesifikasi panduan berikut sebelum dibangun:

| Elemen | Isi | Tampil di |
|---|---|---|
| Tujuan | Satu kalimat tentang fungsi halaman | Subjudul header konten |
| Highlight | Maksimal tiga hal terpenting yang harus dilihat | Kartu ringkas teratas di area konten |
| Tips | 2–4 tips kontekstual | Panel tips yang muncul pada kunjungan pertama, dapat ditutup, dan dibuka lagi lewat ikon bantuan |
| Istilah | Daftar istilah di halaman beserta penjelasannya | Tooltip pada istilah bergaris bawah titik |
| Status kosong | Kenapa kosong dan langkah berikutnya | Area konten utama |
| Loading | Apa yang sedang dikerjakan engine | Skeleton + teks singkat |
| Error | Apa yang gagal, dampaknya, dan langkah pemulihan; tanpa pesan teknis mentah | Area konten utama |
| Engine terputus | Status koneksi dan waktu data terakhir | Banner di atas konten + status bar |
| Master vs Beginner | Apa yang diringkas, disembunyikan, atau dijelaskan lebih banyak di Beginner | Spesifikasi halaman |
| Aksi berisiko | Aksi yang butuh risk preview dan konfirmasi | Spesifikasi halaman |

### 12.3 Onboarding

- **Setup pertama** terpandu: hubungkan client ke engine, pilih mode Master atau Beginner, mulai di akun demo, dan pilih preset master rules. Persetujuan risiko tidak dapat dilewati (`FR-UX-03`).
- **Tur singkat per halaman**: maksimal lima langkah, dapat dilewati, dan dapat diulang dari menu bantuan.
- **Mode belajar** (`FR-UX-05`) dapat diakses dari halaman Predictions dan SAKSI.

### 12.4 Spesifikasi awal per halaman

Spesifikasi berikut adalah titik awal dan dilengkapi sebelum halaman dibangun (kolom Master vs Beginner dan aksi berisiko diisi per halaman saat P1).

| Halaman | Tujuan | Highlight | Contoh tips | Contoh status kosong |
|---|---|---|---|---|
| Research Desk | Melihat apa yang sedang diteliti engine dan hasilnya | Kandidat aktif, ABSTAIN terbaru, pasar yang sedang diteliti | "ABSTAIN berarti engine memilih tidak masuk; klik untuk melihat alasannya." | "Belum ada hasil riset. Pasar sedang tutup atau data belum lengkap." |
| Charts | Membaca harga dan struktur pasar satu instrumen | Harga terakhir, perubahan, level penting | "Garis oranye adalah SMA; atur indikator di panel TOOLS." | "Pilih instrumen dari Watchlists untuk menampilkan chart." |
| Run History | Melihat riwayat run research dan simulator | Run terakhir, status, versi | "Setiap run dapat diulang dengan hasil yang sama." | "Belum ada run." |
| SAKSI Paper Simulation | Menilai kualitas sinyal tanpa modal | Expectancy setelah biaya, jumlah sampel, drawdown | "Winrate saja tidak cukup; lihat expectancy setelah biaya." | "Belum ada sinyal yang selesai dinilai." |
| Watchlists | Melihat instrumen yang diprioritaskan Discovery dan alasannya | Prioritas teratas, non-prioritas, alasan | "Prioritas bukan sinyal; ini daftar yang layak diteliti." | "Discovery belum berjalan untuk sesi ini." |
| Scenario Lab | Menguji varian hipotesis | Varian aktif, hasil vs dasar | "Varian tidak menggantikan hasil dasar." | "Belum ada varian." |
| Predictions | Melihat kandidat sinyal dan Signal Card per akun | Kandidat terbaru, status promosi strategi, asal instrumen, net RR, `stressed_risk`, sisa budget harian; tombol "Pakai sinyal" (L1: salin parameter; L2: kirim ke persetujuan) | "Lot dihitung dari risiko per trade, bukan jumlah tetap. Strategi berstatus research belum terbukti." | "Tidak ada kandidat. Engine sedang menunggu momen yang memenuhi rules." |
| Macro Intel | Melihat konteks lintas pasar dan regime | Regime per pasar, korelasi utama | "Konteks bukan pemicu entry." | "Data konteks belum tersedia." |
| Event Gate | Melihat status event dan lockout | Status CLEAR/WARNING/LOCKOUT, event terdekat | "LOCKOUT melindungi dari kondisi berisiko; sinyal tetap dicatat untuk SAKSI." | "Tidak ada event relevan dalam jendela ini." |
| Evidence Ledger | Menelusuri bukti setiap keputusan | Keputusan terbaru, integritas ledger | "Semua keputusan dapat ditelusuri dari sini." | "Ledger belum berisi keputusan." |
| Kalender Ekonomi | Melihat jadwal pasar dan event | Event hari ini, pasar buka/tutup | "Kalender mengikuti zona waktu Anda; UTC tersedia." | "Sumber kalender belum dipilih untuk pasar ini." |
| Berita | Melihat berita sebagai konteks | Headline terkait instrumen aktif | "Berita belum dipakai sebagai input sinyal." | "Belum ada berita terkait." |
| Market Discovery / Top Mover | Melihat alasan instrumen diprioritaskan | Top Mover, alasan prioritas | "Bergerak besar belum tentu layak dimasuki." | "Discovery belum berjalan." |
| Data Recorder | Memantau perekaman dan kualitas data | Status feed, gap, karantina, tingkat rekaman (Universe/Active/Discovery), kapasitas watchlist | "Gap dicatat apa adanya; tidak diisi." | "Recorder belum aktif." |
| Worker (Master) | Menjalankan Discovery atau Research langsung, di luar controller | Worker, input, Scope Configuration, provenance hasil | "Hasil worker yang dipanggil langsung dinilai dengan aturan yang sama." | "Belum ada worker yang dijalankan." |
| Mulai satu klik (Beginner) | Menjalankan alur otomatis Beginner | Syarat kelayakan: pernyataan risiko, demo, preset konservatif, strategi yang lolos promosi | "Sebelum ada strategi yang lolos bukti, mode ini hanya berjalan di demo dengan notifikasi." | "Belum ada strategi yang lolos promosi." |

### 12.5 Aksesibilitas

- Kontras teks memenuhi WCAG 2.1 AA (minimal 4,5:1 untuk teks normal) terhadap token warna Bab 2.
- Warna bukan satu-satunya penanda: naik/turun dan status juga memakai ikon, tanda (+/−), atau label.
- Target sentuh di Android mengikuti Bab 8 (sekitar 52px).
- Desktop dapat dioperasikan dengan keyboard, dengan fokus yang terlihat.
- Teks dapat diperbesar tanpa merusak layout.
- Waktu ditampilkan dalam zona waktu pengguna dengan opsi UTC; format angka mengikuti locale.

### 12.6 Perbedaan per platform

| Aspek | Desktop (Windows, Linux) | Android |
|---|---|---|
| Layout | Shell penuh Bab 3 | Shell dilipat Bab 8 |
| Koneksi engine | Lokal atau jarak jauh lewat Engine API, dengan profil koneksi (`FR-PLAT-06`) | Jarak jauh lewat Engine API dengan pairing (ADR-029) dan profil koneksi (`FR-PLAT-06`): LAN/Tailscale ke PC, Tailscale atau domain ke VPS |
| Fokus utama | Analisis, konfigurasi, review | Pemantauan, notifikasi, approval, Signal Card; fungsi tetap setara desktop (K-1, `OD-16` ditutup), hanya tata letaknya yang dilipat |
| Notifikasi | Notifikasi OS | Push notification; membuka layar konfirmasi, tidak pernah mengeksekusi langsung dari notifikasi |
| Kill switch | Selalu terlihat di status bar | Selalu satu ketukan dari layar utama |
| Panduan | Panel tips dan tooltip hover | Panel tips dan tooltip tekan-lama |
