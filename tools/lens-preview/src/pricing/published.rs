//! Checks what Lens charges against the prices Anthropic and OpenAI publish.
//!
//! `scripts/check-prices.sh` downloads both pages and runs the ignored test
//! here on them. It reads the pages' price tables and asks `price_at` for the
//! same figures, so it tests what a request would really cost, multipliers
//! and long-prompt rates included. Lens itself never opens a connection.
//!
//! A page this can't read is an error, never a pass: a table that is gone,
//! has other columns or holds a cell that isn't a price. Whatever else could
//! hold a price (a table this doesn't know, a note beside a model's name, a
//! new footnote or promotion) is named for a person to read. Each maker's
//! page is compared even when the other's can't be.

use super::*;
use std::cell::Cell;
use std::collections::BTreeMap;

/// Input, cache read, the two cache writes and output, in dollars per
/// million tokens. None is no price.
type Prices = [Option<f64>; 5];

/// A model, a tier and whether the prompt is past the model's limit.
type Key = (String, &'static str, bool);

/// What a page says, as far as Lens prices it.
#[derive(Default)]
struct Page {
    /// Each part's price: the outer None where the table has no such column,
    /// the inner one where it prints "-".
    prices: BTreeMap<Key, [Option<Option<f64>>; 5]>,
    /// The longest prompt that pays the short price.
    limit: u64,
    /// What a person has to read, because this can't.
    unknown: Vec<String>,
}

const TIERS: [(&str, Tier); 4] = [
    ("standard", Tier::Standard),
    ("fast", Tier::Fast),
    ("ultrafast", Tier::Ultrafast),
    ("flex", Tier::Flex),
];

/// Models on OpenAI's page that neither Claude Code nor Codex runs.
fn not_for_coding(model: &str) -> bool {
    ["-law", "-healthcare", "-search-api"]
        .iter()
        .any(|end| model.ends_with(end))
        || model.contains("rosalind")
        || model.starts_with("text-embedding-")
        || model.starts_with("omni-moderation-")
        || model == "chat-latest"
}

/// Anthropic took these models' fast mode away and stopped printing its
/// price. Older logs can still hold fast requests.
const NO_LONGER_FAST: [&str; 3] = ["claude-opus-4-6", "claude-opus-4-7", "claude-opus-4-8"];

/// Lens keeps a long-prompt price for the beta these had; the page doesn't.
const NO_LONGER_LONG: [&str; 2] = ["claude-sonnet-4-5", "claude-sonnet-4"];

/// Tables of model prices that Lens has no use for: the heading and how the
/// columns start. Batch isn't something Claude Code or Codex runs.
const CLAUDE_UNUSED: [(&str, &str); 2] = [
    ("Batch processing", "Model | Batch input | Batch output"),
    ("Prompt caching", "Model | Cache hit multiplier | "),
];
const OPENAI_UNUSED: [(&str, &str); 5] = [
    ("Batch", "Model | "),
    ("Grouped Pricing Table data", "Model | Modality | "),
    ("Grouped Pricing Table data", "Model | Use case | "),
    ("Pricing Table data", "Model | Active audio | "),
    ("Pricing Table data", "Model | Training | "),
];

/// OpenAI prints GPT-5.4's flex cache read, $0.125, as $0.13.
const ROUNDED: (&str, &str, f64, f64) = ("gpt-5.4", "flex", 0.13, 0.125);

/// A Markdown table, with the nearest heading above it.
struct Table {
    heading: String,
    /// The last line of plain text above that heading. OpenAI's page names
    /// a table's speed there.
    above: String,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    /// Whether its prices were read.
    read: Cell<bool>,
}

impl Table {
    /// Whether it could hold a model's price: a dollar sign, and models in
    /// its header or first column.
    fn prices_models(&self) -> bool {
        let first = self.rows.iter().filter_map(|r| r.first());
        let mut names = self.header.iter().chain(first);
        let mut cells = self.rows.iter().flatten().chain(&self.header);
        cells.any(|c| c.contains('$'))
            && names.any(|c| {
                c == "Model"
                    || ["Claude ", "claude-", "gpt-"]
                        .iter()
                        .any(|m| c.starts_with(m))
            })
    }
}

fn tables(page: &str) -> Vec<Table> {
    let cells = |line: &str| -> Vec<String> {
        line.trim_matches('|')
            .split(" | ")
            .map(|c| c.trim().to_string())
            .collect()
    };
    let (mut heading, mut above) = (String::new(), String::new());
    let mut found: Vec<Table> = Vec::new();
    let mut inside = false;
    for line in page.lines().map(str::trim) {
        if !line.starts_with('|') {
            inside = false;
            if line.starts_with('#') {
                heading = line.trim_start_matches('#').trim().to_string();
            } else if !line.is_empty() {
                above = line.to_string();
            }
        } else if !inside {
            inside = true;
            found.push(Table {
                heading: heading.clone(),
                above: above.clone(),
                header: cells(line),
                rows: Vec::new(),
                read: Cell::new(false),
            });
        } else if !line.bytes().all(|b| b"|-: ".contains(&b)) {
            found.last_mut().unwrap().rows.push(cells(line));
        }
    }
    found
}

/// A cell as dollars per million tokens: "$0.20 / MTok<sup>1</sup>",
/// "$16 USD / MTok", "$2.50", or "-" for no price.
fn dollars(cell: &str) -> Result<Option<f64>, String> {
    if cell == "-" {
        return Ok(None);
    }
    let bad = || format!("can't read the price {cell:?}");
    let rest = cell.strip_prefix('$').ok_or_else(bad)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let (number, unit) = rest.split_at(end);
    // A footnote's number may follow, and nothing after it.
    let (unit, note) = unit.split_once("<sup>").unwrap_or((unit, "0</sup>"));
    let note = note.strip_suffix("</sup>").ok_or_else(bad)?;
    if !["", "/ MTok", "USD / MTok"].contains(&unit.trim())
        || !note.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    number.parse().map(Some).map_err(|_| bad())
}

/// The one table under `heading` whose header is `header`.
fn table<'a>(all: &'a [Table], heading: &str, header: &str) -> Result<&'a Table, String> {
    let mut found = all
        .iter()
        .filter(|t| t.heading == heading && t.header.join(" | ") == header);
    match (found.next(), found.next()) {
        (Some(t), None) if !t.rows.is_empty() => {
            t.read.set(true);
            Ok(t)
        }
        _ => Err(format!(
            "no single table under {heading:?} with the columns {header:?}"
        )),
    }
}

