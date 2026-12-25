#!/usr/bin/env node
// Counts the Codex logs on this machine without Lens's code and compares the
// result with Lens's own export, request by request: sessions, requests per
// day and per model, and tokens by the day each session began.
//
// Lens decides what is a copy of another thread's history by the log's header
// and the time of its lines. This count goes by content. It reads every request
// in every log and takes two for one only when they have the same response
// id, or, in logs from before Codex wrote those, the same size, the same
// running total of their thread and no other reading of the usage limits. So
// a Lens that counts a copy, or drops a request that is no copy, differs from
// it, and every request Lens leaves out has to be one it says it left out.
// It uses a log's header only to group threads into sessions, to see that a log
// goes on from the total of an older one it names, and at the end, where what
// Lens left out has to stand at the start of a log that can open with a copy.
//
// What it can't catch:
// - Whether a request that Lens says may be a copy is one. If its original is
//   in no log here, nothing on this machine can tell.
// - Two real requests alike in all of the above. They count once here. This
//   says DIFFER if Lens tells them apart, and nothing if it doesn't either.
// - A log that both read wrong in the same way: Lens's size of a request
//   from a token_count event is ccusage's rule, and it is used here too, and so
//   is what Lens knows of which logs can open with a copy.
// - The size of a request that has no usage record in a log that has them. It
//   is counted by neither, and this says DIFFER.
// - Dollars. It compares requests and tokens by model, not prices.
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

/** One log's header, usage records and token_count events. */
async function read(file) {
  const raw = createReadStream(file);
  const text = file.endsWith(".zst") ? raw.pipe(zlib.createZstdDecompress()) : raw;
  raw.on("error", (e) => text.destroy(e));
  const log = { meta: null, other: null, records: [], events: [], bare: 0, own: null, restarts: 0, cut: false };
  let total = null, model = "unknown", billed = false;
  // A thread's running total can start again from zero. The request after
  // that is all the new total holds, and what it had reached still counts.
  const running = { records: [null, 0], events: [null, 0] };
  const reach = (kind, now, usage) => {
    const [last, before] = running[kind], restart = last && size(now) < size(last) && String(now) === String(usage);
    if (restart) log.restarts++;
    running[kind] = [now, before + (restart ? size(last) : 0)];
    return running[kind][1] + size(now);
  };
  let reached = null;
  try {
    for await (const line of createInterface({ input: text, crlfDelay: Infinity })) {
      if (!/"(session_meta|turn_context|token_usage_record|token_count)"/.test(line)) continue;
      let l;
      try { l = JSON.parse(line); } catch { continue; }
      const p = l.payload ?? {}, at = Math.floor(Date.parse(l.timestamp) / 1000);
      if (l.type === "session_meta") { log.meta ??= p; if (p.id !== log.meta.id) log.other ??= p.id; }
      if (l.type === "turn_context" && p.model) model = p.model;
      if (l.type === "token_usage_record" && p.usage && p.response_id && at) {
        log.records.push({ at, id: p.response_id, t: parts(p.usage), model, says: p.model ?? model });
        log.own = p.thread_token_usage ? reach("records", parts(p.thread_token_usage), parts(p.usage)) : null;
        billed = true;
      }
      if (l.type === "event_msg" && p.type === "token_count" && p.info) {
        const now = p.info.total_token_usage ? parts(p.info.total_token_usage) : null;
        const moved = !now || String(now) !== String(total);
        const t = moved && p.info.last_token_usage ? parts(p.info.last_token_usage) : now ? now.map((n, i) => Math.max(0, n - (total?.[i] ?? 0))) : null;
        if (now) { total = now; reached = reach("events", now, p.info.last_token_usage ? parts(p.info.last_token_usage) : null); }
        if (at && t?.some(Boolean)) {
          // Its record, if Codex wrote one, comes just before it.
          const limits = p.rate_limits && ["primary", "secondary"].map((k) => [p.rate_limits[k]?.used_percent, p.rate_limits[k]?.resets_at]);
          log.events.push({ at, t, model, billed, older: !log.records.length, key: `${t} ${now}`, limits: limits && String(limits), fresh: String(now) === String(t) });
          if (log.records.length && !billed) log.bare++;
          billed = false;
        }
      }
    }
  } catch { log.cut = true; }
  if (!log.records.length) log.own = reached;
  return log;
}
/** Input, cached input, cache writes, output, as Codex logs them. */
const parts = (u) => [u.input_tokens, u.cached_input_tokens, u.cache_write_input_tokens ?? u.cache_creation_input_tokens, u.output_tokens].map((n) => n ?? 0);
/** Input and output: cached and written tokens are inside the input. */
const size = (t) => t[0] + t[3];

