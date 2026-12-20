<!-- Dipindahkan dari agent-reports/ (tidak ter-commit) ke repo pada 20 Des 2026. Nomor akun di-mask; isi lain tidak diubah. -->

# Task Report — Bagian 2: A-11 Price Recorder (Forex) + Live Action Akhir Pekan

**Tanggal (UTC):** 2026-12-20T08:01Z  
**Branch:** `feat/a11-price-recorder` (commit `06ef778`, ditumpuk di atas PR #53 `research/poc-10-tick-storage` `78571de`)  
**PR:** [#54 — feat(a11): Price Recorder forex (.atks + WS ticks + live action akhir pekan)](https://github.com/DevKuroX/AIGES/pull/54) (`OPEN`, tidak di-merge)

---

## 1. Ringkasan Eksekutif

- Implementasi **A-11 Price Recorder** (forex, 7 major via A-06; deviasi dependensi keputusan owner 2.1) selesai dibangun menggunakan format terpilih PoC-10 (`.atks` delta+zigzag varint+zlib + indeks SQLite, `TO-07`), migrasi `0005_tick_recorder.sql`, inti sinkron `crates/data/src/recorder.rs` (ADR-030), klien WS ticks-only `exness-ws-protocol` (`apps/worker/src/exness_ws.rs`), dan runner headless `record-ticks`.
- **Perbaikan F-32** (amplop luar `{"limits": {"rest": ..., "ws": ...}}` pada `GET /limits` Exness yang ditemukan di Bagian 0.1) ikut diterapkan di `crates/data/src/providers/exness/rate_limiter.rs` dengan unit test regresi.
- **Live action akhir pekan (Tambahan Bagian 2)** di akun Demo `***8261` lulus: `BTCUSD` (66 tick) & `ETHUSD` (39 tick) berlabel `test_only_mechanics` terekam; 7 major forex tercatat `CLOSED` (21 event) dengan **0 tick pengisi**; 2× simulasi putus koneksi + reconnect berhasil; kapasitas+1 (`XAUUSD`/`EURGBP`) ditolak & dicatat; uji crash (`Stop-Process -Force` + segmen terpotong 182→172 byte) mendeteksi 100% segmen terpotong saat restart dan perekaman lanjut bersih.
- **Status A-11 di ROADMAP:** **`Sebagian`** (bukan Selesai), karena live action forex 7 major ≥60 menit saat pasar buka (`OPEN`, Minggu ≥22:05 UTC) berstatus **`NOT RUN`**.

---

## 2. Konteks & Ruang Lingkup

- **Requirement:** `FR-DATA-02`, `FR-DATA-10`, `FR-DATA-11`, `FR-PLAT-01`, `NFR-07`, `SAKSI-C13`, ADR-030, ADR-035, ADR-037, `TO-07`.
- **Keputusan owner 2.1:** A-11 dimulai untuk kelas forex (7 major via A-06); kelas lain (A-07/A-08) menyusul — deviasi dependensi dicatat di `docs/roadmap/ROADMAP.md`.
- **Non-goals yang dipatuhi:** tidak ada endpoint order; tier `Universe` (bar 1m) belum diimplementasikan dan ditolak fail-closed agar tidak pernah merekam tick penuh seluruh universe; migrasi `0001`–`0004` tidak diubah.

---

## 3. Perubahan & File Terdampak

`git diff --stat research/poc-10-tick-storage..HEAD` (17 file, +2103 / -11 baris):

| File | Ringkasan Perubahan |
|---|---|
| `Cargo.toml`, `Cargo.lock` | Tambah dependency workspace `flate2 = "1"`, `tokio-tungstenite = "0.26"`, `futures-util = "0.3"` |
| `crates/storage/Cargo.toml` | Tambah `flate2` untuk kompresi `.atks` |
| `crates/storage/migrations/0005_tick_recorder.sql` | Tabel `tick_segments`, `tick_ledger_refs` (+ trigger `BEFORE DELETE`), `tick_gap_events`, `tick_watchlist_rejections` |
| `crates/storage/src/migrations.rs`, `crates/storage/src/lib.rs` | Daftarkan migrasi `0005` + perbarui test versi migrasi `1..=5` |
| `crates/storage/src/tick_segments.rs` | Writer/verifier `.atks`, `scan_and_verify_tick_segments_on_startup`, guard retensi ledger, catat gap & penolakan kapasitas |
| `crates/data/src/recorder.rs`, `crates/data/src/lib.rs` | Inti sinkron: `RecordingTier`, `WatchlistRegistry`, `classify_instrument` berbasis `category`, `forex_session_state`, `classify_feed_interruption` (`CLOSED` vs `GAP`/`PROVIDER_UNAVAILABLE`), `PreSignalTickBuffer` + `freeze_window` (`SAKSI-C13`) |
| `crates/data/src/providers/exness/rate_limiter.rs` | Fix F-32 (`limits.rest` unwrap), `extract_ws_strike_threshold`, + unit test `wrapped_limits_envelope_f32_parses_rest_and_ws_strikes` |
| `apps/worker/Cargo.toml` | Tambah `tokio-tungstenite` (`rustls-tls-webpki-roots`) & `futures-util` di lapisan I/O |
| `apps/worker/src/exness_ws.rs` | Klien WS read-only **ticks-only** (`exness-ws-protocol`), tanpa endpoint order |
| `apps/worker/src/recorder_runner.rs`, `lib.rs`, `main.rs` | Subcommand headless `record-ticks`, `InstanceLock`, OS credentials + demo guard, verifikasi `trade_mode` crypto, disconnect/reconnect, ringkasan JSON |
| `research/p0-a/price-recorder-live/summary.json` | Ringkasan angka live action akhir pekan (tanpa tick mentah) |
| `docs/roadmap/ROADMAP.md` | Status `A-11` (`Sebagian` + deviasi 2.1), `PoC-01` & `PoC-08` (angka `.atks`), traceability `FR-DATA-10`/`11` |

---

## 4. Bukti Build, Test, Clippy, Rustfmt, dan CI

| Pemeriksaan | Perintah | Hasil Aktual |
|---|---|---|
| Test workspace (tanpa sampel BEI) | `cargo test --workspace --locked` | **189 passed, 0 failed** (188 dijalankan + 1 E2E BEI self-skip; sebelum A-11: 181 passed → `+8` test baru) |
| Test regresi Gate E (dengan sampel BEI) | `$env:AIGES_BEI_SAMPLES_DIR='data/bei-samples'; cargo test -p aiges-worker --test p0a_vertical_slice --test t0_17_synthetic_fixture --test a06_exness_backfill --test t0_16_engine_host --test t0_18_service --locked` | **15 passed, 0 failed** (termasuk `end_to_end_live_bei_samples_sqlite_roundtrip_and_reproducibility` 43,92s & `t0_17_synthetic_fixture` 0,23s) |
| Rustfmt | `cargo fmt --all -- --check` | Exit 0 (`FMT_RC=0`) |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | Exit 0, 0 warning |
| Build release | `cargo build --release -p aiges-worker --locked` | Exit 0 (2m 47s) |
| CI PR #54 (GitHub Actions) | `gh pr checks 54` | `Rust (ubuntu-latest)` **pass (54s)**, `Rust (windows-latest)` **pass (2m19s)**, `SAKSI Python reference suite` **pass (13s)** |
| CI PR #53 (base PoC-10) | `gh pr checks 53` | `Rust (ubuntu-latest)` **pass (33s)**, `Rust (windows-latest)` **pass (1m44s)**, `SAKSI Python reference suite` **pass (14s)** |

---

## 5. Bukti Live Action Akhir Pekan (Tambahan Bagian 2)

### 5.1 Run Utama (90 detik, 7 Major Forex + Crypto CFD + Uji Kapasitas + 2× Disconnect)
Perintah:
```powershell
.\target\release\aiges-worker.exe record-ticks --data-dir "$env:LOCALAPPDATA\AIGES\p0a\recorder-weekend" --active EURUSD --active GBPUSD --active USDJPY --active AUDUSD --active USDCAD --active USDCHF --active NZDUSD --discovery BTCUSD --discovery ETHUSD --discovery XAUUSD --discovery EURGBP --max-active 7 --max-discovery 2 --duration-sec 90 --simulate-disconnects 2
```

Hasil aktual (`2026-12-20T07:48:07Z` s.d. `07:49:37Z`, akun demo `***8261`, subprotocol `exness-ws-protocol`, `ws_strike_threshold=10`):

| Instrumen | Tier | Label Data | Digits | Ticks Terekam | Laju (med / p95 / maks per dtk) | Status Sesi / Event |
|---|---|---|---|---:|---|---|
| `BTCUSD` | `discovery_calibration` | `test_only_mechanics` | 2 | **66** | 1,0 / 2,0 / 2 | Aktif; 2× `PROVIDER_UNAVAILABLE` saat disconnect |
| `ETHUSD` | `discovery_calibration` | `test_only_mechanics` | 2 | **39** | 1,0 / 2,0 / 2 | Aktif; 2× `PROVIDER_UNAVAILABLE` saat disconnect |
| `EURUSD`, `GBPUSD`, `USDJPY`, `AUDUSD`, `USDCAD`, `USDCHF`, `NZDUSD` | `active` | `live_forex_major` | 5 (3 utk USDJPY) | **0** (tiap pair) | 0 / 0 / 0 | **`CLOSED`** (21 event total; **0 `GAP`**, **0 tick pengisi**) |
| `XAUUSD`, `EURGBP` | `discovery_calibration` | — | — | Ditolak | — | **Ditolak kapasitas (`max 2`)** & dicatat di `tick_watchlist_rejections` |

- `disconnects_total`: `2`, `reconnects_succeeded`: `2`, `frames_flushed_total`: `77`.
- `gap_events_recorded`: `4` (2 crypto × 2 disconnect); `closed_events_recorded`: `21` (7 forex × [1 startup + 2 disconnect]).

### 5.2 Uji Crash (`Stop-Process -Force`) + Deteksi Segmen Terpotong
- Proses recorder di-kill paksa (`KILLED_PID=6568`) di `%LOCALAPPDATA%\AIGES\p0a\recorder-weekend-crash`.
- Segmen `BTCUSD-2026-W51.atks` dipotong `182` → `172` byte untuk mensimulasikan torn write akhir frame.
- Restart `record-ticks --duration-sec 15`:
  - `startup_scan`: `segments_scanned: 2`, `intact_segments: 1`, `truncated_or_corrupt_segments: ["BTCUSD-2026-W51"]`, `total_verified_frames: 3`, `total_verified_ticks: 3`.
  - Perekaman lanjut bersih setelah restart: `frames_flushed_total: 13`, `BTCUSD: 12 tick`, `ETHUSD: 6 tick`.

### 5.3 Pengulangan PoC-01 & PoC-08 pada Format Terpilih (`.atks`)
Diukur di PC target (Celeron N4000, Windows 10 Pro) pada 3.024.000 tick (`research/poc/tick-storage/README.md`):
- **PoC-01 (throughput tulis `.atks`):** `728.676,5 tick/detik` (lulus ≫ 2.000 & 40.000 tick/detik).
- **PoC-08 (baca bersamaan WAL):** latensi baca `p50 = 0,76 ms`, `p95 = 1,83 ms` sambil tulis berkelanjutan.

---

## 6. Hasil Uji Mutasi (5/5 Tertangkap di `%TEMP%\aiges-mut-a11`)

Dijalankan di worktree sementara `%TEMP%\aiges-mut-a11` dengan `CARGO_TARGET_DIR=%TEMP%\aiges-mut-a11-target`, lalu dihapus penuh (`WT_EXISTS=False`, `TGT_EXISTS=False`):

| ID | Mutasi | File Target | Test Penangkap | Hasil |
|---|---|---|---|---|
| **M1** | Gap diisi nilai tick terakhir (`on_gap_event` push `last`) | `crates/data/src/recorder.rs` | `pre_signal_buffer_freezes_ticks_before_t_and_never_fills_gaps` | **KILLED** (`RC=101 FAILED`) |
| **M2** | `CLOSED` dicatat sebagai `GAP` | `crates/data/src/recorder.rs` | `closed_market_is_classified_as_closed_never_gap` | **KILLED** (`RC=101 FAILED`) |
| **M3** | Cek kapasitas watchlist dimatikan (`if false`) | `crates/data/src/recorder.rs` | `watchlist_enforces_capacity_and_rejects_universe_tier` | **KILLED** (`RC=101 FAILED`) |
| **M4** | Checksum SHA-256 diabaikan saat startup scan | `crates/storage/src/tick_segments.rs` | `tick_segment_append_startup_scan_detects_truncation_and_checksum_and_blocks_ledger_delete` | **KILLED** (`RC=101 FAILED`) |
| **M5** | Guard akun demo dilepas (`enforce_demo_flag` → `Ok(())`) | `crates/data/src/providers/exness/client.rs` | `demo_guard_rejects_real_and_missing_flag_fail_closed` | **KILLED** (`RC=101 FAILED`) |

---

## 7. Verdict Validation Gates

| Gate | Verdict | Bukti |
|---|---|---|
| **Gate A (Acceptance)** | **PASS** (parsial untuk live FX 60 mnt) | `FR-DATA-02/10/11`, `NFR-07`, `FR-PLAT-01`, `SAKSI-C13` dipetakan ke 8 unit/integrasi test baru + live action akhir pekan; status A-11 jujur **`Sebagian`**. |
| **Gate B (Desain & ADR)** | **PASS** | ADR-030 (core sinkron di `crates/data`, Tokio+WS hanya di `apps/worker`), ADR-035 (Windows Credential Manager), ADR-037 (migrasi `0005`, `0001`–`0004` utuh), `TO-07` (`.atks`). |
| **Gate C (Live Action)** | **PASS** (akhir pekan) / **NOT RUN** (FX 60 mnt) | Live action akhir pekan crypto CFD + 7 FX `CLOSED` + crash recovery + PoC-01/08 lulus; live action forex 7 major ≥60 menit saat pasar buka **`NOT RUN`** (Minggu < 22:05 UTC). |
| **Gate D (Build/Test/Mutasi)** | **PASS** | 189 test lulus, `fmt --check` & `clippy -D warnings` bersih, CI Linux+Windows+Python hijau, 5/5 mutasi tertangkap. |
| **Gate E (Regresi)** | **PASS** | Regresi BEI live (`AIGES_BEI_SAMPLES_DIR=data/bei-samples`), `t0_17_synthetic_fixture`, `a06_exness_backfill`, `t0_16_engine_host`, `t0_18_service` seluruhnya lulus (15/15). |
| **Gate F (Bukti & Kebersihan)** | **PASS** | `SECRET_GREP_MATCHES=0`, 0 data mentah di diff, semua klaim berbukti perintah+output. |

---

## 8. Temuan Baru

- **F-33 (Low — Observasi Live Action):** Percobaan pertama `record-ticks` gagal dengan `HTTP 401 AUTH_INVALID_SIGNATURE` pada `getAccountDetails` sesaat setelah `discover_access_point` berhasil, lalu percobaan ulang langsung berhasil tanpa perubahan kode (dan konsisten berhasil pada run crash-recovery). **Bukti:** `crates/data/src/providers/exness/client.rs:169-247` (`signed_get_raw` hanya me-retry 429 dan 5xx, tidak me-retry 401). **Usulan tindak lanjut:** catat sebagai observasi clock/edge skew Exness; jangan auto-retry 401 tanpa batas agar tidak memicu strike/lockout, cukup tampilkan pesan diagnosa cek sinkronisasi NTP Windows bila terjadi.
- *(Catatan: F-32 dari Bagian 0.1 tentang amplop `{"limits": {"rest": ...}}` pada `GET /limits` Exness telah diperbaiki dan diuji pada PR #54 ini.)*

---

## 9. Yang Belum Terbukti / Keterbatasan

1. **Live action forex 7 major ≥60 menit saat pasar buka (`OPEN`):** **`NOT RUN`** karena hari Minggu pukul `07:48–08:01 UTC` (pasar forex Exness baru buka Minggu `22:05 UTC` / Senin `05:05 WIB`). Perlu dijalankan setelah pasar buka lalu hasilnya ditambahkan ke laporan ini & `summary.json` dengan cap waktu UTC sebelum menaikkan status `A-11` dari `Sebagian` ke `Selesai`.
2. **Tier `Universe` (bar 1 menit):** sesuai MVP, belum diimplementasikan dan ditolak fail-closed.
3. **Adaptor kelas non-forex (A-07 crypto, A-08 saham):** menyusul setelah P0-A terkait dibuka (deviasi dependensi 2.1).

---

## 10. Bukti Kebersihan

- `git status`: bersih pada branch `feat/a11-price-recorder` (`06ef778`), hanya `docs/dev-notes/2026-12-18-project-audit.md` untracked.
- File untracked audit **tidak tersentuh:** `2026-12-18-project-audit.md` — `Length: 20388`, `LastWriteTime: 12/18/2026 11:59:41 PM` (identik sebelum & sesudah).
- `git worktree list`: hanya `C:/Users/devkurox/workspace/AIGES 06ef778 [feat/a11-price-recorder]`.
- Folder worktree mutasi & target sementara di `%TEMP%`: `WT_EXISTS=False`, `TGT_EXISTS=False`.
- Secret grep diff (`research/poc-10-tick-storage..HEAD`): `SECRET_GREP_MATCHES=0`.
- PR #53 dan PR #54 **tidak di-merge** (menunggu review owner/auditor).
