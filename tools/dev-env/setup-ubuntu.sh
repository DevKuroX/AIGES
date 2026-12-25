#!/usr/bin/env bash
# Menyiapkan VPS Ubuntu 24.04 sebagai environment dev AIGES. Aman dijalankan ulang.
# Panduan: docs/operations/dev-environment.md
set -euo pipefail

BASE="${AIGES_HOME:-$HOME/aiges}"
REPO="$BASE/AIGES"
MIN_GIT=2.42        # SHA-256 tidak lagi ditandai eksperimental sejak Git 2.42; Ubuntu 24.04 membawa 2.43
MIN_PYTHON=3.11     # versi di .github/workflows/ci.yml
MIN_DISK_GB=20
PWSH_VERSION=7.6.6
# build-essential: rusqlite, liblzma, dan ring mengompilasi kode C. tzdata: suite SAKSI memakai zoneinfo.
# libsqlite3-0: dipakai aiges-data.ps1.
PACKAGES=(build-essential pkg-config git curl ca-certificates python3 tzdata libsqlite3-0)
DRY=0
SWAP=""

usage() {
  cat <<'U'
Pakai: setup-ubuntu.sh <perintah>
  install [--dry-run] [--swap 4G]   pasang paket, Rust stable, PowerShell, folder kerja
  worktree <branch>                 buat worktree baru dari origin/main dan cetak CARGO_TARGET_DIR
  doctor                            periksa semuanya; exit 1 bila ada FAIL

--swap mati secara bawaan. Build penuh hanya memakai sekitar 0,5 GB RAM (lihat panduan), jadi swap
baru berguna sebagai pengaman bila beberapa agen dan build berjalan bersamaan.
Folder kerja: $AIGES_HOME (bawaan ~/aiges). Setiap perintah sudo dicetak sebelum dijalankan.
U
}

say() { printf '%s\n' "$*"; }
run() { printf '+'; printf ' %q' "$@"; printf '\n'; if [ "$DRY" = 0 ]; then "$@"; fi; }
root() { if [ "$(id -u)" = 0 ]; then run "$@"; else run sudo "$@"; fi; }
have() { command -v "$1" >/dev/null 2>&1; }
at_least() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1)" = "$2" ]; }   # at_least VERSI MINIMUM
load_cargo() { if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi; }
missing_packages() {
  local p
  for p in "${PACKAGES[@]}"; do
    [ "$(dpkg-query -W -f='${db:Status-Status}' "$p" 2>/dev/null)" = installed ] || printf '%s ' "$p"
  done
}

install_swap() {
  if [ -n "$(swapon --show --noheadings)" ]; then say "swap sudah aktif, dilewati"; return; fi
  if [ -e /swapfile ]; then say "/swapfile sudah ada, dilewati"; return; fi
  root fallocate -l "$SWAP" /swapfile
  root chmod 600 /swapfile
  root mkswap /swapfile
  root swapon /swapfile
  if ! grep -q '^/swapfile ' /etc/fstab; then
    root sh -c 'echo "/swapfile none swap sw 0 0" >> /etc/fstab'
  fi
}

do_install() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --dry-run) DRY=1 ;;
      --swap) SWAP="${2:-}"; shift
        [[ "$SWAP" =~ ^[1-9][0-9]*G$ ]] || { say "--swap butuh ukuran seperti 4G"; exit 2; } ;;
      *) usage; exit 2 ;;
    esac
    shift
  done
  . /etc/os-release
  [ "$ID" = ubuntu ] || { say "Hanya untuk Ubuntu, ini $ID"; exit 1; }
  local missing arch sha256
  tmp="$(mktemp -d)"   # bukan local: dibaca trap saat script keluar
  trap 'rm -rf "$tmp"' EXIT

  missing="$(missing_packages)"
  if [ -n "$missing" ]; then
    root apt-get update
    # shellcheck disable=SC2086
    root apt-get install -y $missing
  fi

  # Paket .deb resmi dengan versi dan SHA-256 terkunci (hashes.sha256 di rilis yang sama).
  # https://learn.microsoft.com/powershell/scripting/install/install-ubuntu
  if ! have pwsh; then
    arch="$(dpkg --print-architecture)"
    case "$arch" in
      amd64) sha256=9585f38ab5a026c3fc0995486e26e12050777960fef47a22dca98b577c5d27a7 ;;
      arm64) sha256=56aa313d5474602233e97a57104b661daf4a8c35fc91f1eb664938bcce8e11da ;;
      *) say "PowerShell tidak tersedia untuk $arch"; exit 1 ;;
    esac
    run curl -fsSL -o "$tmp/pwsh.deb" "https://github.com/PowerShell/PowerShell/releases/download/v$PWSH_VERSION/powershell_$PWSH_VERSION-1.deb_$arch.deb"
    run sh -c "echo '$sha256  $tmp/pwsh.deb' | sha256sum -c -"
    run chmod 755 "$tmp"   # supaya apt (user _apt) bisa membacanya
    root apt-get install -y "$tmp/pwsh.deb"
  fi

  # Tidak ada pin versi Rust di repo; CI memakai stable + clippy + rustfmt.
  # rustup dari apt Ubuntu; pemasangan lama dari rustup.rs tetap dipakai bila ada.
  load_cargo
  if ! have rustup; then root apt-get install -y rustup; fi
  run rustup toolchain install stable --profile minimal --component clippy --component rustfmt
  run rustup default stable

  # Repo SHA-256 tidak butuh git config khusus: `git clone` mengenali formatnya sendiri.
  run mkdir -p "$BASE/wt" "$BASE/target" "$BASE/data/masuk" "$BASE/data/restore"
  if [ -n "$SWAP" ]; then install_swap; fi

  say ""
  say "Langkah manual (butuh akun Anda):"
  say "  git config --global user.name / user.email, login GitHub, lalu: git clone <url repo> $REPO"
  say "  Claude CLI : https://code.claude.com/docs/en/setup"
  say "  Antigravity: https://antigravity.google/docs/install?tab=cli"
  say "Sesudah itu: setup-ubuntu.sh doctor"
}

