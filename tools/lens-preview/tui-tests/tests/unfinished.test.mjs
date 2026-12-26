// "Left unfinished" on the page `--open` saves. The sessions are made up; the
// repositories they edit are real, throwaway ones, since only git can say
// whether an edit was committed.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { leftovers, UNFINISHED } from "../leftovers.mjs";
import { BIN } from "../lens.mjs";
import { open } from "../page.mjs";

const homes = [];
after(() => homes.forEach((home) => rmSync(home, { recursive: true, force: true })));
const scratch = () => { const home = mkdtempSync(join(tmpdir(), "lens-left-")); homes.push(home); return home; };

function lens(home, args, more = {}) {
  const env = { ...process.env, HOME: home, USERPROFILE: home, CLAUDE_CONFIG_DIR: join(home, ".claude"), CODEX_HOME: join(home, ".codex"), BROWSER: "/bin/true", TZ: "UTC", ...more };
  return execFileSync(BIN, args, { env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1 << 28 });
}
function page(home, more) {
  lens(home, ["--open"], more);
  return readFileSync(join(home, ".vettd", "lens", "dashboard.html"), "utf8");
}
const left = (html) => JSON.parse(html.match(/<script id="lens-left"[^>]*>(.*?)<\/script>/s)[1]);
/** Every file under `dir`, git's own included, with what it holds. */
const all = (dir) => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name)).sort().map((f) => f + "\0" + readFileSync(f, "base64"));

const home = scratch(), now = Date.now();
leftovers(home, now);
const before = all(home), html = page(home);

test("lists what was left unfinished, and nothing that was finished", () => {
  const got = Object.fromEntries(left(html).sessions.map((s) => [s.id, [s.left, s.files]]));
  assert.deepEqual(got, UNFINISHED);
});

test("scripts/check-unfinished.mjs lists the same sessions, and names none in its counts", () => {
  const script = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "scripts", "check-unfinished.mjs");
  const run = (more) => execFileSync(process.execPath, [script], { env: { ...process.env, HOME: home, USERPROFILE: home, CLAUDE_CONFIG_DIR: join(home, ".claude"), CODEX_HOME: join(home, ".codex"), ...more }, encoding: "utf8" });
  const got = JSON.parse(run({ JSON: "1" })).map((s) => [s.id, [s.stop, s.files]]);
  assert.deepEqual(Object.fromEntries(got), UNFINISHED);
  const [counts, names] = run({}).split("THE LIST");
  assert.match(counts, /LEFT UNFINISHED: 30 /);
  assert.doesNotMatch(counts, /Title of|c-limit|x-edits|shop/);
  assert.match(names, /Title of c-limit/);
});

test("asking git changes nothing in a repository or a log", () => {
  assert.deepEqual(all(home).filter((f) => !f.startsWith(join(home, ".vettd"))), before);
});

test("the newest come first, each with why, what it cost so far and how to reopen it", () => {
  const text = open(html).show("overview");
  assert.match(text, /30 sessions left unfinished/);
  assert.match(text, /Title of c-limit shop . Claude Code . \w+ \d+ . \$[\d.]+ so far A plan limit stopped it, and nobody went back\. Reopen it to go on: claude --resume c-limit Copy/);
  assert.match(text, /Title of x-edits api . Codex . .*? 2 files it edited are still not committed\. Commit them, or reopen it: codex resume x-edits Copy/);
  assert.match(text, /It stopped before its turn was over\. 1 file it edited is still not committed\./);
  assert.match(text, /25 more/);
  const dates = left(html).sessions.map((s) => s.date);
  assert.deepEqual(dates, [...dates].sort().reverse());
  // It is about the last 28 days, whatever range the figures below cover.
  assert.match(open(html).show("overview", "7"), /30 sessions left unfinished/);
});

test("names stay on the page --open saves, and it says so", () => {
  const history = lens(home, ["--json", "--history"]), printed = lens(home, ["--html"]);
  for (const out of [history, printed, lens(home, ["--json"])]) assert.doesNotMatch(out, /Title of|c-limit|x-edits/);
  assert.equal(left(printed), null);
  assert.doesNotMatch(open(printed).show("overview"), /unfinished/);
  assert.match(open(html).show("measure"), /This page also names the sessions left unfinished/);
  assert.doesNotMatch(open(printed).show("measure"), /names the sessions/);
  // Not the prompts, the files' names or where they are.
  assert.ok(!JSON.stringify(left(html)).includes(home) && !/f0\.txt|Made-up ask/.test(html));
});

test("without git it still lists what stopped, and says what it can't", () => {
  // CI runs these tests under strace, which has to be found; git doesn't.
  const bin = scratch(), strace = process.env.PATH.split(":").map((d) => join(d, "strace")).find((f) => existsSync(f));
  if (strace) symlinkSync(strace, join(bin, "strace"));
  const blind = page(home, { PATH: bin });
  const stopped = Object.entries(UNFINISHED).filter(([, [why]]) => why).map(([id]) => id).sort();
  assert.deepEqual(left(blind).sessions.map((s) => s.id).sort(), stopped);
  assert.match(open(blind).show("overview"), /Git wasn't found, so files that aren't committed can't be listed/);
});

test("nothing left: says what was checked, and no logs claims nothing", () => {
  const none = scratch(), project = join(none, ".claude", "projects", "p");
  assert.match(open(page(none)).show("overview"), /Nothing to check No session from the last 28 days/);
  mkdirSync(project, { recursive: true });
  const at = new Date(now - 3 * 864e5).toISOString();
  writeFileSync(join(project, "a.jsonl"), JSON.stringify({ type: "assistant", sessionId: "a", cwd: none, timestamp: at, requestId: "r", message: { id: "msg_1", model: "claude-opus-5-5", content: [{ type: "text", text: "ok" }], usage: { input_tokens: 1, output_tokens: 1 } } }) + "\n");
  assert.match(open(page(none)).show("overview"), /Nothing left unfinished Lens checked 1 session from the last 28 days/);
});

test("a title is text, never markup, and an odd id is never a command", () => {
  const bad = scratch(), project = join(bad, ".claude", "projects", "p");
  mkdirSync(project, { recursive: true });
  const at = new Date(now - 3 * 864e5).toISOString(), id = "a; reboot";
  writeFileSync(join(project, `${id}.jsonl`), [
    { type: "ai-title", aiTitle: "</script><img src=x onerror=alert(1)>" },
    { type: "assistant", sessionId: id, cwd: bad, timestamp: at, requestId: "r", message: { id: "msg_1", model: "claude-opus-5-5", content: [{ type: "tool_use", id: "c", name: "Bash", input: {} }], usage: { input_tokens: 1, output_tokens: 1 } } },
  ].map((l) => JSON.stringify(l)).join("\n") + "\n");
  const saved = page(bad), shown = open(saved);
  shown.show("overview");
  assert.ok(!saved.includes("<img") && !shown.html().includes("<img"));
  assert.match(shown.html(), /&lt;\/script&gt;&lt;img src=x/);
  assert.doesNotMatch(shown.html(), /--resume|reboot/);
});
