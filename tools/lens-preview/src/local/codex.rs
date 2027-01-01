//! Codex: `<root>/sessions/YYYY/MM/DD/rollout-*.jsonl` and
//! `<root>/archived_sessions/*.jsonl`, with thread titles from
//! `<root>/session_index.jsonl`. Codex can pack a rollout nobody touched for
//! 7 days into `rollout-*.jsonl.zst` and remove the plain file; it unpacks
//! it again to go on with the thread
//! (https://github.com/openai/codex, codex-rs/rollout/src/compression.rs).
//!
//! A request is one `token_usage_record` (once per `response_id`), or, in
//! older rollouts that log none, one `token_count` event (see
//! `token_count`), as are the requests a thread made before Codex logged
//! records. A
//! subagent thread counts in the session at the root of its
//! `parent_thread_id` chain. `cached_input_tokens` is inside
//! `input_tokens` and reasoning is inside `output_tokens`, which the
//! totals confirm; a record where they don't add up marks its session
//! partial.

use super::{
    intern, is_file, lines_of, number_of, packed_twin, plausible_epoch, read_lines, scan_files,
    split, stops, subdirs, text_at, text_chars, ts_of, u64_at, usage_with, workspace_of, Found,
    History, Lines, Reading, Refusal, Req, Trace, UseEvent, Zone, MAX_TOKENS,
};
use crate::data::{Skipped, BUCKETS};
use crate::fixture::Window;
use crate::pricing::{self, Tier, Usage};
use crate::projects::repo_of;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const AGENT: &str = "Codex";
const N: usize = BUCKETS.len();
const TOOL_OUTPUT: usize = 2;
const INSTRUCTIONS: usize = 5;
const PROMPTS: usize = 7;
const OTHER: usize = 8;

/// Codex's thread ids are 36 characters, and its other ids not much longer.
/// They are kept for the whole read, a thread's by each of its requests, so
/// a longer one than this is taken for damage.
const LONGEST_ID: usize = 128;

/// `exec` output stays one bucket: splitting file reads from shell
/// output would need the command text.
fn tool_bucket(name: &str) -> usize {
    match name {
        "exec" | "js" => TOOL_OUTPUT,
        _ => OTHER,
    }
}

#[derive(Clone)]
struct Thread {
    parent: Option<String>,
    cwd: Option<String>,
    /// The thread whose history its log can open with a copy of.
    copied_from: Option<String>,
    opening: Opening,
    /// Whether its log goes on from an older one that it names, or is a
    /// further file after a revert: its running total does too.
    goes_on: bool,
    /// Whether every request a Codex of its release makes has a usage record.
    logs_records: bool,
    /// Whether its release is one whose copies were read up on, so a copy of
    /// something else than the source's log isn't expected.
    known: bool,
    /// Whether every request it made up to then is in its log: Codex didn't
    /// cut it, or keep the older ones in another.
    whole: bool,
    /// When it started: a fork replays its parent's history at this time.
    started: Option<i64>,
    /// Its `token_count` requests, in order, and for a rollout read from
    /// them, where each sits in `pending`.
    counts: Vec<Event>,
    from_counts: Vec<usize>,
    /// How many of `counts` come before the line its header names as the
    /// start of its own history (`subagent_history_start_ordinal`), if it
    /// names one.
    before_own: Option<usize>,
    /// How many of `counts` come before its first usage record: all, if it
    /// has none.
    before_records: usize,
}

/// What a log can open with, by what Codex writes in its header
/// (openai/codex, codex-rs/core/src/session/session.rs and
/// codex-rs/core/src/agent/control/spawn.rs, releases 0.100 to 0.180).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    /// Its own first request: the thread was started afresh, or names where
    /// the history it goes on from is kept instead of copying it.
    Own,
    /// A copy of the history of the thread it was forked from.
    Copy,
    /// The state of another subagent beside it, whose last request comes
    /// with it: a reviewer goes on where the last one stopped.
    Handover,
}

/// Codex names the thread a subagent's history was copied from since 0.135,
/// though that one's pre-releases may not. In a log of an older one than this,
/// a subagent with no such name may still open with a copy.
const NAMES_COPIES: u64 = 136;

/// The first release that writes a usage record for every request: 0.153 is
/// the first that writes any, and its own pre-releases may not.
const LOGS_RECORDS: u64 = 154;

/// The first release whose source was read for what a log can open with.
const KNOWN: u64 = 100;

/// The minor number of the 0.x release a log was started by. None where it
/// doesn't say, or says 0.0.0, as one built from source does.
fn release(meta: &Value) -> Option<u64> {
    let version = meta.get("cli_version").and_then(Value::as_str)?;
    let mut parts = version.split('.').map(|p| p.parse::<u64>().ok());
    match (parts.next()??, parts.next()??) {
        (0, 0) => None,
        (0, minor) => Some(minor),
        _ => Some(u64::MAX),
    }
}

