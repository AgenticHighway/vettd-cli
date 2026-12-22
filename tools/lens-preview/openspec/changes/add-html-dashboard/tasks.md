# Tasks

## 1. The page

- [x] 1.1 `--html` prints the dashboard with the history export in its data slot. Verify: `html_page_holds_the_history_export_and_nothing_else`.
- [x] 1.2 The page references no network address. Verify: the same test; opened in headless Chromium it made 0 requests.
- [x] 1.3 Log text can't break out of the data slot. Verify: `html_page_keeps_a_hostile_workspace_name_as_data`.
- [x] 1.4 No page for synthetic data or beside `--json`. Verify: `html_refuses_synthetic_data_and_a_second_output`.
- [x] 1.5 The page is ASCII, so a PowerShell redirect can't garble it. Verify: `html_page_is_ascii_and_keeps_every_name`, and on Windows CI `html_page_survives_a_powershell_redirect`.
- [x] 1.6 Figures match the export; unpriced is never $0; ranges end today; no verdict without evidence. Verify: `tui-tests/tests/dashboard.test.mjs`.

## 2. On real logs

- [ ] 2.1 Open the page on the owner's logs and check each view against the TUI. Verify: by eye, on the owner's PC. Not done: only hand-written test logs were available.
- [ ] 2.2 Tune the rule thresholds on real exports.
- [ ] 2.3 Screen test with three to five people.
