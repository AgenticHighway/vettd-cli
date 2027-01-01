//! The logs behind the live page (`--live`). Every file is read once, newest
//! first. After that Lens looks at sizes and times, and reads only what a
//! file has gained since.
//!
//! What is kept of each file is what its own read found. The figures come
//! from joining all of them the way `--json --history` does, so the two
//! can't tell different stories about the same logs.

use super::{
    assemble_named, claude, codex, gather_with, is_packed, left_out_export, lines_of, new_lines,
    scan_files, session_json, skipped_export, unix_now, whole_lines, Found, Lines, Roots, Whole,
    Zone,
};
use crate::fixture::Session;
use crate::projects::Budgets;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Files written to this lately are looked at on every check, the rest only
/// when all folders are walked.
const LATELY: Duration = Duration::from_secs(2 * 3600);
/// A log that ends in half a line this long after it was written to isn't
/// being written any more: then the half counts as it does in `--json`.
const SETTLED: Duration = Duration::from_secs(2);
/// The shortest time between two walks. A walk is where a new file, a removed
/// one, or an old one that goes on is found.
const WALK_EVERY: Duration = Duration::from_secs(2);
/// Walking takes at most this share of the time: 1 part in 20.
const WALK_SHARE: u32 = 20;
/// How much is read before the caller hears how far the read is.
const CHUNK_BYTES: u64 = 48 << 20;
const CHUNK_FILES: usize = 200;

/// A file's size and time when it was last read.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn age(&self) -> Option<Duration> {
        self.modified?.elapsed().ok()
    }
}

struct Kept<T> {
    /// None until it is read, and when it couldn't be, so it is tried again.
    seen: Option<Stamp>,
    created: Option<SystemTime>,
    /// Set when it was written to lately.
    busy: bool,
    reader: Option<T>,
    /// Where the next read goes on. None when it can only start over.
    whole: Option<Whole>,
    /// Its size at the last look, and since when it has been that.
    len: Option<(u64, Instant)>,
    /// How it was when it couldn't be read, and its figures say so.
    failed: Option<Stamp>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Kept {
            seen: None,
            created: None,
            busy: false,
            reader: None,
            whole: None,
            len: None,
            failed: None,
        }
    }
}

/// What a look at a file calls for.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Nothing,
    GoOn,
    StartOver,
}

impl<T> Kept<T> {
    /// What to do about the file, how it is now, and whether half a line at its
    /// end is there to stay. Windows can be late to say when a file that stays
    /// open was written to, so its size must have stood still for `quiet` too.
    fn look(&mut self, path: &Path, quiet: Duration) -> (Next, Stamp, bool) {
        let meta = std::fs::metadata(path);
        let stamp = Stamp {
            len: meta.as_ref().map_or(0, |m| m.len()),
            modified: meta.as_ref().ok().and_then(|m| m.modified().ok()),
        };
        self.created = meta.ok().and_then(|m| m.created().ok());
        // A time in the future counts as just now.
        self.busy = stamp.modified.is_some() && stamp.age().is_none_or(|age| age < LATELY);
        let still = match self.len {
            Some((len, since)) if len == stamp.len => since.elapsed() >= quiet,
            before => {
                self.len = Some((stamp.len, Instant::now()));
                before.is_none() || quiet.is_zero()
            }
        };
        let settled = still && stamp.age().is_none_or(|age| age >= SETTLED);
        let next = match (self.seen, self.whole) {
            (Some(seen), whole) if seen == stamp => half_line(whole, settled),
            (Some(seen), Some(_)) if stamp.len >= seen.len => Next::GoOn,
            _ => Next::StartOver,
        };
        (next, stamp, settled)
    }

    /// Its reader took in what the file gained.
    fn went_on(&mut self, stamp: Stamp, whole: Option<Whole>, settled: bool) -> Next {
        (self.seen, self.whole) = (Some(stamp), whole);
        half_line(whole, settled)
    }

