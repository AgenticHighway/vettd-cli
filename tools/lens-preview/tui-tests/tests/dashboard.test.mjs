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
import { PEOPLE, openSessions } from "../people.mjs";

const data = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "tests", "data");
const scratch = mkdtempSync(join(tmpdir(), "lens-dashboard-"));
after(() => rmSync(scratch, { recursive: true, force: true }));
const missing = join(scratch, "none");

function lens(args, claude, codex, TZ = "UTC") {
  const env = { ...process.env, HOME: scratch, USERPROFILE: scratch, CLAUDE_CONFIG_DIR: claude, CODEX_HOME: codex, TZ };
  return execFileSync(BIN, args, { env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1 << 28 });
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

/** Sessions with one request each: `make(i)` gives the parts that matter.
 * Each is used only on its `date` unless it says which `days`. */
const history = (n, make) => Array.from({ length: n }, (_, i) => {
  const s = {
    session: i, date: "2026-11-20", workspace: "api", agent: "Claude", incomplete: false, skill_uses: 0, mcp_uses: 0,
    requests: [{ worker: "Main", model: "claude-opus-5-5", tokens: [100, 900, 0, 10], api_equivalent_cents: [50, 25, 0, 25] }],
    ...make?.(i),
  };
  return { days: [{ date: s.date, requests: s.requests.length, skill_uses: 0, mcp_uses: 0 }], ...s };
});
const of = (sessions, now = "2026-11-25T12:00:00Z") => () => ({ now, today: now.slice(0, 10), limit_hits: 0, history: sessions });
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
  assert.match(quiet, /No session was used in this range/);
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
  const week = open(both, () => ({ now: "2026-11-25T12:00:00Z", today: "2026-11-25", limit_hits: 0, sessions: history(2) }));
  assert.ok(!none.test(week.show("overview")));
});

