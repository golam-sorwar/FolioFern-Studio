# Progress

Last updated 22 December 2026. Every requirement is listed in [coverage.md](coverage.md), and gaps in [limitations.md](limitations.md).

## Where things stand

Version 0.1.0 is published with installers for [every system](https://github.com/golam-sorwar/FolioFern-Studio/releases/latest).

| Milestone | State on Linux |
| --- | --- |
| M0 Feasibility | Done |
| M1 First usable application | Done |
| M2 PDF essentials | Working, with gaps in P01, P04–P10 |
| M3 Full editor | Working, with gaps in E01–E04, P11, P12, S01, S02 |
| M4 Conversion and scanning | Working; no scanner devices |
| M5 Pictures and workflows | Working; no curves, brush or model upscaling |
| M6 Local intelligence | Quoted key sentences only |
| M7 Release readiness | Published, unsigned |

What was tried with the published 0.1.0 installers, on 22 December 2026:

| System | Installed, inspected and compressed a PDF, converted a picture | Opened a PDF and stayed open | Used by hand |
| --- | --- | --- | --- |
| Ubuntu 24.04 (.deb) | Yes | Yes, and the window was looked at | No |
| Linux AppImage | Not tried | Yes | No |
| Windows Server 2022 | Yes | Yes | No |
| macOS 15, Apple silicon | Yes | Yes | No |
| macOS 15, Intel | Yes | Yes | No |

Screenshots are in [screenshots](screenshots).

**The brief asks for more evidence on macOS and Windows** than these automatic checks: the T01 to T14 checks by hand, screen readers and printing.

## Checks

| Check | Command |
| --- | --- |
| Formatting and warnings | `cargo fmt --check`, `cargo check-all`, `pnpm format:check` |
| Engine, broker and command line | `cargo test-all` |
| Interface logic | `pnpm test` |
| Complete workflows | `node tests/ui/run.mjs` |
| Speed and memory | `node scripts/measure.mjs` |
| Licences | `node scripts/notices.mjs --check` |

Result on Linux, 22 December 2026: no warnings, 197 engine tests, 39 interface tests and all 9 complete workflows passed. Speed and memory are in [performance.md](performance.md); Home uses 211 MiB, 11 MiB above the target.

## Review

The engine and the interface were each reviewed for defects and security. The defects found were fixed. Examples: filled form values vanished from redacted copies, Replace could overwrite another input file, an edit made while saving could be lost, and hidden scripts survived cleaning. `crates/pdf/tests/regressions.rs` holds eleven of the tests; all eleven fail on the earlier code.

## Next steps, in order

1. Repeat the T01 to T14 checks by hand on macOS and Windows, including screen readers and printing.
2. Get certificates, so the warnings at the first start disappear. The macOS build is ready for them: [signing](signing.md).
3. Close Windows network isolation for workers with an AppContainer.
4. Choose a language model and licence for translation and summaries (C03).
5. Work through the "Still missing" column in the coverage page.

## Decisions for the owner

- Approve Apache-2.0 before anything is published.
- Decide whether HEIC support may ship on macOS and Windows, because of HEVC patents.
- Provide signing certificates for the installers when a release is planned.

## Compression and media development

The working tree adds adaptive PDF and picture compression, opt-in page reconstruction, local media conversion and trimming, a streaming preview and queue controls. These changes are separate from installer commit 468d6cf. See [local measurements](benchmarks.md) and [optional engine packaging](media-pack.md).

Next verification needs a packaged desktop run on each platform, representative user documents and large media, and device-specific encoder tests. No FFmpeg binary ships by default.
