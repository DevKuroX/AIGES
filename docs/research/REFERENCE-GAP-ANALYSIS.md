# Targeted Reference Gap Analysis — AIGES

Tanggal: 15 Desember 2026
Status: daftar keputusan build-versus-reuse. **Bukan PRD, bukan dokumen arsitektur baru.** PRD AIGES v0.4, architecture.md, design.md, Reference Harvest Matrix (107 entri: Adopt 17, Adapt 57, Reject 14, Defer 19), dan PRD lama tidak diubah oleh dokumen ini. Tidak ada crate/modul baru, tidak ada coding, tidak ada kode repo yang diinstal atau dijalankan — inspeksi teks/dokumentasi resmi read-only.

Metode: enam proyek diperiksa hanya pada fokus yang ditetapkan pengguna. Untuk tiap proyek dijawab lima hal: kemampuan tersedia, cara implementasi bekerja (bahasa/stack, lisensi, kematangan, batasan), cakupan di matriks/PRD, keputusan Adopt/Adapt/Reject/Defer untuk celah, dan alasan bangun sendiri. Label bukti: **fakta terverifikasi** (repo/dokumentasi resmi), **klaim sumber** (README/vendor, belum diverifikasi independen), **inferensi**, **unknown**.

## 1. Ringkasan keputusan build versus reuse

Kesimpulan utama: **tidak satu pun dari enam proyek layak menjadi fondasi kode AIGES P0.** Yang dipanen adalah kontrak dan pola desainnya; mesinnya tetap dibangun sendiri, sempit, sesuai kontrak SAKSI dan mikrostruktur IDX. Alasan berulang di semua proyek sama: tidak ada yang menyediakan data/semantik IDX, tidak ada yang menyediakan ABSTAIN counterfactual + evidence ledger + master rules ber-veto, dan stack-nya bertabrakan dengan Rust+Tauri + SQLite P0 — kecuali NautilusTrader yang Rust-native tetapi masih release candidate v2.

| Komponen AIGES | Keputusan | Referensi | Alasan ringkas |
|---|---|---|---|
| Simulator SAKSI (matching/fill/fee/latency) | **Build** (pola Nautilus) | NautilusTrader | Semantik IDX + fill konservatif tidak native di mana pun; Nautilus v2 RC, API breaking, LGPL |
| Urutan event deterministik, dual timestamp, seed, golden replay | **Adopt prinsip** | NautilusTrader, Hindsight | Menutup ambiguitas intra-timestamp dan reproduksibilitas yang belum diatur PRD |
| Run manifest + experiment/trial registry | **Adopt kontrak, build ringan di SQLite** | Qlib, Hindsight, OpenQuant | Koreksi multiple testing butuh penyebut trial yang teraudit; MLflow berlebihan |
| Point-in-time / available_at / instrument_id permanen / survivorship | **Adopt kontrak** | Hindsight, Qlib PIT | AIGES mewajibkan rekonstruksi tetapi belum menetapkan semantik waktu-pengetahuan |
| Research workflow & alpha evaluation | **Adapt kontrak, reject engine** | Qlib | Paradigma skor cross-sectional ≠ pattern event + ABSTAIN; diagnostik skor P1 |
| Integrasi data provider | **Adapt pola, build trait Rust** | OpenBB | OpenBB V5 tanpa data IDX; pola registry/fetcher dipanen, runtime Python tidak |
| Modularitas handler/plugin | **Adapt pola** | LEAN, OpenBB | Pisah port datafeed vs brokerage; registry trait statis, bukan dynamic loading |
| Reality/cost model per provider | **Adapt** | LEAN, Nautilus | Profil biaya berversi memperkuat FR-RISK-09 |
| Robustness reporting | **Adopt disiplin label, adapt panel P1** | OpenQuant | Bukti tidak tersedia dinyatakan tidak tersedia; biaya nol ≠ bukti ketahanan |
| Workspace/UI quant umum | **Reject sebagai fondasi** | OpenBB, OpenQuant | Shell sudah dikunci design.md; bukan bukti kualitas sinyal |
| ML/factor zoo, optimizer, RL, scripting bebas | **Defer/Reject** | Qlib, OpenQuant, LEAN | Mesin multiple testing sebelum bukti pertama; konsisten PE-15/PE-16/PE-18 |
| Library eksternal sebagai dependency | **Defer** (spike Nautilus P1) | NautilusTrader | Gerbang: golden cases kontrak 7.3.1 identik tanpa fork + v2 stable |

