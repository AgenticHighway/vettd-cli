# Proposal

## Why

A launch check on 2026-12-13 ran Lens and session-scanner on one real
Claude Code history. Codex matched exactly; Claude did not. Lens found
about 39% of the unique Claude requests session-scanner found. Claude Code
writes workflow agents' transcripts to
`<session>/subagents/workflows/<run>/*.jsonl`, one level deeper than the
`subagents/*.jsonl` Lens read, and most of the missing requests were only
there. Both tools count a request once by message id and `requestId`, so the
gap was coverage, not double counting.

## What Changes

- Claude subagent transcripts are read at any depth under a session's
  `subagents/` folder. They roll up to their session and still count once.
- The README says plainly that the export carries each session's workspace
  label, the last component of its `cwd`, and no other part of a path.
