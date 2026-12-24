<p align="center">
    <img src="https://img.shields.io/badge/status-P0%20Universal%20Foundation-0f766e?style=for-the-badge" title="Project status">
    <img src="https://img.shields.io/badge/license-Proprietary-d6b25e?style=for-the-badge" title="License">
</p>

# AIGES

AIGES adalah workspace analisis pasar dengan **research engine sebagai otak utama**, ditambah bot yang mengeksekusi transaksi secara terkontrol, untuk forex, saham global, dan crypto. Tujuannya mempermudah pekerjaan trader: analisis yang presisi, terkontrol, dan lebih cepat daripada analisis manual. Setiap sinyal diuji di simulator **SAKSI** dengan biaya realistis sebelum modal disentuh.

AIGES bukan bot yang memaksa transaksi 24 jam, dan tidak menjanjikan profit. Research engine bekerja terus; bot trading hanya bekerja saat ada momen yang didukung bukti.

Penjelasan lengkap tentang masalah, fitur, dan cara kerja ada di [`docs/PRD.md`](docs/PRD.md).

## Status

| | |
|---|---|
| Dokumentasi | Baseline v2 terkunci; perubahan lewat keputusan owner (versi berlaku tertulis di header tiap dokumen). Dokumen adalah referensi, kondisi aktual ditentukan kode dan test di `main` |
| Fase | P0-A (data) dan awal P0-B (research) berjalan. Posisi tiap task: [`docs/roadmap/STATUS.md`](docs/roadmap/STATUS.md) |
| Kode saat ini | Data H1 dan recorder tick forex Exness, kontrak forecast, Risk Tier 1 (proposal + portfolio), registry tim, ledger. Slice IDX lama hanya test regresi. Belum ada: strategi final, simulator SAKSI penuh, eksekusi order, UI |
| Kondisi kode | Lihat audit terbaru di [`docs/dev-notes/`](docs/dev-notes/) |
| Aplikasi client | Belum dibangun (P1) |

Posisi rinci dan urutan kerja ada di [`docs/roadmap/ROADMAP.md`](docs/roadmap/ROADMAP.md).

## Struktur repository

```text
.
├── Cargo.toml          # Rust workspace
├── apps/
│   └── worker/         # engine host (saat ini CLI headless)
├── crates/
│   ├── domain/         # tipe dan kontrak bersama
│   ├── data/           # adapter data, validasi, karantina (Exness; parser BEI sebagai regresi)
│   ├── research/       # Discovery dan Research Engine
│   ├── risk-event/     # Event Gate dan Risk Engine
│   ├── saksi-stats/    # simulator SAKSI dan statistik
│   └── storage/        # SQLite dan Evidence Ledger
├── docs/
│   ├── PRD.md          # source of truth produk
│   ├── ARCHITECTURE.md # source of truth teknis
│   ├── RULES.md        # aturan kerja
│   ├── design.md       # kontrak visual UI
│   ├── roadmap/        # roadmap dan milestone
│   ├── dev-notes/      # audit kode dan catatan teknis
│   ├── research/       # riset historis
│   └── archive/        # versi lama
└── research/           # skrip dan ringkasan riset (tanpa data mentah provider)
```

Struktur target (crate `api`, `execution`, dan client `apps/desktop`) ada di ARCHITECTURE Bab 4.

## Build dan test

Membutuhkan Rust stable.

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
```

Contoh menjalankan CLI dengan data sampel BEI yang tersedia secara lokal (data tidak disertakan di repository):

```bash
cargo run -p aiges-worker -- ingest-bei --dir data/bei --db data/aiges.sqlite
```

Data mentah provider disimpan di `data/` yang diabaikan git.

## Dokumentasi

| Dokumen | Isi |
|---|---|
| [`docs/PRD.md`](docs/PRD.md) | Masalah, visi, fitur, requirement, fase, kriteria penerimaan, keputusan owner |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Modul, kontrak teknis, runtime, tech stack, ADR |
| [`docs/roadmap/ROADMAP.md`](docs/roadmap/ROADMAP.md) | Posisi proyek, urutan kerja, traceability |
| [`docs/roadmap/milestones/`](docs/roadmap/milestones/) | Rincian per milestone (P0-A s.d. P2) |
| [`docs/ui/reference/`](docs/ui/reference/README.md) | Prototipe UI yang jalan: source of truth tampilan |
| [`docs/design.md`](docs/design.md) | Peta panel UI ke requirement dan aturan tampilan (semua platform) |
| [`docs/RULES.md`](docs/RULES.md) | Aturan kerja dan governance |
| [`AGENTS.md`](AGENTS.md) | Entry point coding agent |
| [`docs/dev-notes/`](docs/dev-notes/) | Audit kode dan catatan teknis |

Istilah penting (SAKSI, ABSTAIN, Market Discovery, level otomasi, dan lainnya) dijelaskan di PRD Bab 16.

## Kontribusi

AIGES tidak menerima kontribusi publik. Kontribusi hanya dari collaborator yang diundang owner, mengikuti [`docs/RULES.md`](docs/RULES.md) dan [`AGENTS.md`](AGENTS.md).

## Lisensi

Perangkat lunak proprietary. Hak cipta © 2026 DevKuroX, seluruh hak dilindungi. Penggunaan hanya berdasarkan perjanjian lisensi tertulis atau EULA yang menyertai rilis binary. Lihat [LICENSE](LICENSE).
