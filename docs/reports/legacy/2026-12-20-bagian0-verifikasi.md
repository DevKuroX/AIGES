<!-- Dipindahkan dari agent-reports/ (tidak ter-commit) ke repo pada 20 Des 2026. Nomor akun di-mask; isi lain tidak diubah. -->

# Task Report — Bagian 0: Verifikasi Lapangan Sisa Audit (F-29, F-26, WS Ticks)

## 1. Ringkasan Eksekutif & Status
- **Tanggal (UTC):** `2026-12-20T07:10Z` – `2026-12-20T07:16Z`
- **Commit yang diverifikasi:** `main` = `7e487d1` (dibandingkan terhadap `158e618` untuk F-26).
- **Perubahan kode:** **Tidak ada** (read-only terhadap repo; tidak memperbaiki kegagalan diam-diam).
- **Ringkasan hasil:**
  - **F-29 (bukti limiter Exness):** **`FAIL`** — backfill gagal tertutup sebelum halaman pertama diambil karena `configure_from_limits_json` mencari `limits_json.get("rest")` di root, sedangkan respons nyata Exness membungkus `"rest"` di dalam outer key `"limits"` (`{"limits": {"rest": ...}}`). Dicatat sebagai **F-32 (High)**.
  - **F-26 (efek F-02 pada research BEI):** **`PASS`** (terverifikasi dan terjelaskan penuh) — tanpa `--decision-time` gagal tertutup (karena `legacy-idx-calendar-v0` tidak punya `venue_calendar_sessions`); dengan `--decision-time 2021-02-05T09:00:00Z`, 598 `CLEAR` bergeser menjadi `WARNING` (`deferred_no_provider`) karena kalender yang di-seed pada 2026 tidak lagi bocor retrospektif ke 2021-02-05.
  - **WS ticks (PoC-05 #8):** **`NOT RUN`** — pasar forex tutup pada Minggu `2026-12-20T07:16Z` (sesi buka Minggu 22:05 UTC / Senin 05:05 WIB). Ukuran K-P10 di Bagian 1 menggunakan asumsi tertulis **1 tick/detik/pair** (`157.248.000` tick/tahun untuk 7 major).

## 2. Apa yang Diperiksa
1. Binary release `target\release\aiges-worker.exe` dari `main` (`7e487d1`) pada backfill H1 `EURUSD` penuh (`2019-03-25T00:00:00Z`–`2026-12-18T22:00:00Z`) di `%LOCALAPPDATA%\AIGES\p0a\verify-limiter`.
2. `crates/data/src/providers/exness/rate_limiter.rs:85-142` vs respons nyata `GET /limits` di `research/poc/exness-api/results/rest_probe_summary.json:26-46`.
3. `run-research-baseline --date 2021-02-05` pada `data/bei-samples` di `158e618` (worktree `%TEMP%\aiges-f26-158e618`) vs `main` (`7e487d1`), baik tanpa `--decision-time` maupun dengan `--decision-time 2021-02-05T09:00:00Z`.
4. Status jam pasar forex untuk `ws-probe --duration-sec 1800`.

## 3. Perintah Persis & Potongan Output

### 3.1 F-29 (Bukti Limiter)
Perintah:
```powershell
cargo build --release -p aiges-worker --locked
cargo test -p aiges-data rate_limiter --locked -- --nocapture
.\target\release\aiges-worker.exe daemon --data-dir "$env:LOCALAPPDATA\AIGES\p0a\verify-limiter" --poll-ms 50
.\target\release\aiges-worker.exe submit-job --db "$env:LOCALAPPDATA\AIGES\p0a\verify-limiter\aiges.sqlite" `
  --job-type backfill_provider_bars --params-file "$env:LOCALAPPDATA\AIGES\p0a\verify-limiter\params-EURUSD.json" `
  --input-ref "provider:exness:EURUSD:H1" --idempotency-key "verify-f29-eurusd-h1" --timeout-seconds 1800 --max-attempts 1
```
Output aktual:
```text
running 4 tests
test providers::exness::rate_limiter::tests::global_account_rate_applies_across_operations ... ok
test providers::exness::rate_limiter::tests::headroom_caps_effective_limit_at_75_percent_and_blocks_excess ... ok
test providers::exness::rate_limiter::tests::repeated_429_triggers_abort_threshold ... ok
test providers::exness::rate_limiter::tests::unreadable_limits_fail_closed_instead_of_silent_default ... ok
test result: ok. 4 passed; 0 failed

F29_JOB_ID=job-1b3723f5db68ec59b61a8d28988f2ee0
F29_STATUS=FAILED ELAPSED=4.2s ATTEMPTS=1
F29_ERROR: invalid GET /limits response: GET /limits response has no 'rest' object
F29_DAEMON_EXITED=True
```
Bandingkan dengan respons nyata Exness (`research/poc/exness-api/results/rest_probe_summary.json:26-46`):
```json
"limits": {
  "limits": {
    "rest": {
      "global_account_rate": { "limit": 15, "window_seconds": 1 },
      "methods": [
        { "api_operation_id": "getCandleHistory", "rate_limit": { "limit": 2, "window_seconds": 1 } }
      ]
    }
  }
}
```
(Satu level `"limits"` berasal dari wrapper `rest_probe_summary.json`, dan satu level `"limits"` lagi adalah root key respons HTTP `GET /limits` Exness: `{"limits": {"rest": ...}}`.)

### 3.2 F-26 (Efek F-02 pada Research BEI)
Perintah:
```powershell
# main (7e487d1) tanpa --decision-time
.\target\release\aiges-worker.exe ingest-bei --dir "data\bei-samples" --db "%TEMP%\aiges-f26\main.sqlite"
.\target\release\aiges-worker.exe run-research-baseline --db "%TEMP%\aiges-f26\main.sqlite" --date "2021-02-05"

# main (7e487d1) dengan --decision-time eksplisit
.\target\release\aiges-worker.exe run-research-baseline --db "%TEMP%\aiges-f26-exp\main.sqlite" --date "2021-02-05" --decision-time "2021-02-05T09:00:00Z"

# 158e618 (worktree %TEMP%\aiges-f26-158e618)
cargo build -p aiges-worker --locked
%TEMP%\aiges-f26-target\debug\aiges-worker.exe ingest-bei --dir "C:\Users\devkurox\workspace\AIGES\data\bei-samples" --db "%TEMP%\aiges-f26\old.sqlite"
%TEMP%\aiges-f26-target\debug\aiges-worker.exe run-research-baseline --db "%TEMP%\aiges-f26\old.sqlite" --date "2021-02-05"
```
Output aktual:
```text
# main (7e487d1) tanpa --decision-time:
MAIN_RESEARCH_EXIT=1
ERROR: cannot derive historical decision_time for 2021-02-05: no venue calendar session close found (fail-closed; pass explicit --decision-time in UTC RFC 3339 or populate venue_calendar_sessions)

# 158e618:
OLD_RESEARCH_EXIT=0
OLD_RESEARCH_DECISIONS: {"ABSTAIN_INSUFFICIENT_DATA":107,"ABSTAIN_NO_SETUP":565,"SIGNAL_CANDIDATE":49}
OLD_RISK_DECISIONS: {"REJECT":721}
OLD_EVENT_DECISIONS: {"CLEAR":598,"LOCKOUT":111,"WARNING":12}
OLD_PRIMARY=0 COUNTERFACTUAL=49

# main (7e487d1) dengan --decision-time 2021-02-05T09:00:00Z:
MAIN_EXP_RESEARCH: {"ABSTAIN_INSUFFICIENT_DATA":107,"ABSTAIN_NO_SETUP":565,"SIGNAL_CANDIDATE":49}
MAIN_EXP_RISK: {"REJECT":721}
MAIN_EXP_EVENT: {"LOCKOUT":111,"WARNING":610}
MAIN_EXP_PRIMARY=0 COUNTERFACTUAL=49
MAIN_EXP_SAMPLE_EVENT_REASONS: "no venue calendar for venue IDX covering 2021-02-05 recorded at or before 2021-02-05 09:00:00 UTC (deferred_no_provider; FR-EVENT-08; OD-06 open)"
```

## 4. Tabel Angka Perbandingan

### F-29 Limiter
| Metrik | Target | Aktual (`main` `7e487d1`) | Verdict |
|---|---|---|---|
| Status backfill `EURUSD` H1 | `SUCCEEDED` | `FAILED` (4,2 dtk) | **FAIL** |
| Jumlah request candles | ~50 | 0 (gagal di `GET /limits`) | **FAIL** |
| Jumlah HTTP 429 | 0 | Tidak tercapai (gagal parse `GET /limits`) | **FAIL** |
| Limit efektif `getCandleHistory` | 1/detik | Tidak terpasang | **FAIL** |
| Limit efektif global | 11/detik | Tidak terpasang | **FAIL** |

### F-26 Research BEI (`date = 2021-02-05`, 721 instrumen)
| Metrik | `158e618` (wall clock 2026) | `main` `7e487d1` (tanpa `--decision-time`) | `main` `7e487d1` (`--decision-time 2021-02-05T09:00:00Z`) |
|---|---:|---:|---:|
| Exit code | `0` | `1` (fail-closed) | `0` |
| `ABSTAIN_INSUFFICIENT_DATA` | 107 | — | 107 (identik) |
| `ABSTAIN_NO_SETUP` | 565 | — | 565 (identik) |
| `SIGNAL_CANDIDATE` | 49 | — | 49 (identik) |
| Risk `REJECT` | 721 | — | 721 (identik) |
| Event `CLEAR` | 598 | — | **0** (−598) |
| Event `WARNING` | 12 | — | **610** (+598) |
| Event `LOCKOUT` | 111 | — | 111 (identik) |
| `eligible_for_saksi_primary` | 0 | — | 0 (identik) |
| `counterfactual_eligible` | 49 | — | 49 (identik) |
| Status Market Clock | `OPEN` (kalender 2026 bocor ke 2021) | Fail-closed (tanpa sesi) | `deferred_no_provider` (point-in-time benar) |

**Analisis F-26:** Perubahan 598 instrumen dari `CLEAR` → `WARNING` disebabkan oleh perbaikan F-02 yang menutup kebocoran point-in-time: di `158e618`, `decision_time = rt.clock.now()` (2026) membuat `legacy-idx-calendar-v0` (yang di-seed dengan `recorded_at = now` pada 2026) tampak tersedia pada 2021-02-05. Di `main`, pada `decision_time = 2021-02-05T09:00:00Z`, tidak ada kalender yang tercatat `<= 2021-02-05`, sehingga Market Clock secara benar mengembalikan `deferred_no_provider` (`WARNING`, `FR-EVENT-08`).

## 5. Uji Mutasi
- Tidak berlaku untuk Bagian 0 (verifikasi lapangan read-only).

## 6. Verdict Tiap Gate
- **F-29 (limiter Exness):** **`FAIL`**
- **F-26 (efek F-02 pada BEI):** **`PASS`**
- **WS ticks PoC-05 #8:** **`NOT RUN`** (pasar forex tutup Minggu `07:16 UTC`)

## 7. Nomor / URL PR
- Tidak ada PR untuk Bagian 0 (tanpa perubahan kode).

## 8. Temuan Baru
- **F-32 (High) — `BlockingRateLimiter::configure_from_limits_json` gagal mem-parse respons nyata `GET /limits` Exness karena Exness membungkus `"rest"` di dalam outer key `"limits"`.**
  - **Bukti:** `crates/data/src/providers/exness/rate_limiter.rs:91-93` (`limits_json.get("rest")`) vs `research/poc/exness-api/results/rest_probe_summary.json:27-28` (`{"limits": {"rest": ...}}`) dan error live `F29_ERROR: invalid GET /limits response: GET /limits response has no 'rest' object`.
  - **Dampak:** Semua job `backfill_provider_bars` di `main` (`7e487d1`) gagal seketika pada `get_and_apply_limits()` (fail-closed).
  - **Usulan tindak lanjut:** Unwrap `let root = limits_json.get("limits").unwrap_or(limits_json);` di `configure_from_limits_json` (plus unit test dengan fixture yang menyertakan wrapper `"limits"` nyata dari Exness), lalu ulang verifikasi F-29 (0× 429). *(Catatan: tidak diperbaiki di Bagian 0 sesuai larangan mengubah kode di Bagian 0.)*

## 9. Yang Belum Terbukti
- `ws-probe --duration-sec 1800` pada jam pasar forex aktif (menunggu setelah Minggu 22:05 UTC / Senin 05:05 WIB).
- Bukti 0× HTTP 429 untuk `backfill_provider_bars` setelah F-32 diperbaiki.

## 10. Bukti Kebersihan
- `git status --short`: hanya `?? docs/dev-notes/2026-12-18-project-audit.md` (`20388` byte, `12/18/2026 11:59:41 PM`).
- `git worktree list`: hanya `C:/Users/devkurox/workspace/AIGES 7e487d1 [main]`.
- `%TEMP%\aiges-f26`, `%TEMP%\aiges-f26-158e618`, `%TEMP%\aiges-f26-target`, `%TEMP%\aiges-f26-exp`: semua sudah dihapus.
