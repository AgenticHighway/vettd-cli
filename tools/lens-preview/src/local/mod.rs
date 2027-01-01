//! `--source local`: Claude Code and Codex session logs, read offline and
//! read-only. Files are opened for reading only; nothing is written here
//! (the live page's totals are `projects`' to keep) and no socket is opened. See
//! openspec/changes/archive/2026-11-25-add-local-source/design.md
//! for the log shapes these rules depend on.

use crate::data::{civil_from_days, Data, Folder, LogFolder, Share, Skipped, Source, BUCKETS};
use crate::fixture::{Active, Request, Session, Used, Window};
use crate::plural;
use jiff::{tz::TimeZone, Timestamp};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{DirEntry, File};
use std::hash::{DefaultHasher, Hasher as _};
use std::io::{self, BufRead, BufReader, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod claude;
mod codex;
pub(crate) mod live;
mod trace;
pub(crate) use trace::Trace;
#[cfg(test)]
mod tests;

const DAY: i64 = 86_400;
/// Files older than this are never opened; newer ones feed limit hits
/// and Codex windows even when no request falls in the period.
const HISTORY_DAYS: i64 = 28;

/// One request as read, before it is placed on a day.
#[derive(Clone)]
pub(crate) struct Req {
    pub(crate) agent: &'static str,
    pub(crate) session: String,
    pub(crate) ts: i64,
    pub(crate) worker: &'static str,
    pub(crate) model: &'static str,
    pub(crate) tokens: [u32; 4],
    pub(crate) cost: Option<[f64; 4]>,
    pub(crate) sources: [u64; BUCKETS.len()],
    /// The folder it was made in, as the log writes it; empty if it doesn't.
    pub(crate) folder: &'static str,
    /// The same number for this request wherever and whenever it is read.
    pub(crate) id: u64,
}

#[derive(Clone, Default)]
pub(crate) struct Meta {
    pub(crate) workspace: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) partial: bool,
    /// The latest request that had no usable usage: the session is shown
    /// on its day, incomplete, even with no counted request.
    pub(crate) missing: Option<i64>,
}

pub(crate) struct UseEvent {
    pub(crate) agent: &'static str,
    pub(crate) session: String,
    pub(crate) ts: i64,
    pub(crate) kind: &'static str,
    pub(crate) name: String,
    pub(crate) copy: &'static str,
    pub(crate) estimated: bool,
}

/// One Codex `rate_limits` side: when it was read, its length, share and
/// reset time (Unix seconds).
#[derive(Clone, Copy)]
pub(crate) struct Reading {
    pub(crate) ts: i64,
    pub(crate) minutes: u32,
    pub(crate) percent: f64,
    pub(crate) resets_at: i64,
}

/// Everything one agent's reader found.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) requests: Vec<Req>,
    pub(crate) sessions: HashMap<(&'static str, String), Meta>,
    pub(crate) uses: Vec<UseEvent>,
    /// Where each session worked. Only the live page's readers fill it for
    /// Claude: nothing else sorts spend into projects.
    pub(crate) traces: HashMap<(&'static str, String), Trace>,
    /// Times a plan limit stopped work, each counted once (see `stops`).
    pub(crate) limit_hits: u32,
    pub(crate) readings: Vec<Reading>,
    /// History's read reports (files read, files found) here as it goes.
    pub(crate) progress: Option<Box<dyn FnMut(usize, usize) + Send>>,
    pub(crate) files: (usize, usize),
    /// Log files left out; the run names how many and why.
    pub(crate) skipped: Skipped,
    /// Requests left out because they may be copies of another thread's and
    /// no log Lens read has the original: whose, and when.
    pub(crate) left_out: Vec<(&'static str, i64)>,
    /// Set when `VETTD_LENS_TIMING` asks for a timing report on stderr.
    pub(crate) timing: Option<Timing>,
}

/// How long one read took, for `VETTD_LENS_TIMING=1`: per agent, the time
/// to find its files and to read them, the bytes read, and the slowest
/// files by size and time. It never names a file.
pub(crate) struct Timing {
    agent: &'static str,
    began: Instant,
    found_after: Option<Duration>,
    read_after: Option<Duration>,
    files: usize,
    bytes: u64,
    slowest: Vec<(Duration, u64)>,
}

/// The environment variable that turns the timing report on.
pub(crate) const TIMING_VAR: &str = "VETTD_LENS_TIMING";

const SLOWEST: usize = 5;

impl Timing {
    fn wanted() -> Option<Self> {
        std::env::var_os(TIMING_VAR)
            .is_some_and(|v| !v.is_empty() && v != "0")
            .then(|| Timing::new(""))
    }

    pub(crate) fn new(agent: &'static str) -> Self {
        Timing {
            agent,
            began: Instant::now(),
            found_after: None,
            read_after: None,
            files: 0,
            bytes: 0,
            slowest: Vec::new(),
        }
    }

    pub(crate) fn begin(&mut self, agent: &'static str) {
        *self = Timing::new(agent);
    }

    fn file(&mut self, took: Duration, bytes: u64) {
        self.bytes += bytes;
        self.slowest.push((took, bytes));
        self.slowest.sort_by(|a, b| b.0.cmp(&a.0));
        self.slowest.truncate(SLOWEST);
    }

    /// The report lines for the agent just read.
    pub(crate) fn end(&mut self) -> Vec<String> {
        let total = self.began.elapsed();
        let finding = self.found_after.unwrap_or(total);
        let reading = self.read_after.unwrap_or(total).max(finding);
        let mut lines = vec![format!(
            "timing: {}: found {} in {} ms; read {}, in {} ms; joined them in {} ms",
            self.agent,
            plural(self.files, "file"),
            finding.as_millis(),
            megabytes(self.bytes),
            reading.saturating_sub(finding).as_millis(),
            total.saturating_sub(reading).as_millis(),
        )];
        if !self.slowest.is_empty() {
            let slow: Vec<String> = self
                .slowest
                .iter()
                .map(|(took, bytes)| format!("{} in {} ms", megabytes(*bytes), took.as_millis()))
                .collect();
            lines.push(format!(
                "timing: {}: slowest files: {}",
                self.agent,
                slow.join("; ")
            ));
        }
        lines
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

impl Found {
    /// A reader found `n` more files it will open.
    pub(crate) fn opening(&mut self, n: usize) {
        self.files.1 += n;
        if let Some(t) = self.timing.as_mut() {
            t.found_after = Some(t.began.elapsed());
            t.files = n;
        }
        self.report();
    }

    /// A reader has read its last file and goes on to join what it read.
    pub(crate) fn files_read(&mut self) {
        if let Some(t) = self.timing.as_mut() {
            t.read_after = Some(t.began.elapsed());
        }
    }

    /// A reader has read one more file, of `bytes`, in `took`.
    fn file_read(&mut self, took: Duration, bytes: u64) {
        self.files.0 += 1;
        if let Some(t) = self.timing.as_mut() {
            t.file(took, bytes);
        }
        self.report();
    }

    /// The same again, of what one file held.
    fn again(&self) -> Found {
        Found {
            sessions: self.sessions.clone(),
            traces: self.traces.clone(),
            skipped: self.skipped,
            ..Found::default()
        }
    }

    /// Adds what one file held about its sessions, as if its lines had been
    /// read next: the first workspace and the last title win.
    pub(crate) fn absorb(&mut self, file: Found) {
        for ((agent, session), read) in file.sessions {
            let meta = self.sessions.entry((agent, session)).or_default();
            meta.workspace = meta.workspace.take().or(read.workspace);
            meta.title = read.title.or(meta.title.take());
            meta.partial |= read.partial;
            meta.missing = meta.missing.max(read.missing);
        }
        for (session, trace) in file.traces {
            self.traces.entry(session).or_default().extend(trace);
        }
        self.skipped.add(file.skipped);
    }

    fn report(&mut self) {
        let (read, found) = self.files;
        if let Some(progress) = self.progress.as_mut() {
            progress(read, found);
        }
    }

    pub(crate) fn meta(&mut self, agent: &'static str, session: &str) -> &mut Meta {
        self.sessions
            .entry((agent, session.to_string()))
            .or_default()
    }
}

/// Which files to open: those modified since `cutoff`, or all of them
/// when there is none (tests use fixed dates on hand-written files).
#[derive(Clone, Copy)]
pub(crate) struct History {
    pub(crate) cutoff: Option<SystemTime>,
    /// Unix seconds: limit hits before this aren't counted.
    pub(crate) since: i64,
}

impl History {
    pub(crate) fn opens(&self, path: &Path) -> bool {
        let Some(cutoff) = self.cutoff else {
            return true;
        };
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|modified| modified >= cutoff)
    }
}

/// What a read covers.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Span {
    /// The dashboard: the 7 days ending today, from files modified
    /// since the cutoff (none in tests, which use fixed dates).
    Week(Option<SystemTime>),
    /// History: every file, every request, one slice per whole session.
    All,
}

/// The clock days are counted on: this machine's time zone, so an evening's
/// work lands on that evening's date. Tests name their own.
pub(crate) struct Zone(TimeZone);

impl Zone {
    /// The system's zone, or the one `TZ` names; UTC when neither says.
    pub(crate) fn here() -> Self {
        Zone(TimeZone::system())
    }

    #[cfg(test)]
    pub(crate) fn named(name: &str) -> Self {
        Zone(TimeZone::get(name).unwrap())
    }

    /// Seconds this zone is ahead of UTC at a Unix time.
    fn offset(&self, ts: i64) -> i64 {
        Timestamp::from_second(ts).map_or(0, |t| self.0.to_offset(t).seconds().into())
    }

    /// Days since the epoch, on this zone's calendar. A damaged line dated
    /// 1970 stays on day 0, since days are unsigned.
    pub(crate) fn day(&self, ts: i64) -> i64 {
        (ts + self.offset(ts)).div_euclid(DAY).max(0)
    }
}

/// One try that a plan limit turned away.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Refusal {
    /// Which limit: Claude logs `five_hour` and `seven_day`, Codex no name.
    pub(crate) limit: String,
    pub(crate) ts: i64,
    /// When that limit resets (Unix seconds), if the log says.
    pub(crate) resets_at: Option<i64>,
}

/// How many times a limit stopped work, however often it was tried while
/// stopped. Tries that name one reset are one stop; resets within an hour
/// are one, since `resets_at` can drift by seconds. Without a reset to go
/// by, a try is a new stop only if a request of that agent got through
/// since the last one.
pub(crate) fn stops(mut tries: Vec<Refusal>, found: &Found, agent: &str) -> u32 {
    let mine = found.requests.iter().filter(|r| r.agent == agent);
    let mut worked: Vec<i64> = mine.map(|r| r.ts).collect();
    worked.sort_unstable();
    tries.sort();
    let mut count = 0;
    let mut last: Option<&Refusal> = None;
    let mut resets: Vec<i64> = Vec::new();
    for t in &tries {
        let before = last.filter(|l| l.limit == t.limit);
        if before.is_none() {
            resets.clear();
        }
        let seen = |r: i64| resets.iter().any(|s| (s - r).abs() < 3600);
        let same = before.is_some_and(|l| match (l.resets_at, t.resets_at) {
            (_, Some(r)) if seen(r) => true,
            (Some(_), Some(_)) => false,
            _ => worked.partition_point(|&w| w <= l.ts) == worked.partition_point(|&w| w <= t.ts),
        });
        count += u32::from(!same);
        resets.extend(t.resets_at);
        last = Some(t);
    }
    count
}

/// Process-lifetime names for the views' `&'static str` fields. A name is
/// kept once however often it is read, so the set stays small.
pub(crate) fn intern(s: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(Default::default).lock().unwrap();
    if let Some(&name) = names.get(s) {
        return name;
    }
    let name: &'static str = Box::leak(s.to_string().into_boxed_str());
    names.insert(name);
    name
}

/// RFC 3339 UTC or offset timestamp to Unix seconds. Fractions are dropped.
pub(crate) fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let oh = rest.get(1..3)?.parse::<i64>().ok()?;
            let om = rest.get(4..6)?.parse::<i64>().ok()?;
            sign * (oh * 3600 + om * 60)
        }
    };
    let days = crate::data::days_from_civil(y, mo as u32, d as u32);
    Some(days * DAY + h * 3600 + mi * 60 + sec - offset)
}

