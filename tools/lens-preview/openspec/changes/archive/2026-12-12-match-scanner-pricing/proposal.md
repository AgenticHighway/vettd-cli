# Proposal

## Why

An end-to-end check on 2026-12-12 ran Lens and session-scanner (rev
417f342) on the same logs. On session-scanner's `demo/` folder they agree on
every model. On its hand-written test logs they disagreed on six things.
Four were Lens being wrong or needlessly blank:

- A Codex request on the priority tier was priced at the standard rate,
  silently low: Lens ignored `thread_settings_applied`.
- A Codex `cache_write_input_tokens` was counted twice: inside fresh input
  and again as a cache write.
- A Claude request in fast mode was left unpriced, though the multiplier is
  published (Opus 4.6 fast mode is 6x).
- A Claude cache write with no 5-minute / 1-hour split was left unpriced.
  Logs without the split predate 1-hour caching, so the whole write was a
  5-minute write, as ccusage and session-scanner price it.

And Sonnet 4.5 prompts over 200K were priced at the short-context rate.

## What Changes

- A request's service tier multiplies its price: Claude `speed: "fast"`, and
  Codex's tier from the latest `thread_settings_applied` (`priority` or
  `fast`, `flex`, `ultrafast`). Multipliers come from session-scanner's
  vendored overrides. A tier with no known multiplier stays unpriced.
- Codex fresh input is `input_tokens` minus cached and written tokens. A
  Codex cache write stays unpriced and its session partial: OpenAI publishes
  no write rate.
- A Claude write with no `cache_creation` object is a 5-minute write. A
  split that doesn't add up still leaves the request unpriced.
- Sonnet 4.5 prompts over 200K tokens pay $6 / $22.50 for the whole request,
  as Claude's pricing page says.

## Differences kept

- Sonnet 4.5 long prompts: session-scanner prices only the tokens past 200K
  at the higher rate (ccusage's way). Lens follows Claude's pricing page, and
  its own Codex rule, and prices the whole request.
- A Codex cache write: session-scanner prices it from LiteLLM; Lens leaves it
  unpriced (decided 2026-12-10).
- A Codex rollout with `token_usage_record` lines: Lens counts one request
  per record; session-scanner counts `token_count` events and only
  compaction records. Its own notes put the two within 2% on real logs;
  its replay fixture is written for its rule, so the two differ there.
- A Claude line without `output_tokens`: Lens counts it missing.
