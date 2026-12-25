//! Builds each view's answer, scope and rows.

use crate::data::{day_label, Data, BUCKETS, NOT_COUNTED};
use crate::fixture::{Request, Session, COMPONENTS, PARTS};
use crate::*;

/// A view's answer line, scope chips and rows.
pub(crate) type Content = (String, String, Vec<Row>);

pub(crate) fn content(page: &Page, all: &Data, count: bool, width: u16, rt: &Runtime) -> Content {
    let bar_width = usize::from(width.saturating_sub(30).min(34));
    match page.view {
        View::Inventory
        | View::Component(..)
        | View::Placement(_)
        | View::Observation(..)
        | View::Signal(..)
        | View::Change(..)
        | View::Apply(..) => {
            // Their copies and observations are fixture data, so on local
            // data they read the fixture's sessions, not real ones.
            if all.local() {
                let fixture = crate::fixture::sessions();
                synthetic(components::rows(page, &fixture, rt), all)
            } else {
                components::rows(page, all, rt)
            }
        }
        View::Home => home(all, count),
        View::Headroom => headroom(all),
        View::Help => help(all.local()),
        View::Week => week(all, count, bar_width),
        View::Find => find(&page.filter, all, count, width),
        View::Day(day) => day_sessions(day, all, count, width),
        View::Session(id) => session(id, &all[id], bar_width, width, all.local(), false),
        View::Tokens(id) => tokens(&all[id], width, all.local(), false),
        View::History => history(&page.filter, all, rt, width),
        View::HistorySession(id) | View::HistoryTokens(id) => match rt.past() {
            Some(past) if matches!(page.view, View::HistorySession(_)) => {
                session(id, &past[id], bar_width, width, all.local(), true)
            }
            Some(past) => tokens(&past[id], width, all.local(), true),
            None => history(&page.filter, all, rt, width),
        },
    }
}

/// Cells a History row's fixed columns take: the row marker (3), date (6),
/// agent (6), requests (5), dollars (8), the gaps between them (4) and the
/// partial flag " ≥" (2). The name gets the rest.
const HISTORY_FIXED: usize = 3 + 6 + 6 + 5 + 8 + 4 + 2;

/// The name column at a list width: 14 cells in the 48-cell pane at 80
/// columns.
pub(crate) fn history_name_width(width: u16) -> usize {
    usize::from(width).saturating_sub(HISTORY_FIXED).max(4)
}

/// The History column header, aligned with its rows.
pub(crate) fn history_header(width: u16) -> String {
    let name = history_name_width(width);
    format!(
        "{:<6} {:<6} {:<name$} {:>5} {:>8}",
        "DATE", "AGENT", "SESSION", "REQ", "USD"
    )
}

/// The start of `text` that fits `max` cells, ending in "…" when cut.
fn cut(text: &str, max: usize) -> String {
    if cells(text) <= max {
        text.to_string()
    } else {
        format!("{}…", clip(text, max.saturating_sub(1)))
    }
}

