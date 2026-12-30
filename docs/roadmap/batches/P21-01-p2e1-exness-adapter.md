# Batch P21-01 — P2-E1 adapter eksekusi Exness Trader API + contract test

| Field | Nilai |
|---|---|
| ID | P21-01 |
| Status | Selesai |
| Task | P2-E1 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | Cargo.toml, Cargo.lock, crates/data/src/providers/exness/, crates/execution/, docs/roadmap/batches/P21-01-p2e1-exness-adapter.md, docs/reports/P21-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p21-01-p2e1-exness-adapter |
| Laporan | docs/reports/P21-01.md |

Prioritas: P2 jalur eksekusi · Kesulitan: Tinggi · Model kelas A: ditentukan owner

Aturan kerja umum: [`README.md`](README.md) Bab 5. Batch ini hanya menambah yang spesifik.

> **Status Review.** Lead membuka batch Draft ini untuk rilis 12 Jan 2027 dengan wewenang yang didelegasikan owner; PoC-05 dan F-14 tetap `Sebagian`. Hanya akun demo; tidak ada jalur order produksi. Merge oleh lead sesudah audit independen (Critical).

## 1. MVP

- **Peran:** Rust engineer klien API trading (penandatanganan request, idempotensi, status order tidak pasti).
- **Masalah / tujuan:** P2-E1 adapter eksekusi Exness Trader API + contract test. Isi task dan acceptance ada di ROADMAP (P2-E1) dan PRD (§2); tidak disalin ke sini.
- **Deliverable:** crate `aiges-execution` berisi trait `ExecutionAdapter` dan `ExnessExecutionAdapter`; transport mutasi bertanda tangan satu percobaan sebagai modul privat `pub(crate)` di `aiges-execution`; bukti terhadap server HTTPS tiruan; berkas uji demo yang hanya ditulis dan di-compile.
- **Kriteria terima:** acceptance setiap requirement di §2 terbukti, ditambah syarat Selesai di [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md).
- **Dependensi:** P1-E5, PoC-05 (PoC-05 tetap `Sebagian`; lihat catatan rilis lead).
- **Keputusan owner yang dibutuhkan:** OD-10, OD-23 (protective order); batch dibuka dengan wewenang owner yang didelegasikan ke lead.

## 2. Wajib dibaca

- PRD: FR-BOT-17, FR-BOT-22, FR-BOT-29, FR-RISK-10, FR-RISK-21
- ARCHITECTURE: ARCHITECTURE Bab 12 (12.1 kontrak `ExecutionAdapter`, 12.2 "Tidak ada retry order"), TO-06
- ROADMAP: P2-E1; milestone [`milestones/P2_EXECUTION.md`](../milestones/P2_EXECUTION.md)
- Kode: `crates/data/src/providers/exness/{client,signing,credentials,rate_limiter}.rs`, `apps/worker/tests/p0a19_demo_guard.rs`, `crates/domain/src/preregistration.rs`
- Spec: `/home/ubuntu/aiges/lead/ws/debug/riset-order/trading.public.yaml` v1.0.2 (SHA-256 `4ded21f1...`)
- [`STATUS.md`](../STATUS.md) baris task terkait, dan log temuan yang relevan

## 3. Keputusan owner yang berlaku

