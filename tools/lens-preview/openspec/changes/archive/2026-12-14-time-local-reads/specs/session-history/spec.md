## MODIFIED Requirements

### Requirement: History says when it is still reading
On `--source local`, reading for History SHALL NOT delay the first screen
or the export. While it is still reading, History SHALL say so and show how
many log files it has read out of how many it found, or that it is finding
log files when it has found none yet, and SHALL list no rows. When reading
finishes, the list SHALL appear without a key press. A file that can't be
read SHALL mark its sessions partial, as on the dashboard, and SHALL NOT
stop the read.

#### Scenario: Opened while reading
- **WHEN** the person presses `h` before History has finished reading
- **THEN** History says it is reading and shows files read out of files found, and the rows appear once it finishes

#### Scenario: Opened before any file is found
- **WHEN** the person presses `h` before History has found a log file
- **THEN** History says it is finding log files, never "0 of 0", and lists no rows

#### Scenario: Export unaffected
- **WHEN** `--source local --json` runs
- **THEN** the export is printed without waiting for History, and holds no `history` field
