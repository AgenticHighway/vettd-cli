## Why

History reads every log file on a background thread. If that thread
panicked, nothing told the screen: History said "still reading" until the
person quit, and the panic message was printed over the TUI.

## What Changes

- History's reader runs on a named thread that catches a panic and sends
  why it stopped. If the reader ends without sending its sessions, or the
  thread can't start, History says the read stopped, with the reason, and
  lists no rows. The dashboard is unaffected.
- The panic hook prints nothing for History's thread, since History shows
  the reason on screen.

## Impact

- `src/main.rs`, `src/app.rs`, `src/model.rs`, `src/views.rs`;
  new `session-history` requirement "History says when its read stopped"; README;
  requirement coverage.
