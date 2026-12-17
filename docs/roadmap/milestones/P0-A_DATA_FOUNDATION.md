# Milestone P0-A — Data Foundation

**Status Dokumen:** `BASELINE LOKAL BELUM TER-COMMIT v1.7 — P0 UNIVERSAL FOUNDATION: TIERED EVIDENCE (16 Desember 2026)`  
**Acuan Utama:** [`PRD.md`](../../PRD.md) v0.12 (Bab 5, 7.0, 7.1, 7.5, 8, 9, 11.1, 13, 14) · [`ARCHITECTURE.md`](../../ARCHITECTURE.md) v0.11 (Bab 5, 6, 9, `ADR-017`, `ADR-020`–`ADR-027`) · [`ROADMAP.md`](../ROADMAP.md)

---

## 1. Milestone Identity

- **ID:** `M-P0-A`
- **Name:** Data Foundation (Global Data Integrity & Provenance)
- **Phase:** `P0-A`
- **Status:** `NOT STARTED — SAMPEL/PROBE LAMA SAJA` *(cakupan universal; provider/adapter per pasar belum dibuktikan)*
- **Dependencies:** Tidak ada (gerbang pembuka roadmap AIGES)
- **Requirement utama (matriks PRD Bab 7.8):** `FR-EVIDENCE-02`, `FR-DATA-01`, `FR-DATA-02`, `FR-DATA-03`, `FR-DATA-04`, `FR-DATA-05`, `FR-DATA-06`, `FR-DATA-09`, `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`, `NFR-01`, `NFR-02`, `NFR-04`, `NFR-07`
- **Dependensi requirement P0 (bukan klaim penyelesaian milestone ini):** `FR-EVIDENCE-01`, `FR-EVIDENCE-03`, `FR-RESEARCH-02`

---

## 2. Goal

Membuktikan satu jalur operasional nyata pada masing-masing forex, saham, dan crypto: instrumen kanonis dan listing/kontrak venue nyata terdaftar dengan metadata benar, data nyata spesifik sumber dari adapter bukan fixture kosong, Market Profile berversi, availability terpisah dari kualitas data, biaya relevan, timestamp PIT, raw/normalized/derived, gap, provenance, dan capability/keterbatasan adapter. Satu adapter dipilih berdasarkan kualitas data dan alasan penelitian sebagai jalur mendalam; contoh terpilih bukan batas produk.


NFR Tier 1 `REQUIRED` berlaku pada milestone ini. NFR Tier 2/Tier 3 dan Master/Beginner UI tidak menghalangi dimulainya P0-A; pengukuran workload awal boleh berjalan paralel tanpa target numerik karangan (`ADR-027`).

---

## 3. MVP Definition

- Registry universal dan satu jalur data nyata yang legal/terdokumentasi batas lisensi/PIT-nya untuk masing-masing forex, saham, dan crypto; provider/instrumen contoh dipilih berdasarkan bukti kualitas data dan alasan penelitian.
- Observasi historis spesifik sumber yang dapat diaudit sesuai capability adapter; bid/ask hanya bila disediakan. Dataset mid-only/close-only tidak cukup untuk klaim fill/hasil setelah biaya tanpa transformasi dan asumsi eksplisit.
- Data Contract universal tertulis (`ADR-026`): kelas pasar, instrumen kanonis vs listing/kontrak venue, venue/provider/simbol provider, mata uang harga/penyelesaian, identitas eksternal; observasi/semantik harga/satuan; `null` vs `not_applicable`; availability vs kualitas data; Market Profile `valid_from`/`valid_to` + recorded time; raw/normalized/derived dan koreksi berelasi; PIT; capability/keterbatasan adapter.
- Validasi fail-closed atas timestamp PIT, identitas berlapis, semantik harga/satuan, konsistensi bid/ask bila disediakan, crossed/locked quote, spread abnormal, missing data/gap/provider unavailable eksplisit, dan anomali; ketiadaan observasi yang memang tidak disediakan membatasi klaim, bukan diisi estimasi.
- Kalender/availability per pasar/venue/instrumen sebagai sumber Event Gate; berita metadata konteks dan bukan input sinyal sebelum terbukti.
- Mekanisme pencatatan *forward-recorded* (`Price Recorder`) yang merekam `received_at` dan `available_at` aktual tanpa mengisi gap dengan data karangan.

Status bukti awal: sampel/probe lama hanya contoh akses/validasi terbatas, bukan validasi dataset, lisensi, kelengkapan, gap, atau PASS untuk pasar/provider mana pun.

---

## 4. Scope

