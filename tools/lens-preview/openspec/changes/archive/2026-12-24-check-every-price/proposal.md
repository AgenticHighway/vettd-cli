## Why

Lens's prices were last checked in November, OpenAI's older models came from
a third party's file, and a model took the price of any listed model its name
began with. Every entry is now checked against the page its maker publishes
(2026-12-24).

## What Changes

Wrong before:

- `gpt-5.6-sol`: $5 input, $0.50 cached, $30 output. Lens still charged the
  promotion, $4 / $0.40 / $20, which ran August 21 to November 30, 2026.
- `gpt-5.3-codex-spark` took GPT-5.3's rate. No OpenAI page prices it, so it
  is unpriced. So is any other name the table doesn't list.
- GPT-5.5 and 5.4 in fast mode over 272K tokens: OpenAI prints no price.
- Usage from before a price change took today's price. Each request now pays
  its own day's: GPT-5.6 Sol, Terra and Luna, Claude Sonnet 5.5's cache
  reads, Opus 4.6 over 200K tokens, GPT-6.2's ultrafast promotion.
- Claude requests that ran only in the US cost 1.1x.

Missing before:

- Claude Mythos 5.2, 5.1 and 5, Opus 4.1 and 4, Sonnet 4.
- GPT-6.3 Astra, the pro and cyber models, GPT-4.1 and 4o, o3, o4-mini,
  `codex-mini-latest`.
- Fast mode for GPT-6.3 and 6.2 Astra, GPT-6.2 Sol, GPT-5.4 mini, 5.2 and
  5.1; ultrafast for GPT-6.2 Astra and Sol.
- OpenAI's cache writes, published for GPT-5.6 and later. Codex doesn't log a
  write's lifetime, so it takes the default 30-minute rate, the cheaper one,
  and its session stays partial.

Still unpriced, because no page Lens can cite prints a price:

- `gpt-5.3-codex-spark`, `codex-auto-review`, `claude-mythos-preview`.
- Claude 3.7 Sonnet, 3.5 Haiku and older.
- Sonnet 4.6 prompts over 200K before March 13, 2026.

## Impact

- `src/pricing.rs`: entries name one model each and may have an end date.
- `src/local/claude.rs`, `codex.rs`, `views.rs`: pass the request's time.
- Totals for GPT-5.6 and Sonnet 5.5 no longer match session-scanner on days
  when its price file differs from the published price.
- `local-source` spec; README; requirement coverage.
