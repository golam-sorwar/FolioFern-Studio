# Release evidence · 24 December 2026

**NOT READY** · 0.5.0 · `14e2722fb6b212624744d23e35d57fc3fda0b6be` plus local changes including pre-existing work. Source snapshot SHA-256 `895881e5c2cd4358522eb665656cd106e05cd2d5260d5c78b09e40607b7a8dad`. Hash sorted NUL-separated paths from `git ls-files -co --exclude-standard -z`, each followed by its binary SHA-256 digest, excluding this file. The base CI run 51592772647 was cancelled. No historical feature rating or platform pass carried forward.

| ID | Maturity and owner | Implementation and evidence | Remaining requirement |
| --- | --- | --- | --- |
| Baseline | Partial · lead | Verified the staged checkout against the tested hash with Git line endings. Only the script index in AGENTS.md changed afterwards to register mac-build-tools and test-publish. Checkout SHA-256 excluding this log is `c7b88245329f1aa0660b0b47b4666f26b07111ad963c11c90e5a90c7b0ac0a95`. | Run platform checks on the branch. |
| Inventory | Partial · lead | 97 catalogue actions, 65 forms, 92 choice fields with 378 options, 87 number and 23 length fields. Counted from the desktop catalogue. Generated types expose 112 operation and 142 command variants. CLI help lists 26 commands excluding help. | These overlap. Exercise every route with saved files and compare defaults across clients. |
| Build | Partial · QA | `scripts/test.sh` including `cargo all` and workspace tests with HEIF passed 1,261 Rust tests and 560 frontend tests in 43 files. Used Rustup Cargo 1.100.1 ahead of the broken Intel Cargo under /usr/local/bin. The Office test used a temporary read-only LibreOffice 26.8.4 mount, ejected after testing. `node scripts/test-cli.mjs --heif` passed 27 tests separately. Counts overlap. | Run exact snapshot on every target. |
| Opt-in | Partial · QA | Ran the three ignored tests separately. `cargo test --release -p ff-convert --test markdown_desk typing_is_timed -- --ignored --nocapture` passed, 10,486,502 bytes opened in 215 ms, median edit 38.9 ms, p95 62.0 ms. Ran the built extremes and compression_benchmark suites with `--ignored`. Two 4 GiB + 5 byte ZIP entries read back. Ghostscript ebook 71,723 bytes at 29.82 dB, screen 64,728 at 32.11 dB, target 99,103 at 32.39 dB on the same 894,756-byte page. Text matched in all three. | Compare more inputs and sustained typing in the native window. |
| Browser | Partial · QA | B means `FF_REQUIRE_FLOWS=1 node tests/ui/run.mjs` with local component fixtures and headless Chrome. 55/55 in light on the revised build. 55/55 in dark after the transfer and data fixes, then 7/7 affected dark flows after the OCR and selector changes. No skipped flows. The final change to the Rust media test adds exit diagnostics only. | Native webviews, OS permission prompts and physical devices. |
| Checks | Partial · lead | Passed `cargo fmt --check`, `cargo check-all`, `pnpm --dir apps/desktop build`, `format:check`, `node scripts/check-agent-docs.mjs`, `node scripts/rules.mjs`, `node scripts/notices.mjs --check`, `node scripts/coverage.mjs --check`, `git diff --check` and `bash scripts/test-publish.sh` with its local stand-in. | Recheck after further changes. |
| Performance | Partial · 11 | `FF_PROFILE=debug node scripts/measure.mjs`, macOS 27.3 arm64 M3 Pro 11 cores 18 GiB. 12 MP resize 0.34 s, 200 KB cap 2.85 s, sampled RSS 276 MiB, first tile 0.03 s, AVIF cancellation 0.01 s. RSS 165 → 175 MiB after 30 opens. | Release warm launch, idle CPU, memory trend, peak temporary disk, battery and low memory. |

## Findings

