//! When a scheduled task runs, as the user writes it, in either language: a cadence a wake-up
//! takes (`10 min`, `toutes les 2 heures`, `every day`, a cron line of five fields), or a time of
//! the day (`chaque jour à 9h`, `every day at 9:30`, `en semaine à 8h`, `weekdays at 8am`,
//! `chaque lundi à 9h`, `every friday at 17:00`), which reads as the cron line it means; then in
//! any order a count (`10 fois`, `3 times`) and an end (`jusqu'à 18h`, `until 18:30`,
//! `jusqu'au 31/12`, `until 2026-12-31`). Said back the same way.

use chrono::{NaiveDate, NaiveTime};

use crate::wake::cadence::{self, Every, Zone};
use crate::wake::words;

/// When a task runs, as read.
#[derive(Debug, PartialEq, Eq)]
pub struct When {
    pub every: Every,
    pub runs: Option<u32>,
    /// No run after this moment (ms).
    pub until: Option<i64>,
}

/// The days of the week as the words name them, Sunday first (cron's 0), in both languages.
const DAYS: [[&str; 4]; 7] = [
    ["dimanche", "dimanches", "sunday", "sundays"],
    ["lundi", "lundis", "monday", "mondays"],
    ["mardi", "mardis", "tuesday", "tuesdays"],
    ["mercredi", "mercredis", "wednesday", "wednesdays"],
    ["jeudi", "jeudis", "thursday", "thursdays"],
    ["vendredi", "vendredis", "friday", "fridays"],
    ["samedi", "samedis", "saturday", "saturdays"],
];

/// Reads `words` at `now` in `zone`: the cadence at their head, then a count and an end in any
/// order; the words they used, and those left after them (`/schedule`'s instruction). None: no
/// cadence at their head.
pub fn read(words: &str, now: i64, zone: &impl Zone) -> Option<(When, String, String)> {
    // Allocated: the words folded once (a typed apostrophe reads as a straight one).
    let folded = words.to_lowercase().replace('\u{2019}', "'");
    let lower: Vec<&str> = folded.split_whitespace().collect();
    let parts: Vec<&str> = words.split_whitespace().collect();
    let (every, used) = match at_day_time(&lower) {
        Some(found) => found,
        None => {
            let (every, rest) = words::cadence_of(&parts)?;
            (cadence::parse(&every)?, parts.len() - rest.len())
        }
    };
    let mut rest = &parts[used..];
    let (mut runs, mut until) = (None, None);
    loop {
        if runs.is_none()
            && let Some((n, used)) = words::count_of(rest)
        {
            (runs, rest) = (Some(n), &rest[used..]);
            continue;
        }
        if until.is_none()
            && let Some((at, used)) =
                date_end_of(rest, now, zone).or_else(|| words::end_of(rest, now, zone))
        {
            (until, rest) = (Some(at), &rest[used..]);
            continue;
        }
        break;
    }
    let used = parts.len() - rest.len();
    // Allocated: the words of the time, kept in the task, and those left, its instruction.
    Some((
        When { every, runs, until },
        parts[..used].join(" "),
        rest.join(" "),
    ))
}

/// A time of the day at the head of `lower` (the words folded): every day, on weekdays, or on a
/// day of the week, at a time; the cron line it means, and how many words it used.
fn at_day_time(lower: &[&str]) -> Option<(Every, usize)> {
    let (days, mut used) = days_of(lower)?;
    let at = matches!(
        lower.get(used),
        Some(&("à" | "a" | "at" | "vers" | "around"))
    );
    if at {
        used += 1;
    }
    let (time, took) = time_of(&lower[used..], at)?;
    use chrono::Timelike as _;
    // Allocated: the cron line, kept in the schedule.
    let line = format!("{} {} * * {days}", time.minute(), time.hour());
    Some((Every::Cron(line), used + took))
}

/// The days a phrase at the head of `lower` names, as cron's day-of-week field, and the words it
/// used: `*`, `1-5`, or one day.
fn days_of(lower: &[&str]) -> Option<(&'static str, usize)> {
    // Allocated: the head's words joined, a few at a time.
    let head = |n: usize| lower.get(..n).map(|w| w.join(" "));
    if head(4).as_deref() == Some("du lundi au vendredi") {
        return Some(("1-5", 4));
    }
    match head(3).as_deref() {
        Some("tous les jours") => return Some(("*", 3)),
        Some("jours de semaine") => return Some(("1-5", 3)),
        _ => {}
    }
    match head(2).as_deref() {
        Some("chaque jour" | "every day" | "each day") => return Some(("*", 2)),
        Some("en semaine" | "every weekday" | "on weekdays") => return Some(("1-5", 2)),
        _ => {}
    }
    match *lower.first()? {
        "daily" | "quotidiennement" => return Some(("*", 1)),
        "weekdays" => return Some(("1-5", 1)),
        _ => {}
    }
    // A day of the week, after `chaque`, `tous les`, `le`, `every`, `each`, `on`, or alone.
    let lead = match (lower[0], lower.get(1)) {
        ("chaque" | "le" | "every" | "each" | "on", _) => 1,
        ("tous", Some(&"les")) => 2,
        _ => 0,
    };
    const CRON: [&str; 7] = ["0", "1", "2", "3", "4", "5", "6"];
    let day = lower.get(lead)?;
    let n = DAYS.iter().position(|names| names.contains(day))?;
    Some((CRON[n], lead + 1))
}

