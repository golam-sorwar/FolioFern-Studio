# Download safety

Windows and macOS may show a warning the first time you open QuireHut. This page explains why that happens, how to check that your download came from the official release, and when to stop.

## Why your computer shows a warning

QuireHut installers currently lack a Windows publisher certificate and Apple notarisation. [Windows SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation) checks download reputation. [macOS Gatekeeper](https://support.apple.com/en-us/102445) checks the developer and whether Apple has checked the software for known malware.

This is separate from QuireHut's built-in update check. When you update from inside QuireHut, the app checks a separate built-in signature on the update file before installing it.

The first two releases (`0.1.0` and `0.2.0`) used the name *FolioFern Studio*. Later releases use QuireHut.

## Check the official source first

1. Download QuireHut only from the official release page at [github.com/golam-sorwar/QuireHut/releases](https://github.com/golam-sorwar/QuireHut/releases).
2. Confirm the filename matches the installer for your computer listed on [Download and install](start.md).
3. Before proceeding past a warning, compare the file with [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) using the steps in [Check the download](start.md#check-the-download).

A matching checksum shows that the file matches the one published with that release. It does **not** prove who published the file, so always verify the download address first.

## When to stop immediately

Stop and do not open the installer if any of the following happen:

- Your system reports malware, damage or tampering. Never override these alerts.
- The checksum does not match the value in `SHA256SUMS.txt` for that exact filename and release.
- You downloaded the file from an unfamiliar website, mirror, advert or shortened link.
- The installer asks for unexpected permissions or shows a name that does not match QuireHut.
- Your work, school or managed device policy forbids opening unsigned software.

If you suspect a file was altered or came from a suspicious address, [report it privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

Proceed only for an unrecognised publisher warning after checking the source and checksum. If in doubt, ask your IT support.

## Open on Windows (SmartScreen)

If Windows displays **Windows protected your PC**:

1. Click **More info**.
2. Confirm the file name matches `QuireHut-windows-x64-setup.exe` and that you downloaded it from the official GitHub release.
3. Choose **Run anyway** to start the installer.

Leave Windows SmartScreen turned on. You do not need to disable any Windows protection to install or use QuireHut.

## Open on macOS (Sequoia and Tahoe)

If macOS says QuireHut could not be opened or verified:

1. Drag **QuireHut** from the disk image into **Applications**.
2. Open QuireHut from **Applications**.
3. Dismiss the unidentified developer warning with **Done**.
4. Open **System Settings → Privacy & Security** and scroll to **Security**.
5. Find the message about QuireHut and click **Open Anyway**, then confirm if asked.

Leave Gatekeeper turned on. You do not need to disable macOS security protections globally or paste unfamiliar terminal commands to open QuireHut.

## Opening on Linux

Download the Debian package for Ubuntu 24.04 or Debian 13 and later, or the AppImage for other recent 64-bit Linux distributions. QuireHut also publishes an optional graphical setup archive on the [download page](start.md). Check the file against `SHA256SUMS.txt` if you want to confirm it arrived unchanged.

## Get help or report trouble

- Never turn off system protections globally and never blindly run unknown terminal scripts from comments or third-party pages.
- If installation is blocked or confusing, [report an installation problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your operating system version and a short description. If you do not have a GitHub account, email [info@golamsorwar.com](mailto:info@golamsorwar.com). Share only made-up example files, never private documents, passwords or credentials.
- For security concerns, [report privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new) instead of using a public issue or general email.
