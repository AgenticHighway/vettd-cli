//! `--live`: the dashboard page, kept up to date while Lens runs.
//!
//! The page shows a person's private use, so Lens answers this computer and
//! nobody else. It listens on 127.0.0.1 only. It refuses a request that
//! names another host (a web site can point its own name at 127.0.0.1) or
//! comes from another origin. It gives figures only to a page that knows
//! this run's key, which is in the address Lens opens and nowhere else. It
//! sends no header that would let another site read an answer.
//!
//! The server is as small as that needs: `GET /` is the page, without any
//! figure in it; `GET /figures` waits for a change and sends what is new;
//! `POST /budgets` saves what the person says about their projects;
//! `POST /quit` stops Lens; `POST /open` is how a second `--live` asks the
//! first to open another tab.

use crate::local::live::{Figures, Live};
use crate::local::unix_now;
use crate::{open, panic_text, Roots};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Names the port to use instead of these. 0 takes any free one.
pub(crate) const PORT_VAR: &str = "VETTD_LENS_PORT";
/// Tried in turn. The same address each time lets the browser remember the
/// plan price; the spare ones are far apart because Windows sets whole
/// ranges of ports aside.
const PORTS: [u16; 4] = [4517, 14517, 24517, 34517];

/// How often Lens looks for new requests while a page is open.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// A page that hasn't asked for this long is closed or in the background.
const WATCHED: Duration = Duration::from_secs(5);
/// With no page open, Lens still looks this often, so that a budget warning
/// reaches the status line and a day's totals are kept.
const AWAY: Duration = Duration::from_secs(15 * 60);
/// How long a page's question waits for news. Its answer tells the page that
/// Lens is still there.
const WAIT: Duration = Duration::from_secs(15);
/// Figures older than this are checked before a page that comes back is
/// told that they are current.
const FRESH: Duration = Duration::from_secs(4);
/// While the first read goes on, figures so far are shown this often.
const FILL_EVERY: Duration = Duration::from_millis(1500);
/// Adding everything up again takes at most 1 part in 5 of the time.
const ADD_SHARE: u32 = 4;
/// The longest that a change waits for its turn because of that.
const ADD_WAIT: Duration = Duration::from_secs(5);
/// Totals that depend on the date ("the last 4 weeks") move with no new
/// request.
const STALE: i64 = 3600;

const LONGEST_REQUEST: u64 = 16 << 10;
/// What the page sends to save, at the most.
const LONGEST_BODY: usize = 64 << 10;
const REQUEST_TIME: Duration = Duration::from_secs(10);
const MOST_CONNECTIONS: usize = 64;

pub(crate) const RUNNING: &str = "Lens is already live. Asked it to open its page.";
const RUNNING_ALONE: &str =
    "Lens is already live, but couldn't open a browser; open the address it gave when it started";
pub(crate) const STOP_HINT: &str = "It stays live until you press Ctrl+C here or Quit on the page. Only this computer can open\nthat address, and it stops working when Lens stops.";
pub(crate) const NO_TAB_HINT: &str = "If no tab appears, open that address by hand.";
const NO_PORT: &str = "couldn't listen on this computer: every port Lens tries is taken; set VETTD_LENS_PORT to a free one";

/// What the reader thread knows, for the pages that ask.
#[derive(Default)]
struct State {
    figures: Option<Arc<Figures>>,
    /// When the figures last changed, Unix seconds.
    changed: Option<i64>,
    /// When the logs were last looked at.
    checked: Option<Instant>,
    /// Files read and found, until every file has been read once.
    filling: Option<(usize, usize)>,
    /// Goes up with every step of `filling`, and when the reader stops.
    step: u64,
    /// Why the reader stopped, if it broke.
    failed: Option<String>,
    quit: bool,
    /// The person changed a budget, so the figures have to be worked out anew.
    said: bool,
    /// Questions being answered now, and when one last ended.
    waiting: usize,
    asked: Option<Instant>,
}

impl State {
    fn watched(&self) -> bool {
        self.waiting > 0 || self.asked.is_some_and(|at| at.elapsed() < WATCHED)
    }
}

struct Server {
    port: u16,
    key: String,
    /// Which Lens this is: its version and the logs it reads. A second
    /// `--live` opens this one's page only if it would show the same.
    copy: String,
    page: String,
    policy: String,
    state: Mutex<State>,
    news: Condvar,
    connections: AtomicUsize,
}

