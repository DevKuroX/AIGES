# Reference Harvest Matrix — AIGES

Tanggal: 14 Desember 2026
Status: inventaris referensi untuk gerbang bukti. **Bukan PRD AIGES.** PRD lama (`~/workspace/pearl-re/FOREXENGINE-PRD.md`) tidak diubah.

Keputusan pengguna yang menjadi saringan: AIGES independen, bukan kelanjutan ForexEngine lama; research engine fokus saham dan forex; bukti pertama simulator saham IDX; SAKSI adalah modul simulator/evidence; master rules berbasis persentase dengan batas rugi harian asumsi 5–10%; momentum/timing dengan Event Gate per kelas event; semua infrastruktur/engine/fitur kedua referensi diinventaris, lalu diadopsi selektif lewat gerbang bukti.

## 1. Metode dan batas bukti

Sumber yang dibaca: `BASELINE.md`, `FOREXENGINE-VS-PEARL.md`, `FOREXENGINE-PRD.md` (sebagai sumber inventaris), `TACTICAL-CORE-ENGINE-DESIGN.md`, `BOT-MANAGER-ARCHITECTURE.md`, `RECOMMENDED-STACK.md`, dan `RANGKUMAN-GAGASAN-AIGES.md`. Struktur file hasil ekstraksi installer PEARL diinspeksi nama/strukturnya saja; tidak ada binary yang dijalankan, tidak ada kode/profile proprietary PEARL yang disalin, dan tidak ada kredensial yang dikutip.

Status bukti per item memakai empat label:

- **Terverifikasi** — terlihat langsung pada artefak yang diinspeksi (installer PEARL statis) atau dokumen yang ada.
- **Klaim sumber** — dinyatakan pemilik proyek/pembuat produk, belum diperiksa di kode atau runtime.
- **Inferensi** — rekonstruksi dari komponen/konfigurasi/nama yang terlihat; urutan dan formula persisnya belum dibuktikan.
- **Unknown** — bukti tidak tersedia di sumber yang ada.

Batas bukti yang menentukan seluruh matriks ini:

- **PEARL** dinilai dari installer v1.0.3 yang diinspeksi statis (hash, daftar isi NSIS, ekstraksi selektif, strings), landing page, dan devlog publik. Keberadaan namespace/kelas di binary membuktikan kode ikut terkompilasi, **bukan** membuktikan fitur aktif, selesai, dipakai pada konfigurasi default, atau profitable. Angka 488 adalah jumlah direktori engine di installer dan 1.498 adalah jumlah file pair-profile untuk 26 simbol; itu **bukan** bukti 500+/700+ engine aktif.
- **ForexEngine lama** dinilai dari overview yang diberikan pemilik proyek. Source code, test report, dan runtime-nya belum diperiksa, sehingga penegakan desain di kode belum terverifikasi dan profitabilitas belum terbukti.
- Dokumen `TACTICAL-CORE-ENGINE-DESIGN.md`, `BOT-MANAGER-ARCHITECTURE.md`, `RECOMMENDED-STACK.md`, dan sebagian besar `FOREXENGINE-PRD.md` adalah **usulan desain asisten**, bukan baseline sistem yang sudah berjalan. Item dari dokumen itu ditandai sumbernya sebagai usulan desain agar tidak menyamar jadi warisan terverifikasi.
- Bukti kedua sisi asimetris: PEARL terinspeksi artefaknya tetapi tidak runtime-nya; ForexEngine lama terdeskripsi desainnya tetapi tidak artefaknya. Perbandingan di matriks ini adalah perbandingan konsep dan kematangan yang dilaporkan, bukan vonis kualitas kode.

Keputusan per item: **Adopt** (prinsip/kontrak diambil apa adanya menjadi calon requirement AIGES), **Adapt** (konsep diambil, dibangun ulang dengan cara AIGES), **Reject** (ditolak dengan alasan), **Defer** (ditunda sampai bukti/kebutuhan muncul). Prioritas: **P0** = bukti pertama SAKSI saham IDX, **P1** = tahap forex/operasional berikutnya, **P2** = kemudian atau di luar fokus.

## 2. Inventaris ForexEngine lama dan usulan desain terkait