pub(crate) fn ts_of(line: &Value) -> Option<i64> {
    line.get("timestamp")?
        .as_str()
        .and_then(parse_ts)
        .filter(|&t| plausible_epoch(t))
}

/// "09:12", from seconds on any clock's day.
fn hhmm(ts: i64) -> String {
    let rest = ts.rem_euclid(DAY);
    format!("{:02}:{:02}", rest / 3600, rest % 3600 / 60)
}

fn utc(ts: i64) -> String {
    let (y, m, d) = civil_from_days(ts.div_euclid(DAY));
    format!(
        "{y:04}-{m:02}-{d:02}T{}:{:02}Z",
        hhmm(ts),
        ts.rem_euclid(60)
    )
}

/// The last component of a working directory, on either separator. Never
/// a Claude project folder name, which spells out the full path.
pub(crate) fn workspace_of(cwd: &str) -> Option<String> {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Characters in every string inside a value: a block's size as the model
/// would read it, without keys, `type` tags or JSON punctuation.
pub(crate) fn text_chars(v: &Value) -> u64 {
    match v {
        Value::String(s) => s.chars().count() as u64,
        Value::Array(items) => items.iter().map(text_chars).sum(),
        // An image or document is sent as base64 `data`; its characters say
        // nothing about its tokens (a 400 KB screenshot is about as many
        // tokens as a page of text), so they aren't counted.
        Value::Object(map) => map
            .iter()
            .filter(|(k, _)| k.as_str() != "type")
            .filter(|(k, _)| {
                k.as_str() != "data" || map.get("type").and_then(Value::as_str) != Some("base64")
            })
            .map(|(_, v)| text_chars(v))
            .sum(),
        _ => 0,
    }
}

pub(crate) fn text_at<'v>(v: &'v Value, key: &str) -> Option<&'v str> {
    v.get(key).and_then(Value::as_str)
}

/// No real request comes near this many tokens; a larger count is clamped
/// so sums and prices can't overflow or show trillions of dollars.
pub(crate) const MAX_TOKENS: u64 = 1 << 40;

pub(crate) fn u64_at(v: &Value, key: &str) -> u64 {
    v.get(key)
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(MAX_TOKENS)
}

/// A Unix time from 1970 to 2200. Anything else in a log or the relay file
/// is damage, not a date, and is ignored.
pub(crate) fn plausible_epoch(t: i64) -> bool {
    (0..=7_258_118_400).contains(&t)
}

/// A usage object with every named count present as a number. A null or
/// partial usage is missing, not zero.
pub(crate) fn usage_with<'a>(usage: Option<&'a Value>, keys: &[&str]) -> Option<&'a Value> {
    usage.filter(|u| keys.iter().all(|k| u.get(*k).is_some_and(Value::is_u64)))
}

impl Meta {
    pub(crate) fn missing_at(&mut self, ts: Option<i64>) {
        self.partial = true;
        if let Some(ts) = ts {
            self.missing = Some(self.missing.map_or(ts, |m| m.max(ts)));
        }
    }
}

