# Milestone P0-B — Research Baseline

**Status Dokumen:** `BASELINE`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 7.2, 7.4, 7.5, 11.1, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 4, 7, 12, 16) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-B`
- **Name:** Research Baseline & Signal Generation
- **Phase:** `P0-B`
- **Status:** `IN PROGRESS` *(Vertical Slice #2 eksploratif di atas data sampel BEI; P0-B penuh tetap menunggu P0-A PASS)*
- **Dependencies:** `M-P0-A` (P0-A PASS)
- **Related PRD requirements:** `FR-RESEARCH-01`, `FR-RESEARCH-04`, `FR-RESEARCH-05`, `FR-RESEARCH-06`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RESEARCH-10`, `FR-RESEARCH-16`, `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-EVENT-01`, `FR-EVENT-02`, `FR-EVENT-03`, `FR-EVENT-05`

---

## 2. Goal

Membuktikan bahwa Research Engine dapat menjalankan hipotesis pattern baseline secara deterministik dan reproducible di atas data tervalidasi P0-A—menghasilkan `Research Signal` atau `ABSTAIN` bermetadata lengkap di bawah kendali Risk Guard dan Event Gate IDX, tanpa jalur eksekusi order.

---

## 3. MVP Definition

- **Shared versioned `MarketProfile`** (berversi & *effective-dated* `effective_from`/`effective_to`: tick size, lot size, sesi, likuiditas, volatilitas, spread, batas gerak, aksi korporasi) yang dipakai bersama oleh Research Engine, Risk Guard, SAKSI, dan portfolio accounting.
- **Satu atau dua baseline pattern** terspesifikasi matematis (termasuk keputusan entry langsung vs menunggu level limit terbatas P0, net TP setelah biaya, expiry & invalidation condition, serta bukti pendukung & penentang — `FR-RESEARCH-05`, `FR-RESEARCH-06`).
- **Pemisahan tegas tiga objek keputusan** (tanpa mencampur kandidat ditolak ke `ABSTAIN`):
  - `ResearchDecision`: `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`
  - `RiskDecision`: `ALLOW`, `REDUCE`, `REJECT`, `HALT`
  - `EventDecision`: `CLEAR`, `WARNING`, `LOCKOUT`
- **Risk Guard Tingkat 1 (Research Risk Screening):** risk budget, `planned_risk`, `stressed_risk`, estimasi biaya, **net TP setelah biaya**, net RR, dan pemisahan eksplisit `capital_allocation` ≠ `margin_utilization` ≠ `maximum_loss`.
- **Event Gate IDX:** Kalender Perdagangan IDX (aktif P0), deteksi suspensi/zero-trade, shock bar, dan revisi corporate action; Kalender Ekonomi Makro `deferred` (dicatat eksplisit `deferred_no_provider`), Berita Metadata opsional P0.

---

## 4. Scope

- Spesifikasi operasional bagaimana lima lapisan Research Engine (`Market Regime → Market Structure → Technical & Momentum → Context & Event → Setup & Decision`) memproses 1–2 hipotesis pattern baseline tanpa *indicator voting*.
- Implementasi pipeline riset sederhana P0 (tanpa Bot Manager — `ADR-011`) yang membaca data tervalidasi P0-A dan menerbitkan objek `Research Signal` / `ABSTAIN`.
- Integrasi `Risk Guard` (verdict `ALLOW`/`REDUCE`/`REJECT`/`HALT` dan sizing hipotetis long-only IDX) dan `Event Gate` (konsumsi Kalender Ekonomi IDX P0-A, deteksi anomali shock terukur).
- Pencatatan `Market Profile` deskriptif per instrumen (fraksi harga, lot, batas gerak, likuiditas, sesi — bukan skor kelayakan tak terkalibrasi).

---

## 5. Allowed

