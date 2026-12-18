## ADDED Requirements

### Requirement: Dashboard page on request
With `--html`, the preview SHALL print one HTML page to stdout and exit
without starting the TUI. The page SHALL embed the same export
`--json --history` prints, and SHALL hold no other figures.

Covered by: `html_page_holds_the_history_export_and_nothing_else`
(tests/binary.rs).

#### Scenario: Page data equals the history export
- **WHEN** the preview runs with `--html` on local logs
- **THEN** stdout is one HTML page whose data slot equals the `--json --history` export, apart from `now`

### Requirement: The page is offline
The page SHALL reference no `http://` or `https://` address.

Covered by: `html_page_holds_the_history_export_and_nothing_else`
(tests/binary.rs).

#### Scenario: Nothing to fetch
- **WHEN** the page is printed
- **THEN** it holds no `http://` or `https://` address

### Requirement: Log text stays data
A value read from the logs SHALL NOT be able to end the data slot or run
as markup.

Covered by: `html_page_keeps_a_hostile_workspace_name_as_data`
(tests/binary.rs).

#### Scenario: A workspace named like a tag
- **WHEN** a session's working directory ends in `<script>alert(1)`
- **THEN** the page's data holds that name unchanged, and the page holds no `<script>alert(1)`

### Requirement: No synthetic page
`--html` with `--source fixture`, `--corpus`, or `--json` SHALL exit with
code 2 and print nothing to stdout.

Covered by: `html_refuses_synthetic_data_and_a_second_output`
(tests/binary.rs).

#### Scenario: Fixture asked for
- **WHEN** the preview runs with `--html --source fixture`
- **THEN** it exits with code 2 and stdout is empty
