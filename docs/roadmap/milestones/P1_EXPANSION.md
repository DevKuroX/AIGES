# Milestone P1 — Expansion

**Status Dokumen:** `BASELINE LOKAL BELUM TER-COMMIT v1.7 — P0 UNIVERSAL FOUNDATION: TIERED EVIDENCE (16 Desember 2026)`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 5, 7.1–7.6, 8, 11.3, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 5, 9, 10, 12, 13, `ADR-006` (`PROPOSED`, scale-triggered), `ADR-020`–`ADR-027`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P1`
- **Name:** Universal Coverage & Operational Deepening
- **Phase:** `P1`
- **Status:** `NOT STARTED` *(menunggu gerbang P0 dan prioritas kesiapan adapter; bukan batas cakupan)*
- **Dependencies:** `M-P0-D` (`Statistical PASS` pada fondasi universal P0, atau keputusan eksplisit pengguna atas ruang lingkup pembukaan P1)
- **Requirement utama P1:** requirement/sub-tujuan pendalaman P1 pada PRD Bab 7–8; matriks P0 Bab 7.8 tidak diklaim selesai oleh milestone ini.
- **Dependensi P0 (bukan klaim penyelesaian P1):** gerbang P0 dan evidence requirement utama P0-A s.d. P0-D; pendalaman atas requirement P0 wajib mempunyai sub-tujuan P1 tersendiri.

---

## 2. Goal

Memperdalam cakupan adapter forex, bursa saham global, dan crypto serta operasional AIGES setelah exit operasional tiga kelas dan exit mendalam/statistik P0 terbukti, berdasarkan kesiapan data/provider dan alasan penelitian. Pendalaman SAKSI/statistik dua kelas non-mendalam P0 terjadi di sini atau fase berikutnya; prioritas gelombang bukan pengabaian pasar lain.


Requirement phase-gated P1 mencakup `NFR-03`, `NFR-06`, `NFR-09`–`NFR-14`, dan `FR-BOT-21` sesuai PRD Bab 8; masing-masing selesai sebelum fitur terkait diaktifkan. Master/Beginner P1.4 memakai satu Research Engine/evidence dan tidak membuka bypass Event/Risk (`ADR-027`).

---

## 3. MVP Definition & Urutan Internal 5 Gelombang (`P1.1` → `P1.5`)

P1 **tidak dikerjakan sekaligus**; implementasi diurutkan dalam lima gelombang internal berurutan:

1. **`P1.1` — Adapter Coverage:** menambah/memperdalam adapter forex, bursa saham global (IDX salah satu contoh), dan crypto; provider contract test dan evaluasi SAKSI per pasar/instrumen.
2. **`P1.2` — Research Expansion & Full Signal Lifecycle:** `CandidateLifecycle` terpisah (`WATCHLIST → CANDIDATE → CONFIRMED → ARMED → ACTIVE → WEAKENED → INVALIDATED/EXPIRED/CLOSED`, tidak dicampur dengan 3 enum keputusan; `QUALIFIED` → `CONFIRMED`, `TRIGGERED` peristiwa transisi ke `ACTIVE`, `CANCELLED` → `CLOSED` dengan `close_reason=CANCELLED`; `CLOSED` dibedakan konteks/evidence simulasi vs posisi nyata — `ADR-025`), *staged profit securing* (`FR-RISK-07`), **Signal Quality Registry** per `(strategi × timeframe × instrumen × regime)` (dilarang memberi rating bila sampel belum cukup), **Market Opportunity Ranking** (prioritas perhatian, bukan auto-transaksi), Profile Registry (`FR-RESEARCH-03`), hipotesis sentimen teruji SAKSI (`FR-RESEARCH-15`), dan multi-engine opinion blending berbobot OOS (`FR-RESEARCH-11`).
3. **`P1.3` — Calibration, Strategy Evaluation & Drift:** Calibration Lab (`FR-SAKSI-09`), Strategy Lab (`FR-SAKSI-14`), Signal Quality Registry validation, Monte Carlo stress (`FR-SAKSI-13`), Offline Replay Lab (`FR-DATA-08`), dan Drift Monitor + karantina otomatis (`FR-SAKSI-15`).
4. **`P1.4` — Manager Automation & UI:** memperdalam otomasi Bot Engine Manager/tim/petugas, scheduler availability-aware, kontrak laporan, Control Center, dan Master/Beginner UI.
5. **`P1.5` — Dry-Run Safety & Anti-Bypass Proof:** token single-use (`FR-RISK-10`), kill switch (`FR-RISK-11`), emergency exit envelope (`FR-RISK-12`), reconciliation mismatch block (`FR-RISK-14`), startup fail-closed (`FR-BOT-09`), dan dry-run anti-bypass (`FR-BOT-10`).

---

## 4. Scope

- Perluasan data & replay: bar multi-interval teragregasi (`FR-DATA-03`), append-only operational journal/state (`FR-DATA-07`), dan offline replay lab (`FR-DATA-08`).
- Pendalaman riset: sentimen/berita teruji, discovery lintas pasar, multi-engine berbobot OOS, dan varian exit.
- Perluasan infrastruktur hanya bila kebutuhan nyata terbukti: provider adapter dengan contract test (`FR-BOT-17`), Control Center UI & alert operator (`FR-BOT-11`–`12`, tunduk pada keputusan `design.md` & `ADR-012`), serta evaluasi adopsi DuckDB hanya bila volume data/query membuktikannya (`ADR-006`).

---

## 5. Allowed

- Membangun/memperdalam adapter pasar/venue dengan riset, biaya, kalender, dan SAKSI terpisah.
- Menguji hipotesis baru (sentimen berita, partial TP/trailing, entry model varian, keluarga engine tambahan) melalui SAKSI + trial registry + kontrol multiple testing.
- Memperdalam otomasi Manager/tim, Calibration Lab, Drift Monitor, dan dry-run safety.
- Mengukur kebutuhan nyata sebelum mengadopsi DuckDB, Parquet archive, atau subprocess plugin isolation.

---

## 6. Prohibited

- **Dilarang menganggap metodologi satu pasar/instrumen otomatis berlaku di pasar lain** tanpa validasi SAKSI terpisah.
- **Dilarang memperluas provider, worker, atau database analitik tanpa kebutuhan terukur** (`RULES.md` anti-overengineering).
- **Dilarang mengaktifkan eksekusi otomatis / live order** sebelum seluruh risk control, contract test, dan gerbang P2 terpenuhi.
- **Dilarang mengaktifkan fitur sentimen/reaksi berita atau engine tambahan ke sinyal aktif** sebelum terbukti menambah edge OOS di SAKSI (`FR-RESEARCH-13`, `FR-RESEARCH-15`).
- **Dilarang memberi Bot Research, Bot Leader, UI, atau alert otoritas mengirim order** atau melonggarkan master rules (`NFR-06`, `RULES.md` Bab 5).
- **Dilarang mengklaim adapter crypto/saham/forex siap/PASS** sebelum data/provider dan kontraknya dibuktikan; cakupan universal tidak sama dengan kesiapan implementasi.

---

## 7. Dependencies

- `M-P0-D` lulus (`Statistical PASS`) dan kontrak promosi `PRD Bab 11.3` dilengkapi angkanya oleh pengguna.
- Penutupan `OPEN DECISION` relevan P1:
  - Prioritas provider/adapter per pasar + contract test.
  - Kebijakan penjadwalan/sumber daya Manager dan bentuk proses petugas spesialis.
  - Ambang `Strategy Health Monitor` (`PRD Bab 15 #11`).
  - Keputusan final frontend framework & topologi desktop vs mobile (`ADR-012`, `design.md` Bab 11).