| ID | Maturity and owner | Implementation and verification | Remaining requirement |
| --- | --- | --- | --- |
| 6.1 | Partial · 7 | Masked URL headers, bodies and malformed sensitive fields. Paged preview, full masked copy and save. B developer-tools checked clipboard and file. `python3 tests/fixtures/check_cli.py` found no markers in either CLI stream, 501 entries, 201 headers on first, source hash unchanged. | Wider malformed corpus and parity across differing report schemas. |
| 6.2 | Partial · 9 | One print host with cleanup, stop between files and honest handoff labels. Desktop print-pages tests and B printing with simulated dialogs. | Native modal and nonmodal cancellation, spool status and separately authorised physical checks. |
| 6.3 | Partial · 3 | Resolve links and chart sources, review package entries. B papers and Rust publishing tests. Independent `unzip -Z1` and `cmp` on 331-byte ZIP found only Plan.md and tables/data.csv. Unlinked secret.csv excluded, input hashes unchanged. | Nested diagram syntax, missing assets and collision recovery across filesystems. |
| 6.4 | Partial · 8 | Review invalidation, filenames, confirmation and replacement proofs, hard-link protection, cancellation between groups. Rust file_ops and B transfer. Copy files safely also checks the list twice, hashes reviewed destinations again at commit and declines stale approval after edits, retry or restart. | Interrupt within a group of 16 and swap removable volumes mid-commit. |
| 6.5 | Partial · 6 | Queued, applied and saved steps separated. Explicit recipe save, dirty prompts, stale export guard. Serialized opening both inputs and preserved an undo of the final saved decision. B data-studio and reviewed-ledger. | Crash restoration of unsaved steps and legacy mappings. |
| 6.6 | Partial · 5 | Isolated write queues, offsets and stale callbacks. Desktop capture tests and B capture with controlled stream, pixel and playback checks. | Native duration, microphone sync, permissions and long writes. |
| 6.7 | Partial · 9 | Synchronous guard and frozen export settings. Desktop scan-view tests and B device, profiles, jam with fixtures. | Physical feeder disconnect and partial save retry. |
| 6.8 | Partial · 1 | Scoped ActualText handling. Rust editing tests cover direct edits and replacement. Stress example on seven made PDFs with seed 1 and arabic.pdf seeds 2 and 13, 100 edits each. 898 succeeded, two refused, zero bad. | Two rotations still change bracket extraction if allowed. Verify tags with assistive technology. |
| 6.9 | Partial · 4 | Explicit batch review when concealment is omitted. B picture-studio exercised cancellation and individual output. Lossless WebP setting separated from byte cap. | Native restart migration and per-file batch disclosure with varied crops. |
| 6.10 | Partial · 11 | Staged verified replacement, free space checks and AppImage extent validation. Rust updates tests include cancelled replacement and a disposable macOS update. B updates. | Real AppImage launch, power loss, rollback and Windows staging. |
| A1 | Partial · 8 | CLI state collisions and foreign cleanup paths protected by receipts. J11 and CLI tests. | Legacy or abandoned temporary files without receipts may remain. |
| A2 | Partial · 10 | Fixed paragraph cancellation and initial keyboard timing. Desktop text-editor tests and B edit. Improved directional search, navigation tests. | IME, VoiceOver and translated labels at 200%. |
| A3 | Partial · 5, 7 | Media clock and split validation, reserved generated names. Frontend tests, B clips, generated samples passed `tsc --strict --noEmit`, `php -l`, `dart analyze`. | VFR boundaries and multi-record schema generation across compilers. |
| A4 | Partial · 10 | Unknown selections, whitespace and nonfinite numeric settings rejected. F below. | Test persisted legacy recipes for each form. |
| A5 | Partial · 8 | Manifest creation now refuses existing files. Checkpoint paths cannot alias payloads or take numbered copies. CLI review and apply rejected exact and case-only collisions before copying. Independent JSON and SHA-256 checks verified numbered output and zero repeated copies. | Test Unicode volume aliases, power loss and a real remount. |
| A6 | Partial · 7 | Rechecked 33 additional HAR header pairs with synthetic markers in both clients. Covered credential paths, malformed names, OAuth and SAML parameters. | Free text and arbitrary user-defined fields can contain personal details. |
| A7 | Partial · 3 | `python3 tests/fixtures/check_ocr.py /System/Library/Fonts/Supplemental/Arial.ttf` matched all 30 words after whitespace normalisation in text, TSV, JSON, hOCR, HTML, Markdown, DOCX and PDF. No word or character errors on this receipt. Checked TSV ink boxes, hOCR bounds, JSON line selections, qpdf, Poppler and python-docx. Previously both a 12,000-pixel PDF render and a PNG at 200 DPI reported 300. Both now report 200. CLI text on make.py receipt.png and its 90° rotation had 0/183 character and 0/30 word errors. On page-photo.jpg, case-sensitive Levenshtein errors were 3/183 characters (1.64%) and 3/30 words (10%) after whitespace normalisation. The three case changes affected paper, A4 and signed. The order number and total matched. | Measure Bengali, Arabic and mixed scans, improve case recognition on photos. |
| A8 | Partial · 7 | Exported PNG through Developer Tools. Apple Vision independently decoded QR order-48213, EAN-13 4006381333931 and Code 128 AB-12. | Recheck printed codes with hardware. |
| A9 | Partial · 12 | B collide initially saw a temporary file because the ZIP button also matched Save as. The test now waits for the remaining draft’s enabled button, checks the exact file list and runs qpdf. Targeted retry passed. | Repeat under slow removable-storage writes. |
| A10 | Partial · 12 | During a concurrent workspace run, FFmpeg 7.1.1 x86_64 on Apple Silicon exited unsuccessfully with no stderr when decoding the fourth result of `a_second_sound_is_mixed_added_or_put_in_place`. Five consecutive isolated repeats passed. Added process status to the failure report. Final `FF_NEEDS_MEDIA=1 scripts/test.sh` run passed, including all 21 media integration tests. | Cause unresolved. Repeat under contention and with an arm64 independent decoder. |
| Local launcher | Partial · 11 | `./dev-local.command test` first failed sideways OCR with system Python 3.15 lacking Pillow. Local ignored launcher now uses an isolated environment with installed Python 3.14 and Pillow 12.3 when needed. 560 desktop and 27 CLI tests passed. `./dev-local.command run` with temporary home produced a visible 1254 × 784 window in 4.468 s including development server startup. Main process first observed 1.309 s before visibility. One sample 12 s later showed 0.0% CPU and 134,240 KiB RSS. A repeat with recompilation after OCR changes took 22.632 s overall, including 1.922 s from first sighting to visibility. RSS was 134,400 KiB and main CPU was 0.0% at one sample. | Not a packaged launch or sustained idle measurement. Launcher SHA-256 `edcc18bb4b9a13fe10ea3a54bb85360147fbd0f93aca47abadc3b99106abf911` outside repository snapshot. |

