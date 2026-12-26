# Proposal

## Why

On a large real history (lens-v0.1.0, numbers only), the timing report of
`--json --history` showed the Claude logs read twice: the recent files for
the dashboard, then all of them for History. Every file the dashboard read
was read again.

## What Changes

- `--json --history` on local logs reads every log file once and builds
  both the dashboard and History from that one read.
- Plain `--json` and the screen don't change: they still read only files
  modified in the last 28 days first, so the first screen and the plain
  export cost what they did. The screen's History still reads in the
  background after the first screen (reading everything first would hold
  the first screen back by the whole read).
- In the week, Codex rate-limit readings older than 28 days are left out,
  so a window that ended weeks ago can't show now that old files are read.

## Impact

The dashboard part of `--json --history` is built from every file, not
only recent ones. A file untouched for 28 days holds nothing from the last
7 days (logs are written as they happen), so the figures are the same on
real logs. Only hand-made files whose modified time is older than what
they hold could differ; the startup test that used one now writes a
realistic old file and checks the plain read never opens it with the
timing report instead.
