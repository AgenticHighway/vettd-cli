# Spec Delta

## ADDED Requirements

### Requirement: Licences come with every download
`--licenses` SHALL print Lens's licence and those of every package and of
the Rust library built into the program on any release platform, and exit 0
without reading logs. The macOS and Linux downloads SHALL hold the same text
as a file, and each release SHALL list it as a file of its own.

Covered by: `help_and_version_answer_without_reading_logs` (tests/binary.rs);
`scripts/third-party-licenses.py --check` on every pull request; the release
workflow's smoke test and packaging.

#### Scenario: Windows
- **WHEN** someone has only `vettd-lens-preview-windows-amd64.exe` and runs it with `--licenses`
- **THEN** it prints zstd's BSD licence with Meta's copyright line, among the others

#### Scenario: A package is added
- **WHEN** a pull request adds or updates a package without updating the texts
- **THEN** its checks fail and name the script to run

## MODIFIED Requirements

### Requirement: Help and version
`--help` or `-h` SHALL print a usage text that names every option to stdout
and exit 0. `--version` or `-V` SHALL print `vettd-lens-preview <version>`
and exit 0. Neither SHALL read logs.

Covered by: `help_and_version_answer_without_reading_logs` (tests/binary.rs).

#### Scenario: Help
- **WHEN** the preview runs with `--help`
- **THEN** stdout lists `--json`, `--history`, `--html`, `--open`, `--relay`, `--source` and `--corpus`, stderr is empty and the exit code is 0

#### Scenario: Version
- **WHEN** the preview runs with `-V`
- **THEN** stdout is `vettd-lens-preview` and the version in Cargo.toml, such as `vettd-lens-preview 0.2.1`, and the exit code is 0
