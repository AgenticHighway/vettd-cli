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

use super::unfinished::{Left, Trace};
use super::{
    intern, jsonl_in, jsonl_under, lines_of, plausible_epoch, scan_files, split, stops, subdirs,
    text_chars, ts_of, u64_at, usage_with, workspace_of, Found, History, Refusal, Req, UseEvent,
    MAX_TOKENS,
};
use crate::data::BUCKETS;
use crate::pricing::{self, Tier, Usage};
use serde_json::Value;
use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::path::{Path, PathBuf};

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

/// Tools that ask the person something and wait for the answer.
const ASKS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

/// Follows one thread's lines, to tell how it was left.
#[derive(Default)]
struct Ending {
    /// The latest response's calls with no result yet, and whether each is a
    /// question to the person.
    open: HashMap<String, bool>,
    response: Option<String>,
    /// Edits with no result yet: one that fails changes nothing.
    edits: HashMap<String, (String, i64)>,
    trace: Trace,
}

impl Ending {
    /// Notes the edits a line asks for or reports on.
    fn edits(&mut self, line: &Value) {
        for block in blocks(line) {
            let id = |k: &str| block.get(k).and_then(Value::as_str);
            if let (Some(call), Some(file), Some(ts)) = (id("id"), edited(block), ts_of(line)) {
                self.edits.insert(call.into(), (file.into(), ts));
            } else if let Some((file, ts)) = id("tool_use_id").and_then(|c| self.edits.remove(c)) {
                if block.get("is_error").and_then(Value::as_bool) != Some(true) {
                    self.trace.edit(&file, ts);
                }
            }
        }
    }

    /// Takes in a line of the session's own thread.
    fn take(&mut self, line: &Value) {
        let text = |k: &str| line.get(k).and_then(Value::as_str).map(str::to_string);
        self.trace.cwd = text("cwd").or(self.trace.cwd.take());
        self.trace.branch = text("gitBranch").or(self.trace.branch.take());
        let Some(ts) = ts_of(line) else { return };
        let left = match line.get("type").and_then(Value::as_str) {
            Some("assistant") => self.answered(line, ts),
            Some("user") => self.told(line),
            _ => None,
        };
        // Until it has answered once there is nothing to go back to.
        if let (Some(left), Some(_)) = (left, &self.response) {
            self.trace.left = left;
            self.trace.used(ts);
        }
    }

    fn answered(&mut self, line: &Value, ts: i64) -> Option<Left> {
        let id = |at: &str| line.pointer(at).and_then(Value::as_str);
        let error = line.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true);
        if error || id("/message/model") == Some("<synthetic>") {
            let limit = refusal(line, ts).map(|_| Left::Limit);
            return limit.or(error.then_some(Left::Cut));
        }
        // A new response: what the last one still waited for is over.
        let response = id("/message/id").unwrap_or_default();
        if self.response.as_deref() != Some(response) {
            self.open.clear();
            self.response = Some(response.to_string());
        }
        let mut said = false;
        for block in blocks(line) {
            let id = |k: &str| block.get(k).and_then(Value::as_str);
            match (id("type"), id("id"), id("name")) {
                (Some("tool_use"), Some(call), Some(name)) => {
                    self.open.insert(call.to_string(), ASKS.contains(&name));
                }
                (Some("text"), ..) => said = true,
                _ => {}
            }
        }
        // A response comes a block at a time, so one that ends in a thought,
        // or before the call it was about to make, was cut off.
        let whole = said && id("/message/stop_reason") != Some("tool_use");
        Some(self.waiting(if whole { Left::Done } else { Left::Cut }))
    }

    fn told(&mut self, line: &Value) -> Option<Left> {
        let texts = blocks(line).filter_map(|b| b.get("text").and_then(Value::as_str));
        let said = line.pointer("/message/content").and_then(Value::as_str);
        let texts: Vec<&str> = texts.chain(said).collect();
        if texts
            .iter()
            .any(|t| t.starts_with("[Request interrupted by user"))
        {
            self.open.clear();
            return Some(Left::Done);
        }
        let results: Vec<&str> = blocks(line)
            .filter_map(|b| b.get("tool_use_id").and_then(Value::as_str))
            .collect();
        if results.is_empty() {
            // A prompt. Claude Code's own notes, and commands like /exit,
            // are marked, or start with a tag.
            let note = |k: &str| line.get(k).and_then(Value::as_bool) == Some(true);
            let own = note("isMeta") || note("isCompactSummary");
            let asked = !own && texts.iter().any(|t| !t.trim_start().starts_with('<'));
            return asked.then_some(Left::Cut);
        }
        for call in results {
            self.open.remove(call);
        }
        Some(self.waiting(Left::Cut))
    }

    /// How it is left while calls wait for results, or `none` if none does.
    fn waiting(&self, none: Left) -> Left {
        if self.open.is_empty() {
            none
        } else if self.open.values().any(|&asks| asks) {
            Left::Question
        } else {
            Left::Cut
        }
    }
}

