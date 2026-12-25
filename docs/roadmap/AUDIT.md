# Protokol audit batch

Keputusan owner 21 Des 2026, diperbarui 25 Des 2026 (K-30). Setiap PR batch diperiksa sesuai risikonya sebelum merge; audit independen penuh hanya wajib untuk Critical. Protokol ini bisa dijalankan siapa saja: auditor Claude atau agen lain. Audit bukan milestone: milestone adalah gerbang hasil produk, sedangkan audit adalah langkah tetap di setiap batch (lihat [`batches/README.md`](batches/README.md) Bab 4, langkah Review → Selesai).

Cara menjalankan:

> Audit PR #<n> (batch <ID>) sesuai `docs/roadmap/AUDIT.md`. Sinkron dulu: `git fetch origin`, `git checkout main`, `git pull --ff-only origin main`.

## 1. Siapa yang mengaudit

| Risiko batch | Auditor |
|---|---|
| **Critical** | Satu audit independen berbukti sebelum merge: auditor Claude, atau agen kelas A di **sesi berbeda** dari pembuat batch. Idealnya juga **model berbeda** (mis. batch dikerjakan Antigravity, diaudit Opus, atau sebaliknya) |
| High | Pelaksana menjalankan uji integrasi dan uji jalur gagal yang relevan, memeriksa kriteria terima, dan CI hijau. Tidak ada pemeriksa independen kedua |
| Medium | Pelaksana menjalankan test kriteria terima dan test regresi, dan CI hijau |
| Low | Self-test dan CI. Bab 3 butir 6 (invarian, secret, data karangan) tidak pernah dilewati |

**Risiko aktual mengalahkan label (K-32).** Perubahan yang menyentuh autentikasi, idempotency, Event Gate, penegakan risiko, migrasi database, atau pemulihan sesudah crash diperiksa sesuai risikonya, walau kecil dan walau batch-nya berlabel lebih rendah. Pelaksana menyebut perubahan seperti ini di laporan. Yang me-merge memeriksa daftar file PR dan menahan PR yang seharusnya diperlakukan sebagai Critical.

Yang me-merge PR High ke bawah memastikan: checklist [`batches/README.md`](batches/README.md) Bab 5.1 terisi, file sesuai `Touches`, dan CI hijau. Agen pembuat tetap tidak me-merge PR sendiri.

**Tidak saling menunggu (K-30).** Batch yang menunggu audit hanya menahan batch yang bergantung pada perubahannya. Batch lain tetap dikerjakan dan di-merge.

**Aturan pokok: auditor Critical tidak pernah sesi yang sama dengan pembuat batch.** Laporan pembuat dianggap klaim, bukan bukti.

**Fix auditor juga perlu verifikator** untuk batch Critical. Untuk risiko di bawahnya cukup test sebelum dan sesudah, CI, dan pencatatan di laporan. Di batch Critical, begitu auditor mengubah kode produksi, untuk perubahan itu ia adalah pembuat, dan fix-nya diverifikasi agen atau sesi lain sebelum merge: minimal membaca diff, menjalankan test, dan mengembalikan bug untuk memastikan test gagal. Berlaku juga untuk PR audit fase yang memuat bug Critical. Kode produksi mencakup `crates/`, `apps/`, `config/`, migrasi, `.github/`, dan `aiges-audit`; melonggarkan atau menghapus test juga dihitung. Bila verifikator tidak tersedia, PR ditandai `butuh review independen` dan tidak di-merge.

**Verifikator** memakai konteks baru **dan** bukan pembuat perubahan itu, menerima SHA dan kontrak ini (bukan kesimpulan pembuat), dan verdict-nya ditempel utuh di PR.

## 2. Persiapan

```powershell
git fetch origin
git checkout main
git pull --ff-only origin main
git fetch origin pull/<n>/head:audit-<n>
git worktree add $env:TEMP\aiges-audit-<n> audit-<n>
cd $env:TEMP\aiges-audit-<n>
$env:CARGO_TARGET_DIR = "$env:TEMP\aiges-audit-<n>-target"; $env:CARGO_INCREMENTAL = "0"
```

Baca: file batch, laporan `docs/reports/<ID>.md`, diff PR (`git diff origin/main...audit-<n>`), dan rujukan PRD/ARCHITECTURE di batch.

## 3. Checklist

Kedalaman mengikuti risiko (keputusan owner 25 Des 2026). Tabel ini tidak menghapus cek yang diwajibkan PRD, ARCHITECTURE, atau batch.

