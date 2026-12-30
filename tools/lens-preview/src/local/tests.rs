//! Reader tests on hand-written logs under `tests/data/`. Every line there
//! was written for these tests to mimic the observed shapes; none comes
//! from a real log.

use super::*;
use crate::plan::{has_reset, used};
use crate::{content, Page, Runtime, View};
use std::sync::Condvar;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
}

fn roots() -> Roots {
    Roots {
        claude: Some(data_dir().join("claude")),
        codex: Some(data_dir().join("codex")),
        relay: None,
    }
}

/// 2026-11-25 12:00 UTC: the test logs' "now".
fn now() -> i64 {
    parse_ts("2026-11-25T12:00:00Z").unwrap()
}

fn utc() -> Zone {
    Zone::named("UTC")
}

fn nov(day: u32) -> u32 {
    crate::data::days_from_civil(2026, 11, day) as u32
}

fn load() -> Data {
    read(&roots(), now(), Span::Week(None), &mut Vec::new())
}

fn found(agent: &str) -> Found {
    let mut found = Found::default();
    let history = History {
        cutoff: None,
        since: now() - HISTORY_DAYS * DAY,
    };
    let r = roots();
    match agent {
        "Claude" => claude::read(r.claude.as_deref().unwrap(), history, &mut found),
        _ => codex::read(r.codex.as_deref().unwrap(), history, &mut found),
    }
    found
}

fn slices<'a>(data: &'a Data, name: &str) -> Vec<&'a Session> {
    data.iter().filter(|s| s.name == name).collect()
}

fn texts(data: &Data, view: View) -> Vec<String> {
    content(&Page::new(view), data, false, 80, &Runtime::default())
        .2
        .into_iter()
        .map(|r| r.text)
        .collect()
}

// One response is written once per content block, with output tokens
// filling in as it streams. Summing lines would triple-count it, and the
// last line isn't always the largest.
#[test]
fn streamed_request_counts_once_with_its_largest_output() {
    let found = found("Claude");
    let rq1: Vec<_> = found
        .requests
        .iter()
        .filter(|r| r.ts == parse_ts("2026-11-24T23:50:00Z").unwrap())
        .collect();
    assert_eq!(rq1.len(), 1, "rq-1 is in two files and on three lines each");
    assert_eq!(rq1[0].tokens[3], 310);
}

// A resumed session copies earlier lines. The copy must not count again,
// and the request stays in the session that first recorded it.
#[test]
fn copied_request_and_rejection_count_once_in_the_first_session() {
    let found = found("Claude");
    let in_b: Vec<_> = found
        .requests
        .iter()
        .filter(|r| r.session == "s-bbb")
        .collect();
    assert_eq!(in_b.len(), 1, "only rq-4 is B's own");
    assert_eq!(found.limit_hits, 1, "rq-rej appears in two files");
}

#[test]
fn session_across_midnight_shows_on_both_days_and_counts_once() {
    let data = load();
    let a = slices(&data, "Renamed session title");
    let days: Vec<(u32, usize)> = a.iter().map(|s| (s.day, s.requests.len())).collect();
    // Nov 24: rq-1, rq-2. Nov 25: rq-3, two subagent requests and the
    // misfiled one from B's folder.
    assert_eq!(days, [(nov(24), 2), (nov(25), 4)]);
    assert_eq!(a[0].group, a[1].group);
    // A, B, C, the Codex root and the archived Codex session.
    assert_eq!(data.session_count(), 5);
    assert!(texts(&data, View::Home)
        .iter()
        .all(|t| !t.contains("review-kit")));
}

#[test]
fn subagents_roll_up_by_session_id_even_when_misfiled() {
    let data = load();
    let a = slices(&data, "Renamed session title");
    let subagent = a
        .iter()
        .flat_map(|s| &s.requests)
        .filter(|r| r.worker == "Subagent")
        .count();
    assert_eq!(subagent, 3);
    let b = slices(&data, "08:00");
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].requests.len(), 1);
}

// A file still being written ends in a cut-off line. The session is a
// floor, not wrong, and the preview keeps going.
#[test]
fn truncated_last_line_marks_partial_and_keeps_earlier_requests() {
    let data = load();
    let b = slices(&data, "08:00");
    assert!(b[0].incomplete);
    assert_eq!(b[0].requests[0].tokens[0], 40);
    assert!(!slices(&data, "Renamed session title")[0].incomplete);
}

#[test]
fn titles_use_the_latest_or_the_start_time() {
    let data = load();
    assert!(!slices(&data, "Renamed session title").is_empty());
    assert!(slices(&data, "Middle title").is_empty());
    assert_eq!(slices(&data, "Release title").len(), 2);
    assert_eq!(slices(&data, "07:05").len(), 1, "archived, no index entry");
}

// The workspace comes from cwd. The project folder spells out a full
// path and must never become a label.
#[test]
fn workspace_comes_from_cwd_never_the_project_folder() {
    let data = load();
    let mut workspaces: Vec<&str> = data.iter().map(|s| s.workspace).collect();
    workspaces.sort_unstable();
    workspaces.dedup();
    assert_eq!(workspaces, ["api", "docs", "web"]);
}

// rq-2's context grew by 1,000 tokens after a 3,000-character Read result
// and a 1,000-character Bash result.
#[test]
fn growth_splits_by_block_characters() {
    let data = load();
    let nov24 = slices(&data, "Renamed session title")[0];
    assert_eq!(nov24.sources[0], 750, "File reads");
    assert_eq!(nov24.sources[1], 250, "Shell output");
    assert_eq!(nov24.sources[7], 10, "rq-1's whole context, after a prompt");
}

// The hook's context reaches the model; the prompt snapshot isn't known
// to, so it adds nothing even though it is the largest block.
#[test]
fn hook_context_counts_and_prompt_snapshot_does_not() {
    let data = load();
    let nov25 = slices(&data, "Renamed session title")[1];
    assert_eq!(nov25.sources[6], 100, "Hooks");
    assert_eq!(nov25.sources.iter().sum::<u64>(), 100);
    let shares: u32 = data.token_sources.iter().map(|s| s.basis_points).sum();
    assert_eq!(shares, 10_000);
}

#[test]
fn codex_exec_output_stays_one_bucket() {
    let data = load();
    let root = slices(&data, "Release title")[0];
    assert_eq!(root.sources[0] + root.sources[1], 0);
    // resp-1: 1,000 tokens over 100 + 18 + 2,000 characters. resp-1b: 350.
    assert_eq!(root.sources[2], 944 + 350);
    assert_eq!(root.sources[5], 47);
}

#[test]
fn skills_count_once_per_request_and_codex_uses_are_estimated() {
    let data = load();
    let nov25 = slices(&data, "Renamed session title")[1];
    let skill = nov25.used.iter().find(|u| u.kind == "skill").unwrap();
    assert_eq!(
        (skill.name, skill.count, skill.copy),
        ("sample-skill", 1, "unknown")
    );
    assert!(!skill.estimated);
    let nov24 = slices(&data, "Renamed session title")[0];
    let mcp = nov24.used.iter().find(|u| u.kind == "MCP").unwrap();
    assert_eq!((mcp.name, mcp.count), ("sample-server", 1));
    // cloud_skills claims 9 uses; only the one SKILL.md read counts.
    let codex = slices(&data, "Release title")[0];
    let est = codex.used.iter().find(|u| u.kind == "skill").unwrap();
    assert_eq!(
        (est.name, est.count, est.copy),
        ("sample-skill", 1, "workspace")
    );
    assert!(est.estimated);
    let rows = texts(
        &data,
        View::Session(data.iter().position(|s| std::ptr::eq(s, codex)).unwrap()),
    );
    assert!(
        rows.iter()
            .any(|t| t.contains("sample-skill") && t.ends_with("(estimated)")),
        "{rows:?}"
    );
}

#[test]
fn codex_threads_join_their_root_and_archived_copies_count_once() {
    let data = load();
    let root = slices(&data, "Release title");
    let requests: Vec<_> = root.iter().flat_map(|s| &s.requests).collect();
    assert_eq!(
        requests.len(),
        3,
        "resp-1, resp-1b and the subagent's resp-2"
    );
    assert_eq!(
        requests.iter().filter(|r| r.worker == "Subagent").count(),
        1
    );
    // resp-2's totals disagree, so the whole session reads as partial.
    assert!(root.iter().all(|s| s.incomplete));
    // Cached input is inside input_tokens: fresh = 1,000 - 200.
    assert_eq!(requests[0].tokens[..2], [800, 200]);
    assert_eq!(data.limit_hits_by_agent.as_ref().unwrap()[1], ("Codex", 1));
}

// An export compared run to run, or against an older build, must only
// differ where the logs do. Requests used to follow a HashMap's order,
// which changes every run. Now they follow time, ties by request id.
#[test]
fn claude_requests_are_in_time_order_ties_by_request_id() {
    let tmp = std::env::temp_dir().join(format!("lens-order-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    // (request id, minute), written out of order, with ties on a minute.
    let written = [
        ("rq-k", 7),
        ("rq-c", 1),
        ("rq-p", 3),
        ("rq-a", 7),
        ("rq-m", 0),
        ("rq-f", 3),
        ("rq-z", 5),
        ("rq-b", 1),
        ("rq-q", 9),
        ("rq-d", 5),
        ("rq-n", 2),
        ("rq-e", 8),
        ("rq-y", 3),
        ("rq-g", 6),
        ("rq-h", 4),
        ("rq-j", 0),
    ];
    // Each request's fresh input names it: its place in `written`, plus 1.
    let lines: String = written
        .iter()
        .enumerate()
        .map(|(i, (id, minute))| {
            format!(
                r#"{{"type":"assistant","sessionId":"s-order","timestamp":"2026-11-25T10:{minute:02}:00Z","requestId":"{id}","message":{{"id":"m-{id}","model":"claude-opus-5-5","usage":{{"input_tokens":{},"output_tokens":1}},"content":[]}}}}"#,
                i + 1
            ) + "\n"
        })
        .collect();
    std::fs::write(project.join("s-order.jsonl"), lines).unwrap();
    let roots = Roots {
        claude: Some(tmp.clone()),
        codex: None,
        relay: None,
    };
    let order = || -> Vec<u32> {
        read(&roots, now(), Span::Week(None), &mut Vec::new())
            .iter()
            .flat_map(|s| &s.requests)
            .map(|r| r.tokens[0])
            .collect()
    };
    let (first, second) = (order(), order());
    std::fs::remove_dir_all(&tmp).unwrap();
    let mut expected: Vec<(u32, &str, u32)> = written
        .iter()
        .enumerate()
        .map(|(i, &(id, minute))| (minute, id, i as u32 + 1))
        .collect();
    expected.sort();
    let expected: Vec<u32> = expected.into_iter().map(|e| e.2).collect();
    assert_eq!(first, expected);
    assert_eq!(second, expected);
}

// Codex hands over a session's root rollout before its subagent's. A
// subagent request made between two of the root's sits between them, and
// two at the same second keep the order they were read in.
#[test]
fn codex_subagent_requests_interleave_by_time() {
    let req = |worker: &'static str, at: &str, fresh: u32| Req {
        agent: "Codex",
        session: "th-root".into(),
        ts: parse_ts(at).unwrap(),
        worker,
        model: "gpt-5.5",
        tokens: [fresh, 0, 0, 0],
        cost: None,
        sources: [0; BUCKETS.len()],
        folder: "",
        id: 0,
    };
    let found = Found {
        requests: vec![
            req("Main", "2026-11-25T09:30:00Z", 1),
            req("Main", "2026-11-25T10:30:00Z", 2),
            req("Subagent", "2026-11-25T10:00:00Z", 3),
            req("Subagent", "2026-11-25T10:30:00Z", 4),
        ],
        ..Found::default()
    };
    let read = Read::new(found, Vec::new(), None);
    let data = assemble(&read, now(), &utc(), false, &mut Vec::new());
    let order: Vec<(&str, u32)> = data
        .iter()
        .flat_map(|s| &s.requests)
        .map(|r| (r.worker, r.tokens[0]))
        .collect();
    assert_eq!(
        order,
        [("Main", 1), ("Subagent", 3), ("Main", 2), ("Subagent", 4)]
    );
}

#[test]
fn unpriced_models_show_unpriced_never_zero() {
    let data = load();
    let id = data.iter().position(|s| s.name == "09:12").unwrap();
    let day = texts(&data, View::Day(nov(25)));
    let row = day.iter().find(|t| t.starts_with("09:12")).unwrap();
    assert!(row.contains("unpriced"), "{row}");
    let (_, scope, _) = content(
        &Page::new(View::Session(id)),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(scope.contains("No request has a rate"), "{scope}");
    assert!(!scope.contains("$0.00"));
}

#[test]
fn local_dollars_are_api_equivalent() {
    let data = load();
    let id = data.iter().position(|s| s.name == "Release title").unwrap();
    let (_, scope, _) = content(
        &Page::new(View::Session(id)),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(scope.contains("USD API-equivalent"), "{scope}");
    assert!(!scope.contains("priced)"), "{scope}");
    let (answer, chips, _) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(answer.ends_with("API-equivalent"), "{answer}");
    assert!(chips.ends_with("API-equivalent USD"), "{chips}");
    // The answer is the period at a glance: sessions · requests · tokens ·
    // USD, in that order, so the local line reads like the fixture's.
    assert_eq!(
        answer,
        "5 sessions · 13 requests · 7k tokens · ≥$0.01 API-equivalent"
    );
}

// Readings from concurrent sessions arrive out of step, resets_at drifts
// by seconds, and sides can swap. All of them are one window each.
#[test]
fn codex_windows_group_by_time_with_a_running_maximum() {
    let mut notes = Vec::new();
    let data = read(&roots(), now(), Span::Week(None), &mut notes);
    let window = |name: &str| {
        data.windows
            .iter()
            .find(|w| w.agent == "Codex" && w.name == name)
            .unwrap()
    };
    let five: Vec<u32> = window("5-hour").readings.iter().map(|r| r.1).collect();
    assert_eq!(five, [30, 30, 33]);
    assert_eq!(used(window("5-hour"), data.now), Some(33));
    let weekly: Vec<u32> = window("weekly").readings.iter().map(|r| r.1).collect();
    assert_eq!(weekly, [40, 45, 50]);
    assert!(
        notes.iter().any(|n| n.contains("1 empty rate_limits side")),
        "{notes:?}"
    );
    // Claude windows need the relay: no reading, nothing selectable.
    let rows = crate::headroom(&data).2;
    let claude: Vec<_> = rows
        .iter()
        .filter(|r| r.text.starts_with("Claude ·"))
        .collect();
    assert_eq!(claude.len(), 2);
    assert!(claude
        .iter()
        .all(|r| r.open.is_none() && r.text.ends_with("relay")));
    assert!(rows
        .iter()
        .any(|r| r.text == "  Claude 5-hour: relay not set up"));
}

// With no relay, the gap is context for the history, not the answer: the
// answer stays about pace. The relay note must sit under "Last 4 weeks"
// and not leak into the fixture, which has Claude readings.
#[test]
fn local_headroom_names_the_missing_relay_under_history() {
    let (answer, _, rows) = crate::headroom(&load());
    assert_eq!(answer, "No window is on pace to fill before it resets.");
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    let at = |s: &str| texts.iter().position(|t| t.trim() == s).unwrap();
    let note = at("Claude windows need the statusline");
    assert!(at("── Last 4 weeks ──") < note && note < at("── How to read it ──"));
    assert_eq!(texts[note + 1].trim(), "relay; Lens doesn't guess them.");
    // Without the relay, the weekly history says what it needs and shows no
    // Claude weekly percentage rather than a guessed one.
    assert!(at("Claude weekly endings need the statusline relay") > at("── Last 4 weeks ──"));
    assert!(texts
        .iter()
        .filter(|t| t.trim_start().starts_with("Claude"))
        .all(|t| !t.contains('%')));

    let fixture = crate::headroom(&Data::fixture()).2;
    assert!(!fixture
        .iter()
        .any(|r| r.text.contains("need the statusline")));
}

#[test]
fn window_that_reset_shows_no_share() {
    let midnight = now().div_euclid(DAY) * DAY;
    let readings = [Reading {
        ts: now() - 5 * 3600,
        minutes: 300,
        percent: 80.0,
        resets_at: now() - 40 * 60,
    }];
    let windows = codex::windows(&readings, midnight, &utc(), &mut Vec::new());
    let five = &windows[0];
    let now_minutes = ((now() - midnight) / 60) as i32;
    assert!(has_reset(five, now_minutes));
    assert_eq!(used(five, now_minutes), None);
}

#[test]
fn missing_directory_is_a_note_not_an_error() {
    let roots = Roots {
        claude: roots().claude,
        codex: Some(data_dir().join("no-such-codex")),
        relay: None,
    };
    let mut notes = Vec::new();
    let data = read(&roots, now(), Span::Week(None), &mut notes);
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("Codex: no sessions directory")),
        "{notes:?}"
    );
    assert!(data.iter().all(|s| s.agent == "Claude"));
    assert!(!data.is_empty());
}

// A quiet week is not a first run: logs were found, so Home keeps the
// usual answer and points to the older sessions instead of saying no logs.
#[test]
fn no_sessions_still_answers() {
    let data = test_quiet_week();
    assert!(data.is_empty() && !data.no_logs());
    let (answer, _, rows) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert_eq!(answer, "No sessions in the last 7 days");
    assert!(rows
        .iter()
        .any(|r| r.text == "Older sessions are in History"
            && r.open.map(|o| o.0) == Some(View::History)));
    assert!(!rows.iter().any(|r| r.text.contains("no logs")));
}

// A first run with no logs must say so, and where Lens looked, rather than
// show a week of zeros that reads like a quiet week. The stderr notes are
// hidden under the screen, so Home is where the person learns it.
#[test]
fn no_logs_at_all_says_so_and_where_it_looked() {
    let data = test_no_logs();
    assert!(data.no_logs());
    let (answer, _, rows) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert_eq!(answer, crate::plan::NO_LOGS);
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    let claude = texts
        .iter()
        .position(|t| t.starts_with("Claude: no logs in "));
    let codex = texts
        .iter()
        .position(|t| t.starts_with("Codex: no logs in "));
    let help = texts
        .iter()
        .position(|t| *t == "--help says where Lens looks");
    // Where it looked comes first, and those rows open nothing.
    assert_eq!(
        (claude, codex, help),
        (Some(0), Some(1), Some(2)),
        "{texts:?}"
    );
    assert!(rows[..3].iter().all(|r| r.open.is_none()));
    // With no reading anywhere, Lens says it has none rather than that
    // nothing is filling, on Home and on Plan headroom.
    assert!(texts.contains(&"Plan windows: no readings yet"));
    assert_eq!(crate::headroom(&data).0, crate::plan::NO_READINGS);
    // History has nothing to point to.
    assert!(!texts.contains(&"Older sessions are in History"));
}

// Only the missing agent is named; the other's sessions still load and the
// answer stays about usage.
#[test]
fn one_missing_agent_is_named_on_home() {
    let roots = Roots {
        claude: roots().claude,
        codex: Some(data_dir().join("no-such-codex")),
        relay: None,
    };
    let data = read(&roots, now(), Span::Week(None), &mut Vec::new());
    assert!(!data.no_logs());
    let (answer, _, rows) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(answer.contains("sessions"), "{answer}");
    let named: Vec<&str> = rows
        .iter()
        .map(|r| r.text.as_str())
        .filter(|t| t.contains("no logs in"))
        .collect();
    assert_eq!(named.len(), 1, "{named:?}");
    assert!(named[0].starts_with("Codex: no logs in "));
}

// The fixture has no folders, so none of the first-run rows can leak into
// its screens or its export.
#[test]
fn fixture_shows_no_folder_rows() {
    let data = Data::fixture();
    assert!(data.folders.is_empty() && !data.no_logs());
    let texts = texts(&data, View::Home);
    assert!(!texts.iter().any(|t| t.contains("no logs in")
        || t == "Older sessions are in History"
        || t == "Plan windows: no readings yet"));
}

// A folder under the home folder is shown as the person would type it,
// so the screen doesn't spell out their user name.
#[test]
fn folders_under_home_are_shown_from_tilde() {
    let Some(home) = home_dir() else { return };
    let shown = as_typed(&home.join(".claude"));
    assert_eq!(shown, format!("~{}.claude", std::path::MAIN_SEPARATOR));
    assert_eq!(as_typed(&home), "~");
}

#[test]
fn period_across_a_month_end_sorts_by_date() {
    let dec2 = parse_ts("2026-12-02T08:00:00Z").unwrap();
    let data = read(
        &Roots {
            claude: None,
            codex: None,
            relay: None,
        },
        dec2,
        Span::Week(None),
        &mut Vec::new(),
    );
    let labels: Vec<String> = data
        .days
        .iter()
        .map(|&d| crate::data::day_label(d))
        .collect();
    assert_eq!(
        labels,
        ["Nov 26", "Nov 27", "Nov 28", "Nov 29", "Nov 30", "Dec 1", "Dec 2"]
    );
    assert_eq!(data.period(), "Nov 26-Dec 2, 2026");
}

// Old files are never opened; files from the last 28 days only add
// limit hits when none of their requests fall in the period.
#[test]
fn files_older_than_28_days_are_not_opened() {
    let tmp = std::env::temp_dir().join(format!("lens-mtime-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |id: &str| {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-10-30T10:00:00Z","isApiErrorMessage":true,"requestId":"{id}","quotaLimits":{{"rateLimitType":"five_hour","status":"rejected"}},"message":{{"model":"<synthetic>"}}}}"#
        )
    };
    let day = Duration::from_secs(DAY as u64);
    let run_at = UNIX_EPOCH + Duration::from_secs(now() as u64);
    for (name, age) in [("old", 30), ("recent", 20)] {
        let path = project.join(format!("{name}.jsonl"));
        std::fs::write(&path, line(name)).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(run_at - day * age).unwrap();
    }
    let roots = Roots {
        claude: Some(tmp.clone()),
        codex: None,
        relay: None,
    };
    let cutoff = run_at - day * 28;
    let since = parse_ts("2026-10-28T12:00:00Z").unwrap();
    let data = read(&roots, now(), Span::Week(Some(cutoff)), &mut Vec::new());
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(since < parse_ts("2026-10-30T10:00:00Z").unwrap());
    assert_eq!(data.limit_hits_by_agent.as_ref().unwrap()[0], ("Claude", 1));
    assert!(data.is_empty());
}