1. **Hanya akun demo (lead, wewenang didelegasikan owner, 29 Des 2026):** batch dibuka untuk rilis 12 Jan 2027. Adapter hanya bisa dibuat dari kredensial demo; `is_demo=true` diverifikasi saat pembuatan dan tepat sebelum setiap pembukaan posisi. Tidak ada opsi, env, atau flag untuk melewatinya (`FR-BOT-29` e). Akun live dan order nyata di luar scope; tidak ada koneksi ke Exness pada batch ini.
2. **Tanpa jalur order produksi (FR-RISK-10):** `open_position` membutuhkan nilai `OrderAuthorization` ber-field privat tanpa pembentuk di build produksi; hanya `cfg(test)` atau fitur non-default `test-support`. Token diambil **by value** dan tipe tanpa `Clone`/`Copy`, sehingga tidak dapat dipakai dua kali. Transport mutasi dan penandatanganan mutasi privat di `crates/execution/src/mutation.rs` (`pub(crate)`) dan tidak diekspor `aiges-data`; Cargo feature tidak dipakai sebagai pagar. P15-01 menyediakan pembentuk token aslinya. Menutup posisi dan mengetatkan SL tidak memerlukannya (`FR-BOT-29` c).
3. **SL wajib dan atomik (FR-RISK-21):** `OpenPositionRequest::stop_loss_price` bertipe `Decimal`, bukan `Option`; SL dikirim dalam request pembukaan yang sama.
4. **Satu panggilan mutasi = paling banyak satu request (ARCHITECTURE 12.2):** tidak ada retry untuk timeout, putus koneksi, 5xx, 429, atau gagal baca body. Hasil tidak pasti selalu `Unknown` dan tidak pernah dianggap gagal (`FR-BOT-22`). 429 dengan body error jelas = `Rejected`; 429 tanpa body jelas = `Unknown`.
5. **Penandatanganan sesuai spec v1.0.2:** `EXN-DATA` memuat `body_hash` SHA-256 base64url tanpa padding, `path` persis path+query yang dikirim, `method` kapital; `EXN-SIGN` Ed25519 atas byte JSON `EXN-DATA` yang sudah didekode; `EXN-IDEMPOTENCY-KEY` divalidasi 5–128 karakter `[A-Za-z0-9._~-]` dan tidak dibuat adapter.
6. **Kerahasiaan:** nomor akun, API key, dan tanda tangan tidak masuk log, `Debug`, error, atau laporan. Teks error server dan status operasi diredaksi (nomor akun → `***NNNN`, API key → `[REDACTED]`).
7. **Berkas uji demo:** `crates/execution/examples/exness_demo_order_probe.rs` hanya ditulis dan di-compile; **dilarang dijalankan** pada batch ini. Cleanup-nya gagal tertutup: dua pembacaan snapshot bersih berturut-turut berjarak ≥5 detik, batas total 60 detik; posisi tersisa atau snapshot gagal = exit **3** dengan baris `POSISI MASIH TERBUKA: ...`.

## 4. Pekerjaan

### 4.1 Transport mutasi bertanda tangan (`crates/execution/src/mutation.rs`, privat)

- `mutation.rs` (modul privat `mod mutation;`, isi `pub(crate)`): `ExnessMutationClient::send_signed_mutation_once` — validasi kunci idempotensi, metode, path, dan base URL sebelum jaringan; satu request via `reqwest::blocking` dengan `redirect(Policy::none())` dan `pool_max_idle_per_host(0)`; hasil `Accepted { operation_id, client_request_id }`, `Rejected { code, message }` (4xx dengan body error jelas, termasuk 429 ber-body jelas; diredaksi), atau `Unknown { reason }` (timeout, putus, 5xx, 429 tanpa body jelas, body rusak, status tak dikenal). Penandatanganan mutasi (`body_hash`, `path`+query, `method`, `sign_version` int `1`, Ed25519) juga di sini. Hanya `MutationOutcome` dan `MutationRequestError` yang diekspor (`P21-01-A1`).
- `crates/data/src/providers/exness/signing.rs`: hanya penandatanganan GET (`build_get_signed_headers`); perilaku GET tidak berubah. `aiges-data` tidak mengekspor transport/penandatanganan mutasi dan memiliki 3 doctest `compile_fail` untuk jalur lama.
- `client.rs`: dua metode GET baca baru `get_trading_snapshot` dan `get_operation_status` memakai `signed_get_raw` yang ada; perilaku GET lama tidak diubah.
- `credentials.rs`: `ExnessCredentials` ditambah `Clone` agar adapter memegang klien baca dan klien mutasi dari satu nilai kredensial.

### 4.2 Crate `crates/execution`