| Risiko | Kedalaman minimum |
|---|---|
| **Critical** | Seluruh checklist, keamanan, kegagalan yang dipicu dengan sengaja, pemulihan, PoC runtime, dan verifikasi independen |
| **High** | Kriteria terima, jalur gagal, mutasi inti, dan uji integrasi atau PoC |
| **Medium** | CI, kriteria terima, test regresi, dan beberapa mutasi |
| **Low** | CI, baca diff, dan cek kriteria (Bab 1) |

Header batch memakai `Critical`, `High`, atau `Low`; baris Medium dipakai untuk PR di luar batch dan task Medium yang digabung ke batch Low.

1. **Jalankan sendiri, jangan percaya laporan:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo test --workspace --locked` dengan `AIGES_BEI_SAMPLES_DIR=data\bei-samples`; bandingkan jumlah test dengan laporan
   - `aiges-audit roadmap-status`
   - `aiges-audit secret-scan --ref HEAD`
2. **Lingkup:** `git diff --name-only origin/main...audit-<n>` hanya berisi path di `Touches`. Migrasi lama tidak berubah. Dependency baru tercatat beserta alasannya.
3. **Mutasi batch:** ulangi minimal 2 mutasi dari tabel batch dan pastikan gagal **saat test berjalan**. Gagal kompilasi tidak dihitung sebagai tertangkap.
4. **Mutasi auditor (wajib ≥ 3 untuk High/Critical)**, diarahkan ke pola yang terbukti sering lolos di AIGES:
   - **Fail-open:** data, gerbang, kalender, kurs, atau config yang kosong/hilang malah dianggap lolos (contoh nyata: P0B-01-A1, F-40).
   - **Satu sisi saja:** cek yang hanya teruji untuk long/base/bid tapi tidak untuk short/quote/ask (F-71).
   - **Urutan input:** hasil berubah kalau urutan input diubah (F-72).
   - **Batas:** `<` lawan `<=`, inklusif lawan eksklusif (F-42).
   - **Retry dan error:** error di tengah jalan menghentikan job, atau diam-diam diabaikan (F-45, F-41).
   - **Data karangan:** nilai default yang menggantikan data hilang (jam lokal, kurs 1, G = 0).
5. **Kesesuaian spec:** setiap requirement di batch punya test atau bukti; tidak bertentangan dengan PRD/ARCHITECTURE; batas crate (ARCHITECTURE Bab 4) dan ADR dipatuhi.
6. **Aturan tetap:**
   - tidak ada jalur order yang melewati Event Gate/Risk/token; token asal `MANUAL` tidak bisa diminta bot, worker, AI, atau MCP (`FR-BOT-29`);
   - tidak ada data karangan;
   - secret dan nomor akun tidak muncul (termasuk fixture test dan laporan);
   - data mentah provider tidak di-commit;
   - verdict tidak dinaikkan (NOT RUN/INCONCLUSIVE ≠ PASS).
7. **Status:** baris STATUS dan ROADMAP sesuai bukti (Selesai hanya bila semua gate PASS); batch `Status` = `Review`; laporan ter-commit.
8. **Bukti lapangan** (batch live/PoC): angka di laporan cocok dengan file ringkasan hasil program, bukan ketikan.
9. **Jalur asli** (keputusan owner 25 Des 2026, dari `AUD-P0-SAKSI-01`). Berlaku untuk PR yang mengubah job, CLI, atau modul yang dipanggilnya:
   - auditor menjalankan job atau CLI yang asli dari awal sampai akhir, termasuk job yang memakai kode yang diubah walau file job itu sendiri tidak berubah;
   - ada test yang menjalankan job asli dan mencocokkan **angka hasilnya** dengan nilai yang dihitung terpisah (mis. jumlah TP, SL, dan tidak terisi). `SUCCEEDED` atau replay yang sama persis tidak cukup, karena hasil yang salah juga bisa diulang sama persis;
   - data yang wajib ada tetapi tidak ketemu membuat job gagal. Tidak pernah diganti nilai kosong atau dihitung sebagai hasil pasar (mis. `unfilled_expired`);
   - setiap "belum diverifikasi" atau test yang dilewati di PR dan laporan punya ID temuan di `bug_finding.md`, atau menunjuk batch yang sudah memuat pekerjaannya. Butir ini berlaku untuk semua PR.

   Kode lama diperiksa saat ada PR yang menyentuhnya; butir ini tidak menahan batch lain.

## 4. Audit UI (mulai P1-E4, batch yang menyentuh `apps/client/`)

1. Setiap layar yang berubah dibandingkan berdampingan dengan prototipe [`docs/ui/reference/`](../ui/reference/README.md) di 1440×860 dan 390×844 (K-20), lalu dicek terhadap [`docs/design.md`](../design.md) Bab 9 dan 10. Layar yang tidak ada di prototipe dan belum disetujui owner membuat PR dikembalikan.
2. Screenshot setiap halaman yang berubah di ukuran desktop dan Android (lebar ponsel), mode terang/gelap bila didukung, dilampirkan di laporan audit.
3. Satu tampilan untuk semua pengguna (K-22): tidak ada mode atau sakelar pemula/master. Order manual yang melewati batas menampilkan peringatan dan tetap bisa dikirim setelah dikonfirmasi (K-21), kecuali kill switch aktif (K-23); order bot dengan pelanggaran yang sama ditolak.
4. Aksi berbahaya (kill switch, hapus, ubah risiko, otorisasi order, login akun MT5) wajib punya konfirmasi eksplisit, dan tidak ada yang terkirim tanpa approve gate.
5. Status kosong, memuat, error, dan koneksi engine putus ditampilkan jelas; UI tidak pernah menampilkan data lama seolah terbaru.
6. Aksesibilitas dasar: label untuk kontrol, urutan fokus keyboard, kontras teks.
7. Tidak ada secret, token pairing, atau kredensial broker yang tampil atau tersimpan di client (ARCHITECTURE Bab 3, K-3).
8. Profil koneksi (`FR-PLAT-06`): tanpa base URL hardcode; loopback, LAN, Tailscale, dan domain VPS teruji.
9. Skill UI wajib (K-19, [`.agent/skills/README.md`](../../.agent/skills/README.md)): berlaku untuk semua pekerjaan UI, termasuk PoC dan prototipe di luar `apps/client/`. Laporan batch memuat keluaran `impeccable detect --json --no-config` dan Delivery Gate `antislop` per butir. Auditor menjalankan ulang keduanya. Tanpa bukti itu PR dikembalikan; `NOT RUN` dari pembuat berarti PR belum boleh merge sampai auditor menjalankannya.

## 5. Keputusan

| Hasil | Tindakan |
|---|---|
| Semua cek lulus, CI 4 job hijau, SHA cocok (di bawah), dan fix auditor di batch Critical sudah diverifikasi | **Langsung merge** (squash), tanpa menunggu owner (keputusan owner 21 Des 2026) |
| Temuan yang boleh diperbaiki auditor (Bab 5.1) | Auditor memvalidasi ulang bug-nya lalu memperbaiki di branch PR, tidak dilempar balik ke pelaksana. Tunggu CI hijau, ditambah **verifikasi pihak lain (Bab 1)** untuk Critical, lalu merge. **Kalau temuannya bug**, entri lengkap wajib sudah ada di [`docs/reports/bug_finding.md`](../reports/bug_finding.md) (PR + SHA, bug + bukti, fix, hasil test) sebelum merge |
| Temuan yang wajib dikembalikan (Bab 5.1), risiko uang/order, atau data karangan | **Jangan merge.** Tulis temuan (bug juga dicatat di `bug_finding.md` dengan status `CONFIRMED`) dan kembalikan ke batch (status `Berjalan`) |
| PR paralel bentrok di STATUS/ROADMAP | Rebase, isi angka Ringkasan dengan hasil hitung (`roadmap-status` menunjukkan angka yang benar), lalu jalankan ulang cek |

### 5.0 Temuan yang menahan dan yang tidak

Temuan **menahan** merge PR itu bila salah satu ini benar: kriteria terima tidak terpenuhi, data bisa rusak atau hilang, kegagalan dilaporkan sebagai sukses, bukti riset bisa salah, secret bocor, izin bisa dilewati, atau jalur order bisa melewati gerbang. Temuan lain masuk `bug_finding.md` beserta tujuan perbaikannya, dan PR boleh di-merge.

### 5.1 Batas perbaikan langsung oleh auditor

Keputusan owner 25 Des 2026. Batasnya dampak perubahan, bukan jumlah baris.

| Auditor boleh memperbaiki langsung | Kembalikan ke pelaksana atau tanya owner |
|---|---|
| Bug lokal yang penyebabnya jelas | Perubahan arsitektur atau desain |
| Penanganan error | Kontrak API, skema DB, atau format data |
| Validasi input yang terlewat | Batas keamanan dan izin |
| Test yang belum menutup kriteria terima | Kriteria terima atau keputusan yang sudah dikunci |
| Regresi dokumen atau perubahan tidak sengaja | Perbaikan yang butuh perubahan lintas batch |
| Perbaikan kecil tanpa mengubah kontrak | |

Setiap perbaikan langsung:

- memakai commit terpisah yang menjelaskan temuan dan alasannya;
- punya test yang gagal sebelum dan lulus sesudah perbaikan;
- tercatat di laporan audit dan, bila berupa bug, di `bug_finding.md`;
- tidak menghapus commit atau laporan pelaksana;
- tidak otomatis dianggap lulus audit. Verifikasi pihak lain (Bab 1) wajib untuk Critical.

Kriteria terima tidak pernah diturunkan untuk mengejar jumlah PR. Mengubah urutan kerja boleh; menghapus syarat milestone butuh keputusan owner dan analisis dampak ke PRD.

Setelah merge: hapus worktree dan target di `%TEMP%`. Status batch menjadi `Selesai` di commit berikutnya yang menyentuh batch itu.

**SHA.** Laporan audit mencatat SHA kode yang diaudit. Commit sesudahnya hanya boleh berisi laporan atau registry (cek `git diff --name-only <sha-diaudit>..<kepala>`); perubahan kode berarti bagian itu diaudit ulang. CI harus hijau pada SHA kepala PR. SHA kepala dan SHA squash dicatat di komentar PR saat merge.

## 6. Laporan audit

**Aturan global owner (21 Des 2026):** setiap bug dari hasil kerja agen dicatat di [`docs/reports/bug_finding.md`](../reports/bug_finding.md). PR yang punya bug yang menahan (Bab 5.0) tidak di-merge sebelum fix selesai, terverifikasi test, dan tercatat di file itu (K-12, diubah K-30).

Tulis ke `docs/reports/<ID>-audit.md` dan commit ke branch PR **sebelum** merge. Wajib untuk Critical. Untuk High ke bawah, buktinya ada di laporan pelaksana; file audit hanya dibuat bila auditor memeriksa atau memperbaiki PR itu. Isinya:

- PR, commit yang diaudit, auditor (sesi/model)
- Hasil Bab 3 per butir: perintah + potongan output, jumlah test
- Tabel mutasi: batch dan auditor (mutasi, tertangkap/lolos, test penangkap)
- Temuan: ID `<ID batch>-A<n>`, severity, bukti, tindakan (diperbaiki di commit X / dikembalikan)
- Keputusan: merge / dikembalikan
- SHA dasar (`main`), SHA kode yang diaudit, dan verifikator bila ada fix auditor
- Untuk setiap bukti test: apa yang dibuktikan dan apa yang **tidak** dibuktikan

Batch Critical tidak boleh `Selesai` tanpa file audit ini. Dicek CI (`roadmap-status`). Pengecualian untuk batch lama tercatat di `aiges-audit` beserta alasannya.

## 7. Audit fase

Audit batch dan audit fase adalah kewajiban terpisah. Audit fase dijalankan sebelum gerbang milestone sebuah fase dinyatakan lulus, atau atas perintah owner. Lingkup, domain, dan kriterianya hanya milik fase itu; kriteria fase lain tidak dicampur.

1. **Rencana** (`docs/reports/phase-audit/<FASE>/00-rencana-audit.md`): SHA baseline, inventaris domain, kontrak, test, PoC, bug yang diketahui, keterbatasan, urutan.
2. **Laporan per domain** (`<DOMAIN>.md`): klaim lama yang terkonfirmasi/ditolak, bukti, temuan, kepatuhan PRD dan ARCHITECTURE, verdict.
3. **Registry**: semua bug masuk `docs/reports/bug_finding.md`.
4. **PR perbaikan** kecil per akar masalah, masing-masing lewat Bab 1–6.
5. **Laporan akhir** (`99-verdict.md`): SHA awal dan akhir, matriks domain, bug selesai/terbuka, item BLOCKED/INCONCLUSIVE, risiko, rekomendasi milestone. Audit fase tidak otomatis membuka fase berikutnya.

## 8. Verdict

| Tingkat | Verdict yang sah |
|---|---|
| Gate dan kriteria | `PASS` · `FAIL` · `BLOCKED` · `INCONCLUSIVE` · `NOT RUN` |
| Domain dan fase | `PASS` · `PASS WITH LIMITATIONS` · `BLOCKED` · `FAIL` · `INCONCLUSIVE` |

`PASS` dan `PASS WITH LIMITATIONS` hanya sah bila **semua gate wajib PASS** dan tidak ada bug Critical/High atau prioritas `P0` yang belum `RESOLVED`; `PASS WITH LIMITATIONS` juga butuh sisa keterbatasan yang sudah diterima owner. Gate wajib yang gagal = `FAIL`. Fase dengan gate wajib yang belum dijalankan bukan `PASS WITH LIMITATIONS`. `NOT RUN` pada gate wajib membuat fase paling tinggi `INCONCLUSIVE` atau `BLOCKED`.
