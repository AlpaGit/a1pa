//! What a request costs, in micro-USD: its usage as the provider tells it,
//! at its model's list rates (USD per million tokens) on the
//! day it ran (`DATED`), times its speed's factor. A prompt over its model's threshold in `LONG`
//! costs that row's rates for all its tokens. Account connectors (a plan, not a bill) and unknown
//! models have no price.

use alpaa_core::Usage;

/// USD per million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    pub input: f64,
    pub write: f64,
    pub read: f64,
    pub output: f64,
    /// A cache write kept long (`Usage::cache_write_long`): Anthropic's hour at twice the input
    /// (platform.claude.com, prompt caching), OpenAI's twelve hours at 2.5 times
    /// (developers.openai.com, prompt caching), both read 2026-11-12.
    pub long_write: f64,
}

const fn r(input: f64, write: f64, read: f64, output: f64, long_write: f64) -> Rate {
    Rate {
        input,
        write,
        read,
        output,
        long_write,
    }
}

/// A day of the calendar, in UTC: the day a price applies from (a provider's pricing page names
/// the day, not its time zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(i32);

impl Day {
    /// A day from its count of days since 1970-01-01 (the same origin as `tally::DayNo`).
    pub const fn from_days(days: i32) -> Day {
        Day(days)
    }

    /// The day of a date of the proleptic Gregorian calendar, as days since 1970-01-01.
    pub const fn ymd(year: i32, month: u32, day: u32) -> Day {
        // Days from civil (Howard Hinnant's algorithm): years start in March, so a leap day
        // ends its year.
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (month as i32 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day as i32 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Day(era * 146_097 + doe - 719_468)
    }

    /// Today, in UTC.
    pub fn today() -> Day {
        use chrono::Datelike;
        // 719 163: the days from 0001-01-01 (day 1 of the common era) to 1970-01-01.
        Day(chrono::Utc::now().date_naive().num_days_from_ce() - 719_163)
    }
}

/// Nano-USD per token for each token kind, speed already applied: used to value aggregated
/// tally rows and cache savings in exact integer math without re-running per-request `LONG`
/// prompt thresholds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitRate {
    pub input: u64,
    pub write: u64,
    pub read: u64,
    pub output: u64,
}

impl UnitRate {
    /// From USD per million tokens (negative or non-finite values clamped to 0), without a speed
    /// factor.
    pub fn from_usd(input: f64, write: f64, read: f64, output: f64) -> UnitRate {
        let nano = |usd: f64| {
            if usd.is_finite() && usd > 0.0 {
                (usd * 1000.0).round() as u64
            } else {
                0
            }
        };
        UnitRate {
            input: nano(input),
            write: nano(write),
            read: nano(read),
            output: nano(output),
        }
    }

    /// Applies a speed multiplier (`times`) to every token kind.
    pub fn with_times(self, times: u32) -> UnitRate {
        let times = u64::from(times);
        if times == 1 {
            return self;
        }
        UnitRate {
            input: self.input.saturating_mul(times),
            write: self.write.saturating_mul(times),
            read: self.read.saturating_mul(times),
            output: self.output.saturating_mul(times),
        }
    }

    /// Applies the default speed multiplier (`fast`: 2x, `ultrafast`: 6x, normal: 1x) to every
    /// token kind.
    pub fn with_speed(self, speed: Option<&str>) -> UnitRate {
        self.with_times(speed_times(speed))
    }

    /// From a built-in list rate and the speed it ran at (None: normal).
    pub fn from_rate(rate: Rate, speed: Option<&str>) -> UnitRate {
        Self::from_usd(rate.input, rate.write, rate.read, rate.output).with_speed(speed)
    }

    /// From a built-in list rate for `model` at `speed` on day `on`, applying any model- and
    /// date-specific speed multiplier (`speed_times_for`).
    pub fn from_model_rate(model: &str, rate: Rate, speed: Option<&str>, on: Day) -> UnitRate {
        Self::from_usd(rate.input, rate.write, rate.read, rate.output)
            .with_times(speed_times_for(model, speed, on))
    }

    /// What these tokens cost at this unit rate, in micro-USD, rounded up.
    pub fn cost(self, input: u64, cache_read: u64, cache_write: u64, output: u64) -> u64 {
        let total = u128::from(input) * u128::from(self.input)
            + u128::from(cache_write) * u128::from(self.write)
            + u128::from(cache_read) * u128::from(self.read)
            + u128::from(output) * u128::from(self.output);
        u64::try_from(total.div_ceil(1000)).unwrap_or(u64::MAX)
    }

    /// What the cache saved, in micro-USD: reads at the price of fresh input less their read
    /// price, less what writes cost over fresh input; never below nothing.
    pub fn saved_by_cache(self, read: u64, written: u64) -> u64 {
        if read == 0 {
            return 0;
        }
        let fresh = i128::from(self.input);
        let from_cache = i128::from(self.read);
        let to_cache = i128::from(self.write);
        let nano =
            i128::from(read) * (fresh - from_cache) - i128::from(written) * (to_cache - fresh);
        u64::try_from(nano.max(0) / 1_000).unwrap_or(u64::MAX)
    }
}