/// Every identifier the hand-written logs hold. None may reach an export.
const SECRETS: &[&str] = &[
    "s-aaa",
    "s-bbb",
    "rq-1",
    "msg-rq",
    "tu-1",
    "th-root",
    "th-sub",
    "resp-1",
    "c-1",
    "t-9",
    "tester",
    "secret-project",
    "example.invalid",
    "SECRET-PROMPT-TEXT",
    "Renamed session title",
    "Release title",
    "sample-skill",
    "sample-server",
    ".agents/skills/sample",
    "s-old",
    "s-span",
    "rq-span",
    "rq-old",
    "old-work",
];

// The export may be shared. It holds aggregates only: none of the test
// logs' IDs, paths, folder names, titles, skill or server names or text.
#[test]
fn local_export_holds_no_identifiers() {
    let data = load();
    let json = export(&data);
    let text = json.to_string();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} leaked into the export");
    }
    assert_eq!(json["source"], "local");
    assert_eq!(json["synthetic"], false);
    assert!(json["now_minutes_from_nov_18"].is_null());
    assert!(json["claude_weekly_ends_percent"].is_null());
    let by_agent: u64 = json["limit_hits_by_agent"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_u64().unwrap())
        .sum();
    assert_eq!(json["limit_hits"], by_agent);
    for section in [
        "snapshot",
        "components",
        "placements",
        "scans",
        "synthetic_sections",
    ] {
        assert!(json.get(section).is_none(), "{section}");
    }
    assert_eq!(json["estimated_sections"][0], "token_sources");
    let claude_windows = json["windows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["agent"] == "Claude");
    assert!(claude_windows
        .into_iter()
        .all(|w| w["readings"].as_array().unwrap().is_empty()));
}

fn screen(data: &Data, stack: &[Page], (w, h): (u16, u16)) -> String {
    use ratatui::backend::TestBackend;
    let rt = Runtime::default();
    let page = stack.last().unwrap();
    let (title, scope, rows) = content(page, data, false, crate::screen::list_width(w), &rt);
    let active = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.open.map(|open| (i, open)))
        .nth(page.selected);
    let mut term = ratatui::Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| {
        crate::screen::draw(
            f,
            stack,
            data,
            false,
            (&title, &scope),
            &rows,
            active,
            &rt,
            false,
        )
    })
    .unwrap();
    let buffer = term.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buffer[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

// The top bar is the first place a person learns whose numbers they see.
#[test]
fn top_bar_names_the_source_at_80x24() {
    let local = screen(&load(), &[Page::new(View::Home)], (80, 24));
    let top = local.lines().next().unwrap();
    assert!(
        top.contains("local logs · read-only · nothing leaves this machine"),
        "{top}"
    );
    assert!(!top.contains("synthetic data"), "{top}");
    assert!(local.contains("WHERE TOKENS WENT (ESTIMATED)"), "{local}");
    let fixture = screen(&Data::fixture(), &[Page::new(View::Home)], (80, 24));
    let top = fixture.lines().next().unwrap();
    assert!(
        top.contains("synthetic data · nothing leaves this machine"),
        "{top}"
    );
}

// Lens on real logs shows only what the logs hold: no view a person can
// reach from Home, Find or the plan windows opens the synthetic inventory,
// and help doesn't list its keys.
#[test]
fn local_data_reaches_no_synthetic_view() {
    let data = load();
    let synthetic = |v: &View| {
        matches!(
            v,
            View::Inventory
                | View::Component(..)
                | View::Placement(_)
                | View::Observation(..)
                | View::Signal(..)
                | View::Change(..)
                | View::Apply(..)
        )
    };
    let mut find = Page::new(View::Find);
    find.filter = "e".into();
    let mut queue = vec![Page::new(View::Home), Page::new(View::Headroom), find];
    let mut seen = Vec::new();
    while let Some(page) = queue.pop() {
        if seen.contains(&page.view) || seen.len() > 400 {
            continue;
        }
        seen.push(page.view);
        let (_, scope, rows) = content(&page, &data, false, 80, &Runtime::default());
        assert!(!scope.contains("synthetic"), "{:?}: {scope}", page.view);
        for (view, _) in rows.iter().filter_map(|r| r.open) {
            assert!(!synthetic(&view), "{:?} opens {view:?}", page.view);
            queue.push(Page::new(view));
        }
    }
    assert!(seen.len() > 10, "walked only {seen:?}");
    let mut find = Page::new(View::Find);
    find.filter = "rev".into();
    let (title, _, rows) = content(&find, &data, false, 80, &Runtime::default());
    assert_eq!(title, "Find a day or session");
    let shown: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert!(shown.iter().all(|t| !t.contains("review-kit")), "{shown:?}");
    let help = texts(&data, View::Help);
    assert!(
        help.iter().all(|t| !t.to_lowercase().contains("inventory")),
        "{help:?}"
    );
    assert!(texts(&Data::fixture(), View::Help)
        .iter()
        .any(|t| t.contains("Component inventory")));
}

// Claude's project folder spells out a path. No screen a person can reach
// on local data draws it, or any part of it, as a label.
#[test]
fn no_reachable_screen_shows_a_project_folder() {
    let data = load();
    let mut queue = vec![vec![View::Home], vec![View::Home, View::Headroom]];
    let mut seen = Vec::new();
    while let Some(views) = queue.pop() {
        let view = *views.last().unwrap();
        if seen.contains(&view) || seen.len() > 400 {
            continue;
        }
        seen.push(view);
        let stack: Vec<Page> = views.iter().map(|v| Page::new(*v)).collect();
        let drawn = screen(&data, &stack, (100, 40));
        for folder in ["C--Users", "secret-project", "old-work"] {
            assert!(!drawn.contains(folder), "{view:?} shows {folder}:\n{drawn}");
        }
        let (_, _, rows) = content(
            stack.last().unwrap(),
            &data,
            false,
            100,
            &Runtime::default(),
        );
        for (next, _) in rows.iter().filter_map(|r| r.open) {
            let mut deeper = views.clone();
            deeper.push(next);
            queue.push(deeper);
        }
    }
    assert!(seen.len() > 10, "walked only {seen:?}");
}

// Token parts are read from usage; where they came from is estimated.
// Only the estimate may carry the word.
#[test]
fn token_detail_marks_only_estimates() {
    let data = load();
    let id = data
        .iter()
        .position(|s| s.name == "Renamed session title")
        .unwrap();
    let rows = texts(&data, View::Tokens(id));
    assert!(rows
        .iter()
        .any(|t| t.starts_with("File reads") && t.ends_with("estimated")));
    assert!(rows
        .iter()
        .filter(|t| t.starts_with("Fresh input") || t.starts_with("Output"))
        .all(|t| !t.contains("estimated")));
    assert!(
        rows.iter().any(|t| t.contains("prompt_snapshot")),
        "{rows:?}"
    );
}

// A 5-hour window opens the day of its latest reading, wherever "now" is.
#[test]
fn five_hour_row_opens_its_latest_reading_day() {
    let data = load();
    let rows = crate::headroom(&data).2;
    let five = rows
        .iter()
        .find(|r| r.text.starts_with("Codex · 5-hour"))
        .unwrap();
    assert!(
        matches!(five.open, Some((View::Day(d), _)) if d == nov(25)),
        "{}",
        five.text
    );
    let screen = screen(
        &data,
        &[Page::new(View::Home), Page::new(View::Headroom)],
        (80, 24),
    );
    assert!(
        screen.contains("Limits stopped work: Claude 1×, Codex 1×"),
        "{screen}"
    );
}

// Skill and MCP names often differ only at the end, and may hold wide
// characters, so the name column keeps both ends and its width in cells.
#[test]
fn long_use_names_keep_both_ends_and_their_column() {
    let mut data = load();
    let id = data.iter().position(|s| !s.used.is_empty()).unwrap();
    data.sessions[id].used[0].name = "release-notes-writer-v2";
    let rows = texts(&data, View::Session(id));
    let row = rows
        .iter()
        .find(|t| t.contains("release"))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert!(row.contains(" release-…iter-v2 x"), "{row}");
    data.sessions[id].used[0].name = "日本語のスキル名前です";
    let rows = texts(&data, View::Session(id));
    let row = rows.iter().find(|t| t.contains('日')).unwrap();
    let count = row.find(" x").unwrap();
    assert_eq!(crate::model::cells(&row[..count]), 5 + 1 + 16, "{row}");
}

// A weekly window spans days, so its row opens the week, not one day.
#[test]
fn weekly_row_opens_the_week_view() {
    let rows = crate::headroom(&load()).2;
    let weekly = rows
        .iter()
        .find(|r| r.text.starts_with("Codex · weekly"))
        .unwrap();
    assert!(
        matches!(weekly.open, Some((View::Week, _))),
        "{}",
        weekly.text
    );
}

// Local shares are estimates, but they must still account for every token
// and keep Hooks visible, even when hooks used nothing.
#[test]
fn local_token_shares_sum_to_whole_and_list_hooks() {
    let data = load();
    let total: u32 = data.token_sources.iter().map(|s| s.basis_points).sum();
    assert_eq!(total, 10_000);
    assert!(data.token_sources.iter().any(|s| s.name == "Hooks"));
}

// A local export adds exactly these fields, so a consumer can tell the two
// apart and a new field can't slip in unnoticed.
#[test]
fn local_export_adds_six_fields_and_drops_the_synthetic_ones() {
    let keys = |v: &Value| -> std::collections::BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    };
    let local = export(&load());
    let fixture = crate::export(&Data::fixture(), "default");
    let added: Vec<String> = keys(&local).difference(&keys(&fixture)).cloned().collect();
    assert_eq!(
        added,
        [
            "estimated_sections",
            "left_out_requests",
            "limit_hits_by_agent",
            "now",
            "skipped_logs",
            "today"
        ]
    );
    assert_eq!(local["today"], "2026-11-25");
    let dropped: Vec<String> = keys(&fixture).difference(&keys(&local)).cloned().collect();
    assert_eq!(
        dropped,
        ["components", "corpus", "placements", "scans", "snapshot"]
    );
    let now = local["now"].as_str().unwrap();
    let shape: String = now
        .chars()
        .map(|c| if c.is_ascii_digit() { '9' } else { c })
        .collect();
    assert_eq!(shape, "9999-99-99T99:99:99Z", "{now}");
}

// A window that already reached 100% says when it frees up, not a "full
// by" time that has passed. The test reset is 14:00:03; minutes round
// up, so a reset is never shown before it happens.
#[test]
fn full_window_says_until_when() {
    let mut data = load();
    let five = data
        .windows
        .iter_mut()
        .find(|w| w.agent == "Codex" && w.name == "5-hour")
        .unwrap();
    five.readings = Cow::Owned(vec![(10, 40), (60, 100)]);
    let (answer, _, _) = crate::headroom(&data);
    assert!(
        answer.ends_with("is 100% used. It's full until 14:01."),
        "{answer}"
    );
}

