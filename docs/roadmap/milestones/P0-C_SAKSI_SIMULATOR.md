# Milestone P0-C — SAKSI Simulator

**Status Dokumen:** `BASELINE`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 7.3, 7.3.1, 7.4, 8, 11, 11.1, 13, 15) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 8, 12, 16, 17) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-C`
- **Name:** SAKSI Shadow Simulator & Evidence Reconstruction
- **Phase:** `P0-C`
- **Status:** `IN PROGRESS` *(Vertical Slice #3 eksploratif di atas data sampel BEI; Technical PASS penuh tetap menunggu gerbang P0-A/P0-B)*
- **Dependencies:** `M-P0-A` (P0-A PASS), `M-P0-B` (P0-B PASS)
- **Related PRD requirements:** `FR-SAKSI-01`, `FR-SAKSI-02`, `FR-SAKSI-03`, `FR-SAKSI-04`, `FR-SAKSI-05`, `FR-SAKSI-06`, `FR-SAKSI-07`, `NFR-05`, serta verifikasi portofolio `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-EVENT-03`

---

## 2. Goal

Membuktikan bahwa setiap `Research Signal` dan counterfactual yang memenuhi syarat dapat dievaluasi secara simulasi dengan aturan yang deterministik, konservatif, berversi, dan transparan di SAKSI—menghasilkan **Technical PASS** dan **Simulation Assumption Validity** yang terpisah serta Evidence Ledger yang dapat direkonstruksi independen.

---

## 3. MVP Definition

- Order lifecycle simulasi P0 (satu model order hipotetis: limit aktif sejak `timestamp_sinyal + latency` sampai expiry; `PRD Bab 7.3.1 poin 1–2`).
- **Portfolio Risk Control Tingkat 2 (minimum P0-C)** (`PRD Bab 7.3.1 poin 12`): overlap posisi simultan, alokasi modal (terpisah dari margin utilization dan maximum loss), exposure agregat, korelasi, floating + realized PnL, urutan keputusan deterministik, dan circuit breaker soft/hard stop harian, memakai **shared versioned `MarketProfile` yang efektif pada tanggal historis**.
- **Pemisahan simulasi vs kenyataan eksekusi:**
  - `TP/SL dalam satu candle → SL terlebih dahulu` adalah **kebijakan konservatif deterministik**, bukan bukti urutan intra-candle nyata (ditandai ambigu).
  - **Suspensi membekukan posisi** dengan **mempertahankan exposure**, mencatat harga terakhir sebagai **`stale_mark`** (tidak likuid), dan **membedakan ketidakmampuan menjual dari perubahan nilai ekonomi posisi**.
- **Pre-Signal Observation Snapshot** yang mencatat kondisi aktual saat keputusan dibuat (bid/ask & spread, timestamp sumber & terima, harga terakhir & candle tersedia, kondisi instrumen/sesi, data freshness, versi engine & input); bila data pra-sinyal dari recorder belum tersedia, wajib ditandai sebagai **keterbatasan evidence**, bukan direkonstruksi/dikarang setelah kejadian.
- **Pemisahan kohor hasil SAKSI** (tidak boleh dicampur saat menghitung statistik): (1) kandidat lolos Risk Screening & Event Gate (Primary), (2) kandidat ditolak Risk (`CounterfactualRiskRejected`), (3) kandidat terkena Event Lockout (`CounterfactualEventLockout`), (4) sinyal tidak pernah terisi (`UnfilledExpired`), dan (5) sinyal mencapai TP, SL, `AmbiguousConservativeSlFirst`, timeout, atau `FrozenSuspendedStaleMark`.
- Evaluasi counterfactual untuk setiap `SIGNAL_CANDIDATE` yang ditolak Risk (`REJECT`/`HALT`) atau Event (`LOCKOUT`), dilaporkan terpisah dari sinyal yang lolos (`ALLOW`/`REDUCE`) serta frekuensi `ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA`.
- Append-only **Evidence Ledger**, **deterministic golden replay**, dan **simulation manifest** (versi engine, versi simulator, versi model biaya, versi data, parameter asumsi).

---

## 4. Scope

- Implementasi modul `saksi-stats` bagian simulasi, accounting portofolio minimum, dan append-only Evidence Ledger (`crates/saksi-stats` + `crates/storage`).
- Penerapan penuh kontrak simulator `PRD Bab 7.3.1 poin 1–13` untuk saham IDX long-only (exit dasar tunggal: TP/SL/timeout).
- Pembuatan **Simulation Assumption Validity Report** yang mendokumentasikan seluruh asumsi fill, latency, biaya, resolusi data, gap, suspensi, corporate action, dan uji sensitivitasnya.
- Perhitungan laporan metrik per 6 dimensi: versi engine, pattern, regime, sesi, kelas event, dan market condition (`FR-SAKSI-03`).

---

## 5. Allowed

- **Golden replay** untuk membuktikan konsistensi deterministik implementasi terhadap input yang sama.
- **Oracle comparison** (perbandingan hitungan manual/independen terhadap output simulator pada kasus uji referensi).
- **Mutation tests** (injeksi bug/perubahan aturan untuk memastikan test suite mendeteksi cacat accounting, biaya, atau bias).
- **Fill model sensitivity tests** (menguji seberapa sensitif hasil terhadap variasi asumsi fill, latency, slippage, dan resolusi ambiguitas TP/SL).
- **Simulation assumption validation** terpisah dari pengujian fungsional teknis.

---

## 6. Prohibited

- **Dilarang menganggap volume bar OHLCV membuktikan posisi antrean atau eksekusi nyata** di pasar (aturan fill OHLCV harus dinyatakan sebagai model asumsi konservatif dengan keterbatasan terukur, bukan fakta antrean).
- **Dilarang memilih hasil candle paling menguntungkan** (TP-dulu atau asumsi jalur intra-candle open→high→low→close) ketika urutan TP/SL di dalam candle tidak diketahui (`PRD Bab 7.3.1 poin 3`).
- **Dilarang mengklaim simulator merepresentasikan eksekusi broker secara sempurna** atau menjadikan hasil simulasi sebagai bukti edge live.
- **Dilarang menyamakan Technical PASS dengan Simulation Assumption Validity**, atau menyamakan keduanya dengan Statistical PASS.
- **Dilarang menggabungkan counterfactual (`ABSTAIN_WITH_CANDIDATE`/lockout) ke dalam expectancy sinyal eksekutabel**, atau memaksa `ABSTAIN_NO_SETUP` masuk simulasi trade.
- **Dilarang mengasumsikan biaya nol** tanpa bukti ketentuan sekuritas, atau menulis ulang hasil versi simulator lama ketika kontrak berubah.

---

## 7. Dependencies

- `M-P0-A` (`PASS`) dan `M-P0-B` (`PASS`).
- Keputusan terbuka (`OPEN DECISION`) atas model asumsi fill konservatif pada resolusi data yang tersedia (`PRD Bab 15 #16`) serta batas regulasi resmi IDX (fraksi harga, ARA/ARB, pajak/komisi — `PRD Bab 9`).

