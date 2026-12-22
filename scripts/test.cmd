@echo off
rem Builds everything first: the end-to-end tests start the real worker binary.
cd /d "%~dp0.." || exit /b 1
cargo build --workspace || exit /b 1
cargo test --workspace %* || exit /b 1
cd apps\desktop && pnpm test
