# Laporan Konsolidasi Konsep AIGES, PRD v0.4, dan architecture.md v0.3

**Tanggal:** 15 Desember 2026  
**Status hasil:** **PROPOSED — PENDING REVIEW**  
**Batas:** Konsolidasi dokumentasi saja. Tidak ada source code, konfigurasi, migrasi, roadmap, atau implementasi yang diubah.

## Dokumen hasil

1. `PRD.md` — PRD konsolidasi versi 0.5 consolidated draft, 583 baris.
2. `ARCHITECTURE.md` — arsitektur konsolidasi versi 0.4 consolidated draft, 553 baris.

Sumber lama dipertahankan dan disalin ke `archive/2026-12-15-pre-consolidation/`:

- `CONCEPT-AIGES-source.md`
- `PRD-AIGES-v0.4.md`
- `architecture-v0.3.md`

Hash SHA-256 arsip sama dengan hash sumber saat inventarisasi.

## Perubahan utama

- Pipeline end-to-end konsep dimasukkan ke PRD dan ARCHITECTURE: Market Data/Data Intelligence, Historical Repository, Price Recorder, Research Engine, Research Signal/ABSTAIN, Risk/Event Gate, SAKSI, Evidence/Statistical Evaluation, Trade Proposal, Execution Order, dan Outcome Feedback.
- Lima lapisan Research Engine dipertahankan sebagai Proposed Design tanpa mengizinkan voting indikator.
- Research Signal, Trade Proposal, dan Execution Order dipisah sebagai objek kontrak berbeda.
- Market Profile, Signal Intelligence Scorecard, Strategy Health Monitor, Cross-Market Intelligence, Portfolio Risk Aggregator, Explore Worker, dan enam area workspace dipertahankan dengan label Proposed Design atau Deferred Capability sesuai fase.
- Worker konsep dipetakan ke Data Recorder/proses sederhana P0, Bot Manager P1, dan Executor tahap eksekusi.
- Entry model beragam dipertahankan sebagai kapabilitas jangka panjang; kontrak SAKSI P0 tetap limit hipotetis aktif sampai expiry.
- Technical PASS, Simulation Assumption Validity, dan Statistical PASS dipisah secara eksplisit.
- ARCHITECTURE ditambah data/event flow, decision objects, risk/provider boundaries, error handling, observability, recovery, dependency rules, konflik, dan open decisions.

## Informasi yang dipertahankan

- Seluruh 91 requirement PRD v0.4 dipertahankan dengan ID dan prioritas yang sama: P0 39, P1 48, P2 4.
- P0 tetap gerbang sempit saham IDX P0-A sampai P0-D.
- Bot Manager tetap P1, forex tetap P1, eksekusi tetap setelah gerbang promosi, crypto tetap di luar scope saat ini.
- ABSTAIN tetap hasil riset yang valid.
- Research Signal tidak terikat langsung ke akun atau Execution Order.
- Provider tidak diasumsikan memiliki karakteristik, biaya, dan kemampuan yang sama.
- Angka ilustrasi konsep tidak menjadi master rules atau acceptance criteria.
- Architecture tetap modular monolith, enam kelompok crate awal, SQLite P0, DuckDB deferred, Parquet opsional, worker P0 khusus Data Recorder, dan broker execution di luar P0.

## Konflik dan penyelesaian

| Konflik/perbedaan | Penyelesaian |
|---|---|
| Visi multi-asset/multi-account/execution vs P0 IDX | Visi menjadi Deferred Capability; P0 tidak diperluas |
| Research/Explore/Executor vs Leader/Research/Trading/Data Recorder | Dipetakan per fase; Explore belum peran resmi, Executor bukan P0 |
| Lifecycle konsep vs PRD | Status PRD mengikat; `QUALIFIED`/`CANCELLED` menjadi Open Decision |
| Entry model beragam vs limit P0 | Model lain menjadi hipotesis/varian berikutnya |
| Angka alokasi/risiko ilustratif vs master rules belum final | Tidak ada angka yang dikunci |
| Berita/explore vs batas berita P0 | Berita P0 metadata konteks; sentimen P1 hipotesis teruji |
| Top instrument vs universe berversi | Universe PRD mengikat; Top Mover bukan pemicu entry |
| Workspace enam area vs frontend belum final | Kandidat information architecture |
| Master Risk Controller vs Risk Guard/master rules/Leader | Master rules + Risk Guard + Event Gate mengikat; otoritas Leader Open Decision |
| Crypto dalam konsep vs non-goal PRD | Tetap di luar scope sampai keputusan pengguna berubah |

## Open decisions

- Universe awal IDX dan sumber data historis/real-time.
- Angka final master rules dan ambang Statistical PASS/promosi.
- Sumber kalender, berita, dan Top Mover beserta lisensi/timestamp.
- Batas otoritas Bot Leader terhadap veto Risk Guard.
- Pemetaan lifecycle `QUALIFIED` dan `CANCELLED`.
- Apakah Explore Worker menjadi peran resmi P1.
- Kontrak rinci Trade Proposal dan Execution Order.
- Status/ambang Strategy Health Monitor.
- Bentuk final Scorecard dan workspace.
- Entry model varian yang akan diuji dan perlindungan multiple testing-nya.
- Tech stack/frontend final dalam batas preferensi architecture.

## Consistency audit

- Requirement ID dan prioritas PRD lama vs PRD konsolidasi: **identik, 91 requirement**.
- Status kedua dokumen hasil: **PROPOSED — PENDING REVIEW**.
- Pipeline, decision objects, ABSTAIN, SAKSI, Risk Guard, worker phase, provider boundary, dan open decisions muncul konsisten di PRD dan ARCHITECTURE.
- Tidak ditemukan pemindahan crypto, Bot Manager lengkap, atau execution nyata ke P0.
- Sumber arsip memiliki hash yang sama dengan sumber inventarisasi.
- Audit ini adalah audit konsistensi dokumen, bukan sertifikasi bahwa desain telah terimplementasi atau strategi memiliki edge.
