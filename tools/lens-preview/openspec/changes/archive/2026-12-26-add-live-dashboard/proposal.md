# Proposal

## Why

The dashboard page is a picture of the moment `--open` ran. To see what an
agent is doing now, a person has to run it again and find their place again.

## What Changes

- `--live` opens the same page and keeps it current while Claude Code and
  Codex work. It stays open until the person quits it.
- Every log is read once, newest first, and the page fills as that goes on. Then
  Lens looks for changes every second and reads only what a log gained.
- A line at the top of the page says that it is live, when the numbers last
  changed and which sessions are active, or that it isn't live and why.
- Tab, range, filter, sort, scroll and open session stay as they are.

`--open`, `--html`, `--json` and the terminal screen are unchanged.

## Decisions

- **A small server on 127.0.0.1**, since a page opened from a file can't be told
  anything. A fixed port, so the browser remembers the plan price; three spare
  ones if it is taken. The security rules are in the spec, and each has a test.
- **The standard library's sockets**, not a web framework: four requests, one
  page. One new direct package, `getrandom`, for the key. It was in the lock
  file already, for a build tool.
- **Looking, not being told, that a file changed.** Windows doesn't promise to
  report a write to a file that stays open, which is how Codex writes. Lens
  looks at files written to in the last 2 hours every second, and at all of them every 2
  seconds or more, for at most a twentieth of the time.
- **The same sums as the export.** Each file's own findings are kept and joined
  anew by the code `--json --history` uses, so there is no second way to count.
- **The page asks and Lens answers when there is news** (a long poll). A page in
  the background doesn't ask, and then Lens soon stops reading.

## Not covered

- On a computer that several people use at once, another of them could read the
  address, key included, from the list of running programs in the moment the
  browser is started.
- Nothing starts Lens with the computer, and closing the terminal stops it.
- The live page shows no plan windows; no page does.

## Impact

- `src/serve.rs`, `src/live.js` and `src/local/live.rs` (new). The readers in
  `src/local/claude.rs` and `src/local/codex.rs` can now go on where they were.
- `src/dashboard.html`: hooks for the live script. The page `--html` prints works as
  before.
- `scripts/check-no-network.sh` holds `--live` to 127.0.0.1.
- `jsdom` for the tests only (`tui-tests`).
