# Coverage

See [release readiness](level5-progress.md) for the current working tree, individual checks and outstanding platform tests.

Every requirement of the brief, checked on 22 December 2026 against the tests in this repository.

- **Done:** works and has automatic tests on Linux.
- **Partial:** useful and tested, with the named gap.
- **Not built:** missing, with the reason.
- **Blocked:** needs something that isn't available here, which is named.
- **Untested:** built, but not tried on that system.

The totals are written by `node scripts/coverage.mjs`, and CI compares them with the rows.

**Only installing, opening and a few conversions are checked on macOS and Windows**, so no entry meets the brief's final acceptance yet. All operations are defined in `crates/core/src/ops.rs` and run by `crates/worker/src/pipeline.rs`. The engine for each area is listed in [architecture.md](architecture.md).

## The original 85 entries

<!-- totals -->
85 entries: 69 done, 16 partial.

| No. | Entry | Requirement | Status | What works, and what is missing | Evidence |
| --- | --- | --- | --- | --- | --- |
| 01 | Merge PDF | P02 | Done | Files and pictures in any order, bookmarks per file | merge_keeps_forms_bookmarks_and_text |
| 02 | Split PDF | P05 | Done | Ranges, every N, bookmarks, size, blank pages, text change, spreads | split_rules |
| 03 | Remove pages | P04 | Done | – | page_operations_keep_geometry_links_and_counts |
| 04 | Extract pages | P04 | Done | – | page_operations…, removed_pages_leave_no_pictures_behind |
| 05 | Organise PDF | P04 | Done | Drag, keyboard, rotate, duplicate, insert | UI flow document |
| 06 | Scan to PDF | C01 | Partial | Phone photos and scanner files: straighten, clean, recognise. Scanners on Linux, tried with a simulated one, with cards, receipts, photos, books and piles. None on Windows | finds_and_straightens_a_sheet, simulated_scanners_deliver_pages_and_can_be_stopped, cards_are_cut_out_and_printed_in_their_real_size_on_one_page, UI flows scan, device, profiles, jam |
| 07 | Compress PDF | §8 | Done | Lossless, quality presets, target size, a list of what is large and why, unused letters, difficult pictures | compression_and_grey, crates/pdf/tests/hard.rs, UI flow squeeze |
| 08 | Repair PDF | P10 | Done | Surviving objects first, then the second engine | damaged_and_hostile_files |
| 09 | OCR PDF | C01 | Done | Invisible text in place, in every installed language | scanned_page_becomes_searchable_in_place, a_full_scan_with_a_typed_footer_gives_every_word_exactly_once, shaded_small_and_turned_print_on_one_page_is_read |
| 10 | JPG to PDF | C02 | Done | – | UI flow scan |
| 11 | Word to PDF | C02 | Partial | Built in, with charts and SmartArt; equations and some drawings are named as left out | office_round_trip_and_reconstruction, bars_of_a_chart_in_a_text_are_as_high_as_their_numbers |
| 12 | PowerPoint to PDF | C02 | Partial | Built in, with charts; some effects are named as left out, with their slide | office_round_trip…, what_a_chart_loses_is_named_with_its_place |
| 13 | Excel to PDF | C02 | Partial | Built in, with charts and chart sheets. Sheets, cells, width, repeated rows, direction | print_settings_of_a_workbook_are_followed, a_chart_without_stored_numbers_takes_them_from_the_cells |
| 14 | HTML to PDF | C02 | Partial | Saved pages only; no web address | html_is_defused |
| 15 | PDF to JPG | C02 | Done | – | every_pdf_tool_runs |
| 16 | PDF to Word | C02 | Partial | Lists, tables, links, or every line where it was printed. Spacing differs | word_files_hold_real_lists_merged_cells_and_links |
| 17 | PDF to PowerPoint | C02 | Partial | Text, shapes and pictures apart. Opened in LibreOffice only | slides_keep_pictures_shapes_and_text_apart |
| 18 | PDF to Excel | C02 | Done | Tables found or marked by hand, columns and rows moved, parts joined or separated, cells to check named | a_statement_with_the_date_once_a_day_becomes_one_table, tables_join_over_pages_and_doubtful_totals_are_named, a_marked_area_is_read_with_its_own_column_lines, UI flow tables |
| 19 | PDF to PDF/A | C02 | Done | PDF/A-2b, checked built in, and by veraPDF in development | archive_copies_are_complete, sign_check_and_archive |
| 20 | Rotate PDF | P04 | Done | – | page_operations… |
| 21 | Page numbers | P08 | Done | Arabic, Roman, Bates, start value | imposition_and_stamps |
| 22 | Watermark PDF | P08 | Done | Text and pictures | imposition_and_stamps, picture_watermarks_are_stored_once |
| 23 | Crop PDF | P06 | Done | By margins or automatically | unusual_boxes_and_user_unit |
| 24 | Edit PDF | E01–E03 | Partial | See A1 below and the limits page | edit_changes_one_page_of_a_shared_object |
| 25 | PDF forms | S01 | Done | Fill, build every field type, sums and checks, tab order, export, bulk fill from Excel | every_kind_of_field_shows_in_two_readers_before_and_after_flattening, a_workbook_fills_one_form_per_row_and_problems_are_named, UI flows forms, build |
| 26 | Unlock PDF | S03 | Done | Only with the password | protection_round_trip |
| 27 | Protect PDF | S03 | Done | AES-256 | protection_round_trip |
| 28 | Sign PDF | S02 | Partial | Drawn, imported and certificate signatures; allowed changes, trust and time stamps from files. No system keychain | certification_tells_allowed_changes_from_others, trust_needs_a_chosen_certificate_and_evidence_in_the_file, UI flow trust |
| 29 | Redact PDF | S04 | Done | Picture-based and verified | redaction_removes_every_copy, field_values_are_drawn… |
| 30 | Compare PDF | P11 | Done | Side by side, overlay, tolerance, ignored areas, reports | small_shifts_are_no_difference…, the_comparison_report_keeps_letters, UI flow comparing |
| 31 | AI summary | C03 | Partial | Key sentences for the whole document or every part, and passages for a question, all quoted with pages; nothing is written by a model | key_sentences_are_quotes_with_pages, UI flow models |
| 32 | Translate PDF | C03 | Partial | 111 directions with models you add. Text, Markdown, or both languages side by side; the page layout is not rebuilt | nothing_is_dropped_from_a_document, UI flow models |
| 33 | PDF to Markdown | C02 | Done | Headings, lists and tables where recoverable | office_round_trip… |
| 34 | PDF viewer | P01 | Done | Tiles, search, facing pages, full screen, bookmarks, zoom to area, jump | UI flows document, scan, assembling |
| 35 | Edit original text | E02 | Partial | Paragraphs, columns and scanned text. The last paragraph of a page can go on the next one, not further | rewriting_keeps_fonts…, a_longer_paragraph…, looks_change…, crates/pdf/tests/onward.rs, UI flows edit and onward |
| 36 | Replace image in PDF | E03 | Done | And move, resize, turn, stack, copy, delete | a_deleted_picture…, things_move_resize_stack_and_copy |
| 37 | Find and replace | E02 | Done | Case, whole word, pages, counts of skipped matches | find_and_replace_counts, replacing_reaches_across_lines |
| 38 | Highlight | E04 | Done | Highlight, underline, squiggle, strike | review_marks |
| 39 | Comments | E04 | Done | Replies, decisions, filters, exchange | review_marks, replies_and_decisions_follow_their_comment, UI flow reviewing |
| 40 | Blank PDF | P02 | Done | Plain or squared | every_pdf_tool_runs |
| 41 | Duplicate pages | P04 | Done | – | page_operations… |
| 42 | Resize pages | P06 | Done | – | resizing_keeps_cropped_content_out_of_sight |
| 43 | Flatten PDF | E04 | Done | – | forms_round_trip |
| 44 | Remove PDF metadata | S04 | Done | With scripts, attachments and hidden data | sanitising_reaches_nested_actions… |
| 45 | PDF to PNG | C02 | Done | – | every_pdf_tool_runs |
| 46 | PNG to PDF | C02 | Done | – | UI flow scan |
| 47 | PDF to text | C02 | Done | – | every_pdf_tool_runs |
| 48 | PDF to HTML | C02 | Partial | Readable page, not a copy of the layout | every_pdf_tool_runs |
| 49 | PDF to WebP | C02 | Done | – | every_pdf_tool_runs |
| 50 | PDF to a target size | §8 | Done | Strict limit, or the smallest result tested with ways to go on | compression_and_grey, crates/pdf/tests/hard.rs, UI flow squeeze |
| 51 | Image viewer | I01 | Done | Zoom, pan, facts, pixel grid, colour picker | UI flows images, studio |
| 52 | Lossless compression | §8 | Done | Decoded pixels compared | lossless_keeps_every_pixel |
| 53 | Smart compression | §8 | Done | – | already_small_file_is_returned_unchanged |
| 54 | Image to a target size | §8 | Done | – | byte_limits_are_strict |
| 55 | Resize image | I02 | Done | px, %, mm, cm, in | specification_geometry |
| 56 | Bulk resize | §9 | Done | – | batch_isolates_failures_and_retries |
| 57 | Bulk compress | §9 | Done | – | batch_isolates_failures_and_retries |
| 58 | Upscale image | I03 | Done | 2 or 4 times with a model you add, or a high-quality filter | UI flow models, specification_geometry |
| 59 | Enhance image | I03 | Done | Light, colour, curves, sharpness, noise, and cleaning with a model you add | a_curve_maps_tones_smoothly_and_channels_apart |
| 60 | Crop image | I02 | Done | – | edits_overlay_and_obscure |
| 61 | Rotate image | I03 | Done | Quarter turns and free angle | all_orientations_become_upright |
| 62 | Flip image | I03 | Done | – | all_orientations_become_upright |
| 63 | Watermark image | I03 | Done | Text or a picture | edits_overlay_and_obscure, UI flow studio |
| 64 | Text and shapes | I03 | Done | – | shapes_scale_with_the_picture |
| 65 | Remove background | I03 | Done | Brush to add and remove parts, edge settings, soft edges without the old background, green or blue walls | hair_brings_no_bright_rim_along, a_green_wall_goes_with_its_light_and_hair_stays, UI flow wall, the_brush_brings_parts_back_and_takes_parts_away, the_edge_of_a_cut_out_follows_the_picture_and_the_settings |
| 66 | Replace background | I03 | Done | Colour, gradient, blur or another picture | another_picture_goes_over_or_behind, a_blurred_background_holds_nothing_of_the_subject, a_gradient_runs_the_chosen_way_and_sixteen_bits_stay |
| 67 | Blur or pixelate | I03 | Done | And solid cover. Areas are drawn by hand | edits_overlay_and_obscure |
| 68 | Remove photo details | I03 | Done | – | lossless_jpeg_removes_gps_but_keeps_rotation |
| 69 | Adjust colour | I03 | Done | – | edits_overlay_and_obscure |
| 70 | ID photo size | I02 | Done | With format, size limit and photo details in one choice | id_photo_flow, id_photo_print_size, UI flow upload |
| 71 | JPG ↔ PNG | I01 | Done | – | alpha_depth_and_density |
| 72 | WebP | I01 | Done | – | animation_is_kept_or_reported |
| 73 | HEIC | I01 | Partial | Read with the codec of macOS or Windows, and libheif on Linux. Not tried in the installers or with files of a real phone | heic_pictures_open_when_this_computer_can, a_phone_photo_becomes_an_upload_without_its_place |
| 74 | SVG to picture | I01 | Done | – | hostile_inputs_fail_cleanly |
| 75 | AVIF | I01 | Done | Reading and writing everywhere, without a system codec. Animations are read, not written | an_animated_avif_opens_with_every_frame_time_and_soft_edge, hdr_stays_hdr_where_the_format_can_hold_it, avif_pictures_of_every_layout_look_as_drawn, avif_tiles_turns_and_transparency_are_put_together |
| 76 | Drag and drop | §2 | Partial | Built; tested only through the test bridge | – |
| 77 | Several files | §9 | Done | – | batch_isolates_failures_and_retries |
| 78 | Download as ZIP | §9 | Done | – | several_results_in_one_archive |
| 79 | Quality comparison | §8 | Done | Divider, side by side, difference, and measured numbers | time_and_transparent_edges_are_judged_apart_from_colours, UI flows images and upload |
| 80 | Size comparison | §8 | Done | – | UI flow batch |
| 81 | Recipes | §9 | Done | – | rejects_unsafe, specification_example |
| 82 | Undo and redo | §2 | Done | – | document_sessions |
| 83 | Paste | §2 | Partial | Built; the system clipboard was not exercised by a person | settings_recipes_folders_and_paste |
| 84 | Automatic clean-up | §11 | Done | – | private_copies_are_released |
| 85 | Local processing | §11 | Done | Workers have no network on Linux; Windows is not enforced | network_is_denied_but_files_work |

