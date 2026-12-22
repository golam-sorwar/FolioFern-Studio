# Progress

Last updated 22 December 2026. Every requirement is listed in [coverage.md](coverage.md), and gaps in [limitations.md](limitations.md).

## Where things stand

| Milestone | State on Linux | macOS and Windows |
| --- | --- | --- |
| M0 Feasibility | Done | Files, saving and queue code type-checks; nothing has run |
| M1 First usable application | Done | Not run |
| M2 PDF essentials | Working, with gaps in P01, P04–P10 | Not run |
| M3 Full editor | Working, with gaps in E01–E04, P11, P12, S01, S02 | Not run |
| M4 Conversion and scanning | Working; no scanner devices | Not run |
| M5 Pictures and workflows | Working; no curves, brush or model upscaling | Not run |
| M6 Local intelligence | Quoted key sentences only | Not run |
| M7 Release readiness | Linux package and documents | Not started |

Screenshots are in [screenshots](screenshots).

**This is not a release candidate.** The brief requires evidence on both target systems.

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

1. Push to a private repository and let the CI workflow run on macOS and Windows. Fix what it finds.
2. Start the packaged application on both systems and repeat the T01 to T14 checks by hand, including screen readers and printing.
3. Close Windows network isolation for workers with an AppContainer.
4. Choose a language model and licence for translation and summaries (C03).
5. Work through the "Still missing" column in the coverage page.

## Decisions for the owner

- Approve Apache-2.0 before anything is published.
- Decide whether HEIC support may ship on macOS and Windows, because of HEVC patents.
- Provide signing certificates for the installers when a release is planned.