    /// Takes in a read from the start. One that fails right after one that
    /// didn't, as while another program holds the file, changes nothing yet:
    /// else its sessions would vanish from the page and come back. True when
    /// the figures may have changed.
    fn keep(&mut self, stamp: Stamp, read: Fresh<T>) -> bool {
        if !read.complete {
            let held = self.seen.take().is_some() && self.reader.is_some();
            if held || self.failed == Some(stamp) {
                self.whole = None;
                return false;
            }
        }
        self.seen = read.complete.then_some(stamp);
        self.failed = (!read.complete).then_some(stamp);
        self.reader = Some(read.reader);
        self.whole = read.whole;
        true
    }
}

/// Half a line that is there to stay counts, which takes a read of all.
fn half_line(whole: Option<Whole>, settled: bool) -> Next {
    match whole {
        Some(whole) if whole.rest && settled => Next::StartOver,
        _ => Next::Nothing,
    }
}

/// A file read from its start.
struct Fresh<T> {
    reader: T,
    whole: Option<Whole>,
    /// Whether it could be opened and read to its end.
    complete: bool,
}

impl<T> Fresh<T> {
    /// Reads a file's whole lines, or, if it ends in half a line that is there
    /// to stay, all of it.
    fn read(settled: bool, read: impl Fn(bool) -> Self) -> Self {
        let fresh = read(true);
        match half_line(fresh.whole, settled) {
            Next::StartOver => read(false),
            _ => fresh,
        }
    }
}

fn read_claude(log: &claude::Log, known: &HashSet<String>, whole: bool) -> Fresh<claude::Reader> {
    let (path, folder, subagent) = log;
    let mut lines = match whole {
        true => whole_lines(path, None),
        false => lines_of(path),
    };
    let mut reader = claude::Reader::new(folder, *subagent, 0);
    reader.go_on(&mut lines, known);
    Fresh {
        reader,
        whole: lines.whole,
        complete: !lines.unopened && !lines.cut,
    }
}

fn read_codex(path: &Path, whole: bool) -> Fresh<codex::Reader> {
    read_twice(path, |limit| match whole {
        true => whole_lines(path, limit),
        false => lines_of(path),
    })
}

/// A Codex log takes two passes, each over what `open` gives.
fn read_twice(path: &Path, open: impl Fn(Option<u64>) -> Lines) -> Fresh<codex::Reader> {
    let mut head = open(None);
    let mut reader = codex::Reader::new(path, &mut head);
    // The log can grow between the two passes: both read the same lines.
    let end = |lines: &Lines| lines.whole.map(|whole| whole.end);
    let mut lines = open(end(&head));
    reader.go_on(&mut lines);
    // A compressed log that is damaged stays so until it changes.
    let read = |l: &Lines| !l.unopened && (!l.cut || is_packed(path));
    Fresh {
        reader,
        whole: head.whole,
        // Another program can take the log between the two, or write it anew.
        complete: read(&head) && read(&lines) && end(&head) == end(&lines),
    }
}

/// A file to read from its start, how it was when looked at, and whether half
/// a line at its end is there to stay.
enum Job {
    Claude(claude::Log, Stamp, bool),
    Codex(PathBuf, Stamp, bool),
}

impl Job {
    fn path(&self) -> &Path {
        match self {
            Job::Claude(log, ..) => &log.0,
            Job::Codex(path, ..) => path,
        }
    }

    fn stamp(&self) -> Stamp {
        match self {
            Job::Claude(_, stamp, _) | Job::Codex(_, stamp, _) => *stamp,
        }
    }
}

enum Done {
    Claude(Box<Fresh<claude::Reader>>),
    Codex(Box<Fresh<codex::Reader>>),
}

pub(crate) struct Live {
    roots: Roots,
    claude: HashMap<PathBuf, Kept<claude::Reader>>,
    codex: HashMap<PathBuf, Kept<codex::Reader>>,
    /// As the last walk found them, in the order they are joined in.
    claude_logs: Vec<claude::Log>,
    codex_logs: Vec<PathBuf>,
    /// Claude sessions with a file of their own.
    known: HashSet<String>,
    /// Codex files of a kind Lens doesn't know.
    unknown: usize,
    /// Files to read from their start, the newest last.
    queue: Vec<Job>,
    /// When the next walk is due.
    walk_at: Option<Instant>,
    /// How long a log's size stands still before half a line at its end counts.
    quiet: Duration,
    /// Whether the figures may have changed since they were last added up.
    changed: bool,
    /// A number for each session, the same for as long as Lens runs.
    numbers: HashMap<(&'static str, String), usize>,
    budgets: Budgets,
}

impl Live {
    /// The logs where the environment says they are.
    pub(crate) fn here() -> Self {
        Self::under(Roots::from_env(None), Budgets::here())
    }