/// A hand-written relay file in a temporary directory, from (when, window,
/// share, reset) tuples given as timestamps.
fn relay_file(name: &str, records: &[(&str, &str, f64, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lens-relay-read-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("relay.jsonl");
    let text: String = records
        .iter()
        .map(|&(t, w, pct, resets)| {
            format!(
                "{}\n",
                serde_json::json!({
                    "t": parse_ts(t).unwrap(),
                    "w": w,
                    "pct": pct,
                    "resets_at": parse_ts(resets).unwrap(),
                })
            )
        })
        .collect();
    std::fs::write(&file, text + "{\"t\":17").unwrap();
    file
}

fn with_relay(file: &Path) -> Data {
    let roots = Roots {
        relay: Some(file.to_path_buf()),
        ..roots()
    };
    read(&roots, now(), Span::Week(None), &mut Vec::new())
}

#[test]
fn relay_readings_feed_claude_windows_like_codex() {
    let file = relay_file(
        "feed",
        &[
            (
                "2026-11-04T10:00:00Z",
                "seven_day",
                30.0,
                "2026-11-11T00:00:00Z",
            ),
            (
                "2026-11-10T10:00:00Z",
                "seven_day",
                38.0,
                "2026-11-11T00:00:00Z",
            ),
            (
                "2026-11-12T10:00:00Z",
                "seven_day",
                20.0,
                "2026-11-18T00:00:00Z",
            ),
            (
                "2026-11-17T10:00:00Z",
                "seven_day",
                55.0,
                "2026-11-18T00:00:05Z",
            ),
            (
                "2026-11-25T09:30:00Z",
                "five_hour",
                20.0,
                "2026-11-25T14:00:00Z",
            ),
            (
                "2026-11-25T10:30:00Z",
                "five_hour",
                40.0,
                "2026-11-25T14:00:00Z",
            ),
        ],
    );
    let data = with_relay(&file);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    let rows = crate::headroom(&data).2;
    let five = rows
        .iter()
        .find(|r| r.text.starts_with("Claude · 5-hour"))
        .unwrap();
    assert!(
        five.text.contains("40%") && five.text.contains('~'),
        "{}",
        five.text
    );
    assert!(
        five.text.ends_with("relay") && five.open.is_some(),
        "{}",
        five.text
    );
    // The only weekly readings belong to a window that already reset.
    let weekly = rows
        .iter()
        .find(|r| r.text.starts_with("Claude · weekly"))
        .unwrap();
    assert!(weekly.text.contains(" —  "), "{}", weekly.text);
    assert!(weekly.open.is_none());
    assert!(rows
        .iter()
        .any(|r| r.text == "  Claude weekly reset; no relay reading since"));
    assert!(rows
        .iter()
        .any(|r| r.text == "Claude weekly ended at 38%, 55% (2 weeks of relay data)"));
    assert!(!rows
        .iter()
        .any(|r| r.text.contains("relay; Lens doesn't guess")));
    let json = export(&data);
    assert_eq!(
        json["claude_weekly_ends_percent"],
        serde_json::json!([38, 55])
    );
    let claude5 = json["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["agent"] == "Claude" && w["name"] == "5-hour")
        .unwrap();
    assert_eq!(claude5["readings"].as_array().unwrap().len(), 2);
}

#[test]
fn relay_file_without_a_window_says_no_reading_yet() {
    let file = relay_file(
        "partial",
        &[(
            "2026-11-25T10:30:00Z",
            "five_hour",
            12.0,
            "2026-11-25T14:00:00Z",
        )],
    );
    let data = with_relay(&file);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    let rows = crate::headroom(&data).2;
    assert!(rows
        .iter()
        .any(|r| r.text == "  Claude weekly: no relay reading yet"));
    assert!(rows
        .iter()
        .any(|r| r.text == "Claude weekly: no full week of relay data yet"));
    assert!(export(&data)["claude_weekly_ends_percent"].is_null());
}

// The fixture never reads local files, the relay included.
#[test]
fn fixture_keeps_its_synthetic_claude_windows() {
    let data = Data::fixture();
    assert!(data
        .windows
        .iter()
        .filter(|w| w.agent == "Claude")
        .all(|w| w.readings.len() >= 2 && w.note.is_none()));
}

// Review fixes (PR #338).

fn window_of(data: &Data, agent: &str, name: &str) -> Window {
    data.windows
        .iter()
        .find(|w| w.agent == agent && w.name == name)
        .unwrap()
        .clone()
}

// The synthetic inventory describes the fixture's sessions. Feeding it
// real sessions would show components that were never observed.
#[test]
fn synthetic_component_screens_keep_their_history_on_local_data() {
    let data = load();
    let rows = texts(&data, View::Component(0, crate::Scope::WEEK));
    assert!(rows.iter().any(|t| t.starts_with("Nov 16")), "{rows:?}");
}

// A fork copies requests with their timestamps. On a tie, the file
// created first (the original) owns them, whatever the names sort as.
#[test]
fn copied_request_belongs_to_the_earlier_created_file() {
    let tmp = std::env::temp_dir().join(format!("lens-fork-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |sid: &str, cwd: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"{sid}","cwd":"{cwd}","timestamp":"2026-11-25T10:00:00Z","requestId":"rq","message":{{"model":"claude-opus-5-5","usage":{{"input_tokens":5,"output_tokens":5}}}}}}"#
        )
    };
    let original = project.join("z-original.jsonl");
    let fork = project.join("a-fork.jsonl");
    std::fs::write(&original, line("z-original", "/w/orig")).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&fork, line("a-fork", "/w/fork")).unwrap();
    let created = |f: &Path| std::fs::metadata(f).and_then(|m| m.created()).ok();
    let ordered = created(&original).is_some() && created(&original) < created(&fork);
    let roots = Roots {
        claude: Some(tmp.clone()),
        codex: None,
        relay: None,
    };
    let data = read(&roots, now(), Span::Week(None), &mut Vec::new());
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(data.len(), 1, "the copied request counts once");
    // Where the platform records no creation time, file names decide.
    let owner = if ordered { "orig" } else { "fork" };
    assert_eq!(data[0].workspace, owner);
}

// A forecast whose time passed with no newer reading says nothing about
// now; only a reading of 100% says a window is full.
#[test]
fn elapsed_forecast_is_not_full_and_a_full_reading_is() {
    let mut data = load();
    let now = data.now;
    let mut w = window_of(&data, "Codex", "5-hour");
    w.precise.clear();
    // 20% then 60% project 100% within the hour, long before now, but
    // the last reading is 60%.
    w.readings = Cow::Owned(vec![(10, 20), (30, 60)]);
    assert!(crate::plan::full_at(&w).unwrap() < now);
    assert!(crate::soonest(std::slice::from_ref(&w), now).is_none());
    // One reading of 100%, no trend: full now.
    w.readings = Cow::Owned(vec![(60, 100)]);
    let (_, share) = crate::soonest(std::slice::from_ref(&w), now).unwrap();
    assert_eq!(share, 100);
    data.windows = vec![w];
    let (answer, _, _) = crate::headroom(&data);
    assert!(answer.contains("full until"), "{answer}");
}

// On real logs Plan headroom said "No window is on pace to fill" beside a
// Codex row far over 100%, which read as a bug. A pace that filled the window
// before now, unconfirmed, must be named as "may be full", on Home too.
#[test]
fn elapsed_forecast_says_may_be_full() {
    let mut data = load();
    let mut w = window_of(&data, "Codex", "5-hour");
    w.precise.clear();
    w.readings = Cow::Owned(vec![(10, 20), (30, 60)]);
    let start = w.start.unwrap();
    data.windows = vec![w];
    let (answer, _, rows) = crate::headroom(&data);
    let last = crate::plan::clock(data.today, start + 30);
    let at = crate::plan::clock(data.today, start + 50);
    assert_eq!(
        answer,
        format!("Codex 5-hour may be full: 60% at {last}, on pace to fill by {at}.")
    );
    assert!(rows[0].text.contains("~"), "{}", rows[0].text);
    let (_, _, home) = crate::home(&data, false);
    assert!(home[0].text.starts_with("Codex 5-hour: 60%, may be full"));
    assert!(matches!(home[0].open, Some((View::Headroom, _))));
}

#[test]
fn no_rate_at_all_reads_unpriced_never_zero() {
    let mut data = load();
    data.sessions.retain(|s| s.name == "09:12");
    let (answer, _, _) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(answer.ends_with("unpriced API-equivalent"), "{answer}");
    let (week, _, rows) = content(
        &Page::new(View::Week),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(week.contains("unpriced"), "{week}");
    let nov25 = rows.iter().find(|r| r.text.starts_with("Nov 25")).unwrap();
    assert!(
        nov25.text.contains("unpriced") && nov25.text.ends_with("partial"),
        "{}",
        nov25.text
    );
}

// On real logs Week marked days "partial" for unpriced requests, but
// their Day views said nothing, so the floor went unexplained. Day must
// call the same day partial, for the same reason, and say what "≥" means.
#[test]
fn unpriced_day_is_partial_on_day_as_on_week() {
    let mut data = load();
    // Complete input, no rate: unpriced is the only reason to be partial.
    data.sessions.retain(|s| s.name == "09:12");
    assert!(!data.sessions[0].incomplete);
    let (title, scope, _) = content(
        &Page::new(View::Day(nov(25))),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(title.ends_with("≥ partial"), "{title}");
    assert!(scope.ends_with("≥ means at least"), "{scope}");
    // Counting requests needs no rate, so the same day is not partial.
    let (title, _, _) = content(
        &Page::new(View::Day(nov(25))),
        &data,
        true,
        80,
        &Runtime::default(),
    );
    assert!(!title.contains("partial"), "{title}");
}

// Some requests priced and some not: the row's dollars are a floor and
// must say so, or they read as exact.
#[test]
fn partly_priced_session_row_ends_in_floor_mark() {
    let mut s = tiny_session(0);
    let mut unpriced = s.requests[0].clone();
    unpriced.exact = None;
    s.requests.push(unpriced);
    let row = crate::session_row(0, &s, false, 8);
    assert!(row.text.ends_with(" ≥"), "{}", row.text);
    assert!(!crate::session_row(0, &s, true, 8).text.ends_with(" ≥"));
}

fn tiny_session(group: usize) -> Session {
    Session {
        day: nov(25),
        name: "tiny",
        workspace: "api",
        agent: "Claude",
        incomplete: false,
        requests: vec![Request {
            worker: "Main",
            model: "m",
            tokens: [0; 4],
            milli_usd_per_ktok: None,
            exact: Some([0.4, 0.0, 0.0, 0.0]),
        }],
        observed: Vec::new(),
        group,
        used: Vec::new(),
        sources: vec![0; BUCKETS.len()],
        active: Vec::new(),
    }
}

// Many sessions under half a cent each still add up.
#[test]
fn dollar_totals_round_once() {
    let mut data = load();
    data.sessions = (0..4).map(tiny_session).collect();
    assert!(data.iter().all(|s| s.cents() == 0));
    assert_eq!(crate::total(data.iter(), false), 2);
    let (answer, _, _) = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(answer.contains("$0.02"), "{answer}");
}

// A request whose usage is null or cut short is missing, not zero, and
// its session still shows, as incomplete.
#[test]
fn null_usage_is_missing_and_its_session_still_shows() {
    let tmp = std::env::temp_dir().join(format!("lens-null-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("s-null.jsonl"),
        r#"{"type":"assistant","sessionId":"s-null","timestamp":"2026-11-25T10:00:00Z","requestId":"rq","message":{"model":"claude-opus-5-5","usage":null}}"#,
    )
    .unwrap();
    let codex = tmp.join("codex").join("sessions");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(
        codex.join("rollout-null.jsonl"),
        concat!(
            r#"{"type":"session_meta","timestamp":"2026-11-25T09:00:00Z","payload":{"id":"th-null","cwd":"/w/x"}}"#,
            "\n",
            r#"{"type":"token_usage_record","timestamp":"2026-11-25T09:05:00Z","payload":{"response_id":"r","usage":{"input_tokens":5}}}"#,
            "\n"
        ),
    )
    .unwrap();
    let roots = Roots {
        claude: Some(tmp.clone()),
        codex: Some(tmp.join("codex")),
        relay: None,
    };
    let data = read(&roots, now(), Span::Week(None), &mut Vec::new());
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(data.len(), 2, "both sessions show");
    assert!(data.iter().all(|s| s.incomplete && s.requests.is_empty()));
}

// Readings sit on one minute grid: a reset at 04:00:30 hasn't happened at
// 04:00:10, and a reading just after midnight stays on its own day.
#[test]
fn window_minutes_never_reset_early_or_shift_days() {
    let midnight = parse_ts("2026-11-25T00:00:00Z").unwrap();
    let readings = [Reading {
        ts: parse_ts("2026-11-25T00:00:20Z").unwrap(),
        minutes: 300,
        percent: 10.0,
        resets_at: parse_ts("2026-11-25T04:00:30Z").unwrap(),
    }];
    let w = codex::windows(&readings, midnight, &utc(), &mut Vec::new()).remove(0);
    let at = |hms: &str| ((parse_ts(hms).unwrap() - midnight) / 60) as i32;
    assert!(!has_reset(&w, at("2026-11-25T04:00:10Z")));
    assert!(has_reset(&w, at("2026-11-25T04:01:00Z")));
    let reading_minute = w.start.unwrap() + w.readings[0].0 as i32;
    assert_eq!(
        reading_minute.div_euclid(1440),
        0,
        "the reading is on Nov 25"
    );
}

// Review fixes (PR #339).

// Relay readings seconds apart give no pace (a line through them projects
// nonsense). Five minutes apart, a fractional rise isn't rounded away.
#[test]
fn pace_uses_unrounded_relay_readings() {
    let reading = |ts, pct| (ts, "five_hour", pct, "2026-11-25T14:00:00Z");
    let close = relay_file(
        "close",
        &[
            reading("2026-11-25T10:00:05Z", 40.0),
            reading("2026-11-25T10:00:50Z", 40.4),
        ],
    );
    let data = with_relay(&close);
    std::fs::remove_dir_all(close.parent().unwrap()).unwrap();
    let w = window_of(&data, "Claude", "5-hour");
    assert_eq!(crate::pace(&w), None, "45 s apart is too close for a pace");
    let apart = relay_file(
        "apart",
        &[
            reading("2026-11-25T10:00:00Z", 40.0),
            reading("2026-11-25T10:06:00Z", 40.4),
        ],
    );
    let data = with_relay(&apart);
    std::fs::remove_dir_all(apart.parent().unwrap()).unwrap();
    let w = window_of(&data, "Claude", "5-hour");
    // Rounded, 40% -> 40% looks flat; 0.4 points in 6 minutes is ~56% by
    // the 14:00 reset.
    assert_eq!(crate::pace(&w), Some(56));
    let file = relay_file(
        "fraction",
        &[
            (
                "2026-11-25T10:00:00Z",
                "five_hour",
                0.4,
                "2026-11-25T14:00:00Z",
            ),
            (
                "2026-11-25T11:00:00Z",
                "five_hour",
                0.6,
                "2026-11-25T14:00:00Z",
            ),
        ],
    );
    let data = with_relay(&file);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    // Rounded, 0% -> 1% in an hour would read as 1 point an hour; it is 0.2.
    assert_eq!(crate::pace(&window_of(&data, "Claude", "5-hour")), Some(1));
}

// A window that has reset has no current reading, so its row opens
// nothing.
#[test]
fn reset_relay_window_row_opens_nothing() {
    let file = relay_file(
        "expired",
        &[(
            "2026-11-17T10:00:00Z",
            "seven_day",
            55.0,
            "2026-11-18T00:00:00Z",
        )],
    );
    let data = with_relay(&file);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    let rows = crate::headroom(&data).2;
    let weekly = rows
        .iter()
        .find(|r| r.text.starts_with("Claude · weekly"))
        .unwrap();
    assert!(weekly.open.is_none(), "{}", weekly.text);
}

// Backported from the PR #339 review: pace and reset rows on Codex windows.

fn codex_five_hour(points: &[(&str, f64)]) -> Window {
    let midnight = parse_ts("2026-11-25T00:00:00Z").unwrap();
    let resets_at = parse_ts("2026-11-25T14:00:00Z").unwrap();
    let readings: Vec<Reading> = points
        .iter()
        .map(|&(ts, percent)| Reading {
            ts: parse_ts(ts).unwrap(),
            minutes: 300,
            percent,
            resets_at,
        })
        .collect();
    codex::windows(&readings, midnight, &utc(), &mut Vec::new()).remove(0)
}

// Readings seconds apart give no pace; a fractional rise over longer
// isn't rounded away.
#[test]
fn pace_uses_unrounded_readings() {
    let w = codex_five_hour(&[
        ("2026-11-25T10:00:05Z", 40.0),
        ("2026-11-25T10:00:50Z", 40.4),
    ]);
    assert_eq!(crate::pace(&w), None, "45 s apart is too close for a pace");
    assert_eq!(crate::full_at(&w), None);
    let w = codex_five_hour(&[("2026-11-25T10:00:00Z", 0.4), ("2026-11-25T11:00:00Z", 0.6)]);
    // Rounded, 0% -> 1% in an hour would project 4%; it is 0.2 points an hour.
    assert_eq!(crate::pace(&w), Some(1));
}

// A window that has reset has no current reading, so its row opens
// nothing, even when the day of its last reading has sessions.
#[test]
fn reset_codex_window_row_opens_nothing() {
    let mut data = load();
    let midnight = data.today as i64 * DAY;
    let readings = [Reading {
        ts: midnight + 60,
        minutes: 300,
        percent: 55.0,
        resets_at: midnight + 3600,
    }];
    data.windows = codex::windows(&readings, midnight, &utc(), &mut Vec::new());
    assert!(data.days.contains(&data.today));
    assert!(has_reset(&data.windows[0], data.now));
    let rows = crate::headroom(&data).2;
    let five = rows
        .iter()
        .find(|r| r.text.starts_with("Codex · 5-hour"))
        .unwrap();
    assert!(five.open.is_none(), "{}", five.text);
    // Used and pace read "—", and the next row says why.
    assert_eq!(five.text.matches('—').count(), 2, "{}", five.text);
    assert!(!five.text.contains("55%"), "{}", five.text);
    assert!(
        rows.iter()
            .any(|r| r.text.contains("Codex 5-hour reset; no reading since")),
        "{:?}",
        rows.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
}

/// The hand-written logs only History tests read: an old session and one
/// that spans the period's start. `test_data` never reads them.
fn history_roots() -> Roots {
    Roots {
        claude: Some(data_dir().join("history").join("claude")),
        codex: None,
        relay: None,
    }
}

// The dashboard never opens a file untouched for 28 days, so startup stays
// fast; History exists to show exactly those sessions. If the two spans
// read the same files, either startup slows or History misses old work.
#[test]
fn old_file_is_read_for_history_and_not_for_the_dashboard() {
    let tmp = std::env::temp_dir().join(format!("lens-history-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let path = project.join("s-old.jsonl");
    std::fs::copy(
        data_dir().join("history/claude/projects/C--Users-tester-old-work/s-old.jsonl"),
        &path,
    )
    .unwrap();
    let day = Duration::from_secs(DAY as u64);
    let run_at = UNIX_EPOCH + Duration::from_secs(now() as u64);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(run_at - day * 90).unwrap();
    drop(file);
    let roots = Roots {
        claude: Some(tmp.clone()),
        codex: None,
        relay: None,
    };
    let week = read(
        &roots,
        now(),
        Span::Week(Some(run_at - day * 28)),
        &mut Vec::new(),
    );
    let all = read(&roots, now(), Span::All, &mut Vec::new());
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(week.is_empty());
    assert_eq!(week.limit_hits, 0);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].requests.len(), 1);
    assert_eq!(crate::data::day_label(all[0].day), "Aug 27");
}

// A session that began the day before the period shows only its in-period
// requests on the dashboard, which counts the week. History answers "what
// did that session cost", so it must count every request, or a session
// opened from History would understate itself.
#[test]
fn session_spanning_the_period_start_counts_all_requests_in_history() {
    let span = |data: &Data| -> Vec<(u32, usize)> {
        data.iter()
            .filter(|s| s.workspace == "web")
            .map(|s| (s.day, s.requests.len()))
            .collect()
    };
    let week = read(&history_roots(), now(), Span::Week(None), &mut Vec::new());
    let all = read(&history_roots(), now(), Span::All, &mut Vec::new());
    assert_eq!(span(&week), [(nov(19), 2)]);
    assert_eq!(span(&all), [(nov(18), 6)], "one row, on the day it started");
}

// History lists newest first, so the latest work is at the top.
#[test]
fn history_lists_sessions_newest_first() {
    let all = read(&history_roots(), now(), Span::All, &mut Vec::new());
    let days: Vec<u32> = all.iter().map(|s| s.day).collect();
    assert_eq!(
        days,
        [nov(18), crate::data::days_from_civil(2026, 8, 27) as u32]
    );
}

// `--json --history` may be shared like plain `--json`, so History's
// entries follow the same rules: aggregates only, no identifiers, and
// each entry has exactly the fields a `sessions` entry has.
#[test]
fn history_export_holds_no_identifiers_and_matches_sessions_fields() {
    let mut json = export(&load());
    let mut history = read(&roots(), now(), Span::All, &mut Vec::new());
    history.sessions.extend(test_history().sessions);
    json.as_object_mut()
        .unwrap()
        .insert("history".into(), history_export(&history));
    let text = json.to_string();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} leaked into history");
    }
    let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    let entries = json["history"].as_array().unwrap();
    assert_eq!(entries.len(), history.len());
    for entry in entries {
        assert_eq!(keys(entry), keys(&json["sessions"][0]));
    }
}

// `--json --history` reads every file once and builds both views from it.
// Each view must come out exactly as its own read gives it, or one read
// would change what Lens reports instead of only how fast.
#[test]
fn one_read_gives_what_two_reads_gave() {
    for roots in [roots(), history_roots()] {
        let (week, all) = read_both(&roots, now(), &utc(), &mut Vec::new());
        let alone = read(&roots, now(), Span::Week(None), &mut Vec::new());
        let history = read(&roots, now(), Span::All, &mut Vec::new());
        assert_eq!(export(&week).to_string(), export(&alone).to_string());
        assert_eq!(
            history_export(&all).to_string(),
            history_export(&history).to_string()
        );
        assert!(!all.is_empty());
    }
}

// A Codex reading from weeks ago describes a window that ended long ago.
// The week leaves it out even when one read of every file brought it in,
// the way the dashboard's own read never opened its file.
#[test]
fn week_leaves_out_readings_older_than_its_files() {
    let reading = |ts: i64| Reading {
        ts,
        minutes: 300,
        percent: 40.0,
        resets_at: ts + 3_600,
    };
    let old = now() - (HISTORY_DAYS + 2) * DAY;
    let only = |r: Reading| {
        let found = Found {
            readings: vec![r],
            ..Found::default()
        };
        Read::new(found, Vec::new(), None)
    };
    let read = only(reading(old));
    let week = assemble(&read, now(), &utc(), false, &mut Vec::new());
    let codex: Vec<_> = week.windows.iter().filter(|w| w.agent == "Codex").collect();
    assert!(
        codex.iter().all(|w| w.start.is_none()),
        "stale window shown"
    );
    let recent = only(reading(now() - DAY));
    let week = assemble(&recent, now(), &utc(), false, &mut Vec::new());
    assert!(week
        .windows
        .iter()
        .any(|w| w.agent == "Codex" && w.start.is_some()));
}

// Plain `--json` is what other tools already parse: loading History must
// not add a key or move a byte.
#[test]
fn dashboard_export_is_unchanged_by_reading_history() {
    let data = load();
    let before = export(&data).to_string();
    let history = read(&roots(), now(), Span::All, &mut Vec::new());
    assert!(!history.is_empty());
    assert_eq!(export(&data).to_string(), before);
    assert!(export(&data).get("history").is_none());
}

// Logs are read a line at a time so a log file of hundreds of MB isn't
// held whole (reading one whole once took nearly three times its size).
// The streamed lines must be the ones the whole-file read gave: "\n" and
// "\r\n" endings, blank lines skipped, a bad or cut-off line skipped and
// flagged, and an unreadable file flagged with no lines.
#[test]
fn streamed_lines_match_the_whole_file_rules() {
    let tmp = std::env::temp_dir().join(format!("lens-lines-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("log.jsonl");
    let mut bytes =
        b"{\"a\":1}\r\n\n   \r\n{\"b\":\"x\xffy\"}\nnot json\n{\"c\":3}\n{\"d\":".to_vec();
    std::fs::write(&path, &bytes).unwrap();
    let mut lines = lines_of(&path);
    let got: Vec<Value> = lines.by_ref().collect();
    assert_eq!(
        got,
        vec![
            serde_json::json!({"a": 1}),
            serde_json::json!({"b": "x\u{fffd}y"}),
            serde_json::json!({"c": 3}),
        ]
    );
    assert!(lines.broken);
    // Without the bad and cut-off lines, nothing is flagged.
    bytes.truncate(b"{\"a\":1}\r\n\n   \r\n{\"b\":\"x\xffy\"}\n".len());
    std::fs::write(&path, &bytes).unwrap();
    let (clean, broken) = read_lines(&path);
    assert_eq!(clean.len(), 2);
    assert!(!broken);
    let (none, missing) = read_lines(&tmp.join("absent.jsonl"));
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(none.is_empty() && missing);
}

/// The old one-line rule, kept here to check the fast path and the
/// threads against: lossy text, blank lines skipped, the rest parsed.
fn old_rule(raw: &[u8]) -> Vec<Option<Value>> {
    raw.split_inclusive(|b| *b == b'\n')
        .filter_map(|line| {
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let text = String::from_utf8_lossy(line);
            (!text.trim().is_empty()).then(|| serde_json::from_str(&text).ok())
        })
        .collect()
}

/// Hand-written lines that test the rules: endings, blanks, bad UTF-8,
/// broken JSON, nesting past serde_json's depth limit, and plain ones.
fn tricky_lines(n: usize) -> Vec<u8> {
    let mut raw = Vec::new();
    for i in 0..n {
        match i % 9 {
            0 => raw.extend(format!("{{\"n\":{i}}}\r\n").as_bytes()),
            1 => raw.extend(b"\n   \r\n"),
            2 => raw.extend(b"{\"b\":\"x\xffy\"}\n"),
            3 => raw.extend(b"not json\n"),
            4 => {
                raw.extend("[".repeat(200).as_bytes());
                raw.extend("]".repeat(200).as_bytes());
                raw.push(b'\n');
            }
            5 => raw.extend(format!("{}{}\n", "[".repeat(100), "]".repeat(100)).as_bytes()),
            6 => raw.extend(" {\"t\":\"caf\u{e9} \u{2603}\"}\t\n".as_bytes()),
            7 => raw.extend("\u{a0}{\"nbsp\":1}\n".as_bytes()),
            _ => raw.extend(format!("{{\"pad\":\"{}\"}}\n", "x".repeat(i % 4000)).as_bytes()),
        }
    }
    raw
}

// Batches are parsed on several threads, in chunks: the results must come
// back in line order and match the one-line rule exactly.
#[test]
fn parallel_batches_keep_order_and_the_line_rules() {
    let raw = tricky_lines(2_000);
    let batch: Vec<Vec<u8>> = raw
        .split_inclusive(|b| *b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    let got: Vec<Option<Value>> = super::parse_batch(&batch, raw.len())
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(got, old_rule(&raw));
}

// A file big enough to be parsed in parallel batches, across a batch
// boundary, gives the lines and the broken flag the one-line rule gives.
#[test]
fn big_files_parse_in_batches_like_small_ones() {
    let tmp = std::env::temp_dir().join(format!("lens-big-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("big.jsonl");
    let mut raw = Vec::new();
    while raw.len() < 20 << 20 {
        raw.extend(tricky_lines(500));
    }
    std::fs::write(&path, &raw).unwrap();
    let want = old_rule(&raw);
    let mut lines = lines_of(&path);
    let got: Vec<Value> = lines.by_ref().collect();
    assert!(lines.broken);
    assert_eq!(got, want.iter().flatten().cloned().collect::<Vec<_>>());
    // Clean lines only: nothing is flagged.
    let mut clean = Vec::new();
    while clean.len() < 9 << 20 {
        clean.extend(b"{\"a\":1}\r\n\n{\"b\":\"x\xffy\"}\n");
    }
    std::fs::write(&path, &clean).unwrap();
    let (values, broken) = read_lines(&path);
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(!broken);
    assert_eq!(values.len(), old_rule(&clean).len());
}

/// What one agent's reader finds under `root`, requests in time order.
fn found_in(agent: &str, root: &Path) -> Found {
    let mut found = Found::default();
    let history = History {
        cutoff: None,
        since: now() - HISTORY_DAYS * DAY,
    };
    match agent {
        "Claude" => claude::read(root, history, &mut found),
        _ => codex::read(root, history, &mut found),
    }
    found.requests.sort_by_key(|r| r.ts);
    found
}

// Lines are one request when they share a message id and a request id, as
// ccusage and session-scanner count them. The line with the most tokens in
// all is the request, model included.
#[test]
fn claude_request_is_its_message_and_request_id() {
    let tmp = std::env::temp_dir().join(format!("lens-key-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |minute: u32, request: Option<&str>, id: &str, model: &str, usage: &str| {
        let request = request.map_or(String::new(), |r| format!(r#""requestId":"{r}","#));
        format!(
            r#"{{"type":"assistant","sessionId":"s-key","timestamp":"2026-11-25T10:{minute:02}:00Z",{request}"message":{{"id":"{id}","model":"{model}","usage":{usage},"content":[]}}}}"#
        ) + "\n"
    };
    let lines = [
        // One request streamed on two lines: the larger counts, model and all.
        line(0, Some("rq-1"), "m-1", "claude-haiku-4-5", r#"{"input_tokens":10,"output_tokens":1}"#),
        line(0, Some("rq-1"), "m-1", "claude-opus-5-5", r#"{"input_tokens":10,"output_tokens":50}"#),
        // Same request id, another message: another request.
        line(1, Some("rq-1"), "m-2", "claude-sonnet-5-5", r#"{"input_tokens":5,"output_tokens":5}"#),
        // Equal totals: the line that splits its cache write says more.
        line(2, Some("rq-2"), "m-3", "claude-opus-5-5", r#"{"input_tokens":1,"output_tokens":1,"cache_creation_input_tokens":8}"#),
        line(2, Some("rq-2"), "m-3", "claude-opus-5-5", r#"{"input_tokens":1,"output_tokens":1,"cache_creation_input_tokens":8,"cache_creation":{"ephemeral_5m_input_tokens":8,"ephemeral_1h_input_tokens":0}}"#),
        // No request id: a real message id is one request in its session...
        line(3, None, "msg_a", "claude-opus-5-5", r#"{"input_tokens":3,"output_tokens":1}"#),
        line(4, None, "msg_a", "claude-opus-5-5", r#"{"input_tokens":3,"output_tokens":4}"#),
        // ...but a placeholder id is one only at the same time.
        line(5, None, "placeholder", "claude-opus-5-5", r#"{"input_tokens":2,"output_tokens":1}"#),
        line(6, None, "placeholder", "claude-opus-5-5", r#"{"input_tokens":2,"output_tokens":1}"#),
    ]
    .concat();
    std::fs::write(project.join("s-key.jsonl"), lines).unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let seen: Vec<_> = found
        .requests
        .iter()
        .map(|r| (r.model, r.tokens[3], r.cost.is_some()))
        .collect();
    assert_eq!(
        seen,
        [
            ("claude-opus-5-5", 50, true),
            ("claude-sonnet-5-5", 5, true),
            ("claude-opus-5-5", 1, true),
            ("claude-opus-5-5", 4, true),
            ("claude-opus-5-5", 1, true),
            ("claude-opus-5-5", 1, true),
        ]
    );
}

// A gateway or cloud provider can leave out the request id. A resumed session
// then copies the lines under its own session id, and counting them per
// session would count, and price, the same request twice.
#[test]
fn copied_request_without_a_request_id_counts_once() {
    let tmp = std::env::temp_dir().join(format!("lens-copy-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |session: &str, minute: u32, id: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"{session}","timestamp":"2026-11-25T10:{minute:02}:00Z","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":3,"output_tokens":4}},"content":[]}}}}"#
        ) + "\n"
    };
    let first = |session: &str| line(session, 0, "msg_a") + &line(session, 1, "placeholder");
    std::fs::write(project.join("s-first.jsonl"), first("s-first")).unwrap();
    // The resumed session goes on with a request of its own.
    std::fs::write(
        project.join("s-resumed.jsonl"),
        first("s-resumed") + &line("s-resumed", 9, "msg_b") + &line("s-resumed", 10, "placeholder"),
    )
    .unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let start = parse_ts("2026-11-25T10:00:00Z").unwrap();
    let seen: Vec<_> = found.requests.iter().map(|r| (r.ts - start) / 60).collect();
    assert_eq!(seen, [0, 1, 9, 10]);
}

// What the live page saves tells requests apart by a number. Two with a
// gateway's one id in the same second need two, and a copy has the original's.
#[test]
fn saved_numbers_differ_by_request_and_not_by_session() {
    let numbers = |session: &str| {
        let tmp = std::env::temp_dir().join(format!("lens-numbers-{}", std::process::id()));
        let project = tmp.join("projects").join("p");
        std::fs::create_dir_all(&project).unwrap();
        let lines = no_request_id(session, 0, "placeholder", 4, "")
            + &no_request_id(session, 0, "placeholder", 5, "").replace(".123Z", ".456Z")
            + &no_request_id(session, 1, "msg_a", 6, "");
        std::fs::write(project.join(format!("{session}.jsonl")), lines).unwrap();
        let found = found_in("Claude", &tmp);
        std::fs::remove_dir_all(&tmp).unwrap();
        let mut ids: Vec<u64> = found.requests.iter().map(|r| r.id).collect();
        ids.sort();
        ids
    };
    let first = numbers("s-first");
    assert!(first.len() == 3 && first[0] != first[1] && first[1] != first[2]);
    assert_eq!(numbers("s-resumed"), first);
}

/// One made-up assistant line with no request id, at `second` past 10:00.
fn no_request_id(session: &str, second: u32, id: &str, output: u32, content: &str) -> String {
    let (minute, second) = (second / 60, second % 60);
    format!(
        r#"{{"type":"assistant","sessionId":"{session}","timestamp":"2026-11-25T10:{minute:02}:{second:02}.123Z","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":3,"output_tokens":{output}}},"content":[{content}]}}}}"#
    ) + "\n"
}

/// The files, by path under `projects/`, as (seconds past 10:00, output
/// tokens, session) per request, and the skill and MCP uses.
fn claude_requests(name: &str, files: &[(&str, String)]) -> (Vec<(i64, u32, String)>, usize) {
    let tmp = std::env::temp_dir().join(format!("lens-{name}-{}", std::process::id()));
    for (path, lines) in files {
        let path = tmp.join("projects").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, lines).unwrap();
    }
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let start = parse_ts("2026-11-25T10:00:00Z").unwrap();
    let mut seen: Vec<_> = found
        .requests
        .into_iter()
        .map(|r| (r.ts - start, r.tokens[3], r.session))
        .collect();
    seen.sort();
    (seen, found.uses.len())
}

// Some gateways hand out the same id again and again. Only a copied line has
// the same id, time and usage: anything less is another request, and dropping
// it would hide real spend.
#[test]
fn reused_ids_in_other_sessions_are_other_requests() {
    let files = [
        (
            "p/s-one.jsonl",
            no_request_id("s-one", 0, "msg_fixed", 4, "")
                + &no_request_id("s-one", 60, "placeholder", 5, ""),
        ),
        // Another project, a real id reused later and a placeholder used in
        // the same millisecond by a session running at the same time.
        (
            "q/s-two.jsonl",
            no_request_id("s-two", 30, "msg_fixed", 4, "")
                + &no_request_id("s-two", 60, "placeholder", 6, ""),
        ),
    ];
    let (seen, _) = claude_requests("reused", &files);
    let [one, two] = ["s-one", "s-two"].map(String::from);
    assert_eq!(
        seen,
        [
            (0, 4, one.clone()),
            (30, 4, two.clone()),
            (60, 5, one),
            (60, 6, two)
        ]
    );
}

// A request streamed over several lines, then copied by a fork, and by a fork
// of that fork in another project, is still one request with its largest
// output, and its MCP call one use. Each session's own requests stay.
#[test]
fn streamed_request_copied_twice_counts_once() {
    let call = r#"{"type":"tool_use","id":"tu-1","name":"mcp__docs__find","input":{}}"#;
    let streamed = |session: &str| {
        no_request_id(session, 0, "msg_a", 1, "")
            + &no_request_id(session, 2, "msg_a", 90, call)
            + &no_request_id(session, 3, "msg_a", 40, "")
    };
    let fork = |session: &str| streamed(session) + &no_request_id(session, 60, "msg_b", 7, "");
    let files = [
        // Cut off before its last line was written.
        (
            "p/s-1.jsonl",
            no_request_id("s-1", 0, "msg_a", 1, "") + &no_request_id("s-1", 2, "msg_a", 90, call),
        ),
        ("p/s-2.jsonl", fork("s-2")),
        (
            "q/s-3.jsonl",
            fork("s-3") + &no_request_id("s-3", 120, "msg_c", 8, ""),
        ),
        // One file that holds the first session's own lines and its copies.
        ("q/s-4.jsonl", streamed("s-1") + &streamed("s-4")),
        // The second session's subagent asks for something of its own.
        (
            "p/s-2/subagents/agent-1.jsonl",
            no_request_id("s-2", 61, "msg_d", 9, ""),
        ),
    ];
    let (seen, uses) = claude_requests("forks", &files);
    let counted: Vec<_> = seen.iter().map(|r| (r.0, r.1)).collect();
    assert_eq!(counted, [(0, 90), (60, 7), (61, 9), (120, 8)]);
    assert_eq!(uses, 1);
}

// One file can hold two sessions' copies of the same request. When their last
// lines tie, the same one must win every time, or the total would change from
// run to run.
#[test]
fn tied_copies_in_one_file_give_the_same_figures_every_time() {
    let copy = |session: &str| no_request_id(session, 0, "msg_a", 1, "");
    // Equal totals, split differently, so they cost different amounts.
    let last = |session: &str, fresh: u32, output: u32| {
        no_request_id(session, 5, "msg_a", output, "")
            .replace(r#""input_tokens":3"#, &format!(r#""input_tokens":{fresh}"#))
    };
    let files = [
        ("p/s-1.jsonl", copy("s-1")),
        // A subagent file's lines name their own sessions.
        ("p/s-2.jsonl", String::new()),
        ("p/s-3.jsonl", String::new()),
        (
            "p/s-1/subagents/agent-1.jsonl",
            copy("s-2") + &copy("s-3") + &last("s-2", 10, 50) + &last("s-3", 50, 10),
        ),
    ];
    for _ in 0..20 {
        let (seen, _) = claude_requests("tied", &files);
        assert_eq!(seen, [(0, 50, "s-1".to_string())]);
    }
}

// Older Codex rollouts log only `token_count` events. Each one whose running
// total moved is a request with its `last_token_usage`; a repeat is none.
// Rollouts with `token_usage_record` lines take their requests from those.
#[test]
fn codex_reads_token_count_events_when_no_usage_records() {
    let tmp = std::env::temp_dir().join(format!("lens-count-{}", std::process::id()));
    let day = tmp.join("sessions").join("2026").join("11").join("25");
    std::fs::create_dir_all(&day).unwrap();
    let meta = |id: &str| {
        format!(
            r#"{{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{{"id":"{id}","cwd":"/w/demo"}}}}"#
        ) + "\n"
    };
    let context = r#"{"timestamp":"2026-11-25T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.4"}}"#.to_string() + "\n";
    let count = |minute: u32, total: (u64, u64, u64), last: Option<(u64, u64, u64)>| {
        let usage = |(i, c, o): (u64, u64, u64)| {
            format!(
                r#"{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o},"total_tokens":{}}}"#,
                i + o
            )
        };
        let last = last.map_or(String::new(), |l| {
            format!(r#","last_token_usage":{}"#, usage(l))
        });
        format!(
            r#"{{"timestamp":"2026-11-25T09:{minute:02}:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{}{last}}}}}}}"#,
            usage(total)
        ) + "\n"
    };
    let old = [
        meta("t-old"),
        context.clone(),
        count(1, (100, 40, 10), Some((100, 40, 10))),
        // The same event again: the total didn't move.
        count(2, (100, 40, 10), Some((100, 40, 10))),
        count(3, (300, 140, 30), Some((200, 100, 20))),
        // No last_token_usage: how far the total moved.
        count(4, (350, 150, 35), None),
    ]
    .concat();
    std::fs::write(day.join("rollout-old.jsonl"), old).unwrap();
    let record = r#"{"timestamp":"2026-11-25T09:05:00Z","type":"token_usage_record","payload":{"response_id":"r-1","usage":{"input_tokens":70,"cached_input_tokens":20,"output_tokens":7,"total_tokens":77}}}"#.to_string() + "\n";
    let new = [
        meta("t-new"),
        context,
        record,
        // Codex logs a request's record first, then its event.
        count(5, (70, 20, 7), Some((70, 20, 7))),
    ]
    .concat();
    std::fs::write(day.join("rollout-new.jsonl"), new).unwrap();
    let found = found_in("Codex", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let requests = &found.requests;
    let tokens: Vec<_> = requests.iter().map(|r| r.tokens).collect();
    assert_eq!(
        tokens,
        [
            [60, 40, 0, 10],
            [100, 100, 0, 20],
            [40, 10, 0, 5],
            [50, 20, 0, 7]
        ]
    );
    assert!(requests
        .iter()
        .all(|r| r.model == "gpt-5.4" && r.cost.is_some()));
    assert!(found.sessions.values().all(|m| !m.partial));
}

// OpenAI prices a cache write by its lifetime, 30 minutes or 12 hours, and
// Codex doesn't log which it was. The request takes the default, cheaper
// 30-minute rate, and its session is marked incomplete, so its cost reads
// as a minimum. Models before GPT-5.6 have no write rate at all. The tokens
// count once: cached and written tokens are both inside `input_tokens`, as
// session-scanner reads them, so fresh input is what's left.
#[test]
fn codex_cache_write_marks_the_session_partial() {
    let tmp = std::env::temp_dir().join(format!("lens-write-{}", std::process::id()));
    let day = tmp.join("sessions").join("2026").join("11").join("25");
    std::fs::create_dir_all(&day).unwrap();
    let lines = [
        r#"{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{"id":"t-write","cwd":"/w/demo"}}"#,
        r#"{"timestamp":"2026-11-25T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.4"}}"#,
        r#"{"timestamp":"2026-11-25T09:01:00Z","type":"token_usage_record","payload":{"response_id":"r-w","usage":{"input_tokens":1000,"cached_input_tokens":200,"cache_write_input_tokens":500,"output_tokens":50,"total_tokens":1050}}}"#,
        r#"{"timestamp":"2026-11-25T09:02:00Z","type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#,
        r#"{"timestamp":"2026-11-25T09:03:00Z","type":"token_usage_record","payload":{"response_id":"r-w2","usage":{"input_tokens":1000,"cached_input_tokens":200,"cache_write_input_tokens":500,"output_tokens":50,"total_tokens":1050}}}"#,
    ];
    std::fs::write(day.join("rollout-write.jsonl"), lines.join("\n") + "\n").unwrap();
    let found = found_in("Codex", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(found.requests.len(), 2);
    assert!(found
        .requests
        .iter()
        .all(|r| r.tokens == [300, 200, 500, 50]));
    assert!(found.requests[0].cost.is_none());
    // GPT-6.2 Sol: 500 written tokens at $2.50/M, 1.25x its $2 input.
    let write = found.requests[1].cost.unwrap()[2];
    assert!((write - 0.125).abs() < 1e-9, "{write}");
    assert!(found.sessions.values().all(|m| m.partial));
}

// A fork or a spawned subagent starts by replaying its parent's history.
// In rollouts read from `token_count` events, those copies are the parent's
// requests and count once, there.
#[test]
fn codex_forks_and_subagents_skip_replayed_history() {
    let tmp = std::env::temp_dir().join(format!("lens-replay-{}", std::process::id()));
    let day = tmp.join("sessions").join("2026").join("11").join("25");
    std::fs::create_dir_all(&day).unwrap();
    let meta = |at: &str, id: &str, extra: &str| {
        format!(
            r#"{{"timestamp":"2026-11-25T{at}Z","type":"session_meta","payload":{{"id":"{id}","cwd":"/w/demo"{extra}}}}}"#
        ) + "\n"
    };
    let context = |at: &str| {
        format!(
            r#"{{"timestamp":"2026-11-25T{at}Z","type":"turn_context","payload":{{"model":"gpt-5.4"}}}}"#
        ) + "\n"
    };
    // Each event's own usage, and the running total it brings.
    let count = |at: &str, total: u64, own: u64| {
        let usage = |n: u64| {
            format!(
                r#"{{"input_tokens":{n},"cached_input_tokens":0,"output_tokens":1,"total_tokens":{}}}"#,
                n + 1
            )
        };
        format!(
            r#"{{"timestamp":"2026-11-25T{at}Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{},"last_token_usage":{}}}}}}}"#,
            usage(total),
            usage(own)
        ) + "\n"
    };
    let parent = [
        meta("09:00:00", "p-1", ""),
        context("09:00:01"),
        count("09:00:10", 100, 100),
        count("09:00:20", 300, 200),
        count("09:00:40", 600, 300),
    ]
    .concat();
    // Forked at 09:00:30: replays the first two, then one of its own.
    let fork = [
        meta("09:00:30", "f-1", r#","forked_from_id":"p-1""#),
        context("09:00:30"),
        count("09:00:30", 100, 100),
        count("09:00:30", 300, 200),
        count("09:02:00", 350, 50),
    ]
    .concat();
    // Spawned, with the copy rewritten: a burst at the fork, then its own.
    let spawned = [
        meta(
            "09:01:00",
            "s-1",
            r#","source":{"subagent":{"thread_spawn":{"parent_thread_id":"p-1"}}}"#,
        ),
        context("09:01:00"),
        count("09:01:00", 90, 90),
        count("09:01:01", 280, 190),
        count("09:01:30", 350, 70),
    ]
    .concat();
    std::fs::write(day.join("rollout-p.jsonl"), parent).unwrap();
    std::fs::write(day.join("rollout-f.jsonl"), fork).unwrap();
    std::fs::write(day.join("rollout-s.jsonl"), spawned).unwrap();
    let found = found_in("Codex", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let mut own: Vec<_> = found
        .requests
        .iter()
        .map(|r| (r.session.as_str(), r.tokens[0]))
        .collect();
    own.sort();
    assert_eq!(
        own,
        [
            ("f-1", 50),
            ("p-1", 70),
            ("p-1", 100),
            ("p-1", 200),
            ("p-1", 300)
        ]
    );
    // The burst has no original here; the fork's copies do.
    assert_eq!(found.left_out.len(), 2);
}

/// The logs of a reviewer Codex starts beside a thread: the thread, a first
/// reviewer with one request, and a second one whose log opens with the
/// first's event, under the header's own time. `boundary` is the ordinal
/// where the second's own history starts, `later` what it logs after.
fn reviewers(name: &str, boundary: u64, first: bool, later: &[(&str, u64)]) -> Vec<(String, u64)> {
    let id = |n: u32| {
        let four = n.to_string().repeat(4);
        format!("{four}{four}-{four}-{four}-{four}-{four}{four}{four}")
    };
    let line = |at: &str, kind: &str, payload: String| {
        format!(r#"{{"timestamp":"2026-11-25T00:{at}Z","type":"{kind}","payload":{payload}}}"#)
            + "\n"
    };
    let usage = |n: u64| {
        let (cached, output) = (n / 4, n / 100);
        format!(
            r#"{{"input_tokens":{n},"cached_input_tokens":{cached},"cache_write_input_tokens":0,"output_tokens":{output},"reasoning_output_tokens":0,"total_tokens":{}}}"#,
            n + output
        )
    };
    let event = |at: &str, total: u64, own: u64| {
        let (total, own) = (usage(total), usage(own));
        line(
            at,
            "event_msg",
            format!(
                r#"{{"type":"token_count","info":{{"total_token_usage":{total},"last_token_usage":{own},"model_context_window":258400}},"rate_limits":null}}"#
            ),
        )
    };
    let record = |at: &str, thread: u32, response: &str, n: u64| {
        let (thread, usage) = (id(thread), usage(n));
        line(
            at,
            "token_usage_record",
            format!(
                r#"{{"thread_id":"{thread}","response_id":"{response}","usage":{usage},"thread_token_usage":{usage}}}"#
            ),
        )
    };
    let reviewer = |at: &str, began: &str, n: u32, more: &str| {
        let (me, parent) = (id(n), id(1));
        line(
            at,
            "session_meta",
            format!(
                r#"{{"id":"{me}","timestamp":"2026-11-25T00:{began}Z","cwd":"/stand-in","parent_thread_id":"{parent}","source":{{"subagent":{{"other":"guardian"}}}},"thread_source":"guardian_review","history_mode":"paginated","cli_version":"0.158.0"{more}}}"#
            ),
        )
    };
    let context =
        |at: &str, model: &str| line(at, "turn_context", format!(r#"{{"model":"{model}"}}"#));
    let main = [
        line(
            "00:00.000",
            "session_meta",
            format!(r#"{{"id":"{}","cwd":"/stand-in","source":"cli"}}"#, id(1)),
        ),
        context("00:01.000", "gpt-5.5"),
        record("00:05.000", 1, "resp-parent-1", 1000),
        event("00:05.000", 1000, 1000),
    ];
    let sibling = [
        reviewer("01:00.000", "01:00.000", 2, ""),
        context("01:01.000", "codex-auto-review"),
        record("01:05.000", 2, "resp-sibling-1", 2000),
        event("01:05.000", 2000, 2000),
        line(
            "01:06.000",
            "event_msg",
            r#"{"type":"task_complete"}"#.into(),
        ),
    ];
    let at = "02:00.500";
    let settings = || {
        line(
            at,
            "event_msg",
            r#"{"type":"thread_settings_applied"}"#.into(),
        )
    };
    let mut copy = vec![
        reviewer(
            at,
            "02:00.000",
            3,
            &format!(r#","subagent_history_start_ordinal":{boundary}"#),
        ),
        line(
            at,
            "compacted",
            r#"{"message":"","replacement_history":[]}"#.into(),
        ),
        line(at, "world_state", r#"{"state":{}}"#.into()),
        context(at, "codex-auto-review"),
        event(at, 2000, 2000),
        settings(),
        line(
            at,
            "response_item",
            r#"{"type":"message","role":"developer"}"#.into(),
        ),
        settings(),
        line(at, "event_msg", r#"{"type":"task_started"}"#.into()),
    ];
    let mut total = 2000;
    for &(at, own) in later {
        total += own;
        copy.push(event(at, total, own));
    }
    let mut logs = vec![(1, main.concat()), (3, copy.concat())];
    if first {
        logs.push((2, sibling.concat()));
    }
    let logs: Vec<(String, Vec<u8>)> = logs
        .into_iter()
        .map(|(n, text)| {
            let file = format!(
                "sessions/2026/11/25/rollout-2026-11-25T00-0{}-00-{}.jsonl",
                n - 1,
                id(n)
            );
            (file, text.into_bytes())
        })
        .collect();
    let logs: Vec<(&str, Vec<u8>)> = logs.iter().map(|(n, t)| (n.as_str(), t.clone())).collect();
    let found = codex_files(name, &logs);
    assert_eq!(found.left_out, []);
    let mut counted: Vec<(String, u64)> = found
        .requests
        .iter()
        .map(|r| {
            let input: u32 = r.tokens[..3].iter().sum();
            (r.model.to_string(), u64::from(input))
        })
        .collect();
    counted.sort();
    counted
}

/// `reviewers`' requests, as model and input.
fn reviewed(model: &str, input: u64) -> (String, u64) {
    (model.to_string(), input)
}

// Seen on real logs: a reviewer's log opened with the one request of
// the reviewer before it, not of the thread both belong to, so neither the
// parent's events nor a burst gave it away and it counted twice.
#[test]
fn codex_request_copied_from_a_sibling_subagent_counts_once() {
    assert_eq!(
        reviewers("sibling", 5, true, &[]),
        [
            reviewed("codex-auto-review", 2000),
            reviewed("gpt-5.5", 1000)
        ]
    );
    // Its own requests after the copy still count.
    assert_eq!(
        reviewers("sibling-more", 5, true, &[("02:09.000", 3000)]),
        [
            reviewed("codex-auto-review", 2000),
            reviewed("codex-auto-review", 3000),
            reviewed("gpt-5.5", 1000)
        ]
    );
}

// Only a request that stands before the boundary, was written at the start
// and is already in a related log is a copy. Each of these lacks one of the
// three, so each is the subagent's own, however close to its start.
#[test]
fn codex_subagent_work_near_its_start_still_counts() {
    let both = [
        reviewed("codex-auto-review", 2000),
        reviewed("codex-auto-review", 2000),
        reviewed("gpt-5.5", 1000),
    ];
    // After the boundary: its own, though as large as the sibling's.
    assert_eq!(reviewers("near-after", 4, true, &[]), both);
    // The same right behind the copy, where the two would pass for a burst.
    let three = [
        reviewed("codex-auto-review", 2000),
        reviewed("codex-auto-review", 2100),
        reviewed("gpt-5.5", 1000),
    ];
    assert_eq!(
        reviewers("near-burst", 5, true, &[("02:00.900", 2100)]),
        three
    );
    // Before the boundary, with no original on this machine: the only sign
    // left of a request that was really made.
    assert_eq!(reviewers("near-alone", 5, false, &[]), both[1..]);
    // A log Codex rewrote names its whole length as the boundary: a request
    // logged later than its start is the subagent's own work.
    assert_eq!(
        reviewers("near-later", 10, true, &[("02:09.000", 2000)]),
        both
    );
}

/// A made-up Codex log. `header` goes in its first line, which is written at
/// `events[0]`'s time or `at`. Each event is when it was logged, the thread's
/// running total and the request's own input.
fn count_log(id: &str, at: &str, header: &str, events: &[(&str, u64, u64)]) -> (String, Vec<u8>) {
    let line = |at: &str, kind: &str, payload: &str| {
        format!(r#"{{"timestamp":"2026-11-25T{at}Z","type":"{kind}","payload":{payload}}}"#) + "\n"
    };
    let usage = |n: u64| {
        format!(
            r#"{{"input_tokens":{n},"output_tokens":1,"total_tokens":{}}}"#,
            n + 1
        )
    };
    let mut text = line(
        at,
        "session_meta",
        &format!(r#"{{"id":"{id}","cwd":"/w/demo"{header}}}"#),
    );
    for &(at, total, own) in events {
        text += &line(
            at,
            "event_msg",
            &format!(
                r#"{{"type":"token_count","info":{{"total_token_usage":{},"last_token_usage":{}}}}}"#,
                usage(total),
                usage(own)
            ),
        );
    }
    let file = format!("sessions/2026/11/25/rollout-{id}.jsonl");
    (file, text.into_bytes())
}

/// What Lens reads of `count_log`s: each request's input, and how many it
/// left out as unsure.
fn counted(name: &str, logs: &[(String, Vec<u8>)]) -> (Vec<u32>, usize) {
    let logs: Vec<(&str, Vec<u8>)> = logs.iter().map(|(n, t)| (n.as_str(), t.clone())).collect();
    let found = codex_files(name, &logs);
    (inputs(&found), found.left_out.len())
}

/// The thread the logs below belong to: 100 and 200 before 09:01, then 300.
fn main_log() -> (String, Vec<u8>) {
    count_log(
        "p",
        "09:00:00",
        r#","cli_version":"0.150.0""#,
        &[
            ("09:00:10", 100, 100),
            ("09:00:20", 300, 200),
            ("09:05:00", 600, 300),
        ],
    )
}

// Codex 0.135 and later write `forked_from_id` in the header of every subagent
// whose log starts with a copy, so without it the first requests are the subagent's
// own. Lens took them for copies when they were made within a second of the
// start or were as large as the parent's, and use went missing.
#[test]
fn codex_subagent_started_afresh_keeps_its_first_requests() {
    let fresh = r#","parent_thread_id":"p","source":{"subagent":{"other":"guardian"}},"cli_version":"0.150.0""#;
    let quick = [("09:01:01", 40, 40), ("09:01:02", 90, 50)];
    let log = count_log("s", "09:01:00", fresh, &quick);
    assert_eq!(
        counted("fresh-quick", &[main_log(), log]),
        (vec![40, 50, 100, 200, 300], 0)
    );
    let same = [("09:01:01", 100, 100), ("09:01:40", 150, 50)];
    let log = count_log("s", "09:01:00", fresh, &same);
    assert_eq!(
        counted("fresh-same", &[main_log(), log]),
        (vec![50, 100, 100, 200, 300], 0)
    );
    // Codex rewrote the log: it kept what came after the last compaction,
    // gave every line the header's time and named the whole length as the
    // start of the subagent's own history.
    let rewritten = format!(r#"{fresh},"subagent_history_start_ordinal":3"#);
    let stamped = [("09:01:00", 440, 40), ("09:01:00", 490, 50)];
    let log = count_log("s", "09:01:00", &rewritten, &stamped);
    assert_eq!(
        counted("fresh-rewritten", &[main_log(), log]),
        (vec![40, 50, 100, 200, 300], 0)
    );
}

// The header names the thread a copy is from, which need not be the parent.
// Lens compared with the parent, so a copy of one request counted twice.
#[test]
fn codex_copy_is_looked_for_where_the_header_says_it_is_from() {
    let first = r#","parent_thread_id":"p","source":{"subagent":{"other":"guardian"}},"cli_version":"0.150.0""#;
    let second = format!(r#"{first},"forked_from_id":"s""#);
    let logs = [
        main_log(),
        count_log("s", "09:01:00", first, &[("09:01:30", 40, 40)]),
        count_log(
            "t",
            "09:02:00",
            &second,
            &[("09:02:00", 40, 40), ("09:02:30", 90, 50)],
        ),
    ];
    assert_eq!(
        counted("from-sibling", &logs),
        (vec![40, 50, 100, 200, 300], 0)
    );
}

// In a rewritten fork the copy and the subagent's own requests have one
// time. The running total still tells them apart: a copy has the one its
// original has, and later requests go past it.
#[test]
fn codex_rewritten_fork_keeps_its_own_requests() {
    let fork = r#","parent_thread_id":"p","forked_from_id":"p","source":{"subagent":"review"},"cli_version":"0.150.0","subagent_history_start_ordinal":9"#;
    let at = "09:01:00";
    // Forked from the thread's last turn, then two of its own.
    let events = [(at, 300, 200), (at, 340, 40), (at, 390, 50)];
    let logs = [main_log(), count_log("f", at, fork, &events)];
    let all = (vec![40, 50, 100, 200, 300], 0);
    assert_eq!(counted("rewritten-fork", &logs), all);
    // The copy went with an earlier compaction.
    let logs = [main_log(), count_log("f", at, fork, &events[1..])];
    assert_eq!(counted("rewritten-own", &logs), all);
}

// A copy is one by its running totals too, however long after the header it
// was written. The size of a first request alone, later than the fork, isn't.
#[test]
fn codex_copy_written_late_is_still_a_copy() {
    let fork = r#","forked_from_id":"p","cli_version":"0.150.0""#;
    let events = [
        ("09:01:03", 100, 100),
        ("09:01:03", 300, 200),
        ("09:01:30", 309, 9),
    ];
    let logs = [main_log(), count_log("f", "09:01:00", fork, &events)];
    assert_eq!(counted("late", &logs), (vec![9, 100, 200, 300], 0));

    let source = r#","cli_version":"0.150.0""#;
    let source = count_log("p", "09:00:00", source, &[("09:02:00", 100, 100)]);
    let own = [("09:01:10", 100, 100), ("09:01:30", 109, 9)];
    let logs = [source, count_log("f", "09:01:00", fork, &own)];
    assert_eq!(counted("late-own", &logs), (vec![9, 100, 100], 0));
}

// From 0.154 on every request has a usage record, so what a fork logs ahead of
// its first isn't its own, whenever that was.
#[test]
fn codex_fork_that_logs_records_has_no_request_without_one() {
    let fork = |version: &str| {
        let header = format!(r#","forked_from_id":"gone","cli_version":"{version}""#);
        let copied = [("09:01:00", 100, 100), ("09:01:20", 300, 200)];
        let log = count_log("f", "09:01:00", &header, &copied);
        and_record(log, "09:09:00", "r", 50)
    };
    assert_eq!(counted("records", &[fork("0.170.0")]), (vec![50], 2));
    assert_eq!(
        counted("no-records", &[fork("0.150.0")]),
        (vec![50, 200], 1)
    );
}

// The log of the thread it was forked from is whole and has none of these,
// so they aren't copies, whatever their time.
#[test]
fn codex_whole_source_rules_a_copy_out() {
    let source = |extra: &str| {
        let events = [("09:02:00", 100, 100)];
        let header = format!(r#","cli_version":"0.150.0"{extra}"#);
        count_log("p", "09:00:00", &header, &events)
    };
    let fork = |version: &str| {
        let header = format!(r#","forked_from_id":"p","cli_version":"{version}""#);
        let events = [("09:01:01", 40, 40), ("09:01:01", 90, 50)];
        count_log("f", "09:01:00", &header, &events)
    };
    let logs = [source(""), fork("0.150.0")];
    assert_eq!(counted("whole", &logs), (vec![40, 50, 100], 0));
    // 0.136 names the thread in a subagent it started afresh, too.
    let logs = [source(""), fork("0.136.0")];
    assert_eq!(counted("whole-odd", &logs), (vec![40, 50, 100], 0));
    // One that goes on from another log, one that was cut, and a Codex Lens
    // doesn't know.
    let based = r#","history_base":{"rollout_id":"q","end_ordinal_exclusive":3}"#;
    let logs = [source(based), fork("0.150.0")];
    assert_eq!(counted("whole-based", &logs), (vec![100], 2));
    let (file, text) = source("");
    let text = String::from_utf8(text).unwrap();
    let (header, rest) = text.split_once('\n').unwrap();
    let cut = r#"{"timestamp":"2026-11-25T09:00:00Z","type":"compacted","payload":{}}"#;
    let cut = format!("{header}\n{cut}\n{rest}").into_bytes();
    let logs = [(file, cut), fork("0.150.0")];
    assert_eq!(counted("whole-cut", &logs), (vec![100], 2));
    let logs = [source(""), fork("0.0.0")];
    assert_eq!(counted("whole-unknown", &logs), (vec![100], 2));
}

// Codex rewrote the source's log and cut its first request, which only the
// copy still shows. The second gives the copy away, and the first went
// missing with it, unsaid.
#[test]
fn codex_copy_that_outlived_its_original_is_named() {
    let version = r#","cli_version":"0.150.0""#;
    let source = count_log("p", "09:00:00", version, &[("09:00:20", 300, 200)]);
    let fork = format!(r#","forked_from_id":"p"{version}"#);
    let at = "09:01:00";
    let events = [(at, 100, 100), (at, 300, 200), ("09:01:30", 309, 9)];
    let logs = [source, count_log("f", at, &fork, &events)];
    assert_eq!(counted("outlived", &logs), (vec![9, 200], 1));
}

// With the thread it was forked from gone, nothing tells the copy from the
// subagent's own requests. Lens doesn't choose silently: it leaves them out
// and says how many, one request once however many logs have it.
#[test]
fn codex_requests_that_may_be_copies_are_left_out_and_counted() {
    let fork = r#","forked_from_id":"gone","cli_version":"0.150.0""#;
    let events = [
        ("09:01:00", 100, 100),
        ("09:01:00", 300, 200),
        ("09:01:30", 309, 9),
    ];
    let burst = count_log("b", "09:01:00", fork, &events);
    assert_eq!(counted("unsure", &[burst.clone()]), (vec![9], 2));
    let again = [
        ("09:03:00", 100, 100),
        ("09:03:00", 300, 200),
        ("09:03:30", 307, 7),
    ];
    let again = count_log("c", "09:03:00", fork, &again);
    assert_eq!(
        counted("unsure-twice", &[burst.clone(), again]),
        (vec![7, 9], 2)
    );
    // One is as unsure as two.
    let one = count_log("b", "09:01:00", fork, &events[1..]);
    assert_eq!(counted("unsure-one", &[one]), (vec![9], 1));
    // Another log has them, so they are copies after all.
    assert_eq!(
        counted("unsure-held", &[main_log(), burst.clone()]),
        (vec![9, 100, 200, 300], 0)
    );
    // The same size with another total is another one, as is a later first
    // request that is as large as the thread's.
    let other = count_log("o", "09:00:00", "", &[("09:00:30", 200, 200)]);
    assert_eq!(
        counted("unsure-size", &[burst.clone(), other]),
        (vec![9, 200], 2)
    );
    let later = count_log("o", "10:00:00", "", &[("10:00:00", 100, 100)]);
    assert_eq!(
        counted("unsure-later", &[burst.clone(), later]),
        (vec![9, 100], 2)
    );
    let fresh = r#","parent_thread_id":"gone","cli_version":"0.150.0""#;
    let twin = count_log("s", "09:04:00", fresh, &[("09:04:09", 100, 100)]);
    assert_eq!(counted("unsure-twin", &[burst, twin]), (vec![9, 100], 2));

    // Codex before 0.136 could copy a subagent's history and not say so.
    let spawned = |version: &str| {
        let header = format!(
            r#","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":"gone"}}}}}},"cli_version":"{version}""#
        );
        count_log("s", "09:01:00", &header, &events)
    };
    for old in ["0.130.0", "0.135.0-alpha.3", "0.0.0", "dev"] {
        assert_eq!(
            counted("unsure-old", &[spawned(old)]),
            (vec![9], 2),
            "{old}"
        );
    }
    for new in ["0.136.0", "0.150.0-alpha.2", "1.0.0"] {
        let all = (vec![9, 100, 200], 0);
        assert_eq!(counted("unsure-new", &[spawned(new)]), all, "{new}");
    }
}

// A fork or a thread taken back to an earlier turn can name where the older
// history is kept instead of copying it, and is given its running total. An
// answer that never came logs that total again, with the last request's size.
#[test]
fn codex_total_logged_again_in_a_new_file_is_no_request() {
    let based = r#","forked_from_id":"p","cli_version":"0.150.0","history_base":{"rollout_id":"p","end_ordinal_exclusive":9}"#;
    let events = [
        ("09:01:00", 300, 200),
        ("09:01:01", 340, 40),
        ("09:01:02", 390, 50),
    ];
    let logs = [main_log(), count_log("f", "09:01:00", based, &events)];
    let all = (vec![40, 50, 100, 200, 300], 0);
    assert_eq!(counted("based", &logs), all);
    // Nothing is copied there, so with the older log gone none is unsure.
    assert_eq!(counted("based-alone", &logs[1..]), (vec![40, 50, 200], 0));

    const AFTER: &str = "22222222-2222-4222-8222-222222222222";
    let (_, text) = count_log("p", "09:01:00", r#","cli_version":"0.150.0""#, &events);
    let after = (format!("sessions/2026/11/25/rollout-p_{AFTER}.jsonl"), text);
    assert_eq!(counted("reverted", &[main_log(), after]), all);
}

// The total covers every Codex request with a price, so each screen that
// gives it says what it lacks, and says nothing where nothing is missing.
#[test]
fn requests_without_a_price_or_an_original_are_named() {
    let history = |past: Data| {
        let rt = Runtime {
            history: crate::Past::Ready(past),
            ..Runtime::default()
        };
        content(&Page::new(View::History), &load(), false, 80, &rt)
    };
    let mut data = load();
    for s in &mut data.sessions {
        s.requests.retain(|r| r.priced());
    }
    let whole = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(!whole.0.contains('≥'), "{}", whole.0);
    let rows = texts(&data, View::Home);
    assert!(!rows
        .iter()
        .any(|t| t.contains("unpriced") || t.contains("copies?")));
    assert_eq!(
        export(&data)["left_out_requests"],
        serde_json::json!({"Claude": {}, "Codex": {}})
    );
    assert!(history(data).0.ends_with("newest first"));

    let mut data = load();
    for s in &mut data.sessions {
        s.requests.retain(|r| r.priced());
    }
    let codex = data.sessions.iter_mut();
    let mut codex = codex.filter(|s| s.agent == "Codex" && !s.requests.is_empty());
    let codex = codex.next();
    let codex = codex.unwrap();
    let mut free = codex.requests[0].clone();
    free.exact = None;
    codex.requests.extend([free.clone(), free]);
    codex.incomplete = false;
    let started = crate::data::day_label(codex.day);
    data.folders[1].left_out = vec![(data.today - 1, 30), (data.today, 10)];
    let home = content(
        &Page::new(View::Home),
        &data,
        false,
        80,
        &Runtime::default(),
    );
    assert!(home.0.contains(" · ≥$"), "{}", home.0);
    let mut home_notes = texts(&data, View::Home);
    home_notes.retain(|t| t.contains("unpriced") || t.contains("copies?"));
    assert_eq!(
        home_notes,
        [
            "Codex: 2 requests unpriced",
            "Codex: 40 not counted, copies?"
        ]
    );
    assert_eq!(
        export(&data)["left_out_requests"],
        serde_json::json!({
            "Claude": {},
            "Codex": {"2026-11-24": 30, "2026-11-25": 10},
        })
    );
    let (title, _, rows) = history(data);
    assert!(title.ends_with("newest first; 40 requests not counted, may be copies"));
    let floor = |r: &&crate::Row| r.text.starts_with(&started) && r.text.ends_with(" ≥");
    assert!(rows.iter().any(|r| floor(&r)), "{started}");
}

// Session-scanner's pricing rules, so the two tools agree on the same logs:
// an unsplit cache write is a 5-minute write (logs from before 1-hour
// caching), fast mode multiplies the price where a multiplier is known,
// and Sonnet 4.5 prompts over 200K pay the long-context rates.
#[test]
fn claude_fast_mode_and_unsplit_writes_are_priced() {
    let tmp = std::env::temp_dir().join(format!("lens-tier-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |minute: u32, model: &str, usage: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"s-tier","timestamp":"2026-11-25T11:{minute:02}:00Z","requestId":"rq-{minute}","message":{{"id":"m-{minute}","model":"{model}","usage":{usage},"content":[]}}}}"#
        ) + "\n"
    };
    let lines = [
        // 1M unsplit write on Opus 4.5: $6.25 at the 5-minute rate.
        line(0, "claude-opus-4-5-20251101", r#"{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":1000000}"#),
        // Opus 4.6 in fast mode: 1M input at $5 x 6 = $30.
        line(1, "claude-opus-4-6", r#"{"input_tokens":1000000,"output_tokens":0,"speed":"fast"}"#),
        // Opus 4.8 in fast mode: x2.
        line(2, "claude-opus-4-8", r#"{"input_tokens":1000000,"output_tokens":0,"speed":"fast"}"#),
        // Fast mode with no published rate stays unpriced.
        line(3, "claude-sonnet-5-5", r#"{"input_tokens":10,"output_tokens":1,"speed":"fast"}"#),
        // A split that doesn't add up stays unpriced.
        line(4, "claude-opus-5-5", r#"{"input_tokens":1,"output_tokens":1,"cache_creation_input_tokens":8,"cache_creation":{"ephemeral_5m_input_tokens":3,"ephemeral_1h_input_tokens":0}}"#),
        // Sonnet 4.5, 250K prompt: the whole request at $6/M = $1.50.
        line(5, "claude-sonnet-4-5-20250929", r#"{"input_tokens":250000,"output_tokens":0}"#),
        // Opus 5.5 in fast mode: 1M input at the published $8 = $8, and
        // 1M 1-hour write at 2 x $8 x 2 = $16.
        line(6, "claude-opus-5-5", r#"{"input_tokens":1000000,"output_tokens":0,"cache_creation_input_tokens":1000000,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":1000000},"speed":"fast"}"#),
        // Microsoft Foundry's fast models, named instead of marked: 1M
        // input at the published $8 = $8, marked fast as well or not.
        line(7, "claude-opus-5-5-fast", r#"{"input_tokens":1000000,"output_tokens":0}"#),
        line(8, "claude-opus-5-5-fast", r#"{"input_tokens":1000000,"output_tokens":0,"speed":"fast"}"#),
        // A fast name with no published price is not the standard $4.
        line(9, "claude-opus-5-6-fast", r#"{"input_tokens":1000000,"output_tokens":0}"#),
        // US-only inference costs 1.1x: $4 x 1.1 = $4.40, and $8.80 fast.
        line(10, "claude-opus-5-6", r#"{"input_tokens":1000000,"output_tokens":0,"inference_geo":"us"}"#),
        line(11, "claude-opus-5-6", r#"{"input_tokens":1000000,"output_tokens":0,"inference_geo":"us","speed":"fast"}"#),
        line(12, "claude-opus-5-6", r#"{"input_tokens":1000000,"output_tokens":0,"inference_geo":"global"}"#),
    ]
    .concat();
    std::fs::write(project.join("s-tier.jsonl"), lines).unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let dollars: Vec<_> = found
        .requests
        .iter()
        .map(|r| {
            r.cost
                .map(|c| (c.iter().sum::<f64>() / 100.0 * 1e6).round() / 1e6)
        })
        .collect();
    assert_eq!(
        dollars,
        [
            Some(6.25),
            Some(30.0),
            Some(10.0),
            None,
            None,
            Some(1.5),
            Some(24.0),
            Some(8.0),
            Some(8.0),
            None,
            Some(4.4),
            Some(8.8),
            Some(4.0)
        ]
    );
    assert_eq!(found.requests[0].tokens, [0, 0, 1_000_000, 0]);
}

// A request pays the price in force when it was made, not today's. Both
// agents: Sonnet 5.5's cache reads halved on October 7, 2026, and GPT-5.6
// Sol's promotion ended with November 30, Pacific time (08:00 UTC).
#[test]
fn requests_pay_the_price_of_their_own_day() {
    let tmp = std::env::temp_dir().join(format!("lens-dated-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let line = |day: &str| {
        format!(
            r#"{{"type":"assistant","sessionId":"s-dated","timestamp":"{day}T12:00:00Z","requestId":"rq-{day}","message":{{"id":"m-{day}","model":"claude-sonnet-5-5","usage":{{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":1000000}},"content":[]}}}}"#
        ) + "\n"
    };
    std::fs::write(
        project.join("s-dated.jsonl"),
        line("2026-10-06") + &line("2026-10-07"),
    )
    .unwrap();
    let claude = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let record = |at: &str| {
        format!(
            r#"{{"timestamp":"{at}:00Z","type":"token_usage_record","payload":{{"response_id":"r-{at}","usage":{{"input_tokens":100000,"output_tokens":0,"total_tokens":100000}}}}}}"#
        )
    };
    let codex = codex_rollout(
        "dated",
        &[
            CODEX_META,
            r#"{"timestamp":"2026-11-25T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.6-sol"}}"#,
            &record("2026-12-01T07:59"),
            &record("2026-12-01T08:00"),
        ],
    );
    // Cents: 1M cache reads at $0.20 then $0.10; 100K input at $4 then $5.
    for (found, expected) in [(claude, [20.0, 10.0]), (codex, [40.0, 50.0])] {
        let cents: Vec<f64> = found
            .requests
            .iter()
            .map(|r| r.cost.unwrap().iter().sum())
            .collect();
        assert_eq!(cents.len(), 2);
        assert!(
            cents
                .iter()
                .zip(expected)
                .all(|(c, e)| (c - e).abs() < 1e-9),
            "{cents:?} not {expected:?}"
        );
    }
}

// Codex's priority tier costs the model's fast multiple and flex half,
// from the latest `thread_settings_applied`. A tier with no known
// multiplier for the model stays unpriced rather than read as standard.
#[test]
fn codex_service_tier_multiplies_the_price() {
    let tmp = std::env::temp_dir().join(format!("lens-ctier-{}", std::process::id()));
    let day = tmp.join("sessions").join("2026").join("11").join("25");
    std::fs::create_dir_all(&day).unwrap();
    let record = |minute: u32| {
        format!(
            r#"{{"timestamp":"2026-11-25T09:{minute:02}:00Z","type":"token_usage_record","payload":{{"response_id":"r-{minute}","usage":{{"input_tokens":100000,"output_tokens":0,"total_tokens":100000}}}}}}"#
        )
    };
    let tier = |minute: u32, t: &str| {
        format!(
            r#"{{"timestamp":"2026-11-25T09:{minute:02}:00Z","type":"event_msg","payload":{{"type":"thread_settings_applied","thread_settings":{{"service_tier":{t}}}}}}}"#
        )
    };
    let model = |m: &str| {
        format!(
            r#"{{"timestamp":"2026-11-25T09:00:01Z","type":"turn_context","payload":{{"model":"{m}"}}}}"#
        )
    };
    let lines = [
        r#"{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{"id":"t-tier","cwd":"/w/demo"}}"#.to_string(),
        model("gpt-5.5"),
        record(1),
        tier(2, r#""priority""#),
        record(3),
        tier(4, r#""flex""#),
        record(5),
        tier(6, r#""ultrafast""#),
        record(7),
        tier(8, "null"),
        record(9),
    ];
    std::fs::write(day.join("rollout-tier.jsonl"), lines.join("\n") + "\n").unwrap();
    let found = found_in("Codex", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let dollars: Vec<_> = found
        .requests
        .iter()
        .map(|r| {
            r.cost
                .map(|c| (c.iter().sum::<f64>() / 100.0 * 1e6).round() / 1e6)
        })
        .collect();
    // 100K at gpt-5.5's $5/M: standard, x2.5, x0.5, no ultrafast rate, standard.
    assert_eq!(
        dollars,
        [Some(0.5), Some(1.25), Some(0.25), None, Some(0.5)]
    );
}

// Workflow agents write under `<session>/subagents/workflows/<run>/`.
// They count toward their session, and a request copied into both files
// counts once.
#[test]
fn workflow_agent_transcripts_count_once() {
    let tmp = std::env::temp_dir().join(format!("lens-workflow-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    let run = project
        .join("s-wf")
        .join("subagents")
        .join("workflows")
        .join("wf_1");
    std::fs::create_dir_all(&run).unwrap();
    let line = |minute: u32| {
        format!(
            r#"{{"type":"assistant","sessionId":"s-wf","timestamp":"2026-11-25T11:{minute:02}:00Z","requestId":"rq-{minute}","message":{{"id":"m-{minute}","model":"claude-opus-4-5-20251101","usage":{{"input_tokens":10,"output_tokens":1}},"content":[]}}}}"#
        ) + "\n"
    };
    std::fs::write(project.join("s-wf.jsonl"), line(0)).unwrap();
    std::fs::write(
        run.join("agent-a.jsonl"),
        [line(0), line(1), line(2)].concat(),
    )
    .unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(found.requests.len(), 3);
}

// A link loop under the log folders must not hang the walk: links to
// folders are not followed.
#[cfg(unix)]
#[test]
fn folder_links_are_not_followed() {
    let tmp = std::env::temp_dir().join(format!("lens-links-{}", std::process::id()));
    let sub = tmp.join("projects").join("p").join("s-l").join("subagents");
    std::fs::create_dir_all(&sub).unwrap();
    std::os::unix::fs::symlink(".", sub.join("a")).unwrap();
    std::os::unix::fs::symlink(".", sub.join("b")).unwrap();
    let codex = tmp.join("codex").join("sessions").join("2026");
    std::fs::create_dir_all(&codex).unwrap();
    std::os::unix::fs::symlink("..", codex.join("up")).unwrap();
    std::os::unix::fs::symlink("..", codex.join("up2")).unwrap();
    assert!(crate::local::subdirs(&sub).is_empty());
    assert!(crate::local::subdirs(&codex).is_empty());
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(found.requests.is_empty());
}

// Absurd counts and dates in a damaged log neither panic (debug builds
// check overflow) nor show trillions of dollars or a year-11 million day.
#[test]
fn absurd_numbers_and_dates_are_clamped_or_dropped() {
    let tmp = std::env::temp_dir().join(format!("lens-absurd-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let max = u64::MAX;
    let lines = [
        format!(
            r#"{{"type":"assistant","sessionId":"s-x","timestamp":"2026-11-25T11:00:00Z","requestId":"rq-1","message":{{"id":"m-1","model":"claude-opus-4-5-20251101","usage":{{"input_tokens":{max},"output_tokens":{max},"cache_read_input_tokens":{max},"cache_creation_input_tokens":{max}}},"content":[]}}}}"#
        ),
        r#"{"type":"assistant","sessionId":"s-x","timestamp":"1900-01-01T10:00:00Z","requestId":"rq-2","message":{"id":"m-2","model":"claude-opus-4-5-20251101","usage":{"input_tokens":1,"output_tokens":1},"content":[]}}"#.to_string(),
    ]
    .join("\n");
    std::fs::write(project.join("s-x.jsonl"), lines + "\n").unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(found.requests.iter().all(|r| r.ts >= 0));
    let cost: f64 = found.requests[0].cost.unwrap().iter().sum();
    assert!(cost.is_finite() && cost < 1e12, "{cost}");
}

// VETTD_LENS_TIMING's report: per agent, files found, megabytes read and
// the slowest files by size and time. It names no file, folder or session,
// since it is meant to be pasted to someone helping.
#[test]
fn timing_report_counts_files_and_names_none() {
    let history = History {
        cutoff: None,
        since: 0,
    };
    let mut found = Found {
        timing: Some(Timing::new("")),
        ..Found::default()
    };
    found.timing.as_mut().unwrap().begin("Claude");
    claude::read(&data_dir().join("claude"), history, &mut found);
    let report = found.timing.as_mut().unwrap().end();
    let files = found.files.1;
    assert!(files > 1, "{files}");
    assert!(
        report[0].starts_with(&format!("timing: Claude: found {files} files in ")),
        "{report:?}"
    );
    assert!(report[0].contains(" MB, in ") && report[0].contains("joined them in"));
    assert!(report[1].starts_with("timing: Claude: slowest files: "));
    assert_eq!(report[1].matches(" MB in ").count(), files.min(5));
    let text = report.join("\n");
    for name in [
        "tester", "secret", "project", "s-aaa", "s-bbb", ".jsonl", "/", "\\",
    ] {
        assert!(!text.contains(name), "{name} in {text}");
    }
}

// Without the variable there is no report: the dashboard's stderr carries
// only what it did before.
#[test]
fn timing_is_off_unless_asked() {
    assert!(std::env::var_os(TIMING_VAR).is_none());
    assert!(Timing::wanted().is_none());
}

// A file saved by a Windows editor can start with a byte order mark. JSON
// doesn't allow one, so without stripping it the first line was dropped
// with no partial mark.
#[test]
fn byte_order_mark_keeps_the_first_line() {
    assert_eq!(
        parse_line(b"\xEF\xBB\xBF{\"a\":1}"),
        Some(Some(serde_json::json!({"a": 1})))
    );
    assert_eq!(parse_line(b"\xEF\xBB\xBF"), None);
}

// A screenshot in a tool result is base64 text hundreds of KB long but
// costs about as many tokens as a page. Counting its characters handed
// nearly all of a request's token growth to that tool's bucket.
#[test]
fn base64_data_is_not_counted_as_text() {
    let image = serde_json::json!({
        "type": "image",
        "source": {"type": "base64", "media_type": "image/png", "data": "A".repeat(400_000)}
    });
    // Only the media type is left: `type` keys never count.
    assert_eq!(text_chars(&image), "image/png".len() as u64);
    // A plain field named `data` still counts.
    let text = serde_json::json!({"type": "text", "data": "hello"});
    assert_eq!(text_chars(&text), 5);
}

/// A Codex rollout under `sessions/2026/11/25` in a fresh temp dir, read
/// alone. Lines are hand-written fixtures, one per element.
fn codex_rollout(name: &str, lines: &[&str]) -> Found {
    let tmp = std::env::temp_dir().join(format!("lens-{name}-{}", std::process::id()));
    let day = tmp.join("sessions").join("2026").join("11").join("25");
    std::fs::create_dir_all(&day).unwrap();
    std::fs::write(
        day.join(format!("rollout-{name}.jsonl")),
        lines.join("\n") + "\n",
    )
    .unwrap();
    let found = found_in("Codex", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    found
}

const CODEX_META: &str = r#"{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{"id":"t-1","cwd":"/w/demo"}}"#;
const CODEX_MODEL: &str =
    r#"{"timestamp":"2026-11-25T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.4"}}"#;

// Cached tokens are part of input. Read from `token_count` events, more
// cached than input tokens is capped at input; a usage record that says so
// can't be split honestly, so its session reads as partial.
#[test]
fn codex_cached_tokens_past_input_are_capped_or_marked() {
    let counted = codex_rollout(
        "cap",
        &[
            CODEX_META,
            CODEX_MODEL,
            r#"{"timestamp":"2026-11-25T09:01:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":250,"output_tokens":5,"total_tokens":105},"last_token_usage":{"input_tokens":100,"cached_input_tokens":250,"output_tokens":5,"total_tokens":105}}}}"#,
        ],
    );
    let tokens: Vec<_> = counted.requests.iter().map(|r| r.tokens).collect();
    assert_eq!(tokens, [[0, 100, 0, 5]]);
    let recorded = codex_rollout(
        "over",
        &[
            CODEX_META,
            CODEX_MODEL,
            r#"{"timestamp":"2026-11-25T09:01:00Z","type":"token_usage_record","payload":{"response_id":"r-over","usage":{"input_tokens":100,"cached_input_tokens":250,"output_tokens":5,"total_tokens":105}}}"#,
        ],
    );
    assert_eq!(recorded.requests.len(), 1);
    assert!(recorded.sessions.values().all(|m| m.partial));
}

// A subagent or fork whose parent's log isn't on disk is a session of its
// own: its requests aren't dropped or filed under a session Lens can't show.
#[test]
fn codex_thread_whose_parent_is_gone_is_its_own_session() {
    let found = codex_rollout(
        "orphan",
        &[
            r#"{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{"id":"t-orphan","cwd":"/w/demo","parent_thread_id":"t-gone"}}"#,
            CODEX_MODEL,
            r#"{"timestamp":"2026-11-25T09:01:00Z","type":"token_usage_record","payload":{"response_id":"r-o","usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":2,"total_tokens":12}}}"#,
        ],
    );
    assert_eq!(found.requests.len(), 1);
    assert_eq!(found.requests[0].session, "t-orphan");
    assert!(found
        .sessions
        .contains_key(&("Codex", "t-orphan".to_string())));
    assert!(!found
        .sessions
        .contains_key(&("Codex", "t-gone".to_string())));
}

fn limits_line(minute: u32, primary: &str, secondary: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-11-25T09:{minute:02}:00Z","type":"event_msg","payload":{{"type":"token_count","info":null,"rate_limits":{{"primary":{primary},"secondary":{secondary}}}}}}}"#
    )
}

// A share outside 0 to 1000%, or a window length too large for any real
// window, isn't a reading: it is skipped and counted like an empty side,
// never shown as a percentage or used to find a window.
#[test]
fn codex_implausible_rate_limits_are_skipped_like_empty_sides() {
    // resets_at 1795615200 is 2026-11-25T14:00:00Z. 2^32 + 300 minutes
    // would wrap to 300, the 5-hour window, if cast without a check.
    let five = |pct: &str| {
        format!(r#"{{"used_percent":{pct},"window_minutes":300,"resets_at":1795615200}}"#)
    };
    let lines = [
        CODEX_META.to_string(),
        limits_line(1, &five("5000.0"), &five("-3.0")),
        limits_line(
            2,
            &five("12.0"),
            r#"{"used_percent":20.0,"window_minutes":4294967596,"resets_at":1795615200}"#,
        ),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let found = codex_rollout("odd", &lines);
    let kept: Vec<_> = found
        .readings
        .iter()
        .map(|r| (r.minutes, r.percent))
        .collect();
    assert_eq!(kept, [(0, 0.0), (0, 0.0), (300, 12.0), (0, 0.0)]);
    let mut notes = Vec::new();
    let windows = codex::windows(&found.readings, 0, &utc(), &mut notes);
    let five: Vec<u32> = windows
        .iter()
        .find(|w| w.name == "5-hour")
        .unwrap()
        .readings
        .iter()
        .map(|r| r.1)
        .collect();
    assert_eq!(five, [12]);
    assert!(windows
        .iter()
        .find(|w| w.name == "weekly")
        .unwrap()
        .readings
        .is_empty());
    assert!(
        notes.iter().any(|n| n.contains("skipped 3 empty")),
        "{notes:?}"
    );
}

// Lens shows the 5-hour and weekly windows. A reading for any other
// length is noted and kept off both rows.
#[test]
fn codex_other_window_lengths_are_noted_and_not_shown() {
    let hour = r#"{"used_percent":70.0,"window_minutes":60,"resets_at":1795600800}"#;
    let five = r#"{"used_percent":15.0,"window_minutes":300,"resets_at":1795615200}"#;
    let lines = [CODEX_META.to_string(), limits_line(1, five, hour)];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let found = codex_rollout("hour", &lines);
    let mut notes = Vec::new();
    let windows = codex::windows(&found.readings, 0, &utc(), &mut notes);
    assert_eq!(windows.len(), 2);
    let shown: Vec<u32> = windows
        .iter()
        .flat_map(|w| w.readings.iter().map(|r| r.1))
        .collect();
    assert_eq!(shown, [15]);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("skipped 1 rate_limits readings of another window length")),
        "{notes:?}"
    );
}

// Five weekly windows have ended in the relay file: only the last four are
// listed, oldest first, and a full four says nothing about how many weeks
// the relay has seen.
#[test]
fn relay_weekly_history_keeps_the_last_four_resets() {
    let file = relay_file(
        "four",
        &[
            (
                "2026-10-27T10:00:00Z",
                "seven_day",
                11.0,
                "2026-10-28T00:00:00Z",
            ),
            (
                "2026-11-03T10:00:00Z",
                "seven_day",
                22.0,
                "2026-11-04T00:00:00Z",
            ),
            (
                "2026-11-10T10:00:00Z",
                "seven_day",
                33.0,
                "2026-11-11T00:00:00Z",
            ),
            (
                "2026-11-17T10:00:00Z",
                "seven_day",
                44.0,
                "2026-11-18T00:00:00Z",
            ),
            (
                "2026-11-24T10:00:00Z",
                "seven_day",
                55.0,
                "2026-11-25T00:00:00Z",
            ),
        ],
    );
    let data = with_relay(&file);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    assert_eq!(data.weekly_ends.as_deref(), Some(&[22, 33, 44, 55][..]));
    let rows = crate::headroom(&data).2;
    assert!(
        rows.iter()
            .any(|r| r.text == "Claude weekly ended at 22%, 33%, 44%, 55%"),
        "{:?}",
        rows.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
}

// Files are read several at once, yet come back in the order they were
// listed, big ones (read on the calling thread) among small ones, and each
// is reported once.
#[test]
fn files_read_at_once_come_back_in_order() {
    let tmp = std::env::temp_dir().join(format!("lens-scan-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let paths: Vec<PathBuf> = (0..60).map(|i| tmp.join(format!("{i}"))).collect();
    for (i, path) in paths.iter().enumerate() {
        let size = if i % 25 == 7 { super::PARALLEL_FILE } else { 1 };
        std::fs::File::create(path).unwrap().set_len(size).unwrap();
    }
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let (tx, reported) = std::sync::mpsc::channel();
    let mut found = Found {
        progress: Some(Box::new(move |read, of| tx.send((read, of)).unwrap())),
        ..Found::default()
    };
    found.opening(paths.len());
    // Earlier files take longer, so later ones finish first.
    let mut read = Vec::new();
    let slower_first = |i| {
        std::thread::sleep(Duration::from_micros(((60 - i) * 50) as u64));
        i
    };
    scan_files(&paths, &mut found, slower_first, |i, _| read.push(i));
    let failed = std::panic::catch_unwind(|| {
        let breaks = |i| assert!(i != 30, "file 30 broke the reader");
        scan_files(&paths, &mut Found::default(), breaks, |_, _| {})
    });
    std::fs::remove_dir_all(&tmp).unwrap();
    assert_eq!(read, (0..60).collect::<Vec<_>>());
    let want: Vec<_> = (0..=60).map(|n| (n, 60)).collect();
    assert_eq!(reported.try_iter().collect::<Vec<_>>(), want);
    // A reader that panics ends the read with its own words.
    let cause = failed.unwrap_err();
    let said = cause.downcast_ref::<&str>().copied();
    assert_eq!(said, Some("file 30 broke the reader"));
}

// Files that repeat each other must not pile up: what the first ones held
// is joined while later ones are still to be read, not after the last.
#[test]
fn files_are_joined_while_others_are_read() {
    let paths = vec![Path::new("no such log"); 60];
    let (first, joined) = (Mutex::new(false), Condvar::new());
    let caller = std::thread::current().id();
    // Later files wait for the first to be joined. Only this thread joins,
    // so a file it reads itself can't wait: it takes its time instead, and
    // leaves files for the others.
    let scan = |i| {
        if std::thread::current().id() == caller {
            std::thread::sleep(Duration::from_millis(5));
        } else if i >= 30 {
            let done = first.lock().unwrap();
            let long = Duration::from_secs(20);
            let (done, _) = joined.wait_timeout_while(done, long, |d| !*d).unwrap();
            assert!(*done, "nothing was joined before file {i} was read");
        }
    };
    let mut count = 0;
    scan_files(&paths, &mut Found::default(), scan, |(), _| {
        *first.lock().unwrap() = true;
        joined.notify_all();
        count += 1;
    });
    assert_eq!(count, 60);
}

// Each Claude file is read on its own, then joined: a tool result takes the
// name its call has in an earlier file, unless its own file named it first.
#[test]
fn tool_results_find_calls_in_earlier_files() {
    let tmp = std::env::temp_dir().join(format!("lens-join-{}", std::process::id()));
    let project = tmp.join("projects").join("p");
    let agents = project.join("s-join").join("subagents");
    std::fs::create_dir_all(&agents).unwrap();
    let call = |minute: u32, id: &str, tool: &str, input: u32| {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-11-25T10:{minute:02}:00Z","requestId":"rq-{minute}","message":{{"id":"msg_{minute}","model":"claude-opus-5-5","usage":{{"input_tokens":{input},"output_tokens":0}},"content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{}}}}]}}}}"#
        ) + "\n"
    };
    let result = |id: &str| {
        format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"0123456789"}}]}}}}"#
        ) + "\n"
    };
    // The session's file is read first: t-1 is a Read there.
    std::fs::write(project.join("s-join.jsonl"), call(0, "t-1", "Read", 0)).unwrap();
    // This file gets a result for that Read, then calls Bash as t-1 itself.
    std::fs::write(
        agents.join("agent-a.jsonl"),
        result("t-1")
            + &call(1, "t-1", "Bash", 100)
            + &result("t-1")
            + &call(2, "t-2", "Edit", 300),
    )
    .unwrap();
    // The last t-1 before this file was the Bash; t-9 was never called.
    std::fs::write(
        agents.join("agent-b.jsonl"),
        result("t-1") + &call(3, "t-3", "Edit", 50) + &result("t-9") + &call(4, "t-4", "Edit", 90),
    )
    .unwrap();
    let found = found_in("Claude", &tmp);
    std::fs::remove_dir_all(&tmp).unwrap();
    let sources = |minute: i64| {
        let start = parse_ts("2026-11-25T10:00:00Z").unwrap();
        let request = found.requests.iter().find(|r| r.ts == start + minute * 60);
        let sources = request.unwrap().sources;
        BUCKETS
            .iter()
            .zip(sources)
            .filter(|(_, tokens)| *tokens > 0)
            .map(|(name, tokens)| (*name, tokens))
            .collect::<Vec<_>>()
    };
    assert_eq!(sources(1), [(BUCKETS[0], 100)], "Read, from the first file");
    assert_eq!(sources(2), [(BUCKETS[1], 200)], "Bash, from its own file");
    assert_eq!(sources(3), [(BUCKETS[1], 50)], "Bash, from the file before");
    assert_eq!(sources(4), [(BUCKETS[8], 40)], "no call: Other tools");
}

/// The invented logs `lines` read from one session file, with days in
/// `zone`: the week and History.
fn read_lines_in(name: &str, agent: &str, lines: &[String], now: &str, zone: &str) -> (Data, Data) {
    let tmp = std::env::temp_dir().join(format!("lens-{name}-{}", std::process::id()));
    let folder = match agent {
        "Claude" => tmp.join("projects").join("p"),
        _ => tmp.join("sessions"),
    };
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("s.jsonl"), lines.join("\n")).unwrap();
    let root = |a: &str| (a == agent).then(|| tmp.clone());
    let roots = Roots {
        claude: root("Claude"),
        codex: root("Codex"),
        relay: None,
    };
    let now = parse_ts(now).unwrap();
    let both = read_both(&roots, now, &Zone::named(zone), &mut Vec::new());
    std::fs::remove_dir_all(&tmp).unwrap();
    both
}

fn claude_request(ts: &str) -> String {
    format!(
        r#"{{"type":"assistant","sessionId":"s","timestamp":"{ts}","requestId":"rq-{ts}","message":{{"id":"msg_{ts}","model":"claude-opus-5-5","usage":{{"input_tokens":10,"output_tokens":1}},"content":[{{"type":"tool_use","id":"c-{ts}","name":"mcp__notes__find"}}]}}}}"#
    )
}

fn claude_refusal(ts: &str, limits: &str) -> String {
    format!(
        r#"{{"type":"assistant","sessionId":"s","timestamp":"{ts}","isApiErrorMessage":true,"requestId":"no-{ts}","quotaLimits":[{limits}],"message":{{"model":"<synthetic>"}}}}"#
    )
}

fn limit(name: &str, resets_at: i64) -> String {
    format!(r#"{{"rateLimitType":"{name}","status":"rejected","resetsAt":{resets_at}}}"#)
}

// Someone in Boston works on the evening of Nov 24, which is already Nov 25
// in UTC. The screen, the export and History all have to call it Nov 24.
#[test]
fn an_evening_counts_on_its_own_date() {
    let lines = [
        claude_request("2026-11-25T00:30:00Z"),
        claude_request("2026-11-25T01:30:00Z"),
        claude_request("2026-11-25T14:00:00Z"),
    ];
    let now = "2026-11-26T02:00:00Z";
    let boston = read_lines_in("evening", "Claude", &lines, now, "America/New_York");
    let (week, all) = &boston;
    assert_eq!(
        (week.today, week.period().as_str()),
        (nov(25), "Nov 19-25, 2026")
    );
    let days: Vec<(u32, usize)> = week.iter().map(|s| (s.day, s.requests.len())).collect();
    assert_eq!(days, [(nov(24), 2), (nov(25), 1)]);
    // An untitled session goes by the time on that clock when it started.
    assert_eq!((all[0].day, all[0].name), (nov(24), "19:30"));
    assert_eq!(week.now, 21 * 60, "9 PM");
    let json = export(week);
    assert_eq!(
        (&json["today"], &json["now"]),
        (&"2026-11-25".into(), &now.into())
    );
    assert!(!texts(week, View::Home).join(" ").contains("UTC"));
}

// Clocks went back in Boston on Nov 1, 2026: 11:30 PM is 03:30 UTC the day
// before the change and 04:30 UTC the day after it.
#[test]
fn a_clock_change_moves_no_evening_to_the_next_day() {
    let lines = [
        claude_request("2026-11-01T03:30:00Z"),
        claude_request("2026-11-02T04:30:00Z"),
    ];
    let now = "2026-11-03T12:00:00Z";
    let (week, _) = read_lines_in("dst", "Claude", &lines, now, "America/New_York");
    let days: Vec<String> = week.iter().map(|s| date(s.day)).collect();
    assert_eq!(days, ["2026-10-31", "2026-11-01"]);
}

// A weekly window that spans the change resets at the time the person's
// clock will show, and its pace still runs over real hours.
#[test]
fn a_window_across_a_clock_change_resets_at_the_clocks_time() {
    let at = |s: &str| parse_ts(s).unwrap();
    let reading = |ts: &str, percent| Reading {
        ts: at(ts),
        minutes: 10_080,
        percent,
        resets_at: at("2026-11-04T14:00:00Z"),
    };
    let readings = [
        reading("2026-10-28T14:00:00Z", 0.0),
        reading("2026-10-31T14:00:00Z", 30.0),
    ];
    let zone = Zone::named("America/New_York");
    let today = zone.day(at("2026-10-31T15:00:00Z"));
    let w = codex::windows(&readings, today * DAY, &zone, &mut Vec::new()).remove(1);
    let end = w.start.unwrap() + w.minutes as i32;
    assert_eq!(crate::clock(today as u32, end), "Nov 4 09:00");
    assert_eq!(crate::pace(&w), Some(70));
}

// The dashboard page cuts a session at a range's edge from `days`, so they
// have to say exactly what the week's own slices say.
#[test]
fn history_days_match_the_weeks_slices() {
    let check = |week: &Data, all: &Data| {
        let mut spread = 0;
        for s in &all.sessions {
            let total: u32 = s.active.iter().map(|a| a.requests).sum();
            assert_eq!(total as usize, s.requests.len());
            assert!(s.active.windows(2).all(|d| d[0].day < d[1].day));
            spread = spread.max(s.active.len());
        }
        let days = |v: &[Value], from: &str| -> std::collections::BTreeSet<String> {
            v.iter()
                .flat_map(|s| s["days"].as_array().unwrap().clone())
                .filter(|d| d["date"].as_str().unwrap() >= from)
                .map(|d| d.to_string())
                .collect()
        };
        let (week, all) = (sessions_json(&week.sessions), sessions_json(&all.sessions));
        assert_eq!(days(&all, "2026-11-19"), days(&week, ""));
        assert!(week.iter().all(|s| s["days"][0]["date"] == s["date"]));
        spread
    };
    for roots in [roots(), history_roots()] {
        let (week, all) = read_both(&roots, now(), &utc(), &mut Vec::new());
        check(&week, &all);
    }
    let lines: Vec<String> = (10..26)
        .map(|d| claude_request(&format!("2026-11-{d}T03:00:00Z")))
        .collect();
    let at = "2026-11-25T12:00:00Z";
    let (week, all) = read_lines_in("days", "Claude", &lines, at, "Asia/Tokyo");
    assert_eq!(check(&week, &all), 16, "a session left open for 16 days");
}

// Trying again while a limit holds is one stop, not several: 6 tries once
// read as "6 times a plan limit stopped you".
#[test]
fn a_claude_limit_stop_counts_once_however_often_it_was_tried() {
    let reset = parse_ts("2026-11-24T20:00:00Z").unwrap();
    let mut lines: Vec<String> = (0..6)
        .map(|m| {
            // The reset drifts by seconds, and another thread gets through.
            let five = limit("five_hour", reset + m % 2);
            claude_refusal(&format!("2026-11-24T17:0{m}:00Z"), &five)
        })
        .collect();
    lines.push(claude_request("2026-11-24T17:02:30Z"));
    let hits = |lines: &[String]| {
        let (week, _) = read_lines_in("stops", "Claude", lines, "2026-11-25T12:00:00Z", "UTC");
        week.limit_hits
    };
    assert_eq!(hits(&lines), 1);
    // The weekly limit is a limit too. A line that names both is one stop.
    let weekly = limit("seven_day", reset + 3 * DAY);
    lines.push(claude_refusal("2026-11-24T21:00:00Z", &weekly));
    let both = format!("{},{weekly}", limit("five_hour", reset + 5 * 3600));
    lines.push(claude_refusal("2026-11-24T22:00:00Z", &both));
    assert_eq!(hits(&lines), 2);
    // The next 5-hour window's stop is another one, and so is a weekly
    // limit on one model.
    let next = limit("five_hour", reset + 10 * 3600);
    lines.push(claude_refusal("2026-11-25T02:00:00Z", &next));
    let opus = limit("seven_day_opus", reset + 3 * DAY);
    lines.push(claude_refusal("2026-11-25T03:00:00Z", &opus));
    assert_eq!(hits(&lines), 4);
    // A limit that let the request through stopped nothing.
    let allowed = opus.replace("rejected", "allowed_warning");
    lines.push(claude_refusal("2026-11-25T04:00:00Z", &allowed));
    assert_eq!(hits(&lines), 4);
}

// Neither Codex nor every Claude line says when the limit resets. Then a
// stop lasts until a request of that agent gets through.
#[test]
fn a_stop_with_no_reset_lasts_until_a_request_gets_through() {
    let line = |ts: &str, kind: &str, payload: &str| {
        format!(r#"{{"type":"{kind}","timestamp":"2026-11-24T{ts}:00Z","payload":{payload}}}"#)
    };
    let blocked = |ts: &str| {
        let payload = r#"{"type":"task_complete","turn_id":"T","error":{"codex_error_info":"usage_limit_exceeded"}}"#;
        line(ts, "event_msg", &payload.replace('T', ts))
    };
    let request = |ts: &str| {
        let payload =
            r#"{"response_id":"T","usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}}"#;
        line(ts, "token_usage_record", &payload.replace('T', ts))
    };
    let mut lines = vec![
        line("09:00", "session_meta", r#"{"id":"a","cwd":"/work/x"}"#),
        request("09:30"),
        blocked("10:00"),
        blocked("10:05"),
        blocked("11:00"),
    ];
    let hits = |lines: &[String]| {
        let (week, _) = read_lines_in("codex-stops", "Codex", lines, "2026-11-25T12:00:00Z", "UTC");
        week.limit_hits
    };
    assert_eq!(hits(&lines), 1);
    lines.extend([request("15:00"), blocked("16:00"), blocked("16:01")]);
    assert_eq!(hits(&lines), 2);
    // A fork replays its parent's lines at the time it was made, here after
    // work went on. The same turn is the same stop.
    let copy = blocked("16:00").replace("T16:00:00Z", "T20:00:00Z");
    lines.extend([request("19:00"), copy]);
    assert_eq!(hits(&lines), 2);
    let bare = r#"{"rateLimitType":"five_hour","status":"rejected"}"#;
    let claude = [
        claude_refusal("2026-11-24T10:00:00Z", bare),
        claude_refusal("2026-11-24T10:01:00Z", bare),
        claude_request("2026-11-24T16:00:00Z"),
        claude_refusal("2026-11-24T17:00:00Z", bare),
    ];
    let (week, _) = read_lines_in("bare", "Claude", &claude, "2026-11-25T12:00:00Z", "UTC");
    assert_eq!(week.limit_hits, 2);
}

/// Compressed as Codex does it: level 3, the size in the header.
fn packed(text: &[u8]) -> Vec<u8> {
    let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
    encoder
        .set_pledged_src_size(Some(text.len() as u64))
        .unwrap();
    std::io::Write::write_all(&mut encoder, text).unwrap();
    encoder.finish().unwrap()
}

/// A Codex home holding just these files, by path under it.
fn codex_home(name: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("lens-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    for (path, bytes) in files {
        let path = tmp.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    tmp
}

fn codex_files(name: &str, files: &[(&str, Vec<u8>)]) -> Found {
    let home = codex_home(name, files);
    let found = found_in("Codex", &home);
    std::fs::remove_dir_all(&home).unwrap();
    found
}

/// A made-up rollout of thread `id`: one request per response, each with its
/// own fresh input tokens.
fn rollout(id: &str, requests: &[(&str, u64)]) -> Vec<u8> {
    let mut lines = vec![CODEX_META.replace("t-1", id), CODEX_MODEL.to_string()];
    for (i, (response, input)) in requests.iter().enumerate() {
        lines.push(format!(
            r#"{{"timestamp":"2026-11-25T09:{:02}:00Z","type":"token_usage_record","payload":{{"response_id":"{response}","usage":{{"input_tokens":{input},"cached_input_tokens":0,"output_tokens":1,"total_tokens":{}}}}}}}"#,
            i + 1,
            input + 1
        ));
    }
    (lines.join("\n") + "\n").into_bytes()
}

fn inputs(found: &Found) -> Vec<u32> {
    let mut inputs: Vec<u32> = found.requests.iter().map(|r| r.tokens[0]).collect();
    inputs.sort_unstable();
    inputs
}

fn skipped(unopened: usize, damaged: usize, unknown: usize) -> Skipped {
    Skipped {
        unopened,
        damaged,
        unknown,
    }
}

// Codex packs logs nobody touched for a week. Lens read only plain ones, so a
// person whose logs were all packed saw no Codex use at all. Packing must
// change nothing Lens shows.
#[test]
fn packed_codex_logs_give_the_same_figures() {
    fn pack(from: &Path, to: &Path) -> usize {
        std::fs::create_dir_all(to).unwrap();
        let mut n = 0;
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            if path.is_dir() {
                n += pack(&path, &to.join(&name));
            } else if name.starts_with("rollout-") {
                let text = std::fs::read(&path).unwrap();
                std::fs::write(to.join(name + ".zst"), packed(&text)).unwrap();
                n += 1;
            } else {
                std::fs::copy(&path, to.join(&name)).unwrap();
            }
        }
        n
    }
    let tmp = codex_home("packed", &[]);
    assert_eq!(pack(&data_dir().join("codex"), &tmp), 4);
    let only = |codex: PathBuf| Roots {
        claude: None,
        codex: Some(codex),
        relay: None,
    };
    let (plain, pack) = (only(data_dir().join("codex")), only(tmp.clone()));
    for span in [Span::Week(None), Span::All] {
        let plain = read(&plain, now(), span, &mut Vec::new());
        let pack = read(&pack, now(), span, &mut Vec::new());
        assert!(!plain.is_empty());
        assert_eq!(export(&pack), export(&plain));
        let names = |d: &Data| d.iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(&pack), names(&plain));
        assert_eq!(pack.folders[1].skipped, Skipped::default());
    }
    std::fs::remove_dir_all(&tmp).unwrap();
}

// Codex leaves both forms for a moment when it packs or unpacks a log, and
// reads the plain one, which is the one it writes to.
#[test]
fn codex_log_in_both_forms_counts_once() {
    let old = rollout("t-1", &[("r-1", 10)]);
    let grown = rollout("t-1", &[("r-1", 10), ("r-2", 20)]);
    let found = codex_files(
        "both-forms",
        &[
            ("sessions/2026/11/25/rollout-a.jsonl", grown.clone()),
            ("sessions/2026/11/25/rollout-a.jsonl.zst", packed(&old)),
            ("archived_sessions/rollout-a.jsonl.zst", packed(&grown)),
            // Nothing is lost with a damaged copy, so nothing is said.
            (
                "archived_sessions/rollout-b.jsonl",
                rollout("t-2", &[("r-3", 30)]),
            ),
            ("archived_sessions/rollout-b.jsonl.zst", b"?".to_vec()),
        ],
    );
    assert_eq!(inputs(&found), [10, 20, 30]);
    assert_eq!(found.sessions.len(), 2);
    assert_eq!(found.skipped, Skipped::default());
    // Older logs have no response ids to tell a copy by.
    let counts = |n: u64| {
        format!(
            "{CODEX_META}\n{CODEX_MODEL}\n{}\n",
            r#"{"timestamp":"2026-11-25T09:01:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":N,"output_tokens":1}}}}"#
                .replace('N', &n.to_string())
        )
        .into_bytes()
    };
    let found = codex_files(
        "both-forms-old",
        &[
            ("sessions/2025/09/28/rollout-a.jsonl", counts(7)),
            (
                "sessions/2025/09/28/rollout-a.jsonl.zst",
                packed(&counts(7)),
            ),
        ],
    );
    assert_eq!(inputs(&found), [7]);
}

// Between finding a log and reading it, Codex may pack it (or unpack it).
// The log is still there, so it must not read as gone.
#[test]
fn log_packed_after_it_was_found_is_still_read() {
    let text = rollout("t-1", &[("r-1", 10)]);
    let home = codex_home(
        "repacked",
        &[("a.jsonl.zst", packed(&text)), ("b.jsonl", text.clone())],
    );
    for name in ["a.jsonl", "b.jsonl.zst"] {
        let mut lines = lines_of(&home.join(name));
        assert_eq!(lines.by_ref().count(), 3, "{name}");
        assert!(!lines.broken && !lines.unopened && !lines.cut, "{name}");
    }
    assert!(lines_of(&home.join("c.jsonl")).unopened);
    std::fs::remove_dir_all(&home).unwrap();
}

// A log that can't be read must be named, never pass as "no use", and never
// stop the others. What was read before the damage still counts.
#[test]
fn logs_codex_reader_cannot_read_are_counted_by_why() {
    let good = packed(&rollout("t-good", &[("r-1", 1)]));
    // One whole frame, then one cut in the middle.
    let tail = rollout("t-cut", &[("r-9", 900)]);
    let mut cut = packed(&rollout("t-cut", &[("r-2", 20)]));
    cut.extend(&packed(&tail)[..40]);
    let day = |name: &str| format!("sessions/2026/11/25/rollout-{name}");
    let files = [
        (day("good.jsonl.zst"), good.clone()),
        (day("cut.jsonl.zst"), cut),
        (day("garbage.jsonl.zst"), b"not compressed at all".to_vec()),
        (day("empty.jsonl.zst"), Vec::new()),
        // Read, but not a session: another tool's file, and a broken one.
        (day("other.jsonl"), b"{\"hello\":1}\n".to_vec()),
        (day("noise.jsonl"), b"\x00\x01\x02".to_vec()),
        // Forms Lens doesn't know.
        (day("later.jsonl.br"), good.clone()),
        ("archived_sessions/rollout-z.jsonl.gz".into(), good.clone()),
        // Nothing was lost in these.
        (day("began.jsonl"), Vec::new()),
        (day("x.jsonl.migrate.tmp"), good.clone()),
        ("sessions/notes.txt".into(), b"hi".to_vec()),
    ];
    let files: Vec<_> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    let found = codex_files("skipped", &files);
    assert_eq!(inputs(&found), [1, 20]);
    assert_eq!(found.skipped, skipped(0, 3, 4));
    let partial = |id: &str| found.sessions[&("Codex", id.to_string())].partial;
    assert!(partial("t-cut") && !partial("t-good"));
}

// A few kilobytes can unpack to a line of gigabytes. Such a line is passed
// over without being held, and the rest of the log still counts.
#[test]
fn huge_line_in_a_packed_log_is_passed_over() {
    let mut text = rollout("t-1", &[("r-1", 10)]);
    text.push(b'"');
    text.resize(text.len() + LONGEST_PACKED_LINE as usize + 10, b'a');
    text.extend(b"\"\n");
    let more = rollout("t-1", &[("r-1", 10), ("r-2", 20)]);
    text.extend(more);
    let file = packed(&text);
    assert!(file.len() < 20_000, "{}", file.len());
    let found = codex_files("huge-line", &[("sessions/rollout-a.jsonl.zst", file)]);
    assert_eq!(inputs(&found), [10, 20]);
    assert!(found.sessions.values().all(|m| m.partial));
    assert_eq!(found.skipped, Skipped::default());
}

// Parsed, a line of tiny values takes 100 times its size in memory: eight
// 3 KB logs like this one took 12 GB. It is passed over like a huge one.
#[test]
fn packed_line_of_countless_values_is_passed_over() {
    let line = |values: usize| {
        let values = vec![r#"{"":0}"#; values / 2].join(",");
        format!("{{\"type\":\"x\",\"payload\":[{values}]}}\n").into_bytes()
    };
    let around = |middle: Vec<u8>| {
        let mut text = rollout("t-1", &[("r-1", 10)]);
        text.extend(middle);
        text.extend(rollout("t-1", &[("r-2", 20)]));
        let file = packed(&text);
        assert!(file.len() < 5_000, "{}", file.len());
        codex_files("many-values", &[("sessions/rollout-a.jsonl.zst", file)])
    };
    for (values, partial) in [(1_000, false), (400_000, true)] {
        let found = around(line(values));
        assert_eq!(inputs(&found), [10, 20]);
        assert!(found.sessions.values().all(|m| m.partial == partial));
    }
    // Text in a string is one value, whatever is in it.
    let mut text = br#"{"type":"x","payload":"\\\""#.to_vec();
    text.resize(4 << 20, b',');
    text.extend(b"\"}\n");
    assert!(found_whole(&around(text)));
}

fn found_whole(found: &Found) -> bool {
    found.sessions.values().all(|m| !m.partial)
}

// Every request holds its thread's id, so a 1.5 KB log with a 30 MB id took
// 6 GB. Codex's ids are 36 characters.
#[test]
fn codex_log_with_an_endless_id_is_named_not_read() {
    let text = rollout(&"a".repeat(1 << 20), &[("r-1", 10)]);
    let found = codex_files(
        "endless-id",
        &[("sessions/rollout-a.jsonl.zst", packed(&text))],
    );
    assert!(found.requests.is_empty() && found.sessions.is_empty());
    assert_eq!(found.skipped, skipped(0, 0, 1));

    // A response's id is kept for the whole read too.
    let long = "r".repeat(1 << 20);
    let text = rollout("t-1", &[("r-1", 10), (&long, 20), ("r-2", 30)]);
    let found = codex_files(
        "endless-response",
        &[("sessions/rollout-a.jsonl.zst", packed(&text))],
    );
    assert_eq!(inputs(&found), [10, 30]);
    assert!(!found_whole(&found));
}

// A log that asks for far more memory than Codex's do, or unpacks to far
// more than any log holds, is stopped there and named.
#[test]
fn packed_log_past_the_limits_is_stopped_and_named() {
    let text = rollout("t-1", &[("r-1", 10)]);
    let mut wide = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
    wide.window_log(UNPACK_WINDOW_LOG + 1).unwrap();
    std::io::Write::write_all(&mut wide, &text).unwrap();
    let wide = wide.finish().unwrap();
    let found = codex_files("wide", &[("sessions/rollout-a.jsonl.zst", wide)]);
    assert!(found.requests.is_empty());
    assert_eq!(found.skipped, skipped(0, 1, 0));

    let home = codex_home("bomb", &[("a.jsonl.zst", packed(&[b'\n'; 100_000]))]);
    let file = || File::open(home.join("a.jsonl.zst")).unwrap();
    let mut small = unpack(file()).unwrap();
    let limit = (32 << 20) + 100 * file().metadata().unwrap().len();
    assert_eq!(small.left, limit);
    small.left = 99_999;
    assert!(io::copy(&mut small, &mut io::sink()).is_err());
    let mut fits = unpack(file()).unwrap();
    fits.left = 100_000;
    assert_eq!(io::copy(&mut fits, &mut io::sink()).unwrap(), 100_000);
    std::fs::remove_dir_all(&home).unwrap();
}

// Damage anywhere in a packed log must end in a count, never a crash: the
// file is changed at random places, from a fixed seed.
#[test]
fn damaged_packed_logs_never_stop_the_read() {
    let many: Vec<(String, u64)> = (0..400).map(|i| (format!("r-{i}"), i + 1)).collect();
    let many: Vec<(&str, u64)> = many.iter().map(|(r, n)| (r.as_str(), *n)).collect();
    let whole = packed(&rollout("t-1", &many));
    let mut seed = 7u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % below
    };
    let names: Vec<String> = (0..300)
        .map(|i| format!("sessions/rollout-{i:03}.jsonl.zst"))
        .collect();
    let files: Vec<(&str, Vec<u8>)> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut file = whole.clone();
            if i % 3 == 0 {
                file.truncate(random(whole.len()));
            } else {
                for _ in 0..=random(4) {
                    let at = random(file.len());
                    file[at] = random(256) as u8;
                }
            }
            (name.as_str(), file)
        })
        .collect();
    let found = codex_files("fuzz", &files);
    // Every cut file is named: its end is missing, wherever it was cut.
    assert!(found.skipped.damaged >= 100, "{:?}", found.skipped);
}

// Taking a thread back to an earlier turn starts a second file for the same
// thread, which repeats none of the first one's requests.
#[test]
fn codex_thread_that_went_on_after_a_revert_counts_both_files() {
    const THREAD: &str = "11111111-1111-4111-8111-111111111111";
    const AFTER: &str = "22222222-2222-4222-8222-222222222222";
    let first = format!("sessions/rollout-2026-11-25T09-00-00-{THREAD}.jsonl.zst");
    let after = format!("sessions/rollout-2026-11-25T10-00-00-{THREAD}_{AFTER}.jsonl");
    let archived = after.replace("sessions/", "archived_sessions/");
    let went_on = rollout(THREAD, &[("r-2", 20)]);
    let found = codex_files(
        "revert",
        &[
            (&first, packed(&rollout(THREAD, &[("r-1", 10)]))),
            (&after, went_on.clone()),
            (&archived, went_on),
        ],
    );
    assert_eq!(inputs(&found), [10, 20]);
    assert_eq!(found.sessions.len(), 1);
}

// Codex has logged usage records since 0.153, September 2026. A thread begun
// before and gone on with after has both kinds in one file: without this its
// older requests were dropped, and nothing said so.
#[test]
fn codex_thread_older_than_usage_records_keeps_its_first_requests() {
    let count = |at: &str, total: u64, last: u64| {
        format!(
            r#"{{"timestamp":"2026-11-25T{at}Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total}}},"last_token_usage":{{"input_tokens":{last}}}}}}}}}"#
        ) + "\n"
    };
    let mixed = |id: &str, header: &str, at: [&str; 2]| {
        let text = String::from_utf8(rollout(id, &[("r-1", 40)])).unwrap();
        let text = text.replace(r#""cwd""#, &format!(r#"{header}"cwd""#));
        let (start, record) =
            text.split_at(text.find(r#"{"timestamp":"2026-11-25T09:01"#).unwrap());
        // A repeated event is no request, and a record's own event follows it.
        let older = [count(at[0], 7, 7), count(at[0], 7, 7), count(at[1], 20, 13)].concat();
        let after = [
            count(at[1], 20, 13),
            record.into(),
            count("09:01:01", 60, 40),
        ]
        .concat();
        packed(format!("{start}{older}{after}").as_bytes())
    };
    let path = "sessions/2026/11/25/rollout-a.jsonl.zst";
    let (start, later) = (["09:00:00"; 2], ["09:00:20", "09:00:40"]);
    let read = |name: &str, path: &str, text: Vec<u8>| {
        let found = codex_files(name, &[(path, text)]);
        (inputs(&found), found.left_out.len())
    };
    let all = (vec![7, 13, 40], 0);
    assert_eq!(read("two-ages", path, mixed("t-1", "", start)), all);
    // So does a subagent started afresh.
    let fresh = r#""parent_thread_id":"t-1","cli_version":"0.150.0","#;
    assert_eq!(
        read("two-ages-fresh", path, mixed("t-2", fresh, start)),
        all
    );
    // A fork's file can begin with its parent's events, as an older subagent's
    // can, all written at its start. What came later is its own.
    for header in [
        r#""parent_thread_id":"t-1","#,
        r#""forked_from_id":"t-1","#,
        r#""source":{"subagent":"review"},"#,
    ] {
        let name = "two-ages-spawned";
        assert_eq!(
            read(name, path, mixed("t-2", header, start)),
            (vec![40], 2),
            "{header}"
        );
        assert_eq!(
            read(name, path, mixed("t-2", header, later)),
            all,
            "{header}"
        );
    }
    // An older fork can name no parent, but it copies the parent's header.
    let forked = |at| {
        let fork = [CODEX_META.replace("t-1", "t-2").into_bytes(), vec![b'\n']].concat();
        let copy = zstd::decode_all(&mixed("t-1", "", at)[..]).unwrap();
        packed(&[fork, copy].concat())
    };
    assert_eq!(read("two-ages-forked", path, forked(start)), (vec![40], 2));
    assert_eq!(read("two-ages-forked", path, forked(later)), all);
    // One that went on after a revert opens with no copy.
    let id = "22222222-2222-4222-8222-222222222222";
    let path = format!("sessions/2026/11/25/rollout-t-1_{id}.jsonl.zst");
    assert_eq!(
        read("two-ages-reverted", &path, mixed("t-1", "", start)),
        all
    );
}

/// `log` with one more request, that has a usage record.
fn and_record(
    (file, text): (String, Vec<u8>),
    at: &str,
    id: &str,
    input: u64,
) -> (String, Vec<u8>) {
    let line = format!(
        r#"{{"timestamp":"2026-11-25T{at}Z","type":"token_usage_record","payload":{{"response_id":"{id}","usage":{{"input_tokens":{input},"output_tokens":1,"total_tokens":{}}}}}}}"#,
        input + 1
    );
    (file, [text, line.into_bytes(), vec![b'\n']].concat())
}

// The same for a fork and for a thread taken back to an earlier turn, whose
// own older requests went missing, the second's with nothing said.
#[test]
fn codex_forks_and_reverts_older_than_usage_records_keep_theirs() {
    let copied = [
        ("09:01:00", 100, 100),
        ("09:01:00", 300, 200),
        ("09:01:20", 340, 40),
    ];
    let all = (vec![40, 50, 100, 200, 300], 0);
    let fork = r#","forked_from_id":"p","cli_version":"0.150.0""#;
    let log = and_record(
        count_log("f", "09:01:00", fork, &copied),
        "09:09:00",
        "r",
        50,
    );
    assert_eq!(counted("ages-fork", &[main_log(), log]), all);

    let based = format!(r#"{fork},"history_base":{{"rollout_id":"p","end_ordinal_exclusive":9}}"#);
    let log = and_record(
        count_log("f", "09:01:00", &based, &copied[1..]),
        "09:09:00",
        "r",
        50,
    );
    assert_eq!(counted("ages-based", &[main_log(), log]), all);

    const AFTER: &str = "22222222-2222-4222-8222-222222222222";
    let version = r#","cli_version":"0.150.0""#;
    let (_, text) = and_record(
        count_log("p", "09:01:00", version, &copied[1..]),
        "09:09:00",
        "r",
        50,
    );
    let after = (format!("sessions/2026/11/25/rollout-p_{AFTER}.jsonl"), text);
    assert_eq!(counted("ages-reverted", &[main_log(), after]), all);
}

// A revert copies the mark of where a subagent's own history starts, which
// counts lines from the first file on. It doesn't make the total that is logged
// again a request.
#[test]
fn codex_reverted_subagent_counts_a_total_logged_again_once() {
    let header = r#","parent_thread_id":"p","source":{"subagent":{"other":"guardian"}},"cli_version":"0.150.0","subagent_history_start_ordinal":1"#;
    let first = count_log(
        "s",
        "09:01:00",
        header,
        &[("09:01:10", 40, 40), ("09:01:20", 90, 50)],
    );
    let again = [("09:02:00", 90, 50), ("09:02:10", 150, 60)];
    let (_, text) = count_log("s", "09:02:00", header, &again);
    let id = "22222222-2222-4222-8222-222222222222";
    let after = (format!("sessions/2026/11/25/rollout-s_{id}.jsonl"), text);
    assert_eq!(
        counted("reverted-subagent", &[first, after]),
        (vec![40, 50, 60], 0)
    );
}

// One request can be in several logs and in none that says so: two forks keep
// a turn the thread itself was rolled back from, and a second revert logs the
// total of the first again.
#[test]
fn codex_request_in_several_forks_or_reverts_counts_once() {
    let version = r#","cli_version":"0.150.0""#;
    let source = count_log("p", "09:00:00", version, &[("09:00:10", 100, 100)]);
    let fork = format!(r#","forked_from_id":"p"{version}"#);
    let at = "09:01:00";
    let first = [(at, 100, 100), (at, 300, 200), ("09:01:30", 340, 40)];
    let second = [
        ("09:02:00", 100, 100),
        ("09:02:00", 300, 200),
        ("09:02:30", 350, 50),
    ];
    let logs = [
        source,
        count_log("f", at, &fork, &first),
        count_log("g", "09:02:00", &fork, &second),
    ];
    assert_eq!(counted("rolled-back", &logs), (vec![40, 50, 100, 200], 0));

    let reverted = |n: u32, at: &str, events: &[(&str, u64, u64)]| {
        let (_, text) = count_log("p", at, version, events);
        let id = format!("22222222-2222-4222-8222-22222222222{n}");
        (format!("sessions/2026/11/25/rollout-p_{id}.jsonl"), text)
    };
    let logs = [
        main_log(),
        reverted(1, at, &[(at, 300, 200), ("09:01:10", 340, 40)]),
        reverted(
            2,
            "09:02:00",
            &[("09:02:00", 340, 40), ("09:02:10", 390, 50)],
        ),
    ];
    assert_eq!(
        counted("reverted-twice", &logs),
        (vec![40, 50, 100, 200, 300], 0)
    );
}

// A fork logs its source's records again, with its own time. The request
// counts once, on the day it was made, whichever log is read first.
#[test]
fn codex_record_logged_again_keeps_its_first_time() {
    let version = r#","cli_version":"0.170.0""#;
    let fork = format!(r#","forked_from_id":"p"{version}"#);
    for (first, second) in [("a", "b"), ("b", "a")] {
        let source = count_log(first, "09:00:00", version, &[]);
        let copy = count_log(second, "19:00:00", &fork, &[]);
        let logs = [
            and_record(source, "09:00:10", "r", 40),
            and_record(copy, "19:00:00", "r", 40),
        ];
        let logs: Vec<(&str, Vec<u8>)> =
            logs.iter().map(|(n, t)| (n.as_str(), t.clone())).collect();
        let found = codex_files("again", &logs);
        assert_eq!(inputs(&found), [40]);
        let nine = crate::local::ts_of(&serde_json::json!({"timestamp":"2026-11-25T09:00:10Z"}));
        assert_eq!(Some(found.requests[0].ts), nine);
    }
}

// Packed logs can be old. Each model Codex has offered since GPT-5 has a
// published price or reads as unpriced; none is guessed from another.
#[test]
fn older_codex_models_are_priced_or_say_unpriced() {
    let dollars = |model: &str| {
        let text = String::from_utf8(rollout("t-1", &[("r-1", 1_000_000)])).unwrap();
        let text = text
            .replace("gpt-5.4", model)
            .replace("2026-11-25", "2025-11-25");
        let file = ("sessions/rollout-a.jsonl.zst", packed(text.as_bytes()));
        let found = codex_files(&format!("model-{model}"), &[file]);
        assert_eq!(inputs(&found), [1_000_000], "{model}");
        found.requests[0].cost.map(|c| c[0] / 100.0)
    };
    for (model, input) in [
        ("gpt-5", 1.25),
        ("gpt-5-codex", 1.25),
        ("gpt-5.1", 1.25),
        ("gpt-5.1-codex", 1.25),
        ("gpt-5.1-codex-max", 1.25),
        ("gpt-5.1-codex-mini", 0.25),
        ("gpt-5.2", 1.75),
        ("gpt-5.2-codex", 1.75),
        ("gpt-5.3-codex", 1.75),
    ] {
        let paid = dollars(model).unwrap_or_else(|| panic!("{model} is unpriced"));
        assert!((paid - input).abs() < 1e-9, "{model}: {paid}");
    }
    for model in [
        "gpt-5-codex-mini",
        "gpt-5.3-codex-spark",
        "codex-auto-review",
    ] {
        assert_eq!(dollars(model), None, "{model}");
    }
}

// The screen covers stderr, so Home and History have to say that logs were
// left out. History alone reads the older ones.
#[test]
fn skipped_logs_are_named_on_home_history_and_in_the_export() {
    let mut data = load();
    assert!(!texts(&data, View::Home)
        .iter()
        .any(|t| t.contains("skipped")));
    data.folders[1].skipped = skipped(1, 2, 500);
    let rows = texts(&data, View::Home);
    assert_eq!(
        rows[..3],
        [
            "Codex: 1 log can't be opened",
            "Codex: 2 logs only partly read",
            "Codex: 500 logs of unknown kind"
        ]
    );
    assert_eq!(
        export(&data)["skipped_logs"],
        serde_json::json!({
            "Claude": {"unopened": 0, "damaged": 0, "unknown": 0},
            "Codex": {"unopened": 1, "damaged": 2, "unknown": 500},
        })
    );
    let title = |past: Data| {
        let rt = Runtime {
            history: crate::Past::Ready(past),
            ..Runtime::default()
        };
        content(&Page::new(View::History), &load(), false, 80, &rt).0
    };
    assert!(title(data).ends_with("newest first; 503 log files not fully read"));
    assert!(title(load()).ends_with("newest first"));
}
