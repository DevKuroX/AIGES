# Milestone P2 — Execution

**Status Dokumen:** `BASELINE LOKAL BELUM TER-COMMIT v1.7 — P0 UNIVERSAL FOUNDATION: TIERED EVIDENCE (16 Desember 2026)`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 1.2, 7.4, 7.6, 8, 11.3, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 2, 9, 10, 12, 13, `ADR-009` (`PROPOSED`, phase-gated isolation option), `ADR-013`, `ADR-026`, `ADR-027`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P2`
- **Name:** Trade Proposal, Isolated Broker Execution & Staged Promotion (Demo → Canary → Live)
- **Phase:** `P2`
- **Status:** `NOT STARTED` *(deferred — live bukan tujuan otomatis roadmap)*
- **Dependencies:** `M-P0-D` (`Statistical PASS`), `M-P1` (seluruh kontrol keselamatan & dry-run anti-bypass PASS), penetapan master rules final & otorisasi eksplisit pengguna
- **Requirement utama P2:** `FR-BOT-18`, `FR-BOT-19`, `FR-BOT-20`, `NFR-08`, serta kontrak promosi PRD Bab 11.3.
- **Dependensi (bukan klaim penyelesaian P2):** gerbang P0/P1 dan penegakan operasional requirement risiko/worker fase sebelumnya.

---

## 2. Goal

Menambahkan kapabilitas `Trade Proposal` per akun/provider (berbeda dari Trade Proposal hipotetis/non-eksekusi jalur mendalam P0) dan `Execution Order` melalui broker/sekuritas adapter yang terisolasi—dijalankan bertahap (**Demo → Canary → Live**) hanya untuk versi engine yang lolos seluruh gerbang bukti, *Simulation Assumption Validity*, dan otorisasi pengguna.


`NFR-08` adalah `PHASE_GATED` sebelum desktop/IPC/listener dibuka. Token/izin, backup/recovery, dan pemulihan job/ledger yang menjadi prasyarat keselamatan harus terverifikasi sebelum execution diaktifkan (`ADR-027`).

---

## 3. MVP Definition

- Kontrak terpisah dan terverifikasi untuk **`TradeProposal`** (provider/akun spesifik, allocation cap, risk budget, biaya provider, margin, ukuran posisi, verdict Risk Gate) dan **`ExecutionOrder`** (idempotency key, authorization token single-use, state `ack`/`fill`/`reject`/`unknown`, reconciliation).
- Satu adapter broker/sekuritas terisolasi (teruji contract test akun demo) dengan jalur eksekusi ketat hanya melalui **Executor Worker / Trading Bot** yang menerima proposal terotorisasi Risk Guard.
- Penanganan state `unknown` fail-closed (memicu reconciliation sebelum tindakan baru, tanpa blind retry — `FR-BOT-13`) dan feedback outcome aktual ke Evidence Ledger (slippage aktual vs asumsi SAKSI).
- Tahap uji **Demo** penuh untuk versi engine terpromosi sebelum diskusi **Canary** atau **Live**.

---

## 4. Scope

- Implementasi kontrak `TradeProposal` dan `ExecutionOrder` (`PRD Bab 15 #10` setelah diputuskan).
- Integrasi adapter eksekusi terisolasi untuk provider/broker/sekuritas/venue forex, saham global, atau crypto yang lolos contract test; MT5 opsional dengan ketergantungan terminal/Wine dinyatakan eksplisit dan tanpa paparan internet publik.
- Pengelolaan multi-account/provider *Portfolio Risk Aggregator* (mencegah dua akun berkorelasi dianggap independen — `PRD Bab 7.4`).
- Pengukuran deviasi eksekusi nyata (demo/canary) terhadap simulasi SAKSI (fill rate, latency, slippage, biaya) sebagai umpan balik validitas asumsi.
- Opsional sesuai kebutuhan terverifikasi: backend lokal terpisah (`FR-BOT-19`), listener lokal terproteksi (`NFR-08`), dan jalur AI/MCP khusus observasi/analisis tanpa otoritas order (`FR-BOT-20`).

