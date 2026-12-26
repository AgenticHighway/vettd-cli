# local-source Specification

## Purpose
Where the Lens preview's data comes from: the person's own local Claude
Code and Codex logs, read offline and read-only, or, for tests and
development only, the synthetic fixture.

## Requirements

### Requirement: Source selection
The preview SHALL accept `--source <name>`, where the name is `local` or
`fixture`. With no `--source`, it SHALL use `local`, unless `--corpus` is
given, which SHALL pick `fixture`. An unknown name SHALL be rejected with a
message on stderr naming the valid sources, nothing on stdout, and a
non-zero exit.

Covered by: `local_logs_are_the_default_source` (src/tests/corpus.rs).

#### Scenario: Local logs by default
- **WHEN** the preview runs with `--json` and no `--source` or `--corpus`
- **THEN** the export's `source` field is `"local"`

#### Scenario: Fixture on request
- **WHEN** the preview runs with `--json --source fixture`, or with `--corpus default` and no `--source`
- **THEN** the export's `source` field is `"fixture"` and every existing fixture figure is unchanged

#### Scenario: Unknown source
- **WHEN** the preview runs with `--source cloud`
- **THEN** stderr names `fixture` and `local`, stdout is empty, and the exit status is non-zero

### Requirement: Source and corpus don't mix
`--corpus` SHALL be accepted only with the fixture. `--source local`
together with any `--corpus` SHALL be rejected with a message on stderr,
nothing on stdout, and a non-zero exit.

#### Scenario: Local with a corpus
- **WHEN** the preview runs with `--source local --corpus stress`
- **THEN** stderr says `--corpus` needs `--source fixture`, stdout is empty, and the exit status is non-zero

### Requirement: Local period
With `--source local`, the period SHALL be the 7 days ending on the day the
run starts, and "now" SHALL be the system clock, read once. A day SHALL be
one in the computer's time zone, or the one `TZ` names, at that date's own
offset. Each day label SHALL carry its own month, and days SHALL sort by
date.

#### Scenario: Period across a month end
- **WHEN** the run starts on Dec 2
- **THEN** the daily view lists Nov 26 through Dec 2 in date order, each label naming its month

#### Scenario: Evening west of UTC
- **WHEN** the time zone is America/New_York and a request is stamped 01:30 UTC on Nov 25
- **THEN** it counts on Nov 24, on the screen, in the export and on the page

#### Scenario: Clocks change
- **WHEN** a time zone's clocks go back on Nov 1 and requests are made at 11:30 PM on Oct 31 and on Nov 1
- **THEN** each counts on its own date

### Requirement: Files outside the history span are skipped
For the dashboard, log files last modified more than 28 days before the run
SHALL NOT be opened. Files modified within 28 days SHALL be read for limit
hits. Only requests in the 7-day period SHALL count towards usage. History's
read, which opens every log file whatever its age, SHALL NOT change any
dashboard figure or the export.

#### Scenario: Old and recent files
- **WHEN** one file was last modified 30 days ago and another 20 days ago, with no request in the period
- **THEN** the dashboard doesn't use the first, the second's limit hits count, and neither adds usage

#### Scenario: Old file listed only in History
- **WHEN** a file last modified 30 days ago holds a session
- **THEN** History lists that session, and Home's session count, usage and limit hits are the same as without that file

### Requirement: Old Codex readings feed no window
Where one read of every file serves both the dashboard and History
(`--json --history`), Codex rate-limit readings older than 28 days SHALL NOT
feed the dashboard's windows.

Covered by: `week_leaves_out_readings_older_than_its_files`
(src/local/tests.rs).

#### Scenario: Old Codex reading
- **WHEN** one read of every file finds a Codex rate-limit reading from 30 days ago and none newer
- **THEN** the dashboard shows no Codex window from it

### Requirement: Startup reads recent files in full
With `--source local`, the preview SHALL read every log file modified in the
last 28 days before it draws the first screen or prints the export, and SHALL
print "Reading local logs…" on stderr before it starts reading. Files older
than 28 days SHALL be read only for History, after the first screen is
drawn, never with plain `--json`.

Covered by: `local_export_says_it_is_reading_on_stderr` (tests/startup.rs);
timing is not tested.

#### Scenario: Large recent history
- **WHEN** `--source local --json` runs over a large recent history
- **THEN** "Reading local logs…" is on stderr before the export is on stdout, and the export is complete. No time limit is set

#### Scenario: Old files don't slow the export
- **WHEN** `--source local --json` runs where most log files are older than 28 days
- **THEN** no file older than 28 days is opened

### Requirement: The history export reads each file once
With `--json --history`, `--html` or `--open`, every log file SHALL be read
once, before printing, and both the dashboard and History SHALL come from
that read.

Covered by: `json_history_reads_each_log_file_once` (tests/binary.rs);
`one_read_gives_what_two_reads_gave` (src/local/tests.rs).

#### Scenario: History export reads every file
- **WHEN** `--source local --json --history` runs where a session's only file is 90 days old
- **THEN** that session is in `history[]`, and the other export fields are the same as plain `--json`

#### Scenario: History export reads each file once
- **WHEN** `VETTD_LENS_TIMING=1` and `--source local --json --history` runs
- **THEN** stderr has one "found" line per agent, not one for the dashboard and another for History

### Requirement: Requests count on their own day
Each request SHALL count on the day of its own timestamp, not the day its
session started. A session with requests on several days SHALL appear on
each of those days, and SHALL count once in Home's session total. Requests
before the period SHALL NOT count.

#### Scenario: Session past midnight
- **WHEN** a session has 3 requests on Nov 17 and 2 on Nov 18
- **THEN** Nov 17 shows it with 3 requests, Nov 18 with 2, and Home counts 1 session

### Requirement: Where local logs are read
Local data SHALL be read from `~/.claude/projects/*/*.jsonl` with every
`*.jsonl` at any depth under each session's `subagents/` folder, which
holds workflow agents too, and from `~/.codex/sessions/**/*.jsonl` and
`~/.codex/archived_sessions/*.jsonl`. A Codex log found in both SHALL
count once, by `session_meta.payload.id`. `CLAUDE_CONFIG_DIR` and
`CODEX_HOME`, when set, SHALL replace `~/.claude` and `~/.codex`. A missing
directory SHALL give that agent no sessions and a note on stderr.

