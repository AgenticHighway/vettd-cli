## ADDED Requirements

### Requirement: Rates come from the model's maker
A model's rates SHALL come from a page its maker publishes, and the entry
SHALL name that page. A model that has left the pricing page SHALL keep the
price its maker still prints elsewhere, such as on the model's own page. One
with no such page SHALL have no entry. A tier's multiple or long-prompt rate
its maker no longer prints SHALL name its source in `src/pricing.rs`.

Covered by: `models_pay_the_published_rates` (src/pricing.rs).

#### Scenario: Shut-down model
- **WHEN** a request's model is `gpt-5.1-codex-mini`, which OpenAI's pricing page no longer lists
- **THEN** it is priced at $0.25 input, $0.025 cached input and $2 output per million, from the model's own page

### Requirement: A request pays the price of its own day
Where a maker has changed a model's price, the table SHALL hold each price
with when it ended, and a request SHALL pay the one in force at its own
time. A change dated without an hour SHALL apply from midnight Pacific time
that day, the zone OpenAI names where it gives one. An end published ahead
of time SHALL be in the table from the start.

Covered by: `a_price_change_leaves_earlier_requests_alone` (src/pricing.rs), `requests_pay_the_price_of_their_own_day` (src/local/tests.rs).

#### Scenario: Price cut
- **WHEN** a `claude-sonnet-5-5` request on October 6, 2026 and another on October 7 each read 1,000,000 cached tokens
- **THEN** the first costs $0.20 and the second $0.10

#### Scenario: Promotion over
- **WHEN** a `gpt-5.6-sol` request at 07:59 UTC on December 1, 2026, still November 30 in Pacific time, and another at 08:00 each have 100,000 fresh input tokens
- **THEN** the first costs $0.40 and the second $0.50

#### Scenario: End known in advance
- **WHEN** a `gpt-6.2-sol` ultrafast request is made on March 2, 2027
- **THEN** it costs 6x standard, not the promotion's 3x

### Requirement: US-only Claude requests cost more
A Claude request whose `usage.inference_geo` is `us` SHALL cost 1.1 times
its price, on every part, as Claude's pricing page says. Any other value
SHALL change nothing.

Covered by: `claude_fast_mode_and_unsplit_writes_are_priced` (src/local/tests.rs).

#### Scenario: US-only request
- **WHEN** a `claude-opus-5-6` request with 1,000,000 input tokens has `inference_geo` `us`
- **THEN** it costs $4.40, not $4

### Requirement: Codex cache writes take the 30-minute rate
OpenAI prices a cache write by its lifetime, 30 minutes unless a request
asks for 12 hours, and Codex logs don't say which. On a model with a
cache-write price, a Codex cache write SHALL pay the 30-minute rate, the
cheaper of the two, so the partial session's cost is a minimum.

Covered by: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

#### Scenario: Cache write on GPT-6.2 Sol
- **WHEN** a `gpt-6.2-sol` request writes 100,000 tokens to the cache
- **THEN** those tokens cost $0.25, and the session reads as partial

## MODIFIED Requirements

### Requirement: Codex token parts
For a Codex request, Cache read SHALL be `cached_input_tokens`, Cache write
`cache_write_input_tokens`, Fresh input `input_tokens` minus both, and
Output `output_tokens`, which already includes reasoning. The session SHALL
be marked incomplete when `input_tokens + output_tokens` differs from
`total_tokens`, or a cache write is above 0, since the log doesn't say how
long the write lasts.

Covered by: `codex_cache_write_marks_the_session_partial` (src/local/tests.rs).

#### Scenario: Totals disagree
- **WHEN** a usage record's `input_tokens + output_tokens` differs from its `total_tokens`
- **THEN** its session reads as partial, and its tokens still count

#### Scenario: Cache write present
- **WHEN** a `gpt-6.2-sol` usage record has 1,000 `input_tokens`, 200 `cached_input_tokens` and 500 `cache_write_input_tokens`
- **THEN** it counts 300 fresh, 200 cache read and 500 cache write, and its session reads as partial

### Requirement: Rates from a dated table
Prices SHALL come from a rate table in the preview's source. Each entry
SHALL give a model's name, its rates for fresh input, cache read, cache
write at each lifetime and output, the date they were checked and where they
were published. An entry SHALL price only the model it names. A release
date, `[1m]` or Google Cloud's `@` version after a name is the same model.

Covered by: `each_model_has_its_own_entry`, `dated_names_find_their_model`.

#### Scenario: Dated name
- **WHEN** the table has entries for `claude-opus-5` and `claude-opus-5-5`, and a request's model is `claude-opus-5-5-20261120`
- **THEN** the request is priced at the `claude-opus-5-5` rates

#### Scenario: Claude 5.6 models
- **WHEN** a request on `claude-opus-5-6` or `claude-sonnet-5-6` has 1,000,000 output tokens and nothing else
- **THEN** it costs $20 on Opus 5.6 and $10 on Sonnet 5.6