## 2. Microsoft Qlib — research workflow dan alpha evaluation

Sumber: https://github.com/microsoft/qlib · https://qlib.readthedocs.io/en/latest/component/workflow.html · https://qlib.readthedocs.io/en/latest/advanced/PIT.html · https://qlib.readthedocs.io/en/latest/component/report.html

**Kemampuan (fakta).** Workflow deklaratif `qrun` (config YAML: dataset → training → backtest → evaluasi) dan workflow-by-code modular; data layer kolomnar dengan expression engine fitur, processor learnable terpisah inferensi vs learning dengan `fit_start_time/fit_end_time`, segmen train/valid/test dan label horizon eksplisit; Point-in-Time database fundamental (tanggal publikasi vs periode laporan, termasuk amendemen); Alpha158/Alpha360 dan model zoo (LightGBM/XGBoost, LSTM/Transformer, market-dynamics, RL eksekusi); experiment management `QlibRecorder` berbasis MLflow dengan record baku SignalRecord/SigAnaRecord/PortAnaRecord; evaluasi alpha dua lapis — diagnostik sinyal (IC, Rank IC, kuantil, long-short) terpisah dari analisis portofolio (excess return dengan/tanpa biaya, information ratio, drawdown, turnover); backtest strategi skor (TopkDropout) dengan exchange model generik; task rolling dan online serving.

**Implementasi.** Python 3.8–3.12, lisensi **MIT**, repo sejak 2020, ±51 ribu bintang, 24 rilis (fakta halaman repo). Klaim sumber: "active and continuing development"; contoh return README bukan bukti edge teraudit. Batasan terverifikasi: dataset resmi dinonaktifkan sementara, data Yahoo diakui tidak sempurna, config/artefak pada dasarnya jalur eksekusi kode (`trusted=True`). Unknown: dukungan semantik IDX (lot, fraksi, ARA/ARB, suspensi, pajak) tidak ditemukan.

**Cakupan matriks/PRD.** FE-32 (walk-forward/OOS/purged/stress biaya, Adopt P0), FE-33 (MFE/MAE, counterfactual ABSTAIN), FE-10/FE-11 (ledger/lineage), FE-34 (profile registry), PE-08/PE-09 (Calibration/Strategy Lab), FE-47 (Python lab), PE-15/PE-18 Defer (ML/factors), PE-16 Reject (RL), FR-RESEARCH-01 (universe berversi), Bab 11.2 (multiple testing + baseline dikunci — kebijakannya ada, mekanismenya belum).

**Celah dan keputusan.**
- **Adopt P0 — experiment/trial registry + run manifest:** setiap pengujian SAKSI satu run terdaftar mengikat hash config, versi universe, snapshot data, definisi pattern/label, segmen in/out, versi kontrak simulator + model biaya, status hasil; run gagal tetap tercatat. Tanpa ini koreksi multiple testing tidak punya penyebut teraudit.
- **Adapt P0 — PIT as-of umum:** valid_time vs known_at + revisi untuk semua input riset; query selalu as-of waktu keputusan, revisi tidak menimpa versi lama.
- **Adapt P0 — fit-scope + embargo:** parameter turunan-data menyatakan jendela fit in-sample; embargo ≥ horizon evaluasi terpanjang.
- **Adapt P0-D — turnover + cost-drag + excess vs benchmark** di laporan portofolio.
- **Adapt P1 — diagnostik skor (IC/Rank IC/kuantil/decay)** sebelum portofolio; bukan pengganti Statistical PASS.
- **Defer P2** Alpha158/360, model zoo, expression DSL, factor mining, online serving. **Reject** TopkDropout sebagai strategi, RL, config-sebagai-kode, artefak pickle tepercaya.

