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
- **WHEN** the table prices `claude-opus-5` but not `claude-opus-5-6`, and a request's model is `claude-opus-5-6`
- **THEN** the request is unpriced, never at the `claude-opus-5` rates

#### Scenario: Dearer variant
- **WHEN** a request's model is `gpt-5.4-pro` and the table prices `gpt-5.4` but not `gpt-5.4-pro`
- **THEN** the request is unpriced, never at the `gpt-5.4` rates

#### Scenario: 1-hour cache writes
- **WHEN** a Claude request's `cache_creation` holds 1,000 `ephemeral_1h_input_tokens` and 200 `ephemeral_5m_input_tokens`
- **THEN** the 1,000 tokens use the 1-hour rate and the 200 the 5-minute rate
