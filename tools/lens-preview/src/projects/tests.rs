//! Budgets on a made-up Windows computer: its disk is a folder of this
//! test's own, and every request, name and dollar is written here by hand.

use super::*;
use crate::data::BUCKETS;
use crate::local::Req;

/// Noon on December 20, 2026, UTC.
const NOW: i64 = 1_797_768_000;
const DAY: i64 = 86_400;
const CODE: &str = r"C:\Users\tester\code";

struct Pc {
    dir: PathBuf,
    found: Found,
}

impl Pc {
    fn new(name: &str) -> Self {
        let name = format!("lens-projects-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lens")).unwrap();
        let found = Found::default();
        Pc { dir, found }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join("lens").join(name)
    }

    /// `C:\x\y` is `<dir>/disk/C/x/y`.
    fn real(&self, path: &str) -> PathBuf {
        let steps = path.replace(':', "");
        let disk = self.dir.join("disk");
        disk.join(steps.split('\\').collect::<PathBuf>())
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.real(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn repo(&self, folder: &str, origin: &str) -> String {
        let folder = format!(r"{CODE}\{folder}");
        let config =
            format!("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://github.com/{origin}.git\n");
        self.write(&format!(r"{folder}\.git\config"), &config);
        folder
    }

    fn worktree(&self, main: &str, name: &str) -> String {
        let tree = format!(r"{main}\.claude\worktrees\{name}");
        let git = format!(r"{main}\.git\worktrees\{name}");
        self.write(&format!(r"{tree}\.git"), &format!("gitdir: {git}\n"));
        self.write(&format!(r"{git}\gitdir"), &format!("{tree}\\.git\n"));
        self.write(&format!(r"{git}\commondir"), "../..\n");
        tree
    }

    /// One request, `ago` days before now. The session is its log's name.
    fn spend(&mut self, session: &str, folder: &str, ago: i64, usd: f64) {
        let ts = NOW - ago * DAY;
        let id = format!("{folder} {ago} {usd}");
        self.found.requests.push(Req {
            agent: "Claude",
            session: session.into(),
            ts,
            worker: "Main",
            model: "claude-made-up",
            tokens: [10, 0, 0, 1],
            cost: Some([usd * 100.0, 0.0, 0.0, 0.0]),
            sources: [0; BUCKETS.len()],
            folder: crate::local::intern(folder),
            id: crate::local::hash_of(id.as_bytes()),
        });
        self.found.requests.sort_by_key(|r| r.ts);
    }

    /// A Lens that has just started.
    fn lens(&self) -> Budgets {
        let folder = Some(self.dir.join("lens"));
        Budgets::under(folder, paths(), Some(self.dir.join("disk")))
    }
    /// Claude Code deletes a log.
    fn delete(&mut self, session: &str) {
        self.found.requests.retain(|r| r.session != session);
    }

    /// What the page gets from a Lens that has just started.
    fn show(&self) -> Value {
        self.show_at(NOW)
    }

    /// What it gets while there are logs still to read.
    fn show_so_far(&self) -> Value {
        self.lens()
            .show(&self.found, NOW, &Zone::named("UTC"), false)
    }

    fn show_at(&self, now: i64) -> Value {
        self.lens()
            .show(&self.found, now, &Zone::named("UTC"), true)
    }

    fn say(&self, change: Value) -> bool {
        let change = serde_json::from_value(change).unwrap();
        save_answers(&self.dir.join("lens"), change).unwrap()
    }

    fn status(&self, folder: &str, now: i64) -> Option<String> {
        status_in(&self.file("status.json"), folder, now, &paths())
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn paths() -> Paths {
    Paths {
        windows: true,
        home: r"C:\Users\tester".into(),
    }
}

/// Each project's name and what it has spent this month, the most first.
fn spent(page: &Value) -> Vec<(String, f64)> {
    let projects = page["projects"].as_array().unwrap().iter();
    projects
        .map(|p| {
            (
                p["name"].as_str().unwrap().into(),
                p["spent"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn project<'a>(page: &'a Value, name: &str) -> &'a Value {
    let mut projects = page["projects"].as_array().unwrap().iter();
    projects.find(|p| p["name"] == name).unwrap()
}

fn own(list: &[(&str, f64)]) -> Vec<(String, f64)> {
    list.iter().map(|(n, usd)| (n.to_string(), *usd)).collect()
}

#[test]
fn copies_worktrees_and_parts_are_one_project() {
    let mut pc = Pc::new("one");
    let main = pc.repo("lantern", "made-up-co/lantern");
    let copy = pc.repo(r"old\lantern-before-move", "made-up-co/lantern");
    let site = pc.repo("lantern-site", "made-up-co/lantern-site");
    let tree = pc.worktree(&main, "fix");
    let other = pc.repo("harbor", "someone/harbor");
    pc.spend("a", &format!(r"{main}\src\deep"), 1, 1.0);
    pc.spend("b", &copy, 1, 2.0);
    pc.spend("c", &site, 1, 4.0);
    // As a Unix shell on Windows writes it.
    pc.spend("d", &tree.replace(r"C:\", "/c/").replace('\\', "/"), 1, 8.0);
    pc.spend("e", &other, 1, 16.0);
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("harbor", 16.0), ("lantern", 15.0)]));
    let parts = project(&page, "lantern")["parts"].as_array().unwrap();
    let mut names: Vec<_> = parts.iter().map(|p| p["name"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["lantern", "lantern-before-move", "lantern-site"]);
    assert_eq!(page["asks"], json!([]));
    assert_eq!(page["trouble"], json!([]));
}

// A name says too little to move money by.
#[test]
fn a_match_by_name_alone_waits_for_an_answer() {
    let mut pc = Pc::new("asks");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    let gone = format!(r"{CODE}\old\falcon");
    pc.spend("a", &falcon, 1, 3.0);
    pc.spend("b", &gone, 2, 5.0);
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("falcon", 3.0)]));
    assert_eq!(page["waits"], 5.0);
    let ask = &page["asks"][0];
    assert_eq!(ask["folders"][0]["folder"], r"~\code\old\falcon");
    assert_eq!(ask["with"][0]["name"], "falcon");
    let (this, that) = (&ask["folders"][0]["says"], &ask["with"][0]["id"]);

    let same = json!({"say": "same", "a": this, "b": that});
    assert!(pc.say(json!({"say": [same]})));
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("falcon", 8.0)]));
    assert_eq!((&page["asks"], &page["waits"]), (&json!([]), &json!(0.0)));
    assert_eq!(page["answers"], json!([same]));

    // The other answer takes its place, and is a question no more either.
    assert!(pc.say(json!({"say": [{"say": "different", "a": that, "b": this}]})));
    let page = pc.show();
    let names = [("falcon (in old)", 5.0), ("falcon (made-up-co)", 3.0)];
    assert_eq!(spent(&page), own(&names));
    assert_eq!(page["asks"], json!([]));

    // Taken back, it is asked again.
    assert!(pc.say(json!({"forget": page["answers"]})));
    assert_eq!(pc.show()["asks"].as_array().unwrap().len(), 1);

    assert!(pc.say(json!({"say": [{"say": "not-a-project", "of": this}]})));
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("falcon", 3.0)]));
    assert_eq!(page["nowhere"][0]["spent"], 5.0);
}

