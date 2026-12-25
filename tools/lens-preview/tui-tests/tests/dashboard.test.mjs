// The page `--html` prints works out its totals in the browser, so cargo
// can't see them. These tests run the printed page's own script against a
// stub page and check what it shows. Every log is hand-written test data.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import { BIN } from "../lens.mjs";

const data = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "tests", "data");
const scratch = mkdtempSync(join(tmpdir(), "lens-dashboard-"));
after(() => rmSync(scratch, { recursive: true, force: true }));
const missing = join(scratch, "none");

function lens(args, claude, codex) {
  const env = { ...process.env, HOME: scratch, USERPROFILE: scratch, CLAUDE_CONFIG_DIR: claude, CODEX_HOME: codex };
  return execFileSync(BIN, args, { env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
}

/** Run the page's script. `edit` changes the export first; `show(page,
 * range)` returns a page's text, and `html` its last markup. */
function open(html, edit = (x) => x) {
  const [, json] = html.match(/<script id="lens-export"[^>]*>(.*?)<\/script>/s);
  const script = html.slice(html.lastIndexOf("<script>") + 8, html.lastIndexOf("</script>"));
  const nodes = {};
  const node = (id) => (nodes[id] ??= { textContent: "null", innerHTML: "", setAttribute() {} });
  node("lens-export").textContent = JSON.stringify(edit(JSON.parse(json)));
  const location = { hash: "" };
  const context = vm.createContext({
    // Charts are drawn into real elements only; the stub has none.
    document: { getElementById: (id) => (/^c\d+$/.test(id) ? null : node(id)), addEventListener() {}, querySelectorAll: () => [] },
    location,
    // Some browsers refuse storage to a page opened from a file.
    localStorage: { getItem() { throw new Error("refused"); } },
    addEventListener() {}, setTimeout, clearTimeout,
  });
  vm.runInContext(script, context);
  return {
    html: () => node("page").innerHTML,
    show(page, range = "all") {
      location.hash = "#" + page;
      vm.runInContext(`state.range = ${JSON.stringify(range)}; route();`, context);
      return node("page").innerHTML.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
    },
  };
}

/** Sessions with one request each: `make(i)` gives the parts that matter. */
const history = (n, make) => Array.from({ length: n }, (_, i) => ({
  session: i, date: "2026-11-20", workspace: "api", agent: "Claude", incomplete: false, skill_uses: 0, mcp_uses: 0,
  requests: [{ worker: "Main", model: "claude-opus-5-5", tokens: [100, 900, 0, 10], api_equivalent_cents: [50, 25, 0, 25] }],
  ...make?.(i),
}));
const of = (sessions, now = "2026-11-25T12:00:00Z") => () => ({ now, limit_hits: 0, history: sessions });
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });

const both = lens(["--html"], join(data, "claude"), join(data, "codex"));

test("totals are the export's own sums", () => {
  const exp = JSON.parse(lens(["--json", "--history"], join(data, "claude"), join(data, "codex")));
  const requests = exp.history.flatMap((s) => s.requests);
  const cents = requests.flatMap((r) => r.api_equivalent_cents ?? []).reduce((a, b) => a + b, 0);
  const text = open(both).show("overview");
  assert.match(text, new RegExp(`${exp.history.length} sessions and ${requests.length} requests`));
  assert.ok(text.includes(`at least ${usd(cents / 100)}`), text);
  // At a size where rounding each session first would show.
  const many = open(both, of(history(300, () => ({
    requests: [{ worker: "Main", model: "claude-opus-5-5", tokens: [1, 0, 0, 0], api_equivalent_cents: [1234.4, 0, 0, 0] }],
  })))).show("overview");
  assert.ok(many.includes(usd(3703.2)), many);
});

