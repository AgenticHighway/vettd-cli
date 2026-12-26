# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