## Advanced requirements

The second brief, by lane. "Linux" is what the named tests show here. Windows and macOS stay **Untested** until somebody tries the packaged application there.

<!-- totals -->
75 entries: 41 done, 33 partial, 1 not built.

| ID | Requirement | Linux | Windows and macOS | Evidence | Still missing |
| --- | --- | --- | --- | --- | --- |
| UI1 | Sidebar credit that opens one fixed page | Done | Untested | only_a_direct_request_opens_the_website, UI flow credit | – |
| A1.1 | Layout is preserved unless Flexible is chosen, the same in typing, replacing, batches and the command line | Done | Untested | everyday_corrections_keep_everything_around_them, UI flow edit | – |
| A1.2 | Own font first, then the exact font, then a similar one after a question | Done | Untested | missing_characters_are_never_dropped, one_letter_changes_and_nothing_else_does | – |
| A1.3 | Opening and closing a paragraph changes nothing | Done | Untested | an_unchanged_paragraph_changes_no_byte, ten_rounds_there_and_back_keep_the_page | – |
| A1.4 | Caret, selection and typing drawn by the page engine | Done | Untested | the_caret_stands_between_the_letters, typing.test.ts, UI flow edit | Input methods were only simulated |
| A1.5 | Right-to-left, joined and Indic text | Partial | Untested | text_that_reads_from_the_right_is_edited_in_place | Vertical text can't be edited |
| A1.6 | Wrap, widen, tighten, shrink, split words, move what follows | Done | Untested | long_words_are_split_on_request, a_longer_paragraph_moves_what_follows | – |
| A1.7 | Several columns edited as one text | Partial | Untested | linked_columns_share_their_text, UI flow columns | Text doesn't continue on the next page |
| A1.8 | Find and replace with each match shown, reasons for skipped ones, exact totals | Done | Untested | replacing_tells_what_happens_to_every_match, UI flow edit | – |
| A1.9 | A change on one page leaves shared content elsewhere alone | Done | Untested | a_page_that_shares_its_content_is_changed_alone, groups_used_twice_change_once | – |
| A1.10 | Align, distribute, snap, guides, group, lock, stack, exact position | Partial | Untested | objects.test.ts, UI flow objects | Groups, locks and guides last while the document is open |
| A1.11 | Crop and mask pictures, choose gradients | Done | Untested | pictures_are_cropped_moved_and_shown_whole_again, a_gradient_can_be_chosen_and_moved | – |
| A1.12 | Scanned text and letters drawn as shapes become real text, taken out of the picture itself | Done | Untested | a_scanned_paragraph_becomes_text_that_can_be_edited, letters_drawn_as_shapes_can_be_rebuilt_and_photographs_are_refused, UI flow rebuild | Text that is turned, or lies over a photograph, is refused with a reason |
| A1.13 | Unsaved changes return after a crash; the original can be compared | Done | Untested | unsaved_changes_survive_a_crash, UI flow recovery | Protected documents are not kept, on purpose |
| B1 | Scans below typed text are read; words count only when a reader finds them | Done | Untested | a_typed_page_number_does_not_hide_the_scan_below_it, words_of_any_script_count_as_added_only_when_a_reader_finds_them | – |
| B2 | One catalogue of languages, added from files, checked, tried and removable; engine and English in the installers | Done | Untested | models_are_tried_before_they_are_kept_and_can_be_removed, UI flow languages, scripts/tesseract.mjs, every recognition test run with the bundled engine | – |
| B3 | Review of uncertain words, languages per page, seven output formats | Partial | Untested | corrected_words_replace_what_the_engine_read, UI flow review, review.test.ts | Word lists, curved pages |
| B4 | Every language model tried | Partial | Untested | [recognition.md](recognition.md): 162 load, 160 read a generated paragraph | No text reviewed by a speaker; Persian, Arabic, Thai and small Korean are weak |
| C1.1 | “Under” and “at most” in bytes, with GB and GiB; a chosen quality or resolution is never undercut | Done | Untested | the_limit_is_exact_to_the_byte, a_limit_never_goes_below_the_accepted_quality | – |
| C1.2 | Search between the fixed steps, by the real size of the finished file | Done | Untested | a_limit_between_two_steps_is_used_up, only_pictures_with_spare_resolution_are_reduced | – |
| C1.3 | Small figures, logos and codes stay readable; every page is compared afterwards | Done | Untested | small_figures_of_a_scan_stay_readable, logos_and_codes_are_never_blurred, a_changed_word_on_any_page_is_noticed | – |
| D1.1 | HEIC and AVIF | Partial | Untested | heic_pictures_open_when_this_computer_can, damaged_containers_are_refused_without_a_crash | HEIC with the codecs of macOS and Windows was only compiled |
| D1.2 | Animation timing, TIFF pages, icons, Photoshop pictures | Done | Untested | animations_keep_their_timing_and_number_of_plays, any_page_of_a_tiff_can_be_chosen, photoshop_files_show_their_finished_picture | Camera RAW is refused, because its decoders have an unsuitable licence |
| D1.3 | Curves, colour picker, pixel grid, background brush, picture marks, face guides, saved sizes with format and limit | Partial | Untested | UI flows studio and upload | Saved sizes in batches, contact sheet as a picture |
| D1.4 | Exact fitting: 4032 × 3024 in 600 × 600 becomes 600 × 450, with borders of 75 | Done | Untested | a_phone_photo_fits_a_square_with_exact_borders | – |
| D1.5 | Names from the capture date, with a preview of collisions | Done | Untested | photos_are_named_by_when_they_were_taken | – |
| E1.1 | Sheets, ranges, headings, notes, hidden slides and missing fonts of Office files | Done | Untested | print_settings_of_a_workbook_are_followed, notes_and_hidden_slides_are_printed_on_request | – |
| E1.2 | PDF to Word, as flowing text or as printed | Partial | Untested | word_files_hold_real_lists_merged_cells_and_links | Not opened in Microsoft Word. Text as printed doesn't reflow |
| E1.3 | PDF to PowerPoint with text, shapes and pictures apart | Partial | Untested | slides_keep_pictures_shapes_and_text_apart | Not opened in Microsoft PowerPoint |
| E1.4 | Tables: areas, columns, joins over pages, values, doubtful cells and totals | Partial | Untested | tables_join_over_pages_and_doubtful_totals_are_named, dates_become_days, a_statement_over_new_year_reaches_excel_with_every_entry_and_balance, a_changed_statement_stays_a_statement, UI flow tables | – |
| E1.5 | Web pages and Markdown with structure; saved pages with chosen files | Done | Untested | web_pages_and_markdown_keep_structure_and_escape_text, only_chosen_files_go_into_a_saved_page, UI flow webpage | Addresses are not fetched, on purpose |
| E1.6 | Scanning from a device | Partial | Not built | simulated_scanners_deliver_pages_and_can_be_stopped, a_jam_or_a_pulled_cable_says_so_and_the_scanner_works_again, pages_before_a_jam_are_kept_and_no_early_end_is_silent, UI flows device, profiles, jam | No real scanner was tried; Windows has no scanning |
| E1.7 | Scans put in order: upright, level, without dark edges and punch holes, with the scan kept | Done | Untested | a_page_scanned_askew_becomes_level, a_row_of_punch_holes_disappears, dark_edges_turn_to_paper_and_dark_content_stays, separate_photos_are_found_where_they_lie | Tried on generated pages only. Holes that look white are not found |
| E1.8 | Markdown to PDF with chosen pictures, saved settings and the command line | Partial | Untested | every_file_is_written_back_byte_for_byte, a_mixed_document_becomes_pages_with_its_picture_and_marked_source, formulas_code_and_sources_are_set_and_mistakes_are_placed, every_part_of_a_document_has_its_role, a_divided_table_is_read_as_the_one_it_is, writing_from_the_right_is_read_as_it_was_written, UI flows markdown and batch | The reading structure was read back by two programs, not judged with a screen reader |
| E1.8f | Page settings of Markdown: five templates, paper, margins, turned sections, cover, contents, header, footer, code colours, a safe part of CSS, own sets | Partial | Untested | a_report_has_a_cover_numbered_contents_and_running_lines, every_template_gives_pages_with_all_words, a_part_can_lie_on_its_side_between_upright_pages, a_style_file_changes_the_look_and_what_it_must_not_do_is_named, a_place_over_the_margin_is_named_with_its_page_and_its_line, UI flow papers | One place over the margin is named for each line, up to 12 |
| E1.8g | Pages of Markdown: headings stay with their text, repeated table headings, wide tables turned, divided or made smaller, long code and rows go on | Partial | Untested | a_heading_stays_with_its_text_and_no_page_is_left_empty, a_wide_table_turns_its_page_and_takes_its_heading_along, a_very_wide_table_is_divided_and_repeats_its_first_column, a_long_table_repeats_its_heading_and_a_tall_row_goes_on, long_code_keeps_its_indentation_and_every_sign, nothing_taller_than_a_page_loses_its_words, notes_stand_at_the_foot_of_the_page_that_mentions_them_wherever_that_is, long_notes_go_on_over_pages_without_losing_words_or_covering_text, notes_can_follow_the_text_and_none_is_lost_inside_another | Not opened in other layout programs for comparison |
| E1.8h | Markdown as Word document, web page, bundle, pictures of pages and SVG drawings, with losses named first | Partial | Untested | a_document_for_word_processors_keeps_headings_lists_tables_and_notes, a_web_page_holds_everything_and_loads_nothing, a_document_leaves_with_the_files_it_uses, markdown_files_become_other_documents_and_the_losses_are_said_first, a_selection_becomes_a_picture_and_an_old_one_is_not_saved, UI flow papers | Not opened in Microsoft Word. A selection is taken from the source, not from the preview |
| E1.8i | The pages that are shown are the file that is saved and printed; nothing out of date is saved | Done | Untested | what_was_shown_is_saved_and_nothing_that_is_out_of_date, UI flow papers | – |
| E1.8a | Flowcharts, decision trees, organisation charts, networks, mind maps, sequences, classes, states, entities, architecture, journeys, Gantt, timelines, Git graphs, pie, XY, quadrants and Sankey in the Mermaid grammar | Partial | Untested | flowcharts_are_drawn_with_every_shape_group_and_style, messages_stand_between_their_participants, classes_entities_and_states_are_drawn, trees_plans_and_times_are_drawn, short_charts_are_drawn | Some parts of the grammar are left out and named, see docs/diagrams.md |
| E1.8b | Graphs in DOT, and use cases, activity, components, deployment, sequence, classes and states in PlantUML | Partial | Untested | graphs_are_drawn_in_ranks, plantuml_diagrams_are_drawn | Parts of both languages; other layouts, lanes and included files are not supported |
| E1.8c | Charts from data in a part of Vega-Lite, with chosen CSV and JSON files, exact numbers and named gaps | Partial | Untested | charts_show_their_data, charts_keep_every_digit_and_name_what_is_missing, mistakes_in_charts_are_placed | No facets, expressions or full Vega |
| E1.8d | Maps from GeoJSON, TopoJSON and rows: shading, markers, names, legend, three projections, attribution | Partial | Untested | maps_show_shapes_and_rows, a_lake_stays_open_on_a_map, wrong_maps_say_where | No outline is bundled; no globe or polar projection |
| E1.8e | One drawing as SVG, PNG or PDF, drawn again only when it changed, an old one marked and never exported; templates | Done | Untested | drawings_use_only_allowed_files_and_a_wrong_one_is_never_written, UI flow drawings, a_drawing_is_made_once_and_an_old_one_is_marked_and_never_exported, every_template_draws_without_a_warning, large_sources_end_in_time | – |
| E1.9 | Markdown Studio: four views, tabs, outline, folding, scrolling both ways, look settings | Partial | Untested | a_part_reads_the_same_as_the_whole, UI flows write, papers | Tabs can't be shown side by side |
| E1.10 | Markdown Studio: opening, saving, recovery, outside changes, pictures from allowed places | Partial | Untested | a_change_that_nobody_compared_is_not_given_up, a_worker_that_ended_gets_the_document_again_as_it_was, pictures_are_shown_only_from_allowed_places, UI flows write, outside | Renaming, attaching other files than pictures, opening .md files by default |
| E1.11 | Markdown tables and lists: commands, pasted values, repair, moving with children | Done | Untested | UI flow grids, `apps/desktop/tests/markdown.test.ts` | – |
| E1.12 | Markdown writing: find and replace with patterns, several cursors, blocks, links, checks, templates | Partial | Untested | UI flows studio, papers | Own snippets |
| F1.1 | Every kind of field, suggested places, tab order, sums and checks; scripts never run | Partial | Untested | every_kind_of_field_shows_in_two_readers_before_and_after_flattening, sums_and_checks_work_as_data_and_scripts_never_run, places_to_fill_in_are_suggested_with_names, UI flow build | Existing radio groups can't be changed. Not opened in Acrobat |
| F1.2 | Filling from Excel, CSV and others with columns, doubles and gaps named | Done | Untested | a_workbook_fills_one_form_per_row_and_problems_are_named, UI flow forms | – |
| F1.3 | Allowed changes, trust, revocation lists and time stamps from files | Partial | Untested | certification_tells_allowed_changes_from_others, a_time_stamp_is_checked_on_its_own, UI flow trust | OCSP answers, system key stores |
| F1.4 | Clean before sharing, with a list of what stays | Done | Untested | cleaning_removes_what_was_chosen_and_names_the_rest, UI flow share | – |
| F1.5 | Redaction with patterns, repeated areas, whole pages and a searchable copy | Done | Untested | redaction_leaves_no_secret_in_any_place, words_over_a_removed_place_withhold_the_file, a_searchable_redacted_copy_holds_only_what_can_still_be_read | Pages become pictures, on purpose |
| G1.1 | Zoom to an area, jump to a page or label, fonts of a document | Done | Untested | fonts_are_listed_with_their_pages, UI flow assembling | – |
| G1.2 | Nested bookmarks, linked contents, named places, layers | Done | Untested | places_labels_and_bookmarks_survive_page_changes, contents_pages_link_to_their_targets, layers_open_as_chosen | – |
| G1.3 | Links, comments and bookmarks follow page changes | Done | Untested | page_changes_move_places_and_links | – |
| G1.4 | Split preview and near-blank pages that can be kept | Done | Untested | near_blank_pages_can_be_kept_out_of_a_split, UI flow assembling | – |
| G1.5 | Print boxes, margins for binding, flipping, scaling | Done | Untested | page_boxes_are_set_and_forgotten | – |
| G1.6 | Picture watermarks, numbers that continue across files | Done | Untested | picture_watermarks_are_stored_once, pages_comments_and_printing_through_the_whole_application | – |
| G1.7 | Printing that keeps letters, with layouts and preview | Partial | Untested | printing_keeps_letters_and_lays_out_sheets, a_printer_tells_its_paper_trays_margins_and_state, only_choices_of_the_printer_are_sent, UI flow printing | Tried with a stand-in for the printing system, not a real printer. Windows prints pictures |
| G1.8 | Replies, decisions, filters and exchange of comments | Done | Untested | replies_and_decisions_follow_their_comment, comments_travel_to_another_copy_once, UI flow reviewing | – |
| G1.9 | Comparing with alignment, tolerance and reports | Done | Untested | pages_without_words_are_matched_by_their_look, small_shifts_are_no_difference_but_numbers_and_dates_are, UI flow comparing | – |
| G1.10 | Reading structure and its correction | Partial | Untested | a_reading_structure_is_made_and_corrected | Not judged with a screen reader |
| G1.11 | Dragging pages between tabs, ink and overprint view, fast web view | Not built | Not built | – | Copying pages through Merge works |
| H1 | Prepare for upload | Partial | Untested | a_phone_photo_becomes_a_picture_that_meets_every_requirement, phone_scans_become_a_searchable_document_below_a_size, many_photos_keep_their_capture_date_and_only_failures_run_again, UI flow prepare | Correcting page corners by hand |
| H2 | Inspector, typed requests, preview, exceptions, ZIP, collisions | Partial | Untested | UI flows ask, foresee and collide, commands.test.ts | Folder rules don't check requirements |
| J1 | Queue: speed and time, order, pause, cancel, controls without the window | Partial | Untested | crates/broker/tests/queue.rs, UI flow jobs | Holding a running file on Windows; the symbol beside the clock on macOS and Windows |
| J2 | Folder for temporary files, space checks, recovery and safe copies | Partial | Untested | crates/export/tests/transfer.rs, crates/jobs/tests/transfer.rs, crates/broker/tests/queue.rs, UI flow transfer | Real USB sticks, SD cards and their file systems |
| J3 | Automatic, Quiet, Balanced and Fast; long lists; idle engines close | Partial | Untested | profile.rs, a_long_queue_answers_quickly_and_loses_nothing, fifty_heavy_tasks_never_run_more_than_the_profile_allows | Battery on a Mac |
| K1.1 | One list of optional models: added from files, known by digest, tried, checked and removable | Done | Untested | crates/convert/tests/components.rs, UI flow models | – |
| K1.2 | Translation with doubtful sentences named by page | Partial | Untested | nothing_is_dropped_from_a_document, numbers_are_compared_as_each_language_writes_them, references_must_survive | Not judged by readers of both languages; Office files and scans need a step before |
| K1.3 | Enlarging and cleaning pictures, with a note that detail is made up | Done | Untested | UI flow models, restore.rs | About 2 minutes of processor time per million pixels |
| K1.4 | Questions and overviews | Partial | Untested | UI flow models | Quotes only; no model writes answers |
| I1.1 | Large tasks wait for memory | Done | Untested | heavy_tasks_count_for_more | – |
| I1.2 | No network for what opens documents | Done | Partial | network_is_denied_but_files_work; notices.mjs refuses networking libraries | Block by Windows itself |
| I1.3 | Full disk, collisions, very large archives | Done | Untested | a_full_disk_is_named_and_leaves_nothing_behind, simultaneous_saves_never_overwrite, an_archive_holds_more_files_than_the_old_format_allows, an_archive_holds_files_above_four_gigabytes | – |

