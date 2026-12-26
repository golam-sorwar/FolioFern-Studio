# Download and install QuireHut {#install-quirehut}

[Latest release notes](https://github.com/golam-sorwar/QuireHut/releases/latest) · [Download safety](download-safety.md) · [Previous releases](https://github.com/golam-sorwar/QuireHut/releases) · [Verify a download](#check-the-download) · [Installation help](troubleshooting.md#the-installer-shows-a-warning)

<Downloads />

## First-start warnings

Windows and macOS may warn about an unknown publisher. Before you continue, [check the download](#check-the-download) and read the [download safety guide](download-safety.md). Keep your device protections on. Never override a malware or damaged-file alert.

- **Linux:** All three downloads need a 64-bit Intel or AMD processor (x64). Use the `.deb` package on Ubuntu 24.04 or Debian 13 and later. On other recent Linux distributions, use the AppImage or the optional graphical setup archive above.

Stop immediately if a checksum does not match, the file came from an unfamiliar site, unexpected prompts appear, or your work or school device policy forbids unsigned software. If installation is blocked or confusing, [report the problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose) using made-up example files only — never private documents.

## Check the download

This check confirms that the file arrived exactly as published. It uses a terminal, so ask your IT support if that is new to you.

1. Download [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt) for the latest release. For an older installer, get the checksum file from [the same release](https://github.com/golam-sorwar/QuireHut/releases).
2. Open a terminal in your downloads folder. Run the command for your system below, replacing the example filename with the exact name of your installer.
3. Compare the full result with the line for that filename in the checksum file. Ignore differences in capitalisation.

**Windows PowerShell**

```powershell
Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256
```

**macOS**

```sh
shasum -a 256 QuireHut-macos-apple-silicon.dmg
```

**Linux**

```sh
sha256sum QuireHut-linux-x64.deb
```

A matching checksum checks consistency with the published file. It cannot establish the publisher's identity. If the values differ or the source is unfamiliar, stop and [report the problem privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

## Make a first copy

1. On Home, choose **Open files…** and select a sample PDF.
2. In the editor, choose **Save a copy**. Pick a folder and enter a new filename.
3. Reopen the copy from that folder. Compare it with the original before you share it.

::: tip Where did my file go?
Look in the folder you chose when saving. In tools that show a saved result, use **Show in folder** when available. In the PDF editor, **Undo** (**Ctrl+Z** or **⌘Z**) reverses the last edit in the open document. A copy already on disk stays as you saved it.
:::

![The PDF editor showing a document and the selected paragraph](screenshots/edit-pdf.webp)

To try another task, press **Ctrl+K** or **⌘K** and search for a tool such as **Compress PDF**. See the [step-by-step tool guides](tools.md).

## Update and restart

Save unfinished work. Open **Settings → Updates → Check for updates**. Automatic checks and background downloads start off. Review the release notes before choosing **Install and restart**. You can also [download a new installer](#install-quirehut).

If two copies appear, [check which version you opened](troubleshooting.md). See the [update guide](help.md#updates). These guides follow development and may describe changes that are still awaiting release.

## Send feedback (no GitHub account needed)

You can email [info@golamsorwar.com](mailto:info@golamsorwar.com) with feedback or questions without creating a GitHub account. Use the copy button in the footer below if you prefer to paste the address into your mail app.

- **Email (`info@golamsorwar.com`):** feedback, installation help or general questions without a GitHub account.
- **[GitHub Issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose):** repeatable bugs and feature ideas.
- **[GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions):** public questions, answers and tips.
- **[Private security advisory](https://github.com/golam-sorwar/QuireHut/security/advisories/new):** suspected security problems, reported privately rather than by public issue or email.

If it helps, you can answer any of these five optional questions:

1. What were you trying to do?
2. Which operating system and QuireHut version did you use?
3. What happened?
4. What did you expect?
5. What would make the experience easier?

Please never send confidential documents, passwords, credentials or sensitive personal information. If a file helps explain a problem, create a small made-up example instead.
