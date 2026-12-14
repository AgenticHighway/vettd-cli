# Tasks

## 1. Command line

- [x] 1.1 Add `--help`/`-h` and `--version`/`-V`. Verify: `help_and_version_answer_without_reading_logs` (tests/binary.rs).
- [x] 1.2 Refuse unknown arguments, except under `--relay`. Verify: `unknown_arguments_exit_2_before_reading_logs`, `relay_ignores_unknown_arguments` (tests/binary.rs), `other_arguments_are_refused` (src/tests/corpus.rs).

## 2. Failures a new user could meet

- [x] 2.1 No terminal: plain message, exit 2, before reading logs. Verify: `screen_without_a_terminal_says_so` (tests/binary.rs).
- [x] 2.2 Restore the terminal before a panic message on the screen's thread. Verify: read by hand; no automated test, since it needs a real terminal and a forced panic.
- [x] 2.3 Empty home, empty Claude folder, broken log lines and terminals down to 20×5. Verify: release build driven through a pseudo-terminal with every top-level key; no panic, exit 0 on `q`.

## 3. Check output

- [x] 3.1 Fixture export unchanged. Verify: `HOME=/tmp/nohome vettd-lens-preview --source fixture --json | sha256sum` is `33a1743f…2c60c2ef4`.