/// History: every session found, newest first, filtered by what was typed
/// with Find's matcher. While the local read runs it says how far it got
/// and lists no session.
fn history(filter: &str, all: &Data, rt: &Runtime, width: u16) -> Content {
    let chip = if all.local() {
        "local logs"
    } else {
        "synthetic"
    };
    let Some(past) = rt.past() else {
        let (read, found) = match &rt.history {
            Past::Reading(read, found) => (*read, *found),
            Past::Failed(why) => {
                return (
                    "History couldn't finish reading local logs".into(),
                    format!("{chip} | Reading stopped"),
                    vec![
                        line(format!("Reading stopped: {why}")),
                        line("The dashboard's last 28 days aren't affected."),
                        line("To see the full error: vettd-lens-preview --json --history"),
                    ],
                );
            }
            Past::Ready(_) => unreachable!("past() is Some once ready"),
        };
        // Until the first files are found there is nothing to count, and
        // "0 of 0" reads as if there were no logs at all.
        if found == 0 {
            return (
                "History is still reading local logs".into(),
                format!("{chip} | Finding log files"),
                vec![line("Finding log files…".to_string())],
            );
        }
        return (
            "History is still reading local logs".into(),
            format!("{chip} | Reading {read} of {found} files"),
            vec![line(format!(
                "Reading log files: {read} of {found} read so far"
            ))],
        );
    };
    let needle = filter.to_ascii_lowercase();
    let matches = |text: &str| text.to_ascii_lowercase().contains(&needle);
    let name = history_name_width(width);
    let rows: Vec<Row> = past
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            matches(s.name)
                || matches(s.workspace)
                || matches(s.agent)
                || matches(&day_label(s.day))
        })
        .map(|(id, s)| {
            let dollars = if s.requests.iter().all(|r| !r.priced()) {
                "unpriced".to_string()
            } else {
                usd(s.cents())
            };
            // "unpriced" is a flag, not an amount, so it isn't bold.
            let figure = (dollars != "unpriced").then_some(Emphasis::Figure);
            Cells::default()
                .add(pad(&day_label(s.day), 6), Some(Emphasis::Secondary))
                .add(" ", None)
                .add(format!("{:<6}", s.agent), Some(Emphasis::Secondary))
                .add(format!(" {} ", pad(&cut(s.name, name), name)), None)
                .add(format!("{:>5}", s.requests.len()), Some(Emphasis::Figure))
                .add(" ", None)
                .add(format!("{dollars:>8}"), figure)
                // A floor: partial input, or some requests with no rate.
                .add(
                    if s.incomplete || (figure.is_some() && !comparable(s, false)) {
                        " ≥"
                    } else {
                        ""
                    },
                    None,
                )
                .link(
                    View::HistorySession(id),
                    "Open session over all its requests",
                )
        })
        .collect();
    let title = if filter.is_empty() {
        // Older logs are read only here, so Home can't have said it.
        let skipped: usize = past.folders.iter().map(|f| f.skipped.total()).sum();
        let missed = match skipped {
            0 => String::new(),
            n => format!("; {} not fully read", plural(n, "log file")),
        };
        // Each session's own dollars say when they leave requests out.
        let copies: usize = past.folders.iter().map(|f| f.copies()).sum();
        let copied = match copies {
            0 => String::new(),
            n => format!("; {} not counted, may be copies", plural(n, "request")),
        };
        format!(
            "{}, newest first{missed}{copied}",
            plural(past.len(), "session")
        )
    } else {
        format!(
            "{} of {} sessions match \"{filter}\"",
            rows.len(),
            past.len()
        )
    };
    let scope = format!(
        "{chip} | All sessions | {} USD | Filter: {filter}_",
        all.dollars()
    );
    if rows.is_empty() {
        // An empty filter matches everything, so no rows means no logs.
        let empty = if filter.is_empty() {
            "No sessions in the logs on this machine".to_string()
        } else {
            format!("No session matches \"{filter}\"")
        };
        return (title, scope, vec![line(empty)]);
    }
    (title, scope, rows)
}

/// On local data the inventory and everything it opens stays fixture
/// data: no log records configured copies. The scope chips say so.
fn synthetic((title, scope, rows): Content, all: &Data) -> Content {
    if all.local() {
        (title, format!("synthetic | {scope}"), rows)
    } else {
        (title, scope, rows)
    }
}

/// The keys. Local data has no inventory, so its keys aren't listed there.
fn help(local: bool) -> Content {
    (
        "Keyboard shortcuts".into(),
        "Esc returns to your previous selection and scope".into(),
        [
            "↑ / ↓   Move selection; preview updates",
            "PgUp/Dn Scroll by a screen",
            "Home/End First or last row (g / G too)",
            "← / →   Home: choose a day's bar",
            "1–7     Home, Week: open that day",
            "Enter   Inspect the selected object",
            "Esc     Back to previous scope",
            "p       Widen a one-day scope to the week",
            "i       Component inventory",
            "Tab     Inventory: cycle type",
            "w a e   Inventory: workspace, agent, evidence",
            "x       Inventory: clear filters",
            "/       Find a day, session or component",
            "h       History: all sessions, newest first",
            "c       Toggle priced USD and requests",
            "q       Quit (Ctrl+C also works in search)",
        ]
        .into_iter()
        .filter(|key| !(local && key.to_ascii_lowercase().contains("inventory")))
        .map(|key| {
            if local && key.starts_with("/ ") {
                "/       Find a day or session"
            } else {
                key
            }
        })
        .map(line)
        .collect(),
    )
}

