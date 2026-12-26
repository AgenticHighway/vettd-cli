//! Runs the built binary for the command-line rules that only show at the
//! process boundary: exit codes, stderr notes, and which files are written.
//! Every log it reads is hand-written test data or written here by hand.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BOTH_WINDOWS: &str = r#"{"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":1795003600},"seven_day":{"used_percentage":41.2,"resets_at":1795300000}}}"#;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
}

/// A fresh empty directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lens-binary-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The binary with HOME and both agents' directories pointed into `home`,
/// so nothing on the machine running the tests is read or written.
fn lens(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"));
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("CODEX_HOME", home.join(".codex"));
    cmd
}

fn with_stdin(mut cmd: Command, input: &str) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// Every file under `dir` with its bytes, keyed by relative path.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_path_buf();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn local_with_a_corpus_is_refused() {
    let home = scratch("corpus-local");
    let out = lens(&home)
        .args(["--source", "local", "--corpus", "stress", "--json"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    let err = text(&out.stderr);
    assert!(
        err.contains("--corpus needs --source fixture"),
        "stderr: {err}"
    );
}

#[test]
fn corpus_without_a_name_is_refused() {
    let home = scratch("corpus-bare");
    let out = lens(&home).args(["--json", "--corpus"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        text(&out.stderr).contains("vettd-lens-preview: --corpus takes default or stress"),
        "stderr: {}",
        text(&out.stderr)
    );
}

#[test]
fn flag_order_does_not_change_the_export() {
    let home = scratch("flag-order");
    let a = lens(&home)
        .args(["--json", "--corpus", "stress"])
        .output()
        .unwrap();
    let b = lens(&home)
        .args(["--corpus", "stress", "--json"])
        .output()
        .unwrap();
    assert!(a.status.success() && b.status.success());
    assert!(!a.stdout.is_empty());
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn missing_codex_directory_is_a_note_not_an_error() {
    let home = scratch("no-codex");
    let missing = home.join("no-codex-here");
    let out = lens(&home)
        .args(["--source", "local", "--json", "--history", "--relay-file"])
        .arg(home.join("relay.jsonl"))
        .env("CLAUDE_CONFIG_DIR", data().join("claude"))
        .env("CODEX_HOME", &missing)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.contains("Codex"), "stderr: {err}");
    assert!(
        err.contains(&missing.display().to_string()),
        "stderr: {err}"
    );
    let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let history = export["history"].as_array().unwrap();
    assert!(!history.is_empty(), "Claude sessions should still load");
}

#[test]
fn local_export_writes_nothing() {
    let home = scratch("read-only");
    // Copies of the test logs, so a write would show and the originals stay safe.
    for agent in ["claude", "codex"] {
        copy_dir(&data().join(agent), &home.join(agent));
    }
    let before = tree(&home);
    assert!(!before.is_empty());
    let out = lens(&home)
        .args(["--source", "local", "--json", "--history"])
        .env("CLAUDE_CONFIG_DIR", home.join("claude"))
        .env("CODEX_HOME", home.join("codex"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    // Nothing changed and nothing new, including no relay file under HOME.
    assert_eq!(before, tree(&home));
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).unwrap();
        }
    }
}

#[test]
fn relay_records_both_windows_at_the_default_file() {
    let home = scratch("relay-both");
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay");
            c
        },
        BOTH_WINDOWS,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "stdout: {stdout:?}");
    assert!(stdout.starts_with("5h 24% · 7d 41%"), "stdout: {stdout:?}");
    let file = home.join(".vettd").join("lens").join("relay.jsonl");
    let records = std::fs::read_to_string(&file).unwrap();
    assert_eq!(records.lines().count(), 2, "{records}");
    assert!(records.contains("\"w\":\"five_hour\""));
    assert!(records.contains("\"w\":\"seven_day\""));
}

#[test]
fn relay_file_flag_keeps_home_untouched() {
    let home = scratch("relay-flag");
    let elsewhere = scratch("relay-flag-file").join("relay.jsonl");
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay").arg("--relay-file").arg(&elsewhere);
            c
        },
        BOTH_WINDOWS,
    );
    assert!(out.status.success());
    assert_eq!(
        std::fs::read_to_string(&elsewhere).unwrap().lines().count(),
        2
    );
    assert!(tree(&home).is_empty(), "{:?}", tree(&home).keys());
}

