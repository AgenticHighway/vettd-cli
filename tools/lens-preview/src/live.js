"use strict";
// Keeps the dashboard current while `--live` runs. It asks Lens for the
// figures that changed, works them into ROWS and EXPORT, and calls the page's
// own render(). Names from the logs reach the page only through esc().
(() => {
  const START = "vettd-lens-preview --live", ACTIVE = 300, ASK_LIMIT = 20000, LOOKED = 10;
  const now = () => Date.now() / 1000;

  // The key comes in the address Lens opened. It is kept for this tab, so a
  // reload works, and taken out of the address bar and the history.
  let key = "";
  const sent = location.hash.match(/^#key=([0-9a-f]{64})$/);
  try {
    if (sent) sessionStorage.setItem("lens-key", sent[1]);
    key = sessionStorage.getItem("lens-key") || "";
  } catch { key = sent ? sent[1] : ""; }
  if (sent) { key = sent[1]; history.replaceState(null, "", location.pathname); }
  // The address of a Lens started since, put into this tab, changes only what
  // is after the #, for which the browser loads nothing.
  addEventListener("hashchange", () => { if (/^#key=[0-9a-f]{64}$/.test(location.hash)) location.reload(); });

  // ---------- changing only what differs ----------
  const keyOf = n => n && n.nodeType === 1 ? n.dataset.key : undefined;
  const alike = (o, n) => !!o && o.nodeType === n.nodeType && o.nodeName === n.nodeName && (n.nodeType !== 1 || (o.id === n.id && o.className === n.className && keyOf(o) === keyOf(n)));
  function morph(host, html) {
    const t = document.createElement("template"); t.innerHTML = html;
    children(host, t.content);
  }
  function children(host, next) {
    const list = [...next.childNodes], stay = new Set(list.map(keyOf)), keyed = new Map();
    for (const o of [...host.childNodes]) {
      const k = keyOf(o); if (k === undefined) continue;
      if (stay.has(k)) keyed.set(k, o); else o.remove();
    }
    let at = host.firstChild;
    for (const n of list) {
      const k = keyOf(n);
      if (k !== undefined) {
        const o = keyed.get(k);
        // One row left its place: take that one out, not all those after it.
        if (o && at && o !== at && at.nextSibling === o) { host.append(at); at = o; }
        if (o && o !== at && alike(o, n)) { host.insertBefore(o, at); node(o, n); continue; }
      } else if (at && !alike(at, n) && alike(at.nextSibling, n)) {
        const gone = at; at = at.nextSibling; gone.remove();
      }
      if (alike(at, n)) { const o = at; at = at.nextSibling; node(o, n); }
      else host.insertBefore(n, at);
    }
    while (at) { const gone = at; at = at.nextSibling; gone.remove(); }
  }
  function node(o, n) {
    if (o.nodeType !== 1) { if (o.data !== n.data) o.data = n.data; return; }
    // drawCharts() fills these in and moves the label.
    if (o.matches(".chart .tip")) return;
    for (const a of n.attributes) if (o.getAttribute(a.name) !== a.value) o.setAttribute(a.name, a.value);
    if (o.matches(".chart svg")) return;
    // What the person unfolded stays so.
    for (const a of [...o.attributes]) if (!n.hasAttribute(a.name) && !(a.name === "open" && o.matches("details"))) o.removeAttribute(a.name);
    if (o.matches("[data-pick]")) o.checked = n.checked;
    // What was typed shows until it is saved; then what was saved does.
    if (o.matches("input[data-field]") && o !== document.activeElement && o.value !== n.value) o.value = n.value;
    children(o, n);
  }

  // What is at the top of the window stays there, whatever changed above it.
  let pointer = null;
  document.addEventListener("mousemove", e => { pointer = e; });
  function refresh() {
    const page = document.getElementById("page"), focused = document.activeElement;
    const box = page.getBoundingClientRect(), top = e => e.getBoundingClientRect().top;
    // The first thing under the status line, also behind an open session, and
    // all that it is in: a chart's bars, say, are drawn anew.
    let mark = null;
    for (let y = bar.getBoundingClientRect().bottom + 12; window.scrollY > 0 && !mark && y < window.innerHeight; y += 16) {
      mark = document.elementsFromPoint(box.left + box.width / 2, y).find(e => e !== page && page.contains(e));
    }
    const held = [];
    for (let e = mark; e && e !== page; e = e.parentElement) held.push([e, top(e)]);
    const plain = put;
    // Better a page that jumps once than one with old numbers on it.
    try { put = morph; render(); } catch { put = plain; render(); } finally { put = plain; }
    const still = held.find(([e]) => e.isConnected);
    if (still) window.scrollBy(0, top(still[0]) - still[1]);
    // What had the keyboard may be gone, as a dismissed warning is: go on from
    // the line that says so.
    const back = focused && !focused.isConnected ? page.querySelector("[data-takeback]") : focused;
    if (back && back !== document.activeElement) back.focus({ preventScroll: true });
    // The bar under the pointer was drawn anew: so is its label.
    const under = pointer && document.elementFromPoint(pointer.clientX, pointer.clientY);
    const svg = under && under.closest(".chart svg");
    if (svg && svg.onmousemove) svg.onmousemove(pointer);
  }

  redraw = refresh;

  // ---------- figures ----------
  let seen = 0, step = 0;
  /** Works in what Lens sent. False when it leaves out a session this page doesn't have. */
  function take(news) {
    const { history: list, last, ...head } = news.export;
    const had = new Map(ROWS.map(r => [r.key, r]));
    if (list.some(([k, , s]) => !s && !had.has(k))) return false;
    const open = state.open != null && ROWS[state.open] ? ROWS[state.open].key : null;
    DAYS = true;
    ROWS = list.map(([k, , s], i) => Object.assign(s ? row(s, i) : had.get(k), { i, key: k, last: last[i] }));
    // No session yet, with files still to read, isn't "no sessions".
    EXPORT = ROWS.length || !news.filling ? { ...head, history: true } : null;
    const at = open == null ? -1 : ROWS.findIndex(r => r.key === open);
    state.open = at < 0 ? null : at;
    return true;
  }

  // ---------- the status line ----------
  const style = document.createElement("style");
  style.textContent = `
html{overflow-anchor:none}
#live{position:sticky;top:8px;z-index:3;max-width:1180px;margin:0 auto 18px;display:flex;align-items:center;gap:6px 14px;min-height:46px;padding:6px 7px 6px 14px;background:var(--surface);border:1px solid var(--line);border-radius:10px;box-shadow:0 -10px 0 var(--bg);font-size:13.5px;color:var(--ink-2)}
#live b{display:inline-flex;align-items:center;gap:8px;font-weight:600;color:var(--ink);white-space:nowrap}
#live b i{width:9px;height:9px;border-radius:50%;background:var(--good);flex:none}
#live.busy b i{background:var(--warn)}
#live.off{background:var(--crit-soft);border-color:var(--crit)}
#live.off b i{background:var(--crit)}
#live .when{white-space:nowrap;font-variant-numeric:tabular-nums}
#live.off .when,#live.busy .when{white-space:normal}
#live .who{display:flex;align-items:center;gap:6px;min-width:0;flex:1;overflow-x:auto;scrollbar-width:none;white-space:nowrap}
#live .who>*{flex:none}
#live .who button{border:1px solid var(--line);background:var(--surface-2);border-radius:99px;padding:3px 10px;font-size:12.5px;font-variant-numeric:tabular-nums}
#live .who button span{display:inline-block;vertical-align:bottom}
#live .who .name{max-width:130px;overflow:hidden;text-overflow:ellipsis}
#live .who .ago{min-width:4.6em;text-align:left}
#live .who button:hover{border-color:var(--ink-3)}
#live [data-quit]{margin-left:auto;padding:4px 11px;font-size:13px}
@media (max-width:900px){#live{flex-wrap:wrap}#live .who{order:9;flex-basis:100%}}`;
  document.head.append(style);
  const bar = document.createElement("section");
  bar.id = "live"; bar.setAttribute("aria-label", "Live status");
  document.querySelector("main").prepend(bar);

  // reading, catching up, slow, live, or why it isn't: lost, quit, broken,
  // stranger.
  let mode = key ? "reading" : "stranger", filling = null, changed = null, why = "", heard = null;
  const title = document.title;
  const ago = t => { const s = Math.max(0, Math.round(now() - t)); return s < 5 ? "just now" : s < 60 ? `${s} s ago` : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? `${Math.floor(s / 3600)} h ago` : `on ${new Date(t * 1000).toLocaleDateString([], { month: "short", day: "numeric" })}`; };
  const clock = () => heard ? ` These numbers stopped at ${new Date(heard * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}.` : "";
  const again = ` Start it again with <span class="code">${START}</span>.`;
  const SAY = {
    reading: () => ["busy", "Reading your logs", filling && filling[1] ? `${num(filling[0])} of ${some(filling[1], "file")}, newest first. Totals are still growing.` : "Finding them."],
    catching: () => ["busy", "Catching up", "Looking for what changed while this page was in the background."],
    slow: () => ["busy", "Still looking", "Your logs are slow to answer, so these numbers may be behind."],
    live: () => ["", "Live", changed ? `Numbers last changed ${ago(changed)}` : "Waiting for a first session"],
    lost: () => ["off", "Not live", `Lens isn't answering.${clock()}${again}`],
    quit: () => ["off", "Not live", `Lens was quit.${clock()}${again}`],
    broken: () => ["off", "Not live", `Something went wrong in Lens (${esc(why)}).${clock()} Quit it here and start it again with <span class="code">${START}</span>.`],
    stranger: () => ["off", "Not live", `This tab isn't connected to a Lens that is running.${clock()} Close it and use the tab that <span class="code">${START}</span> opens.`],
  };
  function active() {
    const on = ROWS.filter(r => r.last && now() - r.last < ACTIVE).sort((x, y) => y.last - x.last);
    // The latest four, in an order that stays: a button mustn't move away
    // from under the pointer when another session makes a request.
    const four = on.slice(0, 4).sort((x, y) => x.key - y.key);
    if (!on.length) return "<span>No session active in the last 5 minutes</span>";
    return `<span>${num(on.length)} active now</span>` + four.map(r => `<button type="button" data-key="a${r.key}" data-open="${r.i}" title="Open this session"><span class="name">${esc(r.workspace)}</span> \u00b7 ${esc(r.agent)} \u00b7 <span class="ago">${ago(r.last)}</span></button>`).join("");
  }
  function status() {
    const [cls, name, text] = SAY[mode](), off = cls === "off";
    if (bar.className !== cls) bar.className = cls;
    morph(bar, `<b role="status"><i></i>${name}</b><span class="when">${text}</span>${mode === "live" ? `<span class="who">${active()}</span>` : ""}${off && mode !== "broken" ? "" : `<button type="button" class="btn" data-quit title="Stops Lens on this computer">Quit</button>`}`);
    document.title = off ? `(not live) ${title}` : title;
  }
  const set = to => { mode = to; status(); };

  // ---------- asking ----------
  const headers = { "X-Lens-Key": key };
  const sleep = ms => new Promise(done => setTimeout(done, ms));
  let asking = null;
  let since = 0;
  async function ask() {
    since = Date.now();
    asking = new AbortController();
    let late = setTimeout(() => asking.abort(), ASK_LIMIT);
    const back = mode === "live" || mode === "reading" ? "" : "&back=1";
    try {
      const res = await fetch(`/figures?seen=${seen}&step=${step}${back}`, { headers, signal: asking.signal, cache: "no-store" });
      if (res.status === 403) return null;
      if (!res.ok) throw new Error(res.status);
      // It answers. All the figures at once can take a while longer.
      clearTimeout(late); late = setTimeout(() => asking.abort(), 3 * ASK_LIMIT);
      return await res.json();
    } finally { clearTimeout(late); }
  }
  // A page in the background asks nothing, so Lens reads nothing for it.
  document.addEventListener("visibilitychange", () => { if (document.hidden && asking) asking.abort(); });
  const shown = () => new Promise(done => {
    const look = () => { if (!document.hidden) { document.removeEventListener("visibilitychange", look); done(); } };
    document.addEventListener("visibilitychange", look); look();
  });
  async function run() {
    let misses = 0;
    while (mode !== "stranger" && mode !== "quit") {
      if (document.hidden) { await shown(); if (mode === "live") set("catching"); }
      let news;
      try { news = await ask(); } catch {
        if (document.hidden || mode === "quit") continue;
        // Out of time counts double, unless the computer slept meanwhile.
        misses += asking.signal.aborted && Date.now() - since < 2 * ASK_LIMIT ? 2 : 1;
        if (misses > 1) set("lost");
        await sleep(misses > 1 ? 2000 : 300);
        continue;
      }
      if (!news) return set("stranger");
      misses = 0; heard = now();
      if (news.quit) return set("quit");
      const filled = FILLING && !news.filling && !!news.version;
      ({ step, filling, changed } = news);
      if (news.export && !take(news)) { seen = 0; continue; }
      if (news.export) seen = news.version;
      FILLING = !news.version || !!filling;
      if (news.export || filled) refresh();
      if (news.failed) { why = news.failed; return set("broken"); }
      set(FILLING ? "reading" : news.looked < LOOKED ? "live" : "slow");
    }
  }
  save = async change => {
    const res = await fetch("/budgets", { method: "POST", headers: { ...headers, "Content-Type": "application/json" }, body: JSON.stringify(change) });
    if (!res.ok) throw new Error(await res.text());
  };
  bar.addEventListener("click", async e => {
    if (!e.target.closest("[data-quit]")) return;
    try { const res = await fetch("/quit", { method: "POST", headers }); if (res.ok) set("quit"); } catch { set("lost"); }
  });
  setInterval(() => { if (!document.hidden && mode === "live") status(); }, 1000);
  status();
  run().catch(e => { why = e.message; set("broken"); });
})();
