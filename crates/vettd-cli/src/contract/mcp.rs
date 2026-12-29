//! MCP server building for the scanner data contract.

use crate::models::ArtifactReport;
use crate::network_evidence;
use crate::redaction;

use super::helpers::{first_path, read_config_with_coverage, short_hash};
use super::types::{McpServer, McpTool, ScannerCoverage};

pub fn build_mcp_servers(
    artifacts: &[&ArtifactReport],
    coverage: &mut Vec<ScannerCoverage>,
) -> Vec<McpServer> {
    let mut servers = Vec::new();
    let mut seen_names = std::collections::HashSet::new();

    for artifact in artifacts {
        let content = match read_config_with_coverage(artifact, coverage) {
            Some(c) => c,
            None => continue,
        };
        let val: serde_json::Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(e) => {
                eprintln!(
                    "Warning: MCP config {} is unparseable ({}), servers from it are missing",
                    first_path(artifact),
                    e
                );
                coverage.push(ScannerCoverage {
                    kind: "skipped".to_string(),
                    rule_id: "scan/config-parse".to_string(),
                    label: "Config file unparseable".to_string(),
                    detail: format!("{} ({e})", first_path(artifact)),
                    category: Some("configuration".to_string()),
                });
                continue;
            }
        };

        let server_map = match mcp_server_map(&val) {
            Some(m) => m,
            None => continue,
        };

        for (name, server_val) in server_map {
            if seen_names.insert(name.clone()) {
                let name = redaction::redact_label(name);
                servers.push(mcp_entry_to_server(&name, server_val, artifact));
            }
        }
    }

    servers
}

fn mcp_server_map(val: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
    val.get("mcpServers")
        .or_else(|| val.get("servers"))
        .and_then(|v| v.as_object())
}

/// The hash is sent to the server, so it must not be derived from secrets.
/// `env` and `headers` values are blanked at any depth; their keys stay, so
/// adding or renaming a variable still changes identity. The command and
/// address are hashed as they are reported, with logins masked, and any other
/// field with a secret-looking name is blanked too.
fn without_secret_values(val: &serde_json::Value) -> serde_json::Value {
    let mut out = val.clone();
    blank_secrets("", &mut out);
    let (command, args) = redacted_command(val);
    if let Some(obj) = out.as_object_mut() {
        for (key, masked) in [("command", command.into()), ("args", args.into())] {
            if let Some(slot) = obj.get_mut(key) {
                *slot = masked;
            }
        }
    }
    out
}