**Alasan bangun sendiri.** Paradigma tidak cocok: ranking cross-sectional harian → portofolio selalu-terinvestasi, tanpa ABSTAIN/SL invalidasi/veto; exchange model generik lebih longgar dari kontrak SAKSI dan buta mikrostruktur IDX. Stack Python+ML berat vs Rust+Tauri; data resmi nonaktif sehingga perekaman IDX tetap pekerjaan sendiri; MLflow pelacak eksperimen, bukan evidence ledger deterministik. Lisensi MIT mengizinkan — penolakan murni teknis/metodologis.

## 3. OpenBB — data integration dan research workspace

Sumber: https://github.com/openbq-org/OpenBB (berpindah dari OpenBB-finance/OpenBB) · https://docs.openbb.co/odp/python/extensions/providers · https://docs.openbb.co/odp/python/migration-from-v4 · https://openbq.org:443/news/a-new-home-for-openbb-projects.html

**Kemampuan (fakta).** Open Data Platform: satu set perintah data diekspos ke Python, REST, CLI, MCP, Excel, Workspace. Ekstensi empat jenis via entry points: provider (Fetcher: transform_query → extract → transform), router, OBBject, charting; V5 namespace per provider sehingga sumber eksplisit di path. Introspeksi coverage provider. Ekstensi technical/quantitative/econometrics/news. Workspace widget dari custom backend HTTP. Inferensi: tidak ditemukan simulator portofolio sekelas SAKSI, Risk Guard, lifecycle sinyal/ABSTAIN, evidence ledger, perekaman gap-honest, atau semantik IDX.

**Implementasi.** Python murni + FastAPI/Pydantic. Lisensi V5 **Apache-2.0**, V4 AGPL-3.0-only — andalkan LICENSE per versi yang dipin, bukan badge GitHub. Kematangan/transisi: repo sejak 2020, ±6.917 commit, 58 rilis, tetapi OpenBB Inc. wind down, stewardship berpindah (OpenBQ Foundation, Workspace ke FINOS), V5 breaking: 15 provider V4 dihapus termasuk yfinance/FMP/Tiingo. **Data IDX tidak terverifikasi ada** — tidak ada provider BEI di daftar V5. OpenBB tidak meng-host data; hak simpan/redistribusi ditentukan sumber. Kredensial disarankan di JSON/TOML/env — bertabrakan NFR-01. Ekstensi in-process.

**Cakupan.** FE-12/FR-DATA-01/04 (identitas sumber), FE-13 (fail-closed), PE-22/PE-23 (historical/stream), PE-24 (koordinasi provider), PE-54/FR-BOT-17 (kontrak adapter — tetapi itu kontrak eksekusi, bukan data), PE-25/FE-40 Defer (banyak adapter), FE-47, PE-29/FR-BOT-20 (MCP P2), FE-53/NFR-01 (secret).

**Celah dan keputusan.**
- **Adopt konsep P0** — sumber eksplisit di namespace + registry kapabilitas provider data yang bisa diintrospeksi, dengan contract test provider data.
- **Adapt P0 desain** — pola Fetcher tiga tahap + model bertipe berversi menjadi trait adapter Rust; metadata lisensi/retensi per dataset sebagai field wajib.
- **Adapt P1** — technical/quantitative sebagai lab Python offline (FE-47). **Defer P1** sidecar makro (FRED/IMF/ECB) setelah bukti IDX, pin V5 Apache, verifikasi terms. **Defer P2** widget Workspace/MCP.
- **Reject** OpenBB sebagai fondasi data/core, jalur V4 AGPL+yfinance, plugin pihak ketiga in-process, kredensial file/env, jumlah provider sebagai bukti kualitas.

