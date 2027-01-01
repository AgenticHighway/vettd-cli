//! `--live`: runs the built binary, asks it as its page does, and tries what
//! other programs and web sites might. Every log is written here by hand.

use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Long enough for a slow test machine, and never reached when all is well.
const SOON: Duration = Duration::from_secs(20);

/// A fresh home for one test, with a name that a careless path would trip on.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lens & é {name} {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A browser that opens nothing: it writes its argument to `opened.txt`.
fn browser(home: &Path) -> PathBuf {
    let opened = home.join("opened.txt");
    if cfg!(windows) {
        let file = home.join("browser.cmd");
        let text = "@echo off\r\n>>\"%~dp0opened.txt\" echo %1\r\n";
        std::fs::write(&file, text).unwrap();
        return file;
    }
    let file = home.join("browser.sh");
    // An earlier Lens may be running it, and a program that runs can't be
    // written over.
    if file.exists() {
        return file;
    }
    let text = format!("#!/bin/sh\necho \"$1\" >>'{}'\n", opened.display());
    std::fs::write(&file, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    file
}

/// The binary, with nothing of this machine's to read or write.
fn command(home: &Path, port: u16) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vettd-lens-preview"));
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env("CLAUDE_CONFIG_DIR", home.join("claude logs"))
        .env("CODEX_HOME", home.join("codex logs"))
        .env("VETTD_LENS_PORT", port.to_string())
        .env("BROWSER", browser(home))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

struct Lens {
    child: Child,
    said: BufReader<std::process::ChildStdout>,
    port: u16,
    key: String,
}

impl Drop for Lens {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Lens {
    fn start(home: &Path) -> Self {
        let mut child = command(home, 0).arg("--live").spawn().unwrap();
        let mut said = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        said.read_line(&mut line).unwrap();
        let address = line
            .trim()
            .strip_prefix("Lens is live at http://127.0.0.1:");
        let (port, key) = address.unwrap().split_once("/#key=").unwrap();
        let (port, key) = (port.parse().unwrap(), key.to_string());
        Lens {
            child,
            said,
            port,
            key,
        }
    }

    /// Sends a request exactly as written.
    fn send(&self, raw: &str) -> Answer {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        stream.write_all(raw.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        Answer {
            status: head[9..12].parse().unwrap(),
            head: head.to_ascii_lowercase(),
            body: body.to_string(),
        }
    }

    fn host(&self) -> String {
        format!("Host: 127.0.0.1:{}", self.port)
    }

    /// A request with this page's own host, and `headers` besides.
    fn ask(&self, what: &str, headers: &[&str]) -> Answer {
        let mut lines = vec![format!("{what} HTTP/1.1"), self.host()];
        lines.extend(headers.iter().map(|h| h.to_string()));
        self.send(&(lines.join("\r\n") + "\r\n\r\n"))
    }

    fn with_key(&self) -> String {
        format!("X-Lens-Key: {}", self.key)
    }
}

/// The figures as the page has them.
struct Page<'a> {
    lens: &'a Lens,
    seen: u64,
    step: u64,
    sessions: HashMap<u64, Value>,
    history: Vec<Value>,
    filling: bool,
}

impl<'a> Page<'a> {
    fn open(lens: &'a Lens) -> Self {
        let mut page = Page {
            lens,
            seen: 0,
            step: 0,
            sessions: HashMap::new(),
            history: Vec::new(),
            filling: true,
        };
        while page.filling {
            page.ask();
        }
        page
    }

    fn ask(&mut self) {
        let what = format!("GET /figures?seen={}&step={}", self.seen, self.step);
        let answer = self.lens.ask(&what, &[&self.lens.with_key()]);
        assert_eq!(answer.status, 200, "{}", answer.body);
        let news: Value = serde_json::from_str(&answer.body).unwrap();
        self.step = news["step"].as_u64().unwrap();
        self.filling = !news["filling"].is_null() || news["version"].is_null();
        assert_eq!(news["failed"], Value::Null);
        let Some(history) = news["export"]["history"].as_array() else {
            return;
        };
        self.seen = news["version"].as_u64().unwrap();
        self.history = Vec::new();
        for entry in history {
            let number = entry[0].as_u64().unwrap();
            if let Some(session) = entry.get(2) {
                self.sessions.insert(number, session.clone());
            }
            let mut session = self.sessions[&number].clone();
            session["session"] = entry[1].clone();
            self.history.push(session);
        }
    }

    /// Asks until the page shows `n` requests, and says how long it took.
    fn until(&mut self, n: usize) -> Duration {
        let began = Instant::now();
        while self.requests() != n {
            assert!(began.elapsed() < SOON, "{} of {n}", self.requests());
            self.ask();
        }
        began.elapsed()
    }

    fn requests(&self) -> usize {
        let count = |s: &Value| s["requests"].as_array().unwrap().len();
        self.history.iter().map(count).sum()
    }
}

fn claude_line(id: &str, folder: &str) -> String {
    let cwd = Value::from(format!("C:\\Users\\tester & co\\{folder}"));
    format!(
        r#"{{"type":"assistant","sessionId":"s-1","cwd":{cwd},"timestamp":"2026-11-25T09:00:00Z","requestId":"rq-{id}","message":{{"id":"msg_{id}","model":"claude-opus-5-5","usage":{{"input_tokens":100,"output_tokens":10}}}}}}"#
    ) + "\n"
}

fn codex_line(id: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-11-25T10:00:00Z","type":"token_usage_record","payload":{{"response_id":"{id}","usage":{{"input_tokens":5,"cached_input_tokens":0,"output_tokens":1,"total_tokens":6}}}}}}"#
    ) + "\n"
}

const CODEX_HEADER: &str = r#"{"timestamp":"2026-11-25T09:00:00Z","type":"session_meta","payload":{"id":"t-1","cwd":"C:\\Users\\tester\\tool"}}"#;

/// One Claude log and one Codex log, with a request each.
fn logs(home: &Path, folder: &str) -> (PathBuf, PathBuf) {
    let project = home.join("claude logs").join("projects");
    let project = project.join("C--Users-tester---co-caf-");
    let day = home.join("codex logs").join("sessions").join("2026");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&day).unwrap();
    let (claude, codex) = (project.join("s-1.jsonl"), day.join("rollout-1.jsonl"));
    std::fs::write(&claude, claude_line("a", folder)).unwrap();
    std::fs::write(&codex, format!("{CODEX_HEADER}\n{}", codex_line("a"))).unwrap();
    (claude, codex)
}