fn week(all: &Data, count: bool, bar_width: usize) -> Content {
    let days: Vec<_> = all
        .days
        .iter()
        .map(|&day| {
            let sessions: Vec<_> = all.iter().filter(|s| s.day == day).collect();
            let value = total(sessions.iter().copied(), count);
            // A day with unpriced requests is a floor in dollars.
            let partial = sessions.iter().any(|s| !comparable(s, count));
            let unpriced = !count && !sessions.is_empty() && !any_priced(sessions.iter().copied());
            (day, value, sessions.len(), partial, unpriced)
        })
        .collect();
    let peak = days.iter().map(|day| day.1).max().unwrap_or(1);
    let with_input = days.iter().filter(|d| d.2 > 0).count();
    let unknown = !count && with_input > 0 && days.iter().all(|d| d.2 == 0 || d.4);
    // Saturates: only damaged logs come near u32 cents ($42.9M) in a week.
    let sum: u32 = days.iter().map(|d| d.1).fold(0, u32::saturating_add);
    // An answer, not a label: how many days had input and what they add to.
    let answer = format!(
        "{with_input} of {} days had input · {}{}",
        days.len(),
        if unknown {
            "unpriced".into()
        } else {
            units(sum, count)
        },
        if count {
            String::new()
        } else {
            format!(" {}", all.dollars())
        }
    );
    let rows = days
        .into_iter()
        .map(|(day, value, n, partial, unpriced)| {
            let label = if n == 0 {
                "No input".into()
            } else if unpriced {
                "unpriced".into()
            } else if count {
                value.to_string()
            } else {
                usd(value)
            };
            Cells::default()
                .add(format!("{:<6}  ", day_label(day)), None)
                .add(format!("{label:>8}"), (n > 0).then_some(Emphasis::Figure))
                .add(
                    format!(
                        "  {}{}",
                        bar(value, peak, bar_width),
                        if partial { "  partial" } else { "" }
                    ),
                    None,
                )
                .link(View::Day(day), "See contributing sessions")
        })
        .collect();
    (
        answer,
        format!(
            "{} | All workspaces | {} per day",
            all.period(),
            all.unit(count)
        ),
        rows,
    )
}

