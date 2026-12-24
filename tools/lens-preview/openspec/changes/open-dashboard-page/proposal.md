# Proposal

## Why

Opening the dashboard takes two steps, and on Windows a pipe that is easy to
get wrong: print the page with `--html`, save it to a file, then find and
open that file. The page holds the person's whole history, so where they
happen to save it matters too, and the folder at hand is often a repository.

## What Changes

- `--open` saves the dashboard page and opens it in the browser, on Linux,
  macOS and Windows. It is the page `--html` prints.
- The page goes to `~/.vettd/lens/dashboard.html`, beside the relay's file.
  It is never saved in the folder Lens was started in. Each run replaces
  it, so there is one copy at most. On macOS and Linux only the person can
  read it; on Windows it takes their profile folder's permissions.
- The system's own opener is used (`start`, `open`, `xdg-open`), or the
  program `BROWSER` names. When neither works, Lens exits with code 1 and
  says where the page is.
- `--open` with `--html`, `--json` or the fixture exits with code 2.

`--html` still prints to stdout, unchanged.

Until now Lens wrote no file except with `--relay`, and the specs promised
that nothing from History is written to a file. `--open` is the one
exception, only when asked for, so those two requirements now say so.

## Impact

- `src/open.rs` (new), `src/main.rs`.
- `scripts/check-no-network.sh` also traces `--open`.
- No new dependency.

Not covered: a browser installed as a snap (Firefox on Ubuntu) may not be
allowed to read a hidden folder. The README says to use `--html` there.
