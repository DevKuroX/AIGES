# Kontrak Engine API Order Manual v1 (`P21-04` -> `P21-06`)

Status: **Kontrak aktif untuk demo akun demo** (`K-57`). Tidak berlaku untuk akun live.
Sumber: `docs/roadmap/batches/P21-04-p2e1-manual-order.md`, `FR-BOT-29`, `FR-BOT-13`, `FR-BOT-09`, `FR-RISK-08`, `FR-RISK-10`, `FR-RISK-11`, `FR-RISK-14`, `FR-RISK-18`, `FR-RISK-21`, `NFR-08`.

## 1. Alamat, proses, dan keamanan

- **Bind:** selalu `http://127.0.0.1:<port>` (loopback saja, tanpa TLS).
- **Proses:**
  - `aiges-worker serve-trading` menjalankan Engine API penuh + siklus `account-safety` + aliran kuotasi `/ws/ticks` + dispatcher order. Hanya satu proses per file DB (`InstanceLock`).
  - Ambang sementara latency broker: `--max-broker-latency-ms` (bawaan `PROPOSED_MAX_BROKER_LATENCY_MS = 3000`, dasar: respons terlambat akun demo terukur `1200` ms), tampil di `temporary_limits.max_broker_latency_ms`.
  - `aiges-worker serve-api` tetap baca-saja plus kill switch (`GET /v1/status`, `GET /v1/signals`, `GET /v1/kill-switch`, `POST/DELETE /v1/session`, `POST /v1/kill-switch/activate|deactivate`) dan **tidak** melayani endpoint order/entry/resolve/acknowledge (mengembalikan `405 Method Not Allowed` untuk `POST` atau `404 Not Found` untuk `GET`).
- **Header keamanan** pada semua respons (termasuk `4xx` / `5xx`):
  - `Content-Security-Policy: default-src 'self'; frame-ancestors 'none'`
  - `X-Frame-Options: DENY`
  - `X-Content-Type-Options: nosniff`
  - `Cache-Control: no-store`
- **Penjaga wajib pada semua perintah (`POST`/`DELETE`)** — diwarisi langsung dari `P14-10`:
  1. `Host`: persis `127.0.0.1:<port>` atau `localhost:<port>`.
  2. `Origin`: wajib ada, satu nilai, persis `http://<host>`.
  3. `Content-Type`: wajib `application/json` (satu header).
  4. Ukuran badan: maksimum `16 KiB` (`16384` byte); lebih besar -> `413 body_too_large`.
  5. Sesi: cookie `aiges_session=<session_id>` sah, belum kedaluwarsa idle/absolut, perangkat belum dicabut.
  6. CSRF: header `X-CSRF-Token` persis sama dengan token dari respons `POST /v1/session`.
  7. Badan JSON: `deny_unknown_fields` — field asing (termasuk `actor`, `origin`, `device_id`) ditolak dengan `400 unknown_field`.
  8. Pelaku (`actor`): selalu diambil dari sesi sebagai `user:<device_id>`, tidak pernah dari badan permintaan.
  9. Audit: setiap perintah diterima maupun ditolak dicatat di tabel append-only `api_command_events` (tanpa secret, tanpa token, tanpa nomor akun penuh).
- **Idempotensi klik ganda (`client_request_key`):**
  - String wajib pada `POST /v1/orders/confirm`, `POST /v1/positions/{id}/close`, dan `POST /v1/positions/{id}/tighten-stop`.
  - Panjang `5..=128` karakter dari `[A-Za-z0-9._-~]`.
  - Kunci sama + isi identik -> mengembalikan hasil yang sama tanpa mengirim ulang ke broker (tahan klik ganda bersamaan dan tahan restart proses).
  - Kunci sama + isi berbeda -> `409 idempotency_key_conflict` (0 request ke broker).
  - **Sesudah jaringan gagal atau sambungan putus, klien WAJIB mengulang permintaan dengan kunci yang sama** sampai menerima hasil sebenarnya; klien **DILARANG** membuat kunci baru (atau preview baru untuk order yang sama) sebelum hasil permintaan sebelumnya diketahui. Pekerjaan pemimpin berjalan sampai selesai di server meski klien putus, dan percobaan ulang dengan kunci sama menunggu atau menerima hasil sebenarnya tanpa mengirim ulang ke broker.
