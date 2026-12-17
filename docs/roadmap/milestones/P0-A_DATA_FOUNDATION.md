# Milestone M-P0-A — Data Foundation

| Atribut | Nilai |
|---|---|
| Fase | P0-A |
| Status | **NOT STARTED** — sampel/probe lama saja |
| Dependensi milestone | Tidak ada (gerbang pembuka); Tahap 0 penyelarasan kode diusulkan lebih dulu ([`ROADMAP.md`](../ROADMAP.md) Bab 3.1) |
| Acuan | PRD Bab 8.1, 8.2, 8.4, 8.9, 9, 10, 13.2 · ARCHITECTURE Bab 5, 7, 8, 10.4 |

## 1. Tujuan

Membuktikan satu jalur data nyata pada masing-masing forex, saham, dan crypto di atas kontrak data universal, dan memilih satu adapter jalur mendalam berdasarkan kualitas data (PRD Bab 13.2).

## 2. Requirement

- **Utama:** `FR-EVIDENCE-02`, `FR-DATA-01` s.d. `FR-DATA-06`, `FR-DATA-09` (opsional), `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`, `FR-PLAT-01`, `NFR-01`, `NFR-02`, `NFR-04`, `NFR-07`
- **Dependensi (bukan klaim milestone ini):** `FR-EVIDENCE-01`, `FR-EVIDENCE-03`, `FR-RESEARCH-02`

## 3. Keputusan yang harus ditutup

`OD-01`, `OD-05`, `OD-06`, `OD-14`, `OD-18` (PRD Bab 15.2); `TO-02` (ARCHITECTURE Bab 17). Tahap 0 membutuhkan `TO-01`.

## 4. Entry criteria

- Keputusan di Bab 3 yang dibutuhkan jalur data yang dipilih sudah ditetapkan owner.
- Bila owner menyetujui Tahap 0: langkah 0.1–0.4, 0.6, 0.7 selesai, sehingga kode memakai kontrak data universal.

## 5. Deliverables

1. Laporan validasi kandidat provider per kelas pasar: lisensi, capability declaration, semantik harga dan satuan, kelengkapan, gap, timezone/DST, availability, kualitas timestamp, biaya. Termasuk laporan kapabilitas data Exness Trader API.
2. Catatan pemilihan adapter jalur mendalam beserta bukti kualitas data dan alasan penelitian.
3. Adapter data untuk tiga jalur dengan capability declaration.
4. Registry dan Market Profile berversi untuk instrumen contoh tiga kelas.
5. Kalender/availability per venue terpilih, atau status `deferred_no_provider` eksplisit.
6. Price Recorder berjalan di engine headless untuk instrumen contoh, dengan gap tercatat.
7. Audit secret dan packaging.

## 6. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `TP-01`, `TP-02` | Contract test identitas berlapis, observasi/semantik harga, availability vs kualitas data, profile berversi, raw/normalized/derived/koreksi pada tiga jalur; dataset, rentang, hash input, versi adapter |
| `TP-06` | Hasil pemindaian secret dan daftar isi artefak |
| `TP-08` | Status kalender/event per kelas, termasuk `deferred_no_provider` |
| `FR-PLAT-01` | Uji tutup/buka UI (atau tanpa UI) tanpa gap rekaman |
| `NFR-07` | Uji putus feed menghasilkan gap eksplisit |

Setiap evidence menyebut keterbatasan point-in-time dan lisensi datasetnya.

## 7. Exit criteria

1. Tiga jalur kelas pasar memenuhi `TP-01` dan `TP-02` dengan evidence tersimpan.
2. Adapter jalur mendalam terpilih dengan catatan kualitas data.
3. `TP-06` bersih; `TP-08` terpenuhi untuk tiga kelas.

## 8. Kondisi gagal

- **BLOCKED:** provider belum dipilih atau lisensinya belum jelas; keputusan Bab 3 belum ditetapkan.
- **FAIL:** data mid-only/close-only dipakai untuk klaim fill atau setelah biaya; observasi tak tersedia diisi; listing berbeda digabung; availability dan kualitas data dicampur; gap diisi; raw/koreksi ditimpa; rekonstruksi diklaim point-in-time.
- **INCONCLUSIVE:** validasi belum mencakup tiga kelas, DST, atau periode yang cukup.

## 9. Ditunda

Replay lab penuh (`FR-DATA-08`, P1), adapter tambahan (P1.1), DuckDB/Parquet (ADR-006/007), sentimen berita (`FR-RESEARCH-15`, P1).

## 10. Definition of Done

- [x] Probe Dukascopy satu jam untuk empat instrumen tercatat beserta batas buktinya (bukan validasi dataset).
- [ ] Provider tiga jalur dipilih dan divalidasi; kapabilitas data Exness terverifikasi.
- [ ] Kontrak data universal diterapkan pada tiga jalur.
- [ ] Adapter jalur mendalam terpilih dengan catatan kualitas data.
- [ ] `TP-01`, `TP-02`, `TP-06`, `TP-08` terpenuhi dengan evidence tersimpan.
- [ ] Status requirement utama di ROADMAP Bab 5 diperbarui dengan rujukan evidence.
