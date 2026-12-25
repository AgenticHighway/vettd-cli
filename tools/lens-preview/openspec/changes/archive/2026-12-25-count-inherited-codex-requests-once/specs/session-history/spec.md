# Spec Delta

## MODIFIED Requirements

### Requirement: What a History row shows
Each row SHALL show the session's start date (with its month), agent, name,
request count and dollars. On local data the dollar figure SHALL be
API-equivalent and labelled as on the rest of the screen, and a session with
no priced request SHALL read "unpriced", never "$0.00". A session marked
incomplete, or with only some requests priced, SHALL end in "≥". At 80
columns a row SHALL fit the list pane: the name is cut with "…" to fit, and
the date, request count and dollars are never cut.

#### Scenario: Long name at 80 columns
- **WHEN** History is drawn at 80×24 and a session's name is longer than its column
- **THEN** the name ends in "…", and the row's date, requests and dollars are shown in full

#### Scenario: Unpriced session
- **WHEN** a local session's only requests use a model with no rate entry
- **THEN** its History row reads "unpriced" for dollars

#### Scenario: Partly unpriced session
- **WHEN** a local session has a request with a price and one without
- **THEN** its History row ends in "≥"
