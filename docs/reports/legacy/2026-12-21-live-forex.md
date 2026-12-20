<!-- Dipindahkan dari agent-reports/ (tidak ter-commit) ke repo pada 20 Des 2026. Nomor akun di-mask; isi lain tidak diubah. -->

# Task Report — Bagian 4: Live Action Forex, Bukti Limiter F-32, dan Ukur Ulang K-P10

**Tanggal Cek Terbaru (UTC):** 2026-12-20T10:44Z  
**Branch / Base:** `main` commit `eed3b03` (`target/release/aiges-worker.exe` dibangun dari `main` `eed3b03`, 2m 13s)  
**Verdict Keseluruhan Bagian 4:** **FAIL / NOT RUN** (4.1 **FAIL** karena error transport `resp.bytes()` di halaman ke-10 — **F-45**; 4.2–4.4 **NOT RUN** karena pasar forex tutup hingga Minggu `22:05 UTC`)

---

## 1. Ringkasan Eksekutif

- `main` disinkronkan ke `eed3b03`, DNS `api.exness.com` sudah normal (`188.164.248.36` / `.37`), dan binary release dibangun bersih dari `main`.
- **Bagian 4.1 (`verify-limiter-2`):** perbaikan **F-32** terbukti bekerja (`GET /limits` lolos dan **9.000 bar H1 `EURUSD`** berhasil ditarik dengan **0× HTTP 429**), tetapi job gagal pada halaman ke-10 (`2020-09-03T03:00:00Z`) dengan `"HTTP transport error: error decoding response body"` karena `resp.bytes()?` tidak di-retry (**F-45**), dan percobaan resume sempat kena `HTTP 401 timestamp outside allowed window` saat TLS connect lambat (**F-46**). Verdict 4.1: **FAIL** (belum mencapai 48.202 bar / belum bisa dibanding digest penuh `c696b8a6…`).
- **Uji `recorder-weekend` 15 detik (`main` `eed3b03`):**
  - `startup_scan`: `segments_scanned=2`, **`intact_segments=2`**, `truncated_or_corrupt_segments=[]`, `total_verified_frames=77`, **`total_verified_ticks=105`** (bukti nyata verifier `.atks` v2 membaca segmen v1 akhir pekan 100% utuh setelah migrasi `0006`).
  - `holiday_config_version`: `"exness_fx_holidays_v0.1"`, **`holiday_config_sha256`**: `"58c15ab98e366a637b5381c509fb23826309f1d8dde7f174dbdab2a41adef22b"`.
  - `provider_calendars_persisted`: `2`, **`provider_calendar_errors`**: `[]`, `closed_events_recorded`: `1` (`EURUSD` `CLOSED` dari kalender provider `trade_sessions`).
  - **`sample_tick_field_structure`**: `null` (`0` tick diterima pada run 15 dtk; run 30 dtk berikutnya gagal connect ke `api.exness.com` karena jalur jaringan/VPN sedang tidak stabil).
