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
The page SHALL reference no `http://` or `https://` address, and SHALL carry
a content security policy that refuses every network load.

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

### Requirement: The page survives a Windows redirect
The page SHALL be ASCII only, with every other character written as an
escape, so Windows PowerShell can save it with `>` or `Out-File`.

Covered by: `html_page_is_ascii_and_keeps_every_name`,
`html_page_survives_a_powershell_redirect` (Windows only; tests/binary.rs).

#### Scenario: An accented workspace name
- **WHEN** a session's folder is named `café` and the page is saved from PowerShell
- **THEN** the file shows `café`

### Requirement: The page's figures match the export
Totals SHALL be the sums of the export's sessions. A model, project, agent
or session whose requests all lack a rate SHALL read `unpriced`, never
`$0.00`, and a total that leaves some requests out SHALL be marked as a
floor. A date range SHALL end on the day the page was made and say that it
counts sessions by the day they started.

Covered by: `totals are the export's own sums`, `a model with no rate reads
unpriced, never $0`, `a range ends today` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: A model with no published rate
- **WHEN** every request on a model lacks a rate
- **THEN** its row reads `unpriced`, and the total reads as a floor

### Requirement: No verdict without evidence
A signal SHALL read "Not evaluated" when nothing in range can judge it: no
sessions, no priced request, or too few sessions or requests for its rule.
With no sessions at all, the page SHALL say where Lens looked.

Covered by: `no logs: says where Lens looked and judges nothing`, `a few
sessions are not called concentrated` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: First run
- **WHEN** no logs exist
- **THEN** no signal reads "Looks fine" and no figure is shown

### Requirement: No synthetic page
`--html` with `--source fixture`, `--corpus`, or `--json` SHALL exit with
code 2 and print nothing to stdout.

Covered by: `html_refuses_synthetic_data_and_a_second_output`
(tests/binary.rs).

#### Scenario: Fixture asked for
- **WHEN** the preview runs with `--html --source fixture`
- **THEN** it exits with code 2 and stdout is empty