// A budget for each chat's own folder would bury the real projects.
#[test]
fn folders_made_for_one_chat_are_one_project() {
    let mut pc = Pc::new("oneoff");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    // One with a remote is a real repo, whatever its name.
    let real = pc.repo("scratch-20260105-k3x9ab", "someone/kite");
    let chats = r"C:\Users\tester\chats";
    let day = format!(r"{chats}\scratch-20261218-a1b2c3");
    let talk = format!(r"{chats}\tmp-9f8e2c");
    pc.write(&format!(r"{talk}\package.json"), "{}");
    // A repo that a test made in the temporary folder and never published.
    let temp = r"C:\Users\tester\AppData\Local\Temp\kestrel";
    pc.write(&format!(r"{temp}\.git\config"), "[core]\n");
    pc.spend("a", &falcon, 1, 1.0);
    pc.spend("b", &real, 1, 2.0);
    pc.spend("c", &day, 1, 4.0);
    pc.spend("d", &talk, 1, 8.0);
    pc.spend("e", temp, 1, 16.0);
    let page = pc.show();
    let all = [("One-off folders", 28.0), ("kite", 2.0), ("falcon", 1.0)];
    assert_eq!(spent(&page), own(&all));
    let pile = project(&page, "One-off folders");
    assert_eq!(
        (&pile["one_off"], &pile["group"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(pile["parts"].as_array().unwrap().len(), 3);

    // What is set for them all holds when another comes, and it joins them.
    let of = &pile["id"];
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": 90.0}]})));
    let next = format!(r"{chats}\scratch-20261219-d4e5f6");
    pc.spend("f", &next, 0, 32.0);
    let page = pc.show();
    let pile = project(&page, "One-off folders");
    assert_eq!(
        (&pile["spent"], &pile["budget"]),
        (&json!(60.0), &json!(90.0))
    );

    // The person knows better, either way.
    assert!(pc.say(json!({"say": [
        {"say": "own", "of": talk},
        {"say": "same", "a": day, "b": "made-up-co/falcon"},
        {"say": "same", "a": "someone/kite", "b": of},
    ]})));
    let all = [
        ("One-off folders", 50.0),
        ("tmp-9f8e2c", 8.0),
        ("falcon", 5.0),
    ];
    assert_eq!(spent(&pc.show()), own(&all));
    // All of them, and those to come, can go to one project.
    assert!(pc.say(json!({"say": [{"say": "same", "a": of, "b": "made-up-co/falcon"}]})));
    assert_eq!(pc.show()["projects"].as_array().unwrap().len(), 2);
}

#[test]
fn repos_without_spend_are_named_once_and_not_the_passing_ones() {
    let mut pc = Pc::new("beside");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.repo("heron", "made-up-co/heron");
    pc.repo("Falcon Copy", "Made-Up-Co/Falcon");
    pc.repo("scratch-20261218-a1b2c3", "someone/x");
    // The name of a project on the page, at another place.
    pc.repo("kestrel", "someone/kestrel");
    let kestrel = r"C:\Users\tester\notes\kestrel";
    pc.write(&format!(r"{kestrel}\package.json"), "{}");
    let temp = r"C:\Users\tester\AppData\Local\Temp";
    for name in ["made-by-a-test", "another"] {
        pc.write(&format!(r"{temp}\{name}\.git\config"), "[core]\n");
    }
    pc.spend("a", &falcon, 1, 1.0);
    pc.spend("b", kestrel, 1, 1.0);
    pc.spend("c", &format!(r"{temp}\another"), 1, 1.0);
    assert_eq!(pc.show()["beside"], json!(["heron"]));
}

// Budgets worked out from half the logs would be too low, and warn for nothing.
#[test]
fn a_first_count_shows_spend_so_far_and_no_budget() {
    let mut pc = Pc::new("so-far");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    for ago in 0..48 {
        pc.spend("a", &falcon, ago, 1.0);
    }
    let page = pc.show_so_far();
    assert_eq!(page["counting"], json!({"kept": false}));
    assert_eq!(spent(&page), own(&[("falcon", 20.0)]));
    let so_far = project(&page, "falcon");
    assert_eq!(
        (&so_far["budget"], &so_far["heading"]),
        (&Value::Null, &Value::Null)
    );
    assert!(!pc.file("days.json").exists() && !pc.file("status.json").exists());

    // The next time Lens starts, what it kept is there before any log is read.
    assert_eq!(pc.show()["counting"], Value::Null);
    let kept = std::fs::read(pc.file("days.json")).unwrap();
    let all = std::mem::take(&mut pc.found.requests);
    let page = pc.show_so_far();
    assert_eq!(page["counting"], json!({"kept": true}));
    assert_eq!(spent(&page), own(&[("falcon", 20.0)]));
    assert_eq!(project(&page, "falcon")["budget"], 40.0);
    // Some of them read again count once, and nothing is saved on the way.
    pc.found.requests = all[30..].to_vec();
    assert_eq!(spent(&pc.show_so_far()), own(&[("falcon", 20.0)]));
    assert_eq!(std::fs::read(pc.file("days.json")).unwrap(), kept);
}

#[test]
fn a_part_can_be_split_off_and_a_project_put_into_another() {
    let mut pc = Pc::new("split");
    let main = pc.repo("lantern", "made-up-co/lantern");
    let site = pc.repo("lantern-site", "made-up-co/lantern-site");
    let harbor = pc.repo("harbor", "someone/harbor");
    pc.spend("a", &main, 1, 1.0);
    pc.spend("b", &site, 1, 2.0);
    pc.spend("c", &harbor, 1, 4.0);
    let site = "made-up-co/lantern-site";
    assert!(pc.say(json!({"say": [{"say": "own", "of": site}]})));
    let apart = [("harbor", 4.0), ("lantern-site", 2.0), ("lantern", 1.0)];
    assert_eq!(spent(&pc.show()), own(&apart));
    let into = json!({"say": "same", "a": "someone/harbor", "b": "made-up-co/lantern"});
    assert!(pc.say(json!({"say": [into]})));
    let page = pc.show();
    let harbor = page["projects"].as_array().unwrap();
    assert_eq!(harbor.len(), 2);
    assert_eq!(harbor[0]["spent"], 5.0);
}

// A small project's budget would else become the big one's, and warn at once.
#[test]
fn a_project_put_into_another_goes_by_what_was_set_there() {
    let mut pc = Pc::new("into");
    let (big, small) = (
        pc.repo("harbor", "someone/harbor"),
        pc.repo("kite", "someone/kite"),
    );
    pc.spend("a", &big, 1, 4.0);
    pc.spend("b", &small, 1, 1.0);
    let budget = |of, usd| json!({"say": "budget", "of": of, "usd": usd});
    let name = json!({"say": "name", "of": "someone/kite", "name": "Kites"});
    let into = json!({"say": "same", "a": "someone/kite", "b": "someone/harbor"});
    let first = [
        budget("someone/harbor", 100.0),
        budget("someone/kite", 2.0),
        name,
    ];
    assert!(pc.say(json!({"say": first})));
    assert!(pc.say(json!({"say": [into]})));
    let page = pc.show();
    let one = project(&page, "harbor");
    assert_eq!(
        (&one["spent"], &one["budget"]),
        (&json!(5.0), &json!(100.0))
    );
    // What is set by that name later is set for both.
    assert!(pc.say(json!({"say": [budget("someone/kite", 50.0)]})));
    assert_eq!(project(&pc.show(), "harbor")["budget"], 50.0);
    // Taken back, each has its own again.
    assert!(pc.say(json!({"forget": [into]})));
    assert_eq!(project(&pc.show(), "harbor")["budget"], 100.0);
}

// "Split off" undoes a join that was made before it, and the next join holds
// again: the last word counts.
#[test]
fn one_joined_before_can_be_split_off_with_its_own_budget() {
    let mut pc = Pc::new("split-joined");
    for (name, usd) in [("harbor", 4.0), ("kite", 1.0), ("heron", 2.0)] {
        let folder = pc.repo(name, &format!("someone/{name}"));
        pc.spend(name, &folder, 1, usd);
    }
    let same = |a, b| json!({"say": [{"say": "same", "a": a, "b": b}]});
    let budget = json!({"say": "budget", "of": "someone/kite", "usd": 50.0});
    assert!(pc.say(json!({"say": [budget]})));
    assert!(pc.say(same("someone/kite", "someone/harbor")));
    assert!(pc.say(same("someone/heron", "someone/harbor")));
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("harbor", 7.0)]));
    assert_eq!(project(&page, "harbor")["budget"], Value::Null);

    assert!(pc.say(json!({"say": [{"say": "own", "of": "someone/kite"}]})));
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("harbor", 6.0), ("kite", 1.0)]));
    assert_eq!(project(&page, "kite")["budget"], 50.0);
    // The page lists what holds, not what was undone.
    assert_eq!(page["answers"].as_array().unwrap().len(), 2);

    assert!(pc.say(same("someone/kite", "someone/heron")));
    assert_eq!(spent(&pc.show()), own(&[("harbor", 7.0)]));
    // The one that the others were put into leaves them together.
    assert!(pc.say(json!({"forget": [{"say": "own", "of": "someone/kite"}]})));
    assert!(pc.say(json!({"say": [{"say": "own", "of": "someone/harbor"}]})));
    let two = [("harbor", 4.0), ("heron", 3.0)];
    assert_eq!(spent(&pc.show()), own(&two));
}