#### Scenario: No Codex directory
- **WHEN** `--source local` runs and the Codex sessions directory doesn't exist
- **THEN** stderr says which directory was not found, Claude sessions still load, and the exit status is zero

#### Scenario: Archived session
- **WHEN** a Codex session in the period was moved to `archived_sessions/`
- **THEN** its requests still count, once

#### Scenario: Workflow agent transcript
- **WHEN** a session has a transcript under `subagents/workflows/<run>/` holding one request copied from the session's own file and two of its own
- **THEN** the session counts three requests

### Requirement: Help says where logs are read
`--help` SHALL list the Claude and Codex log folders, the variables that
replace them and the relay file, so a person whose logs weren't found can
see where Lens looked. Home SHALL name a missing folder too, since the
screen covers stderr.

#### Scenario: Help lists the folders
- **WHEN** `--help` runs
- **THEN** it names `~/.claude/projects`, `~/.codex/sessions`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and the relay file

### Requirement: Claude requests are counted once
A Claude request SHALL be one `message.id` with its `requestId` across all
Claude files, as ccusage counts them. Without a `requestId`, a `msg_` or
`resp_` id SHALL be one request per session, and any other id one per
session and timestamp. Its usage and model SHALL come from its line with
the most tokens in all, then the one giving speed or a cache-write split,
then the earliest; never summed.

#### Scenario: Streamed request over three lines
- **WHEN** one `requestId` and message id appear on three assistant lines with output tokens 4, 310 and 4
- **THEN** it counts as one request with 310 output tokens

#### Scenario: One request id, two messages
- **WHEN** two assistant lines share a `requestId` but have different message ids
- **THEN** they count as two requests

#### Scenario: Model from the counted line
- **WHEN** one request's lines name two models and the second line has more tokens
- **THEN** the request uses the second line's model and usage

#### Scenario: Copied into a resumed session
- **WHEN** the same `requestId` appears in two session files
- **THEN** it counts once, in the session whose file has the earliest line for it

### Requirement: A copy with no request id counts once
Requests of two sessions that have no `requestId` SHALL be one request when
a line of each has the same `message.id`, timestamp and token counts, since a
resumed or forked session copies lines under its own session id. The same id
alone SHALL NOT join them, since some gateways reuse ids.

Covered by: `copied_request_without_a_request_id_counts_once`,
`streamed_request_copied_twice_counts_once`,
`reused_ids_in_other_sessions_are_other_requests` (src/local/tests.rs).

#### Scenario: Copied with no request id
- **WHEN** a resumed session's file holds an earlier session's line under its own session id, and no line has a `requestId`
- **THEN** the request counts once

#### Scenario: Reused id
- **WHEN** two sessions each hold a line with the same `message.id` and no `requestId`, at different times or with different token counts
- **THEN** they count as two requests

### Requirement: Claude placeholder lines aren't requests
Assistant lines whose model is `<synthetic>`, or that are API error
messages, SHALL NOT count as requests or add usage. They SHALL still be read
for limit hits.

#### Scenario: Rejected request
- **WHEN** a session has a `<synthetic>` API error line carrying a `five_hour` rejection
- **THEN** it adds no request and no tokens, and counts as one Claude limit hit

### Requirement: Claude sessions include subagents
A Claude session SHALL be one top-level session file plus the subagent files
that belong to it. A subagent line SHALL belong to the session its
`sessionId` names when that session's file exists, and to the session folder
it sits in otherwise. A session's workspace SHALL be the last component of
`cwd`.

#### Scenario: Subagent tokens roll up
- **WHEN** a session file has 2 requests and its subagents directory holds a file with 3
- **THEN** Lens shows one Claude session with 5 requests

#### Scenario: Subagent filed under another session
- **WHEN** a subagent file sits in session A's folder but its lines name session B, whose file exists
- **THEN** its requests count in session B

### Requirement: Codex requests from usage records
A Codex request SHALL be one `token_usage_record` line, deduplicated by
`response_id`, using its `usage` tokens. Its model SHALL be the `model` of
the latest `turn_context` at or before it. A thread SHALL count in the
session at the root of its parent chain (`parent_thread_id`, or the
`thread_spawn` parent in `source`), or as its own session when that parent
isn't on disk.

#### Scenario: Subagent thread joins its root
- **WHEN** a subagent rollout names a `parent_thread_id` whose rollout is also on disk
- **THEN** its requests are counted in that root thread's session

### Requirement: Codex requests from token counts
A Codex rollout with no `token_usage_record` line SHALL take its requests
from `token_count` events, as ccusage does: one per event, using
`last_token_usage` when `total_token_usage` moved and the change in
`total_token_usage` otherwise. An event that adds no tokens SHALL be no
request. Cached tokens SHALL be capped at the input they're part of.

#### Scenario: Repeated event
- **WHEN** a rollout without usage records logs the same `token_count` event twice
- **THEN** it counts as one request

#### Scenario: Usage records win
- **WHEN** a rollout has both `token_usage_record` lines and `token_count` events for the same requests
- **THEN** only the usage records are requests

### Requirement: Threads older than usage records keep their first requests
A thread that began before Codex logged usage records and went on after has
both in one file. The `token_count` events before its first record SHALL be
requests too, except in the file of a fork, a subagent or a reverted thread,
which can begin with events of requests that count elsewhere.

Covered by: `codex_thread_older_than_usage_records_keeps_its_first_requests`,
`codex_reads_token_count_events_when_no_usage_records` (src/local/tests.rs).

#### Scenario: Thread older than usage records
- **WHEN** a thread's file holds two `token_count` requests, then a usage record with its own event
- **THEN** it has three requests

### Requirement: Codex replayed history counts once
A leading `token_count` request of a forked log SHALL be skipped when the
source made one before the fork with the same usage and running total, and so
SHALL every request ahead of it. A log is forked when its header has
`forked_from_id` or it holds another thread's header.

Covered by: `codex_forks_and_subagents_skip_replayed_history`,
`codex_rewritten_fork_keeps_its_own_requests` (src/local/tests.rs).

