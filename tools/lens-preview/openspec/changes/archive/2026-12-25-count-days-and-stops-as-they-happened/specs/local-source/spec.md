# Spec Delta

## MODIFIED Requirements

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

### Requirement: Requests count on their own day
Each request SHALL count on the day of its own timestamp, not the day its
session started. A session with requests on several days SHALL appear on
each of those days, and SHALL count once in Home's session total. Requests
before the period SHALL NOT count.

#### Scenario: Session past midnight
- **WHEN** a session has 3 requests on Nov 17 and 2 on Nov 18
- **THEN** Nov 17 shows it with 3 requests, Nov 18 with 2, and Home counts 1 session

### Requirement: Limit hits from logs
On local data, limit hits SHALL be counted per agent over the last 28 days
and across all its files. Claude: requests rejected with `rateLimitType`
`five_hour`, or one that starts with `seven_day`. Codex: turns that ended
with `usage_limit_exceeded`. A rejected line that names several limits SHALL
count for the one that resets last.

#### Scenario: Weekly limit
- **WHEN** Claude rejects a request for its `seven_day` limit
- **THEN** it counts as a Claude limit hit

## ADDED Requirements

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
