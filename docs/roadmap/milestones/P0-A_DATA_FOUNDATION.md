# Milestone P0-A — Data Foundation

**Status Dokumen:** `BASELINE`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) (Bab 7.1, 7.5, 8, 9, 11.1, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) (Bab 6, 9, `ADR-010`, `ADR-014`–`ADR-017`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-A`
- **Name:** Data Foundation (IDX Data Integrity & Provenance)
- **Phase:** `P0-A`
- **Status:** `SAMPLE INSPECTION COMPLETE — P0-A OPEN` *(CORE IMPLEMENTATION IN PROGRESS — BELUM PASS)*
- **Dependencies:** Tidak ada (gerbang pembuka roadmap AIGES)
- **Related PRD requirements:** `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-04`, `FR-DATA-05`, `FR-DATA-06`, `FR-DATA-09`, `FR-EVENT-07`, `NFR-01`, `NFR-02`, `NFR-04`, `NFR-07`

---

## 2. Goal

Membuktikan ketersediaan, legalitas, dan integritas data pasar IDX (beserta data konteks P0 yang ditetapkan PRD) yang cukup jujur dan tervalidasi untuk dipakai eksperimen riset awal—termasuk pemisahan tegas antara keterbatasan data rekonstruksi historis dan data *forward-recorded*.

---

## 3. MVP Definition

- Satu jalur sumber data saham IDX (plus indeks IHSG sebagai market context) yang legal, dapat diakses secara konsisten, dan terdokumentasi batasan lisensi serta keterbatasan historis/PIT-nya.
- Data Contract minimum tertulis (identitas instrumen/sumber, 6 semantik timestamp, OHLCV, corporate action, suspensi, gap, karantina).
- Validasi fail-closed atas timestamp, identitas ticker, konsistensi OHLCV, missing data/gap eksplisit, anomali, suspensi, dan corporate action.
- Hasil uji empiris terverifikasi terhadap lima kelompok saham IDX: **Active**, **IPO**, **Delisted**, **Suspended**, dan **Corporate Action**.
- Mekanisme pencatatan *forward-recorded* (`Price Recorder`) yang merekam `received_at` dan `available_at` aktual tanpa mengisi gap dengan data karangan.

---

## 4. Scope

- Evaluasi sumber data IDX (8 sampel resmi live BEI telah diperiksa di [`P0-A-SAMPLE-TEST-RESULTS.md`](../../research/P0-A-SAMPLE-TEST-RESULTS.md); pertanyaan tertulis BEI/TICMI berjalan paralel) serta implementasi vertical slice Rust core headless (BEI parser, normalizer, fail-closed validator, pemisahan Ticker/ISIN, SQLite storage, provenance, dan reproducibility).
- Konteks P0 yang disederhanakan: **IHSG** (tersedia dari sampel BEI), **Top Mover IDX** (diturunkan dari data pasar yang dimiliki bila memungkinkan; tetap konteks saja), dan **Kalender Perdagangan IDX** (hari bursa/sesi/libur resmi). **Kalender Ekonomi Makro** berstatus *deferred* sampai provider terverifikasi tersedia; **Berita Metadata** bersifat *opsional P0* dan bukan blocker P0-A/P0-B.
- Definisi Data Contract minimum, klasifikasi data invalid vs suspensi vs corporate action (`FR-DATA-06`), dan skema penyimpanan awal (`Historical Market Repository` + `Price Recorder` + karantina).
- Verifikasi data regulasi resmi IDX (sesi perdagangan, hari libur, fraksi harga, batas gerak harian) dari sumber resmi, bukan dari ingatan.

---

## 5. Allowed

- Source evaluation dan korespondensi tertulis dengan provider data.
- Sample data inspection (termasuk pemeriksaan sampel ZIP resmi BEI dalam tugas evaluasi terpisah).
- Data integrity probes dan skrip verifikasi sampel terisolasi.
- Dokumentasi jujur atas keterbatasan historis, survivorship, dan *point-in-time* (PIT).
- Desain dan verifikasi *forward recording* (`Price Recorder`) sesuai keputusan arsitektur yang disetujui.

---

## 6. Prohibited

- **Dilarang mengklaim *true historical PIT*** tanpa bukti timestamp ketersediaan sumber pada masa lalu.
- **Dilarang mengklaim *survivorship completeness*** tanpa uji nyata pada emiten delisted.
- **Dilarang memulai implementasi Research Engine (P0-B)** sebelum data minimum memenuhi kontrak P0-A.
- **Dilarang mengasumsikan data gratis/publik otomatis legal** untuk penyimpanan lokal jangka panjang, penggunaan komersial, atau seluruh jenis pemakaian.
- **Dilarang mengklaim P0-A PASS** hanya karena vertical slice parser/SQLite berhasil membaca sampel BEI — risiko backfill, delisted retention, dan lisensi individu tetap terbuka hingga diverifikasi.
- **Dilarang mengisi gap perekaman** dengan data sintetis/interpolasi diam-diam atau menimpa data raw secara diam-diam.
- **Dilarang menyimpan kredensial/API key sebagai teks biasa** di repo, log, atau konfigurasi (`NFR-01`).

---

## 7. Dependencies

- Respons tertulis BEI/TICMI (berjalan paralel) untuk kelayakan lisensi individu, kedalaman backfill, dan retensi delisted historis.
- Keputusan pengguna atas sumber konteks P0 (`ADR-017`) serta `OPEN DECISION` terkait status Berita Metadata sebagai blocker P0 (`PRD Bab 15 #15`).

---

## 8. Entry Criteria

- `PRD.md` v0.5 dan `ARCHITECTURE.md` v0.4 tersedia sebagai acuan (review berjalan).
- Inventarisasi kandidat sumber data awal tersedia ([`P0-A-DATA-SOURCE-INVENTORY.md`](../../research/P0-A-DATA-SOURCE-INVENTORY.md)).
- Daftar lima kelompok kasus uji (Active, IPO, Delisted, Suspended, Corporate Action) terdefinisi.

---

## 9. Deliverables

1. Laporan inspeksi 8 sampel resmi BEI ([`P0-A-SAMPLE-TEST-RESULTS.md`](../../research/P0-A-SAMPLE-TEST-RESULTS.md) — **selesai**) dan respons tertulis BEI/TICMI (berjalan paralel).
2. Keputusan tertulis pemilihan jalur sumber data P0-A (beserta matriks keterbatasan historis/PIT yang diterima secara eksplisit).
3. Dokumen **Data Contract Minimum v0.1** (skema raw, normalized, quarantine, corporate action, suspension state, explicit gap, dan semantik 6 timestamp).
4. Bukti uji empiris 5 kelompok saham IDX pada sumber data terpilih.
5. Bukti implementasi & smoke test `Historical Market Repository` + `Price Recorder` (termasuk satu sesi IDX penuh dengan deteksi gap dan karantina fail-closed) setelah coding diotorisasi.

---

## 10. Validation and Tests

- **Uji 5 kelompok saham:** verifikasi kelengkapan OHLCV, identitas ticker, perlakuan IPO, retensi emiten delisted, representasi suspensi, dan penandaan adjusted/unadjusted pada corporate action.
- **Uji fail-closed (`FR-DATA-04`, `FR-DATA-05`, `NFR-04`):** injeksi record tanpa identitas sumber, timestamp rusak/basi, dan `bid >= ask` (bila tersedia) → wajib ditolak/dikarantina dengan alasan tercatat.
- **Uji klasifikasi (`FR-DATA-06`):** verifikasi pemisahan data cacat (karantina) vs suspensi terverifikasi (market state) vs corporate action terverifikasi (event) vs corporate action tak lengkap (tidak terverifikasi).
- **Uji keandalan perekaman (`FR-DATA-02`, `NFR-07`):** simulasi putus feed menghasilkan record gap eksplisit tanpa data pengisi sintetis; smoke test 1 sesi IDX penuh.
- **Audit keamanan & packaging (`NFR-01`, `NFR-02`):** nol secret teks biasa dan nol artefak build ganda.

---

## 11. Evidence Required

- Log dan ringkasan terverifikasi hasil uji 5 kelompok saham IDX beserta URL/sumber, tanggal akses, dan hash artefak input (atau catatan keterbatasan lisensi penyimpanan).
- Laporan uji fail-closed, karantina, dan gap recording yang dapat direproduksi.
- Catatan tertulis sumber, lisensi, dan keterbatasan PIT/survivorship untuk setiap dataset yang digunakan di P0.

---

## 12. Exit Criteria

1. Satu jalur sumber data IDX (+ IHSG context) dipilih berdasarkan bukti legalitas dan uji sampel nyata, dengan keterbatasan historis/PIT terdokumentasi eksplisit.
2. Keputusan atas sumber 3 fitur konteks P0 (`FR-EVENT-07`, `FR-DATA-09`, `FR-RESEARCH-16`) atau penyesuaian scope-nya disetujui pengguna.
3. Data Contract minimum tertulis dan tervalidasi; seluruh uji fail-closed, karantina, dan smoke test perekaman 1 sesi IDX lulus dengan bukti tercatat.
4. Nol secret teks biasa (`NFR-01`).

---

## 13. Failure Conditions

- **BLOCKED:** Belum ada respons/akses provider legal untuk historical backfill/delisted, atau keputusan pengguna atas kebijakan data/konteks P0 belum ditetapkan.
- **FAIL:** Data terkorupsi lolos ke dataset riset tanpa karantina; gap diisi diam-diam; suspensi diperlakukan sebagai perdagangan aktif tanpa penandaan; atau data rekonstruksi diklaim sebagai *true PIT* tanpa bukti.
- **INCONCLUSIVE:** Sampel uji belum mencakup kelima kelompok saham IDX atau kualitas timestamp sumber belum dapat dipastikan.

---

## 14. Deferred Work

- Bar multi-interval teragregasi penuh dan laboratorium replay runtime lintas komponen (`FR-DATA-03`, `FR-DATA-08` — P1).
- Data Forex, bid/ask per provider Forex, dan Kalender Ekonomi global (`FR-EVENT-08` — P1).
- Analytical database DuckDB (`ADR-006`) dan arsip Parquet besar (`ADR-007` — opsional).
- Analisis sentimen/reaksi berita (`FR-RESEARCH-15` — P1).

---

## 15. Definition of Done

- [x] Pemeriksaan 8 sampel resmi live BEI selesai dengan bukti faktual ([`P0-A-SAMPLE-TEST-RESULTS.md`](../../research/P0-A-SAMPLE-TEST-RESULTS.md)).
- [x] Vertical slice Rust core P0-A (BEI parser, normalizer, validator fail-closed, pemisahan Ticker/ISIN, SQLite storage, provenance, reproducibility) berjalan dan lulus uji otomatis pada sampel aktual (`9/9` tests, `clippy` bersih).
- [ ] Jalur sumber data P0-A (plus keputusan konteks P0) disetujui pengguna secara eksplisit.
- [ ] Data Contract Minimum v0.1 tertulis dan konsisten dengan `PRD.md` serta `ARCHITECTURE.md`.
- [ ] Uji 5 kelompok saham (Active, IPO, Delisted, Suspended, Corporate Action) selesai dan terdokumentasi beserta limitasi PIT/survivorship.
- [ ] Validasi fail-closed, karantina, pemisahan suspensi/corporate action, dan smoke test gap recording 1 sesi IDX lulus dengan bukti tersimpan.
- [ ] Tidak ada klaim `true PIT` atau `survivorship completeness` tanpa bukti, dan audit `NFR-01`/`NFR-02` bersih.
