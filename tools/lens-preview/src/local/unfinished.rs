//! What agents left unfinished on this machine, for the page `--open` saves:
//! sessions that stopped before their turn was over and nobody went back to,
//! and files a session edited that git says are still uncommitted.
//!
//! The logs say who edited what and how a session's last turn ended. Only git
//! knows whether an edit was committed since, so it is asked, read-only.

use super::{Found, Zone, DAY, HISTORY_DAYS};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// A session used within this many seconds may still be going.
const QUIET: i64 = 12 * 3600;

/// How a session's own thread was left, by the end of its log.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Left {
    /// Its last turn was over, or the person stopped it.
    #[default]
    Done,
    /// A plan limit turned its last request away.
    Limit,
    /// It asked the person something and got no answer.
    Question,
    /// It ended in the middle of a turn: closed, crashed or failed.
    Cut,
}

/// What a session's logs say about where it worked and how it was left.
#[derive(Default)]
pub(crate) struct Trace {
    pub(crate) cwd: Option<String>,
    pub(crate) branch: Option<String>,
    /// When its own thread first and last did something (Unix seconds).
    pub(crate) first: i64,
    pub(crate) last: i64,
    pub(crate) left: Left,
    /// Files it or its subagents edited, and when each was last edited.
    pub(crate) edited: HashMap<PathBuf, i64>,
}

impl Trace {
    /// Notes that its own thread did something.
    pub(crate) fn used(&mut self, ts: i64) {
        if self.last == 0 || ts < self.first {
            self.first = ts;
        }
        self.last = ts.max(self.last);
    }

    /// Notes an edit. A relative path is from the folder the session is in.
    pub(crate) fn edit(&mut self, file: impl AsRef<Path>, ts: i64) {
        let from = Path::new(self.cwd.as_deref().unwrap_or_default());
        let file = tidy(&from.join(file));
        if file.is_absolute() {
            let at = self.edited.entry(file).or_insert(ts);
            *at = ts.max(*at);
        }
    }

    /// Adds another file of the same session: its later one says how it was
    /// left. A subagent's file has no `last`, so it only adds edits.
    pub(crate) fn absorb(&mut self, other: Trace) {
        if other.last > 0 {
            self.first = match self.last {
                0 => other.first,
                _ => other.first.min(self.first),
            };
        }
        if other.last > self.last {
            self.last = other.last;
            self.left = other.left;
            self.cwd = other.cwd.or(self.cwd.take());
            self.branch = other.branch.or(self.branch.take());
        }
        for (file, ts) in other.edited {
            let at = self.edited.entry(file).or_insert(ts);
            *at = ts.max(*at);
        }
    }
}

