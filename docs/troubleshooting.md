# Troubleshooting

## The application still shows an old version

Compare the version with the [latest published release](https://github.com/golam-sorwar/QuireHut/releases/latest). A new feature can be described here before its installer is published. Quit all running copies. On macOS, eject the disk image, select QuireHut in Applications and press **⌘I**. Launch that copy directly and check that your Dock shortcut opens the same one.

## The installer shows a warning

If Windows or macOS cannot verify the publisher, check the [official installer](start.md), [compare its checksum](start.md#check-the-download) and follow the [download safety guide](download-safety.md). Keep device protections enabled and follow your organisation’s policies.

Stop if the file came from an unfamiliar site, the checksum differs, or your system reports damage or malware. If installation still fails, [report the problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your operating system version and a made-up example.

## Linux cannot open the package

The [Linux downloads](start.md) need a 64-bit Intel or AMD processor (x64). The Debian package (`.deb`) is for Ubuntu 24.04 or Debian 13 and later. For other recent distributions, use the AppImage or the optional graphical setup archive (`QuireHut-linux-x64-setup.tar.gz`). If the AppImage does not start, open a terminal in its folder and run these commands.

```sh
chmod +x QuireHut-linux-x64.AppImage
./QuireHut-linux-x64.AppImage --appimage-extract-and-run
```

## The Mac app will not open

Open **Apple menu → About This Mac**. Check for macOS 12 or later and look for **Chip** (Apple silicon) or **Processor** (Intel). [Choose the matching disk image](start.md), drag QuireHut to **Applications** and open that copy. If you see a [publisher warning](#the-installer-shows-a-warning), check the source before proceeding.

## Recording or audio is missing

Check [capture permissions and platform support](help.md#capture). Microphone and computer audio are separate sources. Make a short test before recording a full session. After an interruption, check **Recent captures** before clearing storage. An unfinished recording may be incomplete.

## A file or language is unavailable

Check [formats](formats.md), [optional models](models.md) and [known limitations](limitations.md). If the problem happens every time, [report it](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your version, operating system and a small made-up example.

## I cannot find a Developer Tool

Open **All tools → Developer Tools**. If the list is missing, choose **Restore workspace** at the top right. Clear **Search tools** to see every tool. **Structured Data** and **Code from JSON** now share [JSON Studio](developer-tools.md#json-studio). Choose **Format** to check data or **Generate Code** to create a model. Older versions can show separate tools.

## JSON Studio shows no result

If **Live** is off, choose **Process**. Fix the first reported error and try again. For a large input, check the [file limits](limits.md#json-studio). For an empty comparison, check that you have entered both versions.

## A Developer Tool shows an old result

In [Text & Encoding](developer-tools.md#text-encoding), choose **Process** or turn **Live** back on after changing the input. If a date is far from what you expected, check the selected unit in [Unix Time](developer-tools.md#dev-utilities). An expiry opens in seconds. Choose **Restore previous input** to return to the earlier value.

## Text looks wrong or a log stops loading

Choose the original encoding before reopening. In [Text & Encoding](developer-tools.md#text-encoding), look under **Options**. For [Log Filter](developer-tools.md#logs-env-compare), use the list beside **Open**. If the file is still growing, reopen it or work on a copy. If the report is too large, narrow the date range. Use UTF-8 when an older encoding cannot save a character.

## Label sheets do not line up

Check paper size, margins, gaps and the first slot in [Batch](developer-tools.md#plan-a-batch). Print at actual size and turn off scaling. If export stops, review the indicated row, shorten the caption or use fewer columns. For more than 500 records, split the list.

## A code cannot be read

In [Check image](developer-tools.md#check-a-picture), choose a PNG or JPEG. Try a clear, upright crop with a blank border. If a printed code fails, increase the size and test the final print again. See [picture limits](limits.md#developer-tools).

## A test email is missing

In **Email Sandbox**, check the project, clear the inbox filters and choose **Start** if capture is stopped. Open **Connection setup → Send sample email**. If the sample arrives but your app's message does not, check the saved settings and any active failure rules. [Follow the email checks](developer-tools.md#mail-troubleshooting).

## Report a problem or ask a question

- **[GitHub Issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose):** repeatable problems and feature ideas.
- **[GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions):** public questions, answers and tips.
- **Email:** [info@golamsorwar.com](mailto:info@golamsorwar.com) if you do not have a GitHub account.
- **[Private security advisory](https://github.com/golam-sorwar/QuireHut/security/advisories/new):** report suspected security problems privately.

Never share confidential files, passwords, credentials or sensitive personal information. Use small made-up examples if you need to show what happened.
