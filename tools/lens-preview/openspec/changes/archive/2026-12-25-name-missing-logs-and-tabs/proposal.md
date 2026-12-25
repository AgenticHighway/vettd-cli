# Proposal

## Why

Two gaps from the first run on real logs (2026-12-24):

- Lens found no Codex logs, and the dashboard page didn't say so. The page
  looked complete.
- `--open` reported no error, but the browser showed no tab. The system's
  opener had accepted the request, which is all Lens can see. Opening the
  saved file by hand worked.

## What Changes

- When one agent has no session in the whole history, the page's source
  line names it and says where Lens looks. It reads the export's own
  sessions, so the export is unchanged. The same rule covers Claude Code.
- After the opener succeeds, `--open` prints a second line: if no tab
  appears, open that file by hand. The first line already names the file.
  `--help` and the README say the same.

## Impact

- `src/dashboard.html`, `src/main.rs`, README.
- `--json`, `--html`'s data and exit codes are unchanged.

Not covered: the page can't tell a missing log folder from an empty or
unreadable one. The terminal's Home and stderr already do.