- Evaluasi/validasi kandidat sumber data forex, saham global, dan crypto atas lisensi, kelengkapan, gap, timezone/DST, kalender/availability, dan kualitas harga/biaya untuk instrumen yang diprioritaskan.
- Penerapan Data Contract universal, klasifikasi availability vs kualitas data (`FR-DATA-06`), bar multi-timeframe berperiode/basis/satuan dari rekaman yang sama (`FR-DATA-03`), serta skema raw/normalized/derived/koreksi/karantina (`Historical Market Repository` + `Price Recorder`).
- Kalender/availability per pasar/venue/instrumen sebagai sumber Event Gate; berita metadata konteks dan bukan input sinyal sebelum terbukti.
- Pekerjaan lama termasuk IDX dan empat instrumen sampel dipertahankan sebagai contoh/fondasi; tidak dibuang, tidak dinyatakan PASS, dan tidak membatasi cakupan.

---

## 5. Allowed

- Source evaluation dan korespondensi tertulis dengan provider data.
- Sample data inspection dan probe provider global yang terdokumentasi batasnya.
- Data integrity probes dan skrip verifikasi sampel terisolasi.
- Dokumentasi jujur atas keterbatasan historis, survivorship, dan *point-in-time* (PIT).
- Desain dan verifikasi *forward recording* (`Price Recorder`) sesuai keputusan arsitektur yang disetujui.

---

## 6. Prohibited

- **Dilarang mengklaim *true historical PIT*** tanpa bukti timestamp ketersediaan sumber pada masa lalu.
- **Dilarang mengklaim kelengkapan dataset global** dari probe satu jam atau sampel pendek tanpa audit gap/kelengkapan per instrumen dan periode.
- **Dilarang memulai implementasi Research Engine (P0-B)** sebelum data minimum memenuhi kontrak P0-A.
- **Dilarang mengasumsikan data gratis/publik otomatis legal** untuk penyimpanan lokal jangka panjang, penggunaan komersial, atau seluruh jenis pemakaian.
- **Dilarang mengklaim P0-A PASS** hanya karena sampel/probe lama berhasil; provider/adapter, lisensi, kelengkapan, gap, timezone/DST, availability, dan kualitas data/biaya per pasar tetap terbuka hingga diverifikasi.
- **Dilarang mengisi gap perekaman** dengan data sintetis/interpolasi diam-diam, mengestimasi observasi tak tersedia seolah data asli, menimpa raw/normalized lama, atau menggabung listing underlying sama sebagai instrumen/harga/likuiditas identik.
- **Dilarang menyimpan kredensial/API key sebagai teks biasa** di repo, log, atau konfigurasi (`NFR-01`).

---

## 7. Dependencies

- Keputusan pengguna atas provider final data global dan penerimaan tertulis keterbatasan dataset/lisensi.
- Keputusan prioritas provider kalender/berita/discovery per pasar

---

## 8. Entry Criteria

- `PRD.md` v0.12 dan `ARCHITECTURE.md` v0.11 tersedia sebagai acuan universal-market.
- Registry universal dan kriteria prioritas/kesiapan adapter tertulis; tidak ada pair/instrumen terkunci.

---

## 9. Deliverables

1. Laporan validasi kandidat provider/adapter per kelas (lisensi, capability/keterbatasan, observasi/semantik harga/satuan, kelengkapan, gap, timezone/DST, availability, timestamp PIT, kualitas data/biaya); sampel/probe lama dicatat sebagai bukti awal terbatas, bukan batas instrumen.
2. Keputusan tertulis prioritas jalur sumber data/adapter P0-A berdasarkan kesiapan dan alasan penelitian
3. Bukti penerapan **Data Contract universal** (`ADR-026`) pada jalur tiga kelas: identitas berlapis, observasi/semantik harga, availability vs kualitas data, profil berversi, raw/normalized/derived/koreksi/karantina, PIT, dan capability adapter.
4. Dataset multi-timeframe tervalidasi dan kalender/availability relevan per pasar/instrumen atau status `deferred_no_provider` eksplisit.
5. Bukti implementasi & smoke test `Historical Market Repository` + `Price Recorder` pada jendela sesi global setelah coding diotorisasi.

---

## 10. Validation and Tests

- **Uji lintas kelas pasar:** registry instrumen kanonis vs listing/venue, identitas eksternal/mata uang, observasi/semantik harga/satuan, Market Profile berversi, availability vs kualitas data, libur/halt/maintenance/reopen, gap/provider unavailable, biaya/spread bila relevan, raw/normalized/derived/koreksi, PIT, dan capability adapter untuk contoh forex, saham dari bursa berbeda, dan crypto yang diprioritaskan.
- **Uji fail-closed (`FR-DATA-04`, `FR-DATA-05`, `NFR-04`):** record tanpa identitas berlapis, timestamp/semantik harga/satuan rusak, data stale untuk klaim terkait, `bid >= ask` bila quote disediakan, dan dataset mid-only/close-only untuk klaim fill/setelah biaya wajib ditolak/dikarantina atau ditandai tidak cukup; `null` dan `not_applicable` dibedakan.
- **Uji klasifikasi (`FR-DATA-06`):** availability `OPEN`/`CLOSED`/`HOLIDAY`/`HALT/SUSPENDED`/`MAINTENANCE`/`REOPENING` dipisah dari kualitas `FRESH`/`DELAYED`/`STALE`/`GAP`/`INVALID`/`QUARANTINED`/`PROVIDER_UNAVAILABLE`; koreksi menjadi record baru berelasi.
- **Uji bar dan perekaman (`FR-DATA-02`, `FR-DATA-03`, `NFR-07`):** agregasi multi-timeframe dari rekaman sama cocok dengan agregasi manual; putus feed menghasilkan gap eksplisit tanpa data sintetis.
- **Audit keamanan & packaging (`NFR-01`, `NFR-02`):** nol secret teks biasa dan nol artefak build ganda.

