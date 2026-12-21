# Laporan Audit — Batch P0B-03 (PR #70)

| Field | Nilai |
|---|---|
| PR | [#70](https://github.com/DevKuroX/AIGES/pull/70) (`feat/p0b-03-b04b-risk-aggregate` → `main`) |
| Commit diaudit | `b942c41` (kode di `7a1ebed`) |
| Fix auditor | `77b4f35` |
| Auditor | Claude, sesi terpisah dari pembuat batch (sandbox Linux) |
| Tanggal | 22 Des 2026 |
| Keputusan | **Merge (squash)** setelah CI 4 job hijau |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test sebelum fix | `b942c41`: 296 lulus, 0 gagal di Linux (test khusus Windows tidak ikut); clippy `-D warnings` bersih |
| Test sesudah fix | 304 lulus, 0 gagal; clippy dan fmt bersih |
| Lingkup | Kode di dalam `Touches`; tanpa migrasi dan dependency baru |
| Regresi B-04a | Hasil proposal tunggal identik (`b04a_regression_without_portfolio_extras_is_identical`) |
| Kalibrasi G | Sumber dibaca dari salinan DB; 7 major, ≥ 100 observasi per kelompok, G lintas penutupan > intra-sesi. **Angka p99 tidak dihitung ulang auditor**, karena DB A-06 hanya ada di PC owner |
| Bukti lapangan | Tidak ada di batch ini (fungsi murni) |

## 2. Bug yang ditemukan dan diperbaiki

Setiap bug dibuktikan dengan test yang gagal di kode asli sebelum diperbaiki. A5 dibuktikan lewat angka yang salah terhadap config.

| ID | Severity | Bug | Hasil sebelum fix |
|---|---|---|---|
| `P0B-03-A1` | High | SL bernilai 0 (MT5: "tanpa SL") atau SL yang sudah dilewati harga dianggap SL sah. Untuk short dengan SL 0, exposure dihitung ~0 | Akun tidak di-`HALT` |
| `P0B-03-A2` | High | Posisi terbuka dengan lot, contract size, atau harga ≤ 0 dihitung exposure 0 | Entry baru **Allow** |
| `P0B-03-A3` | High | Anchor equity harian dari hari lain digulir diam-diam, sehingga rugi hari ini menjadi 0 di setiap pemanggilan | Rugi 10% tetap **Allow** |
| `P0B-03-A4` | Medium | Horizon ≤ 0 (tidak diketahui/lewat) memakai G intra-sesi yang kecil | G terlalu kecil |
| `P0B-03-A5` | Medium | `day_multipliers` di cost model (Rabu ×3) diabaikan, sehingga swap di stres bisa kurang hingga 3× untuk satu malam | 21 vs 42 per lot untuk 36 jam |

Perbaikan A5 memakai jumlah pengali terbesar untuk rangkaian malam itu, karena hari rollover bergantung zona waktu ber-DST (F-27). Akibatnya angka swap di [`P0B-03.md`](P0B-03.md) yang ditulis sebelum audit sudah tidak berlaku (contoh: 6,09 menjadi 12,18).

Perbaikan A3 mengubah kontrak: pemanggil menggulir anchor sekali di 00:00 UTC lewat `roll_daily_anchor` dan menyimpannya.

## 3. Uji mutasi (semua gagal saat test berjalan, bukan saat kompilasi)

| Mutasi | Hasil |
|---|---|
| Batch M1 (exposure dari entry), M9 (cluster hanya base) | Tertangkap |
| Batas soft stop `>=` → `>` | Tertangkap |
| Kebalikan setiap fix A1 (sisi SL, SL nol), A2, A3, A4, A5 | Tertangkap |
| Harga keluar short memakai bid; arah G posisi short; arah G proposal short | **Lolos** di kode asli → test ditambah → tertangkap |
| FX hilang di posisi terbuka diabaikan | **Lolos** → test ditambah → tertangkap |
| Stres posisi terbuka tidak mengurangi budget | **Lolos** → test ditambah → tertangkap |
| Gap hanya dari bid di kalibrasi | **Lolos** → test ditambah → tertangkap |

## 4. Catatan terbuka (bukan bug di PR ini)

- **`P0B-03-A6` (High untuk P0-C/P0-D):** profil G dikalibrasi dari seluruh 2019–2026 dan baru berlaku sejak 21 Des 2026. Simulasi historis akan `REJECT`, dan memakainya mundur berarti look-ahead. Kalibrasi point-in-time dicatat di batch P0C-01.
- `evaluate_portfolio_risk` belum punya pemanggil. Pemanggil pertama: simulator portfolio (P0C-02).
- Selisih kode dan dokumen: `exness_forex_registration` melabeli `BTCUSD` sebagai Forex (`AUD-2212-1`). Batch P0A-03 dikoreksi.
