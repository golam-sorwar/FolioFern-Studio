Free PDF, picture and video tools that work on your computer. Your files stay local, no account or usage tracking is required, optional update checks start off, and the local Email Sandbox never delivers mail.

## Download

Sizes below are approximate (based on 0.6.0). Verify the actual file size and checksum on the release page before installing.

| Your computer | Download | Approx. size | Then |
| --- | --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-windows-x64-setup.exe) | ~431 MB | Open the file |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-macos-apple-silicon.dmg) | ~154 MB | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-macos-intel.dmg) | ~162 MB | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Download for Ubuntu and Debian** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-linux-x64.deb) | ~168 MB | `sudo apt install ./QuireHut-linux-x64.deb` |
| **Other recent Linux** | [**Download the AppImage**](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-linux-x64.AppImage) | ~236 MB | `chmod +x` the file and open it |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup (.tar.gz)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-linux-x64-setup.tar.gz) | ~235 MB | Extract the archive, then run `python3 QuireHut-Setup/install.py` |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

## Supporting files

Everyday users only need one installer above plus [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/SHA256SUMS.txt) to verify it. The release also includes:

- **Update packages and signatures** (`QuireHut-macos-apple-silicon.app.tar.gz`, `QuireHut-macos-intel.app.tar.gz`, `latest.json` and the five `.sig` files) used by **Settings → Updates**.
- **Source archive** (`QuireHut-media-source.tar`) containing the corresponding source for bundled media engines.

## The first start

Windows and macOS may display an unknown publisher warning. Keep your system's protections turned on and check the file's SHA-256 checksum against [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/SHA256SUMS.txt) from the same release before opening it.

- **Windows (PowerShell):** `Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256`
- **macOS (Terminal):** `shasum -a 256 QuireHut-macos-apple-silicon.dmg` (or `QuireHut-macos-intel.dmg`)
- **Linux (Terminal):** `sha256sum QuireHut-linux-x64.deb` (or the `.AppImage` / `.tar.gz` you downloaded)

Continue only if the checksum matches, you trust the source and your device policy allows it. Stop if your system detects malware or a damaged file.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac (disk image):** drag **QuireHut** into *Applications* and open it once. At *"QuireHut" Not Opened*, choose **Done** (not *Move to Trash*). Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**.

**When to stop:** do not open the file if its SHA-256 does not match `SHA256SUMS.txt`, if you downloaded it from an unfamiliar source, or if your system reports a different warning such as malware. See the [download safety guide](https://github.com/golam-sorwar/QuireHut/blob/main/docs/download-safety.md) and the [install guide](https://github.com/golam-sorwar/QuireHut#install).

## New in 1.0.0

- [JSON Studio](https://quirehut.golamsorwar.com/developer-tools.html#json-studio) brings formatting, comparison, conversion and code generation into one workspace, keeps line breaks inside CSV cells, handles larger CSV imports and never shows stale results from an earlier edit. Expand any Developer Tool and press Escape to return.
- [Email Sandbox](https://quirehut.golamsorwar.com/developer-tools.html#test-emails-locally) adds copy-only links with mismatch warnings, attachment previews, HTML client checks, local SpamAssassin scoring, Windows-1252 decoding, RFC 4155 MBOX dates and clean error replies on oversized SMTP lines.
- [Developer Tools](https://quirehut.golamsorwar.com/developer-tools.html) reads large logs in sections, keeps stack traces together, masks custom and built-in secrets reliably while keeping timestamps and long numbers readable, converts UTF-16 and legacy encodings without silent loss, reads barcode images and exports printable PDF label sheets.
- Data Studio keeps ambiguous currency signs such as `$` separate from a default currency like `EUR`, refuses cross-currency sums in duplicate-key groups, treats `usd` and `USD` as one currency and updates currency totals after every review decision.
- Preserves unsaved captures when JPG or WebP export is cancelled, keeps recovered partial recording segments intact, removes host folder names from Markdown bundles and gives **Markdown: next view** its own shortcut (Alt+Shift+V / ⌥⇧V).
- Tightens macOS entitlements per executable, masks custom IP headers in `quirehut-cli har`, reports actual ICO dimensions and cleans up CLI help text and Mac installer errors.

Your settings, history and recipes are kept. Check for an update in **Settings → Updates** or install over your existing version.

[Every change](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md)

## What it does

- **Edit PDFs:** rewrite paragraphs in their own fonts when available (or a similar font with a warning), and move, resize, restyle or delete text, pictures and shapes
- **Work with PDFs:** compress toward a target size, comment, fill forms, redact, merge, split, protect, sign, compare and extract tables to Excel
- **Scans and OCR:** straighten phone photos, clean scans and recognise text in 60 languages offline
- **Pictures:** resize, compress toward a target size, crop, adjust, remove backgrounds and convert
- **Documents:** Office, web and Markdown files to PDF, and PDF to Office formats
- **Markdown:** write, check and publish documents with diagrams and formulas
- **Video and sound:** convert, trim, crop, compress, or save the sound of a video
- **Tables, folders and capture:** compare data and folders, and take pictures or recordings of the screen
- [Developer Tools](https://quirehut.golamsorwar.com/developer-tools.html) includes JSON Studio, text and web utilities, log and traffic inspection, local email testing and barcode creation.
- **Many files at once:** batches, recipes and a command line

## Good to know

This is an early version, tested most on Linux. On Windows and Mac, an automatic check installs it, converts files and opens it, but nobody has used it there by hand yet. The published update feed and signed payloads were verified; end-to-end native auto-update on real Windows, Linux and macOS machines remains pending verification. Screen capture and the microphone have not been tried on real computers. HEIC pictures open on Linux; on Windows and Mac they need the codec of the system, which has not been tried yet. Keep copies of important files, and see the [known limits](https://github.com/golam-sorwar/QuireHut/blob/main/docs/limitations.md).

[Help](https://github.com/golam-sorwar/QuireHut/blob/main/docs/help.md) · [Changes](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md) · [Report a problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose)