/// The path without `.` and `..`, by its spelling alone. Windows logs spell
/// one drive as `C:`, `c:` and `\\?\C:`.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    out.push(format!("{}:", d.to_ascii_uppercase() as char));
                }
                _ => out.push(p.as_os_str()),
            },
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The files a patch names. Codex sends a patch as plain text, or inside JSON
/// or code, where a line break is written `\n` and a backslash twice.
pub(crate) fn patched(text: &str) -> Vec<PathBuf> {
    if !text.contains("*** Begin Patch") {
        return Vec::new();
    }
    if let Ok(value @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str(text) {
        // A command can name the folder it runs in.
        let from = value.get("workdir").and_then(Value::as_str);
        let from = Path::new(from.unwrap_or_default());
        return patched_in(&value).iter().map(|f| from.join(f)).collect();
    }
    let plain = text.contains("*** Begin Patch\n") || text.contains("*** Begin Patch\r\n");
    let mut files = Vec::new();
    for mark in ["Update File", "Add File", "Delete File", "Move to"] {
        for (at, found) in text.match_indices(&format!("*** {mark}: ")) {
            let mut name = String::new();
            let mut rest = text[at + found.len()..].chars();
            while let Some(c) = rest.next() {
                match c {
                    '\n' | '\r' => break,
                    '"' | '`' | '\'' if !plain => break,
                    '\\' if !plain => match rest.next() {
                        Some('n' | 'r') | None => break,
                        Some(c) => name.push(c),
                    },
                    c => name.push(c),
                }
            }
            files.push(name.trim_end().into());
        }
    }
    files
}

fn patched_in(value: &Value) -> Vec<PathBuf> {
    match value {
        Value::String(s) => patched(s),
        Value::Array(items) => items.iter().flat_map(patched_in).collect(),
        Value::Object(map) => map.values().flat_map(patched_in).collect(),
        _ => Vec::new(),
    }
}

/// Runs git to read only: it takes no lock, starts no monitor, has Git LFS
/// store nothing and, in a partial clone, may not fetch what is missing. None
/// if git fails.
fn git(root: &Path, args: &[&str]) -> std::io::Result<Option<String>> {
    let out = Command::new("git")
        .args(["--no-optional-locks", "--literal-pathspecs"])
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        .args(["-c", "filter.lfs.process=", "-c", "filter.lfs.clean="])
        .args(["-c", "filter.lfs.required=false"])
        .args(["-c", "protocol.allow=never", "-C"])
        .arg(root)
        .args(args)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(out.status.success().then_some(text))
}

/// The repository or worktree a path is in, by the nearest `.git` above it.
fn root_of(path: &Path) -> Option<PathBuf> {
    let mut above = path.ancestors().skip(1);
    above
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Names git is given at once, so its command line fits on Windows.
const AT_ONCE: usize = 100;

/// Which of a repository's files, each with the time of its last edit, git
/// says are uncommitted. A file committed since that edit was changed again
/// by something else, so it isn't one. None if git can't read the repository.
fn uncommitted(root: &Path, files: &[(String, i64)]) -> std::io::Result<Option<HashSet<String>>> {
    let mut left = HashSet::new();
    for some in files.chunks(AT_ONCE) {
        let mut args = vec!["status", "--porcelain", "-z", "--no-renames"];
        args.extend(["--untracked-files=all", "--"]);
        args.extend(some.iter().map(|(name, _)| name.as_str()));
        let Some(status) = git(root, &args)? else {
            return Ok(None);
        };
        // Each entry is two letters, a space and the path.
        let changed: HashSet<&str> = status.split('\0').filter_map(|e| e.get(3..)).collect();
        // A folder now where the file was gives names nobody asked about.
        let some = some.iter().filter(|(name, _)| changed.contains(&name[..]));
        let some: Vec<&(String, i64)> = some.collect();
        let Some(oldest) = some.iter().map(|f| f.1).min() else {
            continue;
        };
        let since = format!("--since={oldest}");
        let mut args = vec!["log", "-z", "--format=@%ct", "--name-only", &since, "--"];
        args.extend(some.iter().map(|(name, _)| name.as_str()));
        let log = match git(root, &args)? {
            Some(log) => log,
            // It fails where there is no commit yet: then none came since.
            None if git(root, &["rev-parse", "--verify", "-q", "HEAD"])?.is_none() => String::new(),
            None => return Ok(None),
        };
        let mut committed: HashMap<&str, i64> = HashMap::new();
        let mut at = 0;
        for entry in log.split('\0') {
            match entry.strip_prefix('@').and_then(|t| t.parse().ok()) {
                Some(ts) => at = ts,
                None => {
                    committed
                        .entry(entry.trim_start_matches('\n'))
                        .or_insert(at);
                }
            }
        }
        let open = some
            .iter()
            .filter(|(name, edited)| committed.get(&name[..]).is_none_or(|at| at < edited));
        left.extend(open.map(|(name, _)| name.clone()));
    }
    Ok(Some(left))
}

/// Repositories asked about at the same time.
const SIDE_BY_SIDE: usize = 8;

/// How many files of each session are uncommitted, by its place in `traces`,
/// for those `wanted`. A file is the session's that edited it last; a fork
/// holds its source's edits too, and then it is the one used last. Also how
/// many repositories git couldn't read, None when there is no git to ask.
fn uncommitted_files(
    traces: &[&Trace],
    wanted: impl Fn(&Trace) -> bool,
) -> (HashMap<usize, usize>, Option<usize>) {
    let mut owner: HashMap<&PathBuf, (i64, i64, usize)> = HashMap::new();
    for (i, t) in traces.iter().enumerate() {
        for (file, &ts) in &t.edited {
            let last = owner.entry(file).or_insert((ts, t.last, i));
            *last = (ts, t.last, i).max(*last);
        }
    }
    let mut repositories: HashMap<PathBuf, Vec<(String, i64, usize)>> = HashMap::new();
    for (file, (ts, _, i)) in owner {
        if !wanted(traces[i]) {
            continue;
        }
        let Some(root) = root_of(file) else { continue };
        let name = file.strip_prefix(&root).unwrap_or(file);
        // As git spells it, on every system.
        let parts = name.iter().map(|part| part.to_string_lossy());
        let name = parts.collect::<Vec<_>>().join("/");
        repositories.entry(root).or_default().push((name, ts, i));
    }
    let queue = Mutex::new(repositories.into_iter());
    let ask = || {
        let mut answers = Vec::new();
        loop {
            let next = queue.lock().unwrap().next();
            let Some((root, files)) = next else {
                return answers;
            };
            let named: Vec<(String, i64)> = files.iter().map(|f| (f.0.clone(), f.1)).collect();
            answers.push((uncommitted(&root, &named), files));
        }
    };
    let answers: Vec<_> = std::thread::scope(|scope| {
        let askers: Vec<_> = (0..SIDE_BY_SIDE).map(|_| scope.spawn(ask)).collect();
        let done = askers.into_iter().flat_map(|a| a.join().unwrap());
        done.collect()
    });
    let (mut counts, mut unread) = (HashMap::new(), 0);
    for (answer, files) in answers {
        match answer {
            Ok(Some(left)) => {
                for (_, _, i) in files.iter().filter(|f| left.contains(&f.0)) {
                    *counts.entry(*i).or_insert(0) += 1;
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return (HashMap::new(), None),
            Ok(None) | Err(_) => unread += 1,
        }
    }
    (counts, Some(unread))
}

/// Branches many sessions share, so a later one on it needn't be the same work.
const SHARED: [&str; 6] = ["", "HEAD", "main", "master", "trunk", "develop"];
/// Nor need it be on a branch this many sessions used.
const MANY: usize = 4;

/// Whether a later session took over where this one stopped: started after
/// it, in the same repository, on the same branch of its own.
fn went_on(t: &Trace, traces: &[&Trace]) -> bool {
    let place = |t: &Trace| root_of(&Path::new(t.cwd.as_deref()?).join("x"));
    let branch = t.branch.as_deref().unwrap_or_default();
    if SHARED.contains(&branch) {
        return false;
    }
    let Some(here) = place(t) else { return false };
    let on_it = traces
        .iter()
        .filter(|o| o.last > 0 && o.branch.as_deref() == Some(branch));
    let on_it: Vec<_> = on_it.filter(|o| place(o).as_ref() == Some(&here)).collect();
    on_it.len() < MANY && on_it.iter().any(|o| o.first >= t.last && o.last > t.last)
}

/// The list for the page, newest first: the sessions of the last 28 days that
/// have been quiet for 12 hours and left something unfinished. It names them,
/// so it goes in no export.
pub(crate) fn list(found: &Found, now: i64, zone: &Zone) -> Value {
    let mut keys: Vec<&(&str, String)> = found.traces.keys().collect();
    keys.sort_unstable();
    let traces: Vec<&Trace> = keys.iter().map(|k| &found.traces[*k]).collect();
    let recent = |t: &Trace| (now - HISTORY_DAYS * DAY..=now - QUIET).contains(&t.last);
    let (files, unread) = uncommitted_files(&traces, recent);
    let mut checked = 0;
    let mut sessions: Vec<(i64, Value)> = Vec::new();
    for (i, (&(agent, id), t)) in keys.iter().zip(&traces).enumerate() {
        if !recent(t) {
            continue;
        }
        checked += 1;
        let files = files.get(&i).copied().unwrap_or(0);
        let left = match t.left {
            Left::Done => None,
            // Its folder or worktree was removed, so the work was let go.
            _ if t.cwd.as_ref().is_some_and(|d| !Path::new(d).exists()) => None,
            _ if went_on(t, &traces) => None,
            Left::Limit => Some("limit"),
            Left::Question => Some("question"),
            Left::Cut => Some("cut"),
        };
        if left.is_none() && files == 0 {
            continue;
        }
        let meta = found.sessions.get(&(*agent, id.clone()));
        let mine = || {
            found
                .requests
                .iter()
                .filter(|r| r.agent == *agent && r.session == *id)
        };
        let priced = mine().filter_map(|r| r.cost);
        sessions.push((
            t.last,
            json!({
                "agent": agent,
                "id": id,
                "title": meta.and_then(|m| m.title.as_deref()),
                "workspace": meta.and_then(|m| m.workspace.as_deref()),
                "date": super::date(zone.day(t.last) as u32),
                "left": left,
                "files": files,
                "reqs": mine().count(),
                "unpriced": mine().filter(|r| r.cost.is_none()).count(),
                "incomplete": meta.is_some_and(|m| m.partial),
                "cents": priced.map(|c| c.iter().sum::<f64>()).sum::<f64>(),
            }),
        ));
    }
    sessions.sort_by_key(|s| std::cmp::Reverse(s.0));
    json!({
        "days": HISTORY_DAYS,
        "checked": checked,
        "unread_repositories": unread,
        "sessions": sessions.into_iter().map(|s| s.1).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_names_its_files_however_it_is_wrapped() {
        let patch = "*** Begin Patch\n*** Update File: src/a b.rs\n@@\n+it's\n*** Move to: src/c.rs\n*** Add File: d.rs\n*** End Patch";
        let names = |text: &str| {
            let mut files = patched(text);
            files.sort();
            files
        };
        let want = ["d.rs", "src/a b.rs", "src/c.rs"].map(PathBuf::from);
        assert_eq!(names(patch), want);
        let json = json!({"command": ["apply_patch", patch]}).to_string();
        assert_eq!(names(&json), want);
        let elsewhere = json!({"cmd": patch, "workdir": "sub"}).to_string();
        let want = want.map(|f| Path::new("sub").join(f));
        assert_eq!(names(&elsewhere), want);
        // Inside code, `\n` ends a line and `\\` is one backslash, so a
        // Windows folder called `new` doesn't end the name.
        let code = r#"apply_patch("*** Begin Patch\n*** Update File: C:\\new\\a.rs\n@@\n")"#;
        assert_eq!(patched(code), [PathBuf::from(r"C:\new\a.rs")]);
        let windows = "*** Begin Patch\n*** Update File: C:\\new\\a.rs\n";
        assert_eq!(patched(windows), [PathBuf::from(r"C:\new\a.rs")]);
        // Talk of a patch, without one, names nothing.
        assert!(patched("grep '*** Update File: x'").is_empty());
    }

    #[test]
    fn an_edit_is_placed_from_the_session_folder() {
        let root = if cfg!(windows) { "c:\\w" } else { "/w" };
        let mut t = Trace {
            cwd: Some(root.into()),
            ..Trace::default()
        };
        t.edit("./src/../a.rs", 5);
        t.edit("a.rs", 3);
        let want = tidy(&Path::new(root).join("a.rs"));
        assert_eq!(t.edited, HashMap::from([(want, 5)]));
        // With no folder to start from, a relative path is nowhere.
        let mut lost = Trace::default();
        lost.edit("a.rs", 5);
        assert!(lost.edited.is_empty());
    }
}
