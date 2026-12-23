# QuireHut progress

Last updated 23 December 2026. Every requirement is listed in [coverage.md](coverage.md), and gaps in [limitations.md](limitations.md). The later scan, print, reader and signing brief is tracked there ID by ID with its evidence and open work.

## Where things stand

[Version 0.3.0](https://github.com/golam-sorwar/QuireHut/releases/tag/v0.3.0) is the first one named QuireHut. The table describes it. What was added since then is in the [changelog](../CHANGELOG.md#next-version).

| Area | State on Linux |
| --- | --- |
| Editing original text and objects | Done, but text does not flow to the next page |
| Pages, review, comparing, printing | Done, but tabs do not exchange pages by dragging |
| Recognising text | Done, but no word lists or curved pages |
| Forms, signatures, redaction | Done, but no OCSP and no system key stores |
| Conversion and scanning | Done; not opened in Microsoft Office, no real scanner |
| Pictures and exact sizes | Done, but camera RAW is refused |
| Translation and questions | Done with models you add; no written answers |
| Windows and macOS | Installed, used and opened by automatic checks; not used by hand |

What the workflow tried with the 0.3.0 installers before they were published, on 23 December 2026:

| System | Replaced 0.2.0 and kept its settings and history | PDF, picture, video and sound tools, and reading text in a picture | Opened a PDF and stayed open | Used by hand |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04 (.deb) | Yes | Yes | Yes, after about half a minute | No |
| Linux AppImage | Not tried | Not tried | Yes, after about half a minute | No |
| Windows Server 2022 | Yes | Yes | Yes | No |
| macOS 15, Apple silicon | Yes | Yes | Yes | No |
| macOS 15, Intel | Yes | Yes | Yes | No |

The half minute is not spent on the PDF. At the start GTK and the window library ask the portal service of the desktop, and give up after 25 and 5 seconds when it never answers, as on that machine without a desktop. The same package opens the same PDF in 1.5 seconds where no such service hangs, and in 31 seconds with one made to hang.

The [current screenshots](screenshots) use the built Vue interface, the local Rust test harness and synthetic files. [Capture instructions](../CONTRIBUTING.md#refresh-the-screenshots).

**The brief asks for more evidence on macOS and Windows** than these automatic checks: the T01 to T14 checks by hand, screen readers and printing.

## Checks

| Check | Command |
| --- | --- |
| Formatting and warnings | `cargo fmt --check`, `cargo check-all`, `pnpm format:check` |
| Engine, broker and command line | `cargo test-all` |
| Queue with the full 5,000 files and 50 heavy tasks | `FF_FULL=1 cargo test -p ff-broker --test queue -- --test-threads=1` |
| Interface logic | `pnpm test` |
| Complete workflows | `node tests/ui/run.mjs` |
| Speed and memory | `node scripts/measure.mjs` |
| Licences | `node scripts/notices.mjs --check` |

Result on Linux for 0.4.0, 23 December 2026: no warnings; 959 engine tests, the interface tests and all complete workflows passed. Speed and memory are in [performance.md](performance.md); Home uses 211 MiB, 11 MiB above the target.

## Review

The engine and the interface were each reviewed for defects and security. The defects found were fixed. Examples: filled form values vanished from redacted copies, Replace could overwrite another input file, an edit made while saving could be lost, and hidden scripts survived cleaning. `crates/pdf/tests/regressions.rs` holds eleven of the tests; all eleven fail on the earlier code.

## Next steps, in order

1. Repeat the T01 to T14 checks by hand on macOS and Windows, including screen readers and printing.
2. Get certificates, so the warnings at the first start disappear. The macOS build is ready for them: [signing](signing.md).
3. Close Windows network isolation for workers with an AppContainer.
4. Try a real printer and scanner, and open results in Microsoft Office and Acrobat.
5. Work through the "Still missing" column in the coverage page.

## Decisions for the owner

- Decide when to publish the next version. Pushing also starts the checks on Windows and macOS.
- Provide signing certificates for the installers when a release is planned.