#### Scenario: Newer version
- **WHEN** the table prices `claude-opus-5` but not `claude-opus-5-7`, and a request's model is `claude-opus-5-7`
- **THEN** the request is unpriced, never at the `claude-opus-5` rates

#### Scenario: Name nobody published a price for
- **WHEN** a request's model is `gpt-5.3-codex-spark` and the table prices `gpt-5.3-codex`
- **THEN** the request is unpriced, never at the `gpt-5.3-codex` rates

#### Scenario: 1-hour cache writes
- **WHEN** a Claude request's `cache_creation` holds 1,000 `ephemeral_1h_input_tokens` and 200 `ephemeral_5m_input_tokens`
- **THEN** the 1,000 tokens use the 1-hour rate and the 200 the 5-minute rate

### Requirement: Unknown prices stay unpriced
A request SHALL have no rate, never zero, when the table has no entry for
its model, its tier or prompt length has no published price, it uses a part
with none, or, for Claude, its cache split doesn't match its write or its
`service_tier` isn't `standard`. An unsplit write SHALL be a 5-minute write.
Totals SHALL leave these out; their day and session read as partial.

Covered by: `unlisted_names_stay_unpriced`, `unpublished_parts_are_unpriced`.

#### Scenario: New model
- **WHEN** a local session's only requests use a model with no rate entry
- **THEN** the session shows "unpriced", never "$0.00"

#### Scenario: Write from before 1-hour caching
- **WHEN** a Claude request has 1,000,000 `cache_creation_input_tokens` and no `cache_creation`, on `claude-opus-4-5`
- **THEN** it costs $6.25, the 5-minute write rate

#### Scenario: Unlisted variant
- **WHEN** a Codex request uses `gpt-5-codex-mini`, which has no entry of its own
- **THEN** it is unpriced, never priced as `gpt-5`

#### Scenario: Long prompt in a tier that prints no long price
- **WHEN** a `gpt-5.5` request has 300,000 input tokens at the fast tier
- **THEN** it is unpriced, since OpenAI prints no fast price for `gpt-5.5` over 272K

#### Scenario: Long prompt before the tier took them
- **WHEN** a `gpt-5.6-sol` request on August 4, 2026 has 300,000 input tokens at the fast tier
- **THEN** it is unpriced, since fast mode took that model's long prompts from August 5

### Requirement: Rates cover both agents
The rate table SHALL hold the published API rates for the Claude and Codex
(OpenAI) models it names. A Codex prompt over 272K input tokens, or a
Sonnet 4.5 or 4 prompt over 200K, SHALL pay the model's published long-context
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

### Requirement: Foundry fast models pay the fast rate
Microsoft Foundry names fast mode in the model, not in `speed`.
`claude-opus-5-5-fast`, `claude-fable-5-2-fast` and
`claude-mythos-5-2-fast` SHALL cost the fast-mode price Claude's pricing
page publishes, once, whether or not the request also has `speed` `fast`.
Any other `-fast` name SHALL stay unpriced.

Covered by: `foundry_fast_names_pay_the_fast_rate_once` (src/pricing.rs).

#### Scenario: Foundry fast model
- **WHEN** a `claude-opus-5-5-fast` request has 1,000,000 input tokens and no `speed`
- **THEN** it costs $8, the published fast rate, not the standard $4

#### Scenario: Fast name and fast marker
- **WHEN** the same request also has `speed` `fast`
- **THEN** it still costs $8, not $16

#### Scenario: Fast name with no published price
- **WHEN** a request's model is `claude-opus-5-6-fast`
- **THEN** it is unpriced, never priced at the `claude-opus-5-6` rates

### Requirement: Claude fast mode pays the published rate
Claude Fable 5.2, Mythos 5.2, Opus 5.6, 5.5 and 5 in fast mode SHALL cost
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

### Requirement: Service tiers multiply the price
A Claude request with `speed: "fast"`, or a Codex request after a
`thread_settings_applied` naming `priority` or `fast`, `flex` or
`ultrafast`, SHALL cost its standard price times the model's multiplier for
that tier at that time. A tier with no multiplier for the model SHALL leave
the request unpriced.

Covered by: `tiers_pay_the_published_rates` (src/pricing.rs), `codex_service_tier_multiplies_the_price` (src/local/tests.rs).

#### Scenario: Codex priority tier
- **WHEN** a `gpt-5.5` request with 100,000 fresh input tokens follows a `thread_settings_applied` with `service_tier` `priority`
- **THEN** it costs $1.25, 2.5 times the standard $0.50

#### Scenario: Claude fast mode
- **WHEN** a `claude-opus-4-6` request with 1,000,000 input tokens has `speed` `fast`
- **THEN** it costs $30, six times the standard $5

## REMOVED Requirements

### Requirement: Retired models take LiteLLM rates
**Reason**: Anthropic's pricing page and OpenAI's model pages still print a price for every retired model Lens prices.
**Migration**: None. Each such entry has the same rates as before and names its maker's page. Only Sonnet 4.5's rate for prompts over 200K still comes from LiteLLM's file.
