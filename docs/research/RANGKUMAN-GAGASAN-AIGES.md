# Rangkuman Gagasan AIGES

Tanggal: 14 Desember 2026
Status: rangkuman historis sesi pembahasan. **Bukan source of truth.** Keputusan produk yang berlaku ada di `../PRD.md` v0.5 dan keputusan teknis yang berlaku ada di `../ARCHITECTURE.md` v0.4.

Dokumen ini memisahkan tiga status secara tegas:
- **Keputusan pengguna** — sudah ditetapkan pengguna dalam diskusi.
- **Gagasan pengguna** — arah dan ide dari pengguna, angka/detailnya masih asumsi.
- **Usulan asisten** — belum menjadi keputusan pengguna.

## 1. Identitas proyek

**Keputusan pengguna**
- Proyek baru bersifat independen, bukan kelanjutan repo ForexEngine lama.
- Repo ForexEngine lama dan PEARL hanya referensi; yang diambil infrastruktur dan konsep otaknya.
- PRD lama dinilai terlalu condong ke kedua referensi tersebut.
- Nama proyek: **AIGES**.
- **SAKSI** adalah modul simulator/evidence AIGES: menyaksikan, mencatat, dan mengadili hasil setiap sinyal sebelum menyentuh modal.
- Research engine untuk sekarang fokus ke **saham dan forex**. Indeks berperan sebagai konteks/regime; crypto belum jadi fokus.
- Bukti pertama simulator difokuskan ke **saham IDX**.

**Gagasan pengguna**
- Proyek terfokus pada research data market: menggabungkan technical chart yang sering digunakan trader besar dengan data aktual.
- Dipandang sebagai terobosan: analisis manual master trader dengan batasan, disatukan dalam satu workspace yang lebih luas dan terkontrol.
- Bukan trading brutal 24/7, melainkan berbasis momentum dan timing.

**Usulan asisten**
- Identitas inti: otak riset dan penjaga modal; eksekusi adalah lapisan terakhir, bukan pusatnya.
- Klaim terobosan yang dapat dibuktikan adalah integrasinya (analisis taktis + audit sinyal oleh simulator + rules berjenjang + satu workspace terkontrol), bukan klaim komponennya belum pernah ada.

## 2. Research engine

**Gagasan pengguna**
- Data historis untuk setiap top pair/instrumen berdasarkan volume, sebagai bahan research engine.
- Membaca pattern chart taktis, termasuk konteks interval besar dan trigger interval lebih kecil (4H/1H dibahas pada sesi sebelumnya).
- Sinyal harus terus diperbarui mengikuti pasar, bukan sekali riset lalu berhenti setelah entry.

**Usulan asisten**
- Satu inti bersama, dua adapter aset (saham IDX dan forex): format sinyal, simulator, master rules, Event Gate, dan evidence ledger bersama; data, sesi, arah posisi, dan model biaya berbeda per aset.
- Pemilihan universe bukan volume semata: gabungan likuiditas, spread, volatilitas yang dapat ditradingkan, dan kualitas data. Volume forex tidak setara volume saham karena forex tidak memiliki volume sentral.
- Universe dinamis harus berversi untuk menghindari survivorship bias.
- Pattern diperlakukan sebagai hipotesis dengan bukti pendukung dan penentang; HOLD/ABSTAIN adalah keputusan sah.
- Regime indeks (mis. IHSG untuk saham IDX) adalah konteks wajib.

## 3. SAKSI — simulator dan evidence

**Gagasan pengguna**
- Mencatat setiap harga dengan interval untuk instrumen yang terfokus.
- Setiap sinyal research engine memiliki metadata: `signal_id`, waktu, versi, SL, TP, trailing, dan sejenisnya.
- Dari waktu sinyal dibuat, pergerakan harga sesudahnya diikuti dalam kurun tertentu untuk mengetahui apakah sinyal menghasilkan profit atau rugi **tanpa entry nyata**.
- Simulator menentukan winrate serta kualitas sinyal dan research engine.

**Usulan asisten**
- Winrate saja tidak cukup dan dapat menipu. SAKSI juga mengukur expectancy dalam R setelah biaya, MFE/MAE, urutan sentuhan TP vs SL, waktu mencapai hasil, dan performa per versi engine, pattern, regime, sesi, dan kelas event.
- Sinyal ABSTAIN juga dicatat dan dievaluasi (peluang yang dilewatkan adalah data kualitas).
- Simulator tetap mencatat sinyal hipotetis saat entry dilarang (mis. event lockout) untuk membuktikan apakah larangan itu menyelamatkan modal atau membuang peluang.
- Sistem promosi/karantina: versi engine magang di simulator terlebih dahulu; alokasi modal naik-turun mengikuti bukti; engine yang kualitasnya drift dikarantina.
- Snapshot bukti yang melahirkan sinyal disimpan agar keputusan dapat direkonstruksi (evidence ledger).

## 4. Bot Manager dan job desk

**Gagasan pengguna**
- Setiap bot punya job desk: Bot Leader, Bot Research, Bot Trading/Worker.
- Leader mengontrol semua bot dan dapat dikontrol pengguna.
- Bot Research terutama mengumpulkan data pattern teknikal dan bahan research engine.
- Bot Trading/Worker tidak hanya entry: harus tahu kapan masuk dan stop, mengelola posisi, safeguard terhadap pergerakan tidak wajar, dan memicu kill switch.

