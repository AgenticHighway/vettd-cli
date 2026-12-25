# Spec Delta

## ADDED Requirements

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
