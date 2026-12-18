# Dev Note: Catatan Keputusan Diskusi Bot Management

| Atribut | Nilai |
|---|---|
| Tanggal | 18 Desember 2026 |
| Peserta | Owner dan agent |
| Status | **Disepakati dalam diskusi sebagai arah konseptual, belum berlaku.** Belum mengubah dokumen terkunci dan belum menjadi persetujuan implementasi. Usulan perubahan dokumen di Bab 6 diterapkan sekaligus setelah seri diskusi selesai, atas keputusan owner (RULES Bab 9.2) |
| Jenis | Dokumen pendukung. Bukan source of truth dan bukan bukti milestone |
| Seri diskusi | Poin 1: Research Engine ([catatan](2026-12-18-research-engine-decisions.md)). Poin 2: Simulator ([catatan](2026-12-18-simulator-decisions.md)). Poin 3: Bot management (catatan ini). Poin berikutnya: risk |

## 1. Konsep dari owner

- Bot dibagi menjadi **worker** dan **controller**.
- Setiap bot punya rules sendiri, di bawah master rules.
- Setiap worker (misalnya explore/discovery) dapat dijalankan secara mandiri. Controller dapat menjalankan seluruh alur: discovery, research, sinyal, sampai entry.
- Dua profil pengguna disimulasikan:
  - **Beginner**: tidak memahami pola trading, ingin trading otomatis penuh, cukup satu klik.
  - **Master trader**: memahami analisis dan pergerakan pasar. Discovery tidak dikunci; Master memilih instrumen yang ingin dianalisis, menganalisis ulang hasilnya, lalu memakai sinyal lewat tombol "Pakai sinyal" untuk entry manual tanpa bot.

Konsep ini sejalan dengan PRD Bab 7.9 dan 7.10: satu Research Engine untuk dua mode (`FR-BOT-21`), mode per tahap untuk Master (`FR-UX-04`), full-auto untuk Beginner (`FR-UX-03`), level otomasi L0–L3 per akun (`FR-UX-02`), dan koreksi Master dicatat terpisah. Yang baru: worker dapat dipanggil langsung oleh pengguna, dan Master dapat memilih instrumen tanpa melalui Discovery.

## 2. Keputusan yang disepakati

### BM-01 — Tiga kelompok peran: worker, layanan bersama, controller

| Kelompok | Anggota | Sifat |
|---|---|---|
| Worker | Discovery/Explore, Research (strategi × instrumen), Executor (P2) | Pekerja tunggal; dapat dijalankan sendiri atau oleh controller |
| Layanan bersama | Event Gate, Risk Engine, SAKSI, Recorder | Bukan bot; tidak dapat dilewati |
| Controller | Satu, dengan mode Master atau Beginner | Perangkai alur; bukan pengambil keputusan trading |

Ini pemisahan tanggung jawab di dalam engine host, bukan proses atau crate terpisah (ADR-023, ARCHITECTURE Bab 5.2). Worker adalah jenis job.

### BM-02 — Worker independen dengan kontrak yang sama

| Worker | Input | Output |
|---|---|---|
| Discovery/Explore | Universe atau daftar pilihan pengguna | Daftar prioritas dan non-prioritas beserta alasannya |
| Research | Strategi, instrumen, bar | Sinyal atau ABSTAIN |
| Executor (P2) | Trade Proposal yang sudah disetujui dan diotorisasi Risk | Order ke broker, lalu rekonsiliasi |

- Discovery dapat dijalankan sendiri. Research dapat dijalankan langsung tanpa Discovery. Executor hanya bekerja dari Trade Proposal yang valid.
- Kontrak input/output sama, baik worker dipanggil controller maupun langsung oleh pengguna.
- Bila worker research dipecah per sumber data, hasilnya tetap digabung lewat formula forecast (RE-05). Worker per sumber tidak memberi suara sendiri.

### BM-03 — Provenance setiap hasil worker

Setiap hasil worker mencatat:

- Sumber pemanggilan: controller (mode apa) atau pengguna (siapa).
- Konfigurasi dan parameter.
- Versi strategi, engine, dan Market Profile.
- Versi dan sumber data.
- Cakupan (scope) yang berlaku.

Tanpa ini, dua hasil yang tampak identik belum tentu dapat direproduksi. Kontrak job sudah memuat peminta, input berversi, dan hash payload (ARCHITECTURE Bab 5.2); BM-03 menegaskan cakupannya.

### BM-04 — Layanan bersama: sinkron atau asinkron sesuai perannya

| Layanan | Tanggung jawab | Cara kerja |
|---|---|---|
| Event Gate | Memeriksa kondisi dan fakta yang memengaruhi kelayakan | Sinkron di jalur menuju Trade Proposal |
| Risk Engine | Menegakkan seluruh lapisan rules, sizing, dan alokasi | Sinkron di jalur menuju Trade Proposal dan eksekusi |
| SAKSI | Menilai sinyal secara independen | **Asinkron**, mulai setelah sinyal terbit |
| Recorder | Merekam data pasar | Berjalan terus, terpisah dari alur keputusan |

