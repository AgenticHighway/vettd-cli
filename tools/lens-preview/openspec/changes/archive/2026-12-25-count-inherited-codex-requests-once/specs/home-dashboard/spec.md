# Spec Delta

## ADDED Requirements

### Requirement: Home and History say what the figures leave out
On local data, Home SHALL have a plain row per agent for the period's requests
with no price, which also put "≥" before its dollars, and one for those not
counted because they may be copies and no log Lens read has the original. History's
title SHALL count the latter over every log. With none, neither SHALL say anything.

Covered by: `requests_without_a_price_or_an_original_are_named`
(src/local/tests.rs), `what_the_figures_leave_out_is_whole_at_80_columns`
(src/tests/readability.rs).

#### Scenario: Both
- **WHEN** 2 of the week's Codex requests have no price and 40 may be copies
- **THEN** Home's dollars start with "≥", and its rows say "Codex: 2 requests unpriced" and "Codex: 40 not counted, copies?"

## MODIFIED Requirements

### Requirement: Answer line
Home's answer line SHALL read: sessions · requests · tokens · USD, for
every session from the selected source in the period. The USD figure SHALL
be labelled "priced" on the fixture and "API-equivalent" on local data. With
no local sessions, it SHALL read "No sessions in the last 7 days".

Covered by: `home_dashboard_shows_usage_before_findings_at_80x24`
(src/tests/render.rs), `local_dollars_are_api_equivalent` and
`no_sessions_still_answers` (src/local/tests.rs).

#### Scenario: Default corpus
- **WHEN** Home is shown with the default corpus
- **THEN** the answer starts "12 sessions" and contains "$12.36 priced"

#### Scenario: Local dollars
- **WHEN** Home is shown with `--source local`
- **THEN** the dollar figure is followed by "API-equivalent"

#### Scenario: A request with no price
- **WHEN** a local session of the week has a request with no price
- **THEN** the dollar figure starts with "≥"

#### Scenario: No local sessions
- **WHEN** Home is shown with `--source local`, a log folder was found, and no session is in the period
- **THEN** the answer reads "No sessions in the last 7 days", a finding "Older sessions are in History" opens History, and the preview keeps running