#### Scenario: Fork replays two requests
- **WHEN** a fork's first two `token_count` requests equal its parent's first two before the fork, and its third differs
- **THEN** only its third counts as its own

#### Scenario: Older subagent
- **WHEN** a subagent of a Codex older than 0.136, which could copy unsaid, has a parent and no `forked_from_id`
- **THEN** its log counts as forked from its parent's

#### Scenario: Forked from another subagent
- **WHEN** a subagent's header names its parent, and as `forked_from_id` another subagent whose one request its log opens with
- **THEN** that request counts once

#### Scenario: Total logged again
- **WHEN** a log names where older history is kept (`history_base`), or is a further file after a revert, and opens with the last request and running total of that history
- **THEN** that request counts once

#### Scenario: Two forks with one request
- **WHEN** two forks hold a request with the same usage and running total that their source's log lost, or a second revert logs the first one's total again
- **THEN** that request counts once

#### Scenario: Rewritten fork
- **WHEN** Codex rewrote a fork's log and gave every line one time, and two requests have running totals past the last one the source had
- **THEN** those two count

### Requirement: Requests that may be copies are left out and named
Requests written within a second of each other at the start of a forked log
SHALL be left out when no log Lens read has the originals and the source's
log can't rule a copy out. So SHALL those ahead of the first usage record of a
fork or a further file of Codex 0.154 or later, which logs a record for every
request. Lens SHALL count each once as left out, and likewise a copy whose
original is gone.

Covered by: `codex_requests_that_may_be_copies_are_left_out_and_counted`
(src/local/tests.rs).

#### Scenario: Source that can't rule it out
- **WHEN** the source's log was cut, goes on from another one, or the fork's header names no release that Lens knows
- **THEN** requests at the fork's start that match none of the source's are left out and named; with a whole log and Codex 0.100 or later they count

#### Scenario: Source gone
- **WHEN** a fork's log opens with two requests at its start, the thread it names is in no log, and a third request came 30 seconds later
- **THEN** the third counts, and Lens says that two weren't counted

### Requirement: The request in a reviewer's handover counts once
A subagent's log with no `forked_from_id` that opens with a `compacted` line
and then only `world_state` and `turn_context` lines before its first
`token_count` was handed the state of a subagent beside it. That request SHALL
be skipped when a log with the same first ancestor had it by then. Where the
original is gone, the oldest copy SHALL count.

Covered by: `codex_request_copied_from_a_sibling_subagent_counts_once`,
`codex_subagent_work_near_its_start_still_counts` (src/local/tests.rs).

#### Scenario: Second reviewer
- **WHEN** a main thread has one request, a reviewer beside it has one, and a second reviewer's log opens with the first reviewer's
- **THEN** two requests count, not three

### Requirement: A subagent's own work always counts
The requests of a subagent whose log isn't forked SHALL all count, however
close to its start or like its parent's they are. In any log, a request on or
after the line in `subagent_history_start_ordinal`, or with a usage record,
SHALL count. That line alone SHALL NOT make an earlier request a copy.

Covered by: `codex_subagent_started_afresh_keeps_its_first_requests`,
`codex_subagent_work_near_its_start_still_counts` (src/local/tests.rs).

#### Scenario: Started afresh
- **WHEN** a subagent of Codex 0.150 names a parent and no `forked_from_id`, and makes two requests within two seconds of its start
- **THEN** both count

#### Scenario: Work right after a copy
- **WHEN** a subagent's log opens with a copied request and logs its own 0.4 seconds later
- **THEN** its own request counts

#### Scenario: Rewritten log
- **WHEN** the line given is the log's length and a request was logged nine seconds after its start
- **THEN** that request counts

### Requirement: Codex token parts
For a Codex request, Cache read SHALL be `cached_input_tokens`, Cache write
`cache_write_input_tokens`, Fresh input `input_tokens` minus both, and
Output `output_tokens`, which already includes reasoning. The session SHALL
be marked incomplete when `input_tokens + output_tokens` differs from
`total_tokens`, or a cache write is above 0, since the log doesn't say how
long the write lasts.

Covered by: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

#### Scenario: Totals disagree
- **WHEN** a usage record's `input_tokens + output_tokens` differs from its `total_tokens`
- **THEN** its session reads as partial, and its tokens still count

#### Scenario: Cache write present
- **WHEN** a `gpt-6.2-sol` usage record has 1,000 `input_tokens`, 200 `cached_input_tokens` and 500 `cache_write_input_tokens`
- **THEN** it counts 300 fresh, 200 cache read and 500 cache write, and its session reads as partial

### Requirement: Codex windows from rate_limits
Codex windows SHALL come from `rate_limits.primary` and `secondary` in
`token_count` events. A side with `window_minutes` 300 SHALL be the 5-hour
window, and 10080 the weekly window, whichever side carries it. Null sides
and other lengths SHALL be skipped.

#### Scenario: Sides swapped
- **WHEN** an event carries `window_minutes` 10080 in `primary` and 300 in `secondary`
- **THEN** the 10080 reading goes to the Codex weekly row and the 300 reading to the Codex 5-hour row

### Requirement: Codex readings must be plausible
A Codex `rate_limits` side whose `used_percent` is outside 0 to 1000, or
whose `window_minutes` is too large for a window, SHALL be skipped and
counted like a null side, never shown as a share or used to place a
window.

#### Scenario: Share out of range
- **WHEN** a `token_count` event's 300-minute side reports `used_percent` 5000 or -3
- **THEN** the Codex 5-hour row shows neither, and the side counts as skipped

#### Scenario: Window length too large
- **WHEN** a side reports `window_minutes` 4294967596
- **THEN** it is skipped, not read as a 300-minute window

### Requirement: Codex window readings
A Codex window's current instance SHALL end at the latest `resets_at` and
start `window_minutes` earlier. Its readings SHALL be every event in that
span, across all sessions, in time order. Readings SHALL NOT be grouped by
exact `resets_at`, which drifts by seconds between events.

#### Scenario: Drifting reset time
- **WHEN** two events in the same weekly window report `resets_at` values 16 seconds apart
- **THEN** both are readings of one Codex weekly window

