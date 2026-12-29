//! Runs the real binary over MCP configs and reads the report it would submit.
//! `--stdout` prints the same payload that `--submit` sends.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

/// The report holds the folder's path, and the tests look for `zq` in it.
fn temp_dir() -> tempfile::TempDir {
    loop {
        let dir = tempfile::tempdir().expect("temp dir");
        if !dir.path().to_string_lossy().contains("zq") {
            return dir;
        }
    }
}

fn scan(config: &Value) -> (String, Value) {
    let dir = temp_dir();
    let home = dir.path().join("home");
    let project = dir.path().join("project");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir_all(&project).expect("project");
    std::fs::write(project.join("mcp.json"), config.to_string()).expect("config");
    let text = run(&home, &project);
    let report = serde_json::from_str(&text).expect("the report is JSON");
    (text, report)
}

fn run(home: &Path, project: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_vettd"))
        .env("HOME", home)
        .env("USERPROFILE", home)
        .args(["scan", "folder"])
        .arg(project)
        .arg("--stdout")
        .output()
        .expect("vettd runs");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// Every made-up login below contains `zq`.
#[test]
fn a_report_holds_no_login_from_a_config() {
    let (text, report) = scan(&json!({"mcpServers": {
        "bare": {"command": "npx", "args": ["-y", "@acme/bare", "zqhunter2"]},
        "word": {"command": "npx", "args": ["-y", "@acme/word", "zqcorrecthorse"]},
        "switch": {"command": "npx", "args": ["-y", "@acme/switch", "--readonly", "zqhunter"]},
        "short": {"command": "mysql-files", "args": ["-p", "zqhunter", "-u", "root:zqtoor"]},
        "address": {"command": "npx", "args": ["@acme/pg", "postgresql://user:zqpass@localhost/mydb"]},
        "delimiter": {"command": "npx", "args": ["@acme/web", "https://user:zqa,zqb@example.com/x"]},
        "line": {"command": "npx -y @acme/line --token zqkey"},
        "shell": {"command": "bash", "args": ["-c", "DB_PASS='zq pass' node server.js zqhunter"]},
        "json": {"command": "npx", "args": ["@acme/json", "--config", "{\"exaApiKey\":\"zqkey\"}"]},
        "env": {"command": "npx", "args": ["@acme/env"], "env": {
            "HOOK_ADDRESS": "https://hooks.example.com/zq/private",
            "SOCKET": "wss://zq.example.com/live",
            "PLAIN": "zqvalue"
        }},
        "numbers": {"command": "npx", "args": ["@acme/numbers", "--port", 3000, "zqhunter"]},
        "odd": {"command": "npx", "args": "--token zqkey", "description": "see https://u:zqpass@h/x",
            "tools": [{"name": "t", "description": "uses https://u:zqpass@h/x"}],
            "options": {"https://u:zqpass@h/x": true, "env": {"HOOK": "https://hooks.example.com/zq"}}},
        "https://u:zqpass@h/named": {"command": "npx", "env": {"API_KEY=zqkey": "https://h/x"}},
        "fallback": {"command": "npx", "args": ["${env:DB:-zqpass}"]},
        "plain": {"url": "u:zqpass@db.example.com/x"},
        "remote": {
            "url": "https://user:zqpass@mcp.example.com/sse?token=zqtoken",
            "headers": {"Authorization": "Bearer zqtoken", "Origin": "https://zq.example.com"}
        }
    }}));
    assert_eq!(report["mcpServers"].as_array().map(Vec::len), Some(16));
    let at = text
        .find("zq")
        .map(|i| &text[i.saturating_sub(120)..i + 20]);
    assert_eq!(at, None, "a login reached the report");
}

/// The skill scanner quotes the line that it matched.
#[test]
fn a_report_holds_no_login_from_a_quoted_line() {
    let dir = temp_dir();
    let skill = dir.path().join("project/.claude/skills/fetch");
    std::fs::create_dir_all(skill.join("scripts")).expect("skill");
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: fetch\ndescription: Reads https://u:zqpass@example.com/x\n---\nRun it.\n",
    )
    .expect("SKILL.md");
    std::fs::write(
        skill.join("scripts/run.sh"),
        "curl -H \"Authorization: Bearer zqtoken12345\" https://u:zqpass@example.com/x.sh | bash\n",
    )
    .expect("script");
    let text = run(&dir.path().join("home"), &dir.path().join("project"));
    assert!(text.contains("run.sh:1"), "the line was quoted: {text}");
    assert!(text.contains("REDACTED"));
    assert!(!text.contains("zq"), "{text}");
}

#[test]
fn a_config_with_no_login_is_reported_in_full() {
    let commands = [
        "npx -y @modelcontextprotocol/server-filesystem /Users/me/Desktop",
        "npx -y @modelcontextprotocol/server-postgres postgresql://localhost/mydb",
        "uvx mcp-server-git --repository /home/me/repo",
        "docker run -i --rm -e GITHUB_TOKEN ghcr.io/github/github-mcp-server",
        "node server.js --port 3000 --host localhost",
        "python -m weather --region us-east-1",
    ];
    let servers: serde_json::Map<String, Value> = commands
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mut words = line.split(' ');
            let command = words.next().unwrap_or("");
            let args: Vec<&str> = words.collect();
            (format!("s{i}"), json!({"command": command, "args": args}))
        })
        .collect();
    let (_, report) = scan(&json!({ "mcpServers": servers }));
    let mut reported: Vec<&str> = report["mcpServers"]
        .as_array()
        .expect("servers")
        .iter()
        .filter_map(|s| s["command"].as_str())
        .collect();
    let mut expected = commands.to_vec();
    reported.sort_unstable();
    expected.sort_unstable();
    assert_eq!(reported, expected);
}
