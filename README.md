# FolioFern Studio

[![Tests](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml/badge.svg)](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml) [![Licence](https://img.shields.io/badge/licence-Apache--2.0-116449)](LICENSE)

A desktop application for PDFs and pictures that works entirely on your computer. No account, no uploads, no limits, no tracking.

- **PDFs:** read, search, rewrite paragraphs in their own fonts, move and restyle what is on the page, comment, fill and build forms, redact, organise, compress, protect, sign, compare, archive and print.
- **Pictures:** resize to exact sizes, compress below an exact number of bytes, crop, straighten, adjust, mark up, remove backgrounds, clean up photographed pages, and convert JPG, PNG, WebP, AVIF, TIFF, BMP, GIF, ICO, SVG and HEIC.
- **Documents:** Office files, web pages and Markdown to PDF; PDF to Word, PowerPoint, Excel, CSV, Markdown, HTML and text.
- **Many files at once:** batches, saved recipes, folder rules and a command line.

Your originals are never changed unless you choose Replace.

![Editing original text in a PDF](docs/screenshots/edit-pdf.png)

## Install

Free, with nothing to register. Choose the file for your computer:

| System | Download | Then |
| --- | --- | --- |
| Windows 10 or 11 | [Installer](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-windows-x64-setup.exe) | Open it. If a blue *Windows protected your PC* window appears, choose **More info**, then **Run anyway** |
| Mac with Apple silicon (M1 or later) | [Disk image](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-apple-silicon.dmg) | Drag the application to *Applications* and open it once. When macOS refuses, open **System Settings → Privacy & Security** and choose **Open Anyway** |
| Mac with Intel | [Disk image](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-intel.dmg) | The same as above |
| Ubuntu 24.04, Debian 13 or later | [.deb package](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.deb) | `sudo apt install ./FolioFern-Studio-linux-x64.deb` |
| Other recent Linux | [AppImage](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.AppImage) | `chmod +x` the file and open it |

**Why the warnings?** The installers are not signed, because a certificate costs money every year. You can check that a download is unchanged: its SHA-256 must match the line in [SHA256SUMS.txt](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/SHA256SUMS.txt). Every installer is built in public by [this workflow](.github/workflows/release.yml).

**Two optional extras**, found automatically once installed:

| For | Install |
| --- | --- |
| Converting Word, Excel and PowerPoint files | [LibreOffice](https://www.libreoffice.org/download/) |
| Recognising text in scans | [Tesseract](https://tesseract-ocr.github.io/tessdoc/Installation.html) |

To remove the application, use *Installed apps* on Windows, drag it to the Bin on a Mac, or run `sudo apt remove folio-fern-studio`.

## Status

This is an early version, tested most on Linux. See the [known limits](docs/limitations.md), [progress](docs/progress.md) and [coverage of every requirement](docs/coverage.md). Keep copies of important files.

## Build it yourself

[CONTRIBUTING.md](CONTRIBUTING.md) lists what to install. Then:

```sh
git clone https://github.com/golam-sorwar/FolioFern-Studio && cd FolioFern-Studio
node scripts/setup.mjs                 # PDF engine and background model, checked against pinned hashes
cd apps/desktop && pnpm install && cd ../..
scripts/dev.sh                         # Windows: scripts\dev.cmd
scripts/test.sh                        # Windows: scripts\test.cmd
node scripts/package.mjs               # an installer for this computer, in target/release/bundle
```

## Command line

```sh
foliofern resize --width 600 --height 600 --mode cover photo.jpg -o out
foliofern compress --max 200KB scan.pdf -o out
foliofern run --recipe recipe.json *.jpg -o out --dry-run
```

`foliofern help` lists every command. Results can be printed as JSON, and passwords are asked for, never taken as arguments.

## Documentation

| For | Read |
| --- | --- |
| Using the application | [Help](docs/help.md), [supported formats](docs/formats.md), [limits](docs/limitations.md) |
| Working on it | [Architecture](docs/architecture.md), [contributing](CONTRIBUTING.md), [rules](docs/specification-notes.md) |
| Checking it | [Progress](docs/progress.md), [coverage](docs/coverage.md), [performance](docs/performance.md), [security](SECURITY.md) |

## Licence

© 2026 Golam Sorwar. Licensed under [Apache-2.0](LICENSE): use, change and share it freely, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and `sbom.cdx.json`.

## Taking part

Ideas, reports and changes are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md), and use made-up files, never private ones.