impl Page {
    /// Adds one row's price cells, given as (part, cell).
    fn add(&mut self, key: Key, cells: &[(usize, &String)]) -> Result<(), String> {
        let mut parts = [None; 5];
        for (part, cell) in cells {
            parts[*part] = Some(dollars(cell).map_err(|e| format!("{}: {e}", key.0))?);
        }
        match self.prices.insert(key.clone(), parts) {
            Some(_) => Err(format!("{} is listed twice under {}", key.0, key.1)),
            None => Ok(()),
        }
    }

    /// `name` without the note in brackets after it. A note that isn't one of
    /// `known` could be about the price, so a person has to read it.
    fn name(&mut self, name: &str, known: &[&str]) -> String {
        let (model, note) = name.split_once(" (").unwrap_or((name, ""));
        if !note.is_empty() && !known.iter().any(|k| note.starts_with(k)) {
            self.unknown
                .push(format!("a new note after a model's name: {}", start(name)));
        }
        model.to_string()
    }

    /// Lists the tables of model prices nothing read, and the footnotes and
    /// promotions that weren't there when `saved` was.
    fn look_for_news(&mut self, page: &str, saved: &str, all: &[Table], unused: &[(&str, &str)]) {
        for t in all.iter().filter(|t| !t.read.get() && t.prices_models()) {
            let header = t.header.join(" | ");
            if !unused
                .iter()
                .any(|(h, columns)| t.heading == *h && header.starts_with(columns))
            {
                self.unknown.push(format!(
                    "a price table this check doesn't know, under {:?}: {}",
                    t.heading,
                    start(&header)
                ));
            }
        }
        for line in page.lines().map(str::trim) {
            let low = line.to_lowercase();
            if (line.starts_with("*<sup>")
                || low.contains("promotional")
                || low.contains("introductory"))
                // OpenAI's promotions on legal and healthcare models, which
                // `not_for_coding` leaves out, share one sentence.
                && !low.contains("astra for law")
                && !saved.contains(line)
            {
                self.unknown
                    .push(format!("a new footnote or promotion: {}", start(line)));
            }
        }
    }
}

