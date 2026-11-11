//! What a request costs, in micro-USD: its usage as the provider tells it,
//! at its model's list rates (USD per million tokens, list prices of 2026-10 and 2026-11), times its speed's
//! factor. A prompt over its model's threshold in `LONG` costs that row's rates for all its
//! tokens. Account connectors (a plan, not a bill) and unknown models have no price.

use alpaa_core::Usage;

/// USD per million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    pub input: f64,
    pub write: f64,
    pub read: f64,
    pub output: f64,
}

const fn r(input: f64, write: f64, read: f64, output: f64) -> Rate {
    Rate {
        input,
        write,
        read,
        output,
    }
}

const RATES: [(&str, Rate); 7] = [
    ("claude-opus-5-5", r(4.0, 5.0, 0.2, 20.0)),
    // A cache read at $0.20, as Anthropic's model table (2026-10) lists it.
    ("claude-sonnet-5-5", r(2.0, 2.5, 0.2, 10.0)),
    ("claude-haiku-5-5", r(0.1, 0.125, 0.01, 0.5)),
    ("gpt-6-astra", r(10.0, 12.5, 1.0, 50.0)),
    // 30-minute cache writes as OpenAI's pricing page (2026-11-09) lists them; Terra's read on
    // the same page on 2026-11-11 (Standard, short context).
    ("gpt-6.1-sol", r(2.0, 2.5, 0.1, 10.0)),
    ("gpt-6.1-terra", r(1.0, 1.25, 0.05, 5.0)),
    ("gpt-6-luna", r(0.1, 0.125, 0.01, 0.5)),
];

/// A model's rates for a prompt over its threshold, in tokens: Haiku's past 100 000 (Anthropic,
/// 2026-10), and past 272 000, "long context" on OpenAI's pricing page (read 2026-11-11,
/// Standard), for the models whose window goes past it (Astra's and Luna's stop there).
const LONG: [(&str, u64, Rate); 3] = [
    ("claude-haiku-5-5", 100_000, r(0.5, 0.625, 0.05, 2.5)),
    ("gpt-6.1-sol", 272_000, r(4.0, 5.0, 0.2, 15.0)),
    ("gpt-6.1-terra", 272_000, r(2.0, 2.5, 0.1, 7.5)),
];

/// A model's list rates; `None`: none known.
pub fn rate(model: &str) -> Option<Rate> {
    RATES.iter().find(|(m, _)| *m == model).map(|(_, r)| *r)
}

/// How many times the normal price a speed costs on an API, every kind of token alike: twice for
/// Anthropic's fast mode on Opus 5.5 ($8 and $40 for $4 and $20) and OpenAI's Fast, six times for
/// OpenAI's Ultrafast (both pricing pages, read 2026-11-09); 1 for normal or a speed of nobody's.
pub fn speed_times(speed: Option<&str>) -> u32 {
    match speed {
        Some(alpaa_core::FAST) => 2,
        Some(alpaa_core::ULTRAFAST) => 6,
        _ => 1,
    }
}

/// What `usage` cost on `model` at `speed`, in micro-USD, rounded up; `None`: no price known.
pub fn cost(model: &str, speed: Option<&str>, usage: &Usage) -> Option<u64> {
    let long = LONG
        .iter()
        .find(|(m, over, _)| *m == model && usage.prefix() > *over)
        .map(|(_, _, r)| *r);
    let rate = long.or_else(|| rate(model))?;
    // In nano-USD per token (USD per million × 1000), so the sum is exact integer math.
    let nano = |usd: f64| (usd * 1000.0).round() as u128;
    let total = u128::from(usage.input) * nano(rate.input)
        + u128::from(usage.cache_write) * nano(rate.write)
        + u128::from(usage.cache_read) * nano(rate.read)
        + u128::from(usage.output) * nano(rate.output);
    let total = total * u128::from(speed_times(speed));
    u64::try_from(total.div_ceil(1000)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs() {
        let u = Usage {
            input: 1000,
            cache_read: 10_000,
            cache_write: 2000,
            output: 500,
        };
        // 1000×4 + 2000×5 + 10000×0.2 + 500×20 = 26 000 µUSD.
        assert_eq!(cost("claude-opus-5-5", None, &u), Some(26_000));
        assert_eq!(cost("claude-opus-5-5", Some("fast"), &u), Some(52_000));
        assert_eq!(
            cost(
                "gpt-6-astra",
                Some("ultrafast"),
                &Usage {
                    output: 1,
                    ..Usage::default()
                }
            ),
            Some(300)
        );
        assert_eq!(cost("opus", None, &u), None);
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
        assert_eq!(cost("claude-haiku-5-5", None, &short), Some(10_000));
        assert_eq!(cost("claude-haiku-5-5", None, &long), Some(50_001));
        // OpenAI's long context starts past 272 000 tokens, cache reads counted in the prompt.
        let at = |input| Usage {
            input,
            cache_read: 72_000,
            ..Usage::default()
        };
        // 200 000 at $1 and 72 000 at $0.05: Terra's short context.
        assert_eq!(cost("gpt-6.1-terra", None, &at(200_000)), Some(203_600));
        // One token more: every token at the long rates, $2 and $0.10.
        assert_eq!(cost("gpt-6.1-terra", None, &at(200_001)), Some(407_202));
    }
}
