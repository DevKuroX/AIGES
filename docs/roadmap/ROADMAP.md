# Roadmap — AIGES

## Kontrol Dokumen

| Atribut | Nilai |
|---|---|
| Versi | 1.32 |
| Status | **Baseline dokumen v2 (terkunci 20 Des 2026, commit `9adee2e`) + progres P0-A + keputusan owner K-1..K-6 (v1.15: `FR-PLAT-06`, `FR-BOT-28`, PoC-11, Bab 4.9)** ([`RULES.md`](../RULES.md) Bab 9). v1.10 terkunci di baseline v1; v1.11 menurunkan PRD v0.14; v1.12 menurunkan PRD v0.15 (penyelarasan 20 Des 2026: 16 FR baru, Bab 4.8) dan dikunci sebagai baseline v2. v1.13: koreksi status dan traceability atas keputusan owner 20 Des 2026. v1.14: pembaruan status/evidence `A-01`, `A-05`, `A-06` dan rujukan PRD/ARCHITECTURE v0.16 (penutupan `OD-01` dengan keterbatasan, `ADR-035` desktop Windows ACCEPTED, `TO-06` interim). v1.32 (26 Des 2026): K-38 dan K-39. v1.31 (26 Des 2026): K-37. v1.30 (26 Des 2026): K-34 sampai K-36. v1.29 (25 Des 2026): K-33. v1.28 (25 Des 2026): K-27 final. v1.27 (25 Des 2026): K-25 disetujui dengan batasan, K-27 dibuka lagi, K-32 (klasifikasi dan pemeriksaan). v1.26 (25 Des 2026): K-29 sampai K-31 (saham lewat MT5, pemeriksaan sesuai risiko, dua environment). v1.25 (25 Des 2026): K-24 ditegaskan final beserta kontraknya. v1.24 (25 Des 2026): K-24 sampai K-28, penggabungan batch P0, dependensi C-05 dan D-04 dibetulkan. v1.23 (24 Des 2026): K-20 sampai K-23, `FR-BOT-29`, pecahan batch P14 dan P21-04. v1.22 (24 Des 2026): K-19 skill UI wajib. v1.21 (24 Des 2026): K-16..K-18, dependensi per task di Bab 4.2–4.5, dan status A-08. v1.20 (24 Des 2026): posisi proyek (Bab 1) dan status A-07, A-08 diselaraskan. v1.19 (23 Des 2026): K-14, K-15, dan penyelarasan kontrak hasil audit fase P0. v1.18 (22 Des 2026): K-13 dan koreksi batch P0A-03. v1.17 (keputusan owner 21 Des 2026): Bab 3.5 K-7..K-12 (saham P0 = CFD saham US Exness, crypto venue CFD Exness + data Binance, ToS Binance, OD-22, OD-23, aturan bug finding); judul A-03/A-07/A-08 disesuaikan. v1.16 (keputusan owner 20 Des 2026): unit kerja **batch** dan tracker [`STATUS.md`](STATUS.md) (Bab 3.4); kata pertama status `T0-02` diselaraskan dengan Bab 1 (`Sebagian`). Kolom status dan evidence tetap diperbarui tanpa membuka kunci |
| Tanggal | 20 Desember 2026 |
| Mengikuti | [`PRD.md`](../PRD.md) v0.19, [`ARCHITECTURE.md`](../ARCHITECTURE.md) v0.18 |
| Aturan kerja | [`RULES.md`](../RULES.md) |

### Porsi dokumen

Roadmap berisi **apa yang dikerjakan, dalam urutan apa, dan sejauh mana**:

- daftar kerja (backlog) dari fondasi, core, UI/UX, sampai produksi live, lengkap dengan prioritas, ukuran, dan dependensi;
- PoC wajib yang harus dibuktikan sebelum keputusan teknis atau fase tertentu;
- posisi proyek saat ini dan traceability requirement ke pemilik implementasi dan milestone.

Requirement, gerbang bukti, dan aturan progresi didefinisikan di PRD (Bab 12–13). Desain teknis ada di ARCHITECTURE. Rincian per fase (MVP, aturan boleh/tidak boleh, deliverable, validasi) ada di [`milestones/`](milestones/).

---

## 1. Posisi Proyek Saat Ini

Per 24 Desember 2026, berdasarkan audit fase P0 ([`phase-audit/P0/`](../reports/phase-audit/P0/)). Audit kode awal: [`dev-notes/2026-12-18-codebase-audit.md`](../dev-notes/2026-12-18-codebase-audit.md)

| Area | Status | Dasar |
|---|---|---|
| Dokumentasi | Baseline v1 (PRD v0.13, ARCHITECTURE v0.13, ROADMAP v1.10, milestone, design.md v0.2) terkunci. **Baseline v2 terkunci** (PRD v0.15, ARCHITECTURE v0.15, ROADMAP v1.12): menerapkan keputusan seri diskusi 18 Des 2026 dan penyelarasan 20 Des 2026 (16 FR baru dari dev note ide fitur, penyempurnaan SP-03). ADR-030 s.d. ADR-034, ADR-037, dan ADR-038 diterima owner; ADR-029, ADR-035, ADR-036 tetap `PROPOSED` sebagai gerbang P0-A/P1/P2 | Repository; PRD Lampiran C |
| Kode | Vertical slice eksploratif IDX (ingest BEI, research pullback IDX, Risk/Event, SAKSI, ledger), adapter Exness dan Binance, price recorder, serta engine host (job runner, daemon, Windows Service). Jumlah test terbaru tidak disalin ke sini; lihat CI di `main` | CI; audit fase P0 |
| Kesesuaian kode dengan kontrak universal | `G-01` s.d. `G-19` sudah ditangani task `T0-03` s.d. `T0-17` (kecuali `G-12` di `C-01` dan `G-17` di `D-03` sesuai `RULES.md` Bab 9.3); sisa kesenjangan yang tercatat dilacak di Tahap 0 (`T0-18` Sebagian) | Bab 4.1; Audit kode |
| Tahap 0 | **BERJALAN** — 18 Selesai, 2 Sebagian (`T0-02`, `T0-18`), 1 Tidak diperlukan (`T0-19`, K-1); rencana disetujui dan perintah coding diberikan owner 18 Des 2026 | Bab 4.1 |
| Suite uji sintetis SAKSI | Desain v1 **terkunci**; evaluator referensi Python dan expected result tersedia (`tests/saksi_reference/`). Perubahan v1.1 (P-11 stres) berstatus Proposed Change sampai `OD-22` diputuskan. Implementasi SAKSI yang cocok suite v1 belum dimulai (simulator legacy tetap ada) | Dev note suite; C-07 |
| P0-A | **BERJALAN** — 5 Selesai, 5 Sebagian, 2 Belum mulai, 1 Terhalang (saham, K-29). Gerbang P0-A belum lulus | [`STATUS.md`](STATUS.md) |
| P0-B, P0-C | Sebagian modul sudah ada (`B-04`, `B-07`, `B-09`, `B-10`, suite `C-07`), dikerjakan paralel. Gerbang belum mulai | [`STATUS.md`](STATUS.md) |
| P0-D, P1, P2 | NOT STARTED | — |
| Audit fase P0 | Laporan per domain, daftar temuan, dan verdict | [`phase-audit/P0/`](../reports/phase-audit/P0/) |
| PoC | PoC-01, PoC-08, PoC-09, PoC-10 Selesai; PoC-02, PoC-05 Sebagian; PoC-03 Tidak diperlukan (K-1); lainnya belum mulai | [`STATUS.md`](STATUS.md), Bab 6 |

Kode lama bukan bukti milestone mana pun dan tidak membuat gerbang lulus.

---

## 2. Urutan Fase

