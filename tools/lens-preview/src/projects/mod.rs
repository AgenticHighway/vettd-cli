//! Projects and their budgets, on the live page. Lens finds the projects in
//! the folders that the logs name (`sort`), keeps daily totals so that spend
//! outlives the logs (`days`), works out a budget for each (`budget`), and
//! keeps what the person says about them (`answers`).
//!
//! All of it stays in `~/.vettd/lens` on this computer, in three files:
//! `days.json`, `answers.json`, and `status.json`, which tells the status
//! line which folders' projects have passed a warning.

pub(crate) mod answers;
mod budget;
mod days;
mod disk;
mod oneoff;
mod paths;
mod sort;
#[cfg(test)]
mod tests;

pub(crate) use paths::repo_of;

use crate::data::{civil_from_days, days_from_civil};
use crate::local::{date, Found, Req, Zone};
use answers::{Answers, Change, Said};
use budget::{Budget, Month, Spend, LEVELS};
use days::{Days, Of, Rows, Spent};
use disk::Disk;
use paths::{printable, Paths};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sort::{plain, Sorter, ONE_OFFS};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How long what Lens saw of a folder holds. One that it hasn't seen is looked
/// at when a log first names it; looking at thousands again takes a while.
const LOOK_EVERY: Duration = Duration::from_secs(600);
/// Totals only matter once a log is gone, so they are saved now and then.
const SAVE_EVERY: Duration = Duration::from_secs(600);

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `~/.vettd/lens`, where all of Lens's own files are.
fn folder() -> Option<PathBuf> {
    Some(crate::relay::default_file()?.parent()?.to_path_buf())
}

