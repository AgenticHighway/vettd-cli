// Made-up sessions over real, throwaway git repositories, for the "Left
// unfinished" tests. Nobody's real work: each session's name says what was
// done with it, and `UNFINISHED` says which ones Lens should list and why.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { zstdCompressSync } from "node:zlib";

const HOUR = 3600e3, DAY = 24 * HOUR;

/** What Lens should list: how each stopped (null when its turn was over) and
 * how many files it edited are still uncommitted. */
export const UNFINISHED = {
  "c-edits": [null, 3], "c-limit": ["limit", 0], "c-question": ["question", 0], "c-plan": ["question", 0],
  "c-cut-in-call": ["cut", 0], "c-cut-after-result": ["cut", 1], "c-subagent": [null, 1], "c-new-file": [null, 1],
  "c-worktree": [null, 1], "c-odd-names": [null, 2], "c-staged": [null, 1], "c-second": [null, 1], "c-deleted": [null, 1],
  "c-fork": [null, 1], "c-real-owner": [null, 1], "c-died-thinking": ["cut", 0], "c-died-before-its-call": ["cut", 0], "c-no-answer": ["cut", 0],
  "c-busy-branch": ["question", 0], "c-beside-another": ["question", 0], "x-error": ["cut", 0], "x-real-owner": [null, 1], "x-workdir": [null, 1],
  "x-edits": [null, 2], "x-packed": [null, 1], "x-limit": ["limit", 0], "x-cut": ["cut", 0], "x-question": ["question", 0], "x-subagent": [null, 1], "x-code": [null, 1],
};

