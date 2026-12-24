**PR #83: MERGE** (`b5e706a4`). Tidak ada blocker. Syarat biasa tetap berlaku: 4 job CI hijau, termasuk Windows.

**Fase P0: BLOCKED** (usulan). Bug Critical/High temuan audit ini sudah benar-benar diperbaiki, tetapi gerbang milestone belum dijalankan dan beberapa keputusan owner belum ada.

Tanggal: 24 Des 2026. Baseline `4d2156c`. Pemeriksa tidak menulis kode atau dokumen ini. Linux saja, tanpa jaringan ke provider.

# 1. PR #83

| Yang dicek | Hasil |
|---|---|
| Awal gap | Benar. Gap mulai dari tick terakhir feed, atau dari saat terakhir semua pasar tutup |
| Feed diam diganti | Benar. Berlaku di semua status, kecuali semua pasar tutup |
| Loop sambung ulang | Tidak ada loop cepat (baca kode). Hitungan diam mulai lagi dari koneksi baru, jadi paling cepat satu kali per 300 detik. Pasar sepi berstatus `deferred` akan disambung ulang sekitar 12 kali per jam |
| Tick hilang | Tidak ditemukan jalur baru. Provider yang tidak membalas ping tidak diputus sebelum batas diam |
| Gap ganda | Tidak ditemukan. Satu outage tetap satu catatan sampai tick berikutnya |
| Test migrasi 0009 | Kini menangkap kolom yang hilang |
| `ENGINE_VERSION` v0.2.0 | Tidak ada kode, test, atau config yang butuh nilai lama. `signal_id` ikut berubah, dan itu benar. Tiga file bukti lama di `research/p0-c/` tetap menulis v0.1.0 karena memang hasil lama |
| Dokumen | 35 file Markdown yang berubah sejak baseline: 0 link rusak. Angka STATUS cocok (dicek `roadmap-status`). Empat ketidakcocokan ada di Bab 7 (N2-N5), tidak menahan merge |
| Laporan verifikator | Lima salinan di `verifikasi/` sama persis dengan aslinya |

Mutasi untuk PR ini: 5 dari 5 tertangkap.

| Mutasi | Test yang gagal |
|---|---|
| Feed diam hanya diganti saat status `GAP` | `a_silent_feed_is_replaced_without_calendar_and_without_pongs` |
| Pong dihitung sebagai tanda feed hidup | `a_gap_starts_at_the_last_tick_even_if_pings_were_answered` |
| Provider tanpa pong diputus | `a_quiet_provider_without_pongs_keeps_its_connection` |
| Pasar tutup ikut diputus | `silence_while_closed_is_not_a_gap` |
| Migrasi membuang `availability_note` | `migration_0009_keeps_every_row_of_a_populated_0008_database` |

# 2. Temuan Critical dan High

Registry baru berisi 1 Critical dan 24 High: 24 `RESOLVED`, 1 `ACCEPTED_LIMITATION`. Kolom "Cara cek":

- **Ulang:** jalur gagal aslinya saya jalankan lagi, dan sekarang benar.
- **Mutasi:** fix saya balik, dan test gagal.
- **Baca:** kode dibaca dan test penjaganya lulus di run ini.

