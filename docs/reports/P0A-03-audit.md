# Laporan Audit — Batch P0A-03 (PR #73)

| Field | Nilai |
|---|---|
| PR | [#73](https://github.com/DevKuroX/AIGES/pull/73) (`feat/p0a-03-a07-crypto-adapter` → `main`) |
| Commit diaudit | `d46146c` (di-merge dengan `origin/main` `bff00e8` di `2bb43d9`) |
| Fix auditor | `c89bec5` (`P0A-03-A1`) |
| Auditor | Sesi auditor terpisah (Antigravity / Gemini Neon, worktree `%TEMP%\aiges-audit-73`) |
| Tanggal | 22 Des 2026 |
| Keputusan | **Merge (squash)** setelah 4 job CI hijau; `A-07` tetap **`Sebagian`** sampai regresi `main` `P0A-03-F1` (digest A-06) diperbaiki |

---

## 1. Hasil Checklist Bab 3 (`docs/roadmap/AUDIT.md`)

| Butir | Pemeriksaan | Hasil Aktual |
|---|---|---|
| 3.1 | `cargo fmt --all -- --check` | `FMT_RC=0` |
| 3.1 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | `CLIPPY_RC=0` |
| 3.1 | `cargo test -p aiges-data -p aiges-worker --locked` (`AIGES_BEI_SAMPLES_DIR=data\bei-samples`) | `TEST_RC=0` (seluruh suite `aiges-data` & `aiges-worker` termasuk E2E BEI 38,18s & `a06_exness_backfill` 3/3 lulus) |
| 3.1 | `aiges-audit roadmap-status` | `ROADMAP_STATUS_OK` (`RC=0`, setelah rekonsiliasi Ringkasan P0-A pasca-merge PR #72: `5/5/0/3`) |
| 3.1 | `aiges-audit secret-scan --ref HEAD` | `SECRET_SCAN_SUMMARY files_scanned=405 commits_scanned=115 findings=0` (`RC=0`) |
| 3.2 | Lingkup `Touches`, migrasi, dependency | 100% dalam `Touches`; 0 migrasi; 0 dependency baru (`Cargo.toml`/`Cargo.lock` tidak berubah) |
| 3.5–3.7 | Spec, invarian, status | 0 endpoint order/API key Binance, label venue `binance`/`BINANCE` terpisah dari `exness`/`EXNESS_OTC`, `AUD-2212-1` tertutup, Gate E jujur `FAIL` (`P0A-03-F1`), `A-07` jujur `Sebagian` |

---

## 2. Tabel Uji Mutasi (Worktree `%TEMP%\aiges-audit-73`)

| ID | Jenis | Mutasi | File Target | Hasil | Test Penangkap |
|---|---|---|---|---|---|
| `Batch-M2` | Batch | `archive_timestamp_unit_for_date` kembalikan `Milliseconds` untuk `>= 2025-01-01` | `crates/data/src/providers/binance/parser.rs:36` | **KILLED** (`RC=101`) | `binance::parser::tests::archive_timestamp_unit_is_date_based_2024_vs_2025` |
| `Batch-M7` | Batch | Lewati cek `NON_FIAT_CODES` di `exness_forex_registration` | `crates/data/src/providers/exness/adapter.rs:120` | **KILLED** (`RC=101`) | `exness::adapter::tests::registration_by_provider_category_maps_classes_and_rejects_unknown_or_non_forex` |
| `Audit-A1` | Auditor | Matikan kedaluwarsa `server_used_weight` di `evict_expired` (bug asal `P0A-03-A1`) | `crates/data/src/providers/binance/limiter.rs:101` | **KILLED** (`RC=101`) | `binance::limiter::tests::observed_server_weight_expires_after_window_preventing_livelock` |
| `Audit-A2` | Auditor | Batas `close_time_ms < now_ms` → `close_time_ms <= now_ms` di `is_kline_closed` | `crates/data/src/providers/binance/parser.rs:195` | **KILLED** (`RC=101`) | `binance::parser::tests::running_bar_is_not_closed_and_invalid_ohlc_is_detected` |
| `Audit-A3` | Auditor | `exness_category_from_provider` kembalikan `Some(Forex)` untuk kategori tak dikenal | `crates/data/src/providers/exness/adapter.rs:92` | **KILLED** (`RC=101`) | `exness::adapter::tests::registration_by_provider_category_maps_classes_and_rejects_unknown_or_non_forex` |

---

## 3. Temuan Audit

| ID | Severity | Kategori | Ringkasan & Bukti | Tindakan |
|---|---|---|---|---|
| `P0A-03-A1` | **High** | **Bug** (dicatat di `bug_finding.md`) | `BlockingWeightRateLimiter` (`crates/data/src/providers/binance/limiter.rs:84,112`) menyimpan `server_used_weight: Option<u32>` tanpa timestamp dan tidak pernah kedaluwarsa; bila server pernah melaporkan `X-MBX-USED-WEIGHT-1M >= effective_limit`, `acquire()` livelock selamanya meski jendela 60 detik sudah lewat. | Diperbaiki di commit `c89bec5` (`Option<(Instant, u32)>` + kedaluwarsa di `evict_expired`) + test regresi; dicatat di `docs/reports/bug_finding.md` status `Fixed`; mutasi `Audit-A1` **KILLED**. |
| `P0A-03-F1` | **High** | **Bug (regresi `main` #67, tercatat di `bug_finding.md`)** | Ditemukan oleh agen pembuat batch: `serde_json` `arbitrary_precision` (PR #67 `41580ec`) mengubah digest `EURUSD` H1 dari `c696b8a6…` ke `8a832aeb…`. | Dicatat di `docs/reports/bug_finding.md` status `Open` untuk batch perbaikan terpisah; `A-07` tetap `Sebagian`. |

---

## 4. Keputusan

- Bug `AUD-2212-1` (Fixed) dan `P0A-03-A1` (Fixed, `c89bec5`) serta regresi `P0A-03-F1` (Open, milik PR #67) telah tercatat di [`docs/reports/bug_finding.md`](bug_finding.md).
- **Keputusan:** **Merge (squash)** setelah 4 job CI pada PR #73 hijau.