fn append(file: &Path, text: &str) {
    let mut file = std::fs::File::options().append(true).open(file).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        match entry.path() {
            path if path.is_dir() => all.extend(files(&path)),
            path => all.push(path),
        }
    }
    all.sort();
    all
}

// What `--live` is for: a request an agent makes shows up on a page that is
// open, and the page always says what `--json --history` says. The folders are
// a Windows person's: their name has a space, an accent and an `&` in it.
#[test]
fn a_new_request_shows_up_on_the_open_page() {
    let home = scratch("grows");
    let (claude, codex) = logs(&home, "café & bar");
    let before = files(&home);
    let lens = Lens::start(&home);
    let mut page = Page::open(&lens);
    assert_eq!(page.requests(), 2);
    append(&claude, &claude_line("b", "café & bar"));
    let one = page.until(3);
    append(&codex, &codex_line("b"));
    let two = page.until(4);
    println!("shown after {one:?} and {two:?}");

    let exported = command(&home, 0).args(["--json", "--history"]).output();
    let exported: Value = serde_json::from_slice(&exported.unwrap().stdout).unwrap();
    assert_eq!(Value::from(page.history.clone()), exported["history"]);
    let mut names: Vec<_> = page.history.iter().map(|s| &s["workspace"]).collect();
    names.sort_by_key(|n| n.to_string());
    assert_eq!(names, ["café & bar", "tool"]);

    // The browser got the address, and nothing was written but the totals.
    let address = format!("http://127.0.0.1:{}/#key={}", lens.port, lens.key);
    let began = Instant::now();
    let opened = home.join("opened.txt");
    while !opened.exists() && began.elapsed() < SOON {
        std::thread::sleep(Duration::from_millis(20));
    }
    let said = std::fs::read_to_string(opened).unwrap();
    assert_eq!(said.trim().trim_matches('"'), address);
    let kept = home.join(".vettd").join("lens");
    assert!(kept.join("days.json").exists());
    let mine = [
        "opened.txt",
        "browser.sh",
        "browser.cmd",
        "days.json",
        "status.json",
    ];
    let mut after = files(&home);
    after.retain(|f| !mine.iter().any(|m| f.ends_with(m)));
    assert_eq!(after, before);
}

