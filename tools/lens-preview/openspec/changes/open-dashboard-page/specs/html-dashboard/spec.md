# Spec Delta

## ADDED Requirements

### Requirement: One command opens the page
With `--open`, the preview SHALL save the page `--html` prints to
`~/.vettd/lens/dashboard.html`, replacing the last one, print that path, and
open it with the program `BROWSER` names or else the system's default
browser. It SHALL write nothing to the folder it was started in. On macOS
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