- `lib.rs`: `ExecutionAdapter` (hanya metode batch ini: `open_position`, `amend`, `tighten_stop_loss`, `close_position`, `snapshot`, `operation_status`), `OrderAuthorization` privat + doctest `compile_fail`, `ExecutionError` tanpa rahasia. `open_position`/`amend` mengambil `OrderAuthorization` by value (tipe tanpa `Clone`/`Copy`, `P21-01-A2`); doctest `compile_fail` membuktikan token tidak dapat dipakai dua kali; 3 doctest `compile_fail` membuktikan modul mutasi dan re-export akar tidak dapat dijangkau.
- `exness.rs`: `ExnessExecutionAdapter::new` memverifikasi demo saat pembuatan; `open_position` memverifikasi ulang demo tepat sebelum kirim dan mengembalikan `RealAccountRejected`/`DemoFlagUnreadable`/`DemoCheckFailed` dengan 0 mutasi. Validasi sebelum jaringan: kunci idempotensi, instrumen, volume `Decimal` terhadap `volume_min`/`volume_max`/`volume_step`, harga > 0, jumlah digit desimal ≤ `point_digits`, SL di sisi benar terhadap harga acuan, TP di sisi benar. `amend` dan `tighten_stop_loss` menandatangani path+body persis; `tighten_stop_loss` menolak pelebihan sebelum jaringan dan tidak memerlukan token; `close_position` menutup penuh (`None`) atau sebagian (`?volume=`) tanpa token; snapshot dan status operasi diurai ke tipe sendiri dengan error jelas untuk field hilang atau enum asing.
- `probe_cleanup.rs`: cleanup teruji untuk berkas uji demo — dua pembacaan snapshot bersih berturut-turut berjarak ≥5 detik (batas total 60 detik), menutup posisi baru di luar baseline termasuk yang terisi terlambat, dan `cleanup_exit_status` mengembalikan exit **3** + baris `POSISI MASIH TERBUKA: ...` bila posisi tersisa atau snapshot gagal (`P21-01-A3`); 5 test.
- `poc_tests.rs` dan `test_support.rs` (`#[cfg(test)]`): server HTTPS tiruan self-signed lokal yang menghitung request, memverifikasi tanda tangan dengan kunci publik uji, dan merekam body/header.
- `examples/exness_demo_order_probe.rs`: uji 1–8 dan 10 `HASIL.md`, EURUSD 0,01 lot, argumen wajib `--kirim-order-demo`, menutup semua posisi yang dibukanya lewat `probe_cleanup` walau langkah gagal, keluar exit 3 bila cleanup gagal, mencetak hanya akun tersamar; `required-features = ["test-support"]`; **tidak dijalankan**.

## 5. PoC, test, dan uji mutasi

**PoC dibutuhkan:** Ya. Hipotesis paling berisiko: "satu panggilan mutasi tidak pernah mengirim dua kali". Server TLS tiruan menghitung request, menerima body penuh, lalu memutus koneksi tanpa jawaban; diulang untuk 503, 429 tanpa body jelas, dan jawaban lambat melewati timeout. Harapan: hasil `Unknown`, hitungan mutasi server tepat 1. Juga diperiksa: dua panggilan sukses memakai dua request dan dua koneksi berbeda (tidak ada pemakaian ulang koneksi yang memicu kirim ulang `hyper`). Hasil: 6/6 test PoC lulus.

**Test kriteria terima:**

- Kriteria 1–2: `criterion2_uncertain_results_always_unknown_and_one_request` (12 kasus: putus setelah body penuh, 503, 500, 429 tanpa body jelas, 202 body rusak, 202 tanpa `operation_id`, 202 `client_request_id` tidak cocok, status ACK tak dikenal, 200 tak terduga, 302 tidak diikuti, body terpotong, timeout) + `criterion2_clear_4xx_is_rejected_and_sent_once` + 6 test PoC.
- Kriteria 3: `criterion3_adapter_creation_rejects_non_demo_missing_or_unreadable_flag`, `criterion3_account_becoming_live_before_open_is_rejected_with_zero_mutations`, `criterion3_account_becoming_live_between_two_orders_rejects_second`, `criterion3_missing_or_unreadable_flag_before_open_is_rejected`.
- Kriteria 4: `criterion4_open_position_body_headers_and_signature_match_spec`, `criterion4_amend_and_tighten_sl_sign_exact_path_and_body`, `criterion4_close_position_full_and_partial_sign_path_with_query`, `criterion4_snapshot_and_operation_status_parse_through_real_get_paths`; verifikasi tanda tangan oleh server tiruan memakai kunci publik uji.
- Kriteria 5: test `criterion4_open_position_body_headers_and_signature_match_spec` (SL ada di body), `criterion5_validation_rejects_bad_values_before_any_network`; doctest `compile_fail` `OpenPositionRequest::new(..., None, ...)`.
- Kriteria 6: doctest `compile_fail` `OrderAuthorization { _private: () }` dan `OrderAuthorization::new_for_test` tanpa fitur; 3 doctest `compile_fail` jalur mutasi lama di `aiges-data` (`E0432`/`E0433`); 3 doctest `compile_fail` jalur baru di `aiges-execution` (`E0603`/`E0624`); doctest `compile_fail` token dipakai dua kali (`E0382`); `git grep` pengguna metode mutasi hanya di `crates/execution`.
- Kriteria 7: `criterion7_secrets_never_appear_in_debug_or_errors` (Debug adapter, pesan `Rejected`, error GET, status operasi, error validasi).
- Kriteria 8: seluruh test `aiges-data` yang ada lulus tanpa diubah (97 passed + 3 doctest), termasuk test klien GET dan rate limiter.
- Cleanup probe (`P21-01-A3`): 5 test di `probe_cleanup.rs` — default produksi (5 detik/60 detik/2 pembacaan), posisi terlambat sesudah `Unknown` ditutup sebelum sukses, posisi tersisa = exit 3 + baris `POSISI MASIH TERBUKA`, snapshot gagal = exit 3, dua pembacaan bersih diperlukan.

