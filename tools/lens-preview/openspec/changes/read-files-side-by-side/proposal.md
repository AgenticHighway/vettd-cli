# Proposal

## Why

On the owner's PC (2026-12-17, lens-v0.1.0 on real logs, numbers only), one
full read of the Claude logs, 3,460 files (3.7 GB), took 18.5 s. That run
also read recent files a second time; `read-logs-once-for-history-export`
has since fixed that for `--json --history`, and `--html` never did it. What
is left is the one full read, and it goes file by file on one core: only a
file of 8 MB or more is parsed on several.

## What Changes

- Log files are read several at once, on up to 8 threads, each file on its
  own from start to end. Files of 8 MB or more are still read one after
  another, in parallel batches, beside the small ones.
- What each file held is then joined in the order the files were read in
  before, so shared request ids, resumed sessions, tool calls answered in a
  later file, archived copies and forks count as they did.
- Progress ("read N of M") counts a file once it is read, not when it is
  opened.

No figure changes. An earlier attempt (`parse-big-logs-in-parallel`) handed
whole parsed files from thread to thread and was slower on small files. Here
a file's values are built, used and freed on one thread, and only what Lens
keeps moves.

Synthetic logs, made up by a script for timing only, `--html`, release
build, 4-core cloud container, three runs each, against `lens` at 6052596:

| Synthetic logs | Before | After | Peak memory |
|------|--------|-------|-------------|
| 1,689 Claude + 157 Codex files, 1.35 GB, none over 20 MB | 6.7–7.9 s | 2.4–2.6 s | 144 → 208 MB |
| 997 Claude + 159 Codex files, 1.09 GB, one of 350 MB | 5.6–6.5 s | 2.2–2.6 s | 131 → 203 MB |

The gain on real logs isn't measured yet.

## Impact

- `src/local/mod.rs`: new `scan_files`; `Timing` takes each file's own time.
- `src/local/claude.rs`, `src/local/codex.rs`: the per-file loop is now
  `read_file`, and its results are joined in file order.
- No new dependency. Fixture exports byte-identical.