test("a model's figure is a floor when a session it ran in is incomplete", () => {
  const codex = { agent: "Codex", incomplete: true, requests: [{ worker: "Main", model: "gpt-6.2-sol", tokens: [100, 0, 500, 10], api_equivalent_cents: [50, 0, 25, 25] }] };
  const text = open(both, of(history(2, (i) => (i ? codex : {})))).show("spend");
  assert.match(text, /gpt-6\.2-sol \$1\.00 \u2265/);
  assert.match(text, /claude-opus-5-5 \$1\.00 (?!\u2265)/);
  assert.match(text, /Codex doesn't log how long a cache write lasts/);
  assert.doesNotMatch(open(both, of(history(1, () => ({ incomplete: true })))).show("spend"), /Codex doesn't log/);
});

test("a model with no rate reads unpriced, never $0", () => {
  const unpriced = { workspace: "lab", requests: [{ worker: "Main", model: "claude-future-9", tokens: [100, 0, 0, 10], api_equivalent_cents: null }] };
  const mixed = open(both, of(history(2, (i) => (i ? unpriced : {})))).show("spend");
  assert.match(mixed, /claude-future-9 unpriced/);
  assert.match(mixed, /lab unpriced/);
  assert.match(mixed, /At least \$1\.00/);
  const tile = open(both, of(history(2, (i) => (i ? unpriced : {})))).show("overview");
  assert.match(tile, /Spend, API prices Exact \$1\.00 At least: some usage has no price/);
  const none = open(both, of(history(2, () => unpriced)));
  for (const page of ["overview", "spend", "sessions"]) assert.ok(!none.show(page).includes("$0.00"), page);
  // With no dollars there is no share of dollars to call fine.
  assert.match(none.show("effectiveness"), /Session length Exact — Not evaluated/);
});

test("a range ends today", () => {
  const page = open(both, of(history(3), "2026-12-20T00:00:00Z"));
  assert.match(page.show("overview", "90"), /3 sessions .*Nov 20 to Dec 20, 31 days/);
  const quiet = page.show("overview", "7");
  assert.match(quiet, /No session started in this range/);
  assert.ok(!quiet.includes("NaN") && !quiet.includes("$"), quiet);
});

test("no logs: says where Lens looked and judges nothing", () => {
  const page = open(lens(["--html"], missing, missing));
  assert.match(page.show("overview"), /Lens found no sessions\..*~\/\.claude\/projects.*~\/\.codex\/sessions/);
  const signals = page.show("effectiveness");
  assert.ok(!signals.includes("Looks fine") && !signals.includes("Worth a look"), signals);
});

test("one agent only: names just that agent", () => {
  const codex = open(lens(["--html"], missing, join(data, "codex")));
  assert.match(codex.show("overview"), /Models used Exact \d+ in Codex /);
  // Codex skill uses are a guess from what it read, and marked as one.
  assert.match(codex.show("effectiveness"), /Skills and MCP servers seen Estimated/);
  const claude = open(lens(["--html"], join(data, "claude"), missing));
  assert.match(claude.show("overview"), /Models used Exact \d+ in Claude Code /);
  assert.match(claude.show("effectiveness"), /Skills and MCP servers seen Exact/);
});

test("an agent with no sessions is named, with where Lens looks", () => {
  const none = /No (Claude Code|Codex) sessions found/;
  const claude = open(lens(["--html"], join(data, "claude"), missing));
  for (const view of ["overview", "activity", "spend", "effectiveness", "sessions"]) {
    assert.match(claude.show(view), /No Codex sessions found\. Lens looks in ~\/\.codex\/sessions, or where CODEX_HOME points\./, view);
    assert.ok(!/No Claude Code sessions found/.test(claude.show(view)), view);
  }
  assert.match(open(lens(["--html"], missing, join(data, "codex"))).show("overview"), /No Claude Code sessions found\. .*~\/\.claude\/projects/);
  assert.ok(!none.test(open(both).show("overview")));
  // A quiet week for Codex isn't a missing log: the note ignores the range.
  const mixed = history(2, (i) => (i ? { agent: "Codex", date: "2026-10-01" } : { date: "2026-11-25" }));
  assert.ok(!none.test(open(both, of(mixed)).show("overview", "7")));
  // An export without its history holds one week, so it can't tell.
  const week = open(both, () => ({ now: "2026-11-25T12:00:00Z", limit_hits: 0, sessions: history(2) }));
  assert.ok(!none.test(week.show("overview")));
});

test("a few sessions are not called concentrated", () => {
  assert.match(open(both, of(history(19))).show("effectiveness"), /Spend concentration Exact 26% .*? Not evaluated/);
  assert.match(open(both, of(history(40))).show("effectiveness"), /Spend concentration Exact 13% .*? Looks fine/);
});

test("suggestions get a row of their own, however many there are", () => {
  const layout = (sessions) => {
    const page = open(both, of(sessions));
    page.show("overview");
    const html = page.html();
    // g21 is the row that puts two panels of unequal height side by side.
    return { cards: html.split('<article class="rec').length - 1, beside: html.includes('class="grid g21"') };
  };
  const cold = { requests: [{ worker: "Main", model: "claude-opus-5-5", tokens: [900, 100, 0, 10], api_equivalent_cents: [50, 25, 0, 25] }] };
  const large = { requests: [{ worker: "Main", model: "claude-opus-5-5", tokens: [300000, 0, 0, 10], api_equivalent_cents: [50, 25, 0, 25] }] };
  assert.deepEqual(layout(history(40)), { cards: 0, beside: false });
  assert.deepEqual(layout(history(40, () => cold)), { cards: 1, beside: false });
  assert.deepEqual(layout(history(40, () => large)), { cards: 2, beside: false });
});

test("names from the logs are text, and never a built-in of the page", () => {
  const names = ["constructor", "__proto__", "toString", "<img src=x onerror=alert(1)>", '" onmouseover="alert(1)'];
  const page = open(both, of(history(5, (i) => ({ workspace: names[i] }))));
  for (const view of ["overview", "activity", "spend", "sessions"]) {
    const text = page.show(view);
    assert.ok(!text.includes("NaN"), view);
    assert.ok(!/<img|" onmouseover="/.test(page.html()), view);
    for (const name of names.slice(0, 3)) assert.ok(text.includes(name), `${view}: ${name}`);
  }
  // Nor is an address after the #.
  assert.match(page.show("constructor"), /Overview/);
});

test("a log folder's logs give no path, title or prompt to the page", () => {
  // The test logs hold these in their folder names, titles and prompts.
  for (const secret of ["C--Users", "tester", "/home/", "SECRET-PROMPT-TEXT", "Early title"]) assert.ok(!both.includes(secret), secret);
});
