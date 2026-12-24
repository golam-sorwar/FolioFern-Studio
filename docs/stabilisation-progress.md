# Stabilisation progress

Findings from the product review of 24 December 2026 and from checking it against
the code. A finding is closed only when its test passes and the result was
checked independently. Root cause, correction, test and evidence are filled in
as each one closes.

**Statuses:** Fixed and verified · Already verified · Fixed, awaiting platform
verification · Blocked with specific evidence · Disproved with evidence. Until
then a finding is Open. An open row may have a correction and a test: the
separate check found a case they do not cover, described below.

## Findings

| ID | Finding | Area | Root cause | Correction | Test | Status |
| --- | --- | --- | --- | --- | --- | --- |
| H1 | Marked areas stay readable in a saved PDF | PDF editor | Marks were only marks until a separate step | Save asks to remove them first | UI flow unfinished; pdf tests | Fixed and verified |
| H2 | Typed or drawn content is missing from the saved file | PDF editor | Content not yet added was not part of the save | Added before save, print and hand-over | UI flow unfinished; pdf tests | Fixed and verified |
| H3 | Page numbers print as 000001 | PDF | Zero padding applied to every number | Only Bates numbers are padded | UI flow unfinished; pdf tests | Fixed and verified |
| F01 | An unmatched row is missing from the exceptions | Data Studio | A decision on a repeated key relabelled the whole group | Groups split into pairs and left-only or right-only rows; Ignore no longer changes a status | data-review.test.ts; a_repeated_key_comes_with_the_rows_that_belong_together | Fixed and verified |
| F02 | An old comparison can be saved after input changes | Data Studio | The result was not tied to what produced it | Any table, mapping, rule or transform change blocks Review and Save | data-review.test.ts "cannot save a comparison once its rules or tables have changed" | Fixed and verified |
| F03 | Formatting JSON changes values | Developer Tools | Parsed and written out again | Text is laid out again, never re-serialised | devtools.test.ts, exact numbers and duplicate keys | Fixed and verified |
| F04 | A transfer is reported verified against the wrong destination | Files | Saved progress was not tied to a folder and was trusted | Progress per destination; every saved file read and hashed again | a_copy_counts_as_verified_only_while_the_file_in_this_folder_still_matches | Fixed and verified |
| F05 | Capture and recording are simulated | Capture | The page was a stand-in | System capture and recording; unavailable switches say why | capture.test.ts; broker capture.rs; UI flow capture | Fixed, awaiting platform verification |
| F06 | Pasted, file and reviewed PDF inputs are mixed up | Data Studio | Reviewed cells were replaced by reading the file again | The reviewed table is what is compared | data-review.test.ts "compares the reviewed cells, not the file they came from" | Fixed and verified |
| F07 | Duplicate column headers give a false match | Data Studio | Columns were found by name | Repeated names are numbered, with a warning | columns_that_share_a_name_are_numbered_and_each_one_is_compared | Fixed and verified |
| F08 | Code generation drops fields | Developer Tools | Fields taken from the first record only | All records give the fields; names escaped | devtools.test.ts | Fixed and verified |
| F09 | Unsaved decisions close without asking; idle tabs block updates | Data Studio, updates | No unsaved check on these pages | Pages ask before losing work; empty idle pages do not block an update | data-review.test.ts, updates.test.ts, devtools.test.ts | Fixed and verified |
| F10 | Recovery can be lost when the new copy fails to write | Recovery | The old checkpoint was removed before the new one was written | Removed only after the new one is durable | recovered_work_stays_offered_until_its_new_note_is_written | Fixed and verified |
| F11 | An interrupted rename can strand or overwrite files | Files | No record of a rename in progress | A record is written first and replayed after a crash, never overwriting | rename.rs tests; a_rename_cut_off_by_a_crash_is_put_back_at_the_next_start | Fixed and verified |
| F12 | One browser test silently replaces another | Tests | Two flows had one name | Renamed; the runner now fails on a repeated name | UI flow picture-studio; the guard failed before the rename | Fixed and verified |
| F13 | A cancelled update download starts again | Updates | A cancel was forgotten at the next preference change | Stays cancelled until asked again | updates.test.ts | Fixed and verified |
| F14 | "sign pdf" and "rotate pdf" find nothing | Search | No synonyms | Actions and formats found by everyday words | catalogue.test.ts | Fixed and verified |
| F15 | Search stops at 64,000 letters without saying | Developer Tools | Silent cut | Limit of 1,000,000 characters, said on screen | devtools.test.ts | Fixed and verified |
| F16 | Impossible schedules and millisecond dates are misread | Developer Tools | Fields echoed without range checks | Ranges and units checked | devtools.test.ts | Fixed and verified |
| F17 | Arrow keys do not move focus between steps | Data Studio | Arrow keys changed the step without moving focus | Focus follows, closed steps skipped | data-review.test.ts "moves the focus with the arrow keys" | Fixed and verified |
| F18 | Clear leaves the Wi-Fi password and contact | Developer Tools | Clear reset only some fields | All fields reset | devtools.test.ts | Fixed and verified |
| F19 | Update download has no free space check | Updates | No check | Room checked before download and before install | a_package_that_cannot_fit_is_not_downloaded | Fixed, awaiting platform verification |
| N1 | Transforms run again on a pasted table | Data Studio | Steps applied to the already changed table | Steps start from the table as opened | data-review.test.ts "applies the steps to the table as it was opened" | Fixed and verified |
| N2 | Transfer conflicts are not shown | Files | Counts not shown | Conflict, skipped and failed counts shown; CLI exit code | a_receive_says_what_did_not_arrive_and_its_preview_reads_the_saved_progress | Fixed and verified |
| N3 | Contact cards carry an invented phone number | Developer Tools | A sample value was built in | Only typed fields go into the card, with , and ; kept | devtools.test.ts; codes.rs | Fixed and verified |
| N4 | Folder sync acts on an old preview | Files | The plan outlived its inputs | Any change drops the plan; a new preview drops the old checkpoint | files-view.test.ts; a_new_sync_preview_does_not_take_over_what_an_earlier_run_finished | Fixed and verified |
| N5 | Amounts with separators or currency signs are not totalled | Data Studio | Only bare numbers were read | Separators, signs and currency codes read; ambiguous ones listed | amounts tests in reconcile.rs | Fixed and verified |
| N6 | No QR code or barcode is drawn | Developer Tools | Only the text was prepared | QR, EAN-13 and Code 128 drawn by the program | codes.rs; decoded with a separate reader | Fixed and verified |
| N7 | A regular expression can freeze the window | Developer Tools | Ran on the window thread | Runs in a worker with a 2 second limit | devtools.test.ts | Fixed and verified |
| Q1 | PDF to Excel can drop a header row | Conversion | A painted header band was not joined to its rows | Joined; merged cells split | convert/tests/structure.rs | Fixed and verified |
| Q2 | Spreadsheet to PDF leaves totals blank | Conversion | No stored result and no formula evaluator | Empty cells named by sheet and address (not computed without LibreOffice) | a_cell_whose_formula_has_no_stored_result_is_named | Fixed and verified |
| Q3 | A typed signature is saved as stripes | PDF | Letters were stroked | Letters filled | signature-pad.test.ts | Fixed and verified |
| Q4 | Repair PDF refuses damaged files | PDF | A cut file has no page list | Whole pages recovered, losses said | a_file_cut_off_before_its_list_can_be_repaired | Fixed and verified |
| Q5 | Bengali and Arabic text is damaged on the way out | Conversion | ActualText ignored; right-to-left order; marks painted apart from their words | Read and ordered; marks rejoined; brackets follow the line; warns to compare | structure.rs; CLI test | Fixed and verified |
| Q6 | A sideways page is read as nonsense | OCR | Page direction detection was off | On by default | a_page_that_lies_on_its_side_is_read_without_being_asked | Fixed and verified |
| Q7 | Old Office files are accepted and fail later | Conversion | Checked only at conversion | Refused when chosen, with what to do | worker view.rs test | Fixed and verified |
| Q8 | Odd output names, bare warnings, success mark on a rejected file | General | Empty name parts, missing words, wrong tone | Corrected | names.rs, lib.test.ts, file-list.test.ts | Fixed and verified |

