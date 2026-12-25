#!/bin/sh
# Builds everything first: the end-to-end tests start the real worker binary.
set -e
cd "$(dirname "$0")/.."

# Tests that hold a fixed fault in place. A fault can come back unnoticed once its test is gone, so one that is
# removed, renamed or ignored fails the run. They are looked for in the source, as some run on one system only.
rust_tests="
the_desktop_executable_matches_the_product_name
a_name_has_no_loose_mark_where_there_was_nothing_to_say
only_screen_and_microphone_are_allowed_by_the_window
a_package_that_cannot_fit_is_not_downloaded
a_picture_that_did_not_fit_is_copied_whole_the_next_time
recovered_work_stays_offered_until_its_new_note_is_written
pieces_are_joined_in_their_order_and_a_header_only_recording_is_not_published
real_multi_segment_recording_assembles_all_segments_and_reports_lost_intervals
opting_out_keeps_new_captures_in_the_working_folder_even_after_switching_back
another_window_cannot_release_an_active_recording
metadata_cannot_authorise_deleting_a_mirror
only_a_whole_file_of_the_announced_kind_is_kept_or_saved
a_piece_that_is_too_large_is_refused_and_a_dropped_take_is_gone
a_covered_part_of_a_screen_picture_is_not_in_the_saved_file
a_rename_cut_off_by_a_crash_is_put_back_at_the_next_start
a_new_sync_preview_does_not_take_over_what_an_earlier_run_finished
a_recovered_draft_stays_offered_until_its_new_note_is_written
a_receive_says_what_did_not_arrive_and_its_preview_reads_the_saved_progress
a_page_that_lies_on_its_side_is_read_without_being_asked
a_file_cut_off_before_its_list_can_be_repaired
text_taken_from_a_script_that_a_pdf_keeps_badly_comes_with_a_word_of_warning
a_ticked_box_that_text_cannot_show_is_named
columns_that_share_a_name_are_numbered_and_each_one_is_compared
amounts_with_separators_signs_and_brackets_are_read_and_the_reading_is_said
an_amount_that_could_mean_two_numbers_is_left_out_and_named
amounts_in_different_currency_signs_are_not_equal_or_added_together
amounts_written_with_a_currency_code_are_read
amounts_in_different_currency_codes_are_not_equal_or_added_together
long_numbers_in_json_keep_every_digit
modules_match_other_encoders
writes_wifi_and_contact_text_as_the_page_does
a_contact_keeps_commas_and_semicolons_in_one_value
a_contact_leaves_out_what_was_not_given
an_ean13_code_has_the_margin_a_scanner_needs
a_barcode_too_wide_to_scan_is_refused
a_cell_whose_formula_has_no_stored_result_is_named
a_heading_on_a_painted_band_keeps_its_columns
a_painted_heading_that_stands_apart_from_its_lines_is_not_left_out
painted_heading_cells_give_their_columns_to_the_rows_under_them
a_heading_set_left_over_numbers_set_right_is_one_column
words_written_from_the_right_are_read_from_the_right
what_a_page_says_its_letters_stand_for_is_what_is_read
a_copy_counts_as_verified_only_while_the_file_in_this_folder_still_matches
progress_that_does_not_name_a_folder_verifies_nothing
stopping_while_a_copy_is_read_again_claims_nothing
a_destination_that_is_gone_or_replaced_is_noticed
a_destination_that_may_not_be_written_reports_the_failure
a_full_destination_reports_the_failure_and_the_next_run_copies
a_rename_that_stops_puts_every_name_back
putting_names_back_never_writes_over_a_file_that_appeared_meanwhile
a_killed_rename_is_put_back_from_its_record
a_killed_swap_is_put_back_and_the_record_can_be_named
the_next_rename_in_the_folder_first_undoes_a_killed_one
a_rename_still_at_work_is_left_alone
a_folder_that_takes_no_record_is_left_as_it_is
a_full_disk_stops_a_rename_before_any_file_moves
a_file_that_was_cut_off_gives_back_the_pages_that_are_whole
a_photo_written_out_as_letters_can_still_be_made_smaller
flattening_keeps_a_comment_it_has_no_way_to_draw
added_hebrew_is_painted_from_its_first_letter_at_the_right
a_saved_code_reads_back_as_the_text_and_matches_the_picture_shown
refuses_what_no_code_can_hold
a_repeated_key_comes_with_the_rows_that_belong_together
every_saved_format_agrees_with_what_was_reviewed
a_table_for_one_side_leaves_the_file_for_the_other
a_document_that_cannot_be_converted_here_says_so_when_it_is_chosen
an_interrupted_or_failed_update_leaves_the_program_as_it_was
a_long_comparison_does_not_hold_up_other_clicks
review_decisions_survive_a_crash
review_decisions_are_not_written_down_when_they_may_not_be
updates_are_not_looked_for_until_asked_and_the_choice_survives_a_restart
rename_and_pack_can_choose_any_file
a_saved_transfer_list_can_be_opened_later_and_used
a_run_that_was_cut_off_does_not_make_the_finished_files_again
a_folder_given_as_the_archive_name_is_answered_plainly
a_run_stopped_while_saving_neither_repeats_a_result_nor_leaves_a_copy_behind
marks_painted_apart_from_their_words_stay_among_them
mixed_writing_made_from_markdown_reads_back_as_it_was_typed
brackets_open_toward_what_they_enclose_in_either_direction
text_of_any_writing_can_be_typed_onto_a_page_and_made_into_one
a_small_drawn_signature_is_not_taken_for_decoration
a_heading_in_two_tiers_on_painted_bands_stays_with_its_table
copies_made_before_are_found_without_any_saved_progress
files_of_one_size_and_date_get_their_own_names_back_wherever_the_rename_stops
putting_names_back_can_itself_be_stopped_and_done_again
brackets_in_right_to_left_text_stay_the_right_way_round
lines_that_stay_keep_what_their_tags_say
letters_painted_one_by_one_are_shaped_together_in_a_new_style
a_part_that_is_gone_is_never_taken_over_by_another
a_page_that_lost_a_font_is_counted_as_incomplete
comments_without_a_drawing_reach_the_sheets_they_are_printed_on
a_standard_font_with_its_own_list_of_signs_is_archived_as_it_reads
a_picture_of_a_page_becomes_a_searchable_document
"
page_tests="
capture.test.ts|keeps each control unavailable with a reason when its part is missing
capture.test.ts|asks each web view for an MP4 that it can really make, and for WebM only without one
capture.test.ts|says it is recording only once data has really arrived
capture.test.ts|writes the pieces in their order, leaves out paused time and keeps the file when stopped
capture.test.ts|records nothing and says why when the screen is refused
capture.test.ts|lets go of the screen when the microphone is refused
capture.test.ts|stops a screen that is shared after the request was cancelled
capture.test.ts|keeps what was recorded when sharing stops or a permission is taken back
capture.test.ts|says so when the system stops the recorder
capture.test.ts|stops and keeps what was written when a piece cannot be written
capture.test.ts|stops at the most one recording can hold
capture.test.ts|gives up and says nothing was recorded when the recorder gives no data
capture.test.ts|removes what was recorded when cancelled
capture.test.ts|is asked for only when it is wanted
capture.test.ts|is said to be recorded only when the choice really came with sound
capture.test.ts|is mixed with the microphone into the one track a recording holds
capture.test.ts|records nothing when the two sounds cannot be mixed
capture.test.ts|ends the recording when it stops, and keeps what there is
capture.test.ts|is chosen over the shared screen before anything is recorded
capture.test.ts|records nothing when the choice is cancelled or sharing ends during it
capture.test.ts|is drawn on a worker’s ticks, with even sides, and black where the window has shrunk
capture.test.ts|joins every source into one track, and fails when the web view will not run it
capture.test.ts|keeps one frame and stops sharing
capture.test.ts|keeps nothing when it is cancelled during the wait
capture.test.ts|is not taken before a frame arrives, and not at all if none does
capture.test.ts|reads the colour of the pixel itself
capture.test.ts|measures in picture pixels and writes times
capture.test.ts|puts the recognised words back into lines
capture.test.ts|shows no result before there is one, and no control it cannot honour
capture.test.ts|keeps what it cannot do in view, unavailable and with the reason
capture.test.ts|shows after the choice whether computer sound is being recorded
capture.test.ts|records the area that was drawn over the shared screen
capture.test.ts|saves only the area that was drawn, through the picture engine
capture.test.ts|opens only the drawn area for marking
capture.test.ts|offers a GIF of a recording through the video converter
capture.test.ts|shows recording only with data, and says saved only when a file was written
capture.test.ts|says so when the window can’t play what it recorded, and still offers to save it
capture.test.ts|removes the working copy of a saved recording when the next one starts
capture.test.ts|does not remove a recording that was handed to another tool
capture.test.ts|keeps a picture of the screen until it is saved or discarded
capture.test.ts|opens a picture and reads the colour and distance from its pixels
capture.test.ts|reads a very large picture from its reduced view, and says so
capture.test.ts|reads text with the application’s recognition and hands marking to the picture studio
capture.test.ts|does not open what is not a picture
catalogue.test.ts|keeps the plain word “sign” for certificate signing
catalogue.test.ts|matches the kind of file for other verbs too
data-review.test.ts|keeps every row in one to many and many to many groups
data-review.test.ts|does not call rows that differ matched until that pair is decided
data-review.test.ts|pairs the rows that were chosen, and undo recovers the same report
data-review.test.ts|leaves an ignored group and an ignored difference where they were
data-review.test.ts|saves exactly the rows and counts that were reviewed
data-review.test.ts|cannot save a comparison once its rules or tables have changed
data-review.test.ts|does not save when the rules change while the file name is chosen
data-review.test.ts|asks before review decisions are lost, and marks the tab unsaved until they are saved
data-review.test.ts|applies the steps to the table as it was opened, separately for each side
data-review.test.ts|compares the reviewed cells, not the file they came from
data-review.test.ts|moves the focus with the arrow keys and passes over closed steps
devtools.test.ts|keeps every number and string when formatting and minifying
devtools.test.ts|keeps a name that is written twice, in order, and says so
devtools.test.ts|does not call two different numbers equal
devtools.test.ts|still reports text that is not JSON
devtools.test.ts|shows token claims with their digits unchanged
devtools.test.ts|takes the fields of every record
devtools.test.ts|widens a type to fit every record
devtools.test.ts|quotes names and values in SQL
devtools.test.ts|writes nested values as JSON
devtools.test.ts|gives fields that are not identifiers a valid name
devtools.test.ts|refuses what it would otherwise leave out
devtools.test.ts|finds matches apart from the page
devtools.test.ts|stops a pattern that takes too long
devtools.test.ts|searches past the first 64,000 characters
devtools.test.ts|says when only the start of the text was searched
devtools.test.ts|reads milliseconds as milliseconds and says so
devtools.test.ts|reads seconds as seconds and says so
devtools.test.ts|lets the unit be chosen
devtools.test.ts|refuses a number that is neither
devtools.test.ts|refuses cron fields that are out of range
devtools.test.ts|carries only what was typed
devtools.test.ts|keeps commas and semicolons inside one value of a contact
devtools.test.ts|asks before typed text is lost, and not for an empty page
devtools.test.ts|clears Wi-Fi and contact values too
devtools.test.ts|clears the time, the schedule and the log filter
devtools.test.ts|names only what has a control
devtools.test.ts|is written as the engine writes it
devtools.test.ts|draws what each form holds
devtools.test.ts|saves the code that is shown, as SVG or PNG
devtools.test.ts|draws nothing for a wrong check digit
devtools.test.ts|is the same text
file-list.test.ts|marks a file that was not added as a problem, not as done
files-view.test.ts|forgets a sync preview when a folder or any choice changes
files-view.test.ts|drops a preview that arrives after a choice was changed
files-view.test.ts|shows what a transfer did not copy
files-view.test.ts|holds back an update restart while a sync runs
lib.test.ts|never leaves a bare number or size without saying what it counts
lib.test.ts|names what a repair and an unfinished conversion left out
signature-pad.test.ts|fills typed letters instead of leaving stripes between the rows
updates.test.ts|keeps a cancelled download cancelled until the person retries or a newer version appears
updates.test.ts|does not repeat a failed download when another preference is saved
updates.test.ts|lets an update install over pages with nothing to lose, but not over ones that may hold work
updates.test.ts|says so when there is no room for the update, and keeps the download
backdrop.test.ts|never styles the page itself
backdrop.test.ts|holds still unless more movement was asked for
capture.test.ts|asks before Cancel throws away what was recorded
closing.test.ts|lets go of its pictures
closing.test.ts|leaves no cached picture tied to the page it was on
data-review.test.ts|compares the rows that are shown, and offers to reload a file that has changed since
data-review.test.ts|joins two files that were each read with their own delimiter
files-view.test.ts|lists every deletion and conflict of a long sync plan before it can be applied
files-view.test.ts|lets the whole of a long folder comparison be read
files-view.test.ts|opens a saved transfer list and copies from it
files-view.test.ts|tells the person about a rename that was put back at the start, until they dismiss it
files-view.test.ts|lets rename and pack choose any kind of file
files-view.test.ts|counts the deletions that still wait for a yes
review-recovery.test.ts|are written down while they are unsaved, and taken away once saved
review-recovery.test.ts|are taken away when the studio is closed
review-recovery.test.ts|come back on the same comparison, and the old notes go after the new ones are written
review-recovery.test.ts|are not applied to a comparison that comes out differently
window.test.ts|leads with the tool an everyday phrase means
window.test.ts|keeps a drawn signature apart from signing with a certificate
window.test.ts|finds the places that are not tools
window.test.ts|shows the same answers on All tools and in the search box
window.test.ts|opens the row that was chosen, not the one the words name
window.test.ts|gives a typed request the document that is offered by name
window.test.ts|reads a file once when it is asked for twice
window.test.ts|is asked for once however often the button is pressed
window.test.ts|asks before a tab or the window with running work is closed
window.test.ts|asks before fields laid out on a form are dropped
window.test.ts|is said, not left out of a saved copy
window.test.ts|lets the copy be saved once the box is cleared
window.test.ts|are not dropped with the tab without asking
window.test.ts|says which files to look at and stays on screen
window.test.ts|says when an earlier one was undone
"
found=$(find crates apps/desktop/src-tauri/src -name '*.rs' -exec awk '
  /^[ \t]*#\[/ { if ($0 ~ /#\[(tokio::)?test/) test = 1; if ($0 ~ /#\[ignore/) off = 1; next }
  /^[ \t]*\/\// { next }
  { if (test && !off && match($0, /fn [a-z0-9_]+/)) print substr($0, RSTART + 3, RLENGTH - 3); test = off = 0 }
' {} +)
missing=0
for t in $rust_tests; do
  printf '%s\n' "$found" | grep -qx "$t" || { echo "expected test is missing: $t" >&2; missing=1; }
done
[ "$missing" = 0 ]

page_names() (
  cd apps/desktop
  # The list leaves out tests that are skipped, so those count as missing too.
  pnpm exec vitest list >"${TMPDIR:-/tmp}/page-tests.$$"
  printf '%s\n' "$page_tests" | awk -F'|' '
    FILENAME != "-" { listed[++n] = $0; next }
    NF == 2 {
      head = "tests/" $1 " > "; tail = " > " $2; found = 0
      for (i = 1; i <= n; i++)
        if (index(listed[i], head) == 1 && substr(listed[i], length(listed[i]) - length(tail) + 1) == tail) found = 1
      if (!found) { print "expected test is missing: " $1 ": " $2; bad = 1 }
    }
    END { exit bad }
' "${TMPDIR:-/tmp}/page-tests.$$" - >&2 || { rm -f "${TMPDIR:-/tmp}/page-tests.$$"; exit 1; }
  rm -f "${TMPDIR:-/tmp}/page-tests.$$"
)

# `--names` only looks whether the tests are still there, without running them.
if [ "$1" = --names ]; then
  page_names
  exit
fi

cargo all
cargo test-all "$@"
page_names
cd apps/desktop
pnpm test
