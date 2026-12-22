# Version 0.2.0

This release shipped as **FolioFern Studio**. [QuireHut changes](../CHANGELOG.md) are listed separately.

Free PDF and picture tools that work entirely on your computer. No account, no uploads, no tracking.

## Download

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-windows-x64-setup.exe) | Open the file |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Download for Ubuntu and Debian** (.deb)](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-linux-x64.deb) | `sudo apt install ./FolioFern-Studio-linux-x64.deb` |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-linux-x64-setup.tar.gz) | Extract the archive, then run `python3 FolioFern-Setup/install.py` |
| **Other recent Linux** | [**Download the AppImage**](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/FolioFern-Studio-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

## The first start

The installers are not signed, so your computer asks you to confirm once.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac:** at *"FolioFern Studio" Not Opened*, choose **Done**, not *Move to Trash*. Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**. [Step by step](https://github.com/golam-sorwar/FolioFern-Studio#opening-it-on-a-mac)

Something else? See the [install guide](https://github.com/golam-sorwar/FolioFern-Studio#install). To check a download, compare its SHA-256 with [SHA256SUMS.txt](https://github.com/golam-sorwar/FolioFern-Studio/releases/download/v0.2.0/SHA256SUMS.txt).

## New in 0.2.0

- **Editing:** type in a paragraph where it stands. A font is never replaced without asking you. Find and replace shows every match, and Arabic and Hebrew can be edited in place
- **Text in scans:** recognition and English are now included. 128 languages can be added from files
- **Forms, redaction and signatures:** build every kind of field, fill one form per row of an Excel file, redact by pattern, and see what changed after signing
- **Conversion:** lists, tables and links stay in Word, and PDF to PowerPoint keeps text and shapes apart. Scanning works on Linux
- **Translation:** 111 directions on your own computer, with models you add
- **Prepare for upload:** give the size, format and dimensions a website asks for, and each one is checked on the saved file
- **Pictures:** AVIF opens everywhere, files get smaller at the same limit, and video can be converted where FFmpeg is installed

[Every change](https://github.com/golam-sorwar/FolioFern-Studio/blob/main/CHANGELOG.md)

Have 0.1.0 already? Install this version over it.

## What it does

- **Edit PDFs:** rewrite paragraphs in their own fonts, and move, resize, restyle or delete text, pictures and shapes
- **Work with PDFs:** comment, fill forms, redact, merge, split, compress, protect, sign and compare
- **Pictures:** resize, compress to an exact size, crop, adjust, remove backgrounds and convert
- **Documents:** Office, web and Markdown files to PDF, and PDF to Office formats
- **Many files at once:** batches, recipes and a command line

Converting Office files needs [LibreOffice](https://www.libreoffice.org/download/).

## Good to know

This is an early version, tested most on Linux. On Windows and Mac, an automatic check installs it, converts files and opens it, but nobody has used it there by hand yet. HEIC pictures open on Linux; on Windows and Mac they need the codec of the system, which has not been tried yet. Keep copies of important files, and see the [known limits](https://github.com/golam-sorwar/FolioFern-Studio/blob/main/docs/limitations.md).

[Help](https://github.com/golam-sorwar/FolioFern-Studio/blob/main/docs/help.md) · [Changes](https://github.com/golam-sorwar/FolioFern-Studio/blob/main/CHANGELOG.md) · [Report a problem](https://github.com/golam-sorwar/FolioFern-Studio/issues/new/choose)