impl Server {
    /// The state, even if a thread panicked while it held it: what is there
    /// is still whole, since every change to it is one assignment.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state());
        self.news.notify_all();
    }

    fn address(&self) -> String {
        format!("http://127.0.0.1:{}/#key={}", self.port, self.key)
    }
}

/// Runs `--live` until the person stops it.
pub(crate) fn run(say: impl Fn(&str) -> io::Result<()>) -> io::Result<()> {
    let copy = this_copy();
    let Some(listener) = listen(&copy)? else {
        return say(RUNNING);
    };
    let port = listener.local_addr()?.port();
    let (key, nonce) = (secret()?, secret()?);
    let server = Arc::new(Server {
        port,
        key,
        copy,
        page: crate::live_dashboard(&nonce),
        policy: format!(
            "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; \
             connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        ),
        state: Mutex::default(),
        news: Condvar::new(),
        connections: AtomicUsize::new(0),
    });
    let reader = Arc::clone(&server);
    std::thread::Builder::new()
        .name("reader".into())
        .spawn(move || read(&reader))?;
    let accepting = Arc::clone(&server);
    std::thread::Builder::new()
        .name("server".into())
        .spawn(move || accept(&accepting, &listener))?;

    say(&format!("Lens is live at {}", server.address()))?;
    say(STOP_HINT)?;
    match open::show(OsStr::new(&server.address())) {
        Ok(()) => say(NO_TAB_HINT)?,
        Err(e) => eprintln!(
            "vettd-lens-preview: couldn't open a browser; open that address yourself ({e})"
        ),
    }
    let mut state = server.state();
    while !state.quit {
        state = server.news.wait(state).unwrap_or_else(|e| e.into_inner());
    }
    drop(state);
    // Time for the pages to hear that Lens is closing.
    std::thread::sleep(Duration::from_millis(300));
    say("Lens stopped.")
}

/// 256 random bits from the operating system, as hex.
fn secret() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| io::Error::other(format!("couldn't make a key for the page ({e})")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A hash, so that whatever answers on a port is told no path.
fn this_copy() -> String {
    let roots = Roots::from_env(None);
    let said = format!("{}\n{:?}\n{:?}", crate::VERSION, roots.claude, roots.codex);
    format!("{:016x}", crate::local::hash_of(said.as_bytes()))
}

/// Takes a port on this computer's own address. None when this Lens is live
/// already, and has been asked to open its page.
fn listen(copy: &str) -> io::Result<Option<TcpListener>> {
    let chosen: Vec<u16> = match std::env::var(PORT_VAR) {
        Ok(port) if !port.is_empty() => {
            let port = port.parse();
            vec![port.map_err(|_| io::Error::other(format!("{PORT_VAR} takes a port number")))?]
        }
        _ => PORTS.to_vec(),
    };
    listen_on(&chosen, copy)
}

fn listen_on(chosen: &[u16], copy: &str) -> io::Result<Option<TcpListener>> {
    // All of them are tried, since this Lens may be live on a later one from
    // when the first was taken.
    let mut free = None;
    let mut taken = Vec::new();
    for &port in chosen {
        match TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)) {
            Ok(listener) => {
                free.get_or_insert(listener);
            }
            Err(_) => taken.push(port),
        }
    }
    // At once, so that programs that never answer cost one wait, not four.
    let answers: Vec<_> = std::thread::scope(|all| {
        let ask = |port| all.spawn(move || ask_to_open(port, copy));
        let asked: Vec<_> = taken.into_iter().map(ask).collect();
        asked.into_iter().filter_map(|a| a.join().ok()?).collect()
    });
    match answers.first() {
        Some(true) => return Ok(None),
        Some(false) => return Err(io::Error::other(RUNNING_ALONE)),
        None => {}
    }
    free.map(Some).ok_or_else(|| io::Error::other(NO_PORT))
}

