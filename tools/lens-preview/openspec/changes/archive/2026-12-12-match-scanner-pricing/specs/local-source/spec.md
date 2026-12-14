# Spec Delta

## ADDED Requirements

### Requirement: Service tiers multiply the price
A Claude request with `speed: "fast"`, or a Codex request after a
`thread_settings_applied` naming `priority` or `fast`, `flex` or
`ultrafast`, SHALL cost its standard price times the model's multiplier for
that tier, as session-scanner's vendored overrides give it. A tier with no
multiplier for the model SHALL leave the request unpriced.

Covered by: `tiers_multiply_only_where_known` (src/pricing.rs), `codex_service_tier_multiplies_the_price` (src/local/tests.rs).

#### Scenario: Codex priority tier
- **WHEN** a `gpt-5.5` request with 100,000 fresh input tokens follows a `thread_settings_applied` with `service_tier` `priority`
- **THEN** it costs $1.25, 2.5 times the standard $0.50

#### Scenario: Claude fast mode
- **WHEN** a `claude-opus-4-6` request with 1,000,000 input tokens has `speed` `fast`
- **THEN** it costs $30, six times the standard $5

## MODIFIED Requirements

### Requirement: Unknown prices stay unpriced
A request SHALL have no rate, never a zero rate, when its model matches no
entry, its tier has no multiplier, or, for Claude, its `cache_creation`
split doesn't add up to its cache write or its `service_tier` isn't
`standard`. A write with no `cache_creation` SHALL be a 5-minute write.
Totals SHALL leave an unpriced request out, and its day and session SHALL
read as partial in USD mode.

Covered by: `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: New model
- **WHEN** a local session's only requests use a model with no rate entry
- **THEN** the session shows "unpriced", never "$0.00"

#### Scenario: Write from before 1-hour caching
- **WHEN** a Claude request has 1,000,000 `cache_creation_input_tokens` and no `cache_creation`, on `claude-opus-4-5`
- **THEN** it costs $6.25, the 5-minute write rate

### Requirement: Rates cover both agents
The rate table SHALL hold the published API rates for the Claude and Codex
(OpenAI) models it names. A Codex prompt over 272K input tokens, or a
Sonnet 4.5 prompt over 200K, SHALL pay the model's published long-context
rates for the whole request. A model with no published API rate, such as
`codex-auto`, SHALL have no entry.

Covered by: `prompt_limits_change_the_rate` (src/pricing.rs), `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: Codex priced
- **WHEN** a Codex request's model matches a table entry
- **THEN** the request is priced from that entry, the same as a Claude request

#### Scenario: Long Codex prompt
- **WHEN** a `gpt-6.1-sol` request has 300,000 fresh input tokens
- **THEN** it is priced at the long-context input rate, $4 per million, not left unpriced

#### Scenario: Long Sonnet 4.5 prompt
- **WHEN** a `claude-sonnet-4-5` request has 250,000 fresh input tokens
- **THEN** it costs $1.50, all of it at $6 per million

### Requirement: Codex token parts
For a Codex request, Cache read SHALL be `cached_input_tokens`, Cache write
`cache_write_input_tokens`, Fresh input `input_tokens` minus both, and
Output `output_tokens`, which already includes reasoning. The session SHALL
be marked incomplete when `input_tokens + output_tokens` differs from
`total_tokens`, or a cache write is above 0, since OpenAI publishes no
cache-write rate.

Covered by: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

#### Scenario: Totals disagree
- **WHEN** a usage record's `input_tokens + output_tokens` differs from its `total_tokens`
- **THEN** its session reads as partial, and its tokens still count

#### Scenario: Cache write present
- **WHEN** a usage record has 1,000 `input_tokens`, 200 `cached_input_tokens` and 500 `cache_write_input_tokens`
- **THEN** it counts 300 fresh, 200 cache read and 500 cache write, is unpriced, and its session reads as partial
