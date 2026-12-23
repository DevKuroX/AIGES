# Audit P0 domain WORKER

## 1. Komponen yang diaudit

Commit `4d2156c`, worktree `<audit>/wt-WORKER` (sudah dikembalikan bersih).

- Dibaca penuh di `apps/worker/src`: `main.rs`, `daemon.rs`, `service.rs`, `service_windows.rs`, `instance_lock.rs`, `exness_ws.rs`, `recorder_runner.rs`, `binance_job.rs`, `exness_credentials.rs`, `clock.rs`, `lib.rs`, `bin/aiges-gapcal.rs`, `bin/aiges-audit/*`. Bagian akhir test `exness_ws.rs` tidak terbaca karena output terpotong.
- Dibaca penuh di `crates/data/src/providers/exness`: `credentials.rs`, `signing.rs`, `client.rs`, `rate_limiter.rs`.
- Dibaca sebagian: `crates/data/src/recorder.rs`, `crates/storage/src/jobs.rs`, `tick_segments.rs`, `runner.rs` (diaudit SAKSI), test `t0_16` dan `t0_18`, `.github/workflows/ci.yml`. Test worker lain dijalankan tetapi tidak dibaca penuh.

## 2. Laporan lama yang diverifikasi

| Klaim | Hasil |
|---|---|
| T0-16: satu instance per data dir, lock lepas saat crash | Terkonfirmasi (test proses nyata + PoC lock) |
| T0-16: panic satu job tidak mematikan daemon | Terkonfirmasi |
| T0-18: engine hidup lagi tanpa campur tangan sesudah crash | **Ditolak sebagian**: tidak bila `engine.stop` tertinggal (10) |
| T0-18: ACL, LocalService, recovery action Windows | Tak terverifikasi (butuh Windows; STATUS juga `Sebagian`) |
| P0A-01/P0A-10: putus feed menghasilkan gap | **Ditolak sebagian**: hanya benar untuk putus simulasi; durasi putus nyata salah (02), feed diam tidak tercatat (01) |
| P0A-10: buffer di-flush saat putus; gap sesudah restart | Terkonfirmasi untuk restart saat OPEN; ditolak untuk restart saat CLOSED (04) |
| P0A-10: flush saat "pergantian segmen" | **Ditolak**: tidak ada pergantian segmen di loop (23) |
| P0A-01/P0A-10: angka live (tick, B/tick, GB/tahun) | Tak terverifikasi: tidak ada data live di sini |
| F-34, F-35, F-36, F-40 | Kode sesuai. Untuk F-36, batas `bid = 0` tidak diuji (M10) |
| F-41 (error kalender tercatat) | **Ditolak sebagian**: jalur refresh harian masih menelan error (09) |
| F-45, F-46 (retry body dan 401/1001) | Terkonfirmasi lewat test `TcpListener` |
| F-60, F-62 (nomor akun di fixture dan allowlist) | Terkonfirmasi untuk repo. Nomor akun masih bocor ke DB dan error (12, 13) |
| a12: NFR-01 PASS, gate secret aktif | Gate aktif dan repo saat ini 0 temuan. Klaim gate menyeluruh **ditolak** (14, 15) |
| P0B-02: registry tim dan CLI | CLI terkonfirmasi lewat test. Gerbang penerimaan belum dipanggil: sudah tercatat sebagai P0B-02-A2 |
| Guard akun demo dipanggil sebelum data | Terkonfirmasi lewat kode; tidak dijaga test (M4) |

## 3. Bukti test

Semua angka memakai profile terpisah `audworker`, karena target dir bersama memakai artefak yang sama antar-worktree.

- `cargo test -p aiges-worker --locked` pada kode asli: **62 lulus, 0 gagal**, sebelum dan sesudah audit. Satu di antaranya (E2E BEI) melewati dirinya sendiri karena sampel tidak ada, jadi nyatanya 61.
- `cargo test -p aiges-data --lib providers::exness`: 19 lulus.
- `aiges-audit secret-scan --ref HEAD`: 406 file, 112 commit, 0 temuan. `roadmap-status`: OK.
- PoC: 14 test baru, semuanya gagal seperti yang diperkirakan, ditambah perintah CLI di Bab 5.

**Tidak dibuktikan:** perilaku server Exness asli, Windows Service dan Credential Manager, perilaku release saat tengah malam UTC, run lebih dari 3 menit, dan isi DB nyata. `aiges-gapcal` hanya dibaca; binary itu punya 0 test.

## 4. PoC/runtime

- **Recorder:** `run_price_recorder` asli dijalankan terhadap server WebSocket lokal. Di Linux credential store tidak ada, jadi dipakai patch sementara (Lampiran A) untuk kredensial dummy, jawaban REST tiruan, dan alamat WS lokal. `recorder_runner.rs` tidak diubah.
- **Daemon:** binary asli dengan `kill -9`, stop file, dan dua proses.
- **`aiges-audit`:** binary asli terhadap repo git sementara dan salinan `docs/roadmap`.
- Tidak ada panggilan ke broker.

## 5. Temuan

Jumlah: 23 (High 6, Medium 12, Low 5).

### AUD-P0-WORKER-01 — Feed yang diam tanpa putus tidak pernah terdeteksi

- **Status:** CONFIRMED · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:772-852`; `crates/data/src/recorder.rs:349` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** NFR-07: kegagalan rekaman saat pasar OPEN tercatat sebagai `GAP`. `RecorderConfig.gap_threshold_seconds = 15` menunjukkan niat itu.
- **Actual:** `gap_threshold_seconds` tidak dibaca di kode mana pun. Timeout baca 500 ms hanya lanjut ke putaran berikutnya. Tidak ada ping dari client.
- **Reproduksi:** Lampiran A + B, test `a_stale_feed_records_gap`: server kirim 3 tick, lalu diam 30 detik.
- **Bukti:** `mode=silent elapsed=30.3s gap_rows=0`, `OK ticks=3 ... gaps=0`, proses keluar sukses.
- **Akar masalah:** Hanya frame `Close`, error, atau akhir stream yang dianggap putus.
- **Dampak:** Koneksi half-open atau provider macet membuat data hilang tanpa jejak, dan recorder terlihat sehat.
- **Usulan fix:** Simpan waktu tick terakhir per instrumen. Bila melewati ambang dan kalender OPEN, catat `GAP` lalu sambung ulang. Tambah ping berkala.
- **Test yang dibutuhkan:** Test loop dengan server lokal yang diam; diam saat CLOSED tidak boleh jadi GAP.

### AUD-P0-WORKER-02 — Gap putus koneksi selalu tercatat sekitar 1 detik, berapa pun lamanya

- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:831-848` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Gap mencakup waktu dari putus sampai tersambung lagi.
- **Actual:** `disc_end` diambil sesudah `sleep(1s)`, sebelum reconnect dicoba. Waktu backoff sesudahnya tidak dicatat.
- **Reproduksi:** Lampiran A + B, test `c_gap_covers_whole_outage`: server mati 12 detik.
- **Bukti:** Satu baris event dengan panjang `1001 ms`; `disconnects=1 reconnects=1 gaps=1`.
- **Akar masalah:** Gap ditutup sebelum koneksi pulih.
- **Dampak:** Konsumen melihat data lengkap padahal ada lubang. Bukti live P0A-01/P0A-10 hanya memakai `--simulate-disconnects`, jadi tidak menangkapnya.
- **Usulan fix:** Buka gap saat putus dan tutup saat tick pertama (atau subscribe berhasil) sesudah reconnect.
- **Test yang dibutuhkan:** Durasi gap >= durasi putus, termasuk beberapa kali gagal connect.

### AUD-P0-WORKER-03 — Recorder berhenti permanen setelah putus jaringan sekitar 1 menit

