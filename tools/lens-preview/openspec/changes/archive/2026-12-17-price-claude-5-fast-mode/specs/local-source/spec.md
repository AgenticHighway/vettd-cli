## ADDED Requirements

### Requirement: Claude fast mode pays the published rate
Claude Fable 5.2, Opus 5.5 and Opus 5 in fast mode SHALL cost twice their
standard price in every part, cache reads and writes included, which is the
fast-mode price Claude's pricing page publishes for them. A Claude model
with no published fast rate SHALL stay unpriced in fast mode.

#### Scenario: Claude Opus 5.5 fast mode with a cache write
- **WHEN** a `claude-opus-5-5` request with 1,000,000 input tokens and a 1,000,000-token 1-hour cache write has `speed` `fast`
- **THEN** it costs $24: $8 input at the published fast rate and $16 for the write, twice the fast input rate

#### Scenario: Fast mode with no published rate
- **WHEN** a `claude-sonnet-5-5` request has `speed` `fast`
- **THEN** it is unpriced, never priced at its standard rate
