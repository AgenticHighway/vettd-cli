## Why

Lens left every Claude fast-mode request on Opus 5.5 and Fable 5.2
unpriced, and the day it fell on read as partial. Its fast multipliers
came only from session-scanner's overrides, which stop at Opus 4.8.
Claude's pricing page and fast-mode page (checked 2026-12-17) publish
fast-mode rates for Fable 5.2 ($16 in, $80 out), Opus 5.5 ($8 / $40) and
Opus 5 ($10 / $50, research preview), with prompt caching multipliers on
top and the same price across the full context window.

## What Changes

- Fable 5.2, Opus 5.5 and Opus 5 get a 2x fast multiplier. Each published
  fast rate is exactly twice the standard rate, and caching multiplies the
  fast input rate, so 2x every part is the published price.
- Claude fast multipliers match by the longest prefix, so Opus 5.5 never
  takes Opus 5's (today equal, but they may part).
- Claude Mythos 5.2 also has published fast rates, but Lens has no standard
  rate for it, so it stays unpriced. Every other Claude model has no
  published fast rate and stays unpriced in fast mode.

## Impact

- `src/pricing.rs`; the hand-written log whose fast request was the
  unpriced example now uses Sonnet 5.5; new `local-source`
  requirement "Claude fast mode pays the published rate"; README.