/// Find: with a search, matching days, then sessions, then components,
/// each group under a divider with its count. With no search, components
/// only, as before sessions and days could be found. Components are
/// synthetic, so on local data Find has days and sessions only.
fn find(filter: &str, all: &Data, count: bool, width: u16) -> Content {
    let needle = filter.to_ascii_lowercase();
    let matches = |text: &str| text.to_ascii_lowercase().contains(&needle);
    let components: Vec<Row> = COMPONENTS
        .iter()
        .enumerate()
        .filter(|_| !all.local())
        .map(|(i, c)| (i, format!("{} {}", c.kind, c.name)))
        .filter(|(_, name)| matches(name))
        .map(|(i, name)| {
            link(
                name,
                View::Component(i, Scope::WEEK),
                "Inspect copies and use this week",
            )
        })
        .collect();
    let (title, period) = if all.local() {
        ("Find a day or session", all.period())
    } else {
        ("Find a day, session or component", Scope::WEEK.period())
    };
    let (title, scope) = (title.to_string(), format!("{period} | Search: {filter}_"));
    if filter.is_empty() && all.local() {
        return (title, scope, vec![line("Type a day or a session's name")]);
    }
    if filter.is_empty() {
        return (title, scope, components);
    }
    let days: Vec<Row> = all
        .days
        .iter()
        .copied()
        .filter(|&day| matches(&day_label(day)))
        .map(|day| {
            let sessions: Vec<_> = all.iter().filter(|s| s.day == day).collect();
            let label = if sessions.is_empty() {
                "No input".into()
            } else {
                units(total(sessions.iter().copied(), count), count)
            };
            link(
                format!(
                    "{:<6}  {label:>8}  {}",
                    day_label(day),
                    plural(sessions.len(), "session")
                ),
                View::Day(day),
                "See contributing sessions",
            )
        })
        .collect();
    let mut found: Vec<_> = all
        .iter()
        .enumerate()
        .filter(|(_, s)| matches(s.name) || matches(s.workspace))
        .collect();
    found.sort_by_key(|(_, s)| (s.day, std::cmp::Reverse(measure(s, count))));
    // The Day row layout, " ≥" included, after a 7-cell day column, sized
    // to what matched.
    let room = usize::from(width).saturating_sub(3 + 34 + 2 + 7);
    let ws = found
        .iter()
        .map(|(_, s)| cells(s.workspace))
        .max()
        .unwrap_or(0)
        .clamp(4, room.max(4));
    let sessions: Vec<Row> = found
        .into_iter()
        .map(|(id, s)| {
            let row = session_row(id, s, count, ws);
            let prefix = format!("{} ", pad(&day_label(s.day), 6));
            let shift = prefix.chars().count();
            Row {
                text: format!("{prefix}{}", row.text),
                spans: row
                    .spans
                    .into_iter()
                    .map(|(at, e)| (at.start + shift..at.end + shift, e))
                    .collect(),
                ..row
            }
        })
        .collect();
    let mut rows = Vec::new();
    for (name, group) in [
        ("Days", days),
        ("Sessions", sessions),
        ("Components", components),
    ] {
        if !group.is_empty() {
            rows.push(line(format!("── {name} ({})", group.len())));
            rows.extend(group);
        }
    }
    (title, scope, rows)
}

/// The workspace column for one day: its longest name, clamped so the
/// fixed columns still fit `width` (the list width). Shorter days keep the
/// narrow column, so the default corpus renders as before.
pub(crate) fn day_ws_width(day: u32, all: &[Session], width: u16) -> usize {
    // Row marker (3) plus name, agent and total with their separators (34),
    // plus the " ≥" a partial session ends with (2), so it is never cut.
    let room = usize::from(width).saturating_sub(3 + 34 + 2);
    let longest = all
        .iter()
        .filter(|s| s.day == day)
        .map(|s| cells(s.workspace))
        .max()
        .unwrap_or(0);
    longest.clamp(4, room.max(4))
}

/// The Day column header, aligned with the rows `day_sessions` builds.
pub(crate) fn day_header(day: u32, all: &[Session], width: u16) -> String {
    let ws = day_ws_width(day, all, width);
    format!(
        "{:<16} {:<ws$} {:<7} {:>8}",
        "SESSION", "WS", "AGENT", "TOTAL"
    )
}

fn day_sessions(day: u32, all: &Data, count: bool, width: u16) -> Content {
    let ws = day_ws_width(day, all, width);
    let mut sessions: Vec<_> = all
        .iter()
        .enumerate()
        .filter(|(_, s)| s.day == day)
        .collect();
    sessions.sort_by_key(|(_, s)| std::cmp::Reverse(measure(s, count)));
    let total: u32 = total(sessions.iter().map(|(_, s)| *s), count);
    let prior: Vec<_> = all.iter().filter(|s| s.day + 1 == day).collect();
    // Partial as Week means it: incomplete input or, in USD, a request
    // with no rate. Either way the day's total is a floor.
    let partial = sessions.iter().any(|(_, s)| !comparable(s, count));
    // A partial day is never compared, so its comparison chip explains the
    // "≥" its rows end in instead. The title has no room for that at 80 columns.
    let comparison = if partial {
        // The title says "≥ partial"; this says what "≥" means, short enough
        // to show whole beside an API-equivalent total at 80 columns.
        "≥ means at least".into()
    } else if sessions.is_empty()
        || prior.is_empty()
        || prior.iter().any(|s| !comparable(s, count))
        || sessions.iter().any(|(_, s)| !comparable(s, count))
    {
        // Short, so "All workspaces" and a four-figure total still fit
        // at 80 columns.
        "No comparison".into()
    } else {
        // One chip, short enough to fit whole beside "All workspaces" and a
        // three-figure total at 80 columns. Week shows the prior day's total.
        let previous = crate::total(prior.iter().copied(), count);
        format!(
            "{}{} vs prior day",
            if total >= previous { "+" } else { "-" },
            units(total.abs_diff(previous), count)
        )
    };
    let label = day_label(day);
    (
        // Partial rows end in "≥" (at least); the scope chip says what it means.
        if partial {
            format!("{label} sessions  ·  ≥ partial")
        } else {
            format!("{label} sessions")
        },
        format!(
            "{label}{} | All workspaces | {}{} | {comparison}",
            all.zone(),
            units(total, count),
            if count || !all.local() {
                ""
            } else {
                " API-equivalent"
            }
        ),
        sessions
            .into_iter()
            .map(|(id, s)| session_row(id, s, count, ws))
            .collect(),
    )
}

