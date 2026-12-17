## ADDED Requirements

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