**Alasan bangun sendiri.** Bukti pertama IDX dan OpenBB V5 tidak menyediakan datanya — pekerjaan tersulit tidak berkurang. Nilai inti AIGES tidak ada di OpenBB. Pola integrasinya cukup diadaptasi ke trait+registry Rust tanpa mewarisi runtime Python, model kredensial pelanggar NFR-01, breaking V5, dan transisi stewardship.

## 4. Hindsight — reproducibility dan versioned data

Sumber: https://github.com/co-rtex/hindsight · https://github.com/co-rtex/hindsight/blob/main/docs/METHODOLOGY.md · https://github.com/co-rtex/hindsight/blob/main/STATUS.md

Catatan: proyek kecil backtesting ekuitas, bukan Hindsight agent-memory.

**Kemampuan (klaim README/dokumentasi).** Backtest ekuitas harian self-hosted yang dapat direproduksi dari manifest; OHLCV mentah berversi point-in-time (`available_at`, split/dividen per tanggal efektif, total-return as-of); dataset Parquet immutable content-addressed SHA-256 via DuckDB; `instrument_id` permanen terpisah ticker dengan interval validitas rename/reuse/listing/delisting; engine event-driven harian (fill sesi berikutnya, slippage, komisi, partial fill, larangan fill volume nol, output fingerprint deterministik); ledger append-only + replay audit; walk-forward, cost sweep, bootstrap, deflated Sharpe, regime breakdown, Research Integrity Report; job durable PostgreSQL idempotent ber-lease/fencing. Inferensi: nilai terbesarnya disiplin kontrak reproduksibilitas, bukan strategi/UI.

**Implementasi.** Python 3.12, FastAPI, PostgreSQL 17, Redis/RQ, DuckDB/Parquet, Next.js/React, Docker Compose (fakta repo). Repo dibuat 30 Okt 2026, 700 commit, **0 star/fork/release/tag publik**; versi rc hanya lokal. **Tidak ada file LICENSE terlihat — lisensi unknown, kode tidak boleh diasumsikan bebas dipakai.** Data bawaan sintetis, adapter vendor baru kontrak fixture, hanya bar harian kalender NYSE tanpa leverage/shorting, deployment publik dilarang proyek sendiri sampai security gate selesai. Klaim test internal (1.744 test, oracle, mutasi) belum terverifikasi independen dan diakui direview sesi yang sama. Kematangan: rapi sebagai proyek portfolio, belum terbukti infrastruktur produksi/teradopsi.

**Cakupan.** FE-10/FE-11, FE-12/FE-37, FE-13, FE-32, FE-34, FE-38, FE-47, FE-49, PE-13/PE-22/PE-23/PE-32/PE-33; PRD FR-DATA-01/02/04/05/06, FR-RESEARCH-01/03/07, FR-SAKSI-01–08 + Bab 7.3.1, FR-RISK-01/09, NFR-05. Belum eksplisit: manifest, fingerprint, content-addressed, point-in-time, available_at, instrument_id permanen, delisting/survivorship, versi dataset, input/output hash, seed, oracle/mutation testing, idempotency.

**Celah dan keputusan.**
- **Adopt P0** — run manifest SAKSI (dataset hash, versi universe/engine/kontrak/profile/master rules/model biaya, commit/build, hash config kanonis, seed, input hash, output fingerprint); pemisahan waktu kejadian/sumber/terima/available_at; data mentah immutable dengan adjusted turunan as-of; instrument_id permanen + interval ticker + delisting return unknown ≠ nol; pemeriksaan survivorship universe historis per tanggal uji.
- **Adapt P0** — dataset version hash kanonis di SQLite/file lokal (Parquet/DuckDB tetap FE-48 Defer P1); taksonomi quality gate blocking vs warning disesuaikan IDX; oracle simulator independen + synthetic universe + mutation/A-B regression untuk Technical PASS; Research Integrity Report (label sintetis, degradasi OOS, jumlah trial, selection bias) P0/P1.
- **Adapt P1** idempotent job lease/fencing. **Defer P1/P2** deflated Sharpe penuh, purged-embargoed ML CV, optimizer, rekonsiliasi sumber kedua. **Reject** impor stack FastAPI/PostgreSQL/Redis/Next/Docker dan memperlakukan data sintetis/klaim test sebagai bukti edge.

