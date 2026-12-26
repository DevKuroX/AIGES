# Dev Note: Kalender ekonomi dan berita, batas desain dan celah

| Atribut | Nilai |
|---|---|
| Tanggal | 26 Desember 2026 |
| Jenis | Dokumen pendukung. **Bukan source of truth dan bukan perintah implementasi.** Keputusannya ada di K-43 ([`ROADMAP.md`](../roadmap/ROADMAP.md) Bab 3.5) dan PRD Bab 15 |
| Dipakai oleh | P0A-06 (kalender), P0B-09 (Event Gate), P11-03 (berita), P12-04 (uji kontribusi berita) |

## 1. Arahan desain owner: kalender ekonomi

Prinsip: kalender adalah konteks dan pengendali risiko, bukan sumber sinyal.

1. **Jendela risiko sebelum rilis.** Entry baru diblokir sebelum rilis, dengan durasi per kategori event dan instrumen. Posisi terbuka mengikuti aturan risiko terpisah dan tidak otomatis ditutup hanya karena ada event.
2. **Isi minimum P0:** event, negara, waktu rilis, kategori, dan tingkat kepentingan. Angka aktual, forecast, dan previous bukan kebutuhan P0.
3. **Relevansi per mata uang.** Setiap event dihubungkan ke mata uang yang terdampak. Event satu negara tidak dianggap sama penting untuk semua pair.
4. **Versi dan provenance.** Setiap versi jadwal disimpan beserta waktu publikasi, waktu pengambilan, perubahan, dan sumbernya. Jadwal lama tidak ditimpa tanpa jejak.
5. **Operasional.** Hormati batas akses, pakai cache dan pengambilan terjadwal, dan identitas aplikasi yang jelas. Feed gagal atau data kedaluwarsa tidak boleh dianggap "tidak ada event".
6. **Forecast adalah sumber terpisah.** Konsensus dari penyedia komersial tidak dicampur dengan data resmi tanpa provenance.

## 2. Arahan desain owner: berita

- Berita adalah data riset wajib P1. Ketersediaannya bukan izin untuk memicu trading.
- Rekaman memuat paling sedikit waktu publikasi, waktu pertama diterima AIGES, sumber, identitas artikel, dan versi atau koreksi artikel.
- Tanpa waktu pertama diterima, simulasi historis bisa memakai berita yang sebenarnya belum tersedia pada waktu itu.

## 3. Belum diputuskan

- Durasi blackout sebelum dan sesudah rilis.
- Perilaku saat kalender gagal diperbarui atau kedaluwarsa. `FR-EVENT-08` baru menetapkan bahwa statusnya harus eksplisit.
- Tingkat dampak event per instrumen.
- Cara mengambil data tiap sumber.
- Sumber berita dan sumber discovery.

## 4. Celah yang perlu dijawab di spesifikasi

Catatan auditor, bukan keputusan.

- **Kelengkapan.** Kalender resmi gratis belum tentu mencakup semua event relevan. Kalender bank sentral umumnya memuat keputusan suku bunga, sedangkan inflasi dan tenaga kerja biasanya dirilis kantor statistik. Cakupannya harus diukur, dan yang tidak tercakup ditulis eksplisit.
- **Histori jadwal.** Uji historis butuh jadwal yang diketahui saat itu. Belum dicek apakah sumber resmi menyediakan versi lamanya.
- **Batas akhir jendela.** Penguncian harus punya batas waktu, supaya kegagalan sumber tidak mengunci selamanya tanpa terlihat.
- **Event tak terjadwal** tidak ada di kalender. Itu tugas deteksi shock di P0B-09.
- **Penyimpanan.** P0A-06 tertulis tanpa migrasi, sedangkan Bab 1 butir 4 meminta setiap versi jadwal disimpan. Dicek ulang saat P0A-06 naik ke `Siap`.
- **Berita yang ditarik belakangan** tidak punya waktu pertama diterima yang asli. Perlakuannya ditetapkan di P11-03, dan tidak boleh diklaim point-in-time.

## 5. Status pengecekan sumber kalender

Dicek 26 Des 2026 dari halaman dokumentasinya. **Belum ada sumber yang diuji dengan pengambilan data asli.**

| Sumber | Yang terlihat di halaman resmi |
|---|---|
| Federal Reserve | Daftar feed RSS, termasuk kebijakan moneter: <https://www.federalreserve.gov/feeds> |
| BLS (AS) | Feed tenaga kerja, CPI, dan PPI: <https://www.bls.gov/feed/>; kalender `.ics`: <https://www.bls.gov/help/hlpical.htm>; bot yang berlebihan atau tanpa kontak bisa diblokir: <https://www.bls.gov/bls/blsterms.htm> |
| BEA (AS) | Jadwal dalam ICS dan JSON; jadwal pernah bergeser: <https://www.bea.gov/news/schedule> |
| ECB, BoE, BoJ, SNB, BoC, RBA, RBNZ | Belum dicek |
