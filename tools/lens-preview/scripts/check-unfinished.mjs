// Lists the agent sessions left unfinished on this machine a second time,
// without Lens's code, to compare with the page `--open` saves. It follows the
// same rule, so agreement shows that Lens does what the rule says, not that
// the rule is right.
//
//   node check-unfinished.mjs [days]     (default 28)
//
// It needs Node 22.15 or later. It opens Claude Code and Codex logs for reading
// and asks git about the files they edited; it writes nothing and uses no
// network. Lines under COUNTS name no session. The two lists after them do:
// titles, folders and ids, for your own screen. JSON=1 prints the list alone.
import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import { createInterface } from "node:readline";
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import path from "node:path";
import zlib from "node:zlib";

const HOUR = 3600e3, DAY = 24 * HOUR, NOW = Date.now(), DAYS = Number(process.argv[2] || 28), SINCE = NOW - DAYS * DAY, QUIET = 12 * HOUR;
const CLAUDE = path.join(process.env.CLAUDE_CONFIG_DIR || path.join(homedir(), ".claude"), "projects");
const CODEX = process.env.CODEX_HOME || path.join(homedir(), ".codex");
const DEFAULT = /^(HEAD|main|master|trunk|develop|)$/;
const sessions = new Map(), odd = { badLines: 0, unreadable: 0 }, seen = {};
const count = (k) => (seen[k] = (seen[k] || 0) + 1);
const get = (agent, id) => sessions.get(agent + id) ?? sessions.set(agent + id, { agent, id, title: "", cwd: "", branch: "", first: 0, last: 0, end: "done", touched: new Map(), from: "" }).get(agent + id);
const plain = (f) => path.normalize(process.platform === "win32" ? f.replace(/^\\\\\?\\/, "").replace(/^[a-z]:/, (d) => d.toUpperCase()) : f);
const touch = (s, file, at) => { const f = plain(path.isAbsolute(file) ? file : path.resolve(s.cwd || "/", file)); s.touched.set(f, Math.max(at, s.touched.get(f) || 0)); };

function files(dir, out = []) {
  let list = []; try { list = readdirSync(dir, { withFileTypes: true }); } catch { return out; }
  for (const e of list) { const p = path.join(dir, e.name); if (e.isDirectory()) files(p, out); else if (/\.jsonl(\.zst)?$/.test(e.name) && statSync(p).mtimeMs >= SINCE) out.push(p); }
  return out;
}
async function* lines(file) {
  let input = createReadStream(file);
  if (file.endsWith(".zst")) { if (!zlib.createZstdDecompress) { odd.unreadable++; return; } const z = zlib.createZstdDecompress(); input.on("error", (e) => z.destroy(e)); input = input.pipe(z); }
  try { for await (const raw of createInterface({ input, crlfDelay: Infinity })) { if (!raw.trim()) continue; let l; try { l = JSON.parse(raw); } catch { odd.badLines++; continue; } yield l; } } catch { odd.unreadable++; }
}