export function leftovers(home, now) {
  const claude = join(home, ".claude"), codex = join(home, ".codex"), work = join(home, "work");
  const git = (dir, args, at = now) => execFileSync("git", ["-C", dir, ...args], { stdio: ["ignore", "pipe", "ignore"], env: { ...process.env, GIT_CONFIG_GLOBAL: join(home, "none"), GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@invalid", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@invalid", GIT_AUTHOR_DATE: `@${Math.floor(at / 1e3)} +0000`, GIT_COMMITTER_DATE: `@${Math.floor(at / 1e3)} +0000` } });
  const put = (dir, name, text = "changed\n") => { const file = join(dir, name); mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, text); return file; };
  const commit = (dir, names, at) => { git(dir, ["add", "--", ...names], at); git(dir, ["commit", "-qm", "made up", "--", ...names], at); };
  const repo = (name) => { const dir = join(work, name); mkdirSync(dir, { recursive: true }); git(dir, ["init", "-qb", "main"]); for (let i = 0; i < 9; i++) put(dir, `f${i}.txt`, "first\n"); put(dir, ".gitignore", "out/\n.claude/\n"); commit(dir, ["."], now - 40 * DAY); return dir; };
  const [shop, site, api] = ["shop", "site", "api"].map(repo);

  // ---- Claude Code's lines.
  let n = 0;
  function session(id, cwd, ago, steps, { branch = "main", sub } = {}) {
    let at = now - ago - steps.length * 60e3;
    const out = [], base = () => ({ sessionId: id, cwd, gitBranch: branch, isSidechain: !!sub, timestamp: new Date((at += 60e3)).toISOString() });
    const says = (content, stop) => out.push({ ...base(), type: "assistant", requestId: `rq-${++n}`, message: { id: `msg_${n}`, model: "claude-opus-5-5", stop_reason: stop, content, usage: { input_tokens: 1000, output_tokens: 200, cache_read_input_tokens: 40000, cache_creation_input_tokens: 0 } } });
    const hears = (content) => out.push({ ...base(), type: "user", message: { role: "user", content } });
    const call = (name, input) => says([{ type: "tool_use", id: `call-${n}-${id}`, name, input }], "tool_use");
    const answer = () => hears([{ type: "tool_result", tool_use_id: out.at(-1).message.content[0].id, content: "ok" }]);
    hears("Made-up ask"); if (!sub) out.push({ type: "ai-title", aiTitle: `Title of ${id}`, sessionId: id });
    for (const [what, arg] of steps) {
      if (what === "edit" || what === "write") { call(what === "edit" ? "Edit" : "Write", { file_path: arg }); answer(); }
      else if (what === "refused") { call("Write", { file_path: arg }); hears([{ type: "tool_result", tool_use_id: out.at(-1).message.content[0].id, is_error: true, content: "File has not been read yet" }]); }
      else if (what === "think") says([{ type: "thinking", thinking: "made up" }], null);
      else if (what === "about to call") says([{ type: "text", text: "Let me look." }], "tool_use");
      else if (what === "prompt") hears("Another made-up ask");
      else if (what === "note") out.push({ ...base(), type: "user", isMeta: true, message: { role: "user", content: "made-up note" } });
      else if (what === "login") out.push({ ...base(), type: "assistant", isApiErrorMessage: true, message: { model: "<synthetic>", content: [{ type: "text", text: "Not logged in" }] } });
      else if (what === "ask") call("AskUserQuestion", { questions: [] });
      else if (what === "plan") call("ExitPlanMode", { plan: "made up" });
      else if (what === "run") call("Bash", { command: "npm test" });
      else if (what === "answer") answer();
      else if (what === "copy") { out.length = 0; for (const l of readFileSync(join(claude, "projects", "-home-tester-work", `${arg}.jsonl`), "utf8").trim().split("\n")) out.push({ ...JSON.parse(l), sessionId: id }); }
      else if (what === "limit") out.push({ ...base(), type: "assistant", isApiErrorMessage: true, quotaLimits: { rateLimitType: "seven_day", status: "rejected", resetsAt: Math.floor((now - ago + DAY) / 1e3) }, message: { model: "<synthetic>", content: [{ type: "text", text: "limit" }] } });
      else if (what === "stop") hears([{ type: "text", text: "[Request interrupted by user]" }]);
      else if (what === "exit") hears("<command-name>/exit</command-name>");
      else says([{ type: "text", text: arg || "All done." }], "end_turn");
    }
    const project = join(claude, "projects", "-home-tester-work");
    const file = sub ? join(project, id, "subagents", "agent-1.jsonl") : join(project, `${id}.jsonl`);
    mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, out.map((l) => JSON.stringify(l)).join("\n") + "\n");
  }

  // ---- Codex's lines.
  const index = [];
  function thread(id, cwd, ago, steps, { parent, from, packed, archived, helper } = {}) {
    let at = now - ago - steps.length * 60e3;
    const out = [], line = (type, payload) => out.push({ timestamp: new Date((at += 60e3)).toISOString(), type, payload });
    line("session_meta", { id, cwd, cli_version: "0.175.0", originator: "codex_cli_rs", git: { branch: "main" }, ...(from && { forked_from_id: from }), ...(helper && { source: { subagent: { other: "guardian" } } }), ...(parent && { parent_thread_id: parent, source: { subagent: { thread_spawn: { parent_thread_id: parent } } } }) });
    line("turn_context", { model: "gpt-6.2-sol", cwd });
    line("event_msg", { type: "task_started", turn_id: `turn-${id}` });
    line("token_usage_record", { response_id: `resp-${id}`, usage: { input_tokens: 1000, cached_input_tokens: 0, output_tokens: 100, total_tokens: 1100 } });
    for (const [what, arg] of steps) {
      if (what === "patch") { line("response_item", { type: "custom_tool_call", name: "apply_patch", call_id: `call-${id}`, input: `*** Begin Patch\n${arg.map((f) => `*** Update File: ${f}\n@@\n-first\n+changed\n`).join("")}*** End Patch` }); line("response_item", { type: "custom_tool_call_output", call_id: `call-${id}`, output: "ok" }); }
      else if (what === "refused") { line("response_item", { type: "custom_tool_call", name: "apply_patch", call_id: `no-${id}`, input: `*** Begin Patch\n*** Update File: ${arg}\n*** End Patch` }); line("response_item", { type: "custom_tool_call_output", call_id: `no-${id}`, output: "apply_patch verification failed: made up" }); }
      else if (what === "in") line("response_item", { type: "function_call", name: "exec_command", call_id: `in-${id}`, arguments: JSON.stringify({ workdir: arg[0], cmd: `apply_patch <<'E'\n*** Begin Patch\n*** Update File: ${arg[1]}\n*** End Patch\nE` }) });
      else if (what === "error") line("event_msg", { type: "task_complete", turn_id: `turn-${id}`, error: { codex_error_info: "server_overloaded" } });
      else if (what === "code") line("response_item", { type: "custom_tool_call", name: "exec", call_id: `call-${id}`, input: `await tools.apply_patch("*** Begin Patch\\n*** Update File: ${arg}\\n@@\\n-first\\n+changed\\n*** End Patch")` });
      else if (what === "ask") line("response_item", { type: "function_call", name: "request_user_input", call_id: `ask-${id}`, arguments: "{}" });
      else if (what === "limit") line("event_msg", { type: "task_complete", turn_id: `turn-${id}`, error: { codex_error_info: "usage_limit_exceeded" } });
      else if (what === "stop") line("event_msg", { type: "turn_aborted", turn_id: `turn-${id}`, reason: "interrupted" });
      else line("event_msg", { type: "task_complete", turn_id: `turn-${id}` });
    }
    if (!parent) index.push({ id, thread_name: `Title of ${id}`, updated_at: new Date(at).toISOString() });
    const dir = archived ? join(codex, "archived_sessions") : join(codex, "sessions", "2026", "01", "01"), text = out.map((l) => JSON.stringify(l)).join("\n") + "\n";
    mkdirSync(dir, { recursive: true }); writeFileSync(join(dir, `rollout-${id}.jsonl${packed ? ".zst" : ""}`), packed ? zstdCompressSync(Buffer.from(text)) : text);
  }
  const done = ["say"];

  // ---- Left unfinished.
  session("c-edits", shop, 2 * DAY, [["edit", put(shop, "f0.txt")], ["edit", put(shop, "f1.txt")], ["edit", put(shop, "deep/er/f.txt")], done]);
  session("c-limit", shop, 3 * DAY, [["run"], ["answer"], ["limit"]]);
  session("c-question", shop, 4 * DAY, [["run"], ["answer"], ["ask"]]);
  session("c-plan", shop, 5 * DAY, [["plan"]]);
  session("c-cut-in-call", shop, 6 * DAY, [["run"]]);
  session("c-cut-after-result", site, 9 * DAY, [["edit", put(site, "f0.txt")]]);
  session("c-subagent", site, 10 * DAY, [["run"], ["answer"], done]);
  session("c-subagent", site, 10 * DAY, [["edit", put(site, "f1.txt")], done], { sub: true });
  session("c-new-file", site, 11 * DAY, [["write", put(site, "notes/plan.md")], done]);
  const tree = join(shop, ".claude", "worktrees", "try"); git(shop, ["worktree", "add", "-qb", "try", tree]);
  session("c-worktree", tree, 12 * DAY, [["edit", put(tree, "f0.txt")], done], { branch: "try" });
  session("c-odd-names", api, 13 * DAY, [["write", put(api, "a [b] c.txt")], ["write", put(api, "caf\u00e9/\u65e5\u672c.txt")], done]);
  session("c-staged", api, 14 * DAY, [["edit", put(api, "f0.txt")], done]); git(api, ["add", "f0.txt"]);
  session("c-second", api, 15 * DAY, [["edit", put(api, "f1.txt")], done]);
  session("c-deleted", api, 16 * DAY, [["edit", join(api, "f2.txt")], done]); rmSync(join(api, "f2.txt"));
  thread("x-edits", api, 2 * DAY, [["patch", ["f3.txt", "src/new.txt"]], done]); put(api, "f3.txt"); put(api, "src/new.txt");
  thread("x-packed", api, 17 * DAY, [["patch", [put(api, "f4.txt")]], done], { packed: true });
  thread("x-limit", api, 18 * DAY, [["limit"]]);
  thread("x-cut", api, 19 * DAY, []);
  thread("x-question", api, 20 * DAY, [["ask"]]);
  thread("x-subagent", site, 21 * DAY, [done]);
  thread("x-helper", site, 21 * DAY, [["patch", [put(site, "f2.txt")]], done], { parent: "x-subagent" });

  thread("x-code", site, 22 * DAY, [["code", put(site, "f6.txt")], done]);
  session("c-forked", site, 8 * DAY, [["edit", put(site, "f7.txt")], ["limit"]]);
  session("c-fork", site, 7 * DAY, [["copy", "c-forked"], done]);

  session("c-real-owner", shop, 9 * DAY, [["edit", put(shop, "f6.txt")], done]);
  session("c-refused-later", shop, 8 * DAY, [["refused", join(shop, "f6.txt")], done]);
  session("c-died-thinking", shop, 4 * DAY, [done, ["think"]]);
  session("c-died-before-its-call", shop, 4 * DAY, [["about to call"]]);
  session("c-no-answer", shop, 4 * DAY, [done, ["prompt"]]);
  session("c-busy-branch", shop, 9 * DAY, [["ask"]], { branch: "next" });
  for (const i of [6, 7, 8]) session(`c-next-${i}`, shop, i * DAY, [done], { branch: "next" });
  session("c-beside-another", shop, 6 * DAY, [["ask"]], { branch: "add-tax" });
  session("c-another", shop, 5.99 * DAY, Array(60).fill(done), { branch: "add-tax" });
  thread("x-error", api, 5 * DAY, [["error"]]);
  thread("x-real-owner", api, 9 * DAY, [["patch", [put(api, "f6.txt")]], done]);
  thread("x-refused-later", api, 8 * DAY, [["refused", "f6.txt"], done]);
  thread("x-workdir", site, 9 * DAY, [["in", [api, "f7.txt"]], done]); put(api, "f7.txt");

  // ---- Finished, dropped on purpose, or not Lens's to say.
  session("c-committed", shop, 3 * DAY, [["edit", put(shop, "f2.txt")], done]); commit(shop, ["f2.txt"], now - 3 * DAY + HOUR);
  session("c-edited-again-by-hand", shop, 8 * DAY, [["edit", put(shop, "f3.txt")], done]); commit(shop, ["f3.txt"], now - 7 * DAY); put(shop, "f3.txt", "by hand\n");
  session("c-resumed", shop, 5 * DAY, [["limit"], ["say"]]);
  session("c-answered", shop, 5 * DAY, [["ask"], ["answer"], done]);
  session("c-stopped-by-hand", shop, 5 * DAY, [["run"], ["stop"]]);
  session("c-first", api, 18 * DAY, [["edit", join(api, "f1.txt")], done]);
  session("c-went-on-elsewhere", shop, 7 * DAY, [["run"]], { branch: "fix-tax" });
  session("c-went-on", shop, 6 * DAY, [done], { branch: "fix-tax" });
  session("c-still-going", shop, HOUR, [["edit", put(shop, "f4.txt")]]);
  session("c-long-ago", shop, 35 * DAY, [["edit", put(shop, "f5.txt")]]);
  session("c-outside", home, 5 * DAY, [["write", put(join(home, "loose"), "a.txt")], done]);
  session("c-folder-gone", join(work, "gone"), 5 * DAY, [["write", join(work, "gone", "a.txt")], done]);
  session("c-ignored", shop, 5 * DAY, [["write", put(shop, "out/log.txt")], done]);
  session("c-exit", shop, 5 * DAY, [done, ["exit"]]);
  session("c-offer", shop, 5 * DAY, [["say", "Done. Want me to add tests too?"]]);
  session("c-helper-cut", shop, 5 * DAY, [done]); session("c-helper-cut", shop, 5 * DAY, [["run"]], { sub: true });
  session("c-crashed-then-finished", shop, 5 * DAY, [["run"], done]);
  session("c-read-about-stops", shop, 5 * DAY, [["run"], ["answer"], done]);
  session("c-refused", shop, 5 * DAY, [["refused", put(shop, "f8.txt")], done]);
  const gone = join(shop, ".claude", "worktrees", "gone"); git(shop, ["worktree", "add", "-qb", "gone", gone]);
  session("c-tree-removed", gone, 5 * DAY, [["run"]], { branch: "gone" }); git(shop, ["worktree", "remove", gone]);
  session("c-login-only", shop, 5 * DAY, [["login"]]);
  session("c-notes", shop, 5 * DAY, [done, ["note"]]);
  session("c-idle-fork", site, 7.5 * DAY, [["copy", "c-forked"]]);
  session("c-became-a-folder", site, 5 * DAY, [["write", join(site, "was")], done]);
  for (let i = 0; i < 3000; i++) put(join(site, "was"), `a-rather-long-name-for-a-file-${"x".repeat(60)}-${i}.txt`);
  thread("x-archived", api, 5 * DAY, [], { archived: true });
  thread("x-guardian", api, 5 * DAY, [], { helper: true });
  thread("x-forked", api, 4 * DAY, [["limit"]]);
  thread("x-fork", api, 3 * DAY, [done], { from: "x-forked" });
  thread("x-done", api, 3 * DAY, [done]);
  thread("x-stopped-by-hand", api, 3 * DAY, [["stop"]]);
  thread("x-committed", site, 3 * DAY, [["patch", [put(site, "f5.txt")]], done]); commit(site, ["f5.txt"], now - 2 * DAY);
  writeFileSync(join(codex, "session_index.jsonl"), index.map((l) => JSON.stringify(l)).join("\n") + "\n");
  return { claude, codex, repos: [shop, site, api, tree] };
}