### Requirement: Codex readings never go down within a window
Each reading SHALL be taken as the running maximum of `used_percent` so far
in its window, because concurrent sessions report slightly older figures.
The used share SHALL be the last such value.

#### Scenario: Two sessions out of step
- **WHEN** readings in one window arrive as 30%, then 27% from another session, then 33%
- **THEN** the readings are 30%, 30% and 33%, and the row shows 33% used

### Requirement: A window that has reset says so
When the current instance's reset time is at or before "now", the window
SHALL show "—" for used and pace, and say it reset with no reading since.
It SHALL NOT show the earlier window's share as current.

#### Scenario: Reset since last reading
- **WHEN** the Codex 5-hour window's latest `resets_at` is 40 minutes before now
- **THEN** its row shows "—" for used and pace and says it reset with no reading since

### Requirement: Limit hits from logs
On local data, limit hits SHALL be counted per agent over the last 28 days
and across all its files. Claude: requests rejected with `rateLimitType`
`five_hour`, or one that starts with `seven_day`. Codex: turns that ended
with `usage_limit_exceeded`. A rejected line that names several limits SHALL
count for the one that resets last.

#### Scenario: Weekly limit
- **WHEN** Claude rejects a request for its `seven_day` limit
- **THEN** it counts as a Claude limit hit

### Requirement: A limit stop counts once
Rejections by one limit SHALL be one hit when their reset times are within
an hour of each other, however many requests were tried. When a rejection
gives no reset time, it SHALL belong to the hit before it unless a request
of that agent got through in between. A Codex turn copied into a fork SHALL
count once, at its earliest time.

#### Scenario: Tried again while stopped
- **WHEN** six Claude requests are rejected by the 5-hour limit, all naming the same reset
- **THEN** they count as one limit hit

#### Scenario: Rejection copied into a resumed session
- **WHEN** the same rejected request appears in two Claude session files
- **THEN** it counts as one Claude limit hit

#### Scenario: Codex works again in between
- **WHEN** a Codex turn ends with `usage_limit_exceeded` three times, a request then succeeds, and a later turn ends the same way twice
- **THEN** they count as two Codex limit hits

#### Scenario: Codex thread forked after a stop
- **WHEN** a limit ends a Codex turn, work goes on, and a fork then replays that turn with a later time
- **THEN** it counts as one Codex limit hit

### Requirement: Rates from a dated table
Prices SHALL come from a rate table in the preview's source. Each entry
SHALL give a model's name, its rates for fresh input, cache read, cache
write at each lifetime and output, the date they were checked and where they
were published. An entry SHALL price only the model it names. A release
date, `[1m]` or Google Cloud's `@` version after a name is the same model.

Covered by: `each_model_has_its_own_entry`, `dated_names_find_their_model`.

#### Scenario: Dated name
- **WHEN** the table has entries for `claude-opus-5` and `claude-opus-5-5`, and a request's model is `claude-opus-5-5-20261120`
- **THEN** the request is priced at the `claude-opus-5-5` rates

#### Scenario: Claude 5.6 models
- **WHEN** a request on `claude-opus-5-6` or `claude-sonnet-5-6` has 1,000,000 output tokens and nothing else
- **THEN** it costs $20 on Opus 5.6 and $10 on Sonnet 5.6

#### Scenario: Newer version
- **WHEN** the table prices `claude-opus-5` but not `claude-opus-5-7`, and a request's model is `claude-opus-5-7`
- **THEN** the request is unpriced, never at the `claude-opus-5` rates

#### Scenario: Name nobody published a price for
- **WHEN** a request's model is `gpt-5.3-codex-spark` and the table prices `gpt-5.3-codex`
- **THEN** the request is unpriced, never at the `gpt-5.3-codex` rates

#### Scenario: 1-hour cache writes
- **WHEN** a Claude request's `cache_creation` holds 1,000 `ephemeral_1h_input_tokens` and 200 `ephemeral_5m_input_tokens`
- **THEN** the 1,000 tokens use the 1-hour rate and the 200 the 5-minute rate

### Requirement: Unknown prices stay unpriced
A request SHALL have no rate, never zero, when the table has no entry for
its model, its tier or prompt length has no published price, it uses a part
with none, or, for Claude, its cache split doesn't match its write or its
`service_tier` isn't `standard`. An unsplit write SHALL be a 5-minute write.
Totals SHALL leave these out; their day and session read as partial.

Covered by: `unlisted_names_stay_unpriced`, `unpublished_parts_are_unpriced`.

#### Scenario: New model
- **WHEN** a local session's only requests use a model with no rate entry
- **THEN** the session shows "unpriced", never "$0.00"

#### Scenario: Write from before 1-hour caching
- **WHEN** a Claude request has 1,000,000 `cache_creation_input_tokens` and no `cache_creation`, on `claude-opus-4-5`
- **THEN** it costs $6.25, the 5-minute write rate

#### Scenario: Unlisted variant
- **WHEN** a Codex request uses `gpt-5-codex-mini`, which has no entry of its own
- **THEN** it is unpriced, never priced as `gpt-5`

#### Scenario: Long prompt in a tier that prints no long price
- **WHEN** a `gpt-5.5` request has 300,000 input tokens at the fast tier
- **THEN** it is unpriced, since OpenAI prints no fast price for `gpt-5.5` over 272K

#### Scenario: Long prompt before the tier took them
- **WHEN** a `gpt-5.6-sol` request on August 4, 2026 has 300,000 input tokens at the fast tier
- **THEN** it is unpriced, since fast mode took that model's long prompts from August 5

### Requirement: Rates cover both agents
The rate table SHALL hold the published API rates for the Claude and Codex
(OpenAI) models it names. A Codex prompt over 272K input tokens, or a
Sonnet 4.5 or 4 prompt over 200K, SHALL pay the model's published long-context
rates for the whole request. A model with no published API rate, such as
`codex-auto`, SHALL have no entry.

