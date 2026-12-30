# Batch P14-10 — masuk ke Engine API dan kill switch lewat API

| Field | Nilai |
|---|---|
| ID | P14-10 |
| Status | Selesai |
| Task | P1-E4 |
| Risiko | High |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, apps/worker/src/api/, apps/worker/src/main.rs, apps/worker/tests/p14_10_api_auth_killswitch.rs, apps/worker/tests/p0b06_ewmac_strategy.rs, apps/worker/tests/p0b16_strategy_storage.rs, crates/storage/src/api_auth.rs, crates/storage/src/migrations.rs, crates/storage/migrations/0019_api_auth.sql, crates/storage/src/lib.rs, crates/storage/src/integrity_tests.rs, docs/reports/P14-10.md, docs/reports/bug_finding.md, docs/roadmap/STATUS.md |
| Migrasi | ya — `0018_order_execution.sql` (version 18, dari PR #148 yang sudah merged) dan `0019_api_auth.sql` (version 19) |
| Paralel dengan | — |
| Branch | feat/p14-10-api-auth-killswitch |
| Laporan | docs/reports/P14-10.md |

> Irisan P14-02, dibuka lead untuk rilis 12 Jan 2027. Draf sesi `cb` diselesaikan sesi `debug`, lalu di-rebase ke `origin/main` `667ad38` (#148 merged) pada P14-10-REBASE.

Aturan kerja umum: [`README.md`](README.md) Bab 5.

## 1. MVP

- **Peran:** Rust engineer untuk API lokal yang menerima perintah berisiko.
- **Masalah:** API hanya baca-saja tanpa autentikasi; kill switch tidak bisa dioperasikan dari UI.
- **Tujuan terukur:** pemilik bisa login via token perangkat, lalu aktifkan/nonaktifkan kill switch dari browser. Situs lain di browser yang sama tidak bisa.
- **Deliverable:** `auth.rs`, `api_auth.rs`, `server.rs` diperluas, `0019_api_auth.sql`, `p14_10_api_auth_killswitch.rs`.

## 2. Scope yang diubah

- `apps/worker/src/api/auth.rs` (baru): `generate_secret_hex`, `constant_time_eq`, `SessionStore`, `LoginRateLimiter`
- `apps/worker/src/api/server.rs`: guard perintah, login/logout, kill-switch activate/deactivate, header keamanan, `AuditLimiter`
- `apps/worker/src/api/mod.rs`: ekspor `auth`
- `apps/worker/src/main.rs`: subcommand `api-device add/list/revoke`, `serve-api` diperluas dengan batas sesi
- `crates/storage/src/api_auth.rs` (baru): `add_api_device`, `revoke_api_device`, `list_api_devices`, `authenticate_api_device_token`, `hash_api_device_token`, `append_api_command_event`, `open_api_write_store`
- `crates/storage/migrations/0019_api_auth.sql`: tabel `api_device_events` + `api_command_events` append-only
- `crates/storage/src/migrations.rs`, `lib.rs`: daftarkan migration version 19
- `crates/storage/src/integrity_tests.rs`: test upgrade v17/v18→v19 dan daftar 44 tabel append-only
- `apps/worker/tests/p0b06_ewmac_strategy.rs`, `p0b16_strategy_storage.rs`: versi skema di test 17→18→19

## 3. Keputusan teknis

- **Nomor migrasi:** `0018_order_execution.sql` tetap version 18 (dari PR #148); file `0019_api_auth.sql` didaftarkan sebagai version **19**. Nama berkas tetap `0019`.
- **`rand` crate:** ditambahkan untuk `OsRng`. Tidak ada alternatif di workspace yang menyediakan CSPRNG secara eksplisit.
- **Perbandingan waktu-konstan:** `constant_time_eq` di `auth.rs` dan `api_auth.rs` (duplikat disengaja — dua tempat berbeda, tidak saling import lintas crate).
- **Token tidak di-Debug:** `Session` struct punya `fmt::Debug` manual yang tidak mengekspos `session_id` atau `csrf_token`. `SessionAuth` **tidak** di-derive `Debug` (hanya `Clone`) — `Debug` hanya ada di `SessionError` enum yang tidak berisi rahasia.
- **Fallback GET untuk command path:** `GET /v1/kill-switch/activate` dan `GET /v1/kill-switch/deactivate` masing-masing ditambahkan `get(handle_fallback)` agar Axum mengembalikan 404 (bukan 405) untuk GET ke command path. Rute mati `.put/.patch/.trace/.options(handle_method_not_allowed)` dibuang karena `guard_middleware` sudah menjawab 405.
- **Fix k5 test:** assertion `effective_active=false` setelah deactivate account saat global aktif diperbaiki ke `active=false` (account scope) + `effective_active=true` (karena global masih aktif).
- **A1:** `frame-ancestors 'none'` dan `X-Frame-Options: DENY` ditambahkan ke semua respons, termasuk 200 statis.
- **A2:** penolakan `UNKNOWN_DEVICE` dibatasi 30 baris/60 detik per alasan di memori; perangkat dikenal selalu dicatat.

## 4. Test

- `p14_10_api_auth_killswitch.rs`: 22 test; **22/22 PASS** (7.62s)
- Regresi `p14_07_readonly_api.rs`: **23/23 PASS**
- `p2102_order_execution.rs`: **22/22 PASS**
- `aiges-storage`: **145 passed, 0 failed, 1 ignored** (+5 contoh, +1 doctest)
- Mutasi: 3/3 mutasi rebase **KILLED** (8/8 dan 3/3 sebelumnya juga KILLED)
- PoC upgrade DB v18→v19: semua 61 tabel lama identik, `integrity_check=ok`; PoC Chromium `audit_p1410.mjs`: **GAGAL 0**

## 5. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | K1–K8 dan kriteria P14-10-REBASE dipetakan ke test | PASS |
| B — Design | Tidak menyentuh file `agy2`; migrasi version 19 di atas PR #148 | PASS |
| D — Implementation | 22/22 P14-10 + 23/23 P14-07 + 22/22 P21-02 + 145/145 storage lulus | PASS |
| E — System | Clippy -D warnings OK; suite penuh via CI PR #149 | PASS — CI dijalankan saat PR |
| F — Evidence | PoC upgrade dan Chromium GAGAL 0, mutasi KILLED, fmt OK | PASS |