- **Status:** CONFIRMED · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:722-731` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Recorder 24/7 terus mencoba dan mencatat gap.
- **Actual:** Setiap connect yang gagal dihitung sebagai strike provider. Total backoff 1+2+4+8x6 detik, lalu gagal ke-10 mengembalikan `Err` dan proses selesai.
- **Reproduksi:** Lampiran A + B, test `d_recorder_survives_long_outage` (`duration_sec=150`).
- **Bukti:** `elapsed=58.18s`, `ERR WS strike threshold reached (10/10): ... Connection refused`. Gap yang tercatat tetap 1 detik.
- **Akar masalah:** Ambang strike provider dipakai untuk kegagalan jaringan lokal.
- **Dampak:** Internet mati 1 menit menghentikan rekaman sampai orang menjalankannya lagi. `record-ticks` juga tidak diawasi service (temuan 18).
- **Usulan fix:** Pisahkan strike provider dari error jaringan. Untuk error jaringan: backoff berbatas, tanpa keluar.
- **Test yang dibutuhkan:** Putus lebih dari 60 detik lalu pulih: rekaman lanjut dan gap utuh.

### AUD-P0-WORKER-04 — Restart saat pasar tutup menghapus jejak jam buka yang hilang

- **Status:** CONFIRMED · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:453-456` · **Commit asal:** `41580ec` (#67)
- **Expected:** Interval OPEN yang tidak terekam sejak tick terakhir dicatat sebagai GAP.
- **Actual:** Klasifikasi hanya melihat status pasar pada saat restart. Bila `CLOSED`, tidak ada baris GAP. Startup hanya menulis event CLOSED dengan panjang nol.
- **Reproduksi:** Lampiran C: tick terakhir Senin 10:00, restart Sabtu.
- **Bukti:** `events=0 rows=0`; `4.5 OPEN days without recording left no GAP row`.
- **Akar masalah:** Satu titik waktu dipakai untuk menilai sebuah interval.
- **Dampak:** Crash hari kerja yang baru dipulihkan akhir pekan hilang diam-diam. Test lama `restart_records_reasoned_gap_..._only_when_open` justru mengunci perilaku ini.
- **Usulan fix:** Iris interval [tick terakhir, restart] dengan sesi OPEN di kalender dan catat setiap irisan. Ini juga mencegah akhir pekan ikut dihitung GAP.
- **Test yang dibutuhkan:** Crash OPEN/restart CLOSED; crash Jumat/restart Senin.

### AUD-P0-WORKER-05 — Penolakan subscribe dan pesan rusak diabaikan diam-diam

- **Status:** CONFIRMED (bentuk pesan error server adalah buatan sendiri) · **Kategori:** FUNCTIONAL_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/exness_ws.rs:85-101`; `apps/worker/src/recorder_runner.rs:775` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Subscribe yang ditolak menghasilkan error atau gap.
- **Actual:** Balasan subscribe tidak diperiksa. Pesan tanpa instrument/bid/ask menjadi `IgnoredNonTick`; JSON rusak dan pesan binary dibuang tanpa hitungan.
- **Reproduksi:** Lampiran A + B, test `b_rejected_subscription_is_reported`.
- **Bukti:** `mode=reject elapsed=20.2s gap_rows=0`, `OK ticks=0 ... gaps=0 rejected=0`.
- **Akar masalah:** Tidak ada tunggu ack dan tidak ada penghitung pesan yang diabaikan.
- **Dampak:** Run dengan 0 tick selesai sebagai sukses.
- **Usulan fix:** Tunggu ack dengan `id` yang cocok dan batas waktu. Hitung pesan non-tick dan JSON rusak di summary.
- **Test yang dibutuhkan:** Ack ditolak, ack tidak datang, JSON rusak.

### AUD-P0-WORKER-06 — Connect WS tanpa timeout mengabaikan durasi dan perintah stop

- **Status:** CONFIRMED (durasi); stop lewat trace kode · **Kategori:** RUNTIME_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:709-710`; `apps/worker/src/exness_ws.rs:73` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Recorder berhenti pada `duration_sec` atau saat ada `engine.stop`.
- **Actual:** Selama `connect_async` menggantung, loop tidak memeriksa apa pun.
- **Reproduksi:** Lampiran A + B, test `e_hung_handshake_honours_duration`: server menerima TCP tanpa menjawab.
- **Bukti:** `still blocked in connect after 40s with duration_sec=5`.
- **Akar masalah:** `await` tanpa `tokio::time::timeout`.
- **Dampak:** Recorder hidup tetapi tidak merekam, tanpa gap, dan harus di-kill.
- **Usulan fix:** Bungkus connect dan send dengan timeout; hitung sebagai kegagalan jaringan.
- **Test yang dibutuhkan:** Handshake menggantung; stop saat connect.

### AUD-P0-WORKER-07 — Koneksi yang diterima lalu langsung ditutup diulang tiap detik tanpa backoff

- **Status:** CONFIRMED · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/recorder_runner.rs:719, 830-850` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Backoff membesar sampai koneksi terbukti sehat.
- **Actual:** `ws_strikes = 0` begitu handshake sukses; jeda tetap 1 detik.
- **Reproduksi:** Lampiran A + B, test `f_flapping_connection_backs_off`.
- **Bukti:** `conns=20 gap_rows=20` dalam 20 detik, `reconnects=19`.
- **Akar masalah:** Handshake sukses dianggap sehat.
- **Dampak:** Bisa memicu strike/ban provider dan menambah 1 baris gap per instrumen per detik.
- **Usulan fix:** Reset strike hanya sesudah tick pertama atau koneksi stabil N detik.
- **Test yang dibutuhkan:** Server flap: jarak antar-connect harus naik.

### AUD-P0-WORKER-08 — Refresh kalender harian memakai HTTP blocking di dalam event loop

- **Status:** CONFIRMED untuk panic di build debug (tingkat komponen); dampak di build release SUSPECTED (trace) · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/recorder_runner.rs:693, 887-889` · **Commit asal:** `2301534` (#56)
- **Expected:** Pergantian hari UTC tidak mengganggu rekaman.
- **Actual:** `ExnessBlockingClient` dipanggil langsung di dalam `runtime.block_on`. Pada build debug, reqwest panic. Pada build release, loop berhenti membaca WS selama semua request, sampai 5 percobaan x 25 detik per instrumen.
- **Reproduksi:** Lampiran D, test `blocking_client_inside_recorder_event_loop_does_not_panic`. Loop recorder penuh melewati tengah malam tidak dijalankan.
- **Bukti:** `Cannot drop a runtime in a context where blocking is not allowed`, `panicked=true`.
- **Akar masalah:** Pelanggaran batas async/sync (ADR-030: blocking lewat `spawn_blocking`).
- **Dampak:** Tick yang menunggu di socket mendapat `receive_ts` terlambat, dan koneksi bisa diputus server. Run live lama tidak melewati 00:00 UTC.
- **Usulan fix:** Pindahkan ke `spawn_blocking` dan kirim hasilnya lewat channel.
- **Test yang dibutuhkan:** Panggil refresh di dalam runtime dengan server HTTP lambat; tick tetap terbaca.

### AUD-P0-WORKER-09 — Kegagalan refresh kalender harian ditelan dan tidak diulang

- **Status:** CONFIRMED (trace kode) · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/recorder_runner.rs:889, 915, 239-242` · **Commit asal:** `2301534` (#56)
- **Expected:** F-41: error kalender tercatat di `provider_calendar_errors`.
- **Actual:** `if let Ok(cond)` dan `if let Ok(reloaded)` tanpa cabang error. `last_refresh_day` tetap maju, jadi dicoba lagi besok. `trade_sessions` yang tidak ada juga tidak dicatat.
- **Reproduksi:** Trace: `get_instrument_condition` gagal → closure selesai tanpa `push` → `last_refresh_day = hari ini`.
- **Bukti:** Tidak ada cabang `else` pada baris yang disebut.
- **Akar masalah:** Fix F-41 hanya di jalur startup.
- **Dampak:** Kalender berlaku 14 hari. Bila gagal terus, status diam-diam menjadi `DEFERRED_NO_PROVIDER` dan putus koneksi tidak lagi jadi gap.
- **Usulan fix:** Catat error dan ulangi dengan jeda pada hari yang sama.
- **Test yang dibutuhkan:** Refresh gagal → error tercatat dan percobaan ulang terjadi.

### AUD-P0-WORKER-10 — `engine.stop` yang tertinggal membuat engine langsung mati sesudah restart

- **Status:** CONFIRMED di Linux; akibat pada Windows Service lewat trace · **Kategori:** FAILURE_RECOVERY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/daemon.rs:172, 237`; `service_windows.rs:144, 273-276`; `main.rs:515-527` · **Commit asal:** `dafb2aa` (#42), `60fd3a0` (#44)
- **Expected:** Restart sesudah crash atau reboot menjalankan engine tanpa campur tangan (PoC-02, T0-18).
- **Actual:** Daemon tidak membersihkan `engine.stop` lama saat start. Bila proses mati sesudah stop diminta tetapi sebelum dikonsumsi, start berikutnya keluar dengan kode 0. `stop-daemon` juga membuat file itu saat tidak ada daemon.
- **Reproduksi:** `aiges-worker daemon --data-dir D --poll-ms 8000 &` → `stop-daemon --data-dir D` → `kill -9` → `daemon --data-dir D`. Varian: `stop-daemon` tanpa daemon, `submit-job`, lalu `daemon`.
- **Bukti:** `restart rc=0`, langsung keluar. Varian kedua: `daemon rc=0` dalam 0,04 detik dan job tetap `QUEUED`.
- **Akar masalah:** Permintaan stop tidak terikat ke instance yang sedang berjalan.
- **Dampak:** Shutdown OS saat job panjang (lihat 19) dapat meninggalkan file ini. Setelah boot, service berhenti dengan `NO_ERROR`, sehingga recovery action SCM tidak jalan.
- **Usulan fix:** Sesudah lock didapat, hapus `engine.stop` lama sebelum loop. `stop-daemon` menolak bila lock tidak dipegang. Jalur "stop sebelum Running" di service perlu sinyal di memori.
- **Test yang dibutuhkan:** Stop file lama + start → job tetap diproses.

### AUD-P0-WORKER-11 — Start daemon mengambil alih job CLI yang masih berjalan

- **Status:** CONFIRMED · **Kategori:** CONCURRENCY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/daemon.rs:161`; `runner.rs:1643` (jalur CLI) · **Commit asal:** `28ad582` (#51)
- **Expected:** Recovery hanya menyentuh job yang pemiliknya mati.
- **Actual:** Komentar storage menganggap lock instance menjamin tidak ada pelaksana lain. CLI satu kali tidak mengambil lock itu, jadi job-nya ditandai `TIMED_OUT`.
- **Reproduksi:** Lampiran D, test `daemon_start_does_not_steal_job_of_live_cli` (meniru submit + claim di `run_cli_job`).
- **Bukti:** `status while CLI still runs: TimedOut Some("interrupted by daemon crash with no remaining retry attempts")`.
- **Akar masalah:** CLI menulis DB engine tanpa kepemilikan (juga menyimpang dari ADR-037, satu writer).
- **Dampak:** Hasil CLI ditolak sebagai terlambat, padahal data sudah tertulis; alasan crash yang tercatat salah.
- **Usulan fix:** CLI mengambil `InstanceLock` bila memakai DB engine, atau job menyimpan identitas pemilik.
- **Test yang dibutuhkan:** Daemon start saat CLI berjalan.

### AUD-P0-WORKER-12 — Nomor akun penuh tersimpan permanen di database

- **Status:** CONFIRMED · **Kategori:** SECURITY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/runner.rs:1263`; `crates/data/src/providers/exness/adapter.rs:549, 583`; `client.rs` `fetch_candles_page` · **Commit asal:** `28ad582` (#51)
- **Expected:** Nomor akun selalu di-mask (`masked_account_id`), aturan yang sama dengan F-60.
- **Actual:** `path_and_query` berisi `/accounts/<nomor>/candles` dan dipakai sebagai `RawArtifact.file_name` serta `source_file` karantina.
- **Reproduksi:** Lampiran E.
- **Bukti:** `artifact.file_name = /v1/market-data/accounts/<akun-dummy>/candles?...`
- **Akar masalah:** Path request dipakai langsung sebagai locator.
- **Dampak:** Setiap DB hasil backfill live memuat nomor akun. `raw_artifacts` punya trigger anti-UPDATE/DELETE, jadi tidak bisa dibersihkan biasa. DB nyata tidak diperiksa.
- **Usulan fix:** Bentuk locator tanpa akun atau dengan akun ter-mask. Putuskan migrasi untuk DB lama (perlu cek dampak digest).
- **Test yang dibutuhkan:** Locator tidak memuat nomor akun.

### AUD-P0-WORKER-13 — Pesan error jaringan memuat nomor akun penuh

- **Status:** CONFIRMED · **Kategori:** SECURITY_BUG · **Severity:** Medium · **Prioritas:** P1
- **Lokasi:** `crates/data/src/providers/exness/client.rs:25-26` · **Commit asal:** `28ad582` (#51)
- **Expected:** Error tidak memuat nomor akun.
- **Actual:** `ExnessClientError::Http` menampilkan `reqwest::Error` beserta URL.
- **Reproduksi:** Lampiran D, test `transport_error_does_not_leak_account_number`.
- **Bukti:** `HTTP transport error: error sending request for url (https://127.0.0.1:1/v1/trading/access-point?account_id=<akun-dummy>)`
- **Akar masalah:** `#[error("... {0}")]` pada error reqwest mentah.
- **Dampak:** Setiap gangguan jaringan menulis nomor akun ke stderr dan, lewat `finish_job_result`, ke `jobs.error_message` (bagian ini trace).
- **Usulan fix:** Pakai `err.without_url()` dan tampilkan `operation_id`.
- **Test yang dibutuhkan:** Error send dan body tidak memuat nomor akun.

### AUD-P0-WORKER-14 — `secret-scan` menyatakan bersih untuk file yang tidak dipindai

- **Status:** CONFIRMED · **Kategori:** SECURITY_BUG · **Severity:** High · **Prioritas:** P1
- **Lokasi:** `apps/worker/src/bin/aiges-audit/main.rs:423-429, 437-449, 473-484, 527-533, 537-551` · **Commit asal:** `7fe467f` (#57)
- **Expected:** Isi yang tidak bisa dipindai membuat gate gagal atau dilaporkan.
- **Actual:** Lima jalur lolos: UTF-16/NUL di 4 KB awal; file yang gagal dibaca; nama non-ASCII (dikutip oleh `git ls-files`); `--scan-path` yang tidak ada; baris riwayat yang isinya diawali `++`.
- **Reproduksi:** `printf '<baris kredensial contoh>\n' \| iconv -t UTF-16 > u16.json`, commit, lalu `aiges-audit secret-scan --ref HEAD`. Kontrol UTF-8 memberi `rc=1`.
- **Bukti:** UTF-16: `files_scanned=1 commits_scanned=1 findings=0 rc=0`. Nama `docs/catatan-é.md` dengan `--no-history`: `files_scanned=0 findings=0 rc=0`. Path tidak ada: `rc=0`. Baris `++`: `findings=0 rc=0`. Gagal baca hanya lewat trace.
- **Akar masalah:** Semua kegagalan dianggap "tidak ada temuan"; file yang dilewati tetap dihitung `files_scanned`.
- **Dampak:** Gate NFR-01/A-12 bisa hijau padahal ada secret. UTF-16 nyata di repo ini: F-38 adalah file UTF-16LE dari PowerShell. Saat ini tidak ada file ter-track yang terlewat (406 file, 0 biner, 0 nama terkutip). Untuk nama non-ASCII, pemindaian riwayat di CI masih menangkapnya.
- **Usulan fix:** Pakai `git ls-files -z`; dekode UTF-16; gagal dengan kode 2 untuk file tak terbaca atau path tidak ada; laporkan `files_skipped`; pakai `git log -m` dan parser diff berbasis hunk.
- **Test yang dibutuhkan:** Test `run_secret_scan` dengan repo sementara untuk setiap kasus. Saat ini fungsi itu tidak punya test (M12, M13 lolos).

### AUD-P0-WORKER-15 — Pola kredensial umum tidak terdeteksi

- **Status:** CONFIRMED · **Kategori:** SECURITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/bin/aiges-audit/main.rs:224-308` · **Commit asal:** `7fe467f` (#57)
- **Expected:** Penulisan kredensial yang lazim tertangkap.
- **Actual:** Lolos: `password: X` (YAML), `api_key=X` huruf kecil, `export NAMA=X`, password berisi `(`, baris komentar, seed hex 64 karakter dengan nama bebas, dan kata kunci kedua dalam satu baris JSON.
- **Reproduksi:** `aiges-audit secret-scan --scan-path p.txt` per pola, dengan nilai dummy.
- **Bukti:** Tujuh bentuk di atas memberi `rc=0`. Kontrol `EXN_TRADING_PASSWD=X` dan `$env:X = "..."` memberi `rc=1`.
- **Akar masalah:** Heuristik terlalu sempit: hanya kemunculan pertama kata kunci dan hanya nilai berkutip atau env huruf besar.
- **Dampak:** Secret nyata dapat masuk repo dengan CI hijau.
- **Usulan fix:** Perluas aturan dan periksa semua kemunculan. Tekan false positive lewat allowlist spesifik.
- **Test yang dibutuhkan:** Tabel kasus positif dan negatif.

### AUD-P0-WORKER-16 — `roadmap-status` mematikan aturan Critical bila Bab 4.9 tidak terbaca

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/bin/aiges-audit/roadmap.rs:115, 134-140, 481` · **Commit asal:** `610a9a2` (#60)
- **Expected:** Klasifikasi yang hilang atau salah ketik menjadi error. `batches/README.md:31` menyatakan semua aturan di atasnya dicek CI.
- **Actual:** Nilai risiko yang tidak dikenal dan judul bab yang berubah diabaikan. Tabel batch di STATUS.md tidak dibandingkan dengan header file batch. Aturan kelas C dan dependensi `Selesai` juga tidak dicek.
- **Reproduksi:** Salin `docs/roadmap` dan `docs/reports`. Turunkan P0A-08 ke Low/Paralel/C, lalu (a) ubah `### 4.9` menjadi `### 4.10`, atau (b) tulis `**Critical**` di barisnya.
- **Bukti:** Kontrol (hanya penurunan): 3 error, `rc=1`. Dengan (a) atau (b): `ROADMAP_STATUS_OK rc=0`. Tabel STATUS menulis `Low/Selesai` padahal header `Critical/Draft`: `rc=0`.
- **Akar masalah:** Parser membuang input yang tidak dikenali.
- **Dampak:** Batch Critical dapat berjalan tanpa aturan ketat dengan CI hijau. Kasus lain yang diuji (batch hilang, header salah, laporan hilang, STATUS/ROADMAP kosong) gagal dengan benar.
- **Usulan fix:** Gagal bila Bab 4.9 kosong atau nilai risiko tidak dikenal. Bandingkan tabel batch dengan header.
- **Test yang dibutuhkan:** Dua kasus di atas dan ketidakcocokan tabel.

### AUD-P0-WORKER-17 — Backfill Binance berhenti sebagai sukses setelah satu halaman penuh karantina

- **Status:** CONFIRMED (sumber sintetis bergaya REST) · **Kategori:** DATA_INTEGRITY_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/binance_job.rs:181-197` · **Commit asal:** `4d2156c` (#73)
- **Expected:** Backfill lanjut ke halaman berikutnya atau gagal.
- **Actual:** Bila tidak ada bar valid baru, cursor dilompatkan ke `to_utc + step`.
- **Reproduksi:** Lampiran D, test `binance_backfill_continues_after_fully_quarantined_page`.
- **Bukti:** `calls=2`, `bars_total=2 quarantine_total=2 gap_count_total=0`; 2 bar valid sesudahnya tidak pernah diminta.
- **Akar masalah:** Cursor bergantung pada bar valid, bukan bar yang diterima.
- **Dampak:** Sisa riwayat hilang dengan status sukses, dan checkpoint membuat resume tidak kembali. Pola yang sama terlihat di `runner.rs` (backfill Exness, `_ => to_utc + step_dur`), tidak diuji di sini.
- **Usulan fix:** Majukan cursor dari waktu bar mentah terakhir. Catat rentang yang tidak terisi.
- **Test yang dibutuhkan:** Halaman tengah seluruhnya tidak valid.

### AUD-P0-WORKER-18 — Recorder bukan bagian daemon dan tidak bisa jalan bersamaan dengannya

- **Status:** CONFIRMED · **Kategori:** INTEGRATION_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/recorder_runner.rs:478`; `apps/worker/src/main.rs:583-617` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** A-11: "Price Recorder di engine daemon". ARCHITECTURE 5.2: recorder berjalan terus di engine.
- **Actual:** `record-ticks` adalah perintah terpisah (default 60 detik) yang memakai lock yang sama dengan daemon dan service.
- **Reproduksi:** `daemon --data-dir D &` lalu `record-ticks --data-dir D --active EURUSD`.
- **Bukti:** `another engine instance is already running ... refusing to start a second instance`, `rc=1`.
- **Akar masalah:** Recorder belum dirakit di daemon.
- **Dampak:** Selama service engine hidup, tidak ada rekaman di data dir itu. Alasan `Sebagian` di STATUS tidak menyebut sisa kerja ini.
- **Usulan fix:** Jalankan recorder sebagai task di daemon, atau tulis pembagian prosesnya sebagai keputusan. Tambahkan ke STATUS.
- **Test yang dibutuhkan:** Daemon memproses job sambil merekam.

### AUD-P0-WORKER-19 — Stop dan timeout tidak berlaku selama job berjalan

- **Status:** CONFIRMED · **Kategori:** RUNTIME_BUG · **Severity:** Medium · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/daemon.rs:171-233` · **Commit asal:** `dafb2aa` (#42)
- **Expected:** Permintaan stop dan `timeout_seconds` dihormati saat job berjalan.
- **Actual:** Loop menunggu job selesai. `reap_stale_jobs` hanya jalan di antara job. Stop tidak diteruskan ke checkpoint job.
- **Reproduksi:** Lampiran F: executor tidur 6 detik, `timeout_seconds=1`, stop diminta di awal.
- **Bukti:** Assertion `elapsed < 3s` gagal; test selesai dalam 6,12 detik.
- **Akar masalah:** Satu loop untuk eksekusi dan pengawasan.
- **Dampak:** Job yang macet di antara checkpoint menahan daemon tanpa batas. Shutdown Windows dapat mematikan proses lebih dulu dan memicu temuan 10.
- **Usulan fix:** Tunggu job dengan `select!` bersama sinyal stop. Teruskan stop ke checkpoint sebagai interupsi yang bisa dilanjutkan.
- **Test yang dibutuhkan:** Stop saat job panjang; job tanpa checkpoint.

### AUD-P0-WORKER-20 — `point_digits` yang hilang diganti 5

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/recorder_runner.rs:532-535` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Instrumen tanpa `point_digits` ditolak.
- **Actual:** `unwrap_or(5) as u8`; nilai di atas 255 juga terpotong.
- **Reproduksi:** Lampiran A + B, test `g_missing_point_digits_is_rejected`.
- **Bukti:** Instrumen terdaftar dengan digit `5` tanpa peringatan.
- **Akar masalah:** Default karangan.
- **Dampak:** Harga masih bisa direkonstruksi, tetapi satuan spread dalam point salah (mis. pair JPY 3 digit).
- **Usulan fix:** Tolak bila tidak ada atau di luar rentang.
- **Test yang dibutuhkan:** Hilang, 0, dan 300.

### AUD-P0-WORKER-21 — `submit-job` mencatat semua job sebagai pasar `idx_equity`

- **Status:** CONFIRMED · **Kategori:** DATA_QUALITY_BUG · **Severity:** Low · **Prioritas:** P2
- **Lokasi:** `apps/worker/src/main.rs:784-787` · **Commit asal:** `60fd3a0` (#44)
- **Expected:** Cakupan job sesuai pasar dan instrumennya (FR-BOT-05).
- **Actual:** `market`, `team`, dan `instruments` di-hardcode untuk semua `job_type`.
- **Reproduksi:** `submit-job --job-type backfill_provider_bars` dengan EURUSD, lalu `job-status`.
- **Bukti:** `"market": "idx_equity"`, `"instruments": []`, `"team": "research"`.
- **Akar masalah:** Sisa slice IDX.
- **Dampak:** Provenance job dan report salah. Ini berbeda dari P0B-02-A2, tetapi akan mengganggu gerbang penerimaan P0B-11.
- **Usulan fix:** Turunkan scope dari `job_type` dan params.
- **Test yang dibutuhkan:** Scope untuk forex dan crypto.

### AUD-P0-WORKER-22 — `packaging-audit --strict` lulus untuk folder yang tidak ada

- **Status:** CONFIRMED · **Kategori:** LOGIC_BUG · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `apps/worker/src/bin/aiges-audit/main.rs:437-440, 675-706` · **Commit asal:** `7fe467f` (#57)
- **Expected:** Folder rilis yang tidak ada atau kosong adalah error.
- **Actual:** `read_dir` yang gagal dianggap kosong.
- **Reproduksi:** `aiges-audit packaging-audit --release-dir /nope --target-dir /nope --strict`
- **Bukti:** `allowed_files=0 ... forbidden_items=0`, `rc=0`.
- **Akar masalah:** Error ditelan.
- **Dampak:** Salah ketik path terlihat seperti audit bersih.
- **Usulan fix:** Gagal bila folder tidak ada atau 0 file.
- **Test yang dibutuhkan:** Folder tidak ada dan folder kosong.

### AUD-P0-WORKER-23 — Statistik dan segmen tumbuh tanpa batas pada run panjang

- **Status:** CONFIRMED (trace kode; tidak diukur) · **Kategori:** SCALABILITY_LIMITATION · **Severity:** Low · **Prioritas:** P3
- **Lokasi:** `apps/worker/src/recorder_runner.rs:178-194, 687-691` · **Commit asal:** `b3c6b6c` (#54)
- **Expected:** Memori dan ukuran segmen terbatas untuk rekaman 24/7.
- **Actual:** `intervals_us`, `spreads_pts`, dan `per_sec_counts` tidak pernah dipangkas. `period_tag` dibuat sekali, jadi segmen tidak berganti minggu.
- **Reproduksi:** Trace kode.
- **Bukti:** Tidak ada pemangkasan atau pergantian segmen di loop.
- **Akar masalah:** Statistik dirancang untuk run 60 menit.
- **Dampak:** Pada 7 tick/detik kira-kira 10 MB per hari untuk dua vektor (hitungan, bukan ukur).
- **Usulan fix:** Pakai histogram atau kuantil streaming; ganti segmen per minggu.
- **Test yang dibutuhkan:** Pergantian minggu dengan jam yang diinjeksi.

## 6. Tabel mutasi

16 mutasi, **12 lolos**. Setiap mutasi menjalankan seluruh test `aiges-worker`, kecuali M16. Mutasi yang lolos adalah celah test, bukan bug.

| Mutasi | Hasil | Test penangkap |
|---|---|---|
| M1 daemon: recover_interrupted_running_jobs tidak dipanggil | **SURVIVED** | — |
| M2 daemon: reap_stale_jobs tidak dipanggil | **SURVIVED** | — |
| M3 daemon: stop file tidak dihapus saat berhenti | KILLED | daemon_processes_queue_stops_cleanly_and_refuses_second_instance |
| M4 recorder: verify_demo_account dilepas | **SURVIVED** | — |
| M5 recorder: InstanceLock dilepas | **SURVIVED** | — |
| M6 recorder: gap pada putus WS nyata tidak dicatat | **SURVIVED** | — |
| M7 recorder: flush berbasis waktu di loop dimatikan | **SURVIVED** | — |
| M8 recorder: strike threshold tidak pernah dicapai | **SURVIVED** | — |
| M9 ws: crossed_quote tidak ditolak | KILLED | exness_ws::tests::parses_dual_timestamps_without_local_fallback_and_audits_rejections |
| M10 ws: bid <= 0 tidak ditolak | **SURVIVED** | — |
| M11 ws: epoch ms dibaca salah skala | **SURVIVED** | — |
| M12 audit: riwayat git tidak dipindai | **SURVIVED** | — |
| M13 audit: exit code selalu sukses walau ada temuan | **SURVIVED** | — |
| M14 roadmap: check_summary tidak dipanggil di run() | **SURVIVED** | — |
| M15 binance_job: hentikan backfill setelah halaman pertama | KILLED | runner::binance_job::tests::binance_backfill_crash_resume_continues_from_checkpoint_without_duplicates,runner::binance_job::tests::binance_backfill_is_idempotent_and_digest_identical_across_dbs |
| M16 lock: is_held selalu false saat WouldBlock | KILLED | instance_lock (2 test; dijalankan hanya --lib instance_lock) |

Pola utama: loop `run_price_recorder` dan `run_secret_scan` tidak punya test sama sekali. Test yang ada hanya memeriksa fungsi pembantunya. M1 penting: `recover_interrupted_running_jobs` tidak dipanggil dari test mana pun di repo (`grep`), jadi pemulihan job sesudah crash sama sekali tidak diuji.

## 7. Kepatuhan PRD

| FR | Status | Catatan |
|---|---|---|
| FR-BOT-01 | Sebagian | Registry dan izin non-eksekusi ada (`domain/team.rs`, CLI di `main.rs`) |
| FR-BOT-02, FR-BOT-04 | Sebagian | Belum dipakai di antrean nyata (P0B-02-A2, P0B-11) |
| FR-BOT-05 | Sebagian | Idempotency, retry, dan panic ada; timeout/stop saat job berjalan tidak (19); scope salah (21) |
| FR-PLAT-01 | Sebagian | Headless ada; recorder terpisah dari daemon (18); restart bisa gagal (10) |
| FR-DATA-02 | Sebagian | "Tanpa celah tak terjelaskan" tidak terpenuhi (01, 02, 04) |
| FR-DATA-10 | Sebagian | Tier dan kapasitas ada; `freeze_window` hanya dipakai test; Universe belum ada (sudah tercatat) |
| FR-DATA-11 | Ada untuk format | Lossless dan checksum ada di storage; pergantian segmen tidak ada (23) |
| NFR-01 | Sebagian | Secret di credential store Windows; gate punya lubang (14, 15) |
| NFR-07 | **Tidak terpenuhi** | 01, 02, 04 |
| NFR-08 | Terpenuhi saat ini | Tidak ada listener di kode produksi (`grep`) |

## 8. Kepatuhan ARCHITECTURE

- **Bab 5.1:** lock per data dir sesuai. Recorder belum menjadi bagian proses daemon (18).
- **Bab 5.2:** kontrak job sesuai; pembatalan hanya di checkpoint.
- **Bab 5.3 / ADR-030:** daemon memakai `spawn_blocking` dengan benar. Recorder melanggar (08).
- **ADR-037 (satu writer):** CLI menulis DB engine tanpa lock (11).
- **Bab 5.4 (Clock dapat diinjeksi):** daemon sesuai. Recorder, `exness_ws.rs`, dan `client.rs` memakai `Utc::now()` langsung, sehingga loop sulit diuji.
- **Bab 12.2:** Ed25519 dan discovery sesuai. Tidak ada endpoint order.
- **Bab 14:** Recording dan Fail-closed (data stale) belum terpenuhi (01, 02). `tracing` belum dipakai worker; log service berupa file teks.

## 9. Perbaikan yang dibutuhkan

1. **Recorder (01, 02, 03, 04, 06, 07, 08):** satu batch, dengan loop yang bisa diuji memakai server WS lokal dan jam yang diinjeksi. Kerjakan sebelum rekaman dipakai sebagai bukti atau P0A-08 dimulai.
2. **Daemon (10, 19, 11).**
3. **Nomor akun (12, 13),** termasuk keputusan owner untuk DB lama.
4. **Gate CI (14, 15, 16, 22),** beserta test end-to-end `run_secret_scan`.
5. **Sisanya:** 05, 09, 17, 18, 20, 21, 23.

## 10. Verdict domain

**FAIL.** Tidak ada temuan Critical dan tidak ada jalur order. Alasannya:

- NFR-07 (`REQUIRED`, P0-A) tidak terpenuhi: tiga skenario kehilangan data berbeda tidak tercatat atau tercatat salah.
- Recorder berhenti sendiri sesudah sekitar 1 menit tanpa jaringan.
- Engine bisa tetap mati sesudah restart.
- Gate secret A-12, yang berstatus `Selesai`, dapat hijau untuk file yang tidak dipindai.

Bagian yang kuat: lock instance, isolasi panic, signing, guard demo, dan retry REST.

## Lampiran

### A. Patch sementara untuk PoC recorder (bukan fix)

```diff
diff --git a/apps/worker/src/exness_credentials.rs b/apps/worker/src/exness_credentials.rs
index 07ec4ab..e009a78 100644
--- a/apps/worker/src/exness_credentials.rs
+++ b/apps/worker/src/exness_credentials.rs
@@ -28,6 +28,9 @@ pub fn load_exness_demo_credentials() -> Result<ExnessCredentials, String> {
 
 #[cfg(not(windows))]
 pub fn load_exness_demo_credentials() -> Result<ExnessCredentials, String> {
+    if std::env::var("AUD_POC_WS").is_ok() {
+        return ExnessCredentials::from_encoded_payload(&format!(r#"{{"EXN_APIKEY":"exnsk-test-local","EXN_PRIVATE_KEY":"{}","EXN_DEMO_ACCOUNT_ID":"<akun-dummy>","EXN_DISCOVERY_BASE_URL":"poc.invalid"}}"#, "07".repeat(32))).map_err(|e| e.to_string());
+    }
     Err(
         "Exness credential loading is only implemented for Windows Credential Manager (ADR-035 desktop Windows); headless Linux/macOS secret store is tracked under TO-02"
             .to_string(),
diff --git a/apps/worker/src/exness_ws.rs b/apps/worker/src/exness_ws.rs
index e70a89a..afff82d 100644
--- a/apps/worker/src/exness_ws.rs
+++ b/apps/worker/src/exness_ws.rs
@@ -30,6 +30,7 @@ pub async fn connect_and_subscribe_ticks(
         .replacen("https://", "wss://", 1)
         .trim_end_matches('/')
         .to_string();
+    let ws_base = std::env::var("AUD_POC_WS").unwrap_or(ws_base);
     let full_url = format!("{ws_base}{path}");
 
     let ts_ms = Utc::now().timestamp_millis();
diff --git a/crates/data/src/providers/exness/client.rs b/crates/data/src/providers/exness/client.rs
index 7ed7c93..f1ed8a9 100644
--- a/crates/data/src/providers/exness/client.rs
+++ b/crates/data/src/providers/exness/client.rs
@@ -245,6 +245,18 @@ impl ExnessBlockingClient {
         path_and_query: &str,
         operation_id: &str,
     ) -> Result<(Vec<u8>, serde_json::Value), ExnessClientError> {
+        if std::env::var("AUD_POC_WS").is_ok() {
+            let days = ["Mon","Tue","Wed","Thu","Fri","Sat","Sun"];
+            let ts: Vec<_> = days.iter().map(|d| serde_json::json!({"trade_mode":"enabled","week_start_time":format!("{d}, 00:00:00"),"week_end_time":format!("{d}, 23:59:59")})).collect();
+            let mut v = match operation_id {
+                "getAccessPoint" => serde_json::json!({"access_point":"https://poc.invalid"}),
+                "getAccountDetails" => serde_json::json!({"is_demo":true}),
+                "getLimits" => serde_json::json!({"limits":{"rest":{"global_account_rate":{"limit":15,"window_seconds":1},"methods":[]},"ws":{"strikes":{"threshold":10}}}}),
+                _ => serde_json::json!({"category":"Crypto","trade_mode":"enabled","point_digits":2,"trade_sessions":ts}),
+            };
+            if std::env::var("AUD_POC_NODIGITS").is_ok() { if let Some(o) = v.as_object_mut() { o.remove("point_digits"); } }
+            return Ok((vec![], v));
+        }
         let url = format!("{base_url}{path_and_query}");
         let mut auth_1001_retried = 0u32;
 
```

### B. `apps/worker/tests/aud_rec.rs` (butuh Lampiran A; jalankan dengan `--test-threads=1`)

```rust
//! Runs the REAL run_price_recorder loop against a local scripted WS server.
use std::sync::{atomic::{AtomicU32, Ordering}, Arc};
use std::time::{Duration, Instant};
use aiges_worker::recorder_runner::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{handshake::server::{Request, Response}, Message};

type Conns = Arc<AtomicU32>;
fn server(mode: &'static str) -> (String, Conns) {
    let std_l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = std_l.local_addr().unwrap();
    std_l.set_nonblocking(true).unwrap();
    let conns: Conns = Arc::default();
    let c2 = conns.clone();
    std::thread::spawn(move || tokio::runtime::Runtime::new().unwrap().block_on(async move {
        let mut l = tokio::net::TcpListener::from_std(std_l).unwrap();
        loop {
            let (s, _) = l.accept().await.unwrap();
            let n = c2.fetch_add(1, Ordering::SeqCst) + 1;
            if mode == "hang" { std::mem::forget(s); continue; }
            #[allow(clippy::result_large_err)]
            let cb = |_r: &Request, mut resp: Response| { resp.headers_mut().insert("Sec-WebSocket-Protocol", "exness-ws-protocol".parse().unwrap()); Ok(resp) };
            let mut ws = tokio_tungstenite::accept_hdr_async(s, cb).await.unwrap();
            let _sub = ws.next().await;
            if mode == "flap" { let _ = ws.close(None).await; continue; }
            if mode == "reject" {
                ws.send(Message::Text(r#"{"error":{"code":403,"message":"subscription rejected"}}"#.into())).await.unwrap();
            } else {
                for i in 0..3 { ws.send(Message::Text(format!(r#"{{"tick":{{"instrument":"BTCUSD","timestamp":"2026-12-23T10:00:0{i}Z","bid":100.10,"ask":100.20}}}}"#).into())).await.unwrap(); }
            }
            if mode == "outage" || mode == "dead" {
                if n == 1 {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    drop(ws); drop(l);
                    if mode == "dead" { std::future::pending::<()>().await; }
                    tokio::time::sleep(Duration::from_secs(12)).await;
                    l = tokio::net::TcpListener::bind(addr).await.unwrap();
                    continue;
                }
            }
            std::mem::forget(ws); // silent: no tick, no close
        }
    }));
    (format!("ws://{addr}"), conns)
}
fn run(mode: &'static str, secs: u64) -> (Result<RecorderRunSummary, String>, Duration, std::path::PathBuf, u32) {
    let (url, conns) = server(mode);
    std::env::set_var("AUD_POC_WS", url);
    let dir = tempfile::tempdir().unwrap().keep();
    let t = Instant::now();
    let r = run_price_recorder(RecorderRunParams { data_dir: dir.clone(), db_file: "a.sqlite".into(), active_instruments: vec!["BTCUSD".into()], discovery_instruments: vec![], config: Default::default(), duration_sec: secs, simulate_disconnects: 0, holidays_config: None, summary_out: None });
    let el = t.elapsed();
    let st = aiges_storage::SqliteMarketStore::open(&dir.join("a.sqlite")).unwrap();
    for g in st.load_tick_gap_events().unwrap().iter().take(6) { println!("EVENT {} {} -> {} {}", g.event_kind, g.start_utc, g.end_utc, g.reason); }
    println!("mode={mode} elapsed={el:?} conns={} gap_rows={}", conns.load(Ordering::SeqCst), st.load_tick_gap_events().unwrap().len());
    match &r { Ok(s) => println!("OK ticks={} disconnects={} reconnects={} gaps={} rejected={} reg={:?}", s.ticks_recorded_per_instrument["BTCUSD"].total_ticks, s.disconnects_total, s.reconnects_succeeded, s.gap_events_recorded, s.ticks_rejected_total, s.registered_instruments), Err(e) => println!("ERR {e}") }
    let c = conns.load(Ordering::SeqCst);
    (r, el, dir, c)
}
#[test] fn a_stale_feed_records_gap() { let (r, ..) = run("silent", 30); assert!(r.unwrap().gap_events_recorded > 0, "28s silence while OPEN (gap_threshold_seconds=15) left no GAP"); }
#[test] fn b_rejected_subscription_is_reported() { let (r, ..) = run("reject", 20); let s = r; assert!(s.is_err() || s.unwrap().gap_events_recorded > 0, "subscription rejected -> clean success, 0 ticks, no gap"); }
#[test] fn c_gap_covers_whole_outage() {
    let (r, _, dir, _) = run("outage", 30); r.unwrap();
    let st = aiges_storage::SqliteMarketStore::open(&dir.join("a.sqlite")).unwrap();
    let tot: i64 = st.load_tick_gap_events().unwrap().iter().map(|g| { let p = |s: &str| aiges_domain::utc_from_text(s).unwrap(); (p(&g.end_utc) - p(&g.start_utc)).num_milliseconds() }).sum();
    println!("recorded gap total ms = {tot}"); assert!(tot >= 11_000, "12s outage recorded as {tot} ms"); }
#[test] fn d_recorder_survives_long_outage() { let (r, el, ..) = run("dead", 150); assert!(r.is_ok(), "recorder exited after {el:?}"); }
#[test] fn e_hung_handshake_honours_duration() { let (tx, rx) = std::sync::mpsc::channel(); std::thread::spawn(move || { let r = run("hang", 5); let _ = tx.send(r.1); }); let r = rx.recv_timeout(Duration::from_secs(40)); assert!(r.is_ok(), "still blocked in connect after 40s with duration_sec=5"); }
#[test] fn f_flapping_connection_backs_off() { let (_r, _, _, c) = run("flap", 20); println!("connections in 20s = {c}"); assert!(c <= 8, "no backoff/strike: {c} connections in 20s"); }
#[test] fn g_missing_point_digits_is_rejected() { std::env::set_var("AUD_POC_NODIGITS", "1"); let (r, ..) = run("silent", 5); std::env::remove_var("AUD_POC_NODIGITS"); assert!(r.is_err(), "missing point_digits silently became 5"); }
```

### C. `apps/worker/tests/aud_gap.rs`

```rust
use aiges_data::recorder::*;
use aiges_domain::utc_from_text as u;
use aiges_storage::{SqliteMarketStore, StoredTick};
use aiges_worker::recorder_runner::record_restart_gaps;
// Crash Mon 10:00 while OPEN; restart Sat while CLOSED: the lost open hours must still be recorded.
#[test]
fn crash_while_open_restart_while_closed_records_lost_interval() {
    let d = tempfile::tempdir().unwrap();
    let mut st = SqliteMarketStore::open(&d.path().join("a.sqlite")).unwrap();
    let cal = parse_exness_trade_sessions_to_calendar("EURUSD", &serde_json::json!([{"trade_mode":"enabled","week_start_time":"Mon, 00:00:00","week_end_time":"Fri, 21:59:59"}]), u("2026-12-21T00:00:00Z").unwrap(), 14, None).unwrap();
    let last = u("2026-12-21T10:00:00Z").unwrap().timestamp_micros();
    let seg = d.path().join("ticks");
    st.append_tick_frame(&seg, "EURUSD-p", "EURUSD", "active", "live_forex_major", 5, &[StoredTick { receive_ts_us: last, event_ts_us: None, bid_pts: 1, ask_pts: 2 }]).unwrap();
    let e = WatchlistEntry { instrument: "EURUSD".into(), tier: RecordingTier::Active, asset_class: InstrumentAssetClass::ForexMajor, data_label: "live_forex_major".into(), point_digits: 5 };
    let n = record_restart_gaps(&mut st, &seg, &[e], u("2026-12-26T10:00:00Z").unwrap(), &[cal], 5000).unwrap();
    println!("events={} rows={}", n, st.load_tick_gap_events().unwrap().len());
    assert_eq!(n, 1, "~4.5 OPEN days without recording left no GAP row");
}
```

### D. `apps/worker/tests/aud_poc.rs`

```rust
use std::sync::atomic::{AtomicUsize, Ordering};
use aiges_data::providers::binance::*;
use aiges_data::providers::exness::{ExnessBlockingClient, ExnessCredentials};
use aiges_domain::*;
use aiges_storage::SqliteMarketStore;
use aiges_worker::runner::{binance_job::run_binance_backfill_with_source, BackfillProviderBarsParams};
use rust_decimal_macros::dec;

fn creds(url: &str) -> ExnessCredentials {
    let mut m = std::collections::HashMap::new();
    m.insert("EXN_APIKEY".to_string(), "exnsk-test-local".to_string());
    m.insert("EXN_PRIVATE_KEY".to_string(), "07".repeat(32));
    m.insert("EXN_DEMO_ACCOUNT_ID".to_string(), "<akun-dummy>".to_string());
    m.insert("EXN_DISCOVERY_BASE_URL".to_string(), url.to_string());
    ExnessCredentials::from_map(&m).unwrap()
}

// transport error text must not contain the full account number
#[test]
fn transport_error_does_not_leak_account_number() {
    let mut c = ExnessBlockingClient::new(creds("https://127.0.0.1:1")).unwrap();
    let e = c.discover_access_point().unwrap_err().to_string();
    println!("ERR: {e}");
    assert!(!e.contains("<akun-dummy>"), "leaked");
}

// recorder does the daily refresh with the blocking client inside runtime.block_on
#[test]
fn blocking_client_inside_recorder_event_loop_does_not_panic() {
    let mut c = ExnessBlockingClient::new(creds("https://127.0.0.1:1")).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let t = std::time::Instant::now();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rt.block_on(async { c.discover_access_point().map_err(|e| e.to_string()) })
    }));
    println!("elapsed {:?} panicked={}", t.elapsed(), r.is_err());
    assert!(r.is_ok(), "panicked inside runtime");
}

fn job(store: &mut SqliteMarketStore, p: &BackfillProviderBarsParams, now: chrono::DateTime<chrono::Utc>) -> JobContract {
    let nj = NewJob { job_type: JobType::BackfillProviderBars,
        scope: JobScope { market: "crypto".into(), instruments: vec![], team: "d".into(), role: "b".into(), priority: 0, priority_reason: "t".into(), requester: "t".into() },
        input_refs: vec!["x".into()], idempotency_key: "k".into(), payload: serde_json::to_value(p).unwrap(),
        scheduled_at: None, deadline: None, timeout_seconds: 300, max_attempts: 1 };
    let s = store.submit_job(&nj, now).unwrap();
    store.claim_job(&s.job.job_id, now).unwrap().unwrap()
}

struct Src { pages: Vec<Vec<KlineBar>>, calls: AtomicUsize }
impl BinanceKlineSource for Src {
    fn fetch_klines_page(&self, _s: &str, _i: &str, start: i64, limit: u32) -> Result<BinanceKlinePage, BinanceClientError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        // behaves like the REST endpoint: next `limit` bars at/after start
        let bars: Vec<_> = self.pages.concat().into_iter().filter(|b| b.open_time_ms >= start).take(limit as usize).collect();
        Ok(BinanceKlinePage { source_locator: format!("f://{start}"), source_kind: BinanceSourceKind::RestKlines, raw_bytes: format!("p{start}").into_bytes(), bars, requests_made: 1, rate_limit_429_count: 0 })
    }
}
fn k(ms: i64, bad: bool) -> KlineBar {
    KlineBar { open_time_ms: ms, open: dec!(100), high: if bad { dec!(90) } else { dec!(100) }, low: dec!(100), close: dec!(100), volume: dec!(1), close_time_ms: ms + 3_599_999, quote_volume: dec!(1), trade_count: 1 }
}

// one fully quarantined page must not end the backfill as SUCCESS
#[test]
fn binance_backfill_continues_after_fully_quarantined_page() {
    let t0 = utc_from_text("2026-12-20T00:00:00Z").unwrap().timestamp_millis();
    let h = 3_600_000;
    let src = Src { pages: vec![vec![k(t0, false), k(t0 + h, false)], vec![k(t0 + 2 * h, true), k(t0 + 3 * h, true)], vec![k(t0 + 4 * h, false), k(t0 + 5 * h, false)]], calls: AtomicUsize::new(0) };
    let p = BackfillProviderBarsParams { provider: "binance".into(), instrument: "BTCUSDT".into(), timeframe: "1h".into(), from: "2026-12-20T00:00:00Z".into(), to: "2026-12-20T05:00:00Z".into(), count_per_page: 2 };
    let clock = FixedClock::new(utc_from_text("2026-12-22T00:00:00Z").unwrap());
    let mut st = SqliteMarketStore::open_in_memory().unwrap();
    let j = job(&mut st, &p, clock.now());
    let r = run_binance_backfill_with_source(&j, &mut st, &clock, &p, &src, DataOriginClass::SyntheticFixture);
    let out = r.expect("job reports success");
    println!("calls={} findings={:#?}", src.calls.load(Ordering::SeqCst), out.report.findings);
    let reg = binance_spot_registration("BTCUSDT").unwrap();
    let s = st.intraday_bars_summary(&reg.listing.listing_id, "BTCUSDT", "H1").unwrap();
    assert_eq!(s.observation_rows_total, 4, "bars 04:00 and 05:00 were never fetched");
}

// daemon startup recovery must not take over a job another live process (CLI) is running
#[test]
fn daemon_start_does_not_steal_job_of_live_cli() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    let clock = aiges_worker::clock::SystemClock;
    let p = BackfillProviderBarsParams { provider: "binance".into(), instrument: "BTCUSDT".into(), timeframe: "1h".into(), from: "2026-12-20T00:00:00Z".into(), to: "2026-12-20T05:00:00Z".into(), count_per_page: 2 };
    // exactly what runner::run_cli_job does before executing (submit + claim, max_attempts=1), no InstanceLock taken
    let mut cli = SqliteMarketStore::open(&db).unwrap();
    let j = job(&mut cli, &p, clock.now());
    let mut d = std::process::Command::new(env!("CARGO_BIN_EXE_aiges-worker")).args(["daemon", "--poll-ms", "50", "--data-dir"]).arg(dir.path()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let s = cli.get_job(&j.job_id).unwrap().unwrap();
    println!("status while CLI still runs: {:?} {:?}", s.status, s.error_message);
    aiges_worker::daemon::request_stop(dir.path()).unwrap();
    d.wait().unwrap();
    assert_eq!(s.status, JobStatus::Running);
}
```

### E. Test di `mod tests` `crates/data/src/providers/exness/client.rs`

```rust
#[test]
fn aud_artifact_locator_has_no_account_number() {
    let body = r#"{"candles":[]}"#;
    let r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).into_bytes();
    let (base, _c, h) = spawn_scripted_server(vec![r]);
    let mut c = test_client();
    c.access_point = Some(base);
    let page = c.fetch_candles_page("EURUSD", "H1", "2026-01-01T00:00:00Z", 10).unwrap();
    h.join().unwrap();
    let reg = crate::providers::exness::exness_forex_registration("EURUSD").unwrap();
    let n = crate::providers::exness::normalize_and_validate_exness_page(&reg, "H1", &page.path_and_query, &page.raw_bytes, &page.json, aiges_domain::DataOriginClass::ReconstructedHistorical, Utc::now(), &mut Default::default(), &mut None).unwrap();
    println!("artifact.file_name = {}", n.artifact.file_name);
    assert!(!n.artifact.file_name.contains("<akun-dummy>"));
}
```

### F. Test di `mod tests` `apps/worker/src/daemon.rs`

```rust
#[test]
fn aud_stop_request_is_seen_while_job_runs() {
    let dir = tempfile::tempdir().unwrap();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let mut store = SqliteMarketStore::open(&dir.path().join("a.sqlite")).unwrap();
    let nj = NewJob { job_type: JobType::VerifyReproducibility, scope: JobScope { market: "t".into(), instruments: vec![], team: "t".into(), role: "t".into(), priority: 0, priority_reason: "t".into(), requester: "t".into() },
        input_refs: vec![], idempotency_key: "k".into(), payload: serde_json::json!({"dir":"x"}), scheduled_at: None, deadline: None, timeout_seconds: 1, max_attempts: 1 };
    store.submit_job(&nj, clock.now()).unwrap();
    let d2 = dir.path().to_path_buf();
    let ex: JobExecutor = Arc::new(move |_j, _s, _c| { request_stop(&d2).unwrap(); std::thread::sleep(Duration::from_secs(6)); Err(JobExecutionError::Failed { class: ErrorClass::Permanent, message: "x".into() }) });
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let t = std::time::Instant::now();
    rt.block_on(daemon_loop_with_executor(store, clock, dir.path().to_path_buf(), 10, &|_| {}, ex)).unwrap();
    assert!(t.elapsed() < Duration::from_secs(3));
}
```
