mod app;
mod components;
mod data;
#[cfg(test)]
mod e2e;
mod fixture;
mod local;
mod model;
mod open;
mod plan;
mod pricing;
mod projects;
mod relay;
mod screen;
mod serve;
#[cfg(test)]
mod tests;
mod views;

pub(crate) use app::*;
pub(crate) use model::*;
pub(crate) use plan::*;
pub(crate) use views::*;

use data::{Data, Source};
use fixture::{Session, AGENTS, COMPONENTS, PARTS};
use local::Roots;
use ratatui::{
    backend::CrosstermBackend,
    crossterm::{
        cursor,
        event::{self, Event},
        execute,
        style::ResetColor,
        terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
    },
};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

struct Terminal;

impl Terminal {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(io::stderr(), EnterAlternateScreen, cursor::Hide)?;
        Ok(guard)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stderr(), ResetColor, cursor::Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

/// Restores the terminal before a panic on the screen's thread prints, so
/// the message isn't lost in the alternate screen and the shell isn't left
/// in raw mode. A panic in History's reader leaves the screen running.
fn restore_terminal_on_panic() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        match std::thread::current().name() {
            Some("main") => {}
            // History shows why its read stopped; printing it here would
            // draw over the screen the person is still using.
            Some(HISTORY_THREAD) => return,
            _ => return default(info),
        }
        let _ = execute!(io::stderr(), ResetColor, cursor::Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
        default(info);
    }));
}

fn run(all: &Data) -> io::Result<()> {
    restore_terminal_on_panic();
    let _guard = Terminal::enter()
        .map_err(|e| io::Error::new(e.kind(), format!("{NO_TERMINAL_ERROR} ({e})")))?;
    // The TUI draws on stderr so stdout stays free for machine output.
    let mut term = ratatui::Terminal::new(CrosstermBackend::new(BufWriter::new(io::stderr())))?;
    let mut app = App::new();
    let mono = screen::no_color();
    let mut started = false;
    let mut reading: Option<mpsc::Receiver<Past>> = None;
    loop {
        let size = term.size()?;
        let size = (size.width, size.height);
        let shown = app.frame(all, size);
        term.draw(|f| app.draw(f, all, &shown, mono))?;
        // History reads every log file, so it starts only once the first
        // screen is up and runs beside the TUI. `q` never waits for it.
        if all.local() && !started {
            started = true;
            reading = Some(read_history());
        }
        if let Some(rx) = &reading {
            if !app.take_history(rx) {
                reading = None;
                continue;
            }
            // Poll while reading, so progress and the list show without a key.
            if !event::poll(Duration::from_millis(200))? {
                continue;
            }
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if !app.press(all, size, key) {
            break;
        }
    }
    Ok(())
}

/// The name of History's reader thread, which the panic hook knows.
const HISTORY_THREAD: &str = "history";

/// Reports History's progress: log files read, log files found.
type Progress = Box<dyn FnMut(usize, usize) + Send>;

/// Starts History's read on its own thread.
fn read_history() -> mpsc::Receiver<Past> {
    read_in_background(local::history)
}

/// Runs `read` on History's thread. It sends progress as it goes, then the
/// sessions, or, if the read panics or the thread can't start, why it
/// stopped, so History never waits on a read that is gone.
fn read_in_background(
    read: impl FnOnce(Option<Progress>) -> Data + Send + 'static,
) -> mpsc::Receiver<Past> {
    let (tx, rx) = mpsc::channel();
    let report = tx.clone();
    let started = std::thread::Builder::new()
        .name(HISTORY_THREAD.into())
        .spawn(move || {
            let progress = tx.clone();
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read(Some(Box::new(move |read, found| {
                    let _ = progress.send(Past::Reading(read, found));
                })))
            }));
            let _ = tx.send(match done {
                Ok(data) => Past::Ready(data),
                Err(cause) => Past::Failed(panic_text(cause.as_ref())),
            });
        });
    if let Err(e) = started {
        let _ = report.send(Past::Failed(format!("couldn't start reading ({e})")));
    }
    rx
}

/// What a panic said, when it said it as text.
fn panic_text(cause: &(dyn std::any::Any + Send)) -> String {
    cause
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| cause.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "an unexpected error".into())
}