/// Reads one of Lens's own files. None when there is none yet.
fn load<T: DeserializeOwned>(file: &Path) -> io::Result<Option<T>> {
    match std::fs::read(file) {
        Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Saves what the page asks to change. False when it asks for something that
/// can't be said.
pub(crate) fn change(body: &[u8]) -> io::Result<bool> {
    let Ok(change) = serde_json::from_slice::<Change>(body) else {
        return Ok(false);
    };
    let folder = folder().ok_or_else(|| io::Error::other("no home folder was found"))?;
    save_answers(&folder, change)
}

fn save_answers(folder: &Path, change: Change) -> io::Result<bool> {
    // Two tabs can ask at once.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let file = folder.join("answers.json");
    let mut answers = Answers::load(&file)?;
    if !answers.take(change) {
        return Ok(false);
    }
    crate::open::save(&file, &serde_json::to_string_pretty(&answers)?)?;
    Ok(true)
}

/// A file's size and time, to tell whether another Lens wrote it.
type Stamp = Option<(u64, Option<SystemTime>)>;

fn stamp(file: &Path) -> Stamp {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

pub(crate) struct Budgets {
    folder: Option<PathBuf>,
    paths: Paths,
    under: Option<PathBuf>,
    disk: Option<(Instant, Disk)>,
    days: Result<Days, String>,
    stamp: Stamp,
    /// Whether `days` holds more than the file.
    unsaved: bool,
    saved: Option<Instant>,
    status: Option<Status>,
}

/// How much of the spend the figures rest on.
#[derive(Clone, Copy, PartialEq)]
enum Count {
    All,
    /// Not every log yet, but the totals that Lens kept the last time too.
    Kept,
    /// Only the logs read so far: this is the first count.
    Some,
}

/// What the page shows of one project.
#[derive(Default)]
struct Project {
    spend: Spend,
    /// This month's requests with no price.
    unpriced: u64,
    parts: BTreeMap<String, Part>,
    /// This month's dollars by model, and by agent and session for those
    /// whose logs are still here.
    models: BTreeMap<String, f64>,
    sessions: BTreeMap<(&'static str, String), f64>,
}

/// How many of a project's costliest sessions the page names.
const SESSIONS: usize = 5;

#[derive(Default)]
struct Part {
    name: String,
    month: f64,
    all: f64,
    /// Its places, by how answers name them.
    says: BTreeSet<String>,
    folder: String,
    gone: bool,
}

/// `status.json`: the folders with spend, and what the status line says in
/// them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Status {
    month: String,
    folders: BTreeMap<String, Option<String>>,
}

impl Budgets {
    pub(crate) fn here() -> Self {
        Self::under(folder(), Paths::here(), None)
    }

    /// Budgets that are saved nowhere.
    #[cfg(test)]
    pub(crate) fn unsaved() -> Self {
        Self::under(None, Paths::here(), None)
    }

    fn under(folder: Option<PathBuf>, paths: Paths, under: Option<PathBuf>) -> Self {
        Budgets {
            folder,
            paths,
            under,
            disk: None,
            days: Ok(Days::default()),
            stamp: None,
            unsaved: false,
            saved: None,
            status: None,
        }
    }

    /// The page's figures, from what the logs hold and the days that were
    /// saved. With `all` of the logs read, this brings those up to date. Until
    /// then it saves nothing, and the page says that Lens is still counting.
    pub(crate) fn show(&mut self, found: &Found, now: i64, zone: &Zone, all: bool) -> Value {
        let mut trouble = Vec::new();
        self.look();
        let answers = match &self.folder {
            Some(folder) => Answers::load(&folder.join("answers.json")),
            None => Ok(Answers::default()),
        };
        let said = answers.map(|a| a.said).unwrap_or_else(|e| {
            trouble.push(format!(
                "Lens can't read what you set here before (answers.json: {e}), so it shows its own numbers."
            ));
            Vec::new()
        });
        let none = Days::default();
        let days = self.days.as_ref().unwrap_or(&none);
        let (kept, counted) = days.beside(found.requests.iter().map(|r| r.id));

        let (_, disk) = self.disk.as_ref().unwrap();
        let mut sorter = Sorter::new(disk, &days.folders);
        let old: Vec<(&str, f64)> = kept
            .iter()
            .map(|(of, s)| (of.folder.as_str(), s.usd))
            .collect();
        let (goes, old_goes) = sorter.sort(found, &old, &said);

        // Every request once, by day, agent, model and where it goes.
        let mut rows: Rows = BTreeMap::new();
        let mut fresh: HashMap<(i64, &str, &str, &sort::Goes), Spent> = HashMap::new();
        for (r, goes) in found.requests.iter().zip(&goes) {
            if !counted.has(r.id) {
                let of = (zone.day(r.ts), r.agent, r.model, goes);
                let usd = r.cost.map(|c| c.iter().sum::<f64>() / 100.0);
                fresh.entry(of).or_default().add(r.id, r.tokens, usd);
            }
        }
        let mut shown = Shown::new(&sorter, zone.day(now));
        for (r, goes) in found.requests.iter().zip(&goes) {
            if let (Ok(at), Some(cost)) = (goes, r.cost) {
                shown.session(*at, zone.day(r.ts), r, cost.iter().sum::<f64>() / 100.0);
            }
        }
        for ((day, agent, model, goes), spent) in &fresh {
            shown.take(*day, model, goes, spent);
            let folder = match goes {
                Ok(at) => sorter.places[*at].path.clone(),
                Err((folder, _)) => folder.clone(),
            };
            let of = Of {
                day: date(*day as u32),
                agent: agent.to_string(),
                folder,
                model: model.to_string(),
                gone: false,
            };
            rows.entry(of).or_default().take(spent);
        }
        for ((of, spent), goes) in kept.into_iter().zip(&old_goes) {
            if let Some(day) = day_of(&of.day) {
                shown.take(day, &of.model, goes, &spent);
            }
            rows.entry(of).or_default().take(&spent);
        }
        let count = match all {
            true => Count::All,
            false if days.rows.is_empty() => Count::Some,
            false => Count::Kept,
        };
        let since = rows.keys().find(|of| of.agent == "Claude");
        let since = since.and_then(|of| day_of(&of.day));
        let mut folders = days.folders.clone();
        folders.extend(sorter.remember());
        let (mut page, status) = shown.page(&said, since, count);
        drop(sorter);

        match &self.days {
            _ if !all => {}
            Ok(_) => trouble.extend(self.save(Days { folders, rows })),
            Err(e) => trouble.push(format!(
                "Lens can't read the daily totals it kept (days.json: {e}). It leaves that file alone and saves nothing, so these figures come from the logs still here. Move the file away to start again from those."
            )),
        }
        if all {
            trouble.extend(self.tell(status));
        }
        page["trouble"] = json!(trouble);
        page["folder"] = json!(self.folder.as_deref().map(crate::local::as_typed));
        page
    }

    /// Takes in what changed on disk since the last time.
    fn look(&mut self) {
        if self
            .disk
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= LOOK_EVERY)
        {
            let disk = Disk::new(self.paths.clone(), self.under.clone());
            self.disk = Some((Instant::now(), disk));
        }
        if let Some(folder) = &self.folder {
            let file = folder.join("days.json");
            let now = stamp(&file);
            // A file that another program held just then can be read later.
            if now != self.stamp || self.days.is_err() {
                self.stamp = now;
                self.unsaved = false;
                self.days = Days::load(&file).map_err(|e| e.to_string());
            }
        }
    }

    /// Takes in the new totals, and saves them now and then.
    fn save(&mut self, days: Days) -> Option<String> {
        self.unsaved |= self.days.as_ref() != Ok(&days);
        let early = self.saved.is_some_and(|at| at.elapsed() < SAVE_EVERY);
        let file = self.folder.as_ref().map(|f| f.join("days.json"));
        let due = file.filter(|_| self.unsaved && !early);
        let result = due.map(|file| days.save(&file).map(|()| stamp(&file)));
        self.days = Ok(days);
        match result? {
            Ok(stamp) => {
                (self.stamp, self.unsaved, self.saved) = (stamp, false, Some(Instant::now()));
                None
            }
            Err(e) => Some(format!(
                "Lens couldn't save its daily totals ({e}), so days whose logs are deleted will be missing."
            )),
        }
    }

    /// Leaves word for the status line.
    fn tell(&mut self, status: Status) -> Option<String> {
        if self.status.as_ref() == Some(&status) {
            return None;
        }
        let file = self.folder.as_ref()?.join("status.json");
        let text = serde_json::to_string(&status).ok()?;
        if let Err(e) = crate::open::save(&file, &text) {
            return Some(format!(
                "Lens couldn't save its warnings for the status line ({e})."
            ));
        }
        self.status = Some(status);
        None
    }
}

fn day_of(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let sound = (1..=12).contains(&m) && (1..=31).contains(&d);
    sound.then(|| days_from_civil(y, m as u32, d as u32))
}

/// "2026-12", and its first and last day.
fn month_of(day: i64) -> (String, Month) {
    let (y, m, _) = civil_from_days(day);
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let month = Month {
        first: days_from_civil(y, m, 1),
        next: days_from_civil(ny, nm, 1),
    };
    (format!("{y:04}-{m:02}"), month)
}

/// Adds up what the page shows.
struct Shown<'s, 'd> {
    sorter: &'s Sorter<'d>,
    today: i64,
    label: String,
    month: Month,
    /// The first day of the month before.
    before: i64,
    projects: BTreeMap<usize, Project>,
    /// Spend that waits for an answer, by the project of the folder asked
    /// about: this month's.
    waiting: BTreeSet<usize>,
    waits: f64,
    /// By folder and why.
    nowhere: BTreeMap<(String, &'static str), f64>,
    /// By place: dollars, first and last day.
    places: BTreeMap<usize, (f64, i64, i64)>,
}

const NOT_ONE: &str = "you said it isn't a project";

impl<'s, 'd> Shown<'s, 'd> {
    fn new(sorter: &'s Sorter<'d>, today: i64) -> Self {
        let (label, month) = month_of(today);
        let asked = sorter.asks.iter().flat_map(|a| &a.about);
        Shown {
            sorter,
            today,
            label,
            month,
            before: month_of(month.first - 1).1.first,
            projects: BTreeMap::new(),
            waiting: asked.map(|&at| sorter.root(at)).collect(),
            waits: 0.0,
            nowhere: BTreeMap::new(),
            places: BTreeMap::new(),
        }
    }

    /// What a request in a log cost, for its session. A folder that no project
    /// has yet has no panel to show it in.
    fn session(&mut self, at: usize, day: i64, r: &Req, usd: f64) {
        let root = self.sorter.root(at);
        let shown = !self.sorter.places[at].no_project && !self.waiting.contains(&root);
        if shown && (self.month.first..self.month.next).contains(&day) {
            let sessions = &mut self.projects.entry(root).or_default().sessions;
            *sessions.entry((r.agent, r.session.clone())).or_default() += usd;
        }
    }

    fn take(&mut self, day: i64, model: &str, goes: &sort::Goes, spent: &Spent) {
        let now = (self.month.first..self.month.next).contains(&day);
        let month = if now { spent.usd } else { 0.0 };
        let at = match goes {
            Ok(at) if !self.sorter.places[*at].no_project => *at,
            other => {
                let why = match other {
                    Ok(at) => (self.sorter.places[*at].path.clone(), NOT_ONE),
                    Err((folder, why)) => (folder.clone(), *why),
                };
                *self.nowhere.entry(why).or_default() += month;
                return;
            }
        };
        let place = self.places.entry(at).or_insert((0.0, day, day));
        *place = (place.0 + spent.usd, place.1.min(day), place.2.max(day));
        let root = self.sorter.root(at);
        if self.waiting.contains(&root) {
            self.waits += month;
            return;
        }
        let project = self.projects.entry(root).or_default();
        *project.spend.entry(day).or_default() += spent.usd;
        project.unpriced += if now { spent.unpriced } else { 0 };
        if month > 0.0 {
            *project.models.entry(model.to_string()).or_default() += month;
        }
        let (name, is) = (self.sorter.part(at), &self.sorter.places[at]);
        let part = project.parts.entry(plain(&name)).or_default();
        part.month += month;
        part.all += spent.usd;
        part.says.insert(is.says());
        // The folder that is still there says more than one that is gone.
        if part.folder.is_empty() || (part.gone && !is.gone) {
            part.name = name;
            part.folder = is.path.clone();
            part.gone = is.gone;
        }
    }

    /// Where most of a project's spend went: its name and answers go by it.
    fn top(&self, root: usize) -> usize {
        let of = self
            .places
            .iter()
            .filter(|(&at, _)| self.sorter.root(at) == root);
        // A one-off folder put into a project doesn't name it.
        let real = |at: &usize| !self.sorter.is(*at, ONE_OFFS);
        let top = of.max_by(|a, b| {
            let usd = a.1 .0.total_cmp(&b.1 .0);
            real(a.0).cmp(&real(b.0)).then(usd)
        });
        top.map_or(root, |(&at, _)| at)
    }

    fn page(self, said: &[Said], since: Option<i64>, count: Count) -> (Value, Status) {
        let sorter = self.sorter;
        let short = |path: &str| printable(&sorter.short(path));
        let day = |d: i64| date(d.max(0) as u32);
        let says = self.said(said);

        // Names first: the person's, else its own, told apart if two are one.
        let tops: BTreeMap<usize, usize> =
            self.projects.keys().map(|&r| (r, self.top(r))).collect();
        let own: BTreeMap<usize, String> = tops
            .iter()
            .map(|(&r, &top)| (r, sorter.title(top)))
            .collect();
        let one_offs: HashSet<usize> = self
            .projects
            .keys()
            .copied()
            .filter(|&root| sorter.one_offs(root))
            .collect();
        // New one-off folders keep coming, so what is set for all of them
        // can't go by one.
        let id = |root: usize, top: usize| match one_offs.contains(&root) {
            true => ONE_OFFS.to_string(),
            false => sorter.places[top].says(),
        };
        let name = |root: usize| -> String {
            if let Some(name) = says.of(root).name {
                return name.to_string();
            }
            let Some(name) = own.get(&root) else {
                return sorter.title(self.top(root));
            };
            let twins = own.values().filter(|n| plain(n) == plain(name));
            match twins.count() {
                1 => name.clone(),
                _ => format!("{name} ({})", sorter.whose(tops[&root])),
            }
        };

        let mut status = Status {
            month: self.label.clone(),
            folders: BTreeMap::new(),
        };
        let mut warnings: BTreeMap<usize, String> = BTreeMap::new();
        let mut projects = Vec::new();
        for (&root, project) in &self.projects {
            let (top, mine) = (tops[&root], says.of(root));
            let spent = budget::sum(&project.spend, self.month.first, self.month.next);
            // From half the logs, a budget or a pace would say nothing true.
            let (lens, heading) = match count {
                Count::Some => (Budget::Quiet, None),
                _ => (
                    budget::budget(&project.spend, self.month, self.today),
                    budget::heading(&project.spend, self.month, self.today),
                ),
            };
            let (own, set, comes) = match lens {
                Budget::Set(usd, set) => (Some(usd), Some(day(set)), None),
                Budget::Comes(on) => (None, None, Some(day(on))),
                Budget::Quiet => (None, None, None),
            };
            let usd = mine.budget.or(own);
            let levels = mine.levels.unwrap_or(says.levels);
            // Nor does part of the spend set off a warning.
            let whole = usd.filter(|_| count != Count::Some);
            let passed = whole.and_then(|usd| budget::passed(spent, usd, levels));
            let seen = passed.is_some_and(|p| mine.seen.is_some_and(|seen| seen >= p));
            let name = name(root);
            if let Some(level) = passed.filter(|_| !seen) {
                warnings.insert(root, warning(&name, level, self.month.first));
            }
            let owner = sorter.owner_of(root, top);
            let group = mine.group.map(str::to_string).or_else(|| {
                let owner = owner.as_ref()?;
                let named = says.groups.get(owner.to_lowercase().as_str());
                Some(named.map_or(owner.clone(), |n| n.to_string()))
            });
            let mut parts: Vec<&Part> = project.parts.values().collect();
            parts.sort_by(|a, b| b.month.total_cmp(&a.month).then(b.all.total_cmp(&a.all)));
            let mut models: Vec<_> = project.models.iter().collect();
            models.sort_by(|a, b| b.1.total_cmp(a.1));
            let mut sessions: Vec<_> = project.sessions.iter().collect();
            sessions.sort_by(|a, b| b.1.total_cmp(a.1));
            sessions.truncate(SESSIONS);
            let days = (self.month.first..=self.today)
                .map(|d| project.spend.get(&d).copied().unwrap_or(0.0));
            projects.push(json!({
                "days": if spent > 0.0 { days.collect() } else { Vec::new() },
                "before": budget::sum(&project.spend, self.before, self.month.first),
                "models": models,
                "sessions": sessions.iter().map(|((agent, session), usd)| {
                    json!({"agent": agent, "session": session, "usd": usd})
                }).collect::<Vec<_>>(),
                "id": id(root, top),
                "name": name,
                "named": mine.name.is_some(),
                "one_off": one_offs.contains(&root),
                "group": group,
                "owner": owner.filter(|_| mine.group.is_none()).map(|o| o.to_lowercase()),
                "spent": spent,
                "unpriced": project.unpriced,
                "last": project.spend.keys().next_back().map(|&d| day(d)),
                "budget": usd,
                "yours": mine.budget.is_some(),
                "lens": own,
                "set": set,
                "comes": comes,
                "heading": heading,
                "levels": levels,
                "own_levels": mine.levels.is_some(),
                "passed": passed,
                "seen": seen,
                "parts": parts.iter().map(|p| json!({
                    "name": p.name,
                    "folder": short(&p.folder),
                    "gone": p.gone,
                    "spent": p.month,
                    "all": p.all,
                    "says": p.says,
                })).collect::<Vec<_>>(),
            }));
        }
        projects.sort_by(|a, b| {
            let usd = |p: &Value| p["spent"].as_f64().unwrap_or(0.0);
            let name = |p: &Value| p["name"].as_str().unwrap_or("").to_lowercase();
            usd(b).total_cmp(&usd(a)).then(name(a).cmp(&name(b)))
        });
        for &at in self.places.keys() {
            let warning = warnings.get(&sorter.root(at)).cloned();
            let folder = sorter.key(&sorter.places[at].path);
            status.folders.insert(folder, warning);
        }

        let mut asks: Vec<Value> = Vec::new();
        let settled = sorter.asks.iter().filter(|_| count != Count::Some);
        for ask in settled {
            let folders: Vec<Value> = ask
                .about
                .iter()
                .filter_map(|at| {
                    let (usd, first, last) = self.places.get(at)?;
                    let place = &sorter.places[*at];
                    Some(json!({
                        "folder": short(&place.path),
                        "gone": place.gone,
                        "says": place.says(),
                        "usd": usd,
                        "first": day(*first),
                        "last": day(*last),
                    }))
                })
                .collect();
            let with = ask.with.iter().map(|&root| {
                let top = self.top(root);
                let place = &sorter.places[top];
                json!({"id": id(root, top), "name": name(root), "folder": short(&place.path)})
            });
            if !folders.is_empty() {
                let usd: f64 = folders.iter().filter_map(|f| f["usd"].as_f64()).sum();
                let with: Vec<Value> = with.collect();
                asks.push(json!({"why": ask.why, "folders": folders, "with": with, "usd": usd}));
            }
        }
        asks.sort_by(|a, b| {
            let usd = |a: &Value| a["usd"].as_f64().unwrap_or(0.0);
            usd(b).total_cmp(&usd(a))
        });
        let mut nowhere: Vec<Value> = self
            .nowhere
            .iter()
            .filter(|(_, &usd)| usd > 0.0)
            .map(|((folder, why), usd)| json!({"folder": short(folder), "why": why, "spent": usd}))
            .collect();
        nowhere.sort_by(|a, b| {
            let usd = |a: &Value| a["spent"].as_f64().unwrap_or(0.0);
            usd(b).total_cmp(&usd(a))
        });
        // The first budgets rest on less than four weeks when Claude Code had
        // deleted the rest before Lens could keep it.
        let short_of = since.filter(|&s| s > self.month.first - 28 && s < self.month.first);
        let mut shown: HashSet<String> = HashSet::new();
        for project in &projects {
            let parts = project["parts"].as_array().into_iter().flatten();
            let names = parts.map(|p| &p["name"]).chain([&project["name"]]);
            shown.extend(names.filter_map(|n| n.as_str()).map(plain));
        }
        let beside = match count {
            Count::All => sorter.beside(&shown),
            _ => Vec::new(),
        };
        let page = json!({
            "month": self.label,
            "today": day(self.today),
            "levels": says.levels,
            "projects": projects,
            "asks": asks,
            "waits": self.waits,
            "nowhere": nowhere,
            "beside": beside,
            "counting": (count != Count::All).then_some(json!({"kept": count == Count::Kept})),
            "answers": sorter.in_force(said),
            "since": short_of.map(day),
            // Then last month's totals miss what came before that day.
            "before_since": since.filter(|&s| s > self.before && s < self.month.first).map(day),
        });
        (page, status)
    }

    /// What the person said, by project.
    fn said<'a>(&self, said: &'a [Said]) -> Says<'a> {
        let mut says = Says {
            of: BTreeMap::new(),
            groups: HashMap::new(),
            levels: &LEVELS,
        };
        for (i, s) in said.iter().enumerate() {
            let of = match s {
                Said::GroupName { owner, name } => {
                    says.groups.insert(owner, name);
                    continue;
                }
                Said::Warn { of: None, at } => {
                    says.levels = at.as_deref().unwrap_or(&LEVELS);
                    continue;
                }
                Said::Name { of, .. }
                | Said::Group { of, .. }
                | Said::Budget { of, .. }
                | Said::Seen { of, .. }
                | Said::Warn { of: Some(of), .. } => of,
                _ => continue,
            };
            let Some(at) = self.sorter.called(of) else {
                continue;
            };
            // Put into another project since, it goes by what holds there.
            let joined = |later: usize| {
                matches!(&said[later], Said::Same { a, .. } if self.sorter.is(at, a))
                    && self.sorter.last_word(said, later, at)
            };
            if (i + 1..said.len()).any(joined) {
                continue;
            }
            let mine = says.of.entry(self.sorter.root(at)).or_default();
            match s {
                Said::Name { name, .. } => mine.name = Some(name),
                Said::Group { group, .. } => mine.group = Some(group),
                // A new budget is a new line to pass.
                Said::Budget { usd, .. } => (mine.budget, mine.seen) = (*usd, None),
                Said::Warn { at, .. } => mine.levels = at.as_deref(),
                Said::Seen { month, level, .. } if *month == self.label => {
                    mine.seen = Some(*level);
                }
                _ => {}
            }
        }
        says
    }
}

#[derive(Clone, Copy, Default)]
struct Mine<'a> {
    name: Option<&'a str>,
    group: Option<&'a str>,
    budget: Option<f64>,
    levels: Option<&'a [u32]>,
    /// The highest warning dismissed this month.
    seen: Option<u32>,
}

