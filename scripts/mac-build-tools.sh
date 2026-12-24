#!/usr/bin/env bash
# Keep missing release tools inside the runner. Never replace a system installation.
set -euo pipefail
prefix="${RUNNER_TEMP:?}/quirehut-tools"
mkdir -p "$prefix/bin"
export PATH="$prefix/bin:$PATH"

build_tool() (
  name=$1
  url=$2
  digest=$3
  work=$(mktemp -d "$RUNNER_TEMP/quirehut-tool.XXXXXXXX")
  trap 'rm -rf "$work"' EXIT
  cd "$work"
  curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 "$url" -o source.tar.xz
  echo "$digest  source.tar.xz" | shasum -a 256 -c -
  tar -xf source.tar.xz
  cd "$name"
  if [[ "$name" == nasm-* ]]; then
    ./configure --prefix="$prefix"
    make -j"$(sysctl -n hw.ncpu)" nasm
    install -m 755 nasm "$prefix/bin/nasm"
  else
    ./configure --prefix="$prefix" --disable-shared
    make -j"$(sysctl -n hw.ncpu)"
    make install
    ln -sf pkgconf "$prefix/bin/pkg-config"
  fi
)

if [[ "${RUNNER_ARCH:?}" == X64 ]]; then
  if ! command -v nasm >/dev/null; then
    build_tool nasm-3.02 https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.xz \
      87336eba53b4acfe917424ab5d500d2b0054d9f5148d35c2273ccf2cfb712f0d
  fi
  nasm -v
fi
if ! command -v pkg-config >/dev/null; then
  build_tool pkgconf-3.0.11 https://distfiles.ariadne.space/pkgconf/pkgconf-3.0.11.tar.xz \
    d0cd841bc8e55b9da888106c00dc256d05b7d1d8e5a46f4be4eb4c5125bd2dc4
fi
pkg-config --version
echo "$prefix/bin" >> "${GITHUB_PATH:?}"