Covered by: `prompt_limits_change_the_rate` (src/pricing.rs), `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: Codex priced
- **WHEN** a Codex request's model matches a table entry
- **THEN** the request is priced from that entry, the same as a Claude request

#### Scenario: Long Codex prompt
- **WHEN** a `gpt-6.1-sol` request has 300,000 fresh input tokens
- **THEN** it is priced at the long-context input rate, $4 per million, not left unpriced

#### Scenario: Long Sonnet 4.5 prompt
- **WHEN** a `claude-sonnet-4-5` request has 250,000 fresh input tokens
- **THEN** it costs $1.50, all of it at $6 per million

### Requirement: Rates come from the model's maker
A model's rates SHALL come from a page its maker publishes, and the entry
SHALL name that page. A model that has left the pricing page SHALL keep the
price its maker still prints elsewhere, such as on the model's own page. One
with no such page SHALL have no entry. A tier's multiple or long-prompt rate
its maker no longer prints SHALL name its source in `src/pricing.rs`.

Covered by: `models_pay_the_published_rates` (src/pricing.rs).

#### Scenario: Shut-down model
- **WHEN** a request's model is `gpt-5.1-codex-mini`, which OpenAI's pricing page no longer lists
- **THEN** it is priced at $0.25 input, $0.025 cached input and $2 output per million, from the model's own page

### Requirement: Published prices are checked outside Lens
A check outside Lens SHALL compare Lens's prices with both makers' pricing
pages and name each price that changed, model that is new or gone, and price
table, name note, footnote or promotion it doesn't know. It SHALL NOT change
a price.

Covered by: `saved_pages_match_the_table`, `a_changed_new_or_removed_price_is_named`, `a_price_outside_the_known_tables_is_named`, `prompt_limits_are_the_pages` (src/pricing/published.rs).

#### Scenario: Price changed
- **WHEN** Anthropic's page prints $1.10 input for Claude Haiku 4.5 and Lens charges $1
- **THEN** the check fails and names `claude-haiku-4-5`, the input price, $1.1 and $1

#### Scenario: Price somewhere new
- **WHEN** a page prints a model's price in a table the check doesn't know
- **THEN** the check fails and names the table's heading and columns

### Requirement: A pricing page that can't be read fails the check
When a maker's pricing page can't be downloaded or read, the price check
SHALL fail, and SHALL still compare the other maker's page.

Covered by: `an_unreadable_page_never_passes`, `one_page_that_fails_does_not_hide_the_other` (src/pricing/published.rs).

#### Scenario: Page not readable
- **WHEN** OpenAI's page comes back as an error page, or without one of its price tables
- **THEN** the check fails, says none of OpenAI's prices were compared, and still compares Anthropic's

### Requirement: A request pays the price of its own day
Where a maker has changed a model's price, the table SHALL hold each price
with when it ended, and a request SHALL pay the one in force at its own
time. A change dated without an hour SHALL apply from midnight Pacific time
that day, the zone OpenAI names where it gives one. An end published ahead
of time SHALL be in the table from the start.

Covered by: `a_price_change_leaves_earlier_requests_alone` (src/pricing.rs), `requests_pay_the_price_of_their_own_day` (src/local/tests.rs).

#### Scenario: Price cut
- **WHEN** a `claude-sonnet-5-5` request on October 6, 2026 and another on October 7 each read 1,000,000 cached tokens
- **THEN** the first costs $0.20 and the second $0.10

#### Scenario: Promotion over
- **WHEN** a `gpt-5.6-sol` request at 07:59 UTC on December 1, 2026, still November 30 in Pacific time, and another at 08:00 each have 100,000 fresh input tokens
- **THEN** the first costs $0.40 and the second $0.50

#### Scenario: End known in advance
- **WHEN** a `gpt-6.2-sol` ultrafast request is made on March 2, 2027
- **THEN** it costs 6x standard, not the promotion's 3x

### Requirement: US-only Claude requests cost more
A Claude request whose `usage.inference_geo` is `us` SHALL cost 1.1 times
its price, on every part, as Claude's pricing page says. Any other value
SHALL change nothing.

Covered by: `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: US-only request
- **WHEN** a `claude-opus-5-6` request with 1,000,000 input tokens has `inference_geo` `us`
- **THEN** it costs $4.40, not $4

### Requirement: Codex cache writes take the 30-minute rate
OpenAI prices a cache write by its lifetime, 30 minutes unless a request
asks for 12 hours, and Codex logs don't say which. On a model with a
cache-write price, a Codex cache write SHALL pay the 30-minute rate, the
cheaper of the two, so the partial session's cost is a minimum.

Covered by: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

#### Scenario: Cache write on GPT-6.2 Sol
- **WHEN** a `gpt-6.2-sol` request writes 100,000 tokens to the cache
- **THEN** those tokens cost $0.25, and the session reads as partial

### Requirement: Dollars are labelled API-equivalent
On local data, every dollar figure SHALL be labelled "API-equivalent",
never "priced" or "spent", because the person may pay through a plan rather
than per token. The fixture's labels SHALL stay as they are.

#### Scenario: Home on local data
- **WHEN** a session view is shown with `--source local` for a session with priced requests
- **THEN** its dollar figure is followed by "API-equivalent"

### Requirement: Session titles in the TUI
On local data, a session's name SHALL be its latest title: Claude's latest
`custom-title` or `ai-title` line, or the Codex `session_index.jsonl` entry
for its root thread with the latest `updated_at`. A session with no title
SHALL be named by its start time. Titles SHALL appear only in the TUI.

#### Scenario: Renamed session
- **WHEN** a Claude session has an `ai-title` line and two later `custom-title` lines
- **THEN** its row shows the last `custom-title`

#### Scenario: No title
- **WHEN** a Codex root thread has no `session_index.jsonl` entry
- **THEN** its session is named by its start time, such as "09:12"

### Requirement: Token sources estimated from block sizes
On local data, each request's context growth SHALL be split across the
blocks added since the previous request, in proportion to their characters,
and bucketed by tool or attachment type. Reasoning and output SHALL NOT be
sources. The shares SHALL be rounded to basis points that sum to 10,000.

#### Scenario: Two blocks share the growth
- **WHEN** a request's context grew by 1,000 tokens after a 3,000-character Read result and a 1,000-character Bash result
- **THEN** File reads gets an estimated 750 tokens and Shell output 250

