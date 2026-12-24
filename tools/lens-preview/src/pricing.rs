//! Published API rates for the models local logs name. A model matches
//! its longest prefix, unless a version number follows it (a newer model);
//! anything else stays unpriced, never $0.
//!
//! Rates are USD per million tokens. Checked 2026-12-24 (OpenAI
//! 2026-11-27) against:
//! - Claude: https://platform.claude.com/docs/en/about-claude/pricing
//! - OpenAI: https://developers.openai.com/api/docs/pricing (Standard tier)

pub(crate) const CLAUDE_SOURCE: &str = "https://platform.claude.com/docs/en/about-claude/pricing";
pub(crate) const OPENAI_SOURCE: &str = "https://developers.openai.com/api/docs/pricing";
pub(crate) const CHECKED: &str = "2026-12-24";
/// OpenAI's rates were last checked on their own date.
pub(crate) const CHECKED_OPENAI: &str = "2026-11-27";
/// Older models the providers' pages no longer list come from the LiteLLM
/// price file that ccusage pins, as vendored in session-scanner.
pub(crate) const LITELLM_SOURCE: &str =
    "LiteLLM's price file as ccusage v20.0.49 pins it (rev 0b070d25)";
pub(crate) const CHECKED_LITELLM: &str = "2026-11-11";
// Faster and cheaper service tiers multiply a request's standard price.
// The multipliers come from session-scanner's vendored overrides (rev
// 417f342), so the two tools price a fast or flex request the same way.
// They agree with the providers' pages where those publish one: Claude
// Opus 4.6 fast mode is 6x, GPT-5.5 priority 2.5x, flex 0.5x.
//
// Claude Fable 5.2, Opus 5.5 and Opus 5 fast mode come from Claude's
// pricing page and fast-mode page (checked 2026-12-17), which session-
// scanner's overrides don't cover. Each publishes fast input and output at
// twice the standard rate (Fable 5.2 $16/$80, Opus 5.5 $8/$40, Opus 5
// $10/$50), says prompt caching multipliers apply on top of them, and
// says the price holds across the full context window. So 2x every part,
// cache reads and writes included, is exactly the published price.
// Opus 5.6 (checked 2026-12-24) is published the same way, $8/$40, for
// Claude Models on Google Cloud (Anthropic managed), the one platform
// where Anthropic sets its fast price. Google sets its own where it runs
// the model; Lens doesn't tell the two apart and uses this one for both.
// Sonnet 5.6 has no fast price.
//
// Microsoft Foundry has no `speed`: fast mode there is its own model,
// `claude-opus-5-5-fast` or `claude-fable-5-2-fast` (checked 2026-12-24).
// Anthropic bills Foundry at its own published rates, so these have
// entries in the table at the fast price, and a multiplier of 1.
// - https://platform.claude.com/docs/en/about-claude/pricing (Fast mode
//   pricing; Claude in Microsoft Foundry pricing)
// - https://platform.claude.com/docs/en/build-with-claude/fast-mode

/// The service tier a request ran at. Anything but Standard multiplies the
/// price, and a model with no known multiplier for its tier stays unpriced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tier {
    #[default]
    Standard,
    /// Claude's fast mode; Codex's priority tier.
    Fast,
    Flex,
    Ultrafast,
}