#[test]
fn relay_writes_only_the_windows_present() {
    let home = scratch("relay-absent");
    let file = home.join("relay.jsonl");
    let five_only =
        r#"{"rate_limits":{"five_hour":{"used_percentage":10,"resets_at":1795003600}}}"#;
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay").arg("--relay-file").arg(&file);
            c
        },
        five_only,
    );
    assert!(out.status.success());
    let records = std::fs::read_to_string(&file).unwrap();
    assert_eq!(records.lines().count(), 1, "{records}");
    assert!(records.contains("\"w\":\"five_hour\""));

    // No rate_limits at all: nothing to record, and still a clean exit.
    let none = home.join("none.jsonl");
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay").arg("--relay-file").arg(&none);
            c
        },
        r#"{"model":{"id":"example"}}"#,
    );
    assert!(out.status.success());
    assert!(!none.exists());
}

#[test]
fn relay_never_breaks_the_status_line() {
    let home = scratch("relay-bad");
    let file = home.join("relay.jsonl");
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay").arg("--relay-file").arg(&file);
            c
        },
        "not json",
    );
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert!(text(&out.stderr).contains("nothing recorded"));
    assert!(!file.exists());

    // A file that can't be written: the status line still prints.
    let blocked = home.join("a-file");
    std::fs::write(&blocked, "").unwrap();
    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay")
                .arg("--relay-file")
                .arg(blocked.join("relay.jsonl"));
            c
        },
        BOTH_WINDOWS,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).starts_with("5h 24%"));
    assert!(!text(&out.stderr).is_empty());
}

#[test]
fn lens_never_edits_claude_settings() {
    let home = scratch("settings");
    let claude = home.join(".claude");
    copy_dir(&data().join("claude"), &claude);
    std::fs::write(claude.join("settings.json"), "{\"theme\":\"dark\"}\n").unwrap();
    std::fs::write(claude.join("settings.local.json"), "{}\n").unwrap();
    let before: BTreeMap<_, _> = tree(&claude)
        .into_iter()
        .filter(|(p, _)| p.to_string_lossy().starts_with("settings"))
        .collect();
    assert_eq!(before.len(), 2);

    let out = with_stdin(
        {
            let mut c = lens(&home);
            c.arg("--relay");
            c
        },
        BOTH_WINDOWS,
    );
    assert!(out.status.success());
    let out = lens(&home)
        .args(["--source", "local", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));

    let after: BTreeMap<_, _> = tree(&claude)
        .into_iter()
        .filter(|(p, _)| p.to_string_lossy().starts_with("settings"))
        .collect();
    assert_eq!(before, after);
}

// Test data is hand-written. Whether a line was copied from a real log can
// only be reviewed, but the giveaways can be checked: every home directory
// and project folder belongs to the placeholder user, and no email address
// appears outside the reserved example domains.
#[test]
fn test_data_uses_placeholder_paths_only() {
    let root = data();
    let mut checked = 0;
    for (rel, bytes) in tree(&root) {
        let name = rel.display().to_string();
        for part in rel.iter() {
            let part = part.to_string_lossy();
            if part.contains("Users") || part.contains("home") {
                assert!(part.contains("tester"), "folder {part} in {name}");
            }
        }
        let body = text(&bytes);
        for marker in ["/home/", "/Users/", "C:\\\\Users\\\\", "C:/Users/"] {
            for (at, _) in body.match_indices(marker) {
                let rest = &body[at + marker.len()..];
                assert!(
                    rest.starts_with("tester"),
                    "{name}: {marker} not followed by the placeholder user"
                );
            }
        }
        for (at, _) in body.match_indices('@') {
            let domain: String = body[at + 1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
                .collect();
            if domain.contains('.') {
                assert!(
                    domain.ends_with("example.invalid")
                        || domain.ends_with("example.com")
                        || domain.ends_with(".test"),
                    "{name}: email domain {domain}"
                );
            }
        }
        checked += 1;
    }
    assert!(checked > 5, "only {checked} files under tests/data");
}

#[test]
fn stress_history_export_lists_every_session_newest_first() {
    let home = scratch("history-export");
    let out = lens(&home)
        .args(["--json", "--corpus", "stress", "--history"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let history = export["history"].as_array().unwrap();
    assert_eq!(history.len(), 1991);
    let days: Vec<u64> = history.iter().map(|h| h["day"].as_u64().unwrap()).collect();
    assert!(days.windows(2).all(|d| d[0] >= d[1]), "not newest first");
    let keys =
        |v: &serde_json::Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&history[0]), keys(&export["sessions"][0]));

    // Without --history there is no history key.
    let plain = lens(&home)
        .args(["--json", "--corpus", "stress"])
        .output()
        .unwrap();
    let plain: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert!(plain.get("history").is_none());
    let fixture = lens(&home)
        .args(["--source", "fixture", "--json"])
        .output()
        .unwrap();
    let fixture: serde_json::Value = serde_json::from_slice(&fixture.stdout).unwrap();
    assert!(fixture.get("history").is_none());
}

/// The files each "timing: <agent>: found N files" line reports, in order.
fn files_found(stderr: &str, agent: &str) -> Vec<usize> {
    let prefix = format!("timing: {agent}: found ");
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix(prefix.as_str()))
        .map(|rest| rest.split(' ').next().unwrap().parse().unwrap())
        .collect()
}

