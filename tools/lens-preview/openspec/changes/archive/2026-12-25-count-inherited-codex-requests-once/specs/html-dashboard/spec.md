# Spec Delta

## ADDED Requirements

### Requirement: The page names requests that may be copies
Every page of figures SHALL say how many of the range's requests Lens didn't
count because they may be copies and no log Lens read has the original, for each agent
that has any. It
SHALL say nothing for an export without those counts.

Covered by: `Codex requests that may be copies are named, on the days of
the range` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Older than the range
- **WHEN** 5 Codex requests of October and 1 of yesterday were left out
- **THEN** each page says "6 Codex requests not counted." for all time and "1 Codex request not counted." for 7 days
