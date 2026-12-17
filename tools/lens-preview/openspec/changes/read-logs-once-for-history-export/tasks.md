# Tasks

## 1. One read

- [x] 1.1 `--json --history` builds the dashboard and History from one read. Verify: `json_history_reads_each_log_file_once` (tests/binary.rs) counts one "timing: Claude: found" line and one for Codex; it fails on the old code ("Claude logs read more than once").
- [x] 1.2 Each view is what its own read gave. Verify: `one_read_gives_what_two_reads_gave` on both hand-written log sets.
- [x] 1.3 Old Codex readings stay out of the week. Verify: `week_leaves_out_readings_older_than_its_files`.
- [x] 1.4 Plain `--json` still opens no file older than 28 days. Verify: `plain_export_skips_old_files_and_history_export_reads_them` checks the timing report says "found 0 files".

## 2. Gain

- [x] 2.1 Time old and new builds on hand-made logs (320 files, 1.1 GB, half untouched for 60 days). Verify: three runs each, `--json --history`.
  - Evidence: old 11.1, 11.4, 11.3 s; new 8.6, 8.2, 9.5 s. Old read 574 MB then 1,148 MB; new reads 1,148 MB once. Exports identical apart from `now`.
- [ ] 2.2 Time it on the owner's real logs. Verify: `VETTD_LENS_TIMING=1` on the owner's PC.
