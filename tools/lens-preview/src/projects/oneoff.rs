//! Folders that were made for one chat or one try, told by their names. An
//! agent's app makes one a chat: with the day and a number in it, or out of
//! the chat's first words. Each has a little spend and none is a project, so
//! Lens keeps them as one. A folder that names a repo is never one of them,
//! and the person can always say otherwise.

/// Words that say a folder is for now.
const PASSING: &[&str] = &[
    "chat",
    "demo",
    "draft",
    "job",
    "new",
    "output",
    "playground",
    "project",
    "run",
    "sandbox",
    "scratch",
    "session",
    "task",
    "temp",
    "test",
    "tests",
    "thread",
    "tmp",
    "trial",
    "try",
    "untitled",
    "workspace",
];
/// Words people talk to an agent with, and seldom name a project by.
const TALK: &[&str] = &[
    "am", "are", "can", "could", "do", "have", "help", "how", "i", "id", "im", "is", "lets", "me",
    "my", "need", "please", "should", "that", "this", "want", "what", "why", "would", "you",
    "your",
];
/// A chat's first words make a long name.
const SENTENCE: usize = 5;

pub(crate) fn made_up(name: &str) -> bool {
    let name = name.to_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let passing = |w: &&str| PASSING.contains(w);
    let id = words.last().is_some_and(|w| looks_random(w)) || dated(&words);
    // "scratch-20260105-k3x9", and "tmpk3x9ab" as programs make them.
    (id && words.first().is_some_and(passing))
        || (words.len() == 1 && name.strip_prefix("tmp").is_some_and(looks_random))
        || (words.len() >= SENTENCE && words.iter().filter(|w| TALK.contains(w)).count() >= 2)
}

/// Letters and digits in turn, as in "k3x9ab" or "9f8e2c", not as in a word
/// with a version ("gpt4", "2fast").
fn looks_random(word: &str) -> bool {
    let kinds: Vec<bool> = word.chars().map(|c| c.is_ascii_digit()).collect();
    let turns = kinds.windows(2).filter(|w| w[0] != w[1]).count();
    kinds.len() >= 4 && turns >= 2
}

/// A day of this century: 20260105, or 2026-01-05.
fn dated(words: &[&str]) -> bool {
    let day = |digits: &str| {
        let number = |at: std::ops::Range<usize>| digits[at].parse::<u32>().unwrap_or(0);
        digits.len() == 8
            && digits.bytes().all(|b| b.is_ascii_digit())
            && digits.starts_with("20")
            && (1..=12).contains(&number(4..6))
            && (1..=31).contains(&number(6..8))
    };
    words.iter().any(|w| day(w))
        || words
            .windows(3)
            .any(|w| w[0].len() == 4 && day(&w.concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_an_agent_made_for_one_chat() {
        for name in [
            "scratch-20260105-k3x9ab",
            "scratch-2026-01-05",
            "Session_2026-01-05_2",
            "tmpk3x9ab",
            "tmp-9f8e2c",
            "please-make-me-a-kite-chart",
            "can-you-look-at-this-kite",
        ] {
            assert!(made_up(name), "{name}");
        }
    }

    // Money moved out of a real project is worse than one name too many.
    #[test]
    fn names_that_a_person_gives_a_project() {
        for name in [
            "scratch",
            "test",
            "falcon",
            "falcon-2026-01-05",
            "falcon-k3x9ab",
            "test-kitchen",
            "new-harbor",
            "project-7",
            "demo2",
            "run4life",
            "the-lantern-by-the-harbor",
            "what-is-my-ip",
            "tmpfs",
            "chat-20261399",
        ] {
            assert!(!made_up(name), "{name}");
        }
    }
}