#[test]
fn what_is_said_of_one_one_off_folder_is_not_said_of_all() {
    let mut pc = Pc::new("one-of-all");
    let chat = |n: u32| format!(r"C:\Users\tester\chats\scratch-2026-12-1{n}-a1b2c3");
    let (harbor, kite) = (
        pc.repo("harbor", "someone/harbor"),
        pc.repo("kite", "someone/kite"),
    );
    pc.spend("a", &chat(1), 4, 1.0);
    pc.spend("b", &chat(2), 3, 2.0);
    pc.spend("c", &chat(3), 2, 4.0);
    pc.spend("d", &harbor, 1, 8.0);
    pc.spend("e", &kite, 1, 16.0);
    let same = |a: &str, b: &str| json!({"say": [{"say": "same", "a": a, "b": b}]});
    // One goes to a project. A budget for the rest is theirs, not that project's.
    assert!(pc.say(same(&chat(1), "someone/harbor")));
    let budget = json!({"say": "budget", "of": "(one-off)", "usd": 77.0});
    assert!(pc.say(json!({"say": [budget]})));
    let page = pc.show();
    assert_eq!(project(&page, "One-off folders")["budget"], 77.0);
    assert_eq!(project(&page, "harbor")["budget"], Value::Null);
    // One made a project of its own can go back.
    assert!(pc.say(json!({"say": [{"say": "own", "of": chat(2)}]})));
    assert_eq!(pc.show()["projects"].as_array().unwrap().len(), 4);
    assert!(pc.say(same(&chat(2), "(one-off)")));
    let all = [("kite", 16.0), ("harbor", 9.0), ("One-off folders", 6.0)];
    assert_eq!(spent(&pc.show()), own(&all));
    // The rest go to another project, and leave the first one where it is.
    assert!(pc.say(same("(one-off)", "someone/kite")));
    assert_eq!(spent(&pc.show()), own(&[("kite", 22.0), ("harbor", 9.0)]));
}

