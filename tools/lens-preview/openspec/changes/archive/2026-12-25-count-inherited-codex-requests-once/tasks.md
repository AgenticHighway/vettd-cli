# Tasks

- [x] 1.1 Count a request copied from a sibling subagent once. Verify: `codex_request_copied_from_a_sibling_subagent_counts_once`, which gave three requests for two before the change.
- [x] 1.2 Keep a subagent's own work, however close to its start. Verify: `codex_subagent_work_near_its_start_still_counts`.
- [x] 1.3 Count what is left out with no original. Verify: `codex_copies_with_no_original_are_counted_as_left_out`.
- [x] 2.1 Say so on Home, in History and in the export. Verify: `requests_without_a_price_or_an_original_are_named`, `what_the_figures_leave_out_is_whole_at_80_columns`.
- [x] 2.2 Say so on the page, for the days of its range. Verify: `Codex requests that look like copies are named, on the days of the range`.
- [x] 3.1 Take a fork's start from its header line in the count script, and follow a total that restarts. Verify: `the second count agrees with Lens on copies, rewritten logs and restarted totals`, `a running total that only drops is still reported`.
- [x] 3.2 Check that the script still catches a wrong Lens. Verify: `the second count catches a Lens that is wrong`.
- [ ] 3.3 Run the script on the owner's PC, on real logs.
