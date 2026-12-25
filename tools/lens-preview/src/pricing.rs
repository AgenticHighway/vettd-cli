//! Published API rates for the models local logs name, each with its source
//! and the day it was checked. A model is priced only by its own entry: a
//! name the table doesn't list stays unpriced, never $0 and never the price
//! of a model it resembles.
//!
//! Rates are USD per million tokens, for the request's own date where a
//! price has changed. The providers publish dates and no hour, so a change
//! applies from midnight Pacific time: OpenAI names that zone for the one
//! end date it gives a zone, and Anthropic is in it too.

pub(crate) const CLAUDE_SOURCE: &str = "https://platform.claude.com/docs/en/about-claude/pricing";
/// Anthropic's dated price changes.
pub(crate) const CLAUDE_CHANGES: &str =
    "https://platform.claude.com/docs/en/release-notes/overview";
/// Where Anthropic printed Opus 4.6's launch price for prompts over 200K.
pub(crate) const CLAUDE_OPUS_4_6: &str = "https://www.anthropic.com/news/claude-opus-4-6";
pub(crate) const OPENAI_SOURCE: &str = "https://developers.openai.com/api/docs/pricing";
/// OpenAI's dated price changes.
pub(crate) const OPENAI_CHANGES: &str = "https://developers.openai.com/api/docs/changelog";
/// Shut-down models have left the pricing page. Each keeps its price on its
/// own page, linked from this list.
pub(crate) const OPENAI_MODELS: &str = "https://developers.openai.com/api/docs/models/all";
pub(crate) const CHECKED: &str = "2026-12-24";

/// Midnight Pacific time, in Unix seconds. `behind` is the hours that zone
/// was behind UTC that day: 7 in summer time, 8 otherwise.
const fn pacific(year: i64, month: u32, day: u32, behind: i64) -> i64 {
    crate::data::days_from_civil(year, month, day) * 86_400 + behind * 3_600
}

// Faster and cheaper service tiers multiply a request's standard price. The
// providers print each tier's rates in full, and every part of them (input,
// cached input, cache writes, output) is the same multiple of standard.
//
// - Claude's fast mode: the pricing page prints input and output at twice
//   standard and says the caching multipliers apply on top. Opus 5.6's is
//   Anthropic's price for Claude Models on Google Cloud (Anthropic managed).
//   Google sets its own where it runs the model; Lens can't tell the two
//   apart and uses this one for both.
// - Claude Opus 4.6, 4.7 and 4.8 no longer have fast mode or a printed fast
//   price; theirs come from session-scanner's vendored overrides (rev
//   417f342), as do flex for GPT-5, its mini and nano, o3 and o4-mini.
// - Microsoft Foundry has no `speed`: fast mode there is its own model,
//   `claude-opus-5-5-fast` and so on. Anthropic bills Foundry at its own
//   published rates, so these have entries at the fast price, and a
//   multiplier of 1 in case a log marks them fast as well.
// - https://platform.claude.com/docs/en/build-with-claude/fast-mode

/// The service tier a request ran at. Anything but Standard multiplies the
/// price, and a model with no known multiplier for its tier stays unpriced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tier {
    #[default]
    Standard,
    /// Claude's fast mode; Codex's fast tier, once called priority.
    Fast,
    Flex,
    Ultrafast,
}

const FAST: [(&str, f64); 32] = [
    ("claude-fable-5-2-fast", 1.0),
    ("claude-mythos-5-2-fast", 1.0),
    ("claude-opus-5-5-fast", 1.0),
    ("claude-fable-5-2", 2.0),
    ("claude-mythos-5-2", 2.0),
    ("claude-opus-5-6", 2.0),
    ("claude-opus-5-5", 2.0),
    ("claude-opus-5", 2.0),
    ("claude-opus-4-8", 2.0),
    ("claude-opus-4-7", 6.0),
    ("claude-opus-4-6", 6.0),
    ("gpt-6.3-astra", 2.0),
    ("gpt-6.2-astra", 2.0),
    ("gpt-6.2-sol", 2.0),
    ("gpt-6.1-sol", 2.0),
    ("gpt-6.1-terra", 2.0),
    ("gpt-6-astra", 2.0),
    ("gpt-6-sol", 2.0),
    ("gpt-6-luna", 2.0),
    ("gpt-5.6-sol", 2.0),
    ("gpt-5.6-terra", 2.0),
    ("gpt-5.6-luna", 2.0),
    ("gpt-5.5", 2.5),
    ("gpt-5.4", 2.0),
    ("gpt-5.4-mini", 2.0),
    ("gpt-5.3-codex", 2.0),
    ("gpt-5.2", 2.0),
    ("gpt-5.1", 2.0),
    ("gpt-4.1", 1.75),
    ("gpt-4.1-mini", 1.75),
    ("gpt-4o", 1.7),
    ("gpt-4o-mini", 5.0 / 3.0),
];
const FLEX: [&str; 21] = [
    "gpt-6.1-sol",
    "gpt-6.1-terra",
    "gpt-6-astra",
    "gpt-6-sol",
    "gpt-6-luna",
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.5",
    "gpt-5.5-pro",
    "gpt-5.4",
    "gpt-5.4-mini",
    "gpt-5.4-nano",
    "gpt-5.4-pro",
    "gpt-5.2",
    "gpt-5.1",
    "gpt-5",
    "gpt-5-mini",
    "gpt-5-nano",
    "o3",
    "o4-mini",
];
/// OpenAI's pricing page gives both ends of GPT-6.2's promotion: 3x standard
/// through February 28, 2027, Pacific time, then 6x.
const ULTRAFAST: [(&str, f64, Option<i64>); 6] = [
    ("gpt-6.2-astra", 3.0, Some(pacific(2027, 3, 1, 8))),
    ("gpt-6.2-astra", 6.0, None),
    ("gpt-6.2-sol", 3.0, Some(pacific(2027, 3, 1, 8))),
    ("gpt-6.2-sol", 6.0, None),
    ("gpt-6.1-sol", 6.0, None),
    ("gpt-6-astra", 6.0, None),
];
/// Tiers whose long-context price OpenAI prints as "-", though the model's
/// standard tier has one, and until when. Fast mode took GPT-5.6's long
/// prompts from August 5, 2026 (changelog).
const SHORT_ONLY: [(&str, Tier, Option<i64>); 6] = [
    ("gpt-5.6-sol", Tier::Fast, Some(pacific(2026, 8, 5, 7))),
    ("gpt-5.6-terra", Tier::Fast, Some(pacific(2026, 8, 5, 7))),
    ("gpt-5.6-luna", Tier::Fast, Some(pacific(2026, 8, 5, 7))),
    ("gpt-5.5", Tier::Fast, None),
    ("gpt-5.4", Tier::Fast, None),
    ("gpt-5.5-pro", Tier::Flex, None),
];