/// The start of a piece of the page, for the report.
fn start(text: &str) -> String {
    text.chars().take(300).collect()
}

/// `row`'s cells after the name, or an error when there are too few or many.
fn price_cells(row: &[String], skip: usize, n: usize) -> Result<&[String], String> {
    match row.get(skip..) {
        Some(cells) if cells.len() == n => Ok(cells),
        _ => Err(format!("a row has the wrong number of cells: {row:?}")),
    }
}

const CLAUDE_HEADER: &str = "Model | Base input tokens | 5m cache writes | 1h cache writes | \
                             Cache hits and refreshes | Output tokens";

fn read_claude(page: &str) -> Result<Page, String> {
    let all = tables(page);
    let mut out = Page {
        limit: 100_000,
        ..Page::default()
    };
    // "Claude Opus 4.1 ([retired…](…))" is claude-opus-4-1.
    let id = |out: &mut Page, name: &str| {
        let known = [
            "[limited availability]",
            "[deprecated",
            "[retired",
            "for prompts ",
        ];
        out.name(name, &known)
            .to_lowercase()
            .replace([' ', '.'], "-")
    };
    for row in &table(&all, "Model pricing", CLAUDE_HEADER)?.rows {
        let c = price_cells(row, 1, 5)?;
        let long = match row[0].split_once("(for prompts ") {
            None | Some((_, "up to 100,000 tokens)")) => false,
            Some((_, "over 100,000 tokens)")) => true,
            Some(_) => return Err(format!("a new prompt limit: {:?}", row[0])),
        };
        let cells = [(0, &c[0]), (2, &c[1]), (3, &c[2]), (1, &c[3]), (4, &c[4])];
        let key = (id(&mut out, &row[0]), "standard", long);
        out.add(key, &cells)?;
    }
    for row in &table(&all, "Fast mode pricing", "Model | Input | Output")?.rows {
        let c = price_cells(row, 1, 2)?;
        let key = (id(&mut out, &row[0]), "fast", false);
        out.add(key, &[(0, &c[0]), (4, &c[1])])?;
    }
    if !page.contains("US-only inference through the `inference_geo` parameter incurs a 1.1x") {
        return Err("no longer says US-only requests cost 1.1x".into());
    }
    out.look_for_news(page, CLAUDE, &all, &CLAUDE_UNUSED);
    Ok(out)
}

const OPENAI_HEADER: &str = "Model | \
    Short context input | Short context output | Short context cached input | \
    Short context 30m write | Short context 12h write | \
    Long context input | Long context output | Long context cached input | \
    Long context 30m write | Long context 12h write";
const OPENAI_SHORT_HEADER: &str = "Model | Input | Output | Cached input";
const OPENAI_GROUPED: &str = "Category | Model | Input | Output | Cached input";