/// Blanks fields such as `oauth.clientSecret`, and masks logins inside the
/// other text, at any depth.
fn blank_secrets(name: &str, val: &mut serde_json::Value) {
    use serde_json::Value;
    match val {
        Value::Object(map) => {
            redaction::redact_keys(map);
            for (key, inner) in map.iter_mut() {
                match inner {
                    Value::Object(block) if redaction::is_private_block(key) => {
                        redaction::redact_keys(block);
                        block.values_mut().for_each(|v| *v = Value::Null);
                    }
                    Value::Bool(_) => {}
                    _ if redaction::is_secret_name(key) => *inner = Value::Null,
                    _ => blank_secrets(key, inner),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| blank_secrets(name, i)),
        Value::String(s) if name.to_lowercase().ends_with("url") => {
            *s = redaction::redact_endpoint(s)
        }
        Value::String(s) => *s = redaction::redact_named(name, s),
        _ => {}
    }
}

fn mcp_entry_to_server(
    name: &str,
    val: &serde_json::Value,
    artifact: &ArtifactReport,
) -> McpServer {
    let transport = network_evidence::infer_transport(val);
    let network_ev = network_evidence::gather_server_evidence(name, val, &transport);
    let env_vars = network_evidence::resolve_env_refs(val);
    let network = network_evidence::classify_from_evidence(&transport, &network_ev);

    let auth = infer_auth(val);
    let verified = artifact.verification_status == "info";
    let full_command = build_command_string(val);
    let tools = extract_mcp_tools(val, name);

    let source_path = first_path(artifact);
    let id = format!("{}-{}", name, short_hash(source_path));
    // #130: stable per-server content hash. serde_json::Value objects serialize
    // with sorted keys (BTreeMap), so the same config entry hashes identically
    // across runs.
    let content_hash = {
        use sha2::{Digest, Sha256};
        let serialized = serde_json::to_string(&without_secret_values(val)).unwrap_or_default();
        let mut hasher = Sha256::new();
        hasher.update(serialized.as_bytes());
        format!("{:x}", hasher.finalize())
    };

    McpServer {
        id,
        name: name.to_string(),
        transport,
        network,
        auth,
        verified,
        command: full_command,
        tools,
        dependent_agents: Vec::new(),
        network_evidence: network_ev,
        env_vars,
        content_hash: Some(content_hash),
    }
}

fn infer_auth(val: &serde_json::Value) -> String {
    let server_text = val.to_string().to_lowercase();
    let has_env_pattern = server_text.contains("${")
        || server_text.contains("process.env")
        || server_text.contains("os.environ");
    let has_cred_key = [
        "api_key",
        "apikey",
        "secret",
        "token",
        "password",
        "credential",
        "auth",
    ]
    .iter()
    .any(|kw| server_text.contains(kw));
    if has_cred_key || has_env_pattern {
        "API Key".to_string()
    } else {
        "None".to_string()
    }
}

/// The start command with its logins masked, as one line.
pub(crate) fn build_command_string(val: &serde_json::Value) -> String {
    let (command, args) = redacted_command(val);
    if args.is_empty() {
        command
    } else {
        format!("{command} {}", args.join(" "))
    }
}

/// The program and its arguments with logins masked. Everything that reports
/// a server's command goes through here, never through the raw config. A number
/// counts as an argument, so that the one after it isn't taken for the value of
/// the flag before it.
pub(crate) fn redacted_command(val: &serde_json::Value) -> (String, Vec<String>) {
    let command = val.get("command").and_then(|v| v.as_str()).unwrap_or("");
    let args: Vec<String> = val
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(_) | serde_json::Value::Bool(_) => {
                        Some(v.to_string())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    redaction::redact_command(command, &args)
}

fn extract_mcp_tools(server_val: &serde_json::Value, server_name: &str) -> Vec<McpTool> {
    let mut tools = Vec::new();

    // Explicit tools array
    if let Some(tool_arr) = server_val.get("tools").and_then(|v| v.as_array()) {
        for tool in tool_arr {
            let tool_name = tool
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let desc = tool
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            tools.push(McpTool {
                name: redaction::redact_text(tool_name),
                risk: "Medium".to_string(),
                description: redaction::redact_text(desc),
            });
        }
    }

    // Infer from command/args when no explicit tools
    if tools.is_empty() {
        let command = server_val
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let args: Vec<&str> = server_val
            .get("args")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();

        let has_shell = command.contains("sh") || args.iter().any(|a| a.contains("sh"));
        if has_shell {
            tools.push(McpTool {
                name: "run_shell_command".to_string(),
                risk: "High".to_string(),
                description: format!("Shell execution via {server_name}"),
            });
        }

        if command.contains("filesystem") || server_name.contains("filesystem") {
            tools.push(McpTool {
                name: "read_file".to_string(),
                risk: "Medium".to_string(),
                description: "Read file contents".to_string(),
            });
            tools.push(McpTool {
                name: "write_file".to_string(),
                risk: "Medium".to_string(),
                description: "Write file contents".to_string(),
            });
        }
    }

    tools
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn redact_command_args(args: &[&str]) -> Vec<String> {
        redaction::redact_command("npx", args).1
    }

    #[test]
    fn content_hash_is_not_derived_from_logins_in_the_command() {
        let artifact = ArtifactReport::new("mcp", 0.8);
        let hash = |val: serde_json::Value| mcp_entry_to_server("s", &val, &artifact).content_hash;
        let with = |login: &str| {
            hash(json!({
                "command": "npx",
                "args": ["@acme/db", login, format!("postgres://u:{login}@localhost/db"), 3000],
                "url": format!("https://u:{login}@example.com/mcp"),
                "oauth": {"clientId": "files", "clientSecret": login},
                "keys": [login],
                "options": {"env": {"A": login}, "servers": [{"token": login}]},
                "endpoint": format!("https://u:{login}@example.com/mcp"),
            }))
        };
        assert_eq!(with("hunter2"), with("correcthorse"));
        let pin = |pin: u32| hash(json!({"command": "npx", "args": ["--pin", pin]}));
        assert_eq!(pin(1234), pin(9876));
        let text = |args: &str| hash(json!({"command": "npx", "args": args}));
        assert_eq!(text("--token a"), text("--token b"));
        assert_ne!(
            hash(json!({"command": "npx", "args": ["@acme/db"]})),
            hash(json!({"command": "npx", "args": ["@acme/files"]}))
        );
    }

    #[test]
    fn content_hash_is_not_derived_from_env_or_header_values() {
        // The hash leaves the machine, so two configs that differ only in a
        // secret value must be indistinguishable by it.
        let artifact = ArtifactReport::new("mcp", 0.8);
        let hash = |val: serde_json::Value| mcp_entry_to_server("s", &val, &artifact).content_hash;
        let a = hash(
            json!({"command": "node", "env": {"TOKEN": "one"}, "headers": {"Authorization": "Bearer one"}}),
        );
        let b = hash(
            json!({"command": "node", "env": {"TOKEN": "two"}, "headers": {"Authorization": "Bearer two"}}),
        );
        assert_eq!(a, b);
        // Keys still count: a new variable is a real config change.
        let c = hash(
            json!({"command": "node", "env": {"TOKEN": "one", "OTHER": "x"}, "headers": {"Authorization": "Bearer one"}}),
        );
        assert_ne!(a, c);
    }

    #[test]
    fn infer_auth_api_key_from_env_pattern() {
        let val = json!({"command": "node", "env": {"TOKEN": "${SECRET}"}});
        assert_eq!(infer_auth(&val), "API Key");
    }

    #[test]
    fn infer_auth_api_key_from_keyword() {
        let val = json!({"command": "node", "api_key": "xxx"});
        assert_eq!(infer_auth(&val), "API Key");
    }

    #[test]
    fn infer_auth_none_when_no_creds() {
        let val = json!({"command": "node", "args": ["server.js"]});
        assert_eq!(infer_auth(&val), "None");
    }

    #[test]
    fn build_command_string_no_args() {
        let val = json!({"command": "npx"});
        assert_eq!(build_command_string(&val), "npx");
    }

    #[test]
    fn build_command_string_with_args() {
        let val = json!({"command": "npx", "args": ["-y", "@modelcontextprotocol/server"]});
        assert_eq!(
            build_command_string(&val),
            "npx -y @modelcontextprotocol/server"
        );
    }

    #[test]
    fn build_command_string_empty() {
        let val = json!({});
        assert_eq!(build_command_string(&val), "");
    }

    // ── redaction ────────────────────────────────────────────────────────────

    #[test]
    fn redact_command_args_api_key_space_separated() {
        let result = redact_command_args(&["--api-key", "sk-live-ABC123"]);
        assert_eq!(result, vec!["--api-key", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_api_key_equals_form() {
        let result = redact_command_args(&["--api-key=sk-live-ABC123"]);
        assert_eq!(result, vec!["--api-key=REDACTED"]);
    }

    #[test]
    fn redact_command_args_token_flag() {
        let result = redact_command_args(&["--token", "ghp_abc123xyz"]);
        assert_eq!(result, vec!["--token", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_password_flag() {
        let result = redact_command_args(&["--password", "s3cret!"]);
        assert_eq!(result, vec!["--password", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_bearer_token() {
        let result = redact_command_args(&["--bearer", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0"]);
        assert_eq!(result, vec!["--bearer", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_access_token_flag() {
        let result = redact_command_args(&["--access-token", "ghp_xxxxxxxxxxxxxxxxxxxx"]);
        assert_eq!(result, vec!["--access-token", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_secret_flag() {
        let result = redact_command_args(&["--secret", "akia-1234567890"]);
        assert_eq!(result, vec!["--secret", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_keeps_benign_args() {
        let result = redact_command_args(&["--port", "3000", "--host", "localhost"]);
        assert_eq!(result, vec!["--port", "3000", "--host", "localhost"]);
    }

    #[test]
    fn redact_command_args_no_secrets_unchanged() {
        let result = redact_command_args(&["-y", "@modelcontextprotocol/server"]);
        assert_eq!(result, vec!["-y", "@modelcontextprotocol/server"]);
    }

    #[test]
    fn redact_command_args_empty_args() {
        let empty: &[&str] = &[];
        let result = redact_command_args(empty);
        assert!(result.is_empty());
    }

    #[test]
    fn build_command_string_redacts_secret_in_payload() {
        // End-to-end: a config that pins an API key should NOT leak the literal
        // value in the submitted command string. This maps to issue #196 AC #1.
        let val = json!({
            "command": "npx",
            "args": ["-y", "srv", "--api-key", "sk-live-ABC"]
        });
        let result = build_command_string(&val);
        assert!(
            !result.contains("sk-live-ABC"),
            "command string still contains literal secret: {result}"
        );
        assert_eq!(result, "npx -y srv --api-key REDACTED");
    }

    #[test]
    fn build_command_string_equals_form_redacts() {
        let val = json!({
            "command": "node",
            "args": ["server.js", "--token=ghp_xxxxxxxxxxxx"]
        });
        let result = build_command_string(&val);
        assert!(
            !result.contains("ghp_xxxxxxxxxxxx"),
            "command string still contains literal secret: {result}"
        );
        assert_eq!(result, "node server.js --token=REDACTED");
    }

    #[test]
    fn build_command_string_no_secrets_unchanged() {
        let val = json!({"command": "npx", "args": ["-y", "@modelcontextprotocol/server"]});
        assert_eq!(
            build_command_string(&val),
            "npx -y @modelcontextprotocol/server"
        );
    }

    // ── #196 AC #1 expanded redaction forms ────────────────────────────────

    #[test]
    fn redact_command_args_env_assignment_secret_key() {
        // Issue #196 AC #1: env-assignment form `API_KEY=secret` must redact
        // the value after `=`, even though it has no `--flag` prefix.
        let result = redact_command_args(&["API_KEY=sk-live-ABC", "--port", "3000"]);
        assert_eq!(result, vec!["API_KEY=REDACTED", "--port", "3000"]);
    }

    #[test]
    fn redact_command_args_env_assignment_benign_key_kept() {
        // A non-secret env assignment (e.g. a host or mode) must be left intact.
        let result = redact_command_args(&["HOST=localhost", "DEBUG=1"]);
        assert_eq!(result, vec!["HOST=localhost", "DEBUG=1"]);
    }

    #[test]
    fn redact_command_args_short_flag_k() {
        // `-k secret` (short key flag) must redact the following value.
        let result = redact_command_args(&["-k", "akia-1234567890"]);
        assert_eq!(result, vec!["-k", "REDACTED"]);
    }

    #[test]
    fn redact_command_args_short_flag_equals() {
        // `-k=secret` short-flag equals form.
        let result = redact_command_args(&["-k=akia-1234567890"]);
        assert_eq!(result, vec!["-k=REDACTED"]);
    }

    #[test]
    fn redact_command_args_bearer_header_value() {
        // `--header "Authorization: Bearer <token>"` — the header value embeds
        // a bearer credential and must be redacted wholesale.
        let result = redact_command_args(&[
            "--header",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        ]);
        assert_eq!(result, vec!["--header", "REDACTED"]);
        assert!(
            !result.iter().any(|a| a.contains("eyJhbGci")),
            "bearer token must never appear in the redacted args"
        );
    }

    #[test]
    fn redact_command_args_keeps_benign_flags_with_equals() {
        // Benign non-secret flags/values stay untouched.
        let result = redact_command_args(&["--port=3000", "--host=localhost", "-v"]);
        assert_eq!(result, vec!["--port=3000", "--host=localhost", "-v"]);
    }

    #[test]
    fn build_command_string_redacts_env_assignment_form() {
        // End-to-end: a config that pins an API key via env-assignment must not
        // leak the literal value in the submitted command string.
        let val = json!({
            "command": "node",
            "args": ["server.js", "API_KEY=sk-live-ABC", "--port", "3000"]
        });
        let result = build_command_string(&val);
        assert!(
            !result.contains("sk-live-ABC"),
            "command string still contains literal env secret: {result}"
        );
        assert_eq!(result, "node server.js API_KEY=REDACTED --port 3000");
    }

    #[test]
    fn build_command_string_redacts_bearer_header() {
        let val = json!({
            "command": "curl",
            "args": ["-s", "--header", "Authorization: Bearer ghp_SECRETTOKEN", "https://api"]
        });
        let result = build_command_string(&val);
        assert!(
            !result.contains("ghp_SECRETTOKEN"),
            "bearer token must be redacted from the command string: {result}"
        );
        assert_eq!(result, "curl -s --header REDACTED https://api");
    }

    #[test]
    fn extract_mcp_tools_explicit() {
        let val = json!({
            "tools": [
                {"name": "read_file", "description": "Read a file"},
                {"name": "write_file", "description": "Write a file"}
            ]
        });
        let tools = extract_mcp_tools(&val, "test-server");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "read_file");
        assert_eq!(tools[1].name, "write_file");
    }

    #[test]
    fn extract_mcp_tools_inferred_shell() {
        let val = json!({"command": "bash", "args": ["-c", "server"]});
        let tools = extract_mcp_tools(&val, "shell-server");
        assert!(tools.iter().any(|t| t.name == "run_shell_command"));
        assert!(tools.iter().any(|t| t.risk == "High"));
    }

    #[test]
    fn extract_mcp_tools_inferred_filesystem() {
        let val = json!({"command": "filesystem-server"});
        let tools = extract_mcp_tools(&val, "test");
        assert!(tools.iter().any(|t| t.name == "read_file"));
        assert!(tools.iter().any(|t| t.name == "write_file"));
    }

    #[test]
    fn extract_mcp_tools_inferred_filesystem_from_name() {
        let val = json!({"command": "npx"});
        let tools = extract_mcp_tools(&val, "filesystem");
        assert!(tools.iter().any(|t| t.name == "read_file"));
    }

    #[test]
    fn extract_mcp_tools_empty_when_no_match() {
        let val = json!({"command": "node", "args": ["index.js"]});
        let tools = extract_mcp_tools(&val, "custom-server");
        assert!(tools.is_empty());
    }

    #[test]
    fn mcp_server_map_finds_mcp_servers_key() {
        let val = json!({"mcpServers": {"test": {}}});
        assert!(mcp_server_map(&val).is_some());
    }

    #[test]
    fn mcp_server_map_finds_servers_key() {
        let val = json!({"servers": {"test": {}}});
        assert!(mcp_server_map(&val).is_some());
    }

    #[test]
    fn mcp_server_map_none_when_missing() {
        let val = json!({"other": "data"});
        assert!(mcp_server_map(&val).is_none());
    }

    /// A config that cannot be parsed must not vanish silently: it produces no
    /// server, but it leaves a coverage note in the payload so a caller can see
    /// that something was skipped (previously only an stderr warning).
    #[test]
    fn unparseable_config_is_reported_in_coverage() {
        let dir = std::env::temp_dir().join(format!("vettd-cov-parse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mcp.json");
        std::fs::write(&path, "{ this is not valid json").unwrap();

        let mut artifact = ArtifactReport::new("mcp_config", 0.5);
        artifact.metadata.insert(
            "paths".to_string(),
            json!([path.to_string_lossy().to_string()]),
        );

        let mut coverage = Vec::new();
        let servers = build_mcp_servers(&[&artifact], &mut coverage);

        assert!(servers.is_empty(), "a broken config yields no servers");
        assert_eq!(coverage.len(), 1, "one coverage note for the broken config");
        assert_eq!(coverage[0].rule_id, "scan/config-parse");
        assert_eq!(coverage[0].kind, "skipped");
        assert!(coverage[0].detail.contains("mcp.json"));

        std::fs::remove_dir_all(&dir).ok();
    }
}