/// Fast multipliers. Claude models match by their longest prefix (dated
/// names; Opus 5.5 is not Opus 5), OpenAI models by their exact name: a
/// mini or pro variant has its own price.
const FAST_PREFIX: [(&str, f64); 9] = [
    // Already the fast price in the table: a fast marker adds nothing.
    ("claude-fable-5-2-fast", 1.0),
    ("claude-opus-5-5-fast", 1.0),
    ("claude-fable-5-2", 2.0),
    ("claude-opus-5-6", 2.0),
    ("claude-opus-5-5", 2.0),
    ("claude-opus-5", 2.0),
    ("claude-opus-4-6", 6.0),
    ("claude-opus-4-7", 6.0),
    ("claude-opus-4-8", 2.0),
];
const FAST_EXACT: [(&str, f64); 11] = [
    ("gpt-5.3-codex", 2.0),
    ("gpt-5.4", 2.0),
    ("gpt-5.5", 2.5),
    ("gpt-5.6-sol", 2.0),
    ("gpt-5.6-terra", 2.0),
    ("gpt-5.6-luna", 2.0),
    ("gpt-6-astra", 2.0),
    ("gpt-6-sol", 2.0),
    ("gpt-6-luna", 2.0),
    ("gpt-6.1-sol", 2.0),
    ("gpt-6.1-terra", 2.0),
];
const FLEX_EXACT: [&str; 21] = [
    "gpt-6-astra",
    "gpt-6.1-sol",
    "gpt-6.1-terra",
    "gpt-6-luna",
    "gpt-6-sol",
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
const ULTRAFAST_EXACT: [&str; 2] = ["gpt-6-astra", "gpt-6.1-sol"];

/// How much a tier multiplies the model's standard price, or None when no
/// multiplier is known for that model at that tier.
pub(crate) fn tier_multiplier(model: &str, tier: Tier) -> Option<f64> {
    match tier {
        Tier::Standard => Some(1.0),
        Tier::Fast => FAST_PREFIX
            .iter()
            .filter(|(p, _)| model.starts_with(p))
            .max_by_key(|(p, _)| p.len())
            .or_else(|| FAST_EXACT.iter().find(|(m, _)| *m == model))
            .map(|(_, x)| *x),
        Tier::Flex => FLEX_EXACT.contains(&model).then_some(0.5),
        Tier::Ultrafast => ULTRAFAST_EXACT.contains(&model).then_some(6.0),
    }
}

/// Fresh input, cache read, 5-minute cache write, 1-hour cache write and
/// output, per million tokens. Cache-write rates are None where the
/// provider publishes none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rates {
    pub(crate) input: f64,
    pub(crate) cache_read: f64,
    pub(crate) write_5m: Option<f64>,
    pub(crate) write_1h: Option<f64>,
    pub(crate) output: f64,
}

pub(crate) struct Entry {
    pub(crate) prefix: &'static str,
    pub(crate) rates: Rates,
    /// Prompts (all input tokens) above this size pay `long` instead, or
    /// are unpriced when `long` is None.
    pub(crate) prompt_limit: Option<(u64, Option<Rates>)>,
    pub(crate) checked: &'static str,
    pub(crate) source: &'static str,
}

const fn claude(prefix: &'static str, input: f64, read: f64, output: f64) -> Entry {
    Entry {
        prefix,
        rates: Rates {
            input,
            cache_read: read,
            write_5m: Some(input * 1.25),
            write_1h: Some(input * 2.0),
            output,
        },
        prompt_limit: None,
        checked: CHECKED,
        source: CLAUDE_SOURCE,
    }
}

/// OpenAI's Standard short-context rates cover prompts up to 272K input
/// tokens. Longer prompts pay the long-context rates OpenAI publishes per
/// model: for every model named here, 2x input and cache read, 1.5x output.
/// OpenAI's cache-write windows (30 minutes, 12 hours) don't match the
/// 5-minute / 1-hour split, so a Codex cache write stays unpriced.
const fn openai(prefix: &'static str, input: f64, read: f64, output: f64) -> Entry {
    Entry {
        prefix,
        rates: openai_rates(input, read, output),
        prompt_limit: Some((
            272_000,
            Some(openai_rates(input * 2.0, read * 2.0, output * 1.5)),
        )),
        checked: CHECKED_OPENAI,
        source: OPENAI_SOURCE,
    }
}

/// An older model from the LiteLLM file, at Claude's cache-write ratios.
const fn claude_older(prefix: &'static str, input: f64, read: f64, output: f64) -> Entry {
    Entry {
        checked: CHECKED_LITELLM,
        source: LITELLM_SOURCE,
        ..claude(prefix, input, read, output)
    }
}

/// An older OpenAI model from the LiteLLM file. `long` is true where the
/// file has 272K rates (2x input and cache read, 1.5x output); without
/// them a long prompt pays the same rates, as in ccusage.
const fn openai_older(
    prefix: &'static str,
    input: f64,
    read: f64,
    output: f64,
    long: bool,
) -> Entry {
    let rates = openai_rates(input, read, output);
    Entry {
        prefix,
        rates,
        prompt_limit: if long {
            Some((
                272_000,
                Some(openai_rates(input * 2.0, read * 2.0, output * 1.5)),
            ))
        } else {
            None
        },
        checked: CHECKED_LITELLM,
        source: LITELLM_SOURCE,
    }
}