## Detailed requirements

| ID | Requirement | Status | Still missing |
| --- | --- | --- | --- |
| P01 | Read and navigate | Done | – |
| P02 | Create and combine | Done | – |
| P03 | Interleave | Done | – |
| P04 | Manage pages | Partial | Dragging between tabs |
| P05 | Split | Done | – |
| P06 | Geometry | Done | – |
| P07 | Print and impose | Partial | A real printer; letters stay letters only where the system has CUPS |
| P08 | Stamp | Done | – |
| P09 | Navigation and review | Done | – |
| P10 | Inspect and repair | Partial | Fast web view |
| P11 | Compare | Done | – |
| P12 | Metadata and accessibility | Partial | Correcting tags and alternatives, issue list export |
| P13 | Preflight | Partial | Inks and overprint |
| E01 | Inspect before editing | Done | – |
| E02 | Change original text | Partial | Flow over more than two pages |
| E03 | Objects and new content | Partial | Groups that outlast closing the document |
| E04 | Review | Done | – |
| S01 | Forms | Partial | Changing existing radio groups, XFA |
| S02 | Sign and verify | Partial | System keychains, OCSP |
| S03 | Protect and unlock | Done | – |
| S04 | Redaction and sanitising | Partial | Mode that keeps text as text |
| C01 | Capture and OCR | Partial | Real scanners, scanning on Windows, curved pages |
| C02 | Conversion matrix | Partial | See entries 10–19 and 45–49 |
| C03 | Local intelligence | Partial | Written answers and summaries |
| I01 | Open and convert | Partial | RAW |
| I02 | Exact image size | Done | – |
| I03 | Edit and enhance | Done | – |

