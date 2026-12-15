# Milestone P1 — Expansion

**Status Dokumen:** `BASELINE`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 5, 7.1–7.6, 8, 11.3, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 5, 9, 10, 12, 13, `ADR-006`, `ADR-011`, `ADR-014`–`ADR-016`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P1`
- **Name:** Multi-Asset & Operational Capability Expansion (Forex, Bot Manager, Calibration Lab, Risk Controls)
- **Phase:** `P1`
- **Status:** `NOT STARTED` *(deferred menunggu gerbang P0)*
- **Dependencies:** `M-P0-D` (`Statistical PASS` pada fondasi IDX, atau keputusan eksplisit pengguna atas ruang lingkup pembukaan P1)
- **Related PRD requirements:** `FR-DATA-03`, `FR-DATA-07`, `FR-DATA-08`, `FR-RESEARCH-02`, `FR-RESEARCH-03`, `FR-RESEARCH-08`, `FR-RESEARCH-11`–`FR-RESEARCH-15`, `FR-RESEARCH-17`, `FR-SAKSI-09`–`FR-SAKSI-15`, `FR-RISK-07`, `FR-RISK-08`, `FR-RISK-10`–`FR-RISK-14`, `FR-EVENT-04`, `FR-EVENT-06`, `FR-EVENT-08`, `FR-BOT-01`–`FR-BOT-17`, `NFR-03`, `NFR-06`

---

## 2. Goal

Memperluas kapabilitas AIGES secara terkendali setelah fondasi P0 terbukti: menambahkan model pasar **Forex** yang terpisah dan dievaluasi sendiri di SAKSI, memperluas fitur riset/operasional (Bot Manager, Calibration Lab, Strategy Lab, Drift Monitor, hipotesis sentimen teruji SAKSI, Kalender Ekonomi global), serta membuktikan seluruh kontrol keselamatan pra-eksekusi (`token`, `kill switch`, `reconciliation`, `dry-run anti-bypass`) sebelum memasuki P2.

---

## 3. MVP Definition & Urutan Internal 5 Gelombang (`P1.1` → `P1.5`)

P1 **tidak dikerjakan sekaligus**; implementasi diurutkan dalam lima gelombang internal berurutan:

1. **`P1.1` — Forex Market Model & Adapter:** sesi London/New York/overlap/rollover, perbedaan provider contract (bid/ask, spread, komisi, swap, contract test `FR-BOT-17`), Kalender Ekonomi global (`FR-EVENT-08`), dan evaluasi SAKSI Forex terpisah.
2. **`P1.2` — Research Expansion & Full Signal Lifecycle:** `CandidateLifecycle` terpisah (`WATCHLIST → CANDIDATE → CONFIRMED → ARMED → ACTIVE → WEAKENED → INVALIDATED/EXPIRED/CLOSED`, tidak dicampur dengan 3 enum keputusan), *staged profit securing* (`FR-RISK-07`), **Signal Quality Registry** per `(strategi × timeframe × instrumen × regime)` (dilarang memberi rating bila sampel belum cukup), **Market Opportunity Ranking** (prioritas perhatian, bukan auto-transaksi), Profile Registry (`FR-RESEARCH-03`), hipotesis sentimen teruji SAKSI (`FR-RESEARCH-15`), dan multi-engine opinion blending berbobot OOS (`FR-RESEARCH-11`).
3. **`P1.3` — Calibration, Strategy Evaluation & Drift:** Calibration Lab (`FR-SAKSI-09`), Strategy Lab (`FR-SAKSI-14`), Signal Quality Registry validation, Monte Carlo stress (`FR-SAKSI-13`), Offline Replay Lab (`FR-DATA-08`), dan Drift Monitor + karantina otomatis (`FR-SAKSI-15`).
4. **`P1.4` — Bot Manager, Event-Driven Orchestration & Master/Beginner UI:** Bot Manager (`Leader`, `Research`, `Worker` non-live `FR-BOT-01`–`09`), **Event-Driven Research Worker** dengan scheduler dan batas frekuensi komputasi, kontrak antarbot berhash/expiry, dan Control Center UI dalam **Master Mode vs Beginner Guided Mode** di atas satu Research Engine (`FR-BOT-11`–`12`, tanpa jalur order langsung).
5. **`P1.5` — Dry-Run Safety & Anti-Bypass Proof:** token single-use (`FR-RISK-10`), kill switch (`FR-RISK-11`), emergency exit envelope (`FR-RISK-12`), reconciliation mismatch block (`FR-RISK-14`), startup fail-closed (`FR-BOT-09`), dan dry-run anti-bypass (`FR-BOT-10`).

---

## 4. Scope

- Perluasan data & replay: bar multi-interval teragregasi (`FR-DATA-03`), append-only operational journal/state (`FR-DATA-07`), dan offline replay lab (`FR-DATA-08`).
- Perluasan riset: hipotesis sentimen/reaksi berita (`FR-RESEARCH-15`, wajib lolos uji OOS SAKSI sebelum aktif), Top Mover Forex/logam sebagai konteks (`FR-RESEARCH-17`), penggabungan multi-engine berbobot OOS (`FR-RESEARCH-11`), dan varian exit partial TP/trailing (`FR-RISK-07`).
- Perluasan infrastruktur hanya bila kebutuhan nyata terbukti: provider adapter dengan contract test (`FR-BOT-17`), Control Center UI & alert operator (`FR-BOT-11`–`12`, tunduk pada keputusan `design.md` & `ADR-012`), serta evaluasi adopsi DuckDB hanya bila volume data/query membuktikannya (`ADR-006`).

---

## 5. Allowed

- Membangun model pasar Forex dengan riset, biaya, sesi, dan pembuktian SAKSI terpisah dari IDX.
- Menguji hipotesis baru (sentimen berita, partial TP/trailing, entry model varian, keluarga engine tambahan) melalui SAKSI + trial registry + kontrol multiple testing.
- Membangun Bot Manager, Calibration Lab, Drift Monitor, dan suite uji dry-run kontrol keselamatan pra-eksekusi.
- Mengukur kebutuhan nyata sebelum mengadopsi DuckDB, Parquet archive, atau subprocess plugin isolation.

---

## 6. Prohibited

- **Dilarang menganggap metodologi/pattern IDX otomatis berlaku di Forex atau aset lain** tanpa validasi SAKSI terpisah (`PRD Bab 13 #6`).
- **Dilarang memperluas provider, worker, atau database analitik tanpa kebutuhan terukur** (`RULES.md` anti-overengineering).
- **Dilarang mengaktifkan eksekusi otomatis / live order** sebelum seluruh risk control, contract test, dan gerbang P2 terpenuhi.
- **Dilarang mengaktifkan fitur sentimen/reaksi berita atau engine tambahan ke sinyal aktif** sebelum terbukti menambah edge OOS di SAKSI (`FR-RESEARCH-13`, `FR-RESEARCH-15`).
- **Dilarang memberi Bot Research, Bot Leader, UI, atau alert otoritas mengirim order** atau melonggarkan master rules (`NFR-06`, `RULES.md` Bab 5).
- **Dilarang membuka scope Crypto** tanpa keputusan eksplisit pengguna yang mengubah `PRD.md` Bab 5.

