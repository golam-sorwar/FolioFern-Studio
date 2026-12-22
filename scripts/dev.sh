#!/bin/sh
# Starts the desktop application with live reloading.
set -e
cd "$(dirname "$0")/.."
cargo all
cd apps/desktop && exec pnpm tauri dev
