# Milestone P0-B — Research Baseline

**Status Dokumen:** `BASELINE LOKAL BELUM TER-COMMIT v1.7 — P0 UNIVERSAL FOUNDATION: TIERED EVIDENCE (16 Desember 2026)`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) v0.12 (Bab 5, 7.0, 7.2, 7.4, 7.5, 11.1, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) v0.11 (Bab 4, 5, 7, 9, 12, 16, `ADR-022`–`ADR-027`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-B`
- **Name:** Research Baseline & Signal Generation
- **Phase:** `P0-B`
- **Status:** `NOT STARTED` *(menunggu P0-A; sampel lama bukan bukti fondasi universal)*
- **Dependencies:** `M-P0-A` (P0-A PASS)
- **Requirement utama (matriks PRD Bab 7.8):** `FR-RESEARCH-02`, `FR-RESEARCH-04`, `FR-RESEARCH-05`, `FR-RESEARCH-06`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RESEARCH-10`, `FR-RESEARCH-16`, `FR-RESEARCH-17`, `FR-RISK-01`, `FR-RISK-02`, `FR-RISK-03`, `FR-RISK-04`, `FR-RISK-05`, `FR-RISK-06`, `FR-RISK-09`, `FR-EVENT-02`, `FR-EVENT-03`, `FR-EVENT-05`, `FR-BOT-01`, `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-05`
- **Dependensi requirement P0 (bukan klaim penyelesaian milestone ini):** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-EVIDENCE-03`, `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-03`, `FR-DATA-04`, `FR-DATA-05`, `FR-DATA-06`, `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`

---

## 2. Goal

Membuktikan forex, saham, dan crypto masing-masing menghasilkan Discovery beralasan, Research Report bersumber/berbukti, serta evaluasi Event/Risk sesuai karakteristik pasar. Adapter mendalam juga menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis/non-eksekusi, dengan tiga keputusan terpisah dan tanpa jalur order.


Pipeline mengikuti satu pipeline kanonis `ADR-027`; lima lapis Research adalah rincian tahap Research. Pengukuran workload P0-A/P0-B untuk `NFR-12` boleh berjalan paralel, tetapi target waktu hanya ditetapkan dari dossier pengukuran.

---

## 3. MVP Definition

- **Shared versioned `MarketProfile`** per listing/kontrak venue (identitas berlapis, kalender/availability, tick/lot/contract, biaya, swap/funding, batas/aturan venue bila relevan; `valid_from`/`valid_to` + recorded time) dipakai bersama Discovery, tim pasar, Research, Risk, SAKSI, dan accounting. Research hanya memakai observasi yang tersedia dan valid pada `decision_time` sesuai semantik harga/kualitas data (`ADR-026`).
- **Satu atau dua baseline pattern** terspesifikasi matematis (termasuk keputusan entry langsung vs menunggu level limit terbatas P0, net TP setelah biaya, expiry & invalidation condition, serta bukti pendukung & penentang — `FR-RESEARCH-05`, `FR-RESEARCH-06`).
- **Pemisahan tegas tiga objek keputusan** (tanpa mencampur kandidat ditolak ke `ABSTAIN`):
  - `ResearchDecision`: `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, `ABSTAIN_INSUFFICIENT_DATA`
  - `RiskDecision`: `ALLOW`, `REDUCE`, `REJECT`, `HALT`
  - `EventDecision`: `CLEAR`, `WARNING`, `LOCKOUT`
- **Risk Guard Tingkat 1 (Research Risk Screening):** risk budget, `planned_risk`, `stressed_risk`, estimasi biaya, **net TP setelah biaya**, net RR, dan pemisahan eksplisit `capital_allocation` ≠ `margin_utilization` ≠ `maximum_loss`.
- **Event Gate universal (`ADR-025`):** forex dinilai dari sesi/rollover/kalender mata uang, saham dari jam bursa/libur/suspensi/corporate action, crypto dari availability venue/pemeliharaan/gangguan data/peristiwa relevan; ketiadaan provider/sumber dicatat eksplisit (mis. `deferred_no_provider`) dan fail-closed sesuai kontrak/jenis keputusan, tidak otomatis `LOCKOUT`—bedakan `WARNING` dan `ABSTAIN_INSUFFICIENT_DATA`.

---

## 4. Scope

- Spesifikasi operasional bagaimana lima lapisan Research Engine (`Market Regime → Market Structure → Technical & Momentum → Context & Event → Setup & Decision`) memproses 1–2 hipotesis pattern baseline tanpa *indicator voting*.
- Implementasi fondasi Market Discovery, Manager/tim/petugas, layanan bersama, format laporan, dan pipeline riset P0.
- Integrasi Risk Guard dan Event Gate universal; Manager tidak dapat melewati keduanya.
- Pencatatan `Market Profile` deskriptif per listing/kontrak (tick/pip, lot/contract size, jam/kalender, price limit, biaya, swap/funding, aturan venue; likuiditas/spread teramati dipisah dari spesifikasi — bukan skor kelayakan tak terkalibrasi).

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
- **Dilarang menjadikan berita, sentimen belum teruji, Top Mover, atau prioritas discovery sebagai pemicu sinyal/entry atau alat mengejar harga.**
- **Dilarang melabeli confidence score mentah sebagai probabilitas menang** tanpa kalibrasi (`FR-RESEARCH-06`).
- **Dilarang mengikat `Research Signal` ke akun/order** atau menambah jalur eksekusi broker.

---

## 7. Dependencies

- `M-P0-A` lulus (`PASS`) dengan Data Contract minimum dan data global tervalidasi.
- Keputusan pengguna atas:
  - Registry universal dan prioritas instrumen beralasan; tidak ada pair terkunci.
  - Spesifikasi 1–2 pattern baseline (`PRD Bab 15 #17`).
  - Parameter awal master rules untuk uji P0 (berlabel asumsi/versi uji, bukan angka final live — `PRD Bab 14 #3`).
  - Model biaya provider global berversi (spread, komisi asumsi, swap, slippage) (`FR-RISK-09`).

---

## 8. Entry Criteria

- `M-P0-A` berstatus `PASS` dengan bukti tercatat.
- Dokumen spesifikasi tertulis untuk 1–2 pattern baseline tersedia dan dikunci versinya sebelum eksperimen dijalankan.
- Konfigurasi registry universal, prioritas discovery, dan versi master rules uji tersedia.

---

## 9. Deliverables

1. Spesifikasi tertulis & berversi untuk 1–2 baseline pattern (memenuhi seluruh elemen `FR-RESEARCH-05`) serta alur keputusan 5 lapisan.
2. Konfigurasi berversi: registry/Market Profile, alasan prioritas discovery, Manager/tim, Market Clock universal, master rules uji, dan cost model per pasar/provider.
3. Implementasi modul `research` dan `risk-event` (P0 scope) dengan kontrak output `ResearchDecision` (`SIGNAL_CANDIDATE`/`ABSTAIN_NO_SETUP`/`ABSTAIN_INSUFFICIENT_DATA`) terpisah dari `RiskDecision` dan `EventDecision`; kandidat yang ditolak Risk/dikunci Event tetap `SIGNAL_CANDIDATE`.
4. Sampel output riset reproducible lengkap dengan snapshot bukti pendukung & penentang, versi engine/pattern, dan catatan lockout/penolakan.

---

## 10. Validation and Tests

- **Uji anti-lookahead (`FR-RESEARCH-04`, `FR-RESEARCH-01`):** sinyal hanya memakai universe/profile/observasi/berita/kalender/corporate action/koreksi yang tersedia dan valid pada `decision_time`; semantik harga dan kualitas data tidak ditukar/diabaikan.
- **Uji validator metadata (`FR-RESEARCH-07`, `FR-RESEARCH-09`):** sinyal berkandidat wajib memiliki entry zone/SL/TP/expiry; `ABSTAIN_NO_SETUP` ditolak bila membawa nilai sintetis dan diterima dengan `null`/`not_applicable` beralasan.
- **Uji dedup/cooldown/expiry (`FR-RESEARCH-10`):** sinyal duplikat dan sinyal basi tersaring tercatat.
- **Uji Risk Guard & Event Gate (`FR-RISK-01`–`06`, `FR-EVENT-01`–`03`):** SL lebar tidak dipersempit (kandidat tetap `SIGNAL_CANDIDATE` dengan Risk `REJECT`/`HALT`), RR di bawah batas menjadi Risk `REJECT`/`HALT` tanpa mengubah ResearchDecision, bot/modul gagal mengubah master rules, jendela lockout tidak menerbitkan sinyal eksekutabel tetapi mencatat kandidat hipotetis.
- **Uji batas konteks:** headline/sentimen belum teruji, Top Mover, atau prioritas discovery saja tanpa hipotesis menghasilkan nol sinyal; non-prioritas tetap tercatat.
- **Uji reprodusibilitas:** dua eksekusi pada input dan versi konfigurasi identik menghasilkan output sinyal identik.

---

## 11. Evidence Required

- Spesifikasi tertulis pattern baseline dengan ID versi dan hash konfigurasi.
- Hasil uji otomatis atas discovery, Manager/tim, laporan bersama, availability, anti-lookahead, Risk, Event, dan larangan mengejar harga.
- Sampel output sinyal & ABSTAIN nyata dari data tervalidasi P0-A yang memperlihatkan kedua sisi bukti (pendukung & penentang) dan hasil uji reprodusibilitas.

---

## 12. Exit Criteria

1. Tiga kelas pasar menghasilkan Discovery beralasan, Research Report, dan verdict Event/Risk yang dapat ditelusuri; adapter mendalam menghasilkan ResearchSignal/ABSTAIN serta Trade Proposal hipotetis yang reproducible.
2. Seluruh uji tiga keputusan terpisah, anti-lookahead, ABSTAIN, dedup/cooldown, Risk, Event, availability, dan larangan pemicu discovery/berita/Top Mover lulus.
3. Tidak ada jalur order/eksekusi di modul riset dan tidak ada klaim *predictive edge* prematur.

---

## 13. Failure Conditions

- **BLOCKED:** P0-A belum PASS, registry/prioritas belum ditetapkan, atau spesifikasi hipotesis belum ditulis.
- **FAIL:** look-ahead, prioritas hanya gerakan terbesar/mengejar harga, non-prioritas tidak dicatat, Manager melewati Event/Risk, sinyal eksekutabel saat pasar tutup/lockout, atau discovery/berita/Top Mover memicu sinyal.
- **INCONCLUSIVE:** Output riset tidak dapat direproduksi ulang secara identik pada input yang sama.

---

## 14. Deferred Work

- `CandidateLifecycle` penuh (`FR-RESEARCH-08` — tetap P1.2; pemetaan istilah lama mengikuti `ADR-025`).
- Penggabungan multi-engine berbobot OOS (`FR-RESEARCH-11`) dan keluarga engine tambahan (`FR-RESEARCH-13` — P1).
- Pendalaman profile registry, Calibration Lab, dan otomasi Manager/tim.
- Aktivasi sentimen/berita dan gating lintas pasar sebelum bukti out-of-sample.

---

## 15. Definition of Done

- [ ] `M-P0-A` berstatus `PASS`.
- [ ] 1–2 baseline pattern memiliki spesifikasi tertulis lengkap dan dikunci versinya.
- [ ] Output `SIGNAL_CANDIDATE`, `ABSTAIN_NO_SETUP`, dan `ABSTAIN_INSUFFICIENT_DATA` 100% lolos validator metadata tanpa nilai sintetis; kandidat yang ditolak Risk/dikunci Event tetap mempertahankan identitas `SIGNAL_CANDIDATE`.
- [ ] Uji anti-lookahead, Risk Guard, Event Gate global, dan reprodusibilitas lulus dengan bukti tersimpan.
- [ ] Discovery, berita, sentimen belum teruji, dan Top Mover terbukti tidak pernah memicu sinyal/entry.
- [ ] Tidak ada optimasi parameter tanpa trial registry dan tidak ada klaim edge sebelum P0-C/P0-D.
