## ADDED Requirements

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