/// The whole synthetic corpus, so every number a view shows can be rebuilt
/// from the export: sessions, inventory, plan windows and the Home split.
/// The stress corpus reuses the default synthetic plan windows and token
/// sources, since no session records them.
fn export(data: &Data, corpus: &str) -> serde_json::Value {
    let token_sources: Vec<_> = data
        .token_sources
        .iter()
        .map(|s| serde_json::json!({"source": s.name, "basis_points": s.basis_points}))
        .collect();
    serde_json::json!({
        "source": data.source.name(),
        "synthetic": true,
        "corpus": corpus,
        "period": data.period(),
        "snapshot": fixture::SNAPSHOT,
        "workspaces": fixture::workspaces(data),
        "agents": AGENTS,
        "components": COMPONENTS,
        "placements": fixture::PLACEMENTS,
        "scans": fixture::SCANS,
        "windows": data.windows,
        "now_minutes_from_nov_18": data.now,
        "claude_weekly_ends_percent": data.weekly_ends,
        "limit_hits": data.limit_hits,
        "token_sources": token_sources,
        "sessions": data.sessions,
    })
}

pub(crate) const CORPUS_ERROR: &str = "--corpus takes default or stress";
pub(crate) const LOCAL_CORPUS_ERROR: &str = "--corpus needs --source fixture";
pub(crate) const HISTORY_ERROR: &str = "--history needs --json";
pub(crate) const HTML_JSON_ERROR: &str = "--html and --json are two outputs; pick one";
pub(crate) const HTML_FIXTURE_ERROR: &str =
    "the dashboard page shows your own logs only; it has no page for synthetic data";
pub(crate) const OPEN_ERROR: &str =
    "--open saves the dashboard page and opens it; it doesn't go with --html or --json";
pub(crate) const LIVE_ERROR: &str =
    "--live opens a page that stays current; it doesn't go with --open, --html, --json or the relay's options";
pub(crate) const OPEN_HOME_ERROR: &str =
    "--open saves the page under your home folder, and none was found; use --html > FILE";
/// A browser can take the request and still show no tab, and nothing tells
/// Lens so. The line before this one names the file.
pub(crate) const OPEN_HINT: &str =
    "Sent it to your browser. If no tab appears, open that file by hand.";

/// The dashboard page `--html` prints and `--open` saves. It holds no figures of its own:
/// every number it shows is computed in the browser from the export put
/// in its data slot.
const DASHBOARD: &str = include_str!("dashboard.html");
const DASHBOARD_SLOT: &str = r#"<script id="lens-export" type="application/json">null</script>"#;

