//! Which folders a session worked in, for sorting its spend into projects.
//! It takes the paths of files and folders out of tool calls, and nothing
//! else that was written.

use super::{intern, text_at, Value};
use crate::projects::repo_of;

/// Files read or changed one after another in one folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Touch {
    pub(crate) ts: i64,
    /// The folder the session was in.
    pub(crate) from: &'static str,
    /// The files' folder, which may be relative to that.
    pub(crate) dir: &'static str,
    pub(crate) wrote: bool,
    pub(crate) times: u32,
}

#[derive(Clone, Default)]
pub(crate) struct Trace {
    pub(crate) touches: Vec<Touch>,
    /// Repos its pull requests went to, as `owner/name`.
    pub(crate) pulls: Vec<&'static str>,
    /// Folders Codex was opened in and the repo it saw there.
    pub(crate) origins: Vec<(&'static str, &'static str)>,
}

impl Trace {
    pub(super) fn extend(&mut self, more: Trace) {
        self.touches.extend(more.touches);
        self.pulls.extend(more.pulls);
        self.origins.extend(more.origins);
    }

    fn touch(&mut self, ts: i64, from: &'static str, dir: &str, wrote: bool) {
        if let Some(last) = self.touches.last_mut() {
            if (last.from, last.dir, last.wrote) == (from, dir, wrote) {
                last.times += 1;
                return;
            }
        }
        self.touches.push(Touch {
            ts,
            from,
            dir: intern(dir),
            wrote,
            times: 1,
        });
    }

    fn file(&mut self, ts: i64, from: &'static str, path: &str, wrote: bool) {
        let dir = path.rfind(['/', '\\']).map_or("", |at| &path[..=at]);
        self.touch(ts, from, dir, wrote);
    }

    /// One of Claude Code's tool calls.
    pub(super) fn claude_call(&mut self, ts: i64, from: &'static str, block: &Value) {
        let (Some(name), Some(input)) = (text_at(block, "name"), block.get("input")) else {
            return;
        };
        let file = text_at(input, "file_path").or_else(|| text_at(input, "notebook_path"));
        if let Some(path) = file {
            let wrote = ["Edit", "MultiEdit", "Write", "NotebookEdit"].contains(&name);
            self.file(ts, from, path, wrote);
        } else if name == "Bash" || name == "PowerShell" {
            if let Some(dir) = text_at(input, "command").and_then(starts_in) {
                self.touch(ts, from, dir, false);
            }
        }
    }

    /// A pull request that Claude Code noted.
    pub(super) fn pull(&mut self, line: &Value) {
        let named = text_at(line, "prRepository").map(str::to_string);
        let named = named.filter(|r| r.split('/').filter(|s| !s.is_empty()).count() == 2);
        let address = text_at(line, "prUrl").and_then(|url| url.split_once("/pull/"));
        let repo = named.or_else(|| repo_of(address?.0));
        self.pulls.extend(repo.as_deref().map(intern));
    }

    /// One of Codex's tool calls. What it is given is JSON, a bare patch, or
    /// a small script that calls tools.
    pub(super) fn codex_call(&mut self, ts: i64, from: &'static str, call: &Value) {
        let given = ["arguments", "input", "action"];
        let Some(given) = given
            .iter()
            .find_map(|k| call.get(k).filter(|v| !v.is_null()))
        else {
            return;
        };
        let inside = given
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok());
        let given = inside.as_ref().unwrap_or(given);
        let (dir, files) = if let Some(text) = given.as_str() {
            match text_at(call, "name") {
                Some("apply_patch") => (None, patched(text)),
                _ => (quoted_after(text, "workdir"), patched_in_script(text)),
            }
        } else {
            let command = given.get("cmd").or_else(|| given.get("command"));
            let command = command.and_then(|c| c.as_array().map_or(Some(c), |c| c.last()));
            let command = command.and_then(Value::as_str).unwrap_or_default();
            let dir = ["workdir", "working_directory"]
                .iter()
                .find_map(|k| text_at(given, k))
                .or_else(|| starts_in(command))
                .map(str::to_string);
            let patches = ["input", "patch"].iter().filter_map(|k| text_at(given, k));
            (dir, patches.chain([command]).flat_map(patched).collect())
        };
        // A patch's paths start from the folder the call works in.
        let at = dir.as_deref().map_or(from, |d| match absolute(d) {
            true => intern(d),
            false => from,
        });
        for file in files {
            match absolute(&file) || at == from {
                true => self.file(ts, from, &file, true),
                false => self.file(ts, from, &format!("{at}/{file}"), true),
            }
        }
        if let Some(dir) = dir {
            self.touch(ts, from, &dir, false);
        }
    }
}

fn absolute(path: &str) -> bool {
    path.starts_with(['/', '\\', '~']) || path.as_bytes().get(1) == Some(&b':')
}