## What the separate check found

Checked on Linux against the commit "Fix navigation, recovery, right-to-left
text and repair faults", with new inputs.

- Q5 was open at that check and is fixed since. The same LibreOffice page gives
  "ذهب أحمد إلى السوق، واشترى خبزا، ثم عاد." back as typed, and "(مرحبا)" in a
  line of Markdown is drawn the right way round. What remains is in the
  [limits](limitations.md).
- F06: the report holds the rows on screen, and says when a file has changed
  or gone since it was opened.
- F09: placed form fields, typed words to redact, columns matched by hand,
  unsaved results and Data Studio steps are asked about before a tab closes.
  Untouched pages close at once.
- F11: the program was killed at each rename step, also while undoing, with
  files of equal size and change time. Every file got its own name back, and a
  newer file with an old name was kept.
- Q4: in 267 repaired copies of cut files no page showed unrelated data, and
  rotating, numbering or repairing them again brought no errors. A lost font
  is reported as missing.
- Also checked: review decisions come back after a crash and are held back when
  a source file changed; typed text that was never placed stops save and print
  with a message; Hebrew and Arabic brackets stay right when a LibreOffice page
  is edited; retrying a stopped command-line run makes no second copies.
- F05 and F19 need installed programs on each system: real screen and
  microphone capture, and a real update.

