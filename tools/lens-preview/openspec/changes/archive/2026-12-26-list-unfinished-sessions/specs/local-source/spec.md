# Spec Delta

## MODIFIED Requirements

### Requirement: Offline and read-only
With `--source local`, the preview SHALL open log files for reading only,
SHALL write no file except the page `--open` saves, and SHALL make no
network connection. For that page alone it SHALL run git to ask whether files
the sessions edited are committed, in a way that writes nothing in the
repository and fetches nothing.

#### Scenario: No writes or network
- **WHEN** `--source local --json` runs
- **THEN** no file under the Claude or Codex directories changes, no file is created, and no socket is opened

#### Scenario: Asking git
- **WHEN** `--open` runs and the sessions edited files in a repository
- **THEN** nothing in that repository changes, its `.git` folder included

#### Scenario: Saving the page
- **WHEN** `--open` runs
- **THEN** no file under the Claude or Codex directories changes, and the page is the only file created