/// Reads every file with `scan`, several at once, and hands the results to
/// `join` on the calling thread, in the files' order. Parsing is where a
/// read's time goes, so this uses the cores a file-by-file read leaves
/// idle. A big file already parses its batches on several threads (see
/// `Lines`), so those are read one after another here, on the calling
/// thread, while the rest go on beside them.
///
/// A result is joined as soon as every file before it has been: resumed and
/// forked sessions repeat each other's lines, and joining drops the repeats,
/// so holding every file until the end could take many times the memory.
pub(crate) fn scan_files<T: Send>(
    paths: &[&Path],
    found: &mut Found,
    scan: impl Fn(usize) -> T + Sync,
    mut join: impl FnMut(T, &mut Found),
) {
    let sizes: Vec<u64> = paths
        .iter()
        .map(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
        .collect();
    let (big, small): (Vec<usize>, Vec<usize>) =
        (0..paths.len()).partition(|&i| sizes[i] >= PARALLEL_FILE);
    let timed = |i: usize| {
        let began = Instant::now();
        let read = scan(i);
        (i, began.elapsed(), read)
    };
    // Results read before a file ahead of them, and how many are joined.
    let mut early: HashMap<usize, T> = HashMap::new();
    let mut joined = 0;
    let mut keep = |(i, took, read): (usize, Duration, T)| {
        found.file_read(took, sizes[i]);
        early.insert(i, read);
        while let Some(read) = early.remove(&joined) {
            join(read, found);
            joined += 1;
        }
    };
    let next = AtomicUsize::new(0);
    let take = || small.get(next.fetch_add(1, Ordering::Relaxed)).copied();
    // Under History's reader the screen is up, and a panic on a thread of
    // that name isn't printed over it. A reader's panic is raised again
    // here, so it ends the read the way one on this thread would.
    let current = std::thread::current();
    let name = current.name().unwrap_or("reader");
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        let readers: Vec<_> = (1..parser_threads().min(small.len()))
            .map_while(|_| {
                let tx = tx.clone();
                let (take, timed) = (&take, &timed);
                std::thread::Builder::new()
                    .name(name.into())
                    .stack_size(PARSER_STACK)
                    .spawn_scoped(scope, move || {
                        while let Some(i) = take() {
                            let _ = tx.send(timed(i));
                        }
                    })
                    .ok()
            })
            .collect();
        drop(tx);
        for i in big.iter().copied().chain(std::iter::from_fn(take)) {
            keep(timed(i));
            rx.try_iter().for_each(&mut keep);
        }
        rx.iter().for_each(&mut keep);
        for reader in readers {
            if let Err(cause) = reader.join() {
                std::panic::resume_unwind(cause);
            }
        }
    });
}

/// A file's lines, parsed one at a time. `broken` turns true when the file
/// can't be read or any line fails to parse (a cut-off last line
/// included); unparsable lines are skipped, never fatal.
///
/// A big file is read a batch at a time instead, and each batch's lines
/// are parsed on several threads and handed out in file order. Parsing is
/// where the time goes on a large log; small files stay on one thread,
/// where starting threads would cost more than it saves.
pub(crate) struct Lines {
    reader: Option<Box<dyn BufRead>>,
    packed: bool,
    buf: Vec<u8>,
    /// Some for a big file: its parsed batch, not yet handed out.
    batch: Option<VecDeque<Value>>,
    pub(crate) broken: bool,
    /// The file couldn't be opened at all (permissions, a lock).
    pub(crate) unopened: bool,
    /// Reading stopped before the end: a disk error, or a compressed log
    /// that is damaged, cut short or unpacks to more than Lens reads.
    pub(crate) cut: bool,
    /// Some to hand out only whole lines, and note where they end: a log
    /// that is still being written can end in the middle of one.
    whole: Option<Whole>,
}

/// How far a log's whole lines go.
#[derive(Clone, Copy, Default)]
struct Whole {
    /// The bytes they take, from the file's start.
    end: u64,
    /// The last one's length and hash. When it is still there, the file has
    /// only grown; else it was written anew.
    last: (u64, u64),
    /// Whether anything follows them.
    rest: bool,
}

pub(crate) fn hash_of(line: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(line);
    hasher.finish()
}

/// A number for a request that stays the same in every Lens, as `hash_of`'s
/// need not: it is saved (64-bit FNV-1a). Zero bytes part the pieces.
pub(crate) fn number_of(pieces: &[&[u8]]) -> u64 {
    let bytes = pieces.iter().flat_map(|p| p.iter().chain(&[0]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

impl Whole {
    /// Takes in what `read_line` read; false when it isn't a whole line.
    fn take(&mut self, line: &[u8]) -> bool {
        if !line.ends_with(b"\n") {
            self.rest = true;
            return false;
        }
        self.end += line.len() as u64;
        self.last = (line.len() as u64, hash_of(line));
        true
    }
}

/// Files at least this big are parsed in parallel batches.
const PARALLEL_FILE: u64 = 8 << 20;
/// Raw bytes read before a batch is parsed. Bounds the memory one batch
/// holds, as raw lines and then as values.
const BATCH_BYTES: usize = 16 << 20;
/// Parser threads get the main thread's usual stack, so a deeply nested
/// line is refused by serde_json's depth limit as before, never a crash.
const PARSER_STACK: usize = 8 << 20;

/// A Codex log's other form: `x.jsonl.zst` for `x.jsonl`, and back.
pub(crate) fn packed_twin(path: &Path) -> PathBuf {
    if is_packed(path) {
        return path.with_extension("");
    }
    let mut twin = path.as_os_str().to_owned();
    twin.push(".zst");
    twin.into()
}

pub(crate) fn is_packed(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "zst")
}

/// The most memory one compressed log may ask for to unpack: 2^23 bytes,
/// 8 MB. Codex's own files need 2 MB.
const UNPACK_WINDOW_LOG: u32 = 23;
/// The longest line read from a compressed log. A plain log's line is no
/// longer than its file; a small compressed one could hold a line of many
/// gigabytes. Codex itself refuses lines over 16 MB when it rewrites a log.
const LONGEST_PACKED_LINE: u64 = 32 << 20;
/// The most values a line from a compressed log may hold. Parsed, each can
/// take hundreds of bytes, so a 3 KB file could otherwise take gigabytes.
/// Codex's longest lines are long texts: few values, however many bytes.
const MOST_PACKED_VALUES: usize = 250_000;

/// How much a compressed log of `packed` bytes may unpack to. Text like a
/// session log's shrinks about 5 to 20 times, so a real one stays far below
/// this. Without it, a few kilobytes could keep Lens reading for hours, or
/// hold millions of requests.
fn unpacked_limit(packed: u64) -> u64 {
    (32 << 20) + packed.saturating_mul(100)
}

/// A compressed log's text, unpacked piece by piece as it is read. Nothing
/// is written to disk.
struct Unpacked {
    text: zstd::stream::read::Decoder<'static, BufReader<File>>,
    left: u64,
}

impl io::Read for Unpacked {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.text.read(buf)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("unpacks to more than Lens reads"))?;
        Ok(n)
    }
}

fn unpack(file: File) -> io::Result<Unpacked> {
    let left = unpacked_limit(file.metadata()?.len());
    let mut text = zstd::stream::read::Decoder::new(file)?;
    text.window_log_max(UNPACK_WINDOW_LOG)?;
    Ok(Unpacked { text, left })
}

/// About how many values a line of JSON holds: what opens or parts them,
/// outside any string.
fn values_in(line: &[u8]) -> usize {
    let (mut values, mut quoted, mut escaped) = (0, false, false);
    for &b in line {
        match b {
            _ if escaped => escaped = false,
            b'\\' => escaped = quoted,
            b'"' => quoted = !quoted,
            b'{' | b'[' | b',' if !quoted => values += 1,
            _ => {}
        }
    }
    values
}

