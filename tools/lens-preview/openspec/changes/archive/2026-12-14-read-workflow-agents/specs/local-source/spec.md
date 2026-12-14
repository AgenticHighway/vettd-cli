# Spec Delta

## MODIFIED Requirements

### Requirement: Where local logs are read
Local data SHALL be read from `~/.claude/projects/*/*.jsonl` with every
`*.jsonl` at any depth under each session's `subagents/` folder, which
holds workflow agents too, and from `~/.codex/sessions/**/*.jsonl` and
`~/.codex/archived_sessions/*.jsonl`. A Codex session found in both SHALL
count once, by `session_meta.payload.id`. `CLAUDE_CONFIG_DIR` and
`CODEX_HOME`, when set, SHALL replace `~/.claude` and `~/.codex`. A missing
directory SHALL give that agent no sessions and a note on stderr.

#### Scenario: No Codex directory
- **WHEN** `--source local` runs and the Codex sessions directory doesn't exist
- **THEN** stderr says which directory was not found, Claude sessions still load, and the exit status is zero

#### Scenario: Archived session
- **WHEN** a Codex session in the period was moved to `archived_sessions/`
- **THEN** its requests still count, once

#### Scenario: Workflow agent transcript
- **WHEN** a session has a transcript under `subagents/workflows/<run>/` holding one request copied from the session's own file and two of its own
- **THEN** the session counts three requests