// The files a patch names: plain text, or inside JSON or code, where a line break is \\n and a backslash doubled.
function patched(text) {
  if (!text.includes("*** Begin Patch")) return [];
  let v = null; try { v = JSON.parse(text); } catch { /* not JSON */ }
  if (v && typeof v === "object") { const all = []; JSON.stringify(v, (k, x) => (typeof x === "string" && all.push(...patched(x)), x)); return all.map((f) => (typeof v.workdir === "string" && !path.isAbsolute(f) ? path.join(v.workdir, f) : f)); }
  if (/\*\*\* Begin Patch\r?\n/.test(text)) return [...text.matchAll(/\*\*\* (?:Update File|Add File|Delete File|Move to): ([^\r\n]+)/g)].map((m) => m[1].trim());
  return [...text.matchAll(/\*\*\* (?:Update File|Add File|Delete File|Move to): ((?:\\[^nr]|[^\\"'`\r\n])+)/g)].map((m) => m[1].replace(/\\(.)/g, "$1").trim());
}

// ---- Claude Code: one file a session; its subagents' files only add edits.
const ids = new Map();
const ASKS = new Set(["AskUserQuestion", "ExitPlanMode"]), EDITS = { Edit: "file_path", Write: "file_path", MultiEdit: "file_path", NotebookEdit: "notebook_path" };
for (const file of files(CLAUDE)) {
  const parts = path.relative(CLAUDE, file).split(path.sep), sub = parts.length > 2;
  const s = get("Claude", sub ? parts[1] : path.basename(file, ".jsonl")), open = new Map();
  let end = "done", at = 0, first = 0, response = null;
  const edits = new Map(); // an edit counts once its result isn't an error, or if none came
  for await (const l of lines(file)) {
    const t = Date.parse(l.timestamp || "") || 0, blocks = Array.isArray(l.message?.content) ? l.message.content : [];
    if (l.cwd && !sub) s.cwd = l.cwd; if (l.gitBranch && !sub) s.branch = l.gitBranch; if (l.entrypoint && !sub) s.from = l.entrypoint;
    if (l.type === "custom-title") { s.title = l.customTitle; s.named = true; } else if (l.type === "ai-title" && !s.named) s.title = l.aiTitle;
    for (const b of blocks) {
      if (b.type === "tool_use" && EDITS[b.name] && b.input?.[EDITS[b.name]]) { edits.set(b.id, [b.input[EDITS[b.name]], t]); count("Claude " + b.name); }
      else if (b.type === "tool_result" && edits.has(b.tool_use_id)) { if (b.is_error !== true) touch(s, ...edits.get(b.tool_use_id)); else count("Claude edits that failed"); edits.delete(b.tool_use_id); }
    }
    if (sub || l.isSidechain) continue;
    let now = null; // how this line leaves the session
    if (l.type === "assistant") {
      const limits = [l.quotaLimits, l.apiErrorParams?.rate_limit_info].flat().filter((q) => q?.status === "rejected" && /^(five_hour|seven_day)/.test(q.rateLimitType));
      if (limits.length && !l.isApiErrorMessage && l.message?.model !== "<synthetic>") count("Claude limit notes on ordinary answers");
      if (l.isApiErrorMessage || l.message?.model === "<synthetic>") now = limits.length ? "limit" : l.isApiErrorMessage ? "cut" : null;
      else {
        if (l.message?.id !== response) { open.clear(); response = l.message?.id ?? ""; } // what an older response waited for is over
        s.lastId = response; (ids.get(response) ?? ids.set(response, new Set()).get(response)).add(s);
        for (const b of blocks) if (b.type === "tool_use") open.set(b.id, b.name);
        now = open.size ? "cut" : blocks.some((b) => b.type === "text") && l.message.stop_reason !== "tool_use" ? "done" : "cut";
      }
    } else if (l.type === "user") {
      const results = blocks.filter((b) => b.type === "tool_result"), texts = [l.message?.content, ...blocks.map((b) => b.text)].filter((x) => typeof x === "string");
      for (const b of results) open.delete(b.tool_use_id);
      if (texts.some((x) => x.startsWith("[Request interrupted by user"))) { now = "stopped"; open.clear(); }
      else if (results.length || (!l.isMeta && !l.isCompactSummary && texts.some((x) => !x.trimStart().startsWith("<")))) now = "cut";
    }
    if (now && t && response !== null) { end = now; at = Math.max(at, t); first ||= t; }
  }
  for (const [f, t] of edits.values()) touch(s, f, t);
  if (!sub) { s.end = [...open.values()].some((n) => ASKS.has(n)) && end === "cut" ? "question" : end; }
  if (!sub) s.first = first;
  s.last = Math.max(s.last, at);
}

// A fork copies the log and goes on there, so the first isn't left where it stopped.
for (const s of sessions.values()) if ([...(ids.get(s.lastId) || [])].some((o) => o !== s && o.last > s.last)) s.end = "done";

// ---- Codex: a thread's file, or several; a subagent's edits belong to the thread at the top.
const threads = new Map(), titles = new Map();
for await (const l of existsSync(path.join(CODEX, "session_index.jsonl")) ? lines(path.join(CODEX, "session_index.jsonl")) : []) titles.set(l.id, l.thread_name);
const logs = [...files(path.join(CODEX, "sessions")), ...files(path.join(CODEX, "archived_sessions"))];
for (const file of logs.sort()) {
  if (file.endsWith(".zst") && logs.includes(file.slice(0, -4))) continue;
  let t0 = null;
  for await (const l of lines(file)) {
    const p = l.payload || {}, t = Date.parse(l.timestamp || "") || 0;
    if (l.type === "session_meta" && !t0) { t0 = threads.get(p.id) ?? { id: p.id, helper: !!(p.parent_thread_id || p.source?.subagent), away: path.basename(path.dirname(file)) === "archived_sessions", first: 0, patches: new Map(), forked: p.forked_from_id, parent: p.parent_thread_id || p.source?.subagent?.thread_spawn?.parent_thread_id, cwd: p.cwd || "", branch: p.git?.branch || "", from: p.originator || "", end: "done", at: 0, touched: new Map(), asks: new Set() }; threads.set(p.id, t0); }
    if (!t0) continue;
    if (l.type === "turn_context" && p.cwd) t0.cwd = p.cwd;
    if (/call$/.test(p.type || "")) {
      const patches = patched(String(p.input ?? p.arguments ?? "")); if (patches.length) { t0.patches.set(p.call_id, [patches, t]); count("Codex patch"); }
      if (p.name === "request_user_input") t0.asks.add(p.call_id);
    }
    if (/call_output$/.test(p.type || "")) {
      t0.asks.delete(p.call_id);
      const made = t0.patches.get(p.call_id); t0.patches.delete(p.call_id);
      if (made) { if (/verification failed|patch rejected/.test(JSON.stringify(p.output ?? ""))) count("Codex patches that failed"); else for (const f of made[0]) touch(t0, f, made[1]); }
    }
    if (t0.end === "cut") t0.at = t || t0.at;
    if (l.type === "event_msg") {
      if (p.type === "task_started") { t0.end = "cut"; t0.at = t; t0.first ||= t; t0.asks.clear(); }
      else if (p.type === "task_complete") { t0.end = p.error?.codex_error_info === "usage_limit_exceeded" ? "limit" : p.error ? "error" : "done"; t0.at = t; }
      else if (p.type === "turn_aborted") { t0.end = "stopped"; t0.at = t; }
    }
  }
}
for (const t of threads.values()) { for (const [fs, at] of t.patches.values()) for (const f of fs) touch(t, f, at); if (t.away) t.end = "done"; }
const forks = [...threads.values()].filter((f) => f.forked && !f.parent);
for (const t of threads.values()) if (forks.some((f) => f.forked === t.id && f.at > t.at)) t.end = "done";
for (const t of threads.values()) {
  let top = t; for (let i = 0; top.parent && threads.has(top.parent) && i < 99; i++) top = threads.get(top.parent);
  const s = get("Codex", top.id);
  for (const [f, at] of t.touched) s.touched.set(f, Math.max(at, s.touched.get(f) || 0));
  if (t === top && !t.helper) Object.assign(s, { first: t.first, last: t.at, cwd: t.cwd, branch: t.branch, from: t.from, title: titles.get(t.id) || "", end: t.end === "cut" && t.asks.size ? "question" : t.end });
}

// ---- What git says about the files they edited.
const git = (root, args) => execFileSync("git", ["--no-optional-locks", "--literal-pathspecs", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "-c", "filter.lfs.process=", "-c", "filter.lfs.clean=", "-c", "filter.lfs.required=false", "-c", "protocol.allow=never", "-C", root, ...args], { encoding: "utf8", maxBuffer: 2 ** 28, stdio: ["ignore", "pipe", "ignore"] });
const rootOf = (() => { const known = new Map(); const up = (d) => { if (known.has(d)) return known.get(d); const r = existsSync(path.join(d, ".git")) ? d : path.dirname(d) === d ? null : up(path.dirname(d)); known.set(d, r); return r; }; return (f) => up(path.dirname(f)); })();
const owner = new Map(); // each file belongs to the session that edited it last
for (const s of sessions.values()) for (const [f, at] of s.touched) { const o = owner.get(f); if (!o || o.at < at || (o.at === at && o.s.last < s.last)) owner.set(f, { s, at }); }
const repos = new Map(), inTime = (s) => s.last >= SINCE && s.last <= NOW - QUIET;
for (const [f, o] of owner) { if (!inTime(o.s)) continue; const root = rootOf(f); if (root) (repos.get(root) ?? repos.set(root, []).get(root)).push({ rel: path.relative(root, f).split(path.sep).join("/"), ...o }); }
let failed = 0;
for (const [root, all] of repos) for (let i = 0; i < all.length; i += 100) {
  const some = all.slice(i, i + 100), names = some.map((f) => f.rel);
  try {
    const dirty = new Set(git(root, ["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all", "--", ...names]).split("\0").filter(Boolean).map((e) => e.slice(3)));
    const names2 = names.filter((n) => dirty.has(n)); if (!names2.length) continue;
    const committed = new Map(); let when = 0, log = "";
    try { log = git(root, ["log", "-z", "--format=@%ct", `--since=${Math.floor(Math.min(...some.filter((f) => dirty.has(f.rel)).map((f) => f.at)) / 1e3)}`, "--name-only", "--", ...names2]); }
    catch (e) { let head = true; try { git(root, ["rev-parse", "--verify", "-q", "HEAD"]); } catch { head = false; } if (head) throw e; }
    for (const l of log.split("\0").map((x) => x.replace(/^\n/, ""))) { if (/^@\d+$/.test(l)) when = +l.slice(1) * 1e3; else if (l && !committed.has(l)) committed.set(l, when); }
    for (const f of some) if (dirty.has(f.rel) && !(committed.get(f.rel) >= Math.floor(f.at / 1e3) * 1e3)) f.s.files = (f.s.files || 0) + 1;
  } catch { failed++; }
}

// ---- The list.
const recent = [...sessions.values()].filter(inTime), hidden = { "folder gone": 0, "a later session on its branch": 0 };
const place = (s) => (s.cwd ? rootOf(path.join(s.cwd, "x")) : null);
const wentOn = (s) => { if (DEFAULT.test(s.branch) || !place(s)) return false; const on = [...sessions.values()].filter((o) => o.last && o.branch === s.branch && place(o) === place(s)); return on.length < 4 && on.some((o) => o.first >= s.last && o.last > s.last); };
const stopOf = (s) => { const why = s.end === "error" ? "cut" : s.end; if (!["limit", "question", "cut"].includes(why)) return null; if (s.cwd && !existsSync(s.cwd)) { hidden["folder gone"]++; return null; } if (wentOn(s)) { hidden["a later session on its branch"]++; return null; } return why; };
for (const s of recent) s.stop = stopOf(s);
const list = recent.filter((s) => s.stop || s.files).sort((a, b) => b.last - a.last);
if (process.env.JSON) { console.log(JSON.stringify(list.map((s) => ({ agent: s.agent, id: s.id, title: s.title, stop: s.stop, files: s.files || 0 })))); process.exit(0); }
const by = (xs, f) => { const o = {}; for (const x of xs) { const k = f(x) || "?"; o[k] = (o[k] || 0) + 1; } return o; };
console.log("COUNTS (safe to report)");
console.log("sessions quiet for 12 hours, last", DAYS, "days:", by(recent, (s) => s.agent), "how they ended:", by(recent, (s) => s.agent + " " + s.end));
console.log("edits read:", seen, "| repositories asked:", repos.size, "failed:", failed, "| edits outside any repository:", [...owner.keys()].filter((f) => !rootOf(f)).length, "| folder gone:", recent.filter((s) => s.touched.size && s.cwd && !existsSync(s.cwd)).length, "|", odd);
console.log("LEFT UNFINISHED:", list.length, by(list, (s) => s.agent), by(list, (s) => (s.stop || "") + (s.stop && s.files ? " + " : "") + (s.files ? "uncommitted files" : "")));
console.log("stopped but left out:", hidden);
console.log("by week, newest first:", [0, 1, 2, 3].map((w) => list.filter((s) => Math.floor((NOW - s.last) / (7 * DAY)) === w).length).join(" / "), "| started from:", by(list, (s) => s.from));
let ahead = { repositories: 0, commits: 0 };
for (const root of repos.keys()) try { if (git(root, ["remote"]).trim()) { const n = git(root, ["log", "--branches", "--not", "--remotes", `--since=${Math.floor(SINCE / 1e3)}`, "--format=%H"]).split("\n").filter(Boolean).length; if (n) { ahead.repositories++; ahead.commits += n; } } } catch { /* unreadable */ }
console.log("not part of the list, commits on local branches that no remote has:", ahead);
const show = (s) => console.log(`  ${new Date(s.last).toISOString().slice(0, 10)}  ${s.agent}  ${path.basename(s.cwd) || "?"}  "${s.title || "untitled"}"  ${[s.stop, s.files && s.files + " uncommitted"].filter(Boolean).join(", ") || s.end}  ${s.agent === "Claude" ? "claude --resume" : "codex resume"} ${s.id}`);
console.log("\nTHE LIST, for this screen only (names stay here):"); list.slice(0, 10).forEach(show);
console.log("\nTEN NOT ON IT, picked at random, for this screen only:");
recent.filter((s) => !list.includes(s)).map((s) => [Math.random(), s]).sort((a, b) => a[0] - b[0]).slice(0, 10).forEach(([, s]) => show(s));
