# Tasks

- [x] 1.1 Read packed logs with the same figures as plain ones. Verify: `packed_codex_logs_give_the_same_figures`.
- [x] 1.2 Count a log once when it is there in both forms, and read it when it changes form meanwhile. Verify: `codex_log_in_both_forms_counts_once`, `log_packed_after_it_was_found_is_still_read`.
- [x] 1.3 Bound what a packed log can use. Verify: `huge_line_in_a_packed_log_is_passed_over`, `packed_log_past_the_limits_is_stopped_and_named`.
- [x] 1.4 Count both files of a reverted thread. Verify: `codex_thread_that_went_on_after_a_revert_counts_both_files`.
- [x] 2.1 Count files not fully read by why, and never stop at one. Verify: `logs_codex_reader_cannot_read_are_counted_by_why`, `damaged_packed_logs_never_stop_the_read`.
- [x] 2.2 Say so on stderr, Home, History, the page and in the export. Verify: `packed_codex_logs_are_read_in_place_and_skipped_ones_are_named`, `skipped_logs_are_named_on_home_history_and_in_the_export`, `log files that weren't fully read are named, whatever the range`.
- [x] 3.1 Older Codex models are priced or unpriced. Verify: `older_codex_models_are_priced_or_say_unpriced`.
- [x] 3.2 Compare with a count that doesn't use Lens's code. Verify: `scripts/count-codex-logs.mjs` on 492 made-up logs: 542,278 requests, every day the same.
- [ ] 3.3 Run that count on the owner's PC, on real logs.
