## Why

On a large real history, Lens took far longer to start and to fill History
than on hand-written test logs of similar size, and History showed "Reading 0
of 0 files" while it was still looking for files, which reads as if there
were no logs. The cost on real logs can't be found without measuring there.

## What Changes

- While History has found no file yet, it says "Finding log files…" instead
  of "Reading 0 of 0".
- `VETTD_LENS_TIMING=1` prints a timing report on stderr for the startup
  read and for `--json --history`: per agent, files found and the time to
  find them, megabytes read and the time to read them, the time to join
  them, and the five slowest files by size and time. It names no file.

## Impact

- `src/views.rs`, `src/local/mod.rs`, both readers; `session-history` spec
  "History says when it is still reading"; new `local-source` requirement
  "Timing report on request"; README.
