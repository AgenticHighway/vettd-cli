# Spec Delta

## MODIFIED Requirements

### Requirement: Corpus selection
The preview SHALL accept `--corpus <name>`, where the name is `default` or
`stress`, and `--json`, each anywhere on the command line. If `--corpus` is
omitted, the preview SHALL use `default`. Any argument it doesn't know SHALL
make it print `vettd-lens-preview: unknown argument <arg>; see --help` to
stderr, write nothing to stdout and exit 2, before reading logs.

#### Scenario: Default when omitted
- **WHEN** the preview runs with `--json` and no `--corpus`
- **THEN** the export describes the default corpus and its `corpus` field is `"default"`

#### Scenario: Stress selected
- **WHEN** the preview runs with `--corpus stress --json`
- **THEN** the export describes the stress corpus and its `corpus` field is `"stress"`

#### Scenario: Flag order does not matter
- **WHEN** the preview runs with `--json --corpus stress`
- **THEN** stdout is byte-identical to a run with `--corpus stress --json`

#### Scenario: Unknown corpus rejected
- **WHEN** the preview runs with `--corpus other`
- **THEN** it prints `vettd-lens-preview: --corpus takes default or stress` to stderr, writes nothing to stdout and exits with code 2

#### Scenario: Missing corpus value rejected
- **WHEN** the preview runs with `--json --corpus` and nothing after it
- **THEN** it prints `vettd-lens-preview: --corpus takes default or stress` to stderr, writes nothing to stdout and exits with code 2

#### Scenario: Mistyped flag refused
- **WHEN** the preview runs with `--jsno`
- **THEN** it prints `vettd-lens-preview: unknown argument --jsno; see --help` to stderr, writes nothing to stdout and exits with code 2
