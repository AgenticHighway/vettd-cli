## ADDED Requirements

### Requirement: Logs that can't be read are named
When a log file exists but can't be opened, the run SHALL print on stderr
how many such files each agent had, and SHALL go on reading the rest. When
an agent's `projects` or `sessions` folder exists but can't be listed, the
run SHALL say so on stderr. Neither SHALL name a file or session.

#### Scenario: One unreadable file
- **WHEN** one Claude session file can't be opened
- **THEN** stderr says "Claude: 1 log file couldn't be read; its requests are left out" and the other sessions are read

### Requirement: Home folder
The home folder SHALL be `USERPROFILE` then `HOME` on Windows, and `HOME`
then `USERPROFILE` elsewhere. An empty or relative value SHALL count as
unset, so logs are never looked for, and the relay never writes, under the
folder Lens was started in.

#### Scenario: No usable home
- **WHEN** `HOME` is empty, `USERPROFILE` is `.` and neither agent's directory variable is set
- **THEN** `--json` finds no sessions and `--relay` writes nothing under the current folder

### Requirement: Base64 data isn't text
When splitting a request's tokens across sources, the `data` of an object
whose `type` is `base64` SHALL NOT count as characters.

#### Scenario: Screenshot in a tool result
- **WHEN** a tool result holds a base64 image of 400,000 characters
- **THEN** only its media type counts towards that tool's characters
