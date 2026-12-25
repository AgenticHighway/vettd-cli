## Why

0.2.0 shows no Codex use when the logs are compressed, and nobody can download
the fix until there is a release. It corrects figures and adds no way of
working, so it is 0.2.1.

The downloads also carry no licence texts. zstd's BSD licence, new since 0.2.0,
asks for its text with every binary, and the MIT licences of the packages
already there ask for theirs.

## What Changes

- Version 0.2.1 in Cargo.toml and Cargo.lock.
- `docs/release-notes/0.2.1.md`, which the release workflow requires.
- The README's quick start downloads 0.2.1.
- `licenses/THIRD-PARTY.txt` holds Lens's licence and those of the 56 packages
  and the Rust library built into the program on any of the five platforms.
  `--licenses` prints it, the macOS and Linux downloads hold it as a file, and
  the release lists it as a file of its own.
- `scripts/third-party-licenses.py` writes that file from the packages Cargo
  downloaded, and with `--check` fails when it is out of date.

## Decisions

- **Inside the program.** The Windows download is a bare program with nothing
  beside it, and people pass a single file on. The text adds 77 KB before
  compression.
- **Only what is in the program.** Packages that run while Lens is built (code
  generators, the C compiler driver) aren't in a download and aren't listed.
- **A file by hand for the Rust library.** Rust's own notice for 1.88.0
  leaves out five packages that are in the program (addr2line, adler2, memchr,
  miniz_oxide, object), so `licenses/rust-1.88.0.txt` takes the list and
  versions from that release's `library/Cargo.lock`, and each text from the
  package whose checksum that file gives. A new pinned Rust needs a new file,
  and the script says so.

## Impact

- `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/`, `licenses/`,
  `src/main.rs`, `scripts/third-party-licenses.py`, `tui-shell`, and both Lens
  workflows. No figure changes.