- Research Engine tidak menunggu hasil SAKSI untuk menerbitkan sinyal. Independensi SAKSI tidak boleh menjadi ketergantungan operasional.
- Hasil SAKSI memengaruhi alur hanya lewat status promosi strategi (BM-09), bukan per sinyal.
- Pencatatan aktivitas worker dan keputusan pengguna adalah tugas journal dan Evidence Ledger, bukan Recorder.

### BM-05 — Controller hanya mengatur orkestrasi

Controller boleh mengatur urutan, retry, timeout, pembatalan, dan status pekerjaan. Controller tidak boleh:

- Mengubah hasil analisis worker.
- Memaksa sinyal.
- Melonggarkan atau melewati keputusan Event Gate dan Risk Engine.
- Mengirim order sendiri.

### BM-06 — Master dan Beginner: engine sama, titik intervensi berbeda

Kedua mode memakai worker, layanan bersama, rules, dan gerbang promosi yang sama. Perbedaannya hanya di titik mana controller berhenti menunggu manusia dan di level otomasi akun.

| Tahap | Beginner (satu klik) | Master |
|---|---|---|
| Discovery | Otomatis | Dipilih sendiri, dijalankan sendiri, atau ditinjau |
| Research | Otomatis | Dijalankan sendiri dan dapat dianalisis ulang |
| Sinyal | Otomatis | Ditinjau dan dikoreksi; koreksi dicatat sebagai keputusan manusia terpisah (`FR-UX-04`) |
| Entry | Otomatis di L3, setelah syarat BM-09 terpenuhi | "Pakai sinyal": entry manual (L1) atau persetujuan (L2) |

Perbedaan mode tidak menyangkut kualitas analisis atau aturan keselamatan.

### BM-07 — Hierarki rules dan pemisahan dari cakupan

- **Master Rules**: batas tertinggi yang tidak boleh dilanggar.
- **Asset/Account Rules**: pembatas per instrumen dan per akun.
- **Bot Rules**: boleh memperketat, tidak boleh melonggarkan lapisan di atasnya.

Semua lapisan ditegakkan oleh Risk Engine, bukan di dalam setiap bot, sehingga tidak ada bot yang dapat lupa atau gagal menegakkannya. Rules efektif adalah irisan paling ketat (ARCHITECTURE Bab 10.2).

**Scope Configuration** terpisah dari rules: pilihan instrumen, watchlist, kelas pasar, dan strategi yang diteliti. Cakupan menentukan apa yang diteliti, tidak mengubah batas risiko.

### BM-08 — Empat pengaman

1. **Asal instrumen dicatat.** Setiap sinyal membawa tanda asal: Discovery atau pilihan pengguna. SAKSI menilai keduanya terpisah, karena pemilihan manual rawan bias seleksi.
2. **"Pakai sinyal" bukan jalur order langsung dari UI** (`FR-BOT-11`).
   - L1: tombol menyalin parameter sinyal agar pengguna memasukkannya sendiri di aplikasi broker.
   - L2 (P2): tombol mengirim ke jalur persetujuan yang tetap melalui Event Gate dan Risk Engine.
3. **Entry manual dapat disinkronkan secara read-only**, bergantung pada dukungan provider. Sinkronisasi tidak dianggap bukti bahwa seluruh entry manual terdeteksi. Bila provider tidak menyediakan API atau data transaksi yang memadai, AIGES menampilkan status posisi "belum tersinkronisasi", bukan menganggapnya tidak ada.
4. **Satu klik Beginner memiliki syarat kelayakan**: pernyataan risiko yang disetujui, mulai di demo, preset rules konservatif, dan hanya strategi yang lolos promosi (`FR-UX-03`).

### BM-09 — Gerbang promosi berlaku sama untuk semua mode

- Strategi yang belum lolos promosi tidak boleh dipakai untuk auto-trading live, di mode apa pun (`PR-01`, `FR-UX-02`).
- Konsekuensinya: sebelum ada strategi yang lolos gerbang bukti, Beginner hanya dapat berjalan di L1 demo, dan auto-trading live belum tersedia.
- Master tetap dapat menerima sinyal dari strategi berstatus research untuk dianalisis, dengan status strateginya ditampilkan jelas di Signal Card.

### BM-10 — Independensi worker bukan independensi dari aturan sistem

Worker bebas menjalankan tugasnya, tetapi tidak memiliki jalur untuk melewati kontrol keselamatan. Setiap jalur menuju eksekusi melewati Event Gate, Risk Engine, dan token otorisasi, siapa pun yang memulainya.

## 3. Rancangan alur konseptual

