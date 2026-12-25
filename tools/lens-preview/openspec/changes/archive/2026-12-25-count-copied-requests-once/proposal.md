## Why

A resumed or forked Claude Code session copies earlier lines into a new file
under its own session id. Lens drops the copies by request id. When a log has
no request id, which cloud providers and gateways can leave out, it kept one
request per session instead, as ccusage does. So a copied request was counted
and priced twice, though the README says a copy counts once.

## What Changes

- Without a request id, a `msg_` or `resp_` id is one request across every
  file, and any other id is one per timestamp across every file. A copy keeps
  its line's timestamp.
- With a request id, nothing changes.

## Impact

- Requests, tokens and dollars fall for anyone who resumes sessions whose logs
  have no request ids. Lens then counts fewer than ccusage and
  session-scanner on those logs, on purpose.
- Not known: whether this is why a recount of real logs on 2026-12-25 found
  one request fewer than Lens on each of two days.