### Requirement: Claude token buckets
Claude Read, Grep and Glob results SHALL count as File reads, Bash and
PowerShell as Shell output, `mcp__*` as MCP tools, `Skill` results and the
`invoked_skills` and `skill_listing` attachments as Skills, `instructions`
and `file` attachments as Instructions and files, `hook_additional_context`
as Hooks, user text as Prompts and replies, and other tools as Other tools.

#### Scenario: Hook context counted
- **WHEN** a request follows a `hook_additional_context` attachment
- **THEN** part of its growth is estimated under Hooks

### Requirement: Codex token buckets
Codex `exec` and `js` output SHALL count as Tool output, developer messages
and base instructions as Instructions and files, user messages as Prompts
and replies, and agent tools as Other tools. `exec` output SHALL NOT be
split further, because that needs the command text.

#### Scenario: exec stays one bucket
- **WHEN** a Codex session's tool output is all `exec`
- **THEN** its estimate shows one Tool output share, not File reads or Shell output

### Requirement: Unverified context is not counted
Claude attachment types not known to reach the model SHALL NOT be counted:
`prompt_snapshot`, `deferred_tools_*`, `hook_success`, and reminders. The
Token detail view SHALL list them as "not counted (unverified)", with the
estimate method.

#### Scenario: Snapshot left out
- **WHEN** a session holds a `prompt_snapshot` attachment
- **THEN** it adds nothing to any bucket, and Token detail lists `prompt_snapshot` as not counted (unverified)

### Requirement: Estimated figures say so
Every figure derived rather than read from a log field SHALL carry the word
"estimated" wherever it is shown: token-source shares, Codex skill uses and
Codex copy classes. A read figure SHALL NOT carry it.

#### Scenario: Token detail on local data
- **WHEN** Token detail is opened with `--source local`
- **THEN** each source share is marked "estimated", while the four token parts read from usage are not

### Requirement: Skills and MCP tools used
On local data, a session's component rows SHALL list the skills and MCP
servers it used, with counts. Claude skill uses SHALL come from `Skill` calls
and `invoked_skills` entries, once per request. Codex skill uses SHALL be
`exec` reads of a `SKILL.md` path, labelled "estimated". The rows SHALL NOT
link to the synthetic inventory.

#### Scenario: Claude skill counted once
- **WHEN** one Claude request has a `Skill` call and an `invoked_skills` entry for the same skill
- **THEN** the session lists that skill with 1 use

#### Scenario: Codex skill estimated
- **WHEN** a Codex `exec` call reads `.agents/skills/lint-guide/SKILL.md`
- **THEN** the session lists lint-guide with 1 use, marked "estimated"

### Requirement: Which copy ran
For Codex skill uses, the copy SHALL be shown as the path class of the
`SKILL.md` read (user, workspace, plugin, other), marked "estimated". For
Claude skill uses, the copy SHALL read "unknown", because no log records
it. No version or artifact identity SHALL be shown for either.

#### Scenario: Claude copy unknown
- **WHEN** a Claude session used a skill through the `Skill` tool
- **THEN** its copy reads "unknown", never a path, version or hash

### Requirement: Unverified fields are not used
Fields whose meaning is unverified SHALL NOT feed any figure: Codex
`cloud_skills.usage` and `allocation`, and `rate_limit_reached_type`.

#### Scenario: cloud_skills present
- **WHEN** a Codex log holds `world_state.state.cloud_skills.usage`
- **THEN** no skill-use count changes because of it

### Requirement: Unreadable input is partial
A session SHALL be marked incomplete when any of its lines fails to parse,
its last line is cut off, or a request it holds lacks usage. Its readable
requests SHALL still count. No such line SHALL stop the preview.

#### Scenario: File still being written
- **WHEN** a session file's last line is a truncated JSON object
- **THEN** the session reads as partial, and its earlier requests are counted

### Requirement: Offline and read-only
With `--source local`, the preview SHALL open log files for reading only,
SHALL write no file except the page `--open` saves, and SHALL make no
network connection. For that page alone it SHALL run git to ask whether files
the sessions edited are committed, in a way that writes nothing in the
repository and fetches nothing.

#### Scenario: No writes or network
- **WHEN** `--source local --json` runs
- **THEN** no file under the Claude or Codex directories changes, no file is created, and no socket is opened

#### Scenario: Asking git
- **WHEN** `--open` runs and the sessions edited files in a repository
- **THEN** nothing in that repository changes, its `.git` folder included

#### Scenario: Saving the page
- **WHEN** `--open` runs
- **THEN** no file under the Claude or Codex directories changes, and the page is the only file created

### Requirement: Export holds aggregates only
A local export SHALL hold only aggregates: per session, its days, workspace
label, agent, incomplete flag and counts of skill and MCP uses, and per
request the day, model and token counts. It SHALL NOT hold prompts,
replies, tool data, titles, skill or MCP server names, paths, folder names,
git, account or plan data, or any session, request or thread ID.

#### Scenario: No identifiers in the export
- **WHEN** `--source local --json` runs on hand-written test logs with known IDs, paths and prompt text
- **THEN** none of those strings appear in stdout

### Requirement: Folder names are never labels
Claude project folder names, which spell out full paths, SHALL NOT be used
as workspace labels or shown anywhere. The workspace label SHALL come only
from the last component of a line's `cwd`.

#### Scenario: Project folder ignored
- **WHEN** a session sits in a project folder named after its full path, and its lines' `cwd` ends in `api`
- **THEN** the workspace label is `api`, and the folder name appears in no screen or export

### Requirement: No real records in the repository
Tests, test data and docs SHALL use only hand-written log lines that mimic
the observed shapes. No line copied from a real local log SHALL be committed.

#### Scenario: Reader tests
- **WHEN** the reader tests run
- **THEN** they read only files under the preview's own test data or inline strings

### Requirement: Log files are read a line at a time
The local readers SHALL read a log file a line at a time, or a batch of about
16 MB of lines at a time for a file of 8 MB or more, and SHALL NOT hold a
whole file's bytes in memory. The Claude reader SHALL hold one parsed line or
batch of a file at most. A batch MAY be parsed on several threads; its lines
SHALL be handed out in file order.

Covered by: `streamed_lines_match_the_whole_file_rules`,
`big_files_parse_in_batches_like_small_ones` (src/local/tests.rs). Peak
memory is measured by hand.