- **Bagian 4.2, 4.3, 4.4 (Live forex 7 major ≥60 mnt saat `OPEN`, ukur ulang K-P10 #3, PoC-05 #8):** **NOT RUN** karena waktu UTC sekarang `2026-12-20T10:44Z` (pasar forex tutup hingga Minggu `22:05 UTC` / Senin `05:05 WIB`). Status `A-11` tetap **`Sebagian`**.

---

## 2. Riwayat Percobaan Bagian 4

| Waktu (UTC) | Base Commit | DNS `api.exness.com` | Hasil | Ringkasan |
|---|---|---|---|---|
| `2026-12-20T09:30Z`–`09:36Z` | `fix/recorder-f34-f36` (`81633b0`) | `::1` / `202.3.218.137` | 4.1 **BLOCKED**, 4.2–4.5 **NOT RUN** | DNS sinkhole ISP (**F-39**); pasar FX tutup. |
| `2026-12-20T10:07Z` | `main` (`eed3b03`) | `::1` / `202.3.218.137` | **BLOCKED** (berhenti di preflight) | DNS masih sinkhole; UTC `10:07Z` < `22:05Z`. |
| `2026-12-20T10:15Z`–`10:44Z` | `main` (`eed3b03`, release) | `188.164.248.36` / `.37` (Cloudflare) | 4.1 **FAIL** (9.000 bar, 0× 429, error body decode **F-45**); v1 scan & kalender **PASS**; 4.2–4.4 **NOT RUN** | F-32 terbukti bekerja; jaringan tidak stabil memicu **F-45** & **F-46**; pasar FX masih tutup (`10:44Z` < `22:05Z`). |

---

## 3. Perintah & Potongan Output Aktual (`2026-12-20T10:15Z`–`10:44Z`)

### 3.1 Sinkronisasi `main`, DNS, & Build Release
```text
eed3b03 fix(recorder): provider trade_sessions calendar + holiday config (F-34), .atks v2 dual timestamps (F-35), tick_rejections (F-36), holiday fail-closed (F-40) (#55)
--- UTC NOW ---
2026-12-20T10:15:14.1173040Z
--- DNS ---
api.exness.com                    CNAME                api.exness.com.cdn.cloudflare.net
api.exness.com.cdn.cloudflare.net     A 188.164.248.36
api.exness.com.cdn.cloudflare.net     A 188.164.248.37
Finished `release` profile [optimized] target(s) in 2m 13s
```

### 3.2 Bagian 4.1 — `verify-limiter-2` (EURUSD H1 `2019-03-25` s.d. `2026-12-19`)
- Run 1 (`job-37b07c38f4ea53e3a9e029f26da9c6db`, durasi `60,38 dtk`):
  - `status`: `FAILED` (`error_class`: `PERMANENT`, `error_message`: `"HTTP transport error: error decoding response body"`).
  - `intraday-summary --instrument EURUSD --timeframe H1`:
    - `bid_bars_total`: **`9000`**, `ask_bars_total`: **`9000`**, `observation_rows_total`: `18000` (`FRESH: 18000`), `first_bar_utc`: `2019-03-25T09:00:00Z`, `last_bar_utc`: `2020-09-03T03:00:00Z`.
    - `spread_close_pips`: min `0.6`, median `1.0`, p90 `1.5`, p99 `6.0`, max `10.0`.
    - **0× HTTP 429** selama 9 halaman yang berhasil ditarik (membuktikan amplop `GET /limits` F-32 berhasil di-parse dan limiter aktif).
- Run 2 resume (`job-28e7d9b2e58a8461d8f84c07a2dbdbcf`, `10,07 dtk`): gagal di `getAccessPoint` (`HTTP 401 code=1001 "timestamp outside allowed window"`, **F-46**).
- Run 3 resume (`job-cbe8892751bc7f4a7d47b03589fc2332`, `35,21 dtk`): melewati `getAccessPoint` & `GET /limits`, lalu kembali gagal di halaman ke-10 (setelah `2020-09-03T03:00:00Z`) dengan `"HTTP transport error: error decoding response body"` setelah ~29 detik (`timeout 25s` pada `resp.bytes()`, **F-45**).

### 3.3 Verifikasi `recorder-weekend` 15 Detik (`main` `eed3b03`)
Perintah:
```powershell
.\target\release\aiges-worker.exe record-ticks --data-dir "$env:LOCALAPPDATA\AIGES\p0a\recorder-weekend" --active EURUSD --discovery BTCUSD --max-active 7 --max-discovery 2 --duration-sec 15 --holidays-config config\venue_holidays.exness_fx_v0_1.toml
```
Ringkasan output aktual:
- `holiday_config_version`: `"exness_fx_holidays_v0.1"`
- `holiday_config_sha256`: `"58c15ab98e366a637b5381c509fb23826309f1d8dde7f174dbdab2a41adef22b"`
- `provider_calendars_persisted`: `2`
- `provider_calendar_errors`: `[]`
- `startup_scan`: `segments_scanned: 2`, `intact_segments: 2`, `truncated_or_corrupt_segments: []`, `total_verified_frames: 77`, `total_verified_ticks: 105`
- `closed_events_recorded`: `1` (`EURUSD`), `deferred_events_recorded`: `0`
- `negotiated_subprotocol`: `null`, `ticks_recorded_per_instrument` (`BTCUSD`/`EURUSD`): `0` tick, `sample_tick_field_structure`: `null`.

---

## 4. Tabel Status Tiap Butir Bagian 4

| Butir | Target | Verdict | Hasil Aktual |
|---|---|---|---|
| **Build release (`main` `eed3b03`)** | Build release tanpa error | **PASS** | `Finished release profile in 2m 13s` |
| **4.1 F-32 / bukti limiter (`verify-limiter-2`)** | Backfill H1 EURUSD penuh, 0× 429, digest cocok `c696b8a6…` | **FAIL** | 9.000 bar (0× 429) lalu gagal di halaman ke-10: `error decoding response body` (**F-45**); digest penuh belum tercapai |
| **Gate E (v1 weekend scan + kalender F-34)** | Segmen v1 terbaca utuh, `provider_calendar_errors=[]`, `holiday_config_sha256` tercatat | **PASS** | `intact_segments=2` (`105` tick), `provider_calendar_errors=[]`, `holiday_config_sha256=58c15ab9...`, `EURUSD` `CLOSED=1` |
| **4.2 Recorder forex 7 major ≥60 mnt (`OPEN`)** | Rekam 7 major saat sesi buka, ≥2× disconnect, 1× kill + F-37 | **NOT RUN** | Pasar FX tutup (Minggu `10:44Z` < `22:05Z`) |
| **4.3 Ukur ulang K-P10 #3 (`.atks` v2 nyata)** | Byte/tick & proyeksi tahunan ≤ 6 GB/thn | **NOT RUN** | Bergantung pada butir 4.2 |
| **4.4 PoC-05 #8 (WS ticks ≥30 mnt)** | Terpenuhi oleh butir 4.2 | **NOT RUN** | Bergantung pada butir 4.2 |
| **Tambahan wajib: `sample_tick_field_structure` & rasio `missing_event_ts`** | Struktur field WS nyata & rasio `missing_event_ts / total_ticks` | **NOT RUN / INCONCLUSIVE** | `sample_tick_field_structure: null` (0 tick WS pada uji 15 dtk; run 30 dtk gagal connect jaringan) |

---

## 5. Perintah Siap Jalankan Setelah Pasar Buka (Minggu ≥ 22:05 UTC / Senin Sesi London/NY)

1. Perbaiki **F-45** (retry `resp.bytes()` di `client.rs:228`) terlebih dahulu bila ingin `verify-limiter-2` tahan terhadap reset body mid-stream, atau jalankan pada koneksi stabil.
2. Jalankan 4.2 (`record-ticks` 7 major ≥60 menit, `--duration-sec 3660 --simulate-disconnects 2 --holidays-config config\venue_holidays.exness_fx_v0_1.toml --summary-out research\p0-a\price-recorder-live\summary.json`).

---

## 6. Tabel Mutasi

- Tidak berlaku (Bagian 4 adalah verifikasi lapangan; tidak ada perubahan kode).

---

## 7. Verdict Validation Gates

| Gate | Verdict | Bukti |
|---|---|---|
| **Gate C (Bagian 4 Live Forex)** | **FAIL / NOT RUN** | 4.1 **FAIL** (**F-45** pada halaman ke-10); 4.2–4.4 **NOT RUN** (pasar tutup Minggu < `22:05Z`). |
| **Gate E (Kompatibilitas v1 akhir pekan)** | **PASS** | `startup_scan` membaca 2 segmen v1 (`77` frame, `105` tick) utuh tanpa korupsi pada binary release `main` `eed3b03`. |
| **Gate F (Kejujuran & Bukti)** | **PASS** | Seluruh kegagalan & `NOT RUN` dilaporkan apa adanya; tidak ada perubahan repo/PR. |

---

## 8. Temuan Baru (Lanjut dari F-44)

- **F-45 (Medium — `crates/data/src/providers/exness/client.rs:228`):** `let raw_bytes = resp.bytes()?;` menggunakan operator `?` secara langsung sehingga keluar dari loop retry `for attempt in 0..max_attempts` saat terjadi timeout/reset ketika membaca body respons (`HTTP transport error: error decoding response body`), dan menggagalkan seluruh job `backfill_provider_bars` sebagai `PERMANENT`. **Bukti:** `verify-limiter-2` gagal dua kali berturut-turut pada halaman ke-10 setelah `2020-09-03T03:00:00Z` (~29 dtk, melewati timeout 25 dtk `reqwest`). **Usulan tindak lanjut:** tangkap `Err(e)` pada `resp.bytes()` di dalam loop retry (backoff + jitter seperti `http.get().send()`), dan klasifikasikan `ExnessClientError::Http` sebagai `TRANSIENT` di `backfill_provider_bars` agar job runner dapat mengulang dari checkpoint.
- **F-46 (Low — `crates/data/src/providers/exness/client.rs:171`):** Pada koneksi TLS dingin/lambat (~5+ detik), `EXN-TIMESTAMP` yang ditandatangani sebelum `http.get().send()` jatuh di luar jendela toleransi server Exness (`HTTP 401 code=1001 "timestamp outside allowed window"`). **Bukti:** `job-28e7d9b2...` (`10:40:49Z`→`10:40:55Z`) dan percobaan pertama `record-ticks` (`10:42Z`). **Usulan tindak lanjut:** periksa sinkronisasi NTP Windows owner; pertimbangkan 1× retry terbatas khusus untuk pesan `"timestamp outside allowed window"` dengan tanda tangan timestamp baru (tanpa retry untuk error auth lain).

---

## 9. Yang Belum Terbukti

- Backfill penuh 48.202 bar H1 `EURUSD` di `verify-limiter-2` & pencocokan digest `c696b8a6…`.
- `sample_tick_field_structure` dari payload WS nyata dan rasio `missing_event_ts / total_ticks` per pair.
- Rekaman live forex 7 major ≥60 menit saat `OPEN`, uji disconnect/kill F-37 pada sesi buka, proyeksi ukuran `.atks` v2 nyata untuk K-P10 #3, dan pemenuhan PoC-05 #8.

---

## 10. Bukti Kebersihan

- `git status`: bersih di `main` (`eed3b03`, up to date dengan `origin/main`), hanya `docs/dev-notes/2026-12-18-project-audit.md` untracked (`Length: 20388`, `LastWriteTime: 12/18/2026 11:59:41 PM`).
- `git worktree list`: `C:/Users/devkurox/workspace/AIGES eed3b03 [main]`.
- Tidak ada perubahan kode, dokumen repo, atau PR baru; file sementara `%TEMP%\vl2-params.json` telah dihapus.