/// Asks what listens on `port` to open its page: whether it could, or None if
/// it isn't this same Lens.
fn ask_to_open(port: u16, copy: &str) -> Option<bool> {
    let ask = || -> io::Result<[u8; 17]> {
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let mut stream = TcpStream::connect_timeout(&at.into(), Duration::from_secs(1))?;
        // Longer than Lens waits to hear whether a browser opened.
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "POST /open HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Lens-Copy: {copy}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )?;
        let mut answer = [0; 17];
        stream.read_exact(&mut answer)?;
        Ok(answer)
    };
    match &ask().ok()? {
        // Signed, since another program can answer with any number.
        b"HTTP/1.1 204 Lens" => Some(true),
        b"HTTP/1.1 500 Lens" => Some(false),
        _ => None,
    }
}

// ---------- reading ----------

/// Keeps the figures current for as long as a page is open.
fn read(server: &Server) {
    let work = std::panic::AssertUnwindSafe(|| keep_reading(server));
    if let Err(cause) = std::panic::catch_unwind(work) {
        let why = panic_text(cause.as_ref());
        server.tell(|state| {
            state.failed = Some(why);
            state.step += 1;
        });
    }
}

fn keep_reading(server: &Server) {
    let mut live = Live::here();
    let mut figures: Option<Arc<Figures>> = None;
    let mut filling = true;
    // When everything was last added up, and when it may be again.
    let mut added = (0, Instant::now());
    loop {
        live.check();
        loop {
            if filling {
                let progress = live.progress();
                server.tell(|state| {
                    state.filling = Some(progress);
                    state.step += 1;
                });
            }
            if !live.read_next() {
                break;
            }
            if filling && Instant::now() >= added.1 {
                add_up(server, &mut live, &mut figures, &mut added, FILL_EVERY);
            }
        }
        let said = std::mem::take(&mut server.state().said);
        let due = live.changed() || unix_now() - added.0 >= STALE;
        // Someone waits to see what they just changed.
        if said || (due && (filling || Instant::now() >= added.1)) {
            add_up(server, &mut live, &mut figures, &mut added, Duration::ZERO);
        }
        filling = false;
        server.tell(|state| {
            if state.filling.take().is_some() {
                state.step += 1;
                state.changed = figures.as_ref().and_then(|f| f.last());
            }
            state.checked = Some(Instant::now());
        });
        let state = server.state();
        let (state, _) = server
            .news
            .wait_timeout_while(state, CHECK_EVERY, |state| !state.quit && !state.said)
            .unwrap_or_else(|e| e.into_inner());
        let (state, _) = server
            .news
            .wait_timeout_while(state, AWAY, |state| !state.quit && !state.watched())
            .unwrap_or_else(|e| e.into_inner());
        if state.quit {
            return;
        }
    }
}

/// Adds up every file read so far, and shows the result if it differs.
fn add_up(
    server: &Server,
    live: &mut Live,
    figures: &mut Option<Arc<Figures>>,
    added: &mut (i64, Instant),
    at_least: Duration,
) {
    let began = Instant::now();
    let now = unix_now();
    if let Some(new) = live.figures(figures.as_deref()) {
        let new = Arc::new(new);
        *figures = Some(Arc::clone(&new));
        server.tell(|state| {
            state.figures = Some(new);
            state.changed = Some(now);
        });
    }
    let wait = (began.elapsed() * ADD_SHARE).clamp(at_least, ADD_WAIT);
    *added = (now, Instant::now() + wait);
}

// ---------- answering ----------

fn accept(server: &Arc<Server>, listener: &TcpListener) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Out of handles, say: don't spin on it.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let server = Arc::clone(server);
        if server.connections.fetch_add(1, Ordering::SeqCst) >= MOST_CONNECTIONS {
            server.connections.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let one = Arc::clone(&server);
        let started = std::thread::Builder::new()
            .name("page".into())
            .spawn(move || {
                let _ = talk(&one, stream);
                one.connections.fetch_sub(1, Ordering::SeqCst);
            });
        if started.is_err() {
            server.connections.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// A header sent once. None when it is missing or there are two, since
    /// two could be read either way.
    fn header(&self, name: &str) -> Option<&str> {
        let mut all = self.headers.iter().filter(|h| h.0 == name);
        match (all.next(), all.next()) {
            (Some(only), None) => Some(&only.1),
            _ => None,
        }
    }

    fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|h| h.0 == name)
    }

    fn number(&self, name: &str) -> u64 {
        let mut pairs = self.query.split('&').filter_map(|p| p.split_once('='));
        let value = pairs.find(|p| p.0 == name).map(|p| p.1.parse());
        value.and_then(Result::ok).unwrap_or(0)
    }
}