- Penyusunan dan pengujian 1–2 baseline strategy / pattern terspesifikasi.
- Perhitungan fitur teknikal dan konteks pasar sebagai bukti terikat pada hipotesis.
- Riset historis terkontrol (dengan pengakuan keterbatasan data P0-A) dan uji hipotesis.
- Pemeriksaan reprodusibilitas (*reproducibility checks*) dan pengujian validator metadata/signal.

---

## 6. Prohibited

- **Dilarang menambah banyak indikator tanpa hipotesis** atau menerapkan voting indikator berkorelasi sebagai "bukti independen".
- **Dilarang membangun enam keluarga pattern sekaligus** di P0 (`FR-RESEARCH-05`).
- **Dilarang mengklaim *predictive edge*** dari satu hasil eksperimen atau dari output P0-B sebelum evaluasi SAKSI (P0-C) dan statistik (P0-D).
- **Dilarang mengoptimalkan parameter berulang tanpa trial registry** (parameter tuning berulang melanggar kontrol multiple testing).
- **Dilarang memakai data masa depan** atau informasi yang belum tersedia pada `decision_time` (termasuk intra-candle yang belum close).
- **Dilarang menjadikan Berita (`FR-DATA-09`) atau Top Mover (`FR-RESEARCH-16`) sebagai pemicu sinyal/entry.**
- **Dilarang melabeli confidence score mentah sebagai probabilitas menang** tanpa kalibrasi (`FR-RESEARCH-06`).
- **Dilarang mengikat `Research Signal` ke akun/order** atau menambah jalur eksekusi broker.

---

## 7. Dependencies

- `M-P0-A` lulus (`PASS`) dengan Data Contract minimum dan data IDX tervalidasi.
- Keputusan pengguna atas:
  - Universe awal saham IDX (`PRD Bab 14 #1`).
  - Spesifikasi 1–2 pattern baseline (`PRD Bab 15 #18`).
  - Parameter awal master rules untuk uji P0 (berlabel asumsi/versi uji, bukan angka final live — `PRD Bab 14 #3`).
  - Model biaya sekuritas IDX berversi (`FR-RISK-09`).

---

## 8. Entry Criteria

- `M-P0-A` berstatus `PASS` dengan bukti tercatat.
- Dokumen spesifikasi tertulis untuk 1–2 pattern baseline tersedia dan dikunci versinya sebelum eksperimen dijalankan.
- Universe IDX v1 dan versi konfigurasi master rules uji tersedia.

---

## 9. Deliverables

1. Spesifikasi tertulis & berversi untuk 1–2 baseline pattern (memenuhi seluruh elemen `FR-RESEARCH-05`) serta alur keputusan 5 lapisan.
2. Konfigurasi berversi: Universe IDX v1, Master Rules uji v1, Market Clock IDX (termasuk libur bursa resmi), dan Cost Model IDX v1.
3. Implementasi modul `research` dan `risk-event` (P0 scope) dengan kontrak output `Research Signal` / `ABSTAIN_WITH_CANDIDATE` / `ABSTAIN_NO_SETUP`.
4. Sampel output riset reproducible lengkap dengan snapshot bukti pendukung & penentang, versi engine/pattern, dan catatan lockout/penolakan.

---

## 10. Validation and Tests

- **Uji anti-lookahead (`FR-RESEARCH-04`, `FR-RESEARCH-01`):** sinyal hanya terbit pada candle close menggunakan versi universe yang berlaku pada tanggal uji; tidak ada akses data sesudah `decision_time`.
- **Uji validator metadata (`FR-RESEARCH-07`, `FR-RESEARCH-09`):** sinyal berkandidat wajib memiliki entry zone/SL/TP/expiry; `ABSTAIN_NO_SETUP` ditolak bila membawa nilai sintetis dan diterima dengan `null`/`not_applicable` beralasan.
- **Uji dedup/cooldown/expiry (`FR-RESEARCH-10`):** sinyal duplikat dan sinyal basi tersaring tercatat.
- **Uji Risk Guard & Event Gate (`FR-RISK-01`–`06`, `FR-EVENT-01`–`03`):** SL lebar tidak dipersempit (menjadi `ABSTAIN_WITH_CANDIDATE`), RR di bawah batas menjadi `ABSTAIN`, bot/modul gagal mengubah master rules, jendela lockout tidak menerbitkan sinyal eksekutabel tetapi mencatat kandidat hipotetis.
- **Uji batas konteks (`FR-DATA-09`, `FR-RESEARCH-16`):** headline berita saja atau peringkat Top Mover saja tanpa pattern terspesifikasi menghasilkan nol sinyal.
- **Uji reprodusibilitas:** dua eksekusi pada input dan versi konfigurasi identik menghasilkan output sinyal identik.

