# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