| ID | Item | Sumber asal | Status bukti | Keputusan | Alasan terhadap prinsip AIGES | Prioritas | Catatan adaptasi |
|---|---|---|---|---|---|---|---|
| FE-01 | Prinsip research-first, risk-first, evidence-driven | Overview ForexEngine | Klaim sumber | Adopt | Inti identitas AIGES; dipilih ulang secara sadar | P0 | — |
| FE-02 | HOLD/ABSTAIN sebagai keputusan sah | Overview ForexEngine | Klaim sumber | Adopt | Sejalan momentum/timing: diam adalah keputusan | P0 | ABSTAIN ikut dinilai SAKSI |
| FE-03 | Pemisahan otoritas Research / Risk / Execution | Overview ForexEngine | Klaim sumber | Adopt | Mencegah sinyal menjadi perintah order | P0 | Eksekusi lapisan terakhir |
| FE-04 | Risk Engine berhak veto | Overview ForexEngine | Klaim sumber | Adopt | Risk Guard garda terdepan sesuai keputusan pengguna | P0 | Di bawah master rules pengguna |
| FE-05 | RiskApprovalToken single-use dengan expiry | Overview ForexEngine | Klaim sumber | Adapt | Otorisasi eksekusi yang dapat diaudit | P1 | Terikat hash keputusan, akun, simbol, arah, volume maks, harga terburuk; baru relevan saat eksekusi |
| FE-06 | Position sizing dari risk budget dan jarak invalidasi | PRD lama / usulan desain | Inferensi | Adapt | Master rules persentase, bukan flat lot | P0 | Pisahkan alokasi modal, exposure, risiko saat SL kena; adaptasi lot IDX dan forex |
| FE-07 | Kill switch manual dan otomatis | Overview ForexEngine | Klaim sumber | Adopt | Penghentian total harus dapat dipercaya | P1 | Cabut token aktif; restart butuh izin eksplisit |
| FE-08 | Quarantine data/record buruk | Overview ForexEngine | Klaim sumber | Adapt | Data buruk tidak boleh masuk riset diam-diam | P0 | Termasuk aksi korporasi/suspensi IDX |
| FE-09 | Emergency exit | Overview ForexEngine | Klaim sumber | Adapt | Perlindungan saat state tidak terverifikasi | P1 | Di dalam envelope kebijakan yang disetujui |
| FE-10 | Evidence ledger append-only | Overview ForexEngine | Klaim sumber | Adopt | Fondasi SAKSI dan audit keputusan | P0 | Snapshot bukti tiap sinyal |
| FE-11 | Decision lineage dan snapshot keputusan | Overview ForexEngine | Klaim sumber | Adopt | Keputusan harus dapat direkonstruksi | P0 | Versi keputusan tidak ditimpa diam-diam |
| FE-12 | Lima identitas record: provider, akun, mata uang akun, environment, timestamp sumber | Overview ForexEngine | Klaim sumber | Adapt | Mencegah pencampuran akun/mata uang/sumber | P0 | Tambah identitas bursa/sekuritas dan sesi untuk IDX |
| FE-13 | Validasi data: bid<ask, stale tick, timestamp, nilai tidak masuk akal | Overview ForexEngine | Klaim sumber | Adapt | Fail-closed sebelum riset bekerja | P0 | Aturan per aset; forex tanpa volume sentral |
| FE-14 | Label arsitektur L0–L7 | Overview ForexEngine | Unknown | Reject | Fungsi L2 dan L4 tidak dirinci; label tanpa definisi bukan requirement | P2 | — |
| FE-15 | Core Research Engine 7-layer | Overview ForexEngine | Klaim sumber | Adapt | Konsep lapisan riset berguna, strukturnya belum terdefinisi | P1 | Definisikan ulang dari kebutuhan AIGES, bukan warisan label |
| FE-16 | Konteks taktis 4H dan trigger 1H | Usulan desain Tactical | Inferensi | Adapt | Membaca pattern ala trader besar dengan konteks dan timing | P0 | Interval disesuaikan sesi IDX dan forex; candle close untuk keputusan utama |
| FE-17 | Enam keluarga pattern: trend pullback, breakout-retest, range rejection, liquidity sweep reversal, compression expansion, failed breakout | Usulan desain Tactical | Inferensi | Adapt | Sedikit hipotesis terukur lebih baik dari ratusan nama pattern | P0 | Tiap keluarga divalidasi SAKSI per aset/regime/sesi |
| FE-18 | Evidence graph bukti pendukung dan penentang | Usulan desain Tactical | Inferensi | Adopt | Evidence-driven, bukan voting indikator | P0 | Skor mentah tidak disebut probabilitas |
| FE-19 | Meta-arbitration berbobot out-of-sample dan effective independent bets | Usulan desain / PRD lama | Inferensi | Adapt | Mencegah engine berkorelasi dihitung sebagai bukti independen | P1 | ABSTAIN bila bukti konflik |
| FE-20 | Sinyal sebagai state hidup dengan lifecycle dan expiry | Usulan desain Bot Manager | Inferensi | Adopt | Sinyal diperbarui mengikuti pasar sesuai gagasan pengguna | P0 | State weakened/invalidated/expired/abstain/blocked/quarantined |
| FE-21 | Entry zone dan harga terburuk yang diizinkan | Usulan desain Tactical | Inferensi | Adapt | Tidak mengejar harga yang sudah lari | P1 | Limit di zona bila struktur memberi waktu |
| FE-22 | SL di invalidasi struktur plus buffer spread/ATR | Usulan desain Tactical | Inferensi | Adapt | SL dari tesis, bukan angka pip tetap | P0 | Bila sizing/RR tidak layak, ABSTAIN |
| FE-23 | Partial TP bertahap dan trailing yang hanya memperketat risiko | Usulan desain Tactical | Inferensi | Adapt | Sejalan scalping mengamankan profit bertahap | P0 | Ambang dibuktikan SAKSI; biaya per provider/sekuritas masuk hitungan |
| FE-24 | Time stop dan regime invalidation exit | Usulan desain Tactical | Inferensi | Adapt | Tesis yang tidak bergerak atau batal harus keluar | P1 | Horizon per pattern/regime |
| FE-25 | Bot Leader/Manager sebagai orkestrator operasional | Gagasan pengguna + usulan desain | Inferensi | Adapt | Job desk jelas, Leader dapat dikontrol pengguna | P1 | Batas otoritas final terhadap veto Risk Guard masih keputusan terbuka |
| FE-26 | Bot Research: data, pattern, fitur, label, validasi, profile | Gagasan pengguna + usulan desain | Inferensi | Adapt | Pemasok bahan research engine, bukan pengirim order | P0 | Tambah perekaman harga berinterval untuk SAKSI |
| FE-27 | Bot Trading/Worker: watcher, updater, executor, position manager, safeguard | Gagasan pengguna + usulan desain | Inferensi | Adapt | Worker menjaga posisi, bukan hanya entry | P1 | Larangan averaging/revenge/mengejar harga |
| FE-28 | Registry bot, izin, heartbeat, lifecycle | Usulan desain Bot Manager | Inferensi | Adapt | Bot tanpa identitas dan izin tidak menerima job | P1 | Dashboard job desk |
| FE-29 | Kontrak antarbot beridentitas, berversi, berexpiry | Usulan desain Bot Manager | Inferensi | Adapt | Perintah tanpa otorisasi jelas ditolak | P1 | Hash payload dan evidence reference |
| FE-30 | Safeguard berespons bertingkat: watch, block entries, reduce, emergency exit, kill switch | Usulan desain Bot Manager | Inferensi | Adopt | Respons proporsional terhadap kondisi tidak wajar | P1 | Kill switch otomatis tanpa menunggu Leader |
| FE-31 | Mode observe, shadow, demo, live canary, live | Usulan desain / PRD lama | Inferensi | Adapt | Gerbang bukti sebelum modal nyata | P0 | Shadow diperkuat menjadi SAKSI; bukti pertama IDX |
| FE-32 | Validasi in-sample/out-of-sample, walk-forward, purged validation, stress biaya | Overview + usulan desain | Klaim sumber | Adopt | Anti-overfitting dan anti-lookahead | P0 | Biaya spread/komisi/swap/slippage wajib masuk |
| FE-33 | Atribusi MFE/MAE dan counterfactual ABSTAIN | Overview + usulan desain | Klaim sumber | Adopt | Mengukur kualitas sinyal, bukan winrate saja | P0 | Expectancy dalam R setelah biaya |
| FE-34 | Profile registry berversi dengan metrik validasi dan tanggal revalidasi | Usulan desain | Inferensi | Adapt | Profile naik kelas hanya dengan bukti | P0 | Status research/shadow/demo/live/quarantined |
| FE-35 | Drift monitor dan quarantine pattern/engine | Usulan desain | Inferensi | Adapt | Kualitas yang drift tidak boleh terus memegang modal | P1 | Promosi/karantina mengikuti bukti SAKSI |
| FE-36 | Startup safety: default tidak mengaktifkan bot/entry | Laporan pengguna P0-A | Klaim sumber | Adopt | Fail-closed sejak menyala | P1 | Status PASS lama bukan milestone AIGES; konsepnya yang diambil |
| FE-37 | Account/currency integrity dan isolasi record | Laporan pengguna P0-B | Klaim sumber | Adapt | Integritas identitas adalah syarat audit | P0 | Perluas ke sekuritas/bursa/sesi |
| FE-38 | Pipeline simulation dengan skenario penolakan, expiry, replay, crash recovery, HOLD | Laporan pengguna P0-C | Klaim sumber | Adapt | Menguji gerbang sebelum operasional | P0 | Skenario ditulis ulang untuk SAKSI IDX |
| FE-39 | Controlled dry-run integration sebagai gerbang anti-bypass | Laporan pengguna P0-C2, belum selesai | Klaim sumber | Adapt | Membuktikan tidak ada jalur order tanpa otorisasi | P1 | Checklist lama adalah bahan, bukan status AIGES |
| FE-40 | Multi-provider Exness API/MT5, Finx MT5, OANDA MT5 (empat koneksi demo dilaporkan tersinkronisasi) | Laporan pengguna | Klaim sumber | Defer | Daftar provider lama bukan roadmap AIGES; fokus bukti IDX dulu | P1 | Provider forex dipilih ulang dengan contract test |
| FE-41 | MT5 melalui Wine di Linux atau Windows VPS/VM | Dokumen perbandingan; halaman resmi MT5 | Terverifikasi | Adapt | MT5 tidak punya build Linux native; adapter opsional, bukan fondasi | P2 | Bridge tidak diekspos ke internet publik |
| FE-42 | OANDA v20 REST API sebagai direct API | Overview ForexEngine | Unknown | Defer | Opsi belum diselesaikan/diverifikasi | P2 | Verifikasi cakupan data/order/reconciliation dulu |
| FE-43 | Control center: status bot, sinyal hidup, alasan accept/reject, risk monitor, journal | PRD lama / usulan desain | Inferensi | Adapt | Operator harus melihat alasan, bukan hanya BUY/SELL | P1 | UI tidak punya jalur order langsung |
| FE-44 | Label roadmap lama P1 UI remediation dan M6 Android LOCKED | Laporan pengguna | Klaim sumber | Reject | Label dan status proyek lama bukan milestone AIGES | P2 | Android dinilai ulang bila kebutuhan muncul |
| FE-45 | Rust daemon untuk core operasional | Rekomendasi stack asisten | Inferensi | Defer | Stack belum diputuskan pengguna; jangan rewrite karena rekomendasi | P2 | Bandingkan biaya migrasi vs manfaat |
| FE-46 | Tauri 2 + TypeScript/React/Vite untuk UI | Rekomendasi stack asisten | Inferensi | Defer | Bentuk workspace AIGES masih terbuka | P2 | — |
| FE-47 | Python laboratorium riset/kalibrasi offline | Rekomendasi stack asisten | Inferensi | Adapt | Iterasi riset cepat; bukan otak eksekusi | P0 | Paritas replay dengan semantics runtime wajib dibuktikan |
| FE-48 | DuckDB + Parquet untuk data historis | Rekomendasi stack asisten | Inferensi | Defer | Kebutuhan volume data historis belum diukur | P1 | Nilai setelah perekaman SAKSI berjalan |
| FE-49 | SQLite WAL untuk state, journal, audit lokal | Rekomendasi stack asisten | Inferensi | Adapt | Sederhana dan cukup untuk personal | P1 | Append-only untuk evidence |
| FE-50 | Aturan prop firm sebagai batas risiko | PRD lama | Inferensi | Reject | Di luar fokus AIGES personal saham/forex | P2 | Batas rugi harian AIGES berdiri sendiri |
| FE-51 | Inspirasi filosofi quantitative ala Renaissance | Overview ForexEngine | Klaim sumber | Reject | Inspirasi bukan requirement dan bukan klaim kesetaraan | P2 | — |
| FE-52 | Personal first, bukan publik/komersial | PRD lama | Inferensi | Adopt | Menjaga scope dan prioritas bukti | P0 | — |
| FE-53 | Secret di OS credential store, token antarbot berumur pendek dan berscope | PRD lama | Inferensi | Adopt | Pelajaran keamanan dari packaging PEARL | P1 | Secret tidak masuk journal/laporan |