## Journey results

| ID | Maturity and owner | Verified steps | Remaining requirement |
| --- | --- | --- | --- |
| J01 | Partial · 10 | B document, history, small-window | Clean offline install and network observation |
| J02 | Partial · 1 | B edit, forms, assembling, Rust editing and stress | One continuous multilingual signed-form reorder and reopen |
| J03 | Partial · 1 | B trust and Rust signature tests | Cancel, edit, renew approval and independently validate the same signed revision with approved credentials |
| J04 | Partial · 2 | Debug CLI `compress --max 500000` on mixed-order.pdf, 1,490,780 → 481,403 bytes in 4.98 s, peak process RSS 327,254,016 bytes. qpdf, Poppler, Tesseract and source hash passed. At 288 DPI scan and tiny text unchanged, photo and thumbnail mean absolute differences 0.893 and 0.255. Second input with QR, logo, form and bookmark 1,506,061 → 490,529 bytes in 1.21 s. All four preserved. Vision read the same QR value, qpdf and PyMuPDF verified both files. | Repeat on varied real-world layouts and colour profiles |
| J05 | Partial · 9 | B jam, profiles, printing and scan separately | Authorised three-sheet physical interruption, OCR and one print |
| J06 | Partial · 4 | B images, picture-studio and models | Real nonpersonal HEIC fixture, hair alpha and GPS removal after chained edits |
| J07 | Partial · 3 | B markdown, studio, papers and ZIP inspection in 6.3 | Combined unsaved external-change and missing-asset recovery |
| J08 | Partial · 6 | B reviewed-ledger. PDF 62 rows against 63 in Excel. openpyxl found 62 matched, accepted reference with both exact values and decision note, one unmatched right key 000009. Original hashes unchanged. | Repeat with corrected cells and interrupted export |
| J09 | Partial · 7 | B developer-tools and CLI check in 6.1 | Compare all structured formats and native clipboard |
| J10 | Partial · 5 | B capture and clips with synthetic inputs, see A10 for intermittent decoder failure | Native restart, long VFR trim and independent sync measurement |
| J11 | Partial · 8 | `python3 tests/fixtures/check_cli.py` stopped after 9 of 100 BMP conversions. Retry 90 successes and one malformed, corrected retry one, last retry zero. Pillow verified every RGB image and hashes protected originals. Separate ImageMagick run also passed, 5.813 s before decoding. | Desktop queue interruption and full disk |
| J12 | Partial · 8 | B transfer, Rust file and archive tests, large ZIP readback | Combined destination change, rename, unplug, restore and compare on real media |
| J13 | Partial · 11 | B updates and disposable local package tests | Restart into updated app, previous-version upgrade and rollback on each OS |
| J14 | Partial · 8 | B recovery, unfinished and interrupted CLI job | Exhaust disk during checkpoint write and verify no device replay on restart |