## Acceptance tests

| Test | Status on Linux | Evidence and gaps |
| --- | --- | --- |
| T01 Offline installation | Partial | Every installer was installed and tried on a fresh build server, which also has developer tools. Not tried on an ordinary offline computer |
| T02 File integrity | Partial | Changed input, collisions, partial files, lost worker. Not tested: full disk, power loss, missing drive |
| T03 Attribution | Done | every_pdf_tool_runs, neutral() in the PDF and image tests |
| T04 Page geometry | Done | page_operations…, unusual_boxes_and_user_unit |
| T05 Real edit | Done | edit_changes_one_page_of_a_shared_object, subset_fonts…, office_pdf_edits, crates/pdf/tests/editing.rs |
| T06 Redaction | Done | redaction_removes_every_copy, regressions.rs |
| T07 Forms and signatures | Done | forms_round_trip, a_radio_button_may_be_called_no, trust.rs. Second viewers: Poppler, qpdf, OpenSSL |
| T08 Image geometry | Partial | images.rs. Not tested: real wide-gamut camera files |
| T09 Compression | Done | byte_limits_are_strict, lossless_keeps_every_pixel |
| T10 Document conversion | Partial | convert.rs, veraPDF. Reopened with LibreOffice, not Microsoft Office |
| T11 OCR | Partial | See performance.md. Synthetic pages only |
| T12 Batch | Partial | 500 files measured in performance.md. Not tested: long Windows paths |
| T13 UX and performance | Partial | Automatic checks of names, order and small windows. No people, VoiceOver or NVDA |
| T14 Untrusted inputs | Done | hostile_inputs_fail_cleanly, damaged_and_hostile_files, html_is_defused |
| T15 AI | Partial | Translation is compared with the reference engine of the same models in [models.md](models.md). Not judged by people who read both languages |
| T16 Limits | Done | limits.rs, [limits.md](limits.md) |
| T17 Language models | Partial | [recognition.md](recognition.md). Loaded and tried; not judged by speakers |
| T18 Credit link | Done | only_a_direct_request_opens_the_website, UI flow credit |
| T19 Codecs in the installers | Untested | – |
| T20 Combined workflows | Partial | UI flows, a_phone_photo_becomes…, phone_scans_become… |
| T21 Older settings and recipes | Done | settings.rs and recipe.rs load files of earlier versions |

