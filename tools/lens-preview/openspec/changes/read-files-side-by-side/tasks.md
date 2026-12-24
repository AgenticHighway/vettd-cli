# Tasks

## 1. Read side by side

- [x] 1.1 Read files on several threads, results in file order, each reported once, a reader's panic raised with its own words. Verify: `files_read_at_once_come_back_in_order`.
- [x] 1.2 Join files as if read one after another. Verify: `tool_results_find_calls_in_earlier_files`, and the existing tests on shared requests, resumed sessions, archived copies and forks.
- [x] 1.3 Join each file as soon as those before it are joined, so repeats don't pile up in memory. Verify: `files_are_joined_while_others_are_read`, and the memory table in proposal.md.

## 2. Same output

- [x] 2.1 Fixture export byte-identical. Verify: `--source fixture --json | sha256sum`.
  - Evidence: `33a1743f1ffd5efc00b67b3cd850261cc1cd039ef564f165ec3e8928c60c2ef4`.
- [x] 2.2 `--json`, `--json --history` and `--html` the same as `lens` at 6052596 on the hand-written test logs and three synthetic sets. Verify: compare output and notes with the run time removed.
  - Evidence: 15 of 15 the same.
- [x] 2.3 The readers find the same things in awkward logs. Verify: both builds, patched to print every request, session, skill use and reading, on 2,100 random synthetic log sets with ids shared across files, cut-off lines, bad UTF-8, forks and archived copies.
  - Evidence: 127,427 requests, 0 sets differ. With the cross-file tool lookup removed, most sets differ.
  - Evidence, after 1.3: a second generator, 1,520 sets, 78,145 requests, 0 differ. With files joined in the order they finish, 27 of 60 sets differ.

## 3. Gain

- [x] 3.1 Time both builds on synthetic logs. Verify: the table in proposal.md.
- [ ] 3.2 Time it on the owner's real logs. Verify: `VETTD_LENS_TIMING=1` on the owner's PC.