test("log files that weren't fully read are named, whatever the range", () => {
  const left = (skipped_logs, sessions = history(2)) => open(both, (e) => ({ ...of(sessions)(), agents: e.agents, skipped_logs }));
  const some = { Claude: { unopened: 1, damaged: 0, unknown: 0 }, Codex: { unopened: 0, damaged: 2, unknown: 498 } };
  for (const view of ["overview", "activity", "spend", "effectiveness", "sessions"]) {
    const text = left(some).show(view, "7");
    assert.match(text, /1 Claude Code log file not fully read\. 1 couldn't be opened\./, view);
    assert.match(text, /500 Codex log files not fully read\. 2 damaged, cut short or too large, 498 of a kind Lens doesn't know\./, view);
  }
  assert.match(left(some, []).show("overview"), /500 Codex log files not fully read/);
  // Nothing to say, and an export from before Lens counted them.
  const none = { unopened: 0, damaged: 0, unknown: 0 };
  assert.doesNotMatch(left({ Claude: none, Codex: none }).show("overview"), /not fully read/);
  assert.doesNotMatch(left(undefined).show("overview"), /not fully read/);
  assert.doesNotMatch(open(both).show("overview"), /not fully read/);
});

test("Codex requests that may be copies are named, on the days of the range", () => {
  const with_ = (more, sessions = history(2)) => open(both, () => ({ ...of(sessions)(), ...more }));
  const left = { history_left_out_requests: { Codex: { "2026-10-02": 5, "2026-11-24": 1 } }, left_out_requests: { Codex: { "2026-11-24": 1 } } };
  for (const view of ["overview", "activity", "spend", "effectiveness", "sessions"]) {
    assert.match(with_(left).show(view, "all"), /6 Codex requests not counted\. They may be copies of another thread's, and no log Lens read has the original\./, view);
    assert.match(with_(left).show(view, "7"), /1 Codex request not counted\. It may be a copy of another thread's, and/, view);
  }
  // Nothing to say, and an export from before Lens counted them.
  assert.doesNotMatch(with_({ history_left_out_requests: { Codex: {} } }).show("overview", "all"), /not counted/);
  assert.doesNotMatch(with_({}).show("overview", "all"), /not counted/);
  assert.doesNotMatch(open(both).show("overview", "all"), /not counted/);
});

/** The names of the cards that read "Worth a look". */
const flags = (page, range) => {
  page.show("effectiveness", range);
  return [...page.html().matchAll(/<section class="panel sig"><h2>([^<]+)<(?:(?!<\/section>).)*?Worth a look/gs)].map((m) => m[1]);
};

// The people are invented so that who works well is known beforehand. Advice
// that flags the careful or the busy one is wrong, however sound its sums.
test("four invented people: only the wasteful ones are told to change something", () => {
  const told = Object.fromEntries(Object.entries(PEOPLE).map(([name, write]) => {
    const logs = join(scratch, name);
    write(logs, Date.now());
    return [name, flags(open(lens(["--html"], logs, missing)))];
  }));
  assert.deepEqual(told, { careful: [], heavy: [], split: ["Model mix"], wasteful: ["Session length", "Model mix"] });
});

test("the last 7 days are the same on the page as in --json, in any time zone", () => {
  const [claude, codex] = [join(scratch, "open-claude"), join(scratch, "open-codex")];
  openSessions(claude, codex, Date.now());
  for (const zone of ["UTC", "America/New_York", "Asia/Tokyo"]) {
    const week = JSON.parse(lens(["--json"], claude, codex, zone));
    const requests = week.sessions.flatMap((s) => s.requests);
    const cost = requests.flatMap((r) => r.api_equivalent_cents).reduce((a, b) => a + b, 0) / 100;
    const page = open(lens(["--html"], claude, codex, zone));
    const text = page.show("overview", "7");
    // 7 of Claude's 9 days and 2 of Codex's 3 requests, or 6 of Claude's
    // when it is just past midnight in the zone.
    assert.ok(requests.length === 9 || requests.length === 8, `${requests.length} requests`);
    assert.match(text, new RegExp(`These logs show 2 sessions and ${requests.length} requests since`), zone);
    assert.ok(text.includes(usd(cost)), `${zone}: ${usd(cost)} in ${text}`);
    assert.match(text, new RegExp(`${week.today} `));
    const mcp = week.sessions.reduce((n, s) => n + s.mcp_uses, 0);
    assert.match(page.show("effectiveness", "7"), new RegExp(`MCP calls ${mcp} `), zone);
    const days = new Set(week.sessions.map((s) => s.date)).size;
    assert.match(page.show("activity", "7"), new RegExp(`on ${days} of 7 days`), zone);
    // Twelve tries, three stops: Claude's 5-hour and weekly, and Codex's.
    assert.equal(week.limit_hits, 3);
    assert.match(page.show("effectiveness", "7"), /Limit stops Exact 3 times your logs show a plan limit stopping you/);
  }
});

test("a session used across a range's edge says which part is shown", () => {
  const days = [["2026-10-01", 2], ["2026-11-24", 1]].map(([date, requests]) => ({ date, requests, skill_uses: requests, mcp_uses: 0 }));
  const [{ requests: [one] }] = history(1);
  const page = open(both, of(history(1, () => ({ date: "2026-10-01", days, skill_uses: 3, requests: [one, one, one] }))));
  const cut = /used outside this range\. Their requests and dollars here are the ones inside it/;
  assert.match(page.show("sessions", "7"), /Oct 1 Claude api 1 .*\$1\.00/);
  assert.match(page.show("sessions", "7"), cut);
  assert.match(page.show("effectiveness", "7"), /Skill uses 1 /);
  assert.match(page.show("sessions", "all"), /Oct 1 Claude api 3 .*\$3\.00/);
  assert.doesNotMatch(page.show("sessions", "all"), cut);
});

test("a long session stays long in a short range, and its subagents don't make it one", () => {
  const [{ requests: [one] }] = history(1);
  const make = (main, sub) => () => {
    const requests = [...Array(main).fill(one), ...Array(sub).fill({ ...one, worker: "Subagent" })];
    return { date: "2026-11-01", requests, days: [{ date: "2026-11-01", requests: requests.length - 10 }, { date: "2026-11-25", requests: 10 }] };
  };
  assert.ok(flags(open(both, of(history(1, make(501, 0)))), "7").includes("Session length"));
  assert.ok(!flags(open(both, of(history(1, make(500, 900))))).includes("Session length"));
  // 501 of its own at $1 each, beside 900 by subagents: its thread is the 36%.
  assert.match(open(both, of(history(1, make(501, 900)))).show("effectiveness"), /Session length Exact 36% of spend/);
});

test("nothing that wasn't measured looks fine", () => {
  const card = (page, name) => page.show("effectiveness").match(new RegExp(`${name} Exact .*?(Looks fine|Worth a look|Not evaluated)`))[1];
  // No use in the 4 weeks the count covers: 0 stops says nothing.
  assert.equal(card(open(both, of(history(3), "2027-02-01T00:00:00Z")), "Limit stops"), "Not evaluated");
  assert.equal(card(open(both, of(history(3))), "Limit stops"), "Looks fine");
  // The long session has no price, so the share of spend leaves it out.
  const [{ requests: [one] }] = history(1);
  const blind = open(both, of(history(2, (i) => ({ requests: i ? Array(700).fill({ ...one, model: "claude-future-9", api_equivalent_cents: null }) : Array(150).fill(one) }))));
  for (const name of ["Session length", "Model mix"]) assert.equal(card(blind, name), "Not evaluated");
  assert.match(blind.show("effectiveness"), /Not judged: 82% of requests have no price/);
  // One stray request without a price doesn't silence the rules.
  const stray = open(both, of(history(2, (i) => ({ requests: i ? [{ ...one, api_equivalent_cents: null }] : Array(150).fill(one) }))));
  assert.equal(card(stray, "Session length"), "Looks fine");
  // Quiet rules aren't praise.
  const quiet = open(both, of(history(120, (i) => ({ requests: [{ ...one, model: `claude-${i % 3}` }] })))).show("overview");
  assert.match(quiet, /Nothing stands out No check found anything to change in this date range\. Lens doesn't check for files read over and over, failed commands, or whether the work was good/);
  // A check with too little to go on isn't one that found nothing.
  const few = open(both, of(history(3, (i) => ({ requests: [{ ...one, model: `claude-${i % 3}` }] })))).show("overview");
  assert.match(few, /Nothing stands out No check found anything to change in this date range\. 1 check couldn't be judged\./);
});

test("the page says older logs may be gone", () => {
  const gone = /Older use may be missing\. Claude Code deletes most session logs after 30 days/;
  const page = open(both, of(history(3)));
  assert.match(page.show("overview"), gone);
  assert.match(page.show("overview", "90"), gone);
  assert.doesNotMatch(page.show("overview", "7"), gone);
  assert.doesNotMatch(open(both, of(history(3, () => ({ agent: "Codex" })))).show("overview"), gone);
});

test("an export from an older Lens still loads, and says how it counts days", () => {
  const old = () => ({ now: "2026-11-25T12:00:00Z", limit_hits: 0, history: history(3).map(({ days, ...s }) => s) });
  const page = open(both, old);
  const text = page.show("overview", "7");
  assert.match(text, /3 sessions and 3 requests since Nov 20/);
  assert.match(text, /An older Lens made this export: it puts a whole session on the day it began, in UTC/);
  // It counted no weekly stops, so its 0 isn't a clean bill.
  assert.match(page.show("effectiveness"), /Limit stops Exact — Not evaluated/);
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