- **Nilai sementara (menunggu keputusan owner):**
  - Masa berlaku `preview_id`: `30` detik (di memori proses; hilang bila proses restart).
  - Umur kuotasi maksimum: `5` detik.
  - Batas spread maksimum: wajib dari config eksplisit (`spread_limits`); tanpa nilai bawaan tersembunyi.
  - TTL token otorisasi `MANUAL`: `60` detik (`K-57`).
  - Jeda minimum penyelesaian manual `UNKNOWN`: `30` detik sejak submit (`K-57`).
  - Interval siklus `account-safety`: `15` detik; umur maksimum rekonsiliasi `CLEAN`: `60` detik (`P15-02`).

## 2. Daftar endpoint

| Metode & path | Sesi + CSRF | Fungsi |
|---|---|---|
| `POST /v1/orders/preview` | Ya | Nilai risiko order manual tanpa menerbitkan token |
| `POST /v1/orders/confirm` | Ya | Nilai ulang, terbitkan & pakai token `MANUAL` sekali, kirim order |
| `POST /v1/positions/{id}/close` | Ya | Tutup penuh atau sebagian posisi terbuka (`FR-BOT-29` c) |
| `POST /v1/positions/{id}/tighten-stop` | Ya | Perketat SL saja; melebarkan/hapus ditolak (`FR-BOT-29` c) |
| `GET /v1/orders` | Tidak (loopback) | Baca status order & close terbaru |
| `GET /v1/positions` | Tidak (loopback) | Baca posisi terbuka dari snapshot terakhir & perlindungan SL |
| `GET /v1/account-safety` | Tidak (loopback) | Baca status kunci startup, entry, rekonsiliasi, kill switch |
| `POST /v1/entry/activate` | Ya | Aktifkan entry untuk `engine_run_id` saat ini |
| `POST /v1/entry/deactivate` | Ya | Kunci kembali entry |
| `POST /v1/orders/{id}/resolve` | Ya | Selesaikan order/close `UNKNOWN` secara manual (>= 30 dtk) |
| `POST /v1/positions/{id}/acknowledge` | Ya | Akui posisi eksternal atau divergensi broker |

Endpoint `P14-10` tetap tersedia apa adanya: `GET /v1/status`, `GET /v1/signals`, `GET /v1/kill-switch`, `POST /v1/session`, `DELETE /v1/session`, `POST /v1/kill-switch/activate`, `POST /v1/kill-switch/deactivate`.

---

## 3. Detail endpoint

### 3.1 `POST /v1/orders/preview`

Menilai rencana buka posisi pasar dengan data akun, kuotasi aliran tick, spesifikasi instrumen, kalender, event, dan kondisi operasional. Tidak menerbitkan token dan tidak mengirim order ke broker.