/// A stream that has to be read by a set time, however slowly it comes.
struct Until<'a>(&'a TcpStream, Instant);

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}

/// One request: its line, its headers, and its body if it says how long that is.
fn request(stream: &TcpStream) -> Option<Request> {
    let stream = Until(stream, Instant::now() + REQUEST_TIME);
    let mut reader = BufReader::new(stream.take(LONGEST_REQUEST + LONGEST_BODY as u64));
    let mut line = || {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        line.strip_suffix("\r\n").map(str::to_string)
    };
    let first = line()?;
    let mut parts = first.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = Vec::new();
    loop {
        let line = line()?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    let mut request = Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        headers,
        body: Vec::new(),
    };
    if request.has("content-length") {
        let length: usize = request.header("content-length")?.parse().ok()?;
        request.body = vec![0; Some(length).filter(|&n| n <= LONGEST_BODY)?];
        reader.read_exact(&mut request.body).ok()?;
    }
    Some(request)
}

fn talk(server: &Server, stream: TcpStream) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let _ = stream.set_nodelay(true);
    let (status, kind, body) = match request(&stream) {
        Some(request) => answer(server, &request),
        None => plain("400 Bad Request", "Lens couldn't read that request."),
    };
    let mut out = io::BufWriter::new(&stream);
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Content-Security-Policy: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\nConnection: close\r\n\r\n",
        body.len(),
        server.policy,
    )?;
    out.write_all(&body)?;
    out.flush()?;
    stream.shutdown(Shutdown::Write)
}

type Answer = (&'static str, &'static str, Vec<u8>);

fn plain(status: &'static str, text: &str) -> Answer {
    (status, "text/plain; charset=utf-8", text.into())
}

fn answer(server: &Server, request: &Request) -> Answer {
    let host = format!("127.0.0.1:{}", server.port);
    if request.header("host") != Some(&host) {
        return plain(
            "403 Forbidden",
            "Lens answers only at the address it opened.",
        );
    }
    let origin = format!("http://{host}");
    if request.has("origin") && request.header("origin") != Some(&origin) {
        return plain("403 Forbidden", "Lens answers only its own page.");
    }
    let known = || {
        let key = request.header("x-lens-key").unwrap_or("");
        same(key.as_bytes(), server.key.as_bytes())
    };
    let no_key = || plain("403 Forbidden", "That isn't this Lens's key.");
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => (
            "200 OK",
            "text/html; charset=utf-8",
            server.page.as_bytes().into(),
        ),
        ("GET", "/figures") if known() => {
            let back = request.number("back") > 0;
            let news = news(server, request.number("seen"), request.number("step"), back);
            (
                "200 OK",
                "application/json; charset=utf-8",
                news.to_string().into(),
            )
        }
        ("POST", "/quit") if known() => {
            server.tell(|state| state.quit = true);
            plain("204 No Content", "")
        }
        // This is the one request that changes a file. A browser always names
        // the page a script's POST comes from, so one that doesn't is no page of
        // Lens's; and a form on another site can't send JSON or the key.
        ("POST", "/budgets")
            if known()
                && request.has("origin")
                && request.header("content-type") == Some("application/json") =>
        {
            match crate::projects::change(&request.body) {
                Ok(true) => {
                    server.tell(|state| state.said = true);
                    plain("204 No Content", "")
                }
                Ok(false) => plain("400 Bad Request", "Lens can't save that."),
                Err(e) => plain(
                    "500 Internal Server Error",
                    &format!("Lens couldn't save it: {e}."),
                ),
            }
        }
        // A web page can't send this header without asking first, and Lens
        // never says yes. Nothing about the page is in the answer.
        ("POST", "/open") if request.header("x-lens-copy") == Some(&server.copy) => {
            match open::show(OsStr::new(&server.address())) {
                Ok(()) => plain("204 Lens opened it", ""),
                Err(_) => plain("500 Lens could not", "couldn't open a browser"),
            }
        }
        ("GET", "/figures") | ("POST", "/quit" | "/open" | "/budgets") => no_key(),
        (_, "/" | "/figures" | "/quit" | "/open" | "/budgets") => {
            plain("405 Method Not Allowed", "")
        }
        _ => plain("404 Not Found", ""),
    }
}

