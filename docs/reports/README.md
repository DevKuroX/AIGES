# Laporan batch

Setiap batch di [`docs/roadmap/batches/`](../roadmap/batches/README.md) menulis laporannya ke `docs/reports/<ID batch>.md` dengan format Task Report 10 bagian, lalu ikut di-commit di PR batch itu. Dengan begitu laporan tetap ada saat pekerjaan pindah dari PC ke VPS atau ke sesi agen lain.

- Pemindai secret A-12 (`aiges-audit secret-scan`) berjalan di CI atas semua file ter-track, termasuk folder ini.
- Jangan memuat secret, nomor akun penuh, tick/candle mentah, atau data berlisensi. Cukup angka ringkasan dan potongan output.
- [`legacy/`](legacy/): laporan agen 20–21 Des 2026 yang sebelumnya hanya ada di `agent-reports/` (tidak ter-commit). Dipindahkan apa adanya, dengan nomor akun di-mask.
