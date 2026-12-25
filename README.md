<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="104" alt="QuireHut logo">

# QuireHut

**Edit PDFs, prepare images, write Markdown and compare spreadsheets on your computer.**<br>
Free and open source for Windows, macOS and Linux. Works offline, without an account.

[![Version](https://img.shields.io/github/v/release/golam-sorwar/QuireHut?color=0D5C36&label=version)](https://github.com/golam-sorwar/QuireHut/releases/latest)
[![Tests](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml/badge.svg?event=pull_request)](https://github.com/golam-sorwar/QuireHut/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-0D5C36)](LICENSE)

**[Website](https://golam-sorwar.github.io/QuireHut/)** · [Download](#download) · [User manual](docs/help.md) · [For developers](#for-developers)

</div>

![A report open in the PDF editor: a paragraph being rewritten above a table, with the page list on the left and text settings on the right](docs/screenshots/show-pdf.webp)

## What it does

- **PDFs:** edit text, reorder pages, fill and sign forms, redact, compare and compress.
- **Pictures and scans:** resize, crop, convert and make scanned text searchable.
- **Spreadsheets:** compare two tables, or take a table out of a PDF into Excel.
- **Video and sound:** convert, cut and join files, or record your screen.
- **Markdown:** write with a live preview and save as PDF, Word or HTML.
- **Many files at once:** repeat the same steps on a whole folder.

Your files are processed on your computer. [See each tool at work](https://golam-sorwar.github.io/QuireHut/tools.html).

<a id="install"></a>

## Download

| Your computer | Download |
| --- | --- |
| **Windows** 10 or 11, 64-bit | [Installer (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe) |
| **Mac with Apple silicon**, macOS 12+ | [Disk image (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg) |
| **Mac with Intel**, macOS 12+ | [Disk image (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg) |
| **Ubuntu 24.04, Debian 13** or later | [Package (.deb)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb) |
| **Other recent Linux**, 64-bit | [AppImage](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage) |

<a id="opening-it-on-a-mac"></a>

If your system shows a warning, follow the [installation guide](docs/start.md). It also explains how to check your download.

## First steps

1. **Open** QuireHut and drop in a file.
2. **Search** for what you want to do, such as "compress" or "merge".
3. **Save a copy** and check the result.

Need help? Read the [user manual](docs/help.md), [troubleshooting](docs/troubleshooting.md) or [what QuireHut can't do yet](docs/limitations.md).

## For developers

QuireHut also has a [command line](docs/cli.md) and [developer tools](docs/developer-tools.md), including a local email sandbox.

To build it yourself, install the [prerequisites](CONTRIBUTING.md#set-up) first. On Windows, use `scripts\dev.cmd` for the last step.

```sh
git clone https://github.com/golam-sorwar/QuireHut.git
cd QuireHut
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

[Contributing](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Security](SECURITY.md) · [Changes](CHANGELOG.md) · [Report a problem or suggest a feature](https://github.com/golam-sorwar/QuireHut/issues/new/choose)

## Licence

[Apache-2.0](LICENSE). Free to use, change and share, also at work, as long as the licence and [NOTICE](NOTICE) stay with it. QuireHut is built on [these components](THIRD_PARTY_NOTICES.md).
