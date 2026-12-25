//! Runs the built binary on the hand-written logs under `tests/data/`.

use std::path::Path;
use std::process::Command;

// Reading a large history takes seconds and shows nothing on stdout, so
// stderr must say it's working. Stdout stays machine-readable: the notice
// never leaks into the export.
#[test]
fn local_export_says_it_is_reading_on_stderr() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    // A relay file that doesn't exist, so a real one on this machine is never read.
    let relay = std::env::temp_dir().join(format!(
        "lens-startup-test-no-relay-{}.jsonl",
        std::process::id()
    ));
    let out = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"))
        .args(["--source", "local", "--json", "--relay-file"])
        .arg(&relay)
        .env("CLAUDE_CONFIG_DIR", data.join("claude"))
        .env("CODEX_HOME", data.join("codex"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("Reading local logs…"), "{stderr}");
    let export: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(export.is_object());
    assert!(!relay.exists());
}

/// Now as RFC 3339 UTC, so a test line falls in the run's own period.
/// The UTC time `ago` seconds before now, as logs write it.
fn utc_ago(ago: i64) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - ago;
    // Howard Hinnant's civil_from_days.
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let rest = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn run_cmd(home: &Path, args: &[&str]) -> Command {
    let relay = std::env::temp_dir().join(format!(
        "lens-startup-test-no-relay-{}.jsonl",
        std::process::id()
    ));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"));
    cmd.args(args)
        .arg("--relay-file")
        .arg(&relay)
        .env("CLAUDE_CONFIG_DIR", home.join("claude"))
        .env("CODEX_HOME", home.join("codex"));
    cmd
}

// Plain `--json` must cost what it did before History: a file untouched
// for 30 days is never opened. `--history` opts in to one read of every
// file, finds the old session, and changes nothing else in the export,
// because a file untouched for 30 days holds nothing from the last 7.
#[test]
fn plain_export_skips_old_files_and_history_export_reads_them() {
    let home = std::env::temp_dir().join(format!("lens-startup-history-{}", std::process::id()));
    let project = home.join("claude").join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(home.join("codex").join("sessions")).unwrap();
    let path = project.join("s-old.jsonl");
    let month = std::time::Duration::from_secs(30 * 86_400);
    std::fs::write(
        &path,
        format!(
            r#"{{"type":"assistant","sessionId":"s-old","timestamp":"{}","cwd":"/w/old","requestId":"rq-old","message":{{"id":"m-old","model":"claude-opus-5-5","usage":{{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"content":[]}}}}"#,
            utc_ago(month.as_secs() as i64)
        ),
    )
    .unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() - month)
        .unwrap();
    drop(file);

    let timed = |args: &[&str]| {
        let mut cmd = run_cmd(&home, args);
        cmd.env("VETTD_LENS_TIMING", "1");
        cmd.output().unwrap()
    };
    let plain = timed(&["--source", "local", "--json"]);
    let full = timed(&["--source", "local", "--json", "--history"]);
    std::fs::remove_dir_all(&home).unwrap();
    let found = |out: &std::process::Output| {
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .filter(|l| l.starts_with("timing: Claude: found "))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let plain_found = found(&plain);
    assert_eq!(plain_found.len(), 1);
    assert!(
        plain_found[0].starts_with("timing: Claude: found 0 files"),
        "old file opened: {plain_found:?}"
    );
    let full_found = found(&full);
    assert_eq!(full_found.len(), 1, "logs read more than once");
    assert!(full_found[0].starts_with("timing: Claude: found 1 file in"));
    let mut plain: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    let mut full: serde_json::Value = serde_json::from_slice(&full.stdout).unwrap();
    assert_eq!(plain["sessions"].as_array().unwrap().len(), 0);
    assert!(plain.get("history").is_none());
    let history = full.as_object_mut().unwrap().remove("history").unwrap();
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["workspace"], "old");
    let full_only = full.as_object_mut().unwrap();
    assert!(full_only.remove("history_left_out_requests").is_some());
    // "now" is the run's own clock; everything else must match.
    plain.as_object_mut().unwrap().remove("now");
    full.as_object_mut().unwrap().remove("now");
    assert_eq!(plain, full);
}

// `--history` alone would print nothing useful, so it fails loudly.
#[test]
fn history_flag_without_json_exits_2() {
    let out = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"))
        .arg("--history")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "vettd-lens-preview: --history needs --json\n"
    );
}