/// Reads one line, its ending included, into `buf`; 0 bytes at the end. A
/// line past `LONGEST_PACKED_LINE` or `MOST_PACKED_VALUES` is passed over,
/// never held or parsed: what is left in `buf` doesn't parse, so it is
/// skipped like any other broken line.
fn read_line(reader: &mut dyn BufRead, packed: bool, buf: &mut Vec<u8>) -> io::Result<usize> {
    if !packed {
        return reader.read_until(b'\n', buf);
    }
    let n = reader.take(LONGEST_PACKED_LINE).read_until(b'\n', buf)?;
    let long = n as u64 == LONGEST_PACKED_LINE && !buf.ends_with(b"\n");
    if long || (n > MOST_PACKED_VALUES && values_in(buf) > MOST_PACKED_VALUES) {
        buf.clear();
        buf.push(b'{');
    }
    if long {
        reader.skip_until(b'\n')?;
    }
    Ok(n)
}

pub(crate) fn lines_of(path: &Path) -> Lines {
    // Codex may pack or unpack a log between its listing and its reading:
    // then the same log is there under its other name.
    let (path, file) = match File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let twin = packed_twin(path);
            let file = File::open(&twin);
            (Cow::Owned(twin), file)
        }
        file => (Cow::Borrowed(path), file),
    };
    let packed = is_packed(&path);
    // Read-only: File::open opens the file without write access.
    let file = file.ok();
    let big = file
        .as_ref()
        .and_then(|f| f.metadata().ok())
        .is_some_and(|m| m.len() >= PARALLEL_FILE)
        && parser_threads() > 1;
    let unopened = file.is_none();
    let reader = file.and_then(|f| -> Option<Box<dyn BufRead>> {
        if packed {
            Some(Box::new(BufReader::new(unpack(f).ok()?)))
        } else {
            Some(Box::new(BufReader::new(f)))
        }
    });
    Lines {
        broken: reader.is_none(),
        unopened,
        cut: reader.is_none() && !unopened,
        packed,
        reader,
        buf: Vec::new(),
        batch: big.then(VecDeque::new),
        whole: None,
    }
}

/// The whole lines of a plain log, from its start, up to `limit` bytes.
fn whole_lines(path: &Path, limit: Option<u64>) -> Lines {
    let mut lines = lines_of(path);
    if !lines.packed {
        lines.whole = Some(Whole::default());
        lines.reader = match (lines.reader.take(), limit) {
            (Some(reader), Some(limit)) => Some(Box::new(reader.take(limit))),
            (reader, _) => reader,
        };
    }
    lines
}

/// The whole lines a plain log has gained since `read`. None when what was
/// read is no longer there, or can't be read.
fn new_lines(path: &Path, read: Whole) -> Option<Lines> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut last = vec![0; usize::try_from(read.last.0).ok()?];
    file.seek(SeekFrom::Start(read.end.checked_sub(read.last.0)?))
        .ok()?;
    file.read_exact(&mut last).ok()?;
    if hash_of(&last) != read.last.1 && read.end > 0 {
        return None;
    }
    Some(Lines {
        reader: Some(Box::new(BufReader::new(file))),
        packed: false,
        buf: Vec::new(),
        batch: (len.saturating_sub(read.end) >= PARALLEL_FILE).then(VecDeque::new),
        broken: false,
        unopened: false,
        cut: false,
        whole: Some(Whole {
            rest: false,
            ..read
        }),
    })
}

/// One line, its ending already cut: None for a blank line, Some(None)
/// for one that doesn't parse.
fn parse_line(line: &[u8]) -> Option<Option<Value>> {
    // A file saved with a UTF-8 byte order mark starts with one; JSON
    // doesn't allow it, so without this the first line would be lost.
    let line = line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line);
    // Fast path: a line that parses as bytes was valid UTF-8 (serde_json
    // rejects invalid UTF-8), so it gives the same value the lossy text
    // would. Anything else takes the lossy route, as before.
    if let Ok(value) = serde_json::from_slice(line) {
        return Some(Some(value));
    }
    let text = String::from_utf8_lossy(line);
    if text.trim().is_empty() {
        return None;
    }
    Some(serde_json::from_str(&text).ok())
}

/// Line endings as `str::lines`: "\n" or "\r\n".
fn without_ending(line: &[u8]) -> &[u8] {
    match line.strip_suffix(b"\n") {
        Some(l) => l.strip_suffix(b"\r").unwrap_or(l),
        None => line,
    }
}

fn parser_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

/// Parses a batch of raw lines on several threads, in contiguous chunks of
/// about equal bytes, and returns the results in line order. A chunk whose
/// thread can't be started is parsed here.
fn parse_batch(batch: &[Vec<u8>], bytes: usize) -> Vec<Option<Option<Value>>> {
    let parse = |chunk: &[Vec<u8>]| -> Vec<_> {
        chunk
            .iter()
            .map(|l| parse_line(without_ending(l)))
            .collect()
    };
    let threads = parser_threads();
    if threads < 2 || batch.len() < 2 {
        return parse(batch);
    }
    let share = bytes.div_ceil(threads).max(1);
    let mut chunks: Vec<&[Vec<u8>]> = Vec::new();
    let (mut from, mut size) = (0, 0);
    for (i, line) in batch.iter().enumerate() {
        size += line.len();
        if size >= share {
            chunks.push(&batch[from..=i]);
            (from, size) = (i + 1, 0);
        }
    }
    if from < batch.len() {
        chunks.push(&batch[from..]);
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .iter()
            .map(|chunk| {
                std::thread::Builder::new()
                    .stack_size(PARSER_STACK)
                    .spawn_scoped(scope, move || parse(chunk))
            })
            .collect();
        let mut out = Vec::with_capacity(batch.len());
        for (chunk, handle) in chunks.iter().zip(handles) {
            match handle.ok().and_then(|h| h.join().ok()) {
                Some(values) => out.extend(values),
                None => out.extend(parse(chunk)),
            }
        }
        out
    })
}

impl Lines {
    /// Reads and parses the next batch of a big file; false at its end.
    fn fill(&mut self) -> bool {
        let Some(reader) = self.reader.as_mut() else {
            return false;
        };
        let mut batch: Vec<Vec<u8>> = Vec::new();
        let mut bytes = 0;
        while bytes < BATCH_BYTES {
            let mut buf = Vec::new();
            match read_line(reader, self.packed, &mut buf) {
                Ok(0) => {
                    self.reader = None;
                    break;
                }
                Ok(n) => {
                    if self.whole.as_mut().is_some_and(|w| !w.take(&buf)) {
                        self.reader = None;
                        break;
                    }
                    bytes += n;
                    batch.push(buf);
                }
                Err(_) => {
                    self.broken = true;
                    self.cut = true;
                    self.reader = None;
                    break;
                }
            }
        }
        let parsed = parse_batch(&batch, bytes);
        let queue = self.batch.get_or_insert_with(VecDeque::new);
        for line in parsed {
            match line {
                Some(Some(v)) => queue.push_back(v),
                Some(None) => self.broken = true,
                None => {}
            }
        }
        true
    }
}

impl Iterator for Lines {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        if self.batch.is_some() {
            loop {
                if let Some(v) = self.batch.as_mut().and_then(VecDeque::pop_front) {
                    return Some(v);
                }
                if !self.fill() {
                    return None;
                }
            }
        }
        let reader = self.reader.as_mut()?;
        loop {
            self.buf.clear();
            match read_line(reader, self.packed, &mut self.buf) {
                Ok(0) => break,
                Ok(_) => {
                    if self.whole.as_mut().is_some_and(|w| !w.take(&self.buf)) {
                        break;
                    }
                }
                Err(_) => {
                    self.broken = true;
                    self.cut = true;
                    break;
                }
            }
            match parse_line(without_ending(&self.buf)) {
                Some(Some(v)) => return Some(v),
                Some(None) => self.broken = true,
                None => {}
            }
        }
        self.reader = None;
        None
    }
}