#[test]
fn part_of_the_spend_sets_off_no_warning() {
    let mut pc = Pc::new("part");
    let harbor = pc.repo("harbor", "someone/harbor");
    pc.spend("a", &harbor, 1, 9.0);
    let budget = json!({"say": "budget", "of": "someone/harbor", "usd": 10.0});
    assert!(pc.say(json!({"say": [budget]})));
    assert_eq!(project(&pc.show_so_far(), "harbor")["passed"], Value::Null);
    assert_eq!(project(&pc.show(), "harbor")["passed"], 80);
}

// Claude Code deletes logs after 30 days, and a budget rests on four weeks.
#[test]
fn a_deleted_log_keeps_its_totals_and_nothing_counts_twice() {
    let mut pc = Pc::new("deleted");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.spend("old", &falcon, 3, 5.0);
    pc.spend("both", &falcon, 3, 1.0);
    let before = pc.show();
    assert_eq!(spent(&before), own(&[("falcon", 6.0)]));

    // Half of that day is only in Lens's totals now, and half in both.
    pc.delete("old");
    assert_eq!(spent(&pc.show()), own(&[("falcon", 6.0)]));
    // Another request on the same day, folder and model.
    pc.spend("new", &falcon, 3, 0.5);
    assert_eq!(spent(&pc.show()), own(&[("falcon", 6.5)]));
    // The lost one turns up again in a copy of its log.
    pc.spend("copy of old", &falcon, 3, 5.0);
    assert_eq!(spent(&pc.show()), own(&[("falcon", 6.5)]));
    // All logs gone, and the repo's folder too.
    pc.found.requests.clear();
    std::fs::remove_dir_all(pc.real(&falcon)).unwrap();
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("falcon", 6.5)]));
    assert_eq!(project(&page, "falcon")["group"], "made-up-co");
}

