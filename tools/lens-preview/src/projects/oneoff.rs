//! Folders that were made for one chat or one try, told by their names: an
//! agent's app makes one a chat, with the day and a random number in it. Each
//! has a little spend and none is a project, so Lens keeps them as one. A
//! folder that names a repo is never one of them, nor is one with any word in
//! its name that could be a project's, and the person can always say otherwise.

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

/// "scratch-2026-01-05-4be1f0", "tmp-9f8e2c", and "tmpk3x9ab" as programs make
/// them.
pub(crate) fn made_up(name: &str) -> bool {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let passing = |w: &&str| PASSING.contains(w);
    let hex = |w: &str| w.len() >= 6 && w.bytes().all(|b| b.is_ascii_hexdigit());
    let number = |w: &str| w.bytes().all(|b| b.is_ascii_digit());
    // Beside a day, more is a random number than on its own.
    let made = match dated(&words) {
        true => words
            .iter()
            .all(|w| passing(w) || number(w) || hex(w) || random(w)),
        false => words.iter().all(|w| passing(w) || random(w)) && words.iter().any(|w| random(w)),
    };
    (made && words.first().is_some_and(passing))
        || (words.len() == 1 && name.strip_prefix("tmp").is_some_and(random))
}

/// Letters and digits in turn, as in "k3x9ab" or "9f8e2c", not as in a word
/// with a number in it ("gpt4o", "i18n", "web3js").
fn random(word: &str) -> bool {
    let kinds: Vec<bool> = word.chars().map(|c| c.is_ascii_digit()).collect();
    let turns = kinds.windows(2).filter(|w| w[0] != w[1]).count();
    kinds.len() >= 6 && turns >= 3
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
            "scratch-2026-01-05-4be1f0",
            "scratch-2026-01-05-180295",
            "scratch-20260105-k3x9ab",
            "scratch-2026-01-05",
            "Session_2026-01-05_2",
            "new-chat-2026-01-05",
            "tmpk3x9ab",
            "tmp-9f8e2c",
        ] {
            assert!(made_up(name), "{name}");
        }
    }

    // Money moved out of a real project is worse than one name too many.
    #[test]
    fn names_that_a_person_gives_a_project() {
        for name in [
            "",
            "2026-01-05",
            "scratch",
            "test",
            "new-project",
            "falcon",
            "falcon-2026-01-05",
            "falcon-k3x9ab",
            "test-kitchen",
            "test-kitchen-2026-01-05",
            "chat-app-2026-01-05",
            "session-recorder-20260105",
            "new-harbor",
            "project-7",
            "project-ece6001",
            "demo-fall2026",
            "demo2",
            "demo-gpt4o",
            "demo-i18n",
            "test-a11y",
            "chat-e2ee",
            "sandbox-web3js",
            "run4life",
            "what-would-you-do-if-you-won",
            "tmpfs",
            "tmp-mp3-to-mp4",
            "chat-20261399",
            "проект-2026-01-05",
        ] {
            assert!(!made_up(name), "{name}");
        }
    }
}