/// A time of the day at the head of `words` (`9h`, `9h30`, `09:30`, `9 h`, `9 h 30`, `9am`,
/// `9:30pm`, and `17` after `at`: alone, a number is a count), and the words it used.
fn time_of(words: &[&str], at: bool) -> Option<(NaiveTime, usize)> {
    let one = *words.first()?;
    let pm = one.ends_with("pm");
    let t = one.trim_end_matches(['.', ',', ';']);
    let t = t
        .strip_suffix("am")
        .or_else(|| t.strip_suffix("pm"))
        .unwrap_or(t);
    // Minutes as a word apart (`9h 30`), never a count (`9h 10 fois`).
    let minutes = |at: usize| {
        words
            .get(at)
            .filter(|m| m.len() == 2 && m.parse::<u8>().is_ok())
            .filter(|_| !words.get(at + 1).is_some_and(|u| count_unit(u)))
            .and_then(|m| m.parse::<u32>().ok())
    };
    let (h, m, used) = match t.split_once([':', 'h']) {
        Some((h, "")) if minutes(1).is_some() => (h.parse().ok()?, minutes(1)?, 2),
        Some((h, m)) => (
            h.parse().ok()?,
            if m.is_empty() { 0 } else { m.parse().ok()? },
            1,
        ),
        // `9 h`, `9 h 30`: the hour, then its unit apart.
        None if words.get(1).is_some_and(|w| *w == "h") => {
            let m = minutes(2);
            (
                t.parse().ok()?,
                m.unwrap_or(0),
                if m.is_some() { 3 } else { 2 },
            )
        }
        None if at || one.ends_with("am") || pm => (t.parse().ok()?, 0, 1),
        None => return None,
    };
    let h: u32 = match (pm, h) {
        (true, h) if h < 12 => h + 12,
        (false, 12) if one.ends_with("am") => 0,
        (_, h) => h,
    };
    Some((NaiveTime::from_hms_opt(h, m, 0)?, used))
}

/// Whether `word` makes the number before it a count (`10 fois`, `3 times`, `3x`).
fn count_unit(word: &str) -> bool {
    ["fois", "times", "x"]
        .iter()
        .any(|u| word.eq_ignore_ascii_case(u))
}

/// An end on a date at the head of `parts` (`jusqu'au 31/12`, `until 2026-12-31`, `till 12/31`
/// is read day first), the end of that day in `zone`, and the words it used.
fn date_end_of(parts: &[&str], now: i64, zone: &impl Zone) -> Option<(i64, usize)> {
    // Allocated: the word folded, a few letters.
    let word = parts.first()?.to_lowercase().replace('\u{2019}', "'");
    if !matches!(
        word.as_str(),
        "until" | "till" | "jusqu'au" | "jusqu'à" | "jusqu'a" | "jusqua" | "jusqu'au."
    ) {
        return None;
    }
    let date = date_of(parts.get(1)?.trim_end_matches(['.', ',', ';']), now, zone)?;
    let end = zone.utc(date.and_hms_opt(23, 59, 0)?)?;
    Some((end, 2))
}

/// A date (`31/12`, `31/12/2026`, `2026-12-31`); a day without its year is the next one to come
/// after `now`.
fn date_of(t: &str, now: i64, zone: &impl Zone) -> Option<NaiveDate> {
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return Some(d);
    }
    if let Ok(d) = NaiveDate::parse_from_str(t, "%d/%m/%Y") {
        return Some(d);
    }
    let (d, m) = t.split_once('/')?;
    let today = zone.local(now).date();
    use chrono::Datelike as _;
    let this_year = NaiveDate::from_ymd_opt(today.year(), m.parse().ok()?, d.parse().ok()?)?;
    if this_year >= today {
        Some(this_year)
    } else {
        NaiveDate::from_ymd_opt(today.year() + 1, m.parse().ok()?, d.parse().ok()?)
    }
}

/// What a cron line written by `at_day_time` means, as its parts: the days (`*`, `1-5`, or a
/// day of the week, Sunday 0) and the time. None: another line.
pub(crate) fn day_time(e: &Every) -> Option<(Days, NaiveTime)> {
    let Every::Cron(line) = e else {
        return None;
    };
    let f: Vec<&str> = line.split_whitespace().collect();
    let [mi, h, "*", "*", d] = f.as_slice() else {
        return None;
    };
    let time = NaiveTime::from_hms_opt(h.parse().ok()?, mi.parse().ok()?, 0)?;
    let days = match *d {
        "*" => Days::Every,
        "1-5" => Days::Weekdays,
        d => Days::One(d.parse::<usize>().ok().filter(|d| *d < 7)?),
    };
    Some((days, time))
}

/// The days a time of the day comes back on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Days {
    Every,
    Weekdays,
    /// A day of the week, Sunday 0.
    One(usize),
}
