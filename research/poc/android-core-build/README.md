# PoC-03 — Build core untuk target Android (`aarch64-linux-android`)

| Atribut | Nilai |
|---|---|
| PoC | PoC-03 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), task `T0-19` |
| Pertanyaan | Apakah core dapat di-build untuk Android? |
| Keputusan terkait | `OD-16` (tetap terbuka; PoC ini tidak mengubahnya) |
| Status | **Menunggu owner** — NDK/SDK Android, target Rust Android, dan emulator belum terpasang di lingkungan kerja; tidak ada build/test yang dijalankan |
| Tanggal | 19 Desember 2026 |

## Metode yang direncanakan

1. Build crate core untuk target `aarch64-linux-android`:
   - `aiges-domain`
   - `aiges-data`
   - `aiges-research`
   - `aiges-risk-event`
   - `aiges-saksi-stats`
   - `aiges-storage`
2. Jalankan test crate core di emulator/perangkat Android.
3. Laporkan hasil apa adanya, termasuk crate yang gagal (mis. `aiges-storage` dengan `rusqlite` fitur `bundled` yang harus mengompilasi SQLite C lewat NDK, dan `aiges-data` dengan `liblzma`/`zip` LZMA).

Kriteria lulus PoC-03: build dan test core lulus untuk target tersebut.

## Pemeriksaan lingkungan (19 Desember 2026)

Lingkungan: Windows x86_64 (MSYS/Git Bash), `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1`, `rustup 1.29.3`.

| Pemeriksaan | Hasil |
|---|---|
| `ANDROID_HOME` | kosong |
| `ANDROID_SDK_ROOT` | kosong |
| `ANDROID_NDK_HOME` | kosong |
| `ANDROID_NDK_ROOT` | kosong |
| `rustup target list --installed` | hanya `x86_64-pc-windows-gnu` (target `aarch64-linux-android` belum terpasang) |
| `adb`, `emulator`, `sdkmanager`, `avdmanager`, `ndk-build`, `cargo-ndk` | tidak ditemukan di `PATH` |
| `%LOCALAPPDATA%\Android\Sdk` | tidak ada |

Karena tidak ada NDK/SDK/emulator dan owner melarang instalasi SDK/NDK besar tanpa izin, **tidak ada instalasi yang dilakukan** dan belum ada hasil build/test. Status task: **menunggu owner**.

## Yang perlu diinstal (daftar persis)

Semua komponen berukuran besar (ratusan MB s.d. beberapa GB) dan memerlukan persetujuan owner:

1. **Android SDK Command-line Tools (Windows)** — unduh dari halaman resmi Android Developers (`commandlinetools-win-*.zip`), ekstrak ke `%LOCALAPPDATA%\Android\Sdk\cmdline-tools\latest`, lalu set `ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk` dan `ANDROID_SDK_ROOT=%LOCALAPPDATA%\Android\Sdk`.
2. **Platform & build tools**:
   ```bash
   sdkmanager --licenses
   sdkmanager "platform-tools" "platforms;android-35" "build-tools;35.0.0"
   ```
3. **Android NDK r27 LTS** (disarankan `27.2.12479018`):
   ```bash
   sdkmanager "ndk;27.2.12479018"
   ```
   lalu set `ANDROID_NDK_HOME=%LOCALAPPDATA%\Android\Sdk\ndk\27.2.12479018`.
4. **Target Rust**:
   ```bash
   rustup target add aarch64-linux-android
   ```
5. **Helper linker (opsional, disarankan)**:
   ```bash
   cargo install cargo-ndk
   ```
   Tanpa `cargo-ndk`, linker/CC diatur manual, mis. `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%ANDROID_NDK_HOME%\toolchains\llvm\prebuilt\windows-x86_64\bin\aarch64-linux-android35-clang.cmd` dan `CC_aarch64_linux_android` ke compiler yang sama.
6. **Emulator/perangkat untuk menjalankan test**:
   - Emulator Android + system image arm64: `sdkmanager "emulator" "system-images;android-35;google_apis;arm64-v8a"` lalu buat AVD `avdmanager create avd -n aiges-arm64 -k "system-images;android-35;google_apis;arm64-v8a"`.
   - Catatan: pada host Windows x86_64, emulasi `arm64-v8a` umumnya tidak dipercepat/terbatas; perangkat fisik arm64 via `adb` (atau runner arm64) lebih dapat diandalkan. Ini perlu dikonfirmasi saat eksekusi.

## Perintah yang akan dijalankan setelah komponen tersedia

```bash
# Build core untuk Android
cargo ndk -t arm64-v8a build --locked \
  -p aiges-domain -p aiges-data -p aiges-research \
  -p aiges-risk-event -p aiges-saksi-stats -p aiges-storage

# Siapkan test binary untuk target Android (eksekusi di emulator/perangkat)
cargo ndk -t arm64-v8a test --locked --no-run \
  -p aiges-domain -p aiges-data -p aiges-research \
  -p aiges-risk-event -p aiges-saksi-stats -p aiges-storage
```

Test binary lalu dijalankan di emulator/perangkat (mis. lewat `adb push` + `adb shell` atau runner cargo yang memakai `adb`).

## Hasil

Belum ada. Tidak ada build maupun test yang dijalankan karena toolchain Android tidak tersedia. Tidak ada klaim lulus.

## Risiko/keterbatasan yang harus diverifikasi saat eksekusi

- `aiges-storage` memakai `rusqlite` dengan fitur `bundled`, sehingga SQLite C harus dikompilasi silang oleh NDK; kegagalan `cc`/linker NDK adalah risiko utama.
- `aiges-data` memakai `liblzma` dan `zip` fitur LZMA (kode C) yang juga perlu dikompilasi silang dengan NDK.
- `aiges-domain` memakai `toml`/`serde`/`rust_decimal`/`sha2` (Rust murni) — kandidat paling mungkin berhasil lebih dulu.
- Test yang bergantung pada `tempfile`/filesystem mungkin memerlukan direktori yang dapat ditulis di emulator/perangkat.
- `OD-16` tidak berubah: PoC ini hanya membuktikan kemampuan build/test core, bukan keputusan apakah engine boleh berjalan di Android.
