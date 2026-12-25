// scripts/count-codex-logs.mjs is the second count that a release is checked
// against on real logs, so it has to agree with a right Lens on every shape
// of log seen there, and to catch a wrong one. Every log is made up.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { BIN } from "../lens.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "scripts", "count-codex-logs.mjs");
const scratch = mkdtempSync(join(tmpdir(), "lens-count-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

const usage = (n) => ({ input_tokens: n, cached_input_tokens: n / 4, cache_write_input_tokens: 0, output_tokens: 10, reasoning_output_tokens: 0, total_tokens: n + 10 });
const sum = (list) => ({ ...usage(0), input_tokens: list.reduce((a, b) => a + b, 0), cached_input_tokens: list.reduce((a, b) => a + b / 4, 0), output_tokens: 10 * list.length, total_tokens: list.reduce((a, b) => a + b + 10, 0) });
const day = "2026-01-01T";
const line = (at, type, payload) => ({ timestamp: `${day}${at}Z`, type, payload });
const event = (at, total, own) => line(at, "event_msg", { type: "token_count", info: { total_token_usage: sum(total), last_token_usage: usage(own) }, rate_limits: null });
const record = (at, id, total, own) => line(at, "token_usage_record", { response_id: id, usage: usage(own), thread_token_usage: sum(total) });
const context = (at, model) => line(at, "turn_context", { model });
const subagent = (parent, more) => ({ parent_thread_id: parent, source: { subagent: { other: "guardian" } }, ...more });
const uuid = (n) => [8, 4, 4, 4, 12].map((k) => String(n).repeat(k)).join("-");

/** A Codex home with one log per entry of `threads`. */
function home(name, threads) {
  const dir = join(scratch, name), logs = join(dir, "sessions", "2026", "01", "01");
  mkdirSync(logs, { recursive: true });
  threads.forEach((lines, i) => writeFileSync(join(logs, `rollout-2026-01-01T00-0${i}-00-${uuid(i + 1)}.jsonl`), lines.map((l) => JSON.stringify(l) + "\n").join("")));
  return dir;
}
function count(codex, bin = BIN) {
  const env = { ...process.env, HOME: scratch, USERPROFILE: scratch, CLAUDE_CONFIG_DIR: join(scratch, "none"), CODEX_HOME: codex, TZ: "UTC" };
  const run = spawnSync(process.execPath, [script, bin], { env, encoding: "utf8" });
  return { status: run.status, text: run.stdout + run.stderr };
}

const at = "00:02:00.500";
/** A main thread, a reviewer beside it, and a second reviewer whose log opens
 * with the first one's request. */
const reviewers = [
  [
    line("00:00:00.000", "session_meta", { id: uuid(1), timestamp: `${day}00:00:00.000Z`, cwd: "/stand-in", source: "cli" }),
    context("00:00:01.000", "gpt-5.5"), record("00:00:05.000", "resp-parent-1", [1000], 1000), event("00:00:05.000", [1000], 1000),
  ],
  [
    line("00:01:00.000", "session_meta", { id: uuid(2), timestamp: `${day}00:01:00.000Z`, cwd: "/stand-in", ...subagent(uuid(1)) }),
    context("00:01:01.000", "codex-auto-review"), record("00:01:05.000", "resp-sibling-1", [2000], 2000), event("00:01:05.000", [2000], 2000),
  ],
  [
    line(at, "session_meta", { id: uuid(3), timestamp: `${day}00:02:00.000Z`, cwd: "/stand-in", ...subagent(uuid(1), { subagent_history_start_ordinal: 5 }) }),
    line(at, "compacted", { message: "", replacement_history: [] }), line(at, "world_state", { state: {} }),
    context(at, "codex-auto-review"), event(at, [2000], 2000), line(at, "event_msg", { type: "task_started" }),
    // Its own, a moment later and as large as the copy.
    event("00:02:00.900", [2000, 2000], 2000),
  ],
];
/** A subagent's log as Codex rewrites it: every line has the header line's
 * time, and the time inside the header is seconds older. */
const rewritten = [
  line("00:04:02.715", "session_meta", { id: uuid(4), timestamp: `${day}00:04:00.000Z`, cwd: "/stand-in", ...subagent(uuid(9), { subagent_history_start_ordinal: 13 }) }),
  context("00:04:02.715", "gpt-5.5"),
  ...Array.from({ length: 11 }, (_, i) => event("00:04:02.715", Array.from({ length: i + 1 }, (_, k) => 400 + k * 4), 400 + i * 4)),
];
/** The same with work of its own right behind it, after the line it names. */
const resumed = [...rewritten, event("00:04:03.100", Array.from({ length: 12 }, (_, k) => 400 + k * 4), 444)];
/** An older thread whose running total starts again from zero. */
const restarted = [
  line("00:05:00.000", "session_meta", { id: uuid(5), timestamp: `${day}00:05:00.000Z`, cwd: "/stand-in", source: "cli" }),
  context("00:05:01.000", "gpt-5.5"),
  event("00:05:05.000", [800], 800), event("00:05:15.000", [800, 1200], 1200),
  event("09:05:05.000", [600], 600), event("09:05:15.000", [600, 400], 400),
];

test("the second count agrees with Lens on copies, rewritten logs and restarted totals", () => {
  const { status, text } = count(home("right", [...reviewers, rewritten, restarted]));
  assert.equal(status, 0, text);
  assert.match(text, /^same   requests: raw 7$/m);
  assert.match(text, /^same   requests left out as copies with no original: raw 11$/m);
  assert.match(text, /own running total agrees: 2 of 2, 0 tokens apart; 1 restarts from zero/);
  assert.match(text, /copied from another subagent beside it: 1$/m);
});

test("work right behind a copy counts, and the script says so", () => {
  const { status, text } = count(home("resumed", [...reviewers, resumed]));
  assert.equal(status, 0, text);
  assert.match(text, /^same   requests: raw 4$/m);
  assert.match(text, /^same   requests left out as copies with no original: raw 11$/m);
  assert.match(text, /count, as the subagent's own: 1$/m);
});

// A total that falls without starting again, or one that misses a request,
// is a fault in the log or in the count, not a restart.
test("a running total that only drops is still reported", () => {
  const dropped = restarted.map((l, i) => (i === 4 ? event("09:05:05.000", [900], 600) : l));
  const { text } = count(home("dropped", [dropped]));
  assert.match(text, /own running total agrees: 0 of 1/);
});

test("the second count catches a Lens that is wrong", { skip: process.platform === "win32" && "needs a shell script as the program" }, () => {
  const codex = home("wrong", [...reviewers, rewritten, restarted]);
  const wrong = (name, edit) => {
    const bin = join(scratch, name);
    writeFileSync(bin, `#!/bin/sh\n"${BIN}" "$@" | "${process.execPath}" -e '
      const e = JSON.parse(require("fs").readFileSync(0)); ${edit} console.log(JSON.stringify(e));'\n`);
    chmodSync(bin, 0o755);
    return count(codex, bin);
  };
  assert.equal(wrong("same", "").status, 0);
  const twice = wrong("twice", `const s = e.history[0]; s.requests.push(s.requests[0]); s.days[0].requests++;`);
  assert.equal(twice.status, 1);
  assert.match(twice.text, /^DIFFER requests: raw 7, Lens 8$/m);
  const silent = wrong("silent", "e.history_left_out_requests = {};");
  assert.equal(silent.status, 1);
  assert.match(silent.text, /^DIFFER requests left out as copies with no original: raw 11, Lens 0$/m);
});
