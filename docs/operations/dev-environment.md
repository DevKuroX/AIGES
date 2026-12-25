# Dua environment dev: laptop dan VPS

Keputusan owner (25 Des 2026): laptop Windows dan VPS Ubuntu 24.04 setara dan berdiri sendiri. Tidak ada yang menjadi "server utama".

| Jenis | Tempat | Cara pindah |
|---|---|---|
| Kode, docs, migrasi | Git | push dan pull |
| Data pasar baseline, snapshot SQLite, checksum | Google Drive (folder privat) | `aiges-data.ps1` |
| Secret, API key, password, `.env` | Mesin masing-masing | tidak pernah dipindahkan lewat Git, Drive, atau paket data |

## VPS

Salin `tools/dev-env/setup-ubuntu.sh` ke VPS, lalu:

```bash
./setup-ubuntu.sh install --dry-run   # lihat dulu semua perintahnya
./setup-ubuntu.sh install             # tambah --swap 4G bila perlu
# login GitHub, isi git config user.name dan user.email, lalu:
git clone <url repo> ~/aiges/AIGES
~/aiges/AIGES/tools/dev-env/setup-ubuntu.sh doctor
```

`doctor` harus `semua PASS`. Repo ini memakai format objek SHA-256: Git minimal 2.42 (Ubuntu 24.04 membawa 2.43) dan tidak butuh git config khusus.

Agen dipasang sendiri karena butuh login akun:

- Claude CLI: [panduan resmi](https://code.claude.com/docs/en/setup), mendukung Ubuntu 20.04 ke atas.
- Antigravity CLI (`agy`): [README resmi](https://github.com/google-antigravity/antigravity-cli) dan [cara login](https://antigravity.google/docs/install?tab=cli). Bisa di server tanpa layar: lewat SSH ia mencetak URL login untuk dibuka di browser laptop.
- Pilihan lain: Antigravity App di laptop [tersambung ke VPS lewat SSH](https://antigravity.google/docs/ssh/).

## Laptop

Butuh Git for Windows 2.42 ke atas, Rust `stable`, dan Visual Studio Build Tools (C++). Python tidak wajib untuk paket data.

## Memindahkan data

Satu script untuk kedua arah. Di laptop (PowerShell, dari folder repo):

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File tools\dev-env\aiges-data.ps1 pack `
  -Source "$env:LOCALAPPDATA\AIGES\p0a" -Out "$env:USERPROFILE\aiges-pack" -Machine laptop
```

Ulangi dengan `-Source data` untuk folder `data\` di repo. Unggah file `.zip` **dan** `.zip.sha256` ke Drive. Di VPS, taruh keduanya di `~/aiges/data/masuk` (misalnya unduh di laptop lalu `scp`), kemudian:

```bash
pwsh -NoProfile -File tools/dev-env/aiges-data.ps1 verify  -Archive ~/aiges/data/masuk/<nama>.zip
pwsh -NoProfile -File tools/dev-env/aiges-data.ps1 restore -Archive ~/aiges/data/masuk/<nama>.zip -Dest ~/aiges/data/restore
```

Yang perlu diketahui:

- Database disalin lewat online backup SQLite, jadi aman walau sedang dipakai. File lain yang berubah saat dikemas menggagalkan paket; hentikan engine dulu bila recorder sedang jalan. File `-wal` dan `-shm` bisa tertinggal di sebelah DB asli; itu normal.
- Paket ditolak bila ada nama atau isi yang mirip secret, link, folder `.git`, atau `integrity_check` tidak `ok`. Bila sebuah file memang bukan secret atau tidak perlu dibawa, lewati dengan `-Exclude "folder/file.log;folder-lain"`; pengecualian tercatat di manifest.
- Pemindai tidak bisa membaca isi `.atks`, `.bi5`, xz, atau arsip bertingkat. Jumlahnya dicetak, dan ditandai `not-scannable-compressed` di manifest.
- Checksum membuktikan file utuh, bukan siapa pembuatnya. Jaga folder Drive tetap privat. Manifest memuat path asli, termasuk nama user Windows.
- `restore` memeriksa semua checksum sebelum menulis, tidak pernah menimpa, dan memberi nama sendiri: `<snapshot_id>/aiges.snapshot-<snapshot_id>.sqlite`, hanya baca.

**DB utama hanya satu.** Hasil restore adalah salinan. Untuk eksperimen, salin lagi ke nama baru dan perlakukan sebagai DB eksperimen. Jangan menggabungkan dua DB dan jangan mengirim salinan kembali sebagai pengganti DB utama. Backup, upgrade versi, dan rollback DB ada di batch [`P0A-13`](../roadmap/batches/P0A-13-db-backup-upgrade.md), bukan di sini.

## Kredensial demo Exness di VPS (K-33)

Worker di Linux membaca `~/.config/aiges/exness-demo.env` (atau `$XDG_CONFIG_HOME/aiges/exness-demo.env`). Hanya untuk akun demo; akun real ditolak sebelum data apa pun diminta.

| Baris | Isi |
|---|---|
| `EXN_APIKEY=` | API key |
| `EXN_PRIVATE_KEY=` | Private key Ed25519: hex, Base64, atau PEM di dalam tanda kutip |
| `EXN_DEMO_ACCOUNT_ID=` | Nomor akun demo |
| `EXN_DISCOVERY_BASE_URL=` | Alamat discovery Exness, `https://` |

- Isi yang sama dengan Windows Credential Manager (JSON atau Base64) juga diterima.
- Nama baris selain di atas diabaikan. Pesan error menyebut baris atau nama field, tidak pernah isinya.
- Jangan membuka file ini di sesi agen, dan jangan menaruhnya di repo, Drive, atau paket data.

## Yang masih hanya bisa di Windows

- Windows Credential Manager sebagai tempat kredensial. Akses Exness sendiri bisa di kedua mesin.
- **Windows Service** (`apps/worker/src/service_windows.rs`) dan PoC-02.
- PoC jembatan MT5.

Build, test, clippy, riset dengan data hasil restore, dan suite SAKSI bisa di kedua mesin.

## Aturan supaya agen tidak bertabrakan

1. Satu batch = satu branch = satu worktree = satu agen. Agen lain tidak menyentuh branch itu, di mesin mana pun.
2. Sebelum mulai: `git fetch`, lalu cek branch dan PR yang terbuka. Dua batch boleh paralel hanya bila saling menyebut di `Paralel dengan` dan daftar `Touches`-nya tidak bertumpuk ([aturan batch](../roadmap/batches/README.md) Bab 2).
3. Buat worktree dengan `setup-ubuntu.sh worktree <branch>` di VPS atau `git worktree add` di laptop. Setiap worktree punya `CARGO_TARGET_DIR` sendiri.
4. Pindah mesin = commit dan push di mesin lama, baru `git fetch` di mesin baru. Jangan menyalin folder repo lewat Drive.
5. Jangan force-push branch yang dikerjakan agen lain.

## Ukuran VPS

Diukur 25 Des 2026 di sandbox berspesifikasi sama (Ubuntu 24.04, 2 vCPU, 8 GB), **bukan di VPS asli**. Commit `2e436d4`, rustc 1.97.0, crate sudah terunduh, `CARGO_INCREMENTAL` bawaan, beban lain ringan (load sebelum mulai 0,18).

| Langkah | Waktu | Puncak RAM semua proses | `target/` |
|---|---|---|---|
| `cargo build --workspace --locked`, target kosong | 79 dtk | 466 MB | 0,8 GB |
| lalu `cargo test --workspace --locked` | 104 dtk | 544 MB | 1,9 GB |
| test ulang tanpa perubahan | 58 dtk | 147 MB | |
| test ulang sesudah `crates/storage/src/lib.rs` disentuh | 65 dtk | 311 MB | 2,1 GB |

2 vCPU dan 8 GB cukup untuk satu build penuh; swap tidak dibutuhkan untuk itu. Batasnya CPU, jadi maksimal dua build bersamaan. Hapus folder `~/aiges/target/<branch>` sesudah branch di-merge.
