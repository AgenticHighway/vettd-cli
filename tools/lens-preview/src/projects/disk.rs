//! What the folders in the logs are: a repo, a worktree of one, a plain
//! project folder, or a place that only holds projects. It looks at folder
//! names, `.git/config`, git's list of worktrees and a project's own
//! manifests. It opens nothing else and changes nothing, and never looks at
//! a folder on a network address, since that would sign in to another
//! computer.

use super::paths::{repo_of, Paths};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// A repo as its files describe it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Git {
    /// Where git keeps the repo: `.git`, of the first copy in a worktree.
    pub(crate) dir: String,
    /// The first copy's folder.
    pub(crate) main: String,
    pub(crate) submodule: bool,
    /// `owner/name` of `origin`, then of remotes with the same name at
    /// another owner. A remote with another name is what it was started from.
    pub(crate) repos: Vec<String>,
    /// The folder on this computer that it was copied from.
    pub(crate) from: Option<String>,
}

/// Looks at folders, each once: the logs name the same few over and over.
pub(crate) struct Disk {
    pub(crate) paths: Paths,
    /// Tests keep a made-up disk in a folder: `C:\x` is `<folder>/C/x`.
    pub(crate) under: Option<PathBuf>,
    there: RefCell<HashMap<String, bool>>,
    folders: RefCell<HashMap<String, Vec<String>>>,
    gits: RefCell<HashMap<String, Option<Git>>>,
    trees: RefCell<HashMap<String, Vec<String>>>,
    links: RefCell<HashMap<String, Vec<String>>>,
}

pub(crate) const MANIFESTS: [&str; 4] = ["package.json", "Cargo.toml", "pyproject.toml", "go.mod"];
/// A config or manifest is never this long.
const LONGEST_FILE: u64 = 2_000_000;

/// Folders that hold projects and aren't one.
const SHELVES: &[&str] = &[
    "users",
    "home",
    "root",
    "mnt",
    "media",
    "volumes",
    "code",
    "coding",
    "active",
    "archive",
    "archived",
    "project",
    "projects",
    "proyectos",
    "projets",
    "progetti",
    "repo",
    "repos",
    "repositories",
    "git",
    "github",
    "gitlab",
    "src",
    "source",
    "sources",
    "dev",
    "develop",
    "development",
    "work",
    "workspace",
    "workspaces",
    "worktrees",
    "old",
    "misc",
    "other",
    "scratch",
    "sandbox",
    "playground",
    "experiment",
    "experiments",
    "hackathon",
    "hackathons",
    "client",
    "clients",
    "clientes",
    "personal",
    "backup",
    "backups",
    "tmp",
    "temp",
    "document",
    "documents",
    "documentos",
    "desktop",
    "escritorio",
    "download",
    "downloads",
    "descarga",
    "descargas",
    "onedrive",
    "dropbox",
    "google drive",
    "my drive",
    "iclouddrive",
    "icloud drive",
];

pub(crate) fn shelf_name(name: &str) -> bool {
    let name = name.to_lowercase();
    SHELVES.contains(&name.as_str()) || name.starts_with("onedrive - ")
}

/// A folder of the system's or a tool's own.
pub(crate) fn system_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with(['.'])
        || name.starts_with("program files")
        || ["appdata", "programdata", "windows"].contains(&name.as_str())
}

impl Disk {
    pub(crate) fn new(paths: Paths, under: Option<PathBuf>) -> Self {
        Disk {
            paths,
            under,
            there: RefCell::default(),
            folders: RefCell::default(),
            gits: RefCell::default(),
            trees: RefCell::default(),
            links: RefCell::default(),
        }
    }

    fn real(&self, path: &str) -> PathBuf {
        match &self.under {
            Some(dir) => {
                let steps = path.replacen(':', "", 1);
                let steps = steps.split(['/', '\\']).filter(|s| !s.is_empty());
                dir.join(steps.collect::<PathBuf>())
            }
            None => path.into(),
        }
    }

    fn away(&self, path: &str) -> bool {
        self.paths.windows && path.starts_with(r"\\")
    }

