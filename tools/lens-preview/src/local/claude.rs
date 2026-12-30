//! Claude Code: `<root>/projects/<project>/<session>.jsonl`, plus each
//! session's `<session>/subagents/**/*.jsonl`, which includes workflow
//! agents under `subagents/workflows/<run>/`.
//!
//! One API response is written as several lines (one per content block),
//! and resumed or forked sessions copy earlier lines into new files. So a
//! request is one message id and `requestId` across all files (see
//! `request_key`, and `copy_mark` for lines with no `requestId`): it belongs
//! to the session whose file holds its earliest line, and its usage and
//! model are its line with the most tokens in all, because lines are written
//! as the response streams.

use super::{
    intern, jsonl_in, jsonl_under, lines_of, number_of, plausible_epoch, scan_files, split, stops,
    subdirs, text_at, text_chars, ts_of, u64_at, usage_with, workspace_of, Found, History, Lines,
    Refusal, Req, UseEvent,
};
use crate::data::BUCKETS;
use crate::pricing::{self, Tier, Usage};
use serde_json::Value;
use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const AGENT: &str = "Claude";
const N: usize = BUCKETS.len();

/// Bucket indices into `BUCKETS`.
const FILE_READS: usize = 0;
const SHELL: usize = 1;
const MCP: usize = 3;
const SKILLS: usize = 4;
const INSTRUCTIONS: usize = 5;
const HOOKS: usize = 6;
const PROMPTS: usize = 7;
const OTHER: usize = 8;

fn tool_bucket(name: &str) -> usize {
    match name {
        "Read" | "Grep" | "Glob" => FILE_READS,
        "Bash" | "PowerShell" => SHELL,
        "Skill" => SKILLS,
        _ if name.starts_with("mcp__") => MCP,
        _ => OTHER,
    }
}

/// `mcp__<server>__<tool>` → server.
fn mcp_server(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("mcp__")?;
    rest.split("__").next().filter(|s| !s.is_empty())
}

/// What a file holds, in order: blocks entering context and the requests
/// they lead up to.
enum Event {
    Block(usize, u64),
    Request(String),
}

/// What one file holds, read on its own, or several files joined.
#[derive(Default)]
struct FileRead {
    found: Found,
    best: HashMap<String, Best>,
    events: Vec<Event>,
    /// Results in `events` (by index) for a tool call this file doesn't
    /// hold: a resumed session's call can sit in an earlier file.
    unmatched: Vec<(usize, String)>,
    /// Tool call id to tool name.
    tools: HashMap<String, String>,
    /// MCP call id to its request and server.
    mcp_calls: HashMap<String, (String, String)>,
    skills: Vec<Pending>,
    refused: Vec<Refusal>,
    /// This file's lines with no request id: what a copy keeps of the line
    /// (see `copy_mark`) and the line's request key.
    marks: Vec<(String, String)>,
    /// Every joined file's marks, and the request each one belongs to.
    marked: HashMap<String, String>,
    /// Request keys that turned out to be copies, and what they copied.
    copies: HashMap<String, String>,
}

impl FileRead {
    /// The same again, for a file that is joined more than once. Its blocks
    /// aren't kept (see `Reader`), so there are none to copy.
    fn again(&self) -> FileRead {
        FileRead {
            found: self.found.again(),
            best: self.best.clone(),
            mcp_calls: self.mcp_calls.clone(),
            skills: self.skills.clone(),
            refused: self.refused.clone(),
            marks: self.marks.clone(),
            ..FileRead::default()
        }
    }