## Advanced engine work in progress

| Area | Coverage and remaining work |
| --- | --- |
| PDF | Adaptive search, Decode arrays, additional image decoders and optional raster output. Test broader colour profiles, masks, forms and signed document derivatives. |
| Pictures | Target-size, animation timing, lossless and HEIC regressions. Manual cutout correction and picture replacement are covered by rows 65–66. Packaged HEIC and AVIF verification remains open. |
| Video and audio | Playback and conversion, compression to a size, audio editing, cutting, splitting, joining, subtitles, watermarks, chroma key and repair: `crates/worker/tests/media.rs` and UI flow clips, checked with a second FFmpeg. Cutting out a person is not built, see [limitations](limitations.md). The encoders of macOS and Windows, real HDR footage and real cameras remain untested. |
| Queue | Order, pause inside a file, recovery, safe copies, controls beside the clock and profiles: rows J1 to J3. Real removable drives remain open. |
| Validation | [Synthetic fixtures and limits](benchmarks.md). Large-file performance, accessibility and full packaged validation remain open. |

## Scan, print, reader and signing brief

Tracked against the linked brief [QuireHut · Remaining scan, print, reader and signing work]. Physical hardware, native key stores, packaged Windows/macOS builds and the V checks remain unverified.

<!-- totals -->
47 entries: 37 partial, 2 not built, 8 untested.

