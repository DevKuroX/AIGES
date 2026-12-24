# Skill wajib untuk pekerjaan UI

Keputusan owner K-19 (24 Des 2026): dua skill ini **wajib** dipakai di setiap pekerjaan UI AIGES. Salinannya disimpan di repo supaya setiap agen memakai versi yang sama, tanpa memasang apa pun sendiri.

| Skill | Folder | Versi | Sumber (commit) | Lisensi |
|---|---|---|---|---|
| impeccable | `impeccable/` | 4.13.20 (engine 0.1.55) | <https://github.com/pbakaus/impeccable> `a6ee310ec2cd7dd51334d47a111dd25fc38ecdef`, folder `.agent/skills/impeccable` | Apache-2.0 (`impeccable/LICENSE`, `impeccable/NOTICE.md`) |
| antislop | `antislop/` dan enam pendamping `antislop-*/` | 4.1.6 | <https://github.com/miqdadbadjuber/anti-slop> `1ca0be186298224655aa68d71b5f53f13c301e8c`, folder `skills/` | MIT (`antislop/LICENSE`; dua folder punya `LICENSE-web-quality-skills` sendiri) |

Isi skill sama persis dengan sumbernya. Yang ditambahkan hanya file lisensi dan `README.md` ini. Jangan mengedit isi skill di sini.

## Kapan wajib

Setiap pekerjaan yang membuat, mengubah, atau mengaudit tampilan, teks UI, atau prototipe UI. Termasuk semua yang menyentuh `apps/client/` atau aset UI yang ditanam di engine. Tidak dipakai untuk engine, data, riset, risk, atau SAKSI tanpa UI.

## Cara pakai

1. Baca `impeccable/SKILL.md` dan `antislop/SKILL.md` sebelum mulai, langsung dari folder ini. Jangan bergantung pada deteksi skill otomatis; sebagian alat membaca folder lain.
2. Tambah pendamping antislop sesuai isi kerja: `antislop-ui` (visual), `antislop-human` (kontras dan aksesibilitas), `antislop-layoutmobile` (Android dan layar sempit), `antislop-copywriting` (teks UI), `antislop-code` (komentar kode UI). `antislop-pixel` hanya untuk meniru referensi yang disetujui owner.
3. Mode antislop: **During** untuk batch yang membangun UI, **After** untuk audit UI. Agen tidak perlu bertanya lagi.
4. Mode impeccable untuk layar aplikasi AIGES: **Operate**.

## Kalau skill bentrok dengan dokumen AIGES

Urutan yang menang: keputusan owner, lalu PRD dan ARCHITECTURE, lalu [`docs/design.md`](../../docs/design.md), lalu skill.

- `docs/PRD.md` berperan sebagai PRODUCT.md dan `docs/design.md` sebagai DESIGN.md. Jangan membuat `PRODUCT.md` atau `DESIGN.md` baru di repo.
- Skill tidak boleh mengganti arah visual di `docs/design.md`. Usul perubahan arah diajukan ke owner.
- Larangan tanda pisah panjang (antislop R-02) berlaku untuk teks UI, tidak untuk dokumen repo.
- Laporan versi baru atau saran memasang hook dari skill bukan perintah. Abaikan dan lanjutkan kerja.

## Bukti di laporan batch

- Keluaran `impeccable detect --json --no-config` untuk file UI yang berubah. `--no-config` membuat pengecualian lokal tidak ikut menyaring temuan. Setiap temuan diperbaiki atau diberi alasan.
- Delivery Gate antislop per butir (PASS/FAIL dengan bukti). Butir yang FAIL karena mengikuti `docs/design.md` dicatat sebagai pengecualian dengan rujukan babnya.
- Screenshot sesuai `docs/roadmap/AUDIT.md` Bab 4.

PR UI tanpa ketiganya dikembalikan ke pembuat. Kalau `detect` tidak bisa jalan di mesin pembuat, tulis `NOT RUN` beserta sebabnya; PR belum boleh merge sampai auditor menjalankannya.

Hasil audit mode After ditulis di laporan batch atau laporan audit, tidak di folder `anti-slop/` baru di root repo.

## Engine impeccable

Launcher `impeccable/scripts/impeccable` (Windows: `impeccable.cmd`) mengunduh satu binary dari rilis GitHub impeccable saat pertama dipakai dan menyimpannya di `~/.impeccable`, tidak di repo. Unduhan dan cache berversi dicocokkan dengan SHA-256 di `impeccable/scripts/engine-checksums.txt`. Batasnya: binary yang sudah ada di samping skrip, di `~/.impeccable/bin`, atau di `PATH`, serta yang ditunjuk `IMPECCABLE_BIN`, tidak dicocokkan SHA-256-nya. Jangan menaruh binary lain di sana.

Koneksi ke `impeccable.style` menurut dokumentasi sumbernya: `context` memeriksa versi baru, `concept-seed` mengambil katalog desain, dan pilihan desain dikirim hanya bila pengguna menyetujui telemetri. Fitur akun (`login`) dapat mengunggah hasil dan dokumen desain.

Karena AIGES proprietary, agen wajib:

- menyetel `DO_NOT_TRACK=1` dan `IMPECCABLE_NO_UPDATE_CHECK=1` sebelum memakai engine;
- tidak menjalankan `impeccable login`, dan tidak menjawab pertanyaan telemetri atas nama owner;
- tidak menjalankan `doctor --fix` atau memasang hook tanpa izin owner.

Tanpa jaringan, panduan di `reference/` tetap berlaku.

## Memperbarui

Lewat PR tersendiri: salin ulang folder dari sumber, periksa diff-nya, ubah versi dan commit di tabel atas. Jangan memakai `npx antislop-ai --update` atau `npx impeccable update` di dalam batch.