// A page that comes back can't take figures from before it left for current
// ones, and shouldn't wait out a whole question to learn that nothing is new.
#[test]
fn a_page_that_comes_back_gets_an_answer_after_the_next_look() {
    let home = scratch("back");
    logs(&home, "api");
    let lens = Lens::start(&home);
    let page = Page::open(&lens);
    let what = format!("GET /figures?seen={}&step={}&back=1", page.seen, page.step);
    let began = Instant::now();
    let answer = lens.ask(&what, &[&lens.with_key()]);
    assert!(began.elapsed() < Duration::from_secs(10));
    let news: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(news["export"], Value::Null);
    assert_eq!(news["looked"], 0);
}

// The page is one person's use of their computer. Nobody on the network gets
// as far as asking for it.
#[test]
fn only_this_computers_own_address_answers() {
    let home = scratch("address");
    let lens = Lens::start(&home);
    assert_eq!(lens.ask("GET /", &[]).status, 200);
    // Another address of this same computer: one that listens everywhere
    // would answer here. macOS has no 127.0.0.2, so there this says little.
    let other: SocketAddr = format!("127.0.0.2:{}", lens.port).parse().unwrap();
    assert!(TcpStream::connect_timeout(&other, Duration::from_secs(3)).is_err());
}

// A web site can point its own name at 127.0.0.1, so its script would count as
// the page's own. The name it was asked for gives it away.
#[test]
fn another_host_name_is_refused() {
    let home = scratch("host");
    logs(&home, "secret-project");
    let lens = Lens::start(&home);
    let (port, key) = (lens.port, lens.with_key());
    for host in [
        format!("Host: evil.example:{port}"),
        format!("Host: localhost:{port}"),
        "Host: 127.0.0.1".into(),
        format!("Host: 127.0.0.1:{port}.evil.example"),
        "X-No-Host: 1".into(),
        format!("Host: 127.0.0.1:{port}\r\nHost: evil.example"),
        format!("Host: evil.example\r\nHost: 127.0.0.1:{port}"),
    ] {
        for what in ["GET /", "GET /figures", "POST /quit", "POST /open"] {
            let answer = lens.send(&format!("{what} HTTP/1.1\r\n{host}\r\n{key}\r\n\r\n"));
            assert_eq!(answer.status, 403, "{what} {host}");
            assert!(!answer.body.contains("secret-project"));
        }
    }
    assert_eq!(lens.ask("GET /figures", &[&key]).status, 200);
}

// A site that a person visits can make their browser ask 127.0.0.1. The
// browser says which site is asking, and lets it read an answer only if the
// answer allows that.
#[test]
fn another_sites_page_is_refused() {
    let home = scratch("origin");
    let lens = Lens::start(&home);
    let key = lens.with_key();
    let own = format!("Origin: http://127.0.0.1:{}", lens.port);
    for origin in [
        "Origin: https://evil.example",
        "Origin: null",
        "Origin: http://127.0.0.1",
        "Origin: http://127.0.0.1:1",
        &format!("Origin: http://localhost:{}", lens.port),
        &format!("{own}\r\nOrigin: https://evil.example"),
    ] {
        for what in ["GET /", "GET /figures", "POST /quit", "POST /open"] {
            let answer = lens.ask(what, &[&key, origin]);
            assert_eq!(answer.status, 403, "{what} {origin}");
        }
    }
    // The question a browser asks before it sends another site's headers.
    let before = lens.ask(
        "OPTIONS /figures",
        &[
            "Access-Control-Request-Method: GET",
            "Access-Control-Request-Headers: x-lens-key",
        ],
    );
    assert_eq!(before.status, 405);
    let good = lens.ask("GET /figures", &[&key, &own]);
    assert_eq!(good.status, 200);
    for answer in [before, good, lens.ask("GET /", &[])] {
        assert!(!answer.head.contains("access-control"), "{}", answer.head);
        for header in [
            "cross-origin-resource-policy: same-origin",
            "x-frame-options: deny",
            "x-content-type-options: nosniff",
            "cache-control: no-store",
            "referrer-policy: no-referrer",
        ] {
            assert!(answer.head.contains(header), "{header}");
        }
    }
}