## Verification so far

- H1 to H3: the browser flow `unfinished` saves, reads the files back with
  `pdftotext` and checks each case, on `main` and on the 0.4.0 base.
- For 0.5.0: 1,245 Rust tests, 455 page tests, 51 browser flows and Clippy for
  Linux and Windows passed. The checks on GitHub passed on Linux, Windows and
  Apple silicon. Each installer was installed over 0.4.0 on a build machine
  and kept settings and history.
- On the commit named above: 1,241 Rust tests passed, and the one test that
  cannot pass as the administrator user passed as an ordinary user. 449 page
  tests, 51 browser flows and Clippy for Linux and Windows passed.
- Separate check on Linux: results read with a second reader; page logic with a
  stood-in updater; capture with a drawn screen in Chromium.
- Not verified on any finding: installed applications on Windows, macOS or Linux,
  real scanners, printers or capture devices.

## Still open besides the findings

- Random edits on `crates/pdf/tests/made/arabic.pdf`, the sample with Hebrew,
  pass with seed 1 but now and then report "bad" with other seeds (seeds 2 and
  13: 1 of 100 each).
- An update package is held in memory while it downloads and installs.
- On Linux AppImage, losing power during installation can leave the program
  incomplete.
- There is no browser flow for Data Studio, Developer Tools or the update
  window.
- Journeys J01 to J14 were walked only in part, on Linux, with the command line,
  made-up files and browser flows. Installed programs, scanners, printers,
  system capture and a published update were not tried. J05 is blocked: there is
  no scanner or printer here.
- Navigation, accessibility and performance had no separate check.
- A command-line run that is killed can leave a hidden `.tmp` file among the
  results.

## Commands

```bash
cargo fmt --check
cargo check-all
scripts/test.sh
node tests/ui/run.mjs
node scripts/rules.mjs
node scripts/notices.mjs --check
node scripts/coverage.mjs --check
(cd apps/desktop && pnpm format:check && pnpm build && pnpm test)
```
