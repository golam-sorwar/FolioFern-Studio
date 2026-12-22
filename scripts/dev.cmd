@echo off
rem Starts the desktop application with live reloading.
cd /d "%~dp0.." || exit /b 1
cargo build --workspace || exit /b 1
cd apps\desktop && pnpm tauri dev