**Badan permintaan:**
```json
{
  "symbol": "EURUSD",
  "direction": "long",
  "volume_lots": "0.01",
  "entry_worst": "1.10550",
  "stop_loss": "1.10000",
  "take_profit": "1.11500"
}
```
- `direction`: `"long"` atau `"short"`.
- `take_profit`: opsional (`null` atau dihilangkan).
- Semua angka harga/volume berupa string desimal kanonis.
- `volume_lots` wajib `<=` volume maksimum instrumen dari berkas spesifikasi (peta `volume_max_by_instrument` di `ManualTradingConfig`, dibaca dari spesifikasi atau berkas pendamping `instrument_volume_limits.<nama>.toml`). Bila melebihi atau spesifikasi tidak menyatakan volume maksimum, `decision: "rejected"` dengan alasan yang dapat dibaca.

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "preview_id": "prev-<32-hex>",
  "expires_at": "2026-12-30T02:30:30Z",
  "ttl_seconds": 30,
  "account_id": "demo-main",
  "symbol": "EURUSD",
  "direction": "long",
  "volume_lots": "0.01",
  "entry_worst": "1.1055",
  "stop_loss": "1.10",
  "take_profit": "1.115",
  "quote": {
    "bid": "1.10500",
    "ask": "1.10520",
    "spread": "0.00020",
    "received_at": "2026-12-30T02:29:59Z",
    "max_age_seconds": 5
  },
  "decision": "allowed",
  "rejections": [],
  "warnings": [
    {
      "limit": "event_lockout",
      "kind": "cannot_compute",
      "current_value": null,
      "limit_value": null,
      "message": "kalender ekonomi tidak tersedia: tidak bisa dihitung (tidak dianggap aman)"
    }
  ],
  "planned_risk": "5.50",
  "stressed_risk": null,
  "margin_required": "11.06",
  "margin_utilization_after_pct": "0.00",
  "net_rr": "1.70",
  "sl_loss_money": "5.50",
  "sl_loss_pct_equity": "0.00",
  "nearest_event": null,
  "rules_version": "master-rules-tier1-exploratory-v0.2",
  "rules_status": "exploratory_assumption_od03_open",
  "cost_model_version": "fx-cost-synthetic-v0.1",
  "cost_model_status": "exploratory_assumption_od03_open",
  "verdict_hash_sha256": "<sha256-hex>",
  "warnings_hash_sha256": "<sha256-hex>",
  "requires_warning_ack": true
}
```
- Bila `decision` bernilai `"rejected"`, `preview_id` tetap bernilai `null` (atau preview ditandai `rejected` dan tidak dapat dikonfirmasi). UI wajib menampilkan seluruh `rejections` dan `warnings`.
- **Angka tampilan:** field uang dan persen (`planned_risk`, `stressed_risk`, `margin_required`, `margin_utilization_after_pct`, `net_rr`, `sl_loss_money`, `sl_loss_pct_equity`, serta `current_value`/`limit_value` peringatan) sudah dikirim **dibulatkan 2 desimal persis seperti yang ditampilkan**. Layar wajib menampilkannya apa adanya dan tidak menghitung ulang.
- **Hash:** `verdict_hash_sha256` mencakup parameter order, keputusan, event terdekat, versi/status aturan dan model biaya, kode penolakan, serta angka tampilan di atas; `warnings_hash_sha256` mencakup jumlah peringatan dan `(limit, kind, current_value, limit_value)` tampilan. Teks pesan (`message`, `reason_detail`) tidak ikut hash. Hash penilaian asli (sebelum pembulatan tampilan) disimpan di tabel `order_assessment_evidence`.
- Bila `warnings` tidak kosong, `requires_warning_ack` bernilai `true`.
- Data yang tidak tersedia (kalender ekonomi, profil gap, model biaya) selalu muncul sebagai peringatan `kind: "cannot_compute"` dengan pesan `"tidak bisa dihitung"`, tidak pernah diam-diam dianggap aman.
- Bila kuotasi tidak ada, basi (`> 5` dtk), `bid >= ask`, batas spread belum dikonfigurasi, atau spread melewati batas, `quote` bernilai `null` (atau memuat snapshot gagal), `decision: "rejected"`, dan `rejections` menyebut alasannya.

### 3.2 `POST /v1/orders/confirm`

Mengonsumsi `preview_id` sekali pakai milik sesi pemanggil, **menilai ulang** dengan data terbaru (snapshot broker, kuotasi tick, kill switch, status entry, rekonsiliasi). Bila verdict, daftar peringatan (termasuk peringatan baru, hilang, atau berubah pada angka tampilannya), atau harga terburuk berubah, permintaan ditolak `409 preview_changed_repreview_required` dengan `0` request ke broker. Perbandingan memakai definisi hash tampilan di 3.1; perubahan 0,01 pada angka tampilan tetap `409`.

**Badan permintaan:**
```json
{
  "client_request_key": "req-order-00001",
  "preview_id": "prev-<32-hex>",
  "verdict_hash_sha256": "<sha256-hex>",
  "warnings_hash_sha256": "<sha256-hex>",
  "acknowledge_warnings": true
}
```
- Field opsional untuk verifikasi tambahan bila dikirim layar: `symbol`, `direction`, `volume_lots`, `entry_worst`, `stop_loss`, `take_profit`. Bila berbeda dari preview, ditolak `400 preview_tampered`.

**Respons `200 OK` (dikirim atau replay idempoten):**
```json
{
  "api_version": "v1",
  "order_id": "ord-k-<32-hex>",
  "client_request_key": "req-order-00001",
  "replayed": false,
  "state": "FILLED",
  "broker_position_id": "90001",
  "protection_status": "PROTECTED",
  "reason_code": "reconcile_verified_filled",
  "reason_detail": "filled position_id=90001 protected with SL"
}
```
- Untuk hasil ambigu/timeout: HTTP `200` dengan `"state": "UNKNOWN"`, `"protection_status": "UNKNOWN"`. **Jangan pernah** dianggap gagal atau dikirim ulang otomatis; ulangi dengan kunci sama untuk menerima hasil sebenarnya.
- Untuk penolakan sebelum kirim atau oleh broker: HTTP `200` (bila broker menolak) dengan `"state": "REJECTED"` dan `reason_code`/`reason_detail`. Kegagalan sesudah order tercatat dan sebelum kirim (mis. token otorisasi ditolak) menulis kejadian `REJECTED` dengan alasannya (`reason_code` mis. `token_issue_rejected`); percobaan ulang dengan kunci sama mengembalikan `200` `"state": "REJECTED"`, `"replayed": true`, beserta `reason_code`.

### 3.3 `POST /v1/positions/{id}/close`

Menutup penuh (`volume_lots` dihilangkan/`null`) atau sebagian (`volume_lots` diisi) posisi broker `{id}`. Tidak dihalangi batas risiko, kill switch, entry terkunci, rekonsiliasi mismatch, atau kuotasi basi (`FR-BOT-29` c).

**Badan permintaan:**
```json
{
  "client_request_key": "req-close-00001",
  "volume_lots": null
}
```

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "close_id": "cls-k-<32-hex>",
  "position_id": "90001",
  "client_request_key": "req-close-00001",
  "replayed": false,
  "state": "CLOSED",
  "operation_id": "70001",
  "reason_code": "close_confirmed",
  "reason_detail": "position_id=90001 closed"
}
```

