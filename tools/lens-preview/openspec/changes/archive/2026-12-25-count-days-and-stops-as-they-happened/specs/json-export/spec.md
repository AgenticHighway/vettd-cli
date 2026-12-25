# Spec Delta

## MODIFIED Requirements

### Requirement: Local-only export fields
A local export SHALL add four fields that a fixture export doesn't have:
`now` (a UTC timestamp), `today` (this computer's date), `estimated_sections` (sections derived rather than
read) and `limit_hits_by_agent` (an object keyed by agent). It SHALL hold
no synthetic section. On local data, `limit_hits` SHALL be the sum of
`limit_hits_by_agent`.

Covered by: `local_export_adds_four_fields_and_drops_the_synthetic_ones`
and `local_export_holds_no_identifiers` (src/local/tests.rs).

#### Scenario: Nothing synthetic in a local export
- **WHEN** the export is built with `--source local`
- **THEN** it has no `snapshot`, `components`, `placements` or `scans` field, `estimated_sections` lists `token_sources`, and `limit_hits` equals the sum of `limit_hits_by_agent`

#### Scenario: Fixture export unchanged
- **WHEN** the export is built with `--source fixture`
- **THEN** it has no `now`, `today`, `estimated_sections` or `limit_hits_by_agent` field

## ADDED Requirements

### Requirement: A local session says what each day holds
On local data, each `sessions` and `history` entry SHALL have `days`: one
item per day the session was used, oldest first, with its `date` and how many
`requests`, `skill_uses` and `mcp_uses` fell on it. `requests[]` SHALL be in
time order. A day in the period SHALL hold the same counts in both lists.

Covered by: `history_days_match_the_weeks_slices` (src/local/tests.rs).

#### Scenario: Session left open for days
- **WHEN** a session has 2 requests on Nov 17 and 3 on Nov 24
- **THEN** its one `history` entry lists both dates with 2 and 3 requests, and the period's `sessions` entry lists Nov 24 with 3
