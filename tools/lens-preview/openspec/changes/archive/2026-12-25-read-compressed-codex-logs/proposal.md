# Proposal

## Why

On the owner's PC, Lens 0.2.0 showed no Codex sessions (2026-12-25). All 492
Codex logs there are `.jsonl.zst` files, from September 28, 2025 to December
14, 2026. Lens looked only for `.jsonl`, and nothing said it had passed the
others over.

Codex packs a log nobody touched for 7 days into the same name plus `.zst`,
keeps its modified time and removes the plain file, in `sessions/` and
`archived_sessions/` alike. When both forms are there, it reads the plain one
(openai/codex, `codex-rs/rollout/src/compression.rs`, read 2026-12-25).

## What Changes

- Lens reads `.jsonl.zst` wherever it reads `.jsonl`. A folder with both forms
  of a log counts the plain one.
- Files that couldn't be opened, are damaged, or are in a form Lens doesn't
  know are counted by why on stderr, Home and the page and in the export's new
  `skipped_logs`; History gives the total. Codex's next change of form
  can't pass in silence.
- A thread taken back to an earlier turn goes on in a second file under the
  same id. Lens took it for a copy and dropped its requests. Both now count.
- `scripts/count-codex-logs.mjs` counts the raw logs without Lens's code.
- Prices are unchanged: the table already lists each Codex model with a
  published price since September 2025. Now a test says so.

## Decisions

- **Package: `zstd` 0.14.5**, the library Codex packs with, bundled as C
  source. It is BSD-licensed, builds on all five release targets with the
  compiler a Rust build already needs there, and adds about 240 KB. No
  feature is on: no system library, no threads.
  The pure Rust `ruzstd` 0.9.1 (MIT, no other package) was three times slower
  to unpack (326 against 1,045 MB/s), stops after a file's first part, and
  gives nothing of the last 2 MB before a cut. Its gain, no C code reading
  files, counts for less here: the files are the person's own.
- **Limits.** Unpacking may use 8 MB (Codex's files need 2). A line over 32 MB
  is passed over (Codex refuses lines over 16 MB when it rewrites a log), and
  so is one of over 250,000 values: eight 3 KB logs, each with 31 MB of tiny
  values in one line, took 12 GB, and now take 0.3 GB. Ids over 128
  characters are taken for damage. A log may unpack to 32 MB plus 100 times
  its size.
- **Threads older than usage records.** Codex began to log
  `token_usage_record` at the end of August 2026 (openai/codex pull 41912). A
  thread that went on across that lost its earlier requests, because one
  record in a file made Lens ignore all its `token_count` events. The events
  before the first record now count. A fork's or subagent's file can begin
  with its parent's events and without their records, so there only records
  count, and one that went on across that date still loses its earlier use.
- **Damaged logs count up to the damage**, marked partial, as plain logs do.

## Measured

Made-up logs, release build, 4-core cloud machine, `--json --history`:

| Logs | Time | Peak memory |
|---|---|---|
| 492 plain, 3.1 GB, Lens 0.2.0 | 9.1 s | 899 MB |
| 492 plain, 3.1 GB | 9.1 s | 903 MB |
| the same, packed, 593 MB | 6.2 s | 837 MB |

The three exports hold the same history. A 0.8 MB file that unpacks to 8 GB
of requests was stopped after 5 s and 681 MB, when the limit was 256 MB plus
100 times the size; it is lower now.

## Impact

- `src/local/mod.rs`, `src/local/codex.rs`, `src/data.rs`, `src/plan.rs`,
  `src/views.rs`, `src/dashboard.html`, README.
- The export gains `skipped_logs`. Anyone with packed Codex logs sees more
  sessions, requests, tokens and dollars.

Not covered: real logs, which only the owner's PC has. Claude Code doesn't
compress its logs, so a file of an unknown kind isn't looked for there.
