# Milestone M-P0-A — Data Foundation

| Atribut | Nilai |
|---|---|
| Fase | P0-A |
| Status | **BERJALAN** — gerbang belum lulus; verdict audit fase P0: `BLOCKED` ([`99-verdict.md`](../../reports/phase-audit/P0/99-verdict.md)) |
| Dependensi milestone | Tidak ada (gerbang pembuka); Tahap 0 penyelarasan kode (APPROVED) dikerjakan lebih dulu ([`ROADMAP.md`](../ROADMAP.md) Bab 4.1) |
| Acuan | PRD Bab 8.1, 8.2, 8.4, 8.9, 9, 10, 13.2 · ARCHITECTURE Bab 5, 7, 8, 10.4 |

## 1. Tujuan

Membuktikan satu jalur data nyata pada masing-masing forex, saham, dan crypto di atas kontrak data universal, dan memilih satu adapter jalur mendalam berdasarkan kualitas data (PRD Bab 13.2).

## 2. MVP

Engine headless merekam data nyata minimal satu instrumen per kelas pasar (forex, saham, crypto) ke database dengan identitas berlapis, availability dan kualitas data terpisah, serta gap eksplisit; laporan validasi provider dan pilihan adapter jalur mendalam tersedia.

## 3. Requirement

- **Utama:** `FR-EVIDENCE-02`, `FR-DATA-01` s.d. `FR-DATA-06`, `FR-DATA-10`, `FR-DATA-11`, `FR-DATA-12` (desain skor kesehatan provider), `FR-DATA-14` (ukur/kumpul profil spread), `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`, `FR-EVENT-09` (ukur warm-up), `FR-PLAT-01`, `NFR-01`, `NFR-02`, `NFR-04`, `NFR-07`
- **Dependensi (bukan klaim milestone ini):** `FR-EVIDENCE-01`, `FR-EVIDENCE-03`, `FR-RESEARCH-02`

## 4. Keputusan yang harus ditutup

`OD-01` (arah owner: forex major kandidat jalur mendalam; ditutup setelah empat bukti provider), `OD-05`, `OD-06` (sumber kalender ekonomi ditutup, K-43), `OD-18` (PRD Bab 15.2); `TO-02` (padanan `TO-02` = `ADR-035` `PROPOSED`), `TO-07` (ARCHITECTURE Bab 17). Keputusan pembuka Tahap 0 sudah ditetapkan 18 Des 2026.

## 5. Entry criteria

- Keputusan di Bab 4 yang dibutuhkan jalur data yang dipilih sudah ditetapkan owner.
- Task Tahap 0 `T0-03` s.d. `T0-17` dan `T0-21` selesai (ROADMAP Bab 4.1), sehingga kode memakai kontrak data universal.

## 6. Task

ROADMAP Bab 4.2: `A-01` s.d. `A-12`. Prasyarat: Tahap 0 (Bab 4.1).

## 7. Boleh dan tidak boleh

**Boleh:**

- Membangun adapter, registry, kalender, dan Price Recorder.
- Memakai data provider berlisensi yang disimpan lokal di `data/`.
- Memakai fixture sintetis untuk test.
- Mendaftarkan instrumen sebanyak apa pun di registry.

**Tidak boleh:**

- Meng-commit data mentah atau berlisensi provider.
- Mengisi observasi yang tidak tersedia, atau mengisi gap.
- Mengklaim data rekonstruksi sebagai point-in-time.
- Membangun sinyal atau research (milik M-P0-B).
- Menulis master rules, biaya, atau profile sebagai konstanta kode.
- Menyimpan API key provider sebagai teks biasa.
- Memakai data mid-only/close-only untuk klaim fill atau hasil setelah biaya.

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables

1. Laporan validasi kandidat provider per kelas pasar: lisensi, capability declaration, semantik harga dan satuan, kelengkapan, gap, timezone/DST, availability, kualitas timestamp, biaya. Termasuk laporan kapabilitas data Exness Trader API.
2. Catatan pemilihan adapter jalur mendalam beserta bukti kualitas data dan alasan penelitian.
3. Adapter data untuk tiga jalur dengan capability declaration.
4. Registry dan Market Profile berversi untuk instrumen contoh tiga kelas.
5. Kalender/availability per venue terpilih, atau status `deferred_no_provider` eksplisit.
6. Price Recorder berjalan di engine headless untuk instrumen contoh, dengan gap tercatat.
7. Audit secret dan packaging.

## 9. PoC wajib

- PoC-01 diulang di perangkat target (A-11).
- PoC-05 kapabilitas Exness Trader API (A-04).
- PoC-08 baca-tulis bersamaan (A-11).
- PoC-10 format dan retensi rekaman tick (A-11).

## 10. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `TP-01`, `TP-02` | Contract test identitas berlapis, observasi/semantik harga, availability vs kualitas data, profile berversi, raw/normalized/derived/koreksi pada tiga jalur; dataset, rentang, hash input, versi adapter |
| `TP-06` | Hasil pemindaian secret dan daftar isi artefak |
| `TP-08` | Status kalender/event per kelas, termasuk `deferred_no_provider` |
| `FR-PLAT-01` | Uji tutup/buka UI (atau tanpa UI) tanpa gap rekaman |
| `NFR-07` | Uji putus feed menghasilkan gap eksplisit |

Setiap evidence menyebut keterbatasan point-in-time dan lisensi datasetnya.

**Jenis evidence wajib** (RULES Bab 4.1): test otomatis, contract test adapter, kasus tepi (DST, libur, gap, suspensi, data kosong), PoC, demo run engine headless.

**Bukti UI:** Tidak ada UI di milestone ini. Bukti berupa log run engine, laporan validasi, dan hasil query database.

## 11. Exit criteria

1. Tiga jalur kelas pasar memenuhi `TP-01` dan `TP-02` dengan evidence tersimpan.
2. Adapter jalur mendalam terpilih dengan catatan kualitas data.
3. `TP-06` bersih; `TP-08` terpenuhi untuk tiga kelas.

## 12. Kondisi gagal

- **BLOCKED:** provider belum dipilih atau lisensinya belum jelas; keputusan Bab 4 belum ditetapkan.
- **FAIL:** data mid-only/close-only dipakai untuk klaim fill atau setelah biaya; observasi tak tersedia diisi; listing berbeda digabung; availability dan kualitas data dicampur; gap diisi; raw/koreksi ditimpa; rekonstruksi diklaim point-in-time.
- **INCONCLUSIVE:** validasi belum mencakup tiga kelas, DST, atau periode yang cukup.

## 13. Ditunda

Replay lab penuh (`FR-DATA-08`, P1), adapter tambahan (P1.1), DuckDB/Parquet (ADR-006/007), metadata berita (`FR-DATA-09`, A-13, P1.1; K-43), sentimen berita (`FR-RESEARCH-15`, P1).

## 14. Definition of Done

- [x] Probe Dukascopy satu jam untuk empat instrumen tercatat beserta batas buktinya (bukan validasi dataset).
- [ ] Provider tiga jalur dipilih dan divalidasi; kapabilitas data Exness terverifikasi.
- [ ] Kontrak data universal diterapkan pada tiga jalur.
- [ ] Adapter jalur mendalam terpilih dengan catatan kualitas data.
- [ ] `TP-01`, `TP-02`, `TP-06`, `TP-08` terpenuhi dengan evidence tersimpan.
- [ ] Status requirement utama di ROADMAP Bab 7 diperbarui dengan rujukan evidence.