**Usulan asisten (belum diputuskan pengguna)**
- Hierarki otoritas: pengguna → Risk Guard berhak veto/token → Bot Leader sebagai orkestrator operasional → Bot Research/Bot Trading → bridge broker/sekuritas.
- Leader berotoritas operasional penuh tetapi tidak boleh melewati kebijakan pengguna dan veto Risk Guard.
- Sinyal sebagai state hidup: watching, armed, triggered, active, weakened, invalidated, expired, abstain, blocked, quarantined, closed.
- Safeguard berespons bertingkat: watch → block entries → reduce exposure → emergency exit → kill switch.

## 5. Master rules dan risiko

**Gagasan pengguna**
- Setiap bot punya rules, dan ada master rules di atasnya untuk safety risk.
- Jumlah lot/ukuran posisi hasil riset tidak boleh mentah; berbasis persentase saldo, bukan flat. Contoh asumsi pengguna: limit memakai 30% saldo, 70% aman.
- RR ratio TP/SL tidak boleh melebihi batas rules.
- Max rugi 5–10% adalah **asumsi batas per hari**, bukan per trade.
- Scalping mengamankan profit bertahap dengan rasio; target kecil asal konsisten (contoh pengguna: untung 2% asal konsisten sudah aman).
- Fee, spread, dan komisi wajib diperhitungkan; setiap provider punya ketentuan sendiri.

**Usulan asisten**
- Tiga angka dipisah tegas: alokasi modal, exposure/margin, dan risiko saat SL kena.
- Batas rugi harian dibuat bertingkat: soft stop (berhenti entry baru) dan hard stop (tutup/kunci hari itu).
- Target profit harus didefinisikan per apa (per trade/hari/sesi) sebelum dinilai kecil atau besar; biaya transaksi menentukan kelayakan scalping, terutama di IDX dengan komisi dan pajak penjualan serta di forex dengan spread/swap per provider.
- Partial TP bertahap mengamankan profit tetapi memotong kemenangan besar; trade-off-nya diukur SAKSI, bukan diasumsikan.

## 6. Timing, momentum, dan Event Gate

**Keputusan pengguna**
- Event penting dipakai dua-duanya tergantung kelas event-nya: sebagian momen masuk mengikuti momentum, sebagian dihindari sampai arah jelas.
- Dilarang masuk saat high risk.
- Jam/sesi tiap aset berbeda: saham dan forex punya jam tertentu; crypto buka sepanjang hari (tetapi belum jadi fokus).

**Usulan asisten**
- Lapisan Market Clock + Event Gate sebelum sinyal boleh dieksekusi, dengan status bernama: OFF, WATCH, ARMED, EVENT_LOCKOUT, COOLDOWN.
- Empat kelas event:
  1. Sistemik (CPI, NFP, keputusan bank sentral): hindari, masuk setelah arah jelas.
  2. Terjadwal terukur (earnings, data menengah, pembukaan sesi): boleh mengikuti momentum dengan syarat konfirmasi struktur, spread normal, sizing sesuai rules.
  3. Momentum sesi (overlap London–New York, pembukaan IDX/AS): ladang utama.
  4. Shock tak terjadwal: dilarang entry baru, lindungi posisi dan modal.
- Kelas event ditentukan potensi surprise, dampak likuiditas/spread, relevansi aset, dan kecepatan harga menemukan arah; kelas dapat berubah berdasarkan bukti SAKSI.
- Waktu dan jarak ke event menjadi metadata kualitas sinyal.

## 7. Karakter saham IDX (bukti pertama)

**Usulan/pertimbangan asisten, belum keputusan pengguna**
- Volume transaksi nyata dan sesi jelas adalah alasan IDX cocok untuk bukti pertama.
- Praktis long-only: SELL umumnya berarti keluar posisi atau abstain.
- Batas gerak harian dan fraksi harga dapat membuat sinyal benar tidak dapat dieksekusi; angka regulasi wajib diverifikasi dari sumber resmi IDX/OJK dan ketentuan sekuritas sebelum implementasi.
- Likuiditas terkonsentrasi; aksi korporasi dan suspensi dapat memutus kontinuitas data.
- Biaya sekuritas menentukan kelayakan scalping.

## 8. Yang turun jadi referensi/pelajaran

- Status dan label proyek lama (P0-A/B/C, P0-C2, P1, M6, L0–L7) bukan milestone AIGES.
- Daftar provider/koneksi demo lama bukan roadmap bawaan.
- Profile engine dan struktur modul PEARL bukan fondasi arsitektur.
- Pelajaran tetap berharga sebagai bukti: loop operasional lama belum terbukti memakai pipeline baru; packaging PEARL membawa duplikasi dan kredensial teks biasa; bridge MT5 tetap bergantung terminal; MT5 di Linux berjalan melalui Wine, bukan native.
- Prinsip research-first, risk-first, evidence-driven, veto Risk Guard, HOLD/ABSTAIN, dan evidence ledger dipilih ulang secara sadar, bukan warisan otomatis.

## 9. Keputusan yang masih terbuka

- Universe awal saham IDX: saham likuid papan atas, ranking volume/likuiditas dinamis, atau saham momentum volume meledak.
- Batas otoritas final Bot Leader terhadap veto Risk Guard.
- Angka final master rules: alokasi modal, risiko per trade, batas rugi harian bertingkat, RR minimum/maksimum.
- Definisi target profit scalping (per trade/hari/sesi) dan skema partial TP/trailing.
- Sumber data historis dan real-time IDX serta forex, termasuk kualitas bid/ask dan biaya per provider/sekuritas.
- Tech stack dan bentuk workspace AIGES.
- Kriteria promosi versi engine dari SAKSI ke modal nyata.
- Kapan PRD AIGES ditulis/revisi — menunggu perintah eksplisit pengguna.