/// The page with `export` in its data slot. `<` is written as an escape,
/// so a workspace named `</script>` stays data and can't end the slot.
/// Anything beyond ASCII is escaped too, and the page itself is ASCII:
/// Windows PowerShell re-encodes what a program prints, through the
/// console's old code page, and only ASCII survives that.
pub(crate) fn dashboard(export: &serde_json::Value) -> String {
    let mut json = String::new();
    for c in export.to_string().chars() {
        if c.is_ascii() && c != '<' {
            json.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                json.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    DASHBOARD.replacen(
        DASHBOARD_SLOT,
        &format!(r#"<script id="lens-export" type="application/json">{json}</script>"#),
        1,
    )
}

/// The page `--live` serves: the same page with no figures in it, and the
/// script that fetches them. Only scripts that carry `nonce` run, so markup in
/// a name from the logs couldn't, even if the page let it through.
pub(crate) fn live_dashboard(nonce: &str) -> String {
    let script = format!(r#"<script nonce="{nonce}">"#);
    let mut page = DASHBOARD.to_string();
    for (slot, live) in [
        (
            "script-src 'unsafe-inline';",
            format!("script-src 'nonce-{nonce}'; connect-src 'self';"),
        ),
        ("\n<script>\n", format!("\n{script}\n")),
        (
            r#"<script id="lens-live" type="application/json">null</script>"#,
            r#"<script id="lens-live" type="application/json">true</script>"#.to_string(),
        ),
        (
            "</body>",
            format!("{script}\n{}</script>\n</body>", include_str!("live.js")),
        ),
    ] {
        debug_assert_eq!(page.matches(slot).count(), 1, "{slot}");
        page = page.replacen(slot, &live, 1);
    }
    page
}
pub(crate) const NO_TERMINAL_ERROR: &str =
    "the Lens screen needs an interactive terminal; use --json for machine output";
pub(crate) const VERSION: &str = concat!("vettd-lens-preview ", env!("CARGO_PKG_VERSION"));
/// What `--licenses` prints: a Windows download is this program and nothing
/// else, so the texts its packages ask to come with it are inside.
const LICENSES: &str = include_str!("../licenses/THIRD-PARTY.txt");
pub(crate) const USAGE: &str = "\
vettd-lens-preview: see where your Claude Code and Codex tokens go,
from the logs on this machine. It never changes your logs and sends
nothing over the network. --live answers this computer only.

Usage:
  vettd-lens-preview                   open Lens on your local logs
  vettd-lens-preview --json            print the same data as JSON
  vettd-lens-preview --json --history  also list every session on disk
  vettd-lens-preview --open            open a dashboard page of every
                                       session in your browser
  vettd-lens-preview --live            open that page and keep it up to
                                       date while you work
  vettd-lens-preview --html > lens.html
                                       print that page instead
  vettd-lens-preview --relay [--relay-file PATH] [--then COMMAND]
                                       Claude Code statusline command that
                                       records your plan's usage readings

Options:
  --source local|fixture   which data to read (default: local)
  --corpus default|stress  synthetic data, for tests and development
  -h, --help               show this help
  -V, --version            show the version
  --licenses               show the licences of the software in Lens

Where it reads:
  Claude Code  ~/.claude/projects     (CLAUDE_CONFIG_DIR replaces ~/.claude)
  Codex        ~/.codex/sessions      (CODEX_HOME replaces ~/.codex)
               ~/.codex/archived_sessions
  Relay        ~/.vettd/lens/relay.jsonl (--relay-file moves it)
  --open saves its page to ~/.vettd/lens/dashboard.html, replacing the
  last one, and opens it with your default browser or the program BROWSER
  names. If no tab appears, open that file by hand.
  --live serves the page at 127.0.0.1, port 4517 or the one VETTD_LENS_PORT
  names, until you press Ctrl+C or Quit on the page. For its Budgets it keeps
  daily totals and what you set in ~/.vettd/lens, and never what was written.
  The screen covers the last 7 days, today included; press h for every session and
  ? for keys. VETTD_LENS_TIMING=1 prints where reading time went.
";

/// `--json`, `--html`, `--open`, `--live`, `--source <name>`, `--corpus <name>`, the relay options,
/// `--help`, `--version` and `--licenses`, in any order. Any other argument is an error,
/// so a mistyped flag can't quietly open the screen instead.
pub(crate) struct Args {
    pub(crate) json: bool,
    /// `--html`: print the dashboard page, filled from every session.
    pub(crate) html: bool,
    /// `--open`: save that page under the home folder and open it.
    pub(crate) open: bool,
    /// `--live`: serve that page to this computer and keep it current.
    pub(crate) live: bool,
    /// `--json --history`: add every session History lists.
    pub(crate) history: bool,
    /// Local logs unless `--source fixture` or a `--corpus` asks for the
    /// synthetic data, which is kept for tests and development.
    pub(crate) source: Source,
    /// The synthetic corpus, when `--corpus` was given.
    pub(crate) corpus: Option<&'static str>,
    pub(crate) relay: bool,
    pub(crate) relay_file: Option<PathBuf>,
    pub(crate) then: Option<String>,
    pub(crate) help: bool,
    pub(crate) version: bool,
    pub(crate) licenses: bool,
    /// A bad option. The relay ignores it: it must never fail.
    pub(crate) error: Option<String>,
}

pub(crate) fn parse_args(args: impl IntoIterator<Item = String>) -> Args {
    let mut parsed = Args {
        json: false,
        html: false,
        open: false,
        live: false,
        history: false,
        source: Source::Local,
        corpus: None,
        relay: false,
        relay_file: None,
        then: None,
        help: false,
        version: false,
        licenses: false,
        error: None,
    };
    let mut chosen = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "--json" => {
                parsed.json = true;
                continue;
            }
            "--html" => {
                parsed.html = true;
                continue;
            }
            "--open" => {
                parsed.open = true;
                continue;
            }
            "--live" => {
                parsed.live = true;
                continue;
            }
            "--history" => {
                parsed.history = true;
                continue;
            }
            "--relay" => {
                parsed.relay = true;
                continue;
            }
            "--help" | "-h" => {
                parsed.help = true;
                continue;
            }
            "--version" | "-V" => {
                parsed.version = true;
                continue;
            }
            "--licenses" => {
                parsed.licenses = true;
                continue;
            }
            "--relay-file" => {
                parsed.relay_file = args.next().map(PathBuf::from);
                continue;
            }
            "--then" => {
                parsed.then = args.next();
                continue;
            }
            "--corpus" => {
                match args.next().as_deref() {
                    Some("default") => parsed.corpus = Some("default"),
                    Some("stress") => parsed.corpus = Some("stress"),
                    _ => parsed.error = Some(CORPUS_ERROR.into()),
                }
                continue;
            }
            "--source" => args.next(),
            _ => match arg.strip_prefix("--source=") {
                Some(value) => Some(value.to_string()),
                None => {
                    parsed
                        .error
                        .get_or_insert(format!("unknown argument {arg}; see --help"));
                    continue;
                }
            },
        };
        match value.as_deref().and_then(Source::parse) {
            Some(source) => chosen = Some(source),
            None => parsed.error = Some("--source takes local or fixture".into()),
        }
    }
    // A corpus is synthetic, so asking for one picks the fixture.
    parsed.source = chosen.unwrap_or(if parsed.corpus.is_some() {
        Source::Fixture
    } else {
        Source::Local
    });
    // Local data is not synthetic, so local with a corpus is a mistake.
    if chosen == Some(Source::Local) && parsed.corpus.is_some() && parsed.error.is_none() {
        parsed.error = Some(LOCAL_CORPUS_ERROR.into());
    }
    // The page is built from real logs, and is one output of its own.
    if (parsed.html || parsed.open || parsed.live) && parsed.error.is_none() {
        let relays = parsed.then.is_some() || parsed.relay_file.is_some();
        if parsed.live && (parsed.open || parsed.html || parsed.json || relays) {
            parsed.error = Some(LIVE_ERROR.into());
        } else if parsed.open && (parsed.html || parsed.json) {
            parsed.error = Some(OPEN_ERROR.into());
        } else if parsed.json {
            parsed.error = Some(HTML_JSON_ERROR.into());
        } else if parsed.source == Source::Fixture {
            parsed.error = Some(HTML_FIXTURE_ERROR.into());
        }
    }
    // History is only exported; the TUI reads it on its own.
    if parsed.history && !parsed.json && parsed.error.is_none() {
        parsed.error = Some(HISTORY_ERROR.into());
    }
    parsed
}

fn main() {
    if let Err(e) = lens() {
        eprintln!("vettd-lens-preview: {e}");
        std::process::exit(1);
    }
}

/// Writes one result to stdout. `--json | head` closes stdout early: that
/// ends quietly, not in a panic. Any other failed write (a full disk) is
/// an error, so a script never takes a cut-off export for a whole one.
fn emit(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(io::Error::new(
            e.kind(),
            format!("couldn't write to stdout ({e})"),
        )),
        _ => Ok(()),
    }
}

fn lens() -> io::Result<()> {
    let args = parse_args(std::env::args().skip(1));
    if args.relay {
        relay::run(args.relay_file, args.then.as_deref());
        return Ok(());
    }
    if args.help {
        return emit(USAGE.trim_end_matches('\n'));
    }
    if args.version {
        return emit(VERSION);
    }
    if args.licenses {
        return emit(LICENSES.trim_end_matches('\n'));
    }
    if let Some(message) = args.error {
        eprintln!("vettd-lens-preview: {message}");
        std::process::exit(2);
    }
    if args.live {
        return serve::run(emit);
    }
    // The screen draws on stderr. Check before reading any logs, so a run
    // from a script fails at once with a plain message.
    if !args.json && !args.html && !args.open && !io::stderr().is_terminal() {
        eprintln!("vettd-lens-preview: {NO_TERMINAL_ERROR}");
        std::process::exit(2);
    }
    // `--json --history` on local logs reads every file once for both the
    // dashboard and History; everything else reads recent files first.
    if args.html || args.open {
        // Found before the logs are read, so a run with nowhere to save
        // the page fails at once.
        let file = match args.open {
            true => Some(open::default_file().ok_or_else(|| io::Error::other(OPEN_HOME_ERROR))?),
            false => None,
        };
        let (week, all) = local::load_with_history(args.relay_file);
        let mut json = local::export(&week);
        let fields = json.as_object_mut().unwrap();
        fields.insert("history".into(), local::history_export(&all));
        fields.insert(
            "history_left_out_requests".into(),
            local::left_out_export(&all),
        );
        let page = dashboard(&json);
        let Some(file) = file else {
            return emit(&page);
        };
        let failed = |what: &str, e: io::Error| {
            io::Error::new(e.kind(), format!("{what} {} ({e})", file.display()))
        };
        open::save(&file, &page).map_err(|e| failed("couldn't save", e))?;
        emit(&format!("Dashboard saved to {}", file.display()))?;
        open::show(file.as_os_str())
            .map_err(|e| failed("couldn't open a browser; open this file yourself:", e))?;
        return emit(OPEN_HINT);
    }
    let (data, past) = match args.source {
        Source::Fixture if args.corpus == Some("stress") => (Data::stress(), None),
        Source::Fixture => (Data::fixture(), None),
        Source::Local if args.json && args.history => {
            let (week, all) = local::load_with_history(args.relay_file);
            (week, Some(all))
        }
        Source::Local => (local::load(args.relay_file), None),
    };
    if args.json {
        let mut json = match data.source {
            Source::Fixture => export(&data, args.corpus.unwrap_or("default")),
            Source::Local => local::export(&data),
        };
        // Opt-in, so plain `--json` stays byte-identical and never waits
        // for the full read.
        if args.history {
            let fields = json.as_object_mut().unwrap();
            let history = match &past {
                Some(all) => {
                    let left_out = local::left_out_export(all);
                    fields.insert("history_left_out_requests".into(), left_out);
                    local::history_export(all)
                }
                None => serde_json::json!(data.corpus_history().sessions),
            };
            fields.insert("history".into(), history);
        }
        return emit(&json.to_string());
    }
    run(&data)
}