```text
Tahap 0 Penyelarasan kode (BERJALAN)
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

1. Task **Critical** atau **L** dikerjakan sendiri dalam PR terpisah, dengan audit independen sesuai [`AUDIT.md`](AUDIT.md) (menggantikan "review owner" sejak keputusan owner 21 Des 2026).
2. Beberapa task **S/Low/Medium** yang terkait boleh digabung dalam satu PR.
3. Task **XL** tidak boleh dimulai sebelum dipecah menjadi task S/M/L.
4. Task tidak dimulai sebelum semua dependensi **teknisnya** `Selesai`. Lulusnya milestone atau kelas pasar lain bukan syarat mulai bila task itu tidak memakainya (K-16). Milestone tetap `PASS` hanya bila seluruh kriteria PRD terpenuhi.
5. Task yang membutuhkan keputusan owner (`OD-*`, `TO-*`) berstatus `Menunggu keputusan` sampai keputusan ditetapkan.
6. Status task: `Selesai`, `Sebagian`, `Berjalan`, `Belum mulai`, `Menunggu keputusan`, `Terhalang`, `Tidak diperlukan` (sama dengan [`STATUS.md`](STATUS.md)). `Selesai` hanya dengan evidence yang disebut di milestone terkait.

### 3.4 Batch dan tracker status (keputusan owner 20 Des 2026)

1. **Status aktual setiap task** dilacak di [`STATUS.md`](STATUS.md): satu baris per task Bab 4.1–4.7 dan PoC Bab 6, dengan status, batch, bukti, dan alasan. Kolom status di backlog ini tetap ada untuk evidence; kata pertamanya wajib sama dengan STATUS.
2. **Unit kerja adalah batch** di [`batches/`](batches/README.md): 1 batch = 1 file = 1 branch = 1 PR = 1 sesi agen. Milestone tetap gerbang hasil.
3. **Pembagian batch:** task Critical (Bab 4.9) = tepat satu task per batch, Single, kelas agen A, gate A–F + uji mutasi + audit independen. Task kecil Low/Medium digabung dalam satu batch dan boleh paralel. Dua batch hanya berjalan paralel bila saling dideklarasikan dan tidak bertumpuk path atau nomor migrasi.
4. **Laporan** setiap batch ter-commit di [`docs/reports/`](../reports/README.md).
5. CI (`aiges-audit roadmap-status`) menolak PR yang membuat STATUS tidak lengkap atau melanggar aturan batch.

### 3.5 Keputusan owner 21 Des 2026: kelas pasar P0, ToS, OD-22, OD-23

Owner trading lewat Exness. Pola kerjanya: **forex dan saham di hari kerja, crypto sebagai pendamping saat akhir pekan.** Keputusan berikut mengganti arah lama yang menjadikan BEI/TICMI gerbang P0:

| # | Keputusan | Akibat |
|---|---|---|
| K-7 | **Kelas saham P0 = CFD saham US di Exness.** BEI/TICMI dicabut dari gerbang P0 (Exness tidak punya saham Indonesia; data BEI tidak publik dan tanpa bid/ask). Kode BEI/IDX lama tetap ada sebagai test regresi | A-03 → validasi CFD saham Exness (batch P0A-04); A-08 → adapter CFD saham lewat adapter Exness (P0A-05). Dataset saham wajib berlabel bias survivorship (daftar CFD hanya berisi saham yang masih tersedia) |
| K-8 | **Crypto: venue eksekusi = CFD crypto Exness; data riset/histori = Binance Spot.** CFD crypto Exness bukan lagi `test_only_mechanics` | A-07 (P0A-03) memuat keduanya dengan label provider/venue terpisah; SAKSI memakai biaya dan fill venue Exness |
| K-9 | **ToS Binance diperlakukan sama dengan Exness:** diterima sementara untuk riset pribadi tanpa redistribusi; wajib dikonfirmasi sebelum distribusi P2 | A-02 `Selesai`; syarat ToS masuk gerbang P2 (P24-01) |
| K-10 | **OD-22:** swap masuk `stressed_risk` sebagai band; profil gap hilang → `REJECT` proposal / `HALT` posisi terbuka; dua profil → G terbesar; G bersyarat (lintas penutupan vs intra-sesi); kalibrasi G dari H1 Exness milik sendiri (kuantil 99%, ≥ 100 observasi per kelompok, gap akhir pekan dipisah, profil berversi) | Batch P0B-03 (B-04b) |
| K-11 | **OD-23:** batas hari trading forex dan crypto = 00:00 UTC (17:00 New York dicatat sebagai opsi); hard stop = blokir entry baru saja, posisi tetap dengan SL masing-masing (pengurangan posisi diputuskan di P2); SL hilang = forward exposure notional penuh × stres dan akun menolak entry baru; cluster awal = forex per mata uang, crypto satu cluster. Field final Asset/Account dan Bot Rules ditunda ke P1; bukti protective order per provider ditunda ke P2 | Batch P0B-03 |
| K-13 | **Dokumen adalah referensi; kondisi aktual ditentukan kode dan test di `main`** (owner, 22 Des 2026). PRD/ARCHITECTURE tetap menyatakan perilaku yang dituju; klaim "sudah ada/berjalan" di dokumen mana pun harus terbukti di kode | Selisih kode dan dokumen dicatat dan diselaraskan, bukan diasumsikan. RULES 9.3 butir 6, AGENTS.md, README diperbarui |
| K-14 | **Audit fase komprehensif** (owner, 23 Des 2026): P0, P1, dan P2 diaudit terpisah; auditor boleh memperbaiki bug, memperbaiki kontrak, dan merge setelah verifikasi independen. Requirement PRD dan keputusan arsitektur terkunci tidak ikut berubah | `AUDIT.md` Bab 1, 7, 8; laporan di `docs/reports/phase-audit/` |
| K-15 | **Ukuran rekaman tick (`P0A-10-F4`)** (owner menjawab "Terima" untuk patokan median 4,0 GB dengan batas 6 GB, setelah diberi tahu angka 6,9 GB pada laju jam tersibuk 24 jam penuh; dicatat 23 Des 2026): kriteria K-P10 #3 (≤ 6 GB/tahun) dinilai dengan basis **median** laju sesi (terukur 4,006 GB/tahun dari satu sesi London–New York 61 menit; diukur ulang di P0A-08). Angka p95 6,867 GB/tahun tetap dilaporkan sebagai batas atas | Temuan `P0A-10-F4` ditutup sebagai keterbatasan yang diterima |
| K-12 | **Aturan audit global:** setiap bug dari hasil kerja agen dicatat di `docs/reports/bug_finding.md`; PR yang punya bug tidak di-merge sebelum fix selesai, teruji, dan tercatat | `AUDIT.md` Bab 5–6 (PR #66) |
| K-16 | **Dependensi per task** (owner, 24 Des 2026): task boleh mulai saat dependensi teknisnya terpenuhi, tanpa menunggu semua kelas pasar. Milestone tetap `PASS` hanya bila seluruh kriteria terima PRD terpenuhi | Mengubah syarat **mulai** di PRD 13.2, bukan syarat **lulus**. PRD 13.3 tetap berlaku: Technical PASS dan Simulation Assumption Validity lulus sebelum evaluasi statistik P0-D, dan kegagalan satu kelas tetap menahan klaim fondasi universal. Dependensi milestone diganti dependensi task di A-09, B-01, B-02, B-03, B-05, C-01, C-02, C-05, C-06, C-08, D-02, D-03, D-05; risikonya, pekerjaan P0-B/P0-C bisa perlu disesuaikan bila data saham kelak menuntut perubahan kontrak. P1 dan P2 tetap tertutup selama P0 belum lulus |
| K-17 | **CFD saham global tetap scope P0** (owner, 24 Des 2026): tidak diganti indeks US. Akun demo Exness baru tidak dibuat dulu; penyebab `trading_disabled` diselidiki lebih dulu (jenis akun, platform, entitas akun) | A-08 `Terhalang`, bukan menunggu pengganti K-7. Hasil investigasi dan langkah owner: [`exness-stock-cfd/README.md`](../../research/p0-a/exness-stock-cfd/README.md) Bab 6 |
| K-18 | **Milestone demo = P2-E5 / P25-01** (owner, 24 Des 2026): tidak ada definisi "Demo Release" baru | Acuan demo hanya batch P25-01 dan PRD Bab 12.5 |
| K-19 | **Skill UI wajib** (owner, 24 Des 2026): setiap pekerjaan UI memakai skill `impeccable` dan `antislop`, dan salinannya disimpan di repo supaya tidak ada agen yang bekerja tanpa skill itu | Folder [`.agent/skills/`](../../.agent/skills/README.md); aturan di `AGENTS.md`, `AUDIT.md` Bab 4 butir 9, dan `batches/README.md` Bab 5. Arah visual diputuskan di K-20 |
| K-20 | **Prototipe UI adalah source of truth tampilan** (owner, 24 Des 2026): dasar OpenTick apa adanya ditambah panel AIGES. Executor menyalin markup dan CSS-nya, bukan menggambar ulang dari dokumen. Acuan Chartwright dicabut | [`docs/ui/reference/`](../ui/reference/README.md), `design.md` v1.0, `docs/PRODUCT.md`. Layar yang belum ada di prototipe menunggu prototipe ditambah dan disetujui owner |
| K-21 | **Order manual hanya diperingatkan** (owner, 24 Des 2026): larangan order langsung dan bypass berlaku untuk bot, bukan untuk pengguna yang membuka posisi sendiri | `FR-BOT-29`, `FR-BOT-11`, ADR-039; batch P21-04. Order bot tetap wajib lolos Event Gate, Risk Engine, dan token |
| K-23 | **Kill switch dan akun live untuk order manual** (owner, 24 Des 2026): kill switch menghentikan semua entry baru, termasuk manual; menutup posisi tetap boleh. Order manual boleh ke akun live setelah lolos uji di demo, tanpa menunggu promosi bot | `FR-RISK-11`, `FR-BOT-29`, ADR-039; batch P21-04. Gerbang live untuk bot tidak berubah (P2-E5) |
| K-22 | **Satu tampilan untuk semua pengguna** (owner, 24 Des 2026): UI tidak membedakan pemula dan master; yang berbeda cara memakainya. Istilah trading berbahasa Inggris, penjelasan berbahasa Indonesia | PRD 7.9, `FR-BOT-21`, `FR-UX-02` s.d. `04`; `AUDIT.md` Bab 4 butir 3; batch P14-04 |
| K-24 | **Kunci job yang sama dengan isi berbeda ditolak** (owner, 25 Des 2026, ditegaskan **final** di hari yang sama). Kunci baru: job dibuat. Kunci dan isi sama: tidak ada job baru, job yang ada dikembalikan. Kunci sama dengan isi berbeda: ditolak dengan error konflik. Pemeriksaan gagal: tidak ada job yang dibuat atau diubah. Perbandingan isi harus deterministik, pemeriksaan dan pembuatan job atomik, dan cakupan kunci harus jelas. Isi yang dibandingkan: jenis job dan parameter (sudah ada), ditambah tim, instrumen, dan versi input (owner), serta pasar (rancangan auditor) | Melengkapi aturan yang sudah ada di ARCHITECTURE Bab 5.2; `AUD-P0-STORAGE-19`; batch P0B-11 |
| K-25 | **Kalender libur** (owner, 25 Des 2026, **disetujui** dengan batasan). Kalender spesifik per instrumen, sesi, dan sumber data. Tidak ada asumsi semua instrumen tutup penuh pada 25 Des dan 1 Jan. Gap historis dinilai dengan kalender pada tanggal data itu, bukan kalender saat backfill dijalankan | Batch P0A-17. Bukti sesi per instrumen: [`bukti-konektor-exness.md`](../reports/phase-audit/P0/bukti-konektor-exness.md) |
| K-26 | **Bar harian** (owner, 25 Des 2026; bagian `OD-17`): batas 00:00 UTC, jam Minggu digabung ke Senin untuk instrumen yang tutup akhir pekan | Batch P0A-21; dikunci lagi di pra-registrasi B-11. Sisa `OD-17` tetap terbuka |
| K-27 | **Versi harga SAKSI** (owner, 25 Des 2026, **final**). Setiap bar dibaca dalam versi yang diketahui saat bar itu dipakai: waktu keputusan untuk keputusan, saat bar tutup untuk simulasi. Bar yang belum tutup dan koreksi yang diterima sesudahnya tidak terbaca. Harga, waktu, sumber, dan versi bar keputusan disimpan, sehingga run bisa diulang dengan hasil sama. Bar yang belakangan dikoreksi dihitung dan dilaporkan; memakai harga koreksi berarti run baru | `AUD-P0-STORAGE-24`; batch P0C-09. Untuk histori yang diunduh belakangan, versi yang diketahui adalah versi pertama yang disimpan |
| K-28 | **Batch digabung** (owner, 25 Des 2026): task non-Critical yang bisa dikerjakan bersama digabung dalam satu batch, tanpa memperbesar scope. Task Critical tetap satu per batch | Delapan batch P0 dilebur; peta di [`STATUS.md`](STATUS.md) Bab "Rencana batch" |
| K-29 | **Saham dicari lewat MT5** (owner, 25 Des 2026; mengubah larangan akun demo baru di K-17). Exness menyatakan Trading API belum mendukung saham. Satu akun demo MT5 Standard boleh dibuat khusus PoC. PoC membuktikan histori H1 dan spesifikasi simbol, tanpa order, terpisah untuk Windows dan Ubuntu/Wine | CFD saham tetap scope P0. A-08 tetap `Terhalang` sampai PoC lulus; membangun adapter MT5 di P0 butuh keputusan owner sesudah hasilnya ada. Bukti awal: [`exness-stock-cfd/README.md`](../../research/p0-a/exness-stock-cfd/README.md) Bab 7 |
| K-30 | **Pemeriksaan sesuai risiko** (owner, 25 Des 2026): Low dan Medium cukup CI dan review ringan; High ditambah review kontrak dan uji integrasi yang relevan; Critical wajib satu audit independen berbukti sebelum merge. Batch yang tidak bergantung tidak saling menunggu. Temuan yang tidak menahan masuk backlog. Audit integrasi menyeluruh dilakukan per milestone | `AUDIT.md` Bab 1, 3, dan 5; `batches/README.md` Bab 2 dan 4. Mengubah K-12: hanya bug yang menahan yang wajib selesai sebelum merge |
| K-31 | **Dua environment development yang setara** (owner, 25 Des 2026): laptop Windows dan VPS Ubuntu 24.04. Git adalah sumber kebenaran kode; Google Drive hanya jalur transfer data non-Git dan snapshot. Setup VPS tidak menahan coding | [`docs/operations/dev-environment.md`](../operations/dev-environment.md). Tidak ada secret di Drive. Tiap database punya satu salinan utama; snapshot dipulihkan dengan nama lain |
| K-32 | **Klasifikasi dan pemeriksaan** (owner, 25 Des 2026). P0B-13 tetap Critical. B-05 (P0B-09) menjadi Critical karena menyentuh Event Gate. Dua batch Critical boleh dikerjakan bersamaan bila dependensi dan filenya independen; auditnya tetap sebelum merge. High ke bawah tidak butuh pemeriksa independen kedua. Risiko aktual perubahan mengalahkan label batch | Memperjelas K-30. Bab 4.9 (B-05); `AUDIT.md` Bab 1; `batches/README.md` Bab 2; `aiges-audit roadmap-status` |
| K-33 | **Laptop hanya untuk bukti Windows; kredensial demo boleh di VPS** (owner, 25 Des 2026). File, DB, atau kredensial yang bisa disalin bukan alasan memakai laptop. Kredensial akun **demo** Exness boleh berupa file biasa di VPS, di luar repo | Pengecualian `NFR-01`/ADR-035, khusus demo. Bentuk teknis (usulan Claude): `~/.config/aiges/exness-demo.env`; akun non-demo tetap ditolak lewat jawaban provider. Penyimpanan secret akun real di server tetap terbuka (`TO-02`) |
| K-34 | **P0A-12 ditutup dengan catatan** (owner, 26 Des 2026). Gate C tetap ditulis `INCONCLUSIVE`, bukan `PASS`: sebelum dan sesudah perbaikan sama-sama 0 kali 429, jadi manfaat jeda belum terbukti ke Exness asli | `P0A-04-F2` tetap terbuka sampai P0A-16 mencatat jumlah 429 pada backfill nyata. `P0A-03-F2` juga tetap terbuka |
| K-35 | **`F-08` diterima sebagai keterbatasan** (owner, 26 Des 2026). Kalender IDX lama 2020–2021 dibiarkan apa adanya sampai kalender resmi masuk | Berlaku sampai P0A-06 selesai; sesudah itu dinilai ulang |
| K-36 | **VPS menjalankan sampai 3 sesi** (owner, 26 Des 2026; sudah diuji owner, swap 16 GB). Laptop tetap 2. Tiga sesi hanya bila tidak bentrok | Mengubah batas di K-31. Tetap satu build Rust berat pada satu waktu |
| K-37 | **Baseline rencana 29 gelombang** (owner, 26 Des 2026). P0 13, P1 8, P2 8 gelombang; estimasi, bukan komitmen tanggal. Batch yang sudah `Siap` tidak ditahan oleh batch lain yang masih menunggu keputusan | [`STATUS.md`](STATUS.md) Bab "Rencana batch". Tidak mengubah OD-15, OD-17, OD-21, atau O-13. Izin backfill P0A-16 diberikan kemudian (K-38) |
| K-38 | **Backfill Exness untuk P0A-16 diizinkan** (owner, 26 Des 2026), dari VPS dengan akun demo. Karena DB crypto lama tidak ditemukan, crypto dinilai dari perbandingan jumlah dan sampel bar yang dicocokkan ke Exness | P0A-16 `Siap`. Kesamaan nilai per bar dengan DB crypto lama tidak akan bisa dibuktikan |
| K-39 | **PoC data saham lewat Alpaca sebagai jalur kedua** (owner, 26 Des 2026). CFD saham US di Exness tetap scope dan tempat eksekusi; PoC MT5 tetap berjalan (K-29) | [`research/poc/alpaca-history/README.md`](../../research/poc/alpaca-history/README.md). Hanya baca. Memakai Alpaca di produk butuh keputusan owner lagi sesudah hasil dan syarat lisensinya ada |

---

## 4. Backlog

### 4.1 Tahap 0 — Penyelarasan kode (BERJALAN — rencana disetujui dan perintah coding diberikan owner 18 Des 2026)

Menyelaraskan kode IDX yang ada dengan kontrak universal sebelum P0-A, agar P0-A menambah kemampuan tanpa menulis ulang fondasi. Tidak menambah requirement atau fitur baru. Kode kesenjangan `G-*` merujuk dev note audit.

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| T0-01 | Putuskan ADR-030 s.d. ADR-034 dan ADR-037, serta `TO-03` | Critical | S | — | `TO-01`, `TO-03` | Selesai |
| T0-02 | PoC-01 throughput rekaman tick | High | S | — | PoC-01 | Sebagian — dijalankan di Windows (PR #37) — 3 run di PC owner (Windows 10 Pro 19045, Celeron N4000 2c/2t, 11,8 GB, SSD SATA 128 GB, WinDefend stopped/real-time off): SQLite WAL batch 1000 rata-rata 23.726 tick/detik (24.720 / 22.846 / 23.612), batch 100 5.467, batch 1 3.691, FULL batch 1000 20.466, biner flush 18.397.510, biner fsync 252.360; **di bawah target asumsi 40.000 tick/detik** (10× perkiraan puncak 4.000; beban puncak nyata belum terukur sampai P0-A). Keputusan owner 19 Des 2026: hasil diterima sebagai **Sebagian**; target 40.000 berasal dari asumsi lama (100 instrumen tick penuh), dengan rekaman bertingkat `FR-DATA-10` kapasitas watchlist tick penuh di PC ini sekitar 60 instrumen pada lonjakan 10×; keputusan final kapasitas dan format rekaman di P0-A (`A-11`, PoC-10) setelah beban nyata dan perangkat target terukur; tidak menghalangi T0-21/T0-19/T0-15 |
| T0-03 | `domain`: identitas berlapis (instrumen kanonis, listing, venue, provider) | Critical | L | T0-01 | G-01, G-19; ADR-026 | Selesai — build, test, clippy bersih; 3 uji mutasi; round-trip storage (PR #9, #10). Ingest BEI end-to-end belum teruji, dilacak di `T0-17` |
| T0-04 | `domain`: observasi, semantik harga, basis bar, jenis volume | Critical | M | T0-03 | G-02 | Selesai — tipe observasi universal (`Quote`, `Trade`, `Bar`, `InstrumentEvent`), `PriceSemantic`, `BarPriceBasis`, `VolumeKind`, `Missing`/`NotApplicable`, pemetaan `DailyBar`; build/test/clippy bersih (commit `fb0d5e8`) |
| T0-05 | `domain`: enum `Availability` dan `DataQuality` terpisah | Critical | S | T0-03 | G-03 | Selesai — enum terpisah, `Option<Availability>`, alasan zero-trade, pemetaan validator, test; build/test/clippy bersih (commit `a3193ee`) |
| T0-06 | `domain` + `saksi-stats`: arah short | High | M | T0-03 | G-04, G-19 | Selesai — `Direction::Short` dengan helper arah tunggal (`pnl_per_unit`, `risk_per_unit`, geometri, level), biaya per sisi leg, Risk Tier 1 dan SAKSI legacy (fill, SL/TP, gap, ambigu, MFE/MAE, floating PnL) dicerminkan; oracle cermin long↔short dan kasus short langsung; 10 mutasi tertangkap; rujukan PRD lama di SAKSI diperbarui (G-19). Strategi pullback IDX tetap long-only |
| T0-07 | `domain`: timestamp lengkap bertipe UTC (`decision_time`, `recorded_at`) | High | M | T0-03 | G-14, G-19; ADR-024 | Selesai — timestamp UTC bertipe, `point_in_time`, `decision_time`, round-trip storage, 1 uji mutasi (PR #10). Ingest BEI end-to-end dilacak di `T0-17` |
| T0-08 | Tipe desimal untuk harga, lot, dan uang di semua crate | Critical | L | T0-03 | G-13; ADR-031 | Selesai — `rust_decimal::Decimal` untuk harga, lot/unit, dan uang di semua crate (statistik agregat tetap `f64`), pembulatan tick/lot deterministik dan teks desimal kanonis terpusat di `domain::numeric` (increment non-positif ditolak dengan error), kolom harga/uang SQLite disimpan sebagai TEXT desimal kanonis dan `open()` menolak DB lokal skema REAL lama dengan error jelas tanpa menghapus (hapus manual atau tunggu migrasi T0-15), kontrak JSON worker menjaga field desimal sebagai string; oracle SAKSI/Risk dan digest ingest/golden replay sama, 8 uji mutasi tertangkap; build/test/clippy bersih (PR #27) |
| T0-09 | Market Profile sebagai spesifikasi; nilai teramati jadi derived | Medium | S | T0-03 | G-15 | Selesai — Market Profile kini spesifikasi saja dari config berversi ber-hash `config/market_profile.idx_equity_v0_1.toml` (`domain::config::load_market_profile_spec` fail-closed; tick tier IDX pindah dari kode ke config; `standard_idx_tick_tiers()`/`idx_equity_default()` dihapus; worker memuat `--market-profile-config`; `profile_sha256`, `recorded_at` UTC, `source` di profile); nilai teramati (`avg_daily_value_idr`, `atr_pct`, `estimated_spread_bps`) menjadi `DerivedMarketMetrics`/`DerivedMetric` dengan window data, `recorded_at` UTC wajib, dan versi formula, disimpan di tabel `derived_market_metrics` (bukan di profile); hasil research/risk/SAKSI identik (test oracle lama lulus tanpa ubah nilai); 2 mutasi tertangkap (tick tier dibaca salah; derived tanpa `recorded_at` diterima); build/test/clippy bersih, 92 test Rust (91 dijalankan; 1 test E2E BEI dilewati tanpa sampel); 0 gagal (PR #31) |
| T0-10 | Loader konfigurasi TOML berversi ber-hash; master rules dari konfigurasi; alokasi sebagai batas margin | Critical | M | T0-08 | G-10; ADR-032 | Selesai — loader `domain::config` fail-closed untuk `config/master_rules.idx_exploratory_p0.toml` dan `config/cost_model.idx_exploratory_v0_1.toml` (`version`, `status = exploratory_assumption_od03_open`, SHA-256 teks kanonis; tolak field hilang/tipe salah/di luar rentang/field atau versi tak dikenal/file hilang), `idx_exploratory_p0()`/`idx_exploratory_default()` dihapus dan worker membaca file via `--rules-config`/`--cost-model-config`; hash+versi dicatat di setiap `RiskAssessment` dan `SimulationManifest` SAKSI; keputusan owner G-10: 30% = batas margin akun total (bukan alokasi per posisi), `capital_allocation_cap_pct` dihapus dan `max_margin_utilization_pct = 0.30`; perubahan ukuran sengaja: ekuitas 100jt + eksposur terbuka 20jt, kandidat 34.000/33.100/36.500 menjadi 2 lot (sebelumnya 8 lot), SAKSI Tier-2 cap 30jt melewati permintaan kedua 30jt dengan `AllocationCap`; hasil lain identik; 4 mutasi tertangkap; build/test/clippy bersih, 86 test Rust (85 dijalankan; 1 test E2E BEI dilewati tanpa sampel); 0 gagal (PR #30) |
| T0-11 | Model biaya universal (spread bid/ask, komisi per lot, swap) dari konfigurasi | High | M | T0-10 | G-05 | Selesai — model biaya & margin universal dari `config/cost_model.idx_exploratory_v0_2.toml` (`version`, `status = exploratory_assumption_od03_open`, SHA-256 teks kanonis dicatat di `RiskAssessment` dan `SimulationManifest`, parse fail-closed): spread bid/ask, komisi per lot dan/atau bps per sisi, swap long/short per malam dengan profil rollover (waktu, zona, unit, multiplier hari) sebagai data, slippage per sisi, margin = notional / leverage; komponen tidak berlaku eksplisit `not_applicable` (bukan nol karangan); instance IDX legacy (beli 15 bps, jual+pajak 25 bps, slippage 10 bps, leverage 1) menjadi satu instance dengan hasil Risk/SAKSI identik; contoh sintetis forex (komisi $3,50/lot/sisi, swap long −7, leverage 1:100) diuji di unit test tanpa jalur IDX; swap belum diterapkan ke SAKSI bar legacy; rename G-10 `account_margin_cap_idr`, `Tier2SkipReason::MarginCap`, `margin_cap_idr`, `Tier2Breakdown.margin_cap`; 6 mutasi tertangkap; build/test/clippy bersih, 99 test Rust (98 dijalankan; 1 test E2E BEI dilewati tanpa sampel); 0 gagal (PR #34) |
| T0-12 | Trait `MarketDataAdapter` + capability declaration; parser BEI menjadi adapter pertama | High | M | T0-04, T0-05 | G-07; ADR-033 | Selesai — trait `MarketDataAdapter`, `CapabilityDeclaration`/`check_requirement`, dan `BeiMarketDataAdapter` di `crates/data/src/adapter.rs` (`ingest_bei_directory` mendelegasikan ke adapter, `IngestionBatch` membawa `observations` universal); gating `data_quality` fail-closed (`has_data_quality_block`, hanya `FRESH` lolos) di Research (`ABSTAIN_INSUFFICIENT_DATA` + filter profile/history/Top Mover), Risk Event Gate (`LOCKOUT`), dan SAKSI (tanpa fill/TP/SL/timeout pada bar non-FRESH, freeze + `stale_mark`); perbaikan audit: test filter `data_quality` pada derivasi Market Profile (bar STALE/GAP tidak mengubah `avg_daily_value`/ATR), test filter `data_quality` pada mark floating PnL Tier-2 SAKSI, dan `check_requirement` disambungkan ke jalur konsumen worker (`fetch_for_research_saksi` memeriksa `CapabilityRequirement::bar()` sebelum data dipakai); digest ingest/DB tidak berubah; 8 mutasi tertangkap (5 awal + 3 perbaikan audit); build/test/clippy bersih (PR #28) |
| T0-13 | Trait `Strategy` + registry; pullback IDX di belakang trait; TP dari struktur | High | M | T0-04, T0-10 | G-09, G-11; ADR-034 | Selesai — trait `Strategy` murni + `StrategySpec` (`id`, `version`, `exit_kind`, `signal_family`, `data_requirement`) dan registry compile-time di `crates/research/src/strategy.rs` (`registry`, `find_strategy`, `require_strategy` fail-closed, `evaluate_strategy`); pullback IDX menjadi `IdxPullbackLimitV1` versi 1.1.0 dan dipanggil worker/test lewat registry; G-11: TP = prior 9-bar swing high dalam jendela struktur 10 bar, tick-rounded down, wajib > entry, tanpa TP valid → `ABSTAIN_NO_SETUP`; fixture T0-17 disesuaikan satu close histori (36.500 → 37.400) agar skenario TP/SL/unfilled tetap lolos net RR (TP 39.400 → 39.525, net RR 1.6175 → 1.6903); E2E BEI 2021-02-05: SIGNAL_CANDIDATE 53 → 49, ALLOW 53 → 0, semua kandidat ditolak karena net RR TP struktur < 1.50; 4 mutasi tertangkap; build/test/clippy bersih, 102 test Rust (101 dijalankan; 1 test E2E BEI dilewati tanpa sampel); 0 gagal; bergantung pada PR #34; merged (PR #35) setelah PR #34; definisi TP struktur diterima owner 19 Des 2026; test batas pembulatan tick dan TP = entry ditambahkan saat audit |
| T0-14 | Market Clock dari kalender di database | High | M | T0-05, T0-15 | G-06 | Selesai — migrasi `0002_venue_calendar.sql` (0001 tidak diubah) menambah tabel `venue_calendars` (provenance `source`, `source_status`, `calendar_version`, `valid_from`, `valid_to`, `recorded_at`), `venue_calendar_days`, dan `venue_calendar_sessions`; seed kalender legacy IDX berlabel `legacy_hardcoded_unverified` (2020-01-01..2021-12-31, 731 hari; tiga tanggal libur lama 2020-01-01/2021-01-01/2021-02-12 dipindah dari kode tanpa libur karangan; OD-06 tetap terbuka); `is_idx_trading_day` dihapus; `risk_event::evaluate_market_clock` murni tanpa jam sistem/I/O, memilih kalender venue yang berlaku pada `decision_date` dan tercatat `recorded_at <= decision_time` (versi terbaru deterministik), mengembalikan `Availability` per listing; kalender/tanggal hilang → `availability = None`, status `deferred_no_provider` (bukan `OPEN`), Event Gate `WARNING` eksplisit tanpa `LOCKOUT` otomatis (FR-EVENT-08); ambang shock 15%/18% pindah ke `config/event_gate.idx_exploratory_v0_1.toml` (loader fail-closed, versi+SHA-256, nilai sama, label eksploratif; worker `--event-gate-config`); hasil BEI dan fixture sintetis identik (pipeline BEI `7b708dc0a69064a31958c622b4863afb1db7c5f74654302d0c7c6336e4f261ba`, SQLite BEI `60762d53a85e7a57a73804a612bc3d764a387973affcb65da4524a94be0bc0dd`; sintetis pipeline `2fb5d6aa055b09335d99169dc44b4b52d73ec2526969d5fa58b3637c0f53bdcc`, SQLite `9f65f8630889037403f9a57b9881cda7b37d2fcf2da90b72633178db13bfb103`, golden replay `bf9aba8bfca01eee1eae8e1c85131eff9dadc55e0204d3a63f28cf72316a590f`); 122 test Rust lulus, 0 gagal; build/test/clippy bersih; 4 mutasi tertangkap (kalender hilang dianggap OPEN, hari libur diabaikan, Market Clock membaca jam sistem, ambang shock tidak dari config); merged (PR #41) |
| T0-15 | Skema SQLite universal dengan migrasi berversi | High | L | T0-03 s.d. T0-07, T0-21 | G-16; ADR-037 | Selesai — skema SQLite universal + migrasi berversi buatan sendiri di `crates/storage`: `migrations/0001_universal_schema.sql` di-embed via `include_str!` (identitas berlapis `venues`/`providers`/`canonical_instruments`/`listings` dengan `listing_id`, observasi `daily_bars`/`index_bars` dengan `availability`/`data_quality` terpisah, desimal TEXT, timestamp UTC TEXT, tanpa tabel tick; tabel IDX `instruments` dihapus), satu tabel `schema_migrations(version,name,checksum,applied_at)`, satu transaksi `IMMEDIATE` per migrasi + verifikasi checksum, dijalankan saat `open()`/`open_in_memory()`; DB versi lebih baru ditolak fail-closed; DB tanpa tabel versi (termasuk skema REAL lama) ditolak dengan pesan jelas tanpa diubah/dihapus/diadopsi; trigger append-only untuk `raw_artifacts` dan `saksi_runs`/`saksi_evidence_ledger`; persistensi ingest/research/SAKSI diarahkan ke kolom universal; hasil pipeline & digest SQLite identik dengan baseline (pipeline `7b708dc0a69064a31958c622b4863afb1db7c5f74654302d0c7c6336e4f261ba`, SQLite `60762d53a85e7a57a73804a612bc3d764a387973affcb65da4524a94be0bc0dd`, 8 artefak, 38.637 bar harian, 1.091 index bar, 3.236 listing, 2.424 trading state, 1 karantina); 112 test Rust lulus, 0 gagal; build/test/clippy bersih; 4 mutasi tertangkap (cek versi lebih baru dihapus, migrasi tanpa transaksi, trigger raw dihapus, trigger ledger dihapus); merged (PR #40); checksum migrasi dinormalisasi LF dan `.gitattributes` (`*.sql`, `*.toml` eol=lf) ditambahkan saat audit agar database lintas OS dan checkout CRLF tidak ditolak; **P0B-12 (Review, `docs/reports/P0B-12.md`):** first-open multi-proses & WAL retry dengan kunci `IMMEDIATE` + baca ulang versi per migrasi (`p17` 15/15 2-thread & 15/15 2-proses di Windows), penolakan versi bolong (`AUD-P0-STORAGE-23`), ketahanan jam mundur & presisi mikrodetik (`AUD-P0-STORAGE-25`), serta test koreksi harian tanpa `available_at` (`AUD-P0-STORAGE-29`); **P0A-13 bagian A (`docs/reports/P0A-13.md`):** `db_inspect` baca-saja + panduan backup/upgrade/rollback + PoC upgrade DB nyata (db1 v4→v11, recorder v8/v8/v6→v11, BEI v3→v11, `integrity_check` ok, rollback binary lama, binary lama menolak v11); bagian B BLOCKED; **P0A-18 (`Selesai`, `docs/reports/P0A-18.md`, `docs/reports/P0A-18-audit.md`):** migrasi `0013_event_natural_keys.sql` (kolom `occurrence` + backfill `ROW_NUMBER()`, 3 `UNIQUE INDEX` alami dengan `COALESCE(..., x'00')`, 6 trigger `no_update`/`no_delete` tabel event, 22 trigger `BEFORE INSERT` menolak `INSERT OR REPLACE` tanpa `PRAGMA recursive_triggers`), `INSERT ... SELECT ... WHERE NOT EXISTS` dan cek digest `ingestion_runs`, PoC `rusqlite` SQLite `3.46.0` & upgrade dua salinan DB nyata (BEI `v3→v13` `743,6 ms`, DB1 `v4→v13` `18.342,8 ms`, `0` baris hilang, `0` baris berulang, SHA-256 sumber identik), `9/9` mutasi tertangkap, `652` test lulus (`1` ignored), `38/38` SAKSI Python lulus, BEI nyata tetap `2.424` trading state; usul tutup `AUD-P0-STORAGE-15` dan `AUD-P0-STORAGE-30` |
| T0-16 | Engine host: job runner, kontrak job/report, mode daemon | High | L | T0-15 | G-08; ADR-024, ADR-028 | Selesai — migrasi `0003_engine_host.sql` (0001/0002 tidak diubah) menambah tabel `jobs`, `job_attempts`, dan `job_reports` (append-only, trigger menolak `UPDATE`/`DELETE`); tipe kontrak job/report di `crates/domain/src/job.rs` (`JobContract`, `JobScope`, `JobStatus` QUEUED/RUNNING/SUCCEEDED/FAILED/CANCELLED/TIMED_OUT, `AttemptOutcome`, `ErrorClass`, `NewJob`, `ReportContract` dengan `report_id`/`job_id`/producer/versi skema/cakupan/`generated_at`/`decision_time`/temuan/bukti pendukung/penentang/keterbatasan/referensi sumber/alasan/hash payload/`supersedes`, `Clock` + `FixedClock`; `job_id` deterministik dari `idempotency_key`, hash payload JSON kanonis); state machine di `crates/storage/src/jobs.rs` (key+payload sama mengembalikan job yang ada, key sama payload beda ditolak `IdempotencyConflict`; klaim antrean priority-FIFO; retry hanya kegagalan transien, terbatas `max_attempts` 1..=5, dicatat sebagai attempt baru di `job_id` sama; heartbeat; pembatalan kooperatif; hasil terlambat untuk job terminal diabaikan; job RUNNING tanpa heartbeat melewati `timeout_seconds` atau melewati `deadline` → `TIMED_OUT`; report divalidasi wajib alasan/sumber/hash dan dicatat tanpa diubah); eksekusi di `apps/worker` (`runner.rs` menjalankan keempat subcommand CLI lama `ingest-bei`, `verify-reproducibility`, `run-research-baseline`, `run-saksi-shadow` lewat job runner yang sama dengan output dan digest identik; `clock.rs` `SystemClock` di lapisan I/O; `daemon` mode memakai Tokio hanya di lapisan I/O dengan core sinkron via `spawn_blocking`, lock OS eksklusif pada `engine.lock` (`File::try_lock`: flock/LockFileEx) satu instance per data directory (instance kedua menolak berjalan; lock dilepas OS saat proses mati, termasuk crash), antrean diproses sampai berhenti bersih lewat sinyal atau file `engine.stop`/subcommand `stop-daemon`, lock dilepas saat stop bersih); dependency baru `tokio` (fitur `rt-multi-thread`, `time`, `signal`, `sync`, `macros`) hanya di `apps/worker` untuk loop daemon/sinyal/timer sesuai ADR-030; hasil BEI dan sintetis identik (pipeline BEI `7b708dc0a69064a31958c622b4863afb1db7c5f74654302d0c7c6336e4f261ba`, SQLite BEI `60762d53a85e7a57a73804a612bc3d764a387973affcb65da4524a94be0bc0dd`, research baseline 721 instrumen CLEAR 598/LOCKOUT 111/WARNING 12, SAKSI golden replay `afab0d46fd6e781709c54612f6d8e467d4c518480286ba80b8da9f12b7a917ac` exact match; sintetis pipeline `2fb5d6aa055b09335d99169dc44b4b52d73ec2526969d5fa58b3637c0f53bdcc`, SQLite `9f65f8630889037403f9a57b9881cda7b37d2fcf2da90b72633178db13bfb103`, golden replay `bf9aba8bfca01eee1eae8e1c85131eff9dadc55e0204d3a63f28cf72316a590f`); 147 test Rust lulus, 0 gagal; build/test/clippy bersih; 5 mutasi tertangkap (payload beda dengan key sama diterima, hasil terlambat mengubah status terminal, lock file dilewati sehingga dua instance berjalan, retry tanpa batas, report dapat di-UPDATE); keterbatasan: scheduler hanya antrean priority-FIFO sederhana tanpa availability Market Clock/kebijakan sumber daya (OD-19), belum ada Engine API/Tauri/Windows Service (T0-18), timeout/heartbeat kooperatif di checkpoint dalam satu eksekusi job blocking; merged (PR #42). Penguatan batch `P0B-13` (`Review`, `docs/reports/P0B-13.md`): `finish_attempt` & `heartbeat_job` wajib `attempt_number` (hasil basi pada `RUNNING`/`QUEUED` diabaikan); karantina baris aktif (`QUEUED`/`RUNNING`) rusak via `rowid` + tutup attempt terbuka tanpa mengubah kolom lain byte-for-byte dan membebaskan kuota `max_concurrent_jobs` tim; pemulihan CLI tanpa `list_jobs` (prefix `cli-` peka huruf) + `submit-job` menolak awalan `cli-` sebelum menyentuh DB; `engine.ready` untuk daemon/recorder sesudah `clear_stale_stop_file` + retry 200 ms; kanonisasi path DB & dual-dir lock untuk symlink; 584/584 test Rust lulus (termasuk E2E BEI), 38/38 SAKSI Python lulus, 14/14 mutasi tertangkap, 3/3 PoC daemon nyata lulus di Linux |
| T0-17 | Fixture sintetis untuk test end-to-end tanpa data provider | Medium | S | T0-12 | G-18 | Selesai — `DataOriginClass::SyntheticFixture` (`synthetic_fixture`) dan `SyntheticMarketDataAdapter` deterministik berbasis seed di `crates/data/src/synthetic.rs` (menolak `origin_class` non-sintetis, kapabilitas `Bar` penuh, tanpa akses jaringan); fixture berisi minimal 1 TP fill, 1 SL hit, 1 unfilled, 1 bar non-FRESH `STALE`, 1 bar zero-trade, 1 bar OHLC invalid yang dikarantina, plus index bar uptrend; test E2E `t0_17_synthetic_fixture` selalu berjalan tanpa data provider mencakup adapter → capability gate → ingest → SQLite round-trip → research → risk → event → SAKSI → evidence ledger → reprodusibilitas dua run (`received_at` berbeda) dengan digest kanonis dan golden replay identik; test E2E BEI lama tetap ada; 2 mutasi tertangkap (digest run kedua berubah karena `received_at` masuk digest; langkah validasi pipeline dilewati); build/test/clippy bersih, 95 test Rust (94 dijalankan; 1 test E2E BEI dilewati tanpa sampel); 0 gagal (PR #32) |
| T0-18 | PoC-02 build engine Windows dan jalan sebagai Windows Service | High | S | T0-16 | PoC-02 | Sebagian — implementasi selesai dan teruji build/test; langkah PoC-02 a–e (install/start, submit job, crash, restart OS tanpa login, stop/uninstall) belum dijalankan owner karena sesi agen non-admin. Implementasi: `apps/worker/src/service.rs` (logika lintas platform: data dir default `C:\ProgramData\AIGES\engine`, pemetaan kontrol SCM Stop/Shutdown→stop bersih, state machine StartPending→Running→StopPending→Stopped, log append UTC `engine.log`), `apps/worker/src/service_windows.rs` di belakang `cfg(windows)` (`service-run` memakai `run_daemon` + crate `windows-service 0.8.1`; Stop/Shutdown meminta stop lewat `engine.stop`; `service-install` membuat data dir di direktori khusus `AIGES` (layout lain ditolak), mengganti ACL `C:\ProgramData\AIGES` tanpa warisan `C:\ProgramData` (Users tidak lagi dapat menambah file; hanya SYSTEM/Administrators Full, LocalService RX dan Modify pada data dir; diverifikasi lewat SID), menyalin binary ke `%ProgramFiles%\AIGES\bin\aiges-worker.exe` (bukan folder yang dapat ditulis user biasa, mencegah penanaman DLL), mendaftarkan service `AIGESEngine` auto-start akun LocalService tanpa fallback LocalSystem, recovery restart 5/30/60 dtk termasuk non-crash failure, verifikasi konfigurasi + rollback; `service-uninstall` stop bersih lalu hapus service tanpa menghapus data; lock OS `File::try_lock` tidak diubah), `daemon.rs` menambah callback log, `main.rs` menambah `service-run`/`service-install`/`service-uninstall` (stub error di non-Windows) serta `submit-job`/`job-status` sebagai entry point operator sementara, `storage` open menambah busy timeout 5 dtk. Dependency baru hanya `windows-service = "0.8"` di `[target.'cfg(windows)'.dependencies]` apps/worker. Bukti: build/test/clippy/rustfmt bersih; 162 test Rust lulus 0 gagal (161 dijalankan + 1 E2E BEI self-skip tanpa sampel; dengan `AIGES_BEI_SAMPLES_DIR=data/bei-samples` 162 dijalankan); build release msvc lulus (`target/release/aiges-worker.exe` 6.109.696 byte); `service-run` dari console gagal tertutup tanpa membuat lock/log; digest BEI dan sintetis identik. Langkah owner + tabel bukti di [`research/poc/windows-service/README.md`](../../research/poc/windows-service/README.md). Keterbatasan: stop kooperatif baru terlihat setelah job selesai; upgrade exe perlu uninstall dulu; LocalService hanya diberi akses data dir + bin dir; belum ada Engine API/Tauri. merged (PR #44); **P0A-13 (Review, `docs/reports/P0A-13.md`):** bagian A selesai di VPS; bagian B (PoC-02 a–e) BLOCKED menunggu owner di laptop |
| T0-19 | PoC-03 build core untuk target Android | Medium | S | T0-08 | PoC-03 | **Tidak diperlukan (K-1, 20 Des 2026)** — Android hanya client tanpa engine, sehingga test core di perangkat/emulator tidak lagi dibutuhkan; bukti build yang sudah ada tetap: build lulus di Windows owner 19 Des 2026 dengan toolchain terpasang (NDK 30.0.16248370, platform android-37.0, build-tools 36.0.0, `cargo-ndk 4.1.2`, target Rust `aarch64-linux-android`): `cargo ndk -t arm64-v8a -P 21 build --locked` exit 0 (6m 08s) dan `test --no-run` exit 0 (1m 02s) untuk `aiges-domain`, `aiges-data`, `aiges-research`, `aiges-risk-event`, `aiges-saksi-stats`, `aiges-storage`; 6 test binary ELF AArch64 terbentuk; test belum dijalankan di perangkat/emulator (`adb devices` kosong, tanpa system image); tanpa perubahan dependency; detail di [`research/poc/android-core-build/README.md`](../../research/poc/android-core-build/README.md); `OD-16` tidak berubah |
| T0-20 | CI otomatis: build, test, clippy | Medium | S | — | RULES Bab 4 | Selesai — workflow `.github/workflows/ci.yml` di Linux dan Windows untuk setiap PR dan push ke `main`: `cargo build --workspace --locked`, `cargo test --workspace --locked` (E2E BEI live dikecualikan dari hitungan lulus dan dijalankan terpisah yang mewajibkan penanda `SKIPPED`), `cargo clippy --workspace --all-targets --locked -- -D warnings`, suite referensi Python SAKSI (`unittest test_ref` + `run.py`) dan gagal bila `tests/saksi_reference` berubah; `cargo fmt --check` belum diaktifkan karena seluruh repo belum bersih rustfmt (mis. `crates/data/src/bei_identity.rs`); tanpa secret (PR #29) |
| T0-21 | PoC-09 migrasi SQLite buatan sendiri | High | S | T0-01 | PoC-09; ADR-037, `TO-03` | Selesai — diulang di Windows owner 19 Des 2026: 9/9 skenario PASS (termasuk kill `TerminateProcess` di tengah migrasi 200.000 baris, versi lebih baru ditolak, checksum mismatch ditolak, WAL aktif) + uji mutasi hapus transaksi → S3 FAIL `half_done_exists=true` (dipulihkan, run normal kembali 9/9 PASS); timing Windows fresh 167,15 ms, noop 89,54 µs; tanpa perubahan kode PoC; merged (PR #38) |

### 4.2 P0-A — Data Foundation

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| A-01 | Validasi provider forex (lisensi, bid/ask, gap, DST, biaya) terhadap empat syarat penutupan `OD-01`: histori bid/ask, lisensi, metadata dan kalender, biaya historis terobservasi/estimasi | Critical | M | Tahap 0 | `OD-05`, `OD-01`, `FR-DATA-01` | Selesai (dengan keterbatasan berlabel, 20 Des 2026) — PoC-05 ([`research/poc/exness-api/README.md`](../../research/poc/exness-api/README.md)) + revision-check >1 jam (0 bar direvisi di 6 pasangan/TF) + live action 7 major H1 ([`research/p0-a/exness-h1-backfill/summary.json`](../../research/p0-a/exness-h1-backfill/summary.json)); `OD-01` ditutup dengan keterbatasan berlabel oleh owner |
| A-02 | Validasi venue/provider crypto | Critical | M | Tahap 0 | `OD-05` | Selesai — ToS Binance diterima untuk riset pribadi (K-9, 21 Des 2026; cek ulang sebelum P2). Sebelumnya Sebagian — batch `P0A-02` (`docs/reports/P0A-02.md`, `research/poc/binance-api/README.md`): PoC read-only Binance Spot (`BTCUSDT`, `ETHUSDT`) membuktikan butir 1–7 & 9 PASS (akses DNS/HTTPS tanpa sinkhole, `exchangeInfo` & limiter 75%, kedalaman `1d`/`1h` sejak `2017-08-17` UTC, 4/4 pembanding 1 bulan REST vs arsip & `.CHECKSUM` 100% identik, WS `bookTicker` 31 mnt `443.433` tick valid / `0` `ask<bid` + reconnect OK, revisi `3638s` identik, kalender 24/7 + maintenance per-event sebagai masukan A-10, catatan OJK); butir 8 (ToS penyimpanan lokal) `INCONCLUSIVE` menunggu konfirmasi tertulis owner |
| A-03 | Validasi provider saham: CFD saham US Exness (K-7; BEI/TICMI dicabut dari P0) | Critical | M | Tahap 0 | `OD-05` | Sebagian (22 Des 2026, batch `P0A-04`, `docs/reports/P0A-04.md`, `research/p0-a/exness-stock-cfd/README.md`) — 103 instrumen kategori `Stocks` tersedia di akun demo Standard (butir 1 PASS), kondisi 5 simbol likuid lengkap (butir 2 PASS; `digits=2`, `contract_size=100`, `vol_min/step=0.01`, `margin=0.05`, swap negatif), survivorship bias dilabeli (butir 9 PASS), limiter dengan pacing 346 req 0× 429 (butir 8 PASS); **belum terbukti:** 103/103 `trading_disabled`, 0 sesi `enabled`, `getCandleHistory` `404 MARKET_INSTRUMENT_NOT_FOUND` untuk `AAPL/MSFT/NVDA/AMZN/TSLA` → butir 3, 4, 5 FAIL, 6 INCONCLUSIVE, 7 NOT RUN (`P0A-04-F1`); blocker P0A-05 |
| A-04 | PoC-05 kapabilitas data dan eksekusi Exness Trader API | High | M | — | PoC-05, `OD-05` | Sebagian — REST read-only, 7 major FX, kedalaman D1/H1 (2019–2026) & M15/M1, kualitas, pembanding Dukascopy, dan WS handshake/reconnect terukur di akun demo; uji revisi ≥1 jam lulus (0 bar direvisi, 20 Des 2026); WS ticks ≥30 mnt jam pasar aktif menunggu sesi pasar buka ([`research/poc/exness-api/README.md`](../../research/poc/exness-api/README.md)) |
| A-05 | Pilih instrumen contoh dan adapter jalur mendalam (arah owner: forex major sebagai kandidat; ditutup setelah A-01 membuktikan empat syarat) | Critical | S | A-01 s.d. A-04 | `OD-01`, `FR-EVIDENCE-03` | Selesai (20 Des 2026) — keputusan owner (PRD Bab 15.4): 7 forex major via H1 bid/ask Exness Trader API (demo, mulai 2019-03-25); D1 diagregasi AIGES (B-11) |
| A-06 | Adapter forex | High | L | A-01, T0-12 | `FR-EVIDENCE-01`, `FR-DATA-01` | Selesai (20 Des 2026, PR `feat/a06-exness-forex-adapter`) — `crates/data/src/providers/exness/` (klien HTTP blocking GET-only, Ed25519, rate limiter headroom ≤0,75, demo guard fail-closed, `ExnessMarketDataAdapter` + `CapabilityDeclaration`, validasi forex & Decimal teks), migrasi `0004_intraday_bars.sql`, `apps/worker` Windows Credential Manager (`AIGES/exness-demo`) + job `backfill_provider_bars` idempoten & crash-resumable; live action 7 major 337.413 bar H1 (674.826 observasi Bid/Ask), 0 karantina, DB1==DB2 digest identik (`2e06cd37...`), crash-resume lulus 0 duplikat ([`summary.json`](../../research/p0-a/exness-h1-backfill/summary.json)); **P0A-21 (`Selesai`; `docs/reports/P0A-21.md`, `docs/reports/P0A-21-audit.md`):** agregasi murni H1→D1 (`00:00` UTC, `merge_sunday_into_monday`/`calendar_day`, tanpa D1 broker), migrasi `0014_derived_daily_bars.sql` (2 tabel append-only dengan trigger `UPDATE`/`DELETE`/`INSERT` + `rowid` tanpa default kolom kunci), CLI `derive-daily-bars`, PoC DB1 `v4→v14` (`28.224` bar harian, `674.826` tautan H1, `0` bar Sabtu/Minggu, `0` perbedaan vs pembanding Python, `EURUSD` rerun idempoten), `676` test lulus (`1` ignored), `38/38` SAKSI Python lulus; audit memperbaiki H1 telat yang terbaca keputusan lama (`P0A-21-A1`) dan tiga temuan lain; crypto hanya data uji, belum dipakai job riset; `F-10` ditutup |
| A-07 | Adapter crypto: Binance (riset/histori) + CFD crypto Exness (venue) (K-8) | High | L | A-02, T0-12 | `FR-EVIDENCE-01` | Berjalan — `P0A-03-F1` diperbaiki di kode (PR #78); tersisa digest baseline baru dari ingest ulang di PC. **P0A-16 (Review; `docs/reports/P0A-16.md`):** ingest ulang 7 pair forex + `BTCUSD`/`ETHUSD` ke dua DB baru VPS (18 job `SUCCEEDED`, 0×429, 0×401/1001, 0 koreksi/duplikat/karantina); digest `db1` = `db2` untuk forex dan `ETHUSD`, tetapi `BTCUSD` berbeda karena revisi `volume` provider (`P0A-16-F1`), sehingga kriteria 1 crypto FAIL; batch dihentikan sebelum rekonsiliasi/sampel dan PR dibiarkan terbuka. Batch `P0A-03` (`Selesai`; `docs/reports/P0A-03.md`): adapter Binance Spot (REST + arsip `.CHECKSUM`, limiter weight headroom 0,75) + registrasi Exness per kategori (`AUD-2212-1` ditutup) + label recorder `live_crypto_cfd`; bukti live: Binance `BTCUSDT`/`ETHUSDT` 81.820 bar H1 sejak `2017-08-17T04:00Z` (293 request, 0× 429, digest identik 2 DB, rerun 0 duplikat), Exness `BTCUSD`/`ETHUSD` 67.893 bar berpasangan (68 request, 0× 429, digest identik 2 DB), perbandingan venue & spread bps tercatat; Gate A, B, C, D, F PASS; **Gate E FAIL**: digest `EURUSD` H1 `c696b8a6…` → `8a832aeb…` karena regresi `main` `41580ec` (`P0A-03-F1`, terbukti pada `main` `a1b498e`); temuan lain `P0A-03-F2` (401/1001 clock-skew gagal PERMANEN), `F3` (spread pips crypto), `F4` (kalender crypto); `Selesai` menunggu batch perbaikan `P0A-03-F1`. P0A-12 (Selesai dengan catatan, K-34; `docs/reports/P0A-12.md`): pacing `rate_limiter.rs` min_gap per-operasi dan global; Gate C live di VPS 25 Des 2026 **`INCONCLUSIVE`** (SEBELUM 337/337 ok, 0× 429, 114,46 dtk; SESUDAH 337/337 ok, 0× 429, 114,30 dtk; `P0A-04-F2` belum terbukti kontras live); pesan gagal 401/1001 membawa jumlah retry, selisih jam, dan jumlah 429; kriteria 1 (reproduksi `P0A-03-F2`) **INCONCLUSIVE** — `P0A-03-F2` tetap terbuka; `F-33` tidak ditautkan. **P0A-11 (Selesai; `docs/reports/P0A-11.md`, `docs/reports/P0A-11-audit.md`):** payload mentah tersimpan gzip sebelum normalisasi (migrasi `0011`, indeks append-only, nomor akun disamarkan) dan DB bisa dibangun ulang tanpa jaringan lewat `rebuild-from-raw`. PoC BTCUSD H1 30 hari: `159.988 B` menjadi `34.983 B`, perkiraan 7 major sejak 2019 `~15,64 MB`. **P0A-17 (Selesai; `docs/reports/P0A-17.md`):** mata uang Exness & Binance wajib dari provider, forex dibatasi ISO 4217 aktif, spread crypto dalam `bps` (`Decimal`) & forex tetap `pips`, `rebuild-from-raw` kompatibel DB lama dengan digest identik, `scope.market`/hash `job-contract-v2` tetap beku (K-24), 617 test Rust lulus (1 pra-ada `ignored`) + 22/22 mutasi M1–M21 `KILLED`. |
| A-08 | Adapter saham (CFD saham US Exness, K-7) di kontrak universal | High | M | A-03, T0-12 | `FR-EVIDENCE-01` | Terhalang — CFD saham US `trading_disabled` di akun ini (`P0A-04-F1`), dan Exness menyatakan Trading API belum mendukung saham; menunggu PoC histori lewat MT5 (K-29); batch `P0A-05` |
| A-09 | Registry dan Market Profile berversi tiga kelas | High | M | A-06, batch P0A-17; A-08 hanya untuk bagian saham (K-16) | `FR-RESEARCH-01`, `FR-EVIDENCE-02` | Belum mulai |
| A-10 | Kalender/availability per venue atau `deferred_no_provider` | High | M | T0-14 | `FR-EVENT-01`, `07`, `08`; `OD-06` | Sebagian (20 Des 2026, keputusan owner 2.3, PR `fix/exness-body-retry-a10`) — Market Clock murni tunggal di `crates/domain/src/calendar.rs` (`evaluate_market_clock`, `evaluate_market_clock_at`, `evaluate_all_registered_venues`, `time_in_session_window` batas eksklusif `[open, close+1s)` tanpa kedipan midnight F-42), inventaris per venue `market-clock-status` (BEI/IDX `legacy_hardcoded_unverified` 2020–2021 & `deferred_no_provider` di 2026; Exness FX `exness_trade_sessions` / `provider_reported` + overlay libur config `owner_config_unverified`; venue tanpa kalender selalu `deferred_no_provider` tanpa `LOCKOUT` otomatis), timer refresh kalender harian UTC di `recorder_runner.rs` (F-42); **belum selesai:** kalender ekonomi/resmi (OD-06, P0A-06). P0A-12 (Selesai dengan catatan, K-34; `docs/reports/P0A-12.md`): `exness_venue_calendar_id_for_listing` hanya menerima listing ID lengkap `exness:EXNESS_OTC:<simbol>:<kontrak>` → `EXNESS:{simbol}`; test `evaluate_event_gate`: EURUSD 25 Des `LOCKOUT`, kontrol venue `EXNESS_OTC` bukan `LOCKOUT`, BTCUSD 25 Des dan EURUSD Rabu 23 Des bukan `LOCKOUT`. Fungsi belum dipanggil job mana pun; `AUD-P0-DATA-14` tetap terbuka sampai disambungkan di P0B-09. **P0A-17 (Selesai; `docs/reports/P0A-17.md`):** `config/venue_calendar.exness_v0_3.toml` per instrumen (`exness_calendar_v0.3`, loader ketat maks 366 hari & anti-duplikat), peringatan jendela 14 hari saat start & refresh harian, DST `America/New_York` (`chrono-tz`), tutup awal 24 Des + peringatan mismatch provider/config, kalender crypto Exness tersimpan sebelum halaman 1 (tanpa overlay libur forex), Binance `deferred_no_provider`, dan evaluasi gap historis per instrumen pada tanggal bar + snapshot `historical_calendar` (K-25, menutup `AUD-P0-DATA-15`); `F-08` tetap `DEFERRED` menunggu owner. |
| A-11 | Price Recorder di engine daemon dengan deteksi gap, rekaman bertingkat, buffer sebelum sinyal, kapasitas watchlist, format lossless dan retensi sesuai hasil PoC-10; ulang PoC-01 dan PoC-08 di perangkat target | Critical | L | T0-16, A-06 (deviasi dependensi 2.1: dimulai untuk forex 7 major; A-07/A-08 menyusul), PoC-10 | `FR-DATA-02`, `FR-DATA-10`, `FR-DATA-11`, `FR-PLAT-01`, `NFR-07`; `TO-07` | Sebagian — batch P0A-10 (Selesai; `docs/reports/P0A-10.md`): perbaikan `P0A-01-F1` (noise serialisasi float provider dipulihkan lossless ≤1e-9 tick; presisi ekstra nyata tetap ditolak; `serde_json` `arbitrary_precision`) dan `P0A-01-F2` (batching 256 tick / 5 dtk per instrumen, flush saat disconnect/shutdown, gap restart tercatat) lulus test + mutasi M1–M5; live London–NY overlap 61 mnt (`2026-12-21T14:49:42Z..15:50:43Z`, jendela disetujui owner): `23.707` tick, **0 ditolak (0,00%)**, `0%` `missing_event_ts`, 2× disconnect + 14 gap, crash/restart 14/14 segmen utuh + 7 restart gap; **K-P10 #3 median PASS `4,006 GB/thn`, p95 FAIL `6,867 GB/thn` > 6** (`P0A-10-F4`, diterima owner dengan basis median, K-15); `A-11` tetap Sebagian sampai P0A-08 (crypto/saham); **P0A-19 (`Selesai`; `docs/reports/P0A-19.md`):** penjaga akun demo recorder (`AUD-P0-WORKER-30`) dan penahanan/pelepasan 3 lock daemon (`JobAbandoned` vs `Clean`) dijaga test nyata via server HTTPS ephemereal lokal (fitur `test-tls-extra-root` khusus `[dev-dependencies]`, `cargo tree` normal bersih), `7/7` mutasi M1–M7 `KILLED`, `AUD-P0-WORKER-35` direproduksi 3/500 gagal di Windows lalu diperbaiki di `recorder_runner.rs` + test regresi dan diverifikasi `500/500` lulus di Windows (250 idle + 250 load), `643` test Rust lulus (1 pra-ada `ignored`); bukti sebelumnya: batch P0A-01 (`docs/reports/P0A-01.md`, [`summary.json`](../../research/p0-a/price-recorder-live/summary.json)): rekaman live 7 major OPEN 61 menit (`2026-12-21T04:48:15Z..05:49:15Z`, `9.142` tick, `0%` `missing_event_ts`, 7 kalender provider tersimpan, 2× disconnect + 14 gap tercatat, crash `Stop-Process -Force` + restart membuka segmen baru & segmen lama 13/13 utuh F-37, v1 `recorder-weekend` tetap terbaca), **tetapi Gate C FAIL**: `P0A-01-F1` (`10.524` tick = 53,5% ditolak `invalid_or_lossy_bid`/`ask` pada payload JSON number) dan `P0A-01-F2` (K-P10 #3 FAIL: `84,35 B/tick` akibat `7.982` frame flush / `1,15` tick per frame → proyeksi `13,26 GB/thn` median / `15,16 GB/thn` p95 > batas `6 GB/thn`); butuh batch perbaikan kode sebelum A-11 Selesai, serta P0A-08 untuk crypto/saham |
| A-12 | Audit secret dan packaging | Medium | S | — | `NFR-01`, `NFR-02` | Selesai (20 Des 2026, PR `chore/a12-secret-packaging-audit`) — pemindai secret zero-dependency `apps/worker/src/bin/aiges-audit.rs` (file ter-track, riwayat penuh `git log -p --all`, `agent-reports/`, `research/**/results`, `config/`, allowlist beralasan eksplisit) terpasang sebagai gate CI `secret-audit` di `.github/workflows/ci.yml`; checklist packaging NFR-02 (`docs/packaging-checklist.md`) + `packaging-audit` dry-run lulus pada `target/release` dan staging bersih; riwayat `main` bersih (0 secret; 1 temuan High **F-60** pada branch paralel belum ter-merge PR #56 dilaporkan tanpa nilai); 2/2 mutasi tertangkap |
| A-13 | Metadata berita (opsional) | Low | S | A-09 bagian forex dan crypto (K-16) | `FR-DATA-09`, `OD-14` | Belum mulai |

### 4.3 P0-B — Research Baseline

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| B-01 | Spesifikasi tertulis 1–2 strategi awal, dikunci versinya. Arah owner: baseline kandidat EWMAC 16/64 harian biner, SL ATR, exit signal reversal, tanpa TP tetap | Critical | M | A-01, A-05, A-06 (K-16; semula M-P0-A) | `OD-17`, `OD-21`, `FR-RESEARCH-05`, `FR-RISK-15` | Menunggu keputusan |
| B-02 | Implementasi strategi awal di registry | High | M | B-01, B-06, B-11, T0-13; batch P0A-12, P0A-16, P0A-21 | `FR-RESEARCH-04`, `06`, `07` | Belum mulai |
| B-03 | Market Discovery: snapshot prioritas/non-prioritas, Top Mover, evaluasi | High | L | A-09 bagian forex dan crypto; bagian saham menunggu A-08 (K-16) | `FR-RESEARCH-02`, `16`, `17` | Belum mulai |
| B-04 | Risk Tier 1: sizing desimal (planned dan stressed), batas margin, net RR, TP setelah biaya, pemisahan ABSTAIN/REJECT, risiko gabungan, leverage efektif dan exposure, stres agregat | Critical | M | T0-10, T0-11 | `FR-RISK-01` s.d. `06`, `09`, `15` s.d. `17`, `19`; `OD-03`, `OD-22`, `OD-23` | Selesai — batch `P0B-03` (`docs/reports/P0B-03.md`, PR #70): B-04a (`crates/risk-event/src/tier1.rs`, `config/master_rules.tier1_exploratory_v0_1.toml`, `config/gap_profile.synthetic_test_v0_1.toml`, `config/cost_model.fx_exploratory_v0_1.toml`) sizing desimal `planned_risk`/`stressed_risk`, batas margin 30%, net RR, 5 dimensi exposure & leverage efektif, konversi kurs point-in-time; B-04b (`crates/risk-event/src/portfolio.rs`, `crates/risk-event/src/gapcal.rs`, `config/master_rules.tier1_exploratory_v0_2.toml`, `config/gap_profile.exness_fx_h1_v0_1.toml`, `apps/worker/src/bin/aiges-gapcal.rs`): risiko gabungan tanpa hitung ganda (`FR-RISK-16`), stres agregat portfolio + swap band + profil gap bersyarat (`FR-RISK-19`, `OD-22a`–`22e`), circuit breaker rugi harian 00:00 UTC (`FR-RISK-04`, `OD-23a/b`), SL hilang = notional penuh × faktor stres + blokir entry (`OD-23c`), cluster per mata uang/crypto (`OD-23d`), kalibrasi G 7 major dari H1 Exness (cross p99 > intra p99 7/7), F-73 & F-75 tertutup; 301 test passed / 1 ignored (+22), M1–M11 tertangkap; catatan: angka `OD-03` masih asumsi eksplorasi `exploratory_assumption_od03_open`, 23e/23f ditunda ke P1/P2 |
| B-05 | Event Gate per profile | Critical | M | A-10 bagian kalender venue (P0A-12, P0A-17); bar harian forex dan crypto (P0A-21); ambang shock per kelas pasar (keputusan owner); kalender ekonomi menunggu `OD-06` | `FR-EVENT-02`, `03`, `05` | Belum mulai |
| B-06 | Trade Proposal hipotetis dan data Signal Card per akun | Medium | M | B-04 | `FR-UX-01` | Selesai — batch `P0B-10` (`docs/reports/P0B-10.md`): tipe `HypotheticalTradeProposal` (`trade-proposal-v1`, mode `hypothetical`) dan `SignalCard` (`signal-card-v1`) per akun di `crates/risk-event/src/signal_card.rs` dengan seluruh 11 bagian tabel PRD 7.10 (`FR-UX-01`), `CardField<T>` beralasan tanpa `0`/teks kosong pengganti, salin angka verbatim dari `Tier1RiskAssessment`/`PortfolioRiskAssessment`, exit `signal_reversal` menandai TP/net RR `not_applicable`, budget harian `Unknown`/tanpa portfolio dan rekam jejak SAKSI `unavailable` beralasan; 570 test workspace lulus (+8), 7/7 mutasi tertangkap; **Modul saja**, disambung ke job asli di `P0B-06` |
| B-07 | Job research per kelas pasar; registry tim/peran | High | M | T0-16 | `FR-BOT-01`, `02`, `04`, `05` | Sebagian — gerbang penerimaan tim (`FR-BOT-04`) sudah tersambung ke `submit-job`, `run-research-baseline`, `run-saksi-shadow`, dan daemon lewat batch `P0B-11` (`docs/reports/P0B-11.md`: migrasi `0010_job_team_admission.sql`, `JobType::required_permission`, `submit_research_job` dalam satu transaksi `IMMEDIATE`, pemulihan job CLI terputus `P0B-11-A1`, `submit_job` menolak jenis riset, daemon mengakhiri antrean lama `team_id IS NULL`, kontrak `job-contract-v2` K-24, dan penurunan `scope.market`/`scope.instruments`), tetapi `schedule_team_work` (`FR-BOT-02`) dan `SharedTeamReport` (`FR-BOT-01`, `FR-BOT-05`) belum dipanggil job mana pun dan belum punya batch. Sebelumnya batch `P0B-02` (`docs/reports/P0B-02.md`): registry tim/peran, validator murni, scheduler Market Clock, `SharedTeamReport`, dan CLI tim. Kebijakan sumber daya Manager final tetap menunggu `OD-09`/`OD-19` (P1) |
| B-08 | Validator anti-lookahead, dedup, umur sinyal | High | S | B-02 | `FR-RESEARCH-04`, `10` | Belum mulai |
| B-09 | Kontrak forecast/gerbang, keluarga sinyal, dan penggabungan forecast bersih | High | M | T0-13 | `FR-RESEARCH-21`, `FR-RESEARCH-06` | Selesai — batch `P0B-01` (`docs/reports/P0B-01.md`): kontrak tipe & loader config ber-hash (`crates/domain/src/forecast.rs`, `config/forecast_combination.exploratory_v0_1.toml`), mesin penggabungan murni satu-keluarga-satu-suara + gerbang pasca-forecast + catatan counterfactual (`crates/research/src/forecast.rs`); 259 test workspace lulus (+9) + 6/6 mutasi tertangkap; angka OD-17 tetap berlabel `exploratory_assumption_od17_open` |
| B-10 | Kontrak event exit (validitas, urutan, idempotensi) dan pencatatannya di ledger | High | S | T0-13 | `FR-RESEARCH-22` | Selesai — kontrak `ExitEvent` (`exit-event-v1`) dan validator murni `validate_exit_event` (`crates/domain/src/exit_event.rs`, tanpa I/O/jam sistem), pencatatan append-only Evidence Ledger (`crates/storage/migrations/0007_exit_event.sql`, `crates/storage/src/exit_events.rs`: `exit_events` + `exit_event_journal` dengan trigger anti-UPDATE/DELETE, idempoten lintas restart); 228 test workspace lulus (+17 test baru B-10) + 3/3 mutasi tertangkap; eksekusi event oleh SAKSI di luar scope (C-track) |
| B-11 | Dokumen pra-registrasi baseline: parameter, universe, periode IS/OOS, model biaya, definisi bar harian, kriteria evaluasi; diberi hash sebelum histori dibuka | Critical | S | B-01, A-01 | PRD Bab 12.4, `SP-03` | Belum mulai |

### 4.4 P0-C — SAKSI

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| C-01 | Fill berbasis sisi bid/ask, latency, jenis order, event exit, timeout, dan model fill data bar | Critical | L | A-06, B-04, B-10, C-07 suite v1 (K-16; semula M-P0-B) | `SAKSI-C01` s.d. `C04`, `SAKSI-C05`, `C06`, `C07`, `C08`, `C09`, `C11`, `C15`; `OD-15` (sebagian diputuskan); G-12 | Menunggu keputusan — sisa OD-15 dan O-13 untuk model fill (`P0C-01`). **P0C-09 (`Selesai`; `docs/reports/P0C-09.md`):** versi harga K-27 final (`known_at_use_v1`), migrasi `0012` append-only (`saksi_run_price_versions`, `saksi_decision_price_snapshots`), pemuatan bar sekali per run (`AUD-P0-STORAGE-27`, benchmark 300k bar × 100 tanggal `263,89 → 92,09 dtk` / CPU `219,24 → 42,43 dtk`, digest identik), `capture_pre_signal_snapshot` dari bar keputusan, pembaca bukti menolak run lama, 632 test lulus (1 pra-ada `ignored`) + 11/11 mutasi M1–M11 `KILLED` |
| C-02 | Portfolio simulation minimum dengan daily loss berboundary, drawdown tiga horizon, risiko gabungan, cluster, dan stres | High | M | C-01; batch P0B-14 | `SAKSI-C12`; `FR-RISK-18`, `FR-RISK-20` | Belum mulai |
| C-03 | Integritas ledger dua arah dan rekonstruksi independen | High | M | C-01 | `FR-SAKSI-06`, `07`; `SAKSI-C13`; `TP-07` | Belum mulai |
| C-04 | Suite oracle, mutation test, sensitivity sweep; implementasi cocok 100% dengan expected result suite sintetis yang berlaku | Critical | L | C-01, C-02, C-07 | `TP-04`, `TP-05`, `SAV-03`, `FR-SAKSI-22` | Belum mulai |
| C-05 | Laporan Technical PASS dan Simulation Assumption Validity terpisah | High | S | C-03, C-04, C-06 (`TP-09`), C-08 (`TP-04`, `SAV-03`), B-02, B-08 (`TP-10`) | `TP-01` s.d. `TP-10`, `SAV-01` s.d. `03` | Belum mulai |
| C-06 | Evidence operasional dua kelas non-mendalam | High | M | C-03, A-07, A-08, A-09, B-03, B-05 (`TP-09`) | `FR-EVIDENCE-04`, `TP-09` | Belum mulai |
| C-07 | Suite uji sintetis tiga kelompok dan evaluator referensi independen | Critical | M | — | `FR-SAKSI-22`; ADR-038 | Sebagian — desain v1 terkunci, evaluator dan expected result tersedia (PR #19, #20); P-11 v1.1 Proposed Change (PR #21, `OD-22`) |
| C-08 | Kualitas tick, celah feed, dan pemisahan biaya terobservasi/estimasi dengan sweep swap | High | M | C-01; batch P0A-08 (rekaman forex dan crypto) | `FR-SAKSI-20`, `FR-SAKSI-21`, `SAKSI-C08`, `SAKSI-C14` | Belum mulai |
| C-09 | Laporan counterfactual per gerbang dan per asal instrumen | Medium | S | C-03 | `FR-SAKSI-03`, `FR-SAKSI-05`, `FR-RESEARCH-21`, `SAKSI-C10` | Belum mulai |

### 4.5 P0-D — Statistical Evaluation

| ID | Task | Prioritas | Ukuran | Dependensi | Rujukan | Status |
|---|---|---|---|---|---|---|
| D-01 | Owner menetapkan angka ambang statistik | Critical | S | — | `OD-08` | Menunggu keputusan |
| D-02 | Protokol pra-registrasi terkunci dan trial registry (memakai B-11 untuk baseline) | Critical | M | D-01, B-11 (K-16; semula juga M-P0-C) | `FR-SAKSI-08`, `SP-03` | Belum mulai |
| D-03 | Block bootstrap, walk-forward, koreksi multiple testing | Critical | L | D-02, C-05 (PRD 13.3 butir 2) | `SP-01` s.d. `SP-08`; G-17 | Belum mulai |
| D-05 | Benchmark nol: random entry dan buy-and-hold ber-vol-target dengan biaya dan exit identik | High | S | D-02, C-05 (PRD 13.3 butir 2) | `SP-03` | Belum mulai |
| D-04 | Laporan statistik dan keputusan PASS/INCONCLUSIVE/FAIL | High | M | D-03, D-05 (`SP-03`) | `FR-EVIDENCE-03` | Belum mulai |

### 4.6 P1 — Expansion

Gelombang P1 berukuran XL dan **wajib dipecah menjadi task** saat P1 dibuka. Requirement per gelombang ada di Bab 8.

| ID | Epic | Prioritas | Ukuran | Dependensi | Status |
|---|---|---|---|---|---|
| P1-E1 | P1.1 Adapter coverage | High | XL | M-P0-D | Belum mulai |
| P1-E2 | P1.2 Research expansion: lifecycle, strategy library, Strategy Builder, router | High | XL | M-P0-D | Belum mulai |
| P1-E3 | P1.3 Calibration, evidence, drift, fitur pembeda | Medium | XL | M-P0-D | Belum mulai |
| P1-E4 | P1.4 Engine API, client Tauri (Windows, Linux, Android), UI/UX, cara pakai, profil koneksi (`FR-PLAT-06`); PoC-04 lebih dulu | High | XL | M-P0-D, PoC-04 | Belum mulai |
| P1-E5 | P1.5 Dry-run safety | Critical | XL | P1-E4 | Belum mulai |

### 4.7 P2 — Execution dan produksi

| ID | Epic | Prioritas | Ukuran | Dependensi | Status |
|---|---|---|---|---|---|
| P2-E1 | Adapter Exness Trader API, state machine order, dan order manual (`FR-BOT-29`) | Critical | XL | P1-E5, PoC-05 | Belum mulai |
| P2-E2 | Bridge MT4/MT5 (opsional), manajemen akun MT5 Managed/Attach (`FR-BOT-28`) | Medium | XL | P2-E1, PoC-06, PoC-07, PoC-11 | Belum mulai |
| P2-E3 | Level otomasi L2–L3 dan full-auto | High | XL | P2-E1 | Belum mulai |
| P2-E4 | Server lisensi, rilis bertanda tangan, EULA | High | XL | P1-E4, `OD-20` | Belum mulai |
| P2-E5 | Demo → canary → live dengan otorisasi owner per tahap | Critical | XL | P2-E1, P2-E3 | Belum mulai |

### 4.8 Requirement penyelarasan v0.15 (dari dev note ide fitur, 20 Des 2026)

16 ide di `docs/dev-notes/2026-12-19-ide-fitur-rekomendasi.md` dipromosikan menjadi requirement (PRD Lampiran D). Dikerjakan pada fase masing-masing; tidak membuka pekerjaan baru di luar fase. Yang bertanda PoC menunggu buktinya lebih dulu.

| Requirement | Fase | Status |
|---|---|---|
| `FR-RESEARCH-23` registri hipotesis otomatis | P0-B (aktif sejak awal P0-B) | Belum mulai |
| `FR-DATA-12` skor kesehatan provider | P0-A (desain), P1.3 (penuh) | Belum mulai |
| `FR-DATA-14` profil spread intraday | P0-A (ukur/kumpul), P2 (pakai) | Belum mulai |
| `FR-EVENT-09` warm-up sesi (diukur dulu) | P0-A (ukur), P0-B (terap) | Belum mulai |
| `FR-SAKSI-23` heatmap keyakinan sinyal | P0-C (desain), P1.4 (UI) | Belum mulai |
| `FR-SAKSI-24` drawdown fingerprint | P1.3 | Belum mulai |
| `FR-SAKSI-25` atribusi performa | P1.3 | Belum mulai |
| `FR-RISK-22` alert korelasi posisi | P1.3 | Belum mulai |
| `FR-RISK-23` partial scaling pra-rencana | P1.2 | Belum mulai |
| `FR-RISK-24` konflik lintas strategi | P1.2 | Belum mulai |
| `FR-RISK-25` adaptive cooldown | P1.3 | Belum mulai |
| `FR-UX-07` research replay mode | P1.3 (CLI), P1.4 (UI) | Belum mulai |
| `FR-DATA-13` failover provider | P1.1 | Belum mulai |
| `FR-BOT-25` dashboard kesehatan bridge | P2-E2 | Belum mulai |
| `FR-BOT-26` rapor kualitas eksekusi diperluas | P2-E1 | Belum mulai |
| `FR-BOT-27` MT5 jembatan provider (hybrid, PoC dulu) | P2-E1/E2 | Belum mulai |

### 4.9 Klasifikasi eksekusi task (keputusan owner K-6, 20 Des 2026)

Setiap task punya **risiko eksekusi** (Critical / High / Low), **mode** (Single / Paralel), dan **kelas agen** (A / B / C).

- **Critical:** menyentuh invarian (uang/desimal, Risk/Event Gate, jalur order, point-in-time/look-ahead, kebenaran SAKSI, validitas statistik, secret, migrasi DB). **High:** logika baru dengan batas jelas. **Low:** dokumen/status, laporan, fixture, script, kosmetik UI.
- **Single:** bergantung pada task sebelumnya atau mengubah file yang sama. **Paralel:** modul terpisah tanpa dependensi.
- **Kelas agen:** A = model terkuat, B = kuat, C = murah. Pemetaan kelas ke nama model ditentukan owner di luar repo.
- Kelas C tidak boleh menyentuh migrasi, Risk, SAKSI, atau jalur order. Semua PR Critical diaudit penuh dengan uji mutasi. Paralel maksimal 2 agen build di PC owner, dengan worktree dan `CARGO_TARGET_DIR` terpisah.

| Task | Risiko | Mode | Kelas agen |
|---|---|---|---|
| A-02, A-03 | Low | Paralel | C |
| A-06, A-09, A-11 | Critical | Single | A |
| A-07, A-08, A-10 | High | Paralel | B |
| A-12 | High | Paralel | B |
| A-13 | Low | Paralel | C |
| B-01, B-02, B-04, B-05, B-08, B-09, B-11 | Critical | Single | A |
| B-03, B-07, B-10 | High | Paralel | B |
| B-06 | Low | Paralel | C |
| C-01, C-02, C-03, C-04 | Critical | Single | A |
| C-05, C-06, C-08 | High | Paralel | B |
| C-09 | Low | Paralel | C |
| D-02, D-03 | Critical | Single | A |
| D-04, D-05 | High | Paralel | B |
| P1-E1, P1-E3 | High | Paralel | B |
| P1-E2, P1-E4 | High | Single | A |
| P1-E5, P2-E1, P2-E2, P2-E3, P2-E5 | Critical | Single | A |
| P2-E4 | High | Single | A |
| Update status/dokumen, README, script lokal | Low | Paralel | C |

A-01, A-04, A-05, D-01, dan task Tahap 0 tidak diklasifikasi: sudah selesai atau keputusan owner.

---

## 5. Milestone

| Milestone | Fase | Dokumen | Status |
|---|---|---|---|
| Tahap 0 | Penyelarasan kode | Bab 4.1 (tanpa file milestone) | BERJALAN — 18 Selesai, 2 Sebagian, 1 Tidak diperlukan (T0-19) |
| M-P0-A | Data Foundation | [`P0-A_DATA_FOUNDATION.md`](milestones/P0-A_DATA_FOUNDATION.md) | BERJALAN — hanya jalur saham yang terhalang |
| M-P0-B | Research Baseline | [`P0-B_RESEARCH_BASELINE.md`](milestones/P0-B_RESEARCH_BASELINE.md) | BERJALAN — B-04, B-09, B-10 Selesai; gerbang belum dinilai |
| M-P0-C | SAKSI Simulator | [`P0-C_SAKSI_SIMULATOR.md`](milestones/P0-C_SAKSI_SIMULATOR.md) | NOT STARTED |
| M-P0-D | Statistical Evaluation | [`P0-D_STATISTICAL_EVALUATION.md`](milestones/P0-D_STATISTICAL_EVALUATION.md) | NOT STARTED |
| M-P1 | Expansion (P1.1–P1.5) | [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md) | NOT STARTED |
| M-P2 | Execution | [`P2_EXECUTION.md`](milestones/P2_EXECUTION.md) | NOT STARTED |

---

## 6. PoC Wajib

PoC menjawab pertanyaan teknis dengan data, sebelum keputusan atau fase yang bergantung padanya. Hasil PoC disimpan di `research/poc/<nama>/` dengan metode, lingkungan, hasil, keterbatasan, dan kriteria lulus. PoC yang hanya dijalankan di sandbox berstatus `Sebagian` sampai diulang di perangkat target owner.

| ID | Pertanyaan | Metode | Kriteria lulus | Dibutuhkan sebelum | Status |
|---|---|---|---|---|---|
| PoC-01 | Apakah SQLite cukup untuk merekam tick tanpa format biner khusus? | Tulis 2 juta tick bid/ask: SQLite WAL per batch vs file biner append ([`research/poc/tick-recording/`](../../research/poc/tick-recording/README.md)) | Throughput SQLite batch ≥ 10× beban puncak terukur di perangkat target | A-11 | **Selesai (format terpilih `.atks`, 20 Des 2026)** — SQLite murni hanya 23.726 tick/detik di Windows owner (Celeron N4000) dan gagal ukuran K-P10 #3 (`11,718 GB/thn`); diulang dengan format terpilih PoC-10 (segmen `.atks` + indeks SQLite): **728.676,5 tick/detik** (jauh di atas 2.000 & 40.000 tick/detik) pada 3.024.000 tick di PC target ([`research/poc/tick-storage/README.md`](../../research/poc/tick-storage/README.md)) |
| PoC-02 | Apakah engine dapat di-build dan berjalan sebagai Windows Service? | Build `x86_64-pc-windows-msvc`, instal sebagai service, restart OS | Engine kembali berjalan setelah restart tanpa login pengguna | T0-18, FR-PLAT-03 | Sebagian — implementasi Windows Service (`service-run`/`service-install`/`service-uninstall`, akun LocalService, recovery restart, log UTC) selesai dan lulus build/test di Windows 10 Pro 19045 msvc (20 Des 2026: 162 test lulus — 161 dijalankan + 1 E2E BEI self-skip; dengan sampel BEI 162 dijalankan; build release msvc lulus; `service-run` di luar SCM gagal tertutup); langkah a–e (install/start, submit job, crash `taskkill /F`, restart OS tanpa login, stop/uninstall) belum dijalankan karena sesi agen non-admin (`IsAdmin=False`) dan restart OS dijalankan bersama owner; kriteria lulus (engine kembali berjalan setelah restart tanpa login) belum dibuktikan; langkah tertulis + tabel waktu di [`research/poc/windows-service/README.md`](../../research/poc/windows-service/README.md); **P0A-13 (Review, `docs/reports/P0A-13.md`):** bagian A selesai di VPS; bagian B (PoC-02 a–e) BLOCKED menunggu owner di laptop |
| PoC-03 | Apakah core dapat di-build untuk Android? | Build crate core untuk `aarch64-linux-android`, jalankan test di emulator/perangkat | Build dan test core lulus | T0-19, `OD-16` | Tidak diperlukan (K-1, 20 Des 2026): build core Android lulus; test di perangkat tidak lagi dibutuhkan karena Android hanya client |
| PoC-04 | Apakah client Tauri 2 Android dapat terhubung ke engine dan menerima notifikasi? | Aplikasi Tauri minimal: koneksi Engine API ke engine di PC/VPS, event stream, notifikasi | Koneksi TLS + token berhasil; notifikasi diterima saat aplikasi di latar belakang | P1-E4 | Belum mulai |
| PoC-05 | Apa kapabilitas nyata Exness Trader API? | Akun uji yang disetujui owner: kedalaman riwayat candle, ketersediaan bid/ask, order type, rate limit, event stream, akses demo | Laporan kapabilitas lengkap; tiap kapabilitas yang dibutuhkan `FR-BOT-22` terbukti atau tercatat tidak ada | A-04, P2-E1 | Sebagian — crate PoC mandiri read-only (`research/poc/exness-api/`, 10 unit test lulus) dijalankan pada akun Demo `***8261` (`is_demo=true`, Standard, IDR, `2026-12-20`): discovery, Ed25519 signing (`sign_version` int `1`), `GET /limits` (`15/1s` global, `2/1s` candles, `4/1s` orders, `max_candles=1000`), 7 major FX + `getInstrumentCondition` (`USDCAD` triple-swap `THU`, lainnya `WED`), kedalaman bid/ask terpisah (`D1`/`H1` sejak `2019-03-25`, `D1` 100% buka `00:00 UTC`; `M15` sejak `2022-05-01`; `M1` sejak `2024-05-01`), kualitas 0 dup/`ask<bid`/OHLC-invalid, pembanding 4 minggu Dukascopy (100% overlap jam non-kosong, Δmid `0,05–0,20` pip), WS handshake + subprotocol `exness-ws-protocol` + ACK + reconnect terbukti; **#8 WS ticks ≥30 mnt saat pasar buka terpenuhi** lewat batch P0A-01 (`61 menit` live 7 major `2026-12-21T04:48Z..05:49Z`, `docs/reports/P0A-01.md`); **belum selesai:** #6 uji revisi di README PoC-05 dan konfirmasi tertulis ToS Exness oleh owner (F-14); detail di [`research/poc/exness-api/README.md`](../../research/poc/exness-api/README.md) |
| PoC-06 | Berapa latensi bridge MT5 di Windows? | EA minimal tersambung ke engine lewat TCP loopback; ukur round-trip pesan dan waktu `OrderSend` di akun demo | Distribusi latensi (median, p95, p99) tercatat; owner menetapkan batas terima | P2-E2 | Belum mulai |
| PoC-07 | Berapa latensi bridge MT5 di Linux lewat Wine? | Sama dengan PoC-06 di Linux + Wine | Sama dengan PoC-06; selisih terhadap Windows tercatat | P2-E2 | Belum mulai |
| PoC-08 | Apakah pembacaan bersamaan mengganggu perekaman? | Recorder menulis sambil query research/UI berjalan (WAL) | Throughput tulis tetap ≥ kriteria PoC-01; latensi query tercatat | A-11, ADR-037 | **Lulus di Windows (20 Des 2026)** — diuji bersamaan dengan tulis 3.024.000 tick pada format terpilih `.atks` + indeks SQLite WAL di PC target (Celeron N4000): throughput tulis **728.676,5 tick/detik**, latensi baca bersamaan **p50 0,76 ms / p95 1,83 ms** ([`research/poc/tick-storage/README.md`](../../research/poc/tick-storage/README.md)) |
| PoC-09 | Apakah migrasi buatan sendiri aman dan dapat diulang? | Database sementara: jalankan migrasi 1..N, jalankan ulang, paksa satu migrasi gagal di tengah, buka database yang versinya lebih baru dari binary | Jalankan ulang tidak mengubah apa pun; migrasi gagal di-rollback penuh; versi tak dikenal ditolak saat start | T0-21, T0-15, ADR-037 | **Lulus di Windows** — 9/9 skenario PASS di PC Windows owner (termasuk kill `TerminateProcess` di tengah migrasi 200.000 baris; timing fresh 167,15 ms, noop 89,54 µs) + uji mutasi hapus transaksi → S3 FAIL `half_done_exists=true`; sandbox Linux sebelumnya 9/9 PASS; pola ini diterapkan di `T0-15` (`crates/storage/src/migrations.rs`, `crates/storage/migrations/0001_universal_schema.sql`) ([`research/poc/sqlite-migrations/`](../../research/poc/sqlite-migrations/README.md)) |
| PoC-10 | Format penyimpanan tick apa yang memenuhi volume, retensi, dan reproduksibilitas? | Bandingkan SQLite (tabel/database per periode) dengan segmen biner append-only per instrumen per periode berindeks SQLite: ukuran per hari, kecepatan baca untuk agregasi dan replay, integritas (checksum, deteksi segmen terpotong), arsip dan pemulihan segmen yang dirujuk ledger | Kriteria lulus ditetapkan owner sebelum dijalankan; round-trip lossless; segmen terpotong terdeteksi; rekaman yang dirujuk ledger tidak dapat dihapus | A-11, C-01, `TO-07` | **Lulus di Windows (20 Des 2026)** — Kandidat A (SQLite) gagal K-P10 #3 (`11,718 GB/thn > 6 GB/thn`); **Kandidat B (segmen `.atks` delta+zlib + indeks SQLite) lulus 6/6 K-P10** (`1,000 GB/thn`, `728.676,5` tick/dtk + baca bersamaan p95 `1,83 ms`, replay 3.024.000 tick `0,633 dtk`, crash `Stop-Process -Force` 959 frame utuh, 4 uji negatif & 3/3 mutasi tertangkap); menutup `TO-07` ([`research/poc/tick-storage/README.md`](../../research/poc/tick-storage/README.md)) |
| PoC-11 | Bisakah AIGES mengelola banyak akun MT5 lewat bridge tanpa menyimpan kredensial? | Windows (dan VPS target), 2–3 akun demo: login per instance, mode Attach, enable Algo Trading lewat bridge, ukur RAM/CPU per instance, cara memperoleh API key MCP di VPS | Password tidak tertulis ke disk sebagai teks biasa (atau file config ber-ACL ketat dan dihapus segera setelah login); mode Attach tanpa membuka file akun MT5; enable Algo Trading lewat bridge berhasil; RAM/CPU per instance terukur; cara memperoleh API key MCP di VPS terjawab | P2-E2, `FR-BOT-28`, `FR-BOT-27` | Belum mulai |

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
| FR-DATA-10 | data | Bab 8.1a | P0-A | `FR-DATA-10` | Sebagian (A-11: Active/DiscoveryCalibration + kapasitas + tolak Universe; Universe 1m belum; live FX 60 mnt menunggu pasar buka) |
| FR-DATA-11 | storage | Bab 8.1a; ADR-037 | P0-A | `FR-DATA-11` | Sebagian (PoC-10 + A-11: `.atks` lossless, checksum/seq/startup scan, guard retensi ledger; live FX 60 mnt menunggu pasar buka) |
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
| FR-RESEARCH-21 | research | Bab 9.2 | P0-B | `FR-RESEARCH-21` | Belum mulai |
| FR-RESEARCH-22 | research | Bab 9.2 | P0-B | `FR-RESEARCH-22` | Belum mulai |
| FR-RISK-01 | risk-event | Bab 10.2; ADR-032 | P0-B | `FR-RISK-01`, `TP-05` | Sebagian |
| FR-RISK-02 | risk-event | Bab 10.3; ADR-031 | P0-B | `FR-RISK-02`, `TP-05` | Sebagian |
| FR-RISK-03 | risk-event | Bab 10.3 | P0-B | `FR-RISK-03`, `TP-05` | Sebagian |
| FR-RISK-04 | risk-event | Bab 10.1 | P0-B | `FR-RISK-04`, `TP-05` | Sebagian |
| FR-RISK-05 | risk-event | Bab 10.3 | P0-B | `FR-RISK-05`, `TP-05` | Sebagian |
| FR-RISK-06 | risk-event | Bab 10.3 | P0-B | `FR-RISK-06`, `TP-05` | Sebagian |
| FR-RISK-09 | risk-event | Bab 10.3; ADR-032 | P0-B | `FR-RISK-09`, `TP-05` | Sebagian |
| FR-RISK-15 | risk-event | Bab 10.3 | P0-B | `FR-RISK-15` | Sebagian |
| FR-RISK-16 | risk-event | Bab 10.1, 10.3 | P0-B | `FR-RISK-16`, `TP-05` | Belum mulai |
| FR-RISK-17 | risk-event | Bab 10.1 | P0-B | `FR-RISK-17`, `TP-05` | Belum mulai |
| FR-RISK-19 | risk-event | Bab 10.3 | P0-B | `FR-RISK-19`, `TP-05` | Belum mulai |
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
| FR-RISK-18 | risk-event | Bab 10.1 | P0-C (simulasi) | `FR-RISK-18` | Belum mulai |
| FR-RISK-20 | risk-event | Bab 10.1 | P0-C | `FR-RISK-20`, `TP-05` | Belum mulai |
| FR-SAKSI-20 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-20`, `TP-04` | Belum mulai |
| FR-SAKSI-21 | saksi-stats | Bab 11.1 | P0-C | `FR-SAKSI-21` | Belum mulai |
| FR-SAKSI-22 | saksi-stats | Bab 11.1; ADR-038 | P0-C | `FR-SAKSI-22`, `TP-04` | Belum mulai (evaluator referensi tersedia; implementasi belum) |
| NFR-05 | storage | Bab 8.3, 14 | P0-C | `NFR-05`, `TP-07` | Sebagian |
| FR-SAKSI-08 | saksi-stats | Bab 11.3 | P0-D | `FR-SAKSI-08`, `SP-01`–`SP-08` | Belum mulai |

