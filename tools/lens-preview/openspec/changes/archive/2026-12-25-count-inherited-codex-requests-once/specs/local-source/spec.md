# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
