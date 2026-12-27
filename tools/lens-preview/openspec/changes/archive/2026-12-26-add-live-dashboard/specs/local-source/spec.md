# Spec Delta

## MODIFIED Requirements

### Requirement: Offline and read-only
With `--source local`, the preview SHALL open log files for reading only,
SHALL write no file except the page `--open` saves, and SHALL make no
network connection. Only `--live` SHALL listen for one, from this computer.

#### Scenario: No writes or network
- **WHEN** `--source local --json` runs
- **THEN** no file under the Claude or Codex directories changes, no file is created, and no socket is opened

#### Scenario: Saving the page
- **WHEN** `--open` runs
- **THEN** no file under the Claude or Codex directories changes, and the page is the only file created