// `--json --history` used to read recent logs for the dashboard, then every
// log again for History, so recent files were opened twice. One read now
// serves both, and the export holds what the two reads gave.
#[test]
fn json_history_reads_each_log_file_once() {
    let home = scratch("one-read");
    copy_dir(&data().join("claude"), &home.join(".claude"));
    copy_dir(&data().join("codex"), &home.join(".codex"));
    let out = lens(&home)
        .args(["--json", "--history"])
        .env("VETTD_LENS_TIMING", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    let claude = files_found(&stderr, "Claude");
    let codex = files_found(&stderr, "Codex");
    assert_eq!(
        claude.len(),
        1,
        "Claude logs read more than once:\n{stderr}"
    );
    assert_eq!(codex.len(), 1, "Codex logs read more than once:\n{stderr}");
    let on_disk = |dir: &Path| {
        tree(dir)
            .keys()
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .count()
    };
    assert!(claude[0] > 0 && claude[0] <= on_disk(&home.join(".claude")));
    let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!export["history"].as_array().unwrap().is_empty());

    // Plain --json still reads only once, and holds the same dashboard.
    let plain = lens(&home).arg("--json").output().unwrap();
    let mut plain: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    let mut with = export.clone();
    for more in ["history", "history_left_out_requests"] {
        assert!(with.as_object_mut().unwrap().remove(more).is_some());
    }
    // "now" moves between the two runs.
    for v in [&mut plain, &mut with] {
        let o = v.as_object_mut().unwrap();
        o.remove("now_utc");
        o.remove("now");
    }
    assert_eq!(plain, with);
}