    pub(crate) fn under(roots: Roots, budgets: Budgets) -> Self {
        Live {
            // The page shows no plan windows, which is all the relay gives.
            roots: Roots {
                relay: None,
                ..roots
            },
            claude: HashMap::new(),
            codex: HashMap::new(),
            claude_logs: Vec::new(),
            codex_logs: Vec::new(),
            known: HashSet::new(),
            unknown: 0,
            queue: Vec::new(),
            walk_at: None,
            quiet: SETTLED,
            changed: true,
            numbers: HashMap::new(),
            budgets,
        }
    }

    /// Looks for what changed since the last check, and reads what files
    /// gained. Files to read from their start wait for `read_next`.
    pub(crate) fn check(&mut self) {
        let began = Instant::now();
        let walk = self.walk_at.is_none_or(|at| began >= at);
        if walk {
            self.changed |= self.walk();
        }
        let mut queue = Vec::new();
        for log in &self.claude_logs {
            let kept = self.claude.get_mut(&log.0).unwrap();
            if !walk && !kept.busy {
                continue;
            }
            let (mut next, stamp, settled) = kept.look(&log.0, self.quiet);
            if let (Next::GoOn, Some(reader), Some(whole)) = (&next, &mut kept.reader, kept.whole) {
                next = Next::StartOver;
                if let Some(mut lines) = new_lines(&log.0, whole) {
                    reader.go_on(&mut lines, &self.known);
                    if !lines.cut {
                        next = kept.went_on(stamp, lines.whole, settled);
                    }
                }
                self.changed = true;
            }
            if next != Next::Nothing {
                queue.push(Job::Claude(log.clone(), stamp, settled));
            }
        }
        for path in &self.codex_logs {
            let kept = self.codex.get_mut(path).unwrap();
            if !walk && !kept.busy {
                continue;
            }
            let (mut next, stamp, settled) = kept.look(path, self.quiet);
            if let (Next::GoOn, Some(reader), Some(whole)) = (&next, &mut kept.reader, kept.whole) {
                next = Next::StartOver;
                if let Some(mut lines) = new_lines(path, whole) {
                    if reader.grow(&mut lines) {
                        next = kept.went_on(stamp, lines.whole, settled);
                    }
                }
                self.changed = true;
            }
            if next != Next::Nothing {
                queue.push(Job::Codex(path.clone(), stamp, settled));
            }
        }
        if walk {
            let claude = &self.claude;
            claude::sort(&mut self.claude_logs, |f| claude.get(f)?.created);
            let rest = (began.elapsed() * WALK_SHARE).max(WALK_EVERY);
            self.walk_at = Some(Instant::now() + rest);
        }
        queue.sort_by_key(|job| job.stamp().modified);
        self.queue = queue;
    }

    /// Whether the figures may have changed since `figures` was last called.
    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    /// Lists every log. True when one is gone, or in a form Lens doesn't know.
    fn walk(&mut self) -> bool {
        let (logs, known) = self
            .roots
            .claude
            .as_deref()
            .map(claude::logs)
            .unwrap_or_default();
        let (codex_logs, unknown) = self
            .roots
            .codex
            .as_deref()
            .map(codex::logs)
            .unwrap_or_default();
        let changed = keep_only(&mut self.claude, logs.iter().map(|l| &l.0))
            | keep_only(&mut self.codex, codex_logs.iter())
            | (self.unknown != unknown.len());
        for kept in self.claude.values_mut() {
            if kept.reader.as_ref().is_some_and(|r| !r.holds(&known)) {
                (kept.seen, kept.whole) = (None, None);
            }
        }
        self.claude_logs = logs;
        self.codex_logs = codex_logs;
        self.known = known;
        self.unknown = unknown.len();
        changed
    }