/// How much a tier multiplies the model's standard price at `at` (Unix
/// seconds), or None when the tier has no known price for the model, or none
/// for a prompt past its long-context limit.
fn tier_multiplier(name: &str, tier: Tier, long: bool, at: i64) -> Option<f64> {
    let short_only = SHORT_ONLY
        .iter()
        .any(|(n, t, until)| *n == name && *t == tier && until.is_none_or(|u| at < u));
    if long && short_only {
        return None;
    }
    match tier {
        Tier::Standard => Some(1.0),
        Tier::Fast => FAST.iter().find(|(n, _)| *n == name).map(|(_, x)| *x),
        Tier::Flex => FLEX.contains(&name).then_some(0.5),
        Tier::Ultrafast => ULTRAFAST
            .iter()
            .find(|(n, _, until)| *n == name && until.is_none_or(|u| at < u))
            .map(|(_, x, _)| *x),
    }
}

/// What a Claude request that asked to run only in the US costs, on every
/// part: `usage.inference_geo` is "us". Claude 4.6 and later; earlier models
/// refuse the option.
pub(crate) const US_ONLY: f64 = 1.1;

/// Fresh input, cache read, cache write at its two lifetimes and output, per
/// million tokens. The lifetimes are Claude's 5 minutes and 1 hour, and
/// OpenAI's 30 minutes and 12 hours. A part the provider prints no price for
/// is None.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rates {
    pub(crate) input: f64,
    pub(crate) cache_read: Option<f64>,
    pub(crate) write_5m: Option<f64>,
    pub(crate) write_1h: Option<f64>,
    pub(crate) output: f64,
}

pub(crate) struct Entry {
    /// The model's name, without a date.
    pub(crate) name: &'static str,
    /// When these rates stopped applying, in Unix seconds; None while they
    /// still do. A model's past rates come before its present ones.
    pub(crate) until: Option<i64>,
    pub(crate) rates: Rates,
    /// Prompts (all input tokens) above this size pay `long` instead, or
    /// are unpriced when `long` is None.
    pub(crate) prompt_limit: Option<(u64, Option<Rates>)>,
    pub(crate) checked: &'static str,
    pub(crate) source: &'static str,
}

/// Claude: a 5-minute cache write is 1.25x input, a 1-hour one 2x.
const fn claude(name: &'static str, input: f64, read: f64, output: f64) -> Entry {
    Entry {
        name,
        until: None,
        rates: Rates {
            input,
            cache_read: Some(read),
            write_5m: Some(input * 1.25),
            write_1h: Some(input * 2.0),
            output,
        },
        prompt_limit: None,
        checked: CHECKED,
        source: CLAUDE_SOURCE,
    }
}

/// GPT-5.6 and later: a 30-minute cache write is 1.25x input, a 12-hour one
/// 2.5x. Prompts over 272K input tokens pay 2x for every kind of input and
/// 1.5x for output.
const fn openai(name: &'static str, input: f64, read: f64, output: f64) -> Entry {
    Entry {
        prompt_limit: Some((
            LONG_PROMPT,
            Some(openai_rates(input * 2.0, read * 2.0, output * 1.5)),
        )),
        rates: openai_rates(input, read, output),
        ..openai_older(name, input, Some(read), output)
    }
}

const fn openai_rates(input: f64, read: f64, output: f64) -> Rates {
    Rates {
        input,
        cache_read: Some(read),
        write_5m: Some(input * 1.25),
        write_1h: Some(input * 2.5),
        output,
    }
}

/// OpenAI prints separate rates for prompts above this many input tokens.
const LONG_PROMPT: u64 = 272_000;