### 3.4 `POST /v1/positions/{id}/tighten-stop`

Memperketat stop loss posisi terbuka `{id}` (`buy`: `new_stop_loss > current_stop_loss`; `sell`: `new_stop_loss < current_stop_loss`). Tidak dihalangi batas risiko, kill switch, entry terkunci, mismatch, atau kuotasi basi (`FR-BOT-29` c). Melebarkan atau menghapus SL (`<= 0` atau menjauhi harga sekarang) selalu ditolak `400 stop_loss_not_tighter`.

**Badan permintaan:**
```json
{
  "client_request_key": "req-tsl-00001",
  "new_stop_loss": "1.10250"
}
```

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "position_id": "90001",
  "client_request_key": "req-tsl-00001",
  "replayed": false,
  "status": "confirmed",
  "operation_id": "70002",
  "new_stop_loss": "1.1025",
  "reason_code": "stop_loss_tightened",
  "reason_detail": "SL diperketat dari 1.10 menjadi 1.1025"
}
```
Nilai `status`: `"confirmed"`, `"rejected"`, atau `"unknown"`. Perubahan SL dicatat append-only di `position_stop_loss_changes` (`REQUESTED`, lalu `CONFIRMED`/`REJECTED`/`UNCERTAIN`). Hasil `unknown` diselesaikan rekonsiliasi dari snapshot broker: SL broker sama dengan yang diminta -> dikonfirmasi; sama dengan SL lama -> tidak terjadi; selain itu tetap `MISMATCH`. Rekonsiliasi memakai SL terakhir yang **dikonfirmasi**; SL yang dilonggarkan atau dihapus dari luar tetap `MISMATCH` atau alarm kill switch.

### 3.5 `GET /v1/orders`

Query opsional: `state` (salah satu status order), `limit` (`1..=200`, bawaan `50`).

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "generated_at": "2026-12-30T02:30:00Z",
  "account_id": "demo-main",
  "orders": [
    {
      "order_id": "ord-k-<32-hex>",
      "symbol": "EURUSD",
      "direction": "long",
      "requested_volume": "0.01",
      "worst_price": "1.1055",
      "stop_loss": "1.10",
      "state": "FILLED",
      "protection_status": "PROTECTED",
      "broker_position_id": "90001",
      "operation_id": "70001",
      "reason_code": "reconcile_verified_filled",
      "reason_detail": "filled position_id=90001 protected with SL",
      "alarm_code": null,
      "kill_switch_event_seq": null,
      "actor": "user:dev-1",
      "created_at": "2026-12-30T02:29:00Z",
      "updated_at": "2026-12-30T02:29:02Z"
    }
  ],
  "closes": [
    {
      "close_id": "cls-k-<32-hex>",
      "broker_position_id": "90001",
      "requested_volume": null,
      "baseline_position_volume": "0.01",
      "state": "CLOSED",
      "operation_id": "70002",
      "reason_code": "close_confirmed",
      "reason_detail": "position_id=90001 closed",
      "actor": "user:dev-1",
      "created_at": "2026-12-30T02:29:30Z",
      "updated_at": "2026-12-30T02:29:31Z"
    }
  ]
}
```

