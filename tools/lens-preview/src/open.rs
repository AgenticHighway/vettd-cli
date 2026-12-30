//! `--open`: saves the dashboard page and opens it in the browser.
//! `--live` opens its address the same way.
//!
//! The saved page holds the person's whole history with their folder names, so
//! it goes to one private file under their home folder, never to the folder
//! Lens was started in, which may be a repository. Each run replaces it.

use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{Error, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// `~/.vettd/lens/dashboard.html`, beside the relay's file.
pub(crate) fn default_file() -> Option<PathBuf> {
    crate::local::home_dir().map(|home| home.join(".vettd").join("lens").join("dashboard.html"))
}

/// Saves the page through a new file and a rename, so a failed save leaves
/// the last page whole. On macOS and Linux only the person can read it; on
/// Windows it takes their profile folder's permissions.
pub(crate) fn save(file: &Path, page: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    let mut new = OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let result = new
        .open(&tmp)
        .and_then(|mut out| {
            out.write_all(page.as_bytes())?;
            // Else a power cut can leave the new name on an empty file.
            out.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, file));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// How long to wait for the opener to say it failed. Most exit at once; one
/// that is still going by then is the browser itself.
const WAIT: Duration = Duration::from_secs(3);

/// Opens `page`, a file or an address, with the program `BROWSER` names, if
/// it runs, else with the system's default browser.
pub(crate) fn show(page: &OsStr) -> Result<()> {
    let chosen = std::env::var_os("BROWSER").filter(|b| !b.is_empty());
    let child = match chosen.map(|browser| start(Command::new(browser).arg(page))) {
        Some(Ok(child)) => child,
        _ => {
            let mut opener = system_opener(page);
            // A bare "No such file or directory" would read as if the page
            // were missing, when it is the opener that isn't there.
            start(&mut opener).map_err(|e| {
                let program = opener.get_program().to_string_lossy();
                Error::new(e.kind(), format!("couldn't run {program}: {e}"))
            })?
        }
    };
    match finished(child, WAIT)? {
        Some(status) if !status.success() => Err(Error::other(format!("the opener {status}"))),
        _ => Ok(()),
    }
}

/// Starts an opener with nothing of ours to read or write, so a browser's
/// own messages don't land in the terminal.
fn start(opener: &mut Command) -> Result<Child> {
    opener
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// How the child ended, or None if it is still running after `limit`.
fn finished(mut child: Child, limit: Duration) -> Result<Option<ExitStatus>> {
    let began = Instant::now();
    loop {
        let status = child.try_wait()?;
        if status.is_some() || began.elapsed() >= limit {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `start` is cmd.exe's own command, and cmd.exe parses its line itself: the
/// page goes in quotes, which no Windows path and no address of Lens's can
/// hold, so a space or `&` in the user's name stays part of it. The empty
/// quotes are the window title.
#[cfg(windows)]
fn system_opener(page: &OsStr) -> Command {
    use std::os::windows::process::CommandExt;
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(page);
    quoted.push("\"");
    let mut cmd = Command::new("cmd");
    cmd.raw_arg("/D /C start \"\"").raw_arg(quoted);
    cmd
}

#[cfg(not(windows))]
fn system_opener(page: &OsStr) -> Command {
    let mut cmd = Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    cmd.arg(page);
    cmd
}

// The system's own opener can't be watched opening a browser in a test, but
// on Windows `start` runs a program the same way, so this checks the part
// that can go wrong there: a path with a space and an `&`.
#[cfg(all(test, windows))]
#[test]
fn windows_start_takes_an_awkward_path() {
    let dir = std::env::temp_dir().join(format!("lens open & (co) {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("hostname.exe");
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    std::fs::copy(system.join("hostname.exe"), &program).unwrap();
    let child = start(&mut system_opener(program.as_os_str())).unwrap();
    let status = finished(child, Duration::from_secs(20)).unwrap();
    assert!(status.is_some_and(|s| s.success()), "{status:?}");
}
