# AIGES — Coding Agent Entry Point

**Status:** ACTIVE — BASELINE DOCUMENTATION (P0-A RUST CORE IMPLEMENTATION IN PROGRESS)

File ini adalah titik masuk wajib bagi coding agent yang memulai session baru di proyek AIGES. Tujuannya mengarahkan agent ke sumber yang benar, bukan menyalin seluruh dokumentasi.

## Aturan pertama

- Source of truth produk: [`PRD.md`](docs/PRD.md) v0.5.
- Source of truth teknis: [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) v0.4.
- Aturan kerja: [`RULES.md`](docs/RULES.md).
- Pengenalan proyek: [`README.md`](README.md).
- Dokumen pendukung dan arsip bukan penentu keputusan.
- Merge konteks berarti menaikkan versi dokumen yang sama, bukan membuat dokumen bercabang.
- Persetujuan dokumentasi bukan izin coding. Implementasi hanya atas perintah eksplisit pengguna.

## Instruksi wajib session pertama

1. Baca `AGENTS.md` ini.
2. Baca [`RULES.md`](docs/RULES.md).
3. Pahami [`README.md`](README.md).
4. Baca [`PRD.md`](docs/PRD.md) untuk masalah, scope, requirement, fase, dan acceptance criteria.
5. Baca [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) untuk modul, engine, tech stack, workflow, dan pipeline.
6. Periksa roadmap dan milestone aktif di PRD.
7. Baca dokumentasi pendukung yang relevan dengan task.
8. Periksa kondisi repository aktual sebelum mengambil tindakan.

Jangan menganggap riwayat percakapan atau ringkasan session sebelumnya sebagai sumber kebenaran tunggal. Verifikasi ke dokumen dan repository aktual.

## Indeks dokumentasi

### Project overview

- [`README.md`](README.md) — pengenalan, beginner guide, status, dan navigasi.
- [`RANGKUMAN-GAGASAN-AIGES.md`](docs/research/RANGKUMAN-GAGASAN-AIGES.md) — rangkuman historis, bukan source of truth.

### Product requirements

- [`PRD.md`](docs/PRD.md) — source of truth produk v0.5.

### Architecture

- [`ARCHITECTURE.md`](docs/ARCHITECTURE.md) — source of truth teknis v0.4.
- [`design.md`](docs/design.md) — kontrak visual UI, tunduk pada PRD dan ARCHITECTURE.

### Development rules

- [`RULES.md`](docs/RULES.md) — governance, bukti, verifikasi, dan praktik terlarang.
- [`AGENTS.md`](AGENTS.md) — entry point dan navigasi agent.

### Roadmap dan milestone

- Ketentuan gerbang fase resmi berada di [`PRD.md`](docs/PRD.md), Bab 13.
- [`ROADMAP.md`](docs/roadmap/ROADMAP.md) — master roadmap operasional (`BASELINE v1.0`), dependensi antarphase, dan posisi aktual proyek.
- Panduan milestone per phase di `docs/roadmap/milestones/`:
  - [`P0-A_DATA_FOUNDATION.md`](docs/roadmap/milestones/P0-A_DATA_FOUNDATION.md)
  - [`P0-B_RESEARCH_BASELINE.md`](docs/roadmap/milestones/P0-B_RESEARCH_BASELINE.md)
  - [`P0-C_SAKSI_SIMULATOR.md`](docs/roadmap/milestones/P0-C_SAKSI_SIMULATOR.md)
  - [`P0-D_STATISTICAL_EVALUATION.md`](docs/roadmap/milestones/P0-D_STATISTICAL_EVALUATION.md)
  - [`P1_EXPANSION.md`](docs/roadmap/milestones/P1_EXPANSION.md)
  - [`P2_EXECUTION.md`](docs/roadmap/milestones/P2_EXECUTION.md)
- [`P0-A-DATA-SOURCE-INVENTORY.md`](docs/research/P0-A-DATA-SOURCE-INVENTORY.md) — inventarisasi sumber data IDX; P0-A belum PASS.
- [`P0-A-SAMPLE-TEST-RESULTS.md`](docs/research/P0-A-SAMPLE-TEST-RESULTS.md) — hasil empiris 8 sampel resmi live BEI + uji publik Yahoo A2 (`SAMPLE INSPECTION COMPLETE — P0-A OPEN`).

### Referensi dan analisis pendukung

- [`REFERENCE-HARVEST-MATRIX.md`](docs/research/REFERENCE-HARVEST-MATRIX.md) — inventaris 107 item referensi dengan status Adopt/Adapt/Reject/Defer.
- [`REFERENCE-GAP-ANALYSIS.md`](docs/research/REFERENCE-GAP-ANALYSIS.md) — gap analysis build-versus-reuse.

### Belum dibuat

- Dokumentasi modul terpisah: **NOT YET CREATED**.
- Data contract terpisah: **NOT YET CREATED**.
- Testing guide terpisah: **NOT YET CREATED**.
- Architecture Decision Records terpisah: **NOT YET CREATED**.
- Active task board terpisah: **NOT YET CREATED**.

Jangan mencantumkan file yang belum ada seolah-olah tersedia. Jangan membuat dokumentasi tambahan di luar otorisasi task.

