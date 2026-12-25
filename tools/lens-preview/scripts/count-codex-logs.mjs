#!/usr/bin/env node
// Counts the Codex logs on this machine without Lens's code and compares the
// result with Lens's own export: sessions, requests per day and per model,
// and tokens by the day each session began. It leaves out copies by the same
// rules as Lens, so it also checks them against what doesn't depend on those
// rules: every response id in every file, and the running total each thread
// keeps of itself.
//
//   node scripts/count-codex-logs.mjs LENS_BIN
//
// Reads CODEX_HOME, else ~/.codex, plain and compressed logs alike, and
// writes nothing. Prints dates, models and totals only: no title, path,
// prompt or id.
// Exits 1 when anything differs. Close Codex first: a session still being
// written can change between the two counts. Needs Node 22.15 or later.
import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import { createInterface } from "node:readline";
import zlib from "node:zlib";

const bin = process.argv[2];
if (!bin || !zlib.createZstdDecompress) {
  console.error(bin ? "needs Node 22.15 or later" : "usage: node scripts/count-codex-logs.mjs LENS_BIN");
  process.exit(2);
}
const home = process.env.CODEX_HOME || join(homedir(), ".codex");
const under = (dir, deep) => !existsSync(dir) ? [] : readdirSync(dir, { recursive: deep, withFileTypes: true })
  .filter((e) => e.isFile() && /\.jsonl(\.zst)?$/.test(e.name)).map((e) => join(e.parentPath, e.name)).sort();
const all = [...under(join(home, "sessions"), true), ...under(join(home, "archived_sessions"), false)];
const files = all.filter((f) => !f.endsWith(".zst") || !all.includes(f.slice(0, -4)));

/** One log's header, usage records and token_count events, and how many of the
 * events come before its first record. */
async function read(file) {
  const raw = createReadStream(file);
  const text = file.endsWith(".zst") ? raw.pipe(zlib.createZstdDecompress()) : raw;
  raw.on("error", (e) => text.destroy(e));
  const log = { meta: null, copied: false, records: [], events: [], before: 0, bare: 0, own: null, cut: false };
  let total = null, model = "unknown", billed = false;
  try {
    for await (const line of createInterface({ input: text, crlfDelay: Infinity })) {
      if (!/"(session_meta|turn_context|token_usage_record|token_count)"/.test(line)) continue;
      let l;
      try { l = JSON.parse(line); } catch { continue; }
      const p = l.payload ?? {}, at = Math.floor(Date.parse(l.timestamp) / 1000);
      if (l.type === "session_meta") { log.meta ??= p; log.copied ||= p.id !== log.meta.id; }
      if (l.type === "turn_context" && p.model) model = p.model;
      if (l.type === "token_usage_record" && p.usage && p.response_id && at) {
        if (!log.records.length) log.before = log.events.length;
        log.records.push({ at, id: p.response_id, t: parts(p.usage), model, says: p.model ?? model });
        log.own = p.thread_token_usage ? parts(p.thread_token_usage) : null;
        billed = true;
      }
      if (l.type === "event_msg" && p.type === "token_count" && p.info) {
        const now = p.info.total_token_usage ? parts(p.info.total_token_usage) : null;
        const moved = !now || String(now) !== String(total);
        const t = moved && p.info.last_token_usage ? parts(p.info.last_token_usage) : now ? now.map((n, i) => Math.max(0, n - (total?.[i] ?? 0))) : null;
        if (now) total = now;
        if (at && t?.some(Boolean)) {
          log.events.push({ at, t, model });
          if (log.records.length && !billed) log.bare++;
          billed = false;
        }
      }
    }
  } catch { log.cut = true; }
  if (!log.records.length) { log.before = log.events.length; log.own = total; }
  return log;
}
/** Input, cached input, cache writes, output, as Codex logs them. */
const parts = (u) => [u.input_tokens, u.cached_input_tokens, u.cache_write_input_tokens ?? u.cache_creation_input_tokens, u.output_tokens].map((n) => n ?? 0);