fn read_openai(page: &str) -> Result<Page, String> {
    let all = tables(page);
    let mut out = Page {
        limit: 272_000,
        ..Page::default()
    };
    for (tier, heading, has_short) in [
        ("standard", "Standard pricing data", true),
        ("fast", "Fast pricing data", true),
        ("ultrafast", "Ultrafast pricing data", false),
        ("flex", "Flex", true),
    ] {
        // "gpt-5.5 (<272K context length)" is gpt-5.5.
        let id = |out: &mut Page, name: &str| out.name(name, &["<272K context length)"]);
        for row in &table(&all, heading, OPENAI_HEADER)?.rows {
            for (long, c) in price_cells(row, 1, 10)?.chunks(5).enumerate() {
                let cells = [(0, &c[0]), (4, &c[1]), (1, &c[2]), (2, &c[3]), (3, &c[4])];
                let key = (id(&mut out, &row[0]), tier, long == 1);
                out.add(key, &cells)?;
            }
        }
        if has_short {
            for row in &table(&all, heading, OPENAI_SHORT_HEADER)?.rows {
                let c = price_cells(row, 1, 3)?;
                let cells = [(0, &c[0]), (4, &c[1]), (1, &c[2])];
                let key = (id(&mut out, &row[0]), tier, false);
                out.add(key, &cells)?;
            }
        }
    }
    // Codex and cyber models are in tables grouped by category, one a tier.
    let mut grouped = Vec::new();
    for t in &all {
        let header = t.header.join(" | ");
        let Some(writes) = header.strip_prefix(OPENAI_GROUPED) else {
            continue;
        };
        let tier = match t.above.rsplit(' ').next() {
            Some("Standard") => "standard",
            Some("Fast") => "fast",
            _ => return Err(format!("a price table of unknown speed: {:?}", t.above)),
        };
        let n = match writes {
            " | 30m write | 12h write" => 5,
            "" => 3,
            _ => return Err(format!("new columns in a price table: {header:?}")),
        };
        grouped.push(tier);
        t.read.set(true);
        for row in &t.rows {
            let c = price_cells(row, 2, n)?;
            let (model, length) = row[1].split_once(" (").unwrap_or((&row[1], ""));
            if not_for_coding(model) {
                continue;
            }
            let long = match length {
                "" | "short context)" => false,
                "long context)" => true,
                _ => return Err(format!("a new prompt length: {:?}", row[1])),
            };
            let mut cells = vec![(0, &c[0]), (4, &c[1]), (1, &c[2])];
            if n == 5 {
                cells.extend([(2, &c[3]), (3, &c[4])]);
            }
            out.add((model.to_string(), tier, long), &cells)?;
        }
    }
    grouped.sort_unstable();
    if grouped != ["fast", "standard"] {
        return Err(format!("the specialized models' tables are {grouped:?}"));
    }
    if !page.contains("requests with up to 272,000 input tokens") {
        return Err("no longer says long prompts start past 272,000 tokens".into());
    }
    out.look_for_news(page, OPENAI, &all, &OPENAI_UNUSED);
    Ok(out)
}

/// What Lens charges at `at` for each part, in dollars per million tokens.
/// A short request sits exactly on `limit`, the page's own, and a long one
/// just past it, so a limit that differs in Lens shows too.
fn lens(model: &str, tier: Tier, long: bool, limit: u64, at: i64) -> Prices {
    let n = limit + u64::from(long);
    std::array::from_fn(|i| {
        let mut u = Usage::default();
        let part = match i {
            0 => (&mut u.fresh, 0),
            1 => (&mut u.cache_read, 1),
            2 => (&mut u.write_5m, 2),
            3 => (&mut u.write_1h, 2),
            _ => {
                u.fresh = n;
                (&mut u.output, 3)
            }
        };
        let cents = part.1;
        *part.0 = n;
        price_at(model, &u, tier, at).map(|c| c[cents] / n as f64 * 1e4)
    })
}

fn show(price: Option<f64>) -> String {
    price.map_or("no price".into(), |p| {
        // Up to four decimals, without trailing zeros: $0.0625, $5.
        let digits = format!("{p:.4}");
        format!("${}", digits.trim_end_matches('0').trim_end_matches('.'))
    })
}

