# html-dashboard Specification

## Purpose
The dashboard page: one offline HTML page of a person's own sessions, spend at
API prices and working habits, which `--html` prints and `--open` saves and
opens in the browser.

## Requirements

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

### Requirement: One command opens the page
With `--open`, the preview SHALL save the `--html` page, plus the list of what
was left unfinished, to `~/.vettd/lens/dashboard.html`, print that path, and
open it with the program `BROWSER` names or else the default browser. On macOS
and Linux only the person SHALL be able to read the file.

Covered by: `open_saves_the_page_under_home_and_opens_it`
(tests/binary.rs), `windows_start_takes_an_awkward_path` (src/open.rs,
Windows only).

#### Scenario: Opened from inside a repository
- **WHEN** the preview runs with `--open` in any folder
- **THEN** the page is saved under the home folder and opened, and that folder is unchanged

#### Scenario: Opened twice
- **WHEN** the preview runs with `--open` a second time
- **THEN** the new page replaces the old one and no other file is left

### Requirement: The page is kept when no browser opens
When the browser can't be started or reports a failure, the preview SHALL
exit with code 1 and name the saved page on stderr. When the system's opener
isn't there, it SHALL name the opener too.

Covered by: `open_says_where_the_page_is_when_no_browser_opens`,
`open_names_the_opener_when_it_is_missing` (tests/binary.rs).

#### Scenario: No browser
- **WHEN** the preview runs with `--open` and the opener fails
- **THEN** the page is saved and stderr says where it is

### Requirement: One output at a time
`--open` with `--html`, `--json`, `--source fixture` or `--corpus` SHALL exit
with code 2 and save nothing.

Covered by: `open_refuses_synthetic_data_and_a_second_output`
(tests/binary.rs).

#### Scenario: Two outputs
- **WHEN** the preview runs with `--open --json`
- **THEN** it exits with code 2, stdout is empty and no page is saved

### Requirement: The page names an agent with no sessions
When the history holds sessions but none from Claude Code, or none from
Codex, every page of figures SHALL name that agent and say where Lens looks
for its logs. The date range SHALL NOT change this. With no history in the
export, the page SHALL say nothing about it.

Covered by: `an agent with no sessions is named, with where Lens looks`
(tui-tests/tests/dashboard.test.mjs).

#### Scenario: No Codex logs
- **WHEN** the page is made on a machine with Claude Code logs and no Codex logs
- **THEN** it says "No Codex sessions found." and names `~/.codex/sessions` and `CODEX_HOME`

#### Scenario: Codex not used this week
- **WHEN** the range is 7 days and the only Codex session is older
- **THEN** the page doesn't say that no Codex sessions were found

### Requirement: A tab that never appears is explained
When the opener succeeds, `--open` SHALL print, after the saved file's path,
that the person can open that file by hand if no tab appears. When the
opener fails it SHALL NOT print this, since the error already says so.

Covered by: `open_saves_the_page_under_home_and_opens_it`,
`open_says_where_the_page_is_when_no_browser_opens` (tests/binary.rs).

#### Scenario: The browser shows nothing
- **WHEN** the preview runs with `--open` and the opener exits with success
- **THEN** stdout names the saved file, then says to open it by hand if no tab appears

### Requirement: The page names logs not fully read
Every page of figures SHALL say, for each agent whose log files weren't all
fully read, how many and why, whatever the date range. It SHALL name no
file, and SHALL say nothing for an export without `skipped_logs`.

Covered by: `log files that weren't fully read are named, whatever the range`
(tui-tests/tests/dashboard.test.mjs).

#### Scenario: Damaged and unknown Codex logs
- **WHEN** the export counts 2 damaged and 498 unknown Codex logs
- **THEN** each page says "500 Codex log files not fully read." and gives both counts

### Requirement: The page names requests that may be copies
Every page of figures SHALL say how many of the range's requests Lens didn't
count because they may be copies and no log Lens read has the original, for each agent
that has any. It
SHALL say nothing for an export without those counts.

Covered by: `Codex requests that may be copies are named, on the days of
the range` (tui-tests/tests/dashboard.test.mjs).

#### Scenario: Older than the range
- **WHEN** 5 Codex requests of October and 1 of yesterday were left out
- **THEN** each page says "6 Codex requests not counted." for all time and "1 Codex request not counted." for 7 days

### Requirement: The saved page lists what was left unfinished
The page `--open` saves SHALL list, newest first and whatever the date range,
each session last used 12 hours to 28 days ago that stopped after its first
answer and before its turn was over, or was the last to edit a file that git
says is uncommitted. Each row SHALL say why, its API price so far and the
command that reopens it.

Covered by: tui-tests/tests/unfinished.test.mjs and
`open_lists_files_git_says_are_uncommitted` (tests/binary.rs).

#### Scenario: Edits nobody committed
- **WHEN** a session edited three files two days ago and git says all three are uncommitted
- **THEN** the page lists it with "3 files it edited are still not committed."

#### Scenario: A subagent's edit
- **WHEN** a session's subagent edited a file that is uncommitted
- **THEN** the session is listed for it

#### Scenario: How a turn stops early
- **WHEN** a plan limit turned a session's last request away, or it asked the person something and got no answer, or its log ends in the middle of a turn
- **THEN** the page lists it with which of the three it was

#### Scenario: An id that isn't one
- **WHEN** a log's id holds anything but letters, digits, `-` and `_`
- **THEN** its row shows no command

### Requirement: Finished and dropped work isn't listed
A file SHALL NOT count when it was committed after the session's edit, or when
the edit failed. How a session stopped SHALL NOT count when the person stopped
or archived it, its folder is gone, or a fork or a later session on a branch of
its own took over. A thread that only helps another SHALL have no row.

Covered by: `lists what was left unfinished, and nothing that was finished`
(tui-tests/tests/unfinished.test.mjs).

#### Scenario: Committed, then changed by hand
- **WHEN** a session's file was committed after its edit and changed again since
- **THEN** that file isn't counted

#### Scenario: Refused edit
- **WHEN** a session's edit was refused and another session's earlier edit of that file is uncommitted
- **THEN** the page lists the other session for it

#### Scenario: Busy branch
- **WHEN** four or more sessions used a branch and one of them stopped on a question
- **THEN** that one is listed, since a later one needn't be the same work

### Requirement: The list says what it can't see
The list SHALL print its rule and what it can't see, and how many repositories
git couldn't read. With no git it SHALL say so and list only sessions that
stopped. With none to check it SHALL NOT say that nothing was left.

Covered by: `without git it still lists what stopped, and says what it can't`,
`nothing left: says what was checked, and no logs claims nothing`
(tui-tests/tests/unfinished.test.mjs).

#### Scenario: No git
- **WHEN** git isn't installed
- **THEN** the page says that uncommitted files can't be listed

#### Scenario: Nothing found
- **WHEN** sessions were checked and none is listed
- **THEN** the page says how many it checked

### Requirement: Session names stay on the saved page
Session titles and ids SHALL be only in the page `--open` saves, never in
`--html`, `--json` or `--json --history`. That page SHALL say that it names
sessions. It SHALL hold no prompt, file name or path.

Covered by: `names stay on the page --open saves, and it says so`
(tui-tests/tests/unfinished.test.mjs).

#### Scenario: The printed page
- **WHEN** the preview runs with `--html`
- **THEN** the page has no list of unfinished sessions and no session title or id
