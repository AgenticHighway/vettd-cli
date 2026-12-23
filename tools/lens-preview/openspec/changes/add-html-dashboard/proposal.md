## Why

Lens answers "what did it cost" in a terminal. The owner's brief of Dec 18
asks for more: how a person uses agents, how effectively, and what to
change, shown on a clear dashboard. An 80x24 screen can't hold a trend, a
breakdown and a recommendation side by side.

## What Changes

- `--html` prints one self-contained dashboard page to stdout, built from
  every session on disk. `vettd-lens-preview --html > lens.html`, then
  open the file in a browser.
- The page has five views: Overview, Activity, Spend, Effectiveness and
  Sessions, plus "What Lens measures". A Team view shows how the same
  figures would roll up for an organization; it holds no people and no
  numbers, since no team service exists.
- The page holds no figures of its own. Its data is the `--json --history`
  export, placed in a data slot; the browser computes every number from
  it. Each figure is marked Exact, Estimated or Not exported yet.
- Effectiveness shows signals (session length, spend concentration, model
  mix, cache reuse, context size, limit stops, delegation), each with the
  rule and threshold that judged it. No rule states a saving.
- `--html` with `--json`, `--source fixture` or `--corpus` exits with
  code 2: the page never draws synthetic data.
- The page loads nothing from the network: no fonts, scripts or images.

No existing output changes: the TUI, `--json` and `--json --history` are
as before.

## Impact

- `src/main.rs` (`--html`, `dashboard`), `src/dashboard.html` (new).
- `tests/binary.rs`: three tests.
- README: Quick start and usage.
- Thresholds in the page's rules are first guesses, to tune on real logs.
