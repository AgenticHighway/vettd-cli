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
floor.

Covered by: `totals are the export's own sums`, `a model with no rate reads
unpriced, never $0` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: A model with no published rate
- **WHEN** every request on a model lacks a rate
- **THEN** its row reads `unpriced`, and the total reads as a floor

### Requirement: A range counts each request on its own day
A date range SHALL end on the export's `today` and hold the requests made in
it, so 7 days on the page equal the export's `sessions`. The page SHALL say
when a session was also used outside the range.

Covered by: `a range ends today`, `the last 7 days are the same on the page as
in --json, in any time zone`, `a session used across a range's edge says which
part is shown` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Session left open for days
- **WHEN** a session began nine days ago and was used every day since, and the range is 7 days
- **THEN** the page counts the seven days' requests and dollars, as `--json` does

### Requirement: An older export says how it counts days
An export whose sessions have no `days` SHALL still load, and the page SHALL
say that it puts a whole session on the day it began.

Covered by: `an export from an older Lens still loads, and says how it counts
days` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Export from 0.1.1
- **WHEN** an export from Lens 0.1.1 is loaded into the page
- **THEN** its totals show, with that note, and no limit stops reads "Not evaluated"

### Requirement: The page says older logs may be gone
When a range reaches back further than 30 days and there are Claude Code
sessions, the page SHALL say that Claude Code deletes most session logs after
30 days by default, so older use may be missing.

Covered by: `the page says older logs may be gone`
(tui-tests/tests/dashboard.test.mjs).

#### Scenario: Every session
- **WHEN** the range is All and the logs hold Claude Code sessions
- **THEN** the page says "Older use may be missing."

### Requirement: Advice doesn't fault working well
A session's length SHALL be its own thread's requests over its whole life,
without its subagents'. No signal SHALL fire only because a person has few
sessions or hands work to subagents.

Covered by: `four invented people: only the wasteful ones are told to change
something`, `a long session stays long in a short range, and its subagents
don't make it one` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Many subagents
- **WHEN** no session's own thread passes 108 requests but subagents bring some past 500
- **THEN** Session length doesn't fire

### Requirement: No verdict without evidence
A signal SHALL read "Not evaluated" when nothing in range can judge it: no
sessions, no priced request, too few requests for its rule, or, for a share
of spend, over 5% of requests with no price. No limit stop SHALL read as fine
only if a request was made in the 4 weeks it covers. With no sessions at all,
the page SHALL say where Lens looked.

Covered by: `no logs: says where Lens looked and judges nothing`, `nothing
that wasn't measured looks fine` (tui-tests/tests/dashboard.test.mjs).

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
