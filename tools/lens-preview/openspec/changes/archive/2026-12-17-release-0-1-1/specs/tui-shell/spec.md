## MODIFIED Requirements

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
- **THEN** stdout is `vettd-lens-preview` and the version in Cargo.toml, such as `vettd-lens-preview 0.1.1`, and the exit code is 0