/// A cache read billed on an implicit cache, with no write billed: what Google prices (its
/// context caching row; nothing to mark, nothing written at a premium).
const fn implicit(input: f64, read: f64, output: f64) -> Rate {
    r(input, input, read, output, input)
}

const RATES: [(&str, Rate); 35] = [
    // Anthropic (platform.claude.com/docs/en/about-claude/pricing, read 2026-11-23):
    // 5m cache write at 1.25x input, 1h cache write at 2x input; cache reads at 0.025x on
    // Fable 5.2 and 5.1, 0.05x on Opus 5.5 and Sonnet 5.5, 0.1x on all other models.
    // Sonnet 5's $2/$10 rate is permanent (scheduled 2026-09-01 increase cancelled).
    ("claude-fable-5-2", r(8.0, 10.0, 0.2, 40.0, 16.0)),
    ("claude-fable-5-1", r(10.0, 12.5, 0.25, 50.0, 20.0)),
    ("claude-fable-5", r(10.0, 12.5, 1.0, 50.0, 20.0)),
    ("claude-opus-5-5", r(4.0, 5.0, 0.2, 20.0, 8.0)),
    ("claude-opus-5", r(5.0, 6.25, 0.5, 25.0, 10.0)),
    ("claude-opus-4-8", r(5.0, 6.25, 0.5, 25.0, 10.0)),
    ("claude-opus-4-7", r(5.0, 6.25, 0.5, 25.0, 10.0)),
    ("claude-opus-4-6", r(5.0, 6.25, 0.5, 25.0, 10.0)),
    ("claude-sonnet-5-5", r(2.0, 2.5, 0.1, 10.0, 4.0)),
    ("claude-sonnet-5", r(2.0, 2.5, 0.2, 10.0, 4.0)),
    ("claude-sonnet-4-6", r(3.0, 3.75, 0.3, 15.0, 6.0)),
    ("claude-haiku-5-5", r(0.1, 0.125, 0.01, 0.5, 0.2)),
    ("claude-haiku-4-5", r(1.0, 1.25, 0.1, 5.0, 2.0)),
    // OpenAI (developers.openai.com/api/docs/pricing, Standard, short context <= 272k input
    // tokens, read 2026-11-23): 30m cache write at 1.25x input, 12h cache write at 2.5x input.
    // GPT-5.6 Sol's pricing page notes promotional pricing through 2026-11-30 with no post-promo
    // rate published. `gpt-daybreak-blue-latest` is deprecated with no published API price.
    // GPT-6.3 Astra, both context lengths and Fast verified 2026-12-13
    // at https://developers.openai.com/api/docs/models/gpt-6.3-astra.
    ("gpt-6.3-astra", r(8.0, 10.0, 0.4, 40.0, 20.0)),
    ("gpt-6.2-astra", r(8.0, 10.0, 0.4, 40.0, 20.0)),
    ("gpt-6.2-sol", r(2.0, 2.5, 0.1, 10.0, 5.0)),
    ("gpt-6-astra", r(10.0, 12.5, 1.0, 50.0, 25.0)),
    ("gpt-6.1-sol", r(2.0, 2.5, 0.1, 10.0, 5.0)),
    ("gpt-6.1-terra", r(1.0, 1.25, 0.05, 5.0, 2.5)),
    ("gpt-6-luna", r(0.1, 0.125, 0.01, 0.5, 0.25)),
    ("gpt-6-sol", r(2.0, 2.5, 0.2, 10.0, 5.0)),
    ("gpt-5.6-sol", r(4.0, 5.0, 0.4, 20.0, 10.0)),
    ("gpt-5.6-terra", r(2.0, 2.5, 0.2, 12.0, 5.0)),
    ("gpt-5.6-luna", r(0.2, 0.25, 0.02, 1.2, 0.5)),
    // Google's (aistudio.google.com/docs/pricing, Standard, paid tier, read 2026-11-21): text,
    // image and video input (audio, dearer on some, is never sent); Carbon, Argon and the 3.8
    // and 3.6 Flash change on a day (`DATED`).
    ("gemini-4-hydrogen", implicit(1.5, 0.075, 7.5)),
    ("gemini-4-carbon", implicit(2.0, 0.1, 10.0)),
    ("gemini-4-neon", implicit(3.0, 0.15, 15.0)),
    ("gemini-4-argon", implicit(2.0, 0.1, 10.0)),
    ("gemini-3.8-flash", implicit(0.75, 0.075, 3.75)),
    ("gemini-3.6-flash", implicit(0.75, 0.075, 3.75)),
    ("gemini-3.5-flash-lite", implicit(0.3, 0.03, 2.5)),
    ("gemini-3.1-flash-lite", implicit(0.25, 0.025, 1.5)),
    ("gemini-3.1-pro-preview", implicit(2.0, 0.2, 12.0)),
    ("gemini-3-flash-preview", implicit(0.5, 0.05, 3.0)),
    ("gemini-2.5-flash-lite", implicit(0.1, 0.01, 0.4)),
];