## Supporting capabilities and platforms

| ID | Maturity and owner | Evidence | Remaining requirement |
| --- | --- | --- | --- |
| Shell | Partial · 10 | Five navigation destinations, B access, small-window, history, onward, credit | Pins, palette, context menus, shortcuts and drag-and-drop with native assistive technology |
| Editors | Partial · 1, 4 | Seven PDF modes and eight picture panels, B edit, objects, picture-studio | Every panel at 200%, high DPI and keyboard only |
| Automation | Partial · 8 | B jobs, batch, recovery, CLI recovery tests | Watched-folder disconnect, restart and large queues |
| Components | Partial · 3 | B languages, models, ask | Missing packs, all supported language combinations and offline restoration |
| Mac arm64 | Partial · 12 | Local Rust, CLI, Chromium, native development window and disposable updater fixture | Native clean install, upgrade, retention, privacy permissions, hardware, accessibility, offline isolation and uninstall |
| Mac Intel | Blocked · 12 | No Intel Mac verified | Run same native suite on Intel hardware |
| Windows x64 | Blocked · 12 | No Windows host verified | Run native installer, codec, device and recovery suite |
| Debian | Blocked · 12 | No Debian host verified | Install .deb and repeat native suite with removable drive |
| AppImage | Blocked · 12 | Only helper tests on Mac | Run signed disposable package on Linux, interrupt installation, launch and roll back |

## Reference workflows

