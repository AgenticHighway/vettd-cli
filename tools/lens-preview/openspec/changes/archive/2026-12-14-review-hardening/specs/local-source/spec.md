# Spec Delta

## MODIFIED Requirements

### Requirement: Unknown prices stay unpriced
A request SHALL have no rate, never zero, when its model matches no entry
or names a variant past it (mini, nano, pro, cyber, lite), its tier has no
multiplier, or, for Claude, its cache split doesn't match its write or its
`service_tier` isn't `standard`. An unsplit write SHALL be a 5-minute
write. Totals SHALL leave these out; their day and session read as partial.

Covered by: `claude_fast_mode_and_unsplit_writes_are_priced`, `unlisted_variants_stay_unpriced`.

#### Scenario: New model
- **WHEN** a local session's only requests use a model with no rate entry
- **THEN** the session shows "unpriced", never "$0.00"

#### Scenario: Write from before 1-hour caching
- **WHEN** a Claude request has 1,000,000 `cache_creation_input_tokens` and no `cache_creation`, on `claude-opus-4-5`
- **THEN** it costs $6.25, the 5-minute write rate

#### Scenario: Unlisted variant
- **WHEN** a Codex request uses `gpt-5-codex-mini`, which has no entry of its own
- **THEN** it is unpriced, never priced as `gpt-5`
