//! Scope, views, pages and the row helpers every view builds from.

use crate::data::{day_label, period_label, Data};
use crate::fixture::Session;
use std::collections::BTreeSet;
use std::ops::Range;

/// The question a result answers: which workspace, agent and period.
/// It travels with the view so Back restores the earlier scope exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scope {
    pub(crate) ws: Option<&'static str>,
    pub(crate) agent: Option<&'static str>,
    pub(crate) from: u32,
    pub(crate) to: u32,
}

impl Scope {
    pub(crate) const WEEK: Scope = Scope {
        ws: None,
        agent: None,
        from: 12,
        to: 18,
    };

    pub(crate) fn of(s: &Session) -> Self {
        Self {
            ws: Some(s.workspace),
            agent: Some(s.agent),
            from: s.day,
            to: s.day,
        }
    }

    pub(crate) fn has(&self, s: &Session) -> bool {
        (self.from..=self.to).contains(&s.day)
            && self.ws.is_none_or(|w| w == s.workspace)
            && self.agent.is_none_or(|a| a == s.agent)
    }

    pub(crate) fn period(&self) -> String {
        if self.from == self.to {
            format!("{} UTC", day_label(self.from))
        } else {
            format!("{} UTC", period_label(self.from, self.to))
        }
    }

    pub(crate) fn label(&self) -> String {
        format!(
            "{} | {} | {}",
            self.ws
                .map_or("All workspaces".into(), |w| format!("Workspace {w}")),
            self.agent.unwrap_or("All agents"),
            self.period()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum View {
    Home,
    Headroom,
    Week,
    Find,
    Day(u32),
    Session(usize),
    Tokens(usize),
    /// Every session found, newest first, apart from the period.
    History,
    /// A History session and its token detail: the index is into
    /// History's own sessions, not the period's.
    HistorySession(usize),
    HistoryTokens(usize),
    Help,
    Inventory,
    Component(usize, Scope),
    Placement(usize),
    Observation(usize, usize),
    Signal(usize, &'static str, Scope),
    Change(usize, bool),
    Apply(usize, bool),
}

impl View {
    /// Views whose numbers follow the unit toggle. Only these offer `c`.
    pub(crate) fn measured(self) -> bool {
        matches!(
            self,
            View::Home
                | View::Week
                | View::Day(_)
                | View::Session(_)
                | View::Tokens(_)
                | View::HistorySession(_)
                | View::HistoryTokens(_)
        )
    }

    /// The explicit, reversible widening from one day to the whole period.
    pub(crate) fn widened(self) -> Option<View> {
        match self {
            View::Component(c, s) if s.from == s.to => Some(View::Component(c, s.wide())),
            View::Signal(c, n, s) if s.from == s.to => Some(View::Signal(c, n, s.wide())),
            _ => None,
        }
    }
}

impl Scope {
    pub(crate) fn wide(self) -> Self {
        Self {
            from: Scope::WEEK.from,
            to: Scope::WEEK.to,
            ..self
        }
    }
}

pub(crate) struct Page {
    pub(crate) view: View,
    pub(crate) selected: usize,
    pub(crate) top: usize,
    pub(crate) filter: String,
    /// Inventory filters: type, workspace, agent, evidence (0 = all).
    pub(crate) filters: [usize; 4],
    /// Whether the viewport follows the selection. Scrolling past the first
    /// or last selectable row, or on a view with none, turns it off so rows
    /// without actions stay reachable.
    pub(crate) follow: bool,
    /// Home only: the daily bar chosen with ←/→. While set, Enter opens that
    /// day instead of the selected finding.
    pub(crate) day: Option<u32>,
}

impl Page {
    pub(crate) fn new(view: View) -> Self {
        Self {
            view,
            selected: 0,
            top: 0,
            filter: String::new(),
            filters: [0; 4],
            follow: true,
            day: None,
        }
    }
}

/// Process-local simulation state, independent of the fixture and history.
#[derive(Default)]
pub(crate) struct Runtime {
    pub(crate) disabled: BTreeSet<usize>,
    pub(crate) notice: Option<(usize, String)>,
    /// History's sessions, kept apart from the dashboard's `Data`.
    pub(crate) history: Past,
}

impl Runtime {
    pub(crate) fn past(&self) -> Option<&Data> {
        match &self.history {
            Past::Ready(data) => Some(data),
            Past::Reading(..) | Past::Failed(_) => None,
        }
    }

    /// The session a session or token view shows, from the set its view
    /// names.
    pub(crate) fn session<'a>(&'a self, view: View, all: &'a Data) -> Option<&'a Session> {
        match view {
            View::Session(id) | View::Tokens(id) => all.get(id),
            View::HistorySession(id) | View::HistoryTokens(id) => self.past()?.get(id),
            _ => None,
        }
    }
}

/// History's state, and what its background read sends.
pub(crate) enum Past {
    /// Still reading: log files read, log files found so far.
    Reading(usize, usize),
    Ready(Data),
    /// The read stopped before it finished: why, in a few words.
    Failed(String),
}

impl Default for Past {
    fn default() -> Self {
        Past::Reading(0, 0)
    }
}

pub(crate) struct Row {
    pub(crate) text: String,
    pub(crate) open: Option<(View, &'static str)>,
    /// Char ranges of `text` drawn with extra weight or less. Empty for
    /// most rows, which draw in one style.
    pub(crate) spans: Vec<(Range<usize>, Emphasis)>,
}

/// How a span of a row is drawn: figures bold, secondary columns muted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Emphasis {
    Figure,
    Secondary,
}

pub(crate) fn line(text: impl Into<String>) -> Row {
    Row {
        text: text.into(),
        open: None,
        spans: Vec::new(),
    }
}

pub(crate) fn link(text: impl Into<String>, view: View, action: &'static str) -> Row {
    Row {
        text: text.into(),
        open: Some((view, action)),
        spans: Vec::new(),
    }
}

/// Builds a row's text from its cells, recording which cells are figures
/// or secondary. The builders that know the columns mark them, so nothing
/// has to guess which digits are amounts.
#[derive(Default)]
pub(crate) struct Cells {
    text: String,
    spans: Vec<(Range<usize>, Emphasis)>,
}

impl Cells {
    pub(crate) fn add(mut self, cell: impl AsRef<str>, emphasis: Option<Emphasis>) -> Self {
        let cell = cell.as_ref();
        let start = self.text.chars().count();
        self.text.push_str(cell);
        if let Some(emphasis) = emphasis {
            self.spans
                .push((start..start + cell.chars().count(), emphasis));
        }
        self
    }

    pub(crate) fn line(self) -> Row {
        Row {
            text: self.text,
            open: None,
            spans: self.spans,
        }
    }

    pub(crate) fn link(self, view: View, action: &'static str) -> Row {
        Row {
            open: Some((view, action)),
            ..self.line()
        }
    }
}

/// Terminal cells `text` takes. Wide characters such as 日本語 take two
/// each, so widths are counted in cells, never in characters.
pub(crate) fn cells(text: &str) -> usize {
    ratatui::text::Span::raw(text).width()
}

/// The longest start of `text` that takes at most `max` cells.
pub(crate) fn clip(text: &str, max: usize) -> String {
    take_cells(text.chars(), max)
}

/// `text` padded with spaces to `width` cells. `format!`'s `{:<n}` pads by
/// characters, which misaligns rows holding wide characters.
pub(crate) fn pad(text: &str, width: usize) -> String {
    format!("{text}{}", " ".repeat(width.saturating_sub(cells(text))))
}

fn take_cells(chars: impl Iterator<Item = char>, max: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in chars {
        let w = cells(c.encode_utf8(&mut [0; 4]));
        if used + w > max {
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

/// Cuts text to at most `max` cells, keeping its start and its end,
/// because names often differ only at the ends. A wide character that
/// would straddle the limit is left out, so the result may be a cell short;
/// `pad` fills it.
pub(crate) fn shorten(text: &str, max: usize) -> String {
    if cells(text) <= max {
        return text.to_string();
    }
    match max {
        0 => String::new(),
        1 => "…".into(),
        _ => {
            let head = take_cells(text.chars(), max / 2);
            let tail: String = take_cells(text.chars().rev(), (max - 1) / 2)
                .chars()
                .rev()
                .collect();
            format!("{head}…{tail}")
        }
    }
}

pub(crate) fn usd(cents: u32) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

pub(crate) fn bar(amount: u32, max: u32, width: usize) -> String {
    let boxes = (amount as usize * width).div_ceil(max.max(1) as usize);
    format!("{:width$}", "━".repeat(boxes))
}

pub(crate) fn priced(s: &Session) -> usize {
    s.requests.iter().filter(|r| r.priced()).count()
}

pub(crate) fn measure(s: &Session, count: bool) -> u32 {
    if count {
        s.requests.len() as u32
    } else {
        s.cents()
    }
}

/// Several sessions' requests or cents. Cents are summed unrounded and
/// rounded once, so many sub-cent sessions don't add up to $0.00.
pub(crate) fn total<'a>(sessions: impl IntoIterator<Item = &'a Session>, count: bool) -> u32 {
    let sessions: Vec<&Session> = sessions.into_iter().collect();
    if count {
        sessions.iter().map(|s| s.requests.len() as u32).sum()
    } else {
        sessions
            .iter()
            .map(|s| s.cents_exact())
            .sum::<f64>()
            .round() as u32
    }
}

/// Whether any of these sessions has a request with a rate. A dollar total
/// with none is unknown, not $0.00.
pub(crate) fn any_priced<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> bool {
    sessions.into_iter().any(|s| priced(s) > 0)
}

/// How many of these sessions' requests have no rate, so no dollars.
pub(crate) fn unpriced<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> usize {
    sessions
        .into_iter()
        .map(|s| s.requests.len() - priced(s))
        .sum()
}

/// "1 session", "2 sessions".
pub(crate) fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

pub(crate) fn units(value: u32, count: bool) -> String {
    if count {
        format!("{value} req")
    } else {
        usd(value)
    }
}

/// A session's dollar figure. On local data it is what the usage would
/// cost on the API, which the person may not pay (a plan may cover it).
pub(crate) fn cost_label(s: &Session, local: bool) -> String {
    let n = priced(s);
    match (n, local) {
        (0, false) => "No priced requests".into(),
        (0, true) => "No request has a rate".into(),
        (_, false) => format!("{} USD ({n}/{} priced)", usd(s.cents()), s.requests.len()),
        (_, true) => format!(
            "{} USD API-equivalent ({n}/{} with a rate)",
            usd(s.cents()),
            s.requests.len()
        ),
    }
}

/// Input is partial and some requests have no rate, so the context
/// estimates of its uses are unknown. Partial input whose requests are all
/// priced still has recorded estimates, as floors.
pub(crate) fn estimate_missing(s: &Session) -> bool {
    s.incomplete && priced(s) < s.requests.len()
}

pub(crate) fn comparable(s: &Session, count: bool) -> bool {
    !s.incomplete && (count || priced(s) == s.requests.len())
}

/// `ws` is the workspace column width; long names are shortened to fit it.
pub(crate) fn session_row(id: usize, s: &Session, count: bool, ws: usize) -> Row {
    let measure = if count {
        format!("{} req", s.requests.len())
    } else if s.requests.iter().all(|r| !r.priced()) {
        "unpriced".into()
    } else {
        usd(s.cents())
    };
    // "unpriced" is a flag, not an amount, so it isn't bold.
    let figure = (measure != "unpriced").then_some(Emphasis::Figure);
    Cells::default()
        .add(format!("{} ", pad(&clip(s.name, 16), 16)), None)
        .add(
            pad(&shorten(s.workspace, ws), ws),
            Some(Emphasis::Secondary),
        )
        .add(" ", None)
        .add(format!("{:<7}", s.agent), Some(Emphasis::Secondary))
        .add(" ", None)
        .add(format!("{measure:>8}"), figure)
        // A floor: partial input, or some requests with no rate. A session
        // with no rate at all already reads "unpriced".
        .add(
            if s.incomplete || (!comparable(s, count) && figure.is_some()) {
                " ≥"
            } else {
                ""
            },
            None,
        )
        .link(View::Session(id), "Open session cost and components")
}