/// Models before GPT-5.6: no cache-write price, and one rate for any prompt.
/// A pro model has no cached-input price either.
const fn openai_older(name: &'static str, input: f64, read: Option<f64>, output: f64) -> Entry {
    Entry {
        name,
        until: None,
        rates: Rates {
            input,
            cache_read: read,
            write_5m: None,
            write_1h: None,
            output,
        },
        prompt_limit: None,
        checked: CHECKED,
        source: OPENAI_SOURCE,
    }
}

/// GPT-5.4 and 5.5: as `openai_older`, with rates for prompts over 272K.
const fn openai_long(name: &'static str, input: f64, read: Option<f64>, output: f64) -> Entry {
    let long = Rates {
        input: input * 2.0,
        cache_read: match read {
            Some(r) => Some(r * 2.0),
            None => None,
        },
        write_5m: None,
        write_1h: None,
        output: output * 1.5,
    };
    Entry {
        prompt_limit: Some((LONG_PROMPT, Some(long))),
        ..openai_older(name, input, read, output)
    }
}

/// A shut-down model, at the price its own page still prints.
const fn openai_gone(name: &'static str, input: f64, read: Option<f64>, output: f64) -> Entry {
    Entry {
        source: OPENAI_MODELS,
        ..openai_older(name, input, read, output)
    }
}

/// `entry` as it was until `until`, with where the change was published.
const fn past(until: i64, source: &'static str, entry: Entry) -> Entry {
    Entry {
        until: Some(until),
        source,
        ..entry
    }
}

/// `entry` with its own rates for prompts over `limit` tokens; None where
/// they were dearer but Lens has no published figure.
const fn over(limit: u64, long: Option<Rates>, entry: Entry) -> Entry {
    Entry {
        prompt_limit: Some((limit, long)),
        ..entry
    }
}

