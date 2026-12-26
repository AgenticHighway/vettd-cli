// How soon `--live` shows a new request, and what it costs to run, on a large
// set of made-up logs. Nothing here is real use.
//
//   node scripts/measure-live.mjs target/release/vettd-lens-preview [folder]
//
// Writes 1.2 GB of logs into `folder` (a temporary one, removed again, if
// none is given), starts Lens on them, and then adds requests one at a time.
// Node 22.15 or later. Memory and processor time are read on Linux only.
import { spawn, execFileSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { zstdCompressSync } from "node:zlib";

const bin = resolve(process.argv[2] ?? "target/release/vettd-lens-preview");
const kept = process.argv[3], root = kept ? resolve(kept) : mkdtempSync(join(tmpdir(), "lens-live-"));
const CLAUDE = { sessions: 1000, requests: 120000 }, CODEX = { threads: 500, packed: 490, requests: 50000 };
const RUNS = 12, DAY = 864e5, start = Date.now();
const iso = (ms) => new Date(ms).toISOString();
let seed = 7;
const random = () => ((seed = (seed * 48271) % 2147483647) / 2147483647);
const filler = Array.from({ length: 4000 }, () => Math.floor(random() * 1e9).toString(36)).join(" ");
const text = (n) => { const at = Math.floor(random() * (filler.length - n)); return filler.slice(at, at + n); };

const claudeLine = (session, n, ms, sub = false) => JSON.stringify({
  type: "assistant", sessionId: session, cwd: `/home/tester/work/project-${session.length + (n % 1)}`, timestamp: iso(ms), requestId: `req_${session}_${n}`, isSidechain: sub,
  message: { id: `msg_${session}_${n}`, model: n % 9 ? "claude-opus-5-5" : "claude-haiku-4-5", content: [{ type: "tool_use", id: `t_${session}_${n}`, name: "Bash", input: { command: text(200) } }],
    usage: { input_tokens: 12, cache_creation_input_tokens: 900, cache_read_input_tokens: 60000 + n * 40, output_tokens: 300, cache_creation: { ephemeral_5m_input_tokens: 900, ephemeral_1h_input_tokens: 0 }, service_tier: "standard", speed: "standard" } },
}) + "\n";
const resultLine = (session, n, ms) => JSON.stringify({ type: "user", sessionId: session, timestamp: iso(ms), message: { content: [{ type: "tool_result", tool_use_id: `t_${session}_${n}`, content: text(9000) }] } }) + "\n";
const codexLines = (thread, n, ms) => [
  { type: "response_item", timestamp: iso(ms), payload: { type: "function_call_output", call_id: `c${n}`, output: text(6000) } },
  { type: "token_usage_record", timestamp: iso(ms), payload: { response_id: `resp_${thread}_${n}`, usage: { input_tokens: 50000 + n, cached_input_tokens: 48000, output_tokens: 200, total_tokens: 50200 + n } } },
].map((l) => JSON.stringify(l) + "\n").join("");

const busy = { claude: join(root, "claude/projects/p0/s-0.jsonl"), codex: join(root, "codex/sessions/2026/12/01/rollout-0.jsonl") };
function write() {
  const put = (file, body, ms) => { mkdirSync(join(file, ".."), { recursive: true }); writeFileSync(file, body); utimesSync(file, ms / 1000, ms / 1000); };
  for (let i = 0; i < CLAUDE.sessions; i++) {
    // Most sessions are short and a few are very long, as real ones are.
    const n = i < 8 ? 4000 : Math.round((CLAUDE.requests - 32000) / (CLAUDE.sessions - 8)), end = start - 60e3 - (i / CLAUDE.sessions) * 120 * DAY;
    const session = `s-${i}`, own = Math.ceil(n * .7), lines = [[], []];
    for (let k = 0; k < n; k++) { const ms = end - (n - k) * 20e3, sub = k >= own ? 1 : 0; lines[sub].push(claudeLine(session, k, ms, !!sub), resultLine(session, k, ms)); }
    put(join(root, `claude/projects/p${i % 40}/${session}.jsonl`), lines[0].join(""), end);
    put(join(root, `claude/projects/p${i % 40}/${session}/subagents/agent-${i}.jsonl`), lines[1].join(""), end);
  }
  for (let i = 0; i < CODEX.threads; i++) {
    const n = Math.round(CODEX.requests / CODEX.threads), end = start - 120e3 - (i / CODEX.threads) * 400 * DAY, thread = `thread-${i}`;
    let body = JSON.stringify({ type: "session_meta", timestamp: iso(end - n * 20e3), payload: { id: thread, cwd: `/home/tester/work/tool-${i % 20}`, cli_version: "0.160.0" } }) + "\n" + JSON.stringify({ type: "turn_context", payload: { model: "gpt-6.2-sol" } }) + "\n";
    for (let k = 0; k < n; k++) body += codexLines(thread, k, end - (n - k) * 20e3);
    const packed = i >= CODEX.threads - CODEX.packed;
    put(join(root, `codex/sessions/2026/12/${String(1 + (i % 28)).padStart(2, "0")}/rollout-${i}.jsonl${packed ? ".zst" : ""}`), packed ? zstdCompressSync(body) : body, end);
  }
}
if (!existsSync(busy.claude)) write();

const env = { ...process.env, HOME: root, USERPROFILE: root, CLAUDE_CONFIG_DIR: join(root, "claude"), CODEX_HOME: join(root, "codex"), VETTD_LENS_PORT: "0", BROWSER: process.platform === "win32" ? "where" : "true" };
const began = performance.now(), took = () => Math.round(performance.now() - began);
const lens = spawn(bin, ["--live"], { env, stdio: ["ignore", "pipe", "inherit"] });
const address = await new Promise((done) => { let said = ""; lens.stdout.on("data", (d) => { said += d; const at = said.match(/(http:\/\/\S+)#key=(\w+)/); if (at) done(at); }); });
const [, url, key] = address;
let seen = 0, step = 0, requests = new Map();
/** One question to Lens, as the page asks it. */
async function ask() {
  const news = await (await fetch(`${url}figures?seen=${seen}&step=${step}`, { headers: { "X-Lens-Key": key } })).json();
  step = news.step;
  if (news.export) {
    seen = news.version;
    requests = new Map(news.export.history.map(([k, , s]) => [k, s ? s.requests.length : requests.get(k)]));
  }
  return news;
}
const total = () => [...requests.values()].reduce((a, b) => a + b, 0);
const used = () => {
  if (process.platform !== "linux") return null;
  const stat = readFileSync(`/proc/${lens.pid}/stat`, "utf8").split(") ")[1].split(" "), rss = Number(readFileSync(`/proc/${lens.pid}/status`, "utf8").match(/VmRSS:\s+(\d+)/)[1]) / 1024;
  return { ms: (Number(stat[11]) + Number(stat[12])) * 10, mb: Math.round(rss) };
};
const say = (what, n) => console.log(what.padEnd(46), n);
try {
  let news = await ask();
  while (!news.version) news = await ask();
  say("first figures on the page after", `${took()} ms, ${total()} requests`);
  while (news.filling) news = await ask();
  say("every log read after", `${took()} ms, ${total()} requests in ${requests.size} sessions`);
  say("size of the logs", `${execFileSync("du", ["-sm", root], { encoding: "utf8" }).split("\t")[0]} MB on disk, ${cpus().length} processors`);

  // Settle, then watch it do nothing with the page open.
  for (const end = performance.now() + 3000; performance.now() < end;) await Promise.race([ask(), new Promise((r) => setTimeout(r, 3000))]);
  const measure = async (ms) => { const before = used(), at = performance.now(), page = ask(); await new Promise((r) => setTimeout(r, ms)); const after = used(); await page; return before && `${((after.ms - before.ms) / (performance.now() - at) * 100).toFixed(1)}% of one processor, ${after.mb} MB`; };
  say("open and idle", await measure(10000));

  for (const agent of ["claude", "codex"]) {
    const waits = [];
    for (let i = 0; i < RUNS; i++) {
      await new Promise((r) => setTimeout(r, 300 + random() * 1200));
      const want = total() + 1, n = 100000 + (Math.floor(start / 1000) % 1e6) * RUNS + i, at = performance.now();
      appendFileSync(busy[agent], agent === "claude" ? claudeLine("s-0", n, Date.now()) : codexLines("thread-0", n, Date.now()));
      while (total() < want) await ask();
      waits.push(performance.now() - at);
    }
    waits.sort((a, b) => a - b);
    say(`a new ${agent} request shows after`, `${Math.round(waits[RUNS >> 1])} ms in the middle, ${Math.round(waits.at(-1))} ms at most, of ${RUNS}`);
  }
  // The same logs, asked the other way.
  const other = JSON.parse(execFileSync(bin, ["--json", "--history"], { env, maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "ignore"] }));
  const same = other.history.reduce((n, s) => n + s.requests.length, 0);
  say("--json --history counts", `${same} requests, ${same === total() ? "the same" : "NOT THE SAME"}`);
  if (same !== total()) process.exitCode = 1;
  say("memory at the end", used() && `${used().mb} MB`);
} finally {
  lens.kill();
  if (!kept) rmSync(root, { recursive: true, force: true });
}