// Totals are saved every 10 minutes, and a log can go in between.
#[test]
fn what_isnt_saved_yet_counts_after_its_log_is_deleted() {
    let mut pc = Pc::new("unsaved");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.spend("a", &falcon, 0, 1.0);
    let mut lens = pc.lens();
    let mut show = |pc: &Pc| spent(&lens.show(&pc.found, NOW, &Zone::named("UTC"), true));
    show(&pc);
    pc.spend("b", &falcon, 0, 2.0);
    assert_eq!(show(&pc), own(&[("falcon", 3.0)]));
    pc.delete("b");
    assert_eq!(show(&pc), own(&[("falcon", 3.0)]));
    // An answer is still being written when Lens first sees it. What it costs
    // by its end counts, on a day that has lost a log too.
    pc.spend("c", &falcon, 0, 4.0);
    assert_eq!(show(&pc), own(&[("falcon", 7.0)]));
    pc.found.requests.last_mut().unwrap().cost = Some([800.0, 0.0, 0.0, 0.0]);
    assert_eq!(show(&pc), own(&[("falcon", 11.0)]));
}

// Its files said where the project starts, and what was set goes by that.
#[test]
fn a_deleted_project_folder_keeps_its_name_and_budget() {
    let mut pc = Pc::new("plain");
    let folder = format!(r"{CODE}\red kite");
    pc.write(&format!(r"{folder}\package.json"), "{}");
    pc.spend("a", &format!(r"{folder}\apps\public"), 1, 2.0);
    let of = project(&pc.show(), "red kite")["id"].clone();
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": 5.0}]})));
    std::fs::remove_dir_all(pc.real(&folder)).unwrap();
    assert_eq!(project(&pc.show(), "red kite")["budget"], 5.0);
}

