# AIGES — Project Rules & Development Governance

**Status:** ACTIVE  
**Berlaku untuk:** manusia dan coding agent yang bekerja pada AIGES  
**Source of truth produk:** [`PRD.md`](PRD.md) (versi berlaku di header dokumen; versi baseline di Bab 9)  
**Source of truth teknis:** [`ARCHITECTURE.md`](ARCHITECTURE.md) (versi berlaku di header dokumen; versi baseline di Bab 9)

Dokumen ini mengatur cara kerja. Dokumen ini tidak menggantikan PRD atau ARCHITECTURE dan tidak memberi izin implementasi.

## 1. Prinsip proyek

1. **Evidence before claims.** Klaim harus mengikuti bukti, bukan mendahuluinya.
2. **Verify before modifying.** Periksa dokumen, kode, data, dan kondisi aktual sebelum mengubah.
3. **Research before implementation.** Pahami masalah, hipotesis, dan batas fase sebelum membangun.
4. **Simulation before trust.** Kualitas sinyal dibuktikan di SAKSI sebelum modal dipertimbangkan.
5. **Preserve architectural boundaries.** Research, Risk, SAKSI, UI, worker, dan execution memiliki tanggung jawab berbeda.
6. **No unsupported assumptions.** Asumsi harus diberi label dan tidak boleh menyamar sebagai fakta.
7. **No overengineering.** Tambahkan modul, abstraction, dependency, atau service hanya bila kebutuhan nyata membuktikannya.
8. **No silent scope expansion.** Fitur, aset, provider, dan fase tidak diperluas diam-diam.
9. **Fail-closed.** Data atau state yang tidak terverifikasi menghentikan tindakan berisiko.
10. **Merge means version up.** Konsolidasi konteks menaikkan versi dokumen yang sama, bukan membuat dokumen bercabang yang bersaing.
11. **Owner authority, simple alignment.** Aturan repo harus berdasarkan izin owner. Ide/gagasan owner tidak dipersulit aturan buatan agent; tugas agent memeriksa konflik/duplikasi lalu menyelaraskan secara sederhana. Dokumen/aturan lama tidak boleh menghalangi keputusan owner dan tidak boleh ditambah birokrasi/gerbang baru tanpa izin owner.

## 2. Otoritas dokumentasi

| Dokumen | Fungsi | Otoritas |
|---|---|---|
| [`README.md`](../README.md) | Pengenalan proyek dan beginner guide | Penjelasan, bukan kontrak |
| [`PRD.md`](PRD.md) | Masalah, scope, requirement, fase, acceptance criteria | Source of truth produk |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Modul, engine, tech stack, workflow, pipeline, batas sistem | Source of truth teknis |
| [`RULES.md`](RULES.md) | Aturan kerja dan governance | Mengikat cara bekerja |
| [`AGENTS.md`](../AGENTS.md) | Navigasi dan instruksi coding agent | Entry point agent |
| [`ui/reference/`](ui/reference/README.md) + [`design.md`](design.md) | Prototipe UI yang jalan, peta panel, dan aturan tampilan (K-20) | Source of truth UI, tunduk pada PRD/ARCHITECTURE |
| [`PRODUCT.md`](PRODUCT.md) | Konteks produk untuk skill UI | Ringkasan PRD, bukan sumber requirement |
| [`ROADMAP.md`](roadmap/ROADMAP.md) & `roadmap/milestones/` | Posisi proyek, urutan kerja, traceability requirement ke pemilik dan milestone, evidence | Representasi operasional, tunduk pada PRD/ARCHITECTURE |
| `dev-notes/` | Catatan teknis kerja: audit kode, temuan, rencana perbaikan | Pendukung, bukan source of truth |
| Dokumen pendukung | Bukti, inventarisasi, analisis, hasil uji | Bukan source of truth |
| `archive/` | Versi superseded dan sumber historis | Jangan dikutip sebagai keputusan berlaku |

Ketentuan gerbang fase resmi berada di PRD Bab 12–13, dan penjabaran operasional per milestone berada di [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) serta `roadmap/milestones/` (tidak boleh bertentangan dengan PRD atau ARCHITECTURE). Keputusan produk owner dicatat di PRD Bab 15.4; keputusan arsitektur dicatat sebagai ADR di ARCHITECTURE Bab 16.