| ID | Requirement | Status | Evidence and what was implemented | Still missing |
| --- | --- | --- | --- | --- |
| D1 | Extend both device pickers with identity, capabilities and state | Partial | Existing scanner and printer pickers; ScanView shows model/vendor, connection type, device id and capabilities; Test connection and Refresh preserve choices; scan tests | Safe multifunction pairing, full last-used selection for both kinds of device, shared device identity model |
| D4 | Retain separate defaults and revalidate on disconnect | Partial | Existing separate scanner/printer defaults; scanner choices survive refresh and last-used scanner is shown when disconnected; printer profiles keyed by capabilities | Full device-identity revalidation and last-used selection across both pickers |
| D2 | Native capture: WIA/TWAIN, ImageCaptureCore, feeders, camera | Partial | SANE scanning, feeder, duplex, book, card and photo flows already work on Linux/macOS with synthetic devices | Windows WIA/TWAIN, macOS ImageCaptureCore, local camera capture, physical device verification |
| D3 | Optional LAN scanner/printer discovery | Partial | SANE network drivers remain excluded; no network is used | Opt-in LAN helper for IPP/eSCL/WSD and approval flow |
| D5 | Device diagnostics and Test connection without paper | Partial | ScanView Test connection calls scanner capabilities without feeding a sheet; reports capabilities, busy/disconnect/jam/cover/permission/feeder/early-end recovery messages; refresh keeps choices | Printer diagnostics beyond existing state notes; full permission/driver diagnosis UI |
| S4 | Choose output independently of the scan profile | Partial | Scan outputs decoupled from profiles: PDF, searchable PDF, PDF/A, JPG/PNG/WebP, OCR TXT/DOCX, CSV/XLSX via existing operations; destination/count summary, Save another format and result actions added; scan-output.test.ts | All paper/fit/margin/colour/metadata/quality/byte-target controls, target-adjustment guidance and final byte verification UI |
| S1 | Capture and review gaps: areas, orientation, brightness and estimates | Partial | A3 and clamped custom areas, per-page orientation, brightness/contrast cleanup controls, faint-mark preset, feeder preview warning and disk-size display added; scan-output tests | Pre-save estimates beyond scanned bytes and complete feeder/glass preview parity |
| S2 | In-session insertion, reorder, duplicate, rotate, crop, zoom, undo, timed pause/resume | Partial | Reorder, remove, duplicate, insert image pages, rotate, crop/corner preview, original restore and timed pause/resume added; scan-output tests | Full undo stack for every geometry change and physical feeder verification |
| S3 | Book curvature, manual corners, faint marks, selected-page cleanup, OCR review | Partial | Selected-page cleanup/reset, manual draggable/keyboard corner repair, faint-mark preset and OCR review handoff after geometry changes added; scan-output tests | Adjustable book curvature and physical/layout verification |
| S5 | Passport, duplex-stack and custom profiles with separate output defaults | Partial | Custom profiles stored locally (scan/output defaults and cleanup); existing receipt naming | Passport and reusable duplex-stack presets; settings-level sync |
| S6 | Recover interrupted scans with encrypted checkpoints | Not built | No checkpoint storage exists | Opt-in encrypted per-side/page checkpoints, restore pairing/order/crops, expiry, discard and cleanup |
| S7 | Split a stack into documents with preview | Partial | Manual boundaries, range, right-page-first and live split preview in ScanPage; split helper tests | Reviewed blank, barcode/QR and mixed-size separators |
| S8 | Rescan only problem pages and flag suspects | Partial | Suspect flag in page list/dialog and per-page rescan/keep-or-undo; scan-output tests | Blur/glare/clipping/duplicate/double-feed detection and portal preset |
| P1 | Windows native print queues and capabilities | Partial | Existing CUPS path on Unix; print submission receipt parsing added | Windows native queues/capabilities and direct PDF/XPS path |
| P2 | Page shortcuts, collate, orientation, borders, photo layouts, form values, clipping preview | Partial | Page shortcuts, collate, orientation, borders, photo presets, independent Form values toggle, placement anchors, clipping/sheets preview and Fit/Shrink actions; print.test.ts and PDF print form visibility test | True per-page mixed media; engine-level free placement for booklet/poster |
| P3 | Manual duplex calibration and visual reload diagram | Partial | Two-sheet calibration, handPlan/calibrationPages helpers, reload diagram, odd blank backs and explicit uncertain retry confirmation; print.test.ts | Physical printer verification and hardware-assisted calibration |
| P4 | Print job tracking and recovery | Partial | CUPS receipts refresh through queued/printing/completed/cancelled/held/failed/unknown states, cancel through existing print path, recovery guidance and explicit retry confirmation; print tests | Direct receipt return through shared command and verified Windows path |
| P5 | Batch print queue with proof copy and interruption handling | Partial | Validated persistent queue drafts, explicit order, per-file pages/copies/paper/tray overrides, totals, proof copy, uncertain state and explicit retries; print tests | Restoring drafts for files not currently open and packaging verification |
| P6 | Mixed media, substitutions, clipping and print as image | Partial | Matching prefers borderless/orientation, per-file tray/paper overrides, substitution warnings, clipping note, selected-area crop and bounded tiled image fallback; print tests | True mixed media in one job and tray-to-paper discovery |
| R1 | Reader navigation: history, labels, rotation, focus, auto-scroll, magnifier, restore | Partial | View history, temporary turns, focus mode, auto-scroll, magnifier, labels and cover pairing; reader.test.ts | Per-document persisted zoom/position restore and screen-reader navigation evidence |
| R2 | Inspection: grouped hits, copy region, bookmarks, linked compare, OCR hint | Partial | Grouped page hits, copy area, private reading places, image-only OCR hint and linked-scroll side-by-side compare between open documents; reader.test.ts | Full second-reader comparison and memory measurement for large books |
| R3 | Review ink eraser, stamps, callouts, measurements | Partial | Ink eraser, preset review stamps, callouts with arrows and line length measurements in settings units; reader.test.ts | Calibrated perimeter/area measurements and physical-scale verification |
| R4 | Offline read-aloud with voices, scope, language, speed and highlighting | Partial | ReadAloud.vue with speechSynthesis, installed voices, selection/page/forward/document scopes, rate, pause/resume/stop, sentence highlighting and OCR fallback; reader.test.ts pure helpers | Real voice playback verified by a person on each system |
| R5 | Session handoff with revision, selection and position | Partial | ReaderPanel handoff carries settled revision, chosen page/position and selection to tools; OCR handoff includes revision | Complete handoff coverage for every listed workspace and edit-loss warning flow |
| R6 | Changed source protection before save, print and sign | Partial | Broker sourceState command and source identity checks before jobs/printing; UI warning banner with Compare, Save a working copy and Open the file again; broker test a_changed_source_is_reported_and_kept_as_a_working_copy | Complete stale preview/approval invalidation across every dialog |
| R7 | Accessible reflow with type/spacing/contrast and fallback | Partial | ReflowView with type size, line spacing, contrast and reading order; returns to reading position; falls back to original for forms, tables, crossing columns, formulas and overlapping text; reader.test.ts | Screen-reader and real-book verification |
| R8 | Find across open PDFs with snippets and scoped search | Partial | AllDocumentsSearch.vue searches open document tabs in memory, groups by document/page, keyboard navigation, scope selector and clears closed tabs; no persistent index | Per-document permission/OCR-page detail and linked result return refinements |
| F1 | Dedicated Fill & Sign workspace and guided completion | Partial | Completion summary counts filled/required/unsigned fields, Next missing jumps and focuses, unsigned fields link to Sign tool, Tab/Enter/navigation traversal added; forms.test | Dedicated unified workspace route and full screen-reader verification |
| F2 | Field edge cases: choices, comb, overflow, flags, repeated widgets, scripts | Partial | Forms.rs and editor review: multi-list, editable combos, comb spacing, missing glyph warning, inherited flags, repeated widget sync, rotation/crop mapping, XFA refusal; forms.test | Independent Acrobat/second-reader verification of every field; complete XFA manual copy flow |
| F3 | Flat-form OCR placement layer and quick marks | Partial | OCR-then-suggest placement flow, baseline snapping, duplicate/nudge controls, check/cross/circle/dot/date/initials marks and consent-based local contact profile; forms.test | Broader automatic placement review and packaged/accessibility verification |
| F4 | Builder radio edits, duplication, alignment, defaults, calculations, test-fill/reset | Partial | Radio choice extension, duplication, align/distribute, defaults, calculation dependency warnings, test-fill/reset, field geometry move engine; forms.test | FDF/XLSX interchange and shared operation/UI for moving existing fields |
| F5 | Completion review and flattening loss preview | Partial | Review for required/rules/overflow/scripts/XFA/signatures, flatten loss confirmation, editable default and reopened-value check; forms.test | Unconfirmed suggestion producer review and full recovery after failed save |
| F6 | Prevent lost/exposed entries and respect flags | Partial | Pending field commit on navigation/save/print/sign, exact-name widget sync, read-only/password masking, NoExport filtering wired into worker export paths; forms.test | Password-bearing draft copy policy and full shared draft integration |
| F7 | Reusable flat-form templates and reset/undo | Partial | Local layout templates excluding values/signatures, page-size fit/scale/clamp checks, reset page/form and undo for placement/reset actions; forms.test | Templates in broker settings, anchor remapping and shared reset/default UI |
| G1 | Visual signatures: draw/type/initials/undo/width/image crop/paper removal, session-only reuse | Partial | SignaturePad.vue draw/type/picture modes, stroke undo, width/colour/rotation, crop/paper removal, in-memory initials reuse and clear visual-mark labelling; PdfInspector wiring updated; signature-pad.test | Encrypted OS-backed reuse/rename/delete |
| G2 | Native identities: Keychain, certificate store, hardware tokens | Not built | Existing PKCS#12 certificate signing only | Platform identity providers, PIN cancellation and token removal |
| G3 | Finish safely: approval bound to revision, permissions, locks, verification, derivative | Partial | sign.rs review/approve/approval_matches/sign_confirmed helpers, rewrite checks, field-lock/permission checks, post-sign verification and unsigned_derivative; sign_requirements tests | Broker/worker/CLI wiring to require approval in every signing entry point |
| G4 | Offline evidence, OCSP responses, visual diff and local handoff | Partial | trust.rs offline OCSP parsing/validation, embedded/supplied evidence, verification report, visual_difference and handoff helpers; trust_ocsp tests; CheckDocs wording updated | Broker/CLI exposure of supplied evidence, reports and derivatives |
| G5 | Final signer review and optional local report | Partial | SignReview includes exact revision, plan, locations, changed fields, permitted actions and unresolved evidence; sign_requirements tests | UI/broker wiring to display review and invalidate approval after edits |
| V1 | Physical multifunction, print-only, permission and LAN evidence | Untested | Only simulated SANE/CUPS tests in this environment | Real devices and applicable platforms |
| V2 | Feeder jam/duplex recovery, photos, book, faint/multilingual OCR | Untested | Existing simulated scan tests and new suspect/rescan UI logic | Physical feeder and crash-between-duplex evidence |
| V3 | Export every new format, independent reopen, disk/collision/drive failures | Untested | New scan output UI and existing worker operations; synthetic unit tests only | Independent reopen across all outputs and failure scenarios |
| V4 | Physical ruler, forms, duplex, booklet, poster, mixed trays and proof | Untested | Print logic and simulated print tests only | Real printer and physical comparison |
| V5 | Large mixed-rotation book, accessibility, zoom, read-aloud, recovery, external change | Untested | Frontend helper tests and synthetic broker checks only | Screen-reader, 200% zoom and real-source-change workflow evidence |
| V6 | Independent reader/Acrobat check for forms, rotated fields and templates | Untested | forms tests on synthetic PDFs only | Independent readers and physical form workflows |
| V7 | Native identities, locks, second signer, evidence states, byte comparison | Untested | sign_requirements and trust_ocsp synthetic PDF tests | Native providers, cancelled PIN, token removal and packaged builds |
| V8 | End-to-end scan → review → save → fill → sign → verify → print | Untested | Partial building blocks implemented; no full physical journey run | Complete integrated workflow on packaged builds with real devices |

