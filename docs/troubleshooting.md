# Troubleshooting

## The application still shows an old version

Compare the version with the [latest published release](https://github.com/golam-sorwar/QuireHut/releases/latest). A changelog entry on the development branch can appear before installers are published. Quit all running copies. On macOS, eject the disk image, select QuireHut in Applications and press **⌘I**. Launch that copy directly and check that your Dock shortcut opens the same one.

## The installer shows a warning

Windows and macOS can warn about an unknown publisher. Check that the filename matches [your computer](start.md), confirm that it came from the official release and [compare the checksum](start.md#check-the-download). An updater signature is separate from an operating system's publisher certificate. Follow your organisation's device policy. If you cannot establish the source, stop. Keep system protections enabled.

## Linux cannot open the package

Check the [Linux downloads](start.md). The Debian package requires Ubuntu 24.04 or Debian 13 or later. For other recent x64 distributions, try the AppImage. If an AppImage cannot use FUSE, try the extraction mode from the directory containing the verified file.

```sh
chmod +x QuireHut-linux-x64.AppImage
./QuireHut-linux-x64.AppImage --appimage-extract-and-run
```

## The Mac app will not open

Open **Apple menu → About This Mac**. Check for macOS 12 or later and look for **Chip** (Apple silicon) or **Processor** (Intel). [Choose the matching disk image](start.md), drag QuireHut to **Applications** and open that copy. If you see a [publisher warning](#the-installer-shows-a-warning), check the source before proceeding.

## Recording or audio is missing

Check [capture permissions and platform support](help.md#capture). Microphone and computer audio are separate sources. Make a short test before recording a full session. After an interruption, check **Recent captures** before clearing storage. An unfinished recording may be incomplete.

## A file or language is unavailable

Check [formats](formats.md), [optional models](models.md) and [known limitations](limitations.md). For a reproducible problem, [submit an issue](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your version, operating system and a small made-up example. [Report vulnerabilities privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new).