#[test]
fn a_deleted_worktree_still_belongs_to_its_repo() {
    let mut pc = Pc::new("tree");
    let main = pc.repo("falcon", "made-up-co/falcon");
    // Beside the repo, where its path says nothing.
    let tree = format!(r"{CODE}\zigzag");
    let git = format!(r"{main}\.git\worktrees\zigzag");
    pc.write(&format!(r"{tree}\.git"), &format!("gitdir: {git}\n"));
    pc.write(&format!(r"{git}\gitdir"), &format!("{tree}\\.git\n"));
    pc.write(&format!(r"{git}\commondir"), "../..\n");
    pc.spend("a", &tree, 1, 2.0);
    pc.spend("b", &main, 1, 1.0);
    assert_eq!(spent(&pc.show()), own(&[("falcon", 3.0)]));
    std::fs::remove_dir_all(pc.real(&tree)).unwrap();
    std::fs::remove_dir_all(pc.real(&git)).unwrap();
    assert_eq!(spent(&pc.show()), own(&[("falcon", 3.0)]));
}

#[test]
fn a_file_lens_cant_read_is_never_written_over() {
    let mut pc = Pc::new("damaged");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.spend("a", &falcon, 1, 3.0);
    for text in [
        "{\"version\":1,\"da",
        r#"{"version":2,"about":"","folders":{},"days":[]}"#,
    ] {
        std::fs::write(pc.file("days.json"), text).unwrap();
        let page = pc.show();
        // The logs still count, and the page says what is missing.
        assert_eq!(spent(&page), own(&[("falcon", 3.0)]));
        assert!(page["trouble"][0].as_str().unwrap().contains("days.json"));
        assert_eq!(std::fs::read_to_string(pc.file("days.json")).unwrap(), text);
    }
    std::fs::remove_file(pc.file("days.json")).unwrap();
    for text in ["nothing like it", r#"{"version":9,"said":[]}"#] {
        std::fs::write(pc.file("answers.json"), text).unwrap();
        let page = pc.show();
        assert!(page["trouble"][0]
            .as_str()
            .unwrap()
            .contains("answers.json"));
        let change = json!({"say": [{"say": "budget", "of": falcon, "usd": 5.0}]});
        let change = serde_json::from_value(change).unwrap();
        assert!(save_answers(&pc.dir.join("lens"), change).is_err());
        assert_eq!(
            std::fs::read_to_string(pc.file("answers.json")).unwrap(),
            text
        );
    }
}

#[test]
fn a_typed_budget_wins_until_it_is_taken_back() {
    let mut pc = Pc::new("budget");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    // $1 on each of the 28 days before the month and of its first 20.
    for ago in 0..48 {
        pc.spend("a", &falcon, ago, 1.0);
    }
    let page = pc.show();
    // 31 days at $1 and a quarter more is $38.75, rounded up to $40.
    let lens = project(&page, "falcon");
    assert_eq!(
        (&lens["budget"], &lens["yours"]),
        (&json!(40.0), &json!(false))
    );
    assert_eq!(lens["heading"], 31.0);
    let of = &lens["id"];
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": 21.5}]})));
    let page = pc.show();
    let mine = project(&page, "falcon");
    assert_eq!(
        (&mine["budget"], &mine["yours"]),
        (&json!(21.5), &json!(true))
    );
    assert_eq!((&mine["lens"], &mine["passed"]), (&json!(40.0), &json!(80)));
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": null}]})));
    assert_eq!(project(&pc.show(), "falcon")["budget"], 40.0);
}

