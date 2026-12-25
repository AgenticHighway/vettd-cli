# Proposal

## Why

Lens's count of real Codex logs didn't agree with the second count's. Tracing
the differences, and then trying both on made-up logs, showed:

- Lens counted a request twice. Codex had started a reviewer (a "guardian"
  subagent) with the state of the reviewer before it, so its log opened with
  that one's request. Lens knew a copy only by the parent's requests or by two
  or more written at the start.
- Lens dropped real requests: a subagent's own first ones, when they came
  within a second of its start or were as large as its parent's first. Most
  were named as "left out as copies"; some were not named at all.
- The count script followed the same rule, so it agreed with every one of
  those mistakes.
- "Left out as copies" was said as a fact, though Lens can't know it.
- Requests with no published price made Home's total a minimum, unsaid.

## What Changes

- Lens looks for copies only in a log that can hold some, by what Codex writes
  in its header, and in the log of the thread named there.
- It compares the running total with the usage, so a request of the same size
  isn't taken for a copy.
- What it can't settle it leaves out and names as requests that may be copies,
  on Home, in History, on stderr, on the page and in the export. Home's
  dollars start with "≥" when a request has no price, and a row says how many;
  History marks a session with some.
- A fork, a subagent and a thread taken back to an earlier turn count their own
  requests from before Codex logged usage records too, like any other thread.
- One request in several logs counts once also where none of them names the
  other: two forks that kept a turn their source lost, or two reverts.
- A record that a fork logs again keeps the time of the first.
- `scripts/count-codex-logs.mjs` no longer follows Lens's rule for copies. It
  takes requests for one by their content and compares request by request.

## Decisions

Read in openai/codex, releases 0.100 to 0.180 and f8cc658, on 2026-12-25:

- **`forked_from_id` says whether there is a copy.** Every subagent spawned
  with history has it since 0.135 (`codex-rs/core/src/agent/control.rs`, later
  `control/spawn.rs`). Before, one that got only its parent's last turns has
  none, so a subagent of a Codex older than 0.136 may hold a copy unsaid. In
  0.135 and 0.136 a subagent started afresh has it too, with nothing copied.
- **It also says of whom**, which need not be the parent. Lens looked only
  there.
- **From 0.158 a reviewer is handed the state of the one before it**, with no
  such field (one that was forked, in older releases, left no log):
  `compacted`, `world_state`, `turn_context`, `token_count`
  (`codex-rs/core/src/session/guardian_checkpoint.rs`).
- **`subagent_history_start_ordinal` alone isn't the rule.** Codex can rewrite
  a subagent's log to a newer form, and then gives the whole log's length
  there, for a subagent started afresh too. It can keep only what followed the
  last compaction and give every line the header's time
  (`codex-rs/thread-store/src/local/rollout_migration.rs`), so the time alone
  isn't the rule either.
- **A copy has the running total of the original.** Two threads can make
  requests of one size, but not after the same total. So one that goes on from
  a total is known by the two together in any log, and one that starts a total
  only within its family, in a log that can open with a copy.
- **With the source gone, a fork's first requests are left out and named.** The
  log doesn't say which are its own. The one request of a handover still
  counts: it is the only sign of a request that was made.

## Impact

- `src/local/codex.rs`, `src/local/mod.rs`, `src/data.rs`, `src/plan.rs`,
  `src/views.rs`, `src/model.rs`, `src/main.rs`, `src/dashboard.html`,
  `scripts/count-codex-logs.mjs`, `tui-tests/codex-homes.mjs`, README.
- The export gains `left_out_requests` and, with `--history`,
  `history_left_out_requests`.

Not covered: the new build on real logs, which only their owner has.