## 3. Inventaris PEARL

Catatan bukti: item PEARL di bawah ini berasal dari inspeksi statis installer v1.0.3. "Terverifikasi" berarti komponen/file/namespace terlihat pada artefak; itu tidak membuktikan fitur aktif, selesai, atau profitable. Konsep boleh dibangun ulang secara orisinal; kode, profile, parameter, dan aset proprietary PEARL tidak disalin.

| ID | Item | Sumber asal | Status bukti | Keputusan | Alasan terhadap prinsip AIGES | Prioritas | Catatan adaptasi |
|---|---|---|---|---|---|---|---|
| PE-01 | Desktop shell Rust + Tauri 2.11.5 + WebView2 | Installer PEARL | Terverifikasi | Defer | Bentuk workspace AIGES belum diputuskan | P2 | Shell menjalankan sidecar dan health check |
| PE-02 | Backend sidecar C#/ASP.NET Core di 127.0.0.1 | Installer PEARL | Terverifikasi | Adapt | Pemisahan UI dan backend lokal masuk akal | P2 | Teknologi dipilih ulang; bukan warisan stack |
| PE-03 | SQLite lokal untuk storage | Installer PEARL | Terverifikasi | Adapt | Cukup untuk state/journal personal | P1 | Evidence append-only |
| PE-04 | Namespace/storage PostgreSQL ikut terkompilasi | Installer PEARL | Terverifikasi | Defer | Belum ada kebutuhan multi-user/server | P2 | — |
| PE-05 | Pair-profile pack per engine-simbol-timeframe | Installer PEARL | Terverifikasi | Adapt | Parameter per instrumen/timeframe dengan versi dan metadata validasi | P0 | Dibangun orisinal untuk IDX/forex; profile PEARL tidak disalin |
| PE-06 | 488 direktori engine dan 1.498 file profile untuk 26 simbol | Installer PEARL | Terverifikasi | Reject | Jumlah artefak bukan bukti engine aktif atau kualitas | P2 | Angka dicatat sebagai baseline artefak saja |
| PE-07 | Keluarga nama engine: harmonic, adaptive trend/breakout/z-score, fusion, Hurst regime, Kalman deviation, momentum divergence, Fibonacci/RSI, liquidity/structure, XGBoost reversal | Nama file profile PEARL | Terverifikasi | Adapt | Bahan hipotesis, bukan otoritas entry | P1 | Hanya keluarga terukur yang lolos validasi SAKSI |
| PE-08 | Calibration Lab | Dokumen perbandingan / klaim produk | Inferensi | Adapt | Kalibrasi sebagai produk riset, bukan script sekali jalan | P0 | Bandingkan kombinasi, korelasi, drawdown, degradasi OOS |
| PE-09 | Strategy Lab | Dokumen perbandingan / klaim produk | Inferensi | Adapt | Ruang uji hipotesis sebelum promosi | P1 | Terhubung profile registry |
| PE-10 | Backtest engine bernama Lean dan VectorBT di namespace | Installer PEARL | Terverifikasi | Defer | Nama terkompilasi bukan bukti aktif/valid | P2 | Backtest AIGES event-driven dengan biaya |
| PE-11 | Monte Carlo | Klaim produk | Klaim sumber | Adapt | Stress distribusi hasil dan tail risk | P1 | Sesudah walk-forward, bukan penggantinya |
| PE-12 | Arbitration/orchestration opini engine | Namespace PEARL | Terverifikasi | Adapt | Penggabungan opini harus berbobot bukti | P1 | Bobot OOS per regime; konflik menghasilkan ABSTAIN |
| PE-13 | Scanner instrumen | Namespace PEARL | Terverifikasi | Adapt | Memindai universe terfokus secara mekanis | P0 | Universe IDX likuid dulu |
| PE-14 | Sentiment analysis | Namespace dan konfigurasi PEARL | Terverifikasi | Defer | Nilai tambahnya belum terbukti untuk bukti pertama | P2 | Hanya fitur pendukung bila menambah edge OOS |
| PE-15 | ML: LightGBM/XGBoost, retraining, shadow mode ML | Konfigurasi dan nama engine PEARL | Terverifikasi | Defer | ML sebelum bukti dasar mengundang overfitting | P2 | Gerbang OOS dan shadow wajib |
| PE-16 | Reinforcement learning feature flag | Konfigurasi PEARL | Terverifikasi | Reject | Di luar kebutuhan dan bukti AIGES | P2 | — |
| PE-17 | Dynamic Kelly sizing | Konfigurasi PEARL | Terverifikasi | Reject | Bertabrakan dengan master rules persentase yang dibatasi pengguna | P2 | Sizing dari risk budget dan invalidasi |
| PE-18 | Modul factors dan physics | Namespace PEARL | Terverifikasi | Defer | Isi dan validitasnya unknown dari inspeksi statis | P2 | Butuh definisi dan bukti sebelum dinilai |
| PE-19 | Intermarket analysis | Namespace PEARL | Terverifikasi | Adapt | Konteks indeks/mata uang relevan untuk saham dan forex | P1 | IHSG sebagai regime IDX; DXY/indeks sebagai konteks forex |
| PE-20 | Order flow | Namespace PEARL | Terverifikasi | Defer | Ketersediaan data IDX/forex retail belum terverifikasi | P2 | Nilai setelah sumber data diputuskan |
| PE-21 | Multi-timeframe bar hub | Namespace PEARL | Terverifikasi | Adapt | Konteks dan trigger butuh bar multi-interval yang konsisten | P0 | Session boundary per aset eksplisit |
| PE-22 | Historical candle syncer | Namespace PEARL | Terverifikasi | Adapt | Data historis top instrumen adalah bahan research engine | P0 | Identitas sumber dan kualitas data tercatat |
| PE-23 | Market data stream hub dan realtime tick feed | Namespace PEARL | Terverifikasi | Adapt | Perekaman harga berinterval untuk SAKSI | P0 | Stale feed memicu NO_TRADE |
| PE-24 | Venue coordinator dan ranking venue | Namespace dan konfigurasi PEARL | Terverifikasi | Adapt | Koordinasi provider terpusat | P1 | Ranking berdasarkan bukti eksekusi, bukan klaim |
| PE-25 | Banyak venue adapter terkompilasi: Binance, OKX, Deribit, FXCM, MT4, MT5, OANDA, cTrader | Installer PEARL | Terverifikasi | Defer | Ekspansi venue sebelum jalur utama terbukti adalah risiko | P2 | Contract test per provider |
| PE-26 | Bridge MT5: EA MQL5 di terminal + bridge .NET lokal HTTP/TCP | Installer PEARL | Terverifikasi | Adapt | Jalur MT5 yang jujur soal ketergantungan terminal | P2 | Dibangun orisinal; autentikasi, heartbeat, fail-closed |
| PE-27 | Bridge MT4 | Installer PEARL | Terverifikasi | Reject | Di luar fokus AIGES | P2 | — |
| PE-28 | cTrader bridge sumber C# tanpa executable MCP yang disertakan | Installer PEARL | Terverifikasi | Defer | Belum lengkap sebagai jalur operasional | P2 | Butuh bridge MCP lokal dan kredensial Open API |
| PE-29 | MCP relay dan jalur MCP lokal | Installer PEARL | Terverifikasi | Adapt | AI/MCP sebagai observasi dan analisis | P2 | Tanpa otoritas order di luar Risk token |
| PE-30 | AI copilot multi-provider (Anthropic, OpenAI, Groq) | Namespace PEARL | Terverifikasi | Defer | Bukan kebutuhan bukti pertama | P2 | Tidak bebas mengirim order |
| PE-31 | Delivery sinyal Telegram/Discord | Namespace PEARL | Terverifikasi | Adapt | Alert operator untuk safeguard dan status | P1 | Alert, bukan otoritas eksekusi |
| PE-32 | Shadow account | Namespace PEARL | Terverifikasi | Adapt | Cikal bakal konsep SAKSI: menilai tanpa modal nyata | P0 | Diperkuat metadata sinyal, biaya realistis, counterfactual ABSTAIN |
| PE-33 | Trade journal dan metrics | Namespace/dokumen PEARL | Inferensi | Adapt | Audit hasil dan kualitas keputusan | P0 | Terhubung evidence ledger |
| PE-34 | Capital allocator | Namespace PEARL | Terverifikasi | Adapt | Alokasi modal mengikuti bukti | P1 | Di bawah master rules; promosi/karantina engine |
| PE-35 | Operational risk: spread, staleness, latency, venue health, kill switch | Konfigurasi PEARL | Terverifikasi | Adopt | Pemeriksaan operasional sebelum entry | P0 | Ambang per aset/provider |
| PE-36 | Signal validator: confidence, setup score, max age, dedup cooldown | Konfigurasi PEARL | Terverifikasi | Adapt | Menyaring sinyal basi dan duplikat | P0 | Confidence harus terkalibrasi |
| PE-37 | Gate regime, sesi, dan news | Rekonstruksi workflow PEARL | Inferensi | Adapt | Sejalan Market Clock dan Event Gate AIGES | P0 | Kelas event menentukan masuk atau lockout |
| PE-38 | Execution routing dan TWAP executor | Namespace PEARL | Terverifikasi | Defer | Eksekusi tahap akhir; TWAP belum tentu cocok scalping | P2 | Routing hanya dengan token valid |
| PE-39 | Exit planner dan retry | Namespace PEARL | Terverifikasi | Adapt | Pengelolaan exit terencana | P1 | Retry tidak membabi buta pada status unknown |
| PE-40 | Reconciliation posisi/order | Namespace PEARL | Terverifikasi | Adopt | State lokal harus cocok dengan broker/sekuritas | P1 | Mismatch memblokir entry baru |
| PE-41 | Terminal detector | Namespace PEARL | Terverifikasi | Defer | Utilitas operasional spesifik MT5 | P2 | Nilai bersama adapter MT5 |
| PE-42 | Prop-firm endpoints dan aturan prop firm | Rekonstruksi workflow PEARL | Inferensi | Reject | Di luar fokus AIGES | P2 | — |
| PE-43 | Lisensi, trial, pricing, konfigurasi pembayaran | Installer PEARL | Terverifikasi | Reject | AIGES personal, bukan produk komersial | P2 | — |
| PE-44 | Packaging membawa bin/obj, Debug/Release, output multi-architecture terduplikasi | Installer PEARL | Terverifikasi | Reject | Bloat dan risiko kebocoran artefak | P2 | Checklist packaging bersih |
| PE-45 | File token backup dan tutorial berisi kredensial teks biasa yang terekspos | Installer PEARL | Terverifikasi | Reject | Pelanggaran keamanan; nilai kredensial tidak dicatat di sini | P2 | Secret di credential store; audit installer |
| PE-46 | Feature flags konfigurasi: ML, sentiment, RL, MTF filter, circuit breaker | Konfigurasi PEARL | Terverifikasi | Adapt | Kemampuan diaktifkan bertahap dengan gerbang | P1 | Flag tercatat dan berversi, bukan mutasi diam-diam |
| PE-47 | Workspace accounts dan pair preferences | Installer PEARL | Terverifikasi | Adapt | Preferensi instrumen/akun operator | P1 | Tanpa workspace bawaan yang sensitif |
| PE-48 | Venue dan profile crypto (Binance, OKX, BTCUSD, ETHUSD) | Installer PEARL | Terverifikasi | Reject | Crypto belum jadi fokus AIGES | P2 | Dinilai ulang hanya bila scope berubah |
| PE-49 | Profile indeks NAS100 | Nama file profile PEARL | Terverifikasi | Defer | Indeks berperan konteks/regime, bukan fokus sinyal | P2 | — |
| PE-50 | Profile emas dan perak (XAUUSD, XAGUSD) | Nama file profile PEARL | Terverifikasi | Defer | Komoditas pendukung intermarket, bukan fokus awal | P2 | — |
| PE-51 | Klaim jumlah engine aktif 500+/700+ dan klaim performa katalog | Landing page/klaim produk | Klaim sumber | Reject | Jumlah dan klaim bukan bukti kualitas | P2 | Bukti adalah OOS dan forward test yang dapat diaudit |
| PE-52 | Dashboard alasan sinyal diterima/ditolak | Dokumen perbandingan | Inferensi | Adapt | Operator melihat evidence dan verdict, bukan hanya arah | P1 | Termasuk alasan ABSTAIN dan lockout |
| PE-53 | Engine quarantine berbasis performa menyimpang | Dokumen perbandingan | Inferensi | Adapt | Engine yang drift kehilangan alokasi | P1 | Batas drift ditetapkan sebelum live |
| PE-54 | Venue adapter contract seragam: account, quote, bars, positions, orders, submit, cancel, amend, reconciliation | Dokumen perbandingan | Inferensi | Adapt | Kontrak provider yang dapat diuji | P1 | Contract test per provider/sekuritas |

