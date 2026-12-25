# json-export Specification

## Purpose
What `--json` prints: the data of the chosen source, so every number the
preview shows can be rebuilt from it.

## Requirements

### Requirement: JSON mode
With `--json`, anywhere among the arguments, the preview SHALL print one JSON
object to stdout and exit without starting the TUI.

Covered by: `export_carries_home_and_headroom_data` (src/tests/render.rs) for
the object. Argument handling is verified in `src/main.rs` (`main`).

#### Scenario: Export instead of TUI
- **WHEN** the preview runs with `--json`
- **THEN** stdout holds one JSON object and no terminal UI is drawn

### Requirement: Whole corpus export
The export SHALL contain `source` (`"fixture"` or `"local"`), `synthetic`,
`period`, `workspaces`, `agents`, `sessions`, `windows`, `token_sources`,
`limit_hits`, `claude_weekly_ends_percent` and `now_minutes_from_nov_18`; a
fixture export also `corpus`, `snapshot`, `components`, `placements` and
`scans`. Every number on Home and Plan headroom SHALL be rebuildable from it.

Covered by: `export_carries_home_and_headroom_data` (src/tests/render.rs).

#### Scenario: Home and Plan headroom data present
- **WHEN** the export is built from the default corpus
- **THEN** `source` is `"fixture"`, `windows` has 4 entries, `limit_hits` is 3, `claude_weekly_ends_percent` has 4 entries, and `now_minutes_from_nov_18` equals the fixture's "now"

### Requirement: Field types match across sources
A field SHALL keep its JSON type on both sources, and SHALL be null where
the source can't supply it.

Covered by: `local_export_holds_no_identifiers` and
`relay_readings_feed_claude_windows_like_codex` (src/local/tests.rs).

#### Scenario: Local export keeps the types
- **WHEN** the export is built with `--source local` and no relay file
- **THEN** `synthetic` is false, `limit_hits` is a number, `token_sources` is a list of estimated shares, `claude_weekly_ends_percent` and `now_minutes_from_nov_18` are null, and Claude windows have no readings

#### Scenario: Local export with relay data
- **WHEN** the export is built with `--source local` and a relay file spanning two weekly resets
- **THEN** Claude windows hold their relay readings, and `claude_weekly_ends_percent` is a list of 2 numbers

### Requirement: Token sources in basis points
Each `token_sources` entry SHALL give a source and its `basis_points`, and the
basis points SHALL sum to 10,000.

Covered by: `export_carries_home_and_headroom_data` (src/tests/render.rs).

#### Scenario: Shares sum to the whole
- **WHEN** the export is built
- **THEN** the `basis_points` of all `token_sources` sum to 10,000

### Requirement: Local-only export fields
A local export SHALL add six fields that a fixture export doesn't have:
`now` (a UTC timestamp), `today` (this computer's date), `estimated_sections`
(sections derived rather than read), `limit_hits_by_agent`,
`skipped_logs` and `left_out_requests` (objects keyed by agent). It SHALL hold
no synthetic section. `limit_hits` SHALL be the sum of `limit_hits_by_agent`.

Covered by: `local_export_adds_six_fields_and_drops_the_synthetic_ones`
and `local_export_holds_no_identifiers` (src/local/tests.rs).

#### Scenario: Nothing synthetic in a local export
- **WHEN** the export is built with `--source local`
- **THEN** it has no `snapshot`, `components`, `placements` or `scans` field, `estimated_sections` lists `token_sources`, and `limit_hits` equals the sum of `limit_hits_by_agent`

#### Scenario: Fixture export unchanged
- **WHEN** the export is built with `--source fixture`
- **THEN** it has no `now`, `today`, `estimated_sections`, `limit_hits_by_agent`, `skipped_logs` or `left_out_requests` field

#### Scenario: Logs not fully read
- **WHEN** one Codex log couldn't be opened, two were damaged and three were of an unknown kind
- **THEN** `skipped_logs.Codex` is `{"unopened": 1, "damaged": 2, "unknown": 3}`

### Requirement: The export counts requests that may be copies
`left_out_requests` SHALL give, for each agent, how many of the period's
requests Lens left out because they may be copies and no log Lens read has the original,
by date. With
`--history`, `history_left_out_requests` SHALL give the same over every log.
An agent with none SHALL have an empty object.

Covered by: `requests_without_a_price_or_an_original_are_named`
(src/local/tests.rs); `the second count catches a Lens that is wrong`
(tui-tests/tests/count.test.mjs).

#### Scenario: Five left out on one day
- **WHEN** 5 Codex requests of 2026-10-02 were left out and `--json --history` runs in December
- **THEN** `history_left_out_requests.Codex` is `{"2026-10-02": 5}` and `left_out_requests.Codex` is empty

### Requirement: A local session says what each day holds
On local data, each `sessions` and `history` entry SHALL have `days`: one
item per day the session was used, oldest first, with its `date` and how many
`requests`, `skill_uses` and `mcp_uses` fell on it. `requests[]` SHALL be in
time order. A day in the period SHALL hold the same counts in both lists.

Covered by: `history_days_match_the_weeks_slices` (src/local/tests.rs).

#### Scenario: Session left open for days
- **WHEN** a session has 2 requests on Nov 17 and 3 on Nov 24
- **THEN** its one `history` entry lists both dates with 2 and 3 requests, and the period's `sessions` entry lists Nov 24 with 3

### Requirement: History export (opt-in)
With `--json --history`, the export SHALL add a `history` array holding
every session History lists, newest first, ties broken by agent then name.
Each entry SHALL have the same fields and identifier rules as a `sessions`
entry. Without `--history`, the export SHALL hold no `history` key and SHALL
be byte-identical to what plain `--json` prints today. `--history` without
`--json` SHALL be rejected.

#### Scenario: Stress corpus history
- **WHEN** the preview runs with `--json --corpus stress --history`
- **THEN** `history` has 1991 entries, the first being the latest to start

#### Scenario: Plain export unchanged
- **WHEN** the preview runs with `--source fixture --json`
- **THEN** stdout matches `tests/golden/default-export.json` in every key but the `source` and `corpus` keys added since, and has no `history` key

#### Scenario: Local history holds no identifiers
- **WHEN** the export is built with `--source local --json --history`
- **THEN** each `history` entry follows the same identifier rules as `sessions`, and the no-identifier test passes

#### Scenario: History flag without JSON
- **WHEN** the preview runs with `--history` and no `--json`
- **THEN** it prints `vettd-lens-preview: --history needs --json` to stderr, writes nothing to stdout and exits with code 2

### Requirement: Failed writes to stdout
When writing the export, help or version to stdout fails, the preview
SHALL print "couldn't write to stdout" on stderr and exit with code 1. When
stdout was closed by its reader (a broken pipe), it SHALL exit 0 quietly.

#### Scenario: Full disk
- **WHEN** `--json` writes to a full disk
- **THEN** the exit code is 1 and stderr says it couldn't write to stdout

#### Scenario: Closed pipe
- **WHEN** the reader of `--version` closes the pipe before reading
- **THEN** the exit code is 0