## Everyday and developer tools

Tracked against the 44-ID everyday and developer tools brief. Library and command-line tests below were run on this Mac on 23 December 2026. No packaged app, no other system, and no walk through the window.

<!-- totals -->
44 entries: 15 done, 25 partial, 1 blocked, 3 untested.

| ID | Requirement | Status | Evidence and what was implemented | Still missing |
| --- | --- | --- | --- | --- |
| Q01 | Recover lost watched-folder submissions | Done | q01_recovers_failed_watched_submission_with_single_output passed | – |
| Q02 | Check folder results | Done | q02_verifies_folder_needs_and_handles_reconnect_without_duplicates passed | – |
| Q03 | Repeatable work | Done | q03_recipe_params_round_trip_and_reject_secrets and q03_cli_runs_versioned_recipe_and_retries_only_failed_items passed | – |
| D01 | Import without silent changes | Done | d01_round_trip_csv_and_xlsx_preserves_ids_newlines_accents_and_bengali passed. The window was not walked | – |
| D02 | Match two datasets | Partial | d02_mandatory_fixture_exact_tolerance_and_blank_keys and the CLI fixture gave the expected counts, including EUR 0.01 | The same answer was not checked in the window |
| D03 | Review differences | Partial | Page test "pairs the rows that were chosen, and undo recovers the same report" passed | The window was not used |
| D04 | Export and repeat | Done | d04_multisheet_xlsx_reopens_cleanly and the CLI wrote exceptions and failed a missing header | – |
| D05 | Clean and transform | Partial | Undo, a 50,000-row page, and a page virtualization test passed | data.transform has no worker-path test |
| D06 | More inputs | Partial | `json_xml_html_and_markdown_use_the_same_import` passed. The window offers those files, a paste box, and “Records are under” for JSON and XML. The paste test stubs the bridge. HTML and Markdown use the first table | A real file was not opened in the window, and the result was not compared with the command line |
| C01 | Text and structured files | Done | Diff tests passed. CLI JSON equal and differ exit 0 and 1, and a Markdown report was written | – |
| C02 | Documents | Done | docx_inserting_one_paragraph_keeps_later_paragraphs_unchanged_and_flags_format_and_warnings passed | – |
| C03 | Images and video | Partial | Equal images, a changed-logo heatmap and a size mismatch passed | compare_videos has no test. Sampled and exhaustive video were not checked |
| C04 | Regression checks | Partial | A profile masks /timestamp, applies a 0.01 tolerance, and the CLI exit codes passed | No generated invoice PDF with a changed total against a masked date |
| C05 | Inspect and validate | Partial | A picture whose extension does not match its contents sets extension_mismatch | A mislabeled file and an oversized PDF were not run |
| F01 | Batch rename | Done | Rename library tests and a CLI swap with undo of x.txt and y.txt passed | – |
| F02 | Folder comparison | Done | Folder tests, the broker reply, and CLI --content with one changed file passed. Files shows the result | – |
| F03 | Reviewed synchronisation | Partial | A checkpoint resumes without recopying a finished file. Deletes stay off unless asked. One-way prefer-left ran in the broker | A drive was not unplugged during the copy |
| F04 | Archive workspace | Partial | ZIP, TAR and TAR.GZ round-trip including বাংলা. The CLI packs a zip and refuses 7z with exit 2 and no file | 7z is not bundled. A lone gzip stream is not a multi-file archive |
| F05 | Archive protection | Partial | Wrong zip password and path, link, duplicate and expansion guards passed | 7z encryption is not available |
| S01 | Screen capture | Partial | Page tests take and record a drawn screen and Chromium's test devices, and UI flow capture saves both and reads them back. Recording an area and computer sound are offered on Windows only | No real desktop chooser was used. Not run on Windows or macOS |
| S02 | Annotate and conceal | Partial | a_covered_part_of_a_screen_picture_is_not_in_the_saved_file and UI flow capture | Not checked from a picture of a real screen |
| S03 | Extract and measure | Partial | Page tests read the colour and size from real pixels; text is read by the recognition engine | Scrolling pictures are not offered. Not from a real multi-screen capture |
| S04 | Recording | Partial | Page tests cover no auto-start, pause, a recovered segment and revoked permission | No microphone and no real recording |
| T01 | Design | Done | t01_short_and_multipage_letter_with_repeated_headers_and_no_clipped_values passed | – |
| T02 | Map and preview | Done | t02_bad_row_stays_actionable_while_valid_rtl_and_bengali_records_generate passed | – |
| T03 | Batch production | Done | t03_identical_display_names_get_distinct_files_with_zero_cross_record_leakage_and_failure_rerun passed | – |
| I01 | Icon packs | Done | icon_pack_generates_valid_ico_icns_ios_android_pwa_and_warns_on_small_source passed | – |
| I02 | Web and photo bundles | Done | web_bundle_verifies_every_declared_size_and_srcset_reference passed | – |
| I03 | Export and reuse | Partial | profile_round_trips_and_retries_only_selected_variants passed | A window manifest was not compared with the command line |
| U01 | Structured data | Partial | Rust JSON, YAML and TOML tests passed | The page still previews with its own TypeScript |
| U02 | Generate code | Partial | Rust codegen string tests passed | The page still previews with its own TypeScript |
| U03 | Text and clipboard | Partial | Rust base64 and text tests passed | The page still previews with its own TypeScript |
| U04 | Small utilities | Partial | Rust regex, cron and UUID tests passed | The page still previews with its own TypeScript |
| U05 | Logs and diagnostics | Partial | Rust tests mask environment values | The page still previews with its own TypeScript |
| U06 | HTTP and token inspection | Partial | Rust HAR redaction and unverified JWT tests passed | The page still previews with its own TypeScript |
| U07 | Design utilities | Partial | Rust contrast tests passed | The page still previews with its own TypeScript |
| U08 | QR and barcode | Partial | QR, EAN-13 and Code 128 codes drawn by the program were decoded by a separate reader, including a printable PDF of invalid rows | Codes were not scanned with a phone from a screen or paper |
| X01 | Offline preparation | Done | Resume, a changed input, keep-both, the broker reply and a second CLI receive with one already-verified file and zero copies passed. Replies omit absolute paths | – |
| X02 | Optional nearby transfer | Blocked | No networking was added | Needs your explicit approval before any local-network transfer |
| V01 | Everyday user journey | Untested | Page tests for Data Studio and Capture passed in vitest, and UI flow capture passed | The window journey, keyboard, 200% zoom and a narrow window were not run |
| V02 | Developer journey | Partial | The data CLI fixture, tolerance, compare exit codes and a recipe JSON run passed | A PDF was not compared with a baseline |
| V03 | Resilience and privacy | Partial | Wrong zip password, zip slip, watch recovery and undo-if-modified passed | No full privacy, network and drive matrix |
| V04 | Platform matrix | Untested | Library and CLI tests on this Mac only | No packaged app, no other system, no measurements |
| V05 | Integration and closure | Untested | These rows match the tests named above | scripts/test.sh, cargo check-all, the window suite and notices were not run |