const threads = new Map(), seen = new Set(), ids = new Set(), everyId = new Set(), passed = [];
let cut = 0, noSession = 0, older = 0, moved = 0, bare = 0, guessed = 0;
const agree = { yes: 0, no: 0, tokens: 0 };
for (const file of files) {
  const log = await read(file);
  cut += log.cut;
  for (const r of log.records) everyId.add(r.id);
  if (!log.meta?.id) { noSession += !log.cut; continue; }
  const alone = !log.copied && !log.meta.source?.subagent;
  bare += log.bare;
  const { id } = log.meta, revert = basename(file).match(/_([0-9a-f-]{36})\.jsonl/)?.[1] ?? "", key = id + " " + revert;
  if (seen.has(key)) { passed.push([id, log]); continue; }
  seen.add(key);
  const parent = log.meta.parent_thread_id ?? log.meta.source?.subagent?.thread_spawn?.parent_thread_id;
  const t = threads.get(id) ?? { parent, from: parent ?? log.meta.forked_from_id, at: Date.parse(log.meta.timestamp) / 1000, events: [], requests: [], counted: false };
  t.events.push(...log.events);
  if (!log.records.length) { t.requests.push(...log.events); t.counted = log.events.length > 0; }
  else {
    // Codex logs records since the end of August 2026: events before the
    // first one are the thread's older requests, unless they can be another
    // thread's or an earlier file's.
    const first = t.from || revert || !alone ? [] : log.events.slice(0, log.before);
    older += first.length;
    moved += log.records.filter((r) => r.says !== r.model).length;
    t.requests.push(...first, ...log.records.filter((r) => !ids.has(r.id) && ids.add(r.id)));
  }
  // A thread's own running total: of its records, else of its events. One
  // that began as a copy counts its parent's use too, so it can't be told.
  if (!t.from && !revert && alone && log.own) {
    const sum = (list) => list.reduce((n, r) => n + r.t[0] + r.t[3], 0);
    const off = log.own[0] + log.own[3] - sum(log.records.length ? log.records : log.events);
    agree[off ? "no" : "yes"]++;
    agree.tokens += off;
  }
  threads.set(id, t);
}
// Older forks and subagents begin with a copy of their parent's events up to
// then. With nothing of the parent's to match, as when its log is gone, what
// was written in one go at the start is taken for the copy.
let copies = 0;
for (const t of threads.values()) {
  if (!t.counted || !t.from) continue;
  copies++;
  const all = threads.get(t.from)?.events ?? [], late = t.at ? all.findIndex((e) => e.at > t.at) : -1;
  const from = late < 0 ? all : all.slice(0, late);
  let n = 0;
  while (n < t.events.length && n < from.length && String(t.events[n].t) === String(from[n].t)) n++;
  const near = (a, b) => b - a >= 0 && b - a <= 1;
  if (!n && t.events.length > 1 && (!t.at || Math.abs(t.events[0].at - t.at) <= 1) && near(t.events[0].at, t.events[1].at)) {
    for (n = 1; n < t.events.length && near(t.events[n - 1].at, t.events[n].at); n++);
    guessed += n;
  }
  t.requests = t.requests.slice(n);
}

