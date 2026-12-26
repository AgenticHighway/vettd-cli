# Launching Lens

Lens is a single read-only binary that runs on the user's own machine. It
has no accounts, no keys and no network use (`--live` serves its page to that
machine alone), so "deploy" here
means getting a tested binary to people and telling them how to use it.

Lens ships as its own pre-release, apart from vettd's: pushing a `lens-v*`
tag builds and publishes it (`.github/workflows/lens-release.yml`), as 0.1.0
and 0.1.1 were. "Releasing a new version" below has the steps.

## Pre-launch checklist

Done (2026-12-12), checked on the release build:

- [x] Empty home, no Claude or Codex folders: Home shows "No Claude Code or Codex logs found" and where it looked, exit 0.
- [x] Broken log lines, binary junk, cut-off JSON: skipped, no crash.
- [x] JSON nested 200,000 levels deep in a log line or on relay stdin: refused, no crash.
- [x] Terminals down to 20×5, every top-level key: no crash.
- [x] Titles and folder names holding terminal escape codes: shown as plain text; no escape code reaches the terminal.
- [x] `--help`, `--version`, a mistyped flag, and no terminal: each gives a plain message.
- [x] A panic while the screen is up restores the terminal before the message prints.
- [x] Dependencies: ratatui, serde, serde_json and, since Dec 25, jiff (the time zone) and zstd (Codex's packed logs) and, since Dec 26, getrandom (the live page's key); no network crate. `cargo audit` clean after updating serde_json to 1.0.157 (RUSTSEC-2026-0649, -0650, -0659). CI now runs `cargo audit` on Lens.
- [x] Nothing reaches the network: CI runs fixture and local JSON, History, the dashboard page, the relay and every terminal journey under strace (`scripts/check-no-network.sh`, Linux) and fails on any socket, connect, bind, listen or accept. `--live` runs there too, and may use 127.0.0.1 only. It checks itself by tracing a test socket first. A command you pass to `--then` is yours and is outside the check.
- [x] Writes: only two options write, one file each. `--relay` writes `~/.vettd/lens/relay.jsonl` (four numbers per reading), and `--open` writes `~/.vettd/lens/dashboard.html` (the dashboard page, readable only by the person on macOS and Linux). Lens never edits Claude settings (tested).
- [x] Fixture export unchanged (`33a1743f…2c60c2ef4`); the tests and terminal journeys pass.

End to end (2026-12-12), with every Lens PR (#332 to #354) applied in order:

- [x] All 18 PRs merge onto `feat/lens` in order with no conflict, and `main` merges in cleanly. The result is the same code as #354's branch.
- [x] Lens and session-scanner (rev 417f342) agree on requests, tokens and dollars for every model in session-scanner's `demo/` logs.
- [x] On session-scanner's hand-written test logs they agree except where the rules differ on purpose (`openspec/changes/archive/2026-12-12-match-scanner-pricing/proposal.md`). Four Lens gaps found there were fixed: Codex priority tier, Codex cache-write double count, Claude fast mode, unsplit Claude cache writes.
- [x] Relay: hand-written statusline input with session, path, model and cost fields went in; the relay file kept only time, window, share and reset. `--then` printed the wrapped command's output; an unchanged reading wasn't written again; broken input exited 0. `--source local --json` then showed both Claude windows from the relay.
- [x] The real screen on the demo logs, through Home, Day, Session, token detail, Plan headroom, History, Find and Help: no crash, `q` exits 0.

To decide before launch:

- [x] Pace from readings seconds apart: settled in the Dec 14 review. A pace now needs readings at least 5 minutes apart, so new relay users see "—" until then, not a false "full by".

Not proven here:

- [ ] The relay on a real Claude Code statusline feed (#339 task 0.1). Field names come from Claude's docs and haven't been seen on a live feed.
- [ ] Codex window readings against Codex's own `/status` (#338 task 6.3).
- [ ] Windows and macOS: CI runs the tests and checks the fixture export on both (`test-other-os`); the terminal journeys are Linux only. On Dec 25 the README's PowerShell steps, `--html`, `--open` and the relay with `--then` ran on a GitHub Windows machine in Windows PowerShell 5.1 and PowerShell 7; not yet on a person's own PC, nor against a live statusline.
- [ ] Load time on very large real log folders: checked on one real set only, where #342 cut peak memory by more than 90%.
- [ ] Lens and session-scanner on your own logs: copy `~/.claude` and `~/.codex` into one folder as `claude` and `codex` (`cp -r ~/.claude <folder>/claude`, or `Copy-Item -Recurse $HOME\.claude <folder>\claude` in PowerShell) and run `scripts/compare-session-scanner.py <session-scanner> <lens> <folder>`. Copy, don't link: session-scanner doesn't follow symlinks, so a linked folder gives it 0 files. Copy while no Claude Code or Codex session is running, or a live log can differ by a few requests between the two reads. Codex rollouts with `token_usage_record` lines are where the two count differently; session-scanner's notes put them within 2% on real logs.
- [ ] `--relay --then <command>` waits for the wrapped command. A wrapped statusline that hangs makes the relay hang too, as it would without Lens.

## Releasing a new version

Lens lives on the `lens` branch, apart from vettd-cli's `main` (Kris, Dec 14),
and new Lens PRs target `lens`.

1. **Version PR into `lens`:** the new version in `Cargo.toml` and
   `Cargo.lock`, `docs/release-notes/<version>.md`, and the version, download
   link and notes on older versions in `README.md`. Merge it just before
   tagging: until the release is out, the README's download link leads
   nowhere.
2. **Dry run:** `lens-release.yml` builds and checks all five targets, without
   publishing, on a pull request that changes that file and on a manual run
   (`workflow_dispatch`, which GitHub offers only for workflows that are also
   on `main`, where this one isn't).
3. **Tag** the merge commit on `lens` and push the tag. This publishes:

   ```sh
   git fetch origin lens
   git tag lens-v<version> origin/lens
   git push origin lens-v<version>
   ```

   The workflow refuses a tag that doesn't match `Cargo.toml` or has no
   release notes, before it builds anything. It runs the tests on macOS
   arm64, Linux x64 and Windows, runs `--version`, `--licenses` and the fixture
   export on all five builds (Intel macOS under Rosetta, Linux ARM64 under qemu),
   refuses a Linux build that needs more than glibc 2.34, and publishes a
   pre-release with checksums that is never marked Latest. vettd's own
   release, S3 upload and updater are untouched.
4. **Check the download** on a clean machine: `checksums.txt`, `--version`,
   `--json`, `--open` and the screen once.

Still open, on a real machine: add the relay to Claude Code's `statusLine` as
the README shows, use Claude for a few minutes and check that Plan headroom
shows Claude windows, then compare the Codex windows with `/status`.

## What users need to know

- Run `vettd-lens-preview` in a terminal. `--json` prints the same data for scripts. `--help` lists the rest.
- Dollar figures are API-equivalent estimates, not a bill.
- Claude plan windows need the opt-in relay. To remove it, delete the `statusLine` entry you added and the `~/.vettd/lens` folder.
- Lens reads `~/.claude` (or `CLAUDE_CONFIG_DIR`) and `~/.codex` (or `CODEX_HOME`), changes nothing there and sends nothing anywhere.