/// A whole file's lines at once, for files that are read more than once
/// over (Codex rollouts, the session index).
pub(crate) fn read_lines(path: &Path) -> (Vec<Value>, bool) {
    let mut lines = lines_of(path);
    let all = lines.by_ref().collect();
    (all, lines.broken)
}

/// Whether an entry is a file, or a link to one. Its folder's listing says
/// so, except for a link, so most files needn't be looked up one by one.
fn is_file(entry: &DirEntry) -> bool {
    match entry.file_type() {
        Ok(t) if !t.is_symlink() => t.is_file(),
        _ => entry.path().is_file(),
    }
}

pub(crate) fn jsonl_in(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            Path::new(&e.file_name())
                .extension()
                .is_some_and(|e| e == "jsonl")
        })
        .filter(is_file)
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

/// Every `*.jsonl` under `dir`, at any depth, sorted. Claude Code writes
/// workflow agents to `<session>/subagents/workflows/<run>/*.jsonl`.
pub(crate) fn jsonl_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = jsonl_in(dir);
    for sub in subdirs(dir) {
        files.extend(jsonl_under(&sub));
    }
    files.sort();
    files
}

/// Real subfolders only: a symbolic link is never followed, so a link loop
/// or a link out to `/` can't hang or widen a walk.
pub(crate) fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs
}

/// Splits `growth` tokens across buckets in proportion to their characters.
pub(crate) fn split(growth: u64, chars: &[u64; BUCKETS.len()]) -> [u64; BUCKETS.len()] {
    let total: u128 = chars.iter().map(|&c| u128::from(c)).sum();
    if total == 0 {
        return [0; BUCKETS.len()];
    }
    chars.map(|c| (u128::from(growth) * u128::from(c) / total) as u64)
}

/// Shares in basis points that sum to 10,000 (largest remainder), or all
/// zero when there is nothing to split.
pub(crate) fn basis_points(tokens: &[u64]) -> Vec<u32> {
    let total: u128 = tokens.iter().map(|&t| u128::from(t)).sum();
    if total == 0 {
        return vec![0; tokens.len()];
    }
    let exact: Vec<u128> = tokens.iter().map(|&t| u128::from(t) * 10_000).collect();
    let mut bp: Vec<u32> = exact.iter().map(|e| (e / total) as u32).collect();
    let mut order: Vec<usize> = (0..tokens.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(exact[i] % total));
    let short = 10_000 - bp.iter().sum::<u32>();
    for &i in order.iter().take(short as usize) {
        bp[i] += 1;
    }
    bp
}

/// The user's home folder, as Claude Code and Codex find it: on Windows the
/// profile folder (`USERPROFILE`) first, since a `HOME` set by Git Bash or
/// Cygwin can point elsewhere; on other systems `HOME` first. An empty or
/// relative value counts as unset, so logs are never looked for, and the
/// relay never writes, under whatever folder Lens was started in.
pub(crate) fn home_dir() -> Option<PathBuf> {
    let order: [&str; 2] = if cfg!(windows) {
        ["USERPROFILE", "HOME"]
    } else {
        ["HOME", "USERPROFILE"]
    };
    order
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|p| p.is_absolute())
}