const fn openai_rates(input: f64, cache_read: f64, output: f64) -> Rates {
    Rates {
        input,
        cache_read,
        write_5m: None,
        write_1h: None,
        output,
    }
}

pub(crate) const TABLE: [Entry; 40] = [
    claude("claude-fable-5-2-fast", 16.0, 0.40, 80.0),
    claude("claude-fable-5-2", 8.0, 0.20, 40.0),
    claude("claude-fable-5-1", 10.0, 0.25, 50.0),
    claude("claude-fable-5", 10.0, 1.0, 50.0),
    claude("claude-opus-5-6", 4.0, 0.20, 20.0),
    claude("claude-opus-5-5-fast", 8.0, 0.40, 40.0),
    claude("claude-opus-5-5", 4.0, 0.20, 20.0),
    claude("claude-opus-5", 5.0, 0.50, 25.0),
    claude("claude-opus-4-8", 5.0, 0.50, 25.0),
    claude("claude-opus-4-7", 5.0, 0.50, 25.0),
    claude("claude-opus-4-6", 5.0, 0.50, 25.0),
    claude("claude-sonnet-5-6", 2.0, 0.10, 10.0),
    claude("claude-sonnet-5-5", 2.0, 0.10, 10.0),
    claude("claude-sonnet-5", 2.0, 0.20, 10.0),
    claude("claude-sonnet-4-6", 3.0, 0.30, 15.0),
    Entry {
        prompt_limit: Some((
            100_000,
            Some(Rates {
                input: 0.50,
                cache_read: 0.05,
                write_5m: Some(0.625),
                write_1h: Some(1.0),
                output: 2.50,
            }),
        )),
        ..claude("claude-haiku-5-5", 0.10, 0.01, 0.50)
    },
    claude("claude-haiku-4-5", 1.0, 0.10, 5.0),
    openai("gpt-6-astra", 10.0, 1.0, 50.0),
    openai("gpt-6-luna", 0.10, 0.01, 0.50),
    openai("gpt-6.1-sol", 2.0, 0.10, 10.0),
    openai("gpt-6.2-astra", 8.0, 0.40, 40.0),
    openai("gpt-6.2-sol", 2.0, 0.10, 10.0),
    claude_older("claude-opus-4-5", 5.0, 0.50, 25.0),
    // Prompts over 200K tokens pay the long-context rates for the whole
    // request, as Claude's pricing page says, not only past the limit.
    Entry {
        prompt_limit: Some((200_000, Some(claude("", 6.0, 0.60, 22.50).rates))),
        ..claude_older("claude-sonnet-4-5", 3.0, 0.30, 15.0)
    },
    openai_older("gpt-5", 1.25, 0.125, 10.0, false),
    openai_older("gpt-5-mini", 0.25, 0.025, 2.0, false),
    openai_older("gpt-5-nano", 0.05, 0.005, 0.40, false),
    openai_older("gpt-5.1", 1.25, 0.125, 10.0, false),
    openai_older("gpt-5.1-codex-mini", 0.25, 0.025, 2.0, false),
    openai_older("gpt-5.2", 1.75, 0.175, 14.0, false),
    openai_older("gpt-5.3", 1.75, 0.175, 14.0, false),
    openai_older("gpt-5.4", 2.50, 0.25, 15.0, true),
    openai_older("gpt-5.4-mini", 0.75, 0.075, 4.50, false),
    openai_older("gpt-5.4-nano", 0.20, 0.02, 1.25, false),
    openai_older("gpt-5.5", 5.0, 0.50, 30.0, true),
    openai_older("gpt-5.6", 4.0, 0.40, 20.0, true),
    openai_older("gpt-5.6-terra", 2.0, 0.20, 12.0, true),
    openai_older("gpt-5.6-luna", 0.20, 0.02, 1.20, true),
    openai_older("gpt-6-sol", 2.0, 0.20, 10.0, true),
    openai_older("gpt-6.1-terra", 1.0, 0.05, 5.0, true),
];

/// Variants a shorter prefix above would misprice: they have their own,
/// higher rates (pro, cyber) and are left unpriced.
const UNPRICED: [&str; 6] = [
    "gpt-5-pro",
    "gpt-5.2-pro",
    "gpt-5.4-pro",
    "gpt-5.5-pro",
    "gpt-5.5-cyber",
    "gpt-5.6-cyber",
];