const threads = new Map(), seen = new Set(), ids = new Set(), everyId = new Set(), passed = [], logs = [];
let cut = 0, noSession = 0, moved = 0, bare = 0;
for (const file of files) {
  const log = await read(file);
  cut += log.cut;
  for (const r of log.records) everyId.add(r.id);
  if (!log.meta?.id) { noSession += !log.cut; continue; }
  bare += log.bare;
  const { id } = log.meta, revert = basename(file).match(/_([0-9a-f-]{36})\.jsonl/)?.[1] ?? "", key = id + " " + revert;
  if (seen.has(key)) { passed.push([key, log]); continue; }
  seen.add(key);
  moved += log.records.filter((r) => r.says !== r.model).length;
  logs.push({ ...log, id, key });
  const parent = log.meta.parent_thread_id ?? log.meta.source?.subagent?.thread_spawn?.parent_thread_id;
  if (!revert || !threads.has(id)) threads.set(id, { parent, requests: [] });
}
// Every request once, the first time it was logged. An event that belongs to
// a usage record stands for that record's request, so a copy of the event is
// one of it too.
// Two threads can begin with requests of one size, so there the usage limits
// logged with them tell. Later on, or in a log that names an older one and goes
// on from its total, the running total does.
const alikes = (a, b) => !a.fresh || b.log.meta.history_base || !a.limits || !b.limits || a.limits === b.limits;
const known = new Map();
let copies = 0;
const line = logs.flatMap((log, n) => log.events.filter((e) => e.billed || e.older).map((e, i) => ({ ...e, log, n, i })));
line.sort((a, b) => b.billed - a.billed || a.at - b.at || a.n - b.n || a.i - b.i);
for (const e of line) {
  const alike = known.get(e.key) ?? known.set(e.key, []).get(e.key);
  const first = alike.find((k) => k.log !== e.log && alikes(k, e) && (k.at <= e.at || k.billed));
  if (first && !e.billed) { copies++; e.log.copies = true; continue; }
  alike.push(e);
  if (!e.billed) threads.get(e.log.id).requests.push(e);
}
// A fork can log a record again with its own time.
const records = logs.flatMap((log) => log.records.map((r) => ({ ...r, log })));
for (const r of records.sort((a, b) => a.at - b.at)) if (!ids.has(r.id)) { ids.add(r.id); threads.get(r.log.id).requests.push(r); }
// A log that began its running total itself and holds no copy: the total has
// to be the sum of its requests.
const agree = { yes: 0, no: 0, tokens: 0, restarts: 0 };
for (const log of logs) {
  if (log.own === null || log.copies || !log.events[0]?.fresh || log.records.length && log.events[0].older) continue;
  const off = log.own - (log.records.length ? log.records : log.events).reduce((n, r) => n + size(r.t), 0);
  agree[off ? "no" : "yes"]++;
  agree.restarts += log.restarts;
  agree.tokens += off;
}