#### Scenario: One very large recent log
- **WHEN** `--source local --json` runs over logs where one recent Claude file is hundreds of megabytes
- **THEN** the export is the same as with a whole-file read, and peak memory stays far below the file's size

#### Scenario: Line endings and blank lines
- **WHEN** a file mixes "\n" and "\r\n" endings and has blank or whitespace-only lines
- **THEN** each JSON line is read once and the blank lines are skipped

#### Scenario: Cut-off last line
- **WHEN** a file's last line is cut off part-way
- **THEN** its earlier lines are read, the cut-off line is skipped, and the session is marked partial

#### Scenario: Unreadable file
- **WHEN** a log file can't be opened
- **THEN** it gives no lines and its session is marked partial

#### Scenario: Big file parsed in batches
- **WHEN** a log file of 8 MB or more is read
- **THEN** it gives the same lines, in the same order, and the same partial flag as reading it one line at a time

### Requirement: Requests in a session are in time order
A session's requests SHALL be listed in time order, by the time that places
each request on a day (for Claude, its earliest line with usage). Requests at the same time SHALL be ordered by request
id for Claude, and in the order they were read (file, then line) for Codex.
The same logs SHALL give the same order on every run.

Covered by: `claude_requests_are_in_time_order_ties_by_request_id` and
`codex_subagent_requests_interleave_by_time` (src/local/tests.rs).

#### Scenario: Same logs, two runs
- **WHEN** `--source local --json` runs twice over the same logs
- **THEN** every session lists its requests in the same order both times

#### Scenario: Requests at the same time
- **WHEN** two Claude requests in a session have the same time, to the second
- **THEN** the one with the smaller request id comes first

#### Scenario: Codex subagent between root requests
- **WHEN** a Codex subagent request falls between two of its root session's requests
- **THEN** it is listed between them, although the subagent's rollout is read after the root's

#### Scenario: Claude request whose first line has no usage
- **WHEN** a Claude request's first line has no usage and a later line does
- **THEN** it is ordered by the later line's time, the same time that places it on a day

### Requirement: Service tiers multiply the price
A Claude request with `speed: "fast"`, or a Codex request after a
`thread_settings_applied` naming `priority` or `fast`, `flex` or
`ultrafast`, SHALL cost its standard price times the model's multiplier for
that tier at that time. A tier with no multiplier for the model SHALL leave
the request unpriced.

Covered by: `tiers_pay_the_published_rates` (src/pricing.rs), `codex_service_tier_multiplies_the_price` (src/local/tests.rs).

#### Scenario: Codex priority tier
- **WHEN** a `gpt-5.5` request with 100,000 fresh input tokens follows a `thread_settings_applied` with `service_tier` `priority`
- **THEN** it costs $1.25, 2.5 times the standard $0.50

#### Scenario: Claude fast mode
- **WHEN** a `claude-opus-4-6` request with 1,000,000 input tokens has `speed` `fast`
- **THEN** it costs $30, six times the standard $5

### Requirement: Claude fast mode pays the published rate
Claude Fable 5.2, Mythos 5.2, Opus 5.6, 5.5 and 5 in fast mode SHALL cost
twice their standard price in every part, cache reads and writes included,
which is the fast-mode price Claude's pricing page publishes for them. A
Claude model with no published fast rate SHALL stay unpriced in fast mode.

