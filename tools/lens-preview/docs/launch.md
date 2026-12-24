# Launching Lens

Lens is a single read-only binary that runs on the user's own machine. It
has no server, no accounts, no keys and no network use, so "deploy" here
means getting a tested binary to people and telling them how to use it.

Today Lens ships in no release: `release.yml` builds only `vettd-cli`, and
`tools/lens-preview` is its own Cargo workspace. How it reaches users is
the one decision left before launch (step 4 below).

## Pre-launch checklist

Done (2026-12-12), checked on the release build:

- [x] Empty home, no Claude or Codex folders: Home shows "No sessions in the last 7 days", exit 0.
- [x] Broken log lines, binary junk, cut-off JSON: skipped, no crash.
- [x] JSON nested 200,000 levels deep in a log line or on relay stdin: refused, no crash.
- [x] Terminals down to 20×5, every top-level key: no crash.
- [x] Titles and folder names holding terminal escape codes: shown as plain text; no escape code reaches the terminal.
- [x] `--help`, `--version`, a mistyped flag, and no terminal: each gives a plain message.
- [x] A panic while the screen is up restores the terminal before the message prints.
- [x] Dependencies: ratatui, serde and serde_json only; no network crate. `cargo audit` clean after updating serde_json to 1.0.157 (RUSTSEC-2026-0649, -0650, -0659). CI now runs `cargo audit` on Lens.
- [x] No socket opened: CI runs fixture and local JSON, History, the relay and all 14 terminal journeys under strace (`scripts/check-no-network.sh`, Linux) and fails on any socket, connect, bind, listen or accept. It checks itself by tracing a test socket first. A command you pass to `--then` is yours and is outside the check.
- [x] Writes: only two options write, one file each. `--relay` writes `~/.vettd/lens/relay.jsonl` (four numbers per reading), and `--open` writes `~/.vettd/lens/dashboard.html` (the dashboard page, readable only by the person on macOS and Linux). Lens never edits Claude settings (tested).
- [x] Fixture export unchanged (`33a1743f…2c60c2ef4`); 282 tests and 14 terminal journeys pass.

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
- [ ] Windows and macOS: CI runs the tests and checks the fixture export on both (`test-other-os`); the terminal journeys are Linux only. The relay's Windows path (`cmd /C`) is unit-tested, not run against a live statusline.
- [ ] Load time on very large real log folders beyond the owner's (1.84 GB peak before #342, 128 MB after).
- [ ] Lens and session-scanner on your own logs: copy `~/.claude` and `~/.codex` into one folder as `claude` and `codex` (`cp -r ~/.claude <folder>/claude`, or `Copy-Item -Recurse $HOME\.claude <folder>\claude` in PowerShell) and run `scripts/compare-session-scanner.py <session-scanner> <lens> <folder>`. Copy, don't link: session-scanner doesn't follow symlinks, so a linked folder gives it 0 files. Copy while no Claude Code or Codex session is running, or a live log can differ by a few requests between the two reads. Codex rollouts with `token_usage_record` lines are where the two count differently; session-scanner's notes put them within 2% on real logs.
- [ ] `--relay --then <command>` waits for the wrapped command. A wrapped statusline that hangs makes the relay hang too, as it would without Lens.

## Steps to launch, in order

Times are rough guesses for one person who knows the code.

1. **Review the stack** (JTP75: #332–#344; Kris: #350–#353 and this PR). The review guide gives the order and where to look. About 3–5 hours for the 13-PR stack, 1 hour for the rest.
2. **Merge into feat/lens in order**, retargeting each next PR after its base merges. About 30 minutes. Nothing may be force-pushed.
3. **Live checks on a real machine** (Kris): add the relay to Claude Code's `statusLine` as the README shows, use Claude for a few minutes, then check Plan headroom shows Claude windows; compare Codex windows with `/status`. About 20 minutes.
4. **Decide how Lens reaches people** (Kris and JTP75), one of:
   - **Inside the vettd release:** build `vettd-lens-preview` in `release.yml`'s existing five-target matrix and attach it to each `v*` release. Lens versions with vettd. About 1 hour to add and test. Mind the S3 job: it collects every `vettd-*` artifact for the self-updater, so Lens's artifacts need names outside that pattern.
   - **Its own release (ready):** `.github/workflows/lens-release.yml` builds the same five targets on a `lens-v*` tag, runs the tests on macOS arm64, Linux x64 and Windows, runs `--version` and the fixture export on all five builds (Intel macOS under Rosetta, Linux ARM64 under qemu), refuses a Linux build that needs more than glibc 2.34, and publishes a pre-release that is never marked Latest, with checksums. Lens versions on its own and vettd's release, S3 upload and updater are untouched. On a pull request or manual run (even one started on a tag) it builds and checks only. The release text is `docs/release-notes/<version>.md` (0.1.0 and 0.1.1 so far); the workflow refuses a tag without its notes file before building anything. Launching this way is: merge into `lens`, then push the tag `lens-v0.1.0` on it.
   - **Build from source only:** `cargo install --path tools/lens-preview`. No release work; only people with Rust can use it.
5. **Decide on Windows CI** (Kris): the release already builds on Blacksmith's Windows runner; running tests there too costs runner minutes on every Lens PR. About 15 minutes to decide, 30 to add.
6. **Keep Lens on its own branch** (Kris, Dec 14): Lens lives on `lens`, apart from vettd-cli's `main`. #347 and #355–#360 merged into `main` on Dec 14 and moved to `lens` on Dec 15, and new Lens PRs target `lens`.
7. **Tag the release** that step 4 chose (`lens-v0.1.0` for its own release, on a `lens` commit), then download the built binary on a clean machine and run `--version`, `--json` and the screen once. About 30 minutes.

## What users need to know

- Run `vettd-lens-preview` in a terminal. `--json` prints the same data for scripts. `--help` lists the rest.
- Dollar figures are API-equivalent estimates, not a bill.
- Claude plan windows need the opt-in relay. To remove it, delete the `statusLine` entry you added and the `~/.vettd/lens` folder.
- Lens reads `~/.claude` (or `CLAUDE_CONFIG_DIR`) and `~/.codex` (or `CODEX_HOME`), changes nothing there and sends nothing anywhere.