**Alasan bangun sendiri.** Lisensi tidak jelas; stack bertabrakan Rust+Tauri/SQLite; orientasi NYSE harian vs perekaman interval IDX + ARA/ARB/fraksi/lot/pajak/suspensi/lifecycle sinyal/ABSTAIN/Event Gate/Risk Guard; belum membuktikan data nyata berlisensi. Ambil kontrak dan pola verifikasinya, bukan codebase-nya.


## 5. NautilusTrader — simulation engine dan event processing

Sumber: https://github.com/nautechsystems/nautilus_trader · https://nautilustrader.io/docs/latest/concepts/backtesting/execution-flow/ · https://nautilustrader.io/docs/latest/concepts/behavioral_models/ · https://nautilustrader.io/docs/latest/concepts/dst/

**Kemampuan (fakta dokumentasi).** Core sama untuk backtest, sandbox (data real-time + eksekusi virtual), live; multi-venue/instrumen/strategy dari quote/trade tick, bar, order book, custom data resolusi nanosecond, katalog Parquet. Loop tiga fase per data point: matching order lama → callback strategy → settling command baru berulang sampai kosong (order kaskade settle di timestamp sama). Model pluggable Fill/Fee/Margin/Latency + simulation modules, custom via trait Rust atau Python. Fill L1/L2/L3 dengan `prob_fill_on_limit` (default 1.0), `prob_slippage` (default 0.0), `random_seed`, `liquidity_consumption`. Latency hanya leg inbound. TradeId deterministik. Domain order lengkap (10 tipe, TIF, contingency OCO/OUO/OTO). Klaim vendor: determinisme penuh, 50.000+ test termasuk DST — dengan batasan diakui sendiri (seed/binary/config/platform sama; state RNG Python harus direset manual; live tidak selalu tereproduksi simulasi).

**Implementasi.** Rust-native core, Python control plane via PyO3 v2; murni Rust bisa; crates resmi di crates.io sehingga reuse library jalur resmi. Lisensi **LGPL-3.0-only**. Repo sejak 2018, ±32 ribu bintang, 147 rilis — tetapi split kritis: v2 masih **release candidate** (`--pre`, tidak direkomendasikan production), stable PyPI v1 API berbeda, API dapat breaking, MSRV mengikuti Rust stable terbaru. Integrasi: crypto, Interactive Brokers, Databento/Tardis/CoinAPI, betting/prediction — **tidak ada adapter IDX/sekuritas Indonesia**; IDX masuk sebagai data custom sendiri. Kompleksitas >20 crates, single-node, tanpa UI.

**Cakupan.** Nama Nautilus tidak muncul di matriks/PRD. Kebutuhannya tercakup sebagian: FE-10, FE-32, FE-33, FE-38, FE-47, FE-48 Defer, PE-10 Defer, PE-22/PE-23, PE-32, PE-35, PE-54; PRD FR-SAKSI-01–07 + kontrak Bab 7.3.1 yang rinci, FR-RISK-09, FR-DATA-08 P1. Celah: PRD menetapkan *apa* yang dihitung SAKSI, belum *mesin event-nya* — urutan fase intra-timestamp, ts_event vs ts_init, seeding, konsumsi likuiditas, pluggable berversi atau logika tetap.

