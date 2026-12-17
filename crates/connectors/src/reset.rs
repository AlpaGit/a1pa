//! When a usage limit lifts, from the words a CLI says it in: "Claude AI usage limit
//! reached|1794100000", "resets 3am (Europe/Paris)", "resets Mon 9am", "resets Nov 9, 3:30pm",
//! "try again at 8:30 PM", "try again at Nov 9th, 2026 8:30 PM", "will reset at 15:00",
//! "try again in 2 days 3 hours". Told as a used-up window, it is what the engine waits for
//! before asking again on its own (AGENTS.md §3: every blocker repairs itself).
//!
//! A time without a date is the next one to come; a named weekday, its next occurrence. The time
//! is read in the zone of the clock it is read against: the machine's (`window`), the one the
//! CLIs print it in. A zone named beside it is only compared with that zone's name, not looked
//! up. A time of day that comes out most of a day away has most likely just passed
//! (the CLI's zone ahead of the machine's, a clock off): no reset is said then, and the engine
//! asks again after its own short wait instead of waiting a whole day.

use alpaa_core::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Weekday};

/// The name of a used-up window the CLI does not name: it binds the whole account. One that
/// binds less is `limit:<scope>` (`scope`), as the engine reads it.
pub(crate) const LIMIT: &str = "limit";

/// A time of day further than this is taken for one that just passed.
const DAY_AHEAD: i64 = 20 * 3_600;

/// No plan window lasts longer than a week: a reset read further away is misread.
const WEEK_AHEAD: u64 = 8 * 86_400;

/// A weekday's time further than this has most likely just passed: "resets Mon 12:00am" read
/// at Monday 00:01 on a clock a little fast is not a week away.
const WEEK_GONE: i64 = 6 * 86_400 + DAY_AHEAD;

/// The used-up window a limit message says, resetting when it says, if it says when; named by
/// what it binds, when the message says it (`scope`).
pub(crate) fn window(text: &str) -> Option<Event> {
    let now = Local::now();
    // Owned: the machine's zone name, read once per limit message (rare), compared, then dropped.
    let zone = iana_time_zone::get_timezone().ok();
    let at = reset_from(text, now, zone.as_deref())?;
    let now = u64::try_from(now.timestamp()).ok()?;
    let name = scope(text).map_or_else(|| LIMIT.to_string(), |s| format!("{LIMIT}:{s}"));
    Some(Event::Window {
        name,
        used: 1.0,
        resets_in: Some(at.saturating_sub(now)),
    })
}

/// What a limit message says the limit binds, when it binds less than the account: a model
/// Codex names ("You've hit your usage limit for gpt-6.1-sol."), or a model family Claude Code
/// names ("You've hit your Opus limit", "Sonnet limit", "Opus weekly limit reached"). None: the
/// whole account.
pub(crate) fn scope(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if let Some(at) = lower.find("usage limit for ") {
        let model = lower[at + "usage limit for ".len()..]
            .split_whitespace()
            .next()?
            .trim_end_matches(['.', ',', ';', ':', '!', ')'])
            .to_string();
        return (!model.is_empty()).then_some(model);
    }
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let limit = words.iter().any(|w| *w == "limit" || *w == "limits");
    ["opus", "sonnet"]
        .into_iter()
        .find(|family| limit && words.contains(family))
        .map(str::to_string)
}

/// The reset a message says, in seconds since the epoch, if it says one. A time of day is placed
/// in `now`'s zone, whose IANA name is `zone` when it is known.
pub(crate) fn reset_from<Tz: TimeZone>(
    text: &str,
    now: DateTime<Tz>,
    zone: Option<&str>,
) -> Option<u64> {
    let now_s = u64::try_from(now.timestamp()).ok()?;
    epoch(text)
        .or_else(|| said(text, now, zone))
        .filter(|&at| at <= now_s + WEEK_AHEAD)
}