#[test]
fn each_warning_shows_once_a_month_until_dismissed() {
    let mut pc = Pc::new("warn");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    let harbor = pc.repo("harbor", "someone/harbor");
    pc.spend("a", &falcon, 1, 8.0);
    pc.spend("b", &harbor, 1, 8.0);
    let of = "made-up-co/falcon";
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": 10.0}]})));
    let page = pc.show();
    assert_eq!(project(&page, "falcon")["passed"], 80);
    let past = Some("falcon is past 80% of its December budget");
    assert_eq!(pc.status(&falcon, NOW).as_deref(), past);
    // Anywhere in the project, however the session writes the folder.
    assert_eq!(
        pc.status("c:/users/TESTER/code/falcon/src/new", NOW)
            .as_deref(),
        past
    );
    assert_eq!(pc.status(&harbor, NOW), None);
    assert_eq!(pc.status(CODE, NOW), None);
    // Last month's warning isn't this month's.
    assert_eq!(pc.status(&falcon, NOW + 20 * DAY), None);

    let seen = json!({"say": "seen", "of": of, "month": "2026-12", "level": 80});
    assert!(pc.say(json!({"say": [seen]})));
    let page = pc.show();
    let falcon_now = project(&page, "falcon");
    assert_eq!(
        (&falcon_now["passed"], &falcon_now["seen"]),
        (&json!(80), &json!(true))
    );
    assert_eq!(pc.status(&falcon, NOW), None);

    // The next level is another warning.
    pc.spend("c", &falcon, 0, 2.0);
    assert_eq!(project(&pc.show(), "falcon")["seen"], false);
    let used = Some("falcon has used its December budget");
    assert_eq!(pc.status(&falcon, NOW).as_deref(), used);
    let seen = json!({"say": "seen", "of": of, "month": "2026-12", "level": 100});
    assert!(pc.say(json!({"say": [seen]})));
    pc.show();
    assert_eq!(pc.status(&falcon, NOW), None);
    // And so is one against a new budget.
    assert!(pc.say(json!({"say": [{"say": "budget", "of": of, "usd": 12.0}]})));
    pc.show();
    assert_eq!(pc.status(&falcon, NOW).as_deref(), past);
}

#[test]
fn percentages_are_for_all_projects_or_for_one() {
    let mut pc = Pc::new("levels");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    let harbor = pc.repo("harbor", "someone/harbor");
    pc.spend("a", &falcon, 1, 6.0);
    pc.spend("b", &harbor, 1, 6.0);
    let budget = |of| json!({"say": "budget", "of": of, "usd": 10.0});
    assert!(pc.say(json!({"say": [budget("made-up-co/falcon"), budget("someone/harbor")]})));
    let passed = || {
        let page = pc.show();
        [
            project(&page, "falcon")["passed"].clone(),
            project(&page, "harbor")["passed"].clone(),
        ]
    };
    assert_eq!(passed(), [Value::Null, Value::Null]);
    assert!(pc.say(json!({"say": [{"say": "warn", "of": null, "at": [50, 90]}]})));
    assert_eq!(passed(), [50, 50]);
    assert!(pc.say(json!({"say": [{"say": "warn", "of": "someone/harbor", "at": []}]})));
    assert_eq!(passed(), [json!(50), Value::Null]);
    assert!(pc.say(json!({"say": [{"say": "warn", "of": "someone/harbor", "at": null}]})));
    assert_eq!(passed(), [50, 50]);
    assert!(pc.say(json!({"say": [{"say": "warn", "of": null, "at": null}]})));
    assert_eq!(passed(), [Value::Null, Value::Null]);
}

#[test]
fn groups_come_from_repo_owners_and_take_any_name() {
    let mut pc = Pc::new("groups");
    let falcon = pc.repo("falcon", "Made-Up-Co/falcon");
    let plain = format!(r"{CODE}\notebook");
    pc.write(&format!(r"{plain}\package.json"), "{}");
    pc.spend("a", &falcon, 1, 2.0);
    pc.spend("b", &plain, 1, 1.0);
    let page = pc.show();
    assert_eq!(project(&page, "falcon")["group"], "Made-Up-Co");
    assert_eq!(project(&page, "notebook")["group"], Value::Null);
    let owner = &project(&page, "falcon")["owner"];
    let of = &project(&page, "notebook")["id"];
    assert!(pc.say(json!({"say": [
        {"say": "group-name", "owner": owner, "name": "Day job"},
        {"say": "group", "of": of, "group": "Évenings"},
        {"say": "name", "of": of, "name": "Notes <b>"},
    ]})));
    let page = pc.show();
    assert_eq!(project(&page, "falcon")["group"], "Day job");
    assert_eq!(project(&page, "Notes <b>")["group"], "Évenings");
}

#[test]
fn spend_outside_any_project_is_named_and_not_lost() {
    let mut pc = Pc::new("nowhere");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.spend("a", &falcon, 1, 1.0);
    pc.spend("b", r"C:\Users\tester", 1, 2.0);
    pc.spend("c", r"C:\Users\tester\AppData\Local\Temp\x1", 1, 4.0);
    pc.spend("d", "", 1, 8.0);
    let page = pc.show();
    assert_eq!(spent(&page), own(&[("falcon", 1.0)]));
    let nowhere: Vec<_> = page["nowhere"].as_array().unwrap().iter().collect();
    let whys: Vec<_> = nowhere.iter().map(|n| n["why"].as_str().unwrap()).collect();
    assert_eq!(
        whys,
        [
            "its log names no folder",
            "a temporary folder",
            "your home folder"
        ]
    );
    let sum: f64 = nowhere.iter().filter_map(|n| n["spent"].as_f64()).sum();
    assert_eq!(sum, 14.0);
}

