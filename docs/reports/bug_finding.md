# Bug finding log

Aturan audit global dari owner (21 Des 2026), berlaku untuk semua fase:

1. **Setiap bug** yang ditemukan dari hasil kerja agen dicatat di file ini.
2. Isi wajib setiap entri: **PR dan commit SHA** tempat bug ditemukan, **deskripsi bug** beserta bukti (file:baris atau output), **fix** (PR/commit perbaikan), dan **hasil test** setelah perbaikan.
3. **Gerbang merge:** PR yang punya temuan bug **tidak boleh di-merge** sebelum fix selesai, terverifikasi test (termasuk mutasi yang tadinya lolos kini tertangkap), dan tercatat di sini. Lihat [`docs/roadmap/AUDIT.md`](../roadmap/AUDIT.md) Bab 5.

Yang dicatat di sini hanya **bug**: perilaku salah, fail-open, kehilangan data, kebocoran data. Celah test tanpa perilaku salah, catatan desain, dan masalah lingkungan tetap ada di laporan audit per batch (`docs/reports/<ID>-audit.md`).

## Status dan siklus hidup

| Status | Arti | Padanan entri lama |
|---|---|---|
| `SUSPECTED` | Diduga, belum terbukti | — |
| `CONFIRMED` | Terbukti lewat test yang gagal atau jejak kode yang tidak ambigu; belum diperbaiki | Open |
| `INCONCLUSIVE` | Sudah diselidiki, bukti belum cukup | — |
| `FIXED_PENDING_VERIFICATION` | Fix ada, belum diverifikasi pihak selain pembuat fix | — |
| `RESOLVED` | Fix sudah merge dan terverifikasi | Fixed |
| `ACCEPTED_LIMITATION` | Keterbatasan yang diterima owner (sebut keputusannya) | — |
| `DEFERRED` | Ditunda ke batch/fase yang disebut, dengan alasan | — |

Dugaan tidak boleh ditulis sebagai `CONFIRMED`. Temuan tidak pernah dihapus; statusnya yang berubah. Keterbatasan provider atau lingkungan bukan bug kode, tapi tetap boleh dicatat dengan kategori `*_LIMITATION` atau `INFRASTRUCTURE_BLOCKER`.

**Kategori** (boleh lebih dari satu): `FUNCTIONAL_BUG` `LOGIC_BUG` `REQUIREMENT_MISMATCH` `CONTRACT_VIOLATION` · `INTEGRATION_BUG` `RUNTIME_BUG` `CONCURRENCY_BUG` `STATE_MANAGEMENT_BUG` `CONFIGURATION_BUG` · `DATA_INTEGRITY_BUG` `DATA_QUALITY_BUG` `SERIALIZATION_BUG` `PERSISTENCE_BUG` · `SECURITY_BUG` `AUTHENTICATION_BUG` `AUTHORIZATION_BUG` `RESOURCE_LEAK` `FAILURE_RECOVERY_BUG` · `PERFORMANCE_BUG` `SCALABILITY_LIMITATION` `ARCHITECTURE_VIOLATION` `TECHNICAL_DEBT` · `ENVIRONMENT_LIMITATION` `EXTERNAL_DEPENDENCY_LIMITATION` `PROVIDER_LIMITATION` `INFRASTRUCTURE_BLOCKER`.

**Severity** = dampak (Critical/High/Medium/Low). **Prioritas** = urutan kerja: `P0` menahan gerbang fase, `P1` sebelum fitur yang memakainya, `P2` terjadwal, `P3` bila sempat.

Setiap entri baru punya satu baris di tabel registry dan **detail** (expected, actual, reproduksi, akar masalah, dampak, usulan fix, test) di laporan yang dirujuk kolom Detail. Registry tidak menyalin detail itu.

## Entri sampai 22 Des 2026 (format lama)

