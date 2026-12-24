# AIGES — Coding Agent Entry Point

**Status:** Baseline dokumen v2 terkunci 20 Des 2026 (PRD v0.15 · ARCHITECTURE v0.15 · ROADMAP v1.12; commit `9adee2e`). Tag git `docs-baseline-v1` dan `docs-baseline-v2` terpasang di `origin`. Baseline v1 (PRD v0.13 · ARCHITECTURE v0.13 · ROADMAP v1.10, commit `f9a14a4`) tetap rujukan historis (`docs/RULES.md` Bab 9.4)

File ini adalah titik masuk wajib bagi coding agent. Isinya navigasi, bukan salinan dokumentasi.

## Aturan pertama

- Source of truth produk: [`docs/PRD.md`](docs/PRD.md) (versi berlaku di header dokumen).
- Source of truth teknis: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) (versi berlaku di header dokumen). Hanya ADR berstatus `ACCEPTED` yang mengikat; ADR `PROPOSED` belum boleh menjadi dasar implementasi tanpa keputusan owner.
- Aturan kerja: [`docs/RULES.md`](docs/RULES.md).
- Posisi proyek, urutan kerja, dan traceability: [`docs/roadmap/ROADMAP.md`](docs/roadmap/ROADMAP.md).
- **Kondisi aktual setiap task:** [`docs/roadmap/STATUS.md`](docs/roadmap/STATUS.md). **Unit kerja:** batch di [`docs/roadmap/batches/`](docs/roadmap/batches/README.md); kalau diminta mengerjakan sebuah batch, ikuti file batch itu dan README-nya. Laporan ke [`docs/reports/`](docs/reports/README.md).
- Dokumen pendukung, dev note, dan arsip bukan penentu keputusan.
- Persetujuan dokumentasi bukan izin coding. Implementasi hanya atas perintah eksplisit owner.
- Dokumen terkunci sebagai baseline dokumen v2 ([`docs/RULES.md`](docs/RULES.md) Bab 9). Jangan mengubah isinya tanpa keputusan owner.
- **Kondisi aktual = kode dan test di `main`** (keputusan owner K-13, 22 Des 2026). Dokumen adalah referensi: PRD/ARCHITECTURE menyatakan perilaku yang dituju, bukan bukti bahwa sesuatu sudah ada. Kalau kode dan dokumen berbeda, catat selisihnya sebagai temuan dan laporkan; jangan mengasumsikan salah satunya benar. Slice IDX lama dari sebelum Tahap 0 hanya test regresi, bukan acuan desain.
- **Keputusan owner adalah otoritas arah dan aturan repo.** Periksa konflik atau duplikasi, lalu selaraskan secara sederhana; jangan menambah gerbang baru tanpa izin owner.
- **Pekerjaan UI wajib memakai dua skill di repo: `impeccable` dan `antislop`** (keputusan owner K-19). **Tampilan disalin dari prototipe di [`docs/ui/reference/`](docs/ui/reference/README.md), tidak dikarang** (K-20). Baca [`.agent/skills/README.md`](.agent/skills/README.md) sebelum menyentuh tampilan, teks UI, atau prototipe. PR UI tanpa bukti pemakaiannya dikembalikan.
- AIGES adalah perangkat lunak proprietary (`LICENSE`). Data mentah atau berlisensi dari provider tidak di-commit.

## Instruksi session pertama

1. Baca file ini dan [`docs/RULES.md`](docs/RULES.md).
2. Baca [`docs/PRD.md`](docs/PRD.md): masalah, scope, requirement, fase, kriteria penerimaan, keputusan terbuka.
3. Baca [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): modul, kontrak teknis, runtime, ADR.
4. Baca [`docs/roadmap/ROADMAP.md`](docs/roadmap/ROADMAP.md) dan milestone yang relevan.
5. Baca dev note terbaru di [`docs/dev-notes/`](docs/dev-notes/) untuk kondisi kode.
6. Periksa kondisi repository aktual sebelum bertindak.

Jangan menganggap ringkasan percakapan sebagai sumber kebenaran. Verifikasi ke dokumen dan kode.

## Porsi dokumen

| Dokumen | Berisi |
|---|---|
| [`README.md`](README.md) | Pengenalan dan cara build |
| [`docs/PRD.md`](docs/PRD.md) | Apa dan kenapa: requirement, fase, acceptance, keputusan owner |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Bagaimana: modul, kontrak teknis, runtime, ADR |
| [`docs/roadmap/ROADMAP.md`](docs/roadmap/ROADMAP.md) | Backlog berprioritas, PoC wajib, posisi proyek, traceability |
| [`docs/roadmap/STATUS.md`](docs/roadmap/STATUS.md) | Tracker: status, batch, bukti, dan alasan setiap task |
| [`docs/roadmap/batches/`](docs/roadmap/batches/README.md) | Unit kerja (1 batch = 1 PR) dan aturan pembagiannya |
| [`docs/reports/`](docs/reports/README.md) | Laporan setiap batch (ter-commit) |
| [`docs/roadmap/AUDIT.md`](docs/roadmap/AUDIT.md) | Protokol audit setiap PR batch dan audit fase (siapa, checklist, mutasi, UI, kapan merge, verdict) |
| [`docs/roadmap/milestones/`](docs/roadmap/milestones/) | Per fase: tujuan, MVP, task, boleh/tidak boleh, deliverable, PoC, validasi, gerbang |
| [`docs/ui/reference/`](docs/ui/reference/README.md) | Prototipe UI yang jalan: source of truth tampilan |
| [`docs/design.md`](docs/design.md) | Peta panel UI ke requirement dan aturan tampilan (semua platform) |
| [`docs/PRODUCT.md`](docs/PRODUCT.md) | Konteks produk untuk skill UI (ringkasan PRD) |
| [`docs/RULES.md`](docs/RULES.md) | Aturan kerja dan governance |
| [`docs/dev-notes/`](docs/dev-notes/) | Audit kode dan catatan teknis kerja |
| [`docs/research/`](docs/research/) | Riset dan inventaris historis; dapat memakai penomoran PRD lama (peta di PRD Lampiran A) |
| `docs/archive/` | Versi lama; jangan dikutip sebagai keputusan berlaku |

