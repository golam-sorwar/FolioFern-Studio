<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="104" alt="QuireHut logo">

# QuireHut

**Edit PDFs, prepare images, write Markdown and compare spreadsheets on your computer.**<br>
Free, open-source desktop software for Windows, macOS and Linux. Work offline without an account or usage tracking.

[![Version](https://img.shields.io/github/v/release/golam-sorwar/QuireHut?color=0D5C36&label=version)](https://github.com/golam-sorwar/QuireHut/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/golam-sorwar/QuireHut/total?color=0D5C36&label=downloads)](https://github.com/golam-sorwar/QuireHut/releases)
[![Tests](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml/badge.svg?event=pull_request)](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)
![Windows, macOS and Linux](https://img.shields.io/badge/Windows_·_macOS_·_Linux-0D5C36)

**[Download and install](https://golam-sorwar.github.io/QuireHut/start.html)** · [Direct links](#download) · [Website and guides](https://golam-sorwar.github.io/QuireHut/) · [Tools](#what-it-does) · [First steps](#first-steps) · [Command line](#command-line) · [Contribute](#contribute) · [Security](SECURITY.md)

</div>

![A report open in the PDF editor: a paragraph being rewritten above a table, with the page list on the left and text settings on the right](docs/screenshots/show-pdf.webp)

## Why QuireHut

Open a document once and move between tools. Turn a photographed receipt into searchable text, check a statement against a spreadsheet or publish Markdown as a PDF.

- **Work offline.** Your files are processed locally. [Privacy and storage](docs/privacy.md) explains recovery, history and optional update checks.
- **Check the result.** Save a new copy by default and review conversion warnings before sharing.
- **Automate repeat work.** Apply a recipe to a folder or run the same engines from the command line.

<a id="install"></a>

## Download

These links always point to the [latest published release](https://github.com/golam-sorwar/QuireHut/releases/latest). Check its version and release notes before installing. The [development changelog](CHANGELOG.md) may include changes that have not shipped yet.

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11, 64-bit | [**Installer** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe) | Open the file and follow the steps |
| **Mac with Apple silicon** (M1 or later), macOS 12+ | [**Disk image** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel**, macOS 12+ | [**Disk image** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Package** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb) | `sudo apt install ./QuireHut-linux-x64.deb` |
| **Other recent Linux**, 64-bit | [**AppImage**](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon. On Linux there is also a [graphical setup](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64-setup.tar.gz): extract it and run `python3 QuireHut-Setup/install.py`.

[Installation and checksums](https://golam-sorwar.github.io/QuireHut/start.html) · [Troubleshooting](https://golam-sorwar.github.io/QuireHut/troubleshooting.html) · [Release history](https://github.com/golam-sorwar/QuireHut/releases)

> [!IMPORTANT]
> **Still on 0.4.0? Update.** It has three faults that are fixed since: areas marked for redaction could stay readable, added text could be left out of a saved file, and page numbers printed as 000001.

<a id="opening-it-on-a-mac"></a>

### The first start

Check the installer against [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) from the same release. If your system warns about the publisher, [review the download](docs/start.md#check-the-download) before proceeding. Operating system certificates and [signed application updates](docs/signing.md#tauri-updater-signatures) serve different purposes.

Open **Settings → Updates** for manual checks. Automatic checks and background downloads start off. See [update and recovery options](docs/help.md#updates).

## What it does

Open a file or press **Ctrl+K** (**⌘K** on Mac) and search for a task, such as “Compare documents”, “Data Studio” or “Developer Tools”. Select a screenshot to see it full size. The pictures show the version in development, so the latest release can look a little different.

| [Markdown Studio](docs/help.md#markdown-studio) | [Developer Tools](docs/developer-tools.md) |
| --- | --- |
| [![Markdown source for a garden plan beside a live preview of its table and flowchart](docs/screenshots/markdown.webp)](docs/screenshots/markdown.webp) | [![A sample JSON record beside the TypeScript interface generated from it](docs/screenshots/developer-tools.webp)](docs/screenshots/developer-tools.webp) |
| Write with a live preview of tables, formulas and [diagrams](docs/diagrams.md). Publish to PDF, Word, HTML or images with a cover and table of contents. | Format JSON, generate code, test regular expressions, inspect logs and create QR codes. Preview test emails in the local [Email Sandbox](docs/developer-tools.md#email-sandbox) without delivering them. |

| [Data Studio](docs/help.md#data-studio) | [PDF tables to Excel](docs/help.md#bank-statements-to-excel) |
| --- | --- |
| [![Orders compared with payments: totals for matched, changed and missing rows above each changed amount](docs/screenshots/data-studio.webp)](docs/screenshots/data-studio.webp) | [![A statement with detected column boundaries, extracted cells and a total that needs checking](docs/screenshots/tables.webp)](docs/screenshots/tables.webp) |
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
| [![A landscape open for inspection, beside tools for reading colours, measuring and copying text](docs/screenshots/capture.webp)](docs/screenshots/capture.webp) | [![A video preview above a timeline with adjustable start and end points, beside format and size settings](docs/screenshots/video.webp)](docs/screenshots/video.webp) |
| Take a screenshot or record a window with narration. Mark up a picture, sample colours, measure distances or copy text. [Capture options vary by system](docs/limitations.md). | Preview a short sample before converting a full video. Trim, crop, join or repair clips, add subtitles, extract audio or make a GIF. |

| [Files](docs/help.md#files) | [Batch processing](docs/help.md#many-files) |
| --- | --- |
| [![Six PDF filenames before and after adding a shared prefix, ready for review](docs/screenshots/files.webp)](docs/screenshots/files.webp) | [![Five completed image conversions with individual file sizes and total space saved](docs/screenshots/batch.webp)](docs/screenshots/batch.webp) |
| Preview a rename, compare and sync folders, open ZIP and TAR archives or [verify a copy](docs/help.md#copy-a-card-stick-or-folder-safely) against checksums. | Apply the same steps to a folder, save a recipe and watch for new files. Run repeat jobs from the [command line](#command-line). |

### More PDF tools

- **Organise and protect.** Merge, split, extract or rotate pages. Redact sensitive details, remove hidden information and set passwords before sharing.
- **Convert.** Turn Office files, web pages and pictures into PDFs. Export PDF content to Word, PowerPoint, Markdown or HTML, or create a PDF/A copy for archiving.
- **[Print](docs/help.md#print).** Lay out booklets, posters or several pages per sheet. Print on both sides with a one-sided printer.

Explore the [illustrated guides](https://golam-sorwar.github.io/QuireHut/tools.html) or [read the manual on GitHub](docs/help.md).

## First steps

1. **Open** QuireHut and drop a file anywhere in the window, or choose **Open files**.
2. **Pick a tool.** Type what you want in the search box, such as "smaller" or "merge".
3. **Save a copy.** Choose a new filename and reopen it to check the result. [Find your saved file](docs/help.md#save-and-find-a-copy).

Three things to try:

- **Change a word in a PDF:** open it, choose **Edit** and **Type**, click a paragraph and write.
- **Make a file fit an upload limit:** choose **Compress PDF** or **Compress image** and give the largest size, such as 200 KB.
- **Search a scan:** choose **Recognise text**. The page looks the same, and its words can be found and copied.

### Find your guide

| Everyday use | Developers and IT |
| --- | --- |
| [User manual](docs/help.md) and [keyboard shortcuts](docs/shortcuts.md) | [Command line](docs/cli.md) |
| [Supported formats](docs/formats.md) and [file limits](docs/limits.md) | [Developer Tools and Email Sandbox](docs/developer-tools.md) |
| [What QuireHut can't do yet](docs/limitations.md) | [Architecture](docs/architecture.md) and [security model](docs/security.md) |
| [Privacy and local storage](docs/privacy.md) | [Limits](docs/limits-reference.md) and [known gaps](docs/limitations-reference.md) in full |
| [Troubleshooting](docs/troubleshooting.md) | [Contributing](CONTRIBUTING.md) |

## Command line

```sh
quirehut-cli compress --max 200KB scan.pdf -o out
quirehut-cli markdown README.md --contents -o out
quirehut-cli run --recipe recipe.json *.jpg -o out --dry-run
```

[Find the executable and explore more commands](docs/cli.md).

## Build it yourself

See [platform prerequisites](CONTRIBUTING.md#set-up), the [development guide](https://golam-sorwar.github.io/QuireHut/developers.html) and the [architecture overview](docs/architecture.md). The Vue interface runs in Tauri. Rust workers handle document processing.

```sh
git clone https://github.com/golam-sorwar/QuireHut.git
cd QuireHut
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

On Windows use `scripts\dev.cmd`.

## Contribute

[Report a bug or suggest a feature](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with a made-up example. For a suspected vulnerability, [report privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

To contribute, fork the project, create a branch, test your change and open a pull request against `main`. See [Contributing](CONTRIBUTING.md) and our [code of conduct](CODE_OF_CONDUCT.md).

## Status

QuireHut is under active development. Check [known limitations](docs/limitations.md) for your operating system and keep copies of important files. [Security model](docs/security.md) · [Performance](docs/performance.md) · [Changes](CHANGELOG.md)

## Licence

© 2026 QuireHut. Licensed under [Apache-2.0](LICENSE): use, change and share it freely, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. The components it is built on are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