/// Claude Code's own form: `usage limit reached|<seconds since the epoch>`.
fn epoch(text: &str) -> Option<u64> {
    let at = text.find("limit reached|")? + "limit reached|".len();
    let digits: String = text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// A reset in words: each place that may say one, in the order they come, until one reads.
fn said<Tz: TimeZone>(text: &str, now: DateTime<Tz>, zone: Option<&str>) -> Option<u64> {
    let lower = text.to_ascii_lowercase();
    // "reset " covers "will reset at 15:00", "will reset in 5 days, 6 hours" and "will reset on
    // Dec 2, 12:17 UTC" (Antigravity's).
    const KEYS: [&str; 4] = ["resets ", "reset ", "try again ", "available again "];
    let mut starts: Vec<usize> = KEYS
        .iter()
        .flat_map(|k| lower.match_indices(k).map(|(at, _)| at + k.len()))
        .collect();
    starts.sort_unstable();
    // A time of day in another zone than the clock's cannot be placed without that zone's rules:
    // better ask again soon than wait hours too long or too short.
    let foreign = foreign_zone(&lower, zone);
    starts.into_iter().find_map(|start| {
        let rest = &lower[start..];
        match rest.strip_prefix("in ") {
            Some(after) => {
                let now = u64::try_from(now.timestamp()).ok()?;
                span(after).map(|secs| now + secs)
            }
            None => moment(rest, &now, foreign),
        }
    })
}

/// Whether the text names a time zone, "(Europe/Paris)", other than `zone`, the clock's.
fn foreign_zone(lower: &str, zone: Option<&str>) -> bool {
    let named = lower.split('(').skip(1).find_map(|part| {
        let zone = part.split(')').next()?.trim();
        let looks = zone.contains('/')
            && zone
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c));
        looks.then_some(zone)
    });
    match (named, zone) {
        (Some(named), Some(clock)) => !named.eq_ignore_ascii_case(clock),
        _ => false,
    }
}

/// "2 hours", "2h 10m", "45 minutes", "3 days 4 hours and 5 minutes".
fn span(text: &str) -> Option<u64> {
    let mut total = 0u64;
    let mut found = false;
    let mut words = text.split_whitespace().filter(|w| *w != "and");
    while let Some(word) = words.next() {
        let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            break;
        }
        let n: u64 = digits.parse().ok()?;
        let unit = match &word[digits.len()..] {
            "" => words.next().unwrap_or_default(),
            u => u,
        };
        // Milliseconds, as a passing rate limit words it ("try again in 20ms"): a second at least.
        if unit.starts_with("ms") || unit.starts_with("milli") {
            total += n.div_ceil(1000).max(1);
            found = true;
            continue;
        }
        let secs = match unit {
            u if u.starts_with('d') => 86_400,
            u if u.starts_with('h') => 3_600,
            u if u.starts_with('m') => 60,
            u if u.starts_with('s') => 1,
            _ => break,
        };
        total += n * secs;
        found = true;
    }
    found.then_some(total)
}

