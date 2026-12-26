# Lens preview screen test: results

## Status: waived for Slice 1

- Date: 2026-11-20
- Decided by: the project owner
- Reason: no participants have been recruited yet. The moderated test in
  [screen-test.md](screen-test.md) needs 3–5 people, covering the developer
  and maintainer roles, and none were available before Slice 1.

## What this means

- Slice 1 goes ahead without user evidence. Every design judgment in it is
  labelled expert review.
- No task results exist, so no task becomes a Slice 1 requirement under the
  "pass with changes" rule.
- The automated tui-test journeys (`tui-tests/`) passing is not a substitute.
  They check that scripted key sequences reach the expected screens, not
  whether people find their way there unprompted.
- The test should run before a later slice relies on user evidence. When it
  runs, replace this section with the per-task results.

## Owner feedback after Slice 1 (not test evidence)

On 2026-11-20 the project owner checked the Slice 1 build by eye. This is one
person who knows the tool, so it is a lead for the screen test, not a result.

- Layout at stress scale: "looks good".
- Navigation "still feels hard":
  - Finding things: getting to a particular day or session.
  - Too many key presses to reach a destination.
  - The text is uniform, so screens are hard to scan.
- These line up with screen-test questions 1 (reach the cause of an expensive
  day without being told which keys to press) and 4 (read Home at stress
  scale). The test should watch for them specifically.
- Day partial flag `≥`: "it works, it's hard to figure out what that means
  though". The Day screen's last scope chip now spells it out (`≥ partial:
  total is at least this`) in place of the previous-day comparison, which a
  partial day never has. The screen test should check whether people read
  it unprompted.

## Owner feedback after lens-navigation (not test evidence)

On 2026-11-26 the project owner checked the navigation build (`--corpus
stress`, merged with Slice 1) by eye: it "feels better". They gave no
detail on finding a day or session, key presses, or scanning, so this
does not show which change helped. It is a lead for screen-test questions
1 and 4, not a result.

## Owner real-data check of the navigation build (expert review)

On 2026-11-26 the project owner ran the navigation build on their own
logs (`--source local`). The screen test is still waived, so this is labelled
expert review: one person who knows the tool, not test evidence.

- Week keys 1–7: "all correct". Each opened the expected UTC day.
- 80 columns: "all readable".
- Claude sessions do load. What the owner saw as "Claude not showing" is
  Plan headroom: both Claude windows had no reading, because the relay
  wasn't set up yet. The binary records correctly when given a sample
  reading, so this is setup, not a defect.
- One Codex window showed a share far over 100% at reset, which the owner
  read as wrong. It is the pace projection, not the used share: the use so
  far, carried on a straight line to the reset. The arithmetic is as
  designed (projections over 100% are allowed). Whether the column reads
  clearly enough is an open question for the screen test, not a fix here.

On 2026-11-27 the owner set up the relay and sent a message from Claude Code
in a terminal. The owner asked Claude to judge the rest, so the points below
are Claude's checks, not the owner's verdicts.

- Relay: it works. The relay file has one reading per Claude window, and
  Plan headroom shows the same with source `relay` and `—` at reset (one
  reading). Only terminal sessions add readings: the desktop app's Code tab
  doesn't run `statusLine`, so checks after desktop messages found no file.
- Answer line next to the projection: Plan headroom says "No window is on
  pace to fill before it resets." while a Codex row shows a share far over
  100%. This is by design: the straight line crossed 100% after the
  last reading, and no later reading confirmed it, so it doesn't count
  (`soonest` in `plan.rs`). It reads as a contradiction, so it joins the
  projection's wording question for the screen test.
- Day totals: correct. Each Week row equals its Day view total and a
  recount from the sessions. The days with input add up to the header's
  total.
- `≥ partial` chip: never shown on this data, because no session is
  incomplete. Week marks some days `partial` for a different reason:
  some requests are unpriced, so the dollars are a floor. Opening those
  days shows no `≥` and no chip, only "No comparable previous day", so
  the Week `partial` goes unexplained. This is a wording finding for the
  next slice, not a fix here.
- 80 columns: on days whose scope line carries a total over $10 and "No
  comparable previous day", "All workspaces" is shortened to
  "All w…paces". It is still legible.

## Owner check of session History on real logs (expert review)

On 2026-11-27 the project owner opened History (`h`) on their own logs
(`--source local`). They didn't time it, but called it "quick enough". The
read runs in the background after the first screen, so the wait isn't felt.
This is expert review, not test evidence.

At the owner's request, Claude timed the export on the same logs. Only
counts were printed, and the output file was deleted afterwards. The figures
describe one person's logs, so only the comparison is kept here.

- Time: `--history` takes a little over twice as long as plain `--json` in
  release, because it reads every file, not just the ones changed in the
  last 28 days. A debug build takes three to four times as long as release.
- Memory: History adds less than 1%. The peak was already there with plain
  `--json`, so it comes from the existing readers. The owner
  chose to record it and fix the reader memory in a separate change
  (`stream-local-logs`, below).
- Not covered by the owner's check: the filter, or Enter and Esc on a real
  History row.

## Reader memory on real logs (`stream-local-logs`)

Measured on 2026-11-27 on real logs, release builds, with
`PeakWorkingSet64` sampled every 20 ms. Only counts and numbers were
printed, and every export file was deleted afterwards. "Before" is the
`add-session-history` head. Both builds ran in the same session.

| Command                           | Time, against before | Peak memory, against before |
|-----------------------------------|----------------------|-----------------------------|
| `--source local --json`           | slightly less        | over 90% less               |
| `--source local --json --history` | slightly less        | over 90% less               |

- Cause: one recent Claude log is far larger than the others. The line
  reader read each file whole, then held every parsed line of it at once.
  Reading through a buffer alone cut the peak by about a third. Having the
  Claude reader handle one line at a time brought the rest.
- Output: old and new binaries were run at the same moment and their
  exports compared field by field. There were no content differences in
  `sessions[]` or `history[]`. Requests inside a session can come
  out in a different order from run to run. The old binary does this too,
  so it existed before this change and is not fixed here.


## Real-data gaps fixed (`fix-real-data-gaps`)

Checked on 2026-11-27 on real logs (`--source local`) by a temporary
test that printed only counts and screens with no session or workspace names.
This is Claude's check, not the owner's, and not test evidence.

- Unpriced: every such request was a Codex prompt over 272K input tokens.
  With OpenAI's long-context rates, none is left. No day is partial any more.
- Plan headroom: the answer now says that the window may be full, with its
  last share, when that was read and when the pace filled it, beside the row
  over 100%. Home's first finding names the window, its share and "may be
  full".
- Day scope chips at 80 columns: every day shows every chip whole, the
  dollar total and the change from the prior day included.
- History: typing filtered it by agent and by month, and a nonsense string
  left nothing. Enter on the third filtered row opened
  it over all its requests; Esc came back to the same row with the filter
  kept, and a second Esc reached Home. This covers what the owner's check
  left out.
- Memory and time, release builds alternated three times in one session:
  this change (on `stream-local-logs`) was no slower than the
  `add-session-history` head beyond the spread between runs, and kept the
  lower memory peak.

- Not fixable in Lens: the desktop app's Code tab doesn't run
  `statusLine`, so its Claude sessions add no relay readings. The README
  says so.