---

## 7. Dependencies

- `M-P0-D` lulus (`Statistical PASS`) dan kontrak promosi `PRD Bab 11.3` dilengkapi angkanya oleh pengguna.
- Penutupan `OPEN DECISION` relevan P1:
  - Provider Forex + contract test akun demo (`PRD Bab 14 Defer Gerbang C`).
  - Ruang koordinasi Bot Leader terhadap Risk Guard (`PRD Bab 14 #2`) dan apakah Explore Worker menjadi peran resmi P1 (`PRD Bab 15 #10`).
  - Pemetaan final lifecycle `QUALIFIED`/`CANCELLED` (`PRD Bab 15 #9`) dan ambang `Strategy Health Monitor` (`PRD Bab 15 #12`).
  - Keputusan final frontend framework & topologi desktop vs mobile (`ADR-012`, `design.md` Bab 11).

---

## 8. Entry Criteria

- Fondasi P0 (`P0-A` s.d. `P0-D`) lulus sesuai gerbang bukti, dengan catatan promosi tercatat di Evidence Ledger.
- Daftar provider Forex dan sumber Kalender Ekonomi global dipilih untuk diuji kontraknya.
- Keputusan terbuka P1 yang menyangkut batas otoritas bot dan kontrak promosi disetujui pengguna.

---

## 9. Deliverables

1. Model pasar Forex + provider adapter teruji contract test (`FR-BOT-17`) + Kalender Ekonomi global (`FR-EVENT-08`) + laporan evaluasi SAKSI Forex terpisah.
2. Bot Manager (`Leader`, `Research`, `Trading/Worker` mode non-live), kontrak antarbot berversi/berhash, dan Control Center / alert tanpa jalur order langsung.
3. Calibration Lab, Strategy Lab, Profile Registry bervalidasi, Drift Monitor (karantina otomatis), dan Monte Carlo stress analysis.
4. Laporan **Dry-Run Anti-Bypass & Risk Control Proof** (`FR-RISK-10`–`14`, `FR-BOT-10`, `FR-SAKSI-12`) + laporan uji OOS hipotesis sentimen/varian exit bila diuji.

