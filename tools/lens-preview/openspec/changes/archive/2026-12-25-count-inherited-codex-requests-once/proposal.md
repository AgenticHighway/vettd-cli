# Proposal

## Why

The first count of the owner's real Codex logs (2026-12-25, build b56cacc)
didn't agree with Lens's. Tracing every difference showed:

- Lens counted one request twice. Codex had started a reviewer (a "guardian"
  subagent) with the history of the reviewer before it, so its log opened with
  that one's request. Lens knew a copy only by the parent's requests or by two
  or more written at the start.
- The other 11 requests were the count script's fault: it took a fork's start
  from the time inside the header, which was 2.7 s older than the header line.
- Two older threads' running totals start again from zero, which the script
  took for a difference.
- Lens left out 1,039 requests that look like copies but whose originals are
  in no log there, and said nothing. 2,032 requests of `codex-auto-review`
  have no published price, and Home's total didn't say it was a minimum.

## What Changes

- A subagent's leading request counts once when a related log holds it too.
- A request on or after the line Codex names as the start of the subagent's
  own history is never taken for a copy. Before, real work within a second of
  a copied request went with it.
- Home, History, stderr, the page and the export say how many requests were
  left out as copies with no original. Home's dollars start with "≥" when a
  request has no price, and a row says how many; History marks a session with
  some.
- `scripts/count-codex-logs.mjs` takes the start from the header line, follows
  a total that starts again from zero, and compares the number left out.

## Decisions

- **`subagent_history_start_ordinal` alone isn't the rule.** Codex can rewrite
  a subagent's log to a newer form, and then names the whole log's length
  there, the subagent's own requests included (openai/codex f8cc658,
  `codex-rs/thread-store/src/local/rollout_migration.rs`, read 2026-12-25). In
  61 of the real logs it equals the length. So a request before that line must
  also be written at the start and be in a related log.
- **With no original, a single request counts.** It is then the only sign of
  a request that was made, and leaving it out would lose it. Where several
  copies of a gone original exist, the oldest counts.
- **A burst with no original is still left out**, as before, and now named.
  It can hold real use: when Codex rewrites a subagent's log it can keep only
  what followed the last compaction and give every line the header's time, so
  the subagent's own requests look like a copy made at the start. The log
  doesn't say which they were.
- **The count script shares no code with Lens** and now has tests: made-up
  logs of each shape above, and stand-ins for a Lens that is wrong.

## Impact

- `src/local/codex.rs`, `src/local/mod.rs`, `src/data.rs`, `src/plan.rs`,
  `src/views.rs`, `src/model.rs`, `src/main.rs`, `src/dashboard.html`,
  `scripts/count-codex-logs.mjs`, README.
- The export gains `left_out_requests` and, with `--history`,
  `history_left_out_requests`.
- Expected on the owner's logs as of 2026-12-25: 26,597 Codex requests and
  3,386,636,483 tokens (one request fewer), at least $895.21, 2,032 requests
  unpriced, 1,039 left out.

Not covered: the new build on those real logs, which only the owner's PC has.
