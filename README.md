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

**[Download](#download)** · [What it does](#what-it-does) · [New in 0.6.1](#new-in-061) · [First steps](#first-steps) · [Command line](#command-line) · [Build it](#build-it-yourself) · [Contribute](#contribute)

</div>

![Rewriting a paragraph in a PDF, with the page list on the left and text settings on the right](docs/screenshots/edit-pdf.webp)

## Why QuireHut

Most PDF websites ask you to send them your file. QuireHut does the work on your computer instead.

- **Private.** Your files never leave your computer. Every tool works without a connection, and the application collects nothing.
- **Careful.** Your original is never changed unless you choose *Replace*. When something can't be done without a loss, QuireHut says so before or after saving.
- **Complete.** Edit PDFs, write Markdown, compare tables, process media and test code in one window.
- **Free.** No paid version, no page limits, and nothing added to your files.

<a id="install"></a>

## Download

The links below install the [latest published release](https://github.com/golam-sorwar/QuireHut/releases/latest). Check the version on that page before downloading. The source on `main` may be newer. On macOS, select QuireHut in Applications and press ⌘I to check the installed version.

This is version 0.6.1. [What is new in it](CHANGELOG.md#061--financial-accuracy-and-post-release-fixes)

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11, 64-bit | [**Installer** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe) | Open the file and follow the steps |
| **Mac with Apple silicon** (M1 or later), macOS 12+ | [**Disk image** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel**, macOS 12+ | [**Disk image** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Package** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb) | `sudo apt install ./QuireHut-linux-x64.deb` |
| **Other recent Linux**, 64-bit | [**AppImage**](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage) | `chmod +x` the file and open it |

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

> [!IMPORTANT]
> **Still on 0.4.0? Update.** It has three faults that are fixed since: areas marked for redaction could stay readable, added text could be left out of a saved file, and page numbers printed as 000001.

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

**Update:** download the new version and install it over the old one. Your settings, history and recipes are kept. From 0.5.0 on, **Settings → Updates** can look for a new version, but only when you ask or turn it on. Automatic checks and background downloads start off. You can review the release notes and choose when to install the signed update and restart. Earlier versions require a manual download. To hear about new versions by e-mail, choose **Watch → Custom → Releases** at the top of this page.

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

Open a file or press **Ctrl+K** (**⌘K** on Mac) and search for a task, such as “Compare documents”, “Data Studio” or “Developer Tools”. Select a screenshot to see it full size.

| [Markdown Studio](docs/help.md#markdown-studio) | [Developer Tools](docs/help.md#developer-tools) |
| --- | --- |
| [![Markdown source for a garden plan beside a live preview of its table and flowchart](docs/screenshots/markdown.webp)](docs/screenshots/markdown.webp) | [![A sample JSON record beside the TypeScript interface generated from it](docs/screenshots/developer-tools.webp)](docs/screenshots/developer-tools.webp) |
| Write with a live preview of tables, formulas and [diagrams](docs/diagrams.md). Publish to PDF, Word, HTML or images with a cover and table of contents. | Format JSON, generate code, test regular expressions, inspect logs and create QR codes. Preview test emails in the local [Email Sandbox](docs/help.md#email-sandbox) without delivering them. |

| [Data Studio](docs/help.md#data-studio) | [PDF tables to Excel](docs/help.md#bank-statements-to-excel) |
| --- | --- |
| [![Orders and payments matched by order number, with changed amounts and missing rows counted separately](docs/screenshots/data-studio.webp)](docs/screenshots/data-studio.webp) | [![A statement with detected column boundaries, extracted cells and a total that needs checking](docs/screenshots/tables.webp)](docs/screenshots/tables.webp) |
| Compare orders with payments or reconcile two spreadsheets. Clean columns, review missing and changed rows, then export the differences to Excel or CSV. | Select a table, adjust its columns and check the extracted values against the original. Join tables across pages and send the reviewed cells to Data Studio. |

| [Edit and compare PDFs](docs/help.md#edit-a-pdf) | [Forms and signatures](docs/help.md#fill-many-forms-from-a-spreadsheet) |
| --- | --- |
| [![Two versions of a survey side by side with a changed number highlighted on page two](docs/screenshots/compare.webp)](docs/screenshots/compare.webp) | [![Spreadsheet columns matched to PDF form fields before creating four personalised copies](docs/screenshots/forms.webp)](docs/screenshots/forms.webp) |
| Rewrite paragraphs, move pictures, annotate and reorder pages. Compare revisions side by side and save a report of what changed. | Build a fillable form or complete one copy per spreadsheet row. Add a drawn signature or [sign with a certificate](docs/help.md#passwords-and-signatures). |

| [Scan and recognise text](docs/help.md#recognise-text-in-scans) | [Pictures and upload limits](docs/help.md#compress-a-picture) |
| --- | --- |
| [![Four adjustable corners outline a photographed receipt before straightening](docs/screenshots/scan.webp)](docs/screenshots/scan.webp) | [![A draggable divider compares an original portrait with its compressed preview](docs/screenshots/compress.webp)](docs/screenshots/compress.webp) |
| Straighten a phone photo, clean up a scan or [scan from a device](docs/help.md#scan-from-a-device). Recognise text in 60 languages to make pages searchable. | Crop, resize, remove backgrounds and compare compression settings. Check the saved file against a website’s [size and format requirements](docs/help.md#meet-the-rules-of-an-upload-form). |

| [Capture and record](docs/help.md#capture) | [Video and audio](docs/help.md#convert-video-or-extract-audio) |
| --- | --- |
| [![A screenshot of the tool catalogue open in the colour picker with hex, RGB and HSL values](docs/screenshots/capture.webp)](docs/screenshots/capture.webp) | [![Original and compressed video previews above a timeline with adjustable start and end points](docs/screenshots/video.webp)](docs/screenshots/video.webp) |
| Take a screenshot or record a window with narration. Mark up a picture, sample colours, measure distances or copy text. [Capture options vary by system](docs/limitations.md). | Preview a short sample before converting a full video. Trim, crop, join or repair clips, add subtitles, extract audio or make a GIF. |

| [Files](docs/help.md#files) | [Batch processing](docs/help.md#many-files) |
| --- | --- |
| [![Six PDF filenames before and after adding a shared prefix, ready for review](docs/screenshots/files.webp)](docs/screenshots/files.webp) | [![Five completed image conversions with individual file sizes and total space saved](docs/screenshots/batch.webp)](docs/screenshots/batch.webp) |
| Preview a rename, compare and sync folders, open ZIP and TAR archives or [verify a copy](docs/help.md#copy-a-card-stick-or-folder-safely) against checksums. | Apply the same steps to a folder, save a recipe and watch for new files. Run repeat jobs from the [command line](#command-line). |

### More PDF tools

- **Organise and protect.** Merge, split, extract or rotate pages. Redact sensitive details, remove hidden information and set passwords before sharing.
- **Convert.** Turn Office files, web pages and pictures into PDFs. Export PDF content to Word, PowerPoint, Markdown or HTML, or create a PDF/A copy for archiving.
- **[Print](docs/help.md#print).** Lay out booklets, posters or several pages per sheet. Print on both sides with a one-sided printer.

[Supported formats](docs/formats.md) · [Platform support and limitations](docs/limitations.md)

### New in 0.6.1

Keeps ambiguous currency signs separate from a default currency in Data Studio totals and checks inline currencies when matching currency is required, tightens macOS permissions per program, masks custom IP headers in HAR reports, fixes ICO dimension reporting and broken-pipe exits in `quirehut-cli`, and cleans up updater notes and documentation.

[Full release notes](CHANGELOG.md#061--financial-accuracy-and-post-release-fixes)

## First steps

1. **Open** QuireHut and drop a file anywhere in the window, or choose **Open files**.
2. **Pick a tool.** Type what you want in the search box, such as "smaller" or "merge".
3. **Save a copy.** Your original stays as it was.

Three things to try:

- **Change a word in a PDF:** open it, choose **Edit** and **Type**, click a paragraph and write.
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
> Up to version 0.4.1 the command was called `foliofern`. Change the name in your own scripts.

```sh
quirehut-cli compare old.docx new.docx
quirehut-cli har session.har         # print a masked local traffic report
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

[Changes](CHANGELOG.md) · [Performance](docs/performance.md) · [Known limits](docs/limitations.md)

## Licence

© 2026 QuireHut. Licensed under [Apache-2.0](LICENSE): use, change and share it freely, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. The components it is built on are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
