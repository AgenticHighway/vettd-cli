//! What the live page shows must be what `--json --history` prints for the
//! same logs, however the logs got there. Every log is hand-written.

use super::*;
use crate::local::{history_export, left_out_export, read_both, skipped_export};
use std::fs::{create_dir_all, read, remove_file, write, File};
use std::io::Write;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lens live & é {name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    create_dir_all(&dir).unwrap();
    dir
}

fn roots(home: &Path) -> Roots {
    Roots {
        claude: Some(home.join("claude")),
        codex: Some(home.join("codex")),
        relay: None,
    }
}

/// A Lens and the figures its page has, brought up to date as the server and
/// the page do it.
struct Page {
    home: PathBuf,
    live: Live,
    figures: Option<Figures>,
    /// Session number to session, as the page keeps them.
    had: HashMap<u64, Value>,
    /// The logs that the last look read from their start.
    started_over: Vec<PathBuf>,
}

impl Page {
    fn open(home: &Path) -> Self {
        let mut page = Page {
            home: home.to_path_buf(),
            live: Live {
                quiet: Duration::ZERO,
                ..Live::under(roots(home), Budgets::unsaved())
            },
            figures: None,
            had: HashMap::new(),
            started_over: Vec::new(),
        };
        page.look();
        page
    }

    /// One check, with a walk, and what the page then shows as `history`.
    fn look(&mut self) -> Vec<Value> {
        self.live.walk_at = None;
        self.live.check();
        let queue = self.live.queue.iter();
        self.started_over = queue.map(|job| job.path().to_path_buf()).collect();
        while self.live.read_next() {}
        let seen = self.figures.as_ref().map_or(0, |f| f.version);
        if let Some(new) = self.live.figures(self.figures.as_ref()) {
            assert_eq!(new.version, seen + 1);
            self.figures = Some(new);
        }
        let export = self.figures.as_ref().unwrap().export(seen);
        let mut shown = Vec::new();
        for entry in export["history"].as_array().unwrap() {
            let number = entry[0].as_u64().unwrap();
            if let Some(session) = entry.get(2) {
                self.had.insert(number, session.clone());
            }
            let mut session = self.had[&number].clone();
            session["session"] = entry[1].clone();
            shown.push(session);
        }
        shown
    }

    /// Looks, and holds what is shown against a read of the whole logs.
    fn same(&mut self, when: &str) {
        let shown = self.look();
        let mut notes = Vec::new();
        let (_, all) = read_both(&roots(&self.home), unix_now(), &Zone::here(), &mut notes);
        assert_eq!(Value::from(shown), history_export(&all), "{when}");
        let export = self.figures.as_ref().unwrap().export(u64::MAX);
        assert_eq!(export["skipped_logs"], skipped_export(&all), "{when}");
        let left_out = left_out_export(&all);
        assert_eq!(export["history_left_out_requests"], left_out, "{when}");
        assert_eq!(export["limit_hits"], all.limit_hits, "{when}");
    }

    fn requests(&mut self) -> usize {
        let shown = self.look();
        let count = |s: &Value| s["requests"].as_array().unwrap().len();
        shown.iter().map(count).sum()
    }
}

/// As if the file had been written a while ago.
fn long_ago(path: &Path) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
}

fn append(path: &Path, text: &[u8]) {
    let mut file = File::options().append(true).open(path).unwrap();
    file.write_all(text).unwrap();
}

fn claude(session: &str, id: &str, at: &str) -> String {
    format!(
        r#"{{"type":"assistant","sessionId":"{session}","cwd":"C:\\Users\\tester\\work\\api","timestamp":"2026-11-25T{at}Z","requestId":"rq-{id}","message":{{"id":"msg_{id}","model":"claude-opus-5-5","usage":{{"input_tokens":100,"output_tokens":10}}}}}}"#
    ) + "\n"
}

fn codex_header(id: &str, more: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{{"id":"{id}","cwd":"C:\\Users\\tester\\tool"{more}}}}}"#
    ) + "\n"
}

/// An older Codex's request: its own size, and the running total.
fn codex_count(at: &str, input: u64, total: u64) -> String {
    let usage = |n: u64| format!(r#"{{"input_tokens":{n},"output_tokens":1}}"#);
    format!(
        r#"{{"timestamp":"2026-11-25T{at}Z","type":"event_msg","payload":{{"type":"token_count","info":{{"last_token_usage":{},"total_token_usage":{}}}}}}}"#,
        usage(input),
        usage(total)
    ) + "\n"
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        match entry.path() {
            path if path.is_dir() => files.extend(files_under(&path)),
            path => files.push(path),
        }
    }
    files.sort();
    files
}