/// A model's rates from a day on, as its provider's pricing page dates them: Carbon and Argon
/// from 2026-12-01, the 3.8 and 3.6 Flash from 2027-01-01 (Google's pricing page, read
/// 2026-11-21: "$2.00 through November 30, 2026", "$4.00 starting December 1, 2026").
const DATED: [(&str, Day, Rate); 4] = [
    (
        "gemini-4-carbon",
        Day::ymd(2026, 12, 1),
        implicit(4.0, 0.2, 20.0),
    ),
    (
        "gemini-4-argon",
        Day::ymd(2026, 12, 1),
        implicit(4.0, 0.2, 20.0),
    ),
    (
        "gemini-3.8-flash",
        Day::ymd(2027, 1, 1),
        implicit(1.5, 0.15, 7.5),
    ),
    (
        "gemini-3.6-flash",
        Day::ymd(2027, 1, 1),
        implicit(1.5, 0.15, 7.5),
    ),
];

/// A model's rates for a prompt over its threshold, in tokens: Haiku 5.5's past 100 000
/// (Anthropic, read 2026-11-23; Claude 4.6+ other than Haiku 5.5 have flat 1M pricing), past
/// 272 000 on OpenAI's pricing page (Standard, long context, read 2026-11-23), and past
/// 200 000 for Gemini 3.1 Pro Preview (Google's pricing page, read 2026-11-21).
const LONG: [(&str, u64, Rate); 13] = [
    ("claude-haiku-5-5", 100_000, r(0.5, 0.625, 0.05, 2.5, 1.0)),
    ("gpt-6.3-astra", 272_000, r(16.0, 20.0, 0.8, 60.0, 40.0)),
    ("gpt-6.2-astra", 272_000, r(16.0, 20.0, 0.8, 60.0, 40.0)),
    ("gpt-6.2-sol", 272_000, r(4.0, 5.0, 0.2, 15.0, 10.0)),
    ("gpt-6-astra", 272_000, r(20.0, 25.0, 2.0, 75.0, 50.0)),
    ("gpt-6.1-sol", 272_000, r(4.0, 5.0, 0.2, 15.0, 10.0)),
    ("gpt-6.1-terra", 272_000, r(2.0, 2.5, 0.1, 7.5, 5.0)),
    ("gpt-6-luna", 272_000, r(0.2, 0.25, 0.02, 0.75, 0.5)),
    ("gpt-6-sol", 272_000, r(4.0, 5.0, 0.4, 15.0, 10.0)),
    ("gpt-5.6-sol", 272_000, r(8.0, 10.0, 0.8, 30.0, 20.0)),
    ("gpt-5.6-terra", 272_000, r(4.0, 5.0, 0.4, 18.0, 10.0)),
    ("gpt-5.6-luna", 272_000, r(0.4, 0.5, 0.04, 1.8, 1.0)),
    ("gemini-3.1-pro-preview", 200_000, implicit(4.0, 0.4, 18.0)),
];

/// OpenAI's GPT-6.2 Ultrafast promotion ends after 2027-02-28: 3x Standard through 2027-02-28,
/// 6x Standard starting 2027-03-01 (developers.openai.com/api/docs/pricing, read 2026-11-23).
const GPT_6_2_ULTRAFAST_LIST_FROM: Day = Day::ymd(2027, 3, 1);

/// A model's id without the path a model list may give it (`models/gemini-4-hydrogen`): the
/// same model, at the same price.
fn bare(model: &str) -> &str {
    model.strip_prefix("models/").unwrap_or(model)
}

/// Strips a trailing Claude Code context-window suffix (`opus[1m]` to `opus`).
fn strip_bracket(model: &str) -> &str {
    model
        .strip_suffix(']')
        .and_then(|rest| rest.rsplit_once('['))
        .filter(|(base, variant)| !base.is_empty() && !variant.is_empty())
        .map_or(model, |(base, _)| base)
}

/// Strips a trailing release date snapshot (`-YYYYMMDD` or `-YYYY-MM-DD`), returning the prefix.
fn strip_snapshot_date(model: &str) -> Option<&str> {
    let b = model.as_bytes();
    // Anthropic snapshot: `-20261001` (9 bytes).
    if b.len() > 9
        && b[b.len() - 9] == b'-'
        && &b[b.len() - 8..b.len() - 6] == b"20"
        && b[b.len() - 8..].iter().all(u8::is_ascii_digit)
    {
        return Some(&model[..model.len() - 9]);
    }
    // OpenAI / Codex snapshot: `-2026-11-01` (11 bytes).
    if b.len() > 11
        && b[b.len() - 11] == b'-'
        && &b[b.len() - 10..b.len() - 8] == b"20"
        && b[b.len() - 10..b.len() - 6].iter().all(u8::is_ascii_digit)
        && b[b.len() - 6] == b'-'
        && b[b.len() - 5..b.len() - 3].iter().all(u8::is_ascii_digit)
        && b[b.len() - 3] == b'-'
        && b[b.len() - 2..].iter().all(u8::is_ascii_digit)
    {
        return Some(&model[..model.len() - 11]);
    }
    None
}

/// Whether `model` (bare or dated snapshot) is covered by GPT-6.2's 3x Ultrafast promotion.
fn is_gpt_6_2_ultrafast_promo(model: &str) -> bool {
    let base = bare(model);
    let canon = strip_snapshot_date(base).unwrap_or(base);
    matches!(canon, "gpt-6.2-astra" | "gpt-6.2-sol")
}