    /// Reads some of the files that wait, the newest first. False when none
    /// does.
    pub(crate) fn read_next(&mut self) -> bool {
        let mut bytes = 0;
        let mut chunk = Vec::new();
        while let Some(job) = self.queue.pop() {
            bytes += job.stamp().len;
            chunk.push(job);
            if bytes >= CHUNK_BYTES || chunk.len() >= CHUNK_FILES {
                break;
            }
        }
        let paths: Vec<&Path> = chunk.iter().map(Job::path).collect();
        let known = &self.known;
        let read = |i: usize| match &chunk[i] {
            Job::Claude(log, _, settled) => {
                let read = |whole| read_claude(log, known, whole);
                Done::Claude(Fresh::read(*settled, read).into())
            }
            Job::Codex(path, _, settled) => {
                let read = |whole| read_codex(path, whole);
                Done::Codex(Fresh::read(*settled, read).into())
            }
        };
        let mut done = Vec::new();
        scan_files(&paths, &mut Found::default(), read, |file, _| {
            done.push(file)
        });
        for (job, file) in chunk.iter().zip(done) {
            match file {
                Done::Claude(file) => {
                    let kept = self.claude.get_mut(job.path()).unwrap();
                    self.changed |= kept.keep(job.stamp(), *file);
                }
                Done::Codex(file) => {
                    let kept = self.codex.get_mut(job.path()).unwrap();
                    self.changed |= kept.keep(job.stamp(), *file);
                }
            }
        }
        !chunk.is_empty()
    }

    /// How many log files were read, of how many there are.
    pub(crate) fn progress(&self) -> (usize, usize) {
        let all = self.claude_logs.len() + self.codex_logs.len();
        (all - self.queue.len(), all)
    }

    /// The figures of every file read so far. None when they are the same as
    /// `before`'s. Until every file has been read once, projects say what they
    /// have spent so far, and budgets only what Lens knew before.
    pub(crate) fn figures(&mut self, before: Option<&Figures>) -> Option<Figures> {
        self.changed = false;
        let now = unix_now();
        let zone = Zone::here();
        let claude = |_: &Path, history, found: &mut Found| {
            let kept = self.claude_logs.iter().map(|log| &self.claude[&log.0]);
            claude::read_again(kept.filter_map(|k| k.reader.as_ref()), history, found);
        };
        let codex = |root: &Path, history, found: &mut Found| {
            let kept = self.codex_logs.iter().map(|path| &self.codex[path]);
            let readers = kept.filter_map(|k| k.reader.as_ref());
            codex::read_again(readers, self.unknown, root, history, found);
        };
        let none = Found::default();
        let read = gather_with(
            [&claude, &codex],
            &self.roots,
            now,
            None,
            &mut Vec::new(),
            none,
        );
        let (data, ids) = assemble_named(&read, now, &zone, true, &mut Vec::new());
        let mut last: HashMap<(&str, &str), i64> = HashMap::new();
        for r in &read.found.requests {
            let at = last.entry((r.agent, &r.session)).or_insert(r.ts);
            *at = r.ts.max(*at);
        }

        let mut head = Map::new();
        for (key, value) in [
            ("source", json!("local")),
            ("synthetic", json!(false)),
            ("today", json!(super::date(data.today))),
            ("limit_hits", json!(data.limit_hits)),
            ("skipped_logs", skipped_export(&data)),
            ("history_left_out_requests", left_out_export(&data)),
        ] {
            head.insert(key.into(), value);
        }
        let all = self.queue.is_empty();
        let mut budgets = self.budgets.show(&read.found, now, &zone, all);
        // The page knows a session by its number. What the log calls it stays
        // here.
        for list in budgets["projects"].as_array_mut().into_iter().flatten() {
            for session in list["sessions"].as_array_mut().into_iter().flatten() {
                let agent = ["Claude", "Codex"]
                    .into_iter()
                    .find(|a| session["agent"] == *a);
                let id = session["session"].as_str().unwrap_or_default().to_string();
                let next = self.numbers.len();
                let number = agent.map(|a| *self.numbers.entry((a, id)).or_insert(next));
                *session = json!({"key": number, "usd": session["usd"]});
            }
        }
        head.insert("budgets".into(), budgets);
        let old: HashMap<usize, &Shown> = before
            .iter()
            .flat_map(|b| b.sessions.iter().map(|s| (s.number, s)))
            .collect();
        let version = before.map_or(0, |b| b.version) + 1;
        let mut same = before.is_some_and(|b| b.head == head && b.sessions.len() == data.len());
        let mut sessions = Vec::with_capacity(data.len());
        for (place, session) in data.sessions.into_iter().enumerate() {
            let id = &ids[session.group];
            let last = last.get(&(session.agent, id.as_str())).copied();
            let next = self.numbers.len();
            let number = *self
                .numbers
                .entry((session.agent, id.clone()))
                .or_insert(next);
            let was = old.get(&number).filter(|o| alike(&o.session, &session));
            same &= was.is_some_and(|o| o.session.group == session.group)
                && before
                    .and_then(|b| b.sessions.get(place))
                    .is_some_and(|o| o.number == number);
            sessions.push(Shown {
                number,
                since: was.map_or(version, |o| o.since),
                last,
                session,
            });
        }
        (!same).then_some(Figures {
            version,
            now: data.now_utc,
            head,
            sessions,
        })
    }
}

/// Drops files that are gone and adds new ones. True when one is gone.
fn keep_only<'a, T>(
    kept: &mut HashMap<PathBuf, Kept<T>>,
    paths: impl Iterator<Item = &'a PathBuf>,
) -> bool {
    let mut before = std::mem::take(kept);
    for path in paths {
        let file = before.remove(path).unwrap_or_default();
        kept.insert(path.clone(), file);
    }
    !before.is_empty()
}

