# Spec Delta

## MODIFIED Requirements

### Requirement: Local-only export fields
A local export SHALL add five fields that a fixture export doesn't have:
`now` (a UTC timestamp), `today` (this computer's date), `estimated_sections`
(sections derived rather than read), `limit_hits_by_agent` and `skipped_logs`
(objects keyed by agent). It SHALL hold no synthetic section. On local data, `limit_hits` SHALL be the sum of
`limit_hits_by_agent`.

Covered by: `local_export_adds_five_fields_and_drops_the_synthetic_ones`
and `local_export_holds_no_identifiers` (src/local/tests.rs).

#### Scenario: Nothing synthetic in a local export
- **WHEN** the export is built with `--source local`
- **THEN** it has no `snapshot`, `components`, `placements` or `scans` field, `estimated_sections` lists `token_sources`, and `limit_hits` equals the sum of `limit_hits_by_agent`

#### Scenario: Fixture export unchanged
- **WHEN** the export is built with `--source fixture`
- **THEN** it has no `now`, `today`, `estimated_sections`, `limit_hits_by_agent` or `skipped_logs` field

#### Scenario: Logs not fully read
- **WHEN** one Codex log couldn't be opened, two were damaged and three were of an unknown kind
- **THEN** `skipped_logs.Codex` is `{"unopened": 1, "damaged": 2, "unknown": 3}`
