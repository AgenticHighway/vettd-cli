//! What the person has said about their projects: names, groups, budgets,
//! when to warn, and which folders belong together. It is kept in one small
//! file under their home folder, and always wins over what Lens works out.
//!
//! A project is named by one of its folders or repos (see `Place::says`), so
//! what was said still holds when Lens later finds more of the project.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// One thing the person said. The page sends these, and the file keeps them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Said {
    Name {
        of: String,
        name: String,
    },
    Group {
        of: String,
        group: String,
    },
    /// The name shown for the group Lens suggests for a repo owner.
    GroupName {
        owner: String,
        name: String,
    },
    /// Dollars a month. None: Lens's own number.
    Budget {
        of: String,
        usd: Option<f64>,
    },
    /// The percentages to warn at, for one project or for all. None: as for
    /// all, or as Lens starts out.
    Warn {
        of: Option<String>,
        at: Option<Vec<u32>>,
    },
    /// The warning at `level` was dismissed in `month` ("2026-12").
    Seen {
        of: String,
        month: String,
        level: u32,
    },
    Same {
        a: String,
        b: String,
    },
    Different {
        a: String,
        b: String,
    },
    /// The folder is a project of its own, whatever it looks like.
    Own {
        of: String,
    },
    NotAProject {
        of: String,
    },
}

use Said::*;

const LONGEST_NAME: usize = 80;
const LONGEST_FOLDER: usize = 1000;
const MOST_LEVELS: usize = 5;
const MOST_BUDGET: f64 = 10_000_000.0;
/// Far more than anyone says by hand.
const MOST: usize = 5000;

impl Said {
    /// Whether it is something the page can say.
    fn sound(&self) -> bool {
        let folder = |f: &String| !f.is_empty() && f.len() <= LONGEST_FOLDER;
        let name = |n: &String| {
            !n.trim().is_empty()
                && n.chars().count() <= LONGEST_NAME
                && super::paths::printable(n) == *n
        };
        match self {
            Name { of, name: n } | Group { of, group: n } | GroupName { owner: of, name: n } => {
                folder(of) && name(n)
            }
            Budget { of, usd } => {
                folder(of) && usd.is_none_or(|usd| usd > 0.0 && usd <= MOST_BUDGET)
            }
            Warn { of, at } => {
                let level = |at: &Vec<u32>| {
                    at.len() <= MOST_LEVELS && at.iter().all(|l| (1..=1000).contains(l))
                };
                of.as_ref().is_none_or(folder) && at.as_ref().is_none_or(level)
            }
            Seen { of, month, .. } => folder(of) && month.len() == 7,
            Same { a, b } | Different { a, b } => folder(a) && folder(b) && a != b,
            Own { of } | NotAProject { of } => folder(of),
        }
    }

    /// Whether `self`, said later, takes the place of `before`.
    fn replaces(&self, before: &Said) -> bool {
        let pair = |a, b, c, d| (a == c && b == d) || (a == d && b == c);
        match (self, before) {
            (Name { of: x, .. }, Name { of: y, .. })
            | (Group { of: x, .. }, Group { of: y, .. })
            | (GroupName { owner: x, .. }, GroupName { owner: y, .. })
            | (Budget { of: x, .. }, Budget { of: y, .. })
            // A new budget is a new line to pass.
            | (Budget { of: x, .. }, Seen { of: y, .. })
            | (Seen { of: x, .. }, Seen { of: y, .. })
            | (Own { of: x } | NotAProject { of: x }, Own { of: y } | NotAProject { of: y }) => {
                x == y
            }
            (Warn { of: x, .. }, Warn { of: y, .. }) => x == y,
            (Same { a, b } | Different { a, b }, Same { a: c, b: d } | Different { a: c, b: d }) => {
                pair(a, b, c, d)
            }
            _ => false,
        }
    }

    /// Whether it says what belongs together, which the page lists with a way
    /// to take it back.
    pub(crate) fn sorts(&self) -> bool {
        matches!(
            self,
            Same { .. } | Different { .. } | Own { .. } | NotAProject { .. }
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Answers {
    version: u32,
    /// In the order they were said: the last one wins.
    pub(crate) said: Vec<Said>,
}

/// What the page asks to change.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    #[serde(default)]
    say: Vec<Said>,
    /// Answers to take back.
    #[serde(default)]
    forget: Vec<Said>,
}

const VERSION: u32 = 1;

impl Answers {
    /// What the file holds; nothing when there is none yet. An error when
    /// it can't be read as answers, so that it is never written over.
    pub(crate) fn load(file: &Path) -> io::Result<Answers> {
        let answers: Answers = match super::load(file)? {
            Some(answers) => answers,
            None => return Ok(Answers::default()),
        };
        match answers.version {
            VERSION => Ok(answers),
            _ => Err(io::Error::other("it was written by a newer Lens")),
        }
    }

    /// Takes in what the page asks. False, and nothing changes, when any of
    /// it isn't something a person could have said there.
    pub(crate) fn take(&mut self, change: Change) -> bool {
        let nothing = change.say.is_empty() && change.forget.is_empty();
        let sound = !nothing && change.say.iter().all(Said::sound);
        if !sound || self.said.len() + change.say.len() > MOST {
            return false;
        }
        self.version = VERSION;
        self.said.retain(|s| !change.forget.contains(s));
        for new in change.say {
            self.said.retain(|s| !new.replaces(s));
            self.said.push(new);
        }
        true
    }
}
