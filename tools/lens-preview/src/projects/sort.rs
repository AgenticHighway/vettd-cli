//! From the folder a request was made in to the project its spend belongs
//! to. A folder goes to its repo, or to the project folder it is in. Copies,
//! worktrees and the parts of one product are joined. A match that rests on
//! a name alone is not made but asked about, and its spend waits.

use super::answers::Said;
use super::disk::{repo_name, shelf_name, system_name, Disk, Git};
use super::oneoff;
use super::paths::printable;
use crate::local::{Found, Req, Trace};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// What a folder was when Lens last saw it. A worktree is often deleted once
/// its work is done, and this is then all that says whose it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Was {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) repo: Option<String>,
    /// The folder of the repo's first copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) main: Option<String>,
}

/// A repo's top folder, or a project folder outside git.
pub(crate) struct Place {
    pub(crate) path: String,
    git: Option<Git>,
    pub(crate) gone: bool,
    pub(crate) repo: Option<String>,
    /// The word that the names of a product's repos start with, and the
    /// folder that an app's parts sit in: names for the whole.
    family: Option<String>,
    shared: Option<String>,
    /// Set when the person made it a project of its own.
    own: Option<String>,
    pub(crate) no_project: bool,
    /// Made for one chat or one try (see `oneoff`), or the person said so.
    one_off: bool,
    pub(crate) usd: f64,
}

/// How answers name the one project that all one-off folders are.
pub(crate) const ONE_OFFS: &str = "(one-off)";

impl Place {
    /// How answers name it.
    pub(crate) fn says(&self) -> String {
        match &self.repo {
            // Of one repo's copies, this one was set apart.
            Some(repo) if self.own.is_none() => repo.to_lowercase(),
            _ => self.path.clone(),
        }
    }
}

/// A question only the person can answer.
pub(crate) struct Ask {
    /// The folders it is about, by place.
    pub(crate) about: Vec<usize>,
    /// The projects they may belong to, by their root.
    pub(crate) with: Vec<usize>,
    pub(crate) why: &'static str,
}

pub(crate) struct Sorter<'a> {
    disk: &'a Disk,
    was: &'a BTreeMap<String, Was>,
    /// Folders that sessions were opened in.
    opened: HashSet<String>,
    /// Worktrees git still lists, by folder, and their repo's first copy.
    trees: HashMap<String, String>,
    pub(crate) places: Vec<Place>,
    by_key: HashMap<String, usize>,
    /// The place each one was joined to, or itself.
    joined: Vec<usize>,
    led: HashMap<String, Result<usize, &'static str>>,
    pub(crate) asks: Vec<Ask>,
}

/// Names of the parts of an app, which don't say which app.
const PARTS: &[&str] = &[
    "web",
    "www",
    "site",
    "website",
    "app",
    "apps",
    "api",
    "server",
    "client",
    "frontend",
    "backend",
    "mobile",
    "ios",
    "android",
    "desktop",
    "docs",
    "infra",
    "worker",
    "workers",
    "functions",
    "packages",
    "lib",
    "libs",
    "shared",
    "common",
    "admin",
    "landing",
    "scripts",
    "db",
    "database",
    "service",
    "services",
];
/// Words that many projects' names start with.
const COMMON: &[&str] = &[
    "agent",
    "agents",
    "agentic",
    "agency",
    "ai",
    "app",
    "apps",
    "api",
    "auto",
    "awesome",
    "backend",
    "base",
    "blog",
    "bot",
    "browser",
    "chat",
    "chatgpt",
    "chrome",
    "claude",
    "cloud",
    "code",
    "codex",
    "copy",
    "core",
    "create",
    "dashboard",
    "data",
    "demo",
    "discord",
    "docs",
    "draft",
    "example",
    "examples",
    "fast",
    "final",
    "first",
    "frontend",
    "game",
    "gemini",
    "github",
    "google",
    "hack",
    "hackathon",
    "hello",
    "home",
    "landing",
    "live",
    "local",
    "main",
    "marketing",
    "mini",
    "mobile",
    "mono",
    "music",
    "my",
    "new",
    "news",
    "next",
    "nextjs",
    "node",
    "notes",
    "open",
    "openai",
    "personal",
    "photo",
    "plugin",
    "portal",
    "portfolio",
    "product",
    "project",
    "prototype",
    "python",
    "quick",
    "react",
    "repo",
    "research",
    "rust",
    "sales",
    "sample",
    "scratch",
    "server",
    "setup",
    "shared",
    "simple",
    "site",
    "skill",
    "skills",
    "slack",
    "small",
    "smart",
    "social",
    "starter",
    "super",
    "team",
    "template",
    "test",
    "tests",
    "the",
    "tiny",
    "tool",
    "tools",
    "untitled",
    "video",
    "voice",
    "web",
    "website",
    "work",
    "world",
];

/// The words of a name: "RedAlert-web" is red, alert, web.
fn words(name: &str) -> Vec<String> {
    let mut spaced = String::new();
    let mut lower = false;
    for c in name.chars() {
        if lower && c.is_ascii_uppercase() {
            spaced.push(' ');
        }
        lower = c.is_ascii_lowercase();
        spaced.push(c);
    }
    let words = spaced.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|w| !w.is_empty()).map(str::to_lowercase);
    words.collect()
}

/// A name without case, spaces or dashes.
pub(crate) fn plain(name: &str) -> String {
    match words(name).concat() {
        plain if plain.is_empty() => name.to_string(),
        plain => plain,
    }
}

