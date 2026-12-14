# Tasks

## 1. Find where the time goes

- [x] 1.1 Time the read on the owner's real logs, numbers only. Verify: startup and History times from the owner's PC.
  - Evidence: 3,426 Claude files (3.6 GB). Startup 50–68 s, of which reading 40–56 s; `--json --history` 404–475 s; History after `h` 172 s. One 683 MB file: raw read 0.4–1.9 s, parse 8–57 s.
- [x] 1.2 Profile the reader on hand-written logs. Verify: callgrind on `--json`.
  - Evidence: line reader 88.7% inclusive; `serde_json` value building 64%; `String::from_utf8_lossy` 20.7%.

## 2. Parse faster

- [x] 2.1 Parse each line from its bytes first, falling back to the old lossy route. Verify: `parallel_batches_keep_order_and_the_line_rules` checks results against the old rule, including invalid UTF-8, a non-breaking space before a line, and blank lines.
- [x] 2.2 Parse files of 8 MB or more in 16 MB batches on up to 8 threads. Verify: `big_files_parse_in_batches_like_small_ones` (a 20 MB file across a batch boundary, nesting past the depth limit, the broken flag). Both tests fail when a batch's chunk comes back out of order.

## 3. Same output

- [x] 3.1 Fixture export byte-identical. Verify: `--source fixture --json | sha256sum`.
  - Evidence: `33a1743f1ffd5efc00b67b3cd850261cc1cd039ef564f165ec3e8928c60c2ef4`.
- [x] 3.2 Same local export as `main` on five hand-written log sets, plain and `--history`, with the run time removed. Verify: field-by-field comparison.
  - Evidence: 10 of 10 the same.
- [ ] 3.3 Time `--json --history` and History on the owner's PC against `main`.
