# Tasks

- [x] 1.1 `--open` saves the page under home, opens it, replaces it on the next run and leaves nothing else behind. Verify: `open_saves_the_page_under_home_and_opens_it`.
- [x] 1.2 With no browser, the page is kept and the error names it. Verify: `open_says_where_the_page_is_when_no_browser_opens`.
- [x] 1.3 No page for synthetic data or beside another output. Verify: `open_refuses_synthetic_data_and_a_second_output`.
- [x] 1.4 A Windows path with a space and an `&` reaches `start` whole. Verify: `windows_start_takes_an_awkward_path` on Windows CI.
- [x] 1.5 No socket opened. Verify: `scripts/check-no-network.sh`.
- [ ] 1.6 Open it on a person's own computer, in their own browser. No test opens a real browser.
