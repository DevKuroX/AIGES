# Roadmap — AIGES

## Kontrol Dokumen

| Atribut | Nilai |
|---|---|
| Versi | 1.10 |
| Status | **LOCKED** — baseline dokumen v1 ([`RULES.md`](../RULES.md) Bab 9). Isi backlog, PoC, dan urutan terkunci; kolom status dan evidence tetap diperbarui tanpa membuka kunci |
| Tanggal | 18 Desember 2026 |
| Mengikuti | [`PRD.md`](../PRD.md) v0.13 (APPROVED), [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.13 |
| Aturan kerja | [`RULES.md`](../RULES.md) |

### Porsi dokumen

Roadmap berisi **apa yang dikerjakan, dalam urutan apa, dan sejauh mana**:

- daftar kerja (backlog) dari fondasi, core, UI/UX, sampai produksi live, lengkap dengan prioritas, ukuran, dan dependensi;
- PoC wajib yang harus dibuktikan sebelum keputusan teknis atau fase tertentu;
- posisi proyek saat ini dan traceability requirement ke pemilik implementasi dan milestone.

Requirement, gerbang bukti, dan aturan progresi didefinisikan di PRD (Bab 12–13). Desain teknis ada di ARCHITECTURE. Rincian per fase (MVP, aturan boleh/tidak boleh, deliverable, validasi) ada di [`milestones/`](milestones/).

---

## 1. Posisi Proyek Saat Ini

Per 18 Desember 2026, berdasarkan dokumen dan audit kode ([`dev-notes/2026-12-18-codebase-audit.md`](../dev-notes/2026-12-18-codebase-audit.md)):

| Area | Status | Dasar |
|---|---|---|
| Dokumentasi | **Terkunci** sebagai baseline dokumen v1 (RULES Bab 9): PRD v0.13, ARCHITECTURE v0.13, ROADMAP v1.10, milestone, design.md v0.2. ADR-030 s.d. ADR-034 dan ADR-037 diterima owner 18 Des 2026; ADR-029, ADR-035, ADR-036 tetap `PROPOSED` sebagai gerbang P0-A/P1/P2 | Repository |
| Kode | Vertical slice eksploratif IDX: ingest BEI, research pullback IDX, Risk/Event, SAKSI, ledger. Build bersih, 21 test lulus | Audit kode |
| Kesesuaian kode dengan kontrak universal | **Belum sesuai** (19 kesenjangan, 9 tinggi). Kode berstatus legacy pra-penyelarasan; setiap kesenjangan dipetakan ke satu task backlog (RULES Bab 9.3) | Audit kode |
| Tahap 0 | **BERJALAN**: rencana disetujui dan perintah coding diberikan owner 18 Des 2026 | Bab 4.1 |
| P0-A s.d. P0-D, P1, P2 | NOT STARTED | — |
| PoC | PoC-01 dan PoC-09 sebagian (hasil sandbox); lainnya belum | Bab 6 |

Kode lama bukan bukti milestone mana pun dan tidak membuat gerbang lulus.

---

## 2. Urutan Fase

```text
Tahap 0 Penyelarasan kode (APPROVED, menunggu perintah coding)
  └──> P0-A Data Foundation
         └──> P0-B Research Baseline
                └──> P0-C SAKSI (Technical PASS + Simulation Assumption Validity)
                       └──> P0-D Statistical Evaluation (PASS / INCONCLUSIVE / FAIL)
                              └──> P1 Expansion (P1.1 → P1.5; termasuk Engine API dan UI)
                                     └──> P2 Execution (demo → canary → live, distribusi binary)
```

Gerbang dan aturan progresi: PRD Bab 12–13. Tidak ada fase yang terbuka hanya karena dokumen selesai atau kode berhasil dikompilasi.

---

## 3. Cara Membaca Backlog

### 3.1 Prioritas

| Prioritas | Arti |
|---|---|
| **Critical** | Memblokir gerbang fase berikutnya, atau menyangkut keselamatan modal, data, atau kredensial |
| **High** | Wajib untuk exit milestone, tetapi tidak memblokir task lain |
| **Medium** | Dibutuhkan di milestone, dapat dikerjakan paralel |
| **Low** | Perapian atau peningkatan; dapat ditunda tanpa menghalangi exit |

### 3.2 Ukuran (tingkat kesulitan)

| Ukuran | Arti |
|---|---|
| **S** | Perubahan terlokalisasi di satu modul; satu PR kecil |
| **M** | Beberapa modul atau satu kontrak baru; beberapa PR |
| **L** | Menyentuh banyak crate atau kontrak inti; dikerjakan sendiri sebagai satu paket kerja |
| **XL** | Terlalu besar untuk satu paket kerja; **wajib dipecah** sebelum dimulai |

### 3.3 Aturan pengerjaan

1. Task **Critical** atau **L** dikerjakan sendiri dalam PR terpisah, dengan review owner.
2. Beberapa task **S/Low/Medium** yang terkait boleh digabung dalam satu PR.
3. Task **XL** tidak boleh dimulai sebelum dipecah menjadi task S/M/L.
4. Task tidak dimulai sebelum semua dependensinya `Selesai`.
5. Task yang membutuhkan keputusan owner (`OD-*`, `TO-*`) berstatus `Menunggu keputusan` sampai keputusan ditetapkan.
6. Status task: `Belum mulai`, `Berjalan`, `Menunggu keputusan`, `Terhalang`, `Selesai`. `Selesai` hanya dengan evidence yang disebut di milestone terkait.

---

## 4. Backlog

### 4.1 Tahap 0 — Penyelarasan kode (APPROVED — rencana disetujui owner 18 Des 2026; coding menunggu perintah owner)

Menyelaraskan kode IDX yang ada dengan kontrak universal sebelum P0-A, agar P0-A menambah kemampuan tanpa menulis ulang fondasi. Tidak menambah requirement atau fitur baru. Kode kesenjangan `G-*` merujuk dev note audit.

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| T0-01 | Putuskan ADR-030 s.d. ADR-034 dan ADR-037, serta `TO-03` | Critical | S | — | `TO-01`, `TO-03` | Selesai |
| T0-02 | PoC-01 throughput rekaman tick | High | S | — | PoC-01 | Berjalan |
| T0-03 | `domain`: identitas berlapis (instrumen kanonis, listing, venue, provider) | Critical | L | T0-01 | G-01, G-19; ADR-026 | Selesai — build, test, clippy bersih; 3 uji mutasi; round-trip storage (PR #9, #10). Ingest BEI end-to-end belum teruji, dilacak di `T0-17` |
| T0-04 | `domain`: observasi, semantik harga, basis bar, jenis volume | Critical | M | T0-03 | G-02 | Belum mulai |
| T0-05 | `domain`: enum `Availability` dan `DataQuality` terpisah | Critical | S | T0-03 | G-03 | Belum mulai |
| T0-06 | `domain` + `saksi-stats`: arah short | High | M | T0-03 | G-04, G-19 | Belum mulai |
| T0-07 | `domain`: timestamp lengkap bertipe UTC (`decision_time`, `recorded_at`) | High | M | T0-03 | G-14, G-19; ADR-024 | Selesai — timestamp UTC bertipe, `point_in_time`, `decision_time`, round-trip storage, 1 uji mutasi (PR #10). Ingest BEI end-to-end dilacak di `T0-17` |
| T0-08 | Tipe desimal untuk harga, lot, dan uang di semua crate | Critical | L | T0-03 | G-13; ADR-031 | Belum mulai |
| T0-09 | Market Profile sebagai spesifikasi; nilai teramati jadi derived | Medium | S | T0-03 | G-15 | Belum mulai |
| T0-10 | Loader konfigurasi TOML berversi ber-hash; master rules dari konfigurasi; alokasi sebagai batas margin | Critical | M | T0-08 | G-10; ADR-032 | Belum mulai |
| T0-11 | Model biaya universal (spread bid/ask, komisi per lot, swap) dari konfigurasi | High | M | T0-10 | G-05 | Belum mulai |
| T0-12 | Trait `MarketDataAdapter` + capability declaration; parser BEI menjadi adapter pertama | High | M | T0-04, T0-05 | G-07; ADR-033 | Belum mulai |
| T0-13 | Trait `Strategy` + registry; pullback IDX di belakang trait; TP dari struktur | High | M | T0-04, T0-10 | G-09, G-11; ADR-034 | Belum mulai |
| T0-14 | Market Clock dari kalender di database | High | M | T0-05, T0-15 | G-06 | Belum mulai |
| T0-15 | Skema SQLite universal dengan migrasi berversi | High | L | T0-03 s.d. T0-07, T0-21 | G-16; ADR-037 | Belum mulai |
| T0-16 | Engine host: job runner, kontrak job/report, mode daemon | High | L | T0-15 | G-08; ADR-024, ADR-028 | Belum mulai |
| T0-17 | Fixture sintetis untuk test end-to-end tanpa data provider | Medium | S | T0-12 | G-18 | Belum mulai |
| T0-18 | PoC-02 build engine Windows dan jalan sebagai Windows Service | High | S | T0-16 | PoC-02 | Belum mulai |
| T0-19 | PoC-03 build core untuk target Android | Medium | S | T0-08 | PoC-03 | Belum mulai |
| T0-20 | CI otomatis: build, test, clippy | Medium | S | — | RULES Bab 4 | Belum mulai |
| T0-21 | PoC-09 migrasi SQLite buatan sendiri | High | S | T0-01 | PoC-09; ADR-037, `TO-03` | Berjalan |

### 4.2 P0-A — Data Foundation

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| A-01 | Validasi provider forex (lisensi, bid/ask, gap, DST, biaya) | Critical | M | Tahap 0 | `OD-05`, `FR-DATA-01` | Belum mulai |
| A-02 | Validasi venue/provider crypto | Critical | M | Tahap 0 | `OD-05` | Belum mulai |
| A-03 | Validasi provider saham, termasuk lisensi BEI/TICMI | Critical | M | Tahap 0 | `OD-05` | Belum mulai |
| A-04 | PoC-05 kapabilitas data dan eksekusi Exness Trader API | High | M | — | PoC-05, `OD-05` | Belum mulai |
| A-05 | Pilih instrumen contoh dan adapter jalur mendalam | Critical | S | A-01 s.d. A-04 | `OD-01`, `FR-EVIDENCE-03` | Menunggu keputusan |
| A-06 | Adapter forex | High | L | A-01, T0-12 | `FR-EVIDENCE-01`, `FR-DATA-01` | Belum mulai |
| A-07 | Adapter crypto | High | L | A-02, T0-12 | `FR-EVIDENCE-01` | Belum mulai |
| A-08 | Adapter saham divalidasi ulang di kontrak universal | High | M | A-03, T0-12 | `FR-EVIDENCE-01` | Belum mulai |
| A-09 | Registry dan Market Profile berversi tiga kelas | High | M | A-06 s.d. A-08 | `FR-RESEARCH-01`, `FR-EVIDENCE-02` | Belum mulai |
| A-10 | Kalender/availability per venue atau `deferred_no_provider` | High | M | T0-14 | `FR-EVENT-01`, `07`, `08`; `OD-06` | Belum mulai |
| A-11 | Price Recorder di engine daemon dengan deteksi gap; ulang PoC-01 dan PoC-08 di perangkat target | Critical | L | T0-16, A-06 s.d. A-08 | `FR-DATA-02`, `FR-PLAT-01`, `NFR-07` | Belum mulai |
| A-12 | Audit secret dan packaging | Medium | S | — | `NFR-01`, `NFR-02` | Belum mulai |
| A-13 | Metadata berita (opsional) | Low | S | A-09 | `FR-DATA-09`, `OD-14` | Belum mulai |

### 4.3 P0-B — Research Baseline

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| B-01 | Spesifikasi tertulis 1–2 strategi awal, dikunci versinya | Critical | M | M-P0-A | `OD-17`, `FR-RESEARCH-05` | Menunggu keputusan |
| B-02 | Implementasi strategi awal di registry | High | M | B-01, T0-13 | `FR-RESEARCH-04`, `06`, `07` | Belum mulai |
| B-03 | Market Discovery: snapshot prioritas/non-prioritas, Top Mover, evaluasi | High | L | A-09 | `FR-RESEARCH-02`, `16`, `17` | Belum mulai |
| B-04 | Risk Tier 1: sizing desimal, batas margin, net RR, TP setelah biaya | Critical | M | T0-10, T0-11 | `FR-RISK-01` s.d. `06`, `09`, `15`; `OD-03` | Belum mulai |
| B-05 | Event Gate per profile | High | M | A-10 | `FR-EVENT-02`, `03`, `05` | Belum mulai |
| B-06 | Trade Proposal hipotetis dan data Signal Card per akun | Medium | M | B-04 | `FR-UX-01` | Belum mulai |
| B-07 | Job research per kelas pasar; registry tim/peran | High | M | T0-16 | `FR-BOT-01`, `02`, `04`, `05` | Belum mulai |
| B-08 | Validator anti-lookahead, dedup, umur sinyal | High | S | B-02 | `FR-RESEARCH-04`, `10` | Belum mulai |

### 4.4 P0-C — SAKSI

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| C-01 | Fill berbasis sisi bid/ask, latency, dan model fill data bar | Critical | L | M-P0-B | `SAKSI-C01`, `C02`, `C03`; `OD-15`; G-12 | Menunggu keputusan |
| C-02 | Portfolio simulation minimum | High | M | C-01 | `SAKSI-C12` | Belum mulai |
| C-03 | Integritas ledger dua arah dan rekonstruksi independen | High | M | C-01 | `FR-SAKSI-06`, `07`; `TP-07` | Belum mulai |
| C-04 | Suite oracle, mutation test, sensitivity sweep | Critical | L | C-01, C-02 | `TP-04`, `TP-05`, `SAV-03` | Belum mulai |
| C-05 | Laporan Technical PASS dan Simulation Assumption Validity terpisah | High | S | C-03, C-04 | `TP-01` s.d. `TP-10`, `SAV-01` s.d. `03` | Belum mulai |
| C-06 | Evidence operasional dua kelas non-mendalam | High | M | C-03 | `FR-EVIDENCE-04`, `TP-09` | Belum mulai |

### 4.5 P0-D — Statistical Evaluation

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| D-01 | Owner menetapkan angka ambang statistik | Critical | S | — | `OD-08` | Menunggu keputusan |
| D-02 | Protokol pra-registrasi terkunci dan trial registry | Critical | M | M-P0-C, D-01 | `FR-SAKSI-08`, `SP-03` | Belum mulai |
| D-03 | Block bootstrap, walk-forward, koreksi multiple testing | Critical | L | D-02 | `SP-01` s.d. `SP-08`; G-17 | Belum mulai |
| D-04 | Laporan statistik dan keputusan PASS/INCONCLUSIVE/FAIL | High | M | D-03 | `FR-EVIDENCE-03` | Belum mulai |

### 4.6 P1 — Expansion

Gelombang P1 berukuran XL dan **wajib dipecah menjadi task** saat P1 dibuka. Requirement per gelombang ada di Bab 8.

| ID | Epic | Prioritas | Ukuran | Dependensi | Status |
|---|---|---|---|---|---|
| P1-E1 | P1.1 Adapter coverage | High | XL | M-P0-D | Belum mulai |
| P1-E2 | P1.2 Research expansion: lifecycle, strategy library, Strategy Builder, router | High | XL | M-P0-D | Belum mulai |
| P1-E3 | P1.3 Calibration, evidence, drift, fitur pembeda | Medium | XL | M-P0-D | Belum mulai |
| P1-E4 | P1.4 Engine API, client Tauri (Windows, Linux, Android), UI/UX, mode pengguna; PoC-04 lebih dulu | High | XL | M-P0-D, PoC-04 | Belum mulai |
| P1-E5 | P1.5 Dry-run safety | Critical | XL | P1-E4 | Belum mulai |

### 4.7 P2 — Execution dan produksi

| ID | Epic | Prioritas | Ukuran | Dependensi | Status |
|---|---|---|---|---|---|
| P2-E1 | Adapter Exness Trader API dan state machine order | Critical | XL | P1-E5, PoC-05 | Belum mulai |
| P2-E2 | Bridge MT4/MT5 (opsional) | Medium | XL | P2-E1, PoC-06, PoC-07 | Belum mulai |
| P2-E3 | Level otomasi L2–L3 dan full-auto Beginner | High | XL | P2-E1 | Belum mulai |
| P2-E4 | Server lisensi, rilis bertanda tangan, EULA | High | XL | P1-E4, `OD-20` | Belum mulai |
| P2-E5 | Demo → canary → live dengan otorisasi owner per tahap | Critical | XL | P2-E1, P2-E3 | Belum mulai |

---

## 5. Milestone

| Milestone | Fase | Dokumen | Status |
|---|---|---|---|
| M-P0-A | Data Foundation | [`P0-A_DATA_FOUNDATION.md`](milestones/P0-A_DATA_FOUNDATION.md) | NOT STARTED |
| M-P0-B | Research Baseline | [`P0-B_RESEARCH_BASELINE.md`](milestones/P0-B_RESEARCH_BASELINE.md) | NOT STARTED |
| M-P0-C | SAKSI Simulator | [`P0-C_SAKSI_SIMULATOR.md`](milestones/P0-C_SAKSI_SIMULATOR.md) | NOT STARTED |
| M-P0-D | Statistical Evaluation | [`P0-D_STATISTICAL_EVALUATION.md`](milestones/P0-D_STATISTICAL_EVALUATION.md) | NOT STARTED |
| M-P1 | Expansion (P1.1–P1.5) | [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md) | NOT STARTED |
| M-P2 | Execution | [`P2_EXECUTION.md`](milestones/P2_EXECUTION.md) | NOT STARTED |

---

## 6. PoC Wajib

PoC menjawab pertanyaan teknis dengan data, sebelum keputusan atau fase yang bergantung padanya. Hasil PoC disimpan di `research/poc/<nama>/` dengan metode, lingkungan, hasil, keterbatasan, dan kriteria lulus. PoC yang hanya dijalankan di sandbox berstatus `Sebagian` sampai diulang di perangkat target owner.

| ID | Pertanyaan | Metode | Kriteria lulus | Dibutuhkan sebelum | Status |
|---|---|---|---|---|---|
| PoC-01 | Apakah SQLite cukup untuk merekam tick tanpa format biner khusus? | Tulis 2 juta tick bid/ask: SQLite WAL per batch vs file biner append ([`research/poc/tick-recording/`](../../research/poc/tick-recording/README.md)) | Throughput SQLite batch ≥ 10× beban puncak terukur di perangkat target | A-11 | Sebagian — sandbox: 388.413 tick/detik (batch 1000) vs perkiraan puncak 1.000–4.000 |
| PoC-02 | Apakah engine dapat di-build dan berjalan sebagai Windows Service? | Build `x86_64-pc-windows-msvc`, instal sebagai service, restart OS | Engine kembali berjalan setelah restart tanpa login pengguna | T0-18, FR-PLAT-03 | Belum mulai |
| PoC-03 | Apakah core dapat di-build untuk Android? | Build crate core untuk `aarch64-linux-android`, jalankan test di emulator/perangkat | Build dan test core lulus | T0-19, `OD-16` | Belum mulai |
| PoC-04 | Apakah client Tauri 2 Android dapat terhubung ke engine dan menerima notifikasi? | Aplikasi Tauri minimal: koneksi Engine API ke engine di PC/VPS, event stream, notifikasi | Koneksi TLS + token berhasil; notifikasi diterima saat aplikasi di latar belakang | P1-E4 | Belum mulai |
| PoC-05 | Apa kapabilitas nyata Exness Trader API? | Akun uji yang disetujui owner: kedalaman riwayat candle, ketersediaan bid/ask, order type, rate limit, event stream, akses demo | Laporan kapabilitas lengkap; tiap kapabilitas yang dibutuhkan `FR-BOT-22` terbukti atau tercatat tidak ada | A-04, P2-E1 | Belum mulai |
| PoC-06 | Berapa latensi bridge MT5 di Windows? | EA minimal tersambung ke engine lewat TCP loopback; ukur round-trip pesan dan waktu `OrderSend` di akun demo | Distribusi latensi (median, p95, p99) tercatat; owner menetapkan batas terima | P2-E2 | Belum mulai |
| PoC-07 | Berapa latensi bridge MT5 di Linux lewat Wine? | Sama dengan PoC-06 di Linux + Wine | Sama dengan PoC-06; selisih terhadap Windows tercatat | P2-E2 | Belum mulai |
| PoC-08 | Apakah pembacaan bersamaan mengganggu perekaman? | Recorder menulis sambil query research/UI berjalan (WAL) | Throughput tulis tetap ≥ kriteria PoC-01; latensi query tercatat | A-11, ADR-037 | Belum mulai |
| PoC-09 | Apakah migrasi buatan sendiri aman dan dapat diulang? | Database sementara: jalankan migrasi 1..N, jalankan ulang, paksa satu migrasi gagal di tengah, buka database yang versinya lebih baru dari binary | Jalankan ulang tidak mengubah apa pun; migrasi gagal di-rollback penuh; versi tak dikenal ditolak saat start | T0-21, T0-15, ADR-037 | Sebagian — sandbox Linux: 9/9 skenario lulus termasuk kill di tengah migrasi; uji mutasi terdeteksi ([`research/poc/sqlite-migrations/`](../../research/poc/sqlite-migrations/README.md)). Wajib diulang di Windows |

---

## 7. Traceability P0

Matriks ini adalah satu-satunya pemetaan kanonis requirement P0 ke pemilik implementasi dan milestone utama.

**Aturan:**

1. Setiap requirement P0 punya tepat satu baris, satu pemilik, dan satu milestone utama. Milestone lain hanya mencantumkannya sebagai dependensi.
2. Status requirement: `Belum mulai`, `Sebagian`, `Terverifikasi`, `Terhalang`. Status ini terpisah dari kelulusan milestone; jumlah requirement `Terverifikasi` bukan kelulusan P0.
3. `Terverifikasi` hanya dengan evidence yang memenuhi acceptance requirement di PRD: dataset dan rentang, versi kode/commit, versi konfigurasi, hasil test, identitas run, dan keterbatasan. Nama file saja tidak cukup.
4. Kode IDX yang ada maksimal membuat requirement universal berstatus `Sebagian`.
5. P1/P2 tidak menyelesaikan requirement P0.

| Requirement | Pemilik | Kontrak ARCHITECTURE | Milestone utama | Acceptance (PRD) | Status |
|---|---|---|---|---|---|
| FR-EVIDENCE-01 | apps/worker | Bab 2–3; ADR-022 | P0-C | `FR-EVIDENCE-01`, `TP-09` | Belum mulai |
| FR-EVIDENCE-02 | domain | Bab 7; ADR-022, ADR-026 | P0-A | `FR-EVIDENCE-02`, `TP-01`, `TP-02` | Sebagian |
| FR-EVIDENCE-03 | saksi-stats | Bab 11; ADR-022 | P0-D | `FR-EVIDENCE-03`, `TP-10`, `SP-01`–`SP-08` | Sebagian |
| FR-EVIDENCE-04 | apps/worker | Bab 3; ADR-022 | P0-C | `FR-EVIDENCE-04`, `TP-09` | Belum mulai |
| FR-DATA-01 | data | Bab 7, 8 | P0-A | `FR-DATA-01`, `TP-02` | Sebagian |
| FR-DATA-02 | data | Bab 5, 7 | P0-A | `FR-DATA-02`, `TP-02` | Sebagian |
| FR-DATA-03 | data | Bab 7.2 | P0-A | `FR-DATA-03` | Sebagian |
| FR-DATA-04 | data | Bab 7.1 | P0-A | `FR-DATA-04` | Sebagian |
| FR-DATA-05 | data | Bab 7, 14 | P0-A | `FR-DATA-05` | Sebagian |
| FR-DATA-06 | data | Bab 7.3, 7.6 | P0-A | `FR-DATA-06` | Sebagian |
| FR-DATA-09 | data | Bab 7.5 | P0-A | `FR-DATA-09`, `TP-08` | Belum mulai |
| FR-RESEARCH-01 | data | Bab 7.1, 8.2 | P0-A | `FR-RESEARCH-01`, `TP-01` | Sebagian |
| FR-EVENT-01 | risk-event | Bab 10.4 | P0-A | `FR-EVENT-01`, `TP-02`, `TP-08` | Sebagian |
| FR-EVENT-07 | data | Bab 8.2, 10.4 | P0-A | `FR-EVENT-07` | Sebagian |
| FR-EVENT-08 | data | Bab 10.4 | P0-A | `FR-EVENT-08`, `TP-08` | Belum mulai |
| FR-PLAT-01 | apps/worker | Bab 5; ADR-028 | P0-A | `FR-PLAT-01` | Sebagian |
| NFR-01 | apps/worker | Bab 14; ADR-035 | P0-A | `NFR-01`, `TP-06` | Belum mulai |
| NFR-02 | apps/worker | Bab 13, 14 | P0-A | `NFR-02`, `TP-06` | Belum mulai |
| NFR-04 | risk-event | Bab 14 | P0-A | `NFR-04` | Sebagian |
| NFR-07 | data | Bab 7.3, 14 | P0-A | `NFR-07`, `TP-02` | Sebagian |
| FR-RESEARCH-02 | research | Bab 9.1 | P0-B | `FR-RESEARCH-02`, `TP-01` | Belum mulai |
| FR-RESEARCH-04 | research | Bab 9.2 | P0-B | `FR-RESEARCH-04` | Sebagian |
| FR-RESEARCH-05 | research | Bab 9.2; ADR-034 | P0-B | `FR-RESEARCH-05` | Sebagian |
| FR-RESEARCH-06 | research | Bab 9.3 | P0-B | `FR-RESEARCH-06` | Sebagian |
| FR-RESEARCH-07 | research | Bab 3; ADR-025 | P0-B | `FR-RESEARCH-07`, `TP-03` | Sebagian |
| FR-RESEARCH-09 | research | Bab 10.1; ADR-025 | P0-B | `FR-RESEARCH-09`, `TP-03` | Sebagian |
| FR-RESEARCH-10 | research | Bab 9 | P0-B | `FR-RESEARCH-10` | Sebagian |
| FR-RESEARCH-16 | research | Bab 9.1 | P0-B | `FR-RESEARCH-16` | Sebagian |
| FR-RESEARCH-17 | research | Bab 9.1 | P0-B | `FR-RESEARCH-17` | Belum mulai |
| FR-RISK-01 | risk-event | Bab 10.2; ADR-032 | P0-B | `FR-RISK-01`, `TP-05` | Sebagian |
| FR-RISK-02 | risk-event | Bab 10.3; ADR-031 | P0-B | `FR-RISK-02`, `TP-05` | Sebagian |
| FR-RISK-03 | risk-event | Bab 10.3 | P0-B | `FR-RISK-03`, `TP-05` | Sebagian |
| FR-RISK-04 | risk-event | Bab 10.1 | P0-B | `FR-RISK-04`, `TP-05` | Sebagian |
| FR-RISK-05 | risk-event | Bab 10.3 | P0-B | `FR-RISK-05`, `TP-05` | Sebagian |
| FR-RISK-06 | risk-event | Bab 10.3 | P0-B | `FR-RISK-06`, `TP-05` | Sebagian |
| FR-RISK-09 | risk-event | Bab 10.3; ADR-032 | P0-B | `FR-RISK-09`, `TP-05` | Sebagian |
| FR-RISK-15 | risk-event | Bab 10.3 | P0-B | `FR-RISK-15` | Sebagian |
| FR-EVENT-02 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-02` | Sebagian |
| FR-EVENT-03 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-03`, `TP-05` | Sebagian |
| FR-EVENT-05 | risk-event | Bab 10.1 | P0-B | `FR-EVENT-05` | Sebagian |
| FR-BOT-01 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-01`, `TP-09` | Belum mulai |
| FR-BOT-02 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-02` | Belum mulai |
| FR-BOT-04 | apps/worker | Bab 5.2 | P0-B | `FR-BOT-04` | Belum mulai |
| FR-BOT-05 | domain | Bab 5.2; ADR-024 | P0-B | `FR-BOT-05` | Belum mulai |
| FR-UX-01 | risk-event | Bab 3, 10.1 | P0-B (data) | `FR-UX-01` | Belum mulai |
| FR-SAKSI-01 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-01`, `TP-04` | Sebagian |
| FR-SAKSI-02 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-02`, `TP-04` | Sebagian |
| FR-SAKSI-03 | saksi-stats | Bab 11.1; ADR-019 | P0-C | `FR-SAKSI-03` | Sebagian |
| FR-SAKSI-04 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-04`, `TP-04` | Sebagian |
| FR-SAKSI-05 | saksi-stats | Bab 11.1; ADR-019, ADR-025 | P0-C | `FR-SAKSI-05`, `TP-03` | Sebagian |
| FR-SAKSI-06 | storage | Bab 8.3 | P0-C | `FR-SAKSI-06`, `TP-07` | Sebagian |
| FR-SAKSI-07 | saksi-stats | Bab 8.3 | P0-C | `FR-SAKSI-07` | Sebagian |
| NFR-05 | storage | Bab 8.3, 14 | P0-C | `NFR-05`, `TP-07` | Sebagian |
| FR-SAKSI-08 | saksi-stats | Bab 11.3 | P0-D | `FR-SAKSI-08`, `SP-01`–`SP-08` | Belum mulai |

Bila evidence sebuah requirement berubah, status di tabel ini diperbarui dalam perubahan yang sama dan merujuk run/commit evidence-nya.

---

## 8. Pemetaan P1 dan P2

Setiap requirement P1/P2 punya satu milestone. Gelombang P1 dijelaskan di [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md).

| Milestone | Requirement |
|---|---|
| P1.1 Adapter coverage | `FR-BOT-16`, `FR-BOT-17` |
| P1.2 Research expansion | `FR-RESEARCH-03`, `FR-RESEARCH-08`, `FR-RESEARCH-11`, `FR-RESEARCH-12`, `FR-RESEARCH-13`, `FR-RESEARCH-14`, `FR-RESEARCH-15`, `FR-RESEARCH-18`, `FR-RESEARCH-19`, `FR-RESEARCH-20`, `FR-RISK-07`, `FR-EVENT-04`, `FR-EVENT-06`, `FR-DATA-07` |
| P1.3 Calibration, evidence, drift | `FR-DATA-08`, `FR-SAKSI-09`, `FR-SAKSI-10`, `FR-SAKSI-11`, `FR-SAKSI-13`, `FR-SAKSI-14`, `FR-SAKSI-15`, `FR-SAKSI-16` (lokal), `FR-SAKSI-17`, `FR-SAKSI-18`, `FR-SAKSI-19`, `FR-RISK-13`, `FR-UX-06` |
| P1.4 Engine API, client, mode pengguna | `FR-PLAT-02`, `FR-PLAT-03` (client), `FR-BOT-11`, `FR-BOT-12`, `FR-BOT-14`, `FR-BOT-15`, `FR-BOT-21`, `FR-UX-02` (L0–L1), `FR-UX-04`, `FR-UX-05`, `NFR-08` |
| P1.5 Dry-run safety | `FR-RISK-08`, `FR-RISK-10`, `FR-RISK-11`, `FR-RISK-12`, `FR-RISK-14`, `FR-BOT-03`, `FR-BOT-06`, `FR-BOT-07`, `FR-BOT-08`, `FR-BOT-09`, `FR-BOT-10`, `FR-BOT-13`, `FR-SAKSI-12` |
| NFR phase-gated P1 | `NFR-03`, `NFR-06`, `NFR-09`, `NFR-10`, `NFR-11`, `NFR-12`, `NFR-13`, `NFR-14` — masing-masing sebelum fitur terkait aktif |
| P2 Execution | `FR-BOT-18`, `FR-BOT-19`, `FR-BOT-20`, `FR-BOT-22`, `FR-BOT-23`, `FR-PLAT-03` (engine service produksi), `FR-PLAT-04`, `FR-PLAT-05`, `FR-SAKSI-16` (server), `FR-UX-02` (L2–L3), `FR-UX-03` |

Matriks traceability rinci P1/P2 dibuat saat fase itu dibuka.

---

## 9. Keputusan Terbuka yang Menjadi Gerbang

Isi setiap keputusan ada di PRD Bab 15.2 dan ARCHITECTURE Bab 17. Fase yang bergantung padanya tidak menutup gerbang sebelum keputusan ditetapkan owner.

| Fase | Keputusan produk (PRD) | Keputusan teknis (ARCHITECTURE) |
|---|---|---|
| Tahap 0 | — (ditutup 18 Des 2026) | — (ADR-037 dan `TO-03` ditutup 18 Des 2026) |
| P0-A | `OD-01`, `OD-05`, `OD-06`, `OD-14`, `OD-18` | `TO-02` |
| P0-B | `OD-03`, `OD-17` | — |
| P0-C | `OD-03`, `OD-15` | — |
| P0-D | `OD-08` | — |
| P1 | `OD-02`, `OD-04`, `OD-07`, `OD-09`, `OD-11`, `OD-12`, `OD-13`, `OD-16`, `OD-19` | `TO-04`, `TO-05`, `TO-06` |
| P2 | `OD-10`, `OD-20` | — |
