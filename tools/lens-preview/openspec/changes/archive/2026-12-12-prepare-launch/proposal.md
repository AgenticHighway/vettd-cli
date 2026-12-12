# Proposal

## Why

A launch-readiness pass on 2026-12-12 tried the release build the way a new
user would. Empty and broken log folders and tiny terminals were all fine,
but the command line was not ready for strangers:

- `--help` and `--version` did nothing of the kind: both were ignored and
  the screen opened (or, with no terminal, failed).
- Any other unknown argument was ignored too, so `--jsno` opened the screen
  instead of exporting, with no word about the typo.
- With no terminal (a script, CI, a pipe on stderr) the preview read every
  log first and then failed with `Error: Os { code: 6, ... }`.
- A panic while the screen was up printed its message into the alternate
  screen, where it was lost when the screen closed.

## What Changes

- `--help` / `-h` print a short usage text on stdout and exit 0.
  `--version` / `-V` print `vettd-lens-preview <version>` and exit 0. Both
  read no logs.
- Any other unknown argument exits 2 with
  `vettd-lens-preview: unknown argument <arg>; see --help`, before reading
  logs. This replaces "Other arguments SHALL be ignored". `--relay` still
  ignores unknown arguments, because it must never break the status line.
- Without `--json`, if stderr is not a terminal, the preview exits 2 with a
  plain message before reading logs. Other I/O errors print as
  `vettd-lens-preview: <error>` with exit 1.
- A panic on the screen's thread restores the terminal before the message
  prints. A panic in History's reader thread leaves the screen running.

No output changes: every `--json` export is byte-identical.

## Capabilities

- Modified: `synthetic-corpus` (Corpus selection).
- Added to `tui-shell`: Help and version; Screen needs a terminal.
