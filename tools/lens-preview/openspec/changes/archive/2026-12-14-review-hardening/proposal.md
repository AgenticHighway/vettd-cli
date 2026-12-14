# Proposal

## Why

An adversarial review on 2026-12-14, before the merge to main, found two
issues that would hit first users and several smaller ones:

- Pace drew a straight line through relay readings seconds apart, so a new
  relay user saw "full by" alarms in their first minutes.
- The Codex reader held each whole rollout in memory, about 27 times the
  file size, against the spec's line-at-a-time rule.
- Folder walks followed symbolic links: a link loop hung Lens.
- A model variant with no entry (`gpt-5-codex-mini`) took its base model's
  price.
- The relay dropped the person's own status line when there was no home
  directory, blanked it on non-UTF-8 output, and panicked on a closed stdout.
- Absurd token counts or dates in a damaged log could overflow.

## What Changes

- Pace needs readings at least 5 minutes apart.
- Codex rollouts are read in two streaming passes.
- Walks never follow a link to a folder.
- A size or tier word (mini, nano, pro, cyber, lite) past the matched
  prefix leaves a model unpriced.
- The relay passes stdin bytes through unchanged, keeps non-UTF-8 output,
  always runs `--then`, and ignores a closed stdout.
- Token counts are clamped; times outside 1970 to 2200 and relay shares
  outside 0 to 1000% are ignored.
- CI checkouts no longer keep the token.
