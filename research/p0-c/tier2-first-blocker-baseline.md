# P0-C — Tier-2 First-Blocker Baseline Audit (`saksi-0149fa67cc53636f`)

## 1. Tujuan Baseline

Menyimpan rekaman audit deterministik atas distribusi **first-blocker** Portfolio Risk Control Tier-2 pada run SAKSI shadow periode `2021-01-18` s.d. `2021-02-05` sebagai acuan kerja lintas lingkungan sebelum implementasi `Tier2SkipReason`, snapshot numerik portofolio, append-only ledger ketat, dan pemisahan laporan Primary tanpa/dengan Tier-2.

---

## 2. Identitas Run & Provenance

| Field | Nilai |
|---|---|
| `run_id` | `saksi-0149fa67cc53636f` |
| `golden_replay_digest_sha256` | `0149fa67cc53636f4231496a663e9858c9f97697dc168df739ffb25406291da7` |
| Periode evaluasi sinyal | `2021-01-18` s.d. `2021-02-05` (observasi bar lanjutan hingga `2021-02-08`) |
| `equity_idr` | `Rp 100,000,000` |
| `simulator_version` | `aiges-saksi-p0c-v0.1.0` |
| `engine_version` | `aiges-research-v0.1.0` |
| `rules_version` | `master-rules-exploratory-p0-v0.1` |
| `cost_model_version` | `idx-cost-exploratory-v0.1` |
| Git commit penghasil run | `1928013976832f61ea2cdb40e1251716adfd999faced5729027392cd63cdb116` |
| Database lokal (tidak di-push) | `data/aiges-p0a-bei-sample.sqlite` (`SHA-256: 17d9a07ddd71f238168f562d09082af0e9c863578b6047189ffeedafb0a66f40`) |

---

## 3. Rekonsiliasi Kohor Primary

| Metrik Kohor Primary (`primary_passed_risk_and_event`) | Jumlah |
|---|---:|
| `filled` (`filled_trades`) | `7` |
| `unfilled` (`unfilled_expired`) | `1` |
| `skipped_portfolio_tier2` (`skipped_portfolio_tier2_limit`) | `304` |
| **Total Kandidat Primary (`7 + 1 + 304`)** | **`312`** |

---

## 4. Breakdown First-Blocker Tier-2 (Total = 304)

| Kategori (`tier2_reason`) | Jumlah | Persentase dari 304 |
|---|---:|---:|
| `hard_daily_loss` | `0` | `0.00%` |
| `soft_daily_loss` | `0` | `0.00%` |
| `max_concurrent_positions` | `304` | `100.00%` |
| `duplicate_ticker` | `0` | `0.00%` |
| `allocation_cap` | `0` | `0.00%` |
| `other` | `0` | `0.00%` |
| **Total** | **`304`** | **`100.00%`** |

Seluruh `304` baris tercatat membawa `audit_note = "Tier-2 max concurrent positions reached (3/3)"`. Rincian per baris (`signal_id`, `ticker`, `decision_date`, `audit_note`, `tier2_reason`) tersimpan di [`tier2-skipped-audit.jsonl`](tier2-skipped-audit.jsonl).

---

## 5. Caveat Metodologis (First-Blocker Distribution)

- Baseline ini adalah **first-blocker distribution**, **bukan** seluruh pelanggaran batas risiko yang terjadi bersamaan.
- Pada commit `1928013`, pemeriksaan Tier-2 dievaluasi berurutan (`hard_daily_loss` → `soft_daily_loss` → `max_concurrent_positions` → `duplicate_ticker` → `allocation_cap`) dan berhenti pada aturan pertama yang terpicu.
- Begitu 3 posisi simultan aktif (`3/3`), seluruh `304` kandidat berikutnya tertahan pada `max_concurrent_positions` sebelum `duplicate_ticker` maupun `allocation_cap` dievaluasi. Nilai `0` pada kategori di bawahnya tidak berarti batas tersebut tidak ikut terlanggar.

---

## 6. Status Fase

- **P0-C:** implementasi teknis dilaporkan selesai (*vertical slice* simulator shadow + Evidence Ledger + golden replay), **validasi empiris masih terbuka**.
- **P0-A / P0-B / P0-D:** tetap **`OPEN`**.
- **`Statistical PASS`:** **belum tercapai** (sampel pendek 26 hari BEI, net expectancy Primary `-0,21 R`).

---

## 7. Langkah Berikutnya

1. Menambahkan `Tier2SkipReason` terstruktur beserta snapshot numerik kondisi portofolio saat skip.
2. Memperketat append-only Evidence Ledger.
3. Memisahkan laporan Primary **tanpa Tier-2** dan **dengan Tier-2**.
4. Melanjutkan ke evaluasi **multi-periode dan multi-regime** setelah jalur data P0-A memadai.