/// Everything the live page shows: the fields of the `--json --history`
/// export that it reads.
pub(crate) struct Figures {
    /// Goes up with every change.
    pub(crate) version: u64,
    now: Option<String>,
    head: Map<String, Value>,
    /// Newest first, as `history` has them.
    sessions: Vec<Shown>,
}

struct Shown {
    number: usize,
    /// The version it last changed in.
    since: u64,
    /// Its latest request (Unix seconds).
    last: Option<i64>,
    session: Session,
}

impl Figures {
    /// The export's fields, for a page that has the figures of version
    /// `seen` (0: none). `history` holds, for every session, its number and
    /// place in start order, and the session itself only if it is new to that
    /// page. `last` says when each session's latest request was.
    pub(crate) fn export(&self, seen: u64) -> Value {
        let history: Vec<Value> = self
            .sessions
            .iter()
            .map(|s| match s.since > seen {
                true => json!([s.number, s.session.group, session_json(&s.session)]),
                false => json!([s.number, s.session.group]),
            })
            .collect();
        let last: Vec<Option<i64>> = self.sessions.iter().map(|s| s.last).collect();
        let mut fields = self.head.clone();
        fields.insert("now".into(), json!(self.now));
        fields.insert("history".into(), history.into());
        fields.insert("last".into(), json!(last));
        fields.into()
    }

    /// The latest request of all (Unix seconds).
    pub(crate) fn last(&self) -> Option<i64> {
        self.sessions.iter().filter_map(|s| s.last).max()
    }
}

/// Whether two reads of one session give the export the same, its number in
/// start order aside. Naming every field makes a new one fail to build here
/// until someone says whether it is exported.
fn alike(a: &Session, b: &Session) -> bool {
    let Session {
        day,
        name: _,
        workspace,
        agent,
        incomplete,
        requests,
        observed: _,
        group: _,
        used,
        sources: _,
        active,
    } = a;
    *day == b.day
        && *workspace == b.workspace
        && *agent == b.agent
        && *incomplete == b.incomplete
        && *requests == b.requests
        && *used == b.used
        && *active == b.active
}

#[cfg(test)]
mod tests;
