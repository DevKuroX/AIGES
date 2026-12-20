# AIGES — Checklist Packaging Rilis (NFR-02, A-12)

**Status:** Dry-run P0-A (belum ada artefak distribusi/installer; signing & installer masuk P2-E4).  
**Rujukan:** `docs/PRD.md` (`NFR-01`, `NFR-02`, `TP-06`), `docs/ARCHITECTURE.md` (`ADR-035`, `TO-02`).

## 1. Isi yang Boleh Masuk Paket Rilis (Dry-Run Engine Windows)
- [ ] Binary tunggal release yang dibangun dengan `--locked` (`aiges-worker.exe`), satu arsitektur target (`x86_64-pc-windows-msvc`).
- [ ] File konfigurasi versi non-rahasia di `config/*.toml` (tanpa nilai kredensial/secret).
- [ ] `LICENSE` dan catatan rilis / checksum SHA-256 artefak.

## 2. Artefak yang WAJIB Dikecualikan dari Paket Rilis
- [ ] Simbol debug (`*.pdb`) dan artefak perantara Cargo (`deps/`, `build/`, `incremental/`, `.fingerprint/`, `examples/`, `*.d`, `*.rlib`, `*.rmeta`, `*.exp`, `*.lib`, `.cargo-lock`).
- [ ] Duplikat build: dilarang menggabungkan `target/debug/` dan `target/release/`, atau direktori multi-arsitektur (`target/aarch64-linux-android/`, dll.) dalam satu paket.
- [ ] File kredensial dan lingkungan lokal: `.env`, `.env.*`, `*.pem`, `*.key`, `token*`, `*.token`, `credentials.*`, `secrets.*`.
- [ ] File cadangan dan log lokal: `*.bak`, `*.log`, `*.tmp`.
- [ ] Data pasar mentah atau database lokal: `data/`, `*.sqlite*`, `*.atks`, `*.bi5`.

## 3. Verifikasi Otomatis (Dry-Run)
Jalankan sebelum pengemasan rilis:
```powershell
cargo build --release -p aiges-worker --locked
cargo run --locked -p aiges-worker --bin aiges-audit -- secret-scan
cargo run --locked -p aiges-worker --bin aiges-audit -- packaging-audit --target-dir target --release-dir target/release
```
Untuk direktori staging rilis yang sudah disalin bersih (hanya binary + `config/` + `LICENSE`), tambahkan `--strict` agar exit ≠ 0 bila ada satu pun file terlarang.

## 4. Di Luar Scope P0-A (Ditangani di P2-E4)
- Code signing binary/installer, server lisensi, dan EULA (`P2-E4`, `OD-20`).
- Secret store headless Linux (`TO-02`).