| ID | Status | Test penjaga atau bukti | Cara cek |
|---|---|---|---|
| SAKSI-01 (Critical) | Selesai | `job_fills_take_profit_stop_loss_and_unfilled_and_writes_the_ledger`. Job nyata: 3 kandidat, 1 TP, 1 SL, 1 tidak terisi | Ulang |
| SAKSI-02 | Selesai | `aud_saksi_02_gap_through_entry_and_sl_on_the_fill_bar_is_a_loss`. Long dan short kini rugi 800.000 | Ulang |
| SAKSI-03 | Selesai | `aud_saksi_03_*` (3 test) | Ulang, mutasi |
| SAKSI-04, STORAGE-01 | Selesai | `second_run_with_other_equity_keeps_the_decisions_of_the_first_ledger` | Mutasi |
| STORAGE-02 | Selesai | `scan_detects_frames_lost_at_a_frame_boundary_empty_and_missing_files`. File dipotong dan file 0 byte: keduanya terdeteksi | Ulang, mutasi |
| STORAGE-03 | Selesai | `intraday_revision_is_recorded_and_read_from_the_time_it_was_received` | Ulang, mutasi |
| STORAGE-04 | Selesai | `correction_received_after_the_decision_does_not_change_the_decision` | Mutasi. Test storage sendiri tidak menangkapnya, test job menangkap (N6) |
| STORAGE-05 | Selesai | `intraday_round_trip_keeps_every_timestamp_and_field` | Baca |
| DATA-01 | Selesai | `float_noise_snaps_to_point_digits_and_equal_prices_are_not_crossed` | Ulang |
| DATA-02 | Selesai | `running_candle_is_counted_and_skipped_until_exact_period_end` | Ulang, mutasi |
| DATA-03 | Selesai | `exness_backfill_continues_after_fully_quarantined_page`, `exness_empty_answer_for_open_range_fails_and_keeps_cursor` | Baca |
| DATA-05 | Selesai | `crypto_gap_on_saturday_or_christmas_is_gap` | Baca |
| WORKER-01 | Selesai | `silent_feed_while_open_is_a_gap_and_reconnects` | Baca, mutasi PR #83 |
| WORKER-02 | Selesai | `outage_longer_than_the_strike_threshold_is_survived_and_fully_recorded` | Mutasi |
| WORKER-03 | Selesai | Test yang sama, dan `rejected_handshakes_pause_at_the_strike_threshold_but_never_exit` | Baca |
| WORKER-04 | Selesai | `restart_over_a_weekend_and_without_calendar_is_recorded_per_open_interval` | Baca |
| WORKER-10 | Selesai | `stale_stop_file_does_not_end_a_restarted_daemon`. Binary nyata: stop, `kill -9`, start lagi, engine tetap hidup | Ulang, mutasi |
| WORKER-14 | Selesai | Binary nyata: file UTF-16 dan nama non-ASCII ditemukan (rc=1), path yang tidak ada ditolak (rc=2) | Ulang |
| WORKER-24 | Selesai | `a_quiet_provider_without_pongs_keeps_its_connection` | Mutasi. Ukuran 540 detik milik pembuat tidak diulang |
| RESEARCH-01 | Selesai | `derived_metrics_ignore_bars_not_yet_available_at_decision_time`, `market_context_ignores_future_or_not_yet_available_bars` | Ulang, mutasi |
| RISK-01 | Selesai | `aud_daily_stops_latch_until_the_next_trading_day` | Ulang, mutasi |
| KONTRAK-01 | Selesai | Aturan ada di AUDIT.md Bab 1 | Baca |
| KONTRAK-02 | Selesai, dengan 4 pengecualian | `finished_critical_or_high_batch_needs_an_audit_report` | Baca |
| P0A-10-F4 | Keterbatasan diterima | Keputusan owner K-15 di ROADMAP | Baca |
| **P0B-02-A2** (High, entri lama) | **Masih Open** | Gerbang penerimaan job belum dipanggil jalur nyata. Menunggu P0B-11 | Baca |

P0B-02-A2 penting untuk verdict. Bug High hanya boleh ditunda dengan keputusan owner, dan keputusan itu tidak ada di registry.

`P0A-03-F1` (High, entri lama) sama dengan DATA-01. Kodenya sudah benar, tetapi digest baru dari ingest ulang belum ada.

# 3. Sampel Medium

Semua test di bawah lulus di run ini.

| ID | Hasil | Bukti |
|---|---|---|
| DATA-04 | Selesai | `binance_daily_archive_gap_does_not_skip_rest_of_month` |
| DATA-07, WORKER-12, WORKER-13 | Selesai | `candle_page_locator_masks_account_number`, `client_errors_never_contain_account_number` |
| DATA-11 | Selesai | `http_418_and_long_retry_after_stop_without_retry` |
| STORAGE-07 | Selesai | `append_only_tables_refuse_update_delete_and_replace`; pragma dipasang di `lib.rs:165` |
| STORAGE-09 | Selesai | `one_ledger_entry_protects_every_segment_it_references` |
| STORAGE-11 | Selesai | `accepted_cancellation_survives_crash_recovery` |
| STORAGE-13 | Selesai | `read_then_write_waits_for_another_writer_instead_of_failing` |
| RESEARCH-02 | Selesai | Loader dibaca; `venue_holidays_config_rejects_empty_list_and_other_venue` |
| RESEARCH-07 | Selesai | `gap_profile_v2_rejects_zero_gap_future_data_and_duplicates` |
| RESEARCH-09 | Selesai | `event_before_issued_at_is_rejected_and_recorded` |
| RISK-03 | Selesai | Kode dibaca; `aud_open_positions_use_their_own_cost_model` |
| RISK-04, RISK-05 | Selesai | `aud_forex_without_base_currency_fails_closed`, `aud_stale_snapshots_and_quotes_halt` |
| SAKSI-05, 06, 07, 08, 09 | Selesai | Reproduksi asli dijalankan ulang. Data kosong kini menjadi error |
| WORKER-26, WORKER-27 | Selesai | `holidays_stay_closed_for_majors_and_crosses_after_the_daily_refresh`, `repeated_restarts_record_each_hour_once` |