/// Every place where `page` and Lens disagree at `at`, one line each.
/// `source` is the page's address, as the table's entries give it.
fn differences(page: &Page, source: &str, at: i64) -> Vec<String> {
    const PARTS: [&str; 5] = [
        "input",
        "cache read",
        "short cache write",
        "long cache write",
        "output",
    ];
    let same = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        (a, b) => a == b,
    };
    let prompt = |long: bool| if long { ", long prompts" } else { "" };
    let mut lines = page.unknown.clone();
    for ((model, tier_name, long), printed) in &page.prices {
        let tier = TIERS.iter().find(|(n, _)| n == tier_name).unwrap().1;
        if lookup(model, at).is_none() {
            let (input, output) = (printed[0].flatten(), printed[4].flatten());
            lines.push(format!(
                "{model}, {tier_name}{}: new on the page at {} input, {} output; Lens has no entry",
                prompt(*long),
                show(input),
                show(output)
            ));
            continue;
        }
        let ours = lens(model, tier, *long, page.limit, at);
        for (i, part) in PARTS.iter().enumerate() {
            let Some(theirs) = printed[i] else { continue };
            let rounded = i == 1
                && !long
                && (model.as_str(), *tier_name) == (ROUNDED.0, ROUNDED.1)
                && same(theirs, Some(ROUNDED.2))
                && same(ours[i], Some(ROUNDED.3));
            if !same(theirs, ours[i]) && !rounded {
                lines.push(format!(
                    "{model}, {tier_name}{}, {part}: the page says {}, Lens {}",
                    prompt(*long),
                    show(theirs),
                    show(ours[i])
                ));
            }
        }
    }
    // What Lens prices that the page no longer does.
    for e in TABLE.iter().filter(|e| {
        lookup(e.name, at).is_some_and(|now| now.until == e.until)
            && TABLE.iter().any(|t| t.name == e.name && t.source == source)
    }) {
        // Foundry's fast models aren't on the page: they cost what the model
        // they're named after costs in fast mode.
        if let Some(base) = e.name.strip_suffix("-fast") {
            let fast = lens(base, Tier::Fast, false, page.limit, at);
            let named = lens(e.name, Tier::Standard, false, page.limit, at);
            for (part, (fast, named)) in PARTS.iter().zip(fast.into_iter().zip(named)) {
                if !same(fast, named) {
                    lines.push(format!(
                        "{}, {part}: Lens says {}, but {} for {base} in fast mode",
                        e.name,
                        show(named),
                        show(fast)
                    ));
                }
            }
            continue;
        }
        for (tier_name, tier) in TIERS {
            let retired = tier == Tier::Fast && NO_LONGER_FAST.contains(&e.name);
            for long in [false, true] {
                let limit = match e.prompt_limit {
                    _ if !long => 0,
                    Some((limit, _)) if !NO_LONGER_LONG.contains(&e.name) => limit,
                    _ => continue,
                };
                let key = (e.name.to_string(), tier_name, long);
                if !retired
                    && !page.prices.contains_key(&key)
                    && lens(e.name, tier, long, limit.max(1), at)[0].is_some()
                {
                    lines.push(format!(
                        "{}, {tier_name}{}: Lens has a price, the page no longer does",
                        e.name,
                        prompt(long)
                    ));
                }
            }
        }
    }
    lines
}

/// One maker's part of the report `scripts/check-prices.sh` prints, and
/// whether all of it matches. Err is why there is no page to compare.
fn part(
    maker: &str,
    page: Result<String, String>,
    read: fn(&str) -> Result<Page, String>,
    source: &str,
    at: i64,
) -> (bool, String) {
    match page.and_then(|text| read(&text)) {
        Err(why) => (
            false,
            format!("{maker}: NOT CHECKED, none of its prices were compared: {why}\n"),
        ),
        Ok(page) => {
            let lines = differences(&page, source, at);
            let rows = page.prices.len();
            let text = match lines.len() {
                0 => format!("{maker}: all {rows} price rows on the page match Lens.\n"),
                n => format!("{maker}: {n} to look at\n- {}\n", lines.join("\n- ")),
            };
            (lines.is_empty(), text)
        }
    }
}

/// Both makers' parts. One that can't be read doesn't hide the other's.
fn report(
    claude: Result<String, String>,
    openai: Result<String, String>,
    at: i64,
) -> (bool, String) {
    let (a, claude) = part("Anthropic", claude, read_claude, CLAUDE_SOURCE, at);
    let (b, openai) = part("OpenAI", openai, read_openai, OPENAI_SOURCE, at);
    (a && b, claude + &openai)
}