// The heart of it: a log that grows a piece at a time comes to the same as one
// read whole. Every hand-written log is grown this way, all of them together,
// with each state on the way held against a whole read: once cut between
// lines, as agents write them, and once cut anywhere.
#[test]
fn growing_logs_always_match_a_whole_read() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    let trees = [data.clone(), data.join("history")];
    for (tree, between_lines) in trees.iter().flat_map(|t| [(t, true), (t, false)]) {
        let home = scratch("grow");
        let files: Vec<(PathBuf, Vec<u8>)> = ["claude", "codex"]
            .iter()
            .filter(|agent| tree.join(agent).is_dir())
            .flat_map(|agent| files_under(&tree.join(agent)))
            .map(|from| {
                let to = home.join(from.strip_prefix(tree).unwrap());
                (to, read(from).unwrap())
            })
            .collect();
        assert!(files.len() > 1);
        let mut page = Page::open(&home);
        const PIECES: usize = 9;
        for piece in 0..=PIECES {
            for (i, (path, bytes)) in files.iter().enumerate() {
                // Each file starts and ends at its own time.
                let upto = |n: usize| {
                    let at = bytes.len() * n.saturating_sub(i % 3).min(6) / 6;
                    let line = bytes[..at].iter().rposition(|&b| b == b'\n');
                    match between_lines && at < bytes.len() {
                        true => line.map_or(0, |end| end + 1),
                        false => at,
                    }
                };
                let (from, to) = (upto(piece), upto(piece + 1));
                create_dir_all(path.parent().unwrap()).unwrap();
                if !path.exists() {
                    write(path, b"").unwrap();
                }
                append(path, &bytes[from..to]);
                // A whole read counts half a line as it stands, and so does
                // the live one once nothing more is being written.
                long_ago(path);
            }
            page.same(&format!("piece {piece} of {}", tree.display()));
            // Once a log has its first lines, Lens goes on from where it was.
            for log in ["s-aaa.jsonl", "rollout-root.jsonl"] {
                let over = page.started_over.iter().any(|path| path.ends_with(log));
                assert!(
                    !(between_lines && piece > 2 && over),
                    "{log}, piece {piece}"
                );
            }
        }
        assert!(!page.had.is_empty());
        std::fs::remove_dir_all(&home).unwrap();
    }
}

