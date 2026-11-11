//! Rate limit windows from response headers (docs/CONNECTORS.md §3).
//!
//! Anthropic: `anthropic-ratelimit-{name}-{limit,remaining,reset}`, the reset an RFC 3339 time.
//! OpenAI: `x-ratelimit-{limit,remaining,reset}-{name}`, the reset a duration (`6m0s`).

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use alpaa_core::Event;

#[derive(Default)]
struct Window {
    limit: Option<f64>,
    remaining: Option<f64>,
    resets_in: Option<u64>,
}

/// The windows the headers tell, by name.
pub(crate) fn windows<'a>(headers: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Event> {
    let mut found: BTreeMap<String, Window> = BTreeMap::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        let value = value.trim();
        if let Some(rest) = name.strip_prefix("anthropic-ratelimit-") {
            let Some((window, part)) = rest.rsplit_once('-') else {
                continue;
            };
            let w = found.entry(window.to_string()).or_default();
            match part {
                "limit" => w.limit = value.parse().ok(),
                "remaining" => w.remaining = value.parse().ok(),
                "reset" => w.resets_in = rfc3339(value).map(|at| at.saturating_sub(now())),
                _ => {}
            }
        } else if let Some(rest) = name.strip_prefix("x-ratelimit-") {
            let Some((part, window)) = rest.split_once('-') else {
                continue;
            };
            let w = found.entry(window.to_string()).or_default();
            match part {
                "limit" => w.limit = value.parse().ok(),
                "remaining" => w.remaining = value.parse().ok(),
                "reset" => w.resets_in = duration(value),
                _ => {}
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(name, w)| {
            let (limit, remaining) = (w.limit?, w.remaining?);
            let used = if limit > 0.0 {
                ((limit - remaining) / limit).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            Some(Event::Window {
                name,
                used,
                resets_in: w.resets_in,
            })
        })
        .collect()
}

/// Seconds since the Unix epoch, now.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `2026-11-07T23:30:00Z` (fraction and offset allowed) as seconds since the epoch.
pub(crate) fn rfc3339(text: &str) -> Option<u64> {
    let b = text.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| text.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (
        num(0..4)?,
        num(5..7)?,
        num(8..10)?,
        num(11..13)?,
        num(14..16)?,
        num(17..19)?,
    );
    let mut rest = &text[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (oh, om) = rest[1..].split_once(':')?;
            sign * (oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60)
        }
    };
    let secs = days(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset;
    u64::try_from(secs).ok()
}

/// Days from 1970-01-01 to a civil date (Howard Hinnant's `days_from_civil`).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `1h2m3.5s`, `6m0s`, `20ms` as whole seconds, rounded up.
pub(crate) fn duration(text: &str) -> Option<u64> {
    let mut total = 0.0f64;
    let mut rest = text.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let value: f64 = rest[..end].parse().ok()?;
        rest = &rest[end..];
        let unit_end = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let scale = match &rest[..unit_end] {
            "h" => 3600.0,
            "m" => 60.0,
            "s" | "" => 1.0,
            "ms" => 0.001,
            _ => return None,
        };
        total += value * scale;
        rest = &rest[unit_end..];
    }
    Some(total.ceil() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339("2026-11-07T23:30:00Z"), Some(1_794_094_200));
        assert_eq!(
            rfc3339("2026-11-07T23:30:00.123+01:00"),
            Some(1_794_090_600)
        );
        assert_eq!(rfc3339("yesterday"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(duration("6m0s"), Some(360));
        assert_eq!(duration("1h2m3.5s"), Some(3724));
        assert_eq!(duration("20ms"), Some(1));
        assert_eq!(duration("soon"), None);
    }

    #[test]
    fn headers() {
        let h = [
            ("anthropic-ratelimit-requests-limit", "50"),
            ("anthropic-ratelimit-requests-remaining", "40"),
            ("anthropic-ratelimit-requests-reset", "1970-01-01T00:00:00Z"),
            ("x-ratelimit-limit-tokens", "1000"),
            ("x-ratelimit-remaining-tokens", "250"),
            ("x-ratelimit-reset-tokens", "6m0s"),
            ("content-type", "text/event-stream"),
        ];
        let got = windows(h.into_iter());
        assert_eq!(
            got,
            vec![
                Event::Window {
                    name: "requests".into(),
                    used: 0.2,
                    resets_in: Some(0)
                },
                Event::Window {
                    name: "tokens".into(),
                    used: 0.75,
                    resets_in: Some(360)
                },
            ]
        );
    }
}