/// Run by `scripts/check-prices.sh`, which downloads the pages into the
/// folder named by `LENS_PRICE_PAGES` and reads `report.txt` back.
#[test]
#[ignore = "needs the pages scripts/check-prices.sh downloads"]
fn lens_matches_the_published_prices() {
    let dir = std::path::PathBuf::from(std::env::var_os("LENS_PRICE_PAGES").unwrap());
    // The script leaves no file where a download failed.
    let page = |name: &str, source: &str| {
        std::fs::read_to_string(dir.join(name)).map_err(|_| format!("couldn't download {source}"))
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let (ok, text) = report(
        page("claude.md", CLAUDE_SOURCE),
        page("openai.md", OPENAI_SOURCE),
        now,
    );
    std::fs::write(dir.join("report.txt"), &text).unwrap();
    assert!(ok, "{text}");
}

// The price tables, footnotes and promotions of both pages as they were on
// December 24, 2026. Tables Lens has no use for are cut to a few rows.
const CLAUDE: &str = include_str!("../../tests/data/prices/claude.md");
const OPENAI: &str = include_str!("../../tests/data/prices/openai.md");
const SAVED: i64 = pacific(2026, 12, 24, 8);

/// `page` with one piece of text replaced, which has to be there.
fn edit(page: &str, from: &str, to: &str) -> String {
    assert!(page.contains(from), "{from:?} isn't on the saved page");
    page.replacen(from, to, 1)
}

/// Both pages against Lens, or the first that can't be read.
fn check(claude: &str, openai: &str, at: i64) -> Result<Vec<String>, String> {
    let mut lines = differences(&read_claude(claude)?, CLAUDE_SOURCE, at);
    lines.extend(differences(&read_openai(openai)?, OPENAI_SOURCE, at));
    Ok(lines)
}

// Every price on both saved pages, for every model, tier and prompt length.
#[test]
fn saved_pages_match_the_table() {
    let lines = check(CLAUDE, OPENAI, SAVED).unwrap();
    assert!(lines.is_empty(), "{}", lines.join("\n"));
    // It really compared them: 24 Claude rows and five in fast mode; 24, 20,
    // 4 and 16 rows for OpenAI's tiers, and 9 Codex and cyber rows, with
    // both prompt lengths of a row counted.
    assert_eq!(read_claude(CLAUDE).unwrap().prices.len(), 24 + 5);
    let openai = read_openai(OPENAI).unwrap().prices;
    let rows = |tier: &str| openai.keys().filter(|k| k.1 == tier).count();
    assert_eq!(rows("standard"), 15 * 2 + 9 + 9);
    assert_eq!(rows("fast"), 13 * 2 + 7 + 1);
    assert_eq!(rows("ultrafast"), 4 * 2);
    assert_eq!(rows("flex"), 12 * 2 + 4);
}

// The three things a person has to hear about: a price that moved, a model
// Lens doesn't know, and one the provider stopped listing.
#[test]
fn a_changed_new_or_removed_price_is_named() {
    let haiku = "| Claude Haiku 4.5 | $1 / MTok |";
    let page = edit(CLAUDE, haiku, "| Claude Haiku 4.5 | $1.10 / MTok |");
    assert_eq!(
        check(&page, OPENAI, SAVED).unwrap(),
        ["claude-haiku-4-5, standard, input: the page says $1.1, Lens $1"]
    );
    let page = edit(CLAUDE, "| Claude Opus 5.6 |", "| Claude Opus 5.7 |");
    assert_eq!(
        check(&page, OPENAI, SAVED).unwrap(),
        [
            "claude-opus-5-7, standard: new on the page at $4 input, $20 output; Lens has no entry",
            "claude-opus-5-6, standard: Lens has a price, the page no longer does",
        ]
    );
    // A tier, a long prompt and a price that was "-" before.
    let long = "| $12.50 | $75.00 | $1.25 | - | - | - | - | - | - | - |";
    let page = edit(
        OPENAI,
        long,
        "| $12.50 | $75.00 | $1.25 | - | - | $25.00 | - | - | - | - |",
    );
    assert_eq!(
        check(CLAUDE, &page, SAVED).unwrap(),
        ["gpt-5.5, fast, long prompts, input: the page says $25, Lens no price"]
    );
    let page = edit(
        OPENAI,
        "| Codex | gpt-5.3-codex |",
        "| Codex | gpt-7-codex |",
    );
    let lines = check(CLAUDE, &page, SAVED).unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("gpt-7-codex, standard: new on the page at $1.75 input"));
    assert!(lines[1].starts_with("gpt-5.3-codex, standard: Lens has a price"));
    // The rounded cell is let through only while both figures stand.
    let page = edit(OPENAI, "| $7.50 | $0.13 |", "| $7.50 | $0.14 |");
    assert_eq!(check(CLAUDE, &page, SAVED).unwrap().len(), 1);
}

