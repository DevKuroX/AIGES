# Batch P14-07 — Engine API baca-saja untuk demo

| Field | Nilai |
|---|---|
| ID | P14-07 |
| Status | Selesai |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | B |
| Touches | Cargo.toml, Cargo.lock, apps/worker/, crates/domain/, crates/storage/, docs/reports/P14-07.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p14-07-readonly-api |
| Laporan | docs/reports/P14-07.md |

> Irisan kecil dari P14-02, dibuka 29 Des 2026 untuk demo.

## Tujuan

Satu perintah `aiges-worker serve-api` menyajikan layar Signals dan keputusan strategi dari DB nyata engine, baca-saja, hanya di loopback.

## Requirement

- FR-PLAT-02, NFR-08, ARCHITECTURE 6.1, ADR-028, ADR-029 (dijalankan lead 29 Des 2026)
- Subcommand `serve-api --db <DB> [--port 8787] [--web-dir <dir>]`
- Alamat selalu 127.0.0.1; tidak ada opsi bind lain
- GET /v1/status dan GET /v1/signals?instrument=&limit= (1..500, default 100)
- DB dibuka read-only per permintaan (tidak pernah menulis, tidak mengambil engine.lock)
- Host asing → 403; non-GET/HEAD → 405; traversal → 404
- Header: Content-Security-Policy, X-Content-Type-Options, Cache-Control no-store
- Berhenti bersih pada SIGINT/SIGTERM
- Dependency: axum 0.8 (MIT), fitur minimum

## File boleh diubah

- `Cargo.toml`, `Cargo.lock`
- `crates/domain/src/api.rs` (baru)
- `crates/storage/src/api_read.rs` (baru)
- `crates/storage/src/ewmac.rs` (+2 fungsi baca)
- `crates/storage/src/lib.rs`
- `crates/domain/src/lib.rs`
- `apps/worker/src/api/` (baru)
- `apps/worker/src/lib.rs`
- `apps/worker/src/main.rs`
- `apps/worker/Cargo.toml`
- `apps/worker/tests/p14_07_readonly_api.rs` (baru)
- `docs/roadmap/batches/P14-07-readonly-api.md` (file ini)
- `docs/reports/P14-07.md`
- `docs/reports/bug_finding.md`
- Baris batch di STATUS.md dan ROADMAP.md

## Di luar scope

Order, command, UI (apps/client/web), migrasi, data asli.
ewmac_job.rs, crates/storage/src/ewmac.rs (kecuali +2 fungsi baca), crates/domain/src/ewmac.rs — dipegang P0B-05.

## Kriteria terima

1. /v1/signals: 65 decisions, 16 account decisions, 2 trials (sama dengan signals.sample.json)
2. Hanya loopback: socket hanya di 127.0.0.1; tidak ada argumen pengubah alamat
3. Host asing 403; POST/PUT/DELETE 405; traversal 404 tanpa membocorkan path
4. DB tidak berubah: SHA-256 sama sebelum dan sesudah 100 permintaan
5. DB hilang / port terpakai: exit non-nol dengan pesan jelas
6. Desimal panjang dan null lolos tanpa perubahan
7. PoC konkuren: baca selama run-ewmac menulis; semua respons lengkap

## Mutasi kode (M1–M5)

| Kode | Lokasi | Test yang menangkap |
|---|---|---|
| M1 | Host guard dihapus dari `guard_middleware` | `k2_foreign_host_returns_403` |
| M2 | Method check dihapus dari `guard_middleware` | `k3_non_get_methods_return_405` |
| M3 | Traversal check dihapus dari `handle_static` | `k3_traversal_returns_404` |
| M4 | `open_existing_read_only` diganti `open` | `k4_db_sha256_unchanged_after_100_requests` |
| M5 | Decimal di-parse lewat f64 (hilang presisi) | `k6_decimal_survives_json_roundtrip` |

## Dependency baru

| Crate | Versi | Lisensi | Alasan |
|---|---|---|---|
| axum | 0.8 | MIT | HTTP routing minimal; default-features=false |