pub(crate) const TABLE: [Entry; 74] = [
    claude("claude-fable-5-2", 8.0, 0.20, 40.0),
    claude("claude-fable-5-2-fast", 16.0, 0.40, 80.0),
    claude("claude-mythos-5-2", 8.0, 0.20, 40.0),
    claude("claude-mythos-5-2-fast", 16.0, 0.40, 80.0),
    claude("claude-fable-5-1", 10.0, 0.25, 50.0),
    claude("claude-mythos-5-1", 10.0, 0.25, 50.0),
    claude("claude-fable-5", 10.0, 1.0, 50.0),
    claude("claude-mythos-5", 10.0, 1.0, 50.0),
    claude("claude-opus-5-6", 4.0, 0.20, 20.0),
    claude("claude-opus-5-5", 4.0, 0.20, 20.0),
    claude("claude-opus-5-5-fast", 8.0, 0.40, 40.0),
    claude("claude-opus-5", 5.0, 0.50, 25.0),
    claude("claude-opus-4-8", 5.0, 0.50, 25.0),
    claude("claude-opus-4-7", 5.0, 0.50, 25.0),
    // Until March 13, 2026, a prompt over 200K paid more for the whole
    // request.
    past(
        pacific(2026, 3, 13, 7),
        CLAUDE_OPUS_4_6,
        over(
            200_000,
            Some(claude("", 10.0, 1.0, 37.50).rates),
            claude("claude-opus-4-6", 5.0, 0.50, 25.0),
        ),
    ),
    claude("claude-opus-4-6", 5.0, 0.50, 25.0),
    claude("claude-opus-4-5", 5.0, 0.50, 25.0),
    claude("claude-opus-4-1", 15.0, 1.50, 75.0),
    claude("claude-opus-4", 15.0, 1.50, 75.0),
    claude("claude-sonnet-5-6", 2.0, 0.10, 10.0),
    past(
        pacific(2026, 10, 7, 7),
        CLAUDE_CHANGES,
        claude("claude-sonnet-5-5", 2.0, 0.20, 10.0),
    ),
    claude("claude-sonnet-5-5", 2.0, 0.10, 10.0),
    claude("claude-sonnet-5", 2.0, 0.20, 10.0),
    past(
        pacific(2026, 3, 13, 7),
        CLAUDE_CHANGES,
        over(200_000, None, claude("claude-sonnet-4-6", 3.0, 0.30, 15.0)),
    ),
    claude("claude-sonnet-4-6", 3.0, 0.30, 15.0),
    // Sonnet 4.5 and 4 took prompts over 200K only in a beta that ended
    // April 30, 2026, and charged the whole request this much. Anthropic's
    // announcement (https://www.anthropic.com/news/1m-context) prints it for
    // Sonnet 4. Sonnet 4.5's comes from LiteLLM's price file (rev 0b070d25):
    // no Anthropic page prints it any more.
    over(
        200_000,
        SONNET_4_LONG,
        claude("claude-sonnet-4-5", 3.0, 0.30, 15.0),
    ),
    over(
        200_000,
        SONNET_4_LONG,
        claude("claude-sonnet-4", 3.0, 0.30, 15.0),
    ),
    over(
        100_000,
        Some(claude("", 0.50, 0.05, 2.50).rates),
        claude("claude-haiku-5-5", 0.10, 0.01, 0.50),
    ),
    claude("claude-haiku-4-5", 1.0, 0.10, 5.0),
    openai("gpt-6.3-astra", 8.0, 0.40, 40.0),
    openai("gpt-6.2-astra", 8.0, 0.40, 40.0),
    openai("gpt-6.2-sol", 2.0, 0.10, 10.0),
    openai("gpt-6.1-sol", 2.0, 0.10, 10.0),
    openai("gpt-6.1-terra", 1.0, 0.05, 5.0),
    openai("gpt-6-astra", 10.0, 1.0, 50.0),
    openai("gpt-6-sol", 2.0, 0.20, 10.0),
    openai("gpt-6-luna", 0.10, 0.01, 0.50),
    // GPT-5.6 Sol was on promotion from August 21 through November 30, 2026.
    // The changelog gives the start, and an end no earlier than November 21.
    // No OpenAI page still gives the end. Two sites report it from OpenAI's
    // own words: a customer email
    // (https://runtimewire.com/article/gpt-5-6-sol-promo-pricing-november-30-customer-email)
    // and the model page as it read on November 29
    // (https://tokencost.app/blog/gpt-5-6-sol-promo-ends-november-30).
    past(
        pacific(2026, 8, 21, 7),
        OPENAI_CHANGES,
        openai("gpt-5.6-sol", 5.0, 0.50, 30.0),
    ),
    past(
        pacific(2026, 12, 1, 8),
        OPENAI_CHANGES,
        openai("gpt-5.6-sol", 4.0, 0.40, 20.0),
    ),
    openai("gpt-5.6-sol", 5.0, 0.50, 30.0),
    // On July 30, 2026, Terra's price fell 20% and Luna's 80%.
    past(
        pacific(2026, 7, 30, 7),
        OPENAI_CHANGES,
        openai("gpt-5.6-terra", 2.50, 0.25, 15.0),
    ),
    openai("gpt-5.6-terra", 2.0, 0.20, 12.0),
    past(
        pacific(2026, 7, 30, 7),
        OPENAI_CHANGES,
        openai("gpt-5.6-luna", 1.0, 0.10, 6.0),
    ),
    openai("gpt-5.6-luna", 0.20, 0.02, 1.20),
    openai("gpt-6.2-cyber", 40.0, 2.0, 200.0),
    openai("gpt-6-cyber", 20.0, 2.0, 100.0),
    over(
        LONG_PROMPT,
        None,
        openai("gpt-5.6-cyber", 12.50, 1.25, 75.0),
    ),
    over(
        LONG_PROMPT,
        None,
        openai_older("gpt-5.5-cyber-preview", 12.50, Some(1.25), 75.0),
    ),
    openai_long("gpt-5.5", 5.0, Some(0.50), 30.0),
    openai_long("gpt-5.5-pro", 30.0, None, 180.0),
    openai_long("gpt-5.4", 2.50, Some(0.25), 15.0),
    openai_long("gpt-5.4-pro", 30.0, None, 180.0),
    openai_older("gpt-5.4-mini", 0.75, Some(0.075), 4.50),
    openai_older("gpt-5.4-nano", 0.20, Some(0.02), 1.25),
    openai_older("gpt-5.3-codex", 1.75, Some(0.175), 14.0),
    openai_older("gpt-5.2", 1.75, Some(0.175), 14.0),
    openai_older("gpt-5.2-pro", 21.0, None, 168.0),
    openai_older("gpt-5.1", 1.25, Some(0.125), 10.0),
    openai_older("gpt-4.1", 2.0, Some(0.50), 8.0),
    openai_older("gpt-4.1-mini", 0.40, Some(0.10), 1.60),
    openai_older("gpt-4o", 2.50, Some(1.25), 10.0),
    openai_older("gpt-4o-mini", 0.15, Some(0.075), 0.60),
    openai_gone("gpt-5.2-codex", 1.75, Some(0.175), 14.0),
    openai_gone("gpt-5.1-codex", 1.25, Some(0.125), 10.0),
    openai_gone("gpt-5.1-codex-max", 1.25, Some(0.125), 10.0),
    openai_gone("gpt-5.1-codex-mini", 0.25, Some(0.025), 2.0),
    openai_gone("gpt-5", 1.25, Some(0.125), 10.0),
    openai_gone("gpt-5-codex", 1.25, Some(0.125), 10.0),
    openai_gone("gpt-5-mini", 0.25, Some(0.025), 2.0),
    openai_gone("gpt-5-nano", 0.05, Some(0.005), 0.40),
    openai_gone("gpt-5-pro", 15.0, None, 120.0),
    openai_gone("codex-mini-latest", 1.50, Some(0.375), 6.0),
    openai_gone("o3", 2.0, Some(0.50), 8.0),
    openai_gone("o4-mini", 1.10, Some(0.275), 4.40),
];

const SONNET_4_LONG: Option<Rates> = Some(claude("", 6.0, 0.60, 22.50).rates);

/// The entry that prices `model` for a request made at `at` (Unix seconds).
pub(crate) fn lookup(model: &str, at: i64) -> Option<&'static Entry> {
    let name = base_name(model);
    TABLE
        .iter()
        .find(|e| e.name == name && e.until.is_none_or(|u| at < u))
}