/// When a `SKILL.md` was read, the skill's name and its copy's class.
type SkillRead = (i64, String, &'static str);

/// What one rollout file holds, read on its own.
#[derive(Clone)]
struct Rollout {
    id: String,
    /// The file's own id, when the thread went on in it after a revert.
    revert: Option<String>,
    thread: Thread,
    partial: bool,
    /// Its requests in order, each with its response id if a usage record
    /// gave one.
    requests: Vec<(Option<String>, Pending)>,
    /// Its `exec` calls by id, each with the skill it read, if any.
    execs: Vec<(String, Option<SkillRead>)>,
    /// Turns a usage limit ended: each one's id, if it has one, and when.
    refused: Vec<(Option<String>, i64)>,
    missing: Vec<i64>,
    readings: Vec<Reading>,
    trace: Trace,
}

/// A request before its thread is resolved to a session.
#[derive(Clone)]
struct Pending {
    thread: String,
    req: Req,
}

/// One request's tokens. `cached` is inside `input`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Counts {
    input: u64,
    cached: u64,
    written: u64,
    output: u64,
}

impl Counts {
    fn of(u: &Value) -> Counts {
        let written = ["cache_write_input_tokens", "cache_creation_input_tokens"]
            .into_iter()
            .find_map(|k| u.get(k).and_then(Value::as_u64))
            .unwrap_or(0)
            .min(MAX_TOKENS);
        Counts {
            input: u64_at(u, "input_tokens"),
            cached: u64_at(u, "cached_input_tokens"),
            written,
            output: u64_at(u, "output_tokens"),
        }
    }

    fn minus(self, o: Counts) -> Counts {
        Counts {
            input: self.input.saturating_sub(o.input),
            cached: self.cached.saturating_sub(o.cached),
            written: self.written.saturating_sub(o.written),
            output: self.output.saturating_sub(o.output),
        }
    }

    /// Cached tokens can't exceed the input they're part of.
    fn clamped(mut self) -> Counts {
        self.cached = self.cached.min(self.input);
        self.written = self.written.min(self.input - self.cached);
        self
    }

    /// Token sources for this request from what arrived since the last.
    fn sources(&self, previous: &mut Option<(u64, u64)>, chars: &mut [u64; N]) -> [u64; N] {
        let growth = match *previous {
            None => self.input,
            Some((ctx, out)) => self.input.saturating_sub(ctx + out),
        };
        *previous = Some((self.input, self.output));
        let sources = split(growth, chars);
        *chars = [0; N];
        sources
    }

    fn pending(
        &self,
        thread: &str,
        ts: i64,
        model: &'static str,
        tier: Tier,
        sources: [u64; N],
        (folder, id): (&'static str, u64),
    ) -> Pending {
        // Cached and written tokens are both inside `input`. Codex doesn't log
        // which of OpenAI's two lifetimes a cache write has, so it takes the
        // default, 30 minutes, which is also the cheaper: the session is
        // marked partial, and its cost is the least it can be.
        let usage = Usage {
            fresh: self.input.saturating_sub(self.cached + self.written),
            cache_read: self.cached,
            write_5m: self.written,
            write_1h: 0,
            output: self.output,
        };
        let clamp = |v: u64| v.min(u64::from(u32::MAX)) as u32;
        Pending {
            thread: thread.to_string(),
            req: Req {
                agent: AGENT,
                session: String::new(),
                ts,
                worker: "Main",
                model,
                tokens: [
                    clamp(usage.fresh),
                    clamp(self.cached),
                    clamp(self.written),
                    clamp(self.output),
                ],
                cost: pricing::price_at(model, &usage, tier, ts),
                sources,
                folder,
                id,
            },
        }
    }
}

/// A request a `token_count` event stands for: when, how large, and the
/// thread's running total with it. A copy has the total of the original too,
/// so the two together tell a copy from a request of the same size.
#[derive(Clone)]
struct Event {
    ts: i64,
    key: Key,
}

type Key = (Counts, Option<Counts>);

impl Event {
    /// Whether the total goes on from requests before this one.
    fn goes_on(&self) -> bool {
        self.key.1.is_some_and(|total| total != self.key.0)
    }

    /// The request's number for days that are saved. A copy in a fork has the
    /// same total; one that starts a total is told by its thread and time.
    fn number(&self, thread: &str) -> u64 {
        let text = |c: Counts| format!("{} {} {} {}", c.input, c.cached, c.written, c.output);
        let size = text(self.key.0);
        match self.key.1.filter(|_| self.goes_on()) {
            Some(total) => number_of(&[size.as_bytes(), text(total).as_bytes()]),
            None => {
                let ts = self.ts.to_string();
                number_of(&[thread.as_bytes(), size.as_bytes(), ts.as_bytes()])
            }
        }
    }

    fn reached(&self) -> u64 {
        self.key.1.map_or(0, |t| t.input + t.output)
    }
}

/// The request a `token_count` event stands for, as ccusage and
/// session-scanner read it: its `last_token_usage` when the running total
/// moved, else how far the total moved. A repeated event leaves the total
/// where it was, so it is no request at all.
fn token_count(p: &Value, total: &mut Option<Counts>) -> Option<Counts> {
    let info = p.get("info")?;
    let now = info.get("total_token_usage").map(Counts::of);
    let moved = now.is_none_or(|t| *total != Some(t));
    let counts = info
        .get("last_token_usage")
        .filter(|_| moved)
        .map(Counts::of)
        .or_else(|| now.map(|t| t.minus(total.unwrap_or_default())));
    if now.is_some() {
        *total = now;
    }
    counts
        .map(Counts::clamped)
        .filter(|c| *c != Counts::default())
}

/// Longest pause inside a burst of replayed history, in seconds (Lens's
/// timestamps' unit): Codex writes the copy in one go at the fork.
const BURST_PAUSE: u64 = 1;

impl Thread {
    /// How many of its first events were written in one go at its start.
    fn burst(&self, events: &[Event]) -> usize {
        let mut last = self.started;
        let near = events.iter().take_while(|e| {
            let near = last.is_none_or(|at| at.abs_diff(e.ts) <= BURST_PAUSE);
            last = Some(e.ts);
            near
        });
        near.count()
    }