**Celah dan keputusan.**
- **Adopt P0** — urutan event deterministik eksplisit per timestamp + tie-break tertulis; dual timestamp ts_event/ts_init di ledger; fee model eksplisit wajib termasuk nol yang dinyatakan; seed tercatat + golden-output replay test.
- **Adapt P0** — Fill/Fee/Latency sebagai trait Rust berversi dibangun ulang semantik IDX (default fill Nautilus terlalu optimistis vs prinsip konservatif SAKSI); SimulatedExchange disederhanakan satu venue IDX long-only satu model limit order. **Adapt P1** sandbox forward simulation, katalog Parquet.
- **Reject scope P0** — Python control plane inti, Redis/PostgreSQL, adapter crypto/betting, order/contingency di luar kontrak, tuntutan L2/L3/nanosecond IDX.
- **Defer P1–P2** — reuse crates sebagai dependency, queue-position/liquidity modeling, DST, adapter IB/Databento.

**Alasan bangun sendiri vs reuse.** SAKSI adjudikator sinyal, bukan strategy execution engine — ABSTAIN counterfactual, ledger, master rules, expectancy-R/MFE/MAE tetap dibangun; bagian yang bisa direuse justru tersempit di P0. Semantik IDX tidak native; mengonfigurasi engine generik agar tidak optimistis berisiko lebih sulit diaudit daripada simulator kecil persis kontrak. v2 RC + API breaking + MSRV bergerak mengunci arsitektur sebelum bukti pertama; LGPL menambah kewajiban distribusi. Reuse layak diuji P1 terisolasi sebagai worker terpisah dengan gerbang golden cases Bab 7.3.1 (gap SL, TP/SL satu candle, suspensi, corporate action, unfilled, overlap portofolio) identik tanpa fork, setelah v2 stable. Gagal spike → adopsi pola, bukan kode.

## 6. QuantConnect LEAN — modularitas dan extensibility

Sumber: https://github.com/QuantConnect/Lean · https://www.quantconnect.com/docs/v1/algorithm-framework/overview · https://www.quantconnect.com/docs/v2/lean-engine/contributions/brokerages/laying-the-foundation

**Kemampuan (fakta).** Engine event-driven modular pluggable dua lapis: handler engine via config (setup/result/data-feed/data-queue/real-time/transaction; backtest vs live ditukar tanpa ubah algoritma) dan Algorithm Framework lima model (Universe Selection → Alpha/Insight → Portfolio Construction → Execution → Risk Management). Datafeed terpisah dari brokerage; custom data didukung. Brokerage plugin repo terpisah: factory + BrokerageModel (tipe order, amend, reality models fee/fill/slippage). Registrasi via Composer dynamic loading in-process. Klaim sumber: kode sama research/backtest/optimasi/live. Inferensi: plugin in-process terpercaya, bukan sandbox isolasi.

**Implementasi.** Core C# (.NET 10), algoritma C# atau Python, lisensi **Apache-2.0**, repo sejak 2014, ±13.545 commit, ±23 ribu bintang, aktif — matang. Apache hanya kode engine: LEAN CLI resmi mensyaratkan paid tier, data lokal dilisensi/diunduh sendiri. Unknown: dukungan resmi IDX tidak ditemukan; adapter + semantik lot/fraksi/suspensi/corporate action IDX tetap bangun sendiri. Skala platform multi-aset jauh di atas bukti pertama.

**Cakupan.** QuantConnect tidak disebut matriks; "Lean" di PE-10 (Defer P2) nama namespace PEARL, bukan bukti tentang LEAN. Konsep tercakup: FE-03 Adopt, PE-54→FR-BOT-17 P1, PE-25 Defer, FR-DATA-01/02/04, FR-RESEARCH-01, FR-SAKSI-01–08, FR-DATA-08. Belum eksplisit: modular/plugin/handler/composer, pisah datafeed vs brokerage (FR-BOT-17 mencampur quote/bars dan orders), pipeline lima model, reality-model profil provider.

