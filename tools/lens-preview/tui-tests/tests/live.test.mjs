// The live page in a page: the real binary serves it, and jsdom, which is a
// browser's page without its picture, runs its scripts. What it can't show is
// layout, so that nothing moves on screen is for a real browser. Every log is
// made up.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, describe, test } from "node:test";
import { JSDOM, VirtualConsole } from "jsdom";
import { BIN } from "../lens.mjs";

const cleanup = [];
after(() => cleanup.forEach((undo) => undo()));
const until = async (what, holds) => {
  for (const end = Date.now() + 20000; Date.now() < end;) {
    if (holds()) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  assert.fail(`never: ${what}`);
};

const line = (session, id, ms, workspace = "api", tokens = 1000) => JSON.stringify({
  type: "assistant", sessionId: session, cwd: `/home/tester/${workspace}`, timestamp: new Date(ms).toISOString(), requestId: `rq-${session}-${id}`,
  message: { id: `msg_${session}_${id}`, model: "claude-opus-5-5", usage: { input_tokens: tokens, output_tokens: 100 } },
}) + "\n";

/** Lens, live on made-up logs, and its page. In the `home` of one before it, it
 * starts again. */
async function live(write, home = mkdtempSync(join(tmpdir(), "lens-live-"))) {
  const project = join(home, "claude", "projects", "p");
  mkdirSync(project, { recursive: true });
  const log = (session) => join(project, `${session}.jsonl`);
  write?.(log);
  const env = { ...process.env, HOME: home, USERPROFILE: home, CLAUDE_CONFIG_DIR: join(home, "claude"), CODEX_HOME: join(home, "none"), VETTD_LENS_PORT: "0", BROWSER: "true", TZ: "UTC" };
  const lens = spawn(BIN, ["--live"], { env, stdio: ["ignore", "pipe", "ignore"] });
  const address = await new Promise((done) => lens.stdout.on("data", (d) => { const at = String(d).match(/http:\S+/); if (at) done(at[0]); }));
  const pages = [];
  let closed = false;
  cleanup.push(() => { closed = true; lens.kill(); pages.forEach((p) => p.close()); rmSync(home, { recursive: true, force: true }); });
  /** The page, on Overview unless `view` says otherwise: null for where it opens. */
  const open = async (url = address, view = "overview") => {
    const errors = [], loads = [], virtualConsole = new VirtualConsole();
    // jsdom loads no other page, and says so.
    virtualConsole.on("jsdomError", (e) => { if (/Not implemented: navigation/.test(e.message)) loads.push(e); else if (!/Not implemented/.test(e.message)) errors.push(e); });
    const html = await (await fetch(url)).text();
    const { window } = new JSDOM(html, {
      url, runScripts: "dangerously", pretendToBeVisual: true, virtualConsole,
      beforeParse(w) {
        // A closed page hears nothing more.
        const heard = (answer) => answer.finally(() => (closed ? new Promise(() => {}) : null));
        const stopped = (signal) => new Promise((_, no) => signal?.addEventListener("abort", () => no(new Error("stopped"))));
        w.fetch = (path, options) => heard(Promise.race([stopped(options.signal), fetch(new URL(path, url), { ...options, headers: { ...options.headers, ...(options.method === "POST" && { Origin: new URL(url).origin }) }, signal: undefined }).then((res) => ({ ok: res.ok, status: res.status, json: () => heard(res.json()), text: () => heard(res.text()) }))]));
        w.document.elementFromPoint = () => null;
        w.document.elementsFromPoint = () => [];
        w.scrollBy = () => {};
      },
    });
    pages.push(window);
    const { document } = window, $ = (sel) => document.querySelector(sel);
    const text = (sel) => ($(sel)?.textContent ?? "").replace(/\s+/g, " ");
    const go = async (id) => {
      if (window.location.hash === `#${id}`) return;
      const gone = new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
      window.location.hash = `#${id}`;
      await gone;
    };
    if (view) await go(view);
    return { window, document, $, text, go, errors, loads, status: () => text("#live") };
  };
  return { lens, log, open, address, home };
}
const now = Date.now(), MIN = 60e3;

describe("the live page", { concurrency: true }, () => {
test("numbers change on the open page, and it says that it is live", async () => {
  const { log, open } = await live((log) => {
    writeFileSync(log("s-1"), line("s-1", 1, now - 90 * MIN));
  });
  const page = await open();
  await until("the first figures", () => page.text(".lead").includes("1 session and 1 request "));
  await until("live", () => /^Live ?Numbers last changed 1 h ago ?No session active in the last 5 minutes ?Quit$/.test(page.status()));
  // The key is out of the address bar, and a reload still has it.
  assert.equal(page.window.location.href.includes("key"), false);
  assert.equal(page.window.sessionStorage.getItem("lens-key").length, 64);

  appendFileSync(log("s-1"), line("s-1", 2, Date.now()));
  await until("the new request", () => page.text(".lead").includes("1 session and 2 requests "));
  await until("who is active", () => /1 active now ?api \u00b7 Claude \u00b7 (just now|\d+ s ago)/.test(page.status()));
  assert.match(page.status(), /Numbers last changed (just now|\d+ s ago)/);
  page.$("#live .who button").click();
  assert.match(page.text(".drawer"), /^api \u00b7 .*Requests2/);
  // Another session joins, then this one is the latest again: neither moves.
  const who = () => [...page.document.querySelectorAll("#live .who button")].map((b) => b.textContent.split(" ")[0]);
  writeFileSync(log("s-2"), line("s-2", 1, Date.now(), "web"));
  await until("two active", () => who().length === 2);
  const order = who();
  for (const [s, w] of [["s-1", "api"], ["s-2", "web"]]) {
    const n = page.window.eval("ROWS.reduce((a, r) => a + r.reqs, 0)");
    appendFileSync(log(s), line(s, 9, Date.now(), w));
    await until(`more in ${w}`, () => page.window.eval("ROWS.reduce((a, r) => a + r.reqs, 0)") === n + 1);
    assert.deepEqual(who(), order);
  }
  assert.deepEqual(page.errors, []);
});

test("nothing the person is using is replaced when numbers change", async () => {
  const { log, open } = await live((log) => {
    for (let i = 1; i <= 5; i++) writeFileSync(log(`s-${i}`), line(`s-${i}`, 1, now - i * 60 * MIN, `project-${i}`));
  });
  const page = await open();
  await until("figures", () => page.text(".lead").includes("5 sessions"));
  await page.go("sessions");
  const { document, window, $ } = page;
  document.querySelector('[data-range="30"]').click();
  $('[data-sort="project"]').click();
  const type = (value) => { const f = $("#sess-filter"); f.value = value; f.setSelectionRange(3, 3); f.dispatchEvent(new window.Event("input", { bubbles: true })); };
  type("project");
  const row = [...document.querySelectorAll("#sess-table tbody tr")].find((r) => r.textContent.includes("project-3"));
  row.click();
  const kept = { filter: $("#sess-filter"), table: $("#sess-table").parentElement, drawer: $(".drawer"), heading: $("h1") };
  kept.filter.focus(); kept.filter.setSelectionRange(3, 5);
  kept.table.scrollLeft = 40; kept.drawer.scrollTop = 30;
  assert.match(page.text(".drawer"), /^project-3 .*Requests1/);

  // A new session, the newest, comes first in Lens's list and moves the rest
  // along; and the open one gains a request.
  writeFileSync(log("s-9"), line("s-9", 1, Date.now(), "project-0"));
  appendFileSync(log("s-3"), line("s-3", 2, Date.now(), "project-3"));
  await until("both", () => page.text("#sess-table").includes("project-0") && /^project-3 .*Requests2/.test(page.text(".drawer")));

  assert.equal($("#sess-filter"), kept.filter);
  assert.equal(document.activeElement, kept.filter);
  assert.deepEqual([kept.filter.value, kept.filter.selectionStart, kept.filter.selectionEnd], ["project", 3, 5]);
  assert.equal($("#sess-table").parentElement, kept.table);
  assert.equal(kept.table.scrollLeft, 40);
  assert.equal($(".drawer"), kept.drawer);
  assert.equal(kept.drawer.scrollTop, 30);
  assert.equal($("h1"), kept.heading);
  assert.ok(row.isConnected && row.textContent.includes("project-3"), "a session keeps its row");
  assert.equal($('[data-range="30"]').getAttribute("aria-pressed"), "true");
  assert.equal(window.location.hash, "#sessions");
  const names = [...document.querySelectorAll("#sess-table tbody td:nth-child(3)")].map((c) => c.textContent);
  assert.deepEqual(names, [5, 4, 3, 2, 1, 0].map((i) => `project-${i}`), "still sorted by project");
  // A row that is clicked opens the session it shows.
  [...document.querySelectorAll("#sess-table tbody tr")].at(-1).click();
  assert.match(page.text(".drawer"), /^project-0 /);
  assert.deepEqual(page.errors, []);
});

test("the place on the page is kept, also behind an open session", async () => {
  const { log, open } = await live((log) => {
    for (let i = 1; i <= 5; i++) writeFileSync(log(`s-${i}`), line(`s-${i}`, 1, now - i * 60 * MIN, `project-${i}`));
  });
  const page = await open();
  await until("figures", () => page.text(".lead").includes("5 sessions"));
  await page.go("sessions");
  const { document, window, $ } = page, rows = () => [...document.querySelectorAll("#sess-table tbody tr")];
  // A layout, which jsdom has none of: each row is 30 pixels high.
  let scrolled = 60;
  Object.defineProperty(window, "scrollY", { get: () => scrolled });
  window.scrollBy = (_, by) => { scrolled += by; };
  window.HTMLElement.prototype.getBoundingClientRect = function () {
    const at = rows().indexOf(this.closest("tr"));
    return { left: 0, width: 100, top: at < 0 ? 0 : at * 30 - scrolled, bottom: 0 };
  };
  for (const covered of [false, true]) {
    const row = rows().find((r) => r.textContent.includes("project-3"));
    if (covered) row.click();
    // The browser names all that is at a point, the topmost first: nothing in
    // a gap, and here something that is drawn anew, as a chart's bars are.
    const bit = row.cells[2].appendChild(document.createElement("i"));
    document.elementsFromPoint = (_, y) => [...(covered ? [$(".drawer h2"), $(".drawer")] : []), ...(y < 40 ? [] : [bit, row.cells[2], row]), $("#page")];
    const before = row.getBoundingClientRect().top, was = scrolled, id = `s-new-${covered}`;
    writeFileSync(log(id), line(id, 1, Date.now(), "project-0", 9e6));
    await until("a row above", () => rows().indexOf(row) === (covered ? 4 : 3));
    await until("the scroll", () => scrolled !== was);
    assert.ok(!bit.isConnected);
    assert.equal(row.getBoundingClientRect().top, before, covered ? "behind a session" : "on its own");
  }
  assert.deepEqual(page.errors, []);
});

test("changed markup becomes the same as markup drawn afresh", async () => {
  const { log, open } = await live((log) => {
    for (const s of ["s-1", "s-2"]) writeFileSync(log(s), line(s, 1, now - 90 * MIN));
  });
  const page = await open();
  await until("figures", () => page.text(".lead").includes("2 requests "));
  let n = 2;
  for (const view of ["overview", "budgets", "activity", "spend", "effectiveness", "sessions", "measure"]) {
    await page.go(view);
    // Another project and model a time, and enough requests to set signals off.
    const more = Array.from({ length: 60 }, (_, k) => line("s-2", `${view}-${k}`, now - n * MIN, "w", 250000));
    appendFileSync(log("s-2"), more.join("").replaceAll("claude-opus-5-5", `claude-made-up-${n}`));
    n += 60;
    await until(`${n} requests`, () => page.window.eval("ROWS.reduce((a, r) => a + r.reqs, 0)") === n);
    const changed = page.$("#page").innerHTML;
    page.window.eval("render()");
    const strip = (html) => html.replace(/ style=""/g, "");
    assert.equal(strip(changed), strip(page.$("#page").innerHTML), view);
  }
  assert.deepEqual(page.errors, []);
});

test("it says so when Lens is quit, killed or started again", async () => {
  const start = (log) => writeFileSync(log("s-1"), line("s-1", 1, now - 90 * MIN));
  const first = await live(start), [page, other] = [await first.open(), await first.open()];
  await until("live", () => /^Live/.test(page.status()) && /^Live/.test(other.status()));
  page.$("[data-quit]").click();
  const quit = /^Not liveLens was quit\. These numbers stopped at .*Start it again with vettd-lens-preview --live\.$/;
  await until("quit", () => quit.test(page.status()) && quit.test(other.status()));
  assert.match(page.document.title, /^\(not live\)/);
  assert.match(page.text(".lead"), /1 session/, "the last numbers stay");

  const second = await live(start), gone = await second.open();
  await until("live", () => /^Live/.test(gone.status()));
  second.lens.kill("SIGKILL");
  await until("lost", () => /^Not liveLens isn't answering\. These numbers stopped at /.test(gone.status()));

  // A tab without this run's key gets no figures, and says what to do.
  const third = await live(start);
  for (const url of [third.address.split("#")[0], third.address.replace(/key=\w+/, `key=${"0".repeat(64)}`)]) {
    const stranger = await third.open(url);
    await until("stranger", () => /^Not liveThis tab isn't connected to a Lens that is running\./.test(stranger.status()));
    assert.ok(!stranger.text("#page").includes("api"));
  }
  // The new address put into the old tab: a view is no reason to load, a key is.
  const back = await third.open(third.address.split("#")[0]);
  await until("not connected", () => /^Not live/.test(back.status()));
  await back.go("sessions");
  assert.equal(back.loads.length, 0);
  await back.go(`key=${third.address.split("key=")[1]}`);
  assert.equal(back.loads.length, 1);
});

test("a page in the background is not read for, and catches up", async () => {
  const { log, open } = await live((log) => {
    writeFileSync(log("s-1"), line("s-1", 1, now - 90 * MIN));
  });
  const page = await open(), asked = [];
  await until("live", () => /^Live/.test(page.status()));
  const { window, document } = page, ask = window.fetch;
  window.fetch = (path, options) => { asked.push([path, options.signal]); return ask(path, options); };
  let hidden = false;
  Object.defineProperty(document, "hidden", { get: () => hidden });
  const show = (to) => { hidden = !to; document.dispatchEvent(new window.Event("visibilitychange")); };
  appendFileSync(log("s-1"), line("s-1", 2, Date.now()));
  await until("a new question", () => asked.length > 0);
  show(false);
  assert.ok(asked.at(-1)[1].aborted, "it stops waiting for an answer");
  // Lens forgets it 5 seconds after its last question ran out; until then a
  // hidden page only has to ask nothing more.
  await new Promise((r) => setTimeout(r, 300));
  const before = asked.length;
  appendFileSync(log("s-1"), line("s-1", 3, Date.now()));
  await new Promise((r) => setTimeout(r, 2500));
  assert.equal(asked.length, before);
  assert.doesNotMatch(page.text(".lead"), /3 requests/);
  show(true);
  for (let i = 0; i < 9; i++) await null;
  assert.match(page.status(), /^Catching up/);
  await until("caught up", () => page.text(".lead").includes("3 requests") && /^Live/.test(page.status()));
  // Away for a moment, with nothing new: no 15 seconds of "Catching up".
  show(false);
  await new Promise((r) => setTimeout(r, 100));
  show(true);
  const back = Date.now();
  await until("live again", () => /^Live/.test(page.status()));
  assert.ok(Date.now() - back < 8000);
});

test("it says so when Lens answers but no longer gets through the logs", async () => {
  const { log, open } = await live((log) => {
    writeFileSync(log("s-1"), line("s-1", 1, now - 90 * MIN));
  });
  const page = await open();
  await until("live", () => /^Live/.test(page.status()));
  const ask = page.window.fetch;
  let looked = 16;
  page.window.fetch = async (...args) => { const res = await ask(...args); return { ...res, json: async () => ({ ...await res.json(), ...(looked && { looked }) }) }; };
  // The first answers the question that was asked before.
  for (const n of [2, 3]) {
    appendFileSync(log("s-1"), line("s-1", n, Date.now()));
    await until(`${n} requests`, () => page.text(".lead").includes(`${n} requests`));
  }
  await until("behind", () => /^Still lookingYour logs are slow to answer/.test(page.status()));
  looked = 0;
  await until("live again", () => /^Live/.test(page.status()));
});

test("no logs yet: it waits, and the first session shows up", async () => {
  const { log, open } = await live();
  const page = await open();
  await until("no sessions", () => /Lens found no sessions\..*and it shows up here\./.test(page.text("#page")));
  assert.ok(!page.text("#page").includes("Load export"));
  writeFileSync(log("s-1"), line("s-1", 1, Date.now()));
  await until("the first", () => page.text(".lead").includes("1 session and 1 request "));
});

test("a name from the logs stays text everywhere on the live page", async () => {
  const name = `<img src=x onerror="window.hit=1">&"'`;
  const { log, open } = await live((log) => {
    writeFileSync(log("s-1"), line("s-1", 1, Date.now(), name));
  });
  const page = await open();
  await until("the name in the status line", () => page.status().includes(name));
  page.$("#live .who button").click();
  for (const view of ["overview", "activity", "spend", "sessions", "budgets"]) {
    await page.go(view);
    appendFileSync(log("s-1"), line("s-1", view, Date.now(), name));
    await until(view, () => page.text("#page").includes(name));
  }
  page.$("[data-project]").click();
  assert.equal(page.text(".drawer h2"), name);
  assert.equal(page.$("#b-name").value, name);
  assert.equal(page.document.querySelectorAll("img").length, 0);
  assert.equal(page.window.hit, undefined);
});

/** Types into a field and leaves it, as a person does. */
const type = ({ window, $ }, sel, value) => { $(sel).value = value; $(sel).dispatchEvent(new window.Event("change", { bubbles: true })); };
const press = ({ document }, name) => { const b = [...document.querySelectorAll("button")].find((x) => x.textContent.trim() === name); assert.ok(b, `a button named ${name}`); b.click(); };
/** About `usd` dollars of the made-up requests' model, now. */
const spend = (session, workspace, usd, id = 1) => line(session, id, Date.now(), workspace, usd * 250000);

test("a budget and its warnings are set on the page, and outlive Lens", async () => {
  const first = await live((log) => {
    writeFileSync(log("s-1"), spend("s-1", "falcon", 8));
    writeFileSync(log("s-2"), spend("s-2", "harbor", 2));
  });
  const page = await first.open(), { $, text } = page;
  await until("live", () => /^Live/.test(page.status()));
  await page.go("budgets");
  assert.match(text(".now"), /Dollars are published API prices, not a bill\. ?Work done in the cloud isn't counted/);
  assert.match(text(".row"), /^falcon\$8\.\d\dNewbudget on /);

  $(".row").click();
  const field = $("#b-budget");
  field.focus();
  type(page, "#b-budget", "$ 10");
  await until("past 80%", () => /^falcon is past 80% of its \w+ budget: \$8\.\d\d of \$10\./.test(text(".alert")));
  assert.equal($("#b-budget"), field, "the field stays, and the pointer in it");
  assert.equal(page.document.activeElement, field);
  assert.match(text(".drawer"), /Your own number, every month until you change it\./);

  // What can't be a budget is said, and changes nothing.
  type(page, "#b-budget", "lots");
  assert.match(text(".drawer .problem"), /^A budget is a number of dollars above 0\.$/);
  type(page, "#b-budget", "8");
  await until("all of it", () => /^falcon has used 100% of its/.test(text(".alert")));
  assert.equal($(".problem"), null);
  // A percentage for this one alone, then for all.
  type(page, "#b-levels", "150");
  await until("no warning", () => !$(".alert"));
  assert.match(text(".drawer"), /Only for this project\./);
  press(page, "Close");
  type(page, "#b-all", "10, 25 %");
  $('[data-project$="/harbor"]').click();
  type(page, "#b-budget", "10");
  await until("harbor", () => /^harbor is past 10% of its/.test(text(".alert")));
  type(page, "#b-group", "Side projects");
  await until("its group", () => /Side projects/.test(text("#page")));
  press(page, "Close");

  // The warning is on every page about the person's own use, until dismissed.
  await page.go("overview");
  assert.match(text(".alert"), /^harbor/);
  press(page, "Dismiss");
  await until("dismissed", () => !$(".alert"));
  // Dismissed, it asks for no look, and isn't called on track.
  await page.go("budgets");
  assert.match(text(".now"), /^Nothing new needs a look/);
  assert.match(text('[data-project$="/harbor"] .st'), /^Past 10%/);
  assert.deepEqual(page.errors, []);

  first.lens.kill("SIGKILL");
  const second = await live(null, first.home), again = await second.open();
  await until("live", () => /^Live/.test(again.status()));
  await again.go("budgets");
  assert.equal(again.$(".alert"), null);
  assert.equal(again.$("#b-all").value, "10, 25");
  again.$('[data-project$="/harbor"]').click();
  assert.deepEqual(["budget", "levels", "group"].map((id) => again.$(`#b-${id}`).value), ["10", "10, 25", "Side projects"]);
  // More spend passes the next one.
  appendFileSync(second.log("s-2"), spend("s-2", "harbor", 1, 2));
  await until("the next warning", () => /^harbor is past 25% of its/.test(again.text(".alert")));
  press(again, "Use Lens's number");
  await until("Lens's own", () => /New, so Lens sets a budget on /.test(again.text(".drawer")));
  assert.equal(again.$("#b-budget").value, "");
  assert.deepEqual(again.errors, []);
});

test("many warnings don't fill the other pages, and use with no price isn't called quiet", async () => {
  const { open } = await live((log) => {
    for (let n = 1; n <= 5; n++) writeFileSync(log(`s-${n}`), spend(`s-${n}`, `kite-${n}`.replace("-", ""), n));
    writeFileSync(log("s-6"), spend("s-6", "heron", 1).replace("claude-opus-5-5", "claude-made-up"));
  });
  const page = await open(), { text, document } = page;
  await until("live", () => /^Live/.test(page.status()));
  await page.go("budgets");
  assert.match(text('[data-project$="/heron"]'), /^heron\u2014No published price$/);
  for (let n = 1; n <= 5; n++) {
    page.$(`[data-project$="/kite${n}"]`).click();
    type(page, "#b-budget", "1");
    await until(`warning ${n}`, () => document.querySelectorAll(".row .st.over").length === n);
  }
  press(page, "Close");
  // Three boxes, so that the projects stay in sight, and all five are marked.
  assert.equal(document.querySelectorAll(".alert").length, 3);
  assert.match(text("#page"), /2 more warnings, marked in the list below\./);
  assert.match(text(".now"), /^5 projects are over budget/);
  // The worst first, though it isn't the biggest.
  page.$('[data-project$="/kite1"]').click();
  type(page, "#b-budget", "0.1");
  await until("the worst first", () => /^kite1 has used 1\d\d\d%/.test(text(".alert")));
  press(page, "Close");
  // Elsewhere all of them are one line, which leads back.
  await page.go("overview");
  assert.equal(document.querySelectorAll(".alert").length, 1);
  assert.match(text(".alert"), /^5 projects are over budget\. ?See Budgets$/);
  assert.equal(page.$(".alert a").getAttribute("href"), "#budgets");
  assert.deepEqual(page.errors, []);
});

test("a match by name is asked about once, and can be taken back", async () => {
  const { open } = await live((log) => {
    // A repo that is there, and a folder of the same name that isn't.
    const repo = join(log("x"), "..", "..", "..", "..", "code", "falcon");
    mkdirSync(join(repo, ".git"), { recursive: true });
    writeFileSync(join(repo, ".git", "config"), '[remote "origin"]\n\turl = https://github.com/made-up-co/falcon.git\n');
    writeFileSync(log("s-1"), spend("s-1", "x", 4).replace("/home/tester/x", repo));
    writeFileSync(log("s-2"), spend("s-2", "falcon", 2));
  });
  const page = await open(), { text } = page;
  await until("live", () => /^Live/.test(page.status()));
  await page.go("budgets");
  assert.match(text(".ask"), /^Is this folder part of falcon\? The folder is gone, and only its name matches\./);
  assert.match(text("#page"), /made-up-co\$4\.\d\d/);
  assert.match(text(".panel .sum"), /^Waiting for your answer\$2\.\d\d$/);
  press(page, "Yes, same project");
  await until("one project", () => /made-up-co\$6\.\d\d/.test(text("#page")) && !page.$(".ask"));
  assert.match(text('[data-key="f-answers"]'), /is part of falcon/);
  page.$('[data-key="f-answers"] [data-undo]').click();
  await until("asked again", () => !!page.$(".ask"));
  // A group is named by whoever uses it.
  press(page, "Join or group projects");
  press(page, "Rename");
  type(page, "#b-rename", "Day job");
  await until("the new name", () => /Day jobRename\$4\.\d\d/.test(text("#page")));
  assert.deepEqual(page.errors, []);
});

/** The dollars that `sel` shows, added up. */
const added = (page, sel) => [...page.document.querySelectorAll(sel)].reduce((sum, e) => sum + Number(e.textContent.match(/\$([\d,.]+)$/)[1].replaceAll(",", "")), 0);

test("many projects: a few in sight, the rest one step away, and all of it adds up", async () => {
  const { open } = await live((log) => {
    for (let n = 1; n <= 24; n++) writeFileSync(log(`s-${n}`), spend(`s-${n}`, `kite${String.fromCharCode(96 + n)}`, 30 - n));
    // One a chat, as an agent's app makes them.
    for (let n = 1; n <= 9; n++) writeFileSync(log(`o-${n}`), spend(`o-${n}`, `scratch-2026-01-0${n}-4be1f${n}`, 1));
    writeFileSync(log("h"), spend("h", "", 3).replace("/home/tester/", "/tmp/somewhere"));
  });
  // It opens on what each project may spend.
  const page = await open(undefined, null), { document, text } = page;
  await until("live", () => /^Live/.test(page.status()));
  assert.equal(text("h1"), "Budgets");
  const list = '[data-key="projects"]', shown = [...document.querySelectorAll(`${list} .row`)].filter((r) => !r.closest("details"));
  assert.equal(shown.length, 9, "the eight biggest and the one-off folders");
  assert.equal(shown.filter((r) => /^One-off folders/.test(r.textContent)).length, 1);
  assert.match(text(`${list} [data-key^="f-rest"] summary`), /^16 smaller projects ?\$/);
  // Every dollar is in a row, in a fold or on a line of its own.
  const all = added(page, `${list} .sum.all`), rows = [...document.querySelectorAll(`${list} .row .amt`)].reduce((sum, e) => sum + Number(e.title.replace(/[$,]/g, "")), 0);
  const loose = added(page, `${list} [data-key="f-nowhere"] summary`);
  assert.ok(Math.abs(rows + loose - all) < 0.3, `${rows} and ${loose} are ${all}`);
  assert.ok(Math.abs(all - Number(text(".now dd").replace(/[$,]/g, ""))) < 0.01);
  // What was unfolded stays so when numbers change.
  const rest = document.querySelector(`${list} [data-key^="f-rest"]`);
  rest.open = true;
  page.window.eval("redraw()");
  assert.ok(rest.isConnected && rest.open);

  page.$('[data-project="(one-off)"]').click();
  assert.match(text(".drawer"), /Folders made for one chat or one try/);
  press(page, "Make it a project");
  await until("one of them on its own", () => /is a project of its own now\. ?Undo/.test(text(".drawer .done")) && document.querySelectorAll('[data-project*="-4be1f"]').length === 1);
  assert.deepEqual(page.errors, []);
});

test("projects are joined with two ticks and a press, moved to a group, and it can be undone", async () => {
  const { home, open } = await live((log) => {
    for (const [name, usd] of [["falcon", 9], ["evenings", 5], ["harbor", 3]]) writeFileSync(log(name), spend(name, name, usd));
  });
  const page = await open(undefined, null), { document, text } = page;
  await until("live", () => /^Live/.test(page.status()));
  const names = () => [...document.querySelectorAll("#page .row .pn")].map((e) => e.textContent);
  const pick = (name) => { const box = [...document.querySelectorAll("label.row")].find((r) => r.textContent.startsWith(name)).querySelector("input"); box.click(); };
  const button = (sel) => document.querySelector(`.bulk ${sel}`);
  press(page, "Join or group projects");
  assert.ok(button("[data-join]").disabled && button("[data-move]").disabled);
  pick("evenings");
  assert.ok(button("[data-join]").disabled, "one project alone has nothing to join");
  pick("falcon");
  press(page, "Join into falcon");
  await until("one project", () => names().length === 2);
  assert.match(text(".said"), /^evenings is now part of falcon\. ?Undo$/);
  assert.equal(document.querySelectorAll("label.row input:checked").length, 0);
  assert.equal(document.activeElement.textContent, "Undo", "the keyboard goes on from there");
  press(page, "Undo");
  await until("three again", () => names().length === 3);
  // What was set for it isn't dropped without a word, and comes back.
  const row = (name) => [...document.querySelectorAll("#page .row")].find((r) => r.textContent.startsWith(name));
  press(page, "Done");
  row("evenings").click();
  type(page, "#b-budget", "50");
  await until("its budget", () => /of \$50/.test(row("evenings").textContent));
  press(page, "Close"); press(page, "Join or group projects");
  pick("evenings"); pick("falcon");
  press(page, "Join into falcon");
  await until("one project again", () => names().length === 2);
  assert.match(text(".said"), /^evenings is now part of falcon\. What you set for it is put aside: a budget of \$50\. ?Undo$/);
  // Split off again, it has its own budget again too.
  press(page, "Done");
  row("falcon").click();
  document.querySelectorAll(".drawer [data-split]")[1].click();
  await until("split off", () => names().length === 3 && /of \$50/.test(row("evenings").textContent));
  assert.doesNotMatch(text('[data-key="f-answers"]'), /evenings is part of falcon/);
  press(page, "Close"); press(page, "Join or group projects");

  // A group with no name says what is missing.
  pick("harbor"); pick("evenings");
  press(page, "Move to group");
  assert.match(text(".said"), /^Type the name of the group first\.$/);
  page.$("#b-move").value = "Builds";
  press(page, "Move to group");
  await until("the group", () => /Builds/.test(text('[data-key="g-Builds"] .groupname')) && document.querySelectorAll('[data-key="g-Builds"] .row').length === 2);
  // A second move is taken back to the first group.
  pick("harbor");
  page.$("#b-move").value = "Elsewhere";
  press(page, "Move to group");
  await until("the other group", () => /harbor/.test(text('[data-key="g-Elsewhere"]')));
  press(page, "Undo");
  await until("back in its group", () => /harbor/.test(text('[data-key="g-Builds"]')) && !page.$('[data-key="g-Elsewhere"]'));
  press(page, "Done");

  // From the project's own panel it takes a press too: with a list alone, an
  // arrow key would join it to whatever came next.
  [...document.querySelectorAll("#page .row")].find((r) => r.textContent.startsWith("harbor")).click();
  assert.equal(document.activeElement, page.$(".drawer h2"));
  const into = page.$("#b-into");
  into.value = [...into.options].find((o) => o.textContent === "falcon").value;
  into.dispatchEvent(new page.window.Event("change", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 200));
  assert.equal(names().length, 3);
  press(page, "Join");
  await until("in falcon", () => names().length === 2 && !page.$(".drawer"));
  assert.deepEqual(page.errors, []);
  // It holds the next time Lens starts.
  const again = await (await live(null, home)).open(undefined, null);
  await until("live", () => /^Live/.test(again.status()));
  assert.equal(again.document.querySelectorAll("#page .row").length, 2);
  assert.match(again.text('[data-key="f-answers"]'), /harbor is part of falcon/);
});

test("the first count shows spend by project before every log is read", async () => {
  const { open } = await live((log) => writeFileSync(log("s-1"), spend("s-1", "falcon", 8)));
  const page = await open(undefined, null), { text } = page;
  await until("live", () => /^Live/.test(page.status()));
  const on = page.window.eval("EXPORT.budgets");
  on.counting = { kept: false };
  // A budget typed before, against part of the spend, says nothing yet.
  Object.assign(on.projects[0], { budget: 9, yours: true, comes: null, heading: null });
  page.window.eval("render()");
  assert.match(text(".now"), /^Still counting ?found for \w+ so far\$8\.\d\d.*sets budgets once it has read them all\./);
  assert.match(text(".row"), /^falcon\$8\.\d\d$/);
  assert.equal(page.$("[data-sorting]"), null, "nothing to sort until all of it is there");
});

test("only a project far off its budget needs a look, and the page says which", async () => {
  const { open } = await live((log) => {
    for (const name of ["falcon", "harbor", "<b>kite"]) writeFileSync(log(name.replace(/\W/g, "")), spend(name.replace(/\W/g, ""), name, 8));
  });
  const page = await open(undefined, null), { text } = page;
  await until("live", () => /^Live/.test(page.status()));
  const on = page.window.eval("EXPORT.budgets");
  on.today = `${on.month}-16`;
  const heads = (list) => { on.projects.forEach((p, i) => Object.assign(p, { spent: 40, budget: 100, set: `${on.month}-01`, comes: null, heading: list[i] })); page.window.eval("render()"); };
  heads([80, 80, 80]);
  assert.match(text(".now"), /^Every budget is on track/);
  // A steady month is often a little over for a while.
  heads([80, 120, 80]);
  assert.match(text(".now"), /^Every budget is on track/);
  assert.match([...page.document.querySelectorAll(".row .st")].map((e) => e.textContent).join(), /Close to budgetheading for \$120/);
  heads([126, 80, 80]);
  assert.equal(text(".now h2"), `${on.projects[0].name} needs a look`);
  heads([126, 126, 126]);
  assert.match(text(".now"), /^3 projects need a look/);
  assert.equal(page.$(".now b"), null, "a name is text");
  assert.equal(page.$(".alert"), null, "a guess is marked, and only a warning gets a box");
});

test("a warning says what is over, and where the month ends", async () => {
  const { open } = await live((log) => {
    for (const name of ["falcon", "harbor", "kite"]) writeFileSync(log(name), spend(name, name, 8));
  });
  const page = await open(undefined, null), { text, document } = page;
  await until("live", () => /^Live/.test(page.status()));
  const on = page.window.eval("EXPORT.budgets"), boxes = () => [...document.querySelectorAll(".alert p")].map((e) => e.textContent);
  on.today = `${on.month}-20`;
  const [a, b, c] = on.projects;
  // Asked to warn at half, a project that has used it all is still over.
  Object.assign(a, { name: "falcon", spent: 150, budget: 100, levels: [50], passed: 50, comes: null, heading: 180 });
  Object.assign(b, { name: "harbor", spent: 85, budget: 100, passed: 80, comes: null, heading: 95 });
  Object.assign(c, { name: "One-off folders", one_off: true, spent: 90, budget: 100, passed: 80, comes: null, heading: 140 });
  page.window.eval("render()");
  assert.equal(text(".now h2"), "falcon is over budget, and 2 more need a look");
  assert.match(boxes()[0], /^falcon has used 150% of its \w+ budget: \$150\.00 of \$100\.$/);
  assert.match(boxes()[1], /^One-off folders are past 80% of their .* ends at \$140, over the budget\.$/);
  assert.match(boxes()[2], /^harbor is past 80% of its .* ends at \$95, inside the budget\.$/);
  // A first week's pace says too little.
  on.today = `${on.month}-05`;
  page.window.eval("render()");
  assert.doesNotMatch(boxes().join(), /pace/);
});

test("a project's panel says where the money went, down to the session", async () => {
  const { open } = await live((log) => {
    writeFileSync(log("s-1"), spend("s-1", "falcon", 6));
    writeFileSync(log("s-2"), spend("s-2", "falcon", 2).replaceAll("claude-opus-5-5", "claude-haiku-4-5"));
    writeFileSync(log("s-3"), spend("s-3", "harbor", 9));
  });
  const page = await open(undefined, null), { $, text, document } = page;
  await until("live", () => /^Live/.test(page.status()));
  const row = (name) => [...document.querySelectorAll("#page .row")].find((r) => r.textContent.startsWith(name));
  row("falcon").click();
  assert.match(text(".drawer"), /When it was spent ?All of it on /);
  assert.match(text(".drawer"), /By model ?claude-opus-5-5\$6\.\d\d/);
  assert.match(text(".drawer"), /claude-haiku-4-5\$/);
  const sessions = () => [...document.querySelectorAll(".drawer [data-open]")];
  assert.equal(sessions().length, 2, "its own sessions, and no other project's");
  assert.match(sessions()[0].textContent, /\$6\.\d\d$/);
  sessions()[0].click();
  assert.match(text(".drawer"), /^falcon \u00b7 .*Back to falcon.*claude-opus-5-5/);
  assert.match(document.activeElement.textContent, /^Back to falcon$/);
  press(page, "Back to falcon");
  assert.match(text(".drawer"), /^falcon.*Costliest sessions/);
  press(page, "Close");
  assert.equal(document.activeElement, row("falcon"), "the keyboard goes back to the row");
  // No log name leaves Lens.
  assert.doesNotMatch(JSON.stringify(page.window.eval("EXPORT.budgets")), /"s-\d"/);
  assert.deepEqual(page.errors, []);
});

test("Save keeps Lens's own number, and Change budget goes to the field", async () => {
  const { open } = await live((log) => {
    const old = new Date(now); old.setUTCDate(0); old.setUTCDate(1);
    writeFileSync(log("s-1"), spend("s-1", "falcon", 8));
    for (let d = 0; d < 27; d++) appendFileSync(log("s-0"), line("s-0", d, old.getTime() + d * 864e5, "falcon", 200000));
  });
  const page = await open(undefined, null), { $, text, document } = page;
  await until("live", () => /^Live/.test(page.status()));
  $("#page .row").click();
  assert.match(text(".drawer"), /Lens set this on /);
  const was = $("#b-budget").value;
  press(page, "Save");
  await until("the person's", () => /is your own number now/.test(text(".drawer .done")) && /Your own number, every month/.test(text(".drawer")));
  assert.equal($("#b-budget").value, was);
  type(page, "#b-budget", "1");
  await until("over", () => !!$(".alert.over"));
  press(page, "Close");
  press(page, "Change budget");
  assert.equal(document.activeElement, $("#b-budget"));
  press(page, "Close");
  assert.equal(document.activeElement.textContent, "Change budget");
  assert.deepEqual(page.errors, []);
});

test("it says so when an answer isn't saved", async () => {
  const { lens, open } = await live((log) => writeFileSync(log("s-1"), spend("s-1", "falcon", 8)));
  const page = await open();
  await until("live", () => /^Live/.test(page.status()));
  await page.go("budgets");
  page.$(".row").click();
  lens.kill("SIGKILL");
  await until("lost", () => /^Not live/.test(page.status()));
  type(page, "#b-budget", "10");
  await until("the problem", () => /^That wasn't saved\./.test(page.text(".drawer .problem")));
  assert.equal(page.$("#b-budget").value, "");
});
});