/// A model's name as the table lists it: without the `[1m]` marker, the
/// release date (`-20251101`, `-2025-08-07`) or Google Cloud's `@` version,
/// none of which changes the price. Whatever else a name adds could, so it
/// stays part of the name, and unlisted.
fn base_name(model: &str) -> &str {
    // The one date that did: GPT-4o's first release cost more than the later
    // ones, and no OpenAI page prints its price any more.
    if model == "gpt-4o-2024-05-13" {
        return model;
    }
    let name = model.strip_suffix("[1m]").unwrap_or(model);
    let name = match name.split_once('@') {
        Some((n, "default" | "latest")) => n,
        Some((n, version)) if is_date(version, &[8]) => n,
        _ => name,
    };
    let dated = |len: usize| {
        name.len()
            .checked_sub(len)
            .and_then(|i| name.split_at_checked(i))
    };
    let name = match (dated(9), dated(11)) {
        (Some((n, d)), _) if d.starts_with('-') && is_date(&d[1..], &[8]) => n,
        (_, Some((n, d))) if d.starts_with('-') && is_date(&d[1..], &[4, 2, 2]) => n,
        _ => name,
    };
    // OpenAI routes the bare name to Sol.
    if name == "gpt-5.6" {
        "gpt-5.6-sol"
    } else {
        name
    }
}

/// Whether `s` is runs of digits of these lengths, joined by `-`.
fn is_date(s: &str, runs: &[usize]) -> bool {
    s.split('-').map(str::len).eq(runs.iter().copied())
        && s.bytes().all(|b| b == b'-' || b.is_ascii_digit())
}

/// One request's token parts. `write_5m + write_1h` is the cache write, at
/// `Rates`' two lifetimes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    pub(crate) fresh: u64,
    pub(crate) cache_read: u64,
    pub(crate) write_5m: u64,
    pub(crate) write_1h: u64,
    pub(crate) output: u64,
}

/// Cents per part (fresh input, cache read, cache write, output) for a
/// request made at `at` (Unix seconds), or None when the model or its tier
/// has no price, the prompt is outside the rates' range, or a part it used
/// has no published rate.
pub(crate) fn price_at(model: &str, u: &Usage, tier: Tier, at: i64) -> Option<[f64; 4]> {
    let entry = lookup(model, at)?;
    let prompt = u.fresh + u.cache_read + u.write_5m + u.write_1h;
    let long = entry.prompt_limit.is_some_and(|(limit, _)| prompt > limit);
    let rates = match entry.prompt_limit {
        Some((_, rates)) if long => rates?,
        _ => entry.rates,
    };
    let x = tier_multiplier(entry.name, tier, long, at)?;
    let cents = |tokens: u64, rate: f64| tokens as f64 * rate * x / 1e6 * 100.0;
    let part = |tokens: u64, rate: Option<f64>| match tokens {
        0 => Some(0.0),
        _ => rate.map(|r| cents(tokens, r)),
    };
    Some([
        cents(u.fresh, rates.input),
        part(u.cache_read, rates.cache_read)?,
        part(u.write_5m, rates.write_5m)? + part(u.write_1h, rates.write_1h)?,
        cents(u.output, rates.output),
    ])
}

/// Compares this table with the prices the providers publish.
#[cfg(test)]
mod published;

#[cfg(test)]
mod tests {
    use super::*;

    /// The day the table was checked: every present price applies.
    const NOW: i64 = pacific(2026, 12, 24, 8);
    const MILLION: u64 = 1_000_000;

    fn price(model: &str, u: &Usage) -> Option<[f64; 4]> {
        price_at(model, u, Tier::Standard, NOW)
    }

    /// Cents per million tokens of input, cache read, the two cache writes
    /// and output, each from a request that is under every prompt limit, or
    /// over every one when `long`.
    fn per_million(model: &str, tier: Tier, at: i64, long: bool) -> [Option<f64>; 5] {
        let n = if long { MILLION } else { 100_000 };
        let scale = (MILLION / n) as f64;
        let part = |i: usize, [fresh, cache_read, write_5m, write_1h, output]: [u64; 5]| {
            let u = Usage {
                fresh,
                cache_read,
                write_5m,
                write_1h,
                output,
            };
            price_at(model, &u, tier, at).map(|cents| cents[i] * scale)
        };
        [
            part(0, [n, 0, 0, 0, 0]),
            part(1, [0, n, 0, 0, 0]),
            part(2, [0, 0, n, 0, 0]),
            part(2, [0, 0, 0, n, 0]),
            part(3, [n, 0, 0, 0, n]),
        ]
    }

    /// `per_million` against dollars as the provider prints them; `None`
    /// where it prints none.
    fn assert_rates(model: &str, tier: Tier, at: i64, long: bool, dollars: [Option<f64>; 5]) {
        let got = per_million(model, tier, at, long);
        let same = got.iter().zip(dollars).all(|(g, d)| match (g, d) {
            (Some(g), Some(d)) => (g / 100.0 - d).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        });
        assert!(
            same,
            "{model} {tier:?} long={long}: {got:?} not {dollars:?}"
        );
    }

    fn all(input: f64, read: f64, w5m: f64, w1h: f64, output: f64) -> [Option<f64>; 5] {
        [Some(input), Some(read), Some(w5m), Some(w1h), Some(output)]
    }

    const NONE: [Option<f64>; 5] = [None; 5];