## 4. Ringkasan hitungan

Total item terinventaris: **107** (53 dari ForexEngine lama/usulan desain terkait, 54 dari PEARL).

| Keputusan | ForexEngine lama | PEARL | Total |
|---|---:|---:|---:|
| Adopt | 15 | 2 | 17 |
| Adapt | 29 | 28 | 57 |
| Reject | 4 | 10 | 14 |
| Defer | 5 | 14 | 19 |
| **Total** | **53** | **54** | **107** |

Prioritas: P0 = 36 item, P1 = 36 item, P2 = 35 item.

Pola yang terlihat dari hitungan: warisan ForexEngine lama dominan di prinsip, governance, dan desain proses (banyak Adopt/Adapt, sedikit Reject), tetapi status buktinya kebanyakan klaim sumber dan inferensi desain. Warisan PEARL dominan di konsep infrastruktur dan produk (banyak Adapt), dengan Reject/Defer terbanyak karena packaging, klaim jumlah engine, crypto/prop-firm, dan fitur yang belum terbukti aktif. Tidak ada item PEARL yang di-Adopt sebagai kode atau profile; dua Adopt PEARL adalah konsep pemeriksaan operasional dan reconciliation.

## 5. Item yang tidak dapat diinventaris dan bukti yang dibutuhkan

