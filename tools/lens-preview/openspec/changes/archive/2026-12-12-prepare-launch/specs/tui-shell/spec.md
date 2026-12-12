# Spec Delta

## ADDED Requirements

### Requirement: Help and version
`--help` or `-h` SHALL print a usage text that names every option to stdout
and exit 0. `--version` or `-V` SHALL print `vettd-lens-preview <version>`
and exit 0. Neither SHALL read logs.

Covered by: `help_and_version_answer_without_reading_logs` (tests/binary.rs).

#### Scenario: Help
- **WHEN** the preview runs with `--help`
- **THEN** stdout lists `--json`, `--history`, `--relay`, `--source` and `--corpus`, stderr is empty and the exit code is 0

#### Scenario: Version
- **WHEN** the preview runs with `-V`
- **THEN** stdout is `vettd-lens-preview 0.1.0` and the exit code is 0

### Requirement: Screen needs a terminal
Without `--json`, when stderr is not a terminal, the preview SHALL print
`vettd-lens-preview: the Lens screen needs an interactive terminal; use
--json for machine output` to stderr and exit 2, before reading logs.

Covered by: `screen_without_a_terminal_says_so` (tests/binary.rs).

#### Scenario: Run from a script
- **WHEN** the preview runs with no arguments and stderr is a pipe
- **THEN** it prints that message, writes nothing to stdout and exits with code 2
