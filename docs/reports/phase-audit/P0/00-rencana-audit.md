# Audit fase P0 — rencana awal

| Field | Nilai |
|---|---|
| Fase | **P0** (Tahap 0, P0-A s.d. P0-D). P1 dan P2 diaudit terpisah saat fasenya dibuka |
| Baseline | `main` `4d2156ced58e` (PR #73), 23 Des 2026 |
| Dasar | Perintah owner 23 Des 2026 (*Comprehensive Phase Audit, Bug Remediation & Documentation Alignment*) |
| Lead auditor | Sesi Claude (cloud, Linux). Auditor domain dan verifikator PR adalah agen terpisah dengan konteks sendiri |

## 1. Dokumen otoritatif yang diperiksa

`AGENTS.md`, `docs/RULES.md`, `docs/PRD.md` v0.17, `docs/ARCHITECTURE.md` v0.17, `docs/roadmap/ROADMAP.md` v1.18, `STATUS.md`, `AUDIT.md`, `batches/README.md`, `batches/_TEMPLATE.md`, `milestones/`, `docs/reports/`, `bug_finding.md`, dev note 18–19 Des 2026.

Hierarki bila bertentangan: keputusan owner → PRD → ARCHITECTURE (ADR `ACCEPTED`) → RULES → ROADMAP/STATUS → batch. Untuk pertanyaan "apa yang sudah ada", kode dan test di `main` yang menentukan (K-13).

## 2. Inventaris domain (dari repo, bukan dari percakapan)

| Domain | Isi | Status menurut STATUS |
|---|---|---|
| DATA | `crates/data` (Exness, Binance, recorder, pipeline, BEI legacy) | A-06 Selesai; A-07, A-11 Sebagian |
| STORAGE | `crates/storage`, migrasi 0001–0008, segmen tick | T0-15, T0-16 Selesai |
| WORKER | `apps/worker` (daemon, service, WebSocket, CLI, `aiges-audit`), autentikasi Exness | T0-18 Sebagian |
| RESEARCH | `crates/domain`, `crates/research`, `config/` | B-09, B-10 Selesai; B-07 Sebagian |
| RISK | `crates/risk-event`, master rules, profil gap, model biaya | B-04 Selesai |
| SAKSI | `crates/saksi-stats`, `tests/saksi_reference`, `runner.rs`, Evidence Ledger | C-07 Sebagian; C-01..C-06 belum mulai |
| Kontrak dan dokumen | Semua kontrak di Bab 3 | — |

UI (`apps/desktop`) dan eksekusi (`crates/execution`) belum ada kodenya (P1/P2), jadi di luar audit ini.

## 3. Inventaris kontrak

| Kontrak | File |
|---|---|
| Prompt/eksekutor | `batches/README.md`, `batches/_TEMPLATE.md` |
| Audit | `AUDIT.md` |
| Bug finding | `docs/reports/bug_finding.md` |
| Peran dan otoritas | `AGENTS.md`, `RULES.md` Bab 2 dan 9 |
| Gerbang otomatis | `.github/workflows/ci.yml`, `aiges-audit` |

## 4. Bukti yang sudah ada di baseline

- `cargo test --workspace --all-targets --locked` di Linux: **322 lulus, 0 gagal, 1 diabaikan** (test yang butuh database live).
- PoC: 01, 08, 09, 10 Selesai; 02, 05 Sebagian; 03 tidak diperlukan; 04, 06, 07, 11 belum dijalankan.
- PR: tidak ada yang terbuka. #72 dan #73 di-merge 22 Des oleh auditor lain.
- Bug yang diketahui masih Open: `P0A-03-F1` (High), `P0B-02-A2` (High, scope).

## 5. Keterbatasan lingkungan audit

- Linux 2 core tanpa akses jaringan ke Exness/Binance. Data Exness hanya lewat konektor baca-saja.
- Tidak ada terminal MT5, Windows Service, atau shell di PC owner. Bukti Windows hanya dari CI dan laporan agen PC.
- Database live (`%LOCALAPPDATA%\AIGES\p0a`) belum terhubung ke sesi audit.

## 6. Urutan

1. Kontrak → 2. enam domain (paralel, hanya baca) → 3. reproduksi ulang setiap temuan → 4. PR perbaikan, bug berisiko tinggi lebih dulu → 5. verifikasi tiap PR oleh agen terpisah → 6. merge → 7. penyelarasan dokumen → 8. audit ulang → 9. verdict P0.

Pembagian PR: kontrak; satu PR per kelompok bug yang seakar; PoC MT5; dokumen dan verdict. Refactor, strategi baru, dan perubahan requirement tidak termasuk.

**Verdict domain bersifat sementara.** Laporan RISK dan RESEARCH memakai `PASS WITH LIMITATIONS` padahal masih punya temuan High; menurut `AUDIT.md` Bab 8 itu tidak sah. Semua domain dinilai ulang di `99-verdict.md`.
