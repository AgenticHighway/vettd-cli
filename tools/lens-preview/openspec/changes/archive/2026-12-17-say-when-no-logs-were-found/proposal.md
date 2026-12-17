## Why

A first run on a machine with no Claude Code or Codex logs, or with the
logs somewhere Lens doesn't look, showed Home with a week of zeros and
"No sessions in the last 7 days", the same as a quiet week. The notes that
said which folder was missing went to stderr, under the screen. Plan
headroom said "No window is on pace to fill before it resets." with no
reading at all, and an empty History said 'No session matches ""'.

## What Changes

- Home names each agent whose log folder was missing or unreadable, with
  the folder from `~`, before its findings. With no folder at all, the
  answer reads "No Claude Code or Codex logs found" and a row points to
  `--help`.
- A quiet week (logs found, none in the period) keeps its answer and adds
  a finding that opens History.
- With no window reading anywhere, Plan headroom says "No plan usage
  readings yet." and Home's finding says "Plan windows: no readings yet".
- An empty History with no filter says "No sessions in the logs on this
  machine".
- `--help` lists where Lens reads, the variables that move it, the relay
  file, and the keys `h` and `?`.
- The Codex note on empty `rate_limits` sides says "side" for one.

No figure changes: the fixture export and the local export are unchanged.

## Impact

- `src/data.rs` (`Folder`, `LogFolder`, `Data::folders`, `no_logs`),
  `src/local/mod.rs` (`gather` records each folder; `as_typed`),
  `src/plan.rs`, `src/views.rs`, `src/main.rs`, `src/local/codex.rs`.
- Specs: home-dashboard (answer line, new "Home names log folders it
  couldn't read"), plan-headroom, session-history, local-source.
