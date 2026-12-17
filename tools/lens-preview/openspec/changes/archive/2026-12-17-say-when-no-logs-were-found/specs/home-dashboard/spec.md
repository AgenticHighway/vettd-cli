## ADDED Requirements

### Requirement: Home names log folders it couldn't read
On local data, Home's findings SHALL start with one plain row for each agent
whose log folder was missing ("<agent>: no logs in <folder>") or couldn't be
listed ("<agent>: can't read <folder>"). The folder SHALL be shown as the
person would type it, from `~` when it is under their home folder. When no
folder was found, a last plain row SHALL say "--help says where Lens looks".
These rows SHALL open nothing, and the fixture SHALL show none of them.

#### Scenario: First run with no logs
- **WHEN** `--source local` runs and neither `~/.claude/projects` nor `~/.codex/sessions` exists
- **THEN** Home's first rows are "Claude: no logs in ~/.claude", "Codex: no logs in ~/.codex" and "--help says where Lens looks", and the first selectable finding is the plan windows row