| # | Yang belum dapat diinventaris/dinilai | Kenapa | Bukti yang dibutuhkan |
|---|---|---|---|
| U-01 | Algoritme tiap engine PEARL dan arti parameter profile | Hanya nama file dan jumlah profile yang terverifikasi; isi profile proprietary tidak disalin dan formula tidak terobservasi | Dokumentasi resmi atau observasi runtime yang sah; tanpa itu hanya konsep keluarga pattern yang dinilai |
| U-02 | Formula konsensus/arbitration dan anti-entry PEARL | Rekonstruksi workflow tidak membuktikan urutan pemanggilan dan bobot | Observasi runtime atau dokumentasi teknis resmi |
| U-03 | Engine PEARL mana yang aktif pada konfigurasi default | Namespace dan direktori terkompilasi/terpaket bukan bukti aktif | Menjalankan aplikasi dengan lisensi sah dan mencatat state, atau dokumentasi resmi |
| U-04 | Sumber data historis/live PEARL per venue | Tidak terbukti dari inspeksi statis | Dokumentasi provider atau observasi runtime |
| U-05 | Framework frontend dan chart library PEARL | Strings hanya mengindikasikan dev server Vite | Inspeksi aset frontend yang lebih dalam |
| U-06 | Keamanan penyimpanan secret dan perilaku lisensi/trial PEARL saat runtime | Aplikasi tidak dijalankan | Observasi runtime yang sah |
| U-07 | Stack ForexEngine lama per modul (bahasa core, UI, bridge) | Source code belum diberikan | Source code atau inventaris modul dari pemilik proyek |
| U-08 | Penegakan RiskApprovalToken di kode: tanda tangan, ikatan hash, jalur bypass | Baru klaim desain/overview | Source code dan contract test jalur order |
| U-09 | State recovery ForexEngine lama saat crash di tengah order unknown | Belum ada test report yang diperiksa | Laporan uji P0-C2 dan log reconciliation |
| U-10 | Definisi formal L2 dan L4 pada arsitektur L0–L7 | Tidak dirinci di overview | Definisi tertulis pemilik proyek |
| U-11 | Normalisasi clock, timezone, sesi, dan timestamp broker ForexEngine lama | Belum terdokumentasi di sumber | Dokumen desain data atau source code |
| U-12 | Perhitungan korelasi exposure antar-provider dan antar-simbol | Belum terdokumentasi di sumber | Dokumen desain risk atau source code |
| U-13 | Profitabilitas dan edge live kedua referensi | ForexEngine lama belum terbukti; klaim PEARL belum diaudit live independen | Forward test yang dapat diaudit dengan biaya realistis |
| U-14 | Cakupan OANDA v20 dan provider forex lain untuk data/order/reconciliation | Opsi belum diverifikasi | Dokumentasi resmi provider dan contract test akun demo |
| U-15 | Sumber data IDX historis/real-time, bid/ask, dan biaya sekuritas | Di luar kedua referensi; regulasi dan ketentuan sekuritas harus diverifikasi | Sumber resmi IDX/OJK dan ketentuan sekuritas yang dipilih |

