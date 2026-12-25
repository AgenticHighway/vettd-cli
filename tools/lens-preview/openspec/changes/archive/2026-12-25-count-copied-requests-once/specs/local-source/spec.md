## MODIFIED Requirements

### Requirement: Claude requests are counted once
A Claude request SHALL be one `message.id` with its `requestId` across all
Claude files, as ccusage counts them. Without a `requestId`, a `msg_` or
`resp_` id SHALL be one request, and any other id one per timestamp, across
all files too. Its usage and model SHALL come from its line with the most
tokens in all, then the one giving speed or a cache-write split, then the
earliest; never summed.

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

#### Scenario: Copied with no request id
- **WHEN** two session files hold the same `msg_` id, or the same other id at the same timestamp, and no line has a `requestId`
- **THEN** it counts once
