Free PDF, picture and video tools that work entirely on your computer. No account, no uploads, no tracking.

The desktop application and its command-line tools use the QuireHut name.

## Download

| Your computer | Download | Then |
| --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-windows-x64-setup.exe) | Open the file |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-macos-apple-silicon.dmg) | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-macos-intel.dmg) | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Download for Ubuntu and Debian** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-linux-x64.deb) | `sudo apt install ./QuireHut-linux-x64.deb` |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-linux-x64-setup.tar.gz) | Extract the archive, then run `python3 QuireHut-Setup/install.py` |
| **Other recent Linux** | [**Download the AppImage**](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/QuireHut-linux-x64.AppImage) | `chmod +x` the file and open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

## The first start

The installers are not signed, so your computer asks you to confirm once.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac, the easy way:** open *Terminal* and paste this line instead of downloading. It installs or updates QuireHut and opens it, and macOS has nothing to ask. [Read the script](https://github.com/golam-sorwar/QuireHut/blob/main/packaging/install-mac.sh) first if you like.

  ```sh
  curl -fsSL https://raw.githubusercontent.com/golam-sorwar/QuireHut/main/packaging/install-mac.sh | bash
  ```

- **Mac, with the disk image:** at *"QuireHut" Not Opened*, choose **Done**, not *Move to Trash*. Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**.

Something else? See the [install guide](https://github.com/golam-sorwar/QuireHut#install). To check a download, compare its SHA-256 with [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v0.5.0/SHA256SUMS.txt).

## New in 0.5.0

- **Data Studio:** compare two tables from CSV, Excel, JSON, XML and more, and save the rows that differ
- **Files:** compare two folders, sync them after a preview, and pack archives
- **Capture and record:** a picture or recording of a screen or window. Cover or cut out parts of a picture
- **Developer Tools:** JSON, QR codes, barcodes and other small tools that stay on your computer
- **Reading, scanning and printing:** read aloud, focus mode, more scan results and a print queue
- **A shorter sidebar** and a search that understands everyday words
- **Updates:** look for a new version when you ask. Checking by itself is off until you turn it on
- **Fixed:** saving no longer leaves out text you typed but did not place, marked redactions are not left readable without asking, and page numbers read 1, 2, 3
- **The command line is now `quirehut-cli`.** Change the name in your own scripts

Your settings, history and recipes are kept. Version 0.4.0 does not look for updates, so install this one over it by hand.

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

This is an early version, tested most on Linux. On Windows and Mac, an automatic check installs it, converts files and opens it, but nobody has used it there by hand yet. Screen capture, the microphone and updating have not been tried on real computers. HEIC pictures open on Linux; on Windows and Mac they need the codec of the system, which has not been tried yet. Keep copies of important files, and see the [known limits](https://github.com/golam-sorwar/QuireHut/blob/main/docs/limitations.md).

[Help](https://github.com/golam-sorwar/QuireHut/blob/main/docs/help.md) · [Changes](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md) · [Report a problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose)