// Reading a log from its start on every new request would keep a processor
// busy for a person with years of them. The start is spoiled here once it was
// read: the figures would show if Lens went back to it.
#[test]
fn only_what_a_log_gained_is_read() {
    let home = scratch("tail");
    let project = home.join("claude").join("projects").join("p");
    let rollouts = home.join("codex").join("sessions").join("2026");
    create_dir_all(&project).unwrap();
    create_dir_all(&rollouts).unwrap();
    let (one, two) = (project.join("s-1.jsonl"), rollouts.join("rollout-1.jsonl"));
    let first = claude("s-1", "a", "09:00:00");
    write(&one, first.clone() + &claude("s-1", "b", "09:01:00")).unwrap();
    let header = codex_header("t-1", "");
    write(&two, header.clone() + &codex_count("09:01:00", 5, 5)).unwrap();
    let mut page = Page::open(&home);
    assert_eq!(page.requests(), 3);
    for (path, start, new) in [
        (&one, first.len(), claude("s-1", "c", "09:02:00")),
        (&two, header.len(), codex_count("09:02:00", 6, 11)),
    ] {
        let mut bytes = read(path).unwrap();
        bytes[..start - 1].fill(b' ');
        write(path, &bytes).unwrap();
        append(path, new.as_bytes());
    }
    assert_eq!(page.requests(), 5);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_log_written_anew_is_read_anew() {
    let home = scratch("anew");
    let project = home.join("claude").join("projects").join("p");
    create_dir_all(&project).unwrap();
    let log = project.join("s-1.jsonl");
    let lines = |ids: &[&str]| -> String {
        let lines = ids.iter().map(|id| claude("s-1", id, "09:00:00"));
        lines.collect()
    };
    write(&log, lines(&["a", "b", "c"])).unwrap();
    let mut page = Page::open(&home);
    assert_eq!(page.requests(), 3);
    // Shorter, longer with another end, and gone.
    write(&log, lines(&["d"])).unwrap();
    page.same("shorter");
    assert_eq!(page.requests(), 1);
    write(&log, lines(&["e", "f", "g", "h"])).unwrap();
    page.same("longer");
    assert_eq!(page.requests(), 4);
    remove_file(&log).unwrap();
    page.same("gone");
    assert_eq!(page.requests(), 0);
    std::fs::remove_dir_all(&home).unwrap();
}

// Half a line is a request still being written: it isn't damage, and it isn't
// skipped once its other half is there.
#[test]
fn half_a_line_waits_for_its_other_half() {
    let home = scratch("half");
    let project = home.join("claude").join("projects").join("p");
    create_dir_all(&project).unwrap();
    let log = project.join("s-1.jsonl");
    write(&log, claude("s-1", "a", "09:00:00")).unwrap();
    let mut page = Page::open(&home);
    let next = claude("s-1", "b", "09:01:00");
    let (half, rest) = next.split_at(60);
    append(&log, half.as_bytes());
    let shown = page.look();
    assert_eq!(shown[0]["requests"].as_array().unwrap().len(), 1);
    assert_eq!(shown[0]["incomplete"], false);
    append(&log, rest.as_bytes());
    page.same("whole again");
    assert_eq!(page.requests(), 2);
    // Left like that, it counts as `--json` counts it.
    let next = claude("s-1", "c", "09:02:00");
    let (half, rest) = next.split_at(60);
    append(&log, half.as_bytes());
    long_ago(&log);
    page.same("left half");
    assert_eq!(page.look()[0]["incomplete"], true);
    append(&log, rest.as_bytes());
    page.same("finished after all");
    assert_eq!(page.requests(), 3);
    std::fs::remove_dir_all(&home).unwrap();
}

// What a line means can hang on a file, or a line, that comes later.
#[test]
fn a_late_arrival_changes_what_was_read_before() {
    let home = scratch("late");
    let project = home.join("claude").join("projects").join("p");
    let subagents = project.join("s-1").join("subagents");
    let rollouts = home.join("codex").join("sessions").join("2026");
    create_dir_all(&subagents).unwrap();
    create_dir_all(&rollouts).unwrap();
    // A subagent's lines name a session that has no log yet: they count in
    // the session its folder names, until that log is there.
    write(
        subagents.join("agent-1.jsonl"),
        claude("s-2", "a", "09:00:00"),
    )
    .unwrap();
    let mut page = Page::open(&home);
    page.same("without the session's own log");
    write(project.join("s-2.jsonl"), claude("s-2", "b", "09:01:00")).unwrap();
    page.same("with it");
    assert_eq!(page.look().len(), 1);
    remove_file(project.join("s-2.jsonl")).unwrap();
    page.same("without it again");

    // A Codex log is told to be a fork by another thread's header, which
    // makes what stands before it a copy.
    let source =
        codex_header("t-1", "") + &codex_count("09:01:00", 5, 5) + &codex_count("09:02:00", 6, 11);
    write(rollouts.join("rollout-1.jsonl"), source).unwrap();
    let fork = rollouts.join("rollout-2.jsonl");
    let late = codex_header("t-2", "").replace("09:00:00", "09:05:00");
    write(&fork, late + &codex_count("09:05:00", 5, 5)).unwrap();
    page.same("two threads");
    append(&fork, codex_header("t-1", "").as_bytes());
    append(&fork, codex_count("09:05:01", 6, 11).as_bytes());
    page.same("one is a fork");
    // A title is read from a file of its own.
    write(
        home.join("codex").join("session_index.jsonl"),
        r#"{"id":"t-1","thread_name":"made up","updated_at":"1"}"#,
    )
    .unwrap();
    page.same("a title");
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_log_packed_or_of_an_unknown_kind_is_followed() {
    let home = scratch("packed");
    let rollouts = home.join("codex").join("sessions").join("2026");
    create_dir_all(&rollouts).unwrap();
    let plain = rollouts.join("rollout-1.jsonl");
    let text = codex_header("t-1", "") + &codex_count("09:01:00", 5, 5);
    write(&plain, &text).unwrap();
    let mut page = Page::open(&home);
    let before = page.look();
    write(
        rollouts.join("rollout-1.jsonl.zst"),
        zstd::encode_all(text.as_bytes(), 3).unwrap(),
    )
    .unwrap();
    remove_file(&plain).unwrap();
    page.same("packed");
    assert_eq!(page.look(), before);
    write(rollouts.join("rollout-2.jsonl.xz"), b"?").unwrap();
    page.same("a kind Lens doesn't know");
    std::fs::remove_dir_all(&home).unwrap();
}

// The page keeps a session by its number, so a number must never move to
// another session, and an unchanged one mustn't be sent again.
#[test]
fn a_page_is_sent_only_sessions_that_changed() {
    let home = scratch("sent");
    let project = home.join("claude").join("projects").join("p");
    create_dir_all(&project).unwrap();
    write(project.join("s-1.jsonl"), claude("s-1", "a", "09:00:00")).unwrap();
    write(project.join("s-2.jsonl"), claude("s-2", "b", "10:00:00")).unwrap();
    let mut page = Page::open(&home);
    let export = |page: &Page, seen| page.figures.as_ref().unwrap().export(seen)["history"].clone();
    assert_eq!(page.figures.as_ref().unwrap().version, 1);
    assert_eq!(page.figures.as_ref().unwrap().last(), Some(1795600800));
    page.look();
    let version = page.figures.as_ref().unwrap().version;
    assert_eq!(version, 1, "nothing changed");
    // The newest first: s-2 is number 0, s-1 number 1.
    append(
        &project.join("s-1.jsonl"),
        claude("s-1", "c", "11:00:00").as_bytes(),
    );
    // An older session turns up, which moves both along in start order.
    write(project.join("s-0.jsonl"), claude("s-0", "d", "08:00:00")).unwrap();
    page.same("one grew, one is new");
    let sent = export(&page, 1);
    assert_eq!(sent[0], json!([0, 2]), "unchanged: number and place only");
    assert_eq!((&sent[1][0], &sent[1][1]), (&json!(1), &json!(1)));
    assert_eq!(sent[1][2]["requests"].as_array().unwrap().len(), 2);
    assert_eq!((&sent[2][0], &sent[2][1]), (&json!(2), &json!(0)));
    assert!(sent[2][2].is_object());
    // A page that has nothing gets everything.
    let all = export(&page, 0);
    assert!(all.as_array().unwrap().iter().all(|s| s[2].is_object()));
    // Nothing that the export leaves out is in it, but the projects' folders.
    let mut all = page.figures.as_ref().unwrap().export(0);
    let budgets = all["budgets"].take().to_string();
    let text = all.to_string();
    for private in ["s-1", "msg_", "rq-", "tester", "Users"] {
        assert!(!text.contains(private), "{private} in {text}");
    }
    for private in ["s-1", "msg_", "rq-"] {
        assert!(!budgets.contains(private), "{private} in {budgets}");
    }
    std::fs::remove_dir_all(&home).unwrap();
}

// A virus scanner or a backup can hold a file for a moment. Its sessions
// mustn't vanish from the page and come back; if they can't be read for
// longer, the page says so as `--json` does.
#[cfg(unix)]
#[test]
fn a_log_that_cant_be_read_for_a_moment_keeps_its_figures() {
    use std::os::unix::fs::PermissionsExt;
    let home = scratch("held");
    let project = home.join("claude").join("projects").join("p");
    create_dir_all(&project).unwrap();
    let log = project.join("s-1.jsonl");
    write(&log, claude("s-1", "a", "09:00:00")).unwrap();
    let mut page = Page::open(&home);
    append(&log, claude("s-1", "b", "09:01:00").as_bytes());
    let mode = |mode| std::fs::set_permissions(&log, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o000);
    if File::open(&log).is_ok() {
        return; // The administrator can read everything.
    }
    assert_eq!(page.requests(), 1);
    page.same("still held");
    // One that stays so isn't added up again at every look.
    page.live.walk_at = None;
    page.live.check();
    while page.live.read_next() {}
    assert!(!page.live.changed());
    mode(0o600);
    page.same("free again");
    assert_eq!(page.requests(), 2);
    std::fs::remove_dir_all(&home).unwrap();
}

// The same can happen between the two passes over a Codex log. Its requests
// would be missing for good if the first pass alone said that it was read.
#[test]
fn a_codex_log_taken_between_its_two_passes_is_read_again() {
    let home = scratch("passes");
    let log = home.join("rollout-1.jsonl");
    let text = codex_header("t-1", "") + &codex_count("09:01:00", 5, 5);
    write(&log, &text).unwrap();
    let whole = || read_twice(&log, |limit| whole_lines(&log, limit));
    assert!(whole().complete);
    // It can't be opened a second time, or is shorter by then.
    let short = home.join("short.jsonl");
    write(&short, codex_header("t-1", "")).unwrap();
    for then in [home.join("none.jsonl"), short] {
        let read = read_twice(&log, |limit| match limit {
            None => whole_lines(&log, None),
            limit => whole_lines(&then, limit),
        });
        assert!(!read.complete, "{}", then.display());
    }
    // Half a line that comes in between is for the next look.
    let read = read_twice(&log, |limit| {
        if limit.is_some() {
            append(&log, b"{");
        }
        whole_lines(&log, limit)
    });
    assert!(read.complete);
    std::fs::remove_dir_all(&home).unwrap();
}
