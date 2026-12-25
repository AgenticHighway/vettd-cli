## Why

The dashboard page told people things about their use that weren't so.

- It counted subagents' requests as session length, so someone who hands work
  to subagents was told their sessions are too long.
- Its "a few sessions dominate the bill" card fired on almost anyone with 20
  to 30 sessions: five of 25 even sessions are already 20% of the spend.
- "Looks fine" showed for limit stops when only some limits were counted, and
  for shares of spend when much of the use had no price.
- It filed a whole session on the day it began. A session left open for days
  was missing from the last 7 days, where `--json` and the screen had it.
- Days were UTC, so an evening in Boston counted on the next date.
- One limit stop that was tried six times read as six, and Claude's weekly
  limit wasn't counted.
- "Since Nov 20" read as complete, though Claude Code deletes most session
  logs after 30 days.
- The README's quick start said to download 0.1.1 and run `--open`, which
  0.1.1 refuses.

## What Changes

- Days are the computer's own, on the screen, in `--json` and on the page.
  The export says which day is `today`.
- `sessions[]` and `history[]` entries list what each day held, and the page
  uses it: 7 days on the page equal `--json`.
- A limit stop counts once until it resets, and Claude's weekly limits count.
- Session length is a session's own thread. The concentration card is gone.
- A signal that part of the use can't be judged by says "Not evaluated".
- The page and README say that older logs may be gone, and the README says
  which build has the page.

Prices, the Team view, skill names and the safety card are unchanged.

## Impact

- `limit_hits` falls for anyone who tried again while stopped, and rises for
  anyone stopped by a weekly limit. `date`, `day` and `period` move by up to
  a day for anyone outside UTC, and `period` no longer ends in "UTC".
- New dependency: `jiff`, for the time zone. It reads the system's zone files
  on macOS and Linux and carries its own copy on Windows, and opens no
  connection. `chrono` is marked unmaintained by RustSec.
- Fixture data keeps its UTC days, and its export is unchanged.
- The limit rules are tested on hand-written lines. How a real log looks when
  someone keeps trying is not confirmed.