    /// How many of its first events, after those known to be copies, may be
    /// copies too. `burst` of them were written with the copy.
    fn unsure(&self, events: &[Event], burst: usize, source: Option<&Thread>) -> usize {
        // It would have a usage record if it were its own.
        if self.logs_records && (self.opening == Opening::Copy || self.goes_on) {
            return events.len();
        }
        // A whole log of the source has all that could be copied.
        let told = self.known && source.is_some_and(|s| s.whole);
        if self.opening != Opening::Copy || told {
            return 0;
        }
        // A total past the source's last is of a request made after the copy.
        let made = source.iter().flat_map(|s| &s.counts);
        let before = made.filter(|e| self.started.is_none_or(|at| e.ts <= at));
        let reached = before.map(Event::reached).max();
        let past = |e: &&Event| reached.is_none_or(|r| e.reached() <= r);
        events[..burst].iter().take_while(past).count()
    }
}

/// Which `token_count` requests don't count, by where they sit in `pending`,
/// and when those of them were made that no log Lens read counts.
struct Replayed {
    copies: HashSet<usize>,
    left_out: Vec<i64>,
}

/// Tells the requests a log opens with but that another log has already.
///
/// A request whose running total goes on from earlier ones is the same as any
/// other with that total and size. One that starts a total of its own is only
/// as large as another, so it is a copy only where the log can hold one. What
/// was written in one go at the start of a fork, like a copy, may be one with
/// no original left, or the fork's own: Codex can rewrite a subagent's log and
/// give every line the header's time
/// (codex-rs/thread-store/src/local/rollout_migration.rs).
fn replayed(threads: &HashMap<String, Thread>, reverted: &[(String, Thread)]) -> Replayed {
    // Related logs share the top of their chain of parents, which need not be
    // on this machine.
    let family = |id: &String| {
        let mut top = id.clone();
        for _ in 0..=threads.len() {
            let up = |t: &Thread| t.parent.clone().or(t.copied_from.clone());
            match threads.get(&top).and_then(up) {
                Some(from) => top = from,
                None => break,
            }
        }
        top
    };
    // Oldest first, so of several copies of one request the oldest counts.
    let mut logs: Vec<(&String, &Thread)> = threads.iter().collect();
    logs.extend(reverted.iter().map(|(id, thread)| (id, thread)));
    logs.sort_by_key(|&(id, t)| (t.started, id, t.from_counts.first()));

    let mut seen: HashSet<Key> = HashSet::new();
    // Those that start a total, by family, and when they were first logged.
    let mut begun: HashMap<(String, Key), i64> = HashMap::new();
    let mut copies = HashSet::new();
    let mut skipped: Vec<(&Event, bool, String, Option<i64>)> = Vec::new();
    // Those that count, in their family and anywhere, and when.
    let mut counted: HashMap<(Option<String>, Key), i64> = HashMap::new();
    for (id, t) in logs {
        let family = family(id);
        // What Codex says is the subagent's own never is a copy, however
        // close to its start. Those with a usage record count by its id.
        let most = t.before_own.unwrap_or(t.before_records);
        let events = &t.counts[..most.min(t.before_records)];
        let burst = t.burst(events);
        let first = match t.opening {
            // The copy need not be written within a second of the header.
            Opening::Copy => burst.max(1),
            Opening::Handover => 1,
            Opening::Own => usize::from(t.goes_on),
        };
        let made = |e: &Event| {
            let ts = begun.get(&(family.clone(), e.key));
            ts.is_some_and(|&ts| t.started.is_none_or(|at| ts <= at))
        };
        // The copy comes first, so all up to the last one known is copied. A
        // thread started afresh has no request but its own.
        let known = events
            .iter()
            .enumerate()
            .rposition(|(i, e)| first > 0 && (seen.contains(&e.key) || i < first && made(e)))
            .map_or(0, |i| i + 1);
        let source = t.copied_from.as_ref().and_then(|p| threads.get(p));
        let skip = known + t.unsure(&events[known..], burst.saturating_sub(known), source);
        copies.extend(t.from_counts.iter().take(skip));
        for (i, e) in t.counts.iter().enumerate() {
            if i < skip {
                skipped.push((e, i < known, family.clone(), t.started));
            } else {
                for place in [Some(family.clone()), None] {
                    let first = counted.entry((place, e.key)).or_insert(e.ts);
                    *first = e.ts.min(*first);
                }
            }
            if e.goes_on() {
                seen.insert(e.key);
            } else {
                let first = begun.entry((family.clone(), e.key)).or_insert(e.ts);
                *first = e.ts.min(*first);
            }
        }
    }
    // Several copies of one request that count nowhere are one left out.
    let mut left_out: HashMap<Key, i64> = HashMap::new();
    for (e, known, family, started) in skipped {
        // One that starts a total is told by its family, unless what comes
        // after it shows that it is a copy. One made after the copy isn't its
        // original.
        let place = (!known && !e.goes_on()).then_some(family);
        let elsewhere = counted.get(&(place, e.key)).is_some_and(|&ts| {
            let before = started.is_none_or(|at| ts <= at);
            before || e.goes_on()
        });
        if !elsewhere {
            let first = left_out.entry(e.key).or_insert(e.ts);
            *first = e.ts.min(*first);
        }
    }
    Replayed {
        copies,
        left_out: left_out.into_values().collect(),
    }
}

/// The logs in one folder, plain and compressed, sorted, and the files that
/// look like a log in a form Lens doesn't know. Codex reads the plain file
/// when a log is there in both forms, so the compressed one is left out.
fn logs_in(dir: &Path, logs: &mut Vec<PathBuf>, unknown: &mut Vec<PathBuf>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(is_file)
        .map(|e| e.path())
        .collect();
    files.sort();
    for path in &files {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match name.rsplit_once(".jsonl").map(|(_, ending)| ending) {
            Some("") => logs.push(path.clone()),
            Some(".zst") if files.binary_search(&packed_twin(path)).is_err() => {
                logs.push(path.clone());
            }
            // Codex's half-written copies end in `.tmp`.
            None | Some(".zst") => {}
            Some(ending) if ending.ends_with(".tmp") => {}
            Some(_) => unknown.push(path.clone()),
        }
    }
}

fn walk(dir: &Path, logs: &mut Vec<PathBuf>, unknown: &mut Vec<PathBuf>) {
    logs_in(dir, logs, unknown);
    for sub in subdirs(dir) {
        walk(&sub, logs, unknown);
    }
}

/// Every log under `root`, and the files there in a form Lens doesn't know.
pub(super) fn logs(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut files, mut unknown) = (Vec::new(), Vec::new());
    walk(&root.join("sessions"), &mut files, &mut unknown);
    logs_in(&root.join("archived_sessions"), &mut files, &mut unknown);
    (files, unknown)
}

