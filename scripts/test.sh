#!/bin/sh
# Builds everything first: the end-to-end tests start the real worker binary.
set -e
cd "$(dirname "$0")/.."
cargo all
cargo test-all "$@"
cd apps/desktop && pnpm test