// A page that changed shape, or an error page served as if it were the real
// one, must fail. Read as "nothing changed", it would hide every change.
#[test]
fn an_unreadable_page_never_passes() {
    let both = [
        ("", OPENAI.to_string()),
        (CLAUDE, String::new()),
        ("<html><body>Just a moment...</body></html>", OPENAI.into()),
        // Cut off halfway.
        (
            &CLAUDE[..CLAUDE.find("### Fast mode").unwrap()],
            OPENAI.into(),
        ),
        (CLAUDE, OPENAI[..OPENAI.find("#### Flex").unwrap()].into()),
        (
            CLAUDE,
            edit(OPENAI, "\n### Fast pricing data", "\n### Fast"),
        ),
        // Columns that moved, a cell that isn't a price, another unit.
        (
            CLAUDE,
            edit(OPENAI, "| Input | Output |", "| Output | Input |"),
        ),
        (CLAUDE, edit(OPENAI, "$8.00", "from $8.00")),
        (CLAUDE, edit(OPENAI, "$8.00", "$8.00 / 1K")),
        (CLAUDE, edit(OPENAI, "| $8.00 |", "|")),
        // Facts Lens takes from the text, not a table.
        (CLAUDE, edit(OPENAI, "272,000 input", "400,000 input")),
    ];
    for (i, (claude, openai)) in both.iter().enumerate() {
        let result = check(claude, openai, SAVED);
        assert!(result.is_err(), "case {i}: {result:?}");
        let (ok, text) = report(Ok(claude.to_string()), Ok(openai.clone()), SAVED);
        assert!(!ok && text.contains("NOT CHECKED"), "{text}");
    }
    let page = edit(CLAUDE, "incurs a 1.1x", "incurs a 1.2x");
    assert!(check(&page, OPENAI, SAVED).is_err());
    let page = edit(
        CLAUDE,
        "(for prompts over 100,000",
        "(for prompts over 200,000",
    );
    assert!(check(&page, OPENAI, SAVED).is_err());
}

// OpenAI's page may refuse the download. Anthropic's prices, and a change in
// them, still have to show, and the report may never read as a pass.
#[test]
fn one_page_that_fails_does_not_hide_the_other() {
    let gone = || Err("couldn't download it".to_string());
    let (ok, text) = report(Ok(CLAUDE.into()), gone(), SAVED);
    assert!(!ok);
    assert_eq!(
        text,
        "Anthropic: all 29 price rows on the page match Lens.\n\
         OpenAI: NOT CHECKED, none of its prices were compared: couldn't download it\n"
    );
    let page = edit(CLAUDE, "Haiku 4.5 | $1 /", "Haiku 4.5 | $1.10 /");
    let (ok, text) = report(Ok(page), gone(), SAVED);
    assert!(
        !ok && text.contains("claude-haiku-4-5, standard, input"),
        "{text}"
    );
    assert!(!report(gone(), Ok(OPENAI.into()), SAVED).0);
    assert!(report(Ok(CLAUDE.into()), Ok(OPENAI.into()), SAVED).0);
}