// Another person or program on this computer can reach the address too.
#[test]
fn nothing_is_told_or_done_without_the_key() {
    let home = scratch("key");
    logs(&home, "secret-project");
    let mut lens = Lens::start(&home);
    assert_eq!(lens.key.len(), 64);
    assert!(lens.key.bytes().all(|b| b.is_ascii_hexdigit()));
    let other = Lens::start(&home);
    assert_ne!(lens.key, other.key, "a new key every time");
    let key = lens.with_key();
    let wrong = [
        "X-Nothing: 1".to_string(),
        "X-Lens-Key:".into(),
        format!("X-Lens-Key: {}", &lens.key[..63]),
        format!("X-Lens-Key: {}0", lens.key),
        format!("X-Lens-Key: {}", "0".repeat(64)),
        other.with_key(),
        format!("{key}\r\n{key}"),
        format!("Cookie: key={}", lens.key),
    ];
    for bad in &wrong {
        for what in ["GET /figures", "GET /figures?seen=0&step=0", "POST /quit"] {
            let answer = lens.ask(what, &[bad]);
            assert_eq!(answer.status, 403, "{what} {bad}");
            assert!(!answer.body.contains("secret-project"));
        }
        assert_eq!(lens.ask("POST /open", &[bad]).status, 403);
    }
    let in_address = format!("GET /figures?key={}", lens.key);
    assert_eq!(lens.ask(&in_address, &[]).status, 403);
    // The page itself comes without one, so it may hold nothing private.
    let page = lens.ask("GET /", &[]).body;
    assert!(!page.contains("secret-project") && !page.contains(&lens.key));
    assert!(page.contains(r#"<script id="lens-export" type="application/json">null</script>"#));
    // And with the key, both work. It can answer before it has read a log.
    let began = Instant::now();
    while !lens
        .ask("GET /figures", &[&key])
        .body
        .contains("secret-project")
    {
        assert!(began.elapsed() < SOON, "no figures");
    }
    assert_eq!(lens.ask("POST /quit", &[&key]).status, 204);
    assert!(lens.child.wait().unwrap().success());
    let mut rest = String::new();
    lens.said.read_to_string(&mut rest).unwrap();
    assert!(rest.trim_end().ends_with("Lens stopped."), "{rest}");
}

/// A folder that a session on this system could be in. It isn't there.
fn project() -> &'static str {
    match cfg!(windows) {
        true => r"C:\made-up\falcon",
        false => "/made-up/falcon",
    }
}

/// A log of one request, made now: about $5 of it.
fn spend(home: &Path) {
    let logs = home.join("claude logs").join("projects").join("p");
    std::fs::create_dir_all(&logs).unwrap();
    let line = serde_json::json!({
        "type": "assistant", "sessionId": "s-1", "cwd": project(), "requestId": "rq-1",
        "timestamp": jiff::Timestamp::now().to_string(),
        "message": {"id": "msg_1", "model": "claude-opus-5-5",
            "usage": {"input_tokens": 1_000_000, "output_tokens": 10}},
    });
    std::fs::write(logs.join("s-1.jsonl"), format!("{line}\n")).unwrap();
}

impl Lens {
    /// Sends what the page would, with `headers`.
    fn save(&self, headers: &[&str], body: &str) -> u16 {
        let length = format!("Content-Length: {}", body.len());
        let mut lines = vec!["POST /budgets HTTP/1.1".to_string(), self.host(), length];
        lines.extend(headers.iter().map(|h| h.to_string()));
        self.send(&(lines.join("\r\n") + "\r\n\r\n" + body)).status
    }

    /// The one project on the page, once `holds` is true of it.
    fn project(&self, holds: impl Fn(&Value) -> bool) -> Value {
        let began = Instant::now();
        loop {
            let answer = self.ask("GET /figures?back=1", &[&self.with_key()]);
            let news: Value = serde_json::from_str(&answer.body).unwrap();
            let project = &news["export"]["budgets"]["projects"][0];
            if !project.is_null() && holds(project) {
                return project.clone();
            }
            assert!(began.elapsed() < SOON, "{project}");
        }
    }
}

const JSON: &str = "Content-Type: application/json";

// Another web site open in the same browser can reach 127.0.0.1. It must not
// be able to change a budget.
#[test]
fn only_the_page_can_save() {
    let home = scratch("save");
    spend(&home);
    let lens = Lens::start(&home);
    let of = lens.project(|_| true)["id"].clone();
    let body = serde_json::json!({"say": [{"say": "budget", "of": of, "usd": 4}]}).to_string();
    let (key, page) = (
        lens.with_key(),
        format!("Origin: http://127.0.0.1:{}", lens.port),
    );
    let foreign = "Origin: https://example.com";
    let near = format!("Origin: http://localhost:{}", lens.port);
    for (headers, status) in [
        (vec![&page[..], JSON], 403),
        (vec![&key, JSON], 403),
        (vec![&key, foreign, JSON], 403),
        (vec![&key, "Origin: null", JSON], 403),
        (vec![&key, &near, JSON], 403),
        (vec![&key, &page, &page, JSON], 403),
        // What a form can send without asking first.
        (vec![&key, &page], 403),
        (vec![&key, &page, "Content-Type: text/plain"], 403),
    ] {
        assert_eq!(lens.save(&headers, &body), status, "{headers:?}");
    }
    let own = [&key[..], &page, JSON];
    for wrong in [
        "",
        "{",
        "[]",
        r#"{"say":[{"say":"run","of":"x"}]}"#,
        r#"{"say":[],"also":1}"#,
        r#"{"say":[{"say":"budget","of":"x","usd":-4}]}"#,
    ] {
        assert_eq!(lens.save(&own, wrong), 400, "{wrong:.40}");
    }
    // One that is too long is refused by what it says of itself.
    let head = ["POST /budgets HTTP/1.1", &lens.host(), &key, &page, JSON];
    let long = format!("{}\r\nContent-Length: 65537\r\n\r\n", head.join("\r\n"));
    assert_eq!(lens.send(&long).status, 400);
    let answers = home.join(".vettd").join("lens").join("answers.json");
    assert!(!answers.exists(), "nothing was saved");
    assert_eq!(lens.save(&own, &body), 204);
    assert!(answers.exists());
    lens.project(|p| p["budget"] == 4.0);
}

#[test]
fn what_is_saved_outlives_lens_and_warns_in_the_status_line() {
    let home = scratch("kept");
    spend(&home);
    let status_line = |then: Option<&str>| {
        let mut relay = command(&home, 0);
        relay.arg("--relay").stdin(Stdio::piped());
        relay.args(then.into_iter().flat_map(|t| ["--then", t]));
        let mut relay = relay.spawn().unwrap();
        let cwd = serde_json::json!({"cwd": project(), "workspace": {"current_dir": project()}});
        let mut stdin = relay.stdin.take().unwrap();
        stdin.write_all(cwd.to_string().as_bytes()).unwrap();
        drop(stdin);
        let out = relay.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().replace('\r', "")
    };
    assert_eq!(status_line(None), "", "nothing before Lens has said so");

    let lens = Lens::start(&home);
    let project = lens.project(|_| true);
    assert_eq!(project["passed"], Value::Null);
    let of = &project["id"];
    let page = format!("Origin: http://127.0.0.1:{}", lens.port);
    let own = [&lens.with_key()[..], &page, JSON];
    let budget = serde_json::json!({"say": [{"say": "budget", "of": of, "usd": 1}]});
    assert_eq!(lens.save(&own, &budget.to_string()), 204);
    let month = lens.project(|p| p["passed"] == 100)["seen"].clone();
    assert_eq!(month, false);
    drop(lens);

    let said = status_line(None);
    let whole = said.starts_with("falcon has used its ") && said.ends_with(" budget\n");
    assert!(whole && said.lines().count() == 1, "{said}");
    let both = status_line(Some("echo main"));
    assert_eq!(both, format!("main\n{said}"));

    // The log is gone when Lens starts again: neither the spend nor what was
    // set goes with it.
    std::fs::remove_dir_all(home.join("claude logs")).unwrap();
    let lens = Lens::start(&home);
    let again = lens.project(|_| true);
    assert_eq!(again["budget"], 1.0);
    assert_eq!(again["spent"], project["spent"]);
    assert!(again["spent"].as_f64().unwrap() > 1.0);
}

#[test]
fn the_page_runs_its_own_script_and_loads_nothing() {
    let home = scratch("policy");
    let lens = Lens::start(&home);
    let page = lens.ask("GET /", &[]);
    assert!(!page.body.contains("http://") && !page.body.contains("https://"));
    let policy = page
        .head
        .lines()
        .find(|l| l.starts_with("content-security-policy:"));
    let policy = policy.unwrap();
    for rule in [
        "default-src 'none'",
        "connect-src 'self'",
        "frame-ancestors 'none'",
        "form-action 'none'",
        "base-uri 'none'",
    ] {
        assert!(policy.contains(rule), "{rule} in {policy}");
    }
    let scripts = policy.split("script-src ").nth(1).unwrap();
    let scripts = scripts.split(';').next().unwrap();
    let nonce = scripts
        .strip_prefix("'nonce-")
        .unwrap()
        .trim_end_matches('\'');
    assert_eq!(nonce.len(), 64, "one nonce and nothing else: {scripts}");
    // The policy in the page itself says the same, and both scripts have it.
    assert!(page
        .body
        .contains(&format!("script-src 'nonce-{nonce}'; connect-src 'self'")));
    let script = format!("<script nonce=\"{nonce}\">");
    assert_eq!(page.body.matches(&script).count(), 2);
    assert!(!page.body.contains("<script>"));
    assert!(page
        .body
        .contains(r#"<script id="lens-live" type="application/json">true</script>"#));
}

#[test]
fn a_garbled_request_harms_nothing() {
    let home = scratch("garbled");
    logs(&home, "api");
    let lens = Lens::start(&home);
    let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(20_000));
    for raw in [
        "\r\n\r\n",
        "GET\r\n\r\n",
        "GET / FTP/1.1\r\n\r\n",
        "GET / HTTP/1.1\r\nno colon\r\n\r\n",
        "G\u{e9}T / HTTP/1.1\r\n\r\n",
        &long,
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", lens.port)).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        let _ = stream.write_all(raw.as_bytes());
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        assert!(
            answer.is_empty() || !answer.starts_with(b"HTTP/1.1 2"),
            "{raw:.40}"
        );
    }
    let odd = lens.ask("GET /figures?seen=-1&step=x&seen", &[&lens.with_key()]);
    assert_eq!(odd.status, 200);
    for (what, status) in [
        ("GET /../etc/passwd", 404),
        ("GET /dashboard.html", 404),
        ("PUT /quit", 405),
        ("GET /quit", 405),
    ] {
        assert_eq!(lens.ask(what, &[&lens.with_key()]).status, status, "{what}");
    }
    assert_eq!(Page::open(&lens).requests(), 2);
}

// Two Lenses would read every log twice over, and leave a person wondering
// which tab is the live one.
#[test]
fn a_second_start_opens_the_first_ones_page() {
    let home = scratch("second");
    logs(&home, "api");
    let lens = Lens::start(&home);
    let opened = || std::fs::read_to_string(home.join("opened.txt")).unwrap_or_default();
    let began = Instant::now();
    while opened().lines().count() < 1 && began.elapsed() < SOON {
        std::thread::sleep(Duration::from_millis(20));
    }
    let again = command(&home, lens.port).arg("--live").output().unwrap();
    assert!(again.status.success());
    let said = String::from_utf8(again.stdout).unwrap();
    assert_eq!(
        said.trim_end(),
        "Lens is already live. Asked it to open its page."
    );
    let opened = opened();
    let tabs: Vec<_> = opened.lines().map(str::trim).collect();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0], tabs[1]);

    // One that reads other logs isn't this one, and neither is another
    // program on that port.
    let elsewhere = scratch("second elsewhere");
    let refused = command(&elsewhere, lens.port)
        .arg("--live")
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));
    let why = String::from_utf8(refused.stderr).unwrap();
    assert!(why.contains("set VETTD_LENS_PORT to a free one"), "{why}");
    assert!(!elsewhere.join("opened.txt").exists());
}

#[test]
fn live_is_an_output_of_its_own() {
    let home = scratch("alone");
    for with in [
        "--open",
        "--html",
        "--json",
        "--source=fixture",
        "--history",
        "--then",
        "--relay-file",
    ] {
        let mut lens = command(&home, 0);
        let out = lens.args(["--live", with, "x"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{with}");
        assert!(out.stdout.is_empty());
    }
}
