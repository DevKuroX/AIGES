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

- Keluaran `impeccable detect --json` untuk file UI yang berubah. Setiap temuan diperbaiki atau diberi alasan.
- Delivery Gate antislop per butir (PASS/FAIL dengan bukti).
- Screenshot sesuai `docs/roadmap/AUDIT.md` Bab 4.

PR UI tanpa ketiganya dikembalikan ke pembuat.

## Engine impeccable

Launcher `impeccable/scripts/impeccable` (Windows: `impeccable.cmd`) mengunduh satu binary dari rilis GitHub impeccable saat pertama dipakai, lalu mencocokkan SHA-256-nya dengan `impeccable/scripts/engine-checksums.txt`. Binary disimpan di `~/.impeccable`, tidak di repo. Launcher juga menghubungi `impeccable.style` untuk memeriksa versi baru. Tanpa jaringan, panduan di `reference/` tetap berlaku; tulis `NOT RUN` untuk pemeriksaan yang tidak jalan.

## Memperbarui

Lewat PR tersendiri: salin ulang folder dari sumber, periksa diff-nya, ubah versi dan commit di tabel atas. Jangan memakai `npx antislop-ai --update` atau `npx impeccable update` di dalam batch.