    /// Adds the next file, in file order, which gives what reading the two
    /// one after the other would. Returns the file's events, its results
    /// matched to calls in earlier files.
    fn join(&mut self, mut file: FileRead, found: &mut Found) -> Vec<Event> {
        self.name_copies(&mut file);
        for (at, call) in file.unmatched {
            if let (Event::Block(bucket, _), Some(name)) =
                (&mut file.events[at], self.tools.get(&call))
            {
                *bucket = tool_bucket(name);
            }
        }
        found.absorb(file.found);
        // In key order: when two of the file's requests turn out to be copies
        // of one, a tie between them must fall the same way on every run.
        let mut best: Vec<_> = file.best.into_iter().collect();
        best.sort_by(|a, b| a.0.cmp(&b.0));
        for (mut key, line) in best {
            self.rename(&mut key);
            match self.best.entry(key) {
                Entry::Vacant(e) => {
                    e.insert(line);
                }
                Entry::Occupied(mut e) => e.get_mut().take_better(line),
            }
        }
        self.tools.extend(file.tools);
        for (call, server) in file.mcp_calls {
            self.mcp_calls.entry(call).or_insert(server);
        }
        self.skills.extend(file.skills);
        self.refused.extend(file.refused);
        file.events
    }

    /// Finds the requests with no request id that this file copied from an
    /// earlier one, and calls them by the key they have there.
    fn name_copies(&mut self, file: &mut FileRead) {
        for (mark, key) in &file.marks {
            if let Some(first) = self.marked.get(mark) {
                // A request already counted on its own stays one.
                if first != key && !self.best.contains_key(key) {
                    self.copies
                        .entry(key.clone())
                        .or_insert_with(|| first.clone());
                }
            }
        }
        for (mark, mut key) in file.marks.drain(..) {
            self.rename(&mut key);
            self.marked.entry(mark).or_insert(key);
        }
        for event in &mut file.events {
            if let Event::Request(key) = event {
                self.rename(key);
            }
        }
        for (key, _) in file.mcp_calls.values_mut() {
            self.rename(key);
        }
        for skill in &mut file.skills {
            self.rename(&mut skill.request);
        }
    }

    fn rename(&self, key: &mut String) {
        if let Some(first) = self.copies.get(key) {
            key.clone_from(first);
        }
    }
}

#[derive(Clone)]
struct Best {
    /// The earliest line: its time, session and file.
    first: (i64, String, usize),
    /// The folder that line was written in.
    folder: &'static str,
    usage: Spent,
    model: &'static str,
    subagent: bool,
}

impl Best {
    /// Takes in a later-read line (or file's lines) of the same request: the
    /// earliest line places it, the one with the most tokens counts.
    fn take_better(&mut self, line: Best) {
        if line.first.0 < self.first.0 {
            self.first = line.first;
            self.folder = line.folder;
            self.subagent = line.subagent;
        }
        if line.usage.weight() > self.usage.weight() {
            self.usage = line.usage;
            self.model = line.model;
        }
    }
}

/// What a `usage` field says that Lens counts, without the rest of it: the
/// live page keeps one for every request.
#[derive(Clone, Copy)]
struct Spent {
    /// As in `TOKENS`.
    tokens: [u64; 4],
    /// Cache writes kept for 5 minutes and for an hour, if the log splits
    /// them.
    writes: Option<[u64; 2]>,
    speed: Speed,
    us_only: bool,
    standard_service: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Speed {
    Unsaid,
    Standard,
    Fast,
    Other,
}

impl Spent {
    fn of(usage: &Value) -> Self {
        let says = |k: &str| usage.get(k).and_then(Value::as_str);
        Spent {
            tokens: TOKENS.map(|k| u64_at(usage, k)),
            writes: usage.get("cache_creation").map(|split| {
                ["ephemeral_5m_input_tokens", "ephemeral_1h_input_tokens"].map(|k| u64_at(split, k))
            }),
            speed: match says("speed") {
                None => Speed::Unsaid,
                Some("standard") => Speed::Standard,
                Some("fast") => Speed::Fast,
                Some(_) => Speed::Other,
            },
            us_only: says("inference_geo") == Some("us"),
            standard_service: says("service_tier").is_none_or(|v| v == "standard"),
        }
    }

    fn output(&self) -> u64 {
        self.tokens[1]
    }

    fn context(&self) -> u64 {
        self.tokens[0] + self.tokens[2] + self.tokens[3]
    }

