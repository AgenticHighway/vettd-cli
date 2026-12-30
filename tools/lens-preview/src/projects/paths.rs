//! Paths as the logs write them: a Windows log says `C:\x`, `c:/x` or
//! `/c/x` for one folder. Everything here works on the text alone and opens
//! nothing.

/// How this computer writes paths, and whose home folder it is.
#[derive(Clone)]
pub(crate) struct Paths {
    pub(crate) windows: bool,
    pub(crate) home: String,
}

/// No real folder's path is longer; a longer one is damage.
const LONGEST: usize = 1000;

impl Paths {
    pub(crate) fn here() -> Self {
        let windows = cfg!(windows);
        let home = crate::local::home_dir().unwrap_or_default();
        let paths = Paths {
            windows,
            home: String::new(),
        };
        let home = paths.clean(&home.to_string_lossy(), None);
        Paths {
            windows,
            home: home.unwrap_or_default(),
        }
    }

    pub(crate) fn sep(&self) -> char {
        match self.windows {
            true => '\\',
            false => '/',
        }
    }

    fn is_sep(&self, c: char) -> bool {
        c == '/' || (self.windows && c == '\\')
    }

    /// The one way this computer writes `path`, which may be relative to
    /// `from`. None when it isn't a path.
    pub(crate) fn clean(&self, path: &str, from: Option<&str>) -> Option<String> {
        if path.is_empty() || path.len() > LONGEST || path.contains(['\0', '\n']) {
            return None;
        }
        let mut path = path.to_string();
        if self.windows {
            if let Some(plain) = path.strip_prefix(r"\\?\") {
                path = plain.to_string();
            }
            path = from_unix_shell(&path).unwrap_or(path);
        }
        if let Some(rest) = path.strip_prefix('~') {
            if rest.is_empty() || rest.starts_with(|c| self.is_sep(c)) {
                path = format!("{}{rest}", self.home);
            }
        }
        if self.root(&path) == 0 {
            path = format!("{}{}{path}", from?, self.sep());
        }
        let root = self.root(&path);
        let (head, rest) = path.split_at(root);
        let mut clean: String = head
            .chars()
            .map(|c| if self.is_sep(c) { self.sep() } else { c })
            .collect();
        if self.windows && clean.as_bytes().get(1) == Some(&b':') {
            clean[..1].make_ascii_uppercase();
        }
        let mut steps: Vec<&str> = Vec::new();
        for step in rest.split(|c| self.is_sep(c)) {
            match step {
                "" | "." => {}
                ".." => {
                    steps.pop();
                }
                _ => steps.push(step),
            }
        }
        clean.push_str(&steps.join(&self.sep().to_string()));
        Some(clean)
    }

    /// How many bytes of `path` name its disk: `/`, `C:\` or `\\server\share\`.
    /// 0 when it is relative.
    fn root(&self, path: &str) -> usize {
        let b = path.as_bytes();
        let sep = |i: usize| b.get(i).is_some_and(|&c| self.is_sep(c.into()));
        if self.windows && sep(0) && sep(1) {
            let mut ends = (2..b.len()).filter(|&i| sep(i));
            return ends.nth(1).map_or(b.len(), |i| i + 1);
        }
        if self.windows && b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && sep(2) {
            return 3;
        }
        usize::from(sep(0))
    }

    /// The folder above, or the path itself at the top.
    pub(crate) fn above<'a>(&self, path: &'a str) -> &'a str {
        let root = self.root(path);
        match path[root..].rfind(self.sep()) {
            Some(at) => &path[..root + at],
            None => &path[..root],
        }
    }

    /// `path` and every folder above it, the nearest first.
    pub(crate) fn up<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a str> {
        std::iter::successors(Some(path), |p| Some(self.above(p)).filter(|up| up != p))
    }

    pub(crate) fn join(&self, folder: &str, name: &str) -> String {
        match folder.ends_with(self.sep()) {
            true => format!("{folder}{name}"),
            false => format!("{folder}{}{name}", self.sep()),
        }
    }

    pub(crate) fn name<'a>(&self, path: &'a str) -> &'a str {
        path[self.root(path)..]
            .rsplit(self.sep())
            .next()
            .unwrap_or_default()
    }

    /// The same for two spellings of one folder: Windows ignores case.
    pub(crate) fn key(&self, path: &str) -> String {
        match self.windows {
            true => path.to_lowercase(),
            false => path.to_string(),
        }
    }

    pub(crate) fn inside(&self, path: &str, folder: &str) -> bool {
        let (path, folder) = (self.key(path), self.key(folder));
        let rest = path.strip_prefix(folder.as_str());
        !folder.is_empty()
            && rest.is_some_and(|r| {
                r.is_empty() || folder.ends_with(self.sep()) || r.starts_with(self.sep())
            })
    }

    /// As the person would type it: `~` for their home folder.
    pub(crate) fn short(&self, path: &str) -> String {
        match self.inside(path, &self.home) {
            true => format!("~{}", path.get(self.home.len()..).unwrap_or_default()),
            false => path.to_string(),
        }
    }
}

