Free PDF, picture and video tools that work entirely on your computer. No account, no uploads, no tracking.

The desktop application and its command-line tools use the QuireHut name.

## Download

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-windows-x64-setup.exe) | Open the file |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Download for Ubuntu and Debian** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-linux-x64.deb) | `sudo apt install ./QuireHut-linux-x64.deb` |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-linux-x64-setup.tar.gz) | Extract the archive, then run `python3 QuireHut-Setup/install.py` |
| **Other recent Linux** | [**Download the AppImage**](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/QuireHut-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

## The first start

The installers are not signed, so your computer asks you to confirm once.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac, the easy way:** open *Terminal* and paste this line instead of downloading. It installs or updates QuireHut and opens it, and macOS has nothing to ask. [Read the script](https://github.com/golam-sorwar/QuireHut/blob/main/packaging/install-mac.sh) first if you like.

  ```sh
  curl -fsSL https://raw.githubusercontent.com/golam-sorwar/QuireHut/main/packaging/install-mac.sh | bash
  ```

- **Mac, with the disk image:** at *"QuireHut" Not Opened*, choose **Done**, not *Move to Trash*. Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**.

Something else? See the [install guide](https://github.com/golam-sorwar/QuireHut#install). To check a download, compare its SHA-256 with [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v0.6.1/SHA256SUMS.txt).

## New in 0.6.1

- Keeps ambiguous currency signs such as `$` separate from a default currency like `EUR` in Data Studio totals, checks inline currencies when matching currency is required, and flags mixed or unlabeled currencies.
- Tightens macOS permissions so only the desktop app asks for microphone access when recording, and masks custom IP headers in `quirehut-cli har`.
- Reports actual ICO dimensions after conversion, avoids panicking when `quirehut-cli languages` output is piped to a shorter viewer, and cleans up CLI help text and Mac installer error messages.
- Drops the standalone "Every change" link line from the plain-text notes shown in the in-app updater dialog.

Your settings, history and recipes are kept. Check for an update in **Settings → Updates** or install over your existing version.

[Every change](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md)

## What it does

- **Edit PDFs:** rewrite paragraphs in their own fonts, and move, resize, restyle or delete text, pictures and shapes
- **Work with PDFs:** comment, fill forms, redact, merge, split, compress, protect, sign and compare
- **Markdown:** write, check and publish documents with diagrams and formulas
- **Pictures:** resize, compress to an exact size, crop, adjust, remove backgrounds and convert
- **Documents:** Office, web and Markdown files to PDF, and PDF to Office formats
- **Video and sound:** convert, trim, crop, compress, or save the sound of a video
- **Tables, folders and capture:** compare data and folders, and take pictures or recordings of the screen
- **Many files at once:** batches, recipes and a command line

## Good to know

This is an early version, tested most on Linux. On Windows and Mac, an automatic check installs it, converts files and opens it, but nobody has used it there by hand yet. The published update feed and signed payloads were verified; end-to-end native auto-update on real Windows, Linux and macOS machines remains pending verification. Screen capture and the microphone have not been tried on real computers. HEIC pictures open on Linux; on Windows and Mac they need the codec of the system, which has not been tried yet. Keep copies of important files, and see the [known limits](https://github.com/golam-sorwar/QuireHut/blob/main/docs/limitations.md).

[Help](https://github.com/golam-sorwar/QuireHut/blob/main/docs/help.md) · [Changes](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md) · [Report a problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose)
