<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="104" alt="QuireHut logo">

# QuireHut

**Edit PDFs, prepare images, write Markdown and compare spreadsheets on your computer.**<br>
Free and open source for Windows, macOS and Linux. Works offline, without an account.

[![Version](https://img.shields.io/github/v/release/golam-sorwar/QuireHut?color=0D5C36&label=version)](https://github.com/golam-sorwar/QuireHut/releases/latest)
[![Tests](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml/badge.svg?event=pull_request)](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)

**[Website](https://quirehut.golamsorwar.com/)** · [What it does](#what-it-does) · [Download](#download) · [First steps](#first-steps) · [For developers and IT](#for-developers-and-it)

</div>

![A report open in the PDF editor: a paragraph being rewritten above a table, with the page list on the left and text settings on the right](docs/screenshots/show-pdf.webp)

QuireHut brings the file jobs of a working day into one desktop app: correct a contract, shrink a scan for an upload form, match payments to orders, or cut a video. Your files are processed on your own computer.

- **Private.** No upload, no account and no usage tracking. Automatic update checks are off by default.
- **Careful.** Results are saved as a new copy unless you choose to replace a file.
- **Honest.** If something could not be kept or done, QuireHut tells you.

## What it does

| You want to | QuireHut can |
| --- | --- |
| **Work with PDFs** | Rewrite text using available fonts, reorder pages, comment, fill and sign forms, redact, compare and compress toward a target size |
| **Prepare pictures** | Resize, crop, convert, remove a background and meet an upload limit |
| **Use paper documents** | Straighten a photo of a page and make scanned text searchable |
| **Check spreadsheets** | Compare two tables, find missing or changed rows, take tables out of a PDF into Excel |
| **Edit video and sound** | Convert, cut, join, add subtitles and record your screen |
| **Write documents** | Use Markdown with a live preview and save as PDF, Word or HTML |
| **Handle many files** | Repeat the same steps on a folder, rename, sync and verify copies |

| Compare spreadsheets | Straighten a photographed page |
| --- | --- |
| ![Orders compared with payments: totals for matched, changed and missing rows above each changed amount](docs/screenshots/data-studio.webp) | ![Four adjustable corners outline a photographed receipt before straightening](docs/screenshots/scan.webp) |
| **Cut and convert video** | **Write with a live preview** |
| ![A video preview above a timeline with adjustable start and end points, beside format and size settings](docs/screenshots/video.webp) | ![Markdown source for a garden plan beside a live preview of its table and flowchart](docs/screenshots/markdown.webp) |

The pictures show the version in development. [Step-by-step guides](https://quirehut.golamsorwar.com/tools.html) · [Supported formats](docs/formats.md) · [What it can't do yet](docs/limitations.md)

<a id="install"></a>

## Download

Links download the [latest release](https://github.com/golam-sorwar/QuireHut/releases/latest). Sizes are approximate and may change between releases.

| Your computer | Download | Size (v1.0.1) |
| --- | --- | ---: |
| **Windows** 10 or 11, x64 | [Installer (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe) | 433 MB |
| **Mac with Apple silicon**, macOS 12+ | [Disk image (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg) | 164 MB |
| **Mac with Intel**, macOS 12+ | [Disk image (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg) | 175 MB |
| **Ubuntu 24.04, Debian 13** or later, x64 | [Package (.deb)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb) | 170 MB |
| **Other recent Linux**, x64 | [AppImage](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage) | 238 MB |
| **Linux graphical setup**, x64 (GTK 3, Python 3 with PyGObject) | [Archive (.tar.gz)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64-setup.tar.gz) | 237 MB |

<a id="opening-it-on-a-mac"></a>

Windows and macOS may show a publisher warning. [Check your download](docs/download-safety.md) against the [release checksums](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) before opening it. See the [installation guide](docs/start.md) for setup steps.

## First steps

1. **Open** QuireHut and drop in a file.
2. **Search** for what you want to do, such as "compress" or "merge".
3. **Save a copy** and check the result.

More help: [user manual](docs/help.md) · [keyboard shortcuts](docs/shortcuts.md) · [troubleshooting](docs/troubleshooting.md) · [privacy and local storage](docs/privacy.md)

## For developers and IT

### Command line

The same engines run without the window, for scripts and scheduled jobs.

```console
$ quirehut-cli compress --max 200KB scan.pdf -o out
scan.pdf -> scan-compressed.pdf (172557 bytes)
  note: picture-quality pictures were saved at up to 96 DPI with quality 85

$ quirehut-cli recognise letters.pdf -o out
letters.pdf -> letters-searchable.pdf (183451 bytes)
  note: recognised 64 words on 2 pages, 1 uncertain
```

[Command line reference](docs/cli.md)

### Developer tools

Open **All tools → Developer Tools**. Explore records in [JSON Studio](https://quirehut.golamsorwar.com/developer-tools.html#json-studio), [clean and encode text](docs/developer-tools.md#text-encoding), [search large logs](docs/developer-tools.md#logs-env-compare), compare settings, inspect requests or [export printable PDF labels](docs/developer-tools.md#plan-a-batch). [Test emails locally](https://quirehut.golamsorwar.com/developer-tools.html#test-emails-locally) in **Email Sandbox** without delivering them. [Browse all eight tools](docs/developer-tools.md).

### How it is built

```mermaid
flowchart LR
  Page["Page<br>Vue, no file access"] --> Broker["Broker<br>files, sessions, settings"]
  Broker --> Queue["Queue<br>runs and limits jobs"]
  CLI["Command line"] --> Queue
  Queue --> Workers["Workers<br>open and process files"]
```

- **Rust and Tauri**, with a Vue interface. PDFium draws PDFs, Tesseract reads scans and FFmpeg handles video.
- **Files are opened in separate worker processes**, so a damaged file does not take the app down.
- **PDF edits are checked.** The page is read again, and an edit that touched anything else is refused.

[Architecture](docs/architecture.md) · [Security model](docs/security.md) · [Performance](docs/performance.md) · [Limits in full](docs/limits-reference.md)

### Build from source

Install the [prerequisites](CONTRIBUTING.md#set-up), then:

```sh
git clone https://github.com/golam-sorwar/QuireHut.git
cd QuireHut
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

On Windows, use `scripts\dev.cmd` for the last step.

## Contribute

- **Questions and tips:** [GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions)
- **Bugs and ideas:** [GitHub Issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose)
- **No GitHub account:** [info@golamsorwar.com](mailto:info@golamsorwar.com)
- **Security issues (private):** [Security advisories](https://github.com/golam-sorwar/QuireHut/security/advisories/new)

Please do not send confidential documents or credentials. [How to contribute](CONTRIBUTING.md) · [Changes in each version](CHANGELOG.md)

## Licence

[Apache-2.0](LICENSE). Free to use, change and share, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. QuireHut is built on [these components](THIRD_PARTY_NOTICES.md).
