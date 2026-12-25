## Why

Lens's prices were right only on the day someone last read the makers'
pages. A promotion that ended in November stayed in the table for weeks, and
nothing said so.

## What Changes

- `scripts/check-prices.sh` downloads Anthropic's and OpenAI's pricing pages
  and compares every price on them, for each model, tier and prompt length,
  with what Lens would charge.
- It names a price that changed, a model that is new and one that is gone. It
  also names what could hold a price but isn't in a table it knows: another
  price table, a note beside a model's name, a new footnote or promotion.
- A page it can't download or read fails the check: it never counts as no
  change. The other maker's page is still compared.
- GitHub runs it on pull requests that touch the prices. A daily run needs a
  workflow on `main`, which is a separate change.

It finds differences and changes nothing. A person reads the page, edits the
table and keeps the old price with the day it ended. People who installed
Lens get the new price with the next release.

It watches 55 of the 67 models Lens prices. The other 12 are OpenAI models that
are shut down and have left its pricing page. It also can't see prices set by
Amazon or Google, or a model Codex runs that OpenAI doesn't price. A sentence
about a promotion or a footnote is shown to a person, not understood. It says
a page no longer matches, not since when.

## Impact

- `src/pricing/published.rs`: test code only, not in the released binary.
- `tests/data/prices/`: the price tables of both pages on 2026-12-24.
- `.github/workflows/lens-price-check.yml`, `local-source` spec, README,
  requirement coverage. Lens itself still opens no connection.