Sebelas Medium berstatus `DEFERRED`. Belum ada satu pun yang tercatat diterima owner.

# 4. Integrasi

| Rantai | Hasil |
|---|---|
| Data ke storage ke baca as-of | **Lulus.** Noise hilang, bar berjalan tidak disimpan, dan kiriman ulang tanpa noise tidak dianggap koreksi. Revisi hanya terlihat sejak waktu diterima |
| Storage ke research | **Lulus** untuk bar harian. Kedua job membaca data as-of `decision_time`, lalu research menyaring lagi |
| Job SAKSI penuh | **Lulus** di data sintetis. Replay cocok, ledger 6 baris, 0 yatim |
| Risk dan stop/biaya | Aturan bekerja di modul. Risk universal B-04 **belum dipanggil** jalur produksi (RISK-16) |
| Config libur ke recorder | **Lulus.** 25 Des dan 1 Jan tutup, juga untuk EURGBP. Mulai 26 Maret 2027 menjadi `deferred` |
| Config libur ke research | **Tidak tersambung** untuk instrumen Exness (N1) |
| Bar H1 Exness ke research | Belum ada pemakai. Hanya `aiges-gapcal` yang membaca bar intraday |

**Keamanan:** tidak ada kemunduran.

- Tidak ada panggilan POST, PUT, atau DELETE ke provider di `crates/` dan `apps/`.
- Penjaga akun demo masih dipanggil di recorder dan di backfill. Penjaga di recorder belum punya test (WORKER-30).
- Secret scan 0 temuan.
- `docs/PRD.md` tidak berubah. ARCHITECTURE hanya berubah satu rujukan versi.
- RULES berubah pada rujukan versi dan batas Bab 9.3 butir 2.
- Di `config/`, hanya config libur yang berubah: versi, komentar, dan jendela berlaku. Tidak ada ambang atau strategi yang berubah.

# 5. Gate

| Gate | Hasil |
|---|---|
| `cargo fmt --check` | Lulus |
| `cargo clippy --workspace --all-targets -D warnings` | Lulus |
| `cargo test --workspace --locked` | 504 lulus, 0 gagal, 1 diabaikan. Test BEI nyata melewati diri sendiri karena sampel tidak ada, jadi ikut terhitung lulus |
| Suite Python SAKSI | 38 lulus, self-check OK, fixture tidak berubah. Memakai Python 3.13; CI memakai 3.11 |
| `secret-scan --ref HEAD` | 438 file, 122 commit, 0 temuan |
| `roadmap-status` | OK |

Total mutasi yang sah: 15, semuanya tertangkap. Satu mutan lain dibuang karena SQL-nya rusak.

# 6. Verdict

Menurut AUDIT.md Bab 8, `PASS` dan `PASS WITH LIMITATIONS` tidak sah untuk domain mana pun saat ini: ada gate wajib yang belum lulus, atau keterbatasan yang belum diterima owner.

| Domain | Verdict | Alasan |
|---|---|---|
| DATA | **BLOCKED** | CFD saham US mati di provider dan pengganti K-7 belum dipilih. Ingest ulang untuk digest forex juga belum dijalankan |
| STORAGE | **INCONCLUSIVE** | Semua High selesai. Upgrade DB asli, listrik padam, dan Windows belum diuji; item tertunda belum diterima owner |
| WORKER | **INCONCLUSIVE** | P0B-02-A2 (High) masih Open. Recorder baru belum pernah berjalan live, dan PoC-02 langkah a-e belum dijalankan |
| RESEARCH | **INCONCLUSIVE** | Strategi awal belum dikunci (OD-17), gerbang P0-B belum dijalankan, N1 terbuka |
| RISK | **INCONCLUSIVE** | Modul benar, tetapi belum dipakai jalur produksi. RISK-15 dan RISK-16 belum diterima owner |
| SAKSI | **INCONCLUSIVE** | Job berjalan benar di data sintetis. C-01 s.d. C-06 belum mulai, dan simulator Rust belum dicocokkan dengan suite acuan |
| KONTRAK | **INCONCLUSIVE** | Aturan sudah benar. Empat pengecualian file audit belum diterima owner, dan verdict PR #74 tidak tersimpan di repo |