| ID | Ditemukan di (PR · commit) | Severity | Bug dan bukti | Fix (PR · commit) | Hasil test setelah fix | Status |
|---|---|---|---|---|---|---|
| F-25 | #50 · `52173f5` | Medium | `received_at` SAKSI diisi `decision_time` historis, bukan waktu run nyata; provenance mengaku diterima tahun 2021 (`apps/worker/src/runner.rs`) | #51 · `e3e52ba` (auditor) | Suite workspace Linux lulus (175); cek kode | Fixed |
| F-29 | #51 · `28ad582` | High | Parser `GET /limits` mengharapkan bentuk JSON karangan; limit tidak terbaca, default 10 req/dtk, backfill live kena 27× HTTP 429 (`crates/data/src/providers/exness/rate_limiter.rs`) | #51 · `e3e52ba` (auditor, **fix keliru**, lihat F-32) | — | Fixed lewat F-32 |
| F-32 | #51 fix auditor · `e3e52ba` | High | Fix F-29 mengabaikan pembungkus `limits` di respons; backfill gagal tertutup | #54 · `b3c6b6c` | Backfill EURUSD 48.202 bar, 51 request, **0× 429**, digest identik A-06 (`docs/reports/legacy/2026-12-21-a11-live-forex.md`) | Fixed |
| F-34 | #54 · `25181cc` (branch) | Medium | Sesi forex dan libur di-hardcode di `crates/data/src/recorder.rs:84-107` (salah saat DST/libur) | #55 · `eed3b03` | 195 test (Windows), 7/7 mutasi tertangkap | Fixed |
| F-35 | #54 · `25181cc` (branch) | Medium | Waktu tick kosong diganti `Utc::now()` diam-diam; hanya satu timestamp (`apps/worker/src/exness_ws.rs:114-120`) | #55 · `eed3b03` | Idem; live P0A-01: 0% `missing_event_ts` | Fixed |
| F-36 | #54 · `25181cc` (branch) | Low | Tick `ask < bid` / `bid ≤ 0` dibuang tanpa dihitung (`exness_ws.rs:111-113`) | #55 · `eed3b03` | Idem | Fixed |
| F-37 | #54 · `25181cc` (branch) | High | Setelah crash, recorder tetap append ke segmen rusak, sehingga semua frame sesudahnya tidak terbaca (kehilangan data diam-diam); `%Y-W%V` salah di pergantian tahun (`crates/storage/src/tick_segments.rs`) | #54 · `9a2781f` (auditor; merge `b3c6b6c`) | Test reproduksi gagal sebelum fix, lulus sesudahnya; 185 test Linux; mutasi tertangkap; live P0A-01 crash + restart 13/13 segmen utuh | Fixed |
| F-38 | #53 · `78571de` (branch) | Low | `benchmark_summary.json` tersimpan UTF-16LE | #54 · `b3c6b6c` (auditor) | File UTF-8 valid | Fixed |
| F-40 | #55 · `81633b0` (branch) | Medium | Config libur dicari relatif ke folder kerja; dari luar root repo, 25 Des / 1 Jan dianggap OPEN tanpa peringatan (fail-open) (`apps/worker/src/recorder_runner.rs`) | #55 · `eed3b03` (auditor) | Test baru; mutasi "config tidak dimuat" tertangkap; 192 test Linux | Fixed |
| F-41 | #55 · `81633b0` (branch) | Low | Gagal parse/simpan `trade_sessions` diabaikan diam-diam (`if let Ok`, `let _ =`) | #55 · `eed3b03` (auditor) | Error tercatat di `provider_calendar_errors` | Fixed |
| F-45 | #51 · `28ad582` | Medium | Error saat membaca body respons Exness tidak di-retry; job gagal PERMANENT (`client.rs:228`) | #56 · `2301534` | 6 test `TcpListener`; backfill live selesai dengan retry | Fixed |
| F-46 | #51 · `28ad582` | Low | 401 `code=1001` (timestamp window) saat koneksi lambat menggagalkan job | #56 · `2301534` (+ test auditor) | Mutasi "retry 401 dua kali" tertangkap; live: `auth_1001_retries=1` menyelamatkan backfill | Fixed |
| F-60 | #56 · `61dc5d5` (branch) | High (data) | Fixture test memakai nomor akun demo asli tanpa mask (`client.rs` `test_client()`) | #56 · `2301534` (auditor; branch di-squash) | `secret-scan --ref HEAD` 0 temuan | Fixed |
| F-62 | #57 · `cbd1585` (branch) | Low | Allowlist pemindai meloloskan nomor akun apa pun yang diawali `31000` di `credentials.rs` | #57 · `7fe467f` (auditor) | Test "nomor non-dummy tidak pernah di-allowlist"; mutasi tertangkap | Fixed |
| F-71 | #58 · `8172d99` (branch) | Medium | Batas exposure per mata uang tidak terbukti membatasi lewat mata uang kuotasi (mutasi "cek mata uang pertama saja" lolos) (`crates/risk-event/src/tier1.rs`) | #58 · `ba6b267` (auditor) | Test REDUCE 0,09 lot karena exposure USD; mutasi tertangkap; 215 test Linux | Fixed |
| F-72 | #58 · `8172d99` (branch) | Low | `resolve_fx_rate` memakai kuotasi valid pertama sesuai urutan input, bukan yang terbaru | #58 · `ba6b267` (auditor) | Test urutan [lama, baru, terlama]; mutan first-match dan last-match tertangkap | Fixed |
| P0B-01-A1 | #61 · `0008044` (branch) | High | Gerbang yang dideklarasikan tapi tidak melaporkan hasil diabaikan, sehingga kandidat lolos seolah PASS (fail-open) (`crates/research/src/forecast.rs`) | #61 · `9277ff9` (auditor) | Test baru; mutasi tertangkap; 256 test Linux | Fixed |
| P0B-02-A1 | #64 · `dcabf6a` (branch) | Medium | Job research tanpa instrumen melewati cek cakupan instrumen (fail-open) (`crates/domain/src/team.rs` `validate_job_admission`) | #64 · `ce5ab8c` (auditor) | Test baru; mutasi tertangkap; 265 test Linux | Fixed |
| P0B-02-A2 | #64 · `dcabf6a` (branch) | High (scope) | Gerbang penerimaan job belum dipanggil di jalur `submit-job`/daemon; jumlah job aktif per tim dari pemanggil. FR-BOT-04 belum berlaku di jalur nyata, padahal dilaporkan Selesai | Batch P0B-11 (Draft) | — | Open (B-07 diturunkan ke Sebagian) |
| P0A-01-F1 | #65 · `9c61585` (bukti live) | High | 53,5% tick live ditolak `invalid_or_lossy_bid/ask` (`crates/data/src/recorder.rs` `parse_price_json_to_points`) | #67 · `31f0ec2` (fix kode; merged `41580ec`; audit `dcaf04e`); verifikasi live #69 | 279 passed / 0 failed / 1 ignored; M1–M2 KILLED; live London–NY overlap 61 mnt (#69): **23.707 tick, 0 ditolak (0,00%)**, 0% `missing_event_ts` | Fixed |
| P0A-01-F2 | #65 · `9c61585` (bukti live) | High | Recorder mem-flush hampir tiap tick (1,15 tick/frame, 84,35 B/tick); K-P10 #3 FAIL 13–15 GB/tahun | #67 · `31f0ec2` (fix kode; merged `41580ec`; audit `dcaf04e`); verifikasi live #69 | 279 passed / 0 failed / 1 ignored; M3–M5 KILLED; live London (#69): 4.457 frame / **5,32 tick/frame**, **25,47 B/tick**; K-P10 #3 median PASS **4,006 GB/thn**, p95 FAIL **6,867 GB/thn** (`P0A-10-F4`) | Fixed (median PASS; p95 Open — `P0A-10-F4`) |
| P0A-10-A2 | #67 · `31f0ec2` (branch) | Medium | `parse_price_text_to_points` memakai `10i64.pow(u32::from(digits))` tanpa `checked_pow` (`crates/data/src/recorder.rs:528`), menyebabkan panic/overflow bila `digits >= 19` padahal fungsi mengembalikan `Option<i64>` | #67 · `dcaf04e` (auditor) | `aiges-data` 40/40 lulus (kasus `digits=19` & `255` mengembalikan `None`); mutasi kembali ke `.pow()` tertangkap (`attempt to exponentiate with overflow`) | Fixed |
| P0B-03-A1 | #70 · `7a1ebed` (branch) | High | SL 0 atau SL yang sudah dilewati harga dianggap sah; exposure posisi bisa ~0 dan akun tidak di-HALT (`crates/risk-event/src/portfolio.rs` `evaluate_open_position`) | #70 · `77b4f35` (auditor) | 304 passed / 0 failed (Linux); test reproduksi gagal sebelum fix, lulus sesudahnya; mutasi tertangkap | Fixed |
| P0B-03-A2 | #70 · `7a1ebed` (branch) | High | Posisi terbuka dengan lot/contract/harga ≤ 0 dihitung exposure 0 dan entry baru Allow (`evaluate_portfolio_risk`) | #70 · `77b4f35` (auditor) | 304 passed / 0 failed (Linux); test reproduksi gagal sebelum fix, lulus sesudahnya; mutasi tertangkap | Fixed |
| P0B-03-A3 | #70 · `7a1ebed` (branch) | High | Anchor equity harian basi digulir diam-diam; rugi hari ini jadi 0 dan hard stop tidak pernah aktif (`evaluate_portfolio_risk`) | #70 · `77b4f35` (auditor) | 304 passed / 0 failed (Linux); test reproduksi gagal sebelum fix, lulus sesudahnya; mutasi tertangkap | Fixed |
| P0B-03-A4 | #70 · `7a1ebed` (branch) | Medium | Horizon ≤ 0 memakai G intra-sesi yang kecil (`horizon_crosses_market_closure_refs`) | #70 · `77b4f35` (auditor) | 304 passed / 0 failed (Linux); test reproduksi gagal sebelum fix, lulus sesudahnya; mutasi tertangkap | Fixed |
| P0B-03-A5 | #70 · `7a1ebed` (branch) | Medium | `day_multipliers` (triple swap) diabaikan di `swap_stress_per_lot` | #70 · `77b4f35` (auditor) | 304 passed / 0 failed (Linux); test reproduksi gagal sebelum fix, lulus sesudahnya; mutasi tertangkap | Fixed |
| AUD-2212-1 | #51 · `28ad582` | High | `exness_forex_registration` menerima 6 huruf apa pun: `BTCUSD`/`ETHUSD` tercatat sebagai `MarketClass::Forex` (`crates/data/src/providers/exness/adapter.rs:51`). Belum ada data crypto yang di-backfill lewat jalur ini | #73 · `d46146c` (`exness_registration_for_category` + `NON_FIAT_CODES`) | M7–M8 KILLED; live backfill `BTCUSD`/`ETHUSD` tercatat `market_class=crypto`, `contract_type=cfd` | Fixed |
| P0A-04-A1 | #72 · `ad535f5` (branch) | Medium | `us_equity_regular_session_utc` (`research/poc/exness-api/src/stock.rs:202`) menghitung `offset = (7 - num_days_from_monday()) % 7` (menghasilkan Senin, bukan Minggu), sehingga konversi DST US meleset 1 jam pada hari transisi (`2025-03-09`, `2025-11-02`, `2026-03-08`) | #72 · `00a2b7a` (auditor) | 15/15 test `aiges-poc05-exness-api` lulus; mutasi kembali ke `(7 - w) % 7` tertangkap (`RC=101`) | Fixed |
| P0A-03-A1 | #73 · `d46146c` (branch) | High | `BlockingWeightRateLimiter` (`crates/data/src/providers/binance/limiter.rs:84,112`) menyimpan `server_used_weight: Option<u32>` tanpa timestamp dan tidak pernah kedaluwarsa di `evict_expired`; bila header `X-MBX-USED-WEIGHT-1M` pernah menyentuh `effective_limit`, `acquire()` livelock selamanya meski jendela 60 detik sudah lewat | #73 · `c89bec5` (auditor) | `observed_server_weight_expires_after_window_preventing_livelock` lulus; mutasi tanpa kedaluwarsa tertangkap (`RC=101`) | Fixed |
| P0A-03-F1 | #67 · `41580ec` (regresi `main`, ditemukan di #73) | High | `serde_json` fitur `arbitrary_precision` di root `Cargo.toml` membuat `parse_decimal_from_json_text` Exness menyimpan noise float teks provider (`1.1310500000000001`), mengubah digest kanonis `EURUSD` H1 dari baseline A-06 `c696b8a6…` ke `8a832aeb…` (`14.163/96.404` baris) | Batch perbaikan terpisah (menahan Gate E A-07) | — | Open |

Entri F-25 s.d. F-72 diisi ulang dari log temuan auditor saat aturan ini dibuat; SHA branch mengacu pada commit yang diaudit.

## Registry sejak 23 Des 2026

| ID | Kategori | Severity · Prioritas | Asal (PR/commit) | Bug dan lokasi | Fix (PR · commit) | Verifikasi | Status | Detail |
|---|---|---|---|---|---|---|---|---|