/// A History session covers all its requests, so its scope says so rather
/// than name one day of the period.
fn session_scope(s: &Session, local: bool, past: bool) -> String {
    format!(
        "{}{}{} | Workspace {} | {} | {}",
        if past { "All requests | Started " } else { "" },
        day_label(s.day),
        if local { "" } else { " UTC" },
        s.workspace,
        s.agent,
        cost_label(s, local)
    )
}

fn incomplete_rows(s: &Session) -> Vec<Row> {
    if s.incomplete {
        vec![line("Input incomplete")]
    } else {
        Vec::new()
    }
}

/// "worker / model", with the model shortened so the row, plus `reserved`
/// columns after it, fits `room`. The model keeps at least one character.
fn worker_model(worker: &str, model: &str, reserved: usize, room: usize) -> String {
    let model_room = room.saturating_sub(cells(worker) + 3 + reserved).max(1);
    format!("{worker} / {}", shorten(model, model_room))
}

/// Requests grouped by worker and model, in the order they first appear.
/// A local session can hold thousands of requests; the fixture's groups
/// each hold one, so its rows are unchanged.
fn groups(s: &Session) -> Vec<(&'static str, &'static str, Vec<&Request>)> {
    let mut groups: Vec<(&'static str, &'static str, Vec<&Request>)> = Vec::new();
    for r in &s.requests {
        match groups
            .iter_mut()
            .find(|g| g.0 == r.worker && g.1 == r.model)
        {
            Some(g) => g.2.push(r),
            None => groups.push((r.worker, r.model, vec![r])),
        }
    }
    groups
}

fn tokens(s: &Session, width: u16, local: bool, past: bool) -> Content {
    let room = usize::from(width).saturating_sub(3);
    let mut rows = incomplete_rows(s);
    // The rates in force when the session's day ended.
    let day_end = (i64::from(s.day) + 1) * 86_400 - 1;
    for (worker, model, requests) in groups(s) {
        let many = if requests.len() == 1 {
            String::new()
        } else {
            format!(" ({} requests)", requests.len())
        };
        let reserved = cells(&many);
        rows.push(line(format!(
            "{}{many}",
            worker_model(worker, model, reserved, room)
        )));
        rows.extend(PARTS.iter().enumerate().map(|(i, part)| {
            let tokens: u64 = requests.iter().map(|r| u64::from(r.tokens[i])).sum();
            Cells::default()
                .add(format!("{part:<14} "), None)
                .add(format!("{tokens:>8}"), Some(Emphasis::Figure))
                .add(" tokens", None)
                .line()
        }));
        if local {
            rows.push(line(match crate::pricing::lookup(model, day_end) {
                Some(rate) => format!("Rates checked {} at {}", rate.checked, rate.source),
                None => "No published rate: unpriced".into(),
            }));
        }
    }
    if local {
        rows.extend(source_rows(s));
    }
    (
        format!("{} / token and cache detail", s.name),
        session_scope(s, local, past),
        rows,
    )
}