// The tables Lens reads can all still match while a price stands somewhere
// else on the page. Each of these passed as "nothing changed" once.
#[test]
fn a_price_outside_the_known_tables_is_named() {
    let without = |page: &str, row: &str| -> String {
        assert!(page.lines().any(|l| l.starts_with(row)), "{row}");
        let kept = page.lines().filter(|l| !l.starts_with(row));
        kept.collect::<Vec<_>>().join("\n")
    };
    let named = |claude: &str, openai: &str, what: &str| {
        let lines = check(claude, openai, SAVED).unwrap();
        assert!(lines.iter().any(|l| l.contains(what)), "{what}: {lines:?}");
    };
    // A long-prompt price that is gone, by itself or as one flat price.
    named(
        &without(CLAUDE, "| Claude Haiku 5.5 (for prompts over"),
        OPENAI,
        "claude-haiku-5-5, standard, long prompts: Lens has a price",
    );
    let page = edit(
        &without(OPENAI, "| gpt-5.5 (<272K"),
        "| gpt-5.4-mini | $0.75 |",
        "| gpt-5.5 | $5.00 | $30.00 | $0.50 |\n| gpt-5.4-mini | $0.75 |",
    );
    named(
        CLAUDE,
        &page,
        "gpt-5.5, standard, long prompts: Lens has a price",
    );
    // A model in a table of its own.
    let page = edit(
        CLAUDE,
        "### Data residency",
        "### Preview\n\n| Model | Input |\n| --- | --- |\n| Claude Opus 6 | $1 |\n\n### Data residency",
    );
    named(
        &page,
        OPENAI,
        "doesn't know, under \"Preview\": Model | Input",
    );
    // Rows cut off from their table by a line that isn't a row.
    let page = edit(
        OPENAI,
        "\n| gpt-5.4-nano |",
        "\n<br>\n| gpt-7 | $1.00 | $1.00 | $1.00 |\n| gpt-5.4-nano |",
    );
    named(
        CLAUDE,
        &page,
        "doesn't know, under \"Standard pricing data\": gpt-7",
    );
    // A note beside a name, a footnote and a promotion.
    let page = edit(
        CLAUDE,
        "| Claude Opus 5.6 |",
        "| Claude Opus 5.6 (until May 1) |",
    );
    named(
        &page,
        OPENAI,
        "a new note after a model's name: Claude Opus 5.6 (until",
    );
    let page = edit(OPENAI, "gpt-5.5 (<272K", "gpt-5.5 (<400K");
    named(
        CLAUDE,
        &page,
        "a new note after a model's name: gpt-5.5 (<400K",
    );
    let page = edit(
        CLAUDE,
        "*<sup>3 The $2/$10",
        "*<sup>3 Until May 1, the $2/$10",
    );
    named(
        &page,
        OPENAI,
        "a new footnote or promotion: *<sup>3 Until May 1",
    );
    let page = edit(OPENAI, "ends February 28, 2027", "ends March 31, 2027");
    named(
        CLAUDE,
        &page,
        "a new footnote or promotion: Promotional Ultrafast",
    );
    // Words after a price's footnote number.
    let page = edit(
        CLAUDE,
        "$2 / MTok<sup>3</sup>",
        "$2 / MTok<sup>3</sup> until May 1",
    );
    assert!(check(&page, OPENAI, SAVED).is_err());
}

// Lens's own long-prompt limits are held to the page's, not to themselves.
#[test]
fn prompt_limits_are_the_pages() {
    for e in TABLE.iter().filter(|e| e.until.is_none()) {
        let Some((limit, _)) = e.prompt_limit else {
            continue;
        };
        if !NO_LONGER_LONG.contains(&e.name) {
            let page = if e.source == CLAUDE_SOURCE {
                read_claude(CLAUDE)
            } else {
                read_openai(OPENAI)
            };
            assert_eq!(limit, page.unwrap().limit, "{}", e.name);
        }
    }
}
