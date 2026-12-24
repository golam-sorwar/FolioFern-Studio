# QuireHut progress

See [release readiness](level5-progress.md) for the current working tree, individual checks and outstanding platform tests.

Last updated 24 December 2026. Every requirement is listed in [coverage.md](coverage.md), and gaps in [limitations.md](limitations.md). The later scan, print, reader and signing brief is tracked there ID by ID with its evidence and open work.

## Where things stand

[Version 0.3.0](https://github.com/golam-sorwar/QuireHut/releases/tag/v0.3.0) is the first one named QuireHut. The table describes it. What was added since then is in the [changelog](../CHANGELOG.md#unreleased).

| Area | State on Linux |
| --- | --- |
| Editing original text and objects | Done. One paragraph at the end of a page can go on the next page |
| Pages, review, comparing, printing | Done, but tabs do not exchange pages by dragging |
| Recognising text | Done, but no word lists or curved pages |
| Forms, signatures, redaction | Done, but no system key stores. OCSP answers are read only from the file |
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

Result on Linux for 0.5.0, 24 December 2026: no warnings; 1,245 engine tests, 455 interface tests and 51 complete workflows passed. Speed and memory are in [performance.md](performance.md).

## Review

The engine and the interface were each reviewed for defects and security. The defects found were fixed. Examples: filled form values vanished from redacted copies, Replace could overwrite another input file, an edit made while saving could be lost, and hidden scripts survived cleaning. `crates/pdf/tests/regressions.rs` holds eleven of the tests; all eleven fail on the earlier code.

## Next steps, in order

1. Repeat the T01 to T14 checks by hand on macOS and Windows, including screen readers and printing.
2. Get certificates, so the warnings at the first start disappear. The macOS build is ready for them: [signing](signing.md).
3. Close Windows network isolation for workers with an AppContainer.
4. Try a real printer and scanner, and open results in Microsoft Office and Acrobat.
5. Work through the "Still missing" column in the coverage page.

## Decisions for the owner

- Decide when to publish a new version. Pushing also starts the checks on Windows and macOS.
- Provide signing certificates for the installers when a release is planned.
- Approve or decline local-network access for X02 (optional nearby phone/computer transfer).

## Everyday and developer tools

Tracked against the 44-ID brief. The states match [coverage.md](coverage.md). Work is in the working tree, not in `ecfc218`. Library and command-line tests ran on this Mac on 23 December 2026.

| ID | Owner | State | Remaining clauses | Changed paths | Test or artifact | Revision | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Q01 | Lead | Done | – | crates/broker/src/watch.rs | q01_recovers_failed_watched_submission_with_single_output | working tree | – |
| Q02 | Lead | Done | – | crates/broker/src/store.rs | q02_verifies_folder_needs_and_handles_reconnect_without_duplicates | working tree | – |
| Q03 | Lead | Done | – | crates/cli | q03_cli_runs_versioned_recipe_and_retries_only_failed_items | working tree | – |
| D01 | Lane A | Done | Window not walked | crates/convert/src/data | d01_round_trip_csv_and_xlsx | working tree | – |
| D02 | Lane A | Partial | Same answer not seen in the window | crates/convert/src/data/reconcile.rs | d02_mandatory_fixture_exact_tolerance_and_blank_keys | working tree | Walk the window |
| D03 | Lane A | Partial | Window not used | apps/desktop | data-review.test.ts "pairs the rows that were chosen" | working tree | Walk the window |
| D04 | Lane A | Done | – | crates/convert/src/data/export.rs | d04_multisheet_xlsx_reopens_cleanly | working tree | – |
| D05 | Lane A | Partial | No worker-path test for data.transform | crates/convert/src/data/transform.rs | page_rows_slices_fifty_thousand_row_table_safely | working tree | Test the worker path |
| D06 | Lane A | Partial | Not walked with a real file. HTML and Markdown use the first table | crates/convert/src/data/import.rs, DataStudio.vue | json_xml_html_and_markdown_use_the_same_import | working tree | Open a real file in the window and compare it with the command line |
| C01 | Lane B | Done | – | crates/convert/src/diff.rs | CLI equal and differ exits | working tree | – |
| C02 | Lane B | Done | – | crates/convert/src/diff.rs | docx_inserting_one_paragraph | working tree | – |
| C03 | Lane B | Partial | Video compare untested | crates/imaging/src/visual_diff.rs | changed_logo_is_located | working tree | Test compare_videos |
| C04 | Lane B | Partial | No invoice PDF with a changed total | crates/convert/src/diff.rs | compare_profile_serializes_and_filters_ignored_paths | working tree | Add that fixture |
| C05 | Lane B | Partial | Mislabeled file and oversized PDF not run | crates/imaging/src/decode.rs | extension_mismatch | working tree | Run those two cases |
| F01 | Lane C | Done | – | crates/export/src/rename.rs | CLI swap and undo | working tree | – |
| F02 | Lane C | Done | – | crates/export, apps/desktop/src/views/FilesView.vue | CLI --content changed 1 | working tree | – |
| F03 | Lane C | Partial | No physical drive unplug | crates/export/src/sync.rs | interrupted_sync_resumes_from_checkpoint | working tree | Try a removed drive |
| F04 | Lane C | Partial | 7z not bundled. Lone gzip is one stream | crates/export/src/archive.rs | f04_round_trip_nested_unicode | working tree | Keep 7z unsupported until an engine exists |
| F05 | Lane C | Partial | No 7z encryption | crates/export/src/archive.rs | f05_blocks_traversal and wrong password | working tree | – |
| S01 | Lane D | Partial | System capture is not called | apps/desktop/src/lib/capture.ts | capture page tests | working tree | Connect the system tool, or keep the page local |
| S02 | Lane D | Partial | Not from a real capture | crates/imaging/src/capture.rs | permanent_removal_leaves_zero_original_pixels | working tree | – |
| S03 | Lane D | Partial | Not a real multi-screen capture | apps/desktop/src/lib/capture.ts | page OCR-to-table test | working tree | – |
| S04 | Lane D | Partial | No microphone, no real recording | apps/desktop/src/lib/capture.ts | page recording tests | working tree | – |
| T01 | Lane A | Done | – | crates/convert/src/templates.rs | t01_short_and_multipage_letter | working tree | – |
| T02 | Lane A | Done | – | crates/convert/src/templates.rs | t02_bad_row_stays_actionable | working tree | – |
| T03 | Lane A | Done | – | crates/convert/src/templates.rs | t03_identical_display_names | working tree | – |
| I01 | Lane B | Done | – | crates/imaging/src/assets.rs | icon_pack_generates_valid_ico_icns | working tree | – |
| I02 | Lane B | Done | – | crates/imaging/src/assets.rs | web_bundle_verifies_every_declared_size | working tree | – |
| I03 | Lane B | Partial | Window and CLI manifests not compared | crates/imaging/src/assets.rs | profile_round_trips_and_retries_only_selected_variants | working tree | Compare the two manifests |
| U01 | Lane C | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | devtools tests | working tree | Call the Rust engine from the page |
| U02 | Lane C | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | codegen tests | working tree | Call the Rust engine from the page |
| U03 | Lane C | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | text tests | working tree | Call the Rust engine from the page |
| U04 | Lane C | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | regex, cron, UUID tests | working tree | Call the Rust engine from the page |
| U05 | Lane D | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | masked env tests | working tree | Call the Rust engine from the page |
| U06 | Lane D | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | HAR and JWT tests | working tree | Call the Rust engine from the page |
| U07 | Lane D | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools | contrast tests | working tree | Call the Rust engine from the page |
| U08 | Lane D | Partial | Page uses its own TypeScript preview | crates/convert/src/devtools/codes.rs | a_dataset_reports_invalid_rows_apart | working tree | Call the Rust engine from the page |
| X01 | Lead | Done | – | crates/export/src/manifest_transfer.rs, Files | second receive already 1, copied 0 | working tree | – |
| X02 | Owner | Blocked | Local network needs your approval | – | – | working tree | Leave blocked |
| V01 | Lead | Untested | Window journey, zoom, narrow window | – | vitest only | working tree | Run the window journey |
| V02 | Lead | Partial | No PDF baseline compare | crates/cli/tests/cli.rs | d02_d04_v02 CLI fixture | working tree | Compare a generated PDF |
| V03 | Lead | Partial | No full privacy and drive matrix | crates/broker/tests | zip slip, watch recovery | working tree | – |
| V04 | Lead | Untested | This Mac only. No package, no measurements | – | library and CLI tests | working tree | Do not label other systems |
| V05 | Lead | Untested | Full gates not run | docs/coverage.md | – | working tree | Run scripts/test.sh and the window suite |

## Navigation

N1–N8 from the navigation brief. States match the Navigation table in [coverage.md](coverage.md). Re-checked against baseline `8bea814` on this Mac on 24 December 2026. Desktop vitest (319) and vue-tsc passed. `json_xml_html_and_markdown_use_the_same_import` passed, and `cargo check -p ff-worker` passed. No window journey, no `scripts/test.sh`, and no other system.

| ID | State | What was checked | Still open |
| --- | --- | --- | --- |
| N1 | Partial | Source: five destinations, pins, collapse and the credit. Vitest: both Home lists, pin, and Settings still opens when an update is offered. All tools shows the current file name | A real upgraded profile and a fresh window |
| N2 | Partial | The frozen 97-tool inventory still matches id, name, group and mode. “compare folders” opens that Files panel. “Fill & Sign” finds Fill or build a form, and “sign” still finds Sign with a certificate. A rename cannot apply a rule that was not previewed | Not every control was clicked |
| N3 | Untested | The bar has Read, Edit, Comment, Fill & Sign, Pages, Redact and Protect. A mode change waits until pending text is kept, including leaving the page grid and dragging pages onto another PDF. A unit test leaves the recorded mode unchanged when that step fails. Fill and sign separates a visual mark, a certificate and verification. Pages can turn, crop, split and save a rotated copy of the edited session | The edit, fill, pages and save journey was not done in a window |
| N4 | Partial | Signing asks for confirmation, and a unit test refuses it after the revision changes or the document closes. The form receives the open session, not the first file from disk | No test certificate, no cancelled signing in a window, and no independent check of a signature |
| N5 | Partial | An open picture follows the requested panel, and the panel click is remembered. Markdown to PDF opens the print view of the text on screen. Audio tools do not include the video-only fields | Saved image, media and Markdown outputs were not compared |
| N6 | Partial | Routing tests cover no file, the active file, two handles and a question that must not move the document. The same file handle focuses the open document. Opening the disk file again is a separate request and keeps the edited tab. A reviewed PDF table keeps its cells. Data Studio offers JSON, XML, HTML, Markdown and a paste; the paste test stubs the bridge. Files can be given the already chosen handles, and only an empty list is filled. Capture states that it did not grab the screen | A real file was not opened in the window. Real capture handoff, merge, an explicit drop and a closed tab were not walked |
| N7 | Untested | The shortcut map is unchanged from the baseline | Keyboard-only use, focus return, a narrow window and themes were not walked |
| N8 | Partial | On this Mac, vue-tsc passed and desktop vitest passed, 30 files and 319 tests. The JSON, XML, HTML and Markdown import test passed, and the worker typecheck passed. Broker settings tests were not re-run in this pass | `scripts/test.sh`, the window suite and other systems |

## Updates

Added a dedicated **Settings → Updates** section using Tauri Updater and the existing signed GitHub Releases workflow. Manual checks, optional daily checks, optional background downloads, release notes, update badge, progress, cancellation, signature verification, safe install/restart checks and recovery are implemented. Desktop updater tests passed including a disposable macOS install; no published feed or other packaged system was tried.