/// A folder as the person would type it: `~/.claude` when it is under
/// their home folder, else the path as it is.
pub(crate) fn as_typed(path: &Path) -> String {
    match home_dir().and_then(|home| path.strip_prefix(&home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

/// Where each agent keeps its logs: `CLAUDE_CONFIG_DIR` / `CODEX_HOME`,
/// else `~/.claude` / `~/.codex`.
pub(crate) struct Roots {
    pub(crate) claude: Option<PathBuf>,
    pub(crate) codex: Option<PathBuf>,
    /// The statusline relay's file (`--relay-file`, else the default).
    pub(crate) relay: Option<PathBuf>,
}

impl Roots {
    pub(crate) fn from_env(relay: Option<PathBuf>) -> Self {
        let home = home_dir();
        let pick = |var: &str, dir: &str| {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(dir)))
        };
        Self {
            claude: pick("CLAUDE_CONFIG_DIR", ".claude"),
            codex: pick("CODEX_HOME", ".codex"),
            relay: relay.or_else(crate::relay::default_file),
        }
    }
}

/// The hand-written logs under `tests/data/`, read as of 2026-11-25 12:00
/// UTC with no relay file.
#[cfg(test)]
pub(crate) fn test_data() -> Data {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    let roots = Roots {
        claude: Some(dir.join("claude")),
        codex: Some(dir.join("codex")),
        relay: None,
    };
    let now = parse_ts("2026-11-25T12:00:00Z").unwrap();
    read(&roots, now, Span::Week(None), &mut Vec::new())
}

/// A first run on a machine with neither agent's logs: both folders are
/// looked for under a home folder that holds no logs.
#[cfg(test)]
pub(crate) fn test_no_logs() -> Data {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("no-logs-here");
    let roots = Roots {
        claude: Some(dir.join(".claude")),
        codex: Some(dir.join(".codex")),
        relay: None,
    };
    let now = parse_ts("2026-11-25T12:00:00Z").unwrap();
    read(&roots, now, Span::Week(None), &mut Vec::new())
}

/// The hand-written logs read a month after their last request: logs
/// are found, but none falls in the period.
#[cfg(test)]
pub(crate) fn test_quiet_week() -> Data {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data");
    let roots = Roots {
        claude: Some(dir.join("claude")),
        codex: Some(dir.join("codex")),
        relay: None,
    };
    let now = parse_ts("2026-12-25T12:00:00Z").unwrap();
    read(&roots, now, Span::Week(None), &mut Vec::new())
}

/// History over the hand-written logs under `tests/data/history/`: an old
/// unpriced session and one that spans the period's start.
#[cfg(test)]
pub(crate) fn test_history() -> Data {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("history");
    let roots = Roots {
        claude: Some(dir.join("claude")),
        codex: None,
        relay: None,
    };
    let now = parse_ts("2026-11-25T12:00:00Z").unwrap();
    read(&roots, now, Span::All, &mut Vec::new())
}

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Reads local logs as of the system clock. Notes go to stderr.
pub(crate) fn load(relay_file: Option<PathBuf>) -> Data {
    eprintln!("Reading local logs…");
    let cutoff = SystemTime::now().checked_sub(Duration::from_secs((HISTORY_DAYS * DAY) as u64));
    let mut notes = Vec::new();
    let found = Found {
        timing: Timing::wanted(),
        ..Found::default()
    };
    let data = read_into(
        &Roots::from_env(relay_file),
        unix_now(),
        &Zone::here(),
        Span::Week(cutoff),
        &mut notes,
        found,
    );
    for note in notes {
        eprintln!("{note}");
    }
    data
}

/// History: every session in the logs on disk, however old, newest
/// first. `progress` hears (files read, files found) as reading goes. Its
/// notes are dropped: the dashboard's read already printed them.
pub(crate) fn history(progress: Option<Box<dyn FnMut(usize, usize) + Send>>) -> Data {
    let roots = Roots {
        relay: None,
        ..Roots::from_env(None)
    };
    // The TUI draws on stderr, so History's read under it reports no timing.
    let found = Found {
        timing: progress.is_none().then(Timing::wanted).flatten(),
        progress,
        ..Found::default()
    };
    let zone = Zone::here();
    read_into(&roots, unix_now(), &zone, Span::All, &mut Vec::new(), found)
}

/// Reads both agents' logs over `span`, with days in UTC.
#[cfg(test)]
pub(crate) fn read(roots: &Roots, now: i64, span: Span, notes: &mut Vec<String>) -> Data {
    let utc = Zone::named("UTC");
    read_into(roots, now, &utc, span, notes, Found::default())
}

/// `--json --history`: the dashboard and History from one read of every
/// log file, instead of the dashboard's read of recent files and then
/// History's read of all of them, which opened every recent file twice.
/// The dashboard's week comes out of the same requests History counts,
/// the way it does when no cutoff is set.
pub(crate) fn load_with_history(relay_file: Option<PathBuf>) -> (Data, Data) {
    eprintln!("Reading local logs…");
    let mut notes = Vec::new();
    let roots = Roots::from_env(relay_file);
    let both = read_both(&roots, unix_now(), &Zone::here(), &mut notes);
    for note in notes {
        eprintln!("{note}");
    }
    both
}

/// The dashboard (with the relay) and History (without it) from one read.
pub(crate) fn read_both(
    roots: &Roots,
    now: i64,
    zone: &Zone,
    notes: &mut Vec<String>,
) -> (Data, Data) {
    let found = Found {
        timing: Timing::wanted(),
        ..Found::default()
    };
    let read = gather(roots, now, None, notes, found);
    let timed = read.found.timing.is_some();
    let assembling = Instant::now();
    let week = assemble(&read, now, zone, false, notes);
    let all = assemble(&read, now, zone, true, &mut Vec::new());
    if timed {
        eprintln!(
            "timing: totals built in {} ms",
            assembling.elapsed().as_millis()
        );
    }
    (week, all)
}

/// Reads both agents' logs into the views' data over `span`.
fn read_into(
    roots: &Roots,
    now: i64,
    zone: &Zone,
    span: Span,
    notes: &mut Vec<String>,
    found: Found,
) -> Data {
    let cutoff = match span {
        Span::Week(cutoff) => cutoff,
        Span::All => None,
    };
    let read = gather(roots, now, cutoff, notes, found);
    let timed = read.found.timing.is_some();
    let assembling = Instant::now();
    let data = assemble(&read, now, zone, span == Span::All, notes);
    if timed {
        eprintln!(
            "timing: totals built in {} ms",
            assembling.elapsed().as_millis()
        );
    }
    data
}

/// What one read of the logs found, before it is placed on days.
struct Read {
    found: Found,
    hits: Vec<(&'static str, u32)>,
    relay: Option<Vec<Reading>>,
    folders: Vec<LogFolder>,
}

/// Reads one agent's logs from under its folder.
type Reader<'a> = &'a dyn Fn(&Path, History, &mut Found);

/// Reads both agents' logs, opening only files modified since `cutoff`
/// (all of them when there is none), and the relay file.
fn gather(
    roots: &Roots,
    now: i64,
    cutoff: Option<SystemTime>,
    notes: &mut Vec<String>,
    found: Found,
) -> Read {
    let readers: [Reader; 2] = [&claude::read, &codex::read];
    gather_with(readers, roots, now, cutoff, notes, found)
}

fn gather_with(
    [claude, codex]: [Reader; 2],
    roots: &Roots,
    now: i64,
    cutoff: Option<SystemTime>,
    notes: &mut Vec<String>,
    mut found: Found,
) -> Read {
    let history = History {
        cutoff,
        since: now - HISTORY_DAYS * DAY,
    };
    let mut hits = Vec::new();
    let mut folders = Vec::new();
    for (agent, root, sub, reader) in [
        ("Claude", &roots.claude, "projects", claude),
        ("Codex", &roots.codex, "sessions", codex),
    ] {
        let before = found.limit_hits;
        if let Some(t) = found.timing.as_mut() {
            t.begin(agent);
        }
        let state = match root.as_ref().map(|r| r.join(sub)).filter(|d| d.is_dir()) {
            Some(dir) if std::fs::read_dir(&dir).is_err() => {
                notes.push(format!(
                    "{agent}: can't read the {sub} directory under {}; no {agent} sessions",
                    root.as_ref().unwrap().display()
                ));
                Folder::Unreadable
            }
            Some(_) => {
                reader(root.as_ref().unwrap(), history, &mut found);
                Folder::Found
            }
            None => {
                notes.push(format!(
                    "{agent}: no {sub} directory found{}; no {agent} sessions",
                    root.as_ref()
                        .map(|r| format!(" under {}", r.display()))
                        .unwrap_or_default()
                ));
                Folder::Missing
            }
        };
        folders.push(LogFolder {
            agent,
            place: root.as_deref().map(as_typed),
            state,
            skipped: found.skipped,
            left_out: Vec::new(),
        });
        hits.push((agent, found.limit_hits - before));
        notes.extend(skip_notes(agent, std::mem::take(&mut found.skipped)));
        notes.extend(match found.left_out.iter().filter(|r| r.0 == agent).count() {
            0 => None,
            1 => Some(format!(
                "{agent}: 1 request isn't counted: it may be a copy, and no log Lens read has the original"
            )),
            n => Some(format!(
                "{agent}: {n} requests aren't counted: they may be copies, and no log Lens read has the original"
            )),
        });
        if let Some(t) = found.timing.as_mut() {
            for line in t.end() {
                eprintln!("{line}");
            }
        }
    }
    let relay = roots
        .relay
        .as_deref()
        .and_then(crate::relay::records)
        .map(|records| {
            records
                .into_iter()
                .filter_map(|r| {
                    let minutes = match r.w.as_str() {
                        "five_hour" => 300,
                        "seven_day" => 10_080,
                        _ => return None,
                    };
                    Some(Reading {
                        ts: r.t,
                        minutes,
                        percent: r.pct,
                        resets_at: r.resets_at,
                    })
                })
                .collect::<Vec<_>>()
        });
    Read {
        folders,
        ..Read::new(found, hits, relay)
    }
}

/// What stderr says about the files a read left out, a line for each why.
fn skip_notes(agent: &str, skipped: Skipped) -> Vec<String> {
    let one = |n: usize, one: &str, more: &str| {
        let (files, rest) = if n == 1 {
            ("file", one)
        } else {
            ("files", more)
        };
        (n > 0).then(|| format!("{agent}: {n} log {files} {rest}"))
    };
    [
        one(
            skipped.unopened,
            "couldn't be read; its requests are left out",
            "couldn't be read; their requests are left out",
        ),
        one(
            skipped.damaged,
            "is damaged, cut short or too large; only what could be read of it counts",
            "are damaged, cut short or too large; only what could be read of them counts",
        ),
        one(
            skipped.unknown,
            "isn't a kind Lens knows; its requests are left out",
            "aren't a kind Lens knows; their requests are left out",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl Read {
    fn new(mut found: Found, hits: Vec<(&'static str, u32)>, relay: Option<Vec<Reading>>) -> Self {
        // A session's requests in time order. The sort is stable, so ties
        // keep the readers' order: Claude by request id, Codex by file and
        // line.
        found.requests.sort_by_key(|r| r.ts);
        Read {
            found,
            hits,
            relay,
            folders: Vec::new(),
        }
    }
}

/// Builds the views' data. The dashboard (`all` false) gets one slice per
/// session and day in the period; History (`all`) one slice per whole
/// session, on the day it started, newest first. Days are `zone`'s.
fn assemble(read: &Read, now: i64, zone: &Zone, all: bool, notes: &mut Vec<String>) -> Data {
    assemble_named(read, now, zone, all, notes).0
}

/// `assemble`, and each session's id, by its `group`. The live page tells
/// sessions apart by it; no export holds it.
fn assemble_named(
    read: &Read,
    now: i64,
    zone: &Zone,
    all: bool,
    notes: &mut Vec<String>,
) -> (Data, Vec<String>) {
    let today = zone.day(now);
    let first = today - 6;
    // Today's 00:00 as this zone's clock has it: subtract it from a time
    // plus its offset, never from a Unix time alone.
    let midnight = today * DAY;
    let Read {
        found,
        hits,
        relay,
        folders,
    } = read;
    let Found {
        requests,
        sessions: metas,
        uses,
        readings,
        ..
    } = found;
    // Each session's start time, over all its requests in the period.
    let mut start: HashMap<(&str, &str), i64> = HashMap::new();
    let in_period = |ts: i64| all || (first..=today).contains(&zone.day(ts));
    for r in requests.iter().filter(|r| in_period(r.ts)) {
        let e = start.entry((r.agent, &r.session)).or_insert(r.ts);
        *e = (*e).min(r.ts);
    }
    let missing: Vec<((&str, &str), i64)> = metas
        .iter()
        .filter_map(|((agent, session), m)| Some(((*agent, session.as_str()), m.missing?)))
        .filter(|&(_, ts)| in_period(ts))
        .collect();
    for &(key, ts) in &missing {
        start.entry(key).or_insert(ts);
    }
    // Sessions sorted by start, so their order (and group numbers) don't
    // depend on file order.
    let mut keys: Vec<(&str, &str)> = start.keys().copied().collect();
    keys.sort_by_key(|k| (start[k], k.0, k.1));
    let group: HashMap<(&str, &str), usize> =
        keys.iter().enumerate().map(|(i, &k)| (k, i)).collect();
    // The day a slice is on: its own on the dashboard, the session's start
    // day in History.
    let day_of = |key: (&str, &str), ts: i64| zone.day(if all { start[&key] } else { ts });
    // One slice per session and day.
    let mut slices: BTreeMap<(i64, usize), Session> = BTreeMap::new();
    let slice = |agent: &'static str, session: &str, day: i64| {
        let meta = metas.get(&(agent, session.to_string()));
        Session {
            day: day as u32,
            name: intern(&meta.and_then(|m| m.title.clone()).unwrap_or_else(|| {
                let ts = start[&(agent, session)];
                hhmm(ts + zone.offset(ts))
            })),
            workspace: intern(
                meta.and_then(|m| m.workspace.as_deref())
                    .unwrap_or("unknown"),
            ),
            agent,
            incomplete: meta.is_some_and(|m| m.partial),
            requests: Vec::new(),
            observed: Vec::new(),
            group: group[&(agent, session)],
            used: Vec::new(),
            sources: vec![0; BUCKETS.len()],
            active: Vec::new(),
        }
    };
    // What each slice did on each day, which only differs in History.
    let mut active: BTreeMap<(usize, i64), Active> = BTreeMap::new();
    let blank = |day: i64| Active {
        day: day as u32,
        ..Active::default()
    };
    for &((agent, session), ts) in &missing {
        let day = day_of((agent, session), ts);
        let agent = if agent == "Claude" { "Claude" } else { "Codex" };
        slices
            .entry((day, group[&(agent, session)]))
            .or_insert_with(|| slice(agent, session, day));
        let on = zone.day(ts);
        active
            .entry((group[&(agent, session)], on))
            .or_insert_with(|| blank(on));
    }
    for r in requests.iter().filter(|r| in_period(r.ts)) {
        let g = group[&(r.agent, r.session.as_str())];
        let day = day_of((r.agent, r.session.as_str()), r.ts);
        let s = slices
            .entry((day, g))
            .or_insert_with(|| slice(r.agent, &r.session, day));
        let on = zone.day(r.ts);
        active.entry((g, on)).or_insert_with(|| blank(on)).requests += 1;
        s.requests.push(Request {
            worker: r.worker,
            model: r.model,
            tokens: r.tokens,
            milli_usd_per_ktok: None,
            exact: r.cost,
        });
        for (total, add) in s.sources.iter_mut().zip(r.sources) {
            *total += add;
        }
    }
    // Uses land on the slice of the day they happened.
    let mut counted: BTreeMap<(i64, usize, &str, &str, &str, bool), u32> = BTreeMap::new();
    for u in uses.iter().filter(|u| in_period(u.ts)) {
        if let Some(&g) = group.get(&(u.agent, u.session.as_str())) {
            let day = day_of((u.agent, u.session.as_str()), u.ts);
            if slices.contains_key(&(day, g)) {
                *counted
                    .entry((day, g, u.kind, u.name.as_str(), u.copy, u.estimated))
                    .or_insert(0) += 1;
            }
            match active.get_mut(&(g, zone.day(u.ts))) {
                Some(on) if u.kind == "skill" => on.skills += 1,
                Some(on) => on.mcp += 1,
                None => {}
            }
        }
    }
    for ((day, g, kind, name, copy, estimated), count) in counted {
        slices.get_mut(&(day, g)).unwrap().used.push(Used {
            kind,
            name: intern(name),
            count,
            copy,
            estimated,
        });
    }
    for ((g, on), did) in active {
        let day = if all { zone.day(start[&keys[g]]) } else { on };
        if let Some(s) = slices.get_mut(&(day, g)) {
            s.active.push(did);
        }
    }
    let mut sessions: Vec<Session> = slices.into_values().collect();
    if all {
        let started = |s: &Session| start[&keys[s.group]];
        sessions.sort_by(|a, b| {
            started(b)
                .cmp(&started(a))
                .then(a.agent.cmp(b.agent))
                .then(a.name.cmp(b.name))
        });
    }
    let totals: Vec<u64> = (0..BUCKETS.len())
        .map(|i| sessions.iter().map(|s| s.sources[i]).sum())
        .collect();
    let token_sources = BUCKETS
        .iter()
        .zip(basis_points(&totals))
        .zip(&totals)
        .map(|((&name, basis_points), &tokens)| Share {
            name,
            basis_points,
            tokens: Some(tokens),
        })
        .collect();
    let mut folders = folders.clone();
    for folder in &mut folders {
        let mut days: BTreeMap<u32, usize> = BTreeMap::new();
        let left_out = found.left_out.iter().filter(|r| r.0 == folder.agent);
        for &(_, ts) in left_out.filter(|r| in_period(r.1)) {
            *days.entry(zone.day(ts) as u32).or_default() += 1;
        }
        folder.left_out = days.into_iter().collect();
    }
    let mut windows = claude_windows(relay.as_deref(), midnight, zone);
    // Readings older than the files the dashboard opens can only describe
    // windows that ended weeks ago, so the week leaves them out whether or
    // not their file was read (one read serves both views).
    let since = now - HISTORY_DAYS * DAY;
    let recent: Vec<Reading> = readings
        .iter()
        .filter(|r| all || r.ts >= since)
        .copied()
        .collect();
    windows.extend(codex::windows(&recent, midnight, zone, notes));
    let weekly_ends = relay
        .as_deref()
        .map(|r| weekly_ends(r, now))
        .filter(|e| !e.is_empty());
    let data = Data {
        source: Source::Local,
        sessions,
        days: (first..=today).map(|d| d as u32).collect(),
        today: today as u32,
        now: ((now + zone.offset(now) - midnight) / 60) as i32,
        windows,
        weekly_ends,
        limit_hits: hits.iter().map(|h| h.1).sum(),
        limit_hits_by_agent: Some(hits.clone()),
        token_sources,
        now_utc: Some(utc(now)),
        folders,
    };
    (data, keys.iter().map(|k| k.1.to_string()).collect())
}

const NOT_SET_UP: &str = "relay not set up";
const NO_READING: &str = "no relay reading yet";

/// Claude windows come only from the statusline relay: with no relay file
/// there is no reading and no guess.
fn claude_windows(relay: Option<&[Reading]>, midnight: i64, zone: &Zone) -> Vec<Window> {
    let mut windows = windows_for("Claude", "relay", relay.unwrap_or_default(), midnight, zone);
    for w in &mut windows {
        if w.readings.is_empty() {
            w.note = Some(if relay.is_some() {
                NO_READING
            } else {
                NOT_SET_UP
            });
        }
    }
    windows
}

/// The 5-hour and weekly rows for one agent. A window is found by its
/// length. Its current instance ends at the latest `resets_at` (which
/// drifts by seconds between events) and starts that many minutes earlier;
/// every reading in that span counts, as a running maximum, because
/// concurrent sessions report slightly older shares.
pub(crate) fn windows_for(
    agent: &'static str,
    source: &'static str,
    readings: &[Reading],
    midnight: i64,
    zone: &Zone,
) -> Vec<Window> {
    [("5-hour", 300u32), ("weekly", 10_080)]
        .into_iter()
        .map(|(name, minutes)| {
            let mine: Vec<&Reading> = readings.iter().filter(|r| r.minutes == minutes).collect();
            let empty = Window {
                agent,
                name,
                source,
                minutes,
                start: None,
                readings: Cow::Owned(Vec::new()),
                note: None,
                precise: Vec::new(),
            };
            let Some(end) = mine.iter().map(|r| r.resets_at).max() else {
                return empty;
            };
            let start = end - i64::from(minutes) * 60;
            let mut current: Vec<&Reading> = mine
                .into_iter()
                .filter(|r| (start..=end).contains(&r.ts))
                .collect();
            current.sort_by_key(|r| r.ts);
            // One offset for the whole window, the one in force at its
            // reset, so the reset reads right and a clock change inside the
            // window moves no reading against another.
            let midnight = midnight - zone.offset(end);
            // One minute grid: the start rounds up, so a reset is never
            // shown early, and each reading keeps its own minute and day.
            let start_minute = (start - midnight).div_euclid(60)
                + i64::from((start - midnight).rem_euclid(60) > 0);
            let mut high = 0.0f64;
            let grid = midnight + start_minute * 60;
            let (points, precise): (Vec<_>, Vec<_>) = current
                .iter()
                .map(|r| {
                    high = high.max(r.percent);
                    let minute = (r.ts - midnight).div_euclid(60) - start_minute;
                    let exact = ((r.ts - grid) as f64 / 60.0).max(0.0);
                    ((minute.max(0) as u32, high.round() as u32), (exact, high))
                })
                .unzip();
            Window {
                start: Some(start_minute as i32),
                readings: Cow::Owned(points),
                precise,
                ..empty
            }
        })
        .collect()
}

/// How the last (up to) 4 Claude weekly windows that have ended finished:
/// the highest share recorded before each reset, oldest first. Resets
/// within an hour of each other are one window, since `resets_at` can
/// drift by seconds.
fn weekly_ends(relay: &[Reading], now: i64) -> Vec<u32> {
    let mut weekly: Vec<&Reading> = relay.iter().filter(|r| r.minutes == 10_080).collect();
    weekly.sort_by_key(|r| r.resets_at);
    let mut ends: Vec<(i64, f64)> = Vec::new();
    for r in weekly {
        match ends.last_mut() {
            Some((end, high)) if r.resets_at - *end < 3600 => {
                *end = (*end).max(r.resets_at);
                *high = high.max(r.percent);
            }
            _ => ends.push((r.resets_at, r.percent)),
        }
    }
    let ended: Vec<u32> = ends
        .into_iter()
        .filter(|(end, _)| *end <= now)
        .map(|(_, high)| high.round() as u32)
        .collect();
    ended[ended.len().saturating_sub(4)..].to_vec()
}

/// `history[]` for `--json --history`: History's sessions, newest first,
/// under the same rules as `sessions[]`.
pub(crate) fn history_export(history: &Data) -> Value {
    sessions_json(&history.sessions).into()
}

/// How many requests of each date Lens left out because they may be
/// copies, by agent.
pub(crate) fn left_out_export(data: &Data) -> Value {
    let days = |f: &LogFolder| -> serde_json::Map<String, Value> {
        let days = f.left_out.iter();
        days.map(|&(day, n)| (date(day), n.into())).collect()
    };
    let agents = data.folders.iter();
    agents
        .map(|f| (f.agent.to_string(), days(f).into()))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

/// How many log files of each agent weren't fully read, and why.
fn skipped_export(data: &Data) -> Value {
    let agents = data.folders.iter().map(|f| {
        let s = f.skipped;
        let why = serde_json::json!({
            "unopened": s.unopened,
            "damaged": s.damaged,
            "unknown": s.unknown,
        });
        (f.agent.to_string(), why)
    });
    agents.collect::<serde_json::Map<String, Value>>().into()
}

/// "2026-11-25".
pub(crate) fn date(day: u32) -> String {
    let (y, m, d) = civil_from_days(i64::from(day));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Sessions as the export holds them: no titles, names, paths or IDs.
fn sessions_json(sessions: &[Session]) -> Vec<Value> {
    sessions.iter().map(session_json).collect()
}

fn session_json(s: &Session) -> Value {
    let uses = |kind: &str| -> u32 {
        s.used
            .iter()
            .filter(|u| u.kind == kind)
            .map(|u| u.count)
            .sum()
    };
    serde_json::json!({
        "session": s.group,
        "day": s.day,
        "date": date(s.day),
        "days": s.active.iter().map(|a| serde_json::json!({
            "date": date(a.day),
            "requests": a.requests,
            "skill_uses": a.skills,
            "mcp_uses": a.mcp,
        })).collect::<Vec<_>>(),
        "workspace": s.workspace,
        "agent": s.agent,
        "incomplete": s.incomplete,
        "skill_uses": uses("skill"),
        "mcp_uses": uses("MCP"),
        "requests": s.requests.iter().map(|r| serde_json::json!({
            "worker": r.worker,
            "model": r.model,
            "tokens": r.tokens,
            "api_equivalent_cents": r.exact,
        })).collect::<Vec<_>>(),
    })
}

/// The local export: aggregates only, and nothing synthetic. No titles,
/// names, paths, prompts or IDs; sessions are numbered in start order
/// instead.
pub(crate) fn export(data: &Data) -> Value {
    let token_sources: Vec<_> = data
        .token_sources
        .iter()
        .map(|s| {
            serde_json::json!({
                "source": s.name,
                "basis_points": s.basis_points,
                "estimated_tokens": s.tokens,
            })
        })
        .collect();
    let sessions = sessions_json(&data.sessions);
    let mut workspaces: Vec<&str> = data.sessions.iter().map(|s| s.workspace).collect();
    workspaces.sort_unstable();
    workspaces.dedup();
    let by_agent: serde_json::Map<String, Value> = data
        .limit_hits_by_agent
        .iter()
        .flatten()
        .map(|&(agent, n)| (agent.to_string(), n.into()))
        .collect();
    serde_json::json!({
        "source": "local",
        "synthetic": false,
        "period": data.period(),
        "now": data.now_utc,
        "today": date(data.today),
        "workspaces": workspaces,
        "agents": crate::fixture::AGENTS,
        "estimated_sections": ["token_sources", "sessions.skill_uses (Codex)"],
        "windows": data.windows,
        "now_minutes_from_nov_18": Value::Null,
        "claude_weekly_ends_percent": data.weekly_ends,
        "limit_hits": data.limit_hits,
        "limit_hits_by_agent": by_agent,
        "skipped_logs": skipped_export(data),
        "left_out_requests": left_out_export(data),
        "token_sources": token_sources,
        "sessions": sessions,
    })
}