/// Effort suffixes that an antigravity (`agy`) Gemini slug may carry (`gemini-4-neon-xhigh`).
const GEMINI_EFFORTS: [&str; 7] = [
    "-none", "-minimal", "-low", "-medium", "-high", "-xhigh", "-max",
];

fn lookup_rate_id(id: &str) -> Option<&'static str> {
    RATES.iter().find(|(m, _)| *m == id).map(|(m, _)| *m)
}

/// Maps a model id as recorded by an account or API connector to its canonical entry in the
/// built-in price table, if one exists: strips `models/` and `[...]` context suffixes (`[1m]`),
/// maps Claude Code aliases (`fable`, `opus`, `sonnet`, `haiku`, and `default` on an Anthropic
/// account alone so a generic ACP agent's `default` is never guessed) and OpenAI's `gpt-5.6`
/// alias, and strips dated snapshot or Gemini effort suffixes when the base model is in the
/// table. Returns `None` for any unknown, deprecated without a list rate, or local model: no
/// price is ever invented.
pub fn resolve_model(model: &str, anthropic_account: bool) -> Option<&'static str> {
    let base = strip_bracket(bare(model));
    if let Some(id) = lookup_rate_id(base) {
        return Some(id);
    }
    match base {
        "fable" | "claude-fable" => return Some("claude-fable-5-2"),
        "opus" | "claude-opus" => return Some("claude-opus-5-5"),
        "sonnet" | "claude-sonnet" => return Some("claude-sonnet-5-5"),
        "haiku" | "claude-haiku" => return Some("claude-haiku-5-5"),
        "default" if anthropic_account => return Some("claude-opus-5-5"),
        "gpt-5.6" => return Some("gpt-5.6-sol"),
        _ => {}
    }
    if let Some(prefix) = strip_snapshot_date(base)
        && let Some(id) = lookup_rate_id(prefix)
    {
        return Some(id);
    }
    if base.starts_with("gemini-") {
        for suffix in GEMINI_EFFORTS {
            if let Some(prefix) = base.strip_suffix(suffix)
                && let Some(id) = lookup_rate_id(prefix)
            {
                return Some(id);
            }
        }
    }
    None
}

/// The effective price-change day for `model` on day `on`: the latest dated rate or speed
/// multiplier change by `on`, or `Day(0)` before any change (and for models without dated
/// changes). Used as a cache key so read-time valuation resolves each
/// `(connector, model, speed, price_day)` once.
pub fn price_day(model: &str, on: Day) -> Day {
    let model = bare(model);
    let mut best = DATED
        .iter()
        .filter(|(m, from, _)| *m == model && *from <= on)
        .map(|(_, from, _)| *from)
        .max()
        .unwrap_or(Day(0));
    if is_gpt_6_2_ultrafast_promo(model) && GPT_6_2_ULTRAFAST_LIST_FROM <= on {
        best = best.max(GPT_6_2_ULTRAFAST_LIST_FROM);
    }
    best
}

/// A model's list rates on day `on`: the latest dated change by then, else its rates; `None`:
/// none known.
pub fn rate(model: &str, on: Day) -> Option<Rate> {
    let model = bare(model);
    DATED
        .iter()
        .filter(|(m, from, _)| *m == model && *from <= on)
        .max_by_key(|(_, from, _)| *from)
        .map(|(_, _, r)| *r)
        .or_else(|| RATES.iter().find(|(m, _)| *m == model).map(|(_, r)| *r))
}

/// How many times the normal price a speed costs by default on an API, every kind of token alike:
/// twice for Anthropic's fast mode and OpenAI's Fast, six times for OpenAI's Ultrafast (both
/// pricing pages, read 2026-11-23); 1 for normal or a speed of nobody's.
pub fn speed_times(speed: Option<&str>) -> u32 {
    match speed {
        Some(alpaa_core::FAST) => 2,
        Some(alpaa_core::ULTRAFAST) => 6,
        _ => 1,
    }
}

/// How many times the normal price `speed` costs on `model` on day `on`: 3x for GPT-6.2 Astra
/// and GPT-6.2 Sol Ultrafast through 2027-02-28, 6x from 2027-03-01
/// (developers.openai.com/api/docs/pricing, read 2026-11-23); otherwise `speed_times(speed)`.
pub fn speed_times_for(model: &str, speed: Option<&str>, on: Day) -> u32 {
    if speed == Some(alpaa_core::ULTRAFAST)
        && is_gpt_6_2_ultrafast_promo(model)
        && on < GPT_6_2_ULTRAFAST_LIST_FROM
    {
        return 3;
    }
    speed_times(speed)
}

/// What one web search the provider's API runs costs, in micro-USD: $10 per 1,000 on Anthropic's
/// API and on OpenAI's (platform.claude.com, pricing; developers.openai.com, pricing, "Web search
/// (incl. images)"; both read 2026-11-12), whatever the speed; the pages it reads count as input.
pub const SEARCH_MICROS: u64 = 10_000;

/// What the web searches of `usage` cost, in micro-USD.
pub fn searches_cost(usage: &Usage) -> u64 {
    usage.web_searches.saturating_mul(SEARCH_MICROS)
}