---

## 8. Entry Criteria

- Fondasi P0 (`P0-A` s.d. `P0-D`) lulus sesuai gerbang bukti, dengan catatan promosi tercatat di Evidence Ledger.
- Daftar prioritas provider/adapter per pasar dan sumber kalender dipilih untuk contract test.
- Keputusan terbuka P1 yang menyangkut batas otoritas bot dan kontrak promosi disetujui pengguna.

---

## 9. Deliverables

1. Adapter pasar/venue prioritas + contract test identitas/observasi/semantik harga/availability-vs-kualitas-data/PIT/capability + kalender/availability + evaluasi SAKSI per pasar/listing.
2. Otomasi Manager/tim/petugas, kontrak laporan, Control Center/alert tanpa jalur order langsung.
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

- Laporan contract test per provider dan laporan evaluasi SAKSI per aset terpisah (beserta model biaya masing-masing).
- Bukti eksekusi suite dry-run anti-bypass, token expiry/replay, kill switch, reconciliation mismatch, dan crash recovery.
- Bukti audit izin komponen riset & UI (`NFR-06`, `FR-BOT-11`) serta laporan uji OOS untuk setiap hipotesis varian yang diajukan.

---

## 12. Exit Criteria

1. Seluruh kontrol keselamatan pra-eksekusi (token, kill switch, emergency exit envelope, reconciliation, startup fail-closed, dry-run anti-bypass) lulus tanpa celah.
2. Adapter/fitur yang diaktifkan lulus verifikasi P1 dan tidak melanggar pemisahan riset vs eksekusi.
3. Tidak ada fitur/engine aktif yang melewati gerbang promosi `PRD Bab 11.3`.

---

## 13. Failure Conditions

- **BLOCKED:** Gerbang P0 belum lulus, kontrak promosi belum punya angka final, atau provider adapter gagal contract test.
- **FAIL:** Ditemukan jalur order yang melewati Risk Guard; token kedaluwarsa/duplikat diterima; kill switch gagal mencabut token; komponen riset/UI memiliki kredensial/jalur order; atau hipotesis tanpa tambahan edge OOS diaktifkan ke sinyal.
- **INCONCLUSIVE:** Hasil uji adapter/ekspansi atau hipotesis tambahan belum memenuhi sampel minimum untuk kesimpulan statistik.

---

## 14. Deferred Work

- Broker/sekuritas live execution adapter, pengiriman `Execution Order` nyata, demo → canary → live deployment (`M-P2`).
- Adapter MT5 opsional (`FR-BOT-18` — P2), backend lokal terpisah (`FR-BOT-19` — P2), jalur observasi AI/MCP (`FR-BOT-20` — P2), dan pembatasan listener lokal (`NFR-08` — P2).
- Klaim kesiapan pasar/provider yang belum dibuktikan; cakupan universal tetap berlaku.

---

## 15. Definition of Done

- [ ] Gerbang P0 (`M-P0-A` s.d. `M-P0-D`) lulus dan kontrak promosi `PRD Bab 11.3` disahkan pengguna.
- [ ] Adapter prioritas dan evaluasi SAKSI per pasar/instrumen selesai dengan contract test tercatat.
- [ ] Otomasi Manager/tim, lifecycle, registry, Calibration/Strategy Lab, dan Drift Monitor lolos uji skenario.
- [ ] Dry-run anti-bypass, token single-use, kill switch, emergency exit envelope, dan reconciliation mismatch lulus 100% dengan bukti tersimpan.
- [ ] Pemisahan izin riset/UI vs eksekusi terverifikasi (`NFR-06`), dan tidak ada eksekusi live yang diaktifkan pada tahap ini.
