## ADDED Requirements

### Requirement: Timing report on request
With `VETTD_LENS_TIMING` set to anything but empty or `0`, the startup read
and the `--json --history` read SHALL print on stderr, per agent, the files
found and the time to find them, the megabytes read and the time to read
them, the time to join them, and the five slowest files by size and time.
The report SHALL name no file, folder or session. Without the variable
nothing SHALL be added to stderr. History's read under the TUI SHALL NOT
print it.

#### Scenario: Asked for
- **WHEN** `VETTD_LENS_TIMING=1` and `--source local --json` runs
- **THEN** stderr has a "timing:" line per agent with files found, megabytes read and times, and no file name or path

#### Scenario: Not asked for
- **WHEN** the variable is unset
- **THEN** no "timing:" line is printed