do_worktree() {
  local branch="${1:-}" name
  git check-ref-format --branch "$branch" >/dev/null 2>&1 || { say "Nama branch tidak sah: '$branch'"; exit 2; }
  name="${branch//\//-}"
  run git -C "$REPO" fetch origin
  run git -C "$REPO" worktree add --no-track -b "$branch" "$BASE/wt/$name" origin/main
  say "cd $BASE/wt/$name && export CARGO_TARGET_DIR=$BASE/target/$name"
}

FAILS=0
check() { # check "nama" "keterangan" perintah...
  local name="$1" note="$2"
  shift 2
  if "$@" >/dev/null 2>&1; then say "PASS  $name  $note"; else say "FAIL  $name  $note"; FAILS=$((FAILS + 1)); fi
}
info() { say "INFO  $*"; }

do_doctor() {
  load_cargo
  . /etc/os-release
  local gitv pyv disk top miss a
  gitv="$(git --version 2>/dev/null | awk '{print $3}')"
  pyv="$(python3 -c 'import platform; print(platform.python_version())' 2>/dev/null || true)"
  top="$BASE"; while [ ! -d "$top" ]; do top="$(dirname "$top")"; done
  disk="$(df -BG --output=avail "$top" | tail -n1 | tr -dc 0-9)"
  miss="$(missing_packages)"

  check "Ubuntu 24.04" "$ID $VERSION_ID" test "$ID $VERSION_ID" = "ubuntu 24.04"
  check "paket apt" "kurang: ${miss:-tidak ada}" test -z "$miss"
  check "git >= $MIN_GIT" "${gitv:-tidak ada}" at_least "${gitv:-0}" "$MIN_GIT"
  check "git user.name/email" "" sh -c 'git config --global user.name && git config --global user.email'
  check "rustc stable" "$(rustc --version 2>/dev/null || true)" rustc --version
  check "clippy" "" cargo clippy --version
  check "rustfmt" "" cargo fmt --version
  check "python >= $MIN_PYTHON" "${pyv:-tidak ada}" at_least "${pyv:-0}" "$MIN_PYTHON"
  check "zona waktu Python" "America/New_York" python3 -c 'import zoneinfo; zoneinfo.ZoneInfo("America/New_York")'
  check "pwsh" "" pwsh -NoProfile -Command 'exit 0'
  check "disk kosong >= $MIN_DISK_GB GB" "$disk GB" test "$disk" -ge "$MIN_DISK_GB"
  check "folder kerja" "$BASE" test -d "$BASE/wt" -a -d "$BASE/target" -a -d "$BASE/data/restore"
  check "clone repo" "$REPO" git -C "$REPO" rev-parse --git-dir
  check "format objek sha256" "" sh -c '[ "$(git -C "$1" rev-parse --show-object-format)" = sha256 ]' _ "$REPO"
  check "Cargo.lock terbaca" "" cargo metadata --manifest-path "$REPO/Cargo.toml" --locked --no-deps --format-version 1

  info "CPU $(nproc), RAM $(free -m | awk '/^Mem:/{print $2}') MB, swap $(free -m | awk '/^Swap:/{print $2}') MB"
  for a in claude agy; do
    if have "$a"; then info "agen $a terpasang (login tidak diperiksa)"; else info "agen $a belum terpasang"; fi
  done
  say ""
  if [ "$FAILS" -gt 0 ]; then say "doctor: $FAILS FAIL"; exit 1; fi
  say "doctor: semua PASS"
}

case "${1:-}" in
  install) shift; do_install "$@" ;;
  worktree) shift; do_worktree "$@" ;;
  doctor) do_doctor ;;
  *) usage; exit 2 ;;
esac
