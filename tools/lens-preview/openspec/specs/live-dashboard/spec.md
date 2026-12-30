# live-dashboard Specification

## Purpose
`--live`: the dashboard page, kept current while Claude Code and Codex work,
and served to this computer only.

## Requirements

### Requirement: One command opens a page that stays current
With `--live`, the preview SHALL serve the dashboard page on this computer,
print its address, open it as `--open` opens its file, and keep running
until the person quits it on the page or stops the program. With `--open`,
`--html`, `--json`, a relay option or synthetic data it SHALL exit with code 2.

Covered by: `a_new_request_shows_up_on_the_open_page`,
`live_is_an_output_of_its_own` (tests/live.rs).

#### Scenario: Two outputs
- **WHEN** the preview runs with `--live --json`
- **THEN** it exits with code 2 and serves nothing

### Requirement: One live Lens at a time
If the same version is already live on the same logs, `--live` SHALL have
that one open its page, and exit with code 0.

Covered by: `a_second_start_opens_the_first_ones_page` (tests/live.rs),
`a_lens_live_on_a_later_port_is_found` (src/serve.rs).

#### Scenario: Started twice
- **WHEN** `--live` runs while the same Lens is live
- **THEN** the first one opens another tab, and the second says so and exits

### Requirement: The live figures are the export's
What the live page shows SHALL be computed from the `history`, `today`,
`limit_hits`, `skipped_logs` and `history_left_out_requests` that
`--json --history` gives for the same logs.

Covered by: `growing_logs_always_match_a_whole_read`,
`a_late_arrival_changes_what_was_read_before`,
`a_log_written_anew_is_read_anew`,
`a_log_packed_or_of_an_unknown_kind_is_followed` (src/local/live/tests.rs).

#### Scenario: A log that grows
- **WHEN** a request is added to any log while the page is open
- **THEN** the page's sessions equal those of `--json --history`, with no reload

### Requirement: A log in use doesn't flicker
Half a line at the end of a log SHALL be left out only until 2 seconds after
the log was last written to or grew. A log that can't be opened SHALL keep its last
figures for one more try.

Covered by: `half_a_line_waits_for_its_other_half`,
`a_log_that_cant_be_read_for_a_moment_keeps_its_figures`,
`a_codex_log_taken_between_its_two_passes_is_read_again`
(src/local/live/tests.rs).

#### Scenario: Read in the middle of a write
- **WHEN** Lens reads a log whose last line is half written
- **THEN** the session isn't marked incomplete, and the request counts once the line is whole

### Requirement: Only what changed is read and sent
After every log has been read once, Lens SHALL read only what a log has gained,
unless the log was written anew or a later line or file changes what its
earlier lines mean. The page SHALL be sent only the sessions that changed.

Covered by: `only_what_a_log_gained_is_read`,
`a_page_is_sent_only_sessions_that_changed` (src/local/live/tests.rs).
`scripts/measure-live.mjs` measures how soon a request shows.

#### Scenario: One request in a long log
- **WHEN** a request is added to a log that was already read
- **THEN** its earlier lines are not read again

### Requirement: Little is read for nobody
Within 20 seconds of the last page being closed or hidden, Lens SHALL look at the
logs only once in 15 minutes, for project-budgets. A page that comes back SHALL wait for a new look at the
logs before it calls its figures live, and no longer than that.

Covered by: `a page in the background is not read for, and catches up`
(tui-tests/tests/live.test.mjs),
`a_page_that_comes_back_gets_an_answer_after_the_next_look` (tests/live.rs).

#### Scenario: The page in the background
- **WHEN** the page is hidden, a request is made, and the page is shown again
- **THEN** it says that it is catching up, then shows the request

### Requirement: The live page answers this computer only
Lens SHALL listen on 127.0.0.1 only. It SHALL refuse a request whose `Host`
isn't the address it opened, or whose `Origin` is any other. It SHALL send no
header that lets another site read an answer.

Covered by: `only_this_computers_own_address_answers`,
`another_host_name_is_refused`, `another_sites_page_is_refused`,
`a_garbled_request_harms_nothing` (tests/live.rs),
`a_request_that_trickles_in_runs_out_of_time` (src/serve.rs),
`scripts/check-no-network.sh` (Linux).

#### Scenario: A web site asks
- **WHEN** a page from another site asks 127.0.0.1 for the figures
- **THEN** Lens refuses, whether the site uses its own name or one that points at 127.0.0.1

### Requirement: Figures need this run's key
Lens SHALL give figures, and stop, only for a request with this run's key: 256
bits from the operating system, new on every start, and passed only in the
address it opens and prints. The page SHALL take the key out of its address.

Covered by: `nothing_is_told_or_done_without_the_key` (tests/live.rs),
`numbers change on the open page, and it says that it is live`,
`it says so when Lens is quit, killed or started again`
(tui-tests/tests/live.test.mjs).

#### Scenario: Another program asks
- **WHEN** a request has no key, or another run's
- **THEN** Lens answers 403 and no figure

#### Scenario: Lens started again
- **WHEN** the new address is put into a tab of an earlier run
- **THEN** the tab loads the page anew and connects

### Requirement: The live page loads nothing else
The page SHALL load nothing but its own figures and run only the scripts Lens
wrote. A name from the logs SHALL stay text. `--live` SHALL write no files but
those project-budgets names.

Covered by: `the_page_runs_its_own_script_and_loads_nothing`,
`a_new_request_shows_up_on_the_open_page` (tests/live.rs), `a name from the
logs stays text everywhere on the live page` (tui-tests/tests/live.test.mjs).

#### Scenario: A folder named like a tag
- **WHEN** a session's folder is named `<img src=x onerror=...>`
- **THEN** the page shows that text and makes no element of it

### Requirement: The page says whether it is live
The page SHALL always say that it is reading, live, looking (when Lens hasn't
got through the logs for 10 seconds) or not live. Live comes with when the
numbers last changed and which sessions made a request in the last 5 minutes;
not live with why, since when, and how to start Lens again.

Covered by: `it says so when Lens is quit, killed or started again`, `it says so
when Lens answers but no longer gets through the logs`
(tui-tests/tests/live.test.mjs).

#### Scenario: Lens stops
- **WHEN** Lens is quit or killed while the page is open
- **THEN** the page says that it isn't live and when its numbers stopped

### Requirement: A change moves nothing the person is using
When figures change, the page SHALL keep the tab, date range, sort order,
filter text, cursor, scroll positions and open session, and SHALL change only what
differs. A sorted table SHALL stay sorted.

Covered by: `nothing the person is using is replaced when numbers change`,
`the place on the page is kept, also behind an open session`, `changed markup
becomes the same as markup drawn afresh` (tui-tests/tests/live.test.mjs).
These run without a screen; a real browser was watched by hand once.

#### Scenario: A new session while one is open
- **WHEN** a session is open in the side panel and a newer one appears
- **THEN** the panel still shows the same session, and the page behind it stays where it was
