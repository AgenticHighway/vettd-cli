## Why

Lens 0.1.1 gathers the fixes merged into `lens` after 0.1.0 (#363 to #366).
The Version scenario named the literal `0.1.0`, so it would be wrong after
every release; its test already compares with the Cargo.toml version.

## What Changes

- Version 0.1.1 in Cargo.toml and Cargo.lock.
- `docs/release-notes/0.1.1.md`, which the release workflow requires.
- The Version scenario names the Cargo.toml version, not a fixed number.

## Impact

- `Cargo.toml`, `Cargo.lock`, `docs/release-notes/0.1.1.md`,
  `docs/launch.md`; `tui-shell` scenario "Version".