pub(super) fn read(root: &Path, history: History, found: &mut Found) {
    let (mut files, mut unknown) = logs(root);
    files.retain(|f| history.opens(f));
    unknown.retain(|f| history.opens(f));
    found.skipped.unknown += unknown.len();

    found.opening(files.len());
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let mut joined = Joined::default();
    let scan = |i: usize| read_file(paths[i]);
    scan_files(&paths, found, scan, |file, found| joined.join(file, found));
    joined.count(root, history, found);
}

/// `read`, from files read before, in the order of `logs`, which found
/// `unknown` more.
pub(super) fn read_again<'a>(
    readers: impl Iterator<Item = &'a Reader>,
    unknown: usize,
    root: &Path,
    history: History,
    found: &mut Found,
) {
    found.skipped.unknown += unknown;
    let mut joined = Joined::default();
    for reader in readers {
        joined.join(reader.again(), found);
    }
    joined.count(root, history, found);
}

/// What every rollout file held, joined.
#[derive(Default)]
struct Joined {
    threads: HashMap<String, Thread>,
    /// What a thread logged in a further file after a revert.
    reverted: Vec<(String, Thread)>,
    seen: HashSet<(String, Option<String>)>,
    partial: HashSet<String>,
    pending: Vec<Pending>,
    skill_reads: Vec<(String, i64, String, &'static str)>,
    /// Where each response's request is in `pending`.
    responses: HashMap<String, usize>,
    calls: HashSet<String>,
    refused: Vec<(Option<String>, i64)>,
    missing: Vec<(String, i64)>,
    traces: Vec<(String, Trace)>,
}

impl Joined {
    /// Adds the next file, in file order.
    fn join(&mut self, (rollout, skipped): (Option<Rollout>, Skipped), found: &mut Found) {
        let Joined {
            threads,
            reverted,
            seen,
            partial,
            pending,
            skill_reads,
            responses,
            calls,
            refused,
            missing,
            traces,
        } = self;
        found.skipped.add(skipped);
        // The same rollout in sessions/ and archived_sessions/ counts once.
        let new = |r: &Rollout| seen.insert((r.id.clone(), r.revert.clone()));
        let Some(mut r) = rollout.filter(new) else {
            return;
        };
        if r.partial {
            partial.insert(r.id.clone());
        }
        for at in &mut r.thread.from_counts {
            *at += pending.len();
        }
        for (response, request) in r.requests {
            // A fork can log its source's records again, with its own time.
            match response.map(|id| *responses.entry(id).or_insert(pending.len())) {
                Some(at) if at < pending.len() => {
                    if request.req.ts < pending[at].req.ts {
                        pending[at] = request;
                    }
                }
                _ => pending.push(request),
            }
        }
        for (call, skill) in r.execs {
            if let (true, Some((ts, name, class))) = (calls.insert(call), skill) {
                skill_reads.push((r.id.clone(), ts, name, class));
            }
        }
        refused.extend(r.refused);
        missing.extend(r.missing.into_iter().map(|ts| (r.id.clone(), ts)));
        found.readings.extend(r.readings);
        traces.push((r.id.clone(), r.trace));
        if r.revert.is_some() {
            r.thread.whole = false;
        }
        // The file a revert started from says how the thread began.
        if r.revert.is_none() {
            if let Some(after) = threads.insert(r.id.clone(), r.thread) {
                threads.get_mut(&r.id).unwrap().whole = false;
                reverted.push((r.id, after));
            }
        } else if let Some(first) = threads.get_mut(&r.id) {
            first.whole = false;
            reverted.push((r.id, r.thread));
        } else {
            threads.insert(r.id, r.thread);
        }
    }