Dokumen turunan merujuk ID PRD dan tidak menyalin isi requirement.

## Navigasi berdasarkan jenis task

| Jenis task | Rujukan |
|---|---|
| Fitur produk | PRD Bab 7–8 + ARCHITECTURE bab terkait + milestone terkait |
| Implementasi modul | ARCHITECTURE Bab 4 (kepemilikan) + requirement PRD + ROADMAP Bab 4 (backlog) dan Bab 7 (pemilik dan milestone) |
| Data pipeline | PRD Bab 8.2, 10 + ARCHITECTURE Bab 7–8 + [`P0-A_DATA_FOUNDATION.md`](docs/roadmap/milestones/P0-A_DATA_FOUNDATION.md) |
| Research / strategi | PRD Bab 7.5–7.6, 8.3 + ARCHITECTURE Bab 9 + [`P0-B_RESEARCH_BASELINE.md`](docs/roadmap/milestones/P0-B_RESEARCH_BASELINE.md) |
| Risk / Event | PRD Bab 8.4–8.5 + ARCHITECTURE Bab 10 |
| SAKSI | PRD Bab 8.6, 8.6.1 + ARCHITECTURE Bab 11 + [`P0-C_SAKSI_SIMULATOR.md`](docs/roadmap/milestones/P0-C_SAKSI_SIMULATOR.md) |
| Evaluasi statistik | PRD Bab 12.4–12.5 + [`P0-D_STATISTICAL_EVALUATION.md`](docs/roadmap/milestones/P0-D_STATISTICAL_EVALUATION.md) |
| Engine runtime / API / client | PRD Bab 7.11, 8.9 + ARCHITECTURE Bab 5–6 |
| Adapter provider / eksekusi | PRD Bab 8.7, 11 + ARCHITECTURE Bab 12 + [`P2_EXECUTION.md`](docs/roadmap/milestones/P2_EXECUTION.md) |
| UI/UX | PRD Bab 7.9–7.10 + ARCHITECTURE Bab 6.2 + [`docs/ui/reference/`](docs/ui/reference/README.md) + `docs/design.md` + `docs/PRODUCT.md` + **wajib** skill `impeccable` dan `antislop` di [`.agent/skills/`](.agent/skills/README.md) (K-19) |
| Testing | Acceptance di PRD + milestone terkait + RULES Bab 4 |
| Refactoring | ARCHITECTURE + dev note audit + RULES |
| Dokumentasi | RULES Bab 2 (porsi dokumen) + dokumen sumber yang relevan |

## Build dan test

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
```

Test yang membutuhkan data provider lokal melewati dirinya sendiri bila datanya tidak ada; laporkan test seperti itu sebagai *skipped*, bukan lulus.

## Protokol awal session

1. Pastikan branch aktif dan periksa perubahan lokal yang belum di-commit.
2. Identifikasi milestone aktif dari ROADMAP.
3. Pahami task, scope, dan acceptance criteria.
4. Baca kode yang terkait, bukan hanya dokumentasi.
5. Jangan menghapus atau menimpa perubahan lokal owner.

## Batas eksekusi

File ini bukan otorisasi untuk: mengubah scope, refactor besar, mengubah arsitektur atau kontrak data, menambah dependency besar, migrasi destruktif, mengimplementasikan fitur di luar fase, mengubah keputusan yang sudah dikunci, mengubah PRD atau ARCHITECTURE, atau mulai coding — tanpa perintah eksplisit owner.

## Aturan yang tidak boleh dilanggar

Daftar lengkap ada di [`docs/RULES.md`](docs/RULES.md) Bab 5. Ringkasnya:

- Research Signal bukan perintah eksekusi; ABSTAIN adalah hasil sah.
- Technical PASS, Simulation Assumption Validity, dan Statistical PASS adalah gerbang berbeda; simulasi bukan bukti edge pasar nyata.
- Tidak ada look-ahead, survivorship, data leakage, atau multiple-testing bias.
- Tidak ada jalur order yang melewati Event Gate, Risk Engine, dan token otorisasi. Untuk order manual pengguna, pelanggaran batas menjadi peringatan, sedangkan kill switch tetap menolak (`FR-BOT-29`); untuk bot semuanya mengikat.
- Tidak ada data yang dikarang; ketiadaan data dinyatakan eksplisit.
- Secret tidak disimpan sebagai teks biasa.

## Laporan penyelesaian

Setiap task dilaporkan dengan: apa yang diperiksa, apa yang diubah, file terdampak, pemeriksaan/test yang dijalankan, hasil aktual, hal yang belum diverifikasi, risiko/keterbatasan, dan status akhir yang dapat dibuktikan. Jangan menyatakan `PASS`, `COMPLETE`, `FIXED`, atau `VERIFIED` tanpa bukti.