    /// Lines of one request grow as the response streams, so the one with the
    /// most tokens in all counts. On a tie, the one that says more: its speed,
    /// then the split of its cache writes. A full tie keeps the earlier line.
    fn weight(&self) -> (u64, u8, bool) {
        let speed = match self.speed {
            Speed::Fast => 2,
            Speed::Standard => 1,
            Speed::Unsaid | Speed::Other => 0,
        };
        (self.tokens.iter().sum(), speed, self.writes.is_some())
    }
}

#[derive(Clone)]
struct Pending {
    request: String,
    kind: &'static str,
    name: String,
}

/// One log file: its path, the session its folder or name gives it, and
/// whether it is a subagent's.
pub(super) type Log = (PathBuf, String, bool);

/// Every log under `root`, and the ids of the sessions that have a file of
/// their own, opened or not: a subagent line naming one of them belongs to
/// it.
pub(super) fn logs(root: &Path) -> (Vec<Log>, HashSet<String>) {
    let mut top: Vec<Log> = Vec::new();
    let mut subagents: Vec<Log> = Vec::new();
    for project in subdirs(&root.join("projects")) {
        for file in jsonl_in(&project) {
            let id = file.file_stem().unwrap().to_string_lossy().into_owned();
            top.push((file, id, false));
        }
        for folder in subdirs(&project) {
            let id = folder.file_name().unwrap().to_string_lossy().into_owned();
            for file in jsonl_under(&folder.join("subagents")) {
                subagents.push((file, id.clone(), true));
            }
        }
    }
    let known = top.iter().map(|(_, id, _)| id.clone()).collect();
    top.extend(subagents);
    (top, known)
}

/// The order files are joined in: sessions before subagents, each by when
/// the file was made.
pub(super) fn sort(files: &mut [Log], created: impl Fn(&Path) -> Option<SystemTime>) {
    files.sort_by_cached_key(|(f, _, subagent)| (*subagent, created(f), f.clone()));
}

pub(super) fn read(root: &Path, history: History, found: &mut Found) {
    let (mut files, known) = logs(root);
    files.retain(|(f, _, _)| history.opens(f));
    sort(&mut files, |f| {
        std::fs::metadata(f).and_then(|m| m.created()).ok()
    });

    found.opening(files.len());
    let paths: Vec<&Path> = files.iter().map(|(f, _, _)| f.as_path()).collect();
    let mut joined = FileRead::default();
    let mut events: Vec<Vec<Event>> = Vec::new();
    scan_files(
        &paths,
        found,
        |index| {
            let (path, folder, is_subagent) = &files[index];
            read_file(path, folder, *is_subagent, index, &known)
        },
        |file, found| events.push(joined.join(file, found)),
    );
    count(joined, &events, history, found);
}

/// `read`, from files read before: `readers` in the order of `sort`.
pub(super) fn read_again<'a>(
    readers: impl Iterator<Item = &'a Reader>,
    history: History,
    found: &mut Found,
) {
    let mut joined = FileRead::default();
    for reader in readers {
        joined.join(reader.read.again(), found);
    }
    count(joined, &[], history, found);
}