/// What `usage` cost on `model` at `speed` on day `on`, in micro-USD, rounded up, its web
/// searches with it; `None`: no price known for its tokens (its searches still cost
/// `searches_cost`).
pub fn cost(model: &str, speed: Option<&str>, usage: &Usage, on: Day) -> Option<u64> {
    let model = bare(model);
    let long = LONG
        .iter()
        .find(|(m, over, _)| *m == model && usage.prefix() > *over)
        .map(|(_, _, r)| *r);
    let rate = long.or_else(|| rate(model, on))?;
    // In nano-USD per token (USD per million × 1000), so the sum is exact integer math.
    let nano = |usd: f64| (usd * 1000.0).round() as u128;
    let total = u128::from(usage.input) * nano(rate.input)
        + u128::from(usage.cache_write - usage.cache_write_long.min(usage.cache_write))
            * nano(rate.write)
        + u128::from(usage.cache_write_long.min(usage.cache_write)) * nano(rate.long_write)
        + u128::from(usage.cache_read) * nano(rate.read)
        + u128::from(usage.output) * nano(rate.output);
    let total = total * u128::from(speed_times_for(model, speed, on));
    u64::try_from(total.div_ceil(1000))
        .ok()
        .map(|tokens| tokens.saturating_add(searches_cost(usage)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A day before any dated change.
    const ON: Day = Day::ymd(2026, 11, 21);

    #[test]
    fn astra_6_3_prices_the_whole_request_including_both_cache_durations() {
        let day = Day::ymd(2026, 12, 13);
        let model = "gpt-6.3-astra";
        let mut usage = Usage {
            input: 100_000,
            cache_read: 152_000,
            cache_write: 20_000,
            cache_write_long: 5_000,
            output: 10_000,
            ..Usage::default()
        };
        assert_eq!(cost(model, None, &usage, day), Some(1_510_800));
        usage.input += 1;
        assert_eq!(cost(model, None, &usage, day), Some(2_821_616));
        assert_eq!(
            cost(model, Some(alpaa_core::FAST), &usage, day),
            Some(5_643_232)
        );
    }

    #[test]
    fn costs() {
        let u = Usage {
            input: 1000,
            cache_read: 10_000,
            cache_write: 2000,
            output: 500,
            web_searches: 0,
            cache_write_long: 0,
        };
        // 1000*4 + 2000*5 + 10000*0.2 + 500*20 = 26 000 micro-USD.
        assert_eq!(cost("claude-opus-5-5", None, &u, ON), Some(26_000));
        assert_eq!(cost("claude-opus-5-5", Some("fast"), &u, ON), Some(52_000));
        // Half the writes kept an hour: 1000 at $5 and 1000 at $8, 3 000 micro-USD more.
        let long = Usage {
            cache_write_long: 1000,
            ..u
        };
        assert_eq!(cost("claude-opus-5-5", None, &long, ON), Some(29_000));
        // Three searches at a cent each, whatever the speed.
        let searched = Usage {
            web_searches: 3,
            ..u
        };
        assert_eq!(
            cost("claude-opus-5-5", Some("fast"), &searched, ON),
            Some(82_000)
        );
        assert_eq!(
            cost(
                "gpt-6-astra",
                Some("ultrafast"),
                &Usage {
                    output: 1,
                    ..Usage::default()
                },
                ON
            ),
            Some(300)
        );
        assert_eq!(cost("opus", None, &u, ON), None);
        assert_eq!(
            cost("opus", None, &searched, ON),
            None,
            "no token price is guessed"
        );
        assert_eq!(searches_cost(&searched), 30_000);
    }

    #[test]
    fn long_prompts() {
        let short = Usage {
            input: 100_000,
            ..Usage::default()
        };
        let long = Usage {
            input: 100_001,
            ..Usage::default()
        };
        assert_eq!(cost("claude-haiku-5-5", None, &short, ON), Some(10_000));
        assert_eq!(cost("claude-haiku-5-5", None, &long, ON), Some(50_001));
        // OpenAI's long context starts past 272 000 tokens, cache reads counted in the prompt.
        let at = |input| Usage {
            input,
            cache_read: 72_000,
            ..Usage::default()
        };
        // 200 000 at $1 and 72 000 at $0.05: Terra's short context.
        assert_eq!(cost("gpt-6.1-terra", None, &at(200_000), ON), Some(203_600));
        // One token more: every token at the long rates, $2 and $0.10.
        assert_eq!(cost("gpt-6.1-terra", None, &at(200_001), ON), Some(407_202));
    }

    /// A price its provider changes on a day is the old one through the day before, the new
    /// one from that day on; an implicit cache bills its reads and never a write.
    #[test]
    fn dated_prices() {
        let u = Usage {
            input: 1000,
            cache_read: 10_000,
            output: 500,
            ..Usage::default()
        };
        // 1000*2 + 10000*0.10 + 500*10 = 8 000 micro-USD, then twice that.
        let carbon = |on| cost("gemini-4-carbon", None, &u, on);
        assert_eq!(carbon(Day::ymd(2026, 11, 30)), Some(8_000));
        assert_eq!(carbon(Day::ymd(2026, 12, 1)), Some(16_000));
        assert_eq!(carbon(Day::ymd(2027, 6, 1)), Some(16_000));
        // Hydrogen has no change: 1000*1.5 + 10000*0.075 + 500*7.5.
        assert_eq!(
            cost("gemini-4-hydrogen", None, &u, Day::ymd(2027, 6, 1)),
            Some(6_000)
        );
        assert_eq!(Day::ymd(1970, 1, 1), Day(0));
        assert_eq!(Day::from_days(0), Day(0));
        assert_eq!(Day::ymd(2000, 3, 1), Day(11_017));
        assert_eq!(price_day("gemini-4-carbon", Day::ymd(2026, 11, 30)), Day(0));
        assert_eq!(
            price_day("gemini-4-carbon", Day::ymd(2026, 12, 1)),
            Day::ymd(2026, 12, 1)
        );
        assert_eq!(
            price_day("gemini-4-carbon", Day::ymd(2027, 6, 1)),
            Day::ymd(2026, 12, 1)
        );
        assert_eq!(price_day("claude-opus-5-5", Day::ymd(2027, 6, 1)), Day(0));
    }

    /// Account model names (Claude Code aliases and `[1m]` suffixes, dated snapshots, Codex
    /// models, Google `models/` and effort slugs) map to the price table; unknown, deprecated
    /// without a list price, and local models stay unpriced, and `default` resolves only on an
    /// Anthropic account.
    #[test]
    fn account_model_variants_map_to_the_price_table() {
        // Claude Code aliases and context-window variants.
        assert_eq!(resolve_model("fable", true), Some("claude-fable-5-2"));
        assert_eq!(resolve_model("fable[1m]", true), Some("claude-fable-5-2"));
        assert_eq!(
            resolve_model("claude-fable", true),
            Some("claude-fable-5-2")
        );
        assert_eq!(
            resolve_model("claude-fable-5-2[1m]", true),
            Some("claude-fable-5-2")
        );
        assert_eq!(
            resolve_model("claude-fable-5-1", true),
            Some("claude-fable-5-1")
        );
        assert_eq!(
            resolve_model("claude-fable-5", true),
            Some("claude-fable-5")
        );
        assert_eq!(resolve_model("opus", true), Some("claude-opus-5-5"));
        assert_eq!(resolve_model("opus[1m]", true), Some("claude-opus-5-5"));
        assert_eq!(resolve_model("sonnet", true), Some("claude-sonnet-5-5"));
        assert_eq!(resolve_model("sonnet[1m]", true), Some("claude-sonnet-5-5"));
        assert_eq!(resolve_model("haiku", true), Some("claude-haiku-5-5"));
        assert_eq!(resolve_model("haiku[1m]", false), Some("claude-haiku-5-5"));
        assert_eq!(resolve_model("claude-opus", true), Some("claude-opus-5-5"));
        assert_eq!(
            resolve_model("claude-sonnet", true),
            Some("claude-sonnet-5-5")
        );
        assert_eq!(
            resolve_model("claude-haiku", true),
            Some("claude-haiku-5-5")
        );
        assert_eq!(
            resolve_model("claude-opus-5-5[1m]", true),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            resolve_model("claude-sonnet-5-5[1m]", false),
            Some("claude-sonnet-5-5")
        );
        assert_eq!(resolve_model("claude-opus-5", true), Some("claude-opus-5"));
        assert_eq!(
            resolve_model("claude-opus-4-8", true),
            Some("claude-opus-4-8")
        );
        assert_eq!(
            resolve_model("claude-opus-4-7", true),
            Some("claude-opus-4-7")
        );
        assert_eq!(
            resolve_model("claude-opus-4-6[1m]", true),
            Some("claude-opus-4-6")
        );
        assert_eq!(
            resolve_model("claude-sonnet-5", true),
            Some("claude-sonnet-5")
        );
        assert_eq!(
            resolve_model("claude-sonnet-4-6", true),
            Some("claude-sonnet-4-6")
        );
        // `default` is Claude Opus 5.5 on an Anthropic account, never guessed on generic agents.
        assert_eq!(resolve_model("default", true), Some("claude-opus-5-5"));
        assert_eq!(resolve_model("default[1m]", true), Some("claude-opus-5-5"));
        assert_eq!(resolve_model("default", false), None);
        assert_eq!(resolve_model("default[1m]", false), None);
        // Dated snapshots of known models map; unknown older versions do not.
        assert_eq!(
            resolve_model("claude-opus-5-5-20261001", true),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            resolve_model("claude-opus-5-5-20261001[1m]", true),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            resolve_model("claude-haiku-4-5-20251001", true),
            Some("claude-haiku-4-5")
        );
        assert_eq!(resolve_model("claude-3-5-sonnet-20241022", true), None);
        // Codex models, OpenAI alias (`gpt-5.6`) and OpenAI dated snapshots.
        assert_eq!(resolve_model("gpt-6.2-astra", false), Some("gpt-6.2-astra"));
        assert_eq!(resolve_model("gpt-6.2-sol", false), Some("gpt-6.2-sol"));
        assert_eq!(resolve_model("gpt-6.1-sol", false), Some("gpt-6.1-sol"));
        assert_eq!(resolve_model("gpt-6.1-terra", false), Some("gpt-6.1-terra"));
        assert_eq!(resolve_model("gpt-6-astra", false), Some("gpt-6-astra"));
        assert_eq!(resolve_model("gpt-6-luna", false), Some("gpt-6-luna"));
        assert_eq!(resolve_model("gpt-6-sol", false), Some("gpt-6-sol"));
        assert_eq!(resolve_model("gpt-5.6", false), Some("gpt-5.6-sol"));
        assert_eq!(resolve_model("gpt-5.6-sol", false), Some("gpt-5.6-sol"));
        assert_eq!(resolve_model("gpt-5.6-terra", false), Some("gpt-5.6-terra"));
        assert_eq!(resolve_model("gpt-5.6-luna", false), Some("gpt-5.6-luna"));
        assert_eq!(
            resolve_model("gpt-6.1-sol-2026-11-01", false),
            Some("gpt-6.1-sol")
        );
        // Deprecated alias without a published API price stays unpriced.
        assert_eq!(resolve_model("gpt-daybreak-blue-latest", false), None);
        // Google `models/` prefix and antigravity effort slugs.
        assert_eq!(
            resolve_model("models/gemini-4-hydrogen", false),
            Some("gemini-4-hydrogen")
        );
        assert_eq!(
            resolve_model("gemini-4-neon-xhigh", false),
            Some("gemini-4-neon")
        );
        assert_eq!(
            resolve_model("models/gemini-4-carbon-high", false),
            Some("gemini-4-carbon")
        );
        // Local or unknown models stay unpriced.
        assert_eq!(resolve_model("qwen3-30b-a3b", false), None);
        assert_eq!(resolve_model("llama3:8b", false), None);
        assert_eq!(resolve_model("demo", false), None);
        assert_eq!(resolve_model("[1m]", true), None);
    }

    /// Anthropic Fable/Opus/Sonnet/Haiku and OpenAI GPT-6.2/6/5.6 list rates, cache read
    /// multipliers, >272k long-context rows, and GPT-6.2's dated 3x/6x Ultrafast schedule.
    #[test]
    fn verified_anthropic_and_openai_rates_and_gpt_6_2_ultrafast() {
        let u = Usage {
            input: 1_000,
            cache_read: 10_000,
            cache_write: 2_000,
            output: 500,
            web_searches: 0,
            cache_write_long: 1_000,
        };
        // Fable 5.2: 1000*8 + 1000*10 + 1000*16 + 10000*0.20 + 500*40 = 56 000 uUSD.
        assert_eq!(cost("claude-fable-5-2", None, &u, ON), Some(56_000));
        assert_eq!(
            cost("claude-fable-5-2", Some(alpaa_core::FAST), &u, ON),
            Some(112_000)
        );
        // Fable 5.1 (0.025x cache read = $0.25) vs Fable 5 (0.1x cache read = $1.00).
        assert_eq!(cost("claude-fable-5-1", None, &u, ON), Some(70_000));
        assert_eq!(cost("claude-fable-5", None, &u, ON), Some(77_500));
        // Opus 5 / 4.8 / 4.7 / 4.6 all share $5 / $6.25 / $0.50 / $25 / $10.
        for opus in [
            "claude-opus-5",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-opus-4-6",
        ] {
            assert_eq!(cost(opus, None, &u, ON), Some(38_750), "{opus}");
        }
        // Sonnet 5 ($2/$10, 0.1x cache read = $0.20), Sonnet 4.6 ($3/$15), Haiku 4.5 ($1/$5).
        assert_eq!(cost("claude-sonnet-5", None, &u, ON), Some(15_500));
        assert_eq!(cost("claude-sonnet-4-6", None, &u, ON), Some(23_250));
        assert_eq!(cost("claude-haiku-4-5", None, &u, ON), Some(7_750));

        // OpenAI short vs >272k long context.
        let one_m_in = Usage {
            input: 100_000,
            cache_read: 172_000,
            output: 10_000,
            ..Usage::default()
        };
        let long_in = Usage {
            input: 100_001,
            cache_read: 172_000,
            output: 10_000,
            ..Usage::default()
        };
        // gpt-6.2-sol short: 100k*2 + 172k*0.1 + 10k*10 = 317 200 uUSD.
        assert_eq!(cost("gpt-6.2-sol", None, &one_m_in, ON), Some(317_200));
        // gpt-6.2-sol long (>272k): 100001*4 + 172k*0.2 + 10k*15 = 584 404 uUSD.
        assert_eq!(cost("gpt-6.2-sol", None, &long_in, ON), Some(584_404));
        // gpt-6.2-astra short: 100k*8 + 172k*0.4 + 10k*40 = 1 268 800 uUSD.
        assert_eq!(cost("gpt-6.2-astra", None, &one_m_in, ON), Some(1_268_800));
        // gpt-6.2-astra long: 100001*16 + 172k*0.8 + 10k*60 = 2 337 616 uUSD.
        assert_eq!(cost("gpt-6.2-astra", None, &long_in, ON), Some(2_337_616));
        // gpt-6-sol has 0.1x cache read ($0.20 short, $0.40 long).
        assert_eq!(cost("gpt-6-sol", None, &one_m_in, ON), Some(334_400));
        assert_eq!(cost("gpt-6-sol", None, &long_in, ON), Some(618_804));
        // gpt-5.6 family short & long.
        assert_eq!(cost("gpt-5.6-sol", None, &one_m_in, ON), Some(668_800));
        assert_eq!(cost("gpt-5.6-sol", None, &long_in, ON), Some(1_237_608));
        assert_eq!(cost("gpt-5.6-terra", None, &one_m_in, ON), Some(354_400));
        assert_eq!(cost("gpt-5.6-terra", None, &long_in, ON), Some(648_804));
        assert_eq!(cost("gpt-5.6-luna", None, &one_m_in, ON), Some(35_440));
        assert_eq!(cost("gpt-5.6-luna", None, &long_in, ON), Some(64_881));

        // GPT-6.2 Ultrafast: 3x through 2027-02-28, 6x starting 2027-03-01.
        let promo_end = Day::ymd(2027, 2, 28);
        let list_start = Day::ymd(2027, 3, 1);
        for m in ["gpt-6.2-sol", "gpt-6.2-astra"] {
            assert_eq!(
                speed_times_for(m, Some(alpaa_core::ULTRAFAST), promo_end),
                3
            );
            assert_eq!(
                speed_times_for(m, Some(alpaa_core::ULTRAFAST), list_start),
                6
            );
            assert_eq!(speed_times_for(m, Some(alpaa_core::FAST), promo_end), 2);
            assert_eq!(price_day(m, promo_end), Day(0));
            assert_eq!(price_day(m, list_start), list_start);
        }
        assert_eq!(
            cost(
                "gpt-6.2-sol",
                Some(alpaa_core::ULTRAFAST),
                &one_m_in,
                promo_end
            ),
            Some(317_200 * 3)
        );
        assert_eq!(
            cost(
                "gpt-6.2-sol",
                Some(alpaa_core::ULTRAFAST),
                &one_m_in,
                list_start
            ),
            Some(317_200 * 6)
        );
        // Earlier models keep 6x Ultrafast on all days.
        assert_eq!(
            speed_times_for("gpt-6.1-sol", Some(alpaa_core::ULTRAFAST), promo_end),
            6
        );
    }

    /// `UnitRate` values aggregated tokens and cache savings at the speed served, without
    /// triggering per-request long-prompt tiers on a summed period.
    #[test]
    fn unit_rate_values_tokens_and_cache_savings_at_speed() {
        let opus = UnitRate::from_rate(rate("claude-opus-5-5", ON).unwrap(), None);
        let opus_fast =
            UnitRate::from_rate(rate("claude-opus-5-5", ON).unwrap(), Some(alpaa_core::FAST));
        // 1000*4 + 2000*5 + 10000*0.2 + 500*20 = 26 000 micro-USD; twice in fast mode.
        assert_eq!(opus.cost(1000, 10_000, 2000, 500), 26_000);
        assert_eq!(opus_fast.cost(1000, 10_000, 2000, 500), 52_000);
        // Cache savings: 1M reads save (4 - 0.2) = $3.80; 100k writes add 0.1 * (5 - 4) = $0.10.
        assert_eq!(opus.saved_by_cache(1_000_000, 0), 3_800_000);
        assert_eq!(opus.saved_by_cache(1_000_000, 100_000), 3_700_000);
        assert_eq!(opus_fast.saved_by_cache(1_000_000, 0), 7_600_000);
        assert_eq!(opus.saved_by_cache(1, 1_000_000), 0);
        // Aggregated daily Haiku tokens over 100k stay at normal unit rate (not LONG tier).
        let haiku = UnitRate::from_rate(rate("claude-haiku-5-5", ON).unwrap(), None);
        assert_eq!(haiku.cost(500_000, 0, 0, 0), 50_000);
        assert_eq!(haiku.saved_by_cache(3_000_000, 0), 270_000);
        // Model-aware unit rate uses 3x for GPT-6.2 Sol Ultrafast before 2027-03-01 and 6x after.
        let sol_r = rate("gpt-6.2-sol", ON).unwrap();
        let sol_promo = UnitRate::from_model_rate(
            "gpt-6.2-sol",
            sol_r,
            Some(alpaa_core::ULTRAFAST),
            Day::ymd(2027, 2, 28),
        );
        let sol_list = UnitRate::from_model_rate(
            "gpt-6.2-sol",
            sol_r,
            Some(alpaa_core::ULTRAFAST),
            Day::ymd(2027, 3, 1),
        );
        assert_eq!(sol_promo.cost(1_000_000, 0, 0, 0), 6_000_000);
        assert_eq!(sol_list.cost(1_000_000, 0, 0, 0), 12_000_000);
        // Non-finite or negative USD rates clamp cleanly to 0; speed multipliers scale custom rates.
        let bad = UnitRate::from_usd(f64::INFINITY, f64::NAN, -2.0, f64::NEG_INFINITY);
        assert_eq!(bad, UnitRate::default());
        let custom = UnitRate::from_usd(1.5, 2.0, 0.05, 7.5);
        assert_eq!(
            custom
                .with_speed(Some(alpaa_core::FAST))
                .cost(1_000_000, 0, 0, 0),
            3_000_000
        );
        assert_eq!(
            custom
                .with_speed(Some(alpaa_core::ULTRAFAST))
                .cost(1_000_000, 0, 0, 0),
            9_000_000
        );
    }
}
