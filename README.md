<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="104" alt="QuireHut logo">

# QuireHut

**Work with PDFs, pictures, documents and tables on your own computer.**<br>
Free and open source. No account, no uploads, no watermarks, no tracking.

[![Version](https://img.shields.io/github/v/release/golam-sorwar/QuireHut?color=0D5C36&label=version)](https://github.com/golam-sorwar/QuireHut/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/total?color=0D5C36&label=downloads)](https://github.com/golam-sorwar/QuireHut/releases)
[![Tests](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml/badge.svg)](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)
![Windows, macOS and Linux](https://img.shields.io/badge/Windows_·_macOS_·_Linux-0D5C36)

**[Download](#download)** · [What it does](#what-it-does) · [Next version](#in-the-next-version) · [First steps](#first-steps) · [Command line](#command-line) · [Build it](#build-it-yourself) · [Contribute](#contribute)

</div>

![Rewriting a paragraph in a PDF, with the page list on the left and text settings on the right](docs/screenshots/edit-pdf.webp)

<sub>The pictures on this page show the next version. The tools of 0.4.0 are the same unless [listed below](#in-the-next-version), but its sidebar and toolbars look different.</sub>

## Why QuireHut

Most PDF websites ask you to send them your file. QuireHut does the work on your computer instead.

- **Private.** Your files never leave your computer. Every tool works without a connection, and the application collects nothing.
- **Careful.** Your original is never changed unless you choose *Replace*. When something can't be done without a loss, QuireHut says so before or after saving.
- **Complete.** More than 70 tools for PDFs, pictures, scans, Markdown, video and sound in one window, for one file or a whole folder.
- **Free.** No paid version, no page limits, and nothing added to your files.

<a id="install"></a>

## Download

This is version 0.4.0. [What is new in it](CHANGELOG.md#040--markdown-studio)

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11, 64-bit | [**Installer** (.exe, 425 MB)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe) | Open the file and follow the steps |
| **Mac with Apple silicon** (M1 or later), macOS 12+ | [**Disk image** (.dmg, 147 MB)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel**, macOS 12+ | [**Disk image** (.dmg, 155 MB)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Package** (.deb, 159 MB)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb) | `sudo apt install ./QuireHut-linux-x64.deb` |
| **Other recent Linux**, 64-bit | [**AppImage** (229 MB)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon. On Linux there is also a [graphical setup](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64-setup.tar.gz): extract it and run `python3 QuireHut-Setup/install.py`.

<details>
<summary><b>How often it was downloaded</b></summary>

| File | Downloads of the latest version |
| --- | --- |
| Windows | ![Windows: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-windows-x64-setup.exe?label=&color=0D5C36) |
| Mac, Apple silicon | ![Mac, Apple silicon: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-macos-apple-silicon.dmg?label=&color=0D5C36) |
| Mac, Intel | ![Mac, Intel: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-macos-intel.dmg?label=&color=0D5C36) |
| Ubuntu and Debian | ![Ubuntu and Debian: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-linux-x64.deb?label=&color=0D5C36) |
| Linux AppImage | ![Linux AppImage: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-linux-x64.AppImage?label=&color=0D5C36) |
| Linux graphical setup | ![Linux graphical setup: downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/latest/QuireHut-linux-x64-setup.tar.gz?label=&color=0D5C36) |

GitHub counts how often a file was fetched, not who fetched it. The application itself reports nothing.

</details>

> [!WARNING]
> **Three things to watch in 0.4.0.** They are fixed in the next version.
>
> - **Redaction:** marking an area removes nothing by itself. Press **Remove marked content** before you save, then open the saved file and search for what should be gone.
> - **Adding to a page:** text or a drawing you have prepared is left out of the saved file until you press **Add to page**, or **Add** for a comment.
> - **Page numbers** print as 000001. Write the text as `{bates} / {total}` and set **Bates digits**, which then appears, to 1.

<a id="opening-it-on-a-mac"></a>

### The first start

**On a Mac, the easy way** is one line in *Terminal*. It downloads QuireHut, compares it with the published checksum, installs it and opens it. The same line updates it later. You can [read the script](packaging/install-mac.sh) first.

```sh
curl -fsSL https://raw.githubusercontent.com/golam-sorwar/QuireHut/main/packaging/install-mac.sh | bash
```

With the downloads above, your computer asks you to confirm once, because the installers are not signed yet:

| System | What you see | What to do |
| --- | --- | --- |
| Windows | *Windows protected your PC* | Choose **More info**, then **Run anyway** |
| Mac | *"QuireHut" Not Opened* | Choose **Done**, not *Move to Trash*. Open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**. The button stays for about an hour |

You can check your download first: its SHA-256 must match the line in [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt). Every installer is built in public by [this workflow](.github/workflows/release.yml). Read more about [signing](docs/signing.md).

### Nothing else to install

Word, Excel and PowerPoint files, video and sound, 60 languages for reading scans and the archive check all work straight away. Only [translation models](docs/models.md) and [rarer languages](docs/help.md#recognise-text-in-scans) are added from files, because all of them together would take several gigabytes.

<details>
<summary><b>Update, remove, or solve a problem</b></summary>

**Update:** download the new version and install it over the old one. Version 0.4.0 keeps the settings, history and recipes of earlier versions. It never goes online, so it doesn't look for updates. To hear about new versions, choose **Watch → Custom → Releases** at the top of this page.

**Remove:** use *Installed apps* on Windows, drag it to the Bin on a Mac, or run `sudo apt remove quire-hut`.

| What you see | What to do |
| --- | --- |
| The Mac application doesn't start | Check that you have the file for your processor, and macOS 12 or later |
| The *Open Anyway* button is missing | Try to open the application again, then look again. If it stays away, run `xattr -dr com.apple.quarantine "/Applications/QuireHut.app"` in *Terminal*. This removes the mark macOS puts on downloads, for this application only |
| `apt` reports missing packages | The package needs Ubuntu 24.04, Debian 13 or later. Try the AppImage |
| The AppImage does nothing | Install FUSE (`sudo apt install libfuse2t64`), or start it with `--appimage-extract-and-run` |
| Something else | [Report it](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your system and its version |

</details>

## What it does

| | |
| --- | --- |
| **Edit PDFs** | Rewrite paragraphs in their own font, also onto the next page, and move, resize, restyle or delete text, pictures and shapes. Find and replace, page numbers, watermarks and bookmarks |
| **Review and sign** | Comment, highlight, compare two versions, build and fill forms, sign with a certificate |
| **Protect** | Redact so that the content is really gone, set passwords, remove hidden details before sharing |
| **Organise** | Merge, split, extract, rotate, crop and reorder pages. Booklets, posters and several pages on a sheet |
| **Scan and read** | Scan on Linux, with profiles for ID cards, receipts and books. Clean pages, and turn them into text you can search, copy and edit, in 60 languages |
| **Convert** | Bank statements and other tables to Excel. PDF to Word, PowerPoint, CSV, Markdown, web page and PDF/A. Office files, web pages, Markdown and pictures to PDF |
| **Markdown** | [Markdown Studio](docs/help.md#markdown-studio): write with a live preview, tables, formulas, [diagrams, charts and maps](docs/diagrams.md). Save as PDF, Word, web page or pictures, with templates, a cover and numbered contents |
| **Pictures** | Resize to exact sizes, compress below an exact number of bytes, crop, adjust, enlarge, remove backgrounds. JPG, PNG, WebP, AVIF, TIFF, SVG and more |
| **Prepare for upload** | Meet the size, format and dimensions a website asks for, checked on the saved file |
| **Print** | Booklets, posters, several pages on a sheet, and both sides on a one-sided printer |
| **Video and sound** | Convert, trim, crop, compress, divide, join and repair. Subtitles, watermarks, stills, and the sound of a video |
| **Many files** | Batches, saved recipes, folders that are watched, copies that are read back and compared, and a [command line](#command-line) |

[Every format](docs/formats.md) · [What it can't do yet](docs/limitations.md)

| | |
| --- | --- |
| ![The home page with a search box and everyday tools](docs/screenshots/home-light.webp) | ![The home page in dark colours](docs/screenshots/home-dark.webp) |
| ![Markdown Studio with the source, a table and a diagram beside their preview](docs/screenshots/markdown.webp) | ![All tools, sorted by kind](docs/screenshots/all-tools.webp) |
| ![Making a picture smaller, compared with the original](docs/screenshots/compress.webp) | ![Resizing a picture, in dark colours](docs/screenshots/resize-dark.webp) |

<a id="in-the-next-version"></a>

### In the next version

These are in the source code and not in the 0.4.0 downloads yet. You can try them if you [build it yourself](#build-it-yourself).

| | |
| --- | --- |
| **A calmer window** | Home, All tools, Batch, History and Settings in the sidebar, with your own pinned tools below. An open file stays in its tab from one tool to the next |
| **[Data Studio](docs/help.md#data-studio)** | Compare two tables from Excel, CSV, JSON, XML, web pages or Markdown, and save the rows that differ |
| **[Files](docs/help.md#files)** | Rename many files, compare and sync two folders, and pack or open ZIP and TAR, each with a preview first |
| **[Developer Tools](docs/help.md#developer-tools)** | JSON, regular expressions, Base64, tokens, logs, colours, QR codes and barcodes, without a website |
| **Reading** | Read aloud with the voices of your computer, focus mode, a magnifier, and search in every open PDF |
| **Scanning and printing** | Choose the output apart from the profile, scan one page again, print several files in order with a proof copy |
| **[Updates](docs/help.md#updates)** | Look for a new version when you ask. Checking by itself is off until you turn it on |

> [!IMPORTANT]
> The next version starts with new settings, because it keeps them in a folder of its own. History, recipes and presets of 0.4.0 don't appear in it, so note down what you need first.

## First steps

1. **Open** QuireHut and drop a file anywhere in the window, or choose **Open files**.
2. **Pick a tool.** Type what you want under *Find a tool*, such as "smaller" or "merge".
3. **Save a copy.** Your original stays as it was.

Three things to try:

- **Change a word in a PDF:** open it, choose **Edit original** and **Type** (in the next version, **Edit** and **Type**), click a paragraph and write.
- **Make a file fit an upload limit:** choose **Compress PDF** or **Compress image** and give the largest size, such as 200 KB.
- **Search a scan:** choose **Recognise text**. The page looks the same, and its words can be found and copied.

The [help pages](docs/help.md) explain every part, with keyboard shortcuts.

## Command line

The same engine works in scripts:

```sh
quirehut-cli compress --max 200KB scan.pdf -o out
quirehut-cli resize --width 600 --height 600 --mode cover photo.jpg -o out
quirehut-cli markdown README.md --contents -o out
quirehut-cli recognise scan.pdf -o out
quirehut-cli run --recipe recipe.json *.jpg -o out --dry-run
quirehut-cli help
```

> [!NOTE]
> In version 0.4.0 the command is still called `foliofern`. Use that name in its place. The commands in the second block below come with the next version.

```sh
quirehut-cli compare old.docx new.docx
quirehut-cli data --help            # compare two spreadsheets
quirehut-cli folders --help         # compare two folders
quirehut-cli rename --help          # rename many files, with a preview
```

After installing the `.deb`, the command is ready to use. On other systems it stands beside the application:

| System | Path |
| --- | --- |
| Windows | `%LOCALAPPDATA%\QuireHut\quirehut-cli.exe` |
| Mac | `/Applications/QuireHut.app/Contents/MacOS/quirehut-cli` |

Results can be printed as JSON. Passwords are asked for, never taken as arguments.

## Build it yourself

You need [Rust](https://rustup.rs) (stable), [Node](https://nodejs.org) 26, [pnpm](https://pnpm.io) 12, NASM and a few system libraries, which [CONTRIBUTING.md](CONTRIBUTING.md#set-up) lists for each system. Then:

```sh
git clone https://github.com/golam-sorwar/QuireHut
cd QuireHut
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

- **Report a problem** or suggest something in the [issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose). Use a made-up file, never a private one.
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
