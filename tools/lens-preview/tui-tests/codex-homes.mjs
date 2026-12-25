// Makes up Codex homes the way Codex writes its logs, and knows which requests
// were really made, so a count can be held against the truth. What it copies
// from Codex (openai/codex, releases 0.130 to 0.180, codex-rs):
// - core/src/agent/control/spawn.rs: a subagent starts afresh, or with a copy
//   of all or the last turns of its parent's log, written at once
// - core/src/guardian: from 0.158 on a reviewer is handed the state of the one
//   before it (older ones that were forked left no log)
// - thread-store/src/local/rollout_migration.rs: a subagent's log is rewritten,
//   whole or from its last compaction on with one time on every line, and a
//   thread's without the turns it was rolled back from
// - thread-store/src/local/revert_thread.rs, and forks that name the older
//   history instead of copying it
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// 0.136 gives a subagent started afresh its parent as `forked_from_id` too.
// The records of requests begin between 0.152 and 0.154.
const VERSION = { old: "0.130.0", odd: "0.136.0", mid: "0.150.0", new: "0.170.0" };
const none = [0, 0, 0];
const usage = ([input, cached, output]) => ({ input_tokens: input, cached_input_tokens: cached, cache_write_input_tokens: 0, output_tokens: output, reasoning_output_tokens: 0, total_tokens: input + output });

/** Writes one home into `dir`. Returns the requests that some log there still
 * shows, by "fresh,cached,0,output", and for each whether its own log has it. */
