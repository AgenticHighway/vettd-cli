//! Daily totals that Lens keeps, because Claude Code deletes old chats and
//! last month's spend would go with them. Each row is one day, agent, folder
//! and model: how many requests, their tokens and dollars, and a short
//! number for each request. Those numbers are how a request still in a log
//! is told from one that is only here, so none counts twice.
//!
//! No title, prompt or reply is in it, and no session id.

use super::sort::Was;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::Path;

/// What a row is of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Of {
    pub(crate) day: String,
    pub(crate) agent: String,
    /// The project folder the spend went to, or the folder of a request that
    /// belongs to no project.
    pub(crate) folder: String,
    pub(crate) model: String,
    /// Set once a log is gone that held some of it, from when on it stays as
    /// it is. A request that comes later has a row that can still change,
    /// since an answer that is still being written costs more by its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) gone: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Spent {
    pub(crate) requests: u64,
    /// Requests that had no published price: their dollars are missing.
    pub(crate) unpriced: u64,
    /// Fresh input, cache reads, cache writes and output.
    pub(crate) tokens: [u64; 4],
    pub(crate) usd: f64,
    /// The requests' numbers, `DIGITS` characters each.
    ids: String,
}

/// 60 bits: among a million requests, two alike are a 1 in 2 million chance.
const DIGITS: usize = 10;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const VERSION: u32 = 1;

fn short(id: u64) -> [u8; DIGITS] {
    std::array::from_fn(|i| ALPHABET[(id >> (6 * i)) as usize & 63])
}

impl Spent {
    pub(crate) fn add(&mut self, id: u64, tokens: [u32; 4], usd: Option<f64>) {
        self.requests += 1;
        self.unpriced += u64::from(usd.is_none());
        for (sum, n) in self.tokens.iter_mut().zip(tokens) {
            *sum += u64::from(n);
        }
        self.usd += usd.unwrap_or(0.0);
        self.ids.extend(short(id).map(char::from));
    }

    pub(crate) fn take(&mut self, more: &Spent) {
        self.requests += more.requests;
        self.unpriced += more.unpriced;
        for (sum, n) in self.tokens.iter_mut().zip(more.tokens) {
            *sum += n;
        }
        self.usd += more.usd;
        self.ids.push_str(&more.ids);
    }

    fn each(&self) -> impl Iterator<Item = &[u8]> {
        self.ids.as_bytes().chunks(DIGITS)
    }
}

#[derive(Serialize, Deserialize)]
struct Row {
    #[serde(flatten)]
    of: Of,
    #[serde(flatten)]
    spent: Spent,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    about: String,
    folders: BTreeMap<String, Was>,
    days: Vec<Row>,
}

const ABOUT: &str = "Daily totals kept by vettd Lens. Delete this file to forget them.";

pub(crate) type Rows = BTreeMap<Of, Spent>;

#[derive(Default, PartialEq)]
pub(crate) struct Days {
    pub(crate) folders: BTreeMap<String, Was>,
    pub(crate) rows: Rows,
}

impl Days {
    /// What the file holds, or nothing when there is none. An error when it
    /// can't be read as Lens wrote it, so that it is never written over.
    pub(crate) fn load(file: &Path) -> io::Result<Days> {
        let Some(saved) = super::load::<Saved>(file)? else {
            return Ok(Days::default());
        };
        if saved.version != VERSION {
            return Err(io::Error::other("it was written by a newer Lens"));
        }
        Ok(Days {
            folders: saved.folders,
            rows: saved.days.into_iter().map(|r| (r.of, r.spent)).collect(),
        })
    }

    pub(crate) fn save(&self, file: &Path) -> io::Result<()> {
        let saved = Saved {
            version: VERSION,
            about: ABOUT.into(),
            folders: self.folders.clone(),
            days: self
                .rows
                .iter()
                .map(|(of, spent)| Row {
                    of: of.clone(),
                    spent: spent.clone(),
                })
                .collect(),
        };
        crate::open::save(file, &serde_json::to_string(&saved)?)
    }

    /// Splits the saved rows by whether the logs still have them. A row whose
    /// every request is in a log is left to the logs, which know best. Any
    /// other is kept whole, and the numbers of its requests that a log has
    /// too are returned: those count here and not again there.
    pub(crate) fn beside(&self, ids: impl Iterator<Item = u64>) -> (Rows, Counted) {
        let logged: HashSet<[u8; DIGITS]> = ids.map(short).collect();
        let mut here = HashSet::new();
        let mut rows = Rows::new();
        for (of, spent) in &self.rows {
            let both: Vec<[u8; DIGITS]> = spent
                .each()
                .filter_map(|id| id.try_into().ok())
                .filter(|id| logged.contains(id))
                .collect();
            if both.len() as u64 != spent.requests {
                here.extend(both);
                let of = Of {
                    gone: true,
                    ..of.clone()
                };
                rows.entry(of).or_default().take(spent);
            }
        }
        (rows, Counted(here))
    }
}

/// Requests that a kept row counts already.
pub(crate) struct Counted(HashSet<[u8; DIGITS]>);

impl Counted {
    pub(crate) fn has(&self, id: u64) -> bool {
        !self.0.is_empty() && self.0.contains(&short(id))
    }
}