// A new user's first try is often --help or --version. Both answer at once,
// on stdout, without reading any logs.
#[test]
fn help_and_version_answer_without_reading_logs() {
    let home = scratch("help");
    for flag in ["--help", "-h"] {
        let out = lens(&home).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{flag}");
        assert!(out.stderr.is_empty(), "{flag} read logs");
        let text = String::from_utf8(out.stdout).unwrap();
        for option in [
            "--json",
            "--history",
            "--relay",
            "--relay-file",
            "--then",
            "--source",
            "--corpus",
            "--version",
            "--licenses",
        ] {
            assert!(text.contains(option), "{flag} doesn't list {option}");
        }
        // Someone whose logs weren't found needs to see where Lens looked
        // and how to point it elsewhere.
        for place in [
            "~/.claude/projects",
            "~/.codex/sessions",
            "~/.codex/archived_sessions",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "~/.vettd/lens/relay.jsonl",
        ] {
            assert!(text.contains(place), "{flag} doesn't name {place}");
        }
    }
    for flag in ["--version", "-V"] {
        let out = lens(&home).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{flag}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            text,
            format!("vettd-lens-preview {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
    // The downloads owe these, and on Windows there is no file beside Lens.
    let out = lens(&home).arg("--licenses").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "--licenses read logs");
    let text = String::from_utf8(out.stdout).unwrap();
    for holder in [
        "Copyright (c) 2026 Agentic Highway",
        "Copyright (c) Meta Platforms, Inc. and affiliates.",
        "Copyright (c) 2003-2008 Yuta Mori",
        "Copyright 2013-2014 RAD Game Tools and Valve Software",
        "Redistributions in binary form must reproduce the above copyright",
    ] {
        assert!(text.contains(holder), "no {holder:?}");
    }
}

// A mistyped flag must not quietly open the screen or export the wrong
// thing: it exits 2 before reading any logs and names the argument.
#[test]
fn unknown_arguments_exit_2_before_reading_logs() {
    let home = scratch("unknown");
    for args in [&["--jsno"][..], &["--json", "--nope"], &["stray"]] {
        let out = lens(&home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let err = String::from_utf8(out.stderr).unwrap();
        let bad = args.last().unwrap();
        assert_eq!(
            err,
            format!("vettd-lens-preview: unknown argument {bad}; see --help\n")
        );
    }
}

// Run from a script or CI with no terminal, the screen can't draw. It says
// so in plain words, before reading logs, instead of an OS error code.
#[test]
fn screen_without_a_terminal_says_so() {
    let home = scratch("no-terminal");
    let out = lens(&home).stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        err,
        "vettd-lens-preview: the Lens screen needs an interactive terminal; use --json for machine output\n"
    );
}

// The relay must never break the status line, so an argument it doesn't
// know is ignored there.
#[test]
fn relay_ignores_unknown_arguments() {
    let home = scratch("relay-unknown");
    let mut cmd = lens(&home);
    cmd.args(["--relay", "--nope"]);
    let out = with_stdin(cmd, "{}");
    assert_eq!(out.status.code(), Some(0));
}

// With no usable home folder (empty or relative HOME and USERPROFILE),
// Lens used to look for logs under the folder it was started in, and the
// relay wrote its file there. Now it finds no logs and writes nothing.
#[test]
fn no_home_folder_never_means_the_current_folder() {
    let cwd = scratch("no-home");
    copy_dir(&data().join("claude"), &cwd.join(".claude"));
    let bare = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"));
        cmd.current_dir(&cwd)
            .env("HOME", "")
            .env("USERPROFILE", ".")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME");
        cmd
    };
    let out = bare().arg("--json").output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(export["sessions"].as_array().unwrap().is_empty());
    let before = tree(&cwd);
    let mut relay = bare();
    relay.arg("--relay");
    let out = with_stdin(relay, BOTH_WINDOWS);
    assert!(out.status.success());
    assert_eq!(tree(&cwd), before, "relay wrote under the current folder");
}

// A log file Lens can't open used to vanish without a word, so a missing
// session looked like no work. The run now says how many it couldn't read.
#[cfg(unix)]
#[test]
fn unreadable_log_file_is_named_in_a_note() {
    use std::os::unix::fs::PermissionsExt;
    let home = scratch("unreadable");
    copy_dir(&data().join("claude"), &home.join(".claude"));
    let file = home.join(".claude/projects/C--Users-tester-secret-project/s-ccc.jsonl");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&file).is_ok() {
        // Running as root: permissions don't stop reads, nothing to test.
        return;
    }
    let out = lens(&home).arg("--json").output().unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(out.status.success());
    assert!(
        text(&out.stderr).contains("Claude: 1 log file couldn't be read"),
        "{}",
        text(&out.stderr)
    );
}