---

## 11. Evidence Required

- Log dan ringkasan terverifikasi validasi dataset tiga kelas beserta identitas berlapis, sumber/provider/venue, capability/keterbatasan adapter, observasi/semantik harga/satuan, tanggal akses, rentang, availability/kualitas data, timestamp PIT, gap, relasi raw/normalized/derived/koreksi, dan hash artefak input (atau catatan keterbatasan lisensi penyimpanan).
- Laporan uji fail-closed, karantina, dan gap recording yang dapat direproduksi.
- Catatan tertulis sumber, lisensi, dan keterbatasan PIT/survivorship untuk setiap dataset yang digunakan di P0.

---

## 12. Exit Criteria

1. Tiga jalur kelas pasar mempunyai instrumen kanonis/listing nyata, metadata benar, data adapter nyata spesifik sumber, availability vs kualitas data, Market Profile berversi, PIT, capability/keterbatasan, dan provenance raw/normalized/derived yang dapat ditelusuri; satu adapter mendalam dipilih berdasarkan bukti kualitas data/alasan penelitian, bukan kemudahan semata.
2. Kalender global relevan per instrumen tersedia dari provider terverifikasi atau status `deferred_no_provider` diterima eksplisit dengan konsekuensi fail-closed sesuai kontrak, tanpa `LOCKOUT` otomatis; Berita Metadata tetap opsional dan bukan input sinyal.
3. Data Contract universal diterapkan dan tervalidasi pada tiga jalur; uji identitas/semantik harga, fail-closed, karantina, koreksi berelasi, agregasi multi-timeframe, PIT, dan smoke test perekaman/availability vs kualitas data lulus dengan bukti tercatat.
4. Nol secret teks biasa (`NFR-01`).

---

## 13. Failure Conditions

- **BLOCKED:** Provider final belum dipilih/divalidasi atau keputusan pengguna atas keterbatasan dataset/kalender belum ditetapkan.
- **FAIL:** Data terkorupsi/mid-only/close-only lolos sebagai bukti fill/setelah biaya; observasi tak tersedia diestimasi; listing underlying sama digabung; availability dan kualitas data dicampur; gap diisi diam-diam; raw/koreksi ditimpa; crossed quote diperlakukan valid; atau data rekonstruksi diklaim *true PIT* tanpa bukti.
- **INCONCLUSIVE:** Validasi belum mencakup jalur tiga kelas, availability/DST, dan periode yang cukup atau identitas/semantik harga/satuan/timestamp PIT/capability adapter belum dapat dipastikan.

---

## 14. Deferred Work

- Bar multi-interval teragregasi penuh dan laboratorium replay runtime lintas komponen (`FR-DATA-03`, `FR-DATA-08` — P1).
- Pendalaman adapter pasar/venue berikutnya berdasarkan kesiapan; IDX hanya salah satu contoh bursa saham.
- Analytical database DuckDB (`ADR-006`) dan arsip Parquet besar (`ADR-007` — opsional).
- Analisis sentimen/reaksi berita (`FR-RESEARCH-15` — P1).

---

## 15. Definition of Done

- [x] Probe awal Dukascopy satu jam untuk empat instrumen tercatat dengan batas buktinya (bukan validasi dataset).
- [ ] Provider/adapter jalur tiga kelas dipilih dan divalidasi lisensi, capability/keterbatasan, observasi/semantik harga/satuan, kelengkapan, gap, timezone/DST, availability, dan timestamp PIT-nya.
- [ ] Data Contract universal dan profil khusus kelas pasar diterapkan pada jalur tiga kelas dan konsisten dengan `PRD.md` v0.12, `ARCHITECTURE.md` v0.11, serta `ADR-026`.
- [ ] Dataset nyata dan kalender/availability satu jalur forex, satu jalur saham, dan satu jalur crypto tersedia; adapter mendalam terpilih dengan catatan kualitas data.
- [ ] Validasi identitas/semantik harga, fail-closed, karantina, koreksi berelasi, agregasi multi-timeframe, PIT, dan smoke test gap/availability vs kualitas data lulus dengan bukti tersimpan.
- [ ] Tidak ada klaim `true PIT`, kelengkapan dataset, atau PASS dari probe satu jam; audit `NFR-01`/`NFR-02` bersih.
