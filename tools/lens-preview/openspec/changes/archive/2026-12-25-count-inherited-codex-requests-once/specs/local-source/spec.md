# Spec Delta

## ADDED Requirements

### Requirement: A request copied from a sibling subagent counts once
A subagent's leading `token_count` request SHALL be skipped when it stands
before the line its header gives in `subagent_history_start_ordinal`, was
written within a second of its start, and equals a request logged by then in
a log with the same first ancestor. Where the original is gone, the oldest
copy SHALL count.

Covered by: `codex_request_copied_from_a_sibling_subagent_counts_once`,
`codex_copies_with_no_original_are_counted_as_left_out` (src/local/tests.rs).

#### Scenario: Second reviewer
- **WHEN** a main thread has one request, a reviewer beside it has one, and a second reviewer's log opens with the first reviewer's
- **THEN** two requests count, not three

### Requirement: A subagent's own work always counts
A request on or after the line in `subagent_history_start_ordinal` SHALL
never be skipped as a copy, however close to the start it is. That line alone
SHALL NOT make an earlier request a copy: a log Codex rewrote to its newer
form gives its whole length there.

Covered by: `codex_subagent_work_near_its_start_still_counts`
(src/local/tests.rs).

#### Scenario: Work right after a copy
- **WHEN** a subagent's log opens with a copied request and logs its own 0.4 seconds later
- **THEN** its own request counts

#### Scenario: Rewritten log
- **WHEN** the line given is the log's length and a request was logged nine seconds after its start
- **THEN** that request counts

## MODIFIED Requirements

### Requirement: Codex replayed history counts once
A rollout read from `token_count` events that was forked (`forked_from_id`)
or spawned from another thread SHALL skip the leading requests that equal
its parent's, in order, up to its start, which is its header line's time.
When even the first differs, it SHALL skip a burst of requests written
within a second of each other at its start instead.

#### Scenario: Fork replays two requests
- **WHEN** a fork's first two `token_count` requests equal its parent's first two before the fork, and its third differs
- **THEN** only its third counts as its own

#### Scenario: Rewritten copy
- **WHEN** a spawned subagent's first requests match none of its parent's but were written within a second of each other at its start
- **THEN** those requests are skipped and the ones after count