### 3.6 `GET /v1/positions`

Mengembalikan posisi terbuka dari snapshot broker terakhir yang berhasil dibaca proses `serve-trading` beserta status perlindungan SL efektif (`SL <= 0` dianggap tidak ada SL / `UNPROTECTED`).

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "generated_at": "2026-12-30T02:30:00Z",
  "account_id": "demo-main",
  "snapshot_available": true,
  "snapshot_observed_at": "2026-12-30T02:29:55Z",
  "snapshot_age_seconds": 5,
  "account_equity": "10000",
  "account_balance": "10000",
  "account_margin_used": "11.05",
  "positions": [
    {
      "position_id": "90001",
      "instrument": "EURUSD",
      "side": "buy",
      "volume": "0.01",
      "open_price": "1.1052",
      "stop_loss": "1.10",
      "sl_order_id": "80001",
      "protection_status": "PROTECTED",
      "create_time": "2026-12-30T02:29:01Z"
    }
  ]
}
```

### 3.7 `GET /v1/account-safety`

Mengembalikan status pengaman akun, kunci startup, status entry, umur rekonsiliasi, kill switch, status feed kuotasi, dan kondisi operasional.

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "generated_at": "2026-12-30T02:30:00Z",
  "account_id": "demo-main",
  "engine_run_id": "run-...",
  "entry_active_for_current_run": false,
  "entry_allowed": false,
  "entry_block_reason": "entry_not_active_for_current_run",
  "entry_block_detail": "...",
  "latest_reconciliation_id": "rec-...",
  "latest_reconciliation_status": "CLEAN",
  "latest_reconciliation_observed_at": "2026-12-30T02:29:50Z",
  "reconciliation_age_seconds": 10,
  "max_reconcile_age_seconds": 60,
  "drawdown_limits_configured": true,
  "kill_switch": { "...": "KillSwitchStatusReport" },
  "quote_feed_connected": true,
  "quote_feed_last_error": null,
  "temporary_limits": {
    "preview_ttl_seconds": 30,
    "max_quote_age_seconds": 5,
    "max_broker_latency_ms": 3000,
    "manual_token_ttl_seconds": 60,
    "min_unknown_resolution_seconds": 30,
    "reconcile_interval_seconds": 15,
    "max_reconcile_age_seconds": 60
  }
}
```

