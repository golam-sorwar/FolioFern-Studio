# Install QuireHut

[Download the latest release](https://github.com/golam-sorwar/QuireHut/releases/latest). Open **Assets** and choose the file for your computer. The release title gives the version you will install. The guides follow the development branch and may describe newer features.

| Computer | Choose | Install |
| --- | --- | --- |
| Windows 10 or 11, x64 | `QuireHut-windows-x64-setup.exe` | Run the installer |
| Apple silicon Mac, macOS 12+ | `QuireHut-macos-apple-silicon.dmg` | Drag QuireHut to Applications |
| Intel Mac, macOS 12+ | `QuireHut-macos-intel.dmg` | Drag QuireHut to Applications |
| Ubuntu 24.04 or Debian 13 and later, x64 | `QuireHut-linux-x64.deb` | Open with the package installer |
| Other recent Linux, x64 | `QuireHut-linux-x64.AppImage` | Allow execution in the file properties, then open it |

On macOS, **Apple menu → About This Mac** lists an Apple chip or Intel processor. Files ending in `.sig` are signatures for the updater. Choose the installer above for a manual installation.

## Check the download

Download `SHA256SUMS.txt` from the same release. Compare the full value on the line for your installer with the output of the appropriate command in your downloads folder. Substitute your exact filename.

**macOS**

```sh
shasum -a 256 QuireHut-macos-apple-silicon.dmg
```

**Windows PowerShell**

```powershell
Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256
```

**Linux**

```sh
sha256sum QuireHut-linux-x64.deb
```

A matching checksum checks consistency with the published file. It cannot establish the publisher's identity. If the values differ or the source is unfamiliar, stop and [report the problem privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

## Make a first copy

1. Open a sample PDF and press **Ctrl+K** or **⌘K**.
2. Find **Compress PDF**, choose a size and review the preview.
3. Save to a new file. Reopen it and check small text and pictures before sharing.

![The PDF editor showing a document and the selected paragraph](screenshots/edit-pdf.webp)

## Update and restart

Save unfinished work. In a packaged app, open **Settings → Updates** to check manually. Automatic checks and background downloads start off. Review the release notes before installing. For older builds, use the [latest installer](https://github.com/golam-sorwar/QuireHut/releases/latest).

If two copies appear, [check which version you opened](troubleshooting.md). See the [update guide](help.md#updates) and [security model](security.md).