**Celah dan keputusan.**
- **Adopt prinsip P0 desain kontrak** — pisah port datafeed dari port brokerage/eksekusi; satu semantics event-driven replay/SAKSI/live kelak. Mencegah kredensial order bocor ke jalur data/riset.
- **Adapt** — pipeline lima model dipetakan AIGES dengan Risk Guard berhak **veto**, bukan sekadar menyesuaikan target; BrokerageModel/reality models → profil provider berversi (P0 profil biaya); Composer/config → registry trait Rust statis + konfigurasi berversi; custom data → skema ekstensi konteks P1.
- **Defer P1/P2** banyak brokerage/provider, optimizer, live deployment, LEAN sebagai oracle offline. **Reject** LEAN core/fork, dependensi CLI/cloud berbayar, plugin dinamis kode tak tepercaya.

**Alasan bangun sendiri.** Bukan lisensi — Apache mengizinkan. Fit: Rust+Tauri vs C#/.NET; pembeda AIGES tidak bawaan LEAN dan tetap dibangun di atasnya; data/adapter IDX pekerjaan sendiri; operator tunggal + SQLite tidak butuh platform sebesar itu. Nilai LEAN: benchmark desain modularitas, bukan fondasi kode.

## 7. OpenQuant — perbandingan konsep end-to-end

Sumber: https://github.com/AlexAlexBabarika/openQuant · https://github.com/AlexAlexBabarika/openQuant/blob/main/docs/ROBUSTNESS.md

**Kemampuan (klaim README/dokumentasi, bukan verifikasi eksekusi).** Workspace riset self-hosted: chart OHLCV, indikator/strategi Python sandbox mirip Pine, backtesting, optimization sweep, simulasi portofolio; data Yahoo/Binance/Twelve Data/CSV; riwayat run dengan fingerprint source/parameter/biaya/dataset/engine/seed; workspace preset, draft recovery, command palette; robustness bertahap (biaya terkonfigurasi, stress 2×/3×, chronological holdout, sensitivitas parameter, tiga jendela walk-forward) dengan kesimpulan manusiawi Unreviewed/Revise/Reject/Continue — eksplisit bukan sertifikasi; data-quality preflight terikat identitas input. Nilai referensi: disiplin penyajian bukti.

**Implementasi.** FastAPI/Polars/NumPy, Svelte 5+TypeScript, PostgreSQL, Docker Compose bind lokal, tanpa order nyata (klaim README). Lisensi **Apache-2.0**. Bukti repo: 944 commit, 5 bintang, dibuat Feb 2026, **0 rilis/tag** — pre-release alpha eksplisit, breaking changes, upgrade/rollback belum terjamin. Batasan simulasi diakui sendiri dan material: fill hanya open bar, stop/limit abaikan intrabar; walk-forward parameter tetap; robustness satu simbol 40–10.000 bar; holdout tidak membuktikan tanggal belum dilihat; kalender/adjustment/freshness tidak dinilai; replay tidak mempertahankan versi runtime dan biaya non-default tidak direplay; hash saja tidak menjamin reproduksibilitas; yfinance tidak resmi.

**Cakupan.** Inti konsep sudah tercakup lebih ketat: FE-10, FE-11, FE-32 Adopt P0, FE-33, FE-38, FE-47, PE-08/PE-09/PE-11/PE-32/PE-33, PE-10 Defer; PRD FR-DATA-01–08, FR-RESEARCH-01/03/07, FR-SAKSI-01–08, Bab 7.3.1, FR-RISK-01–06/09; Calibration/Monte Carlo/Strategy Lab P1.

**Celah dan keputusan.**
- **Adopt P0** — disiplin label bukti robustness (unavailable dinyatakan unavailable, biaya nol = tanpa bukti ketahanan, kesimpulan manusia bukan promosi); data-quality preflight terikat identitas input, input berubah = run ditolak.
- **Adapt** — panel robustness standar ke Calibration Lab P1; runs notebook baseline terpin + diff "what changed?" antar-run P1 di atas ledger; content-addressed run snapshot P0/P1 wajib lebih kuat (versi engine/kontrak/model biaya/rujukan data); preset/draft/command palette P1/P2.
- **Reject** — fill open-bar tanpa intrabar, fixed-parameter walk-forward sebagai bukti promosi, script Python bebas sebagai otoritas research, adopsi stack utuh. **Defer P1/P2** sweep luas, portofolio generik, custom scripting, multi-account.