**Porsi dokumen.** Setiap dokumen hanya berisi porsinya. Dokumen turunan merujuk requirement dengan ID PRD (`FR-*`, `NFR-*`, `SAKSI-C*`, `TP-*`, `SP-*`, `PR-*`, `OD-*`) dan tidak menyalin isi requirement. Riwayat perubahan dicatat oleh git, bukan tabel riwayat di dalam dokumen.

Jika dokumen bertentangan:

1. Identifikasi konflik secara spesifik.
2. Tentukan apakah itu konflik nyata atau perbedaan tingkat detail.
3. Cari keputusan pengguna yang menjadi dasarnya.
4. Bila keputusan owner sudah jelas, selaraskan dokumen/aturan lama secara sederhana dan catat yang digantikan; jangan memakai konflik lama untuk menghalangi keputusan tersebut.
5. Jangan memilih dokumen secara sembarangan, menghapus informasi sepihak, atau menambah birokrasi/gerbang baru tanpa izin owner.

## 3. Aturan pengembangan

- Audit kode dan konfigurasi aktual sebelum perubahan.
- Pahami dependency, kontrak antar-modul, dan dampak perubahan.
- Jangan membuat modul atau abstraction baru tanpa kebutuhan nyata.
- Jangan menggandakan fungsi yang sudah tersedia.
- Jangan melakukan refactor besar di luar task.
- Jangan mengubah API, schema, atau kontrak antar-modul secara diam-diam.
- Jangan menghapus fitur, data, atau dokumentasi yang masih relevan tanpa otorisasi.
- Hindari dependency baru tanpa alasan teknis, biaya pemeliharaan, dan alternatif yang dipertimbangkan.
- Jaga modularitas tanpa memecah sistem menjadi microservices atau subprocess berlebihan.
- Trusted core tetap modular monolith sesuai ARCHITECTURE; subprocess hanya untuk isolasi yang justified.
- UI tidak memiliki lifecycle recording, research, simulasi, atau eksekusi.
- Research tidak memiliki jalur order.
- Bot Engine Manager, tim pasar, petugas spesialis, layanan bersama, Market Discovery, dan availability adalah fondasi; kedalaman otomasi/adapter bertahap berdasarkan kesiapan.
- Perubahan besar pada arsitektur, kontrak data, security, risk control, atau scope membutuhkan penjelasan dampak dan persetujuan yang sesuai.

## 4. Bukti dan verifikasi

Label status harus dipakai secara presisi:

| Label | Makna |
|---|---|
| Observed | Ditemukan dari pemeriksaan |
| Verified | Telah diuji atau dikonfirmasi dari sumber yang sesuai |
| Implemented | Perubahan kode sudah dibuat |
| Tested | Pengujian telah dijalankan |
| Passed | Pengujian memenuhi kriteria yang ditetapkan |
| Proposed | Masih usulan |
| Blocked | Terhambat kondisi tertentu |
| Deferred | Ditunda ke fase atau gerbang berikutnya |

Aturan klaim:

- `FIXED`, `PASS`, `COMPLETE`, dan `VERIFIED` wajib disertai bukti yang sesuai.
- Kode berhasil dikompilasi tidak otomatis berarti task selesai.
- Test yang tidak dijalankan tidak boleh dilaporkan seolah-olah lulus.
- Hasil negatif dan keterbatasan harus dilaporkan apa adanya.
- Angka, threshold, parameter risiko, dan acceptance criteria tidak boleh dikarang.
- Klaim performa harus menyebut data, periode, biaya, versi engine, jumlah sampel, dan ketidakpastian.
- Confidence yang belum terkalibrasi bukan probabilitas menang.

### 4.1 Standar evidence

Test yang lulus adalah syarat minimum, bukan jaminan tidak ada bug tersembunyi. Evidence sebuah task atau milestone dipilih dari jenis berikut sesuai risikonya, dan milestone menyebut jenis yang wajib:

| Jenis | Isi |
|---|---|
| Test otomatis | Unit, integrasi, dan contract test; hasil `cargo test`/`clippy` beserta commit |
| Golden replay | Output identik dari input dan versi yang sama, dibandingkan lewat digest |
| Mutation test | Kode sengaja dirusak (mis. aturan SL-first dibalik, biaya dinolkan); test wajib gagal |
| Kasus tepi | Daftar kasus tepi tertulis dan hasilnya (gap, DST, suspensi, data kosong, short, lot minimum) |
| PoC | Program atau eksperimen dengan metode, lingkungan, hasil, keterbatasan, dan kriteria lulus di `research/poc/<nama>/` |
| Demo | Rekaman langkah atau log run yang dapat diulang owner |
| Bukti UI | Screenshot setiap halaman dan status (normal, kosong, error, loading) di setiap platform target, dicek terhadap checklist `design.md`; disimpan di `docs/evidence/ui/<milestone>/` dengan tanggal, platform, dan commit |
| Review | Checklist review kode/desain yang ditandatangani reviewer dengan temuan dan tindak lanjutnya |

Hasil PoC dari sandbox atau lingkungan non-target berstatus `Sebagian` sampai diulang di perangkat target.

## 5. Aturan khusus AIGES

- Research Signal bukan perintah eksekusi.
- ABSTAIN adalah hasil riset yang valid.
- Technical PASS bukan Statistical PASS.
- Simulation Assumption Validity dievaluasi terpisah dari Technical PASS dan Statistical PASS.
- Hasil simulasi bukan bukti otomatis bahwa strategi memiliki edge di pasar nyata.
- Hindari look-ahead bias, survivorship bias, data leakage, dan multiple-testing bias.
- Hipotesis, baseline, jendela uji, dan metode statistik dikunci sebelum pengujian Statistical PASS.
- Semua hasil riset harus memiliki provenance dan traceability yang memadai.
- Data historis hasil rekonstruksi tidak boleh diklaim sebagai data point-in-time sesungguhnya tanpa bukti.
- Timestamp sumber, timestamp terima, waktu ketersediaan, dan waktu keputusan tidak boleh dicampur.
- Data invalid dikarantina; suspensi dan corporate action terverifikasi adalah state/event yang sah.
- Cakupan produk universal: forex, saham global tanpa batasan negara/bursa, dan crypto. Tidak ada pair/instrumen terkunci; sampel lama dan IDX hanya contoh/fondasi. Prioritas bukan pengabaian.
- Data yang dipakai wajib identitas, kualitas, kalender/availability, dan biaya/spread relevan yang dapat diaudit; mid-only tidak cukup untuk klaim setelah biaya.
- Berita/sentimen hanya konteks/hipotesis sampai terbukti menambah nilai out-of-sample.
- Market Discovery/Top Mover hanya prioritas penelitian beralasan, mencatat non-prioritas, dan bukan pemicu entry/mengejar harga.
- Risk control tidak boleh dilewati modul, worker, UI, AI, atau MCP. Order manual pengguna tetap dinilai dan dicatat; pelanggaran batasnya berupa peringatan, sedangkan kill switch dan keadaan tidak aman tetap menolak (K-21, K-23, `FR-BOT-29`).
- Master Rules berada di atas Asset/Account Rules dan Bot Rules.
- Bot boleh memperketat batas, tidak boleh melonggarkan master rules.
- Provider tidak diasumsikan memiliki karakteristik, biaya, dan kemampuan yang sama. Adapter wajib menyatakan capability/keterbatasan; observasi yang tidak disediakan tidak diestimasi seolah data asli, dan `null` dibedakan dari `not_applicable` beralasan.
- Identitas instrumen kanonis dibedakan dari listing/kontrak venue; underlying sama tidak berarti harga/likuiditas/instrumen identik. Availability pasar/venue terpisah dari kualitas data; Market Profile berversi menurut masa berlaku; raw immutable, normalized/derived berelasi, dan koreksi menjadi record baru.
- Research Signal tidak terikat langsung ke akun atau Execution Order.
- P0/P1/P2 mengikuti PRD Bab 13 dan ROADMAP.
- P0 Tiered Evidence (`FR-EVIDENCE-01` s.d. `FR-EVIDENCE-04`): tiga kelas wajib bukti operasional data sampai evidence; hanya adapter mendalam yang wajib SAKSI/statistik penuh pada P0.
- Crypto resmi dalam cakupan universal dan dipantau 24/7 bila venue/data layak; execution tetap tahap akhir setelah gerbang bukti.
- Secret tidak disimpan sebagai teks biasa di konfigurasi, tutorial, journal, laporan, atau artefak rilis.
- AIGES adalah perangkat lunak proprietary. Data mentah atau berlisensi dari provider tidak di-commit ke repository.
- Master rules, model biaya, dan Market Profile dibaca dari konfigurasi berversi, bukan konstanta di kode (ADR-032).
- Satu pipeline kanonis berlaku; diagram data/Research/modul adalah rincian tahap yang sama. ADR aktif hanya `PROPOSED`, `ACCEPTED`, `SUPERSEDED`, `DEPRECATED`, atau `REJECTED`; requirement aktif hanya bergantung pada ADR `ACCEPTED`.
- NFR Tier 1 `REQUIRED` sejak P0, Tier 2 `PHASE_GATED`, Tier 3 `SCALE_TRIGGERED`, dan `VERIFIED` hanya dengan evidence acceptance. Target numerik tanpa dossier pengukuran hanya proposed.
- Satu tampilan untuk semua pengguna, tanpa mode Master/Beginner (K-22). Cara pakai per tahap dan full-auto memakai Research Engine/evidence yang sama dan tidak membuka bypass Event/Risk/order bagi bot.