/// The file an edit tool's call names.
fn edited(block: &Value) -> Option<&str> {
    let input = match block.get("name").and_then(Value::as_str)? {
        "Edit" | "MultiEdit" | "Write" => "/input/file_path",
        "NotebookEdit" => "/input/notebook_path",
        _ => return None,
    };
    block.pointer(input).and_then(Value::as_str)
}

impl FileRead {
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

struct Best {
    /// The earliest line: its time, session and file.
    first: (i64, String, usize),
    output: u64,
    usage: Value,
    model: String,
    subagent: bool,
}

impl Best {
    /// Takes in a later-read line (or file's lines) of the same request: the
    /// earliest line places it, the one with the most tokens counts.
    fn take_better(&mut self, line: Best) {
        if line.first.0 < self.first.0 {
            self.first = line.first;
            self.subagent = line.subagent;
        }
        if weight(&line.usage) > weight(&self.usage) {
            self.output = line.output;
            self.usage = line.usage;
            self.model = line.model;
        }
    }
}

struct Pending {
    request: String,
    kind: &'static str,
    name: String,
}

pub(super) fn read(root: &Path, history: History, found: &mut Found) {
    let projects = root.join("projects");
    // Top-level session files that exist on disk, opened or not: a
    // subagent line naming one of them belongs to it.
    let mut top: Vec<(PathBuf, String)> = Vec::new();
    let mut subagents: Vec<(PathBuf, String)> = Vec::new();
    for project in subdirs(&projects) {
        for file in jsonl_in(&project) {
            let id = file.file_stem().unwrap().to_string_lossy().into_owned();
            top.push((file, id));
        }
        for folder in subdirs(&project) {
            let id = folder.file_name().unwrap().to_string_lossy().into_owned();
            for file in jsonl_under(&folder.join("subagents")) {
                subagents.push((file, id.clone()));
            }
        }
    }
    let known: HashSet<String> = top.iter().map(|(_, id)| id.clone()).collect();
    let files: Vec<(PathBuf, String, bool)> = top
        .into_iter()
        .map(|(f, id)| (f, id, false))
        .chain(subagents.into_iter().map(|(f, id)| (f, id, true)))
        .filter(|(f, _, _)| history.opens(f))
        .collect();
    let mut files = files;
    files.sort_by_cached_key(|(f, _, subagent)| {
        let created = std::fs::metadata(f).and_then(|m| m.created()).ok();
        (*subagent, created, f.clone())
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
            read_file(path, folder, *is_subagent, index, &known, history.since)
        },
        |file, found| events.push(joined.join(file, found)),
    );
    let FileRead {
        best,
        mcp_calls,
        skills,
        refused,
        ..
    } = joined;
    found.files_read();
    went_on_in_a_copy(&files, &events, found);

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
                    let context = u64_at(&b.usage, "input_tokens")
                        + u64_at(&b.usage, "cache_read_input_tokens")
                        + u64_at(&b.usage, "cache_creation_input_tokens");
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
                    previous = Some((context, b.output));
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
        let write = u64_at(u, "cache_creation_input_tokens");
        let split_5m = u.pointer("/cache_creation/ephemeral_5m_input_tokens");
        let split_1h = u.pointer("/cache_creation/ephemeral_1h_input_tokens");
        // Logs from before 1-hour caching carry no 5-minute / 1-hour split:
        // their whole write was a 5-minute write, as ccusage and
        // session-scanner price it.
        let (write_5m, write_1h) = match u.get("cache_creation") {
            None => (write, 0),
            Some(_) => (
                split_5m
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(MAX_TOKENS),
                split_1h
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(MAX_TOKENS),
            ),
        };
        let usage = Usage {
            fresh: u64_at(u, "input_tokens"),
            cache_read: u64_at(u, "cache_read_input_tokens"),
            write_5m,
            write_1h,
            output: b.output,
        };
        let says = |k: &str| u.get(k).and_then(Value::as_str);
        // Fast mode multiplies the price; any other speed or service tier
        // has no rate Lens knows.
        let tier = match says("speed") {
            None | Some("standard") => Some(Tier::Standard),
            Some("fast") => Some(Tier::Fast),
            Some(_) => None,
        };
        let region = match says("inference_geo") {
            Some("us") => pricing::US_ONLY,
            _ => 1.0,
        };
        let standard_service = says("service_tier").is_none_or(|v| v == "standard");
        // A split that doesn't add up to the write can't be priced: the two
        // rates differ.
        let split_known = write == 0 || usage.write_5m + usage.write_1h == write;
        let cost = tier
            .filter(|_| split_known && standard_service)
            .and_then(|tier| pricing::price_at(&b.model, &usage, tier, b.first.0))
            .map(|c| c.map(|cents| cents * region));
        let clamp = |v: u64| v.min(u64::from(u32::MAX)) as u32;
        found.requests.push(Req {
            agent: AGENT,
            session: b.first.1.clone(),
            ts: b.first.0,
            worker: if b.subagent { "Subagent" } else { "Main" },
            model: intern(&b.model),
            tokens: [
                clamp(usage.fresh),
                clamp(usage.cache_read),
                clamp(write),
                clamp(usage.output),
            ],
            cost,
            sources: sources.get(key).copied().unwrap_or([0; N]),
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

/// Forking a session copies its log into a new one and goes on there. The
/// first then isn't left where it stopped: its last request is in the copy.
fn went_on_in_a_copy(files: &[(PathBuf, String, bool)], events: &[Vec<Event>], found: &mut Found) {
    let requests = |i: usize| {
        events[i].iter().filter_map(|e| match e {
            Event::Request(key) => Some(key),
            Event::Block(..) => None,
        })
    };
    let main = || (0..files.len()).filter(|&i| !files[i].2);
    let mut ends: HashMap<&String, Vec<usize>> = HashMap::new();
    for i in main() {
        if let Some(end) = requests(i).next_back() {
            ends.entry(end).or_default().push(i);
        }
    }
    let last = |i: usize| {
        found
            .traces
            .get(&(AGENT, files[i].1.clone()))
            .map(|t| t.last)
    };
    let mut copied: Vec<usize> = Vec::new();
    for copy in main() {
        let ended = requests(copy).filter_map(|key| ends.get(key)).flatten();
        copied.extend(
            ended
                .copied()
                .filter(|&i| i != copy && last(i) < last(copy)),
        );
    }
    for i in copied {
        if let Some(t) = found.traces.get_mut(&(AGENT, files[i].1.clone())) {
            t.left = Left::Done;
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
    since: i64,
) -> FileRead {
    let mut read = FileRead::default();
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
    } = &mut read;
    let mut lines = lines_of(path);
    let mut current: Option<String> = None;
    let mut ending = Ending::default();
    // Edits belong to the session a subagent works for.
    let mut owner = folder.to_string();
    // invoked_skills seen before any request in this file.
    let mut waiting: Vec<String> = Vec::new();
    for line in lines.by_ref() {
        let line = &line;
        let session = match line.get("sessionId").and_then(Value::as_str) {
            Some(id) if is_subagent && known.contains(id) => id.to_string(),
            _ => folder.to_string(),
        };
        if let Some(ws) = line
            .get("cwd")
            .and_then(Value::as_str)
            .and_then(workspace_of)
        {
            found.meta(AGENT, &session).workspace.get_or_insert(ws);
        }
        let side = line.get("isSidechain").and_then(Value::as_bool) == Some(true);
        if !is_subagent && !side {
            ending.take(line);
        }
        ending.edits(line);
        if owner != session {
            owner.clone_from(&session);
        }
        match line.get("type").and_then(Value::as_str) {
            Some("custom-title") => title(found, &session, line, "customTitle"),
            Some("ai-title") => title(found, &session, line, "aiTitle"),
            Some("assistant") => {
                let Some(key) = assistant(
                    line,
                    &session,
                    index,
                    is_subagent,
                    best,
                    refused,
                    marks,
                    since,
                    found,
                ) else {
                    continue;
                };
                if current.as_ref() != Some(&key) {
                    events.push(Event::Request(key.clone()));
                    current = Some(key.clone());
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
                    tools.insert(id.to_string(), name.to_string());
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
            Some("user") => match line.pointer("/message/content") {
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
                    continue;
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
                            match &current {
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
                if let Some((bucket, chars)) = block {
                    events.push(Event::Block(bucket, chars));
                }
            }
            _ => {}
        }
    }
    if lines.broken {
        found.meta(AGENT, folder).partial = true;
    }
    if lines.unopened {
        found.skipped.unopened += 1;
    }
    // An edit cut off before its result may have been made: git will say.
    for (file, ts) in std::mem::take(&mut ending.edits).into_values() {
        ending.trace.edit(&file, ts);
    }
    found.traces.insert((AGENT, owner), ending.trace);
    read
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
    file: usize,
    in_subagent_file: bool,
    best: &mut HashMap<String, Best>,
    refused: &mut Vec<Refusal>,
    marks: &mut Vec<(String, String)>,
    since: i64,
    found: &mut Found,
) -> Option<String> {
    let model = line.pointer("/message/model").and_then(Value::as_str);
    let ts = ts_of(line);
    let error = line.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true);
    if model == Some("<synthetic>") || error {
        if let Some(ts) = ts.filter(|&t| t >= since) {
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
    let output = u64_at(usage, "output_tokens");
    let model = model.unwrap_or("unknown");
    let subagent =
        in_subagent_file || line.get("isSidechain").and_then(Value::as_bool) == Some(true);
    let entry = best.entry(key.clone()).or_insert_with(|| Best {
        first: (ts, session.to_string(), file),
        output,
        usage: usage.clone(),
        model: model.to_string(),
        subagent,
    });
    // As `take_better`, copying only what wins.
    if ts < entry.first.0 {
        entry.first = (ts, session.to_string(), file);
        entry.subagent = subagent;
    }
    if weight(usage) > weight(&entry.usage) {
        entry.output = output;
        entry.usage = usage.clone();
        entry.model = model.to_string();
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

/// Lines of one request grow as the response streams, so the one with the
/// most tokens in all counts. On a tie, the one that says more: its speed,
/// then the split of its cache writes. A full tie keeps the earlier line.
fn weight(usage: &Value) -> (u64, u8, bool) {
    let total = TOKENS
        .into_iter()
        .map(|k| u64_at(usage, k))
        .fold(0u64, u64::saturating_add);
    let speed = match usage.get("speed").and_then(Value::as_str) {
        Some("fast") => 2,
        Some("standard") => 1,
        _ => 0,
    };
    (total, speed, usage.get("cache_creation").is_some())
}