---

## 10. Validation and Tests

- **Contract test provider (`FR-BOT-17`):** lulus/gagal tercatat per provider sebelum dipakai.
- **Dry-run anti-bypass (`FR-BOT-10`, `NFR-06`):** uji injeksi percobaan order melewati Risk Guard, pemakaian ulang/expiry token (`FR-RISK-10`), aktivasi kill switch (`FR-RISK-11`), emergency exit di luar envelope (`FR-RISK-12`), dan reconciliation mismatch (`FR-RISK-14`).
- **Uji skenario pipeline lengkap (`FR-SAKSI-12`):** penolakan Risk, expiry, replay (`FR-DATA-08`), crash recovery, startup fail-closed (`FR-BOT-09`), dan `HOLD`/`ABSTAIN`.
- **Uji isolasi hipotesis:** perubahan di Strategy Lab tidak mengubah profile aktif; hipotesis sentimen/engine baru tanpa tambahan edge OOS ditolak aktif; injeksi drift memicu karantina dengan alokasi nol (`FR-SAKSI-15`, `FR-RISK-13`).

---

## 11. Evidence Required

- Laporan contract test per provider dan laporan evaluasi SAKSI Forex terpisah (beserta model biaya spread/swap).
- Bukti eksekusi suite dry-run anti-bypass, token expiry/replay, kill switch, reconciliation mismatch, dan crash recovery.
- Bukti audit izin komponen riset & UI (`NFR-06`, `FR-BOT-11`) serta laporan uji OOS untuk setiap hipotesis varian yang diajukan.

---

## 12. Exit Criteria

1. Seluruh kontrol keselamatan pra-eksekusi (token, kill switch, emergency exit envelope, reconciliation, startup fail-closed, dry-run anti-bypass) lulus tanpa celah.
2. Ekspansi aset/fitur yang diaktifkan (Forex, Bot Manager, Calibration Lab, Drift Monitor, hipotesis teruji) lulus kriteria verifikasi `PRD Bab 11` kelompok P1 dan tidak melanggar pemisahan riset vs eksekusi.
3. Tidak ada fitur/engine aktif yang melewati gerbang promosi `PRD Bab 11.3`.

---

## 13. Failure Conditions

- **BLOCKED:** Gerbang P0 belum lulus, kontrak promosi belum punya angka final, atau provider Forex gagal contract test.
- **FAIL:** Ditemukan jalur order yang melewati Risk Guard; token kedaluwarsa/duplikat diterima; kill switch gagal mencabut token; komponen riset/UI memiliki kredensial/jalur order; atau hipotesis tanpa tambahan edge OOS diaktifkan ke sinyal.
- **INCONCLUSIVE:** Hasil uji Forex atau hipotesis tambahan belum memenuhi sampel minimum untuk kesimpulan statistik.

---

## 14. Deferred Work

- Broker/sekuritas live execution adapter, pengiriman `Execution Order` nyata, demo → canary → live deployment (`M-P2`).
- Adapter MT5 opsional (`FR-BOT-18` — P2), backend lokal terpisah (`FR-BOT-19` — P2), jalur observasi AI/MCP (`FR-BOT-20` — P2), dan pembatasan listener lokal (`NFR-08` — P2).
- Crypto (`Deferred Capability` di luar scope saat ini).

---

## 15. Definition of Done

- [ ] Gerbang P0 (`M-P0-A` s.d. `M-P0-D`) lulus dan kontrak promosi `PRD Bab 11.3` disahkan pengguna.
- [ ] Model pasar Forex, Kalender global, dan evaluasi SAKSI Forex terpisah selesai dengan contract test provider tercatat.
- [ ] Bot Manager, lifecycle sinyal penuh, Profile Registry, Calibration/Strategy Lab, dan Drift Monitor lolos uji skenario lengkap.
- [ ] Dry-run anti-bypass, token single-use, kill switch, emergency exit envelope, dan reconciliation mismatch lulus 100% dengan bukti tersimpan.
- [ ] Pemisahan izin riset/UI vs eksekusi terverifikasi (`NFR-06`), dan tidak ada eksekusi live yang diaktifkan pada tahap ini.
