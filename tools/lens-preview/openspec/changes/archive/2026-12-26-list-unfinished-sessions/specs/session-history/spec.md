# Spec Delta

## MODIFIED Requirements

### Requirement: History stays private
History SHALL show session names only in the TUI, as the rest of the
preview does; the page `--open` saves names only the sessions left unfinished
(see html-dashboard). `--json --history`, `--html` and `--open` SHALL give History
under the same identifier rules as `sessions[]`. Nothing from History SHALL
be written to the network, or to a file other than the page `--open` saves
under the person's home folder. Plain `--json` SHALL NOT change because of
it.

#### Scenario: Export unchanged
- **WHEN** `--source fixture --json` runs
- **THEN** stdout matches `tests/golden/default-export.json` in every key but the `source` and `corpus` keys added since