## Navigasi berdasarkan jenis task

| Jenis task | Referensi wajib |
|---|---|
| Product feature | `docs/PRD.md` + `docs/ARCHITECTURE.md` + `docs/RULES.md` + milestone terkait di `docs/roadmap/milestones/` |
| Module implementation | `docs/ARCHITECTURE.md` + requirement terkait di `docs/PRD.md` + milestone terkait di `docs/roadmap/milestones/` |
| Data pipeline | Requirement data di `docs/PRD.md` + Bab data/recorder di `docs/ARCHITECTURE.md` + [`P0-A_DATA_FOUNDATION.md`](docs/roadmap/milestones/P0-A_DATA_FOUNDATION.md) + dokumen P0-A terkait |
| Research logic | Requirement research di `docs/PRD.md` + Research Engine di `docs/ARCHITECTURE.md` + [`P0-B_RESEARCH_BASELINE.md`](docs/roadmap/milestones/P0-B_RESEARCH_BASELINE.md) |
| SAKSI simulator | Kontrak SAKSI di `docs/PRD.md` + SAKSI di `docs/ARCHITECTURE.md` + [`P0-C_SAKSI_SIMULATOR.md`](docs/roadmap/milestones/P0-C_SAKSI_SIMULATOR.md) + aturan bukti di `docs/RULES.md` |
| Statistical eval | `docs/PRD.md` Bab 11.2–11.3 + [`P0-D_STATISTICAL_EVALUATION.md`](docs/roadmap/milestones/P0-D_STATISTICAL_EVALUATION.md) + `docs/RULES.md` |
| Risk control | Requirement risk/event di `docs/PRD.md` + risk boundaries di `docs/ARCHITECTURE.md` |
| UI/UX | `docs/PRD.md` + `docs/ARCHITECTURE.md` + `docs/design.md` |
| Testing | Acceptance criteria di `docs/PRD.md` + milestone terkait + aturan verifikasi di `docs/RULES.md` |
| Refactoring | `docs/ARCHITECTURE.md` + `docs/RULES.md` + audit kode aktual |
| Dokumentasi | `README.md` + `docs/RULES.md` + `docs/roadmap/ROADMAP.md` + source of truth yang relevan |

## Protokol awal session

1. Pastikan folder/repository dan branch aktif bila repository Git tersedia.
2. Periksa perubahan lokal yang belum di-commit.
3. Identifikasi milestone aktif dari PRD dan dokumen status terkait.
4. Pahami task, scope, dan acceptance criteria.
5. Baca konteks implementasi aktual, bukan hanya dokumentasi.
6. Periksa apakah ada instruksi atau keputusan terbaru pengguna.
7. Jangan menghapus atau menimpa perubahan lokal milik pengguna.

Repository AIGES berisi dokumentasi, roadmap/milestone, kode, dan artefak riset. `.gitignore` hanya mengecualikan credential/file sensitif serta output generated, cache, log, dan file sementara; data proyek, artefak riset, fixture, ekspor, rekaman, dan database sampel yang penting untuk kelangsungan kerja antar-agent tidak diblokir secara umum. Verifikasi ulang kondisi aktual pada setiap session.

## Batas eksekusi

`AGENTS.md` bukan otorisasi otomatis untuk:

- mengubah scope;
- melakukan refactor besar;
- mengubah arsitektur;
- mengubah schema atau data contract;
- menambahkan dependency besar;
- menjalankan migrasi destruktif;
- mengimplementasikan fitur yang belum masuk fase;
- mengubah keputusan yang telah dikunci;
- mengubah PRD atau ARCHITECTURE tanpa perintah eksplisit;
- mulai coding tanpa perintah eksplisit pengguna.

Agent wajib mengikuti [`RULES.md`](docs/RULES.md) dan batas otorisasi task. Jika dokumen bertentangan, identifikasi konflik dan laporkan sebelum mengubah kontrak proyek.

## Aturan khusus yang tidak boleh dilanggar

- Research Signal bukan perintah eksekusi.
- ABSTAIN adalah hasil yang valid.
- Technical PASS, Simulation Assumption Validity, dan Statistical PASS adalah gerbang berbeda.
- Hasil simulasi bukan bukti otomatis edge di pasar nyata.
- Hindari look-ahead, survivorship, data leakage, dan multiple-testing bias.
- Data rekonstruksi tidak boleh diklaim point-in-time tanpa bukti.
- Risk control tidak boleh dilewati modul atau worker lain.
- P0/P1/P2 mengikuti PRD; crypto dan execution tidak masuk P0.
- Berita P0 hanya metadata konteks; Top Mover bukan pemicu entry.
- Provider tidak diasumsikan setara.
- Secret tidak disimpan sebagai teks biasa.

## Laporan penyelesaian

Setiap task dilaporkan dengan:

- apa yang diperiksa;
- apa yang diubah;
- file yang terdampak;
- pengujian atau pemeriksaan yang dijalankan;
- hasil aktual;
- hal yang belum diverifikasi;
- risiko atau keterbatasan;
- status akhir yang dapat dibuktikan.

Jangan menyatakan `PASS`, `COMPLETE`, `FIXED`, atau `VERIFIED` tanpa bukti yang sesuai.
