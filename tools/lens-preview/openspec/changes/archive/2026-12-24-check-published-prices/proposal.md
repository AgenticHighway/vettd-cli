## Why

Lens's prices were right only on the day someone last read the makers'
pages. A promotion that ended in November stayed in the table for weeks, and
nothing said so.

## What Changes

- `scripts/check-prices.sh` downloads Anthropic's and OpenAI's pricing pages
  and compares every price on them, for each model, tier and prompt length,
  with what Lens would charge.
- It names a price that changed, a model that is new and one that is gone. A
  page it can't download or read fails the check: it never counts as no
  change.
- GitHub runs it on pull requests that touch the prices. A daily run needs a
  workflow on `main`, which is a separate change.

It finds differences and changes nothing. A person reads the page, edits the
table and keeps the old price with the day it ended. People who installed
Lens get the new price with the next release.

It can't see what a page says only in a sentence, such as the day a
promotion ends, a change announced for later, prices set by Amazon or Google,
models that have left both pages, or a model Codex runs that OpenAI doesn't
price. It says a page no longer matches, not since when.

## Impact

- `src/pricing/published.rs`: test code only, not in the released binary.
- `tests/data/prices/`: the price tables of both pages on 2026-12-24.
- `.github/workflows/lens-price-check.yml`, `local-source` spec, README,
  requirement coverage. Lens itself still opens no connection.
