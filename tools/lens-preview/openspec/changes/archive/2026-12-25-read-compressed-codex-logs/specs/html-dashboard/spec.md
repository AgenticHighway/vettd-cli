# Spec Delta

## ADDED Requirements

### Requirement: The page names logs not fully read
Every page of figures SHALL say, for each agent whose log files weren't all
fully read, how many and why, whatever the date range. It SHALL name no
file, and SHALL say nothing for an export without `skipped_logs`.

Covered by: `log files that weren't fully read are named, whatever the range`
(tui-tests/tests/dashboard.test.mjs).

#### Scenario: Damaged and unknown Codex logs
- **WHEN** the export counts 2 damaged and 490 unknown Codex logs
- **THEN** each page says "492 Codex log files not fully read." and gives both counts
