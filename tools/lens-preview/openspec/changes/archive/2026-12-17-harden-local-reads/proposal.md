# Proposal

## Why

An adversarial review of the `lens` branch (2026-12-17, hand-written logs,
no real data) found input that Lens handled silently or wrongly:

- A log file, or the whole `projects` folder, that can't be opened left no
  trace: sessions were missing and the run said nothing.
- With an empty or relative `HOME`, Lens looked for logs under the folder
  it was started in, and `--relay` wrote `.vettd/lens/relay.jsonl` there.
  On Windows `HOME` won over `USERPROFILE`, though Claude Code and Codex
  use the profile folder.
- `--json` to a full disk exited 0 with a cut-off export; `--help` and
  `--version` panicked (exit 101) on any failed write.
- A file starting with a UTF-8 byte order mark lost its first line.
- Base64 image data in a tool result counted as text in the token-source
  split (a 400 KB screenshot took almost all of a request's growth).
- The week's dollar sum could overflow on damaged logs.

## What Changes

- Notes on stderr name how many log files couldn't be read, per agent,
  and a `projects`/`sessions` folder that exists but can't be read.
- Home folder: `USERPROFILE` first on Windows, `HOME` first elsewhere; an
  empty or relative value counts as unset.
- A failed write to stdout exits 1 with a message; a closed pipe stays
  quiet with exit 0.
- A leading byte order mark is stripped before a line is parsed.
- `data` beside `"type": "base64"` isn't counted as text.
- The week's dollar sum saturates.
