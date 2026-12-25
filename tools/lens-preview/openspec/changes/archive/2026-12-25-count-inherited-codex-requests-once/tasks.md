# Tasks

- [x] 1.1 Count a request copied from a sibling subagent once. Verify: `codex_request_copied_from_a_sibling_subagent_counts_once`, `codex_copy_is_looked_for_where_the_header_says_it_is_from`.
- [x] 1.2 Keep a subagent's own work, however close to its start or like its parent's. Verify: `codex_subagent_started_afresh_keeps_its_first_requests`, `codex_rewritten_fork_keeps_its_own_requests`, `codex_whole_source_rules_a_copy_out`, `codex_subagent_work_near_its_start_still_counts`. All but the last failed on the first version of this change.
- [x] 1.3 Name every request that is left out. Verify: `codex_requests_that_may_be_copies_are_left_out_and_counted`, `codex_copy_that_outlived_its_original_is_named`.
- [x] 1.4 Don't count a total that is only logged again in a new file. Verify: `codex_total_logged_again_in_a_new_file_is_no_request`, `codex_request_in_several_forks_or_reverts_counts_once`, `codex_copy_written_late_is_still_a_copy`, `codex_reverted_subagent_counts_a_total_logged_again_once`.
- [x] 1.5 Count what forks and reverts did before usage records. Verify: `codex_forks_and_reverts_older_than_usage_records_keep_theirs`, `codex_thread_older_than_usage_records_keeps_its_first_requests`.
- [x] 1.6 Keep a request's first time when a fork logs its record again. Verify: `codex_record_logged_again_keeps_its_first_time`.
- [x] 2.1 Say so on Home, in History and in the export. Verify: `requests_without_a_price_or_an_original_are_named`, `what_the_figures_leave_out_is_whole_at_80_columns`.
- [x] 2.2 Say so on the page, for the days of its range. Verify: `Codex requests that may be copies are named, on the days of the range`.
- [x] 3.1 Count without Lens's rule for copies in the script. Verify: `the second count agrees with Lens on copies, rewritten logs and restarted totals`, `a running total that only drops is still reported`.
- [x] 3.2 Check that the script catches a wrong Lens. Verify: `the second count catches a Lens that is wrong`, `a request after the first record that has none is reported`.
- [x] 3.3 Try both on made-up homes whose requests are known. Verify: `Lens and the second count hold up on made-up homes`.
- [ ] 3.4 Run the script on real logs.