// Codex packs older logs as `.jsonl.zst`. Lens skipped them all and said
// nothing. It now reads them, writes nothing while it does, and says what it
// had to leave out without naming a file.
#[test]
fn packed_codex_logs_are_read_in_place_and_skipped_ones_are_named() {
    let home = scratch("packed");
    copy_dir(&data().join("codex"), &home.join(".codex"));
    copy_dir(&data().join("claude"), &home.join(".claude"));
    let history = || {
        let out = lens(&home).args(["--json", "--history"]).output().unwrap();
        assert!(out.status.success());
        let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (export, text(&out.stderr))
    };
    let (plain, _) = history();
    let day = home.join(".codex/sessions/2026/11/24");
    let file = day.join("rollout-root.jsonl");
    let pack = zstd::encode_all(&std::fs::read(&file).unwrap()[..], 3).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::write(day.join("rollout-root.jsonl.zst"), &pack).unwrap();
    let before = tree(&home);
    let (packed, stderr) = history();
    assert_eq!(tree(&home), before, "Lens wrote beside the logs");
    assert_eq!(packed["history"], plain["history"]);
    assert!(!stderr.contains("Codex: 1 log file"), "{stderr}");

    std::fs::write(
        day.join("rollout-secret.jsonl.zst"),
        &pack[..pack.len() / 2],
    )
    .unwrap();
    std::fs::write(day.join("rollout-a.jsonl.xz"), "?").unwrap();
    std::fs::write(day.join("rollout-b.jsonl.xz"), "?").unwrap();
    let (left, stderr) = history();
    assert_eq!(left["history"], plain["history"]);
    for note in [
        "Codex: 1 log file is damaged, cut short or too large; only what could be read of it counts",
        "Codex: 2 log files aren't a kind Lens knows; their requests are left out",
    ] {
        assert!(stderr.contains(note), "{stderr}");
    }
    assert!(!stderr.contains("secret"), "{stderr}");
    assert_eq!(
        left["skipped_logs"]["Codex"],
        serde_json::json!({"unopened": 0, "damaged": 1, "unknown": 2})
    );
}