**Alasan bangun sendiri.** Masalah inti berbeda: backtester strategi umum vs hakim forward sinyal hidup bermetadata (ABSTAIN, lockout counterfactual, lifecycle, Event Gate, veto). Mikrostruktur IDX menuntut kontrak sendiri; model open-bar lebih lemah dari PRD. Stack bertabrakan keputusan; kematangan alpha tanpa rilis membuat biaya audit mendekati bangun modul sempit. Panen tiga disiplin bukti: label robustness jujur, preflight terikat identitas, diff antar-run.

## 8. Temuan baru yang mengubah keputusan desain

Hanya temuan berikut yang benar-benar mengubah/menambah keputusan di luar matriks 107 entri dan PRD v0.4. Semuanya kontrak/pola, bukan scope modul baru; memasukkannya ke PRD/architecture memerlukan perintah pengguna terpisah — dokumen ini tidak mengubah keduanya.

1. **Run manifest + trial registry (Qlib, Hindsight, OpenQuant) — Adopt P0.** Mekanisme penyebut multiple testing dan reproduksi identik yang belum ada.
2. **Semantik point-in-time menyeluruh (Hindsight, Qlib PIT) — Adopt P0.** available_at/known_at, data mentah immutable + adjusted as-of, instrument_id permanen, survivorship per tanggal uji.
3. **Mesin event SAKSI eksplisit (Nautilus) — Adopt P0.** Urutan fase intra-timestamp, dual timestamp, seed, golden replay; model fill/fee/latency trait berversi semantik IDX.
4. **Fit-scope + embargo terikat horizon (Qlib) — Adapt P0** dan **turnover/cost-drag/excess (Qlib) — Adapt P0-D.**
5. **Pisah port datafeed vs brokerage (LEAN) — Adopt prinsip P0**; profil reality/cost provider berversi (LEAN/Nautilus) — Adapt.
6. **Registry kapabilitas + contract test provider data dan metadata lisensi/retensi dataset (OpenBB) — Adopt/Adapt P0 desain.**
7. **Oracle/mutation/A-B regression simulator (Hindsight) — Adapt P0 Technical PASS**; label bukti robustness + preflight terikat identitas (OpenQuant) — Adopt P0.
8. **Keputusan negatif yang mengunci:** tidak ada fondasi kode eksternal P0; reuse library hanya spike Nautilus P1 bergolden-case; OpenBB maksimal sidecar makro P1; Qlib/LEAN/OpenQuant/Hindsight referensi kontrak/pola, bukan dependency.

Yang **tidak** berubah: urutan P0-A data IDX → P0-B research baseline → P0-C SAKSI → P0-D statistik; Rust+Tauri preferred, modular monolith 6 crate, SQLite P0, Bot Manager P1, broker execution luar P0; ambang Statistical PASS dan master rules tetap keputusan pengguna yang belum ditetapkan.

## 9. Rekomendasi penutup

Berhenti memperluas riset referensi. Enam proyek ini menutup pertanyaan build-versus-reuse untuk P0: **bangun sendiri yang sempit, panen kontraknya, tunda reuse sampai ada bukti.** Tantangan berikutnya bukan inspirasi tambahan, melainkan membuktikan metodologi pada data IDX: sumber data dan integritasnya (P0-A), baseline pattern terukur (P0-B), SAKSI dengan kontrak Bab 7.3.1 plus manifest/point-in-time/event-order di atas (P0-C), dan evaluasi statistik dengan trial registry (P0-D). Referensi baru hanya dibuka bila P0 menemui celah spesifik yang tidak terjawab dokumen ini, matriks, dan PRD.
