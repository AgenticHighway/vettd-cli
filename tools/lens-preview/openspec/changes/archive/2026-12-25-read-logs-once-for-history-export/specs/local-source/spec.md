## MODIFIED Requirements

### Requirement: Files outside the history span are skipped
For the dashboard, log files last modified more than 28 days before the run
SHALL NOT be opened. Files modified within 28 days SHALL be read for limit
hits. Only requests in the 7-day period SHALL count towards usage. History's
read, which opens every log file whatever its age, SHALL NOT change any
dashboard figure or the export. Where one read of every file serves both
(`--json --history`), Codex rate-limit readings older than 28 days SHALL NOT
feed the dashboard's windows.

#### Scenario: Old and recent files
- **WHEN** one file was last modified 30 days ago and another 20 days ago, with no request in the period
- **THEN** the dashboard doesn't use the first, the second's limit hits count, and neither adds usage

#### Scenario: Old file listed only in History
- **WHEN** a file last modified 30 days ago holds a session
- **THEN** History lists that session, and Home's session count, usage and limit hits are the same as without that file

#### Scenario: Old Codex reading
- **WHEN** one read of every file finds a Codex rate-limit reading from 30 days ago and none newer
- **THEN** the dashboard shows no Codex window from it

### Requirement: Startup reads recent files in full
With `--source local`, the preview SHALL read every log file modified in the
last 28 days before it draws the first screen or prints the export, and SHALL
print "Reading local logs…" on stderr before it starts reading. Files older
than 28 days SHALL be read only for History, after the first screen is
drawn, never with plain `--json`. With `--json --history`, every log file
SHALL be read once, before printing, and both the dashboard and History
SHALL come from that read.

Covered by: `local_export_says_it_is_reading_on_stderr` (tests/startup.rs);
`json_history_reads_each_log_file_once` (tests/binary.rs);
`one_read_gives_what_two_reads_gave`; timing is not tested.

#### Scenario: Large recent history
- **WHEN** `--source local --json` runs over a large recent history
- **THEN** "Reading local logs…" is on stderr before the export is on stdout, and the export is complete. No time limit is set: about 270 files (1.4 GB) took 7–14 s warm

#### Scenario: Old files don't slow the export
- **WHEN** `--source local --json` runs where most log files are older than 28 days
- **THEN** no file older than 28 days is opened

#### Scenario: History export reads every file
- **WHEN** `--source local --json --history` runs where a session's only file is 90 days old
- **THEN** that session is in `history[]`, and the other export fields are the same as plain `--json`

#### Scenario: History export reads each file once
- **WHEN** `VETTD_LENS_TIMING=1` and `--source local --json --history` runs
- **THEN** stderr has one "found" line per agent, not one for the dashboard and another for History