    // A model must price at its own rate, never that of an older model whose
    // name it extends: Opus 5.5 costs less than Opus 5.
    #[test]
    fn each_model_has_its_own_entry() {
        assert_eq!(
            lookup("claude-opus-5-5-20261120", NOW).unwrap().name,
            "claude-opus-5-5"
        );
        assert_eq!(lookup("claude-opus-5", NOW).unwrap().name, "claude-opus-5");
        assert!(lookup("claude-unknown-9", NOW).is_none());
    }

    // A second present price for a model would never be read, and a past one
    // listed after the present one wouldn't be either.
    #[test]
    fn table_lists_past_prices_first_and_one_present_price() {
        for (i, e) in TABLE.iter().enumerate() {
            let later: Vec<_> = TABLE[i + 1..].iter().filter(|o| o.name == e.name).collect();
            match e.until {
                None => assert!(later.is_empty(), "{} is listed twice", e.name),
                Some(until) => {
                    assert!(!later.is_empty(), "{} has no present price", e.name);
                    assert!(
                        later.iter().all(|o| o.until.is_none_or(|u| u > until)),
                        "{} is out of order",
                        e.name
                    );
                }
            }
            assert_eq!(base_name(e.name), e.name, "a log can never reach it");
        }
        for (name, _) in FAST {
            assert!(lookup(name, NOW).is_some(), "{name}");
        }
        for name in FLEX {
            assert!(lookup(name, NOW).is_some(), "{name}");
        }
        for (name, ..) in ULTRAFAST {
            assert!(lookup(name, NOW).is_some(), "{name}");
        }
    }

    // Most cache writes are 1-hour writes, which cost 2x input, not 1.25x.
    #[test]
    fn cache_writes_use_their_own_rate() {
        let u = Usage {
            write_1h: 1_000,
            write_5m: 200,
            ..Usage::default()
        };
        let cents = price("claude-opus-5", &u).unwrap();
        // 1,000 x $10/M + 200 x $6.25/M = $0.01125 = 1.125 cents.
        assert!((cents[2] - 1.125).abs() < 1e-9, "{cents:?}");
    }

    // Long prompts pay their own published tier. Without it, 599 Codex
    // requests in a real week were unpriced and four days read as partial.
    #[test]
    fn prompt_limits_change_the_rate() {
        let fresh = |n: u64| Usage {
            fresh: n,
            ..Usage::default()
        };
        let haiku = price("claude-haiku-5-5", &fresh(150_000)).unwrap();
        assert!((haiku[0] - 7.5).abs() < 1e-9, "{haiku:?}");
        // 300K at $4/M (2x $2) = $1.20 = 120 cents.
        let sol = price("gpt-6.1-sol", &fresh(300_000)).unwrap();
        assert!((sol[0] - 120.0).abs() < 1e-9, "{sol:?}");
        // Exactly 272K is still short context: $2/M.
        let short = price("gpt-6.1-sol", &fresh(272_000)).unwrap();
        assert!((short[0] - 54.4).abs() < 1e-9, "{short:?}");
    }

    // Models that were missing or wrong when every price was checked on
    // December 24, 2026, at the figures their provider prints.
    #[test]
    fn models_pay_the_published_rates() {
        let std = Tier::Standard;
        for (model, rates) in [
            ("claude-mythos-5-2", all(8.0, 0.20, 10.0, 16.0, 40.0)),
            ("claude-mythos-5-1", all(10.0, 0.25, 12.50, 20.0, 50.0)),
            ("claude-mythos-5", all(10.0, 1.0, 12.50, 20.0, 50.0)),
            (
                "claude-opus-4-1-20250805",
                all(15.0, 1.50, 18.75, 30.0, 75.0),
            ),
            ("claude-opus-4-20250514", all(15.0, 1.50, 18.75, 30.0, 75.0)),
            ("claude-sonnet-4-20250514", all(3.0, 0.30, 3.75, 6.0, 15.0)),
            ("claude-opus-5-6", all(4.0, 0.20, 5.0, 8.0, 20.0)),
            ("claude-sonnet-5-6", all(2.0, 0.10, 2.50, 4.0, 10.0)),
            ("gpt-6.3-astra", all(8.0, 0.40, 10.0, 20.0, 40.0)),
            ("gpt-6-luna", all(0.10, 0.01, 0.125, 0.25, 0.50)),
            ("gpt-5.6-sol", all(5.0, 0.50, 6.25, 12.50, 30.0)),
            ("gpt-6.2-cyber", all(40.0, 2.0, 50.0, 100.0, 200.0)),
        ] {
            assert_rates(model, std, NOW, false, rates);
        }
        for (model, input, read, output) in [
            ("gpt-5.5-pro", 30.0, None, 180.0),
            ("gpt-5.4-pro-2026-03-05", 30.0, None, 180.0),
            ("gpt-5.2-pro", 21.0, None, 168.0),
            ("gpt-5-pro", 15.0, None, 120.0),
            ("gpt-5.3-codex", 1.75, Some(0.175), 14.0),
            ("gpt-5.1-codex-mini", 0.25, Some(0.025), 2.0),
            ("codex-mini-latest", 1.50, Some(0.375), 6.0),
            ("o4-mini", 1.10, Some(0.275), 4.40),
        ] {
            let rates = [Some(input), read, None, None, Some(output)];
            assert_rates(model, std, NOW, false, rates);
        }
        // Prompts over 272K.
        let sol = all(10.0, 1.0, 12.50, 25.0, 45.0);
        assert_rates("gpt-5.6-sol", std, NOW, true, sol);
        let astra = all(16.0, 0.80, 20.0, 40.0, 60.0);
        assert_rates("gpt-6.3-astra", std, NOW, true, astra);
        assert_rates("gpt-5.6-cyber", std, NOW, true, NONE);
    }

