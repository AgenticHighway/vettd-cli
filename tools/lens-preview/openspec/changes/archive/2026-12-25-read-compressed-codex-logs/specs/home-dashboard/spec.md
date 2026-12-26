# Spec Delta

## ADDED Requirements

### Requirement: Home and History name logs not fully read
Home's findings SHALL have one plain row per agent and reason, after the rows
for missing folders, for log files that couldn't be opened, were damaged, or
are of an unknown kind. History's title SHALL give the total over every log
file, since only History reads the older ones. With none, neither SHALL say
anything.

Covered by: `skipped_logs_are_named_on_home_history_and_in_the_export`
(src/local/tests.rs), `skipped_logs_say_why_whole_at_80_columns`
(src/tests/readability.rs).

#### Scenario: Logs of an unknown kind
- **WHEN** 500 recent Codex logs are in a form Lens doesn't know
- **THEN** Home has the row "Codex: 500 logs of unknown kind" and History's title ends "500 log files not fully read"