    /// Counts what the files hold.
    fn count(self, root: &Path, history: History, found: &mut Found) {
        let Joined {
            threads,
            reverted,
            partial,
            pending,
            skill_reads,
            mut refused,
            missing,
            traces,
            ..
        } = self;
        refused.retain(|&(_, ts)| ts >= history.since);
        found.files_read();

        // Each thread's session is the root of its parent chain on disk.
        let root_of = |thread: &str| -> String {
            let mut current = thread.to_string();
            let mut steps = 0;
            while let Some(parent) = threads.get(&current).and_then(|t| t.parent.clone()) {
                if !threads.contains_key(&parent) || steps > threads.len() {
                    break;
                }
                current = parent;
                steps += 1;
            }
            current
        };
        let titles = titles(root);
        for (thread, info) in &threads {
            let root = root_of(thread);
            let meta = found.meta(AGENT, &root);
            if partial.contains(thread) {
                meta.partial = true;
            }
            if &root == thread {
                meta.workspace = info.cwd.as_deref().and_then(workspace_of);
                meta.title = titles.get(thread).map(|t| t.1.clone());
            }
        }
        for (thread, trace) in traces {
            let session = (AGENT, root_of(&thread));
            found.traces.entry(session).or_default().extend(trace);
        }
        for (thread, ts) in missing {
            found.meta(AGENT, &root_of(&thread)).missing_at(Some(ts));
        }
        // A log read from `token_count` events can open with requests that were
        // another thread's, or this one's in the file before a revert.
        let Replayed { copies, left_out } = replayed(&threads, &reverted);
        found
            .left_out
            .extend(left_out.into_iter().map(|ts| (AGENT, ts)));
        let pending = pending
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !copies.contains(i))
            .map(|(_, p)| p);
        for Pending { thread, mut req } in pending {
            req.session = root_of(&thread);
            if req.session != thread {
                req.worker = "Subagent";
            }
            found.requests.push(req);
        }
        // A fork replays its parent's turns with a later time: the earliest is
        // when the turn was stopped.
        refused.sort_unstable();
        refused.dedup_by(|later, first| later.0.is_some() && later.0 == first.0);
        let refused = refused.into_iter().map(|(_, ts)| Refusal {
            limit: String::new(),
            ts,
            resets_at: None,
        });
        found.limit_hits += stops(refused.collect(), found, AGENT);
        for (thread, ts, name, copy) in skill_reads {
            found.uses.push(UseEvent {
                agent: AGENT,
                session: root_of(&thread),
                ts,
                kind: "skill",
                name,
                copy,
                estimated: true,
            });
        }
    }
}

/// When a thread is taken back to an earlier turn, Codex leaves its file and
/// goes on in a new one, `rollout-<time>-<thread>_<file>.jsonl`. Both name the
/// same thread in their header and neither repeats the other's requests, so
/// both count (codex-rs/rollout/src/rollout_file_name.rs).
fn revert_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let (_, id) = name
        .split_once(".jsonl")
        .and_then(|(n, _)| n.split_once('_'))?;
    (id.len() == 36).then(|| id.to_string())
}

/// Reads one rollout on its own: what it holds, None when it has no session
/// header, and whether it was left out, wholly or in part.
fn read_file(path: &Path) -> (Option<Rollout>, Skipped) {
    // Two passes, a line at a time, so a large rollout is never held
    // whole: the first finds the headers and whether the file can be read,
    // the second reads the events.
    let mut reader = Reader::new(path, &mut lines_of(path));
    reader.go_on(&mut lines_of(path));
    (reader.rollout.map(|p| p.r), reader.skipped)
}

/// One rollout file, read as far as its lines went. The live page keeps it,
/// and goes on from there when the file grows.
pub(super) struct Reader {
    /// None when the file has no session header.
    rollout: Option<Partway>,
    skipped: Skipped,
}

impl Reader {
    /// The first pass, over `scan`: what the file's headers say.
    pub(super) fn new(path: &Path, scan: &mut Lines) -> Self {
        let (rollout, skipped) = Partway::new(path, scan);
        Reader { rollout, skipped }
    }

    /// Reads the lines that come next.
    pub(super) fn go_on(&mut self, lines: &mut Lines) {
        if let Some(rollout) = &mut self.rollout {
            for line in lines.by_ref() {
                rollout.line(&line);
            }
            rollout.close();
        }
    }

    /// Reads the lines a file has gained since the last read. False when what
    /// they say changes how the lines before them read, or they can't all be
    /// read: then the file has to be read again from its start.
    pub(super) fn grow(&mut self, lines: &mut Lines) -> bool {
        let Some(rollout) = &mut self.rollout else {
            return false;
        };
        for line in lines.by_ref() {
            let header = line.get("type").and_then(Value::as_str) == Some("session_meta");
            let id = line.pointer("/payload/id").and_then(Value::as_str);
            if header && !rollout.copied && id != Some(rollout.r.id.as_str()) {
                return false;
            }
            rollout.line(&line);
        }
        if lines.broken {
            rollout.r.partial = true;
            rollout.r.thread.whole = false;
        }
        rollout.close();
        !lines.cut && !lines.unopened
    }