// A full disk used to end `--json` with exit 0 and a cut-off file, and
// `--help`/`--version` with a panic (exit 101). A closed pipe stays quiet.
#[cfg(target_os = "linux")]
#[test]
fn failed_stdout_write_is_an_error_but_a_closed_pipe_is_not() {
    let home = scratch("full-disk");
    for args in [&["--json"][..], &["--help"], &["--version"]] {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let out = lens(&home).args(args).stdout(full).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(text(&out.stderr).contains("couldn't write to stdout"));
    }
    let mut child = lens(&home)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

/// The JSON `--html` put in the page's data slot.
fn page_export(page: &str) -> serde_json::Value {
    let open = r#"<script id="lens-export" type="application/json">"#;
    let from = page.find(open).expect("the page has a data slot") + open.len();
    let len = page[from..].find("</script>").unwrap();
    serde_json::from_str(&page[from..from + len]).unwrap()
}

// The page may show only what the logs hold. It has no figures of its own,
// so its data must be the same export `--json --history` prints: a number
// on the page that the export can't rebuild would be invented.
#[test]
fn html_page_holds_the_history_export_and_nothing_else() {
    let home = scratch("html");
    copy_dir(&data().join("claude"), &home.join(".claude"));
    copy_dir(&data().join("codex"), &home.join(".codex"));
    let page = lens(&home).arg("--html").output().unwrap();
    assert!(page.status.success(), "{}", text(&page.stderr));
    let page = text(&page.stdout);
    assert!(page.starts_with("<!DOCTYPE html>"));
    let json = lens(&home).args(["--json", "--history"]).output().unwrap();
    let mut want: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let mut got = page_export(&page);
    // The two runs read the clock a moment apart.
    for v in [&mut want, &mut got] {
        v.as_object_mut().unwrap().remove("now");
    }
    assert!(!got["history"].as_array().unwrap().is_empty());
    assert_eq!(got, want);
    // Lens is offline, and so is its page: it must load nothing, and the
    // browser is told to refuse if it ever tries.
    assert!(!page.contains("http://") && !page.contains("https://"));
    assert!(page.contains(r#"http-equiv="Content-Security-Policy" content="default-src 'none';"#));
}

// A workspace label comes from a folder name, which anyone can choose. One
// named like a tag must stay data, or it could run as script in
// the page.
#[test]
fn html_page_keeps_a_hostile_workspace_name_as_data() {
    let home = scratch("html-escape");
    let dir = home.join(".claude").join("projects").join("p");
    std::fs::create_dir_all(&dir).unwrap();
    let line = serde_json::json!({
        "type": "assistant",
        "timestamp": "2026-11-25T09:12:00Z",
        "cwd": "/work/<script>alert(1)",
        "sessionId": "s-esc",
        "requestId": "r1",
        "message": {"id": "m1", "model": "claude-opus-5-5",
            "usage": {"input_tokens": 10, "output_tokens": 5}},
    });
    std::fs::write(dir.join("s-esc.jsonl"), format!("{line}\n")).unwrap();
    let page = text(&lens(&home).arg("--html").output().unwrap().stdout);
    let got = page_export(&page);
    assert_eq!(got["history"][0]["workspace"], "<script>alert(1)");
    assert!(!page.contains("<script>alert(1)"));
}

/// One Claude session in a workspace whose name is not ASCII.
fn accented_home(name: &str) -> PathBuf {
    let home = scratch(name);
    let dir = home.join(".claude").join("projects").join("p");
    std::fs::create_dir_all(&dir).unwrap();
    let line = serde_json::json!({
        "type": "assistant",
        "timestamp": "2026-11-25T09:12:00Z",
        "cwd": "/work/caf\u{e9}-\u{1f50d}",
        "sessionId": "s-acc",
        "requestId": "r1",
        "message": {"id": "m1", "model": "claude-opus-5-5",
            "usage": {"input_tokens": 10, "output_tokens": 5}},
    });
    std::fs::write(dir.join("s-acc.jsonl"), format!("{line}\n")).unwrap();
    home
}

// Windows PowerShell decodes a program's output with the console's old code
// page before it writes the file, so any byte beyond ASCII would reach the
// browser as garbage. The page must hold none, and lose no name for it.
#[test]
fn html_page_is_ascii_and_keeps_every_name() {
    let home = accented_home("html-ascii");
    let out = lens(&home).arg("--html").output().unwrap().stdout;
    assert!(out.is_ascii());
    let got = page_export(&text(&out));
    assert_eq!(got["history"][0]["workspace"], "caf\u{e9}-\u{1f50d}");
}

// The commands the README gives, run by the PowerShell that ships with
// Windows: the file must still hold the whole page.
#[cfg(windows)]
#[test]
fn html_page_survives_a_powershell_redirect() {
    let home = accented_home("html-powershell");
    let want = text(&lens(&home).arg("--html").output().unwrap().stdout);
    for (name, save) in [("utf8", "| Out-File -Encoding utf8"), ("plain", ">")] {
        let file = home.join(format!("{name}.html"));
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "& '{}' --html {save} '{}'",
                env!("CARGO_BIN_EXE_vettd-lens-preview"),
                file.display()
            ))
            .env("USERPROFILE", &home)
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("CODEX_HOME", home.join(".codex"))
            .status()
            .unwrap();
        assert!(status.success(), "{name}");
        let bytes = std::fs::read(&file).unwrap();
        // The byte-order mark is what tells the browser how to read it.
        let page = match bytes.as_slice() {
            [0xef, 0xbb, 0xbf, rest @ ..] => text(rest),
            [0xff, 0xfe, rest @ ..] => String::from_utf16(
                &rest
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
            _ => panic!("{name}: no byte-order mark"),
        };
        assert_eq!(page_export(&page)["history"], page_export(&want)["history"]);
        // Line by line, apart from the one that holds the clock.
        let (page, want): (Vec<&str>, Vec<&str>) = (page.lines().collect(), want.lines().collect());
        assert_eq!(page.len(), want.len(), "{name}");
        for (got, want) in page.iter().zip(&want) {
            assert!(got == want || want.contains("lens-export"), "{name}: {got}");
        }
    }
}

// `--html` never draws synthetic data as if it were someone's usage, and
// it is one output: asked for two, or for the fixture, it stops with
// code 2 and prints no page.
#[test]
fn html_refuses_synthetic_data_and_a_second_output() {
    let home = scratch("html-refuse");
    for args in [
        &["--html", "--source", "fixture"][..],
        &["--html", "--corpus", "stress"],
        &["--html", "--json"],
    ] {
        let out = lens(&home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

/// A stand-in for a browser: it writes the path it was given to
/// `opened.txt` beside itself, then exits with `code`.
fn fake_browser(dir: &Path, code: i32) -> PathBuf {
    let seen = dir.join("opened.txt");
    if cfg!(windows) {
        let file = dir.join("browser.cmd");
        let script = format!(
            "@echo off\r\n>\"{}\" echo %~1\r\nexit /b {code}\r\n",
            seen.display()
        );
        std::fs::write(&file, script).unwrap();
        return file;
    }
    let file = dir.join("browser");
    let script = format!(
        "#!/bin/sh\nprintf '%s' \"$1\" >'{}'\nexit {code}\n",
        seen.display()
    );
    std::fs::write(&file, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    file
}

// The page holds a person's whole history, so where it goes matters: one
// private file under their home folder, and nothing in the folder Lens runs
// in, which may be a repository.
#[test]
fn open_saves_the_page_under_home_and_opens_it() {
    let home = scratch("open it");
    copy_dir(&data().join("claude"), &home.join(".claude"));
    copy_dir(&data().join("codex"), &home.join(".codex"));
    let logs = (tree(&home.join(".claude")), tree(&home.join(".codex")));
    let cwd = scratch("open-cwd");
    let tools = scratch("open-tools");
    let browser = fake_browser(&tools, 0);
    let file = home.join(".vettd").join("lens").join("dashboard.html");
    // The second run replaces the first run's page.
    for _ in 0..2 {
        let out = lens(&home)
            .arg("--open")
            .env("BROWSER", &browser)
            .current_dir(&cwd)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        // The opener succeeding doesn't prove a tab appeared, so the person
        // is told where the page is and what to do without one.
        let said = text(&out.stdout);
        let said: Vec<_> = said.lines().collect();
        assert_eq!(said[0], format!("Dashboard saved to {}", file.display()));
        assert_eq!(
            said[1..],
            ["Sent it to your browser. If no tab appears, open that file by hand."]
        );
        let opened = std::fs::read_to_string(tools.join("opened.txt")).unwrap();
        assert_eq!(opened.trim_end(), file.display().to_string());
        std::fs::remove_file(tools.join("opened.txt")).unwrap();
    }
    let html = lens(&home).arg("--html").output().unwrap();
    let (mut want, mut got) = (
        page_export(&text(&html.stdout)),
        page_export(&std::fs::read_to_string(&file).unwrap()),
    );
    for v in [&mut want, &mut got] {
        v.as_object_mut().unwrap().remove("now");
    }
    assert_eq!(got, want);
    assert!(tree(&cwd).is_empty(), "nothing where Lens was started");
    let saved = tree(&home.join(".vettd"));
    assert_eq!(saved.len(), 1, "one page and no leftovers");
    assert_eq!(
        logs,
        (tree(&home.join(".claude")), tree(&home.join(".codex")))
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only the person can read it");
    }
}

// With no browser to open, over SSH say, the page is still saved, and the
// error says where, so the person can open it themselves.
#[test]
fn open_says_where_the_page_is_when_no_browser_opens() {
    let home = accented_home("open-fails");
    let tools = scratch("open-fails-tools");
    let out = lens(&home)
        .arg("--open")
        .env("BROWSER", fake_browser(&tools, 3))
        .output()
        .unwrap();
    let file = home.join(".vettd").join("lens").join("dashboard.html");
    assert_eq!(out.status.code(), Some(1));
    let said = text(&out.stderr);
    assert!(said.contains("couldn't open a browser"), "{said}");
    assert!(said.contains(&file.display().to_string()), "{said}");
    let printed = text(&out.stdout);
    assert!(!printed.contains("Sent it"), "{printed}");
    assert!(file.is_file());
}

// A server or container often has no opener at all. The system's own words
// for that, "No such file or directory", must not seem to be about the page.
#[cfg(unix)]
#[test]
fn open_names_the_opener_when_it_is_missing() {
    let home = accented_home("open-no-opener");
    let out = lens(&home)
        .arg("--open")
        .env_remove("BROWSER")
        .env("PATH", scratch("open-no-opener-path"))
        .output()
        .unwrap();
    let file = home.join(".vettd").join("lens").join("dashboard.html");
    assert_eq!(out.status.code(), Some(1));
    let said = text(&out.stderr);
    assert!(said.contains(&file.display().to_string()), "{said}");
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    assert!(
        said.contains(&format!("(couldn't run {opener}: ")),
        "{said}"
    );
    assert!(file.is_file());
}

#[test]
fn open_refuses_synthetic_data_and_a_second_output() {
    let home = scratch("open-refuse");
    for args in [
        &["--open", "--source", "fixture"][..],
        &["--open", "--corpus", "stress"],
        &["--open", "--html"],
        &["--open", "--json"],
        &["--open", "--json", "--history"],
    ] {
        let out = lens(&home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    assert!(tree(&home).is_empty(), "no page was saved");
}

/// Runs on Windows and macOS too, where paths and git differ; the whole list
/// is tested in tui-tests/tests/unfinished.test.mjs.
#[test]
fn open_lists_files_git_says_are_uncommitted() {
    let home = scratch("unfinished");
    let repo = home.join("my work");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    let day_ago = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24);
    let git = |args: &[&str], hours: i64| {
        let when = day_ago + jiff::SignedDuration::from_hours(hours);
        let out = Command::new("git")
            .env("GIT_COMMITTER_DATE", format!("@{} +0000", when.as_second()))
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    };
    git(&["init", "-q"], 0);
    for name in ["kept.txt", "left.txt"] {
        std::fs::write(repo.join("src").join(name), "first\n").unwrap();
    }
    git(&["add", "."], 0);
    git(&["commit", "-qm", "first"], -1);
    let at = day_ago.to_string();
    let cwd = repo.display().to_string();
    let edit = |n: u32, name: &str| {
        std::fs::write(repo.join("src").join(name), "second\n").unwrap();
        let file = repo.join("src").join(name).display().to_string();
        serde_json::json!({"type": "assistant", "sessionId": "claude-1", "cwd": cwd, "timestamp": at,
            "requestId": format!("rq-{n}"), "message": {"id": format!("msg_{n}"), "model": "claude-opus-5-5",
            "usage": {"input_tokens": 1, "output_tokens": 1},
            "content": [{"type": "tool_use", "id": format!("c-{n}"), "name": "Edit", "input": {"file_path": file}}]}})
    };
    let done = serde_json::json!({"type": "assistant", "sessionId": "claude-1", "cwd": cwd, "timestamp": at,
        "requestId": "rq-9", "message": {"id": "msg_9", "model": "claude-opus-5-5",
        "usage": {"input_tokens": 1, "output_tokens": 1}, "content": [{"type": "text", "text": "Done."}]}});
    let project = home.join(".claude").join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let lines = [edit(1, "kept.txt"), edit(2, "left.txt"), done].map(|l| l.to_string());
    std::fs::write(project.join("claude-1.jsonl"), lines.join("\n")).unwrap();
    git(&["commit", "-qm", "kept", "src/kept.txt"], 1);

    std::fs::write(repo.join("src").join("new.txt"), "new\n").unwrap();
    let patch = "*** Begin Patch\n*** Add File: src/new.txt\n+new\n*** End Patch";
    let codex = [
        serde_json::json!({"timestamp": at, "type": "session_meta", "payload": {"id": "codex-1", "cwd": cwd, "cli_version": "0.175.0"}}),
        serde_json::json!({"timestamp": at, "type": "event_msg", "payload": {"type": "task_started"}}),
        serde_json::json!({"timestamp": at, "type": "response_item", "payload": {"type": "function_call", "name": "shell",
            "call_id": "c", "arguments": serde_json::json!({"command": ["apply_patch", patch]}).to_string()}}),
        serde_json::json!({"timestamp": at, "type": "event_msg", "payload": {"type": "task_complete"}}),
    ];
    let sessions = home.join(".codex").join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let lines = codex.map(|l| l.to_string()).join("\n");
    std::fs::write(sessions.join("rollout-1.jsonl"), lines).unwrap();

    let browser = fake_browser(&home, 0);
    let out = lens(&home)
        .arg("--open")
        .env("BROWSER", &browser)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let page =
        std::fs::read_to_string(home.join(".vettd").join("lens").join("dashboard.html")).unwrap();
    let slot = r#"<script id="lens-left" type="application/json">"#;
    let data = page.split(slot).nth(1).unwrap();
    let data: serde_json::Value =
        serde_json::from_str(data.split("</script>").next().unwrap()).unwrap();
    let mut got: Vec<_> = data["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["id"].as_str().unwrap(), s["files"].as_u64().unwrap()))
        .collect();
    got.sort_unstable();
    assert_eq!(got, [("claude-1", 1), ("codex-1", 1)], "{data}");
}