**Fase P0: BLOCKED.** Gerbang P0-A belum lulus, dan P0-B sampai P0-D menunggu gerbang sebelumnya.

Yang dibutuhkan dari owner:

1. Pengganti K-7 untuk kelas saham.
2. OD-17 (strategi awal), OD-06 (sumber kalender), dan OD-08 (ambang statistik).
3. P0B-02-A2: dikerjakan sekarang atau ditunda resmi.
4. Jendela config libur sampai 25 Maret 2027.
5. Daftar item `DEFERRED` dan empat pengecualian file audit: diterima atau tidak.

# 7. Temuan baru

| ID | Severity | Temuan | Lokasi | Usulan |
|---|---|---|---|---|
| N1 | Medium | Listing Exness memakai venue `EXNESS_OTC`, sedangkan kalender recorder memakai `EXNESS:<simbol>`. Pada 25 Des, Market Clock untuk listing itu menjawab `deferred`, bukan tutup. Event Gate lalu memberi `WARNING`, bukan `LOCKOUT`. Terbukti lewat probe. Masalah lama dan belum berdampak, karena research belum memakai listing Exness | `crates/data/src/providers/exness/adapter.rs:38`, `crates/data/src/recorder.rs:36`, `crates/risk-event/src/lib.rs:441` | Catat di registry; perbaiki sebelum B-05 atau B-02 |
| N2 | Medium | STATUS menulis cek ulang konektor 24 Des menemukan **semua** saham US mati. Bukti di repo bertanggal 23 Des dan hanya mengecek AAPL dan NVDA. Kesimpulannya masih didukung P0A-04 (103 dari 103) | `docs/roadmap/STATUS.md:228`, `docs/reports/phase-audit/P0/bukti-konektor-exness.md` | Perbaiki kalimat atau tambah buktinya |
| N3 | Low | Batch P0A-03 ditandai `Selesai`, padahal syaratnya sendiri "Semua gate PASS" dan Gate E tertulis FAIL. AUDIT.md Bab 5 membolehkan status itu sesudah merge, jadi dua aturan bertentangan. Status task A-07 tetap jujur (`Sebagian`) | `docs/roadmap/batches/P0A-03-a07-crypto-adapter.md:6` dan Bab 7 | Tulis pengecualiannya di batch |
| N4 | Low | ROADMAP kini menulis P0-A berjalan, tetapi file milestone masih `NOT STARTED` | `docs/roadmap/milestones/P0-A_DATA_FOUNDATION.md:6` | Selaraskan |
| N5 | Low | ROADMAP Bab 1 menyebut verdict audit fase sudah ada di `phase-audit/P0/`, padahal `99-verdict.md` belum dibuat. Baris A-11 juga masih menulis batch P0A-10 `Review` | `docs/roadmap/ROADMAP.md:27-40`, `:161`; `docs/roadmap/STATUS.md:236` | Selesaikan bersama `99-verdict.md` |
| N6 | Low | Test storage tidak menangkap hilangnya aturan "koreksi berlaku sejak diterima" untuk bar harian, karena data test selalu punya `available_at` yang sama. Test job menangkapnya | `crates/storage/src/integrity_tests.rs:425` | Tambah kasus tanpa `available_at` |
| N7 | Low | Beberapa sisa dari verifikator belum ada di registry, misalnya STORAGE N5 (perlindungan `REPLACE` hanya per koneksi) dan WORKER R3 (provider yang berhenti membalas ping) | `docs/reports/bug_finding.md` | Tambahkan |

# 8. Yang tidak dibuktikan

- Windows dan status CI PR #83.
- Server Exness asli: balasan ping, jam libur, dan harga saat subscribe.
- Rekaman live dengan kode baru, dan run beberapa hari.
- Listrik padam, disk penuh, dan upgrade salinan DB owner.
- Isi komentar PR yang dirujuk registry. GitHub tidak dibuka.
- Tidak semua High dijalankan ulang; lihat kolom "Cara cek". Medium di luar sampel tidak dicek.