struct Says<'a> {
    of: BTreeMap<usize, Mine<'a>>,
    groups: HashMap<&'a str, &'a str>,
    levels: &'a [u32],
}

impl<'a> Says<'a> {
    fn of(&self, root: usize) -> Mine<'a> {
        self.of.get(&root).copied().unwrap_or_default()
    }
}

fn warning(project: &str, level: u32, first: i64) -> String {
    let month = MONTHS[civil_from_days(first).1 as usize - 1];
    match level {
        100 => format!("{project} has used its {month} budget"),
        _ => format!("{project} is past {level}% of its {month} budget"),
    }
}

/// What the status line adds in `folder`: the warning its project has
/// passed this month, as the live page last left it. None when there is
/// nothing to say.
pub(crate) fn status_line(file: &Path, folder: &str, now: i64) -> Option<String> {
    status_in(file, folder, now, &Paths::here())
}

fn status_in(file: &Path, folder: &str, now: i64, paths: &Paths) -> Option<String> {
    let status: Status = load(file).ok()??;
    if status.month != month_of(Zone::here().day(now)).0 {
        return None;
    }
    let folder = paths.key(&paths.clean(folder, None)?);
    let nearest = paths.up(&folder).find_map(|up| status.folders.get(up));
    nearest?.as_deref().map(printable)
}