    pub(crate) fn there(&self, path: &str) -> bool {
        let key = self.paths.key(path);
        if let Some(&known) = self.there.borrow().get(&key) {
            return known;
        }
        let there = !self.away(path) && self.real(path).exists();
        self.there.borrow_mut().insert(key, there);
        there
    }

    /// A small text file, or nothing.
    pub(crate) fn text(&self, path: &str) -> String {
        if self.away(path) {
            return String::new();
        }
        let file = self.real(path);
        match std::fs::metadata(&file) {
            Ok(m) if m.is_file() && m.len() <= LONGEST_FILE => std::fs::read(&file)
                .map(|text| String::from_utf8_lossy(&text).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The names of the folders in a folder, sorted.
    pub(crate) fn folders(&self, path: &str) -> Vec<String> {
        if self.away(path) {
            return Vec::new();
        }
        let key = self.paths.key(path);
        if let Some(known) = self.folders.borrow().get(&key) {
            return known.clone();
        }
        let entries = std::fs::read_dir(self.real(path)).into_iter().flatten();
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        self.folders.borrow_mut().insert(key, names.clone());
        names
    }

    fn holds(&self, folder: &str, files: &[&str]) -> bool {
        files
            .iter()
            .any(|f| self.there(&self.paths.join(folder, f)))
    }

    /// Whether it has a project's own files at its top.
    pub(crate) fn marked(&self, folder: &str) -> bool {
        self.holds(folder, &MANIFESTS) || self.holds(folder, &["CLAUDE.md", "AGENTS.md"])
    }

    pub(crate) fn has_manifest(&self, folder: &str) -> bool {
        self.holds(folder, &MANIFESTS)
    }

    fn holds_repos(&self, folder: &str) -> bool {
        let git =
            |name: &String| self.there(&self.paths.join(&self.paths.join(folder, name), ".git"));
        // The third settles it: a temporary folder can hold thousands.
        self.folders(folder)
            .iter()
            .filter(|n| git(n))
            .nth(2)
            .is_some()
    }

    /// A folder that holds projects, by its name or by what is in it.
    pub(crate) fn shelf(&self, folder: &str) -> bool {
        let p = &self.paths;
        let above = p.above(folder);
        let user = ["users", "home"].contains(&p.name(above).to_lowercase().as_str());
        p.inside(&p.home, folder)
            || above == folder
            || shelf_name(p.name(folder))
            || user
            || (!self.there(&p.join(folder, ".git"))
                && self.holds_repos(folder)
                && !self.has_manifest(folder))
    }

    /// The repo whose top folder this is.
    pub(crate) fn git(&self, folder: &str) -> Option<Git> {
        let key = self.paths.key(folder);
        if let Some(known) = self.gits.borrow().get(&key) {
            return known.clone();
        }
        let git = self.read_git(folder);
        self.gits.borrow_mut().insert(key, git.clone());
        git
    }

    fn read_git(&self, folder: &str) -> Option<Git> {
        let p = &self.paths;
        let dot = p.join(folder, ".git");
        if !self.there(&dot) {
            return None;
        }
        let (mut dir, mut main, mut submodule) = (dot.clone(), folder.to_string(), false);
        // A file that points elsewhere, in a worktree or a submodule.
        let points = self.text(&dot);
        let points = points.lines().find_map(|l| l.strip_prefix("gitdir:"));
        if let Some(to) = points {
            dir = p.clean(to.trim(), Some(folder)).unwrap_or(dot);
            let holder = p.above(&dir);
            if p.name(holder) == "worktrees" {
                dir = p.above(holder).to_string();
                main = match p.name(&dir) {
                    ".git" => p.above(&dir).to_string(),
                    _ => dir.clone(),
                };
            } else {
                let sep = p.sep();
                submodule = dir.contains(&format!("{sep}.git{sep}"))
                    && dir.contains(&format!("{sep}modules{sep}"));
            }
        }
        let urls = remotes(&self.text(&p.join(&dir, "config")));
        let from = urls
            .first()
            .filter(|url| repo_of(url).is_none())
            .and_then(|url| p.clean(folder_of(url), Some(folder)));
        let mut repos: Vec<String> = urls.iter().filter_map(|url| repo_of(url)).collect();
        if let Some(first) = repos.first().map(|r| repo_name(r).to_lowercase()) {
            repos.retain(|r| repo_name(r).to_lowercase() == first);
        }
        Some(Git {
            dir,
            main,
            submodule,
            repos,
            from,
        })
    }

    /// The folders git lists as worktrees of the repo, there or gone.
    pub(crate) fn worktrees(&self, git: &Git) -> Vec<String> {
        if let Some(known) = self.trees.borrow().get(&git.dir) {
            return known.clone();
        }
        let p = &self.paths;
        let list = p.join(&git.dir, "worktrees");
        let at = |name: String| {
            let own = p.join(&list, &name);
            let file = p.clean(self.text(&p.join(&own, "gitdir")).trim(), Some(&own))?;
            Some(p.above(&file).to_string())
        };
        let trees: Vec<String> = self.folders(&list).into_iter().filter_map(at).collect();
        let mut known = self.trees.borrow_mut();
        known.entry(git.dir.clone()).or_insert(trees).clone()
    }

    /// The other folders a project's `package.json` and `Cargo.toml` use.
    pub(crate) fn links(&self, folder: &str) -> Vec<String> {
        if let Some(known) = self.links.borrow().get(folder) {
            return known.clone();
        }
        let p = &self.paths;
        let node: Value =
            serde_json::from_str(&self.text(&p.join(folder, "package.json"))).unwrap_or_default();
        let uses = ["dependencies", "devDependencies", "optionalDependencies"];
        let uses = uses.iter().filter_map(|k| node.get(k)?.as_object());
        let local = |v: &Value| {
            let (kind, path) = v.as_str()?.split_once(':')?;
            ["file", "link", "portal"]
                .contains(&kind)
                .then(|| path.to_string())
        };
        let mut links: Vec<String> = uses.flat_map(|u| u.values().filter_map(local)).collect();
        for line in self.text(&p.join(folder, "Cargo.toml")).lines() {
            let path = line.split_once("path").map(|(_, rest)| rest.trim_start());
            let path = path.and_then(|rest| rest.strip_prefix('=')?.trim_start().strip_prefix('"'));
            links.extend(path.and_then(|rest| Some(rest.split_once('"')?.0.to_string())));
        }
        let mut links: Vec<String> = links
            .iter()
            .filter_map(|l| p.clean(l, Some(folder)))
            .filter(|l| !p.inside(l, folder))
            .collect();
        links.dedup();
        let mut known = self.links.borrow_mut();
        known.entry(folder.to_string()).or_insert(links).clone()
    }

    /// Whether a folder with a repo's files is a folder of projects that its
    /// owner keeps in git, not a project.
    pub(crate) fn shelf_in_git(&self, folder: &str) -> bool {
        shelf_name(self.paths.name(folder)) && self.holds_repos(folder)
    }
}

pub(crate) fn repo_name(repo: &str) -> &str {
    repo.split_once('/').map_or(repo, |(_, name)| name)
}

/// The path in `file:///C:/x` and `file:///x`, or the text as it is.
fn folder_of(url: &str) -> &str {
    let Some(path) = url.strip_prefix("file://") else {
        return url;
    };
    match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => path,
    }
}

/// The first address of each remote in a git config, `origin`'s first.
fn remotes(config: &str) -> Vec<String> {
    let mut remotes: Vec<(String, String)> = Vec::new();
    let mut remote: Option<String> = None;
    for line in config.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = section.strip_prefix("remote \"");
            remote = name.and_then(|n| n.strip_suffix('"')).map(str::to_string);
        } else if let (Some(name), Some((key, url))) = (&remote, line.split_once('=')) {
            if key.trim() == "url" && !remotes.iter().any(|r| r.0 == *name) {
                remotes.push((name.clone(), url.trim().trim_matches('"').to_string()));
            }
        }
    }
    remotes.sort_by_key(|r| r.0 != "origin");
    remotes.into_iter().map(|r| r.1).collect()
}
