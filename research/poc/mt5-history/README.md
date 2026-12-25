# PoC — Riwayat H1 CFD saham lewat MT5 (hanya baca)

| Lingkungan | Verdict |
|---|---|
| Windows | **NOT RUN** |
| Ubuntu 24.04 + Wine | **NOT RUN** |

Keduanya bukti terpisah. Lulus di Windows tidak berarti lulus di Wine.

**Pertanyaan:** apakah MT5 demo Exness memberi riwayat H1 yang layak pakai untuk AAPL, MSFT, NVDA, TSLA, dan AMZN? EURUSD jadi pembanding. Trading API tidak bisa: 103 dari 103 CFD saham `trading_disabled` dan candle dijawab 404 ([P0A-04](../../p0-a/exness-stock-cfd/README.md)).

**Keamanan:** tidak ada kode order. Selain akun demo ditolak sebelum dan sesudah setiap pembacaan. Script tidak punya opsi login atau password, dan nomor akun hanya tampil 4 digit terakhir. Satu-satunya perubahan di terminal: simbol yang belum ada di Market Watch ditambahkan ke sana.

## A. Windows

1. **Coba dulu akun demo MT5 yang sudah ada** (nomor berakhiran `0184`, dipakai proyek lama 13 Des 2026). Buka terminal MT5 Exness dan lihat apakah masih tersambung. Exness menghapus akun demo yang lama tidak dipakai, dan yang sudah terhapus tidak bisa dipulihkan ([sumber](https://get.exness.help/hc/en-us/articles/360013191919-Real-and-demo-accounts)).
2. **Hanya kalau akun itu sudah mati**, buat yang baru di Personal Area: **My Accounts → Open Account → Standard → Continue → Demo**, pilih platform **MT5**, lalu **Create an Account**.
   Panduan Exness: [How to create trading accounts](https://get.exness.help/hc/en-us/articles/4408633634322).
   Login di jendela MT5, bukan di PowerShell.
3. Di MT5: **Tools → Options → Charts → Max. bars in chart**, isi `1000000`, OK. **Tutup dan buka lagi MT5**, karena setelan ini baru berlaku sesudah restart ([sumber](https://www.metatrader5.com/en/terminal/help/startworking/settings)). Biarkan MT5 terbuka dan tersambung.
4. Jalankan saat pasar forex buka (bukan Sabtu, Minggu, 25 Des, atau 1 Jan), supaya jam server bisa diukur. Di PowerShell, dari folder repo:

```powershell
cd research\poc\mt5-history
py -3.12 -m venv $HOME\aiges-mt5-venv
& $HOME\aiges-mt5-venv\Scripts\python.exe -m pip install MetaTrader5
& $HOME\aiges-mt5-venv\Scripts\python.exe -I mt5_history_probe.py --prior prior\forexengine-2026-12-13.json
echo $LASTEXITCODE
```

Paket `MetaTrader5` 5.0.6231 punya wheel untuk Python 3.6–3.14, hanya Windows 64-bit ([PyPI](https://pypi.org/project/MetaTrader5/#files)).

Kalau di PC ada beberapa MT5 (Exness, OANDA, Finex), tunjuk yang Exness. Script menolak broker lain:

```powershell
--terminal "C:\Program Files\MetaTrader 5 EXNESS\terminal64.exe"
```

Folder di atas hanya contoh. Cek lokasi aslinya lewat klik kanan shortcut → Open file location.

## B. Ubuntu 24.04 + Wine

1. Pasang MT5 dengan script resmi MetaQuotes, tanpa `sudo`, lalu restart ([sumber](https://www.metatrader5.com/en/terminal/help/start_advanced/install_linux)). Setujui Mono dan Gecko kalau diminta.

```bash
wget https://download.terminal.free/cdn/web/metaquotes.software.corp/mt5/mt5linux.sh
less mt5linux.sh      # baca dulu: script ini meminta sudo
bash mt5linux.sh
```

Domain `terminal.free` memang yang tertulis di halaman resmi MetaTrader 5 dan [artikel MetaQuotes](https://www.mql5.com/en/articles/625) (dicek 25 Des 2026).

2. Buka MT5, login ke akun demo yang sama, dan ulangi langkah A3.
3. Pasang Python Windows di folder Wine yang sama (`~/.mt5`). **Langkah ini belum terbukti:** saya tidak menemukan panduan resmi MetaQuotes untuk Python di Wine. Unduh `python-3.12.10-amd64.exe` dari [python.org](https://www.python.org/downloads/release/python-31210/), lalu:

```bash
export WINEPREFIX=~/.mt5
wine ~/Downloads/python-3.12.10-amd64.exe /quiet TargetDir='C:\Python312'
wine 'C:\Python312\python.exe' -m pip install MetaTrader5
cd research/poc/mt5-history
wine 'C:\Python312\python.exe' -I mt5_history_probe.py --prior prior/forexengine-2026-12-13.json ; echo $?
```

## Yang dikirim balik

- File `results/windows-….json` atau `results/wine-….json`. Isinya hitungan dan hash, tanpa harga.
- Kalau tidak ada file, salin teks yang muncul dan angka exit code.
- Jangan kirim atau commit folder `aiges-raw` di folder pengguna. Itu data harga berlisensi.

| Exit | Arti | Exit | Arti |
|---:|---|---:|---|
| 0 | semua PASS | 15 | simbol tidak ada |
| 2 | opsi salah | 16 | nol bar |
| 10 | paket belum terpasang | 17 | ada FAIL |
| 11 | terminal tidak bisa disambung | 18 | INCONCLUSIVE atau belum lengkap |
| 12 | belum login atau tidak tersambung | 19 | bukan terminal Exness |
| 13 | bukan akun demo | 20 | error lain |
| 14 | akun berganti di tengah jalan | | |

Kalau muncul "several symbols match", tambahkan misalnya `--symbol AAPL=AAPLm`.

## Cara verdict dihitung

Angka ini garis ukur PoC, **bukan batas yang sudah disetujui owner**.

| Verdict | Syarat |
|---|---|
| FAIL | Ada bar ganda, urutan mundur, waktu di luar jam bulat, OHLC tidak masuk akal, spread negatif, bar tertutup berubah atau hilang di tarikan kedua, atau lubang > 5% |
| INCONCLUSIVE | Lubang > 1%, volume nol > 1%, > 3 hari kerja kosong berturut-turut, rentang < 730 hari, bar terakhir > 7 hari, jumlah bar mentok `maxbars`, permintaan gagal, bar baru muncul di tarikan kedua, atau OHLC beda dari data lama |
| PASS | Tidak ada satu pun di atas |

- Lubang dihitung dari pola data sendiri, karena API Python tidak punya jadwal sesi. Jam yang hilang di lebih dari separuh hari terlihat seperti jam tutup dan **tidak** dilaporkan.
- Split tidak menentukan verdict. Tanggal sebelum bar pertama ditandai `NOT_TESTABLE_BEFORE_FIRST_BAR`, bukan lulus.
- TSLA 25 Agu 2022 (3:1, [sumber](https://ir.tesla.com/press-release/tesla-announces-three-one-stock-split)) saya tambahkan karena mungkin masih masuk rentang data.

## Bukti lama dari codebase lain

ForexEngine, akun demo MT5 Exness, diambil 13 Des 2026. Ini **bukan hasil script ini**.

| Simbol | Bar H1 | Rentang |
|---|---:|---|
| AAPLm | 10.993 | 1 Agu 2022 10:00 – 11 Des 2026 21:00 |
| MSFTm | 10.990 | sama |
| NVDAm | 10.994 | sama |

[`prior/forexengine-2026-12-13.json`](prior/forexengine-2026-12-13.json) hanya berisi jumlah dan SHA-256, per bulan dan total. Script membandingkan rentang yang sama dan menyebut bulan yang berubah. File `results/` lama juga bisa dipakai sebagai `--prior`.

Yang terlihat saat membaca data itu:

- Bar mulai 1 Agu 2022, jadi split AAPL dan TSLA 2020 serta AMZN Juni 2022 kemungkinan tidak bisa diuji. Di NVDA 10 Jun 2024 tidak ada lompatan seukuran split.
- Sejak 7 Des 2026 jumlah bar per hari naik dari 10 menjadi 20–23. Jam sesi tampaknya berubah.

## Fakta dari dokumentasi

- **Demo:** `account_info().trade_mode` ([Python](https://www.mql5.com/en/docs/python_metatrader5/mt5accountinfo_py)) dengan nilai DEMO, CONTEST, REAL ([enum](https://www.mql5.com/en/docs/constants/environment_state/accountinformation)).
- **Akhiran simbol:** Standard memakai `m` ([Exness](https://get.exness.help/hc/en-us/articles/360014560220-Account-type-suffixes)). Script tetap mencarinya lewat [`symbols_get`](https://www.mql5.com/en/docs/python_metatrader5/mt5symbolsget_py).
- **Batas riwayat:** hanya bar dalam batas "Max. bars in chart" ([copy_rates_range](https://www.mql5.com/en/docs/python_metatrader5/mt5copyratesrange_py), [copy_rates_from_pos](https://www.mql5.com/en/docs/python_metatrader5/mt5copyratesfrompos_py)). Permintaan pertama bisa belum lengkap karena data masih diunduh ([CopyRates](https://www.mql5.com/en/docs/series/copyrates)), jadi script mengulang sampai stabil.
- **Dasar harga:** `chart_mode` menyebut bar dibuat dari Bid atau Last ([sumber](https://www.mql5.com/en/docs/constants/environment_state/marketinfoconstants)). Script mencatat nilainya.
- **Simbol tersembunyi** ditambahkan dengan [`symbol_select`](https://www.mql5.com/en/docs/python_metatrader5/mt5symbolselect_py).
- **Waktu:** dokumen Python menyebut UTC, tetapi [forum MQL5](https://www.mql5.com/en/forum/517653) menyebut itu jam server broker; jawaban forum itu bukan dari MetaQuotes. Exness menyatakan servernya UTC+0 ([sumber](https://get.exness.help/hc/en-us/articles/4405235684498-Instrument-trading-hours)). Script mengukurnya dua cara: tick baru dibanding jam PC, dan pergeseran jam buka mingguan EURUSD antara musim panas dan dingin.

## Yang dibuktikan dan yang tidak

**Kalau PASS:** akun dan terminal itu memberi riwayat H1 yang konsisten pada hari pengujian, di lingkungan itu saja.

**Tidak dibuktikan:** harga sama dengan bursa, biaya, eksekusi order, kestabilan jangka panjang, izin lisensi data, atau adanya edge.

**Belum terbukti:**

- Python dan numpy berjalan di Wine.
- Arti kolom `spread` per bar (minimum, rata-rata, atau terakhir). Dokumen [MqlRates](https://www.mql5.com/en/docs/constants/structures/mqlrates) tidak menjelaskannya.
- Cara Exness menyesuaikan riwayat harga saat split. [Halamannya](https://get.exness.help/hc/en-us/articles/4404683212818-Stock-splits) hanya membahas posisi dan order.
- Deteksi Wine lewat `wine_get_version`. Halaman WineHQ tidak bisa saya buka.
- Isi `mt5linux.sh`. Situsnya tidak bisa dibuka dari tempat saya bekerja, jadi script itu belum saya periksa.
- Perilaku paket asli. Semua test memakai modul MT5 tiruan.

## Test (Linux, tanpa MT5)

```bash
python3 -I test_mt5_history_probe.py
```