## 6. Rekomendasi item yang layak naik jadi requirement PRD AIGES

Item berikut layak naik menjadi requirement ber-ID di PRD AIGES karena sesuai keputusan pengguna dan dapat diverifikasi. Item Adapt naik sebagai requirement hasil adaptasinya, bukan sebagai salinan referensi.

**P0 — bukti pertama SAKSI saham IDX:**
FE-01, FE-02, FE-03, FE-04, FE-06, FE-08, FE-10, FE-11, FE-12, FE-13, FE-16, FE-17, FE-18, FE-20, FE-22, FE-23, FE-26, FE-31, FE-32, FE-33, FE-34, FE-37, FE-38, FE-47, FE-52, PE-05, PE-08, PE-13, PE-21, PE-22, PE-23, PE-32, PE-33, PE-35, PE-36, PE-37.

**P1 — tahap forex dan operasional:**
FE-05, FE-07, FE-09, FE-15, FE-19, FE-21, FE-24, FE-25, FE-27, FE-28, FE-29, FE-30, FE-35, FE-36, FE-39, FE-43, FE-48, FE-49, FE-53, PE-03, PE-07, PE-09, PE-11, PE-12, PE-19, PE-24, PE-31, PE-34, PE-39, PE-40, PE-46, PE-47, PE-52, PE-53, PE-54.

**Tidak naik jadi requirement:** seluruh item Reject (FE-14, FE-44, FE-50, FE-51, PE-06, PE-16, PE-17, PE-27, PE-42, PE-43, PE-44, PE-45, PE-48, PE-51) dan seluruh item Defer sampai bukti atau kebutuhan yang disebut di matriks tersedia.

Catatan gerbang: naik jadi requirement PRD tidak sama dengan terbukti bekerja. Setiap requirement tetap wajib punya cara verifikasi, dan kualitas sinyal/engine tetap harus dibuktikan SAKSI sebelum menyentuh modal.