## Navigation

Re-checked on this Mac on 24 December 2026 against baseline `8bea814`. Desktop vitest passed (30 files, 319 tests) and vue-tsc passed. The JSON, XML, HTML and Markdown import test passed, and `cargo check -p ff-worker` passed. No window walk-through, no `scripts/test.sh`, and no other system. Broker settings tests were not re-run in this pass.

<!-- totals -->
8 entries: 6 partial, 2 untested.

| ID | Requirement | Status | Evidence and what was implemented | Still missing |
| --- | --- | --- | --- | --- |
| N1 | Five destinations and optional pins | Partial | A fresh default and older settings that never had pins pin nothing by default and use the new Home list. The pin button, both Home lists and opening Settings while an update is offered passed in vitest. All tools shows “Use current file” and Choose another | A real upgraded profile and a fresh window were not opened |
| N2 | Every previous action still has a destination | Partial | The frozen inventory of 97 tools still matches id, name, group and mode. Search by each name returns that tool. “compare folders” opens Files on that panel. “Fill & Sign” finds Fill or build a form, and “sign” still finds Sign with a certificate. Rename stays disabled until the preview matches the rule that would be written | Not every control was clicked |
| N3 | PDF journey in one tab | Untested | The bar is Read, Edit, Comment, Fill & Sign, Pages, Redact and Protect. A mode change waits until pending text is kept, including leaving the page grid and dragging pages onto another PDF. A unit test leaves the recorded mode unchanged when that step fails. Fill and sign separates a visual mark, a certificate and verification. Pages can turn a selection, including upside down, and open crop, split or a rotated copy of the edited session | Edit, fill, initials, page order and a saved copy were not done in a window |
| N4 | Certificate signing safeguards | Partial | The sign form asks for confirmation of this version. A unit test blocks signing when that revision changes or the document tab has closed. The form is given the open session | No test certificate was used, signing was not cancelled in a window, and no signature was checked independently |
| N5 | Image, media and unsaved Markdown export | Partial | An open picture follows the requested panel, and choosing a panel is stored on the tab. The picture bar is Adjust, Crop, Rotate, Resize, Background, Annotate, Export and Scan. Markdown to PDF opens the print view of the text already on screen. Audio tools are built without the video-only fields | The saved image, media and Markdown files were not compared with the working state |
| N6 | Right inputs, including Files, Data and Capture | Partial | Routing tests cover no file, the active file, two handles, and a question that must not move the document. The same file handle focuses the open document, and opening the disk file again is separate. A reviewed PDF table keeps every cell and its page numbers. Data Studio offers JSON, XML, HTML, Markdown and a paste; the paste test stubs the bridge. Files receives handles already chosen and does not replace a list the person started. Capture opens a chosen picture and hands it to Image Studio | A real file was not opened in the window. A real capture was not handed to Image Studio, media or Data Studio. Merge, an explicit drop and a closed tab were not walked |
| N7 | Keyboard, narrow window, themes, one session | Untested | The shortcut list is unchanged from the baseline | Keyboard-only use, focus return, a narrow window and themes were not walked |
| N8 | Repository checks on this machine | Partial | vue-tsc passed. Desktop vitest passed: 30 files, 319 tests, on this Mac. `json_xml_html_and_markdown_use_the_same_import` passed and `cargo check -p ff-worker` passed | scripts/test.sh, the window suite, broker settings tests in this pass, and other systems were not run |

## Updates

Re-checked on this Mac on 24 December 2026. The desktop unit tests passed, including the disposable macOS update test that checks the manifest, verifies the signature and version, downloads, cancels and installs a replacement app. Desktop vitest passed for manual checks, automatic checks, progress, cancellation, failure recovery and unsaved-work blocking.

<!-- totals -->
1 entries: 1 partial.

| ID | Requirement | Status | Evidence and what was implemented | Still missing |
| --- | --- | --- | --- | --- |
| UP1 | Dedicated Settings → Updates using Tauri Updater and GitHub Releases | Partial | Settings → Updates panel: manual check, off-by-default automatic daily check and background download, release notes as plain text, sidebar/settings badge, progress, cancel, signature and signed-version verification, confirmation before install, unsaved-work/running-job/settings-save guards, restart, local error recovery. Native Help menu shortcuts invoke the panel or check. Existing signed-release workflow and manifest script reused. Rust updater tests (6 passed) include local end-to-end download, tamper refusal, wrong-version refusal and installation in a disposable macOS app; desktop updates tests passed. | A real published GitHub release feed and packaged Windows/Linux installations were not tried |