/// `/c/x`, `/mnt/c/x` or `/cygdrive/c/x`, as Git Bash, WSL and Cygwin write
/// `C:\x`.
fn from_unix_shell(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let rest = ["mnt/", "cygdrive/"]
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(rest);
    let mut letters = rest.chars();
    let drive = letters.next().filter(char::is_ascii_alphabetic)?;
    let rest = letters.as_str();
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{drive}:\\{rest}"))
}

/// `owner/name` of a remote's address, without its host or any sign-in. None
/// for a folder on this computer.
pub(crate) fn repo_of(url: &str) -> Option<String> {
    let drive = url.as_bytes().get(1) == Some(&b':');
    if drive || url.starts_with(['/', '\\', '.', '~']) || url.starts_with("file:") {
        return None;
    }
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, _) = rest.split_once('/').unwrap_or((rest, ""));
    let rest = host.rfind('@').map_or(rest, |at| &rest[at + 1..]);
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let steps: Vec<&str> = rest.split(['/', ':']).filter(|s| !s.is_empty()).collect();
    match steps[..] {
        [_, .., owner, name] => Some(format!("{}/{}", printable(owner), printable(name))),
        _ => None,
    }
}

/// A name from a log or a folder without characters that would change how
/// the text around it reads.
pub(crate) fn printable(text: &str) -> String {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e000}'..='\u{f8ff}')
    };
    let kept = text.split(odd).filter(|s| !s.is_empty());
    kept.collect::<Vec<_>>().join(" ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows() -> Paths {
        Paths {
            windows: true,
            home: r"C:\Users\tester".into(),
        }
    }

    // Git Bash, WSL, a tool that lowers the drive, and a long-path prefix all
    // name one folder. Taken for five, one project's spend would be split.
    #[test]
    fn one_windows_folder_has_one_spelling() {
        let p = windows();
        for path in [
            r"E:\labs\falcon",
            "e:/labs/falcon/",
            "/e/labs/falcon",
            "/mnt/e/labs/falcon",
            r"\\?\E:\labs\falcon",
            r"E:\labs\x\..\.\falcon",
        ] {
            assert_eq!(p.clean(path, None).as_deref(), Some(r"E:\labs\falcon"));
        }
        assert_eq!(p.key(r"E:\LABS\Falcon"), p.key(r"E:\labs\falcon"));
        assert_eq!(p.clean("src/a", None), None);
        let joined = p.clean("src/a", Some(r"E:\labs"));
        assert_eq!(joined.as_deref(), Some(r"E:\labs\src\a"));
        assert_eq!(p.clean("~/x", None).as_deref(), Some(r"C:\Users\tester\x"));
        assert_eq!(p.clean("C:\\", None).as_deref(), Some("C:\\"));
    }

    #[test]
    fn walking_up_ends_at_the_disk() {
        let p = windows();
        let up: Vec<_> = p.up(r"C:\a\b").collect();
        assert_eq!(up, [r"C:\a\b", r"C:\a", r"C:\"]);
        let up: Vec<_> = p.up(r"\\filer\share\a").collect();
        assert_eq!(up, [r"\\filer\share\a", r"\\filer\share\"]);
        let unix = Paths {
            windows: false,
            home: "/home/tester".into(),
        };
        assert_eq!(unix.up("/a/b").collect::<Vec<_>>(), ["/a/b", "/a", "/"]);
        assert!(unix.inside("/a/b", "/a") && !unix.inside("/ab", "/a"));
        assert!(!p.inside(r"C:\Users\tester2", &p.home));
        assert_eq!(p.short(r"c:\users\Tester\x"), r"~\x");
    }

    // A remote can hold a sign-in, which must go nowhere.
    #[test]
    fn a_remotes_repo_leaves_out_host_and_sign_in() {
        for url in [
            "https://x-token:SECRET@github.com/acme/orbit.git",
            "git@github.com:acme/orbit.git",
            "ssh://git@github.com:22/acme/orbit/",
            "https://github.com/acme/orbit?x=1",
        ] {
            assert_eq!(repo_of(url).as_deref(), Some("acme/orbit"), "{url}");
        }
        for url in ["C:/Users/tester/x/y", "../a/b/c", "file:///a/b/c", "x"] {
            assert_eq!(repo_of(url), None, "{url}");
        }
    }
}
