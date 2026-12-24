## ADDED Requirements

### Requirement: Foundry fast models pay the fast rate
Microsoft Foundry names fast mode in the model, not in `speed`.
`claude-opus-5-5-fast` and `claude-fable-5-2-fast` SHALL cost the fast-mode
price Claude's pricing page publishes, once, whether or not the request also
has `speed` `fast`. Any other `-fast` name SHALL stay unpriced.

Covered by: `foundry_fast_names_pay_the_fast_rate_once` and `unlisted_fast_names_stay_unpriced` (src/pricing.rs).

#### Scenario: Foundry fast model
- **WHEN** a `claude-opus-5-5-fast` request has 1,000,000 input tokens and no `speed`
- **THEN** it costs $8, the published fast rate, not the standard $4

#### Scenario: Fast name and fast marker
- **WHEN** the same request also has `speed` `fast`
- **THEN** it still costs $8, not $16

#### Scenario: Fast name with no published price
- **WHEN** a request's model is `claude-opus-5-6-fast`
- **THEN** it is unpriced, never priced at the `claude-opus-5-6` rates

## MODIFIED Requirements

### Requirement: Unknown prices stay unpriced
A request SHALL have no rate, never zero, when its model matches no entry
or names a variant past it (mini, nano, pro, cyber, lite, fast), its tier
has no multiplier, or, for Claude, its cache split doesn't match its write
or its `service_tier` isn't `standard`. An unsplit write SHALL be a 5-minute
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
