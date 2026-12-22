<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="104" alt="QuireHut logo">

# QuireHut

**Edit PDFs, pictures and documents on your own computer.**<br>
Free and open source. No account, no uploads, no watermarks, no tracking.

[![Version](https://img.shields.io/github/v/release/golam-sorwar/FolioFern-Studio?color=0D5C36&label=version)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest)
[![Tests](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml/badge.svg)](https://github.com/golam-sorwar/FolioFern-Studio/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)
![Windows, macOS and Linux](https://img.shields.io/badge/Windows_·_macOS_·_Linux-0D5C36)

**[Download](#download)** · [What it does](#what-it-does) · [First steps](#first-steps) · [Command line](#command-line) · [Build it](#build-it-yourself) · [Contribute](#contribute)

</div>

![Rewriting a paragraph in a PDF, with the page list on the left and text settings on the right](docs/screenshots/edit-pdf.png)

## Why QuireHut

Most PDF websites ask you to send them your file. QuireHut does the work on your computer instead.

- **Private.** Your files never leave your computer. The application works without a connection and collects nothing.
- **Careful.** Your original is never changed unless you choose *Replace*. When something can't be done without a loss, QuireHut says so before or after saving.
- **Complete.** More than 60 tools for PDFs, pictures, scans and documents in one window, for one file or a whole folder.
- **Free.** No paid version, no page limits, and nothing added to your files.

<a id="install"></a>

## Download

> [!NOTE]
> QuireHut was called **FolioFern Studio** until recently. The current version, 0.2.0, still installs under that name. The next version carries the new name and look, as in the pictures here.

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11, 64-bit | [**Installer** (.exe, 319 MB)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-windows-x64-setup.exe) | Open the file and follow the steps |
| **Mac with Apple silicon** (M1 or later), macOS 12+ | [**Disk image** (.dmg, 42 MB)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel**, macOS 12+ | [**Disk image** (.dmg, 47 MB)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Package** (.deb, 49 MB)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.deb) | `sudo apt install ./FolioFern-Studio-linux-x64.deb` |
| **Other recent Linux**, 64-bit | [**AppImage** (118 MB)](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon. On Linux there is also a [graphical setup](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/FolioFern-Studio-linux-x64-setup.tar.gz): extract it and run `python3 FolioFern-Setup/install.py`.

<a id="opening-it-on-a-mac"></a>

### The first start

The installers are not signed yet, because certificates cost money every year. So your computer asks you to confirm once:

| System | What you see | What to do |
| --- | --- | --- |
| Windows | *Windows protected your PC* | Choose **More info**, then **Run anyway** |
| Mac | *"FolioFern Studio" Not Opened* | Choose **Done**, not *Move to Trash*. Open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**. The button stays for about an hour |

You can check your download first: its SHA-256 must match the line in [SHA256SUMS.txt](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest/download/SHA256SUMS.txt). Every installer is built in public by [this workflow](.github/workflows/release.yml). Read more about [signing](docs/signing.md).

### Optional extras

Most tools work straight after installing. These need something more in version 0.2.0:

| For | You need |
| --- | --- |
| Word, Excel and PowerPoint to PDF | [LibreOffice](https://www.libreoffice.org/download/), found automatically |
| Video and sound | [FFmpeg and FFprobe](docs/media-pack.md) |
| Reading scans in other languages than English | [Language files](docs/help.md#recognise-text-in-scans) |
| Translating | [Translation models](docs/models.md) |

<details>
<summary><b>Update, remove, or solve a problem</b></summary>

**Update:** download the new version and install it over the old one. The application never goes online, so it doesn't look for updates. To hear about new versions, choose **Watch → Custom → Releases** at the top of this page.

**Remove:** use *Installed apps* on Windows, drag it to the Bin on a Mac, or run `sudo apt remove folio-fern-studio`.

| What you see | What to do |
| --- | --- |
| The Mac application doesn't start | Check that you have the file for your processor, and macOS 12 or later |
| The *Open Anyway* button is missing | Try to open the application again, then look again. If it stays away, run `xattr -dr com.apple.quarantine "/Applications/FolioFern Studio.app"` in *Terminal*. This removes the mark macOS puts on downloads, for this application only |
| `apt` reports missing packages | The package needs Ubuntu 24.04, Debian 13 or later. Try the AppImage |
| The AppImage does nothing | Install FUSE (`sudo apt install libfuse2t64`), or start it with `--appimage-extract-and-run` |
| Something else | [Report it](https://github.com/golam-sorwar/FolioFern-Studio/issues/new/choose) with your system and its version |

</details>

## What it does

| | |
| --- | --- |
| **Edit PDFs** | Rewrite text in its own font, and move, resize, restyle or delete text, pictures and shapes. Find and replace, page numbers, watermarks and bookmarks |
| **Review and sign** | Comment, highlight, compare two versions, build and fill forms, sign with a certificate |
| **Protect** | Redact so that the content is really gone, set passwords, remove hidden details before sharing |
| **Organise** | Merge, split, extract, rotate, crop and reorder pages. Booklets, posters and several pages on a sheet |
| **Read scans** | Turn scanned pages into text you can search, copy and edit |
| **Convert** | PDF to Word, Excel, PowerPoint, CSV, Markdown, web page and PDF/A. Office files, web pages, Markdown and pictures to PDF |
| **Pictures** | Resize to exact sizes, compress below an exact number of bytes, crop, adjust, enlarge, remove backgrounds. JPG, PNG, WebP, AVIF, TIFF, SVG and more |
| **Prepare for upload** | Meet the size, format and dimensions a website asks for, checked on the saved file |
| **Many files** | Batches, saved recipes, folders that are watched, and a [command line](#command-line) |

[Every format](docs/formats.md) · [What it can't do yet](docs/limitations.md)

| | |
| --- | --- |
| ![The home page with its favourite tools](docs/screenshots/home-light.png) | ![The home page in dark colours](docs/screenshots/home-dark.png) |
| ![Making a PDF smaller](docs/screenshots/compress.png) | ![Resizing a picture, in dark colours](docs/screenshots/resize-dark.png) |

## First steps

1. **Open** QuireHut and drop a file anywhere in the window, or choose **Open files**.
2. **Pick a tool.** Type what you want under *Find a tool*, such as "smaller" or "merge".
3. **Save a copy.** Your original stays as it was.

Three things to try:

- **Change a word in a PDF:** open it, choose **Edit original** and **Type**, click a paragraph and write.
- **Make a file fit an upload limit:** choose **Compress PDF** or **Compress image** and give the largest size, such as 200 KB.
- **Search a scan:** choose **Recognise text**. The page looks the same, and its words can be found and copied.

The [help pages](docs/help.md) explain every part, with keyboard shortcuts.

## Command line

The same engine works in scripts:

```sh
foliofern compress --max 200KB scan.pdf -o out
foliofern resize --width 600 --height 600 --mode cover photo.jpg -o out
foliofern run --recipe recipe.json *.jpg -o out --dry-run
foliofern help
```

After installing the `.deb`, `foliofern` is ready to use. On other systems it stands beside the application:

| System | Version 0.2.0 | Built from this page |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\FolioFern Studio\foliofern.exe` | `%LOCALAPPDATA%\QuireHut\foliofern.exe` |
| Mac | `/Applications/FolioFern Studio.app/Contents/MacOS/foliofern` | `/Applications/QuireHut.app/Contents/MacOS/foliofern` |

Results can be printed as JSON. Passwords are asked for, never taken as arguments.

## Build it yourself

You need [Rust](https://rustup.rs) (stable), [Node](https://nodejs.org) 26, [pnpm](https://pnpm.io) 12, NASM and a few system libraries, which [CONTRIBUTING.md](CONTRIBUTING.md#set-up) lists for each system. Then:

```sh
git clone https://github.com/golam-sorwar/FolioFern-Studio
cd FolioFern-Studio
node scripts/setup.mjs              # the PDF engine, checked by its hash
pnpm --dir apps/desktop install

scripts/dev.sh                      # start the application
scripts/test.sh                     # run every test
node scripts/package.mjs            # build an installer
```

On Windows, use `scripts\dev.cmd` and `scripts\test.cmd`. The installer appears in `target/release/bundle`.

### How it is put together

Files can come from anywhere, so the window never opens them itself. A separate process without network code does that work, and only one part of the application knows where your files are.

```mermaid
flowchart LR
  UI["Window<br/>Vue 3, TypeScript"] --> B["Broker<br/>files, sessions, settings"]
  CLI["Command line"] --> J
  B --> J["Queue"]
  J --> W["Worker process<br/>opens the files"]
  W --> E["Engines in Rust<br/>PDF, pictures, conversion"]
```

| Folder | Holds |
| --- | --- |
| `apps/desktop` | The window, built with Vue 3 and [Tauri 2](https://tauri.app) |
| `crates` | The Rust engines, the worker, the queue and the command line |
| `tests/ui` | Complete workflows, run in a real browser |
| `scripts`, `packaging` | Set-up, checks and installers |
| `docs` | Everything else worth knowing. Start with the [architecture](docs/architecture.md) |

## Contribute

You don't have to write code to help:

- **Report a problem** or suggest something in the [issues](https://github.com/golam-sorwar/FolioFern-Studio/issues/new/choose). Use a made-up file, never a private one.
- **Try it on Windows or a Mac.** So far only automatic checks have used it there, so a short report about your computer is worth a lot.
- **Pick a gap** from the [known limits](docs/limitations.md) and tell us in an issue that you are on it.

To change the code:

1. Fork the repository and [set it up](CONTRIBUTING.md#set-up).
2. Make one change, with a test that fails without it.
3. Run `scripts/test.sh` and open a pull request that says what gets better.

[CONTRIBUTING.md](CONTRIBUTING.md) has the details, and everybody follows the [code of conduct](CODE_OF_CONDUCT.md). AI agents read [AGENTS.md](AGENTS.md). Please report security problems [privately](SECURITY.md).

## Status

This is an early version, tested most on Linux. On Windows and Mac, automatic checks install it, convert files and open it, but nobody has used it there by hand yet. Keep copies of important files.

[Changes](CHANGELOG.md) · [Progress](docs/progress.md) · [Coverage of every requirement](docs/coverage.md) · [Performance](docs/performance.md) · [Known limits](docs/limitations.md)

## Licence

© 2026 Golam Sorwar. Licensed under [Apache-2.0](LICENSE): use, change and share it freely, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. The components it is built on are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
