# Batch P0A-25 — Perluasan kalender Exness FX ke v0.4 (K-54 D-1)

| Field | Nilai |
|---|---|
| ID | P0A-25 |
| Status | Selesai |
| Task | A-07 (terkait) |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | config/venue_calendar.exness_v0_4.toml, crates/domain/src/calendar.rs, crates/domain/src/config.rs, crates/domain/src/lib.rs, apps/worker/tests/p0a25_calendar_extension.rs, docs/roadmap/batches/P0A-25-calendar-extension.md, docs/reports/P0A-25.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | — |
| Branch | feat/p0a-25-calendar-extension |
| Laporan | docs/reports/P0A-25.md |

Prioritas: P0 jalur kritis (menahan sinyal dengan kalender asli) · Kesulitan: Tinggi

## 1. MVP

- **Peran:** Engineer Rust data pasar; tidak me-merge (Critical).
- **Masalah:** Kalender Exness FX v0.3 hanya mencakup 95 hari (2026-12-20..=2027-03-25). Strategi EWMAC membutuhkan kalender yang mencakup 250 hari bursa ke depan dari waktu keputusan, termasuk Jan 2027 (`K-54` D-1). Tanpa kalender yang cukup, `compute_timeout_utc` mengembalikan `ABSTAIN_INSUFFICIENT_DATA` untuk semua sinyal di tahun 2027.
- **Tujuan terukur:** `compute_timeout_utc` berhasil (bukan `Err`) untuk semua tanggal keputusan Jan 2027 (2027-01-04..=2027-01-29) dan 7 pair Exness FX major.
- **Deliverable:** `config/venue_calendar.exness_v0_4.toml` (853 hari, 12 blok `[[regular_week]]` musiman, 8 `[[closure]]`, 12 `[[unverified_date]]`), struct `UnverifiedDateEntry` dan fungsi `unverified_dates_between` di domain, loader v0.4 dengan batas 1100 hari, test 25 kasus (K1–K6 + M1–M6), skrip Python verifikasi independen.
- **Temuan yang ditutup:** —
- **Dependensi:** P0A-24 (`Selesai`).
- **Prasyarat owner:** Tidak ada.
- **Yang tidak boleh berubah:** File v0.3 asli (`venue_calendar.exness_v0_3.toml`) dan sintetis (`venue_calendar.exness_demo_synthetic_v0_3.toml`), kode ewmac.rs, migrasi DB, file harga, DB di `~/.local/share/AIGES`.
- **Di luar scope:** Tampilan unverified_date di UI, penambahan label EWMAC terkait unverified (batch lain), backtest historis, perluasan ke pair lain.

## 2. Wajib dibaca

- ROADMAP: K-46, K-47, K-53, K-54, K-55
- Strategi: `docs/research/strategies/ewmac-16-64-v1.md` P-01, P-03, P-07
- Gap historis: `docs/reports/P0A-22.md` Bab 5.9
- Kode: `crates/domain/src/{calendar,config,lib}.rs`, `crates/research/src/ewmac.rs`
- Riset: `~/aiges/lead/ws/debug/riset/HASIL.md`

## 3. Keputusan owner yang berlaku

1. **K-54 D-1 (`LOCKED`):** kalender beku harus mencakup seluruh rentang 250 hari bursa. Bila tidak, `ABSTAIN_INSUFFICIENT_DATA`. Perluasan kalender adalah pekerjaan data terpisah.
2. **K-46:** perubahan kalender membentuk generasi dataset baru; label historis tidak dimodifikasi.
3. **K-47:** pair tanpa kalender valid ditolak eksplisit.
4. **K-53:** perubahan kalender membentuk generasi seri baru.
5. **K-55:** `ABSTAIN_INSUFFICIENT_DATA` tanpa event exit ketika kalender tidak mencakup timeout.

## 4. Pekerjaan

### 4.1 File kalender v0.4

`config/venue_calendar.exness_v0_4.toml`:
- Versi `exness_calendar_v0.4`, jendela `2025-10-01..=2028-01-31` (853 hari).
- 12 blok `[[regular_week]]`: 6 jendela DST × 2 kelompok pair (6 pair + AUDUSD).
  - Summer: Sun 21:05, Fri 20:58:59 (AUDUSD 20:57:59)
  - Winter: Sun 22:05, Fri 21:58:59 (AUDUSD 21:57:59)
- 8 `[[closure]]`: 2025-12-24/25, 2025-12-31, 2026-01-01 (provider_pattern, bukti DB P0A-22); 2026-12-24/25, 2026-12-31, 2027-01-01 (provider_verified).
- 12 `[[unverified_date]]`: Good Friday/Easter, Memorial, Independence, Thanksgiving, Christmas/New Year 2026–2027.

### 4.2 Domain: UnverifiedDateEntry dan unverified_dates_between

- `crates/domain/src/calendar.rs`: struct `UnverifiedDateEntry`, field `unverified_dates: Vec<UnverifiedDateEntry>` di `VenueHolidayConfig` (dengan `#[serde(default)]`), fungsi murni `unverified_dates_between`.
- `crates/domain/src/config.rs`: konstanta v0.4, struct `RawVenueCalendarConfigV4`, `RawUnverifiedDateEntry`, loader `load_venue_holidays_config_v4_from_str`, validasi duplikat/window/closure-conflict.
- `crates/domain/src/lib.rs`: export semua simbol baru.

### 4.3 Test

`apps/worker/tests/p0a25_calendar_extension.rs`:
- 25 test: K1 (3), K2 (6), K3 (1), K4 (6), K5 (2), K6 (7).
- Mutasi M1–M6 ditangkap oleh K1–K2.

### 4.4 Verifikasi Python

`~/aiges/lead/ws/debug/timeout_check.py`: hitung 250 hari bursa untuk 20 tanggal keputusan Jan 2027 × 7 pair tanpa kode Rust. Output: semua OK.

## 5. PoC, test, dan uji mutasi

**PoC:** tidak diperlukan (tidak ada bug yang perlu direproduksi).

| # | Mutasi | Ditangkap oleh |
|---|---|---|
| M1 | v0.3 loader menerima jendela >366 hari | k1_v03_loader_still_rejects_window_above_366 |
| M2 | v0.4 loader menerima jendela >1100 hari | k2_v04_rejects_window_above_1100 |
| M3 | v0.4 loader tidak menolak regular_week tumpang tindih | k2_v04_rejects_overlapping_regular_week |
| M4 | v0.4 loader tidak menolak unverified_date ganda | k2_v04_rejects_duplicate_unverified_date |
| M5 | v0.4 loader tidak menolak unverified_date di luar jendela | k2_v04_rejects_unverified_date_outside_window |
| M6 | v0.4 loader tidak menolak unverified_date yang juga closure | k2_v04_rejects_unverified_date_also_closure |

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | K1–K6 dipetakan ke test; kriteria PROMPT semua tercakup | PASS |
| B — Design | `#[serde(default)]` backward-compatible; loader fail-closed; batas crate dipatuhi | PASS |
| C — PoC | Tidak ada bug untuk direproduksi | N/A |
| D — Implementation | fmt OK, clippy -D warnings OK, 25/25 test PASS | PASS |
| E — System | cargo test --workspace --locked (lihat laporan) | PASS |
| F — Evidence | Python verifikasi independen semua OK; v0.3 hash tidak berubah | PASS |

## 7. Selesai bila

- Semua gate PASS, audit independen menyatakan PASS, CI 4/4.
- Baris P0A-25 di STATUS.md dan ROADMAP.md diperbarui.
- PR terbuka, belum di-merge.

## 8. Laporan

`docs/reports/P0A-25.md`.
