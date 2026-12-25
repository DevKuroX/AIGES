# Batch kerja

Keputusan owner 20 Des 2026: milestone dipecah menjadi **batch**. Milestone tetap gerbang hasil (lulus/tidak lulus), sedangkan batch adalah unit kerja yang bisa dijalankan mandiri oleh agen di PC atau VPS tanpa prompt di chat.

**1 batch = 1 file = 1 branch = 1 PR = 1 sesi agen.**

Cara menjalankan, cukup satu kalimat ke agen:

> Kerjakan `docs/roadmap/batches/<file>.md` sesuai `docs/roadmap/batches/README.md`.

## 1. Pembagian batch

Risiko, mode, dan kelas agen setiap task berasal dari [`ROADMAP.md`](../ROADMAP.md) Bab 4.9 (keputusan owner K-6).

| Risiko task | Isi batch | Mode | Kelas agen | Gate wajib | Bukti tambahan |
|---|---|---|---|---|---|
| **Critical** | **Tepat 1 task** (task L/XL dipecah menjadi sub-batch, mis. B-04a/B-04b) | Single | A | A, B, C (bila ada asumsi teknis), D, E, F | Uji mutasi wajib; audit independen auditor sebelum merge |
| **High** | 1 task, atau 2 task yang bisa dikerjakan bersama tanpa memperbesar scope (K-28). PoC yang membuktikan task itu ikut task-nya | Single atau Paralel | B (atau A) | A, B, D, E, F | Uji mutasi untuk logika baru |
| **Low / Medium kecil** | 2–5 task kecil yang terkait, digabung | Paralel | C (atau B) | A, D, F | — |

Aturan tambahan:

- Risiko batch tidak boleh lebih rendah dari risiko task tertinggi di dalamnya.
- Kelas C tidak boleh menyentuh migrasi, Risk, SAKSI, jalur order, atau secret.
- Batch hanya berisi task yang semua dependensi **teknisnya** `Selesai` (ROADMAP 3.3 #4, K-16), kecuali deviasi yang tertulis di batch dan disetujui owner. Milestone atau kelas pasar lain yang belum lulus bukan alasan menahan task yang tidak memakainya.
- Batch yang butuh tindakan owner (hadir di PC, keputusan, akses) menuliskannya di baris **Prasyarat owner** atau **Keputusan owner yang dibutuhkan**, dan daftarnya ada di STATUS Bab "Prasyarat owner". `Siap` berarti definisinya lengkap dan dependensi teknisnya terpenuhi; bila prasyaratnya berbunyi "wajib sebelum mulai", agen tidak mulai sebelum owner memenuhinya.
- Task yang menunggu keputusan owner tidak dibuat batch-nya sampai keputusan ada.

- Epic XL (P1-E*, P2-E*) dipecah menjadi beberapa batch per bagian (mis. `P14-01`..`P14-04` untuk P1-E4), sesuai ROADMAP 3.3 #3. Pemecahan Draft saat ini mengikuti milestone P1/P2 dan difinalkan saat fase itu dibuka.
- Task yang tidak butuh coding (keputusan owner seperti D-01, atau aksi owner seperti ToS A-04) tidak dibuatkan batch.

Semua aturan di atas dicek CI (`aiges-audit roadmap-status`).

**Peta lengkap 0 → live** ada di [`STATUS.md`](../STATUS.md) Bab "Rencana batch": setiap task ROADMAP yang butuh coding sudah punya batch, berstatus `Siap` (boleh dikerjakan) atau `Draft` (sudah dipetakan, isinya dilengkapi auditor saat dependensinya hampir selesai, supaya tidak basi oleh hasil batch sebelumnya atau keputusan owner yang belum ada).

## 2. Paralel tanpa konflik

Dua batch boleh berjalan bersamaan **hanya** bila keduanya saling menyebut di field `Paralel dengan`, dan:

1. daftar `Touches` keduanya tidak bertumpuk (path sama, atau folder yang memuat path lain);
2. tidak keduanya menambah migrasi (`Migrasi: ya`), karena nomor migrasi akan bentrok;
3. dependensinya independen. Dua batch Critical boleh bersamaan dengan syarat yang sama (K-32), dan masing-masing tetap diaudit independen sebelum merge;
4. maksimal 3 batch bersamaan di VPS dan 2 di laptop (K-31, K-36), masing-masing dengan worktree dan `CARGO_TARGET_DIR` sendiri. Build Rust berat tetap satu per satu di tiap mesin.

`docs/roadmap/STATUS.md` dan `docs/roadmap/ROADMAP.md` boleh disentuh semua batch, tetapi **hanya baris task milik batch itu sendiri**.

## 3. Header batch (wajib, dibaca CI)

| Field | Isi |
|---|---|
| ID | `<FASE>-<nomor>`, mis. `P0A-01`. Nama file diawali ID |
| Status | `Draft` · `Siap` · `Berjalan` · `Review` · `Selesai` · `Dibatalkan` |
| Task | ID task ROADMAP, dipisah koma |
| Risiko | `Critical` · `High` · `Low` |
| Mode | `Single` · `Paralel` |
| Kelas agen | `A` · `B` · `C` |
| Touches | Path/folder yang boleh diubah, dipisah koma (folder diakhiri `/`) |
| Migrasi | `ya` / `tidak` |
| Paralel dengan | ID batch lain, atau `—` |
| Branch | Nama branch PR |
| Laporan | `docs/reports/<ID>.md` |

Batch berstatus `Selesai` wajib punya laporan yang sudah ter-commit.

## 4. Siklus hidup

1. **Draft → Siap:** auditor menulis batch, owner menyetujui.
2. **Siap → Berjalan:** agen mulai. Commit pertama di branch mengubah status batch menjadi `Berjalan` dan status task di STATUS menjadi `Berjalan` (dengan alasan).
3. **Berjalan → Review:** PR dibuka, CI hijau, laporan ter-commit.
4. **Review → Selesai:** audit sesuai [`../AUDIT.md`](../AUDIT.md), sesuai risikonya (K-30), untuk Critical oleh auditor di sesi berbeda dari pembuat batch. Yang me-merge: Bab 4.1. Temuan dalam batas AUDIT Bab 5.1 diperbaiki auditor; yang di luar batas itu mengembalikan batch ke `Berjalan`.

**Selesai tapi belum dipakai mesin.** Task yang modulnya sudah lengkap dan teruji tetapi belum dipanggil job, CLI, atau daemon ditulis `Selesai` dengan Alasan diawali **Modul saja**, lalu menyebut batch yang akan memanggilnya. Bila belum ada batch yang memanggilnya, atau acceptance task itu sendiri meminta perilaku di jalur nyata dan perilaku itu tidak ditugaskan ke task lain, statusnya `Sebagian` (contoh: B-07). Keputusan owner 25 Des 2026.

### 4.1 Siapa yang me-merge

Penerapan K-30 dan K-32 (25 Des 2026). Aturan lama "agen pembuat tidak pernah merge" dicabut.

| Risiko | Yang me-merge |
|---|---|
| Low, Medium, High | **Pelaksana sendiri**, langsung, tanpa menunggu auditor atau owner |
| Critical | Auditor, sesudah satu audit independen. Bug dalam batas AUDIT Bab 5.1 diperbaiki auditor di PR itu juga, tidak dikembalikan |

Pelaksana me-merge (`gh pr merge --squash --match-head-commit <SHA>`) bila semua ini benar:

1. CI 4 dari 4 hijau di SHA kepala PR, dan branch sudah memuat `main` terbaru.
2. Checklist Bab 5.1 terisi. Tidak ada kriteria terima yang `NOT PROVEN`, `FAIL`, atau tanpa bukti.
3. File yang berubah hanya yang ada di `Touches`.
4. Tidak ada temuan yang menahan (AUDIT Bab 5.0) yang masih terbuka.
5. Perubahan tidak menyentuh autentikasi, idempotency, Event Gate, penegakan risiko, migrasi database, atau pemulihan sesudah crash, kecuali batch itu memang memintanya dan test-nya ada. Di luar itu, PR diperlakukan sebagai Critical.

Ada yang tidak terpenuhi: PR dibiarkan terbuka, alasannya ditulis di PR, dan auditor yang menyelesaikannya. Gate yang `BLOCKED` hanya karena butuh alat atau kehadiran owner tidak menahan merge kode; status batch tetap `Review` sampai gate itu dijalankan. Sesudah merge, pelaksana memastikan CI `main` hijau.

## 5. Aturan kerja umum (berlaku untuk semua batch)

- Mulai dari `main` terbaru: `git fetch origin && git checkout main && git pull --ff-only origin main`. Buat branch sesuai header.
- Baca `AGENTS.md`, `docs/RULES.md`, batch ini, dan semua rujukan yang disebut batch.
- Ubah **hanya** path di `Touches`. Kalau perlu menyentuh path lain, berhenti dan laporkan.
- Batch UI menyalin tampilan dari prototipe [`docs/ui/reference/`](../../ui/reference/README.md) (K-20). Layar yang tidak ada di sana: berhenti dan laporkan.
- Batch yang menyentuh UI wajib memakai skill `impeccable` dan `antislop` di [`.agent/skills/`](../../../.agent/skills/README.md) dan melampirkan buktinya di laporan (K-19).
- Batch yang mengubah job, CLI, atau modul yang dipanggilnya wajib punya test yang menjalankan job asli dan mencocokkan angka hasilnya, bukan hanya `SUCCEEDED`. Data wajib yang tidak ketemu membuat job gagal. Di semua batch, setiap "belum diverifikasi" diberi ID temuan atau menunjuk batch yang memuatnya ([`../AUDIT.md`](../AUDIT.md) Bab 3 butir 9).
- Tidak ada endpoint order di batch P0 dan P1; di P2 hanya batch yang menyebutnya. Secret, nomor akun, dan data mentah provider tidak dicetak dan tidak di-commit. Pemindai A-12 di CI akan gagal.
- JANGAN sentuh `docs/dev-notes/2026-12-18-project-audit.md` (untracked milik owner).
- Build dengan `CARGO_INCREMENTAL=0`. Uji mutasi di worktree `%TEMP%\aiges-mut-<ID>` dengan `CARGO_TARGET_DIR` di `%TEMP%`, lalu hapus. Tidak ada log di `target/`.
- Berhenti dan laporkan kalau sisa disk C: < 8 GB.
- **Mesin (K-33):** default VPS. Laptop hanya bila yang dibuktikan memang perilaku Windows. Di batch yang ditulis sebelum 25 Des 2026, "di PC" untuk DB, data sampel, atau akses Exness berarti mesin tempat batch itu berjalan.
- Akses Exness dari VPS: kredensial demo menurut [`dev-environment.md`](../../operations/dev-environment.md). Sebelum mulai, pastikan `api.exness.com` terjangkau; kalau tidak, verdict BLOCKED.
- Akses Exness dari laptop: Tailscale aktif dengan "Use Tailscale DNS". `Resolve-DnsName api.exness.com` tidak boleh `::1` / `202.3.218.137` (blokir ISP, F-39). Kalau masih, verdict BLOCKED.
- File JSON dan laporan harus UTF-8 dan ditulis oleh program (bukan `Tee-Object`).
- Commit dan pesan squash tidak memuat `Co-authored-by` (keputusan owner 25 Des 2026). Penulis commit memakai identitas git owner.
- Migrasi lama tidak pernah diubah. Dependency baru didaftar beserta alasannya.
- Verdict hanya `PASS` / `FAIL` / `BLOCKED` / `INCONCLUSIVE` / `NOT RUN`. Kriteria yang tidak terpenuhi = FAIL. Jangan pernah mengubah BLOCKED, INCONCLUSIVE, atau NOT RUN menjadi PASS.
- Dokumen baseline (PRD, ARCHITECTURE, RULES) tidak diubah. Di ROADMAP hanya kolom status/evidence task milik batch. Konflik spec dilaporkan sebagai temuan.
- Sebelum push: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo run --locked -p aiges-worker --bin aiges-audit -- roadmap-status`, dan `... -- secret-scan --ref HEAD`.

### 5.1 Checklist sebelum PR

Wajib diisi di laporan (keputusan owner 25 Des 2026). Tiap butir berisi bukti, atau `TIDAK RELEVAN` beserta alasannya, atau `NOT PROVEN` bila belum bisa dibuktikan. Butir kosong berarti PR belum siap diaudit.

| Butir | Berlaku untuk |
|---|---|
| Setiap kriteria terima menunjuk test atau PoC yang membuktikannya | semua |
| Input hilang, kosong, atau salah menghasilkan error yang jelas, bukan nilai pengganti | semua yang mengubah kode |
| Kegagalan menghasilkan exit code bukan 0 dan tidak meninggalkan hasil setengah jadi | jalur gagal yang terlihat lewat CLI atau proses |
| Proses dimatikan paksa di tengah lalu dijalankan lagi: tidak ada data ganda, hilang, atau tertahan | komponen dengan state tersimpan |
| DB versi sebelumnya berisi data naik ke versi baru tanpa kehilangan | migrasi dan penyimpanan |
| Perilaku API dicek ke dokumentasi resminya, dengan tautan | batch yang memakai API luar |
| Setiap cek baru dihapus sementara dan test-nya terbukti gagal saat berjalan | semua yang mengubah kode |
| Tidak ada klaim "diperbaiki" untuk bug yang belum direproduksi, dan baris task lain di STATUS dan ROADMAP tidak terpotong | semua |

## 6. Laporan

- Ditulis ke `docs/reports/<ID>.md` dengan format **Task Report 10 bagian** (lihat [`_TEMPLATE.md`](_TEMPLATE.md)), lalu ikut di-commit di PR yang sama.
- **SHA dasar** (`main` saat mulai) dan **SHA kepala** yang diuji wajib ditulis di Identitas task.
- Isinya: perintah persis + potongan output, tabel angka, tabel mutasi, verdict per gate, nomor PR, temuan, hal yang belum terbukti, dan bukti kebersihan.
- **Temuan baru diberi ID `<ID batch>-F<n>`** (mis. `P0A-01-F1`), sehingga batch yang berjalan paralel tidak bentrok nomor. Yang berupa **bug** dimasukkan ke [`docs/reports/bug_finding.md`](../../reports/bug_finding.md) di PR yang sama, oleh pembuat batch bila ia yang menemukannya.
- Di chat agen cukup menulis ringkasan maksimal 10 baris plus path laporan.
