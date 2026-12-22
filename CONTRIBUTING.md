# Contributing

## Set up

You need Rust (stable), Node 22, pnpm 10 and NASM.

| System | Also install |
| --- | --- |
| Ubuntu 24.04 | `libwebkit2gtk-4.1-dev libheif-dev`; for tests `qpdf poppler-utils openssl tesseract-ocr{,-por,-spa,-ben} libreoffice python3-pil python3-numpy` |
| macOS 12 or later | Xcode command line tools, `brew install libheif nasm`; for tests `qpdf poppler openssl@3 tesseract tesseract-lang` and LibreOffice |
| Windows 10 or later | Visual Studio Build Tools with the C++ workload, WebView2; for tests `qpdf poppler openssl tesseract` and LibreOffice |

```sh
node scripts/setup.mjs                 # pinned PDF engine and background model
cd apps/desktop && pnpm install && cd ../..
```

## Everyday commands

| Task | macOS and Linux | Windows |
| --- | --- | --- |
| Run the application | `scripts/dev.sh` | `scripts\dev.cmd` |
| Run every test | `scripts/test.sh` | `scripts\test.cmd` |
| Build an installer | `node scripts/package.mjs` | `node scripts/package.mjs` |

`node tests/ui/run.mjs` drives complete workflows in Chromium against the real engine. It needs `apps/desktop/dist`, so run `pnpm build` first.

## Rules

1. Never commit personal files, keys or certificates. Fixtures come from `tests/fixtures/make.py` or are made inside a test.
2. Never weaken a safety rule to make a test pass. The rules are in `docs/specification-notes.md`.
3. Nothing may add the name of the application, its author or the computer's user to a person's files.
4. New operations go in `crates/core/src/ops.rs` first. The page, batches, recipes and command line then share them.
5. Say what a result lost. Add a warning code in the engine and plain words in `apps/desktop/src/lib/format.ts`.
6. Before sending a change: `cargo fmt`, `cargo check-all`, `pnpm format`, `pnpm build` and the tests. After a dependency change also run `node scripts/notices.mjs`.