/// "3am", "3:30 pm", "15:00", with a weekday ("mon"), "tomorrow" or a date ("nov 9th, 2026",
/// "2026-11-09") before it; or an ISO 8601 instant ("2026-11-09t03:00:00z"). `foreign`: the
/// message names another zone than `now`'s, so a time of day cannot be placed.
fn moment<Tz: TimeZone>(text: &str, now: &DateTime<Tz>, foreign: bool) -> Option<u64> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .take(8)
        .collect();
    // A time said in UTC ("Nov 25, 23:45 UTC") is placed in UTC, its day and year too: read at
    // 00:15 in Paris, the 25th in UTC is still today, not next year.
    let utc = words
        .iter()
        .any(|w| matches!(w.trim_end_matches(['.', ')']), "utc" | "gmt"));
    let (today, clock) = match utc {
        true => (now.naive_utc().date(), now.naive_utc().time()),
        false => (now.date_naive(), now.time()),
    };
    let mut date: Option<NaiveDate> = None;
    let mut weekday: Option<Weekday> = None;
    let mut tomorrow = false;
    let mut k = 0;
    while let Some(&w) = words.get(k) {
        match w {
            "tomorrow" => tomorrow = true,
            "at" | "on" | "next" => {}
            _ => {
                let bare = w.trim_end_matches(['.', ')']);
                if let Ok(at) = DateTime::parse_from_rfc3339(bare) {
                    // An instant says its own zone.
                    return u64::try_from(at.timestamp()).ok();
                } else if let Ok(d) = NaiveDate::parse_from_str(bare, "%Y-%m-%d") {
                    date = Some(d);
                } else if let Some(day) = weekday_of(w) {
                    weekday = Some(day);
                } else if let Some(month) = month_of(w) {
                    let day = number(words.get(k + 1)?)?;
                    k += 1;
                    let year = match words.get(k + 1).copied().and_then(number) {
                        Some(y) if y >= 2000 => {
                            k += 1;
                            i32::try_from(y).ok()?
                        }
                        _ => today.year(),
                    };
                    let mut d = NaiveDate::from_ymd_opt(year, month, day)?;
                    if d < today && year == today.year() {
                        d = NaiveDate::from_ymd_opt(year + 1, month, day)?;
                    }
                    date = Some(d);
                } else {
                    break;
                }
            }
        }
        k += 1;
    }
    // A zone named that is not the machine's places nothing, unless the time says UTC.
    if foreign && !utc {
        return None;
    }
    let time = time_of(words.get(k..)?)?;
    let alone = date.is_none() && weekday.is_none() && !tomorrow;
    let day = match (date, weekday) {
        (Some(d), _) => d,
        (None, Some(w)) => {
            let ahead = (7 + w.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
            let d = today + Duration::days(i64::from(ahead));
            if ahead == 0 && time <= clock {
                d + Duration::days(7)
            } else {
                d
            }
        }
        (None, None) if tomorrow || time <= clock => today + Duration::days(1),
        (None, None) => today,
    };
    let at = match utc {
        true => day.and_time(time).and_utc().timestamp(),
        false => now
            .timezone()
            .from_local_datetime(&day.and_time(time))
            .earliest()?
            .timestamp(),
    };
    let ahead = at - now.timestamp();
    if (alone && ahead > DAY_AHEAD) || (date.is_none() && weekday.is_some() && ahead > WEEK_GONE) {
        return None;
    }
    u64::try_from(at).ok()
}

/// "9", "9th", "21st", "2026".
fn number(word: &str) -> Option<u32> {
    word.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '.')
        .parse()
        .ok()
}

