# Proposal

## Why

On the owner's PC (2026-12-14, test of PRs 355 and 356 against real logs,
numbers only), `--json --history` took 404–475 s and History in the
screen took 172 s after pressing `h`. Reading the week alone took 50–68 s,
of which 40–56 s was reading the files. One 683 MB file took 0.4–1.9 s to
read raw but 8–57 s to parse, so the time is in parsing, not the disk.

A profile of the reader on hand-written logs (callgrind, `--json`) puts
88.7% of the run in the line reader: 64% in `serde_json` building values
and 20.7% in `String::from_utf8_lossy`, which checks every line's UTF-8
once before `serde_json` checks it again.

## What Changes

- A line is first parsed straight from its bytes. `serde_json` refuses
  invalid UTF-8, so a line that parses this way was valid UTF-8 and gives
  the value the lossy text gave. Any other line (blank, invalid UTF-8, bad
  JSON) takes the old route unchanged.
- A log file of 8 MB or more is read in batches of about 16 MB of lines,
  and each batch's lines are parsed on up to 8 threads, in contiguous
  chunks, then handed out in file order. Smaller files are read one line at
  a time as before, where starting threads would cost more than it saves.
- Parser threads get an 8 MB stack, like the main thread, so a deeply
  nested line is still refused by `serde_json`'s depth limit, never a
  crash. If a thread can't be started, its chunk is parsed on the caller.

Output doesn't change: same lines, same order, same partial flags.

On hand-written logs in a 4-core cloud container (release, one run each,
repeat runs varied by up to about 5%,
compared with `main` at 6c108a5; output identical with the run time
removed):

| Logs | `main` | This change | Peak memory |
|------|--------|-------------|-------------|
| 601 Claude files, 989 MB, one of 300 MB (`--json --history`) | 4.16 s | 3.49 s | 165 → 192 MB |
| Same 601 files (`--json`) | 2.07 s | 1.77 s | 114 → 143 MB |
| 48 Claude files of 12–16 MB, 676 MB (`--json`) | 1.31 s | 0.84 s | 54 → 99 MB |
| One 668 MB Codex rollout (`--json --history`) | 2.55 s | 1.71 s | 40 → 69 MB |
| 13,200 small Claude files, 371 MB (`--json`) | 5.11 s | 5.17 s | 854 MB both |

The gain on the owner's PC is not measured yet. Parsing there ran at about
35–85 MB/s against about 500 MB/s here, on a busy machine; the cause isn't
known.

Two ideas were tried and dropped: parsing whole small files ahead on
worker threads (up to 1.9x slower and 1.4–2.5x the memory on many small
files) and batching every file (about 20% slower on small files).

## Capabilities

### Modified Capabilities
- `local-source`: a big log file is parsed a batch at a time on several
  threads, so the Claude reader may hold one batch of a file, not one line.

## Impact

- `src/local/mod.rs`: `Lines`, `lines_of`, and new `parse_line`,
  `parse_batch` and `without_ending`.
- `src/local/tests.rs`: two tests of the batch path against the old line
  rule.
- No new dependencies. Fixture exports byte-identical.
