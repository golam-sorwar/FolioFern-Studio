#!/bin/bash
# Installs QuireHut, or updates it, on a Mac:
#   curl -fsSL https://raw.githubusercontent.com/golam-sorwar/QuireHut/main/packaging/install-mac.sh | bash
# A browser marks its downloads, and macOS then refuses applications that are not registered with Apple.
# A file fetched by this command carries no such mark. Instead, it is compared with the published checksum.
# Settings, history and unsaved work stand elsewhere and are not touched.
set -euo pipefail

bundle_version() {
  local info="$1/Contents/Info.plist" version identifier
  identifier=$(plutil -extract CFBundleIdentifier raw "$info") || return 1
  version=$(plutil -extract CFBundleShortVersionString raw "$info") || return 1
  if [ -L "$1" ] || [[ "$identifier" != studio.foliofern.desktop && "$identifier" != studio.quirehut.desktop ]] ||
     [[ ! "$version" =~ ^[0-9]+[.][0-9]+[.][0-9]+$ ]]; then
    echo "Cannot confirm the QuireHut version at $1. Nothing was replaced." >&2
    return 1
  fi
  printf '%s\n' "$version"
}

older_than() {
  awk -v a="$1" -v b="$2" 'BEGIN {
    split(a, v, "[.]"); split(b, w, "[.]")
    for (i=1; i<=3; i++) if (v[i]+0 != w[i]+0) exit (v[i]+0 < w[i]+0 ? 0 : 1)
    exit 1
  }'
}

main() {
  [ "$(uname)" = Darwin ] || { echo "This is for Macs. See the install guide for other systems." >&2; exit 1; }
  local from="${QUIREHUT_FROM:-https://github.com/golam-sorwar/QuireHut/releases/latest/download}"
  local to="${QUIREHUT_TO:-/Applications}" kind=intel
  # A terminal running under Rosetta calls itself Intel, so the processor is asked.
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] && kind=apple-silicon
  local file="QuireHut-macos-$kind.dmg"
  [ -w "$to" ] || { to="$HOME/Applications"; mkdir -p "$to"; }
  if pgrep -xq QuireHut || pgrep -xq foliofern-studio; then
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

  local candidate="$work/image/QuireHut.app" target="$to/QuireHut.app"
  local version current staged
  version=$(bundle_version "$candidate") || return 1
  if [ -e "$target" ] || [ -L "$target" ]; then
    current=$(bundle_version "$target") || return 1
    if older_than "$version" "$current"; then
      echo "QuireHut $current is newer than the download ($version). Keeping the installed version." >&2
      return 1
    fi
  fi
  # Stage on the destination volume. Keep the previous app until the replacement succeeds.
  staged=$(mktemp -d "$to/.QuireHut.XXXXXXXX")
  if ! ditto "$candidate" "$staged/QuireHut.app" ||
     ! codesign --verify --deep --strict "$staged/QuireHut.app"; then
    rm -rf "$staged"
    return 1
  fi
  if pgrep -xq QuireHut || pgrep -xq foliofern-studio; then
    rm -rf "$staged"
    echo "QuireHut opened during the download. Save your work and close it before updating." >&2
    return 1
  fi
  if [ -d "$target" ]; then
    mv "$target" "$staged/previous.app" || return 1
  fi
  if ! mv "$staged/QuireHut.app" "$target"; then
    if [ -d "$staged/previous.app" ]; then
      mv "$staged/previous.app" "$target" || echo "Recover the previous app from $staged/previous.app" >&2
    fi
    return 1
  fi
  rm -rf "$staged"
  # Up to version 0.2.0 the application had another name.
  local old="$to/FolioFern Studio.app"
  if [ "$(defaults read "$old/Contents/Info" CFBundleIdentifier 2>/dev/null || true)" = studio.foliofern.desktop ]; then
    rm -rf "$old"
  fi
  echo "QuireHut $version ($kind) is in $to. Your settings and history were kept."
  [ -n "${QUIREHUT_QUIET:-}" ] || open "$to/QuireHut.app"
}
# Everything stands in a function, so a download that breaks off runs nothing.
main
