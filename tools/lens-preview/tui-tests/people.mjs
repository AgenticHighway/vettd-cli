// Four invented people, written as Claude Code logs for the dashboard tests.
// Nobody's real use: every figure below was made up so that how well each
// one works is known before Lens says anything about them.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const HOUR = 3600e3, DAY = 24 * HOUR;
export const OPUS = "claude-opus-5-5", SONNET = "claude-sonnet-5-5";

/** Writes one thread's requests, `each(i)` giving a request's tool call and
 * whether it failed. 95% of its input is read from cache. */
function thread(file, session, at, count, model, each, context = 40000) {
  mkdirSync(join(file, ".."), { recursive: true });
  const lines = [];
  for (let i = 0; i < count; i++) {
    const id = `${file.length}-${session}-${file.split(/[\\/]/).pop()}-${i}`, stamp = (ms) => new Date(at + i * 60e3 + ms).toISOString();
    const { name, input, failed = false } = each(i);
    const base = { sessionId: session, cwd: "/home/tester/invented" };
    lines.push({ ...base, type: "assistant", timestamp: stamp(0), requestId: `rq-${id}`, message: { id: `msg_${id}`, model, content: [{ type: "tool_use", id: `call-${id}`, name, input }],
      usage: { input_tokens: context * .01, output_tokens: 400, cache_read_input_tokens: context * .95, cache_creation_input_tokens: context * .04, cache_creation: { ephemeral_5m_input_tokens: context * .04, ephemeral_1h_input_tokens: 0 } } } });
    lines.push({ ...base, type: "user", timestamp: stamp(5e3), message: { content: [{ type: "tool_result", tool_use_id: `call-${id}`, is_error: failed, content: failed ? "1 test failed" : "ok" }] } });
  }
  writeFileSync(file, lines.map((l) => JSON.stringify(l)).join("\n") + "\n");
}

/** A session: its main thread, then any subagents, each its own file. */
function session(root, id, at, main, model, each, subagents = [], context) {
  const project = join(root, "projects", "-home-tester-invented");
  thread(join(project, `${id}.jsonl`), id, at, main, model, each, context);
  subagents.forEach((count, i) => thread(join(project, id, "subagents", `agent-${i}.jsonl`), id, at + i * 1e3, count, SONNET, work(count)));
}

const run = (command, failed = false) => ({ name: "Bash", input: { command }, failed });
/** Edits, and a commit at the end. */
const work = (count) => (i) => (i === count - 1 ? run("git commit -m done") : { name: "Edit", input: { file_path: "src/app.ts" } });
/** The same big file read 42 times and 438 failed test runs in 700
 * requests, with nothing committed. */
const flail = (from) => (i) => {
  const n = from + i;
  if (n % 16 === 0 && n < 42 * 16) return { name: "Read", input: { file_path: "src/big.ts" } };
  return run("npm test", n % 16 <= 10 && n < 700);
};

export const PEOPLE = {
  /** 30 short sessions, each committed, on two models. */
  careful(root, now) {
    for (let i = 0; i < 30; i++) session(root, `s-${i}`, now - (i + 1) * 20 * HOUR, 6 + ((i * 7) % 30), i % 3 ? OPUS : SONNET, work(6 + ((i * 7) % 30)));
  },
  /** One 700-request session that gets nowhere. */
  wasteful(root, now) {
    session(root, "s-0", now - 2 * DAY, 700, OPUS, flail(0), [], 150000);
  },
  /** The same waste, cut into three sessions. */
  split(root, now) {
    [0, 234, 467].forEach((from, i) => session(root, `s-${i}`, now - (3 - i) * DAY, [234, 233, 233][i], OPUS, flail(from), [], 150000));
  },
  /** 24 committed sessions whose subagents do most of the requests. No main
   * thread passes 108. */
  heavy(root, now) {
    for (let i = 0; i < 24; i++) {
      const main = 40 + ((i * 17) % 69);
      session(root, `s-${i}`, now - (i + 1) * 24 * HOUR, main, OPUS, work(main), Array(i % 4 ? 3 : 9).fill(80));
    }
  },
};

const CODEX_USAGE = { input_tokens: 1000, cached_input_tokens: 0, output_tokens: 100, total_tokens: 1100 };

/** A person with sessions left open for days, an evening's work, and three
 * limit stops that were tried 6, 3 and 3 times: Claude's 5-hour limit,
 * Claude's weekly limit and Codex's. */
export function openSessions(claude, codex, now) {
  // Nine requests a day apart, the last an hour ago: seven fall in the week.
  const project = join(claude, "projects", "-home-tester-invented");
  mkdirSync(project, { recursive: true });
  const line = (id, at, more) => JSON.stringify({ type: "assistant", sessionId: id, cwd: "/home/tester/invented", timestamp: new Date(at).toISOString(), ...more });
  const request = (id, at, n) => line(id, at, { requestId: `rq-${id}-${n}`, message: { id: `msg_${id}-${n}`, model: OPUS, content: [{ type: "tool_use", id: `c-${id}-${n}`, name: "mcp__notes__find", input: {} }], usage: { input_tokens: 1000, output_tokens: 100, cache_read_input_tokens: 9000, cache_creation_input_tokens: 0 } } });
  const stop = (id, at, n, rateLimitType, resetsAt) => line(id, at, { isApiErrorMessage: true, requestId: `rq-${id}-${rateLimitType}-${n}`, quotaLimits: { rateLimitType, status: "rejected", resetsAt }, message: { model: "<synthetic>", content: [] } });
  const long = Array.from({ length: 9 }, (_, i) => request("open", now - HOUR - (8 - i) * DAY, i));
  const reset = Math.floor((now - 20 * HOUR) / 1000);
  for (let i = 0; i < 6; i++) long.push(stop("open", now - 23 * HOUR + i * 60e3, i, "five_hour", reset + (i % 2)));
  for (let i = 0; i < 3; i++) long.push(stop("open", now - 12 * HOUR + i * HOUR, i, "seven_day", reset + 3 * 86400));
  writeFileSync(join(project, "open.jsonl"), long.join("\n") + "\n");
  writeFileSync(join(project, "old.jsonl"), request("old", now - 20 * DAY, 0) + "\n");
  const event = (at, type, payload) => JSON.stringify({ type, timestamp: new Date(at).toISOString(), payload });
  const day = join(codex, "sessions", "2026", "01", "01");
  mkdirSync(day, { recursive: true });
  const usage = (at, n) => event(at, "token_usage_record", { response_id: `resp_${n}`, usage: CODEX_USAGE });
  const blocked = (at, n) => event(at, "event_msg", { type: "task_complete", turn_id: `turn-${n}`, error: { codex_error_info: "usage_limit_exceeded" } });
  writeFileSync(join(day, "rollout-a.jsonl"), [
    event(now - 9 * DAY, "session_meta", { id: "a", cwd: "/home/tester/invented" }),
    event(now - 9 * DAY, "turn_context", { model: "gpt-6.2-sol" }),
    usage(now - 9 * DAY, 1), usage(now - 2 * DAY, 2),
    ...[0, 1, 2].map((n) => blocked(now - 2 * DAY + (n + 1) * HOUR, n)),
    usage(now - DAY, 3),
  ].join("\n") + "\n");
}