---

## 5. Allowed

- Membangun dan menguji `TradeProposal` + `ExecutionOrder` pada lingkungan akun demo terisolasi.
- Menjalankan perbandingan eksekusi demo/canary vs simulasi SAKSI untuk mengaudit *Simulation Assumption Validity* di kondisi nyata.
- Mengisolasi broker adapter ke subprocess bila kegagalan/risiko integrasi membenarkannya (`ADR-009`).
- Menghentikan, menurunkan tahap, atau mengkarantina versi engine secara segera bila terjadi drift, mismatch reconciliation, atau deviasi slippage ekstrem.

---

## 6. Prohibited

- **Dilarang menempatkan otoritas eksekusi di Research Engine** atau mengikat `Research Signal` langsung ke order/akun.
- **Dilarang melewati Risk Guard, Event Gate, atau token otorisasi single-use** dari jalur mana pun (UI, Bot Leader, worker, skrip, maupun AI/MCP — `FR-BOT-20`, `RULES.md` Bab 5).
- **Dilarang menggunakan hasil backtest/SAKSI sebagai jaminan profit live.**
- **Dilarang mengaktifkan eksekusi live tanpa lolos tahap Demo dan Canary** serta tanpa persetujuan eksplisit tertulis dari pengguna (`PRD Bab 11.3 #6`).
- **Dilarang melakukan retry order membabi buta** pada status `unknown` sebelum reconciliation selesai (`FR-BOT-13`).
- **Dilarang memaparkan listener lokal atau terminal eksekusi ke internet publik** (`FR-BOT-18`, `NFR-08`) atau menyimpan kredensial broker sebagai teks biasa (`NFR-01`).
- **Dilarang promosi otomatis** oleh bot, Leader, atau Calibration Lab.

---

## 7. Dependencies

- `M-P0-D` (`Statistical PASS`) untuk versi engine persis yang akan dipromosikan.
- `M-P1` (`PASS`) termasuk dry-run anti-bypass, token single-use, kill switch, dan reconciliation.
- Keputusan pengguna atas:
  - Master rules final untuk modal nyata (`PRD Bab 14 #3`).
  - Kontrak `TradeProposal` & `ExecutionOrder` (`PRD Bab 15 #10`).
  - Pemilihan provider/sekuritas eksekusi yang legal dan lolos contract test akun demo.
  - Otorisasi eksplisit per kenaikan tahap (`Demo → Canary → Live`).

---

## 8. Entry Criteria

- Versi engine kandidat memiliki catatan `Technical PASS`, `Simulation Assumption Validity`, dan `Statistical PASS` pada Evidence Ledger (untuk versi kode, parameter, dan model biaya yang persis sama).
- `M-P1` lulus 100%, khususnya uji anti-bypass (`FR-BOT-10`) dan reconciliation (`FR-RISK-14`).
- Master rules final dan kontrak `TradeProposal`/`ExecutionOrder` ditetapkan pengguna.
- Akun demo dan kredensial terisolasi tersimpan di OS credential store (`NFR-01`).

---

## 9. Deliverables

1. Kontrak & implementasi `TradeProposal`, `ExecutionOrder`, dan Executor Worker / isolated broker adapter.
2. Laporan **Demo Execution Proof** (ack/fill/reject/unknown handling, idempotency, reconciliation, perbandingan slippage/biaya/fill-rate demo vs SAKSI).
3. Laporan audit keamanan jaringan & kredensial (`NFR-01`, `NFR-08`, `FR-BOT-18`, `FR-BOT-20`).
4. Catatan keputusan promosi pengguna di Evidence Ledger untuk setiap transisi tahap (`Demo → Canary → Live`, atau keputusan berhenti di Demo).

---

