# Spec Delta

## ADDED Requirements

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
Each Codex model since September 2025 SHALL be priced at its own published
rate, or read as unpriced when OpenAI published none.

Covered by: `older_codex_models_are_priced_or_say_unpriced`
(src/local/tests.rs).

#### Scenario: Model with no published price
- **WHEN** a packed log from November 2025 uses `gpt-5-codex-mini`
- **THEN** its requests count and read as unpriced, never at `gpt-5-codex`'s rate

## MODIFIED Requirements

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
