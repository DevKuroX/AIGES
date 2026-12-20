# Batch P0B-01 — B-09 kontrak forecast/gerbang, keluarga sinyal, dan forecast bersih

| Field | Nilai |
|---|---|
| ID | P0B-01 |
| Status | Berjalan |
| Task | B-09 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | crates/research/, crates/domain/src/forecast.rs, crates/domain/src/lib.rs, config/forecast_combination.exploratory_v0_1.toml, docs/reports/P0B-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0A-02 |
| Branch | feat/p0b-01-b09-forecast-contract |
| Laporan | docs/reports/P0B-01.md |

Prioritas: P0-B inti engine (jalur keputusan Research) · Kesulitan: Sedang–tinggi · Model kelas A

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Masalah:** PRD 7.6 menetapkan cara bukti digabung (forecast numerik atau gerbang deterministik, satu keluarga satu suara, bobot sama rata, gerbang sesudah forecast bersih, ABSTAIN di bawah ambang). Kode belum punya kontraknya: `SignalFamily` baru berupa enum di `crates/research/src/strategy.rs`.
- **Tujuan terukur:** kontrak tipe + validator + fungsi penggabungan murni yang menegakkan setiap aturan PRD 7.6 / FR-RESEARCH-21, teruji dan tahan mutasi.
- **Deliverable:**
  - `crates/domain/src/forecast.rs`: tipe kontrak;
  - modul penggabungan murni di `crates/research/`;
  - config berversi ber-hash `config/forecast_combination.exploratory_v0_1.toml`;
  - laporan `docs/reports/P0B-01.md`.
- **Kriteria terima:** acceptance FR-RESEARCH-21:
  - sumber tanpa definisi forecast/gerbang ditolak;
  - dua indikator satu keluarga menghasilkan satu suara;
  - data yang dibutuhkan laporan counterfactual per gerbang tercatat (laporannya sendiri di C-09).
- **Dependensi:** T0-13 (Selesai).
- **Yang tidak boleh berubah:** perilaku `IdxPullbackLimitV1` dan semua regresi.
- **Di luar scope:**
  - angka final skala forecast, ambang ABSTAIN, dan pengelompokan keluarga (OD-17);
  - strategi EWMAC (B-01/B-02);
  - bobot non-rata (P1, FR-RESEARCH-11);
  - sambungan ke runner (B-07/B-02);
  - simulasi counterfactual (C-track).

## 2. Wajib dibaca

- PRD Bab 7.6 (prinsip penggabungan bukti), `FR-RESEARCH-21`, `FR-RESEARCH-06`, `FR-RESEARCH-09`, `FR-SAKSI-05`, `OD-17`
- ARCHITECTURE Bab 9 (Research), ADR-034 (Strategy), ADR-031 (desimal), ADR-032 (config berversi)
- ROADMAP B-09, B-02, C-09
- Kode: `crates/research/src/strategy.rs`, `crates/research/src/lib.rs`, `crates/domain/src/config.rs` (pola loader ber-hash), `crates/domain/src/decision.rs`

## 3. Keputusan owner yang berlaku

1. Mengikuti PRD 7.6 apa adanya: konflik diselesaikan dengan rumus, **tanpa voting dan tanpa diskresi**.
2. Nilai yang termasuk OD-17 (skala/batas forecast, ambang ABSTAIN, daftar keluarga) dibaca dari config TOML berversi ber-hash dengan `status = exploratory_assumption_od17_open`. Tidak ada angka di kode.
3. Bobot antar-keluarga **sama rata**. Config tidak boleh berisi bobot lain sampai P1 (loader menolaknya).
4. Label Support/Conflict/Unknown bukan mekanisme keputusan. Bukti pendukung/penentang (FR-RESEARCH-06) hanya penjelasan, dan tidak boleh dilabeli probabilitas.
5. Regime hanya sebagai **pengali ukuran**, bukan pemicu entry. Di batch ini cukup sebagai field kontrak; pemakaiannya di Risk menyusul.

## 4. Pekerjaan

1. **Kontrak sumber:**
   - `SourceDeclaration { id, version, family, output: Forecast { definition, scale_min, scale_max } | Gate { rule_id } }`;
   - sumber tanpa definisi, skala tidak valid, atau keluarga tidak terdaftar → ditolak (fail-closed, beralasan).
2. **Output per evaluasi:**
   - `ForecastValue` (Decimal dalam skala, dengan `source_id`, `family`, `decision_time`);
   - `GateOutcome` (`PASS` / `REDUCE` / `BLOCK` + `rule_id` + alasan).
3. **Satu keluarga, satu suara:** beberapa forecast dari keluarga sama digabung jadi satu nilai per keluarga dengan aturan tertulis di config (mis. rata-rata), lalu dijumlah antar-keluarga dengan bobot sama rata. Pembagi = jumlah keluarga yang memberi nilai, bukan jumlah sumber.
4. **Forecast bersih → keputusan:**
   - `|net| < ambang ABSTAIN` → `ABSTAIN` dengan alasan dan snapshot (FR-RESEARCH-09);
   - selain itu arah dari tanda;
   - **gerbang diterapkan sesudahnya dan tidak ikut dijumlah:** `BLOCK` → kandidat diblokir, `REDUCE` → pengali ukuran tercatat.
5. **Catatan counterfactual:** setiap kandidat yang diblokir gerbang menyimpan forecast bersih, arah, dan gerbang penyebabnya, sehingga C-09 bisa menilai manfaat gerbang. Hanya struktur data, tanpa simulasi.
6. **Determinisme:**
   - urutan input tidak mengubah hasil;
   - hasil membawa versi + hash config;
   - tanpa jam sistem dan tanpa I/O.
7. **Regresi:** `IdxPullbackLimitV1` tetap lulus. Kalau perlu dibungkus sebagai sumber forecast, perilakunya tidak boleh berubah.

## 5. Test dan uji mutasi

Test wajib:
- tiap aturan di Bab 4;
- urutan input diacak → hasil identik;
- dua sumber satu keluarga vs satu sumber → kontribusi keluarga sama;
- gerbang `BLOCK` tidak mengubah forecast bersih yang tercatat;
- config dengan bobot tidak rata ditolak.

| # | Mutasi | Harus ditangkap oleh |
|---|---|---|
| M1 | Pembagi = jumlah sumber, bukan jumlah keluarga | Test satu keluarga satu suara |
| M2 | Gerbang ikut dijumlah ke forecast | Test gerbang sesudah forecast bersih |
| M3 | `<` ambang ABSTAIN menjadi `<=` / ambang diabaikan | Test batas ABSTAIN |
| M4 | Sumber tanpa definisi diterima | Test validasi kontrak |
| M5 | Bobot dari config dipakai walau tidak rata | Test loader |
| M6 | Kandidat diblokir tidak menyimpan data counterfactual | Test catatan counterfactual |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-RESEARCH-21 / 06 / 09 dan setiap butir PRD 7.6 dipetakan ke test | NOT RUN |
| B — Design | `domain` tanpa algoritma bisnis (tipe saja); penggabungan di `research`; ADR-031/032/034 | NOT RUN |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, M1–M6 tertangkap | NOT RUN |
| E — System | Regresi BEI, sintetis T0-17, SAKSI suite Python | NOT RUN |
| F — Evidence | Tabel kasus hitung manual vs hasil kode; tanpa angka karangan | NOT RUN |

## 7. Selesai bila

- Semua gate PASS dan semua mutasi tertangkap.
- B-09 di STATUS dan ROADMAP menjadi `Selesai`, dengan catatan bahwa angka OD-17 masih asumsi eksplorasi berlabel.