## 10. Validation and Tests

- **Uji kontrak eksekusi (akun demo):** submit, cancel, amend, partial fill, reject, timeout/`unknown` → reconciliation wajib berjalan sebelum order baru; idempotency key mencegah order ganda.
- **Uji keamanan & anti-bypass:** permintaan order dari Research Engine, UI, atau jalur AI/MCP tanpa token Risk valid wajib ditolak tercatat; putus heartbeat memicu fail-closed; kill switch mencabut seluruh token aktif dan memblokir entry baru sampai restart eksplisit.
- **Audit realisme eksekusi:** membandingkan fill rate, latency, spread, komisi, pajak/swap, dan slippage aktual di Demo/Canary terhadap asumsi SAKSI P0-C.
- **Audit keamanan listener & secret:** verifikasi tidak ada listener publik bawaan (`NFR-08`) dan nol secret teks biasa (`NFR-01`).

---

## 11. Evidence Required

- Log Evidence Ledger penuh yang menautkan `signal_id → proposal_id → order_id → fill/reconciliation` untuk seluruh periode observasi Demo dan Canary.
- Laporan deviasi eksekusi aktual vs asumsi SAKSI (membuktikan asumsi simulasi tidak jauh lebih optimistis dari realitas).
- Bukti audit keamanan (`NFR-01`, `NFR-08`) dan catatan otorisasi eksplisit pengguna per tahap promosi.

---

## 12. Exit Criteria

1. **Tahap Demo PASS:** seluruh periode observasi minimum Demo terpenuhi dengan nol pelanggaran master rules, nol kegagalan reconciliation tak tertangani, dan deviasi eksekusi vs SAKSI berada dalam batas yang diterima pengguna.
2. **Tahap Canary PASS (bila dibuka pengguna):** eksposur kecil nyata berjalan sesuai master rules, kill switch, dan batas drift `PRD Bab 11.3`.
3. **Tahap Live (opsional, bukan otomatis):** hanya dibuka oleh keputusan eksplisit pengguna setelah Demo dan Canary lulus; tetap tunduk pada Drift Monitor, karantina otomatis, dan hak henti segera.

---

## 13. Failure Conditions

- **BLOCKED:** Gerbang P0/P1 belum lulus, master rules final belum ditetapkan, atau pengguna tidak memberi otorisasi tahap.
- **FAIL:** Terjadi bypass Risk Guard; duplikasi order akibat kegagalan idempotency; blind retry pada status `unknown`; mismatch reconciliation tidak memblokir entry baru; kebocoran kredensial/listener publik; atau performa/slippage nyata menyimpang parah melampaui batas drift.
- **INCONCLUSIVE:** Periode observasi atau sampel eksekusi Demo/Canary belum mencukupi kriteria kontrak promosi `PRD Bab 11.3`.

---

## 14. Deferred Work

- Ekspansi multi-venue routing/TWAP, broker tambahan di luar kebutuhan terverifikasi (`PRD Bab 14 Defer Gerbang C`), atau infrastruktur multi-user/cloud (di luar scope personal-first saat ini).

---

## 15. Definition of Done

- [ ] `M-P0-D` (`Statistical PASS`) dan `M-P1` (`PASS`) tercatat di Evidence Ledger untuk versi engine persis yang diajukan.
- [ ] `TradeProposal` dan `ExecutionOrder` terpisah penuh dari `Research Signal`; tidak ada jalur eksekusi di Research Engine, UI, atau AI/MCP.
- [ ] Uji Demo lulus (idempotency, state `unknown` + reconciliation, kill switch, anti-bypass, dan audit deviasi vs SAKSI).
- [ ] Audit keamanan (`NFR-01`, `NFR-08`) bersih.
- [ ] Setiap kenaikan tahap (`Demo → Canary → Live`) memiliki catatan otorisasi eksplisit pengguna; hasil negatif menghentikan promosi tanpa pengecualian.
