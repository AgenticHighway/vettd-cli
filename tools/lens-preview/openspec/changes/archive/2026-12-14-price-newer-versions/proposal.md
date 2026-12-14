## Why

A model matched its longest table prefix whatever followed it, so a newer
version the table doesn't list yet (`claude-opus-5-6`, `gpt-5.7`) took an
older model's rate. Opus 5.5 already costs less than Opus 5, so a guessed
rate can be wrong either way.

## What Changes

- A model whose name continues past its matched prefix with a version
  number (one to three digits) is unpriced until the table lists it. A date
  after the prefix (`-20251101`, `-2025-08-07`) still matches.
- Requests and tokens of such models are counted as before; only their price
  is left out, and their day and session read as partial.

## Impact

- `src/pricing.rs` lookup and tests; `local-source` spec "Rates from a dated table".
