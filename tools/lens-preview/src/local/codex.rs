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
    intern, lines_of, packed_twin, plausible_epoch, read_lines, scan_files, split, stops, subdirs,
    text_chars, ts_of, u64_at, usage_with, workspace_of, Found, History, Reading, Refusal, Req,
    UseEvent, Zone, MAX_TOKENS,
};
use crate::data::{Skipped, BUCKETS};
use crate::fixture::Window;
use crate::pricing::{self, Tier, Usage};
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

struct Thread {
    parent: Option<String>,
    cwd: Option<String>,
    /// The thread it was forked or spawned from, whose history it replays.
    copied_from: Option<String>,
    /// When it started: a fork replays its parent's history at this time.
    started: Option<i64>,
    /// Its `token_count` requests, in order, and for a rollout read from
    /// them, where each sits in `pending`.
    counts: Vec<(i64, Counts)>,
    from_counts: Vec<usize>,
    /// How many of `counts` come before the line its header names as the
    /// start of its own history (`subagent_history_start_ordinal`), if it
    /// names one.
    before_own: Option<usize>,
    /// How many of `counts` come before its first usage record without being
    /// counted: another thread's, as far as can be told.
    uncounted: usize,
}

/// When a `SKILL.md` was read, the skill's name and its copy's class.
type SkillRead = (i64, String, &'static str);

/// What one rollout file holds, read on its own.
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
}

/// A request before its thread is resolved to a session.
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
            },
        }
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
const BURST_PAUSE: i64 = 1;

/// How many of a fork's or subagent's leading `token_count` requests are
/// its parent's history, after ccusage's replay filter as session-scanner
/// ports it. They are the ones equal to the parent's up to the fork, in
/// order. If even the first differs (parent gone, or the copy rewritten),
/// a dense burst at the fork is the copy instead. After a mismatch, the
/// rest is the thread's own. Also says whether a burst is all there was to
/// go by.
fn replayed_len(child: &Thread, parent: Option<&Thread>) -> (usize, bool) {
    if child.copied_from.is_none() || child.from_counts.is_empty() {
        return (0, false);
    }
    // What Codex says is the subagent's own never is a copy, however close to
    // its start.
    let most = child.before_own.unwrap_or(child.counts.len());
    let events = &child.counts[..most];
    let prefix: &[(i64, Counts)] = match (parent, child.started) {
        (Some(p), Some(at)) => {
            let n = p
                .counts
                .iter()
                .position(|e| e.0 > at)
                .unwrap_or(p.counts.len());
            &p.counts[..n]
        }
        (Some(p), None) => &p.counts,
        (None, _) => &[],
    };
    let matched = events
        .iter()
        .zip(prefix)
        .take_while(|(e, p)| e.1 == p.1)
        .count();
    if matched > 0 {
        return (matched, false);
    }
    // No match at all: skip a burst at the fork, if it starts with one.
    let (Some(a), Some(b)) = (events.first(), events.get(1)) else {
        return (0, false);
    };
    let at_fork = child
        .started
        .is_none_or(|s| a.0.abs_diff(s) <= BURST_PAUSE as u64);
    if !(0..=BURST_PAUSE).contains(&(b.0 - a.0)) || !at_fork {
        return (0, false);
    }
    let more = events
        .windows(2)
        .take_while(|w| (0..=BURST_PAUSE).contains(&(w[1].0 - w[0].0)))
        .count();
    (1 + more, true)
}

/// Which leading `token_count` requests of each fork and subagent count
/// elsewhere: how many, by thread, and when those were that only look like a
/// copy, since no log on this machine holds the original.
struct Replayed {
    skip: HashMap<String, usize>,
    left_out: Vec<i64>,
}