---

## 8. Entry Criteria

- `M-P0-A` dan `M-P0-B` berstatus `PASS`.
- Kontrak asumsi fill, latency, dan model biaya IDX untuk versi simulator P0-C terdokumentasi dan diberi nomor versi eksplisit.
- Dataset tervalidasi dan output sinyal P0-B tersedia untuk pengujian simulasi.

---

## 9. Deliverables

1. Modul simulator SAKSI P0 (single-signal + minimum portfolio simulation) beserta **simulation manifest** berversi.
2. Append-only **Evidence Ledger** dengan keterhubungan penuh `signal_id` tanpa record yatim (`FR-SAKSI-06`, `FR-SAKSI-07`).
3. Suite pengujian: golden replay, oracle comparison (kasus gap melewati SL, TP/SL satu candle, suspensi, corporate action, unfilled/expired, overlap portofolio & soft/hard stop), mutation tests, dan fill/cost sensitivity tests.
4. Laporan **Technical PASS** (`PRD Bab 11.1`) dan laporan terpisah **Simulation Assumption Validity**.

---

## 10. Validation and Tests

- **Oracle & kasus ekstrem (`PRD Bab 11.1 #4–#5`):**
  - Gap melewati SL → `actual_simulated_risk > planned_risk` tercatat apa adanya.
  - TP & SL di candle yang sama → dicatat `ambigu-konservatif` (SL-dulu) dan ditandai ambigu.
  - Suspensi → posisi membeku tanpa fill/TP/SL/timeout; keluar mengikuti aturan gap saat buka kembali.
  - Corporate action → tidak menghasilkan lonjakan return semu.
  - Unfilled/expired → tercatat terpisah dari win/loss.
  - Portofolio overlap → batas alokasi, exposure, floating+realized PnL, urutan deterministik, dan soft/hard stop harian bekerja dengan nol pelanggaran master rules.