Bila evidence sebuah requirement berubah, status di tabel ini diperbarui dalam perubahan yang sama dan merujuk run/commit evidence-nya.

---

## 8. Pemetaan P1 dan P2

Setiap requirement P1/P2 punya satu milestone. Gelombang P1 dijelaskan di [`P1_EXPANSION.md`](milestones/P1_EXPANSION.md).

| Milestone | Requirement |
|---|---|
| P1.1 Adapter coverage | `FR-BOT-16`, `FR-BOT-17`, `FR-DATA-13` |
| P1.2 Research expansion | `FR-RESEARCH-03`, `FR-RESEARCH-08`, `FR-RESEARCH-11`, `FR-RESEARCH-12`, `FR-RESEARCH-13`, `FR-RESEARCH-14`, `FR-RESEARCH-15`, `FR-RESEARCH-18`, `FR-RESEARCH-19`, `FR-RESEARCH-20`, `FR-RISK-07`, `FR-RISK-23`, `FR-RISK-24`, `FR-EVENT-04`, `FR-EVENT-06`, `FR-DATA-07` |
| P1.3 Calibration, evidence, drift | `FR-DATA-08`, `FR-SAKSI-09`, `FR-SAKSI-10`, `FR-SAKSI-11`, `FR-SAKSI-13`, `FR-SAKSI-14`, `FR-SAKSI-15`, `FR-SAKSI-16` (lokal), `FR-SAKSI-17`, `FR-SAKSI-18`, `FR-SAKSI-19`, `FR-SAKSI-24`, `FR-SAKSI-25`, `FR-RISK-13`, `FR-RISK-22`, `FR-RISK-25`, `FR-DATA-12` (penuh), `FR-UX-06`, `FR-UX-07` (CLI) |
| P1.4 Engine API, client, cara pakai | `FR-PLAT-02`, `FR-PLAT-03` (client), `FR-PLAT-06`, `FR-BOT-11`, `FR-BOT-12`, `FR-BOT-14`, `FR-BOT-15`, `FR-BOT-21`, `FR-BOT-29` (tiket dan peringatan), `FR-SAKSI-23` (UI), `FR-UX-01` (tampilan), `FR-UX-02` (L0–L1), `FR-UX-04`, `FR-UX-05`, `FR-UX-07` (UI), `NFR-08` |
| P1.5 Dry-run safety | `FR-RISK-08`, `FR-RISK-10`, `FR-RISK-11`, `FR-RISK-12`, `FR-RISK-14`, `FR-BOT-03`, `FR-BOT-06`, `FR-BOT-07`, `FR-BOT-08`, `FR-BOT-09`, `FR-BOT-10`, `FR-BOT-13`, `FR-SAKSI-12`, `FR-RISK-18` (runtime) |
| NFR phase-gated P1 | `NFR-03`, `NFR-06`, `NFR-09`, `NFR-10`, `NFR-11`, `NFR-12`, `NFR-13`, `NFR-14` — masing-masing sebelum fitur terkait aktif |
| P2 Execution | `FR-BOT-18`, `FR-BOT-19`, `FR-BOT-20`, `FR-BOT-22`, `FR-BOT-23`, `FR-BOT-24`, `FR-BOT-25`, `FR-BOT-26`, `FR-BOT-27`, `FR-BOT-28`, `FR-BOT-29` (pengiriman), `FR-DATA-14` (penggunaan), `FR-RISK-21`, `FR-PLAT-03` (engine service produksi), `FR-PLAT-04`, `FR-PLAT-05`, `FR-SAKSI-16` (server), `FR-UX-02` (L2–L3), `FR-UX-03` |
| Kontrak promosi | `PR-01` s.d. `PR-06` — dipetakan ke P1.5 (prasyarat demo) dan P2-E5 (demo → canary → live), mengacu PRD Bab 12.5 & 13.2 |