/// Where this session's context came from, estimated, with the method
/// and what the estimate leaves out.
fn source_rows(s: &Session) -> Vec<Row> {
    let mut rows = vec![line("── Where tokens came from (estimated) ──")];
    let total: u64 = s.sources.iter().sum();
    if total == 0 {
        rows.push(line("No context growth to split"));
    }
    for (name, &tokens) in BUCKETS.iter().zip(&s.sources) {
        if tokens > 0 {
            rows.push(line(format!(
                "{name:<20} {:>8} tokens  {:>3}% estimated",
                tokens,
                tokens * 100 / total.max(1)
            )));
        }
    }
    rows.extend([
        line("Method: each request's context growth"),
        line("split across the blocks added since the"),
        line("previous request, by their characters."),
        line(format!("Not counted (unverified): {NOT_COUNTED}")),
    ]);
    rows
}

/// Cost by part (only when something is priced) and by worker and model.
fn cost_rows(s: &Session, bar_width: usize, width: u16) -> Vec<Row> {
    let room = usize::from(width).saturating_sub(3);
    let mut rows = Vec::new();
    let parts: [u32; 4] = std::array::from_fn(|i| {
        s.requests
            .iter()
            .map(|r| r.cents_exact()[i])
            .sum::<f64>()
            .round() as u32
    });
    if priced(s) > 0 {
        rows.extend(PARTS.iter().zip(parts).map(|(part, cost)| {
            Cells::default()
                .add(format!("{part:<13} "), None)
                .add(format!("{:>7}", usd(cost)), Some(Emphasis::Figure))
                .add(format!("  {}", bar(cost, s.cents(), bar_width)), None)
                .line()
        }));
    }
    rows.extend(groups(s).into_iter().map(|(worker, model, requests)| {
        let unpriced = requests.iter().filter(|r| !r.priced()).count();
        let cents: f64 = requests.iter().flat_map(|r| r.cents_exact()).sum();
        // The amount is a figure; "unpriced" is a flag, so it isn't bold.
        let (amount, note) = match unpriced {
            0 => (usd(cents.round() as u32), String::new()),
            n if n == requests.len() => (String::new(), "unpriced".to_string()),
            n => (usd(cents.round() as u32), format!(" + {n} unpriced")),
        };
        let cost = format!("{amount}{note}");
        Cells::default()
            .add(
                format!("{}   ", worker_model(worker, model, 3 + cells(&cost), room)),
                None,
            )
            .add(&amount, (!amount.is_empty()).then_some(Emphasis::Figure))
            .add(&note, None)
            .line()
    }));
    rows
}

/// Skills and MCP servers a local session used, from its logs. They name
/// what ran, not a configured copy, so they open nothing.
fn used_rows(s: &Session) -> Vec<Row> {
    let mut rows = vec![line("── Skills and MCP used ──")];
    if s.used.is_empty() {
        rows.push(line("None recorded"));
    }
    rows.extend(s.used.iter().map(|u| {
        let copy = if u.kind == "skill" {
            format!(" copy {}", u.copy)
        } else {
            String::new()
        };
        line(format!(
            "{:<5} {} x{}{copy}{}",
            u.kind,
            pad(&shorten(u.name, 16), 16),
            u.count,
            if u.estimated { " (estimated)" } else { "" }
        ))
    }));
    rows
}

fn session(
    id: usize,
    s: &Session,
    bar_width: usize,
    width: u16,
    local: bool,
    past: bool,
) -> Content {
    let mut rows = incomplete_rows(s);
    rows.extend(cost_rows(s, bar_width, width));
    rows.push(link(
        "Token and cache detail",
        if past {
            View::HistoryTokens(id)
        } else {
            View::Tokens(id)
        },
        "See token counts by model and worker",
    ));
    if local {
        rows.extend(used_rows(s));
    } else {
        rows.push(line("── Components observed ──"));
        rows.extend(s.observed.iter().map(|u| {
            let c = &COMPONENTS[u.component];
            link(
                format!(
                    "{:<5} {:<13} {:<4} x{}",
                    c.kind,
                    c.name,
                    u.version.unwrap_or("?"),
                    u.count
                ),
                View::Component(u.component, Scope::of(s)),
                "Inspect component in this session's scope",
            )
        }));
    }
    (
        format!("{} / cost components", s.name),
        session_scope(s, local, past),
        rows,
    )
}
