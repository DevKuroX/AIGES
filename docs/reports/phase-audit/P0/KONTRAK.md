# Audit fase P0 — Kontrak dan tata kelola

Baseline `4d2156c`. Diperiksa: `AGENTS.md`, `RULES.md`, `AUDIT.md`, `batches/README.md`, `_TEMPLATE.md`, `bug_finding.md`, `STATUS.md`, `ROADMAP.md`, CI, dan `aiges-audit`.

## 1. Temuan

| ID | Severity | Temuan | Bukti di baseline | Tindakan |
|---|---|---|---|---|
| AUD-P0-KONTRAK-01 | High | Auditor yang memperbaiki kode produksi jadi pembuat sekaligus penyetuju. Fix auditor di PR #70 tidak pernah diverifikasi pihak lain, dan audit RISK menemukan satu fix-nya baru setengah (`AUD-P0-RISK-02`) | `AUDIT.md` Bab 5 baris "Temuan kecil" | `AUDIT.md` Bab 1: fix auditor di batch Critical/High wajib diverifikasi agen lain |
| AUD-P0-KONTRAK-02 | High | Aturan "bug tercatat dan laporan audit ada sebelum merge" tidak dicek apa pun. Empat batch `Selesai` (P0A-01, P0A-02, P0B-01, P0B-02) tidak punya file audit | `docs/reports/` di baseline; `roadmap.rs` hanya mengecek file laporan pembuat | Dicek CI lewat `aiges-audit` (PR gate); empat batch lama jadi pengecualian eksplisit |
| AUD-P0-KONTRAK-03 | Medium | Registry bug tidak punya kategori, prioritas, akar masalah, atau status selain Fixed/Open; tidak ada tempat untuk dugaan dan keterbatasan | `bug_finding.md` | Skema dan siklus hidup baru; entri lama dipertahankan dengan tabel padanan |
| AUD-P0-KONTRAK-04 | Medium | Tidak ada protokol audit fase; hanya audit per batch | `AUDIT.md` | `AUDIT.md` Bab 7 dan 8 |
| AUD-P0-KONTRAK-05 | Medium | SHA yang di-merge tidak wajib dicocokkan dengan SHA yang diaudit dan diuji CI | `AUDIT.md` Bab 5–6 | Langkah wajib sebelum merge |
| AUD-P0-KONTRAK-06 | Medium | Batch risiko Low melewati butir 6 (secret, data karangan, jalur order) | `AUDIT.md` Bab 1 | Butir 6 selalu wajib |
| AUD-P0-KONTRAK-07 | Low | Siapa yang boleh merge bertentangan: ROADMAP 3.3 "review owner", README batch "agen tidak pernah merge", AUDIT "auditor langsung merge" | Tiga file itu | Dibedakan: pembuat tidak pernah merge; auditor yang bukan pembuat boleh |
| AUD-P0-KONTRAK-08 | Low | Daftar status task di ROADMAP 3.3 kurang `Sebagian` dan `Tidak diperlukan` | ROADMAP 3.3 butir 6 | Disamakan dengan STATUS |
| AUD-P0-KONTRAK-09 | Low | RULES 9.3 butir 2 ("dokumen yang berlaku") bertentangan dengan K-13 bila dibaca sendiri | `RULES.md` 9.3 | Dibatasi ke sisa kode IDX lama |
| AUD-P0-KONTRAK-10 | Low | Versi dokumen acuan basi (PRD v0.15/v0.16 padahal v0.17) dan ROADMAP Bab 1 masih menyebut 162 test dan P0-A belum mulai | RULES, ROADMAP, ARCHITECTURE | Rujukan versi diperbarui; ROADMAP Bab 1 diperbarui di PR penutup |
| AUD-P0-KONTRAK-11 | Low | Laporan pembuat tidak wajib mencantumkan SHA dasar/kepala atau batas pembuktian test | `_TEMPLATE.md` | Ditambahkan |

Kelemahan alat gerbang (`aiges-audit`) ada di `WORKER.md` nomor 14, 15, 16, dan 22.

## 2. Yang sudah benar

Aturan verdict (NOT RUN tidak boleh jadi PASS), uji mutasi untuk Critical, larangan data karangan, pemisahan PASS teknis dan statistik, serta larangan jalur order tanpa gerbang konsisten di semua dokumen. PR #72 dan #73 memakai verdict FAIL dan status Sebagian secara jujur.

## 3. Yang tidak dibuktikan

Kontrak hanya membatasi agen yang mematuhinya. CI bisa mengecek adanya file, status, dan format, tetapi tidak bisa mengecek apakah auditor benar-benar independen.

## 4. Verdict

**PASS WITH LIMITATIONS** setelah PR kontrak dan PR gate merge. Di baseline: **FAIL** (nomor 01 dan 02).