// Numbers, folders, dates and models only: the promise the page makes.
#[test]
fn the_kept_files_say_nothing_of_a_session() {
    let mut pc = Pc::new("promise");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    pc.spend("a-session-of-mine", &falcon, 1, 1.0);
    let key = ("Claude", "a-session-of-mine".to_string());
    let meta = crate::local::Meta {
        title: Some("What I asked for".into()),
        ..Default::default()
    };
    pc.found.sessions.insert(key, meta);
    pc.show();
    let days: Value = load(&pc.file("days.json")).unwrap().unwrap();
    let row = days["days"][0].as_object().unwrap();
    let keys: Vec<&str> = row.keys().map(String::as_str).collect();
    let mut kept = [
        "day", "agent", "folder", "model", "requests", "unpriced", "tokens", "usd", "ids",
    ];
    kept.sort();
    assert_eq!(keys, kept);
    for file in ["days.json", "status.json"] {
        let text = std::fs::read_to_string(pc.file(file)).unwrap();
        assert!(!text.contains("a-session-of-mine") && !text.contains("What I asked"));
    }
}

#[test]
fn what_nobody_could_say_on_the_page_is_refused() {
    let pc = Pc::new("refused");
    let long = "x".repeat(2000);
    for say in [
        json!({"say": "budget", "of": "a", "usd": -1.0}),
        json!({"say": "budget", "of": "a", "usd": 0}),
        json!({"say": "budget", "of": "a", "usd": 1e300}),
        json!({"say": "budget", "of": "", "usd": 1}),
        json!({"say": "budget", "of": long, "usd": 1}),
        json!({"say": "warn", "of": null, "at": [0]}),
        json!({"say": "warn", "of": null, "at": [1, 2, 3, 4, 5, 6]}),
        json!({"say": "name", "of": "a", "name": "  "}),
        json!({"say": "name", "of": "a", "name": "two\nlines"}),
        json!({"say": "name", "of": "a", "name": long}),
        json!({"say": "same", "a": "a", "b": "a"}),
    ] {
        assert!(!pc.say(json!({"say": [say]})), "{say}");
    }
    assert!(!pc.file("answers.json").exists());
}

#[test]
fn a_project_says_where_its_money_went() {
    let mut pc = Pc::new("went");
    let falcon = pc.repo("falcon", "made-up-co/falcon");
    let other = pc.repo("harbor", "made-up-co/harbor");
    pc.spend("last-month", &falcon, 25, 7.0);
    pc.spend("small", &falcon, 3, 1.0);
    pc.spend("big", &falcon, 3, 4.0);
    pc.spend("big", &falcon, 0, 2.0);
    pc.spend("big", &other, 0, 50.0);
    pc.spend("deleted", &falcon, 5, 3.0);
    // Its log goes once Lens has kept its totals.
    pc.show();
    pc.delete("deleted");
    let page = pc.show();
    let project = page["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "falcon")
        .unwrap();
    assert_eq!(project["spent"], 10.0);
    assert_eq!(project["before"], 7.0);
    // December 1 to 20: the 15th, the 17th and today.
    let days = project["days"].as_array().unwrap();
    let used = [(14, 3.0), (16, 5.0), (19, 2.0)];
    let is: Vec<(usize, f64)> = days
        .iter()
        .enumerate()
        .map(|(i, usd)| (i, usd.as_f64().unwrap()))
        .filter(|d| d.1 > 0.0)
        .collect();
    assert_eq!((days.len(), is.as_slice()), (20, used.as_slice()));
    assert_eq!(project["models"], json!([["claude-made-up", 10.0]]));
    // Only what a session spent here, and only one that can still be opened.
    let session = |name: &str, usd: f64| json!({"agent": "Claude", "session": name, "usd": usd});
    assert_eq!(
        project["sessions"],
        json!([session("big", 6.0), session("small", 1.0)])
    );
    // Lens's logs start in November, after the 1st.
    assert_eq!(page["before_since"], "2026-11-25");
}