/// Counts what every file joined holds. `events` are each file's, and give
/// the token sources; with none, those stay 0.
fn count(joined: FileRead, events: &[Vec<Event>], history: History, found: &mut Found) {
    let FileRead {
        best,
        mcp_calls,
        skills,
        mut refused,
        ..
    } = joined;
    refused.retain(|r| r.ts >= history.since);
    found.files_read();

    // Estimate token sources per request, from the file that owns it.
    let mut sources: HashMap<String, [u64; N]> = HashMap::new();
    for (index, file_events) in events.iter().enumerate() {
        let mut pending = [0u64; N];
        let mut previous: Option<(u64, u64)> = None;
        for event in file_events {
            match event {
                Event::Block(bucket, chars) => pending[*bucket] += chars,
                Event::Request(key) => {
                    let b = &best[key];
                    let context = b.usage.context();
                    let growth = match previous {
                        None => context,
                        Some((ctx, out)) => context.saturating_sub(ctx + out),
                    };
                    if b.first.2 == index {
                        sources
                            .entry(key.clone())
                            .or_insert(split(growth, &pending));
                    }
                    pending = [0; N];
                    previous = Some((context, b.usage.output()));
                }
            }
        }
    }

    // By the request's time (its earliest line with usage, as on `Req`),
    // ties by request id: `best`'s own order changes
    // from run to run.
    let mut order: Vec<(&String, &Best)> = best.iter().collect();
    order.sort_by(|a, b| (a.1.first.0, a.0).cmp(&(b.1.first.0, b.0)));
    for (key, b) in order {
        let u = &b.usage;
        let [fresh, output, cache_read, write] = u.tokens;
        // Logs from before 1-hour caching carry no 5-minute / 1-hour split:
        // their whole write was a 5-minute write, as ccusage and
        // session-scanner price it.
        let [write_5m, write_1h] = u.writes.unwrap_or([write, 0]);
        let usage = Usage {
            fresh,
            cache_read,
            write_5m,
            write_1h,
            output,
        };
        // Fast mode multiplies the price; any other speed or service tier
        // has no rate Lens knows.
        let tier = match u.speed {
            Speed::Unsaid | Speed::Standard => Some(Tier::Standard),
            Speed::Fast => Some(Tier::Fast),
            Speed::Other => None,
        };
        let region = if u.us_only { pricing::US_ONLY } else { 1.0 };
        // A split that doesn't add up to the write can't be priced: the two
        // rates differ.
        let split_known = write == 0 || usage.write_5m + usage.write_1h == write;
        let cost = tier
            .filter(|_| split_known && u.standard_service)
            .and_then(|tier| pricing::price_at(b.model, &usage, tier, b.first.0))
            .map(|c| c.map(|cents| cents * region));
        let clamp = |v: u64| v.min(u64::from(u32::MAX)) as u32;
        found.requests.push(Req {
            agent: AGENT,
            session: b.first.1.clone(),
            ts: b.first.0,
            worker: if b.subagent { "Subagent" } else { "Main" },
            model: b.model,
            tokens: [
                clamp(usage.fresh),
                clamp(usage.cache_read),
                clamp(write),
                clamp(usage.output),
            ],
            cost,
            sources: sources.get(key).copied().unwrap_or([0; N]),
            folder: b.folder,
            id: request_number(key, b.first.0),
        });
    }

    found.limit_hits += stops(refused, found, AGENT);

    // Skill uses once per request and skill; MCP uses once per call.
    let mut once: HashSet<(String, String)> = HashSet::new();
    for p in skills {
        if let Some(b) = best.get(&p.request) {
            if once.insert((p.request.clone(), p.name.clone())) {
                found.uses.push(UseEvent {
                    agent: AGENT,
                    session: b.first.1.clone(),
                    ts: b.first.0,
                    kind: p.kind,
                    name: p.name,
                    copy: "unknown",
                    estimated: false,
                });
            }
        }
    }
    for (request, server) in mcp_calls.into_values() {
        if let Some(b) = best.get(&request) {
            found.uses.push(UseEvent {
                agent: AGENT,
                session: b.first.1.clone(),
                ts: b.first.0,
                kind: "MCP",
                name: server,
                copy: "unknown",
                estimated: false,
            });
        }
    }
}

/// Reads one file on its own.
fn read_file(
    path: &Path,
    folder: &str,
    is_subagent: bool,
    index: usize,
    known: &HashSet<String>,
) -> FileRead {
    let mut reader = Reader::new(folder, is_subagent, index);
    reader.keep_blocks = true;
    reader.go_on(&mut lines_of(path), known);
    reader.read
}

/// One file, read as far as its lines went. The live page keeps it, and goes
/// on from there when the file grows. It shows no token sources, so there the
/// blocks that they come from aren't kept.
pub(super) struct Reader {
    folder: String,
    is_subagent: bool,
    index: usize,
    keep_blocks: bool,
    read: FileRead,
    current: Option<String>,
    /// invoked_skills seen before any request in this file.
    waiting: Vec<String>,
    /// Other sessions its lines name, and whether they had a file.
    named: HashMap<String, bool>,
    /// The folder its last request was made in.
    cwd: &'static str,
}