pub(crate) fn lookup(model: &str) -> Option<&'static Entry> {
    lookup_in(&TABLE, model)
}

fn lookup_in<'a>(table: &'a [Entry], model: &str) -> Option<&'a Entry> {
    let entry = table
        .iter()
        .filter(|e| model.starts_with(e.prefix))
        .max_by_key(|e| e.prefix.len())?;
    let guarded = UNPRICED
        .iter()
        .any(|p| model.starts_with(p) && p.len() > entry.prefix.len());
    // A size, tier or speed word past the matched prefix names a variant
    // with its own rates (`gpt-5-codex-mini` is not `gpt-5`): leave it
    // unpriced. `[` ends a word too, as in `-fast[1m]`.
    let rest = &model[entry.prefix.len()..];
    let variant = rest
        .split(['-', '.', '_', '['])
        .any(|w| VARIANT_WORDS.contains(&w));
    (!guarded && !variant && !newer_version(rest)).then_some(entry)
}

/// Whether what follows a matched prefix starts with a version number
/// (`-7` in `claude-opus-5-7`, `.7` in `gpt-5.7`): a newer model with its
/// own price, left unpriced until the table lists it. A date (`-20251101`,
/// `-2025-08-07`) has four digits or more and is the same model. `[` ends
/// the number too: `claude-opus-5-7[1m]` is as new as `claude-opus-5-7`.
fn newer_version(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix(['-', '.', '_']) else {
        return false;
    };
    let first = rest.split(['-', '.', '_', '[']).next().unwrap_or("");
    !first.is_empty() && first.len() < 4 && first.bytes().all(|b| b.is_ascii_digit())
}

const VARIANT_WORDS: [&str; 6] = ["mini", "nano", "pro", "cyber", "lite", "fast"];

/// One request's token parts. `write_5m + write_1h` is the cache write.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    pub(crate) fresh: u64,
    pub(crate) cache_read: u64,
    pub(crate) write_5m: u64,
    pub(crate) write_1h: u64,
    pub(crate) output: u64,
}

/// Cents per part (fresh input, cache read, cache write, output), or None
/// when the model has no rate, the prompt is outside the rates' range, or
/// a cache write has no published rate.
#[cfg(test)]
pub(crate) fn price(model: &str, u: &Usage) -> Option<[f64; 4]> {
    price_at(model, u, Tier::Standard)
}

/// `price` at a service tier: every part times the tier's multiplier.
pub(crate) fn price_at(model: &str, u: &Usage, tier: Tier) -> Option<[f64; 4]> {
    let x = tier_multiplier(model, tier)?;
    price_with(lookup(model)?, u).map(|c| c.map(|v| v * x))
}

