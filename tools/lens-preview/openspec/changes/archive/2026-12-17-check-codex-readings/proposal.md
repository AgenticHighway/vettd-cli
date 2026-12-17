## Why

Codex readings were taken as written. A `used_percent` of 5000 or -3 was
shown on the Codex 5-hour row, and a `window_minutes` past `u32` was cast
and wrapped: 2^32 + 300 read as a 300-minute window. Relay readings were
already checked this way; Codex readings were not.

Four clauses already in the specs had no test: cached tokens capped at
input, a Codex thread whose parent isn't on disk, other window lengths,
and the cap at the last 4 weekly resets.

## What Changes

- A Codex side with a share outside 0 to 1000% or a length past `u32` is
  skipped and counted like a null side.
- Tests for the new requirement and the four untested clauses.

## Impact

- `src/local/codex.rs`, `src/local/tests.rs`, `docs/requirement-coverage.md`;
  `local-source` requirement "Codex readings must be plausible".
