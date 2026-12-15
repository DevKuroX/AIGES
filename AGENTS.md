# AIGES — Coding Agent Entry Point

**Status:** DOCUMENTATION DRAFT — PENDING REVIEW

File ini adalah titik masuk wajib bagi coding agent yang memulai session baru di proyek AIGES. Tujuannya mengarahkan agent ke sumber yang benar, bukan menyalin seluruh dokumentasi.

## Aturan pertama

- Source of truth produk: [`PRD.md`](PRD.md) v0.5.
- Source of truth teknis: [`ARCHITECTURE.md`](ARCHITECTURE.md) v0.4.
- Aturan kerja: [`RULES.md`](RULES.md).
- Pengenalan proyek: [`README.md`](README.md).
- Dokumen pendukung dan arsip bukan penentu keputusan.
- Merge konteks berarti menaikkan versi dokumen yang sama, bukan membuat dokumen bercabang.
- Persetujuan dokumentasi bukan izin coding. Implementasi hanya atas perintah eksplisit pengguna.

## Instruksi wajib session pertama

1. Baca `AGENTS.md` ini.
2. Baca [`RULES.md`](RULES.md).
3. Pahami [`README.md`](README.md).
4. Baca [`PRD.md`](PRD.md) untuk masalah, scope, requirement, fase, dan acceptance criteria.
5. Baca [`ARCHITECTURE.md`](ARCHITECTURE.md) untuk modul, engine, tech stack, workflow, dan pipeline.
6. Periksa roadmap dan milestone aktif di PRD.
7. Baca dokumentasi pendukung yang relevan dengan task.
8. Periksa kondisi repository aktual sebelum mengambil tindakan.

Jangan menganggap riwayat percakapan atau ringkasan session sebelumnya sebagai sumber kebenaran tunggal. Verifikasi ke dokumen dan repository aktual.

## Indeks dokumentasi

### Project overview

- [`README.md`](README.md) — pengenalan, beginner guide, status, dan navigasi.
- [`RANGKUMAN-GAGASAN-AIGES.md`](RANGKUMAN-GAGASAN-AIGES.md) — rangkuman historis, bukan source of truth.

### Product requirements

- [`PRD.md`](PRD.md) — source of truth produk v0.5.

### Architecture

- [`ARCHITECTURE.md`](ARCHITECTURE.md) — source of truth teknis v0.4.
- [`design.md`](design.md) — kontrak visual UI, tunduk pada PRD dan ARCHITECTURE.

### Development rules

- [`RULES.md`](RULES.md) — governance, bukti, verifikasi, dan praktik terlarang.
- [`AGENTS.md`](AGENTS.md) — entry point dan navigasi agent.

### Roadmap dan milestone

- Roadmap resmi berada di [`PRD.md`](PRD.md), Bab 13.
- [`P0-A-DATA-SOURCE-INVENTORY.md`](P0-A-DATA-SOURCE-INVENTORY.md) — inventarisasi sumber data IDX; P0-A belum PASS.
- [`P0-A-SAMPLE-TEST-RESULTS.md`](P0-A-SAMPLE-TEST-RESULTS.md) — hasil uji sampel A1–A4.

### Referensi dan analisis pendukung

- [`REFERENCE-HARVEST-MATRIX.md`](REFERENCE-HARVEST-MATRIX.md) — inventaris 107 item referensi dengan status Adopt/Adapt/Reject/Defer.
- [`REFERENCE-GAP-ANALYSIS.md`](REFERENCE-GAP-ANALYSIS.md) — gap analysis build-versus-reuse.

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
| Product feature | `PRD.md` + `ARCHITECTURE.md` + `RULES.md` |
| Module implementation | `ARCHITECTURE.md` + requirement terkait di `PRD.md` |
| Data pipeline | Requirement data di `PRD.md` + Bab data/recorder di `ARCHITECTURE.md` + dokumen P0-A terkait |
| Research logic | Requirement research di `PRD.md` + Research Engine di `ARCHITECTURE.md` |
| SAKSI simulator | Kontrak SAKSI di `PRD.md` + SAKSI di `ARCHITECTURE.md` + aturan bukti di `RULES.md` |
| Risk control | Requirement risk/event di `PRD.md` + risk boundaries di `ARCHITECTURE.md` |
| UI/UX | `PRD.md` + `ARCHITECTURE.md` + `design.md` |
| Testing | Acceptance criteria di `PRD.md` + aturan verifikasi di `RULES.md` |
| Refactoring | `ARCHITECTURE.md` + `RULES.md` + audit kode aktual |
| Dokumentasi | `README.md` + `RULES.md` + source of truth yang relevan |

## Protokol awal session

1. Pastikan folder/repository dan branch aktif bila repository Git tersedia.
2. Periksa perubahan lokal yang belum di-commit.
3. Identifikasi milestone aktif dari PRD dan dokumen status terkait.
4. Pahami task, scope, dan acceptance criteria.
5. Baca konteks implementasi aktual, bukan hanya dokumentasi.
6. Periksa apakah ada instruksi atau keputusan terbaru pengguna.
7. Jangan menghapus atau menimpa perubahan lokal milik pengguna.

Repository AIGES saat dokumentasi ini dibuat berisi dokumen dan artefak riset P0-A, bukan aplikasi yang sudah dapat diinstal atau dijalankan. Verifikasi ulang kondisi aktual pada setiap session.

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

Agent wajib mengikuti [`RULES.md`](RULES.md) dan batas otorisasi task. Jika dokumen bertentangan, identifikasi konflik dan laporkan sebelum mengubah kontrak proyek.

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