/// Compares in the same time wherever the two differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// What is new to a page that has the figures of version `seen` and has
/// heard of `step`. Waits until something is. A page that is `back`, from the
/// background or a lost connection, waits for the next look at the logs
/// instead, so old figures aren't called current.
fn news(server: &Server, seen: u64, step: u64, back: bool) -> Value {
    let began = Instant::now();
    let mut state = server.state();
    state.waiting += 1;
    server.news.notify_all();
    let stale = state.checked.is_some_and(|at| back || at.elapsed() > FRESH);
    let old = move |state: &mut State| {
        let version = state.figures.as_ref().map_or(0, |f| f.version);
        let told = match stale {
            true => state.checked.is_some_and(|at| at > began),
            false => version != seen || state.step != step,
        };
        !told && !state.quit && state.failed.is_none()
    };
    let (mut state, _) = server
        .news
        .wait_timeout_while(state, WAIT, old)
        .unwrap_or_else(|e| e.into_inner());
    state.waiting -= 1;
    state.asked = Some(Instant::now());
    let figures = state.figures.clone();
    let mut news = json!({
        "step": state.step,
        "filling": state.filling,
        "changed": state.changed,
        "looked": state.checked.map(|at| at.elapsed().as_secs()),
        "failed": state.failed,
        "quit": state.quit,
    });
    drop(state);
    if let Some(figures) = figures {
        news["version"] = figures.version.into();
        if figures.version != seen {
            // A page can only be ahead of Lens if it is another run's.
            let seen = if seen > figures.version { 0 } else { seen };
            news["export"] = figures.export(seen);
        }
    }
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free_port() -> (TcpListener, u16) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    // The first port was taken when this Lens started, and is free by now.
    #[test]
    fn a_lens_live_on_a_later_port_is_found() {
        for (says, message) in [("204 Lens did", None), ("500 Lens no", Some(RUNNING_ALONE))] {
            let (other, first) = free_port();
            let (lens, second) = free_port();
            drop(other);
            let asked = std::thread::spawn(move || {
                let (mut stream, _) = lens.accept().unwrap();
                let request = request(&stream).unwrap();
                // In one piece, since the asker hangs up once it knows.
                let answer = format!("HTTP/1.1 {says}\r\n\r\n");
                stream.write_all(answer.as_bytes()).unwrap();
                request.header("x-lens-copy").map(str::to_string)
            });
            match (listen_on(&[first, second], "me"), message) {
                (Ok(None), None) => {}
                (Err(e), Some(message)) => assert_eq!(e.to_string(), message),
                (other, _) => panic!("{says}: {other:?}"),
            }
            assert_eq!(asked.join().unwrap().as_deref(), Some("me"));
        }
    }

    // Any program may be on a port that Lens tries.
    #[test]
    fn another_programs_answer_is_not_a_live_lens() {
        for says in ["204 No Content", "500 Internal Server Error", "200 OK"] {
            let (other, taken) = free_port();
            let (spare, free) = free_port();
            drop(spare);
            let asked = std::thread::spawn(move || {
                let (mut stream, _) = other.accept().unwrap();
                request(&stream).unwrap();
                let answer = format!("HTTP/1.1 {says}\r\n\r\n");
                stream.write_all(answer.as_bytes()).unwrap();
            });
            let got = listen_on(&[free, taken], "me").unwrap().unwrap();
            assert_eq!(got.local_addr().unwrap().port(), free, "{says}");
            asked.join().unwrap();
        }
    }

    // One byte now and then would hold a connection for good if each byte
    // had its own time to come in.
    #[test]
    fn a_request_that_trickles_in_runs_out_of_time() {
        let (listener, port) = free_port();
        let slow = std::thread::spawn(move || {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            while stream.write_all(b"G").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let (stream, _) = listener.accept().unwrap();
        let began = Instant::now();
        let mut until = Until(&stream, began + Duration::from_millis(300));
        assert!(io::copy(&mut until, &mut io::sink()).is_err());
        assert!(began.elapsed() >= Duration::from_millis(300));
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(stream);
        slow.join().unwrap();
    }
}