const day = (at) => { const d = new Date(at * 1000); return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-"); };
const root = (id) => { for (let n = 0; n < threads.size; n++) { const p = threads.get(id).parent; if (!p || !threads.has(p)) break; id = p; } return id; };
const split = ([input, cached, written, output]) => { const c = Math.min(cached, input), w = Math.min(written, input - c); return [input - c - w, c, w, output]; };

// Its output holds titles, so nothing of it is printed if this fails.
let out;
try {
  out = JSON.parse(execFileSync(bin, ["--json", "--history"], { encoding: "utf8", maxBuffer: 2 ** 30, stdio: ["ignore", "pipe", "ignore"] }));
} catch (e) {
  console.error(`Lens gave no export to compare (${e.status ?? e.code ?? "not JSON"})`);
  process.exit(2);
}
const history = out.history.filter((s) => s.agent === "Codex" && s.requests.length);
const told = out.history_left_out_requests?.Codex ?? {};
// Take Lens's requests away from these ones. What is left over, Lens left
// out. Of requests alike, the ones a log opens with go last.
const theirs = new Map();
for (const s of history) for (const r of s.requests) { const k = `${r.model} ${r.tokens}`; theirs.set(k, (theirs.get(k) ?? 0) + 1); }
const ours = [...threads].flatMap(([id, t]) => t.requests.map((r) => ({ ...r, id, tokens: split(r.t) })));
ours.sort((a, b) => (b.i ?? 1e9) - (a.i ?? 1e9));
const missing = [];
for (const r of ours) {
  const k = `${r.model} ${r.tokens}`, n = theirs.get(k) ?? 0;
  if (n) theirs.set(k, n - 1); else { missing.push(r); r.gone = true; }
}
const extra = [...theirs.values()].reduce((a, b) => a + b, 0);

const tally = () => ({ sessions: 0, requests: 0, tokens: [0, 0, 0, 0], requestsOn: {}, tokensFrom: {}, byModel: {} });
const model = (sum, name, t) => { const m = (sum.byModel[name] ??= [0, 0]); m[0]++; m[1] += t.reduce((a, b) => a + b, 0); };
const raw = tally(), lens = tally();
const add = (sum, date, t) => { const on = (sum.tokensFrom[date] ??= [0, 0, 0, 0]); t.forEach((n, i) => { on[i] += n; sum.tokens[i] += n; }); };
const sessions = new Map();
for (const r of ours) if (!r.gone) { const s = root(r.id); sessions.set(s, [...(sessions.get(s) ?? []), r]); }
for (const requests of sessions.values()) {
  raw.sessions++;
  const began = day(requests.reduce((n, r) => Math.min(n, r.at), Infinity));
  for (const { at, model: name, tokens } of requests) {
    raw.requests++;
    raw.requestsOn[day(at)] = (raw.requestsOn[day(at)] ?? 0) + 1;
    add(raw, began, tokens);
    model(raw, name, tokens);
  }
}
for (const s of history) {
  lens.sessions++;
  for (const d of s.days) if (d.requests) lens.requestsOn[d.date] = (lens.requestsOn[d.date] ?? 0) + d.requests;
  for (const r of s.requests) { lens.requests++; add(lens, s.date, r.tokens); model(lens, r.model, r.tokens); }
}

const packed = files.filter((f) => f.endsWith(".zst")).length;
console.log(`${files.length} logs (${packed} compressed), ${threads.size} threads; ${cut} cut short or damaged, ${noSession} with no session`);
console.log("skipped_logs from Lens:", JSON.stringify(out.skipped_logs?.Codex));
const show = (n) => n.toLocaleString("en-US");
const row = (what, a, b) => { const same = String(a) === String(b); console.log(`${same ? "same  " : "DIFFER"} ${what}: raw ${[a].flat().map(show).join(" / ")}${same ? "" : `, Lens ${[b].flat().map(show).join(" / ")}`}`); return same; };
// First the two that find a wrong count, then the sums of what both count.
const onDay = {};
for (const r of missing) onDay[day(r.at)] = (onDay[day(r.at)] ?? 0) + 1;
const list = (days) => Object.entries(days).sort().map(([d, n]) => `${d}: ${n}`).join(", ") || "none";
let same = [
  row("requests Lens counts that no log has, or counts twice", 0, extra),
  row("requests Lens leaves out", missing.length, Object.values(told).reduce((a, b) => a + b, 0)),
  row("sessions", raw.sessions, lens.sessions), row("requests both count", raw.requests, lens.requests), row("tokens (fresh / cache read / cache write / output)", raw.tokens, lens.tokens),
].every(Boolean);
if (list(onDay) !== list(told)) { console.log(`DIFFER days of the requests left out: raw ${list(onDay)}; Lens ${list(told)}`); same = false; }
for (const [what, field, none] of [["requests on", "requestsOn", 0], ["tokens of sessions begun", "tokensFrom", [0, 0, 0, 0]], ["requests and tokens of", "byModel", [0, 0]]]) {
  const dates = [...new Set([...Object.keys(raw[field]), ...Object.keys(lens[field])])].sort();
  const off = dates.filter((d) => String(raw[field][d] ?? none) !== String(lens[field][d] ?? none));
  console.log(`${what}: ${dates.length - off.length} of ${dates.length} ${field === "byModel" ? "models" : "days"} the same`);
  for (const d of off) row(`${what} ${d}`, raw[field][d] ?? none, lens[field][d] ?? none);
  if (off.length) same = false;
}
// A log says when it can open with a copy: it names the thread it was forked
// from, or holds that one's header, or is a subagent's from a Codex older than
// 0.136, which might not say. One that names an older log goes on from its
// total. What Lens leaves out of any other is use.
const older = (v) => { const [major, minor] = String(v ?? "").split(".").map(Number); return !(major > 0 || minor >= 136); };
const canCopy = ({ meta, other }) => meta.forked_from_id || meta.history_base || other || (meta.parent_thread_id || meta.source?.subagent) && older(meta.cli_version);
const tokensOf = (list) => list.reduce((n, r) => n + size(r.t), 0);
const real = missing.filter((r) => !r.key || !canCopy(r.log)), may = missing.filter((r) => !real.includes(r));
if (real.length) same = false;
console.log(`${real.length ? "DIFFER" : "same  "} of those left out, requests from a log that can hold no copy: ${real.length}`);
// A copy comes ahead of the log's own requests.
const own = new Map();
for (const r of ours) if (!r.gone && r.key) own.set(r.log, Math.min(own.get(r.log) ?? Infinity, r.i));
const behind = may.filter((r) => r.i > (own.get(r.log) ?? Infinity)).length;
if (behind) same = false;
console.log(`${behind ? "DIFFER" : "same  "} of those left out, requests that come after one Lens counts in the same log: ${behind}`);
const from = new Set(may.map((r) => r.log));
console.log(`left out because they may be copies: ${show(may.length)} requests, ${show(tokensOf(may))} tokens, in ${from.size} logs; ${[...from].filter((l) => l.meta.forked_from_id || l.other).length} of these logs name the thread they were forked from`);
// What doesn't depend on which files and events count as copies.
const missed = [...everyId].filter((id) => !ids.has(id)).length;
const kept = new Map(logs.map((l) => [l.key, new Set(l.events.map((e) => e.key))]));
const other = passed.filter(([key, log]) => log.events.some((e) => e.older && !kept.get(key).has(e.key))).length;
console.log(`${missed || other ? "DIFFER" : "same  "} nothing passed over: ${show(everyId.size)} response ids in all files, ${missed} not counted; ${passed.length} second copies, ${other} with requests the first lacks`);
if (missed || other) same = false;
console.log(`logs whose own running total agrees: ${agree.yes} of ${agree.yes + agree.no}, ${show(agree.tokens)} tokens apart; ${agree.restarts} restarts from zero`);
console.log(`requests logged again in another log, counted once: ${show(copies)}`);
console.log(`requests from before Codex logged records, in logs that have both: ${show(logs.filter((l) => l.records.length).flatMap((l) => l.events).filter((e) => e.older).length)}`);
if (bare) same = false;
console.log(`${bare ? "DIFFER" : "same  "} requests after a log's first usage record that have none, which neither counts: ${bare}`);
console.log(`records that name another model than their turn: ${moved}`);
const unpriced = {};
for (const s of history) for (const r of s.requests) if (!r.api_equivalent_cents) unpriced[r.model] = (unpriced[r.model] ?? 0) + 1;
console.log("unpriced Codex requests by model:", JSON.stringify(unpriced));
process.exit(same ? 0 : 1);