```text
Controller (mode Master / Beginner)        Pengguna (pemanggilan langsung)
        |                                            |
        +--------------------+-----------------------+
                             v
   Worker: Discovery/Explore -> Research (strategi × instrumen) -> [P2] Executor
                             |
          Layanan bersama (tidak dapat dilewati):
            Event Gate, Risk Engine  -> sinkron di jalur Trade Proposal/eksekusi
            SAKSI                    -> asinkron setelah sinyal terbit
            Recorder                 -> berjalan terus
                             |
   ResearchSignal -> TradeProposal (per akun) -> Signal Card -> ExecutionOrder (P2)
                             |
   Journal dan Evidence Ledger: provenance hasil worker dan keputusan pengguna
```

Diagram menunjukkan pembagian tanggung jawab, bukan urutan wajib semua layanan.

## 4. Kesesuaian dengan dokumen terkunci

### 4.1 Sudah sesuai

| Keputusan | Rujukan dokumen |
|---|---|
| Satu engine untuk dua mode | PRD Bab 7.9, `FR-BOT-21` |
| Mode per tahap Master; koreksi dicatat terpisah dan dinilai SAKSI | `FR-UX-04` |
| Full-auto Beginner dengan syarat demo, preset konservatif, strategi terpromosi | `FR-UX-03` |
| Level otomasi L0–L3 per akun; L2/L3 hanya strategi terpromosi | PRD Bab 7.10, `FR-UX-02`, `PR-01` |
| Signal Card per akun | `FR-UX-01` |
| Manager tidak mengirim order, tidak memaksa sinyal, tidak melewati Event/Risk | `FR-BOT-02` |
| Worker terdaftar dengan identitas, cakupan, izin, versi aturan | `FR-BOT-04` |
| Kontrak job dan report berversi dengan peminta | `FR-BOT-05`, ARCHITECTURE Bab 5.2 |
| Hierarki Master > Asset/Account > Bot; irisan paling ketat | PRD Bab 7.8, ARCHITECTURE Bab 10.2 |
| UI tanpa jalur order langsung | `FR-BOT-11` |
| Startup fail-closed | `FR-BOT-09` |

### 4.2 Belum ada atau perlu dipertegas

| No | Dokumen sekarang | Keputusan diskusi |
|---|---|---|
| K-16 | Pengguna dapat start/stop/membatasi bot (`FR-BOT-02`), tetapi pemanggilan worker secara langsung oleh pengguna dengan kontrak yang sama belum eksplisit | BM-02 |
| K-17 | Tidak ada tanda asal instrumen (Discovery vs pilihan pengguna) dan penilaian SAKSI per asal | BM-08 poin 1 |
| K-18 | Perilaku tombol "Pakai sinyal" di L1 dan L2 belum didefinisikan | BM-08 poin 2 |
| K-19 | Sinkronisasi read-only posisi yang dibuka manual di luar AIGES dan status "belum tersinkronisasi" belum ada; `FR-BOT-23` hanya membandingkan order yang dikirim AIGES | BM-08 poin 3 |
| K-20 | Scope Configuration belum dibedakan secara eksplisit dari rules | BM-07 |
| K-21 | SAKSI asinkron terhadap Research belum ditegaskan di ARCHITECTURE | BM-04 |
| K-22 | Master menerima sinyal strategi berstatus research dengan status ditampilkan di Signal Card belum eksplisit | BM-09 |

### 4.3 Kode

Worker legacy saat ini berupa CLI satu kali tanpa job runner (G-08 di audit kode). Fondasi job runner dan daemon dikerjakan di Tahap 0 (`T0-16`). Catatan ini tidak mengubah task tersebut.

## 5. Yang sengaja belum diputuskan

- Daftar field persis "Pakai sinyal" yang disalin di L1 dan format penyajiannya (bergantung design.md).
- Provider mana yang mendukung sinkronisasi read-only posisi manual (bergantung PoC-05).
- Isi preset rules konservatif Beginner (dibahas di poin risk, bersama `OD-03`).
- Bentuk UI pemanggilan worker langsung untuk Master (design.md Bab 12).

## 6. Usulan perubahan dokumen (belum diterapkan)

| Dokumen | Bagian | Usulan |
|---|---|---|
| PRD | Bab 7.4 | Tiga kelompok peran (BM-01) dan prinsip BM-10 |
| PRD | `FR-BOT-02` / requirement baru | Pemanggilan worker langsung oleh pengguna dengan kontrak yang sama (BM-02, K-16) |
| PRD | `FR-RESEARCH-07` / `FR-SAKSI-03` | Tanda asal instrumen dan pelaporan SAKSI per asal (BM-08, K-17) |
| PRD | `FR-UX-01`, `FR-UX-02` | Perilaku "Pakai sinyal" per level dan status strategi di Signal Card (BM-08, BM-09, K-18, K-22) |
| PRD | Requirement baru (P2) | Sinkronisasi read-only posisi manual dan status belum tersinkronisasi (K-19) |
| PRD | Bab 7.8 | Scope Configuration terpisah dari rules (BM-07, K-20) |
| ARCHITECTURE | Bab 5.2 | Provenance hasil worker (BM-03); SAKSI asinkron (BM-04, K-21) |
| design.md | Bab 12 | Halaman pemanggilan worker untuk Master dan alur satu klik Beginner |