fn replayed(threads: &HashMap<String, Thread>) -> Replayed {
    let mut skip: HashMap<&String, usize> = HashMap::new();
    let mut bursts: Vec<(i64, Counts)> = Vec::new();
    for (id, thread) in threads {
        let parent = thread.copied_from.as_ref().and_then(|p| threads.get(p));
        let (n, burst) = replayed_len(thread, parent);
        skip.insert(id, n);
        if burst {
            bursts.extend(&thread.counts[..n]);
        }
    }
    // Codex can also start a subagent with the history of another beside it:
    // a reviewer gets the last reviewer's. One request copied that way is
    // like nothing in the parent and is no burst. It is a copy when Codex
    // says it came before the subagent's own history, it was written at the
    // subagent's start and a related log holds it. What Codex says isn't
    // enough: a log it rewrote to its newer form names its whole length, the
    // subagent's own requests included
    // (codex-rs/thread-store/src/local/rollout_migration.rs).
    let inherited = |t: &Thread, i: usize| {
        let at_start = |s: i64| t.counts[i].0.abs_diff(s) <= BURST_PAUSE as u64;
        t.before_own.is_some_and(|n| i < n) && t.started.is_some_and(at_start)
    };
    // Oldest first, so where the original is gone the oldest copy counts.
    let mut order: Vec<&String> = threads.keys().collect();
    order.sort_unstable_by_key(|id| (threads[*id].started, *id));
    // Related logs share the top of their chain of parents, which need not be
    // on this machine.
    fn family<'a>(threads: &'a HashMap<String, Thread>, id: &'a String) -> &'a String {
        let mut top = id;
        for _ in 0..=threads.len() {
            match threads.get(top).and_then(|t| t.copied_from.as_ref()) {
                Some(from) => top = from,
                None => break,
            }
        }
        top
    }
    // Each counted request of a family, and when it was first logged.
    let mut held: HashMap<(&String, Counts), i64> = HashMap::new();
    if order.iter().any(|id| {
        let t = &threads[*id];
        skip[id] < t.from_counts.len() && inherited(t, skip[id])
    }) {
        for id in order {
            let (thread, family) = (&threads[id], family(threads, id));
            let n = skip.get_mut(id).unwrap();
            while *n < thread.from_counts.len()
                && inherited(thread, *n)
                && held
                    .get(&(family, thread.counts[*n].1))
                    .is_some_and(|&ts| Some(ts) <= thread.started)
            {
                *n += 1;
            }
            for &(ts, counts) in thread.counts.iter().skip((*n).max(thread.uncounted)) {
                let first = held.entry((family, counts)).or_insert(ts);
                *first = ts.min(*first);
            }
        }
    }
    // A burst only looks like a copy. For each of its requests, the earliest
    // time a log that counts it has it.
    let mut held: HashMap<Counts, i64> = bursts.iter().map(|e| (e.1, i64::MAX)).collect();
    for (id, t) in threads.iter().filter(|_| !bursts.is_empty()) {
        for (ts, counts) in t.counts.iter().skip(skip[id].max(t.uncounted)) {
            if let Some(first) = held.get_mut(counts) {
                *first = (*first).min(*ts);
            }
        }
    }
    let left_out = bursts.iter().filter(|(ts, counts)| held[counts] > *ts);
    Replayed {
        left_out: left_out.map(|e| e.0).collect(),
        skip: skip.into_iter().map(|(id, n)| (id.clone(), n)).collect(),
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
        .map(|e| e.path())
        .filter(|p| p.is_file())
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

pub(super) fn read(root: &Path, history: History, found: &mut Found) {
    let (mut files, mut unknown) = (Vec::new(), Vec::new());
    walk(&root.join("sessions"), &mut files, &mut unknown);
    logs_in(&root.join("archived_sessions"), &mut files, &mut unknown);
    files.retain(|f| history.opens(f));
    unknown.retain(|f| history.opens(f));
    found.skipped.unknown += unknown.len();

    let mut threads: HashMap<String, Thread> = HashMap::new();
    let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
    let mut partial: HashSet<String> = HashSet::new();
    let mut pending: Vec<Pending> = Vec::new();
    let mut skill_reads: Vec<(String, i64, String, &'static str)> = Vec::new();
    let mut responses: HashSet<String> = HashSet::new();
    let mut calls: HashSet<String> = HashSet::new();
    let mut refused: Vec<(Option<String>, i64)> = Vec::new();
    let mut missing: Vec<(String, i64)> = Vec::new();

    found.opening(files.len());
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let scan = |i: usize| read_file(paths[i], history.since);
    scan_files(&paths, found, scan, |(rollout, skipped), found| {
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
            if response.is_none_or(|id| responses.insert(id)) {
                pending.push(request);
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
        // The file a revert started from says how the thread began.
        if r.revert.is_none() || !threads.contains_key(&r.id) {
            threads.insert(r.id, r.thread);
        }
    });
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
    for (thread, ts) in missing {
        found.meta(AGENT, &root_of(&thread)).missing_at(Some(ts));
    }
    // A fork or subagent read from `token_count` events starts with its
    // parent's history replayed: those requests were the parent's.
    let Replayed { skip, left_out } = replayed(&threads);
    found
        .left_out
        .extend(left_out.into_iter().map(|ts| (AGENT, ts)));
    let copies: HashSet<usize> = skip
        .iter()
        .flat_map(|(id, &n)| threads[id].from_counts.iter().take(n))
        .copied()
        .collect();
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
fn read_file(path: &Path, since: i64) -> (Option<Rollout>, Skipped) {
    // Two passes, a line at a time, so a large rollout is never held
    // whole: the first finds the session header and whether the file
    // logs `token_usage_record`, the second reads the events.
    let mut header: Option<(Option<Value>, Option<i64>)> = None;
    let mut records = false;
    // Whether it holds another thread's header: a fork copies its parent's.
    let mut copied = false;
    let mut empty = true;
    let mut scan = lines_of(path);
    for l in scan.by_ref() {
        empty = false;
        let kind = l.get("type").and_then(Value::as_str);
        if kind == Some("session_meta") {
            match &header {
                None => header = Some((l.get("payload").cloned(), ts_of(&l))),
                Some((first, _)) => {
                    let id = |meta: Option<&Value>| meta?.get("id").cloned();
                    copied |= id(first.as_ref()) != id(l.get("payload"));
                }
            }
        }
        records |= kind == Some("token_usage_record");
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
    let own_from = meta
        .get("subagent_history_start_ordinal")
        .and_then(Value::as_u64);
    let mut r = Rollout {
        id: id.clone(),
        revert: revert_of(path),
        thread: Thread {
            copied_from: parent
                .clone()
                .or_else(|| text(meta.get("forked_from_id")))
                .filter(|p| !p.is_empty()),
            parent,
            cwd: text(meta.get("cwd")),
            started,
            counts: Vec::new(),
            from_counts: Vec::new(),
            before_own: own_from.map(|_| 0),
            uncounted: 0,
        },
        partial: broken,
        requests: Vec::new(),
        execs: Vec::new(),
        refused: Vec::new(),
        missing: Vec::new(),
        readings: Vec::new(),
    };
    let mut chars = [0u64; N];
    chars[INSTRUCTIONS] += meta.get("base_instructions").map_or(0, text_chars);
    let mut names: HashMap<String, String> = HashMap::new();
    let mut model = "unknown";
    let mut previous: Option<(u64, u64)> = None;
    // Older rollouts log no `token_usage_record`: their requests come
    // from `token_count` events instead, as ccusage reads them. Codex began
    // to log the records in August 2026 (openai/codex pull 41912), each one
    // ahead of its own event. So in a thread that went on across that, the
    // events before its first record are its older requests. Not so in a
    // fork's, a subagent's or a reverted thread's file, which can begin with
    // events of requests that count elsewhere.
    let mut total: Option<Counts> = None;
    let own = r.thread.copied_from.is_none()
        && r.revert.is_none()
        && !copied
        && meta.pointer("/source/subagent").is_none();
    let mut counted = !records || own;
    let mut recorded = false;
    // The service tier in force, from the latest settings event.
    let mut tier = Tier::Standard;
    for (at, line) in lines_of(path).enumerate() {
        let line = &line;
        let p = line.get("payload").unwrap_or(&Value::Null);
        let ptype = p.get("type").and_then(Value::as_str);
        match line.get("type").and_then(Value::as_str) {
            Some("turn_context") => {
                if let Some(m) = p.get("model").and_then(Value::as_str) {
                    model = intern(m);
                }
            }
            Some("response_item") => match ptype {
                Some("message") => {
                    let bucket = match p.get("role").and_then(Value::as_str) {
                        Some("user") => PROMPTS,
                        Some("developer") => INSTRUCTIONS,
                        _ => continue,
                    };
                    chars[bucket] += p.get("content").map_or(0, text_chars);
                }
                Some("function_call" | "custom_tool_call") => {
                    let (Some(call), Some(name)) = (
                        p.get("call_id").and_then(Value::as_str),
                        p.get("name").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    if call.len() > LONGEST_ID {
                        continue;
                    }
                    names.insert(call.to_string(), name.to_string());
                    if name != "exec" {
                        continue;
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
                if !recorded && !counted {
                    r.thread.uncounted = r.thread.counts.len();
                }
                recorded = true;
                counted = false;
                let response = p.get("response_id").and_then(Value::as_str);
                let Some(response) = response.filter(|r| r.len() <= LONGEST_ID) else {
                    r.partial = true;
                    continue;
                };
                let counts = ["input_tokens", "output_tokens", "total_tokens"];
                let (Some(u), Some(ts)) = (usage_with(p.get("usage"), &counts), ts_of(line)) else {
                    r.partial = true;
                    if let Some(ts) = ts_of(line) {
                        r.missing.push(ts);
                    }
                    continue;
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
                let sources = counts.sources(&mut previous, &mut chars);
                let request = counts.pending(&id, ts, model, tier, sources);
                r.requests.push((Some(response.to_string()), request));
            }
            Some("event_msg") => match ptype {
                Some("token_count") => {
                    readings(line, p, &mut r.readings);
                    let Some(counts) = token_count(p, &mut total) else {
                        continue;
                    };
                    let Some(ts) = ts_of(line) else {
                        if counted {
                            r.partial = true;
                        }
                        continue;
                    };
                    r.thread.counts.push((ts, counts));
                    // Codex numbers a log's lines from 0, on each line where
                    // it does.
                    let ordinal = line.get("ordinal").and_then(Value::as_u64);
                    if own_from.is_some_and(|own| ordinal.unwrap_or(at as u64) < own) {
                        r.thread.before_own = Some(r.thread.counts.len());
                    }
                    if !counted {
                        continue;
                    }
                    if counts.written > 0 {
                        r.partial = true;
                    }
                    r.thread.from_counts.push(r.requests.len());
                    let sources = counts.sources(&mut previous, &mut chars);
                    let request = counts.pending(&id, ts, model, tier, sources);
                    r.requests.push((None, request));
                }
                Some("thread_settings_applied") => {
                    tier = match p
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
                    if let Some(ts) = ts_of(line).filter(|&ts| limit && ts >= since) {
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
    (Some(r), skipped)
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