const day = (at) => { const d = new Date(at * 1000); return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-"); };
const root = (id) => { for (let n = 0; n < threads.size; n++) { const p = threads.get(id).parent; if (!p || !threads.has(p)) break; id = p; } return id; };
const sessions = new Map();
for (const [id, t] of threads) if (t.requests.length) sessions.set(root(id), [...(sessions.get(root(id)) ?? []), ...t.requests]);

const tally = () => ({ sessions: 0, requests: 0, tokens: [0, 0, 0, 0], requestsOn: {}, tokensFrom: {}, byModel: {} });
const model = (sum, name, t) => { const m = (sum.byModel[name] ??= [0, 0]); m[0]++; m[1] += t.reduce((a, b) => a + b, 0); };
const raw = tally(), lens = tally();
const add = (sum, date, t) => { const on = (sum.tokensFrom[date] ??= [0, 0, 0, 0]); t.forEach((n, i) => { on[i] += n; sum.tokens[i] += n; }); };
for (const requests of sessions.values()) {
  raw.sessions++;
  const began = day(Math.min(...requests.map((r) => r.at)));
  for (const { at, model: name, t: [input, cached, written, output] } of requests) {
    raw.requests++;
    raw.requestsOn[day(at)] = (raw.requestsOn[day(at)] ?? 0) + 1;
    const c = Math.min(cached, input), w = Math.min(written, input - c);
    add(raw, began, [input - c - w, c, w, output]);
    model(raw, name, [input - c - w, c, w, output]);
  }
}
// Its output holds titles, so nothing of it is printed if this fails.
let out;
try {
  out = JSON.parse(execFileSync(bin, ["--json", "--history"], { encoding: "utf8", maxBuffer: 2 ** 30, stdio: ["ignore", "pipe", "ignore"] }));
} catch (e) {
  console.error(`Lens gave no export to compare (${e.status ?? e.code ?? "not JSON"})`);
  process.exit(2);
}
for (const s of out.history.filter((s) => s.agent === "Codex" && s.requests.length)) {
  lens.sessions++;
  for (const d of s.days) lens.requestsOn[d.date] = (lens.requestsOn[d.date] ?? 0) + d.requests;
  for (const r of s.requests) { lens.requests++; add(lens, s.date, r.tokens); model(lens, r.model, r.tokens); }
}

const packed = files.filter((f) => f.endsWith(".zst")).length;
console.log(`${files.length} logs (${packed} compressed), ${threads.size} threads; ${cut} cut short or damaged, ${noSession} with no session, ${copies} older forks or subagents`);
console.log("skipped_logs from Lens:", JSON.stringify(out.skipped_logs?.Codex));
const show = (n) => n.toLocaleString("en-US");
const row = (what, a, b) => { const same = String(a) === String(b); console.log(`${same ? "same  " : "DIFFER"} ${what}: raw ${[a].flat().map(show).join(" / ")}${same ? "" : `, Lens ${[b].flat().map(show).join(" / ")}`}`); return same; };
let same = [row("sessions", raw.sessions, lens.sessions), row("requests", raw.requests, lens.requests), row("tokens (fresh / cache read / cache write / output)", raw.tokens, lens.tokens)].every(Boolean);
for (const [what, field, none] of [["requests on", "requestsOn", 0], ["tokens of sessions begun", "tokensFrom", [0, 0, 0, 0]], ["requests and tokens of", "byModel", [0, 0]]]) {
  const dates = [...new Set([...Object.keys(raw[field]), ...Object.keys(lens[field])])].sort();
  const off = dates.filter((d) => String(raw[field][d] ?? none) !== String(lens[field][d] ?? none));
  console.log(`${what}: ${dates.length - off.length} of ${dates.length} ${field === "byModel" ? "models" : "days"} the same`);
  for (const d of off) same = row(`${what} ${d}`, raw[field][d] ?? none, lens[field][d] ?? none) && same;
  if (off.length) same = false;
}
// What doesn't depend on which files and events count as copies.
const missed = [...everyId].filter((id) => !ids.has(id)).length;
const other = passed.filter(([id, log]) => log.before && log.events.slice(0, log.before).some((e) => !threads.get(id).events.some((k) => String(k.t) === String(e.t)))).length;
console.log(`${missed || other ? "DIFFER" : "same  "} nothing passed over: ${everyId.size.toLocaleString("en-US")} response ids in all files, ${missed} not counted; ${passed.length} second copies, ${other} with requests the first lacks`);
if (missed || other) same = false;
console.log(`threads whose own running total agrees: ${agree.yes} of ${agree.yes + agree.no}, ${agree.tokens.toLocaleString("en-US")} tokens apart`);
console.log(`requests from before Codex logged records, in threads that have both: ${older}`);
console.log(`requests with no record of their own after a thread's first record, which Lens leaves out: ${bare}`);
console.log(`requests taken for a parent's copy only because they were written in one go: ${guessed}`);
console.log(`records that name another model than their turn: ${moved}`);
const unpriced = {};
for (const s of out.history.filter((s) => s.agent === "Codex")) for (const r of s.requests) if (!r.api_equivalent_cents) unpriced[r.model] = (unpriced[r.model] ?? 0) + 1;
console.log("unpriced Codex requests by model:", JSON.stringify(unpriced));
process.exit(same ? 0 : 1);
