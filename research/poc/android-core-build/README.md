# PoC-03 — Build core untuk target Android (`aarch64-linux-android`)

| Atribut | Nilai |
|---|---|
| PoC | PoC-03 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), task `T0-19` |
| Pertanyaan | Apakah core dapat di-build untuk Android? |
| Keputusan terkait | `OD-16` (tetap terbuka; PoC ini tidak mengubahnya) |
| Status | **Sebagian — build lulus, test belum dijalankan di perangkat** (6/6 crate ter-build dan test binary terbentuk; tidak ada perangkat/emulator terpasang sehingga test belum dieksekusi) |
| Tanggal | 19 Desember 2026 |

## Lingkungan eksekusi

Windows 10 Pro 19045 x86_64 (MSYS/Git Bash), `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1`, `rustup 1.29.3`.

| Komponen | Versi / lokasi |
|---|---|
| `ANDROID_HOME` / `ANDROID_SDK_ROOT` | `%LOCALAPPDATA%\Android\Sdk` |
| `ANDROID_NDK_HOME` | `%LOCALAPPDATA%\Android\Sdk\ndk\30.0.16248370` |
| Android NDK | `30.0.16248370` |
| Platform | `android-37.0` (platform android-37) |
| Build tools | `36.0.0` |
| Platform tools | `adb.exe` tersedia (`%LOCALAPPDATA%\Android\Sdk\platform-tools`) |
| Emulator | terpasang (`emulator`), **tanpa system image** |
| cmdline-tools | `latest` (`sdkmanager.bat`, `android.exe`); Java tidak ada di `PATH` |
| Target Rust | `aarch64-linux-android` terpasang |
| `cargo-ndk` | `4.1.2` |

Perangkat: `adb devices` → `List of devices attached` kosong (tidak ada perangkat/emulator yang terhubung).

## Metode

Build dan siapkan test binary untuk 6 crate core pada target `aarch64-linux-android` (ABI `arm64-v8a`, API minimum 21) memakai `cargo ndk`:

- `aiges-domain`
- `aiges-data`
- `aiges-research`
- `aiges-risk-event`
- `aiges-saksi-stats`
- `aiges-storage`

Tidak ada perubahan pada `Cargo.toml`/dependency crate.

## Perintah yang dijalankan

```bash
export ANDROID_HOME="$LOCALAPPDATA/Android/Sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/30.0.16248370"

# 1) Build core untuk Android (exit 0, 6m 08s)
cargo ndk -t arm64-v8a -P 21 build --locked \
  -p aiges-domain -p aiges-data -p aiges-research \
  -p aiges-risk-event -p aiges-saksi-stats -p aiges-storage

# 2) Bentuk test binary untuk target Android (exit 0, 1m 02s)
cargo ndk -t arm64-v8a -P 21 test --locked --no-run \
  -p aiges-domain -p aiges-data -p aiges-research \
  -p aiges-risk-event -p aiges-saksi-stats -p aiges-storage
```

## Hasil build dan test binary (19 Desember 2026)

Kedua perintah selesai dengan exit code 0. Seluruh dependency C (`libsqlite3-sys` bundled, `liblzma-sys`, `zip` LZMA) berhasil dikompilasi silang oleh toolchain NDK.

| Crate | Build (`aarch64-linux-android`) | `test --no-run` | Test binary (ELF AArch64, `e_machine=0xB7`) |
|---|---|---|---|
| `aiges-domain` | Lulus | Lulus | 19.750.528 byte |
| `aiges-data` | Lulus | Lulus | 31.150.512 byte |
| `aiges-research` | Lulus | Lulus | 18.757.936 byte |
| `aiges-risk-event` | Lulus | Lulus | 17.322.304 byte |
| `aiges-saksi-stats` | Lulus | Lulus | 19.327.792 byte |
| `aiges-storage` | Lulus | Lulus | 27.636.352 byte |

Catatan lokasi artefak: dengan `cargo-ndk 4.1.2` di Windows, rlib berada di `target/aarch64-linux-android/debug/libaiges_*.rlib` dan test binary berada di `target/aarch64-linux-android/debug/build/<crate>/<hash>/out/aiges_<crate>-<hash>` (terverifikasi ELF AArch64).

## Hasil eksekusi test di perangkat

**Belum dijalankan.** Tidak ada perangkat yang terhubung (`adb devices` kosong) dan tidak ada system image terpasang untuk emulator (hanya paket `emulator` yang terpasang). Karena itu tidak ada klaim test lulus di Android; yang terbukti baru bahwa seluruh crate core dan test binary-nya dapat di-build dan di-link untuk `aarch64-linux-android`.

Untuk menjalankan test di perangkat/emulator berikutnya:

1. Hubungkan perangkat arm64 dengan USB debugging aktif, atau pasang system image (`sdkmanager "system-images;android-37;google_apis;arm64-v8a"` lalu buat AVD; pada host Windows x86_64 emulasi arm64 umumnya lambat/tidak dipercepat).
2. `adb push` test binary dari `target/aarch64-linux-android/debug/build/<crate>/<hash>/out/` ke `/data/local/tmp/`, lalu jalankan lewat `adb shell`.
3. Test yang membutuhkan `tempfile`/filesystem memakai direktori sementara di perangkat; verifikasi izin tulis.

## Pemeriksaan host (bukti pendukung)

Dijalankan di host Windows yang sama pada branch yang sama:

| Perintah | Hasil |
|---|---|
| `cargo build --workspace --locked` | exit 0 |
| `cargo test --workspace --locked` | 104 passed, 0 failed |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |

## Risiko/keterbatasan

- **Runtime belum terverifikasi**: build/link sukses bukan bukti perilaku runtime di Android (mis. SQLite WAL di filesystem Android, `tempfile`, ukuran stack, API 21).
- **`aiges-storage`** (`rusqlite` fitur `bundled`) dan **`aiges-data`** (`liblzma`/`zip` LZMA) berhasil dikompilasi silang dengan NDK 30; risiko yang sebelumnya diperkirakan tidak terjadi pada build.
- **`cargo ndk` dan `sdkmanager`**: `sdkmanager.bat` di lingkungan ini memunculkan peringatan deprecated dan `android.exe sdk list` tidak mengembalikan daftar paket; versi terpasang diverifikasi langsung dari isi direktori SDK/NDK.
- **`OD-16` tidak berubah**: PoC ini hanya membuktikan kemampuan build core untuk Android, bukan keputusan apakah engine boleh berjalan di Android.