fn vague(name: &str) -> bool {
    let number = |w: &str| w.chars().count() == 1 || w.bytes().all(|b| b.is_ascii_digit());
    let says_little = |w: &String| {
        let w = w.as_str();
        PARTS.contains(&w) || COMMON.contains(&w) || number(w)
    };
    words(name).iter().all(says_little)
}

/// The name most of them give, if at least 4 in 5 do.
fn majority<'n>(names: impl Iterator<Item = &'n str>) -> Option<String> {
    let mut count: BTreeMap<String, (usize, &str)> = BTreeMap::new();
    let mut all = 0;
    for name in names {
        count.entry(name.to_lowercase()).or_insert((0, name)).0 += 1;
        all += 1;
    }
    let (most, name) = count.into_values().max_by_key(|c| c.0)?;
    (most * 5 >= all * 4).then(|| name.to_string())
}

/// A folder and what a session did there, once its paths are cleaned.
struct Done {
    ts: i64,
    from: Option<usize>,
    place: usize,
    wrote: bool,
    times: u32,
}

/// Which place each request's spend goes to, or the folder and why it goes
/// to none.
pub(crate) type Goes = Result<usize, (String, &'static str)>;

impl<'a> Sorter<'a> {
    pub(crate) fn new(disk: &'a Disk, was: &'a BTreeMap<String, Was>) -> Self {
        Sorter {
            disk,
            was,
            opened: HashSet::new(),
            trees: HashMap::new(),
            places: Vec::new(),
            by_key: HashMap::new(),
            joined: Vec::new(),
            led: HashMap::new(),
            asks: Vec::new(),
        }
    }

    /// Sorts the requests that logs hold, and `saved`, the folders and
    /// dollars of days whose logs are gone. Returns where each one goes.
    pub(crate) fn sort(
        &mut self,
        found: &Found,
        saved: &[(&str, f64)],
        said: &[Said],
    ) -> (Vec<Goes>, Vec<Goes>) {
        let p = &self.disk.paths;
        let mut cleaned: HashMap<&str, Option<String>> = HashMap::new();
        let mut opened: HashSet<(&str, &str)> = HashSet::new();
        for r in &found.requests {
            let folder = cleaned
                .entry(r.folder)
                .or_insert_with(|| p.clean(r.folder, None));
            // Requests are in time order, so this is where it was opened.
            if let (Some(folder), true) = (folder, opened.insert((r.agent, &r.session))) {
                self.opened.insert(p.key(made_in(folder)));
            }
        }
        for (folder, _) in saved {
            self.opened.insert(p.key(folder));
        }
        let folder = |raw: &str| cleaned.get(raw)?.as_deref();

        // The folders sessions touched, each once: logs name the same ones over
        // and over. In a set order, since the first place found leads a project.
        let touches = found.traces.values().flat_map(|t| &t.touches);
        let touched: HashSet<(&str, &str)> = touches.map(|t| (t.from, t.dir)).collect();
        let mut touched: Vec<_> = touched.into_iter().collect();
        touched.sort_unstable();
        let touched: Vec<_> = touched
            .into_iter()
            .filter_map(|(from, dir)| {
                let clean = p.clean(from, None);
                let at = p.clean(dir, clean.as_deref()).or_else(|| clean.clone())?;
                Some(((from, dir), clean, at))
            })
            .collect();
        let mut all: Vec<&str> = cleaned.values().flatten().map(String::as_str).collect();
        all.extend(touched.iter().filter_map(|t| t.1.as_deref()));
        all.extend(touched.iter().map(|t| t.2.as_str()));
        all.extend(saved.iter().map(|s| s.0));
        all.sort_unstable();
        all.dedup();
        self.list_worktrees(&all);

        // The places, those that sessions were opened in first: a project is
        // told by where work began before where it went.
        let mut runs: BTreeMap<usize, BTreeSet<(&str, &str)>> = BTreeMap::new();
        for r in &found.requests {
            if let Some(at) = folder(r.folder).and_then(|f| self.place(f)) {
                self.places[at].usd += dollars(r);
                runs.entry(at).or_default().insert((r.agent, &r.session));
            }
        }
        for (folder, usd) in saved {
            if let Some(at) = self.place(folder) {
                self.places[at].usd += usd;
            }
        }
        let mut touched_at: HashMap<(&str, &str), (Option<usize>, usize)> = HashMap::new();
        for (touch, from, at) in &touched {
            let from = from.as_ref().and_then(|f| self.place(f));
            if let Some(at) = self.place(at) {
                touched_at.insert(*touch, (from, at));
            }
        }

        let traces = found.traces.iter();
        let traces = traces.map(|((agent, session), t)| ((*agent, session.as_str()), t));
        let traces: HashMap<(&str, &str), &Trace> = traces.collect();
        // What each session did, in its folders.
        let did = |t: &Trace| {
            let done = t.touches.iter().filter_map(|t| {
                let &(from, place) = touched_at.get(&(t.from, t.dir))?;
                Some(Done {
                    ts: t.ts,
                    from,
                    place,
                    wrote: t.wrote,
                    times: t.times,
                })
            });
            let mut done: Vec<Done> = done.collect();
            done.sort_by_key(|d| d.ts);
            done
        };
        let did = traces.iter().map(|(run, t)| (*run, did(t))).collect();
        self.name_repos(&runs, &traces);
        self.find_one_offs();
        self.take_marks(said);
        self.join_all();
        self.take_pairs(said);
        self.take_one_offs(said);
        self.drop_answered(said);

        let goes = self.follow(found, &folder, &did, &traces);
        let saved = saved.iter().map(|(folder, _)| self.goes(folder)).collect();
        (goes, saved)
    }

    fn goes(&mut self, folder: &str) -> Goes {
        match self.lead(folder) {
            Ok(at) => Ok(at),
            Err(why) => Err((folder.to_string(), why)),
        }
    }

    fn list_worktrees(&mut self, folders: &[&str]) {
        let p = &self.disk.paths;
        let mut looked = HashSet::new();
        for folder in folders {
            for up in p.up(folder) {
                if p.inside(&p.home, up) || !looked.insert(p.key(up)) {
                    break;
                }
                if let Some(git) = self.disk.git(up) {
                    for tree in self.disk.worktrees(&git) {
                        self.trees.insert(p.key(&tree), git.main.clone());
                    }
                }
            }
        }
    }

    // ---------- from a folder to its place ----------

    fn lead(&mut self, folder: &str) -> Result<usize, &'static str> {
        if let Some(known) = self.led.get(folder) {
            return *known;
        }
        let led = self.find(folder);
        self.led.insert(folder.to_string(), led);
        led
    }

    pub(crate) fn place(&mut self, folder: &str) -> Option<usize> {
        self.lead(folder).ok()
    }

    fn add(&mut self, path: &str, git: Option<Git>, gone: bool) -> usize {
        let key = self.disk.paths.key(path);
        if let Some(&at) = self.by_key.get(&key) {
            return at;
        }
        let at = self.places.len();
        self.places.push(Place {
            path: path.to_string(),
            repo: git.as_ref().and_then(|g| g.repos.first().cloned()),
            git,
            gone,
            family: None,
            shared: None,
            own: None,
            no_project: false,
            one_off: false,
            usd: 0.0,
        });
        self.by_key.insert(key, at);
        self.joined.push(at);
        at
    }

    /// The place, or why there is none.
    fn find(&mut self, folder: &str) -> Result<usize, &'static str> {
        let disk = self.disk;
        let p = &disk.paths;
        // Git first, short of the home folder or a folder of projects: some
        // people keep those in git. A submodule is part of the repo that
        // holds it.
        for up in p.up(folder) {
            if p.inside(&p.home, up) {
                break;
            }
            if let Some(git) = disk.git(up).filter(|g| !g.submodule) {
                if !disk.shelf_in_git(up) {
                    return Ok(self.add(up, Some(git), false));
                }
            }
        }
        for up in p.up(folder) {
            let key = p.key(up);
            if let Some(main) = self.trees.get(&key).cloned() {
                return Ok(self.add(up, disk.git(&main), true));
            }
            if let Some(was) = self.was.get(up).filter(|_| !disk.there(up)) {
                let git = was.main.as_deref().and_then(|main| disk.git(main));
                let at = self.add(up, git, true);
                let repo = &mut self.places[at].repo;
                *repo = repo.take().or(was.repo.clone());
                return Ok(at);
            }
        }
        if temporary(&p.key(folder), p.windows) {
            return Err("a temporary folder");
        }
        let mut line: Vec<&str> = p.up(made_in(folder)).collect();
        line.reverse();
        let Some(first) = line.iter().position(|up| !disk.shelf(up)) else {
            let why = match p.key(folder) == p.key(&p.home) {
                true => "your home folder",
                false => "a general folder, not one project",
            };
            return Err(why);
        };
        let below = &line[first..];
        if system_name(p.name(below[0])) {
            if let Some(tree) = codex_worktree(folder, p.sep()) {
                return Ok(self.add(tree, None, true));
            }
            return Err("a system or tool folder");
        }
        // Outside git: the folder with the project's files, or else the one a
        // session was opened in.
        let marked = below.iter().find(|up| disk.marked(up));
        let opened = || below.iter().find(|up| self.opened.contains(&p.key(up)));
        let root = marked.or_else(opened).unwrap_or(&below[0]).to_string();
        let gone = !disk.there(&root);
        Ok(self.add(&root, None, gone))
    }

    // ---------- from places to projects ----------

    pub(crate) fn root(&self, mut at: usize) -> usize {
        while self.joined[at] != at {
            at = self.joined[at];
        }
        at
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        if a != b && self.places[a].own == self.places[b].own {
            self.joined[b] = a;
        }
    }

    pub(crate) fn name(&self, at: usize) -> &str {
        let place = &self.places[at];
        match (&place.repo, &place.git) {
            (Some(repo), _) => repo_name(repo),
            (None, Some(git)) => self.disk.paths.name(&git.main),
            (None, None) => self.disk.paths.name(&place.path),
        }
    }

    pub(crate) fn owner(&self, at: usize) -> Option<String> {
        let repo = self.places[at].repo.as_deref()?;
        Some(repo.split('/').next()?.to_lowercase())
    }

    /// A folder that is gone, or never was in git: what the logs say its repo
    /// was.
    fn name_repos(
        &mut self,
        runs: &BTreeMap<usize, BTreeSet<(&str, &str)>>,
        traces: &HashMap<(&str, &str), &Trace>,
    ) {
        let mut told: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (folder, repo) in self.told(traces) {
            if let Some(at) = self.place(&folder) {
                told.entry(at).or_default().push(repo);
            }
        }
        for at in 0..self.places.len() {
            let place = &self.places[at];
            if place.git.is_some() || place.repo.is_some() {
                continue;
            }
            let codex = told.get(&at).into_iter().flatten();
            let codex = majority(codex.map(String::as_str));
            let pulls = runs.get(&at).into_iter().flatten();
            let pulls = pulls.filter_map(|run| traces.get(run));
            let pulls = pulls.flat_map(|t| t.pulls.iter().copied());
            let repo = codex.or_else(|| majority(pulls).filter(|_| place.gone));
            self.places[at].repo = repo;
        }
    }

    /// The repo Codex noted for each folder it was opened in.
    fn told(&self, traces: &HashMap<(&str, &str), &Trace>) -> Vec<(String, String)> {
        let p = &self.disk.paths;
        let origins = traces.values().flat_map(|t| &t.origins);
        let mut told: Vec<(String, String)> = origins
            .filter_map(|(folder, repo)| Some((p.clean(folder, None)?, repo.to_string())))
            .collect();
        told.sort();
        told
    }

    pub(crate) fn is(&self, at: usize, says: &str) -> bool {
        let p = &self.disk.paths;
        let place = &self.places[at];
        if says == ONE_OFFS {
            return place.one_off && place.own.is_none();
        }
        let repo = place.repo.as_ref();
        repo.is_some_and(|r| r.eq_ignore_ascii_case(says)) || p.key(&place.path) == p.key(says)
    }

    pub(crate) fn named(&self, says: &str) -> Vec<usize> {
        let all = 0..self.places.len();
        all.filter(|&at| self.is(at, says)).collect()
    }

    /// The place an answer names. Several can share a repo, so one whose own
    /// name it is comes first.
    pub(crate) fn called(&self, says: &str) -> Option<usize> {
        if says == ONE_OFFS {
            return self.loose().first().copied();
        }
        let named = self.named(says);
        let key = self.key(says);
        let own = |at: &&usize| self.key(&self.places[**at].says()) == key;
        named.iter().find(own).or(named.first()).copied()
    }

    pub(crate) fn key(&self, path: &str) -> String {
        self.disk.paths.key(path)
    }

    pub(crate) fn short(&self, path: &str) -> String {
        self.disk.paths.short(path)
    }

    /// The owner of a project's repos: of its main one, or of any.
    pub(crate) fn owner_of(&self, root: usize, top: usize) -> Option<String> {
        let owner = |at: usize| Some(printable(self.places[at].repo.as_ref()?.split('/').next()?));
        let all = (0..self.places.len()).filter(|&at| self.root(at) == root);
        owner(top).or_else(|| all.filter_map(owner).next())
    }

    fn take_marks(&mut self, said: &[Said]) {
        for s in said {
            match s {
                Said::Own { of } => {
                    for at in self.named(of) {
                        self.places[at].own = Some(plain(self.name(at)));
                    }
                }
                Said::NotAProject { of } => {
                    for at in self.named(of) {
                        self.places[at].no_project = true;
                    }
                }
                _ => {}
            }
        }
    }

    /// The folders made for one chat or one try. One that names a repo, or was
    /// copied from one here, is that repo's.
    fn find_one_offs(&mut self) {
        let p = &self.disk.paths;
        for place in &mut self.places {
            let told = place.repo.is_some()
                || place
                    .git
                    .as_ref()
                    .is_some_and(|g| g.from.is_some() || p.key(&g.main) != p.key(&place.path));
            place.one_off = !told
                && (oneoff::made_up(p.name(&place.path))
                    || temporary(&p.key(&place.path), p.windows));
        }
    }

    /// The one-off folders that nothing ties to a project.
    fn loose(&self) -> Vec<usize> {
        let real: HashSet<usize> = (0..self.places.len())
            .filter(|&at| !self.is(at, ONE_OFFS))
            .map(|at| self.root(at))
            .collect();
        let mut all = self.named(ONE_OFFS);
        all.retain(|&at| !real.contains(&self.root(at)));
        all
    }

    /// Whether a project is the one of all one-off folders.
    pub(crate) fn one_offs(&self, root: usize) -> bool {
        let mut all = (0..self.places.len()).filter(|&at| self.root(at) == root);
        all.all(|at| self.is(at, ONE_OFFS))
    }

    /// Whether the person made a place its own project after answer `i`.
    fn split_since(&self, said: &[Said], i: usize, at: usize) -> bool {
        let mut later = said[i + 1..].iter();
        later.any(|s| matches!(s, Said::Own { of } if self.is(at, of)))
    }

    /// Whether answer `i` is the last that says where a place belongs. What is
    /// said of all one-off folders is not about one.
    pub(crate) fn last_word(&self, said: &[Said], i: usize, at: usize) -> bool {
        !said[i + 1..].iter().any(|s| match s {
            Said::Own { of } | Said::Same { a: of, .. } => of != ONE_OFFS && self.is(at, of),
            _ => false,
        })
    }

    /// Joins what the person joined, unless they said otherwise since.
    fn take_pairs(&mut self, said: &[Said]) {
        // What was joined to one that was split off since stays together.
        let mut left: HashMap<usize, usize> = HashMap::new();
        for (i, s) in said.iter().enumerate() {
            let Said::Same { a, b } = s else {
                continue;
            };
            if a == ONE_OFFS || b == ONE_OFFS {
                continue;
            }
            let mut from = self.named(a);
            from.retain(|&at| self.last_word(said, i, at));
            let to = self.named(b);
            for at in from {
                match to.iter().find(|&&to| !self.split_since(said, i, to)) {
                    Some(&to) => self.put(at, to),
                    None if to.is_empty() => {}
                    None => self.put(at, *left.entry(to[0]).or_insert(at)),
                }
            }
        }
    }

    /// Joins, also what the person set apart before.
    fn put(&mut self, at: usize, to: usize) {
        let (at, to) = (self.root(at), self.root(to));
        self.joined[at] = to;
    }

    /// Makes one project of the one-off folders, since a budget each would
    /// bury the real ones: those that nothing ties to a project, and those the
    /// person put there. All of them can be put into another project.
    fn take_one_offs(&mut self, said: &[Said]) {
        for (i, s) in said.iter().enumerate() {
            let Said::Same { a, b } = s else {
                continue;
            };
            if b == ONE_OFFS {
                let of = self.named(a).into_iter();
                let of = of.filter(|&at| self.last_word(said, i, at));
                let of: HashSet<usize> = of.map(|at| self.root(at)).collect();
                for at in 0..self.places.len() {
                    if of.contains(&self.root(at)) && !self.split_since(said, i, at) {
                        self.places[at].one_off = true;
                        self.places[at].own = None;
                    }
                }
            }
        }
        let loose = self.loose();
        for &at in loose.iter().skip(1) {
            self.join(loose[0], at);
        }
        let last = said.iter().enumerate().rev().find_map(|(i, s)| match s {
            Said::Same { a, b } if a == ONE_OFFS => Some((i, b)),
            _ => None,
        });
        if let (Some(&first), Some((i, b))) = (loose.first(), last) {
            let to = self.named(b);
            if let Some(&to) = to.iter().find(|&&to| !self.split_since(said, i, to)) {
                self.put(first, to);
            }
        }
    }

    /// What the person said of which folders belong together, but for what
    /// they undid by a later answer.
    pub(crate) fn in_force<'s>(&self, said: &'s [Said]) -> Vec<&'s Said> {
        let roots = |of: &str| -> HashSet<usize> {
            self.named(of).iter().map(|&at| self.root(at)).collect()
        };
        let holds = |i: usize, s: &Said| match s {
            // One whose folders no log names any more may hold again.
            Said::Same { a, b } => {
                let (x, y) = (roots(a), roots(b));
                x.is_empty() || y.is_empty() || !x.is_disjoint(&y)
            }
            Said::Own { of } => {
                let of = self.named(of);
                of.is_empty() || of.iter().any(|&at| self.last_word(said, i, at))
            }
            _ => s.sorts(),
        };
        let all = said.iter().enumerate();
        all.filter(|(i, s)| holds(*i, s)).map(|(_, s)| s).collect()
    }

    fn join_all(&mut self) {
        let all = 0..self.places.len();
        let p = &self.disk.paths;
        // Copies of one repo, and worktrees of one copy.
        let mut repos: HashMap<String, usize> = HashMap::new();
        for at in all.clone() {
            let place = &self.places[at];
            let git = place.git.iter().flat_map(|g| &g.repos);
            let names: BTreeSet<String> = place
                .repo
                .iter()
                .chain(git)
                .map(|r| r.to_lowercase())
                .collect();
            for name in names {
                match repos.get(&name) {
                    Some(&first) => self.join(first, at),
                    None => {
                        repos.insert(name, at);
                    }
                }
            }
        }
        let mut mains: HashMap<String, usize> = HashMap::new();
        for at in all.clone() {
            if let Some(git) = &self.places[at].git {
                match mains.get(&p.key(&git.main)) {
                    Some(&first) => self.join(first, at),
                    None => {
                        mains.insert(p.key(&git.main), at);
                    }
                }
            }
        }
        for at in all.clone() {
            let from = self.places[at].git.as_ref().and_then(|g| g.from.clone());
            if let Some(to) = from.and_then(|from| self.known(&from)) {
                self.join(to, at);
            }
        }
        // Two whose files use only each other are one project. A folder that
        // many use, or that uses many, is not.
        let mut uses: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for at in all.clone().filter(|&at| !self.places[at].gone) {
            for link in self.disk.links(&self.places[at].path) {
                let Some(to) = self.known(&link) else {
                    continue;
                };
                let (x, y) = (self.root(at), self.root(to));
                if x != y {
                    uses.entry(x).or_default().insert(y);
                    uses.entry(y).or_default().insert(x);
                }
            }
        }
        for (&x, with) in &uses {
            for &y in with
                .iter()
                .filter(|y| with.len() == 1 && uses[y].len() == 1)
            {
                self.join(x, y);
            }
        }
        self.ask_moved();
        self.join_nested();
        self.join_names();
        self.ask_owners();
    }

    /// The place a folder leads to, if a session was there.
    fn known(&self, folder: &str) -> Option<usize> {
        let p = &self.disk.paths;
        let key = p.key(folder);
        let at = p.up(&key).find_map(|up| self.by_key.get(up));
        at.copied()
    }

    fn roots(&self, of: impl Fn(usize) -> bool) -> Vec<usize> {
        let all = (0..self.places.len()).filter(|&at| of(at));
        let roots: BTreeSet<usize> = all.map(|at| self.root(at)).collect();
        roots.into_iter().collect()
    }

    /// A gone folder with the name of one that is still known: it was moved,
    /// or it was a copy, or another project altogether.
    fn ask_moved(&mut self) {
        let p = &self.disk.paths;
        for at in 0..self.places.len() {
            let place = &self.places[at];
            let folder = p.name(&place.path);
            if !place.gone || place.repo.is_some() || place.git.is_some() || vague(folder) {
                continue;
            }
            let (mine, name) = (self.root(at), plain(folder));
            let same = |x: usize| {
                let other = &self.places[x];
                self.root(x) != mine
                    && (other.repo.is_some() || !other.gone)
                    && [p.name(&other.path), self.name(x)]
                        .iter()
                        .any(|n| plain(n) == name)
            };
            let with = self.roots(same);
            // Codex names a worktree it makes after the repo it is of.
            if with.len() == 1 && codex_worktree(&place.path, p.sep()).is_some() {
                self.join(with[0], at);
            } else if !with.is_empty() {
                self.asks.push(Ask {
                    about: vec![at],
                    with,
                    why: "The folder is gone, and only its name matches.",
                });
            }
        }
    }

    /// One inside another, or the parts of one app side by side.
    fn join_nested(&mut self) {
        let disk = self.disk;
        let p = &disk.paths;
        for at in 0..self.places.len() {
            let path = self.places[at].path.clone();
            for up in p.up(p.above(&path)) {
                if disk.shelf(up) {
                    break;
                }
                let near: Vec<usize> = (0..self.places.len())
                    .filter(|&x| x != at && p.key(&self.places[x].path) != p.key(up))
                    .filter(|&x| p.inside(&self.places[x].path, up))
                    .collect();
                if let Some(&outer) = self.by_key.get(&p.key(up)) {
                    let (mine, other) = (&self.places[at], &self.places[outer]);
                    let one = match &mine.repo {
                        Some(repo) => other.repo.as_ref() == Some(repo),
                        None => other.git.is_some() || mine.git.is_none(),
                    };
                    if one {
                        self.join(outer, at);
                    }
                    break;
                }
                let part = |x: usize| {
                    let name = p.name(&self.places[x].path).to_lowercase();
                    PARTS.contains(&name.as_str())
                };
                let whole = disk.has_manifest(up);
                let parts: Vec<usize> = near
                    .iter()
                    .copied()
                    .filter(|&x| whole || (part(at) && part(x)))
                    .collect();
                for x in parts {
                    if self.root(at) != self.root(x) {
                        self.join(at, x);
                        self.places[at].shared.get_or_insert(p.name(up).to_string());
                    }
                }
                if !near.is_empty() {
                    break;
                }
            }
        }
    }

    /// Repos of one owner whose names start alike are one product. A folder
    /// that names no owner may go with them: that is asked.
    fn join_names(&mut self) {
        let mut stems: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for at in 0..self.places.len() {
            let stem = words(self.name(at)).into_iter().next();
            let telling = |s: &String| {
                s.chars().count() >= 4
                    && !COMMON.contains(&s.as_str())
                    && !s.bytes().all(|b| b.is_ascii_digit())
            };
            if let Some(stem) = stem.filter(telling) {
                stems.entry(stem).or_default().push(at);
            }
        }
        for (stem, places) in stems {
            let owners: BTreeSet<String> = places.iter().filter_map(|&at| self.owner(at)).collect();
            for owner in &owners {
                let of: Vec<usize> = places
                    .iter()
                    .copied()
                    .filter(|&at| self.owner(at).as_ref() == Some(owner))
                    .collect();
                for &at in &of[1..] {
                    if self.root(of[0]) != self.root(at) {
                        self.join(of[0], at);
                        self.places[of[0]].family = Some(stem.clone());
                    }
                }
            }
            let Some(&with) = places.iter().find(|&&at| self.owner(at).is_some()) else {
                continue;
            };
            let with = self.root(with);
            let asked: HashSet<usize> = self.asks.iter().flat_map(|a| a.about.clone()).collect();
            let loose = |at: &usize| {
                let place = &self.places[*at];
                place.repo.is_none()
                    && (place.git.is_some() || place.gone)
                    && self.root(*at) != with
                    && !asked.contains(at)
            };
            let about: Vec<usize> = places.iter().copied().filter(loose).collect();
            if owners.len() == 1 && !about.is_empty() {
                self.asks.push(Ask {
                    about,
                    with: vec![with],
                    why: "Only the names match.",
                });
            }
        }
    }

    /// One repo name under two owners: a fork, or two projects.
    fn ask_owners(&mut self) {
        let mut names: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for at in (0..self.places.len()).filter(|&at| self.places[at].repo.is_some()) {
            if !vague(self.name(at)) {
                names.entry(plain(self.name(at))).or_default().push(at);
            }
        }
        for places in names.into_values() {
            let usd = |root: usize| -> f64 {
                let all = (0..self.places.len()).filter(|&x| self.root(x) == root);
                all.map(|x| self.places[x].usd).sum()
            };
            let mut roots = self.roots(|at| places.contains(&at));
            roots.sort_by(|a, b| usd(*b).total_cmp(&usd(*a)));
            for &root in roots.iter().skip(1) {
                let about = places.iter().copied().filter(|&at| self.root(at) == root);
                self.asks.push(Ask {
                    about: about.collect(),
                    with: vec![roots[0]],
                    why: "Two repo owners have one with this name.",
                });
            }
        }
    }

    /// Takes out what the person has answered.
    fn drop_answered(&mut self, said: &[Said]) {
        let mut asks = std::mem::take(&mut self.asks);
        for ask in &mut asks {
            ask.with = ask.with.iter().map(|&w| self.root(w)).collect();
            ask.with.dedup();
            let settled = |at: usize| {
                let (place, root) = (&self.places[at], self.root(at));
                // A folder beside it can say whose it is.
                let told = |x: usize| self.root(x) == root && self.places[x].repo.is_some();
                place.no_project
                    || place.own.is_some()
                    || self.is(at, ONE_OFFS)
                    || ask.with.contains(&root)
                    || (place.repo.is_none() && (0..self.places.len()).any(told))
            };
            ask.about.retain(|&at| !settled(at));
            let differs = |at: usize, with: usize| {
                said.iter().any(|s| match s {
                    Said::Different { a, b } => [(a, b), (b, a)].iter().any(|(a, b)| {
                        self.is(at, a) && self.named(b).iter().any(|&x| self.root(x) == with)
                    }),
                    _ => false,
                })
            };
            let about = ask.about.clone();
            ask.with
                .retain(|&w| !about.iter().all(|&at| differs(at, w)));
        }
        // One question for all the folders that may belong to one project.
        for ask in asks {
            if ask.about.is_empty() || ask.with.is_empty() {
                continue;
            }
            let same = |a: &&mut Ask| a.with == ask.with && a.why == ask.why;
            match self.asks.iter_mut().find(same) {
                Some(before) => before.about.extend(ask.about),
                None => self.asks.push(ask),
            }
        }
    }

    // ---------- which place each dollar goes to ----------

    /// Work moves a session's dollars only to a real project, not to a folder
    /// it merely saved a file in.
    fn solid(&self, at: usize) -> bool {
        let place = &self.places[at];
        place.repo.is_some() || place.git.is_some() || self.disk.marked(&place.path)
    }

    fn follow<'f>(
        &mut self,
        found: &Found,
        folder: &impl Fn(&str) -> Option<&'f str>,
        did: &HashMap<(&str, &str), Vec<Done>>,
        traces: &HashMap<(&str, &str), &Trace>,
    ) -> Vec<Goes> {
        let mut told: HashMap<String, Vec<String>> = HashMap::new();
        for (folder, repo) in self.told(traces) {
            told.entry(folder).or_default().push(repo);
        }
        let mut elsewhere: HashMap<(&str, &str, usize), Option<usize>> = HashMap::new();
        let mut work: HashMap<(&str, &str), Vec<(i64, usize)>> = HashMap::new();
        let mut goes = Vec::with_capacity(found.requests.len());
        for r in &found.requests {
            let run = (r.agent, r.session.as_str());
            let done = || did.get(&run).map_or(&[][..], Vec::as_slice);
            let Some(folder) = folder(r.folder) else {
                goes.push(Err((String::new(), "its log names no folder")));
                continue;
            };
            let at = match self.lead(folder) {
                Ok(at) => {
                    let known = elsewhere.entry((run.0, run.1, at));
                    let to = *known.or_insert_with(|| self.worked_elsewhere(at, done()));
                    goes.push(Ok(to.unwrap_or(at)));
                    continue;
                }
                Err(why) => why,
            };
            // Opened in no project: the one it was reading or changing files
            // in at the time.
            let work = work.entry(run).or_insert_with(|| self.worked_on(done()));
            let latest = work[..work.partition_point(|w| w.0 <= r.ts)].last();
            let repo = |names: Option<String>| {
                let name = names?;
                let named = self.named(&name);
                named.into_iter().next()
            };
            let to = latest.or(work.first()).map(|w| w.1);
            let to = to.or_else(|| {
                let noted = told.get(folder).into_iter().flatten();
                repo(majority(noted.map(String::as_str)))
            });
            let to = to.or_else(|| {
                let pulls = traces.get(&run).into_iter().flat_map(|t| &t.pulls);
                repo(majority(pulls.copied()))
            });
            goes.push(to.ok_or_else(|| (folder.to_string(), at)));
        }
        goes
    }

    /// Opened in one project, but every file it changed is another's.
    fn worked_elsewhere(&self, at: usize, done: &[Done]) -> Option<usize> {
        let here = self.root(at);
        let mut wrote: BTreeMap<usize, u32> = BTreeMap::new();
        for d in done.iter().filter(|d| d.wrote && d.from == Some(at)) {
            *wrote.entry(d.place).or_default() += d.times;
        }
        wrote.retain(|&to, _| self.root(to) == here || self.solid(to));
        let roots: BTreeSet<usize> = wrote.keys().map(|&to| self.root(to)).collect();
        let times: u32 = wrote.values().sum();
        if roots.len() != 1 || roots.contains(&here) || times < 3 {
            return None;
        }
        wrote.into_iter().max_by_key(|w| w.1).map(|w| w.0)
    }

    /// When a session worked on which real project: by the files it changed,
    /// else by those it read.
    fn worked_on(&self, done: &[Done]) -> Vec<(i64, usize)> {
        let firm = |d: &&Done| self.solid(d.place);
        let list = |of: Vec<&Done>| of.iter().map(|d| (d.ts, d.place)).collect::<Vec<_>>();
        let wrote = list(done.iter().filter(|d| d.wrote).filter(firm).collect());
        if !wrote.is_empty() {
            return wrote;
        }
        match list(done.iter().filter(firm).collect()) {
            read if !read.is_empty() => read,
            _ => list(done.iter().filter(|d| d.wrote).collect()),
        }
    }

    // ---------- what the page shows ----------

    /// The name for a project: `at` is where most of its spend went.
    pub(crate) fn title(&self, at: usize) -> String {
        let root = self.root(at);
        if self.one_offs(root) {
            return "One-off folders".into();
        }
        let all = (0..self.places.len()).filter(|&x| self.root(x) == root);
        let all: Vec<&Place> = all.map(|x| &self.places[x]).collect();
        let family = all.iter().find_map(|p| p.family.as_deref());
        let shared = || all.iter().find_map(|p| p.shared.as_deref());
        match printable(family.or_else(shared).unwrap_or(self.name(at))) {
            name if name.is_empty() => "(no name)".into(),
            name => name,
        }
    }

    /// What tells two projects of one name apart.
    pub(crate) fn whose(&self, at: usize) -> String {
        let p = &self.disk.paths;
        match self.places[at]
            .repo
            .as_deref()
            .and_then(|r| r.split('/').next())
        {
            Some(owner) => printable(owner),
            None => format!("in {}", printable(p.name(p.above(&self.places[at].path)))),
        }
    }

    /// The part of a project that a place is: its repo's first copy.
    pub(crate) fn part(&self, at: usize) -> String {
        let p = &self.disk.paths;
        let place = &self.places[at];
        let folder = match &place.git {
            Some(git) => p.name(&git.main),
            None if place.repo.is_some() => self.name(at),
            None => p.name(&place.path),
        };
        printable(folder)
    }

    /// What each folder was, for when it is gone: a repo, or else a project
    /// folder with spend.
    pub(crate) fn remember(&self) -> impl Iterator<Item = (String, Was)> + '_ {
        let known = self
            .places
            .iter()
            .filter(|p| p.repo.is_some() || p.git.is_some() || p.usd > 0.0);
        known.map(|place| {
            let was = Was {
                repo: place.repo.clone(),
                main: place.git.as_ref().map(|g| g.main.clone()),
            };
            (place.path.clone(), was)
        })
    }

    /// Repos that sit beside the known ones and have no spend here. `shown`
    /// are the names the page has already: one name twice says nothing. A
    /// temporary or tool folder is passed over unopened, since such folders
    /// can hold thousands of repos that were made for one test each.
    pub(crate) fn beside(&self, shown: &HashSet<String>) -> Vec<String> {
        let p = &self.disk.paths;
        let live = self.places.iter().filter(|place| !place.gone);
        let shelves = live.filter_map(|place| Some(p.above(&place.git.as_ref()?.main)));
        let passing = |shelf: &str| {
            temporary(&p.key(shelf), p.windows)
                || p.up(shelf)
                    .any(|up| p.above(up) != up && system_name(p.name(up)))
        };
        let shelves: BTreeSet<&str> = shelves.filter(|shelf| !passing(shelf)).collect();
        let mains = self.places.iter().filter_map(|place| place.git.as_ref());
        let mains: HashSet<String> = mains.map(|g| p.key(&g.main)).collect();
        let repos = self.places.iter().filter_map(|place| place.repo.as_ref());
        let repos: HashSet<String> = repos.map(|r| r.to_lowercase()).collect();
        let mut names = BTreeMap::new();
        for shelf in shelves {
            for name in self.disk.folders(shelf) {
                if shelf_name(&name) || oneoff::made_up(&name) || shown.contains(&plain(&name)) {
                    continue;
                }
                let folder = p.join(shelf, &name);
                let Some(git) = self.disk.git(&folder) else {
                    continue;
                };
                // Neither another copy nor a worktree of one that has spend.
                let known = mains.contains(&p.key(&git.main))
                    || git.repos.iter().any(|r| repos.contains(&r.to_lowercase()));
                if !known && git.main == folder {
                    names.entry(plain(&name)).or_insert(printable(&name));
                }
            }
        }
        names.into_values().collect()
    }
}

fn dollars(r: &Req) -> f64 {
    r.cost.map_or(0.0, |c| c.iter().sum::<f64>() / 100.0)
}

/// The folder a Claude Code worktree was made in.
fn made_in(folder: &str) -> &str {
    let found = [r"\.claude\worktrees\", "/.claude/worktrees/"];
    let at = found.iter().filter_map(|f| folder.find(f)).min();
    at.map_or(folder, |at| &folder[..at])
}

/// `~/.codex/worktrees/<id>/<name>`, as Codex makes them.
fn codex_worktree(folder: &str, sep: char) -> Option<&str> {
    let start = format!("{sep}.codex{sep}worktrees{sep}");
    let at = folder.find(&start)? + start.len();
    let (id, rest) = folder[at..].split_once(sep)?;
    let name = rest.split(sep).next().filter(|n| !n.is_empty())?;
    Some(&folder[..at + id.len() + sep.len_utf8() + name.len()])
}

fn temporary(key: &str, windows: bool) -> bool {
    if windows {
        return format!(r"{key}\").contains(r"\appdata\local\temp\");
    }
    let key = format!("{key}/");
    let key = key.strip_prefix("/private").unwrap_or(&key);
    key.starts_with("/tmp/") || key.starts_with("/var/folders/")
}