## 6. Protokol pelaksanaan task

1. Baca konteks dan dokumentasi terkait.
2. Periksa kondisi repository aktual.
3. Pahami task, scope, dan acceptance criteria.
4. Identifikasi risiko, dependency, dan dampak.
5. Buat rencana perubahan yang proporsional.
6. Implementasikan hanya scope yang diotorisasi.
7. Jalankan pengujian relevan.
8. Periksa regresi dan konsistensi dokumentasi.
9. Laporkan perubahan, bukti, keterbatasan, dan hal yang belum terverifikasi.

Pekerjaan kecil tidak membutuhkan proses persetujuan berlapis. Perubahan besar terhadap arsitektur, kontrak data, security, risk control, scope, atau roadmap membutuhkan penjelasan dan persetujuan yang sesuai sebelum dikerjakan.

Pembuatan atau persetujuan dokumentasi bukan izin coding. Implementasi hanya dimulai atas perintah eksplisit pengguna.

## 7. Praktik terlarang

- Mengarang hasil pengujian, data pasar, harga, indikator, atau performa.
- Mengklaim fitur tersedia padahal belum diimplementasikan.
- Mengubah keputusan desain tanpa mencatatnya.
- Mengubah roadmap berdasarkan asumsi.
- Menambahkan dependency atau service hanya demi abstraksi.
- Mengimplementasikan fitur di luar scope task.
- Menghapus data atau file penting tanpa otorisasi.
- Mengabaikan error atau test failure.
- Menutupi keterbatasan data atau hasil simulasi.
- Membuat PRD atau architecture bercabang yang bersaing sebagai source of truth.
- Mengutip dokumen arsip/superseded sebagai keputusan berlaku.
- Menyalin kode, profile, parameter, aset, atau UI proprietary dari referensi.
- Memberi AI/MCP otoritas order di luar Risk Guard dan token otorisasi.

## 8. Laporan penyelesaian

Setiap task dilaporkan dengan:

- apa yang diperiksa;
- apa yang diubah;
- file yang terdampak;
- pengujian atau pemeriksaan yang dijalankan;
- hasil aktual;
- hal yang belum diverifikasi;
- risiko dan keterbatasan;
- status akhir yang dapat dibuktikan.

## 9. Baseline dokumen terkunci

Ditetapkan atas perintah owner, 18 Desember 2026. Baseline ini adalah titik awal coding. Baseline adalah commit `main` hasil merge PR #6 (`f9a14a4`). Tag git `docs-baseline-v1` untuk commit itu dipasang owner.

### 9.1 Dokumen yang terkunci

| Dokumen | Versi terkunci |
|---|---|
| [`PRD.md`](PRD.md) | 0.13 (APPROVED) |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 0.13 |
| [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) | 1.10 |
| `roadmap/milestones/` (P0-A, P0-B, P0-C, P0-D, P1, P2) | Versi pada tag baseline |
| [`design.md`](design.md) | 0.2 |
| `RULES.md`, [`AGENTS.md`](../AGENTS.md), [`README.md`](../README.md) | Versi pada tag baseline |

