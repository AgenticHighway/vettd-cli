# Proposal

## Why

The page shows what was used and what it cost. Neither gives a person who runs
many agents something to do this week. One thing in the logs does: work that
was started and never finished. A plan limit stops a session at night, an agent
asks a question in a window that was closed, or edits sit in a folder nobody
went back to. Neither agent lists these. Claude Code's agent view covers
background sessions, and its `/resume` picker doesn't say which sessions
stopped early. After 30 days Claude Code deletes the log, and with it the
chance to reopen the session.

## What Changes

- The page `--open` saves starts with "Left unfinished": sessions from the last
  28 days, quiet for 12 hours, that stopped before their turn was over or that
  were the last to edit a file git says is uncommitted. Claude Code and Codex
  are in one list.
- Each row gives the title, project, agent, day, API price so far, why it is
  listed and the command that reopens it.
- Titles and ids go on that page only. `--html` and `--json` don't change.
- Lens runs `git status` and `git log` for that page, reading only.

## What it doesn't do

- It doesn't use an agent's own checklist. Claude Code gives its newer models
  no checklist tool by default (code.claude.com/docs/en/agent-sdk/todo-tracking),
  so most new sessions have none.
- It doesn't judge the last message. "Want me to add tests?" may be an offer or
  a question that holds the work up, and the log doesn't say which.
- It doesn't list commits that were never pushed. After a squash merge and a
  deleted remote branch, finished work looks the same.
- It remembers nothing between runs, so a row can't be dismissed.

## Impact

- `src/local/unfinished.rs` (new), `src/local/claude.rs`, `src/local/codex.rs`,
  `src/local/mod.rs`, `src/main.rs`, `src/dashboard.html`.
- No new dependency. Without git the list still has the sessions that stopped.

Everything here was tested on made-up sessions. Whether the list is worth
opening each week depends on what it finds in a real person's logs.
