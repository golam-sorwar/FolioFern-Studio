#!/bin/bash
# Installs QuireHut, or updates it, on a Mac:
#   curl -fsSL https://raw.githubusercontent.com/golam-sorwar/FolioFern-Studio/main/packaging/install-mac.sh | bash
# A browser marks its downloads, and macOS then refuses applications that are not registered with Apple.
# A file fetched by this command carries no such mark. Instead, it is compared with the published checksum.
# Settings, history and unsaved work stand elsewhere and are not touched.
set -euo pipefail

main() {
  [ "$(uname)" = Darwin ] || { echo "This is for Macs. See the install guide for other systems." >&2; exit 1; }
  local from="${QUIREHUT_FROM:-https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download}"
  local to="${QUIREHUT_TO:-/Applications}" kind=intel
  # A terminal running under Rosetta calls itself Intel, so the processor is asked.
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] && kind=apple-silicon
  local file="FolioFern-Studio-macos-$kind.dmg"
  [ -w "$to" ] || { to="$HOME/Applications"; mkdir -p "$to"; }
  if pgrep -xq foliofern-studio; then
    echo "QuireHut is open. Save your work, close it and run this again." >&2
    exit 1
  fi

  work=$(mktemp -d)
  trap 'hdiutil detach -quiet "$work/image" 2>/dev/null || true; rm -rf "$work"' EXIT
  echo "Downloading QuireHut…"
  curl -fL --progress-bar -o "$work/$file" "$from/$file"
  curl -fsSL -o "$work/sums" "$from/SHA256SUMS.txt"
  (cd "$work" && grep -E "  $file\$" sums | shasum -a 256 -c - >/dev/null) || {
    echo "The download differs from the published checksum. Nothing was installed." >&2
    exit 1
  }
  mkdir "$work/image"
  # The image shows the licence and waits for an answer.
  yes | PAGER=cat hdiutil attach "$work/$file" -nobrowse -readonly -mountpoint "$work/image" >/dev/null || true
  [ -d "$work/image/QuireHut.app" ] || { echo "The disk image could not be opened." >&2; exit 1; }

  # Copied beside the old version first, so that an interruption leaves one that works.
  rm -rf "$to/.QuireHut.new"
  ditto "$work/image/QuireHut.app" "$to/.QuireHut.new"
  codesign --verify --deep --strict "$to/.QuireHut.new"
  rm -rf "$to/QuireHut.app"
  mv "$to/.QuireHut.new" "$to/QuireHut.app"
  # Up to version 0.2.0 the application had another name.
  local old="$to/FolioFern Studio.app"
  if [ "$(defaults read "$old/Contents/Info" CFBundleIdentifier 2>/dev/null || true)" = studio.foliofern.desktop ]; then
    rm -rf "$old"
  fi
  echo "QuireHut is in $to. Your settings and history were kept."
  [ -n "${QUIREHUT_QUIET:-}" ] || open "$to/QuireHut.app"
}
# Everything stands in a function, so a download that breaks off runs nothing.
main