impl Reader {
    pub(super) fn new(folder: &str, is_subagent: bool, index: usize) -> Self {
        Reader {
            folder: folder.to_string(),
            is_subagent,
            index,
            keep_blocks: false,
            read: FileRead::default(),
            current: None,
            waiting: Vec::new(),
            named: HashMap::new(),
            cwd: "",
        }
    }

    /// Whether each session its lines name still has a file, or still has
    /// none. When that changes, its lines belong elsewhere.
    pub(super) fn holds(&self, known: &HashSet<String>) -> bool {
        self.named
            .iter()
            .all(|(id, had)| known.contains(id) == *had)
    }

    /// Reads the lines that come next.
    pub(super) fn go_on(&mut self, lines: &mut Lines, known: &HashSet<String>) {
        for line in lines.by_ref() {
            self.line(&line, known);
        }
        if lines.broken {
            self.read.found.meta(AGENT, &self.folder).partial = true;
        }
        if lines.unopened {
            self.read.found.skipped.unopened += 1;
        }
    }

    fn line(&mut self, line: &Value, known: &HashSet<String>) {
        let FileRead {
            found,
            best,
            events,
            unmatched,
            tools,
            mcp_calls,
            skills,
            refused,
            marks,
            ..
        } = &mut self.read;
        let (folder, is_subagent, index) = (&self.folder, self.is_subagent, self.index);
        let (current, waiting, keep_blocks) =
            (&mut self.current, &mut self.waiting, self.keep_blocks);
        let session = match line.get("sessionId").and_then(Value::as_str) {
            Some(id) if is_subagent && id != folder => {
                let has = known.contains(id);
                self.named.entry(id.to_string()).or_insert(has);
                if has { id } else { folder }.to_string()
            }
            _ => folder.to_string(),
        };
        if let Some(ws) = line
            .get("cwd")
            .and_then(Value::as_str)
            .and_then(workspace_of)
        {
            found.meta(AGENT, &session).workspace.get_or_insert(ws);
        }
        match line.get("type").and_then(Value::as_str) {
            Some("pr-link") if !keep_blocks => {
                let trace = found.traces.entry((AGENT, session)).or_default();
                trace.pull(line);
            }
            Some("custom-title") => title(found, &session, line, "customTitle"),
            Some("ai-title") => title(found, &session, line, "aiTitle"),
            Some("assistant") => {
                if let Some(cwd) = text_at(line, "cwd") {
                    self.cwd = intern(cwd);
                }
                if let Some(ts) = ts_of(line).filter(|_| !keep_blocks) {
                    let calls = blocks(line).filter(|b| text_at(b, "type") == Some("tool_use"));
                    for call in calls {
                        let trace = found.traces.entry((AGENT, session.clone())).or_default();
                        trace.claude_call(ts, self.cwd, call);
                    }
                }
                let Some(key) = assistant(
                    line,
                    &session,
                    (index, self.cwd),
                    is_subagent,
                    best,
                    refused,
                    marks,
                    found,
                ) else {
                    return;
                };
                if current.as_ref() != Some(&key) {
                    if keep_blocks {
                        events.push(Event::Request(key.clone()));
                    }
                    *current = Some(key.clone());
                    for name in waiting.drain(..) {
                        skills.push(Pending {
                            request: key.clone(),
                            kind: "skill",
                            name,
                        });
                    }
                }
                for block in blocks(line) {
                    if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                        continue;
                    }
                    let (Some(id), Some(name)) = (
                        block.get("id").and_then(Value::as_str),
                        block.get("name").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    if keep_blocks {
                        tools.insert(id.to_string(), name.to_string());
                    }
                    if name == "Skill" {
                        if let Some(skill) = block.pointer("/input/skill").and_then(Value::as_str) {
                            skills.push(Pending {
                                request: key.clone(),
                                kind: "skill",
                                name: skill.to_string(),
                            });
                        }
                    } else if let Some(server) = mcp_server(name) {
                        mcp_calls
                            .entry(id.to_string())
                            .or_insert((key.clone(), server.to_string()));
                    }
                }
            }
            Some("user") if keep_blocks => match line.pointer("/message/content") {
                Some(Value::String(text)) => {
                    events.push(Event::Block(PROMPTS, text.chars().count() as u64))
                }
                Some(Value::Array(items)) => {
                    for block in items {
                        match block.get("type").and_then(Value::as_str) {
                            Some("tool_result") => {
                                let call = block.get("tool_use_id").and_then(Value::as_str);
                                let name = call.and_then(|id| tools.get(id));
                                if let (Some(id), None) = (call, name) {
                                    unmatched.push((events.len(), id.to_string()));
                                }
                                let bucket = tool_bucket(name.map_or("", String::as_str));
                                let chars = block.get("content").map_or(0, text_chars);
                                events.push(Event::Block(bucket, chars));
                            }
                            Some("text") => events.push(Event::Block(
                                PROMPTS,
                                block.get("text").map_or(0, text_chars),
                            )),
                            _ => {}
                        }
                    }
                }
                _ => {}
            },
            Some("attachment") => {
                let Some(a) = line.get("attachment") else {
                    return;
                };
                let field = |k: &str| a.get(k).map_or(0, text_chars);
                let block = match a.get("type").and_then(Value::as_str) {
                    Some("invoked_skills") => {
                        for name in a
                            .get("skills")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|s| s.get("name").and_then(Value::as_str))
                        {
                            match &*current {
                                Some(key) => skills.push(Pending {
                                    request: key.clone(),
                                    kind: "skill",
                                    name: name.to_string(),
                                }),
                                None => waiting.push(name.to_string()),
                            }
                        }
                        Some((SKILLS, field("skills")))
                    }
                    Some("skill_listing") => Some((SKILLS, field("content"))),
                    Some("instructions") => Some((INSTRUCTIONS, field("files"))),
                    Some("file") => Some((INSTRUCTIONS, field("content"))),
                    Some("hook_additional_context") => Some((HOOKS, field("content"))),
                    // prompt_snapshot, deferred_tools_*, hook_success and
                    // reminders: whether they reach the model is
                    // unverified, so they aren't counted.
                    _ => None,
                };
                if let Some((bucket, chars)) = block.filter(|_| keep_blocks) {
                    events.push(Event::Block(bucket, chars));
                }
            }
            _ => {}
        }
    }
}

