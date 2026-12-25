## Why

A resumed or forked Claude Code session copies earlier lines into a new file
under its own session id. Lens drops the copies by request id. When a log has
no request id, which cloud providers and gateways can leave out, it kept one
request per session instead, as ccusage does. So a copied request was counted
and priced twice, though the README says a copy counts once.

## What Changes

- Without a request id, a line in another session's file with the same
  message id, timestamp and token counts is a copy, and the two requests are
  one. A copy keeps all three.
- The same id alone doesn't join two sessions' requests: some gateways reuse
  ids, and dropping a real request would hide spend.
- With a request id, nothing changes.

## Impact

- Requests, tokens and dollars fall for anyone who resumes sessions whose logs
  have no request ids. Lens then counts fewer than ccusage and
  session-scanner on those logs, on purpose.
- Not known: whether this is why a recount of real logs on 2026-12-25 found
  one request fewer than Lens on each of two days.