| # | Mutasi | Harus ditangkap oleh | Hasil |
|---|---|---|---|
| M1 | Tambah satu pengulangan pada 503 di `mutation.rs` | `poc_503_...`, `criterion2_uncertain...` | KILLED |
| M2 | Ubah timeout menjadi `Rejected` | `poc_slow_response_...`, `criterion2_uncertain...` | KILLED |
| M3 | Hapus verifikasi demo sebelum order | `criterion3_*` (akun live sebelum/di antara order) | KILLED |
| M4 | Hilangkan SL dari body pembukaan | `criterion4_open_position_body_headers_and_signature_match_spec` | KILLED |
| M5 | Tandatangani path tanpa query | `criterion4_close_position_full_and_partial_sign_path_with_query` | KILLED |
| M6 | Tampilkan nomor akun di error | `criterion7_secrets_never_appear_in_debug_or_errors` | KILLED |
| M7 | Jadikan transport `pub` lagi | doctest `compile_fail` jalur lama/baru | KILLED |
| M8 | Kembalikan `&OrderAuthorization` | doctest `compile_fail` token dipakai dua kali + test adapter | KILLED |
| M9 | Abaikan hasil pembersihan | `remaining_position_fails_cleanup_with_exit_3_and_clear_line`, `snapshot_failure_fails_cleanup_with_exit_3` | KILLED |

Keluaran asli M1–M9: `/home/ubuntu/aiges/lead/ws/cb/mutasi-p2101.log` (9/9 `KILLED`; M1–M6 dijalankan sebelum modul mutasi pindah, header log menyebut path lama). Pesan kompilator `compile_fail`: `/home/ubuntu/aiges/lead/ws/cb/compile-fail-p2101.log`.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | Acceptance setiap requirement di §2 dipetakan ke test atau bukti | PASS |
| B — Design | Batas crate, ADR terkait, kontrak data | PASS |
| C — PoC | Asumsi teknis berisiko dibuktikan lebih dulu | PASS |
| D — Implementation | fmt, clippy `-D warnings`, test sebelum/sesudah, semua mutasi tertangkap | PASS |
| E — System | Regresi seluruh suite (BEI, sintetis, SAKSI Python, recorder) lulus | PASS (lokal 893 passed, 0 failed, 1 ignored; CI PR #145 4/4 hijau pada kepala fix `e30e930`: ubuntu, windows, SAKSI, secret) |
| F — Evidence | Semua klaim berbukti; `roadmap-status` dan `secret-scan` lulus | PASS |

## 7. Selesai bila

- Semua gate PASS.
- Status task di [`STATUS.md`](../STATUS.md) dan kolom status/evidence ROADMAP diperbarui sesuai bukti.
- Laporan `docs/reports/P21-01.md` ter-commit (Task Report 10 bagian, [`_TEMPLATE.md`](_TEMPLATE.md) Bab 8).
- Audit independen auditor sebelum merge (Critical); merge oleh lead.