### 3.8 `POST /v1/entry/activate` dan `POST /v1/entry/deactivate`

Pembungkus `store.activate_entry` / `store.deactivate_entry` (`P15-02`) dengan asal selalu `MANUAL` dan pelaku selalu dari sesi.

**Badan permintaan:**
```json
{ "reason": "siap uji order demo" }
```

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "action": "ACTIVATE",
  "account_id": "demo-main",
  "engine_run_id": "run-...",
  "actor": "user:dev-1",
  "entry_allowed": true,
  "entry_block_reason": null,
  "status": { "...": "AccountSafetyStatusReport" }
}
```

### 3.9 `POST /v1/orders/{id}/resolve`

Pembungkus `resolve_unknown_by_user` (`P21-02`). Memanggil snapshot broker segar saat itu juga, mewajibkan jeda minimum `30` detik sejak waktu submit, dan menolak bila snapshot bertentangan dengan pilihan pengguna. Tidak pernah mengirim order atau close ke broker.

**Badan permintaan (order buka):**
```json
{
  "target": "order",
  "choice": "filled",
  "broker_position_id": "90001",
  "reason": "posisi terverifikasi terbuka di Exness"
}
```
atau `"choice": "not_filled"` (tanpa `broker_position_id`).

**Badan permintaan (close):**
```json
{
  "target": "close",
  "choice": "closed",
  "reason": "posisi sudah tertutup di Exness"
}
```
atau `"choice": "not_closed"`.

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "target": "order",
  "id": "ord-k-<32-hex>",
  "outcome": "filled",
  "broker_position_id": "90001",
  "protection_status": "PROTECTED",
  "actor": "user:dev-1"
}
```

### 3.10 `POST /v1/positions/{id}/acknowledge`

Pembungkus `store.acknowledge_broker_position` (`P15-02`) dengan asal selalu `MANUAL` dan pelaku selalu dari sesi.

**Badan permintaan:**
```json
{
  "kind": "external",
  "direction": "long",
  "volume_lots": "0.01",
  "stop_loss": "1.10",
  "reason": "posisi demo lama diakui manual"
}
```
- `kind`: `"external"` atau `"divergence"` (`stop_loss` wajib dan `> 0` untuk `"divergence"`).
- `direction`: `"long"` atau `"short"`.

**Respons `200 OK`:**
```json
{
  "api_version": "v1",
  "position_id": "90001",
  "kind": "external",
  "account_id": "demo-main",
  "actor": "user:dev-1",
  "status": { "...": "AccountSafetyStatusReport" }
}
```

---

## 4. Arti setiap status

### Status order (`state` di `GET /v1/orders`)
- `PROPOSED`: niat order tercatat, belum memakai token.
- `AUTHORIZED`: token `MANUAL` sekali pakai sudah dikonsumsi.
- `SUBMITTED`: permintaan dicatat ke DB sebelum dipanggil ke broker.
- `ACKNOWLEDGED`: broker menerima operasi async (`operation_id` tersimpan).
- `FILLED`: posisi terverifikasi di snapshot broker. Periksa `protection_status`!
- `REJECTED`: ditolak sebelum kirim, oleh broker, atau diselesaikan manual sebagai `not_filled`.
- `UNKNOWN`: hasil belum pasti (timeout/putus/crash/snapshot ambigu). **Mengunci entry akun.** Wajib direkonsiliasi atau diselesaikan manual (`>= 30` dtk) — tidak pernah dianggap gagal dan tidak pernah dikirim ulang otomatis.