export function makeHome(dir, seed) {
  let state = seed * 2654435761 >>> 0;
  const random = () => { state = (state + 0x6d2b79f5) >>> 0; let t = state; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32; };
  const int = (a, b) => a + Math.floor(random() * (b - a + 1)), chance = (p) => random() < p, pick = (list) => list[int(0, list.length - 1)];
  let clock = Date.UTC(2026, 6, 1, 9), made = 0;
  const wait = (least, most) => { clock += int(least, most); };
  const uuid = () => { const n = String(++made).padStart(12, "0"); return `${n.slice(4)}-0000-4000-8000-${n}`; };
  const logs = [], sizes = new Set();

  const add = (log, type, payload, more = {}) => log.lines.push({ at: clock, type, payload, ...more });
  const count = (log, last, total, request) => add(log, "event_msg", { type: "token_count", info: { total_token_usage: usage(total), last_token_usage: usage(last) }, rate_limits: log.limits && { primary: { used_percent: int(0, 99), window_minutes: 300, resets_at: 1782900000 + int(0, 99999) }, secondary: null } }, { request, last, total });
  const begin = (era, header, file = "") => {
    const log = { id: uuid(), era, born: era, header, file, start: clock, lines: [], total: none, last: none, limits: chance(0.7), turns: 0 };
    log.lines.push({ at: clock, type: "session_meta", head: true });
    logs.push(log);
    return log;
  };
  /** One turn of `n` requests. */
  const turn = (log, n, quick) => {
    log.turns++;
    add(log, "event_msg", { type: "task_started", turn_id: `${log.id}-${log.turns}` }, { turn: true });
    add(log, "turn_context", { model: pick(["gpt-5.5", "gpt-5.4"]), turn_id: `${log.id}-${log.turns}` });
    for (let i = 0; i < n; i++) {
      wait(quick ? 150 : 1500, quick ? 900 : 40000);
      // Sometimes as large as its parent's first request.
      const twin = log.era !== "old" && !log.first && log.limits && log.twin?.limits && chance(0.3) && log.twin.first;
      let size = twin;
      while (!size || (!twin && sizes.has(String(size)))) { const input = int(3000, 240000); size = [input, int(0, input), int(5, 4000)]; }
      sizes.add(String(size));
      log.first ??= size;
      const request = { size, log };
      log.last = size;
      log.total = log.total.map((t, k) => t + size[k]);
      if (log.era === "new") add(log, "token_usage_record", { response_id: `resp-${++made}`, usage: usage(size), thread_token_usage: usage(log.total) }, { request });
      count(log, log.last, log.total, request);
      // The same total again, as after a usage limit.
      log.request = request;
      if (chance(0.1)) count(log, log.last, log.total, null);
      if (chance(0.08)) {
        add(log, "compacted", { message: "", replacement_history: [], window_number: 1 }, { compacted: true });
        count(log, none, log.total, null);
      }
    }
    add(log, "event_msg", { type: "task_complete" });
  };
  /** Copies events of `from` into `log`, all of them or its last turns. */
  const copy = (log, from, turns, records) => {
    let start = 0;
    if (turns) { const at = from.lines.flatMap((l, i) => l.turn ? [i] : []); start = at.length > turns ? at[at.length - turns] : 0; }
    for (const l of from.lines.slice(start)) if (["session_meta", "event_msg", "turn_context", "compacted", records && "token_usage_record"].includes(l.type)) log.lines.push({ ...l, at: clock, head: false, meta: l.head ? from : l.meta, copied: true });
    const seen = log.lines.some((l) => l.copied && l.payload?.type === "token_count");
    if (seen) { log.total = from.total; log.last = from.last; log.request = from.request; }
    return start === 0;
  };
  const child = (parent, more) => ({ parent_thread_id: parent.id, source: { subagent: { other: "stand-in" } }, ...more });

  for (let m = int(1, 3); m > 0; m--) {
    let main = begin(pick(["old", "odd", "mid", "mid", "mid", "new"]), { source: "cli" }), reviewer = null;
    main.paged = main.era === "new" ? chance(0.7) : main.era === "mid" && chance(0.4);
    const family = [main];
    for (let step = int(2, 7); step > 0; step--) {
      wait(2000, 90000);
      const kind = random(), old = main.era === "old", odd = main.era === "odd", now = main.era === "new";
      const work = (log, most = 3) => { family.push(log); for (let t = int(0, 2); t > 0; t--) { turn(log, int(1, most), chance(0.4)); wait(100, 9000); } };
      if (kind < 0.35) turn(main, int(1, 3));
      else if (kind < 0.55) { const log = begin(main.era, child(main, odd && { forked_from_id: main.id })); log.twin = !odd && main; work(log); }
      else if (kind < 0.7) {
        // From 0.145 on a subagent's copy has no token counts.
        const turns = chance(0.5) ? int(1, 2) : 0, log = begin(main.era, {});
        const whole = main.paged || now || copy(log, main, turns);
        log.header = child(main, !old || whole ? { forked_from_id: main.id } : {});
        wait(300, 3000); work(log);
      } else if (kind < 0.85 && !old) {
        const log = begin(main.era, child(main));
        if (reviewer && now && reviewer.era === main.era) {
            add(log, "compacted", { message: "", replacement_history: [], window_number: 0 });
            add(log, "world_state", { state: {} });
            add(log, "turn_context", { model: "gpt-5.5" });
            const last = reviewer.lines.findLast((l) => l.request);
            if (last) { log.limits = false; count(log, reviewer.last, reviewer.total, last.request); log.lines.at(-1).copied = true; log.total = reviewer.total; log.last = reviewer.last; }
            log.header = child(main, { history_mode: "paginated", subagent_history_start_ordinal: log.lines.length });
        }
        wait(200, 3000); work(log, 2);
        reviewer = log;
      } else if (kind < 0.93) {
        // A person's fork: a copy, or the name of where the history is kept.
        const based = main.paged, log = begin(main.era, { forked_from_id: main.id, source: "cli", ...(based && { history_base: { rollout_id: main.id, end_ordinal_exclusive: 9 } }) });
        if (based) { log.total = main.total; log.last = main.last; if (main.first && chance(0.4)) { wait(100, 900); count(log, log.last, log.total, main.request); log.lines.at(-1).copied = true; } } else copy(log, main, 0, true);
        log.paged = based;
        wait(300, 3000); work(log);
      } else {
        // A newer Codex goes on with some of them, a week later.
        clock += 7 * 864e5;
        for (const log of family) { log.era = "new"; if (log !== main && chance(0.5)) turn(log, int(1, 2), chance(0.3)); }
      }
      if (main.paged && main.first && chance(0.12)) {
        // Taken back to an earlier turn, it goes on in a new file.
        const at = pick(main.lines.filter((l) => l.request && l.total && !l.copied)) ?? null;
        const log = begin(main.era, { source: "cli", history_base: { rollout_id: main.id, end_ordinal_exclusive: 9 } }, `_${uuid()}`);
        Object.assign(log, { id: main.id, paged: true, first: main.first }, at && { total: at.total, last: at.last, request: at.request });
        if (at && chance(0.4)) { wait(100, 900); count(log, log.last, log.total, log.request); log.lines.at(-1).copied = true; }
        family.push(main = log);
      }
    }
  }
  for (const log of logs) {
    if (!log.header.parent_thread_id && !log.paged && log.turns > 1 && chance(0.1)) {
      const from = log.lines.findLastIndex((l) => l.turn && !l.copied);
      if (from > 0) log.lines.length = from;
    }
    const subagent = log.header.parent_thread_id;
    if (!subagent || log.header.history_mode || !chance(0.5)) continue;
    const cut = log.lines.findLastIndex((l) => l.compacted);
    if (cut > 0) log.lines = [log.lines[0], ...log.lines.slice(cut).filter((l) => l.type !== "session_meta").map((l) => ({ ...l, at: log.start }))];
    log.header = { ...log.header, history_mode: "paginated", subagent_history_start_ordinal: log.lines.length };
  }

  const kept = logs.filter(() => !chance(0.15)), shown = new Map();
  for (const log of kept) {
    const time = new Date(log.start).toISOString(), folder = join(dir, "sessions", ...time.slice(0, 10).split("-"));
    mkdirSync(folder, { recursive: true });
    const meta = (l) => ({ id: l.id, timestamp: new Date(l.start - int(0, 3000)).toISOString(), cwd: "/stand-in", cli_version: VERSION[l.born], ...l.header });
    const text = log.lines.map((l) => JSON.stringify({ timestamp: new Date(l.at).toISOString(), type: l.type, payload: l.type === "session_meta" ? meta(l.head ? log : l.meta) : l.payload }) + "\n").join("");
    writeFileSync(join(folder, `rollout-${time.slice(0, 19).replaceAll(":", "-")}-${log.id}${log.file}.jsonl`), text);
    for (const l of log.lines) if (l.request) {
      const [input, cached, output] = l.request.size, key = [input - cached, cached, 0, output].join();
      const list = shown.get(key) ?? shown.set(key, new Map()).get(key);
      list.set(l.request, list.get(l.request) || l.request.log === log && !l.copied);
    }
  }
  return shown;
}
