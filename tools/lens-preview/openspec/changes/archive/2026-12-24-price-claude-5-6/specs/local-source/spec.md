## MODIFIED Requirements

### Requirement: Rates from a dated table
Prices SHALL come from a rate table in the preview's source. Each entry
SHALL give a model-ID prefix, rates for fresh input, cache read, 5-minute
cache write, 1-hour cache write and output, the date they were checked and
where they were published. A model SHALL use its longest matching prefix,
unless a version number follows that prefix.

#### Scenario: Longest prefix wins
- **WHEN** the table has entries for `claude-opus-5` and `claude-opus-5-5`, and a request's model is `claude-opus-5-5-20261120`
- **THEN** the request is priced at the `claude-opus-5-5` rates

#### Scenario: Newer version
- **WHEN** the table prices `claude-opus-5` but not `claude-opus-5-7`, and a request's model is `claude-opus-5-7`
- **THEN** the request is unpriced, never at the `claude-opus-5` rates

#### Scenario: Dearer variant
- **WHEN** a request's model is `gpt-5.4-pro` and the table prices `gpt-5.4` but not `gpt-5.4-pro`
- **THEN** the request is unpriced, never at the `gpt-5.4` rates

#### Scenario: 1-hour cache writes
- **WHEN** a Claude request's `cache_creation` holds 1,000 `ephemeral_1h_input_tokens` and 200 `ephemeral_5m_input_tokens`
- **THEN** the 1,000 tokens use the 1-hour rate and the 200 the 5-minute rate

### Requirement: Rates cover both agents
The rate table SHALL hold the published API rates for the Claude and Codex
(OpenAI) models it names. A Codex prompt over 272K input tokens, or a
Sonnet 4.5 prompt over 200K, SHALL pay the model's published long-context
rates for the whole request. A model with no published API rate, such as
`codex-auto`, SHALL have no entry.

Covered by: `prompt_limits_change_the_rate` and
`claude_5_6_models_pay_the_published_rates` (src/pricing.rs),
`claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: Claude 5.6 models
- **WHEN** a request on `claude-opus-5-6` or `claude-sonnet-5-6` has 1,000,000 output tokens and nothing else
- **THEN** it costs $20 on Opus 5.6 and $10 on Sonnet 5.6

#### Scenario: Codex priced
- **WHEN** a Codex request's model matches a table entry
- **THEN** the request is priced from that entry, the same as a Claude request

#### Scenario: Long Codex prompt
- **WHEN** a `gpt-6.1-sol` request has 300,000 fresh input tokens
- **THEN** it is priced at the long-context input rate, $4 per million, not left unpriced

#### Scenario: Long Sonnet 4.5 prompt
- **WHEN** a `claude-sonnet-4-5` request has 250,000 fresh input tokens
- **THEN** it costs $1.50, all of it at $6 per million

### Requirement: Claude fast mode pays the published rate
Claude Fable 5.2, Opus 5.6, Opus 5.5 and Opus 5 in fast mode SHALL cost
twice their standard price in every part, cache reads and writes included,
which is the fast-mode price Claude's pricing page publishes for them. A
Claude model with no published fast rate SHALL stay unpriced in fast mode.

Covered by: `claude_fast_mode_pays_the_published_rate` (src/pricing.rs), `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: Claude Opus 5.5 fast mode with a cache write
- **WHEN** a `claude-opus-5-5` request with 1,000,000 input tokens and a 1,000,000-token 1-hour cache write has `speed` `fast`
- **THEN** it costs $24: $8 input at the published fast rate and $16 for the write, twice the fast input rate

#### Scenario: Fast mode with no published rate
- **WHEN** a `claude-sonnet-5-5` request has `speed` `fast`
- **THEN** it is unpriced, never priced at its standard rate
