# Stabilisation progress

Findings from the product review of 24 December 2026 and from checking it against
the code. A finding is closed only when its test passes and the result was
checked independently. Root cause, correction, test and evidence are filled in
as each one closes.

**Statuses:** Fixed and verified · Already verified · Fixed, awaiting platform
verification · Blocked with specific evidence · Disproved with evidence. Until
then a finding is Open. A row with a correction and a test filled in is fixed in the code and
waits for the separate check.

## Findings

| ID | Finding | Area | Root cause | Correction | Test | Status |
| --- | --- | --- | --- | --- | --- | --- |
| H1 | Marked areas stay readable in a saved PDF | PDF editor | Marks were only marks until a separate step | Save asks to remove them first | UI flow unfinished; pdf tests | Fixed and verified |
| H2 | Typed or drawn content is missing from the saved file | PDF editor | Content not yet added was not part of the save | Added before save, print and hand-over | UI flow unfinished; pdf tests | Fixed and verified |
| H3 | Page numbers print as 000001 | PDF | Zero padding applied to every number | Only Bates numbers are padded | UI flow unfinished; pdf tests | Fixed and verified |
| F01 | An unmatched row is missing from the exceptions | Data Studio | A decision on a repeated key relabelled the whole group | Groups split into pairs and left-only or right-only rows; Ignore no longer changes a status | data-review.test.ts; a_repeated_key_comes_with_the_rows_that_belong_together | Open |
| F02 | An old comparison can be saved after input changes | Data Studio | The result was not tied to what produced it | Any table, mapping, rule or transform change blocks Review and Save | data-review.test.ts "cannot save a comparison once its rules or tables have changed" | Open |
| F03 | Formatting JSON changes values | Developer Tools | Parsed and written out again | Text is laid out again, never re-serialised | devtools.test.ts, exact numbers and duplicate keys | Open |
| F04 | A transfer is reported verified against the wrong destination | Files | Saved progress was not tied to a folder and was trusted | Progress per destination; every saved file read and hashed again | a_copy_counts_as_verified_only_while_the_file_in_this_folder_still_matches | Open |
| F05 | Capture and recording are simulated | Capture | The page was a stand-in | System capture and recording; unavailable switches say why | capture.test.ts; broker capture.rs; UI flow capture | Open |
| F06 | Pasted, file and reviewed PDF inputs are mixed up | Data Studio | Reviewed cells were replaced by reading the file again | The reviewed table is what is compared | data-review.test.ts "compares the reviewed cells, not the file they came from" | Open |
| F07 | Duplicate column headers give a false match | Data Studio | Columns were found by name | Repeated names are numbered, with a warning | columns_that_share_a_name_are_numbered_and_each_one_is_compared | Open |
| F08 | Code generation drops fields | Developer Tools | Fields taken from the first record only | All records give the fields; names escaped | devtools.test.ts | Open |
| F09 | Unsaved decisions close without asking; idle tabs block updates | Data Studio, updates | No unsaved check on these pages | Pages ask before losing work; empty idle pages do not block an update | data-review.test.ts, updates.test.ts, devtools.test.ts | Open |
| F10 | Recovery can be lost when the new copy fails to write | Recovery | The old checkpoint was removed before the new one was written | Removed only after the new one is durable | recovered_work_stays_offered_until_its_new_note_is_written | Open |
| F11 | An interrupted rename can strand or overwrite files | Files | No record of a rename in progress | A record is written first and replayed after a crash, never overwriting | rename.rs tests; a_rename_cut_off_by_a_crash_is_put_back_at_the_next_start | Open |
| F12 | One browser test silently replaces another | Tests | Two flows had one name | Renamed; the runner now fails on a repeated name | UI flow picture-studio; the guard failed before the rename | Open |
| F13 | A cancelled update download starts again | Updates | A cancel was forgotten at the next preference change | Stays cancelled until asked again | updates.test.ts | Open |
| F14 | "sign pdf" and "rotate pdf" find nothing | Search | No synonyms | Actions and formats found by everyday words | catalogue.test.ts | Open |
| F15 | Search stops at 64,000 letters without saying | Developer Tools | Silent cut | Limit of 1,000,000 characters, said on screen | devtools.test.ts | Open |
| F16 | Impossible schedules and millisecond dates are misread | Developer Tools | Fields echoed without range checks | Ranges and units checked | devtools.test.ts | Open |
| F17 | Arrow keys do not move focus between steps | Data Studio | Arrow keys changed the step without moving focus | Focus follows, closed steps skipped | data-review.test.ts "moves the focus with the arrow keys" | Open |
| F18 | Clear leaves the Wi-Fi password and contact | Developer Tools | Clear reset only some fields | All fields reset | devtools.test.ts | Open |
| F19 | Update download has no free space check | Updates | No check | Room checked before download and before install | a_package_that_cannot_fit_is_not_downloaded | Open |
| N1 | Transforms run again on a pasted table | Data Studio | Steps applied to the already changed table | Steps start from the table as opened | data-review.test.ts "applies the steps to the table as it was opened" | Open |
| N2 | Transfer conflicts are not shown | Files | Counts not shown | Conflict, skipped and failed counts shown; CLI exit code | a_receive_says_what_did_not_arrive_and_its_preview_reads_the_saved_progress | Open |
| N3 | Contact cards carry an invented phone number | Developer Tools | A sample value was built in | Only typed fields go into the card, with , and ; kept | devtools.test.ts; codes.rs | Open |
| N4 | Folder sync acts on an old preview | Files | The plan outlived its inputs | Any change drops the plan; a new preview drops the old checkpoint | files-view.test.ts; a_new_sync_preview_does_not_take_over_what_an_earlier_run_finished | Open |
| N5 | Amounts with separators or currency signs are not totalled | Data Studio | Only bare numbers were read | Separators, signs and currency codes read; ambiguous ones listed | amounts tests in reconcile.rs | Open |
| N6 | No QR code or barcode is drawn | Developer Tools | Only the text was prepared | QR, EAN-13 and Code 128 drawn by the program | codes.rs; decoded with a separate reader | Open |
| N7 | A regular expression can freeze the window | Developer Tools | Ran on the window thread | Runs in a worker with a 2 second limit | devtools.test.ts | Open |
| Q1 | PDF to Excel can drop a header row | Conversion | A painted header band was not joined to its rows | Joined; merged cells split | convert/tests/structure.rs | Open |
| Q2 | Spreadsheet to PDF leaves totals blank | Conversion | No stored result and no formula evaluator | Empty cells named by sheet and address (not computed without LibreOffice) | a_cell_whose_formula_has_no_stored_result_is_named | Open |
| Q3 | A typed signature is saved as stripes | PDF | Letters were stroked | Letters filled | signature-pad.test.ts | Open |
| Q4 | Repair PDF refuses damaged files | PDF | A cut file has no page list | Whole pages recovered, losses said | a_file_cut_off_before_its_list_can_be_repaired | Open |
| Q5 | Bengali and Arabic text is damaged on the way out | Conversion | ActualText ignored; right-to-left order | Read and ordered; warns to compare. One Arabic comma still misplaced | structure.rs; CLI test | Open |
| Q6 | A sideways page is read as nonsense | OCR | Page direction detection was off | On by default | a_page_that_lies_on_its_side_is_read_without_being_asked | Open |
| Q7 | Old Office files are accepted and fail later | Conversion | Checked only at conversion | Refused when chosen, with what to do | worker view.rs test | Open |
| Q8 | Odd output names, bare warnings, success mark on a rejected file | General | Empty name parts, missing words, wrong tone | Corrected | names.rs, lib.test.ts, file-list.test.ts | Open |

## Verification so far

- H1 to H3: the browser flow `unfinished` saves, reads the files back with
  `pdftotext` and checks each case, on `main` and on the 0.4.0 base.
- Fixes of F, N and Q findings on `main`: 1,216 Rust tests passed; one test that
  cannot pass as the administrator user passed as an ordinary user. Page tests,
  Clippy and all 50 browser flows passed on Linux.
- Not verified on any finding: installed applications on Windows, macOS or Linux,
  real scanners, printers or capture devices.

## Still open besides the findings

- Data Studio decisions do not survive a crash.
- Random edits on `crates/pdf/tests/made/arabic.pdf` report "bad" results, which
  `AGENTS.md` does not allow.
- Navigation and accessibility, performance, and the walk through journeys J01
  to J14 have not been done.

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