- **Golden replay & rekonstruksi independen (`PRD Bab 7.3.1 poin 13`, `Bab 11.1 #7`):** pihak ketiga/script independen yang hanya membaca Evidence Ledger + rekaman harga memperoleh hasil identik 100%.
- **Integritas ledger (`FR-SAKSI-07`):** nol sinyal selesai tanpa hasil/status ambigu dan nol hasil tanpa `signal_id`.
- **Sensitivity & mutation tests:** perubahan asumsi biaya/latency/fill mengubah output secara terprediksi; uji sensitivitas melaporkan rentang dampak asumsi tanpa menyembunyikan proporsi ambigu dan unfilled.

---

## 11. Evidence Required

- Simulation manifest lengkap (hash data, versi engine, versi simulator, versi cost model, parameter asumsi).
- Hasil eksekusi seluruh test suite (oracle, golden replay, mutation, portfolio constraint, ledger integrity).
- Laporan **Simulation Assumption Validity** yang memetakan setiap asumsi simulator, keterbatasan resolusi data, dan hasil sensitivity sweep (termasuk proporsi `ambigu` dan `unfilled`).

---

## 12. Exit Criteria

1. Seluruh kriteria **Technical PASS** (`PRD Bab 11.1 #1–#8`) terpenuhi dengan bukti terverifikasi.
2. Laporan **Simulation Assumption Validity** disusun dan direview secara terpisah dari Technical PASS, tanpa menyembunyikan asumsi optimis atau ambiguitas.
3. Rekonstruksi independen dari Evidence Ledger cocok 100% dan nol pelanggaran master rules maupun lockout pada uji teknis.

---

## 13. Failure Conditions

- **BLOCKED:** P0-A/P0-B belum PASS atau model asumsi fill/biaya berversi belum disepakati.
- **FAIL:** Selisih pada rekonstruksi independen / golden replay; record yatim di ledger; asumsi TP-dulu dipakai sebagai expectancy utama; biaya diabaikan; gap dibatasi seolah keluar persis di SL; atau pelanggaran master rules pada simulasi portofolio.
- **INCONCLUSIVE:** Proporsi hasil ambigu/unfilled terlalu dominan sehingga kualitas simulasi tidak dapat dinilai pada resolusi data yang tersedia (membutuhkan evaluasi ulang resolusi data atau model asumsi).

---

## 14. Deferred Work

- Evaluasi statistik out-of-sample & `Statistical PASS` (`M-P0-D`).
- Varian exit partial TP & trailing (`FR-RISK-07` — P1) serta varian entry model selain limit hipotetis (`PRD Bab 15 #14`).
- Calibration Lab (`FR-SAKSI-09`), Monte Carlo stress (`FR-SAKSI-13`), Strategy Lab (`FR-SAKSI-14`), dan Drift Monitor (`FR-SAKSI-15` — P1).
- Portfolio Risk Aggregator lintas akun/provider (`P1`/`P2`).

---

## 15. Definition of Done

- [ ] `M-P0-A` dan `M-P0-B` berstatus `PASS`.
- [ ] Simulator SAKSI P0 dan portfolio accounting minimum berjalan deterministik dengan simulation manifest berversi.
- [ ] Evidence Ledger append-only memiliki nol record yatim dan lolos rekonstruksi independen 100%.
- [ ] Golden replay, oracle tests (gap, TP/SL ambigu, suspensi, corporate action, unfilled, soft/hard stop), mutation tests, dan fill/cost sensitivity tests lulus dengan bukti tersimpan.
- [ ] Laporan **Technical PASS** dan **Simulation Assumption Validity** diterbitkan terpisah tanpa klaim edge atau `Statistical PASS`.
