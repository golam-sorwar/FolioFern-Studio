<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" width="88" alt="">

# QuireHut

The screenshots below show QuireHut on the current main branch. The [published 0.2.0 installers](https://github.com/golam-sorwar/FolioFern-Studio/releases/tag/v0.2.0) still use the name **FolioFern Studio**.

**Edit PDFs and pictures offline. Convert video and audio with an optional local engine.**<br>
No account, no uploads, no limits, no tracking.

<a href="https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-windows-x64-setup.exe"><img alt="Download for Windows" src="https://img.shields.io/badge/Windows-Download-0D5C36?style=for-the-badge"></a>
<a href="https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-apple-silicon.dmg"><img alt="Download for a Mac with Apple silicon" src="https://img.shields.io/badge/Mac_Apple_silicon-Download-0D5C36?style=for-the-badge"></a>
<a href="https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-intel.dmg"><img alt="Download for a Mac with Intel" src="https://img.shields.io/badge/Mac_Intel-Download-0D5C36?style=for-the-badge"></a>
<a href="https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.deb"><img alt="Download the Debian and Ubuntu package" src="https://img.shields.io/badge/Linux_.deb-Download-0D5C36?style=for-the-badge"></a>
<a href="https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.AppImage"><img alt="Download the AppImage" src="https://img.shields.io/badge/Linux_AppImage-Download-0D5C36?style=for-the-badge"></a>

[![Version](https://img.shields.io/github/v/release/golam-sorwar/FolioFern-Studio?color=0D5C36)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest) [![Tests](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml/badge.svg)](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml) [![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)

[Install](#install) · [Features](#features) · [Help](docs/help.md) · [Build it yourself](#build-it-yourself) · [All versions](https://github.com/golam-sorwar/FolioFern-Studio/releases) · [Report a problem](https://github.com/golam-sorwar/FolioFern-Studio/issues/new/choose)

</div>

![Rewriting a paragraph in a PDF](docs/screenshots/edit-pdf.png)

## Features

- **PDFs:** read, search, rewrite paragraphs in their own fonts, move and restyle what is on the page, comment, fill and build forms, redact, organise, compress, protect, sign, compare, archive and print.
- **Pictures:** resize to exact sizes, compress below an exact number of bytes, crop, straighten, adjust, mark up, remove backgrounds, clean up photographed pages, and convert JPG, PNG, WebP, AVIF, TIFF, BMP, GIF, ICO and SVG. HEIC opens on Linux, and elsewhere with the codec of the system.
- **Documents:** Office files, web pages and Markdown to PDF; PDF to Word, PowerPoint, Excel, CSV, Markdown, HTML and text.
- **Reading and languages:** recognise text in scans, with English included and 128 languages to add, and translate documents with models you add.
- **Prepare for upload** checks the size, format and dimensions of a local copy. You decide where to send it.
- **Video and audio** tools use [local FFmpeg and FFprobe](docs/media-pack.md) to trim clips, compress video or extract audio. Default packages omit these engines.
- **Many files at once:** queue batches, change priority, pause between files and retry failures. Saved recipes, folder rules and the command line support repeat jobs.

Your originals are never changed unless you choose Replace.

| Resize a picture | Home, dark |
| --- | --- |
| ![Resizing a picture](docs/screenshots/resize-dark.png) | ![The home page in dark colours](docs/screenshots/home-dark.png) |

[Home in light mode](docs/screenshots/home-light.png) · [Image compression](docs/screenshots/compress.png) · [Compact layout](docs/screenshots/small-1024x640.png) · [User guide](docs/help.md)

## Install

Nothing to register, and no developer tools needed. Choose the file for your computer:

| System | Download | Then |
| --- | --- | --- |
| Windows 10 or 11 | [Installer](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-windows-x64-setup.exe) | Open it. If a blue *Windows protected your PC* window appears, choose **More info**, then **Run anyway** |
| Mac with Apple silicon (M1 or later) | [Disk image](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-apple-silicon.dmg) | Drag the application to *Applications* and open it once. When macOS refuses, open **System Settings → Privacy & Security** and choose **Open Anyway** ([steps](#opening-it-on-a-mac)) |
| Mac with Intel | [Disk image](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-intel.dmg) | The same as above |
| Ubuntu 24.04, Debian 13 or later | [.deb package](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.deb) | `sudo apt install ./FolioFern-Studio-linux-x64.deb` |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64-setup.tar.gz) | Extract the archive, then run `python3 FolioFern-Setup/install.py` |
| Other recent Linux | [AppImage](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.AppImage) | `chmod +x` the file and open it |

### Opening it on a Mac

The published 0.2.0 disk image contains **FolioFern Studio.app**. A build from current source uses **QuireHut.app**. Check the version and checksum before opening a downloaded app. If macOS blocks it, review [Apple’s guidance for opening apps safely](https://support.apple.com/en-us/102445).

### About the warnings

**Why the warnings?** The installers are not signed, because a certificate costs money every year. [How signing will work](docs/signing.md) is ready for when there is one. You can check that a download is unchanged: its SHA-256 must match the line in [SHA256SUMS.txt](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/SHA256SUMS.txt). Every installer is built in public by [this workflow](.github/workflows/release.yml).

The Windows file is about 320 MB because it carries Microsoft's WebView2, so it installs without internet. The others are 40 to 120 MB.

**Optional local components**

| For | Install |
| --- | --- |
| Converting Word, Excel and PowerPoint files | [LibreOffice](https://www.libreoffice.org/download/) |
| Video and audio conversion | [FFmpeg and FFprobe](docs/media-pack.md) |
| Translation | [Offline models](docs/models.md) |

Recognising text in scans works at once in English. [Other languages](docs/help.md#recognise-text-in-scans) are added from files.

**Update:** download the new version and install it over the old one. The application never goes online, so it does not look for updates. To hear about new versions, choose **Watch → Custom → Releases** on GitHub.

**Remove:** use *Installed apps* on Windows, drag it to the Bin on a Mac, or run `sudo apt remove folio-fern-studio`.

<details>
<summary><b>Installing does not work?</b></summary>

| What you see | What to do |
| --- | --- |
| *Windows protected your PC* | Choose **More info**, then **Run anyway** |
| *Apple could not verify…* | See [Opening it on a Mac](#opening-it-on-a-mac) |
| The Mac application does not start | Check **Apple menu → About This Mac**. "Chip: Apple" needs the Apple silicon file, "Processor: Intel" the Intel one. macOS 12 or later is needed |
| `apt` reports missing packages | The package needs Ubuntu 24.04, Debian 13 or later. Try the AppImage on another recent system |
| The AppImage does nothing | Install FUSE (`sudo apt install libfuse2t64`), or start it with `--appimage-extract-and-run` |
| Something else | [Report it](https://github.com/golam-sorwar/FolioFern-Studio/issues/new/choose) with your system and its version |

</details>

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

The command keeps the name `foliofern` so existing scripts work. For the published 0.2.0 builds, substitute `FolioFern Studio` for `QuireHut` in the paths below. On Linux it is ready to use after installing the `.deb`. Elsewhere, use its full path:

| System | Path |
| --- | --- |
| Windows | `%LOCALAPPDATA%\QuireHut\foliofern.exe` |
| Mac | `/Applications/QuireHut.app/Contents/MacOS/foliofern` |

`foliofern help` lists every command. Results can be printed as JSON, and passwords are asked for, never taken as arguments.

## Documentation

| For | Read |
| --- | --- |
| Using the application | [Help](docs/help.md), [supported formats](docs/formats.md), [limits](docs/limitations.md) |
| Working on it | [Architecture](docs/architecture.md), [contributing](CONTRIBUTING.md), [instructions for AI agents](AGENTS.md), [rules](docs/specification-notes.md) |
| Checking it | [Progress](docs/progress.md), [coverage](docs/coverage.md), [performance](docs/performance.md), [security](SECURITY.md) |

## Licence

© 2026 Golam Sorwar. Licensed under [Apache-2.0](LICENSE): use, change and share it freely, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and `sbom.cdx.json`.

## Taking part

Ideas, reports and changes are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md), and use made-up files, never private ones.