Matriks traceability rinci P1/P2 dibuat saat fase itu dibuka.

---

## 9. Keputusan Terbuka yang Menjadi Gerbang

Isi setiap keputusan ada di PRD Bab 15.2 dan ARCHITECTURE Bab 17. Fase yang bergantung padanya tidak menutup gerbang sebelum keputusan ditetapkan owner.

| Fase | Keputusan produk (PRD) | Keputusan teknis (ARCHITECTURE) |
|---|---|---|
| Tahap 0 | — (ditutup 18 Des 2026) | — (ADR-037 dan `TO-03` ditutup 18 Des 2026) |
| P0-A | `OD-01`, `OD-05`, `OD-06`, `OD-14`, `OD-18` | `TO-02`, `TO-07` |
| P0-B | `OD-03`, `OD-17`, `OD-21`, `OD-22`, `OD-23` | — |
| P0-C | `OD-03`, `OD-15`, `OD-22`, `OD-23` | — |
| P0-D | `OD-08` | — |
| P1 | `OD-02`, `OD-04`, `OD-07`, `OD-09`, `OD-11`, `OD-12`, `OD-13`, `OD-16` (ditutup 20 Des 2026, K-1), `OD-19` | `TO-04`, `TO-05`, `TO-06` |
| P2 | `OD-10`, `OD-20`, `OD-23` (protective order) | — |