    // History prices every session on disk, so a price change must not
    // rewrite what earlier usage cost. Each side of each published change.
    #[test]
    fn a_price_change_leaves_earlier_requests_alone() {
        let std = Tier::Standard;
        for (model, day, before, after) in [
            (
                "gpt-5.6-sol",
                pacific(2026, 8, 21, 7),
                all(5.0, 0.50, 6.25, 12.50, 30.0),
                all(4.0, 0.40, 5.0, 10.0, 20.0),
            ),
            (
                "gpt-5.6",
                pacific(2026, 12, 1, 8),
                all(4.0, 0.40, 5.0, 10.0, 20.0),
                all(5.0, 0.50, 6.25, 12.50, 30.0),
            ),
            (
                "gpt-5.6-terra",
                pacific(2026, 7, 30, 7),
                all(2.50, 0.25, 3.125, 6.25, 15.0),
                all(2.0, 0.20, 2.50, 5.0, 12.0),
            ),
            (
                "gpt-5.6-luna",
                pacific(2026, 7, 30, 7),
                all(1.0, 0.10, 1.25, 2.50, 6.0),
                all(0.20, 0.02, 0.25, 0.50, 1.20),
            ),
            (
                "claude-sonnet-5-5",
                pacific(2026, 10, 7, 7),
                all(2.0, 0.20, 2.50, 4.0, 10.0),
                all(2.0, 0.10, 2.50, 4.0, 10.0),
            ),
        ] {
            assert_rates(model, std, day - 1, false, before);
            assert_rates(model, std, day, false, after);
        }
        // Opus 4.6 charged more for a prompt over 200K until March 13, 2026.
        // Sonnet 4.6 did too, at a price Lens has no page for.
        let day = pacific(2026, 3, 13, 7);
        let opus = all(5.0, 0.50, 6.25, 10.0, 25.0);
        let long = all(10.0, 1.0, 12.50, 20.0, 37.50);
        assert_rates("claude-opus-4-6", std, day - 1, true, long);
        assert_rates("claude-opus-4-6", std, day - 1, false, opus);
        assert_rates("claude-opus-4-6", std, day, true, opus);
        assert_rates("claude-sonnet-4-6", std, day - 1, true, NONE);
        let sonnet = all(3.0, 0.30, 3.75, 6.0, 15.0);
        assert_rates("claude-sonnet-4-6", std, day - 1, false, sonnet);
        assert_rates("claude-sonnet-4-6", std, day, true, sonnet);
    }

    // Before GPT-5.6, OpenAI printed no cache-write price, and none at all
    // for a pro model's cached input. Guessing would make a total look exact.
    #[test]
    fn unpublished_parts_are_unpriced() {
        let write = Usage {
            fresh: 10,
            write_5m: 5,
            ..Usage::default()
        };
        assert!(price("gpt-5.5", &write).is_none());
        assert!(price("gpt-6.1-sol", &write).is_some());
        let read = Usage {
            fresh: 10,
            cache_read: 5,
            ..Usage::default()
        };
        assert!(price("gpt-5.5-pro", &read).is_none());
    }

    // Any name the table doesn't list may have its own price: a newer
    // version, a size, a speed or a codename nobody has thought of yet.
    // `gpt-5.3-codex-spark` was charged GPT-5.3's rate this way, and no
    // OpenAI page prints a price for it.
    #[test]
    fn unlisted_names_stay_unpriced() {
        for model in [
            "claude-opus-5-7",
            "claude-opus-5-7-20270115",
            "claude-opus-5-7[1m]",
            "claude-opus-4-9",
            "claude-opus-5-5-eco",
            "claude-opus-5-5-2026",
            "claude-opus-5-5@eu",
            "claude-mythos-preview",
            "gpt-5.7",
            "gpt-5.3",
            "gpt-5.3-codex-spark",
            "gpt-5-codex-mini",
            "gpt-5.2-nano",
            "gpt-5.5-cyber",
            "gpt-6.1-sol-2",
            "gpt-6.2-sol-healthcare",
            "gpt-6.3-astra-flex",
            "gpt-4o-2024-05-13",
            "codex-auto-review",
            "",
            "-20261120",
            "é-2026-11-20",
        ] {
            assert!(lookup(model, NOW).is_none(), "{model} took another's rate");
        }
    }

    // A date, the 1M-context marker and Google Cloud's version leave the
    // model, and its price, the same.
    #[test]
    fn dated_names_find_their_model() {
        for (model, name) in [
            ("claude-opus-5-5-20261120", "claude-opus-5-5"),
            ("claude-opus-5-5[1m]", "claude-opus-5-5"),
            ("claude-opus-5-5-20261120[1m]", "claude-opus-5-5"),
            ("claude-opus-4-5@20251101", "claude-opus-4-5"),
            ("claude-opus-4-6@default", "claude-opus-4-6"),
            ("claude-sonnet-5-6-20261215", "claude-sonnet-5-6"),
            ("claude-haiku-4-5-20251001", "claude-haiku-4-5"),
            ("gpt-5-2025-08-07", "gpt-5"),
            ("gpt-5.1-codex-max", "gpt-5.1-codex-max"),
            ("gpt-5.6", "gpt-5.6-sol"),
        ] {
            assert_eq!(lookup(model, NOW).map(|e| e.name), Some(name), "{model}");
        }
    }

