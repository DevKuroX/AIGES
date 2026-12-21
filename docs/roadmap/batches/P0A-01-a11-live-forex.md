# Batch P0A-01 — Bukti live A-11: rekaman forex 7 major saat pasar buka

| Field | Nilai |
|---|---|
| ID | P0A-01 |
| Status | Selesai |
| Task | A-11 |
| Risiko | Critical |
| Mode | Single |
| Kelas agen | A |
| Touches | research/p0-a/price-recorder-live/, docs/reports/P0A-01.md, docs/roadmap/STATUS.md, docs/roadmap/ROADMAP.md |
| Migrasi | tidak |
| Paralel dengan | P0B-02 |
| Branch | evidence/p0a-01-a11-live-forex |
| Laporan | docs/reports/P0A-01.md |

Prioritas: P0 jalur kritis (penutup A-11) · Kesulitan: Rendah–sedang (kodenya sudah ada, ini bukti lapangan) · Model kelas A

Aturan kerja umum: [`README.md`](README.md) Bab 5.

**Waktu:** hanya saat pasar forex buka menurut Market Clock kalender provider (setelah Minggu 22:05 UTC = Senin 05:05 WIB). **Utamakan 15:00–17:00 WIB** (London buka) supaya laju tick mewakili jam ramai. Jangan jalan 24–25 Des dan 31 Des–1 Jan (libur, jam belum terverifikasi).

## 1. MVP

- **Masalah:** A-11 masih `Sebagian`. Recorder sudah teruji di akhir pekan (crypto CFD, label `test_only_mechanics`), tapi belum pernah merekam forex nyata saat pasar buka. Nama field waktu tick dari provider juga masih tebakan (F-35).
- **Tujuan terukur:** rekaman 7 forex major ≥ 60 menit saat OPEN, dengan semua metrik di Bab 4, dan K-P10 #3 diukur ulang dari data nyata.
- **Deliverable:** `research/p0-a/price-recorder-live/summary.json` (tanpa tick mentah), laporan `docs/reports/P0A-01.md`, pembaruan status A-11 dan PoC-05.
- **Kriteria terima:** semua butir Bab 7 PASS.
- **Dependensi:** T0-16, A-06, PoC-10 (semua Selesai). Kode recorder sudah di main (PR #54–#56).
- **Yang tidak boleh berubah:** semua kode (batch ini bukti lapangan saja), format `.atks`, migrasi.
- **Di luar scope:** fix F-48 (refresh kalender blocking di 00:00 UTC), crypto, saham.

## 2. Wajib dibaca

- PRD `FR-DATA-02`, `FR-DATA-10`, `FR-DATA-11`, `FR-PLAT-01`, `NFR-07`
- ARCHITECTURE Bab 8 (TO-07 `.atks` v2)
- ROADMAP A-11, PoC-05, PoC-10
- Kode: `apps/worker/src/recorder_runner.rs`, `apps/worker/src/exness_ws.rs`, `crates/storage/src/tick_segments.rs`
- Laporan sebelumnya: [`docs/reports/legacy/2026-12-21-a11-live-forex.md`](../../reports/legacy/2026-12-21-a11-live-forex.md), [`docs/reports/legacy/2026-12-21-recorder-f34-f36.md`](../../reports/legacy/2026-12-21-recorder-f34-f36.md)

## 3. Keputusan owner yang berlaku

1. A-11 naik ke `Selesai` **hanya** bila semua butir Bab 7 PASS. Kalau ada yang FAIL atau NOT RUN, tetap `Sebagian` dengan alasan.
2. PoC-05 dan A-04 tetap `Sebagian` selama ToS Exness belum dikonfirmasi owner (F-14), walaupun PoC-05 #8 terpenuhi.
3. Batch ini **tanpa perubahan kode** (bukti lapangan saja), supaya aman berjalan paralel dengan P0B-02. Kalau rasio `missing_event_ts` ≈ 100% (nama field waktu provider salah), catat contoh struktur payload nyata dan laporkan sebagai temuan `P0A-01-F<n>`. Perbaikannya masuk batch lanjutan, dan A-11 tetap `Sebagian`.

## 4. Pekerjaan

1. **Preflight:** DNS (README Bab 5), `Get-PSDrive C`, Market Clock `EXNESS:EURUSD` = OPEN, main terbaru. Build release dengan `CARGO_INCREMENTAL=0`.
2. **Rekam:**
   ```
   record-ticks --active EURUSD,GBPUSD,USDJPY,USDCHF,AUDUSD,USDCAD,NZDUSD --max-active 7 --max-discovery 2 --duration-sec 3660 --simulate-disconnects 2 --holidays-config config\venue_holidays.exness_fx_v0_1.toml --summary-out research\p0-a\price-recorder-live\summary.json
   ```
   Data dir baru: `%LOCALAPPDATA%\AIGES\p0a\recorder-live-fx`. Sesuaikan nama flag dengan `--help` binary kalau berbeda, dan catat perintah persisnya.
3. **Crash:** setelah run, jalankan ulang lalu kill paksa 1× (`Stop-Process -Force`). Restart, lalu buktikan segmen baru dibuka dan segmen lama tetap terbaca (F-37).
4. **Per pair, laporkan:**
   - jumlah tick;
   - laju/detik (median, p95, maks);
   - interval antar-tick;
   - spread dalam point (median, p99);
   - `missing_event_ts` + rasionya;
   - tick ditolak per alasan;
   - gap (rentang + alasan).

   **Global:** `sample_tick_field_structure` (struktur saja, tanpa nilai harga), `provider_calendar_errors`, `holiday_config_sha256`, `retry_stats`.
5. **K-P10 #3:** byte/tick dari segmen v2 nyata, lalu proyeksi tahunan 7 major pada laju median dan p95. PASS bila ≤ 6 GB/tahun.
6. **PoC-05 #8:** terpenuhi bila rekaman OPEN ≥ 30 menit tanpa putus di luar disconnect simulasi.

## 5. Test dan uji mutasi

Tidak ada perubahan kode (keputusan 3), jadi tidak ada uji mutasi. Verifikasi berupa angka lapangan di Bab 4.

## 6. Validation gates

| Gate | Isi | Verdict |
|---|---|---|
| A — Requirement | FR-DATA-02 (event/receive ts, state pasar), FR-DATA-10, FR-DATA-11, NFR-07 dipetakan ke angka | PASS |
| C — PoC lapangan | Bab 4 butir 2–6 | FAIL (K-P10 #3: 13,26–15,16 GB/thn > 6 GB/thn karena 84,35 B/tick / 1,15 tick/frame, `P0A-01-F2`; plus 53,5% tick ditolak `P0A-01-F1`) |
| E — System | Segmen v1 akhir pekan (`recorder-weekend`) tetap terbaca | PASS |
| F — Evidence | Angka dari program, bukan ketikan; diff tanpa tick mentah/nomor akun | PASS |

## 7. Selesai bila

- Rekaman OPEN ≥ 60 menit untuk 7 major, disconnect 2× tercatat, dan crash + segmen baru terbukti.
- Rasio `missing_event_ts` < 100%. Kalau ≈ 100%, A-11 tetap `Sebagian` dan ada temuan beserta contoh struktur payload.
- K-P10 #3 PASS dengan data nyata.
- STATUS dan ROADMAP: A-11 sesuai bukti; PoC-05 mencatat #8.