### Status perlindungan SL (`protection_status`)
- `PROTECTED`: order SLTP aktif cocok dengan stop loss yang diotorisasi.
- `UNPROTECTED`: posisi terbuka tanpa SL aktif (atau `SL <= 0`). **Kill switch akun aktif otomatis** (`FR-RISK-21`).
- `UNKNOWN`: perlindungan belum dapat dipastikan.
- `NOT_APPLICABLE`: tidak berlaku (mis. order ditolak).

### Status close (`closes[].state`)
- `SUBMITTED`, `ACKNOWLEDGED`, `CLOSED`, `REJECTED`, `UNKNOWN` (arti sama dengan status order; `UNKNOWN` juga mengunci entry akun sampai diselesaikan).

---

## 5. Kode galat HTTP dan `error`

| HTTP | `error` | Arti |
|---|---|---|
| `400` | `invalid_request` / `unknown_field` | Badan JSON rusak atau memuat field asing (termasuk `actor`/`origin`) |
| `400` | `invalid_client_request_key` | `client_request_key` tidak memenuhi `[A-Za-z0-9._-~]{5,128}` |
| `400` | `warnings_not_acknowledged` | Ada peringatan tetapi `acknowledge_warnings` bukan `true` |
| `400` | `preview_tampered` | Hash verdict/warnings atau field yang dikirim berbeda dari preview |
| `400` | `preview_rejected` | Preview berstatus `rejected` dan tidak dapat dikonfirmasi |
| `400` | `stop_loss_not_tighter` | SL baru melebarkan, sama dengan SL lama, atau `<= 0` |
| `400` | `min_elapsed_since_submit_not_met` | Penyelesaian manual `UNKNOWN` dipanggil `< 30` dtk sejak submit |
| `400` | `snapshot_contradicts_choice` | Snapshot broker segar bertentangan dengan pilihan pengguna |
| `401` | `session_invalid` | Cookie sesi hilang, salah, kedaluwarsa, atau perangkat dicabut |
| `403` | `origin_missing` / `origin_mismatch` / `csrf_invalid` | Guard P14-10 menolak |
| `403` | `preview_session_mismatch` | `preview_id` milik sesi lain (preview sesi asli tidak dikonsumsi) |
| `404` | `preview_not_found` / `position_not_found` / `order_not_found` | ID tidak ditemukan |
| `405` | `405 Method Not Allowed` | Metode/rute tidak dikenal (termasuk endpoint trading di `serve-api`) |
| `409` | `preview_already_used` | `preview_id` sudah pernah dipakai |
| `409` | `preview_expired` | `preview_id` melewati batas `30` detik |
| `409` | `preview_changed_repreview_required` | Harga terburuk, verdict, atau peringatan (termasuk angka tampilan berubah 0,01) berubah saat dinilai ulang — lihat preview baru (`0` request ke broker) |
| `409` | `idempotency_key_conflict` | `client_request_key` sama dipakai dengan isi berbeda |
| `409` | `broker_latency_exceeded` | Pembacaan akun broker tepat sebelum order baru (jam monoton) lebih dari `max_broker_latency_ms` (bawaan `3000`, `--max-broker-latency-ms`); order ditahan, `0` request ke broker. Tutup posisi dan perketat SL tidak ditahan (`FR-RISK-08`, `P15-03`) |
| `409` | `account_blocked_for_entry` | Entry terkunci, kill switch aktif, atau rekonsiliasi belum `CLEAN` |
| `413` | `body_too_large` | Badan permintaan `> 16 KiB` |
| `415` | `content_type_not_json` | `Content-Type` bukan `application/json` |
| `503` | `database_unavailable` / `broker_unavailable` | DB atau broker tidak dapat diakses (fail-closed) |