fn price_with(entry: &Entry, u: &Usage) -> Option<[f64; 4]> {
    let prompt = u.fresh + u.cache_read + u.write_5m + u.write_1h;
    let rates = match entry.prompt_limit {
        Some((limit, long)) if prompt > limit => long?,
        _ => entry.rates,
    };
    let cents = |tokens: u64, rate: f64| tokens as f64 * rate / 1e6 * 100.0;
    let write = |tokens: u64, rate: Option<f64>| match tokens {
        0 => Some(0.0),
        _ => rate.map(|r| cents(tokens, r)),
    };
    Some([
        cents(u.fresh, rates.input),
        cents(u.cache_read, rates.cache_read),
        write(u.write_5m, rates.write_5m)? + write(u.write_1h, rates.write_1h)?,
        cents(u.output, rates.output),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    // A model must price at its own family's rate, never a shorter, older
    // prefix's: Opus 5.5 costs less than Opus 5.
    #[test]
    fn longest_prefix_wins() {
        let table = [
            claude("claude-opus-5", 5.0, 0.5, 25.0),
            claude("claude-opus-5-5", 4.0, 0.2, 20.0),
        ];
        assert_eq!(
            lookup_in(&table, "claude-opus-5-5-20261120")
                .unwrap()
                .prefix,
            "claude-opus-5-5"
        );
        assert_eq!(lookup("claude-opus-5-5").unwrap().prefix, "claude-opus-5-5");
        assert!(lookup("claude-unknown-9").is_none());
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
        let long = Usage {
            fresh: 150_000,
            output: 10,
            ..Usage::default()
        };
        let haiku = price("claude-haiku-5-5", &long).unwrap();
        assert!((haiku[0] - 7.5).abs() < 1e-9, "{haiku:?}");
        assert!(price("gpt-6.1-sol", &long).is_some());
        let longer = Usage {
            fresh: 300_000,
            ..Usage::default()
        };
        // 300K at $4/M (2x $2) = $1.20 = 120 cents.
        let sol = price("gpt-6.1-sol", &longer).unwrap();
        assert!((sol[0] - 120.0).abs() < 1e-9, "{sol:?}");
        let at_limit = Usage {
            fresh: 272_000,
            ..Usage::default()
        };
        // Exactly 272K is still short context: $2/M.
        let short = price("gpt-6.1-sol", &at_limit).unwrap();
        assert!((short[0] - 54.4).abs() < 1e-9, "{short:?}");
    }

    // OpenAI publishes no cache-write rate, so a Codex cache write can't
    // be priced. Guessing a rate would make the total look exact.
    #[test]
    fn unpublished_cache_write_is_unpriced() {
        let u = Usage {
            fresh: 10,
            write_5m: 5,
            ..Usage::default()
        };
        assert!(price("gpt-6.1-sol", &u).is_none());
        assert!(price("codex-auto-review", &Usage::default()).is_none());
    }

    // Models the providers no longer list still turn up in older logs.
    // Their rates come from the LiteLLM file ccusage pins, so Lens and
    // session-scanner price the same logs the same way.
    #[test]
    fn older_models_price_from_the_litellm_file() {
        let u = Usage {
            fresh: 1_000_000,
            cache_read: 1_000_000,
            write_5m: 1_000_000,
            output: 1_000_000,
            ..Usage::default()
        };
        // Opus 4.5: $5 in, $0.50 read, $6.25 5-minute write, $25 out.
        let opus = price("claude-opus-4-5-20251101", &u).unwrap();
        let expected = [500.0, 50.0, 625.0, 2500.0];
        assert!(
            opus.iter().zip(expected).all(|(x, y)| (x - y).abs() < 1e-9),
            "{opus:?}"
        );
        assert_eq!(
            lookup("claude-opus-4-5-20251101").unwrap().source,
            LITELLM_SOURCE
        );
        let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        let short = Usage {
            fresh: 100_000,
            cache_read: 100_000,
            output: 100_000,
            ..Usage::default()
        };
        let gpt54 = price("gpt-5.4", &short).unwrap();
        assert!(near(gpt54, [25.0, 2.5, 0.0, 150.0]), "{gpt54:?}");
        let max = price("gpt-5.1-codex-max", &short).unwrap();
        assert!(near(max, [12.5, 1.25, 0.0, 100.0]), "{max:?}");
        // A 2M-token prompt is long: gpt-5.5 pays 2x input and cache read,
        // 1.5x output; gpt-5 has no long rate in the file and pays its own.
        let long = Usage {
            fresh: 1_000_000,
            cache_read: 1_000_000,
            output: 1_000_000,
            ..Usage::default()
        };
        let gpt55 = price("gpt-5.5", &long).unwrap();
        assert!(near(gpt55, [1000.0, 100.0, 0.0, 4500.0]), "{gpt55:?}");
        let gpt5 = price("gpt-5", &long).unwrap();
        assert!(near(gpt5, [125.0, 12.5, 0.0, 1000.0]), "{gpt5:?}");
    }

    // A newer version past a listed prefix is another model with its own
    // price: Opus 5.7 must not take Opus 5's rate, nor GPT-5.7 GPT-5's.
    // A date after the prefix is the same model.
    #[test]
    fn newer_versions_stay_unpriced() {
        for model in [
            "claude-opus-5-7",
            "claude-opus-5-7-20270115",
            "claude-opus-5-7[1m]",
            "claude-sonnet-5-7",
            "claude-fable-5-3",
            "claude-haiku-4-6",
            "claude-opus-4-9",
            "gpt-5.7",
            "gpt-6.1-sol-2",
        ] {
            assert!(lookup(model).is_none(), "{model} took an older rate");
        }
        for (model, prefix) in [
            ("claude-opus-5-5", "claude-opus-5-5"),
            ("claude-opus-5-5-20261120", "claude-opus-5-5"),
            ("claude-opus-5-5[1m]", "claude-opus-5-5"),
            ("claude-opus-5-6", "claude-opus-5-6"),
            ("claude-opus-5-6-20261215", "claude-opus-5-6"),
            ("claude-sonnet-5-6", "claude-sonnet-5-6"),
            ("claude-sonnet-5-6-20261215", "claude-sonnet-5-6"),
            ("claude-opus-4-5-20251101", "claude-opus-4-5"),
            ("claude-sonnet-4-5-20250929", "claude-sonnet-4-5"),
            ("claude-haiku-4-5-20251001", "claude-haiku-4-5"),
            ("gpt-5-2025-08-07", "gpt-5"),
            ("gpt-5.1-codex", "gpt-5.1"),
            ("gpt-5.1-codex-max", "gpt-5.1"),
        ] {
            assert_eq!(lookup(model).map(|e| e.prefix), Some(prefix), "{model}");
        }
    }

    // On real logs the 5.6 models read "unpriced", so the total was too low.
    // Each part must come out at the figure Claude's pricing page prints.
    #[test]
    fn claude_5_6_models_pay_the_published_rates() {
        let u = Usage {
            fresh: 1_000_000,
            cache_read: 1_000_000,
            output: 1_000_000,
            ..Usage::default()
        };
        let write_5m = Usage {
            write_5m: 1_000_000,
            ..Usage::default()
        };
        let write_1h = Usage {
            write_1h: 1_000_000,
            ..Usage::default()
        };
        // Cents per million: input, cache read, output, 5m and 1h write.
        for (model, [input, read, output, w5m, w1h]) in [
            ("claude-opus-5-6", [400.0, 20.0, 2000.0, 500.0, 800.0]),
            ("claude-sonnet-5-6", [200.0, 10.0, 1000.0, 250.0, 400.0]),
        ] {
            let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
            let c = price(model, &u).unwrap();
            assert!(
                near(c[0], input) && near(c[1], read) && near(c[3], output),
                "{model} {c:?}"
            );
            assert!(near(price(model, &write_5m).unwrap()[2], w5m), "{model}");
            assert!(near(price(model, &write_1h).unwrap()[2], w1h), "{model}");
            assert_eq!(lookup(model).unwrap().source, CLAUDE_SOURCE);
        }
    }

    // Tier multipliers match model names the way session-scanner does:
    #[test]
    fn unlisted_variants_stay_unpriced() {
        assert!(lookup("gpt-5-codex-mini").is_none());
        assert!(lookup("gpt-5.2-nano").is_none());
        assert!(lookup("gpt-5.1-codex-max").is_some());
        assert!(lookup("gpt-5-mini").is_some());
        assert!(lookup("gpt-5.1-codex-mini").is_some());
        assert!(lookup("claude-opus-4-5-20251101").is_some());
    }

    // Claude by prefix, OpenAI by exact name, so a mini variant never
    // takes its base model's fast multiple.
    #[test]
    fn tiers_multiply_only_where_known() {
        assert_eq!(
            tier_multiplier("claude-opus-4-6-20260205", Tier::Fast),
            Some(6.0)
        );
        assert_eq!(tier_multiplier("gpt-5.4", Tier::Fast), Some(2.0));
        assert_eq!(tier_multiplier("gpt-5.4-mini", Tier::Fast), None);
        assert_eq!(tier_multiplier("gpt-5.4-mini", Tier::Flex), Some(0.5));
        assert_eq!(tier_multiplier("claude-sonnet-5-5", Tier::Fast), None);
        assert_eq!(tier_multiplier("anything", Tier::Standard), Some(1.0));
        let u = Usage {
            fresh: 100_000,
            ..Usage::default()
        };
        // 100K at $5/M is 50 cents; priority is 2.5x.
        let fast = price_at("gpt-5.5", &u, Tier::Fast).unwrap();
        assert!((fast[0] - 125.0).abs() < 1e-9, "{fast:?}");
    }

    // Claude publishes fast-mode rates for Fable 5.2, Opus 5.6, 5.5 and 5,
    // with prompt caching multipliers on top. Every part of a fast request
    // must come out at that published rate, or a fast session's cost is
    // wrong by the cache share. Models with no published fast rate stay
    // unpriced rather than borrow one.
    #[test]
    fn claude_fast_mode_pays_the_published_rate() {
        let u = Usage {
            fresh: 1_000_000,
            cache_read: 1_000_000,
            write_5m: 1_000_000,
            write_1h: 1_000_000,
            output: 1_000_000,
        };
        let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        // Cents per million: input, cache read, 5m + 1h write, output.
        // Opus 5.5 fast: $8 in, $40 out; read 0.4, writes 10 + 16.
        let opus55 = price_at("claude-opus-5-5", &u, Tier::Fast).unwrap();
        assert!(near(opus55, [800.0, 40.0, 2600.0, 4000.0]), "{opus55:?}");
        // Opus 5.6 fast is published at the same $8 in, $40 out.
        let opus56 = price_at("claude-opus-5-6", &u, Tier::Fast).unwrap();
        assert!(near(opus56, [800.0, 40.0, 2600.0, 4000.0]), "{opus56:?}");
        // Fable 5.2 fast: $16 in, $80 out; read 0.40 (2 x $0.20), writes 20 + 32.
        let fable = price_at("claude-fable-5-2", &u, Tier::Fast).unwrap();
        assert!(near(fable, [1600.0, 40.0, 5200.0, 8000.0]), "{fable:?}");
        // Opus 5 fast: $10 in, $50 out; read 1.0, writes 12.50 + 20.
        let opus5 = price_at("claude-opus-5-20261001", &u, Tier::Fast).unwrap();
        assert!(near(opus5, [1000.0, 100.0, 3250.0, 5000.0]), "{opus5:?}");
        for model in [
            "claude-fable-5-1",
            "claude-fable-5",
            "claude-sonnet-5-6",
            "claude-sonnet-5-5",
            "claude-sonnet-5",
            "claude-haiku-5-5",
            "claude-mythos-5-2",
        ] {
            assert!(price_at(model, &u, Tier::Fast).is_none(), "{model}");
        }
    }

    // Microsoft Foundry sells fast mode as its own models, and its requests
    // leave `speed` out, so the name is all a log has to say it was fast.
    // Priced as the base model, such a request would show half its cost.
    #[test]
    fn foundry_fast_names_pay_the_fast_rate_once() {
        let u = Usage {
            fresh: 1_000_000,
            cache_read: 1_000_000,
            write_5m: 1_000_000,
            write_1h: 1_000_000,
            output: 1_000_000,
        };
        // Cents per million: input, cache read, 5m + 1h write, output.
        for (base, cents) in [
            ("claude-opus-5-5", [800.0, 40.0, 2600.0, 4000.0]),
            ("claude-fable-5-2", [1600.0, 40.0, 5200.0, 8000.0]),
        ] {
            for end in ["-fast", "-fast-20261120", "-fast[1m]"] {
                let model = format!("{base}{end}");
                // A log that also says `speed: "fast"` isn't doubled again.
                for tier in [Tier::Standard, Tier::Fast] {
                    let got = price_at(&model, &u, tier)
                        .unwrap_or_else(|| panic!("{model} {tier:?} is unpriced"));
                    assert!(
                        got.iter().zip(cents).all(|(x, y)| (x - y).abs() < 1e-9),
                        "{model} {tier:?} {got:?}"
                    );
                }
            }
        }
    }

    // A fast name nobody publishes a price for must read as unpriced. The
    // base model's standard rate would make the total look exact and low.
    #[test]
    fn unlisted_fast_names_stay_unpriced() {
        for model in [
            "claude-opus-5-6-fast",
            "claude-opus-5-fast",
            "claude-opus-5-fast[1m]",
            "claude-opus-4-8-fast",
            "claude-opus-5-5-20261120-fast",
            "claude-sonnet-5-6-fast",
            "claude-mythos-5-2-fast",
            "gpt-5.4-fast",
        ] {
            for tier in [Tier::Standard, Tier::Fast] {
                let got = price_at(model, &Usage::default(), tier);
                assert!(got.is_none(), "{model} {tier:?} {got:?}");
            }
        }
    }

    // A pro or cyber variant costs several times its base model. Matching
    // the base's prefix would understate it, so it stays unpriced.
    #[test]
    fn dearer_variants_never_take_the_base_rate() {
        for model in ["gpt-5-pro", "gpt-5.4-pro-2026-03-05", "gpt-5.5-cyber"] {
            assert!(lookup(model).is_none(), "{model}");
        }
        assert_eq!(lookup("gpt-5.4-mini").unwrap().prefix, "gpt-5.4-mini");
        assert_eq!(lookup("gpt-5-codex").unwrap().prefix, "gpt-5");
    }
}