/// "3am", "3:30", "3:30pm", "3 pm", "15:00".
fn time_of(words: &[&str]) -> Option<NaiveTime> {
    let first = words.first()?.trim_end_matches(['.', ')']);
    let at = first
        .find(|c: char| !(c.is_ascii_digit() || c == ':'))
        .unwrap_or(first.len());
    let (clock, mut suffix) = first.split_at(at);
    if suffix.is_empty()
        && let Some(next) = words.get(1)
    {
        suffix = next.trim_end_matches(['.', ')']);
    }
    let (h, m) = match clock.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.get(..2)?.parse::<u32>().ok()?),
        None => (clock.parse::<u32>().ok()?, 0),
    };
    let h = match suffix.replace('.', "").as_str() {
        "am" if h == 12 => 0,
        "am" => h,
        "pm" if h == 12 => 12,
        "pm" => h + 12,
        // A bare "3" is no time; "15:00" is.
        _ if clock.contains(':') => h,
        _ => return None,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

fn weekday_of(word: &str) -> Option<Weekday> {
    const DAYS: [(&str, Weekday); 7] = [
        ("mon", Weekday::Mon),
        ("tue", Weekday::Tue),
        ("wed", Weekday::Wed),
        ("thu", Weekday::Thu),
        ("fri", Weekday::Fri),
        ("sat", Weekday::Sat),
        ("sun", Weekday::Sun),
    ];
    DAYS.iter()
        .find(|(name, _)| word.starts_with(name))
        .map(|(_, d)| *d)
}

fn month_of(word: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    MONTHS
        .iter()
        .position(|m| word.starts_with(m))
        .and_then(|k| u32::try_from(k + 1).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The zone the tests read in: Paris in November, an hour ahead of UTC, whatever the
    /// machine's zone.
    const ZONE: &str = "Europe/Paris";

    fn paris() -> chrono::FixedOffset {
        chrono::FixedOffset::east_opt(3_600).unwrap()
    }

    /// Tuesday 2026-11-10, 14:00 in Paris.
    fn now() -> DateTime<chrono::FixedOffset> {
        paris()
            .from_local_datetime(&day(2026, 11, 10, 14, 0))
            .earliest()
            .unwrap()
    }

    fn day(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, 0)
            .unwrap()
    }

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> Option<u64> {
        let t = paris()
            .from_local_datetime(&day(y, mo, d, h, mi))
            .earliest()?;
        u64::try_from(t.timestamp()).ok()
    }

    fn read(text: &str) -> Option<u64> {
        reset_from(text, now(), Some(ZONE))
    }

    #[test]
    fn claude_code_words() {
        assert_eq!(
            read("You've hit your 5-hour limit \u{b7} resets 3am (Europe/Paris)"),
            at(2026, 11, 11, 3, 0)
        );
        assert_eq!(
            read("5-hour limit reached \u{2219} resets 6pm"),
            at(2026, 11, 10, 18, 0)
        );
        assert_eq!(
            read("Session limit reached, resets 3:30pm"),
            at(2026, 11, 10, 15, 30)
        );
        assert_eq!(
            read("You've hit your weekly limit \u{b7} resets Mon 9am (Europe/Paris)"),
            at(2026, 11, 16, 9, 0)
        );
        // The same weekday, its hour gone: next week.
        assert_eq!(
            read("Opus weekly limit reached, resets Tue 9am"),
            at(2026, 11, 17, 9, 0)
        );
        assert_eq!(
            read("You've reached your limit, resets Nov 12, 3am"),
            at(2026, 11, 12, 3, 0)
        );
        assert_eq!(
            read("Your limit will reset at 15:00."),
            at(2026, 11, 10, 15, 0)
        );
        assert_eq!(
            read("You're out of extra usage \u{b7} resets 12am"),
            at(2026, 11, 11, 0, 0)
        );
        let epoch = "Claude AI usage limit reached|1794500000";
        assert_eq!(read(epoch), Some(1_794_500_000));
    }

    #[test]
    fn codex_words() {
        assert_eq!(
            read("You've hit your usage limit. Try again at 8:30 PM."),
            at(2026, 11, 10, 20, 30)
        );
        assert_eq!(
            read(
                "You've hit your usage limit. Upgrade to Pro, or try again at Nov 12th, 2026 8:30 PM."
            ),
            at(2026, 11, 12, 20, 30)
        );
        let n = now().timestamp() as u64;
        assert_eq!(
            read("You've hit your usage limit. Try again in 2 days 3 hours and 5 minutes."),
            Some(n + 2 * 86_400 + 3 * 3_600 + 300)
        );
        assert_eq!(read("resets in 2h 10m"), Some(n + 7_800));
    }

    #[test]
    fn antigravity_words() {
        let n = now().timestamp() as u64;
        let body = "You have reached your current quota for this period.";
        let said = |when: &str| read(&format!("{body} Your limit will reset {when}."));
        assert_eq!(said("in 5 days, 6 hours"), Some(n + 5 * 86_400 + 6 * 3_600));
        assert_eq!(said("in 1 hour, 43 minutes"), Some(n + 3_600 + 43 * 60));
        assert_eq!(said("in 1 day, 1 minute"), Some(n + 86_400 + 60));
        assert_eq!(said("on Nov 12, 03:00 UTC"), Some(1_794_452_400));
        assert_eq!(said("in 45 minutes"), Some(n + 45 * 60));
        assert_eq!(said("in 1 minute"), Some(n + 60));
        assert_eq!(said("in 6 hours"), Some(n + 6 * 3_600));
        assert_eq!(said("in 1 hour"), Some(n + 3_600));
    }

    /// Read just after midnight where the machine is ahead of UTC (00:15 in Paris is 23:15 UTC):
    /// the day it names in UTC is still today there, half an hour away, not next year.
    #[test]
    fn a_utc_time_just_after_local_midnight() {
        // 2026-11-25T23:15:00Z, whatever the machine's zone.
        let late = DateTime::from_timestamp(1_795_648_500, 0).unwrap();
        let said = "Your limit will reset on Nov 25, 23:45 UTC.";
        assert_eq!(reset_from(said, late, None), Some(1_795_648_500 + 30 * 60));
    }

    #[test]
    fn a_time_just_gone_says_nothing() {
        // 1pm when it is 2pm: the CLI's zone is ahead of the machine's, or the clock is off.
        // Waiting until tomorrow 1pm would hold the user a day for nothing.
        assert_eq!(read("You've hit your 5-hour limit, resets 1pm"), None);
        // A reset more than a week away is misread.
        assert_eq!(read("resets in 30 days"), None);
    }

    #[test]
    fn instants_dates_and_milliseconds() {
        assert_eq!(
            read("Your limit resets at 2026-11-12T03:00:00Z."),
            Some(1_794_452_400)
        );
        assert_eq!(read("resets 2026-11-12 03:00"), at(2026, 11, 12, 3, 0));
        let n = now().timestamp() as u64;
        assert_eq!(read("Please try again in 250ms."), Some(n + 1));
        assert_eq!(read("Please try again in 1500ms."), Some(n + 2));
    }

    #[test]
    fn a_weekday_just_gone_says_nothing() {
        // Tuesday 1pm read on Tuesday at 2pm: just passed (a clock a little off), not next week.
        assert_eq!(read("You've hit your weekly limit, resets Tue 1pm"), None);
        // An exact reset further than a week is misread too.
        assert_eq!(read("Claude AI usage limit reached|4102444800"), None);
    }

    #[test]
    fn another_zone_is_not_placed() {
        assert!(foreign_zone("resets 3am (mars/olympus_mons)", Some(ZONE)));
        assert_eq!(read("resets 3am (Mars/Olympus_Mons)"), None);
        assert!(!foreign_zone("resets 3am (europe/paris)", Some(ZONE)));
        // The clock's zone unknown: a named zone is taken for it.
        assert!(!foreign_zone("resets 3am (mars/olympus_mons)", None));
        // A span needs no zone.
        let n = now().timestamp() as u64;
        assert_eq!(
            read("try again in 2 hours (Mars/Olympus_Mons)"),
            Some(n + 7_200)
        );
    }

    #[test]
    fn no_reset_said_is_none() {
        assert_eq!(
            read("Selected model is at capacity. Please try a different model."),
            None
        );
        assert_eq!(read("usage limit reached"), None);
        assert_eq!(read("resets soon"), None);
        assert_eq!(
            read("Please try again later, or resets 4pm"),
            at(2026, 11, 10, 16, 0)
        );
    }

    #[test]
    fn a_window_tells_the_limit_used_up() {
        let w = window("You've hit your usage limit. Try again in 45 minutes.");
        assert!(
            matches!(&w, Some(Event::Window { name, used, resets_in: Some(r) })
                if name == LIMIT && *used == 1.0 && (2_690..=2_700).contains(r)),
            "{w:?}"
        );
        assert!(window("Selected model is at capacity").is_none());
    }

    #[test]
    fn a_window_names_what_the_limit_binds() {
        let name = |text: &str| match window(text) {
            Some(Event::Window { name, .. }) => name,
            other => panic!("{other:?}"),
        };
        assert_eq!(name("You've hit your 5-hour limit, resets in 2h"), "limit");
        assert_eq!(
            name("You've hit your Opus limit, resets in 2h"),
            "limit:opus"
        );
        assert_eq!(
            name("Opus weekly limit reached, resets in 3h"),
            "limit:opus"
        );
        assert_eq!(
            name("You've hit your Sonnet limit, resets in 1h"),
            "limit:sonnet"
        );
        assert_eq!(
            name("You've hit your usage limit for gpt-6.1-sol. Try again in 45 minutes."),
            "limit:gpt-6.1-sol"
        );
        assert_eq!(
            name("You've hit your usage limit. Try again in 45 minutes."),
            "limit",
            "Codex's own limit, the account's"
        );
        assert_eq!(scope("Opus 5 is at capacity"), None, "no limit, no scope");
    }
}