| ID | Owner and status | Comparison evidence | Remaining requirement |
| --- | --- | --- | --- |
| R1 | 2 · Partial | [Acrobat optimizer](https://helpx.adobe.com/au/acrobat/desktop/create-documents/optimize-pdfs/pdf-optimizer-settings.html), [PDF24](https://tools.pdf24.org/en/compress-pdf) and [iLovePDF](https://www.ilovepdf.com/compress_pdf?w=104) informed the review of control over compression and quality. | Compare the capped result on more local fixtures. No documents submitted to online tools. |
| R2 | 9 · Partial | [Preview print options](https://support.apple.com/guide/preview/print-pdfs-and-images-prvw15175/mac) and [NAPS2 batch scanning](https://www.naps2.com/doc/batch-scan) provide reference workflows for layout and feeding. | Confirm physical alignment and interruption handling. |
| R3 | 3, 5, 7 · Partial | Reviewed [Calc text import](https://help.libreoffice.org/latest/en-US/text/shared/00/00000208.html?DbPAR=CALC&System=WIN), [HandBrake quality controls](https://github.com/HandBrake/HandBrake-docs/blob/master/source/docs/en/latest/technical/video-cq-vs-abr.markdown) and [DevToys](https://devtoys.app/) for import, compression and utility comparisons. | Independently compare locale handling, quality across codecs and large structured inputs. |

## Individual action evidence

U → P means no individual baseline rating available and only partial evidence now. No numeric level or weighted score assigned. C means catalogue and navigation coverage only. F includes the form settings checks in `pnpm --dir apps/desktop test` (lib.test.ts). Neither verifies a complete action. Named tests are related evidence from `scripts/test.sh` or browser flows. Some exercise only a shared engine or nearby workflow. For example, `every_pdf_tool_runs` checks job completion, file length and branding, without proving visual fidelity. Owners are the numbered responsibilities. Each row still needs independent normal, complex, invalid, cancellation, original preservation, output, performance, accessibility and platform checks wherever absent.

| ID and action | Before → now | Owner | Check and related evidence | Next specific test |
| --- | --- | --- | --- | --- |
| 01 Convert and compress video | U → P | 5 | F · `uneven_frame_times_are_kept` | VFR phone footage and HDR colour |
| 02 Convert and extract audio | U → P | 5 | F · `tracks_are_treated_as_announced` | Track choice and sample precision |
| 03 Split video | U → P | 5 | F · `a_file_is_divided_without_losing_or_repeating_anything` | Cuts across keyframes |
| 04 Join videos | U → P | 5 | F · `different_clips_become_one_film` | Mixed frame rates and sync |
| 05 Add sound to a video | U → P | 5 | F · `a_second_sound_is_mixed_added_or_put_in_place` | Offset and mix levels |
| 06 Pictures from a video | U → P | 5 | F · `pictures_are_taken_out` | Frame timestamps |
| 07 Watermark video | U → P | 5 | F · `a_mark_stands_where_it_was_put` | Watermark positioning after rotation |
| 08 Subtitles | U → P | 5 | F · `subtitles_are_taken_out_moved_added_and_burned_in` | RTL line wrapping and timing |
| 09 Replace a green screen | U → P | 5 | F · `a_new_background_appears_behind_the_subject` | Hair edges and colour spill |
| 10 Repair video or audio | U → P | 5 | F · `damaged_files_are_saved_to_a_new_copy` | Truncated multi-stream files |
| 11 Split audio | U → P | 5 | F · `sound_is_divided_at_silence` | Decimal cuts in long audio |
| 12 Join audio | U → P | 5 | F · `joined_music_has_no_gap` | Gapless join across codecs |
| 13 Data Studio | U → P | 6 | C · `B reviewed-ledger` | Crash restore of pending recipes |
| 14 Capture and record | U → P | 5 | C · `B capture` | Native window and microphone restart |
| 15 Files | U → P | 8 | C · `folder_sync_archive_and_transfer_keep_places_off_the_reply` | Disconnect during a large file |
| 16 Developer Tools | U → P | 7 | C · `B developer-tools` | Cross-format precision and CLI parity |
| 17 Edit PDF | U → P | 1 | C · `moving_a_mixed_direction_block_never_loses_a_bracket` | Mixed-script rotation and embedded fonts |
| 18 Read and search | U → P | 1 | C · `B document` | Split-run screen reader order |
| 19 Add text and pictures | U → P | 1 | C · `every_pdf_tool_runs` | Pending placement through print |
| 20 Highlight and comment | U → P | 1 | C · `comments_travel_to_another_copy_once` | Annotation destinations after reorder |
| 21 Fill or build a form | U → P | 1 | C · `every_kind_of_field_shows_in_two_readers_before_and_after_flattening` | Overflow and scripted fields |
| 22 Build a form | U → P | 1 | C · `B build` | Repeated field names |
| 23 Fill many copies of a form | U → P | 1 | C · `a_workbook_fills_one_form_per_row_and_problems_are_named` | Invalid rows and duplicates |
| 24 Form data to a file | U → P | 1 | F · `form_data_and_copies` | Import after export across readers |
| 25 Redact | U → P | 1 | C · `redaction_removes_every_copy` | Embedded assets after redaction |
| 26 Find and redact | U → P | 1 | C · `sensitive_text_is_suggested_with_its_place` | Cross-run matches under rotation |
| 27 Organise pages | U → P | 2 | C · `page_operations_keep_geometry_links_and_counts` | Combined links and forms after reorder |
| 28 Find and replace text | U → P | 1 | F · `replacing_a_word_keeps_the_other_accessible_spans` | Ligatures across tagged spans |
| 29 Merge | U → P | 2 | F · `merge_keeps_forms_bookmarks_and_text` | Duplicate interactive names |
| 30 Combine front and back scans | U → P | 2 | F · `B assembling` | Odd duplex backs |
| 31 Split | U → P | 2 | F · `near_blank_pages_can_be_kept_out_of_a_split` | Bookmarks spanning slices |
| 32 Extract pages | U → P | 2 | F · `every_pdf_tool_runs` | Destination retargeting |
| 33 Remove pages | U → P | 2 | F · `removed_pages_leave_no_pictures_behind` | Dangling references |
| 34 Rotate pages | U → P | 2 | F · `cropped_and_turned_pages_keep_fields_at_their_displayed_places` | Rotated widget rectangles |
| 35 Crop pages | U → P | 2 | F · `every_pdf_tool_runs` | Unusual crop boxes |
| 36 Change page size | U → P | 2 | F · `resizing_keeps_cropped_content_out_of_sight` | Mixed units and annotations |
| 37 Several pages per sheet | U → P | 2 | F · `impose::tests::booklet_sides` | Duplex booklet alignment |
| 38 New PDF | U → P | 2 | F · `B assembling` | Nonstandard sheet sizes |
| 39 Page numbers | U → P | 2 | F · `every_pdf_tool_runs` | Rotated pages and long labels |
| 40 Page labels | U → P | 2 | F · `places_labels_and_bookmarks_survive_page_changes` | Nested labels after reorder |
| 41 Watermark PDF | U → P | 2 | F · `B document` | Translucency against dark backgrounds |
| 42 Picture watermark for PDF | U → P | 2 | F · `picture_watermarks_are_stored_once` | Colour profiles and masks |
| 43 List comments | U → P | 2 | F · `pages_comments_and_printing_through_the_whole_application` | Thread replies and complex scripts |
| 44 Title and details | U → P | 2 | F · `every_pdf_tool_runs` | Hidden document properties |
| 45 Flatten | U → P | 2 | F · `flattening_keeps_a_comment_it_has_no_way_to_draw` | Editable versus flattened appearances |
| 46 Compress PDF | U → P | 2 | F · `a_report_says_what_is_large_and_what_a_rebuild_would_lose` | QR and logo close-ups in capped output |
| 47 PDF to greyscale | U → P | 2 | F · `every_pdf_tool_runs` | Spot colours and ICC |
| 48 Repair PDF | U → P | 2 | F · `a_file_that_was_cut_off_gives_back_the_pages_that_are_whole` | Independent loss inventory on truncated files |
| 49 Recognise text | U → P | 3 | F · `two_languages_on_one_page_are_both_found` | Multilingual word error rate |
| 50 Check recognised text | U → P | 3 | C · `recognising_again_never_doubles_the_layer` | Correction layer duplication |
| 51 Text and positions from scans | U → P | 3 | F · `recognition_through_the_whole_application` | Word position accuracy under adaptive DPI |
| 52 PDF for archiving | U → P | 2 | F · `archiving_never_reveals_hidden_marks` | External conformance validation |
| 53 Key sentences | U → P | 3 | F · `key_sentences_are_quotes_with_pages` | Long multilingual documents |
| 54 Ask a document | U → P | 3 | F · `passages_answer_with_quotes_and_pages` | Answer grounding on absent facts |
| 55 Translate | U → P | 3 | F · `B languages` | Mixed script pack accuracy |
| 56 Scan from a device | U → P | 9 | C · `simulated_scanners_deliver_pages_and_can_be_stopped` | Physical feeder and duplex recovery |
| 57 Images to PDF | U → P | 4 | F · `B images` | Phone EXIF and colour fidelity |
| 58 Documents to PDF | U → P | 3 | F · `a_report_from_word_keeps_its_text_tables_pictures_and_page_numbers` | Complex Word styles and embedded objects |
| 59 Spreadsheet to PDF | U → P | 3 | F · `a_cell_whose_formula_has_no_stored_result_is_named` | Uncached formula totals and dates |
| 60 Slides to PDF | U → P | 3 | F · `slides_take_their_look_from_the_layout_and_hidden_ones_wait_to_be_asked_for` | Chart layout against native slides |
| 61 Markdown to PDF | U → P | 3 | F · `markdown_files_become_pdfs_with_the_pictures_that_were_given` | Wide tables across page breaks |
| 62 Markdown Studio | U → P | 3 | C · `bundles_take_only_data_named_by_a_chart_or_map` | External changes during crash recovery |
| 63 Web page or text to PDF | U → P | 3 | F · `a_saved_web_page_keeps_its_boxes_lists_tables_and_links` | Offline assets and long lines |
| 64 PDF to JPG | U → P | 3 | F · `B convert` | Printed dimensions and colour |
| 65 PDF to PNG | U → P | 3 | F · `every_pdf_tool_runs` | Alpha and rotated dimensions |
| 66 PDF to WebP | U → P | 3 | F · `B convert` | Decoded lossless comparison |
| 67 Extract pictures | U → P | 3 | F · `B convert` | Unusual masks and colour spaces |
| 68 PDF to Word | U → P | 3 | F · `every_pdf_tool_runs` | Editable reading order in Word |
| 69 PDF to Excel | U → P | 6 | F · `every_pdf_tool_runs` | Native date and amount types |
| 70 Choose tables in a PDF | U → P | 6 | C · `B reviewed-ledger` | Edited cells and repeated headers |
| 71 PDF to CSV | U → P | 6 | F · `every_pdf_tool_runs` | Multiline escaping and identifiers |
| 72 PDF to PowerPoint | U → P | 3 | F · `every_pdf_tool_runs` | Native PowerPoint layout |
| 73 PDF to text | U → P | 3 | F · `every_pdf_tool_runs` | RTL selection across columns |
| 74 PDF to Markdown | U → P | 3 | F · `every_pdf_tool_runs` | Footnotes and formulas |
| 75 PDF to web page | U → P | 3 | F · `every_pdf_tool_runs` | Local links and reading order |
| 76 Resize image | U → P | 4 | C · `specification_geometry` | Physical units with no upscale |
| 77 Compress image | U → P | 4 | C · `webp_target_prefers_exact_graphics` | Preset migration across restart |
| 78 Convert | U → P | 4 | C · `lossless_keeps_every_pixel` | Animated timing and HDR |
| 79 Crop image | U → P | 4 | C · `B picture-studio` | Rotated EXIF crop |
| 80 Straighten a page photo | U → P | 4 | C · `scan::tests::finds_and_straightens_a_sheet` | Perspective and faint edges |
| 81 Clean up scans | U → P | 4 | F · `B scan` | Faint handwriting preservation |
| 82 Rotate and flip | U → P | 4 | C · `lossless_jpeg_removes_gps_but_keeps_rotation` | ICC after orientation |
| 83 Light and colour | U → P | 4 | C · `a_curve_maps_tones_smoothly_and_channels_apart` | High depth gradients |
| 84 Text, shapes and blur | U → P | 4 | C · `shapes_scale_with_the_picture` | Concealment after reopening |
| 85 Remove background | U → P | 4 | F · `the_brush_brings_parts_back_and_takes_parts_away` | Fine hair alpha |
| 86 Enlarge and restore | U → P | 4 | F · `B models` | Restoration detail disclosure |
| 87 Contact sheet | U → P | 4 | F · `B images` | Long filenames and mixed orientation |
| 88 Remove photo details | U → P | 4 | F · `a_phone_photo_becomes_an_upload_without_its_place` | Independent phone GPS inspection |
| 89 Protect PDF | U → P | 1 | F · `merge_protect_unlock_split` | Permissions in independent readers |
| 90 Sign with a certificate | U → P | 1 | F · `sign_check_and_archive` | Revision reapproval on a signed copy |
| 91 Check document | U → P | 1 | C · `B trust` | Offline trust chain evidence |
| 92 Remove password | U → P | 1 | F · `merge_protect_unlock_split` | Signed original protection |
| 93 Clean before sharing | U → P | 1 | C · `every_pdf_tool_runs` | Embedded metadata and attachments |
| 94 Compare documents | U → P | 2 | C · `small_shifts_are_no_difference_but_numbers_and_dates_are` | High zoom localised changes |
| 95 Prepare for upload | U → P | 2 | C · `a_phone_photo_becomes_an_upload_and_its_copy_is_the_same_file` | Multi-file limits and rollback |
| 96 Batch and recipes | U → P | 8 | C · `one_hundred_inputs_with_a_collision_retry_only_the_bad_picture` | Desktop crash and retry |
| 97 Copy files safely | U → P | 8 | C · `retry_rechecks_copies_after_an_interrupted_hundred_file_batch` | Volume replacement during commit |
