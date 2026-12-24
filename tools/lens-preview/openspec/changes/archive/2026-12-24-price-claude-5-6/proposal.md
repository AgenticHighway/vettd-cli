## Why

Lens had no price for Claude Opus 5.6 or Sonnet 5.6. Their requests read as
unpriced, so every total that held one was too low. Claude's pricing page
(checked 2026-12-24) lists both.

## What Changes

- `claude-opus-5-6`: $4 input, $0.20 cache read, $5 5-minute write, $8
  1-hour write, $20 output per million tokens.
- `claude-sonnet-5-6`: $2 input, $0.10 cache read, $2.50 5-minute write, $4
  1-hour write, $10 output.
- Opus 5.6 fast mode costs 2x, the published $8 / $40. Anthropic sets that
  price for one platform, Claude Models on Google Cloud (Anthropic
  managed). Sonnet 5.6 has no published fast price and stays unpriced there.
- Every other Claude rate in the table was read against the same page and
  still matches, so the shared "checked" date moves to 2026-12-24. Rates
  taken from LiteLLM's file keep their own date.

Still unpriced: Claude Mythos 5.2, which Lens has no entry for.

## Impact

- `src/pricing.rs`; README; the `local-source` examples of a newer,
  unlisted version now name Opus 5.7.