    // OpenAI's fast, ultrafast and flex prices at the figures it prints. A
    // tier or a prompt length it prints "-" for has no price.
    #[test]
    fn tiers_pay_the_published_rates() {
        let fast = Tier::Fast;
        let astra = all(16.0, 0.80, 20.0, 40.0, 80.0);
        assert_rates("gpt-6.2-astra", fast, NOW, false, astra);
        assert_rates("gpt-6.3-astra", fast, NOW, false, astra);
        let long = all(32.0, 1.60, 40.0, 80.0, 120.0);
        assert_rates("gpt-6.2-astra", fast, NOW, true, long);
        let sol = all(4.0, 0.20, 5.0, 10.0, 20.0);
        assert_rates("gpt-6.2-sol", fast, NOW, false, sol);
        let older = |input, read, output| [Some(input), Some(read), None, None, Some(output)];
        assert_rates("gpt-5.5", fast, NOW, false, older(12.50, 1.25, 75.0));
        assert_rates("gpt-5.5", fast, NOW, true, NONE);
        assert_rates("gpt-5.4", fast, NOW, true, NONE);
        // GPT-5.6 had none either until August 5, 2026.
        let day = pacific(2026, 8, 5, 7);
        let terra = all(8.0, 0.80, 10.0, 20.0, 36.0);
        assert_rates("gpt-5.6-terra", fast, day - 1, true, NONE);
        assert_rates("gpt-5.6-terra", fast, day, true, terra);
        assert_rates("gpt-5.4-mini", fast, NOW, false, older(1.50, 0.15, 9.0));
        assert_rates("gpt-5.2", fast, NOW, false, older(3.50, 0.35, 28.0));
        assert_rates("gpt-5.4-nano", fast, NOW, false, NONE);
        let flex = Tier::Flex;
        assert_rates("gpt-5.4-mini", flex, NOW, false, older(0.375, 0.0375, 2.25));
        assert_rates("gpt-6.2-sol", flex, NOW, false, NONE);
        // GPT-6.2's promotion ends with February 28, 2027, Pacific time.
        let ultra = Tier::Ultrafast;
        let end = pacific(2027, 3, 1, 8);
        let promo = all(6.0, 0.30, 7.50, 15.0, 30.0);
        assert_rates("gpt-6.2-sol", ultra, end - 1, false, promo);
        let after = all(12.0, 0.60, 15.0, 30.0, 60.0);
        assert_rates("gpt-6.2-sol", ultra, end, false, after);
        assert_rates("gpt-6-sol", ultra, NOW, false, NONE);
    }

    // Every part of a Claude fast request must come out at the published
    // rate, or a fast session's cost is wrong by the cache share. Models
    // with no published fast rate stay unpriced rather than borrow one.
    #[test]
    fn claude_fast_mode_pays_the_published_rate() {
        let fast = Tier::Fast;
        let opus = all(8.0, 0.40, 10.0, 16.0, 40.0);
        let fable = all(16.0, 0.40, 20.0, 32.0, 80.0);
        for (model, rates) in [
            ("claude-opus-5-5", opus),
            ("claude-opus-5-6", opus),
            ("claude-fable-5-2", fable),
            ("claude-mythos-5-2", fable),
            ("claude-opus-5-20261001", all(10.0, 1.0, 12.50, 20.0, 50.0)),
            (
                "claude-opus-4-6-20260205",
                all(30.0, 3.0, 37.50, 60.0, 150.0),
            ),
        ] {
            assert_rates(model, fast, NOW, false, rates);
        }
        for model in [
            "claude-fable-5-1",
            "claude-sonnet-5-6",
            "claude-sonnet-5",
            "claude-haiku-5-5",
        ] {
            assert_rates(model, fast, NOW, false, NONE);
        }
    }

    // Microsoft Foundry sells fast mode as its own models, and its requests
    // leave `speed` out, so the name is all a log has to say it was fast.
    // Priced as the base model, such a request would show half its cost.
    #[test]
    fn foundry_fast_names_pay_the_fast_rate_once() {
        let fable = all(16.0, 0.40, 20.0, 32.0, 80.0);
        for (base, rates) in [
            ("claude-opus-5-5", all(8.0, 0.40, 10.0, 16.0, 40.0)),
            ("claude-fable-5-2", fable),
            ("claude-mythos-5-2", fable),
        ] {
            for end in ["-fast", "-fast-20261120", "-fast[1m]"] {
                // A log that also says `speed: "fast"` isn't doubled again.
                for tier in [Tier::Standard, Tier::Fast] {
                    assert_rates(&format!("{base}{end}"), tier, NOW, false, rates);
                }
            }
        }
        for model in [
            "claude-opus-5-6-fast",
            "claude-opus-5-fast[1m]",
            "claude-opus-5-5-20261120-fast",
            "gpt-5.4-fast",
        ] {
            for tier in [Tier::Standard, Tier::Fast] {
                assert_rates(model, tier, NOW, false, NONE);
            }
        }
    }
}