Covered by: `claude_fast_mode_pays_the_published_rate` (src/pricing.rs), `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: Claude Opus 5.5 fast mode with a cache write
- **WHEN** a `claude-opus-5-5` request with 1,000,000 input tokens and a 1,000,000-token 1-hour cache write has `speed` `fast`
- **THEN** it costs $24: $8 input at the published fast rate and $16 for the write, twice the fast input rate

#### Scenario: Fast mode with no published rate
- **WHEN** a `claude-sonnet-5-5` request has `speed` `fast`
- **THEN** it is unpriced, never priced at its standard rate

### Requirement: Foundry fast models pay the fast rate
Microsoft Foundry names fast mode in the model, not in `speed`.
`claude-opus-5-5-fast`, `claude-fable-5-2-fast` and
`claude-mythos-5-2-fast` SHALL cost the fast-mode price Claude's pricing
page publishes, once, whether or not the request also has `speed` `fast`.
Any other `-fast` name SHALL stay unpriced.

Covered by: `foundry_fast_names_pay_the_fast_rate_once` (src/pricing.rs).

#### Scenario: Foundry fast model
- **WHEN** a `claude-opus-5-5-fast` request has 1,000,000 input tokens and no `speed`
- **THEN** it costs $8, the published fast rate, not the standard $4

#### Scenario: Fast name and fast marker
- **WHEN** the same request also has `speed` `fast`
- **THEN** it still costs $8, not $16

#### Scenario: Fast name with no published price
- **WHEN** a request's model is `claude-opus-5-6-fast`
- **THEN** it is unpriced, never priced at the `claude-opus-5-6` rates

### Requirement: Timing report on request
With `VETTD_LENS_TIMING` set to anything but empty or `0`, the startup read
and the `--json --history` read SHALL print on stderr, per agent, the files
found and the time to find them, the megabytes read and the time to read
them, the time to join them, and the five slowest files by size and time.
The report SHALL name no file, folder or session. Without the variable
nothing SHALL be added to stderr. History's read under the TUI SHALL NOT
print it.

#### Scenario: Asked for
- **WHEN** `VETTD_LENS_TIMING=1` and `--source local --json` runs
- **THEN** stderr has a "timing:" line per agent with files found, megabytes read and times, and no file name or path

#### Scenario: Not asked for
- **WHEN** the variable is unset
- **THEN** no "timing:" line is printed

### Requirement: Logs that can't be read are named
When a log file exists but can't be opened, the run SHALL print on stderr
how many such files each agent had, and SHALL go on reading the rest. When
an agent's `projects` or `sessions` folder exists but can't be listed, the
run SHALL say so on stderr. Neither SHALL name a file or session.

#### Scenario: One unreadable file
- **WHEN** one Claude session file can't be opened
- **THEN** stderr says "Claude: 1 log file couldn't be read; its requests are left out" and the other sessions are read

### Requirement: Home folder
The home folder SHALL be `USERPROFILE` then `HOME` on Windows, and `HOME`
then `USERPROFILE` elsewhere. An empty or relative value SHALL count as
unset, so logs are never looked for, and the relay never writes, under the
folder Lens was started in.

#### Scenario: No usable home
- **WHEN** `HOME` is empty, `USERPROFILE` is `.` and neither agent's directory variable is set
- **THEN** `--json` finds no sessions and `--relay` writes nothing under the current folder

### Requirement: Base64 data isn't text
When splitting a request's tokens across sources, the `data` of an object
whose `type` is `base64` SHALL NOT count as characters.

#### Scenario: Screenshot in a tool result
- **WHEN** a tool result holds a base64 image of 400,000 characters
- **THEN** only its media type counts towards that tool's characters

### Requirement: Log files are read side by side
The local readers MAY read several log files at once, 8 at most, and only
one of them a file of 8 MB or more. What the files hold SHALL be joined in
one fixed file order, so that every figure is the same as when the files are
read one after another. A failure while reading a file SHALL end the read
with that failure's own message.

Covered by: `files_read_at_once_come_back_in_order` and
`tool_results_find_calls_in_earlier_files` (src/local/tests.rs). Speed is
measured by hand, not tested.

#### Scenario: Tool result in a later file
- **WHEN** a file holds a result for a tool call that only an earlier file holds
- **THEN** the result counts under that call's tool, as it did when files were read in turn

#### Scenario: Later file finishes first
- **WHEN** two files hold the same request and the later one is read sooner
- **THEN** the request still counts once, in the session it would have if they were read in turn

### Requirement: Read files don't pile up in memory
Each file SHALL be joined once every file before it has been, not after the
last one is read. The limit of one parsed line, or one parsed batch, held at
once SHALL apply to each file being read.

Covered by: `files_are_joined_while_others_are_read` (src/local/tests.rs).
Peak memory is measured by hand, not tested.

#### Scenario: Sessions that repeat each other
- **WHEN** many files repeat the same requests
- **THEN** the repeats in the first files are dropped while later files are still being read

### Requirement: Compressed Codex logs are read
A Codex log packed as `*.jsonl.zst` SHALL be read wherever a plain one is,
with the same figures, and unpacking it SHALL write no file.

Covered by: `packed_codex_logs_give_the_same_figures` (src/local/tests.rs),
`packed_codex_logs_are_read_in_place_and_skipped_ones_are_named`
(tests/binary.rs).

#### Scenario: Every log packed
- **WHEN** every Codex log is packed
- **THEN** the export, History and session names are the same as with plain logs

### Requirement: A log in two forms is one log
When a folder holds a Codex log both plain and packed, only the plain one
SHALL be read. A log that Codex packs or unpacks after Lens found it SHALL
still be read.

Covered by: `codex_log_in_both_forms_counts_once`,
`log_packed_after_it_was_found_is_still_read` (src/local/tests.rs).

#### Scenario: Both forms
- **WHEN** a folder holds `rollout-a.jsonl` and an older `rollout-a.jsonl.zst` of the same session
- **THEN** the session counts once, with the plain file's requests

### Requirement: Unpacking is bounded
A compressed log SHALL be unpacked as it is read, and stopped as damaged when
it needs over 8 MB to unpack or unpacks to over 32 MB plus 100 times its
size. A line over 32 MB SHALL be passed over, not held, and its session
marked partial.

Covered by: `huge_line_in_a_packed_log_is_passed_over`,
`packed_log_past_the_limits_is_stopped_and_named` (src/local/tests.rs).

#### Scenario: Small file, huge line
- **WHEN** a few kilobytes unpack to a line of more than 32 MB between two requests
- **THEN** both requests count and the session reads as partial

### Requirement: Long lists and ids in a packed log are passed over
A compressed log's line of more than 250,000 values SHALL be passed over, not
parsed, and its session marked partial. A log whose thread id is over 128
characters SHALL count as an unknown kind. A usage record whose response id is
SHALL NOT count, and its session SHALL be marked partial.

Covered by: `packed_line_of_countless_values_is_passed_over`,
`codex_log_with_an_endless_id_is_named_not_read` (src/local/tests.rs).

#### Scenario: Small file, countless values
- **WHEN** a few kilobytes unpack to one line of millions of tiny values between two requests
- **THEN** both requests count and the session reads as partial

### Requirement: Logs not fully read are counted by why
stderr SHALL say how many Codex files were damaged (reading stopped before
the end; what came before SHALL count, marked partial) and how many of an
unknown kind (another ending after `.jsonl`, or no session inside), and SHALL
name none. Codex's `.tmp` copies and empty plain files SHALL NOT count.

Covered by: `logs_codex_reader_cannot_read_are_counted_by_why`,
`damaged_packed_logs_never_stop_the_read` (src/local/tests.rs).

#### Scenario: Cut-off compressed log
- **WHEN** a compressed log ends part-way
- **THEN** its earlier requests count, its session reads as partial, and stderr says one Codex log file is damaged, cut short or too large

#### Scenario: A form Lens doesn't know
- **WHEN** the Codex folder holds `rollout-a.jsonl.br`
- **THEN** stderr says one Codex log file isn't a kind Lens knows, and the other logs are read

### Requirement: A reverted Codex thread counts both its files
When a Codex thread went on in a second file after a revert, named
`rollout-<time>-<thread>_<file>.jsonl`, both files SHALL count in the one
session, since the second repeats none of the first's requests.

Covered by: `codex_thread_that_went_on_after_a_revert_counts_both_files`
(src/local/tests.rs).

#### Scenario: Revert and go on
- **WHEN** a thread's first file holds one request and its second file another
- **THEN** its session has two requests, and an archived copy of the second file adds none

### Requirement: Older Codex models keep their own price
Each Codex model since GPT-5 SHALL be priced at its own published rate, or
read as unpriced when OpenAI published none.

Covered by: `older_codex_models_are_priced_or_say_unpriced`
(src/local/tests.rs).

#### Scenario: Model with no published price
- **WHEN** a packed log from November 2025 uses `gpt-5-codex-mini`
- **THEN** its requests count and read as unpriced, never at `gpt-5-codex`'s rate
