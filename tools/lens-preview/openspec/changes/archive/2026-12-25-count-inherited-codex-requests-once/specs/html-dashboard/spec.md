# Spec Delta

## ADDED Requirements

### Requirement: The page names requests left out as copies
Every page of figures SHALL say how many of the range's requests Lens left
out as copies with no original in any log, for each agent that has any. It
SHALL say nothing for an export without those counts.

Covered by: `Codex requests that look like copies are named, on the days of
the range` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Older than the range
- **WHEN** 11 Codex requests of August and 1 of yesterday were left out
- **THEN** each page says "12 Codex requests not counted." for all time and "1 Codex request not counted." for 7 days