fn title(found: &mut Found, session: &str, line: &Value, key: &str) {
    if let Some(t) = line
        .get(key)
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        found.meta(AGENT, session).title = Some(t.to_string());
    }
}

fn blocks(line: &Value) -> impl Iterator<Item = &Value> {
    line.pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Records one assistant line. Returns its request key, or None for
/// placeholder and error lines, which are read only for limit stops.
#[allow(clippy::too_many_arguments)]
fn assistant(
    line: &Value,
    session: &str,
    (file, folder): (usize, &'static str),
    in_subagent_file: bool,
    best: &mut HashMap<String, Best>,
    refused: &mut Vec<Refusal>,
    marks: &mut Vec<(String, String)>,
    found: &mut Found,
) -> Option<String> {
    let model = line.pointer("/message/model").and_then(Value::as_str);
    let ts = ts_of(line);
    let error = line.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true);
    if model == Some("<synthetic>") || error {
        if let Some(ts) = ts {
            refused.extend(refusal(line, ts));
        }
        return None;
    }
    let (Some(key), Some(ts)) = (request_key(line, session), ts) else {
        found.meta(AGENT, session).missing_at(ts);
        return None;
    };
    let Some(usage) = usage_with(
        line.pointer("/message/usage"),
        &["input_tokens", "output_tokens"],
    ) else {
        found.meta(AGENT, session).missing_at(Some(ts));
        return None;
    };
    marks.extend(copy_mark(line, usage).map(|mark| (mark, key.clone())));
    let usage = Spent::of(usage);
    let model = model.unwrap_or("unknown");
    let subagent =
        in_subagent_file || line.get("isSidechain").and_then(Value::as_bool) == Some(true);
    let entry = best.entry(key.clone()).or_insert_with(|| Best {
        first: (ts, session.to_string(), file),
        folder,
        usage,
        model: intern(model),
        subagent,
    });
    // As `take_better`, copying only what wins.
    if ts < entry.first.0 {
        entry.first = (ts, session.to_string(), file);
        entry.folder = folder;
        entry.subagent = subagent;
    }
    if usage.weight() > entry.usage.weight() {
        entry.usage = usage;
        entry.model = intern(model);
    }
    Some(key)
}

/// The plan limit that turned this line's request away: the 5-hour one or a
/// weekly one. When both did, the one that resets last is what keeps work
/// stopped.
fn refusal(line: &Value, ts: i64) -> Option<Refusal> {
    [
        line.get("quotaLimits"),
        line.pointer("/apiErrorParams/rate_limit_info"),
    ]
    .into_iter()
    .flatten()
    .flat_map(|v| match v {
        Value::Array(items) => items.iter().collect::<Vec<_>>(),
        other => vec![other],
    })
    .filter(|limit| limit.get("status").and_then(Value::as_str) == Some("rejected"))
    .filter_map(|limit| {
        let name = limit.get("rateLimitType").and_then(Value::as_str)?;
        let resets_at = limit.get("resetsAt").and_then(Value::as_i64);
        (name == "five_hour" || name.starts_with("seven_day")).then(|| Refusal {
            limit: name.to_string(),
            ts,
            resets_at: resets_at.filter(|&t| plausible_epoch(t)),
        })
    })
    .max_by_key(|r| r.resets_at)
}

/// Which lines are one request, as ccusage decides (and session-scanner
/// after it): the message id with its request id. Without a request id, a
/// real message id (`msg_`, `resp_`) is one request within a session, and
/// any other id is one only with the same timestamp too, since gateways
/// reuse placeholder ids. A line with a request id but no message id is one
/// request with every other line of that request id.
fn request_key(line: &Value, session: &str) -> Option<String> {
    let request = line.get("requestId").and_then(Value::as_str);
    let Some(id) = line.pointer("/message/id").and_then(Value::as_str) else {
        return request.map(|r| format!("{r}\0"));
    };
    if let Some(r) = request {
        return Some(format!("{r}\0{id}"));
    }
    let session = line
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or(session);
    if id.starts_with("msg_") || id.starts_with("resp_") {
        Some(format!("\0{id}\0{session}"))
    } else {
        let stamp = line.get("timestamp").and_then(Value::as_str).unwrap_or("");
        Some(format!("\0{id}\0{session}\0{stamp}"))
    }
}

/// A request's number for days that are saved, from its `request_key`. A copy
/// keeps the request id, or without one the message id and time, but not the
/// session.
fn request_number(key: &str, ts: i64) -> u64 {
    let Some(rest) = key.strip_prefix('\0') else {
        return number_of(&[key.as_bytes()]);
    };
    let mut parts = rest.split('\0');
    let (message, ts) = (parts.next().unwrap_or(rest), ts.to_string());
    let stamp = parts.nth(1).unwrap_or(&ts);
    number_of(&[message.as_bytes(), stamp.as_bytes()])
}

/// What a line with no request id keeps when a resumed or forked session
/// copies it under its own session id: its message id, time and tokens.
/// ccusage counts such a copy again, once per session; Lens doesn't. The id
/// alone won't do, since some gateways reuse ids.
fn copy_mark(line: &Value, usage: &Value) -> Option<String> {
    if line.get("requestId").and_then(Value::as_str).is_some() {
        return None;
    }
    let id = line.pointer("/message/id").and_then(Value::as_str)?;
    let stamp = line.get("timestamp").and_then(Value::as_str)?;
    let [fresh, output, read, write] = TOKENS.map(|k| u64_at(usage, k));
    Some(format!("{id}\0{stamp}\0{fresh}\0{output}\0{read}\0{write}"))
}

/// The four token counts of a `usage` field.
const TOKENS: [&str; 4] = [
    "input_tokens",
    "output_tokens",
    "cache_read_input_tokens",
    "cache_creation_input_tokens",
];