---

## 11. Evidence Required

- Spesifikasi tertulis pattern baseline dengan ID versi dan hash konfigurasi.
- Hasil uji otomatis (unit/contract/property test) atas validator metadata, anti-lookahead, Risk Guard, Event Gate, dan batas Berita/Top Mover.
- Sampel output sinyal & ABSTAIN nyata dari data tervalidasi P0-A yang memperlihatkan kedua sisi bukti (pendukung & penentang) dan hasil uji reprodusibilitas.

---

## 12. Exit Criteria

1. 1–2 baseline pattern terspesifikasi lengkap menghasilkan `Research Signal` / `ABSTAIN` bermetadata 100% valid secara reproducible pada data tervalidasi P0-A.
2. Seluruh uji anti-lookahead, pemisahan `ABSTAIN_WITH_CANDIDATE` vs `ABSTAIN_NO_SETUP`, dedup/cooldown, Risk Guard, Event Gate IDX, dan larangan pemicu Berita/Top Mover lulus tanpa pengecualian.
3. Tidak ada jalur order/eksekusi di modul riset dan tidak ada klaim *predictive edge* prematur.

---

## 13. Failure Conditions

- **BLOCKED:** P0-A belum PASS, universe belum ditetapkan, atau spesifikasi baseline pattern belum ditulis.
- **FAIL:** Terjadi kebocoran data masa depan (look-ahead), sinyal terbit dari intra-candle yang belum close, `ABSTAIN_NO_SETUP` berisi parameter sintetis, sinyal eksekutabel lolos saat lockout, atau berita/Top Mover memicu sinyal.
- **INCONCLUSIVE:** Output riset tidak dapat direproduksi ulang secara identik pada input yang sama.

---

## 14. Deferred Work

- Lifecycle sinyal hidup penuh 11 state (`FR-RESEARCH-08` — P1) dan pemetaan `QUALIFIED`/`CANCELLED` (`OPEN DECISION`).
- Penggabungan multi-engine berbobot OOS (`FR-RESEARCH-11`) dan keluarga engine tambahan (`FR-RESEARCH-13` — P1).
- Profile registry bervalidasi (`FR-RESEARCH-03`), Calibration Lab (`FR-SAKSI-09`), Bot Research/Bot Leader (`FR-BOT-01`–`02` — P1).
- Hipotesis sentimen/reaksi berita (`FR-RESEARCH-15`) dan konteks Forex/DXY (`FR-RESEARCH-12` bagian Forex — P1).

---

## 15. Definition of Done

- [ ] `M-P0-A` berstatus `PASS`.
- [ ] 1–2 baseline pattern memiliki spesifikasi tertulis lengkap dan dikunci versinya.
- [ ] Output `Research Signal`, `ABSTAIN_WITH_CANDIDATE`, dan `ABSTAIN_NO_SETUP` 100% lolos validator metadata tanpa nilai sintetis.
- [ ] Uji anti-lookahead, Risk Guard, Event Gate IDX, dan reprodusibilitas lulus dengan bukti tersimpan.
- [ ] Berita dan Top Mover terbukti tidak pernah memicu sinyal di P0.
- [ ] Tidak ada optimasi parameter tanpa trial registry dan tidak ada klaim edge sebelum P0-C/P0-D.