    /// The same again, for a file that is joined more than once.
    fn again(&self) -> (Option<Rollout>, Skipped) {
        (self.rollout.as_ref().map(|p| p.r.clone()), self.skipped)
    }
}

/// A rollout, and where its reader is in it.
struct Partway {
    r: Rollout,
    /// How many lines were read.
    at: usize,
    /// Whether the log holds another thread's header too.
    copied: bool,
    forked: bool,
    own_from: Option<u64>,
    chars: [u64; N],
    names: HashMap<String, String>,
    model: &'static str,
    previous: Option<(u64, u64)>,
    total: Option<Counts>,
    /// Older rollouts log no `token_usage_record`: their requests come
    /// from `token_count` events instead, as ccusage reads them. Codex began
    /// to log the records in 0.153, September 2026 (openai/codex pull 41912), each
    /// one ahead of its own event. So in a thread that went on across that, the
    /// events before its first record are its older requests, or copies.
    recorded: bool,
    /// Whether the log has held nothing yet but the state a reviewer is handed
    /// (codex-rs/core/src/session/guardian_checkpoint.rs).
    handover: bool,
    /// The service tier in force, from the latest settings event.
    tier: Tier,
    /// The folder it works in now.
    cwd: &'static str,
}

impl Partway {
    /// The rollout stands as if the file ended here. More lines may follow.
    fn close(&mut self) {
        if !self.recorded {
            self.r.thread.before_records = self.r.thread.counts.len();
        }
    }

    fn new(path: &Path, scan: &mut Lines) -> (Option<Partway>, Skipped) {
        let mut header: Option<(Option<Value>, Option<i64>)> = None;
        // The id in another thread's header, if it holds one: a fork copies its
        // parent's.
        let mut copied: Option<String> = None;
        let mut empty = true;
        for l in scan.by_ref() {
            empty = false;
            let kind = l.get("type").and_then(Value::as_str);
            if kind == Some("session_meta") {
                match &header {
                    None => header = Some((l.get("payload").cloned(), ts_of(&l))),
                    Some((first, _)) => {
                        let id = |meta: Option<&Value>| meta?.get("id").cloned();
                        let other = id(l.get("payload"));
                        if copied.is_none() && id(first.as_ref()) != other {
                            copied =
                                Some(other.as_ref().and_then(Value::as_str).unwrap_or("").into());
                        }
                    }
                }
            }
        }
        let broken = scan.broken;
        let mut skipped = Skipped {
            unopened: usize::from(scan.unopened),
            damaged: usize::from(scan.cut),
            unknown: 0,
        };
        let (meta, started) = header.unwrap_or_default();
        let meta = &meta.unwrap_or_default();
        let id = meta.get("id").and_then(Value::as_str);
        let Some(id) = id.filter(|id| id.len() <= LONGEST_ID).map(str::to_string) else {
            // It holds something, was read to its end, and isn't a session. An
            // empty file is a session that never began.
            let holds = !empty || broken;
            skipped.unknown = usize::from(holds && skipped.total() == 0);
            return (None, skipped);
        };
        let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
        let parent = text(meta.get("parent_thread_id"))
            .or_else(|| text(meta.pointer("/source/subagent/thread_spawn/parent_thread_id")));
        let forked_from = text(meta.get("forked_from_id")).filter(|id| !id.is_empty());
        let subagent = parent.is_some() || meta.pointer("/source/subagent").is_some();
        // A log that names where the history before it is kept holds no copy.
        let elsewhere = meta.get("history_base").is_some_and(|b| !b.is_null());
        let holds_another = copied.is_some();
        let forked = forked_from.is_some() || holds_another;
        let release = release(meta);
        let unnamed = subagent && release.is_none_or(|n| n < NAMES_COPIES);
        let copies = forked || unnamed;
        let copied_from = match forked_from.or(copied) {
            None if copies => parent.clone(),
            from => from,
        };
        let revert = revert_of(path);
        let goes_on = elsewhere || revert.is_some();
        // A file that goes on from another counts its lines from there, and a
        // revert copies this mark as it was, so there it says nothing.
        let own_from = meta
            .get("subagent_history_start_ordinal")
            .and_then(Value::as_u64)
            .filter(|_| !goes_on);
        let mut r = Rollout {
            id: id.clone(),
            revert: revert.clone(),
            thread: Thread {
                copied_from: copied_from.filter(|p| !p.is_empty() && p.len() <= LONGEST_ID),
                opening: if copies && !elsewhere {
                    Opening::Copy
                } else {
                    Opening::Own
                },
                goes_on,
                logs_records: release.is_some_and(|n| n >= LOGS_RECORDS),
                known: release.is_some_and(|n| n >= KNOWN),
                whole: !elsewhere && !broken && skipped.total() == 0,
                parent: parent.filter(|p| !p.is_empty()),
                cwd: text(meta.get("cwd")),
                started,
                counts: Vec::new(),
                from_counts: Vec::new(),
                before_own: own_from.map(|_| 0),
                before_records: 0,
            },
            partial: broken,
            requests: Vec::new(),
            execs: Vec::new(),
            refused: Vec::new(),
            missing: Vec::new(),
            readings: Vec::new(),
            trace: Trace::default(),
        };
        let cwd = r.thread.cwd.as_deref().map_or("", intern);
        let origin = meta.pointer("/git/repository_url").and_then(Value::as_str);
        if let Some(repo) = origin.and_then(repo_of) {
            r.trace.origins.push((cwd, intern(&repo)));
        }
        let mut chars = [0u64; N];
        chars[INSTRUCTIONS] += meta.get("base_instructions").map_or(0, text_chars);
        let partway = Partway {
            r,
            at: 0,
            copied: holds_another,
            forked,
            own_from,
            chars,
            names: HashMap::new(),
            model: "unknown",
            previous: None,
            total: None,
            recorded: false,
            handover: false,
            tier: Tier::Standard,
            cwd,
        };
        (Some(partway), skipped)
    }