### 9.2 Perubahan setelah dikunci

1. Isi dokumen terkunci hanya berubah lewat keputusan eksplisit owner. Setiap perubahan menaikkan versi dokumen dan dicatat di tempatnya: keputusan produk di PRD Bab 15.4, keputusan teknis sebagai ADR di ARCHITECTURE Bab 16.
2. Menutup keputusan terbuka (`OD-*`, `TO-*`, ADR `PROPOSED`, item terbuka design.md Bab 11) adalah perubahan atas keputusan owner dan mengikuti poin 1.
3. Tanpa membuka kunci, boleh diperbarui: kolom status task, status dan hasil PoC, status milestone, tautan evidence, dev note baru, dan dokumen pendukung. Pembaruan ini tidak boleh menambah atau menghapus requirement, task, ID, kriteria, atau keputusan.
4. Agent yang menemukan konflik atau kekurangan di dokumen terkunci melaporkannya ke owner dan tidak mengubahnya sendiri.

### 9.3 Kode legacy dan dokumen

1. Kode di repository saat baseline adalah **legacy pra-penyelarasan**: vertical slice eksploratif IDX yang dibuat sebelum kontrak universal.
2. Untuk sisa kode IDX lama (lihat butir 6): bila kode dan dokumen berbeda, dokumen yang berlaku. Kode lama bukan acuan desain, bukan bukti milestone, dan tidak membuat gerbang lulus.
3. Semua perbedaan yang diketahui tercatat sebagai `G-01` s.d. `G-19` di [`dev-notes/2026-12-18-codebase-audit.md`](dev-notes/2026-12-18-codebase-audit.md), dan setiap `G-*` dirujuk oleh satu task backlog di ROADMAP Bab 4: Tahap 0, kecuali G-12 (`C-01`; `OD-15` sebagian diputuskan 18 Des 2026) dan G-17 (`D-03`, sesuai fase P0-D). Perbedaan baru yang ditemukan ditambahkan ke dev note dan dilaporkan ke owner.
4. Tidak ada fitur baru yang ditambahkan di atas bentuk kode lama. Kode diubah hanya lewat task Tahap 0 dan hanya setelah perintah coding eksplisit owner.
5. Komentar kode yang merujuk versi atau penomoran PRD lama (mis. "PRD v0.5", "Bab 7.3.1") tidak berlaku. Padanannya ada di PRD Lampiran A.
6. **Keputusan owner K-13 (22 Des 2026, ROADMAP 3.5):** penyelarasan kode Tahap 0 sudah merge (sisa `T0-02` dan `T0-18` hanya bukti), sehingga butir 1, 2, dan 4 hanya berlaku untuk sisa kode IDX lama. Kondisi aktual ditentukan kode dan test di `main`; dokumen adalah referensi perilaku yang dituju. Selisih dicatat sebagai temuan.

### 9.4 Baseline dokumen v2 (terkunci 20 Des 2026)

Atas perintah penyelarasan owner (18 Desember 2026), keputusan seri diskusi 18 Desember 2026 (research engine, simulator, bot management, risk, baseline strategi, semantik dan suite SAKSI) diterapkan ke dokumen utama. Peta perubahannya ada di PRD Lampiran C.

| Dokumen | Versi baseline v2 |
|---|---|
| [`PRD.md`](PRD.md) | 0.15 |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 0.15 |
| [`roadmap/ROADMAP.md`](roadmap/ROADMAP.md) | 1.12 |
| `roadmap/milestones/` | Versi pada commit `9adee2e` |
| [`design.md`](design.md) | 0.3 |

Baseline v2 dikunci owner 20 Desember 2026 (PRD v0.15, ARCHITECTURE v0.15, ROADMAP v1.12; commit `9adee2e`). Tag git `docs-baseline-v1` (commit `f9a14a4`) dan `docs-baseline-v2` (commit `9adee2e`) terpasang di `origin`; isi baseline terkunci di `main`. ROADMAP v1.13 (koreksi status dan traceability, 20 Des 2026) berlaku di atas baseline v2 tanpa mengubah requirement atau keputusan. Baseline v1 tetap rujukan historis. Aturan 9.2 berlaku sama untuk baseline v2.