/// The folder a command starts in, when it opens with `cd <folder>` or
/// `git -C <folder>`.
fn starts_in(command: &str) -> Option<&str> {
    let after = |text, word: &str| -> Option<&str> {
        let text: &str = text;
        let head = text.get(..word.len())?;
        let rest = &text[word.len()..];
        (head.eq_ignore_ascii_case(word) && rest.starts_with(char::is_whitespace))
            .then(|| rest.trim_start())
    };
    let command = command.trim_start();
    let git = after(command, "git").and_then(|rest| after(rest, "-C"));
    let cd = ["cd", "pushd", "Set-Location"];
    let cd = cd.iter().find_map(|word| after(command, word));
    let cd = cd.map(|rest| after(rest, "/d").unwrap_or(rest));
    let (dir, rest) = first_word(git.or(cd)?)?;
    let rest = rest.trim_start_matches([' ', '\t', '\r']);
    let ends = rest.is_empty() || rest.starts_with([';', '\n']) || rest.starts_with("&&");
    (git.is_some() || ends).then_some(dir)
}

/// A shell's first word, without its quotes. None when the shell would put
/// something else in its place.
fn first_word(text: &str) -> Option<(&str, &str)> {
    let (word, rest) = match text.chars().next()? {
        quote @ ('"' | '\'') => text[1..].split_once(quote)?,
        _ => {
            let end = text.find(|c: char| c.is_whitespace() || ";&|\"'".contains(c));
            text.split_at(end.unwrap_or(text.len()))
        }
    };
    let filled = word.contains(['$', '`']) && !text.starts_with('\'');
    (!word.is_empty() && !filled).then_some((word, rest))
}

const CHANGES: [&str; 3] = ["*** Add File: ", "*** Update File: ", "*** Delete File: "];

/// The files a patch changes.
fn patched(patch: &str) -> Vec<String> {
    let file = |line: &str| {
        let path = CHANGES.iter().find_map(|c| line.strip_prefix(c))?;
        Some(path.trim().to_string()).filter(|p| !p.is_empty())
    };
    patch.lines().filter_map(file).collect()
}

/// The same for a patch in a script's text, where `\\` is a backslash and any
/// other escape ends the line.
fn patched_in_script(script: &str) -> Vec<String> {
    let mut files = Vec::new();
    for change in CHANGES {
        for (at, _) in script.match_indices(change) {
            let mut path = String::new();
            let mut rest = script[at + change.len()..].chars().peekable();
            while let Some(c) = rest.next() {
                match (c, rest.peek()) {
                    ('\r' | '\n', _) | ('\\', Some('n' | 'r' | '"' | '\'' | '`') | None) => break,
                    ('\\', Some('\\')) => {
                        rest.next();
                        path.push('\\');
                    }
                    _ => path.push(c),
                }
            }
            files.extend(Some(path.trim().to_string()).filter(|p| !p.is_empty()));
        }
    }
    files
}

/// The text in quotes after `name:` in a script.
fn quoted_after(script: &str, name: &str) -> Option<String> {
    let rest = script[script.find(name)? + name.len()..].trim_start_matches(['"', '\'']);
    let mut rest = rest.trim_start().strip_prefix(':')?.trim_start().chars();
    let quote = rest.next().filter(|c| matches!(c, '"' | '\''))?;
    let mut text = String::new();
    while let Some(c) = rest.next() {
        match c {
            '\n' => return None,
            '\\' => text.extend(rest.next()),
            _ if c == quote => return Some(text),
            _ => text.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn codex(call: Value) -> Vec<(&'static str, bool)> {
        let mut trace = Trace::default();
        trace.codex_call(1, r"C:\home", &call);
        trace.touches.iter().map(|t| (t.dir, t.wrote)).collect()
    }

    #[test]
    fn a_commands_folder_is_read_only_when_it_is_plain() {
        for (command, dir) in [
            ("cd /a/b && ls", Some("/a/b")),
            (r#"cd "/c/My Code/x" && ls"#, Some("/c/My Code/x")),
            (r"cd /d C:\x", Some(r"C:\x")),
            (r"Set-Location 'C:\x y'; ls", Some(r"C:\x y")),
            ("git -C ../x status", Some("../x")),
            ("cd $HOME && ls", None),
            ("cd x | y", None),
            ("cdx /a", None),
            ("é", None),
            ("ls /a", None),
        ] {
            assert_eq!(starts_in(command), dir, "{command}");
        }
    }

    // Codex has had four ways to say which files it changes.
    #[test]
    fn every_kind_of_codex_call_gives_its_folders() {
        let patch = "*** Begin Patch\n*** Update File: C:\\p\\src\\a.ts\n+text\n*** End Patch";
        let call = json!({"name": "apply_patch", "input": patch});
        assert_eq!(codex(call), [(r"C:\p\src\", true)]);
        let script = format!(
            r#"await tools.exec({{cmd:"ls", workdir:"C:\\p"}}); await tools.apply_patch({})"#,
            json!(patch)
        );
        let call = json!({"name": "exec", "input": script});
        assert_eq!(codex(call), [(r"C:\p\src\", true), (r"C:\p", false)]);
        let given = json!({"command": ["bash", "-lc", "apply_patch <<E\n*** Add File: src/n.ts\nE"], "workdir": "C:\\p"});
        let call = json!({"name": "shell", "arguments": given.to_string()});
        assert_eq!(codex(call), [(r"C:\p/src/", true), (r"C:\p", false)]);
        let call = json!({"action": {"command": ["ls"], "working_directory": "/w"}});
        assert_eq!(codex(call), [("/w", false)]);
    }
}