    /// Reads the next line of the second pass.
    fn line(&mut self, line: &Value) {
        let at = self.at;
        self.at += 1;
        let Partway {
            r,
            forked,
            own_from,
            chars,
            names,
            model,
            previous,
            total,
            recorded,
            handover,
            tier,
            cwd,
            ..
        } = self;
        let p = line.get("payload").unwrap_or(&Value::Null);
        let ptype = p.get("type").and_then(Value::as_str);
        let state = std::mem::take(handover);
        *handover = match line.get("type").and_then(Value::as_str) {
            // The first line after the header, so what came before is cut.
            Some("compacted") if at == 1 => {
                r.thread.whole = false;
                true
            }
            Some("world_state" | "turn_context") => state,
            _ => false,
        };
        let call = ptype.is_some_and(|t| t.ends_with("call"));
        if let Some(ts) = ts_of(line).filter(|_| call) {
            r.trace.codex_call(ts, cwd, p);
        }
        match line.get("type").and_then(Value::as_str) {
            Some("turn_context") => {
                if let Some(m) = p.get("model").and_then(Value::as_str) {
                    *model = intern(m);
                }
                if let Some(folder) = text_at(p, "cwd") {
                    *cwd = intern(folder);
                }
            }
            Some("response_item") => match ptype {
                Some("message") => {
                    let bucket = match p.get("role").and_then(Value::as_str) {
                        Some("user") => PROMPTS,
                        Some("developer") => INSTRUCTIONS,
                        _ => return,
                    };
                    chars[bucket] += p.get("content").map_or(0, text_chars);
                }
                Some("function_call" | "custom_tool_call") => {
                    let (Some(call), Some(name)) = (
                        p.get("call_id").and_then(Value::as_str),
                        p.get("name").and_then(Value::as_str),
                    ) else {
                        return;
                    };
                    if call.len() > LONGEST_ID {
                        return;
                    }
                    names.insert(call.to_string(), name.to_string());
                    if name != "exec" {
                        return;
                    }
                    let input = p.get("input").or_else(|| p.get("arguments"));
                    let skill = input.and_then(Value::as_str).and_then(skill_read);
                    let skill = skill
                        .zip(ts_of(line))
                        .map(|((name, class), ts)| (ts, name, class));
                    r.execs.push((call.to_string(), skill));
                }
                Some("function_call_output" | "custom_tool_call_output") => {
                    let name = p
                        .get("call_id")
                        .and_then(Value::as_str)
                        .and_then(|c| names.get(c))
                        .map(String::as_str)
                        .or_else(|| p.get("name").and_then(Value::as_str))
                        .unwrap_or("");
                    chars[tool_bucket(name)] += p.get("output").map_or(0, text_chars);
                }
                _ => {}
            },
            Some("token_usage_record") => {
                if !*recorded {
                    r.thread.before_records = r.thread.counts.len();
                }
                *recorded = true;
                let response = p.get("response_id").and_then(Value::as_str);
                let Some(response) = response.filter(|r| r.len() <= LONGEST_ID) else {
                    r.partial = true;
                    return;
                };
                let counts = ["input_tokens", "output_tokens", "total_tokens"];
                let (Some(u), Some(ts)) = (usage_with(p.get("usage"), &counts), ts_of(line)) else {
                    r.partial = true;
                    if let Some(ts) = ts_of(line) {
                        r.missing.push(ts);
                    }
                    return;
                };
                let counts = Counts::of(u);
                // A cache write's lifetime, and so its price, is unknown,
                // and a record whose parts don't add up can't be split
                // honestly.
                if counts.input + counts.output != u64_at(u, "total_tokens")
                    || counts.written > 0
                    || counts.cached > counts.input
                {
                    r.partial = true;
                }
                let sources = counts.sources(previous, chars);
                let id = number_of(&[response.as_bytes()]);
                let request = counts.pending(&r.id, ts, model, *tier, sources, (cwd, id));
                r.requests.push((Some(response.to_string()), request));
            }
            Some("event_msg") => match ptype {
                Some("token_count") => {
                    readings(line, p, &mut r.readings);
                    let Some(counts) = token_count(p, total) else {
                        return;
                    };
                    // A fork that names what it copied is told by that.
                    if state && !*forked {
                        r.thread.opening = Opening::Handover;
                    }
                    let Some(ts) = ts_of(line) else {
                        if !*recorded {
                            r.partial = true;
                        }
                        return;
                    };
                    let event = Event {
                        ts,
                        key: (counts, *total),
                    };
                    let id = event.number(&r.id);
                    r.thread.counts.push(event);
                    // Codex numbers a log's lines from 0, on each line where
                    // it does.
                    let ordinal = line.get("ordinal").and_then(Value::as_u64);
                    if own_from.is_some_and(|own| ordinal.unwrap_or(at as u64) < own) {
                        r.thread.before_own = Some(r.thread.counts.len());
                    }
                    if *recorded {
                        return;
                    }
                    if counts.written > 0 {
                        r.partial = true;
                    }
                    r.thread.from_counts.push(r.requests.len());
                    let sources = counts.sources(previous, chars);
                    let request = counts.pending(&r.id, ts, model, *tier, sources, (cwd, id));
                    r.requests.push((None, request));
                }
                Some("thread_settings_applied") => {
                    *tier = match p
                        .pointer("/thread_settings/service_tier")
                        .and_then(Value::as_str)
                    {
                        Some("priority" | "fast") => Tier::Fast,
                        Some("flex") => Tier::Flex,
                        Some("ultrafast") => Tier::Ultrafast,
                        _ => Tier::Standard,
                    };
                }
                Some("task_complete") => {
                    let limit = p.pointer("/error/codex_error_info").and_then(Value::as_str)
                        == Some("usage_limit_exceeded");
                    if let Some(ts) = ts_of(line).filter(|_| limit) {
                        let turn = p.get("turn_id").and_then(Value::as_str);
                        let turn = turn.filter(|t| t.len() <= LONGEST_ID);
                        r.refused.push((turn.map(str::to_string), ts));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// The latest `thread_name` per thread id, by `updated_at`.
fn titles(root: &Path) -> HashMap<String, (String, String)> {
    let mut titles: HashMap<String, (String, String)> = HashMap::new();
    let (lines, _) = read_lines(&root.join("session_index.jsonl"));
    for line in lines {
        let (Some(id), Some(name)) = (
            line.get("id").and_then(Value::as_str),
            line.get("thread_name").and_then(Value::as_str),
        ) else {
            continue;
        };
        let updated = match line.get("updated_at") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => format!("{other:0>20}"),
            None => String::new(),
        };
        let newer = titles.get(id).is_none_or(|(at, _)| updated >= *at);
        if newer {
            titles.insert(id.to_string(), (updated, name.to_string()));
        }
    }
    titles
}

/// An `exec` input that reads a `SKILL.md`: the skill's folder name and
/// the path class of the copy read. Estimated: nothing records that the
/// skill was then followed, and a skill used without reading it is missed.
pub(super) fn skill_read(input: &str) -> Option<(String, &'static str)> {
    let at = input.find("SKILL.md")?;
    let start = input[..at]
        .rfind(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | '='))
        .map_or(0, |i| i + 1);
    let path = input[start..at].replace('\\', "/");
    let name = path.trim_end_matches('/').rsplit('/').next()?.to_string();
    if name.is_empty() {
        return None;
    }
    let class = if path.contains("plugin") {
        "plugin"
    } else if path.contains(".agents/skills/") {
        "workspace"
    } else if path.contains(".codex/skills/") {
        "user"
    } else {
        "other"
    };
    Some((name, class))
}

/// Both `rate_limits` sides of one `token_count` event. A null side, or
/// one whose length or share can't be a real reading (a length past
/// `u32`, a share that isn't a number from 0 to 1000%), is kept with
/// length 0 so it is counted and noted instead of shown.
fn readings(line: &Value, p: &Value, out: &mut Vec<Reading>) {
    let (Some(limits), Some(ts)) = (p.get("rate_limits").filter(|v| !v.is_null()), ts_of(line))
    else {
        return;
    };
    for side in ["primary", "secondary"] {
        let s = limits.get(side).unwrap_or(&Value::Null);
        let reading = match (
            s.get("window_minutes")
                .and_then(Value::as_u64)
                .and_then(|m| u32::try_from(m).ok()),
            s.get("used_percent")
                .and_then(Value::as_f64)
                .filter(|p| (0.0..=1000.0).contains(p)),
            s.get("resets_at")
                .and_then(Value::as_i64)
                .filter(|&t| plausible_epoch(t)),
        ) {
            (Some(minutes), Some(percent), Some(resets_at)) => Reading {
                ts,
                minutes,
                percent,
                resets_at,
            },
            _ => Reading {
                ts,
                minutes: 0,
                percent: 0.0,
                resets_at: 0,
            },
        };
        out.push(reading);
    }
}

/// The two Codex rows. A window is found by its length, whichever side
/// carries it. Its current instance ends at the latest `resets_at` (which
/// drifts by seconds between events) and starts `window_minutes` earlier;
/// every reading in that span counts, as a running maximum, because
/// concurrent sessions report slightly older shares.
pub(super) fn windows(
    readings: &[Reading],
    midnight: i64,
    zone: &Zone,
    notes: &mut Vec<String>,
) -> Vec<Window> {
    let nulls = readings.iter().filter(|r| r.minutes == 0).count();
    let other = readings
        .iter()
        .filter(|r| r.minutes != 0 && r.minutes != 300 && r.minutes != 10_080)
        .count();
    if nulls > 0 {
        notes.push(format!(
            "Codex: skipped {nulls} empty rate_limits {}",
            if nulls == 1 { "side" } else { "sides" }
        ));
    }
    if other > 0 {
        notes.push(format!(
            "Codex: skipped {other} rate_limits readings of another window length"
        ));
    }
    super::windows_for(AGENT, "logs", readings, midnight, zone)
}
