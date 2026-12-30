# Lens interaction preview

This Rust development binary runs the proposed Lens interaction on your own
Claude Code and Codex logs, read-only (see "Your own logs" below). Download
a release build (see "Install" below) or build it from this directory with
`cargo run --release --locked` (a debug build reads logs several times
slower). Pass `--json` to export the same data. The preview runs offline
and writes nothing unless you pass `--open`, `--relay` or `--live`. Only `--live` answers
a browser, on this computer. `--help` lists every option and
`--version` prints the version. `--licenses` prints the licences of the
software built into Lens. An argument Lens doesn't know exits with
code 2, and so does opening the screen without a terminal: from a script,
use `--json`.

## Quick start

Lens reads the Claude Code and Codex logs already on your machine and shows
what they used over the last 7 days, with dollars at published API rates.
It only reads: it never edits your logs and makes no network connection.

1. Download the build for your platform from the
   [lens-v0.2.1 pre-release](https://github.com/AgenticHighway/vettd-cli/releases/tag/lens-v0.2.1)
   and check it against `checksums.txt` (file names are under "Install"
   below).

   macOS or Linux (pick the `f=` line for your platform):

   ```sh
   v=lens-v0.2.1
   f=vettd-lens-preview-darwin-arm64.tar.gz   # or -darwin-amd64, -linux-amd64, -linux-arm64
   curl -fLO "https://github.com/AgenticHighway/vettd-cli/releases/download/$v/$f"
   curl -fLO "https://github.com/AgenticHighway/vettd-cli/releases/download/$v/checksums.txt"
   grep "$f" checksums.txt | shasum -a 256 --check   # Linux: sha256sum --check
   tar xzf "$f"
   ./vettd-lens-preview
   ```

   Windows (PowerShell):

   ```powershell
   $v = "lens-v0.2.1"
   $f = "vettd-lens-preview-windows-amd64.exe"
   Invoke-WebRequest "https://github.com/AgenticHighway/vettd-cli/releases/download/$v/$f" -OutFile $f
   Invoke-WebRequest "https://github.com/AgenticHighway/vettd-cli/releases/download/$v/checksums.txt" -OutFile checksums.txt
   $want = ((Select-String $f checksums.txt).Line -split '\s+')[0]
   if ((Get-FileHash $f).Hash -ne $want) { throw "checksum mismatch" }
   .\vettd-lens-preview-windows-amd64.exe
   ```

   The builds aren't signed yet; see "Install" for the one-time macOS and
   Windows prompts.

   Lens stays in the folder you unpacked it in. Below, `vettd-lens-preview`
   is short for `./vettd-lens-preview` in that folder, or
   `.\vettd-lens-preview-windows-amd64.exe` on Windows.

2. It opens on Home: the week's sessions, requests, tokens and
   API-equivalent dollars, a daily chart, and a short "Worth a look" list.
   `↑`/`↓` and `Enter` open a row, `←`/`→` pick a day's bar, `h` lists
   every session on disk, `/` finds a day or session, `Esc` goes back,
   `?` lists every key and `q` quits.

3. If Home shows no sessions and you expected some, check where Lens
   looked. It reads `~/.claude/projects` and `~/.codex/sessions`; set
   `CLAUDE_CONFIG_DIR` or `CODEX_HOME` if yours are elsewhere. A folder it
   can't find is noted when it starts.

4. `vettd-lens-preview --json` prints the same week as JSON (aggregates
   only, no titles, prompts or paths); add `--history` for every session.

5. `vettd-lens-preview --open` opens the dashboard page. Lens 0.1.1 and older
   don't have it and answer `unknown argument --open`.

   It is a page of every session on disk in your browser: usage, spend
   at API prices, and working habits with the rule behind each one. The page
   is built from the same data as `--json --history`, holds workspace labels
   and no titles, prompts or paths, and loads nothing from the network.
   Its Team view shows the planned layout only: no team service exists yet.

   The page holds your whole history, so it is saved in one place, under
   your home folder and never in the folder you run Lens from:
   `~/.vettd/lens/dashboard.html`
   (`%USERPROFILE%\.vettd\lens\dashboard.html` on Windows). On macOS and
   Linux only you can read it. Each run replaces the last page; delete the
   file whenever you like. Lens prints the path: if no tab appears, open
   that file by hand. Some browsers accept the request and show nothing. Set
   `BROWSER` to a program to open the page with that instead. A browser
   installed as a snap, as Firefox is on Ubuntu, may not be allowed to read
   that folder; use `--html` there.

   `vettd-lens-preview --html > lens.html` prints the same page for you to
   save yourself. Keep it outside any repository. In Windows PowerShell
   both `>` and `| Out-File -Encoding utf8` work.

   `vettd-lens-preview --live` opens the same page and keeps it current
   while you work. See "The live page" below.

6. Claude Code deletes most session logs after 30 days unless you raise its
   [`cleanupPeriodDays`](https://code.claude.com/docs/en/settings-reference#cleanupperioddays)
   setting. "Every session" means every one still on disk, so older use may be
   missing from History, `--history` and the page. Only the live page keeps
   anything of its own: daily totals, for Budgets (see "Budgets" below).

7. Claude's 5-hour and weekly plan windows need the opt-in statusline
   relay; see "Claude windows: the statusline relay" below. Codex windows
   come from its logs with no setup.

A model Lens has no published rate for shows as "unpriced", never $0, and
its requests and tokens still count. See "Your own logs" below for exactly
what is read and how sure each figure is.

For tests and development only, `--source fixture` loads a deterministic
12-session synthetic corpus, and `--corpus stress` (anywhere on the command
line, no `--source` needed) a seeded ~2,000-session one. Any other
`--corpus` value, or any `--corpus` with `--source local`, exits with code
2. Most of this README describes the fixture, whose figures are fixed.

The preview renders with [ratatui](https://ratatui.rs) on its crossterm
backend, drawing on stderr so stdout stays free for machine output. It is
its own Cargo workspace, so a broken preview build never affects vettd-cli.
It opens on Home, a dashboard: daily spend with your normal level, where
tokens went by source (an illustrative split, since the fixture doesn't
record sources), and a short Worth a look list whose rows open the older
views below. Render tests use ratatui's `TestBackend` at 80×24, 60×24 and
under `NO_COLOR`.

Plan headroom opens from Home's first finding. It lists each provider
window (Claude and Codex, 5-hour and weekly) with its used share, a
straight-line pace to reset, the reset time and its source: Codex logs, or
the opt-in Claude statusline relay. A window with one reading shows "—"
rather than a guessed pace. On the fixture, window readings are synthetic.

CI runs the preview's checks in its own workflow (`lens-preview.yml`), only
when this folder changes. To run them locally in Docker from this folder:

```sh
docker run --rm -v "$PWD:/w" -w /w -e CARGO_TARGET_DIR=/tmp/target rust:1.88 \
  sh -c "rustup component add clippy rustfmt && cargo fmt --check && \
  cargo clippy --locked --all-targets -- -D warnings && cargo test --locked"
```

### Terminal tests

`tui-tests/` holds black-box journeys that run the built binary in a real
pseudo-terminal at 80×24 and drive it with keystrokes, using Microsoft's
[tui-test](https://github.com/microsoft/tui-test) (`@microsoft/tui-test`,
pinned to 0.1.1) under `node:test`. tui-test 0.1 has no runner or config file,
so shared settings live in `tui-tests/lens.mjs`. The PTY shows both stdout and
stderr, so the stderr-drawn TUI is captured; the bad-`--corpus` test checks
which stream the error uses with a plain `spawnSync`. Needs Node 20+.

From this folder, build once and run:

```sh
cargo build --locked
cd tui-tests && npm ci && npm test
```

`tests/live.test.mjs` runs the live page's scripts in
[jsdom](https://github.com/jsdom/jsdom), which has no screen.

Set `CARGO_TARGET_DIR` or `LENS_BIN` if the binary lives elsewhere. The suite
also runs headless in Docker:

```sh
docker run --rm -v "$PWD:/src:ro" node:22.17.0-bookworm bash -c '
  set -e
  curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain 1.88.0
  . "$HOME/.cargo/env" && cp -r /src /w && cd /w && rm -rf target tui-tests/node_modules
  cargo build --locked -q && cd tui-tests && npm ci && npm test'
```

- Developer. Select Nov 16 and open the contributing sessions. Index rebuild
  (workspace api) accounts for $8.20 of the day's $8.52. Its components
  observed open at Nov 16 / api / Claude scope. Press p to widen that
  component to the week; Esc restores the day scope and selection.
  Shorter paths: on Home, ←/→ chooses a day's bar and Enter opens it, and
  1–7 (Home and Week) opens the period's days directly (Nov 12–18 on the
  fixture). `/` finds a day ("nov 16"), a session by name or workspace, or
  a component. Home/End (or g/G outside
  Find) jump to a list's first or last row. On lists, figures are bold and
  workspace and agent columns are muted.
- History. Press h on Home, Week, a day or a session to list every session,
  newest first: start date, agent, name, requests and dollars. On the
  fixture it lists the corpus's sessions (1,991 on `--corpus stress`).
  Type to filter by name, workspace, agent or date ("nov 17"); Backspace
  removes a character. Enter opens the session over all its requests, and
  Esc returns to the same filter and row, then to where you pressed h.
- Maintainer. Press i. Narrow with w (workspace: every workspace in the
  loaded corpus, in sorted order), a (agent), Tab (type) and e (evidence);
  x clears. The header shows the scope, result count and
  snapshot time. Open a component, then an exact copy, to see its locator,
  artifact, scan, resolution, competing copies and observations of the
  same artifact. Stage disable previews the predicted outcome; Apply is
  in memory only.

See "Connected slice" below for the corpus and identity rules.

The direct filter follows the keyboard conventions of [K9s](https://k9scli.io/topics/commands/).
Grouping the subagent under its parent follows the trace-tree pattern in
[LangSmith](https://docs.langchain.com/langsmith/cost-tracking). Rates, calls,
context attribution and grade evidence are illustrative fixture values.
The fixture never treats partial skill signals as definitive usage totals.
The chart toggle previews USD and request counts. When every day with data
is at least half the peak, as on the stress corpus, Home's chart starts from
a raised baseline so the differences between days show. Its title then names
the axis start, for example `from $1474`. Long workspaces and model IDs are
shortened in the middle (`platf…tress`) so totals and costs stay whole and
aligned. In a day's session list, a partial session's total ends with `≥`
(at least), the day's title says `≥ partial`, and its last scope chip says
`≥ means at least` in place of the previous-day comparison. A day or session
is partial when some input is incomplete or, in USD, some request has no
rate; Week and Day agree on which days those are. A day that can be compared
says how it changed, for example `+$7.69 vs prior day`.
Upstream count breakdowns by trigger, tool, class and MCP remain Phase 1
parity work.

## Install

Release builds are attached to each `lens-v*` pre-release on
[GitHub Releases](https://github.com/AgenticHighway/vettd-cli/releases),
one file per platform, plus `checksums.txt`:

| Platform | File |
|---|---|
| macOS, Apple Silicon | `vettd-lens-preview-darwin-arm64.tar.gz` |
| macOS, Intel | `vettd-lens-preview-darwin-amd64.tar.gz` |
| Linux, x86_64 | `vettd-lens-preview-linux-amd64.tar.gz` |
| Linux, ARM64 | `vettd-lens-preview-linux-arm64.tar.gz` |
| Windows, x86_64 | `vettd-lens-preview-windows-amd64.exe` |

```sh
# macOS or Linux: check, unpack, run
f=vettd-lens-preview-darwin-arm64.tar.gz
grep "$f" checksums.txt | shasum -a 256 --check   # Linux: sha256sum --check
tar xzf "$f"
./vettd-lens-preview
```

The Linux builds need glibc 2.34 or later: Ubuntu 22.04, Debian 12,
RHEL 9, Fedora 35, Amazon Linux 2023 or newer. On an older system, or on
Alpine (musl), build from source as below.

On Windows, check the file with
`Get-FileHash .\vettd-lens-preview-windows-amd64.exe` against
`checksums.txt`, then run it from a terminal (PowerShell or Windows
Terminal); it has no window of its own.

The builds aren't signed or notarized yet. macOS blocks a downloaded
binary the first time: after checking the sum, run
`xattr -d com.apple.quarantine vettd-lens-preview`. Windows SmartScreen may
warn about an unknown publisher; choose "More info", then "Run anyway".

The licences of the software built into Lens come with every download:
`vettd-lens-preview --licenses` prints them, the macOS and Linux files hold them
as `vettd-lens-preview-licenses.txt`, and a release lists that file on its own.
The text is `licenses/THIRD-PARTY.txt` here. After adding or updating a
package, run `scripts/third-party-licenses.py`.

To build instead, with Rust 1.88 or later, check out the `lens` branch
(`git clone -b lens https://github.com/AgenticHighway/vettd-cli`) and run
`cargo install --locked --path tools/lens-preview` from the repository root.
Lens lives on that branch, apart from vettd-cli's `main`.

## The live page

`vettd-lens-preview --live` opens the dashboard in your browser and keeps it
up to date while Claude Code and Codex work. (Lens 0.2.1 and older don't have
it.) The line at the top says that it is live, when the numbers last changed,
and which sessions made a request in the last 5 minutes; select one to open it.
Your tab, range, filter, sort order and place on the page stay as they are when
numbers change.

- The first read goes through every log, newest first, and the page fills as
  it goes. After that Lens looks for changes every second and reads only what
  a log gained. On a large set of made-up logs a new request showed after 1 to 2
  seconds. `node scripts/measure-live.mjs` measures it on your
  computer, with the same made-up logs.
- It stays live until you press Quit on the page or Ctrl+C in the terminal, or
  close the terminal. The page then says that it isn't live and since when.
  Within 20 seconds of the page being closed or put in the background, Lens
  stops looking every second. It then looks every 15 minutes, to keep the
  daily totals and the budget warnings up to date.
- Running the command again while it is live opens another tab of the same one.
- Lens listens on 127.0.0.1 only, so no other computer can reach it. The address it
  opens holds a key that is new each time; without it Lens gives no figures. It
  also refuses other web sites. If you share this computer with someone who is
  signed in at the same moment, use `--open` instead: starting a browser can show
  them the address.
- It uses port 4517, or 14517, 24517 or 34517 if that is taken. Set
  `VETTD_LENS_PORT` to choose one.

### Budgets

The Budgets page, which only `--live` has, shows what each project has spent
this month against a budget.

- Projects. Lens finds them in the folders your Claude Code and Codex logs
  name, and the page shows the biggest first, with the smaller ones folded
  under them beside their total. Copies and worktrees of one repo are one
  project, and so are repos of one owner whose names start with the same word,
  parts of one app side by side, and folders whose files use only each other. A
  match that rests on a name alone isn't made: the page asks you once, and that
  spend waits on a line of its own. Folders with a name made for one chat or one
  try, like `scratch-2026-01-05-4be1f0`, are one project, "One-off folders",
  unless they name a repo or have a word of their own in the name. To tell what a folder is, Lens looks at folder names, `.git/config`,
  git's list of worktrees, and the project's `package.json`, `Cargo.toml` and
  the like. Groups start as the repos' owners. Press "Join or group projects" to
  tick projects and join them into one or move them to a group. A project's own
  panel renames it and splits a part off. A project put into another goes by what
  is set there, and has its own settings again once you split it off. Lens
  remembers what you say, and you can take it back.
- Budgets. On the 1st, a project gets its last four weeks' spend, scaled to the
  month, plus a quarter, and keeps it all month. A new one gets its budget on its
  eighth day. Type your own number and it wins, until you ask for Lens's again.
- Where it went. Press a project for this month by day and by model, last month's
  total, and its costliest sessions, each of which opens from there. Those need
  their logs, so one that Claude Code deleted isn't among them.
- Warnings. They start at 80% and 100% of a budget. Set other percentages for
  all projects or for one. A warning shows on the page until you dismiss it, once a
  month for each percentage, and says whether the month still ends inside the
  budget at its present pace. If Lens is your Claude Code status line (see "Claude
  windows: the statusline relay" below), it also shows there, in sessions of
  that project. The status line goes by what the live page's Lens saw last, so it
  says nothing new while `--live` isn't running.
- The first count. While Lens reads your logs, the page shows what each project
  has spent so far, and budgets once every log is read. Later starts show the
  totals Lens kept at once, and bring them up to date.
- What isn't in it. Work done in the cloud leaves no log on your computer and
  isn't counted. Dollars are published API prices, not a bill.

Lens keeps three small files for this in `~/.vettd/lens`, which on macOS and
Linux only you can read:

| File | Holds |
|---|---|
| `days.json` | For each day, agent, project folder and model: how many requests, their tokens and dollars, and a short number for each request, so that none counts twice. Also which repo each folder was. |
| `answers.json` | What you set: names, groups, budgets, percentages, and which folders belong together. |
| `status.json` | Your projects' folders and this month's warnings, for the status line. |

They hold no title, prompt, answer, file name or code. Delete `days.json` to
forget the totals: Lens starts again from the logs still on disk. A file that
Lens can't read, or that a newer Lens wrote, is left as it is, and the page
says so.

## Your own logs: `--source local`

Lens reads your own logs by default (`--source local` says so
explicitly). It builds Home, the daily and session views and Plan headroom
from them, and `--json` exports them:

- Claude Code: `~/.claude/projects/*/*.jsonl` and every `*.jsonl` under
  each session's `subagents/`, workflow agents included
  (`CLAUDE_CONFIG_DIR` replaces `~/.claude`).
- Codex: `~/.codex/sessions/**/*.jsonl`, `~/.codex/archived_sessions/` and
  `~/.codex/session_index.jsonl` for titles (`CODEX_HOME` replaces
  `~/.codex`). Codex can pack logs unused for a week as `.jsonl.zst`. Lens
  reads those too, unpacking them in memory and writing nothing. A log there
  in both forms counts once, from the plain one. Lens 0.2.0 and older read
  only plain logs, so they leave packed ones out.

A log that can't be read never stops the rest and is never left out
silently: stderr, Home, History and the page say how many weren't fully
read. `skipped_logs` in the export counts them per agent by why: `unopened`
(permissions, a lock), `damaged` (a compressed log that is damaged, cut short
or far too large once unpacked; what came before that point still counts) and
`unknown` (a Codex file in a form Lens doesn't know, or with no session in
it). None of these names a file. Home and plain `--json` cover files changed
in the last 28 days; History, `--history` and the page cover every file.

Requests can be missing from a figure even when every log was read, and Lens
says so where that happens. A request with no published price counts, but adds
no dollars, so the total starts with `≥` (at least) and Home says how many
there are. The log of a forked Codex thread can open with requests that may be
copies of another thread's. If no log that Lens read has the original, and nothing in the log
settles it, Lens doesn't count them, though they may be use that is recorded
nowhere else. Home,
History, the page and stderr give the number, and the export has it by agent
and date: `left_out_requests` for the week, `history_left_out_requests` for
every log.

The period is the 7 days ending today. A day runs from midnight to midnight
in your computer's time zone (or the one `TZ` names), on the screen, in
`--json` and on the page. Lens 0.1.1 and older used UTC days, so an evening in
Boston counted on the next date. For the dashboard, files untouched for 28 days are
never opened; newer ones also feed the 4-week count of limit stops. A missing
directory gives that agent no sessions; it is noted on stderr and named on
Home ("Codex: no logs in ~/.codex"). With no logs at all, Home says "No
Claude Code or Codex logs found" rather than show an empty week, and
`--help` lists where Lens looks.

History (h) reads every log file, however old, on a background thread
once the first screen is drawn, so startup is unchanged. Until it
finishes, History says it is still reading and how many files it has read
out of how many it found ("Finding log files…" before it has found any).
If that read crashes, History says it stopped and why, and the dashboard
is unaffected. A session that began before the period shows
only its in-period requests on a day, and all of them in History. Plain
`--json` never reads History. `--json --history` does the full read before
printing (slow by design on a large history) and adds a `history` array,
newest first, with the same fields and identifier rules as `sessions`.
`--history` without `--json` exits with code 2.

What you see, and how sure it is:

- Requests and tokens are read from usage fields, each request counted
  once even when streamed over several lines or copied into a resumed
  session. Claude requests are counted as ccusage counts them (message id
  with request id), except that where a log has no request ids, as with some
  gateways, a copied request still counts once, not once per session. Older
  Codex rollouts with no usage records are read from their `token_count`
  events, as ccusage reads them. A log whose header says that it was forked
  skips the requests it copied from that thread; a subagent that was started
  afresh has none. Codex before 0.136 didn't always say so, and there Lens goes
  by the time too. Codex began to log usage records in 0.153, of September 2026.
  A thread that went on across that counts its requests from before too. After
  a log's first record only records count, so what an older Codex adds to such a
  thread is missing; the script below reports that.
- Dollars are **API-equivalent**: published API rates from
  `src/pricing.rs` (dated, with their source page), so what the usage
  would cost on the API, not what a plan charges. Every model's rates come
  from its maker's own pages, retired models included. Three figures no maker
  prints any more, and `src/pricing.rs` names where each comes from: Sonnet
  4.5 prompts over 200K, fast mode on Opus 4.6 to 4.8, and flex on GPT-5,
  its mini and nano, o3 and o4-mini. A request pays the price of its own day
  (Pacific time): usage from before a price change keeps the old price. A
  Codex prompt over 272K input tokens pays the published long-context rate.
  Claude fast mode and Codex's fast, ultrafast and flex tiers pay their
  published multiple of the standard price. For Opus 5.6 fast mode that is
  Anthropic's own price on Google Cloud. Where Google sets the price it can
  differ, and Lens doesn't tell the two apart. Microsoft Foundry's fast
  models (`claude-opus-5-5-fast` and so on) pay the fast rate by name. Claude
  requests that ran only in the US cost 1.1x.
- Only a model the table names has a price. A new version
  (`claude-opus-5-7`), a variant (`gpt-5.3-codex-spark`) or a tier with no
  published rate is "unpriced", never $0 and never an older model's rate:
  its requests and tokens still count.
- `scripts/check-prices.sh` downloads both makers' pricing pages and names
  every price that changed, model that is new or gone, and price table,
  footnote or promotion it doesn't know. It needs a network and Cargo, and is
  not part of Lens, which opens no connection. GitHub runs it on pull requests
  that touch the prices; the daily run is `lens-prices.yml` on `main`. It
  doesn't cover the shut-down OpenAI models, what Amazon and Google charge, or
  past prices. Once a new footnote or promotion has been read, copy it into
  `tests/data/prices/`, and the check stops naming it.
- Codex logs a cache write but not whether it lasts 30 minutes or 12 hours.
  Lens charges the 30-minute rate, OpenAI's default and the cheaper one, and
  marks the session partial, so its cost is a minimum.
- `scripts/compare-session-scanner.py` runs Lens and session-scanner on
  the same logs (session-scanner's `demo/` folder works) and compares
  requests, tokens and cost per model. Requests and tokens should match,
  except where a resumed session copied requests that have no request id.
  Cost can differ where a price changed and the two use different prices.
  The differences left on its test logs are deliberate, and listed in
  `openspec/changes/archive/2026-12-12-match-scanner-pricing/proposal.md`.
- `scripts/count-codex-logs.mjs` counts this machine's Codex logs a second
  time, without Lens's code or its rule for copies, and compares the two
  request by request: every one that Lens doesn't count has to be one it says
  it left out. It also checks that no response id in any file went uncounted,
  and each log's total against the one Codex keeps, which can start again from
  zero. The top of the script says what it can't catch. It needs Node 22.15 or
  later, only reads, and prints dates, models and totals, no names or paths.
- Codex 5-hour and weekly windows come from Codex's own `rate_limits`.
  Claude windows come from the opt-in statusline relay (below), since
  Claude writes them only to the statusline.
- A limit stop counts once, however often you tried again while it held:
  Claude's 5-hour and weekly limits by the reset time the log gives, and
  Codex's until its next request gets through. The logs these rules were
  tested on are hand-written, so check the count against your own memory of a
  week before you lean on it.
- "Where tokens went" and Codex skill uses are **estimated** (from block
  sizes and `SKILL.md` reads) and say so. Token detail states the method
  and what isn't counted.
- Nothing synthetic is shown. No log records configured copies or load
  order, so the component inventory and its views exist only on the
  fixture: `i` does nothing, and Find lists days and sessions only.

It is read-only and offline: logs are opened for reading only and no
connection is made (`--live` answers this computer alone). Nothing is written,
except the one page `--open` saves and the totals `--live` keeps, both under
your home folder. Session titles appear only in the TUI.
The export holds aggregates only. Each session carries a workspace label,
the last folder of its working directory (`cwd`); beyond that there are no
titles, prompts, paths, project folder names, skill or MCP server names,
or IDs. It prints to stdout only when
asked. Reading a large history takes a few seconds; "Reading local logs…"
shows on stderr meanwhile.

If reading is slow, `VETTD_LENS_TIMING=1` prints where the time went on
stderr, for the startup read and for `--json --history`: per agent, files
found, megabytes read, the time to find, read and join them, and the five
slowest files by size and time. Files are read several at once, so the
slowest files' times overlap. It names no file, so it can be pasted to
whoever is helping:

```
VETTD_LENS_TIMING=1 vettd-lens-preview --source local --json --history > /dev/null
```

In PowerShell: `$env:VETTD_LENS_TIMING=1; vettd-lens-preview --source local --json --history > $null`.

### Claude windows: the statusline relay

Claude Code writes its 5-hour and weekly usage only to a statusline
command's stdin, never to its logs. To show them, opt in to the relay:
`--relay` reads that stdin, appends the readings to
`~/.vettd/lens/relay.jsonl` and prints `5h 23% · 7d 41%`. `--source local`
then reads the file.

1. Install the binary (see "Install" above) or build it with
   `cargo build --release --locked` in this folder.
2. Add a `statusLine` entry to `~/.claude/settings.json` yourself (Lens
   never edits Claude's settings), with the binary's absolute path:

   ```json
   "statusLine": {
     "type": "command",
     "command": "/absolute/path/to/vettd-lens-preview --relay"
   }
   ```

3. To keep an existing status line, chain it: `--relay --then "<your
   current command>"`. The relay records first, then prints your
   command's output instead of its own.

When the project you are in has passed a budget warning, the relay adds it:
`5h 23% · 7d 41% · falcon is past 80% of its June budget`, or on a line of its
own under your command's output. See "Budgets" above.

Each line in the file holds only `t` (when, Unix seconds), `w`
(`five_hour` or `seven_day`), `pct` and `resets_at`. Nothing else from the
statusline input is kept: no session, path, model or cost. An unchanged
reading isn't written again, and records older than 35 days are pruned at
most once a day. The relay always exits 0 and reports problems on stderr
only, so it can't break your status line. `--relay-file <path>` moves the
file, for both the relay and `--source local`. Remove the `statusLine`
entry and the file to stop.

Only Claude Code in a terminal runs `statusLine`. The Claude desktop app's
Code tab doesn't, so its sessions add no readings: if you work mostly
there, the Claude rows show the last terminal reading, or "reset; no relay
reading since" once that window has reset. Lens has no other source for
these numbers and doesn't guess them.

Without a relay file, the Claude rows on Plan headroom say "relay not set
up". With one, they follow the same rules as Codex windows, and "Claude
weekly ended at" lists how the last weekly windows ended, saying how many
weeks the relay has seen when that is fewer than 4.

When a window's pace filled it before now but no newer reading confirms
it, Plan headroom says it "may be full", with its last share and when the
pace filled it, rather than "No window is on pace to fill". Home's first
finding says the same.

## Five phases

1. Local Lens in Vettd. Preserve the existing TUI capabilities, ingest
   canonical Claude and Codex records, run offline without per-run writes,
   and measure historical identity coverage early.
2. Historical reports. Explain dated changes by session, project and model.
   Compare equivalent rows with pinned prices, time zone and reference
   release. Reconcile the source lock at ccusage 20.0.49 with the roadmap
   target of 20.0.51 before running parity checks.
3. Live blocks and statusline. Separate freshness, provider limits, local
   estimates and coverage. Release watch independently of statusline
   latency work. See the [Claude statusline inputs](https://code.claude.com/docs/en/statusline)
   and [ccusage block reports](https://ccusage.com/guide/blocks-reports).
4. Cost and trust. Require version-matched scan evidence before displaying a
   skill grade. Retain unmatched spend, represent MCP verification separately
   and evaluate task effectiveness with task outcomes.
5. Additional adapters and optional directory contributions. Release adapters
   independently of a sharing service. Keep raw data local. Require separate
   opt-in and exact payload review for any directory contribution.

D1–D6 remain pending. Validate both walkthroughs with a person before
expanding the preview or choosing the production command and crate layout.

## Interaction design

| Pattern | How Lens uses it |
|---|---|
| [btop resource meters](https://github.com/aristocratos/btop) | A compact weekly chart pairs exact costs with a common scale. Gaps and partial input stay visible. |
| [htop tree view](https://github.com/htop-dev/htop/blob/main/htop.1.in) | A session keeps its main model and subagent together and opens into per-worker token counts. |
| [Yazi preview](https://yazi-rs.github.io/docs/quick-start/) | Moving the selection shows the day's cost change, the session's components, or the entity's usage before opening it. |
| [Lazygit incremental filtering](https://github.com/jesseduffield/lazygit/blob/master/docs/Searching.md) and [K9s key conventions](https://k9scli.io/topics/commands/) | Slash opens lookup from any view. Editing the query filters immediately. Enter opens the highlighted row, Esc restores the prior view, and ? shows keys. |

The preview pane folds away in a narrow terminal. The row marker, numeric
chart labels and Enter hint still identify focus and the pending action.
`NO_COLOR` uses reverse video for selection. All views derive their figures
from the same synthetic corpus that the JSON export returns.

For a human walkthrough, start at Home with no instructions. See whether
the developer can predict what Enter will open from the chart and whether
the maintainer can find a known skill without choosing a date. Ask each
person to go Back after opening evidence and describe the scope they land in.
The full protocol, its tasks and the gate decision rule are in
[docs/screen-test.md](docs/screen-test.md).

## Component inventory

On the fixture only, press i from Home to browse installed skills, native
tools and MCP servers. Slash lookup opens the same component detail. From review-kit,
compare the workspace and user copies, then inspect observed versions and
signals. The synthetic 1.5 workspace copy has no matching scan. The 1.4
user copy has a fixture match. Historical records retain unknown versions.

Observed versions open into trigger or method counts and contributing
sessions. Each observation retains its historical version, signal names,
and estimated context cost. MCP method names are shown where recorded.
The exec wrapper shows wrapper calls and unknown inner commands. The
installed release-notes fixture has no observed use in the period.

Press Tab in Component inventory to filter by type. Open the workspace
copy of review-kit and select Stage disable. The preview names the target,
agent, and workspace, and shows the change from workspace 1.5 to user 1.4.
Esc cancels. Enter applies the simulation for the current run. Stage
re-enable restores the fixture override. This workflow uses a fixture
precedence rule and in-memory state. The JSON export contains the starting
fixture inventory and historical signals.
 
The request toggle changes the day chart, comparison, and session order.
Unpriced sessions show token evidence alongside an explicit pricing state.
Each named method or trigger opens matching observations. Real adapter
resolution, persistent config changes, and production identity remain pending.


## Connected slice

This section supersedes the component-inventory walkthrough above.

- Corpus. Workspaces api and web. review-kit 1.5 appears in both workspaces
  under different artifact identities (sha:7b20 and sha:e913). Only the api
  artifact has a fixture scan. Under Claude, the api workspace copy overrides
  the user 1.4 copy and falls back to it when disabled. The web Codex copy
  has unknown resolution. The corpus also includes historical observations
  with unknown versions, a partial Nov 18 session, an unverified MCP
  connection, and the qa-pack plugin with two linked children. It also
  includes a documented Claude Code hook and an unrecognized `tools.yaml`.
- Identity. Scan evidence and observation-to-copy links match by artifact
  only. A shared display name or version label never confers either.
  Historical observations are read-only and are never change targets.
- Scope. Each result shows workspace, agent and period. The scope travels
  with the view, so Esc restores the earlier scope, selection and scroll.
- Changes. Previews name the exact copy, locator, context, current and
  predicted resolution, and the basis for the prediction. Unsupported
  resolution previews an unknown outcome. Apply and re-enable affect only
  process-local state. The JSON export holds the starting fixture only.
